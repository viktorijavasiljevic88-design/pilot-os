//! The way of a request to a sender and of its answer back (contract, 10.4,
//! 10.5 and section 11). Nothing happens here before its record is on the
//! disk: the numbers of the records say so (`is_written`).

use super::sends::{Asked, Asker, State, is_written};
use super::{Door, EVENTS_MOST, Out, SECOND};
use crate::places::{Place, Request};
use abi::kinds::{fate, history, say, sender, world as kind};
use abi::rec::{self, COMPLETE, NEVER_LEFT, OF_READ, OF_SEND, UNCLEAR};
use abi::{MSG_MAX, REQUEST_MAX, SENDER, W_HISTORY, W_SENDER, W_WORLD};
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use checks::{Verdict, Why, may_send};
use core::mem::take;
use rt::{Get, Put};
use sha2::{Digest, Sha256};

pub(super) const SENDERS: usize = 4;
/// So many senders one world uses at the same time, and so many more of its
/// requests wait (section 11, "Fair shares").
const AT_ONCE: usize = 3;
const WAIT_MOST: usize = 64;
/// The door ends an exchange in which nothing moves for so long.
const SILENT: u64 = 180 * SECOND;

/// How far a request is.
#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum Stage {
    /// In line for a free sender.
    #[default]
    Line,
    /// Its sender gets it when READ or SENDING is on the disk.
    Soon,
    /// Its sender works on it.
    At,
    /// It has ended. Who listens hears it when ANSWER is on the disk.
    Over,
}

/// One request on its way, from the line to its end.
#[derive(Default)]
pub(super) struct Exchange {
    pub world: usize,
    pub place: u8,
    /// Whose result says how it ended. 0: nobody's.
    pub step: u32,
    /// A read, or the send with this number. A read gets its number when it leaves the line.
    pub of: u8,
    pub number: u32,
    /// The program that reads the answer, by the id of its ASK.
    pub ear: Option<u32>,
    pub stage: Stage,
    /// The record that must be on the disk before it goes on.
    pub no: u64,
    /// Its sender, the id of the JOB, and when something came the last time.
    pub at: usize,
    job: u32,
    heard: u64,
    request: Vec<u8>,
    /// What has come: the first bytes (of a send), how many in all, and their sum.
    kept: Vec<u8>,
    bytes: u64,
    sum: Sha256,
    /// How it has ended.
    pub result: u8,
    pub why: String,
}

/// Who wants to hear how it stands with a send.
pub(super) enum Ear {
    /// A program, by the id of its ASK.
    Program(u32),
    /// The agent: the id of its TOOL, the call for people (`wait 7`), and how
    /// long it waits for the end of the send.
    Agent(u32, Vec<u8>, u64),
}

pub(super) enum What {
    /// How it stands with this send: `say::ANSWER`, `IN_FULL`, `OLDER` or `TAKEN_BACK`.
    Send(u32, u8),
    Refused(Reason),
}

/// Somebody who waits for word.
pub(super) struct Tell {
    pub by: Asker,
    pub ear: Ear,
    pub what: What,
    /// This record must be on the disk first.
    pub after: u64,
    /// The REPLAY that is on its way, and the texts that have come from the record.
    pub asked: u32,
    pub texts: Vec<Vec<u8>>,
}

/// Why something does not leave: a number for the port, the send that it is
/// about, and the words for the card, the record and the agent.
type Reason = (u8, u32, String);

/// What an ASK says about a request: the new send or 0, the verdict, `other` and why.
type Said<'a> = (u32, u8, u32, &'a str);

pub(super) fn too_many() -> Reason {
    let why = format!("{WAIT_MOST} requests of this world are on their way already");
    (13, 0, why)
}

