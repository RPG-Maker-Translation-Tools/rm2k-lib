//! Handle errors that stop a read or write.
//!
//! Loaders return [`ReadError::UnexpectedEof`] for incomplete headers and
//! [`ReadError::Strict`] when strict mode rejects a diagnostic.
//! If [`SliceSink`](crate::sink::SliceSink) returns [`WriteError::BufferFull`],
//! retry with a larger buffer. [`CountSink`](crate::CountSink) can measure the
//! required size before you allocate it.
//!
//! ```
//! use rm2k::{Sink, WriteError, sink::SliceSink};
//!
//! let mut buffer = [0; 2];
//! let mut out = SliceSink::new(&mut buffer);
//! assert_eq!(out.write(b"Hero"), Err(WriteError::BufferFull));
//! ```

use core::fmt;

/// Something went wrong badly enough that parsing could not continue.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ReadError {
    /// The buffer ended in the middle of a value that must be present.
    UnexpectedEof {
        /// File-absolute offset where the input ran out.
        offset: u32,
    },
    /// Strict mode was requested and a recoverable problem was found.
    ///
    /// The payload is deliberately flattened to the diagnostic's own fields so this stays `Copy`.
    Strict(crate::diag::Diagnostic),
}

impl fmt::Display for ReadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnexpectedEof { offset } => write!(f, "unexpected end of input at offset {offset}"),
            Self::Strict(diag) => write!(f, "strict mode: {diag}"),
        }
    }
}

impl core::error::Error for ReadError {}

/// Something went wrong while serialising.
///
/// One variant, unreachable when writing into a `Vec<u8>` (its [`Sink`](crate::sink::Sink) impl
/// uses `Infallible`).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum WriteError {
    /// A fixed-size [`SliceSink`](crate::sink::SliceSink) ran out of room.
    BufferFull,
}

impl fmt::Display for WriteError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("output buffer full")
    }
}

impl core::error::Error for WriteError {}
