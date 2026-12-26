//! What history decides (contract, sections 4, 9.3 to 9.6 and 11): when a
//! world is saved, when it may run, and what the door gets as an answer.
//!
//! The rule behind everything here is "no record, no run" (9.3). A world runs
//! only under a lease of 30 s, and it gets a new one only when its last
//! moment is on disk, or when it has not run since.
//!
//! Nothing here makes a kernel call. The program gives a `Kernel` that does,
//! and the tests give one that plays the worlds (tests/keeper.rs).

use abi::kinds::history as kind;
use abi::rec::{self, KEPT_NOTHING, WHY_BACK, WHY_TIMER};
use abi::{LEASE, MSG_MAX, NO_LIMIT, WHO_FLOOR};
use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use histfmt::{Body, Disk, Fail, History, Pages, Rec, Saved};
use rt::{Get, Put};

/// A world that ran is saved so long after its last save (9.3).
const SAVE_EVERY: u64 = 10_000_000_000;
/// What a message with records has room for: head, `last`, count and the end (`end`) are not in it.
const RECORDS_MOST: usize = MSG_MAX - 8 - 1 - 2 - (8 + 8 + 3);

/// What only history may ask the kernel for (section 7), and the memory of the worlds.
pub trait Kernel {
    /// Since the start, and since 1970.
    fn now(&self) -> (u64, u64);
    /// One line on COM1.
    fn say(&mut self, text: &str);
    /// PAUSE. True if the world ran since the last TAKE.
    fn pause(&mut self, world: u8) -> bool;
    /// TAKE: the registers, and one bit for each page that was written.
    /// `None`: there is no moment in this world.
    fn take(&mut self, world: u8, written: &mut [u64]) -> Option<Vec<u8>>;
    /// PUT. False if these are not the registers of a world.
    fn put(&mut self, world: u8, regs: &[u8]) -> bool;
    /// RUN, up to this time. False if the world is Broken.
    fn run(&mut self, world: u8, lease: u64) -> bool;
    fn memory(&mut self, world: u8) -> &mut dyn Pages;
}

struct World {
    pages: u32,
    /// Its memory is a moment of the disk, or comes from one, and the last
    /// save worked. Only then it may run.
    good: bool,
    /// The door keeps it stopped.
    held: bool,
    /// Something that TAKE has given is in no moment: the save found no room.
    unsaved: bool,
    /// When it has to be saved if it ran. `NO_LIMIT`: it has no lease now, and
    /// the kernel says `want` as soon as it wants to run.
    save_at: u64,
}

/// A REPLAY that is not finished.
struct Replay {
    id: u32,
    next: u64,
    /// The number after the last wanted record.
    end: u64,
}

pub struct Keeper<D: Disk, K: Kernel> {
    kernel: K,
    /// Without a disk nothing runs, and every question of the door gets this answer.
    disk: Result<History<D>, Fail>,
    worlds: Vec<World>,
    replay: Option<Replay>,
    /// The disk failed just now, and the door does not know it yet.
    alarm: bool,
    /// Messages of the door that were not good ones.
    pub dropped: u32,
}

/// The sentence for the strip when nothing runs any more (9.3, 9.5, 9.6).
fn sentence(fail: Fail) -> String {
    String::from(match fail {
        Fail::Io => "THE DISK FAILED",
        Fail::Full => "THE RECORD IS FULL",
        Fail::Damaged(n) => return format!("THE RECORD IS DAMAGED AT BLOCK {n}"),
        Fail::Newer => "THIS DISK WAS WRITTEN BY A NEWER PILOT OS",
        Fail::BadFormat | Fail::NoSuchMoment => "THIS IS NOT A DISK OF PILOT OS",
    })
}

/// FAILED (section 11).
fn failed(id: u32, fail: Fail, near: &[u32], text: &str) -> Vec<u8> {
    let why = match fail {
        Fail::Io => 1,
        Fail::Full => 2,
        Fail::Damaged(_) | Fail::Newer | Fail::BadFormat => 3,
        Fail::NoSuchMoment => 4,
    };
    let m = Put::new(kind::FAILED, id).u8(why).u16(near.len() as u16);
    let m = near.iter().fold(m, |m, moment| m.u32(*moment));
    m.str(text.as_bytes()).done()
}

