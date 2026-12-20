#![cfg(feature = "serde")]

use rm2k::{
    field::{LcfStruct, List, Packed, UnknownChunks},
    raw::{EventCommand, EventCommandList, MoveCommand, StrList},
    rpg::{Actor, Database, Learning, Map, TreeMap},
    {DbStr, Engine, SaveOpt, file},
};

/// Shift-JIS for "あい" - deliberately not valid UTF-8.
const SHIFT_JIS: &[u8] = &[0x82, 0xA0, 0x82, 0xA2];

fn populated() -> Database<'static> {
    let mut db = Database::defaults(Engine::R2K);
    db.system.system_name = DbStr::from_vec(SHIFT_JIS.to_vec());

    let mut actor = Actor::defaults(Engine::R2K);
    actor.id = 1;
    actor.name = DbStr::from_vec(SHIFT_JIS.to_vec());
    actor.title = DbStr::from_bytes(b"Hero");
    actor.state_ranks = Packed(vec![1, 2, 3]);
    actor.skills = List(vec![Learning {
        id: 1,
        level: 5,
        skill_id: 2,
        unknown_chunks: UnknownChunks::new(),
    }]);
    db.actors.push(actor);

    db
}

/// Serialise to JSON and back, requiring the same value. Returns the copy, for extra assertions.
fn assert_json_round_trip<T>(value: &T) -> T
where
    T: serde::Serialize + serde::de::DeserializeOwned + PartialEq + core::fmt::Debug,
{
    let json = serde_json::to_string(value).unwrap();
    let back: T = serde_json::from_str(&json).unwrap();
    assert_eq!(&back, value);
    back
}

#[test]
fn a_database_survives_json() {
    assert_json_round_trip(&populated());
}

#[test]
fn shift_jis_survives_json_intact() {
    let db = populated();
    let json = serde_json::to_string(&db).unwrap();
    let back: Database<'static> = serde_json::from_str(&json).unwrap();

    assert_eq!(back.actors[0].name.as_bytes(), SHIFT_JIS);
    // And it must not have been mangled into replacement characters on the way through.
    assert!(!json.contains('\u{FFFD}'));
    assert!(
        json.contains("\\\\x82"),
        "bytes escape rather than being lost: {json:.200}"
    );
}

#[test]
fn lcf_to_json_to_lcf_is_byte_identical() {
    // The property the whole tier exists for.
    let db = populated();

    let mut original = Vec::new();
    file::save_database(&db, &mut original, Engine::R2K, SaveOpt::default(), b"").unwrap();

    let json = serde_json::to_string(&db).unwrap();
    let round: Database<'static> = serde_json::from_str(&json).unwrap();

    let mut after = Vec::new();
    file::save_database(&round, &mut after, Engine::R2K, SaveOpt::default(), b"").unwrap();

    assert_eq!(original, after);
}

#[test]
fn ascii_text_stays_readable_in_the_json() {
    let db = populated();
    let json = serde_json::to_string(&db).unwrap();
    // The point of the escape rather than a byte array: a human can read and edit this.
    assert!(json.contains("\"Hero\""), "ASCII must not become an array of numbers");
}

#[test]
fn a_map_with_event_commands_survives_json() {
    let mut map = Map::defaults(Engine::R2K);
    let mut event = rm2k::rpg::Event::defaults(Engine::R2K);
    event.id = 1;
    let mut page = rm2k::rpg::EventPage::defaults(Engine::R2K);
    page.id = 1;
    page.event_commands = EventCommandList(vec![EventCommand {
        code: 10110,
        indent: 0,
        string: DbStr::from_vec(SHIFT_JIS.to_vec()),
        parameters: vec![1, 2, 3],
    }]);
    event.pages = List(vec![page]);
    map.events = List(vec![event]);

    let back = assert_json_round_trip(&map);
    assert_eq!(back.events[0].pages[0].event_commands[0].string.as_bytes(), SHIFT_JIS);
}

#[test]
fn a_tree_map_survives_json() {
    let mut tree = TreeMap::defaults(Engine::R2K);
    tree.active_node = 3;
    tree.tree_order = vec![0, 1, 2];
    let mut info = rm2k::rpg::MapInfo::defaults(Engine::R2K);
    info.id = 1;
    info.name = DbStr::from_vec(SHIFT_JIS.to_vec());
    tree.maps = List(vec![info]);

    assert_json_round_trip(&tree);
}

