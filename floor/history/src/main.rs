//! Floor program 1, history. STAND-IN: it has NO DISK and NO RECORD. NOT THE REAL HISTORY.
//!
//! The real history (contract, section 9) opens the disk, keeps every moment
//! of every world and the record, and nothing it said is ever lost. None of
//! that is here. This program does only what a world needs to run at all:
//!
//! - It carries the first moment of world 0 inside its own file
//!   (tools/firstmoment makes it), writes it into world memory through its
//!   view of that memory (5.2), and calls PUT and RUN.
//! - When the lease is over and the kernel says `want`, it calls PAUSE and
//!   RUN again.
//! - It answers two messages of the door (section 11). SAVE: it keeps one
//!   moment in RAM, the newest. BACK: it puts that one back. Everything else
//!   is answered with FAILED or dropped.
//!
//! What it cannot do it does not fake: in SAVED and BACKED the number of the
//! record and its code are 0, because there is no record. What a world did
//! after the kept moment is not kept before it goes back. At the end of the
//! run everything is lost.
//!
//! Whoever writes the real history replaces this whole file.
#![cfg_attr(target_os = "none", no_std, no_main)]

#[cfg(target_os = "none")]
extern crate alloc;

#[cfg(target_os = "none")]
rt::program!(stand_in::main);

/// On an ordinary computer (`cargo test`) there is no program.
#[cfg(not(target_os = "none"))]
fn main() {}

#[cfg(target_os = "none")]
mod stand_in {
    use abi::kinds::history as kind;
    use abi::{LEASE, NO_LIMIT, PAUSE, PUT, RUN, TAKE, W_HISTORY, WorldInfo, WorldRegs, msg, want};
    use alloc::boxed::Box;
    use alloc::format;
    use alloc::vec;
    use alloc::vec::Vec;
    use core::mem::offset_of;
    use rt::{Get, Put};

    const PAGE: usize = abi::PAGE as usize;
    /// The only world of this stand-in. World 1 stays Empty.
    const WORLD: u8 = 0;
    /// How long a lease lasts here. 9.3 gives 30 s. A short one makes every
    /// test show that it is asked for (`want`) and given again.
    const LEASE_HERE: u64 = 2_000_000_000;
    const _: () = assert!(LEASE_HERE <= LEASE);

    /// The first moment: one page with the registers, then the pages of the
    /// world. Empty = this build has none.
    static FIRST: &[u8] = include_bytes!(env!("PILOT_MOMENT0"));

