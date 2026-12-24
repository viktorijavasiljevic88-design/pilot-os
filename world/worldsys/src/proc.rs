//! proc.rs: processes: start, fork, execve, exit, wait, and small facts
//! about them (pid, uname, limits). futex lives here too.
//!
//! Owner: agent C (with core.rs, hand.rs, http.rs, calls.rs).
//!
//! A process is named by its pid. It owns: one memory (named by its space),
//! its file numbers, its place in the tree (`Fs`), its signal settings, and
//! one or more threads (core.rs). The world kernel itself counts as pid 1:
//! a program that the hand started has parent 1, and so has a program whose
//! parent ended.
//!
//! # The two meetings of all files
//!
//! **fork** (`sys_clone` without CLONE_VM): memory, file numbers and signal
//! settings are copied together, in this order: `Memory::fork` (mem.rs),
//! `Fds::fork` (files.rs), the settings and the calling thread's registers
//! (core.rs). If a later step fails, the earlier ones are undone.
//!
//! **execve**: `exec::load` builds the new memory and changes nothing else.
//! Only when it has worked: the other threads end, the old memory is
//! released, `Fds::close_on_exec` runs, handlers go back to their defaults,
//! and the thread's registers are replaced.
//!
//! # What is thin here
//!
//! Threads (CLONE_VM | CLONE_THREAD) and futex are not supported yet. Process
//! groups do not exist.

use crate::files::{Fds, Fs};
use crate::linux::*;
use crate::{Errno, GONE, Ino, OpenId, Pid, Res, Space, Tid, WAIT, World, exec, files, hand, mem};
use alloc::collections::BTreeMap;
use alloc::vec::Vec;

/// The pid that stands for the world kernel: parent of what the hand starts, and of orphans.
pub const KERNEL_PID: Pid = 1;

pub struct Proc {
    pub pid: Pid,
    pub parent: Pid,
    /// Its memory.
    pub space: Space,
    pub fds: Fds,
    pub fs: Fs,
    /// What to do for each signal; index = signal number.
    pub actions: [SigAction; 65],
    pub threads: Vec<Tid>,
    /// The full path of its program, and the words it was started with.
    pub exe: Vec<u8>,
    pub args: Vec<Vec<u8>>,
    /// The step whose command it belongs to (a child has the step of its parent). 0 = none.
    pub step: u32,
    /// Set when it has ended and its parent has not asked yet: the status as wait4 gives it.
    pub ended: Option<i32>,
    /// Signals for the process that have come and were not handled yet: bit `n - 1` for signal `n`.
    pub pending: u64,
    /// It was made by vfork and still runs in the memory of its parent, who
    /// waits until this process calls execve or ends.
    pub in_vfork: bool,
}

pub struct Procs {
    table: BTreeMap<Pid, Proc>,
    next: Pid,
}

impl Default for Procs {
    fn default() -> Procs {
        Procs::new()
    }
}

impl Procs {
    pub fn new() -> Procs {
        Procs {
            table: BTreeMap::new(),
            next: 2,
        }
    }

    pub fn get(&self, pid: Pid) -> Option<&Proc> {
        self.table.get(&pid)
    }

    pub fn get_mut(&mut self, pid: Pid) -> Option<&mut Proc> {
        self.table.get_mut(&pid)
    }

    /// All processes, also those that have ended and wait for their parent.
    pub fn pids(&self) -> Vec<Pid> {
        self.table.keys().copied().collect()
    }

    /// A number that no process and no thread has. They count upward and
    /// start again at 2 after 32,767, like on Linux.
    fn new_pid(&mut self, threads: &crate::core::Core) -> Pid {
        loop {
            let pid = self.next;
            self.next = if pid >= 32_767 { 2 } else { pid + 1 };
            if !self.table.contains_key(&pid) && threads.thread(pid).is_none() {
                return pid;
            }
        }
    }
}

/// What a new program starts with.
pub struct Spawn<'a> {
    pub path: &'a [u8],
    pub argv: &'a [Vec<u8>],
    pub envp: &'a [Vec<u8>],
    /// The folder it starts in.
    pub cwd: Ino,
    /// Its file numbers 0, 1 and 2. The new process takes over one hold on each.
    pub fds: [OpenId; 3],
    pub step: u32,
}

