//! One line of text in a fixed place, for the panic message.
//!
//! A panic must not use the heap, because the heap may be what broke. So the
//! line is built here: at most as long as SAY takes, plain ASCII only, and
//! what does not fit is cut off.

use abi::SAY_MAX;
use core::fmt;

pub struct Line {
    bytes: [u8; SAY_MAX],
    len: usize,
}

// Only the panic handler uses this, and that exists only inside Pilot OS.
#[cfg_attr(not(any(target_os = "none", test)), allow(dead_code))]
impl Line {
    pub const fn new() -> Line {
        Line {
            bytes: [0; SAY_MAX],
            len: 0,
        }
    }

    pub fn bytes(&self) -> &[u8] {
        &self.bytes[..self.len]
    }
}

impl fmt::Write for Line {
    fn write_str(&mut self, text: &str) -> fmt::Result {
        for byte in text.bytes() {
            let Some(place) = self.bytes.get_mut(self.len) else {
                break;
            };
            // A line break or another odd byte must not start a second line on COM1.
            *place = if (0x20..0x7F).contains(&byte) {
                byte
            } else {
                b'?'
            };
            self.len += 1;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::fmt::Write;

    #[test]
    fn keeps_plain_text() {
        let mut line = Line::new();
        let (file, number, message) = ("main.rs", 7, "no heap");
        write!(line, "panic at {file}:{number}: {message}").unwrap();
        assert_eq!(line.bytes(), b"panic at main.rs:7: no heap");
    }

    #[test]
    fn cuts_off_what_does_not_fit() {
        let mut line = Line::new();
        for _ in 0..50 {
            write!(line, "0123456789").unwrap();
        }
        assert_eq!(line.bytes().len(), SAY_MAX);
        assert_eq!(&line.bytes()[SAY_MAX - 10..], b"0123456789");
        write!(line, "more").unwrap();
        assert_eq!(line.bytes().len(), SAY_MAX);
    }

    #[test]
    fn stays_one_line_of_ascii() {
        let mut line = Line::new();
        write!(line, "a\nb\rc\td\x1b[2Je\u{7f}f\u{e9}g").unwrap();
        // The two bytes of the letter e with an accent become two question marks.
        assert_eq!(line.bytes(), b"a?b?c?d?[2Je?f??g");
        assert!(line.bytes().iter().all(|b| (0x20..0x7F).contains(b)));
    }
}
