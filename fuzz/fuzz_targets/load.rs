//! Loads the input as each of the four file formats. Whatever loads must save, saving the reloaded value must give the
//! same bytes again, and detaching it from its buffer must not change what it saves to. A strict load must succeed
//! exactly when the lenient one does with nothing to report, and then load the same value. The input is the raw file.

use rm2k::{Engine, SaveOpt, StrictSink, diag::DiagKind, file, owned::IntoOwned};

const OPT: SaveOpt = SaveOpt { preserve_header: true };
const ENGINES: [Engine; 2] = [Engine::R2K, Engine::R2K3];

/// Stability is only checked when the load was clean: a recovered file is corrupt input, and
/// its output is not required to be stable.
macro_rules! check {
    ($load:path, $save:path, $data:expr) => {{
        let mut diag = Vec::new();
        let lenient = $load($data, &mut diag);
        let strict = $load($data, &mut StrictSink::new());
        assert_eq!(
            strict.is_ok(),
            lenient.is_ok() && diag.is_empty(),
            "{}: strict load disagrees with diagnostics {diag:?}",
            stringify!($load)
        );
        if let Ok(loaded) = lenient {
            let recovered = diag.iter().any(|d| !matches!(d.kind, DiagKind::UnknownChunk));
            let header = loaded.header;
            let mut borrowed = Vec::new();

            for engine in ENGINES {
                let first = file::to_vec(|out| $save(&loaded.value, out, engine, OPT, header));
                if !recovered {
                    let mut ignored = Vec::new();
                    let reloaded = $load(&first, &mut ignored).expect("own output must load");
                    assert!(
                        ignored.iter().all(|d| matches!(d.kind, DiagKind::UnknownChunk)),
                        "{} {engine:?}: reload reported unexpected diagnostics: {ignored:?}",
                        stringify!($load)
                    );
                    let second = file::to_vec(|out| $save(&reloaded.value, out, engine, OPT, reloaded.header));
                    assert!(first == second, "{} {engine:?}: save is not stable", stringify!($load));
                }
                borrowed.push(first);
            }

            if let Ok(strict) = strict {
                let strict = file::to_vec(|out| $save(&strict.value, out, Engine::R2K3, OPT, strict.header));
                assert!(borrowed[1] == strict, "{}: strict load differs", stringify!($load));
            }

            let owned = loaded.value.into_owned();
            for (engine, borrowed) in ENGINES.into_iter().zip(borrowed) {
                let detached = file::to_vec(|out| $save(&owned, out, engine, OPT, header));
                assert!(
                    borrowed == detached,
                    "{}: detaching changed the save",
                    stringify!($load)
                );
            }
        }
    }};
}

fn main() {
    afl::fuzz!(|data: &[u8]| {
        check!(file::load_database_with, file::save_database, data);
        check!(file::load_map_with, file::save_map, data);
        check!(file::load_tree_map_with, file::save_tree_map, data);
        check!(file::load_save_with, file::save_save, data);
    });
}
