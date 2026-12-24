//! Compares the interface of this crate with section 14.2 of the contract.

#[path = "../../abi/tests/text/mod.rs"]
mod text;

#[test]
fn interface_is_the_one_of_section_14_2() {
    let wanted = text::interface(&text::contract(), "seal");
    assert_eq!(
        wanted.len(),
        3,
        "section 14.2 no longer lists 1 type and 2 functions for seal: {wanted:#?}"
    );
    text::must_hold(&text::source("seal"), &wanted, "interface of seal");
}

/// The bytes of the bound text are given in words in 13.2 and built in
/// `bound`. The tests in seal.rs try the bytes. This one fails when the words
/// change, so that someone compares the two again.
#[test]
fn the_bound_text_is_still_the_one_of_section_13_2() {
    let contract = text::contract();
    let said = "The bound text is these bytes, one after another: `pilot-key-1` (11 bytes), the place number (1 byte), the host (its bytes, without a length), the port (2 bytes, little-endian), `trust` (1 byte), `pin` (32 bytes).";
    assert!(
        text::section(&contract, "### 13.2 ").contains(said),
        "section 13.2 no longer says: {said}"
    );
}
