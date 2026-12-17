//! Read and edit fields on [`crate::rpg`] records.
//!
//! [`DbStr::as_bytes`] returns text in the game’s encoding. For replacement text,
//! [`DbStr::from_bytes`] borrows an existing slice and [`DbStr::from_vec`] takes
//! ownership of a buffer. This example sets the name on a new actor.
//!
//! ```
//! use rm2k::{DbStr, Engine, LcfStruct, rpg::Actor};
//!
//! let mut actor = Actor::defaults(Engine::R2K);
//! actor.name = DbStr::from_bytes(b"Hero");
//! assert_eq!(actor.name.as_bytes(), b"Hero");
//! ```

use crate::{
    cursor::{ChunkIter, Ctx, Cursor},
    diag::DiagKind,
    engine::Engine,
    sink::Sink,
    wire,
};
use alloc::{borrow::Cow, vec::Vec};

/// A borrowed or owned run of bytes from a file.
///
/// **Not a string.** LCF records no encoding, so this crate does not pretend to know one (see the
/// crate docs). The bytes are whatever the authoring machine's codepage produced: commonly
/// Shift-JIS or CP1252, but the format does not say which.
///
/// Borrows from the input until [`into_owned`](DbStr::into_owned), so loading copies no text.
#[derive(Clone, Debug, Default, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct DbStr<'a>(Cow<'a, [u8]>);

impl<'a> DbStr<'a> {
    /// Borrow a run of bytes.
    #[must_use]
    #[inline]
    pub const fn from_bytes(bytes: &'a [u8]) -> Self {
        Self(Cow::Borrowed(bytes))
    }

    /// Take ownership of a run of bytes.
    #[must_use]
    #[inline]
    pub const fn from_vec(bytes: Vec<u8>) -> Self {
        Self(Cow::Owned(bytes))
    }

    /// The bytes, exactly as they appeared in the file.
    #[must_use]
    #[inline]
    pub fn as_bytes(&self) -> &[u8] {
        &self.0
    }

    /// Length in bytes.
    #[must_use]
    #[inline]
    pub fn len(&self) -> usize {
        self.0.len()
    }

    /// Whether the field is empty. Empty is the default for every string field, so the writer elides it.
    #[must_use]
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Detach from the input buffer.
    #[must_use]
    pub fn into_owned(self) -> DbStr<'static> {
        DbStr(Cow::Owned(self.0.into_owned()))
    }

    /// Interpret as UTF-8, if it happens to be valid.
    ///
    /// Returns `None` otherwise, including for most non-English games. Meant for incidentally-ASCII
    /// values like a filename or identifier; it is not an encoding layer.
    #[must_use]
    #[inline]
    pub fn as_utf8(&self) -> Option<&str> {
        core::str::from_utf8(&self.0).ok()
    }
}

impl<'a> From<&'a [u8]> for DbStr<'a> {
    #[inline]
    fn from(bytes: &'a [u8]) -> Self {
        Self::from_bytes(bytes)
    }
}

/// Enumerate a struct's own string fields, by name.
///
/// Translation tools need to ask "what text does this actor hold, and what is each piece called",
/// and doing it by hand means naming all 127 fields of `Terms`.
///
/// One struct's own string fields, no recursion: nesting is already reachable through typed access.
pub trait Strings<'a> {
    /// Call `f` once per string field, with the field's name and value.
    fn visit_strings(&self, f: &mut dyn FnMut(&'static str, &DbStr<'a>));
}

/// A run of booleans stored one byte per element.
///
/// The wire form is one byte per boolean. Only the separate flag bundles are bit-packed.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct BitArray<'a>(Cow<'a, [u8]>);

impl<'a> BitArray<'a> {
    /// Borrow the raw bytes.
    #[must_use]
    #[inline]
    pub const fn from_bytes(bytes: &'a [u8]) -> Self {
        Self(Cow::Borrowed(bytes))
    }

    /// Take ownership of the raw bytes, one per boolean.
    #[must_use]
    #[inline]
    pub const fn from_vec(bytes: Vec<u8>) -> Self {
        Self(Cow::Owned(bytes))
    }

    /// Number of booleans.
    #[must_use]
    #[inline]
    pub fn len(&self) -> usize {
        self.0.len()
    }

    /// Whether there are no booleans.
    #[must_use]
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// The boolean at `index`, or `None` if out of range.
    #[must_use]
    #[inline]
    pub fn get(&self, index: usize) -> Option<bool> {
        self.0.get(index).map(|&b| b != 0)
    }

    /// Iterate the booleans.
    pub fn iter(&self) -> impl Iterator<Item = bool> + '_ {
        self.0.iter().map(|&b| b != 0)
    }

    /// The underlying bytes.
    #[must_use]
    #[inline]
    pub fn as_bytes(&self) -> &[u8] {
        &self.0
    }

    /// Detach from the input buffer.
    #[must_use]
    pub fn into_owned(self) -> BitArray<'static> {
        BitArray(Cow::Owned(self.0.into_owned()))
    }
}

