//! Compares this crate with the contract: the interface of section 14.2 and
//! the linker script of section 14.4.

#[path = "../../abi/tests/text/mod.rs"]
mod text;

#[test]
fn interface_is_the_one_of_section_14_2() {
    let wanted = text::interface(&text::contract(), "rt");
    // 8 functions; Put with its impl header and 8 functions; Get with its impl header and 8 functions.
    assert_eq!(
        wanted.len(),
        8 + 10 + 10,
        "section 14.2 no longer lists what it did for rt: {wanted:#?}"
    );
    text::must_hold(&text::source("rt"), &wanted, "interface of rt");
}

#[test]
fn linker_script_is_the_one_of_section_14_4() {
    let contract = text::contract();
    let part = text::section(&contract, "### 14.4 ");
    let start = part
        .find("ENTRY(_start)")
        .expect("section 14.4 no longer holds the linker script");
    let end = start
        + part[start..]
            .find("```")
            .expect("the linker script has no end");
    let wanted: String = part[start..end].split_whitespace().collect();

    let ours = std::fs::read_to_string(text::root().join("crates/rt/link.ld")).unwrap();
    // Our file starts with a comment; the script itself begins at ENTRY.
    let ours: String = ours[ours.find("ENTRY(_start)").unwrap()..]
        .split_whitespace()
        .collect();
    assert_eq!(ours, wanted, "crates/rt/link.ld and the contract differ");
}

/// What this crate takes from the words of the contract, not from its code.
/// The test fails when the words change, so that someone compares the two again.
#[test]
fn the_words_behind_start_wait_and_messages_are_still_in_the_contract() {
    let contract = text::contract();
    let words = [
        // start.rs: what `_start` finds.
        (
            "## 4. ",
            "**A floor program starts**, also after RESET, with rip = the entry of its file, rsp = `2000_0000`, rflags = 0x202, FCW 0x37F, MXCSR 0x1F80, and every other register 0. No register carries an argument.",
        ),
        // sys.rs: `wait` and `now`.
        (
            "## 7. ",
            "`UNTIL` is then in the result only if it was chosen: `WAIT(0, t)` sleeps until `t` and returns 0.",
        ),
        (
            "## 7. ",
            "Every time that is stored on disk or sent in a message counts from 1970.",
        ),
        // msg.rs: `Get::open` refuses a `zero` that is not 0.
        (
            "## 11. ",
            "A message with an unknown kind, a `zero` that is not 0, a missing field or bytes left over is dropped and counted",
        ),
    ];
    for (heading, said) in words {
        assert!(
            text::section(&contract, heading).contains(said),
            "section {heading} no longer says: {said}"
        );
    }
    assert_eq!(abi::layout::STACK_TOP, 0x2000_0000);
}
