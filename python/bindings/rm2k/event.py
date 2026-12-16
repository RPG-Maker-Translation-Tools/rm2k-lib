from dataclasses import dataclass

from . import _native
from ._native import event_command_len
from .cursor import _Reader, signed


class move_code:
    SWITCH_ON = 32
    SWITCH_OFF = 33
    CHANGE_GRAPHIC = 34
    PLAY_SOUND_EFFECT = 35


class path:
    MAP_EVENTS = 0x51
    EVENT_PAGES = 0x05
    EVENT_PAGE_COMMANDS = 0x34
    DATABASE_COMMON_EVENTS = 0x19
    COMMON_EVENT_COMMANDS = 0x16
    DATABASE_TROOPS = 0x0F
    TROOP_PAGES = 0x0B
    TROOP_PAGE_COMMANDS = 0x0C


@dataclass(frozen=True, slots=True)
class EventCommandRef:
    code: int
    indent: int
    string: memoryview
    raw_params: memoryview
    param_count: int

    def params(self):
        data = bytes(self.raw_params)
        pos = 0
        for _ in range(self.param_count):
            result = _native.decode(data, pos, False)
            if result is None:
                break
            pos += result[1]
            yield signed(result[0])

    def param(self, index):
        return next((v for i, v in enumerate(self.params()) if i == index), None)


@dataclass(frozen=True, slots=True)
class MoveCommandRef:
    code: int
    string: memoryview
    parameter_a: int
    parameter_b: int
    parameter_c: int


class EventCommandIter(_Reader):
    kind = "events"

    def _convert(self, code, indent, text, params, count):
        return EventCommandRef(code, indent, self._view(text), self._view(params), count)

    @property
    def tail(self):
        return self.cursor.buf[len(self.cursor.buf) - self._it.status()[0]:]


class MoveCommandIter(_Reader):
    kind = "moves"

    def _convert(self, code, text, a, b, c):
        return MoveCommandRef(code, self._view(text), a, b, c)


@dataclass(frozen=True, slots=True)
class CommandListAt:
    owner_id: int
    page_id: int
    data: memoryview
    offset: int

    def commands(self, *, ctx=None):
        return EventCommandIter(self.data, self.offset, ctx=ctx)


class CommandLists(_Reader):
    def __init__(self, kind, data, base=0, *, ctx=None):
        self.kind = kind
        super().__init__(data, base, ctx=ctx)

    def _convert(self, owner_id, page_id, span, offset):
        return CommandListAt(owner_id, page_id, self._view(span), offset)

    @classmethod
    def in_map(cls, data, base=0, *, ctx=None):
        return cls("map", data, base, ctx=ctx)

    @classmethod
    def in_common_events(cls, data, base=0, *, ctx=None):
        return cls("common", data, base, ctx=ctx)

    @classmethod
    def in_battle_events(cls, data, base=0, *, ctx=None):
        return cls("battle", data, base, ctx=ctx)
