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
    ReadError, SaveOpt, Sink,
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

struct Output<'a, 'py> {
    stream: &'a Object<'py>,
    bytes: Vec<u8>,
    count: u64,
    measure: bool,
}

impl Output<'_, '_> {
    fn flush(&mut self) -> PyResult<()> {
        if !self.bytes.is_empty() {
            self.stream.call1((PyBytes::new(self.stream.py(), &self.bytes),))?;
            self.bytes.clear();
        }
        Ok(())
    }
}

impl Sink for Output<'_, '_> {
    type Error = PyErr;
    fn write(&mut self, data: &[u8]) -> PyResult<()> {
        self.count += data.len() as u64;
        if !self.measure {
            if !self.stream.is_none() && self.bytes.len() + data.len() >= 65536 {
                self.flush()?;
                if data.len() >= 65536 {
                    self.stream.call1((PyBytes::new(self.stream.py(), data),))?;
                    return Ok(());
                }
            }
            self.bytes.extend_from_slice(data);
        }
        Ok(())
    }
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
    let mut output = Output {
        stream,
        bytes: Vec::new(),
        count: 0,
        measure,
    };
    let opt = SaveOpt {
        preserve_header: !header.is_empty(),
    };
    let types = value.py().import("rm2k.rpg")?.into_any();
    let engine = engine(variant)?;
    macro_rules! write {
        ($ty:ident,$save:ident) => {
            $save(&$ty::import(value, &types)?, &mut output, engine, opt, header)?
        };
    }
    match name {
        "Database" => write!(Database, save_database),
        "Map" => write!(Map, save_map),
        "Save" => write!(Save, save_save),
        "TreeMap" => write!(TreeMap, save_tree_map),
        _ => return Err(PyValueError::new_err("invalid file type")),
    }
    if !measure && stream.is_none() {
        return Ok(PyBytes::new(value.py(), &output.bytes).into_any());
    }
    output.flush()?;
    output.count.into_bound_py_any(value.py())
}
