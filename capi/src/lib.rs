#![doc = include_str!("../README.md")]
#![cfg_attr(not(feature = "std"), no_std)]

extern crate alloc;
extern crate rm2k_core as rm2k;

use alloc::vec::Vec;
use core::{
    ffi::c_char,
    mem::{align_of, size_of},
    ptr,
};

mod runtime;
pub use runtime::*;

use core::ffi::c_void;
use rm2k::cursor::{ChunkIter, Ctx, ListWalker};
use rm2k::diag::{Diagnostic, NullSink};
use rm2k::event::{CommandLists, EventCommandIter};
use rm2k::owned::IntoOwned;
use rm2k::wire::{MAX_VARINT_LEN, decode_varint, encode_varint};
use rm2k::{DbStr, DiagKind, DiagSink, Engine, EventCommand, ReadError, SaveOpt, Setup, Sink, file};

/// What went wrong while loading, or `RM2K_ERROR_OK`.
#[repr(u8)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Rm2kError {
    Ok = 0,
    UnexpectedEof = 1,
    /// Reserved: the C API has no strict mode, so no function reports this.
    Strict = 5,
    NullArgument = 6,
}

impl From<ReadError> for Rm2kError {
    fn from(err: ReadError) -> Self {
        match err {
            ReadError::UnexpectedEof { .. } => Self::UnexpectedEof,
            ReadError::Strict(_) => Self::Strict,
        }
    }
}

/// The RPG Maker version a file belongs to.
#[repr(u8)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Rm2kEngine {
    /// RPG Maker 2000.
    R2K = 0,
    /// RPG Maker 2003.
    R2K3 = 1,
}

// C enums cross the boundary as `u8`: a Rust enum holding a value it does not name is undefined
// behaviour, and C can pass any value.
impl Rm2kEngine {
    const fn from_raw(raw: u8) -> Option<Self> {
        match raw {
            0 => Some(Self::R2K),
            1 => Some(Self::R2K3),
            _ => None,
        }
    }
}

impl From<Rm2kEngine> for Engine {
    fn from(engine: Rm2kEngine) -> Self {
        match engine {
            Rm2kEngine::R2K => Self::R2K,
            Rm2kEngine::R2K3 => Self::R2K3,
        }
    }
}

impl From<Engine> for Rm2kEngine {
    fn from(engine: Engine) -> Self {
        match engine {
            Engine::R2K => Self::R2K,
            Engine::R2K3 => Self::R2K3,
        }
    }
}

/// One of the database's named lists; see `rm2k_database_list_len`.
#[repr(u8)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Rm2kDbList {
    Actors = 0,
    Skills = 1,
    Items = 2,
    Enemies = 3,
    Troops = 4,
    States = 5,
    Classes = 6,
    Animations = 7,
    Chipsets = 8,
    Terrains = 9,
    Attributes = 10,
    CommonEvents = 11,
}

impl Rm2kDbList {
    fn from_raw(raw: u8) -> Option<Self> {
        [
            Self::Actors,
            Self::Skills,
            Self::Items,
            Self::Enemies,
            Self::Troops,
            Self::States,
            Self::Classes,
            Self::Animations,
            Self::Chipsets,
            Self::Terrains,
            Self::Attributes,
            Self::CommonEvents,
        ]
        .get(usize::from(raw))
        .copied()
    }
}

/// A borrowed run of bytes. `data` is `NULL` when `len` is `0`.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Rm2kBytes {
    pub data: *const u8,
    pub len: usize,
}

impl Rm2kBytes {
    const fn new(bytes: &[u8]) -> Self {
        Self {
            // An empty slice's pointer is dangling, not NULL; the contract is NULL for `len == 0`.
            data: if bytes.is_empty() { ptr::null() } else { bytes.as_ptr() },
            len: bytes.len(),
        }
    }

    const EMPTY: Self = Self {
        data: ptr::null(),
        len: 0,
    };
}

/// One chunk of a chunk stream.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Rm2kChunk {
    /// The chunk's field id.
    pub id: u32,
    /// File-absolute offset of the payload.
    pub offset: u32,
    pub data: Rm2kBytes,
}

/// One element of an indexed list.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Rm2kListItem {
    pub id: i32,
    pub offset: u32,
    /// The element's chunk stream.
    pub body: Rm2kBytes,
}

/// One event command list, found by `rm2k_command_lists_next`.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Rm2kCommandList {
    /// The owning event, common event or troop.
    pub owner_id: i32,
    /// The owning page, or `0` for a common event, which has none.
    pub page_id: i32,
    pub offset: u32,
    /// Feed to `rm2k_event_commands_init`.
    pub commands: Rm2kBytes,
}

/// One event command, found by `rm2k_event_commands_next`.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Rm2kEventCommand {
    pub code: i32,
    pub indent: i32,
    pub param_count: u32,
    /// The command's string, verbatim: strings are raw bytes in the game's code page.
    pub string: Rm2kBytes,
    /// Private; read the parameters via `rm2k_event_command_param`.
    pub raw_params: Rm2kBytes,
}

/// One recovered problem, found by `rm2k_diagnostics_get`.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Rm2kDiagnostic {
    pub offset: u32,
    pub chunk_id: u32,
    /// One of the `RM2K_DIAG_*` values.
    pub kind: u8,
    /// The struct the problem was found in. A static label, valid for the life of the process.
    pub struct_name: Rm2kBytes,
}

/// Diagnostic kind: a chunk whose id the schema does not know; kept and written back verbatim.
///
/// These mirror `rm2k::DiagKind`; `rm2k_diagnostic_kind_name` labels them.
pub const RM2K_DIAG_UNKNOWN_CHUNK: u8 = 0;
/// Diagnostic kind: a chunk too short for the field it belongs to.
pub const RM2K_DIAG_SHORT_CHUNK: u8 = 1;
/// Diagnostic kind: bytes left over at the end of a chunk after its field was read.
pub const RM2K_DIAG_TRAILING_BYTES: u8 = 2;
/// Diagnostic kind: a malformed compressed integer.
pub const RM2K_DIAG_BAD_VARINT: u8 = 3;
/// Diagnostic kind: a chunk whose length runs past the end of its parent.
pub const RM2K_DIAG_CHUNK_OVERRUN: u8 = 4;
/// Diagnostic kind: an unexpected file magic string.
pub const RM2K_DIAG_BAD_MAGIC: u8 = 5;
/// Diagnostic kind: an event command list that is not terminated.
pub const RM2K_DIAG_EVENT_LIST_CORRUPT: u8 = 6;
/// Diagnostic kind: an array payload whose length is not a multiple of its element size.
pub const RM2K_DIAG_RAGGED_ARRAY: u8 = 7;
/// Diagnostic kind: something ran past the load's budget, so the rest of it was dropped.
pub const RM2K_DIAG_ENTRY_BUDGET_EXHAUSTED: u8 = 8;
/// Diagnostic kind: a field's chunk appeared more than once; only the last is kept.
pub const RM2K_DIAG_DUPLICATE_CHUNK: u8 = 9;
/// Diagnostic kind: a value that saving does not write back as stored.
pub const RM2K_DIAG_LOSSY_VALUE: u8 = 10;

