//! Choose how to handle recoverable problems while reading a file.
//!
//! Pass a [`DiagSink`] to a `load_*_with` function or [`Ctx::new`](crate::Ctx::new).
//! Use a `Vec<Diagnostic>` with `alloc` or [`SliceSink::new`] for a fixed buffer.
//! [`SliceSink::as_slice`] returns the reports that fit and [`SliceSink::dropped`]
//! counts the rest.
//!
//! This truncated integer produces a report at the start of the input.
//!
//! ```
//! use rm2k::{Ctx, Cursor, Diagnostic, Engine, diag::SliceSink};
//!
//! let mut reports = [Diagnostic::EMPTY; 4];
//! let mut sink = SliceSink::new(&mut reports);
//! let mut ctx = Ctx::new(Engine::R2K, &mut sink);
//! let mut input = Cursor::new(&[0x80]);
//! input.varint_lenient(&mut ctx, "Map", 2);
//! assert_eq!(sink.as_slice()[0].offset, 0);
//! ```
//!
//! Use [`StrictSink`] to reject the first problem or [`NullSink`] to ignore reports.

use core::fmt;

/// What kind of recoverable problem was found.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum DiagKind {
    /// A chunk id this struct has no field for. Common and usually benign: it is how RPG Maker's
    /// own forward-compatibility works.
    ///
    /// The chunk is **kept** in the owning struct's
    /// `LcfStruct::unknown_chunks` and written back in place, so
    /// byte-exactness holds. Still reported, since it is not understood; [`StrictSink`] rejects
    /// such files.
    UnknownChunk,
    /// A chunk's payload was shorter than the field needed. The field keeps its default.
    ShortChunk,
    /// Bytes were left after a field, a list or a file's root struct. They are dropped.
    TrailingBytes,
    /// A compressed integer exceeded the 5-byte cap. Substituted with `0`, as liblcf does.
    BadVarint,
    /// A chunk declared a length running past the end of its parent. Truncated to what is left.
    ChunkOverrun,
    /// The magic string did not match. liblcf warns and parses anyway, so this is recoverable.
    BadMagic,
    /// An event command list was not terminated by the expected four zero bytes.
    EventListCorrupt,
    /// A raw primitive array's payload length was not a whole multiple of the element size.
    RaggedArray,
    /// A list, a struct's unknown chunks or the diagnostics themselves ran past the load's budget, so the rest were
    /// dropped.
    ///
    /// The budgets are shared across one load, so a crafted file cannot make loading expand without
    /// limit by repeating a chunk. Real files stay far below them.
    EntryBudgetExhausted,
    /// A field's chunk appeared more than once in one struct. The last one is kept.
    DuplicateChunk,
    /// A boolean other than `0` or `1`, or a set bit past a flag bundle's last flag. Saving does not write it back.
    LossyValue,
}

impl DiagKind {
    /// Every kind, in declaration order. Keep in step with [`as_str`](Self::as_str), whose
    /// exhaustive `match` fails to compile when a kind is added.
    pub const ALL: [Self; 11] = [
        Self::UnknownChunk,
        Self::ShortChunk,
        Self::TrailingBytes,
        Self::BadVarint,
        Self::ChunkOverrun,
        Self::BadMagic,
        Self::EventListCorrupt,
        Self::RaggedArray,
        Self::EntryBudgetExhausted,
        Self::DuplicateChunk,
        Self::LossyValue,
    ];

    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::UnknownChunk => "unknown chunk",
            Self::ShortChunk => "chunk too short for field",
            Self::TrailingBytes => "trailing bytes in chunk",
            Self::BadVarint => "malformed compressed integer",
            Self::ChunkOverrun => "chunk length past end of parent",
            Self::BadMagic => "unexpected file magic",
            Self::EventListCorrupt => "event command list not terminated",
            Self::RaggedArray => "array payload not a multiple of element size",
            Self::EntryBudgetExhausted => "over a load budget; the rest was dropped",
            Self::DuplicateChunk => "chunk repeated; only the last is kept",
            Self::LossyValue => "value is not written back as stored",
        }
    }
}

