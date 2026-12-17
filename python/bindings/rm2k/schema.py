"""Define additional LCF records with the same codecs as the built-in types."""
from copy import deepcopy
from dataclasses import dataclass

from .cursor import ChunkIter, Cursor
from .diag import Context, DiagKind, Engine
from .field import (
    Codec, UnknownChunks, bit_array, boolean, chunk, database_version, db_str,
    event_commands, f64, i8, i16, i32, move_commands, packed, str_list, u8, u32,
)
from .model import OpenEnum, UnknownChunk
from .wire import encode_varint


@dataclass(frozen=True, slots=True)
class Field:
    id: int
    codec: object
    default: object = None
    persist: bool = False
    persist2k: bool = False
    is2k3: bool = False
    db_version: bool = False
    size: int | None = None
    count: int | None = None
    persist_companion: bool = False

    def initial(self, engine):
        if self.default is None:
            return self.codec.defaults(engine)
        if callable(self.default):
            return self.default(engine)
        return deepcopy(self.default)


class Record:
    """Base of a custom record: declare `Field`s, and pass `indexed=True` for one stored with an ID. Use a record
    class as a nested field codec, `ListCodec` for a list and `Codec` for a built-in record. A custom codec
    supplies `defaults(engine)`, `read(data, *, ctx, owner, id)` and `write(value, engine)`, optionally
    `differs`, plus `element_count` for count companion fields. `ctx.base` is where `data` sits in the file."""
    indexed = False

    def __init_subclass__(cls, *, indexed=False):
        cls.indexed = indexed
        cls._fields = {key: f for key, f in vars(cls).items() if isinstance(f, Field)}
        cls._by_id = {}
        for key, field in cls._fields.items():
            if field.size is not None and field.count is not None:
                raise ValueError("a field can have only one companion")
            for id in (field.id, field.size, field.count):
                if id is not None:
                    if not 0 < id <= 0xffffffff or id in cls._by_id:
                        raise ValueError(f"invalid or duplicate chunk id {id}")
                    cls._by_id[id] = key, field

    def __init__(self, *, engine=Engine.R2K, **values):
        self.unknown_chunks = UnknownChunks()
        if self.indexed:
            self.id = values.pop("id", 0)
        for key, field in self._fields.items():
            setattr(self, key, values.pop(key) if key in values else field.initial(engine))
        if values:
            raise TypeError(f"unknown fields {list(values)}")

    @classmethod
    def defaults(cls, engine=Engine.R2K):
        return cls(engine=engine)

    def strings(self):
        for key in self._fields:
            value = getattr(self, key)
            if isinstance(value, bytes):
                yield key, value

    def __eq__(self, other):
        return type(self) is type(other) and vars(self) == vars(other)

    def apply_chunk(self, id, data, *, ctx=None):
        pair = self._by_id.get(id)
        if pair is None:
            return None
        key, field = pair
        if id == field.id:
            value = field.codec.read(data, ctx=ctx or Context(), owner=type(self).__name__, id=id)
            setattr(self, key, value)
        return field.id

    @classmethod
    def _read_stream(cls, data, *, ctx=None, engine=Engine.R2K):
        cur = data if isinstance(data, Cursor) else Cursor(data, ctx=ctx or Context(engine))
        ctx = ctx or cur.ctx
        value = cls(engine=ctx.engine)
        seen = set()
        anchor = 0
        dropped = False
        chunks = ChunkIter(cur, ctx=ctx, owner=cls.__name__)
        for item in chunks:
            previous, ctx._base = ctx._base, item.offset
            try:
                matched = value.apply_chunk(item.id, item.data, ctx=ctx)
            finally:
                ctx._base = previous
            if matched is None:
                if ctx._take_element():
                    ctx.report(cls.__name__, item.id, item.offset, DiagKind.UnknownChunk)
                    value.unknown_chunks.append(UnknownChunk(item.id, bytes(item.data), anchor))
                elif not dropped:
                    # Reported once per record, like the built-in loader.
                    ctx.report(cls.__name__, item.id, item.offset, DiagKind.EntryBudgetExhausted)
                    dropped = True
            else:
                anchor = matched
                if item.id in seen:
                    ctx.report(cls.__name__, item.id, item.offset, DiagKind.DuplicateChunk)
                seen.add(item.id)
        return value, chunks.terminated or chunks.broken

    @classmethod
    def read_stream(cls, data, *, ctx=None, engine=Engine.R2K):
        return cls._read_stream(data, ctx=ctx, engine=engine)[0]

    def write_body(self, engine=Engine.R2K):
        unknown = (
            self.unknown_chunks
            if isinstance(self.unknown_chunks, UnknownChunks)
            else UnknownChunks(self.unknown_chunks)
        )
        slots = unknown.plan_write(f.id for f in self._fields.values())
        out = slots[0]
        for key, field in self._fields.items():
            if not field.is2k3 or engine == Engine.R2K3:
                value = getattr(self, key)
                default = field.initial(engine)
                force = field.persist or (field.persist2k and engine == Engine.R2K) or (
                    field.db_version and engine == Engine.R2K3
                )
                codec = field.codec
                payload = None
                companion = field.size or field.count
                if companion:
                    emit = field.persist_companion
                    count = None
                    if not emit or field.count:
                        count = codec.element_count(value)
                        if not emit:
                            emit = count != codec.element_count(default)
                    if emit:
                        if field.size:
                            payload = codec.write(value, engine)
                            size = len(payload)
                        else:
                            size = count
                        out.extend(chunk(companion, encode_varint(size)))
                if force or (codec.differs(value, default) if hasattr(codec, "differs") else value != default):
                    if payload is None:
                        payload = codec.write(value, engine)
                    out.extend(chunk(field.id, payload))
            out.extend(slots[field.id])
        out.extend(slots[None])
        return bytes(out)

    def body_size(self, engine=Engine.R2K):
        return len(self.write_body(engine))

    @classmethod
    def read(cls, data, *, ctx, owner, id):
        cur = Cursor(data, ctx.base, ctx=ctx)
        result, terminated = cls._read_stream(cur, ctx=ctx)
        if not terminated:
            ctx.report(owner, id, cur.offset, DiagKind.ShortChunk)
        if cur:
            ctx.report(owner, id, cur.offset, DiagKind.TrailingBytes)
        return result

    def write(self, engine=Engine.R2K):
        return self.write_body(engine) + b"\0"


