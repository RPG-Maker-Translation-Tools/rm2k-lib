use rm2k::{
    Engine, LcfStruct, ReadError, SaveOpt,
    diag::{DiagKind, Diagnostic},
    file::{
        load_database, load_database_with, load_map, load_map_with, load_save, load_tree_map, load_tree_map_with,
        save_database, save_map, save_save, save_tree_map,
    },
    rpg::{Actor, Database, Map, Save, TreeMap},
};

#[test]
fn a_database_round_trips_through_its_header() {
    let mut buf = Vec::new();
    let db = Database::defaults(Engine::R2K);
    save_database(&db, &mut buf, Engine::R2K, SaveOpt::default(), b"").unwrap();

    // Literal, not `wire::LDB_HEADER`: the writer's own constant would hide a typo in it.
    assert_eq!(buf[0], 11);
    assert_eq!(&buf[1..=11], b"LcfDataBase");

    let loaded = load_database(&buf).unwrap();
    assert_eq!(loaded.header, b"LcfDataBase");
    assert_eq!(loaded.value, db);
}

#[test]
fn a_wrong_magic_is_reported_but_still_parses() {
    let mut buf = vec![10u8];
    buf.extend_from_slice(b"NotAnLcfDb");
    buf.push(0);

    let mut diag: Vec<Diagnostic> = Vec::new();
    let loaded = load_database_with(&buf, &mut diag).unwrap();
    assert_eq!(loaded.header, b"NotAnLcfDb");
    assert_eq!(diag[0].kind, DiagKind::BadMagic);
}

#[test]
fn preserve_header_keeps_a_non_canonical_magic() {
    let db = Database::defaults(Engine::R2K);
    let mut buf = Vec::new();
    let opt = SaveOpt { preserve_header: true };
    save_database(&db, &mut buf, Engine::R2K, opt, b"Custom").unwrap();
    assert_eq!(load_database(&buf).unwrap().header, b"Custom");
}

#[test]
fn an_empty_buffer_is_an_error_not_a_panic() {
    assert!(matches!(load_database(&[]), Err(ReadError::UnexpectedEof { .. })));
    assert!(matches!(load_map(&[]), Err(ReadError::UnexpectedEof { .. })));
    assert!(matches!(load_tree_map(&[]), Err(ReadError::UnexpectedEof { .. })));
    assert!(matches!(load_save(&[]), Err(ReadError::UnexpectedEof { .. })));
}

#[test]
fn database_and_save_omit_the_terminating_zero_but_map_does_not() {
    // liblcf's `conditional_zero_writer` quirk (`src/reader_struct_impl.h:97`).
    // The whole file is compared against its parts: the length-prefixed magic as a literal, the body
    // as written by `write_body`, then a zero for a map only. A body can legitimately end in a zero,
    // so only the full byte string says whether a terminator was appended.
    fn expected(magic: &[u8], body: &[u8], zero: bool) -> Vec<u8> {
        let mut out = vec![magic.len() as u8];
        out.extend_from_slice(magic);
        out.extend_from_slice(body);
        if zero {
            out.push(0);
        }
        out
    }

    let mut body = Vec::new();
    Database::defaults(Engine::R2K)
        .write_body(&mut body, Engine::R2K)
        .unwrap();
    let mut buf = Vec::new();
    save_database(
        &Database::defaults(Engine::R2K),
        &mut buf,
        Engine::R2K,
        SaveOpt::default(),
        b"",
    )
    .unwrap();
    assert_eq!(
        buf,
        expected(b"LcfDataBase", &body, false),
        "Database must not append a terminator"
    );

    let mut body = Vec::new();
    Map::defaults(Engine::R2K).write_body(&mut body, Engine::R2K).unwrap();
    let mut buf = Vec::new();
    save_map(
        &Map::defaults(Engine::R2K),
        &mut buf,
        Engine::R2K,
        SaveOpt::default(),
        b"",
    )
    .unwrap();
    assert_eq!(
        buf,
        expected(b"LcfMapUnit", &body, true),
        "Map must append a terminator"
    );

    let mut body = Vec::new();
    Save::defaults(Engine::R2K).write_body(&mut body, Engine::R2K).unwrap();
    let mut buf = Vec::new();
    save_save(
        &Save::defaults(Engine::R2K),
        &mut buf,
        Engine::R2K,
        SaveOpt::default(),
        b"",
    )
    .unwrap();
    assert_eq!(
        buf,
        expected(b"LcfSaveData", &body, false),
        "Save must not append a terminator"
    );
}

