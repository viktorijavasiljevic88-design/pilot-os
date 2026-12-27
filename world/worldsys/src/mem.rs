//! mem.rs: the world's pages, and the memory of every Linux process.
//!
//! Owner: the builder "memory" (with exec.rs). Notes: docs/build-notes/world-memory.md.
//!
//! # World pages
//!
//! `Pages` is the one allocator of the world: the file tree, the frames of
//! threads and the memory of processes all take their pages from it. Every
//! page has a count of holders. A page of a file is held by the file. A page
//! in the memory of a process is held by that memory. After fork both
//! memories hold the same page. A page with one holder may be written by that
//! holder; a page with more holders is copied first (copy on write). A page
//! without holders is free. A few pages are kept back, so that the world
//! kernel can still write its line when the world is full (contract, 8.5).
//!
//! # The memory of a process
//!
//! `Memory` is the interface of contract 14.3. It keeps two books:
//!
//! - *areas*: what the program asked for with mmap, brk and execve: from
//!   where to where, with which rights, backed by what. An area costs
//!   nothing ("reserved memory must cost nothing", 8.5).
//! - *slots*: which world page stands at which page of the program, once
//!   someone has touched it, and whether our kernel's tables show it now.
//!   They are kept in chunks of 512 pages, one chunk for each page table of
//!   the kernel (2 MB).
//!
//! # The kernel's tables are a cache (contract, section 7 and 8.2)
//!
//! The books are the truth. What MAP put into a space can be gone at any
//! time, and the kernel never has more rights for a page than the books say.
//!
//! - A page gets into a space when the program faults on it. With it go the
//!   neighbours of the same 64 KB that need no new page (`AROUND`).
//! - A program that fills memory without a file in order, page after page,
//!   gets some pages ahead: as many as the run behind it has, 16 at most
//!   (`take_ahead`). An install of npm packages then has a quarter of the faults.
//!   They are never more than the pages that the program has touched, and
//!   none are taken when the world gets full (contract, 8.5).
//! - Each memory remembers the pages it has shown lately (`recent`). When the
//!   kernel has emptied the space (a put-back, or the kernel just did it:
//!   the sign is a fault on a page that the books call shown), these pages
//!   are `missing`. The first fault brings a batch of them back, the newest
//!   ones; the faults after it bring what they ask for. If the kernel empties
//!   the space again before the program has got anywhere, the next batch is
//!   twice as big; when the program gets on well, it shrinks again.
//! - `epoch` counts how often the tables of a space were emptied. A chunk
//!   notes the epoch its "shown" bits belong to, so forgetting everything
//!   that was shown is one addition.
//! - When MAP takes fewer entries than asked, the world's pool of page
//!   tables is used up (5.4). Then the tables of other spaces are cleared,
//!   the one that faulted longest ago first, and at last those of the space
//!   itself. No Linux program sees an error for this.
//!
//! # When the world is full (contract, 8.5)
//!
//! mmap never fails for lack of pages. When no page is free for the memory
//! of a program, the process that holds the most pages is ended with signal
//! 9, one line goes to `/var/pilot/oom` and into the log, and the work goes
//! on. If the process that asks is itself the biggest, it is the one that
//! ends. It cannot end in the middle of its own Linux call or fault, because
//! the code that serves it still needs its thread and its memory. So it is
//! only noted (`Mems.doomed`), what it asked for fails, and the main loop
//! ends it before it runs again (`end_doomed`).
//!
//! One `Memory` belongs to one space of the kernel and is named by that
//! number. They live in `World.mem`. To use one, call `mem::with`, or the
//! short forms `mem::get`, `mem::put`, `mem::fault`.

use crate::files::{self, Dev, Kind};
use crate::linux::*;
use crate::{Errno, Ino, OpenId, Pid, Res, Space, Tid, World};
use abi::{MAP_MAX, MAP_RUN, MAP_WRITE, MAX_SPACES, MapEntry, USER_TOP};
use alloc::boxed::Box;
use alloc::collections::{BTreeMap, VecDeque};
use alloc::vec;
use alloc::vec::Vec;
use core::ops::Range;

pub const PAGE: u64 = 4096;

/// Where the stack of a new program ends, and how far it may grow.
pub const STACK_TOP: u64 = USER_TOP;
pub const STACK_ROOM: u64 = 8 * 1024 * 1024;
/// A growing stack stays this far away from the mapping below it, as on Linux.
const STACK_GAP: u64 = 256 * PAGE;
/// mmap without an address gives memory below this, from the top down. Linux
/// without random placing does the same: 128 MB below the top of the stack.
const MMAP_TOP: u64 = STACK_TOP - 0x0800_0000;
/// No program gets memory below this without asking for the address.
const MMAP_LOW: u64 = 0x1_0000;
/// Where MAP_32BIT looks for room.
const LOW_2G: (u64, u64) = (0x4000_0000, 0x8000_0000);

const RWX: u32 = PROT_READ | PROT_WRITE | PROT_EXEC;

// Numbers of Linux that only this file needs (asm-generic/mman-common.h, asm/mman.h).
const MAP_TYPE: u32 = 0x0F;
const MAP_SHARED_VALIDATE: u32 = 0x03;
const MAP_32BIT: u32 = 0x40;
const MAP_SYNC: u32 = 0x8_0000;
const PROT_SEM: u32 = 0x8;
const PROT_GROWSDOWN: u32 = 0x0100_0000;
const PROT_GROWSUP: u32 = 0x0200_0000;
const MADV_NORMAL: u32 = 0;
const MADV_RANDOM: u32 = 1;
const MADV_SEQUENTIAL: u32 = 2;
const MADV_WILLNEED: u32 = 3;
const MADV_DOFORK: u32 = 11;
const MADV_MERGEABLE: u32 = 12;
const MADV_UNMERGEABLE: u32 = 13;
const MADV_HUGEPAGE: u32 = 14;
const MADV_NOHUGEPAGE: u32 = 15;
const MADV_DONTDUMP: u32 = 16;
const MADV_DODUMP: u32 = 17;
const MADV_WIPEONFORK: u32 = 18;
const MADV_KEEPONFORK: u32 = 19;
const MADV_COLD: u32 = 20;
const MADV_PAGEOUT: u32 = 21;
const MADV_POPULATE_READ: u32 = 22;
const MADV_POPULATE_WRITE: u32 = 23;

// ---------------------------------------------------------------------------
// World pages
// ---------------------------------------------------------------------------

/// A page that is never given out: the world kernel itself, its heap, the low pages.
const PINNED: u32 = u32::MAX;
/// So many pages `alloc` keeps back for the world kernel's own last steps
/// when the world is full (contract, 8.5).
pub const KEPT_BACK: u32 = 16;

pub struct Pages {
    base: *mut u8,
    /// Holders of each page of the world.
    held: Vec<u32>,
    /// One bit for each page: set while nobody holds it. For a quick search.
    spare: Vec<u64>,
    /// How many pages nobody holds.
    spare_count: u32,
    /// Where the search for a free page goes on.
    next: u32,
    /// How many of the spare pages `alloc` does not give out.
    keep: u32,
    /// Above 0 while the world kernel does its last steps for a full world:
    /// then the kept pages may be used too.
    urgent: u32,
}

impl Pages {
    /// All pages from `first` on are free; the pages below belong to the
    /// world kernel or to the seed (see `adopt`).
    pub fn new(base: *mut u8, total: u32, first: u32) -> Pages {
        let first = first.min(total);
        let mut held = vec![0; total as usize];
        held[..first as usize].fill(PINNED);
        let mut spare = vec![0u64; (total as usize).div_ceil(64)];
        for page in first..total {
            spare[page as usize / 64] |= 1 << (page % 64);
        }
        Pages {
            base,
            held,
            spare,
            spare_count: total - first,
            next: first,
            keep: KEPT_BACK.min((total - first) / 8),
            urgent: 0,
        }
    }

    pub fn total(&self) -> u32 {
        self.held.len() as u32
    }

    /// How many pages `alloc` can still give.
    pub fn free(&self) -> u32 {
        let keep = if self.urgent > 0 { 0 } else { self.keep };
        self.spare_count.saturating_sub(keep)
    }

    /// A free page with one holder. All free pages are zero (see `release`).
    fn take(&mut self) -> Option<u32> {
        if self.free() == 0 {
            return None;
        }
        // Going upward gives neighbours in the program neighbours in the world.
        let words = self.spare.len();
        let (word, bit) = (self.next as usize / 64, self.next % 64);
        let rest = self.spare[word] & (!0u64 << bit);
        let page = if rest != 0 {
            word as u32 * 64 + rest.trailing_zeros()
        } else {
            let found = (1..=words)
                .map(|i| (word + i) % words)
                .find(|&i| self.spare[i] != 0)?;
            found as u32 * 64 + self.spare[found].trailing_zeros()
        };
        self.spare[page as usize / 64] &= !(1 << (page % 64));
        self.spare_count -= 1;
        self.held[page as usize] = 1;
        self.next = if page + 1 < self.total() { page + 1 } else { 0 };
        Some(page)
    }

    /// A page of zeros with one holder. `None` if the world is full.
    pub fn alloc(&mut self) -> Option<u32> {
        let page = self.take()?;
        debug_assert!(self.bytes(page).iter().all(|&b| b == 0));
        Some(page)
    }

    /// A page that was laid out before the world kernel started (a file of
    /// the seed) gets its first holder. From then on it is a page like any other.
    pub fn adopt(&mut self, page: u32) {
        if self.held.get(page as usize) == Some(&PINNED) {
            self.held[page as usize] = 1;
        }
    }

    /// One more holder.
    pub fn hold(&mut self, page: u32) {
        let Some(held) = self.held.get_mut(page as usize) else {
            return;
        };
        match *held {
            PINNED => {}
            0 => {
                // A free page gets a holder without `alloc`: count it as taken.
                *held = 1;
                self.spare[page as usize / 64] &= !(1 << (page % 64));
                self.spare_count -= 1;
            }
            _ => *held += 1,
        }
    }

    /// One holder less. The page is free when none is left. It is set to zero
    /// here and not when it is taken again (contract, 8.5): a save finds it all
    /// zero and has nothing to write for it. After an install of npm packages
    /// nine of ten changed pages are free ones.
    pub fn release(&mut self, page: u32) {
        let Some(held) = self.held.get_mut(page as usize) else {
            return;
        };
        if *held == PINNED || *held == 0 {
            return;
        }
        *held -= 1;
        if *held == 0 {
            self.spare[page as usize / 64] |= 1 << (page % 64);
            self.spare_count += 1;
            self.bytes(page).fill(0);
        }
    }

    pub fn holders(&self, page: u32) -> u32 {
        self.held.get(page as usize).copied().unwrap_or(PINNED)
    }

    /// The 4,096 bytes of a world page.
    pub fn bytes(&mut self, page: u32) -> &mut [u8] {
        assert!(page < self.total(), "world page {page} does not exist");
        // SAFETY: the page lies inside world memory, which is always present
        // (5.3). The world kernel is one thread, and the slice lives no longer
        // than the borrow of `self`.
        unsafe {
            core::slice::from_raw_parts_mut(
                self.base.add(page as usize * PAGE as usize),
                PAGE as usize,
            )
        }
    }

    /// A new page with the bytes of `page`.
    pub fn copy(&mut self, page: u32) -> Option<u32> {
        assert!(page < self.total(), "world page {page} does not exist");
        let new = self.take()?;
        // SAFETY: two different pages inside world memory.
        unsafe {
            core::ptr::copy_nonoverlapping(
                self.base.add(page as usize * PAGE as usize),
                self.base.add(new as usize * PAGE as usize),
                PAGE as usize,
            )
        };
        Some(new)
    }
}

