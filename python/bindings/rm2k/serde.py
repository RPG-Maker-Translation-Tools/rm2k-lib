"""Plain Python representations corresponding to the crate's Serde model."""
from array import array
from functools import lru_cache
from typing import get_args, get_origin, get_type_hints

from .model import BitArray, Model, OpenEnum, UnknownChunk


def export(value, human):
    from .rpg import EmptyBlock
    if isinstance(value, EmptyBlock):
        return None
    if isinstance(value, Model):
        return {key: export(getattr(value, key), human) for key in value.__slots__}
    if isinstance(value, UnknownChunk):
        return dict(data=list(value.data), id=value.id, anchor=value.anchor)
    if isinstance(value, bytes) and human:
        return "".join("\\\\" if n == 92 else chr(n) if 32 <= n < 127 else f"\\x{n:02x}" for n in value)
    if isinstance(value, (array, BitArray)):
        return list(value)
    if isinstance(value, list):
        return [export(item, human) for item in value]
    if isinstance(value, OpenEnum):
        return int(value)
    return value


def _unescape(text):
    result = bytearray()
    pos = 0
    while pos < len(text):
        if text[pos] != "\\":
            result.extend(text[pos].encode())
            pos += 1
        elif text.startswith("\\\\", pos):
            result.append(92)
            pos += 2
        elif text.startswith("\\x", pos) and pos + 4 <= len(text):
            digits = text[pos + 2:pos + 4]
            if not all(c in "0123456789abcdefABCDEF" for c in digits):
                raise ValueError("invalid byte escape")
            result.append(int(digits, 16))
            pos += 4
        else:
            raise ValueError("invalid escape")
    return bytes(result)


@lru_cache(None)
def _types(cls):
    return get_type_hints(cls)


def restore(cls, data, human, default=None):
    from .rpg import EmptyBlock
    if cls is EmptyBlock:
        if data is not None:
            raise ValueError("expected None")
        return cls()
    if cls is UnknownChunk:
        chunk_id = data["id"]
        anchor = data["anchor"]
        if type(chunk_id) is not int or not 0 < chunk_id <= 0xffffffff:
            raise ValueError("invalid unknown chunk id")
        if type(anchor) is not int or not 0 <= anchor <= 0xffffffff:
            raise ValueError("invalid unknown chunk anchor")
        return UnknownChunk(chunk_id, restore(bytes, data["data"], False), anchor)
    if cls is bytes:
        if human:
            if not isinstance(data, str):
                raise TypeError("expected a string")
            return _unescape(data)
        if not isinstance(data, (bytes, bytearray, list, memoryview)):
            raise TypeError("expected a byte sequence")
        return bytes(data)
    if cls is array:
        return array(default.typecode, data)
    if get_origin(cls) is list:
        item, = get_args(cls)
        values = [restore(item, value, human) for value in data]
        if item is bytes:
            while values and not values[-1]:
                values.pop()
        return values
    if issubclass(cls, Model):
        from .rpg import EventCommand, MoveCommand, Parameters
        obj = cls.defaults()
        types = _types(cls)
        for key in cls.__slots__:
            if key == "unknown_chunks" and key not in data:
                continue
            setattr(obj, key, restore(types[key], data[key], human, getattr(obj, key)))
        if cls is Parameters:
            n = len(obj.maxhp)
            if any(len(getattr(obj, k)) != n for k in ("maxsp", "attack", "defense", "spirit", "agility")):
                raise ValueError("parameter curves must have equal lengths")
        elif cls is EventCommand:
            if obj.code == 0:
                raise ValueError("event command code 0 would end the list")
        elif cls is MoveCommand:
            has_string = obj.code in (34, 35)
            int_count = 3 if obj.code == 35 else 1 if obj.code in (32, 33, 34) else 0
            params = (obj.parameter_a, obj.parameter_b, obj.parameter_c)
            if (not has_string and obj.string) or any(p != 0 for p in params[int_count:]):
                raise ValueError("move command has an operand its code does not carry")
        return obj
    if cls is BitArray:
        items = list(data)
        if not all(isinstance(item, bool) for item in items):
            raise TypeError("expected a list of booleans")
        return cls(items)
    if issubclass(cls, OpenEnum):
        if type(data) is not int:
            raise TypeError(f"expected int for {cls.__name__}")
        return cls(data)
    if type(data) is not cls and not (cls is float and type(data) is int):
        raise TypeError(f"expected {cls.__name__}")
    return cls(data)
