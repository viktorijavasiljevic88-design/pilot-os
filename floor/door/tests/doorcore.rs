//! The library `door::doorcore`: the way of a step (contract, 10.7, 10.8, 11
//! and 12.2). The test plays the port, the world, history and the screen.
//!
//! With the broken build `bad_noreturn` the tests about breaks fail, as they
//! must: `cargo test -p door --features bad_noreturn`.

use ::port::words;
use abi::kinds::{history, port, screen, tool, world as kind};
use abi::{
    LOOK_BROKEN, LOOK_RUNNING, NO_LIMIT, W_HISTORY, W_PORT, W_SCREEN, W_WORLD, WHO_FLOOR,
    WorldLook, rec,
};
use door::doorcore::{Door, In, Out};
use rt::{Get, Put};
use std::collections::BTreeMap;

const SECOND: u64 = 1_000_000_000;
const SINCE_1970: u64 = 1_800_000_000 * SECOND;

struct Bench {
    door: Door,
    now: u64,
    /// What the door has sent and nobody has looked at yet, for each wire.
    sent: BTreeMap<u32, Vec<Vec<u8>>>,
    /// The records of its LOGs: who, kind, body.
    logs: Vec<(u8, u16, Vec<u8>)>,
    last_log: u32,
    /// How many records each of its LOGs has, and how many there are on the disk.
    in_log: BTreeMap<u32, u64>,
    records: u64,
}

/// The body of a record.
fn body() -> histfmt::Put {
    histfmt::Put::new()
}

/// What the record of a new disk says of a world, and of the first start.
fn first_records() -> Vec<(u16, Vec<u8>)> {
    let moment = body().u8(0).u32(0).u32(0).u8(rec::WHY_FIRST).u32(0);
    let boot = body().u64(1).raw(&[0; 32]).u8(0);
    let back = body().u8(0).u32(0).u32(u32::MAX).u8(rec::BY_START);
    vec![
        (rec::FORMAT, vec![]),
        (rec::MOMENT, moment.done()),
        (rec::BOOT, boot.done()),
        (rec::BACK, back.str(b"").done()),
    ]
}

/// A REPLY: its id, ok, the moment, the text.
type Reply = (u32, u8, u32, String);

impl Bench {
    /// A door that has read these records, before the first G.
    fn after(records: Vec<(u16, Vec<u8>)>) -> Bench {
        let (mut left, count) = (records.len(), records.len() as u64);
        let mut bench = Bench {
            door: Door::new(),
            now: SECOND,
            sent: BTreeMap::new(),
            logs: Vec::new(),
            last_log: 0,
            in_log: BTreeMap::new(),
            records: count,
        };
        for (no, (kind, body)) in (1u64..).zip(records) {
            left -= 1;
            let m = Put::new(history::RECORDS, 0).u8((left == 0) as u8).u16(1);
            let m = m.u64(no).u64(SINCE_1970).u16(kind).str(&body);
            let m = m.u64(count).raw(b"at-start").raw(&[0; 3]).done();
            assert_eq!(bench.door.replay(&m[..m.len() - 1]), None, "it is cut");
            assert_eq!(bench.door.replay(&m), Some(left == 0));
        }
        let mut out = Vec::new();
        let now = (bench.now, SINCE_1970 + bench.now);
        bench.door.looked(0, LOOK_RUNNING);
        bench.door.begin(now, 3, &[512, 0], &mut out);
        bench.sort(out);
        bench
    }

    /// The owner presses G.
    fn go(&mut self, stops: u32) {
        self.on(In::Gate { open: false, stops });
        self.logs.retain(|log| log.1 != rec::STOP);
        self.says(W_SCREEN, Put::new(screen::WANTGO, 0).u32(stops));
        assert_eq!(self.logs.pop(), Some((WHO_FLOOR, rec::GO, vec![])));
        self.logged();
        let gook = Put::new(screen::GOOK, 0).u32(stops).done();
        assert!(self.take(W_SCREEN).contains(&gook));
        self.on(In::Gate { open: true, stops });
    }

    /// The answer to the last LOG.
    fn logged(&mut self) {
        let first = self.records + 1;
        self.records += self.in_log.remove(&self.last_log).expect("no such LOG");
        let m = Put::new(history::LOGGED, self.last_log).u64(first);
        self.history_says(m.u64(0).raw(&[0; 11]).done());
    }

    /// A door after the first G, and a world that has said its first HELLO.
    fn new() -> Bench {
        let mut bench = Bench::after(first_records());
        bench.go(0);
        bench.hello(&[]);
        bench
    }

    fn says(&mut self, wire: u32, m: Put) {
        let m = m.done();
        self.on(In::Msg { wire, m: &m });
    }

    fn sort(&mut self, out: Vec<Out>) {
        for what in out {
            match what {
                Out::Msg { wire: W_HISTORY, m } if m[..2] == history::LOG.to_le_bytes() => {
                    let (_, id, mut get) = Get::open(&m).unwrap();
                    let (who, count) = (get.u8().unwrap(), get.u16().unwrap());
                    assert!(count > 0);
                    for _ in 0..count {
                        let kind = get.u16().unwrap();
                        let body = get.str(65_536).unwrap().to_vec();
                        self.logs.push((who, kind, body));
                    }
                    get.end().unwrap();
                    self.in_log.insert(id, count as u64);
                    self.last_log = id;
                }
                Out::Msg { wire, m } => self.sent.entry(wire).or_default().push(m),
                Out::Reset { .. } => panic!("this door resets nobody"),
            }
        }
    }

    fn on(&mut self, i: In) {
        let mut out = Vec::new();
        self.door.on((self.now, SINCE_1970 + self.now), i, &mut out);
        self.sort(out);
    }

    /// Lets time pass, and wakes the door when it wants to be woken.
    fn pass(&mut self, ns: u64) {
        let end = self.now + ns;
        while self.door.wake_at() <= end {
            self.now = self.now.max(self.door.wake_at());
            self.on(In::Time);
        }
        self.now = end;
    }

    fn take(&mut self, wire: u32) -> Vec<Vec<u8>> {
        self.sent.remove(&wire).unwrap_or_default()
    }

    /// The one message of a wire.
    fn one(&mut self, wire: u32) -> Vec<u8> {
        let mut all = self.take(wire);
        assert_eq!(all.len(), 1, "wire {wire}: {all:?}");
        all.remove(0)
    }

    fn tool(&mut self, id: u32, tool: u8, fields: impl FnOnce(Put) -> Put) {
        let m = fields(Put::new(port::TOOL, id).u8(0).u8(tool)).done();
        self.on(In::Msg {
            wire: W_PORT,
            m: &m,
        });
    }

    fn run(&mut self, id: u32, cmd: &str, seconds: u32) {
        self.tool(id, tool::RUN, |m| {
            m.str(cmd.as_bytes()).str(b"").u32(seconds)
        });
    }

