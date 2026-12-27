//! The places that need a key, and the typing of it (contract, 13.2). A
//! typed key is sealed here at once. The door and the disk get only the
//! sealed form, which works for this one server and on this one PC.

use crate::keys::Key;
use crate::text;
use crate::view::{End, Grid, Random};
use abi::MSG_MAX;
use abi::kinds::screen;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::hint::black_box;
use rt::{Get, Put};
use seal::{To, seal};

/// So many characters a key has (13.2). A shorter one could not be found
/// again in an answer.
const LEAST: usize = 8;
const MOST: usize = 256;

#[derive(Clone)]
pub struct Place {
    pub number: u8,
    name: String,
    host: String,
    port: u16,
    trust: u8,
    pin: [u8; 32],
}

/// Reads the fields of PLACE (section 11).
pub fn read(mut get: Get) -> Option<Place> {
    let text = |get: &mut Get| Some(str::from_utf8(get.str(MSG_MAX)?).ok()?.into());
    let place = Place {
        number: get.u8()?,
        name: text(&mut get)?,
        host: text(&mut get)?,
        port: get.u16()?,
        trust: get.u8()?,
        pin: get.raw(32)?.try_into().ok()?,
    };
    get.end()?;
    Some(place)
}

/// The owner types the key of a place.
pub struct Typing {
    place: Place,
    key: Vec<u8>,
}

impl Typing {
    pub fn new(place: Place) -> Typing {
        // With all its room from the start, a key is never copied to another place in memory.
        let key = Vec::with_capacity(MOST);
        Typing { place, key }
    }

    pub fn key(&mut self, key: Key, machine_key: &[u8; 32], random: Random) -> End {
        match key {
            Key::Char(c @ 0x21..=0x7E) if self.key.len() < MOST => self.key.push(c),
            Key::Backspace => _ = self.key.pop(),
            Key::Esc => return Some(None),
            Key::Enter if self.key.len() >= LEAST => {
                let mut nonce = [0; 12];
                random(&mut nonce);
                let place = &self.place;
                let to = To {
                    place: place.number,
                    host: &place.host,
                    port: place.port,
                    trust: place.trust,
                    pin: place.pin,
                };
                let sealed = seal(machine_key, &to, nonce, &self.key);
                let m = Put::new(screen::SETKEY, 0).u8(place.number);
                return Some(Some(m.str(&sealed)));
            }
            _ => {}
        }
        None
    }

    /// Draws rows 2 to 45, with everything that the key is bound to. Gives the keys that work.
    pub fn draw(&self, to: &mut Grid) -> &'static str {
        let (place, len) = (&self.place, self.key.len());
        let pin: String = place.pin.iter().map(|b| format!("{b:02x}")).collect();
        let server = match place.trust {
            1 => "that the certificates of the public web prove".into(),
            _ => format!("whose public key has the SHA-256 {pin}"),
        };
        let lines = [
            format!("The key for {}, place {}", place.name, place.number),
            format!(
                "It is sent only to {}:{}, and only to the server",
                place.host, place.port
            ),
            server,
            String::new(),
            format!("Type it, on a US keyboard: {}", "*".repeat(len)),
            format!("{len} characters. A key has {LEAST} to {MOST}, and no spaces."),
        ];
        for (row, line) in to[4..].iter_mut().zip(lines) {
            text::put(&mut row[2..], line.as_bytes());
        }
        "Enter = keep it   Esc = leave it as it was"
    }
}

/// Nothing of a key stays in memory, also not what was taken back while typing.
impl Drop for Typing {
    fn drop(&mut self) {
        self.key.clear();
        self.key.resize(MOST, 0);
        black_box(&mut self.key);
    }
}
