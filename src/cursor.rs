//! Read individual fields without loading a whole file.
//!
//! [`Cursor::lstring`] reads the file header and leaves the cursor at the body.
//! For a map, database or save, [`ChunkIter::from_cursor`] then walks the fields
//! in file order. Use [`ChunkIter::find`] when you know the field ID.
//!
//! Here the first field is the map width, stored as a compressed integer.
//!
//! ```
//! use rm2k::{ChunkIter, Ctx, Cursor, Engine, NullSink, wire};
//!
//! let mut input = Cursor::new(b"\x0aLcfMapUnit\x02\x01\x14\x00");
//! assert_eq!(input.lstring(), Some(wire::LMU_HEADER));
//!
//! let mut fields = ChunkIter::from_cursor(input);
//! let width = fields.next(&mut Ctx::new(Engine::R2K, &mut NullSink), "Map").unwrap();
//! assert_eq!(width.id, 2);
//! assert_eq!(width.cursor().varint().unwrap().value, 20);
//! ```

use crate::{
    diag::{DiagKind, DiagSink, Diagnostic},
    engine::Engine,
    wire::{self, Varint, Varint64},
};

/// Parse-time context threaded through every read: the target engine, and where to report
/// recoverable problems.
///
/// It also carries the load's diagnostic, string-list entry and struct-list memory budgets. Reuse one
/// `Ctx` across several loads and they share what the earlier ones left, so a fresh `Ctx` per load is the
/// usual pattern.
///
/// The sink is `dyn` on purpose: diagnostics are the cold path, so the indirect call is free in
/// practice, while monomorphising ~70 generated `read` methods per sink type would bloat code.
/// marshal-rs makes the same trade for its symbol table.
pub struct Ctx<'d> {
    pub engine: Engine,
    diag: &'d mut dyn DiagSink,
    budget_hit: Option<Diagnostic>,
    reports_left: u32,
    #[cfg(feature = "alloc")]
    budget: Budget,
    #[cfg(feature = "alloc")]
    base: u32,
}

/// Most string-list entries one load may produce across every list it reads: 1,048,576 entries, 24 MiB
/// on a 64-bit host.
///
/// Real files sit far below it. The bound stops a crafted file from expanding loading without limit,
/// including by repeating a chunk.
pub const ENTRY_BUDGET: u64 = 1 << 20;

/// Most memory, in bytes, one load may take for struct-list elements, event and move commands and
/// unknown chunks: 64 MiB.
///
/// Each is charged its inline `size_of`, plus what a list element's schema defaults allocate or an event command's parameters take, so a crafted file cannot turn a byte or two into tens or
/// hundreds of bytes each without limit. Real files sit far below it.
pub const STRUCT_BUDGET: u64 = 1 << 26;

/// Most diagnostics one load passes to its sink: 65,536. The last of them is
/// [`DiagKind::EntryBudgetExhausted`], standing for itself and every later one.
///
/// Without it, a crafted file earns a diagnostic for every two bytes.
pub const DIAG_BUDGET: u32 = 1 << 16;

/// What a load may still produce: string-list entries and element bytes.
#[cfg(feature = "alloc")]
struct Budget {
    entries: u64,
    struct_bytes: u64,
}

impl<'d> Ctx<'d> {
    pub fn new(engine: Engine, diag: &'d mut dyn DiagSink) -> Self {
        Self {
            engine,
            diag,
            budget_hit: None,
            reports_left: DIAG_BUDGET,
            #[cfg(feature = "alloc")]
            budget: Budget {
                entries: ENTRY_BUDGET,
                struct_bytes: STRUCT_BUDGET,
            },
            #[cfg(feature = "alloc")]
            base: 0,
        }
    }

    /// File-absolute offset of the chunk payload being read. A field codec starts its cursor here,
    /// so diagnostics inside nested structs point into the whole file.
    #[cfg(feature = "alloc")]
    #[must_use]
    #[inline]
    pub const fn base(&self) -> u32 {
        self.base
    }

