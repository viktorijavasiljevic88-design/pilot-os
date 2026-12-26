//! The library half of the door (contract, sections 10, 14.1 and 14.2).
//!
//! STAND-IN: no rules, no places, no record (see `doorcore`). Nothing here
//! makes a kernel call. So the same code runs inside Pilot OS and in the
//! tests on an ordinary computer (tests/doorcore.rs), against a world and a
//! history that the test plays.
#![no_std]

extern crate alloc;

pub mod doorcore;
mod text;
