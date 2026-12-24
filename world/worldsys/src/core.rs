//! core.rs: the main loop, the threads, the world's clock, signals.
//!
//! Owner: agent C (with proc.rs, hand.rs, http.rs, calls.rs).
//!
//! CONTRACT? 14.3 names this file `core.rs`, and `core` is also the name of
//! Rust's own library. So do not import this module by its name
//! (`use crate::core;`): inside that file `core::...` would no longer mean
//! Rust's library. Write `crate::core::changed(w)`, or import the functions.
//!
//! # The loop (contract, 8.2)
//!
//! One thread, no locks. `turn` is one round:
//!
//! 1. If `WorldInfo.epoch` changed, the world was put back: `after_put_back`.
//! 2. Take the messages of the door.
//! 3. If the thread that ran last can go on and its turn is not over, it
//!    goes on. Else every waiting call runs again (if something has changed,
//!    or a time has come), and the next thread in line is chosen.
//! 4. If a thread can run: ENTER, then handle why it came back. Else WAIT.
//!
//! # The restart rule (contract, 8.2)
//!
//! A Linux call that has to wait gives `Err(WAIT)`. It must not have changed
//! anything. The loop then puts the thread's rip back onto its `syscall`
//! instruction and marks the thread as waiting. So the saved state of a
//! waiting thread is always: about to make the call. A world that is saved
//! now and continued on another day just makes the call again.
//!
//! A waiting call runs again whenever something may have changed: after every
//! Linux call of another thread that did not wait, after `changed(w)`, and
//! when its time has come. To run it again the loop does not go through the
//! kernel: the registers are those of the call, so it calls the function again.
//!
//! The small note of 8.2 ("until when it waits, and whether it was woken") is
//! `Thread.note`. `wait_until` sets it at the first run of a call and reads
//! it at every later run, so a time limit does not start again from zero.
//! The note is forgotten when the call has ended.
//!
//! # The world's clock
//!
//! `now(w)` is the world's own clock in nanoseconds. It goes on from its last
//! value after a put-back and never jumps back. All waiting times are kept on
//! it. The date (`wall`) comes from the kernel as it is.
//!
//! # What is thin here
//!
//! Signals work for one thread per process: settings, masks, handlers,
//! `rt_sigreturn`, `rt_sigsuspend`. Missing: a second stack for handlers
//! (sigaltstack), stopping and continuing a process (SIGSTOP, SIGCONT), more
//! than one signal of a kind at a time, and the choice of a thread when a
//! process has several. Threads of one process and futex are missing.

use crate::linux::nr;
use crate::linux::*;
use crate::msg::{Get, Put};
use crate::{Errno, GONE, Pid, Res, Tid, WAIT, World, calls, hand, http, mem, proc};
use abi::kinds::world as kind;
use abi::{EXC, FAULT, Frame, MSG_MAX, NO_LIMIT, SYSCALL, TIMEUP, USER_TOP};
use alloc::collections::{BTreeMap, VecDeque};
use alloc::vec;
use alloc::vec::Vec;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    /// It can run.
    Ready,
    /// Its call waits (the restart rule): rip is on the `syscall` instruction.
    Waiting,
}

/// What a waiting call remembers between its runs (contract, 8.2).
#[derive(Clone, Copy, Debug, Default)]
pub struct Note {
    /// False until the call that runs now has set it.
    pub set: bool,
    /// The world's clock at which the wait ends. All ones = no limit.
    pub until: u64,
    /// Someone has woken this call on purpose (futex).
    pub woken: bool,
    /// For the call's own use: what it has already done (vfork: the child it made).
    pub value: u64,
}

pub struct Thread {
    pub tid: Tid,
    pub pid: Pid,
    /// Where its registers lie: the byte of world memory at which its `Frame` starts.
    pub frame: u64,
    pub state: State,
    pub note: Note,
    /// Signals that are blocked: bit `n - 1` for signal `n`.
    pub mask: u64,
    /// Signals for this thread that have come and were not handled yet.
    /// (Signals for the whole process are in `proc::Proc.pending`.)
    pub pending: u64,
    /// While the thread waits in rt_sigsuspend: the mask to go back to.
    pub suspended: Option<u64>,
    /// set_tid_address and set_robust_list: kept for the end of the thread.
    pub clear_tid: u64,
    pub robust_list: u64,
    /// Which table of each kind it uses (14.3). Copied from its maker.
    pub tables: crate::Tables,
}

