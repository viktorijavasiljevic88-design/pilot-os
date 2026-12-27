//! Every way from ring 3 into the kernel, and back (sections 7.1 and 7.3).
//!
//! An interrupt, an exception and the `syscall` instruction all end in the
//! same place, `entered`, with the same picture of the registers on the
//! kernel stack. Whoever was running has its registers saved into its
//! `Program` or `World`, and the kernel goes on with a fresh stack: it never
//! sleeps in the middle of something, so nothing of value is ever left on a
//! stack. The `syscall` or a fault of a Linux program inside a world is no
//! matter of the kernel: it ends the ENTER of its world kernel.

use crate::chips::{AGENT0, AGENT1, CARD, DISK, IOMMU_FAULT, KEYBOARD, SPURIOUS, TIMER};
use crate::cpu::{self, Global, KERNEL_STACK_TOP, inb};
use crate::kernel::{Kernel, kernel, run};
use crate::program::RSP;
use crate::wire::Who;
use crate::{calls, stop};
use abi::{
    DEV0, DEV1, DOOR, EXC, FAULT, GATE, HISTORY, KEYS, NET, PORT, SCREEN, SYSCALL, WorldRegs,
};
use core::arch::{global_asm, naked_asm};

/// The registers as the code below pushes them, lowest address first.
#[repr(C)]
pub struct Frame {
    /// rax rbx rcx rdx rsi rdi rbp, then r8 to r15: the order of `WorldRegs.gpr` without rsp.
    gpr: [u64; 15],
    vector: u64,
    error: u64,
    rip: u64,
    cs: u64,
    rflags: u64,
    rsp: u64,
    ss: u64,
}

/// Our own number for "it was the `syscall` instruction".
const CALL: u64 = 256;

/// Where `syscall` keeps the stack pointer of the program for a moment.
#[unsafe(no_mangle)]
static PROGRAM_RSP: Global<u64> = Global::new(0);

unsafe extern "C" {
    /// 256 pieces of code of 16 bytes each, one for every interrupt vector.
    pub fn interrupt_stubs();
    /// Where the `syscall` instruction lands.
    pub fn syscall_entry();
}

global_asm!(
    // Every interrupt entry starts with `cld; clac` (7.3). Without `clac`, a
    // program that sets the AC flag would switch SMAP off for the kernel.
    // Then: an error code of 0 where the processor pushes none, and the vector.
    ".global interrupt_stubs",
    ".balign 16",
    "interrupt_stubs:",
    ".set vector, 0",
    ".rept 256",
    "    .balign 16",
    "    cld",
    "    clac",
    "    .if !(vector == 8 || (vector >= 10 && vector <= 14) || vector == 17 || vector == 21 || vector == 29 || vector == 30)",
    "    push 0",
    "    .endif",
    "    push vector",
    "    jmp {both}",
    "    .set vector, vector + 1",
    ".endr",
    // `syscall` does not change the stack. Interrupts are off (SFMASK), so
    // the one processor can use one fixed place to keep the program's stack
    // pointer. #DB, NMI and #MC could still come right here; they have
    // stacks of their own. Then the same picture as for an interrupt:
    // `syscall` has put rip into rcx and the flags into r11.
    ".global syscall_entry",
    "syscall_entry:",
    "    cld",
    "    clac",
    "    mov [rip + PROGRAM_RSP], rsp",
    "    mov rsp, {stack}",
    "    push 0x2B",
    "    push qword ptr [rip + PROGRAM_RSP]",
    "    push r11",
    "    push 0x33",
    "    push rcx",
    "    push 0",
    "    push {call}",
    "    jmp {both}",
    both = sym both_ways_in,
    stack = const KERNEL_STACK_TOP,
    call = const CALL,
);

/// Saves the other registers and calls `entered`. If that returns, the
/// kernel itself was interrupted (it sleeps with interrupts on, nowhere
/// else), and it goes on where it was.
#[unsafe(naked)]
unsafe extern "C" fn both_ways_in() {
    naked_asm!(
        "push r15", "push r14", "push r13", "push r12", "push r11", "push r10", "push r9", "push r8",
        "push rbp", "push rdi", "push rsi", "push rdx", "push rcx", "push rbx", "push rax",
        "mov rdi, rsp",
        "call {entered}",
        "pop rax", "pop rbx", "pop rcx", "pop rdx", "pop rsi", "pop rdi", "pop rbp",
        "pop r8", "pop r9", "pop r10", "pop r11", "pop r12", "pop r13", "pop r14", "pop r15",
        "add rsp, 16",
        "iretq",
        entered = sym entered,
    )
}

