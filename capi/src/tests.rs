#[path = "../../tests/common/samples.rs"]
mod samples;

use super::*;
use core::{ffi::CStr, mem::MaybeUninit, ptr, slice};
use rm2k::{
    DbStr, DiagKind, Engine, LcfStruct, SaveOpt,
    field::List,
    file,
    raw::EventCommandList,
    rpg::{
        Actor, Animation, Attribute, Chipset, Class, CommonEvent, Database, Enemy, Item, Map, Save, Skill, State,
        Terrain, TreeMap, Troop, TroopPage,
    },
};

fn database_bytes() -> Vec<u8> {
    file::to_vec(|out| {
        file::save_database(
            &Database::defaults(Engine::R2K),
            out,
            Engine::R2K,
            SaveOpt::default(),
            b"",
        )
    })
}

/// The bytes a C-API call lent out. An empty span may carry a null pointer, which `from_raw_parts`
/// forbids, so it is checked first. The caller keeps the lending buffer alive for `'a`.
fn lent<'a>(bytes: Rm2kBytes) -> &'a [u8] {
    if bytes.len == 0 {
        return &[];
    }
    // SAFETY: the call that produced `bytes` lent `len` readable bytes from a buffer the caller still holds.
    unsafe { slice::from_raw_parts(bytes.data, bytes.len) }
}

/// Copies out and frees a buffer a `*_save` call returned.
fn take(ptr: *mut u8, len: usize) -> Vec<u8> {
    assert!(!ptr.is_null(), "save returned no buffer");
    // SAFETY: `ptr` came from a save call that reported `len`, and is freed below, exactly once.
    let bytes = unsafe { slice::from_raw_parts(ptr, len) }.to_vec();
    unsafe { rm2k_buffer_free(ptr, len) };
    bytes
}

fn no_diagnostic() -> Rm2kDiagnostic {
    Rm2kDiagnostic {
        offset: 0,
        chunk_id: 0,
        kind: 0,
        struct_name: Rm2kBytes::EMPTY,
    }
}

#[test]
fn null_and_empty_inputs_are_errors() {
    let mut err = Rm2kError::Ok;
    let handle = unsafe { rm2k_database_load(ptr::null(), 0, ptr::null_mut(), &raw mut err) };
    assert!(handle.is_null());
    assert_eq!(err, Rm2kError::NullArgument);

    let empty: [u8; 0] = [];
    let handle = unsafe { rm2k_map_load(empty.as_ptr(), 0, ptr::null_mut(), &raw mut err) };
    assert!(handle.is_null());
    assert_eq!(err, Rm2kError::UnexpectedEof);
}

#[test]
fn a_failed_init_leaves_an_iterator_that_reads_nothing() {
    let mut iter = MaybeUninit::<Rm2kChunkIter>::uninit();
    // A NULL pointer with a non-zero length is an invalid buffer.
    assert!(!unsafe { rm2k_chunk_iter_init(iter.as_mut_ptr(), ptr::null(), 4, 0) });
    assert!(!unsafe { rm2k_chunk_iter_next(iter.as_mut_ptr(), ptr::null_mut(), ptr::null_mut()) });

    let mut commands = MaybeUninit::<Rm2kEventCommands>::uninit();
    assert!(!unsafe { rm2k_event_commands_init(commands.as_mut_ptr(), ptr::null(), 4, 0) });
    assert!(!unsafe { rm2k_event_commands_next(commands.as_mut_ptr(), ptr::null_mut(), ptr::null_mut()) });

    let mut lists = MaybeUninit::<Rm2kCommandLists>::uninit();
    assert!(!unsafe { rm2k_command_lists_init(lists.as_mut_ptr(), 9, ptr::null(), 0, 0, ptr::null_mut()) });
    assert!(!unsafe { rm2k_command_lists_next(lists.as_mut_ptr(), ptr::null_mut(), ptr::null_mut()) });
}

#[test]
fn null_handles_are_harmless() {
    unsafe {
        rm2k_database_free(ptr::null_mut());
        rm2k_map_free(ptr::null_mut());
        rm2k_tree_map_free(ptr::null_mut());
        rm2k_save_free(ptr::null_mut());
        rm2k_buffer_free(ptr::null_mut(), 0);
        rm2k_diagnostics_free(ptr::null_mut());
    }
    assert_eq!(lent(unsafe { rm2k_database_header(ptr::null()) }), []);
    assert_eq!(unsafe { rm2k_database_engine(ptr::null()) }, Rm2kEngine::R2K);
    assert_eq!(
        unsafe { rm2k_database_list_len(ptr::null(), Rm2kDbList::Actors as u8) },
        0
    );
    assert_eq!(unsafe { rm2k_diagnostics_count(ptr::null()) }, 0);
}

/// A file built with the typed API survives load then save through the C API, byte for byte.
macro_rules! round_trip {
    ($name:ident, $value:expr, $save:path, $load:ident, $save_c:ident, $free:ident) => {
        #[test]
        fn $name() {
            let value = $value;
            let bytes = file::to_vec(|out| $save(&value, out, Engine::R2K, SaveOpt::default(), b""));

            let mut err = Rm2kError::Ok;
            let handle = unsafe { $load(bytes.as_ptr(), bytes.len(), ptr::null_mut(), &mut err) };
            assert_eq!(err, Rm2kError::Ok);
            assert!(!handle.is_null());

            let mut len = 0usize;
            let saved = unsafe { $save_c(handle, Rm2kEngine::R2K as u8, true, &mut len) };
            assert_eq!(take(saved, len), bytes);
            unsafe { $free(handle) };
        }
    };
}

round_trip!(
    round_trips_a_database,
    Database::defaults(Engine::R2K),
    file::save_database,
    rm2k_database_load,
    rm2k_database_save,
    rm2k_database_free
);

round_trip!(
    round_trips_a_map,
    Map::defaults(Engine::R2K),
    file::save_map,
    rm2k_map_load,
    rm2k_map_save,
    rm2k_map_free
);

round_trip!(
    round_trips_a_tree_map,
    TreeMap::defaults(Engine::R2K),
    file::save_tree_map,
    rm2k_tree_map_load,
    rm2k_tree_map_save,
    rm2k_tree_map_free
);

round_trip!(
    round_trips_a_save,
    Save::defaults(Engine::R2K),
    file::save_save,
    rm2k_save_load,
    rm2k_save_save,
    rm2k_save_free
);

#[test]
fn preserve_header_controls_the_magic() {
    let canonical = database_bytes();
    let mut altered = canonical.clone();
    // The length prefix is byte 0, so this turns "LcfDataBase" into "XcfDataBase".
    altered[1] = b'X';

    let mut err = Rm2kError::Ok;
    let handle = unsafe { rm2k_database_load(altered.as_ptr(), altered.len(), ptr::null_mut(), &raw mut err) };
    assert_eq!(err, Rm2kError::Ok);
    assert_eq!(lent(unsafe { rm2k_database_header(handle) }), b"XcfDataBase".as_slice());

    let mut len = 0usize;
    let kept = unsafe { rm2k_database_save(handle, Rm2kEngine::R2K as u8, true, &raw mut len) };
    assert_eq!(take(kept, len), altered);

    let rewritten = unsafe { rm2k_database_save(handle, Rm2kEngine::R2K as u8, false, &raw mut len) };
    assert_eq!(take(rewritten, len), canonical);

    let saved_r2k3 = unsafe { rm2k_database_save(handle, Rm2kEngine::R2K3 as u8, false, &raw mut len) };
    assert!(!take(saved_r2k3, len).is_empty());
    unsafe { rm2k_database_free(handle) };
}

