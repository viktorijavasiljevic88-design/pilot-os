//! watch.rs: inotify. A program asks to be told what happens to a file, or to
//! a folder and the things in it, and reads the news from a file number.
//! `node --watch`, `tail -f` and nearly every development server work so.
//!
//! # Where it is
//!
//! `Files.watches` holds every watcher (`Watcher`) with its watches and the
//! news that wait for it, and for each watched node who watches it. The open
//! file behind the program's file number knows only the number of its watcher.
//! So news can come in while any open file is in use.
//!
//! # Who tells
//!
//! The other parts of files.rs do their work first and then call one of these:
//!
//! - `used`: something was done through an open file (opened, read, written, closed);
//! - `told`: something was done to a node (rights, owner, times, length);
//! - `told_alone`: the same, but only a watcher of the node itself hears it;
//! - `told_name`: a name in a folder was made, removed or moved;
//! - `gone`: a node was removed for good. Its watches end.
//!
//! `used` and `told` reach the watchers of the node, and before them those of
//! the folder it lies in, who also get its name. The folder is the one that
//! the node remembers (`Node.parent`), so a file with several names is told
//! under the one by which it was opened last. If nobody watches anything,
//! each of them ends at once.
//!
//! The events and their order are those of Linux 6.18, compared with it by
//! `world/tests/process/watch.c`.

use super::*;
use alloc::collections::VecDeque;

pub(super) const IN_ACCESS: u32 = 0x001;
pub(super) const IN_MODIFY: u32 = 0x002;
pub(super) const IN_ATTRIB: u32 = 0x004;
const IN_CLOSE_WRITE: u32 = 0x008;
const IN_CLOSE_NOWRITE: u32 = 0x010;
pub(super) const IN_OPEN: u32 = 0x020;
pub(super) const IN_MOVED_FROM: u32 = 0x040;
pub(super) const IN_MOVED_TO: u32 = 0x080;
pub(super) const IN_CREATE: u32 = 0x100;
pub(super) const IN_DELETE: u32 = 0x200;
const IN_DELETE_SELF: u32 = 0x400;
pub(super) const IN_MOVE_SELF: u32 = 0x800;
const IN_ALL_EVENTS: u32 = 0xFFF;
const IN_Q_OVERFLOW: u32 = 0x4000;
const IN_IGNORED: u32 = 0x8000;
const IN_ONLYDIR: u32 = 0x0100_0000;
const IN_DONT_FOLLOW: u32 = 0x0200_0000;
const IN_EXCL_UNLINK: u32 = 0x0400_0000;
const IN_MASK_CREATE: u32 = 0x1000_0000;
const IN_MASK_ADD: u32 = 0x2000_0000;
const IN_ISDIR: u32 = 0x4000_0000;
const IN_ONESHOT: u32 = 0x8000_0000;
/// Every bit that `inotify_add_watch` knows. 0x2000 is IN_UNMOUNT.
const KNOWN: u32 = IN_ALL_EVENTS
    | 0x2000
    | IN_Q_OVERFLOW
    | IN_IGNORED
    | IN_ONLYDIR
    | IN_DONT_FOLLOW
    | IN_EXCL_UNLINK
    | IN_MASK_CREATE
    | IN_MASK_ADD
    | IN_ISDIR
    | IN_ONESHOT;
/// What a watch keeps of its mask.
const KEPT: u32 = IN_ALL_EVENTS | IN_EXCL_UNLINK | IN_ONESHOT;

/// The limits (contract, 8.6). `/proc/sys/fs/inotify/` shows them.
pub(super) const EVENTS_MOST: usize = 16_384;
pub(super) const WATCHERS_MOST: usize = 128;
pub(super) const WATCHES_MOST: usize = 65_536;

/// One piece of news. `name` is empty if it is about the watched node itself.
struct Event {
    watch: i32,
    what: u32,
    cookie: u32,
    name: Rc<[u8]>,
}

impl Event {
    /// Its length as a program reads it: 16 bytes, and the name with zero
    /// bytes behind it, filled up to a multiple of 16.
    fn len(&self) -> usize {
        match self.name.len() {
            0 => 16,
            n => 16 + (n + 1).next_multiple_of(16),
        }
    }
}

/// What `inotify_init` makes.
#[derive(Default)]
struct Watcher {
    /// By number of the watch: the node, and the mask with IN_EXCL_UNLINK and IN_ONESHOT.
    watches: BTreeMap<i32, (Ino, u32)>,
    /// The number of the newest watch. No number is used again.
    newest: i32,
    news: VecDeque<Event>,
    /// Some news were lost, and the piece that says so has not been read yet.
    lost: bool,
    /// Counts the news, for edge-triggered epoll.
    moves: u64,
}

