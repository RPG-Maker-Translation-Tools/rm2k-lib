//! Edit event commands, move routes and actor data in [`crate::rpg`] records.
//!
//! [`EventCommandList`] holds the commands on an event page. Append an
//! [`EventCommand`] to its inner vector to add a step, or use [`MoveCommandList`]
//! for a move route. For read-only scans, see [`crate::event`].
//!
//! This adds a Show Message command (`10110`) to a new page.
//!
//! ```
//! use rm2k::{DbStr, Engine, EventCommand, LcfStruct, rpg::EventPage};
//!
//! let mut page = EventPage::defaults(Engine::R2K);
//! page.event_commands.0.push(EventCommand {
//!     code: 10110,
//!     indent: 0,
//!     string: DbStr::from_bytes(b"Welcome!"),
//!     parameters: vec![],
//! });
//! ```

use crate::{
    cursor::{Ctx, Cursor},
    diag::DiagKind,
    engine::Engine,
    event::{EventCommandIter, MoveCommandIter, move_code},
    field::{DbStr, LcfField, Packed, check_consumed},
    sink::Sink,
    wire,
};
use alloc::vec::Vec;

/// A chunk that exists but carries nothing.
///
/// Three unused 2003-only `Database` chunks (`commoneventD2`, `commoneventD3`, `classD1`). RPG
/// Maker writes them as a zero-length header, and files round-trip only if written back the same
/// way, hence a real type rather than omitting them from the schema.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct EmptyBlock;

impl<'a> LcfField<'a> for EmptyBlock {
    #[inline]
    fn field_default(_engine: Engine) -> Self {
        Self
    }
    #[inline]
    fn read(data: &'a [u8], ctx: &mut Ctx<'_>, owner: &'static str, id: u32) -> Self {
        check_consumed(&Cursor::with_base(data, ctx.base()), ctx, owner, id);
        Self
    }
    #[inline]
    fn lcf_size(&self, _engine: Engine) -> u32 {
        0
    }
    #[inline]
    fn write<S: Sink>(&self, _sink: &mut S, _engine: Engine) -> Result<(), S::Error> {
        Ok(())
    }
}

/// The database format version, which serialises unlike any other integer.
///
/// Two irregularities, both from `DatabaseVersionField` (`src/reader_struct.h`):
///
/// - A value of `0` writes an **empty** chunk - the header is emitted, the payload is not.
/// - Under RPG Maker 2003 the chunk is *always* written, even at its default. Under 2000 it is
///   written only when non-zero.
///
/// The second rule is why the schema tags this field `db_version` rather than `persist`.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct DatabaseVersion(pub i32);

impl<'a> LcfField<'a> for DatabaseVersion {
    #[inline]
    fn field_default(_engine: Engine) -> Self {
        Self(0)
    }

    #[inline]
    fn read(data: &'a [u8], ctx: &mut Ctx<'_>, owner: &'static str, id: u32) -> Self {
        if data.is_empty() {
            return Self(0);
        }
        Self(<i32 as LcfField>::read(data, ctx, owner, id))
    }

    #[inline]
    fn lcf_size(&self, _engine: Engine) -> u32 {
        if self.0 == 0 {
            0
        } else {
            wire::varint_len(self.0 as u32)
        }
    }

    #[inline]
    fn write<S: Sink>(&self, sink: &mut S, _engine: Engine) -> Result<(), S::Error> {
        if self.0 == 0 {
            return Ok(());
        }
        wire::write_varint(sink, self.0 as u32)
    }
}

/// A map-tree rectangle: four raw little-endian 32-bit values, no chunk framing.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Rect {
    pub left: u32,
    pub top: u32,
    pub right: u32,
    pub bottom: u32,
}

impl<'a> LcfField<'a> for Rect {
    #[inline]
    fn field_default(_engine: Engine) -> Self {
        Self::default()
    }

    fn read(data: &'a [u8], ctx: &mut Ctx<'_>, owner: &'static str, id: u32) -> Self {
        let mut cur = Cursor::with_base(data, ctx.base());
        let mut out = Self::default();
        for slot in [&mut out.left, &mut out.top, &mut out.right, &mut out.bottom] {
            if let Some(v) = cur.u32_le() {
                *slot = v;
            } else {
                ctx.report(owner, id, cur.offset(), DiagKind::ShortChunk);
                break;
            }
        }
        // A short payload was reported above, and has nothing left over.
        if data.len() > 16 {
            check_consumed(&cur, ctx, owner, id);
        }
        out
    }

