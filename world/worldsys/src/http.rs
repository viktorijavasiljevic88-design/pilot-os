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
//! they are. After END the program finds the end of the connection.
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
//! CONTRACT? 8.7 does not say what a program sees whose request is too long
//! or is no HTTP. The world kernel answers itself, as a server would: 413,
//! 431, 400, 501 or 505, with one line that says why. It also answers
//! `expect: 100-continue` itself, because the door gets only whole requests.
//!
//! The answer waits in world pages until the program reads it. All
//! connections share one wire, so a slow reader cannot be held back alone.
//! CONTRACT? If the world has no page left for an answer, that connection is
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
//! They work on the two kinds of sockets that exist: a connection to a place
//! (`Inet`), and one end of a `socketpair` (pipes.rs, `Pair`). Both have the
//! trait `Socket` next to `files::Open`. What is not built is refused with
//! the reason that Linux gives and is counted in `/proc/pilot/refused`:
//! families and kinds of sockets, flags, options. `bind`, `listen` and
//! `accept4` answer -38: no program outside this one could connect to it.

use crate::files::{self, IoVec, Kind, Open};
use crate::linux::*;
use crate::mem::{self, Memory};
use crate::msg::{Get, Put};
use crate::{Errno, Ino, Io, OpenId, Pid, Res, Tid, WAIT, World, calls, pipes};
use abi::kinds::world as kind;
use alloc::boxed::Box;
use alloc::collections::BTreeMap;
use alloc::format;
use alloc::vec;
use alloc::vec::Vec;

pub const AF_UNIX: u32 = 1;
const AF_INET: u32 = 2;
const SOCK_STREAM: u32 = 1;
const SOCK_NONBLOCK: u32 = O_NONBLOCK;
const SOCK_CLOEXEC: u32 = O_CLOEXEC;
const IPPROTO_TCP: u32 = 6;
const HTTP_PORT: u16 = 80;
/// The first three bytes of the address of every place. The last one is its number.
const NET: [u8; 3] = [10, 77, 0];
/// CONTRACT? 8.7 gives the world itself no address. `getsockname` of a
/// connection shows this one. No place has it: their numbers go up to 63.
const OWN_ADDRESS: [u8; 4] = [10, 77, 0, 254];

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

/// One TCP socket of a program.
struct Connection {
    /// The place at the other end. 0 = not connected.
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
    /// The number of the last connection, and the last port.
    last: u32,
    port: u16,
    /// How many requests were asked. For tests and the notes.
    pub asked: u64,
}

impl Http {
    pub fn new() -> Http {
        Http::default()
    }

    /// How many sockets there are. For tests.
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
    let answer = format!(
        "HTTP/1.1 {status}\r\ncontent-type: text/plain\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{text}",
        text.len()
    );
    bring(w, number, answer.as_bytes());
    if let Some(c) = w.http.connections.get_mut(&number) {
        c.ended = true;
    }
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

/// PART or END for one of our ASKs. `None` = no ASK with this id is open: the message is dropped.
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
    let result = get.u8()?;
    get.end()?;
    let c = w.http.connections.get_mut(&number)?;
    (c.id, c.ended, c.request) = (0, true, None);
    c.moves += 1;
    // 0 = complete, 1 = never left, 2 = unclear. CONTRACT? Section 11 does not
    // say what the program sees for 1 and 2. When a request never left, the door
    // writes the answer itself (10.5, a 502); then that answer ends well. A cut
    // line, and an end without any answer, is "connection reset".
    let good = result == 0 || (result == 1 && c.got > 0);
    if !good {
        c.error = ECONNRESET;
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

/// A TCP socket as an open file. What it is lies in `World.http`, because
/// the answers of the door must find it too.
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
        if c.place == 0 {
            return Io::Fail(ENOTCONN);
        }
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
        if c.place == 0 || c.no_write {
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
        if c.place == 0 {
            return POLLOUT | POLLHUP; // what Linux tells of a stream socket that was never connected
        }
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
        1 + self.connection(w).map_or(0, |c| c.moves)
    }

    fn label(&self, _w: &World) -> Vec<u8> {
        format!("socket:[{}]", self.ino).into_bytes()
    }

    fn socket(&mut self) -> Option<&mut dyn Socket> {
        Some(self)
    }
}

/// `struct sockaddr_in` of Linux.
fn address(ip: [u8; 4], port: u16) -> Vec<u8> {
    let mut a = vec![0u8; 16];
    a[..2].copy_from_slice(&(AF_INET as u16).to_le_bytes());
    a[2..4].copy_from_slice(&port.to_be_bytes());
    a[4..8].copy_from_slice(&ip);
    a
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
            _ if c.place == 0 => Io::Fail(ENOTCONN),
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
        if c.place == 0 {
            return Err(ENOTCONN);
        }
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
        match (c.place, other) {
            (0, true) => Err(ENOTCONN),
            (0, false) => Ok(address([0; 4], 0)),
            (place, true) => Ok(address([NET[0], NET[1], NET[2], place], HTTP_PORT)),
            (_, false) => Ok(address(OWN_ADDRESS, c.port)),
        }
    }

