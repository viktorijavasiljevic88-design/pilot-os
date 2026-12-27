//! A whole PC for the tests of the door: the door and the real history
//! (floor/history) on a disk in memory. Everybody else is played here: the
//! kernel, two worlds with programs, four senders, the servers outside, the
//! agents and the owner.
//!
//! `go_on` does one thing after the other until nobody has anything to do.
//! With `mix` it takes them in a random order: what can happen at the same
//! time then happens in every order. `in_every_order` runs a test that way,
//! and at its end `tools/check.py` reads the disk: it is made from the
//! contract alone and knows nothing of the door.
#![allow(dead_code)]

#[path = "../../../history/tests/play/mod.rs"]
pub mod play;

use ::history::keeper::Keeper;
use ::port::words::{self, Reply};
use abi::kinds::{fate, history, port, screen, sender, tool, world as kind};
use abi::{
    LOOK_BROKEN, LOOK_PAUSED, LOOK_RUNNING, MSG_MAX, SENDER, W_HISTORY, W_PORT, W_SCREEN, W_SENDER,
    W_WORLD, WHO_FLOOR, WorldLook, msg, rec,
};
use door::doorcore::{Door, In, Out};
use histfmt::{History, Rec};
use play::common::{Shared, image, start};
use play::{Calls, Fake, State};
use rt::{Get, Put};
use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use std::path::PathBuf;
use std::process::Command;

pub const SECOND: u64 = play::SECOND;
pub const PAGES: u32 = 300;
/// The page of a world that says in which state its programs are.
const PROGRAMS: usize = 40;
const WIRES: usize = 9;

/// A place, with what the tests change. Its body is that of 10.1.
#[derive(Clone)]
pub struct Rule {
    pub number: u8,
    pub on: u8,
    pub name: &'static str,
    /// 0 closed, 1 hold, 2 free.
    pub read: u8,
    pub send: u8,
    pub only_after: u64,
    pub day_limit: u64,
    pub key_header: &'static str,
    pub key_prefix: &'static str,
    pub form: &'static str,
    pub fields: Vec<(&'static str, u8, u32, &'static str)>,
    pub reads: Vec<&'static str>,
}

impl Rule {
    pub fn new(number: u8, name: &'static str, read: u8, send: u8) -> Rule {
        Rule {
            number,
            on: 1,
            name,
            read,
            send,
            only_after: u64::MAX,
            day_limit: u64::MAX,
            key_header: "",
            key_prefix: "",
            form: "",
            fields: Vec::new(),
            reads: Vec::new(),
        }
    }

    pub fn body(&self) -> Vec<u8> {
        let host = format!("{}.test", self.name);
        let m = histfmt::Put::new().u8(self.number).u8(self.on);
        let m = m.str(self.name.as_bytes()).str(host.as_bytes()).u16(443);
        let m = m.str(b"10.0.2.2:9443").u8(2).raw(&[self.number; 32]);
        let m = m.u8(self.read).u8(self.send);
        let m = m.u64(self.only_after).u64(self.day_limit);
        let m = m.str(self.key_header.as_bytes());
        let m = m.str(self.key_prefix.as_bytes()).str(self.form.as_bytes());
        let one = |m: histfmt::Put, field: &(&str, u8, u32, &str)| {
            let (name, kind, most, choices) = field;
            m.str(name.as_bytes())
                .u8(*kind)
                .u32(*most)
                .str(choices.as_bytes())
        };
        let m = self
            .fields
            .iter()
            .fold(m.u16(self.fields.len() as u16), one);
        let m = m.u16(self.reads.len() as u16);
        let ends = self.reads.iter();
        ends.fold(m, |m, end| m.str(end.as_bytes())).done()
    }
}

/// The places of images/test.json (15.2). Their numbers: npm 1, bank 2, news 3, notes 4, web 5, fake 6.
pub fn places() -> Vec<Rule> {
    let (free, hold, closed) = (2, 1, 0);
    let bank = Rule {
        only_after: 1 << 1 | 1 << 2,
        day_limit: 1_000,
        key_header: "authorization",
        key_prefix: "Bearer ",
        form: "/pay",
        fields: vec![
            ("amount", 1, 100_000, ""),
            ("to", 3, 0, "alice\nbob"),
            ("once", 4, 0, ""),
        ],
        ..Rule::new(2, "bank", free, free)
    };
    let news = Rule {
        key_header: "x-api-key",
        reads: vec!["/git-upload-pack"],
        ..Rule::new(3, "news", free, hold)
    };
    let notes = Rule {
        key_header: "authorization",
        key_prefix: "Bearer ",
        ..Rule::new(4, "notes", free, free)
    };
    let (npm, web) = (
        Rule::new(1, "npm", free, closed),
        Rule::new(5, "web", free, closed),
    );
    vec![
        npm,
        bank,
        news,
        notes,
        web,
        Rule::new(6, "fake", free, closed),
    ]
}

/// A command of the agent, and how far it has come. It does one line after
/// the other, and stops with exit 1 at the first one that does not work.
///
/// ```text
/// POST notes /a some text     a request, and its whole answer
/// sleep 30
/// hang                        until the test calls `done`
/// ```
///
/// `%n` in a line is a new random number each time, and `%k` stands for 59,000 bytes.
#[derive(Clone, Debug)]
pub struct Task {
    pub step: u32,
    lines: Vec<String>,
    at: usize,
    ask: Option<Ask>,
    until: u64,
    pub exit: Option<i32>,
    pub out: String,
}

/// A request whose answer a program reads.
#[derive(Clone, Debug)]
struct Ask {
    place: String,
    method: String,
    path: String,
    headers: Vec<(String, String)>,
    body: String,
    came: Vec<u8>,
}

/// What the kernel of a world knows. After a put-back it begins anew.
#[derive(Default)]
struct World {
    /// The epoch in which it has said HELLO, and the id of that until PLACES comes.
    epoch: Option<u64>,
    hello: u32,
    places: BTreeMap<String, u8>,
    /// The CALLs that wait for a DONE: id, the step of the command, the time limit.
    calls: Vec<(u32, u32, u64)>,
    /// The open ASKs: id, and the step of the command that reads the answer.
    asks: Vec<(u32, u32)>,
    next: u32,
}

/// What a sender works on.
struct Job {
    id: u32,
    host: String,
    /// The whole request, with `[key]` in the place of the key.
    request: Vec<u8>,
    arrived: bool,
}

/// What survives a power cut: the world outside, and every state that the
/// programs of a world ever had. The memory of a world only holds the number of one.
#[derive(Default)]
pub struct Outside {
    /// Every request that a server has got: the host, and its bytes.
    pub log: Vec<(String, Vec<u8>)>,
    /// Requests to a path with `/slow` get no answer as long as this is true.
    pub slow: bool,
    states: Vec<Vec<Task>>,
}