#[test]
fn a_tree_map_round_trips() {
    let tree = TreeMap::defaults(Engine::R2K);
    let mut buf = Vec::new();
    save_tree_map(&tree, &mut buf, Engine::R2K, SaveOpt::default(), b"").unwrap();
    let loaded = load_tree_map(&buf).unwrap();
    assert_eq!(loaded.header, b"LcfMapTree");
    assert_eq!(loaded.value, tree);
}

#[test]
fn a_loaded_value_derefs_to_its_contents() {
    let db = Database::defaults(Engine::R2K);
    let mut buf = Vec::new();
    save_database(&db, &mut buf, Engine::R2K, SaveOpt::default(), b"").unwrap();
    let loaded = load_database(&buf).unwrap();
    assert_eq!(loaded.system, db.system);
}

#[test]
fn a_tree_map_with_a_bad_magic_is_reported_but_still_parses() {
    let tree = TreeMap::defaults(Engine::R2K);
    let mut buf = Vec::new();
    let opt = SaveOpt { preserve_header: true };
    save_tree_map(&tree, &mut buf, Engine::R2K, opt, b"Bogus").unwrap();

    let mut diag: Vec<Diagnostic> = Vec::new();
    let loaded = load_tree_map_with(&buf, &mut diag).unwrap();
    assert_eq!(loaded.header, b"Bogus");
    assert_eq!(diag[0].kind, DiagKind::BadMagic);
    assert_eq!(loaded.value, tree);
}

#[test]
fn to_vec_collects_exactly_what_the_save_writes() {
    let db = Database::defaults(Engine::R2K);
    let mut direct = Vec::new();
    save_database(&db, &mut direct, Engine::R2K, SaveOpt::default(), b"").unwrap();

    let via = rm2k::file::to_vec(|out| save_database(&db, out, Engine::R2K, SaveOpt::default(), b""));
    assert_eq!(via, direct);
}

#[test]
fn a_str_list_payload_of_one_empty_entry_is_stable_across_save() {
    // `SaveSystem` (chunk 0x65) holding `maniac_strings` (0x24) with the one-byte payload `[0]`: a single
    // zero-length entry. It must not come back as a zero-length chunk that the next load drops.
    let mut buf = vec![11u8];
    buf.extend_from_slice(b"LcfSaveData");
    buf.extend_from_slice(&[0x65, 3, 0x24, 1, 0]);

    let opt = SaveOpt { preserve_header: true };
    let loaded = load_save(&buf).unwrap();
    assert!(loaded.value.system.maniac_strings.is_empty());

    let mut first = Vec::new();
    save_save(&loaded.value, &mut first, Engine::R2K, opt, loaded.header).unwrap();
    let reloaded = load_save(&first).unwrap();
    let mut second = Vec::new();
    save_save(&reloaded.value, &mut second, Engine::R2K, opt, reloaded.header).unwrap();
    assert_eq!(first, second);
}

