//! The words about places and sends (contract, 10.5 and 12.2): what may leave,
//! what has left, what waits, and what became of the requests of a command.

use crate::words::{Facts, LINE_MOST, PART_MOST, TEXT_MOST, cut, one_line};
use abi::kinds::{fate, say};
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use rt::Get;

/// Numbers and texts of one send in a REPLY (section 11).
const NUMBERS: usize = 5;
const TEXTS: usize = 4;
/// The most bytes of all places together in `status`.
const PLACES_MOST: usize = 4_000;
/// The most bytes of a request in the answer to `sent N`. The answer from outside gets the rest.
const ASKED_MOST: usize = 3_000;

/// One send, as a REPLY tells it.
struct Send {
    number: u64,
    state: u8,
    step: u64,
    repeats: u64,
    amount: u64,
    place: String,
    /// `POST /pay`
    title: String,
    /// The first line of what came back.
    first: String,
    why: String,
}

/// Sends of a REPLY: how many there are, and the newest ones.
pub struct Sends {
    count: u64,
    list: Vec<Send>,
}

impl Send {
    /// `send 7 to bank, 12.34`
    fn name(&self) -> String {
        let (number, place) = (self.number, &self.place);
        match self.amount {
            0 => format!("send {number} to {place}"),
            amount => format!("send {number} to {place}, {}", money(amount)),
        }
    }

    /// How it stands with it, in a few words.
    fn state(&self) -> String {
        let (words, more) = match self.state {
            say::WAITS => ("waits for the owner", &self.why),
            say::LET_GO => ("stands in line", &String::new()),
            say::LEFT => ("is on its way", &String::new()),
            say::COMPLETE => ("answered", &self.first),
            say::NEVER_LEFT => ("never left", &self.why),
            say::UNCLEAR => ("may have been sent", &self.why),
            say::DROPPED => ("the owner said no", &String::new()),
            say::WITHDRAWN => ("taken back", &String::new()),
            _ => ("nobody knows this state", &String::new()),
        };
        match more.is_empty() {
            true => String::from(words),
            false => format!("{words}: {more}"),
        }
    }

    /// `send 7 to bank, 12.34 (answered: HTTP/1.1 200 OK)`
    fn short(&self) -> String {
        format!("{} ({})", self.name(), self.state())
    }

    /// `step 12`, or the tool.
    fn from(&self) -> String {
        match self.step {
            0 => String::from("the tool send"),
            step => format!("step {step}"),
        }
    }

    fn line(&self) -> String {
        format!("{}, from {}, {}", self.short(), self.from(), self.title)
    }
}

impl Sends {
    pub fn is_empty(&self) -> bool {
        self.list.is_empty()
    }

    /// All in one line: `send 7 to bank, 12.34 (answered: HTTP/1.1 200 OK); send 8 ...`
    pub fn short(&self) -> String {
        self.names(|_| true)
    }

    /// Those that have left or may have.
    pub fn left(&self) -> String {
        self.names(|send| send.state != say::WAITS)
    }

    /// Those that wait for the owner.
    pub fn waiting(&self) -> String {
        self.names(|send| send.state == say::WAITS)
    }

    fn names(&self, which: impl Fn(&Send) -> bool) -> String {
        let names = self.list.iter().filter(|send| which(send));
        let names: Vec<String> = names.map(Send::short).collect();
        cut(&names.join("; "), PART_MOST)
    }

    /// One line for each, the newest last.
    pub fn lines(&self) -> String {
        let lines = self.list.iter().map(|send| format!("\n  {}", send.line()));
        let more = self.count.saturating_sub(self.list.len() as u64);
        let more = match more {
            0 => String::new(),
            more => format!("\n  ({more} older ones are not listed. Use sent with their number)"),
        };
        more + &lines.collect::<String>()
    }
}