// ---------------------------------------------------------------------------
// All memories
// ---------------------------------------------------------------------------

enum Seat {
    Free,
    /// The number is given out; its `Memory` is being built, or is in use right now (`with`).
    Out,
    Here(Box<Memory>),
}

/// Memory without a file that several processes share (MAP_SHARED |
/// MAP_ANONYMOUS, or a shared mapping of /dev/zero). It holds its pages
/// itself, so they live as long as one area uses it.
struct SharedMemory {
    /// How many areas use it.
    areas: u32,
    /// World page of each of its pages that someone has touched.
    pages: BTreeMap<u64, u32>,
}

/// Counters, for tests and for the notes. Nothing depends on them.
#[derive(Clone, Copy, Debug, Default)]
pub struct Stats {
    /// Page faults that `Memory::fault` has seen.
    pub faults: u64,
    /// MAP calls made.
    pub maps: u64,
    /// Pages copied because they had more holders than one (copy on write).
    pub copies: u64,
    /// How often a space was found emptied by the kernel.
    pub emptied: u64,
    /// How often the tables of a space were cleared because the pool was used up.
    pub cleared_for_room: u64,
    /// Processes that were ended because the world was full.
    pub ended_for_room: u64,
}

/// The world's pages and the memory of every process, by space number.
pub struct Mems {
    pub pages: Pages,
    seats: Vec<Seat>,
    /// How many processes use each memory (vfork shares one).
    users: Vec<u32>,
    shared: Vec<Option<SharedMemory>>,
    /// How often all spaces were emptied by a put-back.
    lost: u64,
    /// Counts page faults; a memory notes the count of its last one (`Memory.stamp`).
    clock: u64,
    /// Processes that must end because the world is full, but whose call or
    /// fault was still being served. The main loop ends them (`end_doomed`).
    doomed: Vec<Pid>,
    pub stats: Stats,
}

impl Mems {
    pub fn new(base: *mut u8, total: u32, first: u32) -> Mems {
        Mems {
            pages: Pages::new(base, total, first),
            seats: (0..MAX_SPACES).map(|_| Seat::Free).collect(),
            users: vec![0; MAX_SPACES as usize],
            shared: Vec::new(),
            lost: 0,
            clock: 0,
            doomed: Vec::new(),
            stats: Stats::default(),
        }
    }

    /// The numbers of all memories that exist.
    pub fn spaces(&self) -> Vec<Space> {
        (0..MAX_SPACES)
            .filter(|&s| !matches!(self.seats[s as usize], Seat::Free))
            .collect()
    }

    /// How many pieces of shared memory without a file exist. For tests.
    pub fn shared_count(&self) -> usize {
        self.shared.iter().flatten().count()
    }
}

/// Runs `f` with the memory of `space`. While `f` runs, the memory is not in
/// the table: a second `with` for the same space inside `f` fails with EFAULT.
pub fn with<R>(
    w: &mut World,
    space: Space,
    f: impl FnOnce(&mut Memory, &mut World) -> R,
) -> Result<R, Errno> {
    let seat = w.mem.seats.get_mut(space as usize).ok_or(EFAULT)?;
    match core::mem::replace(seat, Seat::Out) {
        Seat::Here(mut m) => {
            let result = f(&mut m, w);
            if w.mem.users[space as usize] == 0 {
                // Its last process ended while the memory was in use.
                m.end(w);
                w.mem.seats[space as usize] = Seat::Free;
            } else {
                w.mem.seats[space as usize] = Seat::Here(m);
            }
            Ok(result)
        }
        other => {
            w.mem.seats[space as usize] = other;
            Err(EFAULT)
        }
    }
}

/// Puts a new memory into the table and gives its name. One process uses it.
pub fn add(w: &mut World, m: Memory) -> Space {
    let space = m.space;
    w.mem.seats[space as usize] = Seat::Here(Box::new(m));
    w.mem.users[space as usize] = 1;
    space
}

/// One more process uses this memory (vfork, until the child calls execve or ends).
pub fn share(w: &mut World, space: Space) {
    if let Some(users) = w.mem.users.get_mut(space as usize) {
        *users += 1;
    }
}

/// One process less uses this memory. When none is left, all its pages are
/// given back, its space is cleared, and the number is free.
pub fn release(w: &mut World, space: Space) {
    let Some(users) = w.mem.users.get_mut(space as usize) else {
        return;
    };
    if *users == 0 {
        return;
    }
    *users -= 1;
    if *users > 0 {
        return;
    }
    match core::mem::replace(&mut w.mem.seats[space as usize], Seat::Free) {
        Seat::Here(mut m) => m.end(w),
        // In use right now: `with` ends it when its work is done.
        Seat::Out => w.mem.seats[space as usize] = Seat::Out,
        Seat::Free => {}
    }
}

/// Gives up a memory that was made with `Memory::new` and never put into the table.
pub fn discard(w: &mut World, mut m: Memory) {
    m.end(w);
    w.mem.seats[m.space as usize] = Seat::Free;
}

/// Reads bytes out of the memory of a process. EFAULT if they are not all there.
pub fn get(w: &mut World, space: Space, at: u64, to: &mut [u8]) -> Result<(), Errno> {
    with(w, space, |m, w| m.get(w, at, to))?
}

/// Writes bytes into the memory of a process. EFAULT if it may not be written there.
pub fn put(w: &mut World, space: Space, at: u64, from: &[u8]) -> Result<(), Errno> {
    with(w, space, |m, w| m.put(w, at, from))?
}

/// A page fault of a program. `Err` = the signal to deliver.
pub fn fault(w: &mut World, space: Space, at: u64, write: bool, run: bool) -> Result<(), u32> {
    with(w, space, |m, w| m.fault(w, at, write, run)).unwrap_or(Err(SIGSEGV))
}

/// Reads a text that ends with a zero byte, at most `most` bytes long (ENAMETOOLONG if longer).
pub fn get_str(w: &mut World, space: Space, at: u64, most: usize) -> Result<Vec<u8>, Errno> {
    with(w, space, |m, w| {
        let mut text = Vec::new();
        let mut chunk = [0u8; 256];
        loop {
            // Read to the end of the page at most: the next page may not be there.
            let addr = at.checked_add(text.len() as u64).ok_or(EFAULT)?;
            let n = ((PAGE - addr % PAGE) as usize).min(chunk.len());
            m.get(w, addr, &mut chunk[..n])?;
            let end = chunk[..n].iter().position(|&c| c == 0);
            text.extend_from_slice(&chunk[..end.unwrap_or(n)]);
            if text.len() > most {
                return Err(ENAMETOOLONG);
            }
            if end.is_some() {
                return Ok(text);
            }
        }
    })?
}

/// Reads one plain structure (numbers only) out of the memory of a process.
pub fn read<T: Copy>(w: &mut World, space: Space, at: u64) -> Result<T, Errno> {
    let mut value = core::mem::MaybeUninit::<T>::uninit();
    // SAFETY: the bytes of `value` are filled by `get` before it is read, and
    // `T` is a structure of plain numbers, for which any bytes are a value.
    unsafe {
        let bytes = core::slice::from_raw_parts_mut(value.as_mut_ptr() as *mut u8, size_of::<T>());
        bytes.fill(0);
        get(w, space, at, bytes)?;
        Ok(value.assume_init())
    }
}

/// Writes one plain structure into the memory of a process.
pub fn write<T: Copy>(w: &mut World, space: Space, at: u64, value: &T) -> Result<(), Errno> {
    // SAFETY: `T` is a structure of plain numbers without gaps that matter.
    let bytes =
        unsafe { core::slice::from_raw_parts(value as *const T as *const u8, size_of::<T>()) };
    put(w, space, at, bytes)
}

/// Ends the processes that were chosen while their own call or fault was
/// being served (contract, 8.5: signal 9). The main loop calls this at the
/// start of every round, so none of them runs again.
pub fn end_doomed(w: &mut World) {
    for pid in core::mem::take(&mut w.mem.doomed) {
        crate::proc::end_process(w, pid, SIGKILL as i32);
    }
}

/// True if this process ends at the start of the next round, because the world is full.
pub fn is_doomed(w: &World, pid: Pid) -> bool {
    w.mem.doomed.contains(&pid)
}

/// After a put-back every space of the kernel is empty (contract, PUT).
/// Clears them once more, because the world kernel may have mapped pages
/// between the put-back and the moment it noticed, and notes in every memory
/// that nothing is shown. Each memory shows its last pages again at its next fault.
pub fn after_put_back(w: &mut World) {
    w.mem.lost += 1;
    let (lost, calls) = (w.mem.lost, w.calls.made);
    for space in 0..MAX_SPACES {
        match &mut w.mem.seats[space as usize] {
            // A free space is empty in the kernel too: `Memory::end` cleared it.
            Seat::Free => continue,
            // A memory that is in use right now sees the new count itself (`Memory::look`).
            Seat::Out => {}
            Seat::Here(m) => m.lost(lost, calls),
        }
        w.k.clear(space);
    }
}

/// True if a file of the tree is mapped as code of a running program right
/// now. Such a file is used in place (8.1): whoever writes into it changes
/// the program that runs. Linux answers ETXTBSY to that; files.rs can ask here.
pub fn runs_now(w: &World, ino: Ino) -> bool {
    w.mem.seats.iter().any(|seat| match seat {
        Seat::Here(m) => m.areas.values().any(|a| {
            a.prot & PROT_EXEC != 0
                && a.file
                    .is_some_and(|(open, _)| files::ino_of(w, open) == Some(ino))
        }),
        _ => false,
    })
}

// ---------------------------------------------------------------------------
// The memory of one process: its books
// ---------------------------------------------------------------------------

/// One piece of memory that a program asked for.
#[derive(Clone, Copy, Debug)]
pub struct Area {
    pub end: u64,
    /// PROT_READ, PROT_WRITE, PROT_EXEC.
    pub prot: u32,
    /// MAP_SHARED or MAP_PRIVATE; MAP_ANONYMOUS, MAP_GROWSDOWN, MAP_STACK.
    pub flags: u32,
    /// The open file behind it, and the byte of the file at the start of the area.
    pub file: Option<(OpenId, u64)>,
    /// Shared memory without a file: which, and its page at the start of the area.
    shared: Option<(u32, u64)>,
    /// More facts: `RAW`, `NO_WRITE`, `DONT_FORK`, `WIPE_ON_FORK`.
    more: u32,
}

/// The area shows world pages as they are (/dev/world): this memory does not hold them.
const RAW: u32 = 1;
/// A shared mapping of a file that was opened for reading only: it can never be made writable.
const NO_WRITE: u32 = 2;
/// A child does not get this area (MADV_DONTFORK).
const DONT_FORK: u32 = 4;
/// A child gets this area without its content (MADV_WIPEONFORK).
const WIPE_ON_FORK: u32 = 8;

/// How many pages one chunk covers: what one page table of the kernel shows (2 MB).
const CHUNK: u64 = 512;
/// No world page stands here.
const NONE: u32 = u32::MAX;
type Bits = [u64; CHUNK as usize / 64];

fn bit(bits: &Bits, i: usize) -> bool {
    bits[i / 64] >> (i % 64) & 1 != 0
}

fn set_bit(bits: &mut Bits, i: usize, on: bool) {
    if on {
        bits[i / 64] |= 1 << (i % 64);
    } else {
        bits[i / 64] &= !(1 << (i % 64));
    }
}

