//! The stand-in for port in the image "first-light" (test T00). NOT A PORT.
//!
//! The real port is floor/port. This program does one thing: whenever it
//! runs, it says one line "tick N" about every 100 ms, with a rising N. It
//! sits in the place of port, a program behind the gate (section 7.2), so
//! the lines show from outside whether the gate holds: no line while the PC
//! is stopped, lines after G, none after F12.
#![cfg_attr(target_os = "none", no_std, no_main)]

#[cfg(target_os = "none")]
extern crate alloc;

#[cfg(target_os = "none")]
rt::program!(main);

/// About 100 ms, in nanoseconds.
#[cfg(target_os = "none")]
const TICK: u64 = 100_000_000;

#[cfg(target_os = "none")]
fn main() -> ! {
    // The first line says what this is, so that nobody who reads COM1 takes
    // it for the real port. It names no number, so no test takes it for a count.
    rt::say("STAND-IN for test T00, not the real port: it only counts while it runs");
    let mut n: u64 = 0;
    loop {
        n += 1;
        rt::say(&alloc::format!("tick {n}"));
        // 100 ms from now, not from the line before: after a long stop the
        // lines must not come in a burst. UNTIL is chosen, so that WAIT
        // comes back when the time has come.
        let (now, _) = rt::now();
        rt::wait(abi::UNTIL, now + TICK);
    }
}

/// On an ordinary computer (`cargo test`) there is no program.
#[cfg(not(target_os = "none"))]
fn main() {}
