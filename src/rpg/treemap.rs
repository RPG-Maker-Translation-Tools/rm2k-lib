//! The `LMT` root, the only root that is not a chunk stream.
//!
//! [`TreeMap`] holds the map list, the editor's tree order and the start positions.
//!
//! ```
//! use rm2k::{Engine, SaveOpt, file, rpg::TreeMap};
//!
//! let mut tree = TreeMap::defaults(Engine::R2K);
//! tree.start.party_map_id = 1;
//!
//! let options = SaveOpt { preserve_header: false };
//! let bytes = file::to_vec(|out| file::save_tree_map(&tree, out, Engine::R2K, options, &[]));
//! assert_eq!(file::load_tree_map(&bytes).unwrap().value.start.party_map_id, 1);
//! ```

use crate::{
    cursor::{ChunkIter, Ctx, Cursor},
    diag::DiagKind,
    engine::Engine,
    field::{LcfStruct, List},
    rpg::{MapInfo, Start},
    {sink::Sink, wire},
};
use alloc::vec::Vec;

#[derive(Clone, Debug, PartialEq)]
pub struct TreeMap<'a> {
    pub maps: List<MapInfo<'a>>,
    pub tree_order: Vec<i32>,
    pub active_node: i32,
    pub start: Start,
}

impl TreeMap<'_> {
    #[must_use]
    pub fn defaults(engine: Engine) -> Self {
        Self {
            maps: List(Vec::new()),
            tree_order: Vec::new(),
            active_node: 0,
            start: Start::defaults(engine),
        }
    }
}

impl<'a> TreeMap<'a> {
    #[must_use]
    pub fn read_inline(cur: &mut Cursor<'a>, ctx: &mut Ctx<'_>) -> Self {
        const NAME: &str = "TreeMap";

        let maps = List::read_inline(cur, ctx, NAME, 0);
        if ctx.should_abort() {
            return Self {
                maps,
                ..Self::defaults(ctx.engine)
            };
        }

        let declared = cur.count(ctx, NAME, 0);
        let tree_order = if ctx.should_abort() {
            Vec::new()
        } else {
            let mut order = Vec::with_capacity(declared.min(cur.remaining_len()).min(1024));
            for _ in 0..declared {
                if ctx.should_abort() {
                    break;
                }
                if cur.is_empty() {
                    ctx.report(NAME, 0, cur.offset(), DiagKind::ShortChunk);
                    break;
                }
                if !ctx.take_struct_bytes(size_of::<i32>() as u64) {
                    ctx.report(NAME, 0, cur.offset(), DiagKind::EntryBudgetExhausted);
                    break;
                }
                order.push(cur.varint_lenient(ctx, NAME, 0));
            }
            order
        };

        let active_node = if ctx.should_abort() {
            0
        } else {
            cur.varint_lenient(ctx, NAME, 0)
        };

        let start = if ctx.should_abort() {
            Start::defaults(ctx.engine)
        } else {
            let mut chunks = ChunkIter::from_cursor(cur.clone());
            let start = Start::read_stream(&mut chunks, ctx);
            chunks.check_terminated(ctx, NAME, 0);
            *cur = chunks.into_cursor();
            start
        };

        Self {
            maps,
            tree_order,
            active_node,
            start,
        }
    }

    /// Writes the tree without the file magic. [`file::save_tree_map`](crate::file::save_tree_map) adds that.
    ///
    /// # Errors
    ///
    /// Propagates the sink's error.
    pub fn write_inline<S: Sink>(&self, sink: &mut S, engine: Engine) -> Result<(), S::Error> {
        crate::field::LcfField::write(&self.maps, sink, engine)?;

        wire::write_varint(sink, self.tree_order.len() as u32)?;
        for &id in &self.tree_order {
            wire::write_varint(sink, id as u32)?;
        }

        wire::write_varint(sink, self.active_node as u32)?;

        self.start.write_body(sink, engine)?;
        sink.write(&[0])
    }
}
