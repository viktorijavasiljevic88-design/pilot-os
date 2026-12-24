//! files.rs: the file tree, the seed, open files and file numbers.
//!
//! Owner: agent B (with pipes.rs).
//!
//! # The three layers
//!
//! 1. **The tree** (contract, 8.6): folders, files, links and devices in
//!    world memory. Each is a `Node` and is named by its `Ino`. The bytes of
//!    a file are world pages. The files of the seed are used **in place**
//!    (8.1): the tree is built from the seed at the start, and a file's page
//!    list points at the pages where the image tool put its bytes.
//! 2. **Open files**: what a file number points to. Each is an object behind
//!    the trait `Open` (contract, 14.3) and is named by its `OpenId`. It has a
//!    count of holders: file numbers (dup and fork share one open file) and
//!    memory areas (a mapping keeps its file open).
//! 3. **File numbers** of a process: `Fds`, kept in `proc::Proc`. fork copies
//!    them (`Fds::fork`), execve closes some (`Fds::close_on_exec`), the end
//!    of a process closes all (`Fds::close_all`).
//!
//! # What is thin here
//!
//! This is the first slice. Missing or simple: of `/proc` the files `mem`
//! and `fd/` of a process (the others are there, with few facts); times of
//! files; hard links; statx; sendfile; a write that goes on after a wait.
//! See docs/build-notes/world-bench.md.

use crate::linux::*;
use crate::mem::{self, Memory, PAGE};
use crate::{Errno, Ino, Io, OpenId, Pid, Res, Tid, World};
use abi::{SEED_FILE, SEED_FOLDER, SEED_LINK, SeedEntry, SeedHead};
use alloc::boxed::Box;
use alloc::collections::BTreeMap;
use alloc::vec;
use alloc::vec::Vec;

/// The root folder.
pub const ROOT: Ino = 1;
/// A page of a file that was never written: it reads as zeros.
const HOLE: u32 = u32::MAX;
/// How many links a path may go through.
const LINKS_MOST: u32 = 40;
/// How many file numbers a process may have.
pub const FDS_MOST: usize = 1024;

// ---------------------------------------------------------------------------
// The tree
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dev {
    Null,
    Zero,
    Full,
    Random,
    Urandom,
    Tty,
    World,
}

pub enum Kind {
    Folder(BTreeMap<Vec<u8>, Ino>),
    /// World pages with the bytes, by page number of the file; `HOLE` reads as zeros.
    File {
        pages: Vec<u32>,
        size: u64,
    },
    Link(Vec<u8>),
    Device(Dev),
    /// A file of /proc: its text is made when it is opened.
    Text(Source),
    /// `/proc/self`: a link to the folder of the process that asks.
    SelfLink,
}

/// What a file of /proc tells (contract, 8.6).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    MemInfo,
    Version,
    Uptime,
    Filesystems,
    Mounts,
    CpuInfo,
    /// `/proc/pilot/refused`: the calls that were answered with -38.
    Refused,
    Status(Pid),
    Stat(Pid),
    Cmdline(Pid),
    Maps(Pid),
}

pub struct Node {
    pub kind: Kind,
    /// The rights, for example 0o755.
    pub mode: u16,
    /// How many names in the tree point to it.
    pub links: u32,
    /// How many open files use it. It lives until both counts are 0.
    pub opened: u32,
    /// The folder it lies in, and its name there. For a folder this is `..`.
    pub parent: Ino,
    pub name: Vec<u8>,
}

/// The tree and the table of open files.
pub struct Files {
    nodes: Vec<Option<Node>>,
    opens: Vec<Seat>,
    /// The process whose Linux call runs now (calls.rs sets it). `/proc/self` points to it.
    pub caller: Pid,
}

struct Seat {
    /// `None` while the object is in use (see `with_open`), or when the seat is free.
    open: Option<Box<dyn Open>>,
    holders: u32,
    /// The O_ flags that F_GETFL shows: how it was opened, O_APPEND, O_NONBLOCK.
    flags: u32,
}

/// Where the paths of a process start, and its umask. fork copies it.
#[derive(Clone, Copy, Debug)]
pub struct Fs {
    pub cwd: Ino,
    pub umask: u32,
}

impl Default for Fs {
    fn default() -> Fs {
        Fs {
            cwd: ROOT,
            umask: 0o022,
        }
    }
}

impl Default for Files {
    fn default() -> Files {
        Files::new()
    }
}

impl Files {
    /// A tree with an empty root folder.
    pub fn new() -> Files {
        let root = Node {
            kind: Kind::Folder(BTreeMap::new()),
            mode: 0o755,
            links: 1,
            opened: 0,
            parent: ROOT,
            name: Vec::new(),
        };
        Files {
            nodes: vec![None, Some(root)],
            opens: Vec::new(),
            caller: 0,
        }
    }

    pub fn node(&self, ino: Ino) -> Result<&Node, Errno> {
        self.nodes
            .get(ino as usize)
            .and_then(|n| n.as_ref())
            .ok_or(ENOENT)
    }

    pub fn node_mut(&mut self, ino: Ino) -> Result<&mut Node, Errno> {
        self.nodes
            .get_mut(ino as usize)
            .and_then(|n| n.as_mut())
            .ok_or(ENOENT)
    }

    fn folder(&self, ino: Ino) -> Result<&BTreeMap<Vec<u8>, Ino>, Errno> {
        match &self.node(ino)?.kind {
            Kind::Folder(names) => Ok(names),
            _ => Err(ENOTDIR),
        }
    }

    fn folder_mut(&mut self, ino: Ino) -> Result<&mut BTreeMap<Vec<u8>, Ino>, Errno> {
        match &mut self.node_mut(ino)?.kind {
            Kind::Folder(names) => Ok(names),
            _ => Err(ENOTDIR),
        }
    }

    /// Adds a new node under `name` in the folder `dir`.
    fn add(&mut self, dir: Ino, name: &[u8], kind: Kind, mode: u16) -> Result<Ino, Errno> {
        if name.is_empty()
            || name.len() > 255
            || name.contains(&b'/')
            || name == b"."
            || name == b".."
        {
            return Err(if name.len() > 255 {
                ENAMETOOLONG
            } else {
                EINVAL
            });
        }
        if self.folder(dir)?.contains_key(name) {
            return Err(EEXIST);
        }
        let node = Node {
            kind,
            mode: mode & 0o7777,
            links: 1,
            opened: 0,
            parent: dir,
            name: name.to_vec(),
        };
        let ino = match self.nodes.iter().skip(2).position(Option::is_none) {
            Some(free) => {
                self.nodes[free + 2] = Some(node);
                free + 2
            }
            None => {
                self.nodes.push(Some(node));
                self.nodes.len() - 1
            }
        } as Ino;
        self.folder_mut(dir)?.insert(name.to_vec(), ino);
        Ok(ino)
    }

    /// Follows a path from the folder `from`. `follow` = if the last name is
    /// a link, go where it points.
    pub fn walk(&self, from: Ino, path: &[u8], follow: bool) -> Result<Ino, Errno> {
        self.walk_links(from, path, follow, &mut 0)
    }

    fn walk_links(
        &self,
        from: Ino,
        path: &[u8],
        follow: bool,
        links: &mut u32,
    ) -> Result<Ino, Errno> {
        if path.is_empty() {
            return Err(ENOENT);
        }
        let mut at = if path[0] == b'/' { ROOT } else { from };
        let names: Vec<&[u8]> = path
            .split(|&c| c == b'/')
            .filter(|n| !n.is_empty())
            .collect();
        for (i, name) in names.iter().enumerate() {
            let last = i + 1 == names.len();
            let next = match *name {
                b"." => {
                    self.folder(at)?;
                    at
                }
                b".." => {
                    self.folder(at)?;
                    self.node(at)?.parent
                }
                name => *self.folder(at)?.get(name).ok_or(ENOENT)?,
            };
            let through = !last || follow || path.ends_with(b"/");
            at = match &self.node(next)?.kind {
                Kind::Link(to) if through => {
                    *links += 1;
                    if *links > LINKS_MOST {
                        return Err(ELOOP);
                    }
                    self.walk_links(at, to, true, links)?
                }
                Kind::SelfLink if through => *self
                    .folder(at)?
                    .get(number(self.caller as u64).as_slice())
                    .ok_or(ENOENT)?,
                _ => next,
            };
        }
        if path.ends_with(b"/") {
            self.folder(at)?;
        }
        Ok(at)
    }

