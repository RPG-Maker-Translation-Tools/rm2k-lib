# rm2k-wasm

WebAssembly bindings for [`rm2k-lib`](..).

## Installation

For browsers, extract `rm2k-wasm.tar.gz` from [Releases](https://github.com/RPG-Maker-Translation-Tools/rm2k-lib/releases/latest) into `wasm/pkg/`. To build either target from the repository root, use [wasm-pack](https://github.com/wasm-bindgen/wasm-pack).

```sh
wasm-pack build wasm --release --target web
wasm-pack build wasm --release --target nodejs --out-dir pkg-node
```

Serve the web build over HTTP and await its default initializer once before calling the API. The Node.js build initializes on import.

## Getting started

- [Browser](examples/index.html) - Rename the first actor and reload the saved database. Run `python -m http.server --bind 127.0.0.1 --directory wasm` and open [the example](http://127.0.0.1:8000/examples/).
- [Node.js](examples/node.mjs) - Rename the first actor to `Hero` and verify the saved database. Run `node wasm/examples/node.mjs RPG_RT.ldb edited.ldb`.

## API

Each loader accepts file bytes and returns a `LoadResult` containing the parsed `value`, original `header` bytes and recoverable `diagnostics`. Unreadable input or a value that cannot be serialized throws an exception.

| File | Read | Write |
| --- | --- | --- |
| Database (.ldb) | `loadDatabase` | `saveDatabase` |
| Map (.lmu) | `loadMap` | `saveMap` |
| Map tree (.lmt) | `loadTreeMap` | `saveTreeMap` |
| Save (.lsd) | `loadSave` | `saveSave` |

Each writer takes `(value, engine, preserve_header, header)` and returns a `Uint8Array`. Pass `true` and the original header for a round trip. `engineFromLdbId(ldb_id)` maps 2003 to `Engine.R2K3` and other IDs to `Engine.R2K`.

## License

Licensed under [WTFPL](https://www.wtfpl.net/).
