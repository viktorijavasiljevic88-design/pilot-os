//! Test program "keeper": plays history and tests its four calls, PAUSE,
//! TAKE, PUT and RUN, with a world of its own (contract, section 7).
//!
//! The world is a few instructions (`world_code` below). Each job of it
//! starts with PUT: rip is the first instruction of the job, and the other
//! registers are its arguments. A job writes to known pages in one known way.
//! So TAKE must name exactly these pages: a page that is missing there would
//! be missing in every moment that the real history saves.
//!
//! The gate must be open: worlds run only then.
#![no_std]
#![no_main]

extern crate alloc;

#[path = "../../common.rs"]
mod common;

use abi::*;
use alloc::boxed::Box;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use common::{MS, call, rest, sleep};
use core::arch::{asm, global_asm};

rt::program!(main);

// World pages that the jobs use. Nothing else in the world is ever written.
const PLAIN: usize = 300; // written by the world kernel in the flat view
const SHARED: usize = 301; // written by the Linux program through its space
const CODE: usize = 302; // the Linux program
const FRAME: usize = 303; // its registers: the kernel writes them
const LIST: usize = 304; // the entries for MAP
const DRAWN: usize = 305; // written by RANDOM, together with the page behind it
/// Where the space shows SHARED and CODE.
const AT_SHARED: u64 = 0x60_0000;
const AT_CODE: u64 = 0x40_0000;

global_asm!(
    ".section .rodata.world, \"a\"",
    ".global world_code, job_plain, job_linux, job_random, job_count, job_counted, job_inside, job_break, job_sleep, world_code_end",
    "world_code:",
    // rdi = where: write one byte in the flat view.
    "job_plain: mov byte ptr [rdi], 1",
    "    jmp 9f",
    // r8 = the list for MAP, r9 = the frame, r14 = what follows on ENTER:
    // 0 nothing, 1 CLEAR, 2 UNMAP of the page, 3 MAP of another page over it.
    "job_linux: mov eax, 17", // MAP of two entries into space 1
    "    mov edi, 1",
    "    mov rsi, r8",
    "    mov edx, 2",
    "    syscall",
    "    mov r12, rax",
    "    mov eax, 16", // ENTER
    "    mov edi, 1",
    "    mov rsi, r9",
    "    mov rdx, -2",
    "    syscall",
    "    mov r13, rax",
    "    mov edi, 1",
    "    cmp r14d, 1",
    "    jb 9f",
    "    ja 2f",
    "    mov eax, 19", // CLEAR
    "    syscall",
    "    jmp 9f",
    "2:  mov edx, 1",
    "    cmp r14d, 2",
    "    ja 3f",
    "    mov eax, 18", // UNMAP
    "    mov esi, 0x600000",
    "    syscall",
    "    jmp 9f",
    "3:  mov eax, 17", // MAP
    "    lea rsi, [r8 + 32]",
    "    syscall",
    "    jmp 9f",
    // rdi = where, rsi = how many random bytes.
    "job_random: mov eax, 5",
    "    syscall",
    "    mov r13, rax",
    "    jmp 9f",
    // Counts for ever, in rbx and at rdi.
    "job_count: inc rbx",
    "job_counted: mov [rdi], rbx",
    "    jmp job_count",
    // As job_linux, but enters again and again.
    "job_inside: mov eax, 17",
    "    mov edi, 1",
    "    mov rsi, r8",
    "    mov edx, 2",
    "    syscall",
    "4:  mov eax, 16",
    "    mov edi, 1",
    "    mov rsi, r9",
    "    mov rdx, -2",
    "    syscall",
    "    mov r13, rax",
    "    jmp 4b",
    "job_break: ud2",
    // rdi and rsi = what the second WAIT waits for, r8 = where: writes 1 when
    // the first WAIT is over (it gives PUTBACK), and 2 when it woke up again.
    "job_sleep: mov eax, 3",
    "    syscall",
    "    mov qword ptr [r8], 1",
    "    mov eax, 3",
    "    syscall",
    "    mov r13, rax",
    "    mov qword ptr [r8], 2",
    "9:  mov eax, 3", // WAIT for nothing, for ever
    "    xor edi, edi",
    "    mov rsi, -1",
    "    syscall",
    "    jmp 9b",
    "world_code_end:",
    ".text",
);

