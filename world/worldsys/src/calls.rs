//! calls.rs: the table from Linux call number to function (contract, 8.4).
//!
//! Owner: agent C (with core.rs, proc.rs, hand.rs, http.rs).
//!
//! Every call that section 8.4 names is in `TABLE`, with the group that the
//! contract puts it in and the function that answers it. The function lives
//! in the file that owns the call. A function that is not written yet is made
//! with `not_yet!` and answers -38.
//!
//! # What is counted (8.4)
//!
//! Every answer of -38 is counted by call number in `Calls.refused`: calls
//! that are not in the table, calls of the group `Never`, and calls whose
//! function is not written. A control code that a call which exists refuses
//! (an `ioctl` request, a `clone` flag, a socket family) is counted too, by
//! `refused_code(w, "ioctl", code)`. `/proc/pilot/refused` shows both, "so a
//! missing call is found in seconds": `refused_text` makes that text. It has
//! at most 1,000 lines; then one line says `more`.
//!
//! ```text
//! 334 12 rseq               a call: number, count, name ("?" if 8.4 does not name it)
//! ioctl 0x5401 3582         a control code: call, code, count
//! more
//! ```
//!
//! # The honest table
//!
//! A call that is not built answers -38 and is counted. No call answers
//! success without doing its work. Where "its work" is nothing in a world,
//! the function says why (see `sys_sync`).
//!
//! # The fifth group
//!
//! 8.4 lets a call that stands in none of its lists be built when a tested
//! program needs it, and names the ones that are, by the program that asked:
//! the shell and Node, servers in the world, and git, Python and the everyday
//! tools. They are the group `Beside`. A host test pins the list, so nothing
//! joins it by accident. The other test compares the four groups with the
//! four lists of the contract, word by word.
//!
//! # When the world kernel's own memory runs short
//!
//! The world kernel keeps its books in a heap of its own (lib.rs, `layout`).
//! If that heap were used up, the world kernel would stop with a panic and
//! the world would be broken. So calls that make something new (a process, a
//! thread, a pipe, an open file) are refused with ENOMEM while less than a
//! sixteenth of the heap is free. See `heap_is_low`.
//!
//! With log level 1 (see log.rs) every call is logged with its arguments and
//! its result, like `strace` does: `7.7 write[1](0x1, 0x4a2010, 0x6, 0x0) = 6`.

use crate::linux::{ENOMEM, ENOSYS, nr};
use crate::proc::{groups, timers};
use crate::{GONE, Res, Tid, WAIT, World, files, http, local, mem, pipes, proc};
use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::String;

/// The groups of section 8.4.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Group {
    /// One of the 55 calls that must answer correctly.
    Must,
    /// Also asked for; may answer -38 at first; to be added soon.
    Soon,
    /// Must stay at -38 in version 1, because programs then use the simple way.
    Never,
    /// Needed later for git, Python, gcc and Node's child programs.
    Later,
    /// In none of the four lists of 8.4, and answered all the same. See "The fifth group" above.
    Beside,
}

pub type Handler = fn(&mut World, Tid, &[u64; 6]) -> Res;

pub struct Entry {
    pub number: u64,
    pub name: &'static str,
    pub group: Group,
    pub run: Handler,
}

const fn e(name: &'static str, group: Group, run: Handler) -> Entry {
    Entry {
        number: nr(name),
        name,
        group,
        run,
    }
}

/// Always -38: for the calls that must stay refused.
fn refuse(_w: &mut World, _t: Tid, _a: &[u64; 6]) -> Res {
    Err(ENOSYS)
}

/// sync: "all changes that wait are written". In a world every byte of every
/// file lies in world memory already (8.6), and the floor saves the world as
/// a whole. Nothing waits to be written, so 0 is the true answer.
fn sys_sync(_w: &mut World, _t: Tid, _a: &[u64; 6]) -> Res {
    Ok(0)
}

