//! The words of an answer (contract, 12.2).
//!
//! The door decides, and gives only facts: a REPLY has the number of what
//! there is to say (`abi::kinds::say`), numbers and texts. Here they become
//! sentences. So the words are no part of the trusted floor. A wrong one can
//! mislead an agent, but it lets nothing out and changes nothing.
//!
//! Nothing here is trusted, and nothing here can panic: a number or a text
//! that is missing counts as 0 or as empty. `sends.rs` has the words about
//! places and sends.

use abi::kinds::{port, say, tool};
use abi::rec::{self, KEPT_NOTHING};
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use rt::Get;

/// The most bytes of the text of an answer (12.2).
const ANSWER_MOST: usize = 8_000;
/// What is left of that for the words, before the last line.
pub(crate) const TEXT_MOST: usize = 7_900;
/// One part of an answer whose length somebody else chose: a command, a note, a list of jobs.
pub(crate) const PART_MOST: usize = 1_000;
/// The most bytes of one line of an error.
pub(crate) const LINE_MOST: usize = 1_500;
/// The first bytes of a long output that are always shown (8.8: 2,000).
const HEAD: usize = 2_000;

const NOTHING: &str = "nothing";
const NOT_STARTED: &str = "nothing. It was not started";
const AGAIN: &str = "call it again if you still want it";
const OWNER: &str = "tell the owner";

/// A REPLY of the door, in words.
pub struct Reply {
    pub id: u32,
    pub ok: bool,
    pub moment: u32,
    pub text: String,
    /// The last line of an answer that is no error: the moment and the record code.
    pub last: String,
}

/// The facts of a REPLY.
pub(crate) struct Facts<'a> {
    numbers: Vec<u64>,
    texts: Vec<&'a [u8]>,
}

/// Reads a REPLY (section 11). None: it is none.
pub fn read(m: &[u8]) -> Option<Reply> {
    let (port::REPLY, id, mut get) = Get::open(m)? else {
        return None;
    };
    let (ok, moment, code_no) = (get.u8()?, get.u32()?, get.u64()?);
    let code = u64::from_be_bytes(get.raw(8)?.try_into().ok()?);
    let what = get.u16()?;
    let numbers = (0..get.u16()?).map(|_| get.u64()).collect::<Option<_>>()?;
    let texts = (0..get.u16()?).map(|_| get.str(abi::MSG_MAX));
    let texts = texts.collect::<Option<_>>()?;
    get.end()?;
    let facts = Facts { numbers, texts };
    // `withdraw` can come too late. Then the door tells only how it stands.
    let late = what == say::SEND && facts.is_too_late();
    let (ok, text) = match late {
        true => (false, facts.not_waiting()),
        false => (ok != 0, facts.words(what)),
    };
    // An error has exactly four lines and no moment (12.2).
    let last = match (ok, code_no) {
        (false, _) => String::new(),
        (_, 0) => format!("[moment {moment}, no record]"),
        _ => format!("[moment {moment}, record {code_no}-{code:016x}]"),
    };
    Some(Reply {
        id,
        ok,
        moment,
        text,
        last,
    })
}

impl Reply {
    /// The whole answer, as the agent gets it.
    pub fn whole(self) -> String {
        let mut text = self.text;
        text.truncate(text.floor_char_boundary(ANSWER_MOST - 1 - self.last.len()));
        if !self.last.is_empty() && !text.is_empty() && !text.ends_with('\n') {
            text.push('\n');
        }
        text + &self.last
    }
}

