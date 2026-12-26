//! A changed, old or cut history is noticed (contract, T09). Each run makes
//! a disk with a history of two worlds. Then every copy of it gets one fault,
//! and the library must answer what 9.5 and 9.4 want. What is whole and what
//! is damaged says the reader, not the library.

use crate::day::{Day, Fault, Kind, Stop, fault, own};
use crate::dice::Dice;
use crate::disk::{Shared, SimDisk};
use crate::image::Maker;
use crate::memory::Memory;
use crate::reader::{Trees, worlds};
use abi::rec;
use histfmt::{Fail, History, Loaded};

const FLIPS: usize = 50;

/// How often each kind of damage was tried.
#[derive(Default, Clone, Copy)]
pub struct Tried {
    /// (a): a block that only the present moment uses, only older ones, all of them.
    pub present: u64,
    pub older: u64,
    pub all: u64,
    pub record: u64,
}

impl Tried {
    pub fn add(&mut self, other: &Tried) {
        self.present += other.present;
        self.older += other.older;
        self.all += other.all;
        self.record += other.record;
    }
}

impl std::fmt::Display for Tried {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        writeln!(
            f,
            "(a) one bit in a page or node: {} only present,",
            self.present
        )?;
        writeln!(
            f,
            "    {} only older, {} in all moments",
            self.older, self.all
        )?;
        writeln!(f, "(b) one bit in a record block: {}", self.record)?;
        write!(
            f,
            "(c) older copy, (d) end wiped, (e) unknown kind: once per run"
        )
    }
}

/// A day without power cuts must go well.
fn quiet(result: Result<(), Stop>) -> Result<(), Fault> {
    match result {
        Err(Stop::Fault(fault)) => Err(fault),
        Err(Stop::Cut) => fault("works", "Io from a disk that is well"),
        Ok(()) | Err(Stop::End) => Ok(()),
    }
}

pub fn run(seed: u64) -> Result<Tried, Fault> {
    let mut dice = Dice::new(seed ^ 0x0009);
    let kind = *dice.pick(&[Kind::Roomy, Kind::Tight]);
    let mut day = match Day::of_kind(kind, Dice::new(seed)) {
        Ok(day) => day,
        Err(stop) => return quiet(Err(stop)).map(|()| Tried::default()),
    };
    day.quiet = true;
    quiet(day.start())?;
    for _ in 0..dice.between(4, 25) {
        quiet(day.event())?;
    }
    let copy = day.disk.get().clone();
    quiet(day.start())?;
    for _ in 0..dice.between(3, 12) {
        quiet(day.event())?;
    }

    let mut tried = Tried::default();
    pages(&mut day, &mut dice, &mut tried)?;
    record(&day, &mut dice, &mut tried)?;
    starts(&day, copy)?;
    wiped(&day)?;
    newer(&day, &mut dice)?;
    Ok(tried)
}

/// (a): one bit in a page or a node that is in use.
fn pages(day: &mut Day, dice: &mut Dice, tried: &mut Tried) -> Result<(), Fault> {
    day.check_moments()?; // now the books know the blocks of every moment
    let mut trees = Trees::default();
    let w = dice.below(2);
    let world = &day.worlds[w];
    let users = |block: u64| {
        let users = world
            .shots
            .iter()
            .filter(|(_, shot)| shot.blocks.contains(&block));
        users.map(|(moment, _)| *moment).collect::<Vec<u32>>()
    };
    let mut blocks: Vec<u64> = world
        .shots
        .values()
        .flat_map(|shot| shot.blocks.clone())
        .collect();
    blocks.sort();
    blocks.dedup();
    let mut classes = [Vec::new(), Vec::new(), Vec::new()];
    for block in blocks {
        let users = users(block);
        if users.len() == world.shots.len() {
            classes[2].push(block);
        } else if users == [world.present] {
            classes[0].push(block);
        } else if !users.contains(&world.present) {
            classes[1].push(block);
        }
    }
    let counts = [&mut tried.present, &mut tried.older, &mut tried.all];
    for (class, count) in classes.iter().zip(counts) {
        for _ in 0..FLIPS.min(FLIPS * class.len()) {
            let mut disk = day.disk.get().clone();
            disk.flip(*dice.pick(class), dice.below(4096 * 8));
            damaged_pages(day, dice, disk, &mut trees)?;
            *count += 1;
        }
    }
    Ok(())
}

