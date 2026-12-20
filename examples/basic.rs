use rm2k::{DbStr, Engine, SaveOpt, StrictSink, file};
use std::{env, fs, io::Write};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = env::args_os().skip(1);
    let (Some(input), Some(output), None) = (args.next(), args.next(), args.next()) else {
        return Err("usage: basic <RPG_RT.ldb> <output>".into());
    };
    let bytes = fs::read(input)?;
    let mut db = file::load_database_with(&bytes, &mut StrictSink::new())?;
    let engine = Engine::from_ldb_id(db.value.system.ldb_id);
    let actor = db.value.actors.first_mut().ok_or("No actors in database")?;
    actor.name = DbStr::from_bytes(b"Hero");

    let options = SaveOpt { preserve_header: true };
    let edited = file::to_vec(|out| file::save_database(&db.value, out, engine, options, db.header));
    fs::File::create_new(&output)?.write_all(&edited)?;

    let saved = fs::read(output)?;
    let copy = file::load_database(&saved)?;
    assert_eq!(copy.value.actors[0].name.as_bytes(), b"Hero");
    Ok(())
}
