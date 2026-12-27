//! Worlds (sections 5.3, 5.4, 6 and 7): their memory, their spaces and their
//! one context.
//!
//! A world is one ring-3 program, its world kernel, which sees all memory of
//! the world at `WBASE` (the flat view). It lets Linux programs run with
//! ENTER, each in a space, whose page tables it fills with MAP. A Linux
//! program is no kernel object: its registers lie in a `Frame` in world memory.
//!
//! While an ENTER is not over, the registers of the Linux program are in
//! `World.thread`, and the world kernel stands still behind its `syscall`.
//! The ENTER ends when the program makes a call or a fault, when its 10 ms
//! are over, or at PAUSE. Then the registers go into the frame, and `regs` is
//! again the whole context of the world. An interrupt alone does not end it.

use crate::cpu;
use crate::mem::{self, ADDRESS, DIRTY, Frames, NO_RUN, PRESENT, RING3, WRITE};
use crate::program::RAX;
use abi::{
    EXC, FAULT, FRAME_ALIGN, Frame, LEASE, LOOK_BROKEN, LOOK_EMPTY, LOOK_PAUSED, LOOK_RUNNING,
    MAP_RUN, MAP_WRITE, MAX_SPACES, MapEntry, NO_LIMIT, PAGE, PUTBACK, RFLAGS_KEEP, RFLAGS_SET,
    SLICE, TIMEUP, USER_TOP, WBASE, WorldLook, WorldRegs,
};
use core::cell::Cell;
use core::sync::atomic::{AtomicU32, Ordering::Relaxed};

/// The memory of one world. This is the one place where the kernel finds the
/// RAM frame of a world page (7.3): `for_reading` and `for_writing`, both over
/// the same list. Later versions let worlds share frames; then only these change.
#[derive(Clone, Copy)]
pub struct Pages {
    /// The number of the RAM frame of each world page.
    frames: &'static [u32],
    /// `World.dirty` of section 6: one bit for each page that was written and
    /// that no page table remembers. A `Cell`, so that copies of `Pages` share it.
    written: &'static [Cell<u64>],
    /// The way back, from a frame to its page: for the frames from
    /// `first_frame` on, the number of the world page.
    first_frame: u64,
    page_of: &'static [u32],
}

impl Pages {
    const fn none() -> Pages {
        Pages {
            frames: &[],
            written: &[],
            first_frame: 0,
            page_of: &[],
        }
    }

    /// Takes zeroed memory for `count` pages, and the lists that belong to it.
    fn new(count: u64, frames: &mut Frames) -> Pages {
        let base = frames.take(count) / PAGE;
        let mut list = |len: u64, bytes: u64| mem::at(frames.take((len * bytes).div_ceil(PAGE)));
        let (numbers, back) = (list(count, 4).cast::<u32>(), list(count, 4).cast::<u32>());
        let words = count.div_ceil(64);
        let written = list(words, 8).cast::<Cell<u64>>();
        // SAFETY: fresh, zeroed memory of this size that nothing else uses, for good.
        unsafe {
            for page in 0..count as usize {
                numbers.add(page).write(base as u32 + page as u32);
                back.add(page).write(page as u32);
            }
            Pages {
                frames: core::slice::from_raw_parts(numbers, count as usize),
                written: core::slice::from_raw_parts(written, words as usize),
                first_frame: base,
                page_of: core::slice::from_raw_parts(back, count as usize),
            }
        }
    }

    pub fn count(&self) -> u32 {
        self.frames.len() as u32
    }

    /// The world page at an address of the flat view.
    pub fn number(virt: u64) -> Option<u64> {
        Some(virt.checked_sub(WBASE)? / PAGE)
    }

    /// Where a world page lies in RAM. `None` = the world has no such page.
    pub fn for_reading(&self, page: u64) -> Option<u64> {
        let frame = self.frames.get(usize::try_from(page).ok()?)?;
        Some(*frame as u64 * PAGE)
    }

    /// The same for a page that the kernel writes to now: it is marked as written.
    pub fn for_writing(&self, page: u64) -> Option<u64> {
        let at = self.for_reading(page)?;
        self.mark(page);
        Some(at)
    }

    fn mark(&self, page: u64) {
        if let Some(word) = self.written.get(page as usize / 64) {
            word.set(word.get() | 1 << (page % 64));
        }
    }

    /// A page-table entry of a space goes away, or its mark is read: if the
    /// page was written through it, the world remembers that.
    fn note(&self, entry: u64) {
        if entry & (PRESENT | DIRTY) == PRESENT | DIRTY {
            let frame = (entry & ADDRESS) / PAGE - self.first_frame;
            if let Some(page) = self.page_of.get(frame as usize) {
                self.mark(*page as u64);
            }
        }
    }

