//! What the agent and the owner read: the answers to `status`, `steps` and a
//! finished step (contract, 12.2), the strip and the list of steps (13.1).

use super::learn::{Known, Line};
use super::{BREAKS_MOST, Door, PART_MOST, SECOND, Step, Stopped, TEXT_MOST};
use crate::text::{cut, four, one_line, output, seconds};
use abi::kinds::{screen, tool};
use abi::{LOOK_BROKEN, LOOK_PAUSED, W_SCREEN, rec};
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use rt::Put;

/// How many lines of the list of steps fit on the screen (rows 2 to 46).
const PAGE_LINES: usize = 45;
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

/// The answer to a finished step: did it work, and the text (12.2).
pub(super) fn result(step: &Step, now: u64) -> (bool, String) {
    let Some(done) = &step.done else {
        return (false, String::new());
    };
    let took = seconds(now.saturating_sub(step.began + step.stopped));
    let (len, job) = (done.len, done.job);
    if !done.ok {
        let next = match step.tool {
            tool::READ => "look at its folder with run, for example ls -la",
            tool::WRITE => "check the path and the text, then call write again",
            tool::JOB => "look at the numbers with steps",
            _ => "check \"dir\", or look around with another run",
        };
        let why = one_line(&done.text);
        return (false, four(&step.what, &why, "nothing", next));
    }
    let mut args = histfmt::Get(&step.args);
    let mut text = match step.tool {
        tool::RUN if job != 0 => format!(
            "still running after {took} as job {}, {len} bytes so far. Use job to wait more or to stop it",
            step.number
        ),
        tool::RUN => format!("exit {}, {took}, {len} bytes", done.exit),
        tool::JOB if job != 0 => format!("job {job} still runs, {len} bytes so far"),
        tool::JOB => format!("{}: exit {}, {len} bytes", one_line(&step.what), done.exit),
        tool::READ => {
            let from = args.str().and_then(|_| args.u64()).unwrap_or(0);
            let bytes = done.text.len();
            let end = from.saturating_add(bytes as u64);
            let more = match end < len {
                true => format!(". Read on with from {end}"),
                false => String::new(),
            };
            format!("{bytes} bytes from byte {from}, the file has {len}{more}")
        }
        _ => {
            let path = cut(&one_line(step.what.get(6..).unwrap_or(b"")), PART_MOST);
            format!("written: {path} has {len} bytes now")
        }
    };
    if step.stopped > 0 {
        let stopped = seconds(step.stopped);
        text += &format!(". The owner stopped the PC for {stopped} meanwhile");
    }
    // The whole output is in a file of the step that ran the command.
    let of = match step.tool {
        tool::RUN => Some(step.number),
        tool::JOB => args.u32(),
        _ => None,
    };
    if let Some(of) = of {
        text += &output(&done.text, len, TEXT_MOST - text.len(), of);
    } else if step.tool == tool::READ && !done.text.is_empty() {
        text.push('\n');
        text += &String::from_utf8_lossy(&done.text);
    }
    (true, text)
}

impl Door {
    /// Why nothing can run in this world, and what helps.
    pub(super) fn stopped(&self, w: usize) -> Option<(String, &'static str)> {
        if let Some(text) = &self.lost {
            return Some((format!("nothing runs any more: {text}"), "tell the owner"));
        }
        let world = &self.worlds[w];
        let (why, next) = match world.stopped? {
            Stopped::Broke => (
                format!(
                    "broke {BREAKS_MOST} times and no step was finished in between, so it stays stopped. The last time: {}",
                    world.known.broke
                ),
                "go back to an older moment with back",
            ),
            Stopped::NoWayBack => (
                String::from("broke, and its last good moment is damaged on the disk"),
                "go back to another moment with back",
            ),
            Stopped::NoRoom => (
                String::from(
                    "has used up its part of the record, so nothing that it does can be kept",
                ),
                "tell the owner",
            ),
            Stopped::Damaged => (
                String::from("is damaged on the disk: none of its moments is whole"),
                "tell the owner",
            ),
        };
        Some((format!("world {w} {why}"), next))
    }

    pub(super) fn status(&self, w: usize) -> String {
        let (world, known) = (&self.worlds[w], &self.worlds[w].known);
        let state = match world.look {
            _ if world.broken.is_some() => String::from("broken; it goes back by itself"),
            look => match self.stopped(w) {
                Some((why, next)) => format!("stopped. {why}. What helps: {next}"),
                None if look == LOOK_BROKEN => String::from("broken"),
                None if look == LOOK_PAUSED => String::from("paused for a moment"),
                None if !world.ready => String::from("starting"),
                None => String::from("running"),
            },
        };
        let saved = known.moments.get(&known.moment).map_or(0, |at| at.time);
        let running = match &world.doing {
            None => String::from("no step"),
            Some(step) => format!(
                "step {} for {}: {}",
                step.number,
                seconds(self.now.0.saturating_sub(step.began + step.stopped)),
                cut(&one_line(&step.what), PART_MOST)
            ),
        };
        format!(
            "world {w}: {state}\nmoment {}, saved {} s ago; newest step {}\nrunning now: {running}\nwaiting in line: {}\n{}\nplaces: none. This build has no way out, so nothing can leave this computer",
            known.moment,
            self.now.1.saturating_sub(saved) / SECOND, // an age in whole seconds
            known.step,
            world.line.len(),
            world.jobs(),
        )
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
                Some(Stopped::Damaged) => "IS DAMAGED",
                Some(Stopped::NoRoom) => "IS STOPPED: ITS RECORD IS FULL",
                Some(Stopped::Broke) => "BROKE 3 TIMES: IT STAYS STOPPED",
                Some(Stopped::NoWayBack) => "IS STOPPED: IT CANNOT GO BACK",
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
    pub fn steps(&self, from: u32, count: usize) -> String {
        let first = match from {
            0 => self.list.len().saturating_sub(count),
            // Lines without a step (breaks, put-backs) stand between the steps.
            _ => {
                let first = self.list.iter().position(|line| line.step >= from);
                first.unwrap_or(self.list.len())
            }
        };
        let all = self.list.iter().skip(first).take(count);
        let mut lines: Vec<String> = all.map(|line| one_line(&line.shown())).collect();
        while lines.iter().map(|line| line.len() + 1).sum::<usize>() > TEXT_MOST {
            lines.remove(0);
        }
        match lines.is_empty() {
            true => format!(
                "no step from {} on. The newest is {}",
                from.max(1),
                self.step
            ),
            false => lines.join("\n"),
        }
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
