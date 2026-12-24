//! Help for tests on an ordinary computer: a small world in a buffer, with a
//! fake kernel under it (`kernel::Fake`). Not part of the world kernel.
//!
//! ```text
//! let mut t = testing::world(2048, &[("/etc/motd", "hello\n")]);
//! let pid = t.start();                      // a process that runs /bin/sh of the test seed
//! t.call(pid, 39, [0; 6]);                  // the program makes Linux call 39 (getpid)
//! assert_eq!(t.result(pid), pid as i64);
//! ```
//!
//! A test plays the Linux program itself: `call` lets the next ENTER come
//! back with a `syscall` whose number and arguments the test gives, runs
//! rounds of the main loop until that call has an answer or waits, and
//! `result` reads rax.

use crate::kernel::{Fake, Kernel};
use crate::{Pid, Tid, World, proc};
use abi::MapEntry;
use alloc::boxed::Box;
use alloc::rc::Rc;
use alloc::vec;
use alloc::vec::Vec;
use core::cell::RefCell;

/// The fake kernel, shared between the world kernel under test and the test.
#[derive(Clone)]
pub struct Shared(pub Rc<RefCell<Fake>>);

impl Kernel for Shared {
    fn enter(&mut self, space: u32, frame: u64, until: u64) -> i64 {
        self.0.borrow_mut().enter(space, frame, until)
    }
    fn map(&mut self, space: u32, entries: &[MapEntry]) -> i64 {
        self.0.borrow_mut().map(space, entries)
    }
    fn unmap(&mut self, space: u32, vaddr: u64, pages: u64) -> i64 {
        self.0.borrow_mut().unmap(space, vaddr, pages)
    }
    fn clear(&mut self, space: u32) -> i64 {
        self.0.borrow_mut().clear(space)
    }
    fn send(&mut self, m: &[u8]) -> i64 {
        self.0.borrow_mut().send(m)
    }
    fn recv(&mut self, to: &mut [u8]) -> i64 {
        self.0.borrow_mut().recv(to)
    }
    fn wait(&mut self, mask: u64, until: u64) -> u64 {
        self.0.borrow_mut().wait(mask, until)
    }
    fn time(&mut self) -> (u64, u64) {
        self.0.borrow_mut().time()
    }
    fn random(&mut self, to: &mut [u8]) {
        self.0.borrow_mut().random(to)
    }
}

/// A world for a test.
pub struct TestWorld {
    pub w: World,
    pub k: Shared,
    /// World memory. Kept so that it lives as long as `w`.
    memory: *mut u8,
    layout: core::alloc::Layout,
}

impl Drop for TestWorld {
    fn drop(&mut self) {
        // SAFETY: made in `world` with this layout, and `w` is not used after this.
        unsafe { alloc::alloc::dealloc(self.memory, self.layout) };
    }
}

/// A tiny Linux program file: one part at 0x400000 that may run, with a few bytes of code.
pub fn tiny_program() -> Vec<u8> {
    let mut f = vec![0u8; 128];
    f[..4].copy_from_slice(b"\x7fELF");
    (f[4], f[5], f[6]) = (2, 1, 1);
    f[16..18].copy_from_slice(&2u16.to_le_bytes());
    f[18..20].copy_from_slice(&62u16.to_le_bytes());
    f[24..32].copy_from_slice(&0x40_0078u64.to_le_bytes()); // entry
    f[32..40].copy_from_slice(&64u64.to_le_bytes()); // the table of parts
    f[54..56].copy_from_slice(&56u16.to_le_bytes());
    f[56..58].copy_from_slice(&1u16.to_le_bytes());
    f[64..68].copy_from_slice(&1u32.to_le_bytes()); // a part to load
    f[68..72].copy_from_slice(&5u32.to_le_bytes()); // may be read and run
    f[80..88].copy_from_slice(&0x40_0000u64.to_le_bytes());
    f[96..104].copy_from_slice(&128u64.to_le_bytes());
    f[104..112].copy_from_slice(&128u64.to_le_bytes());
    f[120..122].copy_from_slice(&[0x0F, 0x05]); // syscall
    f
}

