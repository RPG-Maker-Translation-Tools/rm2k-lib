//! Convert typed LCF fields to editable Python values and back.
//!
//! ```python
//! import rm2k
//! db = rm2k.Database.load(data)
//! if db.actors:
//!     db.actors[0].name = b"Hero"
//! ```

use super::{Context, PyValueError};
use pyo3::prelude::*;
use pyo3::{
    IntoPyObjectExt,
    exceptions::PyTypeError,
    types::{PyBytes, PyList, PyTuple},
};
use rm2k::rpg::{BattlerAnimationPose, enums::BattlerAnimationPose as BattlerAnimationPoseEnum};
use rm2k::{
    rpg::{enums::*, *},
    *,
};

pub type Object<'py> = Bound<'py, PyAny>;

pub trait Bridge: Sized {
    fn export<'py>(&self, types: &Object<'py>) -> PyResult<Object<'py>>;
    fn import(obj: &Object<'_>, types: &Object<'_>) -> PyResult<Self>;
}

macro_rules! scalar {
    ($($ty:ty),*) => {$(
        impl Bridge for $ty {
            fn export<'py>(&self, types: &Object<'py>) -> PyResult<Object<'py>> {
                self.into_bound_py_any(types.py())
            }
            fn import(obj: &Object<'_>, _types: &Object<'_>) -> PyResult<Self> { obj.extract() }
        }
    )*};
}
scalar!(i8, i16, i32, u8, u32, f64, bool);

impl Bridge for DbStr<'_> {
    fn export<'py>(&self, types: &Object<'py>) -> PyResult<Object<'py>> {
        Ok(PyBytes::new(types.py(), self.as_bytes()).into_any())
    }
    fn import(obj: &Object<'_>, _types: &Object<'_>) -> PyResult<Self> {
        Ok(Self::from_vec(obj.cast::<PyBytes>()?.as_bytes().to_vec()))
    }
}

impl Bridge for BitArray<'_> {
    fn export<'py>(&self, types: &Object<'py>) -> PyResult<Object<'py>> {
        types.call_method1("BitArray", (PyBytes::new(types.py(), self.as_bytes()),))
    }
    fn import(obj: &Object<'_>, _types: &Object<'_>) -> PyResult<Self> {
        Ok(Self::from_vec(
            obj.call_method0("__bytes__")?.cast::<PyBytes>()?.as_bytes().to_vec(),
        ))
    }
}

impl<T: Bridge> Bridge for Vec<T> {
    fn export<'py>(&self, types: &Object<'py>) -> PyResult<Object<'py>> {
        let list = PyList::empty(types.py());
        for item in self {
            list.append(item.export(types)?)?;
        }
        Ok(list.into_any())
    }
    fn import(obj: &Object<'_>, types: &Object<'_>) -> PyResult<Self> {
        obj.cast::<PyList>()?
            .iter()
            .map(|item| T::import(&item, types))
            .collect()
    }
}

macro_rules! collection {
    ($($ty:ty),*) => {$(
        impl Bridge for $ty {
            fn export<'py>(&self, types: &Object<'py>) -> PyResult<Object<'py>> {
                self.0.export(types)
            }
            fn import(obj: &Object<'_>, types: &Object<'_>) -> PyResult<Self> { Ok(Self(Bridge::import(obj, types)?)) }
        }
    )*};
}
collection!(
    StrList<'_>,
    EventCommandList<'_>,
    MoveCommandList<'_>,
    UnknownChunks,
    DatabaseVersion
);

macro_rules! lists {
    ($name:ident) => {
        impl<T: Bridge> Bridge for $name<T> {
            fn export<'py>(&self, types: &Object<'py>) -> PyResult<Object<'py>> {
                self.0.export(types)
            }
            fn import(obj: &Object<'_>, types: &Object<'_>) -> PyResult<Self> {
                Ok(Self(Bridge::import(obj, types)?))
            }
        }
    };
}
lists!(List);
lists!(UnindexedList);

