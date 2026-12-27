//! The facts for the agent (contract, section 11, the table of REPLY, and
//! 12.2): the answers to a finished step, `status`, `steps` and the tools for
//! sends. Their words are in `floor/port/src/words.rs`.

use super::learn::{Known, Line};
use super::sends::{Sent, State};
use super::ways::{Ear, Tell};
use super::{BREAKS_MOST, Door, SECOND, Say, Step};
use abi::kinds::{say, tool};
use abi::{LOOK_BROKEN, LOOK_PAUSED, rec};
use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

/// The most lines that `steps` gives, and the most sends that one answer names (12.1).
const LINES_MOST: usize = 50;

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
    /// The answer to a finished step (12.2), with what became of its sends (10.5).
    pub(super) fn result(&mut self, w: usize, step: &Step, moment: u32) {
        let Some(done) = &step.done else {
            return;
        };
        let mut args = histfmt::Get(&step.args);
        // The step that ran the command, or the first byte that `read` wants.
        let of = match step.tool {
            tool::RUN => step.number as u64,
            tool::JOB => args.u32().unwrap_or(0) as u64,
            _ => args.str().and_then(|_| args.u64()).unwrap_or(0),
        };
        let (what, tool) = (step.what.clone(), step.tool as u64);
        let mut texts = vec![what, done.text.clone()];
        if !done.ok {
            return self
                .to
                .reply(step.from, moment, say::FAILED, &[tool], &texts);
        }
        let (exit, job) = (done.exit as i64 as u64, done.job as u64);
        let took = self.clock().saturating_sub(step.began);
        let stopped = self.stopped_for - step.stopped;
        let mut facts = vec![tool, of, took, stopped, exit, job, done.len];
        if matches!(step.tool, tool::RUN | tool::JOB) {
            let events = self.worlds[w].events.remove(&(of as u32));
            for (what, number, place, why) in events.unwrap_or_default() {
                facts.extend([what as u64, number as u64]);
                texts.extend([place, why]);
            }
        }
        self.to
            .reply(step.from, moment, say::RESULT, &facts, &texts);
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

    pub(super) fn status(&mut self, w: usize, from: u32) {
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
            let ran_for = self.clock().saturating_sub(doing.began);
            (step, ran, what) = (doing.number, ran_for, &doing.what);
        }
        let (moment, newest) = (known.moment as u64, known.step as u64);
        let (step, line) = (step as u64, world.line.len() as u64);
        let mut say = Say::default();
        say.facts
            .extend([why, w as u64, breaks, state as u64, moment, age]);
        // The places with their rules, and what has happened there.
        let places = self.places.len() as u64;
        say.facts.extend([newest, step, ran, line, places]);
        say.texts.extend([text, what.to_vec()]);
        for place in self.places.values() {
            let read = self.has_read(w) >> place.number & 1;
            let (key, total) = (place.sealed.is_some() as u64, self.total(place.number, w));
            say.facts.extend([key, read, total]);
            say.texts.push(place.body.clone());
        }
        let open = |send: &Sent| send.state == State::Waits || send.is_unclear();
        let open = self.numbers(|send| send.world as usize == w && open(send));
        self.list_sends(w, &open, &mut say);
        self.worlds[w].name_jobs(&mut say);
        let moment = self.worlds[w].known.moment;
        self.to
            .reply(from, moment, say::STATUS, &say.facts, &say.texts);
    }

    /// The numbers of the sends for which this is true.
    fn numbers(&self, which: impl Fn(&Sent) -> bool) -> Vec<u32> {
        let sends = self.sends.iter().filter(|(_, send)| which(send));
        sends.map(|(number, _)| *number).collect()
    }

    /// One send: five numbers and four texts.
    pub(super) fn about(&self, w: usize, number: u32, say: &mut Say) {
        let send = &self.sends[&number];
        let step = send.asks.first().map_or(0, |ask| ask.step);
        let numbers = [number, send.state as u32, step, send.repeats];
        say.facts.extend(numbers.map(u64::from));
        say.facts.push(send.amount);
        // Words from outside only as long as the label says that they were read (10.7).
        let read = self.has_read(w) >> send.place & 1 == 1;
        let first = if read { send.first.clone() } else { Vec::new() };
        let (name, why) = (self.name(send.place), send.why.as_bytes());
        let texts = [name.into(), send.title.clone(), first, why.into()];
        say.texts.extend(texts);
    }

    /// How many there are, and the newest of them.
    pub(super) fn list_sends(&self, w: usize, numbers: &[u32], say: &mut Say) {
        let shown = &numbers[numbers.len().saturating_sub(LINES_MOST)..];
        let (all, shown_here) = (numbers.len() as u64, shown.len() as u64);
        say.facts.extend([all, shown_here]);
        shown.iter().for_each(|number| self.about(w, *number, say));
    }

    /// `sent` without a number: the newest sends of this world.
    pub(super) fn sent(&mut self, w: usize, from: u32) {
        let (mine, mut say) = (self.numbers(|send| send.is_of(w)), Say::default());
        self.list_sends(w, &mine, &mut say);
        let moment = self.worlds[w].known.moment;
        self.to
            .reply(from, moment, say::SENDS, &say.facts, &say.texts);
    }

    /// The answer of `send`, `wait`, `withdraw` and `sent N`. `tell.texts`: the
    /// request if it is asked for (`say::IN_FULL`), and the answer from outside if there is one.
    pub(super) fn show_send(&mut self, tell: Tell, number: u32, how: u8) {
        let Ear::Agent(from, call, _) = tell.ear else {
            return;
        };
        let mut say = Say::default();
        say.facts.push(how as u64);
        say.texts.push(call);
        self.about(tell.by.world, number, &mut say);
        say.texts.extend(tell.texts);
        let moment = self.worlds[tell.by.world].known.moment;
        self.to
            .reply(from, moment, say::SEND, &say.facts, &say.texts);
    }
}

impl Known {
    /// The answer to the tool `steps`: from the oldest line to the newest.
    pub fn steps(&self, from: u32, count: usize) -> Vec<Vec<u8>> {
        let count = count.min(LINES_MOST);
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
    pub fn shown(&self) -> Vec<u8> {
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
