#![doc = include_str!("../README.md")]

use rm2k::{Diagnostic, Setup};
use wasm_bindgen::prelude::*;

fn to_js_error(error: impl core::fmt::Display) -> JsError {
    JsError::new(&error.to_string())
}

/// JSON-shaped mirror of [`rm2k::Diagnostic`], local to this crate because the core type
/// deliberately doesn't derive `Serialize` (it lives below the `alloc`/`serde` split).
#[derive(serde::Serialize)]
struct WasmDiagnostic {
    offset: u32,
    #[serde(rename = "chunkId")]
    chunk_id: u32,
    #[serde(rename = "structName")]
    struct_name: &'static str,
    kind: &'static str,
}

impl From<Diagnostic> for WasmDiagnostic {
    fn from(diag: Diagnostic) -> Self {
        Self {
            offset: diag.offset,
            chunk_id: diag.chunk_id,
            struct_name: diag.struct_name,
            kind: diag.kind.as_str(),
        }
    }
}

fn diagnostics_to_js(diagnostics: Vec<Diagnostic>) -> Result<JsValue, JsError> {
    let mirrored: Vec<WasmDiagnostic> = diagnostics.into_iter().map(Into::into).collect();
    serde_wasm_bindgen::to_value(&mirrored).map_err(to_js_error)
}

/// What a `loadX` call returns: the parsed value, the file's original header bytes, and every
/// recoverable problem found while parsing.
#[wasm_bindgen(getter_with_clone)]
pub struct LoadResult {
    pub value: JsValue,
    pub header: Vec<u8>,
    pub diagnostics: JsValue,
}

/// Which RPG Maker a file targets, mirroring [`rm2k::Engine`].
#[wasm_bindgen]
#[derive(Clone, Copy, Eq, PartialEq)]
pub enum Engine {
    R2K,
    R2K3,
}

impl From<Engine> for rm2k::Engine {
    fn from(engine: Engine) -> Self {
        match engine {
            Engine::R2K => Self::R2K,
            Engine::R2K3 => Self::R2K3,
        }
    }
}

impl From<rm2k::Engine> for Engine {
    fn from(engine: rm2k::Engine) -> Self {
        match engine {
            rm2k::Engine::R2K => Self::R2K,
            rm2k::Engine::R2K3 => Self::R2K3,
        }
    }
}

/// Classifies a raw `system.ldb_id` value: `2003` is 2003, anything else is 2000.
#[wasm_bindgen(js_name = engineFromLdbId)]
#[must_use]
pub fn engine_from_ldb_id(ldb_id: i32) -> Engine {
    rm2k::Engine::from_ldb_id(ldb_id).into()
}