impl Facts<'_> {
    /// The send whose numbers begin at `n` and whose texts begin at `t`.
    fn send(&self, n: usize, t: usize) -> Send {
        let short = |at: usize| cut(&one_line(self.t(t + at)), 200);
        // The words on the card speak to the owner.
        let why = match short(3) {
            why if why == "you said: ask me first" => "the owner wants to see it first".into(),
            why => why,
        };
        Send {
            number: self.n(n),
            state: self.n(n + 1) as u8,
            step: self.n(n + 2),
            repeats: self.n(n + 3),
            amount: self.n(n + 4),
            place: short(0),
            title: short(1),
            first: short(2),
            why,
        }
    }

    /// A list of sends: how many there are, how many are named here, and these.
    /// Gives also where the numbers behind it begin.
    pub fn sends(&self, n: usize, t: usize) -> (Sends, usize) {
        let there = self.all(n + 2).len() / NUMBERS;
        let here = there.min(self.n(n + 1) as usize);
        let one = |i| self.send(n + 2 + i * NUMBERS, t + i * TEXTS);
        let (count, list) = (self.n(n), (0..here).map(one).collect());
        (Sends { count, list }, n + 2 + here * NUMBERS)
    }

    /// `sent` without a number.
    pub fn sent(&self) -> String {
        let (sends, _) = self.sends(0, 0);
        match sends.count {
            0 => String::from("this world has asked to send nothing yet"),
            count => {
                let lines = sends.lines();
                format!("{count} in all, the newest last:{lines}")
            }
        }
    }

    /// The answer of `send`, `wait`, `withdraw` and `sent N`.
    pub fn about_send(&self) -> String {
        let send = self.send(1, 1);
        let (name, number, why) = (send.name(), send.number, &send.why);
        // Of `sent N`: the request, then the answer. Of the others: only the answer.
        let full = self.n(0) as u8 == say::IN_FULL;
        let (asked, came) = match full {
            true => (self.t(5), self.t(6)),
            false => (&b""[..], self.t(5)),
        };
        let why = match why.is_empty() {
            true => String::new(),
            false => format!(": {why}"),
        };
        let mut text = match send.state {
            say::WAITS => format!(
                "held: {name} waits for the owner{why}. Nothing has left. Use wait with {number}, or take it back with withdraw"
            ),
            say::COMPLETE => format!("answered: {name}"),
            say::NEVER_LEFT => format!("never left: {name}{why}. You can ask for it again"),
            say::UNCLEAR => format!(
                "unclear: {name} may have been sent, and nobody knows its end{why}. Look at the place itself whether it was done. The same request again has to wait for the owner"
            ),
            say::DROPPED => format!("the owner said no: {name} does not leave"),
            say::WITHDRAWN => format!("taken back: {name} does not leave"),
            _ => format!("on its way: {name} has no answer yet. Use wait with {number}"),
        };
        if self.n(0) as u8 == say::OLDER {
            let older = format!(
                "This is send {number} from {}. Nothing new has left",
                send.from()
            );
            let again = match send.state {
                say::COMPLETE => {
                    ". To send it once more on purpose, use a new `once` value, or ask again if it has none"
                }
                _ => "",
            };
            text = format!("{older}{again}.\n{text}");
        }
        if full {
            text += &format!("\nasked by {}", send.from());
            if send.repeats != 0 {
                text += &format!(". It repeats send {}, whose end is not known", send.repeats);
            }
            text += &part("what was asked:", asked, ASKED_MOST);
        }
        text += &match full && !came.is_empty() {
            true => part(
                "what came back:",
                came,
                TEXT_MOST.saturating_sub(text.len()),
            ),
            false => part("", came, TEXT_MOST.saturating_sub(text.len())),
        };
        text
    }

    /// The four lines for a request of the agent that the door has refused.
    pub fn refused(&self) -> String {
        let send = self.n(1);
        let next = match self.n(0) as u8 {
            1 | 2 => "ask status which places there are and what each one allows",
            4 | 12 => "ask status what the place wants, and send again with the right values",
            5 => &format!("look at it with sent {send}. For something new use a new `once` value"),
            11 => "use wait, or take some back with withdraw",
            13 => "wait for their answers, then call it again",
            15 => "read with a program in the world, for example wget -q -O- http://HOST/PATH",
            _ => "tell the owner",
        };
        let nothing = "nothing. Nothing has left";
        self.four(&one_line(self.t(1)), nothing, next)
    }

    pub fn is_too_late(&self) -> bool {
        self.n(0) as u8 == say::TAKEN_BACK && self.n(2) as u8 != say::WITHDRAWN
    }

    /// `withdraw` came too late.
    pub fn not_waiting(&self) -> String {
        let send = self.send(1, 1);
        let why = format!("{} does not wait", send.short());
        let next = format!("look at it with sent {}", send.number);
        self.four(&why, "nothing", &next)
    }

    /// Under the result of a step: one line for each request of its command
    /// that did not simply go out and come back (10.5).
    pub fn events(&self, n: usize, t: usize) -> String {
        let count = self.all(n).len() / 2;
        let one = |i: usize| {
            let (what, number) = (self.n(n + 2 * i) as u8, self.n(n + 2 * i + 1));
            let [place, why] = [0, 1].map(|at| cut(&one_line(self.t(t + 2 * i + at)), 300));
            let name = match number {
                0 => format!("a request to {place}"),
                number => format!("send {number} to {place}"),
            };
            let because = match why.is_empty() {
                true => String::new(),
                false => format!(" ({why})"),
            };
            match what {
                fate::HELD => format!(
                    "\nheld: {name}. Use wait with {number}, then run the same command again."
                ),
                fate::REFUSED => format!("\nrefused: {name}{because}. Nothing has left."),
                fate::LOOKS_LIKE => format!(
                    "\nrefused: a request to {place}, because {why}. Look at it with sent. If you want to send something else, run the command again."
                ),
                fate::DONE => {
                    format!("\nanswered from the record: {name}. It did not leave again.")
                }
                fate::NEVER_LEFT => format!("\nnever left: {name}{because}."),
                fate::UNCLEAR if number == 0 => {
                    format!("\ncut off: the answer to {name} is not complete{because}.")
                }
                _ => format!("\nunclear: {name} may have been sent{because}."),
            }
        };
        let lines: String = (0..count).map(one).collect();
        cut(&lines, 2 * LINE_MOST)
    }

    /// The places for `status`: each with its rules, and then what was read so
    /// far. `n`: their count, then three numbers for each. Gives also where
    /// the numbers behind them begin.
    pub fn places(&self, n: usize, t: usize) -> (String, usize) {
        let count = (self.n(n) as usize).min(self.all(n + 1).len() / 3);
        if count == 0 {
            let none = "places: none. So nothing can leave this computer";
            return (String::from(none), n + 1);
        }
        let all: Vec<Option<Place>> = (0..count).map(|i| Place::read(self.t(t + i))).collect();
        let mut text = String::from("places:");
        let mut read = Vec::new();
        for (i, place) in all.iter().enumerate() {
            let [has_key, was_read, total] = [1, 2, 3].map(|at| self.n(n + 3 * i + at));
            let line = match place {
                None => String::from("a place that cannot be read"),
                Some(place) => place.line(has_key != 0, total, &all),
            };
            if text.len() + line.len() > PLACES_MOST {
                text += &format!("\n  and {} more", count - i);
                break;
            }
            text += &format!("\n  {line}");
            let was_read = place.iter().filter(|_| was_read != 0);
            read.extend(was_read.map(|place| &place.name[..]));
        }
        let read = match read.is_empty() {
            true => String::from("nothing"),
            false => cut(&read.join(", "), PART_MOST),
        };
        (format!("{text}\nread so far: {read}"), n + 1 + 3 * count)
    }
}

