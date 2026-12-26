//! A random day of two worlds, and what must be true about the disk at any
//! time. The library does the work. This file keeps its own books about what
//! was confirmed, and compares them with what the reader finds on the disk.

use crate::dice::Dice;
use crate::disk::{Shared, SimDisk};
use crate::image::{Maker, Start};
use crate::memory::{Image, Memory};
use crate::reader::{self, Chain, Group, Moment, Record, Trees, u64_at};
use abi::rec;
use histfmt::{Body, Fail, History, Put};
use std::collections::{BTreeMap, BTreeSet, HashSet};

const SECOND: u64 = 1_000_000_000;
const MINUTE: u64 = 60 * SECOND;
const HOUR: u64 = 60 * MINUTE;
const DAY: u64 = 24 * HOUR;
const FLOOR: u8 = 255;

/// Something is not as section 9 wants it. `check` is the name of the check that saw it:
///
/// - `opens`: after a power cut the disk opens.
/// - `records`: every confirmed record is there with its bytes, and nothing
///   but a whole group of the interrupted call came after them.
/// - `memory`: every kept moment has the right memory and registers.
/// - `start`: a start brings back the present moment of each world.
/// - `works`: nothing fails that must work.
/// - `code`: the record code is the one that is on the disk.
/// - `share`: no world takes more room than its share.
/// - `keeps`: the right moments stay (9.6).
#[derive(Debug)]
pub struct Fault {
    pub check: &'static str,
    pub text: String,
}

pub fn fault<T>(check: &'static str, text: impl Into<String>) -> Result<T, Fault> {
    let text = text.into();
    Err(Fault { check, text })
}

pub enum Stop {
    /// The power has failed in the middle of a call.
    Cut,
    /// The floor's own part of the record is used up. Nothing more can happen on this disk.
    End,
    Fault(Fault),
}

impl From<Fault> for Stop {
    fn from(fault: Fault) -> Stop {
        Stop::Fault(fault)
    }
}

type Go<T> = Result<T, Stop>;

/// A kept moment as it must be.
#[derive(Clone)]
pub struct Shot {
    pub no: u64,
    pub time: u64,
    pub why: u8,
    pub step: u32,
    pub image: Image,
    pub regs: Vec<u8>,
    /// The blocks of its tree, as the reader found them.
    pub blocks: Vec<u64>,
}

pub struct World {
    pub memory: Memory,
    pub regs: Vec<u8>,
    /// It ran since the last moment.
    changed: bool,
    /// Its share of the record is used up (9.6). Only the owner can put it back.
    pub full: bool,
    pub shots: BTreeMap<u32, Shot>,
    pub present: u32,
    next: u32,
    step: u32,
}

/// What a call of the library may add to the record, in this order.
enum Want {
    /// Exactly this group.
    Group(u8, Vec<Body>),
    /// A MOMENT, and the records that come with it.
    Moment(Box<New>, Vec<Body>),
    /// Perhaps THIN of this world, to make room. These moments must stay.
    Room(u8, [u32; 3]),
    /// Perhaps THIN of this world, because `keep` says so.
    Keep(u8),
}

struct New {
    world: u8,
    moment: u32,
    parent: u32,
    note: Vec<u8>,
    shot: Shot,
}

/// What the days have seen, for the line at the end.
#[derive(Default, Clone, Copy)]
pub struct Count {
    pub cuts: u64,
    /// Cuts in the middle of a call of the library.
    pub inside: u64,
    pub resets: u64,
    pub starts: u64,
    pub saves: u64,
    pub backs: u64,
    pub thins: u64,
    pub rooms: u64,
    pub full: u64,
    pub moments: u64,
}

impl std::fmt::Display for Count {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        let Count {
            cuts,
            inside,
            resets,
            starts,
            saves,
            backs,
            thins,
            rooms,
            full,
            moments,
        } = self;
        writeln!(
            f,
            "{cuts} power cuts, {inside} of them inside a call; {resets} resets"
        )?;
        writeln!(
            f,
            "{starts} starts, {saves} saves, {backs} times back, {thins} times thinned"
        )?;
        writeln!(
            f,
            "{rooms} times room made, {full} times the record was full"
        )?;
        write!(
            f,
            "{moments} kept moments read and compared after the starts"
        )
    }
}

impl Count {
    pub fn add(&mut self, other: &Count) {
        self.cuts += other.cuts;
        self.inside += other.inside;
        self.resets += other.resets;
        self.starts += other.starts;
        self.saves += other.saves;
        self.backs += other.backs;
        self.thins += other.thins;
        self.rooms += other.rooms;
        self.full += other.full;
        self.moments += other.moments;
    }
}

/// What kind of disk and day it is.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    /// Room for many moments.
    Roomy,
    /// The shares hold five or six whole worlds, and steps write a lot (T24 a).
    Tight,
    /// The record area is so small that it fills up (T24 b).
    Record,
    /// Worlds of more than 16,384 pages, of which few are used: more than one middle node.
    Large,
    /// So many saves over many hours that `keep` drops moments.
    Long,
}