macro_rules! packed {
    ($ty:ty, $code:literal) => {
        impl Bridge for Packed<$ty> {
            fn export<'py>(&self, types: &Object<'py>) -> PyResult<Object<'py>> {
                // Packed primitives have no padding and array.array uses native byte order.
                let bytes = unsafe {
                    std::slice::from_raw_parts(
                        self.0.as_ptr().cast::<u8>(),
                        std::mem::size_of_val(self.0.as_slice()),
                    )
                };
                types.call_method1("array", ($code, PyBytes::new(types.py(), bytes)))
            }
            fn import(obj: &Object<'_>, _types: &Object<'_>) -> PyResult<Self> {
                if obj
                    .getattr("typecode")
                    .is_ok_and(|code| code.eq($code).unwrap_or(false))
                {
                    let data = obj.call_method0("tobytes")?;
                    let bytes = data.cast::<PyBytes>()?.as_bytes();
                    if bytes.len() % size_of::<$ty>() != 0 {
                        return Err(PyValueError::new_err("invalid packed length"));
                    }
                    let mut values = Vec::<$ty>::with_capacity(bytes.len() / size_of::<$ty>());
                    // The exact byte count fits the allocation and all integer bit patterns are valid.
                    unsafe {
                        std::ptr::copy_nonoverlapping(bytes.as_ptr(), values.as_mut_ptr().cast(), bytes.len());
                        values.set_len(bytes.len() / size_of::<$ty>());
                    }
                    Ok(Self(values))
                } else {
                    Ok(Self(obj.extract()?))
                }
            }
        }
    };
}
packed!(u8, "B");
packed!(i16, "h");
packed!(i32, "i");
packed!(u32, "I");

macro_rules! integer {
    ($name:ident) => {
        impl Bridge for $name {
            fn export<'py>(&self, types: &Object<'py>) -> PyResult<Object<'py>> {
                types.call_method1(stringify!($name), (self.0,))
            }
            fn import(obj: &Object<'_>, _types: &Object<'_>) -> PyResult<Self> {
                Ok(Self(obj.extract()?))
            }
        }
    };
}

macro_rules! model {
    ($name:ident, $ty:ty, $(check $check:ident,)? {$($field:ident => $key:literal,)*}) => {
        impl Bridge for $ty {
            fn export<'py>(&self, types: &Object<'py>) -> PyResult<Object<'py>> {
                let values: &[Object<'py>] = &[$(self.$field.export(types)?,)*];
                types.getattr(stringify!($name))?.call_method1("_make",PyTuple::new(types.py(),values)?)
            }
            fn import(obj: &Object<'_>, types: &Object<'_>) -> PyResult<Self> {
                if !obj.is_instance(&types.getattr(stringify!($name))?)? {
                    return Err(PyTypeError::new_err(concat!("expected ", stringify!($name))));
                }
                let value = Self { $($field: Bridge::import(&obj.getattr($key)?, types)?,)* };
                $($check(&value)?;)?
                Ok(value)
            }
        }
    };
}

// The rules serde enforces: a value breaking one saves into a file that reads back differently.
fn check_parameters(value: &Parameters) -> PyResult<()> {
    value.validate().map_err(PyValueError::new_err)
}

fn check_event_command(value: &EventCommand<'_>) -> PyResult<()> {
    value.validate().map_err(PyValueError::new_err)
}

fn check_move_command(value: &MoveCommand<'_>) -> PyResult<()> {
    value.validate().map_err(PyValueError::new_err)
}

impl Bridge for UnknownChunk {
    fn export<'py>(&self, types: &Object<'py>) -> PyResult<Object<'py>> {
        types.call_method1(
            "UnknownChunk",
            (self.id, PyBytes::new(types.py(), &self.data), self.anchor),
        )
    }
    fn import(obj: &Object<'_>, _types: &Object<'_>) -> PyResult<Self> {
        let id = obj.getattr("id")?.extract()?;
        if id == 0 {
            return Err(PyValueError::new_err("unknown chunk id must not be 0"));
        }
        Ok(Self {
            id,
            anchor: obj.getattr("anchor")?.extract()?,
            data: obj.getattr("data")?.cast::<PyBytes>()?.as_bytes().to_vec(),
        })
    }
}

include!(concat!(env!("OUT_DIR"), "/models.rs"));

struct Args<'a, 'py> {
    types: Object<'py>,
    op: &'a str,
    value: &'a Object<'py>,
    other: &'a Object<'py>,
    data: &'a [u8],
    ctx: &'a mut Ctx<'static>,
    id: u32,
    owner: &'static str,
}