    #[cfg(feature = "alloc")]
    #[inline]
    pub(crate) const fn set_base(&mut self, base: u32) {
        self.base = base;
    }

    /// Take `count` entries from the load's string-list budget. Returns `false`, taking nothing, when
    /// fewer remain. Only the `alloc`-gated string lists spend the budget.
    #[cfg(feature = "alloc")]
    #[inline]
    pub(crate) const fn take_entries(&mut self, count: u64) -> bool {
        let left = &mut self.budget.entries;
        if count > *left {
            return false;
        }
        *left -= count;
        true
    }

    /// Take `bytes` from the load's element budget. Returns `false`, taking nothing, when fewer
    /// remain. Only `alloc`-gated loading spends the budget.
    #[cfg(feature = "alloc")]
    #[inline]
    pub(crate) const fn take_struct_bytes(&mut self, bytes: u64) -> bool {
        let left = &mut self.budget.struct_bytes;
        if bytes > *left {
            return false;
        }
        *left -= bytes;
        true
    }

    /// Struct-list bytes the load may still take.
    #[cfg(feature = "alloc")]
    #[inline]
    pub(crate) const fn struct_bytes_left(&self) -> u64 {
        self.budget.struct_bytes
    }

    /// Record a recoverable problem, up to [`DIAG_BUDGET`] of them.
    #[inline]
    pub fn report(&mut self, struct_name: &'static str, chunk_id: u32, offset: u32, kind: DiagKind) {
        // Callers report this kind only after a budget refused data, unlike the substitution below, which
        // drops nothing but later diagnostics.
        if kind == DiagKind::EntryBudgetExhausted && self.budget_hit.is_none() {
            self.budget_hit = Some(Diagnostic {
                offset,
                chunk_id,
                struct_name,
                kind,
            });
        }
        let kind = match self.reports_left {
            0 => return,
            1 => DiagKind::EntryBudgetExhausted,
            _ => kind,
        };
        self.reports_left -= 1;
        self.diag.push(Diagnostic {
            offset,
            chunk_id,
            struct_name,
            kind,
        });
    }

    /// The first report of data dropped because a load budget ran out, if any. Unlike the final
    /// [`DIAG_BUDGET`] diagnostic, it means the loaded value is missing something.
    #[must_use]
    #[inline]
    pub const fn budget_hit(&self) -> Option<Diagnostic> {
        self.budget_hit
    }

    /// Whether the sink has asked parsing to stop (strict mode).
    #[must_use]
    #[inline]
    pub fn should_abort(&self) -> bool {
        self.diag.latched().is_some()
    }

    /// The latched diagnostic, if the sink latches one.
    #[must_use]
    #[inline]
    pub fn latched(&self) -> Option<Diagnostic> {
        self.diag.latched()
    }
}

impl core::fmt::Debug for Ctx<'_> {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Ctx")
            .field("engine", &self.engine)
            .finish_non_exhaustive()
    }
}

/// A position within a borrowed buffer.
///
/// `base` is the offset of `buf[0]` within the *whole* file, so a cursor over a sliced-out chunk
/// payload still reports file-absolute offsets in diagnostics.
#[derive(Clone, Debug)]
pub struct Cursor<'a> {
    buf: &'a [u8],
    pos: usize,
    base: u32,
}

impl<'a> Cursor<'a> {
    /// A cursor over a whole file.
    #[must_use]
    #[inline]
    pub const fn new(buf: &'a [u8]) -> Self {
        Self { buf, pos: 0, base: 0 }
    }

    /// A cursor over a slice that begins `base` bytes into the file.
    #[must_use]
    #[inline]
    pub const fn with_base(buf: &'a [u8], base: u32) -> Self {
        Self { buf, pos: 0, base }
    }

    /// Bytes consumed so far.
    #[must_use]
    #[inline]
    pub const fn pos(&self) -> usize {
        self.pos
    }

    /// File-absolute offset of the current position.
    #[must_use]
    #[inline]
    pub const fn offset(&self) -> u32 {
        self.base.wrapping_add(self.pos as u32)
    }

