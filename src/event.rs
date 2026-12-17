//! Scan event commands without loading the whole map or database.
//!
//! After reading the header, pass the remaining bytes and their file offset to
//! [`CommandLists::in_map`]. Each call to [`CommandLists::next`] finds a page’s
//! command list. [`CommandListAt::commands`] lets you inspect its commands in order.
//!
//! The example selects Show Message (`10110`) and continuation lines (`20110`).
//! Each string contains the original bytes in the game’s encoding.
//!
//! ```no_run
//! # fn main() -> Result<(), Box<dyn std::error::Error>> {
//! use rm2k::{Ctx, Cursor, Engine, NullSink, event::CommandLists};
//!
//! let bytes = std::fs::read("Map0001.lmu")?;
//! let mut map = Cursor::new(&bytes);
//! map.lstring().ok_or("Missing map header")?;
//! let mut sink = NullSink;
//! let mut ctx = Ctx::new(Engine::R2K, &mut sink);
//! let mut lists = CommandLists::in_map(map.remaining(), map.offset(), &mut ctx);
//! while let Some(list) = lists.next(&mut ctx) {
//!     let mut commands = list.commands();
//!     while let Some(cmd) = commands.next(&mut ctx) {
//!         if matches!(cmd.code, 10110 | 20110) {
//!             println!("{:?}", cmd.string);
//!         }
//!     }
//! }
//! # Ok(())
//! # }
//! ```
//!
//! For databases, see [`CommandLists::in_common_events`] and [`CommandLists::in_battle_events`].

use crate::{
    cursor::{Chunk, ChunkIter, Ctx, Cursor, ListItem, ListWalker},
    diag::{DiagKind, NullSink},
    wire,
};

/// One event command, borrowed from the input buffer.
#[derive(Clone, Debug)]
pub struct EventCommandRef<'a> {
    /// The command code.
    pub code: i32,
    /// Nesting depth inside conditional branches and loops.
    pub indent: i32,
    /// The command's string operand, **verbatim**. Never transcoded; see the crate docs.
    pub string: &'a [u8],
    /// The raw parameter bytes, decoded lazily by [`params`](EventCommandRef::params).
    params: &'a [u8],
    /// How many parameters are actually in `params`: the header's count, or fewer if the payload
    /// ran out first.
    param_count: u32,
}

impl<'a> EventCommandRef<'a> {
    /// Iterate the command's integer parameters.
    ///
    /// Decoded on demand, not collected: most consumers read one or two parameters of the few
    /// codes they care about, and never touch the rest.
    #[must_use]
    #[inline]
    pub const fn params(&self) -> ParamIter<'a> {
        ParamIter {
            cur: Cursor::new(self.params),
            left: self.param_count,
        }
    }

    /// The parameter at `index`, or `None` if the command has fewer.
    ///
    /// `O(index)`: compressed integers are not fixed width, so there is no direct indexing. Fine
    /// for the small indices real code uses; iterate [`params`](EventCommandRef::params) for all.
    #[must_use]
    #[inline]
    pub fn param(&self, index: usize) -> Option<i32> {
        self.params().nth(index)
    }

    /// How many parameters the command holds. A header declaring more than the payload has room
    /// for reports only those present (plus a [`DiagKind::ShortChunk`]),
    /// so this is always safe to size a buffer from.
    #[must_use]
    #[inline]
    pub const fn param_count(&self) -> u32 {
        self.param_count
    }

    /// The undecoded parameter bytes.
    ///
    /// For carrying the parameters somewhere before decoding them. The C API returns this span so
    /// `rm2k_event_command_param` can decode on demand without keeping the iterator alive.
    #[must_use]
    #[inline]
    pub const fn raw_params(&self) -> &'a [u8] {
        self.params
    }
}

/// Lazily decodes an event command's integer parameters.
#[derive(Clone, Debug)]
pub struct ParamIter<'a> {
    cur: Cursor<'a>,
    left: u32,
}

impl Iterator for ParamIter<'_> {
    type Item = i32;

    #[inline]
    fn next(&mut self) -> Option<i32> {
        if self.left == 0 {
            return None;
        }
        self.left -= 1;
        // `left` never exceeds what the payload holds (see `EventCommandIter::next`), so the
        // varint is always there.
        Some(self.cur.varint().map_or(0, |v| v.value as i32))
    }

    #[inline]
    fn size_hint(&self) -> (usize, Option<usize>) {
        (self.left as usize, Some(self.left as usize))
    }
}