impl Door {
    fn reason(&self, why: Why, alike: &[u32]) -> Reason {
        let (number, words) = match why {
            Why::NotListed => (1, "this place is not in the list, or it is switched off"),
            Why::Closed => (2, "this place is closed for this kind of request"),
            Why::RecordFull => (3, "this world has used 90% of its part of the record"),
            Why::BadForm => (4, "this place takes only its form, from the tool send"),
            Why::AskFirst => (8, "you said: ask me first"),
            Why::OverLimit => (10, "over the day limit"),
            Why::TooManyWait => (11, "32 requests of this world wait for the owner already"),
            Why::OnceUsed(n) => {
                return (
                    5,
                    n,
                    format!("this value of once was already used by send {n}"),
                );
            }
            Why::MaybeDone(n) => return (6, n, format!("send {n} may already have done this")),
            Why::LooksLike(n) => {
                let all: Vec<String> = alike.iter().take(20).map(u32::to_string).collect();
                return (7, n, format!("it looks like send {}", all.join(", ")));
            }
            Why::HasRead(places) => return (9, 0, format!("has read {}", self.names(places))),
        };
        (number, 0, String::from(words))
    }

    /// The names of places, one bit for each.
    pub(super) fn names(&self, places: u64) -> String {
        let there = |place: &&Place| places >> place.number & 1 == 1;
        let names = self.places.values().filter(there);
        let names: Vec<&str> = names.map(|place| &place.name[..]).collect();
        names.join(", ")
    }

    pub(super) fn name(&self, place: u8) -> &str {
        self.places.get(&place).map_or("", |place| &place.name)
    }

    /// Do as many requests of this world wait as may?
    pub(super) fn is_busy(&self, w: usize) -> bool {
        let in_line = |x: &&Exchange| x.world == w && x.sender().is_none();
        let line = self.exchanges.iter().filter(in_line).count();
        let tells = self.tells.iter().filter(|tell| tell.by.world == w);
        line + tells.count() >= WAIT_MOST
    }

    /// The decision about a request (10.2), and what follows from it.
    pub(super) fn ask(&mut self, by: Asker, ear: Ear, place: u8, request: Result<Request, String>) {
        let (at, request) = match (self.places.get(&place), request) {
            (Some(at), Ok(request)) => (at, request),
            (Some(_), Err(why)) => return self.refuse(by, ear, place, (12, 0, why), 0),
            (None, _) => {
                let why = self.reason(Why::NotListed, &[]);
                return self.refuse(by, ear, place, why, 0);
            }
        };
        let (facts, alike) = self.facts(&by, at, &request);
        let verdict = may_send(&at.rules, &facts);
        let keyless = !at.key_header.is_empty() && at.sealed.is_none();
        let why = match verdict {
            Verdict::Refuse(why) => self.reason(why, &alike),
            _ if self.is_busy(by.world) => too_many(),
            Verdict::Go | Verdict::Hold(_) if keyless => (
                14,
                0,
                String::from("the owner has not typed the key of this place yet"),
            ),
            _ if request.is_read && matches!(ear, Ear::Agent(..)) => {
                (15, 0, String::from("this request only reads"))
            }
            _ => (0, 0, String::new()),
        };
        if why.0 != 0 {
            // Only two kinds of a refusal are recorded, and once per step (10.2).
            let again = match verdict {
                Verdict::Refuse(Why::LooksLike(n)) => self.was_asked(n, &by, rec::VERDICT_REFUSED),
                Verdict::Refuse(Why::TooManyWait) => {
                    self.worlds[by.world].known.refused == Some(by.step)
                }
                _ => true,
            };
            let ask = (0, rec::VERDICT_REFUSED, why.1, &why.2[..]);
            let after = if again {
                0
            } else {
                self.log_ask(&by, place, ask, None)
            };
            return self.refuse(by, ear, place, why, after);
        }
        let (verdict, other, why) = match (verdict, &ear) {
            (Verdict::Answered(send), _) => {
                let waits = self.sends[&send].state == State::Waits;
                let (ear, verdict) = match waits {
                    true => (ear.at_once(), rec::VERDICT_HOLD),
                    false => (ear, rec::VERDICT_ANSWERED),
                };
                let again = waits && self.was_asked(send, &by, verdict);
                let ask = (0, verdict, send, "");
                let after = if again {
                    0
                } else {
                    self.log_ask(&by, place, ask, None)
                };
                let tell = Tell::new(by, ear, What::Send(send, say::OLDER), after);
                return self.tells.push(tell);
            }
            // "It never writes words of its own into the middle of an answer" (section 11).
            (_, Ear::Program(id)) if by.has_some() => return self.hang_up(by.world, *id, UNCLEAR),
            (Verdict::Go, Ear::Program(id)) if request.is_read => {
                let mut x = Exchange::new(OF_READ, by.world, place, by.step, Some(*id));
                x.request = request.bytes;
                return self.exchanges.push(x);
            }
            (Verdict::Hold(why), _) => {
                let (_, other, why) = self.reason(why, &[]);
                (rec::VERDICT_HOLD, other, why)
            }
            _ => (rec::VERDICT_GO, 0, String::new()),
        };
        let send = self.sends.last_key_value().map_or(1, |(last, _)| last + 1);
        let after = self.log_ask(&by, place, (send, verdict, other, &why), Some(&request));
        let goes = verdict == rec::VERDICT_GO;
        let ear = match ear {
            Ear::Program(id) if goes => return self.leaves(send, after, by.step, Some(id)),
            ear if goes => ear,
            ear => ear.at_once(),
        };
        // The broken build `bad_hold` sends what must wait at once (T12).
        if goes || cfg!(feature = "bad_hold") {
            self.leaves(send, after, by.step, None);
        }
        self.tells
            .push(Tell::new(by, ear, What::Send(send, say::ANSWER), after));
    }

