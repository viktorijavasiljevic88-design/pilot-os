//! The numbers and structures that the parts of Pilot OS share.
//!
//! Everything here is copied from the contract, docs/first-version.md. The
//! test in tests/contract.rs reads that file and fails when the two differ.
//! If they differ, the contract is changed first, then this crate.
//!
//! | Module   | Section of the contract                         | Also at the crate root |
//! |----------|-------------------------------------------------|------------------------|
//! | `start`  | 4: boot program to kernel, kernel to programs   | yes                    |
//! | `layout` | 5: where things lie in memory                   | no                     |
//! | `calls`  | 7: kernel calls, errors, events, wires          | yes                    |
//! | `world`  | 8: what a world and its kernel share            | yes                    |
//! | `disk`   | 9: the disk format                              | yes, and `rec`         |
//! | `kinds`  | 11: the kind of every message                   | no                     |
#![no_std]
#![deny(ambiguous_glob_reexports)]

// rustfmt would break the lines of these modules. They keep the line breaks
// of the contract, so that a person can compare the two side by side.
#[rustfmt::skip]
pub mod calls;
#[rustfmt::skip]
pub mod disk;
#[rustfmt::skip]
pub mod kinds;
pub mod layout;
#[rustfmt::skip]
pub mod start;
#[rustfmt::skip]
pub mod world;

pub use calls::*;
pub use disk::*;
pub use start::*;
pub use world::*;

/// A page of memory and a block of the disk are both this many bytes.
pub const PAGE: u64 = 4096;
