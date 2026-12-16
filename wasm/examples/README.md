# WebAssembly examples

Run from the repository root.

Maps, map trees and saves take their engine from the `RPG_RT.ldb` beside them.

Build the Node.js package once before running a `.mjs` example.

```sh
wasm-pack build wasm --release --target nodejs --out-dir pkg-node
```

[`files.mjs`](files.mjs) reads the engine for them.

## [`basic.mjs`](basic.mjs)

Rename the first actor, the counterpart of `basic.rs`.

```sh
node wasm/examples/basic.mjs RPG_RT.ldb edited.ldb
```

## [`edit_map.mjs`](edit_map.mjs)

Rename the first event of a map.

```sh
node wasm/examples/edit_map.mjs Map0001.lmu edited.lmu
```

## [`edit_tree_map.mjs`](edit_tree_map.mjs)

Rename the starting map.

```sh
node wasm/examples/edit_tree_map.mjs RPG_RT.lmt edited.lmt
```

## [`edit_save.mjs`](edit_save.mjs)

Set the party's gold.

```sh
node wasm/examples/edit_save.mjs Save01.lsd edited.lsd
```

## [`add_message.mjs`](add_message.mjs)

Insert a message on the first event page. The action button triggers it when switch 7 is on and other conditions hold.

```sh
node wasm/examples/add_message.mjs Map0001.lmu edited.lmu
```

## [`actor_levels.mjs`](actor_levels.mjs)

Resolve the actor defaults and print each level cap.

```sh
node wasm/examples/actor_levels.mjs RPG_RT.ldb
```

## [`stream_save.mjs`](stream_save.mjs)

Write a database to a file in chunks.

```sh
node wasm/examples/stream_save.mjs RPG_RT.ldb streamed.ldb
```

## [`walk_chunks.mjs`](walk_chunks.mjs)

List a file's top-level fields.

```sh
node wasm/examples/walk_chunks.mjs Map0001.lmu
```

## [`custom_record.mjs`](custom_record.mjs)

Build a record from compressed integers and read it back.

```sh
node wasm/examples/custom_record.mjs
```

## [`dump_text.mjs`](dump_text.mjs)

Print messages and choices.

```sh
node wasm/examples/dump_text.mjs Game
```

## [`to_json.mjs`](to_json.mjs)

Write a database as JSON, the counterpart of `to_json.rs`.

```sh
node wasm/examples/to_json.mjs RPG_RT.ldb db.json
```

## [`fixture_check.mjs`](fixture_check.mjs)

Round-trip every file under a directory.

```sh
node wasm/examples/fixture_check.mjs Game
```

## [`index.html`](index.html)

Rename the first actor in the browser and reload the saved database. Open <http://127.0.0.1:8000/examples/> after:

```sh
wasm-pack build wasm --release --target web
python -m http.server --bind 127.0.0.1 --directory wasm
```