#[test]
fn a_bit_array_serialises_as_booleans_not_as_text() {
    let mut skill = rm2k::rpg::Skill::defaults(Engine::R2K);
    skill.state_effects = rm2k::BitArray::from_vec(vec![0, 1, 1, 0]);
    let json = serde_json::to_string(&skill).unwrap();
    assert!(json.contains("[false,true,true,false]"), "got {json:.400}");

    let back: rm2k::rpg::Skill<'static> = serde_json::from_str(&json).unwrap();
    assert_eq!(back.state_effects.as_bytes(), &[0, 1, 1, 0]);
}

#[test]
fn a_flag_bundle_survives_json() {
    let mut troop_page = rm2k::rpg::TroopPageCondition::defaults(Engine::R2K);
    troop_page.flags.switch_a = true;
    assert_json_round_trip(&troop_page);
}

#[test]
fn an_unknown_enum_value_survives() {
    // The reason enumerations are transparent newtypes rather than real Rust enums: RPG Maker
    // writes values the schema does not name, and a real enum would have to reject or lose them.
    let mut animation = rm2k::rpg::Animation::defaults(Engine::R2K);
    animation.scope = rm2k::rpg::enums::AnimationScope(4242);
    let json = serde_json::to_string(&animation).unwrap();
    let back: rm2k::rpg::Animation<'static> = serde_json::from_str(&json).unwrap();
    assert_eq!(back.scope.get(), 4242);
}

#[test]
fn a_binary_format_round_trips_to_the_same_value() {
    // CBOR is not human-readable, so serde takes the byte-string branch rather than the escaped one.
    let db = populated();
    let mut buf = Vec::new();
    ciborium::into_writer(&db, &mut buf).unwrap();
    let back: Database<'static> = ciborium::from_reader(buf.as_slice()).unwrap();
    assert_eq!(back, db);
}

#[test]
fn text_accepts_a_byte_array_as_well_as_a_byte_string() {
    // CBOR byte string of four bytes, then the same four as a CBOR array of integers.
    let as_bytes: DbStr<'static> = ciborium::from_reader([0x44, 1, 2, 3, 4].as_slice()).unwrap();
    let as_array: DbStr<'static> = ciborium::from_reader([0x84, 1, 2, 3, 4].as_slice()).unwrap();
    assert_eq!(as_bytes.as_bytes(), &[1, 2, 3, 4]);
    assert_eq!(as_array.as_bytes(), &[1, 2, 3, 4]);
}

#[test]
fn text_rejects_a_number_and_says_what_it_wanted() {
    let err = serde_json::from_str::<DbStr<'static>>("5").unwrap_err();
    assert!(err.to_string().contains("escaped string or a byte array"), "{err}");
}

#[test]
fn a_string_list_survives_json() {
    let list = StrList(vec![
        DbStr::from_bytes(SHIFT_JIS),
        DbStr::default(),
        DbStr::from_bytes(b"x"),
    ]);
    assert_json_round_trip(&list);
}

#[test]
fn a_move_command_survives_json() {
    let command = MoveCommand {
        // The one code that carries every operand.
        code: 35,
        string: DbStr::from_bytes(SHIFT_JIS),
        parameter_a: 1,
        parameter_b: 2,
        parameter_c: 3,
    };
    assert_json_round_trip(&command);
}

#[test]
fn text_takes_bytes_lent_by_the_deserializer() {
    use serde::{
        Deserialize,
        de::value::{BorrowedBytesDeserializer, Error},
    };
    let deserializer = BorrowedBytesDeserializer::<Error>::new(&[1, 2, 3]);
    let text = DbStr::deserialize(deserializer).unwrap();
    assert_eq!(text.as_bytes(), &[1, 2, 3]);
}

#[test]
fn a_byte_array_element_that_does_not_fit_a_byte_is_rejected() {
    // CBOR array [1, 256]. Not JSON: a human-readable format reads text, so it would refuse any array
    // for the wrong reason.
    let err = ciborium::from_reader::<DbStr<'static>, _>([0x82, 0x01, 0x19, 0x01, 0x00].as_slice()).unwrap_err();
    assert!(err.to_string().contains("expected u8"), "{err}");
}

#[test]
fn a_flag_that_is_not_a_boolean_is_rejected() {
    let err = serde_json::from_str::<rm2k::BitArray<'static>>("[false,2]").unwrap_err();
    assert!(err.to_string().contains("expected a boolean"), "{err}");
}

