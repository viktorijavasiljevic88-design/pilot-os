//! A stand-in in the place of door, for the images "first-light" (test T00)
//! and "world-slice" (test W00). NOT A DOOR.
//!
//! The door of the agent image is floor/door. This program plays an agent
//! with a fixed list of commands, so that W00 can watch a world without an
//! agent and without a serial port. It has NO RULES, NO PLACES and NO RECORD,
//! and nothing can leave through it: it has no wire to a sender that anybody
//! answers, and every ASK of a world gets END with "never left". What it does:
//!
//! - It answers the key G of the owner at once (WANTGO, GOOK, 13.1). The real
//!   door writes GO into the record first. In an image without a world this
//!   is all that it does.
//! - It answers HELLO of world 0 with an empty PLACES (section 11).
//! - It plays an agent with a fixed list of commands (`LIST`): it sends each
//!   as a CALL of the tool `run`, waits for DONE, and says the result.
//! - For the last two commands, which count for ever, it looks at the count
//!   with the tool `job`. During the last one it asks history to keep the
//!   world as it is (SAVE) and later to put it back (BACK).
//!
//! An agent sits behind the gate, so the list starts when the gate opens for
//! the first time, and no command starts while it is closed. Before that it
//! does not look at the world's wire at all.
//!
//! What it says, for the test bench/tests/w00_world_runs.py (NAME is the
//! first word of an entry of `LIST`):
//!
//! ```text
//! NAME: step N: COMMAND                    the CALL goes out
//! NAME text: ...                           a piece of the text of DONE; a byte that is not
//!                                          printable, and the backslash, is \x and two hex digits
//! NAME: exit E, L bytes, T ms              the command has ended; L is the length of all its output
//! NAME: runs on as job N                   its time was up, and it runs on
//! NAME: counts K                           the last full line of its output so far
//! NAME: moment M is kept                   answer to SAVE
//! NAME: back at moment M                   answer to BACK
//! NAME: HELLO, still running: N ...        the world's first word after it was put back
//! the list is done                         the end
//! ```
//!
#![cfg_attr(target_os = "none", no_std, no_main)]

#[cfg(target_os = "none")]
extern crate alloc;

#[cfg(target_os = "none")]
rt::program!(stand_in::main);

/// On an ordinary computer (`cargo test`) there is no program.
#[cfg(not(target_os = "none"))]
fn main() {}

#[cfg(target_os = "none")]
mod stand_in {
    use abi::kinds::{history, screen, tool, world};
    use abi::{
        BROKE, GATE, GATE_OPEN, LOOK, LOOK_BROKEN, LOOK_GATE, NO_LIMIT, UNTIL, W_HISTORY, W_SCREEN,
        W_WORLD, WORLDS, WorldLook, msg,
    };
    use alloc::format;
    use alloc::string::String;
    use alloc::vec::Vec;
    use rt::{Get, Put};

    enum Then {
        /// The command ends by itself.
        Ends,
        /// It counts until the owner has pressed F12 and then G.
        CountsOverAStop,
        /// It counts, and the world is put back to a moment in the middle.
        CountsAndGoesBack,
    }

    /// The commands: name, command, seconds until it becomes a job, and what then.
    const LIST: [(&str, &str, u32, Then); 7] = [
        ("echo", "echo hello", 10, Then::Ends),
        ("uname", "uname -r", 10, Then::Ends),
        ("shell-test", "/bin/sh /root/shell-test.sh", 60, Then::Ends),
        ("sleep", "sleep 1", 10, Then::Ends),
        (
            "forks",
            "i=0; while [ $i -lt 200 ]; do (exit 3); [ $? = 3 ] || echo wrong; i=$((i+1)); done; \
             echo forks $i; echo self $$; echo /proc/[0-9]*",
            60,
            Then::Ends,
        ),
        ("loop", COUNT, 1, Then::CountsOverAStop),
        ("back", COUNT, 1, Then::CountsAndGoesBack),
    ];
    /// Counts, one number in each line, until the file /tmp/stop is there. It
    /// never sleeps, so the world always has something to do. The inner loop
    /// keeps the output small.
    const COUNT: &str = "rm -f /tmp/stop; i=0; while [ ! -e /tmp/stop ]; do i=$((i+1)); echo $i; \
                         j=0; while [ $j -lt 100 ]; do j=$((j+1)); done; done; echo end";
    const STOP: &str = ": > /tmp/stop";

