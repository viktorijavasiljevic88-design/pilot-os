//! Floor program 1, history. STAND-IN: it has NO DISK and NO RECORD. NOT THE REAL HISTORY.
//!
//! The real history (contract, section 9) opens the disk, keeps every moment
//! of every world and the record, and nothing it said is ever lost. None of
//! that is here. At the end of the run everything is lost. What this program does:
//!
//! - It carries the first moment of world 0 inside its own file
//!   (tools/firstmoment makes it), writes it into world memory through its
//!   view of that memory (5.2), and calls PUT and RUN.
//! - When the lease is over and the kernel says `want`, it calls PAUSE and
//!   RUN again.
//! - It answers the door (section 11). SAVE keeps a moment in RAM. BACK first
//!   keeps the state before (9.4), then puts a moment back. LIST names the
//!   moments, HOLD keeps a world stopped. LOG and REPLAY need a record, so
//!   they are answered with FAILED.
//!
//! It keeps as many moments as fit into a fixed amount of memory and drops
//! the oldest first (`history::keep`). Whoever asks for a moment that is gone
//! is told so, with the nearest ones that are there.
//!
//! What it cannot do it does not fake: in SAVED and BACKED the number of the
//! record and its code are 0, because there is no record. There are no timer
//! saves (9.3): what a job does between two steps is in no moment.
#![cfg_attr(target_os = "none", no_std, no_main)]

#[cfg(target_os = "none")]
rt::program!(stand_in::main);

/// On an ordinary computer (`cargo test`) there is no program.
#[cfg(not(target_os = "none"))]
fn main() {}

#[cfg(target_os = "none")]
mod stand_in {
    extern crate alloc;

    use abi::kinds::history as kind;
    use abi::{
        LEASE, NO_LIMIT, PAUSE, PUT, RUN, STATE, TAKE, W_HISTORY, WorldInfo, WorldRegs, msg, want,
    };
    use alloc::format;
    use alloc::vec;
    use alloc::vec::Vec;
    use core::mem::offset_of;
    use core::ops::Range;
    use history::keep::{Keep, Limits, PAGE, Page};
    use rt::{Get, Put};

    /// The only world of this stand-in. World 1 stays Empty.
    const WORLD: u8 = 0;
    /// How long a lease lasts here. 9.3 gives 30 s. A short one makes every
    /// test show that it is asked for (`want`) and given again.
    const LEASE_HERE: u64 = 2_000_000_000;
    const _: () = assert!(LEASE_HERE <= LEASE);
    /// What the moments may take of the 64 MB heap: 48 MB of pages, 6 MB of
    /// tables, 3 MB for registers and the like.
    const LIMITS: Limits = Limits {
        pages: 48 * 256,
        leaves: 24_000,
        moments: 1_200,
    };
    /// `why` of a moment that was kept before going back (9.2).
    const BEFORE_GOING_BACK: u8 = 3;
    /// `kept_as`: the state before is in no new moment. Nothing had changed,
    /// or (only in this stand-in) there was no room for it.
    const NOT_KEPT: u32 = u32::MAX;
    /// The bytes of page 0 that history writes at every put-back.
    const OWN: Range<usize> = offset_of!(WorldInfo, epoch)..offset_of!(WorldInfo, moment) + 4;

    /// The first moment: one page with the registers, then the pages of the
    /// world. Empty = this build has none.
    static FIRST: &[u8] = include_bytes!(env!("PILOT_MOMENT0"));

    struct Keeper {
        /// World memory as this program sees it (5.2).
        base: *mut Page,
        pages: usize,
        keep: Keep,
        /// How often this world was put back since the start of the PC. The
        /// real history takes the number of a record (9.4).
        epoch: u64,
        /// The door wants the world to stay stopped.
        held: bool,
        renewed: u32,
    }

    /// A call of history for the world: gives rax.
    fn call(number: u64, b: u64, c: u64) -> i64 {
        // SAFETY: the pointers in `b` and `c` are those of the caller below.
        unsafe { rt::call(number, WORLD as u64, b, c).0 as i64 }
    }

    /// The fields that end SAVED and BACKED: code_no, code and full. All 0: there is no record.
    // CONTRACT? Section 11 has no value for "there is none". 0 is no number of
    // a record (9.1 counts from 1), so nobody can take it for one.
    fn no_code(m: Put) -> Vec<u8> {
        m.u64(0).raw(&[0; 8]).raw(&[0; 2]).done()
    }