pub struct Core {
    threads: BTreeMap<Tid, Thread>,
    /// The thread that ran last; the next one in line runs next.
    last_run: Tid,
    /// World pages that hold frames, and the frames in them that are free.
    frame_pages: Vec<u32>,
    free_frames: Vec<u64>,
    /// The world's clock = the kernel's clock + this.
    clock_add: i64,
    /// The last value the world's clock showed.
    clock_last: u64,
    /// `WorldInfo.epoch` as it was when the loop last looked.
    seen_epoch: u64,
    /// Counts changes. Waiting calls run again when it has moved.
    changes: u64,
    retried_at: u64,
    /// Messages for the door that found no room on the wire yet.
    outbox: VecDeque<Vec<u8>>,
    /// Room for one message from the door.
    inbox: Vec<u8>,
    /// The door has answered our HELLO with PLACES since the last put-back.
    pub door_ready: bool,
    hello_id: u32,
    next_id: u32,
    /// Rounds of the loop until it looks at the wire and at the clock again.
    /// A kernel call for each, in every round, would cost more than the Linux
    /// call that the round is for. 0 = look now.
    look_in: u32,
    /// Messages that could not be used, for the log.
    pub dropped: u32,
    /// The places of the door: (number, name, host).
    pub places: Vec<(u8, Vec<u8>, Vec<u8>)>,
}

impl Default for Core {
    fn default() -> Core {
        Core::new()
    }
}

impl Core {
    pub fn new() -> Core {
        Core {
            threads: BTreeMap::new(),
            last_run: 0,
            frame_pages: Vec::new(),
            free_frames: Vec::new(),
            clock_add: 0,
            clock_last: 0,
            // No epoch has this value, so the first round always says HELLO.
            seen_epoch: u64::MAX,
            changes: 0,
            retried_at: 0,
            outbox: VecDeque::new(),
            inbox: Vec::new(),
            door_ready: false,
            hello_id: 0,
            next_id: 1,
            look_in: 0,
            dropped: 0,
            places: Vec::new(),
        }
    }

    pub fn thread(&self, t: Tid) -> Option<&Thread> {
        self.threads.get(&t)
    }

    pub fn thread_mut(&mut self, t: Tid) -> Option<&mut Thread> {
        self.threads.get_mut(&t)
    }

    /// All threads.
    pub fn tids(&self) -> Vec<Tid> {
        self.threads.keys().copied().collect()
    }
}

// ---------------------------------------------------------------------------
// Threads and their registers
// ---------------------------------------------------------------------------

/// The registers of a thread. Panics if there is no such thread: ask `w.core.thread(t)` first if unsure.
pub fn frame(w: &mut World, t: Tid) -> &mut Frame {
    let at = w.core.threads[&t].frame;
    // SAFETY: frames lie in pages that `new_frame` took from the page
    // allocator, at multiples of 1,024. One thread, one borrow of `w`.
    unsafe { &mut *(w.base.add(at as usize) as *mut Frame) }
}

fn new_frame(w: &mut World) -> Result<u64, Errno> {
    if w.core.free_frames.is_empty() {
        let page = w.mem.pages.alloc().ok_or(ENOMEM)?;
        w.core.frame_pages.push(page);
        w.core
            .free_frames
            .extend((0..4).map(|i| page as u64 * 4096 + i * 1024));
    }
    Ok(w.core.free_frames.pop().unwrap())
}

/// Registers of a program that starts: everything zero but these.
fn fresh(f: &mut Frame, rip: u64, rsp: u64) {
    // SAFETY: a Frame is plain numbers; all zero is a valid one.
    *f = unsafe { core::mem::zeroed() };
    f.rip = rip;
    f.gpr[7] = rsp;
    f.rflags = abi::RFLAGS_SET;
    f.fx[0..2].copy_from_slice(&abi::FCW_START.to_le_bytes());
    f.fx[24..28].copy_from_slice(&abi::MXCSR_START.to_le_bytes());
}

/// Makes a thread of process `pid` with the number `tid`.
///
/// - `like` = None: a program starts at `rip` with the stack pointer `rsp`.
/// - `like` = Some(t): fork or clone. The new thread gets the registers of
///   thread `t` as they are after its call, with 0 as the result of the call,
///   and `rsp` as its stack pointer if that is not 0.
pub fn new_thread(
    w: &mut World,
    pid: Pid,
    tid: Tid,
    like: Option<Tid>,
    rip: u64,
    rsp: u64,
) -> Result<Tid, Errno> {
    let at = new_frame(w)?;
    let mut mask = 0;
    // SAFETY: as in `frame`.
    let f = unsafe { &mut *(w.base.add(at as usize) as *mut Frame) };
    match like {
        Some(t) => {
            let from = w.core.threads[&t].frame;
            // SAFETY: two different frames inside world memory, 1,024 bytes each.
            unsafe {
                core::ptr::copy_nonoverlapping(
                    w.base.add(from as usize),
                    w.base.add(at as usize),
                    1024,
                )
            };
            f.gpr[0] = 0;
            if rsp != 0 {
                f.gpr[7] = rsp;
            }
            mask = w.core.threads[&t].mask;
        }
        None => fresh(f, rip, rsp),
    }
    // A new thread or process copies the handles of its maker (14.3).
    let tables = like
        .and_then(|maker| w.core.thread(maker))
        .map_or(crate::Tables::default(), |maker| maker.tables);
    let thread = Thread {
        tid,
        pid,
        frame: at,
        state: State::Ready,
        note: Note::default(),
        mask,
        pending: 0,
        suspended: None,
        clear_tid: 0,
        robust_list: 0,
        tables,
    };
    w.core.threads.insert(tid, thread);
    if let Some(proc) = w.procs.get_mut(pid) {
        proc.threads.push(tid);
    }
    Ok(tid)
}