    /// Page `page` of the first moment. A page behind its end is zero.
    fn first(page: usize) -> &'static [u8] {
        let at = (page + 1) * PAGE;
        FIRST.get(at..at + PAGE).unwrap_or(&[0; PAGE])
    }

    /// World memory as this program sees it (5.2). The only place that touches it.
    struct View {
        base: *mut u8,
        pages: usize,
    }

    impl View {
        fn read(&self, page: usize, to: &mut [u8]) {
            assert!(page < self.pages && to.len() == PAGE);
            // SAFETY: the kernel maps `pages` pages here, and the world does not run now.
            unsafe { to.as_mut_ptr().copy_from(self.base.add(page * PAGE), PAGE) };
        }

        fn write(&mut self, page: usize, from: &[u8]) {
            self.write_at(page * PAGE, from);
        }

        fn write_at(&mut self, at: usize, from: &[u8]) {
            assert!(at + from.len() <= self.pages * PAGE);
            // SAFETY: as in `read`.
            unsafe { self.base.add(at).copy_from(from.as_ptr(), from.len()) };
        }
    }

    /// The one moment that is kept in RAM.
    struct Moment {
        number: u32,
        regs: Box<WorldRegs>,
        /// For each page its bytes. An empty one = the page is as in the first moment.
        pages: Vec<Vec<u8>>,
    }

    struct Keeper {
        view: View,
        /// How often this world was put back since the start of the PC. The
        /// real history takes the number of a record (9.4).
        epoch: u64,
        /// The newest moment that was made. Numbers are never used twice.
        newest: u32,
        kept: Option<Moment>,
        renewed: u32,
    }

    /// A call of history for the world: gives rax.
    fn call(number: u64, b: u64, c: u64) -> i64 {
        // SAFETY: the pointers in `b` and `c` are those of the caller below.
        unsafe { rt::call(number, WORLD as u64, b, c).0 as i64 }
    }

    /// The fields that end SAVED and BACKED: code_no, code and full. All 0: there is no record.
    // CONTRACT? Section 11 has no value for "there is none". 0 is no number of
    // a record (9.1 counts from 1), so the real door could not take it for one.
    fn no_code(m: Put) -> Vec<u8> {
        m.u64(0).raw(&[0; 8]).raw(&[0; 2]).done()
    }

    pub fn main() -> ! {
        rt::say("STAND-IN, not the real history: it has no disk and no record.");
        rt::say("It keeps one moment, in RAM only. All of it is lost when this PC stops.");
        let info = rt::info();
        let (base, pages) = (info.world_base[0], info.world_pages[0] as usize);
        if FIRST.len() <= PAGE || base == 0 {
            rt::say("No first moment is in this build, so world 0 stays Empty.");
            loop {
                rt::wait(0, NO_LIMIT);
            }
        }
        let mut keeper = Keeper {
            view: View {
                base: base as *mut u8,
                pages,
            },
            epoch: 0,
            newest: 0,
            kept: None,
            renewed: 0,
        };
        // The first moment into world memory, which is all zero before (section 4, kernel step 6).
        let in_use = FIRST.len() / PAGE - 1;
        for page in 0..in_use {
            keeper.view.write(page, first(page));
        }
        // SAFETY: the file starts with these registers (tools/firstmoment), and any bytes are valid in them.
        let regs = unsafe { FIRST.as_ptr().cast::<WorldRegs>().read_unaligned() };
        keeper.start(&regs, 0);
        rt::say(&format!(
            "world 0: put in its first moment, {in_use} of {pages} pages. It runs when the gate opens."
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
        /// The world gets its lease and runs.
        fn run(&self) {
            let done = call(RUN, rt::now().0 + LEASE_HERE, 0);
            assert!(done == 0, "RUN: error {done}");
        }

        /// The last steps of a put-back (9.4): a new epoch and the number of
        /// the moment into WorldInfo, PUT, RUN. The start is one too (section 4).
        fn start(&mut self, regs: &WorldRegs, moment: u32) {
            self.epoch += 1;
            self.view
                .write_at(offset_of!(WorldInfo, epoch), &self.epoch.to_le_bytes());
            self.view
                .write_at(offset_of!(WorldInfo, moment), &moment.to_le_bytes());
            let done = call(PUT, &raw const *regs as u64, 0);
            assert!(done == 0, "PUT: error {done}");
            self.run();
        }

        /// PAUSE and TAKE: the registers, and the pages that were written since the last time.
        fn take(&self) -> (Box<WorldRegs>, Vec<usize>) {
            // SAFETY: plain numbers; all zero is valid.
            let mut regs: Box<WorldRegs> = Box::new(unsafe { core::mem::zeroed() });
            let mut marks = vec![0u64; self.view.pages.div_ceil(64)];
            let ran = call(PAUSE, 0, 0);
            assert!(ran >= 0, "PAUSE: error {ran}");
            let count = call(TAKE, &raw mut *regs as u64, marks.as_mut_ptr() as u64);
            let written: Vec<usize> = (0..self.view.pages)
                .filter(|page| marks[page / 64] >> (page % 64) & 1 != 0)
                .collect();
            assert!(
                count == written.len() as i64,
                "TAKE: {count} for {} pages",
                written.len()
            );
            (regs, written)
        }

        /// One message of the door. Gives the answer, if there is one.
        fn message(&mut self, m: &[u8]) -> Option<Vec<u8>> {
            let (what, id, mut get) = Get::open(m)?;
            match what {
                kind::SAVE => {
                    let (world, _why, _step) = (get.u8()?, get.u8()?, get.u32()?);
                    let (_note, records) = (get.str(abi::MSG_MAX)?, get.u16()?);
                    if records != 0 || world != WORLD {
                        let why = "this stand-in keeps world 0 only, and no record";
                        return Some(failed(id, 1, &[], why));
                    }
                    get.end()?;
                    Some(self.save(id))
                }
                kind::BACK => {
                    let (world, to, _by) = (get.u8()?, get.u32()?, get.u8()?);
                    get.str(abi::MSG_MAX)?;
                    get.end()?;
                    let there = self.kept.as_ref().map(|kept| kept.number);
                    if world != WORLD || there != Some(to) {
                        let near: Vec<u32> = there.into_iter().collect();
                        let why = "this stand-in keeps only the newest moment of world 0";
                        return Some(failed(id, 4, &near, why));
                    }
                    Some(self.back(id))
                }
                kind::LOG | kind::LIST | kind::REPLAY | kind::HOLD => Some(failed(
                    id,
                    1,
                    &[],
                    "this is a stand-in: no disk and no record",
                )),
                _ => None,
            }
        }

        /// Keeps the world as it is now. Only pages that were written since
        /// the moment before are copied; the others are the same.
        fn save(&mut self, id: u32) -> Vec<u8> {
            let (regs, written) = self.take();
            let mut pages = match self.kept.take() {
                Some(older) => older.pages,
                None => vec![Vec::new(); self.view.pages],
            };
            for page in &written {
                let copy = &mut pages[*page];
                if copy.is_empty() {
                    if copy.try_reserve_exact(PAGE).is_err() {
                        // The older moment is gone too: some of its pages were written over.
                        self.run();
                        return failed(id, 2, &[], "no room in RAM for this moment");
                    }
                    copy.resize(PAGE, 0);
                }
                self.view.read(*page, copy);
            }
            self.newest += 1;
            self.kept = Some(Moment {
                number: self.newest,
                regs,
                pages,
            });
            self.run();
            rt::say(&format!(
                "moment {} of world 0 is kept in RAM: {} pages were written since the last one",
                self.newest,
                written.len()
            ));
            no_code(
                Put::new(kind::SAVED, id)
                    .u8(WORLD)
                    .u32(self.newest)
                    .u64(0) // no: the number of the record
                    .u32(written.len() as u32),
            )
        }

        /// Puts the kept moment back: every page that was written since then
        /// gets its old bytes, from the moment or from the first one.
        fn back(&mut self, id: u32) -> Vec<u8> {
            let (_, written) = self.take();
            let kept = self.kept.take().expect("the caller has looked");
            for page in &written {
                match &kept.pages[*page] {
                    same if same.is_empty() => self.view.write(*page, first(*page)),
                    bytes => self.view.write(*page, bytes),
                }
            }
            self.start(&kept.regs, kept.number);
            let number = kept.number;
            self.kept = Some(kept);
            rt::say(&format!(
                "world 0 is back at moment {number}: {} pages got their old bytes",
                written.len()
            ));
            no_code(
                Put::new(kind::BACKED, id)
                    .u8(WORLD)
                    .u32(number)
                    .u32(u32::MAX) // kept_as: nothing was kept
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
