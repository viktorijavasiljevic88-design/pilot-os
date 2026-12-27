//! groups.rs: process groups and sessions, the user of a process, and `waitid`.
//!
//! A group is a set of processes that a shell started with one line; `kill`
//! can reach a whole group. A session is a set of groups that belong to one
//! login. There are no terminals in version 1, so a session has no terminal, and
//! nothing happens to a group when its session ends.

use super::*;

/// The process that a call names with a number; 0 means the caller.
fn named(w: &World, t: Tid, pid: u64) -> Result<Pid, Errno> {
    match pid as i32 {
        0 => Ok(w.pid_of(t)),
        pid if pid < 0 => Err(ESRCH),
        pid => w
            .procs
            .seen(table_of(w, t), pid as Pid)
            .map(|p| p.pid)
            .ok_or(ESRCH),
    }
}

/// setpgid: puts a process into another group of its session, or makes it the
/// leader of a new one. A process may do that to itself, and to a child that
/// has not started another program yet.
pub fn sys_setpgid(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    let caller = w.pid_of(t);
    let group = match a[1] as i32 {
        n if n < 0 => return Err(EINVAL),
        n => n as Pid,
    };
    let pid = match named(w, t, a[0]) {
        Ok(pid) => pid,
        // The number of a thread that is not the first one of its process.
        Err(_) if w.core.thread(a[0] as Tid).is_some() => return Err(EINVAL),
        Err(e) => return Err(e),
    };
    let group = if group == 0 { pid } else { group };
    let session = w.procs.get(caller).ok_or(ESRCH)?.sid;
    let proc = w.procs.get(pid).ok_or(ESRCH)?;
    if pid != caller {
        if proc.parent != caller {
            return Err(ESRCH);
        }
        if proc.sid != session {
            return Err(EPERM);
        }
        if !proc.fresh {
            return Err(EACCES);
        }
    }
    if proc.sid == pid {
        return Err(EPERM); // it leads a session
    }
    let exists = |p: &Proc| p.pgid == group && p.sid == session;
    if group != pid && !w.procs.table.values().any(exists) {
        return Err(EPERM);
    }
    w.procs.get_mut(pid).ok_or(ESRCH)?.pgid = group;
    crate::core::changed(w);
    Ok(0)
}

pub fn sys_getpgid(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    let pid = named(w, t, a[0])?;
    Ok(w.procs.get(pid).ok_or(ESRCH)?.pgid as i64)
}

pub fn sys_getpgrp(w: &mut World, t: Tid, _a: &[u64; 6]) -> Res {
    sys_getpgid(w, t, &[0; 6])
}

/// The processes that `getpriority` and `setpriority` mean: one, a group, or all of a user.
fn meant(w: &World, t: Tid, which: u64, who: u64) -> Result<Vec<Pid>, Errno> {
    const PROCESS: u32 = 0;
    const GROUP: u32 = 1;
    const USER: u32 = 2;
    let own = w.procs.get(w.pid_of(t)).ok_or(ESRCH)?;
    let found: Vec<Pid> = match (which as u32, who as u32) {
        (PROCESS, 0) => alloc::vec![own.pid],
        // The number of a thread means its whole process.
        (PROCESS, n) => match named(w, t, n as u64) {
            Ok(pid) => alloc::vec![pid],
            Err(_) => w.core.thread(n).map(|one| one.pid).into_iter().collect(),
        },
        (GROUP, n) => {
            let group = if n == 0 { own.pgid } else { n };
            let all = w.procs.table.values();
            all.filter(|p| p.pgid == group).map(|p| p.pid).collect()
        }
        (USER, 0) => w.procs.table.keys().copied().collect(),
        (USER, _) => Vec::new(),
        _ => return Err(EINVAL),
    };
    if found.is_empty() {
        return Err(ESRCH);
    }
    Ok(found)
}

/// getpriority: 20 less the number of `nice`, so that no answer is below 0. Of several, the highest.
pub fn sys_getpriority(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    let found = meant(w, t, a[0], a[1])?;
    let nice = found
        .iter()
        .filter_map(|&pid| w.procs.get(pid))
        .map(|p| p.nice);
    Ok((20 - nice.min().unwrap_or(0)) as i64)
}

/// setpriority: the number is kept, told and handed on to children. Who runs
/// next does not depend on it (contract, 8.4).
pub fn sys_setpriority(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    let nice = (a[2] as i32).clamp(-20, 19);
    for pid in meant(w, t, a[0], a[1])? {
        w.procs.get_mut(pid).ok_or(ESRCH)?.nice = nice;
    }
    Ok(0)
}

/// setsid: a new session with a new group, and the caller leads both.
pub fn sys_setsid(w: &mut World, t: Tid, _a: &[u64; 6]) -> Res {
    let pid = w.pid_of(t);
    if w.procs.table.values().any(|p| p.pgid == pid) {
        return Err(EPERM); // it leads a group already
    }
    let proc = w.procs.get_mut(pid).ok_or(ESRCH)?;
    (proc.sid, proc.pgid) = (pid, pid);
    crate::core::changed(w);
    Ok(pid as i64)
}

