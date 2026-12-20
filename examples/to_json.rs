use rm2k::file;
use std::{io::Write, path::PathBuf};

fn main() {
    let mut args = std::env::args().skip(1);
    let (Some(input), output, None) = (args.next(), args.next().map(PathBuf::from), args.next()) else {
        eprintln!("usage: to_json <database.ldb> [out.json]");
        std::process::exit(2);
    };

    let bytes = std::fs::read(&input).unwrap_or_else(|err| {
        eprintln!("could not read {input}: {err}");
        std::process::exit(1);
    });

    let loaded = file::load_database(&bytes).unwrap_or_else(|err| {
        eprintln!("could not parse {input} as an LDB database: {err:?}");
        std::process::exit(1);
    });

    let json = serde_json::to_string_pretty(&loaded.value).expect("Database always serialises");

    match output {
        Some(path) => {
            let result = std::fs::File::create_new(&path).and_then(|mut file| file.write_all(json.as_bytes()));
            if let Err(err) = result {
                eprintln!("could not write {}: {err}", path.display());
                std::process::exit(1);
            }
        }
        None => print!("{json}"),
    }
}
