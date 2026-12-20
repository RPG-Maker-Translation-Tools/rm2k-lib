use rm2k::{
    Ctx, Engine, EventCommandIter, MoveCommandIter, NullSink,
    diag::{DiagKind, Diagnostic, SliceSink},
    event::{event_command_len, move_code},
};

/// `code=10110 indent=0 string="hi" params=[1,2]`, then the four-zero terminator.
const ONE_COMMAND: &[u8] = &[
    0xCE, 0x7E, // varint 10110
    0x00, // indent 0
    0x02, b'h', b'i', // string
    0x02, 0x01, 0x02, // two parameters
    0x00, 0x00, 0x00, 0x00, // terminator
];

fn ctx(sink: &mut NullSink) -> Ctx<'_> {
    Ctx::new(Engine::R2K, sink)
}

#[test]
fn decodes_a_command() {
    let mut sink = NullSink;
    let mut c = ctx(&mut sink);
    let mut it = EventCommandIter::new(ONE_COMMAND, 0);

    let cmd = it.next(&mut c).unwrap();
    assert_eq!(cmd.code, 10110);
    assert_eq!(cmd.indent, 0);
    assert_eq!(cmd.string, b"hi");
    assert_eq!(cmd.param_count(), 2);
    let mut params = [0i32; 2];
    for (slot, value) in params.iter_mut().zip(cmd.params()) {
        *slot = value;
    }
    assert_eq!(params, [1, 2]);
    assert_eq!(cmd.param(1), Some(2));
    assert_eq!(cmd.param(9), None);

    assert!(it.next(&mut c).is_none(), "terminator ends the list");
}

#[test]
fn strings_come_back_verbatim() {
    // A Shift-JIS command string must not be touched.
    let buf = [0x01, 0x00, 0x04, 0x82, 0xA0, 0x82, 0xA2, 0x00, 0, 0, 0, 0];
    let mut sink = NullSink;
    let mut c = ctx(&mut sink);
    let mut it = EventCommandIter::new(&buf, 0);
    assert_eq!(it.next(&mut c).unwrap().string, &[0x82, 0xA0, 0x82, 0xA2]);
}

#[test]
fn empty_list_is_just_a_terminator() {
    let mut sink = NullSink;
    let mut c = ctx(&mut sink);
    let mut it = EventCommandIter::new(&[0, 0, 0, 0], 0);
    assert!(it.next(&mut c).is_none());
}

#[test]
fn a_malformed_command_ends_the_list_and_reports() {
    let cases: [(&str, &[u8]); 6] = [
        (
            "a declared 99-byte string whose payload ends",
            &[0x01, 0x00, 0x63, 0xAA],
        ),
        ("cut after the code", &[1]),
        ("cut after the indent", &[1, 0]),
        ("cut after the string length", &[1, 0, 0]),
        ("a code that never terminates", &[0x80]),
        (
            "a string longer than what follows",
            &[0x01, 0x00, 0x05, 0x00, 0x00, 0x00, 0x00],
        ),
    ];
    for (case, buf) in cases {
        let mut slots = [Diagnostic::EMPTY; 2];
        let mut sink = SliceSink::new(&mut slots);
        // Scoped so the context releases its borrow of `sink` before the assertion reads it.
        {
            let mut c = Ctx::new(Engine::R2K, &mut sink);
            let mut it = EventCommandIter::new(buf, 0);
            assert!(it.next(&mut c).is_none(), "{case}");
        }
        assert_eq!(sink.as_slice()[0].kind, DiagKind::EventListCorrupt, "{case}");
    }
}

#[test]
fn move_commands_with_no_payload() {
    // Three bare direction commands, running to the end of the chunk.
    let buf = [0x00, 0x01, 0x02];
    let mut sink = NullSink;
    let mut c = ctx(&mut sink);
    let mut it = MoveCommandIter::new(&buf, 0);
    for expected in 0..3 {
        assert_eq!(it.next(&mut c).unwrap().code, expected);
    }
    assert!(it.next(&mut c).is_none());
}

