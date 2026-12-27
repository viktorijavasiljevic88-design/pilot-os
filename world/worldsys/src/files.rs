//! files.rs: the file tree, the seed, `/dev`, `/proc`, open files and file numbers.
//!
//! Owner: the task "files" (with pipes.rs).
//!
//! # The three layers
//!
//! 1. **The tree** (contract, 8.6): folders, files, links, devices and pipes
//!    in world memory. Each is a `Node` and is named by its `Ino`. A number is
//!    never used twice, so an old number can never mean another file. The
//!    bytes of a file are world pages. The files of the seed are used **in
//!    place** (8.1): the tree is built from the seed at the start, and a
//!    file's page list points at the pages where the image tool put its bytes.
//! 2. **Open files**: what a file number points to. Each is an object behind
//!    the trait `Open` (contract, 14.3) and is named by its `OpenId`. It has a
//!    count of holders: file numbers (dup and fork share one open file) and
//!    memory areas (a mapping keeps its file open). The position, the flags
//!    O_APPEND and O_NONBLOCK and the way it was opened belong to the open
//!    file, so fork and dup share them.
//! 3. **File numbers** of a process: `Fds`, kept in `proc::Proc`. fork copies
//!    them (`Fds::fork`), execve closes some (`Fds::close_on_exec`), the end
//!    of a process closes all (`Fds::close_all`).
//!
//! # Paths
//!
//! One function, `locate`, follows every path. It knows `.` and `..`, links
//! in every part (at most 40 on one way), names up to 255 bytes and paths up
//! to 4,095. It gives the folder where the last name lies, the name, and what
//! is there. So making, removing and renaming use the same walk as looking.
//!
//! # /proc
//!
//! `/proc` is made of nodes like everything else, but programs cannot add,
//! remove or rename anything in it (`Node.fixed`), as on Linux. The folder of
//! a process is added when it starts (`proc_started`) and taken away when it
//! is gone (`proc_gone`). The text of a file of `/proc` is made when it is
//! opened. `/proc/PID/fd` is not kept: its names are worked out from the file
//! numbers of the process whenever someone looks.
//!
//! # No rights are checked
//!
//! Every process is user 0, and there are no permission checks (8.3). Modes,
//! owners and the umask are kept and shown, because programs compare them.
//!
//! # Times
//!
//! A node has the three times of Linux. The time of the last reading is not
//! kept up (as with the mount option `noatime`), so reading a file changes no
//! page of the world.

use crate::linux::*;
use crate::mem::{self, Memory, PAGE};
use crate::{Errno, Ino, Io, OpenId, Pid, Res, Tid, World};
use abi::{SEED_FILE, SEED_FOLDER, SEED_LINK, SeedEntry, SeedHead};
use alloc::boxed::Box;
use alloc::collections::BTreeMap;
use alloc::format;
use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

pub mod locks;
pub mod names;
pub mod nets;
pub mod watch;

pub use names::*;

/// The root folder.
pub const ROOT: Ino = 1;
/// The one node behind everything that has no file of its own (eventfd,
/// epoll), as Linux has one for all of them.
pub const ANON: Ino = 2;
/// How many links a path may go through.
const LINKS_MOST: u32 = 40;
/// How many file numbers a process may have.
pub const FDS_MOST: usize = 1024;
/// The longest name, and the longest path without its zero byte.
const NAME_MOST: usize = 255;
const PATH_MOST: usize = 4095;
/// No file is longer: page numbers of a file are 32 bits.
const FILE_MOST: u64 = (u32::MAX as u64) * PAGE;
/// One read or write call moves at most this much, as on Linux.
const CALL_MOST: u64 = 0x7FFF_F000;

/// The device numbers that `stat` shows for the tree, /proc, pipes, the nameless node and sockets.
const DEV_TREE: u64 = 0x10;
const DEV_PROC: u64 = 0x11;
const DEV_PIPE: u64 = 0x12;
const DEV_ANON: u64 = 0x13;
const DEV_SOCKET: u64 = 0x14;

// Numbers of Linux that linux.rs does not have (kept here, so that three
// builders do not write to that file at once).
const O_DIRECT: u32 = 0o40000;
const O_LARGEFILE: u32 = 0o100000;
const O_NOATIME: u32 = 0o1000000;
const O_TMPFILE: u32 = 0o20200000;
const AT_EACCESS: u32 = 0x200;
const AT_NO_AUTOMOUNT: u32 = 0x800;
const AT_STATX_SYNC: u32 = 0x6000;
const SEEK_DATA: u32 = 3;
const SEEK_HOLE: u32 = 4;
const F_GETLK: u32 = 5;
const F_SETLK: u32 = 6;
const F_SETLKW: u32 = 7;
const F_OFD_GETLK: u32 = 36;
const F_OFD_SETLK: u32 = 37;
const F_OFD_SETLKW: u32 = 38;
pub(crate) const F_SETPIPE_SZ: u32 = 1031;
pub(crate) const F_GETPIPE_SZ: u32 = 1032;
pub(crate) const FIONREAD: u32 = 0x541B;
const FIONCLEX: u32 = 0x5450;
const FIOCLEX: u32 = 0x5451;
const UTIME_NOW: i64 = (1 << 30) - 1;
const UTIME_OMIT: i64 = (1 << 30) - 2;
/// The kinds of a name, as getdents64 tells them.
const DT_FIFO: u8 = 1;
const DT_CHR: u8 = 2;
const DT_DIR: u8 = 4;
const DT_REG: u8 = 8;
const DT_LNK: u8 = 10;
const DT_SOCK: u8 = 12;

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

/// One name in a folder.
#[derive(Clone, Copy)]
struct Entry {
    ino: Ino,
    /// Where it stands in the order of the folder. Never used twice in one folder.
    place: u64,
    /// DT_REG, DT_DIR, ...
    kind: u8,
}

/// The names in a folder.
///
/// getdents64 walks a folder in several calls, and programs remove or add
/// names between the calls (`rm -r` does). So every name has a place that
/// never changes and is never used again: the names are given in the order
/// of their places, and the position of an open folder is the place to go on
/// from. A name that is removed takes no other name with it, and no name is
/// given twice.
#[derive(Default)]
pub struct Dir {
    names: BTreeMap<Rc<[u8]>, Entry>,
    order: BTreeMap<u64, Rc<[u8]>>,
    next: u64,
    /// How many of the names are folders (for the link count that `stat` shows).
    folders: u32,
}

impl Dir {
    pub fn new() -> Dir {
        Dir::default()
    }

    /// The node behind a name.
    pub fn get(&self, name: &[u8]) -> Option<Ino> {
        self.names.get(name).map(|e| e.ino)
    }

    pub fn len(&self) -> usize {
        self.names.len()
    }

    pub fn is_empty(&self) -> bool {
        self.names.is_empty()
    }

    /// All names with their nodes, in the order of the names.
    pub fn names(&self) -> impl Iterator<Item = (&[u8], Ino)> + '_ {
        self.names.iter().map(|(name, e)| (&name[..], e.ino))
    }

    fn insert(&mut self, name: &[u8], ino: Ino, kind: u8) -> Rc<[u8]> {
        let name: Rc<[u8]> = Rc::from(name);
        let place = self.next;
        self.next += 1;
        self.names.insert(name.clone(), Entry { ino, place, kind });
        self.order.insert(place, name.clone());
        self.folders += (kind == DT_DIR) as u32;
        name
    }

    fn remove(&mut self, name: &[u8]) -> Option<Ino> {
        let entry = self.names.remove(name)?;
        self.order.remove(&entry.place);
        self.folders -= (entry.kind == DT_DIR) as u32;
        Some(entry.ino)
    }

    /// The names from `place` on, in the order of their places: (place, name, node, kind).
    fn from(&self, place: u64) -> impl Iterator<Item = (u64, &[u8], Ino, u8)> + '_ {
        self.order.range(place..).filter_map(|(place, name)| {
            self.names
                .get(name)
                .map(|e| (*place, &name[..], e.ino, e.kind))
        })
    }
}

/// The world pages that hold the bytes of a file, by page number of the
/// file. A page that is not in the list was never written (a hole): it reads
/// as zeros and costs nothing. So a file with one byte far out costs one page.
#[derive(Default)]
pub struct PageList {
    map: BTreeMap<u32, u32>,
}

impl PageList {
    pub fn new() -> PageList {
        PageList::default()
    }

    /// The world page that holds page `n` of the file. `None` for a hole.
    pub fn get(&self, n: usize) -> Option<&u32> {
        self.map.get(&u32::try_from(n).ok()?)
    }

    /// How many pages the file holds (holes do not count).
    pub fn len(&self) -> usize {
        self.map.len()
    }

    pub fn is_empty(&self) -> bool {
        self.map.is_empty()
    }
}

pub enum Kind {
    Folder(Dir),
    File {
        pages: PageList,
        size: u64,
    },
    Link(Vec<u8>),
    Device(Dev),
    /// A file of /proc: its text is made when it is opened.
    Text(Source),
    /// `/proc/self`: a link to the folder of the process that asks.
    SelfLink,
    /// A pipe: its number in pipes.rs. It has no name; both ends point to it.
    Pipe(usize),
    /// A socket. It has no name; its one open file points to it, and `fstat`
    /// shows its number. It cannot be opened through a path.
    Socket,
    /// The name that `bind` has given to a Unix socket. `connect` finds the
    /// socket by the number of this node (local.rs).
    SocketName,
    /// The nameless node behind eventfd and epoll (`ANON`).
    Anon,
    /// `/proc/PID/cwd`: a link that leads straight to a node, whatever its path is now.
    Cwd(Pid),
    /// `/proc/PID/fd`: one link for each file number of the process, worked out when asked.
    FdDir(Pid),
    /// `/proc/PID/mem`: the memory of the process, by address.
    Mem(Pid),
}

/// What a file of /proc tells (contract, 8.6).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    MemInfo,
    Version,
    Uptime,
    /// `/proc/loadavg`. The world kernel keeps no averages; `sysinfo` says 0, too.
    LoadAvg,
    Filesystems,
    Mounts,
    CpuInfo,
    /// `/proc/stat`: how the one processor of the world has spent its time.
    CpuTimes,
    /// `/proc/vmstat`: traffic with a disk. A world has none.
    DiskTraffic,
    /// `/proc/net/tcp`, `udp` and `unix`.
    Net(nets::Net),
    /// `/proc/sys/vm/overcommit_memory`: memory is promised freely (8.5).
    Overcommit,
    /// A limit that never changes, in `/proc/sys`.
    Limit(usize),
    /// `/proc/pilot/refused`: the calls and control codes that were refused.
    Refused,
    /// `/proc/pilot/missing`: paths under /proc, /sys and /dev that were asked for and are not there.
    Missing,
    /// Of a process, or with a number behind it of one of its threads.
    Status(Pid, Option<Tid>),
    Stat(Pid, Option<Tid>),
    Comm(Pid, Option<Tid>),
    /// `/proc/PID/statm`: the memory of a process, in pages.
    Statm(Pid),
    Cmdline(Pid),
    /// What the program was started with, as it lies in its memory now.
    Environ(Pid),
    Maps(Pid),
    /// `/proc/PID/cgroup`: all processes are in the one group that there is.
    Group,
    MountInfo,
}

pub struct Node {
    pub kind: Kind,
    /// The rights, for example 0o755.
    pub mode: u16,
    /// How many names in the tree point to it. A folder has one.
    pub links: u32,
    /// How many open files use it, and processes that stand in it. It lives
    /// until both counts are 0.
    pub opened: u32,
    /// The folder it lies in, and its name there. For a folder this is `..`.
    /// For a file with several names it is one of them; it can be out of date
    /// (`Files::path_of` copes with that).
    pub parent: Ino,
    pub name: Rc<[u8]>,
    /// The owner. Nothing is checked against it (8.3); `fchown` sets it and `stat` shows it.
    pub uid: u32,
    pub gid: u32,
    /// Nanoseconds since 1970: last read (not kept up), last change of the
    /// content, last change of the node.
    pub atime: u64,
    pub mtime: u64,
    pub ctime: u64,
    /// It belongs to /proc: programs cannot remove or rename it, or make anything in it.
    pub fixed: bool,
    /// The output file of a command: see `only_grows`.
    pub grows: bool,
}

/// The tree and the table of open files.
pub struct Files {
    nodes: BTreeMap<Ino, Node>,
    /// The number of the next new node.
    next_ino: Ino,
    opens: Vec<Seat>,
    free_seats: Vec<OpenId>,
    /// The process whose Linux call runs now (calls.rs sets it). `/proc/self` points to it.
    pub caller: Pid,
    /// The folder each process stands in. A folder that is somebody's place
    /// lives on when it is removed, as on Linux.
    cwds: BTreeMap<Pid, Ino>,
    /// `/proc/pilot/missing`: path and count; and whether there were more than fit.
    missing: BTreeMap<Vec<u8>, u64>,
    missing_more: bool,
    /// The time that the nodes of the seed and of /proc show.
    born: u64,
    /// The locks that programs hold on files.
    locks: locks::Locks,
    /// Who wants to be told what happens to which node (inotify).
    watches: watch::Watches,
}

struct Seat {
    /// `None` while the object is in use (see `with_open`), or when the seat is free.
    open: Option<Box<dyn Open>>,
    holders: u32,
    /// The O_ flags that F_GETFL shows: how it was opened, O_APPEND, O_NONBLOCK.
    flags: u32,
    /// Counts how often this seat was given out. An `OpenId` that someone
    /// kept without holding it (epoll does) is checked against it.
    turn: u32,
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

fn new_node(kind: Kind, mode: u16, parent: Ino, name: Rc<[u8]>, now: u64) -> Node {
    Node {
        kind,
        mode: mode & 0o7777,
        links: 1,
        opened: 0,
        parent,
        name,
        uid: 0,
        gid: 0,
        atime: now,
        mtime: now,
        ctime: now,
        fixed: false,
        grows: false,
    }
}

/// What a name in a folder is, as getdents64 tells it.
fn dtype(kind: &Kind) -> u8 {
    match kind {
        Kind::Folder(_) | Kind::FdDir(_) => DT_DIR,
        Kind::Link(_) | Kind::SelfLink | Kind::Cwd(_) => DT_LNK,
        Kind::Device(_) => DT_CHR,
        Kind::Pipe(_) => DT_FIFO,
        Kind::Socket | Kind::SocketName => DT_SOCK,
        Kind::File { .. } | Kind::Text(_) | Kind::Mem(_) | Kind::Anon => DT_REG,
    }
}

impl Files {
    /// A tree with an empty root folder.
    pub fn new() -> Files {
        let empty: Rc<[u8]> = Rc::from(&b""[..]);
        let mut nodes = BTreeMap::new();
        nodes.insert(
            ROOT,
            new_node(Kind::Folder(Dir::new()), 0o755, ROOT, empty.clone(), 0),
        );
        nodes.insert(ANON, new_node(Kind::Anon, 0o600, ANON, empty, 0));
        Files {
            nodes,
            next_ino: ANON + 1,
            opens: Vec::new(),
            free_seats: Vec::new(),
            caller: 0,
            cwds: BTreeMap::new(),
            missing: BTreeMap::new(),
            missing_more: false,
            born: 0,
            locks: locks::Locks::default(),
            watches: watch::Watches::default(),
        }
    }

    pub fn node(&self, ino: Ino) -> Result<&Node, Errno> {
        self.nodes.get(&ino).ok_or(ENOENT)
    }

    pub fn node_mut(&mut self, ino: Ino) -> Result<&mut Node, Errno> {
        self.nodes.get_mut(&ino).ok_or(ENOENT)
    }

    /// How many nodes there are. For tests.
    pub fn node_count(&self) -> usize {
        self.nodes.len()
    }

    /// The names of a folder. ENOTDIR for anything else.
    pub fn folder(&self, ino: Ino) -> Result<&Dir, Errno> {
        match &self.node(ino)?.kind {
            Kind::Folder(names) => Ok(names),
            _ => Err(ENOTDIR),
        }
    }

    fn folder_mut(&mut self, ino: Ino) -> Result<&mut Dir, Errno> {
        match &mut self.node_mut(ino)?.kind {
            Kind::Folder(names) => Ok(names),
            _ => Err(ENOTDIR),
        }
    }

