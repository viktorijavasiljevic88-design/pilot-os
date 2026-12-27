//! What the owner sees, without any kernel call (contract, section 14.2).
//!
//! The program in main.rs feeds a `View` with what happens: messages of the
//! door, changes of the gate, codes of the keyboard. It asks the view for the
//! screen as text and does what the view asks for in a `Do`.
//!
//! There is always one of the four lists (`body`). A card, a line in full, the
//! typing of a key or a question can lie over it. Nothing comes over the list
//! by itself: only a key of the owner does that.

use crate::body::{self, Line, List};
use crate::card::{self, Card};
use crate::keys::{Key, Keyboard};
use crate::places::{self, Place, Typing};
use crate::strip::{self, Strip};
use crate::text;
use abi::MSG_MAX;
use abi::kinds::screen;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use rt::{Get, Put};

/// The screen as text: 48 rows of 128 characters. Rows 0 and 1 are the strip.
pub type Grid = [[u8; 128]; 48];

/// Fills a slice with random bytes from the kernel.
pub type Random<'a> = &'a mut dyn FnMut(&mut [u8]);

/// What the program must do for the view.
#[derive(Debug, PartialEq, Eq)]
pub enum Do {
    /// Send this message to the door.
    Msg(Vec<u8>),
    /// Call GO with this number: the `stops` that came with the key G.
    Go(u32),
}

/// What a key does to what lies over the list. `None`: it stays there.
/// `Some`: it goes, and if there is a message, the door gets it.
pub type End = Option<Option<Put>>;

/// What lies over the list.
#[derive(Default)]
enum Over {
    #[default]
    Nothing,
    Line(Line),
    Card(Card),
    Key(Typing),
    /// A question, and what a yes sends to the door.
    Question(String, Option<Put>),
}

#[derive(Default)]
pub struct View {
    starts: u64,
    open: bool, // the gate; it is closed after every start (section 4)
    machine_key: [u8; 32],
    keyboard: Keyboard,
    strip: Option<Strip>, // what the door said last; None = it has not spoken
    places: Vec<Place>,
    list: List,
    over: Over,
    said: Vec<u8>, // the last SAID, until the owner presses a key
    dropped: u32,  // messages of the door that could not be read (section 11)
}

impl View {
    pub fn new(starts: u64, machine_key: [u8; 32]) -> View {
        let list = List::new(1);
        View {
            starts,
            machine_key,
            list,
            ..View::default()
        }
    }

    /// Takes one message of the door. A message that cannot be read is
    /// dropped and counted (section 11).
    pub fn msg(&mut self, m: &[u8], out: &mut Vec<Do>) {
        if Get::open(m)
            .and_then(|(what, _, get)| self.takes(what, get, out))
            .is_none()
        {
            self.dropped = self.dropped.saturating_add(1);
        }
    }

    fn takes(&mut self, what: u16, mut get: Get, out: &mut Vec<Do>) -> Option<()> {
        match what {
            screen::STRIP => {
                let strip = strip::read(get)?;
                // The first one says that there is a door. From now on it sends
                // a new page after every change (section 11).
                if self.strip.replace(strip).is_none() {
                    self.ask(0, out);
                }
            }
            screen::PAGE => {
                let is_new = self.list.msg(get)?;
                // The door sends the list again when the send of the card waits no more.
                if is_new && matches!(&self.over, Over::Card(card) if card.is_there()) {
                    self.over = Over::Nothing;
                }
            }
            screen::CARD => {
                let said = card::read(get)?;
                // Otherwise the owner has closed it in the meantime.
                if let Over::Card(card) = &mut self.over {
                    card.takes(said);
                }
            }
            screen::PLACE => self.places.push(places::read(get)?),
            screen::SAID => {
                let text = get.str(MSG_MAX)?;
                get.end()?;
                self.said = text.to_vec();
            }
            // GO is in the record: now the gate may open (13.1).
            screen::GOOK => {
                let stops = get.u32()?;
                get.end()?;
                out.push(Do::Go(stops));
            }
            _ => return None,
        }
        Some(())
    }

