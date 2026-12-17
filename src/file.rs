//! Load a whole file from bytes, edit [`Loaded::value`] and write it to a [`Sink`].
//!
//! - A database (`RPG_RT.ldb`) goes through [`load_database`] and [`save_database`].
//! - A map (`MapNNNN.lmu`) goes through [`load_map`] and [`save_map`].
//! - The map tree (`RPG_RT.lmt`) goes through [`load_tree_map`] and [`save_tree_map`].
//! - A saved game (`SaveNN.lsd`) goes through [`load_save`] and [`save_save`].
//!
//! Each loader also has a `_with` form, such as [`load_database_with`], [`load_map_with`],
//! [`load_tree_map_with`] and [`load_save_with`].
//!
//! Every `save_*` function takes the [`Engine`] to write for, and a wrong one is not reported: saving for
//! RPG Maker 2000 drops the 2003-only fields. Take it from the game's database with
//! [`Engine::from_ldb_id`]; only a database records which engine it is.
//!
//! Use a plain loader when you only need the data. The `_with` variant also
//! sends recoverable problems to a [`DiagSink`]. Both return a [`Loaded`] value
//! with the original header alongside the parsed records.
//!
//! This example collects diagnostics and uses [`to_vec`] to write a database
//! copy with its original header.
//!
//! ```no_run
//! use rm2k::{Engine, SaveOpt, file};
//!
//! # fn main() -> Result<(), Box<dyn std::error::Error>> {
//! let bytes = std::fs::read("RPG_RT.ldb")?;
//! let mut diagnostics = Vec::new();
//! let db = file::load_database_with(&bytes, &mut diagnostics)?;
//! let engine = Engine::from_ldb_id(db.value.system.ldb_id);
//! let options = SaveOpt { preserve_header: true };
//! let output = file::to_vec(|out| file::save_database(&db.value, out, engine, options, db.header));
//! println!("Recovered issues = {}", diagnostics.len());
//! std::fs::write("copy.ldb", output)?;
//! # Ok(())
//! # }
//! ```

use crate::{
    cursor::{ChunkIter, Ctx, Cursor},
    diag::{DiagKind, DiagSink, NullSink},
    engine::{Engine, SaveOpt},
    error::ReadError,
    field::{LcfStruct, check_consumed},
    rpg::{Database, Map, Save, TreeMap},
    sink::Sink,
    wire,
};
use alloc::vec::Vec;

/// Read the length-prefixed magic at the head of a file.
///
/// The bytes are returned as they appear. A wrong length is fatal, wrong content
/// is a warning it parses through - and that split is preserved here.
///
/// # Errors
///
/// [`ReadError::UnexpectedEof`] if the buffer is too short for the declared magic.
pub fn read_magic<'a>(cur: &mut Cursor<'a>) -> Result<&'a [u8], ReadError> {
    read_magic_checked(cur).map(|(header, _)| header)
}

fn read_magic_checked<'a>(cur: &mut Cursor<'a>) -> Result<(&'a [u8], bool), ReadError> {
    let Some(len) = cur.varint() else {
        cur.skip(usize::MAX);
        return Err(ReadError::UnexpectedEof { offset: cur.offset() });
    };
    // Past the end, where the input ran out: `take` leaves the cursor in place, so jump to the end first.
    let Some(header) = cur.take(len.value as usize) else {
        cur.skip(usize::MAX);
        return Err(ReadError::UnexpectedEof { offset: cur.offset() });
    };
    Ok((header, len.overflow))
}

/// Read the magic and open the load's context, reporting a bad length or wrong content.
fn read_header<'a, 'd>(
    cur: &mut Cursor<'a>,
    diag: &'d mut dyn DiagSink,
    name: &'static str,
    magic: &[u8],
) -> Result<(&'a [u8], Ctx<'d>), ReadError> {
    let (header, len_overflow) = read_magic_checked(cur)?;

    // The engine is irrelevant while reading; see the module docs.
    let mut ctx = Ctx::new(Engine::R2K, diag);
    if len_overflow {
        ctx.report(name, 0, 0, DiagKind::BadVarint);
    }
    // A latching sink stops at its first diagnostic.
    if !ctx.should_abort() && header != magic {
        ctx.report(name, 0, 0, DiagKind::BadMagic);
    }
    if let Some(diag) = ctx.latched() {
        return Err(ReadError::Strict(diag));
    }
    Ok((header, ctx))
}

