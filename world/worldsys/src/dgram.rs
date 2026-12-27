//! dgram.rs: datagram sockets (UDP) between programs of the same world
//! (contract, 8.7).
//!
//! Owner: with http.rs.
//!
//! A datagram socket is a box for messages (`Post`). A message goes whole into
//! the box that has the address it is sent to, and waits there until the
//! program reads it. The boxes lie in the world kernel's own memory, which is
//! world memory, so what is on its way is in every moment.
//!
//! | The program         | Here                                                      |
//! |---------------------|-----------------------------------------------------------|
//! | `bind`              | the box gets an address                                   |
//! | sends, or `connect` | it gets a port of our choice if it has none               |
//! | `connect`           | notes where `send` goes, and whose messages the box takes |
//! | sends to a box      | the message lies in it; it is lost if the box is full     |
//! | sends to nobody     | lost; a connected socket gets "connection refused" at its next call |
//! | reads               | one message; what does not fit into its memory is lost    |
//!
//! Nothing leaves the world. The door takes HTTP requests only, so a message
//! to a place reaches nobody, and `/proc/pilot/refused` counts it. `connect`
//! to a place works all the same: the C library asks in this way which address
//! of its own it would use, and sorts what `getaddrinfo` gives by the answer.
//!
//! # Where it is simpler than Linux
//!
//! - A box holds what a box of a fresh Linux holds (`ROOM`), whatever a
//!   program sets with SO_RCVBUF. All boxes together hold at most `ALL_MOST`.
//! - There is no broadcast and no multicast, and MSG_MORE is refused.

use crate::files::{self, IoVec, Kind, Open};
use crate::http::{self, OWN_ADDRESS, Options, Socket};
use crate::linux::*;
use crate::local::{ANY, Name, PORTS, inet, is_own};
use crate::mem::Memory;
use crate::{Errno, Ino, Io, OpenId, Res, Tid, WAIT, World, calls};
use alloc::boxed::Box;
use alloc::collections::{BTreeMap, VecDeque};
use alloc::format;
use alloc::vec::Vec;

/// An address and a port. Port 0 = none yet.
type Spot = ([u8; 4], u16);

/// The longest message: what one packet of IPv4 holds.
const MESSAGE_MOST: usize = 65_507;
/// How many bytes may wait in one box, as on a fresh Linux. Each message
/// counts `EXTRA` bytes more, about what Linux counts for a small one.
pub(crate) const ROOM: usize = 212_992;
const EXTRA: usize = 768;
/// How many bytes may wait in all boxes of the world together.
const ALL_MOST: usize = 1 << 20;

const LOOPBACK: [u8; 4] = [127, 0, 0, 1];
const AF_UNSPEC: [u8; 2] = [0, 0];

struct Message {
    from: Spot,
    bytes: Vec<u8>,
}

/// What a datagram socket has. It lies in `Posts`, where the senders find it.
#[derive(Default)]
struct Post {
    own: Spot,
    /// What `bind` was asked for. The rest is ours and goes when `connect` is taken back.
    asked: Spot,
    /// Whom `connect` has named.
    peer: Option<Spot>,
    /// SO_REUSEADDR was set before `bind`.
    shares: bool,
    waiting: VecDeque<Message>,
    /// The bytes that wait, with `EXTRA` for each message.
    size: usize,
    /// "Connection refused", until a call tells it.
    error: Errno,
    /// `shutdown` was called for reading, for writing.
    no_read: bool,
    no_write: bool,
    /// When it got its port: a count.
    turn: u64,
    /// How many messages and errors have come, for edge-triggered epoll.
    came: u64,
}

/// All datagram sockets of the world.
#[derive(Default)]
pub struct Posts {
    all: BTreeMap<u32, Post>,
    /// The number of the last socket, the last turn, and the last port that was given out.
    last: u32,
    turn: u64,
    port: u16,
}

impl Posts {
    pub fn new() -> Posts {
        Posts::default()
    }

    /// How many datagram sockets there are. For tests.
    pub fn count(&self) -> usize {
        self.all.len()
    }

    fn taken(&self, (ip, port): Spot, shares: bool) -> bool {
        self.all.values().any(|p| {
            let same = p.own.1 == port && (p.own.0 == ip || p.own.0 == ANY || ip == ANY);
            same && !(shares && p.shares)
        })
    }

