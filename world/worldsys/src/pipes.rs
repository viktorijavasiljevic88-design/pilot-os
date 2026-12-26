//! pipes.rs: pipes, eventfd, epoll, poll.
//!
//! Owner: the task "files" (with files.rs).
//!
//! Each of these is a kind of open file: a structure that has the trait
//! `files::Open` and is put into the table with `files::install`.
//!
//! # A pipe
//!
//! A pipe is a ring of bytes in world pages (up to 64 KB, as on Linux), kept
//! in `World.pipes` and named by a number. It has a node in the tree's table
//! (`files::Kind::Pipe`), without a name: that node is what `fstat` shows, and
//! what `/proc/PID/fd/N` leads to, so a pipe can be opened once more through
//! that path, as on Linux. Each open end is one open file.
//!
//! # Waiting (contract, 8.2 and 14.3)
//!
//! A read from an empty pipe gives `Io::Wait` as long as someone still has
//! the writing end open. files.rs turns that into `Err(WAIT)`: nothing has
//! changed, the thread sleeps, and the read runs again when something in the
//! world has changed. When the last writing end is closed, the read gives 0
//! bytes: the end. A write to a full pipe waits the same way. A write of up
//! to 4,096 bytes goes in whole or not at all. A longer write that has moved
//! some bytes when the pipe is full ends with the count so far (8.2). A write
//! to a pipe that nobody reads gives EPIPE, and files.rs sends SIGPIPE.
//!
//! poll and epoll_pwait wait in the same way: they look, and if nothing is
//! ready they give `Err(WAIT)` and look again at the next run. Their time
//! limit is kept in the thread's note (`core::wait_until`), so it does not
//! start anew.
//!
//! # epoll
//!
//! An epoll set keeps a list of (file number, open file, wanted events,
//! data). It does not hold the open files: when one is closed, its entry is
//! dropped at the next look (the seat's `turn` tells). Events are level
//! triggered, as Node uses them. EPOLLET (edge triggered) tells an event once
//! for each move of the open file's `pulse`. EPOLLONESHOT switches an entry
//! off after one event, until EPOLL_CTL_MOD.

use crate::files::{self, Kind, Open};
use crate::linux::*;
use crate::mem::{self, Memory, PAGE};
use crate::{Errno, Ino, Io, OpenId, Res, Tid, WAIT, World};
use alloc::boxed::Box;
use alloc::collections::VecDeque;
use alloc::format;
use alloc::vec;
use alloc::vec::Vec;
use core::cell::Cell;

/// How many bytes a pipe holds, as on Linux.
const PIPE_ROOM: usize = 65_536;
/// The most that F_SETPIPE_SZ gives.
const PIPE_ROOM_MOST: usize = 1 << 20;
/// A write of up to this many bytes goes into a pipe whole or not at all (PIPE_BUF).
const WHOLE: usize = 4096;
const P: usize = PAGE as usize;

// Numbers of Linux that linux.rs does not have.
const EFD_SEMAPHORE: u32 = 1;
const EPOLL_CTL_ADD: u32 = 1;
const EPOLL_CTL_DEL: u32 = 2;
const EPOLL_CTL_MOD: u32 = 3;
const POLLRDNORM: u32 = 0x40;
const POLLWRNORM: u32 = 0x100;
const EPOLLEXCLUSIVE: u32 = 1 << 28;
const EPOLLONESHOT: u32 = 1 << 30;
const EPOLLET: u32 = 1 << 31;
/// The event bits that an open file can show.
const EVENT_BITS: u32 = 0x3FFF;

struct Pipe {
    /// The world pages that hold its bytes, oldest first.
    pages: VecDeque<u32>,
    /// Where the oldest byte lies in the first page.
    head: usize,
    /// How many bytes it holds, and how many it may hold.
    len: usize,
    room: usize,
    /// How many open files read from it and write to it.
    readers: u32,
    writers: u32,
    /// Count up when bytes came in (or the last writer went), and when bytes
    /// went out (or the last reader went). For edge-triggered epoll.
    filled: u64,
    drained: u64,
}

