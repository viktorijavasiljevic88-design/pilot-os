//! worldsys, the world kernel (contract, sections 8 and 14.3).
//!
//! An ordinary ring-3 program inside a world. It answers the Linux calls of
//! unchanged Linux programs. It belongs to root, and it is saved and put back
//! together with everything else in the world.
//!
//! # The files, and who owns them
//!
//! | File        | What                                                    | Owner |
//! |-------------|---------------------------------------------------------|-------|
//! | `mem.rs`    | world pages; the memory of a process; page faults; fork | A     |
//! | `exec.rs`   | ELF files, `#!`, start values of a program              | A     |
//! | `files.rs`  | the file tree, the seed, open files, file numbers       | B     |
//! | `pipes.rs`  | pipes, pairs of sockets, eventfd, epoll, poll           | B     |
//! | `core.rs`   | main loop, threads, signals, the world's clock          | C     |
//! | `proc.rs`   | processes, wait, futex                                  | C     |
//! | `hand.rs`   | the agent's tools run, job, read, write (8.8)           | C     |
//! | `http.rs`   | the network seen from inside (8.7), the socket calls    | C     |
//! | `local.rs`  | connections between programs of the same world (8.7)    | C     |
//! | `calls.rs`  | the table from call number to function (8.4)            | C     |
//!
//! Shared by all, and changed only by adding: this file, `linux.rs`,
//! `kernel.rs`, `msg.rs`, `log.rs`, `bare.rs`, `testing.rs`.
//!
//! # The rules that hold the files together
//!
//! 1. **One root.** All state of the world kernel hangs on one `World`. There
//!    is no other global state (the heap and the log are the two exceptions,
//!    and both lie in world memory too). Every function that crosses a file
//!    border takes `w: &mut World` first.
//! 2. **Names, not references.** Across files a thing is named by a small
//!    number: a thread by its `Tid`, a process by its `Pid`, the memory of a
//!    process by its `Space`, an open file by its `OpenId`, a file in the tree
//!    by its `Ino`. Nobody keeps a reference into another file's tables
//!    across a call that takes `w`.
//! 3. **One shape for every Linux call:** `fn(&mut World, Tid, &[u64; 6]) -> Res`.
//!    `Ok(v)` goes into rax. `Err(e)` with a Linux error number becomes `-e`.
//!    `Err(WAIT)` is the restart rule of 8.2: the call changed nothing, the
//!    thread sleeps, and the call runs again when something has changed.
//!    `Err(GONE)` means that there is nothing to write back (the thread has
//!    ended, or its registers were replaced).
//! 4. **Who changes something says so.** Waiting calls run again when
//!    something may have changed. The loop takes care of the usual case
//!    itself: after every Linux call that did not wait, all waiting calls run
//!    again before another thread gets its turn. A change that is not the
//!    end of a Linux call (a message from the door, a time that has come, a
//!    process that the world kernel ends) must be told: `core::changed(w)`.
//! 5. **The kernel's side is a cache.** What MAP put into a space can be gone
//!    at any time (a put-back empties all spaces). Only `mem.rs` calls MAP,
//!    UNMAP and CLEAR, and it can always build a space again from its own books.
//!
//! The three interfaces of contract 14.3 are `kernel::Kernel`, `mem::Memory`
//! and `files::Open`.
//!
//! Every function of `Memory` and `Open` takes the root right after `self`:
//! `w: &mut World` (14.3). Without it they could not reach the kernel, the
//! pages or the tree, except through hidden global state.
#![no_std]

extern crate alloc;
#[cfg(not(target_os = "none"))]
extern crate std;

#[cfg(target_os = "none")]
pub mod bare;
pub mod calls;
pub mod core;
pub mod dgram;
pub mod exec;
pub mod files;
pub mod hand;
pub mod http;
pub mod kernel;
pub mod linux;
pub mod local;
pub mod log;
pub mod mem;
pub mod msg;
pub mod pipes;
pub mod proc;
#[cfg(not(target_os = "none"))]
pub mod testing;

