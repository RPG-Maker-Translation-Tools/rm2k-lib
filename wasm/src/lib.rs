//! Loaded values are independent JavaScript objects.

// `wasm_bindgen`'s conversion of `Engine` from a JS number compares `f64`s, and no allow on the enum reaches it.
#![allow(clippy::float_cmp)]

use rm2k::Diagnostic;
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

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::{Engine, engine_from_ldb_id};

    #[test]
    fn maps_ldb_ids_to_binding_engines() {
        assert!(matches!(engine_from_ldb_id(2003), Engine::R2K3));
        assert!(matches!(engine_from_ldb_id(0), Engine::R2K));
    }
}
