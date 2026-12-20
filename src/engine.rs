//! Choose the game version and header to use when saving.
//!
//! [`Engine::from_ldb_id`] converts the database's `system.ldb_id` into the
//! engine to use for every file in the game. Set [`SaveOpt::preserve_header`]
//! and pass the original header to the writer to keep a custom signature.
//!
//! ```
//! use rm2k::{Engine, SaveOpt};
//!
//! let ldb_id = 2003; // db.system.ldb_id
//! let engine = Engine::from_ldb_id(ldb_id);
//! let options = SaveOpt { preserve_header: true };
//! assert_eq!(engine, Engine::R2K3);
//! ```
//!
//! Saving with [`Engine::R2K`] omits RPG Maker 2003 fields.

/// The engine a file targets.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum Engine {
    R2K,
    R2K3,
}

impl Engine {
    #[must_use]
    #[inline]
    pub const fn is_2k3(self) -> bool {
        matches!(self, Self::R2K3)
    }

    /// Pick between a 2000 value and a 2003 value.
    #[must_use]
    #[inline]
    pub const fn pick<T: Copy>(self, r2k: T, r2k3: T) -> T {
        match self {
            Self::R2K => r2k,
            Self::R2K3 => r2k3,
        }
    }

    /// Classify a database's `system.ldb_id`.
    #[must_use]
    #[inline]
    pub const fn from_ldb_id(ldb_id: i32) -> Self {
        if ldb_id == 2003 { Self::R2K3 } else { Self::R2K }
    }
}

impl Default for Engine {
    #[inline]
    fn default() -> Self {
        Self::R2K
    }
}

/// Options affecting how a file is written.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct SaveOpt {
    /// Keep the header bytes exactly as they were read rather than regenerating them.
    /// An empty header falls back to the format's canonical magic.
    pub preserve_header: bool,
}
