# Tests

Run commands from the repository root. The tests use generated data or the included [fixtures](fixtures/). No game installation is required.

## Rust

`cargo test` builds and runs the selected tests. Add `--no-run` to build the test binaries only.

```sh
cargo test --locked -p rm2k-lib --all-features
cargo test --locked -p rm2k-lib --no-default-features
```

To run one integration suite, use its name from the table after `--test`. Append a test name to run a single case. Use `-- --list` to list the cases in a suite.

```sh
cargo test -p rm2k-lib --all-features --test golden
cargo test -p rm2k-lib --all-features --test golden golden_map_loads_cleanly_and_saves_byte_for_byte
```

| Suite | Minimum feature | What it checks |
| --- | --- | --- |
| [`wire`](wire.rs) | None | 32-bit and 64-bit compressed integers, encoded lengths, overflow and incomplete input. |
| [`cursor`](cursor.rs) | None | Reading fields, walking chunks and lists, tracking offsets and handling truncated data. |
| [`event`](event.rs) | None | Borrowed event and move commands, parameters, terminators and malformed commands. |
| [`diag`](diag.rs) | None | Diagnostic messages, report order, fixed buffer limits and strict mode. |
| [`engine`](engine.rs) | None | The default engine is RPG Maker 2000. |
| [`sink`](sink.rs) | None | Byte counts, buffer capacity and, with `std`, I/O errors. |
| [`core_tier`](core_tier.rs) | `alloc` | Allocation-free walkers find the expected map, common and battle events in files built with the typed API. |
| [`field`](field.rs) | `alloc` | Primitive fields, borrowed strings, bit arrays, packed arrays and lists. |
| [`raw`](raw.rs) | `alloc` | Equipment, stat curves, command lists, string lists and their size limits. |
| [`schema`](schema.rs) | `alloc` | Generated defaults, companion chunks, flags, enums and preservation of unknown fields. |
| [`file`](file.rs) | `alloc` | Whole-file loaders and writers, header preservation, terminators and strict loading. |
| [`treemap`](treemap.rs) | `alloc` | Map order, active node and stopping at the first malformed entry in strict mode. |
| [`setup`](setup.rs) | `alloc` | Engine-specific actor defaults, stat curve padding and repeated setup. |
| [`owned`](owned.rs) | `alloc` | Detached records outlive their input buffer and preserve the original bytes. |
| [`golden`](golden.rs) | `alloc` | All four independently authored fixtures load cleanly and save byte for byte. |
| [`roundtrip`](roundtrip.rs) | `alloc` | Generated files stay byte-identical after saving, loading and saving again. Also covers damaged input and short output buffers. |
| [`malformed`](malformed.rs) | `alloc` | Regression cases for excessive allocation, oversized counts and malformed chunks. |
| [`serde_tier`](serde_tier.rs) | `serde` | JSON and binary serialization preserve non-UTF-8 text and unknown fields, and reject invalid values. |

### Unit tests and documentation examples

| Source | What it checks | Run |
| --- | --- | --- |
| [Serde](../src/serde/test.rs) | Escaping all byte values, invalid escapes and oversized CBOR input. | `cargo test -p rm2k-lib --features serde --lib` |
| [Rust examples in the docs](../src/lib.rs) | README and API snippets compile or run as marked. | `cargo test -p rm2k-lib --all-features --doc` |

[`common/samples.rs`](common/samples.rs) builds sample maps and commands for `roundtrip`. It has no separate test target.