    /// A number for a new node. Numbers count upward and are not used again;
    /// after four thousand million nodes the count starts anew and skips
    /// those that still exist.
    fn new_ino(&mut self) -> Ino {
        loop {
            let ino = self.next_ino;
            self.next_ino = if ino == Ino::MAX { ANON + 1 } else { ino + 1 };
            if !self.nodes.contains_key(&ino) {
                return ino;
            }
        }
    }

    /// May the name `name` be given out in the folder `dir`? `taken` = it
    /// may be in use there already (rename puts something else in its place).
    fn check_name(&self, dir: Ino, name: &[u8], taken: bool) -> Result<(), Errno> {
        if name.len() > NAME_MOST {
            return Err(ENAMETOOLONG);
        }
        if name.is_empty() || name.contains(&b'/') || name == b"." || name == b".." {
            return Err(EINVAL);
        }
        let folder = self.node(dir)?;
        let Kind::Folder(names) = &folder.kind else {
            return Err(ENOTDIR);
        };
        if folder.links == 0 {
            return Err(ENOENT); // the folder was removed; nothing can be made in it any more
        }
        if !taken && names.get(name).is_some() {
            return Err(EEXIST);
        }
        Ok(())
    }

    /// Makes a new node under `name` in the folder `dir`.
    fn make(
        &mut self,
        dir: Ino,
        name: &[u8],
        kind: Kind,
        mode: u16,
        now: u64,
    ) -> Result<Ino, Errno> {
        self.check_name(dir, name, false)?;
        let folder = self.node(dir)?;
        let (fixed, gid) = (folder.fixed, folder.gid);
        // A folder with this bit hands its group on, and folders in it get the bit too.
        let hands_on = folder.mode & 0o2000 != 0;
        let ino = self.new_ino();
        let sort = dtype(&kind);
        let name = self.folder_mut(dir)?.insert(name, ino, sort);
        let mut node = new_node(kind, mode, dir, name, now);
        node.fixed = fixed;
        if hands_on {
            node.gid = gid;
            if sort == DT_DIR {
                node.mode |= 0o2000;
            }
        }
        self.nodes.insert(ino, node);
        self.touch(dir, now);
        Ok(ino)
    }

    /// A node without a name (a pipe). It has no user yet: the caller opens
    /// it at once (`open_node`), and it lives as long as it is open.
    pub(crate) fn make_nameless(&mut self, kind: Kind, mode: u16) -> Ino {
        let ino = self.new_ino();
        let mut node = new_node(kind, mode, ino, Rc::from(&b""[..]), self.born);
        node.links = 0;
        self.nodes.insert(ino, node);
        ino
    }

    /// The content of a folder has changed, or a node itself: its times follow.
    fn touch(&mut self, ino: Ino, now: u64) {
        if let Some(node) = self.nodes.get_mut(&ino) {
            node.mtime = now;
            node.ctime = now;
        }
    }

    /// Follows a path from the folder `from`. `follow` = if the last name is
    /// a link, go where it points.
    ///
    /// This form does not see the processes, so it cannot go through
    /// `/proc/PID/fd`. `files::find` can.
    pub fn walk(&self, from: Ino, path: &[u8], follow: bool) -> Result<Ino, Errno> {
        let view = View {
            files: self,
            procs: None,
        };
        find_in(view, from, path, follow)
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

    /// True if the name that the node remembers is still one of its names.
    fn name_holds(&self, ino: Ino, node: &Node) -> bool {
        self.folder(node.parent)
            .is_ok_and(|names| names.get(&node.name) == Some(ino))
    }

    /// The full path of a node, as getcwd and /proc show it. For a node
    /// without any name left it is the last path it had.
    pub fn path_of(&self, ino: Ino) -> Vec<u8> {
        let mut parts: Vec<Rc<[u8]>> = Vec::new();
        let mut at = ino;
        // No path is deeper than this; the count ends a walk through a damaged tree.
        for _ in 0..PATH_MOST {
            if at == ROOT {
                break;
            }
            let Ok(node) = self.node(at) else { break };
            let (mut parent, mut name) = (node.parent, node.name.clone());
            if !matches!(node.kind, Kind::Folder(_)) && node.links > 0 && !self.name_holds(at, node)
            {
                // A file with several names whose remembered name was removed: look for another.
                let other = self.nodes.iter().find_map(|(dir, n)| match &n.kind {
                    Kind::Folder(names) => names
                        .names
                        .iter()
                        .find(|(_, e)| e.ino == at)
                        .map(|(name, _)| (*dir, name.clone())),
                    _ => None,
                });
                if let Some(found) = other {
                    (parent, name) = found;
                }
            }
            parts.push(name);
            at = parent;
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
        let mut dev = if node.fixed { DEV_PROC } else { DEV_TREE };
        let mut nlink = node.links as u64;
        let (kind, size, blocks, rdev) = match &node.kind {
            Kind::Folder(names) => {
                if node.links > 0 {
                    nlink = 2 + names.folders as u64;
                }
                let size = if node.fixed { 0 } else { PAGE };
                (S_IFDIR, size, size / 512, 0)
            }
            Kind::FdDir(_) => {
                nlink = 2;
                (S_IFDIR, 0, 0, 0)
            }
            Kind::File { size, pages } => (S_IFREG, *size, pages.len() as u64 * 8, 0),
            Kind::Link(to) => (S_IFLNK, to.len() as u64, 0, 0),
            Kind::SelfLink | Kind::Cwd(_) => (S_IFLNK, 0, 0, 0),
            Kind::Device(dev) => (S_IFCHR, 0, 0, device_number(*dev)),
            Kind::Text(_) | Kind::Mem(_) => (S_IFREG, 0, 0, 0),
            Kind::Pipe(_) => {
                (dev, nlink) = (DEV_PIPE, 1);
                (S_IFIFO, 0, 0, 0)
            }
            Kind::Socket => {
                (dev, nlink) = (DEV_SOCKET, 1);
                (S_IFSOCK, 0, 0, 0)
            }
            Kind::SocketName => (S_IFSOCK, 0, 0, 0),
            Kind::Anon => {
                dev = DEV_ANON;
                (0, 0, 0, 0)
            }
        };
        Ok(Stat {
            dev,
            ino: ino as u64,
            nlink,
            mode: kind | node.mode as u32,
            uid: node.uid,
            gid: node.gid,
            rdev,
            size: size as i64,
            blksize: PAGE as i64,
            blocks: blocks as i64,
            atime: sec(node.atime),
            atime_ns: nsec(node.atime),
            mtime: sec(node.mtime),
            mtime_ns: nsec(node.mtime),
            ctime: sec(node.ctime),
            ctime_ns: nsec(node.ctime),
            ..Stat::default()
        })
    }
}

fn sec(ns: u64) -> i64 {
    (ns / 1_000_000_000) as i64
}

fn nsec(ns: u64) -> i64 {
    (ns % 1_000_000_000) as i64
}

/// A number as decimal text.
fn number(n: u64) -> Vec<u8> {
    format!("{n}").into_bytes()
}

/// A decimal text as a number. `None` for anything else, also for a number with a sign or zeros in front.
fn as_number(text: &[u8]) -> Option<u64> {
    if text.is_empty() || text.len() > 10 || (text.len() > 1 && text[0] == b'0') {
        return None;
    }
    text.iter().try_fold(0u64, |n, &c| {
        c.is_ascii_digit().then(|| n * 10 + (c - b'0') as u64)
    })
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

/// The date, in nanoseconds since 1970, for the times of a node.
fn stamp(w: &mut World) -> u64 {
    crate::core::wall(w)
}

// ---------------------------------------------------------------------------
// Following a path
// ---------------------------------------------------------------------------

/// What `locate` may look at: the tree, and the processes if the caller has them.
#[derive(Clone, Copy)]
struct View<'a> {
    files: &'a Files,
    procs: Option<&'a crate::proc::Procs>,
}

fn view(w: &World) -> View<'_> {
    View {
        files: &w.files,
        procs: Some(&w.procs),
    }
}

/// What a path leads to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Found {
    Node(Ino),
    /// The link `/proc/PID/fd/N` itself. It is no node: it is worked out.
    FdLink(Pid, i32),
}

/// What to do with a link at the end of a path.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Follow {
    /// Go where it points.
    Yes,
    /// Stay on the link, unless the path ends with `/` (lstat, readlink, O_NOFOLLOW).
    No,
    /// Take the last name as it is, whatever follows it (making, removing, renaming).
    Never,
}

/// What the last part of a path was.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Last {
    Name,
    Dot,
    DotDot,
    /// The path was only `/`.
    Root,
}

/// Where a path ends: the folder that holds its last name, the name, and
/// what is there now (`None` = nothing: the name is free).
struct Spot {
    dir: Ino,
    name: Vec<u8>,
    found: Option<Found>,
    /// The path ended with `/`: what it names must be a folder.
    slash: bool,
    last: Last,
}

impl View<'_> {
    /// Something that names can be looked up in: a folder, or `/proc/PID/fd`.
    fn need_folder(&self, ino: Ino) -> Result<(), Errno> {
        match self.files.node(ino)?.kind {
            Kind::Folder(_) | Kind::FdDir(_) => Ok(()),
            _ => Err(ENOTDIR),
        }
    }

    /// The open file behind file number `fd` of process `pid`.
    fn open_at(&self, pid: Pid, fd: i32) -> Option<OpenId> {
        self.procs?.get(pid)?.fds.get(fd).ok()
    }

    /// One name in one folder.
    fn lookup(&self, dir: Ino, name: &[u8]) -> Result<Option<Found>, Errno> {
        match &self.files.node(dir)?.kind {
            Kind::Folder(names) => Ok(names.get(name).map(Found::Node)),
            Kind::FdDir(pid) => Ok(as_number(name)
                .and_then(|fd| i32::try_from(fd).ok())
                .filter(|&fd| self.open_at(*pid, fd).is_some())
                .map(|fd| Found::FdLink(*pid, fd))),
            _ => Err(ENOTDIR),
        }
    }

    /// The node behind an open file: its own, or the nameless one.
    fn node_behind(&self, id: OpenId) -> Ino {
        self.files
            .seat(id)
            .and_then(|s| s.open.as_ref())
            .and_then(|o| o.ino())
            .filter(|ino| self.files.nodes.contains_key(ino))
            .unwrap_or(ANON)
    }
}

/// Where a link leads.
enum Target<'a> {
    /// It is no link.
    None,
    Path(&'a [u8]),
    /// Straight to a node (the links of /proc).
    Node(Ino),
}

fn target_of<'a>(v: View<'a>, dir: Ino, found: Found) -> Result<Target<'a>, Errno> {
    match found {
        Found::FdLink(pid, fd) => Ok(Target::Node(
            v.node_behind(v.open_at(pid, fd).ok_or(ENOENT)?),
        )),
        Found::Node(ino) => match &v.files.node(ino)?.kind {
            Kind::Link(to) if to.is_empty() => Err(ENOENT),
            Kind::Link(to) => Ok(Target::Path(to)),
            Kind::SelfLink => match v.lookup(dir, &number(v.files.caller as u64))? {
                Some(Found::Node(to)) => Ok(Target::Node(to)),
                _ => Err(ENOENT),
            },
            Kind::Cwd(pid) => {
                let to = *v.files.cwds.get(pid).ok_or(ENOENT)?;
                v.files.node(to)?;
                Ok(Target::Node(to))
            }
            _ => Ok(Target::None),
        },
    }
}

/// Follows `path` from the folder `from` (contract, 8.6: one tree).
///
/// `links` counts the links on the way; more than 40 give ELOOP.
fn locate(v: View, from: Ino, path: &[u8], follow: Follow, links: &mut u32) -> Result<Spot, Errno> {
    if path.is_empty() {
        return Err(ENOENT);
    }
    if path.len() > PATH_MOST {
        return Err(ENAMETOOLONG);
    }
    let slash = path.ends_with(b"/");
    let mut at = if path[0] == b'/' { ROOT } else { from };
    let mut rest = path;
    let mut first = true;
    loop {
        while let [b'/', tail @ ..] = rest {
            rest = tail;
        }
        if rest.is_empty() {
            // Only `/` (a path that ends with a name leaves the loop below).
            debug_assert!(first);
            return Ok(Spot {
                dir: at,
                name: Vec::new(),
                found: Some(Found::Node(at)),
                slash,
                last: Last::Root,
            });
        }
        first = false;
        let end = rest.iter().position(|&c| c == b'/').unwrap_or(rest.len());
        let (name, tail) = rest.split_at(end);
        let is_last = tail.iter().all(|&c| c == b'/');
        if name.len() > NAME_MOST {
            return Err(ENAMETOOLONG);
        }
        let (hit, last) = match name {
            b"." => {
                v.need_folder(at)?;
                (Some(Found::Node(at)), Last::Dot)
            }
            b".." => {
                v.need_folder(at)?;
                (Some(Found::Node(v.files.node(at)?.parent)), Last::DotDot)
            }
            name => (v.lookup(at, name)?, Last::Name),
        };
        if is_last {
            let Some(found) = hit else {
                return Ok(Spot {
                    dir: at,
                    name: name.to_vec(),
                    found: None,
                    slash,
                    last,
                });
            };
            if follow == Follow::Yes || (follow == Follow::No && slash) {
                match target_of(v, at, found)? {
                    Target::None => {}
                    Target::Path(to) => {
                        *links += 1;
                        if *links > LINKS_MOST {
                            return Err(ELOOP);
                        }
                        let mut spot = locate(v, at, to, Follow::Yes, links)?;
                        spot.slash |= slash;
                        return Ok(spot);
                    }
                    Target::Node(to) => {
                        return Ok(Spot {
                            dir: at,
                            name: name.to_vec(),
                            found: Some(Found::Node(to)),
                            slash,
                            last,
                        });
                    }
                }
            }
            return Ok(Spot {
                dir: at,
                name: name.to_vec(),
                found: Some(found),
                slash,
                last,
            });
        }
        // A name in the middle: it must be there, and a link is followed.
        let found = hit.ok_or(ENOENT)?;
        at = match target_of(v, at, found)? {
            Target::None => match found {
                Found::Node(ino) => ino,
                Found::FdLink(..) => return Err(ENOENT),
            },
            Target::Path(to) => {
                *links += 1;
                if *links > LINKS_MOST {
                    return Err(ELOOP);
                }
                match locate(v, at, to, Follow::Yes, links)?.found {
                    Some(Found::Node(ino)) => ino,
                    _ => return Err(ENOENT),
                }
            }
            Target::Node(to) => to,
        };
        rest = tail;
    }
}

impl Spot {
    /// What the path names, which must be there. A path that ends with `/` must name a folder.
    fn existing(&self, v: View) -> Result<Found, Errno> {
        let found = self.found.ok_or(ENOENT)?;
        if self.slash {
            match found {
                Found::Node(ino) => v.need_folder(ino)?,
                Found::FdLink(..) => return Err(ENOTDIR),
            }
        }
        Ok(found)
    }
}

fn find_in(v: View, from: Ino, path: &[u8], follow: bool) -> Result<Ino, Errno> {
    let follow = if follow { Follow::Yes } else { Follow::No };
    match locate(v, from, path, follow, &mut 0)?.existing(v)? {
        Found::Node(ino) => Ok(ino),
        Found::FdLink(..) => Err(ENOENT),
    }
}

/// Follows a path like `Files::walk`, and also through `/proc/PID/fd`.
pub fn find(w: &World, from: Ino, path: &[u8], follow: bool) -> Result<Ino, Errno> {
    find_in(view(w), from, path, follow)
}

/// Notes a path that a program asked for and that is not there, if it lies
/// under /proc, /sys or /dev (contract, 8.4: `/proc/pilot/missing`). The names
/// in /dev/shm are the programs' own.
fn missed(w: &mut World, from: Ino, path: &[u8]) {
    let mut full = if path.first() == Some(&b'/') {
        Vec::new()
    } else {
        let mut start = w.files.path_of(from);
        start.push(b'/');
        start
    };
    full.extend_from_slice(path);
    let under = |top: &[u8]| {
        full.strip_prefix(top)
            .is_some_and(|rest| rest.first() == Some(&b'/'))
    };
    if !(under(b"/proc") || under(b"/sys") || under(b"/dev")) || under(b"/dev/shm") {
        return;
    }
    full.truncate(512);
    let files = &mut w.files;
    let room = files.missing.len() < LINES_MOST;
    match files.missing.get_mut(&full) {
        Some(count) => *count += 1,
        None if room => {
            files.missing.insert(full, 1);
        }
        None => files.missing_more = true,
    }
}

