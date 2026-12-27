//! What the door knows from the record (contract, 9.2). At the start it gets
//! every record of the disk once, from number 1 on. Later it takes its own
//! records the same way when they are written. So after a start it knows what
//! it knew before (tests/record.rs).

use super::sends::{Asked, ON_ITS_WAY, Sent, State, first_line, title};
use super::ways::{self, Stage, What};
use super::{BREAKS_MOST, Door, describe, tell};
use crate::places::Place;
use abi::kinds::{say, tool};
use abi::rec::{self, KEPT_NOTHING, OF_READ, OF_SEND};
use alloc::collections::{BTreeMap, BTreeSet, VecDeque};
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use histfmt::{Get, Rec};
use sha2::{Digest, Sha256};

/// What the list of steps keeps for each world.
const LIST_MOST: usize = 1_000;
/// Moments that the door remembers. A record of 64 MB has room for no more.
const MOMENTS_MOST: usize = 16_384;

pub(super) struct Moment {
    /// The number of its record.
    no: u64,
    parent: u32,
    why: u8,
    /// The step whose end it is; 0 = none.
    step: u32,
    pub time: u64,
}

/// How a step stands that has not ended.
pub(super) const RUNS: &str = "running";

/// One line of the list of steps. A line without a step says that the world
/// broke or was put back.
pub(super) struct Line {
    /// The number of its record, 0 = none.
    pub no: u64,
    pub step: u32,
    pub moment: Option<u32>,
    pub how: String,
    pub what: Vec<u8>,
}

/// One read, for the owner's list of what came in.
pub(super) struct Read {
    pub no: u64,
    number: u32,
    pub world: u8,
    pub place: u8,
    title: Vec<u8>,
    how: String,
}

/// What the record says about a world.
#[derive(Default)]
pub(super) struct Known {
    /// The number of the newest step.
    pub step: u32,
    /// The present moment (9.5, point 3).
    pub moment: u32,
    /// Where a break goes back to. Older than `moment` only if the world was
    /// Broken when that one was saved.
    pub good: u32,
    pub moments: BTreeMap<u32, Moment>,
    /// The last exception, and how many there were since a step was finished.
    pub broke: String,
    pub breaks: u8,
    /// Moment `moment` was damaged at the last start, so the world went back to an older one.
    pub damaged: Option<u32>,
    /// The world was put back, by whom and to which moment, and the agent has
    /// not heard of it (10.7). Last the record of the oldest moment that the
    /// world has gone back to since the agent has heard something.
    pub news: Option<(u8, u32, u64)>,
    /// Each put-back: the number of its record, and that of the moment (10.6).
    pub backs: Vec<(u64, u64)>,
    /// The newest step whose command has asked for something.
    pub asked: u32,
    /// The steps that were stopped half way (10.6), and the last one that was
    /// refused because too many requests waited.
    pub halfway: BTreeSet<u32>,
    pub refused: Option<u32>,
    /// The newest lines, the oldest one first.
    pub list: VecDeque<Line>,
}

impl Door {
    /// A body that does not fit its kind changes nothing: its sum was right,
    /// so somebody has made this disk by hand.
    pub(super) fn learn(&mut self, r: &Rec) {
        let _ = self.read(r);
    }