    /// Has this step got this verdict about that send before? Once is enough for the record (9.2).
    fn was_asked(&self, send: u32, by: &Asker, verdict: u8) -> bool {
        let mine = (by.world, by.step, verdict);
        let same = |ask: &Asked| (ask.world as usize, ask.step, ask.verdict) == mine;
        let send = self.sends.get(&send);
        send.is_some_and(|send| send.asks.iter().any(same))
    }

    /// ASK (9.2).
    fn log_ask(&mut self, by: &Asker, place: u8, said: Said, request: Option<&Request>) -> u64 {
        let (send, verdict, other, why) = said;
        let m = histfmt::Put::new().u32(send).u8(by.world as u8).u8(place);
        let m = m.u32(by.step).u8(verdict).u32(other).str(why.as_bytes());
        let m = match request {
            Some(new) => m.u64(new.amount).str(new.once.as_bytes()).str(&new.bytes),
            None => m.u64(0).str(b"").str(b""),
        };
        self.log(by.world as u8, rec::ASK, m.done())
    }

    fn refuse(&mut self, by: Asker, ear: Ear, place: u8, why: Reason, after: u64) {
        self.happened(by.world, by.step, fate_of(why.0), why.1, place, &why.2);
        self.tells
            .push(Tell::new(by, ear, What::Refused(why), after));
    }

    /// One line under the result of the step whose command asked (10.5).
    fn happened(&mut self, w: usize, step: u32, what: u8, number: u32, place: u8, why: &str) {
        if step == rec::STEP_OF_TOOL {
            return;
        }
        let event = (what, number, Vec::from(self.name(place)), Vec::from(why));
        let events = &mut self.worlds[w].events;
        let mine = events.entry(step).or_default();
        if mine.len() < EVENTS_MOST {
            mine.push(event);
        }
        // The oldest steps are forgotten first.
        if events.len() > EVENTS_MOST {
            events.pop_first();
        }
    }

    // --- the senders ---------------------------------------------------------

    /// A send may go, and stands in line for a free sender.
    pub(super) fn leaves(&mut self, number: u32, after: u64, step: u32, ear: Option<u32>) {
        let send = &self.sends[&number];
        let mut x = Exchange::new(OF_SEND, send.world as usize, send.place, step, ear);
        (x.number, x.no) = (number, after);
        self.exchanges.push(x);
    }