#[test]
fn a_bad_magic_is_reported_and_loading_still_succeeds() {
    let mut bytes = database_bytes();
    bytes[1] = b'X';

    let diag = rm2k_diagnostics_new();
    let mut err = Rm2kError::UnexpectedEof;
    let handle = unsafe { rm2k_database_load(bytes.as_ptr(), bytes.len(), diag, &raw mut err) };
    assert_eq!(err, Rm2kError::Ok);
    assert!(!handle.is_null());

    // The magic is checked before any chunk is read, so it is the first thing reported.
    let count = unsafe { rm2k_diagnostics_count(diag) };
    assert!(count >= 1);
    let mut first = no_diagnostic();
    assert!(unsafe { rm2k_diagnostics_get(diag, 0, &raw mut first) });
    assert_eq!(first.kind, RM2K_DIAG_BAD_MAGIC);
    assert_ne!(lent(first.struct_name), []);
    assert!(!unsafe { rm2k_diagnostics_get(diag, count, &raw mut first) });

    unsafe { rm2k_diagnostics_clear(diag) };
    assert_eq!(unsafe { rm2k_diagnostics_count(diag) }, 0);
    unsafe {
        rm2k_database_free(handle);
        rm2k_diagnostics_free(diag);
    }
}

#[test]
fn kind_names_are_static_and_unknown_codes_are_unknown_chunks() {
    let named = unsafe { CStr::from_ptr(rm2k_diagnostic_kind_name(RM2K_DIAG_BAD_MAGIC)) };
    assert_eq!(named.to_str(), Ok(DiagKind::BadMagic.as_str()));

    let budget = unsafe { CStr::from_ptr(rm2k_diagnostic_kind_name(RM2K_DIAG_ENTRY_BUDGET_EXHAUSTED)) };
    assert_eq!(budget.to_str(), Ok(DiagKind::EntryBudgetExhausted.as_str()));

    let unknown = unsafe { CStr::from_ptr(rm2k_diagnostic_kind_name(u8::MAX)) };
    assert_eq!(unknown.to_str(), Ok(DiagKind::UnknownChunk.as_str()));
}

#[test]
fn every_kind_name_matches_its_diag_kind() {
    for kind in DiagKind::ALL {
        let name = unsafe { CStr::from_ptr(rm2k_diagnostic_kind_name(diag_kind_index(kind))) };
        assert_eq!(name.to_str(), Ok(kind.as_str()));
    }
}

#[cfg_attr(miri, ignore)]
#[test]
fn a_spent_budget_fails_the_load_with_or_without_a_collector() {
    // A million empty events, each two bytes, exceed the struct budget.
    let mut payload = Vec::new();
    let count = 1_000_000u32;
    let mut buf = [0u8; MAX_VARINT_LEN];
    let len = rm2k::wire::encode_varint(count, &mut buf);
    payload.extend_from_slice(&buf[..len]);
    for _ in 0..count {
        payload.extend_from_slice(&[1, 0]);
    }
    let mut file = b"\x0aLcfMapUnit\x51".to_vec();
    let len = rm2k::wire::encode_varint(payload.len() as u32, &mut buf);
    file.extend_from_slice(&buf[..len]);
    file.extend_from_slice(&payload);
    file.push(0);

    for collector in [ptr::null_mut(), rm2k_diagnostics_new()] {
        let mut err = Rm2kError::Ok;
        let handle = unsafe { rm2k_map_load(file.as_ptr(), file.len(), collector, &raw mut err) };
        assert!(handle.is_null());
        assert_eq!(err, Rm2kError::Strict);
        unsafe { rm2k_diagnostics_free(collector) };
    }
}

#[test]
fn the_engine_follows_the_ldb_id() {
    assert_eq!(rm2k_engine_from_ldb_id(2003), Rm2kEngine::R2K3);
    assert_eq!(rm2k_engine_from_ldb_id(2000), Rm2kEngine::R2K);

    let bytes = database_bytes();
    let mut err = Rm2kError::Ok;
    let handle = unsafe { rm2k_database_load(bytes.as_ptr(), bytes.len(), ptr::null_mut(), &raw mut err) };
    assert_eq!(unsafe { rm2k_database_engine(handle) }, Rm2kEngine::R2K);
    unsafe { rm2k_database_free(handle) };
}

#[test]
fn split_header_and_chunk_walks_agree() {
    // A length-prefixed "LcfMapUnit", then one chunk (id 11, payload "z") and the terminator.
    let bytes = b"\x0ALcfMapUnit\x0B\x01z\x00";
    let mut header = Rm2kBytes::EMPTY;
    let mut body = Rm2kBytes::EMPTY;
    assert!(unsafe { rm2k_split_header(bytes.as_ptr(), bytes.len(), &raw mut header, &raw mut body) });
    assert_eq!(lent(header), b"LcfMapUnit".as_slice());
    assert_eq!(lent(body), b"\x0B\x01z\x00".as_slice());

    let mut chunk = Rm2kChunk {
        id: 0,
        offset: 0,
        data: Rm2kBytes::EMPTY,
    };
    assert!(unsafe { rm2k_chunk_find(body.data, body.len, 0, 0x0B, ptr::null_mut(), &raw mut chunk) });
    // The payload sits after the id and length bytes, so its file offset is 2.
    assert_eq!(chunk.offset, 2);
    assert_eq!(lent(chunk.data), b"z".as_slice());
    assert!(!unsafe { rm2k_chunk_find(body.data, body.len, 0, 0x0C, ptr::null_mut(), &raw mut chunk) });

    let mut iter = MaybeUninit::<Rm2kChunkIter>::uninit();
    assert!(unsafe { rm2k_chunk_iter_init(iter.as_mut_ptr(), body.data, body.len, 0) });
    assert!(unsafe { rm2k_chunk_iter_next(iter.as_mut_ptr(), ptr::null_mut(), &raw mut chunk) });
    assert_eq!(chunk.id, 0x0B);
    assert!(!unsafe { rm2k_chunk_iter_next(iter.as_mut_ptr(), ptr::null_mut(), &raw mut chunk) });
}

