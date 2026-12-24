//! Test program "hello": says a line, then waits in a loop with WAIT and
//! TIME and says the seconds since the start.
//!
//! In the place of the screen (program 0) it also plays the owner's hands:
//! - every keyboard code is said with the value of `stops` that came with it;
//! - the key G (code 0x22) calls GO with that value;
//! - the key D (code 0x20) calls GO one second later with the value it had
//!   when the key came. A test presses F12 in that second; GO must then
//!   answer STATE and the gate must stay closed (section 7.2);
//! - every change of the gate is said, as LOOK shows it;
//! - the key S (code 0x1F) makes it work for half a second without a WAIT.
//!   The programs behind it must still get the processor (7.2, rule 1).
//!
//! It keeps a number of its own in the floating-point register xmm0 and
//! says so if another program's number ever shows up there (7.3).
#![no_std]
#![no_main]

extern crate alloc;

#[path = "../../common.rs"]
mod common;

use abi::{EMPTY, GATE, GATE_OPEN, GO, KEY, KEYS, LOOK, LOOK_GATE, SCREEN, WorldLook};
use common::{MS, SECOND, call, set_xmm0, xmm0};

/// This program's own number in xmm0.
const MINE: u128 = 0x4865_6C6C_6F00_1111_2222_3333_4444_5555;

rt::program!(main);

fn main() -> ! {
    let info = rt::info();
    say!("hello from program {}, start {}", info.me, info.starts);
    // Only the screen and the senders get the machine key (section 4). Never say the key itself.
    let has_key = info.key.iter().any(|byte| *byte != 0);
    let (heap, has_screen) = (info.heap_len >> 20, info.fb != 0);
    say!("heap {heap} MB, machine key: {has_key}, screen memory: {has_screen}");
    let owner = info.me == SCREEN as u32;
    set_xmm0(MINE);
    // A GO that waits: (when to call, the `stops` of its key).
    let mut late_go: Option<(u64, u64)> = None;
    let mut seconds = 0;
    loop {
        let next_second = (seconds + 1) * SECOND;
        let until = late_go.map_or(next_second, |(at, _)| at.min(next_second));
        let events = rt::wait(KEYS | GATE, until);
        if owner && events & KEYS != 0 {
            loop {
                let (code, stops) = call(KEY, 0, 0, 0);
                if code == EMPTY {
                    break;
                }
                say!("key {code:#x} stops {stops}");
                match code {
                    0x22 => say!("GO({stops}) = {}", call(GO, stops, 0, 0).0),
                    0x20 => late_go = Some((rt::now().0 + SECOND, stops)),
                    0x1F => {
                        say!("working for 500 ms without a WAIT");
                        let end = rt::now().0 + 500 * MS;
                        while rt::now().0 < end {}
                        say!("worked for 500 ms");
                    }
                    _ => {}
                }
            }
        }
        if owner && events & GATE != 0 {
            let mut look = WorldLook {
                state: 9,
                vector: 9,
                error: 9,
                addr: 9,
                rip: 9,
            };
            let result = call(LOOK, LOOK_GATE, &raw mut look as u64, 0).0;
            let state = if look.state == GATE_OPEN {
                "open"
            } else {
                "closed"
            };
            say!("LOOK = {result}: gate {state}, stops {}", look.vector);
        }
        let now = rt::now().0;
        if let Some((at, stops)) = late_go
            && now >= at
        {
            late_go = None;
            say!("late GO({stops}) = {}", call(GO, stops, 0, 0).0);
        }
        if now >= next_second {
            seconds += 1;
            say!("{seconds} s");
        }
        if xmm0() != MINE {
            say!("FLOATING POINT REGISTERS CHANGED: {:#x}", xmm0());
            set_xmm0(MINE);
        }
    }
}
