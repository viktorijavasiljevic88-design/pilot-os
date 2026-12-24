//! Test program "com", in the place of port: answers a question of section
//! 17.2 of the contract, "Do COM2 and COM3 deliver interrupts, although COM3
//! shares line 4 with COM1? Do lines of 60,000 bytes arrive whole?"
//!
//! It switches on the "a byte came" interrupt of COM2 and COM3 and waits for
//! DEV0 and DEV1. When a whole line has come on one port, it says the
//! length of the line, a sum over its bytes and the number of interrupts it
//! took, and sends the line back on the same port in upper case.
#![no_std]
#![no_main]

extern crate alloc;

#[path = "../../common.rs"]
mod common;

use abi::{DEV0, DEV1, NO_LIMIT};
use alloc::vec::Vec;
use core::arch::asm;

rt::program!(main);

const COM: [u16; 2] = [0x2F8, 0x3E8];

fn out(port: u16, value: u8) {
    // SAFETY: the kernel lets the program in the place of port use COM2 and COM3.
    unsafe { asm!("out dx, al", in("dx") port, in("al") value) };
}

fn inp(port: u16) -> u8 {
    let value;
    // SAFETY: as above.
    unsafe { asm!("in al, dx", in("dx") port, out("al") value) };
    value
}

fn main() -> ! {
    for base in COM {
        out(base + 3, 0x80); // set the speed: 115,200
        out(base, 1);
        out(base + 1, 0);
        out(base + 3, 0x03); // 8 bits
        out(base + 2, 0x07); // buffers on and empty
        out(base + 4, 0x0B); // ready lines on, and the interrupt line connected
        out(base + 1, 0x01); // interrupt when a byte came
    }
    say!("com ready");
    let mut lines = [Vec::new(), Vec::new()];
    let mut interrupts = [0u32; 2];
    loop {
        let events = rt::wait(DEV0 | DEV1, NO_LIMIT);
        for (n, base) in COM.into_iter().enumerate() {
            if events & [DEV0, DEV1][n] == 0 {
                continue;
            }
            interrupts[n] += 1;
            // Take every byte that is there: the port asks once for all of them.
            while inp(base + 5) & 1 != 0 {
                let byte = inp(base);
                lines[n].push(byte);
                if byte != b'\n' {
                    continue;
                }
                let sum = lines[n]
                    .iter()
                    .fold(0u32, |sum, b| sum.wrapping_mul(31).wrapping_add(*b as u32));
                say!(
                    "COM{} line of {} bytes, sum {sum}, {} interrupts",
                    n + 2,
                    lines[n].len(),
                    interrupts[n]
                );
                for byte in lines[n].drain(..) {
                    while inp(base + 5) & 0x20 == 0 {} // wait until the port can take a byte
                    out(base, byte.to_ascii_uppercase());
                }
                interrupts[n] = 0;
            }
        }
    }
}