impl Watcher {
    fn add(&mut self, event: Event) {
        let full = self.news.len() >= EVENTS_MOST || crate::calls::heap_is_low();
        let same = |old: &Event| {
            (old.watch, old.what) == (event.watch, event.what) && old.name == event.name
        };
        if full && self.lost {
            return; // the program will hear that some are lost
        } else if full {
            self.lost = true;
            self.news.push_back(Event {
                watch: -1,
                what: IN_Q_OVERFLOW,
                cookie: 0,
                name: Rc::from(&b""[..]),
            });
        } else if event.what & IN_IGNORED == 0 && self.news.back().is_some_and(same) {
            return; // the same as the last one that still waits: once is enough
        } else {
            self.news.push_back(event);
        }
        self.moves += 1;
    }
}

/// All watchers of the world.
#[derive(Default)]
pub(super) struct Watches {
    watchers: BTreeMap<u32, Watcher>,
    newest: u32,
    /// Who watches a node: the watcher, and the number of its watch.
    of_node: BTreeMap<Ino, Vec<(u32, i32)>>,
    /// Joins the two pieces of news about one move.
    cookie: u32,
}

impl Watches {
    /// A new number that joins IN_MOVED_FROM with IN_MOVED_TO.
    pub(super) fn next_cookie(&mut self) -> u32 {
        self.cookie = self.cookie.wrapping_add(1).max(1);
        self.cookie
    }

    /// Ends one watch. The program is told with IN_IGNORED.
    fn end(&mut self, watcher: u32, number: i32) -> bool {
        let Some(one) = self.watchers.get_mut(&watcher) else {
            return false;
        };
        let Some((ino, _)) = one.watches.remove(&number) else {
            return false;
        };
        one.add(Event {
            watch: number,
            what: IN_IGNORED,
            cookie: 0,
            name: Rc::from(&b""[..]),
        });
        self.unlist(ino, watcher);
        true
    }

    fn unlist(&mut self, ino: Ino, watcher: u32) {
        if let Some(list) = self.of_node.get_mut(&ino) {
            list.retain(|(w, _)| *w != watcher);
            if list.is_empty() {
                self.of_node.remove(&ino);
            }
        }
    }
}

/// Gives a piece of news to everyone who watches the node `at` and asked for it.
/// `nameless`: it came through an open file that has no name any more.
fn give(w: &mut World, at: Ino, what: u32, cookie: u32, name: &Rc<[u8]>, nameless: bool) {
    let watches = &mut w.files.watches;
    let Some(list) = watches.of_node.get(&at).cloned() else {
        return;
    };
    let mut any = false;
    for (watcher, number) in list {
        let Some(one) = watches.watchers.get_mut(&watcher) else {
            continue;
        };
        let mask = one.watches.get(&number).map_or(0, |(_, mask)| *mask);
        if mask & what & IN_ALL_EVENTS == 0 || nameless && mask & IN_EXCL_UNLINK != 0 {
            continue;
        }
        one.add(Event {
            watch: number,
            what,
            cookie,
            name: name.clone(),
        });
        if mask & IN_ONESHOT != 0 {
            watches.end(watcher, number);
        }
        any = true;
    }
    if any {
        crate::core::changed(w);
    }
}

fn tell(w: &mut World, ino: Ino, what: u32, by_file: bool) {
    if w.files.watches.of_node.is_empty() {
        return;
    }
    let Ok(node) = w.files.node(ino) else { return };
    let what = what | folder_bit(&node.kind);
    let nameless = by_file && node.links == 0;
    let (folder, name) = (node.parent, node.name.clone());
    if folder != ino {
        give(w, folder, what, 0, &name, nameless);
    }
    give(w, ino, what, 0, &Rc::from(&b""[..]), nameless);
}

fn folder_bit(kind: &Kind) -> u32 {
    match kind {
        Kind::Folder(_) | Kind::FdDir(_) => IN_ISDIR,
        _ => 0,
    }
}

/// Something was done to a node.
pub(super) fn told(w: &mut World, ino: Ino, what: u32) {
    tell(w, ino, what, false);
}

/// Something was done through an open file.
pub(super) fn used(w: &mut World, id: OpenId, what: u32) {
    if !w.files.watches.of_node.is_empty()
        && let Some(ino) = ino_of(w, id)
    {
        tell(w, ino, what, true);
    }
}