    fn free_port(&mut self) -> Option<u16> {
        for _ in PORTS {
            self.port = match self.port.wrapping_add(1) {
                next if PORTS.contains(&next) => next,
                _ => *PORTS.start(),
            };
            if !self.taken((ANY, self.port), false) {
                return Some(self.port);
            }
        }
        None
    }

    /// The box that gets a message: the one that names most of the two
    /// addresses, and among equals the one that got its port last.
    fn find(&mut self, from: Spot, to: Spot) -> Option<&mut Post> {
        let fits = |p: &&mut Post| {
            p.own.1 == to.1
                && (p.own.0 == to.0 || p.own.0 == ANY)
                && p.peer.is_none_or(|peer| peer == from)
        };
        let all = self.all.values_mut();
        all.filter(fits)
            .max_by_key(|p| (p.peer.is_some(), p.own.0 != ANY, p.turn))
    }

    fn size(&self) -> usize {
        self.all.values().map(|p| p.size).sum()
    }
}

/// The address of ours that a message to `to` comes from.
fn source(w: &World, to: [u8; 4]) -> Result<[u8; 4], Errno> {
    match to {
        OWN_ADDRESS => Ok(OWN_ADDRESS),
        to if is_own(to) => Ok(LOOPBACK),
        to if http::is_place(w, to) => Ok(OWN_ADDRESS),
        _ => Err(ENETUNREACH), // "any other address fails at once" (8.7)
    }
}

/// The open file of a datagram socket.
pub struct Dgram {
    ino: Ino,
    /// Its entry in `Posts.all`.
    number: u32,
    send_room: i32,
    options: Options,
}

impl Dgram {
    fn post<'a>(&self, w: &'a mut World) -> Result<&'a mut Post, Errno> {
        w.posts.all.get_mut(&self.number).ok_or(EBADF)
    }

    /// Gives it the address, with a port of our choice for port 0.
    fn take_port(&mut self, w: &mut World, (ip, port): Spot, shares: bool) -> Result<(), Errno> {
        let port = match port {
            0 => w.posts.free_port().ok_or(EADDRINUSE)?,
            port if w.posts.taken((ip, port), shares) => return Err(EADDRINUSE),
            port => port,
        };
        w.posts.turn += 1;
        let turn = w.posts.turn;
        let post = self.post(w)?;
        (post.own, post.shares, post.turn) = ((ip, port), shares, turn);
        Ok(())
    }

    /// A socket that sends has a port.
    fn need_port(&mut self, w: &mut World) -> Result<(), Errno> {
        let own = self.post(w)?.own;
        if own.1 != 0 {
            return Ok(());
        }
        self.take_port(w, own, false).map_err(|_| EAGAIN)
    }

    pub(crate) fn bind(&mut self, w: &mut World, to: &[u8]) -> Result<(), Errno> {
        let to = inet(to)?;
        if to.0 != ANY && !is_own(to.0) {
            return Err(EADDRNOTAVAIL);
        }
        if self.post(w)?.own.1 != 0 {
            return Err(EINVAL);
        }
        let shares = self.options.is_on(http::REUSE);
        self.take_port(w, to, shares)?;
        self.post(w)?.asked = to;
        Ok(())
    }

    /// Names the other end, or with the family AF_UNSPEC nobody any more.
    pub(crate) fn connect(&mut self, w: &mut World, to: &[u8]) -> Result<(), Errno> {
        if to.starts_with(&AF_UNSPEC) {
            let post = self.post(w)?;
            (post.peer, post.own) = (None, post.asked);
            return Ok(());
        }
        self.need_port(w)?;
        let (ip, port) = inet(to)?;
        let ip = if ip == ANY { LOOPBACK } else { ip };
        let ours = source(w, ip)?;
        let post = self.post(w)?;
        post.peer = Some((ip, port));
        if post.own.0 == ANY {
            post.own.0 = ours;
        }
        Ok(())
    }

    /// Sends one message to `to`, or to the one that `connect` has named.
    fn send(&mut self, w: &mut World, to: Option<Spot>, bytes: Vec<u8>) -> Result<usize, Errno> {
        self.need_port(w)?;
        let post = self.post(w)?;
        let (own, peer) = (post.own, post.peer);
        let to = match to {
            Some((_, 0)) => return Err(EINVAL),
            Some((ANY, port)) => (LOOPBACK, port),
            Some(to) => to,
            None => peer.ok_or(EDESTADDRREQ)?,
        };
        let ours = source(w, to.0)?;
        if bytes.len() > MESSAGE_MOST {
            return Err(EMSGSIZE);
        }
        let post = self.post(w)?;
        if post.no_write {
            return Err(EPIPE);
        }
        if post.error != 0 {
            return Err(core::mem::take(&mut post.error));
        }
        if !is_own(to.0) {
            calls::refused_code(w, "datagram_to_place", to.1 as u64);
        }
        let from = (if own.0 == ANY { ours } else { own.0 }, own.1);
        let n = bytes.len();
        let full = w.posts.size() + n + EXTRA > ALL_MOST || calls::heap_is_low();
        match w.posts.find(from, to) {
            Some(post) if full || post.size > ROOM => {} // lost
            Some(post) => {
                post.size += n + EXTRA;
                post.came += 1;
                post.waiting.push_back(Message { from, bytes });
            }
            None if peer == Some(to) => {
                let post = self.post(w)?;
                post.error = ECONNREFUSED;
                post.came += 1;
            }
            None => {} // lost
        }
        crate::core::changed(w);
        Ok(n)
    }

    /// Reads one message into `to`. Gives its sender and its whole length. `look` leaves it there.
    /// `Err(WAIT)` = nothing has come; `None` = nothing has come and `shutdown` ended the reading.
    fn receive(
        &mut self,
        w: &mut World,
        to: &mut [u8],
        look: bool,
    ) -> Result<Option<(Spot, usize)>, Errno> {
        let post = self.post(w)?;
        if post.error != 0 {
            return Err(core::mem::take(&mut post.error));
        }
        let Some(first) = post.waiting.front() else {
            return if post.no_read { Ok(None) } else { Err(WAIT) };
        };
        let (from, len) = (first.from, first.bytes.len());
        let n = len.min(to.len());
        to[..n].copy_from_slice(&first.bytes[..n]);
        if !look {
            post.waiting.pop_front();
            post.size -= len + EXTRA;
        }
        Ok(Some((from, len)))
    }
}

