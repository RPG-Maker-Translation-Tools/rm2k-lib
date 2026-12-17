# rm2k-capi

C bindings for [`rm2k-lib`](..).

## Installation

Download the `std` or `nostd` archive for your platform (`rm2k-<target>-<std|nostd>.tar.gz`) from [Releases](https://github.com/RPG-Maker-Translation-Tools/rm2k-lib/releases/latest), or install from the repository root with [cargo-c](https://github.com/lu-zero/cargo-c).

```sh
cargo cinstall --release -p rm2k-capi --prefix=/usr/local
```

## Usage

[`basic.c`](examples/basic.c) - Rename the first actor in a database, serialize it and reload the result. The replacement fits the existing name field.

From `capi/` with the installed library on the search path, compile and run the C17 application.

```sh
cc -std=c17 examples/basic.c $(pkg-config --cflags --libs rm2k) -o basic
./basic RPG_RT.ldb edited.ldb
```

See the [examples](examples/README.md) and [tests](tests/README.md) for commands and required inputs.

### Edit a database

Load a database from a byte buffer. A failed load or save returns `NULL`. Pass the original engine and preserve the header when round-tripping.

```c
Rm2kDatabase* db = rm2k_database_load(bytes, size, NULL, NULL);
if (db) {
    size_t length = 0;
    uint8_t* edited = rm2k_database_save(db, rm2k_database_engine(db), true, &length);
    if (edited) rm2k_buffer_free(edited, length);
    rm2k_database_free(db);
}
```

### Edit maps and saves

Set the action trigger and switch condition with `rm2k_map_set_page_trigger`, then use `rm2k_map_insert_command` to [add a message](examples/add_message.c). Use the engine from the adjacent `RPG_RT.ldb` when saving [maps](examples/edit_map.c), [map trees](examples/edit_tree_map.c) or [saves](examples/edit_save.c).

### Inspect chunks and stream output

Initialize an iterator with its `_init` function before advancing it with `rm2k_chunk_iter_next`; zero-filled memory is not an initialized iterator. A failed `_init` returns `false` and leaves an empty iterator. For event text, [scan command lists](examples/dump_text.c) with `rm2k_command_lists_next`. See [walking chunks](examples/walk_chunks.c) and [building a record](examples/custom_record.c).

Pass a write callback to `rm2k_database_write` to serialize directly to a file. See [streaming a database](examples/stream_save.c).

### Runtime callbacks

Build with `cargo build --release --no-default-features -p rm2k-capi`.

Call `rm2k_set_allocator(host_alloc, host_free)` before any other library call to use a custom allocator in either build. It returns `true` once and `false` for a missing callback or repeated registration. With `std`, the system allocator is the default. Without `std`, register before any allocating operation. Serialize registration and finish it before any thread uses the Rust global allocator. No allocations may be outstanding. Both callbacks must remain valid for the life of the process, work on every calling thread and never unwind or reenter the library.

- `uint8_t *host_alloc(size_t size, size_t align)` (`Rm2kAllocFn`) returns at least `size` writable bytes aligned to `align` (a power of two), or `NULL` on failure. Live allocations must not overlap. Allocation failure can terminate the program.
- `void host_free(uint8_t *ptr, size_t size, size_t align)` (`Rm2kFreeFn`) receives the original pointer, size and alignment and returns nothing. An arena may defer reclamation until all allocations are released.

See [`to_json.c`](examples/to_json.c).

With `std`, `rm2k_set_panic_handler` does nothing. Without `std`, pass a `void host_panic(void)` callback (`Rm2kPanicFn`) or `NULL` to restore the default. Synchronize handler changes with all library calls and other handler changes. Handlers must remain valid for the life of the process and never return, unwind or reenter the library. The default calls `abort()` on hosted targets and spins on bare metal (`target_os = "none"`).

The API is documented on its declarations in the `rm2k/rm2k.h` header.

## License

Licensed under [WTFPL](https://www.wtfpl.net/).