    /// The time between two looks at a count.
    const LOOK_EVERY: u64 = 100_000_000;
    /// So many looks at a count at most while it waits for F12 and G.
    const LOOKS_MOST: u32 = 200;
    /// So often it looks after G until it stops the count.
    const LOOKS_AFTER_GO: u32 = 10;
    /// The moment is kept when the count is here, and the world goes back when it is so much higher.
    const KEEP_AT: u64 = 50;
    const RUN_ON: u64 = 100;

    /// The world is broken, or answers in a way that this stand-in does not know. The list ends.
    struct Over;

    struct Done {
        ok: u8,
        exit: i32,
        job: u32,
        len: u64,
        text: Vec<u8>,
        ms: u64,
    }

    struct Door {
        /// "The door counts its ids from `starts` x 65,536 on" (section 11).
        next_id: u32,
        step: u32,
        /// The world has PLACES since its last HELLO, so it takes a CALL.
        ready: bool,
        /// The steps that the last HELLO named.
        hello: Vec<u32>,
        /// The id of the CALL that waits, and its DONE.
        open: Option<u32>,
        done: Option<Vec<u8>>,
        /// The last message of history.
        from_history: Option<Vec<u8>>,
        broken: bool,
        dropped: u32,
        buffer: Vec<u8>,
    }

    pub fn main() -> ! {
        if rt::info().world_pages[0] == 0 {
            rt::say("STAND-IN, not the real door: it only answers the key G, for test T00.");
            loop {
                rt::wait(msg(W_SCREEN), NO_LIMIT);
                answer_g(&mut Vec::new());
            }
        }
        rt::say("STAND-IN, not the real door: it plays an agent with a fixed list, for test W00.");
        rt::say(
            "Nothing can leave through it. When the gate opens it runs a fixed list of commands in world 0.",
        );
        let mut door = Door {
            next_id: (rt::info().starts as u32).wrapping_mul(65_536),
            step: 0,
            ready: false,
            hello: Vec::new(),
            open: None,
            done: None,
            from_history: None,
            broken: false,
            dropped: 0,
            buffer: Vec::new(),
        };
        while !gate().0 {
            rt::wait(GATE | msg(W_SCREEN), NO_LIMIT);
            answer_g(&mut door.buffer);
        }
        let all = LIST
            .iter()
            .all(|(name, cmd, seconds, then)| door.entry(name, cmd, *seconds, then).is_ok());
        rt::say(if all {
            "the list is done"
        } else {
            "the list ends here"
        });
        if door.dropped > 0 {
            rt::say(&format!("{} messages were dropped", door.dropped));
        }
        loop {
            door.look(NO_LIMIT);
        }
    }

    /// LOOK at a world or at the gate.
    fn look_at(what: u64) -> WorldLook {
        let mut look = WorldLook {
            state: 0,
            vector: 0,
            error: 0,
            addr: 0,
            rip: 0,
        };
        // SAFETY: the kernel writes one `WorldLook` to the address it gets.
        let (result, _) = unsafe { rt::call(LOOK, what, &raw mut look as u64, 0) };
        assert!(result == 0, "LOOK at {what}: error {}", result as i64);
        look
    }

    /// Is the gate open, and how often was F12 pressed?
    fn gate() -> (bool, u32) {
        let look = look_at(LOOK_GATE);
        (look.state == GATE_OPEN, look.vector)
    }

    /// "The door gives this number back in GOOK" (13.1). Here nothing is recorded.
    fn answer_g(buffer: &mut Vec<u8>) {
        while rt::recv(W_SCREEN, buffer).is_ok() {
            if let Some((screen::WANTGO, _, mut get)) = Get::open(buffer)
                && let Some(stops) = get.u32()
            {
                let gook = Put::new(screen::GOOK, 0).u32(stops).done();
                let _ = rt::send(W_SCREEN, &gook);
            }
        }
    }

    impl Door {
        // --- the wires ------------------------------------------------------

        /// Sleeps until something happens or the time `until` has come, and takes all of it.
        fn look(&mut self, until: u64) {
            let mask = msg(W_SCREEN) | msg(W_WORLD) | msg(W_HISTORY) | BROKE | GATE | UNTIL;
            let news = rt::wait(mask, until);
            let mut buffer = core::mem::take(&mut self.buffer);
            answer_g(&mut buffer);
            while rt::recv(W_WORLD, &mut buffer).is_ok() {
                if self.world_says(&buffer).is_none() {
                    self.dropped += 1; // section 11: dropped and counted
                }
            }
            while rt::recv(W_HISTORY, &mut buffer).is_ok() {
                // What history says unasked has the id 0: it saves by its own timer.
                if Get::open(&buffer).is_some_and(|(_, id, _)| id != 0) {
                    self.from_history = Some(buffer.clone());
                }
            }
            self.buffer = buffer;
            if news & BROKE != 0 {
                for world in 0..WORLDS as u64 {
                    let look = look_at(world);
                    if look.state == LOOK_BROKEN {
                        rt::say(&format!(
                            "world {world} is BROKEN: exception {}, error {:#x}, address {:#x}, rip {:#x}",
                            look.vector, look.error, look.addr, look.rip
                        ));
                        self.broken = true;
                    }
                }
            }
        }