use alloc::boxed::Box;

/// Names Linux calls that are not written yet. Each becomes a function with
/// the shape of rule 3 that answers "not supported" (-38). calls.rs counts
/// every such answer, so /proc/pilot/refused shows what programs miss.
#[macro_export]
macro_rules! not_yet {
    ($($name:ident),* $(,)?) => {
        $(
            pub fn $name(_w: &mut $crate::World, _t: $crate::Tid, _a: &[u64; 6]) -> $crate::Res {
                Err($crate::linux::ENOSYS)
            }
        )*
    };
}

/// A Linux error number, for example 2 for "no such file" (contract, 14.3).
pub type Errno = i32;

/// What reading or writing behind a file number gives (contract, 14.3).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Io {
    Done(usize),
    /// The thread sleeps and the call runs again later.
    Wait,
    Fail(Errno),
}

/// The result of a Linux call. See rule 3 above.
pub type Res = Result<i64, Errno>;

/// Not a Linux error: the call has to wait. It changed nothing and runs again later (8.2).
pub const WAIT: Errno = 1000;
/// Not a Linux error: there is nothing to write into rax.
pub const GONE: Errno = 1001;

impl Io {
    /// The same as a result of a Linux call.
    pub fn res(self) -> Res {
        match self {
            Io::Done(n) => Ok(n as i64),
            Io::Wait => Err(WAIT),
            Io::Fail(e) => Err(e),
        }
    }
}

/// Which table of each kind a thread uses (contract, 14.3).
///
/// Every thread has one. A new thread or process copies the handles of its
/// maker. Version 1 makes table 0 of each kind at start, and every thread
/// uses it. Process numbers, the root of the file tree, user numbers,
/// addresses, the host name and System V objects are to be reached only
/// through it.
///
/// Thin: the handles exist and are copied, but there is only table 0 of each
/// kind, and the code still reaches `w.procs`, the tree and the host name
/// directly. Whoever adds a second table of a kind must first lead every
/// access of that kind through the handle.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Tables {
    pub pids: u32,
    pub pids_for_children: u32,
    pub mounts: u32,
    pub users: u32,
    pub net: u32,
    pub uts: u32,
    pub ipc: u32,
}

/// A Linux thread, by the number that `gettid` gives. The first thread of a process has its pid.
pub type Tid = u32;
/// A Linux process, by the number that `getpid` gives.
pub type Pid = u32;
/// The memory of a process, by the number of its space in the kernel (0 to 255).
pub type Space = u32;
/// An open file: what one or more file numbers point to.
pub type OpenId = u32;
/// A file, folder, link or device in the tree.
pub type Ino = u32;

/// How the world kernel divides the pages behind the seed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Layout {
    /// The world kernel's own heap: first page and number of pages.
    pub heap_page: u32,
    pub heap_pages: u32,
    /// The first page that the page allocator gives out. It owns all pages from here to the end.
    pub free_page: u32,
}

/// The layout for a world of `pages` pages whose seed is `seed_len` bytes
/// from byte `seed` on. `None` if the world is too small to work in.
///
/// The heap gets one eighth of the world, at least 2 MB and at most 128 MB.
pub fn layout(pages: u32, seed: u64, seed_len: u64) -> Option<Layout> {
    let heap_page = u32::try_from(seed.checked_add(seed_len)?.div_ceil(4096)).ok()?;
    let heap_pages = (pages / 8).clamp(512, 32_768);
    let free_page = heap_page.checked_add(heap_pages)?;
    // At least 1 MB must be left for programs.
    (free_page.checked_add(256)? <= pages).then_some(Layout {
        heap_page,
        heap_pages,
        free_page,
    })
}

