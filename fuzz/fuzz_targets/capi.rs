//! Drives the C ABI the way a C caller does. Every loader must accept its input and every save must
//! return without crashing. For a clean load, the save must also load and save to the same bytes;
//! recovered input is exempt, since its output need not be stable. Then every walker is run over
//! the input's body, in every event scope, and every accessor is read, so the sanitizer checks the
//! pointers and lengths they lend out.

use rm2k_capi::{
    RM2K_DIAG_UNKNOWN_CHUNK, RM2K_MAX_VARINT_LEN, Rm2kBytes, Rm2kChunk, Rm2kChunkIter, Rm2kCommandList,
    Rm2kCommandLists, Rm2kDbList, Rm2kDiagnostic, Rm2kDiagnostics, Rm2kEngine, Rm2kError, Rm2kEventCommand,
    Rm2kEventCommands, Rm2kEventScope, Rm2kListItem, Rm2kListWalker, Rm2kNamed, rm2k_buffer_free, rm2k_chunk_find,
    rm2k_chunk_iter_init, rm2k_chunk_iter_next, rm2k_command_lists_init, rm2k_command_lists_next,
    rm2k_database_actor_final_level, rm2k_database_engine, rm2k_database_free, rm2k_database_header,
    rm2k_database_list_get, rm2k_database_list_len, rm2k_database_load, rm2k_database_save, rm2k_database_setup,
    rm2k_database_write, rm2k_decode_varint, rm2k_diagnostic_kind_name, rm2k_diagnostics_count, rm2k_diagnostics_free,
    rm2k_diagnostics_get, rm2k_diagnostics_new, rm2k_encode_varint, rm2k_event_command_param,
    rm2k_event_command_params, rm2k_event_commands_init, rm2k_event_commands_next, rm2k_list_walker_init,
    rm2k_list_walker_next, rm2k_map_free, rm2k_map_header, rm2k_map_insert_command, rm2k_map_load, rm2k_map_save,
    rm2k_map_set_page_trigger, rm2k_save_free, rm2k_save_gold, rm2k_save_header, rm2k_save_load, rm2k_save_save,
    rm2k_save_set_gold, rm2k_split_header, rm2k_tree_map_free, rm2k_tree_map_header, rm2k_tree_map_load,
    rm2k_tree_map_save,
};
use std::{ffi::c_void, hint::black_box, ptr, slice};

/// Copies out the buffer a `*_save` call returned, then frees it. `None` if the save failed.
fn saved(save: impl FnOnce(*mut usize) -> *mut u8) -> Option<Vec<u8>> {
    let mut len = 0usize;
    let ptr = save(&raw mut len);
    if ptr.is_null() {
        return None;
    }
    // SAFETY: `ptr` is a buffer of `len` initialized bytes from a save call, freed once below.
    let bytes = unsafe { slice::from_raw_parts(ptr, len) }.to_vec();
    unsafe { rm2k_buffer_free(ptr, len) };
    Some(bytes)
}

/// Whether a load recovered from a problem other than an unknown chunk, so its input was corrupt.
fn recovered(diagnostics: *const Rm2kDiagnostics) -> bool {
    (0..unsafe { rm2k_diagnostics_count(diagnostics) }).any(|index| {
        let mut diagnostic = Rm2kDiagnostic {
            offset: 0,
            chunk_id: 0,
            kind: 0,
            struct_name: Rm2kBytes {
                data: ptr::null(),
                len: 0,
            },
        };
        let found = unsafe { rm2k_diagnostics_get(diagnostics, index, &raw mut diagnostic) };
        found && diagnostic.kind != RM2K_DIAG_UNKNOWN_CHUNK
    })
}

/// Reads the bytes an accessor lent out, so the sanitizer checks that the pointer and length are valid.
fn touch(bytes: Rm2kBytes) {
    if bytes.len == 0 {
        return;
    }
    // SAFETY: the accessor that produced `bytes` lent `len` readable bytes from a live buffer.
    let lent = unsafe { slice::from_raw_parts(bytes.data, bytes.len) };
    black_box(lent.iter().fold(0u8, |sum, &byte| sum ^ byte));
}

/// Loads and saves for both engines, checking for crashes. Reloading and the stability check run only
/// for a clean load: a recovered load is corrupt input, and its output is not required to be stable.
macro_rules! round_trip {
    ($load:ident, $save:ident, $header:ident, $free:ident, $data:expr $(, |$h:ident| $extra:block)?) => {{
        let mut err = Rm2kError::Ok;
        let diag = rm2k_diagnostics_new();
        let handle = unsafe { $load($data.as_ptr(), $data.len(), diag, &mut err) };
        let corrupt = recovered(diag);
        unsafe { rm2k_diagnostics_free(diag) };
        if !handle.is_null() {
            touch(unsafe { $header(handle) });
            for engine in [Rm2kEngine::R2K, Rm2kEngine::R2K3] {
                let first = saved(|len| unsafe { $save(handle, engine as u8, true, len) });
                if corrupt {
                    continue;
                }
                let first = first.expect("a clean load must save");
                let reloaded = unsafe { $load(first.as_ptr(), first.len(), ptr::null_mut(), &mut err) };
                assert!(!reloaded.is_null(), "own output must load");
                let second =
                    saved(|len| unsafe { $save(reloaded, engine as u8, true, len) }).expect("a clean load must save");
                assert!(first == second, "{engine:?}: save is not stable");
                unsafe { $free(reloaded) };
            }
            $(
                let $h = handle;
                $extra
            )?
            unsafe { $free(handle) };
        }
    }};
}

