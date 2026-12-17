//! Read and write individual compressed LCF integers.
//!
//! [`encode_varint`] fills a buffer and returns the number of bytes written.
//! Pass that portion to [`decode_varint`] to read the value back. If you already
//! have a [`Sink`], [`write_varint`] writes to it directly.
//!
//! ```
//! use rm2k::wire::{MAX_VARINT_LEN, decode_varint, encode_varint};
//!
//! let mut bytes = [0; MAX_VARINT_LEN];
//! let len = encode_varint(300, &mut bytes);
//! let number = decode_varint(&bytes[..len]).unwrap();
//! assert_eq!(number.value, 300);
//! ```

use crate::sink::Sink;

pub const LDB_HEADER: &[u8] = b"LcfDataBase";
pub const LMU_HEADER: &[u8] = b"LcfMapUnit";
pub const LMT_HEADER: &[u8] = b"LcfMapTree";
pub const LSD_HEADER: &[u8] = b"LcfSaveData";

/// Most bytes a 32-bit compressed integer may occupy.
pub const MAX_VARINT_LEN: usize = 5;
/// Most bytes a 64-bit compressed integer may occupy.
pub const MAX_VARINT64_LEN: usize = 10;

/// A decoded compressed integer.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Varint {
    /// The value, already zeroed when `overflow` is set.
    pub value: u32,
    /// Bytes consumed, including the over-long tail when `overflow` is set.
    pub consumed: usize,
    /// The encoding ran past the byte cap; liblcf substitutes `0`.
    pub overflow: bool,
}

/// Generates a decoder. `$guard` is the bit count a value may hold before one more 7-bit group no longer fits.
macro_rules! decoder {
    ($(#[$meta:meta])* $name:ident, $out:ident, $int:ty, $max:expr, $guard:literal) => {
        $(#[$meta])*
        #[must_use]
        pub fn $name(buf: &[u8]) -> Option<$out> {
            let mut value: $int = 0;
            let mut consumed = 0usize;
            let mut overflow = false;

            loop {
                let byte = *buf.get(consumed)?;
                consumed += 1;
                overflow |= (value >> $guard) != 0;
                value = (value << 7) | <$int>::from(byte & 0x7F);
                if byte & 0x80 == 0 {
                    break;
                }
            }

            overflow |= consumed > $max;
            Some($out {
                value: if overflow { 0 } else { value },
                consumed,
                overflow,
            })
        }
    };
}

decoder! {
    /// Decode a 32-bit compressed integer from the front of `buf`.
    ///
    /// Returns `None` when `buf` ends before a terminating byte (high bit clear) is found. liblcf
    /// treats that as `0` at EOF; callers should do the same after recording a diagnostic.
    decode_varint, Varint, u32, MAX_VARINT_LEN, 25
}

/// A decoded 64-bit compressed integer.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Varint64 {
    /// The value, already zeroed when `overflow` is set.
    pub value: u64,
    /// Bytes consumed, including the over-long tail when `overflow` is set.
    pub consumed: usize,
    /// The encoding ran past the byte cap; liblcf substitutes `0`.
    pub overflow: bool,
}

decoder! {
    /// Decode a 64-bit compressed integer from the front of `buf`.
    ///
    /// Same as [`decode_varint`] with a 10-byte cap (`LcfReader::ReadUInt64`,
    /// `src/reader_lcf.cpp:106`). Used only by the sparse string-vector encoding, where a value above
    /// `u32::MAX` is a run-length gap marker, not a length (`src/dbstring_struct.cpp:93`).
    decode_varint64, Varint64, u64, MAX_VARINT64_LEN, 57
}

/// Encoded length in bytes of `value` as a compressed integer.
///
/// Mirrors `LcfReader::IntSize` (`src/reader_lcf.cpp:330`): `ceil(bits / 7)`, minimum 1.
#[must_use]
pub const fn varint_len(value: u32) -> u32 {
    varint64_len(value as u64)
}

/// Encoded length in bytes of `value` as a 64-bit compressed integer.
#[must_use]
pub const fn varint64_len(value: u64) -> u32 {
    (70 - (value | 1).leading_zeros()) / 7
}

/// Generates an encoder emitting 7-bit groups from bit `$top` downwards.
macro_rules! encoder {
    ($(#[$meta:meta])* $name:ident, $int:ty, $max:expr, $top:literal) => {
        $(#[$meta])*
        #[must_use]
        pub const fn $name(value: $int, out: &mut [u8; $max]) -> usize {
            let mut len = 0usize;
            let mut shift: i32 = $top;
            while shift >= 0 {
                if value >= (1 << shift) || shift == 0 {
                    let group = ((value >> shift) & 0x7F) as u8;
                    out[len] = if shift > 0 { group | 0x80 } else { group };
                    len += 1;
                }
                shift -= 7;
            }
            len
        }
    };
}

encoder! {
    /// Encode `value` into `out`, returning how many bytes were written.
    ///
    /// Mirrors `LcfWriter::WriteInt` (`src/writer_lcf.cpp:50`), which emits 7-bit groups from bit 28
    /// downwards - so it never writes more than 5 bytes and silently drops anything above bit 34.
    encode_varint, u32, MAX_VARINT_LEN, 28
}

encoder! {
    /// Encode `value` as a 64-bit compressed integer into `out`, returning bytes written.
    encode_varint64, u64, MAX_VARINT64_LEN, 63
}

/// Write `value` to `sink` as a compressed integer.
///
/// # Errors
/// Propagates the sink's error. Infallible for `Vec<u8>`.
#[inline]
pub fn write_varint<S: Sink>(sink: &mut S, value: u32) -> Result<(), S::Error> {
    let mut buf = [0u8; MAX_VARINT_LEN];
    let len = encode_varint(value, &mut buf);
    sink.write(&buf[..len])
}

/// Write `value` to `sink` as a 64-bit compressed integer.
///
/// # Errors
/// Propagates the sink's error. Infallible for `Vec<u8>`.
#[inline]
pub fn write_varint64<S: Sink>(sink: &mut S, value: u64) -> Result<(), S::Error> {
    let mut buf = [0u8; MAX_VARINT64_LEN];
    let len = encode_varint64(value, &mut buf);
    sink.write(&buf[..len])
}
