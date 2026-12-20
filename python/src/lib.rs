//! Load and edit RPG Maker 2000 and 2003 records from Python.
//!
//! ```python
//! import rm2k
//! db = rm2k.Database.load(data, strict=True)
//! print(db.engine)
//! ```

use pyo3::{
    exceptions::{PyOverflowError, PyValueError},
    prelude::*,
    types::PyBytes,
};
use rm2k::{Ctx, DiagSink, Diagnostic, Engine, wire};

mod cursor;
mod file;
mod model;
use model::{Bridge, Object};

fn engine(value: u8) -> PyResult<Engine> {
    match value {
        0 => Ok(Engine::R2K),
        1 => Ok(Engine::R2K3),
        _ => Err(PyValueError::new_err("invalid engine")),
    }
}

#[derive(Default)]
struct Diagnostics {
    strict: bool,
    latched: Option<Diagnostic>,
    events: Vec<Diagnostic>,
}

impl DiagSink for Diagnostics {
    fn push(&mut self, diag: Diagnostic) {
        if self.strict {
            if self.latched.is_none() {
                self.latched = Some(diag);
                self.events.push(diag);
            }
        } else {
            self.events.push(diag);
        }
    }
    fn latched(&self) -> Option<Diagnostic> {
        self.latched
    }
}

struct Receiver(std::rc::Rc<std::cell::RefCell<Diagnostics>>);
impl DiagSink for Receiver {
    fn push(&mut self, diag: Diagnostic) {
        self.0.borrow_mut().push(diag);
    }
    fn latched(&self) -> Option<Diagnostic> {
        self.0.borrow().latched()
    }
}

#[pyclass(unsendable)]
struct Context {
    inner: Ctx<'static>,
    receiver: *mut Receiver,
    events: std::rc::Rc<std::cell::RefCell<Diagnostics>>,
}

impl Drop for Context {
    fn drop(&mut self) {
        // The unique sink allocation outlives every access to inner, which has no destructor.
        unsafe {
            drop(Box::from_raw(self.receiver));
        }
    }
}

type Report = (u32, u32, &'static str, &'static str);
const fn report(d: Diagnostic) -> Report {
    (d.offset, d.chunk_id, d.struct_name, d.kind.as_str())
}

#[pymethods]
impl Context {
    #[new]
    fn new(value: u8, strict: bool) -> PyResult<Self> {
        let engine = engine(value)?;
        let events = std::rc::Rc::new(std::cell::RefCell::new(Diagnostics {
            strict,
            latched: None,
            events: Vec::new(),
        }));
        let receiver = Box::into_raw(Box::new(Receiver(events.clone())));
        // The allocation stays fixed until Context::drop. Only inner accesses the Receiver.
        let inner = Ctx::new(engine, unsafe { &mut *receiver });
        Ok(Self {
            inner,
            receiver,
            events,
        })
    }
    fn drain(&mut self) -> Vec<Report> {
        self.events.borrow_mut().events.drain(..).map(report).collect()
    }
}

#[pyfunction]
fn encode(py: Python<'_>, value: u64, wide: bool) -> PyResult<Bound<'_, PyBytes>> {
    if wide {
        let mut data = [0; wire::MAX_VARINT64_LEN];
        let len = wire::encode_varint64(value, &mut data);
        Ok(PyBytes::new(py, &data[..len]))
    } else {
        let mut data = [0; wire::MAX_VARINT_LEN];
        let v = u32::try_from(value).map_err(|_| PyOverflowError::new_err("value out of range for u32"))?;
        let len = wire::encode_varint(v, &mut data);
        Ok(PyBytes::new(py, &data[..len]))
    }
}

#[pyfunction]
fn decode(data: &[u8], pos: usize, wide: bool) -> Option<(u64, usize, bool)> {
    let input = data.get(pos..)?;
    if wide {
        wire::decode_varint64(input).map(|v| (v.value, v.consumed, v.overflow))
    } else {
        wire::decode_varint(input).map(|v| (u64::from(v.value), v.consumed, v.overflow))
    }
}

#[pyfunction]
fn varint_len(value: u64, wide: bool) -> PyResult<u32> {
    if wide {
        Ok(wire::varint64_len(value))
    } else {
        let value = u32::try_from(value).map_err(|_| PyOverflowError::new_err("value out of range for u32"))?;
        Ok(wire::varint_len(value))
    }
}

#[pyfunction]
fn max_final_level(value: u8) -> PyResult<i32> {
    Ok(rm2k::setup::max_final_level(engine(value)?))
}

#[pymodule(name = "_native")]
fn native(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_class::<Context>()?;
    m.add_class::<cursor::Reader>()?;
    m.add_function(wrap_pyfunction!(cursor::event_command_len, m)?)?;
    m.add_function(wrap_pyfunction!(file::load, m)?)?;
    m.add_function(wrap_pyfunction!(file::save, m)?)?;
    m.add(
        "diag_kinds",
        rm2k::DiagKind::ALL.map(|kind| (format!("{kind:?}"), kind.as_str())),
    )?;
    m.add("GAP_BASE", rm2k::raw::GAP_BASE)?;
    m.add("EQUIPMENT_SIZE", rm2k::raw::Equipment::SIZE)?;
    // What one unknown chunk costs the struct budget; custom records are charged the same.
    m.add("ELEMENT_COST", size_of::<rm2k::UnknownChunk>())?;
    m.add_function(wrap_pyfunction!(varint_len, m)?)?;
    m.add_function(wrap_pyfunction!(max_final_level, m)?)?;
    m.add("DIAG_BUDGET", rm2k::cursor::DIAG_BUDGET)?;
    m.add("STRUCT_BUDGET", rm2k::cursor::STRUCT_BUDGET)?;
    m.add_function(wrap_pyfunction!(model::codec, m)?)?;
    m.add_function(wrap_pyfunction!(encode, m)?)?;
    m.add_function(wrap_pyfunction!(decode, m)?)?;
    Ok(())
}
