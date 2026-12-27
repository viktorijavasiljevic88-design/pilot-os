//! timers.rs: the clocks of a process that ring with a signal: `alarm`,
//! `setitimer` for the real time, and the timers of `timer_create`.
//!
//! All of them run on the world's clock. While the PC is off or the world
//! stands still, they stand still too: a timer that has 3 seconds left when a
//! moment is taken has 3 seconds left when the world goes on, on any day.
//! A timer that was set to a date of the calendar (TIMER_ABSTIME with
//! CLOCK_REALTIME) is turned into "so long from now" when it is set.
//!
//! The two other clocks of `setitimer` count the processor time of the
//! process. They are not built; asking for one is refused and counted.

use super::*;
use crate::core::{
    SI_KERNEL, SI_TIMER, clock, duration, forget_if, look_soon, now, time_left, timespec,
};

const SECOND: u64 = 1_000_000_000;
/// How many timers a process may have.
const TIMERS_MOST: usize = 256;

/// A timer made by timer_create.
pub struct Timer {
    id: i32,
    /// The signal it sends (0 = none: the program only asks how much is left).
    signal: u32,
    /// Only this thread gets the signal (SIGEV_THREAD_ID).
    thread: Option<Tid>,
    /// What the signal carries for the program.
    value: u64,
    clock: u32,
    /// The world's clock at which it rings next (0 = it is not set), and after how long again (0 = never).
    until: u64,
    every: u64,
    /// How often it has rung again since its signal was sent, and what the
    /// program was told when it took the last one.
    missed: i32,
    told: i32,
}

/// The first time after `now` at which something rings that rings at `until`
/// and then every `every`; and how often it has rung up to `now`.
fn next_ring(until: u64, every: u64, now: u64) -> (u64, u64) {
    match every {
        0 => (0, 1),
        _ => {
            let times = (now - until) / every + 1;
            (until.saturating_add(times.saturating_mul(every)), times)
        }
    }
}

/// The alarms and timers whose time has come. The loop calls this when it looks at the clock.
pub fn tick(w: &mut World, now: u64) {
    let due = |until: u64| until != 0 && until <= now;
    let rings = |p: &Proc| due(p.alarm) || p.timers.iter().any(|timer| due(timer.until));
    if !w.procs.table.values().any(rings) {
        return;
    }
    let mut signals: Vec<(Pid, Option<Tid>, Info)> = Vec::new();
    for (&pid, proc) in w.procs.table.iter_mut().filter(|(_, p)| rings(p)) {
        if due(proc.alarm) {
            proc.alarm = next_ring(proc.alarm, proc.alarm_every, now).0;
            let info = Info {
                signal: SIGALRM,
                code: SI_KERNEL,
                ..Info::default()
            };
            signals.push((pid, None, info));
        }
        for timer in proc.timers.iter_mut().filter(|timer| due(timer.until)) {
            let (until, times) = next_ring(timer.until, timer.every, now);
            timer.until = until;
            let times = times.min(i32::MAX as u64) as i32;
            if timer.signal == 0 {
                continue;
            }
            // While its last signal still waits, a timer only counts.
            let waits = |infos: &[Info]| {
                infos
                    .iter()
                    .any(|i| i.code == SI_TIMER && i.pid == timer.id as u32)
            };
            let thread = timer.thread.and_then(|t| w.core.thread(t));
            if waits(&proc.infos) || thread.is_some_and(|thread| waits(&thread.infos)) {
                timer.missed = timer.missed.saturating_add(times);
                continue;
            }
            timer.missed = times - 1;
            let info = Info {
                signal: timer.signal,
                code: SI_TIMER,
                pid: timer.id as u32,
                addr: timer.value,
                ..Info::default()
            };
            signals.push((pid, timer.thread, info));
        }
    }
    for (pid, thread, info) in signals {
        raise(w, pid, thread, info);
    }
}

/// The nearest alarm or timer, on the world's clock.
pub fn next_time(w: &World) -> Option<u64> {
    let set = |p: &Proc| {
        let timers = p.timers.iter().map(|timer| timer.until);
        timers.chain([p.alarm]).filter(|&until| until != 0).min()
    };
    w.procs.table.values().filter_map(set).min()
}