impl ExactSizeIterator for ParamIter<'_> {}

/// Walks an event command list.
///
/// Not an [`Iterator`], for the same reason as
/// [`ChunkIter`]: advancing needs a [`Ctx`] to report recovery into,
/// and `Iterator::next` has nowhere to put one.
#[derive(Clone, Debug)]
pub struct EventCommandIter<'a> {
    cur: Cursor<'a>,
    done: bool,
}

impl<'a> EventCommandIter<'a> {
    /// Walk the command list in a chunk payload beginning at file offset `base`.
    #[must_use]
    #[inline]
    pub const fn new(data: &'a [u8], base: u32) -> Self {
        Self {
            cur: Cursor::with_base(data, base),
            done: false,
        }
    }

    /// Bytes left after the list terminated.
    #[must_use]
    #[inline]
    pub fn tail(&self) -> &'a [u8] {
        self.cur.remaining()
    }

    /// Yield the next command, or `None` at the terminator or end of payload.
    #[must_use]
    pub fn next(&mut self, ctx: &mut Ctx<'_>) -> Option<EventCommandRef<'a>> {
        if self.done {
            return None;
        }
        if self.cur.is_empty() {
            ctx.report("EventCommand", 0, self.cur.offset(), DiagKind::EventListCorrupt);
            self.done = true;
            return None;
        }

        // A zero code is the terminator. The list ends with four zero bytes, being a command
        // whose code, indent, string length and parameter count are all zero.
        if self.cur.peek() == Some(0) {
            let offset = self.cur.offset();
            let len = self.cur.remaining_len().min(4);
            if self.cur.take(len) != Some([0u8; 4].as_slice()) {
                ctx.report("EventCommand", 0, offset, DiagKind::EventListCorrupt);
            }
            self.done = true;
            return None;
        }

        let offset = self.cur.offset();
        let Some(code) = self.cur.varint_checked(ctx, "EventCommand", 0) else {
            self.recover(ctx, offset);
            return None;
        };
        // Only the terminator carries code 0, and it was caught above by its first byte. Any other
        // route to 0 (an overlong or non-canonical encoding) would be written back as that
        // terminator and cut the list short on the next load, so the list ends here instead.
        if code.value == 0 {
            self.recover(ctx, offset);
            return None;
        }
        let Some(indent) = self.cur.varint_checked(ctx, "EventCommand", 0) else {
            self.recover(ctx, offset);
            return None;
        };
        let Some(string) = self.cur.lstring_checked(ctx, "EventCommand", 0) else {
            self.recover(ctx, offset);
            return None;
        };
        let Some(param_count) = self.cur.varint_checked(ctx, "EventCommand", 0) else {
            self.recover(ctx, offset);
            return None;
        };

        // Parameters are compressed integers, so their extent is found by scanning, once here. That
        // keeps `ParamIter` a plain decode with no bounds bookkeeping.
        //
        // The count is the file's claim: a command can declare billions of parameters in a few
        // bytes, and `ParamIter` is exact-size, so collecting it would allocate for all of them.
        // Only parameters actually present are counted.
        let params_start = self.cur.pos();
        let mut present = 0;
        while present < param_count.value {
            if self.cur.varint_checked(ctx, "EventCommand", 0).is_none() {
                ctx.report("EventCommand", 0, offset, DiagKind::ShortChunk);
                break;
            }
            present += 1;
        }
        let params_end = self.cur.pos();
        let params = self.cur.buf().get(params_start..params_end).unwrap_or(&[]);

        Some(EventCommandRef {
            code: code.value as i32,
            indent: indent.value as i32,
            string,
            params,
            param_count: present,
        })
    }

    /// Resynchronize after a malformed command.
    ///
    /// The list has no framing to fall back on, so scan forward for 4 zero bytes.
    fn recover(&mut self, ctx: &mut Ctx<'_>, offset: u32) {
        ctx.report("EventCommand", 0, offset, DiagKind::EventListCorrupt);
        let mut zeros = 0;
        while let Some(byte) = self.cur.u8() {
            zeros = if byte == 0 { zeros + 1 } else { 0 };
            if zeros == 4 {
                break;
            }
        }
        self.done = true;
    }
}