#[test]
fn an_overrun_chunk_is_cut_short_and_reported() {
    // The chunk claims 9 bytes but only 1 follows.
    let body = b"\x0B\x09a";
    let diag = rm2k_diagnostics_new();

    let mut iter = MaybeUninit::<Rm2kChunkIter>::uninit();
    let mut chunk = Rm2kChunk {
        id: 0,
        offset: 0,
        data: Rm2kBytes::EMPTY,
    };
    assert!(unsafe { rm2k_chunk_iter_init(iter.as_mut_ptr(), body.as_ptr(), body.len(), 0) });
    assert!(unsafe { rm2k_chunk_iter_next(iter.as_mut_ptr(), diag, &raw mut chunk) });
    assert_eq!(lent(chunk.data), b"a".as_slice());
    assert!(!unsafe { rm2k_chunk_iter_next(iter.as_mut_ptr(), diag, &raw mut chunk) });

    assert_eq!(unsafe { rm2k_diagnostics_count(diag) }, 1);
    let mut reported = no_diagnostic();
    assert!(unsafe { rm2k_diagnostics_get(diag, 0, &raw mut reported) });
    assert_eq!(reported.kind, RM2K_DIAG_CHUNK_OVERRUN);
    unsafe { rm2k_diagnostics_free(diag) };
}

#[test]
fn a_list_walker_yields_each_element_and_its_chunks() {
    // Count 1, then element id 5 holding chunk 11 with payload "z".
    let body = b"\x01\x05\x0B\x01z\x00";
    let mut walker = MaybeUninit::<Rm2kListWalker>::uninit();
    assert!(unsafe { rm2k_list_walker_init(walker.as_mut_ptr(), body.as_ptr(), body.len(), 0, ptr::null_mut()) });

    let mut item = Rm2kListItem {
        id: 0,
        offset: 0,
        body: Rm2kBytes::EMPTY,
    };
    assert!(unsafe { rm2k_list_walker_next(walker.as_mut_ptr(), ptr::null_mut(), &raw mut item) });
    assert_eq!(item.id, 5);

    let mut chunks = MaybeUninit::<Rm2kChunkIter>::uninit();
    assert!(unsafe { rm2k_chunk_iter_init(chunks.as_mut_ptr(), item.body.data, item.body.len, item.offset) });
    let mut chunk = Rm2kChunk {
        id: 0,
        offset: 0,
        data: Rm2kBytes::EMPTY,
    };
    assert!(unsafe { rm2k_chunk_iter_next(chunks.as_mut_ptr(), ptr::null_mut(), &raw mut chunk) });
    assert_eq!(chunk.id, 0x0B);
    assert_eq!(lent(chunk.data), b"z".as_slice());

    assert!(!unsafe { rm2k_list_walker_next(walker.as_mut_ptr(), ptr::null_mut(), &raw mut item) });
}

#[test]
fn walks_map_events_through_the_c_api() {
    let map_file = samples::map_with_events();
    let mut header = Rm2kBytes::EMPTY;
    let mut body = Rm2kBytes::EMPTY;
    assert!(unsafe { rm2k_split_header(map_file.as_ptr(), map_file.len(), &raw mut header, &raw mut body) });
    assert_eq!(lent(header), b"LcfMapUnit".as_slice());

    let mut lists = MaybeUninit::<Rm2kCommandLists>::uninit();
    assert!(unsafe {
        rm2k_command_lists_init(
            lists.as_mut_ptr(),
            Rm2kEventScope::MapEvents as u8,
            body.data,
            body.len,
            0,
            ptr::null_mut(),
        )
    });

    let mut seen = Vec::new();
    let mut list = Rm2kCommandList {
        owner_id: 0,
        page_id: 0,
        offset: 0,
        commands: Rm2kBytes::EMPTY,
    };
    while unsafe { rm2k_command_lists_next(lists.as_mut_ptr(), ptr::null_mut(), &raw mut list) } {
        let mut commands = MaybeUninit::<Rm2kEventCommands>::uninit();
        assert!(unsafe {
            rm2k_event_commands_init(
                commands.as_mut_ptr(),
                list.commands.data,
                list.commands.len,
                list.offset,
            )
        });

        let mut command = Rm2kEventCommand {
            code: 0,
            indent: 0,
            param_count: 0,
            string: Rm2kBytes::EMPTY,
            raw_params: Rm2kBytes::EMPTY,
        };
        while unsafe { rm2k_event_commands_next(commands.as_mut_ptr(), ptr::null_mut(), &raw mut command) } {
            seen.push((list.owner_id, list.page_id, command.code, lent(command.string).to_vec()));

            // `samples::command` gives every command the parameters 1 and 2, and no third.
            assert_eq!(command.param_count, 2);
            let mut value = 0i32;
            assert!(unsafe { rm2k_event_command_param(&raw const command, 0, &raw mut value) });
            assert_eq!(value, 1);
            assert!(unsafe { rm2k_event_command_param(&raw const command, 1, &raw mut value) });
            assert_eq!(value, 2);
            assert!(!unsafe { rm2k_event_command_param(&raw const command, 2, &raw mut value) });
        }
    }

    assert_eq!(
        seen,
        [
            (7, 1, 10110, b"page one".to_vec()),
            (7, 2, 10110, b"page two".to_vec()),
            (9, 1, 10110, vec![0x82, 0xA0, 0x82, 0xA2]),
        ]
    );
}

#[test]
fn incomplete_allocator_registration_keeps_the_system_allocator() {
    assert!(!unsafe { rm2k_set_allocator(None, None) });
    unsafe { rm2k_set_panic_handler(None) };
    let bytes = database_bytes();
    let mut err = Rm2kError::Ok;
    let handle = unsafe { rm2k_database_load(bytes.as_ptr(), bytes.len(), ptr::null_mut(), &raw mut err) };
    assert!(!handle.is_null());
    unsafe { rm2k_database_free(handle) };
}

#[test]
fn every_read_error_maps_to_its_code() {
    assert_eq!(
        Rm2kError::from(ReadError::UnexpectedEof { offset: 0 }),
        Rm2kError::UnexpectedEof
    );
    let diagnostic = Diagnostic {
        offset: 0,
        chunk_id: 0,
        struct_name: "",
        kind: DiagKind::BadMagic,
    };
    assert_eq!(Rm2kError::from(ReadError::Strict(diagnostic)), Rm2kError::Strict);
}

#[test]
fn an_empty_run_is_null_and_is_accepted_back() {
    assert!(Rm2kBytes::new(&[]).data.is_null());

    let mut iter = Rm2kChunkIter { _opaque: [0; 8] };
    assert!(unsafe { rm2k_chunk_iter_init(&raw mut iter, ptr::null(), 0, 0) });
    assert!(!unsafe { rm2k_chunk_iter_next(&raw mut iter, ptr::null_mut(), ptr::null_mut()) });
    // NULL with a non-zero length is still a caller error.
    assert!(!unsafe { rm2k_chunk_iter_init(&raw mut iter, ptr::null(), 1, 0) });
}

#[test]
fn engines_convert_both_ways() {
    assert_eq!(Rm2kEngine::from(Engine::R2K), Rm2kEngine::R2K);
    assert_eq!(Rm2kEngine::from(Engine::R2K3), Rm2kEngine::R2K3);
    assert_eq!(Engine::from(Rm2kEngine::R2K), Engine::R2K);
    assert_eq!(Engine::from(Rm2kEngine::R2K3), Engine::R2K3);
}