/// The header to write: the preserved one when asked and present, else the format's magic.
const fn header_or<'a>(opt: SaveOpt, header: &'a [u8], magic: &'a [u8]) -> &'a [u8] {
    if opt.preserve_header && !header.is_empty() {
        header
    } else {
        magic
    }
}

/// What a successful load produced.
///
/// The header travels alongside the value because saving can be asked to preserve it verbatim,
/// and a few games ship files whose magic is not the canonical one.
#[derive(Clone, Debug)]
pub struct Loaded<'a, T> {
    /// The parsed root struct.
    pub value: T,
    /// The file's magic string, exactly as it appeared.
    pub header: &'a [u8],
}

impl<T> core::ops::Deref for Loaded<'_, T> {
    type Target = T;
    #[inline]
    fn deref(&self) -> &T {
        &self.value
    }
}

/// Fail on a strict sink's latched problem, and when `complete`, on data a load budget dropped.
fn finish(ctx: &Ctx<'_>, complete: bool) -> Result<(), ReadError> {
    let hit = if complete { ctx.budget_hit() } else { None };
    ctx.latched()
        .or(hit)
        .map_or(Ok(()), |diag| Err(ReadError::Strict(diag)))
}

/// Generate a load/save pair for one format.
macro_rules! format_io {
    (
        $(#[$meta:meta])*
        $load:ident, $load_with:ident, $load_checked:ident, $inner:ident, $save:ident, $ty:ident, $magic:path, $zero:literal
    ) => {
        $(#[$meta])*
        ///
        /// # Errors
        ///
        /// Fails when the file is too short to hold a header, or, with a
        /// [`StrictSink`](crate::diag::StrictSink), at the first recoverable problem
        /// ([`ReadError::Strict`]). The plain loader also fails with [`ReadError::Strict`] when the file is so large
        /// it exhausts the load's memory budget ([`STRUCT_BUDGET`](crate::cursor::STRUCT_BUDGET)), rather than
        /// dropping the rest; use the `_with` form to load such a file partially. Otherwise a wrong magic, an unknown chunk or a truncated field
        /// are recovered from and reported as diagnostics.
        pub fn $load(buf: &[u8]) -> Result<Loaded<'_, $ty<'_>>, ReadError> {
            $inner(buf, &mut NullSink, true)
        }

        $(#[$meta])*
        ///
        /// Recoverable problems are reported to `diag`; pass
        /// [`StrictSink`](crate::diag::StrictSink) to stop at the first one.
        ///
        /// # Errors
        ///
        /// As the loader above.
        pub fn $load_with<'a>(
            buf: &'a [u8],
            diag: &mut dyn DiagSink,
        ) -> Result<Loaded<'a, $ty<'a>>, ReadError> {
            $inner(buf, diag, false)
        }

        $(#[$meta])*
        ///
        /// Like the `_with` loader, but fails with [`ReadError::Strict`] when a load budget dropped data, as
        /// the plain loader does, while still reporting the other problems to `diag`.
        ///
        /// # Errors
        ///
        /// As the plain loader.
        pub fn $load_checked<'a>(
            buf: &'a [u8],
            diag: &mut dyn DiagSink,
        ) -> Result<Loaded<'a, $ty<'a>>, ReadError> {
            $inner(buf, diag, true)
        }

        fn $inner<'a>(
            buf: &'a [u8],
            diag: &mut dyn DiagSink,
            complete: bool,
        ) -> Result<Loaded<'a, $ty<'a>>, ReadError> {
            let mut cur = Cursor::new(buf);
            let (header, mut ctx) = read_header(&mut cur, diag, <$ty as LcfStruct>::NAME, $magic)?;

            let mut chunks = ChunkIter::from_cursor(cur);
            let value = <$ty as LcfStruct>::read_stream(&mut chunks, &mut ctx);
            let name = <$ty as LcfStruct>::NAME;
            if $zero {
                chunks.check_terminated(&mut ctx, name, 0);
            }
            if !$zero && chunks.terminated() && chunks.cursor().is_empty() {
                // This root has no terminator, and saving would drop the one found.
                let offset = chunks.cursor().offset().wrapping_sub(1);
                ctx.report(name, 0, offset, DiagKind::TrailingBytes);
            } else {
                check_consumed(chunks.cursor(), &mut ctx, name, 0);
            }
            finish(&ctx, complete)?;
            Ok(Loaded { value, header })
        }

        $(#[$meta])*
        ///
        /// # Errors
        ///
        /// Propagates the sink's error. Infallible when writing into a `Vec<u8>`.
        pub fn $save<S: Sink>(
            value: &$ty<'_>,
            sink: &mut S,
            engine: Engine,
            opt: SaveOpt,
            header: &[u8],
        ) -> Result<(), S::Error> {
            let header = header_or(opt, header, $magic);
            wire::write_varint(sink, header.len() as u32)?;
            sink.write(header)?;
            value.write_body(sink, engine)?;
            if $zero {
                sink.write(&[0])?;
            }
            Ok(())
        }
    };
}

format_io! {
    /// The `LDB` database (`RPG_RT.ldb`).
    load_database, load_database_with, load_database_checked, read_database, save_database, Database, wire::LDB_HEADER, false
}

format_io! {
    /// An `LMU` map (`MapNNNN.lmu`).
    load_map, load_map_with, load_map_checked, read_map, save_map, Map, wire::LMU_HEADER, true
}

format_io! {
    /// An `LSD` save (`SaveNN.lsd`).
    load_save, load_save_with, load_save_checked, read_save, save_save, Save, wire::LSD_HEADER, false
}

/// Load the `LMT` map tree (`RPG_RT.lmt`).
///
/// Separate from the others because [`TreeMap`] is not a chunk stream: it is a bare sequence of
/// values read straight from the file.
///
/// # Errors
///
/// [`ReadError::UnexpectedEof`] if the buffer is too short to hold a header, or [`ReadError::Strict`] if the file
/// exhausts the load's memory budget.
pub fn load_tree_map(buf: &[u8]) -> Result<Loaded<'_, TreeMap<'_>>, ReadError> {
    read_tree_map(buf, &mut NullSink, true)
}

/// Load the `LMT` map tree, reporting recoverable problems to `diag`.
///
/// # Errors
///
/// [`ReadError::UnexpectedEof`] if the buffer is too short to hold a header, or
/// [`ReadError::Strict`] if `diag` latched a problem.
pub fn load_tree_map_with<'a>(buf: &'a [u8], diag: &mut dyn DiagSink) -> Result<Loaded<'a, TreeMap<'a>>, ReadError> {
    read_tree_map(buf, diag, false)
}

/// Like [`load_tree_map_with`], but fails with [`ReadError::Strict`] when a load budget dropped data.
///
/// # Errors
///
/// As [`load_tree_map`].
pub fn load_tree_map_checked<'a>(buf: &'a [u8], diag: &mut dyn DiagSink) -> Result<Loaded<'a, TreeMap<'a>>, ReadError> {
    read_tree_map(buf, diag, true)
}

