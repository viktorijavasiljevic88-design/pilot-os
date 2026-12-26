//! http.rs: the network seen from inside a world (contract, 8.7).
//!
//! Owner: agent C (with core.rs, proc.rs, hand.rs, calls.rs).
//!
//! **A stub in this workflow.** What will be here: place number `i` has the
//! address `10.77.0.i`, port 80, and its name in `/etc/hosts`. A program opens
//! a normal connection there and speaks plain HTTP. The world kernel reads
//! one request, sends it to the door as ASK, and passes the answer bytes
//! (PART, END) back.
//!
//! What is here now:
//!
//! - `socket` gives a socket for the one kind that 8.7 needs: a stream over
//!   IPv4 (TCP). Every other family answers -97, "address family not
//!   supported" (8.5), and every other kind -94; both are counted in
//!   `/proc/pilot/refused` (`socket_family`, `socket_kind`).
//! - `connect` on such a socket answers -101, "network unreachable": 8.7 says
//!   that for every address that is not a place, and no place is reachable
//!   yet. So `wget` says what is true: the network cannot be reached.
//! - A socket that is not connected reads as "not connected" and writes as a
//!   broken pipe, as on Linux.
//! - The other socket calls answer -38 and are counted, like every call that
//!   is not built.
//!
//! **The places that are left for the next workflow** (8.2, after_put_back):
//! `places` (the door's list has come: write `/etc/hosts`), `message` (PART
//! and END of an ASK), `after_put_back` (an open read fails for its program
//! with "connection reset"; an open send is asked again with `had` = the
//! bytes of the answer that the program already has).

use crate::files::{self, Open};
use crate::linux::*;
use crate::mem::Memory;
use crate::msg::Get;
use crate::{Errno, Io, Res, Tid, World, calls};
use alloc::boxed::Box;

#[derive(Default)]
pub struct Http {}

impl Http {
    pub fn new() -> Http {
        Http::default()
    }
}

/// The door has sent its list of places (`w.core.places`). This will write /etc/hosts (8.6).
pub fn places(_w: &mut World) {}

/// PART or END for one of our ASKs. `None` = no ASK with this id is open, the message is dropped.
pub fn message(_w: &mut World, _kind: u16, _id: u32, _get: Get) -> Option<()> {
    None
}

/// The world was put back: an open read fails for its program with
/// "connection reset"; an open send is asked again with `had` (8.2).
/// Nothing is open in this workflow, so there is nothing to do yet.
pub fn after_put_back(_w: &mut World) {}

const AF_INET: u32 = 2;
const SOCK_STREAM: u32 = 1;
const SOCK_NONBLOCK: u32 = O_NONBLOCK;
const SOCK_CLOEXEC: u32 = O_CLOEXEC;
const IPPROTO_TCP: u32 = 6;
const ESOCKTNOSUPPORT: Errno = 94;
const EPROTONOSUPPORT: Errno = 93;

/// A stream socket that is not connected to anything.
struct Socket {}

impl Open for Socket {
    fn read(&mut self, _w: &mut World, _at: Option<u64>, _to: &mut [u8]) -> Io {
        Io::Fail(ENOTCONN)
    }

    fn write(&mut self, _w: &mut World, _at: Option<u64>, _from: &[u8]) -> Io {
        Io::Fail(EPIPE)
    }

    fn ready(&self, _w: &World) -> u32 {
        POLLOUT | POLLHUP // what Linux tells of a stream socket that was never connected
    }

    fn page(&mut self, _w: &mut World, _n: u64) -> Result<u32, Errno> {
        Err(ENODEV)
    }

    fn ioctl(
        &mut self,
        _w: &mut World,
        _what: u32,
        _arg: u64,
        _m: &mut Memory,
    ) -> Result<i64, Errno> {
        Err(ENOTTY)
    }

    fn stat(&self, _w: &World) -> Result<Stat, Errno> {
        Ok(Stat {
            mode: S_IFSOCK | 0o777,
            nlink: 1,
            blksize: 4096,
            ..Stat::default()
        })
    }
}

/// socket: a stream over IPv4, or "not supported" with the reason that fits (8.5).
pub fn sys_socket(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    let (family, kind, protocol) = (a[0] as u32, a[1] as u32, a[2] as u32);
    if family != AF_INET {
        // Also netlink: Node and npm go on without it (8.5).
        calls::refused_code(w, "socket_family", family as u64);
        return Err(EAFNOSUPPORT);
    }
    let flags = kind & (SOCK_NONBLOCK | SOCK_CLOEXEC);
    if kind & !(SOCK_NONBLOCK | SOCK_CLOEXEC) != SOCK_STREAM {
        calls::refused_code(w, "socket_kind", (kind & !flags) as u64);
        return Err(ESOCKTNOSUPPORT);
    }
    if protocol != 0 && protocol != IPPROTO_TCP {
        calls::refused_code(w, "socket_protocol", protocol as u64);
        return Err(EPROTONOSUPPORT);
    }
    let id = files::install(w, Box::new(Socket {}), O_RDWR | flags & SOCK_NONBLOCK);
    let pid = w.pid_of(t);
    let added = match w.procs.get_mut(pid) {
        Some(proc) => proc.fds.add(id, flags & SOCK_CLOEXEC != 0, 0),
        None => Err(ESRCH),
    };
    match added {
        Ok(fd) => Ok(fd as i64),
        Err(e) => {
            files::release(w, id);
            Err(e)
        }
    }
}

/// connect: no address can be reached in this workflow (8.7: "any other
/// address fails at once with network unreachable").
pub fn sys_connect(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    let id = files::open_of(w, t, a[0] as i32)?;
    let is_socket = files::with_open(w, id, |open, w| open.stat(w))?
        .is_ok_and(|stat| stat.mode & S_IFMT == S_IFSOCK);
    if !is_socket {
        return Err(ENOTSOCK);
    }
    Err(ENETUNREACH)
}

crate::not_yet!(
    sys_getsockopt,
    sys_setsockopt,
    sys_recvfrom,
    sys_sendto,
    sys_bind,
    sys_getsockname,
    sys_recvmsg,
    sys_accept4,
    sys_getpeername,
    sys_listen,
    sys_shutdown,
    sys_socketpair,
);
