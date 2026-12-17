//! Deserializes the input from postcard as each of the four file types, the way an edited export comes back in.
//! The oracle is in `common`.

#[macro_use]
mod common;

fn main() {
    common::assert_marker_serializes();
    afl::fuzz!(|data: &[u8]| {
        check_all!(postcard::from_bytes, postcard::to_allocvec, data);
    });
}
