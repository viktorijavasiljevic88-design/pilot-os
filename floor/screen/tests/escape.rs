//! The escape rule of section 13.1, and the rule for texts that do not fit.
//!
//! "Bytes that are not printable ASCII show as `\x1b`, so nothing can hide or
//! fake text." The tests send texts through the door's STRIP message and read
//! them in the two fields of row 1 that show a text of the door as it came:
//! the totals (columns 48 to 79) and the warning (columns 80 to 127). The
//! last column of a field always stays empty, so they hold 31 and 47
//! characters.

mod common;
#[path = "../../../crates/abi/tests/dice/mod.rs"]
mod dice;

use common::*;
use dice::Dice;

const TOTALS: usize = 31;
const WARNING: usize = 47;

/// The cells of the totals field and of the warning field after a STRIP
/// message with these two texts.
fn fields(totals: &[u8], alert: &[u8]) -> (String, String) {
    let strip = Strip {
        totals: totals.to_vec(),
        alert: alert.to_vec(),
        ..Strip::quiet()
    };
    let grid = drawn(&strip.shown(), 0);
    assert_eq!(grid[1][79], b' ');
    assert_eq!(grid[1][127], b' ');
    (cells(&grid, 1, 48, 78), cells(&grid, 1, 80, 126))
}

/// The warning field for one text, without the spaces at its end.
fn shown(alert: &[u8]) -> String {
    fields(b"", alert).1.trim_end().to_string()
}

/// What one byte must look like, written down a second time for the test.
fn piece(byte: u8) -> String {
    match byte {
        b'\\' => "\\x5c".to_string(),
        0x20..=0x7E => (byte as char).to_string(),
        _ => format!("\\x{byte:02x}"),
    }
}

/// What a text must look like in a field of `width` cells: all of it if it
/// fits; else as many whole pieces as fit in front of the mark `>`, which
/// stands in the last cell.
fn expected(text: &[u8], width: usize) -> String {
    let pieces: Vec<String> = text.iter().map(|byte| piece(*byte)).collect();
    let whole: String = pieces.concat();
    if whole.len() <= width {
        return format!("{whole:width$}");
    }
    let mut cut = String::new();
    for piece in pieces {
        if cut.len() + piece.len() > width - 1 {
            break;
        }
        cut.push_str(&piece);
    }
    format!("{cut:w$}>", w = width - 1)
}

/// Turns the cells of a field back into bytes.
fn read_back(cells: &str) -> Vec<u8> {
    let cells = cells.as_bytes();
    let (mut bytes, mut at) = (Vec::new(), 0);
    while at < cells.len() {
        if cells[at] == b'\\' {
            assert_eq!(cells[at + 1], b'x', "a backslash that starts no escape");
            let hex = std::str::from_utf8(&cells[at + 2..at + 4]).unwrap();
            bytes.push(u8::from_str_radix(hex, 16).expect("an escape without two hex digits"));
            at += 4;
        } else {
            bytes.push(cells[at]);
            at += 1;
        }
    }
    bytes
}

#[test]
fn escape_byte_shows_as_backslash_x_1b() {
    assert_eq!(shown(b"a\x1bb"), "a\\x1bb");
    // A screen control sequence cannot do anything: it is plain text now.
    assert_eq!(shown(b"\x1b[2J\x1b[31mRUNNING"), "\\x1b[2J\\x1b[31mRUNNING");
}

#[test]
fn every_byte_has_its_one_picture() {
    for byte in 0..=255u8 {
        let text = [b'<', byte, b'>'];
        let want = match byte {
            // Printable ASCII shows as it is.
            0x20..=0x5B | 0x5D..=0x7E => format!("<{}>", byte as char),
            // Everything else as backslash, x, two small hex digits.
            _ => format!("<\\x{byte:02x}>"),
        };
        assert_eq!(shown(&text), want, "byte {byte:#04x}");
    }
    assert_eq!(shown(b"\0"), "\\x00");
    assert_eq!(shown(b"\n"), "\\x0a");
    assert_eq!(shown(b"\r"), "\\x0d");
    assert_eq!(shown(b"\x7f"), "\\x7f");
    assert_eq!(shown(b"\x80"), "\\x80");
    assert_eq!(shown(b"\xff"), "\\xff");
    assert_eq!(shown("é".as_bytes()), "\\xc3\\xa9");
}

