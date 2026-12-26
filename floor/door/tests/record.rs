//! The door against the real history (floor/history) on a disk in memory. The
//! test plays the agent, the owner, the worlds and the kernel, and it cuts
//! the power. After every start the door must know what it knew before.
//!
//! What the door says about undone steps and running jobs is compared with the
//! memory of the world itself: there each step leaves a mark when it begins,
//! and another one when it ends.

#[path = "../../history/tests/play/mod.rs"]
mod play;

use ::history::keeper::Keeper;
use abi::kinds::{history, port, screen, tool, world as kind};
use abi::{
    LOOK_BROKEN, LOOK_PAUSED, LOOK_RUNNING, W_HISTORY, W_PORT, W_SCREEN, W_WORLD, WorldLook,
};
use door::doorcore::{Door, In, Out};
use histfmt::Rec;
use play::common::{Shared, image};
use play::{Calls, Fake, SECOND, State};
use rt::{Get, Put};
use std::collections::{BTreeSet, VecDeque};

const PAGES: u32 = 300;
/// The page that holds the number of the step that runs, and the pages from
/// here on that show which steps have ended.
const RUNS: usize = 40;
const ENDED: usize = 50;

struct Pc {
    fake: Fake,
    keeper: Keeper<Shared, Calls>,
    door: Door,
    open: bool,
    stops: u32,
    epochs: [u64; 2],
    /// The answers that nobody has looked at yet: ok, moment, text.
    replies: Vec<(u8, u32, String)>,
    /// The CALL that each world works on: its id and its step.
    calls: [Option<(u32, u32)>; 2],
    /// All steps that a CALL has named since the start of the PC.
    named: [BTreeSet<u32>; 2],
    strip: Vec<u8>,
    /// What is on its way, in the order in which it was sent.
    ways: VecDeque<Out>,
    busy: bool,
}

fn new_disk() -> Shared {
    let shared = Shared::new(20_000);
    image(&shared, 6_000, &[PAGES, PAGES], 9);
    shared
}

/// One RECORDS: was it the last, and its records.
fn records(m: &[u8]) -> (bool, Vec<Rec>) {
    let (what, id, mut get) = Get::open(m).unwrap();
    assert_eq!((what, id), (history::RECORDS, 0));
    let (last, count) = (get.u8().unwrap() == 1, get.u16().unwrap());
    let one = |_| Rec {
        no: get.u64().unwrap(),
        time: get.u64().unwrap(),
        kind: get.u16().unwrap(),
        body: get.str(65_536).unwrap().to_vec(),
    };
    (last, (0..count).map(one).collect())
}

impl Pc {
    /// The start of the PC, up to the first G and the HELLO of both worlds.
    fn start(disk: &Shared, starts: u64) -> Pc {
        let fake = Fake::new(2, PAGES);
        let sizes = [PAGES, PAGES];
        let mut keeper = Keeper::start(fake.calls(), Ok(disk.clone()), starts, &[5; 32], &sizes);
        let mut door = Door::new();
        let all = Put::new(history::REPLAY, 0).u64(1).u32(0).done();
        keeper.message(&all, &mut Vec::new());
        loop {
            let (last, records) = records(&keeper.more().unwrap());
            records.iter().for_each(|record| door.replay(record));
            if last {
                break;
            }
        }
        let mut out = Vec::new();
        let now = fake.now();
        door.begin(now, starts, &sizes, &mut out);
        let mut pc = Pc {
            fake,
            keeper,
            door,
            open: false,
            stops: 0,
            epochs: [0; 2],
            replies: Vec::new(),
            calls: [None; 2],
            named: Default::default(),
            strip: Vec::new(),
            ways: out.into(),
            busy: false,
        };
        pc.pass_on();
        pc.go();
        pc
    }

    fn go(&mut self) {
        let m = Put::new(screen::WANTGO, 0).done();
        self.on(In::Msg {
            wire: W_SCREEN,
            m: &m,
        });
        assert!(self.open, "G does not work");
    }

    fn on(&mut self, i: In) {
        let mut out = Vec::new();
        self.door.on(self.fake.now(), i, &mut out);
        self.ways.extend(out);
        if !self.busy {
            self.busy = true;
            self.pass_on();
            self.busy = false;
        }
    }