    fn back(&mut self, id: u32, to: u32) {
        self.tool(id, tool::BACK, |m| m.u32(to).str(b"because"));
    }

    fn hello(&mut self, jobs: &[u32]) {
        let mut m = Put::new(kind::HELLO, 77).u16(jobs.len() as u16);
        for job in jobs {
            m = m.u32(*job);
        }
        self.world_says(m.done());
        // PLACES first; the CALL of a step that waited may follow at once.
        let mut all = self.take(W_WORLD);
        assert_eq!(all.remove(0), Put::new(kind::PLACES, 77).u16(0).done());
        self.sent.insert(W_WORLD, all);
    }

    fn world_says(&mut self, m: Vec<u8>) {
        self.on(In::Msg {
            wire: W_WORLD,
            m: &m,
        });
    }

    fn history_says(&mut self, m: Vec<u8>) {
        self.on(In::Msg {
            wire: W_HISTORY,
            m: &m,
        });
    }

    /// The one CALL that is on its way: its id, the tool, the step, the arguments.
    fn call(&mut self) -> (u32, u8, u32, Vec<u8>) {
        let m = self.one(W_WORLD);
        let (what, id, mut get) = Get::open(&m).unwrap();
        assert_eq!(what, kind::CALL);
        (id, get.u8().unwrap(), get.u32().unwrap(), m[13..].to_vec())
    }

    fn done(&mut self, call: u32, exit: i32, job: u32, text: &str) {
        let m = Put::new(kind::DONE, call)
            .u8(1)
            .u32(exit as u32)
            .u32(job)
            .u64(text.len() as u64)
            .str(text.as_bytes());
        self.world_says(m.done());
    }

    /// The one question to history: its kind, its id, and the bytes after the head.
    fn asked(&mut self) -> (u16, u32, Vec<u8>) {
        let m = self.one(W_HISTORY);
        let (what, id, _) = Get::open(&m).unwrap();
        (what, id, m[8..].to_vec())
    }

    fn saved(&mut self, id: u32, moment: u32) {
        // A MOMENT, and after a step also its STEP. The timer has no id.
        let no = self.records + 1;
        self.records = no + (id != 0) as u64;
        let m = Put::new(history::SAVED, id).u8(0).u32(moment).u64(no);
        self.history_says(m.u32(9).u64(0).raw(&[0; 11]).done());
    }

    fn backed(&mut self, id: u32, to: u32, kept_as: u32) {
        // A MOMENT, if the state before is kept, and the BACK.
        self.records += 1 + (kept_as != u32::MAX) as u64;
        let m = Put::new(history::BACKED, id).u8(0).u32(to).u32(kept_as);
        self.history_says(m.u64(self.records).u64(0).raw(&[0; 11]).done());
    }

    fn replies(&mut self) -> Vec<Reply> {
        let all = self.take(W_PORT);
        all.iter().map(|m| read_reply(m)).collect()
    }

    fn reply(&mut self) -> Reply {
        let mut all = self.replies();
        assert_eq!(all.len(), 1, "{all:?}");
        all.remove(0)
    }

    /// Runs one command from TOOL to REPLY.
    fn whole_step(&mut self, id: u32, cmd: &str, moment: u32) -> Reply {
        self.run(id, cmd, 60);
        let call = self.call().0;
        self.done(call, 0, 0, "x\n");
        let asked = self.asked().1;
        self.saved(asked, moment);
        self.reply()
    }

    fn breaks(&mut self) {
        let look = WorldLook {
            state: LOOK_BROKEN,
            vector: 14,
            error: 0,
            addr: 0x10,
            rip: 0x4010_0000,
        };
        self.on(In::Broke { world: 0, look });
    }
}

/// A REPLY has only facts. The tests look at the words that the port makes from
/// them, because that is what the agent reads.
fn read_reply(m: &[u8]) -> Reply {
    let reply = words::read(m).expect("a good REPLY");
    let (id, ok, moment, text) = (reply.id, reply.ok, reply.moment, reply.text);
    assert!(text.len() <= 7_900, "{} bytes", text.len());
    assert!(!text.contains("nobody knows what that means"), "{text}");
    if !ok {
        assert_four(&text);
    }
    (id, ok as u8, moment, text)
}

fn assert_four(text: &str) {
    let lines: Vec<&str> = text.split('\n').collect();
    assert_eq!(lines.len(), 4, "{text}");
    for (line, start) in lines
        .iter()
        .zip(["failed: ", "why: ", "changed: ", "next: "])
    {
        assert!(
            line.starts_with(start) && line.len() > start.len(),
            "{text}"
        );
    }
}

#[test]
fn the_way_of_a_step() {
    let b = &mut Bench::new();
    b.tool(5, tool::RUN, |m| m.str(b"echo hi").str(b"/tmp").u32(20));
    let (call, tool, step, args) = b.call();
    assert_eq!((tool, step), (tool::RUN, 1));
    assert_eq!(
        args,
        Put::new(0, 0).str(b"echo hi").str(b"/tmp").u32(20).done()[8..]
    );
    assert!(call >= 3 * 65_536, "ids count from starts x 65,536 on");
    b.now += 1_234_000_000;
    b.done(call, 3, 0, "hi\n");
    let (what, asked, fields) = b.asked();
    assert_eq!(what, history::SAVE);
    // World 0, why 1 = the end of a step, step 1, no note, and one record: STEP
    // with the step, the world, the tool, its arguments, `exit`, and `out_len`.
    let step = body().u32(1).u8(0).u8(tool::RUN).str(&args).u32(3).u64(3);
    let wanted = Put::new(0, 0).u8(0).u8(1).u32(1).str(b"").u16(1);
    let wanted = wanted.u16(rec::STEP).str(&step.done()).done();
    assert_eq!(fields, wanted[8..]);
    assert_eq!(b.replies(), []); // nobody hears of a result before its moment is kept
    b.saved(asked, 58);
    assert_eq!(b.reply(), (5, 1, 58, "exit 3, 1.2 s, 3 bytes\nhi\n".into()));
}

#[test]
fn a_command_that_runs_on_becomes_a_job() {
    let b = &mut Bench::new();
    b.run(1, "sleep 99", 2);
    let call = b.call().0;
    b.now += 2 * SECOND;
    b.done(call, 0, 1, "so far\n");
    let asked = b.asked().1;
    b.saved(asked, 1);
    let text = b.reply().3;
    assert!(
        text.starts_with("still running after 2.0 s as job 1, 7 bytes so far"),
        "{text}"
    );
    b.tool(2, tool::STATUS, |m| m);
    assert!(b.reply().3.contains("Still running here: job 1.\n"));

    b.tool(3, tool::JOB, |m| m.u32(1).u32(5).u8(1));
    let (call, tool, step, _) = b.call();
    assert_eq!((tool, step), (tool::JOB, 2));
    b.done(call, 137, 0, "end\n");
    let asked = b.asked().1;
    b.saved(asked, 2);
    assert_eq!(b.reply().3, "job 1 stop: exit 137, 4 bytes\nend\n");
    b.tool(4, tool::STATUS, |m| m);
    assert!(b.reply().3.contains("No job runs here.\n"));
}

