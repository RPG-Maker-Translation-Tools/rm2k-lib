"""Define a record of two compressed integers, write it, read it back and check the integer codec."""

import rm2k
from rm2k.schema import Field, Record, i32
from rm2k.wire import decode_varint, encode_varint


class Position(Record):
    x = Field(1, i32)
    y = Field(2, i32)


# `write` is the body followed by the zero chunk ID that ends a record.
data = Position(x=300).write()
copy = Position.read_stream(data, ctx=rm2k.Context(strict=True))
assert (copy.x, copy.y) == (300, 0)
print(data.hex(" "))

# The compressed integer every ID and length in LCF is stored as.
number = decode_varint(encode_varint(300))
assert number is not None and number.value == 300