pub struct Pc {
    pub disk: Shared,
    pub fake: Fake,
    keeper: Keeper<Shared, Calls>,
    pub door: Door,
    pub starts: u64,
    pub open: bool,
    stops: u32,
    /// Since when it is stopped, and how long it was before that. No limit counts this time.
    stopped: (u64, u64),
    /// What is on its way on the wires of the door: from it, and to it.
    pub from: Vec<VecDeque<Vec<u8>>>,
    pub to: Vec<VecDeque<Vec<u8>>>,
    /// The state of the random order.
    pub mix: Option<u64>,
    /// The disk hangs: history does nothing any more (15.3).
    pub brake: bool,
    /// These worlds read none of their messages.
    pub deaf: [bool; 2],
    /// Until this time history gives a world no lease.
    no_lease: [u64; 2],
    worlds: [World; 2],
    senders: [Option<Job>; 4],
    pub outside: Outside,
    /// The answers that nobody has looked at yet.
    pub replies: Vec<Reply>,
    /// The ids of TOOL up to here come from a port that was there before.
    old_tools: u32,
    /// What came for a request of `raw_ask`: the world, and the message.
    pub strangers: Vec<(usize, Vec<u8>)>,
    next_tool: u32,
    pub strip: Vec<u8>,
    /// The last PAGE or CARD.
    pub page: Vec<u8>,
    pub said: Vec<String>,
    /// Every PLACE since the start.
    pub places: Vec<Vec<u8>>,
}

/// One thing that can happen next.
#[derive(Clone, Copy, Debug)]
enum Act {
    /// The oldest message of a wire goes from the door to its reader, or to the door.
    From(usize),
    To(usize),
    Hello(usize),
    /// A program does its next line; the answer to a CALL.
    Works(usize, usize),
    Done(usize, usize),
    /// A sender, or the server behind it.
    Answers(usize),
}

/// The card of a send that waits (section 11).
#[derive(Debug)]
pub struct Card {
    pub send: u32,
    pub nth: u16,
    pub of: u16,
    pub world: u8,
    pub place: String,
    pub why: String,
    pub amount: u64,
    pub total: u64,
    pub day_limit: u64,
    pub has_read: String,
    pub sum: [u8; 32],
    pub request: Vec<u8>,
}

thread_local! {
    /// The random order with which a new PC begins.
    static ORDER: Cell<Option<u64>> = const { Cell::new(None) };
}

/// Runs a test in the usual order, and then in random ones.
pub fn in_every_order(test: impl Fn() -> Pc) {
    let orders = std::env::var("ORDERS").map_or(12, |n| n.parse().unwrap());
    for order in std::iter::once(None).chain((1..=orders).map(Some)) {
        ORDER.set(order);
        let run = || test().check();
        if let Err(fault) = catch_unwind(AssertUnwindSafe(run)) {
            eprintln!("this was order {order:?}");
            resume_unwind(fault);
        }
    }
}

/// A new disk with two worlds and these places.
pub fn new_disk(rules: &[Rule]) -> Shared {
    disk_with(rules, 6_000)
}

pub fn disk_with(rules: &[Rule], record: u64) -> Shared {
    let shared = Shared::new(record + 14_000);
    image(&shared, record, &[PAGES, PAGES], 9);
    if !rules.is_empty() {
        let (mut history, _) = start(&shared, &[PAGES, PAGES]);
        let rules: Vec<_> = rules.iter().map(|rule| (rec::RULE, rule.body())).collect();
        history.log(1, WHO_FLOOR, &rules).unwrap();
    }
    shared
}

impl Pc {
    /// A new PC with the places of the test image and all its keys, after the first G.
    pub fn new() -> Pc {
        let mut pc = Pc::start(new_disk(&places()));
        for place in [2, 3, 4] {
            pc.set_key(place, format!("sealed {place}").as_bytes());
        }
        pc
    }

    /// The first start of a PC, up to the first G and the HELLO of both worlds.
    pub fn start(disk: Shared) -> Pc {
        let mut pc = Pc::before_go(disk, 1, 7 * SECOND, Outside::default(), ORDER.get());
        pc.go();
        pc
    }

    /// The power fails now. The PC starts again some seconds later, and the owner presses G.
    pub fn cut(self) -> Pc {
        let mut pc = self.cut_before_go();
        pc.go();
        pc
    }

    pub fn cut_before_go(self) -> Pc {
        let now = self.fake.now().0 + 9 * SECOND;
        self.disk.get().good = None;
        Pc::before_go(self.disk, self.starts + 1, now, self.outside, self.mix)
    }

    /// After so many more writes and flushes of the disk the power fails.
    pub fn cut_after(&mut self, writes: u64) {
        self.disk.get().good = Some(writes);
    }

    pub fn is_dead(&self) -> bool {
        self.disk.get().good == Some(0)
    }

    /// `tools/check.py` must find nothing wrong with the disk.
    pub fn check(&self) {
        let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
        let name = format!(
            "{}-{:?}.disk",
            std::process::id(),
            std::thread::current().id()
        );
        let file = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
        let ram = self.disk.get();
        let out = std::fs::File::create(&file).unwrap();
        out.set_len(ram.blocks * 4096).unwrap();
        for (block, bytes) in &ram.bytes {
            std::os::unix::fs::FileExt::write_all_at(&out, &bytes[..], block * 4096).unwrap();
        }
        // This disk is only the history: it has no GPT around it.
        let script = "import sys; sys.path.insert(0, sys.argv[1] + '/tools'); import check\n\
            def all_of_it(disk, rep): disk.start, disk.blocks = 0, disk.size // 4096\n\
            check.find_history = all_of_it; sys.exit(check.main([sys.argv[2]]))";
        let mut python = Command::new("python3");
        let done = python
            .args(["-B", "-c", script, root])
            .arg(&file)
            .output()
            .unwrap();
        std::fs::remove_file(&file).unwrap();
        let said = String::from_utf8_lossy(&done.stdout);
        // The worlds of this test have no real registers.
        let strange =
            |line: &&str| line.starts_with("strange:") && !line.contains("bytes of registers");
        let good = done.status.success() && !said.lines().any(|line| strange(&line));
        let errors = String::from_utf8_lossy(&done.stderr);
        assert!(good, "check.py says:\n{said}{errors}");
    }

    fn before_go(disk: Shared, starts: u64, now: u64, outside: Outside, mix: Option<u64>) -> Pc {
        let (fake, sizes) = (Fake::new(2, PAGES), [PAGES, PAGES]);
        fake.get().now = now;
        let mut keeper = Keeper::start(fake.calls(), Ok(disk.clone()), starts, &[5; 32], &sizes);
        let mut door = Door::new();
        let all = Put::new(history::REPLAY, 0).u64(1).u32(0).done();
        keeper.message(&all, &mut Vec::new());
        while !door.replay(&keeper.more().unwrap()).unwrap() {}
        let mut out = Vec::new();
        door.begin(fake.now(), starts, &sizes, &mut out);
        let mut pc = Pc {
            disk,
            fake,
            keeper,
            door,
            starts,
            open: false,
            stops: 0,
            stopped: (now, 0),
            from: (0..WIRES).map(|_| VecDeque::new()).collect(),
            to: (0..WIRES).map(|_| VecDeque::new()).collect(),
            mix,
            brake: false,
            deaf: [false; 2],
            no_lease: [0; 2],
            worlds: Default::default(),
            senders: Default::default(),
            outside,
            replies: Vec::new(),
            old_tools: 0,
            strangers: Vec::new(),
            next_tool: 0,
            strip: Vec::new(),
            page: Vec::new(),
            said: Vec::new(),
            places: Vec::new(),
        };
        if pc.outside.states.is_empty() {
            pc.outside.states.push(Vec::new());
        }
        pc.send(out);
        pc.go_on();
        pc
    }

