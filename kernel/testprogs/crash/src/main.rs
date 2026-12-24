//! Test program "crash": says a line, waits 200 ms, and runs an instruction
//! that does not exist. In the place of the screen this stops the PC. In the
//! place of port the kernel restarts it, again and again.
//!
//! Before it crashes it leaves marks in every kind of memory it can write
//! (data, heap, stack) and in a floating-point register. At its start it
//! looks for them: RESET must have wiped them all (section 7).
#![no_std]
#![no_main]

extern crate alloc;

#[path = "../../common.rs"]
mod common;

use common::{set_xmm0, xmm0};
use core::ptr::{read_volatile, write_volatile};

rt::program!(main);

const MARK: u64 = 0x4D41_524B_4D41_524B;
static mut IN_DATA: u64 = 1;
static mut IN_ZEROED_DATA: u64 = 0;

fn main() -> ! {
    let info = rt::info();
    let heap_end = (info.heap + info.heap_len - 8) as *mut u64;
    // Deep in the stack, far below what this small program uses. The
    // smallest stack of a floor program is 64 KB (the screen's).
    let stack_low = (abi::layout::STACK_TOP - 48 * 1024) as *mut u64;
    // SAFETY: the places belong to this program and nothing else uses them.
    let found = unsafe {
        [
            read_volatile(&raw const IN_DATA),
            read_volatile(&raw const IN_ZEROED_DATA),
            read_volatile(heap_end),
            read_volatile(stack_low),
        ]
    };
    if found == [1, 0, 0, 0] && xmm0() == 0 {
        say!(
            "alive with clean memory and clean registers, and about to run an instruction that does not exist"
        );
    } else {
        say!(
            "OLD MEMORY FOUND after a restart: {found:x?}, xmm0 {:#x}",
            xmm0()
        );
    }
    // SAFETY: as above.
    unsafe {
        write_volatile(&raw mut IN_DATA, MARK);
        write_volatile(&raw mut IN_ZEROED_DATA, MARK);
        write_volatile(heap_end, MARK);
        write_volatile(stack_low, MARK);
    }
    set_xmm0(MARK as u128);
    common::sleep(200 * common::MS);
    // SAFETY: none. This is the fault the test wants.
    unsafe { core::arch::asm!("ud2", options(noreturn)) }
}