/// Makes a world of `pages` pages. Its seed holds `/bin/sh` (a tiny program),
/// `/root`, `/tmp`, `/etc`, and the files given as (path, content). A path
/// that ends in `/` is a folder; a content that starts with `->` is a link.
pub fn world(pages: u32, files: &[(&str, &str)]) -> TestWorld {
    let len = pages as usize * 4096;
    let layout = core::alloc::Layout::from_size_align(len, 4096).unwrap();
    // SAFETY: a zeroed buffer of whole pages, freed in `drop`.
    let memory = unsafe { alloc::alloc::alloc_zeroed(layout) };
    assert!(!memory.is_null());
    // SAFETY: the buffer just made.
    let mem = unsafe { core::slice::from_raw_parts_mut(memory, len) };

    let program = tiny_program();
    let mut entries: Vec<(&str, u16, u16, &[u8])> = vec![
        ("/bin", 1, 0o755, b""),
        ("/bin/sh", 2, 0o755, &program),
        ("/etc", 1, 0o755, b""),
        ("/root", 1, 0o700, b""),
        ("/tmp", 1, 0o1777, b""),
    ];
    for (path, content) in files {
        match (path.strip_suffix('/'), content.strip_prefix("->")) {
            (Some(folder), _) => entries.push((folder, 1, 0o755, b"")),
            (None, Some(target)) => entries.push((path, 3, 0o777, target.as_bytes())),
            (None, None) => entries.push((path, 2, 0o644, content.as_bytes())),
        }
    }
    entries.sort_by(|a, b| a.0.split('/').cmp(b.0.split('/')));

    // The seed, as the image tool writes it (contract, 8.1), from page 300 on.
    let seed = 300 * 4096usize;
    let names_at = 16 + 32 * entries.len();
    let mut names: Vec<u8> = Vec::new();
    let mut table: Vec<u8> = Vec::new();
    let names_len: usize = entries
        .iter()
        .map(|e| e.0.len() + if e.1 == 3 { e.3.len() } else { 0 })
        .sum();
    let mut page = (seed + names_at + names_len).div_ceil(4096);
    for (path, kind, mode, content) in &entries {
        let path_at = names_at + names.len();
        names.extend_from_slice(path.as_bytes());
        let (mut link, mut link_len, mut data_page, mut data_len) = (0, 0, 0, 0u64);
        if *kind == 3 {
            (link, link_len) = (names_at + names.len(), content.len());
            names.extend_from_slice(content);
        } else if *kind == 2 && !content.is_empty() {
            (data_page, data_len) = (page, content.len() as u64);
            mem[page * 4096..page * 4096 + content.len()].copy_from_slice(content);
            page += content.len().div_ceil(4096);
        }
        table.extend_from_slice(&kind.to_le_bytes());
        table.extend_from_slice(&mode.to_le_bytes());
        for v in [path_at, path.len(), link, link_len, data_page] {
            table.extend_from_slice(&(v as u32).to_le_bytes());
        }
        table.extend_from_slice(&data_len.to_le_bytes());
    }
    for (at, v) in [(0, entries.len()), (4, names_at), (8, names.len())] {
        mem[seed + at..seed + at + 4].copy_from_slice(&(v as u32).to_le_bytes());
    }
    mem[seed + 16..seed + 16 + table.len()].copy_from_slice(&table);
    mem[seed + names_at..seed + names_at + names.len()].copy_from_slice(&names);
    // WorldInfo.
    mem[..8].copy_from_slice(&abi::WORLD_MAGIC);
    mem[8..12].copy_from_slice(&abi::ABI.to_le_bytes());
    mem[12..16].copy_from_slice(&pages.to_le_bytes());
    mem[16..24].copy_from_slice(&1u64.to_le_bytes()); // epoch
    mem[28..32].copy_from_slice(&abi::W_WORLD.to_le_bytes());
    mem[32..40].copy_from_slice(&(seed as u64).to_le_bytes());
    mem[40..48].copy_from_slice(&((page * 4096 - seed) as u64).to_le_bytes());

    let k = Shared(Rc::new(RefCell::new(Fake::new(memory, pages))));
    let w = World::new(Box::new(k.clone()), memory).expect("the test world is good");
    TestWorld {
        w,
        k,
        memory,
        layout,
    }
}

impl TestWorld {
    /// Starts a process that runs `/bin/sh` of the test seed, with /dev/null
    /// as its three file numbers. Gives its pid (which is also its thread).
    pub fn start(&mut self) -> Pid {
        let w = &mut self.w;
        let fs = crate::files::Fs::default();
        let null = crate::files::open_path(
            w,
            &fs,
            crate::files::ROOT,
            b"/dev/null",
            crate::linux::O_RDWR,
            0,
        )
        .unwrap();
        crate::files::hold(w, null);
        crate::files::hold(w, null);
        let argv = [b"/bin/sh".to_vec()];
        let spawn = proc::Spawn {
            path: b"/bin/sh",
            argv: &argv,
            envp: &[],
            cwd: crate::files::ROOT,
            fds: [null, null, null],
            step: 0,
        };
        proc::spawn(w, spawn).expect("the test program starts")
    }