pub fn sys_getsid(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    let pid = named(w, t, a[0])?;
    Ok(w.procs.get(pid).ok_or(ESRCH)?.sid as i64)
}

/// setuid, setgid, setreuid, setresuid and their kin. Every process is user 0
/// and in group 0 (contract, 8.3), so asking for that, or for "as it is" (-1),
/// is done already. There is no other user to become: that is refused and counted.
fn stay_user_0(w: &mut World, name: &'static str, wanted: &[u64]) -> Res {
    for &id in wanted {
        if id as u32 != 0 && id as u32 != u32::MAX {
            calls::refused_code(w, name, id as u32 as u64);
            return Err(EPERM);
        }
    }
    Ok(0)
}

pub fn sys_setuid(w: &mut World, _t: Tid, a: &[u64; 6]) -> Res {
    if a[0] as u32 == u32::MAX {
        return Err(EINVAL);
    }
    stay_user_0(w, "setuid", &a[..1])
}

pub fn sys_setgid(w: &mut World, _t: Tid, a: &[u64; 6]) -> Res {
    if a[0] as u32 == u32::MAX {
        return Err(EINVAL);
    }
    stay_user_0(w, "setgid", &a[..1])
}

pub fn sys_setreuid(w: &mut World, _t: Tid, a: &[u64; 6]) -> Res {
    stay_user_0(w, "setuid", &a[..2])
}

pub fn sys_setregid(w: &mut World, _t: Tid, a: &[u64; 6]) -> Res {
    stay_user_0(w, "setgid", &a[..2])
}

pub fn sys_setresuid(w: &mut World, _t: Tid, a: &[u64; 6]) -> Res {
    stay_user_0(w, "setuid", &a[..3])
}

pub fn sys_setresgid(w: &mut World, _t: Tid, a: &[u64; 6]) -> Res {
    stay_user_0(w, "setgid", &a[..3])
}

/// getresuid and getresgid: all three numbers are 0.
pub fn sys_getresuid(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    let space = w.space_of(t)?;
    for &at in &a[..3] {
        mem::write(w, space, at, &0u32)?;
    }
    Ok(0)
}

/// setgroups: user 0 is in group 0 and in no other. A list that says so, or
/// that names no group at all, changes nothing that a world looks at.
pub fn sys_setgroups(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    let count = a[0] as i32;
    if !(0..=65_536).contains(&count) {
        return Err(EINVAL);
    }
    let space = w.space_of(t)?;
    for i in 0..count as u64 {
        let group: u32 = mem::read(w, space, a[1] + 4 * i)?;
        stay_user_0(w, "setgid", &[group as u64])?;
    }
    Ok(0)
}

/// waitid: like wait4, with the facts in a `siginfo`, and with WNOWAIT it can
/// look without taking.
pub fn sys_waitid(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    const WEXITED: u32 = 4;
    const WNOWAIT: u32 = 0x0100_0000;
    const KNOWN: u32 =
        WNOHANG | WUNTRACED | WEXITED | WCONTINUED | WNOWAIT | WNOTHREAD | WALL | WCLONE;
    let (kind, id, info_at, options, usage_at) =
        (a[0] as u32, a[1] as i32, a[2], a[3] as u32, a[4]);
    if options & !KNOWN != 0 || options & (WUNTRACED | WEXITED | WCONTINUED) == 0 {
        return Err(EINVAL);
    }
    let which = match kind {
        0 => -1,                // P_ALL
        1 if id > 0 => id,      // P_PID
        2 if id >= 0 => -id,    // P_PGID; 0 = the group of the caller
        3 => return Err(EBADF), // P_PIDFD: there are no such file numbers here
        _ => return Err(EINVAL),
    };
    let space = w.space_of(t)?;
    let found = child_to_tell(w, t, which, options & WEXITED != 0, options)?;
    let (child, code, status) = match found {
        None if options & WNOHANG == 0 => return Err(WAIT),
        None => (0, 0, 0),
        Some((child, News::Ended(status))) if status & 0x7F == 0 => {
            (child, CLD_EXITED, status >> 8 & 0xFF)
        }
        Some((child, News::Ended(status))) => (child, CLD_KILLED, status & 0x7F),
        Some((child, News::Stopped(signal))) => (child, CLD_STOPPED, signal as i32),
        Some((child, News::Continued)) => (child, CLD_CONTINUED, SIGCONT as i32),
    };
    if usage_at != 0 && found.is_some() {
        write_usage(w, space, usage_at, child)?;
    }
    if info_at != 0 {
        let signal = if found.is_some() { SIGCHLD as i32 } else { 0 };
        mem::write(w, space, info_at, &[signal, 0, code])?;
        mem::write(w, space, info_at + 16, &[child as i32, 0, status])?;
    }
    if let Some((child, news)) = found
        && options & WNOWAIT == 0
    {
        told(w, t, child, news);
    }
    Ok(0)
}
