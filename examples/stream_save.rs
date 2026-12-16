use rm2k::{CountSink, Engine, SaveOpt, file, sink::IoSink};
use std::{env, fs, io::BufWriter, io::Write};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = env::args_os().skip(1);
    let (Some(input), Some(output), None) = (args.next(), args.next(), args.next()) else {
        return Err("usage: stream_save <RPG_RT.ldb> <output>".into());
    };
    let bytes = fs::read(input)?;
    let db = file::load_database(&bytes)?;
    let engine = Engine::from_ldb_id(db.value.system.ldb_id);
    let options = SaveOpt { preserve_header: true };

    // Size the output without storing it, then write it through `std::io` without building it in memory.
    let mut size = CountSink::new();
    let Ok(()) = file::save_database(&db.value, &mut size, engine, options, db.header);
    println!("Writing {} bytes", size.len());

    let mut out = IoSink(BufWriter::new(fs::File::create_new(output)?));
    file::save_database(&db.value, &mut out, engine, options, db.header)?;
    out.0.flush()?;
    Ok(())
}