/// Starts a new program from nothing, as a child of the world kernel. For the hand.
/// If it fails, the three open files are released.
pub fn spawn(w: &mut World, s: Spawn) -> Result<Pid, Errno> {
    let fs = Fs {
        cwd: s.cwd,
        ..Fs::default()
    };
    let image = match exec::load(w, &fs, s.path, s.argv, s.envp) {
        Ok(image) => image,
        Err(e) => {
            for id in s.fds {
                files::release(w, id);
            }
            return Err(e);
        }
    };
    let pid = w.procs.new_pid(&w.core);
    let space = mem::add(w, image.memory);
    let mut fds = Fds::new();
    for (fd, id) in s.fds.into_iter().enumerate() {
        let _ = fds.put(fd as i32, id, false);
    }
    let proc = Proc {
        pid,
        parent: KERNEL_PID,
        space,
        fds,
        fs,
        actions: [SigAction::default(); 65],
        threads: Vec::new(),
        exe: image.exe,
        args: s.argv.to_vec(),
        step: s.step,
        ended: None,
        pending: 0,
        in_vfork: false,
    };
    w.procs.table.insert(pid, proc);
    files::proc_started(w, pid);
    if let Err(e) = crate::core::new_thread(w, pid, pid, None, image.rip, image.rsp) {
        end_process(w, pid, SIGKILL as i32);
        return Err(e);
    }
    Ok(pid)
}

/// Takes a process out of the table for good, and its folder out of /proc.
fn forget(w: &mut World, pid: Pid) {
    w.procs.table.remove(&pid);
    files::proc_gone(w, pid);
}

/// Ends a process: all its threads, its file numbers, its memory. `status`
/// is what wait4 will give: `code << 8` for an exit, the signal number for a
/// process that a signal ended.
pub fn end_process(w: &mut World, pid: Pid, status: i32) {
    let Some(proc) = w.procs.get_mut(pid) else {
        return;
    };
    if proc.ended.is_some() {
        return;
    }
    proc.ended = Some(status);
    proc.in_vfork = false; // a parent that waits in vfork goes on now
    let threads = core::mem::take(&mut proc.threads);
    let mut fds = core::mem::take(&mut proc.fds);
    let (space, parent) = (proc.space, proc.parent);
    for t in threads {
        crate::core::end_thread(w, t);
    }
    fds.close_all(w);
    mem::release(w, space);
    // Its children get the world kernel as parent; those that have ended already are forgotten.
    for child in w.procs.pids() {
        let Some(c) = w.procs.get_mut(child).filter(|c| c.parent == pid) else {
            continue;
        };
        c.parent = KERNEL_PID;
        if c.ended.is_some() {
            forget(w, child);
        }
    }
    if parent == KERNEL_PID {
        // Nobody will ask for it with wait4. The hand hears about every one.
        forget(w, pid);
        hand::ended(w, pid, status);
    } else {
        signal_process(w, parent, SIGCHLD);
    }
    crate::core::changed(w);
}

/// True for the signals that end a process when it has not said what to do with them.
/// Thin: the signals that would stop a process (SIGSTOP and its kin) do nothing.
pub fn ends_by_default(signal: u32) -> bool {
    !matches!(
        signal,
        SIGCHLD | SIGURG | SIGWINCH | SIGCONT | SIGSTOP | SIGTSTP | SIGTTIN | SIGTTOU
    )
}

/// Sends a signal to a process. SIGKILL ends it at once. Every other signal
/// is noted, and core.rs acts on it when a thread of the process can take it
/// (`core::take_signal`): nothing, the end of the process, or its handler.
pub fn signal_process(w: &mut World, pid: Pid, signal: u32) {
    let Some(proc) = w.procs.get_mut(pid).filter(|p| p.ended.is_none()) else {
        return;
    };
    if signal == 0 || signal > 64 {
        return;
    }
    if signal == SIGKILL {
        end_process(w, pid, signal as i32);
        return;
    }
    proc.pending |= 1 << (signal - 1);
    crate::core::changed(w);
}

/// Sends a signal to the process of a thread (for example SIGPIPE to the writer of a pipe).
pub fn signal_thread(w: &mut World, t: Tid, signal: u32) {
    signal_process(w, w.pid_of(t), signal);
}

// ---------------------------------------------------------------------------
// The Linux calls of this file
// ---------------------------------------------------------------------------

pub fn sys_getpid(w: &mut World, t: Tid, _a: &[u64; 6]) -> Res {
    Ok(w.pid_of(t) as i64)
}

