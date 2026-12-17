//! Files written by RPG Maker 2003 itself, from an empty project. Unlike the 2000 fixtures, they exercise the
//! 2003-only fields, `db_version` and `persist2k` against bytes this crate did not produce.

use rm2k::{Diagnostic, Engine, SaveOpt, StrictSink, file};

const LDB: &[u8] = include_bytes!("fixtures/2003/RPG_RT.ldb");
const LMU: &[u8] = include_bytes!("fixtures/2003/Map0001.lmu");
const LMT: &[u8] = include_bytes!("fixtures/2003/RPG_RT.lmt");
const LSD: &[u8] = include_bytes!("fixtures/2003/Save01.lsd");

#[test]
fn a_2003_database_loads_cleanly_and_saves_byte_for_byte() {
    let mut diag: Vec<Diagnostic> = Vec::new();
    let loaded = file::load_database_with(LDB, &mut diag).unwrap();
    assert!(diag.is_empty(), "unexpected diagnostics: {diag:?}");
    file::load_database_with(LDB, &mut StrictSink::new()).unwrap();

    let engine = Engine::from_ldb_id(loaded.value.system.ldb_id);
    assert_eq!(engine, Engine::R2K3);
    let saved = file::to_vec(|out| file::save_database(&loaded.value, out, engine, SaveOpt::default(), loaded.header));
    assert!(saved == LDB, "database differs from RPG Maker's own bytes");
}

#[test]
fn a_2003_map_loads_cleanly_and_saves_byte_for_byte() {
    let mut diag: Vec<Diagnostic> = Vec::new();
    let loaded = file::load_map_with(LMU, &mut diag).unwrap();
    assert!(diag.is_empty(), "unexpected diagnostics: {diag:?}");
    let saved = file::to_vec(|out| file::save_map(&loaded.value, out, Engine::R2K3, SaveOpt::default(), loaded.header));
    assert!(saved == LMU, "map differs from RPG Maker's own bytes");
}

#[test]
fn a_2003_tree_map_loads_cleanly_and_saves_byte_for_byte() {
    let mut diag: Vec<Diagnostic> = Vec::new();
    let loaded = file::load_tree_map_with(LMT, &mut diag).unwrap();
    assert!(diag.is_empty(), "unexpected diagnostics: {diag:?}");
    let saved =
        file::to_vec(|out| file::save_tree_map(&loaded.value, out, Engine::R2K3, SaveOpt::default(), loaded.header));
    assert!(saved == LMT, "map tree differs from RPG Maker's own bytes");
}

#[test]
fn a_2003_save_loads_cleanly_and_saves_byte_for_byte() {
    let mut diag: Vec<Diagnostic> = Vec::new();
    let loaded = file::load_save_with(LSD, &mut diag).unwrap();
    assert!(diag.is_empty(), "unexpected diagnostics: {diag:?}");
    let saved =
        file::to_vec(|out| file::save_save(&loaded.value, out, Engine::R2K3, SaveOpt::default(), loaded.header));
    assert!(saved == LSD, "save differs from RPG Maker's own bytes");
}

#[test]
fn the_2003_project_has_a_party_start() {
    let tree = file::load_tree_map(LMT).unwrap().value;
    assert!(tree.start.party_map_id > 0);
}