pub struct Day {
    pub dice: Dice,
    pub kind: Kind,
    /// The power never fails.
    pub quiet: bool,
    pub disk: Shared,
    pub history: Option<History<Shared>>,
    pub worlds: Vec<World>,
    /// Everything that was confirmed.
    pub chain: Chain,
    trees: Trees,
    /// What the interrupted call wanted to write.
    pending: Vec<Want>,
    pub clock: u64,
    /// The counter of the PC (section 4).
    pub starts: u64,
    /// `starts` in the last BOOT record.
    boot: Option<u64>,
    pub count: Count,
}

/// Blocks of a whole world with its nodes.
fn whole(pages: u32) -> u64 {
    let leaves = pages.div_ceil(128);
    (pages + leaves + leaves.div_ceil(128) + 1) as u64
}

/// The record blocks of a group with these bodies.
fn blocks_of<'a>(bodies: impl Iterator<Item = &'a [u8]>) -> u64 {
    bodies
        .map(|body| 24 + body.len())
        .sum::<usize>()
        .div_ceil(4008) as u64
}

/// What history writes into page 0 when it puts a moment back (9.4, step 3).
pub fn own(epoch: u64, moment: u32) -> [u8; 12] {
    let mut own = [0; 12];
    own[..8].copy_from_slice(&epoch.to_le_bytes());
    own[8..].copy_from_slice(&moment.to_le_bytes());
    own
}

/// 9.6 once more, sentence by sentence: which moments stay.
fn stay(shots: &BTreeMap<u32, Shot>, present: u32, now: u64) -> BTreeSet<u32> {
    let first = shots.keys().next().copied();
    let mut stay: BTreeSet<u32> = first.into_iter().chain([present]).collect();
    let steps = shots.iter().rev().filter(|(_, shot)| shot.why == 1);
    stay.extend(steps.map(|(moment, _)| *moment).take(100));
    stay.extend(shots.keys().rev().take(20));
    let (mut slots, mut days) = (BTreeMap::new(), BTreeMap::new());
    for (moment, shot) in shots {
        if shot.time > now.saturating_sub(DAY) {
            slots.insert(shot.time / (10 * MINUTE), *moment); // a newer one takes the place
        }
        days.insert(shot.time / DAY, *moment);
    }
    stay.extend(slots.values().chain(days.values()));
    stay
}

impl Day {
    pub fn new(seed: u64) -> Go<Day> {
        let mut dice = Dice::new(seed);
        let kind = match dice.below(100) {
            0..40 => Kind::Roomy,
            40..70 => Kind::Tight,
            70..84 => Kind::Record,
            84..92 => Kind::Large,
            _ => Kind::Long,
        };
        Day::of_kind(kind, dice)
    }

    pub fn of_kind(kind: Kind, mut dice: Dice) -> Go<Day> {
        let mut size = || match kind {
            Kind::Roomy => dice.between(9, 400) as u32,
            Kind::Tight => dice.between(2, 300) as u32,
            Kind::Record | Kind::Long => dice.between(1, 60) as u32,
            Kind::Large => dice.between(16_385, 40_000) as u32,
        };
        let shared = !matches!(kind, Kind::Large);
        let mut pages = [size(), size()];
        let shared = shared && dice.chance(65);
        if shared {
            pages[1] = pages[0];
        }
        let all: u64 = pages.iter().map(|p| *p as u64).sum();
        let five = |p: u32| (5 * whole(p) * all).div_ceil(p as u64);
        let least = five(pages[0]).max(five(pages[1]));
        let page_blocks = match kind {
            Kind::Roomy => least * dice.between(20, 100) / 10,
            Kind::Long => least * dice.between(100, 1_000) / 10,
            _ => least * dice.between(100, 130) / 100,
        };
        let rec_blocks = match kind {
            Kind::Record => dice.between(100, 520),
            _ => dice.between(3_000, 8_000),
        };
        let clock = 20_000 * DAY + dice.between(0, 400 * DAY);
        let mut maker = Maker::new(rec_blocks, page_blocks, &mut dice);
        let mut day = Day {
            chain: Chain::read(&maker.disk).or_else(|text| fault("opens", text))?,
            disk: Shared::new(SimDisk::new(maker.areas.blocks)),
            history: None,
            worlds: pages.map(World::new).into(),
            trees: Trees::default(),
            pending: Vec::new(),
            clock,
            starts: dice.between(0, 1_000),
            boot: None,
            count: Count::default(),
            quiet: false,
            kind,
            dice,
        };
        if shared {
            day.share_a_start(&mut maker);
        } else {
            day.format(rec_blocks)?;
        }
        Ok(day)
    }