/// Takes a thread away. Its process is not told: proc.rs calls this.
pub fn end_thread(w: &mut World, t: Tid) {
    if let Some(thread) = w.core.threads.remove(&t) {
        w.core.free_frames.push(thread.frame);
    }
}

/// execve: the thread starts a new program.
pub fn restart_thread(w: &mut World, t: Tid, rip: u64, rsp: u64) {
    fresh(frame(w, t), rip, rsp);
    if let Some(thread) = w.core.thread_mut(t) {
        thread.state = State::Ready;
        thread.note = Note::default();
        thread.clear_tid = 0;
        thread.robust_list = 0;
    }
}

// ---------------------------------------------------------------------------
// Signals
// ---------------------------------------------------------------------------
//
// A signal is first only noted: for a process in `Proc.pending` (kill), for
// one thread in `Thread.pending`. The loop acts on it when the thread is about
// to run, or while its call waits: `take_signal`. What happens then is the
// process's choice (`Proc.actions`): nothing, the end of the process, or a
// handler. For a handler the loop builds what Linux builds on the program's
// stack (the saved registers, the signal's facts), and points the thread at
// the handler. The handler returns through rt_sigreturn, which puts the
// saved registers back.
//
// A handler that comes while a call waits ends that call with EINTR, or, if
// the program asked for SA_RESTART, lets it run again after the handler.

/// Notes a signal for one thread.
pub fn pend(w: &mut World, t: Tid, signal: u32) {
    if let Some(thread) = w.core.thread_mut(t).filter(|_| (1..=64).contains(&signal)) {
        thread.pending |= 1 << (signal - 1);
    }
    changed(w);
}

/// SIGKILL and SIGSTOP cannot be blocked.
const ALWAYS_OPEN: u64 = 1 << (SIGKILL - 1) | 1 << (SIGSTOP - 1);

/// The signals that thread `t` can take now.
fn open_signals(w: &World, t: Tid) -> u64 {
    let Some(thread) = w.core.thread(t) else {
        return 0;
    };
    let for_all = w.procs.get(thread.pid).map_or(0, |p| p.pending);
    (thread.pending | for_all) & !thread.mask
}

/// Calls that end with EINTR when a handler comes, even with SA_RESTART.
fn never_runs_again(number: u64) -> bool {
    [
        nr("clock_nanosleep"),
        nr("poll"),
        nr("epoll_pwait"),
        nr("rt_sigsuspend"),
    ]
    .contains(&number)
}

/// Acts on one signal that thread `t` can take. False if there was none.
/// Afterwards the thread, and its whole process, may be gone.
fn take_signal(w: &mut World, t: Tid) -> bool {
    let open = open_signals(w, t);
    if open == 0 {
        return false;
    }
    let signal = open.trailing_zeros() + 1;
    let bit = 1u64 << (signal - 1);
    let pid = w.pid_of(t);
    // A parent that waits for its vfork child shares its memory with the child
    // and must not run, also not a handler. Its signals wait with it.
    let in_vfork = w
        .core
        .thread(t)
        .is_some_and(|thread| thread.state == State::Waiting && thread.note.value != 0);
    if in_vfork && [nr("clone"), nr("vfork")].contains(&frame(w, t).gpr[0]) {
        return false;
    }
    let Some(proc) = w.procs.get_mut(pid) else {
        return false;
    };
    proc.pending &= !bit;
    let action = proc.actions[signal as usize];
    let thread = w.core.threads.get_mut(&t).unwrap();
    thread.pending &= !bit;
    if action.handler == SIG_IGN || (action.handler == SIG_DFL && !proc::ends_by_default(signal)) {
        return true; // nothing happens
    }
    if action.handler == SIG_DFL {
        proc::end_process(w, pid, signal as i32);
        return true;
    }
    if thread.state == State::Waiting {
        // The call that waits is over, or it runs again after the handler.
        thread.state = State::Ready;
        thread.note = Note::default();
        let f = frame(w, t);
        if action.flags & SA_RESTART == 0 || never_runs_again(f.gpr[0]) {
            f.gpr[0] = -(EINTR as i64) as u64;
            f.rip += 2;
        }
    }
    run_handler(w, t, signal, &action, 0, 0);
    true
}