impl Pipe {
    /// Puts bytes behind the last one: as many as the room and the world's free pages allow.
    fn push(&mut self, pages: &mut mem::Pages, from: &[u8]) -> usize {
        let mut done = 0;
        while done < from.len() && self.len < self.room {
            let end = self.head + self.len;
            let (index, offset) = (end / P, end % P);
            if index == self.pages.len() {
                match pages.alloc() {
                    Some(page) => self.pages.push_back(page),
                    None => break,
                }
            }
            let n = (P - offset)
                .min(from.len() - done)
                .min(self.room - self.len);
            pages.bytes(self.pages[index])[offset..offset + n]
                .copy_from_slice(&from[done..done + n]);
            self.len += n;
            done += n;
        }
        done
    }

    /// Takes the oldest bytes out.
    fn pull(&mut self, pages: &mut mem::Pages, to: &mut [u8]) -> usize {
        let mut done = 0;
        while done < to.len() && self.len > 0 {
            let n = (P - self.head).min(to.len() - done).min(self.len);
            to[done..done + n]
                .copy_from_slice(&pages.bytes(self.pages[0])[self.head..self.head + n]);
            self.head += n;
            self.len -= n;
            done += n;
            if self.len == 0 {
                // Empty: the one page that is left stays for the next bytes. So a
                // pipe that is used again and again writes to one page of the
                // world, not to a new one each time.
                self.head = 0;
            } else if self.head == P {
                if let Some(page) = self.pages.pop_front() {
                    pages.release(page);
                }
                self.head = 0;
            }
        }
        done
    }

    fn free(&mut self, pages: &mut mem::Pages) {
        for page in self.pages.drain(..) {
            pages.release(page);
        }
        (self.head, self.len) = (0, 0);
    }
}

#[derive(Default)]
pub struct Pipes {
    pipes: Vec<Option<Pipe>>,
    /// How deep `ready` is inside epoll sets that watch epoll sets. It ends a
    /// ring of sets that watch each other.
    depth: Cell<u8>,
}

impl Pipes {
    pub fn new() -> Pipes {
        Pipes::default()
    }

    /// How many pipes there are. For tests and /proc.
    pub fn count(&self) -> usize {
        self.pipes.iter().flatten().count()
    }

    fn get(&self, pipe: usize) -> Option<&Pipe> {
        self.pipes.get(pipe).and_then(|p| p.as_ref())
    }
}

/// One open end of a pipe. An end that was opened again through
/// `/proc/PID/fd/N` for reading and writing does both.
struct End {
    pipe: usize,
    ino: Ino,
    reads: bool,
    writes: bool,
}

impl Open for End {
    fn read(&mut self, w: &mut World, _at: Option<u64>, to: &mut [u8]) -> Io {
        let Some(pipe) = w.pipes.pipes.get_mut(self.pipe).and_then(|p| p.as_mut()) else {
            return Io::Fail(EBADF);
        };
        if pipe.len == 0 {
            // Nothing there. If nobody can write any more, this is the end.
            return if pipe.writers == 0 || to.is_empty() {
                Io::Done(0)
            } else {
                Io::Wait
            };
        }
        let n = pipe.pull(&mut w.mem.pages, to);
        pipe.drained += (n > 0) as u64;
        Io::Done(n)
    }

    fn write(&mut self, w: &mut World, _at: Option<u64>, from: &[u8]) -> Io {
        let Some(pipe) = w.pipes.pipes.get_mut(self.pipe).and_then(|p| p.as_mut()) else {
            return Io::Fail(EBADF);
        };
        if from.is_empty() {
            return Io::Done(0);
        }
        if pipe.readers == 0 {
            return Io::Fail(EPIPE);
        }
        let free = pipe.room.saturating_sub(pipe.len);
        if free == 0 || (from.len() <= WHOLE && free < from.len()) {
            return Io::Wait;
        }
        let n = pipe.push(&mut w.mem.pages, from);
        if n == 0 {
            // The world has no page left. If the pipe holds bytes, a reader will
            // free a page; if not, waiting could last for ever.
            return if pipe.len > 0 {
                Io::Wait
            } else {
                Io::Fail(ENOMEM)
            };
        }
        pipe.filled += 1;
        Io::Done(n)
    }

