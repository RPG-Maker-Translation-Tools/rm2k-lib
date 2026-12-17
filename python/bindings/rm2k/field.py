"""Field payload codecs and unknown chunk placement."""
from .diag import Context, Engine, shared
from .wire import encode_varint


class Codec:
    def __init__(self, kind):
        self.name = kind if isinstance(kind, str) else kind.__name__

    def defaults(self, engine=Engine.R2K):
        return shared(engine)._codec(self.name, "defaults")

    def read(self, data, *, ctx=None, engine=Engine.R2K, owner="Field", id=0):
        return (ctx or Context(engine))._codec(self.name, "read", data=data, id=id, owner=owner)

    def read_inline(self, cursor):
        result, consumed = cursor.ctx._codec(
            self.name, "inline", data=cursor._bytes, id=cursor.offset, start=cursor.pos
        )
        cursor.skip(consumed)
        return result

    def write(self, value, engine=Engine.R2K):
        return shared(engine)._codec(self.name, "write", value)

    def size(self, value, engine=Engine.R2K):
        return shared(engine)._codec(self.name, "size", value)

    def differs(self, value, other):
        return shared()._codec(self.name, "differs", value, other)

    def element_count(self, value):
        return shared()._codec(self.name, "count", value)


def packed(kind):
    return Codec(f"Packed<{kind.name}>")


def indexed(record):
    return Codec(f"List<{record.__name__}>")


def unindexed(record):
    return Codec(f"UnindexedList<{record.__name__}>")


i8 = Codec("i8")
u8 = Codec("u8")
i16 = Codec("i16")
i32 = Codec("i32")
u32 = Codec("u32")
f64 = Codec("f64")
boolean = Codec("bool")
db_str = Codec("DbStr")
bit_array = Codec("BitArray")
database_version = Codec("DatabaseVersion")
str_list = Codec("StrList")
event_commands = Codec("EventCommandList")
move_commands = Codec("MoveCommandList")


def chunk(id, data):
    if not id:
        raise ValueError("chunk id must not be zero")
    return encode_varint(id) + encode_varint(len(data)) + data


class UnknownChunks(list):
    def plan_write(self, fields):
        slots = {0: bytearray(), **{id: bytearray() for id in fields}, None: bytearray()}
        for item in self:
            slots.get(item.anchor, slots[None]).extend(chunk(item.id, item.data))
        return slots
