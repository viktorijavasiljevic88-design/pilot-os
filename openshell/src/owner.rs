//! The interface to the owner: a socket that only this user of the computer can
//! open, and a program for a terminal. No sandbox reaches it.
//!
//! Each line is one JSON object, a question from the terminal or its answer:
//!
//! ```text
//! {"id":1,"next":[7]}       the oldest that waits, but not send 7. Waits for one.
//! {"id":2,"yes":8,"digits":"6642"}
//! {"id":3,"no":8}
//! {"id":4,"list":true}
//! ```

use crate::door::{Send, State, Why};
use crate::hooks::{Broken, Inner, Shared};
use crate::show;
use serde::{Deserialize, Serialize};
use std::io::{self, BufRead, BufReader, IsTerminal, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::sync::{Arc, mpsc};
use std::thread;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt};
use tokio::net::UnixListener;

pub fn socket(home: &Path) -> PathBuf {
    home.join("owner.sock")
}

#[derive(Serialize, Deserialize, Default)]
#[serde(default)]
struct Question {
    /// Comes back with the answer.
    id: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    next: Option<Vec<u64>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    yes: Option<u64>,
    #[serde(skip_serializing_if = "String::is_empty")]
    digits: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    no: Option<u64>,
    #[serde(skip_serializing_if = "is_false")]
    list: bool,
}

fn is_false(value: &bool) -> bool {
    !value
}

#[derive(Serialize, Deserialize, Default, Debug)]
#[serde(default)]
pub struct Reply {
    pub id: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub card: Option<Box<Card>>,
    /// It was done.
    pub done: bool,
    /// New digits, because those were wrong.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub digits: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub say: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub lines: Vec<String>,
}

/// What the owner sees of a send. All texts of the sandbox are as it wrote
/// them: the terminal program makes them safe.
#[derive(Serialize, Deserialize, Default, Debug)]
pub struct Card {
    pub send: u64,
    pub place: String,
    pub sandbox: String,
    pub name: String,
    pub program: String,
    pub why: String,
    pub notes: Vec<String>,
    pub amount: String,
    /// The bytes as they will leave, in hex, and where they lie.
    pub request: String,
    pub file: PathBuf,
    pub digits: String,
}

/// Four digits from the computer's own source of chance.
fn four_digits() -> String {
    let number = getrandom::u32().expect("the computer has a source of chance");
    format!("{:04}", number % 10_000)
}

fn status(send: &Send) -> String {
    match send.state {
        State::Answered { status, .. } => format!("answered with {status}"),
        _ => "no answer has come".into(),
    }
}

fn why(inner: &Inner, send: &Send) -> String {
    let of = |number: u64| match inner.door.sends.get(&number) {
        Some(older) => format!("send {number}, {}", status(older)),
        None => format!("send {number}"),
    };
    match send.why {
        Some(Why::MayHaveDone(older)) => {
            format!(
                "the same has left before and may have been done: {}",
                of(older)
            )
        }
        Some(Why::LooksLike(older)) => {
            let state = inner.door.sends.get(&older).map(|send| send.state);
            match state {
                Some(State::Waits | State::LetGo) => {
                    format!(
                        "send {older} to the same address waits too. Is it the same thing twice?"
                    )
                }
                _ => format!("it looks like {}. Is it the same thing twice?", of(older)),
            }
        }
        Some(Why::OverLimit) => "with it the limit of 24 hours is passed".into(),
        Some(Why::NoAmount) => "nobody can say for sure how much it is".into(),
        Some(Why::AskFirst) | None => "you said: ask me first".into(),
    }
}