#[test]
fn files() {
    let b = &mut Bench::new();
    b.tool(1, tool::READ, |m| m.str(b"/a").u64(5).u32(8_000));
    let (call, _, _, args) = b.call();
    // The answer has to fit into 8,000 bytes with its first and last line.
    assert_eq!(
        args,
        Put::new(0, 0).str(b"/a").u64(5).u32(7_700).done()[8..]
    );
    let m = Put::new(kind::DONE, call).u8(1).u32(0).u32(0).u64(20);
    b.world_says(m.str(b"six by").done());
    let asked = b.asked().1;
    b.saved(asked, 1);
    assert_eq!(
        b.reply().3,
        "6 bytes from byte 5, the file has 20. Read on with from 11\nsix by"
    );

    b.tool(2, tool::WRITE, |m| m.str(b"/a").u8(0).str(b"").str(b"text"));
    let call = b.call().0;
    let m = Put::new(kind::DONE, call)
        .u8(1)
        .u32(0)
        .u32(0)
        .u64(4)
        .str(b"");
    b.world_says(m.done());
    let asked = b.asked().1;
    b.saved(asked, 2);
    assert_eq!(b.reply().3, "written: /a has 4 bytes now");

    // The tool did not do its work: four lines.
    b.tool(3, tool::READ, |m| m.str(b"/no\nwhere").u64(0).u32(1));
    let call = b.call().0;
    let why = b"cannot read /no\nwhere: there is no such file or folder";
    let m = Put::new(kind::DONE, call)
        .u8(0)
        .u32(0)
        .u32(0)
        .u64(0)
        .str(why);
    b.world_says(m.done());
    let asked = b.asked().1;
    b.saved(asked, 3);
    let (id, ok, moment, text) = b.reply();
    assert_eq!((id, ok, moment), (3, 0, 3));
    assert_eq!(
        text,
        "failed: read /no where\nwhy: cannot read /no where: there is no such file or folder\n\
         changed: nothing\nnext: look at its folder with run, for example ls -la"
    );
}

#[test]
fn a_long_output_loses_its_middle_and_says_so() {
    let b = &mut Bench::new();
    b.run(1, "seq 1 99999", 60);
    let call = b.call().0;
    // As 8.8 says: the first 2,000 and the last 6,000 bytes.
    let text = [vec![b'a'; 2_000], vec![b'z'; 6_000]].concat();
    let m = Put::new(kind::DONE, call)
        .u8(1)
        .u32(0)
        .u32(0)
        .u64(488_889)
        .str(&text);
    b.world_says(m.done());
    let asked = b.asked().1;
    b.saved(asked, 1);
    let text = b.reply().3;
    assert!(
        text.starts_with("exit 0, 0.0 s, 488889 bytes\naaa"),
        "{text}"
    );
    assert!(text.ends_with("zzz"));
    assert!(text.contains("are left out here. All of it is in /var/pilot/out/1 ..."));
    assert!(text.len() > 7_800);
}

#[test]
fn one_step_at_a_time_and_sixteen_wait() {
    let b = &mut Bench::new();
    for id in 0..17 {
        b.run(id, &format!("echo {id}"), 60);
    }
    assert_eq!(b.replies(), []);
    b.run(17, "one too many", 60);
    let (id, ok, _, text) = b.reply();
    assert_eq!((id, ok), (17, 0));
    assert!(text.contains("why: 16 steps wait in line already"));
    // These three do not wait in the line.
    b.tool(18, tool::STATUS, |m| m);
    assert!(b.reply().3.contains("waiting in line: 16"));
    b.tool(19, tool::STEPS, |m| m.u32(0).u32(20));
    assert_eq!(
        b.reply().3,
        "-          moment 0     start\nstep 1     -            running        run echo 0"
    );
    for id in 0..17 {
        let (call, _, step, _) = b.call();
        assert_eq!(step, id + 1);
        b.done(call, 0, 0, "");
        let asked = b.asked().1;
        b.saved(asked, 100 + id);
        let reply = b.reply();
        assert_eq!((reply.0, reply.2), (id, 100 + id));
    }
    assert_eq!(b.take(W_WORLD), Vec::<Vec<u8>>::new());
}

#[test]
fn a_world_that_does_not_answer() {
    let b = &mut Bench::new();
    b.run(1, "true", 2);
    let call = b.call().0;
    b.run(2, "next", 60);
    b.pass(7 * SECOND - 1);
    assert_eq!(b.replies(), []);
    b.pass(1);
    let (id, ok, _, text) = b.reply();
    assert_eq!((id, ok), (1, 0));
    assert!(
        text.contains("no answer 5 s after the limit of 2 s"),
        "{text}"
    );
    assert!(text.contains("back to moment 0 with back"), "{text}");
    // The next one goes out, and the late answer answers nothing.
    let (next, ..) = b.call();
    b.done(call, 0, 0, "late\n");
    assert_eq!((b.replies(), b.take(W_HISTORY)), (vec![], vec![]));
    // The record has the step too, so its number is not used again.
    let args = Put::new(0, 0).str(b"true").str(b"").u32(2).done();
    let step = body().u32(1).u8(0).u8(tool::RUN).str(&args[8..]);
    let step = step.u32(rec::EXIT_NO_ANSWER as u32).u64(0).done();
    assert_eq!(b.logs, [(0, rec::STEP, step)]);
    b.done(next, 0, 0, "");
    assert_eq!(b.asked().0, history::SAVE);
}

/// What the timer saves while a world hangs holds a world that hangs. So the
/// error names the moment of the last step that has ended.
#[test]
fn a_world_that_hangs_goes_back_to_where_it_answered() {
    let b = &mut Bench::new();
    b.whole_step(1, "true", 1);
    b.run(2, "true", 2);
    b.call();
    b.saved(0, 2);
    b.pass(7 * SECOND);
    let (id, ok, _, text) = b.reply();
    assert_eq!((id, ok), (2, 0));
    assert!(text.contains("back to moment 1 with back"), "{text}");
}

#[test]
fn no_time_counts_while_the_pc_is_stopped() {
    let b = &mut Bench::new();
    b.run(1, "sleep 3", 4);
    let call = b.call().0;
    b.pass(SECOND);
    b.on(In::Gate {
        open: false,
        stops: 1,
    });
    assert_eq!(b.door.wake_at(), NO_LIMIT);
    b.pass(3_600 * SECOND);
    b.on(In::Time);
    assert_eq!(b.replies(), []);
    b.on(In::Gate {
        open: true,
        stops: 1,
    });
    b.pass(7 * SECOND);
    assert_eq!(b.replies(), []);
    b.done(call, 0, 0, "");
    let asked = b.asked().1;
    b.saved(asked, 1);
    assert_eq!(
        b.reply().3,
        "exit 0, 8.0 s, 0 bytes. The owner stopped the PC for 3600.0 s meanwhile"
    );
}