const fn diag_kind_index(kind: DiagKind) -> u8 {
    match kind {
        DiagKind::ShortChunk => RM2K_DIAG_SHORT_CHUNK,
        DiagKind::TrailingBytes => RM2K_DIAG_TRAILING_BYTES,
        DiagKind::BadVarint => RM2K_DIAG_BAD_VARINT,
        DiagKind::ChunkOverrun => RM2K_DIAG_CHUNK_OVERRUN,
        DiagKind::BadMagic => RM2K_DIAG_BAD_MAGIC,
        DiagKind::EventListCorrupt => RM2K_DIAG_EVENT_LIST_CORRUPT,
        DiagKind::RaggedArray => RM2K_DIAG_RAGGED_ARRAY,
        DiagKind::EntryBudgetExhausted => RM2K_DIAG_ENTRY_BUDGET_EXHAUSTED,
        DiagKind::DuplicateChunk => RM2K_DIAG_DUPLICATE_CHUNK,
        DiagKind::LossyValue => RM2K_DIAG_LOSSY_VALUE,
        // `DiagKind` is `#[non_exhaustive]`: unknown chunks and kinds added later both report as "unknown chunk",
        // never as another kind's label.
        _ => RM2K_DIAG_UNKNOWN_CHUNK,
    }
}

/// Opaque collector of recovered problems.
pub struct Rm2kDiagnostics(Vec<Diagnostic>);

/// Creates an empty collector.
///
/// Diagnostics are optional everywhere: pass `NULL` wherever an `Rm2kDiagnostics*` is taken to
/// discard them. That is also the only fully allocation-free option.
#[unsafe(no_mangle)]
pub extern "C" fn rm2k_diagnostics_new() -> *mut Rm2kDiagnostics {
    alloc::boxed::Box::into_raw(alloc::boxed::Box::new(Rm2kDiagnostics(Vec::new())))
}

/// Releases a collector. `NULL` is a no-op.
///
/// # Safety
///
/// `diagnostics` must have come from `rm2k_diagnostics_new` and not been freed already.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rm2k_diagnostics_free(diagnostics: *mut Rm2kDiagnostics) {
    if !diagnostics.is_null() {
        drop(unsafe { alloc::boxed::Box::from_raw(diagnostics) });
    }
}

/// The number of recorded diagnostics.
///
/// # Safety
///
/// `diagnostics` must be `NULL` or a live collector.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rm2k_diagnostics_count(diagnostics: *const Rm2kDiagnostics) -> usize {
    unsafe { diagnostics.as_ref() }.map_or(0, |d| d.0.len())
}

/// Writes diagnostic `index` to `out` and returns `true`, or returns `false` when `index` is out of
/// range.
///
/// # Safety
///
/// `diagnostics` must be `NULL` or a live collector; `out` must be writable or `NULL`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rm2k_diagnostics_get(
    diagnostics: *const Rm2kDiagnostics,
    index: usize,
    out: *mut Rm2kDiagnostic,
) -> bool {
    let Some(d) = (unsafe { diagnostics.as_ref() }) else {
        return false;
    };
    if out.is_null() {
        return false;
    }
    let Some(entry) = d.0.get(index) else { return false };
    // SAFETY: caller contract; `write` does not read uninitialised memory.
    unsafe {
        out.write(Rm2kDiagnostic {
            offset: entry.offset,
            chunk_id: entry.chunk_id,
            kind: diag_kind_index(entry.kind),
            struct_name: Rm2kBytes::new(entry.struct_name.as_bytes()),
        });
    }
    true
}

/// Discards every recorded diagnostic.
///
/// # Safety
///
/// `diagnostics` must be `NULL` or a live collector.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rm2k_diagnostics_clear(diagnostics: *mut Rm2kDiagnostics) {
    if let Some(d) = unsafe { diagnostics.as_mut() } {
        d.0.clear();
    }
}

/// Fixed English label for a diagnostic kind (one of the `RM2K_DIAG_*` values).
///
/// NUL-terminated, static, never freed. The only `char*` this API returns: the labels are this
/// crate's, not file data, so no allocation is needed.
#[unsafe(no_mangle)]
pub extern "C" fn rm2k_diagnostic_kind_name(kind: u8) -> *const c_char {
    const NAMES: [&str; 11] = [
        "unknown chunk\0",
        "chunk too short for field\0",
        "trailing bytes in chunk\0",
        "malformed compressed integer\0",
        "chunk length past end of parent\0",
        "unexpected file magic\0",
        "event command list not terminated\0",
        "array payload not a multiple of element size\0",
        "over a load budget; the rest was dropped\0",
        "chunk repeated; only the last is kept\0",
        "value is not written back as stored\0",
    ];
    // An unknown code gets the same label as an unknown kind: "unknown chunk", matching `diag_kind_index`.
    NAMES.get(usize::from(kind)).unwrap_or(&NAMES[0]).as_ptr().cast()
}

// SAFETY: the caller contract on every entry point is that `diagnostics` is NULL or live.
fn with_sink<R>(diagnostics: *mut Rm2kDiagnostics, body: impl FnOnce(&mut dyn DiagSink) -> R) -> R {
    match unsafe { diagnostics.as_mut() } {
        Some(collector) => body(&mut collector.0),
        None => body(&mut NullSink),
    }
}

// Always 2000: no field's default depends on the engine, so reading never consults it. See `rm2k::file`.
fn with_ctx<R>(diagnostics: *mut Rm2kDiagnostics, body: impl FnOnce(&mut Ctx<'_>) -> R) -> R {
    with_sink(diagnostics, |sink| {
        let mut ctx = Ctx::new(Engine::R2K, sink);
        body(&mut ctx)
    })
}

/// Releases a buffer from `rm2k_*_save`. The length must be the one that call reported.
///
/// # Safety
///
/// `ptr`/`len` must be exactly what a `rm2k_*_save` call returned, freed once. The length
/// is required because the allocation is reconstituted as a boxed slice to release it.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rm2k_buffer_free(ptr: *mut u8, len: usize) {
    if !ptr.is_null() {
        drop(unsafe { alloc::boxed::Box::from_raw(core::ptr::slice_from_raw_parts_mut(ptr, len)) });
    }
}

unsafe fn leak_vec(bytes: Vec<u8>, out_len: *mut usize) -> *mut u8 {
    // `into_boxed_slice` shrinks the allocation to exactly its length, which is what `rm2k_buffer_free` frees.
    let boxed = bytes.into_boxed_slice();
    // SAFETY: caller verified `out_len` is non-null and writable; `write` avoids reading uninit memory.
    unsafe { out_len.write(boxed.len()) };
    alloc::boxed::Box::into_raw(boxed).cast::<u8>()
}

macro_rules! loader {
    ($name:ident, $fn:path, $ty:ty) => {
        fn $name(bytes: &[u8], diag: &mut dyn rm2k::DiagSink) -> Result<($ty, Vec<u8>), ReadError> {
            let loaded = $fn(bytes, diag)?;
            let header = loaded.header.to_vec();
            Ok((loaded.value.into_owned(), header))
        }
    };
}

