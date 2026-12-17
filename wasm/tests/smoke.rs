#![cfg(target_arch = "wasm32")]

use js_sys::Array;
use rm2k::{
    Engine, LcfStruct, SaveOpt, file,
    rpg::{Class, Database, Map, Save, TreeMap},
};
use wasm_bindgen::{JsCast, JsValue};
use wasm_bindgen_test::wasm_bindgen_test;

#[wasm_bindgen_test]
fn database_round_trips_through_the_wasm_boundary() {
    let value = Database::defaults(Engine::R2K);
    let original = file::to_vec(|out| file::save_database(&value, out, Engine::R2K, SaveOpt::default(), b""));

    let loaded = rm2k_wasm::load_database(&original).unwrap();
    let round_tripped = rm2k_wasm::save_database(loaded.value, rm2k_wasm::Engine::R2K, false, &[]).unwrap();
    assert_eq!(round_tripped, original);
}

#[wasm_bindgen_test]
fn database_r2k3_round_trips_through_the_wasm_boundary() {
    let mut value = Database::defaults(Engine::R2K3);
    value.classes.0.push(Class::defaults(Engine::R2K3));
    let original = file::to_vec(|out| file::save_database(&value, out, Engine::R2K3, SaveOpt::default(), b""));

    let loaded = rm2k_wasm::load_database(&original).unwrap();
    let round_tripped = rm2k_wasm::save_database(loaded.value, rm2k_wasm::Engine::R2K3, false, &[]).unwrap();
    assert_eq!(round_tripped, original);
}

#[wasm_bindgen_test]
fn map_round_trips_through_the_wasm_boundary() {
    let value = Map::defaults(Engine::R2K);
    let original = file::to_vec(|out| file::save_map(&value, out, Engine::R2K, SaveOpt::default(), b""));

    let loaded = rm2k_wasm::load_map(&original).unwrap();
    let round_tripped = rm2k_wasm::save_map(loaded.value, rm2k_wasm::Engine::R2K, false, &[]).unwrap();
    assert_eq!(round_tripped, original);
}

#[wasm_bindgen_test]
fn save_round_trips_through_the_wasm_boundary() {
    let value = Save::defaults(Engine::R2K);
    let original = file::to_vec(|out| file::save_save(&value, out, Engine::R2K, SaveOpt::default(), b""));

    let loaded = rm2k_wasm::load_save(&original).unwrap();
    let round_tripped = rm2k_wasm::save_save(loaded.value, rm2k_wasm::Engine::R2K, false, &[]).unwrap();
    assert_eq!(round_tripped, original);
}

#[wasm_bindgen_test]
fn tree_map_round_trips_through_the_wasm_boundary() {
    let value = TreeMap::defaults(Engine::R2K);
    let original = file::to_vec(|out| file::save_tree_map(&value, out, Engine::R2K, SaveOpt::default(), b""));

    let loaded = rm2k_wasm::load_tree_map(&original).unwrap();
    let round_tripped = rm2k_wasm::save_tree_map(loaded.value, rm2k_wasm::Engine::R2K, false, &[]).unwrap();
    assert_eq!(round_tripped, original);
}

#[wasm_bindgen_test]
fn engine_from_ldb_id_is_2003_or_2000() {
    assert!(matches!(rm2k_wasm::engine_from_ldb_id(2003), rm2k_wasm::Engine::R2K3));
    assert!(matches!(rm2k_wasm::engine_from_ldb_id(2000), rm2k_wasm::Engine::R2K));
    assert!(matches!(rm2k_wasm::engine_from_ldb_id(0), rm2k_wasm::Engine::R2K));
}

#[wasm_bindgen_test]
fn loading_fewer_bytes_than_a_header_is_an_error() {
    assert!(rm2k_wasm::load_database(&[]).is_err());
    assert!(rm2k_wasm::load_map(&[]).is_err());
}

#[wasm_bindgen_test]
fn saving_a_value_that_is_not_a_database_is_an_error() {
    let not_a_database = JsValue::from_f64(1.0);
    assert!(rm2k_wasm::save_database(not_a_database, rm2k_wasm::Engine::R2K, false, &[]).is_err());
}

#[wasm_bindgen_test]
fn a_bad_magic_is_a_diagnostic_and_the_header_survives_the_boundary() {
    let mut altered = file::to_vec(|out| {
        file::save_database(
            &Database::defaults(Engine::R2K),
            out,
            Engine::R2K,
            SaveOpt::default(),
            b"",
        )
    });
    // The length prefix is byte 0, so this turns "LcfDataBase" into "XcfDataBase".
    altered[1] = b'X';

    let loaded = rm2k_wasm::load_database(&altered).unwrap();
    assert_eq!(loaded.header, b"XcfDataBase");
    let diagnostics: Array = loaded.diagnostics.unchecked_into();
    assert!(diagnostics.length() >= 1);

    let header = loaded.header.clone();
    let kept = rm2k_wasm::save_database(loaded.value, rm2k_wasm::Engine::R2K, true, &header).unwrap();
    assert_eq!(kept, altered);
}