    /// All marks, as TAKE gives them (section 7): page `p` is bit `p % 64` of word `p / 64`.
    pub fn marks(&self) -> &[u8] {
        // SAFETY: plain numbers; nothing changes them while the slice is used.
        unsafe { core::slice::from_raw_parts(self.written.as_ptr().cast(), self.written.len() * 8) }
    }

    pub fn count_marks(&self) -> u32 {
        self.written
            .iter()
            .map(|word| word.get().count_ones())
            .sum()
    }

    pub fn forget_marks(&self) {
        self.written.iter().for_each(|word| word.set(0));
    }
}

/// The world's own pool of frames for the page tables of its spaces (5.4).
/// Each free frame holds the address of the next one.
struct Pool {
    first: u64,
}

impl Pool {
    fn give(&mut self, frame: u64) {
        // SAFETY: a frame of this pool that no page table uses any more.
        unsafe { mem::at(frame).cast::<u64>().write(self.first) };
        self.first = frame;
    }

    /// An empty frame, or `None` if the pool is used up.
    fn take(&mut self) -> Option<u64> {
        let frame = self.first;
        if frame == 0 {
            return None;
        }
        // SAFETY: a free frame of this pool.
        unsafe {
            self.first = mem::at(frame).cast::<u64>().read();
            mem::at(frame).write_bytes(0, PAGE as usize);
        }
        Some(frame)
    }

    /// Gives a table back with all tables below it. What was written through
    /// its entries is remembered in `pages`. `shift` is 39 for a top table;
    /// the upper half of that belongs to the kernel.
    fn give_tables(&mut self, table: u64, shift: u32, pages: &Pages) {
        for index in 0..if shift == 39 { 256 } else { 512 } {
            // SAFETY: `table` is a page table of a space of this world.
            let found = unsafe { *mem::entry(table, index) };
            if found & PRESENT != 0 {
                match shift {
                    12 => pages.note(found),
                    _ => self.give_tables(found & ADDRESS, shift - 9, pages),
                }
            }
        }
        self.give(table);
    }
}

/// Why ENTER comes back: reason, vector, error, address (section 7).
pub type Why = [u64; 4];
pub const TIME_IS_UP: Why = [TIMEUP, 0, 0, 0];

/// An ENTER that is not over.
pub struct Inside {
    /// The top page table of the space.
    pub top: u64,
    /// Where the frame lies in world memory.
    frame: u64,
    /// When the ENTER ends at the latest.
    pub until: u64,
}

pub struct World {
    /// Empty, Paused, Running or Broken, in the numbers of LOOK.
    pub state: u32,
    pub pages: Pages,
    /// The top page table of the flat view (5.3), made once at start.
    pub flat: u64,
    /// The registers of its one context, the world kernel.
    pub regs: WorldRegs,
    pub inside: Option<Inside>,
    /// The registers of the Linux program while `inside` is set: read from
    /// its frame and cleaned, so that they can be loaded as they are.
    pub thread: WorldRegs,
    /// The top page table of each space, 0 = empty.
    spaces: [u64; MAX_SPACES as usize],
    pool: Pool,
    /// The world kernel sleeps in WAIT, and what for.
    pub waiting: bool,
    pub mask: u64,
    pub until: u64,
    /// Events that are remembered until a WAIT returns them once.
    pub events: u64,
    pub lease: u64,
    /// history was told that only the lease is missing (`want`).
    pub asked: bool,
    /// It got the processor since the last TAKE.
    pub ran: bool,
    /// Why it broke: vector, error, address, rip.
    broke: (u32, u64, u64, u64),
}

const NO_REGS: WorldRegs = WorldRegs {
    gpr: [0; 16],
    rip: 0,
    rflags: 0,
    fs_base: 0,
    gs_base: 0,
    fx: [0; 512],
};

/// Makes registers that root could have written fit for the processor
/// (section 7, ENTER and PUT). False = an address in them cannot be used.
fn clean(regs: &mut WorldRegs) -> bool {
    regs.rflags = regs.rflags & RFLAGS_KEEP | RFLAGS_SET;
    // MXCSR: a bit that the processor does not know would be an exception in ring 0.
    let mxcsr = u32::from_le_bytes([regs.fx[24], regs.fx[25], regs.fx[26], regs.fx[27]]);
    regs.fx[24..28].copy_from_slice(&(mxcsr & cpu::mxcsr_bits()).to_le_bytes());
    regs.rip < USER_TOP && regs.fs_base < USER_TOP && regs.gs_base < USER_TOP
}