loader!(load_database, file::load_database_with, rm2k::rpg::Database<'static>);
loader!(load_map, file::load_map_with, rm2k::rpg::Map<'static>);
loader!(load_tree_map, file::load_tree_map_with, rm2k::rpg::TreeMap<'static>);
loader!(load_save, file::load_save_with, rm2k::rpg::Save<'static>);

/// A loaded file together with the magic string it was read with.
///
/// Implemented by the four handle types below so the load/save/free/header quartet is written once.
trait Handle: Sized {
    type Value;

    fn new(value: Self::Value, header: Vec<u8>) -> Self;
    fn value(&self) -> &Self::Value;
    fn header(&self) -> &[u8];
}

macro_rules! handle {
    ($handle:ident, $value:ty) => {
        impl Handle for $handle {
            type Value = $value;

            fn new(value: $value, header: Vec<u8>) -> Self {
                Self { value, header }
            }

            fn value(&self) -> &$value {
                &self.value
            }

            fn header(&self) -> &[u8] {
                &self.header
            }
        }
    };
}

/// Opaque handle to a loaded `RPG_RT.ldb` database.
pub struct Rm2kDatabase {
    value: rm2k::rpg::Database<'static>,
    header: Vec<u8>,
}

handle!(Rm2kDatabase, rm2k::rpg::Database<'static>);

/// Opaque handle to a loaded `MapNNNN.lmu` map.
pub struct Rm2kMap {
    value: rm2k::rpg::Map<'static>,
    header: Vec<u8>,
}

handle!(Rm2kMap, rm2k::rpg::Map<'static>);

/// Opaque handle to a loaded `RPG_RT.lmt` map tree.
pub struct Rm2kTreeMap {
    value: rm2k::rpg::TreeMap<'static>,
    header: Vec<u8>,
}

handle!(Rm2kTreeMap, rm2k::rpg::TreeMap<'static>);

/// Opaque handle to a loaded `.lsd` save file.
pub struct Rm2kSave {
    value: rm2k::rpg::Save<'static>,
    header: Vec<u8>,
}

handle!(Rm2kSave, rm2k::rpg::Save<'static>);

// SAFETY (the four helpers below): the caller contracts documented on the exported wrappers.

unsafe fn load_handle<H: Handle>(
    data: *const u8,
    len: usize,
    diagnostics: *mut Rm2kDiagnostics,
    out_error: *mut Rm2kError,
    load: impl FnOnce(&[u8], &mut dyn DiagSink) -> Result<(H::Value, Vec<u8>), ReadError>,
) -> *mut H {
    let write_error = |error: Rm2kError| {
        if !out_error.is_null() {
            // SAFETY: caller contract; `write` avoids creating `&mut Rm2kError` over uninit bytes.
            unsafe { out_error.write(error) };
        }
    };

    if data.is_null() {
        write_error(Rm2kError::NullArgument);
        return ptr::null_mut();
    }
    // SAFETY: caller contract.
    let bytes = unsafe { core::slice::from_raw_parts(data, len) };

    match with_sink(diagnostics, |sink| load(bytes, sink)) {
        Ok((value, header)) => {
            write_error(Rm2kError::Ok);
            alloc::boxed::Box::into_raw(alloc::boxed::Box::new(H::new(value, header)))
        }
        Err(error) => {
            write_error(error.into());
            ptr::null_mut()
        }
    }
}

unsafe fn save_handle<H: Handle, E>(
    handle: *const H,
    engine: u8,
    preserve_header: bool,
    out_len: *mut usize,
    save: impl FnOnce(&H::Value, &mut Vec<u8>, Engine, SaveOpt, &[u8]) -> Result<(), E>,
) -> *mut u8 {
    // SAFETY: caller contract.
    let Some(handle) = (unsafe { handle.as_ref() }) else {
        return ptr::null_mut();
    };
    // Without a length the buffer could never be freed, so none is made.
    let Some(engine) = Rm2kEngine::from_raw(engine) else {
        return ptr::null_mut();
    };
    if out_len.is_null() {
        return ptr::null_mut();
    }
    let mut out = Vec::new();
    let opt = SaveOpt { preserve_header };
    if save(handle.value(), &mut out, engine.into(), opt, handle.header()).is_err() {
        return ptr::null_mut();
    }
    // SAFETY: caller contract: `out_len` is non-null and writable.
    unsafe { leak_vec(out, out_len) }
}

unsafe fn free_handle<H>(handle: *mut H) {
    if !handle.is_null() {
        // SAFETY: caller contract.
        drop(unsafe { alloc::boxed::Box::from_raw(handle) });
    }
}

unsafe fn handle_header<H: Handle>(handle: *const H) -> Rm2kBytes {
    // SAFETY: caller contract.
    unsafe { handle.as_ref() }.map_or(Rm2kBytes::EMPTY, |handle| Rm2kBytes::new(handle.header()))
}

/// Loads a `RPG_RT.ldb` database. Returns `NULL` on failure, with the reason in `out_error` if
/// non-`NULL`.
///
/// `diagnostics` may be `NULL` to discard recovered problems.
///
/// # Safety
///
/// `data` must be `NULL` or point to at least `len` readable bytes. `diagnostics` must be `NULL` or
/// a live collector from `rm2k_diagnostics_new`. `out_error`, if non-null, must be writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rm2k_database_load(
    data: *const u8,
    len: usize,
    diagnostics: *mut Rm2kDiagnostics,
    out_error: *mut Rm2kError,
) -> *mut Rm2kDatabase {
    unsafe { load_handle(data, len, diagnostics, out_error, load_database) }
}

/// Writes the loaded `RPG_RT.ldb` database back for `engine`. Returns an owned buffer, or `NULL`.
///
/// `engine` is an `Rm2kEngine` value; any other returns `NULL`. Free with `rm2k_buffer_free`, passing
/// the length written to `out_len`. `preserve_header` writes the magic string back as it was read.
///
/// # Safety
///
/// `handle` must be live. `out_len` must be writable or `NULL`; with `NULL` nothing is saved and the
/// result is `NULL`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rm2k_database_save(
    handle: *const Rm2kDatabase,
    engine: u8,
    preserve_header: bool,
    out_len: *mut usize,
) -> *mut u8 {
    unsafe { save_handle(handle, engine, preserve_header, out_len, file::save_database) }
}

/// Releases a `Rm2kDatabase` handle. `NULL` is a no-op.
///
/// # Safety
///
/// `handle` must have come from `rm2k_database_load` and not been freed already.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rm2k_database_free(handle: *mut Rm2kDatabase) {
    unsafe { free_handle(handle) }
}

/// The file's magic string as it was read; borrows from the handle.
///
/// # Safety
///
/// `handle` must be live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rm2k_database_header(handle: *const Rm2kDatabase) -> Rm2kBytes {
    unsafe { handle_header(handle) }
}

/// Loads a `MapNNNN.lmu` map. Returns `NULL` on failure, with the reason in `out_error` if
/// non-`NULL`.
///
/// `diagnostics` may be `NULL` to discard recovered problems.
///
/// # Safety
///
/// `data` must be `NULL` or point to at least `len` readable bytes. `diagnostics` must be `NULL` or
/// a live collector from `rm2k_diagnostics_new`. `out_error`, if non-null, must be writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rm2k_map_load(
    data: *const u8,
    len: usize,
    diagnostics: *mut Rm2kDiagnostics,
    out_error: *mut Rm2kError,
) -> *mut Rm2kMap {
    unsafe { load_handle(data, len, diagnostics, out_error, load_map) }
}

/// Writes the loaded `MapNNNN.lmu` map back for `engine`. Returns an owned buffer, or `NULL`.
///
/// `engine` is an `Rm2kEngine` value; any other returns `NULL`. Free with `rm2k_buffer_free`, passing
/// the length written to `out_len`. `preserve_header` writes the magic string back as it was read.
///
/// # Safety
///
/// `handle` must be live. `out_len` must be writable or `NULL`; with `NULL` nothing is saved and the
/// result is `NULL`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rm2k_map_save(
    handle: *const Rm2kMap,
    engine: u8,
    preserve_header: bool,
    out_len: *mut usize,
) -> *mut u8 {
    unsafe { save_handle(handle, engine, preserve_header, out_len, file::save_map) }
}

/// Releases a `Rm2kMap` handle. `NULL` is a no-op.
///
/// # Safety
///
/// `handle` must have come from `rm2k_map_load` and not been freed already.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rm2k_map_free(handle: *mut Rm2kMap) {
    unsafe { free_handle(handle) }
}

/// The file's magic string as it was read; borrows from the handle.
///
/// # Safety
///
/// `handle` must be live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rm2k_map_header(handle: *const Rm2kMap) -> Rm2kBytes {
    unsafe { handle_header(handle) }
}