#[wasm_bindgen_test]
fn setup_database_resolves_actor_defaults_and_rejects_invalid_values() {
    let mut db = Database::defaults(Engine::R2K);
    let mut actor = rm2k::rpg::Actor::defaults(Engine::R2K);
    actor.id = 1;
    db.actors.push(actor);
    let bytes = file::to_vec(|out| file::save_database(&db, out, Engine::R2K, SaveOpt::default(), b""));

    let loaded = rm2k_wasm::load_database(&bytes).unwrap();
    let resolved = rm2k_wasm::setup_database(&loaded.value, rm2k_wasm::Engine::R2K3).unwrap();
    let round_tripped = rm2k_wasm::save_database(resolved, rm2k_wasm::Engine::R2K3, false, &[]).unwrap();
    let reparsed = file::load_database(&round_tripped).unwrap().value;
    assert_eq!(reparsed.actors[0].final_level, 99);

    // The wasm entry point only converts the actors, so it must keep agreeing with the whole-database setup.
    let mut expected = file::load_database(&bytes).unwrap().value;
    rm2k::Setup::setup(&mut expected, Engine::R2K3);
    assert_eq!(reparsed, expected);

    assert!(rm2k_wasm::setup_database(&JsValue::from_f64(1.0), rm2k_wasm::Engine::R2K).is_err());
}

#[wasm_bindgen_test]
fn save_database_stream_flushes_across_chunk_boundary_and_propagates_errors() {
    let mut db = Database::defaults(Engine::R2K);
    db.unknown_chunks.push(rm2k::UnknownChunk {
        id: 240,
        data: vec![0xAB; 70_000],
        anchor: 0,
    });
    let expected = file::to_vec(|out| file::save_database(&db, out, Engine::R2K, SaveOpt::default(), b""));
    let loaded = rm2k_wasm::load_database(&expected).unwrap();

    let collected = Array::new();
    let push_cb = js_sys::Function::new_with_args("out, chunk", "out.push(chunk);").bind1(&JsValue::NULL, &collected);
    let push_fn: &js_sys::Function = push_cb.unchecked_ref();
    rm2k_wasm::save_database_stream(loaded.value.clone(), rm2k_wasm::Engine::R2K, false, &[], push_fn).unwrap();
    assert!(collected.length() >= 2, "expected multiple stream chunks");

    let mut actual = Vec::new();
    for part in collected.iter() {
        actual.extend(js_sys::Uint8Array::new(&part).to_vec());
    }
    assert_eq!(actual, expected);

    let throwing = js_sys::Function::new_no_args("throw new Error('boom');");
    assert!(rm2k_wasm::save_database_stream(loaded.value, rm2k_wasm::Engine::R2K, false, &[], &throwing).is_err());
    assert!(rm2k_wasm::save_database_stream(JsValue::NULL, rm2k_wasm::Engine::R2K, false, &[], &throwing).is_err());
}

#[wasm_bindgen_test]
fn walk_chunks_and_varints_handle_valid_and_edge_inputs() {
    let db = Database::defaults(Engine::R2K);
    let bytes = file::to_vec(|out| file::save_database(&db, out, Engine::R2K, SaveOpt::default(), b""));
    let walked = rm2k_wasm::walk_chunks(&bytes).unwrap();
    assert_eq!(walked.header().to_vec(), rm2k::wire::LDB_HEADER);
    assert_eq!(walked.fields().length(), walked.fields().length());
    assert!(walked.fields().length() > 0);

    assert!(rm2k_wasm::walk_chunks(&[]).is_err());
    assert!(rm2k_wasm::walk_chunks(&[0x05]).is_err());

    let reports = |input: &[u8]| js_sys::Array::from(&rm2k_wasm::walk_chunks(input).unwrap().diagnostics()).length();
    assert_eq!(reports(&bytes), 0);
    assert_eq!(reports(&bytes[..bytes.len() - 1]), 1);

    let encoded = rm2k_wasm::encode_varint(300);
    assert_eq!(encoded, [0x82, 0x2C]);
    let decoded = rm2k_wasm::decode_varint(&encoded).unwrap();
    assert_eq!((decoded.value, decoded.consumed), (300, 2));

    let overflow = rm2k_wasm::decode_varint(&[0x90, 0x80, 0x80, 0x80, 0x00]).unwrap();
    assert_eq!((overflow.value, overflow.consumed), (0, 5));
    assert!(rm2k_wasm::decode_varint(&[0x80]).is_none());
}
