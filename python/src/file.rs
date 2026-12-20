//! Load typed files and stream them to a Python binary writer.
//!
//! ```python
//! import rm2k
//! db = rm2k.Database.load(data)
//! db.dump(output, db.engine, preserve_header=True)
//! ```

use super::{Bridge, Diagnostics, Object, PyBytes, PyValueError, Report, engine, report};
use pyo3::IntoPyObjectExt;
use pyo3::prelude::*;
use rm2k::{
    ChunkedSink, CountSink, Engine, ReadError, SaveOpt, Sink,
    file::{
        load_database_with, load_map_with, load_save_with, load_tree_map_with, save_database, save_map, save_save,
        save_tree_map,
    },
    rpg::{Database, Map, Save, TreeMap},
};

#[pyfunction]
pub fn load<'py>(
    py: Python<'py>,
    name: &str,
    data: &[u8],
    strict: bool,
) -> PyResult<(Object<'py>, Object<'py>, Vec<Report>)> {
    let types = py.import("rm2k.rpg")?.into_any();
    let mut diag = Diagnostics {
        strict,
        latched: None,
        events: Vec::new(),
    };
    macro_rules! read {
        ($load:ident) => {
            match $load(data, &mut diag) {
                Ok(loaded) => (
                    loaded.value.export(&types)?,
                    PyBytes::new(py, loaded.header).into_any(),
                ),
                Err(ReadError::UnexpectedEof { offset }) => (py.None().into_bound(py), offset.into_bound_py_any(py)?),
                Err(ReadError::Strict(_)) => (py.None().into_bound(py), py.None().into_bound(py)),
            }
        };
    }
    let (value, header) = match name {
        "Database" => read!(load_database_with),
        "Map" => read!(load_map_with),
        "Save" => read!(load_save_with),
        "TreeMap" => read!(load_tree_map_with),
        _ => return Err(PyValueError::new_err("invalid file type")),
    };
    Ok((value, header, diag.events.into_iter().map(report).collect()))
}

struct Output<F> {
    inner: ChunkedSink<F>,
    count: u64,
}

impl<F: FnMut(&[u8]) -> PyResult<()>> Sink for Output<F> {
    type Error = PyErr;
    fn write(&mut self, data: &[u8]) -> PyResult<()> {
        self.count += data.len() as u64;
        self.inner.write(data)
    }
}

/// Writes `value` to `sink`. The outer error is a bad file type or value; the inner one is the sink's.
fn run<S: Sink>(
    name: &str,
    value: &Object<'_>,
    sink: &mut S,
    engine: Engine,
    opt: SaveOpt,
    header: &[u8],
) -> PyResult<Result<(), S::Error>> {
    let types = value.py().import("rm2k.rpg")?.into_any();
    macro_rules! write {
        ($ty:ident,$save:ident) => {
            $save(&$ty::import(value, &types)?, sink, engine, opt, header)
        };
    }
    Ok(match name {
        "Database" => write!(Database, save_database),
        "Map" => write!(Map, save_map),
        "Save" => write!(Save, save_save),
        "TreeMap" => write!(TreeMap, save_tree_map),
        _ => return Err(PyValueError::new_err("invalid file type")),
    })
}

#[pyfunction]
pub fn save<'py>(
    name: &str,
    value: &Object<'py>,
    variant: u8,
    header: &[u8],
    stream: &Object<'py>,
    measure: bool,
) -> PyResult<Object<'py>> {
    let py = value.py();
    let engine = engine(variant)?;
    let opt = SaveOpt {
        preserve_header: !header.is_empty(),
    };
    // `CountSink` and `Vec` cannot fail, so their inner result is irrefutable.
    if measure {
        let mut sink = CountSink::new();
        let Ok(()) = run(name, value, &mut sink, engine, opt, header)?;
        return sink.len().into_bound_py_any(py);
    }
    if stream.is_none() {
        let mut out = Vec::new();
        let Ok(()) = run(name, value, &mut out, engine, opt, header)?;
        return Ok(PyBytes::new(py, &out).into_any());
    }
    let mut output = Output {
        inner: ChunkedSink::new(|chunk: &[u8]| -> PyResult<()> {
            stream.call1((PyBytes::new(py, chunk),))?;
            Ok(())
        }),
        count: 0,
    };
    run(name, value, &mut output, engine, opt, header)??;
    output.inner.finish()?;
    output.count.into_bound_py_any(py)
}
