//! Compares this crate with the contract, docs/first-version.md.
//!
//! The crate must hold the code of sections 4, 7, 8 and 9.1 word for word,
//! and every number of the tables for memory, records, messages and tools.
//! When the contract is corrected, these tests fail until the crate follows.

mod text;

use text::{contract, items, must_hold, rust_blocks, section, source, squeeze};

/// Every item of every Rust block of one section must be in the source.
fn same_code(heading: &str) {
    let contract = contract();
    let blocks = rust_blocks(section(&contract, heading));
    assert!(
        !blocks.is_empty(),
        "section {heading:?} has no Rust code any more"
    );
    must_hold(&source("abi"), &items(&squeeze(&blocks.concat())), heading);
}

/// The cells of every table row of a section, without the outer bars.
fn rows(section: &str) -> Vec<Vec<String>> {
    section
        .lines()
        .filter(|line| line.starts_with('|') && !line.starts_with("|---"))
        .map(|line| {
            line.trim_matches('|')
                .split('|')
                .map(|cell| cell.trim().to_string())
                .collect()
        })
        .collect()
}

#[test]
fn section_4_start_structures() {
    same_code("## 4. ");
}

#[test]
fn section_7_calls_errors_events_wires() {
    same_code("## 7. ");
}

#[test]
fn section_8_world_structures() {
    same_code("## 8. ");
}

#[test]
fn section_9_disk_structures() {
    same_code("### 9.1 ");
}

#[test]
fn section_5_addresses() {
    let contract = contract();
    let source = source("abi");
    let mut found = 0;
    for part in ["### 5.1 ", "### 5.2 "] {
        for row in rows(section(&contract, part)) {
            // The first cell is an address like `FFFF_8000_0000_0000` or "below `2000_0000`".
            let Some(address) = row[0].split('`').nth(1) else {
                continue;
            };
            if !address.chars().all(|c| c.is_ascii_hexdigit() || c == '_') {
                continue;
            }
            found += 1;
            assert!(
                source.contains(&format!("=0x{address};"))
                    || source.contains(&format!("0x{address},"))
                    || source.contains(&format!("0x{address}]")),
                "the address {address} of section 5 is not in abi::layout"
            );
        }
    }
    assert_eq!(found, 13, "section 5.1 and 5.2 no longer have 13 addresses");
}

#[test]
fn section_9_record_kinds() {
    let contract = contract();
    let wanted: Vec<String> = rows(section(&contract, "### 9.2 "))
        .iter()
        .filter(|row| row.len() >= 2 && row[0].parse::<u16>().is_ok())
        .map(|row| format!("pubconst{}:u16={};", row[1], row[0]))
        .collect();
    assert_eq!(
        wanted.len(),
        19,
        "section 9.2 no longer has 19 kinds of records"
    );
    must_hold(&source("abi"), &wanted, "record kinds of section 9.2");
}

#[test]
fn section_9_partition_type() {
    let contract = contract();
    let nine = section(&contract, "## 9. ");
    let at = nine
        .find("(type `")
        .expect("section 9 no longer names the type of partition 2")
        + 7;
    let name = &nine[at..at + 36];
    // In a partition table the first three groups of such a name are stored turned round.
    let hex: Vec<u8> = name
        .replace('-', "")
        .as_bytes()
        .chunks(2)
        .map(|pair| u8::from_str_radix(std::str::from_utf8(pair).unwrap(), 16).unwrap())
        .collect();
    let mut on_disk = [0u8; 16];
    for (to, from) in [3, 2, 1, 0, 5, 4, 7, 6, 8, 9, 10, 11, 12, 13, 14, 15]
        .into_iter()
        .enumerate()
    {
        on_disk[to] = hex[from];
    }
    assert_eq!(abi::PART_TYPE, on_disk, "abi::PART_TYPE is not {name}");
}