/// A list of records in a message of the door.
fn records(get: &mut Get) -> Option<Vec<Body>> {
    let count = get.u16()?;
    let one = |_| Some((get.u16()?, get.str(MSG_MAX)?.to_vec()));
    (0..count).map(one).collect()
}

impl<D: Disk, K: Kernel> Keeper<D, K> {
    /// The start (section 4): opens the disk, writes BOOT, and puts every
    /// world into its present moment. `pages` are the sizes of the worlds in
    /// this image, 0 = it is not in it.
    pub fn start(
        kernel: K,
        disk: Result<D, Fail>,
        starts: u64,
        floor_sum: &[u8; 32],
        pages: &[u32],
    ) -> Self {
        let world = |pages: &u32| World {
            pages: *pages,
            good: false,
            held: false,
            unsaved: false,
            save_at: NO_LIMIT,
        };
        let mut all = Keeper {
            kernel,
            disk: Err(Fail::Io),
            worlds: pages.iter().map(world).collect(),
            replay: None,
            alarm: false,
            dropped: 0,
        };
        all.disk = disk.and_then(|disk| all.open(disk, starts, floor_sum));
        match &all.disk {
            Err(fail) => {
                let text = sentence(*fail);
                all.kernel.say(&format!("{text}. Nothing runs."));
            }
            Ok(_) => (0..all.worlds.len()).for_each(|w| all.run(w)),
        }
        all
    }

    fn open(&mut self, disk: D, starts: u64, floor_sum: &[u8; 32]) -> Result<History<D>, Fail> {
        let (mut disk, opened) = History::open(disk)?;
        let now = self.kernel.now().1;
        let boot = histfmt::Put::new().u64(starts).raw(floor_sum);
        let boot = boot.u8(opened.older(starts)).done();
        disk.log(now, WHO_FLOOR, &[(rec::BOOT, boot)])?;
        for (w, world) in (0u8..).zip(&mut self.worlds) {
            if world.pages == 0 {
                continue;
            }
            let text = match disk.load(now, w, self.kernel.memory(w)) {
                Ok(loaded) => {
                    world.good = self.kernel.put(w, &loaded.regs);
                    match (world.good, loaded.skipped.as_slice()) {
                        (false, _) => format!("moment {} has no good registers", loaded.moment),
                        (_, []) => format!("it is at moment {}", loaded.moment),
                        (_, bad) => {
                            format!("it is at moment {}. Damaged: {bad:?}", loaded.moment)
                        }
                    }
                }
                Err(Fail::Damaged(_)) => String::from("IT IS DAMAGED. It stays stopped"),
                Err(fail) => return Err(fail),
            };
            self.kernel.say(&format!("world {w}: {text}"));
        }
        Ok(disk)
    }

    /// The next time at which `time` has something to do.
    pub fn wake_at(&self) -> u64 {
        let all = self.worlds.iter().map(|world| world.save_at);
        all.min().unwrap_or(NO_LIMIT)
    }

    /// Gives a world its lease, if it may run, and sets the time of its next save.
    fn run(&mut self, w: usize) {
        let now = self.kernel.now().0;
        let world = &mut self.worlds[w];
        let runs = world.good && !world.held && self.kernel.run(w as u8, now + LEASE);
        world.save_at = if runs { now + SAVE_EVERY } else { NO_LIMIT };
    }

    /// `want` (7.2): the world could run, but its lease is over.
    pub fn wants(&mut self, w: usize) {
        self.kernel.pause(w as u8);
        self.run(w);
    }