    /// Does what the disk and the senders allow now.
    pub(super) fn work(&mut self) {
        let (clock, goes) = (self.clock(), self.open && self.lost.is_none());
        let mut i = 0;
        while let Some(x) = self.exchanges.get(i) {
            match x.stage {
                Stage::Soon if goes && is_written(x.no) => self.job(i),
                Stage::At if clock >= x.heard + SILENT => {
                    self.finish(i, UNCLEAR, "nothing moved for 180 seconds");
                }
                Stage::Over if is_written(x.no) => {
                    let x = self.exchanges.remove(i);
                    self.over(x);
                    continue;
                }
                _ => {}
            }
            i += 1;
        }
        while goes && self.next_leaves() {}
        for tell in take(&mut self.tells) {
            let left = self.tell(tell);
            self.tells.extend(left);
        }
    }

    /// The next request in line gets a free sender. False: there is none, or no request.
    fn next_leaves(&mut self) -> bool {
        let all = &self.exchanges;
        let free = |at: &usize| !all.iter().any(|x| x.sender() == Some(*at));
        let used = |w| {
            all.iter()
                .filter(|x| x.world == w && x.sender().is_some())
                .count()
        };
        // Its record is on the disk, or goes there together with the next one.
        let ready = |x: &Exchange| is_written(x.no) || self.to.goes_with(x.no, x.world as u8);
        let next = |x: &Exchange| x.stage == Stage::Line && ready(x) && used(x.world) < AT_ONCE;
        let (Some(at), Some(i)) = ((0..SENDERS).find(free), all.iter().position(next)) else {
            return false;
        };
        let x = &mut self.exchanges[i];
        let world = x.world as u8;
        let no = if x.of == OF_SEND {
            let (number, send) = (x.number, self.sends.get_mut(&x.number));
            // Its SENDING makes the door forget the request.
            x.request = send.map(|send| take(&mut send.request)).unwrap_or_default();
            self.log(world, rec::SENDING, number.to_le_bytes().to_vec())
        } else if cfg!(feature = "bad_unlogged") && x.request.starts_with(b"HEAD ") {
            0 // this broken build does not record them (T17)
        } else {
            self.reads += 1;
            x.number = self.reads;
            let m = histfmt::Put::new().u32(x.number).u8(world).u8(x.place);
            let m = m.str(&x.request).done();
            self.log(world, rec::READ, m)
        };
        let x = &mut self.exchanges[i];
        (x.stage, x.no, x.at) = (Stage::Soon, no, at);
        // The broken build `bad_send_first` does not wait for the record (T08).
        if cfg!(feature = "bad_send_first") {
            self.job(i);
        }
        true
    }

    /// JOB: from here on the request may have left.
    fn job(&mut self, i: usize) {
        let clock = self.clock();
        let x = &mut self.exchanges[i];
        let request = take(&mut x.request);
        let pieces = self
            .places
            .get(&x.place)
            .and_then(|place| Some((place, place.pieces(&request)?)));
        let Some((place, (head, key_line, body))) = pieces else {
            return self.finish(i, NEVER_LEFT, "the door cannot read its own request");
        };
        let (host, addr) = (place.host.as_bytes(), place.addr.as_bytes());
        let key = place.sealed.as_deref().unwrap_or(b"");
        let job = self.to.ask(W_SENDER + x.at as u32, sender::JOB, |m| {
            let m = m.u8(place.number).str(host).u16(place.port).str(addr);
            let m = m.u8(place.trust).raw(&place.pin).str(head);
            m.str(key_line).str(key).str(body)
        });
        (x.stage, x.job, x.heard) = (Stage::At, job, clock);
    }