    /// Carries every message to where it goes, until nobody says anything more.
    fn pass_on(&mut self) {
        loop {
            if self.ways.is_empty() {
                self.worlds_speak();
            }
            let Some(what) = self.ways.pop_front() else {
                return;
            };
            let Out::Msg { wire, m } = what else {
                panic!("this door resets nobody")
            };
            match wire {
                W_HISTORY => {
                    let mut answers = Vec::new();
                    self.keeper.message(&m, &mut answers);
                    self.hear_history(answers);
                }
                W_PORT => {
                    let (what, _, mut get) = Get::open(&m).unwrap();
                    assert_eq!(what, port::REPLY);
                    let (ok, moment) = (get.u8().unwrap(), get.u32().unwrap());
                    get.raw(16).unwrap();
                    let text = get.str(8_000).unwrap().to_vec();
                    self.replies
                        .push((ok, moment, String::from_utf8(text).unwrap()));
                }
                W_SCREEN if m[..2] == screen::GOOK.to_le_bytes() => {
                    self.open = true;
                    let stops = self.stops;
                    self.on(In::Gate { open: true, stops });
                }
                W_SCREEN => self.strip = m,
                _ => {
                    let w = (wire - W_WORLD) as usize;
                    let (what, id, mut get) = Get::open(&m).unwrap();
                    if what == kind::CALL {
                        assert_eq!(get.u8(), Some(tool::RUN));
                        let step = get.u32().unwrap();
                        assert!(self.named[w].insert(step), "step {step} came twice");
                        self.calls[w] = Some((id, step));
                        self.work(w, RUNS, step as u8);
                    }
                }
            }
        }
    }

    fn hear_history(&mut self, answers: Vec<Vec<u8>>) {
        for m in answers {
            // As the program does: first a look at the worlds, then the message.
            self.look();
            let wire = W_HISTORY;
            self.on(In::Msg { wire, m: &m });
            self.look();
        }
    }

