"""Load every LCF file under a directory, save it back in memory and report whether the bytes
match. Nothing is written to disk."""

import sys
from collections import Counter
from pathlib import Path

import rm2k


KINDS = {".ldb": rm2k.Database, ".lmu": rm2k.Map, ".lmt": rm2k.TreeMap, ".lsd": rm2k.Save}

if len(sys.argv) != 2:
    sys.exit("usage: fixture_check.py <directory of RPG Maker games>")

files = sorted(path for path in Path(sys.argv[1]).rglob("*") if path.suffix.lower() in KINDS)
if not files:
    sys.exit("no LCF files found")

exact = differs = failed = 0
problems: Counter[str] = Counter()
for path in files:
    kind = KINDS[path.suffix.lower()]
    data = path.read_bytes()
    try:
        value = kind.load(data)
        # Only a database says which engine wrote it, so the other formats try both.
        first = value.engine if isinstance(value, rm2k.Database) else rm2k.Engine.R2K
        second = rm2k.Engine.R2K3 if first is rm2k.Engine.R2K else rm2k.Engine.R2K
        matches = any(value.dumps(engine, preserve_header=True) == data for engine in (first, second))
    except rm2k.Rm2kError as error:
        failed += 1
        print(f"FAILED  {path}  {error}")
        continue
    problems.update(diagnostic.kind.value for diagnostic in value.diagnostics)
    if matches:
        exact += 1
    else:
        differs += 1
        print(f"DIFFERS {path}")

print(f"\n{exact} exact, {differs} differ, {failed} failed, of {len(files)} files")
if problems:
    print("\nrecovered problems (these are expected in real files):")
    for name, count in sorted(problems.items()):
        print(f"  {count:6}  {name}")
if differs or failed:
    sys.exit(1)
