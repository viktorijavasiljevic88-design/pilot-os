//! The answers to `status`, `steps` and a finished step (contract, 12.2), and
//! what the owner reads: the strip and the list of steps (13.1).

use super::learn::{Known, Line};
use super::{BREAKS_MOST, Door, SECOND, Step};
use abi::kinds::{say, screen, tool};
use abi::{LOOK_BROKEN, LOOK_PAUSED, W_SCREEN, rec};
use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use rt::Put;

/// How many lines of the list of steps fit on the screen (rows 2 to 46).
const PAGE_LINES: usize = 45;
/// The most lines that `steps` gives (12.1).
const STEPS_MOST: usize = 50;
/// From so many percent on the strip says how full the record is (9.6).
const WARN_AT: u8 = 70;

/// How a step ended, for the list, from the `exit` of its record (9.2).
pub(super) fn how(tool: u8, exit: i32) -> String {
    String::from(match exit {
        rec::EXIT_FAILED => "failed",
        rec::EXIT_JOB => "runs on",
        rec::EXIT_NO_ANSWER => "no answer",
        rec::EXIT_UNDONE => "undone",
        _ if matches!(tool, tool::READ | tool::WRITE) => "done",
        exit => return format!("exit {exit}"),
    })
}

impl Door {
    /// The answer to a finished step (12.2).
    pub(super) fn result(&mut self, step: &Step, moment: u32) {
        let Some(done) = &step.done else {
            return;
        };
        let (what, facts) = match done.ok {
            false => (say::FAILED, vec![step.tool as u64]),
            true => {
                let mut args = histfmt::Get(&step.args);
                // The step that ran the command, or the first byte that `read` wants.
                let of = match step.tool {
                    tool::RUN => step.number as u64,
                    tool::JOB => args.u32().unwrap_or(0) as u64,
                    _ => args.str().and_then(|_| args.u64()).unwrap_or(0),
                };
                let took = self.now.0.saturating_sub(step.began + step.stopped);
                let (exit, job) = (done.exit as i64 as u64, done.job as u64);
                let tool = step.tool as u64;
                (
                    say::RESULT,
                    vec![tool, of, took, step.stopped, exit, job, done.len],
                )
            }
        };
        self.to
            .reply(step.from, moment, what, &facts, &[&step.what, &done.text]);
    }

    /// Why nothing can run in this world: the number of the reason, the world
    /// and the count of breaks, and what is known about it.
    pub(super) fn stopped(&self, w: usize) -> Option<([u64; 3], Vec<u8>)> {
        let world = &self.worlds[w];
        let (why, text) = match &self.lost {
            Some(text) => (say::LOST, text),
            None => (world.stopped?, &world.known.broke),
        };
        let facts = [why as u64, w as u64, BREAKS_MOST as u64];
        Some((facts, Vec::from(text.as_bytes())))
    }

    pub(super) fn status(&mut self, w: usize, from: Option<u32>) {
        let (world, known) = (&self.worlds[w], &self.worlds[w].known);
        let stopped = self.stopped(w);
        let state = match world.look {
            _ if world.broken.is_some() => say::BROKEN,
            _ if stopped.is_some() => say::STOPPED,
            LOOK_BROKEN => say::BROKEN,
            LOOK_PAUSED => say::PAUSED,
            _ if !world.ready => say::STARTING,
            _ => say::RUNNING,
        };
        let ([why, _, breaks], text) = stopped.unwrap_or_default();
        let saved = known.moments.get(&known.moment).map_or(0, |at| at.time);
        let age = self.now.1.saturating_sub(saved) / SECOND; // in whole seconds
        let (mut step, mut ran, mut what): (_, _, &[u8]) = (0, 0, b"");
        if let Some(doing) = &world.doing {
            let since = doing.began + doing.stopped;
            (step, ran, what) = (doing.number, self.now.0.saturating_sub(since), &doing.what);
        }
        let (moment, newest) = (known.moment as u64, known.step as u64);
        let (step, line) = (step as u64, world.line.len() as u64);
        let state = state as u64;
        let facts = vec![
            why, w as u64, breaks, state, moment, age, newest, step, ran, line,
        ];
        let (facts, moment) = (world.with_jobs(facts), known.moment);
        self.to
            .reply(from, moment, say::STATUS, &facts, &[&text, what]);
    }

