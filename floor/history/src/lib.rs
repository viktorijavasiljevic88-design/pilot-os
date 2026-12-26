//! The library half of history (contract, sections 9, 11 and 14.1).
//!
//! | File          | What it holds |
//! |---------------|---------------|
//! | `keeper.rs`   | what history decides: when a world is saved and when it may run |
//! | `disk.rs`     | partition 2, reading ahead, joining neighbouring writes |
//! | `virtio.rs`   | the driver of the disk |
//! | `histfmt`     | (a crate) the format of the disk, and the order of every write |
//!
//! Nothing here makes a kernel call. So the same code runs inside Pilot OS
//! and in the tests on an ordinary computer (tests/).
#![no_std]
#![deny(unsafe_op_in_unsafe_fn)]

extern crate alloc;

pub mod disk;
pub mod keeper;
pub mod virtio;