// Where things lie in what Linux puts on the stack for a handler (x86-64).
const SIG_FRAME: usize = 440; // return address 8, context 304, facts 128
const SIG_CONTEXT: usize = 8;
const SIG_REGS: usize = SIG_CONTEXT + 40;
const SIG_MASK: usize = SIG_CONTEXT + 296;
const SIG_FACTS: usize = SIG_CONTEXT + 304;
/// The order of the registers in the saved context, as indexes into `Frame.gpr`:
/// r8 to r15, rdi, rsi, rbp, rbx, rdx, rax, rcx, rsp.
const SIG_ORDER: [usize; 16] = [8, 9, 10, 11, 12, 13, 14, 15, 5, 4, 6, 1, 3, 0, 2, 7];

/// Points thread `t` at its handler for `signal`. `code` and `addr` are the
/// facts of a fault (0 for a signal that someone sent).
fn run_handler(w: &mut World, t: Tid, signal: u32, action: &SigAction, code: i32, addr: u64) {
    let pid = w.pid_of(t);
    let Ok(space) = w.space_of(t) else { return };
    let thread = w.core.threads.get_mut(&t).unwrap();
    // The mask to go back to: the one from before rt_sigsuspend, if the thread was in it.
    let old_mask = thread.suspended.take().unwrap_or(thread.mask);
    let f = frame(w, t);
    // Below the program's stack pointer, leaving the 128 bytes that a function may use there.
    let fx_at = (f.gpr[7].wrapping_sub(128 + 512)) & !63;
    let at = (fx_at.wrapping_sub(SIG_FRAME as u64) & !15).wrapping_sub(8);
    let mut b = [0u8; SIG_FRAME];
    let mut put = |at: usize, v: u64| b[at..at + 8].copy_from_slice(&v.to_le_bytes());
    put(0, action.restorer);
    put(SIG_CONTEXT + 24, 2); // no other stack for signals
    for (i, reg) in SIG_ORDER.into_iter().enumerate() {
        put(SIG_REGS + 8 * i, f.gpr[reg]);
    }
    put(SIG_REGS + 128, f.rip);
    put(SIG_REGS + 136, f.rflags);
    put(SIG_REGS + 144, 0x002B_0000_0000_0033); // cs, gs, fs, ss
    put(SIG_REGS + 168, old_mask);
    put(SIG_REGS + 176, addr);
    put(SIG_REGS + 184, fx_at);
    put(SIG_MASK, old_mask);
    put(SIG_FACTS, signal as u64); // si_signo, si_errno
    put(SIG_FACTS + 8, code as u32 as u64); // si_code
    put(SIG_FACTS + 16, if code != 0 { addr } else { pid as u64 }); // si_addr, or si_pid and si_uid
    let fx = f.fx;
    let written = mem::put(w, space, fx_at, &fx).and_then(|()| mem::put(w, space, at, &b));
    if written.is_err() || action.restorer == 0 {
        // No room for it on the stack, or no way back: the program cannot handle this signal.
        crate::log!("core: process {pid} cannot run its handler for signal {signal}; it ends");
        proc::end_process(w, pid, SIGSEGV as i32);
        return;
    }
    let f = frame(w, t);
    f.rip = action.handler;
    f.gpr[7] = at;
    f.gpr[5] = signal as u64; // rdi
    f.gpr[4] = at + SIG_FACTS as u64; // rsi
    f.gpr[3] = at + SIG_CONTEXT as u64; // rdx
    f.gpr[0] = 0;
    f.rflags &= !0x500; // no single step, direction forward
    let thread = w.core.threads.get_mut(&t).unwrap();
    let own = if action.flags & SA_NODEFER != 0 {
        0
    } else {
        1 << (signal - 1)
    };
    thread.mask = (old_mask | action.mask | own) & !ALWAYS_OPEN;
    if action.flags & SA_RESETHAND != 0
        && let Some(proc) = w.procs.get_mut(pid)
    {
        proc.actions[signal as usize] = SigAction::default();
    }
}

/// rt_sigreturn: the end of a handler. Puts back the registers and the mask
/// that `run_handler` saved on the program's stack.
pub fn sys_rt_sigreturn(w: &mut World, t: Tid, _a: &[u64; 6]) -> Res {
    let space = w.space_of(t)?;
    // The handler has returned into the restorer, which took the return address off the stack.
    let at = frame(w, t).gpr[7];
    let mut b = [0u8; 304];
    let mut fx = [0u8; 512];
    let get = |b: &[u8], at: usize| u64::from_le_bytes(b[at..at + 8].try_into().unwrap());
    let read = mem::get(w, space, at, &mut b).and_then(|()| match get(&b, 40 + 184) {
        0 => Ok(false),
        fx_at => mem::get(w, space, fx_at, &mut fx).map(|()| true),
    });
    let Ok(has_fx) = read else {
        proc::end_process(w, w.pid_of(t), SIGSEGV as i32);
        return Err(GONE);
    };
    let f = frame(w, t);
    for (i, reg) in SIG_ORDER.into_iter().enumerate() {
        f.gpr[reg] = get(&b, 40 + 8 * i);
    }
    f.rip = get(&b, 40 + 128);
    f.rflags = get(&b, 40 + 136);
    if has_fx {
        f.fx = fx;
    }
    w.core.threads.get_mut(&t).unwrap().mask = get(&b, 296) & !ALWAYS_OPEN;
    Err(GONE) // every register has its value; there is no result to write
}

