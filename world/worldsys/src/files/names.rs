//! names.rs: the calls that make, move, link and remove names in the tree,
//! and the calls that change the rights, the owner and the times of a node.
//!
//! Most of them exist twice on Linux: an old form whose path starts at the
//! folder of the process (`unlink`), and one that also takes the number of an
//! open folder where the path starts (`unlinkat`). Python's `shutil.rmtree`,
//! `cp -r`, `rm -r` and `tar` use the second form. Here the old form calls the
//! other one with `HERE`.
//!
//! The extended attributes of Linux (`user.NAME` and its kin) do not exist in a
//! world. The six calls that read them say so: a file has none. The calls that
//! would set one stay refused.

use super::*;

/// "The folder of the process", as the `...at` calls take it.
const HERE: u64 = AT_FDCWD as u64;
const RENAME_NOREPLACE: u32 = 1;

/// The node that a call means which takes the number of a folder, a path and
/// AT_ flags: with AT_EMPTY_PATH and no path it is the file number itself.
fn named(w: &mut World, t: Tid, dirfd: i32, path_at: u64, flags: u32) -> Result<Ino, Errno> {
    let path = path_or_empty(w, t, path_at, flags)?;
    if path.is_empty() && flags & AT_EMPTY_PATH != 0 {
        return whatever(w, t, dirfd);
    }
    let from = start_of(w, t, dirfd, &path)?;
    let follow = match flags & AT_SYMLINK_NOFOLLOW {
        0 => Follow::Yes,
        _ => Follow::No,
    };
    look_node(w, from, &path, follow)
}

/// The node behind a file number, whatever it was opened for.
fn whatever(w: &World, t: Tid, fd: i32) -> Result<Ino, Errno> {
    match fd {
        AT_FDCWD => Ok(fs_of(w, t)?.cwd),
        _ => Ok(ino_of(w, open_of(w, t, fd)?).unwrap_or(ANON)),
    }
}

/// The node behind a file number, for the calls that change it (`fchmod`).
fn node_of(w: &World, t: Tid, fd: u64) -> Result<Ino, Errno> {
    let id = open_of(w, t, fd as i32)?;
    if flags(w, id) & O_PATH != 0 {
        return Err(EBADF);
    }
    Ok(ino_of(w, id).unwrap_or(ANON))
}

/// Where a new name goes, for the calls that make something: the folder and
/// the name. EEXIST if the name is taken (also by a link to nothing, and for
/// `.`, `..` and `/`); ENOENT in /proc, where nothing can be made.
fn free_spot(w: &World, from: Ino, path: &[u8]) -> Result<Spot, Errno> {
    let spot = locate(view(w), from, path, Follow::Never, &mut 0)?;
    if spot.found.is_some() {
        return Err(EEXIST);
    }
    if w.files.node(spot.dir)?.fixed {
        return Err(ENOENT);
    }
    Ok(spot)
}

// ---------------------------------------------------------------------------
// Making
// ---------------------------------------------------------------------------

/// Makes the node of a Unix socket at `path`, for `bind`.
pub(crate) fn make_socket_name(w: &mut World, t: Tid, path: &[u8]) -> Result<Ino, Errno> {
    let fs = fs_of(w, t)?;
    let spot = free_spot(w, fs.cwd, path)?;
    if spot.slash {
        return Err(ENOENT);
    }
    let mode = (0o777 & !fs.umask) as u16;
    make_told(w, spot.dir, &spot.name, Kind::SocketName, mode)
}

/// The node of the Unix socket at `path`, for `connect`.
pub(crate) fn socket_name(w: &mut World, t: Tid, path: &[u8]) -> Result<Ino, Errno> {
    let cwd = fs_of(w, t)?.cwd;
    let ino = look_node(w, cwd, path, Follow::Yes)?;
    match w.files.node(ino)?.kind {
        Kind::SocketName => Ok(ino),
        _ => Err(ECONNREFUSED), // a name, but no socket behind it, as on Linux
    }
}

