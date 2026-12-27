//! proc.rs: processes and their threads: start, clone, execve, exit, wait,
//! kill, futex, and small facts about them (numbers, uname, limits).
//!
//! Owner: agent C (with core.rs, hand.rs, http.rs, calls.rs).
//!
//! A process is named by its pid. It owns: one memory (named by its space),
//! its file numbers, its place in the tree (`Fs`), its signal settings, and
//! one or more threads (core.rs). The first thread has the number of the
//! process. The world kernel itself counts as pid 1: a program that the hand
//! started has parent 1, and so has a program whose parent ended.
//!
//! # clone (contract, 8.5)
//!
//! - **A thread** (`VM FS FILES SIGHAND THREAD`, with `SYSVSEM SETTLS
//!   PARENT_SETTID CHILD_CLEARTID` as the C library gives them): one more
//!   thread of the same process. It shares everything that a `Proc` holds.
//! - **A child** (no sharing flag; `CHILD_CLEARTID CHILD_SETTID SIGCHLD`):
//!   fork. Memory, file numbers and signal settings are copied together, in
//!   this order: `Memory::fork` (mem.rs), `Fds::fork` (files.rs), the
//!   settings and the calling thread's registers (core.rs). If a later step
//!   fails, the earlier ones are undone.
//! - **`VM VFORK SIGCHLD`** (the C library's `system`, `popen` and
//!   `posix_spawn`) and `vfork`: the child runs in the memory of its parent,
//!   and the calling thread waits until the child calls execve or ends.
//! - `VM` alone: a process of its own that shares the memory.
//! - Sharing only some of `FS FILES SIGHAND` is refused with -22 and counted
//!   (`/proc/pilot/refused`), and so is every flag for tables of one's own
//!   (namespaces): a `Proc` holds these things as one.
//!
//! # execve
//!
//! `exec::load` builds the new memory and changes nothing else. Only when it
//! has worked: the other threads end, the old memory is released,
//! `Fds::close_on_exec` runs, handlers go back to their defaults, and the
//! thread's registers are replaced.
//!
//! # The end of a process
//!
//! All its threads end, its file numbers are closed, its memory is released.
//! Its children are handed on to pid 1. Its parent is told with SIGCHLD and
//! finds the status with wait4; until then the process stays in the table
//! with `ended` set. A child of pid 1 is forgotten at once, and the hand
//! hears about it.
//!
//! # Numbers
//!
//! Process and thread numbers come from one counter. It goes up to 32,767
//! and starts again at 2 then; a number that a process, a thread, a group or
//! a session still uses is skipped. So a number is not used again quickly.
//!
//! # Tables (contract, 14.3)
//!
//! Every process notes the table of process numbers it was made in
//! (`Proc.table`: the handle `pids_for_children` of its maker). A Linux call
//! that names a process by number finds it only through the caller's handle
//! `pids` (`Procs::seen`). Version 1 has table 0 of each kind only.
//! With one table of each kind this decides nothing yet. The calls of this
//! file go through the handle for process numbers, the host name and the user
//! number; the other files may reach `w.procs` directly (contract, 14.3).
//!
//! # futex (contract, 8.2 and 8.5)
//!
//! WAIT, WAKE, WAIT_BITSET and WAKE_BITSET, REQUEUE and CMP_REQUEUE, with or
//! without PRIVATE, with a time limit, also an absolute CLOCK_REALTIME time.
//! A waiter keeps in its note what it waits for, until when, and whether it
//! was woken; see `futex_wait`. A word in memory that processes share is one
//! word for all of them; see `futex_word`.
//!
//! # What is thin here
//!
//! Groups and sessions are in `proc/groups.rs`, alarms and timers in
//! `proc/timers.rs`. There are no terminals, so a session has none. Limits
//! (`prlimit64`) are kept and shown, and only the number of open files is held
//! to.

use crate::core::{CLD_CONTINUED, CLD_EXITED, CLD_KILLED, CLD_STOPPED, Info, SI_TKILL, raise};
use crate::files::{Fds, Fs};
use crate::linux::*;
use crate::{
    Errno, GONE, Ino, OpenId, Pid, Res, Space, Tid, WAIT, World, calls, exec, files, hand, mem,
};
use abi::{NO_LIMIT, USER_TOP};
use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::vec::Vec;

pub mod groups;
pub mod timers;

/// The pid that stands for the world kernel: parent of what the hand starts, and of orphans.
pub const KERNEL_PID: Pid = 1;

/// How many kinds of limits Linux has (RLIMIT_CPU to RLIMIT_RTTIME).
const LIMITS: usize = 16;
const NO_LIMIT_HERE: u64 = u64::MAX;
const RLIMIT_STACK: usize = 3;
const RLIMIT_CORE: usize = 4;
const RLIMIT_NOFILE: usize = 7;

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
    /// The name of its first thread. It stays when that thread is gone.
    pub name: [u8; 16],
    /// The world's clock when it was made.
    pub born: u64,
    /// The step whose command it belongs to (a child has the step of its parent). 0 = none.
    pub step: u32,
    /// Set when it has ended and its parent has not asked yet: the status as wait4 gives it.
    pub ended: Option<i32>,
    /// Signals for the process that have come and were not handled yet: bit `n - 1` for signal `n`.
    pub pending: u64,
    /// What each of them carries.
    pub infos: Vec<Info>,
    /// It was made by vfork and still runs in the memory of its parent, who
    /// waits until this process calls execve or ends.
    pub in_vfork: bool,
    /// Its group and its session. A command of the hand leads a group and a
    /// session of its own; a child has those of its parent.
    pub pgid: Pid,
    pub sid: Pid,
    /// The table of process numbers it was made in (14.3).
    pub table: u32,
    /// The signal that its parent gets when it ends (SIGCHLD; 0 = none).
    pub exit_signal: u32,
    /// Not 0 while it is stopped: the signal that stopped it.
    pub stopped: u32,
    /// wait4 has told the parent about this stop already.
    pub stop_told: bool,
    /// It was let go on again, and wait4 has not told the parent yet.
    pub continued: bool,
    /// The world's clock at which it gets SIGALRM (alarm, setitimer; 0 =
    /// none), and after how long again.
    pub alarm: u64,
    pub alarm_every: u64,
    /// Its timers of timer_create.
    pub timers: Vec<timers::Timer>,
    /// It was made by fork and has not started a program of its own yet.
    pub fresh: bool,
    /// Its limits (prlimit64): the soft and the hard one of each kind.
    pub limits: [[u64; 2]; LIMITS],
    /// Processor time of its threads that have ended, and of its children that it has waited for.
    pub cpu_gone: u64,
    pub cpu_children: u64,
    /// prctl: the signal it gets when its parent ends (0 = none), and two flags it keeps.
    pub pdeath: u32,
    /// What `nice` has given it: -20 to 19. It is told, and a child gets it, too.
    pub nice: i32,
    pub dumpable: bool,
    pub no_new_privs: bool,
}

