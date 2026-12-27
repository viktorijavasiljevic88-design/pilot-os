//! core.rs: the main loop, the threads, the world's clock, signals.
//!
//! Owner: agent C (with proc.rs, hand.rs, http.rs, calls.rs).
//!
//! The contract (14.3) names this file `core.rs`, and `core` is also the name of
//! Rust's own library. So do not import this module by its name
//! (`use crate::core;`): inside that file `core::...` would no longer mean
//! Rust's library. Write `crate::core::changed(w)`, or import the functions.
//!
//! # The loop (contract, 8.2)
//!
//! One thread of control, no locks. `turn` is one round:
//!
//! 1. If `WorldInfo.epoch` changed, the world was put back: `after_put_back`.
//! 2. Take the messages of the door; wake what waits for a time that has come.
//! 3. If the thread that ran last can go on and its turn is not over, it
//!    goes on. Else every waiting call runs again (if something has changed,
//!    or a time has come), and the next thread in line is chosen.
//! 4. If a thread can run: its signals are taken, then ENTER, then the reason
//!    why it came back is handled. Else WAIT, for a message from the door or
//!    until the nearest time that something waits for.
//!
//! The loop asks the kernel for messages and for the time only in every 32nd
//! round, and whenever ENTER says TIMEUP or WAIT comes back (8.2). A kernel call
//! for each, in every round, would cost more than the Linux call that the
//! round is for. Nothing is lost by it: ENTER gets the nearest waiting time
//! as its `until`, so the kernel itself says when a time has come, and a
//! message from the door waits 10 ms at most.
//!
//! **Fair turns.** A thread keeps the processor until its call waits, until
//! ENTER says TIMEUP (10 ms at most), or until 32 rounds are over. Then the
//! next thread that can run gets its turn, in the order of their numbers. So a
//! busy loop cannot starve the shell: every other thread runs after 10 ms.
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
//! `futex` marks a waiter as woken there, so a wake is not lost. The note is
//! forgotten when the call has ended. The broken build `bad_note` forgets it
//! at every run; two tests of tests/loop.rs then fail.
//!
//! # Signals
//!
//! A signal is first only noted: for a process in `Proc.pending` (kill), for
//! one thread in `Thread.pending` (tgkill, a broken pipe). What it carries
//! (`Info`) is kept next to it. The loop acts on it when a thread that may
//! take it is about to run, or while its call waits: `take_signal`. What
//! happens then is the process's choice (`Proc.actions`): nothing, the end or
//! the stop of the process, or a handler. Three signals act when they are
//! sent, because nothing can hold them back: SIGKILL ends the process,
//! SIGSTOP stops it, SIGCONT lets it go on.
//!
//! For a handler the loop builds Linux's frame on the program's stack, or on
//! the second stack that the program named with `sigaltstack` (8.5): the
//! return address, the saved registers, the signal's details, and the
//! 512-byte floating-point image. The handler returns through
//! `rt_sigreturn`, which loads every register from the frame as the handler
//! left it.
//!
//! A handler that comes while a call waits ends that call with EINTR. If the
//! program asked for SA_RESTART, the call runs again after the handler; calls
//! that wait for a time or for a signal (sleep, poll, pause, a futex with a
//! time limit) end with EINTR all the same, as on Linux.
//!
//! A fault of the program itself (a bad address, an instruction that is not
//! allowed) becomes a signal with the address and the reason in its details.
//!
//! # The world's clock
//!
//! `now(w)` is the world's own clock in nanoseconds. It goes on from its last
//! value after a put-back and never jumps back. All waiting times are kept on
//! it. The date (`wall`) comes from the kernel as it is.
//!
//! # A mistake inside the world kernel
//!
//! The world kernel does not repair itself. If it finds its own books wrong
//! it panics: one line in the log, then `ud2` (bare.rs). The kernel marks the
//! world as Broken (7.1), and the floor puts the whole world back to its last
//! moment (10.7). So nothing half-changed stays: all of world memory is
//! replaced. What a program can cause is never a panic: a fault that cannot
//! be handed to the program as a signal (no room for the frame, no way back
//! from the handler) ends that process with SIGSEGV, and a thread that the
//! kernel refuses to enter ends its process with SIGKILL.
//!
//! # What is thin here
//!
//! Real-time signals (32 to 64) do not queue: a second one of the same number
//! that comes before the first is handled is merged with it, like a plain
//! signal. Processor time per thread is an estimate: the time between two
//! looks at the clock, shared out by rounds.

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
    /// For the call's own use: what it has already done (vfork: the child it
    /// made), or what it waits for (futex: the address).
    pub value: u64,
    /// Counts the waits of the world: who began to wait first is woken first.
    pub order: u64,
}

/// The second stack for handlers that a thread named with `sigaltstack`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AltStack {
    pub sp: u64,
    /// 0 = there is none.
    pub size: u64,
    /// The flags as the program gave them: 0, SS_AUTODISARM, or SS_DISABLE
    /// after it switched the stack off. A frame carries them as they are.
    pub flags: u32,
}

/// What a signal carries: the part of Linux's `siginfo` that this world kernel fills.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Info {
    pub signal: u32,
    /// si_code: `SI_USER` (kill), `SI_TKILL`, `SI_KERNEL`, or a reason of this signal (`SEGV_MAPERR`).
    pub code: i32,
    /// kill, tgkill: the process that sent it. SIGCHLD: the child.
    pub pid: Pid,
    /// SIGCHLD: the exit code, or the signal that ended or stopped the child.
    pub status: i32,
    /// A fault: the address.
    pub addr: u64,
    /// A fault: the exception number and the error code of the processor, for the saved context.
    pub trap: u64,
    pub error: u64,
}

impl Info {
    /// A signal that a process sent with kill.
    pub fn from(signal: u32, sender: Pid) -> Info {
        Info {
            signal,
            code: SI_USER,
            pid: sender,
            ..Info::default()
        }
    }
}

// si_code values of Linux's public headers.
pub const SI_USER: i32 = 0;
pub const SI_KERNEL: i32 = 0x80;
pub const SI_TKILL: i32 = -6;
pub const SI_TIMER: i32 = -2;
pub const SEGV_MAPERR: i32 = 1;
pub const SEGV_ACCERR: i32 = 2;
pub const BUS_ADRALN: i32 = 1;
pub const BUS_ADRERR: i32 = 2;
pub const ILL_ILLOPN: i32 = 2;
pub const FPE_INTDIV: i32 = 1;
pub const TRAP_BRKPT: i32 = 1;
pub const CLD_EXITED: i32 = 1;
pub const CLD_KILLED: i32 = 2;
pub const CLD_DUMPED: i32 = 3;
pub const CLD_STOPPED: i32 = 5;
pub const CLD_CONTINUED: i32 = 6;