/// An open file is about to be closed for good.
pub(super) fn closed(w: &mut World, id: OpenId) {
    match flags(w, id) {
        how if how & O_PATH != 0 => {}
        how if how & O_ACCMODE == O_RDONLY => used(w, id, IN_CLOSE_NOWRITE),
        _ => used(w, id, IN_CLOSE_WRITE),
    }
}

/// Something was done to a node that its folder does not hear: its number of
/// names has changed (IN_ATTRIB), or it was moved (IN_MOVE_SELF).
pub(super) fn told_alone(w: &mut World, ino: Ino, what: u32) {
    if !w.files.watches.of_node.is_empty() {
        give(w, ino, what, 0, &Rc::from(&b""[..]), false);
    }
}

/// A name in the folder `dir` was made, removed or moved. `ino` is what it names or named.
pub(super) fn told_name(w: &mut World, dir: Ino, name: &[u8], kind: u32, what: u32, cookie: u32) {
    if w.files.watches.of_node.contains_key(&dir) {
        give(w, dir, what | kind, cookie, &Rc::from(name), false);
    }
}

/// For `told_name`: the bit that says that a node is a folder.
pub(super) fn kind_bit(w: &World, ino: Ino) -> u32 {
    w.files.node(ino).map_or(0, |node| folder_bit(&node.kind))
}

/// A node has no name and no user any more. Its watches end.
pub(super) fn gone(w: &mut World, ino: Ino) {
    let Some(list) = w.files.watches.of_node.get(&ino).cloned() else {
        return;
    };
    told_alone(w, ino, IN_DELETE_SELF);
    for (watcher, number) in list {
        w.files.watches.end(watcher, number);
    }
    crate::core::changed(w);
}

// For the parts of the world kernel that touch a file without a Linux call.

/// The first bytes of a program were read, to start it.
pub(crate) fn looked_into(w: &mut World, id: OpenId) {
    used(w, id, IN_ACCESS);
}

/// The tool `write` has written through an open file.
pub(crate) fn written(w: &mut World, id: OpenId) {
    used(w, id, IN_MODIFY);
}

/// The tool `write` has changed a text in a file: told as if a program had
/// opened, written and closed it.
pub(crate) fn rewritten(w: &mut World, ino: Ino) {
    for what in [IN_OPEN, IN_MODIFY, IN_CLOSE_WRITE] {
        told(w, ino, what);
    }
}

// ---------------------------------------------------------------------------
// The open file, and the calls
// ---------------------------------------------------------------------------

struct WatchOpen {
    watcher: u32,
}

impl WatchOpen {
    fn watcher<'a>(&self, w: &'a World) -> Option<&'a Watcher> {
        w.files.watches.watchers.get(&self.watcher)
    }
}

impl Open for WatchOpen {
    /// As many whole pieces of news as fit. EINVAL if the first one does not.
    fn read(&mut self, w: &mut World, _at: Option<u64>, to: &mut [u8]) -> Io {
        let Some(one) = w.files.watches.watchers.get_mut(&self.watcher) else {
            return Io::Fail(EBADF);
        };
        let mut done = 0;
        while let Some(event) = one.news.front() {
            let len = event.len();
            if done + len > to.len() {
                if done == 0 {
                    return Io::Fail(EINVAL);
                }
                break;
            }
            let piece = &mut to[done..done + len];
            piece.fill(0);
            piece[..4].copy_from_slice(&event.watch.to_le_bytes());
            piece[4..8].copy_from_slice(&event.what.to_le_bytes());
            piece[8..12].copy_from_slice(&event.cookie.to_le_bytes());
            piece[12..16].copy_from_slice(&(len as u32 - 16).to_le_bytes());
            piece[16..16 + event.name.len()].copy_from_slice(&event.name);
            one.lost &= event.what != IN_Q_OVERFLOW;
            done += len;
            one.news.pop_front();
        }
        if done == 0 { Io::Wait } else { Io::Done(done) }
    }

    fn write(&mut self, _w: &mut World, _at: Option<u64>, _from: &[u8]) -> Io {
        Io::Fail(EBADF)
    }

    fn ready(&self, w: &World) -> u32 {
        match self.watcher(w) {
            Some(one) if !one.news.is_empty() => POLLIN,
            _ => 0,
        }
    }

    fn page(&mut self, _w: &mut World, _n: u64) -> Result<u32, Errno> {
        Err(ENODEV)
    }

