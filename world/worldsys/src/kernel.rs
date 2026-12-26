//! The nine kernel calls a world has (contract, sections 7 and 14.3).
//!
//! The world kernel reaches our kernel only through the trait `Kernel`.
//! Inside Pilot OS and in worldhost that is `bare::Real`: the `syscall`
//! instruction. In tests on an ordinary computer it is `Fake`, which keeps a
//! record of every call and lets the test play the Linux program.

use abi::MapEntry;
use alloc::boxed::Box;
use alloc::collections::{BTreeMap, VecDeque};
use alloc::vec::Vec;

pub trait Kernel {
    /// Runs one Linux thread: registers from the frame at this byte of world
    /// memory, in this space. Gives SYSCALL, TIMEUP, FAULT or EXC, or BAD.
    fn enter(&mut self, space: u32, frame: u64, until: u64) -> i64;
    /// Puts world pages into a space. Gives the number of entries done.
    /// Fewer than asked = the page tables of the world are used up.
    fn map(&mut self, space: u32, entries: &[MapEntry]) -> i64;
    fn unmap(&mut self, space: u32, vaddr: u64, pages: u64) -> i64;
    /// Empties a space and frees its page tables.
    fn clear(&mut self, space: u32) -> i64;
    /// Sends one message to the door: 0, or FULL.
    fn send(&mut self, m: &[u8]) -> i64;
    /// Takes the oldest message from the door: its length, or EMPTY.
    /// `to` must hold `abi::MSG_MAX` bytes, then BIG cannot happen.
    fn recv(&mut self, to: &mut [u8]) -> i64;
    /// Sleeps until a chosen event is true or the time has come.
    fn wait(&mut self, mask: u64, until: u64) -> u64;
    /// (nanoseconds since the start of the PC, add this for the time since 1970).
    fn time(&mut self) -> (u64, u64);
    fn random(&mut self, to: &mut [u8]);
}

/// What a test wants a Linux program to do at one ENTER: it gets the space
/// and the frame, changes registers as the program would, and gives the
/// reason (`abi::SYSCALL`, ...).
pub type Play = Box<dyn FnMut(u32, &mut abi::Frame) -> i64>;

/// A kernel for tests on an ordinary computer.
pub struct Fake {
    /// World memory, so that ENTER can reach the frame.
    pub base: *mut u8,
    pub pages: u32,
    /// The clock. Every `time` call moves it by `tick`, so that loops end.
    pub now: u64,
    pub tick: u64,
    /// Messages from the door that the world has not taken yet.
    pub inbox: VecDeque<Vec<u8>>,
    /// Messages that the world sent to the door.
    pub sent: Vec<Vec<u8>>,
    /// What MAP put where: (space, address) -> (world page, rights).
    pub mapped: BTreeMap<(u32, u64), (u32, u32)>,
    /// How many more entries MAP will take before the page tables are "used up".
    pub map_room: u64,
    /// What the next ENTERs into each space do, in order. An ENTER into a
    /// space that has nothing to play gives TIMEUP: that program just runs on.
    pub plays: BTreeMap<u32, VecDeque<Play>>,
    /// The same for one thread, named by the byte offset of its frame. These
    /// come first. Several threads share one space, so tests of threads need
    /// to say which of them makes a call.
    pub thread_plays: BTreeMap<u64, VecDeque<Play>>,
    /// PUTBACK is pending for the next `wait`.
    pub putback: bool,
    pub enters: u64,
    pub waits: u64,
    pub clears: Vec<u32>,
    /// How often RANDOM was called.
    pub randoms: u64,
    random_state: u64,
}

impl Fake {
    pub fn new(base: *mut u8, pages: u32) -> Fake {
        Fake {
            base,
            pages,
            now: 1_000_000_000,
            tick: 1_000,
            inbox: VecDeque::new(),
            sent: Vec::new(),
            mapped: BTreeMap::new(),
            map_room: u64::MAX,
            plays: BTreeMap::new(),
            thread_plays: BTreeMap::new(),
            putback: false,
            enters: 0,
            waits: 0,
            clears: Vec::new(),
            randoms: 0,
            random_state: 0x243F_6A88_85A3_08D3,
        }
    }
}