// sigaltstack.
const SS_ONSTACK: u32 = 1;
const SS_DISABLE: u32 = 2;
const SS_AUTODISARM: u32 = 1 << 31;
const MINSIGSTKSZ: u64 = 2048;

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
    /// What each pending signal carries.
    pub infos: Vec<Info>,
    /// While the thread waits in rt_sigsuspend: the mask to go back to.
    pub suspended: Option<u64>,
    /// set_tid_address and set_robust_list: kept for the end of the thread.
    pub clear_tid: u64,
    pub robust_list: u64,
    /// Which table of each kind it uses (14.3). Copied from its maker.
    pub tables: crate::Tables,
    /// The second stack for handlers.
    pub alt: AltStack,
    /// Processor time that this thread has used, in nanoseconds (an estimate).
    pub cpu: u64,
    /// Its name, up to 15 bytes and a zero: what its program was called by, or
    /// what prctl gave it. A new thread has the name of its maker.
    pub name: [u8; 16],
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
    /// Counts the waits that began (`Note.order`).
    waits: u64,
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
    /// Which threads ran since the loop last looked at the clock, and for how
    /// many rounds each. The time between two looks is shared out by these.
    ran: Vec<(Tid, u32)>,
    /// The world's clock at the last look.
    cpu_mark: u64,
    /// The time that all threads together have used so far.
    busy: u64,
    /// Messages that could not be used, for the log.
    pub dropped: u32,
    /// The places of the door: (number, name, host).
    pub places: Vec<(u8, Vec<u8>, Vec<u8>)>,
    /// Only in the broken build `bad_random_pool` (T11): random bytes kept for later.
    #[cfg(feature = "bad_random_pool")]
    pool: Vec<u8>,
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
            waits: 0,
            outbox: VecDeque::new(),
            inbox: Vec::new(),
            door_ready: false,
            hello_id: 0,
            next_id: 1,
            look_in: 0,
            ran: Vec::new(),
            cpu_mark: 0,
            busy: 0,
            dropped: 0,
            places: Vec::new(),
            #[cfg(feature = "bad_random_pool")]
            pool: Vec::new(),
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

/// The floating-point registers of a program that starts, and of a handler
/// that starts: everything zero but the two control words (8.1).
fn fresh_fx(fx: &mut [u8; 512]) {
    fx.fill(0);
    fx[0..2].copy_from_slice(&abi::FCW_START.to_le_bytes());
    fx[24..28].copy_from_slice(&abi::MXCSR_START.to_le_bytes());
}

/// Registers of a program that starts: everything zero but these.
fn fresh(f: &mut Frame, rip: u64, rsp: u64) {
    // SAFETY: a Frame is plain numbers; all zero is a valid one.
    *f = unsafe { core::mem::zeroed() };
    f.rip = rip;
    f.gpr[7] = rsp;
    f.rflags = abi::RFLAGS_SET;
    fresh_fx(&mut f.fx);
}

