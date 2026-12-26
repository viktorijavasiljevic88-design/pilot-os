//! What the owner sees, without any kernel call (contract, section 14.2).
//!
//! The program in main.rs feeds a `View` with what happens: messages of the
//! door, changes of the gate, codes of the keyboard. It asks the view for the
//! screen as text and does what the view asks for in a `Do`.
//!
//! BUILT SO FAR. Of the door's messages, STRIP and PAGE of the view Steps are
//! read. Of the keys of 13.1 only G does something. The rest is not built: the
//! other views, moving in a view, cards, typing of keys. Before a door has
//! spoken, the screen shows the text of the first slice (`body`).

use crate::body::{self, Steps};
use crate::keys::{Key, Keyboard};
use crate::strip::{self, Strip};
use abi::kinds::screen::{PAGE, SHOW, STRIP};
use alloc::vec::Vec;
use rt::{Get, Put};

/// The screen as text: 48 rows of 128 characters. Rows 0 and 1 are the strip.
pub type Grid = [[u8; 128]; 48];

/// What the program must do for the view.
#[derive(Debug, PartialEq, Eq)]
pub enum Do {
    /// Send this message to the door.
    Msg(Vec<u8>),
    /// Call GO with this number: the `stops` that came with the key G.
    Go(u32),
}

pub struct View {
    starts: u64,
    open: bool,
    keyboard: Keyboard,
    strip: Option<Strip>, // what the door said last; None = it has not spoken
    steps: Option<Steps>, // the view Steps; None = its first page has not come
    read: u32,            // messages of the door that were read
    dropped: u32,         // and those that were dropped (section 11)
}

impl View {
    pub fn new(starts: u64, machine_key: [u8; 32]) -> View {
        // The machine key seals the keys that the owner types (13.2). That
        // part is not built, so the view does not keep the key.
        let _ = machine_key;
        View {
            starts,
            // The gate is closed after every start (section 4).
            open: false,
            keyboard: Keyboard::new(),
            strip: None,
            steps: None,
            read: 0,
            dropped: 0,
        }
    }

    /// Takes one message of the door. A message that cannot be read is
    /// dropped and counted (section 11). CARD, GOOK, SAID and PLACE are
    /// dropped too, because the parts that show them are not built.
    ///
    /// The first STRIP says that there is a door. Then the view asks it once
    /// for the newest steps (SHOW of view 1), and the door sends a new PAGE
    /// after every change. GOOK, which must give `Do::Go` (13.1), is not built:
    /// see the key G in `key`.
    pub fn msg(&mut self, m: &[u8], out: &mut Vec<Do>) {
        let read = match Get::open(m) {
            Some((STRIP, _, get)) => strip::read(get).map(|strip| {
                if self.strip.is_none() {
                    // View 1 from its first line on, no line in full.
                    let show = Put::new(SHOW, 0).u8(1).u32(0).u8(0).u32(0);
                    out.push(Do::Msg(show.done()));
                }
                self.strip = Some(strip);
            }),
            Some((PAGE, _, get)) => body::read(get).map(|steps| self.steps = Some(steps)),
            _ => None,
        };
        match read {
            Some(()) => self.read = self.read.saturating_add(1),
            None => self.dropped = self.dropped.saturating_add(1),
        }
    }

    /// Tells the view whether the gate is open.
    pub fn gate(&mut self, open: bool) {
        self.open = open;
    }

    /// Takes one code of the keyboard, with the `stops` that came with it.
    pub fn key(
        &mut self,
        scancode: u8,
        stops: u32,
        random: &mut dyn FnMut(&mut [u8]),
        out: &mut Vec<Do>,
    ) {
        // For the digits of a card and for sealing a typed key. Not built.
        let _ = random;
        match self.keyboard.code(scancode) {
            // G: go, only while stopped (13.1).
            //
            // NOT WHAT THE CONTRACT WANTS. By 13.1 G does not open the gate by
            // itself: the view sends WANTGO and keeps `stops`, the door puts
            // the GO record on disk (10.4) and answers GOOK, and only then
            // `msg` gives `Do::Go`. No image has a record yet, so here G asks
            // for GO at once. Whoever builds the record must build the three
            // steps, or the gate opens without a record.
            Some(Key::Char(b'g' | b'G')) if !self.open => out.push(Do::Go(stops)),
            // Not built: 1 to 4, arrows, page up and down, Enter, Esc, B, C,
            // K, N, and the digits of a card.
            _ => {}
        }
    }

    /// Writes the whole screen as text. `now` is the answer of the kernel
    /// call TIME: the time since the start, and the time since 1970. The
    /// clock in the bottom row counts on the first. The age of a moment
    /// counts on the second, like every time that the door sends (section 7).
    pub fn draw(&self, now: (u64, u64), to: &mut Grid) {
        *to = [[b' '; 128]; 48];
        if strip::DRAWN {
            strip::draw(to, self.open, self.starts, self.strip.as_ref(), now);
        }
        match &self.strip {
            None => body::draw(to, self.read, self.dropped),
            Some(_) => body::draw_steps(to, self.steps.as_ref()),
        }
        let dropped = match &self.strip {
            None => 0, // `body::draw` has said it
            Some(_) => self.dropped,
        };
        body::draw_keys(to, self.open, now.0, dropped);
    }
}