use Group::{Beside, Later, Must, Never, Soon};

pub static TABLE: &[Entry] = &[
    // --- The 55 that must answer correctly ---
    // Shell and npm.
    e("arch_prctl", Must, crate::core::sys_arch_prctl),
    e("chdir", Must, files::sys_chdir),
    e("clone", Must, proc::sys_clone),
    e("close", Must, files::sys_close),
    e("execve", Must, proc::sys_execve),
    e("exit_group", Must, proc::sys_exit_group),
    e("fcntl", Must, files::sys_fcntl),
    e("fstat", Must, files::sys_fstat),
    e("futex", Must, proc::sys_futex),
    e("mkdir", Must, files::sys_mkdir),
    e("mmap", Must, mem::sys_mmap),
    e("mprotect", Must, mem::sys_mprotect),
    e("newfstatat", Must, files::sys_newfstatat),
    e("openat", Must, files::sys_openat),
    e("pipe2", Must, pipes::sys_pipe2),
    e("pread64", Must, files::sys_pread64),
    e("read", Must, files::sys_read),
    e("readlink", Must, files::sys_readlink),
    e("rename", Must, files::sys_rename),
    e("rt_sigaction", Must, crate::core::sys_rt_sigaction),
    e("rt_sigprocmask", Must, crate::core::sys_rt_sigprocmask),
    e("rt_sigreturn", Must, crate::core::sys_rt_sigreturn),
    e("symlink", Must, files::sys_symlink),
    e("unlink", Must, files::sys_unlink),
    e("wait4", Must, proc::sys_wait4),
    e("write", Must, files::sys_write),
    // Shell only.
    e("clock_nanosleep", Must, crate::core::sys_clock_nanosleep),
    e("dup2", Must, files::sys_dup2),
    e("getdents64", Must, files::sys_getdents64),
    e("getpid", Must, proc::sys_getpid),
    e("kill", Must, proc::sys_kill),
    e("poll", Must, pipes::sys_poll),
    e("rmdir", Must, files::sys_rmdir),
    e("rt_sigsuspend", Must, crate::core::sys_rt_sigsuspend),
    // npm only.
    e("chmod", Must, files::sys_chmod),
    e("clock_gettime", Must, crate::core::sys_clock_gettime),
    e("connect", Must, local::sys_connect),
    e("epoll_create1", Must, pipes::sys_epoll_create1),
    e("epoll_ctl", Must, pipes::sys_epoll_ctl),
    e("epoll_pwait", Must, pipes::sys_epoll_pwait),
    e("eventfd2", Must, pipes::sys_eventfd2),
    e("exit", Must, proc::sys_exit),
    e("getcwd", Must, files::sys_getcwd),
    e("getrandom", Must, crate::core::sys_getrandom),
    e("getsockopt", Must, http::sys_getsockopt),
    e("gettimeofday", Must, crate::core::sys_gettimeofday),
    e("ioctl", Must, files::sys_ioctl),
    e("madvise", Must, mem::sys_madvise),
    e("munmap", Must, mem::sys_munmap),
    e("recvfrom", Must, http::sys_recvfrom),
    e("setsockopt", Must, http::sys_setsockopt),
    e("socket", Must, local::sys_socket),
    e("umask", Must, files::sys_umask),
    e("uname", Must, proc::sys_uname),
    e("vfork", Must, proc::sys_vfork),
    // --- Also asked for; may answer -38 at first ---
    e("access", Soon, files::sys_access),
    e("bind", Soon, local::sys_bind),
    e("brk", Soon, mem::sys_brk),
    e("capget", Soon, proc::sys_capget),
    e("clock_getres", Soon, crate::core::sys_clock_getres),
    e("getegid", Soon, proc::sys_getuid),
    e("geteuid", Soon, proc::sys_getuid),
    e("getgid", Soon, proc::sys_getuid),
    e("getgroups", Soon, proc::sys_getgroups),
    e("getppid", Soon, proc::sys_getppid),
    e("getsockname", Soon, http::sys_getsockname),
    e("gettid", Soon, proc::sys_gettid),
    e("getuid", Soon, proc::sys_getuid),
    e("lseek", Soon, files::sys_lseek),
    e("prctl", Soon, proc::sys_prctl),
    e("prlimit64", Soon, proc::sys_prlimit64),
    e("pwritev", Soon, files::sys_pwritev),
    e("readlinkat", Soon, files::sys_readlinkat),
    e("recvmsg", Soon, http::sys_recvmsg),
    e("sched_getaffinity", Soon, proc::sys_sched_getaffinity),
    e("sendfile", Soon, files::sys_sendfile),
    e("sendto", Soon, http::sys_sendto),
    e("set_robust_list", Soon, proc::sys_set_robust_list),
    e("set_tid_address", Soon, proc::sys_set_tid_address),
    e("statfs", Soon, files::sys_statfs),
    e("statx", Soon, files::sys_statx),
    e("time", Soon, crate::core::sys_time),
    // --- Must stay at -38 in version 1 ---
    e("clone3", Never, refuse),
    e("io_uring_setup", Never, refuse),
    e("io_uring_enter", Never, refuse),
    e("rseq", Never, refuse),
    // --- Needed later for git, Python, gcc and Node's child programs ---
    e("accept4", Later, local::sys_accept4),
    e("faccessat2", Later, files::sys_faccessat2),
    e("fadvise64", Later, files::sys_fadvise64),
    e("fchown", Later, files::sys_fchown),
    e("fdatasync", Later, files::sys_fdatasync),
    e("fsync", Later, files::sys_fsync),
    e("getpeername", Later, http::sys_getpeername),
    e("getpgrp", Later, groups::sys_getpgrp),
    e("getrusage", Later, proc::sys_getrusage),
    e("link", Later, files::sys_link),
    e("listen", Later, local::sys_listen),
    e("lstat", Later, files::sys_lstat),
    e("open", Later, files::sys_open),
    e("pwrite64", Later, files::sys_pwrite64),
    e("shutdown", Later, http::sys_shutdown),
    e("socketpair", Later, pipes::sys_socketpair),
    e("stat", Later, files::sys_stat),
    e("sysinfo", Later, proc::sys_sysinfo),
    e("writev", Later, files::sys_writev),
    // --- In none of the lists of 8.4; see "The fifth group" at the top ---
    e("accept", Beside, local::sys_accept),
    e("alarm", Beside, timers::sys_alarm),
    e("pause", Beside, crate::core::sys_pause),
    e("sched_yield", Beside, crate::core::sys_sched_yield),
    e("sendmsg", Beside, http::sys_sendmsg),
    e("sigaltstack", Beside, crate::core::sys_sigaltstack),
    e("sync", Beside, sys_sync),
    e("tgkill", Beside, proc::sys_tgkill),
    e("tkill", Beside, proc::sys_tkill),
    e("utimensat", Beside, files::sys_utimensat),
    e("epoll_create", Beside, pipes::sys_epoll_create),
    e("epoll_wait", Beside, pipes::sys_epoll_wait),
    e("fchmod", Beside, files::sys_fchmod),
    e("ftruncate", Beside, files::sys_ftruncate),
    // For git, Python and the everyday tools (docs/next/linux-programs.md, rung B).
    // Names in the tree.
    e("creat", Beside, files::sys_creat),
    e("faccessat", Beside, files::sys_faccessat),
    e("fchdir", Beside, files::sys_fchdir),
    e("fchmodat", Beside, files::sys_fchmodat),
    e("chown", Beside, files::sys_chown),
    e("lchown", Beside, files::sys_lchown),
    e("fchownat", Beside, files::sys_fchownat),
    e("fstatfs", Beside, files::sys_fstatfs),
    e("linkat", Beside, files::sys_linkat),
    e("mkdirat", Beside, files::sys_mkdirat),
    e("mknod", Beside, files::sys_mknod),
    e("mknodat", Beside, files::sys_mknodat),
    e("renameat", Beside, files::sys_renameat),
    e("renameat2", Beside, files::sys_renameat2),
    e("symlinkat", Beside, files::sys_symlinkat),
    e("syncfs", Beside, files::sys_syncfs),
    e("truncate", Beside, files::sys_truncate),
    e("unlinkat", Beside, files::sys_unlinkat),
    // Extended attributes: a file here has none.
    e("getxattr", Beside, files::sys_getxattr),
    e("lgetxattr", Beside, files::sys_lgetxattr),
    e("fgetxattr", Beside, files::sys_fgetxattr),
    e("listxattr", Beside, files::sys_listxattr),
    e("llistxattr", Beside, files::sys_llistxattr),
    e("flistxattr", Beside, files::sys_flistxattr),
    // File numbers, locks, waiting.
    e("close_range", Beside, files::sys_close_range),
    e("dup", Beside, files::sys_dup),
    e("dup3", Beside, files::sys_dup3),
    e("flock", Beside, files::locks::sys_flock),
    e("ppoll", Beside, pipes::sys_ppoll),
    e("pselect6", Beside, pipes::sys_pselect6),
    e("select", Beside, pipes::sys_select),
    // Memory.
    e("mremap", Beside, mem::sys_mremap),
    e("msync", Beside, mem::sys_msync),
    // Watching files.
    e(
        "inotify_add_watch",
        Beside,
        files::watch::sys_inotify_add_watch,
    ),
    e("inotify_init", Beside, files::watch::sys_inotify_init),
    e("inotify_init1", Beside, files::watch::sys_inotify_init1),
    e(
        "inotify_rm_watch",
        Beside,
        files::watch::sys_inotify_rm_watch,
    ),
    // Processes, groups, users.
    e("fork", Beside, proc::sys_fork),
    e("getpgid", Beside, groups::sys_getpgid),
    e("getpriority", Beside, groups::sys_getpriority),
    e("setpriority", Beside, groups::sys_setpriority),
    e("getsid", Beside, groups::sys_getsid),
    e("setpgid", Beside, groups::sys_setpgid),
    e("setsid", Beside, groups::sys_setsid),
    e("waitid", Beside, groups::sys_waitid),
    e("getresuid", Beside, groups::sys_getresuid),
    e("getresgid", Beside, groups::sys_getresuid),
    e("setuid", Beside, groups::sys_setuid),
    e("setgid", Beside, groups::sys_setgid),
    e("setreuid", Beside, groups::sys_setreuid),
    e("setregid", Beside, groups::sys_setregid),
    e("setresuid", Beside, groups::sys_setresuid),
    e("setresgid", Beside, groups::sys_setresgid),
    e("setgroups", Beside, groups::sys_setgroups),
    // Clocks that ring.
    e("nanosleep", Beside, crate::core::sys_nanosleep),
    e("getitimer", Beside, timers::sys_getitimer),
    e("setitimer", Beside, timers::sys_setitimer),
    e("timer_create", Beside, timers::sys_timer_create),
    e("timer_delete", Beside, timers::sys_timer_delete),
    e("timer_getoverrun", Beside, timers::sys_timer_getoverrun),
    e("timer_gettime", Beside, timers::sys_timer_gettime),
    e("timer_settime", Beside, timers::sys_timer_settime),
];