/// A format that does not describe itself reads fields by position, so none may be skipped.
#[test]
fn a_database_survives_a_non_self_describing_format() {
    let db = populated();
    let bytes = postcard::to_allocvec(&db).unwrap();
    assert_eq!(postcard::from_bytes::<Database<'static>>(&bytes).unwrap(), db);
}

/// `JSON.stringify` drops the `undefined` that an empty block becomes in JS.
#[test]
fn a_database_loads_without_its_empty_blocks() {
    let db = populated();
    let mut json = serde_json::to_value(&db).unwrap();
    for key in ["commonevent_d2", "commonevent_d3", "class_d1"] {
        assert!(json.as_object_mut().unwrap().remove(key).is_some(), "{key}");
    }
    assert_eq!(serde_json::from_value::<Database<'static>>(json).unwrap(), db);
}

#[test]
fn values_that_would_read_back_differently_are_rejected() {
    let mut actor = Actor::defaults(Engine::R2K);
    actor.parameters.maxhp = Packed(vec![1]);
    let json = serde_json::to_string(&actor).unwrap();
    assert!(serde_json::from_str::<Actor>(&json).is_err(), "unequal curves");

    let command = EventCommand::default();
    let json = serde_json::to_string(&command).unwrap();
    assert!(serde_json::from_str::<EventCommand>(&json).is_err(), "code 0");

    // Code 1 carries neither, code 32 one parameter.
    for (code, string, parameter_b) in [(1, "hero", 0), (32, "", 7)] {
        let json = format!(
            r#"{{"code":{code},"string":"{string}","parameter_a":0,"parameter_b":{parameter_b},"parameter_c":0}}"#
        );
        assert!(serde_json::from_str::<MoveCommand>(&json).is_err(), "{json}");
    }

    let unknown = r#"{"data":[],"id":0,"anchor":0}"#;
    assert!(serde_json::from_str::<rm2k::UnknownChunk>(unknown).is_err(), "id 0");

    // Trailing empty strings in StrList are trimmed on deserialize to match reload.
    let list: StrList<'_> = serde_json::from_str(r#"["a","",""]"#).unwrap();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].as_bytes(), b"a");
}

#[test]
fn an_unknown_chunk_anchored_to_no_field_is_still_written() {
    let mut map = Map::defaults(Engine::R2K);
    map.unknown_chunks.push(rm2k::UnknownChunk {
        data: vec![9],
        id: 200,
        anchor: 999,
    });
    let bytes = file::to_vec(|out| file::save_map(&map, out, Engine::R2K, SaveOpt::default(), b""));
    assert_eq!(
        map.body_size(Engine::R2K) as usize + 1,
        bytes.len() - 11,
        "sized as written"
    );
    let back = file::load_map(&bytes).unwrap();
    assert_eq!(back.unknown_chunks.len(), 1);
    assert_eq!(back.unknown_chunks[0].data, [9]);
}

#[test]
fn unknown_chunk_and_dbstr_survive_readable_and_binary_formats() {
    let mut map = Map::defaults(Engine::R2K);
    let mut event = rm2k::rpg::Event::defaults(Engine::R2K);
    event.id = 1;
    event.name = DbStr::from_vec(SHIFT_JIS.to_vec());
    map.events.push(event);
    map.unknown_chunks.push(rm2k::UnknownChunk {
        data: vec![0x82, 0xA0, 1],
        id: 200,
        anchor: 0,
    });

    assert_json_round_trip(&map);

    let postcard_bytes = postcard::to_allocvec(&map).unwrap();
    assert_eq!(postcard::from_bytes::<Map<'static>>(&postcard_bytes).unwrap(), map);

    let mut cbor_bytes = Vec::new();
    ciborium::ser::into_writer(&map, &mut cbor_bytes).unwrap();
    let cbor_back: Map<'static> = ciborium::de::from_reader(cbor_bytes.as_slice()).unwrap();
    assert_eq!(cbor_back, map);
}

#[test]
fn a_save_survives_json_and_postcard() {
    let mut save = rm2k::rpg::Save::defaults(Engine::R2K3);
    save.title.hero_name = DbStr::from_bytes(SHIFT_JIS);
    save.inventory.gold = 999;
    let mut pic = rm2k::rpg::SavePicture::defaults(Engine::R2K3);
    pic.id = 1;
    pic.current_x = 12.5;
    pic.flags.affected_by_tint = true;
    save.pictures.push(pic);

    assert_json_round_trip(&save);
    let postcard_bytes = postcard::to_allocvec(&save).unwrap();
    assert_eq!(
        postcard::from_bytes::<rm2k::rpg::Save<'static>>(&postcard_bytes).unwrap(),
        save
    );
}
