//! The probe: a tiny world kernel without Linux that tests the workbench.
//!
//! worldhost plays our kernel for a world. This program asks it for every
//! kernel call a world has, with good and with wrong arguments, and compares
//! each answer with section 7 of the contract. It also runs tiny hand-made
//! programs in a space: a `syscall` instruction, a page fault, an endless
//! loop. Then it speaks to the door like a world kernel (HELLO, PLACES, CALL)
//! and gives its findings back as the output of the command, with the number
//! of failed checks as the exit code:
//!
//! ```text
//! out/world/worldhost --worldsys out/world/probe seed/busybox probe
//! ```
//!
//! The same file can later run on our own kernel and test it the same way.
#![cfg_attr(target_os = "none", no_std, no_main)]

#[cfg(not(target_os = "none"))]
fn main() {} // on an ordinary computer there is nothing to probe

#[cfg(target_os = "none")]
extern crate alloc;

#[cfg(target_os = "none")]
worldsys::world_kernel!(probe::main);

#[cfg(target_os = "none")]
mod probe {
    use abi::kinds::world as kind;
    use abi::*;
    use alloc::format;
    use alloc::string::String;
    use alloc::vec;
    use alloc::vec::Vec;
    use core::arch::asm;
    use worldsys::bare::{call, info};
    use worldsys::msg::{Get, Put};

    struct Probe {
        good: u32,
        bad: u32,
        out: String,
        pages: u32,
        wire: u64,
    }

    /// One raw kernel call: (rax as a signed number, rdx).
    fn k(number: u64, a: u64, b: u64, c: u64) -> (i64, u64) {
        // SAFETY: the probe gives wrong pointers on purpose; the kernel must refuse them.
        let (rax, rdx) = unsafe { call(number, a, b, c) };
        (rax as i64, rdx)
    }

    fn now() -> u64 {
        k(TIME, 0, 0, 0).0 as u64
    }

    /// The address of a world page in the flat view.
    fn at(page: u32) -> u64 {
        WBASE + page as u64 * 4096
    }

    fn bytes(page: u32) -> &'static mut [u8] {
        // SAFETY: the probe uses a few pages at the end of the world that nothing else uses.
        unsafe { core::slice::from_raw_parts_mut(at(page) as *mut u8, 4096) }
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

    // Addresses inside the space, and the space the small programs run in.
    const CODE: u64 = 0x40_0000;
    const DATA: u64 = 0x60_1000;
    const SPACE: u64 = 1;

    impl Probe {
        fn check(&mut self, name: &str, ok: bool, detail: String) {
            if ok {
                self.good += 1;
            } else {
                self.bad += 1;
                self.out.push_str(&format!("FAILED {name}: {detail}\n"));
                worldsys::log!("probe: FAILED {name}: {detail}");
            }
        }

        /// Checks one result against what the contract says.
        fn is(&mut self, name: &str, got: i64, want: i64) {
            self.check(
                name,
                got == want,
                format!("got {got} ({got:#x}), want {want}"),
            );
        }

        // The pages the probe uses, counted from the end of the world.
        fn code_page(&self) -> u32 {
            self.pages - 2
        }
        fn data_page(&self) -> u32 {
            self.pages - 3
        }
        fn other_page(&self) -> u32 {
            self.pages - 4
        }
        fn frame_page(&self) -> u32 {
            self.pages - 5
        }
        fn frame(&self) -> &'static mut Frame {
            // SAFETY: a page of the probe's own; a page start is a multiple of 1,024.
            unsafe { &mut *(at(self.frame_page()) as *mut Frame) }
        }
        fn frame_offset(&self) -> u64 {
            self.frame_page() as u64 * 4096
        }

        fn map(&self, space: u64, entries: &[MapEntry]) -> i64 {
            k(MAP, space, entries.as_ptr() as u64, entries.len() as u64).0
        }