#[test]
fn move_command_payloads_follow_the_code() {
    // play_sound_effect: string "s" then three integers.
    let buf = [35, 0x01, b's', 0x0A, 0x14, 0x1E];
    let mut sink = NullSink;
    let mut c = ctx(&mut sink);
    let mut it = MoveCommandIter::new(&buf, 0);
    let cmd = it.next(&mut c).unwrap();
    assert_eq!(cmd.code, move_code::PLAY_SOUND_EFFECT);
    assert_eq!(cmd.string, b"s");
    assert_eq!((cmd.parameter_a, cmd.parameter_b, cmd.parameter_c), (10, 20, 30));
    assert!(it.next(&mut c).is_none());
}

#[test]
fn command_length_matches_what_was_decoded() {
    let mut sink = NullSink;
    let mut c = ctx(&mut sink);
    let mut it = EventCommandIter::new(ONE_COMMAND, 0);
    let cmd = it.next(&mut c).unwrap();
    let len = event_command_len(cmd.code, cmd.indent, cmd.string.len(), &[1, 2]);
    assert_eq!(len as usize, ONE_COMMAND.len() - 4);
}

#[test]
fn a_change_graphic_move_command_reads_its_name_and_index() {
    let buf = [34, 0x01, b'g', 0x05];
    let mut sink = NullSink;
    let mut c = ctx(&mut sink);
    let mut it = MoveCommandIter::new(&buf, 0);
    let cmd = it.next(&mut c).unwrap();
    assert_eq!(cmd.code, move_code::CHANGE_GRAPHIC);
    assert_eq!(cmd.string, b"g");
    assert_eq!(cmd.parameter_a, 5);
}

#[test]
fn a_truncated_move_command_keeps_what_it_read_and_reports() {
    // Missing its name entirely, then a name with no index after it.
    for (buf, string) in [(&[34u8][..], &b""[..]), (&[34, 0x01, b'g'][..], &b"g"[..])] {
        let mut slots = [Diagnostic::EMPTY; 2];
        let mut sink = SliceSink::new(&mut slots);
        {
            let mut c = Ctx::new(Engine::R2K, &mut sink);
            let mut it = MoveCommandIter::new(buf, 0);
            let cmd = it.next(&mut c).unwrap();
            assert_eq!(cmd.code, move_code::CHANGE_GRAPHIC);
            assert_eq!(cmd.string, string);
            assert_eq!(cmd.parameter_a, 0);
        }
        assert_eq!(sink.as_slice()[0].kind, DiagKind::ShortChunk);
    }
}

#[test]
fn a_command_exposes_its_raw_parameter_bytes_and_the_list_its_tail() {
    let buf = [0x01, 0x00, 0x00, 0x02, 0x01, 0x02, 0x00, 0x00, 0x00, 0x00, 0xAA];
    let mut sink = NullSink;
    let mut c = ctx(&mut sink);
    let mut it = EventCommandIter::new(&buf, 0);
    let cmd = it.next(&mut c).unwrap();
    assert_eq!(cmd.raw_params(), &[0x01, 0x02]);
    assert!(it.next(&mut c).is_none());
    assert_eq!(it.tail(), &[0xAA]);
}

#[test]
fn a_command_cut_mid_field_resynchronises_on_the_terminator() {
    // The string claims 6 bytes but only 5 follow, the first four of them the list's terminator. The
    // list ends there and the iterator stops after the terminator, leaving the rest as its tail.
    let buf = [0x01, 0x00, 0x06, 0x00, 0x00, 0x00, 0x00, 0xAA];
    let mut slots = [Diagnostic::EMPTY; 2];
    let mut sink = SliceSink::new(&mut slots);
    let mut it = EventCommandIter::new(&buf, 0);
    {
        let mut c = Ctx::new(Engine::R2K, &mut sink);
        assert!(it.next(&mut c).is_none());
    }
    assert_eq!(sink.as_slice()[0].kind, DiagKind::EventListCorrupt);
    assert_eq!(it.tail(), &[0xAA]);
}

#[test]
fn a_move_route_ending_inside_its_code_stops_without_a_command() {
    let mut sink = NullSink;
    let mut c = ctx(&mut sink);
    assert!(MoveCommandIter::new(&[0x80], 0).next(&mut c).is_none());
}