#[test]
fn every_diagnostic_kind_has_its_own_code() {
    let pairs = [
        (DiagKind::UnknownChunk, RM2K_DIAG_UNKNOWN_CHUNK),
        (DiagKind::ShortChunk, RM2K_DIAG_SHORT_CHUNK),
        (DiagKind::TrailingBytes, RM2K_DIAG_TRAILING_BYTES),
        (DiagKind::BadVarint, RM2K_DIAG_BAD_VARINT),
        (DiagKind::ChunkOverrun, RM2K_DIAG_CHUNK_OVERRUN),
        (DiagKind::BadMagic, RM2K_DIAG_BAD_MAGIC),
        (DiagKind::EventListCorrupt, RM2K_DIAG_EVENT_LIST_CORRUPT),
        (DiagKind::RaggedArray, RM2K_DIAG_RAGGED_ARRAY),
        (DiagKind::EntryBudgetExhausted, RM2K_DIAG_ENTRY_BUDGET_EXHAUSTED),
        (DiagKind::DuplicateChunk, RM2K_DIAG_DUPLICATE_CHUNK),
        (DiagKind::LossyValue, RM2K_DIAG_LOSSY_VALUE),
    ];
    for (kind, code) in pairs {
        assert_eq!(diag_kind_index(kind), code);
    }

    // The mapping above does not stop two kinds sharing a constant, and `DiagKind::ALL` keeps this
    // table from silently missing a kind.
    assert_eq!(pairs.len(), DiagKind::ALL.len());
    let mut codes: Vec<u8> = DiagKind::ALL.iter().map(|&kind| diag_kind_index(kind)).collect();
    codes.sort_unstable();
    codes.dedup();
    assert_eq!(codes.len(), DiagKind::ALL.len(), "every kind needs its own code");
}

#[test]
fn diagnostics_refuse_a_null_output_and_clear_through_null() {
    let mut bad = database_bytes();
    bad[1] = b'X';
    let diag = rm2k_diagnostics_new();
    let mut err = Rm2kError::Ok;
    let handle = unsafe { rm2k_database_load(bad.as_ptr(), bad.len(), diag, &raw mut err) };
    assert!(unsafe { rm2k_diagnostics_count(diag) } >= 1);

    assert!(!unsafe { rm2k_diagnostics_get(diag, 0, ptr::null_mut()) });
    unsafe { rm2k_diagnostics_clear(ptr::null_mut()) };
    assert!(unsafe { rm2k_diagnostics_count(diag) } >= 1);

    unsafe {
        rm2k_database_free(handle);
        rm2k_diagnostics_free(diag);
    }
}

#[test]
fn loads_accept_a_null_error_out_and_saves_refuse_a_null_length_out() {
    let bytes = database_bytes();
    let handle = unsafe { rm2k_database_load(bytes.as_ptr(), bytes.len(), ptr::null_mut(), ptr::null_mut()) };
    assert!(!handle.is_null());

    let mut len = 0usize;
    let engine = Rm2kEngine::R2K as u8;
    // A buffer without its length could never be freed.
    assert!(unsafe { rm2k_database_save(handle, engine, true, ptr::null_mut()) }.is_null());
    assert!(unsafe { rm2k_database_save(ptr::null(), engine, true, &raw mut len) }.is_null());
    unsafe { rm2k_database_free(handle) };
}

#[test]
fn an_integer_no_c_enum_names_fails_the_call() {
    let bytes = database_bytes();
    let handle = unsafe { rm2k_database_load(bytes.as_ptr(), bytes.len(), ptr::null_mut(), ptr::null_mut()) };

    let mut len = 0usize;
    assert!(unsafe { rm2k_database_save(handle, u8::MAX, true, &raw mut len) }.is_null());
    assert_eq!(unsafe { rm2k_database_list_len(handle, u8::MAX) }, 0);
    let mut named = Rm2kNamed {
        id: 0,
        name: Rm2kBytes::EMPTY,
    };
    assert!(!unsafe { rm2k_database_list_get(handle, u8::MAX, 0, &raw mut named) });
    let mut lists = MaybeUninit::<Rm2kCommandLists>::uninit();
    assert!(!unsafe { rm2k_command_lists_init(lists.as_mut_ptr(), u8::MAX, ptr::null(), 0, 0, ptr::null_mut()) });
    unsafe { rm2k_database_free(handle) };
}

#[test]
fn header_accessors_return_the_magic_each_loader_read() {
    // The magic is a one-byte length, then the bytes it names.
    fn magic(file: &[u8]) -> &[u8] {
        &file[1..=usize::from(file[0])]
    }

    let map =
        file::to_vec(|out| file::save_map(&Map::defaults(Engine::R2K), out, Engine::R2K, SaveOpt::default(), b""));
    let tree = file::to_vec(|out| {
        file::save_tree_map(
            &TreeMap::defaults(Engine::R2K),
            out,
            Engine::R2K,
            SaveOpt::default(),
            b"",
        )
    });
    let save =
        file::to_vec(|out| file::save_save(&Save::defaults(Engine::R2K), out, Engine::R2K, SaveOpt::default(), b""));

    let mut err = Rm2kError::Ok;
    let map_handle = unsafe { rm2k_map_load(map.as_ptr(), map.len(), ptr::null_mut(), &raw mut err) };
    let tree_handle = unsafe { rm2k_tree_map_load(tree.as_ptr(), tree.len(), ptr::null_mut(), &raw mut err) };
    let save_handle = unsafe { rm2k_save_load(save.as_ptr(), save.len(), ptr::null_mut(), &raw mut err) };
    assert_eq!(lent(unsafe { rm2k_map_header(map_handle) }), magic(&map));
    assert_eq!(lent(unsafe { rm2k_tree_map_header(tree_handle) }), magic(&tree));
    assert_eq!(lent(unsafe { rm2k_save_header(save_handle) }), magic(&save));
    unsafe {
        rm2k_map_free(map_handle);
        rm2k_tree_map_free(tree_handle);
        rm2k_save_free(save_handle);
    }

    assert_eq!(lent(unsafe { rm2k_map_header(ptr::null()) }), []);
    assert_eq!(lent(unsafe { rm2k_tree_map_header(ptr::null()) }), []);
    assert_eq!(lent(unsafe { rm2k_save_header(ptr::null()) }), []);
}

/// Adds one entry to the database list `list` names. Exhaustive on purpose: a new `Rm2kDbList` variant does
/// not compile until it is handled here.
fn add_entry(db: &mut Database<'static>, list: Rm2kDbList, id: i32, name: &str) {
    macro_rules! add {
        ($field:ident, $ty:ident) => {{
            let mut entry = $ty::defaults(Engine::R2K);
            entry.id = id;
            entry.name = DbStr::from_vec(name.as_bytes().to_vec());
            db.$field.push(entry);
        }};
    }
    match list {
        Rm2kDbList::Actors => add!(actors, Actor),
        Rm2kDbList::Skills => add!(skills, Skill),
        Rm2kDbList::Items => add!(items, Item),
        Rm2kDbList::Enemies => add!(enemies, Enemy),
        Rm2kDbList::Troops => add!(troops, Troop),
        Rm2kDbList::States => add!(states, State),
        Rm2kDbList::Classes => add!(classes, Class),
        Rm2kDbList::Animations => add!(animations, Animation),
        Rm2kDbList::Chipsets => add!(chipsets, Chipset),
        Rm2kDbList::Terrains => add!(terrains, Terrain),
        Rm2kDbList::Attributes => add!(attributes, Attribute),
        Rm2kDbList::CommonEvents => add!(commonevents, CommonEvent),
    }
}

