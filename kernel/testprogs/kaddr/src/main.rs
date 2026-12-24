//! Test program "kaddr": tries to read, write and run memory that is not its
//! own, one address in each life: the kernel's, the direct map, the device
//! registers, and the parts of its own memory that are closed (code cannot
//! be written, data cannot run). It sits in the place of port. The referee
//! (in the place of the door) says which attempt is next.
#![no_std]
#![no_main]

extern crate alloc;

#[path = "../../attempt.rs"]
mod attempt;
#[path = "../../common.rs"]
mod common;

use abi::layout::{
    DIRECT_MAP, FLOOR_BASE, KERNEL_BASE, KERNEL_IO, KERNEL_STACKS, STACK_TOP, START_INFO,
};
use alloc::boxed::Box;
use attempt::{Attempt, Expect, nothing};
use core::ptr::{read_volatile, write_volatile};

rt::program!(main);

const PAGE_FAULT: &[u8] = &[14];

fn read(address: u64) {
    // SAFETY: none. This is the fault the test wants.
    let value = unsafe { read_volatile(address as *const u64) };
    say!("read {value:#x} at {address:#x}");
}

fn write(address: u64) {
    // SAFETY: none. This is the fault the test wants.
    unsafe { write_volatile(address as *mut u64, 0x5A5A_5A5A_5A5A_5A5A) };
    say!("wrote at {address:#x}");
}

fn jump(address: u64) {
    // SAFETY: none. This is the fault the test wants.
    let code: extern "C" fn() = unsafe { core::mem::transmute(address) };
    code();
    say!("ran code at {address:#x}");
}

/// Some constant bytes of this program, which lie in its read-only part.
static CONSTANT: [u8; 16] = *b"constant bytes..";

fn main() -> ! {
    let fault = |name: &'static str, run: fn()| Attempt {
        name,
        expect: Expect::Exception(PAGE_FAULT),
        run,
    };
    attempt::run(&[
        fault("read the kernel's code", || read(KERNEL_BASE)),
        fault("write the kernel's code", || write(KERNEL_BASE)),
        fault("run the kernel's code", || jump(KERNEL_BASE)),
        fault("read the kernel's data", || read(KERNEL_BASE + 0x8000)),
        fault("read the direct map at 1 MB", || {
            read(DIRECT_MAP + 0x10_0000)
        }),
        fault("write the direct map at 1 MB", || {
            write(DIRECT_MAP + 0x10_0000)
        }),
        fault("read the registers of the local APIC", || read(KERNEL_IO)),
        fault("read the kernel stack", || read(KERNEL_STACKS + 0x8FF8)),
        fault("write the kernel stack", || write(KERNEL_STACKS + 0x8FF8)),
        fault("read address 0", || read(0)),
        fault("read the last page of the lower half", || {
            read((1 << 47) - 4096)
        }),
        // A processor answers 13 for an address between the two halves. QEMU 8.2.2 answers 14.
        Attempt {
            name: "read an address that is none",
            expect: Expect::Exception(&[13, 14]),
            run: || read(1 << 47),
        },
        fault("write my own code", || write(FLOOR_BASE)),
        fault("write my own constants", || write(CONSTANT.as_ptr() as u64)),
        fault("write my StartInfo", || write(START_INFO)),
        fault("read the empty page below my stack", || {
            read(STACK_TOP - 256 * 1024 - 8)
        }),
        fault("read just past my heap", || {
            read(rt::info().heap + rt::info().heap_len)
        }),
        fault("read just below my code", || read(FLOOR_BASE - 8)),
        fault("read where the screen has its screen memory", || {
            read(abi::layout::FRAMEBUFFER)
        }),
        fault("read where history has its device", || {
            read(abi::layout::DEVICE)
        }),
        fault("run code on my stack", run_the_stack),
        fault("run code in my heap", run_the_heap),
        Attempt {
            name: "read and write what is mine",
            expect: Expect::Return(my_own_memory_works),
            run: nothing,
        },
    ])
}

/// The instruction `ret`: code that would do no harm if it ran.
const RET: u8 = 0xC3;

fn run_the_stack() {
    let code = [RET; 16];
    jump(core::hint::black_box(code.as_ptr()) as u64);
}

fn run_the_heap() {
    let code = Box::new([RET; 16]);
    jump(code.as_ptr() as u64);
}

/// The other side: everything that belongs to the program can be used.
fn my_own_memory_works() -> bool {
    let info = rt::info();
    let last = (info.heap + info.heap_len - 8) as *mut u64;
    let mut on_stack = [0u64; 4];
    // SAFETY: the last 8 bytes of the heap are far beyond what this small program has asked for.
    unsafe {
        write_volatile(last, 0x1234_5678);
        write_volatile(&raw mut on_stack[3], read_volatile(last) + 1);
        read_volatile(FLOOR_BASE as *const u64) != 0
            && read_volatile(START_INFO as *const u64) != 0
            && on_stack[3] == 0x1234_5679
    }
}