#[test]
fn back_ends_the_step_that_runs_and_those_in_line() {
    let b = &mut Bench::new();
    b.whole_step(1, "one", 1);
    b.whole_step(2, "two", 2);
    b.whole_step(3, "three", 3);
    b.run(4, "runs", 60);
    let call = b.call().0;
    b.run(5, "waits", 60);
    b.back(6, 1);
    let (what, asked, fields) = b.asked();
    assert_eq!(what, history::BACK);
    assert_eq!(
        fields,
        Put::new(0, 0).u8(0).u32(1).u8(1).str(b"because").done()[8..]
    );
    b.run(7, "after", 60); // came after `back`: it is meant for the world after it
    b.done(call, 0, 0, "too late");
    assert_eq!(b.replies(), []);
    b.backed(asked, 1, 4);
    let replies = b.replies();
    assert_eq!(
        replies.iter().map(|r| (r.0, r.1, r.2)).collect::<Vec<_>>(),
        [(4, 0, 1), (5, 0, 1)]
    );
    assert!(
        replies[0]
            .3
            .contains("back put the whole world back to moment 1 while this step ran")
    );
    assert!(
        replies[1]
            .3
            .contains("changed: nothing. It was not started")
    );
    assert_eq!(b.take(W_WORLD), Vec::<Vec<u8>>::new()); // no CALL before HELLO
    b.hello(&[1]);
    let (id, ok, moment, text) = b.reply();
    assert_eq!((id, ok, moment), (6, 1, 1));
    assert_eq!(
        text,
        "You are at moment 1 (end of step 1). The state before is kept as moment 4.\n\
         Undone inside the world: step 2, 3.\nStill running here: job 1.\nYour note: because"
    );
    // Going back is no news for the agent that did it, and the next step runs.
    assert_eq!(b.call().2, 5);
}

/// Two put-backs, and which steps they undo: a branch of the tree of moments.
#[test]
fn what_is_undone_follows_the_tree() {
    let b = &mut Bench::new();
    for moment in 1..=5 {
        b.whole_step(moment, "x", moment);
    }
    b.back(20, 2);
    let asked = b.asked().1;
    b.backed(asked, 2, 6);
    b.hello(&[]);
    assert!(
        b.reply()
            .3
            .contains("Undone inside the world: step 3 to 5.")
    );
    b.whole_step(21, "y", 7);
    b.back(22, 5);
    let asked = b.asked().1;
    b.backed(asked, 5, 8);
    b.hello(&[]);
    let text = b.reply().3;
    assert!(text.starts_with("You are at moment 5 (end of step 5)."));
    assert!(text.contains("Undone inside the world: step 6."), "{text}");
}

#[test]
fn a_moment_that_is_gone() {
    let b = &mut Bench::new();
    b.run(1, "runs", 60);
    let call = b.call().0;
    b.run(2, "waits", 60);
    b.back(3, 17);
    let asked = b.asked().1;
    let m = Put::new(history::FAILED, asked).u8(4).u16(2).u32(0).u32(18);
    b.history_says(m.str(b"moment 17 is gone").done());
    let (id, ok, _, text) = b.reply();
    assert_eq!((id, ok), (3, 0));
    assert!(
        text.contains("why: moment 17 is gone\nchanged: nothing"),
        "{text}"
    );
    assert!(
        text.ends_with("the moments that are there: 0, 18"),
        "{text}"
    );
    // The step that runs, and the one in line, never noticed.
    b.done(call, 0, 0, "");
    let asked = b.asked().1;
    b.saved(asked, 19);
    assert_eq!(b.reply().0, 1);
    assert_eq!(b.call().2, 2);
}

#[test]
fn a_broken_world_goes_back_by_itself() {
    let b = &mut Bench::new();
    b.whole_step(1, "fine", 1);
    b.run(2, "wreck it", 60);
    b.call();
    b.run(3, "waits", 60);
    b.breaks();
    b.breaks(); // the program says it at every look
    let (what, asked, fields) = b.asked();
    assert_eq!(what, history::BACK);
    let wanted = Put::new(0, 0).u8(0).u32(1).u8(3).str(b"the world broke");
    assert_eq!(fields, wanted.done()[8..]); // by 3, the floor
    assert_eq!(b.replies(), []);
    b.backed(asked, 1, 2);
    let replies = b.replies();
    assert_eq!(replies.len(), 2);
    assert_eq!(replies[0].0, 2);
    assert!(
        replies[0]
            .3
            .contains("the world broke (exception 14 at 0x40100000")
    );
    assert!(
        replies[0]
            .3
            .contains("changed: the world is at moment 1 again")
    );
    assert_eq!(replies[1].0, 3);
    b.hello(&[]);
    // The error was the news. The next run works.
    let next = b.whole_step(4, "again", 3);
    assert_eq!((next.1, next.2), (1, 3));
    b.tool(5, tool::STEPS, |m| m.u32(0).u32(50));
    let steps = b.reply().3;
    assert!(
        steps.contains("step 2     -            undone         run wreck it"),
        "{steps}"
    );
    assert!(
        steps.contains("-          -            broke          exception 14 at 0x40100000, address 0x10\n-          moment 1     put back       (before: moment 2) the world broke"),
        "{steps}"
    );
}

#[test]
fn after_three_breaks_the_world_stays_stopped() {
    let b = &mut Bench::new();
    b.whole_step(1, "fine", 1);
    b.whole_step(2, "leaves a bomb", 2);
    for _ in 0..2 {
        b.breaks();
        let asked = b.asked().1;
        b.backed(asked, 2, 7);
        b.hello(&[2]);
    }
    b.run(3, "nobody told it yet", 60);
    assert!(b.reply().3.contains("while no step ran"));
    b.run(4, "goes out", 60);
    b.call();
    b.breaks();
    let (what, _, fields) = b.asked();
    assert_eq!((what, &fields[..]), (history::HOLD, &[0u8, 1][..]));
    let text = b.reply().3;
    assert!(text.contains("it stays stopped"), "{text}");
    // It is still Broken, and the program says so at every look.
    for _ in 0..5 {
        b.breaks();
    }
    assert_eq!(b.take(W_HISTORY), Vec::<Vec<u8>>::new());
    b.tool(9, tool::STEPS, |m| m.u32(0).u32(50));
    assert_eq!(b.reply().3.matches("it stays stopped").count(), 1);
    b.run(5, "refused", 60);
    assert!(b.reply().3.contains("changed: nothing. It was not started"));
    let strip = b.take(W_SCREEN).pop().unwrap();
    let strip = String::from_utf8_lossy(&strip).into_owned();
    assert!(strip.contains("WORLD 0 BROKE 3 TIMES: IT STAYS STOPPED"));

    b.back(6, 1);
    b.breaks(); // history has not done it yet
    let (what, id, _) = b.asked();
    assert_eq!(what, history::BACK);
    b.backed(id, 1, 8);
    let (what, _, fields) = b.asked();
    assert_eq!((what, &fields[..]), (history::HOLD, &[0u8, 0][..])); // on 0: it may run again
    b.hello(&[]);
    assert_eq!(b.reply().1, 1);
    assert_eq!(b.whole_step(7, "works", 9).1, 1);
}