pub fn sys_gettid(_w: &mut World, t: Tid, _a: &[u64; 6]) -> Res {
    Ok(t as i64)
}

pub fn sys_getppid(w: &mut World, t: Tid, _a: &[u64; 6]) -> Res {
    Ok(w.procs.get(w.pid_of(t)).ok_or(ESRCH)?.parent as i64)
}

/// getuid, geteuid, getgid, getegid: every process is user 0 (contract, 8.3).
pub fn sys_getuid(_w: &mut World, _t: Tid, _a: &[u64; 6]) -> Res {
    Ok(0)
}

pub fn sys_set_tid_address(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    w.core.thread_mut(t).ok_or(ESRCH)?.clear_tid = a[0];
    Ok(t as i64)
}

pub fn sys_set_robust_list(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    if a[1] != 24 {
        return Err(EINVAL);
    }
    w.core.thread_mut(t).ok_or(ESRCH)?.robust_list = a[0];
    Ok(0)
}

pub fn sys_exit_group(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    end_process(w, w.pid_of(t), ((a[0] & 0xFF) << 8) as i32);
    Err(GONE)
}

/// exit: ends one thread. The process ends with its last thread.
pub fn sys_exit(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    let pid = w.pid_of(t);
    let last = w.procs.get(pid).is_none_or(|p| p.threads.len() <= 1);
    if last {
        return sys_exit_group(w, t, a);
    }
    if let Some(proc) = w.procs.get_mut(pid) {
        proc.threads.retain(|&other| other != t);
    }
    crate::core::end_thread(w, t);
    Err(GONE)
}

/// The first digit of the version that `uname -r` shows. Test T02 changes
/// this function in the running world kernel, through /dev/world, so that it
/// gives 9 (contract, 8.3). `black_box` keeps the compiler from putting the 6
/// straight into the callers.
#[unsafe(no_mangle)]
#[inline(never)]
pub extern "C" fn uname_major() -> u32 {
    core::hint::black_box(6)
}

// The texts of 8.3: `Linux`, `pilot`, `6.6.0-pilot`, `#1 Pilot OS`, `x86_64`, `(none)`.
pub fn sys_uname(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    let mut text = [0u8; 65 * 6];
    let mut release = *b"6.6.0-pilot";
    release[0] = b'0' + (uname_major() % 10) as u8;
    let fields: [&[u8]; 6] = [
        b"Linux",
        b"pilot",
        &release,
        b"#1 Pilot OS",
        b"x86_64",
        b"(none)",
    ];
    for (i, field) in fields.into_iter().enumerate() {
        text[i * 65..i * 65 + field.len()].copy_from_slice(field);
    }
    let space = w.space_of(t)?;
    mem::put(w, space, a[0], &text)?;
    Ok(0)
}

pub fn sys_prlimit64(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    let (pid, what, new, old) = (a[0] as Pid, a[1], a[2], a[3]);
    if pid != 0 && pid != w.pid_of(t) {
        return Err(ESRCH);
    }
    if old != 0 {
        const NO_LIMIT: u64 = u64::MAX;
        let limits: [u64; 2] = match what {
            3 => [mem::STACK_ROOM, NO_LIMIT],                      // the stack
            7 => [files::FDS_MOST as u64, files::FDS_MOST as u64], // open files
            _ => [NO_LIMIT, NO_LIMIT],
        };
        let space = w.space_of(t)?;
        mem::write(w, space, old, &limits)?;
    }
    // New limits are taken and not kept: nothing in a world is limited this way.
    let _ = new;
    Ok(0)
}

pub fn sys_prctl(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    const PR_SET_NAME: u64 = 15;
    const PR_GET_NAME: u64 = 16;
    match a[0] {
        PR_GET_NAME => {
            let proc = w.procs.get(w.pid_of(t)).ok_or(ESRCH)?;
            let name = proc.exe.rsplit(|&c| c == b'/').next().unwrap_or(b"");
            let mut text = [0u8; 16];
            let n = name.len().min(15);
            text[..n].copy_from_slice(&name[..n]);
            let space = w.space_of(t)?;
            mem::put(w, space, a[1], &text)?;
            Ok(0)
        }
        PR_SET_NAME => Ok(0),
        _ => Err(EINVAL),
    }
}