impl Facts<'_> {
    pub fn n(&self, at: usize) -> u64 {
        self.numbers.get(at).copied().unwrap_or(0)
    }

    /// The numbers from `at` on.
    pub fn all(&self, at: usize) -> &[u64] {
        self.numbers.get(at..).unwrap_or(&[])
    }

    pub fn t(&self, at: usize) -> &[u8] {
        self.texts.get(at).copied().unwrap_or(b"")
    }

    /// A text as one line, cut to a length.
    fn line(&self, at: usize) -> String {
        cut(&one_line(self.t(at)), PART_MOST)
    }

    /// The four lines of every error. The first text of the facts is the name of the call.
    pub fn four(&self, why: &str, changed: &str, next: &str) -> String {
        let line = |text: &str| cut(&one_line(text.as_bytes()), LINE_MOST);
        format!(
            "failed: {}\nwhy: {}\nchanged: {}\nnext: {}",
            cut(&one_line(self.t(0)), 200),
            line(why),
            line(changed),
            line(next),
        )
    }

    fn words(&self, what: u16) -> String {
        match what {
            say::STATUS => self.status(),
            say::STEPS => self.steps(),
            say::RESULT => self.result(),
            say::BACK => self.back(),
            say::SEND => self.about_send(),
            say::SENDS => self.sent(),
            say::REFUSED => self.refused(),
            say::NO_SEND => {
                let why = format!("this world has no send {}", self.n(0));
                self.four(&why, NOTHING, "use sent without a number: it lists them")
            }
            say::FAILED => {
                let next = match self.n(0) as u8 {
                    tool::READ => "look at its folder with run, for example ls -la",
                    tool::WRITE => "check the path and the text, then call write again",
                    tool::JOB => "look at the numbers with steps",
                    _ => "check \"dir\". If the system is damaged, use back: steps lists moments",
                };
                self.four(&one_line(self.t(1)), NOTHING, next)
            }
            say::NO_WORLD => {
                let why = format!("this PC has no world {}", self.n(0));
                self.four(&why, NOTHING, "use the agent port of world 0")
            }
            say::TOO_MANY_BACKS => {
                let why = format!("{} calls of back wait already", self.n(0));
                self.four(&why, NOTHING, "wait for their answers")
            }
            say::TOO_MANY_STEPS => {
                let why = format!("{} steps wait in line already", self.n(0));
                let next = "wait for their answers, then call it again";
                self.four(&why, NOTHING, next)
            }
            say::NO_ANSWER => {
                let [grace, limit, step, good] = [0, 1, 2, 3].map(|at| self.n(at));
                let why =
                    format!("the world gave no answer {grace} s after the limit of {limit} s");
                let changed = format!("not known. If the command still runs, it is job {step}");
                let next = format!("ask status, or go back to moment {good} with back");
                self.four(&why, &changed, &next)
            }
            say::NO_HELLO => {
                let why = "the world says nothing since it was put back";
                self.four(why, NOT_STARTED, "go back to another moment with back")
            }
            say::ANEW => {
                let why = "the world started its talk with the door anew and gives no answer to this step";
                let next = "ask status, or go back to a moment with back";
                self.four(why, "not known", next)
            }
            say::STOPPED_IN_LINE | say::STOPPED_WHILE_IT_RAN => {
                let (why, next) = self.stopped(0, 1);
                let changed = match what {
                    say::STOPPED_IN_LINE => NOT_STARTED,
                    _ => "not known: nothing runs in the world, so nothing can look",
                };
                self.four(&why, changed, next)
            }
            say::NEWS => {
                let who = self.put_back();
                let why = format!("{who} while no step ran, so this call was not done");
                let done = match self.n(2) {
                    0 => String::from("No step is done there."),
                    step => {
                        let (how, what) = (self.line(2), self.line(3));
                        format!("The last step that is done there: step {step}, {how}: {what}.")
                    }
                };
                let (sends, end) = self.sends(3, 4);
                let left = match sends.is_empty() {
                    true => String::new(),
                    false => format!(" Not undone, because it has left: {}.", sends.short()),
                };
                let jobs = jobs(self.all(end));
                let changed = format!("what came after that moment is undone. {done}{left} {jobs}");
                let next = "look what is there, then call it again if you still want it";
                self.four(&why, &changed, next)
            }
            say::BACK_IN_LINE => {
                let why = format!("{} before this step began", self.put_back());
                self.four(&why, NOT_STARTED, AGAIN)
            }
            say::BACK_WHILE_IT_RAN => {
                let why = format!("{} while this step ran", self.put_back());
                let changed = format!(
                    "the world is at moment {} again, and what it did after that is undone. If this step ran at that moment already, it goes on there as a job",
                    self.n(1)
                );
                self.four(&why, &changed, AGAIN)
            }
            say::BROKE_AFTER => {
                let (good, moment) = (self.n(0), self.n(1));
                let why = "the world broke just when this step had ended";
                let changed = format!(
                    "the world goes back to moment {good}, before this step. The state after it is moment {moment}, but it may be broken"
                );
                self.four(why, &changed, AGAIN)
            }
            say::NOT_KEPT => {
                let text = one_line(self.t(1));
                let why = format!("the step ended, but no moment could be kept after it: {text}");
                let changed = "the step did its work, but the world has stopped, and what it did is lost at the next put-back";
                self.four(&why, changed, OWNER)
            }
            say::NOT_BACK => {
                let near: Vec<_> = self.all(1).iter().map(|near| format!("{near}")).collect();
                let next = match self.n(0) {
                    // The disk failed, or the record has no room: no other moment helps.
                    1 | 2 => String::from(OWNER),
                    _ if near.is_empty() => {
                        String::from("ask steps for the moments, and try another one")
                    }
                    _ => format!(
                        "choose one of the moments that are there: {}",
                        near.join(", ")
                    ),
                };
                self.four(&one_line(self.t(1)), NOTHING, &next)
            }
            what => {
                let why = format!("the door says number {what}, and nobody knows what that means");
                self.four(&why, "not known", OWNER)
            }
        }
    }

    /// Why nothing can run in a world, and what helps. `at`: the place of the
    /// reason, the world and the count of breaks; `text`: of what is known of the last break.
    fn stopped(&self, at: usize, text: usize) -> (String, &'static str) {
        let (world, breaks, text) = (self.n(at + 1), self.n(at + 2), self.line(text));
        match self.n(at) as u8 {
            say::BROKE => (
                format!(
                    "world {world} broke {breaks} times and no step was finished in between, so it stays stopped. The last time: {text}"
                ),
                "go back to an older moment with back",
            ),
            say::NO_WAY_BACK => (
                format!("world {world} broke, and its last good moment is damaged on the disk"),
                "go back to another moment with back",
            ),
            say::NO_ROOM => (
                format!(
                    "world {world} has used up its part of the record, so nothing that it does can be kept"
                ),
                OWNER,
            ),
            say::DAMAGED => (
                format!("world {world} is damaged on the disk: none of its moments is whole"),
                OWNER,
            ),
            _ => (format!("nothing runs any more: {text}"), OWNER),
        }
    }

    /// Who has put the world back, and to which moment.
    fn put_back(&self) -> String {
        let who = match self.n(0) as u8 {
            rec::BY_AGENT => String::from("back put the whole world back"),
            rec::BY_OWNER => String::from("the owner put the whole world back"),
            rec::BY_FLOOR => format!("the world broke ({}) and was put back", self.line(1)),
            _ => String::from(
                "Pilot OS was started again, and the world went on from its last moment on the disk: it was put back",
            ),
        };
        format!("{who} to moment {}", self.n(1))
    }

    fn status(&self) -> String {
        let state = match self.n(3) as u8 {
            say::BROKEN => String::from("broken; it goes back by itself"),
            say::STOPPED => {
                let (why, next) = self.stopped(0, 0);
                format!("stopped. {why}. What helps: {next}")
            }
            say::PAUSED => String::from("paused for a moment"),
            say::STARTING => String::from("starting"),
            _ => String::from("running"),
        };
        let [moment, age, newest, step, ran, line] = [4, 5, 6, 7, 8, 9].map(|at| self.n(at));
        let running = match step {
            0 => String::from("no step"),
            step => format!("step {step} for {}: {}", seconds(ran), self.line(1)),
        };
        let (places, end) = self.places(10, 2);
        let (sends, end) = self.sends(end, 2 + self.n(10) as usize);
        let sends = match sends.is_empty() {
            true => String::new(),
            false => format!("\nsends that wait or have no clear end:{}", sends.lines()),
        };
        format!(
            "world {}: {state}\nmoment {moment}, saved {age} s ago; newest step {newest}\nrunning now: {running}\nwaiting in line: {line}\n{}\n{places}{sends}",
            self.n(1),
            jobs(self.all(end)),
        )
    }

    /// From the oldest line to the newest.
    fn steps(&self) -> String {
        let mut lines: Vec<String> = self.texts.iter().map(|line| one_line(line)).collect();
        while lines.iter().map(|line| line.len() + 1).sum::<usize>() > TEXT_MOST {
            lines.remove(0);
        }
        match lines.is_empty() {
            true => {
                let (from, newest) = (self.n(0).max(1), self.n(1));
                format!("no step from {from} on. The newest is {newest}")
            }
            false => lines.join("\n"),
        }
    }

    /// The answer to a step that has ended well.
    fn result(&self) -> String {
        let [tool, of, took, stopped, exit, job, len] = [0, 1, 2, 3, 4, 5, 6].map(|at| self.n(at));
        let (tool, took, exit) = (tool as u8, seconds(took), exit as i64);
        let (what, out) = (self.line(0), self.t(1));
        let mut text = match tool {
            tool::RUN if job != 0 => format!(
                "still running after {took} as job {of}, {len} bytes so far. Use job to wait more or to stop it"
            ),
            tool::RUN => format!("exit {exit}, {took}, {len} bytes"),
            tool::JOB if job != 0 => format!("job {job} still runs, {len} bytes so far"),
            tool::JOB => format!("{what}: exit {exit}, {len} bytes"),
            tool::READ => {
                let end = of.saturating_add(out.len() as u64);
                let more = match end < len {
                    true => format!(". Read on with from {end}"),
                    false => String::new(),
                };
                format!(
                    "{} bytes from byte {of}, the file has {len}{more}",
                    out.len()
                )
            }
            _ => {
                let path = what.strip_prefix("write ").unwrap_or(&what);
                format!("written: {path} has {len} bytes now")
            }
        };
        if stopped > 0 {
            let stopped = seconds(stopped);
            text += &format!(". The owner stopped the PC for {stopped} meanwhile");
        }
        if matches!(tool, tool::RUN | tool::JOB) {
            let events = self.events(7, 2);
            // The whole output is in a file of the step that ran the command.
            text += &output(out, len, TEXT_MOST - text.len() - events.len(), of);
            text += &events;
        } else if tool == tool::READ && !out.is_empty() {
            text.push('\n');
            text += &String::from_utf8_lossy(out);
        }
        text
    }

    /// The answer to `back`.
    fn back(&self) -> String {
        let [to, why, step, kept_as, before, heard, undone] =
            [0, 1, 2, 3, 4, 5, 6].map(|at| self.n(at));
        let about = match why as u8 {
            _ if to == 0 => String::from(" (the start)"),
            rec::WHY_STEP => format!(" (end of step {step})"),
            rec::WHY_BACK => String::from(" (kept before a put-back)"),
            rec::WHY_TIMER => String::from(" (saved while it ran)"),
            _ => String::new(),
        };
        let kept = match kept_as == KEPT_NOTHING as u64 {
            true => format!(
                "The state before is not kept: nothing had changed since moment {before}, or there was no room for it."
            ),
            false => format!("The state before is kept as moment {kept_as}."),
        };
        let mut text = format!("You are at moment {to}{about}. {kept}\n");
        let named_here = (undone as usize)
            .min(say::NAMES_MOST)
            .min(self.all(7).len());
        let names = &self.all(7)[..named_here];
        let more = match undone as usize - named_here {
            0 => String::new(),
            more => format!(" and {more} more"),
        };
        text += &match names.is_empty() {
            true => String::from("No step is undone."),
            false => format!("Undone inside the world: step {}{more}.", named(names)),
        };
        let (sends, end) = self.sends(7 + named_here, 2);
        text += "\n";
        text += &match heard {
            0 => String::from("The world has not said yet which jobs still run in it."),
            _ => jobs(self.all(end)),
        };
        for (what, sends) in [
            ("Left and cannot be undone", sends.left()),
            ("Still waiting", sends.waiting()),
        ] {
            if !sends.is_empty() {
                text += &format!("\n{what}: {sends}.");
            }
        }
        if !self.t(1).is_empty() {
            let read = self.line(1);
            text += &format!("\nRead so far: {read}. Going back does not change that.");
        }
        if !self.t(0).is_empty() {
            text += &format!("\nYour note: {}", self.line(0));
        }
        text
    }
}

