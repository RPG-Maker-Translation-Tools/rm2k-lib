"""Plain Python representations corresponding to the crate's Serde model."""
from array import array
from functools import lru_cache
from typing import get_args, get_origin, get_type_hints

from .field import Codec, event_commands, move_commands
from .model import BitArray, Model, OpenEnum, UnknownChunk


@lru_cache(None)
def _rpg():
    from . import rpg
    return rpg


def export(value, human):
    kind = type(value)
    if kind is int or kind is float or kind is bool or kind is str or (kind is bytes and not human):
        return value
    if isinstance(value, Model):
        if isinstance(value, _rpg().EmptyBlock):
            return None
        return {key: export(getattr(value, key), human) for key in value.__slots__}
    if isinstance(value, UnknownChunk):
        return dict(data=list(value.data), id=value.id, anchor=value.anchor)
    if isinstance(value, bytes):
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


@lru_cache(None)
def _template(cls):
    """One default record per class, read only for the typecodes of its arrays."""
    return cls.defaults()


@lru_cache(None)
def _list_item(cls):
    return get_args(cls)[0] if get_origin(cls) is list else None


def restore(cls, data, human, default=None, check=True):
    rpg = _rpg()
    if cls is rpg.EmptyBlock:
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
    item = _list_item(cls)
    if item is not None:
        # A command list is checked in one call, not one native call per command.
        batch = item is rpg.EventCommand or item is rpg.MoveCommand
        values = [restore(item, value, human, check=not batch) for value in data]
        if batch:
            (event_commands if item is rpg.EventCommand else move_commands).write(values)
        if item is bytes:
            while values and not values[-1]:
                values.pop()
        return values
    if issubclass(cls, Model):
        types = _types(cls)
        values = []
        for key in cls.__slots__:
            if key == "unknown_chunks" and key not in data:
                values.append([])
                continue
            kind = types[key]
            values.append(restore(kind, data[key], human, getattr(_template(cls), key) if kind is array else None))
        obj = cls._make(*values)
        # Converting to Rust rejects what would save into a file that reads back differently.
        if not check:
            pass
        elif cls is rpg.Parameters:
            Codec("Parameters").write(obj)
        elif cls is rpg.EventCommand:
            event_commands.write([obj])
        elif cls is rpg.MoveCommand:
            move_commands.write([obj])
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