    fn read(&mut self, r: &Rec) -> Option<()> {
        let mut get = Get(&r.body);
        match r.kind {
            rec::BOOT => {
                get.raw(8 + 32)?;
                (self.older, self.went, self.boot) = (get.u8()?, false, r.no);
                // For each world that history could load, a BACK by 4 follows (section 4).
                let stopped = Some(say::DAMAGED);
                self.worlds
                    .iter_mut()
                    .for_each(|world| world.stopped = stopped);
            }
            rec::GO => self.went = true,
            rec::STOP => self.went = false,
            rec::MOMENT => {
                let world = self.worlds.get_mut(get.u8()? as usize)?;
                let (moment, parent) = (get.u32()?, get.u32()?);
                let (why, step, time, no) = (get.u8()?, get.u32()?, r.time, r.no);
                world.known.add_moment(
                    moment,
                    Moment {
                        no,
                        parent,
                        why,
                        step,
                        time,
                    },
                );
            }
            rec::BACK => {
                let world = self.worlds.get_mut(get.u8()? as usize)?;
                let (to, kept_as, by) = (get.u32()?, get.u32()?, get.u8()?);
                world.known.back(r.no, to, kept_as, by, get.str()?);
                world.stopped = None;
                // The broken build `bad_label` puts the label back with the world (T16).
                if cfg!(feature = "bad_label") {
                    self.label = Default::default();
                }
            }
            rec::STEP => {
                let number = get.u32()?;
                let known = &mut self.worlds.get_mut(get.u8()? as usize)?.known;
                let (tool, args, exit) = (get.u8()?, get.str()?, get.u32()? as i32);
                known.step = known.step.max(number);
                // With a DONE it is in the group of its moment. Of tool 0 only the number is known.
                let ended = exit > rec::EXIT_NO_ANSWER && tool != 0;
                known.breaks = if ended { 0 } else { known.breaks };
                // Before such a step its agent has got the news, or its error was the news (10.7).
                if matches!(tool, tool::RUN | tool::WRITE) || exit == rec::EXIT_UNDONE && tool != 0
                {
                    known.news = None;
                }
                if let (tool::JOB, [job @ .., 1]) = (tool, args) {
                    // The agent has stopped that command (10.6).
                    known.halfway.insert(Get(job).u32()?);
                }
                let what = match describe(tool, args) {
                    Some((what, _)) => what,
                    None if tool == 0 => {
                        Vec::from("not known: the PC went off while this step ran")
                    }
                    None => Vec::new(),
                };
                let moment = ended.then_some(known.moment);
                known.ends(r.no, number, moment, &tell::how(tool, exit), what);
            }
            rec::BROKE => {
                let known = &mut self.worlds.get_mut(get.u8()? as usize)?.known;
                let (vector, _error) = (get.u32()?, get.u64()?);
                let (addr, rip, times) = (get.u64()?, get.u64()?, get.u8()?);
                known.broke = format!("exception {vector} at {rip:#x}, address {addr:#x}");
                known.breaks = times;
                let mut what = known.broke.clone();
                if times >= BREAKS_MOST {
                    what += &format!(". {times} breaks: it stays stopped");
                }
                known.add_line(r.no, 0, None, "broke", what.into_bytes());
            }
            // THIN too: its moments are gone, but which steps came before the
            // others is still to be seen in them.
            _ => return self.read_way(r),
        }
        Some(())
    }

