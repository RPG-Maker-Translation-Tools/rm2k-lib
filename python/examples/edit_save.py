"""Set the party's gold in a save. The engine comes from the `RPG_RT.ldb` beside it."""

import sys
from pathlib import Path

import rm2k


if len(sys.argv) != 3:
    sys.exit("usage: edit_save.py <Save01.lsd> <output>")
source, output = Path(sys.argv[1]), Path(sys.argv[2])

engine = rm2k.Database.load(source.with_name("RPG_RT.ldb").read_bytes(), strict=True).engine
save = rm2k.Save.load(source.read_bytes(), strict=True)
save.inventory.gold = 500
with open(output, "xb") as file:
    save.dump(file, engine, preserve_header=True)

assert rm2k.Save.load(output.read_bytes()).inventory.gold == 500