/// alarm: SIGALRM after so many seconds on the world's clock. Gives the
/// seconds that were left of the alarm before.
pub fn sys_alarm(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    let now = now(w);
    let pid = w.pid_of(t);
    let proc = w.procs.get_mut(pid).ok_or(ESRCH)?;
    let left = match proc.alarm {
        0 => 0,
        at => at.saturating_sub(now).div_ceil(SECOND).max(1),
    };
    let seconds = a[0] as u32 as u64;
    proc.alarm = match seconds {
        0 => 0,
        _ => now.saturating_add(seconds * SECOND),
    };
    proc.alarm_every = 0;
    look_soon(w);
    Ok(left as i64)
}

/// `struct itimerval`: after how long again, and how long from now. In nanoseconds here.
fn read_itimer(w: &mut World, space: Space, at: u64) -> Result<[u64; 2], Errno> {
    let times: [Timeval; 2] = mem::read(w, space, at)?;
    let mut ns = [0; 2];
    for (ns, time) in ns.iter_mut().zip(times) {
        if time.sec < 0 || !(0..1_000_000).contains(&time.usec) {
            return Err(EINVAL);
        }
        *ns = (time.sec as u64)
            .saturating_mul(SECOND)
            .saturating_add(time.usec as u64 * 1000);
    }
    Ok(ns)
}

fn show_itimer(w: &mut World, pid: Pid, space: Space, at: u64) -> Result<(), Errno> {
    let now = now(w);
    let proc = w.procs.get(pid).ok_or(ESRCH)?;
    let left = match proc.alarm {
        0 => 0,
        // A timer that is set never shows 0: that would mean "not set".
        until => until.saturating_sub(now).max(1000),
    };
    let times = [timeval(proc.alarm_every), timeval(left)];
    mem::write(w, space, at, &times)
}

fn real_time_only(w: &mut World, which: u64) -> Result<(), Errno> {
    match which as u32 {
        0 => Ok(()), // ITIMER_REAL
        other => {
            if other <= 2 {
                calls::refused_code(w, "itimer", other as u64);
            }
            Err(EINVAL)
        }
    }
}

/// setitimer: SIGALRM after a time, and then again and again. It is the same
/// clock as that of `alarm`.
pub fn sys_setitimer(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    let (new, old) = (a[1], a[2]);
    let space = w.space_of(t)?;
    let pid = w.pid_of(t);
    let [every, first] = match new {
        0 => [0, 0], // Linux takes "no structure" as "turn it off"
        at => read_itimer(w, space, at)?,
    };
    real_time_only(w, a[0])?;
    if old != 0 {
        show_itimer(w, pid, space, old)?;
    }
    let now = now(w);
    let proc = w.procs.get_mut(pid).ok_or(ESRCH)?;
    (proc.alarm, proc.alarm_every) = match first {
        0 => (0, 0),
        _ => (now.saturating_add(first), every),
    };
    look_soon(w);
    Ok(0)
}

pub fn sys_getitimer(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    real_time_only(w, a[0])?;
    let space = w.space_of(t)?;
    show_itimer(w, w.pid_of(t), space, a[1]).map(|()| 0)
}

/// timer_create: a timer of its own, which sends the signal that the program
/// asks for. Without a `struct sigevent` it is SIGALRM.
pub fn sys_timer_create(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    const SIGEV_SIGNAL: u32 = 0;
    const SIGEV_NONE: u32 = 1;
    const SIGEV_THREAD_ID: u32 = 4;
    let (which, event_at, id_at) = (a[0] as u32, a[1], a[2]);
    clock(w, t, which)?;
    if matches!(which, 2 | 3) {
        calls::refused_code(w, "timer_clock", which as u64);
        return Err(EOPNOTSUPP); // a timer on the processor time of a process
    }
    let space = w.space_of(t)?;
    let pid = w.pid_of(t);
    // `struct sigevent`: the value (8 bytes), the signal (4), how it is told (4), the thread (4).
    let event = match event_at {
        0 => None,
        at => Some((
            mem::read::<u64>(w, space, at)?,
            mem::read::<[u32; 3]>(w, space, at + 8)?,
        )),
    };
    let (value, signal, how, thread) = match event {
        None => (None, SIGALRM, SIGEV_SIGNAL, 0),
        Some((value, [signal, how, thread])) => (Some(value), signal, how, thread),
    };
    let thread = match how {
        SIGEV_SIGNAL | SIGEV_NONE => None,
        SIGEV_THREAD_ID if w.core.thread(thread).is_some_and(|other| other.pid == pid) => {
            Some(thread)
        }
        _ => return Err(EINVAL),
    };
    if how != SIGEV_NONE && !(1..=64).contains(&signal) {
        return Err(EINVAL);
    }
    let proc = w.procs.get_mut(pid).ok_or(ESRCH)?;
    let used = |id: i32| proc.timers.iter().any(|timer| timer.id == id);
    let id = (0..TIMERS_MOST as i32)
        .find(|&id| !used(id))
        .ok_or(EAGAIN)?;
    mem::write(w, space, id_at, &id)?;
    let proc = w.procs.get_mut(pid).ok_or(ESRCH)?;
    proc.timers.push(Timer {
        id,
        signal: if how == SIGEV_NONE { 0 } else { signal },
        thread,
        value: value.unwrap_or(id as u64),
        clock: which,
        until: 0,
        every: 0,
        missed: 0,
        told: 0,
    });
    Ok(0)
}