fn jobs(jobs: &[u64]) -> String {
    match jobs.is_empty() {
        true => String::from("No job runs here."),
        false => format!("Still running here: job {}.", named(jobs)),
    }
}

/// At most `most` bytes of a text, and `...` if something is missing.
pub(crate) fn cut(text: &str, most: usize) -> String {
    if text.len() <= most {
        return String::from(text);
    }
    let mut cut = String::from(&text[..text.floor_char_boundary(most)]);
    cut += "...";
    cut
}

/// Any bytes as one line of text: control characters become spaces. A text
/// that comes from a world must not look like a line of its own.
pub(crate) fn one_line(bytes: &[u8]) -> String {
    let text = String::from_utf8_lossy(bytes);
    let line = text.chars().map(|c| if c.is_control() { ' ' } else { c });
    String::from(line.collect::<String>().trim())
}

/// `1.2 s`
fn seconds(ns: u64) -> String {
    let tenths = ns / 100_000_000;
    format!("{}.{} s", tenths / 10, tenths % 10)
}

/// `5`, `10 to 14`, `3, 10 to 14`
fn named(steps: &[u64]) -> String {
    let mut groups: Vec<(u64, u64)> = Vec::new();
    for step in steps {
        match groups.last_mut() {
            Some((_, last)) if last.checked_add(1) == Some(*step) => *last = *step,
            _ => groups.push((*step, *step)),
        }
    }
    let named = groups.into_iter().map(|(first, last)| match last - first {
        0 => format!("{first}"),
        1 => format!("{first}, {last}"),
        _ => format!("{first} to {last}"),
    });
    cut(&named.collect::<Vec<_>>().join(", "), PART_MOST)
}