/// Reads a list of texts (the words of a program, or its environment) out of
/// the memory of the caller: addresses one after another, ended by 0.
fn texts(w: &mut World, space: Space, mut at: u64) -> Result<Vec<Vec<u8>>, Errno> {
    let mut all = Vec::new();
    if at == 0 {
        return Ok(all);
    }
    loop {
        let text_at: u64 = mem::read(w, space, at)?;
        if text_at == 0 {
            return Ok(all);
        }
        all.push(mem::get_str(w, space, text_at, 128 * 1024)?);
        if all.len() > 65_536 {
            return Err(E2BIG);
        }
        at += 8;
    }
}

pub fn sys_execve(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    let pid = w.pid_of(t);
    let space = w.space_of(t)?;
    let path = mem::get_str(w, space, a[0], 4096)?;
    let argv = texts(w, space, a[1])?;
    let envp = texts(w, space, a[2])?;
    let fs = w.procs.get(pid).ok_or(ESRCH)?.fs;
    // Nothing has changed up to here. If the load fails, the caller goes on.
    let image = exec::load(w, &fs, &path, &argv, &envp)?;

    // From here on there is no way back.
    let proc = w.procs.get_mut(pid).ok_or(ESRCH)?;
    let others: Vec<Tid> = proc
        .threads
        .iter()
        .copied()
        .filter(|&other| other != t)
        .collect();
    proc.threads.retain(|&other| other == t);
    proc.exe = image.exe;
    proc.args = argv;
    // Signals with a handler go back to the default; ignored ones stay ignored.
    for action in proc.actions.iter_mut().filter(|a| a.handler != SIG_IGN) {
        *action = SigAction::default();
    }
    let mut fds = core::mem::take(&mut proc.fds);
    for other in others {
        crate::core::end_thread(w, other);
    }
    fds.close_on_exec(w);
    mem::release(w, space);
    let new_space = mem::add(w, image.memory);
    let proc = w.procs.get_mut(pid).ok_or(ESRCH)?;
    proc.fds = fds;
    proc.space = new_space;
    proc.in_vfork = false; // a parent that waits in vfork goes on now
    files::proc_changed(w, pid);
    crate::core::restart_thread(w, t, image.rip, image.rsp);
    Err(GONE) // the registers are new; there is no rax to fill
}

pub fn sys_clone(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    let (flags, stack, parent_tid, child_tid, tls) = (a[0], a[1], a[2], a[3], a[4]);
    // The pidfd calls are refused whole, and this flag belongs to them (8.4).
    const CLONE_PIDFD: u64 = 0x1000;
    if flags & CLONE_PIDFD != 0 {
        return Err(EINVAL);
    }
    if flags & CLONE_THREAD != 0 {
        // Thin: no threads of one process yet.
        return Err(ENOSYS);
    }
    if flags & CLONE_VM != 0 {
        // The C library starts programs this way (posix_spawn, system, popen):
        // a child in the same memory, and the parent waits. That is vfork with a stack.
        return if flags & CLONE_VFORK != 0 {
            vfork(w, t, stack)
        } else {
            Err(ENOSYS)
        };
    }
    fork(w, t, stack, flags, parent_tid, child_tid, tls, false)
}

pub fn sys_vfork(w: &mut World, t: Tid, _a: &[u64; 6]) -> Res {
    vfork(w, t, 0)
}

/// vfork: the child runs in the memory of its parent, and the parent waits
/// until the child calls execve or ends.
///
/// A call that must act before it waits writes that into the thread's note
/// (8.2, the restart rule): the first run makes the child and notes its pid.
/// Every later run only looks whether the child still borrows the memory.
fn vfork(w: &mut World, t: Tid, stack: u64) -> Res {
    let noted = w.core.thread(t).ok_or(ESRCH)?.note.value as Pid;
    let child = if noted != 0 {
        noted
    } else {
        let child = fork(w, t, stack, SIGCHLD as u64, 0, 0, 0, true)? as Pid;
        let thread = w.core.thread_mut(t).ok_or(ESRCH)?;
        thread.note.set = true;
        thread.note.until = abi::NO_LIMIT;
        thread.note.value = child as u64;
        child
    };
    if w.procs.get(child).is_some_and(|c| c.in_vfork) {
        Err(WAIT)
    } else {
        Ok(child as i64)
    }
}