/// For each call number below 512: its place in `TABLE` plus one, or 0.
const INDEX: [u8; 512] = {
    let mut index = [0u8; 512];
    let mut i = 0;
    while i < TABLE.len() {
        assert!(
            TABLE[i].number < 512 && index[TABLE[i].number as usize] == 0,
            "a call is in the table twice"
        );
        index[TABLE[i].number as usize] = i as u8 + 1;
        i += 1;
    }
    index
};

/// The entry of a call number, if section 8.4 names the call.
pub fn entry(number: u64) -> Option<&'static Entry> {
    let place = *INDEX.get(usize::try_from(number).ok()?)?;
    (place != 0).then(|| &TABLE[place as usize - 1])
}

/// How many lines `/proc/pilot/refused` holds at most (8.4). After that one line says `more`.
pub const LINES_MOST: usize = 1000;

#[derive(Default)]
pub struct Calls {
    /// How often each call number was answered with -38.
    pub refused: BTreeMap<u64, u64>,
    /// How often a call that exists refused a control code: (call, code) -> count.
    pub codes: BTreeMap<(&'static str, u64), u64>,
    /// Something was refused that found no line any more.
    pub more: bool,
    /// How many Linux calls were made in all.
    pub made: u64,
    /// How often a call was refused because the world kernel's heap was nearly full.
    pub heap_refusals: u64,
}

impl Calls {
    pub fn new() -> Calls {
        Calls::default()
    }

