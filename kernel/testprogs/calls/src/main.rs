//! Test program "calls": passes wrong pointers, lengths and numbers to every
//! kernel call and checks the answer (section 7): BAD for what is not
//! allowed, NO for what is not its own, and "then nothing has happened".
//! It also checks the good cases, so that a kernel that refuses everything
//! does not pass.
//!
//! It runs in the place of the door: the door has many wires, may LOOK at
//! the gate and may RESET. The program "echo" sits in the place of the
//! screen, at the other end of wire 0. Wire 1 leads to history, which is not
//! in the test image, so nothing ever takes a message out of it.
//!
//! At the end it says one line: `N checks passed, 0 failed`.
#![no_std]
#![no_main]

extern crate alloc;

#[path = "../../common.rs"]
mod common;

use abi::layout::{
    DIRECT_MAP, FLOOR_BASE, KERNEL_BASE, KERNEL_IO, KERNEL_STACKS, STACK_TOP, START_INFO,
};
use abi::{
    BAD, BIG, EMPTY, FULL, GATE_CLOSED, GO, KEY, LOOK, LOOK_GATE, MSG_MAX, NO, NO_LIMIT, RANDOM,
    RECV, RESET, SAY, SEND, TIME, UNTIL, W_HISTORY, W_SCREEN, WorldLook, fresh, msg, room,
};
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use common::{MS, call};

rt::program!(main);

/// Fills rbx, rdx, rsi, rdi, rbp, r8, r9, r10 and r12 to r15 from `fill`,
/// makes the call KEY (which answers NO to the door and has no reason to
/// touch anything), and stores the same twelve registers into `kept`.
#[unsafe(naked)]
unsafe extern "C" fn call_with_full_registers(fill: &[u64; 12], kept: &mut [u64; 12]) -> u64 {
    core::arch::naked_asm!(
        "push rbx",
        "push rbp",
        "push r12",
        "push r13",
        "push r14",
        "push r15",
        "push rsi",
        "mov rax, rdi",
        "mov rbx, [rax]",
        "mov rdx, [rax + 8]",
        "mov rsi, [rax + 16]",
        "mov rdi, [rax + 24]",
        "mov rbp, [rax + 32]",
        "mov r8, [rax + 40]",
        "mov r9, [rax + 48]",
        "mov r10, [rax + 56]",
        "mov r12, [rax + 64]",
        "mov r13, [rax + 72]",
        "mov r14, [rax + 80]",
        "mov r15, [rax + 88]",
        "mov eax, 49",
        "syscall",
        "pop rcx", // `kept`; rcx is lost in a call anyway
        "mov [rcx], rbx",
        "mov [rcx + 8], rdx",
        "mov [rcx + 16], rsi",
        "mov [rcx + 24], rdi",
        "mov [rcx + 32], rbp",
        "mov [rcx + 40], r8",
        "mov [rcx + 48], r9",
        "mov [rcx + 56], r10",
        "mov [rcx + 64], r12",
        "mov [rcx + 72], r13",
        "mov [rcx + 80], r14",
        "mov [rcx + 88], r15",
        "pop r15",
        "pop r14",
        "pop r13",
        "pop r12",
        "pop rbp",
        "pop rbx",
        "ret",
    )
}

struct Checks {
    passed: u32,
    failed: u32,
}

impl Checks {
    fn check(&mut self, what: &str, ok: bool, got: String) {
        if ok {
            self.passed += 1;
        } else {
            self.failed += 1;
            say!("FAILED: {what}: got {got}");
        }
    }

    /// The call must answer exactly `want` in rax.
    fn answer(&mut self, what: &str, got: i64, want: i64) {
        self.check(what, got == want, alloc::format!("{got}, want {want}"));
    }
}

