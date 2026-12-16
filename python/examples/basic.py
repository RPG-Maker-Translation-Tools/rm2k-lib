"""Rename the first actor in a database, save it and load the result back."""

import sys
from pathlib import Path

import rm2k


if len(sys.argv) != 3:
    sys.exit("usage: basic.py <RPG_RT.ldb> <output>")
source, output = sys.argv[1:]

db = rm2k.Database.load(Path(source).read_bytes(), strict=True)
if not db.actors:
    sys.exit("No actors in database")
db.actors[0].name = b"Hero"
with open(output, "xb") as file:
    db.dump(file, db.engine, preserve_header=True)

assert rm2k.Database.load(Path(output).read_bytes()).actors[0].name == b"Hero"
