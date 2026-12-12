# rm2k-capi

C bindings for [`rm2k-lib`](..).

## Installation

Download the `std` or `nostd` archive for your platform (`rm2k-<target>-<std|nostd>.tar.gz`) from [Releases](https://github.com/RPG-Maker-Translation-Tools/rm2k-lib/releases/latest), or install from the repository root with [cargo-c](https://github.com/lu-zero/cargo-c).

```sh
cargo cinstall --release -p rm2k-capi --prefix=/usr/local
```

## Getting started

[`basic.c`](examples/basic.c) - Rename the first actor in a database, serialize it and reload the result. The replacement fits the existing name field.

From `capi/` with the installed library on the search path, compile and run the C17 application.

```sh
cc -std=c17 examples/basic.c $(pkg-config --cflags --libs rm2k) -o basic
./basic RPG_RT.ldb edited.ldb
```

See also the [JSON exporter](examples/README.md).

### no_std

Build with `cargo build --release --no-default-features -p rm2k-capi`.

Call `rm2k_set_allocator(host_alloc, host_free)` once before any other library call. Keep both callbacks valid for the lifetime of the process. They must work on every calling thread and must never unwind or call back into the library.

- `uint8_t *host_alloc(size_t size, size_t align)` (`Rm2kAllocFn`) returns at least `size` writable bytes aligned to `align` (a power of two), or `NULL` on failure. Live allocations must not overlap. Allocation failure can terminate the program.
- `void host_free(uint8_t *ptr, size_t size, size_t align)` (`Rm2kFreeFn`) receives the original pointer, size and alignment and returns nothing. An arena may defer reclamation until all allocations are released.

See [`to_json.c`](examples/to_json.c).

Optionally call `rm2k_set_panic_handler(host_panic)` once before any other library call. `void host_panic(void)` (`Rm2kPanicFn`) runs on every panic and must never return or unwind. Without it, panics call `abort()` on hosted targets and spin on bare metal (`target_os = "none"`), so hosted targets must provide `abort()`.

## API

Loaders return a handle or `NULL` with an optional `Rm2kError`. Pass an `Rm2kDiagnostics` collector for recoverable issues or `NULL` to discard them. Keep backing storage alive for borrowed `Rm2kBytes`.

| Functions | Behavior |
| --- | --- |
| `rm2k_set_allocator` | Register the host callbacks described above. |
| `rm2k_set_panic_handler` | Register the host panic handler described above. |
| `rm2k_diagnostics_new`, `rm2k_diagnostics_free`, `rm2k_diagnostics_count`, `rm2k_diagnostics_get`, `rm2k_diagnostics_clear`, `rm2k_diagnostic_kind_name` | Create, inspect, clear or dispose of a collector. Indexed reads fill an `Rm2kDiagnostic` or return `false`. Resolve its kind to a name for display. |
| `rm2k_buffer_free` | Release serialized bytes with their original length. |
| `rm2k_database_load`, `rm2k_database_save`, `rm2k_database_free`, `rm2k_database_header` | Read and write `RPG_RT.ldb` through `Rm2kDatabase`. The header accessor returns the original header. Saves take an engine and return owned bytes or `NULL`. |
| `rm2k_map_load`, `rm2k_map_save`, `rm2k_map_free`, `rm2k_map_header` | Apply the same operations to `MapNNNN.lmu` through `Rm2kMap`. |
| `rm2k_tree_map_load`, `rm2k_tree_map_save`, `rm2k_tree_map_free`, `rm2k_tree_map_header` | Read and write the map tree `RPG_RT.lmt` through `Rm2kTreeMap`. |
| `rm2k_save_load`, `rm2k_save_save`, `rm2k_save_free`, `rm2k_save_header` | Read and write `SaveNN.lsd` through `Rm2kSave`. |
| `rm2k_database_engine`, `rm2k_engine_from_ldb_id` | Determine `Rm2kEngine` from a database or a raw LDB ID. |
| `rm2k_database_list_len`, `rm2k_database_list_get` | Select an `Rm2kDbList` and read indexed `Rm2kNamed` IDs and names. |
| `rm2k_split_header`, `rm2k_chunk_iter_init`, `rm2k_chunk_iter_next`, `rm2k_chunk_find` | Split off the header, iterate `Rm2kChunk` records with `Rm2kChunkIter` or look one up by ID. |
| `rm2k_list_walker_init`, `rm2k_list_walker_next` | Walk indexed `Rm2kListItem` records with `Rm2kListWalker`. |
| `rm2k_command_lists_init`, `rm2k_command_lists_next` | Select an `Rm2kEventScope` and walk `Rm2kCommandList` records with `Rm2kCommandLists`. |
| `rm2k_event_commands_init`, `rm2k_event_commands_next`, `rm2k_event_command_params`, `rm2k_event_command_param` | Iterate `Rm2kEventCommand` records with `Rm2kEventCommands` and read all parameters or one by index. The `_next` functions return `false` when no record is available. |

## License

Licensed under [WTFPL](https://www.wtfpl.net/).