    pub fn main() -> ! {
        rt::say("STAND-IN, not the real history: it has no disk and no record.");
        rt::say("It keeps moments in RAM only. All of it is lost when this PC stops.");
        let info = rt::info();
        let (base, pages) = (info.world_base[0], info.world_pages[0] as usize);
        if FIRST.len() <= PAGE || base == 0 {
            rt::say("No first moment is in this build, so world 0 stays Empty.");
            loop {
                rt::wait(0, NO_LIMIT);
            }
        }
        let (regs, first) = FIRST.split_at(PAGE);
        let regs = regs[..size_of::<WorldRegs>()].to_vec();
        let mut keeper = Keeper {
            base: base as *mut Page,
            pages,
            keep: Keep::new(first, pages, regs.clone(), rt::now().1, LIMITS),
            epoch: 0,
            held: false,
            renewed: 0,
        };
        // The first moment into world memory, which is all zero before (section 4, kernel step 6).
        for (to, from) in keeper.world().iter_mut().zip(first.chunks(PAGE)) {
            to[..from.len()].copy_from_slice(from);
        }
        keeper.start(&regs, 0);
        rt::say(&format!(
            "world 0: put in its first moment, {} of {pages} pages. It runs when the gate opens.",
            first.len() / PAGE
        ));

        let mut message = Vec::new();
        loop {
            let news = rt::wait(want(WORLD as u32) | msg(W_HISTORY), NO_LIMIT);
            if news & want(WORLD as u32) != 0 {
                // The real history looks here whether the world must be saved
                // first (9.3). This one only gives the lease again.
                call(PAUSE, 0, 0);
                keeper.run();
                keeper.renewed += 1;
                if keeper.renewed == 1 {
                    rt::say("world 0 wanted to run and its lease was over: renewed (said once)");
                }
            }
            while rt::recv(W_HISTORY, &mut message).is_ok() {
                if let Some(answer) = keeper.message(&message)
                    && rt::send(W_HISTORY, &answer).is_err()
                {
                    rt::say("an answer for the door is lost: the wire is full");
                }
            }
        }
    }

    impl Keeper {
        /// World memory. Only used while the world does not run: before its
        /// first RUN, or after PAUSE.
        fn world(&mut self) -> &'static mut [Page] {
            // SAFETY: the kernel maps `pages` pages here for the life of this
            // program, nobody else writes them while the world is paused, and
            // this program holds one such slice at a time.
            unsafe { core::slice::from_raw_parts_mut(self.base, self.pages) }
        }

        /// The world gets its lease and runs, unless the door keeps it stopped.
        fn run(&self) {
            if self.held {
                return;
            }
            match call(RUN, rt::now().0 + LEASE_HERE, 0) {
                0 => {}
                // Only PUT repairs a Broken world. The door puts it back.
                STATE => rt::say("world 0 does not run: it is broken"),
                error => panic!("RUN: error {error}"),
            }
        }

        /// The last steps of a put-back (9.4): a new epoch and the number of
        /// the moment into WorldInfo, PUT, RUN. The start is one too (section 4).
        fn start(&mut self, regs: &[u8], moment: u32) {
            self.epoch += 1;
            let mut own = [0; OWN.end - OWN.start];
            own[..8].copy_from_slice(&self.epoch.to_le_bytes());
            own[OWN.end - OWN.start - 4..].copy_from_slice(&moment.to_le_bytes());
            self.world()[0][OWN].copy_from_slice(&own);
            self.keep.note(&[1]); // page 0 was written
            assert!(regs.len() == size_of::<WorldRegs>());
            // SAFETY: as many bytes as the structure has, and any bytes are valid in it.
            let regs = unsafe { regs.as_ptr().cast::<WorldRegs>().read_unaligned() };
            let done = call(PUT, &raw const regs as u64, 0);
            assert!(done == 0, "PUT: error {done}");
            self.run();
        }

        /// PAUSE and TAKE: the registers. The pages that were written since
        /// the last time are noted.
        fn take(&mut self) -> Vec<u8> {
            let mut regs = WorldRegs {
                gpr: [0; 16],
                rip: 0,
                rflags: 0,
                fs_base: 0,
                gs_base: 0,
                fx: [0; 512],
            };
            let mut marks = vec![0u64; self.pages.div_ceil(64)];
            let ran = call(PAUSE, 0, 0);
            assert!(ran >= 0, "PAUSE: error {ran}");
            let count = call(TAKE, &raw mut regs as u64, marks.as_mut_ptr() as u64);
            assert!(count >= 0, "TAKE: error {count}");
            self.keep.note(&marks);
            // SAFETY: plain numbers without gaps; every byte is set.
            unsafe {
                core::slice::from_raw_parts((&raw const regs).cast(), size_of::<WorldRegs>())
                    .to_vec()
            }
        }