/// The slots of 512 neighbouring pages of a program.
struct Chunk {
    /// The world page at each page, or `NONE`.
    page: [u32; CHUNK as usize],
    /// The kernel's tables show the page. Only right while `epoch` is that of the memory.
    shown: Bits,
    /// ... and it is writable there.
    write: Bits,
    /// Writes go to the page itself, whoever else holds it (MAP_SHARED).
    shared: Bits,
    /// This memory does not hold the page (an area with `RAW`).
    raw: Bits,
    /// The page was made for the memory of a program (not a file's own page).
    own: Bits,
    /// How many slots are in use.
    used: u32,
    epoch: u64,
}

impl Chunk {
    fn new(epoch: u64) -> Chunk {
        Chunk {
            page: [NONE; CHUNK as usize],
            shown: [0; CHUNK as usize / 64],
            write: [0; CHUNK as usize / 64],
            shared: [0; CHUNK as usize / 64],
            raw: [0; CHUNK as usize / 64],
            own: [0; CHUNK as usize / 64],
            used: 0,
            epoch,
        }
    }

    fn slot(&self, i: usize, fresh: bool) -> Option<Slot> {
        (self.page[i] != NONE).then(|| Slot {
            page: self.page[i],
            shown: fresh && bit(&self.shown, i),
            write: fresh && bit(&self.write, i),
            shared: bit(&self.shared, i),
            raw: bit(&self.raw, i),
            own: bit(&self.own, i),
        })
    }
}

/// What the books say about one page of a program.
#[derive(Clone, Copy, Debug)]
struct Slot {
    page: u32,
    shown: bool,
    write: bool,
    shared: bool,
    raw: bool,
    own: bool,
}

/// With a fault go its neighbours of the same 64 KB that need no new page.
const AROUND: u64 = 16;
/// A program that fills its memory in order gets up to so many pages ahead of its touch.
const AHEAD: u64 = 16;
/// So many pages a memory remembers as shown lately. A program that uses more
/// pages than this again and again (Node uses some thousand) would come to a
/// standstill if the kernel emptied its space often: each time it would get
/// back what it needs last, and lose what it needs next.
const RECENT: usize = 32_768;
/// How many of them the first fault brings back after the space was emptied, at least.
const BATCH: usize = 512;
/// So many of them a child gets at fork. Most children start another program at once.
const RECENT_FOR_CHILD: usize = 512;
/// Beyond so many pages a change is not done page by page: the range is
/// taken out of the kernel's tables and comes back by faults.
const MANY: usize = 2 * MAP_MAX;

/// The memory of one Linux process (contract, 14.3).
pub struct Memory {
    pub space: Space,
    areas: BTreeMap<u64, Area>,
    /// The slots, by address / 2 MB.
    chunks: BTreeMap<u64, Box<Chunk>>,
    /// How many pages the program has touched, and how many of them were made for it.
    resident: u64,
    own_pages: u64,
    /// The start and the present end of the program's data segment (brk).
    pub brk_start: u64,
    pub brk: u64,
    /// Where the texts of the environment lie that the program was started with.
    pub environ: Range<u64>,
    /// Counts how often the kernel's tables of this space were emptied.
    epoch: u64,
    /// `Mems.lost` when this memory last looked.
    lost_seen: u64,
    /// The pages shown lately, oldest first. A page can be there twice or be gone meanwhile.
    recent: VecDeque<u64>,
    /// The kernel has emptied the space: the pages of `recent` that are not
    /// back yet, oldest first; whether the next fault brings a batch of them;
    /// how many that are; and how many Linux calls the world had made when the
    /// space was emptied last.
    missing: Vec<u64>,
    reshow: bool,
    batch: usize,
    calls_then: u64,
    /// The kernel may hold tables for this space.
    kernel_used: bool,
    /// `Mems.clock` at its last fault.
    stamp: u64,
    /// The memory this one was forked from.
    peer: Option<Space>,
}

impl Memory {
    /// An empty memory in a free space. EAGAIN if all 256 spaces are in use.
    pub fn new(w: &mut World) -> Result<Memory, Errno> {
        let space = w
            .mem
            .seats
            .iter()
            .position(|s| matches!(s, Seat::Free))
            .ok_or(EAGAIN)?;
        w.mem.seats[space] = Seat::Out;
        // A free space is empty in the kernel: `end` cleared it, and so does every put-back.
        Ok(Memory {
            space: space as u32,
            areas: BTreeMap::new(),
            chunks: BTreeMap::new(),
            resident: 0,
            own_pages: 0,
            brk_start: 0,
            brk: 0,
            environ: 0..0,
            epoch: 0,
            lost_seen: w.mem.lost,
            recent: VecDeque::new(),
            missing: Vec::new(),
            reshow: false,
            batch: BATCH,
            calls_then: 0,
            kernel_used: false,
            stamp: w.mem.clock,
            peer: None,
        })
    }

    /// The area that holds an address, with its start.
    pub fn area_at(&self, addr: u64) -> Option<(u64, Area)> {
        self.areas
            .range(..=addr)
            .next_back()
            .filter(|(_, a)| addr < a.end)
            .map(|(s, a)| (*s, *a))
    }

