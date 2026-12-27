//! locks.rs: locks on files, for programs that take turns: `flock`, and the
//! locks on parts of a file (`fcntl` with F_SETLK and its kin). SQLite, npm's
//! and Python's lock files and agents like Codex use them.
//!
//! A lock is only a promise among programs that ask for it. Reading and
//! writing never look at it.
//!
//! # Who holds a lock
//!
//! - `flock`: the open file. All file numbers that dup and fork made of it
//!   hold the same lock, and it goes when the last of them is closed.
//! - `F_SETLK`: the process. It goes when the process closes **any** file
//!   number of that file, or ends. A child does not have it.
//! - `F_OFD_SETLK`: the open file, like flock, but for a part of the file.
//!
//! `flock` and the other two do not see each other, as on Linux.
//!
//! # Waiting
//!
//! A call that must wait changes nothing and runs again when anything in the
//! world has changed (the restart rule, 8.2). Letting go of a lock is such a
//! change. Who asks first after that gets the lock; Linux keeps an order.
//! F_SETLKW answers EDEADLK if two or more processes would wait for each other
//! for ever. To see that, it notes what each waiting thread wants; the note of a
//! thread that does not wait in `fcntl` any more counts for nothing.

use super::*;
use crate::WAIT;
use crate::core::State;

/// The last byte that a lock can cover: "to the end of the file, however long it gets".
const END: u64 = i64::MAX as u64;

const LOCK_SH: u32 = 1;
const LOCK_EX: u32 = 2;
const LOCK_NB: u32 = 4;
const LOCK_UN: u32 = 8;

const F_RDLCK: i16 = 0;
const F_WRLCK: i16 = 1;
const F_UNLCK: i16 = 2;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Owner {
    Process(Pid),
    Open(OpenId),
}

/// A lock on the bytes `from..=to` of a file. `alone` = for writing: nobody else may hold one there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Lock {
    owner: Owner,
    alone: bool,
    from: u64,
    to: u64,
}

impl Lock {
    /// True if the two cannot be held at the same time.
    fn hinders(&self, other: &Lock) -> bool {
        self.owner != other.owner
            && (self.alone || other.alone)
            && self.from <= other.to
            && other.from <= self.to
    }
}

#[derive(Default)]
pub struct Locks {
    /// flock: for each file the open files that hold it, and whether alone.
    whole: BTreeMap<Ino, Vec<(OpenId, bool)>>,
    /// F_SETLK and F_OFD_SETLK, in the order of their places.
    parts: BTreeMap<Ino, Vec<Lock>>,
    /// What threads wait for in F_SETLKW.
    wanted: BTreeMap<Tid, (Ino, Lock)>,
}

impl Locks {
    /// The first lock that stands in the way of `wish`.
    fn hindrance(&self, ino: Ino, wish: &Lock) -> Option<Lock> {
        let held = self.parts.get(&ino)?;
        held.iter().find(|lock| lock.hinders(wish)).copied()
    }

    /// Takes the bytes of `part` away from its owner, and gives them back as
    /// `part` says if `keep`. Pieces that touch and are of one kind become one.
    fn set(&mut self, ino: Ino, part: Lock, keep: bool) {
        let held = self.parts.entry(ino).or_default();
        let mut own = Vec::new();
        held.retain(|lock| {
            if lock.owner == part.owner {
                own.push(*lock);
            }
            lock.owner != part.owner
        });
        let mut new: Vec<Lock> = Vec::new();
        for lock in own {
            if lock.to < part.from || lock.from > part.to {
                new.push(lock);
                continue;
            }
            if lock.from < part.from {
                new.push(Lock {
                    to: part.from - 1,
                    ..lock
                });
            }
            if lock.to > part.to {
                new.push(Lock {
                    from: part.to + 1,
                    ..lock
                });
            }
        }
        if keep {
            new.push(part);
        }
        new.sort_by_key(|lock| lock.from);
        let mut joined: Vec<Lock> = Vec::new();
        for lock in new {
            match joined.last_mut() {
                Some(last)
                    if last.alone == lock.alone && last.to.saturating_add(1) >= lock.from =>
                {
                    last.to = last.to.max(lock.to);
                }
                _ => joined.push(lock),
            }
        }
        held.extend(joined);
        held.sort_by_key(|lock| lock.from);
        if held.is_empty() {
            self.parts.remove(&ino);
        }
    }