    /// The records about what leaves and comes in.
    fn read_way(&mut self, r: &Rec) -> Option<()> {
        let mut get = Get(&r.body);
        match r.kind {
            rec::RULE => {
                let place = Place::read(&r.body)?;
                self.places.insert(place.number, place);
            }
            rec::KEY => {
                let place = self.places.get_mut(&get.u8()?)?;
                place.sealed = Some(get.str()?.to_vec());
            }
            rec::CLEAR => self.label = Default::default(),
            rec::READ => {
                let (number, world, place) = (get.u32()?, get.u8()?, get.u8()?);
                let title = title(get.str()?);
                self.reads = self.reads.max(number);
                self.open_reads.insert(number, (world, place));
                self.has_come(world, place);
                let (no, how) = (r.no, String::from("on its way"));
                self.came_in.push_back(Read {
                    no,
                    number,
                    world,
                    place,
                    title,
                    how,
                });
                if self.came_in.len() > LIST_MOST {
                    self.came_in.pop_front();
                }
            }
            rec::ASK => {
                let (number, world, place) = (get.u32()?, get.u8()?, get.u8()?);
                let (step, verdict, other) = (get.u32()?, get.u8()?, get.u32()?);
                let (why, amount) = (get.str()?, get.u64()?);
                let (once, request) = (get.str()?, get.str()?);
                let known = &mut self.worlds.get_mut(world as usize)?.known;
                known.asked = known.asked.max(step);
                if step > 0 && matches!(verdict, rec::VERDICT_HOLD | rec::VERDICT_REFUSED) {
                    known.halfway.insert(step);
                }
                let no = r.no;
                let ask = Asked {
                    no,
                    world,
                    step,
                    verdict,
                };
                if number > 0 {
                    let mut send = Sent::new(world, place, request);
                    if verdict == rec::VERDICT_GO {
                        (send.state, send.went) = (State::LetGo, Some(r.time));
                    }
                    (send.amount, send.repeats) = (amount, other);
                    send.once = String::from_utf8_lossy(once).into_owned();
                    send.why = String::from_utf8_lossy(why).into_owned();
                    send.asks.push(ask);
                    self.sends.insert(number, send);
                } else if other > 0 {
                    self.sends.get_mut(&other)?.asks.push(ask);
                    // The broken build `bad_label_old` forgets that an old answer is read, too (T16).
                    if verdict == rec::VERDICT_ANSWERED && !cfg!(feature = "bad_label_old") {
                        self.has_come(world, place);
                    }
                } else {
                    known.refused = Some(step);
                }
            }
            rec::DECIDE => {
                let send = self.sends.get_mut(&get.u32()?)?;
                let what = get.u8()?;
                send.shown = None;
                let repeats = send.repeats;
                match what {
                    rec::RELEASE => (send.state, send.went) = (State::LetGo, Some(r.time)),
                    rec::DROP => send.state = State::Dropped,
                    _ => send.state = State::Withdrawn,
                }
                if what != rec::RELEASE {
                    send.request = Vec::new();
                }
                // Now the unclear send that it repeats is settled (10.2). The broken
                // build `bad_drop` thinks so after a drop, too (T13).
                if what == rec::RELEASE || cfg!(feature = "bad_drop") {
                    self.sends.get_mut(&repeats)?.settled = true;
                }
            }
            rec::SENDING => {
                let send = self.sends.get_mut(&get.u32()?)?;
                (send.state, send.shown) = (State::Left, None);
                // The broken build `bad_retry` keeps it to send it again after a start (T13).
                if !cfg!(feature = "bad_retry") {
                    send.request = Vec::new();
                }
                let (world, place) = (send.world, send.place);
                self.has_come(world, place);
            }
            rec::ANSWER => {
                let (of, number, result, bytes) = (get.u8()?, get.u32()?, get.u8()?, get.u64()?);
                get.raw(32)?;
                let kept = get.str()?;
                let (world, place) = if of == OF_READ {
                    let mut all = self.came_in.iter_mut().rev();
                    if let Some(read) = all.find(|read| read.number == number) {
                        read.how = match result {
                            rec::COMPLETE => format!("{bytes} bytes"),
                            rec::NEVER_LEFT => String::from("never left"),
                            _ => format!("closed after {bytes} bytes"),
                        };
                    }
                    self.open_reads.remove(&number)?
                } else {
                    let send = self.sends.get_mut(&number)?;
                    send.state = match result {
                        rec::COMPLETE => State::Complete,
                        rec::NEVER_LEFT => State::NeverLeft,
                        _ => State::Unclear,
                    };
                    (send.answer, send.shown, send.request) = (r.no, None, Vec::new());
                    (send.first, send.why) = (first_line(kept), String::new());
                    send.bytes = bytes;
                    if result != rec::COMPLETE {
                        // Whoever waited for it has a reason to run its command again (10.6).
                        for ask in send.asks.iter().filter(|ask| ask.step > 0) {
                            let known = &mut self.worlds.get_mut(ask.world as usize)?.known;
                            if ask.no > known.backs.last().map_or(0, |back| back.0) {
                                known.halfway.insert(ask.step);
                            }
                        }
                    }
                    (send.world, send.place)
                };
                self.has_come(world, place);
            }
            rec::SHOWN => {
                let send = self.sends.get_mut(&get.u32()?)?;
                let step = get.u32()?;
                if step > 0 {
                    send.shown = Some((r.no, step));
                }
                let (world, place, answer) = (send.world, send.place, send.answer);
                if answer != 0 {
                    self.has_come(world, place);
                }
            }
            _ => {}
        }
        Some(())
    }

