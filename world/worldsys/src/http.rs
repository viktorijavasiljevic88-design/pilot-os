//! http.rs: the network seen from inside a world (contract, 8.7), and the
//! socket calls.
//!
//! Owner: agent C (with core.rs, proc.rs, hand.rs, calls.rs).
//!
//! # A connection to a place
//!
//! The door gives the world a list of places. Place number `i` has the
//! address `10.77.0.i`, port 80, and its name in `/etc/hosts` (files.rs
//! writes that file when the list comes). A program opens a normal TCP
//! connection there and speaks plain HTTP. There is no TCP here: the world
//! kernel takes the bytes that the program writes, reads one HTTP request out
//! of them (`parse`), and sends it to the door as one ASK. The door answers
//! with PART (bytes of the answer) and END. The bytes go to the program as
//! they are. After END the program finds the end of the connection. What the
//! door says itself about a request, for example that it waits for the owner,
//! comes as OWN; the HTTP answer of 10.5 is made from it here (`words_of`).
//!
//! Every other address fails at once with "network unreachable". A name that
//! is no place is not in `/etc/hosts`, so the C library does not find it.
//!
//! | The program            | Here                                            |
//! |------------------------|-------------------------------------------------|
//! | `connect`              | is it a place? Then connected at once           |
//! | writes                 | bytes are kept until the request is whole       |
//! | the request is whole   | ASK, with the step whose command asks           |
//! | reads                  | what PART has brought; else it waits            |
//! | `close` before END     | GONE                                            |
//!
//! A request has a head of up to 16 KB, and head and body together have up
//! to 60,000 bytes. The body comes by content-length or in chunks; the chunks
//! are taken apart here, so the door gets the plain bytes.
//! A request that is too long or is no HTTP cannot be asked (8.7). The world
//! kernel answers it itself, as a server would: 413,
//! 431, 400, 501 or 505, with one line that says why. It also answers
//! `expect: 100-continue` itself, because the door gets only whole requests.
//!
//! The answer waits in world pages until the program reads it. All
//! connections share one wire, so a slow reader cannot be held back alone.
//! If the world has no page left for an answer, that connection is
//! reset; nothing else is ended for it.
//!
//! # After a put-back (contract, 8.2)
//!
//! What was on its way belongs to another time. An open read (GET, HEAD)
//! fails for its program with "connection reset". An open send is asked again
//! with `had` = how many bytes of the answer have come already, as soon as
//! the door has answered HELLO with PLACES. A request that is not whole yet
//! just goes on.
//!
//! # The socket calls
//!
//! They work on the four kinds of sockets that exist: one without another end
//! (local.rs, `Lone`), a connection to a place (`Inet`), one end of a pair
//! (pipes.rs, `Pair`), which is also what a connection between two programs of
//! the world is, and a datagram socket (dgram.rs, `Dgram`). All have the trait
//! `Socket` next to `files::Open`. What is not built is refused with the
//! reason that Linux gives and is counted in `/proc/pilot/refused`: families
//! and kinds of sockets, flags, options.

use crate::files::{self, IoVec, Open};
use crate::linux::*;
use crate::local::{self, Lone, Name};
use crate::mem::{self, Memory};
use crate::msg::{Get, Put};
use crate::{Errno, Ino, Io, OpenId, Pid, Res, Tid, WAIT, World, calls, dgram, pipes};
use abi::kinds::{fate, world as kind};
use alloc::boxed::Box;
use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

pub const AF_UNIX: u32 = 1;
pub const AF_INET: u32 = 2;
const SOCK_STREAM: u32 = 1;
pub(crate) const SOCK_DGRAM: u32 = 2;
const SOCK_NONBLOCK: u32 = O_NONBLOCK;
const SOCK_CLOEXEC: u32 = O_CLOEXEC;
const IPPROTO_TCP: u32 = 6;
const IPPROTO_UDP: u32 = 17;
const HTTP_PORT: u16 = 80;
/// The first three bytes of the address of every place. The last one is its number.
const NET: [u8; 3] = [10, 77, 0];
/// The world itself has no address. `getsockname` of a connection to a place
/// shows this one (8.7). No place has it: their numbers go up to 63.
pub const OWN_ADDRESS: [u8; 4] = [10, 77, 0, 254];

/// The longest head of a request, and the longest request with its body (8.7).
const HEAD_MOST: usize = 16_384;
const REQUEST_MOST: usize = 60_000;
/// In chunks a request takes more bytes on the line than it has. If it is not
/// whole after so many, it never will be: the bytes lie in the world kernel's
/// own heap, so there must be an end.
const LINE_MOST: usize = 8 * REQUEST_MOST;
/// `had` of a request that is asked for the first time (section 11).
const NEW: u64 = u64::MAX;

// ---------------------------------------------------------------------------
// One HTTP request out of the bytes that a program writes
// ---------------------------------------------------------------------------

/// A whole request, as ASK carries it. It is kept until the answer has ended,
/// because it may have to be asked again after a put-back.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Request {
    pub method: Vec<u8>,
    pub path: Vec<u8>,
    pub headers: Vec<(Vec<u8>, Vec<u8>)>,
    pub body: Vec<u8>,
}

impl Request {
    /// A read changes nothing at the other side; everything else is a send.
    /// (The door knows more: some POSTs only read. Here such a one counts as a send.)
    fn is_read(&self) -> bool {
        self.method == b"GET" || self.method == b"HEAD"
    }
}

/// What the bytes so far are.
#[derive(Debug, PartialEq, Eq)]
pub enum Parsed {
    /// More bytes are needed. `true`: the program waits for `100 Continue` before it sends the body.
    More(bool),
    Whole(Request),
    /// This will never be a request that can be asked: the status line, and why.
    Bad(&'static str, &'static str),
}

const TOO_LONG: Parsed = Parsed::Bad(
    "413 Content Too Large",
    "a request may have up to 60,000 bytes, with its head",
);
const HEAD_TOO_LONG: Parsed = Parsed::Bad(
    "431 Request Header Fields Too Large",
    "the head of a request may have up to 16,384 bytes",
);
const NO_HTTP: Parsed = Parsed::Bad(
    "400 Bad Request",
    "this is not an HTTP/1.1 request that can be read",
);