    /// The disk as `image.rs` makes it: both worlds have the same first moments.
    fn share_a_start(&mut self, maker: &mut Maker) {
        // They must leave room for more: at most two of five parts of a share.
        let pages = self.worlds[0].memory.image.pages;
        let most = maker.areas.page_blocks / 2 * 2 / 5;
        let mut starts: Vec<Start> = Vec::new();
        let mut room = most as i64 - whole(pages) as i64;
        while starts.is_empty() || (starts.len() < 8 && self.dice.chance(80) && room > 0) {
            let first = starts.is_empty();
            let world = &mut self.worlds[0];
            let before = world.memory.image.clone();
            world.run(&mut self.dice, Kind::Roomy, first);
            let written = before.differs(&world.memory.image).map_or(0, |(_, n)| n);
            room -= 4 * written as i64 + 4;
            if room <= 0 && !first {
                break;
            }
            starts.push(Start {
                why: if first {
                    0
                } else {
                    self.dice.between(1, 2) as u8
                },
                step: 0,
                time: self.clock,
                image: world.memory.image.clone(),
                regs: self.dice.bytes(672),
            });
            self.clock += self.dice.between(0, 300 * SECOND);
        }
        maker.worlds(&starts, self.clock, &mut self.dice);
        for world in &mut self.worlds {
            for (moment, start) in (0..).zip(&starts) {
                let shot = Shot {
                    no: 0,
                    time: start.time,
                    why: start.why,
                    step: start.step,
                    image: start.image.clone(),
                    regs: start.regs.clone(),
                    blocks: Vec::new(),
                };
                world.shots.insert(moment, shot);
                world.present = moment;
                world.next = moment + 1;
            }
        }
        self.disk = Shared::new(maker.disk.clone());
        self.chain = Chain::read(&maker.disk).unwrap_or_else(|text| panic!("our image: {text}"));
        let found = reader::worlds(&self.chain).unwrap_or_else(|text| panic!("our image: {text}"));
        for (world, found) in self.worlds.iter_mut().zip(found) {
            for (shot, (record, _)) in world.shots.values_mut().zip(found.moments.values()) {
                shot.no = record.no;
            }
        }
    }

    /// The disk as the image tool makes it (8.1, 15.2).
    fn format(&mut self, rec_blocks: u64) -> Go<()> {
        let machine = self.dice.bytes(16).try_into().unwrap_or([0; 16]);
        let salt = self.dice.bytes(32).try_into().unwrap_or([0; 32]);
        match History::format(self.disk.clone(), machine, salt, rec_blocks) {
            Ok(history) => self.history = Some(history),
            Err(fail) => return Ok(fault("works", format!("format: {fail:?}"))?),
        }
        self.chain = Chain::read(&self.disk.get()).or_else(|text| fault("opens", text))?;
        let mut recs = vec![(
            rec::FORMAT,
            Put::new().raw(&machine).str(b"floorsim").done(),
        )];
        for (world, of) in (0u8..).zip(&self.worlds) {
            let body = Put::new()
                .u8(world)
                .u32(of.memory.image.pages)
                .u8(3)
                .str(b"a world");
            recs.push((rec::WORLD, body.done()));
        }
        self.log(FLOOR, recs)?;
        for w in 0..self.worlds.len() {
            self.worlds[w].run(&mut self.dice, Kind::Roomy, true);
            self.save(w, rec::WHY_FIRST, 0, Vec::new())?;
        }
        self.history = None; // the image tool ends here
        Ok(())
    }

    fn history(&mut self) -> &mut History<Shared> {
        self.history
            .as_mut()
            .expect("only called while the PC runs")
    }

    /// Record blocks that `who` still has, by 9.6. The floor can use what the
    /// worlds have left, but only its own 10% are sure.
    fn left(&self, who: u8) -> u64 {
        let share = self.chain.areas.rec_blocks * 45 / 100;
        let free = self.chain.areas.rec_blocks - self.chain.end;
        match who {
            FLOOR => {
                let own = self.chain.areas.rec_blocks - 2 * share;
                free.max(own.saturating_sub(self.chain.spent(FLOOR)))
            }
            _ => free.min(share.saturating_sub(self.chain.spent(who))),
        }
    }

    // ---- starts and stops ----

    /// The PC starts: section 4, step 1 of the floor, with the checks of this file.
    pub fn start(&mut self) -> Go<()> {
        self.history = None;
        self.starts += 1;
        self.count.starts += 1;
        let opened = match History::open(self.disk.clone()) {
            Ok((history, opened)) => {
                self.history = Some(history);
                opened
            }
            Err(Fail::Io) if self.disk.get().dark => return Err(Stop::Cut),
            Err(fail) => return Ok(fault("opens", format!("{fail:?}"))?),
        };
        // Now everything that can be seen is safe, so the books can be closed.
        self.settle()?;
        self.clock += self.dice.between(SECOND, 100 * SECOND);
        if opened.last_starts != self.boot {
            let text = format!("last start {:?}, not {:?}", opened.last_starts, self.boot);
            return Ok(fault("records", text)?);
        }
        self.compare_lists()?;
        let older = match self.boot {
            Some(last) if self.starts > last + 1 => 1,
            _ => 0,
        };
        if opened.older(self.starts) != older {
            return Ok(fault(
                "start",
                "the comparison of the start counters is wrong",
            )?);
        }
        let boot = Put::new()
            .u64(self.starts)
            .raw(&self.dice.bytes(32))
            .u8(older)
            .done();
        self.log(FLOOR, vec![(rec::BOOT, boot)])?;
        for w in 0..self.worlds.len() {
            self.load(w)?;
        }
        Ok(())
    }

    /// The power fails and comes back, or somebody presses the reset button
    /// and the disk never notices.
    pub fn power_cut(&mut self) {
        self.history = None;
        let mut disk = self.disk.change();
        if self.dice.chance(12) {
            self.count.resets += 1;
            disk.restart();
        } else {
            self.count.cuts += 1;
            self.count.inside += disk.dark as u64;
            disk.cut(&mut self.dice);
        }
    }

