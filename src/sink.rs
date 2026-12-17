//! Choose where serialized bytes go.
//!
//! [`SliceSink::new`] wraps a buffer you provide. After a write,
//! [`SliceSink::as_slice`] returns just the bytes used. Here a compressed
//! integer takes two bytes of an eight-byte buffer.
//!
//! ```
//! use rm2k::{sink::SliceSink, wire};
//!
//! let mut buffer = [0; 8];
//! let mut out = SliceSink::new(&mut buffer);
//! wire::write_varint(&mut out, 128).unwrap();
//! assert_eq!(out.as_slice(), &[0x81, 0x00]);
//! ```
//!
//! Other destinations include [`CountSink`] for sizing, `Vec<u8>` and [`ChunkedSink`] with `alloc`, and `IoSink` with `std`.

use crate::error::WriteError;

/// A byte destination.
pub trait Sink {
    /// How a write can fail. [`Infallible`](core::convert::Infallible) when it cannot.
    type Error;

    /// Append `bytes`.
    ///
    /// # Errors
    ///
    /// Implementation-defined; see [`Sink::Error`].
    fn write(&mut self, bytes: &[u8]) -> Result<(), Self::Error>;
}

/// Writes into a fixed caller-supplied buffer. The `no_std` sink.
///
/// Pair it with the `lcf_size` method the schema macro generates to size the buffer exactly.
#[derive(Debug)]
pub struct SliceSink<'a> {
    buf: &'a mut [u8],
    len: usize,
}

impl<'a> SliceSink<'a> {
    /// Wrap a buffer.
    #[must_use]
    pub const fn new(buf: &'a mut [u8]) -> Self {
        Self { buf, len: 0 }
    }

    /// Bytes written so far.
    #[must_use]
    pub const fn len(&self) -> usize {
        self.len
    }

    /// Whether nothing has been written.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// The written prefix.
    #[must_use]
    pub fn as_slice(&self) -> &[u8] {
        &self.buf[..self.len]
    }

    /// Consume the sink and return the written prefix.
    #[must_use]
    pub fn into_slice(self) -> &'a [u8] {
        &self.buf[..self.len]
    }
}

impl Sink for SliceSink<'_> {
    type Error = WriteError;

    #[inline]
    fn write(&mut self, bytes: &[u8]) -> Result<(), WriteError> {
        let end = self.len.checked_add(bytes.len()).ok_or(WriteError::BufferFull)?;
        let dst = self.buf.get_mut(self.len..end).ok_or(WriteError::BufferFull)?;
        dst.copy_from_slice(bytes);
        self.len = end;
        Ok(())
    }
}

/// Counts bytes without storing them.
///
/// Cross-checks the generated `lcf_size` methods: writing into a `CountSink` must match what
/// `lcf_size` predicted, or the two-pass writer emits wrong chunk lengths. Cheap enough to assert
/// on for every fixture in tests.
#[derive(Clone, Copy, Debug, Default)]
pub struct CountSink {
    len: u64,
}

impl CountSink {
    /// A fresh counter.
    #[must_use]
    pub const fn new() -> Self {
        Self { len: 0 }
    }

    /// Bytes that would have been written.
    #[must_use]
    pub const fn len(&self) -> u64 {
        self.len
    }

    /// Whether nothing would have been written.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.len == 0
    }
}

impl Sink for CountSink {
    type Error = core::convert::Infallible;

    #[inline]
    fn write(&mut self, bytes: &[u8]) -> Result<(), Self::Error> {
        self.len += bytes.len() as u64;
        Ok(())
    }
}

#[cfg(feature = "alloc")]
impl Sink for alloc::vec::Vec<u8> {
    type Error = core::convert::Infallible;

    #[inline]
    fn write(&mut self, bytes: &[u8]) -> Result<(), Self::Error> {
        self.extend_from_slice(bytes);
        Ok(())
    }
}

/// Gathers bytes and hands them to a callback in chunks of about [`CHUNK`] bytes, so a costly callback
/// (a C function, a JS call) is not made once per tiny write. Call [`finish`](Self::finish) afterwards.
#[cfg(feature = "alloc")]
#[derive(Debug)]
pub struct ChunkedSink<F> {
    emit: F,
    buf: alloc::vec::Vec<u8>,
}

/// Bytes [`ChunkedSink`] gathers before calling its callback.
#[cfg(feature = "alloc")]
pub const CHUNK: usize = 0x10000;

#[cfg(feature = "alloc")]
impl<E, F: FnMut(&[u8]) -> Result<(), E>> ChunkedSink<F> {
    /// A sink that passes its bytes to `emit`.
    #[must_use]
    pub const fn new(emit: F) -> Self {
        Self {
            emit,
            buf: alloc::vec::Vec::new(),
        }
    }

    /// Passes on whatever is still gathered.
    ///
    /// # Errors
    ///
    /// The callback's error.
    pub fn finish(&mut self) -> Result<(), E> {
        if !self.buf.is_empty() {
            (self.emit)(&self.buf)?;
            self.buf.clear();
        }
        Ok(())
    }
}

#[cfg(feature = "alloc")]
impl<E, F: FnMut(&[u8]) -> Result<(), E>> Sink for ChunkedSink<F> {
    type Error = E;

    fn write(&mut self, bytes: &[u8]) -> Result<(), E> {
        if self.buf.len() + bytes.len() >= CHUNK {
            self.finish()?;
        }
        if bytes.len() >= CHUNK {
            (self.emit)(bytes)
        } else {
            self.buf.extend_from_slice(bytes);
            Ok(())
        }
    }
}

/// Adapts any [`std::io::Write`] into a [`Sink`].
///
/// Saving makes many tiny writes, so wrap a file or socket in a
/// [`BufWriter`](std::io::BufWriter) and `flush` it afterwards.
#[cfg(feature = "std")]
#[derive(Debug)]
pub struct IoSink<W>(pub W);

#[cfg(feature = "std")]
impl<W: std::io::Write> Sink for IoSink<W> {
    type Error = std::io::Error;

    #[inline]
    fn write(&mut self, bytes: &[u8]) -> Result<(), Self::Error> {
        self.0.write_all(bytes)
    }
}