    /// Saves by itself what has run for 10 s since its last save (9.3).
    pub fn time(&mut self, out: &mut Vec<Vec<u8>>) {
        for w in 0..self.worlds.len() {
            if self.kernel.now().0 < self.worlds[w].save_at {
                continue;
            }
            self.worlds[w].save_at = NO_LIMIT;
            // If it has not run there is nothing to save. A lease that is
            // over already is enough until it wants to run. And if RUN says
            // that it is Broken, the door puts it back: a moment of a broken
            // world would only be in the way at the next start.
            let ran = self.kernel.pause(w as u8);
            let lease = if ran { self.kernel.now().0 + LEASE } else { 0 };
            if !self.kernel.run(w as u8, lease) || !ran {
                continue;
            }
            match self.save(w, WHY_TIMER, 0, b"", &[]) {
                Ok(saved) => out.push(self.saved(0, w, &saved, 0)),
                // Its part of the record is used up. It stays stopped (9.6).
                Err(_) => out.push(Put::new(kind::HELD, 0).u8(w as u8).done()),
            }
        }
        self.alarm(out);
    }

    /// Tells the door once that the disk failed: FAILED with id 0.
    fn alarm(&mut self, out: &mut Vec<Vec<u8>>) {
        if core::mem::take(&mut self.alarm) {
            out.push(failed(0, Fail::Io, &[], &sentence(Fail::Io)));
        }
    }

    /// Saves a world (9.3). It runs again only if that worked.
    fn save(
        &mut self,
        w: usize,
        why: u8,
        step: u32,
        note: &[u8],
        with: &[Body],
    ) -> Result<Saved, Fail> {
        let disk = self.disk.as_mut().map_err(|fail| *fail)?;
        let (number, world) = (w as u8, &mut self.worlds[w]);
        self.kernel.pause(number);
        let mut written = vec![0; world.pages.div_ceil(64) as usize];
        let regs = self.kernel.take(number, &mut written);
        let regs = regs.ok_or(Fail::BadFormat)?;
        let now = self.kernel.now().1;
        let memory = self.kernel.memory(number);
        let saved = disk.save(now, number, why, step, &regs, &written, memory, with, note);
        // Now and then a world has more old moments than it needs. If THIN
        // finds no room in the record, they simply stay. Before a put-back it
        // is not the time for it: MOMENT and BACK follow each other (section 11).
        let thinned = (saved.is_ok() && why != WHY_BACK).then(|| disk.thin(now, number));
        world.unsaved = saved.is_err();
        world.good &= saved.is_ok();
        if saved.as_ref().err() == Some(&Fail::Io) || thinned == Some(Err(Fail::Io)) {
            self.lost();
        }
        if why != WHY_BACK {
            self.run(w);
        }
        saved
    }

    /// The disk failed: from now on nothing runs.
    fn lost(&mut self) {
        (self.disk, self.alarm) = (Err(Fail::Io), true);
        for w in 0..self.worlds.len() {
            self.worlds[w].good = false;
            self.worlds[w].save_at = NO_LIMIT;
            if self.worlds[w].pages > 0 {
                self.kernel.pause(w as u8);
            }
        }
        self.kernel.say("THE DISK FAILED. Nothing runs any more.");
    }

    /// Goes back (9.4). `Ok` is the moment that keeps the state before.
    fn back(&mut self, w: usize, to: u32, by: u8, note: &[u8]) -> Result<u32, Fail> {
        let number = w as u8;
        let there = |moment: &histfmt::Moment| moment.moment == to;
        if !self
            .disk
            .as_ref()
            .map_err(|fail| *fail)?
            .moments(number)
            .iter()
            .any(there)
        {
            return Err(Fail::NoSuchMoment);
        }
        let mut kept_as = KEPT_NOTHING;
        if self.kernel.pause(number) || self.worlds[w].unsaved {
            match self.save(w, WHY_BACK, to, b"", &[]) {
                Ok(saved) => kept_as = saved.moment,
                Err(Fail::Full) => {} // what is in no moment is lost (9.6)
                Err(fail) => return Err(fail),
            }
        }
        let disk = self.disk.as_mut().map_err(|fail| *fail)?;
        let now = self.kernel.now().1;
        let memory = self.kernel.memory(number);
        let done = disk.back(now, number, to, kept_as, by, note, memory);
        let good = match &done {
            Ok(regs) => self.kernel.put(number, regs),
            // The memory is as before. If all of it is in a moment, the world goes on.
            Err(Fail::Full | Fail::Damaged(_)) => self.worlds[w].good,
            Err(_) => false,
        };
        self.worlds[w].good = good;
        self.worlds[w].unsaved &= done.is_err();
        self.run(w);
        match done {
            Ok(_) if !good => Err(Fail::Damaged(0)),
            done => done.map(|_| kept_as),
        }
    }

