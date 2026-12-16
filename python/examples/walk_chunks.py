"""List the top-level fields of a database, map or save without building a model."""

import sys
from pathlib import Path

import rm2k


if len(sys.argv) != 2:
    sys.exit("usage: walk_chunks.py <file.ldb|lmu|lsd>")

cursor = rm2k.Cursor(Path(sys.argv[1]).read_bytes())
print(cursor.read_magic().decode("ascii", "backslashreplace"))
for field in cursor.chunks("root"):
    print(f"field {field.id:#04x}: {len(field.data)} bytes")
