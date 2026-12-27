//! What the owner sees stands for exactly one request, and no sign in it can
//! do anything to the terminal.

use pilot_door::show::{self, WIDTH, line, rows};

/// Puts the bytes together again from the rows, as a reader could by hand.
fn back(rows: &[String]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut in_head = true;
    for row in rows {
        let bytes = row.as_bytes();
        let (mut at, mut goes_on) = (0, false);
        while at < bytes.len() {
            if bytes[at] == b'\\' && at + 1 == bytes.len() {
                goes_on = true;
                at += 1;
            } else if bytes[at] == b'\\' {
                assert_eq!(bytes[at + 1], b'x', "{row}");
                out.push(u8::from_str_radix(&row[at + 2..at + 4], 16).unwrap());
                at += 4;
            } else {
                out.push(bytes[at]);
                at += 1;
            }
        }
        if in_head && !goes_on {
            out.push(b'\n');
            in_head = !row.is_empty();
        }
    }
    out
}

fn is_safe(text: &str) -> bool {
    text.chars()
        .all(|c| (' '..='~').contains(&c) || ('\u{c0}'..='\u{17e}').contains(&c))
}

#[test]
fn rows_stand_for_exactly_one_request() {
    let long = "x".repeat(WIDTH * 2);
    let bodies = [
        "".to_string(),
        "{\"to\":\"alice\"}".into(),
        "a\nb\n\nc".into(),
        "ends with a break\n".into(),
        "ends with a space ".into(),
        "space before a break \n".into(),
        "a \\x41 that is no A".into(),
        "\\".into(),
        long.clone(),
        format!("{long}\\"),
        format!("{} {}", "y".repeat(WIDTH - 1), "z"),
        "\u{1b}[2J\u{1b}[HSend 9 waits\r\u{8}".into(),
        "P\u{eb}rsh\u{eb}ndetje, \u{430}lice \u{202e}evil \u{1f600}".into(),
    ];
    for body in bodies {
        let request = format!("POST https://bank.example/pay\naccept: */*\nx: {long}\n\n{body}");
        let rows = rows(request.as_bytes());
        assert_eq!(back(&rows), request.as_bytes(), "{rows:#?}");
        for row in &rows {
            assert!(is_safe(row), "{row:?}");
            assert!(row.chars().count() <= WIDTH + 3, "{row:?}");
            assert!(!row.ends_with(' '), "{row:?}");
        }
    }
}

#[test]
fn a_git_push_is_told_in_words() {
    let old = "9aaeca82843d01c2703e05f2f3dc14f5651b517a";
    let new = "0f169341922ea46b8b63a36146e255e576d90fb6";
    let none = "0".repeat(40);
    let line = |text: String| format!("{:04x}{text}", text.len() + 4);
    let head = "POST https://git.example/demo.git/git-receive-pack\nuser-agent: git/2.56.1\n\n";
    let push =
        |lines: &[String]| show::push(format!("{head}{}0000PACK\0", lines.concat()).as_bytes());
    let main =
        |old: &str, new: &str| line(format!("{old} {new} refs/heads/main\0 report-status quiet"));
    let short = |id: &str| id[..12].to_string();
    let (from, to) = (short(old), short(new));
    assert_eq!(
        push(&[main(old, new)]),
        [format!("git push: refs/heads/main from {from} to {to}")]
    );
    assert_eq!(
        push(&[
            line(format!("shallow {old}")),
            main(&none, new),
            line(format!("{old} {none} refs/heads/\x1b[2Jx\n"))
        ]),
        [
            format!("git push: NEW refs/heads/main at {to}"),
            format!("git push: DELETES refs/heads/\\x1b[2Jx, it was at {from}")
        ]
    );
    // Before a push of more than 1 MiB git sends an empty one.
    let empty = show::push(format!("{head}0000").as_bytes());
    assert!(empty[0].contains("changes nothing"), "{empty:?}");
    // What is not understood is said, too.
    let unknown = ["git push: what it changes cannot be read here"];
    assert_eq!(push(&[]), unknown);
    assert_eq!(push(&[main(old, new), line("push-cert\0".into())]), unknown);
    assert_eq!(push(&[main(&old[1..], new)]), unknown);
    let whole = format!("{head}{}0000", main(old, new));
    for cut in head.len()..whole.len() {
        assert_eq!(show::push(&whole.as_bytes()[..cut]), unknown, "{cut}");
    }
    // And nothing about other requests.
    let other = whole.replace("git-receive-pack", "pay");
    assert!(show::push(other.as_bytes()).is_empty());
    assert!(show::push(b"").is_empty());
}

#[test]
fn random_bytes_come_back() {
    let mut chance = 99u64;
    let mut byte = move || {
        chance = chance
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1);
        (chance >> 33) as u8
    };
    for size in 0..600 {
        let mut request = b"PUT http://x/\n\n".to_vec();
        let some = [b' ', b'\\', b'\n', 0xc3, 0xab, b'x', 0x1b];
        request.extend((0..size).map(|_| match byte() {
            pick if pick < 128 => some[pick as usize % some.len()],
            _ => byte(),
        }));
        let rows = rows(&request);
        assert_eq!(back(&rows), request, "{rows:#?}");
        assert!(rows.iter().all(|row| is_safe(row)), "{rows:#?}");
    }
}

#[test]
fn a_name_cannot_do_harm_and_is_cut() {
    assert_eq!(line("demo", 20), "demo");
    assert_eq!(line("\u{1b}[31mred", 20), "\\x1b[31mred");
    assert_eq!(line("a\nb", 20), "a\\x0ab");
    let cut = line(&"\u{7}".repeat(100), 20);
    assert!(cut.chars().count() <= 20 && cut.ends_with('>'), "{cut}");
}
