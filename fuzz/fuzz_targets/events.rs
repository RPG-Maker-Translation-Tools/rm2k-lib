use rm2k::{Ctx, Engine, EventCommandIter, MoveCommandIter, NullSink};
use std::hint::black_box;

// The allocation-free command iterators, over arbitrary bytes as a chunk payload.
fn main() {
    afl::fuzz!(|data: &[u8]| run(data));
}

fn run(data: &[u8]) {
    let mut sink = NullSink;
    let mut ctx = Ctx::new(Engine::R2K, &mut sink);

    let mut events = EventCommandIter::new(data, 0);
    while let Some(command) = events.next(&mut ctx) {
        black_box((command.code, command.indent, command.string.len()));
        let mut count = 0usize;
        for param in command.params() {
            black_box(param);
            count += 1;
        }
        assert_eq!(count, command.param_count() as usize);
        black_box(command.param(3));
    }
    black_box(events.tail());

    let mut moves = MoveCommandIter::new(data, 0);
    while let Some(command) = moves.next(&mut ctx) {
        black_box(command);
    }
}
