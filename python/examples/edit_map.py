"""Rename the first event of a map. The engine comes from the `RPG_RT.ldb` beside it."""

import sys
from pathlib import Path

import rm2k


if len(sys.argv) != 3:
    sys.exit("usage: edit_map.py <Map0001.lmu> <output>")
source, output = Path(sys.argv[1]), Path(sys.argv[2])

engine = rm2k.Database.load(source.with_name("RPG_RT.ldb").read_bytes(), strict=True).engine
level = rm2k.Map.load(source.read_bytes(), strict=True)
if not level.events:
    sys.exit("No events in map")
level.events[0].name = b"Entrance"
with open(output, "xb") as file:
    level.dump(file, engine, preserve_header=True)

assert rm2k.Map.load(output.read_bytes()).events[0].name == b"Entrance"