/// Starts with this disk and compares every world with what the reader says.
fn damaged_pages(
    day: &Day,
    dice: &mut Dice,
    disk: SimDisk,
    trees: &mut Trees,
) -> Result<(), Fault> {
    let bad = |text: String| fault("damage a", text);
    let found = worlds(&day.chain).or_else(|text| fault("opens", text))?;
    let disk = Shared::new(disk);
    let Ok((mut history, _)) = History::open(disk.clone()) else {
        return bad("the disk does not open".into());
    };
    let (now, mut next_no) = (day.clock, day.chain.next_no);
    for (w, world) in day.worlds.iter().enumerate() {
        // The present moment first, then the newest: which one is the first whole one?
        let mut order: Vec<u32> = world.shots.keys().rev().copied().collect();
        order.retain(|moment| *moment != world.present);
        order.insert(0, world.present);
        let (whole, broken): (Vec<u32>, Vec<u32>) = order.iter().partition(|moment| {
            let root = &found[w].moments[moment].1.root;
            let areas = &day.chain.areas;
            trees
                .compare(&disk.get(), areas, root, &world.shots[moment].image)
                .is_ok()
        });
        let skipped: Vec<u32> = match whole.first() {
            Some(first) => order.iter().take_while(|m| *m != first).copied().collect(),
            None => order.clone(),
        };

        let mut memory = Memory::new(world.memory.image.pages);
        let loaded = match (history.load(now, w as u8, &mut memory), whole.first()) {
            (Ok(loaded), Some(first)) if loaded.moment == *first && loaded.skipped == skipped => {
                loaded
            }
            (Err(Fail::Damaged(_)), None) => continue, // this world stays stopped, the other one runs
            (
                Ok(Loaded {
                    moment, skipped: s, ..
                }),
                _,
            ) => {
                return bad(format!(
                    "world {w}: {moment} after {s:?}, but {whole:?} are whole"
                ));
            }
            (Err(fail), _) => return bad(format!("world {w}: {fail:?}, but {whole:?} are whole")),
        };
        let shot = &world.shots[&loaded.moment];
        let mut want = shot.image.clone();
        want.own = own(next_no, loaded.moment);
        if memory.image.differs(&want).is_some() || loaded.regs != shot.regs {
            return bad(format!("world {w} starts with damaged memory"));
        }

        // Back to a damaged moment is refused, and nothing changes at all.
        if !broken.is_empty() {
            let to = *dice.pick(&broken);
            let writes = disk.get().writes;
            let answer = history.back(now, w as u8, to, rec::KEPT_NOTHING, 2, b"", &mut memory);
            if !matches!(answer, Err(Fail::Damaged(_))) {
                return bad(format!(
                    "world {w} goes back to the damaged moment {to}: {answer:?}"
                ));
            }
            if memory.image.differs(&want).is_some() || disk.get().writes != writes {
                return bad(format!("world {w} has changed after a refused `back`"));
            }
        }

        // The world goes on: it writes, it is saved, and it can go to and fro.
        let page = dice.below(want.pages as usize) as u32;
        memory.store(page, dice.next());
        let (after, dirty) = (memory.image.clone(), memory.take());
        let regs = dice.bytes(672);
        let answer = history.save(now, w as u8, 2, 0, &regs, &dirty, &memory, &[], b"");
        let Ok(saved) = answer.map(|saved| saved.moment) else {
            return bad(format!("world {w} cannot be saved any more"));
        };
        next_no = history.code().no + 1;
        for (to, image) in [(*dice.pick(&whole), None), (saved, Some(&after))] {
            // Making room for that save may have dropped it.
            if !history.moments(w as u8).iter().any(|m| m.moment == to) {
                continue;
            }
            let answer = history.back(now, w as u8, to, rec::KEPT_NOTHING, 2, b"", &mut memory);
            let mut want = image.unwrap_or_else(|| &world.shots[&to].image).clone();
            want.own = own(next_no, to);
            next_no += 1;
            if answer.is_err() || memory.image.differs(&want).is_some() {
                return bad(format!("world {w} cannot go to moment {to}: {answer:?}"));
            }
        }
    }
    Ok(())
}

