//! One world on the host: its memory, its world kernel process, its spaces,
//! its wire, and the kernel calls of contract section 7 played for it.
//!
//! What is the same as on our kernel: numbers, argument rules, results and
//! errors of SEND, RECV, TIME, RANDOM, ENTER, MAP, UNMAP and CLEAR; the size
//! of the queues; the pool of page-table frames; the cleaning of registers;
//! what PUT does. WAIT needs the door and lives in `run.rs`.
//!
//! What is different is listed in docs/build-notes/world-bench.md.

use crate::first::{self, Entry, Plan};
use crate::sys::{self, Child, Ctrl, Res, Shared, Stop};
use crate::tables::{self, Tables};
use crate::wire::Queue;
use abi::{
    BAD, BIG, EMPTY, EXC, FAULT, FULL, MAP_MAX, MAP_RUN, MAP_WRITE, MAX_SPACES, MSG_MAX, NO,
    RANDOM_MAX, RFLAGS_KEEP, RFLAGS_SET, SLICE, SYSCALL, TIMEUP, USER_TOP, WBASE, WorldRegs,
};
use std::collections::BTreeMap;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// The world kernel's log: a ring of text in world pages 1 to 16 (see
/// worldsys/src/log.rs, which owns these numbers).
pub const LOG_AT: u64 = 4096;
pub const LOG_MAGIC: [u8; 8] = *b"PILOTLOG";
pub const LOG_HEAD: u64 = 32;
pub const LOG_BYTES: u64 = 16 * 4096 - LOG_HEAD;

const PAGE: u64 = 4096;
const FRAME: u64 = 1024;
/// A mark in the rights of a page of a space: the host did not allow the mapping.
const REFUSED: u32 = 0x100;
/// Below this address a host may refuse mappings (its setting vm.mmap_min_addr).
const LOW: u64 = 0x10_0000;
const SI_KERNEL: i32 = 0x80;

fn err(v: i64) -> u64 {
    v as u64
}

/// A space: what MAP put there, and the child process that holds it.
#[derive(Default)]
struct Space {
    child: Option<Child>,
    /// Page of the space -> (world page, rights).
    pages: BTreeMap<u64, (u32, u32)>,
    tables: Tables,
}

/// What `step` found.
pub enum Event {
    /// The world kernel made a kernel call: number and three arguments.
    Call(u64, u64, u64, u64),
    /// The world kernel itself had an exception (contract, 7.1): the world is Broken.
    Broken(Look),
    /// It ran until the time limit without a kernel call.
    Stuck,
}

/// The fields of `WorldLook` for a broken world.
#[derive(Clone, Copy, Debug)]
pub struct Look {
    pub vector: u32,
    pub error: u64,
    pub addr: u64,
    pub rip: u64,
}

/// A saved state of the world: all its memory and its registers.
pub struct Moment {
    pub number: u32,
    pub memory: Vec<u8>,
    pub regs: WorldRegs,
}

/// Rules of our kernel that worldhost can leave out on purpose, to show that
/// the probe notices (contract, 15.8: a test proves something only if it
/// fails without the protection). Set with the environment variable
/// PILOT_WORLDHOST_BAD, names divided by commas. Only `test.py bench` uses it.
#[derive(Clone, Copy, Default)]
pub struct Bad {
    /// The world's pool of page-table frames has no end.
    pub pool: bool,
    /// A queue of the wire is never full.
    pub queue: bool,
    /// MAP does not check the number of the world page.
    pub map: bool,
    /// ENTER may last as long as `until` says.
    pub slice: bool,
    /// CPUID shows the host's processor as it is.
    pub cpuid: bool,
    /// The first start does not raise PUTBACK.
    pub putback: bool,
}