/// How many lines `/proc/pilot/missing` holds at most (8.4).
const LINES_MOST: usize = 1000;

// ---------------------------------------------------------------------------
// The bytes of a file
// ---------------------------------------------------------------------------

/// Takes a node away if no name and no open file points to it any more, and
/// gives its pages back.
fn forget_if_unused(w: &mut World, ino: Ino) {
    let Ok(node) = w.files.node(ino) else { return };
    if node.links > 0 || node.opened > 0 || ino == ROOT || ino == ANON {
        return;
    }
    watch::gone(w, ino);
    if let Some(Node {
        kind: Kind::File { pages, .. },
        ..
    }) = w.files.nodes.remove(&ino)
    {
        for page in pages.map.into_values() {
            w.mem.pages.release(page);
        }
    }
}

/// One user less of a node (an open file was closed, a process left the folder).
pub(crate) fn let_go(w: &mut World, ino: Ino) {
    if let Ok(node) = w.files.node_mut(ino) {
        node.opened = node.opened.saturating_sub(1);
    }
    forget_if_unused(w, ino);
}

/// Reads bytes of a file. Gives how many; fewer than asked only at its end.
pub fn read_node(w: &mut World, ino: Ino, at: u64, to: &mut [u8]) -> Result<usize, Errno> {
    let Kind::File { pages, size } = &w.files.node(ino)?.kind else {
        return Err(EINVAL);
    };
    let n = (size.saturating_sub(at)).min(to.len() as u64) as usize;
    let mut done = 0;
    while done < n {
        let pos = at + done as u64;
        let from = (pos % PAGE) as usize;
        let part = (PAGE as usize - from).min(n - done);
        match pages.get((pos / PAGE) as usize) {
            Some(&page) => {
                to[done..done + part].copy_from_slice(&w.mem.pages.bytes(page)[from..from + part])
            }
            None => to[done..done + part].fill(0),
        }
        done += part;
    }
    Ok(n)
}

/// The world page that holds page `n` of a file, made if it was never written.
fn page_of_node(w: &mut World, ino: Ino, n: u64) -> Result<u32, Errno> {
    let Kind::File { pages, .. } = &w.files.node(ino)?.kind else {
        return Err(ENODEV);
    };
    let n = u32::try_from(n).map_err(|_| EFBIG)?;
    if let Some(&page) = pages.get(n as usize) {
        return Ok(page);
    }
    // A write that finds no free page answers "no space left" (8.5).
    let page = w.mem.pages.alloc().ok_or(ENOSPC)?;
    let Kind::File { pages, .. } = &mut w.files.node_mut(ino)?.kind else {
        return Err(ENODEV);
    };
    pages.map.insert(n, page);
    Ok(page)
}

/// Writes bytes into a file and makes it longer if needed. Gives how many
/// were written: fewer than asked if the world has no page left.
pub fn write_node(w: &mut World, ino: Ino, at: u64, from: &[u8]) -> Result<usize, Errno> {
    if !matches!(w.files.node(ino)?.kind, Kind::File { .. }) {
        return Err(EINVAL);
    }
    if from.is_empty() {
        return Ok(0);
    }
    if at >= FILE_MOST {
        return Err(EFBIG);
    }
    let most = (FILE_MOST - at).min(from.len() as u64) as usize;
    let mut done = 0;
    while done < most {
        let pos = at + done as u64;
        let to = (pos % PAGE) as usize;
        let part = (PAGE as usize - to).min(most - done);
        let page = match page_of_node(w, ino, pos / PAGE) {
            Ok(page) => page,
            Err(e) if done == 0 => return Err(e),
            Err(_) => break,
        };
        w.mem.pages.bytes(page)[to..to + part].copy_from_slice(&from[done..done + part]);
        done += part;
    }
    let now = stamp(w);
    let node = w.files.node_mut(ino)?;
    if let Kind::File { size, .. } = &mut node.kind {
        *size = (*size).max(at + done as u64);
    }
    (node.mtime, node.ctime) = (now, now);
    Ok(done)
}