/// Generate a load/save export pair for one format.
macro_rules! format_exports {
    (
        $(#[$load_meta:meta])* $load:ident / $load_with:ident as $load_js:ident,
        $(#[$save_meta:meta])* $save:ident as $save_js:ident,
        $ty:ident
    ) => {
        $(#[$load_meta])*
        ///
        /// Recoverable problems are returned in `diagnostics`.
        ///
        /// # Errors
        ///
        /// Fails when `bytes` is too short to hold the file's header.
        #[wasm_bindgen(js_name = $load_js)]
        pub fn $load(bytes: &[u8]) -> Result<LoadResult, JsError> {
            let mut diagnostics: Vec<Diagnostic> = Vec::new();
            let loaded = rm2k::file::$load_with(bytes, &mut diagnostics).map_err(to_js_error)?;
            let value = serde_wasm_bindgen::to_value(&loaded.value).map_err(to_js_error)?;
            Ok(LoadResult {
                value,
                header: loaded.header.to_vec(),
                diagnostics: diagnostics_to_js(diagnostics)?,
            })
        }

        $(#[$save_meta])*
        ///
        /// For a byte-exact round trip, pass `true` as `preserve_header` with the loader's `header`.
        ///
        /// # Errors
        ///
        /// Fails when `value` does not deserialize.
        #[wasm_bindgen(js_name = $save_js)]
        pub fn $save(value: JsValue, engine: Engine, preserve_header: bool, header: &[u8]) -> Result<Vec<u8>, JsError> {
            let value: rm2k::rpg::$ty<'static> = serde_wasm_bindgen::from_value(value).map_err(to_js_error)?;
            let opt = rm2k::SaveOpt { preserve_header };
            Ok(rm2k::file::to_vec(|out| {
                rm2k::file::$save(&value, out, engine.into(), opt, header)
            }))
        }
    };
}

format_exports! {
    /// Loads an `RPG_RT.ldb` database from its bytes.
    load_database / load_database_with as loadDatabase,
    /// Writes a database value, as `loadDatabase` returns it, back to bytes.
    save_database as saveDatabase,
    Database
}

format_exports! {
    /// Loads a `MapNNNN.lmu` map from its bytes.
    load_map / load_map_with as loadMap,
    /// Writes a map value, as `loadMap` returns it, back to bytes.
    save_map as saveMap,
    Map
}

format_exports! {
    /// Loads an `LSD` save from its bytes.
    load_save / load_save_with as loadSave,
    /// Writes a save value, as `loadSave` returns it, back to bytes.
    save_save as saveSave,
    Save
}

format_exports! {
    /// Loads an `LMT` map tree from its bytes.
    load_tree_map / load_tree_map_with as loadTreeMap,
    /// Writes a map tree value, as `loadTreeMap` returns it, back to bytes.
    save_tree_map as saveTreeMap,
    TreeMap
}

/// Fills in the defaults `RPG_RT` applies after loading a database, such as each actor's level cap.
/// It changes what saving writes, so skip it for a byte-exact edit.
///
/// # Errors
///
/// Fails when `value` does not deserialize.
#[wasm_bindgen(js_name = setupDatabase)]
pub fn setup_database(value: &JsValue, engine: Engine) -> Result<JsValue, JsError> {
    if !value.is_object() || value.is_null() {
        return Err(JsError::new("expected a database object"));
    }
    let actors_key = JsValue::from_str("actors");
    let actors_val = js_sys::Reflect::get(value, &actors_key).map_err(|err| JsError::new(&format!("{err:?}")))?;
    let mut actors: Vec<rm2k::rpg::Actor<'static>> = serde_wasm_bindgen::from_value(actors_val).map_err(to_js_error)?;
    let engine: rm2k::Engine = engine.into();
    for actor in &mut actors {
        actor.setup(engine);
    }
    let updated_actors = serde_wasm_bindgen::to_value(&actors).map_err(to_js_error)?;
    let out = js_sys::Object::assign(&js_sys::Object::new(), value.unchecked_ref());
    js_sys::Reflect::set(&out, &actors_key, &updated_actors).map_err(|err| JsError::new(&format!("{err:?}")))?;
    Ok(out.into())
}

/// Bytes gathered before each call to a `saveDatabaseStream` callback.
const STREAM_CHUNK: usize = 0x10000;

struct CallbackSink<'a> {
    write: &'a js_sys::Function,
    buffer: Vec<u8>,
}

impl CallbackSink<'_> {
    fn flush(&mut self) -> Result<(), JsValue> {
        if !self.buffer.is_empty() {
            self.write
                .call1(&JsValue::NULL, &js_sys::Uint8Array::from(self.buffer.as_slice()))?;
            self.buffer.clear();
        }
        Ok(())
    }
}

impl rm2k::Sink for CallbackSink<'_> {
    type Error = JsValue;

    fn write(&mut self, bytes: &[u8]) -> Result<(), JsValue> {
        if self.buffer.len() + bytes.len() >= STREAM_CHUNK {
            self.flush()?;
        }
        if bytes.len() >= STREAM_CHUNK {
            self.write.call1(&JsValue::NULL, &js_sys::Uint8Array::from(bytes))?;
        } else {
            self.buffer.extend_from_slice(bytes);
        }
        Ok(())
    }
}

/// Writes a database like `saveDatabase`, but passes the bytes to `write` as `Uint8Array` chunks
/// instead of returning one array.
///
/// # Errors
///
/// Fails when `value` does not deserialize, and with whatever `write` throws.
#[wasm_bindgen(js_name = saveDatabaseStream)]
pub fn save_database_stream(
    value: JsValue,
    engine: Engine,
    preserve_header: bool,
    header: &[u8],
    write: &js_sys::Function,
) -> Result<(), JsValue> {
    let value: rm2k::rpg::Database<'static> = serde_wasm_bindgen::from_value(value).map_err(to_js_error)?;
    let mut sink = CallbackSink {
        write,
        buffer: Vec::with_capacity(STREAM_CHUNK),
    };
    let opt = rm2k::SaveOpt { preserve_header };
    rm2k::file::save_database(&value, &mut sink, engine.into(), opt, header)?;
    sink.flush()
}

/// A file's header and top-level fields (`{ id, data: Uint8Array }[]`).
#[wasm_bindgen]
pub struct Chunks {
    header: js_sys::Uint8Array,
    fields: js_sys::Array,
}

#[wasm_bindgen]
impl Chunks {
    #[wasm_bindgen(getter)]
    #[must_use]
    pub fn header(&self) -> js_sys::Uint8Array {
        self.header.clone()
    }

    #[wasm_bindgen(getter)]
    #[must_use]
    pub fn fields(&self) -> js_sys::Array {
        self.fields.clone()
    }
}

/// Lists the top-level fields of a database, map or save without loading it into a model.
///
/// # Errors
///
/// Fails when `bytes` is too short to hold the file's header.
#[wasm_bindgen(js_name = walkChunks)]
pub fn walk_chunks(bytes: &[u8]) -> Result<Chunks, JsError> {
    let mut cursor = rm2k::Cursor::new(bytes);
    let header = cursor.lstring().ok_or_else(|| JsError::new("Missing header"))?;
    let header = js_sys::Uint8Array::from(header);
    let mut sink = rm2k::NullSink;
    let mut ctx = rm2k::Ctx::new(rm2k::Engine::R2K, &mut sink);
    let mut chunks = rm2k::ChunkIter::from_cursor(cursor);
    let fields = js_sys::Array::new();
    let id_key = JsValue::from_str("id");
    let data_key = JsValue::from_str("data");
    while let Some(chunk) = chunks.next(&mut ctx, "root") {
        let entry = js_sys::Object::new();
        let _ = js_sys::Reflect::set(&entry, &id_key, &JsValue::from(chunk.id));
        let _ = js_sys::Reflect::set(&entry, &data_key, &js_sys::Uint8Array::from(chunk.data));
        fields.push(&entry);
    }
    Ok(Chunks { header, fields })
}

/// The compressed integer LCF stores every chunk id and length as.
#[wasm_bindgen(js_name = encodeVarint)]
#[must_use]
pub fn encode_varint(value: u32) -> Vec<u8> {
    let mut bytes = [0; rm2k::wire::MAX_VARINT_LEN];
    let len = rm2k::wire::encode_varint(value, &mut bytes);
    bytes[..len].to_vec()
}

/// A compressed integer read by `decodeVarint`, and the bytes it took.
#[wasm_bindgen]
pub struct Varint {
    pub value: u32,
    pub consumed: usize,
}

/// Reads the compressed integer at the start of `bytes`, or `undefined` when they end inside it. A
/// value too large for 32 bits reads as `0`.
#[wasm_bindgen(js_name = decodeVarint)]
#[must_use]
pub fn decode_varint(bytes: &[u8]) -> Option<Varint> {
    rm2k::wire::decode_varint(bytes).map(|read| Varint {
        value: read.value,
        consumed: read.consumed,
    })
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::{Engine, engine_from_ldb_id};

    #[test]
    fn maps_ldb_ids_to_binding_engines() {
        assert!(matches!(engine_from_ldb_id(2003), Engine::R2K3));
        assert!(matches!(engine_from_ldb_id(0), Engine::R2K));
    }
}
