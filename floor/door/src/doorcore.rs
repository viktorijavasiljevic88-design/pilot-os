//! Everything the door decides, without any kernel call (contract, 14.2).
//!
//! NOT THE WHOLE DOOR YET: NO RULES AND NO PLACES. Nothing can leave through
//! this door: a world hears of no places, and every ASK gets "never left".
//!
//! What is here is the way of a step (10.8), and the record:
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
//! - A world that breaks goes back to its last good moment by itself. After
//!   three breaks without a finished step in between it stays stopped (10.7).
//! - Whenever a world is put back, the step that runs and those in line end
//!   with an error that says so.
//! - The gate opens only when GO is on the disk (10.4).
//!
//! What a world and history must do next follows from the state of `World`,
//! in one place: `Door::go_on`. The event handlers only change that state.
//! What stands in the record changes it in one place too, `learn.rs`: at the
//! start with every record of the disk, later with the same records when they
//! are written.
//!
//! What the agent reads is not written here. The door gives the facts, and the
//! port makes the words from them (`To::reply`). What the owner reads on the
//! screen is in `tell.rs`.

mod learn;
mod tell;

use abi::kinds::{history, port, say, screen, tool, world as kind};
use abi::rec::{self, KEPT_NOTHING};
use abi::{
    LOOK_BROKEN, LOOK_EMPTY, MSG_MAX, NO_LIMIT, W_HISTORY, W_PORT, W_SCREEN, W_WORLD, WHO_FLOOR,
    WORLDS, WorldLook, msg,
};
use alloc::collections::{BTreeSet, VecDeque};
use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use core::mem::take;
use histfmt::Rec;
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
/// The time limit of `read` and `write`, in seconds (10.8).
const SHORT_TOOL: u32 = 10;
/// So long a world may take for its HELLO after it was put back.
const HELLO_LIMIT: u64 = 15 * SECOND;
/// And so long the answer to `back` waits for it, to name the jobs.
const REPORT_LIMIT: u64 = 5 * SECOND;
/// After this many breaks without a finished step a world stays stopped (10.7).
const BREAKS_MOST: u8 = 3;
/// So many calls of `back` may wait for history. Each takes a few milliseconds.
const BACKS_MOST: usize = 4;
/// The arguments of a tool: they must fit into a record (9.2) and its message.
const ARGS_MOST: usize = 64_000;
/// Of a text that goes to the agent. A whole answer has 8,000 bytes (12.2).
const TEXT_MOST: usize = 8_000;
/// `read` gets at most so many bytes, so that the first line fits too.
const READ_MOST: u32 = 7_700;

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

impl Step {
    /// The body of its STEP record (9.2). `exit`: why it ended without a DONE.
    fn record(&self, world: u8, exit: i32) -> Vec<u8> {
        let (exit, len) = match &self.done {
            None => (exit, 0),
            Some(done) if !done.ok => (rec::EXIT_FAILED, done.len),
            Some(done) if done.job != 0 => (rec::EXIT_JOB, done.len),
            Some(done) => (done.exit.clamp(0, 255), done.len),
        };
        let m = histfmt::Put::new().u32(self.number).u8(world).u8(self.tool);
        m.str(&self.args).u32(exit as u32).u64(len).done()
    }
}

/// A put-back that was asked for.
struct Back {
    to: u32,
    by: u8,
    note: Vec<u8>,
    from: Option<u32>,
    /// The steps that waited in line when history was asked. They end with it.
    ended: Vec<Step>,
}

/// The question that history has not answered yet. One at a time in each world.
enum Asked {
    Save,
    Back(Back),
}

/// A `back` that is done. It waits for HELLO, which names the jobs.
struct Report {
    from: Option<u32>,
    facts: Vec<u64>,
    note: Vec<u8>,
    until: u64,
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
    /// What the record says (`learn.rs`).
    known: learn::Known,
    doing: Option<Step>,
    line: VecDeque<Step>,
    asked: Option<(u32, Asked)>,
    backs: VecDeque<Back>,
    report: Option<Report>,
    broken: Option<WorldLook>,
    /// Why nothing runs in it, until it is put back or for good: three breaks
    /// without a finished step (10.7), no whole moment before the break, its
    /// part of the record is used up (9.6), or none of its moments is whole (9.5).
    stopped: Option<u8>,
    /// Commands that go on, as far as the door knows.
    jobs: BTreeSet<u32>,
}