/// Loads the registers and returns to ring 3. Only `run` calls this, and
/// `iretq` is the only instruction that ever enters ring 3 (7.3).
///
/// # Safety
/// `regs` must be the saved registers of a program or a world, or the
/// cleaned ones of a Linux program.
#[unsafe(naked)]
pub unsafe extern "C" fn enter_ring3(regs: &WorldRegs) -> ! {
    naked_asm!(
        "push 0x2B",                  // stack segment of ring 3
        "push qword ptr [rdi + 56]",  // rsp
        "push qword ptr [rdi + 136]", // rflags
        "push 0x33",                  // code segment of ring 3
        "push qword ptr [rdi + 128]", // rip
        "mov rax, [rdi]",
        "mov rbx, [rdi + 8]",
        "mov rcx, [rdi + 16]",
        "mov rdx, [rdi + 24]",
        "mov rsi, [rdi + 32]",
        "mov rbp, [rdi + 48]",
        "mov r8, [rdi + 64]",
        "mov r9, [rdi + 72]",
        "mov r10, [rdi + 80]",
        "mov r11, [rdi + 88]",
        "mov r12, [rdi + 96]",
        "mov r13, [rdi + 104]",
        "mov r14, [rdi + 112]",
        "mov r15, [rdi + 120]",
        "mov rdi, [rdi + 40]",
        "iretq",
    )
}

/// Throws the kernel stack away and goes to `run`, the one way back to ring 3.
#[unsafe(naked)]
pub unsafe extern "C" fn leave() -> ! {
    naked_asm!("mov rsp, {stack}", "call {run}", "ud2", stack = const KERNEL_STACK_TOP, run = sym run)
}

/// Everything that enters the kernel arrives here.
extern "C" fn entered(frame: &mut Frame) {
    // SAFETY: this is the one place where an interrupt, exception or call takes the state.
    let k = unsafe { kernel() };
    let from_ring3 = frame.cs & 3 == 3;
    let now = k.chips.now();
    let me = k.running.filter(|_| from_ring3);
    // The world whose Linux program was running, if it was one.
    let mut inside = None;
    if let Some(me) = me {
        // Its registers are saved, and a program's time is counted.
        let regs = k.regs(me);
        regs.gpr[..RSP].copy_from_slice(&frame.gpr[..RSP]);
        regs.gpr[RSP] = frame.rsp;
        regs.gpr[RSP + 1..].copy_from_slice(&frame.gpr[RSP..]);
        (regs.rip, regs.rflags) = (frame.rip, frame.rflags);
        (regs.fs_base, regs.gs_base) = cpu::segment_bases();
        match me {
            Who::Program(id) => k.programs[id as usize].used += now - k.since,
            Who::World(w) if k.worlds[w as usize].inside.is_some() => inside = Some(w as usize),
            Who::World(_) => {}
        }
    }
    match (frame.vector, me, inside) {
        (CALL, _, Some(w)) => k.leave(w, [SYSCALL, 0, 0, 0]),
        (CALL, Some(me), None) => calls::call(k, me, now),
        (0..=31, _, _) => exception(k, frame, me, inside),
        (vector, _, _) => interrupt(k, vector, now),
    }
    if from_ring3 {
        // SAFETY: nothing on this stack is needed any more.
        unsafe { leave() }
    }
}

fn exception(k: &mut Kernel, frame: &Frame, me: Option<Who>, inside: Option<usize>) {
    const DEBUG: u64 = 1;
    const NMI: u64 = 2;
    const PAGE_FAULT: u64 = 14;
    const MACHINE_CHECK: u64 = 18;
    let (vector, error, rip, address) = (frame.vector, frame.error, frame.rip, cpu::cr2());
    match (vector, me) {
        // NMI is no fault of whoever was running; #DB in ring 0 returns at once (7.1).
        (NMI, _) | (DEBUG, None) => {}
        (MACHINE_CHECK, _) | (_, None) => {
            stop!(
                "exception {vector} in the kernel at {rip:#x}, error {error:#x}, address {address:#x}"
            )
        }
        (_, Some(Who::Program(id))) => k.program_fault(
            id as usize,
            format_args!("exception {vector} at {rip:#x}, error {error:#x}, address {address:#x}"),
        ),
        (_, Some(Who::World(w))) => match (inside, vector) {
            (Some(w), PAGE_FAULT) => k.leave(w, [FAULT, vector, error, address]),
            (Some(w), _) => k.leave(w, [EXC, vector, error, 0]),
            (None, PAGE_FAULT) => k.world_fault(w, vector, error, address),
            (None, _) => k.world_fault(w, vector, error, 0),
        },
    }
}

fn interrupt(k: &mut Kernel, vector: u64, now: u64) {
    match vector {
        // The way back asks who runs now, and sets the timer again.
        TIMER => k.chips.rings = 0,
        KEYBOARD => {
            // If port 0x64 bit 0 is set, read port 0x60. F12 closes the gate
            // right here, inside the interrupt, so no program can delay it.
            if inb(0x64) & 1 != 0 {
                let code = inb(0x60);
                if k.gate.key(&mut k.keys, code, now) {
                    k.raise(SCREEN, GATE);
                    k.raise(DOOR, GATE);
                }
                k.raise(SCREEN, KEYS);
            }
        }
        AGENT0 => k.raise(PORT, DEV0),
        AGENT1 => k.raise(PORT, DEV1),
        IOMMU_FAULT => k.refused(),
        DISK => k.raise(HISTORY, DEV0),
        CARD => k.raise(NET, DEV0),
        SPURIOUS => return, // not a real interrupt: nothing to answer
        _ => k.odd(format_args!("unexpected interrupt {vector}")),
    }
    k.chips.end_of_interrupt();
}