/// Sets the length of a file. Pages behind the new end are given back.
pub fn truncate_node(w: &mut World, ino: Ino, to: u64) -> Result<(), Errno> {
    if to > FILE_MOST {
        return Err(EFBIG);
    }
    let now = stamp(w);
    let node = w.files.node_mut(ino)?;
    let Kind::File { pages, size } = &mut node.kind else {
        return Err(EINVAL);
    };
    *size = to;
    let keep = to.div_ceil(PAGE) as u32;
    let gone = pages.map.split_off(&keep);
    // The rest of the last page must read as zeros if the file grows again.
    let last = if to.is_multiple_of(PAGE) {
        None
    } else {
        pages.get(keep as usize - 1).copied()
    };
    (node.mtime, node.ctime) = (now, now);
    for page in gone.into_values() {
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
    make_folders_from(w, ROOT, path)
}

/// The same for a path that counts from the folder `at`.
pub fn make_folders_from(w: &mut World, at: Ino, path: &[u8]) -> Result<Ino, Errno> {
    let mut at = at;
    for name in path.split(|&c| c == b'/').filter(|n| !n.is_empty()) {
        at = match w.files.walk(at, name, true) {
            Err(ENOENT) if !w.files.node(at)?.fixed => {
                make_told(w, at, name, Kind::Folder(Dir::new()), 0o755)?
            }
            found => found?,
        };
        w.files.folder(at)?;
    }
    Ok(at)
}

/// Writes a whole file of the world kernel's own making, if it does not hold these bytes already.
fn write_whole(w: &mut World, path: &[u8], bytes: &[u8]) -> Result<(), Errno> {
    let open = open_path(w, &Fs::default(), ROOT, path, O_WRONLY | O_CREAT, 0o644)?;
    let result = (|| {
        let ino = ino_of(w, open).ok_or(EINVAL)?;
        if read_all(w, ino)? == bytes {
            return Ok(());
        }
        truncate_node(w, ino, 0)?;
        match write_node(w, ino, 0, bytes)? {
            n if n == bytes.len() => Ok(()),
            _ => Err(ENOSPC),
        }
    })();
    release(w, open);
    result
}

// ---------------------------------------------------------------------------
// The seed, /dev and /proc
// ---------------------------------------------------------------------------

/// Builds the tree from the seed (contract, 8.1) and adds the devices and
/// `/proc` of 8.6. The files of the seed stay where they are: their page
/// lists point into the seed.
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
    let now = stamp(w);
    w.files.born = now;
    for ino in [ROOT, ANON] {
        w.files.touch(ino, now);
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
            SEED_FOLDER => Kind::Folder(Dir::new()),
            SEED_LINK => Kind::Link(text(e.link, e.link_len)?.to_vec()),
            SEED_FILE => {
                let count = e.data_len.div_ceil(PAGE);
                let first = e.data_page as u64;
                if count > 0
                    && (first * PAGE < seed_at || (first + count) * PAGE > seed_at + seed_len)
                {
                    return Err(bad);
                }
                let mut pages = PageList::new();
                for n in 0..count {
                    let page = (first + n) as u32;
                    w.mem.pages.adopt(page); // the file is its holder now
                    pages.map.insert(n as u32, page);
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
        let mode = if e.kind == SEED_LINK { 0o777 } else { e.mode };
        w.files
            .make(dir, name, kind, mode, now)
            .map_err(|_| "the seed names a path twice")?;
    }
    // The devices (8.6). They are files like any other: root may remove them.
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
        let mode = if device == Dev::World { 0o600 } else { 0o666 };
        let _ = w
            .files
            .make(dev, name.as_bytes(), Kind::Device(device), mode, now);
    }
    // Names for the open files of whoever asks, and a folder for shared memory.
    for (name, to) in [
        ("fd", "/proc/self/fd"),
        ("stdin", "/proc/self/fd/0"),
        ("stdout", "/proc/self/fd/1"),
        ("stderr", "/proc/self/fd/2"),
    ] {
        let link = Kind::Link(to.as_bytes().to_vec());
        let _ = w.files.make(dev, name.as_bytes(), link, 0o777, now);
    }
    let shared = Kind::Folder(Dir::new());
    let _ = w.files.make(dev, b"shm", shared, 0o1777, now);
    // /proc (8.6). Its nodes are `fixed`: programs cannot change what is in it.
    let proc = make_folders(w, b"/proc").map_err(|_| "/proc of the seed is not a folder")?;
    let node = w.files.node_mut(proc).map_err(|_| bad)?;
    (node.fixed, node.mode) = (true, 0o555);
    let _ = w.files.make(proc, b"self", Kind::SelfLink, 0o777, now);
    let folder = |w: &mut World, dir: Ino, name: &[u8]| {
        w.files
            .make(dir, name, Kind::Folder(Dir::new()), 0o555, now)
            .unwrap_or(ROOT)
    };
    let pilot = folder(w, proc, b"pilot");
    let sys = folder(w, proc, b"sys");
    let vm = folder(w, sys, b"vm");
    let fs = folder(w, sys, b"fs");
    let inotify = folder(w, fs, b"inotify");
    let net = folder(w, proc, b"net");
    for (dir, name, source, mode) in [
        (proc, "meminfo", Source::MemInfo, 0o444),
        (proc, "version", Source::Version, 0o444),
        (proc, "uptime", Source::Uptime, 0o444),
        (proc, "loadavg", Source::LoadAvg, 0o444),
        (proc, "filesystems", Source::Filesystems, 0o444),
        (proc, "mounts", Source::Mounts, 0o444),
        (proc, "cpuinfo", Source::CpuInfo, 0o444),
        // Node counts the processors here (`os.cpus()`). Without it, it finds
        // none, and programs that start one helper for each processor start none.
        (proc, "stat", Source::CpuTimes, 0o444),
        (proc, "vmstat", Source::DiskTraffic, 0o444),
        (net, "tcp", Source::Net(nets::Net::Tcp), 0o444),
        (net, "udp", Source::Net(nets::Net::Udp), 0o444),
        (net, "unix", Source::Net(nets::Net::Unix), 0o444),
        (pilot, "refused", Source::Refused, 0o444),
        (pilot, "missing", Source::Missing, 0o444),
        (vm, "overcommit_memory", Source::Overcommit, 0o644),
        (
            inotify,
            "max_queued_events",
            Source::Limit(watch::EVENTS_MOST),
            0o444,
        ),
        (
            inotify,
            "max_user_instances",
            Source::Limit(watch::WATCHERS_MOST),
            0o444,
        ),
        (
            inotify,
            "max_user_watches",
            Source::Limit(watch::WATCHES_MOST),
            0o444,
        ),
    ] {
        if dir != ROOT {
            let _ = w
                .files
                .make(dir, name.as_bytes(), Kind::Text(source), mode, now);
        }
    }
    Ok(())
}

/// The folder `/proc/PID`, if it is there.
fn proc_folder(w: &World, pid: Pid) -> Option<(Ino, Ino)> {
    let proc = w.files.folder(ROOT).ok()?.get(b"proc")?;
    let folder = w.files.folder(proc).ok()?.get(&number(pid as u64))?;
    Some((proc, folder))
}

/// Moves the mark "a process stands here" of `pid` to the folder `to` (`None` = the process is gone).
fn stand_in(w: &mut World, pid: Pid, to: Option<Ino>) {
    if let Some(ino) = to
        && let Ok(node) = w.files.node_mut(ino)
    {
        node.opened += 1;
    }
    let before = match to {
        Some(ino) => w.files.cwds.insert(pid, ino),
        None => w.files.cwds.remove(&pid),
    };
    if let Some(ino) = before {
        let_go(w, ino);
    }
}

/// A process has started: `/proc/PID` appears. proc.rs calls this.
pub fn proc_started(w: &mut World, pid: Pid) {
    let Some((cwd, exe)) = w.procs.get(pid).map(|p| (p.fs.cwd, p.exe.clone())) else {
        return;
    };
    stand_in(w, pid, Some(cwd));
    let now = w.files.born;
    let Some(proc) = w.files.folder(ROOT).ok().and_then(|root| root.get(b"proc")) else {
        return; // this world has no /proc
    };
    let Ok(folder) = w.files.make(
        proc,
        &number(pid as u64),
        Kind::Folder(Dir::new()),
        0o555,
        now,
    ) else {
        return;
    };
    for (name, kind, mode) in [
        ("status", Kind::Text(Source::Status(pid, None)), 0o444),
        ("stat", Kind::Text(Source::Stat(pid, None)), 0o444),
        ("statm", Kind::Text(Source::Statm(pid)), 0o444),
        ("comm", Kind::Text(Source::Comm(pid, None)), 0o444),
        ("cmdline", Kind::Text(Source::Cmdline(pid)), 0o444),
        ("environ", Kind::Text(Source::Environ(pid)), 0o400),
        ("maps", Kind::Text(Source::Maps(pid)), 0o444),
        ("cgroup", Kind::Text(Source::Group), 0o444),
        ("mounts", Kind::Text(Source::Mounts), 0o444),
        ("mountinfo", Kind::Text(Source::MountInfo), 0o444),
        ("mem", Kind::Mem(pid), 0o600),
        ("exe", Kind::Link(exe), 0o777),
        ("cwd", Kind::Cwd(pid), 0o777),
        ("root", Kind::Link(b"/".to_vec()), 0o777),
        ("fd", Kind::FdDir(pid), 0o500),
        ("task", Kind::Folder(Dir::new()), 0o555),
    ] {
        let _ = w.files.make(folder, name.as_bytes(), kind, mode, now);
    }
    threads_changed(w, pid);
}

/// Threads of a process have come or gone: `/proc/PID/task` gets one folder for each. An ended process keeps the first.
pub fn threads_changed(w: &mut World, pid: Pid) {
    let Some(task) = proc_folder(w, pid)
        .and_then(|(_, folder)| w.files.folder(folder).ok())
        .and_then(|names| names.get(b"task"))
    else {
        return;
    };
    let mut threads = w.procs.get(pid).map_or(Vec::new(), |p| p.threads.clone());
    if threads.is_empty() {
        threads.push(pid);
    }
    let there: Vec<Vec<u8>> = w.files.folder(task).map_or(Vec::new(), |names| {
        names.names().map(|(name, _)| name.to_vec()).collect()
    });
    let now = w.files.born;
    for name in &there {
        if as_number(name).is_none_or(|n| !threads.contains(&(n as Tid))) {
            clear_away(w, task, name, now);
        }
    }
    for t in threads {
        let name = number(t as u64);
        if there.contains(&name) {
            continue;
        }
        let of = Some(t);
        if let Ok(folder) = w
            .files
            .make(task, &name, Kind::Folder(Dir::new()), 0o555, now)
        {
            for (name, source) in [
                ("status", Source::Status(pid, of)),
                ("stat", Source::Stat(pid, of)),
                ("comm", Source::Comm(pid, of)),
                ("cmdline", Source::Cmdline(pid)),
            ] {
                let _ = w
                    .files
                    .make(folder, name.as_bytes(), Kind::Text(source), 0o444, now);
            }
        }
    }
}

/// Takes a name away, and before it all that lies under it. Only for /proc, where nobody is told.
fn clear_away(w: &mut World, dir: Ino, name: &[u8], now: u64) {
    let inside: Vec<Vec<u8>> = w
        .files
        .folder(dir)
        .ok()
        .and_then(|names| names.get(name))
        .and_then(|ino| w.files.folder(ino).ok())
        .map(|names| names.names().map(|(name, _)| name.to_vec()).collect())
        .unwrap_or_default();
    if let Some(ino) = w.files.folder(dir).ok().and_then(|names| names.get(name)) {
        for one in inside {
            clear_away(w, ino, &one, now);
        }
    }
    let _ = unname(w, dir, name, now);
}

/// The program or the folder of a process has changed (execve, chdir): what /proc shows follows.
pub fn proc_changed(w: &mut World, pid: Pid) {
    let Some((cwd, exe)) = w.procs.get(pid).map(|p| (p.fs.cwd, p.exe.clone())) else {
        return;
    };
    if w.files.cwds.get(&pid) != Some(&cwd) {
        stand_in(w, pid, Some(cwd));
    }
    let link = proc_folder(w, pid)
        .and_then(|(_, folder)| w.files.folder(folder).ok())
        .and_then(|names| names.get(b"exe"));
    if let Some(ino) = link
        && let Ok(Node {
            kind: Kind::Link(to),
            ..
        }) = w.files.node_mut(ino)
    {
        *to = exe;
    }
    threads_changed(w, pid); // only the thread that called execve is left
}

/// A process is gone for good: `/proc/PID` disappears.
pub fn proc_gone(w: &mut World, pid: Pid) {
    stand_in(w, pid, None);
    if let Some((proc, _)) = proc_folder(w, pid) {
        clear_away(w, proc, &number(pid as u64), w.files.born);
    }
}

/// Makes a new node for a program, and tells who watches the folder.
fn make_told(w: &mut World, dir: Ino, name: &[u8], kind: Kind, mode: u16) -> Result<Ino, Errno> {
    let now = stamp(w);
    let ino = w.files.make(dir, name, kind, mode, now)?;
    let bit = watch::kind_bit(w, ino);
    watch::told_name(w, dir, name, bit, watch::IN_CREATE, 0);
    Ok(ino)
}

/// Takes a name away for a program, as unlink and rmdir do, and tells who watches.
fn unname_told(w: &mut World, dir: Ino, name: &[u8]) -> Result<(), Errno> {
    let ino = w.files.folder(dir)?.get(name).ok_or(ENOENT)?;
    let bit = watch::kind_bit(w, ino);
    // One more user until all is told: Linux tells the new number of names first.
    w.files.node_mut(ino)?.opened += 1;
    let now = stamp(w);
    unname(w, dir, name, now)?;
    if bit == 0 {
        watch::told_alone(w, ino, watch::IN_ATTRIB);
    }
    let_go(w, ino);
    watch::told_name(w, dir, name, bit, watch::IN_DELETE, 0);
    Ok(())
}

/// Takes the name `name` out of the folder `dir`, whatever it is. The node
/// lives on while it has other names or users.
fn unname(w: &mut World, dir: Ino, name: &[u8], now: u64) -> Result<Ino, Errno> {
    let ino = w.files.folder_mut(dir)?.remove(name).ok_or(ENOENT)?;
    w.files.touch(dir, now);
    if let Ok(node) = w.files.node_mut(ino) {
        node.links = node.links.saturating_sub(1);
        node.ctime = now;
    }
    forget_if_unused(w, ino);
    Ok(ino)
}

/// Takes the name `name` out of the folder `dir`, as unlink does: a file or
/// a link, not a folder. For the world kernel's own use (the hand removes old
/// output files with it).
pub fn unlink_name(w: &mut World, dir: Ino, name: &[u8]) -> Result<(), Errno> {
    let ino = w.files.folder(dir)?.get(name).ok_or(ENOENT)?;
    if matches!(w.files.node(ino)?.kind, Kind::Folder(_) | Kind::FdDir(_)) {
        return Err(EISDIR);
    }
    unname_told(w, dir, name)
}

/// The door has sent its list of places (`w.core.places`): `/etc/hosts` is
/// written anew (contract, 8.6 and 8.7). Place number `i` has the address
/// `10.77.0.i`. http.rs calls this when PLACES has come.
///
/// A place has a name (`bank`) and a host (`bank.test`). Programs ask for the
/// host, so it stands first, and the name follows as a second name (8.6).
pub fn places_changed(w: &mut World) {
    let mut text = String::from("127.0.0.1 localhost\n");
    // Only plain host names get into the file: a line break in a name would make a line of its own.
    let plain = |s: &[u8]| {
        !s.is_empty()
            && s.iter()
                .all(|c| c.is_ascii_alphanumeric() || b".-_".contains(c))
    };
    for (place, name, host) in &w.core.places {
        let mut names: Vec<&[u8]> = Vec::new();
        for one in [&host[..], &name[..]] {
            if plain(one) && !names.contains(&one) {
                names.push(one);
            }
        }
        if names.is_empty() {
            continue;
        }
        text.push_str(&format!("10.77.0.{place}"));
        for one in names {
            text.push(' ');
            text.push_str(&String::from_utf8_lossy(one));
        }
        text.push('\n');
    }
    if make_folders(w, b"/etc")
        .and_then(|_| write_whole(w, b"/etc/hosts", text.as_bytes()))
        .is_err()
    {
        crate::log!("files: /etc/hosts could not be written");
    }
}

/// The clock ticks in which /proc tells times: a hundredth of a second.
const TICK: u64 = 10_000_000;

/// The text of a file of /proc, as it is now.
fn text_of(w: &mut World, source: Source) -> Vec<u8> {
    // What a process or one thread is doing, as one letter: Z = ended, T = stopped by a signal, R = can run, S = waits.
    let state_of = |w: &World, p: &crate::proc::Proc, of: Option<Tid>| {
        if p.ended.is_some() {
            'Z'
        } else if p.stopped != 0 {
            'T'
        } else if p.threads.iter().any(|&t| {
            of.is_none_or(|one| one == t)
                && w.core
                    .thread(t)
                    .is_some_and(|thread| thread.state == crate::core::State::Ready)
        }) {
            'R'
        } else {
            'S'
        }
    };
    // The name of a process, or the one that a thread has given itself.
    let name_of = |w: &World, p: &crate::proc::Proc, of: Option<Tid>| match of
        .and_then(|t| w.core.thread(t))
    {
        Some(thread) => crate::proc::name_as_text(&thread.name),
        None => p.short_name(),
    };
    // (bytes promised, pages touched) of the memory of a process.
    let memory_of = |w: &mut World, pid: Pid| -> (u64, u64) {
        let Some(space) = w
            .procs
            .get(pid)
            .filter(|p| p.ended.is_none())
            .map(|p| p.space)
        else {
            return (0, 0);
        };
        mem::with(w, space, |m, _| {
            (
                m.areas().map(|(start, area)| area.end - start).sum(),
                m.resident(),
            )
        })
        .unwrap_or((0, 0))
    };
    match source {
        Source::MemInfo => {
            let (total, free) = (
                w.mem.pages.total() as u64 * 4,
                w.mem.pages.free() as u64 * 4,
            );
            format!(
                "MemTotal:       {total:8} kB\nMemFree:        {free:8} kB\nMemAvailable:   {free:8} kB\n\
                 Buffers:               0 kB\nCached:                0 kB\nSwapTotal:             0 kB\nSwapFree:              0 kB\n"
            )
            .into_bytes()
        }
        Source::Version => format!(
            "Linux version {}.6.0-pilot (pilot@world) #1 Pilot OS\n",
            crate::proc::uname_major()
        )
        .into_bytes(),
        Source::Uptime => {
            let now = crate::core::now(w);
            let shown = format!(
                "{}.{:02}",
                now / 1_000_000_000,
                now % 1_000_000_000 / 10_000_000
            );
            format!("{shown} {shown}\n").into_bytes()
        }
        Source::LoadAvg => {
            // Behind the three averages: threads that run, all threads, the last process.
            let (threads, last) = (w.core.tids().len(), w.procs.newest());
            format!("0.00 0.00 0.00 1/{threads} {last}\n").into_bytes()
        }
        Source::Filesystems => b"nodev\tpilot\nnodev\tproc\n".to_vec(),
        Source::Mounts => b"pilot / pilot rw 0 0\nproc /proc proc rw 0 0\n".to_vec(),
        Source::MountInfo => format!(
            "1 1 0:{DEV_TREE} / / rw - pilot pilot rw\n2 1 0:{DEV_PROC} / /proc rw - proc proc rw\n"
        )
        .into_bytes(),
        Source::Group => b"0::/\n".to_vec(),
        Source::DiskTraffic => b"pgpgin 0\npgpgout 0\npswpin 0\npswpout 0\n".to_vec(),
        Source::Net(net) => nets::text(w, net),
        Source::CpuInfo => {
            b"processor\t: 0\nvendor_id\t: PilotOS\nmodel name\t: a world of Pilot OS\ncpu MHz\t\t: 1000.000\ncpu cores\t: 1\n\n".to_vec()
        }
        Source::CpuTimes => {
            // In hundredths of a second: programs, 0, 0, idle. The world kernel's own time counts as idle.
            let now = crate::core::now(w);
            let busy = crate::core::busy(w).min(now);
            let (used, idle) = (busy / 10_000_000, (now - busy) / 10_000_000);
            let start = (crate::core::wall(w) - now) / 1_000_000_000;
            let made = w.procs.newest();
            format!(
                "cpu  {used} 0 0 {idle} 0 0 0 0 0 0\ncpu0 {used} 0 0 {idle} 0 0 0 0 0 0\nintr 0\nctxt 0\n\
                 btime {start}\nprocesses {made}\nprocs_running 1\nprocs_blocked 0\n"
            )
            .into_bytes()
        }
        Source::Overcommit => b"1\n".to_vec(),
        Source::Limit(most) => format!("{most}\n").into_bytes(),
        Source::Refused => crate::calls::refused_text(w).into_bytes(),
        Source::Missing => {
            let mut text = Vec::new();
            for (path, count) in &w.files.missing {
                for &c in path {
                    // A byte that is not plain text is written as \x and two hex digits, so a line stays a line.
                    if (0x21..0x7F).contains(&c) && c != b'\\' {
                        text.push(c);
                    } else {
                        text.extend_from_slice(format!("\\x{c:02x}").as_bytes());
                    }
                }
                text.extend_from_slice(format!(" {count}\n").as_bytes());
            }
            if w.files.missing_more {
                text.extend_from_slice(b"more\n");
            }
            text
        }
        Source::Status(pid, of) => {
            let (size, resident) = memory_of(w, pid);
            let Some(p) = w.procs.get(pid) else {
                return Vec::new();
            };
            let state = match state_of(w, p, of) {
                'Z' => "Z (zombie)",
                'T' => "T (stopped)",
                'R' => "R (running)",
                _ => "S (sleeping)",
            };
            let (mut ignored, mut caught) = (0u64, 0u64);
            for (signal, action) in p.actions.iter().enumerate().skip(1) {
                match action.handler {
                    SIG_DFL => {}
                    SIG_IGN => ignored |= 1 << (signal - 1),
                    _ => caught |= 1 << (signal - 1),
                }
            }
            let thread = of.or(p.threads.first().copied());
            let thread = thread.and_then(|t| w.core.thread(t));
            let (blocked, pending) = thread.map_or((0, 0), |t| (t.mask, t.pending));
            format!(
                "Name:\t{}\nUmask:\t{:04o}\nState:\t{state}\nTgid:\t{}\nNgid:\t0\nPid:\t{}\nPPid:\t{}\nTracerPid:\t0\n\
                 Uid:\t0\t0\t0\t0\nGid:\t0\t0\t0\t0\nFDSize:\t{}\nGroups:\t0 \n\
                 VmSize:\t{:8} kB\nVmRSS:\t{:8} kB\nThreads:\t{}\n\
                 SigPnd:\t{pending:016x}\nShdPnd:\t{:016x}\nSigBlk:\t{blocked:016x}\nSigIgn:\t{ignored:016x}\nSigCgt:\t{caught:016x}\n",
                name_of(w, p, of),
                p.fs.umask,
                p.pid,
                of.unwrap_or(p.pid),
                p.parent,
                p.fds.list().len().next_multiple_of(64).max(64),
                size / 1024,
                resident * 4,
                p.threads.len().max(1),
                p.pending,
            )
            .into_bytes()
        }
        Source::Statm(pid) => {
            // In pages: promised, touched, and what a world does not know: shared, program, 0, data, 0.
            let (size, resident) = memory_of(w, pid);
            format!("{} {resident} 0 0 0 0 0\n", size / PAGE).into_bytes()
        }
        Source::Stat(pid, of) => {
            let (size, resident) = memory_of(w, pid);
            let Some(p) = w.procs.get(pid) else {
                return Vec::new();
            };
            // The 52 fields of Linux. What a world does not know is 0.
            let mut fields = [0u64; 52];
            fields[3] = p.parent as u64; // ppid
            fields[4] = p.pgid as u64; // process group
            fields[5] = p.sid as u64; // session
            fields[7] = u64::MAX; // no terminal has a group in front: -1
            // All of the time as time of the program, and that of its children only for the whole process.
            fields[13] = match of {
                Some(t) => w.core.thread(t).map_or(0, |thread| thread.cpu),
                None => crate::proc::cpu_of(w, pid),
            } / TICK;
            fields[15] = if of.is_none() { p.cpu_children / TICK } else { 0 };
            fields[17] = (20 + p.nice) as u64; // priority
            fields[18] = p.nice as u64;
            fields[19] = p.threads.len().max(1) as u64;
            fields[21] = p.born / TICK; // when it was made
            fields[22] = size;
            fields[23] = resident;
            fields[24] = u64::MAX; // no limit on the memory in use
            let mut line = format!(
                "{} ({}) {}",
                of.unwrap_or(p.pid),
                name_of(w, p, of),
                state_of(w, p, of)
            );
            for (number, field) in fields.iter().enumerate().skip(3) {
                match number {
                    7 | 18 => line.push_str(&format!(" {}", *field as i64)),
                    _ => line.push_str(&format!(" {field}")),
                }
            }
            line.push('\n');
            line.into_bytes()
        }
        Source::Comm(pid, of) => match w.procs.get(pid) {
            Some(p) => (name_of(w, p, of) + "\n").into_bytes(),
            None => Vec::new(),
        },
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
        Source::Environ(pid) => {
            let Some(space) = w.procs.get(pid).filter(|p| p.ended.is_none()).map(|p| p.space) else {
                return Vec::new();
            };
            mem::with(w, space, |m, w| {
                let place = m.environ.clone();
                let mut text = alloc::vec![0; (place.end - place.start) as usize];
                m.get(w, place.start, &mut text).map(|()| text)
            })
            .and_then(|text| text)
            .unwrap_or_default()
        }
        Source::Maps(pid) => {
            let Some(space) = w.procs.get(pid).filter(|p| p.ended.is_none()).map(|p| p.space) else {
                return Vec::new();
            };
            let Ok((areas, heap)) = mem::with(w, space, |m, _| {
                let heap = m.brk_start.div_ceil(PAGE) * PAGE;
                (
                    m.areas().collect::<Vec<(u64, mem::Area)>>(),
                    (m.brk > m.brk_start).then_some(heap),
                )
            }) else {
                return Vec::new();
            };
            let mut text = String::new();
            for (start, area) in areas {
                let right =
                    |bit: u32, letter: char| if area.prot & bit != 0 { letter } else { '-' };
                let shared = if area.flags & MAP_SHARED != 0 {
                    's'
                } else {
                    'p'
                };
                let (offset, ino, name) = match area.file {
                    Some((open, offset)) => {
                        let ino = ino_of(w, open).unwrap_or(0);
                        (offset, ino, name_of_open(w, open))
                    }
                    None if Some(start) == heap => (0, 0, b"[heap]".to_vec()),
                    None if start < mem::STACK_TOP && mem::STACK_TOP <= area.end => {
                        (0, 0, b"[stack]".to_vec())
                    }
                    None => (0, 0, Vec::new()),
                };
                let dev = if ino == 0 { 0 } else { DEV_TREE };
                let mut line = format!(
                    "{start:08x}-{:08x} {}{}{}{shared} {offset:08x} {:02x}:{:02x} {ino} ",
                    area.end,
                    right(PROT_READ, 'r'),
                    right(PROT_WRITE, 'w'),
                    right(PROT_EXEC, 'x'),
                    dev >> 8,
                    dev & 0xFF,
                );
                if !name.is_empty() {
                    // Linux puts the name at column 73.
                    while line.len() < 73 {
                        line.push(' ');
                    }
                    line.push_str(&String::from_utf8_lossy(&name));
                }
                line.push('\n');
                text.push_str(&line);
            }
            text.into_bytes()
        }
    }
}

// ---------------------------------------------------------------------------
// Open files
// ---------------------------------------------------------------------------

/// Anything behind a file number (contract, 14.3). files.rs, pipes.rs and
/// http.rs have such things. The first five functions are those of the
/// contract. The others have a body here, so a new kind of open file needs
/// only what is special about it. New functions must come with a body too.
///
/// Who may read and who may write is not the object's business: `files::read`
/// and `files::write` look at the way the file was opened (O_RDONLY,
/// O_WRONLY, O_PATH) before they call it. O_APPEND is theirs too.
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
    fn stat(&self, w: &World) -> Result<Stat, Errno> {
        w.files.stat(self.ino().unwrap_or(ANON))
    }
    /// lseek. `Err(ESPIPE)` for what has no position.
    fn seek(&mut self, _w: &mut World, _offset: i64, _whence: u32) -> Result<u64, Errno> {
        Err(ESPIPE)
    }
    /// The node of the tree behind it, if it has one.
    fn ino(&self) -> Option<Ino> {
        None
    }
    /// The last holder let go.
    fn close(&mut self, _w: &mut World) {}

    /// True if it can be read and written at a place of the caller's choice (pread64, pwrite64).
    fn any_place(&self) -> bool {
        false
    }
    /// True if poll and epoll can wait for it. A file or a folder is always
    /// ready, and epoll refuses it (EPERM), as on Linux.
    fn waits(&self) -> bool {
        true
    }
    /// A count that moves whenever something new has come that `ready` may
    /// show: more bytes, more room, the other side gone. Edge-triggered epoll
    /// tells an event once for each move. A kind that leaves this at 0 is
    /// told once each time its `ready` bits change.
    fn pulse(&self, _w: &World) -> u64 {
        0
    }
    /// What `readlink /proc/PID/fd/N` shows for a thing that has no path.
    fn label(&self, _w: &World) -> Vec<u8> {
        b"anon_inode:[file]".to_vec()
    }
    /// fcntl codes that only this kind knows (the size of a pipe).
    fn control(&mut self, _w: &mut World, _what: u32, _arg: u64) -> Result<i64, Errno> {
        Err(EINVAL)
    }
    /// The epoll set, if this is one.
    fn epoll(&mut self) -> Option<&mut crate::pipes::Epoll> {
        None
    }
    /// What only a socket can do, if this is one (http.rs).
    fn socket(&mut self) -> Option<&mut dyn crate::http::Socket> {
        None
    }
    /// The number of the watcher, if this is one (watch.rs).
    fn watcher(&self) -> Option<u32> {
        None
    }
}