        /// One message of the door. Gives the answer, if there is one.
        fn message(&mut self, m: &[u8]) -> Option<Vec<u8>> {
            let (what, id, mut get) = Get::open(m)?;
            match what {
                kind::SAVE => {
                    let (world, why, step) = (get.u8()?, get.u8()?, get.u32()?);
                    let (_note, records) = (get.str(abi::MSG_MAX)?, get.u16()?);
                    if records != 0 || world != WORLD {
                        let why = "this stand-in keeps world 0 only, and no record";
                        return Some(failed(id, 1, &[], why));
                    }
                    get.end()?;
                    Some(self.save(id, why, step))
                }
                kind::BACK => {
                    let (world, to, _by) = (get.u8()?, get.u32()?, get.u8()?);
                    get.str(abi::MSG_MAX)?;
                    get.end()?;
                    if world != WORLD {
                        return Some(failed(id, 4, &[], "this stand-in keeps world 0 only"));
                    }
                    Some(self.back(id, to))
                }
                kind::HOLD => {
                    let (world, on) = (get.u8()?, get.u8()?);
                    get.end()?;
                    if world == WORLD {
                        self.held = on != 0;
                        if !self.held && call(PAUSE, 0, 0) >= 0 {
                            self.run();
                        }
                    }
                    Some(Put::new(kind::HELD, id).u8(world).done())
                }
                kind::LIST => {
                    let world = get.u8()?;
                    get.end()?;
                    let all: Vec<_> = match world {
                        WORLD => self.keep.list().rev().take(1000).collect(),
                        _ => Vec::new(),
                    };
                    let mut m = Put::new(kind::MOMENTS, id).u16(all.len() as u16);
                    for about in all {
                        m = m.u32(about.number).u64(0).u64(about.time);
                        m = m.u8(about.why).u32(about.step);
                    }
                    Some(m.done())
                }
                kind::LOG | kind::REPLAY => Some(failed(
                    id,
                    1,
                    &[],
                    "this is a stand-in: no disk and no record",
                )),
                _ => None,
            }
        }

        /// Keeps the world as it is now, also a Broken one: the door knows
        /// that it broke and does not count on such a moment.
        fn save(&mut self, id: u32, why: u8, step: u32) -> Vec<u8> {
            let regs = self.take();
            let (world, time) = (self.world(), rt::now().1);
            let before = self.keep.list().count();
            let kept = self.keep.save(world, regs, (why, step, time), 0);
            self.run();
            let Some((moment, pages)) = kept else {
                return failed(id, 2, &[], "there is no room in memory for this moment");
            };
            let dropped = before + 1 - self.keep.list().count();
            rt::say(&format!(
                "moment {moment} of world 0: {pages} pages changed; {} of {} pages are in use, {dropped} old moments were dropped",
                self.keep.used(),
                LIMITS.pages
            ));
            no_code(
                Put::new(kind::SAVED, id)
                    .u8(WORLD)
                    .u32(moment)
                    .u64(0) // no: the number of the record
                    .u32(pages as u32),
            )
        }

        /// Going back (9.4), also of a Broken world: first the state before is kept.
        // CONTRACT? 9.4 always keeps it. This stand-in has only so much memory.
        // If it does not fit, it goes back all the same: going back is the way
        // out of every trouble, also out of this one. The door says so.
        fn back(&mut self, id: u32, to: u32) -> Vec<u8> {
            if !self.keep.has(to) {
                let near = self.keep.near(to);
                let newest = self.keep.list().next_back().map_or(0, |about| about.number);
                let text = match to > newest {
                    true => format!("there is no moment {to} yet. The newest is {newest}"),
                    false => format!(
                        "moment {to} is gone. This build keeps moments only in memory, as many as fit into {} MB, and drops the oldest first",
                        LIMITS.pages / 256
                    ),
                };
                return failed(id, 4, &near, &text);
            }
            let regs = self.take();
            let (world, time) = (self.world(), rt::now().1);
            let mut kept_as = NOT_KEPT;
            if self.keep.changed(world, OWN) {
                match self
                    .keep
                    .save(world, regs, (BEFORE_GOING_BACK, 0, time), to)
                {
                    Some((moment, _)) => kept_as = moment,
                    None => rt::say("there is no room to keep the state before going back"),
                }
            }
            let (regs, pages) = self.keep.back(world, to).expect("it was there just now");
            self.start(&regs, to);
            rt::say(&format!(
                "world 0 is back at moment {to}: {pages} pages got their old bytes{}",
                match kept_as {
                    NOT_KEPT => alloc::string::String::new(),
                    moment => format!(", the state before is moment {moment}"),
                }
            ));
            no_code(
                Put::new(kind::BACKED, id)
                    .u8(WORLD)
                    .u32(to)
                    .u32(kept_as)
                    .u64(0), // no
            )
        }
    }

    fn failed(id: u32, why: u8, nearest: &[u32], text: &str) -> Vec<u8> {
        let mut m = Put::new(kind::FAILED, id).u8(why).u16(nearest.len() as u16);
        for moment in nearest {
            m = m.u32(*moment);
        }
        m.str(text.as_bytes()).done()
    }
}