pub fn sys_mkdirat(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    let path = path_arg(w, t, a[1])?;
    let from = start_of(w, t, a[0] as i32, &path)?;
    let umask = fs_of(w, t)?.umask;
    let spot = free_spot(w, from, &path)?;
    // Of the special bits only the sticky one is kept for a new folder.
    let mode = (a[2] as u32 & 0o1777 & !umask) as u16;
    make_told(w, spot.dir, &spot.name, Kind::Folder(Dir::new()), mode)?;
    Ok(0)
}

pub fn sys_mkdir(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    sys_mkdirat(w, t, &[HERE, a[0], a[1], 0, 0, 0])
}

/// creat: the old name of an open that makes or empties a file.
pub fn sys_creat(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    let flags = (O_CREAT | O_WRONLY | O_TRUNC) as u64;
    sys_openat(w, t, &[HERE, a[0], flags, a[1], 0, 0])
}

pub fn sys_symlinkat(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    let target = path_arg(w, t, a[0])?;
    let path = path_arg(w, t, a[2])?;
    if target.is_empty() {
        return Err(ENOENT);
    }
    let from = start_of(w, t, a[1] as i32, &path)?;
    let spot = free_spot(w, from, &path)?;
    if spot.slash {
        return Err(ENOENT);
    }
    make_told(w, spot.dir, &spot.name, Kind::Link(target), 0o777)?;
    Ok(0)
}

pub fn sys_symlink(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    sys_symlinkat(w, t, &[a[0], HERE, a[1], 0, 0, 0])
}

/// linkat: one more name for a file. A link is not followed unless the flag
/// says so: the new name is one more name of the link itself, as on Linux.
pub fn sys_linkat(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    let flags = a[4] as u32;
    if flags & !(AT_SYMLINK_FOLLOW | AT_EMPTY_PATH) != 0 {
        return Err(EINVAL);
    }
    let old = path_or_empty(w, t, a[1], flags)?;
    let new = path_arg(w, t, a[3])?;
    let ino = if old.is_empty() && flags & AT_EMPTY_PATH != 0 {
        whatever(w, t, a[0] as i32)?
    } else {
        let from = start_of(w, t, a[0] as i32, &old)?;
        let follow = match flags & AT_SYMLINK_FOLLOW {
            0 => Follow::No,
            _ => Follow::Yes,
        };
        match look(w, from, &old, follow)? {
            Found::Node(ino) => ino,
            Found::FdLink(..) => return Err(EXDEV),
        }
    };
    let from = start_of(w, t, a[2] as i32, &new)?;
    let spot = free_spot(w, from, &new)?;
    if spot.slash {
        return Err(ENOENT);
    }
    let node = w.files.node(ino)?;
    match node.kind {
        Kind::Folder(_) | Kind::FdDir(_) => return Err(EPERM),
        Kind::Pipe(_) | Kind::Socket | Kind::Anon => return Err(EXDEV),
        _ if node.fixed => return Err(EXDEV), // /proc is another file system
        _ if node.links == 0 => return Err(ENOENT), // its last name was removed
        _ => {}
    }
    let sort = dtype(&node.kind);
    let now = stamp(w);
    w.files.check_name(spot.dir, &spot.name, false)?;
    let name = w.files.folder_mut(spot.dir)?.insert(&spot.name, ino, sort);
    w.files.touch(spot.dir, now);
    let node = w.files.node_mut(ino)?;
    node.links += 1;
    node.ctime = now;
    // The newest name is the one the node remembers: programs often link a
    // file to its final name and then remove the first one.
    (node.parent, node.name) = (spot.dir, name);
    watch::told_alone(w, ino, watch::IN_ATTRIB);
    watch::told_name(w, spot.dir, &spot.name, 0, watch::IN_CREATE, 0);
    Ok(0)
}

pub fn sys_link(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    sys_linkat(w, t, &[HERE, a[0], HERE, a[1], 0, 0])
}

