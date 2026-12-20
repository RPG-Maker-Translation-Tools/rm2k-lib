"""Print every message and choice in a game's maps. Strings are raw bytes, since LCF does not
record their encoding."""

import sys
from pathlib import Path

import rm2k


# Show Message, its continuation lines and one selectable choice.
KINDS = {10110: "msg", 20110: "  +", 20140: "opt"}


def escape(data: bytes) -> str:
    return "".join("\\\\" if byte == 92 else chr(byte) if 32 <= byte < 127 else f"\\x{byte:02x}" for byte in data)


if len(sys.argv) != 2:
    sys.exit("usage: dump_text.py <game directory>")

strings = length = maps = 0
for path in sorted(Path(sys.argv[1]).iterdir()):
    if path.suffix.lower() != ".lmu":
        continue
    maps += 1
    cursor = rm2k.Cursor(path.read_bytes())
    try:
        cursor.read_magic()
    except rm2k.UnexpectedEof as err:
        print(f"{path.name}: {err}", file=sys.stderr)
        continue
    for group in rm2k.CommandLists.in_map(cursor):
        for command in group.commands():
            kind = KINDS.get(command.code)
            if kind is None:
                continue
            strings += 1
            length += len(command.string)
            print(f"{path.name}:{group.owner_id}:{group.page_id} {kind} {escape(bytes(command.string))}")

print(f"\n{strings} strings, {length} bytes of text, from {maps} maps", file=sys.stderr)