impl Proc {
    /// Its name as text, for /proc and for the note of a full world.
    pub fn short_name(&self) -> String {
        name_as_text(&self.name)
    }
}

/// The name of a process or a thread as text: up to its first zero.
pub fn name_as_text(name: &[u8; 16]) -> String {
    let end = name.iter().position(|&c| c == 0).unwrap_or(15);
    String::from_utf8_lossy(&name[..end]).into_owned()
}

fn first_limits() -> [[u64; 2]; LIMITS] {
    let mut limits = [[NO_LIMIT_HERE; 2]; LIMITS];
    limits[RLIMIT_STACK] = [mem::STACK_ROOM, NO_LIMIT_HERE];
    limits[RLIMIT_CORE] = [0, NO_LIMIT_HERE];
    limits[RLIMIT_NOFILE] = [files::FDS_MOST as u64; 2];
    limits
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

    /// The number that the next process or thread gets: about how many there were (/proc/stat).
    pub fn newest(&self) -> Pid {
        self.next
    }

    /// The process `pid` as a thread sees it whose handle for process
    /// numbers is `table` (14.3): only a process of that table.
    pub fn seen(&self, table: u32, pid: Pid) -> Option<&Proc> {
        self.table.get(&pid).filter(|p| p.table == table)
    }

    /// A number that no process, thread, group or session has. They count
    /// upward and start again at 2 after 32,767, like on Linux.
    fn new_pid(&mut self, threads: &crate::core::Core) -> Pid {
        loop {
            let pid = self.next;
            self.next = if pid >= 32_767 { 2 } else { pid + 1 };
            let used = self.table.contains_key(&pid)
                || threads.thread(pid).is_some()
                || self.table.values().any(|p| p.pgid == pid || p.sid == pid);
            if !used {
                return pid;
            }
        }
    }
}

/// The handle for process numbers of thread `t` (14.3).
fn table_of(w: &World, t: Tid) -> u32 {
    w.core.thread(t).map_or(0, |thread| thread.tables.pids)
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
/// It leads a group and a session of its own. If it fails, the three open files are released.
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
    let born = crate::core::now(w);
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
        name: image.name,
        born,
        step: s.step,
        ended: None,
        pending: 0,
        infos: Vec::new(),
        in_vfork: false,
        pgid: pid,
        sid: pid,
        table: 0,
        exit_signal: SIGCHLD,
        stopped: 0,
        stop_told: false,
        continued: false,
        alarm: 0,
        alarm_every: 0,
        timers: Vec::new(),
        fresh: false,
        limits: first_limits(),
        cpu_gone: 0,
        cpu_children: 0,
        pdeath: 0,
        nice: 0,
        dumpable: true,
        no_new_privs: false,
    };
    w.procs.table.insert(pid, proc);
    files::proc_started(w, pid);
    if let Err(e) = crate::core::new_thread(w, pid, pid, None, image.rip, image.rsp) {
        end_process(w, pid, SIGKILL as i32);
        return Err(e);
    }
    if let Some(first) = w.core.thread_mut(pid) {
        first.name = image.name;
    }
    Ok(pid)
}

/// Takes a process out of the table for good, and its folder out of /proc.
fn forget(w: &mut World, pid: Pid) {
    w.procs.table.remove(&pid);
    files::proc_gone(w, pid);
}

/// Tells the parent of `pid` that its child has ended, stopped or gone on:
/// the signal `signal` with the child and its state in the details.
fn tell_parent(w: &mut World, parent: Pid, pid: Pid, signal: u32, code: i32, status: i32) {
    let info = Info {
        signal,
        code,
        pid,
        status,
        ..Info::default()
    };
    raise(w, parent, None, info);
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
    (proc.stopped, proc.alarm, proc.pending) = (0, 0, 0);
    proc.timers.clear();
    proc.infos.clear();
    let threads = core::mem::take(&mut proc.threads);
    let mut fds = core::mem::take(&mut proc.fds);
    let (space, parent, exit_signal) = (proc.space, proc.parent, proc.exit_signal);
    let mut cpu = 0;
    if threads.len() > 1 {
        files::threads_changed(w, pid);
    }
    for t in threads {
        // A lock in memory that it shares with other processes must not stay locked.
        let locks = w.core.thread(t).map_or(0, |thread| thread.robust_list);
        leave_locks(w, space, t, locks);
        cpu += w.core.thread(t).map_or(0, |thread| thread.cpu);
        crate::core::end_thread(w, t);
    }
    if let Some(proc) = w.procs.get_mut(pid) {
        proc.cpu_gone += cpu;
    }
    fds.close_all(w, pid);
    mem::release(w, space);
    // Its children are handed on to the world kernel. Those that have ended
    // already are forgotten: nobody will ask for them. One that asked to be
    // told (prctl) gets its signal.
    for child in w.procs.pids() {
        let Some(c) = w.procs.get_mut(child).filter(|c| c.parent == pid) else {
            continue;
        };
        c.parent = KERNEL_PID;
        let (gone, wish) = (c.ended.is_some(), c.pdeath);
        if gone {
            forget(w, child);
        } else if wish != 0 {
            raise(w, child, None, Info::from(wish, pid));
        }
    }
    if parent == KERNEL_PID {
        // Nobody will ask for it with wait4. The hand hears about every one.
        forget(w, pid);
        hand::ended(w, pid, status);
    } else {
        // A parent that ignores SIGCHLD, or asked for it with SA_NOCLDWAIT,
        // does not want to wait for its children: they are forgotten at once.
        let action = w
            .procs
            .get(parent)
            .map(|p| p.actions[SIGCHLD as usize])
            .unwrap_or_default();
        if action.handler == SIG_IGN || action.flags & SA_NOCLDWAIT != 0 {
            forget(w, pid);
        }
        if exit_signal != 0 {
            let (code, what) = if status & 0x7F == 0 {
                (CLD_EXITED, (status >> 8) & 0xFF)
            } else {
                (CLD_KILLED, status & 0x7F)
            };
            tell_parent(w, parent, pid, exit_signal, code, what);
        }
    }
    crate::core::changed(w);
}