    /// After a start: reads the whole disk and compares it with the books.
    fn settle(&mut self) -> Result<(), Fault> {
        let found = Chain::read(&self.disk.get()).or_else(|text| fault("opens", text))?;
        for (i, group) in self.chain.groups.iter().enumerate() {
            if found.groups.get(i) != Some(group) {
                let first = group.recs[0].no;
                return fault(
                    "records",
                    format!("record {first} was confirmed and is gone"),
                );
            }
        }
        let from = self.chain.groups.len();
        self.chain = found;
        let pending = std::mem::take(&mut self.pending);
        self.absorb(&pending, from, false)?;
        self.check_moments()
    }

    /// Every kept moment, from the records alone, against the books.
    pub fn check_moments(&mut self) -> Result<(), Fault> {
        let found = reader::worlds(&self.chain).or_else(|text| fault("records", text))?;
        let disk = self.disk.get();
        let all: u64 = self
            .worlds
            .iter()
            .map(|w| w.memory.image.pages as u64)
            .sum();
        for (w, (world, found)) in self.worlds.iter_mut().zip(&found).enumerate() {
            if !world.shots.keys().eq(found.moments.keys()) || world.present != found.present {
                return fault("records", format!("world {w} has other moments"));
            }
            if world.memory.image.pages != found.pages {
                return fault("records", format!("world {w} has another size"));
            }
            for (moment, shot) in &mut world.shots {
                let (record, of) = &found.moments[moment];
                let right = (shot.no, shot.time, shot.why, shot.step, &shot.regs)
                    == (record.no, record.time, of.why, of.step, &of.regs);
                if !right {
                    return fault("memory", format!("world {w} moment {moment}: registers"));
                }
                let areas = &self.chain.areas;
                match self.trees.compare(&disk, areas, &of.root, &shot.image) {
                    Ok(blocks) => shot.blocks = blocks,
                    Err(wrong) => {
                        return fault("memory", format!("world {w} moment {moment}: {wrong:?}"));
                    }
                }
                self.count.moments += 1;
            }
            let share = self.chain.areas.page_blocks * world.memory.image.pages as u64 / all;
            let used = used(world.shots.values());
            if used > share {
                return fault("share", format!("world {w} uses {used} blocks of {share}"));
            }
            let (spent, most) = (
                self.chain.spent(w as u8),
                self.chain.areas.rec_blocks * 45 / 100,
            );
            if spent > most {
                let text = format!("world {w} uses {spent} record blocks of {most}");
                return fault("share", text);
            }
        }
        Ok(())
    }

    /// The library's own view of moments, code and shares against the books.
    fn compare_lists(&mut self) -> Result<(), Fault> {
        let Some(history) = &self.history else {
            return Ok(());
        };
        let code = history.code();
        if (code.no, code.start)
            != (
                self.chain.next_no - 1,
                self.chain.last[..8].try_into().unwrap(),
            )
        {
            return fault("code", format!("the library says {code:?}"));
        }
        for (w, world) in self.worlds.iter().enumerate() {
            let lib = history.moments(w as u8);
            let same = lib.len() == world.shots.len()
                && lib.iter().zip(&world.shots).all(|(m, (moment, shot))| {
                    (m.moment, m.no, m.time, m.why, m.step)
                        == (*moment, shot.no, shot.time, shot.why, shot.step)
                });
            if !same {
                return fault(
                    "records",
                    format!("the library has other moments of world {w}"),
                );
            }
            let share = (self.chain.areas.rec_blocks * 45 / 100).max(1);
            let percent = (self.chain.spent(w as u8) * 100 / share).min(100) as u8;
            if history.full()[w] != percent {
                return fault(
                    "share",
                    format!("world {w} is {percent}% full, says the reader"),
                );
            }
        }
        let all = self.chain.areas.rec_blocks;
        let (own, left) = (all - 2 * (all * 45 / 100), all - self.chain.end);
        let percent = (own.saturating_sub(left) * 100 / own) as u8;
        if history.full()[2] != percent {
            let text = format!("the floor's part is {percent}% full, says the reader");
            return fault("share", text);
        }
        Ok(())
    }

    // ---- what a call did ----

    /// Looks at the result of a call that may write the groups `wants`.
    fn done<T>(&mut self, what: &str, wants: Vec<Want>, result: Result<T, Fail>) -> Go<T> {
        match result {
            Ok(value) => {
                self.catch_up(&wants)?;
                Ok(value)
            }
            Err(Fail::Io) if self.disk.get().dark => {
                self.pending = wants;
                Err(Stop::Cut)
            }
            Err(fail) => Ok(fault("works", format!("{what} answers {fail:?}"))?),
        }
    }

    /// Reads the new groups of the record. All of `wants` must be there.
    fn catch_up(&mut self, wants: &[Want]) -> Result<(), Fault> {
        let from = self.chain.groups.len();
        let read = self.chain.go_on(&self.disk.get());
        read.or_else(|text| fault("records", text))?;
        self.absorb(wants, from, true)?;
        self.compare_lists()
    }

    /// Puts the groups from number `from` on into the books, after a look at
    /// them. If the call was not interrupted, all of `wants` must be there.
    fn absorb(&mut self, wants: &[Want], from: usize, complete: bool) -> Result<(), Fault> {
        let groups: Vec<Group> = self.chain.groups[from..].to_vec();
        let mut wants = wants.iter();
        for group in &groups {
            let is_thin = group.recs[0].kind == rec::THIN;
            let want = loop {
                match wants.next() {
                    Some(Want::Room(..) | Want::Keep(_)) if !is_thin => continue,
                    Some(want) => break want,
                    None => {
                        return fault("records", format!("a group nobody asked for: {group:?}"));
                    }
                }
            };
            self.enter(group, want)?;
        }
        let rest = wants.any(|want| matches!(want, Want::Group(..) | Want::Moment(..)));
        if complete && rest {
            return fault("records", "a confirmed record is not on the disk");
        }
        Ok(())
    }

