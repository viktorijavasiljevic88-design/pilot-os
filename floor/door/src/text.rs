//! The texts that the agent reads (contract, 12.2).

use alloc::collections::BTreeSet;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

/// The most bytes of one part of an error.
const PART_MOST: usize = 1_500;
/// The first bytes of a long output that are always shown (8.8: 2,000).
const HEAD: usize = 2_000;

/// The four lines of every error. Each part stays on its line: a text that
/// comes from a world must not look like a line of its own.
pub fn four(what: &[u8], why: &str, changed: &str, next: &str) -> String {
    format!(
        "failed: {}\nwhy: {}\nchanged: {}\nnext: {}",
        cut(&one_line(what), 200),
        cut(&one_line(why.as_bytes()), PART_MOST),
        cut(&one_line(changed.as_bytes()), PART_MOST),
        cut(&one_line(next.as_bytes()), PART_MOST),
    )
}

/// At most `most` bytes of a text, and `...` if something is missing.
pub fn cut(text: &str, most: usize) -> String {
    if text.len() <= most {
        return String::from(text);
    }
    let mut cut = String::from(&text[..text.floor_char_boundary(most)]);
    cut += "...";
    cut
}

/// Any bytes as one line of text: control characters become spaces.
pub fn one_line(bytes: &[u8]) -> String {
    let text = String::from_utf8_lossy(bytes);
    let line = text.chars().map(|c| if c.is_control() { ' ' } else { c });
    String::from(line.collect::<String>().trim())
}

/// `1.2 s`
pub fn seconds(ns: u64) -> String {
    let tenths = ns / 100_000_000;
    format!("{}.{} s", tenths / 10, tenths % 10)
}

/// `5`, `10 to 14`, `3, 10 to 14`
pub fn steps_named(steps: &BTreeSet<u32>) -> String {
    let mut groups: Vec<(u32, u32)> = Vec::new();
    for step in steps {
        match groups.last_mut() {
            Some((_, last)) if last.checked_add(1) == Some(*step) => *last = *step,
            _ => groups.push((*step, *step)),
        }
    }
    let named: Vec<String> = groups
        .into_iter()
        .map(|(first, last)| match last - first {
            0 => format!("{first}"),
            1 => format!("{first}, {last}"),
            _ => format!("{first} to {last}"),
        })
        .collect();
    named.join(", ")
}

/// The output of a command, on lines of its own, in at most `room` bytes.
/// `text` is what DONE carries: the whole output, or its first 2,000 and last
/// 6,000 bytes (8.8). `len` is the length of the whole output, and `step` the
/// step whose file holds all of it.
pub fn output(text: &[u8], len: u64, room: usize, step: u32) -> String {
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