    /// For a path that names something to make or to remove: the folder it
    /// lies in, and its last name.
    pub fn walk_parent<'a>(&self, from: Ino, path: &'a [u8]) -> Result<(Ino, &'a [u8]), Errno> {
        let trimmed = match path.iter().rposition(|&c| c != b'/') {
            Some(last) => &path[..=last],
            None => return Err(if path.is_empty() { ENOENT } else { EEXIST }), // "/" itself
        };
        match trimmed.iter().rposition(|&c| c == b'/') {
            None => {
                self.folder(from)?;
                Ok((from, trimmed))
            }
            Some(cut) => {
                let dir = if cut == 0 {
                    ROOT
                } else {
                    self.walk(from, &trimmed[..cut], true)?
                };
                self.folder(dir)?;
                Ok((dir, &trimmed[cut + 1..]))
            }
        }
    }

    /// The full path of a node, as getcwd and /proc/PID/exe show it.
    pub fn path_of(&self, ino: Ino) -> Vec<u8> {
        let mut parts: Vec<&[u8]> = Vec::new();
        let mut at = ino;
        while at != ROOT {
            let Ok(node) = self.node(at) else { break };
            parts.push(&node.name);
            at = node.parent;
        }
        if parts.is_empty() {
            return b"/".to_vec();
        }
        let mut path = Vec::new();
        for part in parts.iter().rev() {
            path.push(b'/');
            path.extend_from_slice(part);
        }
        path
    }

    /// What `stat` tells about a node.
    pub fn stat(&self, ino: Ino) -> Result<Stat, Errno> {
        let node = self.node(ino)?;
        let (kind, size, rdev) = match &node.kind {
            Kind::Folder(names) => (S_IFDIR, names.len() as u64 * 32, 0),
            Kind::File { size, .. } => (S_IFREG, *size, 0),
            Kind::Link(to) => (S_IFLNK, to.len() as u64, 0),
            Kind::SelfLink => (S_IFLNK, 0, 0),
            Kind::Device(dev) => (S_IFCHR, 0, device_number(*dev)),
            Kind::Text(_) => (S_IFREG, 0, 0),
        };
        Ok(Stat {
            dev: 1,
            ino: ino as u64,
            nlink: node.links.max(1) as u64,
            mode: kind | node.mode as u32,
            rdev,
            size: size as i64,
            blksize: PAGE as i64,
            blocks: (size.div_ceil(PAGE) * 8) as i64,
            ..Stat::default()
        })
    }
}

/// A number as decimal text.
fn number(n: u64) -> Vec<u8> {
    alloc::format!("{n}").into_bytes()
}

/// The numbers Linux gives these devices (major * 256 + minor).
fn device_number(dev: Dev) -> u64 {
    match dev {
        Dev::Null => 0x103,
        Dev::Zero => 0x105,
        Dev::Full => 0x107,
        Dev::Random => 0x108,
        Dev::Urandom => 0x109,
        Dev::Tty => 0x500,
        Dev::World => 0x1F00,
    }
}

/// Takes a node away if no name and no open file points to it any more, and
/// gives its pages back.
fn forget_if_unused(w: &mut World, ino: Ino) {
    let Ok(node) = w.files.node(ino) else { return };
    if node.links > 0 || node.opened > 0 || ino == ROOT {
        return;
    }
    if let Some(Node {
        kind: Kind::File { pages, .. },
        ..
    }) = w.files.nodes[ino as usize].take()
    {
        for page in pages.into_iter().filter(|&p| p != HOLE) {
            w.mem.pages.release(page);
        }
    }
}

/// Reads bytes of a file. Gives how many; fewer than asked only at its end.
pub fn read_node(w: &mut World, ino: Ino, at: u64, to: &mut [u8]) -> Result<usize, Errno> {
    let Kind::File { pages, size } = &w.files.node(ino)?.kind else {
        return Err(EINVAL);
    };
    let n = (size.saturating_sub(at) as usize).min(to.len());
    let mut done = 0;
    while done < n {
        let pos = at + done as u64;
        let from = (pos % PAGE) as usize;
        let part = (PAGE as usize - from).min(n - done);
        match pages
            .get((pos / PAGE) as usize)
            .copied()
            .filter(|&p| p != HOLE)
        {
            Some(page) => {
                to[done..done + part].copy_from_slice(&w.mem.pages.bytes(page)[from..from + part])
            }
            None => to[done..done + part].fill(0),
        }
        done += part;
    }
    Ok(n)
}

/// The world page that holds page `n` of a file, made if it was a hole.
fn page_of_node(w: &mut World, ino: Ino, n: u64) -> Result<u32, Errno> {
    let Kind::File { pages, .. } = &w.files.node(ino)?.kind else {
        return Err(ENODEV);
    };
    if let Some(page) = pages.get(n as usize).copied().filter(|&p| p != HOLE) {
        return Ok(page);
    }
    let page = w.mem.pages.alloc().ok_or(ENOSPC)?;
    let Kind::File { pages, .. } = &mut w.files.node_mut(ino)?.kind else {
        return Err(ENODEV);
    };
    if pages.len() <= n as usize {
        pages.resize(n as usize + 1, HOLE);
    }
    pages[n as usize] = page;
    Ok(page)
}

/// Writes bytes into a file and makes it longer if needed.
pub fn write_node(w: &mut World, ino: Ino, at: u64, from: &[u8]) -> Result<usize, Errno> {
    let mut done = 0;
    while done < from.len() {
        let pos = at + done as u64;
        let to = (pos % PAGE) as usize;
        let part = (PAGE as usize - to).min(from.len() - done);
        let page = match page_of_node(w, ino, pos / PAGE) {
            Ok(page) => page,
            Err(e) if done == 0 => return Err(e),
            Err(_) => break,
        };
        w.mem.pages.bytes(page)[to..to + part].copy_from_slice(&from[done..done + part]);
        done += part;
        if let Kind::File { size, .. } = &mut w.files.node_mut(ino)?.kind {
            *size = (*size).max(pos + part as u64);
        }
    }
    Ok(done)
}

/// Sets the length of a file. Pages behind the new end are given back.
pub fn truncate_node(w: &mut World, ino: Ino, to: u64) -> Result<(), Errno> {
    let Kind::File { pages, size } = &mut w.files.node_mut(ino)?.kind else {
        return Err(EINVAL);
    };
    *size = to;
    let keep = to.div_ceil(PAGE) as usize;
    let gone: Vec<u32> = if pages.len() > keep {
        pages.split_off(keep)
    } else {
        Vec::new()
    };
    // The rest of the last page must read as zeros if the file grows again.
    let last = if !to.is_multiple_of(PAGE) {
        pages.get(keep - 1).copied().filter(|&p| p != HOLE)
    } else {
        None
    };
    for page in gone.into_iter().filter(|&p| p != HOLE) {
        w.mem.pages.release(page);
    }
    if let Some(page) = last {
        w.mem.pages.bytes(page)[(to % PAGE) as usize..].fill(0);
    }
    Ok(())
}

/// The whole content of a file. For the world kernel's own use (the hand, the loader of `#!`).
pub fn read_all(w: &mut World, ino: Ino) -> Result<Vec<u8>, Errno> {
    let size = match &w.files.node(ino)?.kind {
        Kind::File { size, .. } => *size as usize,
        Kind::Folder(_) => return Err(EISDIR),
        _ => return Err(EINVAL),
    };
    let mut bytes = vec![0; size];
    read_node(w, ino, 0, &mut bytes)?;
    Ok(bytes)
}

/// Makes every folder of a path that is not there yet (like `mkdir -p`). Gives the last one.
pub fn make_folders(w: &mut World, path: &[u8]) -> Result<Ino, Errno> {
    let mut at = ROOT;
    for name in path.split(|&c| c == b'/').filter(|n| !n.is_empty()) {
        at = match w.files.folder(at)?.contains_key(name) {
            true => w.files.walk(at, name, true)?, // it may be a link to a folder
            false => w
                .files
                .add(at, name, Kind::Folder(BTreeMap::new()), 0o755)?,
        };
        w.files.folder(at)?;
    }
    Ok(at)
}

