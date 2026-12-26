//! The library half of the door (contract, sections 10, 14.1 and 14.2).
//!
//! NOT THE WHOLE DOOR YET: no rules and no places (see `doorcore`). Nothing
//! here makes a kernel call. So the same code runs inside Pilot OS and in the
//! tests on an ordinary computer: against a world and a history that the test
//! plays (tests/doorcore.rs), and against the real history on a disk in
//! memory (tests/record.rs).
#![no_std]

extern crate alloc;

pub mod doorcore;
mod text;