    fn lines(&self) -> usize {
        self.refused.len() + self.codes.len()
    }
}

/// Counts a call number that was answered with -38.
fn refused_call(w: &mut World, number: u64) {
    let room = w.calls.lines() < LINES_MOST;
    match w.calls.refused.get_mut(&number) {
        Some(count) => *count += 1,
        None if room => {
            w.calls.refused.insert(number, 1);
        }
        // A program can ask for 2^64 different numbers. The list must not grow with them.
        None => w.calls.more = true,
    }
}

/// Counts a control code that a call which exists has refused (8.4): an
/// `ioctl` request, an `fcntl` command, a `prctl` option, an `madvise`
/// advice, the flags of `clone`, a socket family, kind or option.
/// `/proc/pilot/refused` then shows the line `call code count`.
///
/// For every file of the world kernel. The caller still gives its own error
/// number back to the program; this only counts. `call` is the name of the
/// Linux call, or the name with a word for the part that was refused:
/// `socket_family`, `socket_kind`, `sockopt_level`.
pub fn refused_code(w: &mut World, call: &'static str, code: u64) {
    let room = w.calls.lines() < LINES_MOST;
    match w.calls.codes.get_mut(&(call, code)) {
        Some(count) => *count += 1,
        None if room => {
            w.calls.codes.insert((call, code), 1);
        }
        None => w.calls.more = true,
    }
}

/// The text of `/proc/pilot/refused`: one line `number count name` for each
/// call number that was answered with -38, most frequent first; then one line
/// `call code count` for each refused control code, most frequent first; then
/// `more` if something found no line.
pub fn refused_text(w: &World) -> String {
    let mut calls: alloc::vec::Vec<(u64, u64)> =
        w.calls.refused.iter().map(|(n, c)| (*c, *n)).collect();
    calls.sort_by(|a, b| b.cmp(a));
    let mut text = String::new();
    for (count, number) in calls {
        let name = crate::linux::call_name(number).unwrap_or("?");
        text.push_str(&format!("{number} {count} {name}\n"));
    }
    let mut codes: alloc::vec::Vec<(u64, &'static str, u64)> = w
        .calls
        .codes
        .iter()
        .map(|((call, code), count)| (*count, *call, *code))
        .collect();
    codes.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(b.1)).then(a.2.cmp(&b.2)));
    for (count, call, code) in codes {
        text.push_str(&format!("{call} {code:#x} {count}\n"));
    }
    if w.calls.more {
        text.push_str("more\n");
    }
    text
}

