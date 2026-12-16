//! Deserializes the input from postcard as each of the four file types, the way an edited export comes back in.
//! Whatever deserializing accepts must save for both engines, and the saved file must load. Its diagnostics are not
//! checked: deserializing accepts an unknown chunk whose id collides with a known field's, which reloads with
//! duplicate, short or overlong chunks, as the serde module documents.

use rm2k::{
    Engine, SaveOpt, file,
    rpg::{Database, Map, Save, TreeMap},
};
use std::hint::black_box;

const OPT: SaveOpt = SaveOpt { preserve_header: false };

macro_rules! check {
    ($ty:ty, $load:path, $save:path, $data:expr) => {{
        if let Ok(value) = postcard::from_bytes::<$ty>($data) {
            let reencoded = postcard::to_allocvec(&value).expect("deserialized value must serialize");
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