/// Loads a `RPG_RT.lmt` map tree. Returns `NULL` on failure, with the reason in `out_error` if
/// non-`NULL`.
///
/// `diagnostics` may be `NULL` to discard recovered problems.
///
/// # Safety
///
/// `data` must be `NULL` or point to at least `len` readable bytes. `diagnostics` must be `NULL` or
/// a live collector from `rm2k_diagnostics_new`. `out_error`, if non-null, must be writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rm2k_tree_map_load(
    data: *const u8,
    len: usize,
    diagnostics: *mut Rm2kDiagnostics,
    out_error: *mut Rm2kError,
) -> *mut Rm2kTreeMap {
    unsafe { load_handle(data, len, diagnostics, out_error, load_tree_map) }
}

/// Writes the loaded `RPG_RT.lmt` map tree back for `engine`. Returns an owned buffer, or `NULL`.
///
/// `engine` is an `Rm2kEngine` value; any other returns `NULL`. Free with `rm2k_buffer_free`, passing
/// the length written to `out_len`. `preserve_header` writes the magic string back as it was read.
///
/// # Safety
///
/// `handle` must be live. `out_len` must be writable or `NULL`; with `NULL` nothing is saved and the
/// result is `NULL`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rm2k_tree_map_save(
    handle: *const Rm2kTreeMap,
    engine: u8,
    preserve_header: bool,
    out_len: *mut usize,
) -> *mut u8 {
    unsafe { save_handle(handle, engine, preserve_header, out_len, file::save_tree_map) }
}

/// Releases a `Rm2kTreeMap` handle. `NULL` is a no-op.
///
/// # Safety
///
/// `handle` must have come from `rm2k_tree_map_load` and not been freed already.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rm2k_tree_map_free(handle: *mut Rm2kTreeMap) {
    unsafe { free_handle(handle) }
}

/// The file's magic string as it was read; borrows from the handle.
///
/// # Safety
///
/// `handle` must be live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rm2k_tree_map_header(handle: *const Rm2kTreeMap) -> Rm2kBytes {
    unsafe { handle_header(handle) }
}

/// Loads a `.lsd` save file. Returns `NULL` on failure, with the reason in `out_error` if
/// non-`NULL`.
///
/// `diagnostics` may be `NULL` to discard recovered problems.
///
/// # Safety
///
/// `data` must be `NULL` or point to at least `len` readable bytes. `diagnostics` must be `NULL` or
/// a live collector from `rm2k_diagnostics_new`. `out_error`, if non-null, must be writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rm2k_save_load(
    data: *const u8,
    len: usize,
    diagnostics: *mut Rm2kDiagnostics,
    out_error: *mut Rm2kError,
) -> *mut Rm2kSave {
    unsafe { load_handle(data, len, diagnostics, out_error, load_save) }
}

/// Writes the loaded `.lsd` save file back for `engine`. Returns an owned buffer, or `NULL`.
///
/// `engine` is an `Rm2kEngine` value; any other returns `NULL`. Free with `rm2k_buffer_free`, passing
/// the length written to `out_len`. `preserve_header` writes the magic string back as it was read.
///
/// # Safety
///
/// `handle` must be live. `out_len` must be writable or `NULL`; with `NULL` nothing is saved and the
/// result is `NULL`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rm2k_save_save(
    handle: *const Rm2kSave,
    engine: u8,
    preserve_header: bool,
    out_len: *mut usize,
) -> *mut u8 {
    unsafe { save_handle(handle, engine, preserve_header, out_len, file::save_save) }
}

/// Releases a `Rm2kSave` handle. `NULL` is a no-op.
///
/// # Safety
///
/// `handle` must have come from `rm2k_save_load` and not been freed already.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rm2k_save_free(handle: *mut Rm2kSave) {
    unsafe { free_handle(handle) }
}

/// The file's magic string as it was read; borrows from the handle.
///
/// # Safety
///
/// `handle` must be live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rm2k_save_header(handle: *const Rm2kSave) -> Rm2kBytes {
    unsafe { handle_header(handle) }
}

/// Which engine the database says it targets (`system.ldb_id`).
///
/// # Safety
///
/// `handle` must be live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rm2k_database_engine(handle: *const Rm2kDatabase) -> Rm2kEngine {
    unsafe { handle.as_ref() }.map_or(Rm2kEngine::R2K, |handle| {
        Engine::from_ldb_id(handle.value.system.ldb_id).into()
    })
}

/// Classifies a raw `system.ldb_id` value: `2003` is 2003, anything else is 2000.
#[unsafe(no_mangle)]
pub extern "C" fn rm2k_engine_from_ldb_id(ldb_id: i32) -> Rm2kEngine {
    Engine::from_ldb_id(ldb_id).into()
}

/// A database entry's id and name; the name borrows from the handle.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Rm2kNamed {
    pub id: i32,
    pub name: Rm2kBytes,
}

/// The length of `list` and, when `index` is in range, that entry's id and name.
fn list_at<'a>(
    db: &'a rm2k::rpg::Database<'static>,
    list: Rm2kDbList,
    index: usize,
) -> (usize, Option<(i32, &'a [u8])>) {
    macro_rules! at {
        ($field:ident) => {
            (
                db.$field.len(),
                db.$field.get(index).map(|e| (e.id, e.name.as_bytes())),
            )
        };
    }
    match list {
        Rm2kDbList::Actors => at!(actors),
        Rm2kDbList::Skills => at!(skills),
        Rm2kDbList::Items => at!(items),
        Rm2kDbList::Enemies => at!(enemies),
        Rm2kDbList::Troops => at!(troops),
        Rm2kDbList::States => at!(states),
        Rm2kDbList::Classes => at!(classes),
        Rm2kDbList::Animations => at!(animations),
        Rm2kDbList::Chipsets => at!(chipsets),
        Rm2kDbList::Terrains => at!(terrains),
        Rm2kDbList::Attributes => at!(attributes),
        Rm2kDbList::CommonEvents => at!(commonevents),
    }
}

/// The number of entries of one of the database's named lists. `list` is an `Rm2kDbList` value; any
/// other has no entries.
///
/// A typed accessor per field would be ~1200 functions; two per list (`rm2k_database_list_len` and
/// `rm2k_database_list_get`) cover what tools ask for. The zero-copy walkers reach the rest.
///
/// # Safety
///
/// `handle` must be live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rm2k_database_list_len(handle: *const Rm2kDatabase, list: u8) -> usize {
    let Some(list) = Rm2kDbList::from_raw(list) else {
        return 0;
    };
    unsafe { handle.as_ref() }.map_or(0, |handle| list_at(&handle.value, list, 0).0)
}

