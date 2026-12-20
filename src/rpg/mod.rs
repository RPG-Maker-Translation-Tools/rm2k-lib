//! Typed records for RPG Maker 2000 and 2003 files.
//!
//! The loaders in [`crate::file`] return a [`Database`], [`Map`], [`TreeMap`] or
//! [`Save`] in their `value` field. To create records from scratch, use
//! [`LcfStruct::defaults`](crate::LcfStruct::defaults) (or [`TreeMap::defaults`]) with the game's engine.
//!
//! This example adds an actor with ID 1 to a new database.
//!
//! ```
//! use rm2k::{DbStr, Engine, LcfStruct, rpg::{Actor, Database}};
//!
//! let mut db = Database::defaults(Engine::R2K);
//! let mut actor = Actor::defaults(Engine::R2K);
//! actor.id = 1;
//! actor.name = DbStr::from_bytes(b"Hero");
//! db.actors.push(actor);
//! ```

pub mod enums;
pub mod flags;
pub mod ldb;
pub mod lmt;
pub mod lmu;
pub mod lsd;

mod treemap;
pub use flags::*;
pub use ldb::*;
pub use lmt::*;
pub use lmu::*;
pub use lsd::*;
pub use treemap::TreeMap;