/// True if the parent of a process wants to hear when a child stops or goes on.
fn parent_hears_stops(w: &World, parent: Pid) -> bool {
    w.procs
        .get(parent)
        .is_some_and(|p| p.actions[SIGCHLD as usize].flags & SA_NOCLDSTOP == 0)
}

/// Stops a process: none of its threads runs until SIGCONT comes. core.rs calls this.
pub fn stop(w: &mut World, pid: Pid, signal: u32) {
    let Some(proc) = w
        .procs
        .get_mut(pid)
        .filter(|p| p.ended.is_none() && p.stopped == 0)
    else {
        return;
    };
    (proc.stopped, proc.stop_told, proc.continued) = (signal, false, false);
    let parent = proc.parent;
    if parent_hears_stops(w, parent) {
        tell_parent(w, parent, pid, SIGCHLD, CLD_STOPPED, signal as i32);
    }
    crate::core::changed(w);
}

/// Lets a stopped process go on (SIGCONT). core.rs calls this.
pub fn resume(w: &mut World, pid: Pid) {
    let Some(proc) = w.procs.get_mut(pid).filter(|p| p.stopped != 0) else {
        return;
    };
    (proc.stopped, proc.continued) = (0, true);
    let parent = proc.parent;
    if parent_hears_stops(w, parent) {
        tell_parent(w, parent, pid, SIGCHLD, CLD_CONTINUED, SIGCONT as i32);
    }
    // Its waiting calls run again, and their times count again.
    crate::core::look_soon(w);
    crate::core::changed(w);
}

/// True for the signals that end a process when it has not said what to do with them.
pub fn ends_by_default(signal: u32) -> bool {
    use crate::core::ByDefault;
    matches!(
        crate::core::by_default(signal),
        ByDefault::End | ByDefault::Core
    )
}

/// Sends a signal to a process, as the world kernel itself: SIGKILL ends it
/// at once, SIGSTOP stops it, SIGCONT lets it go on. Every other signal is
/// noted, and core.rs acts on it when a thread of the process can take it
/// (`core::take_signal`): nothing, the end of the process, or its handler.
pub fn signal_process(w: &mut World, pid: Pid, signal: u32) {
    raise(w, pid, None, Info::from(signal, 0));
}

/// Sends a signal to one thread (for example SIGPIPE to the writer of a pipe).
pub fn signal_thread(w: &mut World, t: Tid, signal: u32) {
    let pid = w.pid_of(t);
    raise(w, pid, Some(t), Info::from(signal, pid));
}

/// The processor time that a process has used: its threads, and those that have ended.
pub fn cpu_of(w: &World, pid: Pid) -> u64 {
    let Some(proc) = w.procs.get(pid) else {
        return 0;
    };
    let running: u64 = proc
        .threads
        .iter()
        .filter_map(|t| w.core.thread(*t))
        .map(|thread| thread.cpu)
        .sum();
    proc.cpu_gone + running
}

// ---------------------------------------------------------------------------
// Numbers and small facts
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
/// The handle `users` of the thread names the table of users (14.3); version
/// 1 has table 0 only, and in it there is user 0 only.
pub fn sys_getuid(w: &mut World, t: Tid, _a: &[u64; 6]) -> Res {
    match w.core.thread(t).map(|thread| thread.tables.users) {
        Some(0) => Ok(0),
        _ => Err(ESRCH),
    }
}

/// getgroups: user 0 is in group 0 and in no other.
pub fn sys_getgroups(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    let (room, at) = (a[0] as i32, a[1]);
    if room < 0 {
        return Err(EINVAL);
    }
    if room > 0 {
        let space = w.space_of(t)?;
        mem::write(w, space, at, &0u32)?;
    }
    Ok(1)
}

pub fn sys_set_tid_address(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    w.core.thread_mut(t).ok_or(ESRCH)?.clear_tid = a[0];
    Ok(t as i64)
}