/// The output of a command, on lines of its own, in at most `room` bytes.
/// `text` is what DONE carries: the whole output, or its first 2,000 and last
/// 6,000 bytes (8.8). `len` is the length of the whole output, and `step` the
/// step whose file holds all of it.
fn output(text: &[u8], len: u64, room: usize, step: u64) -> String {
    if text.is_empty() {
        return String::new();
    }
    let whole = String::from_utf8_lossy(text);
    if text.len() as u64 == len && whole.len() < room {
        return format!("\n{whole}");
    }
    // The middle goes. Bytes that are no UTF-8 become three bytes each, so the
    // texts are cut by their length as text.
    let head = String::from_utf8_lossy(&text[..text.len().min(HEAD)]);
    let head = &head[..head.floor_char_boundary(HEAD)];
    let tail = String::from_utf8_lossy(&text[text.len().min(HEAD)..]);
    let room = room.saturating_sub(head.len() + 120);
    let from = tail.len().saturating_sub(room);
    let tail = &tail[tail.ceil_char_boundary(from)..];
    let left_out = len.saturating_sub((head.len() + tail.len()) as u64);
    format!(
        "\n{head}\n[... about {left_out} bytes are left out here. All of it is in /var/pilot/out/{step} ...]\n{tail}"
    )
}
