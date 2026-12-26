//! The library half of the stand-in for history: moments of a world in RAM.
//!
//! Nothing here makes a kernel call, so it is tested on an ordinary computer
//! (tests/keep.rs). The real history gets `histfmt` and a disk (section 9).
#![no_std]

extern crate alloc;

pub mod keep;
