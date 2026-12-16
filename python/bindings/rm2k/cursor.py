"""Incremental reads over immutable input. Offsets include the supplied base."""
from __future__ import annotations

from dataclasses import dataclass
from struct import unpack_from

from . import _native
from .diag import Context, DiagKind, StrictError, UnexpectedEof
from .wire import Varint

STRUCT_BUDGET = 1 << 26
DIAG_BUDGET = 1 << 16


def signed(value):
    return value - (1 << 32) if value >= 1 << 31 else value


class Cursor:
    def __init__(self, data, base=0, *, ctx=None):
        self._bytes = bytes(data)
        self.buf = memoryview(self._bytes)
        self.base = base
        self.pos = 0
        self.ctx = ctx or Context()

    @property
    def offset(self):
        return (self.base + self.pos) & 0xffffffff

    @property
    def remaining(self):
        return self.buf[self.pos:]

    def __len__(self):
        return len(self.buf) - self.pos

    def take(self, n):
        if n < 0:
            raise ValueError("negative length")
        if n > len(self):
            return None
        self.pos += n
        return self.buf[self.pos - n:self.pos]

    def take_rest(self):
        return self.take(len(self))

    def skip(self, n):
        if n < 0:
            raise ValueError("negative length")
        self.pos = min(len(self.buf), self.pos + n)

    def peek(self):
        return self.buf[self.pos] if self else None

    def _number(self, fmt, size):
        if len(self) >= size:
            self.pos += size
            return unpack_from(fmt, self.buf, self.pos - size)[0]

    def u8(self):
        return self._number("B", 1)

    def i16_le(self):
        return self._number("<h", 2)

    def u32_le(self):
        return self._number("<I", 4)

    def i32_le(self):
        return self._number("<i", 4)

    def f64_le(self):
        return self._number("<d", 8)

    def varint(self, wide=False):
        result = _native.decode(self._bytes, self.pos, wide)
        if result:
            self.pos += result[1]
            return Varint(*result)

    def varint64(self):
        return self.varint(True)

    def varint_checked(self, owner="Cursor", id=0):
        offset = self.offset
        result = self.varint()
        if result and result.overflow:
            self.ctx.report(owner, id, offset, DiagKind.BadVarint)
        return result

    def varint_lenient(self, owner="Cursor", id=0):
        offset = self.offset
        result = self.varint_checked(owner, id)
        if result:
            return signed(result.value)
        self.pos = len(self.buf)
        self.ctx.report(owner, id, offset, DiagKind.ShortChunk)
        return 0

    def lstring(self):
        length = self.varint()
        return self.take(length.value) if length else None

    def lstring_checked(self, owner="Cursor", id=0):
        length = self.varint_checked(owner, id)
        return self.take(length.value) if length else None

    def read_magic(self):
        offset = self.offset
        result = self.lstring()
        if result is None:
            raise UnexpectedEof(offset)
        return bytes(result)

    def chunks(self, owner="Chunk"):
        return ChunkIter(self, owner=owner)

    def consume(self, owner="Chunk"):
        start = self.pos
        chunks = self.chunks(owner)
        for _ in chunks:
            pass
        if not chunks.terminated and not self and not chunks.broken:
            self.ctx.report(owner, 0, self.offset, DiagKind.ShortChunk)
        return self.buf[start:self.pos]


@dataclass(frozen=True, slots=True)
class Chunk:
    id: int
    data: memoryview
    offset: int

    def cursor(self, *, ctx=None):
        return Cursor(self.data, self.offset, ctx=ctx)


@dataclass(frozen=True, slots=True)
class ListItem:
    id: int
    body: memoryview
    offset: int

    def chunks(self, *, ctx=None):
        return ChunkIter(self.body, self.offset, ctx=ctx)

    def find(self, id, *, ctx=None):
        return self.chunks(ctx=ctx).find(id)


class _Reader:
    def __init__(self, data, base=0, *, ctx=None, owner=None):
        self.cursor = data if isinstance(data, Cursor) else Cursor(data, base, ctx=ctx)
        cur = self.cursor
        self.ctx = ctx or cur.ctx
        self.owner = owner
        self._start = cur.pos
        self._it = _native.Reader(self.kind, cur._bytes, cur.pos, len(cur.buf), cur.offset, self.ctx._native)
        self.ctx._receive(owner=owner)

    def __iter__(self):
        return self

    def _view(self, span):
        return self.cursor.buf[span[0]:span[1]]

    def __next__(self):
        if self.ctx.latched is not None:
            raise StrictError(self.ctx.latched)
        value = self._it.step(self.ctx._native)
        if self.kind == "chunks":
            self.cursor.pos = self._start + self._it.status()[0]
        reports = self.ctx._native.drain()
        if self.kind == "chunks" and any(
            item[3]
            in (
                DiagKind.BadVarint.value,
                DiagKind.ChunkOverrun.value,
                DiagKind.ShortChunk.value,
                DiagKind.EntryBudgetExhausted.value,
            )
            for item in reports
        ):
            self.broken = True
        self.ctx._receive(reports, owner=self.owner)
        if value is None:
            raise StopIteration
        return self._convert(*value)


class ChunkIter(_Reader):
    kind = "chunks"

    broken = False

    def _convert(self, id, span, offset):
        return Chunk(id, self._view(span), offset)

    @property
    def tail(self):
        return self.cursor.remaining

    @property
    def terminated(self):
        return self._it.status()[1]

    def find(self, id):
        result = None
        for chunk in self:
            if chunk.id == id:
                result = chunk
        return result


class ListWalker(_Reader):
    kind = "list"

    def _convert(self, id, span, offset):
        return ListItem(id, self._view(span), offset)

    @property
    def remaining(self):
        return self._it.status()[0]