    /// The most important thing that the strip has no field for (section 11).
    fn alert(&self) -> String {
        if let Some(text) = &self.lost {
            return text.clone();
        }
        let here = || self.worlds.iter().filter(|world| world.here);
        for world in here() {
            let text = match world.stopped {
                None => continue,
                Some(say::DAMAGED) => "IS DAMAGED",
                Some(say::NO_ROOM) => "IS STOPPED: ITS RECORD IS FULL",
                Some(say::BROKE) => "BROKE 3 TIMES: IT STAYS STOPPED",
                Some(_) => "IS STOPPED: IT CANNOT GO BACK",
            };
            return format!("WORLD {} {text}", world.number);
        }
        for world in here() {
            if let Some(bad) = world.known.damaged {
                let (number, now) = (world.number, world.known.moment);
                return format!("WORLD {number} IS AT {now}: MOMENT {bad} IS DAMAGED");
            }
        }
        for (part, full) in self.full.iter().enumerate().rev() {
            match part {
                _ if *full < WARN_AT => {}
                2 => return format!("THE LAST PART OF THE RECORD IS {full}% FULL"),
                w => return format!("WORLD {w} HAS USED {full}% OF ITS RECORD"),
            }
        }
        String::new()
    }

    /// Sends STRIP and PAGE to the screen if they say something new.
    pub(super) fn show(&mut self) {
        let here = self.worlds.iter().rposition(|world| world.here);
        let worlds = &self.worlds[..here.map_or(0, |last| last + 1)];
        let mut m = Put::new(screen::STRIP, 0)
            .u64(self.starts)
            .u8(self.older)
            .u64(self.to.code.0)
            .raw(&self.to.code.1)
            .u16(0) // waiting: no send can wait
            .u16(worlds.len() as u16);
        for world in worlds {
            let known = &world.known;
            let time = known.moments.get(&known.moment).map_or(0, |at| at.time);
            m = m.u8(world.look as u8).u32(known.step);
            m = m.u32(known.moment).u64(time);
        }
        let strip = m.str(b"").str(self.alert().as_bytes()).done();
        if strip != self.strip {
            self.strip = strip.clone();
            let (wire, m) = (W_SCREEN, strip);
            self.to.out.push(super::Out::Msg { wire, m });
        }
        if let Some(first) = self.shows {
            let page = self.steps_page(first);
            if page != self.page {
                self.page = page.clone();
                let (wire, m) = (W_SCREEN, page);
                self.to.out.push(super::Out::Msg { wire, m });
            }
        }
    }

    /// PAGE of view 1. The newest line comes first, so line 0 is always the newest.
    fn steps_page(&self, first: u32) -> Vec<u8> {
        let mut lines = Vec::new();
        let mut total = 0u32;
        for world in &self.worlds {
            let (lost, list) = (world.known.lost, &world.known.list);
            total = total.saturating_add(lost).saturating_add(list.len() as u32);
            lines.extend(list.iter().rev().map(|line| (world.number, line)));
        }
        let shown = lines.into_iter().skip(first as usize).take(PAGE_LINES);
        let shown: Vec<_> = shown.collect();
        let m = Put::new(screen::PAGE, 0).u8(1).u32(first).u32(total);
        let m = m.u16(shown.len() as u16);
        let one = |m: Put, (world, line): &(u8, &Line)| {
            let key = line.moment.unwrap_or(u32::MAX);
            m.u8(*world).u32(key).str(&line.shown())
        };
        shown.iter().fold(m, one).done()
    }
}

impl Known {
    /// The answer to the tool `steps`: from the oldest line to the newest.
    pub fn steps(&self, from: u32, count: usize) -> Vec<Vec<u8>> {
        let count = count.min(STEPS_MOST);
        let first = match from {
            0 => self.list.len().saturating_sub(count),
            // Lines without a step (breaks, put-backs) stand between the steps.
            _ => {
                let first = self.list.iter().position(|line| line.step >= from);
                first.unwrap_or(self.list.len())
            }
        };
        let lines = self.list.iter().skip(first).take(count);
        lines.map(Line::shown).collect()
    }
}

impl Line {
    /// Fixed columns, so that the owner can read the list from top to bottom.
    fn shown(&self) -> Vec<u8> {
        let step = match self.step {
            0 => String::from("-"),
            step => format!("step {step}"),
        };
        let moment = match self.moment {
            None => String::from("-"),
            Some(moment) => format!("moment {moment}"),
        };
        let mut line = format!("{step:<10} {moment:<12} {:<14} ", self.how).into_bytes();
        line.extend_from_slice(&self.what);
        line
    }
}