/// mknodat: a file, or the name of a socket nobody has bound. A world has no
/// devices to give a number to; Linux says EPERM in a container, too. Named
/// pipes are not built yet, and the count of refused codes shows who asks.
pub fn sys_mknodat(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    let path = path_arg(w, t, a[1])?;
    let from = start_of(w, t, a[0] as i32, &path)?;
    let umask = fs_of(w, t)?.umask;
    let mode = a[2] as u32;
    let kind = match mode & S_IFMT {
        0 | S_IFREG => Kind::File {
            pages: PageList::new(),
            size: 0,
        },
        S_IFSOCK => Kind::SocketName,
        S_IFIFO => {
            crate::calls::refused_code(w, "mknod", mode as u64);
            return Err(EPERM);
        }
        S_IFCHR | S_IFBLK => return Err(EPERM),
        S_IFDIR => return Err(EPERM),
        _ => return Err(EINVAL),
    };
    let spot = free_spot(w, from, &path)?;
    if spot.slash {
        return Err(ENOENT);
    }
    let rights = (mode & 0o7777 & !umask) as u16;
    make_told(w, spot.dir, &spot.name, kind, rights)?;
    Ok(0)
}

pub fn sys_mknod(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    sys_mknodat(w, t, &[HERE, a[0], a[1], a[2], 0, 0])
}

// ---------------------------------------------------------------------------
// Removing and renaming
// ---------------------------------------------------------------------------

fn remove_file(w: &mut World, t: Tid, dirfd: i32, path_at: u64) -> Res {
    let path = path_arg(w, t, path_at)?;
    let from = start_of(w, t, dirfd, &path)?;
    let spot = locate(view(w), from, &path, Follow::Never, &mut 0)?;
    if spot.last != Last::Name {
        return Err(EISDIR);
    }
    let ino = match spot.found.ok_or(ENOENT)? {
        Found::Node(ino) => ino,
        Found::FdLink(..) => return Err(EPERM),
    };
    let node = w.files.node(ino)?;
    if matches!(node.kind, Kind::Folder(_) | Kind::FdDir(_)) {
        return Err(EISDIR);
    }
    if spot.slash {
        return Err(ENOTDIR);
    }
    if node.fixed {
        return Err(EPERM);
    }
    unname_told(w, spot.dir, &spot.name).map(|()| 0)
}

fn remove_folder(w: &mut World, t: Tid, dirfd: i32, path_at: u64) -> Res {
    let path = path_arg(w, t, path_at)?;
    let from = start_of(w, t, dirfd, &path)?;
    let spot = locate(view(w), from, &path, Follow::Never, &mut 0)?;
    match spot.last {
        Last::Name => {}
        Last::Dot => return Err(EINVAL),
        Last::DotDot => return Err(ENOTEMPTY),
        Last::Root => return Err(EBUSY),
    }
    let ino = match spot.found.ok_or(ENOENT)? {
        Found::Node(ino) => ino,
        Found::FdLink(..) => return Err(ENOTDIR),
    };
    let node = w.files.node(ino)?;
    match &node.kind {
        Kind::Folder(_) | Kind::FdDir(_) if node.fixed => return Err(EPERM),
        Kind::Folder(names) if !names.is_empty() => return Err(ENOTEMPTY),
        Kind::Folder(_) => {}
        _ => return Err(ENOTDIR),
    }
    unname_told(w, spot.dir, &spot.name).map(|()| 0)
}

/// unlinkat: takes away a file, or with AT_REMOVEDIR an empty folder.
pub fn sys_unlinkat(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    match a[2] as u32 {
        0 => remove_file(w, t, a[0] as i32, a[1]),
        AT_REMOVEDIR => remove_folder(w, t, a[0] as i32, a[1]),
        _ => Err(EINVAL),
    }
}

pub fn sys_unlink(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    remove_file(w, t, AT_FDCWD, a[0])
}

pub fn sys_rmdir(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    remove_folder(w, t, AT_FDCWD, a[0])
}

