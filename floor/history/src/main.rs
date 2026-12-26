//! Floor program 1, history: the thin half (contract, 14.1).
//!
//! It owns the disk and world memory, and nobody else can reach them. Every
//! moment of a world and the whole record go through this program. What it
//! decides is in the library (`history::keeper`); here are only the kernel
//! calls, world memory as the kernel shows it (5.2), and the main loop.
#![cfg_attr(target_os = "none", no_std, no_main)]

#[cfg(target_os = "none")]
rt::program!(program::main);

/// On an ordinary computer (`cargo test`) there is no program.
#[cfg(not(target_os = "none"))]
fn main() {}

#[cfg(target_os = "none")]
mod program {
    extern crate alloc;

    use abi::{
        DEV0, FULL, NO_LIMIT, PAUSE, PUT, RUN, TAKE, W_HISTORY, WORLDS, WorldRegs, msg, room, want,
    };
    use alloc::collections::VecDeque;
    use alloc::format;
    use alloc::vec;
    use alloc::vec::Vec;
    use core::ptr::copy_nonoverlapping;
    use histfmt::{Fail, Pages};
    use history::disk::Part;
    use history::keeper::{Keeper, Kernel};
    use history::virtio::Virtio;

    /// All memory of one world. History looks into it only while the world
    /// does not run: before its first RUN, or after PAUSE.
    struct Memory {
        base: *mut [u8; 4096],
        count: u32,
    }

    impl Pages for Memory {
        fn count(&self) -> u32 {
            self.count
        }

        fn read(&self, page: u32, to: &mut [u8; 4096]) {
            assert!(page < self.count);
            // SAFETY: the kernel maps `count` pages here for the life of this
            // program (5.2), and `page` is one of them. `to` lies elsewhere.
            unsafe { copy_nonoverlapping(self.base.add(page as usize), to, 1) };
        }

        fn write(&mut self, page: u32, from: &[u8; 4096]) {
            assert!(page < self.count);
            // SAFETY: as in `read`.
            unsafe { copy_nonoverlapping(from, self.base.add(page as usize), 1) };
        }
    }

    struct Calls([Memory; WORLDS as usize]);

    /// A call of history for one world: gives rax.
    fn call(number: u64, world: u8, b: u64, c: u64) -> i64 {
        // SAFETY: the pointers in `b` and `c` are those of the callers below.
        unsafe { rt::call(number, world as u64, b, c).0 as i64 }
    }

    impl Kernel for Calls {
        fn now(&self) -> (u64, u64) {
            rt::now()
        }

        fn say(&mut self, text: &str) {
            rt::say(text);
        }

        fn pause(&mut self, world: u8) -> bool {
            call(PAUSE, world, 0, 0) == 1
        }

        fn take(&mut self, world: u8, written: &mut [u64]) -> Option<Vec<u8>> {
            let mut regs = vec![0; size_of::<WorldRegs>()];
            let to = (regs.as_mut_ptr() as u64, written.as_mut_ptr() as u64);
            (call(TAKE, world, to.0, to.1) >= 0).then_some(regs)
        }

        fn put(&mut self, world: u8, regs: &[u8]) -> bool {
            regs.len() == size_of::<WorldRegs>() && call(PUT, world, regs.as_ptr() as u64, 0) == 0
        }

        fn run(&mut self, world: u8, lease: u64) -> bool {
            call(RUN, world, lease, 0) == 0
        }

        fn memory(&mut self, world: u8) -> &mut dyn Pages {
            &mut self.0[world as usize]
        }
    }

    pub fn main() -> ! {
        let info = rt::info();
        let sleep = || {
            rt::wait(DEV0, NO_LIMIT);
        };
        // SAFETY: the kernel has mapped the registers of the disk and the pool
        // at the addresses in StartInfo (5.2, 5.5), and only this program has them.
        let drive = unsafe { Virtio::start(info, sleep) };
        let disk = match drive {
            Ok(drive) => Part::new(drive),
            Err(why) => {
                rt::say(&format!("the disk cannot be used: {why}"));
                Err(Fail::Io)
            }
        };
        let calls = Calls(core::array::from_fn(|w| Memory {
            base: info.world_base[w] as *mut [u8; 4096],
            count: info.world_pages[w],
        }));
        let pages = &info.world_pages;
        let mut keeper = Keeper::start(calls, disk, info.starts, &info.floor_sum, pages);

        let (mut waits, mut out) = (VecDeque::new(), Vec::new());
        let mut message = Vec::new();
        loop {
            waits.extend(out.drain(..));
            // A long REPLAY goes out piece by piece, whenever the door has room.
            if waits.is_empty() {
                waits.extend(keeper.more());
            }
            while let Some(m) = waits.front() {
                match rt::send(W_HISTORY, m) {
                    Err(FULL) => break,
                    Err(error) => panic!("no way to the door: error {error}"),
                    Ok(()) => waits.pop_front(),
                };
                if waits.is_empty() {
                    waits.extend(keeper.more());
                }
            }
            // The door never asks more than a few things at once. So history
            // reads on also while an answer waits, and the two never wait for
            // each other.
            let mut mask = msg(W_HISTORY);
            if !waits.is_empty() {
                mask |= room(W_HISTORY);
            }
            mask |= (0..WORLDS).fold(0, |mask, w| mask | want(w));
            let news = rt::wait(mask, keeper.wake_at());
            keeper.time(&mut out);
            for w in (0..WORLDS).filter(|w| news & want(*w) != 0) {
                keeper.wants(w as usize);
            }
            if rt::recv(W_HISTORY, &mut message).is_ok() {
                keeper.message(&message, &mut out);
            }
        }
    }
}
