//! Compares the library with the contract (docs/first-version.md): the
//! interface of section 14.2 and the sentences of section 9 that it is built on.

#[path = "../../abi/tests/text/mod.rs"]
mod text;

#[test]
fn interface_is_the_one_of_section_14_2() {
    let mut wanted = text::interface(&text::contract(), "histfmt");
    // Fail, Disk, Pages, Body, Rec, Code, Moment, Opened with `older`, Loaded,
    // Saved, History with eleven functions, keep, room_needed, Put and Get.
    assert_eq!(
        wanted.len(),
        29,
        "section 14.2 no longer lists what it did for histfmt: {wanted:#?}"
    );
    for item in &mut wanted {
        // "Private fields only hold a place" (14.2): of the struct only the name counts.
        if item.starts_with("pubstructHistory<") {
            *item = "pubstructHistory<D:Disk>{".to_string();
        }
    }
    text::must_hold(&text::source("histfmt"), &wanted, "interface of histfmt");
}

/// The test fails when one of these sentences changes, so that someone
/// compares it with the code again.
#[test]
fn the_sentences_behind_the_code_are_still_in_the_contract() {
    let contract = text::contract();
    let words = [
        // chain.rs
        (
            "### 9.1 ",
            "Its data bytes, put together, are records: `RecHead`, then the body, one after another. `no` starts at 1 and grows by 1 for every record.",
        ),
        (
            "### 9.1 ",
            "A *group* is 1 to 1,024 blocks, from flag 1 to flag 2;",
        ),
        (
            "### 9.1 ",
            "Flag 1 stands on its first block and on no other.",
        ),
        (
            "### 9.1 ",
            "The record code** on the strip is `no-xxxxxxxxxxxxxxxx`: the number of the last record and the first 16 hex digits of the sum of the last record block.",
        ),
        (
            "### 9.1 ",
            "A `Ref` with block 0 means \"all zero\" at every level; its `sum` is 0 too. A page that is all zero never has a block of its own.",
        ),
        (
            "### 9.2 ",
            "`str` = u32 length and bytes. `list` = u16 count and items.",
        ),
        (
            "### 9.2 ",
            "| 2 | BOOT | starts u64, floor_sum [32], older u8 | history |",
        ),
        (
            "### 9.2 ",
            "| 3 | WORLD | world u8, pages u32, levels u8, name str | image tool |",
        ),
        (
            "### 9.2 ",
            "| 4 | MOMENT | world u8, moment u32, parent u32, why u8, step u32, root Ref, pages_written u32, regs str, note str | history |",
        ),
        (
            "### 9.2 ",
            "| 5 | THIN | world u8, list of moment u32 | history |",
        ),
        (
            "### 9.2 ",
            "| 6 | BACK | world u8, to u32, kept_as u32, by u8, note str | history |",
        ),
        (
            "### 9.2 ",
            "Kinds 20 and above are kept for later versions.",
        ),
        ("### 9.2 ", "THIN lists the moments that go."),
        (
            "### 9.2 ",
            "`parent` is the moment at which the world was before the save.",
        ),
        (
            "### 9.2 ",
            "`kept_as` is the moment of step 1 in 9.4, whose MOMENT is the record right before the BACK.",
        ),
        ("### 9.2 ", "Its `step` is 0 unless `why` is 1."),
        (
            "### 9.2 ",
            "`parent` of moment 0 is 0. `pages_written` counts the pages that are other than in the parent; for moment 0, those that are not all zero.",
        ),
        (
            "### 9.5 ",
            "Read record blocks from 0 as long as magic, `n`, `prev`, `sum` and the place of flag 1 are right. The record ends at the last block with flag 2; call the next block `e`.",
        ),
        (
            "### 9.5 ",
            "So look at the 1,024 blocks after `e` (`e` + 1 to `e` + 1,024): if one of them is whole by itself (magic, `n`, `sum`) and has flag 1, this is not a cut end but damage in the middle.",
        ),
        (
            "### 9.5 ",
            "`n` is the first record block with which the chain does not go on.",
        ),
        (
            "### 9.5 ",
            "A superblock with a higher `version` and a WORLD with more than 3 levels say the same.",
        ),
        // pages.rs
        (
            "### 9.3 ",
            "2 for each written page: all zero -> Ref 0; same sum as before -> skip; else write it to a free block",
        ),
        (
            "### 9.3 ",
            "Before every write, history asks `checks::may_write`.",
        ),
        (
            "### 9.6 ",
            "Each world has its own share of the page area, as large as its part of all world memory.",
        ),
        (
            "### 9.6 ",
            "If they are not, history drops moments until a whole world fits: those of the timer first, then the others, the oldest first; never the first one, the present one, or the one it is going back to.",
        ),
        (
            "### 9.6 ",
            "The image tool refuses a disk on which a share holds less than five whole worlds.",
        ),
        (
            "### 9.6 ",
            "A block is free only when no kept moment of **any** world reaches it.",
        ),
        // lib.rs
        ("### 9.3 ", "**Two flushes, never fewer.**"),
        (
            "### 9.4 ",
            "3 write new epoch (= number of the coming record) and moment into WorldInfo; remember page 0 as written",
        ),
        (
            "### 9.4 ",
            "If a block is damaged: put the pages of step 1 back, answer `Damaged`, change nothing else. If they cannot be read again either, answer `Io`;",
        ),
        ("### 9.5 ", "First of all FLUSH."),
        (
            "### 9.5 ",
            "Load each world's present moment and check **every** sum. If something is damaged, use the newest whole moment and say so on the strip.",
        ),
        (
            "### 9.5 ",
            "the PC's counter `starts` must be exactly 1 more than in the last one.",
        ),
        (
            "### 9.6 ",
            "First log `THIN`. Only after that is on disk are the blocks free.",
        ),
        (
            "### 9.6 ",
            "Each world may use 45% of the record area. The rest is for what the floor and the owner do: BOOT, GO, STOP, KEY, CLEAR, the owner's DECIDE, and BACK by 2 or 4. The floor may also use what the worlds have left free. Everything else counts in the share of the world that it is about: MOMENT, THIN, STEP, BROKE, BACK by 1 or 3, READ, ASK, the agent's DECIDE, SENDING and ANSWER; SHOWN in that of the agent that looks.",
        ),
        (
            "### 9.6 ",
            "The third number stays 0 until no more than the floor's own 10% are left.",
        ),
        // keep.rs
        (
            "### 9.6 ",
            "It keeps: the first moment, the present one, the newest 20, the newest 100 ends of steps (why 1), the newest of every 10 minutes for 24 hours, and the newest of every day. The 10 minutes and the days are counted from 1970. \"Newest\" means the highest number, because a clock can be set back. No world keeps more than 10,000 moments;",
        ),
        (
            "### 9.6 ",
            "history thins a world when `keep` would drop at least 100 moments.",
        ),
    ];
    for (heading, sentence) in words {
        assert!(
            text::section(&contract, heading).contains(sentence),
            "section {heading}no longer says: {sentence}"
        );
    }
}