#[test]
fn section_11_message_kinds() {
    let contract = contract();
    let eleven = section(&contract, "## 11. ");
    // Rows like "| 0101 | LOG | door | ...": four hex digits, then the name.
    let mut wanted: Vec<String> = rows(eleven)
        .iter()
        .filter(|row| {
            row.len() >= 2 && row[0].len() == 4 && u16::from_str_radix(&row[0], 16).is_ok()
        })
        .map(|row| format!("pubconst{}:u16=0x{};", row[1], row[0]))
        .collect();
    assert_eq!(
        wanted.len(),
        42,
        "the tables of section 11 no longer have 42 kinds"
    );
    // The two kinds of wire 2 stand in a sentence: "0681 `TOOL` from port ... 0601 `REPLY`".
    for name in ["TOOL", "REPLY"] {
        let at = eleven
            .find(&format!(" `{name}`"))
            .unwrap_or_else(|| panic!("section 11 no longer names {name}"));
        wanted.push(format!("pubconst{name}:u16=0x{};", &eleven[at - 4..at]));
    }
    must_hold(&source("abi"), &wanted, "message kinds of section 11");

    // Rows like "| 1 run | cmd str, ...": the number of a tool and its name.
    let tools: Vec<String> = rows(eleven)
        .iter()
        .filter_map(|row| row[0].split_once(' '))
        .filter(|(number, name)| {
            number.parse::<u8>().is_ok() && name.chars().all(|c| c.is_ascii_lowercase())
        })
        .map(|(number, name)| format!("pubconst{}:u8={number};", name.to_uppercase()))
        .collect();
    assert_eq!(tools.len(), 11, "section 11 no longer has 11 tools");
    must_hold(&source("abi"), &tools, "tool numbers of section 11");
}

/// Section 11 names what a REPLY can say, why a world is stopped, its state,
/// how it stands with a send, and what the door answers itself, each time as
/// a number and a name in capitals: "2 STATUS".
#[test]
fn section_11_what_a_reply_says() {
    let contract = contract();
    let (eleven, source) = (section(&contract, "## 11. "), source("abi"));
    // The numbers and names between two places, as this crate must have them.
    let named = |from: &str, to: &str| -> Vec<String> {
        let from = eleven.find(from).expect(from);
        let to = from + eleven[from..].find(to).expect(to);
        let words: Vec<&str> = eleven[from..to]
            .split([' ', ',', ':', ';', '.', '\n'])
            .filter(|word| !word.is_empty())
            .collect();
        let names = words.windows(2).filter_map(|two| {
            let (number, name) = (two[0].parse::<u16>().ok()?, two[1]);
            let capitals = |c: char| c.is_ascii_uppercase() || c == '_';
            let is_name = name.len() > 3 && name.chars().all(capitals);
            // What a REPLY says is a u16, all others are a u8.
            let one = |kind| format!("pubconst{name}:{kind}={number};");
            let says = source.contains(&one("u16"));
            is_name.then(|| one(if says { "u16" } else { "u8" }))
        });
        names.collect()
    };
    let own = named("`what` in OWN:", "\n");
    assert_eq!(own.len(), 5, "{own:?}");
    must_hold(&source, &own, "what OWN of section 11 says");
    let (from, to) = ("A REPLY has no sentences.", "**Flow control.**");
    let mut wanted = named(from, to);
    // The states of a send, what there is to say, what SEND tells, why a
    // world is stopped, its state, and the one thing that OWN never says.
    assert_eq!(wanted.len(), 8 + 23 + 4 + 5 + 5 + 1, "{wanted:?}");
    wanted.push(String::from("pubconstNAMES_MOST:usize=2_000;"));
    assert!(eleven.contains("names at most 2,000"));
    must_hold(&source, &wanted, "what a REPLY of section 11 says");
}

#[test]
fn kinds_are_all_different() {
    use abi::kinds::*;
    let all = [
        history::LOG,
        history::LOGGED,
        history::SAVE,
        history::SAVED,
        history::BACK,
        history::BACKED,
        history::REPLAY,
        history::RECORDS,
        history::HOLD,
        history::HELD,
        history::FAILED,
        world::PLACES,
        world::CALL,
        world::PART,
        world::END,
        world::OWN,
        world::HELLO,
        world::DONE,
        world::ASK,
        world::GONE,
        sender::JOB,
        sender::PART,
        sender::END,
        net::OPEN,
        net::OUT,
        net::SHUT,
        net::OPENED,
        net::IN,
        net::CLOSED,
        screen::STRIP,
        screen::PAGE,
        screen::CARD,
        screen::GOOK,
        screen::SAID,
        screen::RELEASE,
        screen::DROP,
        screen::SHOW,
        screen::PLACE,
        screen::SETKEY,
        screen::CLEAR,
        screen::BACKTO,
        screen::WANTGO,
        port::REPLY,
        port::TOOL,
    ];
    assert_eq!(all.len(), 44);
    let mut sorted = all.to_vec();
    sorted.sort();
    sorted.dedup();
    assert_eq!(sorted.len(), all.len(), "two messages have the same kind");
}