unsafe extern "C" {
    static world_code: u8;
    static job_plain: u8;
    static job_linux: u8;
    static job_random: u8;
    static job_count: u8;
    static job_counted: u8;
    static job_inside: u8;
    static job_break: u8;
    static job_sleep: u8;
    static world_code_end: u8;
}

/// The flat-view address of a world page.
fn flat(page: usize) -> u64 {
    WBASE + page as u64 * PAGE
}

/// The flat-view address of a place in `world_code`, which lies at world page 256.
fn job(label: &'static u8) -> u64 {
    flat(256) + (&raw const *label as u64 - &raw const world_code as u64)
}

/// The bits of MXCSR that this processor knows, as FXSAVE gives them. With
/// Intel they are 0xFFFF, with AMD 0x2FFFF.
fn mxcsr_bits() -> u32 {
    #[repr(C, align(16))]
    struct Area([u8; 512]);
    let mut area = Area([0; 512]);
    // SAFETY: FXSAVE writes 512 bytes, and the area has that size and begins at a multiple of 16.
    unsafe {
        asm!("fxsave64 [{}]", in(reg) area.0.as_mut_ptr(), options(nostack, preserves_flags));
    }
    match u32::from_le_bytes(area.0[28..32].try_into().unwrap()) {
        0 => 0xFFBF,
        bits => bits,
    }
}

struct Keeper {
    base: *mut u8,
    pages: usize,
    good: u32,
    bad: u32,
}

fn regs() -> Box<WorldRegs> {
    // SAFETY: plain numbers; all zero is valid.
    let mut regs: Box<WorldRegs> = Box::new(unsafe { core::mem::zeroed() });
    regs.fx[..2].copy_from_slice(&FCW_START.to_le_bytes());
    regs.fx[24..28].copy_from_slice(&MXCSR_START.to_le_bytes());
    regs
}

fn put(regs: &WorldRegs) -> i64 {
    call(PUT, 0, &raw const *regs as u64, 0).0
}

fn run_for(ns: u64) -> i64 {
    call(RUN, 0, rt::now().0 + ns, 0).0
}

impl Keeper {
    fn check(&mut self, name: &str, ok: bool, detail: String) {
        if ok {
            self.good += 1;
        } else {
            self.bad += 1;
            say!("FAILED {name}: {detail}");
        }
    }

    fn is(&mut self, name: &str, got: i64, want: i64) {
        self.check(name, got == want, alloc::format!("{got}, not {want}"));
    }