    /// The owner presses G.
    pub fn go(&mut self) {
        self.screen_says(Put::new(screen::WANTGO, 0).u32(self.stops));
        assert!(self.open || self.brake || self.is_dead(), "G does not work");
    }

    /// The owner presses F12.
    pub fn stop(&mut self) {
        self.stops += 1;
        self.open = false;
        self.stopped.0 = self.fake.now().0;
        let stops = self.stops;
        self.on(In::Gate { open: false, stops });
        self.go_on();
    }

    // --- one thing after the other -------------------------------------------

    pub fn random(&mut self, below: usize) -> usize {
        let state = self.mix.get_or_insert(1);
        *state = state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (*state >> 33) as usize % below
    }

    /// Until nobody has anything to do.
    pub fn go_on(&mut self) {
        for _ in 0..1_000_000 {
            let acts = self.acts();
            if acts.is_empty() {
                return;
            }
            let i = if self.mix.is_some() {
                self.random(acts.len())
            } else {
                0
            };
            self.act(acts[i]);
        }
        panic!("it does not come to rest: {:?}", self.acts());
    }

    /// Only so many things.
    pub fn go_on_for(&mut self, count: usize) {
        for _ in 0..count {
            let acts = self.acts();
            if acts.is_empty() {
                return;
            }
            let i = if self.mix.is_some() {
                self.random(acts.len())
            } else {
                0
            };
            self.act(acts[i]);
        }
    }

    fn acts(&self) -> Vec<Act> {
        if self.is_dead() {
            return Vec::new();
        }
        let mut full = 0;
        for (wire, queue) in self.from.iter().enumerate() {
            // The queue of a wire holds two of the longest messages (section 6).
            let bytes: usize = queue.iter().map(Vec::len).sum();
            full |= if bytes > 2 * MSG_MAX {
                msg(wire as u32)
            } else {
                0
            };
        }
        // As main.rs does it.
        let takes = self.door.reads_from(full) & (!full | msg(W_HISTORY));
        let mut acts = Vec::new();
        for wire in 0..WIRES {
            if !self.to[wire].is_empty() && takes & msg(wire as u32) != 0 {
                acts.push(Act::To(wire));
            }
            let reads = match wire as u32 {
                W_HISTORY => !self.brake,
                W_SCREEN => true,
                W_PORT => self.open,
                wire if wire < W_SENDER => {
                    let w = (wire - W_WORLD) as usize;
                    self.runs(w) && !self.deaf[w]
                }
                _ => self.open,
            };
            if !self.from[wire].is_empty() && reads {
                acts.push(Act::From(wire));
            }
        }
        let now = self.clock();
        for w in (0..2).filter(|w| self.runs(*w)) {
            let world = &self.worlds[w];
            if world.epoch != Some(self.epoch(w)) {
                acts.push(Act::Hello(w));
                continue;
            }
            if world.hello != 0 {
                continue; // it waits for PLACES
            }
            for (i, task) in self.tasks(w).iter().enumerate() {
                let hangs = task.lines.get(task.at).is_some_and(|line| line == "hang");
                if task.exit.is_none() && task.ask.is_none() && now >= task.until && !hangs {
                    acts.push(Act::Works(w, i));
                }
            }
            for (i, (_, step, until)) in world.calls.iter().enumerate() {
                let task = self.tasks(w).iter().find(|task| task.step == *step);
                if now >= *until || task.is_none_or(|task| task.exit.is_some()) {
                    acts.push(Act::Done(w, i));
                }
            }
        }
        for (s, job) in self.senders.iter().enumerate().filter(|_| self.open) {
            if let Some(job) = job {
                let waits = job.has(b"/silent") || job.has(b"/slow") && self.outside.slow;
                if !(job.arrived && waits) {
                    acts.push(Act::Answers(s));
                }
            }
        }
        acts
    }

    fn act(&mut self, act: Act) {
        match act {
            Act::To(wire) => {
                let m = self.to[wire].pop_front().unwrap();
                // As main.rs does it: a look at the worlds before and after.
                self.look();
                let wire = wire as u32;
                self.on(In::Msg { wire, m: &m });
                self.look();
            }
            Act::From(wire) => match wire as u32 {
                W_HISTORY => {
                    let m = self.from[wire].pop_front().unwrap();
                    self.history(&m);
                }
                W_SCREEN => {
                    let m = self.from[wire].pop_front().unwrap();
                    self.screen(m);
                }
                W_PORT => {
                    let m = self.from[wire].pop_front().unwrap();
                    let reply = words::read(&m).expect("a good REPLY");
                    // The port drops an answer to a question of the port before it.
                    if reply.id > self.old_tools {
                        self.replies.push(reply);
                    }
                }
                wire if wire < W_SENDER => {
                    let w = (wire - W_WORLD) as usize;
                    if self.lease(w) {
                        let m = self.from[wire as usize].pop_front().unwrap();
                        self.world(w, &m);
                    }
                }
                _ => {
                    let m = self.from[wire].pop_front().unwrap();
                    self.sender(wire - W_SENDER as usize, &m);
                }
            },
            Act::Hello(w) => {
                if self.lease(w) {
                    self.hello(w);
                }
            }
            Act::Works(w, i) => {
                if self.lease(w) {
                    self.works(w, i);
                }
            }
            Act::Done(w, i) => {
                if self.lease(w) {
                    self.answers(w, i);
                }
            }
            Act::Answers(s) => self.server(s),
        }
    }

    /// The door gets something.
    pub fn on(&mut self, i: In) {
        let mut out = Vec::new();
        self.door.on(self.fake.now(), i, &mut out);
        self.send(out);
    }

    fn send(&mut self, out: Vec<Out>) {
        for what in out {
            match what {
                Out::Msg { wire, m } => {
                    assert!(
                        (8..=MSG_MAX).contains(&m.len()),
                        "{} bytes on wire {wire}",
                        m.len()
                    );
                    assert!(
                        self.open || wire < W_SENDER,
                        "a JOB while the PC is stopped"
                    );
                    self.from[wire as usize].push_back(m);
                }
                Out::Reset { program } => {
                    let s = (program - SENDER) as usize;
                    self.senders[s] = None;
                    self.from[W_SENDER as usize + s].clear();
                    self.to[W_SENDER as usize + s].clear();
                }
            }
        }
    }

    /// LOOK at both worlds.
    pub fn look(&mut self) {
        for world in 0..2 {
            let state = self.fake.get().worlds[world as usize].state;
            match state {
                State::Broken => {
                    let (state, vector) = (LOOK_BROKEN, 14);
                    let look = WorldLook {
                        state,
                        vector,
                        error: 0,
                        addr: 16,
                        rip: 64,
                    };
                    self.on(In::Broke { world, look });
                }
                State::Running => self.door.looked(world, LOOK_RUNNING),
                _ => self.door.looked(world, LOOK_PAUSED),
            }
        }
    }

    // --- time ----------------------------------------------------------------

    /// The time that counts in a world while the PC runs.
    fn clock(&self) -> u64 {
        self.fake.now().0 - self.stopped.1
    }

