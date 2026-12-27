//! local.rs: sockets without another end, and connections between programs of
//! the same world (contract, 8.7).
//!
//! Owner: with http.rs.
//!
//! `socket` makes a socket without another end (`Lone`). `bind` gives it an
//! address, and `listen` lets others come. What `connect` makes of it depends
//! on the address:
//!
//! | `connect` to          | The open file is then            |
//! |-----------------------|----------------------------------|
//! | a socket that listens | one end of a pair (`pipes::Pair`)|
//! | a place               | a connection to it (`http::Inet`)|
//!
//! Its file numbers, its flags and its entries in epoll sets stay as they are
//! (`files::exchange`). A datagram socket stays what it is; dgram.rs has it.
//!
//! There is no TCP here. A connection is two pipes, as for `socketpair`, and
//! it is there as soon as `connect` has found who listens: the other end waits
//! in the list of that socket until `accept` takes it. Nothing of this leaves
//! the world, so the door hears nothing of it. And because all of it lies in
//! world memory, a server, its clients and what is on its way between them
//! are in every moment.
//!
//! # Addresses
//!
//! - **TCP.** The world is alone, so its own addresses all lead back to it:
//!   127.0.0.0/8 and the one that `getsockname` shows (8.7). A socket that is
//!   bound to 0.0.0.0 hears on all of them. There is no IPv6: programs that
//!   try it first are told so and take IPv4.
//! - **Unix.** A path, which `bind` makes as a node of the tree, or a name
//!   without a file (its first byte is 0).
//!
//! # Where it is simpler than Linux
//!
//! - The number that `listen` gets is not looked at: up to `WAIT_MOST` may wait.
//! - `connect` never says "in progress": it is done at once, or refused.
//! - Unix sockets are streams only. A closed port is free again at once.

use crate::files::{self, Kind, Open};
use crate::http::{self, AF_INET, AF_UNIX, OWN_ADDRESS, Options, Socket};
use crate::linux::*;
use crate::mem::{self, Memory};
use crate::pipes::{self, Pair};
use crate::{Errno, Ino, Io, Pid, Res, Tid, WAIT, World, dgram};
use alloc::boxed::Box;
use alloc::collections::{BTreeMap, VecDeque};
use alloc::format;
use alloc::vec::Vec;

/// How many connections may wait for `accept` at one socket: what Linux allows at most.
const WAIT_MOST: usize = 4096;
/// All addresses of the world.
pub(crate) const ANY: [u8; 4] = [0; 4];
/// The ports that are given out when a program names none.
pub(crate) const PORTS: core::ops::RangeInclusive<u16> = 32_768..=60_999;
/// The longest address that a program can give (`sockaddr_storage`), and the longest path of a Unix socket.
const ADDRESS_MOST: usize = 128;
const UNIX_MOST: usize = 108;

/// The address of one end of a connection.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Name {
    Inet([u8; 4], u16),
    /// The bytes of a path with the zero behind it, or a name that starts with a zero. Empty = it has none.
    Unix(Vec<u8>),
}

impl Name {
    /// As Linux writes it: `sockaddr_in` or `sockaddr_un`.
    pub fn bytes(&self) -> Vec<u8> {
        let (family, rest) = match self {
            Name::Inet(ip, port) => {
                let rest = [&port.to_be_bytes()[..], ip, &[0; 8]].concat();
                (AF_INET, rest)
            }
            Name::Unix(name) => (AF_UNIX, name.clone()),
        };
        [&(family as u16).to_le_bytes()[..], &rest].concat()
    }

    pub fn family(&self) -> u32 {
        match self {
            Name::Inet(..) => AF_INET,
            Name::Unix(_) => AF_UNIX,
        }
    }
}

/// What an address leads to.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Key {
    Port([u8; 4], u16),
    /// The node that `bind` has made. Its number is never used again (files.rs).
    Node(Ino),
    /// A Unix name without a file.
    Word(Vec<u8>),
}

/// An address that a socket has taken with `bind` or `listen`.
struct Bound {
    key: Key,
    name: Name,
    /// SO_REUSEADDR was set before.
    shares: bool,
    /// The process that listens, for SO_PEERCRED.
    pid: Pid,
    /// The ends that wait for `accept`. `None` = nobody listens there yet.
    waiting: Option<VecDeque<Pair>>,
    /// How many have come, for edge-triggered epoll.
    came: u64,
}