/// A line from byte `at` on, without its end, and where the next one starts. `None` = it is not whole yet.
fn line(bytes: &[u8], at: usize) -> Option<(&[u8], usize)> {
    let end = at + bytes.get(at..)?.iter().position(|&c| c == b'\n')?;
    let text = &bytes[at..end];
    Some((text.strip_suffix(b"\r").unwrap_or(text), end + 1))
}

/// A number of decimal or hexadecimal digits, and nothing else.
fn digits(text: &[u8], base: u32) -> Option<usize> {
    if text.is_empty() || text.len() > 9 {
        return None;
    }
    text.iter().try_fold(0usize, |n, &c| {
        Some(n * base as usize + (c as char).to_digit(base)? as usize)
    })
}

/// Reads one request from the start of `bytes` (RFC 9112). What follows it is not looked at.
pub fn parse(bytes: &[u8]) -> Parsed {
    // The first line. Empty lines before it are passed over.
    let mut at = 0;
    let first = loop {
        match line(bytes, at) {
            Some((b"", next)) => at = next,
            Some((text, next)) => {
                at = next;
                break text;
            }
            None if bytes.len() > HEAD_MOST => return HEAD_TOO_LONG,
            None => return Parsed::More(false),
        }
    };
    let mut words = first.split(|&c| c == b' ');
    let (method, target, version) = (words.next(), words.next(), words.next());
    let (Some(method), Some(target), Some(version), None) = (method, target, version, words.next())
    else {
        return NO_HTTP;
    };
    let known_method =
        (1..=16).contains(&method.len()) && method.iter().all(u8::is_ascii_uppercase);
    if !known_method || !version.starts_with(b"HTTP/") {
        return NO_HTTP;
    }
    if !version.starts_with(b"HTTP/1.") {
        return Parsed::Bad(
            "505 HTTP Version Not Supported",
            "only HTTP/1.1 is spoken here",
        );
    }
    // A program that thinks it speaks to a proxy names the whole address. The path is what counts.
    let path = match target.strip_prefix(b"http://") {
        Some(rest) => rest
            .iter()
            .position(|&c| c == b'/')
            .map_or(&b"/"[..], |slash| &rest[slash..]),
        None => target,
    };
    if path.first() != Some(&b'/') {
        return NO_HTTP;
    }
    // The head: `name: value` lines up to an empty one.
    let mut headers: Vec<(Vec<u8>, Vec<u8>)> = Vec::new();
    let (mut length, mut chunked, mut expects) = (None, false, false);
    loop {
        let (text, next) = match line(bytes, at) {
            Some(found) => found,
            None if bytes.len() > HEAD_MOST => return HEAD_TOO_LONG,
            None => return Parsed::More(false),
        };
        at = next;
        if at > HEAD_MOST {
            return HEAD_TOO_LONG;
        }
        if text.is_empty() {
            break;
        }
        let Some(colon) = text.iter().position(|&c| c == b':') else {
            return NO_HTTP;
        };
        let (name, value) = (&text[..colon], text[colon + 1..].trim_ascii());
        let plain = |c: &u8| c.is_ascii_graphic() && !b"()<>@,;:\\\"/[]?={}".contains(c);
        if name.is_empty() || !name.iter().all(plain) {
            return NO_HTTP; // also a line that goes on from the one before (starts with a blank)
        }
        if name.eq_ignore_ascii_case(b"content-length") {
            match digits(value, 10) {
                Some(n) if length.is_none_or(|before| before == n) => length = Some(n),
                _ if value.len() > 9 && value.iter().all(u8::is_ascii_digit) => return TOO_LONG,
                _ => return NO_HTTP,
            }
        } else if name.eq_ignore_ascii_case(b"transfer-encoding") {
            if !value.eq_ignore_ascii_case(b"chunked") || chunked {
                return Parsed::Bad(
                    "501 Not Implemented",
                    "of the transfer encodings only `chunked` is built",
                );
            }
            chunked = true;
        } else if name.eq_ignore_ascii_case(b"expect") {
            expects = value.eq_ignore_ascii_case(b"100-continue");
        }
        headers.push((name.to_vec(), value.to_vec()));
    }
    let head = at;
    let whole = |body: Vec<u8>, headers| {
        Parsed::Whole(Request {
            method: method.to_vec(),
            path: path.to_vec(),
            headers,
            body,
        })
    };
    if !chunked {
        let length = length.unwrap_or(0);
        if head + length > REQUEST_MOST {
            return TOO_LONG;
        }
        return match bytes.get(head..head + length) {
            Some(body) => whole(body.to_vec(), headers),
            None => Parsed::More(expects && bytes.len() == head),
        };
    }
    if length.is_some() {
        return NO_HTTP; // both at once: two readers could see two different requests
    }
    let mut body = Vec::new();
    loop {
        // `SIZE;notes`, the bytes, an empty line. A chunk of size 0 is the last; then lines up to an empty one.
        let Some((text, next)) = line(bytes, at) else {
            return if bytes.len() - at > 1024 {
                NO_HTTP
            } else {
                Parsed::More(expects && bytes.len() == head)
            };
        };
        let size = text.split(|&c| c == b';').next().unwrap_or(b"");
        let Some(size) = digits(size.trim_ascii(), 16) else {
            return NO_HTTP;
        };
        at = next;
        if size == 0 {
            loop {
                match line(bytes, at) {
                    Some((b"", _)) => return whole(body, headers),
                    Some((_, next)) if next - head <= REQUEST_MOST => at = next,
                    Some(_) => return TOO_LONG,
                    None => return Parsed::More(false),
                }
            }
        }
        if head + body.len() + size > REQUEST_MOST {
            return TOO_LONG;
        }
        let Some(part) = bytes.get(at..at + size) else {
            return Parsed::More(false);
        };
        body.extend_from_slice(part);
        match line(bytes, at + size) {
            Some((b"", next)) => at = next,
            Some(_) => return NO_HTTP,
            None => return Parsed::More(false),
        }
    }
}

