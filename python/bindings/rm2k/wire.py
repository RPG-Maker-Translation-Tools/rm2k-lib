"""LCF wire constants and compressed integers."""
from typing import NamedTuple

from . import _native
from .sink import write_all

LDB_HEADER = b"LcfDataBase"
LMU_HEADER = b"LcfMapUnit"
LMT_HEADER = b"LcfMapTree"
LSD_HEADER = b"LcfSaveData"
MAX_VARINT_LEN = 5
MAX_VARINT64_LEN = 10


class Varint(NamedTuple):
    value: int
    consumed: int
    overflow: bool


def encode_varint(value: int) -> bytes:
    return _native.encode(value, False)


def encode_varint64(value: int) -> bytes:
    return _native.encode(value, True)


def decode_varint(data) -> Varint | None:
    result = _native.decode(bytes(data), 0, False)
    return Varint(*result) if result else None


def decode_varint64(data) -> Varint | None:
    result = _native.decode(bytes(data), 0, True)
    return Varint(*result) if result else None


def varint_len(value: int) -> int:
    return _native.varint_len(value, False)


def varint64_len(value: int) -> int:
    return _native.varint_len(value, True)


def write_varint(stream, value):
    write_all(stream, encode_varint(value))


def write_varint64(stream, value):
    write_all(stream, encode_varint64(value))