impl World {
    pub const fn none() -> World {
        World {
            state: LOOK_EMPTY,
            pages: Pages::none(),
            flat: 0,
            regs: NO_REGS,
            inside: None,
            thread: NO_REGS,
            spaces: [0; MAX_SPACES as usize],
            pool: Pool { first: 0 },
            waiting: false,
            mask: 0,
            until: NO_LIMIT,
            events: 0,
            lease: 0,
            asked: false,
            ran: false,
            broke: (0, 0, 0, 0),
        }
    }

    /// Makes the memory of the world, all zero, its flat view and its pool.
    /// The world stays Empty until history puts a moment in.
    pub fn build(&mut self, count: u32, frames: &mut Frames) {
        self.pages = Pages::new(count as u64, frames);
        self.flat = frames.take(1);
        mem::copy_kernel_half(frames.top, self.flat);
        for page in 0..count as u64 {
            let at = self.pages.for_reading(page).unwrap_or(0);
            // Present, readable, writable and runnable (5.3). The broken build
            // `bad_world_ro` takes writing away from code of the world kernel (8.1).
            let code = cfg!(feature = "bad_world_ro") && (256..432).contains(&page);
            let rights = if code { RING3 } else { RING3 | WRITE };
            mem::map(frames, self.flat, WBASE + page * PAGE, at, rights);
        }
        let tables = count as u64 / 64 + 512;
        let base = frames.take(tables);
        for table in (0..tables).rev() {
            self.pool.give(base + table * PAGE);
        }
    }

    // --- the calls of a world ---------------------------------------------

    /// ENTER up to the point where the Linux program can run. `None` = BAD.
    /// Else `inside` is set; and if the ENTER is over already, before the
    /// program has run, this says why. The caller then calls `leave`.
    pub fn enter(&mut self, space: u64, frame: u64, until: u64, now: u64) -> Option<Option<Why>> {
        let top = *self.spaces.get(space as usize)?;
        let page = self.pages.for_reading(frame / PAGE)?;
        if !frame.is_multiple_of(FRAME_ALIGN) {
            return None;
        }
        // SAFETY: a frame is 1,024 bytes at a multiple of 1,024, so it lies whole inside this page of the world.
        let from = unsafe { &*mem::at(page + frame % PAGE).cast::<Frame>() };
        self.thread = WorldRegs {
            gpr: from.gpr,
            rip: from.rip,
            rflags: from.rflags,
            fs_base: from.fs_base,
            gs_base: from.gs_base,
            fx: from.fx,
        };
        let good = clean(&mut self.thread);
        self.inside = Some(Inside {
            top,
            frame,
            until: until.min(now + SLICE),
        });
        Some(if !good {
            Some([EXC, 13, 0, 0])
        } else if until <= now {
            Some(TIME_IS_UP)
        } else if top == 0 {
            // An empty space: a page fault at rip, as when ring 3 fetches from a page that is not there.
            Some([FAULT, 14, 0x14, self.thread.rip])
        } else {
            None
        })
    }

    /// ENTER comes back: the registers of the Linux program and the reason go
    /// into its frame, and the reason into rax of the world kernel.
    pub fn leave(&mut self, why: Why) {
        let Some(Inside { frame, .. }) = self.inside.take() else {
            return;
        };
        if let Some(page) = self.pages.for_writing(frame / PAGE) {
            // SAFETY: as in `enter`. The world does not run now, so nobody else uses it.
            let to = unsafe { &mut *mem::at(page + frame % PAGE).cast::<Frame>() };
            let from = &self.thread;
            (to.gpr, to.rip, to.rflags) = (from.gpr, from.rip, from.rflags);
            (to.fs_base, to.gs_base, to.fx) = (from.fs_base, from.gs_base, from.fx);
            [to.reason, to.vector, to.error, to.addr] = why;
        }
        self.regs.gpr[RAX] = why[0];
        // Spaces are a cache, which the kernel may empty at any time (section 7).
        // With the test feature `shake_spaces` it does so at every tenth return.
        // The space that is loaded now is no danger: nobody takes a free table
        // before the world kernel runs, and then its flat view is loaded.
        if cfg!(feature = "shake_spaces") {
            static RETURNS: AtomicU32 = AtomicU32::new(1);
            if RETURNS.fetch_add(1, Relaxed).is_multiple_of(10) {
                (0..self.spaces.len()).for_each(|space| self.clear(space));
            }
        }
    }