    /// The whole buffer, consumed part included.
    ///
    /// Needed to slice out a span the cursor has already walked past - the event-command codec
    /// scans its parameters to find their extent, then hands back that exact subslice.
    #[must_use]
    #[inline]
    pub const fn buf(&self) -> &'a [u8] {
        self.buf
    }

    /// The not-yet-consumed bytes.
    #[must_use]
    #[inline]
    pub fn remaining(&self) -> &'a [u8] {
        // `pos` never exceeds `buf.len()`: every advance goes through a checked `take`.
        &self.buf[self.pos..]
    }

    /// How many bytes are left.
    #[must_use]
    #[inline]
    pub const fn remaining_len(&self) -> usize {
        self.buf.len() - self.pos
    }

    /// Whether the cursor is exhausted.
    #[must_use]
    #[inline]
    pub const fn is_empty(&self) -> bool {
        self.pos >= self.buf.len()
    }

    /// Consume and return the next `n` bytes, or `None` if fewer remain.
    #[must_use]
    #[inline]
    pub fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let end = self.pos.checked_add(n)?;
        let out = self.buf.get(self.pos..end)?;
        self.pos = end;
        Some(out)
    }

    /// Consume and return everything left.
    #[must_use]
    #[inline]
    pub fn take_rest(&mut self) -> &'a [u8] {
        let out = self.remaining();
        self.pos = self.buf.len();
        out
    }

    /// Advance by at most `n` bytes, saturating at the end.
    #[inline]
    pub fn skip(&mut self, n: usize) {
        self.pos = self.pos.saturating_add(n).min(self.buf.len());
    }

    /// Consume a compressed integer.
    ///
    /// Advances past the whole encoding even when it overflows the 5-byte cap, matching
    /// `LcfReader::ReadInt`. Returns `None` at end of input.
    #[must_use]
    #[inline]
    pub fn varint(&mut self) -> Option<Varint> {
        let v = wire::decode_varint(self.remaining())?;
        self.pos += v.consumed;
        Some(v)
    }

    /// Consume a compressed integer, substituting `0` on malformed or truncated input.
    ///
    /// This is the lenient form the generated readers use: liblcf yields `0` in both cases, and
    /// real files rely on it, so the value is reported alongside a diagnostic rather than an error.
    #[inline]
    pub fn varint_lenient(&mut self, ctx: &mut Ctx<'_>, struct_name: &'static str, chunk_id: u32) -> i32 {
        let offset = self.offset();
        if let Some(v) = self.varint() {
            if v.overflow {
                ctx.report(struct_name, chunk_id, offset, DiagKind::BadVarint);
            }
            v.value as i32
        } else {
            self.pos = self.buf.len();
            ctx.report(struct_name, chunk_id, offset, DiagKind::ShortChunk);
            0
        }
    }

    /// Consume an element count. A negative one is reported and read as `0`.
    #[inline]
    pub(crate) fn count(&mut self, ctx: &mut Ctx<'_>, struct_name: &'static str, chunk_id: u32) -> usize {
        let offset = self.offset();
        let count = self.varint_lenient(ctx, struct_name, chunk_id);
        if count < 0 {
            ctx.report(struct_name, chunk_id, offset, DiagKind::BadVarint);
        }
        count.max(0) as usize
    }

    /// Consume a compressed integer, reporting [`DiagKind::BadVarint`] when it overflows the 5-byte
    /// cap. Unlike [`varint_lenient`](Self::varint_lenient), end of input is still `None`, for the
    /// callers that have their own recovery for it.
    #[must_use]
    #[inline]
    pub fn varint_checked(&mut self, ctx: &mut Ctx<'_>, struct_name: &'static str, chunk_id: u32) -> Option<Varint> {
        let offset = self.offset();
        let v = self.varint()?;
        if v.overflow {
            ctx.report(struct_name, chunk_id, offset, DiagKind::BadVarint);
        }
        Some(v)
    }

    /// [`lstring`](Self::lstring), reporting a length that overflows the 5-byte cap.
    #[must_use]
    #[inline]
    pub fn lstring_checked(&mut self, ctx: &mut Ctx<'_>, struct_name: &'static str, chunk_id: u32) -> Option<&'a [u8]> {
        let len = self.varint_checked(ctx, struct_name, chunk_id)?;
        self.take(len.value as usize)
    }

    /// Consume a 64-bit compressed integer.
    #[must_use]
    #[inline]
    pub fn varint64(&mut self) -> Option<Varint64> {
        let v = wire::decode_varint64(self.remaining())?;
        self.pos += v.consumed;
        Some(v)
    }

    /// Consume one raw byte.
    #[must_use]
    #[inline]
    pub fn u8(&mut self) -> Option<u8> {
        self.take(1).map(|b| b[0])
    }

    /// Consume a little-endian `i16`.
    #[must_use]
    #[inline]
    pub fn i16_le(&mut self) -> Option<i16> {
        self.take(2).map(|b| i16::from_le_bytes([b[0], b[1]]))
    }

    /// Consume a little-endian `u32`.
    #[must_use]
    #[inline]
    pub fn u32_le(&mut self) -> Option<u32> {
        self.take(4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }

    /// Consume a little-endian `i32`.
    ///
    /// The raw form used inside packed arrays. A bare `Int32` **field** is a compressed integer
    /// instead ([`varint`](Self::varint)). liblcf's comment on
    /// `LcfWriter::Write<int32_t>(&Vec<int32_t>)` says otherwise, and is wrong
    /// (`src/writer_lcf.cpp:101`).
    #[must_use]
    #[inline]
    pub fn i32_le(&mut self) -> Option<i32> {
        self.take(4).map(|b| i32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }

    /// Consume a little-endian `f64`.
    #[must_use]
    #[inline]
    pub fn f64_le(&mut self) -> Option<f64> {
        self.take(8)
            .map(|b| f64::from_le_bytes([b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7]]))
    }

    /// Peek at the next byte without consuming it.
    #[must_use]
    #[inline]
    pub fn peek(&self) -> Option<u8> {
        self.buf.get(self.pos).copied()
    }

    /// Read a length-prefixed byte string: a compressed integer length followed by that many
    /// raw bytes.
    ///
    /// The bytes are returned **verbatim**. This crate never transcodes: LCF carries no encoding
    /// marker of any kind, so guessing would be exactly that. See the crate docs.
    #[must_use]
    #[inline]
    pub fn lstring(&mut self) -> Option<&'a [u8]> {
        let len = self.varint()?;
        self.take(len.value as usize)
    }
}