impl Bad {
    pub const NAMES: [&'static str; 6] = ["pool", "queue", "map", "slice", "cpuid", "putback"];

    fn from_environment() -> Res<Bad> {
        let mut bad = Bad::default();
        let Ok(names) = std::env::var("PILOT_WORLDHOST_BAD") else {
            return Ok(bad);
        };
        for name in names.split(',').filter(|n| !n.is_empty()) {
            match name {
                "pool" => bad.pool = true,
                "queue" => bad.queue = true,
                "map" => bad.map = true,
                "slice" => bad.slice = true,
                "cpuid" => bad.cpuid = true,
                "putback" => bad.putback = true,
                other => {
                    return Err(format!(
                        "PILOT_WORLDHOST_BAD: unknown name {other:?}; known: {}",
                        Bad::NAMES.join(", ")
                    ));
                }
            }
        }
        eprintln!(
            "worldhost: BROKEN ON PURPOSE (PILOT_WORLDHOST_BAD={names}): this run proves nothing about a world"
        );
        Ok(bad)
    }
}

pub struct World {
    pub bad: Bad,
    pub mem: Shared,
    pub pages: u32,
    pub plan: Plan,
    pub wire: u32,
    ctrl: Ctrl,
    sys: Child,
    /// The registers of the world kernel process at the kernel call it is stopped in.
    at_call: Option<libc::user_regs_struct>,
    spaces: Vec<Space>,
    frames_used: u32,
    frames_limit: u32,
    pub frames_peak: u32,
    pub to_world: Queue,
    pub to_door: Queue,
    putback: bool,
    started: Instant,
    /// Added to the kernel's clock; `--jump-ms` changes it at a put-back.
    jump: i64,
    add_1970: u64,
    pub calls: u64,
    pub enters: u64,
    pub epoch: u64,
    mxcsr_mask: u32,
    log_seen: u64,
    pub trace: bool,
    /// The test feature `shake_spaces` (15.8, T19, T20): empty all spaces of
    /// the world at every tenth return from ENTER.
    pub shake: bool,
    /// How often that was done.
    pub shakes: u64,
    /// Every child process that was ever made: (process id, start time).
    pub children: Vec<(i32, u64)>,
}

fn get64(b: &[u8], at: usize) -> u64 {
    u64::from_le_bytes(b[at..at + 8].try_into().unwrap())
}

fn put64(b: &mut [u8], at: usize, v: u64) {
    b[at..at + 8].copy_from_slice(&v.to_le_bytes());
}

/// `checks::may_map` of the contract (section 7): the page must be inside the
/// world, the address a page start below `USER_TOP`, the rights only bits 1 and 2.
pub fn may_map(world_pages: u32, vaddr: u64, wpage: u32, rights: u32) -> bool {
    wpage < world_pages
        && vaddr.is_multiple_of(PAGE)
        && vaddr < USER_TOP
        && rights & !(MAP_WRITE | MAP_RUN) == 0
}

impl World {
    /// Makes the world: memory with its first moment, and the world kernel
    /// process, stopped before its first instruction.
    pub fn new(pages: u32, wire: u32, name: &[u8], worldsys: &[u8], files: &[Entry]) -> Res<World> {
        let mut mem = Shared::new("pilot-world", pages as usize * PAGE as usize)?;
        let (regs, plan) = first::first_moment(pages, wire, name, worldsys, files, mem.bytes())
            .map_err(|e| e.to_string())?;
        let mut ctrl = Ctrl::new()?;
        let mut child = Child::spawn(&mut ctrl)?;
        // The flat view (5.3): all of world memory at 4000_0000, readable,
        // writable and runnable, and nothing else.
        let prot = (libc::PROT_READ | libc::PROT_WRITE | libc::PROT_EXEC) as u64;
        let flags = (libc::MAP_SHARED | libc::MAP_FIXED) as u64;
        match child.run_table(
            &mut ctrl,
            &[[
                sys::HOST_MMAP,
                WBASE,
                mem.len as u64,
                prot,
                flags,
                mem.fd as u64,
                0,
            ]],
        )? {
            Ok(()) => {}
            Err((_, e)) => {
                return Err(format!(
                    "the host did not map world memory at {WBASE:#x}: error {e}"
                ));
            }
        }
        let ctrl_at = child.ctrl;
        child.run_last(
            &mut ctrl,
            [sys::HOST_MUNMAP, ctrl_at, sys::CTRL_LEN, 0, 0, 0, 0],
            0,
        )?;
        let mxcsr_mask = match u32::from_le_bytes(child.fx()?[28..32].try_into().unwrap()) {
            0 => 0xFFBF,
            mask => mask,
        };
        let since_1970 = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|e| e.to_string())?
            .as_nanos() as u64;
        let bad = Bad::from_environment()?;
        let mut world = World {
            bad,
            mem,
            pages,
            plan,
            wire,
            ctrl,
            children: vec![(child.pid, child.born)],
            sys: child,
            at_call: None,
            spaces: (0..MAX_SPACES).map(|_| Space::default()).collect(),
            frames_used: 0,
            frames_limit: if bad.pool {
                u32::MAX
            } else {
                tables::limit(pages)
            },
            frames_peak: 0,
            to_world: Queue::new(),
            to_door: Queue::new(),
            putback: false,
            started: Instant::now(),
            jump: 0,
            add_1970: since_1970,
            calls: 0,
            enters: 0,
            epoch: 0,
            mxcsr_mask,
            log_seen: 0,
            shake: false,
            shakes: 0,
            trace: false,
            // What follows is what history does at every start (4, 9.4, 9.5):
            // it puts the present moment into memory, which is a put-back.
            // The start is a put-back for the world like any other: a new
            // epoch, PUT, PUTBACK (section 4, floor step 1).
        };
        world.put(None, &regs, 0, 0)?;
        if bad.putback {
            world.putback = false;
        }
        Ok(world)
    }

    /// The kernel's clock: nanoseconds since the start.
    pub fn now(&self) -> u64 {
        (self.started.elapsed().as_nanos() as i64 + self.jump).max(0) as u64
    }

    /// The moment of the host's clock at which the kernel's clock shows `time`.
    pub fn host_time(&self, time: u64) -> Instant {
        let now = self.now();
        Instant::now() + Duration::from_nanos(time.saturating_sub(now))
    }

    pub fn world_kernel_pid(&self) -> i32 {
        self.sys.pid
    }

    // ----- the world kernel process ------------------------------------