    fn ready(&self, w: &World) -> u32 {
        let Some(pipe) = w.pipes.get(self.pipe) else {
            return POLLNVAL;
        };
        let mut bits = 0;
        if self.reads {
            bits |= if pipe.len > 0 { POLLIN } else { 0 };
            bits |= if pipe.writers == 0 { POLLHUP } else { 0 };
        }
        if self.writes {
            // Writable when a whole small write fits, as on Linux.
            bits |= if pipe.room.saturating_sub(pipe.len) >= WHOLE {
                POLLOUT
            } else {
                0
            };
            bits |= if pipe.readers == 0 { POLLERR } else { 0 };
        }
        bits
    }

    fn page(&mut self, _w: &mut World, _n: u64) -> Result<u32, Errno> {
        Err(ENODEV)
    }

    fn ioctl(&mut self, w: &mut World, what: u32, arg: u64, m: &mut Memory) -> Result<i64, Errno> {
        match what {
            files::FIONREAD => {
                let len = w.pipes.get(self.pipe).map_or(0, |p| p.len) as i32;
                m.put(w, arg, &len.to_le_bytes())?;
                Ok(0)
            }
            _ => Err(ENOTTY), // TCGETS, TIOCGWINSZ, TIOCGPGRP: "not a terminal" (8.5)
        }
    }

    fn ino(&self) -> Option<Ino> {
        Some(self.ino)
    }

    fn close(&mut self, w: &mut World) {
        if let Some(pipe) = w.pipes.pipes.get_mut(self.pipe).and_then(|p| p.as_mut()) {
            if self.reads {
                pipe.readers -= 1;
                pipe.drained += (pipe.readers == 0) as u64;
            }
            if self.writes {
                pipe.writers -= 1;
                pipe.filled += (pipe.writers == 0) as u64;
            }
            if pipe.readers == 0 && pipe.writers == 0 {
                pipe.free(&mut w.mem.pages);
                w.pipes.pipes[self.pipe] = None;
            }
        }
        files::let_go(w, self.ino);
        // The other side may be waiting for exactly this.
        crate::core::changed(w);
    }

    fn pulse(&self, w: &World) -> u64 {
        let Some(pipe) = w.pipes.get(self.pipe) else {
            return 0;
        };
        // Never 0, so that epoll knows that this kind counts.
        1 + if self.reads { pipe.filled } else { 0 } + if self.writes { pipe.drained } else { 0 }
    }

    fn label(&self, _w: &World) -> Vec<u8> {
        format!("pipe:[{}]", self.ino).into_bytes()
    }

    /// The size of a pipe: F_GETPIPE_SZ and F_SETPIPE_SZ.
    fn control(&mut self, w: &mut World, what: u32, arg: u64) -> Result<i64, Errno> {
        let pipe = w
            .pipes
            .pipes
            .get_mut(self.pipe)
            .and_then(|p| p.as_mut())
            .ok_or(EBADF)?;
        match what {
            files::F_GETPIPE_SZ => Ok(pipe.room as i64),
            files::F_SETPIPE_SZ => {
                // Whole pages, a power of two of them, as Linux gives it.
                let room = usize::try_from(arg)
                    .ok()
                    .filter(|&size| size <= PIPE_ROOM_MOST)
                    .ok_or(EPERM)?
                    .max(P)
                    .next_power_of_two();
                if room < pipe.len {
                    return Err(EBUSY);
                }
                pipe.room = room;
                Ok(room as i64)
            }
            _ => Err(EINVAL),
        }
    }
}

/// One more open end of pipe number `pipe` (whose node is `ino`), opened with
/// these O_ flags. files.rs calls this for `pipe2` here and when a program
/// opens `/proc/PID/fd/N` of a pipe.
pub(crate) fn open_end(
    w: &mut World,
    pipe: usize,
    ino: Ino,
    flags: u32,
) -> Result<Box<dyn Open>, Errno> {
    let p = w
        .pipes
        .pipes
        .get_mut(pipe)
        .and_then(|p| p.as_mut())
        .ok_or(ENXIO)?;
    let (reads, writes) = match flags & O_ACCMODE {
        O_RDONLY => (true, false),
        O_WRONLY => (false, true),
        _ => (true, true),
    };
    p.readers += reads as u32;
    p.writers += writes as u32;
    Ok(Box::new(End {
        pipe,
        ino,
        reads,
        writes,
    }))
}