/// The time of day in UTC. A date only for people: `27 Dec 13:05`.
pub fn time(at: u64) -> String {
    let (day, second) = (at / 86_400_000, at / 1000 % 86_400);
    // The calendar from the number of days, after Howard Hinnant's method.
    let z = day as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let (d, m) = (
        doy - (153 * mp + 2) / 5 + 1,
        if mp < 10 { mp + 3 } else { mp - 9 },
    );
    let y = yoe + era * 400 + i64::from(m <= 2);
    let (hour, minute) = (second / 3600, second / 60 % 60);
    format!("{y}-{m:02}-{d:02} {hour:02}:{minute:02} UTC")
}

fn card(inner: &mut Inner, number: u64) -> Result<Card, String> {
    let send = inner.door.sends.get(&number).cloned();
    let send = send.ok_or("it does not wait any more")?;
    let bytes = inner.record.bytes_of(&send.sum);
    let bytes = bytes.map_err(|error| format!("send {number} cannot be shown: {error}"))?;
    let mut notes = show::push(&bytes);
    let earlier: Vec<_> = inner.door.earlier(number).collect();
    if let Some((older, of)) = earlier.last() {
        let times = match earlier.len() {
            1 => "once".to_string(),
            many => format!("{many} times"),
        };
        let went = time(of.went.unwrap_or(of.asked));
        let last = format!("the last time as send {older} at {went}, {}", status(of));
        notes.push(format!("exactly this has left {times} before, {last}"));
    }
    let amount = match send.amount {
        None if send.no_amount => "IT CANNOT BE READ FOR SURE. Look for it below.".into(),
        None => String::new(),
        Some(amount) => {
            let total = inner.door.total(&send.place);
            let after = show::money(total.saturating_add(amount));
            let limit = send
                .limit
                .map(|limit| format!(", limit {}", show::money(limit)));
            let (amount, total) = (show::money(amount), show::money(total));
            let limit = limit.unwrap_or_default();
            format!("{amount}   (24 hours: {total}, with it {after}{limit})")
        }
    };
    let digits = inner
        .digits
        .entry(number)
        .or_insert_with(four_digits)
        .clone();
    Ok(Card {
        send: number,
        why: why(inner, &send),
        notes,
        amount,
        request: bytes.iter().map(|c| format!("{c:02x}")).collect(),
        file: inner.record.path(&send.sum),
        digits,
        place: send.place,
        sandbox: send.sandbox,
        name: send.name,
        program: send.program,
    })
}

fn list(inner: &Inner) -> Vec<String> {
    let line = |(number, send): (&u64, &Send)| {
        let state = match send.state {
            State::Waits => "waits for you".to_string(),
            State::LetGo => "let go, the sandbox has to ask again".into(),
            State::Left => "on its way".into(),
            State::Answered { status, .. } => format!("answered {status}"),
            State::Unclear => "left, no answer".into(),
            State::Dropped { .. } => "you said no".into(),
            State::Over => "waited too long".into(),
        };
        let amount = send.amount.map(show::money).unwrap_or_default();
        let (at, place) = (time(send.asked), &send.place);
        let what = show::line(&send.what, 60);
        format!("{number:>5}  {at}  {place:<12} {amount:>10}  {state:<16}  {what}")
    };
    inner.door.sends.iter().map(line).collect()
}

fn answer(inner: &mut Inner, now: u64, question: &Question) -> Reply {
    let mut reply = Reply::default();
    if let Some(send) = question.yes {
        let right = inner.digits.get(&send);
        let right = right.is_some_and(|right| *right == question.digits);
        if !right && !cfg!(feature = "bad_digits") {
            let digits = four_digits();
            inner.digits.insert(send, digits.clone());
            reply.digits = digits;
            reply.say = "Those are not the digits.".into();
            return reply;
        }
        reply.done = inner.door.yes(now, send);
        inner.digits.remove(&send);
        reply.say = match reply.done {
            true => format!("Send {send} may leave, once."),
            false => format!("Send {send} does not wait any more."),
        };
    } else if let Some(send) = question.no {
        reply.done = inner.door.no(now, send);
        inner.digits.remove(&send);
        reply.say = match reply.done {
            true => format!("Send {send} does not leave."),
            false => format!("Send {send} does not wait any more."),
        };
    } else if question.list {
        reply.lines = list(inner);
        reply.done = true;
    }
    reply
}

