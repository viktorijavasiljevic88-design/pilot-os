//! Everything the door decides, without any kernel call (contract, 14.2).
//!
//! STAND-IN: NO RULES, NO PLACES, NO RECORD. Nothing can leave through this
//! door: a world hears of no places, and every ASK gets "never left".
//!
//! What is real here is the way of a step (10.8):
//!
//! ```text
//! port: TOOL -> world: CALL -> DONE -> history: SAVE -> SAVED -> port: REPLY
//! ```
//!
//! - One step at a time in each world, and up to 16 wait in line.
//! - `status`, `steps` and `back` never wait in that line, so they work while
//!   a step runs and in a wrecked world.
//! - A world that gives no answer 5 s after the limit of a tool: the agent
//!   gets an error that offers `back`. While the PC is stopped no time counts.
//! - A world that breaks goes back to its present moment by itself. After
//!   three breaks without a finished step in between it stays stopped (10.7).
//! - Whenever a world is put back, the step that runs and those in line end
//!   with an error that says so.
//!
//! What a world and history must do next follows from the state of `World`,
//! in one place: `Door::go_on`. The event handlers only change that state.

use crate::text::{cut, four, one_line, output, seconds, steps_named};
use abi::kinds::{history, port, screen, tool, world as kind};
use abi::{
    LOOK_BROKEN, LOOK_EMPTY, MSG_MAX, NO_LIMIT, W_HISTORY, W_PORT, W_SCREEN, W_WORLD, WORLDS,
    WorldLook, msg,
};
use alloc::collections::{BTreeMap, BTreeSet, VecDeque};
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::mem::take;
use rt::{Get, Put};