    #[inline]
    fn lcf_size(&self, _engine: Engine) -> u32 {
        16
    }

    fn write<S: Sink>(&self, sink: &mut S, _engine: Engine) -> Result<(), S::Error> {
        for value in [self.left, self.top, self.right, self.bottom] {
            sink.write(&value.to_le_bytes())?;
        }
        Ok(())
    }
}

/// An actor's starting equipment: five raw little-endian 16-bit item ids.
///
/// liblcf refuses to parse this at all unless the payload is exactly ten bytes, skipping the
/// chunk and leaving every id zero, and this is reproduced.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Equipment {
    pub weapon_id: i16,
    pub shield_id: i16,
    pub armor_id: i16,
    pub helmet_id: i16,
    pub accessory_id: i16,
}

impl Equipment {
    pub const SIZE: u32 = 10;
}

impl<'a> LcfField<'a> for Equipment {
    #[inline]
    fn field_default(_engine: Engine) -> Self {
        Self::default()
    }

    fn read(data: &'a [u8], ctx: &mut Ctx<'_>, owner: &'static str, id: u32) -> Self {
        let mut out = Self::default();
        if data.len() != Self::SIZE as usize {
            let kind = if data.len() < Self::SIZE as usize {
                DiagKind::ShortChunk
            } else {
                DiagKind::TrailingBytes
            };
            ctx.report(owner, id, ctx.base(), kind);
            return out;
        }
        let mut cur = Cursor::new(data);
        for slot in [
            &mut out.weapon_id,
            &mut out.shield_id,
            &mut out.armor_id,
            &mut out.helmet_id,
            &mut out.accessory_id,
        ] {
            *slot = cur.i16_le().unwrap_or(0);
        }
        out
    }

    #[inline]
    fn lcf_size(&self, _engine: Engine) -> u32 {
        Self::SIZE
    }

    fn write<S: Sink>(&self, sink: &mut S, _engine: Engine) -> Result<(), S::Error> {
        for value in [
            self.weapon_id,
            self.shield_id,
            self.armor_id,
            self.helmet_id,
            self.accessory_id,
        ] {
            sink.write(&value.to_le_bytes())?;
        }
        Ok(())
    }
}

/// Six parallel stat curves, stored end to end with no separators.
///
/// The payload is split six ways: each curve gets `len / 6` bytes (rounded down to whole `i16`s).
/// A payload whose length is not a multiple of twelve reports [`DiagKind::RaggedArray`] and drops
/// the ragged tail bytes, as in liblcf.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Parameters {
    pub maxhp: Packed<i16>,
    pub maxsp: Packed<i16>,
    pub attack: Packed<i16>,
    pub defense: Packed<i16>,
    pub spirit: Packed<i16>,
    pub agility: Packed<i16>,
}

impl Parameters {
    /// Rejects curves of unequal length: the file stores none, so a reader splits the payload six ways.
    ///
    /// # Errors
    ///
    /// A message naming the broken rule.
    pub fn validate(&self) -> Result<(), &'static str> {
        let len = self.maxhp.len();
        if self.curves().iter().any(|curve| curve.len() != len) {
            return Err("parameter curves must have equal lengths");
        }
        Ok(())
    }

    /// The six curves, in wire order.
    const fn curves(&self) -> [&Packed<i16>; 6] {
        [
            &self.maxhp,
            &self.maxsp,
            &self.attack,
            &self.defense,
            &self.spirit,
            &self.agility,
        ]
    }
}

impl<'a> LcfField<'a> for Parameters {
    #[inline]
    fn field_default(_engine: Engine) -> Self {
        Self::default()
    }

    fn read(data: &'a [u8], ctx: &mut Ctx<'_>, owner: &'static str, id: u32) -> Self {
        let per = data.len() / 6;
        if data.len() % 12 != 0 {
            ctx.report(owner, id, ctx.base(), DiagKind::RaggedArray);
        }
        let curve_bytes = per & !1;
        let mut out = Self::default();
        for (index, slot) in [
            &mut out.maxhp,
            &mut out.maxsp,
            &mut out.attack,
            &mut out.defense,
            &mut out.spirit,
            &mut out.agility,
        ]
        .into_iter()
        .enumerate()
        {
            let start = index * per;
            let chunk = data.get(start..start + curve_bytes).unwrap_or(&[]);
            *slot = <Packed<i16> as LcfField>::read(chunk, ctx, owner, id);
        }
        out
    }