/// One framed chunk: `varint(id) || varint(len) || len bytes`.
#[derive(Clone, Copy, Debug)]
pub struct Chunk<'a> {
    pub id: u32,
    pub data: &'a [u8],
    pub offset: u32,
}

impl<'a> Chunk<'a> {
    /// A cursor over this chunk's payload, reporting file-absolute offsets.
    #[must_use]
    #[inline]
    pub const fn cursor(&self) -> Cursor<'a> {
        Cursor::with_base(self.data, self.offset)
    }
}

/// Walks a chunk stream until the terminating zero id or the end of the buffer.
///
/// This is not an [`Iterator`]: advancing needs a [`Ctx`] to report a malformed frame.
#[derive(Clone, Debug)]
pub struct ChunkIter<'a> {
    cur: Cursor<'a>,
    done: bool,
    terminated: bool,
}

impl<'a> ChunkIter<'a> {
    /// Frame the chunks in `buf`, whose first byte sits at file offset `base`.
    #[must_use]
    #[inline]
    pub const fn new(buf: &'a [u8], base: u32) -> Self {
        Self {
            cur: Cursor::with_base(buf, base),
            done: false,
            terminated: false,
        }
    }

    /// Frame the chunks in a cursor's remaining bytes.
    #[must_use]
    #[inline]
    pub const fn from_cursor(cur: Cursor<'a>) -> Self {
        Self {
            cur,
            done: false,
            terminated: false,
        }
    }