pub fn sys_pipe2(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    let flags = a[1] as u32;
    if flags & !(O_CLOEXEC | O_NONBLOCK) != 0 {
        return Err(EINVAL); // also O_DIRECT, pipes of packets: programs then use a plain pipe
    }
    let pid = w.pid_of(t);
    let space = w.space_of(t)?;
    // Two file numbers must be free before anything is made.
    let used = w.procs.get(pid).ok_or(ESRCH)?.fds.list().len();
    if used + 2 > files::FDS_MOST {
        return Err(EMFILE);
    }
    let at = match w.pipes.pipes.iter().position(Option::is_none) {
        Some(free) => free,
        None => {
            w.pipes.pipes.push(None);
            w.pipes.pipes.len() - 1
        }
    };
    let ino = w.files.make_nameless(Kind::Pipe(at), 0o600);
    w.pipes.pipes[at] = Some(Pipe {
        pages: VecDeque::new(),
        head: 0,
        len: 0,
        room: PIPE_ROOM,
        readers: 0,
        writers: 0,
        filled: 0,
        drained: 0,
    });
    let reader = match files::open_node(w, ino, O_RDONLY | flags & O_NONBLOCK) {
        Ok(reader) => reader,
        Err(e) => {
            w.pipes.pipes[at] = None;
            files::let_go(w, ino);
            return Err(e);
        }
    };
    let writer = match files::open_node(w, ino, O_WRONLY | flags & O_NONBLOCK) {
        Ok(writer) => writer,
        Err(e) => {
            files::release(w, reader);
            return Err(e);
        }
    };
    // A pipe made by pipe2 does not show O_LARGEFILE, a pipe opened by path does.
    for id in [reader, writer] {
        files::set_flags(w, id, 0o100000, 0);
    }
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

// ---------------------------------------------------------------------------
// eventfd
// ---------------------------------------------------------------------------

/// A counter behind a file number. A write adds to it; a read takes it all
/// (or 1, as a semaphore) and waits while it is 0.
struct EventFd {
    count: u64,
    semaphore: bool,
    /// Counts every change, for edge-triggered epoll.
    moves: u64,
}

impl Open for EventFd {
    fn read(&mut self, _w: &mut World, _at: Option<u64>, to: &mut [u8]) -> Io {
        if to.len() < 8 {
            return Io::Fail(EINVAL);
        }
        if self.count == 0 {
            return Io::Wait;
        }
        let value = if self.semaphore { 1 } else { self.count };
        self.count -= value;
        self.moves += 1;
        to[..8].copy_from_slice(&value.to_le_bytes());
        Io::Done(8)
    }

    fn write(&mut self, _w: &mut World, _at: Option<u64>, from: &[u8]) -> Io {
        let Ok(bytes) = <[u8; 8]>::try_from(from) else {
            return Io::Fail(EINVAL);
        };
        let value = u64::from_le_bytes(bytes);
        if value == u64::MAX {
            return Io::Fail(EINVAL);
        }
        // The counter never reaches all ones; a write that would get there waits.
        if u64::MAX - self.count <= value {
            return Io::Wait;
        }
        self.count += value;
        self.moves += 1;
        Io::Done(8)
    }

    fn ready(&self, _w: &World) -> u32 {
        let readable = if self.count > 0 { POLLIN } else { 0 };
        let writable = if self.count < u64::MAX - 1 {
            POLLOUT
        } else {
            0
        };
        readable | writable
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

    fn seek(&mut self, _w: &mut World, _offset: i64, _whence: u32) -> Result<u64, Errno> {
        Ok(0) // Linux answers 0 here, though the counter has no place
    }

    fn pulse(&self, _w: &World) -> u64 {
        1 + self.moves
    }

    fn label(&self, _w: &World) -> Vec<u8> {
        b"anon_inode:[eventfd]".to_vec()
    }
}

pub fn sys_eventfd2(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    let (count, flags) = (a[0] as u32 as u64, a[1] as u32);
    if flags & !(EFD_SEMAPHORE | O_CLOEXEC | O_NONBLOCK) != 0 {
        return Err(EINVAL);
    }
    let event = EventFd {
        count,
        semaphore: flags & EFD_SEMAPHORE != 0,
        moves: 0,
    };
    let id = files::install(w, Box::new(event), O_RDWR | flags & O_NONBLOCK);
    give_number(w, t, id, flags & O_CLOEXEC != 0)
}

/// The lowest free file number for a new open file; the open file is closed again if there is none.
fn give_number(w: &mut World, t: Tid, id: OpenId, cloexec: bool) -> Res {
    let pid = w.pid_of(t);
    let added = match w.procs.get_mut(pid) {
        Some(proc) => proc.fds.add(id, cloexec, 0),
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

// ---------------------------------------------------------------------------
// epoll and poll
// ---------------------------------------------------------------------------

/// What an open file shows now, with the second names that Linux gives the
/// same facts (POLLRDNORM with POLLIN, POLLWRNORM with POLLOUT).
fn bits_of(w: &World, id: OpenId) -> u32 {
    let bits = files::ready(w, id);
    bits | if bits & POLLIN != 0 { POLLRDNORM } else { 0 }
        | if bits & POLLOUT != 0 { POLLWRNORM } else { 0 }
}

struct Item {
    /// The file number it was added with, and the open file behind it then.
    fd: i32,
    open: OpenId,
    /// The seat's `turn` when it was added: tells whether `open` is still that open file.
    turn: u32,
    /// The wanted events, with EPOLLET and EPOLLONESHOT.
    events: u32,
    data: u64,
    /// Edge triggered: the pulse and the bits when it was last told (`told`).
    seen: u64,
    last: u32,
    told: bool,
    /// EPOLLONESHOT has fired: quiet until EPOLL_CTL_MOD.
    off: bool,
}

/// An epoll set.
#[derive(Default)]
pub struct Epoll {
    items: Vec<Item>,
    /// Where the next look starts, so that every entry gets its turn.
    next: usize,
}

impl Epoll {
    /// Drops the entries whose open file was closed.
    fn tidy(&mut self, w: &World) {
        self.items
            .retain(|item| files::turn_of(w, item.open) == Some(item.turn));
    }

    /// EPOLL_CTL_ADD, _MOD, _DEL for file number `fd`, which is the open file `open` now.
    fn change(
        &mut self,
        w: &World,
        op: u32,
        fd: i32,
        open: OpenId,
        events: u32,
        data: u64,
    ) -> Result<(), Errno> {
        self.tidy(w);
        let at = self
            .items
            .iter()
            .position(|item| item.fd == fd && item.open == open);
        let turn = files::turn_of(w, open).ok_or(EBADF)?;
        let fresh = Item {
            fd,
            open,
            turn,
            events,
            data,
            seen: 0,
            last: 0,
            told: false,
            off: false,
        };
        match (op, at) {
            (EPOLL_CTL_ADD, Some(_)) => Err(EEXIST),
            (EPOLL_CTL_ADD, None) => {
                self.items.push(fresh);
                Ok(())
            }
            (EPOLL_CTL_MOD, Some(_)) if events & EPOLLEXCLUSIVE != 0 => Err(EINVAL),
            (EPOLL_CTL_MOD, Some(at)) => {
                self.items[at] = fresh; // it tells again what is ready now
                Ok(())
            }
            (EPOLL_CTL_DEL, Some(at)) => {
                self.items.remove(at);
                Ok(())
            }
            (EPOLL_CTL_MOD | EPOLL_CTL_DEL, None) => Err(ENOENT),
            _ => Err(EINVAL),
        }
    }

    /// The events to tell now, at most `most`: (bits, data). Edge-triggered
    /// and one-shot entries note that they were told.
    fn collect(&mut self, w: &World, most: usize) -> Vec<(u32, u64)> {
        self.tidy(w);
        let count = self.items.len();
        let mut found = Vec::new();
        for step in 0..count {
            if found.len() >= most {
                break;
            }
            let item = &mut self.items[(self.next + step) % count];
            if item.off {
                continue;
            }
            let bits = bits_of(w, item.open) & (item.events | POLLERR | POLLHUP) & EVENT_BITS;
            if bits == 0 {
                item.last = 0;
                continue;
            }
            if item.events & EPOLLET != 0 {
                let pulse = files::pulse(w, item.open);
                // A kind that counts its pulse: news is a pulse that has moved.
                // A kind that does not: news is a bit that was not there before.
                let news = !item.told
                    || if pulse != 0 {
                        pulse != item.seen
                    } else {
                        bits & !item.last != 0
                    };
                item.last = bits;
                if !news {
                    continue;
                }
                (item.seen, item.told) = (pulse, true);
            }
            if item.events & EPOLLONESHOT != 0 {
                item.off = true;
            }
            found.push((bits, item.data));
        }
        if count > 0 {
            self.next = (self.next + found.len()) % count;
        }
        found
    }

    /// True if an entry has something to tell. For a set that is watched itself.
    fn any_ready(&self, w: &World) -> bool {
        self.items.iter().any(|item| {
            !item.off
                && files::turn_of(w, item.open) == Some(item.turn)
                && bits_of(w, item.open) & (item.events | POLLERR | POLLHUP) & EVENT_BITS != 0
        })
    }
}

struct EpollOpen {
    set: Epoll,
}

impl Open for EpollOpen {
    fn read(&mut self, _w: &mut World, _at: Option<u64>, _to: &mut [u8]) -> Io {
        Io::Fail(EINVAL)
    }

    fn write(&mut self, _w: &mut World, _at: Option<u64>, _from: &[u8]) -> Io {
        Io::Fail(EINVAL)
    }

    fn ready(&self, w: &World) -> u32 {
        // A set can watch a set. Four deep is enough for any program, and the
        // count ends a ring of sets that watch each other.
        let depth = w.pipes.depth.get();
        if depth >= 4 {
            return 0;
        }
        w.pipes.depth.set(depth + 1);
        let ready = self.set.any_ready(w);
        w.pipes.depth.set(depth);
        if ready { POLLIN } else { 0 }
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

    fn label(&self, _w: &World) -> Vec<u8> {
        b"anon_inode:[eventpoll]".to_vec()
    }

    fn epoll(&mut self) -> Option<&mut Epoll> {
        Some(&mut self.set)
    }
}

pub fn sys_epoll_create1(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    let flags = a[0] as u32;
    if flags & !O_CLOEXEC != 0 {
        return Err(EINVAL);
    }
    let set = EpollOpen {
        set: Epoll::default(),
    };
    let id = files::install(w, Box::new(set), O_RDWR);
    give_number(w, t, id, flags & O_CLOEXEC != 0)
}

pub fn sys_epoll_ctl(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    let (epfd, op, fd, event_at) = (a[0] as i32, a[1] as u32, a[2] as i32, a[3]);
    let space = w.space_of(t)?;
    // `struct epoll_event` of x86-64 has no gap: the events (4 bytes), then the data (8).
    let mut event = [0u8; 12];
    if op != EPOLL_CTL_DEL {
        mem::get(w, space, event_at, &mut event)?;
    }
    let events = u32::from_le_bytes(event[..4].try_into().unwrap());
    let data = u64::from_le_bytes(event[4..].try_into().unwrap());
    let set = files::open_of(w, t, epfd)?;
    let target = files::open_of(w, t, fd)?;
    if !files::waits(w, target) {
        return Err(EPERM); // a file or a folder: always ready, and epoll refuses it, as on Linux
    }
    if set == target {
        return Err(EINVAL);
    }
    files::with_open(w, set, |open, w| match open.epoll() {
        Some(epoll) => epoll.change(w, op, fd, target, events, data),
        None => Err(EINVAL),
    })??;
    Ok(0)
}

/// SIGKILL and SIGSTOP cannot be blocked.
const ALWAYS_OPEN: u64 = 1 << (SIGKILL - 1) | 1 << (SIGSTOP - 1);

/// epoll_pwait waits with another set of blocked signals. The thread gets it
/// when the call first has to wait; `Thread.suspended` keeps the old set, as
/// for rt_sigsuspend, and a handler that runs meanwhile goes back to it.
fn wait_with_mask(w: &mut World, t: Tid, mask_at: u64) -> Result<(), Errno> {
    if w.core.thread(t).ok_or(ESRCH)?.suspended.is_some() {
        return Ok(()); // done at an earlier run of this call
    }
    let space = w.space_of(t)?;
    let mask: u64 = mem::read(w, space, mask_at)?;
    let thread = w.core.thread_mut(t).ok_or(ESRCH)?;
    thread.suspended = Some(thread.mask);
    thread.mask = mask & !ALWAYS_OPEN;
    Ok(())
}

/// The call is over without a handler: the old set of blocked signals comes back.
fn end_mask(w: &mut World, t: Tid) {
    if let Some(thread) = w.core.thread_mut(t)
        && let Some(old) = thread.suspended.take()
    {
        thread.mask = old;
    }
}

/// True if a call that found nothing shall wait on: `timeout` is in
/// milliseconds, negative = without limit, 0 = do not wait. The end of the
/// wait is noted at the first run of the call (the restart rule, 8.2).
fn waits_on(w: &mut World, t: Tid, timeout: i32) -> bool {
    if timeout == 0 {
        return false;
    }
    let limit = (timeout > 0).then(|| timeout as u64 * 1_000_000);
    let until = crate::core::wait_until(w, t, limit);
    until == abi::NO_LIMIT || crate::core::now(w) < until
}

pub fn sys_epoll_pwait(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    let (epfd, events_at, most, timeout, mask_at) =
        (a[0] as i32, a[1], a[2] as i32, a[3] as i32, a[4]);
    if most <= 0 || most > i32::MAX / 12 {
        return Err(EINVAL);
    }
    if mask_at != 0 && a[5] != 8 {
        return Err(EINVAL);
    }
    let set = files::open_of(w, t, epfd)?;
    let found = files::with_open(w, set, |open, w| {
        open.epoll().map(|epoll| epoll.collect(w, most as usize))
    })?
    .ok_or(EINVAL)?;
    if found.is_empty() && waits_on(w, t, timeout) {
        if mask_at != 0 {
            wait_with_mask(w, t, mask_at)?;
        }
        return Err(WAIT);
    }
    end_mask(w, t);
    let mut out = Vec::with_capacity(found.len() * 12);
    for (bits, data) in &found {
        out.extend_from_slice(&bits.to_le_bytes());
        out.extend_from_slice(&data.to_le_bytes());
    }
    let space = w.space_of(t)?;
    mem::put(w, space, events_at, &out)?;
    Ok(found.len() as i64)
}

/// poll: which of these file numbers can be read or written now? It waits up
/// to `timeout` ms (negative = without limit) and follows the restart rule:
/// while it waits it writes nothing back.
pub fn sys_poll(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    let (at, count, timeout) = (a[0], a[1], a[2] as i32);
    if count > files::FDS_MOST as u64 {
        return Err(EINVAL);
    }
    let space = w.space_of(t)?;
    // `struct pollfd`: the file number (4 bytes), the wanted events (2), the answer (2).
    let mut list = vec![0u8; count as usize * 8];
    mem::get(w, space, at, &mut list)?;
    let mut found = 0;
    for entry in list.chunks_exact_mut(8) {
        let fd = i32::from_le_bytes(entry[..4].try_into().unwrap());
        let wanted = u16::from_le_bytes(entry[4..6].try_into().unwrap()) as u32;
        let bits = if fd < 0 {
            0 // a negative number is passed over
        } else {
            match files::open_of(w, t, fd) {
                // Errors and the end of a pipe are told even when not asked for.
                Ok(id) => bits_of(w, id) & (wanted | POLLERR | POLLHUP | POLLNVAL),
                Err(_) => POLLNVAL,
            }
        };
        entry[6..8].copy_from_slice(&(bits as u16).to_le_bytes());
        found += (bits != 0) as i64;
    }
    if found == 0 && waits_on(w, t, timeout) {
        return Err(WAIT);
    }
    mem::put(w, space, at, &list)?;
    Ok(found)
}