/// A field that can be read from a chunk payload and written back.
pub trait LcfField<'a>: Sized {
    /// Decode from a chunk payload sliced to exactly this field's bytes.
    ///
    /// `owner` and `id` are only used to locate diagnostics.
    fn read(data: &'a [u8], ctx: &mut Ctx<'_>, owner: &'static str, id: u32) -> Self;

    /// The value this field holds when its chunk is absent and the schema gives no explicit
    /// default.
    ///
    /// The writer elides fields equal to their default, so getting it wrong changes the emitted
    /// bytes, not just the observed value.
    fn field_default(engine: Engine) -> Self;

    /// Encoded length in bytes, which the two-pass writer emits as the chunk's length prefix.
    fn lcf_size(&self, engine: Engine) -> u32;

    /// Whether `self` differs from `other` in its written form; the writer elides a field equal to
    /// its default. Plain `!=`, except floats compare by bits: `-0.0 == 0.0`, so `!=` would drop a
    /// stored `-0.0` and break the round trip.
    // shortcut: nested structs inherit this default `PartialEq` comparison, so a `-0.0` inside a
    // nested struct (such as `SaveTitle::timestamp`) is treated as equal to `0.0` and elided.
    #[inline]
    fn lcf_differs(&self, other: &Self) -> bool
    where
        Self: PartialEq,
    {
        self != other
    }

    /// Number of elements, for array-like fields.
    ///
    /// Used only by companion `count`/`size` chunks and their elision test. Scalar fields have no
    /// companion, so `0` is never observed for them.
    #[inline]
    fn element_count(&self) -> u32 {
        0
    }

    /// Heap bytes this value owns itself, which is what a schema default costs each list element.
    #[inline]
    fn heap_bytes(&self) -> usize {
        0
    }

    /// Append the encoded payload.
    ///
    /// # Errors
    ///
    /// Propagates the sink's error. Infallible for `Vec<u8>`.
    fn write<S: Sink>(&self, sink: &mut S, engine: Engine) -> Result<(), S::Error>;
}

/// Report that bytes were left after a field, list or file root.
#[inline]
pub(crate) fn check_consumed(cur: &Cursor<'_>, ctx: &mut Ctx<'_>, owner: &'static str, id: u32) {
    if !cur.is_empty() {
        ctx.report(owner, id, cur.offset(), DiagKind::TrailingBytes);
    }
}

impl<'a> LcfField<'a> for i32 {
    #[inline]
    fn field_default(_engine: Engine) -> Self {
        0
    }

    #[inline]
    fn read(data: &'a [u8], ctx: &mut Ctx<'_>, owner: &'static str, id: u32) -> Self {
        let mut cur = Cursor::with_base(data, ctx.base());
        let value = cur.varint_lenient(ctx, owner, id);
        check_consumed(&cur, ctx, owner, id);
        value
    }

    #[inline]
    fn lcf_size(&self, _engine: Engine) -> u32 {
        wire::varint_len(*self as u32)
    }

    #[inline]
    fn write<S: Sink>(&self, sink: &mut S, _engine: Engine) -> Result<(), S::Error> {
        wire::write_varint(sink, *self as u32)
    }
}

impl<'a> LcfField<'a> for bool {
    #[inline]
    fn field_default(_engine: Engine) -> Self {
        false
    }

    #[inline]
    fn read(data: &'a [u8], ctx: &mut Ctx<'_>, owner: &'static str, id: u32) -> Self {
        let value = <i32 as LcfField>::read(data, ctx, owner, id);
        // Saved as `0` or `1`.
        if value & !1 != 0 {
            ctx.report(owner, id, ctx.base(), DiagKind::LossyValue);
        }
        value > 0
    }

    #[inline]
    fn lcf_size(&self, _engine: Engine) -> u32 {
        1
    }

    #[inline]
    fn write<S: Sink>(&self, sink: &mut S, _engine: Engine) -> Result<(), S::Error> {
        sink.write(&[u8::from(*self)])
    }
}

/// Generate a codec for a fixed-width little-endian primitive.
macro_rules! impl_fixed_field {
    ($ty:ty, $size:literal, $read:ident) => {
        impl<'a> LcfField<'a> for $ty {
            #[inline]
            fn field_default(_engine: Engine) -> Self {
                <$ty>::default()
            }

            #[inline]
            fn read(data: &'a [u8], ctx: &mut Ctx<'_>, owner: &'static str, id: u32) -> Self {
                let mut cur = Cursor::with_base(data, ctx.base());
                match cur.$read() {
                    Some(value) => {
                        check_consumed(&cur, ctx, owner, id);
                        value
                    }
                    None => {
                        ctx.report(owner, id, cur.offset(), DiagKind::ShortChunk);
                        Self::default()
                    }
                }
            }

            #[inline]
            fn lcf_size(&self, _engine: Engine) -> u32 {
                $size
            }

            #[inline]
            fn lcf_differs(&self, other: &Self) -> bool {
                self.to_le_bytes() != other.to_le_bytes()
            }

            #[inline]
            fn write<S: Sink>(&self, sink: &mut S, _engine: Engine) -> Result<(), S::Error> {
                sink.write(&self.to_le_bytes())
            }
        }
    };
}