/// rt_sigsuspend: waits for a signal with another mask. It ends with EINTR
/// after a handler has run; `take_signal` does that, and gives the old mask back.
pub fn sys_rt_sigsuspend(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    if a[1] != 8 {
        return Err(EINVAL);
    }
    let space = w.space_of(t)?;
    if w.core.thread(t).ok_or(ESRCH)?.suspended.is_none() {
        let mask: u64 = mem::read(w, space, a[0])?;
        let thread = w.core.thread_mut(t).ok_or(ESRCH)?;
        thread.suspended = Some(thread.mask);
        thread.mask = mask & !ALWAYS_OPEN;
    }
    Err(WAIT)
}

// ---------------------------------------------------------------------------
// The clock and waiting
// ---------------------------------------------------------------------------

/// Something has changed that a waiting call may be waiting for. Every waiting call runs once more.
pub fn changed(w: &mut World) {
    w.core.changes += 1;
}

/// The world's own clock, in nanoseconds. It never jumps back.
pub fn now(w: &mut World) -> u64 {
    let (kernel, _) = w.k.time();
    let shown = (kernel as i64)
        .saturating_add(w.core.clock_add)
        .max(w.core.clock_last as i64) as u64;
    w.core.clock_last = shown;
    shown
}

/// The date: nanoseconds since 1970, as the kernel tells it.
pub fn wall(w: &mut World) -> u64 {
    let (kernel, add) = w.k.time();
    kernel.wrapping_add(add)
}

/// The kernel's clock at which the world's clock will show `time`.
fn kernel_time(w: &World, time: u64) -> u64 {
    if time == NO_LIMIT {
        NO_LIMIT
    } else {
        (time as i64).saturating_sub(w.core.clock_add).max(0) as u64
    }
}

/// For a call that waits with a time limit. At the first run of the call it
/// notes the end of the wait: now + `ns` (None = no limit). At every later
/// run it gives the noted time back, whatever `ns` says. So the limit does
/// not start again when the call runs again.
pub fn wait_until(w: &mut World, t: Tid, ns: Option<u64>) -> u64 {
    if let Some(note) = w
        .core
        .thread(t)
        .map(|thread| thread.note)
        .filter(|note| note.set)
    {
        return note.until;
    }
    let until = match ns {
        Some(ns) => now(w).saturating_add(ns).min(NO_LIMIT - 1),
        None => NO_LIMIT,
    };
    if let Some(thread) = w.core.thread_mut(t) {
        thread.note = Note {
            set: true,
            until,
            woken: false,
            value: 0,
        };
    }
    w.core.look_in = 0;
    until
}

/// The nearest time at which a waiting call or the hand wants to go on.
fn next_time(w: &World) -> Option<u64> {
    let calls = w
        .core
        .threads
        .values()
        .filter(|t| t.state == State::Waiting && t.note.set && t.note.until != NO_LIMIT)
        .map(|t| t.note.until);
    calls.chain(hand::next_time(w)).min()
}

// ---------------------------------------------------------------------------
// The door
// ---------------------------------------------------------------------------

/// Sends a message to the door. If the wire is full, it goes later, in order.
pub fn send(w: &mut World, m: Vec<u8>) {
    if w.core.outbox.is_empty() && w.k.send(&m) == 0 {
        return;
    }
    w.core.outbox.push_back(m);
}

/// A number for a new question to the door (HELLO, ASK).
pub fn new_id(w: &mut World) -> u32 {
    w.core.next_id = w.core.next_id.wrapping_add(1).max(1);
    w.core.next_id
}

fn flush(w: &mut World) {
    while let Some(m) = w.core.outbox.front() {
        if w.k.send(m) != 0 {
            break;
        }
        w.core.outbox.pop_front();
    }
}

fn take_messages(w: &mut World) {
    // One buffer for all messages, kept between the rounds.
    let mut buffer = core::mem::take(&mut w.core.inbox);
    buffer.resize(MSG_MAX, 0);
    loop {
        let len = w.k.recv(&mut buffer);
        if len < 0 {
            break;
        }
        message(w, &buffer[..len as usize]);
        changed(w);
    }
    w.core.inbox = buffer;
}

