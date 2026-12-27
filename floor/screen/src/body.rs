//! Rows 2 to 47: the view, and the keys that work in it (section 13.1).
//!
//! BUILT: the view Steps in its simplest form, the list of the newest steps.
//! The door fills it with PAGE. NOT BUILT: the views Waiting, Places and
//! Record, moving in a list, putting the world back from it, and the cards.
//!
//! Until the door speaks, `TEXT` stands there: at every start for the seconds
//! in which history loads the worlds, and for good in an image without such a
//! door (first-light, world-slice). It says in plain words what comes and what
//! is missing. Whoever builds one of the parts that it names changes it.
//! The bottom row counts the seconds, so that anyone can see that the screen
//! program is alive.

use crate::view::Grid;
use crate::{SECOND, text};
use abi::MSG_MAX;
use alloc::format;
use alloc::vec::Vec;
use rt::Get;

/// What stands here until the door speaks, from row 3 on. The lines start at column 2.
const TEXT: &str = "\
Waiting for the door. If this PC has worlds, they are first put from the disk into memory, and the door reads
its record. That takes a few seconds. Then the steps of the world stand here.

If nothing changes, this image has no door that speaks. It is a build for the tests of the kernel and the gate.

Not built yet:   the rules of the door for what may leave, the senders and the network program;
                 on this screen: the views Waiting, Places and Record, the cards, typing of keys.

So nothing can be sent out yet.

You can try the gate. G opens it: the strip turns blue, and what stands behind the gate runs. The first
serial port shows what it says. F12 closes it: the strip turns red, and all of that stands still.";
const TEXT_ROW: usize = 3;

/// The row that tells what came from the door.
const DOOR_ROW: usize = 16;

/// The bottom row: the keys that work here.
const KEYS_ROW: usize = 47;

/// The rows of the view.
const VIEW: core::ops::RangeInclusive<usize> = 2..=46;

/// What the view Steps shows: the newest line first.
pub struct Steps {
    lines: Vec<(u8, Vec<u8>)>, // the world, the text
}

/// Reads the fields of a PAGE of view 1 (section 11). `None` on any mistake,
/// and for a page of another view: that view is not built.
pub fn read(mut get: Get) -> Option<Steps> {
    let (view, _first, _total, count) = (get.u8()?, get.u32()?, get.u32()?, get.u16()?);
    let mut lines = Vec::new();
    for _ in 0..count {
        let (world, _key, line) = (get.u8()?, get.u32()?, get.str(MSG_MAX)?);
        if lines.len() < VIEW.count() {
            lines.push((world, line.to_vec()));
        }
    }
    get.end()?;
    (view == 1).then_some(Steps { lines })
}

const READING: &str = "The steps are being read.";

const NO_STEPS: &str = "\
Steps: none yet. Nothing was done in the worlds of this PC.

An agent connects through a serial port, for example with bench/bridge.py: the third port is for world 0,
the fourth for world 1. It is heard after G.";

/// The disk cannot be used. The strip says why (9.5).
const NO_RECORD: &str = "\
This PC has no record that it can use. So nothing runs, also after G, and the steps are not known.
The strip above says what is wrong.

The program tools/check.py reads the disk on another computer. It says what is still there and what is damaged.";

/// Draws the view Steps. The text of a line comes from the door, but a
/// command in it comes from an agent: `text::put` shows what cannot be seen.
/// `lost`: there is no record, and the door has said why.
pub fn draw_steps(to: &mut Grid, steps: Option<&Steps>, lost: bool) {
    let lines = steps.map_or(&[][..], |steps| &steps.lines);
    let hint = match steps {
        _ if lost => NO_RECORD,
        None => READING,
        Some(_) if lines.is_empty() => NO_STEPS,
        Some(_) => "",
    };
    for (row, line) in to[VIEW].iter_mut().zip(hint.lines()) {
        text::put(&mut row[2..], line.as_bytes());
    }
    for (row, (world, line)) in to[VIEW].iter_mut().zip(lines) {
        match world {
            0 => text::put(&mut row[2..], line),
            _ => text::put(
                &mut row[2..],
                &[format!("world {world}: ").as_bytes(), line].concat(),
            ),
        }
    }
}

/// Draws rows 2 to 46 while no door has spoken. `read` and `dropped` count
/// the messages of the door.
pub fn draw(to: &mut Grid, read: u32, dropped: u32) {
    for (row, line) in to[TEXT_ROW..DOOR_ROW].iter_mut().zip(TEXT.lines()) {
        text::put(&mut row[2..], line.as_bytes());
    }
    let door = if read == 0 && dropped == 0 {
        "Messages from the door: none".into()
    } else {
        format!("Messages from the door: {read} read, {dropped} dropped")
    };
    text::put(&mut to[DOOR_ROW][2..], door.as_bytes());
}

/// Draws row 47. `now` is the time since the start. `dropped` is the number
/// of messages of the door that could not be read: such a fault must show.
pub fn draw_keys(to: &mut Grid, open: bool, now: u64, dropped: u32) {
    let mut keys = Vec::from(if open {
        &b"F12 = stop everything"[..]
    } else {
        &b"G = go   F12 = stop everything"[..]
    });
    if dropped > 0 {
        keys.extend_from_slice(
            format!("   {dropped} messages of the door could not be read").as_bytes(),
        );
    }
    // The screen's own clock (13.1): the whole seconds since the start,
    // ending in column 127. A test takes it as the sign that the screen
    // still draws. It has at most 20 characters. Between the keys and the
    // clock the text of the last SAID will stand; that message is not built.
    let clock = format!("on for {} s", now / SECOND);
    let (left, right) = to[KEYS_ROW].split_at_mut(128 - clock.len());
    text::put(left, &keys);
    text::put(right, clock.as_bytes());
}