    /// SHOW: this page of the list, or the card of one send.
    fn ask(&self, send: u32, out: &mut Vec<Do>) {
        let show = Put::new(screen::SHOW, 0).u8(self.list.view);
        out.push(Do::Msg(show.u32(self.list.first).u8(0).u32(send).done()));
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
        let Some(key) = self.keyboard.code(scancode) else {
            return;
        };
        self.said.clear();
        let end = match &mut self.over {
            Over::Key(typing) => typing.key(key, &self.machine_key, random),
            // G: go, only while stopped. It does not open the gate by itself:
            // the door writes GO into the record first and answers GOOK (13.1).
            _ if matches!(key, Key::Char(b'g' | b'G')) => {
                if !self.open {
                    out.push(Do::Msg(Put::new(screen::WANTGO, 0).u32(stops).done()));
                }
                None
            }
            _ if self.strip.is_none() => None, // nobody is there to answer
            Over::Card(card) if card.is_there() => card.key(key, random),
            Over::Line(_) => (key == Key::Esc).then_some(None),
            Over::Question(_, yes) => match key {
                Key::Enter => Some(yes.take()),
                Key::Esc => Some(None),
                _ => None,
            },
            _ => {
                if let Some(over) = self.key_on_list(key, random, out) {
                    self.over = over;
                }
                None
            }
        };
        if let Some(message) = end {
            self.over = Over::Nothing;
            out.extend(message.map(|m| Do::Msg(m.done())));
            self.ask(0, out); // the list again, no card any more
        }
    }

    /// A key while the list is all there is. Gives what comes over it.
    fn key_on_list(&mut self, key: Key, random: Random, out: &mut Vec<Do>) -> Option<Over> {
        let (view, chosen) = (self.list.view, self.list.chosen());
        Some(match key {
            Key::Char(number @ b'1'..=b'4') => {
                self.list = List::new(number - b'0');
                self.ask(0, out);
                Over::Nothing
            }
            Key::Enter if view == 2 => {
                let send = chosen?.key;
                self.ask(send, out);
                Over::Card(Card::new(send, random))
            }
            Key::Enter => Over::Line(chosen?.clone()),
            // Only a step that has ended has a moment.
            Key::Char(b'b' | b'B') if view == 1 => {
                let line = chosen.filter(|line| line.key != u32::MAX)?;
                let (world, moment) = (line.world, line.key);
                let question = format!(
                    "World {world} back to moment {moment}? What it did after that is undone. What has left does not come back."
                );
                let yes = Put::new(screen::BACKTO, 0).u8(world).u32(moment);
                Over::Question(question, Some(yes))
            }
            Key::Char(b'c' | b'C') => Over::Question(
                "Forget what has been read? What was held only because of it may then leave by the rules.".into(),
                Some(Put::new(screen::CLEAR, 0)),
            ),
            Key::Char(b'k' | b'K') if view == 3 => {
                let number = chosen?.key;
                let is_it = |place: &&Place| u32::from(place.number) == number;
                Over::Key(Typing::new(self.places.iter().find(is_it)?.clone()))
            }
            _ => {
                if self.list.moves(key) {
                    self.ask(0, out);
                }
                return None;
            }
        })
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
        let mut note = self.said.clone();
        if note.is_empty() && self.dropped > 0 {
            note = format!("{} messages of the door could not be read", self.dropped).into();
        }
        let lost = self.strip.as_ref().is_some_and(Strip::lost);
        let keys = match &self.over {
            _ if self.strip.is_none() => {
                body::draw_text(to, body::NO_DOOR);
                ""
            }
            Over::Line(line) => line.draw(to),
            Over::Card(card) if card.is_there() => card.draw(to),
            Over::Key(typing) => typing.draw(to),
            Over::Question(text, _) => {
                note = text.clone().into();
                self.list.draw(to, lost);
                "Enter = yes   Esc = no"
            }
            _ => self.list.draw(to, lost),
        };
        text::put(&mut to[body::NOTE][2..], &note);
        body::draw_keys(to, self.open, now.0, keys);
    }
}