    fn lcf_size(&self, engine: Engine) -> u32 {
        self.curves().iter().map(|c| c.lcf_size(engine)).sum()
    }

    fn write<S: Sink>(&self, sink: &mut S, engine: Engine) -> Result<(), S::Error> {
        for curve in self.curves() {
            curve.write(sink, engine)?;
        }
        Ok(())
    }
}

/// One event command, owning its string and parameters.
///
/// The borrowing counterpart is [`EventCommandRef`](crate::event::EventCommandRef), which needs
/// no allocator.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct EventCommand<'a> {
    /// The command code.
    pub code: i32,
    /// Nesting depth inside conditional branches and loops.
    pub indent: i32,
    /// The string operand, verbatim.
    pub string: DbStr<'a>,
    /// The integer operands.
    pub parameters: Vec<i32>,
}

impl EventCommand<'_> {
    /// Rejects code `0`, which would end the list.
    ///
    /// # Errors
    ///
    /// A message naming the broken rule.
    pub const fn validate(&self) -> Result<(), &'static str> {
        if self.code == 0 {
            return Err("event command code 0 would end the list");
        }
        Ok(())
    }

    fn wire_len(&self) -> u32 {
        crate::event::event_command_len(self.code, self.indent, self.string.len(), &self.parameters)
    }

    fn write_one<S: Sink>(&self, sink: &mut S) -> Result<(), S::Error> {
        wire::write_varint(sink, self.code as u32)?;
        wire::write_varint(sink, self.indent as u32)?;
        wire::write_varint(sink, self.string.len() as u32)?;
        sink.write(self.string.as_bytes())?;
        wire::write_varint(sink, self.parameters.len() as u32)?;
        for &param in &self.parameters {
            wire::write_varint(sink, param as u32)?;
        }
        Ok(())
    }
}

/// A command list, terminated on the wire by four zero bytes.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct EventCommandList<'a>(pub Vec<EventCommand<'a>>);

impl<'a> core::ops::Deref for EventCommandList<'a> {
    type Target = Vec<EventCommand<'a>>;
    #[inline]
    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl<'a> LcfField<'a> for EventCommandList<'a> {
    #[inline]
    fn field_default(_engine: Engine) -> Self {
        Self(Vec::new())
    }

    fn read(data: &'a [u8], ctx: &mut Ctx<'_>, owner: &'static str, id: u32) -> Self {
        let mut out = Vec::new();
        let base = ctx.base();
        let mut iter = EventCommandIter::new(data, base);
        while let Some(cmd) = iter.next(ctx) {
            if ctx.should_abort() {
                break;
            }
            // The parameters are heap-allocated, four bytes each for at least one byte of file.
            if !ctx.take_struct_bytes(size_of::<EventCommand>() as u64 + 4 * u64::from(cmd.param_count())) {
                let offset = base.wrapping_add((data.len() - iter.tail().len()) as u32);
                ctx.report(owner, id, offset, DiagKind::EntryBudgetExhausted);
                return Self(out);
            }
            out.push(EventCommand {
                code: cmd.code,
                indent: cmd.indent,
                string: DbStr::from_bytes(cmd.string),
                parameters: cmd.params().collect(),
            });
        }
        if !ctx.should_abort() {
            let tail = iter.tail();
            if !tail.is_empty() {
                let offset = base.wrapping_add((data.len() - tail.len()) as u32);
                ctx.report(owner, id, offset, DiagKind::TrailingBytes);
            }
        }
        Self(out)
    }

    fn lcf_size(&self, _engine: Engine) -> u32 {
        // Four zero bytes terminate the list.
        self.0.iter().map(EventCommand::wire_len).sum::<u32>() + 4
    }

    fn write<S: Sink>(&self, sink: &mut S, _engine: Engine) -> Result<(), S::Error> {
        for cmd in &self.0 {
            cmd.write_one(sink)?;
        }
        sink.write(&[0, 0, 0, 0])
    }

    #[inline]
    fn element_count(&self) -> u32 {
        self.0.len() as u32
    }
}