fn main() -> ! {
    let mut c = Checks {
        passed: 0,
        failed: 0,
    };
    let info = rt::info();
    let heap_end = info.heap + info.heap_len;
    let good = vec![0x5Au8; 2 * MSG_MAX];
    let good_at = good.as_ptr() as u64;

    // Places where a program has nothing to read: (name, address).
    let stack_len = 256 * 1024;
    let never = [
        ("address 0", 0),
        ("an empty page", 0x1000),
        ("the kernel's code", KERNEL_BASE),
        ("the kernel's data", KERNEL_BASE + 0x8000),
        ("the direct map", DIRECT_MAP + 0x10_0000),
        (
            "my own heap through the direct map",
            DIRECT_MAP + 0x200_0000,
        ),
        ("the device registers of the kernel", KERNEL_IO),
        ("the kernel stack", KERNEL_STACKS + 0x8000),
        ("the first address that is none", 1 << 47),
        ("a twin of my code above bit 47", 1 << 48 | FLOOR_BASE),
        (
            "a twin of my heap in the upper half",
            0xFFFF_0000_0000_0000 | info.heap,
        ),
        ("the top of the lower half", (1 << 47) - 4096),
        ("the last 8 bytes of my heap and 8 more", heap_end - 8),
        ("the empty page below my stack", STACK_TOP - stack_len - 8),
        ("the end of all addresses", u64::MAX - 7),
        ("the last byte and round the corner", u64::MAX),
    ];
    // Places it can read but must not get results into.
    let read_only = [("my own code", FLOOR_BASE), ("my StartInfo", START_INFO)];

    // --- what the kernel told this program at its start -------------------
    c.check(
        "the door gets no machine key",
        info.key == [0; 32],
        String::new(),
    );
    let (fb, dma, world) = (info.fb, info.dma, info.world_base);
    c.check(
        "the door gets no screen and no device",
        (fb, dma, world) == (0, 0, [0, 0]),
        String::new(),
    );
    c.check(
        "StartInfo names this program",
        info.me == abi::DOOR as u32 && info.starts >= 1,
        String::new(),
    );

    // --- numbers ---------------------------------------------------------
    for number in [
        0,
        6,
        15,
        16,
        17,
        18,
        19,
        20,
        31,
        32,
        33,
        34,
        35,
        36,
        39,
        42,
        47,
        50,
        55,
        57,
        255,
        1 << 32 | 1,
        u64::MAX,
    ] {
        c.answer(
            &alloc::format!("call number {number}"),
            call(number, 0, 0, 0).0,
            NO,
        );
    }
    c.answer("GO is the screen's call", call(GO, 0, 0, 0).0, NO);
    c.answer("KEY is the screen's call", call(KEY, 0, 0, 0).0, NO);

    // --- SEND ------------------------------------------------------------
    let quiet = W_HISTORY as u64; // a wire of mine that nobody empties
    for (name, at) in never {
        c.answer(
            &alloc::format!("SEND from {name}"),
            call(SEND, quiet, at, 16).0,
            BAD,
        );
    }
    for (name, at) in read_only {
        c.answer(
            &alloc::format!("SEND from {name}"),
            call(SEND, quiet, at, 16).0,
            0,
        );
    }
    for len in [0, MSG_MAX as u64 + 1, 1 << 32, u64::MAX] {
        c.answer(
            &alloc::format!("SEND with length {len}"),
            call(SEND, quiet, good_at, len).0,
            BAD,
        );
    }
    for wire in [9, 10, 11, 12, 13, 64, 1 << 32, u64::MAX] {
        c.answer(
            &alloc::format!("SEND on wire {wire}"),
            call(SEND, wire, good_at, 16).0,
            NO,
        );
        c.answer(
            &alloc::format!("RECV on wire {wire}"),
            call(RECV, wire, good_at, 16).0,
            NO,
        );
    }
    // Two messages of 16 bytes lie in the quiet wire now. Take stock by
    // filling it: a longest message fits once more, then nothing does.
    c.check(
        "room(1) before filling",
        rt::wait(room(W_HISTORY), 0) == room(W_HISTORY),
        String::new(),
    );
    c.answer(
        "SEND of a longest message",
        call(SEND, quiet, good_at, MSG_MAX as u64).0,
        0,
    );
    c.answer(
        "SEND into a wire without room for it",
        call(SEND, quiet, good_at, MSG_MAX as u64).0,
        FULL,
    );
    c.check(
        "room(1) when a longest message does not fit",
        rt::wait(room(W_HISTORY), 0) == 0,
        String::new(),
    );
    let rest = MSG_MAX as u64 - 2 * (16 + 8) - 8;
    c.answer(
        "SEND that fills the wire to the last byte",
        call(SEND, quiet, good_at, rest).0,
        0,
    );
    c.answer(
        "SEND of 1 byte into a full wire",
        call(SEND, quiet, good_at, 1).0,
        FULL,
    );
    c.answer(
        "SEND from a bad place into a full wire",
        call(SEND, quiet, 0, 1).0,
        BAD,
    );

    // --- RECV ------------------------------------------------------------
    let mut room_for = vec![0u8; 2 * MSG_MAX];
    let to = room_for.as_mut_ptr() as u64;
    let mine = W_SCREEN as u64;
    c.answer("RECV from an empty wire", call(RECV, mine, to, 64).0, EMPTY);
    c.answer(
        "RECV from the quiet wire",
        call(RECV, quiet, to, 64).0,
        EMPTY,
    );
    // Now let echo send something back, and try every wrong place first.
    c.answer(
        "SEND to echo",
        call(SEND, mine, b"ping to echo".as_ptr() as u64, 12).0,
        0,
    );
    c.check(
        "WAIT for the answer",
        rt::wait(msg(W_SCREEN), NO_LIMIT) == msg(W_SCREEN),
        String::new(),
    );
    for (name, at) in never.iter().chain(&read_only) {
        c.answer(
            &alloc::format!("RECV into {name}"),
            call(RECV, mine, *at, 64).0,
            BAD,
        );
    }
    c.answer(
        "RECV into a place that is good at first and then ends",
        call(RECV, mine, heap_end - 8, MSG_MAX as u64).0,
        BAD,
    );
    let (result, needed) = call(RECV, mine, to, 11);
    c.check(
        "RECV with too little room",
        (result, needed) == (BIG, 12),
        alloc::format!("{result} and {needed}"),
    );
    c.check(
        "msg(0) is still true after all that",
        rt::wait(msg(W_SCREEN), 0) == msg(W_SCREEN),
        String::new(),
    );
    // After all these refusals the message is still there, whole.
    c.answer("RECV of the answer", call(RECV, mine, to, 12).0, 12);
    c.check(
        "the answer is what was sent",
        &room_for[..12] == b"ping to echo",
        alloc::format!("{:?}", &room_for[..12]),
    );
    c.check(
        "nothing was written past the message",
        room_for[12..64].iter().all(|b| *b == 0),
        String::new(),
    );
    c.answer(
        "RECV after the only message",
        call(RECV, mine, to, 64).0,
        EMPTY,
    );
    c.check(
        "msg(0) is false now",
        rt::wait(msg(W_SCREEN), rt::now().0 + MS) == 0,
        String::new(),
    );
    // A longest message there and back, with more room than any message needs.
    let long: Vec<u8> = (0..MSG_MAX).map(|i| (i * 7 + i / 251) as u8).collect();
    c.answer(
        "SEND of a longest message to echo",
        call(SEND, mine, long.as_ptr() as u64, MSG_MAX as u64).0,
        0,
    );
    rt::wait(msg(W_SCREEN), NO_LIMIT);
    c.answer(
        "RECV of a longest message",
        call(RECV, mine, to, u64::MAX).0,
        MSG_MAX as i64,
    );
    c.check(
        "the longest message came back whole",
        room_for[..MSG_MAX] == long[..],
        String::new(),
    );

    // --- RANDOM ----------------------------------------------------------
    for (name, at) in never.iter().chain(&read_only) {
        c.answer(
            &alloc::format!("RANDOM into {name}"),
            call(RANDOM, *at, 16, 0).0,
            BAD,
        );
    }
    for len in [4097, 1 << 32, u64::MAX] {
        c.answer(
            &alloc::format!("RANDOM with length {len}"),
            call(RANDOM, to, len, 0).0,
            BAD,
        );
    }
    room_for[..8192].fill(0);
    c.answer("RANDOM with length 0", call(RANDOM, to, 0, 0).0, 0);
    c.answer(
        "RANDOM with length 4096",
        call(RANDOM, to + 5, 4096, 0).0,
        0,
    );
    let filled = &room_for[5..4101];
    c.check(
        "RANDOM filled its room",
        filled.iter().filter(|b| **b == 0).count() < 100,
        String::new(),
    );
    c.check(
        "RANDOM wrote nowhere else",
        room_for[..5]
            .iter()
            .chain(&room_for[4101..8192])
            .all(|b| *b == 0),
        String::new(),
    );
    let first: Vec<u8> = filled[..32].to_vec();
    call(RANDOM, to + 5, 32, 0);
    c.check(
        "RANDOM gives new bytes each time",
        room_for[5..37] != first[..],
        String::new(),
    );

    // --- SAY -------------------------------------------------------------
    for (name, at) in never {
        c.answer(
            &alloc::format!("SAY from {name}"),
            call(SAY, at, 16, 0).0,
            BAD,
        );
    }
    for len in [201, 4096, 1 << 32, u64::MAX] {
        c.answer(
            &alloc::format!("SAY with length {len}"),
            call(SAY, good_at, len, 0).0,
            BAD,
        );
    }
    let line = b"a line of 200 bytes, with a line break\nfake: line, an escape \x1b[2J and a byte \xff in it. ";
    let mut long_line = [b'.'; 200];
    long_line[..line.len()].copy_from_slice(line);
    c.answer(
        "SAY with length 200",
        call(SAY, long_line.as_ptr() as u64, 200, 0).0,
        0,
    );
    c.answer("SAY with length 0", call(SAY, 0, 0, 0).0, 0);

    // --- LOOK ------------------------------------------------------------
    for (name, at) in never.iter().chain(&read_only) {
        c.answer(
            &alloc::format!("LOOK into {name}"),
            call(LOOK, LOOK_GATE, *at, 0).0,
            BAD,
        );
    }
    for what in [4, 5, 1 << 32 | 3, u64::MAX] {
        c.answer(
            &alloc::format!("LOOK at {what}"),
            call(LOOK, what, to, 0).0,
            BAD,
        );
    }
    let mut look = WorldLook {
        state: 7,
        vector: 7,
        error: 7,
        addr: 7,
        rip: 7,
    };
    c.answer(
        "LOOK at the gate",
        call(LOOK, LOOK_GATE, &raw mut look as u64, 0).0,
        0,
    );
    let seen = (look.state, look.vector, look.error, look.addr, look.rip);
    c.check(
        "the gate is closed and was never stopped",
        seen == (GATE_CLOSED, 0, 0, 0, 0),
        alloc::format!("{seen:?}"),
    );

    // --- RESET -----------------------------------------------------------
    for program in [0, 1, 2, 9, 255, 1 << 32 | 8, u64::MAX] {
        c.answer(
            &alloc::format!("RESET of program {program}"),
            call(RESET, program, 0, 0).0,
            NO,
        );
    }
    // Program 8 is not in this test image. The call is allowed and changes nothing.
    c.answer("RESET of program 8", call(RESET, 8, 0, 0).0, 0);
    c.check(
        "no `fresh` from a program that is not there",
        rt::wait(fresh(2), 0) == 0,
        String::new(),
    );

    // --- TIME and WAIT ---------------------------------------------------
    let (start, add) = call(TIME, 0, 0, 0);
    let year_2026 = 1_767_225_600_000_000_000u64;
    c.check(
        "TIME knows the date",
        (start as u64 + add) > year_2026,
        alloc::format!("{start} + {add}"),
    );
    c.answer(
        "WAIT with a time and no events",
        rt::wait(0, start as u64 + 50 * MS) as i64,
        0,
    );
    let later = call(TIME, 0, 0, 0).0;
    c.check(
        "WAIT slept until its time",
        later - start >= 50 * MS as i64 && later - start < 2000 * MS as i64,
        alloc::format!("{} ns", later - start),
    );
    c.check(
        "WAIT returns UNTIL if it was chosen",
        rt::wait(UNTIL, later as u64 + 5 * MS) == UNTIL,
        String::new(),
    );
    c.check(
        "WAIT with a time that is over returns at once",
        rt::wait(UNTIL | msg(0), 0) == UNTIL,
        String::new(),
    );
    c.check(
        "room(0) and room(5) are true, room(1) is not",
        rt::wait(room(0) | room(1) | room(5), 0) == room(0) | room(5),
        String::new(),
    );
    c.check(
        "WAIT does not return events that were not chosen",
        rt::wait(msg(0), later as u64 + 5 * MS) == 0,
        String::new(),
    );

    // --- registers -------------------------------------------------------
    // A call loses rcx and r11 and keeps every other register (section 7).
    let fill: [u64; 12] = core::array::from_fn(|i| 0x1111_1111_1111_1111 * (i as u64 + 1));
    let mut kept = [0u64; 12];
    // SAFETY: the function saves and restores every register it uses.
    let result = unsafe { call_with_full_registers(&fill, &mut kept) };
    c.answer(
        "KEY from the door, with all registers full",
        result as i64,
        NO,
    );
    c.check(
        "a call keeps the other registers",
        kept == fill,
        alloc::format!("{kept:x?}"),
    );

    say!("{} checks passed, {} failed", c.passed, c.failed);
    common::rest()
}
