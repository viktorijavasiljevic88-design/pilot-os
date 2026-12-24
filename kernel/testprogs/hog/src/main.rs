//! Test program "hog": never waits. In the place of port it shows that a
//! program that keeps the processor busy cannot keep the trusted programs or
//! the stop key from working, and gets its turns of 10 ms all the same (7.2).
//!
//! First it asks for the time in a loop and says "hog N" about every 100 ms,
//! 100 times. Then it says one last line and makes no kernel call at all any
//! more: from then on only the timer can take the processor away from it.
#![no_std]
#![no_main]

extern crate alloc;

#[path = "../../common.rs"]
mod common;

rt::program!(main);

fn main() -> ! {
    let mut next = rt::now().0;
    for n in 1..=100 {
        while rt::now().0 < next {}
        say!("hog {n}");
        next += 100 * common::MS;
    }
    say!("from now on without any kernel call");
    loop {
        core::hint::spin_loop();
    }
}