impl Files {
    fn seat(&self, id: OpenId) -> Option<&Seat> {
        self.opens.get(id as usize).filter(|s| s.holders > 0)
    }

    fn seat_mut(&mut self, id: OpenId) -> Option<&mut Seat> {
        self.opens.get_mut(id as usize).filter(|s| s.holders > 0)
    }
}

/// Puts a new open file into the table. It has one holder: the caller.
/// `flags` are its O_ flags (how it was opened, O_APPEND, O_NONBLOCK).
pub fn install(w: &mut World, open: Box<dyn Open>, flags: u32) -> OpenId {
    match w.files.free_seats.pop() {
        Some(free) => {
            let seat = &mut w.files.opens[free as usize];
            (seat.open, seat.holders, seat.flags) = (Some(open), 1, flags);
            seat.turn = seat.turn.wrapping_add(1);
            free
        }
        None => {
            w.files.opens.push(Seat {
                open: Some(open),
                holders: 1,
                flags,
                turn: 0,
            });
            (w.files.opens.len() - 1) as OpenId
        }
    }
}

/// One more holder of an open file: a file number, or a memory area.
pub fn hold(w: &mut World, id: OpenId) {
    if let Some(seat) = w.files.seat_mut(id) {
        seat.holders += 1;
    }
}

/// One holder less. The last one closes it.
pub fn release(w: &mut World, id: OpenId) {
    let Some(seat) = w.files.seat_mut(id) else {
        return;
    };
    if seat.holders > 1 {
        seat.holders -= 1;
        return;
    }
    // The last holder. The seat stays taken until the object has closed.
    locks::closed(w, id);
    watch::closed(w, id);
    if let Some(mut open) = w.files.opens[id as usize].open.take() {
        open.close(w);
    }
    w.files.opens[id as usize].holders = 0;
    w.files.free_seats.push(id);
    crate::core::changed(w);
}

/// The numbers of all open files, also of those that lie in a waiting message. For /proc/net.
pub fn all_ids(w: &World) -> Vec<OpenId> {
    (0..w.files.opens.len() as OpenId)
        .filter(|&id| w.files.seat(id).is_some())
        .collect()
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
        .seat_mut(id)
        .and_then(|s| s.open.take())
        .ok_or(EBADF)?;
    let result = f(open.as_mut(), w);
    w.files.opens[id as usize].open = Some(open);
    Ok(result)
}

/// Puts another object behind an open file: a socket becomes something else
/// when it is connected (local.rs). Its holders, its flags and its place in
/// epoll sets stay. The old object is not closed.
pub fn exchange(w: &mut World, id: OpenId, open: Box<dyn Open>) {
    if let Some(seat) = w.files.seat_mut(id) {
        seat.open = Some(open);
    }
    crate::core::changed(w);
}

/// Reads from an open file. EBADF if it was not opened for reading.
pub fn read(w: &mut World, id: OpenId, at: Option<u64>, to: &mut [u8]) -> Io {
    let flags = flags(w, id);
    if flags & O_PATH != 0 || flags & O_ACCMODE == O_WRONLY {
        return Io::Fail(EBADF);
    }
    with_open(w, id, |open, w| open.read(w, at, to)).unwrap_or(Io::Fail(EBADF))
}

/// Writes to an open file. EBADF if it was not opened for writing. With
/// O_APPEND every write goes to the end, wherever the position is, and
/// whatever place the caller names (as on Linux).
pub fn write(w: &mut World, id: OpenId, at: Option<u64>, from: &[u8]) -> Io {
    let flags = flags(w, id);
    if flags & O_PATH != 0 || flags & O_ACCMODE == O_RDONLY {
        return Io::Fail(EBADF);
    }
    with_open(w, id, |open, w| {
        if flags & O_APPEND == 0 {
            return open.write(w, at, from);
        }
        match at {
            None => {
                let _ = open.seek(w, 0, SEEK_END);
                open.write(w, None, from)
            }
            Some(_) => {
                let end = open.stat(w).map_or(0, |s| s.size as u64);
                open.write(w, Some(end), from)
            }
        }
    })
    .unwrap_or(Io::Fail(EBADF))
}

/// The epoll bits of an open file that are true now. POLLNVAL if it does not exist.
pub fn ready(w: &World, id: OpenId) -> u32 {
    match w.files.seat(id).and_then(|s| s.open.as_ref()) {
        Some(open) => open.ready(w),
        None => POLLNVAL,
    }
}

/// See `Open::pulse`.
pub fn pulse(w: &World, id: OpenId) -> u64 {
    w.files
        .seat(id)
        .and_then(|s| s.open.as_ref())
        .map_or(0, |open| open.pulse(w))
}

/// See `Open::waits`.
pub fn waits(w: &World, id: OpenId) -> bool {
    w.files
        .seat(id)
        .and_then(|s| s.open.as_ref())
        .is_some_and(|open| open.waits())
}

/// The world page with bytes `n * 4096` onward of an open file, for mmap.
pub fn page(w: &mut World, id: OpenId, n: u64) -> Result<u32, Errno> {
    with_open(w, id, |open, w| open.page(w, n))?
}

/// The O_ flags of an open file.
pub fn flags(w: &World, id: OpenId) -> u32 {
    w.files.seat(id).map_or(0, |s| s.flags)
}

/// Changes O_ flags of an open file: those in `mask` become those in `to`.
pub fn set_flags(w: &mut World, id: OpenId, mask: u32, to: u32) {
    if let Some(seat) = w.files.seat_mut(id) {
        seat.flags = seat.flags & !mask | to & mask;
    }
}

/// A number that tells this open file from every other that ever had the
/// same `OpenId`. For whoever keeps an id without holding it.
pub fn turn_of(w: &World, id: OpenId) -> Option<u32> {
    w.files.seat(id).map(|s| s.turn)
}

/// The node of the tree behind an open file.
pub fn ino_of(w: &World, id: OpenId) -> Option<Ino> {
    w.files
        .seat(id)
        .and_then(|s| s.open.as_ref())
        .and_then(|o| o.ino())
}

/// How many open files there are. For tests and /proc.
pub fn open_count(w: &World) -> usize {
    w.files.opens.iter().filter(|s| s.holders > 0).count()
}

/// What `readlink /proc/PID/fd/N` shows: the path of the file, with
/// ` (deleted)` if it has no name any more; or a label like `pipe:[7]`.
fn name_of_open(w: &World, id: OpenId) -> Vec<u8> {
    let Some(open) = w.files.seat(id).and_then(|s| s.open.as_ref()) else {
        return Vec::new();
    };
    match open
        .ino()
        .and_then(|ino| w.files.node(ino).ok().map(|n| (ino, n)))
    {
        Some((ino, node)) if !matches!(node.kind, Kind::Pipe(_) | Kind::Socket | Kind::Anon) => {
            let mut path = w.files.path_of(ino);
            if node.links == 0 {
                path.extend_from_slice(b" (deleted)");
            }
            path
        }
        _ => open.label(w),
    }
}

/// Moves a position as lseek does. `end` is what SEEK_END counts from.
fn seek_to(pos: u64, end: u64, offset: i64, whence: u32) -> Result<u64, Errno> {
    let base = match whence {
        SEEK_SET => 0,
        SEEK_CUR => pos as i64,
        SEEK_END => end as i64,
        _ => return Err(EINVAL),
    };
    base.checked_add(offset)
        .filter(|&to| to >= 0)
        .map(|to| to as u64)
        .ok_or(EINVAL)
}

/// What every open file of /dev and /proc answers to ioctl: "not a terminal" (8.5).
fn no_terminal() -> Result<i64, Errno> {
    Err(ENOTTY)
}

/// An open file of the tree.
struct FileOpen {
    ino: Ino,
    pos: u64,
}

impl Open for FileOpen {
    fn read(&mut self, w: &mut World, at: Option<u64>, to: &mut [u8]) -> Io {
        match read_node(w, self.ino, at.unwrap_or(self.pos), to) {
            Ok(n) => {
                if at.is_none() {
                    self.pos += n as u64;
                }
                Io::Done(n)
            }
            Err(e) => Io::Fail(e),
        }
    }

    fn write(&mut self, w: &mut World, at: Option<u64>, from: &[u8]) -> Io {
        let pos = at.unwrap_or(self.pos);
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
        if n.checked_mul(PAGE).is_none_or(|at| at >= *size) {
            return Err(ENXIO); // behind the end of the file
        }
        page_of_node(w, self.ino, n)
    }

    fn ioctl(&mut self, w: &mut World, what: u32, arg: u64, m: &mut Memory) -> Result<i64, Errno> {
        match what {
            FIONREAD => {
                let size = w.files.stat(self.ino)?.size as u64;
                let left = size.saturating_sub(self.pos).min(i32::MAX as u64) as i32;
                m.put(w, arg, &left.to_le_bytes())?;
                Ok(0)
            }
            _ => no_terminal(), // TCGETS, TIOCGWINSZ, TIOCGPGRP: "not a terminal" (8.5)
        }
    }

    fn seek(&mut self, w: &mut World, offset: i64, whence: u32) -> Result<u64, Errno> {
        let size = w.files.stat(self.ino)?.size as u64;
        self.pos = match whence {
            // Where data is, and where the next hole is. A file here is told as
            // one piece of data with a hole at its end, which Linux allows.
            SEEK_DATA | SEEK_HOLE if offset < 0 || offset as u64 >= size => return Err(ENXIO),
            SEEK_DATA => offset as u64,
            SEEK_HOLE => size,
            _ => seek_to(self.pos, size, offset, whence)?,
        };
        Ok(self.pos)
    }

    fn ino(&self) -> Option<Ino> {
        Some(self.ino)
    }

    fn close(&mut self, w: &mut World) {
        let_go(w, self.ino);
    }

    fn any_place(&self) -> bool {
        true
    }

    fn waits(&self) -> bool {
        false
    }
}

/// An open folder, or an open `/proc/PID/fd`. Its position is the place
/// where getdents64 goes on (see `Dir`): 0 is `.`, 1 is `..`, then the names.
struct DirOpen {
    ino: Ino,
    pos: u64,
}

impl Open for DirOpen {
    fn read(&mut self, _w: &mut World, _at: Option<u64>, _to: &mut [u8]) -> Io {
        Io::Fail(EISDIR)
    }

    fn write(&mut self, _w: &mut World, _at: Option<u64>, _from: &[u8]) -> Io {
        Io::Fail(EBADF)
    }

    fn ready(&self, _w: &World) -> u32 {
        POLLIN | POLLOUT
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
        no_terminal()
    }

    fn seek(&mut self, _w: &mut World, offset: i64, whence: u32) -> Result<u64, Errno> {
        if whence == SEEK_END {
            return Err(EINVAL);
        }
        self.pos = seek_to(self.pos, 0, offset, whence)?;
        Ok(self.pos)
    }

    fn ino(&self) -> Option<Ino> {
        Some(self.ino)
    }

    fn close(&mut self, w: &mut World) {
        let_go(w, self.ino);
    }

    fn waits(&self) -> bool {
        false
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
                // Straight from the kernel, each time: the world kernel keeps no
                // random state of its own (8.5). One RANDOM call gives a page at most.
                for part in to.chunks_mut(PAGE as usize) {
                    crate::core::random(w, part);
                }
                Io::Done(to.len())
            }
            Dev::Tty => Io::Fail(ENXIO),
            Dev::World => {
                // Any byte of the world by its offset, the running world kernel included (8.3).
                let pos = at.unwrap_or(self.pos);
                let n = (w.pages as u64 * PAGE)
                    .saturating_sub(pos)
                    .min(to.len() as u64) as usize;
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
                let n = (w.pages as u64 * PAGE)
                    .saturating_sub(pos)
                    .min(from.len() as u64) as usize;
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
        no_terminal()
    }

    fn seek(&mut self, w: &mut World, offset: i64, whence: u32) -> Result<u64, Errno> {
        let end = if self.dev == Dev::World {
            w.pages as u64 * PAGE
        } else {
            0
        };
        self.pos = seek_to(self.pos, end, offset, whence)?;
        // The other devices have no place; Linux answers 0 for them.
        Ok(if self.dev == Dev::World { self.pos } else { 0 })
    }

    fn ino(&self) -> Option<Ino> {
        Some(self.ino)
    }

    fn close(&mut self, w: &mut World) {
        let_go(w, self.ino);
    }

    fn any_place(&self) -> bool {
        true
    }

    fn waits(&self) -> bool {
        false
    }
}

/// An open file of /proc: the text as it was when it was opened.
struct TextOpen {
    ino: Ino,
    source: Source,
    text: Vec<u8>,
    pos: u64,
}

impl Open for TextOpen {
    fn read(&mut self, _w: &mut World, at: Option<u64>, to: &mut [u8]) -> Io {
        let from = at.unwrap_or(self.pos).min(self.text.len() as u64) as usize;
        let n = (self.text.len() - from).min(to.len());
        to[..n].copy_from_slice(&self.text[from..from + n]);
        if at.is_none() {
            self.pos = (from + n) as u64;
        }
        Io::Done(n)
    }

    fn write(&mut self, _w: &mut World, _at: Option<u64>, from: &[u8]) -> Io {
        match self.source {
            // Linux lets root write here. A world promises memory freely
            // whatever is written (8.5), so the bytes are taken and dropped.
            Source::Overcommit => Io::Done(from.len()),
            _ => Io::Fail(EIO),
        }
    }

    fn ready(&self, _w: &World) -> u32 {
        POLLIN | POLLOUT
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
        no_terminal()
    }

    fn seek(&mut self, _w: &mut World, offset: i64, whence: u32) -> Result<u64, Errno> {
        self.pos = seek_to(self.pos, self.text.len() as u64, offset, whence)?;
        Ok(self.pos)
    }

    fn ino(&self) -> Option<Ino> {
        Some(self.ino)
    }

    fn close(&mut self, w: &mut World) {
        let_go(w, self.ino);
    }

    fn any_place(&self) -> bool {
        true
    }

    fn waits(&self) -> bool {
        false
    }
}

