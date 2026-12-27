//! The card of a send that waits (contract, 13.1): everything that the owner
//! needs for a yes or a no, and every byte that would leave.
//!
//! The digits that let the send go stand behind the last byte of the
//! request. So nobody can let go what was never on the screen.

use crate::keys::Key;
use crate::text;
use crate::view::{End, Grid, Random};
use abi::kinds::screen;
use abi::{MSG_MAX, NO_LIMIT};
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use rt::{Get, Put};

/// The rows of the request on the screen. Behind them stand the digits.
const FIRST: usize = 11;
const SEEN: usize = 33;
const DIGITS: usize = 45;

/// What the door says about the send (section 11).
pub struct Said {
    head: [Vec<u8>; 7], // rows 2 to 8
    sum: [u8; 32],
    bytes: usize,
    rows: Vec<Vec<u8>>,
}

/// The card that the owner looks at.
#[derive(Default)]
pub struct Card {
    send: u32,
    said: Option<Said>, // None = the door has not answered yet
    top: usize,         // the first row of the request on the screen
    digits: [u8; 4],
    typed: usize,
    wrong: bool,
}

fn new_digits(random: Random) -> [u8; 4] {
    let mut bytes = [0; 4];
    random(&mut bytes);
    let number = u32::from_le_bytes(bytes);
    [1000, 100, 10, 1].map(|unit| b'0' + (number / unit % 10) as u8)
}

/// The request as rows. Its head stands there line by line. In its body a
/// line break shows as what it is, and what follows begins a new row.
fn rows_of(request: &[u8]) -> Vec<Vec<u8>> {
    let (mut rows, mut rest) = (Vec::new(), request);
    while let Some(end) = rest.windows(2).position(|two| two == b"\r\n") {
        text::wrap(&mut rows, &rest[..end]);
        rest = &rest[end + 2..];
        if end == 0 {
            break; // the empty line behind the head
        }
    }
    for line in rest.split_inclusive(|byte| *byte == b'\n') {
        text::wrap(&mut rows, line);
    }
    rows
}

/// Reads the fields of CARD: which send it is about, and what the door says.
pub fn read(mut get: Get) -> Option<(u32, Said)> {
    let (send, nth, of, world) = (get.u32()?, get.u16()?, get.u16()?, get.u8()?);
    let (place, host, why) = (get.str(MSG_MAX)?, get.str(MSG_MAX)?, get.str(MSG_MAX)?);
    let (amount, before, limit) = (get.u64()?, get.u64()?, get.u64()?);
    let (key, read) = (get.str(MSG_MAX)?, get.str(MSG_MAX)?);
    let (sum, request) = (get.raw(32)?.try_into().ok()?, get.str(MSG_MAX)?);
    get.end()?;
    let money = |cents: u64| format!("{}.{:02}", cents / 100, cents % 100);
    let (now, after) = (money(before), money(before.saturating_add(amount)));
    let words = match limit {
        NO_LIMIT => String::from("there is no limit"),
        limit => format!("the limit is {}", money(limit)),
    };
    let money = money(amount);
    let amount = match amount {
        0 => String::new(),
        _ => format!(
            "{money}. In the last 24 hours {now} went to this place, with this send {after}; {words}"
        ),
    };
    let line = |name: &str, text: &[u8]| {
        let text = if text.is_empty() { b"none" } else { text };
        [format!("{name:<10}").as_bytes(), text].concat()
    };
    let title = format!("Send {send} of world {world} waits for your yes. Card {nth} of {of}.");
    let said = Said {
        head: [
            title.into(),
            Vec::new(),
            line("To", &[place, b", ", host].concat()),
            line("Why", why),
            line("Amount", amount.as_bytes()),
            line("Key", key),
            line("Has read", read),
        ],
        sum,
        bytes: request.len(),
        rows: rows_of(request),
    };
    Some((send, said))
}

impl Card {
    /// The owner wants to see this send.
    pub fn new(send: u32, random: Random) -> Card {
        let digits = new_digits(random);
        Card {
            send,
            digits,
            ..Card::default()
        }
    }

    /// Takes what the door says. About another send it comes too late and
    /// changes nothing. What the owner has typed so far stays when the door
    /// says the same send again, for example with new totals.
    pub fn takes(&mut self, (send, said): (u32, Said)) {
        if send == self.send {
            self.said = Some(said);
            self.top = self.top.min(self.bottom());
        }
    }

    pub fn is_there(&self) -> bool {
        self.said.is_some()
    }

    /// The first row when the last one is on the screen.
    fn bottom(&self) -> usize {
        let rows = self.said.as_ref().map_or(0, |said| said.rows.len());
        rows.saturating_sub(SEEN)
    }

    pub fn key(&mut self, key: Key, random: Random) -> End {
        let bottom = self.bottom();
        let about = |what| Put::new(what, 0).u32(self.send);
        self.wrong = false;
        match key {
            Key::Esc => return Some(None),
            Key::Char(b'n' | b'N') => return Some(Some(about(screen::DROP))),
            Key::Char(digit @ b'0'..=b'9') if self.top == bottom => {
                self.wrong = digit != self.digits[self.typed];
                self.typed += 1;
                if self.wrong {
                    (self.digits, self.typed) = (new_digits(random), 0);
                } else if self.typed == self.digits.len() {
                    let sum = &self.said.as_ref()?.sum;
                    return Some(Some(about(screen::RELEASE).raw(sum)));
                }
            }
            _ => self.top = key.moves(self.top, bottom, SEEN),
        }
        None
    }

    /// Draws rows 2 to 45. Gives the keys that work.
    pub fn draw(&self, to: &mut Grid) -> &'static str {
        let Some(said) = &self.said else {
            return "";
        };
        for (row, line) in to[2..].iter_mut().zip(&said.head) {
            text::put(&mut row[2..], line);
        }
        let (first, all) = (self.top, said.rows.len());
        let last = (first + SEEN).min(all);
        let request = format!(
            "The request, {} bytes, rows {} to {last} of {all}:",
            said.bytes,
            first + 1
        );
        text::put(&mut to[FIRST - 1][2..], request.as_bytes());
        text::put_rows(&mut to[FIRST..], 4, &said.rows[first..last]);
        to[FIRST..][..last - first]
            .iter_mut()
            .for_each(|row| row[2] = b'|');
        let digits = str::from_utf8(&self.digits).unwrap_or_default();
        let digits = match last {
            _ if last < all => {
                "Page down shows the rest. Behind it stand the digits that let it go.".into()
            }
            _ if self.wrong => {
                format!("To let it go type {digits}: That was a wrong digit. These are new ones.")
            }
            _ => format!("To let it go type {digits}: {}", &digits[..self.typed]),
        };
        text::put(&mut to[DIGITS][2..], digits.as_bytes());
        "arrows, page up and down   N = drop it   Esc = back to the list"
    }
}
