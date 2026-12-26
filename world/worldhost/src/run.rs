//! Runs one world from its first moment until the steps of the command line
//! are done: the loop that plays the kernel calls, WAIT with the door behind
//! it, and history (one moment taken and put back, if asked for).

use crate::asks::Place;
use crate::door::{Door, News, Step};
use crate::host::{Event, Moment, World};
use crate::msg::Get;
use crate::report::{Report, Value, num, text};
use crate::sys::{self, Res};
use crate::tree;
use abi::{NO, NO_LIMIT, PUTBACK, UNTIL};
use std::io::Write;
use std::os::unix::net::UnixDatagram;
use std::path::PathBuf;
use std::time::{Duration, Instant};

pub struct Options {
    /// The folder with the first files of the world.
    pub seed: PathBuf,
    /// The world kernel file, built for the bare target.
    pub worldsys: PathBuf,
    /// Size of the world in MB.
    pub mb: u32,
    pub steps: Vec<Step>,
    /// The places that the world hears of, with their test servers.
    pub places: Vec<Place>,
    /// Take a moment before step N starts, and put the world back to it when step M has ended.
    pub moment_step: Option<u32>,
    pub back_step: Option<u32>,
    /// Take a moment before kernel call number N.
    pub moment_at: Option<u64>,
    /// Take a moment this many ms after the world took its first CALL.
    pub moment_ms: Option<u64>,
    /// Put the world back this many kernel calls after the moment.
    pub back_after: Option<u64>,
    /// Put the world back this many ms after the moment.
    pub back_ms: Option<u64>,
    /// At the put-back, move the kernel's clock by this many ms.
    pub jump_ms: i64,
    /// At the put-back, give the world this wire (3 or 4) in `WorldInfo`.
    pub back_wire: Option<u32>,
    /// The test feature `shake_spaces`: empty all spaces at every tenth return from ENTER.
    pub shake: bool,
    /// Give up after this many seconds.
    pub limit_s: u64,
    pub report: Option<PathBuf>,
    /// Show the world kernel's log on stderr.
    pub log: bool,
    /// How much the world kernel logs: 0 = little, 1 = every Linux call, 2 = more.
    pub log_level: u32,
    /// Print every kernel call on stderr.
    pub trace: bool,
}

// What worldhost ends with. 0 to 239: the exit code of the last command.
pub const EXIT_STEP_FAILED: i32 = 240; // the world answered a step with "not ok"
pub const EXIT_BROKEN: i32 = 250; // the world kernel had an exception: the world is Broken
pub const EXIT_NO_ANSWER: i32 = 251; // the world did not answer, or a time limit ran out
pub const EXIT_OWN_FAULT: i32 = 252; // worldhost itself could not go on
pub const EXIT_USAGE: i32 = 253;

enum Flow {
    Go,
    /// The step is done and the put-back that was asked for is still to come: do it now.
    Back,
    End,
}

enum WaitEnd {
    Bits(u64),
    PutBack,
    End,
}

struct Driver<'a> {
    o: &'a Options,
    /// The mark that this worldhost has a processor of the host for itself.
    _processor: Option<UnixDatagram>,
    world: World,
    door: Door,
    report: Report,
    moment: Option<Moment>,
    moment_calls: u64,
    moment_time: Instant,
    back_done: bool,
    /// When the world took its first CALL from the wire.
    first_taken: Option<Instant>,
    started: Instant,
    give_up: Instant,
    last_poll: Instant,
    exit: i32,
    failed: Option<(i32, String)>,
    log_line: Vec<u8>,
    /// How many child processes the report knows of.
    children_told: usize,
}

/// Runs the world. Gives the exit code of worldhost.
pub fn run(o: &Options) -> i32 {
    let mut driver = match Driver::new(o) {
        Ok(driver) => driver,
        Err(e) => {
            eprintln!("worldhost: {e}");
            return EXIT_OWN_FAULT;
        }
    };
    if let Err(e) = driver.main_loop() {
        driver.failed = Some((EXIT_OWN_FAULT, e));
    }
    driver.end()
}

