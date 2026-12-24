//! Compares the interface of this crate with section 14.2 of the contract.

#[path = "../../abi/tests/text/mod.rs"]
mod text;

#[test]
fn interface_is_the_one_of_section_14_2() {
    let wanted = text::interface(&text::contract(), "checks");
    assert_eq!(
        wanted.len(),
        9,
        "section 14.2 no longer lists 5 types and 4 functions for checks: {wanted:#?}"
    );
    text::must_hold(&text::source("checks"), &wanted, "interface of checks");
}

/// The rules that the contract gives in words and this crate in code. The
/// tests in may_send.rs and may_map_run_write.rs try the code. This one fails
/// when the words change, so that someone compares the two again.
#[test]
fn the_words_behind_the_checks_are_still_in_the_contract() {
    let contract = text::contract();
    let words = [
        (
            "## 7. ",
            "An entry with any other rights bit set is bad. So is an entry whose page is not in the world, or whose address is not a multiple of 4,096 or not below `USER_TOP`.",
        ),
        (
            "### 7.2 ",
            "A world also needs to be Running with `now < lease` (`checks::may_run`).",
        ),
        (
            "### 9.3 ",
            "Block 0 is never written, and no block past the end of the disk. A record block is written only inside the record area, at number `next_record` or later: `next_record` is the `n` of the first block that is not yet part of the record (`e` in 9.5). A page or a tree node is written only inside the page area, into a block that is free (9.6): `page_in_use` must be false.",
        ),
        (
            "### 10.2 ",
            "2. Read with mode free: go. Read with mode hold: rule 5, then hold, \"you said: ask me first\". Rules 3, 4 and 6 to 11 are not asked for a read.",
        ),
        (
            "### 10.2 ",
            "At most 32 requests of each world wait for the owner at the same time; one more is refused.",
        ),
    ];
    for (heading, said) in words {
        assert!(
            text::section(&contract, heading).contains(said),
            "section {heading} no longer says: {said}"
        );
    }
    assert_eq!(checks::MAX_WAITING, 32);
}
