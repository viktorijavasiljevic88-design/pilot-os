# Build notes: step 3

The real door, the sender and the network: the third of the five steps in which
the parts are joined (contract, 15.1). Written against `docs/first-version.md`.
**This step has only begun.** Nothing can leave the PC yet.

## 0. Read this first

1. **The words have left the door.** A REPLY has a number (`say`), numbers and
   texts, and `floor/port` makes the sentences of 12.2 from them (contract,
   section 11, the table under wire 2; `floor/port/src/words.rs`). The agent
   reads the same words as before: the tests of the door did not change a
   single expected text. They read a REPLY with the library of the port now.
2. **Why.** The door is trusted and had 196 of its 1,800 lines left, without
   rules, places and sends. The port is not trusted. A wrong word can mislead
   an agent, but it lets nothing out, and the owner never reads it.
3. **Lines now:** door 1,412 of 1,800; port 919 of 1,200; abi 365 with checks,
   rt and seal 838 of 1,200.
4. **Checked with this change:** T00, W00 to W04, T01, T07 to T10 and T24 pass on
   new images, 10 broken builds of T01, T07, T08 and T09 are caught, and 352 tests
   pass on the host.

## 1. How a reply is made

`doorcore/tell.rs` collects the facts and `To::reply()` packs them: `say`, the
numbers, the texts. A `say` below 11 is a result, from 11 on it is an error.
`crates/abi/src/kinds.rs` has the numbers (`say`), and
`crates/abi/tests/contract.rs` compares them with the table of the contract.
`floor/port/tests/words.rs` checks that every number has words, and that 20,000
random replies keep the form of 12.2: one first line, one last line, at most
8,000 bytes, four lines for an error.

An unknown `say`, or facts that are missing, never stop the port. A missing
number counts as 0, a missing text as empty.
