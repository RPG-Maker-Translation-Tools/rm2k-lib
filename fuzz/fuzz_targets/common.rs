//! The oracle shared by the deserializing targets.

use rm2k::Engine;

pub const ENGINES: [Engine; 2] = [Engine::R2K, Engine::R2K3];

/// The JSON text `check!` looks for to tell a value holds unknown chunks. Fails loudly if a rename or a serde
/// attribute ever stops an empty list from serializing under this key, which would silently skip the stability check.
pub const UNKNOWN_MARKER: &str = r#""unknown_chunks":[{"#;

pub fn assert_marker_serializes() {
    use rm2k::LcfStruct;
    let json = serde_json::to_string(&rm2k::rpg::Map::defaults(Engine::R2K)).unwrap();
    assert!(
        json.contains(r#""unknown_chunks":[]"#),
        "`unknown_chunks` no longer serializes as expected; fix UNKNOWN_MARKER"
    );
}

/// Whatever `$decode` accepts must re-encode with `$encode` and save for both engines into a file that loads. Without
/// unknown chunks it must also load with nothing to report and save to the same bytes again. With them it need not: one
/// whose id collides with a known field's is accepted and reloads differently, as the serde module documents.
macro_rules! check {
    ($ty:ty, $decode:expr, $encode:path, $load:path, $save:path) => {{
        if let Ok(value) = $decode {
            let value: $ty = value;
            std::hint::black_box($encode(&value).expect("deserialized value must serialize"));
            let json = serde_json::to_string(&value).expect("deserialized value must serialize");
            // Strings escape their quotes, so this only matches a non-empty field.
            let unknown = json.contains(common::UNKNOWN_MARKER);
            for engine in common::ENGINES {
                let opt = rm2k::SaveOpt { preserve_header: false };
                let first = rm2k::file::to_vec(|out| $save(&value, out, engine, opt, &[]));
                let mut diag = Vec::new();
                let reloaded = $load(&first, &mut diag).expect("own output must load");
                if !unknown {
                    assert!(
                        diag.is_empty(),
                        "{} {engine:?}: reload reported {diag:?}",
                        stringify!($ty)
                    );
                    let second = rm2k::file::to_vec(|out| $save(&reloaded.value, out, engine, opt, &[]));
                    assert!(first == second, "{} {engine:?}: save is not stable", stringify!($ty));
                }
            }
        }
    }};
}

/// Runs `check!` for each of the four file types, decoding `$data` with `$decode::<Type>` and encoding with `$encode`.
macro_rules! check_all {
    ($decode:path, $encode:path, $data:expr) => {{
        use rm2k::{
            file,
            rpg::{Database, Map, Save, TreeMap},
        };
        check!(
            Database<'static>,
            $decode($data),
            $encode,
            file::load_database_with,
            file::save_database
        );
        check!(
            Map<'static>,
            $decode($data),
            $encode,
            file::load_map_with,
            file::save_map
        );
        check!(
            TreeMap<'static>,
            $decode($data),
            $encode,
            file::load_tree_map_with,
            file::save_tree_map
        );
        check!(
            Save<'static>,
            $decode($data),
            $encode,
            file::load_save_with,
            file::save_save
        );
    }};
}