/// Builds the tree from the seed (contract, 8.1) and adds the devices of
/// 8.6. The files of the seed stay where they are: their page lists point
/// into the seed.
pub fn load_seed(w: &mut World) -> Result<(), &'static str> {
    let (pages, seed_at, seed_len) = (w.info().pages, w.info().seed, w.info().seed_len);
    let world_len = pages as u64 * PAGE;
    let bad = "the seed of this world is damaged";
    if seed_at % 8 != 0
        || seed_at
            .checked_add(seed_len)
            .is_none_or(|end| end > world_len)
        || seed_len < 16
    {
        return Err(bad);
    }
    // SAFETY: the seed lies inside world memory, as just checked; SeedHead and
    // SeedEntry are plain numbers, read from addresses that are multiples of 8.
    let seed =
        unsafe { core::slice::from_raw_parts(w.base.add(seed_at as usize), seed_len as usize) };
    let head = unsafe { &*(seed.as_ptr() as *const SeedHead) };
    let table_end = 16u64 + head.count as u64 * 32;
    if table_end > seed_len || head.strings as u64 + head.strings_len as u64 > seed_len {
        return Err(bad);
    }
    let text = |at: u32, len: u32| seed.get(at as usize..at as usize + len as usize).ok_or(bad);
    for i in 0..head.count as usize {
        // SAFETY: inside the seed, as checked with `table_end`.
        let e = unsafe { &*(seed.as_ptr().add(16 + i * 32) as *const SeedEntry) };
        let path = text(e.path, e.path_len)?;
        let kind = match e.kind {
            SEED_FOLDER => Kind::Folder(BTreeMap::new()),
            SEED_LINK => Kind::Link(text(e.link, e.link_len)?.to_vec()),
            SEED_FILE => {
                let count = e.data_len.div_ceil(PAGE);
                let first = e.data_page as u64;
                if count > 0
                    && (first * PAGE < seed_at || (first + count) * PAGE > seed_at + seed_len)
                {
                    return Err(bad);
                }
                let pages: Vec<u32> = (first..first + count).map(|p| p as u32).collect();
                for &page in &pages {
                    w.mem.pages.adopt(page); // the file is its holder now
                }
                Kind::File {
                    pages,
                    size: e.data_len,
                }
            }
            _ => return Err(bad),
        };
        let (dir, name) = w
            .files
            .walk_parent(ROOT, path)
            .map_err(|_| "the seed names a file in a folder that it does not have")?;
        w.files
            .add(dir, name, kind, e.mode)
            .map_err(|_| "the seed names a path twice")?;
    }
    // The devices (8.6). Root may remove them like any other file.
    let dev = make_folders(w, b"/dev").map_err(|_| "/dev of the seed is not a folder")?;
    for (name, device) in [
        ("null", Dev::Null),
        ("zero", Dev::Zero),
        ("full", Dev::Full),
        ("random", Dev::Random),
        ("urandom", Dev::Urandom),
        ("tty", Dev::Tty),
        ("world", Dev::World),
    ] {
        let _ = w
            .files
            .add(dev, name.as_bytes(), Kind::Device(device), 0o666);
    }
    // CONTRACT? 8.6 lists what /proc holds, not how it is made. Here it is plain
    // nodes of the tree. The folder of a process is added when it starts and
    // taken away when it is gone (`proc_started`, `proc_gone`).
    let proc = make_folders(w, b"/proc").map_err(|_| "/proc of the seed is not a folder")?;
    let _ = w.files.add(proc, b"self", Kind::SelfLink, 0o777);
    for (name, source) in [
        ("meminfo", Source::MemInfo),
        ("version", Source::Version),
        ("uptime", Source::Uptime),
        ("filesystems", Source::Filesystems),
        ("mounts", Source::Mounts),
        ("cpuinfo", Source::CpuInfo),
    ] {
        let _ = w
            .files
            .add(proc, name.as_bytes(), Kind::Text(source), 0o444);
    }
    if let Ok(pilot) = make_folders(w, b"/proc/pilot") {
        let _ = w
            .files
            .add(pilot, b"refused", Kind::Text(Source::Refused), 0o444);
    }
    Ok(())
}

/// A process has started: `/proc/PID` appears. proc.rs calls this.
pub fn proc_started(w: &mut World, pid: Pid) {
    let Ok(proc) = w.files.walk(ROOT, b"/proc", false) else {
        return;
    }; // root has removed /proc
    let Ok(folder) = w.files.add(
        proc,
        &number(pid as u64),
        Kind::Folder(BTreeMap::new()),
        0o555,
    ) else {
        return;
    };
    for (name, source) in [
        ("status", Source::Status(pid)),
        ("stat", Source::Stat(pid)),
        ("cmdline", Source::Cmdline(pid)),
        ("maps", Source::Maps(pid)),
    ] {
        let _ = w
            .files
            .add(folder, name.as_bytes(), Kind::Text(source), 0o444);
    }
    let exe = w.procs.get(pid).map(|p| p.exe.clone()).unwrap_or_default();
    let cwd = w
        .procs
        .get(pid)
        .map(|p| w.files.path_of(p.fs.cwd))
        .unwrap_or_default();
    let _ = w.files.add(folder, b"exe", Kind::Link(exe), 0o777);
    let _ = w.files.add(folder, b"cwd", Kind::Link(cwd), 0o777);
}

/// The program or the folder of a process has changed (execve, chdir): its links in /proc follow.
pub fn proc_changed(w: &mut World, pid: Pid) {
    let mut path = b"/proc/".to_vec();
    path.extend(number(pid as u64));
    let Ok(folder) = w.files.walk(ROOT, &path, false) else {
        return;
    };
    let Some(proc) = w.procs.get(pid) else { return };
    let (exe, cwd) = (proc.exe.clone(), w.files.path_of(proc.fs.cwd));
    for (name, target) in [(&b"exe"[..], exe), (&b"cwd"[..], cwd)] {
        let Some(&ino) = w
            .files
            .folder(folder)
            .ok()
            .and_then(|names| names.get(name))
        else {
            continue;
        };
        if let Ok(Node {
            kind: Kind::Link(to),
            ..
        }) = w.files.node_mut(ino)
        {
            *to = target;
        }
    }
}

/// A process is gone for good: `/proc/PID` disappears.
pub fn proc_gone(w: &mut World, pid: Pid) {
    let Ok(proc) = w.files.walk(ROOT, b"/proc", false) else {
        return;
    };
    let name = number(pid as u64);
    let Some(&folder) = w
        .files
        .folder(proc)
        .ok()
        .and_then(|names| names.get(name.as_slice()))
    else {
        return;
    };
    let inside: Vec<Vec<u8>> = w
        .files
        .folder(folder)
        .map(|names| names.keys().cloned().collect())
        .unwrap_or_default();
    for entry in inside {
        let _ = remove(w, folder, &entry, false);
    }
    let _ = remove(w, proc, &name, true);
}

