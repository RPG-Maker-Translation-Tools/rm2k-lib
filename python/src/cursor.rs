//! Read file signatures and walk chunks without decoding a whole record.
//!
//! ```python
//! import rm2k
//! cursor = rm2k.Cursor(data)
//! print(cursor.read_magic())
//! for chunk in cursor.chunks("root"):
//!     print(chunk.id)
//! ```

use super::{Context, Object, PyBytes, PyValueError};
use pyo3::IntoPyObjectExt;
use pyo3::prelude::*;
use rm2k::{ChunkIter, EventCommandIter, ListWalker, MoveCommandIter, event::CommandLists};

enum Walker {
    Chunks(ChunkIter<'static>),
    List(ListWalker<'static>),
    Events(EventCommandIter<'static>),
    Moves(MoveCommandIter<'static>),
    Lists(CommandLists<'static>),
}

#[pyclass(unsendable)]
pub struct Reader {
    walker: Walker,
    owner: Py<PyBytes>,
}

#[pymethods]
impl Reader {
    #[new]
    fn new(
        kind: &str,
        data: &Bound<'_, PyBytes>,
        start: usize,
        end: usize,
        base: u32,
        ctx: &mut Context,
    ) -> PyResult<Self> {
        let bytes = data
            .as_bytes()
            .get(start..end)
            .ok_or_else(|| PyValueError::new_err("invalid buffer range"))?;
        let owner = data.clone().unbind();
        // Immutable PyBytes storage stays pinned by owner. No borrowed slice escapes Reader.
        let bytes: &'static [u8] = unsafe { std::mem::transmute(bytes) };
        let ctx = &mut ctx.inner;
        let walker = match kind {
            "chunks" => Walker::Chunks(ChunkIter::new(bytes, base)),
            "list" => Walker::List(ListWalker::new(bytes, base, ctx, "List")),
            "events" => Walker::Events(EventCommandIter::new(bytes, base)),
            "moves" => Walker::Moves(MoveCommandIter::new(bytes, base)),
            "map" => Walker::Lists(CommandLists::in_map(bytes, base, ctx)),
            "common" => Walker::Lists(CommandLists::in_common_events(bytes, base, ctx)),
            "battle" => Walker::Lists(CommandLists::in_battle_events(bytes, base, ctx)),
            _ => return Err(PyValueError::new_err("invalid reader kind")),
        };
        Ok(Self { walker, owner })
    }

    fn step<'py>(&mut self, py: Python<'py>, ctx: &mut Context) -> PyResult<Option<Object<'py>>> {
        let ctx = &mut ctx.inner;
        let base = self.owner.bind(py).as_bytes().as_ptr() as usize;
        let span = |bytes: &[u8]| {
            let start = if bytes.is_empty() {
                0
            } else {
                bytes.as_ptr() as usize - base
            };
            (start, start + bytes.len())
        };
        match &mut self.walker {
            Walker::Chunks(it) => it
                .next(ctx, "Chunk")
                .map(|c| (c.id, span(c.data), c.offset).into_bound_py_any(py)),
            Walker::List(it) => it
                .next(ctx)
                .map(|c| (c.id, span(c.body), c.offset).into_bound_py_any(py)),
            Walker::Events(it) => it.next(ctx).map(|c| {
                (c.code, c.indent, span(c.string), span(c.raw_params()), c.param_count()).into_bound_py_any(py)
            }),
            Walker::Moves(it) => it
                .next(ctx)
                .map(|c| (c.code, span(c.string), c.parameter_a, c.parameter_b, c.parameter_c).into_bound_py_any(py)),
            Walker::Lists(it) => it
                .next(ctx)
                .map(|c| (c.owner_id, c.page_id, span(c.commands), c.offset).into_bound_py_any(py)),
        }
        .transpose()
    }

    fn status(&self) -> (usize, bool) {
        match &self.walker {
            Walker::Chunks(it) => (it.cursor().pos(), it.terminated()),
            Walker::List(it) => (it.remaining() as usize, false),
            Walker::Events(it) => (it.tail().len(), false),
            _ => (0, false),
        }
    }
}

#[pyfunction]
#[allow(clippy::needless_pass_by_value, clippy::cast_sign_loss)] // PyO3 extracts a list into an owned Vec; LCF encodes signed i32 bits as u32 varints.
pub fn event_command_len(code: i32, indent: i32, string_len: u32, params: Vec<i32>) -> PyResult<u32> {
    let mut total = u64::from(rm2k::wire::varint_len(code as u32))
        + u64::from(rm2k::wire::varint_len(indent as u32))
        + u64::from(rm2k::wire::varint_len(string_len))
        + u64::from(string_len)
        + u64::from(rm2k::wire::varint_len(u32::try_from(params.len()).map_err(|_| {
            pyo3::exceptions::PyOverflowError::new_err("too many parameters")
        })?));
    for p in params {
        total += u64::from(rm2k::wire::varint_len(p as u32));
    }
    u32::try_from(total).map_err(|_| pyo3::exceptions::PyOverflowError::new_err("event command length exceeds u32"))
}
