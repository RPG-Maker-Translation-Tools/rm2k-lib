"""Run on the build runner before uploading the wheel."""
import re
import sys
from pathlib import Path
from zipfile import ZipFile

wheel, = map(Path, sys.argv[1:])
prefix, platform = wheel.stem.rsplit("-", 1)
assert re.fullmatch(r"rm2k_lib-[^-]+-cp310-abi3", prefix), wheel.name
if sys.platform == "win32":
    assert platform == "win_amd64", wheel.name
else:
    assert platform in {"manylinux_2_28_x86_64", "musllinux_1_2_x86_64"}, wheel.name
with ZipFile(wheel) as archive:
    license_file, = (name for name in archive.namelist() if name.endswith("/licenses/LICENSE.txt"))
    assert archive.read(license_file).splitlines() == Path("python/LICENSE.txt").read_bytes().splitlines()
    for name in ("rm2k/py.typed", "rm2k/rpg/__init__.py", "rm2k/_native.pyi"):
        assert name in archive.namelist(), name