#[test]
fn backslash_cannot_fake_an_escape() {
    // The four characters \x1b, typed as text, do not look like the byte 0x1b.
    assert_eq!(shown(b"\\x1b"), "\\x5cx1b");
    assert_ne!(shown(b"\\x1b"), shown(b"\x1b"));
    assert_eq!(shown(b"C:\\dir"), "C:\\x5cdir");
}

#[test]
fn text_that_fits_is_shown_whole() {
    let exact = "x".repeat(WARNING);
    assert_eq!(fields(b"", exact.as_bytes()).1, exact);
    let exact = "y".repeat(TOTALS);
    assert_eq!(fields(exact.as_bytes(), b"").0, exact);
    // An escape that ends in the last cell fits too.
    let text = format!("{}\x1b", "x".repeat(WARNING - 4));
    assert_eq!(
        fields(b"", text.as_bytes()).1,
        format!("{}\\x1b", "x".repeat(WARNING - 4))
    );
}

#[test]
fn text_that_does_not_fit_is_cut_and_marked() {
    // One character too many: the last cell holds the mark.
    let long = "x".repeat(WARNING + 1);
    assert_eq!(
        fields(b"", long.as_bytes()).1,
        format!("{}>", "x".repeat(WARNING - 1))
    );
    let long = "y".repeat(1_000);
    assert_eq!(
        fields(long.as_bytes(), b"").0,
        format!("{}>", "y".repeat(TOTALS - 1))
    );
}

#[test]
fn escape_is_never_cut_in_two() {
    let x = |n: usize| "x".repeat(n);
    for (text, want) in [
        // The escape needs four cells and only three are left.
        (
            format!("{}\x1b", x(WARNING - 3)),
            format!("{}  >", x(WARNING - 3)),
        ),
        (
            format!("{}\x1b", x(WARNING - 1)),
            format!("{}>", x(WARNING - 1)),
        ),
        // The escape ends in the last cell, and more text follows: the mark
        // needs that cell, so the whole escape goes.
        (
            format!("{}\x1bz", x(WARNING - 4)),
            format!("{}   >", x(WARNING - 4)),
        ),
        // Only escapes: eleven fit in 47 cells, with three cells left over.
        ("\x1b".repeat(12), format!("{}  >", "\\x1b".repeat(11))),
    ] {
        assert_eq!(fields(b"", text.as_bytes()).1, want, "{text:?}");
    }
}

#[test]
fn random_texts_keep_both_rules() {
    let mut dice = Dice::new("random_texts_keep_both_rules", 13);
    for _ in 0..20_000 {
        // Short and long texts, with many bytes that need an escape.
        let len = dice.pick(&[0, 1, 5, 12, 30, 31, 32, 46, 47, 48, 60, 200]) + dice.below(4);
        let text: Vec<u8> = (0..len)
            .map(|_| match dice.below(4) {
                0 => dice.next() as u8,
                1 => dice.pick(&[b'\\', b'x', b'>', b' ', 0x1b, 0x7f, 0, 0xff]),
                _ => b'a' + dice.below(26) as u8,
            })
            .collect();
        let (totals, warning) = fields(&text, &text);
        if text.is_empty() {
            // Without a warning the field names the stop key (13.1).
            assert_eq!(warning.trim_end(), "F12 stops everything");
            assert_eq!(totals.trim_end(), "");
            continue;
        }
        for (cells, width) in [(totals, TOTALS), (warning, WARNING)] {
            assert!(
                cells.bytes().all(|c| (0x20..0x7F).contains(&c)),
                "{text:?} gives a cell that is not printable ASCII: {cells:?}"
            );
            assert_eq!(cells, expected(&text, width), "{text:?}");
            // What is shown reads back as the text, or as its start if it was cut.
            let fits = text.iter().map(|b| piece(*b).len()).sum::<usize>() <= width;
            let seen = if fits {
                cells.as_str()
            } else {
                &cells[..width - 1]
            };
            let back = read_back(seen.trim_end());
            let trimmed = text.len() - text.iter().rev().take_while(|b| **b == b' ').count();
            if fits {
                assert_eq!(back, text[..trimmed], "{text:?}");
            } else {
                assert!(text.starts_with(&back), "{text:?} became {cells:?}");
            }
        }
    }
}