    /// LOOK at both worlds.
    fn look(&mut self) {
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

    /// A world that was put back says HELLO, as soon as it can run, and names
    /// the step that runs in the state it was put into.
    fn worlds_speak(&mut self) {
        for w in 0..2 {
            let epoch = self.epoch(w);
            let runs = self.fake.get().worlds[w].state == State::Running;
            if epoch == self.epochs[w] || !runs || !self.open {
                continue;
            }
            self.epochs[w] = epoch;
            self.calls[w] = None;
            let jobs = self.fake.page(w, RUNS) as u32;
            let m = Put::new(kind::HELLO, 1).u16((jobs > 0) as u16);
            let m = if jobs > 0 { m.u32(jobs) } else { m };
            let (wire, m) = (W_WORLD + w as u32, m.done());
            self.on(In::Msg { wire, m: &m });
        }
    }

    fn epoch(&self, w: usize) -> u64 {
        let at = std::mem::offset_of!(abi::WorldInfo, epoch);
        let page = self.fake.get().worlds[w].memory.pages[0];
        u64::from_le_bytes(page[at..at + 8].try_into().unwrap())
    }

    /// The world runs and writes a page. If it has no lease, it wants one.
    fn work(&mut self, w: usize, page: usize, byte: u8) {
        if !self.fake.may_run(w) {
            self.keeper.wants(w);
        }
        assert!(self.fake.work(w, page, byte), "world {w} does not run");
    }

    fn sleep(&mut self, seconds: u64) {
        let until = self.fake.now().0 + seconds * SECOND;
        loop {
            let (now, next) = (self.fake.now().0, self.keeper.wake_at());
            let next = next.min(self.door.wake_at()).max(now);
            self.fake.get().now = next.min(until);
            if next >= until {
                return;
            }
            let mut answers = Vec::new();
            self.keeper.time(&mut answers);
            self.hear_history(answers);
            self.on(In::Time);
        }
    }

    fn tool(&mut self, w: usize, tool: u8, fields: impl FnOnce(Put) -> Put) {
        let m = fields(Put::new(port::TOOL, 5).u8(w as u8).u8(tool)).done();
        self.on(In::Msg {
            wire: W_PORT,
            m: &m,
        });
    }

    /// The step of this world ends well.
    fn done(&mut self, w: usize) {
        let (call, step) = self.calls[w].take().expect("no step runs");
        self.work(w, RUNS, 0);
        self.work(w, ENDED + step as usize, 1);
        let m = Put::new(kind::DONE, call).u8(1).u32(7).u32(0).u64(2);
        let (wire, m) = (W_WORLD + w as u32, m.str(b"ok").done());
        self.on(In::Msg { wire, m: &m });
    }

    /// The steps that have ended in the present state of a world.
    fn ended(&self, w: usize) -> BTreeSet<u32> {
        let there = |step: &u32| self.fake.page(w, ENDED + *step as usize) == 1;
        (0..PAGES - ENDED as u32).filter(there).collect()
    }

    fn reply(&mut self) -> (u8, u32, String) {
        assert_eq!(self.replies.len(), 1, "{:?}", self.replies);
        self.replies.remove(0)
    }

    /// What the door says about the last steps, without those that the record does not have.
    fn steps(&mut self, w: usize) -> Vec<String> {
        assert!(self.replies.is_empty());
        self.tool(w, tool::STEPS, |m| m.u32(0).u32(1_000));
        let text = self.reply().2;
        let lines = text.lines().filter(|line| !line.contains(" running  "));
        lines.map(String::from).collect()
    }
}

/// `3, 5 to 7` as a set.
fn named(text: &str) -> BTreeSet<u32> {
    let one = |part: &str| {
        let ends: Vec<u32> = part.split(" to ").map(|n| n.parse().unwrap()).collect();
        ends[0]..=ends[ends.len() - 1]
    };
    text.split(", ").flat_map(one).collect()
}

/// What `back` has to say, as far as the world knows it.
fn check_back(pc: &mut Pc, w: usize, to: u32, before: &BTreeSet<u32>) {
    let (ok, moment, text) = pc.replies.pop().expect("no answer to back");
    assert_eq!((ok, moment), (1, to), "{text}");
    assert!(
        text.starts_with(&format!("You are at moment {to} (")),
        "{text}"
    );
    let undone = text.split_once("Undone inside the world: step ");
    let undone = undone.map_or(BTreeSet::new(), |(_, rest)| {
        named(rest.split_once(".\n").unwrap().0)
    });
    let gone: BTreeSet<u32> = before.difference(&pc.ended(w)).copied().collect();
    assert_eq!(undone, gone, "{text}");
    let job = match pc.fake.page(w, RUNS) {
        0 => String::from("No job runs here."),
        step => format!("Still running here: job {step}."),
    };
    assert!(text.ends_with(&job), "{text}");
}

#[test]
fn a_step_that_ran_when_the_power_failed() {
    let disk = new_disk();
    let mut pc = Pc::start(&disk, 1);
    pc.tool(0, tool::RUN, |m| m.str(b"npm install").str(b"").u32(600));
    assert_eq!(pc.calls[0].unwrap().1, 1);
    pc.sleep(11);
    // The power fails. The step was in no STEP record, but the timer has saved
    // the world while it ran, so it goes on after the start.
    let mut pc = Pc::start(&disk, 2);
    pc.tool(0, tool::RUN, |m| m.str(b"npm install").str(b"").u32(600));
    let (ok, moment, text) = pc.reply();
    assert_eq!((ok, moment), (0, 1));
    let why = "why: Pilot OS was started again, and the world went on from its last moment on the disk: it was put back to moment 1 while no step ran, so this call was not done\n";
    assert!(text.contains(why), "{text}");
    assert!(
        text.contains("undone. Still running here: job 1.\n"),
        "{text}"
    );
    // Now the agent knows it. Its next step gets a number of its own.
    pc.tool(0, tool::RUN, |m| m.str(b"npm test").str(b"").u32(600));
    assert_eq!(pc.calls[0].unwrap().1, 2);
    // World 1 has done nothing, so there is no news for its agent.
    pc.tool(1, tool::RUN, |m| m.str(b"ls").str(b"").u32(600));
    assert_eq!(pc.calls[1].unwrap().1, 1);
}

#[test]
fn the_list_of_steps_after_a_start_is_the_one_before() {
    let disk = new_disk();
    let mut pc = Pc::start(&disk, 1);
    for cmd in ["one", "two", "three"] {
        pc.tool(0, tool::RUN, |m| m.str(cmd.as_bytes()).str(b"/tmp").u32(9));
        pc.done(0);
        assert_eq!(pc.reply().0, 1);
    }
    let before = pc.ended(0);
    pc.tool(0, tool::BACK, |m| m.u32(1).str(b"two was wrong"));
    check_back(&mut pc, 0, 1, &before);
    pc.tool(0, tool::RUN, |m| m.str(b"never ends").str(b"").u32(1));
    pc.sleep(7);
    assert_eq!(pc.reply().0, 0);
    let list = pc.steps(0);
    let wanted = "-          moment 0     start\n\
         step 1     moment 1     exit 7         run one\n\
         step 2     moment 2     exit 7         run two\n\
         step 3     moment 3     exit 7         run three\n\
         -          moment 1     back           two was wrong\n\
         step 4     -            no answer      run never ends";
    assert_eq!(list.join("\n"), wanted);
    let mut pc = Pc::start(&disk, 2);
    let after = pc.steps(0);
    assert_eq!(after[..after.len() - 1], list);
    assert_eq!(after.last().unwrap(), "-          moment 1     start");
    assert_eq!(
        pc.strip[8..17],
        [2, 0, 0, 0, 0, 0, 0, 0, 0],
        "starts, older"
    );
}

#[test]
fn a_random_day_with_power_cuts() {
    let mut cuts = 0;
    for seed in 1..=40u64 {
        let mut state = seed;
        let mut random = move |most: u64| {
            state = state
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            (state >> 33) % most
        };
        let disk = new_disk();
        let mut starts = 1;
        let mut pc = Pc::start(&disk, starts);
        // The steps whose end the record knows, and the highest number of a moment.
        let mut closed = [BTreeSet::new(), BTreeSet::new()];
        let mut newest = [0u32; 2];
        for event in 0..300 {
            let w = random(2) as usize;
            assert!(
                pc.replies.is_empty(),
                "seed {seed}, event {event}: {:?}",
                pc.replies
            );
            match random(12) {
                0..3 if pc.calls[w].is_none() => {
                    let next = named_next(&pc, w, &closed[w]);
                    pc.tool(w, tool::RUN, |m| m.str(b"x").str(b"").u32(1_000));
                    if let Some((ok, _, text)) = pc.replies.pop() {
                        assert_eq!(ok, 0);
                        if text.contains(" broke 3 times") {
                            continue; // only `back` helps
                        }
                        assert!(
                            text.contains(" while no step ran, so this call was not done"),
                            "{text}"
                        );
                        pc.tool(w, tool::RUN, |m| m.str(b"x").str(b"").u32(1_000));
                    }
                    let step = pc.calls[w].expect("no CALL").1;
                    assert!(next(step), "seed {seed}, event {event}: step {step}");
                    assert!(step < PAGES - ENDED as u32, "too many steps for this test");
                }
                3..6 if pc.calls[w].is_some() => {
                    let step = pc.calls[w].unwrap().1;
                    pc.done(w);
                    let (ok, moment, text) = pc.reply();
                    assert_eq!((ok, &text[..7]), (1, "exit 7,"));
                    closed[w].insert(step);
                    newest[w] = newest[w].max(moment);
                }
                6 | 7 if pc.fake.get().worlds[w].state == State::Running => {
                    let (page, byte) = (1 + random(30) as usize, random(4) as u8);
                    pc.work(w, page, byte);
                }
                8 => pc.sleep(random(25)),
                9 => {
                    let (to, before) = (random(newest[w] as u64 + 1) as u32, pc.ended(w));
                    let step = pc.calls[w];
                    pc.tool(w, tool::BACK, |m| m.u32(to).str(b"because"));
                    if pc.replies.last().unwrap().0 == 0 {
                        assert!(pc.reply().2.contains("is no longer kept"));
                        continue;
                    }
                    check_back(&mut pc, w, to, &before);
                    if let Some((_, step)) = step {
                        assert!(pc.reply().2.contains("while this step ran"));
                        closed[w].insert(step);
                    }
                }
                10 if random(3) == 0 && pc.fake.get().worlds[w].state == State::Running => {
                    let step = pc.calls[w];
                    pc.fake.get().worlds[w].state = State::Broken;
                    pc.look();
                    if let Some((_, step)) = step {
                        let text = pc.reply().2;
                        assert!(text.contains(" broke "), "{text}");
                        closed[w].insert(step);
                        pc.calls[w] = None;
                    }
                }
                11 if random(3) == 0 => {
                    // F12, some time, and G.
                    pc.stops += 1;
                    let stops = pc.stops;
                    pc.open = false;
                    pc.on(In::Gate { open: false, stops });
                    pc.sleep(random(1_000)); // history saves also while the PC is stopped
                    pc.go();
                }
                11 => {
                    let lists = [pc.steps(0), pc.steps(1)];
                    starts += 1;
                    cuts += 1;
                    pc = Pc::start(&disk, starts);
                    for (w, before) in lists.iter().enumerate() {
                        let mut after = pc.steps(w);
                        // A step that only the world still knows gets its line now.
                        let runs = format!("step {}", pc.fake.page(w, RUNS));
                        if after.last().unwrap().contains(" runs on") {
                            let line = after.pop().unwrap();
                            assert_eq!(line.split("  ").next(), Some(&runs[..]));
                            closed[w].insert(pc.fake.page(w, RUNS) as u32);
                        }
                        let (last, after) = after.split_last().unwrap();
                        assert!(last.contains(" start"), "{last}");
                        // The answer has room for the newest lines only.
                        let same = before.len().min(after.len());
                        assert_eq!(before[before.len() - same..], after[after.len() - same..]);
                    }
                }
                _ => {}
            }
        }
    }
    assert!(cuts > 300, "{cuts} power cuts");
}

/// Which number the next step may have: none that the record knows, and none
/// that runs in the present state of the world.
fn named_next(pc: &Pc, w: usize, closed: &BTreeSet<u32>) -> impl Fn(u32) -> bool + use<> {
    let runs = pc.fake.page(w, RUNS) as u32;
    let known = closed.last().copied().unwrap_or(0).max(runs);
    move |step| step > known
}