impl_fixed_field!(i16, 2, i16_le);
impl_fixed_field!(u32, 4, u32_le);
impl_fixed_field!(f64, 8, f64_le);

impl<'a> LcfField<'a> for u8 {
    #[inline]
    fn field_default(_engine: Engine) -> Self {
        0
    }

    #[inline]
    fn read(data: &'a [u8], ctx: &mut Ctx<'_>, owner: &'static str, id: u32) -> Self {
        let mut cur = Cursor::with_base(data, ctx.base());
        if let Some(byte) = cur.u8() {
            check_consumed(&cur, ctx, owner, id);
            byte
        } else {
            ctx.report(owner, id, cur.offset(), DiagKind::ShortChunk);
            0
        }
    }

    #[inline]
    fn lcf_size(&self, _engine: Engine) -> u32 {
        1
    }

    #[inline]
    fn write<S: Sink>(&self, sink: &mut S, _engine: Engine) -> Result<(), S::Error> {
        sink.write(&[*self])
    }
}

impl<'a> LcfField<'a> for i8 {
    #[inline]
    fn field_default(_engine: Engine) -> Self {
        0
    }

    #[inline]
    fn read(data: &'a [u8], ctx: &mut Ctx<'_>, owner: &'static str, id: u32) -> Self {
        <u8 as LcfField>::read(data, ctx, owner, id) as Self
    }

    #[inline]
    fn lcf_size(&self, _engine: Engine) -> u32 {
        1
    }

    #[inline]
    fn write<S: Sink>(&self, sink: &mut S, _engine: Engine) -> Result<(), S::Error> {
        sink.write(&[*self as u8])
    }
}

impl<'a> LcfField<'a> for DbStr<'a> {
    #[inline]
    fn field_default(_engine: Engine) -> Self {
        Self::from_bytes(&[])
    }

    #[inline]
    fn read(data: &'a [u8], _ctx: &mut Ctx<'_>, _owner: &'static str, _id: u32) -> Self {
        // The chunk length *is* the string length; there is no inner prefix. Zero-copy.
        Self::from_bytes(data)
    }

    #[inline]
    fn lcf_size(&self, _engine: Engine) -> u32 {
        self.0.len() as u32
    }

    #[inline]
    fn element_count(&self) -> u32 {
        self.0.len() as u32
    }

    #[inline]
    fn write<S: Sink>(&self, sink: &mut S, _engine: Engine) -> Result<(), S::Error> {
        sink.write(&self.0)
    }
}

impl<'a> LcfField<'a> for BitArray<'a> {
    #[inline]
    fn field_default(_engine: Engine) -> Self {
        Self::from_bytes(&[])
    }

    #[inline]
    fn read(data: &'a [u8], _ctx: &mut Ctx<'_>, _owner: &'static str, _id: u32) -> Self {
        Self::from_bytes(data)
    }

    #[inline]
    fn lcf_size(&self, _engine: Engine) -> u32 {
        self.0.len() as u32
    }

    #[inline]
    fn element_count(&self) -> u32 {
        self.0.len() as u32
    }

    #[inline]
    fn write<S: Sink>(&self, sink: &mut S, _engine: Engine) -> Result<(), S::Error> {
        sink.write(&self.0)
    }
}

/// A primitive that appears inside a raw packed array.
///
/// Packed arrays have no element count: count is chunk length divided by element size. A payload
/// that is not a whole multiple is truncated and reported as [`DiagKind::RaggedArray`].
pub trait PackedPrim: Sized + Copy {
    /// Bytes per element on the wire.
    const SIZE: usize;
    /// Decode one element from exactly `SIZE` bytes.
    fn decode(bytes: &[u8]) -> Self;
    /// Encode one element.
    fn encode(self, out: &mut [u8; 8]) -> usize;
}

impl PackedPrim for u8 {
    const SIZE: usize = 1;
    #[inline]
    fn decode(bytes: &[u8]) -> Self {
        bytes[0]
    }
    #[inline]
    fn encode(self, out: &mut [u8; 8]) -> usize {
        out[0] = self;
        1
    }
}

/// Generate a `PackedPrim` for a multi-byte integer, stored little-endian.
macro_rules! impl_packed_prim {
    ($($ty:ty),*) => {$(
        impl PackedPrim for $ty {
            const SIZE: usize = size_of::<$ty>();
            #[inline]
            fn decode(bytes: &[u8]) -> Self {
                let mut raw = [0; size_of::<$ty>()];
                raw.copy_from_slice(&bytes[..size_of::<$ty>()]);
                Self::from_le_bytes(raw)
            }
            #[inline]
            fn encode(self, out: &mut [u8; 8]) -> usize {
                out[..size_of::<$ty>()].copy_from_slice(&self.to_le_bytes());
                size_of::<$ty>()
            }
        }
    )*};
}

impl_packed_prim!(i16, i32, u32);