// ---------------------------------------------------------------------------
// Connections
// ---------------------------------------------------------------------------

/// One connection of a program to a place.
struct Connection {
    /// The place at the other end.
    place: u8,
    /// Its port at this end, for `getsockname`.
    port: u16,
    /// The step whose command connected (a child has the step of its parent).
    step: u32,
    /// What the program has written, until it is a whole request.
    bytes: Vec<u8>,
    /// `100 Continue` was said.
    continued: bool,
    request: Option<Request>,
    /// The id of the ASK whose answer is awaited. 0 = none is open.
    id: u32,
    /// It was asked before: `had` tells the door how much of the answer has come.
    asked: bool,
    /// How many bytes of the answer have come.
    got: u64,
    /// The bytes that wait for the program, in a pipe of pipes.rs.
    answer: usize,
    /// Nothing more will come.
    ended: bool,
    /// The error that the program finds after the last byte (once).
    error: Errno,
    no_read: bool,
    no_write: bool,
    /// Counts what happens, for edge-triggered epoll.
    moves: u64,
}

#[derive(Default)]
pub struct Http {
    connections: BTreeMap<u32, Connection>,
    /// The number of the last connection.
    last: u32,
    /// How many requests were asked. For tests and the notes.
    pub asked: u64,
}

impl Http {
    pub fn new() -> Http {
        Http::default()
    }

    /// How many connections to places there are. For tests.
    pub fn count(&self) -> usize {
        self.connections.len()
    }
}

/// The door has sent its list of places (`w.core.places`): /etc/hosts
/// follows (8.6, 8.7), and requests that waited for the door are asked now.
pub fn places(w: &mut World) {
    files::places_changed(w);
    let waiting: Vec<u32> = w
        .http
        .connections
        .iter()
        .filter(|(_, c)| c.request.is_some() && c.id == 0 && !c.ended)
        .map(|(number, _)| *number)
        .collect();
    for number in waiting {
        ask(w, number);
    }
}

/// Sends the request of a connection to the door. If the door has not
/// answered HELLO yet, `places` does it later.
fn ask(w: &mut World, number: u32) {
    if !w.core.door_ready {
        return;
    }
    let id = crate::core::new_id(w);
    let Some(c) = w.http.connections.get_mut(&number) else {
        return;
    };
    let Some(r) = &c.request else { return };
    let mut m = Put::new(kind::ASK, id)
        .u32(c.step)
        .u64(if c.asked { c.got } else { NEW })
        .u8(c.place)
        .str(&r.method)
        .str(&r.path)
        .u16(r.headers.len() as u16);
    for (name, value) in &r.headers {
        m = m.str(name).str(value);
    }
    let m = m.str(&r.body).done();
    if m.len() > abi::MSG_MAX {
        // Thousands of tiny headers: each costs 8 bytes more in the message than in the head.
        c.request = None;
        return answer_self(w, number, HEAD_TOO_LONG);
    }
    (c.id, c.asked) = (id, true);
    w.http.asked += 1;
    crate::core::send(w, m);
}

/// The world kernel answers a request itself, because it can never be asked.
fn answer_self(w: &mut World, number: u32, what: Parsed) {
    let Parsed::Bad(status, why) = what else {
        return;
    };
    crate::log!("http: a request was not asked: {status}: {why}");
    let text = format!("Pilot OS: {why}.\n");
    give(w, number, status, "text/plain", &text);
}

/// A whole answer that no server has written, and the end of the connection.
fn give(w: &mut World, number: u32, status: &str, kind: &str, body: &str) {
    let length = body.len();
    let answer = format!(
        "HTTP/1.1 {status}\r\ncontent-type: {kind}\r\ncontent-length: {length}\r\nconnection: close\r\n\r\n{body}"
    );
    bring(w, number, answer.as_bytes());
    if let Some(c) = w.http.connections.get_mut(&number) {
        c.ended = true;
    }
}