    /// All areas, in order: (start, area). For /proc/PID/maps.
    pub fn areas(&self) -> impl Iterator<Item = (u64, Area)> + '_ {
        self.areas.iter().map(|(s, a)| (*s, *a))
    }

    /// What /proc/PID/maps writes behind an area that has no file: `[heap]`, `[stack]` or nothing.
    pub fn label(&self, start: u64, area: &Area) -> &'static str {
        let up = |v: u64| v.div_ceil(PAGE) * PAGE;
        if area.flags & MAP_GROWSDOWN != 0 && area.end == STACK_TOP {
            "[stack]"
        } else if area.file.is_none() && start >= up(self.brk_start) && area.end <= up(self.brk) {
            "[heap]"
        } else {
            ""
        }
    }

    /// How many pages the program has touched.
    pub fn resident(&self) -> u64 {
        self.resident
    }

    /// How many of its pages were made for it: zeroed memory and copies. The
    /// pages of files that it only looks at do not count.
    pub fn own_pages(&self) -> u64 {
        self.own_pages
    }

    // ----- areas ---------------------------------------------------------------

    /// True if nothing of `from..to` is in use.
    fn is_free(&self, from: u64, to: u64) -> bool {
        self.areas
            .range(..to)
            .next_back()
            .is_none_or(|(_, a)| a.end <= from)
    }

    /// The highest free room of `len` bytes between `low` and `top`.
    fn find_room(&self, len: u64, low: u64, top: u64) -> Option<u64> {
        let mut top = top;
        for (&start, area) in self.areas.range(..top).rev() {
            if area.end <= top && top - area.end >= len {
                break;
            }
            // Below a growing stack some room stays free for it.
            let gap = if area.flags & MAP_GROWSDOWN != 0 {
                STACK_GAP
            } else {
                0
            };
            top = top.min(start.saturating_sub(gap));
            if top < low.saturating_add(len) {
                return None;
            }
        }
        (top >= low.saturating_add(len)).then(|| top - len)
    }

    /// One more area uses what is behind `area`.
    fn hold_backing(w: &mut World, area: &Area) {
        if let Some((open, _)) = area.file {
            files::hold(w, open);
        }
        if let Some((object, _)) = area.shared
            && let Some(Some(shared)) = w.mem.shared.get_mut(object as usize)
        {
            shared.areas += 1;
        }
    }

    /// One area less uses what is behind `area`.
    fn release_backing(w: &mut World, area: &Area) {
        if let Some((open, _)) = area.file {
            files::release(w, open);
        }
        if let Some((object, _)) = area.shared {
            let Some(seat) = w.mem.shared.get_mut(object as usize) else {
                return;
            };
            let Some(shared) = seat.as_mut() else { return };
            shared.areas -= 1;
            if shared.areas == 0 {
                let gone = seat.take().unwrap();
                for page in gone.pages.into_values() {
                    w.mem.pages.release(page);
                }
            }
        }
    }

    /// Cuts the area that crosses `at` into two.
    fn split(&mut self, w: &mut World, at: u64) {
        let Some((start, area)) = self.area_at(at) else {
            return;
        };
        if start == at {
            return;
        }
        let upper = Area {
            file: area
                .file
                .map(|(open, offset)| (open, offset + (at - start))),
            shared: area
                .shared
                .map(|(object, first)| (object, first + (at - start) / PAGE)),
            ..area
        };
        Memory::hold_backing(w, &upper);
        self.areas.get_mut(&start).unwrap().end = at;
        self.areas.insert(at, upper);
    }

    /// Joins the area that ends at `at` with the one that starts there, if
    /// they are two halves of the same thing.
    fn join(&mut self, w: &mut World, at: u64) {
        let Some((&low_start, &low)) = self.areas.range(..at).next_back() else {
            return;
        };
        let Some(&high) = self.areas.get(&at) else {
            return;
        };
        let same = low.end == at
            && low.prot == high.prot
            && low.flags == high.flags
            && low.more == high.more
            && low.flags & MAP_GROWSDOWN == 0
            && match (low.file, high.file) {
                (None, None) => true,
                (Some((a, x)), Some((b, y))) => a == b && x + (at - low_start) == y,
                _ => false,
            }
            && match (low.shared, high.shared) {
                (None, None) => true,
                (Some((a, x)), Some((b, y))) => a == b && x + (at - low_start) / PAGE == y,
                _ => false,
            };
        if !same {
            return;
        }
        self.areas.remove(&at);
        self.areas.get_mut(&low_start).unwrap().end = high.end;
        Memory::release_backing(w, &high); // one area holds it now, not two
    }

    /// The area of an address, as a touch of the program finds it: if the
    /// address lies below a growing stack and may belong to it, the stack grows.
    fn area_for(&mut self, addr: u64) -> Option<(u64, Area)> {
        if let Some(found) = self.area_at(addr) {
            return Some(found);
        }
        let (&start, &area) = self.areas.range(addr..).next()?;
        let page = addr / PAGE * PAGE;
        if area.flags & MAP_GROWSDOWN == 0 || area.end - page > STACK_ROOM {
            return None;
        }
        let below = self.areas.range(..page).next_back().map(|(_, a)| a.end);
        if below.is_some_and(|end| end.saturating_add(STACK_GAP) > page) {
            return None;
        }
        self.areas.remove(&start);
        self.areas.insert(page, area);
        Some((page, area))
    }

    // ----- slots ---------------------------------------------------------------

    fn slot(&self, vpage: u64) -> Option<Slot> {
        let chunk = self.chunks.get(&(vpage / CHUNK))?;
        chunk.slot((vpage % CHUNK) as usize, chunk.epoch == self.epoch)
    }

    /// The chunk of a page with its "shown" bits brought up to this epoch. Made if it is not there.
    fn chunk_mut(&mut self, vpage: u64) -> &mut Chunk {
        let epoch = self.epoch;
        let chunk = self
            .chunks
            .entry(vpage / CHUNK)
            .or_insert_with(|| Box::new(Chunk::new(epoch)));
        if chunk.epoch != epoch {
            chunk.shown = [0; CHUNK as usize / 64];
            chunk.write = [0; CHUNK as usize / 64];
            chunk.epoch = epoch;
        }
        chunk
    }

    /// Puts a world page at a page of the program. The kernel's tables do not show it yet.
    fn set_slot(&mut self, vpage: u64, page: u32, shared: bool, raw: bool, own: bool) {
        let i = (vpage % CHUNK) as usize;
        let chunk = self.chunk_mut(vpage);
        let new = chunk.page[i] == NONE;
        let was_own = bit(&chunk.own, i);
        chunk.page[i] = page;
        set_bit(&mut chunk.shown, i, false);
        set_bit(&mut chunk.write, i, false);
        set_bit(&mut chunk.shared, i, shared);
        set_bit(&mut chunk.raw, i, raw);
        set_bit(&mut chunk.own, i, own);
        if new {
            chunk.used += 1;
            self.resident += 1;
        }
        self.own_pages = self.own_pages + own as u64 - was_own as u64;
    }

    /// Takes the slot of a page away. The caller gives the world page back.
    fn take_slot(&mut self, vpage: u64) -> Option<Slot> {
        let slot = self.slot(vpage)?;
        let i = (vpage % CHUNK) as usize;
        let chunk = self.chunks.get_mut(&(vpage / CHUNK))?;
        chunk.page[i] = NONE;
        for bits in [
            &mut chunk.shown,
            &mut chunk.write,
            &mut chunk.shared,
            &mut chunk.raw,
            &mut chunk.own,
        ] {
            set_bit(bits, i, false);
        }
        chunk.used -= 1;
        if chunk.used == 0 {
            self.chunks.remove(&(vpage / CHUNK));
        }
        self.resident -= 1;
        self.own_pages -= slot.own as u64;
        Some(slot)
    }

    /// Notes what the kernel's tables show of a page that has a slot.
    fn mark(&mut self, vpage: u64, shown: bool, write: bool) {
        if self.slot(vpage).is_none() {
            return;
        }
        let i = (vpage % CHUNK) as usize;
        let chunk = self.chunk_mut(vpage);
        set_bit(&mut chunk.shown, i, shown);
        set_bit(&mut chunk.write, i, shown && write);
    }

    /// The slots of the pages `from..to` (page numbers, not addresses).
    fn slots_in(&self, from: u64, to: u64) -> Vec<(u64, Slot)> {
        let mut found = Vec::new();
        if from >= to {
            return found;
        }
        for (&key, chunk) in self.chunks.range(from / CHUNK..=(to - 1) / CHUNK) {
            let base = key * CHUNK;
            let fresh = chunk.epoch == self.epoch;
            for vpage in from.max(base)..to.min(base + CHUNK) {
                if let Some(slot) = chunk.slot((vpage - base) as usize, fresh) {
                    found.push((vpage, slot));
                }
            }
        }
        found
    }

    // ----- the kernel's tables ---------------------------------------------------

    /// Looks whether a put-back has emptied all spaces since this memory last looked.
    fn look(&mut self, w: &World) {
        if self.lost_seen != w.mem.lost {
            self.lost(w.mem.lost, w.calls.made);
        }
    }

    /// A put-back has emptied the space, and `after_put_back` has cleared it.
    fn lost(&mut self, count: u64, calls: u64) {
        self.lost_seen = count;
        self.miss_all(calls);
        self.kernel_used = false;
    }

    /// The kernel's tables show nothing any more, and the program will want
    /// its last pages back: from now on they are `missing`. `calls` = how many
    /// Linux calls the world has made so far.
    fn miss_all(&mut self, calls: u64) {
        let mut missing = core::mem::take(&mut self.missing);
        // Those that came back since the last time are in `recent` too.
        missing.retain(|&vpage| !self.slot(vpage).is_some_and(|slot| slot.shown));
        missing.extend(self.recent.drain(..));
        let too_many = missing.len().saturating_sub(RECENT);
        missing.drain(..too_many);
        self.missing = missing;
        self.batch = match calls - self.calls_then {
            0 => (self.batch * 2).min(RECENT), // it only faulted: it needs more pages at once
            1 | 2 => self.batch,
            _ => (self.batch / 4 * 3).max(BATCH),
        };
        self.calls_then = calls;
        self.reshow = true;
        self.epoch += 1;
    }

    /// Notes that the kernel's tables show nothing of this memory any more,
    /// and that nothing shall be shown again before the program asks for it.
    pub fn forget_kernel(&mut self) {
        self.epoch += 1;
        self.kernel_used = false;
        self.missing.clear();
        self.reshow = false;
        self.recent.clear();
    }

    /// The kernel has emptied the space, for example at a put-back. The books
    /// are kept: the next fault of the program shows its last pages again.
    pub fn kernel_lost_it(&mut self) {
        self.miss_all(self.calls_then);
    }

    /// Clears the tables of this space in the kernel and forgets what they showed.
    fn clear(&mut self, w: &mut World) {
        w.k.clear(self.space);
        self.forget_kernel();
    }

    /// Hands entries to MAP, in order. Gives how many the kernel took: fewer
    /// than all = the world's pool of page tables is used up. -1 = the kernel
    /// refused an entry, which must not happen.
    fn show(&mut self, w: &mut World, entries: &[MapEntry]) -> isize {
        self.show_as(w, entries, true)
    }

    /// Like `show`. Without `news`, the pages stand in the list of recent pages already.
    fn show_as(&mut self, w: &mut World, entries: &[MapEntry], news: bool) -> isize {
        let mut done = 0;
        for part in entries.chunks(MAP_MAX) {
            w.mem.stats.maps += 1;
            let took = w.k.map(self.space, part);
            if took < 0 {
                crate::log!(
                    "mem: MAP gave {took} for space {}, address {:#x}, world page {}",
                    self.space,
                    part[0].vaddr,
                    part[0].wpage
                );
                return if done > 0 { done } else { -1 };
            }
            let took = (took as usize).min(part.len());
            self.note_shown(&part[..took], news);
            if took > 0 {
                self.kernel_used = true;
            }
            done += took as isize;
            if took < part.len() {
                break;
            }
        }
        done
    }

    /// Writes into the books what MAP has just put into the kernel's tables.
    fn note_shown(&mut self, entries: &[MapEntry], news: bool) {
        let mut at = 0;
        while let Some(first) = entries.get(at) {
            // Entries of the same chunk follow each other most of the time: look it up once for them.
            let key = first.vaddr / PAGE / CHUNK;
            let same = entries[at..]
                .iter()
                .take_while(|e| e.vaddr / PAGE / CHUNK == key)
                .count();
            if self.chunks.contains_key(&key) {
                self.chunk_mut(key * CHUNK); // brings its bits up to this epoch
            }
            let Some(chunk) = self.chunks.get_mut(&key) else {
                at += same;
                continue;
            };
            for e in &entries[at..at + same] {
                let vpage = e.vaddr / PAGE;
                let i = (vpage % CHUNK) as usize;
                if chunk.page[i] == NONE {
                    continue;
                }
                if news && !bit(&chunk.shown, i) {
                    self.recent.push_back(vpage);
                }
                set_bit(&mut chunk.shown, i, true);
                set_bit(&mut chunk.write, i, e.rights & MAP_WRITE != 0);
            }
            at += same;
        }
        let too_many = self.recent.len().saturating_sub(RECENT);
        self.recent.drain(..too_many);
    }

    /// Shows entries of which the first is the page that a program waits
    /// for. If the pool of page tables is used up, tables are cleared until
    /// that page fits (contract, 8.2: "No Linux call fails for this reason").
    fn show_needed(&mut self, w: &mut World, entries: &[MapEntry]) -> Result<(), u32> {
        loop {
            match self.show(w, entries) {
                0 => {
                    if !self.make_room(w) {
                        crate::log!(
                            "mem: no page tables for space {} even after clearing all spaces",
                            self.space
                        );
                        return Err(SIGKILL);
                    }
                }
                took if took > 0 => return Ok(()),
                _ => return Err(SIGSEGV),
            }
        }
    }

    /// Frees page tables of the kernel: those of another space, the one that
    /// faulted longest ago first, and when no other has any, those of this
    /// space. False if there is nothing left to clear.
    fn make_room(&mut self, w: &mut World) -> bool {
        let mut oldest: Option<(u64, usize)> = None;
        for (space, seat) in w.mem.seats.iter().enumerate() {
            if let Seat::Here(m) = seat
                && m.kernel_used
                && oldest.is_none_or(|(stamp, _)| m.stamp < stamp)
            {
                oldest = Some((m.stamp, space));
            }
        }
        if let Some((_, space)) = oldest {
            if let Seat::Here(m) = &mut w.mem.seats[space] {
                m.forget_kernel();
            }
            w.k.clear(space as u32);
            w.mem.stats.cleared_for_room += 1;
            return true;
        }
        if self.kernel_used {
            self.clear(w);
            w.mem.stats.cleared_for_room += 1;
            return true;
        }
        false
    }

    /// The kernel has emptied this space and said nothing (section 7).
    fn emptied(&mut self, w: &mut World) {
        w.mem.stats.emptied += 1;
        // From here on the books say "nothing is shown". Make sure that this is so.
        w.k.clear(self.space);
        self.miss_all(w.calls.made);
        self.kernel_used = false;
    }

    /// Shows the newest of the pages that are missing since the kernel emptied the space.
    fn bring_back(&mut self, w: &mut World) {
        self.reshow = false;
        let rest = self.missing.len().saturating_sub(self.batch);
        let mut batch = self.missing.split_off(rest);
        // They keep their place in the order in which the program came to need them.
        self.recent.extend(&batch);
        // Shown in the order of their addresses: neighbours need one look into
        // the books, and one piece of the kernel's tables.
        batch.sort_unstable();
        batch.dedup();
        let mut entries = Vec::with_capacity(batch.len());
        let mut chunk: Option<(u64, &Chunk)> = None;
        let mut area: Option<(u64, Area)> = None;
        for vpage in batch {
            let key = vpage / CHUNK;
            if chunk.is_none_or(|(of, _)| of != key) {
                chunk = self.chunks.get(&key).map(|c| (key, &**c));
            }
            let Some((_, c)) = chunk else { continue };
            let Some(slot) = c.slot((vpage % CHUNK) as usize, c.epoch == self.epoch) else {
                continue;
            };
            if slot.shown {
                continue; // it came back by a fault of its own
            }
            let addr = vpage * PAGE;
            if !area.is_some_and(|(start, a)| start <= addr && addr < a.end) {
                area = self.area_at(addr);
            }
            let Some((_, a)) = area.filter(|(_, a)| a.prot & RWX != 0) else {
                continue;
            };
            entries.push(MapEntry {
                vaddr: addr,
                wpage: slot.page,
                rights: rights_of(&a, &slot, w.mem.pages.holders(slot.page)),
            });
        }
        // If the pool is used up, the rest comes back by faults.
        self.show_as(w, &entries, false);
    }

    /// Takes `from..to` out of the kernel's tables if they show any of it.
    fn hide(&mut self, w: &mut World, from: u64, to: u64) {
        let shown: Vec<u64> = self
            .slots_in(from / PAGE, to / PAGE)
            .into_iter()
            .filter(|(_, slot)| slot.shown)
            .map(|(vpage, _)| vpage)
            .collect();
        let (Some(&first), Some(&last)) = (shown.first(), shown.last()) else {
            return;
        };
        for &vpage in &shown {
            self.mark(vpage, false, false);
        }
        w.k.unmap(self.space, first * PAGE, last - first + 1);
    }

    /// Brings the kernel's tables in line with the books for the pages of
    /// `from..to` that the tables show now (after mprotect).
    fn sync(&mut self, w: &mut World, from: u64, to: u64) {
        let shown: Vec<(u64, Slot)> = self
            .slots_in(from / PAGE, to / PAGE)
            .into_iter()
            .filter(|(_, slot)| slot.shown)
            .collect();
        if shown.is_empty() {
            return;
        }
        let mut entries = Vec::with_capacity(shown.len().min(MANY));
        let mut gone = shown.len() > MANY;
        if !gone {
            for (vpage, slot) in &shown {
                match self
                    .area_at(vpage * PAGE)
                    .filter(|(_, a)| a.prot & RWX != 0)
                {
                    Some((_, area)) => entries.push(MapEntry {
                        vaddr: vpage * PAGE,
                        wpage: slot.page,
                        rights: rights_of(&area, slot, w.mem.pages.holders(slot.page)),
                    }),
                    None => gone = true,
                }
            }
        }
        if gone {
            // Simple and always right: take the range out. What may stay comes back by faults.
            self.hide(w, from, to);
        } else if self.show(w, &entries) != entries.len() as isize {
            self.hide(w, from, to);
        }
    }

    // ----- pages ---------------------------------------------------------------

    /// A page of zeros for this memory. If the world is full, the process
    /// that holds the most pages is ended first (contract, 8.5).
    fn alloc_page(&mut self, w: &mut World) -> Result<u32, Errno> {
        loop {
            if let Some(page) = w.mem.pages.alloc() {
                return Ok(page);
            }
            if !self.end_the_biggest(w) {
                return Err(ENOMEM);
            }
        }
    }

    /// A copy of a world page for this memory.
    fn copy_page(&mut self, w: &mut World, from: u32) -> Result<u32, Errno> {
        loop {
            if let Some(page) = w.mem.pages.copy(from) {
                w.mem.stats.copies += 1;
                return Ok(page);
            }
            if !self.end_the_biggest(w) {
                return Err(ENOMEM);
            }
        }
    }

    /// The world is full. Ends the process that holds the most pages, with
    /// signal 9, and writes one line to /var/pilot/oom (contract, 8.5).
    /// True if another process was ended: pages may be free now. False if
    /// the biggest is the one whose call or fault is being served right now:
    /// then what it asked for fails, and it ends in the next round (`end_doomed`).
    fn end_the_biggest(&mut self, w: &mut World) -> bool {
        // Which memories belong to a process that can be ended.
        let mut pids: Vec<(Space, Pid)> = Vec::new();
        for pid in w.procs.pids() {
            if let Some(p) = w.procs.get(pid).filter(|p| p.ended.is_none()) {
                pids.push((p.space, pid));
            }
        }
        // The memory that asks, if a process lives in it (execve builds one that nobody lives in yet).
        let of_self = pids.iter().any(|&(space, _)| space == self.space);
        let mut biggest = of_self.then_some((self.own_pages, self.space));
        for (space, seat) in w.mem.seats.iter().enumerate() {
            if let Seat::Here(m) = seat
                && pids.iter().any(|&(s, _)| s == space as Space)
                && biggest.is_none_or(|(pages, _)| m.own_pages > pages)
            {
                biggest = Some((m.own_pages, space as Space));
            }
        }
        let Some((pages, victim)) = biggest else {
            return false; // no process is there to be ended: the files hold everything
        };
        let ended: Vec<Pid> = pids
            .iter()
            .filter(|&&(space, _)| space == victim)
            .map(|&(_, pid)| pid)
            .collect();
        // The process whose Linux call runs now, and whoever shares the memory
        // that is in use now, cannot be taken away under the running code.
        let busy = victim == self.space || ended.contains(&w.files.caller);
        for &pid in &ended {
            if w.mem.doomed.contains(&pid) {
                continue; // chosen already in this round, and written down
            }
            let line = alloc::format!(
                "the world is full: process {pid} ({}) held {pages} pages, the most, and was ended with signal 9\n",
                w.procs.get(pid).map(|p| p.short_name()).unwrap_or_default()
            );
            note_full(w, &line);
            w.mem.stats.ended_for_room += 1;
            if busy {
                w.mem.doomed.push(pid);
            }
        }
        if busy {
            return false;
        }
        for &pid in &ended {
            crate::proc::end_process(w, pid, SIGKILL as i32);
        }
        true
    }

    /// A page of shared memory without a file. Made at its first touch.
    fn shared_page(&mut self, w: &mut World, object: u32, n: u64) -> Result<u32, Errno> {
        let known = |w: &World| {
            w.mem
                .shared
                .get(object as usize)
                .and_then(|s| s.as_ref())
                .and_then(|s| s.pages.get(&n).copied())
        };
        if let Some(page) = known(w) {
            return Ok(page);
        }
        let page = self.alloc_page(w)?;
        match w.mem.shared.get_mut(object as usize) {
            Some(Some(shared)) => {
                shared.pages.insert(n, page);
                Ok(page)
            }
            _ => {
                w.mem.pages.release(page);
                Err(EFAULT)
            }
        }
    }

    /// The world page at page `vpage` of the program, which lies in `area`
    /// (that starts at `start`). Takes or makes the page at the first touch.
    /// With `write`, the page is one that this memory may write: a page with
    /// other holders is copied first.
    ///
    /// If it gives another page than the slot had, the kernel's tables may
    /// still show the old one: the caller must show the new page or hide the address.
    fn page_for(
        &mut self,
        w: &mut World,
        vpage: u64,
        start: u64,
        area: &Area,
        write: bool,
    ) -> Result<u32, Errno> {
        let Some(slot) = self.slot(vpage) else {
            let n = (vpage * PAGE - start) / PAGE;
            let shared = area.flags & MAP_SHARED != 0;
            if let Some((open, offset)) = area.file {
                // The file's own page, in place (contract, 8.1).
                let page = files::page(w, open, offset / PAGE + n)?;
                if page >= w.mem.pages.total() {
                    return Err(EIO);
                }
                let raw = area.more & RAW != 0;
                if !shared && write {
                    let copy = self.copy_page(w, page)?;
                    self.set_slot(vpage, copy, false, false, true);
                    return Ok(copy);
                }
                if !raw {
                    w.mem.pages.hold(page);
                }
                self.set_slot(vpage, page, shared, raw, false);
                return Ok(page);
            }
            if let Some((object, first)) = area.shared {
                let page = self.shared_page(w, object, first + n)?;
                w.mem.pages.hold(page);
                self.set_slot(vpage, page, true, false, false);
                return Ok(page);
            }
            let page = self.alloc_page(w)?;
            self.set_slot(vpage, page, false, false, true);
            return Ok(page);
        };
        if write && !slot.shared && (slot.raw || w.mem.pages.holders(slot.page) > 1) {
            // Copy on write.
            let copy = self.copy_page(w, slot.page)?;
            if !slot.raw {
                w.mem.pages.release(slot.page);
            }
            self.set_slot(vpage, copy, false, false, true);
            return Ok(copy);
        }
        Ok(slot.page)
    }

    /// A neighbour of a faulting page that has no slot yet: gets one if that
    /// costs no new page (the page of a file in place, or a page of shared
    /// memory that another process has made).
    fn neighbour(&mut self, w: &mut World, vpage: u64, start: u64, area: &Area) -> Option<Slot> {
        let n = (vpage * PAGE - start) / PAGE;
        if let Some((open, offset)) = area.file {
            if area.more & RAW != 0 {
                return None;
            }
            let page = files::page(w, open, offset / PAGE + n).ok()?;
            if page >= w.mem.pages.total() {
                return None;
            }
            w.mem.pages.hold(page);
            self.set_slot(vpage, page, area.flags & MAP_SHARED != 0, false, false);
        } else if let Some((object, first)) = area.shared {
            let page = *w
                .mem
                .shared
                .get(object as usize)?
                .as_ref()?
                .pages
                .get(&(first + n))?;
            w.mem.pages.hold(page);
            self.set_slot(vpage, page, true, false, false);
        } else {
            return None;
        }
        self.slot(vpage)
    }

    /// The program has touched page `vpage` of memory without a file for the
    /// first time. If the pages below it are there already, it fills its memory
    /// in order: then it gets as many pages ahead as that run is long, `AHEAD`
    /// at most. Gives the first page that it did not get.
    fn take_ahead(&mut self, w: &mut World, vpage: u64, start: u64, area: &Area) -> u64 {
        let lowest = start / PAGE;
        let run = (1..=AHEAD)
            .take_while(|n| vpage >= lowest + n && self.slot(vpage - n).is_some())
            .count() as u64;
        if run < 2 {
            return vpage + 1; // one neighbour is no run yet
        }
        // They stay inside the area and inside the 2 MB of one page table.
        let end = (vpage + 1 + run)
            .min(area.end / PAGE)
            .min((vpage / CHUNK + 1) * CHUNK);
        for near in vpage + 1..end {
            let plenty = w.mem.pages.free() > w.mem.pages.total() / 16;
            if !plenty || self.slot(near).is_some() {
                return near;
            }
            let Some(page) = w.mem.pages.alloc() else {
                return near;
            };
            self.set_slot(near, page, false, false, true);
        }
        end
    }

    /// Puts the page of `vpage` into the kernel's tables, and with it its
    /// neighbours of the same 64 KB and the same area that need no new page,
    /// and those up to `ahead` that were just taken for it.
    /// `write` = the program wanted to write.
    fn show_around(
        &mut self,
        w: &mut World,
        vpage: u64,
        start: u64,
        area: &Area,
        write: bool,
        ahead: u64,
    ) -> Result<(), u32> {
        let slot = self.slot(vpage).ok_or(SIGSEGV)?;
        let mut entries = Vec::with_capacity(AROUND as usize);
        entries.push(MapEntry {
            vaddr: vpage * PAGE,
            wpage: slot.page,
            rights: rights_of(area, &slot, w.mem.pages.holders(slot.page)),
        });
        // All of them lie in the 2 MB of one page table: they need no table that the first does not need.
        let first = (vpage / AROUND * AROUND).max(start / PAGE);
        let last = (vpage / AROUND * AROUND + AROUND)
            .min(area.end / PAGE)
            .max(ahead);
        for near in (first..last).filter(|&near| near != vpage) {
            let Some(slot) = self
                .slot(near)
                .or_else(|| self.neighbour(w, near, start, area))
            else {
                continue;
            };
            let rights = rights_of(area, &slot, w.mem.pages.holders(slot.page));
            // Shown already: only worth a line if a write may now go straight through.
            if slot.shown && (slot.write || !write || rights & MAP_WRITE == 0) {
                continue;
            }
            entries.push(MapEntry {
                vaddr: near * PAGE,
                wpage: slot.page,
                rights,
            });
        }
        self.show_needed(w, &entries)
    }

    // ----- the interface of 14.3 --------------------------------------------------

    /// mmap. `at` is the wanted address (0 = any); `file` is the open file
    /// and the byte in it where the mapping starts. Gives the address.
    pub fn map(
        &mut self,
        w: &mut World,
        at: u64,
        len: u64,
        prot: u32,
        flags: u32,
        file: Option<(OpenId, u64)>,
    ) -> Result<u64, Errno> {
        self.look(w);
        if len == 0 {
            return Err(EINVAL);
        }
        let len = len.checked_add(PAGE - 1).ok_or(ENOMEM)? / PAGE * PAGE;
        if len > USER_TOP {
            return Err(ENOMEM);
        }
        let shared = match flags & MAP_TYPE {
            MAP_PRIVATE => false,
            MAP_SHARED => true,
            MAP_SHARED_VALIDATE if flags & MAP_SYNC != 0 => return Err(EOPNOTSUPP),
            MAP_SHARED_VALIDATE => true,
            _ => return Err(EINVAL),
        };
        let prot = prot & RWX;
        let mut more = 0;
        let mut file = if flags & MAP_ANONYMOUS != 0 {
            None
        } else {
            file
        };
        if let Some((open, offset)) = file {
            if !offset.is_multiple_of(PAGE) {
                return Err(EINVAL);
            }
            if offset.checked_add(len).is_none() {
                return Err(EOVERFLOW);
            }
            let how = files::flags(w, open);
            if how & O_PATH != 0 {
                return Err(EBADF);
            }
            if how & O_ACCMODE == O_WRONLY {
                return Err(EACCES);
            }
            let kind = files::ino_of(w, open)
                .and_then(|ino| w.files.node(ino).ok())
                .map(|node| &node.kind);
            match kind {
                Some(Kind::File { .. }) => {}
                // Any page of the world, as it is.
                Some(Kind::Device(Dev::World)) => more |= RAW,
                // The old way to ask for memory without a file.
                Some(Kind::Device(Dev::Zero)) => file = None,
                _ => return Err(ENODEV),
            }
            if file.is_some() && shared && how & O_ACCMODE != O_RDWR {
                if prot & PROT_WRITE != 0 {
                    return Err(EACCES);
                }
                more |= NO_WRITE;
            }
        }
        if flags & MAP_GROWSDOWN != 0 && (shared || file.is_some()) {
            return Err(EINVAL);
        }

        let fixed = flags & (MAP_FIXED | MAP_FIXED_NOREPLACE) != 0;
        let start = if fixed {
            if !at.is_multiple_of(PAGE) {
                return Err(EINVAL);
            }
            if at.checked_add(len).is_none_or(|end| end > USER_TOP) {
                return Err(ENOMEM);
            }
            if flags & MAP_FIXED_NOREPLACE != 0 {
                if !self.is_free(at, at + len) {
                    return Err(EEXIST);
                }
            } else {
                self.unmap(w, at, len)?;
            }
            at
        } else {
            // The wish of the program, where it is free. Else the highest free room.
            let wish = at.checked_add(PAGE - 1).map_or(0, |a| a / PAGE * PAGE);
            let wish_fits = wish >= MMAP_LOW
                && wish.checked_add(len).is_some_and(|end| end <= USER_TOP)
                && self.is_free(wish, wish + len);
            if wish_fits {
                wish
            } else if flags & MAP_32BIT != 0 {
                self.find_room(len, LOW_2G.0, LOW_2G.1).ok_or(ENOMEM)?
            } else {
                self.find_room(len, MMAP_LOW, MMAP_TOP).ok_or(ENOMEM)?
            }
        };

        let mut kept = flags & (MAP_GROWSDOWN | MAP_STACK);
        kept |= if shared { MAP_SHARED } else { MAP_PRIVATE };
        let mut area = Area {
            end: start + len,
            prot,
            flags: kept,
            file,
            shared: None,
            more,
        };
        if file.is_none() {
            area.flags |= MAP_ANONYMOUS;
            if shared {
                // Memory that this process and its children share.
                let object = SharedMemory {
                    areas: 0,
                    pages: BTreeMap::new(),
                };
                let id = match w.mem.shared.iter().position(|s| s.is_none()) {
                    Some(free) => {
                        w.mem.shared[free] = Some(object);
                        free
                    }
                    None => {
                        w.mem.shared.push(Some(object));
                        w.mem.shared.len() - 1
                    }
                };
                area.shared = Some((id as u32, 0));
            }
        }
        Memory::hold_backing(w, &area);
        self.areas.insert(start, area);
        self.join(w, start);
        self.join(w, start + len);
        Ok(start)
    }

    /// mprotect.
    pub fn protect(&mut self, w: &mut World, at: u64, len: u64, prot: u32) -> Result<(), Errno> {
        self.look(w);
        let grows = prot & (PROT_GROWSDOWN | PROT_GROWSUP);
        if !at.is_multiple_of(PAGE)
            || grows == PROT_GROWSDOWN | PROT_GROWSUP
            || prot & !(RWX | PROT_SEM | PROT_GROWSDOWN | PROT_GROWSUP) != 0
        {
            return Err(EINVAL);
        }
        let prot = prot & RWX;
        if len == 0 {
            return Ok(());
        }
        let len = len.checked_add(PAGE - 1).ok_or(ENOMEM)? / PAGE * PAGE;
        let end = at.checked_add(len).ok_or(ENOMEM)?;
        if end > USER_TOP {
            return Err(ENOMEM);
        }
        let mut at = at;
        if grows != 0 {
            // "From the start of the stack that grows down to here": the C
            // library makes a stack runnable this way.
            let (start, area) = self.area_at(at).ok_or(ENOMEM)?;
            if grows == PROT_GROWSUP || area.flags & MAP_GROWSDOWN == 0 {
                return Err(EINVAL);
            }
            at = start;
        }
        // Every page of the range must belong to an area that can take the new rights.
        let mut covered = at;
        while covered < end {
            let (_, area) = self.area_at(covered).ok_or(ENOMEM)?;
            if prot & PROT_WRITE != 0 && area.more & NO_WRITE != 0 {
                return Err(EACCES);
            }
            covered = area.end;
        }
        self.split(w, at);
        self.split(w, end);
        let mut changed = false;
        for (_, area) in self.areas.range_mut(at..end) {
            changed |= area.prot != prot;
            area.prot = prot;
        }
        if changed {
            self.sync(w, at, end);
        }
        let inside: Vec<u64> = self.areas.range(at..=end).map(|(s, _)| *s).collect();
        for start in inside {
            self.join(w, start);
        }
        Ok(())
    }

    /// munmap.
    pub fn unmap(&mut self, w: &mut World, at: u64, len: u64) -> Result<(), Errno> {
        self.look(w);
        if !at.is_multiple_of(PAGE) || len == 0 {
            return Err(EINVAL);
        }
        let len = len.checked_add(PAGE - 1).ok_or(EINVAL)? / PAGE * PAGE;
        let end = at
            .checked_add(len)
            .filter(|&end| end <= USER_TOP)
            .ok_or(EINVAL)?;
        self.split(w, at);
        self.split(w, end);
        let inside: Vec<u64> = self.areas.range(at..end).map(|(s, _)| *s).collect();
        for start in inside {
            if let Some(area) = self.areas.remove(&start) {
                Memory::release_backing(w, &area);
            }
        }
        self.drop_pages(w, at, end);
        Ok(())
    }

    /// mremap: makes a mapping longer or shorter, and moves it if it must and may.
    ///
    /// Moving copies nothing: the world pages change their place in the books.
    /// `to` is the wanted place (MREMAP_FIXED). The C library asks for this when
    /// a program makes a large piece of memory longer.
    pub fn remap(
        &mut self,
        w: &mut World,
        at: u64,
        old: u64,
        new: u64,
        may_move: bool,
        to: Option<u64>,
    ) -> Result<u64, Errno> {
        self.look(w);
        let whole = |len: u64| len.checked_add(PAGE - 1).map(|len| len / PAGE * PAGE);
        let (old, new) = (whole(old).ok_or(EINVAL)?, whole(new).ok_or(EINVAL)?);
        if !at.is_multiple_of(PAGE) || new == 0 {
            return Err(EINVAL);
        }
        let (_, area) = self.area_at(at).ok_or(EFAULT)?;
        if old == 0 {
            // Linux makes a second view of shared memory for this. Nothing here needs it.
            crate::calls::refused_code(w, "mremap", 0);
            return Err(EINVAL);
        }
        let end = at.checked_add(old).ok_or(EINVAL)?;
        if let Some(to) = to {
            let goal = to.checked_add(new).filter(|&goal| goal <= USER_TOP);
            let goal = goal.filter(|_| to.is_multiple_of(PAGE)).ok_or(EINVAL)?;
            if to < end && at < goal {
                return Err(EINVAL); // the two overlap
            }
            if end > area.end {
                return Err(EFAULT);
            }
            self.unmap(w, to, new)?;
            if old > new {
                self.unmap(w, at + new, old - new)?;
            }
            self.carry(w, at, old.min(new), to, new);
            return Ok(to);
        }
        if old >= new {
            if old > new {
                self.unmap(w, at + new, old - new)?;
            }
            return Ok(at);
        }
        if end > area.end {
            return Err(EFAULT); // it reaches over the end of the area
        }
        let room = at.checked_add(new).filter(|&end| end <= USER_TOP);
        if end == area.end && room.is_some_and(|to| self.is_free(end, to)) {
            let start = self.area_at(at).unwrap().0;
            self.areas.get_mut(&start).unwrap().end = at + new;
            self.join(w, at + new);
            return Ok(at);
        }
        if !may_move {
            return Err(ENOMEM);
        }
        let to = self.find_room(new, MMAP_LOW, MMAP_TOP).ok_or(ENOMEM)?;
        self.carry(w, at, old, to, new);
        Ok(to)
    }

    /// Moves the `len` bytes at `at`, which lie in one area, to the free place
    /// `to`. There the area is `new` bytes long.
    fn carry(&mut self, w: &mut World, at: u64, len: u64, to: u64, new: u64) {
        self.split(w, at);
        self.split(w, at + len);
        let Some(area) = self.areas.remove(&at) else {
            return;
        };
        // The same thing lies behind it as before, so nobody has to count anew.
        self.areas.insert(
            to,
            Area {
                end: to + new,
                ..area
            },
        );
        let mut shown: Option<(u64, u64)> = None;
        for (vpage, slot) in self.slots_in(at / PAGE, (at + len) / PAGE) {
            self.take_slot(vpage);
            if slot.shown {
                shown = Some((shown.map_or(vpage, |s| s.0), vpage));
            }
            let there = vpage - at / PAGE + to / PAGE;
            self.set_slot(there, slot.page, slot.shared, slot.raw, slot.own);
        }
        if let Some((first, last)) = shown {
            w.k.unmap(self.space, first * PAGE, last - first + 1);
        }
        self.join(w, to);
        self.join(w, to + new);
    }

    /// Gives back the pages of `from..to`. The areas stay.
    fn drop_pages(&mut self, w: &mut World, from: u64, to: u64) {
        let mut shown: Option<(u64, u64)> = None;
        for (vpage, slot) in self.slots_in(from / PAGE, to / PAGE) {
            self.take_slot(vpage);
            if slot.shown {
                shown = Some((shown.map_or(vpage, |s| s.0), vpage));
            }
            if !slot.raw {
                w.mem.pages.release(slot.page);
            }
        }
        if let Some((first, last)) = shown {
            w.k.unmap(self.space, first * PAGE, last - first + 1);
        }
    }

    /// madvise. `MADV_DONTNEED` really gives zeros afterwards (8.5).
    pub fn advise(&mut self, w: &mut World, at: u64, len: u64, what: u32) -> Result<(), Errno> {
        self.look(w);
        let known = matches!(
            what,
            MADV_NORMAL
                | MADV_RANDOM
                | MADV_SEQUENTIAL
                | MADV_WILLNEED
                | MADV_DONTNEED
                | MADV_FREE
                | MADV_DONTFORK
                | MADV_DOFORK
                | MADV_MERGEABLE
                | MADV_UNMERGEABLE
                | MADV_HUGEPAGE
                | MADV_NOHUGEPAGE
                | MADV_DONTDUMP
                | MADV_DODUMP
                | MADV_WIPEONFORK
                | MADV_KEEPONFORK
                | MADV_COLD
                | MADV_PAGEOUT
                | MADV_POPULATE_READ
                | MADV_POPULATE_WRITE
        );
        if !known {
            crate::calls::refused_code(w, "madvise", what as u64);
            return Err(EINVAL);
        }
        if !at.is_multiple_of(PAGE) {
            return Err(EINVAL);
        }
        let len = len.checked_add(PAGE - 1).ok_or(EINVAL)? / PAGE * PAGE;
        let end = at.checked_add(len).ok_or(EINVAL)?;
        if end > USER_TOP {
            return Err(ENOMEM);
        }
        if len == 0 {
            return Ok(());
        }
        // The pieces of the range that lie in an area. A hole gives ENOMEM in
        // the end, and the pieces are done all the same, as on Linux.
        let mut pieces: Vec<(u64, u64, Area)> = Vec::new();
        let mut holes = false;
        let mut from = at;
        while from < end {
            match self.area_at(from) {
                Some((_, area)) => {
                    let to = area.end.min(end);
                    pieces.push((from, to, area));
                    from = to;
                }
                None => {
                    holes = true;
                    from = self.areas.range(from..end).next().map_or(end, |(s, _)| *s);
                }
            }
        }
        let plain = |a: &Area| a.flags & MAP_SHARED == 0 && a.file.is_none();
        match what {
            MADV_DONTNEED => {
                for &(from, to, area) in &pieces {
                    // A shared page belongs to its file or to all who share it: it keeps its bytes.
                    if area.flags & MAP_SHARED == 0 {
                        self.drop_pages(w, from, to);
                    }
                }
            }
            MADV_FREE => {
                // Linux may drop the pages now or later. Here: now.
                if !pieces.iter().all(|(_, _, a)| plain(a)) {
                    return Err(EINVAL);
                }
                for &(from, to, _) in &pieces {
                    self.drop_pages(w, from, to);
                }
            }
            MADV_DONTFORK | MADV_DOFORK | MADV_WIPEONFORK | MADV_KEEPONFORK => {
                let wipe = matches!(what, MADV_WIPEONFORK | MADV_KEEPONFORK);
                if wipe && !pieces.iter().all(|(_, _, a)| plain(a)) {
                    return Err(EINVAL);
                }
                let fact = if wipe { WIPE_ON_FORK } else { DONT_FORK };
                let on = matches!(what, MADV_DONTFORK | MADV_WIPEONFORK);
                for &(from, to, _) in &pieces {
                    self.split(w, from);
                    self.split(w, to);
                    for (_, area) in self.areas.range_mut(from..to) {
                        area.more = area.more & !fact | if on { fact } else { 0 };
                    }
                }
                let inside: Vec<u64> = self.areas.range(at..=end).map(|(s, _)| *s).collect();
                for start in inside {
                    self.join(w, start);
                }
            }
            MADV_POPULATE_READ | MADV_POPULATE_WRITE => {
                let write = what == MADV_POPULATE_WRITE;
                if holes {
                    return Err(ENOMEM);
                }
                let allowed = |a: &Area| a.prot & RWX != 0 && (!write || a.prot & PROT_WRITE != 0);
                if !pieces.iter().all(|(_, _, a)| allowed(a)) {
                    return Err(EINVAL);
                }
                let mut changed = Vec::new();
                let mut result = Ok(());
                'all: for &(from, to, _) in &pieces {
                    for vpage in from / PAGE..to / PAGE {
                        let Some((start, area)) = self.area_at(vpage * PAGE) else {
                            continue;
                        };
                        let before = self.slot(vpage);
                        match self.page_for(w, vpage, start, &area, write) {
                            Ok(page) => {
                                let stale = before.is_some_and(|s| s.shown && s.page != page);
                                if stale {
                                    changed.push((vpage, true));
                                }
                            }
                            Err(ENOMEM) => {
                                result = Err(ENOMEM);
                                break 'all;
                            }
                            Err(_) => {
                                result = Err(EFAULT);
                                break 'all;
                            }
                        }
                    }
                }
                self.follow(w, &changed);
                result?;
            }
            _ => {} // a hint: nothing to do
        }
        if holes { Err(ENOMEM) } else { Ok(()) }
    }

    /// A page fault at `at`: the program read, wrote (`write`) or ran (`run`)
    /// a page that the kernel's tables do not show that way. Puts the page
    /// into the space. `Err` = the signal to deliver (SIGSEGV, SIGBUS, or
    /// SIGKILL when the world is full and this process is the biggest).
    pub fn fault(&mut self, w: &mut World, at: u64, write: bool, run: bool) -> Result<(), u32> {
        self.look(w);
        w.mem.stats.faults += 1;
        w.mem.clock += 1;
        self.stamp = w.mem.clock;
        let Some((start, area)) = self.area_for(at) else {
            return Err(SIGSEGV);
        };
        // On this processor a page that may be written or run can also be read.
        let allowed = area.prot & RWX != 0
            && (!write || area.prot & PROT_WRITE != 0)
            && (!run || area.prot & PROT_EXEC != 0);
        if !allowed {
            return Err(SIGSEGV);
        }
        let vpage = at / PAGE;
        let had = |slot: &Slot| slot.shown && (!write || slot.write);
        // Spaces are a cache (section 7): the kernel may empty one at any time
        // and does not say so. The sign is a fault on a page that the kernel
        // had with rights enough for this touch.
        if self.slot(vpage).is_some_and(|slot| had(&slot)) {
            self.emptied(w);
        }
        if self.reshow {
            self.bring_back(w);
            if self.slot(vpage).is_some_and(|slot| had(&slot)) {
                return Ok(());
            }
        }
        let is_new = area.file.is_none() && area.shared.is_none() && self.slot(vpage).is_none();
        match self.page_for(w, vpage, start, &area, write) {
            Ok(_) => {}
            Err(ENOMEM) => return Err(SIGKILL),
            Err(_) => return Err(SIGBUS),
        }
        let ahead = if is_new {
            self.take_ahead(w, vpage, start, &area)
        } else {
            vpage + 1
        };
        self.show_around(w, vpage, start, &area, write, ahead)
    }

    /// fork: a new memory with the same content. No page is copied now. Both
    /// sides hold every page, and whoever writes first gets its own copy.
    pub fn fork(&mut self, w: &mut World) -> Result<Memory, Errno> {
        self.look(w);
        let mut child = Memory::new(w)?;
        child.brk_start = self.brk_start;
        child.brk = self.brk;
        child.environ = self.environ.clone();
        child.peer = Some(self.space);
        // The parent may not write its pages any more without a copy.
        let mut read_only: Vec<MapEntry> = Vec::new();
        let areas: Vec<(u64, Area)> = self.areas().collect();
        for (start, area) in areas {
            if area.more & DONT_FORK != 0 {
                continue;
            }
            Memory::hold_backing(w, &area);
            child.areas.insert(start, area);
            if area.more & WIPE_ON_FORK != 0 {
                continue;
            }
            for (vpage, slot) in self.slots_in(start / PAGE, area.end / PAGE) {
                if !slot.raw {
                    w.mem.pages.hold(slot.page);
                }
                // bad_cow (a broken build for the tests): parent and child go
                // on writing the same pages.
                let bad = cfg!(feature = "bad_cow") && !slot.raw;
                child.set_slot(vpage, slot.page, slot.shared || bad, slot.raw, slot.own);
                if bad && !slot.shared {
                    let (shown, write) = (slot.shown, slot.write);
                    self.set_slot(vpage, slot.page, true, false, slot.own);
                    self.mark(vpage, shown, write);
                } else if slot.write && !slot.shared {
                    self.mark(vpage, true, false);
                    read_only.push(MapEntry {
                        vaddr: vpage * PAGE,
                        wpage: slot.page,
                        rights: if area.prot & PROT_EXEC != 0 {
                            MAP_RUN
                        } else {
                            0
                        },
                    });
                }
            }
        }
        // MAP replaces an older mapping, so write access can be taken away.
        // For a very big program one CLEAR is cheaper; its pages come back by faults.
        if read_only.len() > MANY * 2 || self.show(w, &read_only) != read_only.len() as isize {
            w.k.clear(self.space);
            self.miss_all(w.calls.made);
            self.kernel_used = false;
        }
        // The child starts with the pages that its parent used last.
        // (If all of them are missing now, it starts with none and gets them by faults.)
        let skipped = self.recent.len().saturating_sub(RECENT_FOR_CHILD);
        let mut first: Vec<MapEntry> = Vec::with_capacity(self.recent.len() - skipped);
        for &vpage in self.recent.iter().skip(skipped) {
            let Some(slot) = child.slot(vpage) else {
                continue;
            };
            if slot.shown {
                continue;
            }
            let Some((_, area)) = child.area_at(vpage * PAGE) else {
                continue;
            };
            if area.prot & RWX == 0 {
                continue;
            }
            first.push(MapEntry {
                vaddr: vpage * PAGE,
                wpage: slot.page,
                rights: rights_of(&area, &slot, w.mem.pages.holders(slot.page)),
            });
            child.mark(vpage, true, false); // for now, so that it is listed once
        }
        for e in &first {
            child.mark(e.vaddr / PAGE, false, false);
        }
        child.show(w, &first);
        Ok(child)
    }

    /// When a memory ends, a memory it was forked from may be the only
    /// holder of pages again. `alone` lists such pages: (page of the program,
    /// world page). Those that the kernel shows read-only become writable
    /// there, without a fault for each.
    fn regain(&mut self, w: &mut World, alone: &[(u64, u32)]) {
        self.look(w);
        let mut entries = Vec::new();
        for &(vpage, page) in alone {
            let Some(slot) = self.slot(vpage) else {
                continue;
            };
            if slot.page != page || !slot.shown || slot.write || slot.shared || slot.raw {
                continue;
            }
            let Some((_, area)) = self.area_at(vpage * PAGE) else {
                continue;
            };
            let rights = rights_of(&area, &slot, w.mem.pages.holders(page));
            if rights & MAP_WRITE != 0 {
                entries.push(MapEntry {
                    vaddr: vpage * PAGE,
                    wpage: page,
                    rights,
                });
            }
        }
        if !entries.is_empty() {
            self.show(w, &entries);
        }
    }

    /// The world page behind a page of the program, if reading needs no new
    /// page: `None` = it reads as zeros.
    fn peek(
        &mut self,
        w: &mut World,
        vpage: u64,
        start: u64,
        area: &Area,
    ) -> Result<Option<u32>, Errno> {
        if let Some(slot) = self.slot(vpage) {
            return Ok(Some(slot.page));
        }
        let n = (vpage * PAGE - start) / PAGE;
        if let Some((open, offset)) = area.file {
            let page = files::page(w, open, offset / PAGE + n).map_err(|_| EFAULT)?;
            return if page < w.mem.pages.total() {
                Ok(Some(page))
            } else {
                Err(EFAULT)
            };
        }
        if let Some((object, first)) = area.shared {
            return Ok(w
                .mem
                .shared
                .get(object as usize)
                .and_then(|s| s.as_ref())
                .and_then(|s| s.pages.get(&(first + n)).copied()));
        }
        Ok(None)
    }

    /// Reads bytes of the program's memory.
    pub fn get(&mut self, w: &mut World, at: u64, to: &mut [u8]) -> Result<(), Errno> {
        self.get_as(w, at, to, false)
    }

    /// Like `get`. With `force`, also where the program itself may not read
    /// (PROT_NONE): for root's reads through /proc/PID/mem.
    pub fn get_as(
        &mut self,
        w: &mut World,
        at: u64,
        to: &mut [u8],
        force: bool,
    ) -> Result<(), Errno> {
        let mut done = 0;
        while done < to.len() {
            let addr = at.checked_add(done as u64).ok_or(EFAULT)?;
            let (start, area) = self
                .area_for(addr)
                .filter(|(_, a)| force || a.prot & RWX != 0)
                .ok_or(EFAULT)?;
            let from = (addr % PAGE) as usize;
            let n = (PAGE as usize - from).min(to.len() - done);
            match self.peek(w, addr / PAGE, start, &area)? {
                Some(page) => {
                    to[done..done + n].copy_from_slice(&w.mem.pages.bytes(page)[from..from + n])
                }
                None => to[done..done + n].fill(0),
            }
            done += n;
        }
        Ok(())
    }

    /// Writes bytes into the program's memory, where the program itself may write.
    pub fn put(&mut self, w: &mut World, at: u64, from: &[u8]) -> Result<(), Errno> {
        self.put_as(w, at, from, false)
    }

    /// Like `put`. With `force`, also where the program may only read: for
    /// the loader, and for root's writes through /proc/PID/mem. Such a write
    /// goes into a copy of the page, never into a file that others share.
    pub fn put_as(
        &mut self,
        w: &mut World,
        at: u64,
        from: &[u8],
        force: bool,
    ) -> Result<(), Errno> {
        self.look(w);
        // Pages whose place in the kernel's tables must follow: (page, the tables show an older page there).
        let mut changed: Vec<(u64, bool)> = Vec::new();
        let mut result = Ok(());
        let mut done = 0;
        while done < from.len() {
            let Some(addr) = at.checked_add(done as u64) else {
                result = Err(EFAULT);
                break;
            };
            let Some((start, area)) = self
                .area_for(addr)
                .filter(|(_, a)| a.prot & PROT_WRITE != 0 || (force && a.flags & MAP_SHARED == 0))
            else {
                result = Err(EFAULT);
                break;
            };
            let vpage = addr / PAGE;
            let before = self.slot(vpage);
            let Ok(page) = self.page_for(w, vpage, start, &area, true) else {
                result = Err(EFAULT);
                break;
            };
            match before {
                Some(slot) if slot.shown && slot.page == page => {}
                Some(slot) if slot.shown => changed.push((vpage, true)),
                _ => changed.push((vpage, false)),
            }
            let to = (addr % PAGE) as usize;
            let n = (PAGE as usize - to).min(from.len() - done);
            w.mem.pages.bytes(page)[to..to + n].copy_from_slice(&from[done..done + n]);
            done += n;
        }
        self.follow(w, &changed);
        result
    }

    /// After the world kernel itself has given pages of this memory a new
    /// world page or a first one: the kernel's tables follow. A page of which
    /// they show an older world page (`true`) must not stay as it is. The
    /// others are shown because the program will most likely touch what was
    /// just written for it; that saves one fault for each.
    fn follow(&mut self, w: &mut World, changed: &[(u64, bool)]) {
        if changed.is_empty() {
            return;
        }
        let mut entries = Vec::with_capacity(changed.len());
        let mut must = Vec::new();
        // Those that must follow come first, so a full pool of page tables hits the others.
        for stale in [true, false] {
            for &(vpage, _) in changed.iter().filter(|c| c.1 == stale) {
                let Some(slot) = self.slot(vpage) else {
                    continue;
                };
                let rights = match self.area_at(vpage * PAGE) {
                    Some((_, area)) if area.prot & RWX != 0 => {
                        rights_of(&area, &slot, w.mem.pages.holders(slot.page))
                    }
                    _ => continue,
                };
                if stale {
                    must.push(vpage);
                }
                entries.push(MapEntry {
                    vaddr: vpage * PAGE,
                    wpage: slot.page,
                    rights,
                });
            }
        }
        self.show(w, &entries);
        for vpage in must {
            if !self.slot(vpage).is_some_and(|slot| slot.shown) {
                w.k.unmap(self.space, vpage * PAGE, 1);
            }
        }
        // A page that the tables showed and that has no rights any more (PROT_NONE): take it out.
        for &(vpage, stale) in changed {
            let none = self
                .area_at(vpage * PAGE)
                .is_none_or(|(_, a)| a.prot & RWX == 0);
            if stale && none {
                w.k.unmap(self.space, vpage * PAGE, 1);
            }
        }
    }

    /// The world page behind an address, made if it is not there yet, and
    /// whether it is memory that processes share. For futex: a wait on shared
    /// memory is known by its world page, not by its address.
    pub fn page_at(&mut self, w: &mut World, at: u64) -> Result<(u32, bool), Errno> {
        self.look(w);
        let (start, area) = self
            .area_for(at)
            .filter(|(_, a)| a.prot & RWX != 0)
            .ok_or(EFAULT)?;
        let page = self
            .page_for(w, at / PAGE, start, &area, false)
            .map_err(|_| EFAULT)?;
        Ok((page, area.flags & MAP_SHARED != 0))
    }

    /// brk: moves the end of the data segment. Gives the end that holds afterwards.
    pub fn brk(&mut self, w: &mut World, to: u64) -> u64 {
        let up = |v: u64| v.div_ceil(PAGE) * PAGE;
        if to < self.brk_start || to >= MMAP_TOP {
            return self.brk;
        }
        let (old_end, new_end) = (up(self.brk), up(to));
        if new_end > old_end {
            // Linux leaves one page between the heap and what lies above it.
            if !self.is_free(old_end, new_end.saturating_add(PAGE)) {
                return self.brk;
            }
            let grown = self.map(
                w,
                old_end,
                new_end - old_end,
                PROT_READ | PROT_WRITE,
                MAP_PRIVATE | MAP_ANONYMOUS | MAP_FIXED_NOREPLACE,
                None,
            );
            if grown.is_err() {
                return self.brk;
            }
        } else if new_end < old_end && self.unmap(w, new_end, old_end - new_end).is_err() {
            return self.brk;
        }
        self.brk = to;
        self.brk
    }

    /// Gives every page and every file back and empties the space.
    pub fn end(&mut self, w: &mut World) {
        let peer = self.peer.take();
        let mut alone: Vec<(u64, u32)> = Vec::new();
        for (key, chunk) in core::mem::take(&mut self.chunks) {
            for i in 0..CHUNK as usize {
                let page = chunk.page[i];
                if page == NONE || bit(&chunk.raw, i) {
                    continue;
                }
                w.mem.pages.release(page);
                let lone = !bit(&chunk.shared, i) && w.mem.pages.holders(page) == 1;
                if peer.is_some() && lone && alone.len() < MAP_MAX {
                    alone.push((key * CHUNK + i as u64, page));
                }
            }
        }
        self.resident = 0;
        self.own_pages = 0;
        for area in core::mem::take(&mut self.areas).into_values() {
            Memory::release_backing(w, &area);
        }
        if self.kernel_used {
            w.k.clear(self.space);
        }
        self.forget_kernel();
        // The memory this one was forked from may write its pages again.
        if let Some(peer) = peer
            && !alone.is_empty()
            && let Some(seat) = w.mem.seats.get_mut(peer as usize)
        {
            match core::mem::replace(seat, Seat::Out) {
                Seat::Here(mut m) => {
                    m.regain(w, &alone);
                    w.mem.seats[peer as usize] = Seat::Here(m);
                }
                other => w.mem.seats[peer as usize] = other,
            }
        }
    }
}