/// The numbers that this crate takes from the tables, the comments and the
/// text of the contract. Each line has the section, the words of the contract
/// that give the number, the number as these words say it, and the name it
/// has in this crate. The test fails if the words are no longer in the
/// contract, or if the crate has another number.
#[test]
fn every_other_number_is_the_one_the_contract_says() {
    use abi::*;
    let contract = contract();
    let numbers: &[(&str, &str, u64, u64)] = &[
        (
            "## 1. ",
            "- Two worlds, saved and put back",
            2,
            WORLDS as u64,
        ),
        (
            "## 6. ",
            "Version 1 has two worlds. Code takes that number from the constant `WORLDS`.",
            2,
            WORLDS as u64,
        ),
        ("## 3. ", "**The nine floor programs.**", 9, PROGRAMS as u64),
        (
            "## 4. ",
            "`abi` is 1 in `BootInfo`, `StartInfo` and `WorldInfo`",
            1,
            ABI as u64,
        ),
        (
            "## 4. ",
            "0 = its four bytes are red, green, blue, unused; 1 = blue, green, red, unused",
            0,
            FB_RGB as u64,
        ),
        (
            "## 4. ",
            "0 = its four bytes are red, green, blue, unused; 1 = blue, green, red, unused",
            1,
            FB_BGR as u64,
        ),
        (
            "## 6. ",
            "// 13 wires, one queue per direction",
            13,
            WIRES as u64,
        ),
        (
            "## 6. ",
            "bytes: [u8; 131_088]",
            131_088,
            QUEUE_BYTES as u64,
        ),
        (
            "## 6. ",
            "In a queue each message takes 8 bytes and its own length.",
            8,
            MSG_COST as u64,
        ),
        ("## 6. ", "codes: [(u8, u32); 64]", 64, KEYS_MAX as u64),
        (
            "## 6. ",
            "When 64 codes wait in `Keys`, a new code is dropped",
            64,
            KEYS_MAX as u64,
        ),
        (
            "## 7. ",
            "| WAIT | all | mask, until (all ones = no limit) |",
            u64::MAX,
            NO_LIMIT,
        ),
        (
            "## 7. ",
            "| RANDOM | all | ptr, len up to 4,096 |",
            4096,
            RANDOM_MAX as u64,
        ),
        (
            "## 7. ",
            "| SAY | floor | ptr, len up to 200 |",
            200,
            SAY_MAX as u64,
        ),
        ("## 7. ", "frame not a multiple of 1,024", 1024, FRAME_ALIGN),
        (
            "## 7. ",
            "`rflags = (rflags & 0x240DD5) | 0x202`",
            0x240DD5,
            RFLAGS_KEEP,
        ),
        (
            "## 7. ",
            "`rflags = (rflags & 0x240DD5) | 0x202`",
            0x202,
            RFLAGS_SET,
        ),
        (
            "## 7. ",
            "| 0 or 1 = world, 2 = network card, 3 = the gate, ptr to `WorldLook` |",
            2,
            LOOK_NET,
        ),
        (
            "## 7. ",
            "| 0 or 1 = world, 2 = network card, 3 = the gate, ptr to `WorldLook` |",
            3,
            LOOK_GATE,
        ),
        (
            "## 7. ",
            "state 0 Empty, 1 Paused, 2 Running, 3 Broken or fenced off",
            0,
            LOOK_EMPTY as u64,
        ),
        (
            "## 7. ",
            "state 0 Empty, 1 Paused, 2 Running, 3 Broken or fenced off",
            1,
            LOOK_PAUSED as u64,
        ),
        (
            "## 7. ",
            "state 0 Empty, 1 Paused, 2 Running, 3 Broken or fenced off",
            2,
            LOOK_RUNNING as u64,
        ),
        (
            "## 7. ",
            "state 0 Empty, 1 Paused, 2 Running, 3 Broken or fenced off",
            3,
            LOOK_BROKEN as u64,
        ),
        (
            "## 7. ",
            "Gate: state 1 open, 0 closed; `vector` = `stops`",
            1,
            GATE_OPEN as u64,
        ),
        (
            "## 7. ",
            "Gate: state 1 open, 0 closed; `vector` = `stops`",
            0,
            GATE_CLOSED as u64,
        ),
        (
            "### 5.1 ",
            "kernel stack 32 KB and four emergency stacks of 16 KB",
            32 * 1024,
            layout::KERNEL_STACK_LEN,
        ),
        (
            "### 5.1 ",
            "kernel stack 32 KB and four emergency stacks of 16 KB",
            16 * 1024,
            layout::EMERGENCY_STACK_LEN,
        ),
        (
            "### 5.2 ",
            "device pool, 4 MB (history, net)",
            4 * 1024 * 1024,
            layout::POOL_LEN,
        ),
        (
            "## 8. ",
            "// 1 = write, 2 = run, reading always",
            1,
            MAP_WRITE as u64,
        ),
        (
            "## 8. ",
            "// 1 = write, 2 = run, reading always",
            2,
            MAP_RUN as u64,
        ),
        (
            "## 8. ",
            "// 1 folder, 2 file, 3 link",
            1,
            SEED_FOLDER as u64,
        ),
        ("## 8. ", "// 1 folder, 2 file, 3 link", 2, SEED_FILE as u64),
        ("## 8. ", "// 1 folder, 2 file, 3 link", 3, SEED_LINK as u64),
        (
            "### 8.1 ",
            "linked at `4010_0000` (world page 256)",
            256,
            WORLDSYS_PAGE as u64,
        ),
        (
            "### 8.1 ",
            "rsp = end of the 256 KB stack inside the image",
            256 * 1024,
            WORLD_STACK,
        ),
        (
            "### 8.1 ",
            "FCW 0x37F, MXCSR 0x1F80",
            0x37F,
            FCW_START as u64,
        ),
        (
            "### 8.1 ",
            "FCW 0x37F, MXCSR 0x1F80",
            0x1F80,
            MXCSR_START as u64,
        ),
        (
            "### 9.1 ",
            "pub version: u32, pub block: u32,            // 1, 4096",
            1,
            DISK_VERSION as u64,
        ),
        (
            "### 9.1 ",
            "pub version: u32, pub block: u32,            // 1, 4096",
            4096,
            BLOCK as u64,
        ),
        (
            "### 9.1 ",
            "// SHA-256 of the 4,064 bytes before it",
            4064,
            SUMMED as u64,
        ),
        (
            "### 9.1 ",
            "// 1 = first block of a group, 2 = last block of a group",
            1,
            GROUP_FIRST as u64,
        ),
        (
            "### 9.1 ",
            "// 1 = first block of a group, 2 = last block of a group",
            2,
            GROUP_LAST as u64,
        ),
        (
            "### 9.1 ",
            "0 or 1 = that world, 255 = the floor",
            255,
            WHO_FLOOR as u64,
        ),
        ("### 9.1 ", "three levels of 128 entries", 128, REFS as u64),
        ("### 9.1 ", "`WORLD.levels` says 3", 3, LEVELS as u64),
        (
            "### 9.1 ",
            "the first 16 hex digits of the sum of the last record block",
            16,
            CODE_LEN as u64 * 2,
        ),
        (
            "### 9.2 ",
            "`why` of a moment: 0 first, 1 end of a step, 2 timer, 3 before going back",
            0,
            rec::WHY_FIRST as u64,
        ),
        (
            "### 9.2 ",
            "`why` of a moment: 0 first, 1 end of a step, 2 timer, 3 before going back",
            1,
            rec::WHY_STEP as u64,
        ),
        (
            "### 9.2 ",
            "`why` of a moment: 0 first, 1 end of a step, 2 timer, 3 before going back",
            2,
            rec::WHY_TIMER as u64,
        ),
        (
            "### 9.2 ",
            "`why` of a moment: 0 first, 1 end of a step, 2 timer, 3 before going back",
            3,
            rec::WHY_BACK as u64,
        ),
        (
            "### 9.2 ",
            "`by`: 1 agent, 2 owner, 3 floor after a break, 4 start",
            1,
            rec::BY_AGENT as u64,
        ),
        (
            "### 9.2 ",
            "`by`: 1 agent, 2 owner, 3 floor after a break, 4 start",
            2,
            rec::BY_OWNER as u64,
        ),
        (
            "### 9.2 ",
            "`by`: 1 agent, 2 owner, 3 floor after a break, 4 start",
            3,
            rec::BY_FLOOR as u64,
        ),
        (
            "### 9.2 ",
            "`by`: 1 agent, 2 owner, 3 floor after a break, 4 start",
            4,
            rec::BY_START as u64,
        ),
        (
            "### 9.2 ",
            "`kept_as` = all ones if nothing had to be kept",
            u32::MAX as u64,
            rec::KEPT_NOTHING as u64,
        ),
        (
            "### 9.2 ",
            "the step whose command asked; 0 = the agent's `send` tool",
            0,
            rec::STEP_OF_TOOL as u64,
        ),
        (
            "### 9.2 ",
            "`verdict`: 1 go, 2 hold, 3 answered from send `other`, 4 refused because it looks like send `other` or, with `other` = 0, because 32 requests wait already",
            1,
            rec::VERDICT_GO as u64,
        ),
        (
            "### 9.2 ",
            "`verdict`: 1 go, 2 hold, 3 answered from send `other`, 4 refused because it looks like send `other` or, with `other` = 0, because 32 requests wait already",
            2,
            rec::VERDICT_HOLD as u64,
        ),
        (
            "### 9.2 ",
            "`verdict`: 1 go, 2 hold, 3 answered from send `other`, 4 refused because it looks like send `other` or, with `other` = 0, because 32 requests wait already",
            3,
            rec::VERDICT_ANSWERED as u64,
        ),
        (
            "### 9.2 ",
            "`verdict`: 1 go, 2 hold, 3 answered from send `other`, 4 refused because it looks like send `other` or, with `other` = 0, because 32 requests wait already",
            4,
            rec::VERDICT_REFUSED as u64,
        ),
        (
            "### 9.2 ",
            "what u8 (1 release, 2 drop, 3 withdrawn)",
            1,
            rec::RELEASE as u64,
        ),
        (
            "### 9.2 ",
            "what u8 (1 release, 2 drop, 3 withdrawn)",
            2,
            rec::DROP as u64,
        ),
        (
            "### 9.2 ",
            "what u8 (1 release, 2 drop, 3 withdrawn)",
            3,
            rec::WITHDRAWN as u64,
        ),
        ("### 9.2 ", "of u8 (1 read, 2 send)", 1, rec::OF_READ as u64),
        ("### 9.2 ", "of u8 (1 read, 2 send)", 2, rec::OF_SEND as u64),
        (
            "### 9.2 ",
            "`result`: 0 complete, 1 never left, 2 unclear",
            0,
            rec::COMPLETE as u64,
        ),
        (
            "### 9.2 ",
            "`result`: 0 complete, 1 never left, 2 unclear",
            1,
            rec::NEVER_LEFT as u64,
        ),
        (
            "### 9.2 ",
            "`result`: 0 complete, 1 never left, 2 unclear",
            2,
            rec::UNCLEAR as u64,
        ),
        (
            "### 9.2 ",
            "by u8 (1 F12, 2 floor)",
            1,
            rec::STOP_F12 as u64,
        ),
        (
            "### 9.2 ",
            "by u8 (1 F12, 2 floor)",
            2,
            rec::STOP_FLOOR as u64,
        ),
        (
            "### 9.2 ",
            "`request` has up to 60,000 bytes. `kept` holds the first 60,000 bytes",
            60_000,
            REQUEST_MAX as u64,
        ),
        (
            "### 9.2 ",
            "Kinds 20 and above are kept for later versions.",
            20,
            rec::LATER as u64,
        ),
        (
            "### 9.5 ",
            "look at the 1,024 blocks after `e`",
            1024,
            LOOK_AHEAD,
        ),
        (
            "### 9.5 ",
            "Write `older` = 0, 1 or 2 into the new BOOT record: 0 if the counter fits or there is no BOOT record yet, 1 with the first warning, 2 with the second.",
            0,
            rec::OLDER_NO as u64,
        ),
        (
            "### 9.5 ",
            "Write `older` = 0, 1 or 2 into the new BOOT record: 0 if the counter fits or there is no BOOT record yet, 1 with the first warning, 2 with the second.",
            1,
            rec::OLDER_DISK as u64,
        ),
        (
            "### 9.5 ",
            "Write `older` = 0, 1 or 2 into the new BOOT record: 0 if the counter fits or there is no BOOT record yet, 1 with the first warning, 2 with the second.",
            2,
            rec::OLDER_OTHER_PC as u64,
        ),
        (
            "## 11. ",
            "Every message: `kind u16, zero u16, id u32`",
            8,
            kinds::HEAD as u64,
        ),
    ];
    let mut wrong = Vec::new();
    for (heading, words, said, ours) in numbers {
        if !section(&contract, heading).contains(words) {
            wrong.push(format!("  section {heading} no longer says: {words}"));
        }
        if said != ours {
            wrong.push(format!(
                "  the crate has {ours}, but section {heading} says {said}: {words}"
            ));
        }
    }
    assert!(
        wrong.is_empty(),
        "the contract and the crate differ:\n{}",
        wrong.join("\n")
    );

    // The same for the texts.
    let texts: &[(&str, &str, &[u8])] = &[
        (
            "## 4. ",
            "pub magic: [u8; 8],            // \"PILOTBOO\"",
            &BOOT_MAGIC,
        ),
        (
            "## 4. ",
            "pub magic: [u8; 8],            // \"PILOTSTA\"",
            &START_MAGIC,
        ),
        (
            "## 8. ",
            "pub magic: [u8; 8],            // \"PILOTWLD\"",
            &WORLD_MAGIC,
        ),
        (
            "### 9.1 ",
            "pub magic: [u8; 8],            // \"PILOTDSK\"",
            &DISK_MAGIC,
        ),
        (
            "### 9.1 ",
            "pub magic: [u8; 8],            // \"PILOTREC\"",
            &REC_MAGIC,
        ),
    ];
    for (heading, words, ours) in texts {
        assert!(
            section(&contract, heading).contains(words),
            "section {heading} no longer says: {words}"
        );
        let said = words.split('"').nth(1).unwrap();
        assert_eq!(said.as_bytes(), *ours, "section {heading}: {words}");
    }
    // The names that SAY puts in front of a line, in the words of section 7.
    let names = "`name` is `screen`, `history`, `door`, `sender 0` to `sender 3`, `net` or `port`.";
    assert!(
        section(&contract, "## 7. ").contains(names),
        "section 7 no longer says: {names}"
    );
    assert_eq!(
        SAY_NAMES,
        [
            "screen", "history", "door", "sender 0", "sender 1", "sender 2", "sender 3", "net",
            "port"
        ]
    );
    let files = "// ELF files: screen, history, door, sender, net, port";
    assert!(
        section(&contract, "## 4. ").contains(files),
        "section 4 no longer says: {files}"
    );
    assert_eq!(
        files
            .trim_start_matches("// ELF files: ")
            .split(", ")
            .collect::<Vec<_>>(),
        PROGRAM_FILES
    );
}

