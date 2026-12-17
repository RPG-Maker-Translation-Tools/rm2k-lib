## 2.1.0 [Unreleased]

### Added

- Added `ChunkedSink`, which batches writes for a callback.
- Added `load_*_checked`, which fail like the plain loaders when a load budget drops data but still report to a sink.
- Added `validate` to `Parameters`, `EventCommand` and `MoveCommand`.

### Changed

- Typed `Skill::easyrpg_hp_type` (`SkillHpType`) with its enum newtype.
- Typed `SavePicture::easyrpg_type` (`SavePictureEasyRpgType`) with its enum newtype.
- Typed `SaveEventExecFrame::maniac_event_info` (`EventPageManiacEventInfo`) with its enum newtype.
- Typed `BattlerAnimationItemSkill::pose` (`enums::BattlerAnimationPose`) with its enum newtype.
- Avoided allocating heap defaults for `persist` fields during `body_size`/`write_body`.
- Eliminated double allocation when deserializing `BitArray` via `serde`.
- Charged an event command's parameters to the load's memory budget.
- The plain `load_*` functions now fail with `ReadError::Strict` when a file exhausts the load's memory budget, instead of returning a silently shortened value. The `_with` loaders still keep what fit.
- `ChunkedSink::new` no longer allocates its 64 KiB buffer up front.
- Avoided heap allocations for `System` and `SaveActor`/`SaveMapInfo` `Packed` defaults during sizing, writing, and budget checks.

### Fixed

- Fixed the plain `load_*` functions failing a file that lost nothing but hit the 65,536 diagnostic limit.
- Fixed the C loaders returning a truncated value when a load budget ran out. They now return `RM2K_ERROR_STRICT`.
- Fixed the C library's allocator copying on every `realloc` when no host allocator is registered.
- Fixed the `lcf_flags!` docs describing bits that shift down.
- Fixed `CommandLists` reporting a broken list element twice.
- Fixed `wire::decode_varint` and `wire::decode_varint64` silently dropping high bits on 5-byte values above `u32::MAX` and 10-byte values above `u64::MAX` instead of setting `overflow`.
- Fixed `SavePicture::flags` writing an empty chunk under `Engine::R2K`, which cleared all picture flags on reload.
- Fixed `TreeMap::read_inline` bypassing `STRUCT_BUDGET` on `tree_order`.
- Fixed `TreeMap::read_inline` pushing phantom `0` node IDs when truncated mid-list.
- Fixed `StrictSink` aborts being ignored inside `EventCommandList`, `MoveCommandList` and `StrList` loops.
- Fixed `StrictSink` reporting `BadVarint` when a file's header-length varint overflows.
- Fixed `Parameters::read` emitting 6-7 duplicate `RaggedArray` diagnostics on ragged payloads.
- Fixed `Equipment::read` reporting `ShortChunk` instead of `TrailingBytes` on overlong payloads.
- Fixed `UnknownChunks` skipping any manually added chunk with `id == 0` on save so it cannot terminate the stream early.
- Fixed `STRUCT_BUDGET` not counting nested structs' default heap allocations.
- Fixed `ChunkIter::next` leaving incomplete varint header bytes unconsumed on `ShortChunk`, which caused a duplicate `TrailingBytes` diagnostic on truncated files and nested structs.
- Fixed `LcfStruct::read_stream` skipping duplicate-chunk checks on custom `lcf_struct!` IDs `>= 256`.
- Fixed `LcfStruct::read_stream` leaking `Ctx::base` across calls.
- Fixed `List` and `UnindexedList` reporting `TrailingBytes` on top of `BadVarint` for a negative element count.
- Fixed `lcf_flags!` packing the remaining flags downward when a 2003-only flag is not last. Bits now keep their position, as the reader assumes.

### C API

- Added `rm2k_map_set_page_trigger` to the C API.
- Added `rm2k_database_setup` to the C API.
- Added `rm2k_database_actor_final_level` to the C API.
- Added `rm2k_database_write` to the C API, which calls `write` in chunks of about 64 KiB.
- Added `rm2k_map_insert_command` to the C API.
- Added `rm2k_save_gold` to the C API.
- Added `rm2k_save_set_gold` to the C API.
- Added `rm2k_encode_varint` to the C API.
- Added `rm2k_decode_varint` to the C API.
- Callers must synchronize allocator registration and panic handler changes with library use.
- `rm2k_set_allocator` accepts one callback pair in both builds.
- `rm2k_set_allocator` returns `false` for missing callbacks or repeat calls.
- `rm2k_set_panic_handler(NULL)` restores the default without `std`.
- Fixed the C `_init` functions leaving their walker uninitialized when they failed.
- Fixed C API undefined behaviour when writing to uninitialized out-pointers.
- Fixed C API undefined behaviour when passing `NULL` to `rm2k_set_allocator`/`rm2k_set_panic_handler`.

### WASM

- Added `setupDatabase` to the WASM bindings.
- Added `saveDatabaseStream` to the WASM bindings.
- Added `walkChunks` to the WASM bindings.
- Added `encodeVarint` to the WASM bindings.
- Added `decodeVarint` to the WASM bindings.

### Python

- Added Python bindings.

## 2.0.0