    /// The end of LOGGED, SAVED, BACKED and RECORDS: the record code, and how full the record is.
    fn end(&self, m: Put) -> Vec<u8> {
        let (code, full) = match &self.disk {
            Ok(disk) => (disk.code(), disk.full()),
            Err(_) => return m.u64(0).raw(&[0; 8 + 3]).done(), // it failed just after this record
        };
        m.u64(code.no).raw(&code.start).raw(&full).done()
    }

    /// SAVED. MOMENT is the first record of its group, before the `with` others.
    fn saved(&self, id: u32, w: usize, saved: &Saved, with: usize) -> Vec<u8> {
        let m = Put::new(kind::SAVED, id).u8(w as u8).u32(saved.moment);
        self.end(m.u64(saved.code.no - with as u64).u32(saved.pages))
    }

    /// One message of the door (section 11). What it gets as an answer goes to `out`.
    pub fn message(&mut self, m: &[u8], out: &mut Vec<Vec<u8>>) {
        let answer = self.read(m);
        self.alarm(out); // first: then the door knows why it gets this answer
        match answer {
            Some(answer) => out.extend(answer),
            None => self.dropped = self.dropped.saturating_add(1),
        }
    }

    /// `None`: not a good message. `Some(None)`: the answer comes later, from `more`.
    fn read(&mut self, m: &[u8]) -> Option<Option<Vec<u8>>> {
        let (what, id, mut get) = Get::open(m)?;
        let answer = match what {
            kind::LOG => {
                let (who, recs) = (get.u8()?, records(&mut get)?);
                get.end()?;
                self.log(id, who, &recs)
            }
            kind::REPLAY => {
                let (from, count) = (get.u64()?, get.u32()?);
                get.end()?;
                let end = match count {
                    0 => u64::MAX,
                    count => from.saturating_add(count as u64),
                };
                let next = from.max(1);
                self.replay = Some(Replay { id, next, end });
                return Some(None);
            }
            _ => {
                let w = get.u8()?;
                self.of_world(what, id, w, get)?
            }
        };
        Some(Some(answer))
    }

    fn log(&mut self, id: u32, who: u8, recs: &[Body]) -> Vec<u8> {
        let now = self.kernel.now().1;
        let disk = self.disk.as_mut().map_err(|fail| *fail);
        match disk.and_then(|disk| disk.log(now, who, recs)) {
            Ok(code) => {
                let first = code.no + 1 - recs.len() as u64;
                self.end(Put::new(kind::LOGGED, id).u64(first))
            }
            Err(fail) => {
                if fail == Fail::Io && self.disk.is_ok() {
                    self.lost();
                }
                failed(id, fail, &[], &self.why(fail, who))
            }
        }
    }

    /// Why a question got no other answer, for people.
    fn why(&self, fail: Fail, who: u8) -> String {
        match (&self.disk, fail) {
            (Err(fail), _) => sentence(*fail),
            (_, Fail::Full) if who != WHO_FLOOR => {
                format!("the part of world {who} in the record is used up")
            }
            (_, Fail::BadFormat) => String::from("history does not take this"),
            _ => sentence(fail),
        }
    }