#[test]
fn a_finished_step_counts_the_breaks_from_the_start() {
    let b = &mut Bench::new();
    for round in 0..10 {
        b.run(round, "wreck it", 60);
        b.call();
        b.breaks();
        let (what, asked, _) = b.asked();
        assert_eq!(what, history::BACK);
        b.backed(asked, round, 100 + round);
        b.hello(&[]);
        b.replies();
        b.whole_step(50 + round, "fine", round + 1);
    }
}

/// It broke after the DONE, before history saved it: that moment may be broken.
#[test]
fn a_break_while_the_moment_is_being_saved() {
    let b = &mut Bench::new();
    b.whole_step(1, "fine", 1);
    b.run(2, "cunning", 60);
    let call = b.call().0;
    b.done(call, 0, 0, "ok\n");
    let asked = b.asked().1;
    b.breaks();
    b.saved(asked, 2);
    let (id, ok, _, text) = b.reply();
    assert_eq!((id, ok), (2, 0));
    assert!(
        text.contains("goes back to moment 1, before this step"),
        "{text}"
    );
    let (what, _, fields) = b.asked();
    assert_eq!(
        (what, &fields[..6]),
        (history::BACK, &[0u8, 1, 0, 0, 0, 3][..])
    );
}

/// Whoever chooses the length of a text cannot make an answer get lost.
#[test]
fn long_notes_commands_and_lists_still_give_an_answer() {
    let b = &mut Bench::new();
    let long = "x".repeat(60_000);
    b.run(1, &long, 60);
    b.call();
    b.tool(2, tool::STATUS, |m| m);
    assert!(b.reply().3.contains("xxx...\nwaiting in line: 0"));
    for id in 3..9 {
        b.tool(id, tool::BACK, |m| m.u32(0).str(long.as_bytes()));
    }
    // One is on its way, four wait, one is too many.
    let (id, ok, _, text) = b.reply();
    assert_eq!((id, ok), (8, 0));
    assert!(text.contains("why: 4 calls of back wait already"));
    for id in 3..8 {
        let asked = b.asked().1;
        b.backed(asked, 0, id);
        // The step that ran, and each `back` whose place the next one takes.
        let answered: Vec<u32> = b.replies().iter().map(|reply| reply.0).collect();
        let mut wanted = if id == 3 { vec![1] } else { vec![] };
        if id < 7 {
            wanted.push(id);
        }
        assert_eq!(answered, wanted);
    }
    let jobs: Vec<u32> = (0..20_000).map(|n| 2 * n + 1).collect();
    b.hello(&jobs);
    let text = b.reply().3;
    assert!(text.contains("\nYour note: xxx") && text.contains("job 1, 3, 5, 7, "));
}

/// Section 11: "on HELLO the door ends all open exchanges of that world".
#[test]
fn a_hello_in_the_middle_of_a_step_ends_it() {
    let b = &mut Bench::new();
    b.run(1, "x", 60);
    let call = b.call().0;
    b.run(2, "y", 60);
    b.hello(&[]);
    assert_eq!((b.reply().0, b.call().2), (1, 2));
    b.done(call, 0, 0, "late");
    assert_eq!(b.take(W_HISTORY), Vec::<Vec<u8>>::new());
}

#[test]
fn a_world_that_says_nothing_after_a_put_back() {
    let b = &mut Bench::new();
    b.back(1, 0);
    let asked = b.asked().1;
    b.backed(asked, 0, u32::MAX);
    b.run(2, "waits", 60);
    b.pass(5 * SECOND);
    let text = b.reply().3;
    assert!(
        text.contains("nothing had changed since moment 0, or"),
        "{text}"
    );
    let jobs = "The world has not said yet which jobs still run in it.\nYour note: because";
    assert!(text.ends_with(jobs), "{text}");
    b.pass(9 * SECOND);
    assert_eq!(b.replies(), []);
    b.pass(SECOND);
    let (id, ok, _, text) = b.reply();
    assert_eq!((id, ok), (2, 0));
    assert!(
        text.contains("says nothing since it was put back"),
        "{text}"
    );
}

#[test]
fn the_screen_gets_the_strip_and_the_steps() {
    let b = &mut Bench::new();
    b.take(W_SCREEN);
    b.whole_step(1, "echo \x1b[2J", 1);
    let strips = b.take(W_SCREEN);
    assert!(!strips.is_empty()); // no PAGE before the screen has asked
    let strip = strips.last().unwrap();
    let (what, _, mut get) = Get::open(strip).unwrap();
    assert_eq!(what, screen::STRIP);
    assert_eq!((get.u64(), get.u8()), (Some(3), Some(0))); // starts, older
    assert_eq!((get.u64(), get.raw(8)), (Some(0), Some(&[0u8; 8][..]))); // `logged` gives no code
    assert_eq!((get.u16(), get.u16()), (Some(0), Some(1))); // nothing waits; one world
    let world = (get.u8(), get.u32(), get.u32(), get.u64());
    assert_eq!(world, (Some(2), Some(1), Some(1), Some(SINCE_1970 + b.now)));

    let show = Put::new(screen::SHOW, 0).u8(1).u32(0).u8(0).u32(0).done();
    b.on(In::Msg {
        wire: W_SCREEN,
        m: &show,
    });
    let page = b.one(W_SCREEN);
    let (what, _, mut get) = Get::open(&page).unwrap();
    assert_eq!(what, screen::PAGE);
    // View 1, from line 0 on, 2 lines in all, 2 lines here: world 0, moment 1, the text.
    let head = (get.u8(), get.u32(), get.u32(), get.u16());
    assert_eq!(head, (Some(1), Some(0), Some(2), Some(2)));
    assert_eq!((get.u8(), get.u32()), (Some(0), Some(1)));
    // The bytes of the command stay as they are: the screen shows what cannot be seen.
    let line = get.str(999).unwrap();
    assert_eq!(
        line,
        b"step 1     moment 1     exit 0         run echo \x1b[2J"
    );

    // From now on every change comes by itself: first that it runs, then how it ended.
    b.whole_step(2, "two", 2);
    let kinds: Vec<u16> = b
        .take(W_SCREEN)
        .iter()
        .map(|m| Get::open(m).unwrap().0)
        .collect();
    assert_eq!(
        kinds.iter().filter(|what| **what == screen::PAGE).count(),
        2
    );
}