- Added `rm2k_set_panic_handler`. The `no_std` C API no longer hardcodes CPU traps on panic; without a handler, it aborts on hosted targets and spins on bare metal.
- The `no_std` C API no longer requires `abort` on bare-metal targets.
- **Breaking:** Replace `#include <rm2k.h>` with `#include <rm2k/rm2k.h>`.
- Raised the minimum Rust version to 1.85.
- **Breaking:** `DiagSink::should_abort` and `DiagSink::first` are replaced by one method, `latched`. Loading stops and fails when it returns a diagnostic. The old `first` hid the slice method of the same name, so `diagnostics.first()` on a `Vec<Diagnostic>` always returned `None`.
- **Breaking:** Removed `Ctx::reborrow` and `wire::{read_i16_le, read_u32_le, read_i32_le, read_f64_le}`; use the `Cursor` methods.
- **Breaking:** The C API takes `Rm2kEngine`, `Rm2kDbList` and `Rm2kEventScope` arguments as `uint8_t`, and a value they do not name now fails the call instead of being undefined behaviour. C source needs no change.
- **Breaking:** The C API's `rm2k_*_save` functions return `NULL` when `out_len` is `NULL`; the buffer they returned before could not be freed.
- **Breaking:** Removed the unused `ReadError::{BadMagic, VarintOverflow, ChunkOverrun}` variants and the matching `Rm2kError` codes (`2`, `3`, `4`); those conditions have always been reported as recoverable diagnostics.
- Added `DiagKind::LossyValue` (`RM2K_DIAG_LOSSY_VALUE`) for a boolean other than `0` or `1` and for a set bit past a flag bundle's last flag, neither of which saving writes back.
- A negative list count is now reported as `BadVarint` instead of loading as an empty list in silence.
- One load now reports at most 65,536 diagnostics (`DIAG_BUDGET`), the last being `EntryBudgetExhausted`, whose label is now "over a load budget; the rest was dropped".
- `STRUCT_BUDGET` now counts what list elements' defaults allocate, so a crafted chipset list can no longer take several times the budget.
- Deserializing now rejects a move command with a string or parameter its code does not carry, which saving silently dropped.
- Fixed `wire::encode_varint64` dropping the top bit of values from `1 << 63` up.
- Fixed truncated data loading without a diagnostic, which `StrictSink` therefore accepted: a struct or list element missing its terminator, and a list declaring more elements than its payload holds.
- Added `DiagKind::DuplicateChunk` (`RM2K_DIAG_DUPLICATE_CHUNK`) for a repeated chunk, of which only the last is kept. An LDB or LSD ending in a stray zero byte now reports `TrailingBytes`.
- Fixed a move command with a bad string length turning the rest of the string into further commands.
- Event commands, move commands and unknown chunks now count towards `STRUCT_BUDGET`, so a crafted file can no longer expand into gigabytes through them.
- Deserializing now rejects parameter curves of unequal length, event command code `0` and unknown chunk id `0`, which saved into files that read back differently. An unknown chunk whose `anchor` matches no field is now written last instead of being dropped.
- Added the `rm2k_event_command_params` C function, which reads all of a command's parameters in one pass.
- Removed the `thiserror` dependency.
- Fixed data being dropped on load without a diagnostic, which `StrictSink` therefore accepted: extra list elements, bytes after a terminator or a fixed-size field, a cut-off chunk id or move command, and an unterminated event command list.
- Fixed diagnostics from nested structs reporting offsets relative to their chunk instead of the file. `Ctx::base` gives custom field codecs the same offset.
- Fixed binary serde formats such as postcard being unable to read what they wrote. `unknown_chunks` is now always serialized, empty or not.
- Fixed `saveDatabase` (WASM) rejecting a database that had been through `JSON.stringify`.
- Fixed `StrictSink`: `load_*_with` now returns `Err(ReadError::Strict(_))` when a problem is latched instead of returning a partially loaded struct.
- Fixed crafted struct lists (`List<T>`, `UnindexedList<T>`) expanding two-byte wire elements into gigabytes of default structs; a load now caps struct-list memory at `STRUCT_BUDGET` (64 MiB) and reports `EntryBudgetExhausted` past it.
- Fixed the C API's `Rm2kBytes` contract for empty byte spans: `data` is now `NULL` when `len` is `0`, and the zero-copy walkers accept `(NULL, 0)` as an empty buffer.
- Overlong compressed integers inside event commands, move commands and string lists now report `DiagKind::BadVarint` instead of silently becoming `0`.
- `ChunkIter::find` (and `CommandLists`) now keeps the last matching chunk when a chunk id is repeated, matching the typed loader.
- Eliminated redundant sizing passes when saving nested structs.

## 1.2.0

- **Breaking:** C API diagnostics now include the struct each problem was found in, through a new `struct_name` field on `Rm2kDiagnostic`. Rebuild C code against the new `rm2k.h`.
- Added the `rm2k_engine_from_ldb_id` C function and the `engineFromLdbId` WASM function, which classify a raw `system.ldb_id` as RPG Maker 2000 or 2003.
- Fixed saving a map whose event had a corrupt command: the commands after it were lost on the next load, so a second save changed the file. A command with a zero code now ends its event's command list on load, as other corruption already does.
- The C API's `Rm2kEventCommand` field `_params` is now `raw_params`, matching the Rust method. Read parameters through `rm2k_event_command_param` as before.
- Fixed a crafted file making loading allocate gigabytes: a gap marker in a string list could expand to billions of empty entries, and repeating the chunk multiplied the work. A load now produces at most 1,048,576 string-list entries across all its string lists. Entries past that are dropped and reported as `EntryBudgetExhausted`, a new diagnostic kind (`RM2K_DIAG_ENTRY_BUDGET_EXHAUSTED` in the C API).
- Fixed a string list losing its entries after a run of empty entries longer than the chunk it was written in. Loading dropped the run and everything after it, so a save and load changed the file.
- A corrupt gap marker in a string list is now reported as a bad integer instead of being skipped silently.
- The minimum supported Rust version is now 1.81, up from 1.77, because thiserror's no_std build needs it.
- The C API's no_std build now links on Linux. It failed there because of a missing `rust_eh_personality` symbol.