    /// Takes away everything that `owner` holds on the file. True if there was something.
    fn drop_all(&mut self, ino: Ino, owner: Owner) -> bool {
        let Some(held) = self.parts.get_mut(&ino) else {
            return false;
        };
        let before = held.len();
        held.retain(|lock| lock.owner != owner);
        let some = held.len() != before;
        if held.is_empty() {
            self.parts.remove(&ino);
        }
        some
    }

    fn is_empty(&self) -> bool {
        self.whole.is_empty() && self.parts.is_empty()
    }
}

/// A process has closed a file number of this open file: its own locks on that
/// file are gone, whichever file number they were made with (POSIX).
pub(super) fn left_by(w: &mut World, pid: Pid, id: OpenId) {
    if w.files.locks.parts.is_empty() {
        return;
    }
    if let Some(ino) = ino_of(w, id)
        && w.files.locks.drop_all(ino, Owner::Process(pid))
    {
        crate::core::changed(w);
    }
}

/// An open file is closed for good: the locks that it holds itself are gone.
pub(super) fn closed(w: &mut World, id: OpenId) {
    if w.files.locks.is_empty() {
        return;
    }
    let Some(ino) = ino_of(w, id) else { return };
    let locks = &mut w.files.locks;
    locks.drop_all(ino, Owner::Open(id));
    if let Some(held) = locks.whole.get_mut(&ino) {
        held.retain(|(owner, _)| *owner != id);
        if held.is_empty() {
            locks.whole.remove(&ino);
        }
    }
    // The caller says that something has changed.
}

/// flock: a lock on a whole file, held by the open file.
pub fn sys_flock(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    let (what, waits) = (a[1] as u32 & !LOCK_NB, a[1] as u32 & LOCK_NB == 0);
    if ![LOCK_SH, LOCK_EX, LOCK_UN].contains(&what) {
        return Err(EINVAL);
    }
    let id = open_of(w, t, a[0] as i32)?;
    if flags(w, id) & O_PATH != 0 {
        return Err(EBADF);
    }
    let ino = ino_of(w, id).unwrap_or(ANON);
    let alone = what == LOCK_EX;
    let held = w.files.locks.whole.entry(ino).or_default();
    if what != LOCK_UN && held.contains(&(id, alone)) {
        return Ok(0);
    }
    // Changing one kind into the other is not one step on Linux either: the
    // old lock is gone, even if the new one cannot be had.
    let before = held.len();
    held.retain(|(owner, _)| *owner != id);
    let let_go = held.len() != before;
    let free = held.iter().all(|(_, other)| !other && !alone);
    if what != LOCK_UN && free {
        held.push((id, alone));
    }
    if held.is_empty() {
        w.files.locks.whole.remove(&ino);
    }
    if let_go {
        crate::core::changed(w);
    }
    match (what == LOCK_UN || free, waits) {
        (true, _) => Ok(0),
        (false, true) => Err(WAIT),
        (false, false) => Err(EAGAIN),
    }
}

/// `struct flock` of Linux.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct Flock {
    kind: i16,
    whence: i16,
    gap: u32,
    start: i64,
    len: i64,
    pid: i32,
    gap2: u32,
}

/// The bytes that a `struct flock` names, first and last.
fn bytes_of(w: &mut World, id: OpenId, f: &Flock) -> Result<(u64, u64), Errno> {
    let base = match f.whence as u32 {
        SEEK_SET => 0,
        SEEK_CUR => with_open(w, id, |open, w| open.seek(w, 0, SEEK_CUR))?.unwrap_or(0) as i64,
        SEEK_END => ino_of(w, id)
            .and_then(|ino| w.files.stat(ino).ok())
            .map_or(0, |stat| stat.size),
        _ => return Err(EINVAL),
    };
    let start = base.checked_add(f.start).ok_or(EOVERFLOW)?;
    // A negative length means the bytes before the start.
    let (from, to) = match f.len {
        0 => (start, END as i64),
        len if len > 0 => (start, start.checked_add(len - 1).ok_or(EOVERFLOW)?),
        len => (start.checked_add(len).ok_or(EINVAL)?, start - 1),
    };
    if start < 0 || from < 0 {
        return Err(EINVAL);
    }
    Ok((from as u64, to as u64))
}