impl Open for Dgram {
    fn read(&mut self, w: &mut World, _at: Option<u64>, to: &mut [u8]) -> Io {
        match self.receive(w, to, false) {
            Ok(Some((_, len))) => Io::Done(len.min(to.len())),
            Ok(None) => Io::Done(0),
            Err(WAIT) => Io::Wait,
            Err(e) => Io::Fail(e),
        }
    }

    fn write(&mut self, w: &mut World, _at: Option<u64>, from: &[u8]) -> Io {
        match self.send(w, None, from.to_vec()) {
            Ok(n) => Io::Done(n),
            Err(e) => Io::Fail(e),
        }
    }

    fn ready(&self, w: &World) -> u32 {
        let Some(post) = w.posts.all.get(&self.number) else {
            return POLLERR;
        };
        let mut now = POLLOUT;
        if !post.waiting.is_empty() {
            now |= POLLIN;
        }
        if post.no_read {
            now |= POLLIN | POLLRDHUP;
        }
        if post.no_read && post.no_write {
            now |= POLLHUP;
        }
        if post.error != 0 {
            now |= POLLERR;
        }
        now
    }

    fn page(&mut self, _w: &mut World, _n: u64) -> Result<u32, Errno> {
        Err(ENODEV)
    }

    /// FIONREAD tells the length of the first message.
    fn ioctl(&mut self, w: &mut World, what: u32, arg: u64, m: &mut Memory) -> Result<i64, Errno> {
        if what != files::FIONREAD {
            return Err(ENOTTY);
        }
        let first = self.post(w)?.waiting.front();
        let len = first.map_or(0, |message| message.bytes.len());
        m.put(w, arg, &(len as i32).to_le_bytes())?;
        Ok(0)
    }

    fn ino(&self) -> Option<Ino> {
        Some(self.ino)
    }

    fn close(&mut self, w: &mut World) {
        w.posts.all.remove(&self.number);
        files::let_go(w, self.ino);
    }

    fn pulse(&self, w: &World) -> u64 {
        1 + w.posts.all.get(&self.number).map_or(0, |p| p.came)
    }

    fn label(&self, _w: &World) -> Vec<u8> {
        format!("socket:[{}]", self.ino).into_bytes()
    }

    fn socket(&mut self) -> Option<&mut dyn Socket> {
        Some(self)
    }
}