    /// Lets the world kernel run until its next kernel call.
    pub fn step(&mut self, give_up: Instant) -> Res<Event> {
        self.at_call = None;
        loop {
            let stop = self.sys.run(Some(give_up))?;
            let mut regs = self.sys.regs()?;
            let (vector, error, addr) = match stop {
                Stop::Syscall => {
                    self.calls += 1;
                    self.at_call = Some(regs);
                    return Ok(Event::Call(regs.orig_rax, regs.rdi, regs.rsi, regs.rdx));
                }
                Stop::Signal(libc::SIGSTOP) => return Ok(Event::Stuck),
                Stop::Signal(libc::SIGSEGV) => {
                    let (code, addr) = self.sys.signal_info()?;
                    if code == SI_KERNEL
                        && self.flat(regs.rip, 2).is_some_and(|b| b == [0x0F, 0xA2])
                    {
                        answer_cpuid(&mut regs, self.bad.cpuid);
                        self.sys.set_regs(&regs)?;
                        continue;
                    }
                    if code == SI_KERNEL {
                        (13, 0, 0)
                    } else {
                        (14, 0, addr)
                    }
                }
                Stop::Signal(signal) => match exception(signal, self.sys.signal_info()?.0) {
                    Some(vector) => (vector, 0, 0),
                    None => continue, // a signal from outside that means nothing here
                },
                Stop::Exited(_) | Stop::Killed(_) => {
                    return Err(format!("the world kernel process is gone: {stop:?}"));
                }
            };
            return Ok(Event::Broken(Look {
                vector,
                error,
                addr,
                rip: regs.rip,
            }));
        }
    }

    /// Gives the result of the kernel call back: rax, and rdx where the call has a second result.
    /// A call without a second result keeps rdx (section 7).
    pub fn answer(&mut self, rax: u64, rdx: Option<u64>) -> Res<()> {
        let mut regs = self.at_call.take().ok_or("no kernel call is open")?;
        regs.rax = rax;
        if let Some(rdx) = rdx {
            regs.rdx = rdx;
        }
        regs.orig_rax = u64::MAX;
        self.sys.set_regs(&regs)
    }

    /// The registers of the world kernel as they were before the `syscall`
    /// instruction of the kernel call it is stopped in. A world that is saved
    /// while it sleeps in WAIT has exactly these (section 7), and so the call
    /// simply runs again after a put-back. worldhost saves at other calls the same way.
    fn regs_before_call(&self) -> Res<WorldRegs> {
        let r = self.at_call.as_ref().ok_or("no kernel call is open")?;
        Ok(WorldRegs {
            gpr: [
                r.orig_rax, r.rbx, r.rcx, r.rdx, r.rsi, r.rdi, r.rbp, r.rsp, r.r8, r.r9, r.r10,
                r.r11, r.r12, r.r13, r.r14, r.r15,
            ],
            rip: r.rip - 2,
            rflags: r.eflags,
            fs_base: r.fs_base,
            gs_base: r.gs_base,
            fx: self.sys.fx()?,
        })
    }

    // ----- history: TAKE and PUT ---------------------------------------

    /// Takes a moment: all memory and the registers. Only at a kernel call.
    pub fn take(&mut self, number: u32) -> Res<Moment> {
        Ok(Moment {
            number,
            memory: self.mem.bytes().to_vec(),
            regs: self.regs_before_call()?,
        })
    }

    /// How many pages of the world hold other bytes now than in the moment, and
    /// how many of these are not all zero. The second number is what history
    /// would have to write to keep the present state too (9.3).
    pub fn changed_since(&mut self, moment: &Moment) -> (usize, usize) {
        let now = self.mem.bytes().chunks_exact(PAGE as usize);
        let then = moment.memory.chunks_exact(PAGE as usize);
        let (mut changed, mut written) = (0, 0);
        for (page, _) in now.zip(then).filter(|(a, b)| a != b) {
            changed += 1;
            written += page.iter().any(|&b| b != 0) as usize;
        }
        (changed, written)
    }

    /// Puts a moment back, as 9.4 and PUT say: the memory; a new epoch and
    /// the number of the moment in WorldInfo; the registers, cleaned; all 256
    /// spaces empty; both queues of the wire empty; PUTBACK raised.
    /// `memory` = None leaves the memory as it is (the first start).
    pub fn put(
        &mut self,
        memory: Option<&[u8]>,
        regs: &WorldRegs,
        number: u32,
        jump: i64,
    ) -> Res<()> {
        if regs.rip >= USER_TOP || regs.fs_base >= USER_TOP || regs.gs_base >= USER_TOP {
            return Err("PUT: BAD (registers)".into());
        }
        if let Some(memory) = memory {
            self.mem.bytes().copy_from_slice(memory);
        }
        self.epoch += 1;
        let epoch = self.epoch;
        let bytes = self.mem.bytes();
        put64(bytes, 16, epoch);
        bytes[24..28].copy_from_slice(&number.to_le_bytes());

        let mut r = self.sys.blank_regs();
        let g = &regs.gpr;
        (r.rax, r.rbx, r.rcx, r.rdx, r.rsi, r.rdi, r.rbp, r.rsp) =
            (g[0], g[1], g[2], g[3], g[4], g[5], g[6], g[7]);
        (r.r8, r.r9, r.r10, r.r11, r.r12, r.r13, r.r14, r.r15) =
            (g[8], g[9], g[10], g[11], g[12], g[13], g[14], g[15]);
        r.rip = regs.rip;
        r.eflags = (regs.rflags & RFLAGS_KEEP) | RFLAGS_SET;
        r.fs_base = regs.fs_base;
        r.gs_base = regs.gs_base;
        self.sys.set_regs(&r)?;
        let mut fx = regs.fx;
        self.cut_mxcsr(&mut fx);
        self.sys.set_fx(&fx)?;
        self.at_call = None;

        for space in 0..MAX_SPACES as u64 {
            self.clear(space)?;
        }
        self.to_world.clear();
        self.to_door.clear();
        self.putback = true;
        self.jump += jump;
        // The log went back with the memory. Do not print old lines again.
        self.log_seen = self.log_written().unwrap_or(0);
        Ok(())
    }

