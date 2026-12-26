//! The door, as far as a world sees it (contract, sections 8.2, 8.8, 11).
//!
//! worldhost plays the door on the world's wire with the real messages:
//!
//! - HELLO from the world is answered with PLACES. Before that the world
//!   takes nothing, so the door sends no CALL before it.
//! - The steps come from the command line. Each becomes one CALL (tools run,
//!   job, read, write) and waits for its DONE. One step at a time.
//! - ASK goes to the test servers of the listed places (`asks.rs`).
//! - Anything else is dropped and counted, as section 11 says.
//!
//! Steps are counted from 1. A step that was open when the world was put back
//! ends without a result, and the next step gets the next number.

use crate::asks::Asks;
use crate::msg::{Get, Put};
use crate::wire::Queue;
use abi::kinds::{tool, world as kind};
use std::collections::VecDeque;
use std::time::{Duration, Instant};

/// One step of the agent, as it travels in a CALL.
#[derive(Clone, Debug)]
pub enum Step {
    Run {
        cmd: Vec<u8>,
        dir: Vec<u8>,
        seconds: u32,
    },
    Job {
        job: u32,
        seconds: u32,
        stop: bool,
    },
    Read {
        path: Vec<u8>,
        from: u64,
        most: u32,
    },
    Write {
        path: Vec<u8>,
        old: Option<Vec<u8>>,
        text: Vec<u8>,
    },
}

impl Step {
    pub fn tool(&self) -> u8 {
        match self {
            Step::Run { .. } => tool::RUN,
            Step::Job { .. } => tool::JOB,
            Step::Read { .. } => tool::READ,
            Step::Write { .. } => tool::WRITE,
        }
    }

    pub fn name(&self) -> &'static str {
        match self {
            Step::Run { .. } => "run",
            Step::Job { .. } => "job",
            Step::Read { .. } => "read",
            Step::Write { .. } => "write",
        }
    }

    /// How long the world may take: the time the tool was given, and 5 s more (10.8).
    fn patience(&self) -> Duration {
        let seconds = match self {
            Step::Run { seconds, .. } | Step::Job { seconds, .. } => *seconds as u64,
            _ => 0,
        };
        Duration::from_secs(seconds + 5)
    }

    fn call(&self, id: u32, step: u32) -> Vec<u8> {
        let m = Put::new(kind::CALL, id).u8(self.tool()).u32(step);
        match self {
            Step::Run { cmd, dir, seconds } => m.str(cmd).str(dir).u32(*seconds),
            Step::Job { job, seconds, stop } => m.u32(*job).u32(*seconds).u8(*stop as u8),
            Step::Read { path, from, most } => m.str(path).u64(*from).u32(*most),
            Step::Write { path, old, text } => m
                .str(path)
                .u8(old.is_some() as u8)
                .str(old.as_deref().unwrap_or(b""))
                .str(text),
        }
        .done()
    }
}

/// The fields of a DONE, with the step it answers.
#[derive(Clone, Debug)]
pub struct Done {
    pub step: u32,
    pub tool: &'static str,
    pub ok: u8,
    pub exit: i32,
    pub job: u32,
    pub len: u64,
    pub text: Vec<u8>,
    pub seconds: f64,
}

/// What the door has to tell worldhost after it has looked at the wire.
#[derive(Debug)]
pub enum News {
    /// The world said HELLO: the steps whose command still runs there.
    Hello(Vec<u32>),
    /// A CALL went onto the wire.
    Called {
        step: u32,
        tool: &'static str,
        id: u32,
    },
    Done(Done),
    /// The world asked for something outside: the step, and what (`GET /path`).
    Asked {
        step: u32,
        what: String,
    },
    /// A message that the door could not use.
    Dropped(u16),
    /// The world did not answer in time.
    NoAnswer {
        step: u32,
        what: &'static str,
    },
    /// Every step has its answer.
    Finished,
}

struct Open {
    id: u32,
    step: u32,
    tool: &'static str,
    since: Instant,
    until: Instant,
}

