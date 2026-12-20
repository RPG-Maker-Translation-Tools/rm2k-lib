"""Write a database as JSON, over the same model as the Rust `serde` support."""

import json
import sys
from pathlib import Path

import rm2k


if not 2 <= len(sys.argv) <= 3:
    sys.exit("usage: to_json.py <database.ldb> [out.json]")

db = rm2k.Database.load(Path(sys.argv[1]).read_bytes())
text = json.dumps(db.to_dict(human_readable=True), indent=2)
if len(sys.argv) == 3:
    with open(sys.argv[2], "x", encoding="utf-8") as file:
        file.write(text)
else:
    print(text)