    fn ioctl(&mut self, w: &mut World, what: u32, arg: u64, m: &mut Memory) -> Result<i64, Errno> {
        if what != FIONREAD {
            return Err(ENOTTY);
        }
        let waiting: usize = self
            .watcher(w)
            .map_or(0, |one| one.news.iter().map(Event::len).sum());
        m.put(w, arg, &(waiting as i32).to_le_bytes())?;
        Ok(0)
    }

    fn close(&mut self, w: &mut World) {
        let watches = &mut w.files.watches;
        if let Some(one) = watches.watchers.remove(&self.watcher) {
            for (ino, _) in one.watches.into_values() {
                watches.unlist(ino, self.watcher);
            }
        }
    }

    fn pulse(&self, w: &World) -> u64 {
        self.watcher(w).map_or(0, |one| 1 + one.moves)
    }

    fn label(&self, _w: &World) -> Vec<u8> {
        b"anon_inode:inotify".to_vec()
    }

    fn watcher(&self) -> Option<u32> {
        Some(self.watcher)
    }
}

pub fn sys_inotify_init1(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    let flags = a[0] as u32;
    if flags & !(O_CLOEXEC | O_NONBLOCK) != 0 {
        return Err(EINVAL);
    }
    need_free_fd(w, t)?;
    let watches = &mut w.files.watches;
    if watches.watchers.len() >= WATCHERS_MOST {
        return Err(EMFILE);
    }
    watches.newest = watches.newest.wrapping_add(1);
    let watcher = watches.newest;
    watches.watchers.insert(watcher, Watcher::default());
    let id = install(w, Box::new(WatchOpen { watcher }), flags & O_NONBLOCK);
    give_fd(w, t, id, flags & O_CLOEXEC != 0, 0)
}

pub fn sys_inotify_init(w: &mut World, t: Tid, _a: &[u64; 6]) -> Res {
    sys_inotify_init1(w, t, &[0; 6])
}

/// The watcher behind a file number. EINVAL for any other open file.
fn watcher_of(w: &World, t: Tid, fd: u64) -> Result<u32, Errno> {
    let id = open_of(w, t, fd as i32)?;
    let open = w.files.seat(id).and_then(|s| s.open.as_ref());
    open.and_then(|open| open.watcher()).ok_or(EINVAL)
}

/// inotify_add_watch: watches a path, or changes what is asked of a watch that
/// the node has already. Gives the number of the watch.
pub fn sys_inotify_add_watch(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    let mask = a[2] as u32;
    if mask & KNOWN == 0 {
        return Err(EINVAL);
    }
    open_of(w, t, a[0] as i32)?;
    if mask & IN_MASK_ADD != 0 && mask & IN_MASK_CREATE != 0 {
        return Err(EINVAL);
    }
    let watcher = watcher_of(w, t, a[0])?;
    let path = path_arg(w, t, a[1])?;
    let from = start_of(w, t, AT_FDCWD, &path)?;
    let follow = match mask & IN_DONT_FOLLOW {
        0 => Follow::Yes,
        _ => Follow::No,
    };
    let ino = look_node(w, from, &path, follow)?;
    if mask & IN_ONLYDIR != 0 {
        view(w).need_folder(ino)?;
    }
    let watches = &mut w.files.watches;
    let full = watches
        .watchers
        .values()
        .map(|one| one.watches.len())
        .sum::<usize>()
        >= WATCHES_MOST;
    let one = watches.watchers.get_mut(&watcher).ok_or(EINVAL)?;
    let list = watches.of_node.entry(ino).or_default();
    if let Some((_, number)) = list.iter().find(|(other, _)| *other == watcher) {
        if mask & IN_MASK_CREATE != 0 {
            return Err(EEXIST);
        }
        if let Some((_, old)) = one.watches.get_mut(number) {
            let before = if mask & IN_MASK_ADD != 0 { *old } else { 0 };
            *old = before | mask & KEPT;
        }
        return Ok(*number as i64);
    }
    if full {
        if list.is_empty() {
            watches.of_node.remove(&ino);
        }
        return Err(ENOSPC);
    }
    one.newest += 1;
    one.watches.insert(one.newest, (ino, mask & KEPT));
    list.push((watcher, one.newest));
    Ok(one.newest as i64)
}

pub fn sys_inotify_rm_watch(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    let watcher = watcher_of(w, t, a[0])?;
    if !w.files.watches.end(watcher, a[1] as i32) {
        return Err(EINVAL);
    }
    crate::core::changed(w);
    Ok(0)
}
