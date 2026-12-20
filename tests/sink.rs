use rm2k::{
    WriteError,
    sink::{CountSink, Sink, SliceSink},
};

#[test]
fn slice_sink_fills_then_refuses() {
    let mut buf = [0u8; 4];
    let mut sink = SliceSink::new(&mut buf);
    assert!(sink.write(&[1, 2]).is_ok());
    assert!(sink.write(&[3, 4]).is_ok());
    assert_eq!(sink.write(&[5]), Err(WriteError::BufferFull));
    assert_eq!(sink.as_slice(), &[1, 2, 3, 4]);
}

#[test]
fn count_sink_agrees_with_slice_sink() {
    let mut counter = CountSink::new();
    let mut buf = [0u8; 16];
    let mut sink = SliceSink::new(&mut buf);
    for chunk in [&b"abc"[..], b"de", b"", b"fghij"] {
        counter.write(chunk).unwrap();
        sink.write(chunk).unwrap();
    }
    assert_eq!(counter.len(), sink.len() as u64);
}

#[test]
fn slice_sink_exposes_its_written_prefix_by_value_and_by_reference() {
    let mut buf = [0u8; 4];
    let mut sink = SliceSink::new(&mut buf);
    assert!(sink.is_empty());
    sink.write(&[9, 8]).unwrap();
    assert!(!sink.is_empty());
    // Half full, so a view of the whole buffer would show.
    assert_eq!(sink.as_slice(), &[9, 8]);
    assert_eq!(sink.into_slice(), &[9, 8]);
}

#[test]
fn count_sink_reports_empty_until_something_is_written() {
    let mut counter = CountSink::new();
    assert!(counter.is_empty());
    counter.write(&[1]).unwrap();
    assert!(!counter.is_empty());
}

#[cfg(feature = "std")]
#[test]
fn io_sink_forwards_every_byte_to_the_writer() {
    let mut sink = rm2k::sink::IoSink(Vec::new());
    sink.write(b"ab").unwrap();
    sink.write(b"c").unwrap();
    assert_eq!(sink.0, b"abc");
}

#[cfg(feature = "std")]
#[test]
fn io_sink_propagates_write_errors() {
    struct FailingWriter {
        remaining: usize,
    }

    impl std::io::Write for FailingWriter {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            if self.remaining == 0 {
                return Err(std::io::Error::from(std::io::ErrorKind::BrokenPipe));
            }
            let n = buf.len().min(self.remaining);
            self.remaining -= n;
            Ok(n)
        }

        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    let tree = rm2k::rpg::TreeMap::defaults(rm2k::Engine::R2K);
    let mut sink = rm2k::sink::IoSink(FailingWriter { remaining: 4 });
    let err =
        rm2k::file::save_tree_map(&tree, &mut sink, rm2k::Engine::R2K, rm2k::SaveOpt::default(), b"").unwrap_err();
    assert_eq!(err.kind(), std::io::ErrorKind::BrokenPipe);
}

#[cfg(feature = "alloc")]
#[test]
fn chunked_sink_batches_small_writes_and_passes_big_ones_through() {
    use rm2k::{ChunkedSink, Sink};
    use std::convert::Infallible;

    let mut calls: Vec<usize> = Vec::new();
    let mut sink = ChunkedSink::new(|chunk: &[u8]| -> Result<(), Infallible> {
        calls.push(chunk.len());
        Ok(())
    });
    for _ in 0..10 {
        sink.write(&[1; 3]).unwrap();
    }
    assert!(sink.finish().is_ok());
    sink.write(&vec![2; 0x10000]).unwrap();
    sink.write(&[3]).unwrap();
    sink.finish().unwrap();
    drop(sink);
    assert_eq!(calls, [30, 0x10000, 1]);
}