    fn enter(&mut self, group: &Group, want: &Want) -> Result<(), Fault> {
        let odd = |text: &str| fault("records", format!("{text}: {group:?}"));
        if group.recs.iter().any(|record| record.time != self.clock) {
            return odd("a record with another time");
        }
        let exact = |recs: &[Record], bodies: &[Body]| {
            let same = |(r, b): (&Record, &Body)| r.kind == b.0 && r.body == b.1;
            recs.len() == bodies.len() && recs.iter().zip(bodies).all(same)
        };
        match want {
            Want::Group(who, bodies) => {
                if group.who != *who || !exact(&group.recs, bodies) {
                    return odd("a record with other bytes");
                }
                for record in &group.recs {
                    match record.kind {
                        rec::BOOT => self.boot = Some(u64_at(&record.body, 0)),
                        rec::BACK => {
                            let to = u32::from_le_bytes(record.body[1..5].try_into().unwrap());
                            self.worlds[record.body[0] as usize].present = to;
                        }
                        _ => {}
                    }
                }
            }
            Want::Moment(new, with) => {
                let Some(found) = Moment::of(&group.recs[0]) else {
                    return odd("a MOMENT that makes no sense");
                };
                let world = &mut self.worlds[new.world as usize];
                let shot = &new.shot;
                let parent = world.shots.get(&new.parent);
                let written =
                    parent.map_or_else(|| Image::new(shot.image.pages), |p| p.image.clone());
                let written = written.differs(&shot.image).map_or(0, |(_, n)| n);
                let right = group.who == new.world
                    && group.recs[0].kind == rec::MOMENT
                    && (found.world, found.moment, found.parent)
                        == (new.world, new.moment, new.parent)
                    && (found.why, found.step, found.written) == (shot.why, shot.step, written)
                    && (&found.regs, &found.note) == (&shot.regs, &new.note)
                    && exact(&group.recs[1..], with);
                if !right {
                    return odd(&format!("a MOMENT with other fields ({written} pages)"));
                }
                let mut shot = shot.clone();
                shot.no = group.recs[0].no;
                let areas = &self.chain.areas;
                match self
                    .trees
                    .compare(&self.disk.get(), areas, &found.root, &shot.image)
                {
                    Ok(blocks) => shot.blocks = blocks,
                    Err(wrong) => {
                        let (w, m) = (new.world, new.moment);
                        return fault("memory", format!("new: world {w} moment {m}: {wrong:?}"));
                    }
                }
                world.shots.insert(new.moment, shot);
                (world.present, world.next) = (new.moment, new.moment + 1);
            }
            Want::Room(w, _) | Want::Keep(w) => {
                let Some((world, gone)) = reader::thin_of(&group.recs[0]) else {
                    return odd("a THIN that makes no sense");
                };
                if world != *w || group.who != *w || group.recs.len() != 1 {
                    return odd("a THIN of another world");
                }
                self.check_thin(*w as usize, &gone, want)?;
                for moment in gone {
                    self.worlds[*w as usize].shots.remove(&moment);
                }
            }
        }
        Ok(())
    }

    /// Did the library drop the right moments (9.6)?
    fn check_thin(&mut self, w: usize, gone: &[u32], want: &Want) -> Result<(), Fault> {
        let all: u64 = self
            .worlds
            .iter()
            .map(|w| w.memory.image.pages as u64)
            .sum();
        let world = &self.worlds[w];
        let odd = |text: &str| fault("keeps", format!("{text}: world {w} drops {gone:?}"));
        if let Want::Room(_, stays) = want {
            self.count.rooms += 1;
            let mut order: Vec<(bool, u32)> =
                world.shots.iter().map(|(m, s)| (s.why != 2, *m)).collect();
            order.retain(|(_, moment)| !stays.contains(moment));
            order.sort();
            let order: Vec<u32> = order.iter().map(|(_, moment)| *moment).collect();
            if gone.is_empty() || !order.starts_with(gone) {
                return odd("the wrong moments, or the wrong order");
            }
            let pages = world.memory.image.pages;
            let share = self.chain.areas.page_blocks * pages as u64 / all;
            let free = |gone: &[u32]| {
                let left = world
                    .shots
                    .iter()
                    .filter(|(moment, _)| !gone.contains(moment));
                share.saturating_sub(used(left.map(|(_, shot)| shot)))
            };
            if free(gone) < whole(pages) && gone.len() < order.len() {
                return odd("too few, a whole world does not fit yet");
            }
            if free(&gone[..gone.len() - 1]) >= whole(pages) {
                return odd("too many, a whole world fitted already");
            }
        } else {
            self.count.thins += 1;
            let stay = stay(&world.shots, world.present, self.clock);
            let goes = world.shots.keys().filter(|moment| !stay.contains(moment));
            if gone.len() < 100 || !goes.eq(gone) {
                return odd("other moments than `keep` says");
            }
        }
        Ok(())
    }

    // ---- the calls ----

