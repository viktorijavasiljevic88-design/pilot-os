//! pipes.rs: pipes, eventfd, epoll, poll.
//!
//! Owner: agent B (with files.rs).
//!
//! Each of these is a kind of open file: a structure that has the trait
//! `files::Open` and is put into the table with `files::install`.
//!
//! # A pipe and the restart rule
//!
//! A pipe is a buffer of up to 64 KB in `World.pipes`, named by a number, and
//! two open files: one end reads, one writes. A read from an empty pipe gives
//! `Io::Wait` as long as someone still has the writing end open. files.rs
//! turns that into `Err(WAIT)`: nothing has changed, the thread sleeps, and
//! the read runs again when something in the world has changed (contract,
//! 8.2). When the last writing end is closed, the read gives 0 bytes: the end.
//! A write to a full pipe waits the same way. A write to a pipe that nobody
//! reads gives EPIPE (and files.rs sends SIGPIPE).
//!
//! # What is here
//!
//! pipe2 and poll. eventfd2 and the three epoll calls answer "not supported"
//! until they are written.

use crate::files::{self, Open};
use crate::linux::*;
use crate::mem::{self, Memory};
use crate::{Errno, Io, Res, Tid, WAIT, World};
use alloc::boxed::Box;
use alloc::collections::VecDeque;
use alloc::vec::Vec;

/// How many bytes a pipe holds, as on Linux.
const PIPE_ROOM: usize = 65_536;
/// A write of up to this many bytes goes into a pipe whole or not at all (PIPE_BUF).
const WHOLE: usize = 4096;

struct Pipe {
    bytes: VecDeque<u8>,
    /// How many open files read from it and write to it.
    readers: u32,
    writers: u32,
}

#[derive(Default)]
pub struct Pipes {
    pipes: Vec<Option<Pipe>>,
}

impl Pipes {
    pub fn new() -> Pipes {
        Pipes::default()
    }

    /// How many pipes there are. For tests and /proc.
    pub fn count(&self) -> usize {
        self.pipes.iter().flatten().count()
    }
}

/// One end of a pipe.
struct End {
    pipe: usize,
    writes: bool,
}

impl Open for End {
    fn read(&mut self, w: &mut World, _at: Option<u64>, to: &mut [u8]) -> Io {
        let Some(pipe) = w
            .pipes
            .pipes
            .get_mut(self.pipe)
            .and_then(|p| p.as_mut())
            .filter(|_| !self.writes)
        else {
            return Io::Fail(EBADF);
        };
        if pipe.bytes.is_empty() {
            // Nothing there. If nobody can write any more, this is the end.
            return if pipe.writers == 0 || to.is_empty() {
                Io::Done(0)
            } else {
                Io::Wait
            };
        }
        let n = pipe.bytes.len().min(to.len());
        for (slot, byte) in to.iter_mut().zip(pipe.bytes.drain(..n)) {
            *slot = byte;
        }
        Io::Done(n)
    }

    fn write(&mut self, w: &mut World, _at: Option<u64>, from: &[u8]) -> Io {
        let Some(pipe) = w
            .pipes
            .pipes
            .get_mut(self.pipe)
            .and_then(|p| p.as_mut())
            .filter(|_| self.writes)
        else {
            return Io::Fail(EBADF);
        };
        if pipe.readers == 0 {
            return Io::Fail(EPIPE);
        }
        let room = PIPE_ROOM - pipe.bytes.len();
        if room == 0 || (from.len() <= WHOLE && room < from.len()) {
            return Io::Wait;
        }
        let n = room.min(from.len());
        pipe.bytes.extend(&from[..n]);
        Io::Done(n)
    }

    fn ready(&self, w: &World) -> u32 {
        let Some(pipe) = w.pipes.pipes.get(self.pipe).and_then(|p| p.as_ref()) else {
            return POLLNVAL;
        };
        if self.writes {
            let room = if PIPE_ROOM - pipe.bytes.len() >= WHOLE {
                POLLOUT
            } else {
                0
            };
            room | if pipe.readers == 0 { POLLERR } else { 0 }
        } else {
            let data = if pipe.bytes.is_empty() { 0 } else { POLLIN };
            data | if pipe.writers == 0 { POLLHUP } else { 0 }
        }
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
            mode: S_IFIFO | 0o600,
            nlink: 1,
            blksize: 4096,
            ..Stat::default()
        })
    }

    fn close(&mut self, w: &mut World) {
        let Some(pipe) = w.pipes.pipes.get_mut(self.pipe).and_then(|p| p.as_mut()) else {
            return;
        };
        if self.writes {
            pipe.writers -= 1;
        } else {
            pipe.readers -= 1;
        }
        if pipe.readers == 0 && pipe.writers == 0 {
            w.pipes.pipes[self.pipe] = None;
        }
        // The other side may be waiting for exactly this.
        crate::core::changed(w);
    }
}

