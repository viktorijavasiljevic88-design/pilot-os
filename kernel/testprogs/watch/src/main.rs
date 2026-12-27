//! Test program "watch", in the place of the door: watches the network card.
//!
//! It says what LOOK shows of the card, at the start and whenever a BROKE
//! comes. Two and four seconds after the gate has opened it calls RESET for
//! net. The card must work again after that. After a BROKE it tries RESET
//! once: net must stay where it is.
#![no_std]
#![no_main]

extern crate alloc;

#[path = "../../common.rs"]
mod common;

use abi::{BROKE, GATE, GATE_OPEN, LOOK, LOOK_GATE, LOOK_NET, NET, NO_LIMIT, RESET, WorldLook};
use common::{SECOND, call};

rt::program!(main);

fn look(what: u64) -> (i64, WorldLook) {
    let mut look = WorldLook {
        state: 9,
        vector: 9,
        error: 9,
        addr: 9,
        rip: 9,
    };
    let result = call(LOOK, what, &raw mut look as u64, 0).0;
    (result, look)
}

fn say_card() {
    let (result, look) = look(LOOK_NET);
    let WorldLook {
        state,
        vector,
        error,
        addr,
        rip,
    } = look;
    say!(
        "LOOK(2) = {result}: state {state}, vector {vector:#x}, error {error}, addr {addr:#x}, rip {rip:#x}"
    );
}

fn reset() {
    say!("RESET(net) = {}", call(RESET, NET as u64, 0, 0).0);
}

fn main() -> ! {
    say_card();
    let (mut next, mut resets) = (NO_LIMIT, 0);
    loop {
        let events = rt::wait(BROKE | GATE, next);
        let now = rt::now().0;
        if events & GATE != 0 && look(LOOK_GATE).1.state == GATE_OPEN {
            next = now + 2 * SECOND;
        }
        if events & BROKE != 0 {
            say!("BROKE");
            say_card();
            reset();
            next = NO_LIMIT;
        } else if now >= next {
            resets += 1;
            next = if resets < 2 {
                now + 2 * SECOND
            } else {
                NO_LIMIT
            };
            reset();
            say_card();
        }
    }
}
