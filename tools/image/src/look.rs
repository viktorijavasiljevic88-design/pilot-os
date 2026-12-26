//! Shows what is on a disk: every kept moment, read with all its sums, and
//! the record. It uses histfmt, so it shows what a PC would see. The checker
//! that is independent of histfmt is `tools/check.py`.

use crate::disk::{Partition, find_history};
use crate::make::show_code;
use abi::rec;
use histfmt::{Disk, Fail, Get, History, Pages, Rec};
use std::collections::HashMap;
use std::fs::File;
use std::path::Path;

/// Everything written goes into memory. The disk below never changes.
pub struct Layer {
    disk: Partition,
    new: HashMap<u64, Box<[u8; 4096]>>,
}

impl Layer {
    pub fn new(disk: Partition) -> Layer {
        let new = HashMap::new();
        Layer { disk, new }
    }
}

impl Disk for &mut Layer {
    fn blocks(&self) -> u64 {
        self.disk.blocks
    }

    fn read(&mut self, block: u64, to: &mut [u8; 4096]) -> Result<(), Fail> {
        match self.new.get(&block) {
            Some(bytes) => *to = **bytes,
            None => self.disk.read(block, to)?,
        }
        Ok(())
    }

    fn write(&mut self, block: u64, from: &[u8; 4096]) -> Result<(), Fail> {
        self.new.insert(block, Box::new(*from));
        Ok(())
    }

    fn flush(&mut self) -> Result<(), Fail> {
        Ok(())
    }
}

/// The memory of a world that nobody wants to see.
struct Nowhere(u32);

impl Pages for Nowhere {
    fn count(&self) -> u32 {
        self.0
    }
    fn read(&self, _: u32, _: &mut [u8; 4096]) {}
    fn write(&mut self, _: u32, _: &[u8; 4096]) {}
}

/// What `open` says, in the words of 9.5.
fn refused(fail: Fail) -> String {
    match fail {
        Fail::Damaged(n) => format!("THE RECORD IS DAMAGED AT BLOCK {n}"),
        Fail::Newer => "THIS DISK WAS WRITTEN BY A NEWER PILOT OS".into(),
        Fail::BadFormat => "partition 2 does not hold a history as in section 9".into(),
        _ => "partition 2 cannot be read. Is the file complete?".into(),
    }
}

pub fn look(path: &Path, all: bool) -> Result<String, String> {
    let say = |e: String| format!("{}: {e}", path.display());
    let file = File::open(path).map_err(|e| say(e.to_string()))?;
    let (at, len) = find_history(&file).map_err(say)?;
    let blocks = len / 4096;
    #[rustfmt::skip]
    let partition = Partition { file, at, blocks };
    let mut layer = Layer::new(partition);
    let (mut history, opened) = History::open(&mut layer).map_err(|fail| say(refused(fail)))?;

    let (code, full) = (history.code(), history.full());
    let mut text = format!("record code {}, ", show_code(&code));
    text += &match opened.last_starts {
        Some(starts) => format!("last start {starts}"),
        None => "never started".into(),
    };
    // The record: how much there is of each kind, and one line for each of the last ones.
    let from = if all {
        1
    } else {
        code.no.saturating_sub(39).max(1)
    };
    let (mut lines, mut counts, mut worlds) = (Vec::new(), [0u64; 256], Vec::new());
    let mut each = |record: &Rec| {
        counts[record.kind.min(255) as usize] += 1;
        if record.kind == rec::WORLD {
            worlds.push(world_of(record));
        }
        if record.no >= from {
            lines.push(line(record));
        }
        true
    };
    history
        .replay(1, &mut each)
        .map_err(|fail| say(refused(fail)))?;
    let kinds = (0..256).filter(|kind| counts[*kind] != 0);
    let kinds: Vec<String> = kinds
        .map(|kind| format!("{} {}", counts[kind], name(kind as u16)))
        .collect();
    text += &format!("\n{} records: {}", code.no, kinds.join(", "));

    let mut bad = 0;
    for (w, (pages, name)) in (0u8..).zip(&worlds) {
        let moments = history.moments(w);
        text += &format!(
            "\n\nworld {w} {name:?}: {pages} pages, {}% of its record share used, {} moments",
            full[w as usize],
            moments.len()
        );
        let mut memory = Nowhere(*pages);
        let present = match history.load(0, w, &mut memory) {
            Ok(loaded) => loaded,
            Err(fail) => {
                bad += 1;
                text += &format!("\n  WORLD {w} IS DAMAGED: no moment is whole ({fail:?})");
                continue;
            }
        };
        text += "\n  moment   record  time (UTC)           why     step";
        for m in &moments {
            // Going there reads everything that is not in memory yet, with its sums.
            let answer = history.back(
                0,
                w,
                m.moment,
                rec::KEPT_NOTHING,
                rec::BY_OWNER,
                b"",
                &mut memory,
            );
            let state = match answer {
                Ok(_) => "whole",
                Err(Fail::Full) => "not read: the record has no room left to go there",
                Err(_) => {
                    bad += 1;
                    "DAMAGED"
                }
            };
            let why = ["first", "step", "timer", "back"]
                .get(m.why as usize)
                .unwrap_or(&"?");
            let mark = if m.moment == present.moment {
                "  <- loaded at a start"
            } else {
                ""
            };
            text += &format!(
                "\n  {:>6} {:>8}  {}  {why:<6}{:>6}  {state}{mark}",
                m.moment,
                m.no,
                date(m.time),
                m.step
            );
        }
    }
    text += &format!("\n\nrecord {from} to {}:\n{}", code.no, lines.join("\n"));
    match bad {
        0 => Ok(text),
        _ => Err(format!(
            "{text}\n\n{}: {bad} moments or worlds are damaged",
            path.display()
        )),
    }
}

