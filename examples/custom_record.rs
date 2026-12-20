use rm2k::{
    ChunkIter, Ctx, Cursor, Engine, LcfStruct, StrictSink, lcf_struct,
    wire::{MAX_VARINT_LEN, decode_varint, encode_varint},
};

lcf_struct! {
    #[cfg_attr(feature = "serde", derive(serde::Deserialize, serde::Serialize))]
    pub struct Position {
        0x01 x: i32 = 0,
        0x02 y: i32 = 0,
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut position = Position::defaults(Engine::R2K);
    position.x = 300;

    let mut bytes = Vec::new();
    position.write_body(&mut bytes, Engine::R2K)?;
    // A zero chunk ID ends a record.
    bytes.push(0);

    let mut sink = StrictSink::new();
    let mut ctx = Ctx::new(Engine::R2K, &mut sink);
    let copy = Position::read_stream(&mut ChunkIter::from_cursor(Cursor::new(&bytes)), &mut ctx);
    if let Some(diag) = ctx.latched() {
        return Err(diag.to_string().into());
    }
    assert_eq!((copy.x, copy.y), (300, 0));
    println!("{bytes:02x?}");

    // The compressed integer every ID and length in LCF is stored as.
    let mut number = [0; MAX_VARINT_LEN];
    let len = encode_varint(300, &mut number);
    assert_eq!(decode_varint(&number[..len]).map(|read| read.value), Some(300));
    Ok(())
}