#[test]
fn every_named_list_is_reachable_and_refuses_a_null_output() {
    let lists = [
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
    ];
    // One entry per list, with an id and a name of its own, so a list read from the wrong field shows.
    let mut db = Database::defaults(Engine::R2K);
    for (id, list) in (1..).zip(lists) {
        add_entry(&mut db, list, id, &format!("{list:?}"));
    }
    // 2003, since the class list is not written for 2000.
    let bytes = file::to_vec(|out| file::save_database(&db, out, Engine::R2K3, SaveOpt::default(), b""));

    let mut err = Rm2kError::Ok;
    let handle = unsafe { rm2k_database_load(bytes.as_ptr(), bytes.len(), ptr::null_mut(), &raw mut err) };
    for (id, list) in (1..).zip(lists) {
        assert_eq!(unsafe { rm2k_database_list_len(handle, list as u8) }, 1, "{list:?}");
        let mut named = Rm2kNamed {
            id: 0,
            name: Rm2kBytes::EMPTY,
        };
        assert!(
            unsafe { rm2k_database_list_get(handle, list as u8, 0, &raw mut named) },
            "{list:?}"
        );
        assert_eq!(named.id, id, "{list:?}");
        assert_eq!(lent(named.name), format!("{list:?}").as_bytes(), "{list:?}");
        assert!(
            !unsafe { rm2k_database_list_get(handle, list as u8, 1, &raw mut named) },
            "{list:?}"
        );
        assert!(
            !unsafe { rm2k_database_list_get(handle, list as u8, 0, ptr::null_mut()) },
            "{list:?}"
        );
    }
    unsafe { rm2k_database_free(handle) };
}

#[test]
fn split_header_refuses_null_and_truncated_input() {
    let mut header = Rm2kBytes::EMPTY;
    let mut body = Rm2kBytes::EMPTY;
    assert!(!unsafe { rm2k_split_header(ptr::null(), 0, &raw mut header, &raw mut body) });
    assert!(!unsafe { rm2k_split_header(ptr::null(), 1, &raw mut header, &raw mut body) });

    let empty: [u8; 0] = [];
    assert!(!unsafe { rm2k_split_header(empty.as_ptr(), 0, &raw mut header, &raw mut body) });

    // Announces a 10-byte magic but holds only three bytes of it.
    let truncated = b"\x0ALcf";
    assert!(!unsafe { rm2k_split_header(truncated.as_ptr(), truncated.len(), &raw mut header, &raw mut body) });

    let file = b"\x0ALcfMapUnit\x0B\x01z\x00";
    assert!(unsafe { rm2k_split_header(file.as_ptr(), file.len(), ptr::null_mut(), ptr::null_mut()) });
}

#[test]
fn chunk_and_list_walkers_refuse_null_arguments_and_accept_null_outputs() {
    let chunks = b"\x0B\x01z\x00";
    let mut chunk = Rm2kChunk {
        id: 0,
        offset: 0,
        data: Rm2kBytes::EMPTY,
    };
    let mut iter = MaybeUninit::<Rm2kChunkIter>::uninit();
    assert!(!unsafe { rm2k_chunk_iter_init(ptr::null_mut(), chunks.as_ptr(), chunks.len(), 0) });
    assert!(!unsafe { rm2k_chunk_iter_init(iter.as_mut_ptr(), ptr::null(), 1, 0) });
    assert!(!unsafe { rm2k_chunk_iter_next(ptr::null_mut(), ptr::null_mut(), &raw mut chunk) });
    assert!(!unsafe { rm2k_chunk_find(ptr::null(), 1, 0, 0x0B, ptr::null_mut(), &raw mut chunk) });
    assert!(!unsafe { rm2k_chunk_find(ptr::null(), 0, 0, 0x0B, ptr::null_mut(), &raw mut chunk) });

    assert!(unsafe { rm2k_chunk_iter_init(iter.as_mut_ptr(), chunks.as_ptr(), chunks.len(), 0) });
    assert!(unsafe { rm2k_chunk_iter_next(iter.as_mut_ptr(), ptr::null_mut(), ptr::null_mut()) });
    assert!(unsafe { rm2k_chunk_find(chunks.as_ptr(), chunks.len(), 0, 0x0B, ptr::null_mut(), ptr::null_mut()) });

    let list = b"\x01\x05\x0B\x01z\x00";
    let mut walker = MaybeUninit::<Rm2kListWalker>::uninit();
    assert!(!unsafe { rm2k_list_walker_init(ptr::null_mut(), list.as_ptr(), list.len(), 0, ptr::null_mut()) });
    assert!(!unsafe { rm2k_list_walker_init(walker.as_mut_ptr(), ptr::null(), 1, 0, ptr::null_mut()) });
    assert!(!unsafe { rm2k_list_walker_next(ptr::null_mut(), ptr::null_mut(), ptr::null_mut()) });

    assert!(unsafe { rm2k_list_walker_init(walker.as_mut_ptr(), list.as_ptr(), list.len(), 0, ptr::null_mut()) });
    assert!(unsafe { rm2k_list_walker_next(walker.as_mut_ptr(), ptr::null_mut(), ptr::null_mut()) });
}

/// The map file's body: its one-byte length, the 10-byte `LcfMapUnit` magic, then the chunks.
fn map_body() -> Vec<u8> {
    samples::map_with_events()[11..].to_vec()
}

/// The (owner, page, text) of every command the C walkers find in `body` under `scope`.
fn walk_scope(scope: Rm2kEventScope, body: &[u8]) -> Vec<(i32, i32, Vec<u8>)> {
    let mut seen = Vec::new();
    let mut lists = MaybeUninit::<Rm2kCommandLists>::uninit();
    assert!(unsafe {
        rm2k_command_lists_init(
            lists.as_mut_ptr(),
            scope as u8,
            body.as_ptr(),
            body.len(),
            0,
            ptr::null_mut(),
        )
    });
    let mut list = Rm2kCommandList {
        owner_id: 0,
        page_id: 0,
        offset: 0,
        commands: Rm2kBytes::EMPTY,
    };
    while unsafe { rm2k_command_lists_next(lists.as_mut_ptr(), ptr::null_mut(), &raw mut list) } {
        let mut commands = MaybeUninit::<Rm2kEventCommands>::uninit();
        assert!(unsafe {
            rm2k_event_commands_init(
                commands.as_mut_ptr(),
                list.commands.data,
                list.commands.len,
                list.offset,
            )
        });
        let mut command = Rm2kEventCommand {
            code: 0,
            indent: 0,
            param_count: 0,
            string: Rm2kBytes::EMPTY,
            raw_params: Rm2kBytes::EMPTY,
        };
        while unsafe { rm2k_event_commands_next(commands.as_mut_ptr(), ptr::null_mut(), &raw mut command) } {
            seen.push((list.owner_id, list.page_id, lent(command.string).to_vec()));
        }
    }
    seen
}