class ListCodec:
    def __init__(self, record):
        self.record = record

    def defaults(self, engine):
        return []

    def read(self, data, *, ctx, owner, id):
        cur = Cursor(data, ctx.base, ctx=ctx)
        offset = cur.offset
        count = cur.varint_lenient(owner, id)
        result = []
        if count < 0:
            ctx.report(owner, id, offset, DiagKind.BadVarint)
        for _ in range(count):
            if not cur:
                ctx.report(owner, id, cur.offset, DiagKind.ShortChunk)
                break
            if not ctx._take_element():
                ctx.report(owner, id, cur.offset, DiagKind.EntryBudgetExhausted)
                break
            index = cur.varint_lenient(owner, id) if self.record.indexed else None
            value, terminated = self.record._read_stream(cur, ctx=ctx)
            if not terminated:
                ctx.report(owner, id, cur.offset, DiagKind.ShortChunk)
            if index is not None:
                value.id = index
            result.append(value)
        if cur and len(result) >= count:
            ctx.report(owner, id, cur.offset, DiagKind.TrailingBytes)
        return result

    def write(self, values, engine=Engine.R2K):
        out = bytearray(encode_varint(len(values)))
        for value in values:
            if self.record.indexed:
                out.extend(i32.write(value.id))
            out.extend(value.write(engine))
        return bytes(out)

    element_count = staticmethod(len)


class EnumCodec:
    def __init__(self, enum: type[OpenEnum]):
        self.enum = enum

    def defaults(self, engine):
        return self.enum(0)

    def read(self, *args, **kwargs):
        return self.enum(i32.read(*args, **kwargs))

    write = staticmethod(i32.write)


class Flags:
    def __init__(self, *names, only_2k3=()):
        self.names = names
        self.only_2k3 = set(only_2k3)

    def defaults(self, engine):
        return dict.fromkeys(self.names, False)

    def read(self, data, *, ctx, owner, id):
        size = (len(self.names) + 7) // 8
        bits = int.from_bytes(data[:size], "little")
        if bits >> len(self.names):
            ctx.report(owner, id, ctx.base + size - 1, DiagKind.LossyValue)
        if len(data) > size:
            ctx.report(owner, id, ctx.base + size, DiagKind.TrailingBytes)
        return {key: bool(bits & (1 << i)) for i, key in enumerate(self.names)}

    def write(self, value, engine=Engine.R2K):
        active = [(i, key) for i, key in enumerate(self.names) if engine == Engine.R2K3 or key not in self.only_2k3]
        if not active:
            return b""
        bits = sum(bool(value[key]) << i for i, key in active)
        width = (active[-1][0] + 8) // 8
        return bits.to_bytes(width, "little")
