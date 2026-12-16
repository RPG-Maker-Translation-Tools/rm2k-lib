//! Deserializes the input from JSON as each of the four file types, exercising human-readable `unescape` and
//! structural validation. Whatever deserializing accepts must re-encode to JSON and save for both engines into a
//! loadable LCF file.

use rm2k::{
    Engine, SaveOpt, file,
    rpg::{Database, Map, Save, TreeMap},
};
use std::hint::black_box;

const OPT: SaveOpt = SaveOpt { preserve_header: false };

macro_rules! check {
    ($ty:ty, $load:path, $save:path, $data:expr) => {{
        if let Ok(value) = serde_json::from_slice::<$ty>($data) {
            let reencoded = serde_json::to_vec(&value).expect("deserialized value must serialize");
            black_box(reencoded);
            for engine in [Engine::R2K, Engine::R2K3] {
                let saved = file::to_vec(|out| $save(&value, out, engine, OPT, &[]));
                assert!(
                    $load(&saved, &mut rm2k::NullSink).is_ok(),
                    "{} {engine:?}: own output must load",
                    stringify!($ty)
                );
            }
        }
    }};
}

fn main() {
    afl::fuzz!(|data: &[u8]| {
        check!(Database<'static>, file::load_database_with, file::save_database, data);
        check!(Map<'static>, file::load_map_with, file::save_map, data);
        check!(TreeMap<'static>, file::load_tree_map_with, file::save_tree_map, data);
        check!(Save<'static>, file::load_save_with, file::save_save, data);
    });
}