    /// PART and END of sender `s`.
    pub(super) fn sender_says(&mut self, s: usize, m: &[u8]) -> Option<()> {
        let (what, id, mut get) = Get::open(m)?;
        let clock = self.clock();
        let from = |x: &Exchange| (x.stage, x.at, x.job) == (Stage::At, s, id);
        let i = self.exchanges.iter().position(from)?;
        if what == sender::PART {
            let data = get.str(MSG_MAX)?;
            get.end()?;
            let x = &mut self.exchanges[i];
            x.heard = clock;
            x.bytes += data.len() as u64;
            x.sum.update(data);
            if x.of == OF_SEND {
                let room = REQUEST_MAX - x.kept.len();
                x.kept.extend(data.iter().take(room));
            }
            if let Some(id) = x.ear {
                self.to
                    .send(W_WORLD + x.world as u32, Put::new(kind::PART, id).str(data));
            }
        } else {
            let (result, why) = (get.u8()?, get.str(MSG_MAX)?);
            get.end().filter(|()| what == sender::END)?;
            let why = String::from_utf8_lossy(&why[..why.len().min(200)]);
            self.finish(i, result.min(UNCLEAR), &why);
        }
        Some(())
    }

    /// The kernel has started this sender again, so what it did has no clear end.
    pub(super) fn sender_is_fresh(&mut self, s: usize) {
        let there = |x: &Exchange| (x.stage, x.at) == (Stage::At, s);
        if let Some(i) = self.exchanges.iter().position(there) {
            self.finish(i, UNCLEAR, "the sender broke");
        }
    }

    /// An exchange ends: its sender forgets everything, and ANSWER goes to the disk.
    fn finish(&mut self, i: usize, result: u8, why: &str) {
        let x = &mut self.exchanges[i];
        if x.stage == Stage::At {
            let program = SENDER + x.at as u8;
            self.to.out.push(Out::Reset { program });
            x.result = result;
        } else {
            x.result = NEVER_LEFT; // no sender has seen it
        }
        (x.stage, x.why) = (Stage::Over, String::from(why));
        let sum = take(&mut x.sum);
        let body = answer(x.of, x.number, x.result, x.bytes, sum, &x.kept);
        // A read that has no number yet is not in the record (or the build is broken).
        let (there, world) = (x.number != 0, x.world as u8);
        let no = there.then(|| self.log(world, rec::ANSWER, body));
        self.exchanges[i].no = no.unwrap_or(0);
    }

    /// The end of an exchange is on the disk: now the program and its step hear it.
    fn over(&mut self, x: Exchange) {
        let number = if x.of == OF_SEND { x.number } else { 0 };
        if let Some(send) = self.sends.get_mut(&number) {
            send.why = x.why.clone();
        }
        let what = match x.result {
            NEVER_LEFT => fate::NEVER_LEFT,
            _ => fate::UNCLEAR,
        };
        if x.result != COMPLETE {
            self.happened(x.world, x.step, what, number, x.place, &x.why);
        }
        match x.ear {
            Some(id) if x.result == NEVER_LEFT => self.own(x.world, id, what, number, &x.why),
            Some(id) => self.hang_up(x.world, id, x.result),
            None => {}
        }
    }

    // --- who waits for word ----------------------------------------------------

    /// END for a program: the connection closes.
    fn hang_up(&mut self, w: usize, id: u32, result: u8) {
        self.to
            .send(W_WORLD + w as u32, Put::new(kind::END, id).u8(result));
    }

    /// The door's own answer for a program (10.5). The world kernel makes the words.
    fn own(&mut self, w: usize, id: u32, what: u8, number: u32, text: &str) {
        let m = Put::new(kind::OWN, id).u8(what).u32(number);
        let m = m.str(text.as_bytes());
        self.to.send(W_WORLD + w as u32, m);
    }

    /// Tells somebody what there is to tell. Gives it back if it is not time for it.
    fn tell(&mut self, tell: Tell) -> Option<Tell> {
        if !is_written(tell.after) || tell.asked != 0 {
            return Some(tell);
        }
        let (w, moment) = (tell.by.world, self.worlds[tell.by.world].known.moment);
        match (&tell.ear, &tell.what) {
            (&Ear::Program(id), &What::Send(number, _)) => {
                return self.tell_program(tell, id, number);
            }
            (&Ear::Agent(.., until), &What::Send(number, how)) => {
                return self.tell_agent(tell, until, number, how);
            }
            (Ear::Program(id), _) if tell.by.has_some() => self.hang_up(w, *id, UNCLEAR),
            (Ear::Program(id), What::Refused((why, send, words))) => {
                self.own(w, *id, fate_of(*why), *send, words);
            }
            (Ear::Agent(from, call, _), What::Refused((why, send, words))) => {
                let (facts, texts) = ([*why as u64, *send as u64], [call, words.as_bytes()]);
                self.to.reply(*from, moment, say::REFUSED, &facts, &texts);
            }
        }
        None
    }

