"""Rename the starting map in the map tree. The engine comes from the `RPG_RT.ldb` beside it."""

import sys
from pathlib import Path

import rm2k


if len(sys.argv) != 3:
    sys.exit("usage: edit_tree_map.py <RPG_RT.lmt> <output>")
source, output = Path(sys.argv[1]), Path(sys.argv[2])

engine = rm2k.Database.load(source.with_name("RPG_RT.ldb").read_bytes(), strict=True).engine
tree = rm2k.TreeMap.load(source.read_bytes(), strict=True)
start = tree.start.party_map_id
target = next((info for info in tree.maps if info.id == start), None)
if target is None:
    sys.exit(f"Missing start map {start}")
target.name = b"Home"
with open(output, "xb") as file:
    tree.dump(file, engine, preserve_header=True)

copy = rm2k.TreeMap.load(output.read_bytes())
assert next(info for info in copy.maps if info.id == start).name == b"Home"