#[test]
fn a_world_that_this_pc_does_not_have() {
    let b = &mut Bench::new();
    let m = Put::new(port::TOOL, 1).u8(1).u8(tool::STATUS).done();
    b.on(In::Msg {
        wire: W_PORT,
        m: &m,
    });
    assert!(b.reply().3.contains("why: this PC has no world 1"));
}

/// The text of the last STRIP: its last field, for warnings.
fn alert(b: &mut Bench) -> String {
    let strip = b.take(W_SCREEN).pop().expect("no STRIP");
    let (what, _, mut get) = Get::open(&strip).unwrap();
    assert_eq!(what, screen::STRIP);
    get.raw(8 + 1 + 8 + 8 + 2).unwrap();
    let worlds = get.u16().unwrap() as usize;
    get.raw(worlds * (1 + 4 + 4 + 8)).unwrap();
    assert_eq!(get.str(99), Some(&b""[..])); // the totals
    let text = String::from_utf8(get.str(99).unwrap().to_vec()).unwrap();
    assert!(text.len() < 48, "it does not fit into its field: {text}");
    text
}

/// 10.4: "the gate opens | GO". And STOP is recorded afterwards.
#[test]
fn the_gate_opens_only_when_go_is_on_the_disk() {
    let b = &mut Bench::after(first_records());
    let want = |stops| Put::new(screen::WANTGO, 0).u32(stops);
    let gook = |stops| Put::new(screen::GOOK, 0).u32(stops).done();
    let shut = |stops| In::Gate { open: false, stops };
    let go = (WHO_FLOOR, rec::GO, vec![]);
    let stop = (WHO_FLOOR, rec::STOP, vec![rec::STOP_F12]);
    b.take(W_SCREEN);
    b.says(W_SCREEN, want(0));
    b.says(W_SCREEN, want(0)); // G once more, before history has answered
    assert_eq!(b.logs, std::slice::from_ref(&go));
    assert_eq!(b.take(W_SCREEN), Vec::<Vec<u8>>::new());
    // F12 before GO is on the disk: the record gets a STOP, and the gate stays closed.
    b.on(shut(1));
    assert_eq!(b.logs, [go.clone(), stop.clone()]);
    b.last_log -= 1;
    b.logged();
    assert!(!b.take(W_SCREEN).contains(&gook(0)));
    // F12 after GOOK, before the screen has called GO.
    b.logs.clear();
    b.says(W_SCREEN, want(0)); // a G from before that F12
    assert_eq!(b.logs, []);
    b.says(W_SCREEN, want(1));
    b.logged();
    assert_eq!(b.take(W_SCREEN).pop(), Some(gook(1)));
    b.on(shut(2));
    b.on(shut(3)); // F12 again: nothing new
    assert_eq!(b.logs, [go.clone(), stop.clone()]);
    // And now it runs, and stops.
    b.logs.clear();
    b.go(3);
    b.says(W_SCREEN, want(3));
    assert_eq!(b.logs, []);
    b.on(shut(4));
    assert_eq!(b.logs, [stop]);
}

#[test]
fn without_room_for_go_the_gate_stays_closed() {
    let b = &mut Bench::after(first_records());
    b.says(W_SCREEN, Put::new(screen::WANTGO, 0).u32(0));
    let m = Put::new(history::FAILED, b.last_log).u8(2).u16(0);
    b.history_says(m.str(b"THE RECORD IS FULL").done());
    assert_eq!(alert(b), "THE RECORD IS FULL");
}

#[test]
fn the_record_code_and_how_full_it_is() {
    // Right after a start, before anything is written.
    let b = &mut Bench::after(first_records());
    assert_eq!(b.one(W_SCREEN)[17..33], *b"\x04\0\0\0\0\0\0\0at-start");
    let b = &mut Bench::new();
    let full = |full: [u8; 3]| {
        let m = Put::new(history::SAVED, 0).u8(0).u32(1).u64(5).u32(9);
        m.u64(77).raw(b"abcdefgh").raw(&full).done()
    };
    b.history_says(full([69, 100, 0]));
    assert_eq!(alert(b), "WORLD 1 HAS USED 100% OF ITS RECORD");
    b.history_says(full([70, 0, 0]));
    assert_eq!(alert(b), "WORLD 0 HAS USED 70% OF ITS RECORD");
    b.history_says(full([99, 100, 71]));
    assert_eq!(alert(b), "THE LAST PART OF THE RECORD IS 71% FULL");
    b.history_says(full([0, 0, 0]));
    let strip = b.one(W_SCREEN);
    assert_eq!(strip[17..33], *b"\x4d\0\0\0\0\0\0\0abcdefgh");
    b.tool(1, tool::STATUS, |m| m);
    let reply = b.one(W_PORT);
    assert_eq!(reply[13..29], *b"\x4d\0\0\0\0\0\0\0abcdefgh");
}

/// 9.3: the timer of history saves too, and a break then goes back to that moment.
#[test]
fn a_timer_save_is_the_new_present_moment() {
    let b = &mut Bench::new();
    b.whole_step(1, "one", 1);
    b.run(2, "long", 60);
    let call = b.call().0;
    b.saved(0, 2);
    b.tool(3, tool::STATUS, |m| m);
    let status = b.reply().3;
    assert!(status.contains("\nmoment 2, saved 0 s ago; newest step 2\nrunning now: step 2"));
    b.breaks();
    let (what, asked, fields) = b.asked();
    assert_eq!(
        (what, &fields[..5]),
        (history::BACK, &[0u8, 2, 0, 0, 0][..])
    );
    b.backed(asked, 2, 3);
    let text = b.reply().3;
    assert!(text.contains("If this step ran at that moment already, it goes on there as a job"));
    b.hello(&[2]);
    b.done(call, 0, 0, "late");
    // To the moment before, and from there to the one of the timer.
    b.back(4, 1);
    let asked = b.asked().1;
    b.backed(asked, 1, 4);
    b.hello(&[]);
    assert!(
        b.reply().3.contains("\nNo step is undone."),
        "step 2 never ended"
    );
    b.back(5, 2);
    let asked = b.asked().1;
    b.backed(asked, 2, u32::MAX);
    b.hello(&[2]);
    assert!(
        b.reply()
            .3
            .starts_with("You are at moment 2 (saved while it ran). ")
    );
    b.back(6, 4);
    let asked = b.asked().1;
    b.backed(asked, 4, u32::MAX);
    b.hello(&[]);
    assert!(
        b.reply()
            .3
            .starts_with("You are at moment 4 (kept before a put-back). ")
    );
}