    /// One round of the main loop.
    pub fn turn(&mut self) {
        crate::core::turn(&mut self.w);
    }

    /// A few rounds of the main loop: enough for every waiting call to run
    /// again and for messages to be taken. The fake kernel's clock stands
    /// still meanwhile (see `pass`).
    pub fn settle(&mut self) {
        for _ in 0..4 {
            self.turn();
        }
    }

    /// Time passes on the kernel's clock; then the loop runs a few rounds.
    pub fn pass(&mut self, ns: u64) {
        self.k.0.borrow_mut().now += ns;
        self.settle();
    }

    /// Thread `t` makes a Linux call: `number` with six arguments. Runs the
    /// loop until that ENTER has happened. Afterwards the call has its answer
    /// (`result`), or the thread waits (`waits`), or it is gone.
    pub fn call(&mut self, t: Tid, number: u64, a: [u64; 6]) {
        let space = self.w.space_of(t).expect("the thread exists");
        let play: crate::kernel::Play = Box::new(move |_, f| {
            f.gpr[0] = number;
            (f.gpr[5], f.gpr[4], f.gpr[3], f.gpr[10], f.gpr[8], f.gpr[9]) =
                (a[0], a[1], a[2], a[3], a[4], a[5]);
            f.rip += 2;
            abi::SYSCALL as i64
        });
        self.k
            .0
            .borrow_mut()
            .plays
            .entry(space)
            .or_default()
            .push_back(play);
        for _ in 0..200 {
            if self
                .k
                .0
                .borrow()
                .plays
                .get(&space)
                .is_none_or(|plays| plays.is_empty())
            {
                // The call is made. Let the others see what it did.
                return self.settle();
            }
            self.turn();
        }
        panic!("the thread did not get to run");
    }

    /// rax of thread `t`: the answer of its last call.
    pub fn result(&mut self, t: Tid) -> i64 {
        crate::core::frame(&mut self.w, t).gpr[0] as i64
    }

    /// True if the call of thread `t` waits (the restart rule).
    pub fn waits(&self, t: Tid) -> bool {
        self.w
            .core
            .thread(t)
            .is_some_and(|thread| thread.state == crate::core::State::Waiting)
    }

    /// True if thread `t` still exists.
    pub fn lives(&self, t: Tid) -> bool {
        self.w.core.thread(t).is_some()
    }

    /// Puts bytes into the memory of a process, at an address that this
    /// function makes writable first. For the arguments of calls.
    pub fn poke(&mut self, pid: Pid, at: u64, bytes: &[u8]) {
        let space = self.w.procs.get(pid).unwrap().space;
        let page = at / 4096 * 4096;
        let len = (at + bytes.len() as u64).div_ceil(4096) * 4096 - page;
        crate::mem::with(&mut self.w, space, |m, w| {
            if m.area_at(at).is_none() {
                use crate::linux::*;
                m.map(
                    w,
                    page,
                    len,
                    PROT_READ | PROT_WRITE,
                    MAP_PRIVATE | MAP_ANONYMOUS | MAP_FIXED,
                    None,
                )
                .unwrap();
            }
            m.put(w, at, bytes).unwrap();
        })
        .unwrap();
    }

    /// Reads bytes out of the memory of a process.
    pub fn peek(&mut self, pid: Pid, at: u64, len: usize) -> Vec<u8> {
        let space = self.w.procs.get(pid).unwrap().space;
        let mut bytes = vec![0; len];
        crate::mem::get(&mut self.w, space, at, &mut bytes).unwrap();
        bytes
    }

    /// The messages that the world kernel has sent to the door, taken out.
    pub fn sent(&mut self) -> Vec<Vec<u8>> {
        core::mem::take(&mut self.k.0.borrow_mut().sent)
    }

    /// A message from the door arrives, and the loop runs until it has taken it.
    pub fn deliver(&mut self, m: Vec<u8>) {
        self.k.0.borrow_mut().inbox.push_back(m);
        self.settle();
    }

    /// Lets the world say HELLO and answers it with PLACES, as the door does at every start.
    pub fn greet(&mut self) {
        self.turn();
        let hello = self.sent().pop().expect("the world says HELLO");
        let (kind, id, _) = crate::msg::Get::open(&hello).unwrap();
        assert_eq!(kind, abi::kinds::world::HELLO);
        self.deliver(
            crate::msg::Put::new(abi::kinds::world::PLACES, id)
                .u16(0)
                .done(),
        );
        assert!(self.w.core.door_ready);
    }
}