/// One move-route command, owning its string.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct MoveCommand<'a> {
    /// The command code. See [`move_code`].
    pub code: i32,
    /// The string operand, verbatim; empty for codes that carry none.
    pub string: DbStr<'a>,
    /// First integer operand.
    pub parameter_a: i32,
    /// Second integer operand.
    pub parameter_b: i32,
    /// Third integer operand.
    pub parameter_c: i32,
}

impl MoveCommand<'_> {
    /// Rejects an operand the code does not carry, which writing would drop.
    ///
    /// # Errors
    ///
    /// A message naming the broken rule.
    pub fn validate(&self) -> Result<(), &'static str> {
        let params = [self.parameter_a, self.parameter_b, self.parameter_c];
        if (!self.has_string() && !self.string.is_empty()) || params[self.int_count()..].iter().any(|&p| p != 0) {
            return Err("move command has an operand its code does not carry");
        }
        Ok(())
    }

    /// How many integer operands this command's code carries.
    const fn int_count(&self) -> usize {
        match self.code {
            move_code::SWITCH_ON | move_code::SWITCH_OFF | move_code::CHANGE_GRAPHIC => 1,
            move_code::PLAY_SOUND_EFFECT => 3,
            _ => 0,
        }
    }

    /// Whether this command's code carries a string operand.
    const fn has_string(&self) -> bool {
        matches!(self.code, move_code::CHANGE_GRAPHIC | move_code::PLAY_SOUND_EFFECT)
    }

    fn wire_len(&self) -> u32 {
        let mut total = wire::varint_len(self.code as u32);
        if self.has_string() {
            total += wire::varint_len(self.string.len() as u32) + self.string.len() as u32;
        }
        for value in [self.parameter_a, self.parameter_b, self.parameter_c]
            .into_iter()
            .take(self.int_count())
        {
            total += wire::varint_len(value as u32);
        }
        total
    }

    fn write_one<S: Sink>(&self, sink: &mut S) -> Result<(), S::Error> {
        wire::write_varint(sink, self.code as u32)?;
        if self.has_string() {
            wire::write_varint(sink, self.string.len() as u32)?;
            sink.write(self.string.as_bytes())?;
        }
        for value in [self.parameter_a, self.parameter_b, self.parameter_c]
            .into_iter()
            .take(self.int_count())
        {
            wire::write_varint(sink, value as u32)?;
        }
        Ok(())
    }
}

/// A move route's commands, running to the end of the chunk with no count and no terminator.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct MoveCommandList<'a>(pub Vec<MoveCommand<'a>>);

impl<'a> core::ops::Deref for MoveCommandList<'a> {
    type Target = Vec<MoveCommand<'a>>;
    #[inline]
    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl<'a> LcfField<'a> for MoveCommandList<'a> {
    #[inline]
    fn field_default(_engine: Engine) -> Self {
        Self(Vec::new())
    }

    fn read(data: &'a [u8], ctx: &mut Ctx<'_>, owner: &'static str, id: u32) -> Self {
        let mut out = Vec::new();
        let base = ctx.base();
        let mut iter = MoveCommandIter::new(data, base);
        while let Some(cmd) = iter.next(ctx) {
            if ctx.should_abort() {
                break;
            }
            if !ctx.take_struct_bytes(size_of::<MoveCommand>() as u64) {
                ctx.report(owner, id, iter.offset(), DiagKind::EntryBudgetExhausted);
                break;
            }
            out.push(MoveCommand {
                code: cmd.code,
                string: DbStr::from_bytes(cmd.string),
                parameter_a: cmd.parameter_a,
                parameter_b: cmd.parameter_b,
                parameter_c: cmd.parameter_c,
            });
        }
        Self(out)
    }

    fn lcf_size(&self, _engine: Engine) -> u32 {
        self.0.iter().map(MoveCommand::wire_len).sum()
    }

    fn write<S: Sink>(&self, sink: &mut S, _engine: Engine) -> Result<(), S::Error> {
        for cmd in &self.0 {
            cmd.write_one(sink)?;
        }
        Ok(())
    }

    #[inline]
    fn element_count(&self) -> u32 {
        self.0.len() as u32
    }
}

