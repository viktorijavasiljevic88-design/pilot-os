//! Rows 2 to 47 (contract, 13.1): the four views as lists, what stands there
//! as long as no door speaks, and the keys that work.
//!
//! The door writes the lines and sends one page of them at a time. The
//! newest line comes first. The screen only keeps which one is chosen.

use crate::SECOND;
use crate::keys::Key;
use crate::text::{self, put};
use crate::view::Grid;
use abi::MSG_MAX;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use rt::Get;

/// The rows of a list, and how many they are.
const LIST: usize = 4;
const LINES: usize = 42;
/// The row for what the screen or the door has to say.
pub const NOTE: usize = 46;
const KEYS: usize = 47;

/// What stands here until the door speaks.
pub const NO_DOOR: &str = "\
Waiting for the door. If this PC has worlds, they are first put from the disk into memory, and the door reads
its record. That takes a few seconds. Then the steps of the worlds stand here.

If nothing changes, this image has no door that speaks. It is a build for the tests of the kernel and the gate.
You can try the gate: G opens it, the strip turns blue, and what stands behind it runs. F12 closes it: the strip
turns red, and all of that stands still. The first serial port shows what it says.";

/// The disk cannot be used. The strip says why (9.5).
const NO_RECORD: &str = "\
This PC has no record that it can use. So nothing runs, also after G, and the steps are not known.
The strip above says what is wrong.

The program tools/check.py reads the disk on another computer. It says what is still there and what is damaged.";

/// Of each view its name, what it says when it has no line, and its keys.
const VIEWS: [(&str, &str, &str); 4] = [
    (
        "Steps",
        "\
Nothing yet. No step was done in the worlds of this PC.

An agent connects through a serial port, for example with bench/bridge.py: the third port is for world 0,
the fourth for world 1. It is heard after G.",
        "Enter = the whole line   B = back to it   C = clear what was read",
    ),
    (
        "Waiting",
        "\
Nothing waits for you.

If something wants to leave this PC and the rules want your yes for it, it stands here.",
        "Enter = open the card   C = clear what was read",
    ),
    (
        "Places",
        "This PC knows no places. So nothing can leave it.",
        "Enter = the whole line   K = type its key   C = clear what was read",
    ),
    (
        "Record",
        "Nothing yet. Here stands what came in, what was done and what went out.",
        "Enter = the whole line   C = clear what was read",
    ),
];

/// A line of a list: the world (255 = none), what the door calls the line, its text.
#[derive(Clone, PartialEq)]
pub struct Line {
    pub world: u8,
    pub key: u32,
    text: Vec<u8>,
}

/// One of the four views.
#[derive(Default)]
pub struct List {
    /// 1 to 4.
    pub view: u8,
    /// The first line of this page. 0 is the newest one.
    pub first: u32,
    /// So many lines there are.
    total: u32,
    lines: Vec<Line>,
    /// The page that was asked for has come. As long as it has not, no line is chosen.
    known: bool,
    /// The chosen line of the page.
    at: usize,
}

impl List {
    pub fn new(view: u8) -> List {
        List {
            view,
            ..List::default()
        }
    }

    /// Takes a PAGE (section 11). `None`: it cannot be read. One that was
    /// asked for earlier comes too late and changes nothing: `Some(false)`.
    pub fn msg(&mut self, mut get: Get) -> Option<bool> {
        let (view, first, total, count) = (get.u8()?, get.u32()?, get.u32()?, get.u16()?);
        let mut lines = Vec::new();
        for _ in 0..count {
            let (world, key) = (get.u8()?, get.u32()?);
            let text = get.str(MSG_MAX)?.to_vec();
            lines.push(Line { world, key, text });
        }
        get.end()?;
        lines.truncate(LINES);
        if (view, first) != (self.view, self.first) {
            return Some(false);
        }
        // New lines come on top. If the owner has chosen one, it stays chosen.
        let chosen = self.chosen().filter(|_| self.at > 0);
        let same = chosen.and_then(|chosen| lines.iter().position(|line| line == chosen));
        self.at = same.unwrap_or(self.at).min(lines.len().saturating_sub(1));
        (self.total, self.lines, self.known) = (total, lines, true);
        Some(true)
    }

    pub fn chosen(&self) -> Option<&Line> {
        self.lines.get(self.at).filter(|_| self.known)
    }

    /// Moves to another line. `true`: it is on another page, which must be asked for.
    pub fn moves(&mut self, key: Key) -> bool {
        let last = (self.total as usize).saturating_sub(1);
        let to = key.moves(self.first as usize + self.at, last, LINES);
        let first = (to - to % LINES) as u32;
        let moved = first != self.first;
        (self.first, self.at) = (first, to % LINES);
        self.known &= !moved;
        moved
    }

    /// Draws rows 2 to 45, and gives the keys that work. The text of a line
    /// comes from the door, but a command in it comes from an agent, and a
    /// name from a server. `lost`: there is no record, and the door has said why.
    pub fn draw(&self, to: &mut Grid, lost: bool) -> &'static str {
        let mut names = String::new();
        for (number, (name, ..)) in (1..).zip(VIEWS) {
            let (left, right) = if number == self.view {
                ("[", "]")
            } else {
                (" ", " ")
            };
            names += &format!("{left}{number} {name}{right}  ");
        }
        put(&mut to[2][1..], names.as_bytes());
        let (_, empty, keys) = VIEWS[usize::from(self.view - 1)];
        match self.lines.is_empty() {
            _ if lost => draw_text(to, NO_RECORD),
            true if self.known => draw_text(to, empty),
            true => draw_text(to, "The door is asked."),
            false => {
                for (row, line) in to[LIST..].iter_mut().zip(&self.lines) {
                    put(&mut row[2..], &line.shown());
                }
                // Until another page comes, the lines of the last one stay, and none is chosen.
                if self.known {
                    let nth = self.first as usize + self.at + 1;
                    let place = format!("line {nth} of {}", self.total);
                    put(&mut to[2][64..], place.as_bytes());
                    to[LIST + self.at][0] = b'>';
                }
            }
        }
        keys
    }
}

impl Line {
    fn shown(&self) -> Vec<u8> {
        match self.world {
            0 | u8::MAX => self.text.clone(),
            world => [format!("world {world}: ").as_bytes(), &self.text].concat(),
        }
    }

    /// Draws the whole line in rows 2 to 45.
    pub fn draw(&self, to: &mut Grid) -> &'static str {
        let mut rows = Vec::new();
        text::wrap(&mut rows, &self.shown());
        text::put_rows(&mut to[LIST..NOTE], 2, &rows);
        "Esc = back to the list"
    }
}

/// Draws a text of the screen itself where the list would stand.
pub fn draw_text(to: &mut Grid, text: &str) {
    for (row, line) in to[LIST..].iter_mut().zip(text.lines()) {
        put(&mut row[2..], line.as_bytes());
    }
}

/// Draws row 47: the keys that work, and at its right end the screen's own
/// clock (13.1), the whole seconds since the start. A test takes it as the
/// sign that the screen still draws.
pub fn draw_keys(to: &mut Grid, open: bool, now: u64, more: &str) {
    let go = if open { "" } else { "G = go   " };
    let keys = format!("{go}F12 = stop everything   {more}");
    let clock = format!("on for {} s", now / SECOND);
    let (left, right) = to[KEYS].split_at_mut(128 - clock.len());
    put(left, keys.as_bytes());
    put(right, clock.as_bytes());
}
