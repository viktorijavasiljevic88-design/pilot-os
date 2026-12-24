//! Test program "echo": sends every message it gets back on the same wire.
//! The program "calls" at the other end tests SEND and RECV with it.
//!
//! In the place of the screen it first checks one thing that only the screen
//! can check: a pointer into the screen memory. That memory is not RAM, so
//! the kernel must answer BAD and not follow it.
#![no_std]
#![no_main]

extern crate alloc;

#[path = "../../common.rs"]
mod common;

use abi::{BAD, FULL, NO, NO_LIMIT, RANDOM, RECV, SAY, SCREEN, SEND, msg, room};
use alloc::vec::Vec;
use common::call;

rt::program!(main);

fn main() -> ! {
    let info = rt::info();
    if info.me == SCREEN as u32 {
        // The program may use this memory itself ...
        let screen = info.fb as *mut u32;
        // SAFETY: the kernel mapped the screen memory here for this program.
        unsafe { screen.write_volatile(screen.read_volatile()) };
        // ... but the kernel must not follow a pointer into it.
        let results = [
            call(SAY, info.fb, 8, 0).0,
            call(RANDOM, info.fb, 8, 0).0,
            call(SEND, 0, info.fb, 8).0,
            call(RECV, 0, info.fb, 8).0,
        ];
        if results == [BAD; 4] {
            say!("pointers into the screen memory give BAD: ok");
        } else {
            say!("pointers into the screen memory: FAILED, got {results:?}");
        }
        // The screen is one of the programs that get the machine key (section 4).
        // Never say the key itself: COM1 leads outside.
        let has_key = info.key.iter().any(|byte| *byte != 0);
        say!(
            "the screen has the machine key: {}",
            if has_key { "ok" } else { "FAILED" }
        );
    }
    // My wires are those where RECV does not answer NO.
    let mine: Vec<u32> = (0..abi::WIRES)
        .filter(|wire| call(RECV, *wire as u64, 0, 0).0 != NO)
        .collect();
    let any_message = mine.iter().fold(0, |mask, wire| mask | msg(*wire));
    say!("echo ready on wires {mine:?}");
    let mut message = Vec::new();
    loop {
        rt::wait(any_message, NO_LIMIT);
        for wire in &mine {
            while rt::recv(*wire, &mut message).is_ok() {
                while rt::send(*wire, &message) == Err(FULL) {
                    rt::wait(room(*wire), NO_LIMIT);
                }
            }
        }
    }
}