/// 9.6: "at 100% it stops for good".
#[test]
fn a_world_without_room_in_the_record_stops() {
    let b = &mut Bench::new();
    b.whole_step(1, "one", 1);
    b.run(2, "runs", 60);
    b.call();
    b.run(3, "waits", 60);
    b.history_says(Put::new(history::HELD, 0).u8(0).done());
    let replies = b.replies();
    assert_eq!(
        replies.iter().map(|r| (r.0, r.1)).collect::<Vec<_>>(),
        [(2, 0), (3, 0)]
    );
    assert!(
        replies[0]
            .3
            .contains("why: world 0 has used up its part of the record")
    );
    assert!(
        replies[1]
            .3
            .contains("changed: nothing. It was not started")
    );
    assert_eq!(alert(b), "WORLD 0 IS STOPPED: ITS RECORD IS FULL");
    b.run(4, "refused", 60);
    assert_eq!(b.reply().1, 0);

    // The same when the save after a step finds no room.
    let b = &mut Bench::new();
    b.run(1, "one", 60);
    let call = b.call().0;
    b.done(call, 0, 0, "ok");
    let asked = b.asked().1;
    let m = Put::new(history::FAILED, asked).u8(2).u16(0);
    b.history_says(
        m.str(b"the part of world 0 in the record is used up")
            .done(),
    );
    let text = b.reply().3;
    assert!(
        text.contains("no moment could be kept after it: the part of world 0"),
        "{text}"
    );
    assert_eq!(alert(b), "WORLD 0 IS STOPPED: ITS RECORD IS FULL");
    b.tool(2, tool::STEPS, |m| m.u32(0).u32(9));
    assert!(
        b.reply()
            .3
            .contains("step 1     -            not kept       run one")
    );

    // Going back finds no room either. Then no other moment would help.
    b.back(3, 0);
    let asked = b.asked().1;
    let m = Put::new(history::FAILED, asked).u8(2).u16(1).u32(0);
    b.history_says(
        m.str(b"the part of world 0 in the record is used up")
            .done(),
    );
    let text = b.reply().3;
    assert!(
        text.ends_with("changed: nothing\nnext: tell the owner"),
        "{text}"
    );
}

/// 9.3: "nothing runs until the next start".
#[test]
fn when_the_disk_fails_every_step_ends() {
    let b = &mut Bench::new();
    b.run(1, "runs", 60);
    b.call();
    b.run(2, "waits", 60);
    let m = Put::new(history::FAILED, 0).u8(1).u16(0);
    b.history_says(m.str(b"THE DISK FAILED").done());
    assert_eq!(b.replies().len(), 2);
    assert_eq!(alert(b), "THE DISK FAILED");
    b.run(3, "refused", 60);
    let text = b.reply().3;
    assert!(
        text.contains("why: nothing runs any more: THE DISK FAILED"),
        "{text}"
    );
    b.tool(4, tool::STATUS, |m| m);
    assert!(
        b.reply()
            .3
            .starts_with("world 0: stopped. nothing runs any more")
    );
}

/// 10.7: a broken world whose moment is damaged can still go to another one.
#[test]
fn a_break_with_a_damaged_moment() {
    let b = &mut Bench::new();
    b.whole_step(1, "one", 1);
    b.run(2, "wreck it", 60);
    b.call();
    b.breaks();
    let asked = b.asked().1;
    let m = Put::new(history::FAILED, asked).u8(3).u16(1).u32(0);
    b.history_says(m.str(b"moment 1 is damaged on the disk").done());
    let text = b.reply().3;
    assert!(text.contains("its last good moment is damaged"), "{text}");
    assert_eq!(alert(b), "WORLD 0 IS STOPPED: IT CANNOT GO BACK");
    b.breaks(); // it still is
    b.back(3, 0);
    let asked = b.asked().1;
    b.backed(asked, 0, 2);
    assert_eq!(b.asked().0, history::HOLD);
    b.hello(&[]);
    assert_eq!((b.reply().1, b.whole_step(4, "again", 3).1), (1, 1));
}

#[test]
fn what_the_start_says_about_the_disk() {
    // A world without a BACK by 4: history could not load any of its moments.
    let mut records = first_records();
    records.pop();
    let b = &mut Bench::after(records);
    assert_eq!(alert(b), "WORLD 0 IS DAMAGED");
    b.run(1, "x", 60);
    assert!(
        b.reply()
            .3
            .contains("why: world 0 is damaged on the disk: none of its moments")
    );

    // Moment 1 was damaged, and `older` is 1.
    let mut records = first_records();
    let moment = body().u8(0).u32(1).u32(0).u8(rec::WHY_TIMER).u32(0);
    let back = body().u8(0).u32(0).u32(u32::MAX).u8(rec::BY_START);
    records.extend([
        (rec::MOMENT, moment.done()),
        (rec::GO, vec![]),
        (rec::BOOT, body().u64(2).raw(&[0; 32]).u8(1).done()),
        (rec::BACK, back.str(b"").done()),
    ]);
    let b = &mut Bench::after(records);
    let strip = b.take(W_SCREEN).pop().unwrap();
    assert_eq!(strip[16], 1, "older");
    b.sent.insert(W_SCREEN, vec![strip]);
    assert_eq!(alert(b), "WORLD 0 IS AT 0: MOMENT 1 IS DAMAGED");
    // The GO of the last start was ended by the start, not by an F12 of this one.
    b.on(In::Gate {
        open: false,
        stops: 1,
    });
    assert_eq!(b.logs, []);
}

/// 10.7: three breaks count over a start too.
#[test]
fn a_world_that_broke_three_times_stays_stopped_after_a_start() {
    let broke = |times| {
        let m = body().u8(0).u32(14).u64(0).u64(0x10).u64(0x4010_0000);
        (rec::BROKE, m.u8(times).done())
    };
    let start = |starts| {
        let back = body().u8(0).u32(0).u32(u32::MAX).u8(rec::BY_START);
        let boot = body().u64(starts).raw(&[0; 32]).u8(0).done();
        [(rec::BOOT, boot), (rec::BACK, back.str(b"").done())]
    };
    let mut records = first_records();
    records.extend([broke(1), broke(2), broke(3)]);
    records.extend(start(2));
    let b = &mut Bench::after(records);
    let (what, _, fields) = b.asked();
    assert_eq!((what, &fields[..]), (history::HOLD, &[0u8, 1][..]));
    assert_eq!(alert(b), "WORLD 0 BROKE 3 TIMES: IT STAYS STOPPED");
    // Two breaks before the start, and one after it.
    let mut records = first_records();
    records.extend([broke(1), broke(2)]);
    records.extend(start(2));
    let b = &mut Bench::after(records);
    b.go(0);
    b.hello(&[]);
    b.breaks();
    assert_eq!(b.asked().0, history::HOLD);
}