unsafe extern "C" fn touch_write(ctx: *mut c_void, data: *const u8, len: usize) -> bool {
    touch(Rm2kBytes { data, len });
    if !ctx.is_null() {
        let total = unsafe { &mut *ctx.cast::<usize>() };
        *total = total.saturating_add(len);
    }
    true
}

/// Walks the chunks, the indexed list and the event commands under `body`, reading every
/// parameter of every command, including one past the end.
fn walk_body(body: &[u8], diag: *mut Rm2kDiagnostics) {
    let mut chunks = std::mem::MaybeUninit::<Rm2kChunkIter>::uninit();
    let mut chunk = Rm2kChunk {
        id: 0,
        offset: 0,
        data: Rm2kBytes {
            data: ptr::null(),
            len: 0,
        },
    };
    if unsafe { rm2k_chunk_iter_init(chunks.as_mut_ptr(), body.as_ptr(), body.len(), 0) } {
        while unsafe { rm2k_chunk_iter_next(chunks.as_mut_ptr(), diag, &raw mut chunk) } {
            touch(chunk.data);
        }
    }

    let _ = unsafe { rm2k_chunk_find(body.as_ptr(), body.len(), 0, 0x51, diag, &raw mut chunk) };

    let mut walker = std::mem::MaybeUninit::<Rm2kListWalker>::uninit();
    if unsafe { rm2k_list_walker_init(walker.as_mut_ptr(), body.as_ptr(), body.len(), 0, diag) } {
        let mut item = Rm2kListItem {
            id: 0,
            offset: 0,
            body: Rm2kBytes {
                data: ptr::null(),
                len: 0,
            },
        };
        while unsafe { rm2k_list_walker_next(walker.as_mut_ptr(), diag, &raw mut item) } {
            touch(item.body);
        }
    }

    for scope in [
        Rm2kEventScope::MapEvents,
        Rm2kEventScope::CommonEvents,
        Rm2kEventScope::BattleEvents,
    ] {
        let mut lists = std::mem::MaybeUninit::<Rm2kCommandLists>::uninit();
        if !unsafe { rm2k_command_lists_init(lists.as_mut_ptr(), scope as u8, body.as_ptr(), body.len(), 0, diag) } {
            continue;
        }
        let mut list = Rm2kCommandList {
            owner_id: 0,
            page_id: 0,
            offset: 0,
            commands: Rm2kBytes {
                data: ptr::null(),
                len: 0,
            },
        };
        while unsafe { rm2k_command_lists_next(lists.as_mut_ptr(), diag, &raw mut list) } {
            let mut commands = std::mem::MaybeUninit::<Rm2kEventCommands>::uninit();
            if !unsafe {
                rm2k_event_commands_init(
                    commands.as_mut_ptr(),
                    list.commands.data,
                    list.commands.len,
                    list.offset,
                )
            } {
                continue;
            }
            let mut command = Rm2kEventCommand {
                code: 0,
                indent: 0,
                param_count: 0,
                string: Rm2kBytes {
                    data: ptr::null(),
                    len: 0,
                },
                raw_params: Rm2kBytes {
                    data: ptr::null(),
                    len: 0,
                },
            };
            while unsafe { rm2k_event_commands_next(commands.as_mut_ptr(), diag, &raw mut command) } {
                touch(command.string);
                let count = command.param_count as usize;
                let mut params = vec![0i32; count];
                assert_eq!(
                    unsafe { rm2k_event_command_params(&raw const command, params.as_mut_ptr(), count) },
                    count,
                    "every parameter is read"
                );
                // A short buffer must stop the write at its capacity, which ASan checks.
                let mut short = vec![0i32; count.saturating_sub(1)];
                black_box(unsafe { rm2k_event_command_params(&raw const command, short.as_mut_ptr(), short.len()) });
                assert_eq!(
                    unsafe { rm2k_event_command_params(&raw const command, ptr::null_mut(), count) },
                    0
                );
                for index in (0..count.min(16)).chain([count / 2, count.saturating_sub(1), count]) {
                    let mut value = 0i32;
                    let found = unsafe { rm2k_event_command_param(&raw const command, index, &raw mut value) };
                    assert_eq!(
                        found.then_some(value),
                        params.get(index).copied(),
                        "parameter {index} of {count}"
                    );
                }
            }
        }
    }
}