    /// The label (10.7): this world has read from this place.
    fn has_come(&mut self, world: u8, place: u8) {
        if let Some(label) = self.label.get_mut(world as usize) {
            *label |= 1u64.checked_shl(place as u32).unwrap_or(0);
        }
    }

    /// History has written a LOG, its first record with the number `first`.
    /// None: it found no room, so nothing that needs it may happen.
    pub(super) fn written(&mut self, id: u32, first: Option<u64>) {
        // The real number, or 0.
        let fix = |no: &mut u64| {
            let mine = *no >= ON_ITS_WAY && (*no >> 16) as u32 == id;
            if mine {
                *no = first.map_or(0, |first| first + (*no & 0xFFFF));
            }
            mine && first.is_none()
        };
        for send in self.sends.values_mut() {
            for (i, ask) in send.asks.iter_mut().enumerate() {
                if fix(&mut ask.no) && i == 0 {
                    (send.state, send.request) = (State::NeverLeft, Vec::new());
                }
            }
            if let Some((no, _)) = &mut send.shown {
                fix(no);
            }
            // "An answer that finds no room counts as unclear" (9.6).
            if fix(&mut send.answer) {
                send.state = State::Unclear;
            }
        }
        let why = "there is no room in the record";
        for x in &mut self.exchanges {
            if fix(&mut x.no) {
                let has_left = x.stage == Stage::Over;
                let send = self.sends.get_mut(&x.number);
                if let Some(send) = send.filter(|_| x.of == OF_SEND && !has_left) {
                    send.state = State::NeverLeft;
                }
                x.result = match has_left {
                    true => rec::UNCLEAR,
                    false => rec::NEVER_LEFT,
                };
                (x.stage, x.why) = (Stage::Over, String::from(why));
            }
        }
        for tell in &mut self.tells {
            if fix(&mut tell.after) {
                tell.what = What::Refused((3, 0, String::from(why)));
            }
        }
        for read in &mut self.came_in {
            fix(&mut read.no);
        }
        for world in &mut self.worlds {
            for line in &mut world.known.list {
                fix(&mut line.no);
            }
        }
    }

    /// At the start: what was on its way when the PC went off has an unclear
    /// end, and what was only let go has never left (10.5).
    pub(super) fn close_what_was_open(&mut self) {
        let mut open = Vec::new();
        for (number, (world, _)) in &self.open_reads {
            open.push((*world, OF_READ, *number, rec::UNCLEAR));
        }
        for (number, send) in &self.sends {
            match send.state {
                State::Left => open.push((send.world, OF_SEND, *number, rec::UNCLEAR)),
                State::LetGo => open.push((send.world, OF_SEND, *number, rec::NEVER_LEFT)),
                _ => {}
            }
        }
        for (world, of, number, result) in open {
            // The broken build `bad_retry` sends it again (T13).
            if cfg!(feature = "bad_retry") && (of, result) == (OF_SEND, rec::UNCLEAR) {
                self.leaves(number, 0, rec::STEP_OF_TOOL, None);
                continue;
            }
            let body = ways::answer(of, number, result, 0, Sha256::new(), b"");
            self.log(world, rec::ANSWER, body);
        }
    }

    /// A MOMENT that history has just written. It comes from the present one.
    pub(super) fn learn_moment(&mut self, w: usize, moment: u32, no: u64, why: u8, step: u32) {
        let parent = self.worlds[w].known.moment;
        let body = histfmt::Put::new().u8(w as u8).u32(moment).u32(parent);
        self.is_new(no, rec::MOMENT, body.u8(why).u32(step).done());
    }
}