    pub fn sleep(&mut self, seconds: u64) {
        let until = self.fake.now().0 + seconds * SECOND;
        self.go_on();
        let mut rounds = 0;
        while !self.is_dead() {
            let now = self.fake.now().0;
            let next = self.wakes_at().clamp(now, until);
            rounds = if next > now { 0 } else { rounds + 1 };
            assert!(rounds < 1_000, "somebody wakes up again and again");
            self.fake.get().now = next;
            if !self.brake {
                let mut out = Vec::new();
                let before = [self.epoch(0), self.epoch(1)];
                self.keeper.time(&mut out);
                self.to[W_HISTORY as usize].extend(out);
                self.was_put(before);
            }
            self.on(In::Time);
            self.go_on();
            if next >= until {
                return;
            }
        }
    }

    /// Ten seconds go by while nobody does anything, so history saves every world that has run.
    pub fn timer(&mut self) {
        self.fake.get().now += 10 * SECOND;
        let (mut out, before) = (Vec::new(), [self.epoch(0), self.epoch(1)]);
        self.keeper.time(&mut out);
        self.to[W_HISTORY as usize].extend(out);
        self.was_put(before);
    }

    fn wakes_at(&self) -> u64 {
        let mut at = self.door.wake_at();
        if !self.brake {
            at = at.min(self.keeper.wake_at());
        }
        let now = self.clock();
        for w in (0..2).filter(|w| self.runs(*w)) {
            let limits = self.worlds[w].calls.iter().map(|call| call.2);
            let runs = self.tasks(w).iter().filter(|task| task.exit.is_none());
            let ends = limits.chain(runs.map(|task| task.until));
            let ends = ends.filter(|time| *time > now);
            at = ends.fold(at, |at, time| at.min(time + self.stopped.1));
        }
        at
    }

    // --- history ---------------------------------------------------------------

    fn history(&mut self, m: &[u8]) {
        let before = [self.epoch(0), self.epoch(1)];
        let mut out = Vec::new();
        self.keeper.message(m, &mut out);
        while let Some(more) = self.keeper.more() {
            out.push(more);
        }
        self.to[W_HISTORY as usize].extend(out);
        self.was_put(before);
    }

    /// PUT empties both queues of the wire of a world (section 7).
    fn was_put(&mut self, before: [u64; 2]) {
        for (w, before) in before.into_iter().enumerate() {
            if self.epoch(w) != before {
                self.from[W_WORLD as usize + w].clear();
                self.to[W_WORLD as usize + w].clear();
                let next = self.worlds[w].next;
                self.worlds[w] = World {
                    next,
                    ..World::default()
                };
            }
        }
    }

    /// All records that are on the disk.
    pub fn records(&self) -> Vec<Rec> {
        let (mut history, _) = History::open(self.disk.copy())
            .map_err(|fail| panic!("{fail:?}"))
            .unwrap();
        let mut all = Vec::new();
        let mut each = |r: &Rec| {
            all.push(Rec {
                no: r.no,
                time: r.time,
                kind: r.kind,
                body: r.body.clone(),
            });
            true
        };
        history.replay(1, &mut each).unwrap();
        all
    }

    // --- the screen --------------------------------------------------------------

    fn screen(&mut self, m: Vec<u8>) {
        let (what, _, mut get) = Get::open(&m).unwrap();
        match what {
            // The kernel looks whether F12 was pressed since.
            screen::GOOK if get.u32() == Some(self.stops) => {
                self.open = true;
                self.stopped.1 += self.fake.now().0 - self.stopped.0;
                let stops = self.stops;
                self.on(In::Gate { open: true, stops });
            }
            screen::STRIP => self.strip = m,
            screen::PAGE | screen::CARD => self.page = m,
            screen::PLACE => self.places.push(m),
            screen::SAID => {
                let text = get.str(MSG_MAX).unwrap();
                self.said.push(String::from_utf8(text.to_vec()).unwrap());
            }
            _ => {}
        }
    }

    pub fn screen_says(&mut self, m: Put) {
        self.to[W_SCREEN as usize].push_back(m.done());
        self.go_on();
    }

    /// The owner looks at a view: 1 steps, 2 waiting, 3 places, 4 record. Gives its lines.
    pub fn show(&mut self, view: u8) -> Vec<String> {
        self.lines(view)
            .into_iter()
            .map(|(_, _, text)| text)
            .collect()
    }

    /// The same with the world and the number that each line has.
    pub fn lines(&mut self, view: u8) -> Vec<(u8, u32, String)> {
        self.page.clear();
        self.screen_says(Put::new(screen::SHOW, 0).u8(view).u32(0).u8(0).u32(0));
        if self.page.is_empty() {
            assert!(self.is_dead());
            return Vec::new();
        }
        let (what, _, mut get) = Get::open(&self.page).unwrap();
        assert_eq!((what, get.u8()), (screen::PAGE, Some(view)));
        get.raw(8).unwrap();
        let count = get.u16().unwrap();
        let mut line = |_| {
            let (world, number) = (get.u8().unwrap(), get.u32().unwrap());
            let text = get.str(MSG_MAX).unwrap();
            (world, number, String::from_utf8_lossy(text).into_owned())
        };
        (0..count).map(&mut line).collect()
    }

    /// The sends that wait for the owner.
    pub fn waiting(&mut self) -> Vec<u32> {
        self.lines(2).into_iter().map(|(_, send, _)| send).collect()
    }

    /// The card of a send. None: it does not wait.
    pub fn card(&mut self, send: u32) -> Option<Card> {
        self.page.clear();
        self.screen_says(Put::new(screen::SHOW, 0).u8(2).u32(0).u8(0).u32(send));
        if self.page.is_empty() {
            assert!(self.is_dead());
            return None;
        }
        let (what, _, mut get) = Get::open(&self.page).unwrap();
        if what != screen::CARD {
            return None;
        }
        assert_eq!(get.u32(), Some(send));
        let (nth, of, world) = (get.u16().unwrap(), get.u16().unwrap(), get.u8().unwrap());
        let mut text = || String::from_utf8(get.str(MSG_MAX).unwrap().to_vec()).unwrap();
        let (place, _host, why) = (text(), text(), text());
        let mut number = || get.u64().unwrap();
        let (amount, total, day_limit) = (number(), number(), number());
        get.str(MSG_MAX).unwrap();
        let has_read = String::from_utf8(get.str(MSG_MAX).unwrap().to_vec()).unwrap();
        let sum = get.raw(32).unwrap().try_into().unwrap();
        let request = get.str(MSG_MAX).unwrap().to_vec();
        get.end().unwrap();
        #[rustfmt::skip]
        let card = Card { send, nth, of, world, place, why, amount, total, day_limit, has_read, sum, request };
        Some(card)
    }

    /// The owner reads the card and types the right digits.
    pub fn release(&mut self, send: u32) {
        match self.card(send) {
            Some(card) => {
                self.screen_says(Put::new(screen::RELEASE, 0).u32(send).raw(&card.sum));
            }
            None => assert!(self.is_dead(), "send {send} does not wait"),
        }
    }

    /// The owner says no.
    pub fn drop_it(&mut self, send: u32) {
        self.screen_says(Put::new(screen::DROP, 0).u32(send));
    }

    pub fn clear(&mut self) {
        self.screen_says(Put::new(screen::CLEAR, 0));
    }

    pub fn set_key(&mut self, place: u8, sealed: &[u8]) {
        self.screen_says(Put::new(screen::SETKEY, 0).u8(place).str(sealed));
    }