/// An open `/proc/PID/mem`: the memory of a process, by address (8.3).
struct MemOpen {
    ino: Ino,
    pid: Pid,
    pos: u64,
}

impl MemOpen {
    /// Moves bytes page by page, so that a range that is only partly there
    /// gives its first part, as on Linux.
    fn each_page(
        &mut self,
        w: &mut World,
        at: Option<u64>,
        len: usize,
        mut one: impl FnMut(&mut Memory, &mut World, u64, usize, usize) -> Result<(), Errno>,
    ) -> Io {
        let Some(space) = w
            .procs
            .get(self.pid)
            .filter(|p| p.ended.is_none())
            .map(|p| p.space)
        else {
            return Io::Done(0); // the process has ended
        };
        let start = at.unwrap_or(self.pos);
        let moved = mem::with(w, space, |m, w| {
            let mut done = 0;
            while done < len {
                let Some(addr) = start.checked_add(done as u64) else {
                    break;
                };
                let n = ((PAGE - addr % PAGE) as usize).min(len - done);
                if one(m, w, addr, done, n).is_err() {
                    break;
                }
                done += n;
            }
            done
        });
        match moved {
            Ok(0) if len > 0 => Io::Fail(EIO),
            Ok(done) => {
                if at.is_none() {
                    self.pos = start.wrapping_add(done as u64);
                }
                Io::Done(done)
            }
            Err(_) => Io::Fail(EIO),
        }
    }
}

impl Open for MemOpen {
    fn read(&mut self, w: &mut World, at: Option<u64>, to: &mut [u8]) -> Io {
        let len = to.len();
        self.each_page(w, at, len, |m, w, addr, done, n| {
            m.get(w, addr, &mut to[done..done + n])
        })
    }

    fn write(&mut self, w: &mut World, at: Option<u64>, from: &[u8]) -> Io {
        // Root writes also where the program itself may only read (8.3).
        self.each_page(w, at, from.len(), |m, w, addr, done, n| {
            m.put_as(w, addr, &from[done..done + n], true)
        })
    }

    fn ready(&self, _w: &World) -> u32 {
        POLLIN | POLLOUT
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
        no_terminal()
    }

    fn seek(&mut self, _w: &mut World, offset: i64, whence: u32) -> Result<u64, Errno> {
        // An address can be above the largest positive offset, so the sum wraps on purpose.
        self.pos = match whence {
            SEEK_SET => offset as u64,
            SEEK_CUR => self.pos.wrapping_add(offset as u64),
            _ => return Err(EINVAL),
        };
        Ok(self.pos)
    }

    fn ino(&self) -> Option<Ino> {
        Some(self.ino)
    }

    fn close(&mut self, w: &mut World) {
        let_go(w, self.ino);
    }

    fn any_place(&self) -> bool {
        true
    }

    fn waits(&self) -> bool {
        false
    }
}

/// A node opened with O_PATH: it only names the node. Reading and writing
/// are refused by `files::read` and `files::write`.
struct PathOpen {
    ino: Ino,
}

impl Open for PathOpen {
    fn read(&mut self, _w: &mut World, _at: Option<u64>, _to: &mut [u8]) -> Io {
        Io::Fail(EBADF)
    }

    fn write(&mut self, _w: &mut World, _at: Option<u64>, _from: &[u8]) -> Io {
        Io::Fail(EBADF)
    }

    fn ready(&self, _w: &World) -> u32 {
        POLLNVAL
    }

    fn page(&mut self, _w: &mut World, _n: u64) -> Result<u32, Errno> {
        Err(EBADF)
    }

    fn ioctl(
        &mut self,
        _w: &mut World,
        _what: u32,
        _arg: u64,
        _m: &mut Memory,
    ) -> Result<i64, Errno> {
        Err(EBADF)
    }

    fn seek(&mut self, _w: &mut World, _offset: i64, _whence: u32) -> Result<u64, Errno> {
        Err(EBADF)
    }

    fn ino(&self) -> Option<Ino> {
        Some(self.ino)
    }

    fn close(&mut self, w: &mut World) {
        let_go(w, self.ino);
    }

    fn waits(&self) -> bool {
        false
    }
}

/// Opens a node of the tree. Gives a new open file with one holder.
pub fn open_node(w: &mut World, ino: Ino, flags: u32) -> Result<OpenId, Errno> {
    let node = w.files.node(ino)?;
    let flags = match node.grows {
        true => flags & !O_TRUNC | O_APPEND,
        false => flags,
    };
    if flags & O_PATH != 0 {
        if flags & O_DIRECTORY != 0 && !matches!(node.kind, Kind::Folder(_) | Kind::FdDir(_)) {
            return Err(ENOTDIR);
        }
        w.files.node_mut(ino)?.opened += 1;
        let kept = flags & (O_PATH | O_DIRECTORY | O_NOFOLLOW);
        return Ok(install(w, Box::new(PathOpen { ino }), kept));
    }
    if flags & O_ACCMODE == O_ACCMODE {
        return Err(EINVAL);
    }
    let wants_folder = flags & O_DIRECTORY != 0;
    let writes = flags & O_ACCMODE != O_RDONLY;
    // What the node is, in a form that does not borrow the tree.
    enum What {
        Folder,
        File,
        Device(Dev),
        Text(Source),
        Mem(Pid),
        Pipe(usize),
    }
    let what = match &node.kind {
        Kind::Folder(_) | Kind::FdDir(_) if writes || flags & (O_CREAT | O_TRUNC) != 0 => {
            return Err(EISDIR);
        }
        Kind::Folder(_) | Kind::FdDir(_) => What::Folder,
        _ if wants_folder => return Err(ENOTDIR),
        Kind::Link(_) | Kind::SelfLink | Kind::Cwd(_) => return Err(ELOOP),
        Kind::Device(Dev::Tty) => return Err(ENXIO), // there is no terminal (8.6)
        Kind::Device(dev) => What::Device(*dev),
        Kind::File { .. } => What::File,
        Kind::Text(source) => What::Text(*source),
        Kind::Mem(pid) => What::Mem(*pid),
        Kind::Pipe(pipe) => What::Pipe(*pipe),
        Kind::Socket | Kind::SocketName | Kind::Anon => return Err(ENXIO),
    };
    let truncate = matches!(what, What::File) && flags & O_TRUNC != 0;
    let open: Box<dyn Open> = match what {
        What::Folder => Box::new(DirOpen { ino, pos: 0 }),
        What::File => Box::new(FileOpen { ino, pos: 0 }),
        What::Device(dev) => Box::new(DevOpen { dev, ino, pos: 0 }),
        What::Text(source) => {
            let text = text_of(w, source);
            Box::new(TextOpen {
                ino,
                source,
                text,
                pos: 0,
            })
        }
        What::Mem(pid) => Box::new(MemOpen { ino, pid, pos: 0 }),
        What::Pipe(pipe) => crate::pipes::open_end(w, pipe, ino, flags)?,
    };
    w.files.node_mut(ino)?.opened += 1;
    if truncate {
        // Linux cuts the file also when it is opened for reading only.
        truncate_node(w, ino, 0)?;
    }
    let kept = flags & !(O_CREAT | O_EXCL | O_TRUNC | O_NOCTTY | O_CLOEXEC) | O_LARGEFILE;
    let id = install(w, open, kept);
    watch::used(w, id, watch::IN_OPEN);
    if truncate {
        watch::told(w, ino, watch::IN_MODIFY);
    }
    Ok(id)
}