/// Writes the entry at `index` of `list` to `out` and returns `true`, or returns `false` when
/// `index` is out of range.
///
/// The returned name borrows from the handle and is valid until it is freed.
///
/// # Safety
///
/// `handle` must be live; `out` must be writable or `NULL`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rm2k_database_list_get(
    handle: *const Rm2kDatabase,
    list: u8,
    index: usize,
    out: *mut Rm2kNamed,
) -> bool {
    let Some(list) = Rm2kDbList::from_raw(list) else {
        return false;
    };
    let Some(handle) = (unsafe { handle.as_ref() }) else {
        return false;
    };
    if out.is_null() {
        return false;
    }
    let Some((id, name)) = list_at(&handle.value, list, index).1 else {
        return false;
    };
    // SAFETY: caller contract; `write` does not read uninitialised memory.
    unsafe {
        out.write(Rm2kNamed {
            id,
            name: Rm2kBytes::new(name),
        });
    }
    true
}

/// Fills in the defaults `RPG_RT` applies after loading a database.
///
/// Those are missing level caps and experience settings, and short stat curves. It changes what
/// saving writes, so skip it for a byte-exact edit. Returns `false` for a `NULL` handle or an unknown `engine`.
///
/// # Safety
///
/// `handle` must be `NULL` or live, and not borrowed from elsewhere during the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rm2k_database_setup(handle: *mut Rm2kDatabase, engine: u8) -> bool {
    // SAFETY: caller contract.
    let (Some(handle), Some(engine)) = (unsafe { handle.as_mut() }, Rm2kEngine::from_raw(engine)) else {
        return false;
    };
    handle.value.setup(engine.into());
    true
}

/// Writes the level cap of the actor at `index` to `out`. It is `-1` until `rm2k_database_setup`
/// for an actor with no explicit cap. Returns `false` when `index` is out of range.
///
/// # Safety
///
/// `handle` must be `NULL` or live; `out` must be writable or `NULL`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rm2k_database_actor_final_level(
    handle: *const Rm2kDatabase,
    index: usize,
    out: *mut i32,
) -> bool {
    // SAFETY: caller contract.
    let Some(handle) = (unsafe { handle.as_ref() }) else {
        return false;
    };
    if out.is_null() {
        return false;
    }
    let Some(actor) = handle.value.actors.get(index) else {
        return false;
    };
    // SAFETY: caller contract; `write` does not read uninitialised memory.
    unsafe { out.write(actor.final_level) };
    true
}

type WriteFn = unsafe extern "C" fn(ctx: *mut c_void, data: *const u8, len: usize) -> bool;

struct CallbackSink {
    write: WriteFn,
    ctx: *mut c_void,
}

impl Sink for CallbackSink {
    type Error = ();

    fn write(&mut self, bytes: &[u8]) -> Result<(), ()> {
        if bytes.is_empty() {
            return Ok(());
        }
        // SAFETY: the caller of `rm2k_database_write` promises the callback accepts its `ctx`;
        // `bytes` is non-empty and outlives the call.
        unsafe { (self.write)(self.ctx, bytes.as_ptr(), bytes.len()) }
            .then_some(())
            .ok_or(())
    }
}

/// Writes the database like `rm2k_database_save`, but hands the bytes to `write` piece by piece
/// instead of building the file in memory. Pieces are small, so buffer them if a write is costly.
///
/// `write` receives `len` bytes at `data`, valid only during the call, and returns `false` to stop.
///
/// Returns `false` for a `NULL` argument, an unknown `engine`, or when `write` returned `false`.
///
/// # Safety
///
/// `handle` must be `NULL` or live. `write` must be safe to call with `ctx`, must not unwind, and
/// must not mutate or free `handle` (no re-entrant modification or destruction during the write).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rm2k_database_write(
    handle: *const Rm2kDatabase,
    engine: u8,
    preserve_header: bool,
    write: Option<unsafe extern "C" fn(ctx: *mut c_void, data: *const u8, len: usize) -> bool>,
    ctx: *mut c_void,
) -> bool {
    // SAFETY: caller contract.
    let (Some(handle), Some(engine), Some(write)) = (unsafe { handle.as_ref() }, Rm2kEngine::from_raw(engine), write)
    else {
        return false;
    };
    let mut out = CallbackSink { write, ctx };
    let opt = SaveOpt { preserve_header };
    file::save_database(&handle.value, &mut out, engine.into(), opt, &handle.header).is_ok()
}

/// Sets the trigger and first switch condition on a map page.
///
/// Event and page indices start at zero. Triggers are action (0), touch (1), collision (2), automatic (3) or parallel (4).
/// A zero switch ID disables the condition. Returns false for invalid arguments.
///
/// # Safety
///
/// `handle` must be null or a live, exclusively borrowed map.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rm2k_map_set_page_trigger(
    handle: *mut Rm2kMap,
    event: usize,
    page: usize,
    trigger: i32,
    switch_id: i32,
) -> bool {
    let trigger = rm2k::rpg::enums::EventPageTrigger(trigger);
    if trigger.name().is_none() || switch_id < 0 {
        return false;
    }
    // SAFETY: the caller guarantees exclusive access to a live map for non-null handles.
    let Some(page) = (unsafe { handle.as_mut() })
        .and_then(|map| map.value.events.get_mut(event))
        .and_then(|event| event.pages.get_mut(page))
    else {
        return false;
    };
    page.trigger = trigger;
    page.condition.flags.switch_a = switch_id != 0;
    if switch_id != 0 {
        page.condition.switch_a_id = switch_id;
    }
    true
}

/// Inserts an event command into an event page of a map.
///
/// The command goes before the one at `at` on page `page` of event `event`, both indices into the
/// loaded map. `string` is raw bytes in the game's code page; `string` and `parameters` may be
/// `NULL` when their length is `0`.
///
/// Returns `false` for an index out of range or a `NULL` pointer with a non-zero length, and for
/// `code` `0`, which ends a command list.
///
/// # Safety
///
/// `handle` must be `NULL` or live, and not borrowed from elsewhere during the call. `string` must
/// point to `string_len` readable bytes and `parameters` to `parameter_count` readable integers.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rm2k_map_insert_command(
    handle: *mut Rm2kMap,
    event: usize,
    page: usize,
    at: usize,
    code: i32,
    indent: i32,
    string: *const u8,
    string_len: usize,
    parameters: *const i32,
    parameter_count: usize,
) -> bool {
    if code == 0 || (parameter_count != 0 && parameters.is_null()) {
        return false;
    }
    // SAFETY: caller contract.
    let (Some(handle), Some(string)) = (unsafe { handle.as_mut() }, unsafe { slice(string, string_len) }) else {
        return false;
    };
    let Some(page) = handle
        .value
        .events
        .get_mut(event)
        .and_then(|event| event.pages.get_mut(page))
    else {
        return false;
    };
    let commands = &mut page.event_commands.0;
    if at > commands.len() {
        return false;
    }
    let parameters = if parameter_count == 0 {
        Vec::new()
    } else {
        // SAFETY: caller contract; `parameters` is non-null above.
        unsafe { core::slice::from_raw_parts(parameters, parameter_count) }.to_vec()
    };
    commands.insert(
        at,
        EventCommand {
            code,
            indent,
            string: DbStr::from_vec(string.to_vec()),
            parameters,
        },
    );
    true
}