impl<'a> Driver<'a> {
    fn new(o: &'a Options) -> Res<Driver<'a>> {
        let worldsys = std::fs::read(&o.worldsys).map_err(|e| {
            format!(
                "cannot read the world kernel file {}: {e}",
                o.worldsys.display()
            )
        })?;
        let files = tree::read_folder(&o.seed)
            .map_err(|e| format!("cannot read the seed folder {}: {e}", o.seed.display()))?;
        let pages = o.mb.checked_mul(256).ok_or("the world is too big")?;
        let processor = sys::take_processor();
        sys::start_tick()?;
        let mut report = Report::new(o.report.as_deref())?;
        let mut world = World::new(pages, abi::W_WORLD, b"world 0", &worldsys, &files)?;
        world.trace = o.trace;
        world.shake = o.shake;
        world.set_log_level(o.log_level);
        report.add(
            "start",
            &[
                ("pid", num(std::process::id())),
                ("world_kernel_pid", num(world.world_kernel_pid())),
                ("pages", num(pages)),
                ("seed_entries", num(files.len() as u64)),
                ("free_page", num(world.plan.free_page)),
            ],
        );
        let mut door = Door::new(o.steps.clone());
        door.asks.places = o.places.clone();
        let now = Instant::now();
        Ok(Driver {
            o,
            _processor: processor,
            world,
            door,
            report,
            moment: None,
            moment_calls: 0,
            moment_time: now,
            back_done: false,
            first_taken: None,
            started: now,
            give_up: now + Duration::from_secs(o.limit_s),
            last_poll: now,
            exit: 0,
            failed: None,
            log_line: Vec::new(),
            children_told: 0,
        })
    }

    fn seconds(&self) -> Value {
        Value::Real(self.started.elapsed().as_secs_f64())
    }

    fn fail(&mut self, code: i32, why: impl Into<String>) {
        if self.failed.is_none() {
            self.failed = Some((code, why.into()));
        }
    }

    fn has_triggers(&self) -> bool {
        self.o.moment_at.is_some() || self.o.moment_ms.is_some()
    }

    fn wants_moment(&self) -> bool {
        if self.moment.is_some() || self.back_done {
            return false;
        }
        let by_call = self.o.moment_at.is_some_and(|n| self.world.calls >= n);
        let by_time = self.o.moment_ms.is_some_and(|ms| {
            self.first_taken
                .is_some_and(|t| Instant::now() >= t + Duration::from_millis(ms))
        });
        by_call || by_time || (self.is_before_moment_step() && self.door.is_idle())
    }

    /// The next step is the one before which a moment is to be taken.
    fn is_before_moment_step(&self) -> bool {
        self.moment.is_none() && !self.back_done && self.o.moment_step == Some(self.door.step + 1)
    }

    fn wants_back(&self) -> bool {
        if self.moment.is_none() || self.back_done {
            return false;
        }
        let by_call = self
            .o
            .back_after
            .is_some_and(|n| self.world.calls >= self.moment_calls + n);
        let by_time = self
            .o
            .back_ms
            .is_some_and(|ms| Instant::now() >= self.moment_time + Duration::from_millis(ms));
        by_call || by_time
    }

    /// The next time at which a moment or a put-back is due by the clock.
    fn trigger_time(&self) -> Option<Instant> {
        if self.back_done {
            None
        } else if self.moment.is_some() {
            self.o
                .back_ms
                .map(|ms| self.moment_time + Duration::from_millis(ms))
        } else {
            self.o
                .moment_ms
                .and_then(|ms| self.first_taken.map(|t| t + Duration::from_millis(ms)))
        }
    }

    fn take_moment(&mut self) -> Res<()> {
        self.moment = Some(self.world.take(1)?);
        self.moment_calls = self.world.calls;
        self.moment_time = Instant::now();
        self.report.add(
            "moment",
            &[
                ("calls", num(self.world.calls)),
                ("t", self.seconds()),
                ("kernel_time", num(self.world.now())),
            ],
        );
        Ok(())
    }

    fn back(&mut self) -> Res<()> {
        self.show_log();
        let moment = self.moment.as_ref().ok_or("no moment to go back to")?;
        let (changed, written) = self.world.changed_since(moment);
        self.world.put(
            Some(&moment.memory),
            &moment.regs,
            moment.number,
            self.o.jump_ms * 1_000_000,
        )?;
        if let Some(wire) = self.o.back_wire {
            self.world.set_wire(wire);
        }
        let open = self.door.put_back();
        self.back_done = true;
        self.door.hold = false;
        self.report.add(
            "back",
            &[
                ("calls", num(self.world.calls)),
                ("t", self.seconds()),
                ("epoch", num(self.world.epoch)),
                ("open_step", num(open.unwrap_or(0))),
                ("changed_pages", num(changed as u64)),
                ("pages_to_write", num(written as u64)),
                ("kernel_time", num(self.world.now())),
            ],
        );
        if self.o.log {
            eprintln!(
                "worldhost: the world was put back to its moment (epoch {})",
                self.world.epoch
            );
        }
        Ok(())
    }

    /// The world took a message from the wire. Notes when it takes a CALL.
    fn taken(&mut self, m: &[u8]) {
        let Some((kind, id, _)) = Get::open(m) else {
            return;
        };
        if kind == abi::kinds::world::CALL && self.door.open_call() == Some(id) {
            self.first_taken.get_or_insert_with(Instant::now);
            self.report.add(
                "taken",
                &[
                    ("step", num(self.door.step)),
                    ("calls", num(self.world.calls)),
                    ("t", self.seconds()),
                ],
            );
        }
    }

    fn news(&mut self, news: News) -> Flow {
        let calls = num(self.world.calls);
        match news {
            News::Hello(steps) => {
                let steps = steps.into_iter().map(i128::from).collect();
                self.report.add(
                    "hello",
                    &[
                        ("steps", Value::List(steps)),
                        ("calls", calls),
                        ("t", self.seconds()),
                    ],
                );
            }
            News::Called { step, tool, id } => {
                self.report.add(
                    "call",
                    &[
                        ("step", num(step)),
                        ("tool", text(tool)),
                        ("id", num(id)),
                        ("calls", calls),
                        ("t", self.seconds()),
                    ],
                );
            }
            News::Done(d) => {
                self.report.add(
                    "done",
                    &[
                        ("step", num(d.step)),
                        ("tool", text(d.tool)),
                        ("ok", num(d.ok)),
                        ("exit", num(d.exit)),
                        ("job", num(d.job)),
                        ("len", num(d.len)),
                        ("text_hex", Value::Hex(d.text.clone())),
                        ("seconds", Value::Real(d.seconds)),
                        ("calls", calls),
                        ("t", self.seconds()),
                    ],
                );
                let mut out = std::io::stdout().lock();
                let _ = out.write_all(&d.text);
                let _ = out.flush();
                let state = if d.job != 0 {
                    format!(", still running as job {}", d.job)
                } else {
                    String::new()
                };
                eprintln!(
                    "worldhost: step {} {}: exit {}, {:.3} s, {} bytes{state}",
                    d.step, d.tool, d.exit, d.seconds, d.len
                );
                self.exit = d.exit & 0xFF;
                if d.ok != 1 {
                    self.fail(
                        EXIT_STEP_FAILED,
                        format!(
                            "step {} ({}) was answered with ok = {}",
                            d.step, d.tool, d.ok
                        ),
                    );
                }
                if !self.back_done && self.o.back_step == Some(d.step) {
                    if self.moment.is_some() {
                        return Flow::Back;
                    }
                    self.fail(EXIT_OWN_FAULT, "there is no moment to go back to");
                    return Flow::End;
                }
                if self.has_triggers() && !self.back_done {
                    if self.moment.is_some() {
                        return Flow::Back;
                    }
                    self.fail(
                        EXIT_OWN_FAULT,
                        "the step ended before the moment was taken: choose an earlier moment",
                    );
                    return Flow::End;
                }
            }
            News::Asked { step, what } => self.report.add(
                "asked",
                &[
                    ("step", num(step)),
                    ("what", text(&what)),
                    ("calls", calls),
                    ("t", self.seconds()),
                ],
            ),
            News::Dropped(kind) => {
                eprintln!("worldhost: the door dropped a message of kind {kind:#06x}");
                self.report
                    .add("dropped", &[("kind", num(kind)), ("calls", calls)]);
            }
            News::NoAnswer { step, what } => {
                self.report.add(
                    "no_answer",
                    &[("step", num(step)), ("what", text(what)), ("calls", calls)],
                );
                self.fail(EXIT_NO_ANSWER, format!("step {step}: {what}"));
                return Flow::End;
            }
            News::Finished => return Flow::End,
        }
        Flow::Go
    }

    /// Lets the door look at the wire.
    fn poll(&mut self) -> Flow {
        self.last_poll = Instant::now();
        // While a put-back is still to come, no step starts after the first one.
        self.door.hold = (self.has_triggers() && !self.back_done && self.door.step >= 1)
            || self.is_before_moment_step()
            // The put-back comes between the end of this step and the next one.
            || (!self.back_done && self.o.back_step == Some(self.door.step));
        let mut all = Vec::new();
        self.door
            .poll(&mut self.world.to_door, &mut self.world.to_world, &mut all);
        let mut flow = Flow::Go;
        for news in all {
            match self.news(news) {
                Flow::Go => {}
                Flow::Back if matches!(flow, Flow::End) => {}
                other => flow = other,
            }
        }
        flow
    }

    /// WAIT (contract, section 7): returns at once if a chosen event is
    /// true; else the world sleeps. While it sleeps the door works.
    fn wait(&mut self, mask: u64, until: u64) -> Res<WaitEnd> {
        loop {
            match self.poll() {
                Flow::Go => {}
                Flow::End => return Ok(WaitEnd::End),
                Flow::Back => {
                    self.back()?;
                    return Ok(WaitEnd::PutBack);
                }
            }
            // PUTBACK is always chosen.
            let bits = self.world.events() & (mask | PUTBACK);
            if bits != 0 {
                if bits & PUTBACK != 0 {
                    self.world.putback_was_told();
                }
                return Ok(WaitEnd::Bits(bits));
            }
            // The time has come: WAIT returns. `UNTIL` is in the result only if
            // it was chosen: `WAIT(0, t)` sleeps until `t` and returns 0 (section 7).
            if until <= self.world.now() {
                return Ok(WaitEnd::Bits(mask & UNTIL));
            }
            if self.wants_moment() {
                self.take_moment()?;
                continue;
            }
            if self.wants_back() {
                self.back()?;
                return Ok(WaitEnd::PutBack);
            }
            let mut wake = self.give_up;
            let mut something_comes = false;
            if until != NO_LIMIT {
                wake = wake.min(self.world.host_time(until));
                something_comes = true;
            }
            if let Some(t) = self.trigger_time() {
                wake = wake.min(t);
                something_comes = true;
            }
            if !something_comes && self.door.only_waits() {
                self.fail(EXIT_NO_ANSWER, "dead end: the world waits without a time limit, and the door only waits for the world");
                return Ok(WaitEnd::End);
            }
            if let Some(t) = self.door.next_time() {
                wake = wake.min(t);
            }
            if Instant::now() >= self.give_up {
                self.fail(
                    EXIT_NO_ANSWER,
                    format!("gave up after {} s (--limit)", self.o.limit_s),
                );
                return Ok(WaitEnd::End);
            }
            sys::nap(wake);
        }
    }

    fn main_loop(&mut self) -> Res<()> {
        self.tell_children();
        loop {
            if Instant::now() >= self.give_up {
                self.fail(
                    EXIT_NO_ANSWER,
                    format!("gave up after {} s (--limit)", self.o.limit_s),
                );
                return Ok(());
            }
            let (number, a, b, c) = match self.world.step(self.give_up)? {
                Event::Call(number, a, b, c) => (number, a, b, c),
                Event::Broken(look) => {
                    self.report.add(
                        "broken",
                        &[
                            ("vector", num(look.vector)),
                            ("error", num(look.error)),
                            ("addr", num(look.addr)),
                            ("rip", num(look.rip)),
                            ("calls", num(self.world.calls)),
                        ],
                    );
                    let why = format!(
                        "the world is BROKEN: exception {} in the world kernel, error {:#x}, address {:#x}, rip {:#x}",
                        look.vector, look.error, look.addr, look.rip
                    );
                    self.fail(EXIT_BROKEN, why);
                    return Ok(());
                }
                Event::Stuck => {
                    self.fail(EXIT_NO_ANSWER, format!("the world kernel ran until the time limit of {} s without a kernel call", self.o.limit_s));
                    return Ok(());
                }
            };
            // A moment is taken, and the world is put back, before the call is played:
            // the saved registers are those from before the `syscall` instruction.
            if self.wants_moment() {
                self.take_moment()?;
            }
            if self.wants_back() {
                self.back()?;
                continue;
            }
            let (rax, rdx) = match number {
                abi::SEND => (self.world.send(a, b, c), None),
                abi::RECV => {
                    let (rax, rdx, message) = self.world.recv(a, b, c);
                    if let Some(m) = message {
                        self.taken(&m);
                    }
                    (rax, rdx)
                }
                abi::WAIT => match self.wait(a, b)? {
                    WaitEnd::Bits(bits) => (bits, None),
                    WaitEnd::PutBack => continue,
                    WaitEnd::End => return Ok(()),
                },
                abi::TIME => {
                    let (since_start, add) = self.world.time();
                    (since_start, Some(add))
                }
                abi::RANDOM => (self.world.random(a, b)?, None),
                abi::ENTER => (self.world.enter(a, b, c)?, None),
                abi::MAP => (self.world.map(a, b, c)?, None),
                abi::UNMAP => (self.world.unmap(a, b, c)?, None),
                abi::CLEAR => (self.world.clear(a)?, None),
                // An unknown number, or a call that is not for worlds.
                _ => (NO as u64, None),
            };
            if self.o.trace {
                eprintln!(
                    "worldhost: #{} {}({a:#x}, {b:#x}, {c:#x}) = {}",
                    self.world.calls,
                    call_name(number),
                    rax as i64
                );
            }
            self.world.answer(rax, rdx)?;
            self.tell_children();
            self.show_log();
            // On our kernel the door gets the processor when the world waits, and at
            // the latest after the world's 10 ms. So a world can fill its queue (FULL).
            if self.last_poll.elapsed() >= Duration::from_millis(10) {
                match self.poll() {
                    Flow::Go => {}
                    Flow::End => return Ok(()),
                    Flow::Back => self.back()?,
                }
            }
        }
    }

    /// Tells the report about every new child process at once, with its
    /// process id and start time. A test that kills worldhost can then still
    /// check that none of them is left.
    fn tell_children(&mut self) {
        while self.children_told < self.world.children.len() {
            let (pid, born) = self.world.children[self.children_told];
            self.report
                .add("child", &[("pid", num(pid)), ("born", num(born))]);
            self.children_told += 1;
        }
    }

    /// Prints what the world kernel has logged, line by line.
    fn show_log(&mut self) {
        if !self.o.log {
            return;
        }
        let new = self.world.new_log();
        self.log_line.extend_from_slice(&new);
        while let Some(end) = self.log_line.iter().position(|&c| c == b'\n') {
            let line: Vec<u8> = self.log_line.drain(..=end).collect();
            eprintln!("world: {}", String::from_utf8_lossy(&line[..end]));
        }
    }

    fn end(mut self) -> i32 {
        if self
            .failed
            .as_ref()
            .is_some_and(|f| f.0 == EXIT_BROKEN || f.0 == EXIT_NO_ANSWER)
            && !self.o.log
        {
            // Show what the world kernel said last; it often names the cause.
            let log = self.world.new_log();
            let text = String::from_utf8_lossy(&log);
            let lines: Vec<&str> = text.lines().collect();
            for line in &lines[lines.len().saturating_sub(40)..] {
                eprintln!("world: {line}");
            }
        } else {
            self.show_log();
        }
        self.world.end();
        let code = match &self.failed {
            Some((code, why)) => {
                eprintln!("worldhost: {why}");
                *code
            }
            None => self.exit,
        };
        let children = self
            .world
            .children
            .iter()
            .map(|&(pid, born)| (pid as i128, born as i128))
            .collect();
        self.report.add(
            "end",
            &[
                ("exit", num(code)),
                (
                    "why",
                    text(self.failed.as_ref().map_or("", |f| f.1.as_str())),
                ),
                ("calls", num(self.world.calls)),
                ("enters", num(self.world.enters)),
                ("shakes", num(self.world.shakes)),
                ("dropped", num(self.door.dropped)),
                ("frames_peak", num(self.world.frames_peak)),
                ("spaces", num(self.world.spaces_with_child() as u64)),
                ("children", Value::Pairs(children)),
                ("t", self.seconds()),
            ],
        );
        code
    }
}

fn call_name(number: u64) -> String {
    match number {
        abi::SEND => "SEND".into(),
        abi::RECV => "RECV".into(),
        abi::WAIT => "WAIT".into(),
        abi::TIME => "TIME".into(),
        abi::RANDOM => "RANDOM".into(),
        abi::ENTER => "ENTER".into(),
        abi::MAP => "MAP".into(),
        abi::UNMAP => "UNMAP".into(),
        abi::CLEAR => "CLEAR".into(),
        other => format!("call {other}"),
    }
}