    /// World memory in this program's view.
    fn page(&self, page: usize) -> &'static mut [u8] {
        assert!(page < self.pages);
        // SAFETY: the kernel shows history all pages of the world here, and the world does not run now.
        unsafe { core::slice::from_raw_parts_mut(self.base.add(page * 4096), 4096) }
    }

    fn number(&self, page: usize) -> u64 {
        // SAFETY: as above. Volatile, because the world changes it.
        unsafe { self.base.add(page * 4096).cast::<u64>().read_volatile() }
    }

    /// TAKE: the registers and the pages that it names.
    fn take(&mut self) -> (Box<WorldRegs>, Vec<usize>) {
        let (mut taken, mut marks) = (regs(), vec![0u64; self.pages.div_ceil(64)]);
        let count = call(TAKE, 0, &raw mut *taken as u64, marks.as_mut_ptr() as u64).0;
        let pages: Vec<usize> = (0..self.pages)
            .filter(|page| marks[page / 64] >> (page % 64) & 1 != 0)
            .collect();
        self.is(
            "TAKE gives the number of the pages",
            count,
            pages.len() as i64,
        );
        (taken, pages)
    }

    /// One job from its start, 30 ms long, and what TAKE says then.
    fn job(
        &mut self,
        label: &'static u8,
        set: impl FnOnce(&mut WorldRegs),
    ) -> (Box<WorldRegs>, Vec<usize>) {
        let mut start = regs();
        start.rip = job(label);
        set(&mut start);
        self.is("PUT", put(&start), 0);
        self.is("RUN", run_for(1000 * MS), 0);
        sleep(30 * MS);
        self.is("PAUSE says that it ran", call(PAUSE, 0, 0, 0).0, 1);
        self.take()
    }

    fn pages_are(&mut self, name: &str, got: &[usize], want: &[usize]) {
        self.check(
            name,
            got == want,
            alloc::format!("TAKE names {got:?}, not {want:?}"),
        );
    }

    /// Wrong states, numbers and pointers.
    fn refusals(&mut self) {
        let (mut r, marks) = (regs(), vec![0u64; self.pages.div_ceil(64)]);
        let (at, bits) = (&raw mut *r as u64, marks.as_ptr() as u64);
        self.is("PAUSE of an Empty world", call(PAUSE, 0, 0, 0).0, STATE);
        self.is("TAKE of an Empty world", call(TAKE, 0, at, bits).0, STATE);
        self.is("RUN of an Empty world", run_for(MS), STATE);
        self.is(
            "PUT into a world that is not in this build",
            call(PUT, 1, at, 0).0,
            BAD,
        );
        for number in [PAUSE, TAKE, PUT, RUN] {
            self.is("a call for world 2", call(number, 2, at, bits).0, BAD);
        }
        self.is("PUT from a bad pointer", call(PUT, 0, 0x1000, 0).0, BAD);
        for change in 0..3 {
            let mut wrong = regs();
            match change {
                0 => wrong.rip = USER_TOP,
                1 => wrong.fs_base = USER_TOP,
                _ => wrong.gs_base = 0xFFFF_8000_0000_0000,
            }
            self.is("PUT of an address at or above USER_TOP", put(&wrong), BAD);
        }
        self.is(
            "after bad PUTs the world is still Empty",
            call(PAUSE, 0, 0, 0).0,
            STATE,
        );

        r.rip = job(unsafe { &job_plain });
        r.gpr[5] = flat(PLAIN);
        r.rflags = !0x100; // all but single-step, which would stop the world at once
        r.fx[24..28].fill(0xFF);
        self.is("PUT", put(&r), 0);
        self.is("RUN with 31 s", run_for(LEASE + 1000 * MS), BAD);
        self.is("PAUSE says that it has not run", call(PAUSE, 0, 0, 0).0, 0);
        let (taken, pages) = self.take();
        self.pages_are("after PUT no page counts as written", &pages, &[]);
        let mxcsr = u32::from_le_bytes(taken.fx[24..28].try_into().unwrap());
        let clean = taken.rflags & !0x24_0DD5 == 0x202 && mxcsr == mxcsr_bits();
        self.check(
            "PUT cleans the flags and MXCSR",
            clean,
            alloc::format!("{:#x} {mxcsr:#x}", taken.rflags),
        );
        self.is("RUN", run_for(1000 * MS), 0);
        self.is("RUN of a Running world", run_for(MS), STATE);
        self.is("TAKE of a Running world", call(TAKE, 0, at, bits).0, STATE);
        self.is("PUT into a Running world", put(&r), STATE);
        self.is("PAUSE", call(PAUSE, 0, 0, 0).0, 0);
        self.is(
            "TAKE to a bad pointer",
            call(TAKE, 0, at, START_INFO).0,
            BAD,
        );
        self.is(
            "TAKE of the registers to a bad pointer",
            call(TAKE, 0, 0x1000, bits).0,
            BAD,
        );
    }

    /// Every way to write to a page, and what TAKE says about it.
    fn written_pages(&mut self) {
        let (_, pages) = self.job(unsafe { &job_plain }, |r| r.gpr[5] = flat(PLAIN));
        self.pages_are("written in the flat view", &pages, &[PLAIN]);
        self.is(
            "PAUSE of a world that slept since",
            call(PAUSE, 0, 0, 0).0,
            0,
        );
        let (_, pages) = self.take();
        self.pages_are("a second TAKE names nothing", &pages, &[]);
        let mut start = regs();
        (start.rip, start.gpr[5]) = (job(unsafe { &job_plain }), flat(PLAIN));
        for _ in 0..2 {
            self.is("PUT", put(&start), 0);
            self.is("RUN", run_for(1000 * MS), 0);
            sleep(20 * MS);
            call(PAUSE, 0, 0, 0);
        }
        self.is("PUT over pages that no TAKE has named", put(&start), 0);
        let (_, pages) = self.take();
        self.pages_are("PUT forgets what was written before", &pages, &[]);

        for (then, name) in [
            (0, "written in a space"),
            (1, "written in a space that was emptied since"),
            (2, "written in a space, the page taken out since"),
            (3, "written in a space, another page put over it since"),
        ] {
            // mov dword [AT_SHARED], 0x1234; syscall
            self.linux_program(&[
                0xC7, 0x04, 0x25, 0, 0, 0x60, 0, 0x34, 0x12, 0, 0, 0x0F, 0x05,
            ]);
            self.page(SHARED)[0] = 0;
            let (taken, pages) = self.job(unsafe { &job_linux }, |r| {
                (r.gpr[8], r.gpr[9], r.gpr[14]) = (flat(LIST), FRAME as u64 * PAGE, then);
            });
            self.pages_are(name, &pages, &[SHARED, FRAME]);
            self.is("MAP in the world", taken.gpr[12] as i64, 2);
            self.is("ENTER in the world", taken.gpr[13] as i64, SYSCALL as i64);
            self.is(
                "the byte in world memory",
                self.page(SHARED)[0] as i64,
                0x34,
            );
        }

        let (taken, pages) = self.job(unsafe { &job_random }, |r| {
            (r.gpr[5], r.gpr[4]) = (flat(DRAWN) + 4000, 200);
        });
        self.is("RANDOM in the world", taken.gpr[13] as i64, 0);
        self.pages_are(
            "written by the kernel for RANDOM",
            &pages,
            &[DRAWN, DRAWN + 1],
        );
    }

    /// A Linux program in CODE, its frame, and the list for MAP.
    fn linux_program(&mut self, code: &[u8]) {
        self.page(CODE)[..code.len()].copy_from_slice(code);
        let frame = self.page(FRAME);
        frame.fill(0);
        frame[128..136].copy_from_slice(&AT_CODE.to_le_bytes());
        frame[512..514].copy_from_slice(&FCW_START.to_le_bytes());
        frame[536..540].copy_from_slice(&MXCSR_START.to_le_bytes());
        let list = [
            (AT_SHARED, SHARED, MAP_WRITE),
            (AT_CODE, CODE, MAP_RUN),
            (AT_SHARED, PLAIN, 0), // for "another page over it"
        ];
        for (n, (vaddr, page, rights)) in list.into_iter().enumerate() {
            let entry = &mut self.page(LIST)[n * 16..][..16];
            entry[..8].copy_from_slice(&vaddr.to_le_bytes());
            entry[8..12].copy_from_slice(&(page as u32).to_le_bytes());
            entry[12..].copy_from_slice(&rights.to_le_bytes());
        }
    }

    /// The lease, going back, and PAUSE in the middle of an ENTER.
    fn time_and_back(&mut self) {
        let (then, _) = self.job(unsafe { &job_count }, |r| r.gpr[5] = flat(PLAIN));
        let at_moment = self.number(PLAIN);
        // A real processor can be stopped between the two instructions: then the register is one ahead.
        let ahead = u64::from(then.rip == job(unsafe { &job_counted }));
        self.is(
            "the register and the memory of a moment",
            then.gpr[1] as i64,
            (at_moment + ahead) as i64,
        );

        self.is("RUN for 30 ms", run_for(30 * MS), 0);
        let (before, events) = (rt::now().0, rt::wait(want(0), rt::now().0 + 2000 * MS));
        let took = (rt::now().0 - before) / MS;
        self.check(
            "want comes when the lease is over",
            events == want(0) && took >= 29,
            alloc::format!("{events:#x} after {took} ms"),
        );
        let stood = self.number(PLAIN);
        sleep(50 * MS);
        self.is(
            "after the lease the count stands",
            self.number(PLAIN) as i64,
            stood as i64,
        );
        self.check(
            "in its lease the world counted",
            stood > at_moment,
            alloc::format!("{at_moment}, then {stood}"),
        );
        self.is(
            "want is told once",
            rt::wait(want(0), rt::now().0 + MS) as i64,
            0,
        );
        self.is("PAUSE", call(PAUSE, 0, 0, 0).0, 1);

        // The turns of the world are 10 ms long. These leases end in the middle
        // of one. Other programs wake up now and then, and this machine can
        // be busy, so most of them must be right, not all.
        let mut took = [0; 8];
        for one in &mut took {
            let began = rt::now().0;
            run_for(25 * MS);
            rt::wait(want(0), began + 2000 * MS);
            *one = (rt::now().0 - began) / MS;
            call(PAUSE, 0, 0, 0);
        }
        let sharp = took.iter().filter(|ms| (24..29).contains(*ms)).count();
        self.check(
            "a lease ends in the middle of a turn",
            sharp >= 6,
            alloc::format!("leases of 25 ms lasted {took:?} ms"),
        );

        // Back to the moment: the page and the registers.
        self.page(PLAIN)[..8].copy_from_slice(&at_moment.to_le_bytes());
        self.is("PUT of the moment", put(&then), 0);
        self.is("RUN", run_for(1000 * MS), 0);
        sleep(2 * MS);
        call(PAUSE, 0, 0, 0);
        let again = self.number(PLAIN);
        self.check(
            "the count goes on from the moment",
            (at_moment + 1..stood).contains(&again),
            alloc::format!("moment {at_moment}, on to {stood}, back, {again}"),
        );

        // inc qword [AT_SHARED]; jmp to it
        self.linux_program(&[0x48, 0xFF, 0x04, 0x25, 0, 0, 0x60, 0, 0xEB, 0xF6]);
        let mut seen = String::new();
        let found = (0..5).any(|_| {
            self.page(SHARED).fill(0);
            let (taken, _) = self.job(unsafe { &job_inside }, |r| {
                (r.gpr[8], r.gpr[9]) = (flat(LIST), FRAME as u64 * PAGE);
            });
            let frame = self.page(FRAME);
            let word = |at: usize| u64::from_le_bytes(frame[at..at + 8].try_into().unwrap());
            let (rax, rip, reason) = (taken.gpr[0], word(128), word(160));
            seen = alloc::format!(
                "rax {rax}, rip {rip:#x}, reason {reason}, count {}",
                self.number(SHARED)
            );
            // Now and then PAUSE meets the world kernel between two ENTERs.
            rax == TIMEUP
                && reason == TIMEUP
                && (AT_CODE..AT_CODE + 10).contains(&rip)
                && self.number(SHARED) > 1000
        });
        self.check("PAUSE ends an ENTER in progress with TIMEUP", found, seen);
    }

    /// A world that waits in WAIT(mask, until), then PAUSE and TAKE. Gives
    /// what TAKE gave: the registers from before the WAIT.
    fn asleep(&mut self, mask: u64, until: u64) -> Box<WorldRegs> {
        let (taken, _) = self.job(unsafe { &job_sleep }, |r| {
            (r.gpr[5], r.gpr[4], r.gpr[8]) = (mask, until, flat(PLAIN));
        });
        self.is("it sleeps in its second WAIT", self.number(PLAIN) as i64, 1);
        let page = self.page((taken.rip - WBASE) as usize / 4096);
        let next = &page[taken.rip as usize % 4096..][..2];
        self.check(
            "TAKE of a sleeping world gives the registers from before the `syscall`",
            next == [0x0F, 0x05]
                && taken.gpr[0] == WAIT
                && (taken.gpr[5], taken.gpr[4]) == (mask, until),
            alloc::format!(
                "rip {:#x}, there {next:x?}, rax {}",
                taken.rip,
                taken.gpr[0]
            ),
        );
        taken
    }

    /// The world runs for a moment: it must have woken up with `events` (r13).
    fn wakes_up_with(&mut self, events: u64) {
        run_for(1000 * MS);
        sleep(30 * MS);
        self.is("it has run", call(PAUSE, 0, 0, 0).0, 1);
        let (taken, _) = self.take();
        self.is("it woke up once", self.number(PLAIN) as i64, 2);
        self.is(
            "and with the right events",
            taken.gpr[13] as i64,
            events as i64,
        );
    }

    /// history saves a world every 10 seconds, but not one that slept since
    /// the last time (9.3). So PAUSE, TAKE and RUN must not wake it. What it
    /// waits for wakes it, also while it is paused.
    fn sleepers(&mut self) {
        // The message comes from the door, whenever this program asks for one.
        let message = msg(W_WORLD);
        let ask = || rt::send(W_HISTORY, b"a message for world 0, please").is_ok();
        let sleeps_on = "PAUSE says that a sleeping world has not run";

        self.asleep(message, NO_LIMIT);
        self.is("RUN with a full lease", run_for(LEASE), 0);
        sleep(1000 * MS);
        self.is(sleeps_on, call(PAUSE, 0, 0, 0).0, 0);
        self.is("it still sleeps", self.number(PLAIN) as i64, 1);

        // `want` comes when it is awake and only the lease is missing, not before.
        let wait = |ns: u64| rt::wait(want(0), rt::now().0 + ns) as i64;
        self.is("RUN without a lease", call(RUN, 0, 0, 0).0, 0);
        self.is("no want for a sleeping world", wait(300 * MS), 0);
        self.check("the door gets the question", ask(), String::new());
        self.is(
            "want when a message is there",
            wait(2000 * MS),
            want(0) as i64,
        );
        self.is(sleeps_on, call(PAUSE, 0, 0, 0).0, 0);
        self.wakes_up_with(message);

        // The message comes while the world is paused.
        self.asleep(message, NO_LIMIT);
        ask();
        sleep(100 * MS);
        self.is("RUN without a lease", call(RUN, 0, 0, 0).0, 0);
        self.is("want at once", wait(2 * MS), want(0) as i64);
        self.is(sleeps_on, call(PAUSE, 0, 0, 0).0, 0);
        self.wakes_up_with(message);

        // The time: while it is paused, and while only the lease is missing.
        self.asleep(message, rt::now().0 + 150 * MS);
        sleep(200 * MS);
        self.wakes_up_with(0);
        let until = rt::now().0 + 200 * MS;
        self.asleep(message | UNTIL, until);
        self.is("RUN without a lease", call(RUN, 0, 0, 0).0, 0);
        self.is(
            "want when its time has come",
            wait(2000 * MS),
            want(0) as i64,
        );
        let late = rt::now().0.wrapping_sub(until);
        self.check(
            "... and not before, nor much later",
            late < 100 * MS,
            alloc::format!("{} us after its time", late as i64 / 1000),
        );
        self.is("PAUSE", call(PAUSE, 0, 0, 0).0, 0);
        self.wakes_up_with(UNTIL);

        // PUT is a new start: PUTBACK, whatever it waited for.
        let taken = self.asleep(message, NO_LIMIT);
        self.is("PUT of a sleeping moment", put(&taken), 0);
        self.wakes_up_with(PUTBACK);
    }

    fn a_break(&mut self) {
        let (taken, _) = self.job(unsafe { &job_break }, |_| {});
        self.is(
            "TAKE of a Broken world gives its registers",
            taken.rip as i64,
            job(unsafe { &job_break }) as i64,
        );
        self.is("RUN of a Broken world", run_for(MS), STATE);
        self.is("PAUSE leaves it Broken", call(PAUSE, 0, 0, 0).0, 0);
        self.is("RUN is still refused", run_for(MS), STATE);
        let (_, pages) = self.job(unsafe { &job_plain }, |r| r.gpr[5] = flat(PLAIN));
        self.pages_are("PUT repairs it", &pages, &[PLAIN]);
    }
}

const START_INFO: u64 = abi::layout::START_INFO; // a page that this program may only read

fn main() -> ! {
    let info = rt::info();
    say!(
        "world 0 at {:#x}, {} pages; world 1 at {:#x}, {} pages",
        info.world_base[0],
        info.world_pages[0],
        info.world_base[1],
        info.world_pages[1]
    );
    let mut keeper = Keeper {
        base: info.world_base[0] as *mut u8,
        pages: info.world_pages[0] as usize,
        good: 0,
        bad: 0,
    };
    // SAFETY: both labels are in one piece of code of this program.
    let code = unsafe {
        let start = &raw const world_code;
        core::slice::from_raw_parts(
            start,
            (&raw const world_code_end).offset_from(start) as usize,
        )
    };
    keeper.page(256)[..code.len()].copy_from_slice(code);
    keeper.refusals();
    say!("ready for the gate");
    while call(PAUSE, 0, 0, 0).0 == 0 {
        run_for(1000 * MS);
        sleep(20 * MS);
    }
    keeper.written_pages();
    keeper.time_and_back();
    keeper.sleepers();
    keeper.a_break();
    say!("{} checks passed, {} failed", keeper.good, keeper.bad);
    rest()
}