/// A place, from the body of its RULE record (10.1), as far as the agent wants to know it.
struct Place {
    number: u8,
    on: bool,
    name: String,
    host: String,
    read: u8,
    send: u8,
    only_after: u64,
    day_limit: u64,
    wants_key: bool,
    /// Where the form goes, or empty; and its fields in words.
    form: String,
    fields: Vec<String>,
}

impl Place {
    fn read(body: &[u8]) -> Option<Place> {
        let m = [&[0; 8], body].concat(); // as a message without kind and id
        let (_, _, mut get) = Get::open(&m)?;
        let text = |get: &mut Get| {
            let text = core::str::from_utf8(get.str(m.len())?).ok()?;
            Some(String::from(text))
        };
        let (number, on) = (get.u8()?, get.u8()? == 1);
        let (name, host, _port) = (text(&mut get)?, text(&mut get)?, get.u16()?);
        text(&mut get)?;
        get.raw(1 + 32)?;
        let (read, send, only_after) = (get.u8()?, get.u8()?, get.u64()?);
        let (day_limit, wants_key) = (get.u64()?, !text(&mut get)?.is_empty());
        text(&mut get)?;
        let (form, count) = (text(&mut get)?, get.u16()?);
        let (mut fields, mut has_amount) = (Vec::new(), false);
        for _ in 0..count {
            let (name, kind) = (text(&mut get)?, get.u8()?);
            let (most, choices) = (get.u32()?, text(&mut get)?);
            has_amount |= kind == 1;
            fields.push(match kind {
                1 => format!("{name} (like 12.34, at most {})", money(most as u64)),
                2 => format!("{name} (text, at most {most} bytes)"),
                3 => format!("{name} (one of: {})", choices.replace('\n', ", ")),
                _ => format!("{name} (a new name for each new send)"),
            });
        }
        Some(Place {
            number,
            on,
            name,
            host,
            read,
            send,
            only_after,
            // Without an amount nothing is added up, so there is no limit to speak of.
            day_limit: if has_amount { day_limit } else { u64::MAX },
            wants_key,
            form,
            fields,
        })
    }