#[test]
fn common_events_and_battle_events_are_walked_by_their_scopes() {
    let mut db = Database::defaults(Engine::R2K);
    let mut common = CommonEvent::defaults(Engine::R2K);
    common.id = 3;
    common.event_commands = EventCommandList(vec![samples::command(10110, b"common")]);
    db.commonevents = List(vec![common]);

    let mut troop = Troop::defaults(Engine::R2K);
    troop.id = 2;
    let mut page = TroopPage::defaults(Engine::R2K);
    page.id = 1;
    page.event_commands = EventCommandList(vec![samples::command(10110, b"battle")]);
    troop.pages = List(vec![page]);
    db.troops = List(vec![troop]);

    let mut body = Vec::new();
    db.write_body(&mut body, Engine::R2K).unwrap();

    assert_eq!(
        walk_scope(Rm2kEventScope::CommonEvents, &body),
        vec![(3, 0, b"common".to_vec())]
    );
    assert_eq!(
        walk_scope(Rm2kEventScope::BattleEvents, &body),
        vec![(2, 1, b"battle".to_vec())]
    );
}

#[test]
fn event_walkers_refuse_null_arguments_and_accept_null_outputs() {
    let body = map_body();
    let mut lists = MaybeUninit::<Rm2kCommandLists>::uninit();
    assert!(!unsafe {
        rm2k_command_lists_init(
            ptr::null_mut(),
            Rm2kEventScope::MapEvents as u8,
            body.as_ptr(),
            body.len(),
            0,
            ptr::null_mut(),
        )
    });
    assert!(!unsafe {
        rm2k_command_lists_init(
            lists.as_mut_ptr(),
            Rm2kEventScope::MapEvents as u8,
            ptr::null(),
            1,
            0,
            ptr::null_mut(),
        )
    });
    assert!(!unsafe { rm2k_command_lists_next(ptr::null_mut(), ptr::null_mut(), ptr::null_mut()) });

    assert!(unsafe {
        rm2k_command_lists_init(
            lists.as_mut_ptr(),
            Rm2kEventScope::MapEvents as u8,
            body.as_ptr(),
            body.len(),
            0,
            ptr::null_mut(),
        )
    });
    // The first list with no output still advances the walk.
    assert!(unsafe { rm2k_command_lists_next(lists.as_mut_ptr(), ptr::null_mut(), ptr::null_mut()) });
    let mut list = Rm2kCommandList {
        owner_id: 0,
        page_id: 0,
        offset: 0,
        commands: Rm2kBytes::EMPTY,
    };
    assert!(unsafe { rm2k_command_lists_next(lists.as_mut_ptr(), ptr::null_mut(), &raw mut list) });

    let mut commands = MaybeUninit::<Rm2kEventCommands>::uninit();
    assert!(!unsafe { rm2k_event_commands_init(ptr::null_mut(), body.as_ptr(), body.len(), 0) });
    assert!(!unsafe { rm2k_event_commands_init(commands.as_mut_ptr(), ptr::null(), 1, 0) });
    assert!(!unsafe { rm2k_event_commands_next(ptr::null_mut(), ptr::null_mut(), ptr::null_mut()) });
    assert!(unsafe {
        rm2k_event_commands_init(
            commands.as_mut_ptr(),
            list.commands.data,
            list.commands.len,
            list.offset,
        )
    });
    let mut command = Rm2kEventCommand {
        code: 0,
        indent: 0,
        param_count: 0,
        string: Rm2kBytes::EMPTY,
        raw_params: Rm2kBytes::EMPTY,
    };
    assert!(unsafe { rm2k_event_commands_next(commands.as_mut_ptr(), ptr::null_mut(), &raw mut command) });
    // A parameter read with a null output still succeeds; it just writes nothing.
    assert!(unsafe { rm2k_event_command_param(&raw const command, 0, ptr::null_mut()) });
    // A command read with no output still advances: re-initialise the same list and read it that way.
    assert!(unsafe {
        rm2k_event_commands_init(
            commands.as_mut_ptr(),
            list.commands.data,
            list.commands.len,
            list.offset,
        )
    });
    assert!(unsafe { rm2k_event_commands_next(commands.as_mut_ptr(), ptr::null_mut(), ptr::null_mut()) });

    // A parameter read refuses a null command and a command with no parameter bytes.
    let mut value = 0i32;
    assert!(!unsafe { rm2k_event_command_param(ptr::null(), 0, &raw mut value) });
    let bare = Rm2kEventCommand {
        code: 0,
        indent: 0,
        param_count: 1,
        string: Rm2kBytes::EMPTY,
        raw_params: Rm2kBytes::EMPTY,
    };
    assert!(!unsafe { rm2k_event_command_param(&raw const bare, 0, &raw mut value) });
    let null_params = Rm2kEventCommand {
        code: 0,
        indent: 0,
        param_count: 1,
        string: Rm2kBytes::EMPTY,
        raw_params: Rm2kBytes {
            data: ptr::null(),
            len: 1,
        },
    };
    assert!(!unsafe { rm2k_event_command_param(&raw const null_params, 0, &raw mut value) });
}

#[test]
fn an_event_command_claiming_more_parameters_than_it_holds_stops_at_the_data() {
    let bytes = [0x07u8];
    let command = Rm2kEventCommand {
        code: 0,
        indent: 0,
        param_count: 3,
        string: Rm2kBytes::EMPTY,
        raw_params: Rm2kBytes {
            data: bytes.as_ptr(),
            len: bytes.len(),
        },
    };
    let mut value = -1i32;
    assert!(unsafe { rm2k_event_command_param(&raw const command, 0, &raw mut value) });
    assert_eq!(value, 7);
    value = -1;
    assert!(!unsafe { rm2k_event_command_param(&raw const command, 2, &raw mut value) });
    assert_eq!(value, -1, "a failed read leaves the output alone");

    let one_param = [7u8];
    let one_param_cmd = Rm2kEventCommand {
        code: 1,
        indent: 0,
        param_count: 1,
        string: Rm2kBytes::EMPTY,
        raw_params: Rm2kBytes::new(&one_param),
    };
    let mut single = 0i32;
    assert!(!unsafe { rm2k_event_command_param(&raw const one_param_cmd, 1, &raw mut single) });
}