/// A raw packed array of a fixed-width primitive.
///
/// A newtype, not a bare `Vec<T>`, so it cannot collide with the indexed struct list codec:
/// `Vec<i16>` and `Vec<Learning>` are both `Vec`s to the type system but different wire formats.
/// The type keeps the schema honest about which one a field is.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Packed<T>(pub Vec<T>);

impl<T> core::ops::Deref for Packed<T> {
    type Target = Vec<T>;
    #[inline]
    fn deref(&self) -> &Vec<T> {
        &self.0
    }
}

impl<'a, T: PackedPrim> LcfField<'a> for Packed<T> {
    #[inline]
    fn field_default(_engine: Engine) -> Self {
        Self(Vec::new())
    }

    fn read(data: &'a [u8], ctx: &mut Ctx<'_>, owner: &'static str, id: u32) -> Self {
        if data.len() % T::SIZE != 0 {
            ctx.report(owner, id, ctx.base(), DiagKind::RaggedArray);
        }
        Self(data.chunks_exact(T::SIZE).map(T::decode).collect())
    }

    #[inline]
    fn lcf_size(&self, _engine: Engine) -> u32 {
        (self.0.len() * T::SIZE) as u32
    }

    #[inline]
    fn element_count(&self) -> u32 {
        self.0.len() as u32
    }

    #[inline]
    fn heap_bytes(&self) -> usize {
        size_of_val(self.0.as_slice())
    }

    fn write<S: Sink>(&self, sink: &mut S, _engine: Engine) -> Result<(), S::Error> {
        // Batched so the sink sees one call per 512 bytes, not one per element.
        let mut buf = [0u8; 520];
        let mut len = 0;
        for &value in &self.0 {
            let mut one = [0u8; 8];
            let n = value.encode(&mut one);
            buf[len..len + n].copy_from_slice(&one[..n]);
            len += n;
            if len >= 512 {
                sink.write(&buf[..len])?;
                len = 0;
            }
        }
        if len > 0 {
            sink.write(&buf[..len])?;
        }
        Ok(())
    }
}

/// Default value for a schema field, allowing borrowed static slices to stand in for `Packed<T>`
/// without allocating during `body_size`, `write_body`, or `default_heap_bytes`.
#[doc(hidden)]
pub trait FieldDefault<'a, T: LcfField<'a>> {
    fn into_field(self) -> T;
    fn differs_from(&self, value: &T) -> bool
    where
        T: PartialEq;
    fn count_differs(&self, value: &T) -> bool;
    fn heap_bytes(&self) -> usize;
}

impl<'a, T: LcfField<'a>> FieldDefault<'a, T> for T {
    #[inline]
    fn into_field(self) -> T {
        self
    }

    #[inline]
    fn differs_from(&self, value: &T) -> bool
    where
        T: PartialEq,
    {
        value.lcf_differs(self)
    }

    #[inline]
    fn count_differs(&self, value: &T) -> bool {
        value.element_count() != self.element_count()
    }

    #[inline]
    fn heap_bytes(&self) -> usize {
        LcfField::heap_bytes(self)
    }
}

impl<T: PackedPrim + PartialEq> FieldDefault<'_, Packed<T>> for &'static [T] {
    #[inline]
    fn into_field(self) -> Packed<T> {
        Packed(self.to_vec())
    }

    #[inline]
    fn differs_from(&self, value: &Packed<T>) -> bool {
        value.0.as_slice() != *self
    }

    #[inline]
    fn count_differs(&self, value: &Packed<T>) -> bool {
        value.element_count() != self.len() as u32
    }

    #[inline]
    fn heap_bytes(&self) -> usize {
        size_of_val(*self)
    }
}