fn main() {
    afl::fuzz!(|data: &[u8]| run(data));
}

#[allow(clippy::too_many_lines)]
fn run(data: &[u8]) {
    let diag = rm2k_diagnostics_new();

    let mut varint = 0u32;
    black_box(unsafe { rm2k_decode_varint(data.as_ptr(), data.len(), &raw mut varint) });
    black_box(varint);
    let mut encoded = [0u8; RM2K_MAX_VARINT_LEN];
    let written = unsafe { rm2k_encode_varint(varint, encoded.as_mut_ptr()) };
    assert!(written > 0);
    let mut decoded = u32::MAX;
    assert_eq!(
        unsafe { rm2k_decode_varint(encoded.as_ptr(), written, &raw mut decoded) },
        written,
        "encoded varint must decode to its own length"
    );
    assert_eq!(decoded, varint, "varint round trip");

    round_trip!(
        rm2k_database_load,
        rm2k_database_save,
        rm2k_database_header,
        rm2k_database_free,
        data,
        |database| {
            let engine = unsafe { rm2k_database_engine(database) };
            black_box(engine);
            for list in [
                Rm2kDbList::Actors,
                Rm2kDbList::Skills,
                Rm2kDbList::Items,
                Rm2kDbList::Enemies,
                Rm2kDbList::Troops,
                Rm2kDbList::States,
                Rm2kDbList::Classes,
                Rm2kDbList::Animations,
                Rm2kDbList::Chipsets,
                Rm2kDbList::Terrains,
                Rm2kDbList::Attributes,
                Rm2kDbList::CommonEvents,
            ] {
                let count = unsafe { rm2k_database_list_len(database, list as u8) };
                for index in 0..count {
                    let mut named = Rm2kNamed {
                        id: 0,
                        name: Rm2kBytes {
                            data: ptr::null(),
                            len: 0,
                        },
                    };
                    assert!(unsafe { rm2k_database_list_get(database, list as u8, index, &raw mut named) });
                    touch(named.name);
                }
            }
            let mut written = 0usize;
            assert!(unsafe {
                rm2k_database_write(
                    database,
                    engine as u8,
                    true,
                    Some(touch_write),
                    (&raw mut written).cast::<c_void>(),
                )
            });
            black_box(written);
            assert!(unsafe { rm2k_database_setup(database, engine as u8) });
            let mut level = 0i32;
            let actors = unsafe { rm2k_database_list_len(database, Rm2kDbList::Actors as u8) };
            for index in 0..=actors {
                let found = unsafe { rm2k_database_actor_final_level(database, index, &raw mut level) };
                assert_eq!(found, index < actors);
            }
            black_box(level);
        }
    );
    round_trip!(
        rm2k_map_load,
        rm2k_map_save,
        rm2k_map_header,
        rm2k_map_free,
        data,
        |map| {
            black_box(unsafe { rm2k_map_set_page_trigger(map, 0, 0, 1, 1) });
            let params = [1i32, 2];
            black_box(unsafe {
                rm2k_map_insert_command(map, 0, 0, 0, 10110, 0, b"hi".as_ptr(), 2, params.as_ptr(), params.len())
            });
        }
    );
    round_trip!(
        rm2k_tree_map_load,
        rm2k_tree_map_save,
        rm2k_tree_map_header,
        rm2k_tree_map_free,
        data
    );
    round_trip!(
        rm2k_save_load,
        rm2k_save_save,
        rm2k_save_header,
        rm2k_save_free,
        data,
        |save| {
            let gold = unsafe { rm2k_save_gold(save) };
            assert!(unsafe { rm2k_save_set_gold(save, gold.wrapping_add(1)) });
        }
    );

    // The walkers see the same bytes as a file body, after its header.
    let mut header = Rm2kBytes {
        data: ptr::null(),
        len: 0,
    };
    let mut body = Rm2kBytes {
        data: ptr::null(),
        len: 0,
    };
    if unsafe { rm2k_split_header(data.as_ptr(), data.len(), &raw mut header, &raw mut body) } {
        let body = if body.len == 0 {
            &[][..]
        } else {
            unsafe { slice::from_raw_parts(body.data, body.len) }
        };
        walk_body(body, diag);
    }
    // The walkers also see the whole input, as a stream of chunks that does not start with a header.
    walk_body(data, diag);

    let count = unsafe { rm2k_diagnostics_count(diag) };
    for index in 0..count {
        let mut diagnostic = Rm2kDiagnostic {
            offset: 0,
            chunk_id: 0,
            kind: 0,
            struct_name: Rm2kBytes {
                data: ptr::null(),
                len: 0,
            },
        };
        assert!(unsafe { rm2k_diagnostics_get(diag, index, &raw mut diagnostic) });
        assert!(!rm2k_diagnostic_kind_name(diagnostic.kind).is_null());
        touch(diagnostic.struct_name);
    }
    unsafe { rm2k_diagnostics_free(diag) };
}