/// renameat2: gives something another name, in any folder. What is at the new
/// name goes away in the same step, unless RENAME_NOREPLACE forbids it.
/// Exchanging two names (RENAME_EXCHANGE) answers EINVAL, as a file system
/// does that cannot do it.
pub fn sys_renameat2(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    let flags = a[4] as u32;
    if flags & !RENAME_NOREPLACE != 0 {
        crate::calls::refused_code(w, "renameat2", flags as u64);
        return Err(EINVAL);
    }
    let from = path_arg(w, t, a[1])?;
    let to = path_arg(w, t, a[3])?;
    let start = start_of(w, t, a[0] as i32, &from)?;
    let goal = start_of(w, t, a[2] as i32, &to)?;
    let old = locate(view(w), start, &from, Follow::Never, &mut 0)?;
    let new = locate(view(w), goal, &to, Follow::Never, &mut 0)?;
    if old.last != Last::Name {
        return Err(EBUSY); // `.`, `..` and `/` cannot be moved
    }
    if new.last != Last::Name {
        // ... or replaced.
        return Err(if flags & RENAME_NOREPLACE != 0 {
            EEXIST
        } else {
            EBUSY
        });
    }
    let ino = match old.found.ok_or(ENOENT)? {
        Found::Node(ino) => ino,
        Found::FdLink(..) => return Err(EPERM),
    };
    if flags & RENAME_NOREPLACE != 0 && new.found.is_some() {
        return Err(EEXIST);
    }
    let node = w.files.node(ino)?;
    let is_folder = matches!(node.kind, Kind::Folder(_) | Kind::FdDir(_));
    if !is_folder && (old.slash || new.slash) {
        return Err(ENOTDIR);
    }
    let into_proc = w.files.node(new.dir)?.fixed;
    if node.fixed || into_proc {
        // Nothing in /proc moves, and nothing moves into it.
        return Err(match (node.fixed, into_proc) {
            (true, true) if new.found.is_none() => ENOENT,
            (true, true) => EPERM,
            _ => EXDEV,
        });
    }
    // A folder cannot move into itself or below itself.
    let below = |start: Ino, top: Ino| {
        let mut at = start;
        for _ in 0..PATH_MOST {
            if at == top {
                return true;
            }
            if at == ROOT {
                break;
            }
            match w.files.node(at) {
                Ok(n) => at = n.parent,
                Err(_) => break,
            }
        }
        false
    };
    if is_folder && below(new.dir, ino) {
        return Err(EINVAL);
    }
    let there = match new.found {
        Some(Found::Node(there)) => Some(there),
        Some(Found::FdLink(..)) => return Err(EPERM),
        None => None,
    };
    if let Some(there) = there {
        if below(old.dir, there) {
            return Err(ENOTEMPTY); // the new name is a folder that holds the old one
        }
        if there == ino {
            return Ok(0); // two names of one file: nothing happens
        }
        match &w.files.node(there)?.kind {
            Kind::Folder(_) if !is_folder => return Err(EISDIR),
            Kind::Folder(names) if !names.is_empty() => return Err(ENOTEMPTY),
            Kind::Folder(_) => {}
            _ if is_folder => return Err(ENOTDIR),
            _ => {}
        }
    }
    w.files.check_name(new.dir, &new.name, true)?;
    let now = stamp(w);
    // What is at the new name goes away; then the name changes hands. It
    // keeps one more user until all is told, so that its end comes last.
    if let Some(there) = there {
        w.files.node_mut(there)?.opened += 1;
        unname(w, new.dir, &new.name, now)?;
    }
    let sort = dtype(&w.files.node(ino)?.kind);
    w.files.folder_mut(old.dir)?.remove(&old.name);
    let name = w.files.folder_mut(new.dir)?.insert(&new.name, ino, sort);
    w.files.touch(old.dir, now);
    w.files.touch(new.dir, now);
    let node = w.files.node_mut(ino)?;
    (node.parent, node.name, node.ctime) = (new.dir, name, now);
    let cookie = w.files.watches.next_cookie();
    let bit = watch::kind_bit(w, ino);
    watch::told_name(w, old.dir, &old.name, bit, watch::IN_MOVED_FROM, cookie);
    watch::told_name(w, new.dir, &new.name, bit, watch::IN_MOVED_TO, cookie);
    if let Some(there) = there {
        watch::told_alone(w, there, watch::IN_ATTRIB | watch::kind_bit(w, there));
    }
    watch::told_alone(w, ino, watch::IN_MOVE_SELF);
    if let Some(there) = there {
        let_go(w, there);
    }
    Ok(0)
}

