//! The disk of Pilot OS (contract, section 9): the superblock, the record,
//! the moments of the worlds, and the rules that keep them whole when the
//! power fails at any instruction.
//!
//! This library makes no kernel call. history uses it with a disk driver,
//! the image tool with a file, and floorsim with a disk that loses writes.
//!
//! | File       | What it holds |
//! |------------|---------------|
//! | `lib.rs`   | the interface of section 14.2 and the order of the steps |
//! | `chain.rs` | the superblock and the record: a chain of groups, and what they say |
//! | `pages.rs` | the page area: trees, free blocks, shares; memory to disk and back |
//! | `keep.rs`  | which moments stay |
//! | `body.rs`  | the fields of a record body |
//!
//! Rules that everything here follows:
//!
//! - **Nothing that a kept moment uses is overwritten.** Every write goes
//!   through `put`, which asks `checks::may_write`. A save writes only into
//!   free blocks. A dropped moment frees blocks only when THIN is on disk.
//! - **What was said is safe.** `log`, `save`, `back`, `load` and `thin` flush
//!   before they return, and a save flushes its pages before its record.
//! - **After one failed write or flush nothing more is written.** Then what is
//!   on the disk and what this library believes may differ. Every call that
//!   would write answers `Io` until the next start: no record, no run (9.3).
//! - **Bytes from the disk are never trusted.** Every block that is read has a
//!   sum, and a record with a right sum can still be nonsense.
//!
//! Memory: 32 bytes for each page of a world, 2 bytes per world for each
//! block of the page area, about 100 bytes for each kept moment.
#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

mod body;
mod chain;
mod keep;
mod pages;

pub use body::{Get, Put};
pub use keep::keep;
pub use pages::room_needed;

use abi::{BLOCK, CODE_LEN, Ref, SuperBlock, WHO_FLOOR, WorldInfo, rec};
use alloc::boxed::Box;
use alloc::vec::Vec;
use chain::{is_known, record, superblock};
use core::mem::offset_of;
use pages::{Kept, ROOT, World, thin_size};
use sha2::{Digest, Sha256};

type Block = [u8; BLOCK];
const ZERO: Block = [0; BLOCK];
const WORLDS: usize = abi::WORLDS as usize;
/// Bytes of a record before its body.
const HEAD: usize = size_of::<abi::RecHead>();
/// history thins a world when at least this many moments would go (9.6).
const THIN_AT: usize = 100;

fn sum(bytes: &[u8]) -> [u8; 32] {
    Sha256::digest(bytes).into()
}

/// The part of a sum that a `Ref` holds.
fn short(sum: &[u8; 32]) -> [u8; 24] {
    let mut start = [0; 24];
    start.copy_from_slice(&sum[..24]);
    start
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Fail {
    /// The disk failed. From now on nothing is written; do not run a world again.
    Io,
    /// No room: this world's share of the record is used up.
    Full,
    /// `open` and `replay`: the number `n` of the record block. Every other
    /// call: the number of the block in the partition.
    Damaged(u64),
    NoSuchMoment,
    /// These are not the bytes of section 9, or the call does not fit the disk.
    BadFormat,
    /// THIS DISK WAS WRITTEN BY A NEWER PILOT OS (9.5, point 7).
    Newer,
}

pub trait Disk {
    fn blocks(&self) -> u64;
    fn read(&mut self, block: u64, to: &mut [u8; 4096]) -> Result<(), Fail>;
    fn write(&mut self, block: u64, from: &[u8; 4096]) -> Result<(), Fail>; // may still be lost
    fn flush(&mut self) -> Result<(), Fail>; // all earlier writes are safe now
}

/// The memory of one world, while the world does not run.
pub trait Pages {
    fn count(&self) -> u32;
    fn read(&self, page: u32, to: &mut [u8; 4096]);
    fn write(&mut self, page: u32, from: &[u8; 4096]);
}

pub type Body = (u16, Vec<u8>); // record kind and body

pub struct Rec {
    pub no: u64,
    pub time: u64,
    pub kind: u16,
    pub body: Vec<u8>,
}

/// The record code of the strip (9.1): the number of the last record, and the
/// first 8 bytes of the sum of the last record block.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Code {
    pub no: u64,
    pub start: [u8; 8],
}