/// The party's gold, or `0` for a `NULL` handle.
///
/// # Safety
///
/// `handle` must be `NULL` or live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rm2k_save_gold(handle: *const Rm2kSave) -> i32 {
    // SAFETY: caller contract.
    unsafe { handle.as_ref() }.map_or(0, |handle| handle.value.inventory.gold)
}

/// Sets the party's gold. Returns `false` for a `NULL` handle.
///
/// # Safety
///
/// `handle` must be `NULL` or live, and not borrowed from elsewhere during the call.
#[unsafe(no_mangle)]
pub const unsafe extern "C" fn rm2k_save_set_gold(handle: *mut Rm2kSave, gold: i32) -> bool {
    // SAFETY: caller contract.
    let Some(handle) = (unsafe { handle.as_mut() }) else {
        return false;
    };
    handle.value.inventory.gold = gold;
    true
}

/// Writes `value` as the compressed integer LCF stores every chunk id and length as, and returns
/// its length, at most `RM2K_MAX_VARINT_LEN`. Returns `0` for a `NULL` `out`.
///
/// # Safety
///
/// `out` must be `NULL` or point to `RM2K_MAX_VARINT_LEN` writable bytes.
#[unsafe(no_mangle)]
pub const unsafe extern "C" fn rm2k_encode_varint(value: u32, out: *mut u8) -> usize {
    if out.is_null() {
        return 0;
    }
    let mut buf = [0u8; MAX_VARINT_LEN];
    let len = encode_varint(value, &mut buf);
    // SAFETY: caller contract: `out` has room for `MAX_VARINT_LEN` writable bytes; `buf` is local.
    unsafe { ptr::copy_nonoverlapping(buf.as_ptr(), out, len) };
    len
}

/// Reads the compressed integer at the start of `data` into `value` and returns the bytes it took,
/// or `0` when `data` ends inside it or an argument is `NULL`. A value too large for 32 bits reads
/// as `0`.
///
/// # Safety
///
/// `data` must be `NULL` or point to `len` readable bytes; `value` must be writable or `NULL`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rm2k_decode_varint(data: *const u8, len: usize, value: *mut u32) -> usize {
    if value.is_null() {
        return 0;
    }
    // SAFETY: caller contract.
    let Some(bytes) = (unsafe { slice(data, len) }) else {
        return 0;
    };
    decode_varint(bytes).map_or(0, |read| {
        // SAFETY: caller contract; `write` does not read uninitialised memory.
        unsafe { value.write(read.value) };
        read.consumed
    })
}

/// The longest compressed 32-bit integer.
pub const RM2K_MAX_VARINT_LEN: usize = 5;
const _: () = assert!(RM2K_MAX_VARINT_LEN == MAX_VARINT_LEN);

// The zero-copy walkers are C-visible inline structs holding a Rust walker in caller memory:
// initialize one with its `_init` function and pass it by pointer. It borrows the buffer it was
// initialised from, which must outlive it.
//
// Boxing each walker would put an allocation on the one path meant to have none. The storage is
// `u64` words, not bytes, so it is 8-aligned without `repr(align)` (which cbindgen turns into an
// opaque type). The size is asserted at compile time: growing the Rust type is a build error, not
// memory corruption at the call site.

/// Iterator over the chunks of a chunk stream; see `rm2k_chunk_iter_init`.
///
/// Opaque: initialize with `rm2k_chunk_iter_init` and pass by pointer. Borrows the buffer it was
/// initialised from. Trailing bytes in `_opaque` are left uninitialized, so this struct must not be
/// copied by value or passed to `MaybeUninit::assume_init`.
#[repr(C)]
pub struct Rm2kChunkIter {
    _opaque: [u64; 8],
}

/// Walker over the elements of an indexed list; see `rm2k_list_walker_init`.
///
/// Opaque: initialize with `rm2k_list_walker_init` and pass by pointer. Borrows the buffer it was
/// initialised from. Trailing bytes in `_opaque` are left uninitialized, so this struct must not be
/// copied by value or passed to `MaybeUninit::assume_init`.
#[repr(C)]
pub struct Rm2kListWalker {
    _opaque: [u64; 12],
}

/// Walker over the event command lists of a file; see `rm2k_command_lists_init`.
///
/// Opaque: initialize with `rm2k_command_lists_init` and pass by pointer. Borrows the buffer it was
/// initialised from. Trailing bytes in `_opaque` are left uninitialized, so this struct must not be
/// copied by value or passed to `MaybeUninit::assume_init`.
#[repr(C)]
pub struct Rm2kCommandLists {
    _opaque: [u64; 32],
}

/// Iterator over the commands of an event command list; see `rm2k_event_commands_init`.
///
/// Opaque: initialize with `rm2k_event_commands_init` and pass by pointer. Borrows the buffer it
/// was initialised from. Trailing bytes in `_opaque` are left uninitialized, so this struct must not
/// be copied by value or passed to `MaybeUninit::assume_init`.
#[repr(C)]
pub struct Rm2kEventCommands {
    _opaque: [u64; 8],
}

macro_rules! opaque_inline {
    ($name:ident, $inner:ty) => {
        const _: () = {
            assert!(
                size_of::<$inner>() <= size_of::<$name>(),
                "opaque buffer too small; raise it"
            );
            assert!(align_of::<$inner>() <= align_of::<$name>());
        };

        impl $name {
            // SAFETY: must have been initialised by the matching `_init`, and the buffer it was
            // initialised from must still be alive.
            const unsafe fn get<'a>(this: *mut Self) -> Option<&'a mut $inner> {
                unsafe { this.cast::<$inner>().as_mut() }
            }

            const unsafe fn put(this: *mut Self, value: $inner) {
                unsafe { this.cast::<$inner>().write(value) };
            }
        }
    };
}