fn field<'a, 'py, T: LcfField<'a> + Bridge + PartialEq>(args: &mut Args<'a, 'py>) -> PyResult<Object<'py>> {
    let py = args.types.py();
    let engine = args.ctx.engine;
    match args.op {
        "defaults" => T::field_default(engine).export(&args.types),
        "read" => T::read(args.data, args.ctx, args.owner, args.id).export(&args.types),
        "differs" => T::import(args.value, &args.types)?
            .lcf_differs(&T::import(args.other, &args.types)?)
            .into_bound_py_any(py),
        "size" => T::import(args.value, &args.types)?
            .lcf_size(engine)
            .into_bound_py_any(py),
        "count" => T::import(args.value, &args.types)?
            .element_count()
            .into_bound_py_any(py),
        "write" => {
            let mut bytes = Vec::new();
            T::import(args.value, &args.types)?.write(&mut bytes, engine).unwrap();
            Ok(PyBytes::new(py, &bytes).into_any())
        }
        _ => Err(PyValueError::new_err("invalid field operation")),
    }
}

fn inline<'a, 'py, T: LcfIndexed<'a> + Bridge>(args: &mut Args<'a, 'py>) -> PyResult<Object<'py>> {
    let mut cur = Cursor::with_base(args.data, args.id);
    let values = List::<T>::read_inline(&mut cur, args.ctx, args.owner, 0);
    (values.export(&args.types)?, cur.pos()).into_bound_py_any(args.types.py())
}

fn record<'a, 'py, T: LcfStruct<'a> + Bridge + PartialEq>(args: &mut Args<'a, 'py>) -> PyResult<Object<'py>> {
    let py = args.types.py();
    let engine = args.ctx.engine;
    match args.op {
        "stream" => {
            let mut chunks = ChunkIter::new(args.data, args.id);
            let result = T::read_stream(&mut chunks, args.ctx);
            (result.export(&args.types)?, chunks.cursor().pos()).into_bound_py_any(py)
        }
        "apply" => {
            let mut value = T::import(args.value, &args.types)?;
            let anchor = value.apply_chunk(args.id, args.data, args.ctx);
            let exported = if anchor.is_some() {
                value.export(&args.types)?
            } else {
                py.None().into_bound(py)
            };
            (exported, anchor).into_bound_py_any(py)
        }
        "body" => {
            let mut bytes = Vec::new();
            T::import(args.value, &args.types)?
                .write_body(&mut bytes, engine)
                .unwrap();
            Ok(PyBytes::new(py, &bytes).into_any())
        }
        "body_size" => T::import(args.value, &args.types)?
            .body_size(engine)
            .into_bound_py_any(py),
        _ => field::<T>(args),
    }
}

#[pyfunction]
#[pyo3(signature = (name, op, value, other, data, ctx, id, start = 0))]
#[allow(clippy::too_many_arguments)]
pub fn codec<'py>(
    name: &str,
    op: &str,
    value: &Object<'py>,
    other: &Object<'py>,
    data: &[u8],
    ctx: &mut Context,
    id: u32,
    start: usize,
) -> PyResult<Object<'py>> {
    let types = value.py().import("rm2k.rpg")?.into_any();
    let args = &mut Args {
        types,
        op,
        value,
        other,
        data: data.get(start..).unwrap_or(&[]),
        ctx: &mut ctx.inner,
        id,
        owner: "Field",
    };
    match (name, op) {
        ("Actor", "setup") => {
            // Setup pads short curves, so they are imported without the equal-length check.
            let parameters = value.getattr("parameters")?;
            let blank = value.py().import("copy")?.call_method1("copy", (value,))?;
            blank.setattr("parameters", Parameters::default().export(&args.types)?)?;
            let mut actor = Actor::import(&blank, &args.types)?;
            macro_rules! curves {
                ($($curve:ident),*) => {$(
                    actor.parameters.$curve = Bridge::import(&parameters.getattr(stringify!($curve))?, &args.types)?;
                )*};
            }
            curves!(maxhp, maxsp, attack, defense, spirit, agility);
            actor.setup(args.ctx.engine);
            actor.export(&args.types)
        }
        ("EventCommand", "defaults") => EventCommand::default().export(&args.types),
        ("MoveCommand", "defaults") => MoveCommand::default().export(&args.types),
        ("TreeMap", "defaults") => TreeMap::defaults(args.ctx.engine).export(&args.types),
        ("TreeMap", "stream") => {
            let mut cur = Cursor::with_base(args.data, id);
            let tree = TreeMap::read_inline(&mut cur, args.ctx);
            (tree.export(&args.types)?, cur.pos()).into_bound_py_any(value.py())
        }
        ("TreeMap", "body") => {
            let mut bytes = Vec::new();
            TreeMap::import(value, &args.types)?
                .write_inline(&mut bytes, args.ctx.engine)
                .unwrap();
            Ok(PyBytes::new(value.py(), &bytes).into_any())
        }
        _ => include!(concat!(env!("OUT_DIR"), "/dispatch.rs")),
    }
}