#[derive(Default)]
pub struct Local {
    bound: BTreeMap<u32, Bound>,
    /// The number of the last entry, and the last port that was given out.
    last: u32,
    port: u16,
}

impl Local {
    pub fn new() -> Local {
        Local::default()
    }

    /// How many addresses are taken. For tests.
    pub fn count(&self) -> usize {
        self.bound.len()
    }

    /// Is the address taken for a socket that wants to `bind`?
    fn taken(&self, key: &Key, shares: bool) -> bool {
        self.bound.values().any(|b| {
            let same = match (&b.key, key) {
                (Key::Port(a, one), Key::Port(b, other)) => {
                    one == other && (a == b || *a == ANY || *b == ANY)
                }
                (one, other) => one == other,
            };
            // Linux lets sockets that ask for it share a port as long as none listens.
            same && !(shares && b.shares && b.waiting.is_none())
        })
    }

    /// A port that nobody has bound.
    pub fn free_port(&mut self) -> Option<u16> {
        for _ in PORTS {
            self.port = match self.port.wrapping_add(1) {
                next if PORTS.contains(&next) => next,
                _ => *PORTS.start(),
            };
            if !self.taken(&Key::Port(ANY, self.port), false) {
                return Some(self.port);
            }
        }
        None
    }

    fn take(&mut self, key: Key, name: Name, shares: bool) -> u32 {
        self.last = self.last.wrapping_add(1).max(1);
        let bound = Bound {
            key,
            name,
            shares,
            pid: 0,
            waiting: None,
            came: 0,
        };
        self.bound.insert(self.last, bound);
        self.last
    }

    /// The socket that listens at an address: its number.
    fn listener(&self, key: &Key) -> Option<u32> {
        let hears = |b: &Bound| match (&b.key, key) {
            (Key::Port(ip, one), Key::Port(to, other)) => one == other && (ip == to || *ip == ANY),
            (one, other) => one == other,
        };
        let mut found = self.bound.iter();
        found
            .find(|(_, b)| b.waiting.is_some() && hears(b))
            .map(|(number, _)| *number)
    }
}

/// A socket without another end: a new one, one with an address, or one that listens.
pub struct Lone {
    ino: Ino,
    /// Its address; without one, what Linux shows then.
    name: Name,
    /// Its entry in `Local.bound`. 0 = it has no address.
    number: u32,
    listens: bool,
    options: Options,
}

impl Lone {
    pub fn listens(&self) -> bool {
        self.listens
    }

    fn is_tcp(&self) -> bool {
        self.name.family() == AF_INET
    }

    /// Gives it an address of its own choice or of ours (port 0).
    fn bind(&mut self, w: &mut World, t: Tid, to: &[u8]) -> Result<(), Errno> {
        if self.number != 0 {
            return Err(EINVAL);
        }
        let shares = self.options.is_on(http::REUSE);
        let (key, name) = if self.is_tcp() {
            let (ip, mut port) = inet(to)?;
            if ip != ANY && !is_own(ip) {
                return Err(EADDRNOTAVAIL);
            }
            if port == 0 {
                port = w.local.free_port().ok_or(EADDRINUSE)?;
            } else if w.local.taken(&Key::Port(ip, port), shares) {
                return Err(EADDRINUSE);
            }
            (Key::Port(ip, port), Name::Inet(ip, port))
        } else {
            let (name, path) = unix(to)?;
            let key = match path {
                // The name must be free: whoever starts again takes the old one away first.
                Some(path) => Key::Node(
                    files::make_socket_name(w, t, &path)
                        .map_err(|e| if e == EEXIST { EADDRINUSE } else { e })?,
                ),
                None => Key::Word(name.clone()),
            };
            if w.local.taken(&key, false) {
                return Err(EADDRINUSE);
            }
            (key, Name::Unix(name))
        };
        self.number = w.local.take(key, name.clone(), shares);
        self.name = name;
        Ok(())
    }