/// A struct serialised as a chunk stream.
///
/// Implemented by the schema macro for every one of the format's chunked structs.
pub trait LcfStruct<'a>: Sized {
    /// Name used to locate diagnostics, e.g. `"Actor"`.
    const NAME: &'static str;

    /// The value every field holds before any chunk is read.
    ///
    /// No schema default depends on the engine (see the [schema docs](crate::schema)); it is only
    /// passed on to [`LcfField::field_default`]. Replaces `StructDefault<S>::make(bool)`.
    fn defaults(engine: Engine) -> Self;

    /// Heap bytes [`defaults`](LcfStruct::defaults) allocates. A list charges it per element to the struct budget.
    #[must_use]
    #[inline]
    fn default_heap_bytes(_engine: Engine) -> usize {
        0
    }

    /// Apply one chunk.
    ///
    /// Returns the id of the field that consumed it: the chunk's own id, or for a companion
    /// size/count chunk, its sibling's. `None` means unclaimed; [`read_stream`](LcfStruct::read_stream)
    /// keeps it verbatim as an [`UnknownChunk`] anchored to the last recognised field.
    fn apply_chunk(&mut self, id: u32, data: &'a [u8], ctx: &mut Ctx<'_>) -> Option<u32>;

    /// The chunks no field claimed, kept so they can be written back.
    fn unknown_chunks(&self) -> &UnknownChunks;

    /// The chunks no field claimed, mutably.
    fn unknown_chunks_mut(&mut self) -> &mut UnknownChunks;

    /// Encoded length of the struct's body, excluding any terminating zero.
    ///
    /// This default counts what [`write_body`](LcfStruct::write_body) emits. The schema macro overrides it with
    /// its own sizing, which avoids re-walking nested structs, so the two must change together.
    fn body_size(&self, engine: Engine) -> u32 {
        let mut counter = crate::sink::CountSink::new();
        // `CountSink::Error` is `Infallible`, so this cannot fail.
        let _ = self.write_body(&mut counter, engine);
        counter.len() as u32
    }

    /// Append the struct's body, excluding any terminating zero.
    ///
    /// # Errors
    ///
    /// Propagates the sink's error.
    fn write_body<S: Sink>(&self, sink: &mut S, engine: Engine) -> Result<(), S::Error>;

    /// Read a whole struct from a chunk stream.
    fn read_stream(chunks: &mut ChunkIter<'a>, ctx: &mut Ctx<'_>) -> Self {
        let mut obj = Self::defaults(ctx.engine);
        if ctx.should_abort() {
            return obj;
        }
        // See `UnknownChunk::anchor`: 0 terminates a chunk stream, so it is free to mean "no
        // recognised chunk has been seen yet".
        let mut anchor = 0u32;
        // Which field chunks have been read. Built-in schema ids are below 256 (stack bitset);
        // custom `lcf_struct!` definitions can use larger ids and fall back to `seen_high`.
        let prev_base = ctx.base();
        let mut seen = [0u64; 4];
        let mut seen_high: Option<Vec<u32>> = None;
        let mut dropped_unknown = false;
        while let Some(chunk) = chunks.next(ctx, Self::NAME) {
            ctx.set_base(chunk.offset);
            match obj.apply_chunk(chunk.id, chunk.data, ctx) {
                Some(field_id) => {
                    anchor = field_id;
                    if let Some(word) = seen.get_mut((chunk.id / 64) as usize) {
                        let bit = 1u64 << (chunk.id % 64);
                        if *word & bit != 0 {
                            ctx.report(Self::NAME, chunk.id, chunk.offset, DiagKind::DuplicateChunk);
                        }
                        *word |= bit;
                    } else {
                        let high = seen_high.get_or_insert_with(Vec::new);
                        if high.contains(&chunk.id) {
                            ctx.report(Self::NAME, chunk.id, chunk.offset, DiagKind::DuplicateChunk);
                        } else {
                            high.push(chunk.id);
                        }
                    }
                }
                None if ctx.take_struct_bytes(size_of::<UnknownChunk>() as u64) => {
                    // Still a diagnostic - the chunk is preserved, not understood.
                    ctx.report(Self::NAME, chunk.id, chunk.offset, DiagKind::UnknownChunk);
                    obj.unknown_chunks_mut().0.push(UnknownChunk {
                        data: chunk.data.to_vec(),
                        id: chunk.id,
                        anchor,
                    });
                }
                // Dropped. Reported once per struct, so a sink cannot grow with the chunks either.
                None => {
                    if !dropped_unknown {
                        ctx.report(Self::NAME, chunk.id, chunk.offset, DiagKind::EntryBudgetExhausted);
                        dropped_unknown = true;
                    }
                }
            }
            if ctx.should_abort() {
                break;
            }
        }
        ctx.set_base(prev_base);
        obj
    }
}

/// Any chunked struct is also a field: a nested struct's payload is just another chunk stream.
impl<'a, T: LcfStruct<'a>> LcfField<'a> for T {
    #[inline]
    fn field_default(engine: Engine) -> Self {
        T::defaults(engine)
    }

    #[inline]
    fn read(data: &'a [u8], ctx: &mut Ctx<'_>, owner: &'static str, id: u32) -> Self {
        let mut chunks = ChunkIter::new(data, ctx.base());
        let out = T::read_stream(&mut chunks, ctx);
        chunks.check_terminated(ctx, owner, id);
        check_consumed(chunks.cursor(), ctx, owner, id);
        out
    }

    #[inline]
    fn lcf_size(&self, engine: Engine) -> u32 {
        // +1 for the terminating zero id, which nested structs always carry.
        self.body_size(engine) + 1
    }

    #[inline]
    fn write<S: Sink>(&self, sink: &mut S, engine: Engine) -> Result<(), S::Error> {
        self.write_body(sink, engine)?;
        sink.write(&[0])
    }

    #[inline]
    fn heap_bytes(&self) -> usize {
        T::default_heap_bytes(Engine::R2K3)
    }
}

// Tests live in `tests/field.rs`: `LcfField`, `DbStr`, `BitArray` and `Packed` are all `pub`, so
// black-box tests reach everything here.

/// A chunked struct that carries a leading id.
pub trait LcfIndexed<'a>: LcfStruct<'a> {
    /// The element's id, as stored ahead of its chunk stream.
    fn id(&self) -> i32;
    /// Set the element's id.
    fn set_id(&mut self, id: i32);
}