    fn cut_mxcsr(&self, fx: &mut [u8; 512]) {
        let mxcsr = u32::from_le_bytes(fx[24..28].try_into().unwrap()) & self.mxcsr_mask;
        fx[24..28].copy_from_slice(&mxcsr.to_le_bytes());
    }

    // ----- events for WAIT ---------------------------------------------

    /// The events that are true now: msg and room of the world's wire, and PUTBACK.
    pub fn events(&self) -> u64 {
        let mut bits = 0;
        if self.to_world.has_message() {
            bits |= abi::msg(self.wire);
        }
        if self.to_door.has_room() {
            bits |= abi::room(self.wire);
        }
        if self.putback {
            bits |= abi::PUTBACK;
        }
        bits
    }

    /// PUTBACK is remembered until WAIT has returned it once.
    pub fn putback_was_told(&mut self) {
        self.putback = false;
    }

    // ----- memory of the world -----------------------------------------

    /// The bytes of a flat-view pointer range, if all of it lies in the world.
    fn flat(&mut self, ptr: u64, len: u64) -> Option<&mut [u8]> {
        let from = ptr.checked_sub(WBASE)?;
        let to = from.checked_add(len)?;
        (to <= self.mem.len as u64).then(|| &mut self.mem.bytes()[from as usize..to as usize])
    }

    /// Bytes of a space, read through what MAP put there. None if a page is not mapped.
    fn peek(&mut self, space: usize, vaddr: u64, len: usize) -> Option<Vec<u8>> {
        let mut out = Vec::with_capacity(len);
        for i in 0..len as u64 {
            let at = vaddr.wrapping_add(i);
            let (wpage, _) = *self.spaces[space].pages.get(&(at / PAGE))?;
            out.push(self.mem.bytes()[(wpage as u64 * PAGE + at % PAGE) as usize]);
        }
        Some(out)
    }

    // ----- SEND, RECV, TIME, RANDOM --------------------------------------

    // SEND and RECV look at the wire first (NO), then at pointer and length
    // (BAD), then at the queue (section 7).
    pub fn send(&mut self, wire: u64, ptr: u64, len: u64) -> u64 {
        if wire != self.wire as u64 {
            return err(NO);
        }
        if len == 0 || len > MSG_MAX as u64 {
            return err(BAD);
        }
        let Some(m) = self.flat(ptr, len).map(|m| m.to_vec()) else {
            return err(BAD);
        };
        if self.to_door.send(&m) {
            return 0;
        }
        if self.bad.queue {
            // A queue without an end: make room by losing the oldest message.
            self.to_door.recv();
            self.to_door.send(&m);
            return 0;
        }
        err(FULL)
    }

    /// Gives (rax, rdx, the message if one was taken).
    pub fn recv(&mut self, wire: u64, ptr: u64, cap: u64) -> (u64, Option<u64>, Option<Vec<u8>>) {
        if wire != self.wire as u64 {
            return (err(NO), None, None);
        }
        // Of the room `cap`, at most the first 65,536 bytes are checked and
        // written, because no message is longer (section 7, RECV).
        if self.flat(ptr, cap.min(abi::MSG_MAX as u64)).is_none() {
            return (err(BAD), None, None);
        }
        let Some(len) = self.to_world.next_len() else {
            return (err(EMPTY), None, None);
        };
        if len as u64 > cap {
            return (err(BIG), Some(len as u64), None);
        }
        let m = self.to_world.recv().unwrap();
        self.flat(ptr, len as u64).unwrap().copy_from_slice(&m);
        (len as u64, None, Some(m))
    }

    pub fn time(&self) -> (u64, u64) {
        (self.now(), self.add_1970)
    }

    pub fn random(&mut self, ptr: u64, len: u64) -> Res<u64> {
        if len > RANDOM_MAX as u64 {
            return Ok(err(BAD));
        }
        let Some(to) = self.flat(ptr, len) else {
            return Ok(err(BAD));
        };
        sys::random(to)?;
        Ok(0)
    }

    // ----- MAP, UNMAP, CLEAR ---------------------------------------------

    fn child(&mut self, space: usize) -> Res<&mut Child> {
        if self.spaces[space].child.is_none() {
            let child = Child::spawn(&mut self.ctrl)?;
            self.children.push((child.pid, child.born));
            self.spaces[space].child = Some(child);
        }
        Ok(self.spaces[space].child.as_mut().unwrap())
    }

