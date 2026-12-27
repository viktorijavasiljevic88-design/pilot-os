//! Everything the door decides, without any kernel call (contract, 14.2).
//!
//! In this file is the way of a step (10.8):
//!
//! ```text
//! port: TOOL -> world: CALL -> DONE -> history: SAVE -> SAVED -> port: REPLY
//! ```
//!
//! - One step at a time in each world, and up to 16 wait in line.
//! - `status`, `steps` and `back` never wait in that line, so they work while
//!   a step runs and in a wrecked world.
//! - A world that gives no answer 5 s after the limit of a tool: the agent
//!   gets an error that offers `back`. While the PC is stopped no time counts:
//!   all limits are on `Door::clock`, which stands still then.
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
//! The other files:
//!
//! - `sends.rs`: what has left and what waits, and the facts for the decision
//!   about a request (10.2). `ways.rs`: the way of a request to a sender and
//!   of its answer back (10.4, 10.5).
//! - `tell.rs`: the facts for the agent. Their words are not written here: the
//!   port makes them (`To::reply`). `owner.rs`: what the owner sees and decides.

mod learn;
mod owner;
mod sends;
mod tell;
mod ways;

use crate::places::Place;
use abi::kinds::{history, port, say, screen, tool, world as kind};
use abi::rec::{self, KEPT_NOTHING};
use abi::{
    LOOK_BROKEN, MSG_MAX, NO_LIMIT, W_HISTORY, W_PORT, W_SCREEN, W_SENDER, W_WORLD, WHO_FLOOR,
    WORLDS, WorldLook, msg,
};
use alloc::collections::{BTreeMap, BTreeSet, VecDeque};
use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use core::mem::take;
use histfmt::Rec;
use rt::{Get, Put};
use sends::{Asker, ON_ITS_WAY, Sent, State};
use ways::{Ear, Exchange, SENDERS, Stage, Tell, What};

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
/// The records of one LOG have at most so many bytes, so that it fits into a message.
const LOG_MOST: usize = 62_000;
/// `send` waits so long for an answer, and `wait` at most so long, in seconds.
const SEND_LIMIT: u64 = 60;
const LIMIT_MOST: u64 = 600;
/// A step names at most so many of its sends, and the door keeps those of so many steps.
const EVENTS_MOST: usize = 50;

/// What a DONE of the world says (section 11).
struct Done {
    ok: bool,
    exit: i32,
    job: u32,
    len: u64,
    text: Vec<u8>,
}

/// One use of a tool that the world does.
#[derive(Default)]
struct Step {
    /// The id of its TOOL.
    from: u32,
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
    /// `Door::stopped_for` when it began.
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

impl Back {
    fn new(to: u32, by: u8, note: &[u8], from: Option<u32>) -> Back {
        let (note, ended) = (note.to_vec(), Vec::new());
        Back {
            to,
            by,
            note,
            from,
            ended,
        }
    }
}

/// The question that history has not answered yet. One at a time in each world.
enum Asked {
    Save,
    Back(Back),
}

/// A `back` that is done. It waits for HELLO, which names the jobs.
struct Report {
    from: Option<u32>,
    say: Say,
    until: u64,
}

/// The facts of a REPLY: numbers and texts.
#[derive(Default)]
struct Say {
    facts: Vec<u64>,
    texts: Vec<Vec<u8>>,
}

/// What became of a request of a command (10.5): `kinds::fate`, the number of
/// the send, the place, and why.
type Event = (u8, u32, Vec<u8>, Vec<u8>);

#[derive(Default)]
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
    /// For the result of a step, or of the job that it has become.
    events: BTreeMap<u32, Vec<Event>>,
}

/// The next LOG: whose share its records use, its id, how many they are (0:
/// there is none), and their bytes.
#[derive(Default)]
struct Log {
    who: u8,
    id: u32,
    count: u16,
    records: Vec<u8>,
}