pub struct Door {
    /// The places, and the requests that are on their way.
    pub asks: Asks,
    steps: VecDeque<Step>,
    /// The number of the newest step.
    pub step: u32,
    next_id: u32,
    /// PLACES was sent since the last put-back, so the world listens.
    ready: bool,
    /// Until when the world must have said HELLO.
    hello_until: Instant,
    open: Option<Open>,
    /// Messages for the world that found no room yet.
    out: VecDeque<Vec<u8>>,
    /// While true no new step starts (a put-back is still to come).
    pub hold: bool,
    pub dropped: u32,
    finished: bool,
}

/// How long a world may take to say HELLO after a start or a put-back.
const HELLO_PATIENCE: Duration = Duration::from_secs(5);

impl Door {
    pub fn new(steps: Vec<Step>) -> Door {
        Door {
            asks: Asks::default(),
            steps: steps.into(),
            step: 0,
            // "The door counts its ids from `starts` x 65,536 on" (section 11); this is start 1.
            next_id: 65_536,
            ready: false,
            hello_until: Instant::now() + HELLO_PATIENCE,
            open: None,
            out: VecDeque::new(),
            hold: false,
            dropped: 0,
            finished: false,
        }
    }

    /// The id of the CALL that waits for its DONE.
    pub fn open_call(&self) -> Option<u32> {
        self.open.as_ref().map(|o| o.id)
    }

    /// True if the door will do something by itself later, or still waits for the world.
    pub fn waits(&self) -> bool {
        !self.finished
    }

    /// True if the world has said HELLO and no step is open: the next one can start.
    pub fn is_idle(&self) -> bool {
        self.ready && self.open.is_none() && self.out.is_empty()
    }

    /// True if the door only waits for the world: it has nothing to send.
    pub fn only_waits(&self) -> bool {
        self.out.is_empty()
            && !self.asks.busy()
            && (self.open.is_some() || !self.ready || self.hold || self.steps.is_empty())
    }

    /// The next time at which the door gives up waiting.
    pub fn next_time(&self) -> Option<Instant> {
        if self.finished {
            None
        } else if !self.ready {
            Some(self.hello_until)
        } else {
            self.open.as_ref().map(|o| o.until)
        }
    }

    /// The world was put back: both queues are empty, the open step is over,
    /// and the world will say HELLO.
    pub fn put_back(&mut self) -> Option<u32> {
        self.ready = false;
        self.hello_until = Instant::now() + HELLO_PATIENCE;
        self.out.clear();
        self.asks.end_all();
        self.open.take().map(|o| o.step)
    }

    /// Takes every message of the world, answers, starts the next step when
    /// the last one is done, and looks at the clock.
    pub fn poll(&mut self, to_door: &mut Queue, to_world: &mut Queue, news: &mut Vec<News>) {
        let now = Instant::now();
        while let Some(m) = to_door.recv() {
            self.message(&m, now, news);
        }
        self.send_what_fits(to_world);
        if self.out.is_empty() {
            self.asks.poll(to_world);
        }
        if self.ready && !self.hold && self.open.is_none() && self.out.is_empty() {
            if let Some(next) = self.steps.pop_front() {
                self.step += 1;
                let id = self.next_id;
                self.next_id += 1;
                self.out.push_back(next.call(id, self.step));
                self.open = Some(Open {
                    id,
                    step: self.step,
                    tool: next.name(),
                    since: now,
                    until: now + next.patience(),
                });
                news.push(News::Called {
                    step: self.step,
                    tool: next.name(),
                    id,
                });
            } else if !self.finished {
                self.finished = true;
                news.push(News::Finished);
            }
        }
        self.send_what_fits(to_world);
        if !self.finished {
            if !self.ready && now >= self.hello_until {
                self.hello_until = now + Duration::from_secs(3600);
                news.push(News::NoAnswer {
                    step: self.step,
                    what: "the world did not say HELLO",
                });
            }
            if let Some(open) = self.open.as_ref().filter(|o| self.ready && now >= o.until) {
                news.push(News::NoAnswer {
                    step: open.step,
                    what: "the world gave no answer 5 seconds after the time limit",
                });
                self.open = None;
            }
        }
    }

    /// Puts the waiting messages onto the wire, in order, as far as there is room.
    fn send_what_fits(&mut self, to_world: &mut Queue) {
        while let Some(m) = self.out.front() {
            if !to_world.send(m) {
                break; // FULL: try again at the next look
            }
            self.out.pop_front();
        }
    }