    /// Lets the child of a space make host calls; any failure is worldhost's own fault.
    fn host_calls(&mut self, space: usize, commands: &[[u64; 7]]) -> Res<()> {
        let Some(child) = self.spaces[space].child.as_mut() else {
            return Ok(());
        };
        match child.run_table(&mut self.ctrl, commands)? {
            Ok(()) => Ok(()),
            Err((n, e)) => Err(format!(
                "the host refused call {:?} for space {space}: error {e}. This is a limit of worldhost, not of the world.",
                commands[n]
            )),
        }
    }

    pub fn map(&mut self, space: u64, ptr: u64, n: u64) -> Res<u64> {
        if space >= MAX_SPACES as u64 || n == 0 || n > MAP_MAX as u64 {
            return Ok(err(BAD));
        }
        let space = space as usize;
        let Some(raw) = self.flat(ptr, n * 16).map(|b| b.to_vec()) else {
            return Ok(err(BAD));
        };
        let mut entries: Vec<(u64, u32, u32)> = Vec::new();
        let mut table = None; // the 2 MB of the entry before: its tables are counted already
        for (i, e) in raw.chunks_exact(16).enumerate() {
            let vaddr = get64(e, 0);
            let wpage = u32::from_le_bytes(e[8..12].try_into().unwrap());
            let rights = u32::from_le_bytes(e[12..16].try_into().unwrap());
            let pages_checked = if self.bad.map { u32::MAX } else { self.pages };
            if !may_map(pages_checked, vaddr, wpage, rights) {
                if i == 0 {
                    return Ok(err(BAD));
                }
                break;
            }
            // Page tables come from the world's own pool (5.4).
            if table != Some(vaddr >> 21) {
                let needs = self.spaces[space].tables.needs(vaddr);
                if self.frames_used + needs > self.frames_limit {
                    break;
                }
                self.spaces[space].tables.add(vaddr);
                self.frames_used += needs;
                table = Some(vaddr >> 21);
            }
            entries.push((vaddr, wpage, rights));
        }
        self.frames_peak = self.frames_peak.max(self.frames_used);
        if entries.is_empty() {
            return Ok(0);
        }

        // The host side. First get the control pages out of the way.
        let ctrl_at = self.child(space)?.ctrl;
        if entries
            .iter()
            .any(|e| e.0 >= ctrl_at && e.0 < ctrl_at + sys::CTRL_LEN)
        {
            let mut to = sys::CTRL_FIRST;
            while !self.spaces[space].tables.untouched(to) || to == ctrl_at {
                to -= 0x20_0000;
            }
            let (maymove, fixed) = (1, 2);
            let command = [
                sys::HOST_MREMAP,
                ctrl_at,
                sys::CTRL_LEN,
                sys::CTRL_LEN,
                maymove | fixed,
                to,
                0,
            ];
            let Space { child, .. } = &mut self.spaces[space];
            child
                .as_mut()
                .unwrap()
                .run_last(&mut self.ctrl, command, to)?;
        }
        // Neighbours in the space that are neighbours in the world become one mapping of the host.
        let fd = self.mem.fd as u64;
        let mut commands: Vec<[u64; 7]> = Vec::new();
        let mut last: Option<(u64, u32, u32)> = None;
        for &(vaddr, wpage, rights) in &entries {
            let joins =
                last.is_some_and(|(v, w, r)| v + PAGE == vaddr && w + 1 == wpage && r == rights);
            if joins {
                commands.last_mut().unwrap()[2] += PAGE;
            } else {
                let mut prot = libc::PROT_READ;
                if rights & MAP_WRITE != 0 {
                    prot |= libc::PROT_WRITE;
                }
                if rights & MAP_RUN != 0 {
                    prot |= libc::PROT_EXEC;
                }
                let flags = (libc::MAP_SHARED | libc::MAP_FIXED) as u64;
                commands.push([
                    sys::HOST_MMAP,
                    vaddr,
                    PAGE,
                    prot as u64,
                    flags,
                    fd,
                    wpage as u64 * PAGE,
                ]);
            }
            last = Some((vaddr, wpage, rights));
        }
        let refused = self.host_maps(space, &commands)?;
        for &(vaddr, wpage, rights) in &entries {
            let refused = if refused.contains(&vaddr) { REFUSED } else { 0 };
            self.spaces[space]
                .pages
                .insert(vaddr / PAGE, (wpage, rights | refused));
        }
        Ok(entries.len() as u64)
    }

    /// Lets the child of a space make these `mmap` calls. Gives the addresses
    /// that the host did not allow: the lowest pages of memory, which only a
    /// program with special rights on the host may map. On our kernel a world
    /// may map them. So the mapping counts as done, and only a program that
    /// really touches such a page stops worldhost (see `enter`).
    fn host_maps(&mut self, space: usize, commands: &[[u64; 7]]) -> Res<Vec<u64>> {
        let mut refused = Vec::new();
        let mut todo: Vec<[u64; 7]> = commands.to_vec();
        while !todo.is_empty() {
            let Space { child, .. } = &mut self.spaces[space];
            let child = child.as_mut().ok_or("a space without a child")?;
            let Err((n, e)) = child.run_table(&mut self.ctrl, &todo)? else {
                break;
            };
            let failed = todo[n];
            if e != -(libc::EPERM as i64) || failed[1] >= LOW {
                return Err(format!(
                    "the host refused to map {:#x} ({} bytes) for space {space}: error {e}. This is a limit of worldhost, not of the world.",
                    failed[1], failed[2]
                ));
            }
            let mut rest = todo.split_off(n);
            rest.remove(0);
            if failed[2] > PAGE {
                // Try its pages one by one: the higher ones may be allowed.
                let pages = (0..failed[2] / PAGE).map(|i| {
                    let mut one = failed;
                    (one[1], one[2], one[6]) = (failed[1] + i * PAGE, PAGE, failed[6] + i * PAGE);
                    one
                });
                todo = pages.chain(rest).collect();
            } else {
                refused.push(failed[1]);
                todo = rest;
            }
        }
        Ok(refused)
    }