        fn world_says(&mut self, m: &[u8]) -> Option<()> {
            let (kind, id, mut get) = Get::open(m)?;
            match kind {
                world::HELLO => {
                    let count = get.u16()?;
                    self.hello = (0..count).map(|_| get.u32()).collect::<Option<_>>()?;
                    get.end()?;
                    // "On HELLO the door ends all open exchanges of that world."
                    (self.open, self.done) = (None, None);
                    let places = Put::new(world::PLACES, id).u16(0).done();
                    self.ready = rt::send(W_WORLD, &places).is_ok();
                }
                world::DONE if self.open == Some(id) => {
                    self.open = None;
                    self.done = Some(m.to_vec());
                }
                world::ASK => {
                    // There is no network and no sender: the request never left (result 1).
                    let end = Put::new(world::END, id).u8(1).done();
                    let _ = rt::send(W_WORLD, &end);
                }
                world::GONE => {}
                _ => return None,
            }
            Some(())
        }

        /// Looks until `ready` is true. Fails if the world breaks.
        fn until(&mut self, mut ready: impl FnMut(&mut Door) -> bool) -> Result<(), Over> {
            while !ready(self) {
                if self.broken {
                    return Err(Over);
                }
                self.look(NO_LIMIT);
            }
            Ok(())
        }

        /// One CALL and its DONE. The CALL waits until the world has said
        /// HELLO. There is no time limit: while the gate is closed no answer
        /// can come, and the test has its own limits.
        fn call(&mut self, tool: u8, fields: impl FnOnce(Put) -> Put) -> Result<Done, Over> {
            self.until(|door| door.ready)?;
            self.step += 1;
            let id = self.next_id;
            self.next_id = self.next_id.wrapping_add(1);
            let start = Put::new(world::CALL, id).u8(tool).u32(self.step);
            let began = rt::now().0;
            (self.open, self.done) = (Some(id), None);
            if let Err(error) = rt::send(W_WORLD, &fields(start).done()) {
                rt::say(&format!("a CALL found no way to world 0: error {error}"));
                return Err(Over);
            }
            self.until(|door| door.open.is_none())?;
            let ms = (rt::now().0 - began) / 1_000_000;
            let done = self.done.take().and_then(|m| read_done(&m, ms));
            if done.is_none() {
                rt::say("a CALL ended without a good DONE");
            }
            done.ok_or(Over)
        }

        fn run(&mut self, cmd: &str, seconds: u32) -> Result<Done, Over> {
            // An empty `dir` means /root (8.8).
            self.call(tool::RUN, |m| m.str(cmd.as_bytes()).str(b"").u32(seconds))
        }

        fn job(&mut self, job: u32, seconds: u32) -> Result<Done, Over> {
            self.call(tool::JOB, |m| m.u32(job).u32(seconds).u8(0))
        }

        /// One message to history and its answer, which must be of the kind
        /// `wanted`. Gives the number of the moment in it.
        fn ask_history(&mut self, m: Put, wanted: u16) -> Result<u32, Over> {
            self.from_history = None;
            if rt::send(W_HISTORY, &m.done()).is_err() {
                return Err(Over);
            }
            self.until(|door| door.from_history.is_some())?;
            let answer = self.from_history.take().unwrap_or_default();
            let (kind, moment) = match Get::open(&answer) {
                // SAVED and BACKED both begin with the world and the moment.
                Some((kind, _, mut get)) => (kind, get.u8().and_then(|_| get.u32())),
                None => (0, None),
            };
            if kind != wanted {
                rt::say(&format!(
                    "history answered with {kind:#06x}, not {wanted:#06x}"
                ));
            }
            moment.filter(|_| kind == wanted).ok_or(Over)
        }

        // --- the list ----------------------------------------------------------