    pub fn owner_back(&mut self, world: u8, to: u32) {
        self.screen_says(Put::new(screen::BACKTO, 0).u8(world).u32(to));
    }

    /// The totals and the alert of the strip.
    pub fn strip_texts(&self) -> [String; 2] {
        let (_, _, mut get) = Get::open(&self.strip).unwrap();
        get.raw(8 + 1 + 8 + 8 + 2).unwrap();
        let worlds = get.u16().unwrap() as usize;
        get.raw(worlds * 17).unwrap();
        [(); 2].map(|()| String::from_utf8(get.str(MSG_MAX).unwrap().to_vec()).unwrap())
    }

    pub fn alert(&self) -> String {
        let [_, alert] = self.strip_texts();
        alert
    }

    // --- the agents ----------------------------------------------------------------

    /// An agent uses a tool. Gives the id of its answer.
    pub fn tool(&mut self, w: usize, tool: u8, fields: impl FnOnce(Put) -> Put) -> u32 {
        let id = self.tool_only(w, tool, fields);
        self.go_on();
        id
    }

    /// The same, but nobody does anything yet.
    fn tool_only(&mut self, w: usize, tool: u8, fields: impl FnOnce(Put) -> Put) -> u32 {
        self.next_tool += 1;
        let id = 2 * self.next_tool + w as u32;
        let m = fields(Put::new(port::TOOL, id).u8(w as u8).u8(tool)).done();
        self.to[W_PORT as usize].push_back(m);
        id
    }

    /// The answer with this id. It takes the time that it needs.
    pub fn reply(&mut self, id: u32) -> Reply {
        self.reply_or_dead(id).expect("the PC is dead")
    }

    /// None: before the answer came, the power has failed.
    pub fn reply_or_dead(&mut self, id: u32) -> Option<Reply> {
        for _ in 0..700 {
            match self.has(id) {
                None if self.is_dead() => return None,
                None => self.sleep(1),
                reply => return reply,
            }
        }
        panic!("no answer to {id}");
    }

    /// The kernel starts a sender again (wires 5 to 8), or the port (wire 2).
    pub fn fresh(&mut self, wire: u32) {
        self.from[wire as usize].clear();
        self.to[wire as usize].clear();
        match wire.checked_sub(W_SENDER) {
            Some(s) => self.senders[s as usize] = None,
            None => self.old_tools = 2 * self.next_tool + 1,
        }
        self.on(In::Fresh { wire });
        self.go_on();
    }

    /// Something in this world goes so wrong that it cannot run on.
    pub fn breaks(&mut self, w: usize) {
        self.fake.get().worlds[w].state = State::Broken;
        self.look();
        self.go_on();
    }

    /// The answer with this id, if it is there already.
    pub fn has(&mut self, id: u32) -> Option<Reply> {
        let at = self.replies.iter().position(|reply| reply.id == id)?;
        Some(self.replies.remove(at))
    }

    /// Starts a command, and does not wait for its end.
    pub fn starts(&mut self, w: usize, cmd: &str, seconds: u32) -> u32 {
        let id = self.starts_only(w, cmd, seconds);
        self.go_on();
        id
    }

    /// The command is on its way to the door, and nobody does anything yet.
    pub fn starts_only(&mut self, w: usize, cmd: &str, seconds: u32) -> u32 {
        self.tool_only(w, tool::RUN, |m| {
            m.str(cmd.as_bytes()).str(b"").u32(seconds)
        })
    }

    pub fn run(&mut self, w: usize, cmd: &str) -> Reply {
        let id = self.starts(w, cmd, 60);
        self.reply(id)
    }

    /// After a start the first command of an agent is not done: it hears the news (10.7).
    pub fn hears_news(&mut self, w: usize) -> String {
        let reply = self.run(w, "sleep 0");
        assert!(!reply.ok && reply.text.contains("\nwhy: Pilot OS was started again"));
        reply.text
    }

    /// The answer of a command that must end with this exit code.
    pub fn runs_to(&mut self, w: usize, cmd: &str, exit: i32) -> String {
        let reply = self.run(w, cmd);
        let start = format!("exit {exit}, ");
        assert!(
            reply.ok && reply.text.starts_with(&start),
            "{cmd}: {}",
            reply.text
        );
        reply.text
    }

    pub fn back(&mut self, w: usize, to: u32) -> Reply {
        let id = self.tool(w, tool::BACK, |m| m.u32(to).str(b"because"));
        let reply = self.reply(id);
        assert!(reply.ok, "{}", reply.text);
        reply
    }

    pub fn status(&mut self, w: usize) -> String {
        let id = self.tool(w, tool::STATUS, |m| m);
        self.reply(id).text
    }

    pub fn sent(&mut self, w: usize, send: u32) -> Reply {
        let id = self.tool(w, tool::SENT, |m| m.u32(send));
        self.reply(id)
    }

    pub fn wait(&mut self, w: usize, send: u32, seconds: u32) -> Reply {
        let id = self.tool(w, tool::WAIT, |m| m.u32(send).u32(seconds));
        self.reply(id)
    }

    pub fn withdraw(&mut self, w: usize, send: u32) -> Reply {
        let id = self.tool(w, tool::WITHDRAW, |m| m.u32(send));
        self.reply(id)
    }

    /// Fills in the form of a place.
    pub fn form(&mut self, w: usize, place: &str, fields: &[(&str, &str)]) -> u32 {
        self.tool(w, tool::SEND, |m| {
            let m = m.str(place.as_bytes()).u8(1).u16(fields.len() as u16);
            let one =
                |m: Put, (name, value): &(&str, &str)| m.str(name.as_bytes()).str(value.as_bytes());
            fields.iter().fold(m, one)
        })
    }

    /// Pays at the bank, with a value of `once`.
    pub fn pay(&mut self, w: usize, amount: &str, once: &str) -> Reply {
        let id = self.form(
            w,
            "bank",
            &[("amount", amount), ("to", "alice"), ("once", once)],
        );
        self.reply(id)
    }

    /// A plain request of the agent.
    pub fn plain(&mut self, w: usize, place: &str, method: &str, path: &str, body: &str) -> u32 {
        self.tool(w, tool::SEND, |m| {
            let m = m.str(place.as_bytes()).u8(0).str(method.as_bytes());
            m.str(path.as_bytes()).u16(0).str(body.as_bytes())
        })
    }

    // --- the worlds ------------------------------------------------------------------

    /// May this world run, if it gets a lease?
    fn runs(&self, w: usize) -> bool {
        let running = self.fake.get().worlds[w].state == State::Running;
        let lease = self.fake.may_run(w) || !self.brake && self.fake.now().0 != self.no_lease[w];
        self.open && running && lease
    }

    /// The world wants to do something, so it needs a lease.
    fn lease(&mut self, w: usize) -> bool {
        if !self.fake.may_run(w) {
            self.keeper.wants(w);
        }
        let may = self.fake.may_run(w);
        if !may {
            self.no_lease[w] = self.fake.now().0;
        }
        may
    }

    pub fn epoch(&self, w: usize) -> u64 {
        let at = std::mem::offset_of!(abi::WorldInfo, epoch);
        let page = self.fake.get().worlds[w].memory.pages[0];
        u64::from_le_bytes(page[at..at + 8].try_into().unwrap())
    }