/// One recoverable problem, located.
///
/// Kept `Copy` and allocation-free on purpose: `struct_name` is always a `&'static str` baked in
/// by the schema macro, never a formatted string.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Diagnostic {
    /// Byte offset into the whole input buffer.
    pub offset: u32,
    /// Chunk id involved, or `0` when the problem is not tied to one.
    pub chunk_id: u32,
    pub struct_name: &'static str,
    pub kind: DiagKind,
}

impl Diagnostic {
    /// Filler for declaring a [`SliceSink`] buffer without an allocator. `SliceSink` never reads
    /// an unwritten slot, so the contents do not matter; this only makes `[Diagnostic::EMPTY; N]`
    /// spellable in `no_std`.
    pub const EMPTY: Self = Self {
        offset: 0,
        chunk_id: 0,
        struct_name: "",
        kind: DiagKind::UnknownChunk,
    };
}

impl fmt::Display for Diagnostic {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{}: {} (chunk 0x{:02x}, offset {})",
            self.struct_name,
            self.kind.as_str(),
            self.chunk_id,
            self.offset
        )
    }
}

/// Where recovered problems go.
///
/// Implementors must not panic and must not allocate unless they are `alloc`-gated.
pub trait DiagSink {
    /// Record one problem.
    fn push(&mut self, diag: Diagnostic);

    /// The problem the sink stops at. Once this is `Some`, loading stops at the next opportunity and fails with
    /// [`ReadError::Strict`](crate::error::ReadError::Strict) carrying it. Of this crate's sinks, only [`StrictSink`]
    /// ever returns one.
    #[inline]
    fn latched(&self) -> Option<Diagnostic> {
        None
    }
}

/// Discards every diagnostic. The default.
#[derive(Clone, Copy, Debug, Default)]
pub struct NullSink;

impl DiagSink for NullSink {
    #[inline]
    fn push(&mut self, _diag: Diagnostic) {}
}

/// Records into a caller-supplied fixed buffer. Overflow drops the excess and bumps
/// [`dropped`](SliceSink::dropped) instead of failing: a diagnostic sink should not fail.
#[derive(Debug)]
pub struct SliceSink<'b> {
    slots: &'b mut [Diagnostic],
    len: usize,
    dropped: u32,
}

impl<'b> SliceSink<'b> {
    /// Wrap a buffer.
    #[must_use]
    pub const fn new(slots: &'b mut [Diagnostic]) -> Self {
        Self {
            slots,
            len: 0,
            dropped: 0,
        }
    }

    /// The diagnostics recorded so far.
    #[must_use]
    pub fn as_slice(&self) -> &[Diagnostic] {
        &self.slots[..self.len]
    }

    /// How many diagnostics did not fit.
    #[must_use]
    pub const fn dropped(&self) -> u32 {
        self.dropped
    }
}

impl DiagSink for SliceSink<'_> {
    #[inline]
    fn push(&mut self, diag: Diagnostic) {
        if self.len < self.slots.len() {
            self.slots[self.len] = diag;
            self.len += 1;
        } else {
            self.dropped = self.dropped.saturating_add(1);
        }
    }
}

/// Latches the first diagnostic and asks the loader to stop. That is strict mode: no separate
/// parser, just a different sink.
#[derive(Clone, Copy, Debug, Default)]
pub struct StrictSink {
    first: Option<Diagnostic>,
}

impl StrictSink {
    /// A fresh sink with nothing latched.
    #[must_use]
    pub const fn new() -> Self {
        Self { first: None }
    }
}

impl DiagSink for StrictSink {
    #[inline]
    fn push(&mut self, diag: Diagnostic) {
        if self.first.is_none() {
            self.first = Some(diag);
        }
    }

    #[inline]
    fn latched(&self) -> Option<Diagnostic> {
        self.first
    }
}

#[cfg(feature = "alloc")]
impl DiagSink for alloc::vec::Vec<Diagnostic> {
    #[inline]
    fn push(&mut self, diag: Diagnostic) {
        Self::push(self, diag);
    }
}
