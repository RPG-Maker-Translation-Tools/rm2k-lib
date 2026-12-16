use rm2k::{
    Ctx, EmptyBlock, Engine, EventCommandIter, EventCommandList, ListWalker, MoveCommandList, NullSink, Rect,
    cursor::{DIAG_BUDGET, STRUCT_BUDGET},
    diag::{DiagKind, Diagnostic, SliceSink, StrictSink},
    field::{LcfField, List, UnindexedList},
    file,
    rpg::{Actor, Chipset, SaveEasyRpgText, TerrainFlags},
    wire,
};

fn varint(value: u32) -> Vec<u8> {
    let mut out = Vec::new();
    wire::write_varint(&mut out, value).unwrap();
    out
}

#[cfg_attr(miri, ignore)]
#[test]
fn diagnostics_stop_at_their_budget() {
    // An actor repeating an empty integer chunk: two bytes, two problems.
    let mut buf = vec![1, 1];
    for _ in 0..DIAG_BUDGET {
        buf.extend([0x04, 0]);
    }
    buf.push(0);
    let mut found: Vec<Diagnostic> = Vec::new();
    let mut ctx = Ctx::new(Engine::R2K, &mut found);
    <List<Actor<'_>> as LcfField>::read(&buf, &mut ctx, "T", 1);
    assert_eq!(found.len(), DIAG_BUDGET as usize);
    assert_eq!(found[found.len() - 1].kind, DiagKind::EntryBudgetExhausted);
}