#[test]
fn all_parameters_are_read_in_one_call() {
    let raw = [5u8, 0x81, 0x00, 7];
    let command = Rm2kEventCommand {
        code: 1,
        indent: 0,
        param_count: 3,
        string: Rm2kBytes::EMPTY,
        raw_params: Rm2kBytes::new(&raw),
    };
    let mut out = [0i32; 4];
    assert_eq!(
        unsafe { rm2k_event_command_params(&raw const command, out.as_mut_ptr(), 4) },
        3
    );
    assert_eq!(out, [5, 128, 7, 0]);
    // A short buffer takes what fits.
    assert_eq!(
        unsafe { rm2k_event_command_params(&raw const command, out.as_mut_ptr(), 2) },
        2
    );
    assert_eq!(
        unsafe { rm2k_event_command_params(&raw const command, ptr::null_mut(), 4) },
        0
    );
    assert_eq!(
        unsafe { rm2k_event_command_params(ptr::null(), out.as_mut_ptr(), 4) },
        0
    );

    let empty_params_cmd = Rm2kEventCommand {
        code: 1,
        indent: 0,
        param_count: 1,
        string: Rm2kBytes::EMPTY,
        raw_params: Rm2kBytes::EMPTY,
    };
    let mut empty_out = [0i32; 2];
    assert_eq!(
        unsafe { rm2k_event_command_params(&raw const empty_params_cmd, empty_out.as_mut_ptr(), 2) },
        0
    );
    let null_params_cmd = Rm2kEventCommand {
        code: 1,
        indent: 0,
        param_count: 1,
        string: Rm2kBytes::EMPTY,
        raw_params: Rm2kBytes {
            data: ptr::null(),
            len: 1,
        },
    };
    assert_eq!(
        unsafe { rm2k_event_command_params(&raw const null_params_cmd, empty_out.as_mut_ptr(), 2) },
        0
    );
}

#[test]
fn edits_reach_the_saved_bytes() {
    let mut map = Map::defaults(Engine::R2K);
    let mut event = rm2k::rpg::Event::defaults(Engine::R2K);
    event.id = 1;
    let mut page = rm2k::rpg::EventPage::defaults(Engine::R2K);
    page.id = 1;
    event.pages.push(page);
    map.events.push(event);
    let bytes = file::to_vec(|out| file::save_map(&map, out, Engine::R2K, SaveOpt::default(), b""));

    unsafe {
        let handle = rm2k_map_load(bytes.as_ptr(), bytes.len(), ptr::null_mut(), ptr::null_mut());
        assert!(!rm2k_map_set_page_trigger(handle, 0, 1, 0, 7));
        assert!(!rm2k_map_set_page_trigger(handle, 0, 0, 5, 7));
        assert!(!rm2k_map_set_page_trigger(handle, 0, 0, 0, -1));
        assert!(rm2k_map_set_page_trigger(handle, 0, 0, 1, 7));
        let text = b"Welcome!";
        let params = [7];
        assert!(rm2k_map_insert_command(
            handle,
            0,
            0,
            0,
            10110,
            0,
            text.as_ptr(),
            text.len(),
            params.as_ptr(),
            1
        ));
        assert!(!rm2k_map_insert_command(
            handle,
            0,
            0,
            9,
            10110,
            0,
            ptr::null(),
            0,
            ptr::null(),
            0
        ));
        assert!(!rm2k_map_insert_command(
            handle,
            1,
            0,
            0,
            10110,
            0,
            ptr::null(),
            0,
            ptr::null(),
            0
        ));
        let mut len = 0;
        let saved = rm2k_map_save(handle, 0, true, &raw mut len);
        let saved = take(saved, len);
        rm2k_map_free(handle);

        let copy = file::load_map(&saved).unwrap().value;
        let page = &copy.events[0].pages[0];
        assert_eq!(page.trigger, rm2k::rpg::enums::EventPageTrigger::TOUCHED);
        assert!(page.condition.flags.switch_a);
        assert_eq!(page.condition.switch_a_id, 7);
        let command = &page.event_commands.0[0];
        assert_eq!((command.code, command.string.as_bytes()), (10110, &text[..]));
        assert_eq!(command.parameters, params);
    }
}

unsafe extern "C" fn append(ctx: *mut core::ffi::c_void, data: *const u8, len: usize) -> bool {
    // SAFETY: the test passes a `Vec<u8>` as `ctx`, and `data` is valid for `len` bytes.
    unsafe { (*ctx.cast::<Vec<u8>>()).extend_from_slice(slice::from_raw_parts(data, len)) };
    true
}

#[test]
fn a_streamed_database_matches_the_saved_one() {
    let bytes = database_bytes();
    unsafe {
        let handle = rm2k_database_load(bytes.as_ptr(), bytes.len(), ptr::null_mut(), ptr::null_mut());
        let mut streamed = Vec::<u8>::new();
        assert!(rm2k_database_write(
            handle,
            0,
            true,
            Some(append),
            (&raw mut streamed).cast()
        ));
        let mut len = 0;
        let saved = rm2k_database_save(handle, 0, true, &raw mut len);
        assert_eq!(streamed, take(saved, len));
        rm2k_database_free(handle);
    }
}

#[test]
fn varints_round_trip() {
    let mut bytes = [0; RM2K_MAX_VARINT_LEN];
    let mut value = 0;
    unsafe {
        let len = rm2k_encode_varint(300, bytes.as_mut_ptr());
        assert_eq!(rm2k_decode_varint(bytes.as_ptr(), len, &raw mut value), len);
        assert_eq!(rm2k_decode_varint(bytes.as_ptr(), len - 1, &raw mut value), 0);
    }
    assert_eq!(value, 300);
}

#[test]
fn uninitialized_out_pointers_are_sound() {
    let mut db = rm2k::rpg::Database::defaults(Engine::R2K);
    let mut actor = rm2k::rpg::Actor::defaults(Engine::R2K);
    actor.id = 1;
    actor.name = rm2k::DbStr::from_bytes(b"Hero");
    db.actors.push(actor);
    let bytes = rm2k::file::to_vec(|out| rm2k::file::save_database(&db, out, Engine::R2K, SaveOpt::default(), b""));
    unsafe {
        let mut err = MaybeUninit::<Rm2kError>::uninit();
        let handle = rm2k_database_load(bytes.as_ptr(), bytes.len(), ptr::null_mut(), err.as_mut_ptr());
        assert!(!handle.is_null());
        assert_eq!(err.assume_init(), Rm2kError::Ok);

        assert!(rm2k_database_setup(handle, 0));
        let mut level = MaybeUninit::<i32>::uninit();
        assert!(rm2k_database_actor_final_level(handle, 0, level.as_mut_ptr()));
        assert!(level.assume_init() > 0);

        let mut named = MaybeUninit::<Rm2kNamed>::uninit();
        assert!(rm2k_database_list_get(
            handle,
            Rm2kDbList::Actors as u8,
            0,
            named.as_mut_ptr()
        ));
        let _ = named.assume_init();

        let mut out_len = MaybeUninit::<usize>::uninit();
        let saved = rm2k_database_save(handle, 0, true, out_len.as_mut_ptr());
        assert!(!saved.is_null());
        rm2k_buffer_free(saved, out_len.assume_init());

        let mut varint_buf = MaybeUninit::<[u8; RM2K_MAX_VARINT_LEN]>::uninit();
        let n = rm2k_encode_varint(300, varint_buf.as_mut_ptr().cast::<u8>());
        let mut decoded = MaybeUninit::<u32>::uninit();
        assert_eq!(
            rm2k_decode_varint(varint_buf.as_ptr().cast::<u8>(), n, decoded.as_mut_ptr()),
            n
        );
        assert_eq!(decoded.assume_init(), 300);

        rm2k_database_free(handle);
    }
}

