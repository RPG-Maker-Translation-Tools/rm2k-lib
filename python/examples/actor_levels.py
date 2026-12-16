"""Load a database, resolve the actor defaults and print each actor's level cap."""

import sys
from pathlib import Path

import rm2k


if len(sys.argv) != 2:
    sys.exit("usage: actor_levels.py <RPG_RT.ldb>")

db = rm2k.Database.load(Path(sys.argv[1]).read_bytes())
# Fills in the defaults `RPG_RT` applies after loading. Do not save the result for a byte-exact edit.
db.setup(db.engine)
for actor in db.actors:
    print(f"{actor.name!r}: up to level {actor.final_level}")