    fn listen(&mut self, w: &mut World, t: Tid) -> Result<(), Errno> {
        if self.number == 0 {
            if !self.is_tcp() {
                return Err(EINVAL);
            }
            self.bind(w, t, &Name::Inet(ANY, 0).bytes())?;
        }
        if self.listens {
            return Ok(()); // only the number that may wait would change
        }
        let key = w.local.bound.get(&self.number).ok_or(EBADF)?.key.clone();
        if w.local.listener(&key).is_some() {
            return Err(EADDRINUSE); // two that share the address; only one can listen
        }
        let pid = w.pid_of(t);
        let bound = w.local.bound.get_mut(&self.number).ok_or(EBADF)?;
        (bound.pid, bound.waiting) = (pid, Some(VecDeque::new()));
        self.listens = true;
        Ok(())
    }

    /// Makes the connection: gives the open file that this socket becomes.
    fn connect(&mut self, w: &mut World, t: Tid, to: &[u8]) -> Result<Box<dyn Open>, Errno> {
        if self.listens {
            return Err(if self.is_tcp() { EISCONN } else { EINVAL });
        }
        let pid = w.pid_of(t);
        let (key, there) = if self.is_tcp() {
            let (ip, port) = inet(to)?;
            if let Some(place) = http::place_at(w, ip, port) {
                self.forget(w);
                let options = core::mem::take(&mut self.options);
                return http::to_place(w, self.ino, options, place, pid);
            }
            let ip = if ip == ANY { [127, 0, 0, 1] } else { ip };
            if !is_own(ip) {
                return Err(ENETUNREACH); // "any other address fails at once" (8.7)
            }
            (Key::Port(ip, port), Name::Inet(ip, port))
        } else {
            match unix(to)? {
                (name, Some(path)) => (
                    Key::Node(files::socket_name(w, t, &path)?),
                    Name::Unix(name),
                ),
                (name, None) => (Key::Word(name.clone()), Name::Unix(name)),
            }
        };
        let number = w.local.listener(&key).ok_or(ECONNREFUSED)?;
        let bound = w.local.bound.get(&number).ok_or(ECONNREFUSED)?;
        if bound.waiting.as_ref().is_none_or(|q| q.len() >= WAIT_MOST) {
            return Err(ECONNREFUSED);
        }
        // A Unix socket is known by the name that it was bound to, however this path was written.
        let there = match &bound.name {
            Name::Inet(..) => there,
            name => name.clone(),
        };
        let pids = [pid, bound.pid];
        let own = match (&self.name, &there) {
            (Name::Inet(ip, port), Name::Inet(to, _)) => {
                let ip = match *ip {
                    ANY if *to == OWN_ADDRESS => OWN_ADDRESS,
                    ANY => [127, 0, 0, 1],
                    ip => ip,
                };
                let port = match *port {
                    0 => w.local.free_port().ok_or(EADDRNOTAVAIL)?,
                    port => port,
                };
                Name::Inet(ip, port)
            }
            (name, _) => name.clone(),
        };
        let options = core::mem::take(&mut self.options);
        let [near, far] = pipes::join(w, self.ino, [own, there], pids, options);
        let bound = w.local.bound.get_mut(&number).ok_or(ECONNREFUSED)?;
        bound.came += 1;
        bound.waiting.as_mut().ok_or(ECONNREFUSED)?.push_back(far);
        self.forget(w);
        Ok(Box::new(near))
    }

    /// Its address is free again. Who still waits there finds "connection reset".
    fn forget(&mut self, w: &mut World) {
        let number = core::mem::take(&mut self.number);
        let bound = w.local.bound.remove(&number);
        for mut end in bound.and_then(|b| b.waiting).into_iter().flatten() {
            end.leave(w, true);
        }
    }
}

impl Open for Lone {
    fn read(&mut self, _w: &mut World, _at: Option<u64>, _to: &mut [u8]) -> Io {
        Io::Fail(if self.is_tcp() { ENOTCONN } else { EINVAL })
    }

    fn write(&mut self, _w: &mut World, _at: Option<u64>, _from: &[u8]) -> Io {
        Io::Fail(if self.is_tcp() { EPIPE } else { ENOTCONN })
    }