#[test]
fn strict_sink_turns_problems_into_errors_across_every_loader() {
    let bad_magic = b"\x05Bogus";
    assert!(matches!(
        load_database_with(bad_magic, &mut rm2k::StrictSink::new()),
        Err(ReadError::Strict(d)) if d.kind == DiagKind::BadMagic
    ));
    assert!(matches!(
        rm2k::file::load_map_with(bad_magic, &mut rm2k::StrictSink::new()),
        Err(ReadError::Strict(d)) if d.kind == DiagKind::BadMagic
    ));
    assert!(matches!(
        load_tree_map_with(bad_magic, &mut rm2k::StrictSink::new()),
        Err(ReadError::Strict(d)) if d.kind == DiagKind::BadMagic
    ));
    assert!(matches!(
        rm2k::file::load_save_with(bad_magic, &mut rm2k::StrictSink::new()),
        Err(ReadError::Strict(d)) if d.kind == DiagKind::BadMagic
    ));

    // Valid `LcfMapTree` magic, then an overlong `maps` count so the problem happens inside the body.
    let mut corrupt_tree = vec![10u8];
    corrupt_tree.extend_from_slice(b"LcfMapTree");
    corrupt_tree.extend_from_slice(&[0x80, 0x80, 0x80, 0x80, 0x80, 0x01]);
    assert!(matches!(
        load_tree_map_with(&corrupt_tree, &mut rm2k::StrictSink::new()),
        Err(ReadError::Strict(d)) if d.kind == DiagKind::BadVarint
    ));
}

#[test]
fn preserve_header_with_empty_header_writes_default_magic() {
    let opt = SaveOpt { preserve_header: true };

    let mut db_buf = Vec::new();
    save_database(&Database::defaults(Engine::R2K), &mut db_buf, Engine::R2K, opt, b"").unwrap();
    assert_eq!(load_database(&db_buf).unwrap().header, b"LcfDataBase");

    let mut lmt_buf = Vec::new();
    save_tree_map(&TreeMap::defaults(Engine::R2K), &mut lmt_buf, Engine::R2K, opt, b"").unwrap();
    assert_eq!(load_tree_map(&lmt_buf).unwrap().header, b"LcfMapTree");
}

#[test]
fn overflowing_header_length_varint_reports_bad_varint() {
    let buf = [0x80u8, 0x80, 0x80, 0x80, 0x80, 0x05, b'h', b'e', b'l', b'l', b'o'];
    assert!(matches!(
        load_database_with(&buf, &mut rm2k::StrictSink::new()),
        Err(ReadError::Strict(d)) if d.kind == DiagKind::BadVarint
    ));
}

#[test]
fn unknown_chunk_with_id_zero_is_ignored_on_save() {
    let mut map = rm2k::rpg::Map::defaults(Engine::R2K);
    map.width = 42;
    map.unknown_chunks.push(rm2k::UnknownChunk {
        id: 0,
        data: vec![1, 2, 3],
        anchor: 0,
    });
    let bytes = rm2k::file::to_vec(|out| rm2k::file::save_map(&map, out, Engine::R2K, SaveOpt::default(), b""));
    let back = rm2k::file::load_map(&bytes).unwrap().value;
    assert_eq!(back.width, 42);
    assert!(back.unknown_chunks.is_empty());
}

#[test]
fn a_2003_database_round_trips_and_saving_it_as_2000_drops_the_2003_fields() {
    let mut db = Database::defaults(Engine::R2K3);
    db.system.ldb_id = 2003;
    let mut actor = Actor::defaults(Engine::R2K3);
    actor.id = 1;
    actor.class_id = 4;
    actor.battle_x = 10;
    db.actors.push(actor);
    let opt = SaveOpt::default();

    let as_2003 = rm2k::file::to_vec(|out| save_database(&db, out, Engine::R2K3, opt, b""));
    let loaded = load_database(&as_2003).unwrap();
    assert_eq!(Engine::from_ldb_id(loaded.value.system.ldb_id), Engine::R2K3);
    assert_eq!(loaded.value.actors[0].class_id, 4);
    assert_eq!(loaded.value.actors[0].battle_x, 10);
    let again = rm2k::file::to_vec(|out| save_database(&loaded.value, out, Engine::R2K3, opt, loaded.header));
    assert_eq!(again, as_2003);

    // The engine is the caller's choice and nothing reports a wrong one: the 2003-only fields are gone.
    let as_2000 = rm2k::file::to_vec(|out| save_database(&db, out, Engine::R2K, opt, b""));
    let lossy = load_database(&as_2000).unwrap();
    assert_eq!(lossy.value.actors[0].class_id, 0);
    assert_eq!(lossy.value.actors[0].battle_x, 220);
}