/// One move-route command, borrowed from the input buffer.
///
/// Unlike an event command, a move command's payload shape depends on its own code: most codes
/// carry nothing, two carry one integer, and two carry a string followed by one or three integers.
#[derive(Clone, Debug, Default)]
pub struct MoveCommandRef<'a> {
    /// The command code. See [`move_code`] for the ones that carry operands.
    pub code: i32,
    /// The string operand, verbatim. Empty for every code that does not carry one.
    pub string: &'a [u8],
    /// First integer operand, or `0`.
    pub parameter_a: i32,
    /// Second integer operand, or `0`.
    pub parameter_b: i32,
    /// Third integer operand, or `0`.
    pub parameter_c: i32,
}

/// Identify move commands that carry extra data.
///
/// Match [`MoveCommandRef::code`] against these constants to decide which
/// operands to read. For example, `SWITCH_ON` stores the switch ID in `parameter_a`.
///
/// ```
/// use rm2k::{Ctx, Engine, MoveCommandIter, NullSink, event::move_code};
///
/// let mut route = MoveCommandIter::new(&[32, 7], 0);
/// let cmd = route.next(&mut Ctx::new(Engine::R2K, &mut NullSink)).unwrap();
/// if cmd.code == move_code::SWITCH_ON {
///     assert_eq!(cmd.parameter_a, 7);
/// }
/// ```
pub mod move_code {
    /// Turns a switch on; carries one integer.
    pub const SWITCH_ON: i32 = 32;
    /// Turns a switch off; carries one integer.
    pub const SWITCH_OFF: i32 = 33;
    /// Changes the event's sprite; carries a string and one integer.
    pub const CHANGE_GRAPHIC: i32 = 34;
    /// Plays a sound effect; carries a string and three integers.
    pub const PLAY_SOUND_EFFECT: i32 = 35;
}

/// Walks a move route's command list.
///
/// The list has neither a count nor a terminator: it runs to the end of the enclosing chunk.
#[derive(Clone, Debug)]
pub struct MoveCommandIter<'a> {
    cur: Cursor<'a>,
}

impl<'a> MoveCommandIter<'a> {
    /// Walk the move commands in a chunk payload beginning at file offset `base`.
    #[must_use]
    #[inline]
    pub const fn new(data: &'a [u8], base: u32) -> Self {
        Self {
            cur: Cursor::with_base(data, base),
        }
    }

    /// Current file-absolute offset of the iterator.
    #[cfg(feature = "alloc")]
    #[inline]
    pub(crate) const fn offset(&self) -> u32 {
        self.cur.offset()
    }

