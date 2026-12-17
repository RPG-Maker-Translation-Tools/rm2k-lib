# C API tests

Run commands from the repository root.

[`c_api.c`](c_api.c) calls the library from C11. It checks invalid arguments, truncated input, diagnostics, engine detection and chunk and list traversal. The [unit tests](../src/tests.rs) cover handles, buffers, null arguments, diagnostic reporting and borrowed walkers from Rust.

```sh
cargo test --locked -p rm2k-capi --lib
```

To run `c_api.c`, build the static library and generate its header with [cbindgen](https://github.com/mozilla/cbindgen), which expands the file-type macro (`parse.expand` in `capi/cbindgen.toml`) and so needs a nightly toolchain.

```sh
cargo build --locked -p rm2k-capi
cbindgen --config capi/cbindgen.toml --crate rm2k-capi --output target/capi/rm2k/rm2k.h
```

**Linux and macOS**

```sh
cc -std=c11 -Itarget/capi capi/tests/c_api.c target/debug/librm2k.a -lpthread -ldl -lm -o target/capi/c_api
./target/capi/c_api tests/fixtures
```

**Windows** (GNU toolchain, including GNU LLVM). For MSVC, replace `librm2k.a` with `rm2k.lib`.

```powershell
clang -std=c11 -Itarget/capi capi/tests/c_api.c target/debug/librm2k.a -o target/capi/c_api.exe -lws2_32 -luserenv -lntdll -lbcrypt -lsynchronization
./target/capi/c_api.exe tests/fixtures
```

Omit the directory for standalone checks. Passing `tests/fixtures` or a game directory adds a byte-for-byte database round trip and scans available maps from `Map0001.lmu` through `Map0008.lmu`. These checks expect at least one actor and events with commands in each map tested.