/// The text of a file of /proc, as it is now.
fn text_of(w: &mut World, source: Source) -> Vec<u8> {
    use alloc::format;
    let proc_text =
        |w: &World, pid: Pid, f: &dyn Fn(&crate::proc::Proc) -> alloc::string::String| {
            w.procs.get(pid).map(f).unwrap_or_default().into_bytes()
        };
    let name_of = |p: &crate::proc::Proc| {
        alloc::string::String::from_utf8_lossy(p.exe.rsplit(|&c| c == b'/').next().unwrap_or(b""))
            .into_owned()
    };
    match source {
        Source::MemInfo => {
            let (total, free) = (
                w.mem.pages.total() as u64 * 4,
                w.mem.pages.free() as u64 * 4,
            );
            format!("MemTotal:       {total:8} kB\nMemFree:        {free:8} kB\nMemAvailable:   {free:8} kB\n").into_bytes()
        }
        Source::Version => format!(
            "Linux version {}.6.0-pilot (pilot@world) #1 Pilot OS\n",
            crate::proc::uname_major()
        )
        .into_bytes(),
        Source::Uptime => {
            let now = crate::core::now(w);
            format!(
                "{}.{:02} 0.00\n",
                now / 1_000_000_000,
                now % 1_000_000_000 / 10_000_000
            )
            .into_bytes()
        }
        Source::Filesystems => b"nodev\tpilot\n".to_vec(),
        Source::Mounts => b"pilot / pilot rw 0 0\n".to_vec(),
        Source::CpuInfo => b"processor\t: 0\nmodel name\t: a world of Pilot OS\n\n".to_vec(),
        Source::Refused => crate::calls::refused_text(w).into_bytes(),
        Source::Status(pid) => {
            let space = w.procs.get(pid).map(|p| p.space);
            let resident = space
                .and_then(|space| crate::mem::with(w, space, |m, _| m.resident()).ok())
                .unwrap_or(0)
                * 4;
            proc_text(w, pid, &|p| {
                let state = if p.ended.is_some() {
                    "Z (zombie)"
                } else {
                    "R (running)"
                };
                format!(
                    "Name:\t{}\nState:\t{state}\nTgid:\t{}\nPid:\t{}\nPPid:\t{}\nUid:\t0\t0\t0\t0\nGid:\t0\t0\t0\t0\nVmRSS:\t{resident:8} kB\nThreads:\t{}\n",
                    name_of(p),
                    p.pid,
                    p.pid,
                    p.parent,
                    p.threads.len().max(1)
                )
            })
        }
        Source::Stat(pid) => proc_text(w, pid, &|p| {
            let state = if p.ended.is_some() { 'Z' } else { 'R' };
            // pid (name) state ppid, then 48 more numbers that are all 0 here.
            let mut line = format!("{} ({}) {state} {}", p.pid, name_of(p), p.parent);
            for _ in 0..48 {
                line.push_str(" 0");
            }
            line.push('\n');
            line
        }),
        Source::Cmdline(pid) => w
            .procs
            .get(pid)
            .map(|p| {
                p.args
                    .iter()
                    .flat_map(|a| a.iter().copied().chain([0]))
                    .collect()
            })
            .unwrap_or_default(),
        Source::Maps(pid) => {
            let Some(space) = w.procs.get(pid).map(|p| p.space) else {
                return Vec::new();
            };
            let areas: Vec<(u64, crate::mem::Area)> =
                crate::mem::with(w, space, |m, _| m.areas().collect()).unwrap_or_default();
            let mut text = alloc::string::String::new();
            for (start, area) in areas {
                let right =
                    |bit: u32, letter: char| if area.prot & bit != 0 { letter } else { '-' };
                let shared = if area.flags & MAP_SHARED != 0 {
                    's'
                } else {
                    'p'
                };
                let (offset, path) = match area.file {
                    Some((open, offset)) => (
                        offset,
                        ino_of(w, open)
                            .map(|ino| w.files.path_of(ino))
                            .unwrap_or_default(),
                    ),
                    None => (0, Vec::new()),
                };
                text.push_str(&format!(
                    "{start:08x}-{:08x} {}{}{}{shared} {offset:08x} 00:00 0 {}\n",
                    area.end,
                    right(PROT_READ, 'r'),
                    right(PROT_WRITE, 'w'),
                    right(PROT_EXEC, 'x'),
                    alloc::string::String::from_utf8_lossy(&path)
                ));
            }
            text.into_bytes()
        }
    }
}

/// An open file of /proc: the text as it was when it was opened.
struct TextOpen {
    ino: Ino,
    text: Vec<u8>,
    pos: u64,
}

impl Open for TextOpen {
    fn read(&mut self, _w: &mut World, at: Option<u64>, to: &mut [u8]) -> Io {
        let from = (at.unwrap_or(self.pos) as usize).min(self.text.len());
        let n = (self.text.len() - from).min(to.len());
        to[..n].copy_from_slice(&self.text[from..from + n]);
        if at.is_none() {
            self.pos = (from + n) as u64;
        }
        Io::Done(n)
    }

    fn write(&mut self, _w: &mut World, _at: Option<u64>, _from: &[u8]) -> Io {
        Io::Fail(EACCES)
    }

    fn ready(&self, _w: &World) -> u32 {
        POLLIN
    }

    fn page(&mut self, _w: &mut World, _n: u64) -> Result<u32, Errno> {
        Err(ENODEV)
    }

    fn ioctl(
        &mut self,
        _w: &mut World,
        _what: u32,
        _arg: u64,
        _m: &mut Memory,
    ) -> Result<i64, Errno> {
        Err(ENOTTY)
    }

    fn stat(&self, w: &World) -> Result<Stat, Errno> {
        w.files.stat(self.ino)
    }

    fn seek(&mut self, _w: &mut World, offset: i64, whence: u32) -> Result<u64, Errno> {
        let base = match whence {
            SEEK_SET => 0,
            SEEK_CUR => self.pos as i64,
            SEEK_END => self.text.len() as i64,
            _ => return Err(EINVAL),
        };
        self.pos = base
            .checked_add(offset)
            .filter(|&to| to >= 0)
            .ok_or(EINVAL)? as u64;
        Ok(self.pos)
    }

    fn ino(&self) -> Option<Ino> {
        Some(self.ino)
    }

    fn close(&mut self, w: &mut World) {
        if let Ok(node) = w.files.node_mut(self.ino) {
            node.opened = node.opened.saturating_sub(1);
        }
        forget_if_unused(w, self.ino);
    }
}

// ---------------------------------------------------------------------------
// Open files
// ---------------------------------------------------------------------------

/// Anything behind a file number (contract, 14.3). files.rs, pipes.rs and
/// http.rs have such things. The first five functions are those of the
/// contract. The others have a body here, so a new kind of open file needs
/// only what is special about it. New functions must come with a body too.
pub trait Open {
    /// Reads. `at` = None reads at its own position, which then moves.
    fn read(&mut self, w: &mut World, at: Option<u64>, to: &mut [u8]) -> Io;
    fn write(&mut self, w: &mut World, at: Option<u64>, from: &[u8]) -> Io;
    /// The epoll bits that are true now (`linux::POLLIN`, ...).
    fn ready(&self, w: &World) -> u32;
    /// The world page with bytes `n * 4096` onward, for mmap.
    fn page(&mut self, w: &mut World, n: u64) -> Result<u32, Errno>;
    fn ioctl(&mut self, w: &mut World, what: u32, arg: u64, m: &mut Memory) -> Result<i64, Errno>;

    /// What fstat tells.
    fn stat(&self, _w: &World) -> Result<Stat, Errno> {
        Ok(Stat {
            mode: S_IFCHR | 0o600,
            blksize: PAGE as i64,
            ..Stat::default()
        })
    }
    /// lseek. `Err(ESPIPE)` for what has no position.
    fn seek(&mut self, _w: &mut World, _offset: i64, _whence: u32) -> Result<u64, Errno> {
        Err(ESPIPE)
    }
    /// The file of the tree behind it, if it is one.
    fn ino(&self) -> Option<Ino> {
        None
    }
    /// The last holder let go.
    fn close(&mut self, _w: &mut World) {}
}

/// Puts a new open file into the table. It has one holder: the caller.
/// `flags` are its O_ flags (how it was opened, O_APPEND, O_NONBLOCK).
pub fn install(w: &mut World, open: Box<dyn Open>, flags: u32) -> OpenId {
    let seat = Seat {
        open: Some(open),
        holders: 1,
        flags,
    };
    match w.files.opens.iter().position(|s| s.holders == 0) {
        Some(free) => {
            w.files.opens[free] = seat;
            free as OpenId
        }
        None => {
            w.files.opens.push(seat);
            (w.files.opens.len() - 1) as OpenId
        }
    }
}

/// One more holder of an open file: a file number, or a memory area.
pub fn hold(w: &mut World, id: OpenId) {
    if let Some(seat) = w.files.opens.get_mut(id as usize) {
        seat.holders += 1;
    }
}

/// One holder less. The last one closes it.
pub fn release(w: &mut World, id: OpenId) {
    let Some(seat) = w.files.opens.get_mut(id as usize) else {
        return;
    };
    if seat.holders > 1 {
        seat.holders -= 1;
        return;
    }
    if seat.holders == 1 {
        if let Some(mut open) = seat.open.take() {
            open.close(w);
        }
        w.files.opens[id as usize].holders = 0;
        crate::core::changed(w);
    }
}

/// Runs `f` with an open file. While `f` runs, the object is not in the
/// table: using the same `OpenId` again inside `f` gives EBADF.
pub fn with_open<R>(
    w: &mut World,
    id: OpenId,
    f: impl FnOnce(&mut dyn Open, &mut World) -> R,
) -> Result<R, Errno> {
    let mut open = w
        .files
        .opens
        .get_mut(id as usize)
        .filter(|s| s.holders > 0)
        .and_then(|s| s.open.take())
        .ok_or(EBADF)?;
    let result = f(open.as_mut(), w);
    w.files.opens[id as usize].open = Some(open);
    Ok(result)
}