    /// Yield the next command, or `None` at the end of the payload.
    #[must_use]
    pub fn next(&mut self, ctx: &mut Ctx<'_>) -> Option<MoveCommandRef<'a>> {
        if self.cur.is_empty() {
            return None;
        }

        let offset = self.cur.offset();
        let Some(code) = self.cur.varint_checked(ctx, "MoveCommand", 0) else {
            ctx.report("MoveCommand", 0, offset, DiagKind::ShortChunk);
            // Consumed, so a caller that keeps asking is not told twice.
            self.cur.skip(usize::MAX);
            return None;
        };
        let code = code.value as i32;
        let mut out = MoveCommandRef {
            code,
            ..MoveCommandRef::default()
        };

        let ok = match code {
            move_code::SWITCH_ON | move_code::SWITCH_OFF => self.read_ints(ctx, &mut out, 1),
            move_code::CHANGE_GRAPHIC => self.read_string(ctx, &mut out) && self.read_ints(ctx, &mut out, 1),
            move_code::PLAY_SOUND_EFFECT => self.read_string(ctx, &mut out) && self.read_ints(ctx, &mut out, 3),
            _ => true,
        };

        if !ok {
            ctx.report("MoveCommand", 0, offset, DiagKind::ShortChunk);
            // What is left belongs to this command, not to further ones.
            self.cur.skip(usize::MAX);
        }
        Some(out)
    }

    fn read_string(&mut self, ctx: &mut Ctx<'_>, out: &mut MoveCommandRef<'a>) -> bool {
        match self.cur.lstring_checked(ctx, "MoveCommand", 0) {
            Some(s) => {
                out.string = s;
                true
            }
            None => false,
        }
    }

    fn read_ints(&mut self, ctx: &mut Ctx<'_>, out: &mut MoveCommandRef<'a>, count: usize) -> bool {
        for slot in [&mut out.parameter_a, &mut out.parameter_b, &mut out.parameter_c]
            .into_iter()
            .take(count)
        {
            match self.cur.varint_checked(ctx, "MoveCommand", 0) {
                Some(v) => *slot = v.value as i32,
                None => return false,
            }
        }
        true
    }
}

/// Encoded length of one event command.
///
/// Exposed so a caller sizing a buffer for [`SliceSink`](crate::sink::SliceSink) can do it
/// without allocating.
#[must_use]
pub fn event_command_len(code: i32, indent: i32, string_len: usize, params: &[i32]) -> u32 {
    let mut total = wire::varint_len(code as u32)
        + wire::varint_len(indent as u32)
        + wire::varint_len(string_len as u32)
        + string_len as u32
        + wire::varint_len(params.len() as u32);
    for &p in params {
        total += wire::varint_len(p as u32);
    }
    total
}

/// Chunk IDs for navigating directly to event lists.
///
/// Pass one of these IDs to [`ChunkIter::find`](crate::ChunkIter::find) to
/// select a field, such as the events list in a map body. To visit every
/// command list in a map, use [`CommandLists::in_map`] instead.
///
/// ```
/// use rm2k::{ChunkIter, Ctx, Engine, NullSink, event::path};
///
/// let body = &[0x51, 1, 0, 0];
/// let mut sink = NullSink;
/// let mut ctx = Ctx::new(Engine::R2K, &mut sink);
/// let events = ChunkIter::find(body, 0, path::MAP_EVENTS, &mut ctx, "Map").unwrap();
/// assert_eq!(events.data, &[0]); // Empty event list.
/// ```
pub mod path {
    /// `Map::events` - a list of `Event`.
    pub const MAP_EVENTS: u32 = 0x51;
    /// `Event::pages` - a list of `EventPage`.
    pub const EVENT_PAGES: u32 = 0x05;
    /// `EventPage::event_commands`.
    pub const EVENT_PAGE_COMMANDS: u32 = 0x34;

    /// `Database::commonevents` - a list of `CommonEvent`.
    pub const DATABASE_COMMON_EVENTS: u32 = 0x19;
    /// `CommonEvent::event_commands`.
    pub const COMMON_EVENT_COMMANDS: u32 = 0x16;

    /// `Database::troops` - a list of `Troop`.
    pub const DATABASE_TROOPS: u32 = 0x0F;
    /// `Troop::pages` - a list of `TroopPage`.
    pub const TROOP_PAGES: u32 = 0x0B;
    /// `TroopPage::event_commands`.
    pub const TROOP_PAGE_COMMANDS: u32 = 0x0C;
}

/// Where a command list was found.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CommandListAt<'a> {
    /// Id of the owning event, common event or troop.
    pub owner_id: i32,
    /// Id of the owning page, or `0` for a common event, which has no pages.
    pub page_id: i32,
    /// The command list's payload.
    pub commands: &'a [u8],
    /// File-absolute offset of `commands`.
    pub offset: u32,
}

impl<'a> CommandListAt<'a> {
    /// Walk the commands.
    ///
    /// Not `iter`: the result is not an [`Iterator`], since advancing needs a [`Ctx`] to report
    /// recovery into.
    #[must_use]
    #[inline]
    pub const fn commands(&self) -> EventCommandIter<'a> {
        EventCommandIter::new(self.commands, self.offset)
    }
}

/// Look a chunk up in an element the [`ListWalker`] has already walked, and so already reported on.
fn find_walked<'a>(item: &ListItem<'a>, id: u32, ctx: &Ctx<'_>) -> Option<Chunk<'a>> {
    item.find(id, &mut Ctx::new(ctx.engine, &mut NullSink), "")
}

/// Which nesting shape a root's command lists have.
#[derive(Clone, Copy, Debug)]
enum Shape {
    /// Root -> list -> page -> commands (maps, troops).
    Paged { outer: u32, pages: u32, commands: u32 },
    /// Root -> list -> commands (common events).
    Flat { outer: u32, commands: u32 },
}