pub fn sys_pipe2(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    let flags = a[1] as u32;
    if flags & !(O_CLOEXEC | O_NONBLOCK) != 0 {
        return Err(EINVAL);
    }
    let pipe = Pipe {
        bytes: VecDeque::new(),
        readers: 1,
        writers: 1,
    };
    let at = match w.pipes.pipes.iter().position(Option::is_none) {
        Some(free) => {
            w.pipes.pipes[free] = Some(pipe);
            free
        }
        None => {
            w.pipes.pipes.push(Some(pipe));
            w.pipes.pipes.len() - 1
        }
    };
    let reader = files::install(
        w,
        Box::new(End {
            pipe: at,
            writes: false,
        }),
        O_RDONLY | flags & O_NONBLOCK,
    );
    let writer = files::install(
        w,
        Box::new(End {
            pipe: at,
            writes: true,
        }),
        O_WRONLY | flags & O_NONBLOCK,
    );
    let pid = w.pid_of(t);
    let space = w.space_of(t)?;
    let cloexec = flags & O_CLOEXEC != 0;
    // Both file numbers, or none.
    let numbers = (|| {
        let fds = &mut w.procs.get_mut(pid).ok_or(ESRCH)?.fds;
        let first = fds.add(reader, cloexec, 0)?;
        match fds.add(writer, cloexec, 0) {
            Ok(second) => Ok([first, second]),
            Err(e) => {
                let _ = fds.take(first);
                Err(e)
            }
        }
    })();
    let written =
        numbers.and_then(|numbers| mem::write(w, space, a[0], &numbers).map(|()| numbers));
    match written {
        Ok(_) => Ok(0),
        Err(e) => {
            if let (Ok(numbers), Some(proc)) = (numbers, w.procs.get_mut(pid)) {
                let _ = (proc.fds.take(numbers[0]), proc.fds.take(numbers[1]));
            }
            files::release(w, reader);
            files::release(w, writer);
            Err(e)
        }
    }
}

/// `struct pollfd`.
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct PollFd {
    fd: i32,
    events: i16,
    revents: i16,
}

/// poll: which of these file numbers can be read or written now? It waits up
/// to `timeout` ms (negative = without limit) and follows the restart rule:
/// while it waits it writes nothing back.
pub fn sys_poll(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    let (at, count, timeout) = (a[0], a[1] as usize, a[2] as i32);
    if count > files::FDS_MOST {
        return Err(EINVAL);
    }
    let space = w.space_of(t)?;
    let mut list = alloc::vec![PollFd::default(); count];
    let mut found = 0;
    for (i, entry) in list.iter_mut().enumerate() {
        *entry = mem::read(w, space, at + 8 * i as u64)?;
        entry.revents = 0;
        if entry.fd < 0 {
            continue;
        }
        let bits = match files::open_of(w, t, entry.fd) {
            // Errors and the end of a pipe are told even when not asked for.
            Ok(id) => files::ready(w, id) & (entry.events as u32 | POLLERR | POLLHUP | POLLNVAL),
            Err(_) => POLLNVAL,
        };
        entry.revents = bits as i16;
        found += (bits != 0) as i64;
    }
    if found == 0 && timeout != 0 {
        let limit = (timeout > 0).then(|| timeout as u64 * 1_000_000);
        let until = crate::core::wait_until(w, t, limit);
        if crate::core::now(w) < until {
            return Err(WAIT);
        }
    }
    for (i, entry) in list.iter().enumerate() {
        mem::write(w, space, at + 8 * i as u64, entry)?;
    }
    Ok(found)
}

crate::not_yet!(
    sys_epoll_create1,
    sys_epoll_ctl,
    sys_epoll_pwait,
    sys_eventfd2
);