pub fn read(w: &mut World, id: OpenId, at: Option<u64>, to: &mut [u8]) -> Io {
    with_open(w, id, |open, w| open.read(w, at, to)).unwrap_or(Io::Fail(EBADF))
}

pub fn write(w: &mut World, id: OpenId, at: Option<u64>, from: &[u8]) -> Io {
    with_open(w, id, |open, w| open.write(w, at, from)).unwrap_or(Io::Fail(EBADF))
}

/// The epoll bits of an open file that are true now. POLLNVAL if it does not exist.
pub fn ready(w: &World, id: OpenId) -> u32 {
    match w
        .files
        .opens
        .get(id as usize)
        .filter(|s| s.holders > 0)
        .and_then(|s| s.open.as_ref())
    {
        Some(open) => open.ready(w),
        None => POLLNVAL,
    }
}

/// The world page with bytes `n * 4096` onward of an open file, for mmap.
pub fn page(w: &mut World, id: OpenId, n: u64) -> Result<u32, Errno> {
    with_open(w, id, |open, w| open.page(w, n))?
}

/// The O_ flags of an open file.
pub fn flags(w: &World, id: OpenId) -> u32 {
    w.files.opens.get(id as usize).map_or(0, |s| s.flags)
}

/// The file of the tree behind an open file.
pub fn ino_of(w: &World, id: OpenId) -> Option<Ino> {
    w.files
        .opens
        .get(id as usize)
        .filter(|s| s.holders > 0)
        .and_then(|s| s.open.as_ref())
        .and_then(|o| o.ino())
}

/// How many open files there are. For tests and /proc.
pub fn open_count(w: &World) -> usize {
    w.files.opens.iter().filter(|s| s.holders > 0).count()
}

/// An open file or folder of the tree.
struct FileOpen {
    ino: Ino,
    pos: u64,
    flags: u32,
}

impl Open for FileOpen {
    fn read(&mut self, w: &mut World, at: Option<u64>, to: &mut [u8]) -> Io {
        if self.flags & O_ACCMODE == O_WRONLY {
            return Io::Fail(EBADF);
        }
        match read_node(w, self.ino, at.unwrap_or(self.pos), to) {
            Ok(n) => {
                if at.is_none() {
                    self.pos += n as u64;
                }
                Io::Done(n)
            }
            Err(_) => Io::Fail(EISDIR),
        }
    }

    fn write(&mut self, w: &mut World, at: Option<u64>, from: &[u8]) -> Io {
        if self.flags & O_ACCMODE == O_RDONLY {
            return Io::Fail(EBADF);
        }
        let size = match w.files.node(self.ino).map(|n| &n.kind) {
            Ok(Kind::File { size, .. }) => *size,
            _ => return Io::Fail(EBADF),
        };
        // O_APPEND: every write goes to the end, wherever the position is.
        let pos = if self.flags & O_APPEND != 0 {
            size
        } else {
            at.unwrap_or(self.pos)
        };
        match write_node(w, self.ino, pos, from) {
            Ok(n) => {
                if at.is_none() {
                    self.pos = pos + n as u64;
                }
                Io::Done(n)
            }
            Err(e) => Io::Fail(e),
        }
    }

    fn ready(&self, _w: &World) -> u32 {
        POLLIN | POLLOUT // a file never makes a program wait
    }

    fn page(&mut self, w: &mut World, n: u64) -> Result<u32, Errno> {
        let Kind::File { size, .. } = &w.files.node(self.ino)?.kind else {
            return Err(ENODEV);
        };
        if n * PAGE >= *size {
            return Err(ENXIO); // behind the end of the file
        }
        page_of_node(w, self.ino, n)
    }

    fn ioctl(
        &mut self,
        _w: &mut World,
        _what: u32,
        _arg: u64,
        _m: &mut Memory,
    ) -> Result<i64, Errno> {
        Err(ENOTTY) // TCGETS, TIOCGWINSZ, TIOCGPGRP: "not a terminal" (8.5)
    }

    fn stat(&self, w: &World) -> Result<Stat, Errno> {
        w.files.stat(self.ino)
    }

    fn seek(&mut self, w: &mut World, offset: i64, whence: u32) -> Result<u64, Errno> {
        let size = match &w.files.node(self.ino)?.kind {
            Kind::File { size, .. } => *size as i64,
            _ => 0,
        };
        let base = match whence {
            SEEK_SET => 0,
            SEEK_CUR => self.pos as i64,
            SEEK_END => size,
            _ => return Err(EINVAL),
        };
        let to = base
            .checked_add(offset)
            .filter(|&to| to >= 0)
            .ok_or(EINVAL)?;
        self.pos = to as u64;
        Ok(self.pos)
    }

    fn ino(&self) -> Option<Ino> {
        Some(self.ino)
    }

    fn close(&mut self, w: &mut World) {
        if let Ok(node) = w.files.node_mut(self.ino) {
            node.opened = node.opened.saturating_sub(1);
        }
        forget_if_unused(w, self.ino);
    }
}

/// An open device of /dev.
struct DevOpen {
    dev: Dev,
    ino: Ino,
    pos: u64,
}

impl Open for DevOpen {
    fn read(&mut self, w: &mut World, at: Option<u64>, to: &mut [u8]) -> Io {
        match self.dev {
            Dev::Null => Io::Done(0),
            Dev::Zero | Dev::Full => {
                to.fill(0);
                Io::Done(to.len())
            }
            Dev::Random | Dev::Urandom => {
                w.k.random(to);
                Io::Done(to.len())
            }
            Dev::Tty => Io::Fail(ENXIO),
            Dev::World => {
                // Any byte of the world by its offset, the running world kernel included (8.3).
                let pos = at.unwrap_or(self.pos);
                let n = ((w.pages as u64 * PAGE).saturating_sub(pos) as usize).min(to.len());
                // SAFETY: `pos + n` lies inside world memory.
                unsafe {
                    core::ptr::copy_nonoverlapping(w.base.add(pos as usize), to.as_mut_ptr(), n)
                };
                if at.is_none() {
                    self.pos = pos + n as u64;
                }
                Io::Done(n)
            }
        }
    }

    fn write(&mut self, w: &mut World, at: Option<u64>, from: &[u8]) -> Io {
        match self.dev {
            Dev::Null | Dev::Zero | Dev::Random | Dev::Urandom => Io::Done(from.len()),
            Dev::Full => Io::Fail(ENOSPC),
            Dev::Tty => Io::Fail(ENXIO),
            Dev::World => {
                let pos = at.unwrap_or(self.pos);
                let n = ((w.pages as u64 * PAGE).saturating_sub(pos) as usize).min(from.len());
                if n == 0 && !from.is_empty() {
                    return Io::Fail(ENOSPC);
                }
                // Root may write anywhere in its world, also over the world kernel
                // that runs this line. If that breaks it, the floor puts the world back (8.3).
                // SAFETY: `pos + n` lies inside world memory, which is all writable (5.3).
                unsafe { core::ptr::copy(from.as_ptr(), w.base.add(pos as usize), n) };
                if at.is_none() {
                    self.pos = pos + n as u64;
                }
                Io::Done(n)
            }
        }
    }

    fn ready(&self, _w: &World) -> u32 {
        POLLIN | POLLOUT
    }

    fn page(&mut self, w: &mut World, n: u64) -> Result<u32, Errno> {
        match self.dev {
            // Page n of /dev/world is world page n.
            Dev::World if n < w.pages as u64 => Ok(n as u32),
            _ => Err(ENODEV),
        }
    }

    fn ioctl(
        &mut self,
        _w: &mut World,
        _what: u32,
        _arg: u64,
        _m: &mut Memory,
    ) -> Result<i64, Errno> {
        Err(ENOTTY)
    }

    fn stat(&self, w: &World) -> Result<Stat, Errno> {
        w.files.stat(self.ino)
    }