    /// The messages that speak about one world.
    fn of_world(&mut self, what: u16, id: u32, number: u8, get: Get) -> Option<Vec<u8>> {
        let (w, mut get) = (number as usize, get);
        let here = self.worlds.get(w).is_some_and(|world| world.pages > 0);
        let nobody = || {
            let text = format!("this PC has no world {number}");
            failed(id, Fail::NoSuchMoment, &[], &text)
        };
        Some(match what {
            kind::SAVE => {
                let (why, step) = (get.u8()?, get.u32()?);
                let (note, recs) = (get.str(MSG_MAX)?, records(&mut get)?);
                get.end()?;
                if !here {
                    return Some(nobody());
                }
                match self.save(w, why, step, note, &recs) {
                    Ok(saved) => self.saved(id, w, &saved, recs.len()),
                    Err(fail) => failed(id, fail, &[], &self.why(fail, number)),
                }
            }
            kind::BACK => {
                let (to, by, note) = (get.u32()?, get.u8()?, get.str(MSG_MAX)?);
                get.end()?;
                if !here {
                    return Some(nobody());
                }
                match self.back(w, to, by, note) {
                    Ok(kept_as) => {
                        let m = Put::new(kind::BACKED, id).u8(number).u32(to).u32(kept_as);
                        let no = self.disk.as_ref().map_or(0, |disk| disk.code().no);
                        self.end(m.u64(no))
                    }
                    Err(fail) => self.not_back(id, number, to, fail),
                }
            }
            kind::HOLD => {
                let on = get.u8()? != 0;
                get.end()?;
                if here {
                    self.worlds[w].held = on;
                    self.kernel.pause(number);
                    self.run(w);
                }
                Put::new(kind::HELD, id).u8(number).done()
            }
            _ => return None,
        })
    }

    /// FAILED for a BACK. It names the moments next to the one that was wanted.
    fn not_back(&self, id: u32, world: u8, to: u32, fail: Fail) -> Vec<u8> {
        let all = self
            .disk
            .as_ref()
            .map_or(Vec::new(), |disk| disk.moments(world));
        let at = all.partition_point(|about| about.moment < to);
        let near = &all[at.saturating_sub(2)..all.len().min(at + 2)];
        let near: Vec<u32> = near
            .iter()
            .map(|about| about.moment)
            .filter(|near| *near != to)
            .collect();
        let newest = all.last().map_or(0, |about| about.moment);
        let text = match fail {
            Fail::NoSuchMoment if to > newest => {
                format!("there is no moment {to} yet. The newest is {newest}")
            }
            Fail::NoSuchMoment => format!("moment {to} is no longer kept"),
            Fail::Damaged(_) => format!("moment {to} is damaged on the disk"),
            fail => self.why(fail, world),
        };
        failed(id, fail, &near, &text)
    }

    /// The next message of a REPLAY, if one is wanted. To be called when the
    /// door has room for it.
    pub fn more(&mut self) -> Option<Vec<u8>> {
        let Replay { id, next, end } = self.replay.take()?;
        let disk = match &mut self.disk {
            Ok(disk) => disk,
            Err(fail) => return Some(failed(id, *fail, &[], &sentence(*fail))),
        };
        let end = end.min(disk.code().no + 1);
        let (mut list, mut count, mut then) = (Put::new(0, 0), 0u16, next);
        let mut size = 0;
        let mut each = |r: &Rec| {
            size += 8 + 8 + 2 + 4 + r.body.len();
            if r.no >= end || size > RECORDS_MOST {
                return false;
            }
            let old = core::mem::replace(&mut list, Put::new(0, 0));
            list = old.u64(r.no).u64(r.time).u16(r.kind).str(&r.body);
            (count, then) = (count + 1, r.no + 1);
            true
        };
        let fail = match disk.replay(next, &mut each) {
            Ok(()) if then == next && next < end => Fail::BadFormat, // longer than any message
            Ok(()) => {
                let last = then >= end;
                if !last {
                    self.replay = Some(Replay {
                        id,
                        next: then,
                        end,
                    });
                }
                let m = Put::new(kind::RECORDS, id).u8(last as u8).u16(count);
                return Some(self.end(m.raw(&list.done()[8..])));
            }
            Err(fail) => fail,
        };
        Some(failed(id, fail, &[], &sentence(fail)))
    }
}