/// The next card, as soon as there is one.
async fn next(shared: &Shared, not: &[u64]) -> Result<Reply, Broken> {
    let mut changed = shared.changed.subscribe();
    loop {
        let reply = shared.with(|inner, now| {
            inner.door.tick(now);
            let waiting = inner.door.waiting().map(|(number, _)| *number);
            let number = waiting.filter(|number| !not.contains(number)).min()?;
            let mut reply = Reply {
                done: true,
                ..Reply::default()
            };
            match card(inner, number) {
                Ok(card) => reply.card = Some(Box::new(card)),
                // Nobody can say yes to what nobody can see.
                Err(error) => {
                    inner.door.no(now, number);
                    reply.say = format!("{error}. So it was dropped.");
                }
            }
            Some(reply)
        })?;
        match reply {
            Some(reply) => return Ok(reply),
            None => {
                let _ = changed.changed().await;
            }
        }
    }
}

/// The side of the service.
pub async fn serve(shared: Arc<Shared>, home: PathBuf) -> io::Result<()> {
    let path = socket(&home);
    // The record is locked, so nobody else serves here: this one is left over.
    let _ = std::fs::remove_file(&path);
    let listener = UnixListener::bind(&path)?;
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600))?;
    loop {
        let (stream, _) = listener.accept().await?;
        let shared = shared.clone();
        tokio::spawn(async move {
            let (read, mut write) = stream.into_split();
            let mut lines = tokio::io::BufReader::new(read).lines();
            let mut line = lines.next_line().await.ok().flatten();
            while let Some(text) = line.take() {
                let question: Question = serde_json::from_str(&text).unwrap_or_default();
                let broken = |_| Reply {
                    say: "The record cannot be written. Nothing leaves.".into(),
                    ..Reply::default()
                };
                let mut reply = match &question.next {
                    Some(not) => tokio::select! {
                        reply = next(&shared, not) => reply.unwrap_or_else(broken),
                        // The terminal was closed, or it asks something else.
                        other = lines.next_line() => {
                            line = other.ok().flatten();
                            continue;
                        }
                    },
                    None => shared
                        .with(|inner, now| answer(inner, now, &question))
                        .unwrap_or_else(broken),
                };
                reply.id = question.id;
                let Ok(mut text) = serde_json::to_vec(&reply) else {
                    return;
                };
                text.push(b'\n');
                if write.write_all(&text).await.is_err() {
                    return;
                }
                line = lines.next_line().await.ok().flatten();
            }
        });
    }
}

/// What comes to the owner's program: from the keyboard, or from the service.
enum Comes {
    Line(String),
    KeyboardClosed,
    Reply(Reply),
    ServiceGone,
}

/// The side of the terminal.
struct Terminal<'a> {
    out: &'a mut dyn Write,
    service: UnixStream,
    comes: mpsc::Receiver<Comes>,
    /// The number of the last question.
    id: u64,
}

fn connect(home: &Path) -> Result<UnixStream, String> {
    let path = socket(home);
    UnixStream::connect(&path).map_err(|error| {
        let path = path.display();
        format!("{path}: {error}. Is `pilot-door serve` running, with the same --home?")
    })
}

fn read_replies(service: &UnixStream, comes: &mpsc::Sender<Comes>) {
    let Ok(service) = service.try_clone() else {
        return;
    };
    for line in BufReader::new(service).lines() {
        let reply = line.ok().and_then(|line| serde_json::from_str(&line).ok());
        let Some(reply) = reply else { break };
        if comes.send(Comes::Reply(reply)).is_err() {
            return;
        }
    }
    let _ = comes.send(Comes::ServiceGone);
}