opaque_inline!(Rm2kChunkIter, ChunkIter<'static>);
opaque_inline!(Rm2kListWalker, ListWalker<'static>);
opaque_inline!(Rm2kCommandLists, CommandLists<'static>);
opaque_inline!(Rm2kEventCommands, EventCommandIter<'static>);

// SAFETY: `data` must point to `len` readable bytes that outlive every walker built from them.
// The one contract the zero-copy API cannot check; stated on every entry point. `data` may be
// `NULL` only when `len` is `0`, which is how `Rm2kBytes` spells an empty run.
const unsafe fn slice<'a>(data: *const u8, len: usize) -> Option<&'a [u8]> {
    if len == 0 {
        return Some(&[]);
    }
    if data.is_null() {
        return None;
    }
    Some(unsafe { core::slice::from_raw_parts(data, len) })
}

/// The zero-copy walkers take a *body*, not a whole file, so this is normally the first call.
///
/// # Safety
///
/// `data` must point to `len` readable bytes; `out_body` and `out_header` must be writable
/// or `NULL`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rm2k_split_header(
    data: *const u8,
    len: usize,
    out_header: *mut Rm2kBytes,
    out_body: *mut Rm2kBytes,
) -> bool {
    let Some(bytes) = (unsafe { slice(data, len) }) else {
        return false;
    };
    let mut cursor = rm2k::Cursor::new(bytes);
    let Ok(header) = file::read_magic(&mut cursor) else {
        return false;
    };

    if !out_header.is_null() {
        // SAFETY: caller contract; `write` does not read uninitialised memory.
        unsafe { out_header.write(Rm2kBytes::new(header)) };
    }
    if !out_body.is_null() {
        // SAFETY: caller contract; `write` does not read uninitialised memory.
        unsafe { out_body.write(Rm2kBytes::new(cursor.remaining())) };
    }
    true
}

/// Initializes `iter` over the chunk stream `data`. `base` is the file-absolute offset of
/// `data[0]`, reported in every chunk's `offset`.
///
/// # Safety
///
/// `iter` must be writable; `data` must point to `len` readable bytes that outlive `iter`.
#[unsafe(no_mangle)]
pub const unsafe extern "C" fn rm2k_chunk_iter_init(
    iter: *mut Rm2kChunkIter,
    data: *const u8,
    len: usize,
    base: u32,
) -> bool {
    let (false, Some(bytes)) = (iter.is_null(), unsafe { slice(data, len) }) else {
        return false;
    };
    unsafe { Rm2kChunkIter::put(iter, ChunkIter::new(bytes, base)) };
    true
}

/// Writes the next chunk to `out` and returns `true`, or returns `false` once the stream is
/// exhausted.
///
/// # Safety
///
/// `iter` must have been initialised and its buffer still alive; `out` must be writable or
/// `NULL`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rm2k_chunk_iter_next(
    iter: *mut Rm2kChunkIter,
    diagnostics: *mut Rm2kDiagnostics,
    out: *mut Rm2kChunk,
) -> bool {
    let Some(iter) = (unsafe { Rm2kChunkIter::get(iter) }) else {
        return false;
    };
    let found = with_ctx(diagnostics, |ctx| iter.next(ctx, "C"));
    let Some(chunk) = found else { return false };
    if !out.is_null() {
        // SAFETY: caller contract; `write` does not read uninitialised memory.
        unsafe {
            out.write(Rm2kChunk {
                id: chunk.id,
                offset: chunk.offset,
                data: Rm2kBytes::new(chunk.data),
            });
        }
    }
    true
}

/// Finds one chunk by id. O(chunks): a chunk stream has no index.
///
/// # Safety
///
/// `data` must point to `len` readable bytes; `out` must be writable or `NULL`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rm2k_chunk_find(
    data: *const u8,
    len: usize,
    base: u32,
    id: u32,
    diagnostics: *mut Rm2kDiagnostics,
    out: *mut Rm2kChunk,
) -> bool {
    let Some(bytes) = (unsafe { slice(data, len) }) else {
        return false;
    };
    let found = with_ctx(diagnostics, |ctx| ChunkIter::find(bytes, base, id, ctx, "C"));
    let Some(chunk) = found else { return false };
    if !out.is_null() {
        // SAFETY: caller contract; `write` does not read uninitialised memory.
        unsafe {
            out.write(Rm2kChunk {
                id: chunk.id,
                offset: chunk.offset,
                data: Rm2kBytes::new(chunk.data),
            });
        }
    }
    true
}

/// Initializes `walker` over a list of indexed elements in the chunk stream `data`. `base` is the
/// file-absolute offset of `data[0]`.
///
/// # Safety
///
/// `walker` must be writable; `data` must point to `len` readable bytes that outlive
/// `walker`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rm2k_list_walker_init(
    walker: *mut Rm2kListWalker,
    data: *const u8,
    len: usize,
    base: u32,
    diagnostics: *mut Rm2kDiagnostics,
) -> bool {
    let (false, Some(bytes)) = (walker.is_null(), unsafe { slice(data, len) }) else {
        return false;
    };
    let inner = with_ctx(diagnostics, |ctx| ListWalker::new(bytes, base, ctx, "C"));
    unsafe { Rm2kListWalker::put(walker, inner) };
    true
}

/// Writes the next element to `out` and returns `true`, or returns `false` once the list is
/// exhausted.
///
/// # Safety
///
/// `walker` must have been initialised and its buffer still alive; `out` must be writable
/// or `NULL`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rm2k_list_walker_next(
    walker: *mut Rm2kListWalker,
    diagnostics: *mut Rm2kDiagnostics,
    out: *mut Rm2kListItem,
) -> bool {
    let Some(walker) = (unsafe { Rm2kListWalker::get(walker) }) else {
        return false;
    };
    let found = with_ctx(diagnostics, |ctx| walker.next(ctx));
    let Some(item) = found else { return false };
    if !out.is_null() {
        // SAFETY: caller contract; `write` does not read uninitialised memory.
        unsafe {
            out.write(Rm2kListItem {
                id: item.id,
                offset: item.offset,
                body: Rm2kBytes::new(item.body),
            });
        }
    }
    true
}

/// Where `rm2k_command_lists_init` looks for event command lists.
#[repr(u8)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Rm2kEventScope {
    /// From an LMU body.
    MapEvents = 0,
    /// From an LDB body.
    CommonEvents = 1,
    /// From an LDB body.
    BattleEvents = 2,
}

impl Rm2kEventScope {
    const fn from_raw(raw: u8) -> Option<Self> {
        match raw {
            0 => Some(Self::MapEvents),
            1 => Some(Self::CommonEvents),
            2 => Some(Self::BattleEvents),
            _ => None,
        }
    }
}

/// Finds every event command list under a file root, in the part of the game `scope` names.
/// `scope` is an `Rm2kEventScope` value; any other returns `false`.
///
/// `data` is a *body* - the bytes after the file's magic, as produced by `rm2k_split_header`.
///
/// # Safety
///
/// `lists` must be writable; `data` must point to `len` readable bytes that outlive
/// `lists`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rm2k_command_lists_init(
    lists: *mut Rm2kCommandLists,
    scope: u8,
    data: *const u8,
    len: usize,
    base: u32,
    diagnostics: *mut Rm2kDiagnostics,
) -> bool {
    let (false, Some(bytes)) = (lists.is_null(), unsafe { slice(data, len) }) else {
        return false;
    };
    let Some(scope) = Rm2kEventScope::from_raw(scope) else {
        return false;
    };
    let inner = with_ctx(diagnostics, |ctx| match scope {
        Rm2kEventScope::MapEvents => CommandLists::in_map(bytes, base, ctx),
        Rm2kEventScope::CommonEvents => CommandLists::in_common_events(bytes, base, ctx),
        Rm2kEventScope::BattleEvents => CommandLists::in_battle_events(bytes, base, ctx),
    });
    unsafe { Rm2kCommandLists::put(lists, inner) };
    true
}

/// Writes the next event command list to `out` and returns `true`, or returns `false` once there
/// are no more.
///
/// # Safety
///
/// `lists` must have been initialised and its buffer still alive; `out` must be writable
/// or `NULL`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rm2k_command_lists_next(
    lists: *mut Rm2kCommandLists,
    diagnostics: *mut Rm2kDiagnostics,
    out: *mut Rm2kCommandList,
) -> bool {
    let Some(lists) = (unsafe { Rm2kCommandLists::get(lists) }) else {
        return false;
    };
    let found = with_ctx(diagnostics, |ctx| lists.next(ctx));
    let Some(list) = found else { return false };
    if !out.is_null() {
        // SAFETY: caller contract; `write` does not read uninitialised memory.
        unsafe {
            out.write(Rm2kCommandList {
                owner_id: list.owner_id,
                page_id: list.page_id,
                offset: list.offset,
                commands: Rm2kBytes::new(list.commands),
            });
        }
    }
    true
}