fn message(w: &mut World, m: &[u8]) {
    let Some((what, id, mut get)) = Get::open(m) else {
        w.core.dropped += 1;
        return;
    };
    if !w.core.door_ready {
        // After a put-back everything is dropped until the PLACES that answers our HELLO:
        // older messages belong to another time (8.2).
        if what != kind::PLACES || id != w.core.hello_id {
            w.core.dropped += 1;
            return;
        }
    }
    let used = match what {
        kind::PLACES => (|| {
            let mut places = Vec::new();
            for _ in 0..get.u16()? {
                places.push((get.u8()?, get.str(256)?.to_vec(), get.str(256)?.to_vec()));
            }
            get.end()?;
            w.core.places = places;
            w.core.door_ready = true;
            http::places(w);
            Some(())
        })(),
        kind::CALL => hand::call(w, id, get),
        kind::PART | kind::END => http::message(w, what, id, get),
        _ => None,
    };
    if used.is_none() {
        w.core.dropped += 1;
        crate::log!("core: dropped a message of kind {what:#06x}");
    }
}

/// While threads run, the loop looks at the wire and at the clock in every
/// 32nd round, and whenever ENTER says TIMEUP or WAIT comes back. So a message
/// or the end of a wait is noticed after 10 ms at the latest. The same count
/// is the turn of a thread: after 32 rounds the next thread that can run gets
/// the processor.
const LOOK_EVERY: u32 = 32;

/// The world was put back, or it starts for the first time (8.2).
///
/// 8.2 says first: read `WorldInfo` again (`wire`, `pages`, `name`) and keep
/// no value from before. The wire is read from page 0 at every use (see
/// `bare::Real` and the WAIT of the loop), and the name is not used.
/// CONTRACT? `pages` is still the number from the first start (`World.pages`):
/// the page allocator and the heap were laid out for it, and they came back
/// with the memory. What shall a world kernel do if a put-back gives it
/// another number of pages? Here nothing; the case cannot happen in version 1.
fn after_put_back(w: &mut World) {
    w.core.seen_epoch = w.info().epoch;
    w.core.look_in = 0;
    // The clock goes on from its last value, on whatever day this is.
    let (kernel, _) = w.k.time();
    w.core.clock_add = w.core.clock_last as i64 - kernel as i64;
    // Every space of the kernel is empty now.
    mem::after_put_back(w);
    // What was on its way to the door, or from it, belongs to another time.
    w.core.outbox.clear();
    w.core.door_ready = false;
    let mut steps = hand::after_put_back(w);
    http::after_put_back(w);
    steps.sort_unstable();
    let id = new_id(w);
    w.core.hello_id = id;
    let mut hello = Put::new(kind::HELLO, id).u16(steps.len() as u16);
    for step in &steps {
        hello = hello.u32(*step);
    }
    send(w, hello.done());
    let (epoch, moment) = (w.info().epoch, w.info().moment);
    crate::log!(
        "core: epoch {epoch}, moment {moment}: said HELLO with {} running steps",
        steps.len()
    );
    changed(w);
}

// ---------------------------------------------------------------------------
// The loop
// ---------------------------------------------------------------------------

/// The main loop of the world kernel. It never ends.
pub fn run(w: &mut World) -> ! {
    loop {
        turn(w);
    }
}

/// One round of the loop.
pub fn turn(w: &mut World) {
    if w.info().epoch != w.core.seen_epoch {
        after_put_back(w);
    }
    let look = w.core.look_in == 0;
    if look {
        w.core.look_in = LOOK_EVERY;
        take_messages(w);
        flush(w);
        if let Some(time) = next_time(w) {
            let now = now(w);
            hand::tick(w, now);
            if now >= time {
                changed(w);
            }
        }
    } else {
        w.core.look_in -= 1;
    }
    // The thread that ran last goes on while it can, as on Linux, where a
    // thread keeps the processor until it waits or its time is up. Only when
    // it is another thread's turn do the waiting calls run again. So what a
    // thread does to others (it fills a pipe, it sends a signal) reaches them
    // when it stops running, not in the middle of its next lines.
    let stay = !look
        && w.core
            .thread(w.core.last_run)
            .is_some_and(|thread| thread.state == State::Ready);
    if !stay {
        // Run the waiting calls again until nothing changes any more.
        while w.core.changes != w.core.retried_at {
            w.core.retried_at = w.core.changes;
            for t in w.core.tids() {
                let waits = |w: &World| {
                    w.core
                        .thread(t)
                        .is_some_and(|thread| thread.state == State::Waiting)
                };
                if waits(w) {
                    call_again(w, t);
                }
                // A call that still waits gives way to a signal.
                while waits(w) && take_signal(w, t) {}
            }
        }
    }
    let until = kernel_time(w, next_time(w).unwrap_or(NO_LIMIT));
    let next = if stay { Some(w.core.last_run) } else { pick(w) };
    match next {
        Some(t) => {
            // Signals come first. A handler changes where the thread goes on; the default may end it.
            let mut took = false;
            while take_signal(w, t) {
                took = true;
            }
            if took
                && !w
                    .core
                    .thread(t)
                    .is_some_and(|thread| thread.state == State::Ready)
            {
                return;
            }
            let Ok(space) = w.space_of(t) else {
                crate::log!("core: thread {t} has no process; it ends");
                end_thread(w, t);
                return;
            };
            let at = w.core.threads[&t].frame;
            // One ENTER never lasts longer than 10 ms, whatever `until` says (section 7).
            let reason = w.k.enter(space, at, until);
            if reason == TIMEUP as i64 {
                w.core.look_in = 0; // time has passed: look around (section 7)
            }
            handle(w, t, reason);
        }
        None => {
            let wire = w.info().wire;
            let mut mask = abi::msg(wire);
            if !w.core.outbox.is_empty() {
                mask |= abi::room(wire);
            }
            w.k.wait(mask, until);
            w.core.look_in = 0;
        }
    }
}

