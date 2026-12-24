//! What the owner sees, without any kernel call (contract, section 14.2).
//!
//! The program in main.rs feeds a `View` with what happens: messages of the
//! door, changes of the gate, codes of the keyboard. It asks the view for the
//! screen as text and does what the view asks for in a `Do`.
//!
//! FIRST SLICE. Of the door's messages only STRIP is read. Of the keys of
//! 13.1 only G does something. The rest is not built: views, cards, typing
//! of keys.

use crate::body;
use crate::keys::{Key, Keyboard};
use crate::strip::{self, Strip};
use abi::kinds::screen::STRIP;
use alloc::vec::Vec;
use rt::Get;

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
            read: 0,
            dropped: 0,
        }
    }

    /// Takes one message of the door. A message that cannot be read is
    /// dropped and counted (section 11). PAGE, CARD, GOOK, SAID and PLACE
    /// are dropped too, because the parts that show them are not built.
    ///
    /// `out` is for GOOK, which must give `Do::Go` (13.1). No message gives
    /// anything yet: see the key G in `key`.
    pub fn msg(&mut self, m: &[u8], out: &mut Vec<Do>) {
        let _ = out;
        let strip = match Get::open(m) {
            Some((STRIP, _, get)) => strip::read(get),
            _ => None,
        };
        match strip {
            Some(strip) => {
                self.strip = Some(strip);
                self.read = self.read.saturating_add(1);
            }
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
            // FIRST SLICE, NOT WHAT THE CONTRACT WANTS. By 13.1 G does not
            // open the gate by itself: the view sends WANTGO and keeps
            // `stops`, the door puts the GO record on disk (10.4) and answers
            // GOOK, and only then `msg` gives `Do::Go`. The first slice has
            // no door and no record, so here G asks for GO at once. Whoever
            // joins the screen to a door must build the three steps, or the
            // gate opens without a record.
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
        body::draw(to, self.open, now.0, self.read, self.dropped);
    }
}
