//! How long an answer is, as it says itself: with `content-length`, or in
//! chunks (RFC 9112, section 6). The sender reads nothing else of HTTP.
//!
//! An answer that is as long as it says is complete. Nobody has to wait for
//! the server to close the connection: some do it without the word that TLS
//! has for it, some much later, and most programs go away as soon as they
//! have the last byte.

use alloc::vec::Vec;

/// No useful answer has a longer line in its head.
const LINE_MOST: usize = 16 << 10;

/// Follows an answer from its first byte on.
pub struct Length {
    now: Now,
    /// The line that is being read.
    line: Vec<u8>,
    /// What the head has said about the body.
    bytes: Option<u64>,
    chunks: bool,
    /// The request was HEAD, so the answer has no body, whatever it says.
    only_head: bool,
}

enum Now {
    First,
    /// The lines behind the first one. `more`: this is no answer yet, another head follows. `body`: a body can follow.
    Head {
        more: bool,
        body: bool,
    },
    /// So many bytes of the body come next.
    Body(u64),
    /// The size of a chunk, its bytes, the empty line behind them, and what stands behind the last one.
    Size,
    Chunk(u64),
    Behind,
    Last,
    Whole,
    /// It does not say how long it is, or it says nonsense.
    Unknown,
}

impl Length {
    pub fn new(request: &[u8]) -> Length {
        Length {
            now: Now::First,
            line: Vec::new(),
            bytes: None,
            chunks: false,
            only_head: request.starts_with(b"HEAD "),
        }
    }

    /// The last byte has come.
    pub fn is_whole(&self) -> bool {
        matches!(self.now, Now::Whole)
    }

    /// More bytes must come, or the answer was cut.
    pub fn wants_more(&self) -> bool {
        !matches!(self.now, Now::Whole | Now::Unknown)
    }

    pub fn feed(&mut self, mut data: &[u8]) {
        while !data.is_empty() && self.wants_more() {
            if let Now::Body(left) | Now::Chunk(left) = &mut self.now {
                let n = (*left).min(data.len() as u64);
                *left -= n;
                data = &data[n as usize..];
                match self.now {
                    Now::Body(0) => self.now = Now::Whole,
                    Now::Chunk(0) => self.now = Now::Behind,
                    _ => {}
                }
                continue;
            }
            let end = data.iter().position(|b| *b == b'\n');
            let (part, rest) = data.split_at(end.map_or(data.len(), |at| at + 1));
            self.line.extend_from_slice(part);
            data = rest;
            if self.line.len() > LINE_MOST {
                self.now = Now::Unknown;
            } else if end.is_some() {
                let line = core::mem::take(&mut self.line);
                self.now = self.after(&line).unwrap_or(Now::Unknown);
            }
        }
    }

    /// What comes behind this line. `None`: nobody can say.
    fn after(&mut self, line: &[u8]) -> Option<Now> {
        let line = line.strip_suffix(b"\n")?;
        let line = line.strip_suffix(b"\r").unwrap_or(line);
        Some(match (&self.now, line) {
            (Now::First, _) => {
                let code = line.strip_prefix(b"HTTP/1.")?.get(2..5)?;
                (self.bytes, self.chunks) = (None, false);
                Now::Head {
                    more: code[0] == b'1',
                    body: !self.only_head && code != b"204" && code != b"304",
                }
            }
            (Now::Head { more: true, .. }, b"") => Now::First,
            (Now::Head { body: false, .. }, b"") => Now::Whole,
            (Now::Head { .. }, b"") => match (self.bytes, self.chunks) {
                (None, true) => Now::Size,
                (Some(0), false) => Now::Whole,
                (Some(n), false) => Now::Body(n),
                _ => return None,
            },
            (&Now::Head { more, body }, _) => {
                self.header(line)?;
                Now::Head { more, body }
            }
            (Now::Size, _) => match number(line.split(|b| *b == b';').next()?, 16)? {
                0 => Now::Last,
                n => Now::Chunk(n),
            },
            (Now::Behind, b"") => Now::Size,
            (Now::Last, b"") => Now::Whole,
            (Now::Last, _) => Now::Last,
            _ => return None,
        })
    }

    /// A line of the head: does it say how long the body is?
    fn header(&mut self, line: &[u8]) -> Option<()> {
        let at = line.iter().position(|b| *b == b':')?;
        let (name, value) = (&line[..at], &line[at + 1..]);
        if name.eq_ignore_ascii_case(b"content-length") {
            let n = number(value, 10)?;
            // Twice is fine, but not with two numbers.
            return (self.bytes.replace(n).unwrap_or(n) == n).then_some(());
        }
        if name.eq_ignore_ascii_case(b"transfer-encoding") {
            let first = !core::mem::replace(&mut self.chunks, true);
            return (first && value.trim_ascii().eq_ignore_ascii_case(b"chunked")).then_some(());
        }
        Some(())
    }
}

/// Digits and nothing else, with room around them.
fn number(text: &[u8], base: u32) -> Option<u64> {
    let text = core::str::from_utf8(text.trim_ascii()).ok()?;
    let all_digits = text.chars().all(|c| c.is_digit(base));
    u64::from_str_radix(text, base).ok().filter(|_| all_digits)
}
