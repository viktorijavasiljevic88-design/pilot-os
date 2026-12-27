//! Test program "slowdoor": plays the door for a world kernel that is tested.
//!
//! It answers HELLO of world 0 with an empty PLACES, sends one CALL, and says
//! the text of DONE line by line. When a world breaks it says what LOOK shows.
//! A message from history goes on to world 0 as it is.
//!
//! It looks at the wire only every 20 ms. The real door is woken by every
//! message and runs before the world goes on (7.2), so with that one a world
//! never sees a full queue.
#![no_std]
#![no_main]

extern crate alloc;

#[path = "../../common.rs"]
mod common;

use abi::kinds::{tool, world};
use abi::{BROKE, LOOK, W_HISTORY, W_WORLD, WorldLook};
use alloc::vec::Vec;
use common::{MS, call};
use rt::{Get, Put};

rt::program!(main);

fn look_at(number: u64) {
    let mut look = WorldLook {
        state: 9,
        vector: 9,
        error: 9,
        addr: 9,
        rip: 9,
    };
    let result = call(LOOK, number, &raw mut look as u64, 0).0;
    let WorldLook {
        state,
        vector,
        error,
        addr,
        rip,
    } = look;
    say!(
        "LOOK({number}) = {result}: state {state}, vector {vector}, error {error:#x}, addr {addr:#x}, rip {rip:#x}"
    );
}

fn main() -> ! {
    (0..5).for_each(look_at);
    let mut message = Vec::new();
    loop {
        if rt::wait(BROKE, rt::now().0 + 20 * MS) & BROKE != 0 {
            look_at(0);
        }
        if rt::recv(W_HISTORY, &mut message).is_ok() {
            let _ = rt::send(W_WORLD, &message);
        }
        while rt::recv(W_WORLD, &mut message).is_ok() {
            let Some((kind, id, mut get)) = Get::open(&message) else {
                continue;
            };
            if kind == world::HELLO {
                let call = Put::new(world::CALL, 77).u8(tool::RUN).u32(1);
                let call = call.str(b"probe").str(b"").u32(10).done();
                for m in [Put::new(world::PLACES, id).u16(0).done(), call] {
                    say!("sent to the world: {:?}", rt::send(W_WORLD, &m));
                }
            }
            if kind == world::DONE && get.raw(17).is_some() {
                let text = get.str(abi::MSG_MAX).unwrap_or(b"a bad DONE");
                for line in text.split(|byte| *byte == b'\n') {
                    say!("{}", core::str::from_utf8(line).unwrap_or("odd bytes"));
                }
            }
        }
    }
}
