//! The words that the port makes from the facts of the door (contract, 12.2).
//! What each sentence says is tested where the facts come from, in the tests
//! of the door. Here: every number of the door has words, and whatever comes,
//! nothing panics and an answer keeps its form.

use abi::kinds::{port as kind, say};
use port::words;
use rt::Put;

/// Everything that the door can say.
fn numbers() -> Vec<u16> {
    [1..=say::SENDS, say::FAILED..=say::NO_SEND]
        .into_iter()
        .flatten()
        .collect()
}

fn reply(ok: bool, what: u16, facts: &[u64], texts: &[Vec<u8>]) -> Vec<u8> {
    let m = Put::new(kind::REPLY, 1).u8(ok as u8).u32(3).u64(4);
    let m = m.raw(&[7; 8]).u16(what).u16(facts.len() as u16);
    let m = facts.iter().fold(m, |m, fact| m.u64(*fact));
    let m = m.u16(texts.len() as u16);
    texts.iter().fold(m, |m, text| m.str(text)).done()
}

fn is_error(what: u16, facts: &[u64]) -> bool {
    let n = |at: usize| facts.get(at).copied().unwrap_or(0) as u8;
    // `withdraw` for a send that does not wait any more.
    let late = n(0) == say::TAKEN_BACK && n(2) != say::WITHDRAWN;
    what > say::SENDS || what == say::SEND && late
}

/// The body of a RULE record (10.1), as STATUS has it for each place.
fn place(name: &str, form: &str, fields: u16) -> Vec<u8> {
    let m = Put::new(0, 0).u8(1).u8(1).str(name.as_bytes());
    let m = m.str(b"news.test").u16(80).str(b"").raw(&[0; 33]);
    let m = m.u8(2).u8(1).u64(1).u64(1_000).str(b"").str(b"");
    let m = m.str(form.as_bytes()).u16(fields);
    let one = |m: Put, i| m.str(b"field").u8(i as u8 % 5).u32(9).str(b"a\nb");
    (0..fields).fold(m, one).done()[8..].to_vec()
}

/// 12.2: "exactly these four lines", or the moment and the record code at the end.
fn has_its_form(what: u16, error: bool, text: &str) {
    assert!(text.len() <= 8_000, "{what}: {} bytes", text.len());
    if error {
        let lines: Vec<_> = text.split('\n').collect();
        let starts = ["failed: ", "why: ", "changed: ", "next: "];
        assert_eq!(lines.len(), 4, "{what}: {text}");
        for (line, start) in lines.iter().zip(starts) {
            assert!(line.starts_with(start), "{what}: {text}");
        }
    } else {
        let last = "[moment 3, record 4-0707070707070707]";
        assert_eq!(text.lines().last(), Some(last), "{what}: {text}");
    }
}

#[test]
fn every_number_of_the_door_has_words() {
    let unknown = "nobody knows what that means";
    for what in numbers() {
        let text = words::read(&reply(what <= say::SENDS, what, &[], &[])).unwrap();
        let text = text.whole();
        has_its_form(what, is_error(what, &[]), &text);
        assert!(!text.contains(unknown), "{what}: {text}");
    }
    let other = words::read(&reply(false, 9_999, &[], &[])).unwrap();
    assert!(other.whole().contains(unknown));
}

#[test]
fn whatever_the_facts_are_an_answer_keeps_its_form() {
    let seed = std::env::var("SEED").map_or(1, |seed| seed.parse().unwrap());
    println!("SEED={seed}");
    let mut state = seed as u64;
    let mut random = move |below: u64| {
        // splitmix64
        state = state.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = state;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        (z ^ (z >> 31)) % below
    };
    let numbers = numbers();
    for _ in 0..20_000 {
        let what = numbers[random(numbers.len() as u64) as usize];
        let facts: Vec<u64> = (0..random(40))
            .map(|_| match random(4) {
                0 => random(u64::MAX),
                1 => random(1 << 32),
                _ => random(12),
            })
            .collect();
        let texts: Vec<Vec<u8>> = (0..random(12))
            .map(|_| match random(6) {
                0 => place("news", ["", "/pay"][random(2) as usize], random(5) as u16),
                1 => place(&"n".repeat(5_000), "", 0),
                _ => {
                    let length = [0, 5, 300, 9_000][random(4) as usize];
                    (0..length).map(|_| random(256) as u8).collect()
                }
            })
            .collect();
        if texts.iter().map(Vec::len).sum::<usize>() > 60_000 {
            continue; // no message is so long
        }
        let m = reply(what <= say::SENDS, what, &facts, &texts);
        let read = words::read(&m).unwrap();
        assert_eq!(read.ok, !is_error(what, &facts));
        has_its_form(what, !read.ok, &read.whole());
        // A message that is cut, or longer than it says, is none.
        assert!(words::read(&m[..m.len() - 1]).is_none());
        assert!(words::read(&[&m[..], b"x"].concat()).is_none());
    }
}