fn read_tree_map<'a>(
    buf: &'a [u8],
    diag: &mut dyn DiagSink,
    complete: bool,
) -> Result<Loaded<'a, TreeMap<'a>>, ReadError> {
    let mut cur = Cursor::new(buf);
    let (header, mut ctx) = read_header(&mut cur, diag, "TreeMap", wire::LMT_HEADER)?;

    let value = TreeMap::read_inline(&mut cur, &mut ctx);
    check_consumed(&cur, &mut ctx, "TreeMap", 0);
    finish(&ctx, complete)?;
    Ok(Loaded { value, header })
}

/// Save the `LMT` map tree.
///
/// # Errors
///
/// Propagates the sink's error.
pub fn save_tree_map<S: Sink>(
    value: &TreeMap<'_>,
    sink: &mut S,
    engine: Engine,
    opt: SaveOpt,
    header: &[u8],
) -> Result<(), S::Error> {
    let header = header_or(opt, header, wire::LMT_HEADER);
    wire::write_varint(sink, header.len() as u32)?;
    sink.write(header)?;
    value.write_inline(sink, engine)
}

/// Serialize a value into a fresh `Vec`.
///
/// A convenience over the `save_*` functions for the common case; they take a
/// [`Sink`] so they also work against a fixed buffer with no allocator.
#[must_use]
pub fn to_vec<T, F>(save: F) -> Vec<u8>
where
    F: FnOnce(&mut Vec<u8>) -> Result<T, core::convert::Infallible>,
{
    let mut out = Vec::new();
    let _ = save(&mut out);
    out
}