/// Makes a thread of process `pid` with the number `tid`.
///
/// - `like` = None: a program starts at `rip` with the stack pointer `rsp`.
/// - `like` = Some(t): fork or clone. The new thread gets the registers of
///   thread `t` as they are after its call, with 0 as the result of the call,
///   and `rsp` as its stack pointer if that is not 0. It also gets the mask,
///   the tables and the second stack of `t`.
pub fn new_thread(
    w: &mut World,
    pid: Pid,
    tid: Tid,
    like: Option<Tid>,
    rip: u64,
    rsp: u64,
) -> Result<Tid, Errno> {
    let at = new_frame(w)?;
    // SAFETY: as in `frame`.
    let f = unsafe { &mut *(w.base.add(at as usize) as *mut Frame) };
    let (mut mask, mut alt, mut tables) = (0, AltStack::default(), crate::Tables::default());
    let mut name = [0; 16];
    match like.and_then(|t| w.core.threads.get(&t)) {
        Some(maker) => {
            // SAFETY: two different frames inside world memory, 1,024 bytes each.
            unsafe {
                core::ptr::copy_nonoverlapping(
                    w.base.add(maker.frame as usize),
                    w.base.add(at as usize),
                    1024,
                )
            };
            f.gpr[0] = 0;
            if rsp != 0 {
                f.gpr[7] = rsp;
            }
            // A new thread or process copies the handles of its maker (14.3).
            (mask, alt, tables) = (maker.mask, maker.alt, maker.tables);
            name = maker.name;
        }
        None => fresh(f, rip, rsp),
    }
    let thread = Thread {
        tid,
        pid,
        frame: at,
        state: State::Ready,
        note: Note::default(),
        mask,
        pending: 0,
        infos: Vec::new(),
        suspended: None,
        clear_tid: 0,
        robust_list: 0,
        tables,
        alt,
        cpu: 0,
        name,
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

/// execve: the thread starts a new program. Its mask and its pending signals stay.
pub fn restart_thread(w: &mut World, t: Tid, rip: u64, rsp: u64) {
    fresh(frame(w, t), rip, rsp);
    if let Some(thread) = w.core.thread_mut(t) {
        thread.state = State::Ready;
        thread.note = Note::default();
        thread.suspended = None;
        thread.clear_tid = 0;
        thread.robust_list = 0;
        thread.alt = AltStack::default();
    }
}

/// execve by a thread that is not the first one of its process: it becomes
/// the first one and gets the number of the process. No thread may have
/// that number any more.
pub fn renumber_thread(w: &mut World, t: Tid, to: Tid) {
    if t == to || w.core.threads.contains_key(&to) {
        return;
    }
    if let Some(mut thread) = w.core.threads.remove(&t) {
        thread.tid = to;
        w.core.threads.insert(to, thread);
        if w.core.last_run == t {
            w.core.last_run = to;
        }
    }
}

/// True if thread `t` exists and its process is not stopped.
fn runs(w: &World, t: Tid) -> bool {
    w.core
        .thread(t)
        .is_some_and(|thread| w.procs.get(thread.pid).is_some_and(|p| p.stopped == 0))
}

fn is_ready(w: &World, t: Tid) -> bool {
    w.core
        .thread(t)
        .is_some_and(|thread| thread.state == State::Ready)
        && runs(w, t)
}

fn is_waiting(w: &World, t: Tid) -> bool {
    w.core
        .thread(t)
        .is_some_and(|thread| thread.state == State::Waiting)
        && runs(w, t)
}

// ---------------------------------------------------------------------------
// Signals: sending
// ---------------------------------------------------------------------------

const fn bit(signal: u32) -> u64 {
    1 << (signal - 1)
}

/// SIGKILL and SIGSTOP cannot be blocked.
const ALWAYS_OPEN: u64 = bit(SIGKILL) | bit(SIGSTOP);
const STOPPERS: u64 = bit(SIGSTOP) | bit(SIGTSTP) | bit(SIGTTIN) | bit(SIGTTOU);

/// What a signal does to a process that has not said what to do with it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ByDefault {
    /// The process ends.
    End,
    /// The process ends; Linux would also write its memory into a file. A
    /// world writes no such file, so the status never carries that flag.
    Core,
    Ignore,
    Stop,
}

/// The default action of every signal, as signal(7) lists them.
pub fn by_default(signal: u32) -> ByDefault {
    const SIGXCPU: u32 = 24;
    const SIGXFSZ: u32 = 25;
    const SIGSYS: u32 = 31;
    match signal {
        SIGCHLD | SIGURG | SIGWINCH | SIGCONT => ByDefault::Ignore,
        SIGSTOP => ByDefault::Stop,
        // These three stop a process only if its group has a parent that can
        // let it go on again. Linux drops them for a group without one (an
        // "orphaned" group). Every group in a world is such a group: it was
        // started by the hand, and the world kernel is no shell.
        SIGTSTP | SIGTTIN | SIGTTOU => ByDefault::Ignore,
        SIGQUIT | SIGILL | SIGTRAP | SIGABRT | SIGBUS | SIGFPE | SIGSEGV | SIGXCPU | SIGXFSZ
        | SIGSYS => ByDefault::Core,
        _ => ByDefault::End,
    }
}

/// Keeps what a pending signal carries. A signal that is pending already keeps what it had.
fn keep_info(infos: &mut Vec<Info>, info: Info) {
    if !infos.iter().any(|i| i.signal == info.signal) {
        infos.push(info);
    }
}

fn take_info(infos: &mut Vec<Info>, signal: u32) -> Option<Info> {
    let at = infos.iter().position(|i| i.signal == signal)?;
    Some(infos.swap_remove(at))
}

/// Forgets pending signals of a process and of all its threads.
fn forget_pending(w: &mut World, pid: Pid, signals: u64) {
    forget_if(w, pid, |i| bit(i.signal) & signals != 0);
}

/// Forgets every pending signal of a process and of its threads that `which` finds.
pub fn forget_if(w: &mut World, pid: Pid, which: impl Fn(&Info) -> bool) {
    let drop_from = |pending: &mut u64, infos: &mut Vec<Info>| {
        for info in infos.iter().filter(|i| which(i)) {
            *pending &= !bit(info.signal);
        }
        infos.retain(|i| !which(i));
    };
    let Some(proc) = w.procs.get_mut(pid) else {
        return;
    };
    drop_from(&mut proc.pending, &mut proc.infos);
    for t in &proc.threads {
        if let Some(thread) = w.core.threads.get_mut(t) {
            drop_from(&mut thread.pending, &mut thread.infos);
        }
    }
}

/// Sends a signal: to the process `pid` (`thread` = None), or to one of its
/// threads. Nothing happens if there is no such process or thread.
///
/// SIGKILL ends the process at once, SIGSTOP stops it at once, and SIGCONT
/// lets a stopped process go on at once. Every other signal is noted, and
/// `take_signal` acts on it when a thread can take it.
pub fn raise(w: &mut World, pid: Pid, thread: Option<Tid>, info: Info) {
    let signal = info.signal;
    if signal == 0 || signal > 64 {
        return;
    }
    let Some(proc) = w.procs.get(pid).filter(|p| p.ended.is_none()) else {
        return;
    };
    if thread.is_some_and(|t| !proc.threads.contains(&t)) {
        return;
    }
    match signal {
        SIGKILL => return proc::end_process(w, pid, SIGKILL as i32),
        SIGSTOP => {
            forget_pending(w, pid, bit(SIGCONT));
            return proc::stop(w, pid, SIGSTOP);
        }
        SIGCONT => {
            forget_pending(w, pid, STOPPERS);
            proc::resume(w, pid);
        }
        _ if STOPPERS & bit(signal) != 0 => forget_pending(w, pid, bit(SIGCONT)),
        _ => {}
    }
    match thread {
        Some(t) => {
            if let Some(thread) = w.core.threads.get_mut(&t) {
                thread.pending |= bit(signal);
                keep_info(&mut thread.infos, info);
            }
        }
        None => {
            if let Some(proc) = w.procs.get_mut(pid) {
                proc.pending |= bit(signal);
                keep_info(&mut proc.infos, info);
            }
        }
    }
    changed(w);
}

/// Notes a signal for one thread.
pub fn pend(w: &mut World, t: Tid, signal: u32) {
    let pid = w.pid_of(t);
    let info = Info {
        signal,
        code: SI_TKILL,
        ..Info::default()
    };
    raise(w, pid, Some(t), info);
}

/// A process has chosen to ignore these signals: those that are pending are dropped.
fn drop_ignored(w: &mut World, pid: Pid, signal: u32, action: &SigAction) {
    let ignored = action.handler == SIG_IGN
        || (action.handler == SIG_DFL && by_default(signal) == ByDefault::Ignore);
    if ignored {
        forget_pending(w, pid, bit(signal));
    }
}

// ---------------------------------------------------------------------------
// Signals: taking
// ---------------------------------------------------------------------------

/// The signals that thread `t` can take now.
fn open_signals(w: &World, t: Tid) -> u64 {
    let Some(thread) = w.core.thread(t) else {
        return 0;
    };
    let Some(proc) = w.procs.get(thread.pid) else {
        return 0;
    };
    let mut open = thread.pending & !thread.mask;
    let for_all = proc.pending & !thread.mask;
    if for_all != 0 {
        // A signal for the whole process goes to its first thread. Another
        // thread takes only what the first thread has blocked, or everything
        // if the first thread is gone.
        open |= match w.core.thread(proc.pid).filter(|_| t != proc.pid) {
            Some(first) => for_all & first.mask,
            None => for_all,
        };
    }
    open
}

/// Calls that end with EINTR when a handler comes, even with SA_RESTART
/// (signal(7): calls that wait for a time or for a signal).
fn never_runs_again(number: u64) -> bool {
    [
        nr("clock_nanosleep"),
        nr("nanosleep"),
        nr("poll"),
        nr("ppoll"),
        nr("select"),
        nr("pselect6"),
        nr("epoll_wait"),
        nr("epoll_pwait"),
        nr("rt_sigsuspend"),
        nr("pause"),
    ]
    .contains(&number)
}

/// Calls that note how many bytes they have written when they must wait (files.rs, `write_pieces`).
fn writes(number: u64) -> bool {
    [nr("write"), nr("writev"), nr("sendto"), nr("sendmsg")].contains(&number)
}

/// True while thread `t` waits for a child that runs in its memory (vfork).
/// It must not run, also not a handler.
fn lends_memory(w: &mut World, t: Tid) -> bool {
    let waits = w
        .core
        .thread(t)
        .is_some_and(|thread| thread.state == State::Waiting && thread.note.value != 0);
    waits && [nr("clone"), nr("vfork")].contains(&frame(w, t).gpr[0])
}

/// Acts on one signal that thread `t` can take. False if there was none.
/// Afterwards the thread, and its whole process, may be gone or stopped.
fn take_signal(w: &mut World, t: Tid) -> bool {
    if !runs(w, t) {
        return false;
    }
    let open = open_signals(w, t);
    if open == 0 || lends_memory(w, t) {
        return false;
    }
    let signal = open.trailing_zeros() + 1;
    let pid = w.pid_of(t);
    // Take it out of the books: the thread's own first, else the one for the whole process.
    let thread = w.core.threads.get_mut(&t).unwrap();
    let info = if thread.pending & bit(signal) != 0 {
        thread.pending &= !bit(signal);
        take_info(&mut thread.infos, signal)
    } else {
        let proc = w.procs.get_mut(pid).unwrap();
        proc.pending &= !bit(signal);
        take_info(&mut proc.infos, signal)
    };
    let mut info = info.unwrap_or(Info::from(signal, 0));
    if info.code == SI_TIMER {
        info.status = proc::timers::taken(w, pid, info.pid as i32);
    }
    let action = w.procs.get(pid).unwrap().actions[signal as usize];
    if action.handler == SIG_IGN {
        return true; // nothing happens
    }
    if action.handler == SIG_DFL {
        match by_default(signal) {
            ByDefault::Ignore => {}
            ByDefault::Stop => proc::stop(w, pid, signal),
            ByDefault::End | ByDefault::Core => proc::end_process(w, pid, signal as i32),
        }
        return true;
    }
    let thread = w.core.threads.get_mut(&t).unwrap();
    if thread.state == State::Waiting {
        // The call that waits is over, or it runs again after the handler.
        let note = thread.note;
        thread.state = State::Ready;
        thread.note = Note::default();
        let f = frame(w, t);
        let (number, a) = (f.gpr[0], [f.gpr[5], f.gpr[4], f.gpr[3], f.gpr[10]]);
        let limited = note.set && note.until != NO_LIMIT;
        let again = action.flags & SA_RESTART != 0
            && !never_runs_again(number)
            && !(number == nr("futex") && limited);
        if note.value > 0 && writes(number) {
            // A long write that has moved bytes already ends with their count (8.2).
            f.gpr[0] = note.value;
            f.rip += 2;
        } else if !again {
            f.gpr[0] = -(EINTR as i64) as u64;
            f.rip += 2;
        }
        // A sleep for a length of time tells how much of it is left.
        let left_at = match number {
            n if n == nr("clock_nanosleep") && a[1] as u32 & TIMER_ABSTIME == 0 => a[3],
            n if n == nr("nanosleep") => a[1],
            _ => 0,
        };
        if left_at != 0 {
            let left = note.until.saturating_sub(now(w));
            if let Ok(space) = w.space_of(t) {
                let _ = mem::write(w, space, left_at, &timespec(left));
            }
        }
    }
    run_handler(w, t, &action, &info);
    true
}

// Where things lie in what Linux puts on the stack for a handler (x86-64,
// `struct rt_sigframe` of the public headers): the return address, the
// context (`ucontext`: flags, link, the stack, the registers, the mask), the
// signal's details (`siginfo`).
const SIG_FRAME: usize = 440; // return address 8, context 304, details 128
const SIG_CONTEXT: usize = 8;
const SIG_STACK: usize = SIG_CONTEXT + 16; // ss_sp 8, ss_flags 4 (+4), ss_size 8
const SIG_REGS: usize = SIG_CONTEXT + 40;
const SIG_MASK: usize = SIG_CONTEXT + 296;
const SIG_FACTS: usize = SIG_CONTEXT + 304;
/// The flag word of the context (8.5): the saved ss is valid and is put back
/// strictly. Bit 0 would say that the floating-point image is longer than
/// 512 bytes; a world has no such image.
const UC_FLAGS: u64 = 6;
/// The order of the registers in the saved context, as indexes into `Frame.gpr`:
/// r8 to r15, rdi, rsi, rbp, rbx, rdx, rax, rcx, rsp.
const SIG_ORDER: [usize; 16] = [8, 9, 10, 11, 12, 13, 14, 15, 5, 4, 6, 1, 3, 0, 2, 7];

/// True if the stack pointer `sp` lies on the second stack `alt`.
fn on_alt(alt: &AltStack, sp: u64) -> bool {
    alt.size != 0 && alt.flags & SS_AUTODISARM == 0 && sp > alt.sp && sp - alt.sp <= alt.size
}

/// Points thread `t` at its handler for a signal: builds Linux's frame on
/// the program's stack and sets the registers as 8.5 says.
fn run_handler(w: &mut World, t: Tid, action: &SigAction, info: &Info) {
    let signal = info.signal;
    let pid = w.pid_of(t);
    let Ok(space) = w.space_of(t) else { return };
    let thread = w.core.threads.get_mut(&t).unwrap();
    // The mask to go back to: the one from before rt_sigsuspend, if the thread was in it.
    let old_mask = thread.suspended.take().unwrap_or(thread.mask);
    let alt = thread.alt;
    let f = frame(w, t);
    let sp = f.gpr[7];
    // Below the program's stack pointer, leaving the 128 bytes that a function
    // may use there. Or at the top of the second stack, if the program asked
    // for that and is not on it already.
    let mut top = sp.wrapping_sub(128);
    let was_on_alt = on_alt(&alt, sp);
    if action.flags & SA_ONSTACK != 0 && alt.size != 0 && !was_on_alt {
        top = alt.sp.wrapping_add(alt.size);
    }
    let fx_at = top.wrapping_sub(512) & !63;
    let at = (fx_at.wrapping_sub(SIG_FRAME as u64) & !15).wrapping_sub(8);
    let mut b = [0u8; SIG_FRAME];
    let mut put = |at: usize, v: u64| b[at..at + 8].copy_from_slice(&v.to_le_bytes());
    put(0, action.restorer);
    put(SIG_CONTEXT, UC_FLAGS);
    // The second stack as the thread has it now. (Seen on Linux: the flags
    // are those that the program gave, 0 if it never named a stack; whether
    // the program runs on that stack right now is not told here.)
    put(SIG_STACK, alt.sp);
    put(SIG_STACK + 8, alt.flags as u64);
    put(SIG_STACK + 16, alt.size);
    for (i, reg) in SIG_ORDER.into_iter().enumerate() {
        put(SIG_REGS + 8 * i, f.gpr[reg]);
    }
    put(SIG_REGS + 128, f.rip);
    put(SIG_REGS + 136, f.rflags);
    put(SIG_REGS + 144, 0x002B_0000_0000_0033); // cs, gs, fs, ss
    put(SIG_REGS + 152, info.error);
    put(SIG_REGS + 160, info.trap);
    put(SIG_REGS + 168, old_mask);
    put(SIG_REGS + 176, info.addr); // cr2
    put(SIG_REGS + 184, fx_at);
    put(SIG_MASK, old_mask);
    // The details: number, error number 0, reason; then what belongs to the reason.
    put(SIG_FACTS, signal as u64);
    put(SIG_FACTS + 8, info.code as u32 as u64);
    let is_fault = info.code > 0 && [SIGSEGV, SIGBUS, SIGILL, SIGFPE, SIGTRAP].contains(&signal);
    if is_fault {
        put(SIG_FACTS + 16, info.addr);
    } else {
        put(SIG_FACTS + 16, info.pid as u64); // si_pid, and si_uid 0
        if info.code == SI_TIMER {
            // The number of the timer, how often it rang in between, what it carries.
            put(
                SIG_FACTS + 16,
                info.pid as u64 | (info.status as u32 as u64) << 32,
            );
            put(SIG_FACTS + 24, info.addr);
        }
        if signal == SIGCHLD && info.code > 0 {
            put(SIG_FACTS + 24, info.status as u32 as u64);
        }
    }
    let fx = f.fx;
    let written = mem::put(w, space, fx_at, &fx).and_then(|()| mem::put(w, space, at, &b));
    if mem::is_doomed(w, pid) {
        return mem::end_doomed(w); // the world is full, and this process held the most pages (8.5)
    }
    if written.is_err() || action.flags & SA_RESTORER == 0 || action.restorer == 0 {
        // No room for it on the stack, or no way back from the handler: the
        // program cannot handle this signal. Linux ends it with SIGSEGV then.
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
    fresh_fx(&mut f.fx); // a handler starts with fresh floating-point registers, as on Linux
    let thread = w.core.threads.get_mut(&t).unwrap();
    let own = if action.flags & SA_NODEFER != 0 {
        0
    } else {
        bit(signal)
    };
    thread.mask = (old_mask | action.mask | own) & !ALWAYS_OPEN;
    if alt.flags & SS_AUTODISARM != 0 {
        // The second stack is switched off while the handler runs; rt_sigreturn puts it back.
        thread.alt = AltStack {
            sp: 0,
            size: 0,
            flags: SS_DISABLE,
        };
    }
    if action.flags & SA_RESETHAND != 0
        && let Some(proc) = w.procs.get_mut(pid)
    {
        proc.actions[signal as usize] = SigAction::default();
    }
}

/// A fault of the program itself: its handler runs at once, if it has one
/// and has not blocked the signal. Else the process ends.
fn fatal(w: &mut World, t: Tid, info: Info) {
    let signal = info.signal;
    let pid = w.pid_of(t);
    let action = w
        .procs
        .get(pid)
        .map(|p| p.actions[signal as usize])
        .unwrap_or_default();
    let blocked = w
        .core
        .thread(t)
        .is_none_or(|thread| thread.mask & bit(signal) != 0);
    if action.handler > SIG_IGN && !blocked && signal != SIGKILL {
        run_handler(w, t, &action, &info);
        return;
    }
    let rip = frame(w, t).rip;
    crate::log!(
        "core: process {pid} ends by signal {signal}: address {:#x}, rip {rip:#x}",
        info.addr
    );
    proc::end_process(w, pid, signal as i32);
}

/// rt_sigreturn: the end of a handler. Loads every register from the frame
/// on the program's stack, as the handler left it (8.5), and the mask and
/// the second stack that were saved there.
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
    let sp = f.gpr[7];
    let thread = w.core.threads.get_mut(&t).unwrap();
    thread.mask = get(&b, 296) & !ALWAYS_OPEN;
    // The second stack as the frame has it, taken as sigaltstack would take
    // it: what makes no sense there changes nothing.
    let saved = StackT {
        sp: get(&b, 16),
        flags: get(&b, 24) as u32,
        pad: 0,
        size: get(&b, 32),
    };
    let _ = set_alt(thread, sp, &saved);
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

/// pause: waits until a handler has run. Then `take_signal` ends it with EINTR.
pub fn sys_pause(_w: &mut World, _t: Tid, _a: &[u64; 6]) -> Res {
    Err(WAIT)
}

/// `stack_t` of Linux.
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct StackT {
    sp: u64,
    flags: u32,
    pad: u32,
    size: u64,
}

/// Gives a thread a new second stack, or switches it off, as sigaltstack does.
/// `sp` is the thread's stack pointer: a stack that is in use cannot be changed.
fn set_alt(thread: &mut Thread, sp: u64, wanted: &StackT) -> Result<(), Errno> {
    if on_alt(&thread.alt, sp) {
        return Err(EPERM); // not while a handler runs on it
    }
    let mode = wanted.flags & !SS_AUTODISARM;
    if mode != 0 && mode != SS_DISABLE && mode != SS_ONSTACK {
        return Err(EINVAL);
    }
    thread.alt = if mode == SS_DISABLE {
        AltStack {
            sp: 0,
            size: 0,
            flags: wanted.flags,
        }
    } else if wanted.size < MINSIGSTKSZ {
        return Err(ENOMEM);
    } else {
        AltStack {
            sp: wanted.sp,
            size: wanted.size,
            flags: wanted.flags,
        }
    };
    Ok(())
}

/// sigaltstack: names a second stack for handlers, and tells the present one.
pub fn sys_sigaltstack(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    let (new, old) = (a[0], a[1]);
    let space = w.space_of(t)?;
    let sp = frame(w, t).gpr[7];
    let alt = w.core.thread(t).ok_or(ESRCH)?.alt;
    if new != 0 {
        let wanted: StackT = mem::read(w, space, new)?;
        set_alt(w.core.thread_mut(t).ok_or(ESRCH)?, sp, &wanted)?;
    }
    if old != 0 {
        // "There is none", "you are on it", or neither; and the wish to have it switched off in handlers.
        let state = if alt.size == 0 {
            SS_DISABLE
        } else if on_alt(&alt, sp) {
            SS_ONSTACK
        } else {
            0
        };
        let was = StackT {
            sp: alt.sp,
            flags: state | alt.flags & SS_AUTODISARM,
            pad: 0,
            size: alt.size,
        };
        mem::write(w, space, old, &was)?;
    }
    Ok(0)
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
        drop_ignored(w, pid, signal as u32, &action);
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
        let mask = match how {
            SIG_BLOCK => before | set,
            SIG_UNBLOCK => before & !set,
            SIG_SETMASK => set,
            _ => return Err(EINVAL),
        };
        w.core.thread_mut(t).ok_or(ESRCH)?.mask = mask & !ALWAYS_OPEN;
    }
    if old != 0 {
        mem::write(w, space, old, &before)?;
    }
    Ok(0)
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
    if w.info().epoch != w.core.seen_epoch {
        // The world was put back in the middle of a round, and the loop has
        // not seen it yet: `kernel` is of another day. The clock stands still
        // until `after_put_back`. (Look only after the time was read: a
        // put-back between the two must not be missed.)
        w.core.clock_add = w.core.clock_last as i64 - kernel as i64;
    }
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
    w.core.waits += 1;
    let order = w.core.waits;
    if let Some(thread) = w.core.thread_mut(t) {
        thread.note = Note {
            set: true,
            until,
            woken: false,
            // What the call has noted for itself before it asked for the time stays.
            value: thread.note.value,
            order,
        };
    }
    until
}

/// The nearest time at which a waiting call, the hand or an alarm wants to go on.
fn next_time(w: &World) -> Option<u64> {
    let calls = w
        .core
        .threads
        .values()
        .filter(|t| t.state == State::Waiting && t.note.set && t.note.until != NO_LIMIT)
        .filter(|t| w.procs.get(t.pid).is_some_and(|p| p.stopped == 0))
        .map(|t| t.note.until);
    calls
        .chain(hand::next_time(w))
        .chain(proc::timers::next_time(w))
        .min()
}

/// The loop shall look at the wire and at the clock in its next round, and
/// give the next thread its turn. For a call that has set a new time to wait for.
pub fn look_soon(w: &mut World) {
    w.core.look_in = 0;
}

/// Random bytes for a program: straight from the kernel's RANDOM call, at
/// the moment they are asked for (8.5). The world kernel keeps no random
/// state of its own, so a world that was put back gets new bytes.
///
/// For getrandom, /dev/random, /dev/urandom and the AT_RANDOM bytes of a new program.
pub fn random(w: &mut World, to: &mut [u8]) {
    // The broken build of T11: 262,144 random bytes are kept in world memory and
    // handed out piece by piece. After a put-back the same pieces come again.
    #[cfg(feature = "bad_random_pool")]
    {
        for byte in to.iter_mut() {
            if w.core.pool.is_empty() {
                let mut pool = vec![0u8; 262_144];
                w.k.random(&mut pool);
                w.core.pool = pool;
            }
            *byte = w.core.pool.pop().unwrap();
        }
    }
    #[cfg(not(feature = "bad_random_pool"))]
    w.k.random(to);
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
        kind::PART | kind::END | kind::OWN => http::message(w, what, id, get),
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
/// `pages`: the page allocator and the heap were laid out for the
/// number of pages at the first start, and they came back with the memory. A
/// world kernel cannot follow another number. If the world has grown, the
/// new pages stay unused and the log says so. If it has shrunk, the books
/// name pages that are not there: the world kernel stops with a line that
/// says so (a broken world, 7.1). Neither can happen in version 1.
fn after_put_back(w: &mut World) {
    w.core.seen_epoch = w.info().epoch;
    w.core.look_in = 0;
    let pages = w.info().pages;
    if pages < w.pages {
        panic!(
            "this world has {pages} pages now, but its books were made for {}",
            w.pages
        );
    } else if pages > w.pages {
        crate::log!(
            "core: the world has {pages} pages now; the world kernel goes on with its first {}",
            w.pages
        );
    }
    // The clock goes on from its last value, on whatever day this is.
    let (kernel, _) = w.k.time();
    w.core.clock_add = w.core.clock_last as i64 - kernel as i64;
    w.core.cpu_mark = w.core.clock_last;
    w.core.ran.clear();
    // Every space of the kernel is empty now.
    mem::after_put_back(w);
    // What was on its way to the door, or from it, belongs to another time.
    w.core.outbox.clear();
    w.core.door_ready = false;
    let mut steps = hand::after_put_back(w);
    http::after_put_back(w);
    steps.sort_unstable();
    steps.truncate(u16::MAX as usize);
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

/// Shares the time since the last look at the clock among the threads that ran since then.
fn account(w: &mut World, now: u64) {
    let spent = now.saturating_sub(w.core.cpu_mark);
    w.core.cpu_mark = now;
    let rounds: u64 = w.core.ran.iter().map(|r| r.1 as u64).sum();
    if rounds > 0 {
        w.core.busy += spent;
    }
    for i in 0..w.core.ran.len() {
        let (t, n) = w.core.ran[i];
        if let Some(thread) = w.core.threads.get_mut(&t) {
            thread.cpu += spent / rounds * n as u64;
        }
    }
    w.core.ran.clear();
}

/// The time that the programs of the world have used the processor so far, in nanoseconds.
pub fn busy(w: &World) -> u64 {
    w.core.busy
}

/// One round of the loop.
pub fn turn(w: &mut World) {
    if w.info().epoch != w.core.seen_epoch {
        after_put_back(w);
    }
    mem::end_doomed(w); // the world was full in the last round (8.5)
    let look = w.core.look_in == 0;
    if look {
        w.core.look_in = LOOK_EVERY;
        take_messages(w);
        flush(w);
        let now = now(w);
        account(w, now);
        hand::tick(w, now);
        proc::timers::tick(w, now);
        if next_time(w).is_some_and(|time| now >= time) {
            changed(w);
        }
    } else {
        w.core.look_in -= 1;
    }
    // The thread that ran last goes on while it can, as on Linux, where a
    // thread keeps the processor until it waits or its time is up. Only when
    // it is another thread's turn do the waiting calls run again. So what a
    // thread does to others (it fills a pipe, it sends a signal) reaches them
    // when it stops running, not in the middle of its next lines.
    let stay = !look && is_ready(w, w.core.last_run);
    if !stay {
        // Run the waiting calls again until nothing changes any more.
        while w.core.changes != w.core.retried_at {
            w.core.retried_at = w.core.changes;
            for t in w.core.tids() {
                if is_waiting(w, t) {
                    call_again(w, t);
                }
                // A call that still waits gives way to a signal.
                while is_waiting(w, t) && take_signal(w, t) {}
            }
        }
    }
    let until = kernel_time(w, next_time(w).unwrap_or(NO_LIMIT));
    let next = if stay { Some(w.core.last_run) } else { pick(w) };
    let Some(t) = next else {
        // Nothing can run: sleep until the door has a message, there is room
        // for ours again, or the nearest time has come.
        if !w.core.ran.is_empty() {
            let now = now(w);
            account(w, now);
        }
        let wire = w.info().wire;
        let mut mask = abi::msg(wire);
        if !w.core.outbox.is_empty() {
            mask |= abi::room(wire);
        }
        w.k.wait(mask, until);
        w.core.look_in = 0;
        return;
    };
    // Signals come first. A handler changes where the thread goes on; the
    // default may end or stop its process.
    let mut took = false;
    while take_signal(w, t) {
        took = true;
    }
    if took && !is_ready(w, t) {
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
    match w.core.ran.last_mut() {
        Some(last) if last.0 == t => last.1 += 1,
        _ => w.core.ran.push((t, 1)),
    }
    if reason == TIMEUP as i64 {
        w.core.look_in = 0; // time has passed: look around (section 7)
    }
    handle(w, t, reason);
}

/// The next thread that can run, in turn.
fn pick(w: &mut World) -> Option<Tid> {
    let ready =
        |t: &&Thread| t.state == State::Ready && w.procs.get(t.pid).is_some_and(|p| p.stopped == 0);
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

/// What the floating-point status says about a fault of the kind SIGFPE.
/// `flags` are the six low bits of the status, `masks` the six bits that switch them off.
fn fpe_code(flags: u32, masks: u32) -> i32 {
    // FPE_FLTINV 7, FPE_FLTUND 5, FPE_FLTDIV 3, FPE_FLTOVF 4, FPE_FLTUND 5, FPE_FLTRES 6
    const CODES: [i32; 6] = [7, 5, 3, 4, 5, 6];
    let raised = flags & !masks & 0x3F;
    CODES
        .iter()
        .enumerate()
        .find(|(i, _)| raised & (1 << i) != 0)
        .map_or(0, |(_, code)| *code)
}

fn handle(w: &mut World, t: Tid, reason: i64) {
    match reason as u64 {
        SYSCALL => linux_call(w, t),
        TIMEUP => {}
        FAULT => {
            let f = frame(w, t);
            let (addr, error) = (f.addr, f.error);
            let Ok(space) = w.space_of(t) else { return };
            // The error code of a page fault: bit 1 = it was a write, bit 4 = it was a fetch.
            if let Err(signal) = mem::fault(w, space, addr, error & 2 != 0, error & 0x10 != 0) {
                // "Nothing is there" or "it is there, but not for this": the two reasons of SIGSEGV.
                let there = mem::with(w, space, |m, _| m.area_at(addr).is_some()).unwrap_or(false);
                let code = match signal {
                    SIGSEGV if there => SEGV_ACCERR,
                    SIGSEGV => SEGV_MAPERR,
                    SIGBUS => BUS_ADRERR,
                    _ => SI_KERNEL,
                };
                let info = Info {
                    signal,
                    code,
                    addr,
                    trap: 14,
                    error: error | 4, // bit 2: the fault came from a program
                    ..Info::default()
                };
                fatal(w, t, info);
            }
        }
        EXC => {
            let f = frame(w, t);
            let (vector, rip) = (f.vector, f.rip);
            let word = |at: usize| u32::from_le_bytes(f.fx[at..at + 4].try_into().unwrap());
            // Which signal, which reason, and whether the address of the instruction belongs to it.
            let (signal, code, at_rip) = match vector {
                0 => (SIGFPE, FPE_INTDIV, true),
                1 => (SIGTRAP, TRAP_BRKPT, true),
                3 => (SIGTRAP, SI_KERNEL, false),
                6 => (SIGILL, ILL_ILLOPN, true),
                12 => (SIGBUS, SI_KERNEL, false),
                16 => (SIGFPE, fpe_code(word(2), word(0)), true),
                17 => (SIGBUS, BUS_ADRALN, false),
                19 => (SIGFPE, fpe_code(word(24), word(24) >> 7), true),
                _ => (SIGSEGV, SI_KERNEL, false),
            };
            let info = Info {
                signal,
                code,
                addr: if at_rip { rip } else { 0 },
                trap: vector,
                ..Info::default()
            };
            fatal(w, t, info);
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
            // A signal that the thread can take now does not wait for the next
            // change in the world: rt_sigsuspend has just opened its mask for
            // one that came before.
            while is_waiting(w, t) && take_signal(w, t) {}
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
    // The broken build `bad_note`: the call does not find its note. Its time
    // limit starts again from zero, and a wake that came meanwhile is lost.
    #[cfg(feature = "bad_note")]
    if let Some(thread) = w.core.threads.get_mut(&t) {
        (thread.note.set, thread.note.woken) = (false, false);
    }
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
        other => {
            calls::refused_code(w, "arch_prctl", other);
            Err(EINVAL)
        }
    }
}

pub fn timespec(ns: u64) -> Timespec {
    Timespec {
        sec: (ns / 1_000_000_000) as i64,
        nsec: (ns % 1_000_000_000) as i64,
    }
}

/// The length of time that a program gave as `timespec`, in nanoseconds.
pub fn duration(time: &Timespec) -> Result<u64, Errno> {
    if time.sec < 0 || !(0..1_000_000_000).contains(&time.nsec) {
        return Err(EINVAL);
    }
    Ok((time.sec as u64)
        .saturating_mul(1_000_000_000)
        .saturating_add(time.nsec as u64))
}

// The clocks of Linux.
const CLOCK_PROCESS_CPUTIME_ID: u32 = 2;
const CLOCK_THREAD_CPUTIME_ID: u32 = 3;
const CLOCK_MONOTONIC_RAW: u32 = 4;
const CLOCK_REALTIME_COARSE: u32 = 5;
const CLOCK_MONOTONIC_COARSE: u32 = 6;
const CLOCK_BOOTTIME: u32 = 7;
const CLOCK_REALTIME_ALARM: u32 = 8;
const CLOCK_BOOTTIME_ALARM: u32 = 9;
const CLOCK_TAI: u32 = 11;

/// What a clock of Linux shows for thread `t`: the date for CLOCK_REALTIME
/// and its kin, the world's own clock for the clocks that only count, and
/// the processor time that the process or the thread has used.
pub fn clock(w: &mut World, t: Tid, which: u32) -> Result<u64, Errno> {
    match which {
        CLOCK_REALTIME | CLOCK_REALTIME_COARSE | CLOCK_REALTIME_ALARM | CLOCK_TAI => Ok(wall(w)),
        CLOCK_MONOTONIC
        | CLOCK_MONOTONIC_RAW
        | CLOCK_MONOTONIC_COARSE
        | CLOCK_BOOTTIME
        | CLOCK_BOOTTIME_ALARM => Ok(now(w)),
        CLOCK_PROCESS_CPUTIME_ID => Ok(proc::cpu_of(w, w.pid_of(t))),
        CLOCK_THREAD_CPUTIME_ID => Ok(w.core.thread(t).ok_or(ESRCH)?.cpu),
        _ => Err(EINVAL),
    }
}

pub fn sys_clock_gettime(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    let time = timespec(clock(w, t, a[0] as u32)?);
    let space = w.space_of(t)?;
    mem::write(w, space, a[1], &time).map(|()| 0)
}

pub fn sys_clock_getres(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    clock(w, t, a[0] as u32)?;
    if a[1] != 0 {
        let space = w.space_of(t)?;
        mem::write(w, space, a[1], &Timespec { sec: 0, nsec: 1 })?;
    }
    Ok(0)
}

pub fn sys_gettimeofday(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    let space = w.space_of(t)?;
    if a[0] != 0 {
        let ns = wall(w);
        let time = Timeval {
            sec: (ns / 1_000_000_000) as i64,
            usec: (ns % 1_000_000_000 / 1000) as i64,
        };
        mem::write(w, space, a[0], &time)?;
    }
    if a[1] != 0 {
        // The time zone of the kernel: none (minutes west 0, no summer time), as on every Linux of today.
        mem::write(w, space, a[1], &[0u32; 2])?;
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

/// How long from now until clock `which` shows `time`, in nanoseconds.
pub fn time_left(w: &mut World, t: Tid, which: u32, time: u64) -> Result<u64, Errno> {
    Ok(time.saturating_sub(clock(w, t, which)?))
}

/// clock_nanosleep: sleeps for a time, or until a time of a clock. It follows
/// the restart rule: the end of the sleep is noted at the first run, on the
/// world's own clock, so it stays right when the world is put back on another day.
pub fn sys_clock_nanosleep(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    let (which, flags, request) = (a[0] as u32, a[1] as u32, a[2]);
    if flags & !TIMER_ABSTIME != 0 || which == CLOCK_THREAD_CPUTIME_ID {
        return Err(EINVAL);
    }
    if which == CLOCK_PROCESS_CPUTIME_ID {
        return Err(EOPNOTSUPP); // nobody can sleep on the time that a process uses while it runs
    }
    clock(w, t, which)?;
    let space = w.space_of(t)?;
    let set = w.core.thread(t).is_some_and(|thread| thread.note.set);
    let ns = if set {
        0 // not used: the note has the end
    } else {
        let asked = duration(&mem::read::<Timespec>(w, space, request)?)?;
        if flags & TIMER_ABSTIME != 0 {
            time_left(w, t, which, asked)?
        } else {
            asked
        }
    };
    let until = wait_until(w, t, Some(ns));
    if now(w) >= until { Ok(0) } else { Err(WAIT) }
}

/// nanosleep: the older form. It sleeps for a length of time.
pub fn sys_nanosleep(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    sys_clock_nanosleep(w, t, &[CLOCK_MONOTONIC as u64, 0, a[0], a[1], 0, 0])
}

/// getrandom: bytes from the kernel's RANDOM call, asked for now (8.5).
pub fn sys_getrandom(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    const GRND_NONBLOCK: u64 = 1;
    const GRND_RANDOM: u64 = 2;
    const GRND_INSECURE: u64 = 4;
    let flags = a[2];
    if flags & !(GRND_NONBLOCK | GRND_RANDOM | GRND_INSECURE) != 0
        || flags & (GRND_RANDOM | GRND_INSECURE) == GRND_RANDOM | GRND_INSECURE
    {
        return Err(EINVAL);
    }
    // One call gives at most 32 MB less one byte, as on Linux.
    let len = (a[1] as usize).min(0x1FF_FFFF);
    let space = w.space_of(t)?;
    let mut bytes = vec![0u8; len.min(4096)];
    let mut done = 0;
    while done < len {
        let n = (len - done).min(bytes.len());
        random(w, &mut bytes[..n]);
        match mem::put(w, space, a[0] + done as u64, &bytes[..n]) {
            Ok(()) => done += n,
            Err(e) if done == 0 => return Err(e),
            Err(_) => break,
        }
    }
    Ok(done as i64)
}

/// sched_yield: the next thread that can run gets its turn now.
pub fn sys_sched_yield(w: &mut World, _t: Tid, _a: &[u64; 6]) -> Res {
    look_soon(w);
    Ok(0)
}