/// A file with several names remembers the one by which it was opened last:
/// `/proc/PID/fd` shows that one, and who watches a folder is told it.
fn remember(w: &mut World, spot: &Spot, ino: Ino) {
    let (dir, name) = (spot.dir, &spot.name[..]);
    let other = |node: &Node| (node.parent, &node.name[..]) != (dir, name);
    if w.files.node(ino).is_ok_and(other)
        && w.files
            .folder(dir)
            .is_ok_and(|names| names.get(name) == Some(ino))
        && let Ok(node) = w.files.node_mut(ino)
    {
        (node.parent, node.name) = (dir, Rc::from(name));
    }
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
    if flags & O_TMPFILE == O_TMPFILE {
        return Err(EOPNOTSUPP); // a file without a name: programs then make one with a name
    }
    let only_names = flags & O_PATH != 0;
    let create = flags & O_CREAT != 0 && !only_names;
    if create && flags & O_DIRECTORY != 0 {
        return Err(EINVAL);
    }
    // O_EXCL: the name itself must be free, also if it is a link to nothing.
    let follow = if flags & O_NOFOLLOW != 0 || (create && flags & O_EXCL != 0) {
        Follow::No
    } else {
        Follow::Yes
    };
    let spot = locate(view(w), from, path, follow, &mut 0)?;
    match spot.found {
        Some(_) => {
            if create && flags & O_EXCL != 0 {
                return Err(EEXIST);
            }
            let ino = match spot.existing(view(w))? {
                Found::Node(ino) => ino,
                Found::FdLink(..) => return Err(ELOOP),
            };
            remember(w, &spot, ino);
            open_node(w, ino, flags)
        }
        None if !create => {
            missed(w, from, path);
            Err(ENOENT)
        }
        None if spot.slash => Err(EISDIR),
        None => {
            if w.files.node(spot.dir)?.fixed {
                return Err(ENOENT); // nothing can be made in /proc
            }
            let kind = Kind::File {
                pages: PageList::new(),
                size: 0,
            };
            let rights = (mode & 0o7777 & !fs.umask) as u16;
            let ino = make_told(w, spot.dir, &spot.name, kind, rights)?;
            open_node(w, ino, flags & !O_TRUNC)
        }
    }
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

    fn slot(&self, fd: i32) -> Result<(OpenId, bool), Errno> {
        usize::try_from(fd)
            .ok()
            .and_then(|fd| self.slots.get(fd).copied().flatten())
            .ok_or(EBADF)
    }

    /// The open file behind a file number.
    pub fn get(&self, fd: i32) -> Result<OpenId, Errno> {
        self.slot(fd).map(|s| s.0)
    }

    pub fn cloexec(&self, fd: i32) -> Result<bool, Errno> {
        self.slot(fd).map(|s| s.1)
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
    /// table takes over the caller's hold on it. EMFILE if no number is free.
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

    /// execve of process `pid`: closes every file number that was opened with O_CLOEXEC.
    pub fn close_on_exec(&mut self, w: &mut World, pid: Pid) {
        for slot in &mut self.slots {
            if let Some((id, true)) = *slot {
                *slot = None;
                leave(w, pid, id);
            }
        }
    }

    /// The end of process `pid`: closes everything.
    pub fn close_all(&mut self, w: &mut World, pid: Pid) {
        for (id, _) in core::mem::take(&mut self.slots).into_iter().flatten() {
            leave(w, pid, id);
        }
    }
}

/// Process `pid` has given up a file number of this open file.
fn leave(w: &mut World, pid: Pid, id: OpenId) {
    locks::left_by(w, pid, id);
    release(w, id);
}

/// The output file of a command only grows from now on (contract, 8.8). A
/// program that opens it once more, as `echo x > /dev/stdout` and
/// `tee /dev/stderr` do, adds at its end, as it would on a terminal or a pipe.
/// Without this it would cut off all that the command has printed so far.
pub fn only_grows(w: &mut World, id: OpenId) {
    if let Some(node) = ino_of(w, id).and_then(|ino| w.files.node_mut(ino).ok()) {
        node.grows = true;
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

/// The folder that a path of an `...at` call starts from. A path that begins
/// with `/` does not look at `dirfd` at all.
fn start_of(w: &World, t: Tid, dirfd: i32, path: &[u8]) -> Result<Ino, Errno> {
    match path.first() {
        Some(b'/') => return Ok(ROOT),
        Some(_) => {}
        None => return Err(ENOENT), // no path at all: whatever `dirfd` is
    }
    if dirfd == AT_FDCWD {
        return Ok(fs_of(w, t)?.cwd);
    }
    let ino = ino_of(w, open_of(w, t, dirfd)?).ok_or(ENOTDIR)?;
    view(w).need_folder(ino)?;
    Ok(ino)
}

/// Reads a path out of the memory of the calling program.
fn path_arg(w: &mut World, t: Tid, at: u64) -> Result<Vec<u8>, Errno> {
    let space = w.space_of(t)?;
    mem::get_str(w, space, at, PATH_MOST)
}

fn with_fds<R>(w: &mut World, t: Tid, f: impl FnOnce(&mut Fds) -> R) -> Result<R, Errno> {
    let pid = w.pid_of(t);
    Ok(f(&mut w.procs.get_mut(pid).ok_or(ESRCH)?.fds))
}

/// Gives the lowest free file number from `from` on to a new open file. If
/// there is none, the open file is closed again.
fn give_fd(w: &mut World, t: Tid, id: OpenId, cloexec: bool, from: usize) -> Res {
    match with_fds(w, t, |fds| fds.add(id, cloexec, from)) {
        Ok(Ok(fd)) => Ok(fd as i64),
        Ok(Err(e)) | Err(e) => {
            release(w, id);
            Err(e)
        }
    }
}

/// EMFILE if the process has no file number left. Asked before anything is
/// made, so a call that fails for this reason has changed nothing.
pub(crate) fn need_free_fd(w: &mut World, t: Tid) -> Result<(), Errno> {
    with_fds(w, t, |fds| {
        let free = (0..FDS_MOST).any(|fd| fds.slots.get(fd).is_none_or(|s| s.is_none()));
        if free { Ok(()) } else { Err(EMFILE) }
    })?
}

/// Finds what a path names, which must be there. A path under /proc, /sys or
/// /dev that is not there is noted for `/proc/pilot/missing`.
fn look(w: &mut World, from: Ino, path: &[u8], follow: Follow) -> Result<Found, Errno> {
    let found = locate(view(w), from, path, follow, &mut 0).and_then(|spot| spot.existing(view(w)));
    if found == Err(ENOENT) {
        missed(w, from, path);
    }
    found
}

/// Like `look`, for callers that need a node: the link `/proc/PID/fd/N` itself is none.
fn look_node(w: &mut World, from: Ino, path: &[u8], follow: Follow) -> Result<Ino, Errno> {
    match look(w, from, path, follow)? {
        Found::Node(ino) => Ok(ino),
        Found::FdLink(..) => Err(EPERM),
    }
}

// ---------------------------------------------------------------------------
// The Linux calls of this file
// ---------------------------------------------------------------------------

/// How many bytes one step of read or write moves through the world kernel.
const CHUNK: usize = 65_536;

pub fn sys_openat(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    let (dirfd, flags, mode) = (a[0] as i32, a[2] as u32, a[3] as u32);
    let path = path_arg(w, t, a[1])?;
    let from = start_of(w, t, dirfd, &path)?;
    let fs = fs_of(w, t)?;
    need_free_fd(w, t)?;
    let id = open_path(w, &fs, from, &path, flags, mode)?;
    give_fd(w, t, id, flags & O_CLOEXEC != 0, 0)
}

pub fn sys_open(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    sys_openat(w, t, &[AT_FDCWD as u64, a[0], a[1], a[2], 0, 0])
}

pub fn sys_close(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    let id = with_fds(w, t, |fds| fds.take(a[0] as i32))??;
    leave(w, w.pid_of(t), id);
    Ok(0)
}

/// close_range: closes all file numbers from the first to the last one, or
/// marks them as closed by execve. Python's `subprocess` asks for it.
pub fn sys_close_range(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    const CLOSE_RANGE_UNSHARE: u32 = 2;
    const CLOSE_RANGE_CLOEXEC: u32 = 4;
    let (first, last, flags) = (a[0] as u32, a[1] as u32, a[2] as u32);
    if first > last || flags & !(CLOSE_RANGE_UNSHARE | CLOSE_RANGE_CLOEXEC) != 0 {
        return Err(EINVAL);
    }
    let pid = w.pid_of(t);
    let proc = w.procs.get(pid).ok_or(ESRCH)?;
    if flags & CLOSE_RANGE_UNSHARE != 0 && proc.threads.len() > 1 {
        // A table of file numbers for one thread alone: a process has one table.
        crate::calls::refused_code(w, "close_range", flags as u64);
        return Err(EINVAL);
    }
    for (fd, id) in proc.fds.list() {
        if !(first..=last).contains(&(fd as u32)) {
            continue;
        }
        if flags & CLOSE_RANGE_CLOEXEC != 0 {
            with_fds(w, t, |fds| fds.set_cloexec(fd, true))??;
        } else {
            with_fds(w, t, |fds| fds.take(fd))??;
            leave(w, pid, id);
        }
    }
    Ok(0)
}

/// What pread64 and pwrite64 ask first: a place that makes sense, on a thing that has places.
fn check_place(w: &World, id: OpenId, at: Option<u64>) -> Result<(), Errno> {
    let Some(at) = at else { return Ok(()) };
    if at > i64::MAX as u64 {
        return Err(EINVAL);
    }
    let has_places = w
        .files
        .seat(id)
        .and_then(|s| s.open.as_ref())
        .is_some_and(|open| open.any_place());
    if has_places { Ok(()) } else { Err(ESPIPE) }
}

fn read_into(w: &mut World, t: Tid, fd: i32, to: u64, count: u64, at: Option<u64>) -> Res {
    let id = open_of(w, t, fd)?;
    let space = w.space_of(t)?;
    let how = flags(w, id);
    if how & O_PATH != 0 || how & O_ACCMODE == O_WRONLY {
        return Err(EBADF);
    }
    check_place(w, id, at)?;
    let count = count.min(CALL_MOST);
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
            Io::Wait if how & O_NONBLOCK != 0 => return Err(EAGAIN),
            Io::Wait => return Err(crate::WAIT),
            Io::Fail(_) if done > 0 => break,
            Io::Fail(e) => return Err(e),
        }
    }
    if done > 0 {
        watch::used(w, id, watch::IN_ACCESS);
    }
    Ok(done as i64)
}

/// What the flags of `sendto` change about one write.
#[derive(Clone, Copy, Default)]
pub(crate) struct WriteHow {
    /// Never wait, whatever the open file says.
    pub dont_wait: bool,
    /// No SIGPIPE when nobody reads; the error alone tells it.
    pub no_signal: bool,
}

/// One step of a write. `Err` is what the call answers if nothing was written
/// before: EAGAIN or WAIT for a thing that is full, EPIPE (with the signal)
/// for a pipe that nobody reads.
fn put_bytes(
    w: &mut World,
    t: Tid,
    id: OpenId,
    at: Option<u64>,
    from: &[u8],
    how: WriteHow,
) -> Result<usize, Errno> {
    match write(w, id, at, from) {
        Io::Done(n) => Ok(n),
        Io::Wait if how.dont_wait || flags(w, id) & O_NONBLOCK != 0 => Err(EAGAIN),
        Io::Wait => Err(crate::WAIT),
        Io::Fail(EPIPE) => {
            if !how.no_signal {
                crate::proc::signal_thread(w, t, SIGPIPE);
            }
            Err(EPIPE)
        }
        Io::Fail(e) => Err(e),
    }
}

/// Copies bytes out of pieces of a program's memory: `to.len()` bytes from byte `from` of all pieces together.
pub(crate) fn gather(
    w: &mut World,
    space: crate::Space,
    pieces: &[IoVec],
    from: u64,
    to: &mut [u8],
) -> Result<(), Errno> {
    let (mut skip, mut done) = (from, 0);
    for piece in pieces {
        if done == to.len() {
            break;
        }
        if skip >= piece.len {
            skip -= piece.len;
            continue;
        }
        let n = (piece.len - skip).min((to.len() - done) as u64) as usize;
        mem::get(w, space, piece.base + skip, &mut to[done..done + n])?;
        (skip, done) = (0, done + n);
    }
    Ok(())
}

/// Writes pieces of memory, one after the other, to an open file.
///
/// The restart rule (8.2): a long write to a pipe or a socket that is full
/// waits, and goes on until every byte is written, as on Linux. How many
/// bytes are through already is kept in the thread's note, so the call that
/// runs again goes on from there. If a signal ends the wait, the call gives
/// the count so far (`core::take_signal`).
pub(crate) fn write_pieces(
    w: &mut World,
    t: Tid,
    id: OpenId,
    pieces: &[IoVec],
    at: Option<u64>,
    how: WriteHow,
) -> Res {
    let space = w.space_of(t)?;
    let opened = flags(w, id);
    if opened & O_PATH != 0 || opened & O_ACCMODE == O_RDONLY {
        return Err(EBADF);
    }
    check_place(w, id, at)?;
    let mut count = 0u64;
    for piece in pieces {
        count = count
            .checked_add(piece.len)
            .filter(|&sum| sum <= i64::MAX as u64)
            .ok_or(EINVAL)?;
    }
    let count = count.min(CALL_MOST);
    let mut buffer = vec![0u8; (count as usize).min(CHUNK)];
    let mut done = w.core.thread(t).map_or(0, |thread| thread.note.value);
    loop {
        let want = (count.saturating_sub(done) as usize).min(CHUNK);
        let got = gather(w, space, pieces, done, &mut buffer[..want]);
        let place = at.map(|at| at + done);
        let written = got.and_then(|()| put_bytes(w, t, id, place, &buffer[..want], how));
        match written {
            Ok(0) => break,
            Ok(n) => {
                done += n as u64;
                if done >= count {
                    break;
                }
                // Less than asked: the next step says why (it is full, or the world has no page left).
            }
            Err(crate::WAIT) => {
                if let Some(thread) = w.core.thread_mut(t) {
                    thread.note.value = done;
                }
                return Err(crate::WAIT);
            }
            Err(_) if done > 0 => break,
            Err(e) => return Err(e),
        }
    }
    if done > 0 {
        watch::used(w, id, watch::IN_MODIFY);
    }
    Ok(done as i64)
}

fn write_from(w: &mut World, t: Tid, fd: i32, from: u64, count: u64, at: Option<u64>) -> Res {
    let id = open_of(w, t, fd)?;
    let piece = IoVec {
        base: from,
        len: count,
    };
    write_pieces(w, t, id, &[piece], at, WriteHow::default())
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

/// `struct iovec`.
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub(crate) struct IoVec {
    pub base: u64,
    pub len: u64,
}

/// The list of pieces of memory that writev, recvmsg and their kin take.
pub(crate) fn pieces_at(w: &mut World, t: Tid, list: u64, count: u64) -> Result<Vec<IoVec>, Errno> {
    if count > 1024 {
        return Err(EINVAL);
    }
    let space = w.space_of(t)?;
    (0..count)
        .map(|i| mem::read(w, space, list + 16 * i))
        .collect()
}

pub fn sys_writev(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    let id = open_of(w, t, a[0] as i32)?;
    let pieces = pieces_at(w, t, a[1], a[2])?;
    write_pieces(w, t, id, &pieces, None, WriteHow::default())
}

pub fn sys_pwritev(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    let id = open_of(w, t, a[0] as i32)?;
    let pieces = pieces_at(w, t, a[1], a[2])?;
    // The place comes in two halves; on x86-64 the first one is all of it.
    write_pieces(w, t, id, &pieces, Some(a[3]), WriteHow::default())
}

/// sendfile: copies from a file to anything that can be written, inside the
/// world kernel. The source must be a thing with places (a file); a pipe is
/// refused with EINVAL, as on Linux, and programs then copy by read and write.
pub fn sys_sendfile(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    let (out_fd, in_fd, place_at, count) = (a[0] as i32, a[1] as i32, a[2], a[3].min(CALL_MOST));
    let from = open_of(w, t, in_fd)?;
    let to = open_of(w, t, out_fd)?;
    let space = w.space_of(t)?;
    let (how_from, how_to) = (flags(w, from), flags(w, to));
    if (how_from | how_to) & O_PATH != 0
        || how_from & O_ACCMODE == O_WRONLY
        || how_to & O_ACCMODE == O_RDONLY
    {
        return Err(EBADF);
    }
    let is_folder = ino_of(w, from).is_some_and(|ino| view(w).need_folder(ino).is_ok());
    if how_to & O_APPEND != 0 || is_folder || check_place(w, from, Some(0)).is_err() {
        return Err(EINVAL);
    }
    let start = if place_at != 0 {
        let place: i64 = mem::read(w, space, place_at)?;
        u64::try_from(place).map_err(|_| EINVAL)?
    } else {
        with_open(w, from, |open, w| open.seek(w, 0, SEEK_CUR))??
    };
    let mut buffer = vec![0u8; (count as usize).min(CHUNK)];
    let mut done = 0u64;
    let mut result = Ok(());
    while done < count {
        let want = ((count - done) as usize).min(CHUNK);
        let n = match read(w, from, Some(start + done), &mut buffer[..want]) {
            Io::Done(0) => break,
            Io::Done(n) => n,
            Io::Wait => break,
            Io::Fail(e) => {
                result = Err(e);
                break;
            }
        };
        match put_bytes(w, t, to, None, &buffer[..n], WriteHow::default()) {
            Ok(moved) => {
                done += moved as u64;
                if moved < n {
                    break;
                }
            }
            Err(e) => {
                result = Err(e);
                break;
            }
        }
    }
    if done == 0 {
        result?; // nothing has changed: the call can wait and run again (8.2)
    } else {
        watch::used(w, from, watch::IN_ACCESS);
        watch::used(w, to, watch::IN_MODIFY);
    }
    if place_at != 0 {
        mem::write(w, space, place_at, &((start + done) as i64))?;
    } else {
        with_open(w, from, |open, w| {
            open.seek(w, (start + done) as i64, SEEK_SET)
        })??;
    }
    Ok(done as i64)
}

pub fn sys_lseek(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    let id = open_of(w, t, a[0] as i32)?;
    with_open(w, id, |open, w| open.seek(w, a[1] as i64, a[2] as u32))?.map(|pos| pos as i64)
}

/// What lstat tells about the link `/proc/PID/fd/N` itself.
fn fd_link_stat(w: &World, pid: Pid, fd: i32) -> Result<Stat, Errno> {
    let id = view(w).open_at(pid, fd).ok_or(ENOENT)?;
    let rights = match flags(w, id) & O_ACCMODE {
        O_RDONLY => 0o500,
        O_WRONLY => 0o300,
        _ => 0o700,
    };
    Ok(Stat {
        dev: DEV_PROC,
        ino: (pid as u64) << 16 | fd as u64,
        nlink: 1,
        mode: S_IFLNK | rights,
        size: 64,
        blksize: 1024,
        atime: sec(w.files.born),
        mtime: sec(w.files.born),
        ctime: sec(w.files.born),
        ..Stat::default()
    })
}

/// What fstat tells about an open file.
fn stat_of_open(w: &mut World, id: OpenId) -> Result<Stat, Errno> {
    with_open(w, id, |open, w| open.stat(w))?
}

/// stat by path, for newfstatat and statx.
fn stat_at(w: &mut World, t: Tid, dirfd: i32, path: &[u8], flags: u32) -> Result<Stat, Errno> {
    if path.is_empty() {
        if flags & AT_EMPTY_PATH == 0 {
            return Err(ENOENT);
        }
        if dirfd == AT_FDCWD {
            return w.files.stat(fs_of(w, t)?.cwd);
        }
        let id = open_of(w, t, dirfd)?;
        return stat_of_open(w, id);
    }
    let from = start_of(w, t, dirfd, path)?;
    let follow = if flags & AT_SYMLINK_NOFOLLOW != 0 {
        Follow::No
    } else {
        Follow::Yes
    };
    match look(w, from, path, follow)? {
        Found::Node(ino) => w.files.stat(ino),
        Found::FdLink(pid, fd) => fd_link_stat(w, pid, fd),
    }
}

/// The path of an `...at` call that may be left out when AT_EMPTY_PATH is given.
fn path_or_empty(w: &mut World, t: Tid, at: u64, flags: u32) -> Result<Vec<u8>, Errno> {
    if at == 0 && flags & AT_EMPTY_PATH != 0 {
        return Ok(Vec::new());
    }
    path_arg(w, t, at)
}

pub fn sys_fstat(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    let id = open_of(w, t, a[0] as i32)?;
    let stat = stat_of_open(w, id)?;
    let space = w.space_of(t)?;
    mem::write(w, space, a[1], &stat)?;
    Ok(0)
}

pub fn sys_newfstatat(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    let (dirfd, flags) = (a[0] as i32, a[3] as u32);
    if flags & !(AT_SYMLINK_NOFOLLOW | AT_NO_AUTOMOUNT | AT_EMPTY_PATH) != 0 {
        return Err(EINVAL);
    }
    let path = path_or_empty(w, t, a[1], flags)?;
    let stat = stat_at(w, t, dirfd, &path, flags)?;
    let space = w.space_of(t)?;
    mem::write(w, space, a[2], &stat)?;
    Ok(0)
}

pub fn sys_stat(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    sys_newfstatat(w, t, &[AT_FDCWD as u64, a[0], a[1], 0, 0, 0])
}

pub fn sys_lstat(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    let flags = AT_SYMLINK_NOFOLLOW as u64;
    sys_newfstatat(w, t, &[AT_FDCWD as u64, a[0], a[1], flags, 0, 0])
}

/// A time as statx tells it.
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct StatxTime {
    sec: i64,
    nsec: u32,
    pad: i32,
}

/// `struct statx`, 256 bytes.
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Statx {
    mask: u32,
    blksize: u32,
    attributes: u64,
    nlink: u32,
    uid: u32,
    gid: u32,
    mode: u16,
    pad: u16,
    ino: u64,
    size: u64,
    blocks: u64,
    attributes_mask: u64,
    atime: StatxTime,
    btime: StatxTime,
    ctime: StatxTime,
    mtime: StatxTime,
    rdev_major: u32,
    rdev_minor: u32,
    dev_major: u32,
    dev_minor: u32,
    mount: u64,
    spare: [u64; 13],
}

/// statx: what stat tells, in the newer form. It gives the basic facts (the
/// mask says so), not the time of birth.
pub fn sys_statx(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    let (dirfd, flags, mask) = (a[0] as i32, a[2] as u32, a[3] as u32);
    let known = AT_SYMLINK_NOFOLLOW | AT_NO_AUTOMOUNT | AT_EMPTY_PATH | AT_STATX_SYNC;
    if flags & !known != 0 || flags & AT_STATX_SYNC == AT_STATX_SYNC || mask & 0x8000_0000 != 0 {
        return Err(EINVAL);
    }
    let path = path_or_empty(w, t, a[1], flags)?;
    let s = stat_at(w, t, dirfd, &path, flags)?;
    let time = |sec: i64, nsec: i64| StatxTime {
        sec,
        nsec: nsec as u32,
        pad: 0,
    };
    let x = Statx {
        mask: 0x7FF, // STATX_BASIC_STATS
        blksize: s.blksize as u32,
        nlink: s.nlink as u32,
        uid: s.uid,
        gid: s.gid,
        mode: s.mode as u16,
        ino: s.ino,
        size: s.size as u64,
        blocks: s.blocks as u64,
        atime: time(s.atime, s.atime_ns),
        ctime: time(s.ctime, s.ctime_ns),
        mtime: time(s.mtime, s.mtime_ns),
        rdev_major: (s.rdev >> 8) as u32,
        rdev_minor: (s.rdev & 0xFF) as u32,
        dev_major: (s.dev >> 8) as u32,
        dev_minor: (s.dev & 0xFF) as u32,
        ..Statx::default()
    };
    let space = w.space_of(t)?;
    mem::write(w, space, a[4], &x)?;
    Ok(0)
}

/// `struct statfs`, 120 bytes.
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct StatFs {
    kind: i64,
    block: i64,
    blocks: u64,
    free: u64,
    available: u64,
    files: u64,
    files_free: u64,
    id: [i32; 2],
    name_most: i64,
    fragment: i64,
    flags: i64,
    spare: [i64; 4],
}

/// statfs: how much room the tree has. All files of a world lie in its
/// memory, so the room is the world's pages. It tells Linux's number for a
/// file system in memory (and Linux's own number for /proc).
pub fn sys_statfs(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    let path = path_arg(w, t, a[0])?;
    let cwd = fs_of(w, t)?.cwd;
    let in_proc = match look(w, cwd, &path, Follow::Yes)? {
        Found::Node(ino) => w.files.node(ino)?.fixed,
        Found::FdLink(..) => true,
    };
    tell_room(w, t, in_proc, a[1])
}

pub fn sys_fstatfs(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    let ino = ino_of(w, open_of(w, t, a[0] as i32)?).unwrap_or(ANON);
    let in_proc = w.files.node(ino)?.fixed;
    tell_room(w, t, in_proc, a[1])
}

/// Writes the `struct statfs` of the tree, or of /proc.
fn tell_room(w: &mut World, t: Tid, in_proc: bool, at: u64) -> Res {
    let free = w.mem.pages.free() as u64;
    let facts = if in_proc {
        StatFs {
            kind: 0x9FA0,
            block: PAGE as i64,
            name_most: NAME_MOST as i64,
            fragment: PAGE as i64,
            flags: 0x20,
            ..StatFs::default()
        }
    } else {
        StatFs {
            kind: 0x0102_1994,
            block: PAGE as i64,
            blocks: w.mem.pages.total() as u64,
            free,
            available: free,
            files: w.files.nodes.len() as u64 + free,
            files_free: free,
            id: [DEV_TREE as i32, 0],
            name_most: NAME_MOST as i64,
            fragment: PAGE as i64,
            flags: 0x20 | 0x400, // the answer is whole; reading does not change times
            ..StatFs::default()
        }
    };
    let space = w.space_of(t)?;
    mem::write(w, space, at, &facts)?;
    Ok(0)
}

/// access and faccessat2. Every process is user 0, and nothing is checked
/// (8.3): what exists can be read and written. Running is the one thing that
/// Linux refuses even root: a file without any x bit.
fn access_at(w: &mut World, t: Tid, dirfd: i32, path_at: u64, mode: u32, flags: u32) -> Res {
    if mode & !7 != 0 || flags & !(AT_EACCESS | AT_SYMLINK_NOFOLLOW | AT_EMPTY_PATH) != 0 {
        return Err(EINVAL);
    }
    let path = path_or_empty(w, t, path_at, flags)?;
    let found = if path.is_empty() {
        if flags & AT_EMPTY_PATH == 0 {
            return Err(ENOENT);
        }
        let ino = match dirfd {
            AT_FDCWD => Some(fs_of(w, t)?.cwd),
            _ => ino_of(w, open_of(w, t, dirfd)?),
        };
        Found::Node(ino.unwrap_or(ANON))
    } else {
        let from = start_of(w, t, dirfd, &path)?;
        let follow = if flags & AT_SYMLINK_NOFOLLOW != 0 {
            Follow::No
        } else {
            Follow::Yes
        };
        look(w, from, &path, follow)?
    };
    if mode & 1 != 0
        && let Found::Node(ino) = found
    {
        let node = w.files.node(ino)?;
        let folder = matches!(node.kind, Kind::Folder(_) | Kind::FdDir(_));
        if !folder && node.mode & 0o111 == 0 {
            return Err(EACCES);
        }
    }
    Ok(0)
}

pub fn sys_access(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    access_at(w, t, AT_FDCWD, a[0], a[1] as u32, 0)
}

/// faccessat: the older form, which has no flags.
pub fn sys_faccessat(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    access_at(w, t, a[0] as i32, a[1], a[2] as u32, 0)
}

pub fn sys_faccessat2(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    access_at(w, t, a[0] as i32, a[1], a[2] as u32, a[3] as u32)
}

/// Where a link points, as readlink tells it. `None` if it is no link.
fn link_text(w: &World, found: Found) -> Option<Vec<u8>> {
    match found {
        Found::FdLink(pid, fd) => Some(name_of_open(w, view(w).open_at(pid, fd)?)),
        Found::Node(ino) => match &w.files.node(ino).ok()?.kind {
            Kind::Link(to) => Some(to.clone()),
            Kind::SelfLink => Some(number(w.files.caller as u64)),
            Kind::Cwd(pid) => {
                let cwd = *w.files.cwds.get(pid)?;
                let mut path = w.files.path_of(cwd);
                if w.files.node(cwd).is_ok_and(|n| n.links == 0) {
                    path.extend_from_slice(b" (deleted)");
                }
                Some(path)
            }
            _ => None,
        },
    }
}

pub fn sys_readlinkat(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    let (dirfd, to, room) = (a[0] as i32, a[2], a[3] as i32);
    if room <= 0 {
        return Err(EINVAL);
    }
    let path = path_arg(w, t, a[1])?;
    let target = if path.is_empty() {
        // The file number itself, if it names a link (opened with O_PATH and O_NOFOLLOW).
        let ino = ino_of(w, open_of(w, t, dirfd)?).ok_or(ENOENT)?;
        link_text(w, Found::Node(ino)).ok_or(ENOENT)?
    } else {
        let from = start_of(w, t, dirfd, &path)?;
        let found = look(w, from, &path, Follow::No)?;
        link_text(w, found).ok_or(EINVAL)?
    };
    let n = target.len().min(room as usize);
    let space = w.space_of(t)?;
    mem::put(w, space, to, &target[..n])?;
    Ok(n as i64)
}

pub fn sys_readlink(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    sys_readlinkat(w, t, &[AT_FDCWD as u64, a[0], a[1], a[2], 0, 0])
}

pub fn sys_getcwd(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    let cwd = fs_of(w, t)?.cwd;
    if cwd != ROOT && w.files.node(cwd)?.links == 0 {
        return Err(ENOENT); // the folder was removed while the process stood in it
    }
    let mut path = w.files.path_of(cwd);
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
    let ino = match look(w, cwd, &path, Follow::Yes)? {
        Found::Node(ino) => ino,
        Found::FdLink(..) => return Err(ENOTDIR),
    };
    go_to(w, t, ino)
}

/// fchdir: the same with the number of an open folder.
pub fn sys_fchdir(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    let ino = ino_of(w, open_of(w, t, a[0] as i32)?).ok_or(ENOTDIR)?;
    go_to(w, t, ino)
}

/// The process stands in the folder `ino` from now on.
fn go_to(w: &mut World, t: Tid, ino: Ino) -> Res {
    view(w).need_folder(ino)?;
    let pid = w.pid_of(t);
    w.procs.get_mut(pid).ok_or(ESRCH)?.fs.cwd = ino;
    stand_in(w, pid, Some(ino));
    Ok(0)
}

pub fn sys_umask(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    // The broken build of T20: not supported. Only a comparison of all files shows it.
    if cfg!(feature = "bad_umask") {
        return Err(ENOSYS);
    }
    // It must give the old mask back (contract, 8.5).
    let pid = w.pid_of(t);
    let fs = &mut w.procs.get_mut(pid).ok_or(ESRCH)?.fs;
    Ok(core::mem::replace(&mut fs.umask, a[0] as u32 & 0o777) as i64)
}

/// fsync and fdatasync: all files of a world lie in its memory, and the floor
/// saves that. There is nothing to do. A pipe cannot be asked, as on Linux.
pub fn sys_fsync(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    let id = open_of(w, t, a[0] as i32)?;
    if flags(w, id) & O_PATH != 0 {
        return Err(EBADF);
    }
    match ino_of(w, id).and_then(|ino| w.files.node(ino).ok()) {
        Some(node) if !matches!(node.kind, Kind::Pipe(_) | Kind::Socket | Kind::Anon) => Ok(0),
        _ => Err(EINVAL),
    }
}

pub fn sys_fdatasync(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    sys_fsync(w, t, a)
}

/// syncfs: the same for everything on one file system.
pub fn sys_syncfs(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    let id = open_of(w, t, a[0] as i32)?;
    if flags(w, id) & O_PATH != 0 {
        return Err(EBADF);
    }
    Ok(0)
}

/// fadvise64: advice about how a file will be read. Nothing here needs it.
pub fn sys_fadvise64(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    let id = open_of(w, t, a[0] as i32)?;
    if flags(w, id) & O_PATH != 0 {
        return Err(EBADF);
    }
    if a[3] > 5 {
        return Err(EINVAL);
    }
    match ino_of(w, id).and_then(|ino| w.files.node(ino).ok()) {
        Some(node) if matches!(node.kind, Kind::Pipe(_) | Kind::Socket) => Err(ESPIPE),
        _ => Ok(0),
    }
}

/// ftruncate: sets the length of an open file. Node's `truncate` and
/// `copyFile`, git and many editors ask for it (beside the lists of 8.4).
pub fn sys_ftruncate(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    let id = open_of(w, t, a[0] as i32)?;
    let how = flags(w, id);
    if how & O_PATH != 0 {
        return Err(EBADF);
    }
    let to = u64::try_from(a[1] as i64).map_err(|_| EINVAL)?;
    let ino = ino_of(w, id).ok_or(EINVAL)?;
    if how & O_ACCMODE == O_RDONLY || !matches!(w.files.node(ino)?.kind, Kind::File { .. }) {
        return Err(EINVAL);
    }
    truncate_node(w, ino, to)?;
    watch::told(w, ino, watch::IN_MODIFY);
    Ok(0)
}

/// truncate: sets the length of the file at a path.
pub fn sys_truncate(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    let to = u64::try_from(a[1] as i64).map_err(|_| EINVAL)?;
    let path = path_arg(w, t, a[0])?;
    let cwd = fs_of(w, t)?.cwd;
    let ino = look_node(w, cwd, &path, Follow::Yes)?;
    match w.files.node(ino)?.kind {
        Kind::File { .. } => truncate_node(w, ino, to)?,
        Kind::Folder(_) | Kind::FdDir(_) => return Err(EISDIR),
        _ => return Err(EINVAL),
    }
    watch::told(w, ino, watch::IN_MODIFY);
    Ok(0)
}

pub fn sys_dup(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    let id = open_of(w, t, a[0] as i32)?;
    hold(w, id);
    give_fd(w, t, id, false, 0)
}

pub fn sys_dup2(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    let (old, new) = (a[0] as i32, a[1] as i32);
    let id = open_of(w, t, old)?;
    if old == new {
        return Ok(new as i64);
    }
    put_fd(w, t, id, new, false)
}

/// dup3: dup2 with one flag, O_CLOEXEC. Two equal numbers are an error here.
pub fn sys_dup3(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    let (old, new, flags) = (a[0] as i32, a[1] as i32, a[2] as u32);
    if flags & !O_CLOEXEC != 0 || old == new {
        return Err(EINVAL);
    }
    let id = open_of(w, t, old)?;
    put_fd(w, t, id, new, flags != 0)
}

/// Gives an open file exactly this number; what had it before is closed.
fn put_fd(w: &mut World, t: Tid, id: OpenId, new: i32, cloexec: bool) -> Res {
    hold(w, id);
    match with_fds(w, t, |fds| fds.put(new, id, cloexec)) {
        Ok(Ok(before)) => {
            if let Some(before) = before {
                leave(w, w.pid_of(t), before);
            }
            Ok(new as i64)
        }
        Ok(Err(e)) | Err(e) => {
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
            if arg >= FDS_MOST as u64 {
                return Err(EINVAL);
            }
            hold(w, id);
            give_fd(w, t, id, what == F_DUPFD_CLOEXEC, arg as usize)
        }
        F_GETFD => Ok(with_fds(w, t, |fds| fds.cloexec(fd))?? as i64),
        F_SETFD => with_fds(w, t, |fds| {
            fds.set_cloexec(fd, arg as u32 & FD_CLOEXEC != 0)
        })?
        .map(|()| 0),
        F_GETFL => Ok(flags(w, id) as i64),
        F_SETFL => {
            if flags(w, id) & O_PATH != 0 {
                return Err(EBADF);
            }
            // Only these can change after the opening; the others are passed over, as on Linux.
            set_flags(
                w,
                id,
                O_APPEND | O_NONBLOCK | O_DIRECT | O_NOATIME,
                arg as u32,
            );
            Ok(0)
        }
        F_GETPIPE_SZ | F_SETPIPE_SZ => with_open(w, id, |open, w| open.control(w, what, arg))?,
        F_GETLK | F_SETLK | F_SETLKW | F_OFD_GETLK | F_OFD_SETLK | F_OFD_SETLKW => {
            locks::control(w, t, id, what, arg)
        }
        _ => {
            crate::calls::refused_code(w, "fcntl", what as u64);
            Err(EINVAL)
        }
    }
}

pub fn sys_ioctl(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    let (fd, what, arg) = (a[0] as i32, a[1] as u32, a[2]);
    let id = open_of(w, t, fd)?;
    if flags(w, id) & O_PATH != 0 {
        return Err(EBADF);
    }
    let space = w.space_of(t)?;
    match what {
        FIONBIO => {
            // FIONBIO works on everything (8.5): it is the O_NONBLOCK flag.
            let on: u32 = mem::read(w, space, arg)?;
            set_flags(w, id, O_NONBLOCK, if on != 0 { O_NONBLOCK } else { 0 });
            Ok(0)
        }
        FIOCLEX | FIONCLEX => {
            with_fds(w, t, |fds| fds.set_cloexec(fd, what == FIOCLEX))??;
            Ok(0)
        }
        _ => {
            let result = mem::with(w, space, |m, w| {
                with_open(w, id, |open, w| open.ioctl(w, what, arg, m))
            })??;
            if result == Err(ENOTTY) {
                // TCGETS, TIOCGWINSZ and TIOCGPGRP answer "not a terminal" on pipes
                // and files (8.5); so does every code that nothing here knows.
                crate::calls::refused_code(w, "ioctl", what as u64);
            }
            result
        }
    }
}

/// getdents64: the names in a folder, as records of Linux: the number of the
/// node (8 bytes), the place to go on from (8), the length of the record (2),
/// the kind (1), the name with a zero byte, filled up to a multiple of 8.
pub fn sys_getdents64(w: &mut World, t: Tid, a: &[u64; 6]) -> Res {
    let (to, room) = (a[1], (a[2] as usize).min(CHUNK));
    let id = open_of(w, t, a[0] as i32)?;
    if flags(w, id) & O_PATH != 0 {
        return Err(EBADF);
    }
    let ino = ino_of(w, id).ok_or(ENOTDIR)?;
    view(w).need_folder(ino)?;
    let start = with_open(w, id, |open, w| open.seek(w, 0, SEEK_CUR))??;
    let node = w.files.node(ino)?;
    if node.links == 0 {
        return Err(ENOENT); // the folder was removed: not even `.` and `..` are left
    }
    let mut out: Vec<u8> = Vec::new();
    let mut pos = start;
    let mut full = false;
    // Adds one record. False if it does not fit any more.
    let mut emit = |next: u64, name: &[u8], ino: u64, kind: u8| {
        let len = (19 + name.len() + 1).div_ceil(8) * 8;
        if out.len() + len > room {
            return false;
        }
        let at = out.len();
        out.resize(at + len, 0);
        out[at..at + 8].copy_from_slice(&ino.to_le_bytes());
        out[at + 8..at + 16].copy_from_slice(&next.to_le_bytes());
        out[at + 16..at + 18].copy_from_slice(&(len as u16).to_le_bytes());
        out[at + 18] = kind;
        out[at + 19..at + 19 + name.len()].copy_from_slice(name);
        true
    };
    for (place, name, to) in [(0, &b"."[..], ino), (1, &b".."[..], node.parent)] {
        if pos == place && !full {
            full = !emit(place + 1, name, to as u64, DT_DIR);
            pos += !full as u64;
        }
    }
    match &node.kind {
        Kind::Folder(names) if !full && pos >= 2 => {
            for (place, name, to, kind) in names.from(pos - 2) {
                if !emit(place + 3, name, to as u64, kind) {
                    full = true;
                    break;
                }
                pos = place + 3;
            }
        }
        Kind::FdDir(pid) if !full && pos >= 2 => {
            // One link for each file number of the process, worked out now.
            let numbers = w.procs.get(*pid).map(|p| p.fds.list()).unwrap_or_default();
            let first = pos - 2;
            for (fd, _) in numbers.into_iter().filter(|(fd, _)| *fd as u64 >= first) {
                let shown = (*pid as u64) << 16 | fd as u64;
                if !emit(fd as u64 + 3, &number(fd as u64), shown, DT_LNK) {
                    full = true;
                    break;
                }
                pos = fd as u64 + 3;
            }
        }
        _ => {}
    }
    if out.is_empty() && full {
        return Err(EINVAL); // the room is too small for one name
    }
    let space = w.space_of(t)?;
    mem::put(w, space, to, &out)?;
    with_open(w, id, |open, w| open.seek(w, pos as i64, SEEK_SET))??;
    watch::used(w, id, watch::IN_ACCESS);
    Ok(out.len() as i64)
}
