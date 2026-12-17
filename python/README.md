# rm2k

Python bindings for [`rm2k-lib`](..), imported as `rm2k`.

## Installation

Download the wheel for your platform (`rm2k_lib-<version>-cp310-abi3-<platform>.whl`) from [Releases](https://github.com/RPG-Maker-Translation-Tools/rm2k-lib/releases/latest) and run `python -m pip install <wheel>`. Wheels support GIL-enabled CPython 3.10+ on x86-64 Windows and x86-64 Linux with glibc 2.28+ or musl 1.2+.

To install from source, you need maturin 1.16+. The Python profiles enable panic unwinding.

```sh
maturin develop -m python/Cargo.toml --profile python-dev
python -m unittest discover -s python/tests
```

After changing a Rust schema, set `RM2K_GENERATE=1` for `cargo check -p rm2k-python` to regenerate the classes.

## Usage

[`basic.py`](examples/basic.py) - Rename the first actor and load the saved database back.

From the repository root, run `python python/examples/basic.py RPG_RT.ldb edited.ldb`.

See the [examples](examples/README.md) and [tests](tests/README.md) for commands and required inputs.

### Edit a database

`Database.load(data, strict=True)` rejects malformed records. Names are bytes in the game’s encoding. Edit the model and call `db.dump(output, db.engine, preserve_header=True)` with a binary writer. Catch `Rm2kError` for LCF failures. A database saves for its own engine by default; maps, map trees and saves require one.

### Edit maps and saves

Insert an `EventCommand` into the [event page](examples/add_message.py) before dumping the map. Use the engine from the adjacent `RPG_RT.ldb` when saving [maps](examples/edit_map.py), [map trees](examples/edit_tree_map.py) or [saves](examples/edit_save.py).

### Inspect chunks and stream output

Use `Cursor.chunks` to scan fields without loading a model. A record reader can also consume a stream. See [walking chunks](examples/walk_chunks.py) and [building a record](examples/custom_record.py).

Pass a binary writer to `dump` to avoid buffering the complete file. See [streaming a database](examples/stream_save.py).

The API is documented on its declarations in [`bindings/rm2k`](bindings/rm2k/__init__.py).

## License

Licensed under [WTFPL](https://www.wtfpl.net/).