    fn ready(&self, w: &World) -> u32 {
        if !self.listens {
            return POLLOUT | POLLHUP; // what Linux tells of a stream socket that was never connected
        }
        let waiting = w
            .local
            .bound
            .get(&self.number)
            .and_then(|b| b.waiting.as_ref());
        match waiting {
            Some(waiting) if !waiting.is_empty() => POLLIN,
            _ => 0,
        }
    }

    fn page(&mut self, _w: &mut World, _n: u64) -> Result<u32, Errno> {
        Err(ENODEV)
    }

    fn ioctl(&mut self, w: &mut World, what: u32, arg: u64, m: &mut Memory) -> Result<i64, Errno> {
        match what {
            files::FIONREAD if self.listens => Err(EINVAL),
            files::FIONREAD => {
                m.put(w, arg, &0i32.to_le_bytes())?;
                Ok(0)
            }
            _ => Err(ENOTTY),
        }
    }

    fn ino(&self) -> Option<Ino> {
        Some(self.ino)
    }

    fn close(&mut self, w: &mut World) {
        self.forget(w);
        files::let_go(w, self.ino);
        crate::core::changed(w);
    }

    fn pulse(&self, w: &World) -> u64 {
        1 + w.local.bound.get(&self.number).map_or(0, |b| b.came)
    }

    fn label(&self, _w: &World) -> Vec<u8> {
        format!("socket:[{}]", self.ino).into_bytes()
    }

    fn socket(&mut self) -> Option<&mut dyn Socket> {
        Some(self)
    }
}

impl Socket for Lone {
    fn family(&self) -> u32 {
        self.name.family()
    }

    fn peek(&mut self, w: &mut World, to: &mut [u8]) -> Io {
        self.read(w, None, to)
    }

    fn waiting(&self, _w: &World) -> (usize, bool) {
        (0, true)
    }

    /// Only a socket that listens has something to end: so a program wakes
    /// its thread that waits in `accept`.
    fn shutdown(&mut self, w: &mut World, how: u32) -> Result<(), Errno> {
        if !self.listens {
            return Err(ENOTCONN);
        }
        if how != 1 {
            self.forget(w);
            self.listens = false;
        }
        Ok(())
    }

    fn address(&self, _w: &World, other: bool) -> Result<Vec<u8>, Errno> {
        if other {
            Err(ENOTCONN)
        } else {
            Ok(self.name.bytes())
        }
    }

    fn options(&mut self) -> &mut Options {
        &mut self.options
    }

    fn lone(&mut self) -> Option<&mut Lone> {
        Some(self)
    }
}

/// Does this address belong to the world itself?
pub(crate) fn is_own(ip: [u8; 4]) -> bool {
    ip[0] == 127 || ip == OWN_ADDRESS
}

/// Address and port out of a `sockaddr_in`.
pub(crate) fn inet(a: &[u8]) -> Result<([u8; 4], u16), Errno> {
    if a.len() < 2 {
        return Err(EINVAL);
    }
    if u16::from_le_bytes([a[0], a[1]]) as u32 != AF_INET {
        return Err(EAFNOSUPPORT);
    }
    if a.len() < 16 {
        return Err(EINVAL);
    }
    let port = u16::from_be_bytes([a[2], a[3]]);
    Ok(([a[4], a[5], a[6], a[7]], port))
}

/// The name in a `sockaddr_un`, and the path if it is one.
fn unix(a: &[u8]) -> Result<(Vec<u8>, Option<Vec<u8>>), Errno> {
    if !(3..=UNIX_MOST + 2).contains(&a.len()) || u16::from_le_bytes([a[0], a[1]]) as u32 != AF_UNIX
    {
        return Err(EINVAL);
    }
    let name = &a[2..];
    if name[0] == 0 {
        return Ok((name.to_vec(), None));
    }
    let end = name.iter().position(|&c| c == 0).unwrap_or(name.len());
    let path = &name[..end];
    Ok(([path, &[0]].concat(), Some(path.to_vec())))
}

/// The address that a program gives to `bind`, `connect` or `sendto`.
pub(crate) fn address_at(w: &mut World, t: Tid, at: u64, len: u64) -> Result<Vec<u8>, Errno> {
    let len = len as u32 as usize;
    if len > ADDRESS_MOST {
        return Err(EINVAL);
    }
    let space = w.space_of(t)?;
    let mut address = alloc::vec![0u8; len];
    mem::get(w, space, at, &mut address)?;
    Ok(address)
}