    fn message(&mut self, m: &[u8], now: Instant, news: &mut Vec<News>) {
        let Some((what, id, mut get)) = Get::open(m) else {
            self.dropped += 1;
            news.push(News::Dropped(0));
            return;
        };
        let used = match what {
            kind::HELLO => (|| {
                let count = get.u16()?;
                let steps: Option<Vec<u32>> = (0..count).map(|_| get.u32()).collect();
                let steps = steps?;
                get.end()?;
                // "On HELLO the door ends all open exchanges of that world", and answers with PLACES.
                self.out.clear();
                self.asks.end_all();
                self.out.push_back(self.asks.places_message(id));
                self.ready = true;
                news.push(News::Hello(steps));
                Some(())
            })(),
            kind::DONE => (|| {
                let (ok, exit, job, len) = (get.u8()?, get.u32()? as i32, get.u32()?, get.u64()?);
                let text = get.str(abi::MSG_MAX)?.to_vec();
                get.end()?;
                // An answer with an unknown id is dropped and counted.
                let open = self.open.take_if(|o| o.id == id)?;
                let seconds = now.duration_since(open.since).as_secs_f64();
                news.push(News::Done(Done {
                    step: open.step,
                    tool: open.tool,
                    ok,
                    exit,
                    job,
                    len,
                    text,
                    seconds,
                }));
                Some(())
            })(),
            kind::ASK => self.asks.ask(id, get).map(|(step, what)| {
                news.push(News::Asked { step, what });
            }),
            kind::GONE => get.end().map(|()| self.asks.gone(id)),
            _ => None,
        };
        if used.is_none() {
            self.dropped += 1;
            news.push(News::Dropped(what));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hello(steps: &[u32]) -> Vec<u8> {
        let mut m = Put::new(kind::HELLO, 9).u16(steps.len() as u16);
        for s in steps {
            m = m.u32(*s);
        }
        m.done()
    }

    fn done(id: u32, exit: i32, text: &[u8]) -> Vec<u8> {
        Put::new(kind::DONE, id)
            .u8(1)
            .u32(exit as u32)
            .u32(0)
            .u64(text.len() as u64)
            .str(text)
            .done()
    }

    fn run(cmd: &str) -> Step {
        Step::Run {
            cmd: cmd.as_bytes().to_vec(),
            dir: b"/root".to_vec(),
            seconds: 60,
        }
    }

    #[test]
    fn no_call_before_hello_then_places_then_one_step_at_a_time() {
        let (mut to_door, mut to_world, mut news) = (Queue::new(), Queue::new(), Vec::new());
        let mut door = Door::new(vec![
            run("echo a"),
            Step::Read {
                path: b"/x".to_vec(),
                from: 0,
                most: 8000,
            },
        ]);
        door.poll(&mut to_door, &mut to_world, &mut news);
        assert!(
            !to_world.has_message() && news.is_empty(),
            "the door waits for HELLO"
        );

        to_door.send(&hello(&[]));
        door.poll(&mut to_door, &mut to_world, &mut news);
        let places = to_world.recv().unwrap();
        let (what, id, mut get) = Get::open(&places).unwrap();
        assert_eq!(
            (what, id, get.u16()),
            (kind::PLACES, 9, Some(0)),
            "PLACES carries the id of HELLO"
        );
        let call = to_world.recv().unwrap();
        let (what, id, mut get) = Get::open(&call).unwrap();
        assert_eq!((what, id), (kind::CALL, 65_536));
        assert_eq!((get.u8(), get.u32()), (Some(tool::RUN), Some(1)));
        assert_eq!(
            (get.str(100), get.str(100), get.u32()),
            (Some(&b"echo a"[..]), Some(&b"/root"[..]), Some(60))
        );
        assert!(get.end().is_some());
        assert!(
            !to_world.has_message(),
            "the second step waits for the first DONE"
        );

        news.clear();
        to_door.send(&done(1, 0, b"x")); // an answer with an unknown id
        door.poll(&mut to_door, &mut to_world, &mut news);
        assert!(matches!(news[..], [News::Dropped(_)]) && door.dropped == 1);
        assert!(!to_world.has_message());

        news.clear();
        to_door.send(&done(65_536, 3, b"a\n"));
        door.poll(&mut to_door, &mut to_world, &mut news);
        let News::Done(d) = &news[0] else {
            panic!("{news:?}")
        };
        assert_eq!(
            (d.step, d.ok, d.exit, d.len, d.text.as_slice()),
            (1, 1, 3, 2, &b"a\n"[..])
        );
        let call = to_world.recv().unwrap();
        let (_, id, mut get) = Get::open(&call).unwrap();
        assert_eq!(
            (id, get.u8(), get.u32()),
            (65_537, Some(tool::READ), Some(2))
        );

        news.clear();
        to_door.send(&done(65_537, 0, b""));
        door.poll(&mut to_door, &mut to_world, &mut news);
        assert!(matches!(news[..], [News::Done(_), News::Finished]));
        assert!(!door.waits());
    }

    #[test]
    fn a_put_back_ends_the_open_step_and_the_next_one_waits_for_hello() {
        let (mut to_door, mut to_world, mut news) = (Queue::new(), Queue::new(), Vec::new());
        let mut door = Door::new(vec![
            run("sleep 9"),
            Step::Job {
                job: 1,
                seconds: 60,
                stop: false,
            },
        ]);
        to_door.send(&hello(&[]));
        door.poll(&mut to_door, &mut to_world, &mut news);
        assert_eq!(door.open_call(), Some(65_536));
        // The kernel empties both queues at a put-back.
        to_world.clear();
        assert_eq!(door.put_back(), Some(1));
        news.clear();
        to_door.send(&done(65_536, 0, b"late")); // must not count: nothing is open
        door.poll(&mut to_door, &mut to_world, &mut news);
        assert!(matches!(news[..], [News::Dropped(_)]));
        assert!(!to_world.has_message());
        news.clear();
        to_door.send(&hello(&[1]));
        door.poll(&mut to_door, &mut to_world, &mut news);
        assert!(matches!(&news[0], News::Hello(steps) if steps == &[1]));
        let _places = to_world.recv().unwrap();
        let call = to_world.recv().unwrap();
        let (_, _, mut get) = Get::open(&call).unwrap();
        assert_eq!(
            (get.u8(), get.u32(), get.u32(), get.u32(), get.u8()),
            (Some(tool::JOB), Some(2), Some(1), Some(60), Some(0))
        );
    }

    #[test]
    fn an_unknown_place_is_refused_and_rubbish_is_counted() {
        let (mut to_door, mut to_world, mut news) = (Queue::new(), Queue::new(), Vec::new());
        let mut door = Door::new(vec![]);
        let ask = Put::new(kind::ASK, 77).u32(1).u64(u64::MAX).u8(9);
        to_door.send(&ask.str(b"GET").str(b"/").u16(0).str(b"").done());
        to_door.send(&Put::new(kind::ASK, 78).u32(1).done()); // fields are missing
        to_door.send(&[1, 2, 3]);
        to_door.send(&Put::new(0x7777, 1).done());
        to_door.send(&Put::new(kind::HELLO, 1).u16(5).done()); // says 5 steps, holds none
        door.poll(&mut to_door, &mut to_world, &mut news);
        let part = to_world.recv().unwrap();
        let (what, id, mut get) = Get::open(&part).unwrap();
        assert_eq!((what, id), (kind::PART, 77));
        assert!(get.str(1000).unwrap().starts_with(b"HTTP/1.1 403 Refused"));
        let end = to_world.recv().unwrap();
        let (what, id, mut get) = Get::open(&end).unwrap();
        assert_eq!((what, id, get.u8()), (kind::END, 77, Some(0)));
        assert_eq!(door.dropped, 4);
        assert!(matches!(&news[0], News::Asked { step: 1, what } if what == "GET /"));
    }

    #[test]
    fn while_held_no_new_step_starts() {
        let (mut to_door, mut to_world, mut news) = (Queue::new(), Queue::new(), Vec::new());
        let mut door = Door::new(vec![run("a")]);
        door.hold = true;
        to_door.send(&hello(&[]));
        door.poll(&mut to_door, &mut to_world, &mut news);
        assert_eq!(
            to_world.recv().map(|m| Get::open(&m).unwrap().0),
            Some(kind::PLACES)
        );
        assert!(!to_world.has_message() && door.only_waits());
        door.hold = false;
        door.poll(&mut to_door, &mut to_world, &mut news);
        assert!(to_world.has_message());
    }
}