/// The rights that the kernel's tables may give for a page: reading always;
/// running if the area allows it; writing if the area allows it and the page
/// may be written in place (it is shared on purpose, or this memory is its only holder).
fn rights_of(area: &Area, slot: &Slot, holders: u32) -> u32 {
    let mut rights = 0;
    if area.prot & PROT_WRITE != 0 && (slot.shared || (!slot.raw && holders == 1)) {
        rights |= MAP_WRITE;
    }
    if area.prot & PROT_EXEC != 0 {
        rights |= MAP_RUN;
    }
    rights
}

/// One line about a full world: into the log and into /var/pilot/oom
/// (contract, 8.5). The pages that `alloc` keeps back are for this.
fn note_full(w: &mut World, line: &str) {
    crate::log!("mem: {}", line.trim_end());
    w.mem.pages.urgent += 1;
    let _ = files::make_folders(w, b"/var/pilot");
    let fs = files::Fs::default();
    let flags = O_WRONLY | O_CREAT | O_APPEND;
    if let Ok(open) = files::open_path(w, &fs, files::ROOT, b"/var/pilot/oom", flags, 0o644) {
        let _ = files::write(w, open, None, line.as_bytes());
        files::release(w, open);
    }
    w.mem.pages.urgent -= 1;
}

// ---------------------------------------------------------------------------
// The Linux calls of this file
// ---------------------------------------------------------------------------

