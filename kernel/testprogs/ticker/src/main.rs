//! Test program "ticker": says "tick N" about every 100 ms, for ever. In the
//! place of port it shows that a gated program stops while the gate is closed.
//!
//! It keeps a number of its own in the floating-point register xmm0 and
//! says so if another program's number ever shows up there (7.3).
#![no_std]
#![no_main]

extern crate alloc;

#[path = "../../common.rs"]
mod common;

use common::{set_xmm0, xmm0};

rt::program!(main);

/// This program's own number in xmm0.
const MINE: u128 = 0x7469_636B_6572_AAAA_BBBB_CCCC_DDDD_EEEE;

fn main() -> ! {
    set_xmm0(MINE);
    let mut n = 0u64;
    loop {
        n += 1;
        say!("tick {n}");
        common::sleep(100 * common::MS);
        if xmm0() != MINE {
            say!("FLOATING POINT REGISTERS CHANGED: {:#x}", xmm0());
            set_xmm0(MINE);
        }
    }
}