    pub fn log(&mut self, who: u8, recs: Vec<Body>) -> Go<bool> {
        let blocks = blocks_of(recs.iter().map(|(_, body)| &body[..]));
        let now = self.clock;
        let result = self.history().log(now, who, &recs);
        if let Err(Fail::Full) = result {
            self.refused(who, blocks, "log")?;
            return if who == FLOOR {
                Err(Stop::End)
            } else {
                Ok(false)
            };
        }
        self.done("log", vec![Want::Group(who, recs)], result)?;
        Ok(true)
    }

    /// `Full` is right only if there is no room, and then nothing was written.
    fn refused(&mut self, who: u8, blocks: u64, what: &str) -> Result<(), Fault> {
        self.count.full += 1;
        let left = self.left(who);
        if left >= blocks {
            let check = if who == FLOOR { "start" } else { "works" };
            return fault(
                check,
                format!("{what} answers Full, but {left} blocks are left"),
            );
        }
        self.catch_up(&[])
    }

    /// Saves a world. `None` if its share of the record is used up.
    pub fn save(&mut self, w: usize, why: u8, step: u32, with: Vec<Body>) -> Go<Option<u32>> {
        let note = if self.dice.chance(30) {
            self.dice.bytes(40)
        } else {
            Vec::new()
        };
        let now = self.clock;
        let all: u64 = self
            .worlds
            .iter()
            .map(|w| w.memory.image.pages as u64)
            .sum();
        let history = self.history.as_mut().expect("the PC runs");
        let world = &mut self.worlds[w];
        let mut dirty = world.memory.take();
        if self.kind == Kind::Tight && !self.quiet && self.dice.chance(40) {
            // The most dangerous save is one that has to make room first.
            let written: u32 = dirty.iter().map(|word| word.count_ones()).sum();
            let need = whole(written);
            let pages = world.memory.image.pages as u64;
            let share = self.chain.areas.page_blocks * pages / all;
            if share.saturating_sub(used(world.shots.values())) < need {
                self.disk.change().fuse = Some(self.dice.between(0, need + 6));
            }
        }
        if self.dice.chance(20) {
            let word = self.dice.below(dirty.len());
            dirty[word] |= self.dice.next(); // the kernel may say too much
        }
        let (moment, parent, w8) = (world.next, world.present, w as u8);
        let shot = Shot {
            no: 0,
            time: now,
            why,
            step: if why == rec::WHY_STEP { step } else { 0 },
            image: world.memory.image.clone(),
            regs: world.regs.clone(),
            blocks: Vec::new(),
        };
        let size = 58 + shot.regs.len() + note.len();
        let bodies = with.iter().map(|(_, body)| &body[..]);
        let blocks = blocks_of(bodies.chain([&vec![0; size][..]]));
        let result = history.save(
            now,
            w8,
            why,
            step,
            &world.regs,
            &dirty,
            &world.memory,
            &with,
            &note,
        );
        if let Err(Fail::Full) = result {
            // A THIN may have to go first, and then both must fit.
            let thin = blocks_of([&vec![0; 3 + 4 * world.shots.len()][..]].into_iter());
            world.full = true;
            self.refused(w8, blocks + thin, "save")?;
            return Ok(None);
        }
        let new = New {
            world: w8,
            moment,
            parent,
            note,
            shot,
        };
        let stays = [0, parent, if why == rec::WHY_BACK { step } else { 0 }];
        let wants = vec![Want::Room(w8, stays), Want::Moment(Box::new(new), with)];
        let saved = self.done("save", wants, result)?;
        let world = &mut self.worlds[w];
        world.changed = false;
        self.count.saves += 1;
        if saved.moment != moment || saved.code != self.history().code() {
            return Ok(fault("code", "SAVED says something else than the record")?);
        }
        Ok(Some(moment))
    }

    /// As history does it after each save.
    fn thin(&mut self, w: usize) -> Go<()> {
        let now = self.clock;
        let result = self.history().thin(now, w as u8);
        let world = &self.worlds[w];
        if let Err(Fail::Full) = result {
            let blocks = blocks_of([&vec![0; 3 + 4 * world.shots.len()][..]].into_iter());
            return Ok(self.refused(w as u8, blocks, "thin")?);
        }
        if let Ok(0) = result {
            let stay = stay(&world.shots, world.present, now);
            if world.shots.len() - stay.len() >= 100 {
                return Ok(fault(
                    "keeps",
                    "thin does nothing, but `keep` drops 100 moments",
                )?);
            }
        }
        self.done("thin", vec![Want::Keep(w as u8)], result)?;
        Ok(())
    }