/// The broken build of T20: memory that is writable and runnable at once is refused.
fn refused_wx(prot: u32) -> bool {
    cfg!(feature = "bad_wx") && prot & (PROT_WRITE | PROT_EXEC) == PROT_WRITE | PROT_EXEC
}

pub fn sys_mmap(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    let (at, len, prot, flags, fd, offset) =
        (a[0], a[1], a[2] as u32, a[3] as u32, a[4] as i32, a[5]);
    if refused_wx(prot) {
        return Err(EACCES);
    }
    if !matches!(
        flags & MAP_TYPE,
        MAP_SHARED | MAP_PRIVATE | MAP_SHARED_VALIDATE
    ) {
        return Err(EINVAL);
    }
    let file = if flags & MAP_ANONYMOUS != 0 {
        None
    } else {
        Some((files::open_of(w, t, fd)?, offset))
    };
    let space = w.space_of(t)?;
    with(w, space, |m, w| m.map(w, at, len, prot, flags, file))?.map(|at| at as i64)
}

pub fn sys_munmap(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    let space = w.space_of(t)?;
    with(w, space, |m, w| m.unmap(w, a[0], a[1]))?.map(|()| 0)
}

pub fn sys_mprotect(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    if refused_wx(a[2] as u32) {
        return Err(EACCES);
    }
    let space = w.space_of(t)?;
    with(w, space, |m, w| m.protect(w, a[0], a[1], a[2] as u32))?.map(|()| 0)
}

