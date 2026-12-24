//! What the programs "priv" and "kaddr" share: the list of attempts, and the
//! talk with the referee (see referee/src/main.rs).
//!
//! Each attempt is one thing a program must not be able to do. Most end in
//! an exception, and the kernel then restarts the program (7.1). The line
//! `attempt N: NAME, expect exception [V]` is said first, so the test can
//! compare it with the kernel's line `RESET port: exception V ...`.
#![allow(dead_code)]

use crate::say;
use abi::{NO_LIMIT, W_PORT, msg};
use alloc::vec::Vec;

pub enum Expect {
    /// The kernel must answer with one of these exceptions and restart the
    /// program. (Two numbers where Intel and AMD processors differ.)
    Exception(&'static [u8]),
    /// The attempt returns: true if all was as it must be.
    Return(fn() -> bool),
}

pub struct Attempt {
    pub name: &'static str,
    pub expect: Expect,
    /// What is tried. For `Expect::Return` this is not used.
    pub run: fn(),
}

pub fn nothing() {}

/// Runs the attempts one after another, as the referee names them.
pub fn run(all: &[Attempt]) -> ! {
    let mut message = Vec::new();
    loop {
        rt::wait(msg(W_PORT), NO_LIMIT);
        if rt::recv(W_PORT, &mut message).is_err() {
            continue;
        }
        if message.len() != 4 {
            // The referee's number comes first. Anything else lay in the
            // wire before this program was restarted, and RESET must have
            // emptied the wire.
            say!("FAILED: a message from before the restart is still in the wire");
            continue;
        }
        let number = u32::from_le_bytes([message[0], message[1], message[2], message[3]]) as usize;
        let Some(attempt) = all.get(number) else {
            say!("all {} attempts done", all.len());
            crate::common::rest();
        };
        match attempt.expect {
            Expect::Exception(vectors) => {
                say!(
                    "attempt {number}: {}, expect exception {vectors:?}",
                    attempt.name
                );
                // The referee does not look now. RESET must take this message away.
                let _ = rt::send(W_PORT, b"left over for the door");
                (attempt.run)();
                say!("attempt {number}: NOT STOPPED");
            }
            Expect::Return(check) => {
                say!("attempt {number}: {}, expect no exception", attempt.name);
                let result = if check() { "ok" } else { "FAILED" };
                say!("attempt {number}: {result}");
            }
        }
        // Still alive. The referee's second message is still in the wire:
        // take it, and ask for the next attempt.
        while rt::recv(W_PORT, &mut message).is_ok() && message.len() == 4 {}
        let _ = rt::send(W_PORT, b"next");
    }
}
