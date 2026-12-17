"""Parse contexts own the native read budget and the diagnostic policy."""
from dataclasses import dataclass
from enum import Enum, IntEnum
from threading import local

from . import _native
from ._native import DIAG_BUDGET, ELEMENT_COST, STRUCT_BUDGET


class Engine(IntEnum):
    R2K = 0
    R2K3 = 1

    @classmethod
    def from_ldb_id(cls, value: int):
        return cls.R2K3 if value == 2003 else cls.R2K

    def pick(self, r2k, r2k3):
        return r2k3 if self is Engine.R2K3 else r2k

    @property
    def is_2k3(self):
        return self is Engine.R2K3


def max_final_level(engine: Engine) -> int:
    return _native.max_final_level(Engine(engine))


DiagKind = Enum("DiagKind", dict(_native.diag_kinds))  # type: ignore[misc]  # members come from the crate


@dataclass(frozen=True, slots=True)
class Diagnostic:
    offset: int
    chunk_id: int
    struct_name: str
    kind: DiagKind


class Rm2kError(Exception):
    pass


class ReadError(Rm2kError):
    pass


class UnexpectedEof(ReadError):
    def __init__(self, offset):
        self.offset = offset
        super().__init__(f"Unexpected end of input at offset {offset}")


class StrictError(ReadError):
    def __init__(self, diagnostic):
        self.diagnostic = diagnostic
        super().__init__(f"{diagnostic.struct_name} at {diagnostic.offset}: {diagnostic.kind.value}")


class WriteError(Rm2kError):
    pass


class BufferFull(WriteError):
    pass


class Context:
    def __init__(self, engine=Engine.R2K, *, strict=False, limit=None, callback=None):
        self._engine = Engine(engine)
        self.strict = strict
        self.limit = limit
        self.callback = callback
        self.diagnostics: list[Diagnostic] = []
        self.dropped = 0
        self.latched = None
        self._base = 0
        self._elements = 0
        self._native = _native.Context(self.engine, strict)

    @property
    def engine(self):
        return self._engine

    @property
    def base(self):
        """File position of the field payload being read."""
        return self._base

    @property
    def should_abort(self):
        return self.latched is not None

    def report(self, struct_name, chunk_id, offset, kind):
        if self.latched is not None:
            raise StrictError(self.latched)
        total = self.dropped + len(self.diagnostics)
        if total >= DIAG_BUDGET:
            return
        if total + 1 == DIAG_BUDGET:
            kind = DiagKind.EntryBudgetExhausted
        diag = Diagnostic(offset, chunk_id, struct_name, DiagKind(kind))
        if self.limit is None or len(self.diagnostics) < self.limit:
            self.diagnostics.append(diag)
        else:
            self.dropped += 1
        if self.strict:
            self.latched = diag
        if self.callback is not None:
            self.callback(diag)
        if self.strict:
            raise StrictError(diag)

    def _take_element(self):
        """Counts one custom-record element or unknown chunk against the load's shared budget."""
        if self._elements >= STRUCT_BUDGET // ELEMENT_COST:
            return False
        self._elements += 1
        return True

    def _receive(self, reports=None, owner=None, shift=0):
        if self.latched is not None:
            raise StrictError(self.latched)
        for offset, chunk_id, name, kind in self._native.drain() if reports is None else reports:
            if owner and name in ("Field", "Chunk", "List"):
                name = owner
            self.report(name, chunk_id, offset + shift, kind)

    def _codec(self, name, op, value=None, other=None, data=b"", id=0, owner=None, start=0):
        if self.latched is not None:
            raise StrictError(self.latched)
        raw = data if isinstance(data, bytes) else bytes(data)
        result = _native.codec(name, op, value, other, raw, self._native, id, start)
        # These two see only the payload; the others are handed its position.
        self._receive(owner=owner, shift=self._base if op in ("read", "apply") else 0)
        return result


_shared = local()


def shared(engine=Engine.R2K) -> Context:
    """A context for operations that never read, so never report or spend budget: defaults, sizes, writes.
    One per thread and engine, because the native context may only be used by the thread that made it."""
    contexts = _shared.__dict__.setdefault("contexts", {})
    engine = Engine(engine)
    if engine not in contexts:
        contexts[engine] = Context(engine)
    return contexts[engine]