    fn seek(&mut self, w: &mut World, offset: i64, whence: u32) -> Result<u64, Errno> {
        let base = match whence {
            SEEK_SET => 0,
            SEEK_CUR => self.pos as i64,
            SEEK_END if self.dev == Dev::World => (w.pages as u64 * PAGE) as i64,
            SEEK_END => 0,
            _ => return Err(EINVAL),
        };
        self.pos = base
            .checked_add(offset)
            .filter(|&to| to >= 0)
            .ok_or(EINVAL)? as u64;
        Ok(self.pos)
    }

    fn ino(&self) -> Option<Ino> {
        Some(self.ino)
    }

    fn close(&mut self, w: &mut World) {
        if let Ok(node) = w.files.node_mut(self.ino) {
            node.opened = node.opened.saturating_sub(1);
        }
        forget_if_unused(w, self.ino);
    }
}

/// Opens a node of the tree. Gives a new open file with one holder.
pub fn open_node(w: &mut World, ino: Ino, flags: u32) -> Result<OpenId, Errno> {
    if let Kind::Text(source) = w.files.node(ino)?.kind {
        if flags & O_ACCMODE != O_RDONLY {
            return Err(EACCES);
        }
        let text = text_of(w, source);
        w.files.node_mut(ino)?.opened += 1;
        return Ok(install(
            w,
            Box::new(TextOpen { ino, text, pos: 0 }),
            O_RDONLY,
        ));
    }
    let node = w.files.node_mut(ino)?;
    let open: Box<dyn Open> = match &node.kind {
        Kind::Folder(_) if flags & O_ACCMODE != O_RDONLY => return Err(EISDIR),
        Kind::Link(_) | Kind::SelfLink | Kind::Text(_) => return Err(ELOOP),
        Kind::Device(Dev::Tty) => return Err(ENXIO), // there is no terminal (8.6)
        Kind::Device(dev) => Box::new(DevOpen {
            dev: *dev,
            ino,
            pos: 0,
        }),
        Kind::File { .. } if flags & O_DIRECTORY != 0 => return Err(ENOTDIR),
        Kind::Folder(_) | Kind::File { .. } => Box::new(FileOpen { ino, pos: 0, flags }),
    };
    node.opened += 1;
    if flags & O_TRUNC != 0
        && flags & O_ACCMODE != O_RDONLY
        && matches!(node.kind, Kind::File { .. })
    {
        truncate_node(w, ino, 0)?;
    }
    Ok(install(
        w,
        open,
        flags & !(O_CREAT | O_EXCL | O_TRUNC | O_NOCTTY | O_CLOEXEC),
    ))
}

/// What openat does: follows `path` from the folder `from`, makes the file
/// if O_CREAT says so, and opens it.
pub fn open_path(
    w: &mut World,
    fs: &Fs,
    from: Ino,
    path: &[u8],
    flags: u32,
    mode: u32,
) -> Result<OpenId, Errno> {
    let follow = flags & O_NOFOLLOW == 0;
    let ino = match w.files.walk(from, path, follow) {
        Ok(_) if flags & O_CREAT != 0 && flags & O_EXCL != 0 => return Err(EEXIST),
        Ok(ino) => ino,
        Err(ENOENT) if flags & O_CREAT != 0 => {
            // A link whose target is missing: make the target.
            let (dir, name) = w.files.walk_parent(from, path)?;
            match w.files.folder(dir)?.get(name).copied() {
                Some(link) => match &w.files.node(link)?.kind {
                    Kind::Link(to) if follow => {
                        let to = to.clone();
                        return open_path(w, fs, dir, &to, flags, mode);
                    }
                    _ => return Err(ENOENT),
                },
                None => w.files.add(
                    dir,
                    name,
                    Kind::File {
                        pages: Vec::new(),
                        size: 0,
                    },
                    (mode & !fs.umask) as u16,
                )?,
            }
        }
        Err(e) => return Err(e),
    };
    open_node(w, ino, flags)
}

// ---------------------------------------------------------------------------
// File numbers
// ---------------------------------------------------------------------------

/// The file numbers of one process.
#[derive(Default)]
pub struct Fds {
    /// By file number: the open file, and whether execve closes it.
    slots: Vec<Option<(OpenId, bool)>>,
}

impl Fds {
    pub fn new() -> Fds {
        Fds::default()
    }

    /// The open file behind a file number.
    pub fn get(&self, fd: i32) -> Result<OpenId, Errno> {
        usize::try_from(fd)
            .ok()
            .and_then(|fd| self.slots.get(fd).copied().flatten())
            .map(|s| s.0)
            .ok_or(EBADF)
    }

    pub fn cloexec(&self, fd: i32) -> Result<bool, Errno> {
        usize::try_from(fd)
            .ok()
            .and_then(|fd| self.slots.get(fd).copied().flatten())
            .map(|s| s.1)
            .ok_or(EBADF)
    }

    pub fn set_cloexec(&mut self, fd: i32, on: bool) -> Result<(), Errno> {
        let slot = usize::try_from(fd)
            .ok()
            .and_then(|fd| self.slots.get_mut(fd))
            .and_then(|s| s.as_mut())
            .ok_or(EBADF)?;
        slot.1 = on;
        Ok(())
    }

    /// Gives the lowest free file number from `from` on to an open file. The
    /// table takes over the caller's hold on it.
    pub fn add(&mut self, id: OpenId, cloexec: bool, from: usize) -> Result<i32, Errno> {
        let fd = (from..FDS_MOST)
            .find(|&fd| self.slots.get(fd).is_none_or(|s| s.is_none()))
            .ok_or(EMFILE)?;
        if self.slots.len() <= fd {
            self.slots.resize(fd + 1, None);
        }
        self.slots[fd] = Some((id, cloexec));
        Ok(fd as i32)
    }

    /// Puts an open file at exactly this number. Gives what was there before;
    /// the caller must `release` that.
    pub fn put(&mut self, fd: i32, id: OpenId, cloexec: bool) -> Result<Option<OpenId>, Errno> {
        let fd = usize::try_from(fd)
            .ok()
            .filter(|&fd| fd < FDS_MOST)
            .ok_or(EBADF)?;
        if self.slots.len() <= fd {
            self.slots.resize(fd + 1, None);
        }
        Ok(self.slots[fd].replace((id, cloexec)).map(|s| s.0))
    }

    /// Takes a file number away. Gives its open file; the caller must `release` it.
    pub fn take(&mut self, fd: i32) -> Result<OpenId, Errno> {
        usize::try_from(fd)
            .ok()
            .and_then(|fd| self.slots.get_mut(fd))
            .and_then(|s| s.take())
            .map(|s| s.0)
            .ok_or(EBADF)
    }

    /// All file numbers in use, with their open files.
    pub fn list(&self) -> Vec<(i32, OpenId)> {
        self.slots
            .iter()
            .enumerate()
            .filter_map(|(fd, s)| s.map(|s| (fd as i32, s.0)))
            .collect()
    }

    /// fork: the same numbers for the same open files, each with one more holder.
    pub fn fork(&self, w: &mut World) -> Fds {
        for (_, id) in self.list() {
            hold(w, id);
        }
        Fds {
            slots: self.slots.clone(),
        }
    }

    /// execve: closes every file number that was opened with O_CLOEXEC.
    pub fn close_on_exec(&mut self, w: &mut World) {
        for slot in &mut self.slots {
            if let Some((id, true)) = *slot {
                *slot = None;
                release(w, id);
            }
        }
    }

    /// The end of a process: closes everything.
    pub fn close_all(&mut self, w: &mut World) {
        for (id, _) in core::mem::take(&mut self.slots).into_iter().flatten() {
            release(w, id);
        }
    }
}

/// The open file behind a file number of the process of thread `t`.
pub fn open_of(w: &World, t: Tid, fd: i32) -> Result<OpenId, Errno> {
    w.procs.get(w.pid_of(t)).ok_or(ESRCH)?.fds.get(fd)
}

/// Where the paths of thread `t` start.
fn fs_of(w: &World, t: Tid) -> Result<Fs, Errno> {
    Ok(w.procs.get(w.pid_of(t)).ok_or(ESRCH)?.fs)
}

/// The folder that a path of an `...at` call starts from.
fn base_of(w: &World, t: Tid, dirfd: i32) -> Result<Ino, Errno> {
    if dirfd == AT_FDCWD {
        return Ok(fs_of(w, t)?.cwd);
    }
    let ino = ino_of(w, open_of(w, t, dirfd)?).ok_or(ENOTDIR)?;
    w.files.folder(ino)?;
    Ok(ino)
}