/// set_robust_list: the list of locks that the thread holds. It is looked at
/// when the thread ends (`leave_locks`).
pub fn sys_set_robust_list(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    if a[1] != 24 {
        return Err(EINVAL);
    }
    w.core.thread_mut(t).ok_or(ESRCH)?.robust_list = a[0];
    Ok(0)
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
    // The host name belongs to the table that the handle `uts` names (14.3). There is table 0 only.
    let host: &[u8] = match w.core.thread(t).map(|thread| thread.tables.uts) {
        Some(0) => b"pilot",
        _ => return Err(ESRCH),
    };
    let fields: [&[u8]; 6] = [
        b"Linux",
        host,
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

/// prlimit64: the limits of a process. They are kept, shown and handed on
/// to children. A world holds a process only to the limit of open files
/// (`files::FDS_MOST`), so that one cannot be raised above it.
pub fn sys_prlimit64(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    let (pid, what, new, old) = (a[0] as Pid, a[1] as usize, a[2], a[3]);
    let pid = if pid == 0 { w.pid_of(t) } else { pid };
    if what >= LIMITS {
        return Err(EINVAL);
    }
    let space = w.space_of(t)?;
    let before = w.procs.seen(table_of(w, t), pid).ok_or(ESRCH)?.limits[what];
    if new != 0 {
        let wanted: [u64; 2] = mem::read(w, space, new)?;
        if wanted[0] > wanted[1] {
            return Err(EINVAL);
        }
        if what == RLIMIT_NOFILE && wanted[1] > files::FDS_MOST as u64 {
            return Err(EPERM);
        }
        w.procs.get_mut(pid).ok_or(ESRCH)?.limits[what] = wanted;
    }
    if old != 0 {
        mem::write(w, space, old, &before)?;
    }
    Ok(0)
}

pub fn sys_prctl(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    const PR_SET_PDEATHSIG: u64 = 1;
    const PR_GET_PDEATHSIG: u64 = 2;
    const PR_GET_DUMPABLE: u64 = 3;
    const PR_SET_DUMPABLE: u64 = 4;
    const PR_SET_NAME: u64 = 15;
    const PR_GET_NAME: u64 = 16;
    const PR_CAPBSET_READ: u64 = 23;
    const PR_SET_NO_NEW_PRIVS: u64 = 38;
    const PR_GET_NO_NEW_PRIVS: u64 = 39;
    let pid = w.pid_of(t);
    let space = w.space_of(t)?;
    match a[0] {
        PR_SET_PDEATHSIG if a[1] > 64 => Err(EINVAL),
        PR_SET_PDEATHSIG => {
            w.procs.get_mut(pid).ok_or(ESRCH)?.pdeath = a[1] as u32;
            Ok(0)
        }
        PR_GET_PDEATHSIG => {
            let wish = w.procs.get(pid).ok_or(ESRCH)?.pdeath;
            mem::write(w, space, a[1], &wish).map(|()| 0)
        }
        // Whether Linux would write the memory of the process into a file when
        // it crashes. A world writes no such files, so keeping the flag is all.
        PR_GET_DUMPABLE => Ok(w.procs.get(pid).ok_or(ESRCH)?.dumpable as i64),
        PR_SET_DUMPABLE if a[1] > 1 => Err(EINVAL),
        PR_SET_DUMPABLE => {
            w.procs.get_mut(pid).ok_or(ESRCH)?.dumpable = a[1] == 1;
            Ok(0)
        }
        PR_SET_NAME => {
            // Up to 15 bytes; read no further than the text goes.
            let mut name = [0u8; 16];
            for (i, place) in name.iter_mut().enumerate().take(15) {
                let mut byte = [0u8];
                mem::get(w, space, a[1] + i as u64, &mut byte)?;
                if byte[0] == 0 {
                    break;
                }
                *place = byte[0];
            }
            w.core.thread_mut(t).ok_or(ESRCH)?.name = name;
            if t == pid {
                w.procs.get_mut(pid).ok_or(ESRCH)?.name = name;
            }
            Ok(0)
        }
        PR_GET_NAME => {
            let text = w.core.thread(t).ok_or(ESRCH)?.name;
            mem::put(w, space, a[1], &text)?;
            Ok(0)
        }
        // User 0 in a world may do everything: every right that Linux knows (0 to 40) is there.
        PR_CAPBSET_READ if a[1] <= 40 => Ok(1),
        PR_CAPBSET_READ => Err(EINVAL),
        // "Never give this process more rights through execve." A world has no
        // program that gives rights, so keeping the flag is all there is to do.
        PR_SET_NO_NEW_PRIVS if a[1] != 1 || a[2] != 0 => Err(EINVAL),
        PR_SET_NO_NEW_PRIVS => {
            w.procs.get_mut(pid).ok_or(ESRCH)?.no_new_privs = true;
            Ok(0)
        }
        PR_GET_NO_NEW_PRIVS => Ok(w.procs.get(pid).ok_or(ESRCH)?.no_new_privs as i64),
        other => {
            calls::refused_code(w, "prctl", other);
            Err(EINVAL)
        }
    }
}

/// capget: the rights of a process. User 0 in a world has all of them (8.3).
pub fn sys_capget(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    const V1: u32 = 0x1998_0330;
    const V2: u32 = 0x2007_1026;
    const V3: u32 = 0x2008_0522;
    let (head_at, data_at) = (a[0], a[1]);
    let space = w.space_of(t)?;
    let [version, pid]: [u32; 2] = mem::read(w, space, head_at)?;
    let sets = match version {
        V1 => 1,
        V2 | V3 => 2,
        _ => {
            // An unknown version: tell the one to use. A call without room for data only asks for that.
            mem::write(w, space, head_at, &V3)?;
            return if data_at == 0 { Ok(0) } else { Err(EINVAL) };
        }
    };
    if pid != 0 && w.procs.seen(table_of(w, t), pid).is_none() && w.core.thread(pid).is_none() {
        return Err(ESRCH);
    }
    if data_at != 0 {
        // For each half of the 41 rights: in force, allowed, handed on by execve.
        let all: [[u32; 3]; 2] = [[u32::MAX, u32::MAX, 0], [0x1FF, 0x1FF, 0]];
        for (i, set) in all.iter().take(sets).enumerate() {
            mem::write(w, space, data_at + 12 * i as u64, set)?;
        }
    }
    Ok(0)
}

/// sched_getaffinity: a world has one processor (version 1, section 1).
pub fn sys_sched_getaffinity(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    let (who, len, at) = (a[0] as Tid, a[1], a[2]);
    if who != 0 && w.core.thread(who).is_none() {
        return Err(ESRCH);
    }
    if len < 8 || !len.is_multiple_of(8) {
        return Err(EINVAL);
    }
    let space = w.space_of(t)?;
    mem::write(w, space, at, &1u64)?;
    Ok(8)
}

/// `struct rusage` of Linux, 144 bytes.
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Rusage {
    utime: Timeval,
    stime: Timeval,
    maxrss: i64,
    rest: [i64; 13],
}

fn timeval(ns: u64) -> Timeval {
    Timeval {
        sec: (ns / 1_000_000_000) as i64,
        usec: (ns % 1_000_000_000 / 1000) as i64,
    }
}

/// getrusage: the processor time that the caller has used (all of it counts
/// as time of the program), and how much memory it holds.
pub fn sys_getrusage(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    const RUSAGE_SELF: i32 = 0;
    const RUSAGE_CHILDREN: i32 = -1;
    const RUSAGE_THREAD: i32 = 1;
    let pid = w.pid_of(t);
    let space = w.space_of(t)?;
    let cpu = match a[0] as i32 {
        RUSAGE_SELF => cpu_of(w, pid),
        RUSAGE_CHILDREN => w.procs.get(pid).ok_or(ESRCH)?.cpu_children,
        RUSAGE_THREAD => w.core.thread(t).ok_or(ESRCH)?.cpu,
        _ => return Err(EINVAL),
    };
    let resident = mem::with(w, space, |m, _| m.resident()).unwrap_or(0);
    let usage = Rusage {
        utime: timeval(cpu),
        maxrss: if a[0] as i32 == RUSAGE_CHILDREN {
            0
        } else {
            resident as i64 * 4 // in kB
        },
        ..Rusage::default()
    };
    mem::write(w, space, a[1], &usage).map(|()| 0)
}

/// `struct sysinfo` of Linux, 112 bytes.
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct SysInfo {
    uptime: i64,
    loads: [u64; 3],
    total_ram: u64,
    free_ram: u64,
    shared_ram: u64,
    buffer_ram: u64,
    total_swap: u64,
    free_swap: u64,
    procs: u16,
    pad: [u16; 3],
    total_high: u64,
    free_high: u64,
    unit: u32,
    pad2: u32,
}

/// sysinfo: how long the world has run, its pages, its processes.
pub fn sys_sysinfo(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    let info = SysInfo {
        uptime: (crate::core::now(w) / 1_000_000_000) as i64,
        total_ram: w.mem.pages.total() as u64,
        free_ram: w.mem.pages.free() as u64,
        procs: w.core.tids().len().min(u16::MAX as usize) as u16,
        unit: 4096,
        ..SysInfo::default()
    };
    let space = w.space_of(t)?;
    mem::write(w, space, a[0], &info).map(|()| 0)
}

// ---------------------------------------------------------------------------
// The end of a thread and of a process
// ---------------------------------------------------------------------------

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
    leave(w, t);
    Err(GONE)
}

/// One thread of several ends. What it asked for with set_tid_address and
/// CLONE_CHILD_CLEARTID is done: its number in memory is set to 0, and one
/// waiter on that word is woken (that is how `pthread_join` hears of it).
fn leave(w: &mut World, t: Tid) {
    let pid = w.pid_of(t);
    let Ok(space) = w.space_of(t) else { return };
    let Some(thread) = w.core.thread(t) else {
        return;
    };
    let (clear_tid, locks, cpu) = (thread.clear_tid, thread.robust_list, thread.cpu);
    leave_locks(w, space, t, locks);
    if let Some(proc) = w.procs.get_mut(pid) {
        proc.threads.retain(|&other| other != t);
        proc.cpu_gone += cpu;
    }
    crate::core::end_thread(w, t);
    files::threads_changed(w, pid);
    if clear_tid != 0 && mem::write(w, space, clear_tid, &0u32).is_ok() {
        let word = futex_word(w, space, clear_tid, 0);
        futex_wake(w, space, word, 1, u32::MAX);
    }
    crate::core::changed(w);
}

/// The locks that an ending thread still holds (set_robust_list): each is
/// marked "its owner died", and one waiter is woken. The list lies in the
/// memory of the program, so every step is checked and the walk is limited.
fn leave_locks(w: &mut World, space: Space, t: Tid, head: u64) {
    const OWNER_DIED: u32 = 0x4000_0000;
    const WAITERS: u32 = 0x8000_0000;
    if head == 0 {
        return;
    }
    // The head: the first entry, where the lock word lies in an entry, and
    // an entry that was just being taken or given back.
    let Ok([first, offset, pending]) = mem::read::<[u64; 3]>(w, space, head) else {
        return;
    };
    let give_up = |w: &mut World, entry: u64| {
        let at = (entry & !1).wrapping_add(offset);
        let Ok(word) = mem::read::<u32>(w, space, at) else {
            return;
        };
        if word & 0x3FFF_FFFF != t {
            return;
        }
        if mem::write(w, space, at, &(word & WAITERS | OWNER_DIED)).is_ok() && word & WAITERS != 0 {
            let word = futex_word(w, space, at, 0);
            futex_wake(w, space, word, 1, u32::MAX);
        }
    };
    let mut entry = first;
    for _ in 0..2048 {
        if entry & !1 == head || entry == 0 {
            break;
        }
        // Read the way on first: the owner of the lock may free the entry once it is woken.
        let next = mem::read::<u64>(w, space, entry & !1);
        if entry != pending {
            give_up(w, entry);
        }
        match next {
            Ok(next) => entry = next,
            Err(_) => break,
        }
    }
    if pending != 0 {
        give_up(w, pending);
    }
}

// ---------------------------------------------------------------------------
// execve, clone, vfork
// ---------------------------------------------------------------------------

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
    proc.threads.clear();
    proc.threads.push(pid);
    proc.exe = image.exe;
    proc.name = image.name;
    proc.args = argv;
    proc.dumpable = true;
    proc.fresh = false;
    proc.timers.clear(); // an alarm stays set, a timer of timer_create does not
    // Signals with a handler go back to the default; ignored ones stay ignored.
    for action in proc.actions.iter_mut().filter(|a| a.handler != SIG_IGN) {
        *action = SigAction::default();
    }
    let mut fds = core::mem::take(&mut proc.fds);
    let mut cpu = 0;
    for other in others {
        cpu += w.core.thread(other).map_or(0, |thread| thread.cpu);
        crate::core::end_thread(w, other);
    }
    // The thread that called is the first and only thread now, with the number of the process.
    crate::core::renumber_thread(w, t, pid);
    fds.close_on_exec(w, pid);
    mem::release(w, space);
    let new_space = mem::add(w, image.memory);
    let proc = w.procs.get_mut(pid).ok_or(ESRCH)?;
    proc.fds = fds;
    proc.space = new_space;
    proc.cpu_gone += cpu;
    proc.in_vfork = false; // a parent that waits in vfork goes on now
    files::proc_changed(w, pid);
    crate::core::restart_thread(w, pid, image.rip, image.rsp);
    if let Some(first) = w.core.thread_mut(pid) {
        first.name = image.name;
    }
    crate::core::changed(w);
    Err(GONE) // the registers are new; there is no rax to fill
}