#[test]
fn no_call_number_is_used_twice_or_taken_from_the_free_ones() {
    use abi::*;
    let calls = [
        SEND, RECV, WAIT, TIME, RANDOM, ENTER, MAP, UNMAP, CLEAR, PAUSE, TAKE, PUT, RUN, RESET,
        LOOK, GO, KEY, SAY,
    ];
    let mut sorted = calls.to_vec();
    sorted.sort();
    sorted.dedup();
    assert_eq!(sorted.len(), calls.len(), "two calls have the same number");
    let words = "Numbers 6 to 15, 20 to 31, 36 to 39 and 42 to 47 stay free (18.2).";
    assert!(
        section(&contract(), "## 7. ").contains(words),
        "section 7 no longer says: {words}"
    );
    let free = [6..=15, 20..=31, 36..=39, 42..=47];
    assert!(
        !calls
            .iter()
            .any(|call| free.iter().any(|range| range.contains(call)))
    );
}

#[test]
fn events_do_not_overlap() {
    use abi::*;
    let mut seen = 0u64;
    let mut add = |bits: u64| {
        assert_eq!(seen & bits, 0, "two events share a bit");
        seen |= bits;
    };
    for wire in 0..WIRES {
        add(msg(wire));
        add(room(wire));
        add(fresh(wire));
    }
    for world in 0..WORLDS {
        add(want(world));
    }
    for bit in [DEV0, DEV1, KEYS, GATE, BROKE, PUTBACK, UNTIL] {
        add(bit);
    }
}
