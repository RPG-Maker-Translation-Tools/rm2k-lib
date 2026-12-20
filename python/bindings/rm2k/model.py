"""Shared behavior for generated records."""
from __future__ import annotations

from array import array
from dataclasses import dataclass
from enum import IntEnum
from typing import TypeVar

from . import _native
from .diag import Context, Engine, UnexpectedEof, shared
from .sink import write_all


class OpenEnum(IntEnum):
    @classmethod
    def _missing_(cls, value):
        if isinstance(value, int) and -(1 << 31) <= value < (1 << 31):
            member = int.__new__(cls, value)
            member._name_ = None
            member._value_ = value
            return member


class BitArray:
    __slots__ = ("_data",)

    def __init__(self, data=b""):
        self._data = bytearray(data)

    def __bytes__(self):
        return bytes(self._data)

    def __len__(self):
        return len(self._data)

    def __getitem__(self, index):
        if isinstance(index, slice):
            return BitArray(self._data[index])
        return bool(self._data[index])

    def __setitem__(self, index, value):
        self._data[index] = value

    def __iter__(self):
        return map(bool, self._data)

    def __eq__(self, other):
        return isinstance(other, BitArray) and self._data == other._data


@dataclass(slots=True)
class UnknownChunk:
    id: int
    data: bytes
    anchor: int = 0


T = TypeVar("T", bound="Model")


class Model:
    """A mutable record. Text is always `bytes`: choose the game's own encoding. Lists preserve order and IDs
    are explicit, so moving a record does not renumber it. Fields are range-checked when converted to Rust."""
    __slots__ = ()
    _strings: tuple[str, ...] = ()

    def __init__(self, *, engine=Engine.R2K, **fields):
        self._replace(self.defaults(engine))
        for key, value in fields.items():
            if key not in self.__slots__:
                raise TypeError(f"unexpected field {key}")
            setattr(self, key, value)

    @classmethod
    def _make(cls, *values):
        obj = object.__new__(cls)
        for key, value in zip(cls.__slots__, values, strict=True):
            setattr(obj, key, value)
        if isinstance(obj, File):
            obj.header = b""
            obj.diagnostics = []
            obj.dropped = 0
        return obj

    def _replace(self, source):
        for key in self.__slots__:
            setattr(self, key, getattr(source, key))
        if isinstance(self, File) and not hasattr(self, "header"):
            self.header = b""
            self.diagnostics = []
            self.dropped = 0

    @classmethod
    def _rpg_name(cls) -> str:
        for base in cls.__mro__:
            if base.__module__ == "rm2k.rpg":
                return base.__name__
        return cls.__name__

    @classmethod
    def defaults(cls: type[T], engine=Engine.R2K) -> T:
        return shared(engine)._codec(cls._rpg_name(), "defaults")

    def __eq__(self, other):
        return type(self) is type(other) and all(
            getattr(self, key) == getattr(other, key) for key in self.__slots__
        )

    def strings(self):
        for key in self._strings:
            yield key, getattr(self, key)

    def to_dict(self, *, human_readable=False):
        """The Serde model as plain Python values. `human_readable` gives escaped text instead of bytes."""
        from .serde import export
        return export(self, human_readable)

    @classmethod
    def from_dict(cls: type[T], data, *, human_readable=False) -> T:
        from .serde import restore
        return restore(cls, data, human_readable)


class Command(Model):
    __slots__ = ()


class Record(Model):
    __slots__ = ()
    unknown_chunks: list[UnknownChunk]

    @classmethod
    def read_stream(cls: type[T], data, *, ctx=None, engine=Engine.R2K) -> T:
        from .cursor import Cursor
        cur = data if isinstance(data, Cursor) else Cursor(data, ctx=ctx or Context(engine))
        value, consumed = (ctx or cur.ctx)._codec(
            cls._rpg_name(), "stream", data=cur._bytes, id=cur.offset, start=cur.pos
        )
        cur.skip(consumed)
        return value

    def apply_chunk(self, id, data, *, ctx=None, engine=Engine.R2K):
        # A field chunk replaces its field whole, so a blank record stands in for this one.
        updated, anchor = (ctx or Context(engine))._codec(
            type(self)._rpg_name(), "apply", self.defaults(engine), data=data, id=id
        )
        # A companion chunk anchors to its sibling and changes nothing.
        if anchor == id:
            key = self._ids[id]
            setattr(self, key, getattr(updated, key))
        return anchor

    def write_body(self, engine=Engine.R2K) -> bytes:
        return shared(engine)._codec(type(self)._rpg_name(), "body", self)

    def body_size(self, engine=Engine.R2K) -> int:
        return shared(engine)._codec(type(self)._rpg_name(), "body_size", self)


class File(Model):
    """A whole LCF file. Fully editable models materialize Python objects; the streaming readers do not."""
    __slots__ = ("header", "diagnostics", "dropped")
    dropped: int
    header: bytes
    diagnostics: list

    @classmethod
    def load(cls: type[T], data, *, strict=False, limit=None, callback=None) -> T:
        """Parse a file. Recoverable problems go to `diagnostics`: `limit=0` ignores them, a positive limit bounds
        them (`dropped` counts the rest) and `callback` receives each one. `strict` raises `StrictError`.
        Re-encoding recovered input can change it, so use `strict` when that matters."""
        ctx = Context(strict=strict, limit=limit, callback=callback)
        value, header, reports = _native.load(cls._rpg_name(), bytes(data), strict)
        ctx._receive(reports)
        if value is None:
            raise UnexpectedEof(header)
        value.header = header
        value.diagnostics = ctx.diagnostics
        value.dropped = ctx.dropped
        return value

    def _save(self, engine, preserve_header, stream, measure):
        if engine is None:
            engine = getattr(self, "engine", None)
            if engine is None:
                raise TypeError("engine is required: only a database records which one it is")
        header = self.header if preserve_header else b""
        return _native.save(type(self)._rpg_name(), self, engine, header, stream, measure)

    def dumps(self, engine=None, *, preserve_header=False) -> bytes:
        """Serialize for `engine`. A database defaults to its own; every other file needs it, since writing
        for 2000 drops the 2003 fields. `preserve_header` writes the original header instead of the standard one."""
        return self._save(engine, preserve_header, None, False)

    def dump(self, stream, engine=None, *, preserve_header=False) -> int:
        """`dumps` into a binary stream without building the whole output. A failing stream leaves it partial, so
        write a new file before replacing valuable data."""
        return self._save(engine, preserve_header, lambda data: write_all(stream, data), False)

    def encoded_size(self, engine=None, *, preserve_header=False) -> int:
        return self._save(engine, preserve_header, None, True)


class FileRecord(File, Record):
    __slots__ = ()


class TreeMapBase(File):
    __slots__ = ()
    read_inline = classmethod(Record.read_stream.__func__)  # type: ignore[attr-defined, var-annotated]
    write_inline = Record.write_body
