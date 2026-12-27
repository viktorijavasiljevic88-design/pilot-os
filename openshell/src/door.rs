//! What may leave.
//!
//! This file knows no clock, no file and no network. `Door::ask` and the
//! others decide, and what they decide is an `Event`. Only `Door::learn`
//! changes anything: live, and when the record is read again at the start. The
//! caller writes the events to the disk before it acts (`record.rs`), so what
//! has happened always stands there.
//!
//! The decision itself is `checks::may_send`, the function that the door of
//! version 1 asks (docs/first-version.md, 10.2). Here are the facts for it.
//! Two things are different, because this door has no answers to give away and
//! the agent has no tool to look at an older send:
//!
//! - What looks like an older send is not refused. It waits, and the card says so.
//! - Whoever repeats a request that has left gets a refusal that names the
//!   older send and its status, not the answer itself.

use crate::rules::Rules;
use checks::{Facts, Verdict};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;

const SECOND: u64 = 1000;
const MINUTE: u64 = 60 * SECOND;
const DAY: u64 = 24 * 60 * MINUTE;
/// So long a yes holds. Then the request waits again when it comes.
pub const YES_HOLDS: u64 = 10 * MINUTE;
/// So long a send waits for its owner.
pub const WAITS_MOST: u64 = DAY;
/// Without an answer for so long, nobody knows how a send has ended.
pub const ANSWER_MOST: u64 = 10 * MINUTE;
/// The same request comes again, and there is no answer to the first one yet.
/// Within this time it is a second copy of the same call. Later the agent tries
/// again, so for it the first one has failed.
pub const COPY_WITHIN: u64 = 5 * SECOND;
/// So long the door remembers what has ended.
const KEEPS: u64 = 7 * DAY;

/// Who asks.
#[derive(Clone, Debug, Default)]
pub struct Caller {
    /// The number of the sandbox. It is never used twice.
    pub sandbox: String,
    /// Its name, for people. Another sandbox may have had it before.
    pub name: String,
    /// The program that has opened the connection, if it is known.
    pub program: String,
    /// The number of this request in OpenShell's logs.
    pub request: String,
}

/// A request as the owner sees it: one text, and what follows from it.
#[derive(Clone, Debug)]
pub struct Request {
    pub bytes: Vec<u8>,
    /// `POST https://bank.example/pay?x=1`
    pub what: String,
    pub once: Option<String>,
    pub is_read: bool,
    pub amount: Option<u64>,
}

pub fn sum(bytes: &[u8]) -> String {
    let sum = Sha256::digest(bytes);
    sum.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// Why the owner is asked.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Why {
    AskFirst,
    /// This one may already have done it.
    MayHaveDone(u64),
    /// The same address, and nobody knows yet how this one ends.
    LooksLike(u64),
    OverLimit,
    /// The rule names a field with an amount, and it cannot be read for sure.
    NoAmount,
}

/// A line of the record.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Event {
    /// The program has started. How older sends have ended, nobody will say now.
    Start {
        version: String,
    },
    /// A read that needed no yes.
    Read {
        sandbox: String,
        place: String,
        what: String,
        size: u64,
    },
    /// Something is to be sent. Without a `why` a rule lets it go.
    Ask {
        send: u64,
        sandbox: String,
        name: String,
        program: String,
        place: String,
        what: String,
        sum: String,
        size: u64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        once: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        amount: Option<u64>,
        /// The rule names a field with an amount, and it cannot be read for sure.
        #[serde(default, skip_serializing_if = "is_false")]
        no_amount: bool,
        /// Of the place, as the policy said it then.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        limit: Option<u64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        why: Option<Why>,
    },
    /// The owner has let it go, or has said no.
    Yes {
        send: u64,
    },
    No {
        send: u64,
    },
    /// OpenShell may pass it on now. `request`: its number in OpenShell's logs.
    Leaves {
        send: u64,
        request: String,
    },
    /// The server has answered.
    Answer {
        send: u64,
        status: u16,
        size: u64,
        sum: String,
    },
    /// The sandbox knows how it has ended.
    Told {
        send: u64,
    },
    /// It has left, and no answer has come.
    Unclear {
        send: u64,
    },
    /// Nobody has decided about it, or nobody has come for it.
    Over {
        send: u64,
    },
}