impl Known {
    fn add_moment(&mut self, moment: u32, about: Moment) {
        (self.moment, self.good) = (moment, moment);
        self.moments.insert(moment, about);
        while self.moments.len() > MOMENTS_MOST {
            // Moment 0 stays: history keeps it too.
            let Some(oldest) = self.moments.keys().copied().find(|number| *number != 0) else {
                return;
            };
            self.moments.remove(&oldest);
        }
    }

    fn back(&mut self, no: u64, to: u32, kept_as: u32, by: u8, note: &[u8]) {
        let at = self.moments.get(&to).map_or(0, |moment| moment.no);
        self.backs.push((no, at));
        let before = self.moment;
        (self.moment, self.good) = (to, to);
        if by == rec::BY_AGENT || by == rec::BY_OWNER {
            self.breaks = 0;
        }
        let mut what = match kept_as {
            KEPT_NOTHING => String::new(),
            kept => format!("(before: moment {kept}) "),
        };
        let how = match by {
            rec::BY_AGENT => "back",
            rec::BY_OWNER => "by the owner",
            rec::BY_FLOOR => "put back",
            _ => "start",
        };
        if by == rec::BY_START {
            self.damaged = (to != before).then_some(before);
            if to != before {
                what += &format!("moment {before} is damaged");
            }
        }
        let since = self.news.map_or(at, |news| news.2.min(at));
        self.news = (self.step > 0).then_some((by, to, since));
        let what = [what.as_bytes(), note].concat();
        self.add_line(no, 0, Some(to), how, what);
    }

    /// The steps that are part of a moment.
    fn steps_of(&self, moment: u32) -> BTreeSet<u32> {
        let mut steps = BTreeSet::new();
        let mut next = Some(moment);
        while let Some((number, at)) = next.and_then(|moment| self.moments.get_key_value(&moment)) {
            steps.insert(at.step);
            // Whatever a record says, this goes down and ends. The parent of 0 is 0.
            next = Some(at.parent).filter(|parent| parent < number);
        }
        steps.remove(&0);
        steps
    }

    /// The steps that going back to a moment takes away.
    pub fn undone(&self, to: u32) -> BTreeSet<u32> {
        let (now, then) = (self.steps_of(self.moment), self.steps_of(to));
        now.difference(&then).copied().collect()
    }

    /// The newest step that has ended in the present state.
    pub fn last_done(&self) -> Option<&Line> {
        let step = self.steps_of(self.moment).pop_last()?;
        self.list.iter().find(|line| line.step == step)
    }

    /// Why there is this moment, and the step whose end it is. 0: not known.
    pub fn about(&self, moment: u32) -> (u8, u32) {
        let moment = self.moments.get(&moment);
        moment.map_or((0, 0), |at| (at.why, at.step))
    }

    /// A step gets its number.
    pub fn begins(&mut self, step: u32, what: Vec<u8>) {
        self.step = step;
        self.add_line(0, step, None, RUNS, what);
    }

    fn add_line(&mut self, no: u64, step: u32, moment: Option<u32>, how: &str, mut what: Vec<u8>) {
        what.truncate(200);
        let how = String::from(how);
        self.list.push_back(Line {
            no,
            step,
            moment,
            how,
            what,
        });
        if self.list.len() > LIST_MOST {
            self.list.pop_front();
        }
    }

    /// How a step ended. Its line moves to the end of the list: that is where
    /// its record stands, so the list is the same after a start.
    pub fn ends(&mut self, no: u64, step: u32, moment: Option<u32>, how: &str, what: Vec<u8>) {
        self.list.retain(|line| line.step != step);
        self.add_line(no, step, moment, how, what);
    }
}

impl Read {
    pub fn shown(&self, name: &str) -> Vec<u8> {
        let (number, how) = (self.number, &self.how);
        let start = format!("read {number:<6} {name:<12} {how:>22}  ").into_bytes();
        [&start[..], &self.title].concat()
    }
}