/// The next thread that can run, in turn.
fn pick(w: &mut World) -> Option<Tid> {
    let ready = |t: &&Thread| t.state == State::Ready;
    let after = w
        .core
        .threads
        .range(w.core.last_run + 1..)
        .map(|(_, t)| t)
        .find(ready);
    let t = after.or_else(|| w.core.threads.values().find(ready))?.tid;
    w.core.last_run = t;
    Some(t)
}

fn handle(w: &mut World, t: Tid, reason: i64) {
    match reason as u64 {
        SYSCALL => linux_call(w, t),
        TIMEUP => {}
        FAULT => {
            let f = frame(w, t);
            let (addr, error, rip) = (f.addr, f.error, f.rip);
            let Ok(space) = w.space_of(t) else { return };
            // The error code of a page fault: bit 1 = it was a write, bit 4 = it was a fetch.
            if let Err(signal) = mem::fault(w, space, addr, error & 2 != 0, error & 0x10 != 0) {
                fatal(w, t, signal, addr, rip);
            }
        }
        EXC => {
            let f = frame(w, t);
            let (vector, rip) = (f.vector, f.rip);
            let signal = match vector {
                0 | 16 | 19 => SIGFPE,
                1 | 3 => SIGTRAP,
                6 => SIGILL,
                17 => SIGBUS,
                _ => SIGSEGV,
            };
            fatal(w, t, signal, 0, rip);
        }
        // An error of ENTER itself: this thread cannot run.
        _ if reason < 0 => {
            crate::log!("core: ENTER for thread {t} gave {reason}; its process ends");
            proc::end_process(w, w.pid_of(t), SIGKILL as i32);
        }
        // A reason of a later version: like TIMEUP (section 7, ENTER). Look around and enter again.
        _ => w.core.look_in = 0,
    }
}

/// A fault of the program itself: its handler runs at once, if it has one
/// and has not blocked the signal. Else the process ends.
fn fatal(w: &mut World, t: Tid, signal: u32, addr: u64, rip: u64) {
    let pid = w.pid_of(t);
    let action = w
        .procs
        .get(pid)
        .map(|p| p.actions[signal as usize])
        .unwrap_or_default();
    let blocked = w
        .core
        .thread(t)
        .is_none_or(|thread| thread.mask & (1 << (signal - 1)) != 0);
    if action.handler > SIG_IGN && !blocked {
        run_handler(w, t, signal, &action, 1, addr);
        return;
    }
    crate::log!("core: process {pid} ends by signal {signal}: address {addr:#x}, rip {rip:#x}");
    proc::end_process(w, pid, signal as i32);
}

/// The thread came back from ENTER at a `syscall` instruction.
fn linux_call(w: &mut World, t: Tid) {
    let result = calls::call(w, t);
    if w.core.thread(t).is_none() {
        changed(w);
        return; // it ended inside the call
    }
    match result {
        Err(WAIT) => {
            // The restart rule: back onto the instruction, and sleep.
            frame(w, t).rip -= 2;
            w.core.threads.get_mut(&t).unwrap().state = State::Waiting;
            return;
        }
        Err(GONE) => {}
        Ok(value) => frame(w, t).gpr[0] = value as u64,
        Err(e) => frame(w, t).gpr[0] = -(e as i64) as u64,
    }
    let thread = w.core.threads.get_mut(&t).unwrap();
    thread.state = State::Ready;
    thread.note = Note::default();
    // A call that has ended may have changed what others wait for.
    changed(w);
}

/// Runs the call of a waiting thread again, without going through the
/// kernel: its registers are those from before the `syscall` instruction.
fn call_again(w: &mut World, t: Tid) {
    frame(w, t).rip += 2;
    linux_call(w, t);
}

// ---------------------------------------------------------------------------
// The Linux calls of this file
// ---------------------------------------------------------------------------

pub fn sys_arch_prctl(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    let space = w.space_of(t)?;
    match a[0] {
        ARCH_SET_FS | ARCH_SET_GS if a[1] >= USER_TOP => Err(EPERM),
        ARCH_SET_FS => {
            frame(w, t).fs_base = a[1];
            Ok(0)
        }
        ARCH_SET_GS => {
            frame(w, t).gs_base = a[1];
            Ok(0)
        }
        ARCH_GET_FS => {
            let value = frame(w, t).fs_base;
            mem::write(w, space, a[1], &value).map(|()| 0)
        }
        ARCH_GET_GS => {
            let value = frame(w, t).gs_base;
            mem::write(w, space, a[1], &value).map(|()| 0)
        }
        _ => Err(EINVAL),
    }
}

