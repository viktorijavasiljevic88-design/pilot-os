//! What has left, what waits, and what a world has seen of it (contract,
//! 10.2, 10.6, 10.7). All of it comes from the record, by `learn.rs`: at the
//! start and later the same way. The decision itself is `checks::may_send`.
//! Here are the facts that it needs.

use super::{Door, SECOND};
use crate::places::{Place, Request};
use abi::rec;
use alloc::string::String;
use alloc::vec::Vec;
use checks::Facts;
use sha2::{Digest, Sha256};

const DAY: u64 = 24 * 60 * 60 * SECOND;

/// Record numbers from here on are no real ones: the record is still on its
/// way to the disk. They are above all others, because it is the newest.
pub(super) const ON_ITS_WAY: u64 = 1 << 63;

/// 10.4: what this record allows may happen now. 0 = there is no such record.
pub(super) fn is_written(no: u64) -> bool {
    no < ON_ITS_WAY
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum State {
    /// For the owner.
    #[default]
    Waits = 1,
    /// By a rule or by the owner. No sender has it yet.
    LetGo,
    /// SENDING is in the record, and nobody knows its end yet.
    Left,
    Complete,
    NeverLeft,
    Unclear,
    Dropped,
    Withdrawn,
}

/// An ASK about a send: its own, or a later one that led to it.
pub(super) struct Asked {
    /// The number of its record.
    pub no: u64,
    pub world: u8,
    /// The step whose command asked; 0 = the agent's `send` tool.
    pub step: u32,
    pub verdict: u8,
}

/// One send, or a read that had to wait for the owner (10.5).
#[derive(Default)]
pub(super) struct Sent {
    pub world: u8,
    pub place: u8,
    pub state: State,
    pub sum: [u8; 32],
    /// The sum of method and path up to `?`: what rule 7 calls the address.
    address: [u8; 32],
    pub once: String,
    pub amount: u64,
    /// Why it waits, for the owner; after its end why it ended so. Empty if there is no reason.
    pub why: String,
    /// The first one is its own.
    pub asks: Vec<Asked>,
    /// When it was let go. From then on it counts in the total.
    pub went: Option<u64>,
    /// The unclear send that this one repeats (rule 6), 0 = none.
    pub repeats: u32,
    /// The owner has let a repeat of this unclear send go: nothing is unclear any more.
    pub settled: bool,
    /// When `sent` showed it to the agent: the number of the record, and the newest step of its world.
    pub shown: Option<(u64, u32)>,
    /// The number of its ANSWER record, 0 = none, and how many bytes came back.
    pub answer: u64,
    pub bytes: u64,
    /// The whole request, as long as it may still go to a sender.
    pub request: Vec<u8>,
    /// For people: `POST /pay`, and the first line that came back.
    pub title: Vec<u8>,
    pub first: Vec<u8>,
}

/// Who asks.
#[derive(Clone, Copy)]
pub(super) struct Asker {
    pub world: usize,
    /// 0 = the agent's `send` tool.
    pub step: u32,
    /// So many bytes of the answer the program has from before a put-back.
    pub had: Option<u64>,
}

impl Asker {
    pub fn new(world: usize, step: u32, had: Option<u64>) -> Asker {
        Asker { world, step, had }
    }

    /// Then the door writes no words of its own to it (section 11).
    pub fn has_some(&self) -> bool {
        self.had.is_some_and(|had| had > 0)
    }
}

pub(super) fn sum(bytes: &[u8]) -> [u8; 32] {
    Sha256::digest(bytes).into()
}

/// The first line of a request or an answer, cut to a length that fits on the screen.
pub(super) fn first_line(bytes: &[u8]) -> Vec<u8> {
    let line = bytes.split(|c| b"\r\n".contains(c)).next().unwrap_or(b"");
    line[..line.len().min(100)].to_vec()
}

/// `POST /pay` of a request, for people.
pub(super) fn title(request: &[u8]) -> Vec<u8> {
    let line = first_line(request);
    line.strip_suffix(b" HTTP/1.1").unwrap_or(&line).to_vec()
}

fn address(request: &[u8]) -> [u8; 32] {
    let end = request.iter().position(|c| *c == b'?' || *c == b'\r');
    let line = &request[..end.unwrap_or(request.len())];
    sum(line.strip_suffix(b" HTTP/1.1").unwrap_or(line))
}

impl Sent {
    pub fn new(world: u8, place: u8, request: &[u8]) -> Sent {
        Sent {
            world,
            place,
            sum: sum(request),
            address: address(request),
            request: request.to_vec(),
            title: title(request),
            ..Sent::default()
        }
    }

    /// Rule 7 ignores what was dropped, withdrawn or never left. Rules 4 and 5
    /// also ignore what has an unclear end.
    fn counts(&self) -> bool {
        !matches!(
            self.state,
            State::Dropped | State::Withdrawn | State::NeverLeft
        )
    }

    fn is_clear(&self) -> bool {
        self.counts() && self.state != State::Unclear
    }

    /// May its server have done something, and nobody knows it?
    pub fn is_unclear(&self) -> bool {
        self.state == State::Unclear && !self.settled
    }

    /// It has left, or it may have.
    pub fn has_left(&self) -> bool {
        matches!(self.state, State::Left | State::Complete | State::Unclear)
    }

    /// Its end is known and on the disk.
    pub fn has_ended(&self) -> bool {
        let open = matches!(self.state, State::Waits | State::LetGo | State::Left);
        !open && is_written(self.answer)
    }

    /// Has this world asked for it? Then its agent may see it.
    pub fn is_of(&self, world: usize) -> bool {
        self.asks.iter().any(|ask| ask.world as usize == world)
    }
}

impl Door {
    /// 10.6: is this record in the list of a world, so of the time that it remembers?
    pub(super) fn in_list(&self, world: usize, no: u64) -> bool {
        let (mut backs, mut cut) = (&self.worlds[world].known.backs[..], u64::MAX);
        loop {
            backs = &backs[..backs.partition_point(|(back, _)| *back <= cut)];
            match backs.split_last() {
                _ if no > cut => return false,
                Some(((back, to), older)) if no < *back => (cut, backs) = (*to, older),
                _ => return true,
            }
        }
    }

    /// 10.6: has this world seen how this send ended?
    fn seen(&self, world: usize, send: &Sent) -> bool {
        let halfway = &self.worlds[world].known.halfway;
        send.asks.iter().any(|ask| {
            let told = match ask.verdict {
                rec::VERDICT_GO | rec::VERDICT_ANSWERED => true,
                verdict => verdict == rec::VERDICT_HOLD && ask.step == rec::STEP_OF_TOOL,
            };
            // The broken build `bad_halfway` forgets that a command was stopped half way (T12).
            let whole = !halfway.contains(&ask.step) || cfg!(feature = "bad_halfway");
            ask.world as usize == world && told && whole && self.in_list(world, ask.no)
        })
    }

    /// Has `sent` shown it to the agent, and this world has not been put back
    /// to before that? `when` looks at the newest step at that time.
    pub(super) fn was_shown(&self, w: usize, send: &Sent, when: impl Fn(u32) -> bool) -> bool {
        let shown = |(no, step): (u64, u32)| when(step) && self.in_list(w, no);
        send.shown.is_some_and(shown)
    }

    /// Rule 5 after a put-back: the send whose answer the program was reading.
    fn asked_before(&self, by: &Asker, sum: &[u8; 32]) -> Option<u32> {
        // The broken build `bad_again` ignores `had` (T13).
        by.had.filter(|_| !cfg!(feature = "bad_again"))?;
        let mine = |ask: &Asked| {
            let told = matches!(ask.verdict, rec::VERDICT_GO | rec::VERDICT_ANSWERED);
            let same = ask.world as usize == by.world && ask.step == by.step;
            (told && same && self.in_list(by.world, ask.no)).then_some(ask.no)
        };
        let newest = |(number, send): (&u32, &Sent)| {
            let same = send.sum == *sum && send.is_clear();
            let asked = send.asks.iter().filter_map(mine).max();
            asked.filter(|_| same).map(|no| (no, *number))
        };
        let asked = self.sends.iter().filter_map(newest).max();
        asked.map(|(_, number)| number)
    }

    /// 10.7: the amounts of a place that were let go in the last 24 hours, over all worlds.
    pub(super) fn total(&self, place: u8, _world: usize) -> u64 {
        let counts = |(_number, send): &(&u32, &Sent)| {
            let today = |went| self.now.1.saturating_sub(went) < DAY;
            let left = send.state != State::NeverLeft;
            // Broken builds (T14): `bad_total` has a total for each world, and
            // `bad_total_late` counts a payment only when its SENDING is on the disk.
            #[cfg(feature = "bad_total")]
            let left = left && send.world as usize == _world;
            #[cfg(feature = "bad_total_late")]
            let left = left && !self.exchanges.iter().any(|x| x.is_early(**_number));
            send.place == place && left && send.went.is_some_and(today)
        };
        let sends = self.sends.iter().filter(counts);
        sends.fold(0, |total, (_, send)| total.saturating_add(send.amount))
    }

    /// The label (10.7): the places that somebody has read, one bit for each.
    pub(super) fn has_read(&self, _world: usize) -> u64 {
        // The broken build `bad_label_world` has a label for each world (T16).
        #[cfg(feature = "bad_label_world")]
        return self.label[_world];
        #[cfg(not(feature = "bad_label_world"))]
        self.label.iter().fold(0, |all, label| all | label)
    }

    pub(super) fn waiting(&self) -> impl Iterator<Item = (&u32, &Sent)> {
        let all = self.sends.iter();
        all.filter(|(_, send)| send.state == State::Waits)
    }

    /// Those of one world.
    pub(super) fn waits(&self, w: usize) -> impl Iterator<Item = u32> {
        let mine = self
            .waiting()
            .filter(move |(_, send)| send.world as usize == w);
        mine.map(|(number, _)| *number)
    }

    /// Everything that `may_send` asks, and all sends that this one looks like.
    pub(super) fn facts(&self, by: &Asker, place: &Place, request: &Request) -> (Facts, Vec<u32>) {
        let (w, sum, address) = (by.world, sum(&request.bytes), address(&request.bytes));
        let (mut unclear, mut once_same, mut once_other) = (None, None, None);
        let (mut unseen, mut alike) = (None, Vec::new());
        let all = self.sends.iter();
        for (number, send) in all.filter(|(_, send)| send.place == place.number) {
            let same = send.sum == sum;
            let same_once = !request.once.is_empty() && send.once == request.once;
            if send.is_unclear() && (same || same_once) {
                unclear = unclear.or(Some(*number));
            } else if send.is_clear() && same_once {
                let once = if same {
                    &mut once_same
                } else {
                    &mut once_other
                };
                once.get_or_insert(*number);
            }
            if !send.counts() || !send.is_of(w) {
                continue;
            }
            let seen = self.seen(w, send);
            if same && send.is_clear() && (send.state == State::Waits || !seen) {
                unseen = unseen.or(Some(*number));
            }
            if !same && send.address == address && !seen && by.step != rec::STEP_OF_TOOL {
                // This same step has asked for it, or the agent has looked at
                // it before this step: they know of that one.
                let own = |ask: &Asked| {
                    let mine = ask.world as usize == w && ask.step == by.step;
                    mine && ask.verdict != rec::VERDICT_REFUSED && self.in_list(w, ask.no)
                };
                if !send.asks.iter().any(own) && !self.was_shown(w, send, |step| step < by.step) {
                    alike.push(*number);
                }
            }
        }
        let facts = Facts {
            is_read: request.is_read,
            form_ok: request.form_ok,
            amount: request.amount,
            total: self.total(place.number, w),
            has_read: self.has_read(w),
            once_same,
            once_other,
            twin_unseen: self.asked_before(by, &sum).or(unseen),
            twin_unclear: unclear,
            looks_like: alike.first().copied(),
            waiting: self.waits(w).count() as u32,
            record_nearly_full: self.full[w] >= 90,
        };
        (facts, alike)
    }

    /// The sends of a world that left after a moment that it has gone back
    /// to, so it does not remember them. `since`: the record of that moment.
    pub(super) fn left_since(&self, w: usize, since: u64) -> impl Iterator<Item = u32> {
        let sends = self.sends.iter().filter(move |(_, send)| {
            let asked = send.asks.first().map_or(0, |ask| ask.no);
            let undone = asked > since && !self.in_list(w, asked);
            send.world as usize == w && send.has_left() && undone
        });
        sends.map(|(number, _)| *number)
    }
}