fn read_lines(mut input: impl BufRead, comes: &mpsc::Sender<Comes>) {
    let mut line = String::new();
    while input.read_line(&mut line).is_ok_and(|read| read > 0) {
        if comes.send(Comes::Line(line.trim().to_string())).is_err() {
            return;
        }
        line.clear();
    }
    let _ = comes.send(Comes::KeyboardClosed);
}

/// So many rows of a request come at once.
const PAGE: usize = 40;
/// A request with more rows is not shown whole: nobody reads that.
const ROWS_MOST: usize = 400;

/// A push can change many branches.
const NOTES_MOST: usize = 20;

fn unhex(text: &str) -> Vec<u8> {
    let pair = |two: &[u8]| std::str::from_utf8(two).ok().map(str::to_string);
    let byte = |two: &[u8]| u8::from_str_radix(&pair(two)?, 16).ok();
    text.as_bytes().chunks(2).filter_map(byte).collect()
}

/// The card up to the request.
fn top(card: &Card) -> String {
    let safe = |text: &str| show::line(text, 100);
    let from = match card.name.as_str() {
        "" => safe(&card.sandbox),
        name => format!("{} ({})", safe(name), safe(&card.sandbox)),
    };
    let program = match card.program.as_str() {
        "" => String::new(),
        program => format!(", program {}", safe(program)),
    };
    let mut text = format!("\n== Send {} waits for you ==\n", card.send);
    text += &format!(
        "  Place    {}\n  From     sandbox {from}{program}\n",
        card.place
    );
    text += &format!("  Why      {}\n", card.why);
    if !card.amount.is_empty() {
        text += &format!("  Amount   {}\n", card.amount);
    }
    for note in card.notes.iter().take(NOTES_MOST) {
        text += &format!("  Note     {note}\n");
    }
    if card.notes.len() > NOTES_MOST {
        text += &format!("  Note     AND {} MORE\n", card.notes.len() - NOTES_MOST);
    }
    text + "\n"
}