    /// The underlying cursor, positioned after the last chunk yielded.
    #[must_use]
    #[inline]
    pub const fn cursor(&self) -> &Cursor<'a> {
        &self.cur
    }

    /// Recover the cursor, positioned just past the terminating zero id.
    ///
    /// Needed by the indexed-list codec: a list's elements are chunk streams laid end to end
    /// inside one payload with no length prefix of their own, so after reading an element the
    /// caller must resume from wherever that element's terminator left off.
    #[must_use]
    #[inline]
    pub const fn into_cursor(self) -> Cursor<'a> {
        self.cur
    }

    /// Whether the terminating zero id has been read.
    #[must_use]
    #[inline]
    pub const fn terminated(&self) -> bool {
        self.terminated
    }

    /// Report a stream that ran out of bytes before its terminating zero id. For every stream but the
    /// `LDB` and `LSD` roots, which have none. A broken frame sets `done` and has reported itself.
    pub(crate) fn check_terminated(&self, ctx: &mut Ctx<'_>, struct_name: &'static str, chunk_id: u32) {
        if !self.done && self.cur.is_empty() {
            ctx.report(struct_name, chunk_id, self.cur.offset(), DiagKind::ShortChunk);
        }
    }

    /// Bytes left unread after the stream terminated.
    #[must_use]
    #[inline]
    pub fn tail(&self) -> &'a [u8] {
        self.cur.remaining()
    }

    /// Consume a whole chunk stream, returning the span it occupied.
    ///
    /// A borrowed iterator would have to be driven to the end before moving on, and silently
    /// desynchronises if the caller stops early. Returning the span lets a caller re-walk the
    /// element any number of times, for the cost of a skim over the chunk headers.
    #[must_use]
    pub fn consume(cur: &mut Cursor<'a>, ctx: &mut Ctx<'_>, struct_name: &'static str) -> &'a [u8] {
        let start = cur.pos();
        let mut chunks = Self::from_cursor(cur.clone());
        while chunks.next(ctx, struct_name).is_some() {}
        chunks.check_terminated(ctx, struct_name, 0);
        *cur = chunks.into_cursor();
        cur.buf().get(start..cur.pos()).unwrap_or(&[])
    }

    /// Find one chunk in a stream by id, without allocating.
    ///
    /// `O(chunks)`, which is the only option: a chunk stream has no index and its entries are
    /// variable-width. When the same id appears more than once, the last one wins, matching
    /// `LcfStruct::read_stream`.
    #[must_use]
    pub fn find(body: &'a [u8], base: u32, id: u32, ctx: &mut Ctx<'_>, struct_name: &'static str) -> Option<Chunk<'a>> {
        let mut chunks = Self::new(body, base);
        let mut found = None;
        while let Some(chunk) = chunks.next(ctx, struct_name) {
            if chunk.id == id {
                found = Some(chunk);
            }
        }
        found
    }

    /// Yield the next chunk.
    ///
    /// Returns `None` on the terminating zero id, at end of input, or once a frame has been found
    /// unrecoverable. A chunk whose declared length runs past the end of the buffer is truncated
    /// to what is actually there and reported as [`DiagKind::ChunkOverrun`].
    #[must_use]
    pub fn next(&mut self, ctx: &mut Ctx<'_>, struct_name: &'static str) -> Option<Chunk<'a>> {
        if self.done || self.cur.is_empty() {
            return None;
        }

        let id_offset = self.cur.offset();
        let id = match self.cur.varint() {
            Some(v) if v.overflow => {
                ctx.report(struct_name, 0, id_offset, DiagKind::BadVarint);
                self.done = true;
                return None;
            }
            Some(v) => v.value,
            None => {
                // The buffer is not empty, so this is an id cut short. Consume the incomplete
                // varint so `check_consumed` does not also report `TrailingBytes`.
                self.cur.skip(usize::MAX);
                ctx.report(struct_name, 0, id_offset, DiagKind::ShortChunk);
                self.done = true;
                return None;
            }
        };

        // Id 0 terminates the struct (`src/reader_struct_impl.h:68`).
        if id == 0 {
            self.done = true;
            self.terminated = true;
            return None;
        }

        let len_offset = self.cur.offset();
        let len = match self.cur.varint() {
            Some(v) if v.overflow => {
                ctx.report(struct_name, id, len_offset, DiagKind::BadVarint);
                self.done = true;
                return None;
            }
            Some(v) => v.value as usize,
            None => {
                self.cur.skip(usize::MAX);
                ctx.report(struct_name, id, len_offset, DiagKind::ShortChunk);
                self.done = true;
                return None;
            }
        };

        let offset = self.cur.offset();
        let data = if let Some(data) = self.cur.take(len) {
            data
        } else {
            ctx.report(struct_name, id, offset, DiagKind::ChunkOverrun);
            self.done = true;
            self.cur.take_rest()
        };

        Some(Chunk { id, data, offset })
    }
}