/// What the door sends, and what goes with it.
#[derive(Default)]
struct To {
    out: Vec<Out>,
    next_id: u32,
    log: Log,
    /// The LOGs for the share of the floor that history has not answered yet.
    floor: BTreeSet<u32>,
    /// The record code after the last record that history has spoken of.
    code: (u64, [u8; 8]),
}

impl To {
    fn send(&mut self, wire: u32, m: Put) {
        self.out.push(Out::Msg { wire, m: m.done() });
    }

    fn id(&mut self) -> u32 {
        let id = self.next_id;
        self.next_id = id.checked_add(1).unwrap_or(1); // 0 is for what history says unasked
        id
    }

    /// A question with an id of its own.
    fn ask(&mut self, wire: u32, kind: u16, fields: impl FnOnce(Put) -> Put) -> u32 {
        if wire == W_HISTORY {
            self.flush(); // the records in their order
        }
        let id = self.id();
        self.send(wire, fields(Put::new(kind, id)));
        id
    }

    /// A record for the next LOG. Gives its number until history has written it.
    fn log(&mut self, who: u8, kind: u16, body: &[u8]) -> u64 {
        if self.log.who != who || self.log.records.len() + body.len() >= LOG_MOST {
            self.flush();
        }
        if self.log.count == 0 {
            (self.log.who, self.log.id) = (who, self.id());
        }
        let (log, record) = (&mut self.log, histfmt::Put::new().u16(kind).str(body));
        let no = ON_ITS_WAY | (log.id as u64) << 16 | log.count as u64;
        log.records.extend(record.done());
        log.count += 1;
        no
    }

    /// Does the next small record of `who` go to the disk in one group with the record `no`?
    fn goes_with(&self, no: u64, who: u8) -> bool {
        let (log, same) = (&self.log, ON_ITS_WAY >> 16 | self.log.id as u64);
        let there = log.count > 0 && no >> 16 == same && log.who == who;
        there && log.records.len() + 100 < LOG_MOST
    }

    fn flush(&mut self) {
        let log = take(&mut self.log);
        if log.count > 0 {
            if log.who == WHO_FLOOR {
                self.floor.insert(log.id);
            }
            let m = Put::new(history::LOG, log.id).u8(log.who);
            self.send(W_HISTORY, m.u16(log.count).raw(&log.records));
        }
    }

    /// REPLY (section 11): `what` there is to say, and the facts for it.
    /// `from`: the id of its TOOL. None: nobody has asked.
    fn reply(
        &mut self,
        from: impl Into<Option<u32>>,
        moment: u32,
        what: u16,
        facts: &[u64],
        texts: &[impl AsRef<[u8]>],
    ) {
        let Some(id) = from.into() else {
            return;
        };
        let ok = what < say::FAILED;
        let m = Put::new(port::REPLY, id).u8(ok as u8).u32(moment);
        let m = m.u64(self.code.0).raw(&self.code.1).u16(what);
        let m = m.u16(facts.len() as u16);
        let m = facts.iter().fold(m, |m, fact| m.u64(*fact));
        // Whatever a world sends, the answer fits into its message and is not lost.
        let mut room = MSG_MAX.saturating_sub(100 + 8 * facts.len() + 4 * texts.len());
        let mut m = m.u16(texts.len() as u16);
        for text in texts.iter().map(AsRef::as_ref) {
            let len = text.len().min(TEXT_MOST).min(room);
            room -= len;
            m = m.str(&text[..len]);
        }
        self.send(W_PORT, m);
    }
}

#[derive(Default)]
pub struct Door {
    starts: u64,
    now: (u64, u64),
    open: bool,
    /// When the gate has closed, and how long it was closed before that.
    closed_at: u64,
    stopped_for: u64,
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
    places: BTreeMap<u8, Place>,
    /// Every send of the record, and the number of the newest read.
    sends: BTreeMap<u32, Sent>,
    reads: u32,
    /// The reads that have not ended, with their world and place, and the newest ones for the owner.
    open_reads: BTreeMap<u32, (u8, u8)>,
    came_in: VecDeque<learn::Read>,
    /// The label (10.7): who has read, and which places. One label for all
    /// worlds; only a broken build looks at them one by one.
    label: [u64; WORLDS as usize],
    /// The record of the last start.
    boot: u64,
    /// What is on its way out, and who waits for something.
    exchanges: Vec<Exchange>,
    tells: Vec<Tell>,
    to: To,
    /// The last STRIP and the last page or card, and what the screen asked for.
    shown: [Vec<u8>; 2],
    shows: Option<owner::Shows>,
    dropped: u32,
}