    /// The programs of a world, as its memory knows them.
    pub fn tasks(&self, w: usize) -> &Vec<Task> {
        let page = self.fake.get().worlds[w].memory.pages[PROGRAMS];
        &self.outside.states[u64::from_le_bytes(page[16..24].try_into().unwrap()) as usize]
    }

    fn change(&mut self, w: usize, change: impl FnOnce(&mut Vec<Task>)) {
        let mut tasks = self.tasks(w).clone();
        change(&mut tasks);
        let state = self.outside.states.len() as u64;
        self.outside.states.push(tasks);
        assert!(self.fake.may_run(w), "world {w} does not run");
        let mut play = self.fake.get();
        let now = play.now;
        let world = &mut play.worlds[w];
        world.memory.pages[PROGRAMS][16..24].copy_from_slice(&state.to_le_bytes());
        world.memory.written[PROGRAMS / 64] |= 1 << (PROGRAMS % 64);
        world.ran = true;
        world.unsaved.get_or_insert(now);
    }

    fn change_one(&mut self, w: usize, step: u32, change: impl FnOnce(&mut Task)) {
        self.change(w, |tasks| {
            tasks.iter_mut().find(|task| task.step == step).map(change);
        });
    }

    /// The steps that have ended, and those that run, in the present state of a world.
    pub fn ended(&self, w: usize) -> BTreeSet<u32> {
        let ended = self.tasks(w).iter().filter(|task| task.exit.is_some());
        ended.map(|task| task.step).collect()
    }

    /// So many bytes of an answer the program of this step has read by now.
    pub fn came(&self, w: usize, step: u32) -> usize {
        let task = self.tasks(w).iter().find(|task| task.step == step);
        task.and_then(|task| Some(task.ask.as_ref()?.came.len()))
            .unwrap_or(0)
    }

    pub fn running(&self, w: usize) -> Vec<u32> {
        let running = self.tasks(w).iter().filter(|task| task.exit.is_none());
        running.map(|task| task.step).collect()
    }

    /// The command that hangs in this world goes on, and so it ends.
    pub fn done(&mut self, w: usize) {
        assert!(self.lease(w), "world {w} does not run");
        let hangs = |task: &Task| task.lines.get(task.at).is_some_and(|line| line == "hang");
        let step = self
            .tasks(w)
            .iter()
            .find(|task| task.exit.is_none() && hangs(task));
        let step = step.expect("no command hangs").step;
        self.change_one(w, step, |task| task.at += 1);
        self.go_on();
    }

    fn id(&mut self, w: usize) -> u32 {
        self.worlds[w].next += 1;
        self.worlds[w].next
    }

    fn tell(&mut self, w: usize, m: Put) {
        self.to[W_WORLD as usize + w].push_back(m.done());
    }

    /// The first thing after a start or a put-back.
    fn hello(&mut self, w: usize) {
        let id = self.id(w);
        (self.worlds[w].epoch, self.worlds[w].hello) = (Some(self.epoch(w)), id);
        let steps = self.running(w);
        let m = Put::new(kind::HELLO, id).u16(steps.len() as u16);
        let m = steps.iter().fold(m, |m, step| m.u32(*step));
        self.tell(w, m);
    }

    fn world(&mut self, w: usize, m: &[u8]) {
        let (what, id, mut get) = Get::open(m).unwrap();
        let hello = self.worlds[w].hello;
        if what == kind::PLACES && hello != 0 && id == hello {
            let count = get.u16().unwrap();
            for _ in 0..count {
                let number = get.u8().unwrap();
                let mut text = || String::from_utf8(get.str(MSG_MAX).unwrap().to_vec()).unwrap();
                let (name, _host) = (text(), text());
                self.worlds[w].places.insert(name, number);
            }
            get.end().unwrap();
            self.worlds[w].hello = 0;
            // Open reads are lost, and open sends are asked again (8.7).
            for task in self.tasks(w).clone() {
                match task.ask {
                    Some(ask) if ask.method == "GET" || ask.method == "HEAD" => {
                        self.ends(w, task.step, "connection reset", false);
                    }
                    Some(ask) => self.ask(w, task.step, ask.came.len() as u64, &ask),
                    None => {}
                }
            }
            return;
        }
        if hello != 0 || self.worlds[w].epoch.is_none() {
            return; // from before the put-back
        }
        if what != kind::CALL && self.worlds[w].asks.iter().all(|ask| ask.0 != id) {
            return self.strangers.push((w, m.to_vec()));
        }
        match what {
            kind::CALL => self.call(w, id, get),
            kind::PART => {
                let data = get.str(MSG_MAX).unwrap().to_vec();
                if let Some(step) = self.reader(w, id, false) {
                    self.change_one(w, step, |task| {
                        task.ask.as_mut().unwrap().came.extend(data);
                    });
                }
            }
            kind::END => {
                let result = get.u8().unwrap();
                let Some(step) = self.reader(w, id, true) else {
                    return;
                };
                let task = self.tasks(w).iter().find(|task| task.step == step).unwrap();
                let ask = task.ask.clone().unwrap();
                let whole = answer_to(&format!("{} {}", ask.method, ask.path), &ask.body);
                let came = String::from_utf8_lossy(&ask.came[..ask.came.len().min(200)]);
                assert!(
                    whole.starts_with(&ask.came),
                    "{} {} got the answer {came}",
                    ask.method,
                    ask.path
                );
                if result != rec::COMPLETE {
                    return self.ends(w, step, "connection reset", false);
                }
                assert_eq!(
                    ask.came.len(),
                    whole.len(),
                    "a part of the answer is missing"
                );
                let good = came.starts_with("HTTP/1.1 200 ");
                self.ends(w, step, came.lines().next().unwrap(), good);
            }
            kind::OWN => {
                let (what, number) = (get.u8().unwrap(), get.u32().unwrap());
                let text = String::from_utf8(get.str(MSG_MAX).unwrap().to_vec()).unwrap();
                get.end().unwrap();
                let Some(step) = self.reader(w, id, true) else {
                    return;
                };
                let task = self.tasks(w).iter().find(|task| task.step == step).unwrap();
                // "It never writes words of its own into the middle of an answer."
                assert!(task.ask.as_ref().unwrap().came.is_empty());
                let line = match what {
                    fate::HELD => format!("403 Held as send {number}"),
                    fate::REFUSED => format!("403 Refused: {text}"),
                    fate::LOOKS_LIKE => format!("409 Looks like send {number}: {text}"),
                    fate::DONE => format!("409 Done as send {number}"),
                    fate::NEVER_LEFT => format!("502 Never left: {text}"),
                    what => panic!("the door says {what} in its own answer"),
                };
                self.ends(w, step, &line, false);
            }
            what => panic!("the door sends a world {what:#x}"),
        }
    }

    /// The step of the program that reads the answer to this ASK.
    fn reader(&mut self, w: usize, id: u32, last: bool) -> Option<u32> {
        let asks = &mut self.worlds[w].asks;
        let at = asks.iter().position(|ask| ask.0 == id)?;
        Some(if last { asks.remove(at).1 } else { asks[at].1 })
    }

    /// A request of a program has ended.
    fn ends(&mut self, w: usize, step: u32, line: &str, good: bool) {
        let line = format!("{line}\n");
        self.change_one(w, step, |task| {
            task.ask = None;
            task.out += &line;
            task.at += 1;
            if !good {
                task.exit = Some(1);
            }
        });
    }