/// The disk must be refused with this answer, and not one byte may change.
fn refused(check: &'static str, disk: SimDisk, want: Fail) -> Result<(), Fault> {
    let shared = Shared::new(disk.clone());
    let answer = History::open(shared.clone()).map(|_| ());
    if answer != Err(want) {
        return fault(check, format!("{answer:?} instead of {want:?}"));
    }
    if shared.get().writes != disk.writes || !shared.get().same_bytes(&disk) {
        return fault(check, "the disk was written to");
    }
    Ok(())
}

/// (b): one bit in a record block before the last group.
fn record(day: &Day, dice: &mut Dice, tried: &mut Tried) -> Result<(), Fault> {
    let last = day.chain.groups.last().map_or(0, |group| group.start);
    for _ in 0..FLIPS {
        let n = dice.between(0, last - 1);
        let mut disk = day.disk.get().clone();
        disk.flip(day.chain.areas.rec_start + n, dice.below(4096 * 8));
        refused("damage b", disk, Fail::Damaged(n))?;
        tried.record += 1;
    }
    Ok(())
}

/// (c): the PC's counter against the last BOOT, on this disk and on a copy from one start earlier.
fn starts(day: &Day, copy: SimDisk) -> Result<(), Fault> {
    let coming = day.starts + 1;
    let same = day.disk.get().clone();
    for (disk, starts, want) in [
        (&same, coming, rec::OLDER_NO),
        (&copy, coming, rec::OLDER_DISK),
        (&same, coming + 1, rec::OLDER_DISK),
        (&same, coming - 1, rec::OLDER_OTHER_PC),
        (&same, 0, rec::OLDER_OTHER_PC),
    ] {
        let Ok((_, opened)) = History::open(Shared::new(disk.clone())) else {
            return fault("damage c", "the disk does not open");
        };
        let older = opened.older(starts);
        if older != want {
            let last = opened.last_starts;
            return fault(
                "damage c",
                format!("start {starts} after {last:?}: {older}, not {want}"),
            );
        }
    }
    Ok(())
}

/// (d): without the last five record blocks the disk opens, but the code from before is gone.
fn wiped(day: &Day) -> Result<(), Fault> {
    let mut disk = day.disk.get().clone();
    let (end, code) = (day.chain.end, day.chain.next_no - 1);
    for n in end.saturating_sub(5)..end {
        disk.set(day.chain.areas.rec_start + n, [0; 4096]);
    }
    let Ok((mut history, _)) = History::open(Shared::new(disk)) else {
        return fault("damage d", "the disk does not open");
    };
    let mut there = false;
    let read = history.replay(code, &mut |record| {
        there |= record.no == code;
        true
    });
    if read.is_err() || there || history.code().no >= code {
        return fault("damage d", format!("record {code} is still there"));
    }
    Ok(())
}

/// (e): a last group of one or two well-summed records, one of an unknown kind.
fn newer(day: &Day, dice: &mut Dice) -> Result<(), Fault> {
    for kind in [200, 20, 0] {
        let mut maker = Maker::after(day.disk.get().clone(), &day.chain);
        let mut recs = vec![(kind, dice.bytes(30))];
        if dice.chance(50) {
            recs.insert(0, (rec::GO, Vec::new()));
        }
        maker.group(day.clock, 255, &recs);
        refused("damage e", maker.disk, Fail::Newer)?;
    }
    Ok(())
}