    /// The host calls that unmap `from..to` in a child but leave its control pages.
    fn unmap_commands(ctrl_at: u64, from: u64, to: u64) -> Vec<[u64; 7]> {
        let mut commands = Vec::new();
        let ctrl_end = ctrl_at + sys::CTRL_LEN;
        for (a, b) in [(from, to.min(ctrl_at)), (from.max(ctrl_end), to)] {
            if a < b {
                commands.push([sys::HOST_MUNMAP, a, b - a, 0, 0, 0, 0]);
            }
        }
        commands
    }

    pub fn unmap(&mut self, space: u64, vaddr: u64, pages: u64) -> Res<u64> {
        let end = pages
            .checked_mul(PAGE)
            .and_then(|len| vaddr.checked_add(len));
        if space >= MAX_SPACES as u64
            || !vaddr.is_multiple_of(PAGE)
            || end.is_none_or(|end| end > USER_TOP)
        {
            return Ok(err(BAD));
        }
        let (space, end) = (space as usize, end.unwrap());
        let there: Vec<u64> = self.spaces[space]
            .pages
            .range(vaddr / PAGE..end / PAGE)
            .map(|(p, _)| *p)
            .collect();
        if there.is_empty() {
            return Ok(0);
        }
        for p in &there {
            self.spaces[space].pages.remove(p);
        }
        let ctrl_at = self.spaces[space].child.as_ref().map_or(0, |c| c.ctrl);
        // Only the part of the range that holds pages: the host walks what it is given.
        let (first, last) = (there[0] * PAGE, there[there.len() - 1] * PAGE + PAGE);
        self.host_calls(space, &Self::unmap_commands(ctrl_at, first, last))?;
        Ok(0)
    }

    pub fn clear(&mut self, space: u64) -> Res<u64> {
        if space >= MAX_SPACES as u64 {
            return Ok(err(BAD));
        }
        let space = space as usize;
        self.frames_used -= self.spaces[space].tables.frames();
        self.spaces[space].tables.clear();
        if self.spaces[space].pages.is_empty() {
            return Ok(0);
        }
        self.spaces[space].pages.clear();
        let ctrl_at = self.spaces[space].child.as_ref().map_or(0, |c| c.ctrl);
        self.host_calls(space, &Self::unmap_commands(ctrl_at, 0, sys::HOST_TOP))?;
        Ok(0)
    }

    /// History puts a world back with the wire it has now, which can be
    /// another one than before (8.2, after_put_back; T11). Call it right after `put`.
    pub fn set_wire(&mut self, wire: u32) {
        self.wire = wire;
        self.mem.bytes()[28..32].copy_from_slice(&wire.to_le_bytes());
    }

    // ----- ENTER ---------------------------------------------------------

    /// Writes why ENTER came back into the frame and gives the reason.
    fn leave(&mut self, frame: usize, reason: u64, vector: u64, error: u64, addr: u64) -> u64 {
        let bytes = self.mem.bytes();
        for (i, v) in [reason, vector, error, addr].into_iter().enumerate() {
            put64(bytes, frame + 160 + 8 * i, v);
        }
        reason
    }

    pub fn enter(&mut self, space: u64, frame: u64, until: u64) -> Res<u64> {
        let before = self.enters;
        let result = self.enter_once(space, frame, until)?;
        // Spaces are a cache: the kernel may empty any space at any time
        // (section 7). With `shake_spaces` it does so at every tenth return.
        if self.shake && self.enters != before && self.enters.is_multiple_of(10) {
            for space in 0..MAX_SPACES as u64 {
                self.clear(space)?;
            }
            self.shakes += 1;
        }
        Ok(result)
    }