/// fork: memory, file numbers and signal settings are copied together.
/// With `share`, the memory is not copied: the child uses that of its parent (vfork).
#[allow(clippy::too_many_arguments)]
fn fork(
    w: &mut World,
    t: Tid,
    stack: u64,
    flags: u64,
    parent_tid: u64,
    child_tid: u64,
    tls: u64,
    share: bool,
) -> Res {
    let pid = w.pid_of(t);
    let space = w.space_of(t)?;
    // 1. Memory (mem.rs).
    let child_space = if share {
        mem::share(w, space);
        space
    } else {
        let memory = mem::with(w, space, |m, w| m.fork(w))??;
        mem::add(w, memory)
    };
    // 2. File numbers (files.rs). The table is taken out for the copy and put back.
    let Some(parent) = w.procs.get_mut(pid) else {
        mem::release(w, child_space);
        return Err(ESRCH);
    };
    let parent_fds = core::mem::take(&mut parent.fds);
    let fds = parent_fds.fork(w);
    let child = w.procs.new_pid(&w.core);
    let parent = w.procs.get_mut(pid).ok_or(ESRCH)?;
    parent.fds = parent_fds;
    // 3. Place in the tree, signal settings, and what the process is.
    let proc = Proc {
        pid: child,
        parent: pid,
        space: child_space,
        fds,
        fs: parent.fs,
        actions: parent.actions,
        threads: Vec::new(),
        exe: parent.exe.clone(),
        args: parent.args.clone(),
        step: parent.step,
        ended: None,
        pending: 0,
        in_vfork: share,
    };
    w.procs.table.insert(child, proc);
    files::proc_started(w, child);
    // 4. The thread: the registers of the caller, with 0 as the result of the call (core.rs).
    if let Err(e) = crate::core::new_thread(w, child, child, Some(t), 0, stack) {
        end_process(w, child, SIGKILL as i32);
        forget(w, child);
        return Err(e);
    }
    if flags & CLONE_SETTLS != 0 {
        crate::core::frame(w, child).fs_base = tls;
    }
    if flags & CLONE_PARENT_SETTID != 0 {
        let _ = mem::write(w, space, parent_tid, &child);
    }
    if flags & CLONE_CHILD_SETTID != 0 {
        let _ = mem::write(w, child_space, child_tid, &child);
    }
    if flags & CLONE_CHILD_CLEARTID != 0
        && let Some(thread) = w.core.thread_mut(child)
    {
        thread.clear_tid = child_tid;
    }
    Ok(child as i64)
}

pub fn sys_wait4(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    let (which, status_at, options) = (a[0] as i32, a[1], a[2] as u32);
    let pid = w.pid_of(t);
    let space = w.space_of(t)?;
    // Thin: there are no process groups; 0 and negative numbers mean any child.
    let fits = |p: &Proc| p.parent == pid && (which <= 0 || p.pid == which as Pid);
    let mut any = false;
    let mut found = None;
    for child in w.procs.pids() {
        let Some(c) = w.procs.get(child).filter(|c| fits(c)) else {
            continue;
        };
        any = true;
        if let Some(status) = c.ended {
            found = Some((child, status));
            break;
        }
    }
    match found {
        Some((child, status)) => {
            if status_at != 0 {
                mem::write(w, space, status_at, &status)?;
            }
            forget(w, child);
            Ok(child as i64)
        }
        None if !any => Err(ECHILD),
        None if options & WNOHANG != 0 => Ok(0),
        // The restart rule (8.2): nothing has changed; the call runs again when a child ends.
        None => Err(WAIT),
    }
}

pub fn sys_kill(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    let (which, signal) = (a[0] as i32, a[1] as u32);
    if signal > 64 {
        return Err(EINVAL);
    }
    // Thin: no process groups; 0 means the caller itself.
    let pid = if which == 0 {
        w.pid_of(t)
    } else {
        which as Pid
    };
    if which < 0 || w.procs.get(pid).is_none_or(|p| p.ended.is_some()) {
        return Err(ESRCH);
    }
    let own = pid == w.pid_of(t);
    signal_process(w, pid, signal);
    // The caller itself may be gone now.
    if own && w.core.thread(t).is_none() {
        Err(GONE)
    } else {
        Ok(0)
    }
}

// Calls of this file that the first slice does not have yet.
crate::not_yet!(
    sys_futex,
    sys_capget,
    sys_getgroups,
    sys_sched_getaffinity,
    sys_getpgrp,
    sys_getrusage,
    sys_sysinfo,
    sys_alarm,
    sys_tgkill,
    sys_tkill
);
