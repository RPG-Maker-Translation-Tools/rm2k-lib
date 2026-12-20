use rm2k::{DbStr, Engine, SaveOpt, StrictSink, file};
use std::{env, fs, io::Write, path::PathBuf};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = env::args_os().skip(1);
    let (Some(input), Some(output), None) = (args.next(), args.next(), args.next()) else {
        return Err("usage: edit_tree_map <RPG_RT.lmt> <output>".into());
    };
    let input = PathBuf::from(input);
    let database = fs::read(input.with_file_name("RPG_RT.ldb"))?;
    let db = file::load_database_with(&database, &mut StrictSink::new())?;
    let engine = Engine::from_ldb_id(db.value.system.ldb_id);

    let bytes = fs::read(input)?;
    let mut tree = file::load_tree_map_with(&bytes, &mut StrictSink::new())?;
    let start = tree.value.start.party_map_id;
    let map = tree
        .value
        .maps
        .iter_mut()
        .find(|map| map.id == start)
        .ok_or("Starting map not found")?;
    map.name = DbStr::from_bytes(b"Home");

    let options = SaveOpt { preserve_header: true };
    let edited = file::to_vec(|out| file::save_tree_map(&tree.value, out, engine, options, tree.header));
    fs::File::create_new(&output)?.write_all(&edited)?;

    let saved = fs::read(output)?;
    let copy = file::load_tree_map(&saved)?;
    let home = copy
        .value
        .maps
        .iter()
        .find(|map| map.id == start)
        .ok_or("Missing starting map")?;
    assert_eq!(home.name.as_bytes(), b"Home");
    Ok(())
}
