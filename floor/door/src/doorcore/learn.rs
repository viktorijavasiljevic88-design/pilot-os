//! What the door knows from the record (contract, 9.2). At the start it gets
//! every record of the disk once, from number 1 on. Later it takes its own
//! records the same way when they are written. So after a start it knows what
//! it knew before (tests/record.rs).

use super::{BREAKS_MOST, Door, Stopped, describe, tell};
use crate::text::one_line;
use abi::rec::{self, KEPT_NOTHING};
use alloc::collections::{BTreeMap, BTreeSet, VecDeque};
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use histfmt::{Get, Rec};

/// What the list of steps keeps for each world.
const LIST_MOST: usize = 1_000;
/// Moments that the door remembers. A record of 64 MB has room for no more.
const MOMENTS_MOST: usize = 16_384;

pub(super) struct Moment {
    parent: u32,
    why: u8,
    /// The step whose end it is; 0 = none.
    step: u32,
    pub time: u64,
}

/// One line of the list of steps.
pub(super) struct Line {
    pub step: u32,
    pub moment: Option<u32>,
    pub how: String,
    pub what: Vec<u8>,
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
    /// The world was put back, and the agent has not heard of it (10.7).
    pub news: Option<String>,
    pub list: VecDeque<Line>,
    /// How many lines the list has lost at its start.
    pub lost: u32,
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
                (self.older, self.went) = (get.u8()?, false);
                // For each world that history could load, a BACK by 4 follows (section 4).
                let stopped = Some(Stopped::Damaged);
                self.worlds
                    .iter_mut()
                    .for_each(|world| world.stopped = stopped);
            }
            rec::GO => self.went = true,
            rec::STOP => self.went = false,
            rec::MOMENT => {
                let world = self.worlds.get_mut(get.u8()? as usize)?;
                let (moment, parent) = (get.u32()?, get.u32()?);
                let (why, step, time) = (get.u8()?, get.u32()?, r.time);
                world.known.add_moment(
                    moment,
                    Moment {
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
                world.known.back(to, kept_as, by, get.str()?);
                world.stopped = None;
            }
            rec::STEP => {
                let number = get.u32()?;
                let known = &mut self.worlds.get_mut(get.u8()? as usize)?.known;
                let (tool, args, exit) = (get.u8()?, get.str()?, get.u32()? as i32);
                known.step = known.step.max(number);
                // With a DONE it is in the group of its moment. Of tool 0 only the number is known.
                let ended = exit > rec::EXIT_NO_ANSWER && tool != 0;
                known.breaks = if ended { 0 } else { known.breaks };
                let what = match describe(tool, args) {
                    Some((what, _)) => what,
                    None if tool == 0 => {
                        Vec::from("not known: the PC went off while this step ran")
                    }
                    None => Vec::new(),
                };
                let moment = ended.then_some(known.moment);
                known.ends(number, moment, &tell::how(tool, exit), what);
            }
            rec::BROKE => {
                let known = &mut self.worlds.get_mut(get.u8()? as usize)?.known;
                let (vector, _error) = (get.u32()?, get.u64()?);
                let (addr, rip, times) = (get.u64()?, get.u64()?, get.u8()?);
                known.broke = format!("exception {vector} at {rip:#x}, address {addr:#x}");
                known.breaks = times;
                let stays = match times >= BREAKS_MOST {
                    true => format!(". {times} breaks: it stays stopped"),
                    false => String::new(),
                };
                let what = format!("{}{stays}", known.broke);
                known.add_line(0, None, "broke", what.into_bytes());
            }
            // THIN too: its moments are gone, but which steps came before the
            // others is still to be seen in them.
            _ => {}
        }
        Some(())
    }

    /// A MOMENT that history has just written. It comes from the present one.
    pub(super) fn learn_moment(&mut self, w: usize, moment: u32, why: u8, step: u32) {
        let (parent, time) = (self.worlds[w].known.moment, self.now.1);
        let about = Moment {
            parent,
            why,
            step,
            time,
        };
        self.worlds[w].known.add_moment(moment, about);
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

    fn back(&mut self, to: u32, kept_as: u32, by: u8, note: &[u8]) {
        let before = self.moment;
        (self.moment, self.good) = (to, to);
        if by == rec::BY_AGENT || by == rec::BY_OWNER {
            self.breaks = 0;
        }
        let mut what = match kept_as {
            KEPT_NOTHING => String::new(),
            kept => format!("(before: moment {kept}) "),
        };
        what += &one_line(note);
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
        self.news = (self.step > 0).then(|| self.put_back(by));
        self.add_line(0, Some(to), how, what.into_bytes());
    }

    /// Who has put this world back, and to which moment.
    pub fn put_back(&self, by: u8) -> String {
        let who = match by {
            rec::BY_AGENT => String::from("back put the whole world back"),
            rec::BY_OWNER => String::from("the owner put the whole world back"),
            rec::BY_FLOOR => format!("the world broke ({}) and was put back", self.broke),
            _ => String::from(
                "Pilot OS was started again, and the world went on from its last moment on the disk: it was put back",
            ),
        };
        format!("{who} to moment {}", self.moment)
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

    /// What a moment is, for a sentence.
    pub fn about(&self, moment: u32) -> String {
        String::from(match self.moments.get(&moment) {
            _ if moment == 0 => " (the start)",
            Some(at) if at.step != 0 => return format!(" (end of step {})", at.step),
            Some(at) if at.why == rec::WHY_BACK => " (kept before a put-back)",
            Some(_) => " (saved while it ran)",
            None => "",
        })
    }

    /// A step gets its number.
    pub fn begins(&mut self, step: u32, what: Vec<u8>) {
        self.step = step;
        self.add_line(step, None, "running", what);
    }

    fn add_line(&mut self, step: u32, moment: Option<u32>, how: &str, mut what: Vec<u8>) {
        what.truncate(200);
        let how = String::from(how);
        self.list.push_back(Line {
            step,
            moment,
            how,
            what,
        });
        if self.list.len() > LIST_MOST {
            self.list.pop_front();
            self.lost = self.lost.saturating_add(1);
        }
    }

    /// How a step ended. Its line moves to the end of the list: that is where
    /// its record stands, so the list is the same after a start.
    pub fn ends(&mut self, step: u32, moment: Option<u32>, how: &str, what: Vec<u8>) {
        self.list.retain(|line| line.step != step);
        self.add_line(step, moment, how, what);
    }
}