impl Code {
    fn new(no: u64, sum: &[u8; 32]) -> Code {
        let mut start = [0; CODE_LEN];
        start.copy_from_slice(&sum[..CODE_LEN]);
        Code { no, start }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Moment {
    pub moment: u32,
    pub no: u64,
    pub time: u64,
    pub why: u8,
    pub step: u32,
}

pub struct Opened {
    pub last_starts: Option<u64>, // None = no BOOT record yet
}

impl Opened {
    /// Point 6 of 9.5: `BOOT.older` for a PC whose counter says `starts`.
    pub fn older(&self, starts: u64) -> u8 {
        match self.last_starts.map(|last| last.saturating_add(1)) {
            _ if cfg!(feature = "bad_starts") => rec::OLDER_NO,
            Some(expected) if starts > expected => rec::OLDER_DISK,
            Some(expected) if starts < expected => rec::OLDER_OTHER_PC,
            _ => rec::OLDER_NO,
        }
    }
}

pub struct Loaded {
    pub moment: u32,
    pub skipped: Vec<u32>, // damaged moments
    pub regs: Vec<u8>,
}

pub struct Saved {
    pub moment: u32,
    pub code: Code,
    pub pages: u32,
}

pub struct History<D: Disk> {
    disk: D,
    sb: Box<SuperBlock>,
    /// A write or a flush failed, or one is on its way.
    failed: bool,
    /// The number of the next record block (`e` in 9.5) and of the next record.
    next: u64,
    next_no: u64,
    /// The sum of the last record block.
    last_sum: [u8; 32],
    shown: Code,
    /// Record blocks that each world has used.
    spent: [u64; WORLDS],
    /// Some places in the record: a record number, and the block where its group begins.
    index: Vec<(u64, u64)>,
    /// `starts` of the last BOOT.
    starts: Option<u64>,
    worlds: Vec<World>,
    /// Where the search for a free block goes on, counted from the start of
    /// the page area, and how many blocks this save has not looked at yet.
    cursor: u64,
    unseen: u64,
}

impl<D: Disk> History<D> {
    fn new(disk: D, sb: SuperBlock) -> Self {
        History {
            disk,
            failed: false,
            next: 0,
            next_no: 1,
            last_sum: sb.sum,
            shown: Code::new(0, &sb.sum),
            spent: [0; WORLDS],
            index: Vec::new(),
            starts: None,
            worlds: Vec::new(),
            cursor: 0,
            unseen: 0,
            sb: Box::new(sb),
        }
    }

    /// Makes a new disk: block 0, then the record, then the pages. The record
    /// area must be all zero. The caller logs FORMAT and one WORLD for each
    /// world, in the order of their numbers, and then saves their first moments.
    pub fn format(
        disk: D,
        machine: [u8; 16],
        salt: [u8; 32],
        rec_blocks: u64,
    ) -> Result<Self, Fail> {
        let mut disk = disk;
        let blocks = disk.blocks();
        let page_start = rec_blocks.saturating_add(1);
        let head = Put::new()
            .raw(&abi::DISK_MAGIC)
            .u32(abi::DISK_VERSION)
            .u32(BLOCK as u32)
            .u64(blocks)
            .u64(1)
            .u64(rec_blocks)
            .u64(page_start)
            .u64(blocks.saturating_sub(page_start))
            .raw(&machine)
            .raw(&salt)
            .done();
        let mut block = ZERO;
        block[..head.len()].copy_from_slice(&head);
        let seal = sum(&block[..abi::SUMMED]);
        block[abi::SUMMED..].copy_from_slice(&seal);
        let sb = superblock(&block, blocks)?;
        disk.write(0, &block)?; // the only time that block 0 is written
        disk.flush()?;
        Ok(Self::new(disk, sb))
    }

    /// Opens a disk (9.5, points 1 to 4 and 7) and writes nothing. Then the
    /// caller logs BOOT (point 6) and loads the worlds (point 5), in this order:
    /// `load` writes a BACK, and in the record BOOT comes first (section 4).
    ///
    /// - `BadFormat`: point 1, or records that make no sense.
    /// - `Damaged(n)`: point 2, THE RECORD IS DAMAGED AT BLOCK n.
    /// - `Newer`: point 7, THIS DISK WAS WRITTEN BY A NEWER PILOT OS.
    pub fn open(disk: D) -> Result<(Self, Opened), Fail> {
        let mut disk = disk;
        // 9.5: when the PC started again without losing power, the disk can
        // show writes that were never flushed. They must be safe before
        // anything is built on them. No byte changes.
        disk.flush()?;
        let mut block = ZERO;
        disk.read(0, &mut block)?;
        let sb = superblock(&block, disk.blocks())?;
        let mut all = Self::new(disk, sb);
        let mut data = Vec::new();
        let stop = loop {
            let group = match all.group(all.next, Some(all.last_sum), &mut data) {
                Ok(group) => group,
                Err(Fail::Damaged(stop)) => break stop,
                Err(fail) => return Err(fail),
            };
            all.note_place();
            let mut get = Get(&data);
            while !get.0.is_empty() {
                let record = record(&mut get).ok_or(Fail::BadFormat)?;
                if !is_known(record.kind) && !cfg!(feature = "bad_newer") {
                    return Err(Fail::Newer);
                }
                if record.no != all.next_no {
                    return Err(Fail::BadFormat);
                }
                all.learn(&record)?;
                all.next_no += 1;
            }
            all.grown(&group);
        };
        all.look_ahead(stop)?;
        all.count_all();
        let last_starts = all.starts;
        Ok((all, Opened { last_starts }))
    }

    /// Writes records of the door, or BOOT, as one group. Safe on disk when it returns.
    pub fn log(&mut self, now: u64, who: u8, recs: &[Body]) -> Result<Code, Fail> {
        if recs.is_empty() {
            return Ok(self.shown);
        }
        self.append(now, who, &from_outside(recs)?)
    }

    /// Saves a world that does not run (9.3, steps 2 to 6).
    ///
    /// `dirty` are the pages that were written since the last call. `with` are
    /// the records that belong to the moment (STEP). `Full` changes nothing,
    /// and the library remembers `dirty` for the next save or `back`: TAKE has
    /// already forgotten it.
    ///
    /// With why 3, `step` is the moment that the world is going back to: making
    /// room never drops it (9.6). The record holds 0 there, as 9.2 says.
    #[allow(clippy::too_many_arguments)] // the interface of 14.2
    #[rustfmt::skip]
    pub fn save(&mut self, now: u64, world: u8, why: u8, step: u32, regs: &[u8], dirty: &[u64],
                pages: &dyn Pages, with: &[Body], note: &[u8]) -> Result<Saved, Fail> {
        let w = self.at_home(world, pages.count())?;
        self.worlds[w].mark(dirty);
        let (moment, parent) = (self.worlds[w].next_moment, self.worlds[w].present);
        let of_step = if why == rec::WHY_STEP { step } else { 0 };
        let spared = if why == rec::WHY_BACK { step } else { parent };
        let body = |root: &Ref, written: u32| {
            Put::new().u8(world).u32(moment).u32(parent).u8(why).u32(of_step)
                .reference(root).u32(written).str(regs).str(note).done()
        };
        let with = from_outside(with)?;
        let size = with.iter().map(|(_, body)| HEAD + body.len()).sum::<usize>()
            + HEAD + body(&pages::NOTHING, 0).len();

        self.fits(world, &[size])?;
        let gone = self.make_room(w, spared, size)?;
        if !cfg!(feature = "bad_early_free") {
            self.log_thin(now, w, &gone)?; // only now their blocks are free
        }
        if !self.has_room(w) {
            return Err(Fail::Full); // the share holds damaged nodes that nobody can free
        }

        self.failed = true; // until the pages are safe
        let written = self.write_tree(w, pages)?;
        if !cfg!(feature = "bad_flush1") {
            self.disk.flush()?;
        }
        self.failed = false;
        if cfg!(feature = "bad_early_free") {
            self.log_thin(now, w, &gone)?;
        }

        let body = body(&self.worlds[w].tree[ROOT][0], written);
        let mut recs = Vec::from([(rec::MOMENT, body.as_slice())]);
        recs.extend(with);
        let code = self.append(now, world, &recs)?;
        self.worlds[w].written.fill(0);
        Ok(Saved { moment, code, pages: written })
    }

    /// Goes back (9.4, steps 2 to 4) and gives the registers for PUT. The
    /// caller has paused the world and, if anything changed, saved it: `kept_as`
    /// is that moment, or all ones.
    ///
    /// - `NoSuchMoment`, `Full`: nothing has changed.
    /// - `Damaged`: memory is again as in step 1, and the world can go on. Only
    ///   if step 1 could not save (`Full`), what was not saved is lost; then
    ///   put the world back to another moment before it runs again.
    /// - `Io`: the memory is no moment at all. Do not run the world.
    #[allow(clippy::too_many_arguments)] // the interface of 14.2
    #[rustfmt::skip]
    pub fn back(&mut self, now: u64, world: u8, to: u32, kept_as: u32, by: u8, note: &[u8],
                pages: &mut dyn Pages) -> Result<Vec<u8>, Fail> {
        let w = self.at_home(world, pages.count())?;
        let kept = *self.worlds[w].moments.get(&to).ok_or(Fail::NoSuchMoment)?;
        // 9.6: BACK by the owner or at a start uses the floor's part of the record.
        let who = if matches!(by, rec::BY_OWNER | rec::BY_START) { WHO_FLOOR } else { world };
        let body = Put::new().u8(world).u32(to).u32(kept_as).u8(by).str(note).done();
        self.fits(who, &[HEAD + body.len()])?;
        let regs = self.regs(&kept)?;
        let old = self.worlds[w].moments.get(&self.worlds[w].present).map(|kept| kept.root);
        match self.bring_all(w, &kept.root, pages) {
            Ok(page) => self.put_back(now, w, to, page, who, &body, pages)?,
            Err(fail) => {
                self.worlds[w].here = false;
                self.bring(w, ROOT, 0, &old.ok_or(Fail::Io)?, pages).map_err(|_| Fail::Io)?;
                self.worlds[w].here = true;
                return Err(fail);
            }
        }
        Ok(regs)
    }

    /// Puts the present moment of a world into its zeroed memory, once after
    /// `open` (9.5, point 5), and logs BACK by 4. If something in that moment is
    /// damaged, the newest whole one takes its place, and `skipped` has the
    /// damaged ones. `Damaged`: there is no whole moment. The world stays stopped.
    #[rustfmt::skip]
    pub fn load(&mut self, now: u64, world: u8, pages: &mut dyn Pages) -> Result<Loaded, Fail> {
        let w = world as usize;
        let known = self.worlds.get(w).ok_or(Fail::NoSuchMoment)?;
        if known.here || known.pages != pages.count() {
            return Err(Fail::BadFormat);
        }
        let mut order: Vec<Kept> = known.moments.get(&known.present).copied().into_iter().collect();
        order.extend(known.moments.values().rev().filter(|kept| kept.about.moment != known.present));
        let body = |to: u32| {
            Put::new().u8(world).u32(to).u32(rec::KEPT_NOTHING).u8(rec::BY_START).str(b"").done()
        };
        self.fits(WHO_FLOOR, &[HEAD + body(0).len()])?;
        let (mut skipped, mut why) = (Vec::new(), Fail::NoSuchMoment);
        for kept in order {
            let to = kept.about.moment;
            let regs = self.regs(&kept);
            match regs.and_then(|regs| Ok((regs, self.bring_all(w, &kept.root, pages)?))) {
                Ok((regs, page)) => {
                    self.put_back(now, w, to, page, WHO_FLOOR, &body(to), pages)?;
                    self.worlds[w].here = true;
                    return Ok(Loaded { moment: to, skipped, regs });
                }
                Err(Fail::Damaged(block)) if skipped.is_empty() => why = Fail::Damaged(block),
                Err(Fail::Damaged(_)) => {}
                Err(fail) => return Err(fail),
            }
            skipped.push(to);
        }
        Err(why)
    }

    /// Thins a world: if `keep` would drop at least 100 moments, they go. Gives
    /// how many went. To be called now and then, for example after each save.
    pub fn thin(&mut self, now: u64, world: u8) -> Result<u32, Fail> {
        let w = world as usize;
        let known = self.worlds.get(w).ok_or(Fail::NoSuchMoment)?;
        if known.moments.len() <= THIN_AT {
            return Ok(0);
        }
        let all = self.moments(world);
        let stays = keep(&all, known.present, now);
        let goes = all.iter().zip(stays).filter(|(_, stays)| !stays);
        let goes: Vec<u32> = goes.map(|(m, _)| m.moment).collect();
        if goes.len() < THIN_AT {
            return Ok(0);
        }
        self.fits(world, &[thin_size(goes.len())])?;
        let gone = self.count_out(w, &goes, u64::MAX);
        self.log_thin(now, w, &gone)?;
        Ok(gone.len() as u32)
    }

    /// The kept moments of a world, the oldest first.
    pub fn moments(&self, world: u8) -> Vec<Moment> {
        let known = self.worlds.get(world as usize);
        known.map_or(Vec::new(), |known| {
            known.moments.values().map(|kept| kept.about).collect()
        })
    }

    /// Reads the record from number `from` on, until `each` says false. Every
    /// sum is checked once more. `Damaged(n)`: record block `n`.
    pub fn replay(&mut self, from: u64, each: &mut dyn FnMut(&Rec) -> bool) -> Result<(), Fail> {
        let (mut n, mut prev, mut data) = (self.find(from), None, Vec::new());
        while n < self.next {
            let group = self.group(n, prev, &mut data)?;
            let mut get = Get(&data);
            while let Some(record) = record(&mut get) {
                let (no, time, kind) = (record.no, record.time, record.kind);
                if no < from {
                    continue;
                }
                let body = record.body.to_vec();
                if !each(&Rec {
                    no,
                    time,
                    kind,
                    body,
                }) {
                    return Ok(());
                }
            }
            n += group.blocks;
            prev = Some(group.sum);
        }
        Ok(())
    }

    pub fn code(&self) -> Code {
        self.shown
    }

    /// How full the record is, in percent: the share of world 0, of world 1,
    /// and the floor's part. The floor also uses what the worlds leave free, so
    /// its number begins to grow when no more than its own part is left (9.6).
    pub fn full(&self) -> [u8; 3] {
        let share = self.record_share();
        let percent = |used: u64, of: u64| (used * 100 / of.max(1)).min(100) as u8;
        let [zero, one] = self.spent.map(|spent| percent(spent, share));
        let (own, left) = (
            self.sb.rec_blocks - 2 * share,
            self.sb.rec_blocks - self.next,
        );
        [zero, one, percent(own.saturating_sub(left), own)]
    }

    /// The world with this number, if `tree` and `written` tell what its memory holds.
    fn at_home(&self, world: u8, count: u32) -> Result<usize, Fail> {
        let known = self.worlds.get(world as usize).ok_or(Fail::NoSuchMoment)?;
        let good = known.here && known.pages == count;
        good.then_some(world as usize).ok_or(Fail::BadFormat)
    }

    /// Steps 3 and 4 of 9.4: page 0 with a new epoch, and the record.
    #[allow(clippy::too_many_arguments)] // both callers have all of it at hand
    #[rustfmt::skip]
    fn put_back(&mut self, now: u64, w: usize, to: u32, mut page: Block, who: u8, body: &[u8],
                pages: &mut dyn Pages) -> Result<(), Fail> {
        let (epoch, moment) = (offset_of!(WorldInfo, epoch), offset_of!(WorldInfo, moment));
        page[epoch..epoch + 8].copy_from_slice(&self.next_no.to_le_bytes());
        page[moment..moment + 4].copy_from_slice(&to.to_le_bytes());
        pages.write(0, &page);
        self.worlds[w].mark(&[1]);
        self.append(now, who, &[(rec::BACK, body)])?;
        Ok(())
    }

    /// Writes down that these moments are gone, in the share of their world.
    fn log_thin(&mut self, now: u64, w: usize, gone: &[u32]) -> Result<(), Fail> {
        if gone.is_empty() {
            return Ok(());
        }
        let head = Put::new().u8(w as u8).u16(gone.len() as u16);
        let body = gone
            .iter()
            .fold(head, |body, moment| body.u32(*moment))
            .done();
        self.append(now, w as u8, &[(rec::THIN, &body)])?;
        Ok(())
    }
}

/// Records from a caller. MOMENT, THIN and BACK say which blocks are free, so
/// only this library writes them. A kind that it does not know would make the
/// disk unreadable (9.5, point 7).
fn from_outside(recs: &[Body]) -> Result<Vec<(u16, &[u8])>, Fail> {
    let ours = [rec::MOMENT, rec::THIN, rec::BACK];
    let good = |kind: u16| is_known(kind) && !ours.contains(&kind);
    let checked = recs
        .iter()
        .map(|(kind, body)| good(*kind).then_some((*kind, body.as_slice())));
    checked.collect::<Option<_>>().ok_or(Fail::BadFormat)
}