pub fn sys_rt_sigaction(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    let (signal, new, old) = (a[0] as usize, a[1], a[2]);
    if signal == 0 || signal > 64 || a[3] != 8 {
        return Err(EINVAL);
    }
    let pid = w.pid_of(t);
    let space = w.space_of(t)?;
    let before = w.procs.get(pid).ok_or(ESRCH)?.actions[signal];
    if new != 0 {
        if signal == SIGKILL as usize || signal == SIGSTOP as usize {
            return Err(EINVAL);
        }
        let action: SigAction = mem::read(w, space, new)?;
        w.procs.get_mut(pid).ok_or(ESRCH)?.actions[signal] = action;
    }
    if old != 0 {
        mem::write(w, space, old, &before)?;
    }
    Ok(0)
}

pub fn sys_rt_sigprocmask(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    let (how, new, old) = (a[0] as u32, a[1], a[2]);
    if a[3] != 8 {
        return Err(EINVAL);
    }
    let space = w.space_of(t)?;
    let before = w.core.thread(t).ok_or(ESRCH)?.mask;
    if new != 0 {
        let set: u64 = mem::read(w, space, new)?;
        let can = !ALWAYS_OPEN;
        let mask = match how {
            SIG_BLOCK => before | set,
            SIG_UNBLOCK => before & !set,
            SIG_SETMASK => set,
            _ => return Err(EINVAL),
        };
        w.core.thread_mut(t).ok_or(ESRCH)?.mask = mask & can;
    }
    if old != 0 {
        mem::write(w, space, old, &before)?;
    }
    Ok(0)
}

fn timespec(ns: u64) -> Timespec {
    Timespec {
        sec: (ns / 1_000_000_000) as i64,
        nsec: (ns % 1_000_000_000) as i64,
    }
}

/// What a clock of Linux shows: the date for CLOCK_REALTIME (and its coarse
/// form), the world's own clock for all others.
fn clock(w: &mut World, which: u32) -> u64 {
    match which {
        CLOCK_REALTIME | 5 => wall(w),
        _ => now(w),
    }
}

pub fn sys_clock_gettime(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    if a[0] > 11 {
        return Err(EINVAL);
    }
    let time = timespec(clock(w, a[0] as u32));
    let space = w.space_of(t)?;
    mem::write(w, space, a[1], &time).map(|()| 0)
}

pub fn sys_clock_getres(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    if a[1] != 0 {
        let space = w.space_of(t)?;
        mem::write(w, space, a[1], &Timespec { sec: 0, nsec: 1 })?;
    }
    Ok(0)
}

pub fn sys_gettimeofday(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    if a[0] != 0 {
        let ns = wall(w);
        let time = Timeval {
            sec: (ns / 1_000_000_000) as i64,
            usec: (ns % 1_000_000_000 / 1000) as i64,
        };
        let space = w.space_of(t)?;
        mem::write(w, space, a[0], &time)?;
    }
    Ok(0)
}

pub fn sys_time(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    let seconds = (wall(w) / 1_000_000_000) as i64;
    if a[0] != 0 {
        let space = w.space_of(t)?;
        mem::write(w, space, a[0], &seconds)?;
    }
    Ok(seconds)
}

/// clock_nanosleep: sleeps for a time, or until a time of a clock. It follows
/// the restart rule: the end of the sleep is noted at the first run.
pub fn sys_clock_nanosleep(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    let (which, flags, request) = (a[0] as u32, a[1] as u32, a[2]);
    let space = w.space_of(t)?;
    let asked: Timespec = mem::read(w, space, request)?;
    if asked.sec < 0 || !(0..1_000_000_000).contains(&asked.nsec) {
        return Err(EINVAL);
    }
    let asked = (asked.sec as u64)
        .saturating_mul(1_000_000_000)
        .saturating_add(asked.nsec as u64);
    let set = w.core.thread(t).is_some_and(|thread| thread.note.set);
    let ns = if set {
        0 // not used: the note has the end
    } else if flags & TIMER_ABSTIME != 0 {
        asked.saturating_sub(clock(w, which))
    } else {
        asked
    };
    let until = wait_until(w, t, Some(ns));
    if now(w) >= until { Ok(0) } else { Err(WAIT) }
}

pub fn sys_getrandom(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    // One call gives at most 64 KB, as much as programs ask for at once.
    let len = (a[1] as usize).min(65_536);
    let mut bytes = vec![0u8; len];
    w.k.random(&mut bytes);
    let space = w.space_of(t)?;
    mem::put(w, space, a[0], &bytes)?;
    Ok(len as i64)
}

// Calls of this file that are not written yet.
crate::not_yet!(sys_pause, sys_sched_yield, sys_sigaltstack);