/// What one list element costs the struct budget.
#[inline]
fn element_cost<'a, T: LcfStruct<'a>>(engine: Engine) -> usize {
    size_of::<T>() + T::default_heap_bytes(engine)
}

/// How many elements of `elem_size` bytes the load's struct budget still pays for.
#[inline]
fn affordable(ctx: &Ctx<'_>, elem_size: usize) -> usize {
    // `elem_size` is at least one byte: every list element type holds an `unknown_chunks` vector.
    // The quotient is at most `STRUCT_BUDGET`, which fits any `usize`.
    (ctx.struct_bytes_left() / elem_size.max(1) as u64) as usize
}

/// A list of indexed structs: `varint(count)`, then per element `varint(id)` and a chunk stream.
///
/// A newtype rather than a bare `Vec<T>` for the same reason as [`Packed`]: `Vec<i16>` and
/// `Vec<Learning>` are indistinguishable to the type system but are completely different wire
/// formats, so the schema states which one it means.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct List<T>(pub Vec<T>);

impl<T> core::ops::Deref for List<T> {
    type Target = Vec<T>;
    #[inline]
    fn deref(&self) -> &Vec<T> {
        &self.0
    }
}

impl<T> core::ops::DerefMut for List<T> {
    #[inline]
    fn deref_mut(&mut self) -> &mut Vec<T> {
        &mut self.0
    }
}

impl<'a, T: LcfIndexed<'a>> List<T> {
    /// Reads a list from a shared cursor, leaving it after the last element. `TreeMap` embeds a
    /// `MapInfo` list straight in the file stream, not in a length-prefixed chunk, so the caller
    /// must keep reading from the same position.
    pub fn read_inline(cur: &mut Cursor<'a>, ctx: &mut Ctx<'_>, owner: &'static str, id: u32) -> Self {
        let count = cur.count(ctx, owner, id);
        let cost = element_cost::<T>(ctx.engine);

        // The count is attacker-controlled, so it must not reach `with_capacity` unchecked. Each
        // element costs at least two bytes on the wire (an id and a terminator), which bounds how
        // many can possibly be present, and the load's struct budget bounds the upfront capacity.
        let max_possible = count.min(cur.remaining_len() / 2 + 1);
        let mut out = Vec::with_capacity(max_possible.min(affordable(ctx, cost)));

        for _ in 0..max_possible {
            if cur.is_empty() {
                ctx.report(owner, id, cur.offset(), DiagKind::ShortChunk);
                break;
            }
            if !ctx.take_struct_bytes(cost as u64) {
                ctx.report(owner, id, cur.offset(), DiagKind::EntryBudgetExhausted);
                break;
            }
            let elem_id = cur.varint_lenient(ctx, owner, id);
            let mut chunks = ChunkIter::from_cursor(cur.clone());
            let mut elem = T::read_stream(&mut chunks, ctx);
            chunks.check_terminated(ctx, owner, id);
            elem.set_id(elem_id);
            *cur = chunks.into_cursor();
            out.push(elem);
            if ctx.should_abort() {
                break;
            }
        }

        // The clamp above left out declared elements that cannot be present. An early break reported itself.
        if out.len() == max_possible && max_possible < count {
            ctx.report(owner, id, cur.offset(), DiagKind::ShortChunk);
        }
        out.shrink_to_fit();

        Self(out)
    }
}

impl<'a, T: LcfIndexed<'a>> LcfField<'a> for List<T> {
    #[inline]
    fn field_default(_engine: Engine) -> Self {
        Self(Vec::new())
    }

    #[inline]
    fn read(data: &'a [u8], ctx: &mut Ctx<'_>, owner: &'static str, id: u32) -> Self {
        let mut cur = Cursor::with_base(data, ctx.base());
        let declared = cur.clone().varint().map_or(0, |v| v.value as i32);
        let out = Self::read_inline(&mut cur, ctx, owner, id);
        // A list cut short, or a negative count, has already reported why.
        if declared >= 0 && out.len() as i64 >= i64::from(declared) {
            check_consumed(&cur, ctx, owner, id);
        }
        out
    }

    #[inline]
    fn element_count(&self) -> u32 {
        self.0.len() as u32
    }

    fn lcf_size(&self, engine: Engine) -> u32 {
        let mut total = wire::varint_len(self.0.len() as u32);
        for elem in &self.0 {
            // id + body + terminating zero
            total += wire::varint_len(elem.id() as u32) + elem.body_size(engine) + 1;
        }
        total
    }

    fn write<S: Sink>(&self, sink: &mut S, engine: Engine) -> Result<(), S::Error> {
        wire::write_varint(sink, self.0.len() as u32)?;
        for elem in &self.0 {
            wire::write_varint(sink, elem.id() as u32)?;
            elem.write_body(sink, engine)?;
            sink.write(&[0])?;
        }
        Ok(())
    }
}