impl Door {
    pub fn new() -> Door {
        let mut door = Door::default();
        door.worlds.extend((0..WORLDS as u8).map(World::new));
        door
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
        self.close_what_was_open();
        self.show_places();
        self.show();
        self.to.flush();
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
                    wire if wire >= W_SENDER => self.sender_says((wire - W_SENDER) as usize, m),
                    wire => self.world_says((wire - W_WORLD) as usize, m),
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
            In::Fresh { wire } if wire >= W_SENDER => {
                self.sender_is_fresh((wire - W_SENDER) as usize);
            }
            // The port was started again: it knows its old questions no more,
            // and drops the answers to them (section 12).
            In::Fresh { .. } | In::Time => {}
        }
        for w in 0..self.worlds.len() {
            self.times(w);
            while self.go_on(w) {}
        }
        self.work();
        self.show();
        self.to.flush();
        out.append(&mut self.to.out);
    }

    /// The wires that the door can take a message from now. `full`: those on
    /// which something waits for room.
    pub fn reads_from(&self, full: u64) -> u64 {
        let mut wires = (0..W_SENDER + SENDERS as u32).fold(0, |all, wire| all | msg(wire));
        for world in &self.worlds {
            // What it says while history puts it back is from the time before
            // (then the kernel throws it away) or from after it: that comes later.
            if matches!(world.asked, Some((_, Asked::Back(_)))) {
                wires &= !msg(W_WORLD + world.number as u32);
            }
        }
        for x in &self.exchanges {
            // The answer for a program stays at its sender as long as its
            // world takes nothing (section 11, "Flow control").
            let blocked = x.ear.is_some() && full & msg(W_WORLD + x.world as u32) != 0;
            if x.stage == Stage::At && blocked {
                wires &= !msg(W_SENDER + x.at as u32);
            }
        }
        wires
    }

    /// The time that counts for all limits: it stands still while the PC is stopped.
    fn clock(&self) -> u64 {
        let now = if self.open {
            self.now.0
        } else {
            self.closed_at
        };
        now.saturating_sub(self.stopped_for)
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
        at.min(self.ends_at()).saturating_add(self.stopped_for)
    }

    /// Writes one record (10.4). It counts from now on: history does one thing
    /// after the other, so what the door asks later is on the disk later. The
    /// number is not the real one until history has written it (`written`).
    fn log(&mut self, who: u8, kind: u16, body: Vec<u8>) -> u64 {
        let no = self.to.log(who, kind, &body);
        self.is_new(no, kind, body);
        no
    }

    /// A record that was not on the disk at the start.
    fn is_new(&mut self, no: u64, kind: u16, body: Vec<u8>) {
        let time = self.now.1;
        self.learn(&Rec {
            no,
            time,
            kind,
            body,
        });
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
            self.stopped_for += self.now.0.saturating_sub(self.closed_at);
        }
        self.open = open;
    }

    /// What ends because its time is over.
    fn times(&mut self, w: usize) {
        let now = self.clock();
        let world = &self.worlds[w];
        if let Some(step) = world.waits_for_done().filter(|step| now >= step.until) {
            // The world answered when it made this moment. What the timer has
            // saved since then may hold a world that hangs.
            let last = world.known.last_done().and_then(|line| line.moment);
            let moment = last.unwrap_or(0) as u64;
            let (limit, number) = (step.seconds as u64, step.number as u64);
            let facts = [GRACE / SECOND, limit, number, moment];
            self.no_result(w, rec::EXIT_NO_ANSWER, say::NO_ANSWER, &facts, b"");
        }
        let world = &mut self.worlds[w];
        if world.waits_for_hello() && now >= world.hello_by {
            world.end_line(&mut self.to, say::NO_HELLO, &[], b"");
        }
        let over = |report: &Report| now >= report.until;
        if world.report.as_ref().is_some_and(over) {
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
        self.ask_back(w, Back::new(to, rec::BY_FLOOR, b"the world broke", None));
    }

    /// Starts the next step in line, if the world can take one.
    fn begin_step(&mut self, w: usize) -> bool {
        if let Some((facts, text)) = self.stopped(w) {
            let what = say::STOPPED_WHILE_IT_RAN;
            self.no_result(w, rec::EXIT_UNDONE, what, &facts, &text);
            self.worlds[w].end_line(&mut self.to, say::STOPPED_IN_LINE, &facts, &text);
            return false;
        }
        let clock = self.clock();
        let world = &mut self.worlds[w];
        if world.doing.is_some() || !world.ready {
            return false;
        }
        let Some(mut step) = world.line.pop_front() else {
            return false;
        };
        // The broken build `bad_news` does it although the agent knows nothing (T13).
        let changes = matches!(step.tool, tool::RUN | tool::WRITE) && !cfg!(feature = "bad_news");
        if let Some((by, to, since)) = world.known.news.take_if(|_| changes) {
            // The agent does not know yet that the world was put back (10.7).
            // Its last command may have ended just before the power failed.
            let done = world.known.last_done();
            let number = done.map_or(0, |line| line.step as u64);
            let (how, what) = done.map_or(("", &b""[..]), |line| (&line.how, &line.what));
            let broke = world.known.broke.as_bytes();
            let mut say = Say {
                facts: vec![by as u64, to as u64, number],
                texts: vec![step.what, broke.into(), how.into(), what.into()],
            };
            let left: Vec<u32> = self.left_since(w, since).collect();
            self.list_sends(w, &left, &mut say);
            let world = &self.worlds[w];
            world.name_jobs(&mut say);
            let good = world.known.good;
            self.to
                .reply(step.from, good, say::NEWS, &say.facts, &say.texts);
            return true;
        }
        step.number = world.known.step.saturating_add(1);
        (step.began, step.stopped) = (clock, self.stopped_for);
        step.until = clock + step.seconds as u64 * SECOND + GRACE;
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
        let (w, number) = (get.u8()? as usize, get.u8()?);
        let mut args = m.get(10..).filter(|args| args.len() <= ARGS_MOST)?.to_vec();
        if !self.worlds.get(w).is_some_and(|world| world.here) {
            let texts: [&[u8]; 1] = [b"this call"];
            self.to.reply(id, 0, say::NO_WORLD, &[w as u64], &texts);
            return Some(());
        }
        let moment = self.worlds[w].known.moment;
        let clock = self.clock();
        let by = Asker::new(w, rec::STEP_OF_TOOL, None);
        match number {
            tool::SEND | tool::SENT | tool::WITHDRAW | tool::WAIT if self.is_busy(w) => {
                let (number, _, why) = ways::too_many();
                let texts = [&b"this call"[..], why.as_bytes()];
                self.to
                    .reply(id, moment, say::REFUSED, &[number as u64], &texts);
            }
            tool::SEND => {
                let (name, form) = (get.str(MSG_MAX)?, get.u8()?);
                let mut places = self.places.values();
                let place = places.find(|place| place.name.as_bytes() == name);
                let request = if form == 1 {
                    let given = pairs(&mut get)?;
                    place.map(|place| place.filled(&given))
                } else {
                    let (method, path) = (get.str(MSG_MAX)?, get.str(MSG_MAX)?);
                    let (headers, body) = (pairs(&mut get)?, get.str(MSG_MAX)?);
                    place.map(|place| place.request(method, path, &headers, body))
                };
                get.end()?;
                let (call, until) = ([b"send to ", name].concat(), clock + SEND_LIMIT * SECOND);
                let ear = Ear::Agent(id, call, until);
                let place = place.map_or(0, |place| place.number);
                self.ask(by, ear, place, request.unwrap_or(Err(String::new())));
            }
            tool::SENT | tool::WITHDRAW | tool::WAIT => {
                let send = get.u32()?;
                let seconds = if number == tool::WAIT { get.u32()? } else { 0 };
                get.end()?;
                if (number, send) == (tool::SENT, 0) {
                    self.sent(w, id);
                    return Some(());
                }
                let (name, how) = match number {
                    tool::SENT => ("sent", say::IN_FULL),
                    tool::WAIT => ("wait", say::ANSWER),
                    _ => ("withdraw", say::TAKEN_BACK),
                };
                let call = format!("{name} {send}").into_bytes();
                // Only the world that has asked first may take it back.
                let own = |send: &&Sent| how != say::TAKEN_BACK || send.world as usize == w;
                let mine = |send: &&Sent| send.is_of(w) && own(send);
                let Some(there) = self.sends.get(&send).filter(mine) else {
                    let facts = [send as u64];
                    self.to.reply(id, moment, say::NO_SEND, &facts, &[&call]);
                    return Some(());
                };
                let after = match (how, there.state) {
                    (say::TAKEN_BACK, State::Waits) => {
                        self.decide(send, rec::WITHDRAWN, rec::BY_AGENT)
                    }
                    _ => 0,
                };
                let until = clock + (seconds as u64).min(LIMIT_MOST) * SECOND;
                let (ear, what) = (Ear::Agent(id, call, until), What::Send(send, how));
                self.tells.push(Tell::new(by, ear, what, after));
            }
            tool::STATUS => {
                get.end()?;
                self.status(w, id);
            }
            tool::STEPS => {
                let (first, count) = (get.u32()?, get.u32()?);
                get.end()?;
                let known = &self.worlds[w].known;
                let lines = known.steps(first, count as usize);
                let facts = [first as u64, known.step as u64];
                self.to.reply(id, moment, say::STEPS, &facts, &lines);
            }
            tool::BACK => {
                let (to, note) = (get.u32()?, get.str(MSG_MAX)?);
                get.end()?;
                if self.worlds[w].backs.len() >= BACKS_MOST {
                    let (facts, texts): (_, [&[u8]; 1]) = ([BACKS_MOST as u64], [b"back"]);
                    self.to
                        .reply(id, moment, say::TOO_MANY_BACKS, &facts, &texts);
                } else {
                    let back = Back::new(to, rec::BY_AGENT, note, Some(id));
                    self.worlds[w].backs.push_back(back);
                }
            }
            _ => {
                let (what, seconds) = describe(number, &args)?;
                if self.worlds[w].line.len() >= LINE_MOST {
                    let facts = [LINE_MOST as u64];
                    self.to
                        .reply(id, moment, say::TOO_MANY_STEPS, &facts, &[&what]);
                    return Some(());
                }
                if number == tool::READ {
                    // One answer holds 8,000 bytes with its lines, so 7,700 of the file (12.1).
                    let (_, most) = args.split_last_chunk_mut()?;
                    *most = u32::from_le_bytes(*most).min(READ_MOST).to_le_bytes();
                }
                self.worlds[w].line.push_back(Step {
                    from: id,
                    tool: number,
                    args,
                    what,
                    seconds,
                    ..Step::default()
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
                // A step that ran when the power failed has no STEP in the record,
                // but it may run on as a job, or its command has asked for
                // something. It gets its STEP now, so no other step gets its number (10.8).
                let known = &mut world.known;
                let next = known.step.saturating_add(1);
                let runs = world.jobs.contains(&next);
                if !world.ready && (runs || known.asked >= next) {
                    let since = known.backs.last().map_or(0, |back| back.1);
                    let news = (rec::BY_START, known.moment, since);
                    known.news.get_or_insert(news);
                    let exit = [rec::EXIT_UNDONE, rec::EXIT_JOB][runs as usize];
                    let m = histfmt::Put::new().u32(next).u8(w as u8).u8(0).str(b"");
                    self.log(w as u8, rec::STEP, m.u32(exit as u32).u64(0).done());
                }
                // "On HELLO the door ends all open exchanges of that world"
                // (section 11), those of its programs. A world that says HELLO
                // in the middle of a step has forgotten the step, too.
                self.forget(w, None, false);
                let places = self.places.values().filter(|place| place.rules.on);
                let places: Vec<&Place> = places.collect();
                let m = Put::new(kind::PLACES, id).u16(places.len() as u16);
                let one = |m: Put, place: &&Place| {
                    let m = m.u8(place.number).str(place.name.as_bytes());
                    m.str(place.host.as_bytes())
                };
                self.to.send(wire, places.iter().fold(m, one));
                let world = &mut self.worlds[w];
                world.ready = true;
                world.report(&mut self.to, true);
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
                let (step, had, place) = (get.u32()?, get.u64()?, get.u8()?);
                let (method, path) = (get.str(MSG_MAX)?, get.str(MSG_MAX)?);
                let (headers, body) = (pairs(&mut get)?, get.str(MSG_MAX)?);
                get.end()?;
                // 0 would be the agent, and a world cannot make the numbers jump (10.8).
                if !(1..=world.known.step).contains(&step) {
                    return None;
                }
                let had = Some(had).filter(|had| *had != u64::MAX);
                let there = self.places.get(&place);
                let request = there.map(|place| place.request(method, path, &headers, body));
                let request = request.unwrap_or(Err(String::new()));
                self.ask(Asker::new(w, step, had), Ear::Program(id), place, request);
            }
            kind::GONE => {
                get.end()?;
                self.forget(w, Some(id), false);
            }
            _ => return None,
        }
        Some(())
    }

    // --- history ---------------------------------------------------------------

    fn history_says(&mut self, m: &[u8]) -> Option<()> {
        let (what, id, mut get) = Get::open(m)?;
        match what {
            history::LOGGED => {
                let first = get.u64()?;
                self.end(get)?;
                self.to.floor.remove(&id);
                self.written(id, Some(first));
                // GO is on the disk, and nobody has pressed F12 since: now the
                // screen may open the gate. The kernel looks once more.
                if let Some((_, stops)) = self.going.take_if(|going| going.0 == id) {
                    self.to.send(W_SCREEN, Put::new(screen::GOOK, 0).u32(stops));
                }
            }
            history::SAVED => {
                let (w, moment, no) = (get.u8()? as usize, get.u32()?, get.u64()?);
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
                self.saved(w, moment, no, step);
            }
            history::RECORDS => {
                let (_last, count) = (get.u8()?, get.u16()?);
                let mut record = None;
                for _ in 0..count {
                    get.raw(8 + 8)?;
                    record = Some((get.u16()?, get.str(MSG_MAX)?));
                }
                self.end(get)?;
                self.read_again(id, record)?;
            }
            history::BACKED => {
                let (w, to, kept_as) = (get.u8()? as usize, get.u32()?, get.u32()?);
                let no = get.u64()?;
                self.end(get)?;
                let world = self.worlds.get_mut(w)?;
                match world.asked.take() {
                    Some((asked, Asked::Back(back))) if asked == id && back.to == to => {
                        self.backed(w, back, kept_as, no)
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
                if id == 0 || self.to.floor.remove(&id) {
                    // The disk has failed, or the part of the record for GO, KEY
                    // and what the owner decides is full. Then nothing goes on (9.6).
                    self.going = None;
                    self.lost = Some(String::from_utf8_lossy(text).into_owned());
                } else if let Some(w) = self.worlds.iter().position(asks) {
                    self.failed(w, why, &near, text);
                } else if self.read_again(id, None).is_none() {
                    // A LOG for a world without room. Its next save finds none either.
                    self.written(id, None);
                }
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

    /// A moment is on the disk with the record `no`: after a step, or by the timer.
    fn saved(&mut self, w: usize, moment: u32, no: u64, step: Option<Step>) {
        let good = self.worlds[w].known.good;
        let number = step.as_ref().map_or(0, |step| step.number);
        let why = [rec::WHY_TIMER, rec::WHY_STEP][(number > 0) as usize];
        self.learn_moment(w, moment, no, why, number);
        let world = &mut self.worlds[w];
        let broke = world.broken.is_some();
        if broke {
            // The world broke while its moment was being saved, so this moment may
            // hold a broken world. A break goes back to the one before it (9.3).
            world.known.good = good;
        }
        let Some(step) = step else {
            return;
        };
        self.is_new(no + 1, rec::STEP, step.record(w as u8, 0));
        if broke {
            let facts = [good as u64, moment as u64];
            self.to
                .reply(step.from, good, say::BROKE_AFTER, &facts, &[&step.what]);
        } else {
            self.result(w, &step, moment);
        }
    }

    /// The world is put back (10.7, 10.8). `no`: the number of the BACK record.
    fn backed(&mut self, w: usize, back: Back, kept_as: u32, no: u64) {
        let (to, before) = (back.to, self.worlds[w].known.moment);
        let held = self.worlds[w].stopped.is_some();
        if kept_as != KEPT_NOTHING {
            self.learn_moment(w, kept_as, no.saturating_sub(1), rec::WHY_BACK, 0);
        }
        let undone = self.worlds[w].known.undone(to);
        let body = histfmt::Put::new().u8(w as u8).u32(to).u32(kept_as);
        self.is_new(no, rec::BACK, body.u8(back.by).str(&back.note).done());
        self.forget(w, None, true);
        self.worlds[w].events.clear();
        let news = self.worlds[w].known.news.take();
        if held {
            let off = |m: Put| m.u8(w as u8).u8(0);
            self.to.ask(W_HISTORY, history::HOLD, off);
        }
        let hello_by = self.clock() + HELLO_LIMIT;
        let world = &mut self.worlds[w];
        // A break from before this put-back is repaired. If it broke again
        // since, the next LOOK says so.
        (world.broken, world.ready, world.hello_by) = (None, false, hello_by);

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
        if back.by == rec::BY_AGENT {
            let (why, step) = self.worlds[w].known.about(to);
            let count = undone.len() as u32;
            let facts = [to, why as u32, step, kept_as, before, 0, count];
            let undone = undone.into_iter().take(say::NAMES_MOST);
            let mut say = Say {
                facts: facts.into_iter().chain(undone).map(u64::from).collect(),
                texts: vec![back.note, self.names(self.has_read(w)).into_bytes()],
            };
            // What has left stays out there, and what waits goes on waiting (12.2).
            let since = news.map_or(0, |news| news.2);
            let sends: Vec<u32> = self.left_since(w, since).chain(self.waits(w)).collect();
            self.list_sends(w, &sends, &mut say);
            let (from, until) = (back.from, self.clock() + REPORT_LIMIT);
            self.worlds[w].report = Some(Report { from, say, until });
        } else if !told {
            self.worlds[w].known.news = news;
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
                world.known.ends(0, step.number, None, "not kept", what);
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
}

impl World {
    fn new(number: u8) -> World {
        World {
            number,
            hello_by: HELLO_LIMIT,
            ..World::default()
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

    /// The answer to a `back` that is done, if it still waits. `heard`: the
    /// world has said HELLO, so its jobs are known.
    fn report(&mut self, to: &mut To, heard: bool) {
        if let Some(Report { from, mut say, .. }) = self.report.take() {
            if heard {
                say.facts[5] = 1;
                self.name_jobs(&mut say);
            }
            to.reply(from, self.known.moment, say::BACK, &say.facts, &say.texts);
        }
    }

    /// Behind the other facts: the jobs that still run.
    fn name_jobs(&self, say: &mut Say) {
        let jobs = self.jobs.iter().take(say::NAMES_MOST);
        say.facts.extend(jobs.map(|job| *job as u64));
    }
}

/// A list of (name str, value str).
fn pairs<'a>(get: &mut Get<'a>) -> Option<Vec<(&'a [u8], &'a [u8])>> {
    let count = get.u16()?;
    let one = |_| Some((get.str(MSG_MAX)?, get.str(MSG_MAX)?));
    (0..count).map(one).collect()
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