/// The world chooses what it says. It cannot give the door any number it likes.
#[test]
fn a_hello_names_at_most_one_unknown_step() {
    let b = &mut Bench::new();
    let numbers = |b: &mut Bench| {
        b.tool(9, tool::STEPS, |m| m.u32(1).u32(99));
        let text = b.reply().3;
        let steps = text.lines().filter_map(|line| line.strip_prefix("step "));
        let steps = steps.map(|line| line.split_once(' ').unwrap().0.to_string());
        steps.collect::<Vec<_>>().join(" ")
    };
    b.whole_step(1, "one", 1);
    // Not after a put-back: such a HELLO names nothing new.
    b.hello(&[1, 2, 3, u32::MAX]);
    b.whole_step(2, "two", 2);
    assert_eq!((numbers(b).as_str(), b.logs.len()), ("1 2", 0));
    b.back(3, 0);
    let asked = b.asked().1;
    b.backed(asked, 0, u32::MAX);
    b.hello(&[2, 4, 5, u32::MAX]); // 3 would be the next one
    b.reply();
    assert_eq!((numbers(b).as_str(), b.logs.len()), ("1 2", 0));
    b.back(4, 0);
    let asked = b.asked().1;
    b.backed(asked, 0, u32::MAX);
    b.hello(&[3, 4, 5, u32::MAX]);
    b.hello(&[4]);
    b.reply();
    assert_eq!((numbers(b).as_str(), b.logs.len()), ("1 2 3", 1));
}

/// Small, fast, and the same numbers for the same seed (xorshift64*).
struct Random(u64);

impl Random {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() >> 8) as usize % n
    }
}

fn seed() -> u64 {
    let seed = std::env::var("SEED").map_or(1, |seed| seed.parse().unwrap());
    println!("SEED={seed}");
    seed * 2 + 1
}

/// Any bytes from anybody: the door never panics.
#[test]
fn random_messages_never_make_it_panic() {
    let random = &mut Random(seed());
    let kinds = [
        port::TOOL,
        kind::HELLO,
        kind::DONE,
        kind::ASK,
        kind::GONE,
        history::SAVED,
        history::BACKED,
        history::FAILED,
        history::HELD,
        history::LOGGED,
        screen::SHOW,
        screen::WANTGO,
    ];
    for _ in 0..200 {
        let b = &mut Bench::new();
        for _ in 0..200 {
            let what = kinds[random.below(kinds.len())];
            let mut m = Put::new(what, 3 * 65_536 + random.below(12) as u32);
            for _ in 0..random.below(8) {
                m = match random.below(5) {
                    0 => m.u8(random.below(12) as u8),
                    1 => m.u32(random.below(9) as u32),
                    2 => m.u64(random.next()),
                    3 => m.str(&vec![random.next() as u8; random.below(30)]),
                    _ => m.u8(0).u8(1 + random.below(7) as u8),
                };
            }
            let mut m = m.done();
            m.truncate(m.len() - random.below(3).min(m.len()));
            let wire = [W_PORT, W_WORLD, W_WORLD + 1, W_HISTORY, W_SCREEN][random.below(5)];
            match random.below(12) {
                0 => b.breaks(),
                1 => b.on(In::Gate {
                    open: random.below(2) == 0,
                    stops: random.below(3) as u32,
                }),
                2 => b.on(In::Fresh { wire: W_PORT }),
                3 => b.pass(random.next() % (20 * SECOND)),
                _ => b.on(In::Msg { wire, m: &m }),
            }
        }
        b.replies(); // each one is well formed
    }
}

/// A world that answers, hangs or breaks, a history that keeps what it is
/// told, an agent that asks for anything: every question gets exactly one answer.
#[test]
fn every_question_gets_one_answer() {
    let random = &mut Random(seed());
    for _ in 0..200 {
        let b = &mut Bench::new();
        let (mut newest, mut open, mut calls) = (0u32, Vec::new(), Vec::new());
        let (mut hangs, mut broken) = (false, false);
        for id in 0..80 {
            match random.below(10) {
                0..=4 => b.run(id, "x", 1 + random.below(9) as u32),
                5 => b.tool(id, tool::JOB, |m| m.u32(1).u32(0).u8(0)),
                6 => b.tool(id, tool::STATUS, |m| m),
                7 => b.tool(id, tool::STEPS, |m| m.u32(2).u32(9)),
                8 => b.back(id, random.below(newest as usize + 3) as u32),
                _ => b.tool(id, tool::READ, |m| m.str(b"/x").u64(0).u32(9)),
            }
            open.push(id);
            for _ in 0..random.below(5) {
                // History answers at once, with FAILED for a moment that it does not have.
                for m in b.take(W_HISTORY) {
                    let (what, asked, mut get) = Get::open(&m).unwrap();
                    match what {
                        history::SAVE => {
                            newest += 1;
                            b.saved(asked, newest);
                        }
                        history::BACK => {
                            let to = (get.u8(), get.u32()).1.unwrap();
                            if to > newest {
                                let m = Put::new(history::FAILED, asked).u8(4).u16(0);
                                b.history_says(m.str(b"no such moment").done());
                            } else {
                                newest += 1;
                                b.backed(asked, to, newest);
                                (broken, hangs) = (false, random.below(12) == 0);
                                calls.clear();
                                if !hangs {
                                    b.take(W_WORLD);
                                    b.hello(&[]);
                                }
                            }
                        }
                        _ => assert_eq!(what, history::HOLD),
                    }
                }
                for m in b.take(W_WORLD) {
                    let (what, call, _) = Get::open(&m).unwrap();
                    if what == kind::CALL {
                        calls.push(call);
                    }
                }
                match random.below(8) {
                    0 if !broken => (broken, hangs) = (true, false),
                    1 => hangs = true,
                    2..=5 if !broken && !hangs => {
                        for call in calls.drain(..) {
                            b.done(call, 0, 0, "ok\n");
                        }
                    }
                    _ => b.pass(random.next() % (4 * SECOND)),
                }
                if broken {
                    b.breaks();
                }
            }
            for (id, ..) in b.replies() {
                let at = open.iter().position(|open| *open == id);
                open.remove(at.expect("an answer that nobody waits for"));
            }
        }
        // Nothing more is asked, and history answers. Every limit runs out.
        for _ in 0..200 {
            for m in b.take(W_HISTORY) {
                let (what, asked, mut get) = Get::open(&m).unwrap();
                match what {
                    history::SAVE => {
                        newest += 1;
                        b.saved(asked, newest);
                    }
                    history::BACK => {
                        let to = (get.u8(), get.u32()).1.unwrap();
                        let m = Put::new(history::FAILED, asked).u8(4).u16(0);
                        match to > newest {
                            true => b.history_says(m.str(b"no such moment").done()),
                            false => b.backed(asked, to, u32::MAX),
                        }
                    }
                    _ => {}
                }
            }
            b.pass(16 * SECOND);
        }
        for (id, ..) in b.replies() {
            let at = open.iter().position(|open| *open == id);
            open.remove(at.expect("an answer that nobody waits for"));
        }
        assert_eq!(open, Vec::<u32>::new());
    }
}