    /// One entry of MAP. The caller has asked `checks::may_map`. False = the
    /// page tables of this world are used up.
    pub fn map(&mut self, space: usize, entry: &MapEntry, kernel_top: u64) -> bool {
        let World { spaces, pool, .. } = self;
        if spaces[space] == 0 {
            let Some(top) = pool.take() else {
                return false;
            };
            mem::copy_kernel_half(kernel_top, top);
            spaces[space] = top;
        }
        let slot = mem::last_entry(spaces[space], entry.vaddr, &mut || pool.take());
        let (Some(slot), Some(at)) = (slot, self.pages.for_reading(entry.wpage as u64)) else {
            return false;
        };
        let mut rights = PRESENT | RING3;
        if entry.rights & MAP_WRITE != 0 {
            rights |= WRITE;
        }
        if entry.rights & MAP_RUN == 0 {
            rights |= NO_RUN;
        }
        // SAFETY: an entry of a page table of this space, which is not loaded now.
        unsafe {
            self.pages.note(*slot); // an older mapping is replaced
            *slot = at | rights;
        }
        true
    }

    /// UNMAP. No table is given back (5.4).
    pub fn unmap(&mut self, space: usize, from: u64, to: u64) {
        let pages = self.pages;
        if self.spaces[space] != 0 {
            mem::each_page(self.spaces[space], 39, from, to, &mut |slot, _| {
                pages.note(*slot);
                *slot = 0;
            });
        }
    }

    /// CLEAR: the space is empty again and its tables are free.
    pub fn clear(&mut self, space: usize) {
        let top = core::mem::take(&mut self.spaces[space]);
        if top != 0 {
            self.pool.give_tables(top, 39, &self.pages);
        }
    }

    // --- the calls of history -----------------------------------------------

    /// PAUSE. The caller has ended an ENTER in progress, and a WAIT runs again
    /// later, so `regs` is the whole context. A Broken world stays Broken.
    ///
    /// A world that sleeps goes on sleeping, also after RUN, until something
    /// that it waits for has happened. If it woke up only because it was
    /// saved, history would have to save it again and again (9.3).
    pub fn pause(&mut self) {
        if self.state == LOOK_RUNNING {
            self.state = LOOK_PAUSED;
        }
    }

    /// TAKE, first half: every page that was written since the last TAKE has
    /// its mark in `pages`. The dirty bits of all page tables are read and
    /// cleared. None of these tables is loaded now, and the processor forgets
    /// them at every change of CR3, so it cannot remember an old bit.
    pub fn collect(&mut self) {
        let pages = self.pages;
        let end = WBASE + pages.count() as u64 * PAGE;
        mem::each_page(self.flat, 39, WBASE, end, &mut |slot, _| {
            pages.note(*slot);
            *slot &= !DIRTY;
        });
        // The broken build `bad_dirty` does not look at the spaces (T11).
        let known = |top: &u64| *top != 0 && !cfg!(feature = "bad_dirty");
        for top in self.spaces.into_iter().filter(known) {
            mem::each_page(top, 39, 0, USER_TOP, &mut |slot, _| {
                pages.note(*slot);
                *slot &= !DIRTY;
            });
        }
    }

    /// PUT without the wire: the registers, cleaned; all spaces empty; no
    /// page is marked as written; PUTBACK. False = BAD (registers).
    pub fn put(&mut self, regs: &WorldRegs) -> bool {
        let mut regs = *regs;
        if !clean(&mut regs) {
            return false;
        }
        for space in 0..self.spaces.len() {
            self.clear(space);
        }
        self.collect();
        self.pages.forget_marks();
        // The broken build `bad_regs` lets a world that goes back keep its registers (T11).
        if self.state == LOOK_EMPTY || !cfg!(feature = "bad_regs") {
            self.regs = regs;
        }
        (self.inside, self.waiting) = (None, false);
        (self.events, self.asked, self.ran) = (PUTBACK, false, false);
        self.state = LOOK_PAUSED;
        true
    }

    /// RUN. False = BAD: the lease is too long.
    pub fn run(&mut self, lease: u64, now: u64) -> bool {
        if lease > now.saturating_add(LEASE) {
            return false;
        }
        (self.state, self.lease, self.asked) = (LOOK_RUNNING, lease, false);
        true
    }

    // --- faults, and LOOK -----------------------------------------------------

    /// An exception in the world kernel itself (7.1). Only PUT repairs it.
    pub fn break_down(&mut self, vector: u64, error: u64, addr: u64) {
        self.state = LOOK_BROKEN;
        self.broke = (vector as u32, error, addr, self.regs.rip);
    }

    /// What LOOK shows the door: the state, and for a Broken world why it broke.
    pub fn look(&self) -> WorldLook {
        let broken = self.state == LOOK_BROKEN;
        let (vector, error, addr, rip) = if broken { self.broke } else { (0, 0, 0, 0) };
        WorldLook {
            state: self.state,
            vector,
            error,
            addr,
            rip,
        }
    }
}