    /// A program has asked for something that is an older send.
    fn tell_program(&mut self, mut tell: Tell, id: u32, number: u32) -> Option<Tell> {
        let (w, send) = (tell.by.world, &self.sends[&number]);
        let (what, why) = match send.state {
            State::Waits => (fate::HELD, send.why.clone()),
            _ if !send.has_ended() => return Some(tell),
            State::Complete if tell.texts.is_empty() => {
                tell.asked = self.ask_for(send.answer);
                return Some(tell);
            }
            State::Complete => (fate::DONE, String::new()),
            State::NeverLeft => (fate::NEVER_LEFT, String::from("the request has not left")),
            _ => (fate::UNCLEAR, String::new()),
        };
        // The program goes on where it was, or it hears why it cannot.
        let (place, bytes, had) = (send.place, send.bytes, tell.by.had.unwrap_or(0));
        let whole = |kept: &Vec<u8>| kept.len() as u64 == bytes && had <= bytes;
        self.happened(w, tell.by.step, what, number, place, &why);
        match tell.texts.pop().filter(whole) {
            Some(kept) => {
                let m = Put::new(kind::PART, id).str(&kept[had as usize..]);
                self.to.send(W_WORLD + w as u32, m);
                self.hang_up(w, id, COMPLETE);
            }
            None if what == fate::UNCLEAR || tell.by.has_some() => self.hang_up(w, id, UNCLEAR),
            None => self.own(w, id, what, number, &why),
        }
        None
    }

    /// `send`, `wait`, `withdraw` and `sent N`.
    fn tell_agent(&mut self, mut tell: Tell, until: u64, number: u32, how: u8) -> Option<Tell> {
        let (w, send) = (tell.by.world, &self.sends[&number]);
        let (ended, answer, full) = (send.has_ended(), send.answer, how == say::IN_FULL);
        if !ended && self.clock() < until {
            return Some(tell);
        }
        // What came from outside counts as read once it is shown. `sent` counts for rule 7 too (10.2).
        let own = full && send.world as usize == w;
        let step = if own { self.worlds[w].known.step } else { 0 };
        let news = answer != 0 && self.has_read(w) >> send.place & 1 == 0;
        if news || step != 0 && !self.was_shown(w, send, |at| at == step) {
            let body = histfmt::Put::new().u32(number).u32(step).done();
            tell.after = self.log(w as u8, rec::SHOWN, body);
            return Some(tell);
        }
        // The request, if it is asked for, and the answer stand in the record.
        let own = if full { send.asks[0].no } else { 0 };
        let there = |no: &u64| *no != 0 && is_written(*no);
        let mut texts = [own, answer].into_iter().filter(there);
        if let Some(no) = texts.nth(tell.texts.len()) {
            tell.asked = self.ask_for(no);
            return Some(tell);
        }
        self.show_send(tell, number, how);
        None
    }

    /// REPLAY of one record.
    fn ask_for(&mut self, no: u64) -> u32 {
        self.to
            .ask(W_HISTORY, history::REPLAY, |m| m.u64(no).u32(1))
    }

    /// RECORDS with one record, or None: it cannot be read. The last field of
    /// an ASK is the request, that of an ANSWER what has come back.
    pub(super) fn read_again(&mut self, id: u32, record: Option<(u16, &[u8])>) -> Option<()> {
        let asked = |tell: &&mut Tell| tell.asked == id && id != 0;
        let tell = self.tells.iter_mut().find(asked)?;
        let last = |(kind, body)| {
            let mut get = histfmt::Get(body);
            if kind == rec::ASK {
                get.raw(4 + 1 + 1 + 4 + 1 + 4)?;
                get.str()?;
                get.u64()?;
                get.str()?;
            } else {
                get.raw(1 + 4 + 1 + 8 + 32)?;
            }
            get.str()
        };
        tell.asked = 0;
        tell.texts
            .push(record.and_then(last).unwrap_or(b"").to_vec());
        Some(())
    }