fn world_of(record: &Rec) -> (u32, String) {
    let mut get = Get(&record.body);
    get.u8();
    let pages = get.u32().unwrap_or(0);
    get.u8();
    (
        pages,
        String::from_utf8_lossy(get.str().unwrap_or(b"?")).into_owned(),
    )
}

fn name(kind: u16) -> &'static str {
    #[rustfmt::skip]
    let names = ["", "FORMAT", "BOOT", "WORLD", "MOMENT", "THIN", "BACK", "STEP", "RULE", "KEY", "READ",
        "ASK", "DECIDE", "SENDING", "ANSWER", "STOP", "GO", "CLEAR", "BROKE", "SHOWN"];
    names.get(kind as usize).unwrap_or(&"?")
}

/// One record in one line. Of the door's records only the first bytes: its own tools show them.
fn line(record: &Rec) -> String {
    let mut get = Get(&record.body);
    let what = match record.kind {
        rec::BOOT => get.u64().map(|starts| format!("start {starts}")),
        rec::MOMENT | rec::BACK => {
            let (world, moment) = (get.u8(), get.u32());
            world
                .zip(moment)
                .map(|(world, moment)| format!("world {world} moment {moment}"))
        }
        rec::THIN => {
            let (world, count) = (get.u8(), get.u16());
            world
                .zip(count)
                .map(|(world, count)| format!("world {world}, {count} moments"))
        }
        rec::RULE => {
            let (place, _) = (get.u8(), get.u8());
            let name = get.str().map(String::from_utf8_lossy);
            place
                .zip(name)
                .map(|(place, name)| format!("place {place} {name}"))
        }
        _ => None,
    };
    let start = || {
        record
            .body
            .iter()
            .take(16)
            .map(|b| format!("{b:02x}"))
            .collect::<String>()
    };
    let what = what.unwrap_or_else(start);
    let (no, len, kind) = (record.no, record.body.len(), name(record.kind));
    format!(
        "{no:>8}  {}  {kind:<8}{len:>6} bytes  {what}",
        date(record.time)
    )
}

/// Nanoseconds since 1970 as a date and a time.
fn date(time: u64) -> String {
    let seconds = time / 1_000_000_000;
    let (days, rest) = (seconds / 86_400, seconds % 86_400);
    // The calendar in 400-year pieces of 146,097 days, each year from March on.
    let z = days + 719_468;
    let (era, day) = (z / 146_097, z % 146_097);
    let year = (day - day / 1_460 + day / 36_524 - day / 146_096) / 365;
    let day = day - (365 * year + year / 4 - year / 100);
    let month = (5 * day + 2) / 153;
    let (day, month) = (
        day - (153 * month + 2) / 5 + 1,
        if month < 10 { month + 3 } else { month - 9 },
    );
    let year = era * 400 + year + (month <= 2) as u64;
    let (h, m, s) = (rest / 3600, rest / 60 % 60, rest % 60);
    format!("{year}-{month:02}-{day:02} {h:02}:{m:02}:{s:02}")
}

#[cfg(test)]
mod tests {
    use super::date;

    #[test]
    fn dates() {
        let second = 1_000_000_000;
        assert_eq!(date(0), "1970-01-01 00:00:00");
        assert_eq!(date(951_782_399 * second), "2000-02-28 23:59:59");
        assert_eq!(date(951_782_400 * second), "2000-02-29 00:00:00");
        assert_eq!(date(1_767_225_600 * second), "2026-01-01 00:00:00");
    }
}