fn is_false(value: &bool) -> bool {
    !value
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum State {
    /// For the owner.
    Waits,
    /// By a rule or by the owner. It leaves when the sandbox asks (again).
    LetGo,
    /// OpenShell has it.
    Left,
    Answered {
        status: u16,
        told: bool,
    },
    Unclear,
    Dropped {
        told: bool,
    },
    Over,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Send {
    pub sandbox: String,
    pub name: String,
    pub program: String,
    pub place: String,
    pub what: String,
    pub sum: String,
    pub size: u64,
    pub once: Option<String>,
    pub amount: Option<u64>,
    pub no_amount: bool,
    pub limit: Option<u64>,
    pub why: Option<Why>,
    pub state: State,
    pub asked: u64,
    /// When it was let go. From then on it counts in the total.
    pub went: Option<u64>,
    /// When it came into its present state.
    pub since: u64,
    /// Nobody knows how it has ended, but a repeat of it has left with a yes.
    pub settled: bool,
}

impl Send {
    /// Method and address without what stands after the `?`.
    fn address(&self) -> &str {
        address(&self.what)
    }

    /// Nobody knows whether it was done. That is also so when it is on its way
    /// for longer than a second copy of the same call would need.
    fn is_unclear(&self, now: u64) -> bool {
        let late = self.state == State::Left && now - self.since > COPY_WITHIN;
        (self.state == State::Unclear || late) && !self.settled
    }

    /// Something may still come of it, or something has.
    fn counts(&self) -> bool {
        !matches!(self.state, State::Dropped { .. } | State::Over)
    }

    pub fn has_left(&self) -> bool {
        matches!(
            self.state,
            State::Left | State::Answered { .. } | State::Unclear
        )
    }

    /// Can an answer to it still come?
    pub fn may_be_answered(&self) -> bool {
        matches!(self.state, State::Left | State::Unclear)
    }

    /// Does its sandbox not know yet what has become of it?
    fn is_open(&self) -> bool {
        match self.state {
            State::Waits | State::LetGo | State::Left => true,
            State::Answered { told, .. } | State::Dropped { told } => !told,
            State::Unclear | State::Over => false,
        }
    }

    fn has_ended(&self) -> bool {
        match self.state {
            State::Answered { .. } | State::Dropped { .. } | State::Over => true,
            State::Unclear => self.settled,
            State::Waits | State::LetGo | State::Left => false,
        }
    }
}

fn address(what: &str) -> &str {
    what.split('?').next().unwrap_or(what)
}

/// What becomes of a request now.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Answer {
    /// OpenShell may pass it on, once. For a send: its number.
    Pass(Option<u64>),
    /// It waits for the owner.
    Wait(u64),
    /// The word that the program in the sandbox gets.
    Refuse(String),
}

/// OpenShell gives the sandbox nothing but a code of at most 64 characters
/// a-z, 0-9 and `_`. It has to say it all.
fn refuse(code: String) -> Answer {
    debug_assert!(code.len() <= 64, "{code}");
    Answer::Refuse(code)
}

pub fn held(send: u64) -> String {
    format!("held_as_{send}_ask_the_owner_then_repeat_the_same_request")
}

#[derive(Default)]
pub struct Door {
    pub sends: BTreeMap<u64, Send>,
    next: u64,
    now: u64,
    /// What was decided and is not in the record yet, each with its time.
    pub out: Vec<(u64, Event)>,
}

impl Door {
    /// Every change goes through here, live and at the start.
    pub fn learn(&mut self, at: u64, event: &Event) {
        self.now = self.now.max(at);
        let now = self.now;
        match event {
            Event::Start { .. } | Event::Read { .. } => {}
            Event::Ask {
                send,
                sandbox,
                name,
                program,
                place,
                what,
                sum,
                size,
                once,
                amount,
                no_amount,
                limit,
                why,
            } => {
                self.next = self.next.max(*send);
                let state = if why.is_some() {
                    State::Waits
                } else {
                    State::LetGo
                };
                let send_of = Send {
                    sandbox: sandbox.clone(),
                    name: name.clone(),
                    program: program.clone(),
                    place: place.clone(),
                    what: what.clone(),
                    sum: sum.clone(),
                    size: *size,
                    once: once.clone(),
                    amount: *amount,
                    no_amount: *no_amount,
                    limit: *limit,
                    why: *why,
                    state,
                    asked: now,
                    went: why.is_none().then_some(now),
                    since: now,
                    settled: false,
                };
                self.sends.insert(*send, send_of);
            }
            Event::Yes { send } => {
                self.to(*send, State::LetGo);
                if let Some(of) = self.sends.get_mut(send) {
                    of.went = Some(now);
                }
            }
            Event::No { send } => self.to(*send, State::Dropped { told: false }),
            Event::Leaves { send, .. } => {
                self.to(*send, State::Left);
                // The owner knew that it may be done twice. From here on the
                // question is how this one ends.
                if let Some(Why::MayHaveDone(older)) = self.sends.get(send).and_then(|of| of.why)
                    && let Some(older) = self.sends.get_mut(&older)
                {
                    older.settled = true;
                }
            }
            Event::Answer { send, status, .. } => {
                let (status, told) = (*status, false);
                self.to(*send, State::Answered { status, told });
            }
            Event::Told { send } => {
                let state = self.sends.get(send).map(|send| send.state);
                match state {
                    Some(State::Answered { status, .. }) => {
                        self.to(*send, State::Answered { status, told: true });
                    }
                    Some(State::Dropped { .. }) => self.to(*send, State::Dropped { told: true }),
                    _ => {}
                }
            }
            Event::Unclear { send } => self.to(*send, State::Unclear),
            Event::Over { send } => self.to(*send, State::Over),
        }
    }

    fn to(&mut self, send: u64, state: State) {
        let now = self.now;
        if let Some(send) = self.sends.get_mut(&send) {
            (send.state, send.since) = (state, now);
        }
    }

    fn put(&mut self, event: Event) {
        self.learn(self.now, &event);
        self.out.push((self.now, event));
    }

    /// The program has started, and the record is read. What had left and has
    /// no answer never gets one now.
    pub fn start(&mut self, now: u64, version: &str) {
        self.now = self.now.max(now);
        let version = version.to_string();
        self.put(Event::Start { version });
        for send in self.numbers(|send| send.state == State::Left) {
            self.put(Event::Unclear { send });
        }
        self.tick(now);
    }

    fn numbers(&self, which: impl Fn(&Send) -> bool) -> Vec<u64> {
        let all = self.sends.iter().filter(|(_, send)| which(send));
        all.map(|(number, _)| *number).collect()
    }

    /// Time has passed. The clock of a computer may jump back; this one does not.
    pub fn tick(&mut self, now: u64) {
        self.now = self.now.max(now);
        let now = self.now;
        let old = |send: &Send, most: u64| now - send.since > most;
        for send in self.numbers(|send| match send.state {
            State::Waits => old(send, WAITS_MOST),
            State::LetGo => old(send, YES_HOLDS),
            _ => false,
        }) {
            self.put(Event::Over { send });
        }
        for send in self.numbers(|send| send.state == State::Left && old(send, ANSWER_MOST)) {
            self.put(Event::Unclear { send });
        }
        self.sends
            .retain(|_, send| !(send.has_ended() && now - send.since > KEEPS));
    }

    /// Those that wait for the owner, the oldest first.
    pub fn waiting(&self) -> impl Iterator<Item = (&u64, &Send)> {
        self.sends
            .iter()
            .filter(|(_, send)| send.state == State::Waits)
    }

    /// The amounts of a place that were let go in the last 24 hours, over all sandboxes.
    pub fn total(&self, place: &str) -> u64 {
        let today = |went: u64| self.now - went < DAY;
        let counts =
            |send: &&Send| send.place == place && send.counts() && send.went.is_some_and(today);
        let amounts = self.sends.values().filter(counts);
        amounts.fold(0, |total, send| {
            total.saturating_add(send.amount.unwrap_or(0))
        })
    }

    /// What `may_send` asks.
    fn facts(&self, by: &Caller, rules: &Rules, request: &Request, sum: &str) -> Facts {
        let (mut once_same, mut once_other, mut unclear) = (None, None, None);
        let (mut unseen, mut alike) = (None, None);
        let site = |what: &str| what.split('/').take(3).collect::<Vec<_>>().join("/");
        for (number, send) in &self.sends {
            let number = *number as u32;
            let same = send.sum == sum;
            // As in version 1 it does not matter which sandbox has used the value.
            let same_once = request.once.is_some()
                && send.once == request.once
                && site(&send.what) == site(&request.what);
            if send.is_unclear(self.now) && (same || same_once) {
                unclear = unclear.or(Some(number));
            } else if send.counts() && send.state != State::Unclear && same_once {
                let once = if same {
                    &mut once_same
                } else {
                    &mut once_other
                };
                once.get_or_insert(number);
            }
            if send.sandbox != by.sandbox || !send.counts() {
                continue;
            }
            if same && send.is_open() {
                unseen = unseen.or(Some(number));
            }
            // Many programs send several things to one address at the same time.
            // So one that is on its way does not count, but one with a problem does.
            let stuck = send.is_unclear(self.now)
                || matches!(send.state, State::Waits | State::LetGo)
                || matches!(send.state, State::Answered { told: false, .. });
            if !same && stuck && send.address() == address(&request.what) {
                alike = alike.or(Some(number));
            }
        }
        let mine = |(_, send): &(&u64, &Send)| send.sandbox == by.sandbox;
        Facts {
            is_read: request.is_read,
            form_ok: true,
            amount: request.amount.unwrap_or(0),
            total: self.total(&rules.place),
            has_read: 0,
            once_same,
            once_other,
            twin_unseen: unseen,
            twin_unclear: unclear.filter(|_| !cfg!(feature = "bad_unclear")),
            looks_like: alike,
            waiting: self.waiting().filter(mine).count() as u32,
            record_nearly_full: false,
        }
    }

    /// A sandbox wants this request to leave.
    pub fn ask(&mut self, now: u64, by: &Caller, rules: &Rules, request: &Request) -> Answer {
        self.tick(now);
        let sum = sum(&request.bytes);
        let mine = |send: &Send| send.sandbox == by.sandbox && send.sum == sum;
        // It comes again, and the first one has no answer: that one has failed
        // for the agent, and nobody knows what the server has done.
        let late = |send: &Send| self.now - send.since > COPY_WITHIN;
        for send in self.numbers(|send| mine(send) && send.state == State::Left && late(send)) {
            self.put(Event::Unclear { send });
        }
        // The owner has said no, and the agent does not know it yet.
        let dropped = |send: &Send| mine(send) && send.state == State::Dropped { told: false };
        if let Some(send) = self.numbers(dropped).first() {
            return self.pick_up(now, *send, &by.request);
        }
        let facts = self.facts(by, rules, request, &sum);
        let checked = checks::Rules {
            on: true,
            read: rules.read,
            send: rules.send,
            only_after: u64::MAX,
            day_limit: rules.day_limit.unwrap_or(u64::MAX),
        };
        let why = match checks::may_send(&checked, &facts) {
            Verdict::Go if request.is_read => {
                self.put(Event::Read {
                    sandbox: by.sandbox.clone(),
                    place: rules.place.clone(),
                    what: request.what.clone(),
                    size: request.bytes.len() as u64,
                });
                return Answer::Pass(None);
            }
            // The rule wants to count, and there is nothing to count.
            Verdict::Go if rules.amount.is_some() && request.amount.is_none() => {
                if facts.waiting >= checks::MAX_WAITING {
                    return too_many();
                }
                Some(Why::NoAmount)
            }
            Verdict::Go => None,
            Verdict::Answered(send) => return self.pick_up(now, send as u64, &by.request),
            Verdict::Refuse(checks::Why::LooksLike(send)) => {
                if facts.waiting >= checks::MAX_WAITING {
                    return too_many();
                }
                Some(Why::LooksLike(send as u64))
            }
            Verdict::Hold(why) => Some(match why {
                checks::Why::MaybeDone(send) => Why::MayHaveDone(send as u64),
                checks::Why::OverLimit => Why::OverLimit,
                _ => Why::AskFirst,
            }),
            Verdict::Refuse(why) => {
                return match why {
                    checks::Why::TooManyWait => too_many(),
                    checks::Why::OnceUsed(send) => {
                        refuse(format!("idempotency_key_was_used_for_send_{send}"))
                    }
                    _ if request.is_read => refuse("reading_is_closed_here".into()),
                    _ => refuse("sending_is_closed_here".into()),
                };
            }
        };
        let send = self.next + 1;
        self.put(Event::Ask {
            send,
            sandbox: by.sandbox.clone(),
            name: by.name.clone(),
            program: by.program.clone(),
            place: rules.place.clone(),
            what: request.what.clone(),
            sum,
            size: request.bytes.len() as u64,
            once: request.once.clone(),
            amount: request.amount,
            no_amount: rules.amount.is_some() && request.amount.is_none() && !request.is_read,
            limit: rules.day_limit,
            why,
        });
        self.pick_up(now, send, &by.request)
    }

    /// The sandbox asks for this send. If it was let go, it leaves now, and
    /// never again.
    pub fn pick_up(&mut self, now: u64, send: u64, request: &str) -> Answer {
        self.tick(now);
        let Some(state) = self.sends.get(&send).map(|send| send.state) else {
            return refuse(format!("send_{send}_is_forgotten_ask_again"));
        };
        match state {
            State::Waits => Answer::Wait(send),
            State::LetGo => {
                // The broken build `bad_twice` does not use up the yes.
                if cfg!(feature = "bad_twice") {
                    return Answer::Pass(Some(send));
                }
                let request = request.to_string();
                self.put(Event::Leaves { send, request });
                Answer::Pass(Some(send))
            }
            State::Left => refuse(format!("already_on_its_way_as_{send}")),
            State::Unclear => refuse(format!("send_{send}_has_left_without_an_answer_ask_again")),
            State::Answered { status, told } => {
                if !told {
                    self.put(Event::Told { send });
                }
                refuse(format!("already_sent_as_{send}_and_answered_{status}"))
            }
            State::Dropped { told } => {
                if !told {
                    self.put(Event::Told { send });
                }
                refuse(format!("the_owner_said_no_to_{send}"))
            }
            State::Over => refuse(format!("send_{send}_has_waited_too_long_ask_again")),
        }
    }

    /// The owner lets it go. False: it does not wait any more.
    pub fn yes(&mut self, now: u64, send: u64) -> bool {
        self.decide(now, send, Event::Yes { send })
    }

    pub fn no(&mut self, now: u64, send: u64) -> bool {
        self.decide(now, send, Event::No { send })
    }

    fn decide(&mut self, now: u64, send: u64, event: Event) -> bool {
        self.tick(now);
        let waits = self.waiting().any(|(number, _)| *number == send);
        if waits {
            self.put(event);
        }
        waits
    }

    /// The server has answered, and all of the answer is there.
    pub fn answered(&mut self, now: u64, send: u64, status: u16, size: u64, sum: String) {
        self.tick(now);
        let state = self.sends.get(&send).map(|send| send.state);
        // It may come later than everybody has thought.
        if matches!(state, Some(State::Left | State::Unclear)) {
            self.put(Event::Answer {
                send,
                status,
                size,
                sum,
            });
        }
    }

    /// The sandbox has all of the answer.
    pub fn told(&mut self, now: u64, send: u64) {
        self.tick(now);
        let state = self.sends.get(&send).map(|send| send.state);
        if matches!(state, Some(State::Answered { told: false, .. })) {
            self.put(Event::Told { send });
        }
    }

    /// The same request in the past, for the card: number, time and state.
    pub fn earlier(&self, send: u64) -> impl Iterator<Item = (u64, &Send)> {
        let sum = self.sends.get(&send).map(|send| send.sum.as_str());
        let all = self.sends.range(..send);
        all.filter(move |(_, older)| older.has_left() && Some(older.sum.as_str()) == sum)
            .map(|(number, older)| (*number, older))
    }
}

fn too_many() -> Answer {
    refuse("too_many_requests_wait_for_the_owner".into())
}