        /// Puts a program into the code page, maps it, and gives a fresh frame that starts it.
        fn program(&mut self, code: &[u8], rights: u32) -> &'static mut Frame {
            let page = bytes(self.code_page());
            page.fill(0xCC);
            page[..code.len()].copy_from_slice(code);
            let entry = MapEntry {
                vaddr: CODE,
                wpage: self.code_page(),
                rights,
            };
            let done = self.map(SPACE, &[entry]);
            self.is("MAP of the code page", done, 1);
            let f = self.frame();
            // SAFETY: a Frame is plain numbers; all zero is a valid one.
            *f = unsafe { core::mem::zeroed() };
            f.rip = CODE;
            f.rflags = 0x202;
            f.fx[0..2].copy_from_slice(&0x37Fu16.to_le_bytes());
            f.fx[24..28].copy_from_slice(&0x1F80u32.to_le_bytes());
            f
        }

        fn enter(&mut self, until: u64) -> i64 {
            k(ENTER, SPACE, self.frame_offset(), until).0
        }

        /// Runs a program from its start until ENTER comes back; gives the reason.
        fn run(&mut self, code: &[u8]) -> i64 {
            self.program(code, MAP_RUN);
            self.enter(now() + 1_000_000_000)
        }

        fn world_info(&mut self) {
            let i = info();
            self.check(
                "WorldInfo magic",
                i.magic == WORLD_MAGIC,
                format!("{:?}", i.magic),
            );
            self.check("WorldInfo abi", i.abi == ABI, format!("{}", i.abi));
            self.check("WorldInfo wire", i.wire == W_WORLD, format!("{}", i.wire));
            self.check(
                "WorldInfo epoch is new at the first start",
                i.epoch != 0,
                format!("{}", i.epoch),
            );
            self.check("WorldInfo moment", i.moment == 0, format!("{}", i.moment));
            let seed_end = i.seed + i.seed_len;
            self.check(
                "the seed lies inside the world",
                i.seed.is_multiple_of(4096) && seed_end <= i.pages as u64 * 4096,
                format!("{} + {}", i.seed, i.seed_len),
            );
        }

        fn time_and_wait(&mut self) {
            // The first start is a put-back (history loads the moment and calls PUT),
            // and PUTBACK is always chosen. It is told once.
            let first = k(WAIT, 0, 0, 0).0 as u64;
            self.check(
                "WAIT tells PUTBACK after the start",
                first & PUTBACK != 0,
                format!("{first:#x}"),
            );
            let second = k(WAIT, 0, 0, 0).0 as u64;
            self.check(
                "WAIT tells PUTBACK only once",
                second & PUTBACK == 0,
                format!("{second:#x}"),
            );
            // `UNTIL` is in the result only if it was chosen (section 7).
            self.check(
                "WAIT with a time that has come returns 0 if UNTIL was not chosen",
                second == 0,
                format!("{second:#x}"),
            );
            let chosen = k(WAIT, UNTIL, 0, 0).0 as u64;
            self.check(
                "WAIT with a time that has come says UNTIL if it was chosen",
                chosen == UNTIL,
                format!("{chosen:#x}"),
            );

            let (t1, add) = k(TIME, 0, 0, 0);
            let t2 = now();
            self.check(
                "TIME goes forward",
                t2 >= t1 as u64,
                format!("{t1} then {t2}"),
            );
            // After 2020 and before 2100, in nanoseconds since 1970.
            let wall = (t1 as u64).wrapping_add(add);
            self.check(
                "TIME knows the date",
                wall > 1_577_836_800_000_000_000 && wall < 4_102_444_800_000_000_000,
                format!("{wall}"),
            );

            let before = now();
            let got = k(WAIT, 0, before + 20_000_000, 0).0 as u64;
            let took = now() - before;
            self.check(
                "WAIT sleeps until its time and returns 0",
                got == 0 && (20_000_000..200_000_000).contains(&took),
                format!("bits {got:#x} after {took} ns"),
            );
            // Events that are not a world's are never true.
            let got = k(
                WAIT,
                UNTIL | KEYS | GATE | DEV0 | msg(0) | msg(4),
                now() + 1_000_000,
                0,
            )
            .0 as u64;
            self.is(
                "WAIT for events of others only ends by time",
                got as i64,
                UNTIL as i64,
            );
        }

        fn random(&mut self) {
            let page = self.data_page();
            bytes(page).fill(0);
            self.is("RANDOM", k(RANDOM, at(page), 4096, 0).0, 0);
            let first: Vec<u8> = bytes(page).to_vec();
            self.is("RANDOM again", k(RANDOM, at(page), 4096, 0).0, 0);
            self.check(
                "RANDOM gives new bytes each time",
                first != bytes(page) && first.iter().any(|&b| b != 0),
                String::new(),
            );
            self.is(
                "RANDOM with 4,097 bytes",
                k(RANDOM, at(page), 4097, 0).0,
                BAD,
            );
            self.is("RANDOM below the world", k(RANDOM, WBASE - 1, 16, 0).0, BAD);
            self.is(
                "RANDOM across the end of the world",
                k(RANDOM, at(self.pages) - 8, 16, 0).0,
                BAD,
            );
            self.is(
                "RANDOM at a pointer that wraps",
                k(RANDOM, u64::MAX - 4, 16, 0).0,
                BAD,
            );
            self.is("RANDOM with no bytes", k(RANDOM, at(page), 0, 0).0, 0);
        }

        fn unknown_calls(&mut self) {
            for number in [
                0,
                6,
                15,
                20,
                31,
                PAUSE,
                TAKE,
                PUT,
                RUN,
                RESET,
                LOOK,
                GO,
                KEY,
                SAY,
                57,
                1000,
                u64::MAX,
            ] {
                self.is(
                    &format!("call {number} is not for a world"),
                    k(number, 0, 0, 0).0,
                    NO,
                );
            }
        }

        fn send_and_recv(&mut self) {
            let page = self.data_page();
            let buffer = vec![0u8; MSG_MAX + 16];
            let ptr = buffer.as_ptr() as u64;
            self.is(
                "RECV with nothing there",
                k(RECV, self.wire, ptr, MSG_MAX as u64).0,
                EMPTY,
            );
            self.is(
                "RECV on another wire",
                k(RECV, self.wire + 1, ptr, MSG_MAX as u64).0,
                NO,
            );
            self.is(
                "RECV into a bad buffer",
                k(RECV, self.wire, at(self.pages) - 8, 64).0,
                BAD,
            );
            self.is("SEND on another wire", k(SEND, 0, ptr, 16).0, NO);
            self.is(
                "SEND on the door's wire to history",
                k(SEND, W_HISTORY as u64, ptr, 16).0,
                NO,
            );
            self.is("SEND of nothing", k(SEND, self.wire, ptr, 0).0, BAD);
            self.is(
                "SEND of 65,537 bytes",
                k(SEND, self.wire, ptr, MSG_MAX as u64 + 1).0,
                BAD,
            );
            self.is(
                "SEND from outside the world",
                k(SEND, self.wire, WBASE - 4096, 64).0,
                BAD,
            );
            self.is(
                "SEND across the end of the world",
                k(SEND, self.wire, at(page) + 4096 * 3 - 8, 64).0,
                BAD,
            );

            // A queue fits two longest messages (section 6). The door takes them
            // only when this world waits, or after its 10 ms.
            let junk = Put::new(0x7777, 1).raw(&vec![0xAB; MSG_MAX - 8]).done();
            let started = now();
            let results = [
                k(SEND, self.wire, junk.as_ptr() as u64, junk.len() as u64).0,
                k(SEND, self.wire, junk.as_ptr() as u64, junk.len() as u64).0,
                k(SEND, self.wire, junk.as_ptr() as u64, junk.len() as u64).0,
            ];
            if now() - started < 5_000_000 {
                self.check(
                    "SEND: two longest messages fit, the third is FULL",
                    results == [0, 0, FULL],
                    format!("{results:?}"),
                );
                let got = k(WAIT, room(self.wire as u32), NO_LIMIT, 0).0 as u64;
                self.is(
                    "WAIT for room on the wire",
                    got as i64,
                    room(self.wire as u32) as i64,
                );
                self.is(
                    "SEND after there is room again",
                    k(SEND, self.wire, junk.as_ptr() as u64, 64).0,
                    0,
                );
            } else {
                self.out.push_str(
                    "skipped: the FULL check (this machine was too slow between three SENDs)\n",
                );
            }
        }

        fn map_rules(&mut self) {
            let page = self.data_page();
            let good = MapEntry {
                vaddr: DATA,
                wpage: page,
                rights: 0,
            };
            self.is("MAP into space 256", self.map_raw(256, &[good]), BAD);
            self.is(
                "MAP of no entries",
                k(MAP, SPACE, &good as *const MapEntry as u64, 0).0,
                BAD,
            );
            self.is("MAP of 257 entries", k(MAP, SPACE, at(page), 257).0, BAD);
            self.is(
                "MAP with entries outside the world",
                k(MAP, SPACE, at(self.pages) - 8, 1).0,
                BAD,
            );
            for (name, entry) in [
                (
                    "page `pages`",
                    MapEntry {
                        vaddr: DATA,
                        wpage: self.pages,
                        rights: 0,
                    },
                ),
                (
                    "page `pages + 1`",
                    MapEntry {
                        vaddr: DATA,
                        wpage: self.pages + 1,
                        rights: 0,
                    },
                ),
                (
                    "page all ones",
                    MapEntry {
                        vaddr: DATA,
                        wpage: u32::MAX,
                        rights: 0,
                    },
                ),
                (
                    "an address inside a page",
                    MapEntry {
                        vaddr: DATA + 1,
                        wpage: page,
                        rights: 0,
                    },
                ),
                (
                    "USER_TOP",
                    MapEntry {
                        vaddr: USER_TOP,
                        wpage: page,
                        rights: 0,
                    },
                ),
                (
                    "the kernel half",
                    MapEntry {
                        vaddr: 0xFFFF_8000_0000_0000,
                        wpage: page,
                        rights: 0,
                    },
                ),
                (
                    "rights bit 4",
                    MapEntry {
                        vaddr: DATA,
                        wpage: page,
                        rights: 4,
                    },
                ),
            ] {
                self.is(
                    &format!("MAP of {name}"),
                    self.map_raw(SPACE, &[entry]),
                    BAD,
                );
                self.is(
                    &format!("MAP stops before {name}"),
                    self.map_raw(SPACE, &[good, entry, good]),
                    1,
                );
            }
            self.is(
                "MAP of the last address below USER_TOP",
                self.map_raw(
                    SPACE,
                    &[MapEntry {
                        vaddr: USER_TOP - 4096,
                        wpage: page,
                        rights: 3,
                    }],
                ),
                1,
            );
            self.is(
                "MAP of address 0",
                self.map_raw(
                    SPACE,
                    &[MapEntry {
                        vaddr: 0,
                        wpage: page,
                        rights: 0,
                    }],
                ),
                1,
            );
            self.is("UNMAP in space 256", k(UNMAP, 256, DATA, 1).0, BAD);
            self.is(
                "UNMAP of an address inside a page",
                k(UNMAP, SPACE, DATA + 8, 1).0,
                BAD,
            );
            self.is(
                "UNMAP above USER_TOP",
                k(UNMAP, SPACE, USER_TOP - 4096, 2).0,
                BAD,
            );
            self.is(
                "UNMAP of pages that are not there",
                k(UNMAP, SPACE, 0x1234_5000, 100).0,
                0,
            );
            self.is(
                "UNMAP of the whole range",
                k(UNMAP, SPACE, 0, USER_TOP / 4096).0,
                0,
            );
            self.is("CLEAR of space 256", k(CLEAR, 256, 0, 0).0, BAD);
            self.is("CLEAR", k(CLEAR, SPACE, 0, 0).0, 0);
            self.is(
                "CLEAR of a space that was never used",
                k(CLEAR, 200, 0, 0).0,
                0,
            );
        }

        fn map_raw(&self, space: u64, entries: &[MapEntry]) -> i64 {
            k(MAP, space, entries.as_ptr() as u64, entries.len() as u64).0
        }

        fn enter_rules(&mut self) {
            let offset = self.frame_offset();
            let until = now() + 1_000_000_000;
            self.is("ENTER into space 256", k(ENTER, 256, offset, until).0, BAD);
            self.is(
                "ENTER with a frame that is not a multiple of 1,024",
                k(ENTER, SPACE, offset + 8, until).0,
                BAD,
            );
            self.is(
                "ENTER with a frame outside the world",
                k(ENTER, SPACE, self.pages as u64 * 4096, until).0,
                BAD,
            );
            self.is(
                "ENTER with a frame across the end",
                k(ENTER, SPACE, self.pages as u64 * 4096 - 512, until).0,
                BAD,
            );

            // An empty space gives a page fault with addr = rip.
            let f = self.frame();
            // SAFETY: all zero is a valid Frame.
            *f = unsafe { core::mem::zeroed() };
            f.rip = 0x1234_5678;
            f.rflags = 0x202;
            let got = k(ENTER, 7, offset, until).0;
            let f = self.frame();
            self.check(
                "ENTER into an empty space is a page fault at rip",
                got == FAULT as i64 && f.reason == FAULT && f.vector == 14 && f.addr == 0x1234_5678,
                format!("reason {got}, vector {}, addr {:#x}", f.vector, f.addr),
            );
        }

        fn programs(&mut self) {
            // mov eax, 39; syscall
            let got = self.run(&[0xB8, 39, 0, 0, 0, 0x0F, 0x05]);
            let f = self.frame();
            self.check(
                "a syscall instruction comes back as SYSCALL",
                got == SYSCALL as i64 && f.reason == SYSCALL,
                format!("{got}"),
            );
            self.check(
                "SYSCALL: rax holds the number and rip is after the instruction",
                f.gpr[0] == 39 && f.rip == CODE + 7,
                format!("rax {} rip {:#x}", f.gpr[0], f.rip),
            );

            // All registers go in and come back, except rcx and r11.
            let f = self.program(&[0x0F, 0x05], MAP_RUN);
            for i in 0..16 {
                f.gpr[i] = 0x1111_0000_0000_0000 * i as u64 + 0xABCD_0000 + i as u64;
            }
            f.fx[160..168].copy_from_slice(&0x0123_4567_89AB_CDEFu64.to_le_bytes()); // xmm0
            let want = f.gpr;
            let got = self.enter(now() + 1_000_000_000);
            let f = self.frame();
            let same = (0..16).all(|i| i == 2 || i == 11 || f.gpr[i] == want[i]);
            self.check(
                "registers go in and come back",
                got == SYSCALL as i64 && same,
                format!("{:x?}", f.gpr),
            );
            self.check(
                "the FXSAVE area comes back",
                f.fx[160..168] == 0x0123_4567_89AB_CDEFu64.to_le_bytes()
                    && f.fx[0..2] == [0x7F, 0x03],
                String::new(),
            );

            // movq rax, xmm0; movq xmm1, rax; syscall: the program sees and changes vector registers.
            let f = self.program(
                &[
                    0x66, 0x48, 0x0F, 0x7E, 0xC0, 0x66, 0x48, 0x0F, 0x6E, 0xC8, 0x0F, 0x05,
                ],
                MAP_RUN,
            );
            f.fx[160..168].copy_from_slice(&0x1122_3344_5566_7788u64.to_le_bytes());
            let got = self.enter(now() + 1_000_000_000);
            let f = self.frame();
            self.check(
                "a program reads and writes vector registers",
                got == SYSCALL as i64
                    && f.gpr[0] == 0x1122_3344_5566_7788
                    && f.fx[176..184] == 0x1122_3344_5566_7788u64.to_le_bytes(),
                format!("rax {:#x}", f.gpr[0]),
            );

            // mov dword [DATA], 0x1234; mov eax, 1; syscall: a write to a page that is not there.
            let store = [
                0xC7, 0x04, 0x25, 0x00, 0x10, 0x60, 0x00, 0x34, 0x12, 0, 0, 0xB8, 1, 0, 0, 0, 0x0F,
                0x05,
            ];
            let got = self.run(&store);
            let f = self.frame();
            self.check(
                "a touch of a missing page is FAULT with its address",
                got == FAULT as i64 && f.vector == 14 && f.addr == DATA && f.rip == CODE,
                format!(
                    "reason {got} vector {} addr {:#x} rip {:#x}",
                    f.vector, f.addr, f.rip
                ),
            );
            self.check(
                "FAULT on a missing page: error says not present, from ring 3",
                f.error & 0x5 == 0x4,
                format!("{:#x}", f.error),
            );
            // Give it the page, read-only: the same instruction faults again, now as a write.
            bytes(self.data_page()).fill(0);
            let read_only = MapEntry {
                vaddr: DATA,
                wpage: self.data_page(),
                rights: 0,
            };
            self.is("MAP read-only", self.map(SPACE, &[read_only]), 1);
            let got = self.enter(now() + 1_000_000_000);
            let f = self.frame();
            self.check(
                "a write to a read-only page is FAULT with error present + write",
                got == FAULT as i64 && f.addr == DATA && f.error & 0x3 == 0x3,
                format!("reason {got} error {:#x}", f.error),
            );
            // Now writable: an older mapping of the address is replaced, and the program goes on.
            self.is(
                "MAP writable over it",
                self.map(
                    SPACE,
                    &[MapEntry {
                        rights: MAP_WRITE,
                        ..read_only
                    }],
                ),
                1,
            );
            let got = self.enter(now() + 1_000_000_000);
            let f = self.frame();
            let stored = u32::from_le_bytes(bytes(self.data_page())[..4].try_into().unwrap());
            self.check(
                "after MAP the program goes on and its write is in the world page",
                got == SYSCALL as i64 && f.gpr[0] == 1 && stored == 0x1234,
                format!("reason {got} stored {stored:#x}"),
            );

            // MAP replaces: the same address now shows another world page.
            bytes(self.other_page())[..4].copy_from_slice(&0x7777u32.to_le_bytes());
            self.is(
                "MAP another page at the same address",
                self.map(
                    SPACE,
                    &[MapEntry {
                        vaddr: DATA,
                        wpage: self.other_page(),
                        rights: 0,
                    }],
                ),
                1,
            );
            // mov eax, [DATA]; syscall
            let got = self.run(&[0x8B, 0x04, 0x25, 0x00, 0x10, 0x60, 0x00, 0x0F, 0x05]);
            self.check(
                "the program reads the page that was mapped last",
                got == SYSCALL as i64 && self.frame().gpr[0] == 0x7777,
                format!("{:#x}", self.frame().gpr[0]),
            );

            // A fetch from a page that may not run.
            self.program(&[0x0F, 0x05], 0);
            let got = self.enter(now() + 1_000_000_000);
            let f = self.frame();
            self.check(
                "running a page without the run right is FAULT at rip",
                got == FAULT as i64 && f.addr == CODE && f.error & 0x1 == 0x1,
                format!("reason {got} addr {:#x} error {:#x}", f.addr, f.error),
            );

            // A page that is writable and runnable at once (worlds may have them, 5.2):
            // mov byte [CODE + 0x100], 0x55; syscall
            self.program(
                &[0xC6, 0x04, 0x25, 0x00, 0x01, 0x40, 0x00, 0x55, 0x0F, 0x05],
                MAP_RUN | MAP_WRITE,
            );
            let got = self.enter(now() + 1_000_000_000);
            self.check(
                "a page can be writable and runnable at once",
                got == SYSCALL as i64 && bytes(self.code_page())[0x100] == 0x55,
                format!("{got}"),
            );

            // jmp $: an endless loop comes back as TIMEUP after 10 ms, whatever `until` says.
            // A machine that is busy with other work can stretch a time. So a check
            // of a time is tried up to three times and passes if one try is right.
            self.program(&[0xEB, 0xFE], MAP_RUN);
            let (mut got, mut took) = (0, 0);
            for _ in 0..3 {
                let before = now();
                got = self.enter(before + 300_000_000);
                took = now() - before;
                if got == TIMEUP as i64 && (4_000_000..40_000_000).contains(&took) {
                    break;
                }
            }
            self.check(
                "an endless loop comes back as TIMEUP after at most 10 ms",
                got == TIMEUP as i64 && (4_000_000..40_000_000).contains(&took),
                format!("reason {got} after {took} ns"),
            );
            for _ in 0..3 {
                let before = now();
                got = self.enter(before + 2_000_000);
                took = now() - before;
                if got == TIMEUP as i64 && took < 9_000_000 {
                    break;
                }
            }
            self.check(
                "ENTER ends at `until` if that is sooner",
                got == TIMEUP as i64 && took < 9_000_000,
                format!("reason {got} after {took} ns"),
            );
            let got = self.enter(now().saturating_sub(1));
            self.check(
                "ENTER with a time that has passed is TIMEUP",
                got == TIMEUP as i64 && self.frame().rip == CODE,
                format!("{got}"),
            );

            for (name, code, vector) in [
                ("ud2", &[0x0F, 0x0B][..], 6),
                ("hlt", &[0xF4][..], 13),
                ("cli", &[0xFA][..], 13),
                ("in al, 0x60", &[0xE4, 0x60][..], 13),
                ("mov cr3, rax", &[0x0F, 0x22, 0xD8][..], 13),
                ("int 0x80", &[0xCD, 0x80][..], 13),
                ("division by zero", &[0x31, 0xC9, 0xF7, 0xF1][..], 0),
                ("int3", &[0xCC][..], 3),
            ] {
                let got = self.run(code);
                let f = self.frame();
                self.check(
                    &format!("{name} is EXC with vector {vector}"),
                    got == EXC as i64 && f.vector == vector,
                    format!("reason {got} vector {}", f.vector),
                );
            }

            // Cleaning of the frame (section 7).
            for (name, change) in [("rip", 0usize), ("fs_base", 1), ("gs_base", 2)] {
                let f = self.program(&[0x0F, 0x05], MAP_RUN);
                match change {
                    0 => f.rip = USER_TOP,
                    1 => f.fs_base = 0xFFFF_8000_0000_0000,
                    _ => f.gs_base = USER_TOP + 4096,
                }
                let got = self.enter(now() + 1_000_000_000);
                self.check(
                    &format!("{name} at or above USER_TOP is EXC with vector 13"),
                    got == EXC as i64 && self.frame().vector == 13,
                    format!("reason {got} vector {}", self.frame().vector),
                );
            }
            let f = self.program(&[0x0F, 0x05], MAP_RUN);
            f.rflags = !0x100; // every flag but single-step
            f.fx[24..28].copy_from_slice(&u32::MAX.to_le_bytes()); // every MXCSR bit
            let got = self.enter(now() + 1_000_000_000);
            let f = self.frame();
            let flags = f.rflags;
            self.check(
                "rflags are cleaned: no IOPL, no NT, interrupts on",
                got == SYSCALL as i64
                    && flags & 0x7000 == 0
                    && flags & 0x200 != 0
                    && flags >> 22 == 0,
                format!("reason {got} rflags {flags:#x}"),
            );
            let mxcsr = u32::from_le_bytes(f.fx[24..28].try_into().unwrap());
            self.check(
                "MXCSR is cut to the bits the processor knows",
                mxcsr == mxcsr_bits(),
                format!("{mxcsr:#x}"),
            );

            // mov rax, fs:[0]; syscall: fs_base from the frame is what the program gets.
            bytes(self.other_page())[..8].copy_from_slice(&0xFEED_F00D_1234_5678u64.to_le_bytes());
            let f = self.program(
                &[0x64, 0x48, 0x8B, 0x04, 0x25, 0, 0, 0, 0, 0x0F, 0x05],
                MAP_RUN,
            );
            f.fs_base = DATA;
            let got = self.enter(now() + 1_000_000_000);
            let f = self.frame();
            self.check(
                "fs_base of the frame is the program's fs",
                got == SYSCALL as i64 && f.gpr[0] == 0xFEED_F00D_1234_5678 && f.fs_base == DATA,
                format!("reason {got} rax {:#x}", f.gpr[0]),
            );

            // mov eax, 1; xor ecx, ecx; cpuid; mov edi, ecx; syscall.
            // Our kernel leaves CR4.OSXSAVE off, so CPUID must not show OSXSAVE (bit 27 of ecx).
            let got = self.run(&[
                0xB8, 1, 0, 0, 0, 0x31, 0xC9, 0x0F, 0xA2, 0x89, 0xCF, 0x0F, 0x05,
            ]);
            let ecx = self.frame().gpr[5];
            self.check(
                "CPUID does not show OSXSAVE, so programs leave AVX alone",
                got == SYSCALL as i64 && ecx & (1 << 27) == 0 && ecx != 0,
                format!("reason {got} ecx {ecx:#x}"),
            );

            // After UNMAP of the code the next ENTER faults at rip.
            self.program(&[0x0F, 0x05], MAP_RUN);
            self.is("UNMAP of the code page", k(UNMAP, SPACE, CODE, 1).0, 0);
            let got = self.enter(now() + 1_000_000_000);
            let f = self.frame();
            self.check(
                "after UNMAP the page is gone",
                got == FAULT as i64 && f.addr == CODE && f.error & 1 == 0,
                format!("reason {got} addr {:#x} error {:#x}", f.addr, f.error),
            );
        }

        /// Any address below USER_TOP can be mapped, also where worldhost keeps
        /// its own control pages for a space (it must move them away).
        fn every_address(&mut self) {
            for vaddr in [
                0x6FFF_FFE0_0000u64,
                0x6FFF_FFC0_0000,
                0x6FFF_FFE0_F000,
                USER_TOP - 4096,
                0x10_000,
            ] {
                bytes(self.other_page())[..8].copy_from_slice(&vaddr.to_le_bytes());
                self.is(
                    &format!("MAP at {vaddr:#x}"),
                    self.map(
                        SPACE,
                        &[MapEntry {
                            vaddr,
                            wpage: self.other_page(),
                            rights: 0,
                        }],
                    ),
                    1,
                );
                // mov rax, [rdi]; syscall
                let f = self.program(&[0x48, 0x8B, 0x07, 0x0F, 0x05], MAP_RUN);
                f.gpr[5] = vaddr;
                let got = self.enter(now() + 1_000_000_000);
                self.check(
                    &format!("a program reads the page at {vaddr:#x}"),
                    got == SYSCALL as i64 && self.frame().gpr[0] == vaddr,
                    format!("reason {got} rax {:#x}", self.frame().gpr[0]),
                );
            }
            self.is("CLEAR after the address checks", k(CLEAR, SPACE, 0, 0).0, 0);
        }

        /// Page tables come from the world's own pool of pages / 64 + 512 frames (5.4).
        fn table_pool(&mut self) {
            let limit = self.pages as u64 / 64 + 512;
            let space = 5;
            let step = 0x20_0000u64; // every entry needs a table of its own
            let first = 0x1000_0000u64;
            // What a kernel with four levels of tables needs for the first n entries:
            // the top table, one for each 512 GB, one for each 1 GB, one for each 2 MB.
            let frames = |n: u64| -> u64 {
                if n == 0 {
                    return 0;
                }
                let last = first + (n - 1) * step;
                1 + ((last >> 39) - (first >> 39) + 1) + ((last >> 30) - (first >> 30) + 1) + n
            };
            let mut want = 0;
            while frames(want + 1) <= limit {
                want += 1;
            }
            let mut done = 0u64;
            let mut calls = 0;
            loop {
                let entries: Vec<MapEntry> = (0..256)
                    .map(|i| MapEntry {
                        vaddr: first + (done + i) * step,
                        wpage: self.other_page(),
                        rights: 0,
                    })
                    .collect();
                let got = self.map(space, &entries);
                calls += 1;
                if got < 0 || calls > 64 {
                    self.is("MAP while the pool has room", got, 256);
                    break;
                }
                done += got as u64;
                if got < 256 {
                    break;
                }
            }
            self.check(
                "MAP stops when the pool of page tables is used up",
                done == want,
                format!("{done} entries done, {want} fit into {limit} frames"),
            );
            self.is(
                "MAP with an empty pool does no entry",
                self.map(
                    SPACE,
                    &[MapEntry {
                        vaddr: CODE,
                        wpage: self.other_page(),
                        rights: 0,
                    }],
                ),
                0,
            );
            self.is("CLEAR frees the tables", k(CLEAR, space, 0, 0).0, 0);
            self.is(
                "MAP works again after CLEAR",
                self.map(
                    SPACE,
                    &[MapEntry {
                        vaddr: CODE,
                        wpage: self.other_page(),
                        rights: 0,
                    }],
                ),
                1,
            );
            self.is("CLEAR at the end", k(CLEAR, SPACE, 0, 0).0, 0);
        }

        /// How long the calls take here. Not a check: the numbers go into the output.
        fn speed(&mut self) {
            let n = 2000u64;
            let before = now();
            for _ in 0..n {
                k(TIME, 0, 0, 0);
            }
            let each_call = (now() - before) / n;
            // 2: syscall; jmp 2b
            self.program(&[0x0F, 0x05, 0xEB, 0xFC], MAP_RUN);
            let before = now();
            let mut all_syscall = true;
            for _ in 0..n {
                all_syscall &= self.enter(u64::MAX - 1) == SYSCALL as i64;
            }
            let each_enter = (now() - before) / n;
            self.check("2,000 ENTERs in a row", all_syscall, String::new());
            self.out.push_str(&format!("speed: {each_call} ns for a kernel call, {each_enter} ns for an ENTER that comes back with SYSCALL\n"));
            self.is("CLEAR after the speed run", k(CLEAR, SPACE, 0, 0).0, 0);
        }

        /// Speaks to the door like a world kernel and hands the findings over as
        /// the answer to its first CALL.
        fn report(&mut self) -> ! {
            let hello = Put::new(kind::HELLO, 1).u16(0).done();
            self.is(
                "SEND of HELLO",
                k(SEND, self.wire, hello.as_ptr() as u64, hello.len() as u64).0,
                0,
            );
            let mut buffer = vec![0u8; MSG_MAX];
            let ptr = buffer.as_mut_ptr() as u64;
            let got = k(WAIT, msg(self.wire as u32), now() + 5_000_000_000, 0).0 as u64;
            self.is(
                "WAIT for the door's answer",
                got as i64,
                msg(self.wire as u32) as i64,
            );
            let (small, needed) = k(RECV, self.wire, ptr, 4);
            self.check(
                "RECV into a buffer that is too small is BIG, and rdx says how much is needed",
                small == BIG && needed == 10,
                format!("{small}, rdx {needed}"),
            );
            let len = k(RECV, self.wire, ptr, MSG_MAX as u64).0;
            let places = Get::open(&buffer[..len.max(0) as usize]).map(|(kind, id, _)| (kind, id));
            self.check(
                "the door answers HELLO with PLACES and the same id",
                places == Some((kind::PLACES, 1)),
                format!("{len} bytes, {places:?}"),
            );

            // Now the CALL. Everything after this line is not checked any more.
            loop {
                k(WAIT, msg(self.wire as u32), NO_LIMIT, 0);
                let len = k(RECV, self.wire, ptr, MSG_MAX as u64).0;
                if len < 8 {
                    continue;
                }
                let Some((kind::CALL, id, _)) = Get::open(&buffer[..len as usize]) else {
                    continue;
                };
                let text = format!(
                    "{}probe: {} checks passed, {} failed\n",
                    self.out, self.good, self.bad
                );
                worldsys::log!("probe: {} checks passed, {} failed", self.good, self.bad);
                let done = Put::new(kind::DONE, id)
                    .u8(1)
                    .u32(self.bad)
                    .u32(0)
                    .u64(text.len() as u64)
                    .str(text.as_bytes())
                    .done();
                k(SEND, self.wire, done.as_ptr() as u64, done.len() as u64);
            }
        }
    }

    pub fn main() -> ! {
        let i = info();
        let mut p = Probe {
            good: 0,
            bad: 0,
            out: String::new(),
            pages: i.pages,
            wire: i.wire as u64,
        };
        worldsys::log!("probe: starts in a world of {} pages", i.pages);
        p.world_info();
        p.time_and_wait();
        p.random();
        p.unknown_calls();
        p.send_and_recv();
        p.map_rules();
        p.enter_rules();
        p.programs();
        p.every_address();
        p.speed();
        p.table_pool();
        p.report()
    }
}
