//! Deserializes the input from JSON as each of the four file types, exercising human-readable `unescape` and
//! structural validation. The oracle is in `common`.

#[macro_use]
mod common;

fn main() {
    common::assert_marker_serializes();
    afl::fuzz!(|data: &[u8]| {
        check_all!(serde_json::from_slice, serde_json::to_vec, data);
    });
}
