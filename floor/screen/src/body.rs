//! Rows 2 to 47 in the first slice of the system ("first light").
//!
//! Rows 2 to 46 will hold the four views and the cards of section 13.1, and
//! row 47 the keys that work in each of them. None of that is built. Until it
//! is, these rows say in plain words what is there and what is missing, and
//! the bottom row counts the seconds, so that anyone can see that the screen
//! program is alive.
//!
//! The text names the parts that the first slice lacks. Whoever builds one of
//! them changes this text in the same step.

use crate::view::Grid;
use crate::{SECOND, text};
use alloc::format;

/// What the first slice is, from row 3 on. The lines start at column 2.
const TEXT: &str = "\
This is the first slice of Pilot OS. It is a test build, not the whole system.

Built so far:    the boot program, the kernel for programs and worlds, this screen with the strip above.
                 One image also holds a world in which BusyBox runs, with stand-ins for history and the door.

Not built yet:   the real history, the real door, the senders, the network program and the real port;
                 on this screen: the views Steps, Waiting, Places and Record, the cards, typing of keys.

So no agent can connect, and nothing can be saved on the disk or sent out yet.

You can try the gate. G opens it: the strip turns blue, and what stands behind the gate runs. The first
serial port shows what it says. F12 closes it: the strip turns red, and all of that stands still.";
const TEXT_ROW: usize = 3;

/// The row that tells what came from the door.
const DOOR_ROW: usize = 16;

/// The bottom row: the keys that work here.
const KEYS_ROW: usize = 47;

/// Draws rows 2 to 47. `now` is the time since the start. `read` and
/// `dropped` count the messages of the door.
pub fn draw(to: &mut Grid, open: bool, now: u64, read: u32, dropped: u32) {
    for (row, line) in to[TEXT_ROW..DOOR_ROW].iter_mut().zip(TEXT.lines()) {
        text::put(&mut row[2..], line.as_bytes());
    }
    let door = if read == 0 && dropped == 0 {
        "Messages from the door: none".into()
    } else {
        format!("Messages from the door: {read} read, {dropped} dropped")
    };
    text::put(&mut to[DOOR_ROW][2..], door.as_bytes());

    let keys: &[u8] = if open {
        b"F12 = stop everything"
    } else {
        b"G = go   F12 = stop everything"
    };
    // The screen's own clock (13.1): the whole seconds since the start,
    // ending in column 127. A test takes it as the sign that the screen
    // still draws. It has at most 20 characters. Between the keys and the
    // clock the text of the last SAID will stand; that message is not built.
    let clock = format!("on for {} s", now / SECOND);
    let (left, right) = to[KEYS_ROW].split_at_mut(128 - clock.len());
    text::put(left, keys);
    text::put(right, clock.as_bytes());
}