    fn take_error(&mut self, w: &mut World) -> Errno {
        w.http
            .connections
            .get_mut(&self.number)
            .map_or(0, |c| core::mem::take(&mut c.error))
    }

    fn connect(&mut self, w: &mut World, to: &[u8], pid: Pid) -> Result<(), Errno> {
        if to.len() < 2 {
            return Err(EINVAL);
        }
        if u16::from_le_bytes([to[0], to[1]]) as u32 != AF_INET {
            return Err(EAFNOSUPPORT);
        }
        if to.len() < 16 {
            return Err(EINVAL);
        }
        let port = u16::from_be_bytes([to[2], to[3]]);
        let step = w.procs.get(pid).map_or(0, |p| p.step);
        let c = w.http.connections.get_mut(&self.number).ok_or(EBADF)?;
        if c.place != 0 {
            return Err(EISCONN);
        }
        // "Any other address fails at once with network unreachable" (8.7).
        let place = to[7];
        let is_place = to[4..7] == NET
            && port == HTTP_PORT
            && w.core.places.iter().any(|(number, _, _)| *number == place);
        if !is_place {
            return Err(ENETUNREACH);
        }
        w.http.port = if w.http.port < 32_768 || w.http.port >= 60_999 {
            32_768
        } else {
            w.http.port + 1
        };
        (c.place, c.port, c.step) = (place, w.http.port, step);
        c.moves += 1;
        Ok(())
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
    fn connect(&mut self, _w: &mut World, _to: &[u8], _pid: Pid) -> Result<(), Errno> {
        Err(EISCONN) // the ends of a pair are joined from the start
    }
}

/// The options that a program has set on a socket: (level, name, value).
#[derive(Default)]
pub struct Options {
    set: Vec<(u32, u32, i32)>,
}

const SOL_SOCKET: u32 = 1;
const SO_REUSEADDR: u32 = 2;
const SO_TYPE: u32 = 3;
const SO_ERROR: u32 = 4;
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
/// the other end is the door of this PC, which cannot vanish without a word
/// (SO_KEEPALIVE and its times); no address of an old connection stays
/// blocked (SO_REUSEADDR). The size of the buffer for reading (SO_RCVBUF)
/// changes nothing for a pair on Linux either (unix(7)), and an answer of the
/// door waits here whatever its size. Last value: what `getsockopt` shows
/// before the option is set.
const KEPT: [(u32, u32, i32); 7] = [
    (SOL_SOCKET, SO_RCVBUF, pipes::PAIR_ROOM as i32),
    (SOL_SOCKET, SO_REUSEADDR, 0),
    (SOL_SOCKET, SO_KEEPALIVE, 0),
    (IPPROTO_TCP, TCP_NODELAY, 0),
    (IPPROTO_TCP, TCP_KEEPIDLE, 7200),
    (IPPROTO_TCP, TCP_KEEPINTVL, 75),
    (IPPROTO_TCP, TCP_KEEPCNT, 9),
];

const MSG_PEEK: u32 = 2;
const MSG_DONTWAIT: u32 = 0x40;
const MSG_WAITALL: u32 = 0x100;
const MSG_NOSIGNAL: u32 = 0x4000;
const MSG_MORE: u32 = 0x8000;
const MSG_CMSG_CLOEXEC: u32 = 0x4000_0000;

/// What `socket` and `socketpair` ask first: the family, the kind, the
/// protocol. Gives the flags (O_NONBLOCK, O_CLOEXEC).
pub fn check_kind(w: &mut World, a: &[u64; 6], family: u32) -> Result<u32, Errno> {
    let (wanted, kind, protocol) = (a[0] as u32, a[1] as u32, a[2] as u32);
    if wanted != family {
        // Also netlink: Node and npm go on without it (8.5).
        calls::refused_code(w, "socket_family", wanted as u64);
        return Err(EAFNOSUPPORT);
    }
    let flags = kind & (SOCK_NONBLOCK | SOCK_CLOEXEC);
    if kind & !flags != SOCK_STREAM {
        calls::refused_code(w, "socket_kind", (kind & !flags) as u64);
        return Err(ESOCKTNOSUPPORT);
    }
    // 0 = the usual one of the kind. For AF_UNIX the family's own number means the same.
    let usual = if family == AF_INET {
        IPPROTO_TCP
    } else {
        AF_UNIX
    };
    if protocol != 0 && protocol != usual {
        calls::refused_code(w, "socket_protocol", protocol as u64);
        return Err(EPROTONOSUPPORT);
    }
    Ok(flags)
}

/// socket: a TCP socket, or "not supported" with the reason that fits (8.5).
pub fn sys_socket(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    let flags = check_kind(w, a, AF_INET)?;
    w.http.last = w.http.last.wrapping_add(1).max(1);
    let number = w.http.last;
    let answer = pipes::make_buffer(w);
    let ino = w.files.make_nameless(Kind::Socket, 0o777);
    w.files.node_mut(ino)?.opened = 1;
    w.http.connections.insert(
        number,
        Connection {
            place: 0,
            port: 0,
            step: 0,
            bytes: Vec::new(),
            continued: false,
            request: None,
            id: 0,
            asked: false,
            got: 0,
            answer,
            ended: false,
            error: 0,
            no_read: false,
            no_write: false,
            moves: 0,
        },
    );
    let socket = Inet {
        ino,
        number,
        options: Options::default(),
    };
    let id = files::install(w, Box::new(socket), O_RDWR | flags & O_NONBLOCK);
    pipes::give_number(w, t, id, flags & O_CLOEXEC != 0)
}

/// Runs `f` with the socket behind a file number. ENOTSOCK if it is something else.
fn with_socket<R>(
    w: &mut World,
    t: Tid,
    fd: u64,
    f: impl FnOnce(&mut dyn Socket, &mut World) -> Result<R, Errno>,
) -> Result<R, Errno> {
    let id = files::open_of(w, t, fd as i32)?;
    socket_of(w, id, f)
}

fn socket_of<R>(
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

/// connect: to a place at once, to anything else never (8.7).
pub fn sys_connect(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    let len = a[2] as u32 as usize;
    if len > 128 {
        return Err(EINVAL);
    }
    let space = w.space_of(t)?;
    let mut to = vec![0u8; len];
    mem::get(w, space, a[1], &mut to)?;
    let pid = w.pid_of(t);
    with_socket(w, t, a[0], |socket, w| socket.connect(w, &to, pid))?;
    Ok(0)
}

/// Writes an answer whose room the program names: as much as fits, and the full length.
fn put_sized(w: &mut World, t: Tid, to: u64, room_at: u64, bytes: &[u8], full: bool) -> Res {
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
                SO_TYPE => return number(SOCK_STREAM as i32),
                SO_ERROR => return number(socket.take_error(w)),
                SO_DOMAIN => return number(socket.family() as i32),
                SO_PROTOCOL if socket.family() == AF_INET => return number(IPPROTO_TCP as i32),
                SO_PROTOCOL | SO_ACCEPTCONN => return number(0),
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
        let Some(kept) = KEPT.iter().find(|k| (k.0, k.1) == (level, name)) else {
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

/// Counts an option that is not built. The code is the level and the name: `sockopt 0x10007`.
fn no_option(w: &mut World, level: u32, name: u32) -> Errno {
    calls::refused_code(w, "sockopt", (level as u64) << 16 | name as u64);
    ENOPROTOOPT
}

pub fn sys_setsockopt(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    let (level, name, at, len) = (a[1] as u32, a[2] as u32, a[3], a[4] as u32);
    let known = KEPT.iter().any(|k| (k.0, k.1) == (level, name));
    let room = (level, name) == (SOL_SOCKET, SO_SNDBUF);
    // Is it a socket at all, and one that can do this?
    let can = with_socket(w, t, a[0], |socket, w| {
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

/// recvfrom and recvmsg: what the other end has sent, into pieces of memory.
fn receive(w: &mut World, t: Tid, id: OpenId, pieces: &[IoVec], flags: u32) -> Res {
    let known = MSG_PEEK | MSG_DONTWAIT | MSG_WAITALL | MSG_NOSIGNAL | MSG_CMSG_CLOEXEC;
    check_flags(w, "recv_flags", flags, known)?;
    let waits = files::flags(w, id) & O_NONBLOCK == 0 && flags & MSG_DONTWAIT == 0;
    let want = pieces
        .iter()
        .fold(0u64, |sum, piece| sum.saturating_add(piece.len));
    let mut buffer = vec![0u8; want.min(65_536) as usize];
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
    let space = w.space_of(t)?;
    let mut done = 0;
    for piece in pieces {
        let part = piece.len.min((n - done) as u64) as usize;
        mem::put(w, space, piece.base, &buffer[done..done + part])?;
        done += part;
    }
    Ok(n as i64)
}

pub fn sys_recvfrom(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    let id = files::open_of(w, t, a[0] as i32)?;
    let piece = IoVec {
        base: a[1],
        len: a[2],
    };
    let n = receive(w, t, id, &[piece], a[3] as u32)?;
    if a[4] != 0 && a[5] != 0 {
        // A stream does not say who sent the bytes: the address is empty, as on Linux.
        let space = w.space_of(t)?;
        mem::write(w, space, a[5], &0u32)?;
    }
    Ok(n)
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

/// recvmsg: like readv. No address and nothing beside the bytes comes with a
/// message, because `sendmsg` is not built: nobody can send a file number.
pub fn sys_recvmsg(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    let id = files::open_of(w, t, a[0] as i32)?;
    let space = w.space_of(t)?;
    let mut head: MsgHdr = mem::read(w, space, a[1])?;
    let pieces = files::pieces_at(w, t, head.pieces, head.count)?;
    let n = receive(w, t, id, &pieces, a[2] as u32)?;
    (head.name_len, head.control_len, head.flags) = (0, 0, 0);
    mem::write(w, space, a[1], &head)?;
    Ok(n)
}

/// sendto: a write with flags. The address is not looked at: a stream is connected already.
pub fn sys_sendto(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    let id = files::open_of(w, t, a[0] as i32)?;
    let flags = a[3] as u32;
    check_flags(
        w,
        "send_flags",
        flags,
        MSG_DONTWAIT | MSG_NOSIGNAL | MSG_MORE,
    )?;
    socket_of(w, id, |_, _| Ok(()))?;
    let piece = IoVec {
        base: a[1],
        len: a[2],
    };
    let how = files::WriteHow {
        dont_wait: flags & MSG_DONTWAIT != 0,
        no_signal: flags & MSG_NOSIGNAL != 0,
    };
    files::write_pieces(w, t, id, &[piece], None, how)
}

crate::not_yet!(sys_bind, sys_accept4, sys_listen);
