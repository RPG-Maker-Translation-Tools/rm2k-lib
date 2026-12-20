# Examples

Run these commands from the repository root. Try the included [fixtures](../tests/fixtures/) first, or replace the input paths with your own files.

The four editing examples load a file, change one value, write a new file and reload it to check the edit. The map, map tree and save examples read `RPG_RT.ldb` beside the input file to select the engine. They use `StrictSink` to stop on the first diagnostic and `File::create_new` to prevent overwrites. Choose a fresh output path for each run.

## [`basic.rs`](basic.rs)

Renames the first actor to `Hero`. The same flow as the [README](../README.md#usage).

```sh
cargo run --example basic -- tests/fixtures/RPG_RT.ldb target/edited.ldb
```

## [`edit_map.rs`](edit_map.rs)

Renames the first event of a map to `Entrance`.

```sh
cargo run --example edit_map -- tests/fixtures/Map0001.lmu target/edited.lmu
```

## [`edit_tree_map.rs`](edit_tree_map.rs)

Finds the starting map by ID and renames it to `Home`.

```sh
cargo run --example edit_tree_map -- tests/fixtures/RPG_RT.lmt target/edited.lmt
```

## [`edit_save.rs`](edit_save.rs)

Sets the party's gold to 500.

```sh
cargo run --example edit_save -- tests/fixtures/Save01.lsd target/edited.lsd
```

## [`custom_record.rs`](custom_record.rs)

Defines a record with `lcf_struct!`, writes it, reads it back and encodes one compressed integer.

```sh
cargo run --example custom_record
```

## [`add_message.rs`](add_message.rs)

Insert a message on the first event page. The action button triggers it when switch 7 is on and other conditions hold. The engine comes from the `RPG_RT.ldb` beside the map.

```sh
cargo run --example add_message -- tests/fixtures/Map0001.lmu target/message.lmu
```

## [`actor_levels.rs`](actor_levels.rs)

Loads a database, detaches it from the file buffer, resolves the actor defaults and prints each actor's level cap.

```sh
cargo run --example actor_levels -- tests/fixtures/RPG_RT.ldb
```

## [`stream_save.rs`](stream_save.rs)

Sizes a database, then writes it straight to a file through `std::io`.

```sh
cargo run --example stream_save -- tests/fixtures/RPG_RT.ldb target/streamed.ldb
```

## [`walk_chunks.rs`](walk_chunks.rs)

Lists the top-level fields of a database, map or save without allocating.

```sh
cargo run --example walk_chunks -- tests/fixtures/Map0001.lmu
```

## [`fixture_check.rs`](fixture_check.rs)

Byte-exact round-trip check against real RPG Maker games: loads every `.ldb`/`.lmu`/`.lmt`/`.lsd` under a directory (recursively), writes it straight back out, and compares bytes. Nothing is written to disk.

```bash
cargo run --release --example fixture_check -- "/path/to/games"
```

Each file is reported as `EXACT`, `DIFFERS` (parsed, but the output differs; the first differing offset is shown) or `FAILED` (could not be parsed). Only `DIFFERS`/`FAILED` lines and the summary print unless `VERBOSE=1`. Diagnostics recovered while parsing (see [Leniency](../README.md#leniency)) are tallied after the summary; they are expected on real files. The exit code is `1` if anything differed or failed, or a directory could not be read, so it works as a CI check.

## [`dump_text.rs`](dump_text.rs)

Prints every message and choice string in a game's maps (`.lmu` files). Common events and battle events in the database are not scanned. It walks each map's event commands with `CommandLists` and `EventCommandIter`, which hand back spans into the file buffer. Strings print as escaped raw bytes, since LCF records no encoding (see [Strings](../README.md#strings)).

```bash
cargo run --release --example dump_text -- "/path/to/game"
```

## [`to_json.rs`](to_json.rs)

Converts a database to JSON with the `serde` tier. Without an output path, JSON goes to stdout. Non-UTF-8 text is written as reversible `\xNN` escapes, so reading the JSON back and saving it with `rm2k::file::save_database` reproduces the original bytes, except that a boolean-array byte other than `0` or `1` comes back as `1`.

```bash
cargo run --release --example to_json --features serde -- game.ldb [out.json]
```