/// socket: a TCP, a UDP or a Unix socket, or "not supported" with the reason that fits (8.5).
pub fn sys_socket(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    let (family, name) = match a[0] as u32 {
        AF_UNIX => (AF_UNIX, Name::Unix(Vec::new())),
        _ => (AF_INET, Name::Inet(ANY, 0)),
    };
    let (kind, flags) = http::check_kind(w, a, family)?;
    let socket = if kind == http::SOCK_DGRAM {
        dgram::make(w)?
    } else {
        let ino = w.files.make_nameless(Kind::Socket, 0o777);
        w.files.node_mut(ino)?.opened = 1;
        Box::new(Lone {
            ino,
            name,
            number: 0,
            listens: false,
            options: Options::default(),
        })
    };
    let id = files::install(w, socket, O_RDWR | flags & O_NONBLOCK);
    pipes::give_number(w, t, id, flags & O_CLOEXEC != 0)
}

pub fn sys_bind(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    let to = address_at(w, t, a[1], a[2])?;
    http::with_socket(w, t, a[0], |socket, w| match socket.dgram() {
        Some(dgram) => dgram.bind(w, &to),
        None => socket.lone().ok_or(EINVAL)?.bind(w, t, &to),
    })?;
    Ok(0)
}

/// Nobody comes to a datagram socket.
fn streams_only(socket: &mut dyn Socket) -> Result<(), Errno> {
    match socket.dgram() {
        Some(_) => Err(EOPNOTSUPP),
        None => Ok(()),
    }
}

pub fn sys_listen(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    http::with_socket(w, t, a[0], |socket, w| {
        streams_only(socket)?;
        socket.lone().ok_or(EINVAL)?.listen(w, t)
    })?;
    Ok(0)
}

/// connect: to a place (8.7) or to a socket of this world, at once; to anything else never.
pub fn sys_connect(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    let to = address_at(w, t, a[1], a[2])?;
    let id = files::open_of(w, t, a[0] as i32)?;
    let connected = http::socket_of(w, id, |socket, w| match socket.dgram() {
        Some(dgram) => dgram.connect(w, &to).map(|()| None),
        None => {
            let lone = socket.lone().ok_or(EISCONN)?;
            lone.connect(w, t, &to).map(Some)
        }
    })?;
    if let Some(connected) = connected {
        files::exchange(w, id, connected);
    }
    Ok(0)
}

/// accept and accept4: the connection that has waited longest, or the thread waits for one.
fn accept(w: &mut World, t: Tid, a: &[u64; 6], flags: u32) -> Res {
    if flags & !(O_NONBLOCK | O_CLOEXEC) != 0 {
        return Err(EINVAL);
    }
    let id = files::open_of(w, t, a[0] as i32)?;
    let (number, options) = http::socket_of(w, id, |socket, _| {
        streams_only(socket)?;
        let lone = socket.lone().filter(|lone| lone.listens).ok_or(EINVAL)?;
        Ok((lone.number, lone.options.clone()))
    })?;
    // Asked before one is taken out of the list, so that none is lost.
    files::need_free_fd(w, t)?;
    let waiting = w
        .local
        .bound
        .get_mut(&number)
        .and_then(|b| b.waiting.as_mut());
    let Some(mut end) = waiting.and_then(VecDeque::pop_front) else {
        let waits = files::flags(w, id) & O_NONBLOCK == 0;
        return Err(if waits { WAIT } else { EAGAIN });
    };
    *end.options() = options; // it has those of the socket that listened, as on Linux
    let from = end.address(w, true)?;
    let new = files::install(w, Box::new(end), O_RDWR | flags & O_NONBLOCK);
    if a[1] != 0
        && let Err(e) = http::put_sized(w, t, a[1], a[2], &from, true)
    {
        files::release(w, new);
        return Err(e);
    }
    pipes::give_number(w, t, new, flags & O_CLOEXEC != 0)
}

pub fn sys_accept4(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    accept(w, t, a, a[3] as u32)
}

pub fn sys_accept(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    accept(w, t, a, 0)
}