/// A sparse list of strings, run-length encoded over its empty entries.
///
/// The oddest encoding in the format, and the only reason a 64-bit compressed integer exists.
/// Each entry is a length followed by that many bytes, but a length **above `u32::MAX`** is the
/// sentinel `0x8_0000_0000 - gap`, meaning "skip `gap` empty entries". Used by one field: an
/// EasyRPG extension to `SaveSystem`.
///
/// It does not save space on short runs, and liblcf uses it anyway. The sentinel always needs all
/// five bytes while each empty entry it replaces costs one, so a run shorter than six *grows*.
/// Reproduced regardless: the goal is byte-identical output.
///
/// Loading stops once the load's string-list entry budget runs out, reporting `EntryBudgetExhausted`.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct StrList<'a>(pub Vec<DbStr<'a>>);

impl<'a> core::ops::Deref for StrList<'a> {
    type Target = Vec<DbStr<'a>>;
    #[inline]
    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

/// The sentinel base a gap marker is subtracted from.
pub const GAP_BASE: u64 = 0x8_0000_0000;

impl<'a> LcfField<'a> for StrList<'a> {
    #[inline]
    fn field_default(_engine: Engine) -> Self {
        Self(Vec::new())
    }

    fn read(data: &'a [u8], ctx: &mut Ctx<'_>, owner: &'static str, id: u32) -> Self {
        let mut out: Vec<DbStr<'a>> = Vec::new();
        let mut cur = Cursor::with_base(data, ctx.base());

        while !cur.is_empty() && !ctx.should_abort() {
            let marker_offset = cur.offset();
            let Some(marker) = cur.varint64() else {
                ctx.report(owner, id, marker_offset, DiagKind::ShortChunk);
                break;
            };
            if marker.overflow {
                ctx.report(owner, id, marker_offset, DiagKind::BadVarint);
                if ctx.should_abort() {
                    break;
                }
            }

            if marker.value > u64::from(u32::MAX) {
                // A gap: extend with empty entries rather than storing them. The run's length is not compared
                // with the chunk's: the writer compresses runs, so a long run can be longer than its compressed
                // chunk. A marker at or past `GAP_BASE` names an empty run, which the writer never emits.
                let gap = GAP_BASE.saturating_sub(marker.value);
                if gap == 0 {
                    ctx.report(owner, id, cur.offset(), DiagKind::BadVarint);
                    break;
                }
                if !ctx.take_entries(gap) {
                    ctx.report(owner, id, cur.offset(), DiagKind::EntryBudgetExhausted);
                    break;
                }
                // `take_entries` succeeded, so `gap` is at most `ENTRY_BUDGET`, which fits any `usize`.
                out.resize(out.len() + gap as usize, DbStr::default());
                continue;
            }

            // Charged before the bytes are read: any failure below ends the loop, so at most one unit is wasted.
            if !ctx.take_entries(1) {
                ctx.report(owner, id, cur.offset(), DiagKind::EntryBudgetExhausted);
                break;
            }
            let Some(bytes) = cur.take(marker.value as usize) else {
                ctx.report(owner, id, cur.offset(), DiagKind::ShortChunk);
                break;
            };
            out.push(DbStr::from_bytes(bytes));
        }

        // The writer drops a trailing run of empties, so keep the loaded value in that same form. Otherwise
        // a payload like `[0]` loads as `[""]`, saves as a zero-length chunk, and reloads as the default.
        while out.last().is_some_and(DbStr::is_empty) {
            out.pop();
        }

        Self(out)
    }

    fn lcf_size(&self, _engine: Engine) -> u32 {
        let mut total = 0u32;
        let mut gap = 0u64;
        for entry in &self.0 {
            if entry.is_empty() {
                gap += 1;
                continue;
            }
            if gap > 0 {
                total += wire::varint64_len(GAP_BASE - gap);
                gap = 0;
            }
            let len = entry.len() as u32;
            total += wire::varint_len(len) + len;
        }
        // A trailing run of empties is dropped, exactly as liblcf's writer drops it.
        total
    }

    fn write<S: Sink>(&self, sink: &mut S, _engine: Engine) -> Result<(), S::Error> {
        let mut gap = 0u64;
        for entry in &self.0 {
            if entry.is_empty() {
                gap += 1;
                continue;
            }
            if gap > 0 {
                wire::write_varint64(sink, GAP_BASE - gap)?;
                gap = 0;
            }
            wire::write_varint(sink, entry.len() as u32)?;
            sink.write(entry.as_bytes())?;
        }
        Ok(())
    }

    #[inline]
    fn element_count(&self) -> u32 {
        self.0.len() as u32
    }
}