    fn call(&mut self, w: usize, id: u32, mut get: Get) {
        let (tool, step) = (get.u8().unwrap(), get.u32().unwrap());
        let now = self.clock();
        match tool {
            tool::RUN => {
                let cmd = String::from_utf8(get.str(MSG_MAX).unwrap().to_vec()).unwrap();
                get.str(MSG_MAX).unwrap();
                let until = now + get.u32().unwrap() as u64 * SECOND;
                let known = self.tasks(w).iter().any(|task| task.step == step);
                assert!(!known, "step {step} comes twice");
                let lines = cmd.split('\n').map(String::from).collect();
                let (at, ask, exit, out) = (0, None, None, String::new());
                self.change(w, |tasks| {
                    tasks.push(Task {
                        step,
                        lines,
                        at,
                        ask,
                        until: 0,
                        exit,
                        out,
                    });
                });
                self.worlds[w].calls.push((id, step, until));
            }
            tool::JOB => {
                let (job, seconds) = (get.u32().unwrap(), get.u32().unwrap());
                let there = self.tasks(w).iter().any(|task| task.step == job);
                if !there {
                    let m = Put::new(kind::DONE, id).u8(0).u32(0).u32(0).u64(0);
                    return self.tell(w, m.str(b"there is no such job"));
                }
                if get.u8() == Some(1) {
                    self.kill(w, job);
                }
                self.worlds[w]
                    .calls
                    .push((id, job, now + seconds as u64 * SECOND));
            }
            _ => {
                self.change(w, |_| ());
                let m = Put::new(kind::DONE, id).u8(1).u32(0).u32(0).u64(0);
                self.tell(w, m.str(b""));
            }
        }
    }

    /// A command ends at once. Its connection closes.
    fn kill(&mut self, w: usize, step: u32) {
        self.change_one(w, step, |task| {
            (task.ask, task.exit) = (None, task.exit.or(Some(137)));
        });
        let asks = &mut self.worlds[w].asks;
        if let Some(at) = asks.iter().position(|ask| ask.1 == step) {
            let (id, _) = asks.remove(at);
            self.tell(w, Put::new(kind::GONE, id));
        }
    }

    /// An ASK that belongs to no program of this test. What comes back is in `strangers`.
    pub fn raw_ask(&mut self, w: usize, step: u32, had: u64, place: u8, line: &str) -> u32 {
        self.next_tool += 1;
        let id = 1 << 30 | self.next_tool;
        let mut words = line.splitn(3, ' ');
        let mut word = || words.next().unwrap_or("").as_bytes();
        let m = Put::new(kind::ASK, id).u32(step).u64(had).u8(place);
        self.tell(w, m.str(word()).str(word()).u16(0).str(word()));
        self.go_on();
        id
    }

    /// What the door has said about such an ASK: its own answer, or the end of the real one.
    pub fn heard(&self, id: u32) -> Option<String> {
        let mut size = 0;
        for (_, m) in &self.strangers {
            let (what, to, mut get) = Get::open(m).unwrap();
            match what {
                _ if to != id => {}
                kind::PART => size += get.str(MSG_MAX).unwrap().len(),
                kind::END => return Some(format!("end {}, {size} bytes", get.u8().unwrap())),
                _ => {
                    let (what, number) = (get.u8().unwrap(), get.u32().unwrap());
                    let text = String::from_utf8_lossy(get.str(MSG_MAX).unwrap()).into_owned();
                    return Some(format!("own {what}, send {number}: {text}"));
                }
            }
        }
        None
    }

    /// The answer to a CALL: the command has ended, or its time is over.
    fn answers(&mut self, w: usize, call: usize) {
        let (id, step, _) = self.worlds[w].calls.remove(call);
        let task = self
            .tasks(w)
            .iter()
            .find(|task| task.step == step)
            .unwrap()
            .clone();
        let job = if task.exit.is_some() { 0 } else { step };
        let m = Put::new(kind::DONE, id)
            .u8(1)
            .u32(task.exit.unwrap_or(0) as u32);
        let m = m.u32(job).u64(task.out.len() as u64);
        self.tell(w, m.str(task.out.as_bytes()));
    }

    /// A program does its next line.
    fn works(&mut self, w: usize, i: usize) {
        let task = self.tasks(w)[i].clone();
        let Some(line) = task.lines.get(task.at) else {
            return self.change_one(w, task.step, |task| task.exit = Some(0));
        };
        let number = self.random(1 << 30).to_string();
        let line = line.replace("%n", &number);
        let line = line.replace("%k", &"k".repeat(59_000));
        let mut words = line.splitn(4, ' ');
        let mut word = || words.next().unwrap_or("").to_string();
        let (method, place, path, body) = (word(), word(), word(), word());
        if method == "sleep" {
            let until = self.clock() + place.parse::<u64>().unwrap() * SECOND;
            return self.change_one(w, task.step, |task| {
                (task.until, task.at) = (until, task.at + 1);
            });
        }
        let ask = Ask {
            place,
            method,
            path,
            headers: Vec::new(),
            body,
            came: Vec::new(),
        };
        self.change_one(w, task.step, |task| task.ask = Some(ask.clone()));
        self.ask(w, task.step, u64::MAX, &ask);
    }

    fn ask(&mut self, w: usize, step: u32, had: u64, ask: &Ask) {
        let id = self.id(w);
        // A number stands for a place that is not in the list.
        let known = self.worlds[w].places.get(&ask.place).copied();
        let place = known.unwrap_or_else(|| ask.place.parse().expect("no such place"));
        self.worlds[w].asks.push((id, step));
        let m = Put::new(kind::ASK, id).u32(step).u64(had).u8(place);
        let m = m.str(ask.method.as_bytes()).str(ask.path.as_bytes());
        let one =
            |m: Put, (name, value): &(String, String)| m.str(name.as_bytes()).str(value.as_bytes());
        let m = ask
            .headers
            .iter()
            .fold(m.u16(ask.headers.len() as u16), one);
        self.tell(w, m.str(ask.body.as_bytes()));
    }

    // --- outside -------------------------------------------------------------------------

    /// JOB. Before a request leaves, it is in the record (10.4).
    fn sender(&mut self, s: usize, m: &[u8]) {
        let (what, id, mut get) = Get::open(m).unwrap();
        assert_eq!(what, sender::JOB);
        assert!(
            self.senders[s].is_none(),
            "sender {s} has something to do already"
        );
        let place = get.u8().unwrap();
        let text = |get: &mut Get| get.str(MSG_MAX).unwrap().to_vec();
        let host = String::from_utf8(text(&mut get)).unwrap();
        get.u16().unwrap();
        text(&mut get);
        assert_eq!(get.u8(), Some(2));
        assert_eq!(get.raw(32), Some(&[place; 32][..]));
        let (head, key_line) = (text(&mut get), text(&mut get));
        let (sealed, body) = (text(&mut get), text(&mut get));
        get.end().unwrap();
        let key_line = match key_line.is_empty() {
            true => Vec::new(),
            false => {
                assert_eq!(sealed, format!("sealed {place}").as_bytes());
                [&key_line, &b"[key]\r\n"[..]].concat()
            }
        };
        let request = [&head, &key_line, &b"\r\n"[..], &body].concat();
        let left = |(p, bytes, _): &(u8, Vec<u8>, Option<u8>)| *p == place && *bytes == request;
        assert!(
            self.left().iter().any(left),
            "it leaves before it is in the record"
        );
        self.senders[s] = Some(Job {
            id,
            host,
            request,
            arrived: false,
        });
    }