/// Reads a path out of the memory of the calling program.
fn path_arg(w: &mut World, t: Tid, at: u64) -> Result<Vec<u8>, Errno> {
    let space = w.space_of(t)?;
    mem::get_str(w, space, at, 4096)
}

fn with_fds<R>(w: &mut World, t: Tid, f: impl FnOnce(&mut Fds) -> R) -> Result<R, Errno> {
    let pid = w.pid_of(t);
    Ok(f(&mut w.procs.get_mut(pid).ok_or(ESRCH)?.fds))
}

// ---------------------------------------------------------------------------
// The Linux calls of this file
// ---------------------------------------------------------------------------

/// How many bytes one step of read or write moves through the world kernel.
const CHUNK: usize = 65_536;

pub fn sys_openat(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    let (dirfd, flags, mode) = (a[0] as i32, a[2] as u32, a[3] as u32);
    let path = path_arg(w, t, a[1])?;
    let from = if path.first() == Some(&b'/') {
        ROOT
    } else {
        base_of(w, t, dirfd)?
    };
    let fs = fs_of(w, t)?;
    let id = open_path(w, &fs, from, &path, flags, mode)?;
    match with_fds(w, t, |fds| fds.add(id, flags & O_CLOEXEC != 0, 0))? {
        Ok(fd) => Ok(fd as i64),
        Err(e) => {
            release(w, id);
            Err(e)
        }
    }
}

pub fn sys_open(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    sys_openat(w, t, &[AT_FDCWD as u64, a[0], a[1], a[2], 0, 0])
}

pub fn sys_close(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    let id = with_fds(w, t, |fds| fds.take(a[0] as i32))??;
    release(w, id);
    Ok(0)
}

fn read_into(w: &mut World, t: Tid, fd: i32, to: u64, count: u64, at: Option<u64>) -> Res {
    let id = open_of(w, t, fd)?;
    let space = w.space_of(t)?;
    let nonblock = flags(w, id) & O_NONBLOCK != 0;
    let mut buffer = vec![0u8; (count as usize).min(CHUNK)];
    let mut done = 0u64;
    while done < count {
        let want = ((count - done) as usize).min(CHUNK);
        match read(w, id, at.map(|at| at + done), &mut buffer[..want]) {
            Io::Done(n) => {
                mem::put(w, space, to + done, &buffer[..n])?;
                done += n as u64;
                if n < want {
                    break;
                }
            }
            Io::Wait if done > 0 => break,
            Io::Wait if nonblock => return Err(EAGAIN),
            Io::Wait => return Err(crate::WAIT),
            Io::Fail(_) if done > 0 => break,
            Io::Fail(e) => return Err(e),
        }
    }
    Ok(done as i64)
}

fn write_from(w: &mut World, t: Tid, fd: i32, from: u64, count: u64, at: Option<u64>) -> Res {
    let id = open_of(w, t, fd)?;
    let space = w.space_of(t)?;
    let nonblock = flags(w, id) & O_NONBLOCK != 0;
    let mut buffer = vec![0u8; (count as usize).min(CHUNK)];
    let mut done = 0u64;
    while done < count || count == 0 {
        let want = ((count - done) as usize).min(CHUNK);
        mem::get(w, space, from + done, &mut buffer[..want])?;
        match write(w, id, at.map(|at| at + done), &buffer[..want]) {
            Io::Done(n) => {
                done += n as u64;
                if n < want || count == 0 {
                    break;
                }
            }
            // A call that has already moved bytes when it must wait ends with the
            // count so far (8.2, the restart rule). Linux does the same when a
            // signal interrupts such a write.
            Io::Wait if done > 0 => break,
            Io::Wait if nonblock => return Err(EAGAIN),
            Io::Wait => return Err(crate::WAIT),
            Io::Fail(_) if done > 0 => break,
            Io::Fail(EPIPE) => {
                crate::proc::signal_thread(w, t, SIGPIPE);
                return Err(EPIPE);
            }
            Io::Fail(e) => return Err(e),
        }
    }
    Ok(done as i64)
}

pub fn sys_read(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    read_into(w, t, a[0] as i32, a[1], a[2], None)
}

pub fn sys_write(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    write_from(w, t, a[0] as i32, a[1], a[2], None)
}

pub fn sys_pread64(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    read_into(w, t, a[0] as i32, a[1], a[2], Some(a[3]))
}

pub fn sys_pwrite64(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    write_from(w, t, a[0] as i32, a[1], a[2], Some(a[3]))
}

pub fn sys_lseek(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    let id = open_of(w, t, a[0] as i32)?;
    with_open(w, id, |open, w| open.seek(w, a[1] as i64, a[2] as u32))?.map(|pos| pos as i64)
}

pub fn sys_fstat(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    let id = open_of(w, t, a[0] as i32)?;
    let stat = with_open(w, id, |open, w| open.stat(w))??;
    let space = w.space_of(t)?;
    mem::write(w, space, a[1], &stat)?;
    Ok(0)
}

pub fn sys_newfstatat(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    let (dirfd, flags) = (a[0] as i32, a[3] as u32);
    let path = path_arg(w, t, a[1])?;
    let stat = if path.is_empty() && flags & AT_EMPTY_PATH != 0 {
        let id = open_of(w, t, dirfd)?;
        with_open(w, id, |open, w| open.stat(w))??
    } else {
        let from = if path.first() == Some(&b'/') {
            ROOT
        } else {
            base_of(w, t, dirfd)?
        };
        let ino = w
            .files
            .walk(from, &path, flags & AT_SYMLINK_NOFOLLOW == 0)?;
        w.files.stat(ino)?
    };
    let space = w.space_of(t)?;
    mem::write(w, space, a[2], &stat)?;
    Ok(0)
}

pub fn sys_stat(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    sys_newfstatat(w, t, &[AT_FDCWD as u64, a[0], a[1], 0, 0, 0])
}

pub fn sys_lstat(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    sys_newfstatat(
        w,
        t,
        &[
            AT_FDCWD as u64,
            a[0],
            a[1],
            AT_SYMLINK_NOFOLLOW as u64,
            0,
            0,
        ],
    )
}

pub fn sys_access(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    // Every process is user 0, and there are no permission checks (8.3): a file that exists can be used.
    let path = path_arg(w, t, a[0])?;
    let cwd = fs_of(w, t)?.cwd;
    w.files.walk(cwd, &path, true).map(|_| 0)
}

pub fn sys_readlinkat(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    let (dirfd, to, room) = (a[0] as i32, a[2], a[3] as usize);
    let path = path_arg(w, t, a[1])?;
    let target = {
        let from = if path.first() == Some(&b'/') {
            ROOT
        } else {
            base_of(w, t, dirfd)?
        };
        let ino = w.files.walk(from, &path, false)?;
        match &w.files.node(ino)?.kind {
            Kind::Link(target) => target.clone(),
            Kind::SelfLink => number(w.files.caller as u64),
            _ => return Err(EINVAL),
        }
    };
    let n = target.len().min(room);
    let space = w.space_of(t)?;
    mem::put(w, space, to, &target[..n])?;
    Ok(n as i64)
}

pub fn sys_readlink(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    sys_readlinkat(w, t, &[AT_FDCWD as u64, a[0], a[1], a[2], 0, 0])
}

pub fn sys_getcwd(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    let mut path = w.files.path_of(fs_of(w, t)?.cwd);
    path.push(0);
    if path.len() as u64 > a[1] {
        return Err(ERANGE);
    }
    let space = w.space_of(t)?;
    mem::put(w, space, a[0], &path)?;
    Ok(path.len() as i64)
}

pub fn sys_chdir(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    let path = path_arg(w, t, a[0])?;
    let cwd = fs_of(w, t)?.cwd;
    let ino = w.files.walk(cwd, &path, true)?;
    w.files.folder(ino)?;
    let pid = w.pid_of(t);
    w.procs.get_mut(pid).ok_or(ESRCH)?.fs.cwd = ino;
    Ok(0)
}

pub fn sys_mkdir(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    let path = path_arg(w, t, a[0])?;
    let fs = fs_of(w, t)?;
    let (dir, name) = w.files.walk_parent(fs.cwd, &path)?;
    w.files.add(
        dir,
        name,
        Kind::Folder(BTreeMap::new()),
        (a[1] as u32 & !fs.umask) as u16,
    )?;
    Ok(0)
}

