# rm2k-lib

Reads and writes the binary formats RPG Maker 2000 and 2003 use: `LDB` (database), `LMU` (map), `LMT` (map tree) and `LSD` (save). A from-scratch Rust rewrite of [liblcf](https://github.com/EasyRPG/liblcf), built around three goals: run free-standing under `no_std`, be perfectly round-trip, be **BLAZINGLY 🦀 FAST 🔥🔥**

Ports:

- [C API](capi/README.md) ([C17 example](capi/README.md#getting-started)).
- [WASM](wasm/README.md) ([browser and Node.js examples](wasm/README.md#getting-started)).
- [Python](python/README.md) ([Python 3.10 example](python/README.md#getting-started)).

## Installation

Requires Rust 1.85 or newer.

```sh
cargo add rm2k-lib
```

### Features

| Feature | Gives you |
| --- | --- |
| _(none)_ | Allocation-free cursors, chunks and event iterators under `no_std`. |
| `alloc` | Typed files, editing and saving under `no_std`. |
| `std` _(default)_ | `alloc` plus `sink::IoSink` for `std::io::Write`. |
| `serde` | `alloc` plus serialization for the data model. |

## Usage

### Rename the first actor

```rust,no_run
use rm2k::{DbStr, Engine, SaveOpt, file};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let bytes = std::fs::read("RPG_RT.ldb")?;
    let mut db = file::load_database(&bytes)?;
    let engine = Engine::from_ldb_id(db.value.system.ldb_id);
    let actor = db.value.actors.first_mut().ok_or("No actors in database")?;
    actor.name = DbStr::from_bytes(b"Hero");

    let options = SaveOpt { preserve_header: true };
    let output = file::to_vec(|out| file::save_database(&db.value, out, engine, options, db.header));
    std::fs::write("edited.ldb", output)?;
    Ok(())
}
```

### Examples and tests

- [Examples guide](./examples/README.md)
- [Test guide](./tests/README.md)

### Strings

**This crate never transcodes text, and never guesses an encoding.** RPG Maker 2k/3 stores strings in whatever legacy codepage the authoring machine used - Shift-JIS for Japanese games, CP1252 for western ones. Strings come out as `&[u8]`, decode with whatever you prefer once you know the codepage, typically from `RPG_RT.ini`'s `[EasyRPG] Encoding` key.

### Leniency

Loaders recover from malformed fields by default. Recoveries are _reported_: pass a `DiagSink` and you get a structured list of what was wrong and where. Pass `StrictSink` to turn the first problem into an error.

**Chunks this schema does not know are kept.** real files carry ids from later `RPG_RT` builds, EasyRPG extensions and third-party editors. They are still reported as `DiagKind::UnknownChunk`.

Every load also has a memory budget (`rm2k::cursor::STRUCT_BUDGET`, 64 MiB; about a million event commands in one file). The plain `load_*` functions fail with `ReadError::Strict` when a file exceeds it, instead of returning a shortened value. A `_with` loader keeps what fit and reports `EntryBudgetExhausted`; a `_checked` loader fails like the plain one but still reports to your sink.

### Serde

Enable `serde` to serialize and deserialize game data. Human-readable formats keep printable ASCII, double backslashes and escape other bytes as `\xNN`. Binary formats receive raw bytes.

## Acknowledgements

Most of the RPG Maker 2k/3 format handling was written referencing [liblcf](https://github.com/EasyRPG/liblcf), a part of the EasyRPG project, a [MIT-licensed](./COPYING-liblcf) library.

## Support

[Me](https://github.com/savannstm), the maintainer of this project, is a poor college student from Eastern Europe.

If you could, please consider supporting us through:

- [Boosty](https://boosty.to/mcdeimos) (has lower fees)
- [Ko-fi](https://ko-fi.com/savannstm)

Even if you don't, we will still continue working on the project anyways.

## License

Licensed under [WTFPL](https://www.wtfpl.net/).
