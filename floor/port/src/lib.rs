//! The library half of the port program (contract, sections 12, 14.1 and 14.2).
//!
//! Nothing here makes a kernel call. So the same code runs inside Pilot OS
//! and in the tests on an ordinary computer (tests/mcp.rs).
#![no_std]

extern crate alloc;

pub mod mcp;
mod sends;
pub mod words;