/// Finds every event command list under a file root, without allocating.
///
/// ```
/// # use rm2k::{event::CommandLists, Ctx, Engine, NullSink};
/// # let map_body: &[u8] = &[0];
/// let mut sink = NullSink;
/// let mut ctx = Ctx::new(Engine::R2K, &mut sink);
/// let mut lists = CommandLists::in_map(map_body, 0, &mut ctx);
/// while let Some(list) = lists.next(&mut ctx) {
///     let mut commands = list.commands();
///     while let Some(command) = commands.next(&mut ctx) {
///         let _ = (command.code, command.string);
///     }
/// }
/// ```
#[derive(Clone, Debug)]
pub struct CommandLists<'a> {
    shape: Shape,
    outer: Option<ListWalker<'a>>,
    inner: Option<ListWalker<'a>>,
    owner_id: i32,
    name: &'static str,
}

impl<'a> CommandLists<'a> {
    /// Every command list in a map, from its root chunk stream.
    ///
    /// `body` is the map's chunk stream: what `file::load_map` parses, minus the
    /// file header.
    #[must_use]
    pub fn in_map(body: &'a [u8], base: u32, ctx: &mut Ctx<'_>) -> Self {
        Self::start(
            body,
            base,
            ctx,
            "Map",
            Shape::Paged {
                outer: path::MAP_EVENTS,
                pages: path::EVENT_PAGES,
                commands: path::EVENT_PAGE_COMMANDS,
            },
        )
    }

    /// Every common event's command list, from a database's chunk stream.
    #[must_use]
    pub fn in_common_events(body: &'a [u8], base: u32, ctx: &mut Ctx<'_>) -> Self {
        Self::start(
            body,
            base,
            ctx,
            "CommonEvent",
            Shape::Flat {
                outer: path::DATABASE_COMMON_EVENTS,
                commands: path::COMMON_EVENT_COMMANDS,
            },
        )
    }

    /// Every troop page's command list, from a database's chunk stream.
    #[must_use]
    pub fn in_battle_events(body: &'a [u8], base: u32, ctx: &mut Ctx<'_>) -> Self {
        Self::start(
            body,
            base,
            ctx,
            "Troop",
            Shape::Paged {
                outer: path::DATABASE_TROOPS,
                pages: path::TROOP_PAGES,
                commands: path::TROOP_PAGE_COMMANDS,
            },
        )
    }

    fn start(body: &'a [u8], base: u32, ctx: &mut Ctx<'_>, name: &'static str, shape: Shape) -> Self {
        let outer_id = match shape {
            Shape::Paged { outer, .. } | Shape::Flat { outer, .. } => outer,
        };
        let outer = ChunkIter::find(body, base, outer_id, ctx, name)
            .map(|chunk| ListWalker::new(chunk.data, chunk.offset, ctx, name));
        Self {
            shape,
            outer,
            inner: None,
            owner_id: 0,
            name,
        }
    }

    /// Yield the next command list.
    #[must_use]
    pub fn next(&mut self, ctx: &mut Ctx<'_>) -> Option<CommandListAt<'a>> {
        loop {
            // Drain the current owner's pages before advancing to the next owner.
            if let Some(inner) = self.inner.as_mut() {
                if let Some(page) = inner.next(ctx) {
                    let Shape::Paged { commands, .. } = self.shape else {
                        unreachable!("inner walker only exists for a paged shape")
                    };
                    if let Some(chunk) = find_walked(&page, commands, ctx) {
                        return Some(CommandListAt {
                            owner_id: self.owner_id,
                            page_id: page.id,
                            commands: chunk.data,
                            offset: chunk.offset,
                        });
                    }
                    continue;
                }
                self.inner = None;
            }

            let owner = self.outer.as_mut()?.next(ctx)?;
            self.owner_id = owner.id;

            match self.shape {
                Shape::Flat { commands, .. } => {
                    if let Some(chunk) = find_walked(&owner, commands, ctx) {
                        return Some(CommandListAt {
                            owner_id: owner.id,
                            page_id: 0,
                            commands: chunk.data,
                            offset: chunk.offset,
                        });
                    }
                }
                Shape::Paged { pages, .. } => {
                    if let Some(chunk) = find_walked(&owner, pages, ctx) {
                        self.inner = Some(ListWalker::new(chunk.data, chunk.offset, ctx, self.name));
                    }
                }
            }
        }
    }
}