/// A list of structs that carry **no** id: `varint(count)` then bare chunk streams.
///
/// liblcf picks this over [`List`] with a SFINAE probe for an `ID` member (`IDChecker<T>`,
/// `src/reader_struct.h:539`). Exactly one schema type needs it, `SaveEasyRpgText` (an EasyRPG
/// extension). Getting it wrong would shift every element by one compressed integer, so it is a
/// distinct type, not a runtime flag.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct UnindexedList<T>(pub Vec<T>);

impl<T> core::ops::Deref for UnindexedList<T> {
    type Target = Vec<T>;
    #[inline]
    fn deref(&self) -> &Vec<T> {
        &self.0
    }
}

impl<T> core::ops::DerefMut for UnindexedList<T> {
    #[inline]
    fn deref_mut(&mut self) -> &mut Vec<T> {
        &mut self.0
    }
}

impl<'a, T: LcfStruct<'a>> LcfField<'a> for UnindexedList<T> {
    #[inline]
    fn field_default(_engine: Engine) -> Self {
        Self(Vec::new())
    }

    fn read(data: &'a [u8], ctx: &mut Ctx<'_>, owner: &'static str, id: u32) -> Self {
        let mut cur = Cursor::with_base(data, ctx.base());
        let negative = cur.clone().varint().is_some_and(|v| (v.value as i32) < 0);
        let count = cur.count(ctx, owner, id);
        let cost = element_cost::<T>(ctx.engine);

        // The count is attacker-controlled; each element costs at least one byte (a terminator),
        // which bounds how many can actually be present, and the load's struct budget bounds the
        // upfront capacity.
        let max_possible = count.min(cur.remaining_len() + 1);
        let mut out = Vec::with_capacity(max_possible.min(affordable(ctx, cost)));

        for _ in 0..max_possible {
            if cur.is_empty() {
                ctx.report(owner, id, cur.offset(), DiagKind::ShortChunk);
                break;
            }
            if !ctx.take_struct_bytes(cost as u64) {
                ctx.report(owner, id, cur.offset(), DiagKind::EntryBudgetExhausted);
                break;
            }
            let mut chunks = ChunkIter::from_cursor(cur);
            out.push(T::read_stream(&mut chunks, ctx));
            chunks.check_terminated(ctx, owner, id);
            cur = chunks.into_cursor();
            if ctx.should_abort() {
                break;
            }
        }

        // A list cut short, or a negative count, has already reported why.
        if !negative && out.len() >= count {
            check_consumed(&cur, ctx, owner, id);
        }
        out.shrink_to_fit();

        Self(out)
    }

    fn lcf_size(&self, engine: Engine) -> u32 {
        let mut total = wire::varint_len(self.0.len() as u32);
        for elem in &self.0 {
            total += elem.body_size(engine) + 1;
        }
        total
    }

    fn write<S: Sink>(&self, sink: &mut S, engine: Engine) -> Result<(), S::Error> {
        wire::write_varint(sink, self.0.len() as u32)?;
        for elem in &self.0 {
            elem.write_body(sink, engine)?;
            sink.write(&[0])?;
        }
        Ok(())
    }

    #[inline]
    fn element_count(&self) -> u32 {
        self.0.len() as u32
    }
}

/// A chunk whose id no field of the owning struct claims.
///
/// RPG Maker's forward-compatibility story is "write chunks the reader may not know". Files in the
/// wild carry ids this schema lacks (a later `RPG_RT` build, an EasyRPG extension, a third-party
/// editor). Dropping them would make load/save lossy for the files we understand least, so they
/// are kept verbatim and written back.
///
/// The payload is raw bytes: with no schema entry there is nothing to say whether it is an
/// integer, a string, or a nested chunk stream, since LCF chunks carry no type tag (see the
/// [schema docs](crate::schema)).
///
/// **Owns its bytes**, unlike the other field kinds. Twenty-odd schema structs borrow nothing and
/// carry no lifetime parameter; adding one just for unknown chunks would be a far larger break than
/// a copy on a path that is empty for well-formed files.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Deserialize, serde::Serialize))]
pub struct UnknownChunk {
    /// The payload, exactly as it appeared. Never interpreted.
    pub data: Vec<u8>,
    /// The chunk id, as read. Never `0`, which would end the stream; deserializing rejects it.
    #[cfg_attr(feature = "serde", serde(deserialize_with = "crate::serde::nonzero_id"))]
    pub id: u32,
    /// Id of the last *recognised* field seen before this chunk, or `0` if it came before any.
    ///
    /// Puts the chunk back where it was found. Anchoring beats sorting by id: the schema's
    /// declaration order is liblcf's emission order, which is not ascending in seven structs
    /// (`Enemy`, `SaveSystem`, `SavePicture`, ...), so sorting would move unknown chunks across
    /// known ones.
    ///
    /// `0` means "before everything": a zero id terminates a chunk stream, so it is never a field's id.
    /// A value matching no field puts the chunk last.
    pub anchor: u32,
}

/// The unrecognised chunks of one struct, in the order they were read.
///
/// Empty for a well-formed file this schema fully covers - the common case, where it costs one
/// `Vec` header per struct and no allocation at all.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Deserialize, serde::Serialize))]
#[cfg_attr(feature = "serde", serde(transparent))]
pub struct UnknownChunks(pub Vec<UnknownChunk>);

