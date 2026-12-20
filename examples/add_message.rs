use rm2k::{DbStr, Engine, EventCommand, SaveOpt, file, rpg::enums::EventPageTrigger};
use std::{env, fs, io::Write, path::PathBuf};

/// Show Message.
const SHOW_MESSAGE: i32 = 10110;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = env::args_os().skip(1);
    let (Some(input), Some(output), None) = (args.next(), args.next(), args.next()) else {
        return Err("usage: add_message <Map0001.lmu> <output>".into());
    };
    let input = PathBuf::from(input);
    let database = fs::read(input.with_file_name("RPG_RT.ldb"))?;
    let engine = Engine::from_ldb_id(file::load_database(&database)?.value.system.ldb_id);

    let bytes = fs::read(&input)?;
    let mut map = file::load_map(&bytes)?;
    let page = map
        .value
        .events
        .first_mut()
        .and_then(|event| event.pages.first_mut())
        .ok_or("No event pages on map")?;
    page.trigger = EventPageTrigger::ACTION;
    page.condition.flags.switch_a = true;
    page.condition.switch_a_id = 7;
    page.event_commands.0.insert(
        0,
        EventCommand {
            code: SHOW_MESSAGE,
            indent: 0,
            string: DbStr::from_bytes(b"Welcome!"),
            parameters: vec![],
        },
    );

    let options = SaveOpt { preserve_header: true };
    let edited = file::to_vec(|out| file::save_map(&map.value, out, engine, options, map.header));
    fs::File::create_new(output)?.write_all(&edited)?;
    Ok(())
}