        fn entry(&mut self, name: &str, cmd: &str, seconds: u32, then: &Then) -> Result<(), Over> {
            self.until(|_| gate().0)?; // no command starts while the gate is closed
            rt::say(&format!("{name}: step {}: {cmd}", self.step + 1));
            let done = self.run(cmd, seconds)?;
            if done.job == 0 {
                result(name, &done);
                return Ok(());
            }
            let job = done.job;
            rt::say(&format!("{name}: runs on as job {job}"));
            match then {
                Then::Ends => {}
                Then::CountsOverAStop => self.over_a_stop(name, job)?,
                Then::CountsAndGoesBack => self.goes_back(name, job)?,
            }
            self.run(STOP, 10)?;
            let done = self.job(job, 60)?;
            result(name, &done);
            Ok(())
        }

        /// Looks at the count of a job and says it.
        fn count(&mut self, name: &str, job: u32) -> Result<u64, Over> {
            let done = self.job(job, 0)?;
            let count = last_number(&done.text);
            rt::say(&format!("{name}: counts {count}"));
            let next = rt::now().0 + LOOK_EVERY;
            while rt::now().0 < next && !self.broken {
                self.look(next);
            }
            Ok(count)
        }

        /// The owner presses F12 and then G while the count goes on. The
        /// door does not stop asking when the gate closes: it is the kernel
        /// that must keep the world from answering.
        fn over_a_stop(&mut self, name: &str, job: u32) -> Result<(), Over> {
            let before = gate().1;
            let mut after = 0;
            for _ in 0..LOOKS_MOST {
                self.count(name, job)?;
                let (open, stops) = gate();
                after += (open && stops != before) as u32;
                if after >= LOOKS_AFTER_GO {
                    break;
                }
            }
            Ok(())
        }

        /// A moment is kept while the job counts, the count goes on, and the
        /// world is put back to that moment.
        fn goes_back(&mut self, name: &str, job: u32) -> Result<(), Over> {
            while self.count(name, job)? < KEEP_AT {}
            // SAVE (section 11): why 1 = the end of a step; no records with it.
            let save = Put::new(history::SAVE, self.next_id).u8(0).u8(1);
            let moment = self.ask_history(save.u32(job).str(b"").u16(0), history::SAVED)?;
            rt::say(&format!("{name}: moment {moment} is kept"));
            let kept = self.count(name, job)?;
            let mut last = kept;
            while last < kept + RUN_ON {
                last = self.count(name, job)?;
            }
            // BACK by 1, the agent. Nothing that the world said before counts any more.
            self.ready = false;
            let back = Put::new(history::BACK, self.next_id).u8(0).u32(moment);
            let moment = self.ask_history(back.u8(1).str(b""), history::BACKED)?;
            rt::say(&format!("{name}: back at moment {moment}"));
            self.until(|door| door.ready)?;
            let mut text = format!("{name}: HELLO, still running:");
            for step in &self.hello {
                text += &format!(" {step}");
            }
            rt::say(&text);
            while self.count(name, job)? < last {}
            Ok(())
        }
    }

    fn read_done(m: &[u8], ms: u64) -> Option<Done> {
        let (_, _, mut get) = Get::open(m)?;
        let done = Done {
            ok: get.u8()?,
            exit: get.u32()? as i32,
            job: get.u32()?,
            len: get.u64()?,
            text: get.str(abi::MSG_MAX)?.to_vec(),
            ms,
        };
        get.end()?;
        Some(done)
    }

    /// The number in the last whole line of a text. 0 if there is none.
    fn last_number(text: &[u8]) -> u64 {
        let end = text.iter().rposition(|byte| *byte == b'\n').unwrap_or(0);
        let start = text[..end].iter().rposition(|byte| *byte == b'\n');
        let line = &text[start.map_or(0, |at| at + 1)..end];
        let text = core::str::from_utf8(line).unwrap_or("");
        text.parse().unwrap_or(0)
    }

    /// Says the text of a DONE in pieces, and then how the command ended.
    fn result(name: &str, done: &Done) {
        const PIECE: usize = 160;
        let mut line = String::new();
        for byte in &done.text {
            match byte {
                b'\\' | 0..0x20 | 0x7F.. => line += &format!("\\x{byte:02x}"),
                _ => line.push(*byte as char),
            }
            if line.len() > PIECE {
                rt::say(&format!("{name} text: {line}"));
                line.clear();
            }
        }
        if !line.is_empty() {
            rt::say(&format!("{name} text: {line}"));
        }
        let failed = if done.ok == 1 {
            ""
        } else {
            ", THE TOOL FAILED"
        };
        rt::say(&format!(
            "{name}: exit {}, {} bytes, {} ms{failed}",
            done.exit, done.len, done.ms
        ));
    }
}
