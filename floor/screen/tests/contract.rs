//! Compares the screen library with the contract (docs/first-version.md):
//! the interface of section 14.2, the columns of the strip in section 13.1,
//! and the fields of the STRIP message in section 11.
//!
//! If one of these tests fails and the source was not touched, the contract
//! has changed. Tell the lead; see docs/build-notes/screen.md.

mod common;
#[path = "../../../crates/abi/tests/text/mod.rs"]
mod text;

use common::*;

/// The squeezed source of the screen library.
fn source() -> String {
    let dir = text::root().join("floor/screen/src");
    let mut files: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.extension().is_some_and(|e| e == "rs"))
        .collect();
    files.sort();
    files
        .iter()
        .map(|file| text::squeeze(&std::fs::read_to_string(file).unwrap()))
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn interface_is_the_one_of_section_14_2() {
    let mut wanted = text::interface(&text::contract(), "view");
    // Grid, Do, View, the impl header, and five functions.
    assert_eq!(
        wanted.len(),
        9,
        "section 14.2 no longer lists what it did for view: {wanted:#?}"
    );
    // "Private fields only hold a place" (14.2): of the struct only the name counts.
    for item in &mut wanted {
        if item.starts_with("pubstructView{") {
            *item = "pubstructView{".to_string();
        }
    }
    text::must_hold(&source(), &wanted, "interface of view");
}

/// The rows of the table in 13.1 that give columns: (row, first, last) of
/// every field, in the order of the table.
fn fields_of_the_strip() -> Vec<(usize, usize, usize)> {
    let contract = text::contract();
    let mut fields = Vec::new();
    for line in text::section(&contract, "### 13.1 ").lines() {
        let parts: Vec<&str> = line.split('|').map(str::trim).collect();
        // | Row | Columns | Text |
        let [_, row, columns, _, _] = parts[..] else {
            continue;
        };
        let Ok(row) = row.parse() else { continue };
        for range in columns.split(',').filter(|r| r.contains(" to ")) {
            let (first, last) = range.trim().split_once(" to ").unwrap();
            fields.push((row, first.parse().unwrap(), last.parse().unwrap()));
        }
    }
    fields
}

#[test]
fn columns_of_the_strip_are_those_of_section_13_1() {
    let fields = fields_of_the_strip();
    assert_eq!(
        fields,
        [
            (0, 0, 7),
            (0, 8, 17),
            (0, 18, 29),
            (0, 30, 78),
            (0, 79, 127),
            (1, 0, 31),
            (1, 32, 47),
            (1, 48, 79),
            (1, 80, 127),
        ],
        "the table of section 13.1 has changed"
    );

    // Fill every field with a text of the door and see where it begins.
    let strip = Strip {
        starts: 2,
        code_no: 1234,
        waiting: 1,
        worlds: vec![(RUNNING, 12, 57, 0); 2],
        totals: b"TOTALS".to_vec(),
        alert: b"ALERT".to_vec(),
        ..Strip::quiet()
    };
    let grid = drawn(&strip.shown(), 0);
    let starts = [
        "PILOT",
        "STOPPED",
        "start 2",
        "world 0 ",
        "world 1 ",
        "record 1234-",
        "waiting 1",
        "TOTALS",
        "ALERT",
    ];
    for ((row, first, last), start) in fields.into_iter().zip(starts) {
        let field = cells(&grid, row, first, last);
        assert!(
            field.starts_with(start),
            "row {row}, columns {first} to {last}: {field:?}"
        );
        // Nothing of this field lies in front of it: the column before is empty.
        if first > 0 {
            assert_eq!(
                grid[row][first - 1],
                b' ',
                "row {row}, column {}",
                first - 1
            );
        }
    }
}

#[test]
fn page_and_show_have_the_fields_of_section_11() {
    let contract = text::contract();
    let section = text::section(&contract, "## 11. ");
    for wanted in [
        "| 0502 | PAGE | door | view u8, first u32, total u32, list of (world u8, key u32, line str) |",
        "| 0583 | SHOW | screen | view u8, first u32, world u8 (always 0), key u32 (0 = the list; in view 2 also a send: its card) |",
        "| 0506 | PLACE | door | place u8, name str, host str, port u16, trust u8, pin [32]; one for each place that needs a key, at the start |",
        "| 0503 | CARD | door | send u32, nth u16, of u16, world u8, place str, host str, why str, amount u64, total u64, day_limit u64, key_name str, has_read str, sum [32], request str |",
        "The `key` of a line is the moment in view 1,",
    ] {
        assert!(
            section.contains(wanted),
            "section 11 no longer says: {wanted}"
        );
    }
}

#[test]
fn strip_message_has_the_fields_of_section_11() {
    let contract = text::contract();
    let wanted = "| 0501 | STRIP | door | starts u64, older u8, code_no u64, code [8], waiting u16, \
                  list of (state u8, step u32, moment u32, saved_at u64), totals str, alert str |";
    assert!(
        text::section(&contract, "## 11. ").contains(wanted),
        "section 11 no longer gives STRIP these fields: {wanted}"
    );
    // The strip of 13.1 and 9.1, the warnings of 9.5.
    for text in [
        "`PILOT`, `RUNNING` or `STOPPED`, `start 2`",
        "`world 0 running step 12 moment 57 saved 3 s ago`",
        "`record 1234-7f3a9c21d0b4e6f8`, `waiting 1`",
        "warning or `F12 stops everything`",
        "White on blue while running, white on red while stopped.",
        "Bytes that are not printable ASCII show as `\\x1b`",
        "`THIS DISK IS OLDER THAN THIS PC EXPECTS`",
        "`THIS DISK WAS LAST USED ON ANOTHER PC`",
    ] {
        assert!(
            contract.contains(text),
            "the contract no longer says: {text}"
        );
    }
}
