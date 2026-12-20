use rm2k::{Engine, SaveOpt, file};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

#[derive(Default)]
struct Tally {
    exact: usize,
    differs: usize,
    failed: usize,
    diagnostics: BTreeMap<&'static str, usize>,
}

/// Outcome of one file.
enum Outcome {
    Exact(Engine),
    Differs {
        engine: Engine,
        at: usize,
        original: usize,
        produced: usize,
    },
    Failed(String),
}

fn first_difference(a: &[u8], b: &[u8]) -> usize {
    a.iter()
        .zip(b)
        .position(|(x, y)| x != y)
        .unwrap_or_else(|| a.len().min(b.len()))
}

fn check(path: &Path, tally: &mut Tally) -> Outcome {
    let Ok(bytes) = std::fs::read(path) else {
        return Outcome::Failed("could not read".into());
    };
    let Some(ext) = path.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase) else {
        return Outcome::Failed("parse failed".into());
    };

    let mut diag = Vec::new();
    let opt = SaveOpt { preserve_header: true };

    macro_rules! check_format {
        ($load:path, $save:path, $preferred:expr) => {{
            let Ok(loaded) = $load(&bytes, &mut diag) else {
                return Outcome::Failed("parse failed".into());
            };
            for d in &diag {
                *tally.diagnostics.entry(d.kind.as_str()).or_default() += 1;
            }
            let first = $preferred(&loaded.value);
            let second = if first == Engine::R2K {
                Engine::R2K3
            } else {
                Engine::R2K
            };
            let mut best: Option<(Engine, Vec<u8>)> = None;
            for engine in [first, second] {
                let mut out = Vec::with_capacity(bytes.len());
                if $save(&loaded.value, &mut out, engine, opt, loaded.header).is_err() {
                    return Outcome::Failed("parse failed".into());
                }
                if out == bytes {
                    return Outcome::Exact(engine);
                }
                if best.is_none() {
                    best = Some((engine, out));
                }
            }
            let (engine, out) = best.expect("at least one attempt ran");
            Outcome::Differs {
                engine,
                at: first_difference(&bytes, &out),
                original: bytes.len(),
                produced: out.len(),
            }
        }};
    }

    match ext.as_str() {
        "ldb" => check_format!(
            file::load_database_with,
            file::save_database,
            |db: &rm2k::rpg::Database<'_>| { Engine::from_ldb_id(db.system.ldb_id) }
        ),
        "lmu" => check_format!(file::load_map_with, file::save_map, |_| Engine::R2K),
        "lmt" => check_format!(file::load_tree_map_with, file::save_tree_map, |_| Engine::R2K),
        "lsd" => check_format!(file::load_save_with, file::save_save, |_| Engine::R2K),
        _ => Outcome::Failed("parse failed".into()),
    }
}

fn collect(dir: &Path, out: &mut Vec<PathBuf>) {
    // Skipping it would report success over files that were never checked.
    let entries = std::fs::read_dir(dir).unwrap_or_else(|err| {
        eprintln!("cannot read {}: {err}", dir.display());
        std::process::exit(1);
    });
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect(&path, out);
        } else if matches!(
            path.extension()
                .and_then(|e| e.to_str())
                .map(str::to_ascii_lowercase)
                .as_deref(),
            Some("ldb" | "lmu" | "lmt" | "lsd")
        ) {
            out.push(path);
        }
    }
}

fn main() {
    let Some(root) = std::env::args().nth(1) else {
        eprintln!("usage: fixture_check <directory of RPG Maker games>");
        eprintln!();
        eprintln!("Loads every .ldb/.lmu/.lmt/.lsd found beneath the directory, re-serialises it");
        eprintln!("in memory, and reports whether the bytes match. Nothing is written to disk.");
        std::process::exit(2);
    };

    let mut files = Vec::new();
    collect(Path::new(&root), &mut files);
    files.sort();

    if files.is_empty() {
        eprintln!("no LCF files found beneath {root}");
        std::process::exit(1);
    }

    println!("checking {} files under {root}\n", files.len());

    let mut tally = Tally::default();
    for path in &files {
        let display = path.strip_prefix(&root).unwrap_or(path).display();
        match check(path, &mut tally) {
            Outcome::Exact(engine) => {
                tally.exact += 1;
                if std::env::var_os("VERBOSE").is_some() {
                    println!("EXACT   {display}  ({engine:?})");
                }
            }
            Outcome::Differs {
                engine,
                at,
                original,
                produced,
            } => {
                tally.differs += 1;
                println!(
                    "DIFFERS {display}  ({engine:?}) first difference at 0x{at:x}; {original} bytes in, {produced} out"
                );
            }
            Outcome::Failed(why) => {
                tally.failed += 1;
                println!("FAILED  {display}  {why}");
            }
        }
    }

    println!(
        "\n{} exact, {} differ, {} failed, of {} files",
        tally.exact,
        tally.differs,
        tally.failed,
        files.len()
    );

    if !tally.diagnostics.is_empty() {
        println!("\nrecovered problems (these are expected in real files):");
        for (kind, count) in &tally.diagnostics {
            println!("  {count:6}  {kind}");
        }
    }

    if tally.differs > 0 || tally.failed > 0 {
        std::process::exit(1);
    }
}