const CLONE_PIDFD: u64 = 0x1000;
const CLONE_DETACHED: u64 = 0x40_0000;
const CLONE_UNTRACED: u64 = 0x80_0000;
const CLONE_IO: u64 = 0x8000_0000;
/// What makes a thread: it shares all of these with its maker.
const AS_THREAD: u64 = CLONE_VM | CLONE_FS | CLONE_FILES | CLONE_SIGHAND | CLONE_THREAD;
/// The flags that this world kernel knows what to do with. The low byte is the signal for the parent.
const CLONE_KNOWN: u64 = 0xFF
    | AS_THREAD
    | CLONE_VFORK
    | CLONE_PARENT
    | CLONE_SYSVSEM
    | CLONE_SETTLS
    | CLONE_PARENT_SETTID
    | CLONE_CHILD_CLEARTID
    | CLONE_CHILD_SETTID
    | CLONE_DETACHED
    | CLONE_UNTRACED
    | CLONE_IO;

pub fn sys_clone(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    let (flags, stack, tls) = (a[0], a[1], a[4]);
    // The pidfd calls are refused whole, and this flag belongs to them (8.4).
    // Tables of one's own (namespaces) and tracing do not exist in version 1.
    let unknown = flags & (!CLONE_KNOWN | CLONE_PIDFD);
    if unknown != 0 {
        calls::refused_code(w, "clone", unknown);
        return Err(EINVAL);
    }
    if flags & CLONE_SETTLS != 0 && tls >= USER_TOP {
        return Err(EPERM);
    }
    let shared = flags & AS_THREAD;
    if shared == AS_THREAD {
        return thread(w, t, a);
    }
    if shared & !CLONE_VM != 0 {
        // Some of "the folder, the file numbers, the handlers", but not a
        // thread: a `Proc` holds these as one and cannot share them one by one.
        calls::refused_code(w, "clone", shared);
        return Err(EINVAL);
    }
    let share = flags & CLONE_VM != 0;
    if flags & CLONE_VFORK != 0 {
        // The C library starts programs this way (posix_spawn, system, popen):
        // a child in the same memory, and the parent waits. That is vfork with a stack.
        vfork(w, t, stack, a, share)
    } else {
        fork(w, t, stack, a, share, false)
    }
}