/// The root: everything the world kernel knows. One per world.
pub struct World {
    /// The nine kernel calls.
    pub k: Box<dyn kernel::Kernel>,
    /// Where world page 0 lies: `abi::WBASE` inside a world, a buffer in tests.
    pub base: *mut u8,
    /// The size of the world in pages.
    pub pages: u32,
    /// mem.rs: the world's pages, and the memory of every process.
    pub mem: mem::Mems,
    /// files.rs: the tree and the open files.
    pub files: files::Files,
    /// pipes.rs: pipes, eventfd, epoll.
    pub pipes: pipes::Pipes,
    /// proc.rs: the processes.
    pub procs: proc::Procs,
    /// core.rs: the threads, the clock, the main loop.
    pub core: core::Core,
    /// hand.rs: the steps of the agent.
    pub hand: hand::Hand,
    /// http.rs: connections to places.
    pub http: http::Http,
    /// local.rs: the addresses that sockets of this world have, and who listens there.
    pub local: local::Local,
    /// dgram.rs: the datagram sockets, with the messages that wait in them.
    pub posts: dgram::Posts,
    /// calls.rs: the counters of refused calls.
    pub calls: calls::Calls,
}

impl World {
    /// Builds the world kernel's state for the world whose memory starts at
    /// `base`: reads `WorldInfo`, takes the pages behind the heap, and builds
    /// the file tree from the seed. Fails with a text if the world is not usable.
    pub fn new(k: Box<dyn kernel::Kernel>, base: *mut u8) -> Result<World, &'static str> {
        // SAFETY: page 0 of a world starts with its WorldInfo (8.1).
        let info = unsafe { &*(base as *const abi::WorldInfo) };
        if info.magic != abi::WORLD_MAGIC || info.abi != abi::ABI {
            return Err("this is not a world of this version");
        }
        let plan = layout(info.pages, info.seed, info.seed_len).ok_or("the world is too small")?;
        let mut w = World {
            k,
            base,
            pages: info.pages,
            mem: mem::Mems::new(base, info.pages, plan.free_page),
            files: files::Files::new(),
            pipes: pipes::Pipes::new(),
            procs: proc::Procs::new(),
            core: core::Core::new(),
            hand: hand::Hand::new(),
            http: http::Http::new(),
            local: local::Local::new(),
            posts: dgram::Posts::new(),
            calls: calls::Calls::new(),
        };
        files::load_seed(&mut w)?;
        Ok(w)
    }

    /// `WorldInfo` at the start of world page 0. History writes `epoch` and
    /// `moment` anew at every put-back, so read them each time.
    pub fn info(&self) -> &abi::WorldInfo {
        // SAFETY: checked in `new`; the page stays where it is.
        unsafe { &*(self.base as *const abi::WorldInfo) }
    }

    /// The process that a thread belongs to. 0 if there is no such thread.
    pub fn pid_of(&self, t: Tid) -> Pid {
        self.core.thread(t).map_or(0, |thread| thread.pid)
    }

    /// The memory that a thread runs in.
    pub fn space_of(&self, t: Tid) -> Result<Space, Errno> {
        self.procs
            .get(self.pid_of(t))
            .map(|p| p.space)
            .ok_or(linux::ESRCH)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_layout_of_a_64_mb_world() {
        // The seed of BusyBox ends near page 870.
        let l = layout(16_384, 330 * 4096, 540 * 4096).unwrap();
        assert_eq!(
            l,
            Layout {
                heap_page: 870,
                heap_pages: 2048,
                free_page: 2918
            }
        );
        // A seed that does not end at a page boundary.
        assert_eq!(layout(16_384, 4096, 10).unwrap().heap_page, 2);
    }

    #[test]
    fn the_heap_is_never_tiny_and_never_huge() {
        assert_eq!(layout(2048, 0, 4096).unwrap().heap_pages, 512);
        assert_eq!(layout(1 << 20, 0, 4096).unwrap().heap_pages, 32_768);
    }

    #[test]
    fn a_world_without_room_is_refused() {
        assert_eq!(layout(600, 0, 4096), None);
        assert_eq!(layout(16_384, 16_000 * 4096, 4096), None);
        assert_eq!(layout(16_384, u64::MAX, 4096), None);
    }
}
