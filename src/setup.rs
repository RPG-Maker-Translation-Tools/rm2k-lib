//! Resolve actor defaults for gameplay.
//!
//! [`Setup::setup`] fills in missing level and experience settings and pads stat
//! curves to [`max_final_level`]. Call it on one [`Actor`] or a whole [`Database`].
//! Skip it for byte-exact edits because it changes the stored values.
//!
//! For example, RPG Maker 2003 gives an actor with no explicit level cap a limit of 99.
//!
//! ```
//! use rm2k::{Engine, LcfStruct, Setup, rpg::Actor};
//!
//! let mut actor = Actor::defaults(Engine::R2K3);
//! actor.setup(Engine::R2K3);
//! assert_eq!(actor.final_level, 99);
//! ```

use crate::{
    engine::Engine,
    rpg::{Actor, Database},
};

/// Apply `RPG_RT`'s post-load fixups.
pub trait Setup {
    /// Resolve sentinel defaults and pad derived data for `engine`.
    fn setup(&mut self, engine: Engine);
}

/// The highest level an actor can reach, per engine.
///
/// It is both the substitute for a `-1` final level and the length the stat curves
/// are padded to - note the curves use *this*, not the actor's own final level,
/// even when the actor's is lower.
#[must_use]
#[inline]
pub const fn max_final_level(engine: Engine) -> i32 {
    engine.pick(50, 99)
}

/// The default experience curve constants, per engine.
#[must_use]
#[inline]
const fn default_exp(engine: Engine) -> i32 {
    engine.pick(30, 300)
}

impl Setup for Actor<'_> {
    fn setup(&mut self, engine: Engine) {
        let max_level = max_final_level(engine);

        if self.final_level == -1 {
            self.final_level = max_level;
        }
        if self.exp_base == -1 {
            self.exp_base = default_exp(engine);
        }
        if self.exp_inflation == -1 {
            self.exp_inflation = default_exp(engine);
        }

        pad_parameters(&mut self.parameters, max_level);
    }
}

/// Pad an actor's six stat curves out to `levels` entries.
///
/// Only ever grows, and each curve has its own fill value. A curve that
/// is already long enough is untouched, so this is idempotent.
fn pad_parameters(parameters: &mut crate::raw::Parameters, levels: i32) {
    let levels = if levels > 0 { levels as usize } else { 0 };
    for (curve, fill) in [
        (&mut parameters.maxhp, 1i16),
        (&mut parameters.maxsp, 0),
        (&mut parameters.attack, 1),
        (&mut parameters.defense, 1),
        (&mut parameters.spirit, 1),
        (&mut parameters.agility, 1),
    ] {
        if curve.0.len() < levels {
            curve.0.resize(levels, fill);
        }
    }
}

impl Setup for Database<'_> {
    /// Run [`Actor::setup`](Setup::setup) over every actor.
    fn setup(&mut self, engine: Engine) {
        for actor in self.actors.iter_mut() {
            actor.setup(engine);
        }
    }
}