/// True for the calls that make something new in the world kernel's own
/// memory: a process, a thread, a memory, a pipe, an open file.
fn makes_something(number: u64) -> bool {
    const MAKERS: [u64; 19] = [
        nr("clone"),
        nr("fork"),
        nr("vfork"),
        nr("execve"),
        nr("pipe2"),
        nr("openat"),
        nr("open"),
        nr("creat"),
        nr("timer_create"),
        nr("socket"),
        nr("socketpair"),
        nr("connect"),
        nr("accept"),
        nr("accept4"),
        nr("epoll_create1"),
        nr("eventfd2"),
        nr("inotify_init"),
        nr("inotify_init1"),
        nr("inotify_add_watch"),
    ];
    MAKERS.contains(&number)
}

/// True while less than a sixteenth of the world kernel's heap is free (and
/// never less than 256 KB). The heap exists only inside a world; in tests on
/// an ordinary computer it is the heap of the test program and is never low.
pub fn heap_is_low() -> bool {
    #[cfg(target_os = "none")]
    {
        let (used, size) = crate::bare::heap_use();
        size.saturating_sub(used) < (size / 16).max(256 * 1024)
    }
    #[cfg(not(target_os = "none"))]
    {
        false
    }
}

/// One Linux call of thread `t`: the number is in rax, the arguments in
/// rdi, rsi, rdx, r10, r8, r9 of its frame. Gives what the call gives; the
/// main loop writes it into the frame.
pub fn call(w: &mut World, t: Tid) -> Res {
    let f = crate::core::frame(w, t);
    let number = f.gpr[0];
    let a = [f.gpr[5], f.gpr[4], f.gpr[3], f.gpr[10], f.gpr[8], f.gpr[9]];
    w.calls.made += 1;
    let pid = w.pid_of(t); // for the log: the process may be gone after the call
    w.files.caller = pid;
    let found = entry(number);
    let result = match found {
        // The world kernel must not use up its own memory: see the top of this file.
        Some(_) if makes_something(number) && heap_is_low() => {
            w.calls.heap_refusals += 1;
            if w.calls.heap_refusals.is_power_of_two() {
                crate::log!(
                    "calls: the world kernel's heap is nearly full; call {number} of process {pid} is refused ({} so far)",
                    w.calls.heap_refusals
                );
            }
            Err(ENOMEM)
        }
        Some(entry) => (entry.run)(w, t, &a),
        None => Err(ENOSYS),
    };
    w.files.caller = 0; // no call runs any more
    if result == Err(ENOSYS) {
        refused_call(w, number);
    }
    let level = crate::log::level();
    if level >= 2 || (level == 1 && result != Err(WAIT)) {
        let name = found.map_or("?", |e| e.name);
        let shown = match result {
            Ok(v) if !(-4096..=4096).contains(&v) => format!("{v:#x}"),
            Ok(v) => format!("{v}"),
            Err(WAIT) => String::from("(waits)"),
            Err(GONE) => String::from("-"),
            Err(e) => format!("-{e}"),
        };
        crate::log!(
            "{pid}.{t} {name}[{number}]({:#x}, {:#x}, {:#x}, {:#x}) = {shown}",
            a[0],
            a[1],
            a[2],
            a[3]
        );
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::string::ToString;
    use std::vec::Vec;

    #[test]
    fn every_number_is_there_once_and_fits_its_name() {
        let mut seen = std::collections::BTreeSet::new();
        for entry in TABLE {
            assert!(seen.insert(entry.number), "{} is there twice", entry.name);
            assert_eq!(crate::linux::call_name(entry.number), Some(entry.name));
            assert_eq!(super::entry(entry.number).map(|e| e.name), Some(entry.name));
        }
        assert!(entry(511).is_none() && entry(512).is_none() && entry(u64::MAX).is_none());
    }

    /// The four lists of section 8.4, read from the contract itself.
    fn lists_of_the_contract() -> Option<[Vec<String>; 4]> {
        let path =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/first-version.md");
        let text = std::fs::read_to_string(path).ok()?;
        let section = text
            .split("### 8.4 Linux calls")
            .nth(1)?
            .split("### 8.5")
            .next()?;
        // Each list is a run of words in backticks; take the names from a line.
        let names = |line: &str| -> Vec<String> {
            line.split('`')
                .skip(1)
                .step_by(2)
                .flat_map(|run| run.split_whitespace())
                .map(|s| s.to_string())
                .collect()
        };
        let line = |start: &str| section.lines().find(|l| l.starts_with(start)).map(names);
        let mut must = Vec::new();
        for start in ["- Shell and npm:", "- Shell only:", "- npm only:"] {
            must.extend(line(start)?);
        }
        Some([
            must,
            line("These are also asked for.")?,
            line("These must stay at -38")?,
            line("Needed later for git")?,
        ])
    }

    #[test]
    fn the_table_is_the_list_of_the_contract() {
        let Some(lists) = lists_of_the_contract() else {
            std::eprintln!("docs/first-version.md not found: not compared");
            return;
        };
        assert_eq!(
            lists[0].len(),
            55,
            "the contract says: these 55 must answer correctly"
        );
        for (list, group) in lists.iter().zip([Must, Soon, Never, Later]) {
            for name in list {
                let found = TABLE
                    .iter()
                    .find(|e| e.name == name)
                    .unwrap_or_else(|| panic!("{name} of the contract is not in the table"));
                assert_eq!(found.group, group, "{name}");
            }
            assert_eq!(
                TABLE.iter().filter(|e| e.group == group).count(),
                list.len(),
                "{group:?}"
            );
        }
    }

    #[test]
    fn what_must_stay_refused_is_refused() {
        for entry in TABLE.iter().filter(|e| e.group == Never) {
            // The function is `refuse` for all four: compare what it does, not where it lies.
            assert!(["clone3", "io_uring_setup", "io_uring_enter", "rseq"].contains(&entry.name));
        }
    }

    /// The calls that are answered although 8.4 lists them nowhere. Whoever
    /// adds one changes this list too, and says why at the top of the file.
    #[test]
    fn the_fifth_group_is_these_and_no_more() {
        let mut names: Vec<&str> = TABLE
            .iter()
            .filter(|e| e.group == Beside)
            .map(|e| e.name)
            .collect();
        names.sort_unstable();
        assert_eq!(
            names,
            [
                "accept",
                "alarm",
                "chown",
                "close_range",
                "creat",
                "dup",
                "dup3",
                "epoll_create",
                "epoll_wait",
                "faccessat",
                "fchdir",
                "fchmod",
                "fchmodat",
                "fchownat",
                "fgetxattr",
                "flistxattr",
                "flock",
                "fork",
                "fstatfs",
                "ftruncate",
                "getitimer",
                "getpgid",
                "getpriority",
                "getresgid",
                "getresuid",
                "getsid",
                "getxattr",
                "inotify_add_watch",
                "inotify_init",
                "inotify_init1",
                "inotify_rm_watch",
                "lchown",
                "lgetxattr",
                "linkat",
                "listxattr",
                "llistxattr",
                "mkdirat",
                "mknod",
                "mknodat",
                "mremap",
                "msync",
                "nanosleep",
                "pause",
                "ppoll",
                "pselect6",
                "renameat",
                "renameat2",
                "sched_yield",
                "select",
                "sendmsg",
                "setgid",
                "setgroups",
                "setitimer",
                "setpgid",
                "setpriority",
                "setregid",
                "setresgid",
                "setresuid",
                "setreuid",
                "setsid",
                "setuid",
                "sigaltstack",
                "symlinkat",
                "sync",
                "syncfs",
                "tgkill",
                "timer_create",
                "timer_delete",
                "timer_getoverrun",
                "timer_gettime",
                "timer_settime",
                "tkill",
                "truncate",
                "unlinkat",
                "utimensat",
                "waitid",
            ]
        );
        // None of them is in a list of the contract: then it would belong to that group.
        if let Some(lists) = lists_of_the_contract() {
            for name in names {
                assert!(
                    lists.iter().all(|list| !list.iter().any(|n| n == name)),
                    "{name} is in a list of 8.4 now: give it that group"
                );
            }
        }
    }
}