#[test]
fn streaming_write_never_passes_empty_slices_to_callback() {
    unsafe extern "C" fn assert_non_empty(_ctx: *mut c_void, data: *const u8, len: usize) -> bool {
        assert!(len > 0 && !data.is_null());
        true
    }
    let bytes = database_bytes();
    unsafe {
        let handle = rm2k_database_load(bytes.as_ptr(), bytes.len(), ptr::null_mut(), ptr::null_mut());
        assert!(rm2k_database_write(
            handle,
            0,
            true,
            Some(assert_non_empty),
            ptr::null_mut()
        ));
        rm2k_database_free(handle);
    }
}

#[test]
fn save_gold_getter_and_setter_work() {
    let mut save = rm2k::rpg::Save::defaults(Engine::R2K);
    save.inventory.gold = 123;
    let bytes = rm2k::file::to_vec(|out| rm2k::file::save_save(&save, out, Engine::R2K, SaveOpt::default(), b""));
    unsafe {
        let handle = rm2k_save_load(bytes.as_ptr(), bytes.len(), ptr::null_mut(), ptr::null_mut());
        assert!(!handle.is_null());
        assert_eq!(rm2k_save_gold(handle), 123);
        assert!(rm2k_save_set_gold(handle, 456));
        assert_eq!(rm2k_save_gold(handle), 456);
        rm2k_save_free(handle);
    }
}

#[test]
fn database_write_aborts_on_callback_failure_and_invalid_args() {
    unsafe extern "C" fn fail_immediately(ctx: *mut c_void, _data: *const u8, _len: usize) -> bool {
        // SAFETY: the test passes a `usize` call counter as `ctx`.
        unsafe { *ctx.cast::<usize>() += 1 };
        false
    }

    let bytes = database_bytes();
    unsafe {
        let handle = rm2k_database_load(bytes.as_ptr(), bytes.len(), ptr::null_mut(), ptr::null_mut());
        assert!(!handle.is_null());

        let mut calls = 0usize;
        assert!(!rm2k_database_write(
            handle,
            0,
            true,
            Some(fail_immediately),
            (&raw mut calls).cast()
        ));
        assert_eq!(calls, 1, "write must stop immediately after callback returns false");

        assert!(!rm2k_database_write(
            ptr::null(),
            0,
            true,
            Some(fail_immediately),
            (&raw mut calls).cast()
        ));
        assert!(!rm2k_database_write(handle, 0, true, None, ptr::null_mut()));
        assert!(!rm2k_database_write(
            handle,
            u8::MAX,
            true,
            Some(fail_immediately),
            (&raw mut calls).cast()
        ));
        assert_eq!(calls, 1, "invalid arguments must fail before invoking callback");

        rm2k_database_free(handle);
    }
}

#[test]
fn newer_c_exports_reject_null_zero_and_out_of_range_arguments() {
    unsafe {
        // Varint null pointers and >32-bit overflow (2^32 in 5 bytes).
        assert_eq!(rm2k_encode_varint(300, ptr::null_mut()), 0);
        let mut decoded = 99u32;
        assert_eq!(rm2k_decode_varint(ptr::null(), 1, &raw mut decoded), 0);
        let overflow_5 = [0x90u8, 0x80, 0x80, 0x80, 0x00];
        assert_eq!(
            rm2k_decode_varint(overflow_5.as_ptr(), overflow_5.len(), ptr::null_mut()),
            0
        );
        assert_eq!(
            rm2k_decode_varint(overflow_5.as_ptr(), overflow_5.len(), &raw mut decoded),
            5
        );
        assert_eq!(decoded, 0);

        // Database setup & final_level guards.
        assert!(!rm2k_database_setup(ptr::null_mut(), 0));
        let db_bytes = database_bytes();
        let db = rm2k_database_load(db_bytes.as_ptr(), db_bytes.len(), ptr::null_mut(), ptr::null_mut());
        assert!(!db.is_null());
        assert!(!rm2k_database_setup(db, u8::MAX));
        let mut level = 0i32;
        assert!(!rm2k_database_actor_final_level(ptr::null(), 0, &raw mut level));
        assert!(!rm2k_database_actor_final_level(db, 0, ptr::null_mut()));
        assert!(!rm2k_database_actor_final_level(db, 999, &raw mut level));
        rm2k_database_free(db);

        // Save gold null handle guards.
        assert_eq!(rm2k_save_gold(ptr::null()), 0);
        assert!(!rm2k_save_set_gold(ptr::null_mut(), 50));

        // Map trigger disable (switch_id == 0) and insert_command guards.
        let mut map = Map::defaults(Engine::R2K);
        let mut event = rm2k::rpg::Event::defaults(Engine::R2K);
        event.id = 1;
        let mut page = rm2k::rpg::EventPage::defaults(Engine::R2K);
        page.id = 1;
        event.pages.push(page);
        map.events.push(event);
        let map_bytes = file::to_vec(|out| file::save_map(&map, out, Engine::R2K, SaveOpt::default(), b""));
        let map_handle = rm2k_map_load(map_bytes.as_ptr(), map_bytes.len(), ptr::null_mut(), ptr::null_mut());
        assert!(!map_handle.is_null());

        assert!(!rm2k_map_set_page_trigger(ptr::null_mut(), 0, 0, 0, 1));
        assert!(rm2k_map_set_page_trigger(map_handle, 0, 0, 1, 7));
        assert!(rm2k_map_set_page_trigger(map_handle, 0, 0, 0, 0));

        assert!(!rm2k_map_insert_command(
            ptr::null_mut(),
            0,
            0,
            0,
            10110,
            0,
            ptr::null(),
            0,
            ptr::null(),
            0
        ));
        assert!(!rm2k_map_insert_command(
            map_handle,
            0,
            0,
            0,
            0,
            0,
            ptr::null(),
            0,
            ptr::null(),
            0
        ));
        assert!(!rm2k_map_insert_command(
            map_handle,
            0,
            0,
            0,
            10110,
            0,
            ptr::null(),
            1,
            ptr::null(),
            0
        ));
        assert!(!rm2k_map_insert_command(
            map_handle,
            0,
            0,
            0,
            10110,
            0,
            ptr::null(),
            0,
            ptr::null(),
            1
        ));

        let mut saved_len = 0;
        let saved = rm2k_map_save(map_handle, 0, false, &raw mut saved_len);
        let saved = take(saved, saved_len);
        rm2k_map_free(map_handle);
        let reloaded = file::load_map(&saved).unwrap().value;
        assert!(!reloaded.events[0].pages[0].condition.flags.switch_a);
    }
}
