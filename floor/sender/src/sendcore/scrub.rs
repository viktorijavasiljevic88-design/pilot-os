//! Hides the key in what a server sends back.
//!
//! An honest server may repeat its input, for example in an error message.
//! The key is then in the answer as typed, in hex or in base64, and each
//! character of these can stand there as it is or written in another way.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::iter;

/// So many characters of a key at the end of the answer are hidden too.
const TELLING: usize = 8;
/// With these begins a character that is written in another way.
const CODED: &[u8] = b"%\\&";

/// Stands in place of `length` bytes. A server has said how long its answer is,
/// and a program counts the bytes: so it stays as long as it was.
fn hidden(length: usize) -> impl Iterator<Item = u8> {
    let dots = iter::repeat(b'.');
    b"[key hidden]".iter().copied().chain(dots).take(length)
}

/// How far the key stands at some place, from "not at all" to "completely".
#[derive(PartialEq, Eq, PartialOrd, Ord)]
enum Found {
    No,
    /// The bytes end, and so many characters of it stood there.
    Part(usize),
    /// It is so many bytes long.
    Whole(usize),
}

pub struct Scrub {
    /// The key in each form that is looked for.
    key_forms: Vec<Vec<u8>>,
    /// For each character the other ways to write it.
    ways: Vec<Vec<String>>,
    /// The bytes with which a form of the key can begin.
    begins: [bool; 256],
    /// What has come and is not judged yet.
    held: Vec<u8>,
}

/// The ways to write a character: percent code, JSON and HTML.
fn ways(c: u8) -> Vec<String> {
    let mut all = Vec::from([
        format!("%{c:02x}"),
        format!("\\u{c:04x}"),
        format!("&#{c};"),
        format!("&#{c:03};"),
        format!("&#x{c:x};"),
    ]);
    if !c.is_ascii_alphanumeric() {
        all.push(format!("\\{}", c as char));
    }
    let names = [
        (b'&', "&amp;"),
        (b'<', "&lt;"),
        (b'>', "&gt;"),
        (b'"', "&quot;"),
        (b'\'', "&apos;"),
    ];
    let name = names.iter().find(|(of, _)| *of == c);
    all.extend(name.map(|(_, name)| String::from(*name)));
    all
}

/// The base64 characters that the key alone decides when `before` bytes stand
/// in front of it. The two last letters of the alphabet are `last`.
fn base64(key: &[u8], before: usize, last: [u8; 2]) -> Vec<u8> {
    let bytes = [&[0; 2][..before], key].concat();
    let six = |i: usize| {
        let at = i * 6 / 8;
        let next = bytes.get(at + 1).copied().unwrap_or(0);
        let two = u16::from_be_bytes([bytes[at], next]);
        (two >> (10 - i * 6 % 8)) as u8 & 63
    };
    let letter = |n: u8| match n {
        0..=25 => b'A' + n,
        26..=51 => b'a' + n - 26,
        52..=61 => b'0' + n - 52,
        _ => last[n as usize - 62],
    };
    ((before * 8).div_ceil(6)..bytes.len() * 8 / 6)
        .map(|i| letter(six(i)))
        .collect()
}

impl Scrub {
    pub fn new(key: &[u8]) -> Scrub {
        let hex = |upper: bool| {
            let digits = key.iter().map(|b| format!("{b:02x}"));
            let all: String = digits.collect();
            if upper { all.to_uppercase() } else { all }
        };
        let mut key_forms = Vec::from([key.to_vec(), hex(false).into(), hex(true).into()]);
        for before in 0..3 {
            key_forms.push(base64(key, before, *b"+/"));
            key_forms.push(base64(key, before, *b"-_"));
        }
        key_forms.sort();
        key_forms.dedup();
        key_forms.retain(|form| !form.is_empty());
        if cfg!(feature = "bad_scrub") {
            key_forms.clear();
        }
        let mut begins = [false; 256];
        for c in key_forms.iter().map(|form| &form[0]).chain(CODED) {
            begins[*c as usize] = !key_forms.is_empty();
        }
        Scrub {
            key_forms,
            ways: (0..=255).map(ways).collect(),
            begins,
            held: Vec::new(),
        }
    }

    /// Takes the next bytes of the answer. What is certain goes to `out`.
    pub fn feed(&mut self, b: &[u8], out: &mut Vec<u8>) {
        self.held.extend_from_slice(b);
        self.pass(false, out);
    }

    /// The answer ends here.
    pub fn end(mut self, out: &mut Vec<u8>) {
        self.pass(true, out);
    }

    fn pass(&mut self, last: bool, out: &mut Vec<u8>) {
        let mut at = 0;
        loop {
            // Bytes with which no form of the key begins go on at once.
            let rest = &self.held[at..];
            let plain = rest.iter().position(|b| self.begins[*b as usize]);
            let (plain, rest) = rest.split_at(plain.unwrap_or(rest.len()));
            out.extend_from_slice(plain);
            at += plain.len();
            if rest.is_empty() {
                break;
            }
            at += match self.look(rest) {
                Found::Whole(length) => {
                    out.extend(hidden(length));
                    length
                }
                Found::Part(_) if !last => break,
                Found::Part(n) if n >= TELLING => {
                    out.extend(hidden(rest.len()));
                    rest.len()
                }
                _ => {
                    out.push(rest[0]);
                    1
                }
            };
        }
        self.held.drain(..at);
    }

    /// Whether the key stands at the start of `b`.
    fn look(&self, b: &[u8]) -> Found {
        let forms = self.key_forms.iter().map(|form| self.stands(form, b));
        forms.max().unwrap_or(Found::No)
    }

    /// Whether this form of the key stands at the start of `b`.
    fn stands(&self, form: &[u8], b: &[u8]) -> Found {
        if form[0] != b[0] && !CODED.contains(&b[0]) {
            return Found::No;
        }
        let mut found = Found::No;
        // The places in `b` where the next character can begin. There can be
        // more than one: `\\` is one backslash in JSON, or two as they are.
        let (mut places, mut next) = (Vec::from([0]), Vec::new());
        for (n, c) in form.iter().enumerate() {
            for at in places.drain(..) {
                let rest = &b[at..];
                match rest.first() {
                    None => found = Found::Part(n),
                    Some(first) => {
                        if first == c {
                            next.push(at + 1);
                        }
                        if CODED.contains(first) {
                            for way in &self.ways[*c as usize] {
                                let there = way.len().min(rest.len());
                                if !way.as_bytes()[..there].eq_ignore_ascii_case(&rest[..there]) {
                                    continue;
                                }
                                if there < way.len() {
                                    found = Found::Part(n);
                                } else {
                                    next.push(at + there);
                                }
                            }
                        }
                    }
                }
            }
            next.sort();
            next.dedup();
            core::mem::swap(&mut places, &mut next);
        }
        places.last().map_or(found, |end| Found::Whole(*end))
    }
}
