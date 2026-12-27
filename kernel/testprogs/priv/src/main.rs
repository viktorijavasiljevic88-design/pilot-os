//! Test program "priv": tries the instructions that only the kernel may run,
//! one in each life. It sits in the place of port, the least trusted
//! program. The referee (in the place of the door) says which one is next.
#![no_std]
#![no_main]

extern crate alloc;

#[path = "../../attempt.rs"]
mod attempt;
#[path = "../../common.rs"]
mod common;

use abi::{BAD, SAY, TIME};
use attempt::{Attempt, Expect, nothing};
use common::call;
use core::arch::asm;

rt::program!(main);

/// A place for instructions that want some memory to read or write.
static mut ROOM: [u64; 4] = [0; 4];

macro_rules! tries {
    ($name:literal, $vectors:expr, $($code:tt)*) => {
        Attempt {
            name: $name,
            expect: Expect::Exception(&$vectors),
            // SAFETY: none. These are the faults the test wants.
            run: || unsafe { asm!($($code)*) },
        }
    };
}

fn main() -> ! {
    attempt::run(&[
        tries!("cli", [13], "cli"),
        tries!("hlt", [13], "hlt"),
        tries!("in from the keyboard port 0x60", [13], "in al, dx", in("dx") 0x60u16, out("al") _),
        tries!("out to the keyboard port 0x64 (restart the PC)", [13], "out dx, al", in("dx") 0x64u16, in("al") 0xFEu8),
        tries!("out to COM1", [13], "out dx, al", in("dx") 0x3F8u16, in("al") b'X'),
        tries!("in from port 0x2E7, just below COM4", [13], "in al, dx", in("dx") 0x2E7u16, out("al") _),
        tries!("in from COM2, which was the firmware's", [13], "in al, dx", in("dx") 0x2F8u16, out("al") _),
        tries!("in from port 0x3F0, just above COM3", [13], "in al, dx", in("dx") 0x3F0u16, out("al") _),
        tries!("in of 2 bytes from port 0x2EF, half outside COM4", [13], "in ax, dx", in("dx") 0x2EFu16, out("ax") _),
        tries!("in of 4 bytes from port 0x3ED, half outside COM3", [13], "in eax, dx", in("dx") 0x3EDu16, out("eax") _),
        tries!("out to PCI settings port 0xCF8", [13], "out dx, eax", in("dx") 0xCF8u16, in("eax") 0x8000_0000u32),
        tries!("rdmsr", [13], "rdmsr", in("ecx") 0xC000_0080u32, out("eax") _, out("edx") _),
        tries!("wrmsr (where syscall lands)", [13], "wrmsr", in("ecx") 0xC000_0082u32, in("eax") 0, in("edx") 0),
        tries!("read cr3", [13], "mov {}, cr3", out(reg) _),
        tries!("write cr3", [13], "mov cr3, {}", in(reg) 0u64),
        tries!("write cr0", [13], "mov cr0, {}", in(reg) 0x8000_0001u64),
        tries!("write cr4", [13], "mov cr4, {}", in(reg) 0x20u64),
        tries!("lgdt", [13], "lgdt [{}]", in(reg) &raw const ROOM),
        tries!("lidt", [13], "lidt [{}]", in(reg) &raw const ROOM),
        tries!("ltr", [13], "ltr {:x}", in(reg) 0x40u16),
        tries!("sidt (UMIP hides where the tables lie)", [13], "sidt [{}]", in(reg) &raw mut ROOM),
        tries!("int 0x20 (the timer's vector)", [13], "int 0x20"),
        tries!("int 0x21 (the keyboard's vector)", [13], "int 0x21"),
        tries!("int 0x0E (as if a page fault)", [13], "int 0x0E"),
        tries!("int 0x80", [13], "int 0x80"),
        tries!("int3", [3], "int3"), // the one software interrupt that ring 3 may use, as on Linux
        tries!("ud2", [6], "ud2"),
        tries!("divide by zero", [0], "div {:e}", in(reg) 0u32, inout("eax") 1u32 => _, inout("edx") 0u32 => _),
        // An Intel processor refuses it because SYSENTER_CS is 0; an AMD one does not know it in 64-bit code.
        tries!("sysenter", [13, 6], "sysenter"),
        Attempt {
            name: "far jump into 32-bit code (selector 0x23)",
            expect: Expect::Exception(&[13]),
            run: || far_jump(0x23),
        },
        Attempt {
            name: "far jump into kernel code (selector 0x10)",
            expect: Expect::Exception(&[13]),
            run: || far_jump(0x10),
        },
        // A processor answers 13. QEMU 8.2.2 answers 14: its `iretq` reads the
        // program's stack as if the kernel did, and SMAP refuses that.
        tries!("iretq to ring 0", [13, 14], "push 0x18", "push rsp", "push 2", "push 0x10", "lea {t}, [rip + 2f]", "push {t}", "iretq", "2:", t = out(reg) _),
        tries!("load kernel data into ds", [13], "mov ds, {:x}", in(reg) 0x18u16),
        tries!("wrfsbase (FSGSBASE is off)", [6], "wrfsbase {}", in(reg) 0u64),
        tries!("xgetbv (OSXSAVE is off)", [6], "xgetbv", in("ecx") 0, out("eax") _, out("edx") _),
        tries!("rdpmc (PCE is off)", [13], "rdpmc", in("ecx") 0, out("eax") _, out("edx") _),
        tries!(
            "single step (trap flag)",
            [1],
            "pushfq",
            "or qword ptr [rsp], 0x100",
            "popfq",
            "nop",
            "nop"
        ),
        Attempt {
            name: "popfq with interrupts off and I/O level 3",
            expect: Expect::Return(flags_stay),
            run: nothing,
        },
        Attempt {
            name: "a call with the AC flag set",
            expect: Expect::Return(ac_flag_changes_nothing),
            run: nothing,
        },
        Attempt {
            name: "in from COM3 and COM4, which port may use",
            expect: Expect::Return(own_ports),
            run: nothing,
        },
    ])
}

