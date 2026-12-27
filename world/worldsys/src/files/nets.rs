//! nets.rs: `/proc/net/tcp`, `udp` and `unix` (contract, 8.6): the sockets of
//! the world, one line each, as Linux writes them. `netstat`, `lsof`, `fuser`
//! and `ss` read these files. They find the process behind a line by the
//! number of the socket, which `/proc/PID/fd/N` shows, too.
//!
//! Owner: with files.rs.
//!
//! The lines are made when a file is opened: every open socket is asked. As on
//! Linux, a TCP socket that neither listens nor is connected stands nowhere,
//! and neither does a datagram socket without a port. One thing is less than
//! on Linux: a connection that still waits for `accept` has no number yet, so
//! only its other end is told.

use crate::http::AF_INET;
use crate::{World, files};
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Net {
    Tcp,
    Udp,
    Unix,
}

/// What a socket is doing, with the numbers that Linux gives these states.
#[derive(Clone, Copy, PartialEq, Eq)]
enum State {
    Connected = 1,
    Unconnected = 7,
    /// The other end sends no more.
    HalfClosed = 8,
    Listens = 10,
}

struct Shown {
    net: Net,
    state: State,
    /// Its own address and the one of the other end, as `getsockname` tells them.
    own: Vec<u8>,
    other: Option<Vec<u8>>,
    /// Bytes that have come and were not read yet.
    waiting: usize,
    ino: u32,
}

/// The file number `id` as a socket. `None` for everything else.
fn shown(w: &mut World, id: files::OpenId) -> Option<Shown> {
    files::with_open(w, id, |open, w| {
        let ino = open.ino()?;
        let socket = open.socket()?;
        let listens = socket.lone().is_some_and(|lone| lone.listens());
        let net = match (socket.family(), socket.dgram().is_some()) {
            (AF_INET, true) => Net::Udp,
            (AF_INET, false) => Net::Tcp,
            _ => Net::Unix,
        };
        let (waiting, ended) = socket.waiting(w);
        let own = socket.address(w, false).ok()?;
        let other = socket.address(w, true).ok();
        let state = match other {
            _ if listens => State::Listens,
            None => State::Unconnected,
            Some(_) if ended && net != Net::Udp => State::HalfClosed,
            Some(_) => State::Connected,
        };
        Some(Shown {
            net,
            state,
            own,
            other,
            waiting,
            ino,
        })
    })
    .ok()?
}

/// The address and the port of a `sockaddr_in`, in the way of these files:
/// the four bytes as one number of this machine, the port as people read it.
fn spot(address: &[u8]) -> String {
    match address {
        [_, _, high, low, a, b, c, d, ..] => format!(
            "{:08X}:{:04X}",
            u32::from_ne_bytes([*a, *b, *c, *d]),
            u16::from_be_bytes([*high, *low])
        ),
        _ => String::from("00000000:0000"),
    }
}

/// The name of a Unix socket: a path, or `@` and a name without a file.
fn path(address: &[u8]) -> Vec<u8> {
    let name = address.get(2..).unwrap_or(&[]);
    match name {
        [] => Vec::new(),
        // Every zero in such a name is shown as `@`, too.
        [0, ..] => name
            .iter()
            .map(|&c| if c == 0 { b'@' } else { c })
            .collect(),
        _ => name.iter().copied().take_while(|&c| c != 0).collect(),
    }
}

/// The text of one of the three files, as it is now.
pub fn text(w: &mut World, net: Net) -> Vec<u8> {
    let mut text = Vec::new();
    text.extend_from_slice(match net {
        Net::Tcp => b"  sl  local_address rem_address   st tx_queue rx_queue tr tm->when retrnsmt   uid  timeout inode\n",
        Net::Udp => b"   sl  local_address rem_address   st tx_queue rx_queue tr tm->when retrnsmt   uid  timeout inode ref pointer drops\n",
        Net::Unix => b"Num       RefCount Protocol Flags    Type St Inode Path\n",
    });
    let mut count = 0;
    for id in files::all_ids(w) {
        let Some(one) = shown(w, id).filter(|one| one.net == net) else {
            continue;
        };
        let (own, other) = (spot(&one.own), spot(one.other.as_deref().unwrap_or(&[])));
        let (state, waiting, ino) = (one.state as u32, one.waiting, one.ino);
        let middle = format!(
            "{own} {other} {state:02X} 00000000:{waiting:08X} 00:00000000 00000000     0        0 {ino}"
        );
        match net {
            Net::Tcp if one.state != State::Unconnected => {
                let line = format!("{count:4}: {middle} 1 0000000000000000 100 0 0 10 0\n");
                text.extend_from_slice(line.as_bytes());
            }
            Net::Udp if !own.ends_with(":0000") => {
                let line = format!("{count:5}: {middle} 2 0000000000000000 0\n");
                text.extend_from_slice(line.as_bytes());
            }
            Net::Unix => {
                let (users, flags, state) = match one.state {
                    State::Listens => (2, 0x10000, 1),
                    State::Unconnected => (2, 0, 1),
                    _ => (3, 0, 3),
                };
                let line = format!(
                    "0000000000000000: {users:08X} 00000000 {flags:08X} 0001 {state:02X} {ino:5}"
                );
                text.extend_from_slice(line.as_bytes());
                let name = path(&one.own);
                if !name.is_empty() {
                    text.push(b' ');
                    text.extend_from_slice(&name);
                }
                text.push(b'\n');
            }
            _ => continue,
        }
        count += 1;
    }
    text
}