/// Would `t` wait for ever? True if whoever holds the bytes waits, directly
/// or through others, for something that the process of `t` holds.
fn waits_in_circle(w: &mut World, pid: Pid, mut holder: Owner) -> bool {
    for _ in 0..64 {
        let Owner::Process(other) = holder else {
            return false; // nobody can say who will let go of an open file's lock
        };
        if other == pid {
            return true;
        }
        let threads = w.procs.get(other).map(|p| p.threads.clone());
        let next = threads.unwrap_or_default().into_iter().find_map(|t| {
            let (ino, wish) = *w.files.locks.wanted.get(&t)?;
            let waits = w.core.thread(t)?.state == State::Waiting
                && crate::core::frame(w, t).gpr[0] == nr("fcntl");
            waits.then(|| w.files.locks.hindrance(ino, &wish))?
        });
        match next {
            Some(lock) => holder = lock.owner,
            None => return false,
        }
    }
    true
}

/// F_GETLK, F_SETLK, F_SETLKW and the same three for open files (F_OFD_...).
pub(super) fn control(w: &mut World, t: Tid, id: OpenId, what: u32, at: u64) -> Res {
    let space = w.space_of(t)?;
    let pid = w.pid_of(t);
    let mut f: Flock = mem::read(w, space, at)?;
    let by_open = matches!(what, F_OFD_GETLK | F_OFD_SETLK | F_OFD_SETLKW);
    if by_open && f.pid != 0 {
        return Err(EINVAL);
    }
    let how = flags(w, id);
    if how & O_PATH != 0 {
        return Err(EBADF);
    }
    let asks = matches!(what, F_GETLK | F_OFD_GETLK);
    let (from, to) = bytes_of(w, id, &f)?;
    let can = |mode: u32| how & O_ACCMODE == mode || how & O_ACCMODE == O_RDWR;
    match f.kind {
        F_RDLCK if asks || can(O_RDONLY) => {}
        F_WRLCK if asks || can(O_WRONLY) => {}
        F_UNLCK if !asks => {}
        F_RDLCK | F_WRLCK => return Err(EBADF),
        _ => return Err(EINVAL),
    }
    let ino = ino_of(w, id).unwrap_or(ANON);
    let wish = Lock {
        owner: if by_open {
            Owner::Open(id)
        } else {
            Owner::Process(pid)
        },
        alone: f.kind == F_WRLCK,
        from,
        to,
    };
    w.files.locks.wanted.remove(&t);
    if asks {
        match w.files.locks.hindrance(ino, &wish) {
            None => f.kind = F_UNLCK,
            Some(lock) => {
                f.kind = if lock.alone { F_WRLCK } else { F_RDLCK };
                f.whence = SEEK_SET as i16;
                f.start = lock.from as i64;
                f.len = if lock.to == END {
                    0
                } else {
                    (lock.to - lock.from + 1) as i64
                };
                f.pid = match lock.owner {
                    Owner::Process(pid) => pid as i32,
                    Owner::Open(_) => -1,
                };
            }
        }
        return mem::write(w, space, at, &f).map(|()| 0);
    }
    if f.kind == F_UNLCK {
        w.files.locks.set(ino, wish, false);
        crate::core::changed(w);
        return Ok(0);
    }
    let Some(lock) = w.files.locks.hindrance(ino, &wish) else {
        // A lock for writing that becomes one for reading lets others in.
        w.files.locks.set(ino, wish, true);
        crate::core::changed(w);
        return Ok(0);
    };
    if matches!(what, F_SETLK | F_OFD_SETLK) {
        return Err(EAGAIN);
    }
    if !by_open && waits_in_circle(w, pid, lock.owner) {
        return Err(EDEADLK);
    }
    w.files.locks.wanted.insert(t, (ino, wish));
    Err(WAIT)
}