/// The signal of a timer that is set anew or deleted does not come any more.
fn take_back(w: &mut World, t: Tid, id: u64) {
    let its = |i: &Info| i.code == SI_TIMER && i.pid == id as u32;
    forget_if(w, w.pid_of(t), its);
}

/// The program takes the signal of a timer now: how often has it rung since it was sent?
pub fn taken(w: &mut World, pid: Pid, id: i32) -> i32 {
    let mut timers = w.procs.get_mut(pid).into_iter().flat_map(|p| &mut p.timers);
    let Some(timer) = timers.find(|timer| timer.id == id) else {
        return 0;
    };
    timer.told = core::mem::take(&mut timer.missed);
    timer.told
}

fn timer_of(w: &mut World, t: Tid, id: u64) -> Result<&mut Timer, Errno> {
    let pid = w.pid_of(t);
    let proc = w.procs.get_mut(pid).ok_or(ESRCH)?;
    let timer = proc.timers.iter_mut().find(|timer| timer.id == id as i32);
    timer.ok_or(EINVAL)
}

/// `struct itimerspec`: after how long again, and how long from now.
fn show_timer(w: &mut World, t: Tid, id: u64, space: Space, at: u64) -> Result<(), Errno> {
    let now = now(w);
    let timer = timer_of(w, t, id)?;
    let left = match timer.until {
        0 => 0,
        until => until.saturating_sub(now).max(1),
    };
    let times = [timespec(timer.every), timespec(left)];
    mem::write(w, space, at, &times)
}

pub fn sys_timer_settime(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    const TIMER_ABSTIME: u32 = 1;
    let (id, flags, new, old) = (a[0], a[1] as u32, a[2], a[3]);
    let space = w.space_of(t)?;
    if new == 0 {
        return Err(EINVAL);
    }
    let times: [Timespec; 2] = mem::read(w, space, new)?;
    let (every, first) = (duration(&times[0])?, duration(&times[1])?);
    let which = timer_of(w, t, id)?.clock;
    if old != 0 {
        show_timer(w, t, id, space, old)?;
    }
    let until = match first {
        0 => 0,
        _ => {
            let left = match flags & TIMER_ABSTIME {
                0 => first,
                _ => time_left(w, t, which, first)?,
            };
            now(w).saturating_add(left).max(1)
        }
    };
    take_back(w, t, id);
    let timer = timer_of(w, t, id)?;
    timer.until = until;
    timer.every = if until == 0 { 0 } else { every };
    (timer.missed, timer.told) = (0, 0);
    look_soon(w);
    Ok(0)
}

pub fn sys_timer_gettime(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    let space = w.space_of(t)?;
    show_timer(w, t, a[0], space, a[1]).map(|()| 0)
}

/// timer_getoverrun: how often the timer had rung again before its last signal came.
pub fn sys_timer_getoverrun(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    Ok(timer_of(w, t, a[0])?.told as i64)
}

pub fn sys_timer_delete(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    timer_of(w, t, a[0])?;
    take_back(w, t, a[0]);
    let pid = w.pid_of(t);
    let proc = w.procs.get_mut(pid).ok_or(ESRCH)?;
    proc.timers.retain(|timer| timer.id != a[0] as i32);
    Ok(0)
}