    /// Goes back: step 1 of 9.4, then the call.
    pub fn back(&mut self, w: usize, to: u32, by: u8) -> Go<()> {
        let mut kept_as = rec::KEPT_NOTHING;
        if self.worlds[w].changed {
            match self.save(w, rec::WHY_BACK, to, Vec::new())? {
                Some(moment) => kept_as = moment,
                None if by != rec::BY_OWNER => return Ok(()),
                None => {} // 9.6: what it did since its last moment is lost
            }
        }
        let who = if by == rec::BY_OWNER { FLOOR } else { w as u8 };
        let note = self.dice.bytes(8);
        let body = Put::new()
            .u8(w as u8)
            .u32(to)
            .u32(kept_as)
            .u8(by)
            .str(&note)
            .done();
        let (now, epoch) = (self.clock, self.chain.next_no);
        let history = self.history.as_mut().expect("the PC runs");
        let memory = &mut self.worlds[w].memory;
        let result = history.back(now, w as u8, to, kept_as, by, &note, memory);
        if !self.worlds[w].shots.contains_key(&to) {
            if result == Err(Fail::NoSuchMoment) {
                return Ok(self.catch_up(&[])?);
            }
            return Ok(fault(
                "works",
                format!("back to a moment that is gone: {result:?}"),
            )?);
        }
        if let Err(Fail::Full) = result {
            return Ok(self.refused(who, 1, "back")?);
        }
        let regs = self.done(
            "back",
            vec![Want::Group(who, vec![(rec::BACK, body)])],
            result,
        )?;
        self.arrived(w, to, epoch, &regs, "memory")?;
        self.worlds[w].full = false;
        self.count.backs += 1;
        Ok(())
    }

    /// At a start: puts the present moment of a world into memory.
    fn load(&mut self, w: usize) -> Go<()> {
        let to = self.worlds[w].present;
        let body = Put::new()
            .u8(w as u8)
            .u32(to)
            .u32(rec::KEPT_NOTHING)
            .u8(4)
            .str(b"")
            .done();
        let (now, epoch) = (self.clock, self.chain.next_no);
        self.worlds[w].memory = Memory::new(self.worlds[w].memory.image.pages);
        let history = self.history.as_mut().expect("the PC runs");
        let result = history.load(now, w as u8, &mut self.worlds[w].memory);
        if let Err(Fail::Full) = result {
            self.refused(FLOOR, 1, "load")?;
            return Err(Stop::End);
        }
        let want = vec![Want::Group(FLOOR, vec![(rec::BACK, body)])];
        let loaded = self.done("load", want, result)?;
        if loaded.moment != to || !loaded.skipped.is_empty() {
            let text = format!(
                "world {w}: moment {}, without {:?}",
                loaded.moment, loaded.skipped
            );
            return Ok(fault("start", text)?);
        }
        self.worlds[w].full = false;
        self.arrived(w, to, epoch, &loaded.regs, "start")
    }

    /// Is this the memory of moment `to`, with its new epoch?
    fn arrived(
        &mut self,
        w: usize,
        to: u32,
        epoch: u64,
        regs: &[u8],
        check: &'static str,
    ) -> Go<()> {
        let world = &mut self.worlds[w];
        let shot = &world.shots[&to];
        let mut want = shot.image.clone();
        want.own = own(epoch, to);
        let other = world.memory.image.differs(&want);
        if let Some((page, n)) = world.memory.strange.map(|page| (page, 1)).or(other) {
            let text = format!("world {w} put back to {to}: {n} wrong pages, first {page}");
            return Ok(fault(check, text)?);
        }
        if regs != shot.regs {
            return Ok(fault(
                check,
                format!("world {w} put back to {to}: wrong registers"),
            )?);
        }
        world.regs = shot.regs.clone();
        world.memory.image = want; // the same bytes, but shared with the moment
        world.changed = false;
        Ok(())
    }

    // ---- the day ----

    /// The records of the door for one world, or of the floor: kinds and
    /// bytes at random, as this library does not read them.
    fn chatter(&mut self, most: usize) -> Vec<Body> {
        const DOOR: [u16; 13] = [7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19];
        let n = 1 + self.dice.below(most);
        let mut body = || {
            let len = match self.dice.below(100) {
                0..70 => self.dice.below(120),
                70..97 => self.dice.below(5_000),
                _ => self.dice.below(60_000),
            };
            (*self.dice.pick(&DOOR), self.dice.bytes(len))
        };
        (0..n).map(|_| body()).collect()
    }

    /// Something happens.
    pub fn event(&mut self) -> Go<()> {
        self.clock += match self.kind {
            Kind::Long if self.dice.chance(3) => self.dice.between(HOUR, 60 * HOUR),
            Kind::Long => self.dice.between(SECOND, 200 * SECOND),
            _ => self.dice.between(1_000, 20 * SECOND),
        };
        if self.dice.chance(1) {
            self.clock -= self.dice.between(0, 2 * HOUR); // somebody sets the clock of the PC back
        }
        let long = self.kind == Kind::Long;
        let w = if long && self.dice.chance(80) {
            0
        } else {
            self.dice.below(self.worlds.len())
        };
        match self.dice.below(100) {
            _ if self.worlds[w].full => {
                // It is stopped for good. The owner can put it back, now or never.
                if self.dice.chance(25) {
                    let to = self.any_moment(w);
                    self.back(w, to, rec::BY_OWNER)?;
                    self.worlds[w].full = true;
                }
            }
            45..100 if long && self.dice.chance(85) => {
                self.worlds[w].run(&mut self.dice, self.kind, false);
                self.save(w, rec::WHY_TIMER, 0, Vec::new())?;
                self.thin(w)?;
            }
            0..45 => {
                self.worlds[w].step += 1;
                let step = self.worlds[w].step;
                self.worlds[w].run(&mut self.dice, self.kind, false);
                if self.dice.chance(25) {
                    let recs = self.chatter(3);
                    self.log(w as u8, recs)?;
                }
                let args = self.dice.bytes(50);
                let body = Put::new()
                    .u32(step)
                    .u8(w as u8)
                    .u8(1)
                    .str(&args)
                    .u32(0)
                    .u64(9);
                let mut with = vec![(rec::STEP, body.done())];
                if self.dice.chance(10) {
                    with.extend(self.chatter(2));
                }
                self.save(w, rec::WHY_STEP, step, with)?;
                self.thin(w)?;
            }
            45..68 => {
                self.worlds[w].run(&mut self.dice, self.kind, false);
                self.save(w, rec::WHY_TIMER, 0, Vec::new())?;
                self.thin(w)?;
            }
            68..82 => {
                let recs = self.chatter(4);
                let who = if self.dice.chance(60) && self.kind != Kind::Record {
                    FLOOR
                } else {
                    w as u8
                };
                self.log(who, recs)?;
            }
            _ => {
                if self.dice.chance(60) {
                    self.worlds[w].run(&mut self.dice, self.kind, false);
                }
                let by = *self
                    .dice
                    .pick(&[rec::BY_AGENT, rec::BY_OWNER, rec::BY_FLOOR]);
                let to = self.any_moment(w);
                self.back(w, to, by)?;
            }
        }
        Ok(())
    }