/// One element of an indexed list.
#[derive(Clone, Copy, Debug)]
pub struct ListItem<'a> {
    /// The element's id, from the compressed integer preceding its chunk stream.
    pub id: i32,
    /// The element's chunk stream, terminating zero included.
    pub body: &'a [u8],
    /// File-absolute offset of `body`.
    pub offset: u32,
}

impl<'a> ListItem<'a> {
    /// The element's chunks.
    #[must_use]
    #[inline]
    pub const fn chunks(&self) -> ChunkIter<'a> {
        ChunkIter::new(self.body, self.offset)
    }

    /// One of the element's chunks, by id.
    #[must_use]
    #[inline]
    pub fn find(&self, id: u32, ctx: &mut Ctx<'_>, struct_name: &'static str) -> Option<Chunk<'a>> {
        ChunkIter::find(self.body, self.offset, id, ctx, struct_name)
    }
}

/// Walks an indexed list without allocating.
///
/// The core-tier counterpart to `List<T>`, which needs `alloc` because it
/// materialises every element. This yields borrowed spans instead, so an embedded consumer can
/// reach one map's events, or one actor's name, without a heap.
#[derive(Clone, Debug)]
pub struct ListWalker<'a> {
    cur: Cursor<'a>,
    left: u32,
    name: &'static str,
    /// The declared count is more than the payload can hold; not yet reported.
    short: bool,
}

impl<'a> ListWalker<'a> {
    /// Start walking the list in a chunk payload.
    ///
    /// `struct_name` names the *element* type, and is only used to locate diagnostics.
    #[must_use]
    pub fn new(body: &'a [u8], base: u32, ctx: &mut Ctx<'_>, struct_name: &'static str) -> Self {
        let mut cur = Cursor::with_base(body, base);
        let declared = cur.count(ctx, struct_name, 0);
        // Each element costs at least two bytes (an id and a terminator), which bounds a count
        // that came from a hostile file.
        let left = declared.min(cur.remaining_len() / 2 + 1);
        Self {
            cur,
            left: left as u32,
            name: struct_name,
            short: left < declared,
        }
    }

    /// How many elements remain to be yielded (clamped to what the buffer can hold).
    #[must_use]
    #[inline]
    pub const fn remaining(&self) -> u32 {
        self.left
    }

    /// Yield the next element.
    #[must_use]
    pub fn next(&mut self, ctx: &mut Ctx<'_>) -> Option<ListItem<'a>> {
        if self.left == 0 || self.cur.is_empty() {
            if self.left != 0 || self.short {
                ctx.report(self.name, 0, self.cur.offset(), DiagKind::ShortChunk);
                self.left = 0;
                self.short = false;
            }
            return None;
        }
        self.left -= 1;

        let id = self.cur.varint_lenient(ctx, self.name, 0);
        let offset = self.cur.offset();
        let body = ChunkIter::consume(&mut self.cur, ctx, self.name);
        Some(ListItem { id, body, offset })
    }
}