#[test]
fn values_and_counts_that_saving_would_change_are_reported() {
    let mut found: Vec<Diagnostic> = Vec::new();
    let mut ctx = Ctx::new(Engine::R2K, &mut found);
    assert!(<bool as LcfField>::read(&[2], &mut ctx, "T", 1));
    <TerrainFlags as LcfField>::read(&[0x10], &mut ctx, "T", 2);
    let negative = varint(u32::MAX);
    assert!(<List<Actor<'_>> as LcfField>::read(&negative, &mut ctx, "T", 3).is_empty());
    assert!(<UnindexedList<SaveEasyRpgText<'_>> as LcfField>::read(&negative, &mut ctx, "T", 4).is_empty());
    assert!(ListWalker::new(&negative, 0, &mut ctx, "T").next(&mut ctx).is_none());
    assert_eq!(
        found.iter().map(|d| d.kind).collect::<Vec<_>>(),
        [
            DiagKind::LossyValue,
            DiagKind::LossyValue,
            DiagKind::BadVarint,
            DiagKind::BadVarint,
            DiagKind::BadVarint,
        ]
    );
}

#[cfg_attr(miri, ignore)]
#[test]
fn a_chipset_list_is_charged_for_what_its_defaults_allocate() {
    // 162 two-byte terrain ids, then 162 and 144 bytes of passability tables.
    let cost = size_of::<Chipset>() + 630;
    let count = STRUCT_BUDGET as usize / cost + 1;
    let mut buf = varint(count as u32);
    for _ in 0..count {
        buf.extend([1, 0]);
    }
    let mut sink = NullSink;
    let mut ctx = Ctx::new(Engine::R2K, &mut sink);
    let list = <List<Chipset<'_>> as LcfField>::read(&buf, &mut ctx, "T", 1);
    assert_eq!(list.len(), count - 1);
}

/// One event command - code 1, no indent, no string - declaring `declared` parameters but
/// carrying only `present`, then the list terminator.
fn command_list(declared: u32, present: &[u32]) -> Vec<u8> {
    let mut list = vec![1, 0, 0];
    list.extend(varint(declared));
    for &value in present {
        list.extend(varint(value));
    }
    list.extend([0, 0, 0, 0]);
    list
}

/// A command can declare `u32::MAX` parameters in five bytes. `ParamIter` is exact-size, so
/// collecting it used to allocate (and zero-fill) for all four billion.
#[test]
fn a_command_cannot_claim_more_parameters_than_it_holds() {
    let list = command_list(u32::MAX, &[5, 7]);

    let mut sink = NullSink;
    let mut ctx = Ctx::new(Engine::R2K, &mut sink);
    let mut iter = EventCommandIter::new(&list, 0);
    let command = iter.next(&mut ctx).expect("the command itself is fine");

    // It holds what is there, which includes the terminator's four zero bytes: the list has no
    // framing to tell them apart from parameters.
    assert_eq!(command.param_count(), 6);
    assert_eq!(command.params().collect::<Vec<_>>(), [5, 7, 0, 0, 0, 0]);
}

#[test]
fn the_owned_command_list_does_not_allocate_for_claimed_parameters() {
    let list = command_list(u32::MAX, &[5, 7]);

    let mut sink = NullSink;
    let mut ctx = Ctx::new(Engine::R2K, &mut sink);
    let commands = EventCommandList::read(&list, &mut ctx, "test", 0);

    assert_eq!(commands.len(), 1);
    assert_eq!(commands[0].parameters, [5, 7, 0, 0, 0, 0]);
}

/// A command that declares exactly as many parameters as it has is unaffected.
#[test]
fn honest_commands_are_unchanged() {
    let list = command_list(3, &[1, 2, 3]);

    let mut sink = NullSink;
    let mut ctx = Ctx::new(Engine::R2K, &mut sink);
    let commands = EventCommandList::read(&list, &mut ctx, "test", 0);

    assert_eq!(commands[0].parameters, [1, 2, 3]);
}

/// Code 0 is only ever the list terminator. A command whose code decodes to 0 some other way -
/// an overlong or non-canonical encoding - used to be kept, and written back as a terminator, so
/// the next load stopped there and lost everything after it.
#[test]
fn a_zero_code_that_is_not_the_terminator_ends_the_list_and_is_stable() {
    // One honest command, then a code of 0 spelled in seven bytes (over the 5-byte cap), then the
    // terminator.
    let overlong = [1, 0, 0, 0, 0x81, 0x9D, 0x80, 0x9B, 0xA7, 0xFC, 0x1E, 0, 0, 0, 0];
    // The same, with the zero spelled as the non-canonical pair `0x80 0x00`.
    let non_canonical = [1, 0, 0, 0, 0x80, 0x00, 0, 0, 0, 0];

    for list in [&overlong[..], &non_canonical[..]] {
        let mut sink = NullSink;
        let mut ctx = Ctx::new(Engine::R2K, &mut sink);
        let first = EventCommandList::read(list, &mut ctx, "test", 0);
        assert_eq!(first.len(), 1, "only the honest command survives");

        let mut written = Vec::new();
        first.write(&mut written, Engine::R2K).unwrap();
        let second = EventCommandList::read(&written, &mut ctx, "test", 0);
        assert_eq!(second, first, "saving and reloading must not change the list");
    }
}

// Builds ~200,000 two-byte elements; too slow under Miri, and the budget is plain safe code.
#[cfg_attr(miri, ignore)]
#[test]
fn a_list_of_tiny_elements_stops_at_the_struct_budget() {
    // Each `Actor` is two bytes on the wire (`id = 1`, `terminator = 0`) and ~500 bytes in memory.
    // Without the struct budget, 4 MB of `[1, 0]` would allocate ~1 GB of default actors.
    let fit = STRUCT_BUDGET as usize / core::mem::size_of::<Actor<'_>>();
    let claimed = fit + 100;
    let mut payload = varint(claimed as u32);
    for _ in 0..claimed {
        payload.extend_from_slice(&[1, 0]);
    }

    let mut slots = [Diagnostic::EMPTY; 2];
    let mut sink = SliceSink::new(&mut slots);
    let actors = {
        let mut ctx = Ctx::new(Engine::R2K, &mut sink);
        <List<Actor<'_>> as LcfField>::read(&payload, &mut ctx, "Database", 0x0B)
    };
    assert_eq!(actors.len(), fit);
    assert_eq!(sink.as_slice().len(), 1);
    assert_eq!(sink.as_slice()[0].kind, DiagKind::EntryBudgetExhausted);
}

#[cfg_attr(miri, ignore)]
#[test]
fn an_unindexed_list_shares_the_same_struct_budget() {
    let fit = STRUCT_BUDGET as usize / core::mem::size_of::<SaveEasyRpgText<'_>>();
    let claimed = fit + 10;
    let mut payload = varint(claimed as u32);
    payload.extend(core::iter::repeat_n(0u8, claimed));

    let mut slots = [Diagnostic::EMPTY; 2];
    let mut sink = SliceSink::new(&mut slots);
    let texts = {
        let mut ctx = Ctx::new(Engine::R2K, &mut sink);
        <UnindexedList<SaveEasyRpgText<'_>> as LcfField>::read(&payload, &mut ctx, "SaveEasyRpgWindow", 0x01)
    };
    assert_eq!(texts.len(), fit);
    assert_eq!(sink.as_slice().len(), 1);
    assert_eq!(sink.as_slice()[0].kind, DiagKind::EntryBudgetExhausted);
}

#[test]
fn a_lying_list_count_does_not_keep_its_reserved_capacity() {
    // Claims 1,000,000 elements, actually holds one minimal element (`id = 1`, `terminator = 0`).
    let mut payload = varint(1_000_000);
    payload.extend_from_slice(&[1, 0]);
    let mut sink = NullSink;
    let mut ctx = Ctx::new(Engine::R2K, &mut sink);
    let actors = <List<Actor<'_>> as LcfField>::read(&payload, &mut ctx, "Database", 0x0B);
    assert_eq!(actors.len(), 1);
    assert!(actors.capacity() <= 4, "retained capacity {}", actors.capacity());

    let mut unindexed = varint(1_000_000);
    unindexed.push(0);
    let texts = <UnindexedList<SaveEasyRpgText<'_>> as LcfField>::read(&unindexed, &mut ctx, "SaveEasyRpgWindow", 0x01);
    assert_eq!(texts.len(), 1);
    assert!(texts.capacity() <= 4, "retained capacity {}", texts.capacity());
}

#[test]
fn many_unknown_chunks_round_trip_in_anchor_order() {
    // More than 64 unknown chunks triggers the pre-bucketed write plan.
    let mut map: rm2k::rpg::Map<'_> = rm2k::LcfStruct::defaults(Engine::R2K);
    map.width = 25;
    map.height = 25;
    for i in 0..100u32 {
        let anchor = match i % 3 {
            0 => 0,
            1 => 2, // width (id 2)
            _ => 3, // height (id 3)
        };
        map.unknown_chunks.push(rm2k::UnknownChunk {
            data: vec![i as u8],
            id: 200 + i,
            anchor,
        });
    }
    let bytes = file::to_vec(|out| file::save_map(&map, out, Engine::R2K, rm2k::SaveOpt::default(), b""));
    assert_eq!(
        rm2k::LcfStruct::body_size(&map, Engine::R2K) as usize + 1,
        bytes.len() - 11
    );
    let back = file::load_map(&bytes).unwrap();
    assert_eq!(back.unknown_chunks.len(), 100);
    // Reloaded chunks are grouped by anchor (0, then 2, then 3) in read order within each group.
    let mut expected = Vec::with_capacity(100);
    for target in [0u32, 2, 3] {
        expected.extend(map.unknown_chunks.iter().filter(|c| c.anchor == target).cloned());
    }
    assert_eq!(back.unknown_chunks.0, expected);
}

/// A file: its length-prefixed magic, then `body`.
fn file_bytes(magic: &[u8], body: &[u8]) -> Vec<u8> {
    let mut out = vec![magic.len() as u8];
    out.extend_from_slice(magic);
    out.extend_from_slice(body);
    out
}

/// Bytes the loader drops would be gone after a save, so each of these must be reported.
#[test]
fn dropped_bytes_in_a_file_are_reported() {
    let database = |body: &[u8]| file_bytes(wire::LDB_HEADER, body);
    // `actors`: a count of 1, followed by two elements.
    let extra_element = database(&[0x0B, 5, 1, 1, 0, 2, 0]);
    // A zero id ends the root, so the `actors` chunk behind it is never read.
    let early_terminator = database(&[0, 0x0B, 1, 0]);
    let cut_chunk_id = database(&[0x80]);
    // `system` is a nested struct: bytes after its terminator.
    let nested_tail = database(&[0x16, 2, 0, 9]);
    for (case, bytes, kind) in [
        ("extra list element", &extra_element, DiagKind::TrailingBytes),
        ("early terminator", &early_terminator, DiagKind::TrailingBytes),
        ("cut chunk id", &cut_chunk_id, DiagKind::ShortChunk),
        ("nested tail", &nested_tail, DiagKind::TrailingBytes),
    ] {
        let result = file::load_database_with(bytes, &mut StrictSink::new());
        assert!(
            matches!(result, Err(rm2k::ReadError::Strict(found)) if found.kind == kind),
            "{case}: {result:?}"
        );
    }

    let map = file_bytes(wire::LMU_HEADER, &[0, 9]);
    assert!(file::load_map_with(&map, &mut StrictSink::new()).is_err());
    // Empty map list, empty tree order, active node, `Start`'s terminator, then one byte too many.
    let tree = file_bytes(wire::LMT_HEADER, &[0, 0, 0, 0, 9]);
    assert!(file::load_tree_map_with(&tree, &mut StrictSink::new()).is_err());
}

#[test]
fn dropped_bytes_in_a_field_are_reported() {
    fn kinds<'a, T: LcfField<'a>>(data: &'a [u8]) -> Vec<DiagKind> {
        let mut found: Vec<Diagnostic> = Vec::new();
        T::read(data, &mut Ctx::new(Engine::R2K, &mut found), "test", 1);
        found.iter().map(|d| d.kind).collect()
    }

    let trailing = [DiagKind::TrailingBytes];
    assert_eq!(kinds::<u8>(&[1, 2]), trailing);
    assert_eq!(kinds::<i8>(&[1, 2]), trailing);
    assert_eq!(kinds::<EmptyBlock>(&[1]), trailing);
    assert_eq!(kinds::<Rect>(&[0; 17]), trailing);
    assert_eq!(kinds::<TerrainFlags>(&[0, 0]), trailing);
    assert_eq!(kinds::<UnindexedList<SaveEasyRpgText<'_>>>(&[1, 0, 0]), trailing);
    assert_eq!(kinds::<EventCommandList<'_>>(&[0, 0, 0, 0, 9]), trailing);

    let unterminated = [DiagKind::EventListCorrupt];
    assert_eq!(kinds::<EventCommandList<'_>>(&[1, 0, 0, 0]), unterminated);
    assert_eq!(kinds::<EventCommandList<'_>>(&[0, 0]), unterminated);
    assert_eq!(kinds::<EventCommandList<'_>>(&[0, 1, 0, 0]), unterminated);

    assert_eq!(kinds::<MoveCommandList<'_>>(&[0x80]), [DiagKind::ShortChunk]);
}

#[test]
fn a_nested_diagnostic_points_into_the_whole_file() {
    // One actor whose `initial_level` (0x07) has a byte to spare, at file offset 19.
    let bytes = file_bytes(wire::LDB_HEADER, &[0x0B, 7, 1, 1, 0x07, 2, 5, 99, 0]);
    assert_eq!(bytes[19], 99);

    let mut found: Vec<Diagnostic> = Vec::new();
    file::load_database_with(&bytes, &mut found).unwrap();

    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!((found[0].kind, found[0].offset), (DiagKind::TrailingBytes, 19));
}

/// Data cut short must be reported: saving it back would write less than the game had.
#[test]
fn truncated_data_is_reported() {
    let database = |body: &[u8]| file_bytes(wire::LDB_HEADER, body);
    // `switches`, declaring three elements. The second ends before its terminator.
    let cut_element = database(&[0x17, 4, 3, 1, 0, 2]);
    // Every element present is whole, but one is missing.
    let missing_element = database(&[0x17, 3, 2, 1, 0]);
    // `system`, a nested struct with no terminator.
    let cut_struct = database(&[0x16, 0]);
    for bytes in [&cut_element, &missing_element, &cut_struct] {
        let result = file::load_database_with(bytes, &mut StrictSink::new());
        assert!(
            matches!(result, Err(rm2k::ReadError::Strict(found)) if found.kind == DiagKind::ShortChunk),
            "{bytes:?}: {result:?}"
        );
    }

    // A map without its terminator, and a tree map whose `Start` has none.
    let map = file_bytes(wire::LMU_HEADER, &[1, 1, 5]);
    assert!(file::load_map_with(&map, &mut StrictSink::new()).is_err());
    let tree = file_bytes(wire::LMT_HEADER, &[0, 0, 0]);
    assert!(file::load_tree_map_with(&tree, &mut StrictSink::new()).is_err());

    // The allocation-free walker reports it too.
    let mut found: Vec<Diagnostic> = Vec::new();
    let mut ctx = Ctx::new(Engine::R2K, &mut found);
    let mut walker = rm2k::ListWalker::new(&[3, 1, 0, 2, 0], 0, &mut ctx, "T");
    while walker.next(&mut ctx).is_some() {}
    assert_eq!(found.iter().map(|d| d.kind).collect::<Vec<_>>(), [DiagKind::ShortChunk]);
}

#[test]
fn a_repeated_chunk_and_a_stray_root_terminator_are_reported() {
    let repeated = file_bytes(wire::LMU_HEADER, &[1, 1, 5, 1, 1, 7, 0]);
    let stray_zero = file_bytes(wire::LDB_HEADER, &[0]);
    let mut found: Vec<Diagnostic> = Vec::new();
    assert_eq!(file::load_map_with(&repeated, &mut found).unwrap().chipset_id, 7);
    file::load_database_with(&stray_zero, &mut found).unwrap();
    assert_eq!(
        found.iter().map(|d| d.kind).collect::<Vec<_>>(),
        [DiagKind::DuplicateChunk, DiagKind::TrailingBytes]
    );
}

#[test]
fn a_move_command_with_a_bad_string_ends_the_route() {
    let mut sink = NullSink;
    let mut ctx = Ctx::new(Engine::R2K, &mut sink);
    // Change graphic, with a string length of 100 and three bytes of string.
    let route = MoveCommandList::read(&[34, 100, b'a', b'b', b'c'], &mut ctx, "test", 0);
    assert_eq!(route.len(), 1);
}

#[cfg_attr(miri, ignore)]
#[test]
fn commands_and_unknown_chunks_stop_at_the_struct_budget() {
    let kinds = |found: &[Diagnostic]| found.iter().map(|d| d.kind).collect::<Vec<_>>();

    // One byte per move command.
    let fit = STRUCT_BUDGET as usize / core::mem::size_of::<rm2k::MoveCommand<'_>>();
    let mut found: Vec<Diagnostic> = Vec::new();
    let moves = vec![1; fit + 10];
    let route = MoveCommandList::read(&moves, &mut Ctx::new(Engine::R2K, &mut found), "test", 0);
    assert_eq!(route.len(), fit);
    assert_eq!(kinds(&found), [DiagKind::EntryBudgetExhausted]);

    // Four bytes per event command.
    let fit = STRUCT_BUDGET as usize / core::mem::size_of::<rm2k::EventCommand<'_>>();
    let mut list = [1, 0, 0, 0].repeat(fit + 10);
    list.extend([0, 0, 0, 0]);
    let mut found: Vec<Diagnostic> = Vec::new();
    let commands = EventCommandList::read(&list, &mut Ctx::new(Engine::R2K, &mut found), "test", 0);
    assert_eq!(commands.len(), fit);
    assert_eq!(kinds(&found), [DiagKind::EntryBudgetExhausted]);

    // Two bytes per unknown chunk. The excess is dropped, the reports stop at their own budget, and a later field
    // still loads.
    let fit = STRUCT_BUDGET as usize / core::mem::size_of::<rm2k::UnknownChunk>();
    let mut body = [0x7F, 0].repeat(fit + 10);
    body.extend([1, 1, 5, 0]);
    let bytes = file_bytes(wire::LMU_HEADER, &body);
    let mut found: Vec<Diagnostic> = Vec::new();
    let map = file::load_map_with(&bytes, &mut found).unwrap();
    assert_eq!((map.unknown_chunks.len(), map.chipset_id), (fit, 5));
    assert_eq!(found.len(), DIAG_BUDGET as usize);
    assert_eq!(found[found.len() - 1].kind, DiagKind::EntryBudgetExhausted);
}

#[test]
fn truncated_chunk_header_reports_only_short_chunk() {
    for body in [&[0x80u8][..], &[0x0B, 0x80][..]] {
        let bytes = file_bytes(wire::LDB_HEADER, body);
        let mut found: Vec<Diagnostic> = Vec::new();
        file::load_database_with(&bytes, &mut found).unwrap();
        assert_eq!(found.len(), 1, "body={body:02x?}: {found:?}");
        assert_eq!(found[0].kind, DiagKind::ShortChunk, "body={body:02x?}");
    }
}
