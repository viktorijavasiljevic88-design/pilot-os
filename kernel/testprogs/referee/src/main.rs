//! Test program "referee", in the place of the door: tells the program in
//! the place of port which attempt is next.
//!
//! The programs "priv" and "kaddr" try things that the kernel answers with a
//! RESET. A reset program has lost all its memory, so it cannot count its
//! own attempts. The referee counts for it: it sends a number on wire 2, and
//! adds 1 when the wire says "the other end was restarted" (`fresh`), or
//! when the other end reports that it is still alive.
//!
//! It also checks that RESET empties the wire in both directions (section
//! 7). After every number it sends one more message, which the other program
//! does not take before its attempt. And the other program sends a message
//! of its own right before an attempt that must end in a RESET. The referee
//! does not look at the wire until `fresh` comes, or 300 ms have passed.
//! After a RESET, neither message may still be there.
#![no_std]
#![no_main]

extern crate alloc;

#[path = "../../common.rs"]
mod common;

use abi::{EMPTY, W_PORT, fresh};
use alloc::vec::Vec;
use common::MS;

rt::program!(main);

fn main() -> ! {
    let mut attempt = 0u32;
    let mut restarts = 0u32;
    let mut message = Vec::new();
    say!("referee ready");
    loop {
        let sent = [
            rt::send(W_PORT, &attempt.to_le_bytes()),
            rt::send(W_PORT, b"left over for port"),
        ];
        if sent != [Ok(()), Ok(())] {
            say!("referee: FAILED to send attempt {attempt}: {sent:?}");
        }
        loop {
            let events = rt::wait(fresh(W_PORT), rt::now().0 + 300 * MS);
            let found = rt::recv(W_PORT, &mut message);
            if events & fresh(W_PORT) != 0 {
                restarts += 1;
                say!("referee: port was restarted ({restarts} times so far)");
                if found != Err(EMPTY) {
                    say!(
                        "referee: FAILED: a message of the restarted program is still in the wire"
                    );
                }
                break;
            }
            // "next" means: I am still alive, give me the next attempt.
            if found.is_ok() && message == b"next" {
                break;
            }
        }
        attempt += 1;
    }
}