pub fn sys_renameat(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    sys_renameat2(w, t, &[a[0], a[1], a[2], a[3], 0, 0])
}

pub fn sys_rename(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    sys_renameat2(w, t, &[HERE, a[0], HERE, a[1], 0, 0])
}

// ---------------------------------------------------------------------------
// Rights, owner, times, attributes
// ---------------------------------------------------------------------------

fn set_rights(w: &mut World, ino: Ino, mode: u64) -> Res {
    let now = stamp(w);
    let node = w.files.node_mut(ino)?;
    (node.mode, node.ctime) = ((mode & 0o7777) as u16, now);
    watch::told(w, ino, watch::IN_ATTRIB);
    Ok(0)
}

pub fn sys_fchmodat(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    let ino = named(w, t, a[0] as i32, a[1], 0)?;
    set_rights(w, ino, a[2])
}

pub fn sys_chmod(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    sys_fchmodat(w, t, &[HERE, a[0], a[1], 0, 0, 0])
}

/// fchmod: the rights of the file behind a file number. Node's `copyFile`,
/// `cp` and git ask for it (8.4 lets it stand beside its lists).
pub fn sys_fchmod(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    let ino = node_of(w, t, a[0])?;
    set_rights(w, ino, a[1])
}

/// Gives a node another owner and another group; -1 leaves one as it is.
///
/// Every process is user 0 and nothing is checked against the owner (8.3).
/// The numbers are kept and shown by stat. A program that would run with the
/// rights of its owner loses that mark when the owner changes, as on Linux.
fn set_owner(w: &mut World, ino: Ino, uid: u64, gid: u64) -> Res {
    let now = stamp(w);
    let node = w.files.node_mut(ino)?;
    if ino == ANON {
        return Ok(0); // one node for all of them; it has no owner to change
    }
    let before = (node.uid, node.gid, node.mode);
    let given = uid as u32 != u32::MAX || gid as u32 != u32::MAX;
    if uid as u32 != u32::MAX {
        node.uid = uid as u32;
    }
    if gid as u32 != u32::MAX {
        node.gid = gid as u32;
    }
    if !matches!(node.kind, Kind::Folder(_) | Kind::FdDir(_)) {
        node.mode &= !0o4000;
        if node.mode & 0o010 != 0 {
            node.mode &= !0o2000;
        }
    }
    node.ctime = now;
    if given || before != (node.uid, node.gid, node.mode) {
        watch::told(w, ino, watch::IN_ATTRIB);
    }
    Ok(0)
}

pub fn sys_fchownat(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    let flags = a[4] as u32;
    if flags & !(AT_SYMLINK_NOFOLLOW | AT_EMPTY_PATH) != 0 {
        return Err(EINVAL);
    }
    let ino = named(w, t, a[0] as i32, a[1], flags)?;
    set_owner(w, ino, a[2], a[3])
}

pub fn sys_chown(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    sys_fchownat(w, t, &[HERE, a[0], a[1], a[2], 0, 0])
}

pub fn sys_lchown(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    sys_fchownat(
        w,
        t,
        &[HERE, a[0], a[1], a[2], AT_SYMLINK_NOFOLLOW as u64, 0],
    )
}

pub fn sys_fchown(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    let ino = node_of(w, t, a[0])?;
    set_owner(w, ino, a[1], a[2])
}