impl Terminal<'_> {
    fn print(&mut self, text: &str) -> Result<(), String> {
        let done = self.out.write_all(text.as_bytes());
        done.and_then(|()| self.out.flush())
            .map_err(|error| error.to_string())
    }

    fn send(&mut self, mut question: Question) -> Result<(), String> {
        self.id += 1;
        question.id = self.id;
        let mut text = serde_json::to_vec(&question).expect("a question is a small object");
        text.push(b'\n');
        let sent = self.service.write_all(&text);
        sent.map_err(|_| "pilot-door serve has ended".into())
    }

    fn comes(&mut self) -> Result<Comes, String> {
        loop {
            match self.comes.recv() {
                // The answer to an older question.
                Ok(Comes::Reply(reply)) if reply.id != self.id => {}
                Ok(Comes::ServiceGone) | Err(_) => return Err("pilot-door serve has ended".into()),
                Ok(Comes::KeyboardClosed) => return Err("the terminal was closed".into()),
                Ok(comes) => return Ok(comes),
            }
        }
    }

    fn line(&mut self) -> Result<String, String> {
        loop {
            if let Comes::Line(line) = self.comes()? {
                return Ok(line);
            }
        }
    }

    fn reply(&mut self, question: Question) -> Result<Reply, String> {
        self.send(question)?;
        loop {
            // A line that comes before the answer belongs to nothing.
            if let Comes::Reply(reply) = self.comes()? {
                return Ok(reply);
            }
        }
    }

    /// Shows the request. The result: a word that was typed before its end.
    fn show(&mut self, card: &Card) -> Result<String, String> {
        self.print(&top(card))?;
        let bytes = unhex(&card.request);
        let rows = show::rows(&bytes);
        let (all, shown) = (rows.len(), rows.len().min(ROWS_MOST));
        for (number, row) in rows[..shown].iter().enumerate() {
            if number > 0 && number % PAGE == 0 {
                self.print(&format!(
                    "-- {number} of {all} rows. Enter shows more, no drops it: "
                ))?;
                let word = self.line()?;
                if !word.is_empty() {
                    return Ok(word);
                }
            }
            self.print(&format!("  | {row}\n"))?;
        }
        if shown < all {
            let (size, file) = (bytes.len(), card.file.display());
            self.print(&format!(
                "\n  YOU SEE ONLY {shown} OF {all} ROWS. All {size} bytes are in\n  {file}\n"
            ))?;
        }
        self.print(
            "\n  Not here: headers in which a key may stand, such as authorization and\n  \
             cookie. OpenShell does not show them to us, and adds its own keys later.\n",
        )?;
        Ok(String::new())
    }

    /// One send, until the owner has said something about it. False: later.
    fn decide(&mut self, mut card: Card) -> Result<bool, String> {
        let mut word = self.show(&card)?;
        loop {
            // The digits stand below the last row, so nobody types them earlier.
            if word.is_empty() {
                let digits = &card.digits;
                let text =
                    format!("To let it go type {digits}. To drop it type no. Enter = later: ");
                self.print(&text)?;
                word = self.line()?;
            }
            let mut question = Question::default();
            match word.as_str() {
                "" => return Ok(false),
                "no" => question.no = Some(card.send),
                digits => {
                    question.yes = Some(card.send);
                    question.digits = digits.to_string();
                }
            }
            let reply = self.reply(question)?;
            self.print(&format!("{}\n", reply.say))?;
            if reply.digits.is_empty() {
                return Ok(true);
            }
            (card.digits, word) = (reply.digits, String::new());
        }
    }

    fn run(&mut self, bell: &str) -> Result<(), String> {
        let mut later: Vec<u64> = Vec::new();
        self.print("Every send that waits for you comes here. Ctrl-C ends this program;\n")?;
        self.print("then nothing leaves until you start it again.\n")?;
        loop {
            let question = Question {
                next: Some(later.clone()),
                ..Question::default()
            };
            self.send(question)?;
            match self.comes()? {
                Comes::Reply(Reply {
                    card: Some(card), ..
                }) => {
                    self.print(bell)?;
                    let send = card.send;
                    if !self.decide(*card)? {
                        later.push(send);
                        let many = later.len();
                        let text =
                            format!("Put off: {many}. Enter shows what was put off again.\n");
                        self.print(&text)?;
                    }
                }
                Comes::Reply(reply) if reply.done => self.print(&format!("{}\n", reply.say))?,
                Comes::Reply(reply) => return Err(reply.say),
                _ => later.clear(),
            }
        }
    }
}

/// `pilot-door owner`. `input` and `out` are the terminal.
pub fn terminal(
    home: &Path,
    input: impl BufRead + std::marker::Send + 'static,
    out: &mut dyn Write,
) -> Result<(), String> {
    let service = connect(home)?;
    let (sender, comes) = mpsc::channel();
    let replies = (
        service.try_clone().map_err(|error| error.to_string())?,
        sender.clone(),
    );
    thread::spawn(move || read_replies(&replies.0, &replies.1));
    thread::spawn(move || read_lines(input, &sender));
    let bell = if io::stdout().is_terminal() {
        "\x07"
    } else {
        ""
    };
    let mut terminal = Terminal {
        out,
        service,
        comes,
        id: 0,
    };
    terminal.run(bell)
}

/// `pilot-door list`
pub fn print_list(home: &Path) -> Result<Vec<String>, String> {
    let mut service = connect(home)?;
    let question = Question {
        list: true,
        ..Question::default()
    };
    let mut text = serde_json::to_vec(&question).expect("a question is a small object");
    text.push(b'\n');
    let gone = |_| "pilot-door serve has ended".to_string();
    service.write_all(&text).map_err(gone)?;
    let mut line = String::new();
    BufReader::new(service).read_line(&mut line).map_err(gone)?;
    let reply: Reply = serde_json::from_str(&line).map_err(|error| error.to_string())?;
    Ok(reply.lines)
}