impl UnknownChunks {
    /// An empty set. Allocates nothing.
    #[must_use]
    #[inline]
    pub const fn new() -> Self {
        Self(Vec::new())
    }

    /// Whether the struct had no unrecognised chunks.
    #[must_use]
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// How many were kept.
    #[must_use]
    #[inline]
    pub fn len(&self) -> usize {
        self.0.len()
    }

    /// Encoded byte length of every unknown chunk, header and payload.
    #[must_use]
    pub fn total_size(&self) -> u32 {
        self.0
            .iter()
            .filter(|chunk| chunk.id != 0)
            .map(|chunk| {
                let len = chunk.data.len() as u32;
                wire::varint_len(chunk.id) + wire::varint_len(len) + len
            })
            .sum()
    }

    /// Groups chunks by field slot for `O(N)` emission when there are many unknown chunks.
    #[doc(hidden)]
    #[must_use]
    pub fn plan_write(&self, fields: &[u32]) -> Option<UnknownWritePlan> {
        if self.0.len() <= 64 {
            return None;
        }
        let buckets = fields.len() + 2;
        let mut counts = alloc::vec![0usize; buckets];
        let slot_of = |anchor: u32| -> usize {
            if anchor == 0 {
                return 0;
            }
            fields
                .iter()
                .position(|&f| f == anchor)
                .map_or(fields.len() + 1, |i| i + 1)
        };
        for chunk in &self.0 {
            counts[slot_of(chunk.anchor)] += 1;
        }
        let mut offsets = alloc::vec![0usize; buckets + 1];
        for i in 0..buckets {
            offsets[i + 1] = offsets[i] + counts[i];
        }
        let mut cursor = offsets[..buckets].to_vec();
        let mut order = alloc::vec![0u32; self.0.len()];
        for (idx, chunk) in self.0.iter().enumerate() {
            let slot = slot_of(chunk.anchor);
            order[cursor[slot]] = idx as u32;
            cursor[slot] += 1;
        }
        Some(UnknownWritePlan { order, offsets })
    }

    /// Write back every chunk anchored to `anchor`, header and payload, in read order.
    ///
    /// Called once per field, so the empty-case early-out keeps files without unknown chunks to one
    /// predictable branch per field. The length prefix is recomputed from the payload, so an edited
    /// `data` still emits a consistent chunk.
    ///
    /// # Errors
    ///
    /// Propagates the sink's error.
    pub fn write_anchored<S: Sink>(&self, sink: &mut S, anchor: u32) -> Result<(), S::Error> {
        self.write_where(sink, |at| at == anchor)
    }

    /// Write every chunk anchored to none of `fields`, which only an edited value can hold. The
    /// struct writes them last rather than losing them.
    ///
    /// # Errors
    ///
    /// Propagates the sink's error.
    pub fn write_unmatched<S: Sink>(&self, sink: &mut S, fields: &[u32]) -> Result<(), S::Error> {
        self.write_where(sink, |at| at != 0 && !fields.contains(&at))
    }

    fn write_where<S: Sink>(&self, sink: &mut S, keep: impl Fn(u32) -> bool) -> Result<(), S::Error> {
        if self.0.is_empty() {
            return Ok(());
        }
        for chunk in self.0.iter().filter(|chunk| chunk.id != 0 && keep(chunk.anchor)) {
            wire::write_varint(sink, chunk.id)?;
            wire::write_varint(sink, chunk.data.len() as u32)?;
            sink.write(&chunk.data)?;
        }
        Ok(())
    }
}

impl core::ops::Deref for UnknownChunks {
    type Target = Vec<UnknownChunk>;
    #[inline]
    fn deref(&self) -> &Vec<UnknownChunk> {
        &self.0
    }
}

impl core::ops::DerefMut for UnknownChunks {
    #[inline]
    fn deref_mut(&mut self) -> &mut Vec<UnknownChunk> {
        &mut self.0
    }
}

/// Pre-bucketed chunk indices for `O(N)` `write_body` when a struct has many unknown chunks.
#[doc(hidden)]
pub struct UnknownWritePlan {
    order: Vec<u32>,
    offsets: Vec<usize>,
}

impl UnknownWritePlan {
    /// Write every chunk assigned to `slot` in read order.
    ///
    /// # Errors
    ///
    /// Propagates the sink's error.
    pub fn write_slot<S: Sink>(&self, sink: &mut S, chunks: &UnknownChunks, slot: usize) -> Result<(), S::Error> {
        let start = self.offsets[slot];
        let end = self.offsets[slot + 1];
        for &idx in &self.order[start..end] {
            let chunk = &chunks.0[idx as usize];
            if chunk.id == 0 {
                continue;
            }
            wire::write_varint(sink, chunk.id)?;
            wire::write_varint(sink, chunk.data.len() as u32)?;
            sink.write(&chunk.data)?;
        }
        Ok(())
    }
}