/// utimensat: sets the times of a file. `touch`, `cp -p`, `tar` and Node's
/// `utimes` ask for it (8.4 names it beside its lists).
pub fn sys_utimensat(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    let (dirfd, times_at, flags) = (a[0] as i32, a[2], a[3] as u32);
    if flags & !(AT_SYMLINK_NOFOLLOW | AT_EMPTY_PATH) != 0 {
        return Err(EINVAL);
    }
    let space = w.space_of(t)?;
    let now = stamp(w);
    let mut set = [Some(now), Some(now)];
    if times_at != 0 {
        let times: [Timespec; 2] = mem::read(w, space, times_at)?;
        for (slot, time) in set.iter_mut().zip(times) {
            *slot = match time.nsec {
                UTIME_NOW => Some(now),
                UTIME_OMIT => None,
                nsec if !(0..1_000_000_000).contains(&nsec) || time.sec < 0 => return Err(EINVAL),
                nsec => Some(time.sec as u64 * 1_000_000_000 + nsec as u64),
            };
        }
    }
    if set == [None, None] {
        return Ok(0); // Linux does not even look whether the file is there
    }
    let ino = if a[1] == 0 {
        // No path: the file number itself (futimens).
        ino_of(w, open_of(w, t, dirfd)?).ok_or(EINVAL)?
    } else {
        named(w, t, dirfd, a[1], flags)?
    };
    let node = w.files.node_mut(ino)?;
    if let Some(time) = set[0] {
        node.atime = time;
    }
    if let Some(time) = set[1] {
        node.mtime = time;
    }
    node.ctime = now;
    let what = match set {
        [Some(_), Some(_)] => watch::IN_ATTRIB,
        [Some(_), None] => watch::IN_ACCESS,
        _ => watch::IN_MODIFY,
    };
    watch::told(w, ino, what);
    Ok(0)
}

/// What the calls answer that read one extended attribute: the file must be
/// there, and it has no attribute of that name.
fn no_attribute(w: &mut World, t: Tid, name_at: u64) -> Res {
    let space = w.space_of(t)?;
    let name = mem::get_str(w, space, name_at, NAME_MOST)?;
    let known = [&b"user."[..], b"trusted.", b"security.", b"system."];
    if name.is_empty() {
        Err(ERANGE)
    } else if known.iter().any(|kind| name.starts_with(kind)) {
        Err(ENODATA)
    } else {
        Err(EOPNOTSUPP)
    }
}

/// The file whose attributes a call asks for. What lies in /proc can have none
/// at all, and says so in another way than a file that only has none.
fn may_have(w: &mut World, t: Tid, path_at: u64, flags: u32) -> Result<(), Errno> {
    match named(w, t, AT_FDCWD, path_at, flags) {
        Err(EPERM) => Err(EOPNOTSUPP), // the link /proc/PID/fd/N itself, which is no node
        Ok(ino) if w.files.node(ino)?.fixed => Err(EOPNOTSUPP),
        other => other.map(|_| ()),
    }
}

pub fn sys_getxattr(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    may_have(w, t, a[0], 0)?;
    no_attribute(w, t, a[1])
}

pub fn sys_lgetxattr(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    may_have(w, t, a[0], AT_SYMLINK_NOFOLLOW)?;
    no_attribute(w, t, a[1])
}

pub fn sys_fgetxattr(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    node_of(w, t, a[0])?;
    no_attribute(w, t, a[1])
}

/// The names of all extended attributes of a file: none, so 0 bytes.
pub fn sys_listxattr(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    none_of(may_have(w, t, a[0], 0))
}

pub fn sys_llistxattr(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    none_of(may_have(w, t, a[0], AT_SYMLINK_NOFOLLOW))
}

/// A list without a name in it, also for what can have no attributes.
fn none_of(found: Result<(), Errno>) -> Res {
    match found {
        Ok(()) | Err(EOPNOTSUPP) => Ok(0),
        Err(e) => Err(e),
    }
}

pub fn sys_flistxattr(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    node_of(w, t, a[0]).map(|_| 0)
}
