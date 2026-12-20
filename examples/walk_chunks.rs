use rm2k::{ChunkIter, Ctx, Cursor, Engine, NullSink};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let path = std::env::args_os()
        .nth(1)
        .ok_or("usage: walk_chunks <file.ldb|lmu|lsd>")?;
    let bytes = std::fs::read(path)?;

    // No allocation: the header and every field borrow from `bytes`.
    let mut cursor = Cursor::new(&bytes);
    let header = cursor.lstring().ok_or("Missing header")?;
    println!("{}", header.escape_ascii());

    let mut sink = NullSink;
    let mut ctx = Ctx::new(Engine::R2K, &mut sink);
    let mut fields = ChunkIter::from_cursor(cursor);
    while let Some(field) = fields.next(&mut ctx, "root") {
        println!("field {:#04x}: {} bytes", field.id, field.data.len());
    }
    Ok(())
}