    fn enter_once(&mut self, space: u64, frame: u64, until: u64) -> Res<u64> {
        if space >= MAX_SPACES as u64
            || !frame.is_multiple_of(FRAME)
            || frame
                .checked_add(FRAME)
                .is_none_or(|end| end > self.mem.len as u64)
        {
            return Ok(err(BAD));
        }
        self.enters += 1;
        let (space, f) = (space as usize, frame as usize);
        // Clean the registers first, because root can write anything there (section 7).
        let mut fx: [u8; 512] = self.mem.bytes()[f + 512..f + 1024].try_into().unwrap();
        self.cut_mxcsr(&mut fx);
        let bytes = self.mem.bytes();
        bytes[f + 512..f + 1024].copy_from_slice(&fx);
        let asked_flags = get64(bytes, f + 136);
        let flags = (asked_flags & RFLAGS_KEEP) | RFLAGS_SET;
        put64(bytes, f + 136, flags);
        let g: Vec<u64> = (0..16).map(|i| get64(bytes, f + 8 * i)).collect();
        let (rip, fs_base, gs_base) = (
            get64(bytes, f + 128),
            get64(bytes, f + 144),
            get64(bytes, f + 152),
        );
        if rip >= USER_TOP || fs_base >= USER_TOP || gs_base >= USER_TOP {
            return Ok(self.leave(f, EXC, 13, 0, 0));
        }
        // If `until` has come already: TIMEUP at once, and the program has not
        // run. The four result fields are written at every return; what does
        // not apply is 0 (section 7, ENTER).
        let now = self.now();
        if until <= now {
            return Ok(self.leave(f, TIMEUP, 0, 0, 0));
        }
        if self.spaces[space].pages.is_empty() {
            // An empty space gives a page fault with addr = rip. Error: a fetch from ring 3, page not there.
            return Ok(self.leave(f, FAULT, 14, 0x14, rip));
        }
        let longest = if self.bad.slice { u64::MAX } else { SLICE };
        let deadline = Instant::now() + Duration::from_nanos((until - now).min(longest));

        let child = self.spaces[space]
            .child
            .as_mut()
            .ok_or("a space has pages but no child")?;
        let mut r = child.blank_regs();
        (r.rax, r.rbx, r.rcx, r.rdx, r.rsi, r.rdi, r.rbp, r.rsp) =
            (g[0], g[1], g[2], g[3], g[4], g[5], g[6], g[7]);
        (r.r8, r.r9, r.r10, r.r11, r.r12, r.r13, r.r14, r.r15) =
            (g[8], g[9], g[10], g[11], g[12], g[13], g[14], g[15]);
        r.rip = rip;
        // The host checks alignment when the flag AC is set; our kernel does not (CR0.AM is off).
        const AC: u64 = 1 << 18;
        r.eflags = flags & !AC;
        r.fs_base = fs_base;
        r.gs_base = gs_base;
        child.set_regs(&r)?;
        child.set_fx(&fx)?;

        let (reason, vector, error, addr) = loop {
            let child = self.spaces[space].child.as_mut().unwrap();
            let stop = child.run(Some(deadline))?;
            r = child.regs()?;
            match stop {
                Stop::Syscall => {
                    r.rax = r.orig_rax;
                    match self.peek(space, r.rip.wrapping_sub(2), 2).as_deref() {
                        Some([0x0F, 0x05]) => break (SYSCALL, 0, 0, 0),
                        // `int 0x80` or `sysenter`: on our kernel a general protection fault.
                        Some(other) => {
                            r.rip -= 2;
                            break (EXC, 13, if other == [0xCD, 0x80] { 0x402 } else { 0 }, 0);
                        }
                        // The `syscall` of worldhost's own stub: on our kernel nothing is there.
                        None => {
                            r.rip -= 2;
                            break (FAULT, 14, 0x14, r.rip);
                        }
                    }
                }
                Stop::Signal(libc::SIGSTOP) => break (TIMEUP, 0, 0, 0),
                Stop::Signal(libc::SIGSEGV) => {
                    let (code, addr) = self.spaces[space].child.as_ref().unwrap().signal_info()?;
                    if code == SI_KERNEL {
                        if self.peek(space, r.rip, 2).as_deref() == Some(&[0x0F, 0xA2][..]) {
                            answer_cpuid(&mut r, self.bad.cpuid);
                            self.spaces[space].child.as_ref().unwrap().set_regs(&r)?;
                            continue;
                        }
                        break (EXC, 13, 0, 0);
                    }
                    // The host does not tell the error code of a page fault. What is known:
                    // a fault on a page that is there must be a write, or a fetch from a
                    // page that may not run. A fault on a page that is not there is told
                    // as a read (or a fetch, if the address is rip). See 15.4.
                    let fetch = if addr == r.rip { 0x10 } else { 0 };
                    let error = match self.spaces[space].pages.get(&(addr / PAGE)) {
                        Some((_, rights)) if rights & REFUSED != 0 => {
                            return Err(format!(
                                "a program touched the address {addr:#x}. The world kernel has mapped that page, but this host does not \
                                 allow worldhost to map so low an address (vm.mmap_min_addr). This is a limit of worldhost, not of the world."
                            ));
                        }
                        Some((_, rights)) if fetch != 0 && rights & MAP_RUN == 0 => 0x15,
                        Some(_) => 0x07,
                        None => 0x04 | fetch,
                    };
                    break (FAULT, 14, error, addr);
                }
                Stop::Signal(signal) => {
                    let code = self.spaces[space].child.as_ref().unwrap().signal_info()?.0;
                    match exception(signal, code) {
                        Some(vector) => break (EXC, vector as u64, 0, 0),
                        None => continue,
                    }
                }
                Stop::Exited(_) | Stop::Killed(_) => {
                    return Err(format!("the child of space {space} is gone: {stop:?}"));
                }
            }
        };
        let fx = self.spaces[space].child.as_ref().unwrap().fx()?;
        let bytes = self.mem.bytes();
        let g = [
            r.rax, r.rbx, r.rcx, r.rdx, r.rsi, r.rdi, r.rbp, r.rsp, r.r8, r.r9, r.r10, r.r11,
            r.r12, r.r13, r.r14, r.r15,
        ];
        for (i, v) in g.into_iter().enumerate() {
            put64(bytes, f + 8 * i, v);
        }
        put64(bytes, f + 128, r.rip);
        put64(bytes, f + 136, r.eflags | (flags & AC));
        put64(bytes, f + 144, r.fs_base);
        put64(bytes, f + 152, r.gs_base);
        bytes[f + 512..f + 1024].copy_from_slice(&fx);
        Ok(self.leave(f, reason, vector, error, addr))
    }

