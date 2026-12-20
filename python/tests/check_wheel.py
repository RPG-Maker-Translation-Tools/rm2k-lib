"""Validate the single CI wheel before publishing it as a build artifact."""

import sys
from email.parser import BytesParser
from pathlib import Path
from zipfile import ZipFile

if sys.version_info >= (3, 11):
    import tomllib
else:
    import tomli as tomllib  # the wheel job runs on Python 3.10


wheel, = map(Path, sys.argv[1:])
version = tomllib.loads(Path("Cargo.toml").read_text())["workspace"]["package"]["version"]
prefix = f"rm2k_lib-{version}-cp310-abi3-"
assert wheel.name.startswith(prefix), wheel
platform = wheel.stem[len(prefix):]
if sys.platform == "win32":
    assert platform == "win_amd64", platform
else:
    assert platform in {"manylinux_2_28_x86_64", "musllinux_1_2_x86_64"}, platform
with ZipFile(wheel) as archive:
    files = archive.namelist()
    license_file, = (name for name in files if name.endswith("/licenses/LICENSE.txt"))
    assert archive.read(license_file).splitlines() == Path("python/LICENSE.txt").read_bytes().splitlines()
    for name in ("rm2k/py.typed", "rm2k/rpg/__init__.py", "rm2k/_native.pyi"):
        assert name in files, name
    metadata = BytesParser().parsebytes(archive.read(f"rm2k_lib-{version}.dist-info/METADATA"))
    assert metadata["Version"] == version
    assert metadata["Requires-Python"] == ">=3.10"
    assert "Requires-Dist" not in metadata