#[test]
fn truncated_header_reports_where_the_input_ran_out() {
    // Declares an 11-byte magic but holds only 4 of its bytes.
    assert_eq!(
        load_database(b"\x0bLcfD").unwrap_err(),
        ReadError::UnexpectedEof { offset: 5 }
    );
    assert_eq!(load_database(&[]).unwrap_err(), ReadError::UnexpectedEof { offset: 0 });
}

// Saves and loads 1,100,000 event commands; too slow under Miri, and the budget is plain safe code.
#[cfg_attr(miri, ignore)]
#[test]
fn a_file_over_the_load_budget_fails_the_plain_loader_but_not_the_lenient_one() {
    use rm2k::{DbStr, EventCommand, rpg::CommonEvent};

    let mut db = Database::defaults(Engine::R2K3);
    let mut event = CommonEvent::defaults(Engine::R2K3);
    event.id = 1;
    event.event_commands.0 = (0..1_100_000)
        .map(|_| EventCommand {
            code: 10,
            indent: 0,
            string: DbStr::default(),
            parameters: vec![1, 1],
        })
        .collect();
    db.commonevents.0.push(event);
    let bytes = rm2k::file::to_vec(|out| save_database(&db, out, Engine::R2K3, SaveOpt::default(), &[]));

    assert!(matches!(load_database(&bytes), Err(ReadError::Strict(_))));
    let mut diag: Vec<Diagnostic> = Vec::new();
    let loaded = load_database_with(&bytes, &mut diag).unwrap();
    assert!(loaded.commonevents[0].event_commands.len() < 1_100_000);
    assert!(diag.iter().any(|d| d.kind == DiagKind::EntryBudgetExhausted));
}

/// A map holding `count` empty unknown chunks (id 0x7F).
fn map_with_unknown_chunks(count: usize) -> Vec<u8> {
    let mut buf = b"\x0aLcfMapUnit".to_vec();
    for _ in 0..count {
        buf.extend_from_slice(&[0x7F, 0x00]);
    }
    buf.push(0);
    buf
}

// Loads 70,000 unknown chunks twice; too slow under Miri, and the budget is plain safe code.
#[cfg_attr(miri, ignore)]
#[test]
fn spending_the_diagnostic_budget_alone_does_not_fail_a_plain_load() {
    // The 65,536th report is relabelled `EntryBudgetExhausted`, but every chunk was kept.
    let buf = map_with_unknown_chunks(70_000);
    assert_eq!(load_map(&buf).unwrap().value.unknown_chunks.len(), 70_000);
    let mut diag: Vec<Diagnostic> = Vec::new();
    assert_eq!(
        rm2k::file::load_map_checked(&buf, &mut diag)
            .unwrap()
            .value
            .unknown_chunks
            .len(),
        70_000
    );
    assert_eq!(diag.len(), 65_536);
}

// Builds two million elements; too slow under Miri, and the budget is plain safe code.
#[cfg_attr(miri, ignore)]
#[test]
fn a_checked_load_fails_on_dropped_data_but_still_reports() {
    // One byte per element, so two million of them exceed the struct budget.
    let mut buf = b"\x0aLcfMapUnit\x51".to_vec();
    let mut count = [0u8; rm2k::wire::MAX_VARINT_LEN];
    let count_len = rm2k::wire::encode_varint(2_000_000, &mut count);
    let mut payload = count[..count_len].to_vec();
    for _ in 0..2_000_000 {
        payload.extend_from_slice(&[1, 0]);
    }
    let len = rm2k::wire::encode_varint(payload.len() as u32, &mut count);
    buf.extend_from_slice(&count[..len]);
    buf.extend_from_slice(&payload);
    buf.push(0);

    let mut diag: Vec<Diagnostic> = Vec::new();
    let err = rm2k::file::load_map_checked(&buf, &mut diag).unwrap_err();
    assert!(matches!(err, ReadError::Strict(d) if d.kind == DiagKind::EntryBudgetExhausted));
    assert!(diag.iter().any(|d| d.kind == DiagKind::EntryBudgetExhausted));
    assert!(matches!(load_map(&buf), Err(ReadError::Strict(_))));
    assert!(load_map_with(&buf, &mut Vec::new()).is_ok());
}
