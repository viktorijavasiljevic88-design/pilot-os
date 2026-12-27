//! The strip: the top two rows of the screen (contract, section 13.1).
//!
//! Tests read the strip from a screenshot, character by character, so every
//! field has fixed columns. Before the door has spoken, the fields that only
//! the door can fill say so. Nothing is made up.

use crate::view::Grid;
use crate::{SECOND, text};
use abi::rec::{OLDER_DISK, OLDER_OTHER_PC};
use abi::{LOOK_BROKEN, LOOK_EMPTY, LOOK_PAUSED, LOOK_RUNNING, MSG_MAX, WORLDS};
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use rt::Get;

/// The strip is the top two rows.
pub const ROWS: usize = 2;

/// The broken build `bad_strip` leaves the strip undrawn (test T00, check 2).
pub const DRAWN: bool = !cfg!(feature = "bad_strip");

/// A field of the strip: its row, its first column, its last column.
type Field = (usize, usize, usize);

// The table of section 13.1.
const PILOT: Field = (0, 0, 7);
const STATE: Field = (0, 8, 17);
const START: Field = (0, 18, 29);
const WORLD: [Field; 2] = [(0, 30, 78), (0, 79, 127)];
const RECORD: Field = (1, 0, 31);
const WAITING: Field = (1, 32, 47);
const TOTALS: Field = (1, 48, 79);
const WARNING: Field = (1, 80, 127);

/// What the door said about one world.
struct World {
    state: u8,
    step: u32,
    moment: u32,
    saved_at: u64,
}

/// The fields of the newest STRIP message (section 11).
pub struct Strip {
    starts: u64,
    older: u8,
    code_no: u64,
    code: [u8; 8],
    waiting: u16,
    worlds: Vec<World>,
    totals: Vec<u8>,
    alert: Vec<u8>,
}

impl Strip {
    /// There is no record that can be used, and the door has said why.
    pub fn lost(&self) -> bool {
        self.code_no == 0 && !self.alert.is_empty()
    }
}

/// Reads the fields of a STRIP message. `None` on any mistake: a missing
/// field, bytes left over, more worlds than the strip has room for, or an
/// `older` that section 9.5 does not know. Such a message is dropped and
/// counted as a whole (section 11).
pub fn read(mut get: Get) -> Option<Strip> {
    let starts = get.u64()?;
    let older = get.u8()?;
    let code_no = get.u64()?;
    let code = get.raw(8)?.try_into().ok()?;
    let waiting = get.u16()?;
    let count = get.u16()?;
    if u32::from(count) > WORLDS {
        return None;
    }
    let mut worlds = Vec::new();
    for _ in 0..count {
        worlds.push(World {
            state: get.u8()?,
            step: get.u32()?,
            moment: get.u32()?,
            saved_at: get.u64()?,
        });
    }
    let totals = get.str(MSG_MAX)?.to_vec();
    let alert = get.str(MSG_MAX)?.to_vec();
    get.end()?;
    (older <= OLDER_OTHER_PC).then_some(Strip {
        starts,
        older,
        code_no,
        code,
        waiting,
        worlds,
        totals,
        alert,
    })
}

/// Draws rows 0 and 1. `starts` is the count the kernel gave: it shows
/// until the door has spoken, then the door's own count shows (13.1).
/// `now` is the time since the start and the time since 1970.
pub fn draw(to: &mut Grid, open: bool, starts: u64, strip: Option<&Strip>, now: (u64, u64)) {
    put(to, PILOT, b"PILOT");
    put(to, STATE, if open { b"RUNNING" } else { b"STOPPED" });
    let Some(strip) = strip else {
        put(to, START, format!("start {starts}").as_bytes());
        for field in [WORLD[0], WORLD[1], RECORD] {
            put(to, field, b"no door yet");
        }
        put(to, WARNING, F12);
        return;
    };
    put(to, START, format!("start {}", strip.starts).as_bytes());
    for (number, (world, field)) in strip.worlds.iter().zip(WORLD).enumerate() {
        put(
            to,
            field,
            world_text(number, world, field, now.1).as_bytes(),
        );
    }
    // The record code of 9.1: the number of the last record and the first 16
    // hex digits of the sum of the last record block.
    // `code_no` 0 = there is no record that can be used (section 11).
    let code = u64::from_be_bytes(strip.code);
    let record = match strip.code_no {
        0 => String::from("no record"),
        no => format!("record {no}-{code:016x}"),
    };
    put(to, RECORD, record.as_bytes());
    put(to, WAITING, format!("waiting {}", strip.waiting).as_bytes());
    put(to, TOTALS, &strip.totals);
    put(to, WARNING, warning(strip, now.0));
}