#[test]
fn a_sound_effect_move_command_short_of_its_integers_reports() {
    // Name present, but only two of the three integers.
    let buf = [35, 0x01, b's', 0x0A, 0x14];
    let mut slots = [Diagnostic::EMPTY; 2];
    let mut sink = SliceSink::new(&mut slots);
    {
        let mut c = Ctx::new(Engine::R2K, &mut sink);
        let cmd = MoveCommandIter::new(&buf, 0).next(&mut c).unwrap();
        assert_eq!((cmd.parameter_a, cmd.parameter_b), (10, 20));
    }
    assert_eq!(sink.as_slice()[0].kind, DiagKind::ShortChunk);
}

#[test]
fn a_sound_effect_move_command_missing_its_name_reports_once_and_stops() {
    let buf = [move_code::PLAY_SOUND_EFFECT as u8];
    let mut slots = [Diagnostic::EMPTY; 2];
    let mut sink = SliceSink::new(&mut slots);
    {
        let mut c = Ctx::new(Engine::R2K, &mut sink);
        let mut it = MoveCommandIter::new(&buf, 0);
        let cmd = it.next(&mut c).unwrap();
        assert_eq!(cmd.code, move_code::PLAY_SOUND_EFFECT);
        assert!(cmd.string.is_empty());
        assert!(it.next(&mut c).is_none());
    }
    assert_eq!(sink.as_slice().len(), 1);
    assert_eq!(sink.as_slice()[0].kind, DiagKind::ShortChunk);
}

#[test]
fn overlong_varints_inside_event_and_move_commands_report_bad_varint() {
    // Event command: code 1, overlong 6-byte indent, empty string, one overlong parameter, terminator.
    let event_buf = [
        0x01, // code 1
        0x80, 0x80, 0x80, 0x80, 0x80, 0x01, // overlong indent -> 0
        0x00, // string len 0
        0x01, // 1 parameter
        0x80, 0x80, 0x80, 0x80, 0x80, 0x05, // overlong param -> 0
        0, 0, 0, 0,
    ];
    let mut slots = [Diagnostic::EMPTY; 4];
    let mut sink = SliceSink::new(&mut slots);
    {
        let mut c = Ctx::new(Engine::R2K, &mut sink);
        let mut it = EventCommandIter::new(&event_buf, 0);
        let cmd = it.next(&mut c).unwrap();
        assert_eq!(cmd.indent, 0);
        assert_eq!(cmd.param(0), Some(0));
        assert!(it.next(&mut c).is_none());
    }
    assert_eq!(sink.as_slice().len(), 2);
    assert!(sink.as_slice().iter().all(|d| d.kind == DiagKind::BadVarint));

    // Move command: `SWITCH_ON` (32) with an overlong integer operand.
    let move_buf = [32, 0x80, 0x80, 0x80, 0x80, 0x80, 0x01];
    let mut slots = [Diagnostic::EMPTY; 2];
    let mut sink = SliceSink::new(&mut slots);
    {
        let mut c = Ctx::new(Engine::R2K, &mut sink);
        let cmd = MoveCommandIter::new(&move_buf, 0).next(&mut c).unwrap();
        assert_eq!(cmd.parameter_a, 0);
    }
    assert_eq!(sink.as_slice().len(), 1);
    assert_eq!(sink.as_slice()[0].kind, DiagKind::BadVarint);
}

#[test]
fn next_after_termination_stays_none_without_diagnostics() {
    let mut slots = [Diagnostic::EMPTY; 2];
    let mut sink = SliceSink::new(&mut slots);
    {
        let mut c = Ctx::new(Engine::R2K, &mut sink);
        let mut it = EventCommandIter::new(&[0, 0, 0, 0], 0);
        assert!(it.next(&mut c).is_none());
        assert!(it.next(&mut c).is_none());
    }
    assert!(sink.as_slice().is_empty());
}

#[test]
#[cfg(feature = "alloc")]
fn a_broken_element_is_reported_once() {
    // One common event whose name declares five bytes and has one.
    let body = [0x19, 5, 1, 1, 0x01, 5, b'x'];
    let mut reports = Vec::<Diagnostic>::new();
    let mut ctx = Ctx::new(Engine::R2K, &mut reports);
    let mut lists = rm2k::event::CommandLists::in_common_events(&body, 0, &mut ctx);
    while lists.next(&mut ctx).is_some() {}
    assert_eq!(reports.iter().filter(|d| d.kind == DiagKind::ChunkOverrun).count(), 1);
}