    // ----- the log ---------------------------------------------------------

    fn log_written(&mut self) -> Option<u64> {
        let bytes = self.mem.bytes();
        let head = &bytes[LOG_AT as usize..(LOG_AT + LOG_HEAD) as usize];
        (head[..8] == LOG_MAGIC).then(|| get64(head, 8))
    }

    /// Sets how much the world kernel logs (see worldsys/src/log.rs). The
    /// number lies in the head of the log, in world memory.
    pub fn set_log_level(&mut self, level: u32) {
        let at = (LOG_AT + 16) as usize;
        self.mem.bytes()[at..at + 4].copy_from_slice(&level.to_le_bytes());
    }

    /// The text that the world kernel has logged since the last look.
    pub fn new_log(&mut self) -> Vec<u8> {
        let Some(written) = self.log_written() else {
            return Vec::new();
        };
        if written < self.log_seen {
            self.log_seen = written; // the memory went back
        }
        let from = self.log_seen.max(written.saturating_sub(LOG_BYTES));
        let bytes = self.mem.bytes();
        let text = (from..written)
            .map(|i| bytes[(LOG_AT + LOG_HEAD + i % LOG_BYTES) as usize])
            .collect();
        self.log_seen = written;
        text
    }

    /// Ends all child processes. The host has none of them left afterwards.
    pub fn end(&mut self) {
        self.sys.kill_and_reap();
        for space in &mut self.spaces {
            if let Some(child) = space.child.as_mut() {
                child.kill_and_reap();
            }
        }
    }

    pub fn spaces_with_child(&self) -> usize {
        self.spaces.iter().filter(|s| s.child.is_some()).count()
    }
}

/// CPUID as a world sees it: eax and ecx choose, eax to edx answer.
fn answer_cpuid(regs: &mut libc::user_regs_struct, as_the_host: bool) {
    let [a, b, c, d] = sys::cpuid(regs.rax as u32, regs.rcx as u32, as_the_host);
    (regs.rax, regs.rbx, regs.rcx, regs.rdx) = (a as u64, b as u64, c as u64, d as u64);
    regs.rip += 2;
}

/// The exception vector that our kernel would report for a signal of the host.
fn exception(signal: i32, code: i32) -> Option<u32> {
    match signal {
        libc::SIGILL => Some(6),
        libc::SIGFPE => Some(if code == 1 { 0 } else { 16 }), // 1 = integer division
        libc::SIGTRAP => Some(if code == 2 || code == 4 { 1 } else { 3 }), // single step or `int3`
        libc::SIGBUS => Some(17),
        libc::SIGSEGV => Some(13),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn may_map_at_the_edges() {
        let pages = 16_384;
        assert!(may_map(pages, 0, 0, 0));
        assert!(may_map(pages, USER_TOP - 4096, pages - 1, 3));
        assert!(
            !may_map(pages, USER_TOP, 0, 0),
            "USER_TOP is the first address that cannot be used"
        );
        assert!(
            !may_map(pages, 0x1000, pages, 0),
            "page `pages` is outside the world"
        );
        assert!(!may_map(pages, 0x1000, u32::MAX, 0));
        assert!(!may_map(pages, 0x1001, 0, 0), "not the start of a page");
        assert!(
            !may_map(pages, 0x1000, 0, 4),
            "only the rights bits 1 and 2 exist"
        );
        assert!(
            !may_map(pages, 0xFFFF_8000_0000_0000, 0, 0),
            "the kernel half"
        );
    }

    #[test]
    fn unmapping_leaves_the_control_pages() {
        let c = sys::CTRL_FIRST;
        let all = World::unmap_commands(c, 0, sys::HOST_TOP);
        assert_eq!(all.len(), 2);
        assert_eq!((all[0][1], all[0][2]), (0, c));
        assert_eq!(
            (all[1][1], all[1][1] + all[1][2]),
            (c + sys::CTRL_LEN, sys::HOST_TOP)
        );
        assert_eq!(
            World::unmap_commands(c, 0x1000, 0x3000),
            vec![[sys::HOST_MUNMAP, 0x1000, 0x2000, 0, 0, 0, 0]]
        );
        assert_eq!(
            World::unmap_commands(c, c, c + sys::CTRL_LEN),
            Vec::<[u64; 7]>::new()
        );
        let over = World::unmap_commands(c, c - 0x1000, c + sys::CTRL_LEN + 0x1000);
        assert_eq!(
            (over[0][1], over[0][2], over[1][1], over[1][2]),
            (c - 0x1000, 0x1000, c + sys::CTRL_LEN, 0x1000)
        );
    }
}