/// What the door says itself about a request (OWN), as the status and the
/// JSON body that a program gets (10.5). A thing that was not done never gets
/// a success code. `None`: the door says something that nobody knows here.
fn words_of(what: u8, send: u32, text: &str) -> Option<(String, String)> {
    let mut quoted = String::new();
    for c in text.chars() {
        match c {
            '"' | '\\' => quoted.extend(['\\', c]),
            c if c.is_control() => quoted.push(' '),
            c => quoted.push(c),
        }
    }
    let again = "then run the same command again.";
    Some(match what {
        fate::HELD => (
            format!("403 Held as send {send}"),
            format!(
                r#"{{"held":{send},"say":"Waiting for the owner. Use the wait tool with number {send}, {again}"}}"#
            ),
        ),
        fate::REFUSED => (
            String::from("403 Refused"),
            format!(r#"{{"refused":"{quoted}"}}"#),
        ),
        fate::LOOKS_LIKE => {
            // The text names all of them: "it looks like send 7, 9".
            let names = text.chars().filter(|c| c.is_ascii_digit() || *c == ',');
            let (all, say) = (
                names.collect::<String>(),
                "Look at it with the sent tool. If you want to send something else, run the command again.",
            );
            (
                format!("409 Looks like send {send}"),
                format!(r#"{{"looks_like":[{all}],"say":"{say}"}}"#),
            )
        }
        fate::DONE => (
            format!("409 Done as send {send}"),
            format!(r#"{{"done":{send}}}"#),
        ),
        fate::NEVER_LEFT => (
            String::from("502 Never left"),
            format!(r#"{{"never_left":"{quoted}"}}"#),
        ),
        _ => return None,
    })
}

/// Bytes of an answer for the program. If the world has no page left for
/// them, the connection is reset.
fn bring(w: &mut World, number: u32, bytes: &[u8]) {
    let Some(c) = w.http.connections.get_mut(&number) else {
        return;
    };
    c.moves += 1;
    if c.no_read {
        return; // the program has said that it reads no more
    }
    if pipes::fill(&mut w.pipes, &mut w.mem.pages, c.answer, bytes) < bytes.len() {
        crate::log!("http: the world has no page left for an answer; the connection is reset");
        (c.ended, c.error) = (true, ECONNRESET);
        let id = core::mem::take(&mut c.id);
        if id != 0 {
            crate::core::send(w, Put::new(kind::GONE, id).done());
        }
    }
}

/// PART, END or OWN for one of our ASKs. `None` = no ASK with this id is open: the message is dropped.
pub fn message(w: &mut World, what: u16, id: u32, mut get: Get) -> Option<()> {
    let number = *w
        .http
        .connections
        .iter()
        .find(|(_, c)| c.id == id && id != 0)?
        .0;
    if what == kind::PART {
        let bytes = get.str(abi::MSG_MAX)?.to_vec();
        get.end()?;
        w.http.connections.get_mut(&number)?.got += bytes.len() as u64;
        bring(w, number, &bytes);
        return Some(());
    }
    let mut own = None;
    let result = get.u8()?;
    if what == kind::OWN {
        let (send, text) = (get.u32()?, get.str(abi::MSG_MAX)?);
        own = words_of(result, send, &String::from_utf8_lossy(text));
    }
    get.end()?;
    let c = w.http.connections.get_mut(&number)?;
    (c.id, c.request) = (0, None);
    // Words of the door never stand in the middle of an answer. An answer that
    // is not complete is "connection reset" (8.7).
    match own.filter(|_| c.got == 0) {
        Some((status, body)) => give(w, number, &status, "application/json", &body),
        None => {
            (c.ended, c.moves) = (true, c.moves + 1);
            if what == kind::OWN || result != 0 {
                c.error = ECONNRESET;
            }
        }
    }
    Some(())
}

/// The world was put back (8.2): an open read fails for its program with
/// "connection reset"; an open send is asked again when PLACES comes (`places`).
pub fn after_put_back(w: &mut World) {
    for c in w.http.connections.values_mut().filter(|c| c.id != 0) {
        c.id = 0;
        c.moves += 1;
        if c.request.as_ref().is_none_or(Request::is_read) {
            (c.ended, c.error, c.request) = (true, ECONNRESET, None);
        }
    }
}

/// The number of the place that has this address, if there is one (8.7).
pub(crate) fn place_at(w: &World, ip: [u8; 4], port: u16) -> Option<u8> {
    let known = |&(number, _, _): &(u8, _, _)| ip == [NET[0], NET[1], NET[2], number];
    (port == HTTP_PORT && w.core.places.iter().any(known)).then_some(ip[3])
}

pub(crate) fn is_place(w: &World, ip: [u8; 4]) -> bool {
    place_at(w, ip, HTTP_PORT).is_some()
}

/// A socket (its node is `ino`) becomes a connection to a place. The step is
/// that of the process that connects.
pub(crate) fn to_place(
    w: &mut World,
    ino: Ino,
    options: Options,
    place: u8,
    pid: Pid,
) -> Result<Box<dyn Open>, Errno> {
    let connection = Connection {
        place,
        port: w.local.free_port().ok_or(EADDRNOTAVAIL)?,
        step: w.procs.get(pid).map_or(0, |p| p.step),
        bytes: Vec::new(),
        continued: false,
        request: None,
        id: 0,
        asked: false,
        got: 0,
        answer: pipes::make_buffer(w),
        ended: false,
        error: 0,
        no_read: false,
        no_write: false,
        moves: 0,
    };
    w.http.last = w.http.last.wrapping_add(1).max(1);
    let number = w.http.last;
    w.http.connections.insert(number, connection);
    Ok(Box::new(Inet {
        ino,
        number,
        options,
    }))
}

/// A connection to a place as an open file. What it is lies in `World.http`,
/// because the answers of the door must find it too.
struct Inet {
    ino: Ino,
    number: u32,
    options: Options,
}

impl Inet {
    fn connection<'a>(&self, w: &'a World) -> Option<&'a Connection> {
        w.http.connections.get(&self.number)
    }
}

impl Open for Inet {
    fn read(&mut self, w: &mut World, _at: Option<u64>, to: &mut [u8]) -> Io {
        let Some(c) = w.http.connections.get_mut(&self.number) else {
            return Io::Fail(EBADF);
        };
        match pipes::drain(&mut w.pipes, &mut w.mem.pages, c.answer, to) {
            n if n > 0 || to.is_empty() => Io::Done(n),
            _ if c.error != 0 => Io::Fail(core::mem::take(&mut c.error)),
            _ if c.ended || c.no_read => Io::Done(0),
            _ => Io::Wait,
        }
    }

    fn write(&mut self, w: &mut World, _at: Option<u64>, from: &[u8]) -> Io {
        let Some(c) = w.http.connections.get_mut(&self.number) else {
            return Io::Fail(EBADF);
        };
        if c.no_write {
            return Io::Fail(EPIPE);
        }
        if c.ended {
            // The other side has closed. A program that uses a kept connection
            // again must hear "connection reset", so that it opens a new one.
            return Io::Fail(ECONNRESET);
        }
        if c.request.is_some() {
            return Io::Done(from.len()); // one request for one connection: the rest is not looked at
        }
        if calls::heap_is_low() {
            return Io::Fail(ENOMEM);
        }
        c.bytes.extend_from_slice(from);
        match parse(&c.bytes) {
            Parsed::More(_) if c.bytes.len() > LINE_MOST => {
                c.bytes = Vec::new();
                answer_self(w, self.number, TOO_LONG);
            }
            Parsed::More(waits) => {
                if waits && !c.continued {
                    c.continued = true;
                    bring(w, self.number, b"HTTP/1.1 100 Continue\r\n\r\n");
                }
            }
            Parsed::Whole(request) => {
                (c.bytes, c.request) = (Vec::new(), Some(request));
                ask(w, self.number);
            }
            bad => {
                c.bytes = Vec::new();
                answer_self(w, self.number, bad);
            }
        }
        Io::Done(from.len())
    }

    fn ready(&self, w: &World) -> u32 {
        let Some(c) = self.connection(w) else {
            return POLLNVAL;
        };
        let ended = c.ended || c.no_read;
        let mut bits = POLLOUT;
        if ended || pipes::waiting(&w.pipes, c.answer) > 0 {
            bits |= POLLIN;
        }
        if ended {
            bits |= POLLRDHUP;
        }
        if ended && c.no_write {
            bits |= POLLHUP;
        }
        if c.error != 0 {
            bits |= POLLERR | POLLHUP;
        }
        bits
    }

    fn page(&mut self, _w: &mut World, _n: u64) -> Result<u32, Errno> {
        Err(ENODEV)
    }

    fn ioctl(&mut self, w: &mut World, what: u32, arg: u64, m: &mut Memory) -> Result<i64, Errno> {
        match what {
            files::FIONREAD => {
                let answer = self.connection(w).ok_or(EBADF)?.answer;
                let len = pipes::waiting(&w.pipes, answer).min(i32::MAX as usize) as i32;
                m.put(w, arg, &len.to_le_bytes())?;
                Ok(0)
            }
            _ => Err(ENOTTY),
        }
    }

    fn ino(&self) -> Option<Ino> {
        Some(self.ino)
    }

    fn close(&mut self, w: &mut World) {
        if let Some(c) = w.http.connections.remove(&self.number) {
            pipes::give_up(w, c.answer);
            if c.id != 0 {
                // Nobody will read the rest of this answer (section 11).
                crate::core::send(w, Put::new(kind::GONE, c.id).done());
            }
        }
        files::let_go(w, self.ino);
        crate::core::changed(w);
    }

    fn pulse(&self, w: &World) -> u64 {
        2 + self.connection(w).map_or(0, |c| c.moves) // never the 1 of a socket before it is connected
    }

    fn label(&self, _w: &World) -> Vec<u8> {
        format!("socket:[{}]", self.ino).into_bytes()
    }

    fn socket(&mut self) -> Option<&mut dyn Socket> {
        Some(self)
    }
}

impl Socket for Inet {
    fn family(&self) -> u32 {
        AF_INET
    }

    fn peek(&mut self, w: &mut World, to: &mut [u8]) -> Io {
        let Some(c) = w.http.connections.get_mut(&self.number) else {
            return Io::Fail(EBADF);
        };
        match pipes::look(&w.pipes, &mut w.mem.pages, c.answer, to) {
            n if n > 0 => Io::Done(n),
            _ if c.error != 0 => Io::Fail(core::mem::take(&mut c.error)),
            _ if c.ended || c.no_read => Io::Done(0),
            _ => Io::Wait,
        }
    }

    fn waiting(&self, w: &World) -> (usize, bool) {
        self.connection(w).map_or((0, true), |c| {
            (pipes::waiting(&w.pipes, c.answer), c.ended || c.no_read)
        })
    }

    fn shutdown(&mut self, w: &mut World, how: u32) -> Result<(), Errno> {
        let c = w.http.connections.get_mut(&self.number).ok_or(EBADF)?;
        c.no_read |= how != 1;
        c.no_write |= how != 0;
        c.moves += 1;
        if how != 0 && c.request.is_none() && !c.ended {
            // The program says that nothing more comes, but its request is not whole.
            answer_self(w, self.number, NO_HTTP);
        }
        Ok(())
    }

    fn address(&self, w: &World, other: bool) -> Result<Vec<u8>, Errno> {
        let c = self.connection(w).ok_or(EBADF)?;
        let name = if other {
            Name::Inet([NET[0], NET[1], NET[2], c.place], HTTP_PORT)
        } else {
            Name::Inet(OWN_ADDRESS, c.port)
        };
        Ok(name.bytes())
    }

    fn take_error(&mut self, w: &mut World) -> Errno {
        w.http
            .connections
            .get_mut(&self.number)
            .map_or(0, |c| core::mem::take(&mut c.error))
    }

    fn options(&mut self) -> &mut Options {
        &mut self.options
    }
}

// ---------------------------------------------------------------------------
// The socket calls
// ---------------------------------------------------------------------------

/// What only a socket can do, next to what every open file can (`files::Open`).
pub trait Socket {
    /// AF_INET or AF_UNIX.
    fn family(&self) -> u32;
    /// Reads and leaves the bytes where they are (MSG_PEEK).
    fn peek(&mut self, w: &mut World, to: &mut [u8]) -> Io;
    /// How many bytes can be read now, and whether no more will come.
    fn waiting(&self, w: &World) -> (usize, bool);
    /// 0 = it reads no more, 1 = it writes no more, 2 = both.
    fn shutdown(&mut self, w: &mut World, how: u32) -> Result<(), Errno>;
    /// The address of this end, or of the other one, as `sockaddr`.
    fn address(&self, w: &World, other: bool) -> Result<Vec<u8>, Errno>;
    /// Where the kept options lie.
    fn options(&mut self) -> &mut Options;
    /// The error that SO_ERROR tells. Asking takes it away.
    fn take_error(&mut self, _w: &mut World) -> Errno {
        0
    }
    /// The process at the other end (SO_PEERCRED).
    fn peer(&self) -> Option<Pid> {
        None
    }
    /// How many bytes may wait on their way out: SO_SNDBUF. With a number it
    /// is set first. `None` = this kind of socket cannot change it.
    fn send_room(&mut self, _w: &mut World, _set: Option<i32>) -> Option<i32> {
        None
    }
    /// The socket without another end, if this is one: only it can be bound,
    /// listen, accept and connect.
    fn lone(&mut self) -> Option<&mut Lone> {
        None
    }
    /// The datagram socket, if this is one.
    fn dgram(&mut self) -> Option<&mut dgram::Dgram> {
        None
    }
}

/// The options that a program has set on a socket: (level, name, value).
#[derive(Clone, Default)]
pub struct Options {
    set: Vec<(u32, u32, i32)>,
}

impl Options {
    /// Has the program set this option, and not to 0?
    pub(crate) fn is_on(&self, (level, name): (u32, u32)) -> bool {
        let mut set = self.set.iter();
        set.any(|s| (s.0, s.1) == (level, name) && s.2 != 0)
    }
}

/// SO_REUSEADDR, as `Options::is_on` takes it.
pub(crate) const REUSE: (u32, u32) = (SOL_SOCKET, SO_REUSEADDR);

const SOL_SOCKET: u32 = 1;
const SO_REUSEADDR: u32 = 2;
const SO_TYPE: u32 = 3;
const SO_ERROR: u32 = 4;
const SO_BROADCAST: u32 = 6;
const SO_SNDBUF: u32 = 7;
const SO_RCVBUF: u32 = 8;
const SO_KEEPALIVE: u32 = 9;
const SO_PEERCRED: u32 = 17;
const SO_ACCEPTCONN: u32 = 30;
const SO_PROTOCOL: u32 = 38;
const SO_DOMAIN: u32 = 39;
const TCP_NODELAY: u32 = 1;
const TCP_KEEPIDLE: u32 = 4;
const TCP_KEEPINTVL: u32 = 5;
const TCP_KEEPCNT: u32 = 6;

/// The options that a program may set. Each asks for something that a world
/// does anyway or that cannot happen in it, so keeping the value is all the
/// work there is: bytes are never held back to be sent together (TCP_NODELAY);
/// the other end is in this PC and cannot vanish without a word
/// (SO_KEEPALIVE and its times); no address of an old connection stays
/// blocked (SO_REUSEADDR; `bind` looks at it for sockets that share one); no
/// address of a world reaches all at once (SO_BROADCAST). The size of the
/// buffer for reading (SO_RCVBUF) changes nothing for a pair on Linux either
/// (unix(7)), an answer of the door waits here whatever its size, and for
/// datagrams see dgram.rs. Last value: what `getsockopt` shows before the
/// option is set.
const KEPT: [(u32, u32, i32); 8] = [
    (SOL_SOCKET, SO_RCVBUF, pipes::PAIR_ROOM as i32),
    (SOL_SOCKET, SO_REUSEADDR, 0),
    (SOL_SOCKET, SO_KEEPALIVE, 0),
    (SOL_SOCKET, SO_BROADCAST, 0),
    (IPPROTO_TCP, TCP_NODELAY, 0),
    (IPPROTO_TCP, TCP_KEEPIDLE, 7200),
    (IPPROTO_TCP, TCP_KEEPINTVL, 75),
    (IPPROTO_TCP, TCP_KEEPCNT, 9),
];

const MSG_PEEK: u32 = 2;
const MSG_TRUNC: u32 = 0x20;
const MSG_DONTWAIT: u32 = 0x40;
const MSG_WAITALL: u32 = 0x100;
const MSG_CONFIRM: u32 = 0x800;
const MSG_NOSIGNAL: u32 = 0x4000;
const MSG_MORE: u32 = 0x8000;
const MSG_CMSG_CLOEXEC: u32 = 0x4000_0000;

/// What `socket` and `socketpair` ask first: the family, the kind, the
/// protocol. Gives the kind and the flags (O_NONBLOCK, O_CLOEXEC).
pub fn check_kind(w: &mut World, a: &[u64; 6], family: u32) -> Result<(u32, u32), Errno> {
    let (wanted, kind, protocol) = (a[0] as u32, a[1] as u32, a[2] as u32);
    if wanted != family {
        // Also netlink: Node and npm go on without it (8.5).
        calls::refused_code(w, "socket_family", wanted as u64);
        return Err(EAFNOSUPPORT);
    }
    let flags = kind & (SOCK_NONBLOCK | SOCK_CLOEXEC);
    let kind = kind & !flags;
    // 0 = the usual one of the kind. For AF_UNIX the family's own number means the same.
    let usual = match (family, kind) {
        (AF_INET, SOCK_STREAM) => IPPROTO_TCP,
        (AF_INET, SOCK_DGRAM) => IPPROTO_UDP,
        (_, SOCK_STREAM) => AF_UNIX,
        _ => {
            calls::refused_code(w, "socket_kind", kind as u64);
            return Err(ESOCKTNOSUPPORT);
        }
    };
    if protocol != 0 && protocol != usual {
        calls::refused_code(w, "socket_protocol", protocol as u64);
        return Err(EPROTONOSUPPORT);
    }
    Ok((kind, flags))
}

/// Runs `f` with the socket behind a file number. ENOTSOCK if it is something else.
pub(crate) fn with_socket<R>(
    w: &mut World,
    t: Tid,
    fd: u64,
    f: impl FnOnce(&mut dyn Socket, &mut World) -> Result<R, Errno>,
) -> Result<R, Errno> {
    let id = files::open_of(w, t, fd as i32)?;
    socket_of(w, id, f)
}

pub(crate) fn socket_of<R>(
    w: &mut World,
    id: OpenId,
    f: impl FnOnce(&mut dyn Socket, &mut World) -> Result<R, Errno>,
) -> Result<R, Errno> {
    if files::flags(w, id) & O_PATH != 0 {
        return Err(EBADF);
    }
    files::with_open(w, id, |open, w| match open.socket() {
        Some(socket) => f(socket, w),
        None => Err(ENOTSOCK),
    })?
}

/// Writes an answer whose room the program names: as much as fits, and the full length.
pub(crate) fn put_sized(
    w: &mut World,
    t: Tid,
    to: u64,
    room_at: u64,
    bytes: &[u8],
    full: bool,
) -> Res {
    let space = w.space_of(t)?;
    let room = mem::read::<i32>(w, space, room_at)?;
    let room = usize::try_from(room).map_err(|_| EINVAL)?;
    let n = room.min(bytes.len());
    mem::put(w, space, to, &bytes[..n])?;
    let told = if full { bytes.len() } else { n };
    mem::write(w, space, room_at, &(told as i32))?;
    Ok(0)
}

pub fn sys_getsockname(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    let address = with_socket(w, t, a[0], |socket, w| socket.address(w, false))?;
    put_sized(w, t, a[1], a[2], &address, true)
}

pub fn sys_getpeername(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    let address = with_socket(w, t, a[0], |socket, w| socket.address(w, true))?;
    put_sized(w, t, a[1], a[2], &address, true)
}

pub fn sys_getsockopt(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    let (level, name) = (a[1] as u32, a[2] as u32);
    let value = with_socket(w, t, a[0], |socket, w| {
        let number = |n: i32| Ok(Some(n.to_le_bytes().to_vec()));
        if level == SOL_SOCKET {
            match name {
                SO_TYPE if socket.dgram().is_some() => return number(SOCK_DGRAM as i32),
                SO_TYPE => return number(SOCK_STREAM as i32),
                SO_ERROR => return number(socket.take_error(w)),
                SO_DOMAIN => return number(socket.family() as i32),
                SO_PROTOCOL if socket.dgram().is_some() => return number(IPPROTO_UDP as i32),
                SO_PROTOCOL if socket.family() == AF_INET => return number(IPPROTO_TCP as i32),
                SO_PROTOCOL => return number(0),
                SO_ACCEPTCONN => {
                    let listens = socket.lone().is_some_and(|lone| lone.listens());
                    return number(listens as i32);
                }
                SO_SNDBUF => {
                    let room = socket.send_room(w, None);
                    return number(room.unwrap_or(pipes::PAIR_ROOM as i32));
                }
                SO_PEERCRED if let Some(pid) = socket.peer() => {
                    // The process, its user and its group.
                    let mut facts = pid.to_le_bytes().to_vec();
                    facts.resize(12, 0);
                    return Ok(Some(facts));
                }
                _ => {}
            }
        }
        let Some(kept) = kept(socket, level, name) else {
            return Ok(None);
        };
        let set = &socket.options().set;
        let found = set.iter().find(|s| (s.0, s.1) == (level, name));
        number(found.unwrap_or(kept).2)
    })?;
    let Some(value) = value else {
        return Err(no_option(w, level, name));
    };
    put_sized(w, t, a[3], a[4], &value, false)
}

/// The entry of an option in `KEPT`. A datagram socket has none of the options of TCP.
fn kept(socket: &mut dyn Socket, level: u32, name: u32) -> Option<&'static (u32, u32, i32)> {
    if level == IPPROTO_TCP && socket.dgram().is_some() {
        return None;
    }
    KEPT.iter().find(|k| (k.0, k.1) == (level, name))
}

/// Counts an option that is not built. The code is the level and the name: `sockopt 0x10007`.
fn no_option(w: &mut World, level: u32, name: u32) -> Errno {
    calls::refused_code(w, "sockopt", (level as u64) << 16 | name as u64);
    ENOPROTOOPT
}

pub fn sys_setsockopt(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    let (level, name, at, len) = (a[1] as u32, a[2] as u32, a[3], a[4] as u32);
    let room = (level, name) == (SOL_SOCKET, SO_SNDBUF);
    // Is it a socket at all, and one that can do this?
    let can = with_socket(w, t, a[0], |socket, w| {
        let known = kept(socket, level, name).is_some();
        Ok(known || (room && socket.send_room(w, None).is_some()))
    })?;
    if !can {
        return Err(no_option(w, level, name));
    }
    if len < 4 {
        return Err(EINVAL);
    }
    let space = w.space_of(t)?;
    let mut value: i32 = mem::read(w, space, at)?;
    if name == SO_RCVBUF && level == SOL_SOCKET {
        value = value.clamp(1152, pipes::PAIR_ROOM as i32) * 2; // Linux keeps twice what was asked for
    }
    if room {
        with_socket(w, t, a[0], |socket, w| Ok(socket.send_room(w, Some(value))))?;
        return Ok(0);
    }
    with_socket(w, t, a[0], |socket, _| {
        let set = &mut socket.options().set;
        set.retain(|s| (s.0, s.1) != (level, name));
        set.push((level, name, value));
        Ok(0)
    })
}

pub fn sys_shutdown(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    if a[1] as u32 > 2 {
        return Err(EINVAL);
    }
    with_socket(w, t, a[0], |socket, w| socket.shutdown(w, a[1] as u32))?;
    Ok(0)
}

/// Flags of a socket call that are not built: refused, and counted.
fn check_flags(w: &mut World, call: &'static str, flags: u32, known: u32) -> Result<(), Errno> {
    if flags & !known == 0 {
        return Ok(());
    }
    calls::refused_code(w, call, (flags & !known) as u64);
    Err(EINVAL)
}

fn is_dgram(w: &mut World, id: OpenId) -> Result<bool, Errno> {
    socket_of(w, id, |socket, _| Ok(socket.dgram().is_some()))
}

/// What recvfrom and recvmsg give.
#[derive(Default)]
struct Received {
    /// What the call answers.
    count: i64,
    /// The sender of a datagram, as `sockaddr`. A stream does not say who sent
    /// the bytes: the address is empty, as on Linux.
    from: Vec<u8>,
    /// Not all of the datagram had room.
    cut: bool,
}

/// recvfrom and recvmsg: what the other end has sent, into pieces of memory.
fn receive(
    w: &mut World,
    t: Tid,
    id: OpenId,
    pieces: &[IoVec],
    flags: u32,
) -> Result<Received, Errno> {
    let dgram = is_dgram(w, id)?;
    let more = if dgram { MSG_TRUNC } else { 0 };
    let known = MSG_PEEK | MSG_DONTWAIT | MSG_WAITALL | MSG_NOSIGNAL | MSG_CMSG_CLOEXEC | more;
    check_flags(w, "recv_flags", flags, known)?;
    let waits = files::flags(w, id) & O_NONBLOCK == 0 && flags & MSG_DONTWAIT == 0;
    let want = pieces
        .iter()
        .fold(0u64, |sum, piece| sum.saturating_add(piece.len));
    let mut buffer = vec![0u8; want.min(65_536) as usize];
    if dgram {
        let (from, len) = dgram::receive(w, id, &mut buffer, flags & MSG_PEEK != 0, waits)?;
        let n = len.min(buffer.len());
        scatter(w, t, pieces, &buffer[..n])?;
        let told = if flags & MSG_TRUNC != 0 { len } else { n };
        return Ok(Received {
            count: told as i64,
            from,
            cut: n < len,
        });
    }
    let got = socket_of(w, id, |socket, w| {
        let (there, ended) = socket.waiting(w);
        if flags & MSG_WAITALL != 0 && waits && there < buffer.len() && !ended {
            return Ok(Io::Wait);
        }
        Ok(if flags & MSG_PEEK != 0 {
            socket.peek(w, &mut buffer)
        } else {
            Io::Done(usize::MAX) // a plain read, below
        })
    })?;
    let got = if got == Io::Done(usize::MAX) {
        files::read(w, id, None, &mut buffer)
    } else {
        got
    };
    let n = match got {
        Io::Done(n) => n,
        Io::Wait if waits => return Err(WAIT),
        Io::Wait => return Err(EAGAIN),
        Io::Fail(e) => return Err(e),
    };
    scatter(w, t, pieces, &buffer[..n])?;
    Ok(Received {
        count: n as i64,
        ..Received::default()
    })
}

/// Writes bytes into pieces of a program's memory, one after the other.
fn scatter(w: &mut World, t: Tid, pieces: &[IoVec], bytes: &[u8]) -> Result<(), Errno> {
    let space = w.space_of(t)?;
    let mut done = 0;
    for piece in pieces {
        let part = piece.len.min((bytes.len() - done) as u64) as usize;
        mem::put(w, space, piece.base, &bytes[done..done + part])?;
        done += part;
    }
    Ok(())
}

pub fn sys_recvfrom(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    let id = files::open_of(w, t, a[0] as i32)?;
    let piece = IoVec {
        base: a[1],
        len: a[2],
    };
    let got = receive(w, t, id, &[piece], a[3] as u32)?;
    if a[4] != 0 && a[5] != 0 {
        put_sized(w, t, a[4], a[5], &got.from, true)?;
    }
    Ok(got.count)
}

/// `struct msghdr` of Linux.
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct MsgHdr {
    name: u64,
    name_len: u64,
    pieces: u64,
    count: u64,
    control: u64,
    control_len: u64,
    flags: u64,
}

/// recvmsg: like readv, with the sender of a datagram. Nothing beside the
/// bytes comes with a message, because `sendmsg` refuses to send anything else.
pub fn sys_recvmsg(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    let id = files::open_of(w, t, a[0] as i32)?;
    let space = w.space_of(t)?;
    let mut head: MsgHdr = mem::read(w, space, a[1])?;
    let pieces = files::pieces_at(w, t, head.pieces, head.count)?;
    let got = receive(w, t, id, &pieces, a[2] as u32)?;
    if head.name != 0 {
        let n = got.from.len().min(head.name_len as u32 as usize);
        mem::put(w, space, head.name, &got.from[..n])?;
        head.name_len = got.from.len() as u64;
    }
    head.flags = if got.cut { MSG_TRUNC as u64 } else { 0 };
    head.control_len = 0;
    mem::write(w, space, a[1], &head)?;
    Ok(got.count)
}

/// sendto: a write with flags. The address is for datagrams; a stream is connected already.
pub fn sys_sendto(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    let id = files::open_of(w, t, a[0] as i32)?;
    let piece = IoVec {
        base: a[1],
        len: a[2],
    };
    if is_dgram(w, id)? {
        return send_message(w, t, id, &[piece], (a[4], a[5]), a[3] as u32);
    }
    let how = send_how(w, id, a[3] as u32)?;
    files::write_pieces(w, t, id, &[piece], None, how)
}

/// sendto and sendmsg for a datagram. `to`: where the address lies and how
/// long it is. It never waits, so MSG_DONTWAIT changes nothing; and there is
/// no table of neighbours that MSG_CONFIRM could keep fresh.
fn send_message(
    w: &mut World,
    t: Tid,
    id: OpenId,
    pieces: &[IoVec],
    (at, len): (u64, u64),
    flags: u32,
) -> Res {
    let known = MSG_DONTWAIT | MSG_NOSIGNAL | MSG_CONFIRM;
    check_flags(w, "send_flags", flags, known)?;
    let to = match at {
        0 => Vec::new(),
        at => local::address_at(w, t, at, len)?,
    };
    dgram::send(w, t, id, pieces, (at != 0).then_some(&to))
}

/// The flags of sendto and sendmsg, for a file number that must be a socket.
fn send_how(w: &mut World, id: OpenId, flags: u32) -> Result<files::WriteHow, Errno> {
    let known = MSG_DONTWAIT | MSG_NOSIGNAL | MSG_MORE;
    check_flags(w, "send_flags", flags, known)?;
    socket_of(w, id, |_, _| Ok(()))?;
    Ok(files::WriteHow {
        dont_wait: flags & MSG_DONTWAIT != 0,
        no_signal: flags & MSG_NOSIGNAL != 0,
    })
}

/// sendmsg: like writev with flags. What a program wants to send beside the
/// bytes, for example a file number, is refused and counted.
pub fn sys_sendmsg(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    let id = files::open_of(w, t, a[0] as i32)?;
    let space = w.space_of(t)?;
    let head: MsgHdr = mem::read(w, space, a[1])?;
    if head.control != 0 && head.control_len != 0 {
        // `struct cmsghdr`: the length (8 bytes), the level and the kind (4 each).
        let kind: [u32; 2] = mem::read(w, space, head.control.wrapping_add(8))?;
        let code = (kind[0] as u64) << 16 | kind[1] as u64;
        calls::refused_code(w, "sendmsg_beside", code);
        return Err(EINVAL);
    }
    let pieces = files::pieces_at(w, t, head.pieces, head.count)?;
    if is_dgram(w, id)? {
        let to = (head.name, head.name_len);
        return send_message(w, t, id, &pieces, to, a[2] as u32);
    }
    let how = send_how(w, id, a[2] as u32)?;
    files::write_pieces(w, t, id, &pieces, None, how)
}