/// fork: the old name of a clone that shares nothing. musl uses it.
pub fn sys_fork(w: &mut World, t: Tid, _a: &[u64; 6]) -> Res {
    fork(w, t, 0, &[SIGCHLD as u64, 0, 0, 0, 0, 0], false, false)
}

pub fn sys_vfork(w: &mut World, t: Tid, _a: &[u64; 6]) -> Res {
    vfork(w, t, 0, &[SIGCHLD as u64, 0, 0, 0, 0, 0], true)
}

/// A new thread of the caller's process (8.5): its own registers, stack and
/// thread pointer; everything else is that of the process.
fn thread(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    let (flags, stack, parent_tid, child_tid, tls) = (a[0], a[1], a[2], a[3], a[4]);
    let pid = w.pid_of(t);
    let space = w.space_of(t)?;
    let tid = w.procs.new_pid(&w.core);
    // The maker learns the number through its memory before the thread exists,
    // so a bad address fails the call and nothing is left over.
    if flags & CLONE_PARENT_SETTID != 0 {
        mem::write(w, space, parent_tid, &tid)?;
    }
    if flags & CLONE_CHILD_SETTID != 0 {
        mem::write(w, space, child_tid, &tid)?;
    }
    crate::core::new_thread(w, pid, tid, Some(t), 0, stack)?;
    if flags & CLONE_SETTLS != 0 {
        crate::core::frame(w, tid).fs_base = tls;
    }
    let new = w.core.thread_mut(tid).ok_or(ESRCH)?;
    // A thread starts without a second stack for handlers, as on Linux.
    new.alt = crate::core::AltStack::default();
    if flags & CLONE_CHILD_CLEARTID != 0 {
        new.clear_tid = child_tid;
    }
    files::threads_changed(w, pid);
    Ok(tid as i64)
}

