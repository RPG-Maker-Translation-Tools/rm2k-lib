//! Byte-exact checks against committed LCF files (`tests/fixtures/`).
//!
//! Round-tripping `save` -> `load` -> `save` cannot catch a wrong chunk id or default in the schema
//! when the reader and writer share the same mistake. These files were authored from the wire
//! specification directly, so any drift in chunk ids, defaults, companion chunks, flag bits, or
//! terminators shows up as either an unknown-chunk diagnostic on load or a byte mismatch on save.

use rm2k::{Diagnostic, Engine, SaveOpt, StrictSink, event::move_code, file};

const LDB: &[u8] = include_bytes!("fixtures/RPG_RT.ldb");
const LMU: &[u8] = include_bytes!("fixtures/Map0001.lmu");
const LMT: &[u8] = include_bytes!("fixtures/RPG_RT.lmt");
const LSD: &[u8] = include_bytes!("fixtures/Save01.lsd");

#[test]
fn golden_database_loads_cleanly_and_saves_byte_for_byte() {
    let mut diag: Vec<Diagnostic> = Vec::new();
    let loaded = file::load_database_with(LDB, &mut diag).unwrap();
    assert!(diag.is_empty(), "unexpected diagnostics: {diag:?}");
    file::load_database_with(LDB, &mut StrictSink::new()).unwrap();

    let db = &loaded.value;
    assert_eq!(Engine::from_ldb_id(db.system.ldb_id), Engine::R2K);
    assert_eq!(db.system.system_name.as_bytes(), &[0x82, 0xA0]);
    assert_eq!(db.terms.gold.as_bytes(), b"G");
    assert_eq!(db.switches[0].name.as_bytes(), b"DoorOpened");

    let actor = &db.actors[0];
    assert_eq!(actor.id, 1);
    assert_eq!(actor.name.as_bytes(), b"Alex");
    assert_eq!(actor.title.as_bytes(), b"Hero");
    assert_eq!(actor.initial_level, 2);
    assert_eq!(actor.initial_equipment.accessory_id, 5);
    assert_eq!(actor.skills[0].skill_id, 7);
    assert_eq!(actor.state_ranks.0, [2, 3]);
    assert_eq!(actor.attribute_ranks.0, [4]);

    let saved = file::to_vec(|out| file::save_database(db, out, Engine::R2K, SaveOpt::default(), loaded.header));
    assert_eq!(saved, LDB);
}

#[test]
fn golden_map_loads_cleanly_and_saves_byte_for_byte() {
    let mut diag: Vec<Diagnostic> = Vec::new();
    let loaded = file::load_map_with(LMU, &mut diag).unwrap();
    assert!(diag.is_empty(), "unexpected diagnostics: {diag:?}");
    file::load_map_with(LMU, &mut StrictSink::new()).unwrap();

    let map = &loaded.value;
    assert_eq!((map.chipset_id, map.width, map.height), (3, 2, 1));
    assert_eq!(map.lower_layer.0, [0, 1]);
    assert_eq!(map.upper_layer.0, [10000, 10001]);

    let ev = &map.events[0];
    assert_eq!((ev.id, ev.x, ev.y), (1, 4, 5));
    assert_eq!(ev.name.as_bytes(), b"Door");
    let page = &ev.pages[0];
    assert!(page.condition.flags.switch_a);
    assert_eq!(page.condition.switch_a_id, 7);
    assert_eq!(page.move_route.move_commands[0].code, move_code::SWITCH_ON);
    assert_eq!(page.move_route.move_commands[0].parameter_a, 3);
    assert_eq!(page.event_commands[0].code, 10110);
    assert_eq!(page.event_commands[0].string.as_bytes(), b"Open");
    assert_eq!(page.event_commands[0].parameters, [1, 2]);

    let saved = file::to_vec(|out| file::save_map(map, out, Engine::R2K, SaveOpt::default(), loaded.header));
    assert_eq!(saved, LMU);
}

#[test]
fn golden_tree_map_loads_cleanly_and_saves_byte_for_byte() {
    let mut diag: Vec<Diagnostic> = Vec::new();
    let loaded = file::load_tree_map_with(LMT, &mut diag).unwrap();
    assert!(diag.is_empty(), "unexpected diagnostics: {diag:?}");
    file::load_tree_map_with(LMT, &mut StrictSink::new()).unwrap();

    let tree = &loaded.value;
    assert_eq!(tree.maps[0].name.as_bytes(), b"Town");
    assert_eq!(tree.maps[0].encounters[0].troop_id, 2);
    assert_eq!((tree.maps[0].area_rect.right, tree.maps[0].area_rect.bottom), (20, 15));
    assert_eq!(tree.tree_order, [0, 1]);
    assert_eq!(tree.active_node, 1);
    assert_eq!(
        (tree.start.party_map_id, tree.start.party_x, tree.start.party_y),
        (1, 4, 5)
    );

    let saved = file::to_vec(|out| file::save_tree_map(tree, out, Engine::R2K, SaveOpt::default(), loaded.header));
    assert_eq!(saved, LMT);
}

#[test]
fn golden_save_loads_cleanly_and_saves_byte_for_byte() {
    let mut diag: Vec<Diagnostic> = Vec::new();
    let loaded = file::load_save_with(LSD, &mut diag).unwrap();
    assert!(diag.is_empty(), "unexpected diagnostics: {diag:?}");
    file::load_save_with(LSD, &mut StrictSink::new()).unwrap();

    let save = &loaded.value;
    assert_eq!(save.title.hero_name.as_bytes(), b"Alex");
    assert_eq!((save.title.hero_level, save.title.hero_hp), (2, 50));
    assert_eq!(save.system.switches.get(0), Some(true));
    assert_eq!(save.system.switches.get(1), Some(false));
    assert_eq!(save.system.variables.0, [42]);
    assert_eq!(
        (
            save.party_location.map_id,
            save.party_location.position_x,
            save.party_location.position_y,
        ),
        (1, 4, 5)
    );
    assert_eq!(save.actors[0].name.as_bytes(), b"Alex");
    assert_eq!(save.inventory.party.0, [1]);
    assert_eq!(save.inventory.gold, 100);

    let saved = file::to_vec(|out| file::save_save(save, out, Engine::R2K, SaveOpt::default(), loaded.header));
    assert_eq!(saved, LSD);
}
