# rm2k-wasm

WebAssembly bindings for [`rm2k-lib`](..).

## Installation

For browsers, extract `rm2k-wasm.tar.gz` from [Releases](https://github.com/RPG-Maker-Translation-Tools/rm2k-lib/releases/latest) into `wasm/pkg/`. To build either target from the repository root, use [wasm-pack](https://github.com/wasm-bindgen/wasm-pack).

```sh
wasm-pack build wasm --release --target web
wasm-pack build wasm --release --target nodejs --out-dir pkg-node
```

Serve the web build over HTTP and await its default initializer once before calling the API. The Node.js build initializes on import.

## Usage

- [Browser](examples/index.html) - Rename the first actor and reload the saved database. Run `python -m http.server --bind 127.0.0.1 --directory wasm` and open [the example](http://127.0.0.1:8000/examples/).
- [Node.js](examples/basic.mjs) - Rename the first actor to `Hero` and verify the saved database. Run `node wasm/examples/basic.mjs RPG_RT.ldb edited.ldb`.

See the [examples](examples/README.md) and [tests](tests/README.md) for commands and required inputs.

### Edit a database

Edit the returned `value` and supply the original header when saving. Parsing and serialization failures throw JavaScript errors.

```js
const db = api.loadDatabase(bytes);
const value = db.value;
if (value.actors.length) value.actors[0].name = "Hero";
const engine = api.engineFromLdbId(value.system.ldb_id);
const edited = api.saveDatabase(value, engine, true, db.header);
db.free();
```

### Edit maps and saves

Use `loadMap` and `saveMap` to [edit event commands](examples/add_message.mjs). Use the engine from the adjacent `RPG_RT.ldb` when saving [maps](examples/edit_map.mjs), [map trees](examples/edit_tree_map.mjs) or [saves](examples/edit_save.mjs).

### Inspect chunks and stream output

Use `walkChunks` for field boundaries and `decodeVarint` for compressed integers. See [walking chunks](examples/walk_chunks.mjs) and [building a record](examples/custom_record.mjs).

Pass a callback to `saveDatabaseStream` to receive successive byte chunks. See [streaming a database](examples/stream_save.mjs).

The API is documented on its declarations in the generated `rm2k_wasm.d.ts`.

## License

Licensed under [WTFPL](https://www.wtfpl.net/).