/// What the door sends, and what goes with it.
struct To {
    out: Vec<Out>,
    next_id: u32,
    /// The record code after the last record that history has spoken of.
    code: (u64, [u8; 8]),
}

impl To {
    fn send(&mut self, wire: u32, m: Put) {
        self.out.push(Out::Msg { wire, m: m.done() });
    }

    /// A question with an id of its own.
    fn ask(&mut self, wire: u32, kind: u16, fields: impl FnOnce(Put) -> Put) -> u32 {
        let id = self.next_id;
        self.next_id = id.checked_add(1).unwrap_or(1); // 0 is for what history says unasked
        self.send(wire, fields(Put::new(kind, id)));
        id
    }

    /// REPLY (section 11): `what` there is to say, and the facts for it.
    fn reply(&mut self, from: Option<u32>, moment: u32, what: u16, facts: &[u64], texts: &[&[u8]]) {
        let Some(id) = from else {
            return;
        };
        let ok = what <= say::BACK;
        let m = Put::new(port::REPLY, id).u8(ok as u8).u32(moment);
        let m = m.u64(self.code.0).raw(&self.code.1).u16(what);
        let m = facts
            .iter()
            .fold(m.u16(facts.len() as u16), |m, fact| m.u64(*fact));
        // Whatever a world sends, the answer fits into its message and is not lost.
        let one = |m: Put, text: &&[u8]| m.str(&text[..text.len().min(TEXT_MOST)]);
        self.send(W_PORT, texts.iter().fold(m.u16(texts.len() as u16), one));
    }
}