pub fn sys_madvise(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    let space = w.space_of(t)?;
    with(w, space, |m, w| m.advise(w, a[0], a[1], a[2] as u32))?.map(|()| 0)
}

/// The place in world memory of an address in memory that processes share;
/// `None` for memory of its own, and where nothing is.
pub fn shared_place(w: &mut World, space: Space, at: u64) -> Option<u64> {
    match with(w, space, |m, w| m.page_at(w, at)) {
        Ok(Ok((page, true))) => Some(page as u64 * PAGE + at % PAGE),
        _ => None,
    }
}

pub fn sys_mremap(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    const MREMAP_MAYMOVE: u32 = 1;
    const MREMAP_FIXED: u32 = 2;
    const MREMAP_DONTUNMAP: u32 = 4;
    let (at, old, new, flags, to) = (a[0], a[1], a[2], a[3] as u32, a[4]);
    let may_move = flags & MREMAP_MAYMOVE != 0;
    let fixed = flags & MREMAP_FIXED != 0;
    if flags & !(MREMAP_MAYMOVE | MREMAP_FIXED | MREMAP_DONTUNMAP) != 0 || fixed && !may_move {
        return Err(EINVAL);
    }
    if flags & MREMAP_DONTUNMAP != 0 {
        crate::calls::refused_code(w, "mremap", flags as u64);
        return Err(EINVAL);
    }
    let space = w.space_of(t)?;
    let to = fixed.then_some(to);
    with(w, space, |m, w| m.remap(w, at, old, new, may_move, to))?.map(|at| at as i64)
}

/// msync: "write the changes of this shared mapping into its file". A shared
/// mapping shows the pages of the file itself, so they are there already.
pub fn sys_msync(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    const MS_ASYNC: u32 = 1;
    const MS_INVALIDATE: u32 = 2;
    const MS_SYNC: u32 = 4;
    let (at, len, flags) = (a[0], a[1], a[2] as u32);
    if flags & !(MS_ASYNC | MS_INVALIDATE | MS_SYNC) != 0
        || !at.is_multiple_of(PAGE)
        || flags & MS_ASYNC != 0 && flags & MS_SYNC != 0
    {
        return Err(EINVAL);
    }
    let len = len.checked_add(PAGE - 1).ok_or(ENOMEM)? / PAGE * PAGE;
    let end = at.checked_add(len).ok_or(ENOMEM)?;
    let space = w.space_of(t)?;
    with(w, space, |m, _| {
        let mut covered = at;
        while covered < end {
            covered = m.area_at(covered).ok_or(ENOMEM)?.1.end;
        }
        Ok(0)
    })?
}

pub fn sys_brk(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    let space = w.space_of(t)?;
    with(w, space, |m, w| m.brk(w, a[0]) as i64)
}