/// vfork: the child runs in the memory of its parent (`share`), and the
/// calling thread waits until the child calls execve or ends.
///
/// A call that must act before it waits writes that into the thread's note
/// (8.2, the restart rule): the first run makes the child and notes its pid.
/// Every later run only looks whether the child still borrows the memory.
fn vfork(w: &mut World, t: Tid, stack: u64, a: &[u64; 6], share: bool) -> Res {
    let noted = w.core.thread(t).ok_or(ESRCH)?.note.value as Pid;
    let child = if noted != 0 {
        noted
    } else {
        let child = fork(w, t, stack, a, share, true)? as Pid;
        let thread = w.core.thread_mut(t).ok_or(ESRCH)?;
        thread.note.set = true;
        thread.note.until = NO_LIMIT;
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
/// With `share`, the memory is not copied: the child uses that of its maker.
/// With `lends`, the maker waits until the child has its own program (vfork).
fn fork(w: &mut World, t: Tid, stack: u64, a: &[u64; 6], share: bool, lends: bool) -> Res {
    let (flags, parent_tid, child_tid, tls) = (a[0], a[2], a[3], a[4]);
    let pid = w.pid_of(t);
    let space = w.space_of(t)?;
    // The child has the name of the thread that made it.
    let (table, name) = w.core.thread(t).map_or((0, [0; 16]), |thread| {
        (thread.tables.pids_for_children, thread.name)
    });
    let born = crate::core::now(w);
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
        // CLONE_PARENT: a sister of the caller, not a child.
        parent: if flags & CLONE_PARENT != 0 {
            parent.parent
        } else {
            pid
        },
        space: child_space,
        fds,
        fs: parent.fs,
        actions: parent.actions,
        threads: Vec::new(),
        exe: parent.exe.clone(),
        args: parent.args.clone(),
        name,
        born,
        step: parent.step,
        ended: None,
        pending: 0,
        infos: Vec::new(),
        in_vfork: lends,
        pgid: parent.pgid,
        sid: parent.sid,
        table,
        exit_signal: (flags & 0xFF) as u32,
        stopped: 0,
        stop_told: false,
        continued: false,
        alarm: 0,
        alarm_every: 0,
        timers: Vec::new(),
        fresh: true,
        limits: parent.limits,
        cpu_gone: 0,
        cpu_children: 0,
        pdeath: 0,
        nice: parent.nice,
        dumpable: parent.dumpable,
        no_new_privs: parent.no_new_privs,
    };
    w.procs.table.insert(child, proc);
    files::proc_started(w, child);
    // 4. The thread: the registers of the caller, with 0 as the result of the call (core.rs).
    if let Err(e) = crate::core::new_thread(w, child, child, Some(t), 0, stack) {
        w.procs.get_mut(child).unwrap().parent = KERNEL_PID;
        end_process(w, child, SIGKILL as i32);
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

// ---------------------------------------------------------------------------
// wait4, kill
// ---------------------------------------------------------------------------

const WCONTINUED: u32 = 8;
const WNOTHREAD: u32 = 0x2000_0000;
const WALL: u32 = 0x4000_0000;
const WCLONE: u32 = 0x8000_0000;

/// What there is to tell about a child.
#[derive(Clone, Copy)]
enum News {
    /// It has ended; the status as wait4 gives it.
    Ended(i32),
    /// It was stopped by this signal.
    Stopped(u32),
    /// It was let go on.
    Continued,
}

/// The first child of the caller that has news. `which` chooses: -1: any
/// child; 0: one of the caller's group; n: that child; -n: one of group n.
/// ECHILD if there is no such child at all.
fn child_to_tell(
    w: &World,
    t: Tid,
    which: i32,
    ended: bool,
    options: u32,
) -> Result<Option<(Pid, News)>, Errno> {
    let pid = w.pid_of(t);
    let group = w.procs.get(pid).ok_or(ESRCH)?.pgid;
    let fits = |p: &Proc| {
        p.parent == pid
            && match which {
                -1 => true,
                0 => p.pgid == group,
                n if n > 0 => p.pid == n as Pid,
                n => p.pgid == n.unsigned_abs(),
            }
    };
    let mut any = false;
    for c in w.procs.table.values().filter(|c| fits(c)) {
        any = true;
        let news = if let Some(status) = c.ended {
            ended.then_some(News::Ended(status))
        } else if c.stopped != 0 && !c.stop_told && options & WUNTRACED != 0 {
            Some(News::Stopped(c.stopped))
        } else if c.continued && options & WCONTINUED != 0 {
            Some(News::Continued)
        } else {
            None
        };
        if let Some(news) = news {
            return Ok(Some((c.pid, news)));
        }
    }
    if any { Ok(None) } else { Err(ECHILD) }
}

/// The processor time of a child and of the children it has waited for, as `struct rusage`.
fn write_usage(w: &mut World, space: Space, at: u64, child: Pid) -> Result<(), Errno> {
    let cpu = cpu_of(w, child) + w.procs.get(child).map_or(0, |c| c.cpu_children);
    let usage = Rusage {
        utime: timeval(cpu),
        ..Rusage::default()
    };
    mem::write(w, space, at, &usage)
}

/// The parent has heard the news. A child that has ended is gone now; each
/// stop and each going on is told once.
fn told(w: &mut World, t: Tid, child: Pid, news: News) {
    match news {
        News::Ended(_) => {
            let cpu = cpu_of(w, child) + w.procs.get(child).map_or(0, |c| c.cpu_children);
            forget(w, child);
            let pid = w.pid_of(t);
            if let Some(proc) = w.procs.get_mut(pid) {
                proc.cpu_children += cpu;
            }
        }
        News::Stopped(_) => {
            if let Some(c) = w.procs.get_mut(child) {
                c.stop_told = true;
            }
        }
        News::Continued => {
            if let Some(c) = w.procs.get_mut(child) {
                c.continued = false;
            }
        }
    }
}

/// wait4: the status of a child that has ended, or, if asked for, of one
/// that was stopped (WUNTRACED) or let go on (WCONTINUED).
pub fn sys_wait4(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    let (which, status_at, options, usage_at) = (a[0] as i32, a[1], a[2] as u32, a[3]);
    if options & !(WNOHANG | WUNTRACED | WCONTINUED | WNOTHREAD | WALL | WCLONE) != 0 {
        return Err(EINVAL);
    }
    let space = w.space_of(t)?;
    let Some((child, news)) = child_to_tell(w, t, which, true, options)? else {
        // The restart rule (8.2): nothing has changed; the call runs again when a child ends.
        return if options & WNOHANG != 0 {
            Ok(0)
        } else {
            Err(WAIT)
        };
    };
    if status_at != 0 {
        let status = match news {
            News::Ended(status) => status,
            News::Stopped(signal) => 0x7F | (signal as i32) << 8,
            News::Continued => 0xFFFF,
        };
        mem::write(w, space, status_at, &status)?;
    }
    if usage_at != 0 {
        write_usage(w, space, usage_at, child)?;
    }
    told(w, t, child, news);
    Ok(child as i64)
}

/// kill: a signal for a process (n), for the caller's group (0), for every
/// process but the caller (-1), or for group n (-n). Signal 0 only asks
/// whether there is such a process.
pub fn sys_kill(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    let (which, signal) = (a[0] as i32, a[1] as u32);
    if signal > 64 {
        return Err(EINVAL);
    }
    let pid = w.pid_of(t);
    let table = table_of(w, t);
    let group = w.procs.get(pid).ok_or(ESRCH)?.pgid;
    let targets: Vec<Pid> = w
        .procs
        .table
        .values()
        .filter(|p| p.table == table)
        .filter(|p| match which {
            n if n > 0 => p.pid == n as Pid,
            0 => p.pgid == group,
            -1 => p.pid != pid,
            n => p.pgid == n.unsigned_abs(),
        })
        .map(|p| p.pid)
        .collect();
    if targets.is_empty() {
        return Err(ESRCH);
    }
    if signal != 0 {
        // The caller itself comes last: it may be gone afterwards.
        for &target in targets.iter().filter(|&&target| target != pid) {
            raise(w, target, None, Info::from(signal, pid));
        }
        if targets.contains(&pid) {
            raise(w, pid, None, Info::from(signal, pid));
        }
    }
    // The caller itself may be gone now.
    if w.core.thread(t).is_none() {
        Err(GONE)
    } else {
        Ok(0)
    }
}

/// tgkill: a signal for one thread of one process.
pub fn sys_tgkill(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    let (pid, tid, signal) = (a[0] as i32, a[1] as i32, a[2] as u32);
    if pid <= 0 || tid <= 0 || signal > 64 {
        return Err(EINVAL);
    }
    to_thread(w, t, Some(pid as Pid), tid as Tid, signal)
}

/// tkill: the old form of tgkill, without the number of the process.
pub fn sys_tkill(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    let (tid, signal) = (a[0] as i32, a[1] as u32);
    if tid <= 0 || signal > 64 {
        return Err(EINVAL);
    }
    to_thread(w, t, None, tid as Tid, signal)
}

fn to_thread(w: &mut World, t: Tid, pid: Option<Pid>, tid: Tid, signal: u32) -> Res {
    let sender = w.pid_of(t);
    let owner = w.core.thread(tid).map(|thread| thread.pid).ok_or(ESRCH)?;
    let seen = w.procs.seen(table_of(w, t), owner).is_some();
    if !seen || pid.is_some_and(|pid| pid != owner) {
        return Err(ESRCH);
    }
    if signal != 0 {
        let info = Info {
            signal,
            code: SI_TKILL,
            pid: sender,
            ..Info::default()
        };
        raise(w, owner, Some(tid), info);
    }
    if w.core.thread(t).is_none() {
        Err(GONE)
    } else {
        Ok(0)
    }
}

// ---------------------------------------------------------------------------
// futex
// ---------------------------------------------------------------------------

const FUTEX_REQUEUE: u32 = 3;
const FUTEX_CMP_REQUEUE: u32 = 4;
const FUTEX_WAKE_BITSET: u32 = 10;

/// What a futex call does, without the two flags.
fn futex_op(op: u32) -> u32 {
    op & !(FUTEX_PRIVATE | FUTEX_CLOCK_REALTIME)
}

pub fn sys_futex(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    let (at, op, value, at2, value3) = (a[0], a[1] as u32, a[2] as u32, a[4], a[5] as u32);
    let what = futex_op(op);
    let space = w.space_of(t)?;
    let known = [
        FUTEX_WAIT,
        FUTEX_WAKE,
        FUTEX_REQUEUE,
        FUTEX_CMP_REQUEUE,
        FUTEX_WAIT_BITSET,
        FUTEX_WAKE_BITSET,
    ];
    // An absolute time on the date's clock goes with the two kinds of waiting only.
    let clock_fits =
        op & FUTEX_CLOCK_REALTIME == 0 || what == FUTEX_WAIT || what == FUTEX_WAIT_BITSET;
    if !known.contains(&what) || !clock_fits {
        // The other kinds (locks that hand on priority, WAKE_OP) are not built.
        calls::refused_code(w, "futex", op as u64);
        return Err(ENOSYS);
    }
    if !at.is_multiple_of(4) {
        return Err(EINVAL);
    }
    let word = futex_word(w, space, at, op);
    match what {
        FUTEX_WAIT | FUTEX_WAIT_BITSET => futex_wait(w, t, space, a, word),
        FUTEX_WAKE => Ok(futex_wake(w, space, word, value, u32::MAX) as i64),
        FUTEX_WAKE_BITSET if value3 == 0 => Err(EINVAL),
        FUTEX_WAKE_BITSET => Ok(futex_wake(w, space, word, value, value3) as i64),
        _ => {
            // REQUEUE: wake `value` waiters and let up to `a[3]` more wait on the second word instead.
            if !at2.is_multiple_of(4) {
                return Err(EINVAL);
            }
            if what == FUTEX_CMP_REQUEUE && mem::read::<u32>(w, space, at)? != value3 {
                return Err(EAGAIN);
            }
            let to = futex_word(w, space, at2, op);
            let woken = futex_wake(w, space, word, value, u32::MAX);
            let mut moved = 0;
            for waiter in futex_waiters(w, space, word, u32::MAX) {
                if moved >= a[3] as u32 {
                    break;
                }
                if let Some(thread) = w.core.thread_mut(waiter) {
                    thread.note.value = to;
                    moved += 1;
                }
            }
            // Linux counts both for both kinds, whatever the manual says of the first.
            Ok((woken + moved) as i64)
        }
    }
}

/// This bit marks a word in memory that processes share. No address has it.
const SHARED_WORD: u64 = 1 << 63;

/// Which word a futex call means: the address, in the memory of the caller.
/// In memory that processes share it is the place in world memory, so that
/// each of them means the same word, wherever its own memory shows it.
fn futex_word(w: &mut World, space: Space, at: u64, op: u32) -> u64 {
    let shared = match op & FUTEX_PRIVATE {
        0 => mem::shared_place(w, space, at),
        _ => None,
    };
    shared.map_or(at, |place| SHARED_WORD | place)
}

/// FUTEX_WAIT and FUTEX_WAIT_BITSET: sleeps while the word at `a[0]` holds `a[2]`.
///
/// The restart rule (8.2). At its first run the call compares the word and
/// notes: until when it waits (on the world's own clock), and the word it
/// waits on. Then it waits. A wake marks the note as `woken`. Every later run
/// reads the note first: woken, the time is over, or wait on. It does not
/// compare the word again: the waker has changed it by then, and a wake that
/// has come must not turn into "try again".
fn futex_wait(w: &mut World, t: Tid, space: Space, a: &[u64; 6], word: u64) -> Res {
    let (at, op, value, time_at, bits) = (a[0], a[1] as u32, a[2] as u32, a[3], a[5] as u32);
    let what = futex_op(op);
    if !w.core.thread(t).ok_or(ESRCH)?.note.set {
        if what == FUTEX_WAIT_BITSET && bits == 0 {
            return Err(EINVAL);
        }
        if mem::read::<u32>(w, space, at)? != value {
            return Err(EAGAIN);
        }
        let limit = match time_at {
            0 => None,
            _ => {
                let time = crate::core::duration(&mem::read::<Timespec>(w, space, time_at)?)?;
                Some(if what == FUTEX_WAIT {
                    time // a length of time
                } else {
                    // A time of a clock: the date's, or the one that only counts.
                    let which = if op & FUTEX_CLOCK_REALTIME != 0 {
                        CLOCK_REALTIME
                    } else {
                        CLOCK_MONOTONIC
                    };
                    crate::core::time_left(w, t, which, time)?
                })
            }
        };
        crate::core::wait_until(w, t, limit);
        w.core.thread_mut(t).ok_or(ESRCH)?.note.value = word;
    }
    let note = w.core.thread(t).ok_or(ESRCH)?.note;
    if note.woken {
        Ok(0)
    } else if note.until != NO_LIMIT && crate::core::now(w) >= note.until {
        Err(ETIMEDOUT)
    } else {
        Err(WAIT)
    }
}

/// The threads that wait on this word (`futex_word`) and were not woken yet,
/// the one that waits longest first. A word that is not shared is one of the
/// memory `space`. `bits` chooses among those that wait with FUTEX_WAIT_BITSET.
fn futex_waiters(w: &mut World, space: Space, word: u64, bits: u32) -> Vec<Tid> {
    let mut waiters: Vec<(u64, Tid)> = Vec::new();
    for t in w.core.tids() {
        let Some(thread) = w.core.thread(t) else {
            continue;
        };
        let note = thread.note;
        let waits = thread.state == crate::core::State::Waiting
            && note.set
            && !note.woken
            && note.value == word
            && (word & SHARED_WORD != 0 || w.space_of(t) == Ok(space));
        if !waits {
            continue;
        }
        // The registers of a waiting thread are those of its call.
        let f = crate::core::frame(w, t);
        let op = futex_op(f.gpr[4] as u32);
        let own_bits = if op == FUTEX_WAIT_BITSET {
            f.gpr[9] as u32
        } else {
            u32::MAX
        };
        if f.gpr[0] == nr("futex")
            && (op == FUTEX_WAIT || op == FUTEX_WAIT_BITSET)
            && own_bits & bits != 0
        {
            waiters.push((note.order, t));
        }
    }
    waiters.sort_unstable();
    waiters.into_iter().map(|(_, t)| t).collect()
}

/// Wakes up to `most` threads that wait on this word. Gives how many.
/// The mark lies in the waiter's note, in world memory: it holds also if the
/// world is saved now and the waiter runs on another day.
fn futex_wake(w: &mut World, space: Space, word: u64, most: u32, bits: u32) -> u32 {
    let mut woken = 0;
    for waiter in futex_waiters(w, space, word, bits) {
        if woken >= most {
            break;
        }
        if let Some(thread) = w.core.thread_mut(waiter) {
            thread.note.woken = true;
            woken += 1;
        }
    }
    if woken > 0 {
        crate::core::changed(w);
    }
    woken
}
