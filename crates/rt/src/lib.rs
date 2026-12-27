//! What every floor program of Pilot OS starts with (contract, section 14.2).
//!
//! Inside Pilot OS (target `x86_64-unknown-none`) this crate gives a program:
//! - the start code `_start`, which sets up the heap and calls the program;
//! - the heap, so that `Vec` and `String` work;
//! - the kernel calls as functions: `send`, `recv`, `wait`, `now`, `random`,
//!   `info`, `say`, `look`, and `call` for the calls that only one program may use;
//! - the panic handler: one line through SAY, then `ud2`. The kernel then
//!   restarts the program or stops the PC (section 7.1).
//!
//! On an ordinary computer only `Put` and `Get` exist, the builder and the
//! reader of messages. They need no kernel, so the library half of every
//! floor program can be tested with `cargo test`. The kernel calls are not
//! faked there: they are absent.
//!
//! A floor program looks like this:
//!
//! ```text
//! #![cfg_attr(target_os = "none", no_std, no_main)]
//!
//! #[cfg(target_os = "none")]
//! rt::program!(main);
//!
//! #[cfg(target_os = "none")]
//! fn main() -> ! {
//!     rt::say("hello");
//!     loop {
//!         rt::wait(0, abi::NO_LIMIT);
//!     }
//! }
//!
//! #[cfg(not(target_os = "none"))]
//! fn main() {} // on an ordinary computer only the tests of the library are built
//! ```
//!
//! What `_start` expects from the kernel is written in `start.rs`.
#![no_std]

extern crate alloc;

mod line;
mod msg;
#[cfg(target_os = "none")]
mod start;
#[cfg(target_os = "none")]
mod sys;

pub use msg::{Get, Put};
#[cfg(target_os = "none")]
pub use sys::{call, info, look, now, random, recv, say, send, wait};

/// Names the main function of a floor program. It never returns.
/// Write `rt::program!(main);` once, in main.rs.
#[macro_export]
macro_rules! program {
    ($main:path) => {
        #[unsafe(no_mangle)]
        extern "C" fn pilot_main() -> ! {
            let main: fn() -> ! = $main;
            main()
        }
    };
}
