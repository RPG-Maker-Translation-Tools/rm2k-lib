use rm2k::{DbStr, Engine, SaveOpt, StrictSink, file};
use std::{env, fs, io::Write, path::PathBuf};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = env::args_os().skip(1);
    let (Some(input), Some(output), None) = (args.next(), args.next(), args.next()) else {
        return Err("usage: edit_map <Map0001.lmu> <output>".into());
    };
    let input = PathBuf::from(input);
    let database = fs::read(input.with_file_name("RPG_RT.ldb"))?;
    let db = file::load_database_with(&database, &mut StrictSink::new())?;
    let engine = Engine::from_ldb_id(db.value.system.ldb_id);

    let bytes = fs::read(input)?;
    let mut map = file::load_map_with(&bytes, &mut StrictSink::new())?;
    let event = map.value.events.first_mut().ok_or("No events on map")?;
    event.name = DbStr::from_bytes(b"Entrance");

    let options = SaveOpt { preserve_header: true };
    let edited = file::to_vec(|out| file::save_map(&map.value, out, engine, options, map.header));
    fs::File::create_new(&output)?.write_all(&edited)?;

    let saved = fs::read(output)?;
    let copy = file::load_map(&saved)?;
    assert_eq!(copy.value.events[0].name.as_bytes(), b"Entrance");
    Ok(())
}