    /// The server gets the request, and later it answers. What it does, the path says.
    fn server(&mut self, s: usize) {
        let job = self.senders[s].as_mut().unwrap();
        let (id, to) = (job.id, &mut self.to[W_SENDER as usize + s]);
        let end = |result, why: &str| {
            Put::new(sender::END, id)
                .u8(result)
                .str(why.as_bytes())
                .done()
        };
        if job.has(b"/none") {
            to.push_back(end(
                rec::NEVER_LEFT,
                &format!("no connection to {}", job.host),
            ));
            self.senders[s] = None;
            return;
        }
        if !job.arrived {
            job.arrived = true;
            self.outside
                .log
                .push((job.host.clone(), job.request.clone()));
            return;
        }
        let request = String::from_utf8_lossy(&job.request).into_owned();
        let line = request.split(" HTTP/1.1").next().unwrap();
        let mut answer = answer_to(line, request.split_once("\r\n\r\n").unwrap().1);
        let cut = job.has(b"/cut");
        if cut {
            answer.truncate(30);
        }
        for part in answer.chunks(16_000) {
            to.push_back(Put::new(sender::PART, id).str(part).done());
        }
        to.push_back(match cut {
            true => end(rec::UNCLEAR, "the line was cut"),
            false => end(rec::COMPLETE, ""),
        });
        self.senders[s] = None;
    }

    /// Everything that has left, as the record says it: place, request, and its result.
    pub fn left(&self) -> Vec<(u8, Vec<u8>, Option<u8>)> {
        let (mut reads, mut sends) = (BTreeMap::new(), BTreeMap::new());
        for r in self.records() {
            let mut get = histfmt::Get(&r.body);
            match r.kind {
                rec::READ => {
                    let (number, _world, place) = (get.u32().unwrap(), get.u8(), get.u8().unwrap());
                    reads.insert(number, (place, get.str().unwrap().to_vec(), true, None));
                }
                rec::ASK => {
                    let (number, _world, place) = (get.u32().unwrap(), get.u8(), get.u8().unwrap());
                    get.raw(4 + 1 + 4).unwrap();
                    get.str().unwrap();
                    get.raw(8).unwrap();
                    get.str().unwrap();
                    if number > 0 {
                        sends.insert(number, (place, get.str().unwrap().to_vec(), false, None));
                    }
                }
                rec::SENDING => sends.get_mut(&get.u32().unwrap()).unwrap().2 = true,
                rec::ANSWER => {
                    let (of, number) = (get.u8().unwrap(), get.u32().unwrap());
                    let all = if of == rec::OF_READ {
                        &mut reads
                    } else {
                        &mut sends
                    };
                    let one = all.get_mut(&number);
                    let why = format!("record {}: ANSWER to {of}, {number}", r.no);
                    one.expect(&why).3 = get.u8();
                }
                _ => {}
            }
        }
        let all = reads.into_values().chain(sends.into_values());
        let left = all.filter(|(_, _, left, _)| *left);
        left.map(|(place, request, _, result)| (place, request, result))
            .collect()
    }

    /// The whole record, for people who look for a fault.
    pub fn story(&self) -> String {
        let mut story = String::new();
        for r in self.records() {
            let mut get = histfmt::Get(&r.body);
            let mut n = |size: usize| {
                let mut all = [0; 8];
                let there = get.raw(size).unwrap_or(&[]);
                all[..there.len()].copy_from_slice(there);
                u64::from_le_bytes(all)
            };
            let text = match r.kind {
                rec::BOOT => String::from("BOOT"),
                rec::GO => String::from("GO"),
                rec::STOP => String::from("STOP"),
                rec::MOMENT => format!(
                    "MOMENT world {} {} after {} why {} step {}",
                    n(1),
                    n(4),
                    n(4),
                    n(1),
                    n(4)
                ),
                rec::BACK => format!(
                    "BACK world {} to {} kept_as {} by {}",
                    n(1),
                    n(4),
                    n(4) as i32,
                    n(1)
                ),
                rec::STEP => {
                    let (step, world, tool, len) = (n(4), n(1), n(1), n(4) as usize);
                    let args = String::from_utf8_lossy(&r.body[10..10 + len]).replace('\n', " / ");
                    let exit = &r.body[10 + len..14 + len];
                    let exit = i32::from_le_bytes(exit.try_into().unwrap());
                    format!("STEP {step} world {world} tool {tool} exit {exit}: {args:?}")
                }
                rec::ASK => {
                    let (send, world, place, step) = (n(4), n(1), n(1), n(4));
                    let (verdict, other, len) = (n(1), n(4), n(4) as usize);
                    let rest = String::from_utf8_lossy(&r.body[19..]).into_owned();
                    let (why, rest) = rest.split_at(len);
                    let path = rest.split(' ').nth(1).unwrap_or("");
                    format!(
                        "ASK {send} world {world} place {place} step {step} verdict {verdict} other {other} {why:?} {path}"
                    )
                }
                rec::DECIDE => format!("DECIDE {} what {} by {}", n(4), n(1), n(1)),
                rec::SENDING => format!("SENDING {}", n(4)),
                rec::READ => format!("READ {} world {} place {}", n(4), n(1), n(1)),
                rec::ANSWER => format!(
                    "ANSWER of {} number {} result {} bytes {}",
                    n(1),
                    n(4),
                    n(1),
                    n(8)
                ),
                rec::SHOWN => format!("SHOWN {} step {}", n(4), n(4)),
                rec::BROKE => format!("BROKE world {}", n(1)),
                rec::CLEAR => String::from("CLEAR"),
                kind => format!("kind {kind}"),
            };
            story += &format!(
                "{:>5} {:>8} {text}\n",
                r.no,
                (r.time / SECOND).saturating_sub(1_000_000)
            );
        }
        story
    }

    /// How often a server has got a request with these words in it.
    pub fn got(&self, words: &str) -> usize {
        let there =
            |(_, request): &&(String, Vec<u8>)| String::from_utf8_lossy(request).contains(words);
        self.outside.log.iter().filter(there).count()
    }
}

/// The answer of every server: `line` is `METHOD path`. Of `/long` the record
/// keeps everything, of `/big` only the beginning (9.2).
fn answer_to(line: &str, body: &str) -> Vec<u8> {
    let code = match line.contains("/error") {
        true => "500 Error",
        false => "200 OK",
    };
    let mut answer = format!("HTTP/1.1 {code}\r\n\r\n{line} {body}|").into_bytes();
    let size = match line {
        _ if line.contains("/long") => 50_000,
        _ if line.contains("/big") => 150_000,
        _ => 0,
    };
    let more = answer.len()..size;
    answer.extend(more.map(|i| b' ' + (i % 89) as u8));
    answer
}

impl Job {
    fn has(&self, word: &[u8]) -> bool {
        let line = self.request.split(|c| *c == b'\r').next().unwrap();
        line.windows(word.len()).any(|part| part == word)
    }
}
