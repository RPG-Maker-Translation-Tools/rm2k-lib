# C API examples

With the library [installed](../README.md#installation), run these from `capi/`. See the [C17 build and run commands](../README.md#getting-started).

The C API has no setters or writers for most single fields, so the renaming examples overwrite a name in place: a longer replacement is cut to the existing field.

## [`basic.c`](basic.c)

Rename the first actor, serialize and reload, the counterpart of `basic.rs`.

```sh
cc -std=c17 examples/basic.c $(pkg-config --cflags --libs rm2k) -o basic
./basic RPG_RT.ldb edited.ldb
```

## [`edit_map.c`](edit_map.c)

Rename the first event of a map.

```sh
cc -std=c17 examples/edit_map.c $(pkg-config --cflags --libs rm2k) -o edit_map
./edit_map Map0001.lmu edited.lmu
```

## [`edit_tree_map.c`](edit_tree_map.c)

Rename the starting map.

```sh
cc -std=c17 examples/edit_tree_map.c $(pkg-config --cflags --libs rm2k) -o edit_tree_map
./edit_tree_map RPG_RT.lmt edited.lmt
```

## [`edit_save.c`](edit_save.c)

Set the party's gold.

```sh
cc -std=c17 examples/edit_save.c $(pkg-config --cflags --libs rm2k) -o edit_save
./edit_save Save01.lsd edited.lsd
```

## [`add_message.c`](add_message.c)

Insert a message on the first event page. The action button triggers it when switch 7 is on and other conditions hold.

```sh
cc -std=c17 examples/add_message.c $(pkg-config --cflags --libs rm2k) -o add_message
./add_message Map0001.lmu edited.lmu
```

## [`actor_levels.c`](actor_levels.c)

Resolve the actor defaults and print each level cap.

```sh
cc -std=c17 examples/actor_levels.c $(pkg-config --cflags --libs rm2k) -o actor_levels
./actor_levels RPG_RT.ldb
```

## [`stream_save.c`](stream_save.c)

Write a database straight to a file.

```sh
cc -std=c17 examples/stream_save.c $(pkg-config --cflags --libs rm2k) -o stream_save
./stream_save RPG_RT.ldb streamed.ldb
```

## [`custom_record.c`](custom_record.c)

Build a record from compressed integers and read it back.

```sh
cc -std=c17 examples/custom_record.c $(pkg-config --cflags --libs rm2k) -o custom_record
./custom_record
```

## [`walk_chunks.c`](walk_chunks.c)

List a file's top-level fields.

```sh
cc -std=c17 examples/walk_chunks.c $(pkg-config --cflags --libs rm2k) -o walk_chunks
./walk_chunks Map0001.lmu
```

## [`dump_text.c`](dump_text.c)

Print messages and choices.

```sh
cc -std=c17 examples/dump_text.c $(pkg-config --cflags --libs rm2k) -o dump_text
./dump_text Map*.lmu
```

## [`fixture_check.c`](fixture_check.c)

Load files, save them back and compare.

```sh
cc -std=c17 examples/fixture_check.c $(pkg-config --cflags --libs rm2k) -o fixture_check
./fixture_check RPG_RT.ldb Map*.lmu RPG_RT.lmt
```

## [`to_json.c`](to_json.c)

The counterpart of `to_json.rs`. Dumps a database's named lists (actors, skills, items, ...) as JSON with [yyjson](https://github.com/ibireme/yyjson) (vendored in `yyjson/`, MIT licensed), using the owned-handle layer only (`Rm2kDatabase` and the list accessors). It is not a dump of every field: the C API has no accessor per field, only the id/name pairs of the twelve named lists.

Names are raw bytes in the game's code page, so each byte is written as the Latin-1 code point of the same value; a consumer who knows the code page recovers the original bytes from the low 8 bits of each code point.

It uses a `no_std` build and registers `malloc`/`free`-backed hooks with `rm2k_set_allocator` first (see [`Runtime callbacks`](../README.md#runtime-callbacks) in the C API README).

```bash
cd capi
cargo cinstall --release --no-default-features --prefix="$PWD/target/capi-install" --libdir="$PWD/target/capi-install/lib"
```

```bash
# Linux/macOS
clang -std=c17 -I target/capi-install/include examples/to_json.c examples/yyjson/yyjson.c \
    -o to_json target/capi-install/lib/librm2k.a -lpthread -ldl -lm
./to_json "/path/to/game/RPG_RT.ldb" out.json

# Windows
clang -std=c17 -I target/capi-install/include examples/to_json.c examples/yyjson/yyjson.c \
    -o to_json.exe target/capi-install/lib/rm2k.lib -lws2_32 -luserenv -lntdll -lbcrypt
./to_json.exe "C:/path/to/game/RPG_RT.ldb" out.json
```