impl Kernel for Fake {
    fn enter(&mut self, space: u32, frame: u64, _until: u64) -> i64 {
        if space >= abi::MAX_SPACES
            || !frame.is_multiple_of(1024)
            || frame + 1024 > self.pages as u64 * 4096
        {
            return abi::BAD;
        }
        self.enters += 1;
        // SAFETY: the frame lies inside world memory, at a multiple of 1,024, as checked.
        let f = unsafe { &mut *(self.base.add(frame as usize) as *mut abi::Frame) };
        let for_thread = self
            .thread_plays
            .get_mut(&frame)
            .and_then(|plays| plays.pop_front());
        let reason = match for_thread.or_else(|| {
            self.plays
                .get_mut(&space)
                .and_then(|plays| plays.pop_front())
        }) {
            Some(mut play) => play(space, f),
            None => abi::TIMEUP as i64,
        };
        f.reason = reason as u64;
        reason
    }

    fn map(&mut self, space: u32, entries: &[MapEntry]) -> i64 {
        if space >= abi::MAX_SPACES || entries.is_empty() || entries.len() > abi::MAP_MAX {
            return abi::BAD;
        }
        let mut done = 0;
        for e in entries {
            let good = e.wpage < self.pages
                && e.vaddr % 4096 == 0
                && e.vaddr < abi::USER_TOP
                && e.rights & !3 == 0;
            if !good {
                return if done == 0 { abi::BAD } else { done };
            }
            if self.map_room == 0 {
                return done;
            }
            self.map_room -= 1;
            self.mapped.insert((space, e.vaddr), (e.wpage, e.rights));
            done += 1;
        }
        done
    }

    fn unmap(&mut self, space: u32, vaddr: u64, pages: u64) -> i64 {
        if space >= abi::MAX_SPACES || !vaddr.is_multiple_of(4096) {
            return abi::BAD;
        }
        let end = vaddr.saturating_add(pages.saturating_mul(4096));
        self.mapped
            .retain(|&(s, v), _| s != space || v < vaddr || v >= end);
        0
    }

    fn clear(&mut self, space: u32) -> i64 {
        if space >= abi::MAX_SPACES {
            return abi::BAD;
        }
        self.clears.push(space);
        self.mapped.retain(|&(s, _), _| s != space);
        0
    }

    fn send(&mut self, m: &[u8]) -> i64 {
        if m.is_empty() || m.len() > abi::MSG_MAX {
            return abi::BAD;
        }
        self.sent.push(m.to_vec());
        0
    }

    fn recv(&mut self, to: &mut [u8]) -> i64 {
        match self.inbox.front() {
            None => abi::EMPTY,
            Some(m) if m.len() > to.len() => abi::BIG,
            Some(_) => {
                let m = self.inbox.pop_front().unwrap();
                to[..m.len()].copy_from_slice(&m);
                m.len() as i64
            }
        }
    }

    fn wait(&mut self, mask: u64, until: u64) -> u64 {
        self.waits += 1;
        let mut bits = 0;
        if self.putback {
            self.putback = false;
            bits |= abi::PUTBACK;
        }
        if !self.inbox.is_empty() {
            bits |= mask & abi::msg(abi::W_WORLD);
        }
        bits |= mask & abi::room(abi::W_WORLD);
        // A fake world does not sleep, and its clock moves only when the test
        // moves it. So WAIT may come back with nothing; a world kernel must
        // cope with that anyway.
        // `UNTIL` is in the result only if it was chosen (section 7).
        if bits == 0 && self.now >= until {
            bits = mask & abi::UNTIL;
        }
        bits
    }

    fn time(&mut self) -> (u64, u64) {
        self.now += self.tick;
        (self.now, 1_700_000_000_000_000_000)
    }

    fn random(&mut self, to: &mut [u8]) {
        self.randoms += 1;
        for b in to {
            self.random_state ^= self.random_state << 13;
            self.random_state ^= self.random_state >> 7;
            self.random_state ^= self.random_state << 17;
            *b = self.random_state as u8;
        }
    }
}