    /// `bank, http://bank.test/: reading is free; sending is free up to 100.00 a day, ...`
    fn line(&self, has_key: bool, total: u64, all: &[Option<Place>]) -> String {
        let (name, host) = (&self.name, &self.host);
        if !self.on {
            return format!("{name}: switched off");
        }
        let mode = |mode| match mode {
            0 => "closed",
            1 => "each time a question for the owner",
            _ => "free",
        };
        let (read, send) = (mode(self.read), mode(self.send));
        let mut text = format!("{name}, http://{host}/: reading is {read}; sending is {send}");
        if self.send == 2 {
            if self.day_limit != u64::MAX {
                let (limit, total) = (money(self.day_limit), money(total));
                text += &format!(" up to {limit} a day, {total} so far");
            }
            if self.only_after != u64::MAX {
                let may = all.iter().flatten();
                let may = may.filter(|place| self.only_after >> (place.number & 63) & 1 == 1);
                let may: Vec<&str> = may.map(|place| &place.name[..]).collect();
                text += &match may.is_empty() {
                    true => String::from(", as long as nothing was read"),
                    false => format!(", as long as nothing else than {} was read", may.join(", ")),
                };
            }
        }
        if !self.form.is_empty() {
            text += &format!(
                ". It takes only its form, from the tool send, with these fields: {}",
                self.fields.join(", ")
            );
        }
        if self.wants_key && !has_key {
            text += ". The owner has not typed its key yet, so nothing goes there";
        }
        cut(&one_line(text.as_bytes()), PART_MOST)
    }
}

/// Text from outside under a line of its own, cut to a length.
fn part(title: &str, text: &[u8], most: usize) -> String {
    if text.is_empty() {
        return String::new();
    }
    let text = String::from_utf8_lossy(text);
    let most = most.saturating_sub(title.len() + 60);
    let end = match text.len() > most {
        true => "\n[... the rest is left out here ...]",
        false => "",
    };
    let line = if title.is_empty() { "" } else { "\n" };
    let text = &text[..text.floor_char_boundary(most)];
    format!("{line}{title}\n{text}{end}")
}

/// Cents as `12.34`.
fn money(cents: u64) -> String {
    format!("{}.{:02}", cents / 100, cents % 100)
}
