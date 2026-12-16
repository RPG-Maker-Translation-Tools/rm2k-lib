# Python examples

Run from the repository root with the package installed (`maturin develop -m python/Cargo.toml --profile python-dev`). Examples that write refuse to overwrite existing files.

## [`basic.py`](basic.py)

Rename the first actor to `Hero` and load the result back.

```sh
python python/examples/basic.py tests/fixtures/RPG_RT.ldb target/edited.ldb
```

## [`edit_map.py`](edit_map.py)

Rename the first event of a map to `Entrance`.

```sh
python python/examples/edit_map.py tests/fixtures/Map0001.lmu target/edited.lmu
```

## [`edit_tree_map.py`](edit_tree_map.py)

Rename the starting map to `Home`.

```sh
python python/examples/edit_tree_map.py tests/fixtures/RPG_RT.lmt target/edited.lmt
```

## [`edit_save.py`](edit_save.py)

Set the party's gold to 500.

```sh
python python/examples/edit_save.py tests/fixtures/Save01.lsd target/edited.lsd
```

## [`custom_record.py`](custom_record.py)

Define a record, write it, read it back and check the compressed integer codec.

```sh
python python/examples/custom_record.py
```

## [`actor_levels.py`](actor_levels.py)

Resolve the actor defaults and print each level cap.

```sh
python python/examples/actor_levels.py tests/fixtures/RPG_RT.ldb
```

## [`add_message.py`](add_message.py)

Insert a message on the first event page. The action button triggers it when switch 7 is on and other conditions hold.

```sh
python python/examples/add_message.py tests/fixtures/Map0001.lmu target/message.lmu
```

## [`stream_save.py`](stream_save.py)

Size a database, then write it straight to a file.

```sh
python python/examples/stream_save.py tests/fixtures/RPG_RT.ldb target/streamed.ldb
```

## [`walk_chunks.py`](walk_chunks.py)

List the top-level fields without building a model.

```sh
python python/examples/walk_chunks.py tests/fixtures/Map0001.lmu
```

## [`dump_text.py`](dump_text.py)

Print every message and choice in a game's maps.

```sh
python python/examples/dump_text.py tests/fixtures
```

## [`to_json.py`](to_json.py)

Write a database as JSON.

```sh
python python/examples/to_json.py tests/fixtures/RPG_RT.ldb target/database.json
```

## [`fixture_check.py`](fixture_check.py)

Round-trip every LCF file under a directory.

```sh
python python/examples/fixture_check.py tests/fixtures
```