/// Takes the name `name` out of the folder `dir`.
fn remove(w: &mut World, dir: Ino, name: &[u8], folder: bool) -> Result<(), Errno> {
    let ino = *w.files.folder(dir)?.get(name).ok_or(ENOENT)?;
    match (&w.files.node(ino)?.kind, folder) {
        (Kind::Folder(names), true) if !names.is_empty() => return Err(ENOTEMPTY),
        (Kind::Folder(_), true) => {}
        (Kind::Folder(_), false) => return Err(EISDIR),
        (_, true) => return Err(ENOTDIR),
        (_, false) => {}
    }
    w.files.folder_mut(dir)?.remove(name);
    let node = w.files.node_mut(ino)?;
    node.links = node.links.saturating_sub(1);
    forget_if_unused(w, ino);
    Ok(())
}

pub fn sys_unlink(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    let path = path_arg(w, t, a[0])?;
    let cwd = fs_of(w, t)?.cwd;
    let (dir, name) = w.files.walk_parent(cwd, &path)?;
    remove(w, dir, name, false).map(|()| 0)
}

pub fn sys_rmdir(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    let path = path_arg(w, t, a[0])?;
    let cwd = fs_of(w, t)?.cwd;
    let (dir, name) = w.files.walk_parent(cwd, &path)?;
    remove(w, dir, name, true).map(|()| 0)
}

pub fn sys_symlink(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    let target = path_arg(w, t, a[0])?;
    let path = path_arg(w, t, a[1])?;
    let cwd = fs_of(w, t)?.cwd;
    let (dir, name) = w.files.walk_parent(cwd, &path)?;
    w.files.add(dir, name, Kind::Link(target), 0o777)?;
    Ok(0)
}

pub fn sys_rename(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    let from = path_arg(w, t, a[0])?;
    let to = path_arg(w, t, a[1])?;
    let cwd = fs_of(w, t)?.cwd;
    let (from_dir, from_name) = w.files.walk_parent(cwd, &from)?;
    let (to_dir, to_name) = w.files.walk_parent(cwd, &to)?;
    let ino = *w.files.folder(from_dir)?.get(from_name).ok_or(ENOENT)?;
    let is_folder = matches!(w.files.node(ino)?.kind, Kind::Folder(_));
    if let Some(&there) = w.files.folder(to_dir)?.get(to_name) {
        if there == ino {
            return Ok(0);
        }
        // What is at the new name goes away, if it is of the same kind.
        remove(w, to_dir, to_name, is_folder)?;
    }
    w.files.folder_mut(from_dir)?.remove(from_name);
    w.files.folder_mut(to_dir)?.insert(to_name.to_vec(), ino);
    let node = w.files.node_mut(ino)?;
    node.parent = to_dir;
    node.name = to_name.to_vec();
    Ok(0)
}

pub fn sys_chmod(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    let path = path_arg(w, t, a[0])?;
    let cwd = fs_of(w, t)?.cwd;
    let ino = w.files.walk(cwd, &path, true)?;
    w.files.node_mut(ino)?.mode = (a[1] & 0o7777) as u16;
    Ok(0)
}

pub fn sys_umask(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    // It must give the old mask back (contract, 8.5).
    let pid = w.pid_of(t);
    let fs = &mut w.procs.get_mut(pid).ok_or(ESRCH)?.fs;
    Ok(core::mem::replace(&mut fs.umask, a[0] as u32 & 0o777) as i64)
}

pub fn sys_dup2(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    let (old, new) = (a[0] as i32, a[1] as i32);
    let id = open_of(w, t, old)?;
    if old == new {
        return Ok(new as i64);
    }
    hold(w, id);
    match with_fds(w, t, |fds| fds.put(new, id, false))? {
        Ok(before) => {
            if let Some(before) = before {
                release(w, before);
            }
            Ok(new as i64)
        }
        Err(e) => {
            release(w, id);
            Err(e)
        }
    }
}

pub fn sys_fcntl(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    let (fd, what, arg) = (a[0] as i32, a[1] as u32, a[2]);
    let id = open_of(w, t, fd)?;
    match what {
        F_DUPFD | F_DUPFD_CLOEXEC => {
            hold(w, id);
            match with_fds(w, t, |fds| {
                fds.add(id, what == F_DUPFD_CLOEXEC, arg as usize)
            })? {
                Ok(new) => Ok(new as i64),
                Err(e) => {
                    release(w, id);
                    Err(e)
                }
            }
        }
        F_GETFD => Ok(with_fds(w, t, |fds| fds.cloexec(fd))?? as i64),
        F_SETFD => with_fds(w, t, |fds| {
            fds.set_cloexec(fd, arg as u32 & FD_CLOEXEC != 0)
        })?
        .map(|()| 0),
        F_GETFL => Ok(flags(w, id) as i64),
        F_SETFL => {
            let can_change = O_APPEND | O_NONBLOCK;
            let seat = &mut w.files.opens[id as usize];
            seat.flags = seat.flags & !can_change | arg as u32 & can_change;
            Ok(0)
        }
        _ => Err(EINVAL),
    }
}

pub fn sys_ioctl(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    let (what, arg) = (a[1] as u32, a[2]);
    let id = open_of(w, t, a[0] as i32)?;
    let space = w.space_of(t)?;
    if what == FIONBIO {
        // FIONBIO works on everything (8.5): it is the O_NONBLOCK flag.
        let on: u32 = mem::read(w, space, arg)?;
        let seat = &mut w.files.opens[id as usize];
        seat.flags = seat.flags & !O_NONBLOCK | if on != 0 { O_NONBLOCK } else { 0 };
        return Ok(0);
    }
    mem::with(w, space, |m, w| {
        with_open(w, id, |open, w| open.ioctl(w, what, arg, m))
    })??
}

/// getdents64: the names in a folder. Thin: one record after another, `.` and `..` first.
pub fn sys_getdents64(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    let (to, room) = (a[1], a[2] as usize);
    let id = open_of(w, t, a[0] as i32)?;
    let ino = ino_of(w, id).ok_or(ENOTDIR)?;
    let parent = w.files.node(ino)?.parent;
    let mut entries: Vec<(Vec<u8>, Ino)> = vec![(b".".to_vec(), ino), (b"..".to_vec(), parent)];
    entries.extend(
        w.files
            .folder(ino)?
            .iter()
            .map(|(name, ino)| (name.clone(), *ino)),
    );
    // The position of the open folder counts the entries already given.
    let start = with_open(w, id, |open, w| open.seek(w, 0, SEEK_CUR))?? as usize;
    let mut out = Vec::new();
    let mut given = 0;
    for (name, entry) in entries.iter().skip(start) {
        let len = (19 + name.len() + 1).div_ceil(8) * 8;
        if out.len() + len > room {
            break;
        }
        let kind = match w.files.node(*entry).map(|n| &n.kind) {
            Ok(Kind::Folder(_)) => 4,
            Ok(Kind::Link(_) | Kind::SelfLink) => 10,
            Ok(Kind::Device(_)) => 2,
            _ => 8,
        };
        let at = out.len();
        out.resize(at + len, 0);
        out[at..at + 8].copy_from_slice(&(*entry as u64).to_le_bytes());
        out[at + 8..at + 16].copy_from_slice(&((start + given + 1) as u64).to_le_bytes());
        out[at + 16..at + 18].copy_from_slice(&(len as u16).to_le_bytes());
        out[at + 18] = kind;
        out[at + 19..at + 19 + name.len()].copy_from_slice(name);
        given += 1;
    }
    if given == 0 && start < entries.len() {
        return Err(EINVAL); // the buffer is too small for one name
    }
    with_open(w, id, |open, w| {
        open.seek(w, (start + given) as i64, SEEK_SET)
    })??;
    let space = w.space_of(t)?;
    mem::put(w, space, to, &out)?;
    Ok(out.len() as i64)
}

// Calls of this file that the first slice does not have yet.
crate::not_yet!(
    sys_pwritev,
    sys_sendfile,
    sys_statfs,
    sys_statx,
    sys_faccessat2,
    sys_fadvise64,
    sys_fchown,
    sys_fdatasync,
    sys_fsync,
    sys_link,
    sys_writev,
);
