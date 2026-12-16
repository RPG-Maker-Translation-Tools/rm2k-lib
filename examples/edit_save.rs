use rm2k::{Engine, SaveOpt, StrictSink, file};
use std::{env, fs, io::Write, path::PathBuf};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = env::args_os().skip(1);
    let (Some(input), Some(output), None) = (args.next(), args.next(), args.next()) else {
        return Err("usage: edit_save <Save01.lsd> <output>".into());
    };
    let input = PathBuf::from(input);
    let database = fs::read(input.with_file_name("RPG_RT.ldb"))?;
    let db = file::load_database_with(&database, &mut StrictSink::new())?;
    let engine = Engine::from_ldb_id(db.value.system.ldb_id);

    let bytes = fs::read(input)?;
    let mut save = file::load_save_with(&bytes, &mut StrictSink::new())?;
    save.value.inventory.gold = 500;

    let options = SaveOpt { preserve_header: true };
    let edited = file::to_vec(|out| file::save_save(&save.value, out, engine, options, save.header));
    fs::File::create_new(&output)?.write_all(&edited)?;

    let saved = fs::read(output)?;
    let copy = file::load_save(&saved)?;
    assert_eq!(copy.value.inventory.gold, 500);
    Ok(())
}