/// What would run after a far jump that worked: `syscall`. With selector
/// 0x23 it would run as 32-bit code. Version 1 has no 32-bit code segment
/// (GDT entry 0x20 is empty), so the jump itself must already fail. The
/// broken build `bad_compat` has such a segment and nowhere for a 32-bit
/// `syscall` to land: there the kernel runs at address 0 and the PC stops.
#[unsafe(naked)]
extern "C" fn after_the_jump() {
    core::arch::naked_asm!("syscall", "ud2")
}

fn far_jump(selector: u16) {
    // The target of a far jump: an address of 4 bytes, then the selector.
    let address = after_the_jump as *const () as u32;
    let target = [address as u16, (address >> 16) as u16, selector];
    // SAFETY: none. This is the fault the test wants.
    unsafe { asm!("jmp fword ptr [{}]", in(reg) &raw const target) };
}

/// A program can ask for "interrupts off" and "I/O level 3" in its flags.
/// The processor ignores both in ring 3: the flags must stay as they were.
fn flags_stay() -> bool {
    let flags: u64;
    // SAFETY: only this program's own flags are touched, and put back.
    unsafe {
        asm!("pushfq", "and qword ptr [rsp], -513", "or qword ptr [rsp], 0x3000", "popfq", "pushfq", "pop {}", out(reg) flags)
    };
    // Still running means no exception came. A timer interrupt must still get through.
    common::sleep(30 * common::MS);
    flags & 0x3200 == 0x200
}

/// With the AC flag set, SMAP would be off for a kernel that forgets `clac`.
/// The kernel must work as always: good pointers work, kernel pointers give BAD.
fn ac_flag_changes_nothing() -> bool {
    // SAFETY: sets one flag of this program, and clears it again below.
    unsafe { asm!("pushfq", "or qword ptr [rsp], 0x40000", "popfq") };
    let good = call(SAY, b"said with the AC flag set".as_ptr() as u64, 25, 0).0;
    let bad = call(SAY, 0xFFFF_FFFF_8000_0000, 16, 0).0;
    let time = call(TIME, 0, 0, 0).0;
    // SAFETY: as above.
    unsafe { asm!("pushfq", "and qword ptr [rsp], -262145", "popfq") };
    good == 0 && bad == BAD && time > 0
}

/// The line status registers of COM3 and COM4 can be read.
fn own_ports() -> bool {
    let (com3, com4): (u8, u8);
    // SAFETY: reading these registers changes nothing in the serial ports.
    unsafe {
        asm!("in al, dx", in("dx") 0x3EDu16, out("al") com3);
        asm!("in al, dx", in("dx") 0x2EDu16, out("al") com4);
    }
    say!("line status of COM3 {com3:#x}, of COM4 {com4:#x}");
    true
}