const F12: &[u8] = b"F12 stops everything";

/// Writes a text into its field. The last column of a field stays empty
/// (13.1), so that two fields never run into each other, and a text that is
/// too long is cut and marked (see `text::put`).
fn put(to: &mut Grid, (row, first, last): Field, text: &[u8]) {
    text::put(&mut to[row][first..last], text);
}

/// `world 0 running step 12 moment 57 saved 3 s ago` (13.1, and STRIP in
/// section 11).
/// - `state` is the number that LOOK gives. A number N above 3 shows as
///   `state N`. An empty world has nothing else to show.
/// - `saved_at` and `now_1970` both count from 1970. A `saved_at` after
///   `now_1970` gives no age, and `?` shows instead of a wrong one.
/// - The example has 47 characters and its field 49 columns. One digit more
///   in the step and in the moment, and it does not fit. Then the step is
///   left out; the Steps view will have it.
fn world_text(number: usize, world: &World, (_, first, last): Field, now_1970: u64) -> String {
    let state = match u32::from(world.state) {
        LOOK_EMPTY => "empty".into(),
        LOOK_PAUSED => "paused".into(),
        LOOK_RUNNING => "running".into(),
        LOOK_BROKEN => "broken".into(),
        other => format!("state {other}"),
    };
    let age = now_1970.checked_sub(world.saved_at).map_or("?".into(), ago);
    let head = format!("world {number} {state}");
    if u32::from(world.state) == LOOK_EMPTY {
        return head;
    }
    let tail = format!("moment {} saved {age} ago", world.moment);
    let full = format!("{head} step {} {tail}", world.step);
    // An age takes up to four columns in its first minute (`59 s`). Counting
    // four always keeps the step from coming and going as the seconds pass.
    if full.len() + 4usize.saturating_sub(age.len()) <= last - first {
        full
    } else {
        format!("{head} {tail}")
    }
}

/// A length of time, cut down to whole seconds, minutes, hours or days.
fn ago(time: u64) -> String {
    let seconds = time / SECOND;
    match seconds {
        0..60 => format!("{seconds} s"),
        60..3_600 => format!("{} min", seconds / 60),
        3_600..172_800 => format!("{} h", seconds / 3_600),
        _ => format!("{} d", seconds / 86_400),
    }
}

/// The field at the right of row 1: a warning, or `F12 stops everything`.
/// The door has two ways to warn, `older` (9.5) and `alert`, and the strip
/// has one field. If both are set, each shows for two seconds in turn (13.1),
/// so that neither hides the other for good. `now` is the time since the start.
fn warning(strip: &Strip, now: u64) -> &[u8] {
    let older: &[u8] = match strip.older {
        OLDER_DISK => b"THIS DISK IS OLDER THAN THIS PC EXPECTS",
        OLDER_OTHER_PC => b"THIS DISK WAS LAST USED ON ANOTHER PC",
        _ => b"",
    };
    match (older.is_empty(), strip.alert.is_empty()) {
        (true, true) => F12,
        (true, false) => &strip.alert,
        (false, true) => older,
        (false, false) if (now / (2 * SECOND)).is_multiple_of(2) => older,
        (false, false) => &strip.alert,
    }
}
