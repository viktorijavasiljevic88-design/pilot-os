//! What the owner sees and decides (contract, section 11, "Door and screen",
//! and 13.1): the strip, the lists, the card of a send that waits, and the keys.

use super::learn::{Line, RUNS, Read};
use super::sends::{Sent, State, is_written};
use super::{Back, Door, Out};
use crate::places::{Place, money};
use abi::kinds::{say, screen};
use abi::rec::{self, BY_AGENT, BY_OWNER};
use abi::{MSG_MAX, W_SCREEN, WHO_FLOOR};
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use checks::Mode;
use rt::{Get, Put};

/// How many lines of a list fit on the screen (rows 4 to 45).
const PAGE_LINES: usize = 42;
/// From so many percent on the strip says how full the record is (9.6).
const WARN_AT: u8 = 70;

/// What the screen asked for (SHOW). It gets it now and after every change.
pub(super) struct Shows {
    view: u8,
    first: u32,
    key: u32,
}

/// A line of the view Record: what went out, was done, or came in.
enum Entry<'a> {
    Out(u32, &'a Sent),
    Done(&'a Line),
    In(&'a Read),
}

impl Door {
    pub(super) fn screen_says(&mut self, m: &[u8]) -> Option<()> {
        let (what, _, mut get) = Get::open(m)?;
        match what {
            screen::SHOW => {
                let (view, first, _world, key) = (get.u8()?, get.u32()?, get.u8()?, get.u32()?);
                get.end()?;
                self.shows = (1..=4)
                    .contains(&view)
                    .then_some(Shows { view, first, key });
                self.shown[1].clear();
            }
            screen::WANTGO => {
                let stops = get.u32()?;
                get.end()?;
                // A G from before the last F12 counts no more.
                if !self.open && self.going.is_none() && stops == self.stops {
                    let no = self.log(WHO_FLOOR, rec::GO, Vec::new());
                    self.going = Some(((no >> 16) as u32, stops));
                }
            }
            screen::RELEASE => {
                let (number, sum) = (get.u32()?, get.raw(32)?);
                get.end()?;
                let is_it = |send: &&Sent| send.state == State::Waits && send.sum == sum;
                if self.sends.get(&number).filter(is_it).is_some() {
                    let no = self.decide(number, rec::RELEASE, BY_OWNER);
                    self.leaves(number, no, rec::STEP_OF_TOOL, None);
                    self.said(&format!("send {number} may go"));
                } else {
                    self.said(&format!(
                        "send {number} is not what the card showed: nothing was done"
                    ));
                }
            }
            screen::DROP => {
                let number = get.u32()?;
                get.end()?;
                self.sends
                    .get(&number)
                    .filter(|send| send.state == State::Waits)?;
                self.decide(number, rec::DROP, BY_OWNER);
                self.said(&format!("send {number} is dropped"));
            }
            screen::SETKEY => {
                let (number, sealed) = (get.u8()?, get.str(MSG_MAX)?);
                get.end()?;
                let place = self
                    .places
                    .get(&number)
                    .filter(|place| !place.key_header.is_empty())?;
                let text = format!("the key for {} is kept", place.name);
                let body = histfmt::Put::new().u8(number).str(sealed).done();
                self.log(WHO_FLOOR, rec::KEY, body);
                self.said(&text);
            }
            screen::CLEAR => {
                get.end()?;
                self.log(WHO_FLOOR, rec::CLEAR, Vec::new());
                self.said("what has been read is cleared");
            }
            screen::BACKTO => {
                let (w, to) = (get.u8()?, get.u32()?);
                get.end()?;
                let world = self.worlds.get_mut(w as usize).filter(|world| world.here)?;
                world.backs.push_back(Back::new(to, BY_OWNER, b"", None));
            }
            _ => return None,
        }
        Some(())
    }

    /// DECIDE: what becomes of a send that waits.
    pub(super) fn decide(&mut self, number: u32, what: u8, by: u8) -> u64 {
        let who = if by == BY_AGENT {
            self.sends[&number].world
        } else {
            WHO_FLOOR
        };
        let body = histfmt::Put::new().u32(number).u8(what).u8(by);
        self.log(who, rec::DECIDE, body.done())
    }

    fn said(&mut self, text: &str) {
        self.to
            .send(W_SCREEN, Put::new(screen::SAID, 0).str(text.as_bytes()));
    }

    /// PLACE for each place that needs a key: the screen seals the key for it.
    pub(super) fn show_places(&mut self) {
        for place in self
            .places
            .values()
            .filter(|place| !place.key_header.is_empty())
        {
            let m = Put::new(screen::PLACE, 0).u8(place.number);
            let m = m.str(place.name.as_bytes()).str(place.host.as_bytes());
            self.to
                .send(W_SCREEN, m.u16(place.port).u8(place.trust).raw(&place.pin));
        }
    }

    /// The most important thing that the strip has no field for (section 11).
    fn alert(&self) -> String {
        if let Some(text) = &self.lost {
            return text.clone();
        }
        let here = || self.worlds.iter().filter(|world| world.here);
        for world in here() {
            let text = match world.stopped {
                None => continue,
                Some(say::DAMAGED) => "IS DAMAGED",
                Some(say::NO_ROOM) => "IS STOPPED: ITS RECORD IS FULL",
                Some(say::BROKE) => "BROKE 3 TIMES: IT STAYS STOPPED",
                Some(_) => "IS STOPPED: IT CANNOT GO BACK",
            };
            return format!("WORLD {} {text}", world.number);
        }
        for world in here() {
            if let Some(bad) = world.known.damaged {
                let (number, now) = (world.number, world.known.moment);
                return format!("WORLD {number} IS AT {now}: MOMENT {bad} IS DAMAGED");
            }
        }
        // Only what has become unclear since the last start (10.5).
        let unclear = |send: &&Sent| send.is_unclear() && send.answer > self.boot;
        if let Some((number, _)) = self.sends.iter().find(|(_, send)| unclear(send)) {
            return format!("SEND {number} MAY HAVE BEEN SENT");
        }
        for (part, full) in self.full.iter().enumerate().rev() {
            match part {
                _ if *full < WARN_AT => {}
                2 => return format!("THE LAST PART OF THE RECORD IS {full}% FULL"),
                w => return format!("WORLD {w} HAS USED {full}% OF ITS RECORD"),
            }
        }
        String::new()
    }

    /// The totals of the last 24 hours (10.7): `bank 12.34 of 100.00`.
    fn totals(&self) -> String {
        let one = |place: &Place| {
            let (total, limit) = (self.total(place.number, 0), place.rules.day_limit);
            let name = &place.name;
            match limit {
                u64::MAX if total == 0 => None,
                u64::MAX => Some(format!("{name} {}", money(total))),
                limit => Some(format!("{name} {} of {}", money(total), money(limit))),
            }
        };
        let places = self.places.values().filter(|place| place.has_amount());
        places.filter_map(one).collect::<Vec<_>>().join(", ")
    }

    /// Sends STRIP, and the page or card that the screen shows, if they say something new.
    pub(super) fn show(&mut self) {
        let page = self.shows.as_ref().map(|shows| self.page(shows));
        for (i, m) in [Some(self.strip()), page].into_iter().enumerate() {
            if let Some(m) = m.filter(|m| *m != self.shown[i]) {
                self.shown[i] = m.clone();
                let wire = W_SCREEN;
                self.to.out.push(Out::Msg { wire, m });
            }
        }
    }

    fn strip(&self) -> Vec<u8> {
        let here = self.worlds.iter().rposition(|world| world.here);
        let worlds = &self.worlds[..here.map_or(0, |last| last + 1)];
        let (code, waits) = (&self.to.code, self.waiting().count() as u16);
        let m = Put::new(screen::STRIP, 0).u64(self.starts).u8(self.older);
        let m = m.u64(code.0).raw(&code.1).u16(waits);
        let mut m = m.u16(worlds.len() as u16);
        for world in worlds {
            let known = &world.known;
            let time = known.moments.get(&known.moment).map_or(0, |at| at.time);
            m = m.u8(world.look as u8).u32(known.step);
            m = m.u32(known.moment).u64(time);
        }
        let (totals, alert) = (self.totals(), self.alert());
        m.str(totals.as_bytes()).str(alert.as_bytes()).done()
    }

    /// PAGE, or CARD for a send that waits. The newest line comes first, so
    /// line 0 is always the newest.
    fn page(&self, shows: &Shows) -> Vec<u8> {
        let (first, key) = (shows.first as usize, shows.key);
        let mut lines: Vec<(u8, u32, Vec<u8>)> = Vec::new();
        let total = match shows.view {
            1 => {
                let mut all = Vec::new();
                for world in &self.worlds {
                    let mut no = 0;
                    for line in &world.known.list {
                        // A step that runs stands on top. What is not in the
                        // record stands behind the line before it.
                        let at = if line.how == RUNS { u64::MAX } else { line.no };
                        no = no.max(at);
                        all.push((no, world.number, line));
                    }
                }
                all.sort_by_key(|(no, ..)| *no);
                for (_, w, line) in all.iter().rev().skip(first).take(PAGE_LINES) {
                    lines.push((*w, line.moment.unwrap_or(u32::MAX), line.shown()));
                }
                all.len() as u32
            }
            2 => {
                if let Some(card) = self.card(key) {
                    return card;
                }
                let there = |(_, send): &(&u32, &Sent)| is_written(send.asks[0].no);
                let all: Vec<(&u32, &Sent)> = self.waiting().filter(there).collect();
                for (number, send) in all.iter().rev().skip(first).take(PAGE_LINES) {
                    lines.push((send.world, **number, self.line(**number, send)));
                }
                all.len() as u32
            }
            3 => {
                let one = |place: &Place| (u8::MAX, place.number as u32, self.about_place(place));
                lines.extend(self.places.values().skip(first).take(PAGE_LINES).map(one));
                self.places.len() as u32
            }
            _ => {
                let out = self.sends.iter().filter(|(_, send)| send.has_left());
                let out = out
                    .map(|(number, send)| (send.asks[0].no, send.world, Entry::Out(*number, send)));
                let done = self.worlds.iter().flat_map(|world| {
                    let steps = world.known.list.iter().filter(|line| line.step > 0);
                    steps.map(|line| (line.no, world.number, Entry::Done(line)))
                });
                let read = self.came_in.iter();
                let read = read.map(|read| (read.no, read.world, Entry::In(read)));
                let there = |(no, ..): &(u64, u8, Entry)| *no != 0 && is_written(*no);
                let mut all: Vec<_> = out.chain(done).chain(read).filter(there).collect();
                all.sort_unstable_by_key(|(no, ..)| core::cmp::Reverse(*no));
                for (no, w, entry) in all.iter().skip(first).take(PAGE_LINES) {
                    let (what, line) = match entry {
                        Entry::Out(number, send) => (b"out   ", self.line(*number, send)),
                        Entry::Done(line) => (b"done  ", line.shown()),
                        Entry::In(read) => (b"in    ", read.shown(self.name(read.place))),
                    };
                    lines.push((*w, *no as u32, [what, &line[..]].concat()));
                }
                all.len() as u32
            }
        };
        let m = Put::new(screen::PAGE, 0).u8(shows.view).u32(shows.first);
        let mut m = m.u32(total).u16(lines.len() as u16);
        for (w, key, line) in lines {
            m = m.u8(w).u32(key).str(&line);
        }
        m.done()
    }

    /// One send in a list: `send 7     bank      12.34  waits     POST /pay  over the day limit`.
    fn line(&self, number: u32, send: &Sent) -> Vec<u8> {
        let how = match send.state {
            State::Waits => "waits",
            State::LetGo => "may go",
            State::Left => "on its way",
            State::Complete => "answered",
            State::NeverLeft => "never left",
            State::Unclear => "UNCLEAR",
            State::Dropped => "dropped",
            State::Withdrawn => "withdrawn",
        };
        let (name, amount) = (self.name(send.place), money(send.amount));
        let start = format!("send {number:<6} {name:<12} {amount:>10}  {how:<10} ").into_bytes();
        let more = match send.state {
            State::Waits => send.why.as_bytes(),
            _ => &send.first,
        };
        [&start[..], &send.title, b"  ", more].concat()
    }

    /// One place: where it is, its rules, its key, and what has happened there.
    fn about_place(&self, place: &Place) -> Vec<u8> {
        let mode = |mode| match mode {
            _ if !place.rules.on => "off",
            Mode::Closed => "closed",
            Mode::Hold => "ask me",
            Mode::Free => "free",
        };
        let key = match (&place.key_header[..], &place.sealed) {
            ("", _) => "no key",
            (_, None) => "KEY IS MISSING",
            (_, Some(_)) => "has its key",
        };
        let read = self.has_read(0) >> place.number & 1;
        let read = ["", "has been read"][read as usize];
        let (name, server) = (&place.name, format!("{}:{}", place.host, place.port));
        let (read_mode, send_mode) = (mode(place.rules.read), mode(place.rules.send));
        let line = format!(
            "{name:<12} {server:<28} read: {read_mode:<7} send: {send_mode:<7} {key:<15}{read}"
        );
        line.into_bytes()
    }

    /// CARD: everything the owner needs to decide about a send that waits.
    fn card(&self, number: u32) -> Option<Vec<u8>> {
        let waits = |send: &&Sent| send.state == State::Waits && is_written(send.asks[0].no);
        let send = self.sends.get(&number).filter(waits)?;
        let place = self.places.get(&send.place)?;
        let before = self.waiting().filter(|(other, _)| **other <= number);
        let (nth, all) = (before.count() as u16, self.waiting().count() as u16);
        let server = format!("{}:{}", place.host, place.port);
        let read = self.names(self.has_read(send.world as usize));
        let m = Put::new(screen::CARD, 0).u32(number).u16(nth).u16(all);
        let m = m.u8(send.world).str(place.name.as_bytes());
        let m = m.str(server.as_bytes()).str(send.why.as_bytes());
        let m = m.u64(send.amount).u64(self.total(place.number, 0));
        let m = m.u64(place.rules.day_limit);
        let m = m.str(place.key_header.as_bytes()).str(read.as_bytes());
        Some(m.raw(&send.sum).str(&send.request).done())
    }
}