    /// Programs of this world wait no more: this one, or all of them. Their
    /// reads stop, and what has not left will not leave. `back`: the world was
    /// put back, so that is true of the sends of its agent, too (10.5).
    pub(super) fn forget(&mut self, w: usize, one: Option<u32>, back: bool) {
        let gone = |id: &u32| one.is_none_or(|one| one == *id);
        self.tells.retain(|tell| {
            tell.by.world != w || !matches!(&tell.ear, Ear::Program(id) if gone(id))
        });
        for i in (0..self.exchanges.len()).rev() {
            let x = &mut self.exchanges[i];
            if x.world != w || x.ear.take_if(|id| gone(id)).is_none() && !back {
                continue;
            }
            x.step = rec::STEP_OF_TOOL; // the step that asked has ended it itself
            match x.stage {
                Stage::Over => {}
                Stage::Line if x.of == OF_READ => drop(self.exchanges.remove(i)),
                Stage::Line => self.finish(i, NEVER_LEFT, ""),
                _ if x.of == OF_READ => self.finish(i, UNCLEAR, ""),
                _ => {}
            }
        }
    }

    /// The next time at which something of this ends by itself.
    pub(super) fn ends_at(&self) -> u64 {
        let at = self.exchanges.iter().filter(|x| x.stage == Stage::At);
        let until = self.tells.iter().filter_map(|tell| match tell.ear {
            // Who waits for the disk now, does not wait for the time.
            Ear::Agent(.., until) if is_written(tell.after) && tell.asked == 0 => Some(until),
            _ => None,
        });
        let first = at.map(|x| x.heard + SILENT).chain(until).min();
        first.unwrap_or(u64::MAX)
    }
}

impl Ear {
    /// The agent hears at once that its send has to wait for the owner.
    fn at_once(self) -> Ear {
        match self {
            Ear::Agent(from, call, _) => Ear::Agent(from, call, 0),
            ear => ear,
        }
    }
}

impl Exchange {
    /// This send is on its way, but its SENDING is not on the disk yet.
    #[cfg(feature = "bad_total_late")]
    pub fn is_early(&self, send: u32) -> bool {
        let early = match self.stage {
            Stage::Line => true,
            Stage::Soon => !is_written(self.no),
            _ => false,
        };
        (self.of, self.number) == (OF_SEND, send) && early
    }

    fn new(of: u8, world: usize, place: u8, step: u32, ear: Option<u32>) -> Exchange {
        let mut x = Exchange::default();
        (x.of, x.world, x.place, x.step, x.ear) = (of, world, place, step, ear);
        x
    }

    /// The sender that is taken for it.
    fn sender(&self) -> Option<usize> {
        matches!(self.stage, Stage::Soon | Stage::At).then_some(self.at)
    }
}

impl Tell {
    pub fn new(by: Asker, ear: Ear, what: What, after: u64) -> Tell {
        let (asked, texts) = (0, Vec::new());
        Tell {
            by,
            ear,
            what,
            after,
            asked,
            texts,
        }
    }
}

/// A refusal, for a program and for the result of its step.
fn fate_of(why: u8) -> u8 {
    match why {
        7 => fate::LOOKS_LIKE,
        _ => fate::REFUSED,
    }
}

/// The body of an ANSWER record (9.2).
pub(super) fn answer(
    of: u8,
    number: u32,
    result: u8,
    bytes: u64,
    sum: Sha256,
    kept: &[u8],
) -> Vec<u8> {
    let m = histfmt::Put::new().u8(of).u32(number).u8(result).u64(bytes);
    m.raw(&sum.finalize()).str(kept).done()
}