pub struct Door {
    starts: u64,
    now: (u64, u64),
    open: bool,
    closed_at: u64,
    /// How often F12 has stopped the PC, as the kernel counts it.
    stops: u32,
    /// GO is in the record or on its way there, and no STOP after it.
    went: bool,
    /// The LOG with GO that history has not answered yet, and the `stops` of its WANTGO.
    going: Option<(u32, u32)>,
    /// `older` of the last BOOT (9.5), and `full` as history has said it last (9.6).
    older: u8,
    full: [u8; 3],
    /// Why nothing runs until the next start, as the strip says it.
    lost: Option<String>,
    worlds: Vec<World>,
    to: To,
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
            now: (0, 0),
            open: false,
            closed_at: 0,
            stops: 0,
            went: false,
            going: None,
            older: 0,
            full: [0; 3],
            lost: None,
            worlds: (0..WORLDS as u8).map(World::new).collect(),
            to: To {
                out: Vec::new(),
                next_id: 1,
                code: (0, [0; 8]),
            },
            strip: Vec::new(),
            page: Vec::new(),
            shows: None,
            dropped: 0,
        }
    }

    /// One RECORDS at the start; together they hold every record once, from
    /// number 1 on. True: it was the last one. None: it is something else.
    pub fn replay(&mut self, m: &[u8]) -> Option<bool> {
        let (history::RECORDS, 0, mut get) = Get::open(m)? else {
            return None;
        };
        let (last, count) = (get.u8()? != 0, get.u16()?);
        let one = |_| {
            Some(Rec {
                no: get.u64()?,
                time: get.u64()?,
                kind: get.u16()?,
                body: get.str(MSG_MAX)?.to_vec(),
            })
        };
        let records = (0..count).map(one).collect::<Option<Vec<_>>>()?;
        self.end(get)?;
        records.iter().for_each(|record| self.learn(record));
        Some(last)
    }

    /// Once, after the last `replay`: how often this PC has started, and the
    /// size of each world, 0 = it is not in this image.
    pub fn begin(&mut self, now: (u64, u64), starts: u64, pages: &[u32], out: &mut Vec<Out>) {
        (self.now, self.starts) = (now, starts);
        // "The door counts its ids from `starts` x 65,536 on" (section 11).
        self.to.next_id = (starts as u32).wrapping_mul(65_536).max(1);
        for (world, pages) in self.worlds.iter_mut().zip(pages) {
            world.here = *pages > 0;
        }
        for w in 0..self.worlds.len() {
            let world = &self.worlds[w];
            if world.here && world.stopped.is_none() && world.known.breaks >= BREAKS_MOST {
                self.stays_stopped(w);
            }
        }
        self.show();
        out.append(&mut self.to.out);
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
                    W_PORT => self.port_says(m),
                    W_HISTORY => self.history_says(m),
                    W_SCREEN => self.screen_says(m),
                    wire => match wire.checked_sub(W_WORLD) {
                        Some(w) if w < WORLDS => self.world_says(w as usize, m),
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
                    if world.stopped.is_none() {
                        world.broken.get_or_insert(look);
                    }
                }
            }
            In::Gate { open, stops } => self.gate(open, stops),
            // The port was restarted: whoever asked through it is gone.
            In::Fresh { wire: W_PORT } => self.worlds.iter_mut().for_each(World::forget_agent),
            In::Fresh { .. } => {}
            In::Time => {}
        }
        for w in 0..self.worlds.len() {
            self.times(w);
            while self.go_on(w) {}
        }
        self.show();
        out.append(&mut self.to.out);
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
            if let Some(report) = &world.report {
                at = at.min(report.until);
            }
        }
        at
    }

    /// Writes one record (10.4). It counts from now on: history does one thing
    /// after the other, so what the door asks later is on the disk later.
    fn log(&mut self, who: u8, kind: u16, body: Vec<u8>) -> u32 {
        let fields = |m: Put| m.u8(who).u16(1).u16(kind).str(&body);
        let id = self.to.ask(W_HISTORY, history::LOG, fields);
        self.learn(&Rec {
            no: 0,
            time: self.now.1,
            kind,
            body,
        });
        id
    }

    // --- time and the gate --------------------------------------------------

    fn gate(&mut self, open: bool, stops: u32) {
        // F12 came while the PC ran, or before GO could open the gate.
        if stops != self.stops && self.went {
            if !cfg!(feature = "bad_late_go") {
                self.going = None;
            }
            self.log(WHO_FLOOR, rec::STOP, vec![rec::STOP_F12]);
        }
        self.stops = stops;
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
                if let Some(report) = &mut world.report {
                    report.until += stopped;
                }
                if !world.ready {
                    // From now on it can speak.
                    world.hello_by = world.hello_by.max(self.now.0 + HELLO_LIMIT);
                }
            }
        }
        self.open = open;
    }

    /// What ends because its time is over.
    fn times(&mut self, w: usize) {
        if !self.open {
            return;
        }
        let now = self.now.0;
        let world = &self.worlds[w];
        if let Some(step) = world.waits_for_done().filter(|step| now >= step.until) {
            let (limit, number) = (step.seconds as u64, step.number as u64);
            let facts = [GRACE / SECOND, limit, number, world.known.good as u64];
            self.no_result(w, rec::EXIT_NO_ANSWER, say::NO_ANSWER, &facts, b"");
        }
        let world = &mut self.worlds[w];
        if world.waits_for_hello() && now >= world.hello_by {
            world.end_line(&mut self.to, say::NO_HELLO, &[], b"");
        }
        if world
            .report
            .as_ref()
            .is_some_and(|report| now >= report.until)
        {
            world.report(&mut self.to, false);
        }
    }

    /// The step that runs ends without a DONE: STEP with this `exit` (9.2), and an error.
    fn no_result(&mut self, w: usize, exit: i32, what: u16, facts: &[u64], text: &[u8]) {
        if let Some(step) = self.worlds[w].doing.take() {
            self.log(w as u8, rec::STEP, step.record(w as u8, exit));
            let good = self.worlds[w].known.good;
            self.to
                .reply(step.from, good, what, facts, &[&step.what, text]);
        }
    }

    // --- the next thing ------------------------------------------------------

    /// Does the one thing that the state of a world asks for next. True: ask again.
    fn go_on(&mut self, w: usize) -> bool {
        let world = &mut self.worlds[w];
        if world.asked.is_some() || !world.here {
            return false; // history answers first
        }
        if let Some(look) = world.broken.take() {
            self.broke(w, &look);
        } else if let Some(back) = world.backs.pop_front() {
            self.ask_back(w, back);
        } else if let Some(step) = world.doing.as_ref().filter(|step| step.done.is_some()) {
            // MOMENT and STEP go to the disk together, before anybody hears of the result.
            let record = step.record(w as u8, 0);
            let id = self.to.ask(W_HISTORY, history::SAVE, |m| {
                let m = m.u8(w as u8).u8(rec::WHY_STEP).u32(step.number).str(b"");
                m.u16(1).u16(rec::STEP).str(&record)
            });
            world.asked = Some((id, Asked::Save));
        } else {
            return self.begin_step(w);
        }
        true
    }

    /// BACK to history. The steps in line end with it.
    fn ask_back(&mut self, w: usize, back: Back) {
        let world = &mut self.worlds[w];
        // The world is put back again before it could say its HELLO.
        world.report(&mut self.to, false);
        let fields = |m: Put| m.u8(w as u8).u32(back.to).u8(back.by).str(&back.note);
        let id = self.to.ask(W_HISTORY, history::BACK, fields);
        let ended = take(&mut world.line).into();
        world.asked = Some((id, Asked::Back(Back { ended, ..back })));
    }

    /// HOLD: history keeps the world stopped, and only a `back` changes that.
    fn stays_stopped(&mut self, w: usize) {
        self.worlds[w].stopped = Some(say::BROKE);
        let on = |m: Put| m.u8(w as u8).u8(1);
        self.to.ask(W_HISTORY, history::HOLD, on);
    }

    /// A broken world goes back to its last good moment, or it stays stopped (10.7).
    fn broke(&mut self, w: usize, look: &WorldLook) {
        let (number, known) = (w as u8, &self.worlds[w].known);
        let (to, times) = (known.good, known.breaks.saturating_add(1));
        let m = histfmt::Put::new().u8(number).u32(look.vector);
        let m = m.u64(look.error).u64(look.addr).u64(look.rip);
        self.log(number, rec::BROKE, m.u8(times).done());
        if times >= BREAKS_MOST {
            return self.stays_stopped(w);
        }
        self.ask_back(
            w,
            Back {
                to,
                by: rec::BY_FLOOR,
                note: b"the world broke".to_vec(),
                from: None,
                ended: Vec::new(),
            },
        );
    }

    /// Starts the next step in line, if the world can take one.
    fn begin_step(&mut self, w: usize) -> bool {
        if let Some((facts, text)) = self.stopped(w) {
            let what = say::STOPPED_WHILE_IT_RAN;
            self.no_result(w, rec::EXIT_UNDONE, what, &facts, &text);
            self.worlds[w].end_line(&mut self.to, say::STOPPED_IN_LINE, &facts, &text);
            return false;
        }
        let world = &mut self.worlds[w];
        if world.doing.is_some() || !world.ready {
            return false;
        }
        let Some(mut step) = world.line.pop_front() else {
            return false;
        };
        let changes = matches!(step.tool, tool::RUN | tool::WRITE);
        if let Some((by, to)) = world.known.news.take_if(|_| changes) {
            // The agent does not know yet that the world was put back (10.7).
            let facts = world.with_jobs(vec![by as u64, to as u64]);
            let (good, texts) = (
                world.known.good,
                [&step.what[..], world.known.broke.as_bytes()],
            );
            self.to.reply(step.from, good, say::NEWS, &facts, &texts);
            return true;
        }
        step.number = world.known.step.saturating_add(1);
        step.began = self.now.0;
        step.until = self.now.0 + step.seconds as u64 * SECOND + GRACE;
        let fields = |m: Put| m.u8(step.tool).u32(step.number).raw(&step.args);
        step.call = self.to.ask(W_WORLD + w as u32, kind::CALL, fields);
        world.known.begins(step.number, step.what.clone());
        world.doing = Some(step);
        true
    }

    // --- the agent -----------------------------------------------------------

    /// TOOL (section 11). None: not a good message.
    fn port_says(&mut self, m: &[u8]) -> Option<()> {
        let (what, id, mut get) = Get::open(m)?;
        if what != port::TOOL {
            return None;
        }
        let (w, number, from) = (get.u8()? as usize, get.u8()?, Some(id));
        let mut args = m.get(10..).filter(|args| args.len() <= ARGS_MOST)?.to_vec();
        if !self.worlds.get(w).is_some_and(|world| world.here) {
            let texts: [&[u8]; 1] = [b"this call"];
            self.to.reply(from, 0, say::NO_WORLD, &[w as u64], &texts);
            return Some(());
        }
        let moment = self.worlds[w].known.moment;
        match number {
            tool::STATUS => {
                get.end()?;
                self.status(w, from);
            }
            tool::STEPS => {
                let (first, count) = (get.u32()?, get.u32()?);
                get.end()?;
                let known = &self.worlds[w].known;
                let lines = known.steps(first, count as usize);
                let lines: Vec<&[u8]> = lines.iter().map(|line| &line[..]).collect();
                let facts = [first as u64, known.step as u64];
                self.to.reply(from, moment, say::STEPS, &facts, &lines);
            }
            tool::BACK => {
                let (to, note) = (get.u32()?, get.str(MSG_MAX)?.to_vec());
                get.end()?;
                let (by, ended) = (rec::BY_AGENT, Vec::new());
                if self.worlds[w].backs.len() >= BACKS_MOST {
                    let (facts, texts): (_, [&[u8]; 1]) = ([BACKS_MOST as u64], [b"back"]);
                    self.to
                        .reply(from, moment, say::TOO_MANY_BACKS, &facts, &texts);
                } else {
                    self.worlds[w].backs.push_back(Back {
                        to,
                        by,
                        note,
                        from,
                        ended,
                    });
                }
            }
            _ => {
                let (what, seconds) = describe(number, &args)?;
                if self.worlds[w].line.len() >= LINE_MOST {
                    let facts = [LINE_MOST as u64];
                    self.to
                        .reply(from, moment, say::TOO_MANY_STEPS, &facts, &[&what]);
                    return Some(());
                }
                if number == tool::READ {
                    // One answer holds 8,000 bytes with its lines, so 7,700 of the file (12.1).
                    let (_, most) = args.split_last_chunk_mut()?;
                    *most = u32::from_le_bytes(*most).min(READ_MOST).to_le_bytes();
                }
                self.worlds[w].line.push_back(Step {
                    from,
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
                });
            }
        }
        Some(())
    }

    // --- the world -----------------------------------------------------------

    fn world_says(&mut self, w: usize, m: &[u8]) -> Option<()> {
        let wire = W_WORLD + w as u32;
        let (what, id, mut get) = Get::open(m)?;
        let world = &mut self.worlds[w];
        match what {
            kind::HELLO => {
                let count = get.u16()?;
                let jobs = (0..count).map(|_| get.u32());
                world.jobs = jobs.collect::<Option<_>>()?;
                get.end()?;
                // A step that ran when the power failed is not in the record,
                // but it may run on as a job. It gets its STEP now (10.8).
                let next = world.known.step.saturating_add(1);
                if !world.ready && world.jobs.contains(&next) {
                    let news = (rec::BY_START, world.known.moment);
                    world.known.news.get_or_insert(news);
                    let m = histfmt::Put::new().u32(next).u8(w as u8).u8(0).str(b"");
                    let m = m.u32(rec::EXIT_JOB as u32).u64(0);
                    self.log(w as u8, rec::STEP, m.done());
                }
                let world = &mut self.worlds[w];
                world.ready = true;
                self.to.send(wire, Put::new(kind::PLACES, id).u16(0));
                world.report(&mut self.to, true);
                // "On HELLO the door ends all open exchanges of that world"
                // (section 11). After a put-back none is open any more. A world
                // that says HELLO in the middle of a step has forgotten the step.
                if world.waits_for_done().is_some() {
                    self.no_result(w, rec::EXIT_NO_ANSWER, say::ANEW, &[], b"");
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
                let waits = |step: &&mut Step| step.call == id && step.done.is_none();
                let step = world.doing.as_mut().filter(waits)?;
                if done.ok && step.tool == tool::RUN && done.job != 0 {
                    world.jobs.insert(step.number);
                }
                if done.ok && step.tool == tool::JOB && done.job == 0 {
                    let job = histfmt::Get(&step.args).u32();
                    job.map(|job| world.jobs.remove(&job));
                }
                step.done = Some(done);
            }
            kind::ASK => {
                // There is no way out: the request never left (result 1).
                self.to.send(wire, Put::new(kind::END, id).u8(1));
            }
            kind::GONE => {}
            _ => return None,
        }
        Some(())
    }

    // --- history ---------------------------------------------------------------

    fn history_says(&mut self, m: &[u8]) -> Option<()> {
        let (what, id, mut get) = Get::open(m)?;
        match what {
            history::LOGGED => {
                get.u64()?;
                self.end(get)?;
                // GO is on the disk, and nobody has pressed F12 since: now the
                // screen may open the gate. The kernel looks once more.
                if let Some((_, stops)) = self.going.take_if(|going| going.0 == id) {
                    self.to.send(W_SCREEN, Put::new(screen::GOOK, 0).u32(stops));
                }
            }
            history::SAVED => {
                let (w, moment, _no) = (get.u8()? as usize, get.u32()?, get.u64()?);
                get.u32()?;
                self.end(get)?;
                let world = self.worlds.get_mut(w)?;
                let answers =
                    |asked: &mut (u32, Asked)| asked.0 == id && matches!(asked.1, Asked::Save);
                let step = match world.asked.take_if(answers) {
                    Some(_) => world.doing.take(),
                    None if id == 0 => None, // by the timer of history (9.3)
                    None => return None,
                };
                self.saved(w, moment, step);
            }
            history::BACKED => {
                let (w, to, kept_as) = (get.u8()? as usize, get.u32()?, get.u32()?);
                get.u64()?;
                self.end(get)?;
                let world = self.worlds.get_mut(w)?;
                match world.asked.take() {
                    Some((asked, Asked::Back(back))) if asked == id && back.to == to => {
                        self.backed(w, back, kept_as)
                    }
                    other => {
                        world.asked = other;
                        return None;
                    }
                }
            }
            history::HELD => {
                let w = get.u8()? as usize;
                get.end()?;
                if id == 0 {
                    self.worlds.get_mut(w)?.stopped = Some(say::NO_ROOM);
                }
            }
            history::FAILED => {
                let (why, count) = (get.u8()?, get.u16()?);
                let near = (0..count).map(|_| get.u32());
                let near = near.collect::<Option<Vec<_>>>()?;
                let text = get.str(MSG_MAX)?;
                get.end()?;
                let asks = |world: &World| world.asked.as_ref().is_some_and(|asked| asked.0 == id);
                if id == 0 || self.going.take_if(|going| going.0 == id).is_some() {
                    // Without a GO in the record the gate never opens again.
                    self.lost = Some(String::from_utf8_lossy(text).into_owned());
                } else if let Some(w) = self.worlds.iter().position(asks) {
                    self.failed(w, why, &near, text);
                }
                // Else it was a LOG for a world without room. Its next save finds none either.
            }
            _ => return None,
        }
        Some(())
    }

    /// The end of LOGGED, SAVED, BACKED and RECORDS: the record code, and how full the record is.
    fn end(&mut self, mut get: Get) -> Option<()> {
        let code = (get.u64()?, get.raw(8)?.try_into().ok()?);
        let full = get.raw(3)?.try_into().ok()?;
        get.end()?;
        (self.to.code, self.full) = (code, full);
        Some(())
    }

    /// A moment is on the disk: after a step, or by the timer.
    fn saved(&mut self, w: usize, moment: u32, step: Option<Step>) {
        let good = self.worlds[w].known.good;
        let number = step.as_ref().map_or(0, |step| step.number);
        let why = if number > 0 {
            rec::WHY_STEP
        } else {
            rec::WHY_TIMER
        };
        self.learn_moment(w, moment, why, number);
        let record = step.as_ref().map(|step| step.record(w as u8, 0));
        if let Some(body) = record {
            let (no, time, kind) = (0, self.now.1, rec::STEP);
            self.learn(&Rec {
                no,
                time,
                kind,
                body,
            });
        }
        let world = &mut self.worlds[w];
        if world.broken.is_none() {
            if let Some(step) = step {
                self.result(&step, moment);
            }
            return;
        }
        // The world broke while its moment was being saved, so this moment may
        // hold a broken world. A break goes back to the one before it (9.3).
        world.known.good = good;
        if let Some(step) = step {
            let facts = [good as u64, moment as u64];
            self.to
                .reply(step.from, good, say::BROKE_AFTER, &facts, &[&step.what]);
        }
    }

    /// The world is put back (10.7, 10.8).
    fn backed(&mut self, w: usize, back: Back, kept_as: u32) {
        let (to, before) = (back.to, self.worlds[w].known.moment);
        let held = self.worlds[w].stopped.is_some();
        if kept_as != KEPT_NOTHING {
            self.learn_moment(w, kept_as, rec::WHY_BACK, 0);
        }
        let undone = self.worlds[w].known.undone(to);
        let body = histfmt::Put::new().u8(w as u8).u32(to).u32(kept_as);
        self.learn(&Rec {
            no: 0,
            time: self.now.1,
            kind: rec::BACK,
            body: body.u8(back.by).str(&back.note).done(),
        });
        if held {
            let off = |m: Put| m.u8(w as u8).u8(0);
            self.to.ask(W_HISTORY, history::HOLD, off);
        }
        let world = &mut self.worlds[w];
        // A break from before this put-back is repaired. If it broke again
        // since, the next LOOK says so.
        (world.broken, world.ready) = (None, false);
        world.hello_by = self.now.0 + HELLO_LIMIT;

        // The step that runs and those in line end with an error that says so.
        let told = world.doing.is_some() || !back.ended.is_empty();
        let (facts, broke) = ([back.by as u64, to as u64], world.known.broke.clone());
        let broke = broke.as_bytes();
        let what = say::BACK_WHILE_IT_RAN;
        self.no_result(w, rec::EXIT_UNDONE, what, &facts, broke);
        for step in &back.ended {
            let texts = [&step.what[..], broke];
            self.to
                .reply(step.from, to, say::BACK_IN_LINE, &facts, &texts);
        }
        let world = &mut self.worlds[w];
        if told || back.by == rec::BY_AGENT {
            world.known.news = None;
        }
        if back.by == rec::BY_AGENT {
            let (why, step) = world.known.about(to);
            let count = undone.len() as u64;
            let facts = [to, why as u32, step, kept_as, before, 0].map(u64::from);
            let undone = undone.iter().take(say::NAMES_MOST).map(|step| *step as u64);
            world.report = Some(Report {
                from: back.from,
                facts: facts.into_iter().chain([count]).chain(undone).collect(),
                note: back.note,
                until: self.now.0 + REPORT_LIMIT,
            });
        }
    }

    /// History did not do it.
    fn failed(&mut self, w: usize, why: u8, near: &[u32], text: &[u8]) {
        let world = &mut self.worlds[w];
        if why == 2 {
            world.stopped = Some(say::NO_ROOM);
        }
        match world.asked.take() {
            None => {}
            Some((_, Asked::Save)) => {
                let Some(step) = world.doing.take() else {
                    return;
                };
                let (what, good) = (step.what.clone(), world.known.good);
                world.known.ends(step.number, None, "not kept", what);
                self.to
                    .reply(step.from, good, say::NOT_KEPT, &[], &[&step.what, text]);
            }
            Some((_, Asked::Back(back))) => {
                if back.by == rec::BY_FLOOR {
                    world.stopped.get_or_insert(say::NO_WAY_BACK);
                }
                let near = near.iter().map(|moment| *moment as u64);
                let facts: Vec<u64> = [why as u64].into_iter().chain(near).collect();
                let what = format!("back to moment {}", back.to);
                let (moment, texts) = (world.known.moment, [what.as_bytes(), text]);
                self.to
                    .reply(back.from, moment, say::NOT_BACK, &facts, &texts);
                // The steps in line go on as if nothing had been asked.
                for step in back.ended.into_iter().rev() {
                    world.line.push_front(step);
                }
            }
        }
    }

    // --- the screen ------------------------------------------------------------

    fn screen_says(&mut self, m: &[u8]) -> Option<()> {
        let (what, _, mut get) = Get::open(m)?;
        match what {
            // Only the list of view 1, Steps, is built.
            screen::SHOW => {
                let (view, first, _world, key) = (get.u8()?, get.u32()?, get.u8()?, get.u32()?);
                get.end()?;
                if view != 1 || key != 0 {
                    return None;
                }
                // The screen gets this page now and after every change of the list.
                self.shows = Some(first);
                self.page.clear();
            }
            screen::WANTGO => {
                let stops = get.u32()?;
                get.end()?;
                // A G from before the last F12 counts no more.
                if !self.open && self.going.is_none() && stops == self.stops {
                    self.going = Some((self.log(WHO_FLOOR, rec::GO, Vec::new()), stops));
                }
            }
            _ => return None,
        }
        Some(())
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
            known: learn::Known::default(),
            doing: None,
            line: VecDeque::new(),
            asked: None,
            backs: VecDeque::new(),
            report: None,
            broken: None,
            stopped: None,
            jobs: BTreeSet::new(),
        }
    }

    /// The step that waits for a DONE. While history puts the world back, no
    /// DONE can come, and the put-back ends the step.
    fn waits_for_done(&self) -> Option<&Step> {
        let step = self.doing.as_ref().filter(|step| step.done.is_none())?;
        (!matches!(self.asked, Some((_, Asked::Back(_))))).then_some(step)
    }

    fn waits_for_hello(&self) -> bool {
        !self.ready && self.stopped.is_none() && self.asked.is_none() && !self.line.is_empty()
    }

    /// The steps in line end with the same error.
    fn end_line(&mut self, to: &mut To, what: u16, facts: &[u64], text: &[u8]) {
        for step in take(&mut self.line) {
            to.reply(step.from, self.known.good, what, facts, &[&step.what, text]);
        }
    }

    fn forget_agent(&mut self) {
        let steps = self.doing.iter_mut().chain(&mut self.line);
        steps.for_each(|step| step.from = None);
        self.backs.iter_mut().for_each(|back| back.from = None);
        if let Some((_, Asked::Back(back))) = &mut self.asked {
            back.from = None;
            back.ended.iter_mut().for_each(|step| step.from = None);
        }
        if let Some(report) = &mut self.report {
            report.from = None;
        }
    }

    /// The answer to a `back` that is done, if it still waits. `heard`: the
    /// world has said HELLO, so its jobs are known.
    fn report(&mut self, to: &mut To, heard: bool) {
        if let Some(mut report) = self.report.take() {
            if heard {
                report.facts[5] = 1;
                report.facts = self.with_jobs(report.facts);
            }
            let (moment, note) = (self.known.moment, &report.note[..]);
            to.reply(report.from, moment, say::BACK, &report.facts, &[note]);
        }
    }

    /// Facts, and behind them the jobs that still run.
    fn with_jobs(&self, mut facts: Vec<u64>) -> Vec<u64> {
        let jobs = self.jobs.iter().take(say::NAMES_MOST);
        facts.extend(jobs.map(|job| *job as u64));
        facts
    }
}

/// A tool and its first argument, for people: `run id -u`; and its time limit
/// in seconds. None: these are not the arguments of a tool that the world does.
fn describe(tool: u8, args: &[u8]) -> Option<(Vec<u8>, u32)> {
    let mut get = histfmt::Get(args);
    let (what, seconds) = match tool {
        tool::RUN => {
            let (cmd, _dir) = (get.str()?, get.str()?);
            ([b"run ", cmd].concat(), get.u32()?)
        }
        tool::JOB => {
            let (job, seconds, stop) = (get.u32()?, get.u32()?, get.u8()?);
            let stop = if stop == 0 { "" } else { " stop" };
            (format!("job {job}{stop}").into_bytes(), seconds)
        }
        tool::READ => {
            let path = get.str()?;
            get.raw(8 + 4)?;
            ([b"read ", path].concat(), SHORT_TOOL)
        }
        tool::WRITE => {
            let (path, _has_old) = (get.str()?, get.u8()?);
            let _texts = (get.str()?, get.str()?);
            ([b"write ", path].concat(), SHORT_TOOL)
        }
        _ => return None,
    };
    get.end()?;
    Some((what, seconds))
}