impl Socket for Dgram {
    fn family(&self) -> u32 {
        http::AF_INET
    }

    fn peek(&mut self, w: &mut World, to: &mut [u8]) -> Io {
        match self.receive(w, to, true) {
            Ok(Some((_, len))) => Io::Done(len.min(to.len())),
            Ok(None) => Io::Done(0),
            Err(WAIT) => Io::Wait,
            Err(e) => Io::Fail(e),
        }
    }

    fn waiting(&self, _w: &World) -> (usize, bool) {
        (0, true) // one message is all that a call gets, so none waits for more
    }

    /// Ends the waiting of a thread that reads, also when nobody is named:
    /// programs do this to wake it, and Linux does it although it answers ENOTCONN.
    fn shutdown(&mut self, w: &mut World, how: u32) -> Result<(), Errno> {
        let post = self.post(w)?;
        post.no_read |= how != 1;
        post.no_write |= how != 0;
        post.came += 1;
        let named = post.peer.is_some();
        crate::core::changed(w);
        if named { Ok(()) } else { Err(ENOTCONN) }
    }

    fn address(&self, w: &World, other: bool) -> Result<Vec<u8>, Errno> {
        let post = w.posts.all.get(&self.number).ok_or(EBADF)?;
        let (ip, port) = match other {
            true => post.peer.ok_or(ENOTCONN)?,
            false => post.own,
        };
        Ok(Name::Inet(ip, port).bytes())
    }

    fn take_error(&mut self, w: &mut World) -> Errno {
        self.post(w)
            .map_or(0, |post| core::mem::take(&mut post.error))
    }

    /// Nothing is ever held back on its way out, so the number is only kept.
    fn send_room(&mut self, _w: &mut World, set: Option<i32>) -> Option<i32> {
        if let Some(wanted) = set {
            self.send_room = wanted.clamp(2304, ROOM as i32) * 2;
        }
        Some(self.send_room)
    }

    fn options(&mut self) -> &mut Options {
        &mut self.options
    }

    fn dgram(&mut self) -> Option<&mut Dgram> {
        Some(self)
    }
}

/// A new datagram socket.
pub(crate) fn make(w: &mut World) -> Result<Box<dyn Open>, Errno> {
    let ino = w.files.make_nameless(Kind::Socket, 0o777);
    w.files.node_mut(ino)?.opened = 1;
    w.posts.last = w.posts.last.wrapping_add(1).max(1);
    let number = w.posts.last;
    w.posts.all.insert(number, Post::default());
    Ok(Box::new(Dgram {
        ino,
        number,
        send_room: ROOM as i32,
        options: Options::default(),
    }))
}

/// sendto and sendmsg: all pieces together are one message. `to`: the
/// `sockaddr`, if the program names somebody.
pub(crate) fn send(
    w: &mut World,
    t: Tid,
    id: OpenId,
    pieces: &[IoVec],
    to: Option<&Vec<u8>>,
) -> Res {
    let to = to.map(|to| inet(to)).transpose()?;
    let sum = pieces
        .iter()
        .fold(0u64, |sum, piece| sum.saturating_add(piece.len));
    // One byte too many is enough to be told that it is too long.
    let mut bytes = alloc::vec![0u8; sum.min(MESSAGE_MOST as u64 + 1) as usize];
    let space = w.space_of(t)?;
    files::gather(w, space, pieces, 0, &mut bytes)?;
    let n = http::socket_of(w, id, |socket, w| {
        socket.dgram().ok_or(ENOTSOCK)?.send(w, to, bytes)
    })?;
    Ok(n as i64)
}

/// recvfrom and recvmsg: one message into `to`. Gives its sender as `sockaddr`
/// (empty if `shutdown` ended the reading) and its whole length.
pub(crate) fn receive(
    w: &mut World,
    id: OpenId,
    to: &mut [u8],
    look: bool,
    waits: bool,
) -> Result<(Vec<u8>, usize), Errno> {
    let got = http::socket_of(w, id, |socket, w| {
        socket.dgram().ok_or(ENOTSOCK)?.receive(w, to, look)
    });
    match got {
        Ok(Some(((ip, port), len))) => Ok((Name::Inet(ip, port).bytes(), len)),
        Ok(None) if waits => Ok((Vec::new(), 0)),
        Ok(None) => Err(EAGAIN),
        Err(WAIT) if !waits => Err(EAGAIN),
        Err(e) => Err(e),
    }
}