/// Initializes `iter` over the commands of one event command list, whose bytes are
/// `Rm2kCommandList::commands`.
///
/// # Safety
///
/// `iter` must be writable; `data` must point to `len` readable bytes that outlive `iter`.
#[unsafe(no_mangle)]
pub const unsafe extern "C" fn rm2k_event_commands_init(
    iter: *mut Rm2kEventCommands,
    data: *const u8,
    len: usize,
    base: u32,
) -> bool {
    let (false, Some(bytes)) = (iter.is_null(), unsafe { slice(data, len) }) else {
        return false;
    };
    unsafe { Rm2kEventCommands::put(iter, EventCommandIter::new(bytes, base)) };
    true
}

/// Writes the next event command to `out` and returns `true`, or returns `false` once the list is
/// exhausted.
///
/// # Safety
///
/// `iter` must have been initialised and its buffer still alive; `out` must be writable or
/// `NULL`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rm2k_event_commands_next(
    iter: *mut Rm2kEventCommands,
    diagnostics: *mut Rm2kDiagnostics,
    out: *mut Rm2kEventCommand,
) -> bool {
    let Some(iter) = (unsafe { Rm2kEventCommands::get(iter) }) else {
        return false;
    };
    let found = with_ctx(diagnostics, |ctx| iter.next(ctx));
    let Some(command) = found else { return false };
    if !out.is_null() {
        // SAFETY: caller contract; `write` does not read uninitialised memory.
        unsafe {
            out.write(Rm2kEventCommand {
                code: command.code,
                indent: command.indent,
                param_count: command.param_count(),
                string: Rm2kBytes::new(command.string),
                raw_params: Rm2kBytes::new(command.raw_params()),
            });
        }
    }
    true
}

/// Writes up to `capacity` of the command's parameters to `out`, in order, and returns how many were
/// written. Use this to read them all: `rm2k_event_command_param` rescans from the start each call.
///
/// # Safety
///
/// `command` must point to a command filled in by `rm2k_event_commands_next`, whose buffer is still
/// alive; `out` must be writable for `capacity` values, or `NULL`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rm2k_event_command_params(
    command: *const Rm2kEventCommand,
    out: *mut i32,
    capacity: usize,
) -> usize {
    let Some(command) = (unsafe { command.as_ref() }) else {
        return 0;
    };
    let Some(bytes) = (unsafe { slice(command.raw_params.data, command.raw_params.len) }) else {
        return 0;
    };
    if out.is_null() {
        return 0;
    }
    let mut cursor = rm2k::Cursor::new(bytes);
    let count = capacity.min(command.param_count as usize);
    for index in 0..count {
        let Some(value) = cursor.varint() else { return index };
        // SAFETY: `index < capacity`, and the caller's `out` holds that many. `write` does not read
        // the old value, which may be uninitialised.
        unsafe { out.add(index).write(value.value as i32) };
    }
    count
}

/// O(index): compressed integers are not fixed width, so there is no way to index directly.
///
/// # Safety
///
/// `command` must point to a command filled in by `rm2k_event_commands_next`, whose buffer
/// is still alive; `out` must be writable or `NULL`.
// LCF's integers are 32-bit signed but stored as unsigned varints; the bits are reinterpreted, as liblcf does.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rm2k_event_command_param(
    command: *const Rm2kEventCommand,
    index: usize,
    out: *mut i32,
) -> bool {
    let Some(command) = (unsafe { command.as_ref() }) else {
        return false;
    };
    let Some(bytes) = (unsafe { slice(command.raw_params.data, command.raw_params.len) }) else {
        return false;
    };
    let mut cursor = rm2k::Cursor::new(bytes);
    let mut left = command.param_count;
    let mut at = 0usize;
    while left > 0 {
        let Some(value) = cursor.varint() else { return false };
        if at == index {
            if !out.is_null() {
                // SAFETY: caller contract; `write` does not read uninitialised memory.
                unsafe { out.write(value.value as i32) };
            }
            return true;
        }
        at += 1;
        left -= 1;
    }
    false
}

// The same eight ids as `rm2k::event::path`, so C can navigate by hand, not only through
// `rm2k_command_lists_init`. Deliberately not the full set: liblcf generates ~1200 chunk ids across
// four headers, and nothing here needs the rest.
//
// Literals, not `= path::X`: cbindgen emits only literal consts as `#define`s, which (unlike an
// exported `extern const`) work in a `case` label and need no `dllimport` from a Windows DLL. The
// assertions below keep them equal to the real ids.
/// Chunk IDs for locating event lists in a file.
///
/// [`rm2k_split_header`] separates the file body from the header.
/// Pass the body and a chunk ID to [`rm2k_chunk_find`] to get a borrowed
/// view of that field. Keep the input bytes alive while using the view.
///
/// ```c
/// bool map_events(const uint8_t *bytes, size_t length, Rm2kChunk *events) {
///     Rm2kBytes header, body;
///     return rm2k_split_header(bytes, length, &header, &body) &&
///            rm2k_chunk_find(body.data, body.len, 0, RM2K_CHUNK_MAP_EVENTS, NULL, events);
/// }
/// ```
pub mod chunk_id {
    use rm2k::event::path;

    /// Chunk id of a map's event list (`rm2k::event::path::MAP_EVENTS`).
    pub const RM2K_CHUNK_MAP_EVENTS: u32 = 0x51;
    /// Chunk id of an event's pages (`rm2k::event::path::EVENT_PAGES`).
    pub const RM2K_CHUNK_EVENT_PAGES: u32 = 0x05;
    /// Chunk id of an event page's commands (`rm2k::event::path::EVENT_PAGE_COMMANDS`).
    pub const RM2K_CHUNK_EVENT_PAGE_COMMANDS: u32 = 0x34;
    /// Chunk id of the database's common events (`rm2k::event::path::DATABASE_COMMON_EVENTS`).
    pub const RM2K_CHUNK_DATABASE_COMMON_EVENTS: u32 = 0x19;
    /// Chunk id of a common event's commands (`rm2k::event::path::COMMON_EVENT_COMMANDS`).
    pub const RM2K_CHUNK_COMMON_EVENT_COMMANDS: u32 = 0x16;
    /// Chunk id of the database's troops (`rm2k::event::path::DATABASE_TROOPS`).
    pub const RM2K_CHUNK_DATABASE_TROOPS: u32 = 0x0F;
    /// Chunk id of a troop's pages (`rm2k::event::path::TROOP_PAGES`).
    pub const RM2K_CHUNK_TROOP_PAGES: u32 = 0x0B;
    /// Chunk id of a troop page's commands (`rm2k::event::path::TROOP_PAGE_COMMANDS`).
    pub const RM2K_CHUNK_TROOP_PAGE_COMMANDS: u32 = 0x0C;

    const _: () = {
        assert!(RM2K_CHUNK_MAP_EVENTS == path::MAP_EVENTS);
        assert!(RM2K_CHUNK_EVENT_PAGES == path::EVENT_PAGES);
        assert!(RM2K_CHUNK_EVENT_PAGE_COMMANDS == path::EVENT_PAGE_COMMANDS);
        assert!(RM2K_CHUNK_DATABASE_COMMON_EVENTS == path::DATABASE_COMMON_EVENTS);
        assert!(RM2K_CHUNK_COMMON_EVENT_COMMANDS == path::COMMON_EVENT_COMMANDS);
        assert!(RM2K_CHUNK_DATABASE_TROOPS == path::DATABASE_TROOPS);
        assert!(RM2K_CHUNK_TROOP_PAGES == path::TROOP_PAGES);
        assert!(RM2K_CHUNK_TROOP_PAGE_COMMANDS == path::TROOP_PAGE_COMMANDS);
    };
}

#[cfg(test)]
mod tests;
