//! The record: a file that only grows. Each line is
//!
//! ```text
//! CODE {"at":1766842427123,"kind":"yes","send":7}
//! ```
//!
//! CODE is the SHA-256 of the CODE before it, a space, and the rest of the
//! line. So nobody can change or take out a line in the middle without
//! changing all codes after it. It does not stop somebody who writes the whole
//! file anew: write down the last code from time to time if that matters.
//!
//! The bytes of every send lie next to it, in `requests/` under their SHA-256.

use crate::door::{Event, sum};
use serde::{Deserialize, Serialize};
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};

#[derive(Serialize, Deserialize)]
struct Line {
    /// Milliseconds since 1970.
    at: u64,
    #[serde(flatten)]
    event: Event,
}

pub struct Record {
    home: PathBuf,
    file: File,
    /// The code of the last line.
    pub code: String,
    pub lines: u64,
}

/// The code before the first line.
fn first_code() -> String {
    "0".repeat(64)
}

fn code_of(before: &str, rest: &str) -> String {
    sum(format!("{before} {rest}").as_bytes())
}

/// Reads the lines of a record, and gives each to `learn`. The result: the
/// last code, the number of lines, and how many bytes of the file are good.
fn read(text: &[u8], mut learn: impl FnMut(u64, &Event)) -> Result<(String, u64, usize), String> {
    let (mut code, mut lines, mut good) = (first_code(), 0, 0);
    while good < text.len() {
        let end = text[good..].iter().position(|c| *c == b'\n');
        let line = &text[good..end.map_or(text.len(), |end| good + end)];
        let parsed = std::str::from_utf8(line).ok().and_then(|line| {
            let (this, rest) = line.split_once(' ')?;
            let line: Line = serde_json::from_str(rest).ok()?;
            (this == code_of(&code, rest)).then(|| (this.to_string(), line))
        });
        match (parsed, end) {
            (Some((this, line)), Some(end)) => {
                learn(line.at, &line.event);
                (code, lines, good) = (this, lines + 1, good + end + 1);
            }
            // The end of the last line is missing: the power failed while it was
            // written. Nothing was done because of it, for that comes only when
            // the line is on the disk.
            (_, None) => break,
            _ => return Err(format!("line {} of the record is damaged", lines + 1)),
        }
    }
    Ok((code, lines, good))
}

impl Record {
    /// Opens the record in this folder, or begins one. Every line goes to `learn`.
    pub fn open(home: &Path, learn: impl FnMut(u64, &Event)) -> Result<Record, String> {
        let at = |path: &Path, error: io::Error| format!("{}: {error}", path.display());
        let requests = home.join("requests");
        let mut folder = fs::DirBuilder::new();
        folder.recursive(true).mode(0o700);
        folder
            .create(&requests)
            .map_err(|error| at(&requests, error))?;
        let path = home.join("record.jsonl");
        let mut options = OpenOptions::new();
        options.read(true).append(true).create(true).mode(0o600);
        let mut file = options.open(&path).map_err(|error| at(&path, error))?;
        file.try_lock()
            .map_err(|_| format!("{}: another pilot-door uses it", path.display()))?;
        let mut text = Vec::new();
        file.read_to_end(&mut text)
            .map_err(|error| at(&path, error))?;
        let (code, lines, good) = read(&text, learn)?;
        if good < text.len() {
            file.set_len(good as u64)
                .map_err(|error| at(&path, error))?;
        }
        file.sync_all().map_err(|error| at(&path, error))?;
        sync(home).map_err(|error| at(home, error))?;
        let home = home.to_path_buf();
        Ok(Record {
            home,
            file,
            code,
            lines,
        })
    }

    /// Where the bytes of a send lie.
    pub fn path_of(home: &Path, sum: &str) -> PathBuf {
        home.join("requests").join(sum)
    }

    pub fn path(&self, sum: &str) -> PathBuf {
        Record::path_of(&self.home, sum)
    }

    /// Writes down the bytes of a request, before the line that names them.
    pub fn keep(&self, sum: &str, bytes: &[u8]) -> io::Result<()> {
        let path = self.path(sum);
        if fs::read(&path).is_ok_and(|there| there == bytes) {
            return Ok(());
        }
        let new = path.with_extension("new");
        let mut options = OpenOptions::new();
        options.write(true).create(true).truncate(true).mode(0o600);
        let mut file = options.open(&new)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        fs::rename(&new, &path)?;
        sync(&self.home.join("requests"))
    }

    /// The bytes of a send, if they are still the ones that were asked about.
    pub fn bytes_of(&self, of: &str) -> io::Result<Vec<u8>> {
        let bytes = fs::read(self.path(of))?;
        if sum(&bytes) != of {
            return Err(io::Error::other("the file of this request was changed"));
        }
        Ok(bytes)
    }

    /// Adds lines. When this comes back they are on the disk; only for plain
    /// reads it does not wait for that.
    pub fn write(&mut self, events: Vec<(u64, Event)>) -> io::Result<()> {
        let reads = |(_, event): &(u64, Event)| matches!(event, Event::Read { .. });
        let wait = !events.iter().all(reads);
        let (mut text, mut lines) = (String::new(), self.lines);
        let mut code = self.code.clone();
        for (at, event) in events {
            let rest = serde_json::to_string(&Line { at, event })?;
            code = code_of(&code, &rest);
            text.push_str(&format!("{code} {rest}\n"));
            lines += 1;
        }
        self.file.write_all(text.as_bytes())?;
        if wait {
            self.file.sync_data()?;
        }
        (self.code, self.lines) = (code, lines);
        Ok(())
    }
}

/// A new name in a folder is safe only when the folder is on the disk, too.
fn sync(folder: &Path) -> io::Result<()> {
    File::open(folder)?.sync_all()
}

/// For `pilot-door check`: is the record whole, and are the bytes of all sends there?
pub fn check(home: &Path) -> Result<String, String> {
    let path = home.join("record.jsonl");
    let text = fs::read(&path).map_err(|error| format!("{}: {error}", path.display()))?;
    let (mut asked, mut left, mut wrong) = (0, 0, Vec::new());
    let (code, lines, good) = read(&text, |_, event| match event {
        Event::Ask { send, sum: of, .. } => {
            asked += 1;
            let bytes = fs::read(Record::path_of(home, of));
            if !bytes.is_ok_and(|bytes| sum(&bytes) == *of) {
                wrong.push(format!("the bytes of send {send} are missing or changed"));
            }
        }
        Event::Leaves { .. } => left += 1,
        _ => {}
    })?;
    if good < text.len() {
        wrong.push("the last line is not whole".into());
    }
    if !wrong.is_empty() {
        return Err(wrong.join("\n"));
    }
    Ok(format!(
        "The record is whole: {lines} lines, {asked} sends, {left} have left.\nLast code: {code}"
    ))
}
