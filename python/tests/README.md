# Python tests

Run from the repository root with the package installed (`maturin develop -m python/Cargo.toml --profile python-dev`).

After changing a Rust schema, set `RM2K_GENERATE=1` for `cargo check -p rm2k-python` to regenerate the classes.

## [`test_bindings.py`](test_bindings.py)

Loading, editing, saving, streaming and custom records through the installed package.

```sh
python -m unittest discover -s python/tests
```

## [`check_wheel.py`](check_wheel.py)

Checks a built wheel's tags and contents before release.

```sh
python python/tests/check_wheel.py wheels/*.whl
```
