use rm2k::{Engine, ReadError, Setup, file, owned::IntoOwned, rpg::Database};

/// The database outlives the file buffer it was parsed from.
fn load(path: &std::ffi::OsStr) -> Result<Database<'static>, Box<dyn std::error::Error>> {
    let bytes = std::fs::read(path)?;
    let db = file::load_database(&bytes).map_err(|err: ReadError| err.to_string())?;
    Ok(db.value.into_owned())
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let path = std::env::args_os().nth(1).ok_or("usage: actor_levels <RPG_RT.ldb>")?;
    let mut db = load(&path)?;
    let engine = Engine::from_ldb_id(db.system.ldb_id);

    // Fills in the defaults `RPG_RT` applies after loading. Do not save the result for a byte-exact edit.
    db.setup(engine);
    for actor in db.actors.iter() {
        println!(
            "{}: up to level {}",
            actor.name.as_bytes().escape_ascii(),
            actor.final_level
        );
    }
    Ok(())
}