    /// Mostly a kept moment, sometimes one that is gone or was never there.
    fn any_moment(&mut self, w: usize) -> u32 {
        let world = &self.worlds[w];
        if self.dice.chance(6) {
            return self.dice.below(world.next as usize + 2) as u32;
        }
        let kept: Vec<u32> = world.shots.keys().copied().collect();
        *self.dice.pick(&kept)
    }

    /// Runs until the power fails.
    pub fn until_cut(&mut self) -> Go<()> {
        // About as many writes as a save of this world takes.
        let whole = self
            .worlds
            .iter()
            .map(|w| w.memory.image.pages as usize)
            .max();
        let guess = whole.unwrap_or(1).min(400) + 12;
        let fuse = |dice: &mut Dice| match dice.chance(65) {
            true => dice.below(14) as u64,
            false => dice.below(guess) as u64,
        };
        if self.dice.chance(12) {
            self.disk.change().fuse = Some(self.dice.below(8) as u64); // already at the start
        }
        self.start()?;
        let events = match self.kind {
            Kind::Long => self.dice.between(50, 300),
            Kind::Record => self.dice.between(5, 60),
            _ => self.dice.between(0, 10),
        };
        let at = self.dice.chance(80).then(|| self.dice.between(0, events));
        for i in 0..events {
            if at == Some(i) {
                self.disk.change().fuse = Some(fuse(&mut self.dice));
            }
            self.event()?;
            if self.dice.chance(4) && self.disk.get().fuse.is_none() {
                self.start()?; // somebody switches the PC off and on, and all is well
            }
        }
        Ok(())
    }

    /// One whole run with so many power cuts.
    pub fn run(&mut self, cuts: u64) -> Result<(), Fault> {
        while self.count.cuts < cuts {
            match self.until_cut() {
                Ok(()) | Err(Stop::Cut) => self.power_cut(),
                Err(Stop::End) => break,
                Err(Stop::Fault(fault)) => return Err(fault),
            }
        }
        // The last start shows whether the last cut was survived.
        self.disk.change().restart();
        match self.start() {
            Ok(()) | Err(Stop::End) => Ok(()),
            Err(Stop::Cut) => fault("works", "Io from a disk that is well"),
            Err(Stop::Fault(fault)) => Err(fault),
        }
    }
}

/// How many blocks these moments have together.
fn used<'a>(shots: impl Iterator<Item = &'a Shot>) -> u64 {
    let blocks: HashSet<u64> = shots.flat_map(|shot| shot.blocks.iter().copied()).collect();
    blocks.len() as u64
}

impl World {
    fn new(pages: u32) -> World {
        World {
            memory: Memory::new(pages),
            regs: vec![0; 672],
            changed: false,
            full: false,
            shots: BTreeMap::new(),
            present: 0,
            next: 0,
            step: 0,
        }
    }

    /// The world runs for a while and writes some pages.
    pub fn run(&mut self, dice: &mut Dice, kind: Kind, first: bool) {
        let pages = self.memory.image.pages;
        let page = |dice: &mut Dice| dice.below(pages as usize) as u32;
        let few = pages.min(3_000) as u64;
        let much = if kind == Kind::Tight { 45 } else { 8 };
        let n = match dice.below(100) {
            _ if first => dice.between(few / 2, few),
            0..5 => 0,
            p if p < 5 + much => few,
            p if p < 10 + 2 * much => dice.between(1, few),
            _ => dice.between(1, few.min(8)),
        };
        let mut at = page(dice);
        for _ in 0..n {
            at = if dice.chance(80) {
                (at + 1) % pages
            } else {
                page(dice)
            };
            let old = self.memory.image.get(at);
            let number = match dice.below(100) {
                0..75 => dice.next() | 1,
                75..85 => 0,
                85..92 => old, // written, but with the same bytes
                _ => self.memory.image.get(page(dice)),
            };
            self.memory.store(at, number);
        }
        if dice.chance(3) {
            // Root can write anything into its own page 0.
            self.memory.image.own.copy_from_slice(&dice.bytes(12));
            self.memory.store(0, dice.next());
        }
        let len = if dice.chance(95) { 672 } else { 5_000 };
        self.regs = dice.bytes(len);
        self.changed = true;
    }
}