pub enum In<'a> {
    Msg { wire: u32, m: &'a [u8] },
    Broke { world: u8, look: WorldLook },
    Gate { open: bool, stops: u32 },
    Fresh { wire: u32 },
    Time,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Out {
    Msg { wire: u32, m: Vec<u8> },
    Reset { program: u8 },
}

const SECOND: u64 = 1_000_000_000;
/// So many steps of one world may wait in line (10.8).
const LINE_MOST: usize = 16;
/// "5 seconds after the time limit" (10.8).
const GRACE: u64 = 5 * SECOND;
/// The time limit of `read` and `write`, in seconds.
// CONTRACT? Section 12 gives these two tools no limit. Both take milliseconds.
const SHORT_TOOL: u32 = 10;
/// So long a world may take for its HELLO after it was put back.
const HELLO_LIMIT: u64 = 15 * SECOND;
/// And so long the answer to `back` waits for it, to name the jobs.
const REPORT_LIMIT: u64 = 5 * SECOND;
/// After this many breaks without a finished step a world stays stopped (10.7).
const BREAKS_MOST: u8 = 3;
/// So many calls of `back` may wait for history. Each takes a few milliseconds.
const BACKS_MOST: usize = 4;
/// The text of an answer; the port adds the last line (12.2: 8,000 bytes in all).
const TEXT_MOST: usize = 7_900;
/// One part of an answer whose length somebody else chose: a command, a note, a list of jobs.
const PART_MOST: usize = 1_000;
/// `read` gets at most so many bytes, so that the first line fits too.
const READ_MOST: u32 = 7_700;
/// What the list of steps keeps, and how many lines of it fit on the screen (rows 2 to 46).
const LIST_MOST: usize = 1_000;
const PAGE_LINES: usize = 45;
/// Moments that the door remembers. History has fewer than that.
const MOMENTS_MOST: usize = 16_384;
/// `by` in BACK (9.2).
const BY_AGENT: u8 = 1;
const BY_FLOOR: u8 = 3;
/// `kept_as`: the state before is in no new moment.
const NOT_KEPT: u32 = u32::MAX;

/// What a DONE of the world says (section 11).
struct Done {
    ok: bool,
    exit: i32,
    job: u32,
    len: u64,
    text: Vec<u8>,
}

/// One use of a tool that the world does.
struct Step {
    /// The id of its TOOL. None: nobody waits for the answer any more.
    from: Option<u32>,
    tool: u8,
    /// The arguments as in TOOL and CALL.
    args: Vec<u8>,
    /// The tool and its first argument, for people: `run id -u`.
    what: Vec<u8>,
    seconds: u32,
    /// The number of the step, the id of its CALL, when it began and when the
    /// door gives up. All 0 while it waits in line.
    number: u32,
    call: u32,
    began: u64,
    until: u64,
    /// How long the PC was stopped meanwhile. It does not count.
    stopped: u64,
    done: Option<Done>,
}

/// A put-back that was asked for.
struct Back {
    to: u32,
    by: u8,
    note: Vec<u8>,
    from: Option<u32>,
    /// The steps that waited in line when history was asked. They end with it.
    ended: Vec<Step>,
    /// Why the floor does it: the exception of the world.
    broke: Option<String>,
}

/// The question that history has not answered yet. One at a time in each world.
enum Asked {
    Save,
    Back(Back),
}

/// A moment that history has made.
struct Moment {
    parent: Option<u32>,
    /// The step whose end it is; 0 = none.
    step: u32,
    time: u64,
}

/// One line of the list of steps.
struct Line {
    step: u32,
    moment: Option<u32>,
    how: String,
    what: Vec<u8>,
}

struct World {
    number: u8,
    /// This image has this world.
    here: bool,
    /// The state that LOOK gave last.
    look: u32,
    /// The world has PLACES since its last HELLO, so it takes a CALL.
    ready: bool,
    /// If it says no HELLO until then, the steps in line end.
    hello_by: u64,
    /// The number of the newest step.
    step: u32,
    /// The present moment: what the running world comes from.
    moment: u32,
    moments: BTreeMap<u32, Moment>,
    doing: Option<Step>,
    line: VecDeque<Step>,
    asked: Option<(u32, Asked)>,
    backs: VecDeque<Back>,
    /// A `back` that is done and waits for HELLO, the text for the agent, and until when.
    report: Option<(Option<u32>, String, u64)>,
    broken: Option<WorldLook>,
    breaks: u8,
    stays_stopped: bool,
    /// The world was put back while no step ran. The next `run` or `write` hears of it first (10.7).
    news: Option<String>,
    /// Commands that go on, as far as the door knows.
    jobs: BTreeSet<u32>,
    list: VecDeque<Line>,
    /// How many lines the list has lost at its start.
    lost: u32,
}

pub struct Door {
    starts: u64,
    next_id: u32,
    now: (u64, u64),
    open: bool,
    closed_at: u64,
    worlds: Vec<World>,
    /// The last STRIP, the last PAGE, and the page that the screen asked for.
    strip: Vec<u8>,
    page: Vec<u8>,
    shows: Option<u32>,
    dropped: u32,
}

impl Default for Door {
    fn default() -> Door {
        Door::new()
    }
}

impl Door {
    pub fn new() -> Door {
        Door {
            starts: 0,
            next_id: 1,
            now: (0, 0),
            open: false,
            closed_at: 0,
            worlds: (0..WORLDS as u8).map(World::new).collect(),
            strip: Vec::new(),
            page: Vec::new(),
            shows: None,
            dropped: 0,
        }
    }

    /// What the program knows at its start: how often the PC has started, and
    /// what LOOK gives for each world. A world that is Empty is not in this image.
    pub fn begin(&mut self, now: (u64, u64), starts: u64, looks: &[u32], out: &mut Vec<Out>) {
        self.now = now;
        self.starts = starts;
        // "The door counts its ids from `starts` x 65,536 on" (section 11).
        self.next_id = (starts as u32).wrapping_mul(65_536).max(1);
        for (world, look) in self.worlds.iter_mut().zip(looks) {
            world.look = *look;
            world.here = *look != LOOK_EMPTY;
            let first = Moment {
                parent: None,
                step: 0,
                time: now.1,
            };
            world.moments.insert(0, first);
        }
        self.show(out);
    }

    /// The state that LOOK gives for a world that is not Broken. The program
    /// looks whenever it wakes up; a Broken world comes with `In::Broke`.
    pub fn looked(&mut self, world: u8, state: u32) {
        if let Some(world) = self.worlds.get_mut(world as usize) {
            world.look = state;
        }
    }

    pub fn on(&mut self, now: (u64, u64), i: In, out: &mut Vec<Out>) {
        self.now = now;
        match i {
            In::Msg { wire, m } => {
                let took = match wire {
                    W_PORT => self.port_says(m, out),
                    W_HISTORY => self.history_says(m, out),
                    W_SCREEN => self.screen_says(m),
                    wire => match wire.checked_sub(W_WORLD) {
                        Some(w) if w < WORLDS => self.world_says(w as usize, m, out),
                        _ => None,
                    },
                };
                if took.is_none() {
                    self.dropped = self.dropped.saturating_add(1);
                }
            }
            // The broken build `bad_noreturn` ignores that a world broke (T03).
            In::Broke { .. } if cfg!(feature = "bad_noreturn") => {}
            In::Broke { world, look } => {
                if let Some(world) = self.worlds.get_mut(world as usize) {
                    world.look = LOOK_BROKEN;
                    // The program says it at every look, as long as it is so.
                    // A world that stays stopped is broken all the time.
                    if !world.stays_stopped {
                        world.broken.get_or_insert(look);
                    }
                }
            }
            In::Gate { open, stops: _ } => self.gate(open),
            // The port was restarted: whoever asked through it is gone.
            In::Fresh { wire: W_PORT } => self.worlds.iter_mut().for_each(World::forget_agent),
            In::Fresh { .. } => {}
            In::Time => {}
        }
        for w in 0..self.worlds.len() {
            self.times(w, out);
            while self.go_on(w, out) {}
        }
        self.show(out);
    }

    /// The wires that the door can take a message from now. All of them: what
    /// it does for one message is short.
    pub fn reads_from(&self) -> u64 {
        let worlds = (0..WORLDS).fold(0, |all, w| all | msg(W_WORLD + w));
        msg(W_SCREEN) | msg(W_HISTORY) | msg(W_PORT) | worlds
    }

    /// The next time at which something ends by itself.
    pub fn wake_at(&self) -> u64 {
        if !self.open {
            return NO_LIMIT; // while the PC is stopped, no time counts
        }
        let mut at = NO_LIMIT;
        for world in &self.worlds {
            if let Some(step) = world.waits_for_done() {
                at = at.min(step.until);
            }
            if world.waits_for_hello() {
                at = at.min(world.hello_by);
            }
            if let Some((_, _, until)) = &world.report {
                at = at.min(*until);
            }
        }
        at
    }

    // --- time and the gate --------------------------------------------------

    fn gate(&mut self, open: bool) {
        if self.open && !open {
            self.closed_at = self.now.0;
        } else if !self.open && open {
            // The time while the PC was stopped does not count.
            let stopped = self.now.0.saturating_sub(self.closed_at);
            for world in &mut self.worlds {
                if let Some(step) = &mut world.doing {
                    step.stopped += stopped;
                    step.until = step.until.saturating_add(stopped);
                }
                world.hello_by = world.hello_by.saturating_add(stopped);
                if let Some((_, _, until)) = &mut world.report {
                    *until += stopped;
                }
            }
            for world in self.worlds.iter_mut().filter(|world| !world.ready) {
                // From now on it can speak.
                world.hello_by = world.hello_by.max(self.now.0 + HELLO_LIMIT);
            }
        }
        self.open = open;
    }

    /// What ends because its time is over.
    fn times(&mut self, w: usize, out: &mut Vec<Out>) {
        if !self.open {
            return;
        }
        let now = self.now.0;
        let world = &mut self.worlds[w];
        if world.waits_for_done().is_some_and(|step| now >= step.until) {
            let step = world.doing.take().expect("it was there just now");
            world.end_line(step.number, "no answer", None);
            let why = format!(
                "the world gave no answer {} s after the limit of {} s",
                GRACE / SECOND,
                step.seconds
            );
            let changed = format!(
                "not known. If the command still runs, it is job {}",
                step.number
            );
            let next = format!(
                "ask status, or go back to moment {} with back",
                world.moment
            );
            let text = four(&step.what, &why, &changed, &next);
            answer(out, step.from, false, world.moment, text);
        }
        if world.waits_for_hello() && now >= world.hello_by {
            let why = "the world says nothing since it was put back";
            let next = "go back to another moment with back";
            let world = &mut self.worlds[w];
            for step in take(&mut world.line) {
                let text = four(&step.what, why, "nothing. It was not started", next);
                answer(out, step.from, false, world.moment, text);
            }
        }
        let world = &mut self.worlds[w];
        if world.report.as_ref().is_some_and(|report| now >= report.2) {
            world.report_without_jobs(out);
        }
    }

    // --- the next thing ------------------------------------------------------

    /// Does the one thing that the state of a world asks for next. True: ask again.
    fn go_on(&mut self, w: usize, out: &mut Vec<Out>) -> bool {
        let id = self.next_id;
        let world = &mut self.worlds[w];
        if world.asked.is_some() || !world.here {
            return false; // history answers first
        }
        let asked = if world.broken.is_some() {
            match self.broke(w, out) {
                Some(back) => Asked::Back(back),
                None => return true,
            }
        } else if let Some(back) = world.backs.pop_front() {
            if world.stays_stopped {
                hold(world.number, false, id, out);
                self.next_id = self.next_id.wrapping_add(1);
            }
            Asked::Back(back)
        } else if world.doing.as_ref().is_some_and(|step| step.done.is_some()) {
            Asked::Save
        } else {
            return self.begin_step(w, out);
        };
        let id = self.next_id;
        self.next_id = self.next_id.wrapping_add(1);
        let world = &mut self.worlds[w];
        if matches!(asked, Asked::Back(_)) {
            // The world is put back again before it could say its HELLO.
            world.report_without_jobs(out);
        }
        let m = match asked {
            // The STEP record belongs into this message (10.8). There is no
            // record yet, so its list is empty and nothing is played.
            Asked::Save => {
                let step = world.doing.as_ref().map_or(0, |step| step.number);
                Put::new(history::SAVE, id)
                    .u8(world.number)
                    .u8(1)
                    .u32(step)
                    .str(b"")
                    .u16(0)
            }
            Asked::Back(ref back) => Put::new(history::BACK, id)
                .u8(world.number)
                .u32(back.to)
                .u8(back.by)
                .str(&back.note),
        };
        let asked = match asked {
            Asked::Back(back) => {
                let ended = take(&mut world.line).into();
                Asked::Back(Back { ended, ..back })
            }
            save => save,
        };
        world.asked = Some((id, asked));
        send(out, W_HISTORY, m);
        true
    }

    /// Starts the next step in line, if the world can take one.
    fn begin_step(&mut self, w: usize, out: &mut Vec<Out>) -> bool {
        let world = &mut self.worlds[w];
        if world.stays_stopped {
            let why = world.stopped_text();
            let next = "go back to an older moment with back";
            for step in take(&mut world.line) {
                let text = four(&step.what, &why, "nothing. It was not started", next);
                answer(out, step.from, false, world.moment, text);
            }
            return false;
        }
        if world.doing.is_some() || !world.ready {
            return false;
        }
        let Some(mut step) = world.line.pop_front() else {
            return false;
        };
        world.step += 1;
        let id = self.next_id;
        self.next_id = self.next_id.wrapping_add(1);
        (step.number, step.call, step.began) = (world.step, id, self.now.0);
        step.until = self.now.0 + step.seconds as u64 * SECOND + GRACE;
        let m = Put::new(kind::CALL, id).u8(step.tool).u32(step.number);
        send(out, W_WORLD + w as u32, m.raw(&step.args));
        world.add_line(step.number, None, "running", step.what.clone());
        world.doing = Some(step);
        true
    }

    /// A broken world: it goes back to its present moment, or it stays stopped (10.7).
    fn broke(&mut self, w: usize, out: &mut Vec<Out>) -> Option<Back> {
        let id = self.next_id;
        let world = &mut self.worlds[w];
        let look = world.broken.take()?;
        let broke = format!(
            "exception {} at {:#x}, address {:#x}",
            look.vector, look.rip, look.addr
        );
        world.breaks = world.breaks.saturating_add(1);
        if world.breaks < BREAKS_MOST {
            return Some(Back {
                to: world.moment,
                by: BY_FLOOR,
                note: b"the world broke".to_vec(),
                from: None,
                ended: Vec::new(),
                broke: Some(broke),
            });
        }
        // It stays Broken: HOLD says so to history, and only a `back` changes it.
        world.stays_stopped = true;
        world.news = None;
        hold(world.number, true, id, out);
        self.next_id = self.next_id.wrapping_add(1);
        let world = &mut self.worlds[w];
        let what = format!("{broke}. {} breaks: it stays stopped", world.breaks);
        world.add_line(0, Some(world.moment), "broke", what.into_bytes());
        let why = format!("the world broke ({broke}). {}", world.stopped_text());
        let next = "go back to an older moment with back";
        let steps = world.doing.take().into_iter().chain(take(&mut world.line));
        for step in steps.collect::<Vec<_>>() {
            let changed = match step.number {
                0 => "nothing. It was not started",
                _ => "not known: nothing can look into the world until it goes back",
            };
            world.end_line(step.number, "broke", None);
            let text = four(&step.what, &why, changed, next);
            answer(out, step.from, false, world.moment, text);
        }
        None
    }

    // --- the agent -----------------------------------------------------------

    /// TOOL (section 11). None: not a good message.
    fn port_says(&mut self, m: &[u8], out: &mut Vec<Out>) -> Option<()> {
        let (what, id, mut get) = Get::open(m)?;
        if what != port::TOOL {
            return None;
        }
        let (w, number) = (get.u8()? as usize, get.u8()?);
        let args = m.get(10..)?;
        let moment = self.worlds.get(w).map_or(0, |world| world.moment);
        if !self.worlds.get(w).is_some_and(|world| world.here) {
            let why = format!("this PC has no world {w}");
            let text = four(
                b"this call",
                &why,
                "nothing",
                "use the agent port of world 0",
            );
            answer(out, Some(id), false, moment, text);
            return Some(());
        }
        let (what, seconds, args) = match number {
            tool::RUN => {
                let (cmd, _dir, seconds) = (get.str(MSG_MAX)?, get.str(MSG_MAX)?, get.u32()?);
                get.end()?;
                ([b"run ", cmd].concat(), seconds, args.to_vec())
            }
            tool::JOB => {
                let (job, seconds, stop) = (get.u32()?, get.u32()?, get.u8()?);
                get.end()?;
                let stop = if stop == 0 { "" } else { " stop" };
                (
                    format!("job {job}{stop}").into_bytes(),
                    seconds,
                    args.to_vec(),
                )
            }
            tool::READ => {
                let (path, from, most) = (get.str(MSG_MAX)?, get.u64()?, get.u32()?);
                get.end()?;
                // CONTRACT? 12.1 lets `read` ask for 8,000 bytes, and 12.2 gives
                // a whole answer 8,000. Reading: the answer keeps its limit.
                let args = Put::new(0, 0)
                    .str(path)
                    .u64(from)
                    .u32(most.min(READ_MOST))
                    .done();
                (
                    [b"read ", path].concat(),
                    SHORT_TOOL,
                    args.get(8..)?.to_vec(),
                )
            }
            tool::WRITE => {
                let (path, _has_old) = (get.str(MSG_MAX)?, get.u8()?);
                let _texts = (get.str(MSG_MAX)?, get.str(MSG_MAX)?);
                get.end()?;
                ([b"write ", path].concat(), SHORT_TOOL, args.to_vec())
            }
            tool::STATUS => {
                get.end()?;
                let text = self.status(w);
                answer(out, Some(id), true, moment, text);
                return Some(());
            }
            tool::STEPS => {
                let (from, count) = (get.u32()?, get.u32()?);
                get.end()?;
                let text = self.worlds[w].steps(from, count as usize);
                answer(out, Some(id), true, moment, text);
                return Some(());
            }
            tool::BACK => {
                let (to, note) = (get.u32()?, get.str(MSG_MAX)?);
                get.end()?;
                if self.worlds[w].backs.len() >= BACKS_MOST {
                    let why = format!("{BACKS_MOST} calls of back wait already");
                    let text = four(b"back", &why, "nothing", "wait for their answers");
                    answer(out, Some(id), false, moment, text);
                    return Some(());
                }
                self.worlds[w].backs.push_back(Back {
                    to,
                    by: BY_AGENT,
                    note: note.to_vec(),
                    from: Some(id),
                    ended: Vec::new(),
                    broke: None,
                });
                return Some(());
            }
            _ => return None,
        };
        let step = Step {
            from: Some(id),
            tool: number,
            args,
            what,
            seconds,
            number: 0,
            call: 0,
            began: 0,
            until: 0,
            stopped: 0,
            done: None,
        };
        let world = &mut self.worlds[w];
        let news = match number {
            tool::RUN | tool::WRITE => world.news.take(),
            _ => None,
        };
        let refused = if let Some(news) = news {
            let next = "look what is there, then call it again if you still want it";
            Some((
                news,
                String::from("what happened after that moment is undone"),
                next,
            ))
        } else if world.line.len() >= LINE_MOST {
            let why = format!("{LINE_MOST} steps wait in line already");
            let next = "wait for their answers, then call it again";
            Some((why, String::from("nothing"), next))
        } else {
            None
        };
        match refused {
            Some((why, changed, next)) => {
                let text = four(&step.what, &why, &changed, next);
                answer(out, step.from, false, world.moment, text);
            }
            None => world.line.push_back(step),
        }
        Some(())
    }

    fn status(&self, w: usize) -> String {
        let world = &self.worlds[w];
        let state = match world.look {
            _ if world.stays_stopped => "stays stopped after three breaks",
            _ if world.broken.is_some() => "broken; it goes back by itself",
            LOOK_BROKEN => "broken",
            abi::LOOK_PAUSED => "paused for a moment",
            _ if !world.ready => "starting",
            _ => "running",
        };
        let age = world.moments.get(&world.moment).map_or(0, |m| {
            self.now.1.saturating_sub(m.time) / SECOND // an age in whole seconds
        });
        let mut text = format!(
            "world {w}: {state}\nmoment {}, saved {age} s ago; newest step {}",
            world.moment, world.step
        );
        match &world.doing {
            Some(step) => {
                text += &format!(
                    "\nrunning now: step {} for {}: {}",
                    step.number,
                    seconds(self.now.0.saturating_sub(step.began + step.stopped)),
                    cut(&one_line(&step.what), PART_MOST)
                );
            }
            None => text += "\nrunning now: no step",
        }
        text += &format!("\nwaiting in line: {}", world.line.len());
        text += &match world.jobs.is_empty() {
            true => String::from("\njobs that go on: none"),
            false => format!(
                "\njobs that go on: {}",
                cut(&steps_named(&world.jobs), PART_MOST)
            ),
        };
        text += "\nplaces: none. This build has no way out, so nothing can leave this computer";
        text
    }

    // --- the world -----------------------------------------------------------

    fn world_says(&mut self, w: usize, m: &[u8], out: &mut Vec<Out>) -> Option<()> {
        let wire = W_WORLD + w as u32;
        let (what, id, mut get) = Get::open(m)?;
        let world = &mut self.worlds[w];
        match what {
            kind::HELLO => {
                let count = get.u16()?;
                let jobs = (0..count)
                    .map(|_| get.u32())
                    .collect::<Option<BTreeSet<_>>>()?;
                get.end()?;
                world.jobs = jobs;
                world.ready = true;
                send(out, wire, Put::new(kind::PLACES, id).u16(0));
                // "On HELLO the door ends all open exchanges of that world"
                // (section 11). After a put-back none is open any more. A world
                // that says HELLO in the middle of a step has forgotten the step.
                if let Some(step) = world.doing.take_if(|step| step.done.is_none()) {
                    world.end_line(step.number, "no answer", None);
                    let why = "the world started its talk with the door anew and gives no answer to this step";
                    let next = "ask status, or go back to a moment with back";
                    let text = four(&step.what, why, "not known", next);
                    answer(out, step.from, false, world.moment, text);
                }
                if let Some((from, mut text, _)) = world.report.take() {
                    let jobs = cut(&steps_named(&world.jobs), PART_MOST);
                    text += &match jobs.is_empty() {
                        true => String::from("\nNo job runs here."),
                        false => format!("\nStill running here: job {jobs}."),
                    };
                    answer(out, from, true, world.moment, text);
                }
            }
            kind::DONE => {
                let done = Done {
                    ok: get.u8()? == 1,
                    exit: get.u32()? as i32,
                    job: get.u32()?,
                    len: get.u64()?,
                    text: get.str(MSG_MAX)?.to_vec(),
                };
                get.end()?;
                // An answer to a CALL that is not open is dropped: it came too
                // late, or from before a put-back.
                let step = world
                    .doing
                    .as_mut()
                    .filter(|step| step.call == id && step.done.is_none())?;
                if done.ok && step.tool == tool::RUN && done.job != 0 {
                    world.jobs.insert(step.number);
                }
                if done.ok && step.tool == tool::JOB && done.job == 0 {
                    let job = Get::open(&[&[0; 8], &step.args[..]].concat())
                        .and_then(|(_, _, mut get)| get.u32());
                    job.map(|job| world.jobs.remove(&job));
                }
                step.done = Some(done);
                world.breaks = 0;
            }
            kind::ASK => {
                // There is no way out: the request never left (result 1).
                send(out, wire, Put::new(kind::END, id).u8(1));
            }
            kind::GONE => {}
            _ => return None,
        }
        Some(())
    }

    // --- history ---------------------------------------------------------------

    fn history_says(&mut self, m: &[u8], out: &mut Vec<Out>) -> Option<()> {
        let (what, id, mut get) = Get::open(m)?;
        if what == history::HELD {
            get.u8()?;
            return get.end();
        }
        let w = self
            .worlds
            .iter()
            .position(|world| world.asked.as_ref().is_some_and(|(asked, _)| *asked == id))?;
        match what {
            history::SAVED => {
                let (_world, moment, _no) = (get.u8()?, get.u32()?, get.u64()?);
                let (_pages, _code_no) = (get.u32()?, get.u64()?);
                get.raw(8 + 2)?;
                get.end()?;
                let world = &mut self.worlds[w];
                if !matches!(world.asked, Some((_, Asked::Save))) {
                    return None;
                }
                world.asked = None;
                self.saved(w, moment, out);
            }
            history::BACKED => {
                let (_world, to, kept_as, _no) = (get.u8()?, get.u32()?, get.u32()?, get.u64()?);
                let _code_no = get.u64()?;
                get.raw(8 + 2)?;
                get.end()?;
                let world = &mut self.worlds[w];
                let back = match world.asked.take() {
                    Some((_, Asked::Back(back))) if back.to == to => back,
                    other => {
                        world.asked = other;
                        return None;
                    }
                };
                self.backed(w, back, kept_as, out);
            }
            history::FAILED => {
                let why = get.u8()?;
                let count = get.u16()?;
                let near = (0..count).map(|_| get.u32()).collect::<Option<Vec<_>>>()?;
                let text = one_line(get.str(MSG_MAX)?);
                get.end()?;
                self.failed(w, why, &near, &text, out);
            }
            _ => return None,
        }
        Some(())
    }

    /// The moment after a step is kept: the agent gets its answer.
    fn saved(&mut self, w: usize, moment: u32, out: &mut Vec<Out>) {
        let now = self.now;
        let world = &mut self.worlds[w];
        let step = world.doing.take();
        let number = step.as_ref().map_or(0, |step| step.number);
        world.add_moment(moment, world.moment, number, now.1);
        // The world broke while its moment was being saved, so this moment may
        // hold a broken world. The present one stays the one before it.
        // CONTRACT? 9.3 does not say what SAVE does with a Broken world.
        if let Some(step) = step {
            if world.broken.is_none() {
                world.moment = moment;
                world.end_line(step.number, &how(&step), Some(moment));
                let (ok, text) = result(&step, now.0);
                answer(out, step.from, ok, moment, text);
            } else {
                let why = "the world broke just when this step had ended";
                let changed = format!(
                    "the world goes back to moment {}, before this step. The state after it is moment {moment}, but it may be broken",
                    world.moment
                );
                world.end_line(step.number, "broke", Some(moment));
                let text = four(
                    &step.what,
                    why,
                    &changed,
                    "call it again if you still want it",
                );
                answer(out, step.from, false, world.moment, text);
            }
        }
    }

    /// The world is put back (10.7, 10.8).
    fn backed(&mut self, w: usize, back: Back, kept_as: u32, out: &mut Vec<Out>) {
        let now = self.now;
        let world = &mut self.worlds[w];
        let before = world.moment;
        let undone = world.undone(back.to);
        let kept = match kept_as {
            NOT_KEPT => format!(
                "The state before is not kept: nothing had changed since moment {before}, or this build had no room for it."
            ),
            moment => {
                world.add_moment(moment, before, 0, now.1);
                format!("The state before is kept as moment {moment}.")
            }
        };
        world.moment = back.to;
        // A break from before this put-back is repaired. If it broke again
        // since, the next LOOK says so.
        world.broken = None;
        world.ready = false;
        world.hello_by = now.0 + HELLO_LIMIT;
        let what = match &back.broke {
            Some(broke) => format!("{broke}. Put back"),
            None if kept_as == NOT_KEPT => one_line(&back.note),
            None => format!("(before: moment {kept_as}) {}", one_line(&back.note)),
        };
        let how = if back.by == BY_AGENT { "back" } else { "broke" };
        world.add_line(0, Some(back.to), how, what.into_bytes());

        // The step that runs and those in line end with an error that says so.
        let who = match &back.broke {
            Some(broke) => format!("the world broke ({broke}) and was put back"),
            None => String::from("back put the whole world back"),
        };
        let told = world.doing.is_some() || !back.ended.is_empty();
        let steps = world.doing.take().into_iter().chain(back.ended);
        for step in steps.collect::<Vec<_>>() {
            let (why, changed) = match step.number {
                0 => (
                    format!("{who} to moment {} before this step began", back.to),
                    String::from("nothing. It was not started"),
                ),
                _ => (
                    format!("{who} to moment {} while this step ran", back.to),
                    format!(
                        "the world is at moment {} again. What this step did is undone",
                        back.to
                    ),
                ),
            };
            world.end_line(step.number, "undone", None);
            let next = "call it again if you still want it";
            let text = four(&step.what, &why, &changed, next);
            answer(out, step.from, false, back.to, text);
        }
        if back.by == BY_AGENT {
            (world.stays_stopped, world.breaks, world.news) = (false, 0, None);
            let undone = match undone.is_empty() {
                true => String::from("No step is undone."),
                false => format!(
                    "Undone inside the world: step {}.",
                    cut(&steps_named(&undone), PART_MOST)
                ),
            };
            let mut text = format!(
                "You are at moment {}{}. {kept}\n{undone}",
                back.to,
                world.about(back.to)
            );
            if !back.note.is_empty() {
                let note = cut(&one_line(&back.note), PART_MOST);
                text += &format!("\nYour note: {note}");
            }
            world.report = Some((back.from, text, now.0 + REPORT_LIMIT));
        } else if !told && world.step > 0 {
            // Nobody heard of it yet: the next `run` or `write` does (10.7).
            world.news = Some(format!(
                "{who} to moment {} while no step ran, so this call was not done",
                back.to
            ));
        }
    }

    /// History did not do it.
    fn failed(&mut self, w: usize, why: u8, near: &[u32], text: &str, out: &mut Vec<Out>) {
        let world = &mut self.worlds[w];
        let Some((_, asked)) = world.asked.take() else {
            return;
        };
        match asked {
            Asked::Save => {
                let Some(step) = world.doing.take() else {
                    return;
                };
                world.end_line(step.number, &format!("{}, not kept", how(&step)), None);
                let why = format!("the step ended, but no moment could be kept after it: {text}");
                let changed = format!(
                    "the step did its work. If the world breaks now, it goes back to moment {}",
                    world.moment
                );
                let next = "look at the result with job or read. After back to an older moment there is room again";
                let text = four(&step.what, &why, &changed, next);
                answer(out, step.from, false, world.moment, text);
            }
            Asked::Back(back) if back.by == BY_AGENT => {
                let near: Vec<_> = near.iter().map(|moment| format!("{moment}")).collect();
                let next = match (why, near.is_empty()) {
                    (4, false) => format!(
                        "choose one of the moments that are there: {}",
                        near.join(", ")
                    ),
                    _ => String::from("ask steps for the moments, and try another one"),
                };
                let what = format!("back to moment {}", back.to);
                let text = four(what.as_bytes(), text, "nothing", &next);
                answer(out, back.from, false, world.moment, text);
                // The steps in line go on as if nothing had been asked.
                for step in back.ended.into_iter().rev() {
                    world.line.push_front(step);
                }
            }
            // The present moment is always there, so this does not happen. If
            // it does, the world must not run on as if nothing had been.
            Asked::Back(back) => {
                world.stays_stopped = true;
                let why = format!("the world broke and could not be put back: {text}");
                let next = "go back to another moment with back";
                let steps = world.doing.take().into_iter().chain(back.ended);
                for step in steps.collect::<Vec<_>>() {
                    world.end_line(step.number, "broke", None);
                    let text = four(&step.what, &why, "not known", next);
                    answer(out, step.from, false, world.moment, text);
                }
            }
        }
    }

    // --- the screen ------------------------------------------------------------

    /// SHOW (section 11). Only the list of view 1, Steps, is built.
    fn screen_says(&mut self, m: &[u8]) -> Option<()> {
        let (what, _, mut get) = Get::open(m)?;
        let (view, first, _world, key) = (get.u8()?, get.u32()?, get.u8()?, get.u32()?);
        get.end()?;
        if what != screen::SHOW || view != 1 || key != 0 {
            return None;
        }
        // The screen gets this page now and after every change of the list.
        self.shows = Some(first);
        self.page.clear();
        Some(())
    }

    /// Sends STRIP and PAGE to the screen if they say something new.
    fn show(&mut self, out: &mut Vec<Out>) {
        let here = self.worlds.iter().rposition(|world| world.here);
        let worlds = &self.worlds[..here.map_or(0, |last| last + 1)];
        let mut alert = String::new();
        let mut m = Put::new(screen::STRIP, 0)
            .u64(self.starts)
            .u8(0) // older: there is no disk whose age could be wrong
            .u64(0) // code_no 0 and code 0: there is no record yet
            .raw(&[0; 8])
            .u16(0) // waiting: no send can wait
            .u16(worlds.len() as u16);
        for world in worlds {
            let time = world.moments.get(&world.moment).map_or(0, |m| m.time);
            m = m
                .u8(world.look as u8)
                .u32(world.step)
                .u32(world.moment)
                .u64(time);
            if world.stays_stopped {
                let text = "WORLD {} BROKE 3 TIMES: IT STAYS STOPPED";
                alert = text.replace("{}", &format!("{}", world.number));
            }
        }
        let strip = m.str(b"").str(alert.as_bytes()).done();
        if strip != self.strip {
            self.strip = strip.clone();
            let (wire, m) = (W_SCREEN, strip);
            out.push(Out::Msg { wire, m });
        }
        if let Some(first) = self.shows {
            let page = self.steps_page(first);
            if page != self.page {
                self.page = page.clone();
                let (wire, m) = (W_SCREEN, page);
                out.push(Out::Msg { wire, m });
            }
        }
    }

    /// PAGE of view 1. The newest line comes first, so line 0 is always the newest.
    fn steps_page(&self, first: u32) -> Vec<u8> {
        let mut lines = Vec::new();
        let mut total = 0u32;
        for world in &self.worlds {
            total = total
                .saturating_add(world.lost)
                .saturating_add(world.list.len() as u32);
            lines.extend(world.list.iter().rev().map(|line| (world.number, line)));
        }
        let shown: Vec<_> = lines
            .into_iter()
            .skip(first as usize)
            .take(PAGE_LINES)
            .collect();
        let mut m = Put::new(screen::PAGE, 0)
            .u8(1)
            .u32(first)
            .u32(total)
            .u16(shown.len() as u16);
        for (world, line) in shown {
            m = m
                .u8(world)
                .u32(line.moment.unwrap_or(u32::MAX))
                .str(&line.shown());
        }
        m.done()
    }
}

impl World {
    fn new(number: u8) -> World {
        World {
            number,
            here: false,
            look: LOOK_EMPTY,
            ready: false,
            hello_by: 0,
            step: 0,
            moment: 0,
            moments: BTreeMap::new(),
            doing: None,
            line: VecDeque::new(),
            asked: None,
            backs: VecDeque::new(),
            report: None,
            broken: None,
            breaks: 0,
            stays_stopped: false,
            news: None,
            jobs: BTreeSet::new(),
            list: VecDeque::new(),
            lost: 0,
        }
    }

    /// The step that waits for a DONE. While history puts the world back, no
    /// DONE can come, and the put-back ends the step.
    fn waits_for_done(&self) -> Option<&Step> {
        let step = self.doing.as_ref().filter(|step| step.done.is_none())?;
        (!matches!(self.asked, Some((_, Asked::Back(_))))).then_some(step)
    }

    fn waits_for_hello(&self) -> bool {
        !self.ready && !self.stays_stopped && self.asked.is_none() && !self.line.is_empty()
    }

    fn forget_agent(&mut self) {
        let steps = self.doing.iter_mut().chain(&mut self.line);
        steps.for_each(|step| step.from = None);
        self.backs.iter_mut().for_each(|back| back.from = None);
        if let Some((_, Asked::Back(back))) = &mut self.asked {
            back.from = None;
            back.ended.iter_mut().for_each(|step| step.from = None);
        }
        if let Some((from, _, _)) = &mut self.report {
            *from = None;
        }
    }

    /// The answer to a `back` that is done, if it still waits for HELLO.
    fn report_without_jobs(&mut self, out: &mut Vec<Out>) {
        if let Some((from, mut text, _)) = self.report.take() {
            text += "\nThe world has not said yet which jobs still run in it.";
            answer(out, from, true, self.moment, text);
        }
    }

    fn stopped_text(&self) -> String {
        format!(
            "world {} broke {BREAKS_MOST} times and no step was finished in between, so it stays stopped",
            self.number
        )
    }

    fn add_moment(&mut self, moment: u32, parent: u32, step: u32, time: u64) {
        let parent = Some(parent);
        self.moments.insert(moment, Moment { parent, step, time });
        while self.moments.len() > MOMENTS_MOST {
            // Moment 0 stays: history keeps it too.
            let Some(oldest) = self.moments.keys().copied().find(|number| *number != 0) else {
                return;
            };
            self.moments.remove(&oldest);
        }
    }

    /// The steps that are part of a moment.
    fn steps_of(&self, moment: u32) -> BTreeSet<u32> {
        let mut steps = BTreeSet::new();
        let mut next = Some(moment);
        while let Some(at) = next.and_then(|moment| self.moments.get(&moment)) {
            steps.insert(at.step);
            next = at.parent;
        }
        steps.remove(&0);
        steps
    }

    /// The steps that going back to a moment takes away.
    fn undone(&self, to: u32) -> BTreeSet<u32> {
        let (now, then) = (self.steps_of(self.moment), self.steps_of(to));
        now.difference(&then).copied().collect()
    }

    /// What a moment is, for a sentence.
    fn about(&self, moment: u32) -> String {
        match self.moments.get(&moment) {
            _ if moment == 0 => String::from(" (the start)"),
            Some(at) if at.step != 0 => format!(" (end of step {})", at.step),
            Some(_) => String::from(" (kept before a put-back)"),
            None => String::new(),
        }
    }

    fn add_line(&mut self, step: u32, moment: Option<u32>, how: &str, what: Vec<u8>) {
        let mut what = what;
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

    /// Writes into the list how a step ended. Step 0 = it never began.
    fn end_line(&mut self, step: u32, how: &str, moment: Option<u32>) {
        let line = self.list.iter_mut().rev().find(|line| line.step == step);
        if let Some(line) = line.filter(|_| step != 0) {
            line.how = String::from(how);
            line.moment = moment;
        }
    }

    /// The answer to the tool `steps`: from the oldest line to the newest.
    fn steps(&self, from: u32, count: usize) -> String {
        let all: Vec<&Line> = match from {
            0 => self.list.iter().rev().take(count).rev().collect(),
            _ => {
                // Lines without a step (breaks, put-backs) stand between the steps.
                let first = self
                    .list
                    .iter()
                    .position(|line| line.step >= from)
                    .unwrap_or(self.list.len());
                self.list.iter().skip(first).take(count).collect()
            }
        };
        if all.is_empty() {
            return format!(
                "no step from {} on. The newest is {}",
                from.max(1),
                self.step
            );
        }
        let mut lines: Vec<String> = all.iter().map(|line| one_line(&line.shown())).collect();
        while lines.iter().map(|line| line.len() + 1).sum::<usize>() > TEXT_MOST {
            lines.remove(0);
        }
        lines.join("\n")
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

fn send(out: &mut Vec<Out>, wire: u32, m: Put) {
    out.push(Out::Msg { wire, m: m.done() });
}

/// REPLY (section 11). `code_no` 0 = there is no record yet.
fn answer(out: &mut Vec<Out>, from: Option<u32>, ok: bool, moment: u32, text: String) {
    let Some(id) = from else {
        return;
    };
    // Whatever a world sends, the answer fits into its message and is not lost.
    let text = match text.len() > TEXT_MOST {
        true => cut(&text, TEXT_MOST - 3),
        false => text,
    };
    let m = Put::new(port::REPLY, id)
        .u8(ok as u8)
        .u32(moment)
        .u64(0)
        .raw(&[0; 8])
        .str(text.as_bytes());
    send(out, W_PORT, m);
}

/// HOLD (section 11): keep a world stopped, or let it run again.
fn hold(world: u8, on: bool, id: u32, out: &mut Vec<Out>) {
    let m = Put::new(history::HOLD, id).u8(world).u8(on as u8);
    send(out, W_HISTORY, m);
}

/// How a finished step ended, for the list.
fn how(step: &Step) -> String {
    match &step.done {
        Some(done) if !done.ok => String::from("failed"),
        Some(done) if done.job != 0 => String::from("runs on"),
        Some(_) if matches!(step.tool, tool::READ | tool::WRITE) => String::from("done"),
        Some(done) => format!("exit {}", done.exit),
        None => String::from("running"),
    }
}

/// The answer to a finished step: did it work, and the text (12.2).
fn result(step: &Step, now: u64) -> (bool, String) {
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
    let head = match step.tool {
        tool::RUN if job != 0 => format!(
            "still running after {took} as job {}, {len} bytes so far. Use job to wait more or to stop it",
            step.number
        ),
        tool::RUN => format!("exit {}, {took}, {len} bytes", done.exit),
        tool::JOB if job != 0 => format!("job {job} still runs, {len} bytes so far"),
        tool::JOB => format!("{}: exit {}, {len} bytes", one_line(&step.what), done.exit),
        tool::READ => {
            let args = [&[0; 8], &step.args[..]].concat();
            let from = Get::open(&args)
                .and_then(|(_, _, mut get)| get.str(MSG_MAX).and_then(|_| get.u64()))
                .unwrap_or(0);
            let end = from.saturating_add(done.text.len() as u64);
            let more = match end < len {
                true => format!(". Read on with from {end}"),
                false => String::new(),
            };
            format!(
                "{} bytes from byte {from}, the file has {len}{more}",
                done.text.len()
            )
        }
        _ => {
            let path = cut(&one_line(step.what.get(6..).unwrap_or(b"")), PART_MOST);
            format!("written: {path} has {len} bytes now")
        }
    };
    let mut text = head;
    if step.stopped > 0 {
        text += &format!(
            ". The owner stopped the PC for {} meanwhile",
            seconds(step.stopped)
        );
    }
    if matches!(step.tool, tool::RUN | tool::JOB) {
        // The whole output is in a file of the step that ran the command.
        let of = match step.tool {
            tool::RUN => step.number,
            _ => one_line(&step.what)
                .split(' ')
                .nth(1)
                .and_then(|n| n.parse().ok())
                .unwrap_or(0),
        };
        text += &output(&done.text, len, TEXT_MOST - text.len(), of);
    } else if step.tool == tool::READ && !done.text.is_empty() {
        text.push('\n');
        text += &String::from_utf8_lossy(&done.text);
    }
    (true, text)
}
