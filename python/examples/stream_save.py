"""Size a database without storing it, then write it straight to a file."""

import sys
from pathlib import Path

import rm2k


if len(sys.argv) != 3:
    sys.exit("usage: stream_save.py <RPG_RT.ldb> <output>")
source, output = sys.argv[1:]

db = rm2k.Database.load(Path(source).read_bytes())
size = rm2k.CountSink()
db.dump(size, db.engine, preserve_header=True)
print(f"Writing {len(size)} bytes")

with open(output, "xb") as file:
    db.dump(file, db.engine, preserve_header=True)
