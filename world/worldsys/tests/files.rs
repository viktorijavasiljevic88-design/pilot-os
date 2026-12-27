//! files.rs on an ordinary computer: the tree, the seed, open files, file numbers.

use worldsys::files::{self, Fds, Fs, Kind, ROOT};
use worldsys::linux::*;
use worldsys::testing;
use worldsys::{Io, World};

fn find(w: &World, path: &str) -> Result<u32, i32> {
    w.files.walk(ROOT, path.as_bytes(), true)
}

fn open(w: &mut World, path: &str, flags: u32) -> Result<u32, i32> {
    files::open_path(w, &Fs::default(), ROOT, path.as_bytes(), flags, 0o644)
}

fn read_all(w: &mut World, path: &str) -> Vec<u8> {
    let ino = find(w, path).unwrap();
    files::read_all(w, ino).unwrap()
}

#[test]
fn the_tree_is_built_from_the_seed_and_its_files_lie_in_place() {
    let big = "0123456789".repeat(1000);
    let mut t = testing::world(
        2048,
        &[
            ("/etc/motd", "hello\n"),
            ("/etc/big", &big),
            ("/etc/link", "->motd"),
            ("/etc/empty", ""),
            ("/var/", ""),
        ],
    );
    let w = &mut t.w;
    assert_eq!(read_all(w, "/etc/motd"), b"hello\n");
    assert_eq!(read_all(w, "/etc/big"), big.as_bytes());
    assert_eq!(read_all(w, "/etc/link"), b"hello\n", "a link is followed");
    assert_eq!(read_all(w, "/etc/empty"), b"");
    let stat = w.files.stat(find(w, "/tmp").unwrap()).unwrap();
    assert_eq!(stat.mode, S_IFDIR | 0o1777);
    assert_eq!(
        w.files.stat(find(w, "/etc/motd").unwrap()).unwrap().mode,
        S_IFREG | 0o644
    );
    let link = w.files.walk(ROOT, b"/etc/link", false).unwrap();
    assert_eq!(w.files.stat(link).unwrap().mode & S_IFMT, S_IFLNK);
    // In place: the first page of the file is a page inside the seed, and the file is its only holder.
    let ino = find(w, "/etc/big").unwrap();
    let id = files::open_node(w, ino, O_RDONLY).unwrap();
    let page = files::page(w, id, 0).unwrap();
    let info = w.info();
    assert!((page as u64) * 4096 >= info.seed && (page as u64) * 4096 < info.seed + info.seed_len);
    assert_eq!(w.mem.pages.holders(page), 1);
    assert_eq!(
        files::page(w, id, 3),
        Err(ENXIO),
        "behind the end of the file"
    );
    files::release(w, id);
}

#[test]
fn paths_are_followed_like_on_linux() {
    let mut t = testing::world(
        2048,
        &[
            ("/a/", ""),
            ("/a/b/", ""),
            ("/a/b/file", "x"),
            ("/a/up", "->.."),
            ("/loop1", "->loop2"),
            ("/loop2", "->loop1"),
            ("/a/abs", "->/a/b"),
        ],
    );
    let w = &mut t.w;
    let file = find(w, "/a/b/file").unwrap();
    for same in [
        "/a/b/../b/./file",
        "//a///b/file",
        "/a/abs/file",
        "/a/up/a/b/file",
        "/../a/b/file",
    ] {
        assert_eq!(find(w, same), Ok(file), "{same}");
    }
    let b = find(w, "/a/b").unwrap();
    assert_eq!(w.files.walk(b, b"file", true), Ok(file), "from a folder");
    assert_eq!(w.files.walk(b, b"../b/file", true), Ok(file));
    assert_eq!(
        find(w, "/a/b/file/"),
        Err(ENOTDIR),
        "a file is not a folder"
    );
    assert_eq!(find(w, "/a/b/file/x"), Err(ENOTDIR));
    assert_eq!(find(w, "/a/nothing"), Err(ENOENT));
    assert_eq!(find(w, ""), Err(ENOENT));
    assert_eq!(find(w, "/loop1"), Err(ELOOP));
    assert_eq!(w.files.path_of(file), b"/a/b/file");
    assert_eq!(w.files.path_of(ROOT), b"/");
    assert_eq!(
        w.files.walk_parent(ROOT, b"/a/new"),
        Ok((find(w, "/a").unwrap(), &b"new"[..]))
    );
    assert_eq!(w.files.walk_parent(b, b"new/"), Ok((b, &b"new"[..])));
    assert_eq!(
        w.files.walk_parent(ROOT, b"/nothing/new").map(|p| p.0),
        Err(ENOENT)
    );
}

#[test]
fn files_are_written_read_and_cut() {
    let mut t = testing::world(2048, &[]);
    let w = &mut t.w;
    let free = w.mem.pages.free();
    let id = open(w, "/tmp/f", O_RDWR | O_CREAT).unwrap();
    assert_eq!(files::write(w, id, None, b"hello "), Io::Done(6));
    assert_eq!(files::write(w, id, None, b"world"), Io::Done(5));
    assert_eq!(read_all(w, "/tmp/f"), b"hello world");
    // A write far behind the end leaves a hole that reads as zeros and costs no page.
    assert_eq!(
        files::write(w, id, Some(3 * 4096 + 10), b"far"),
        Io::Done(3)
    );
    assert_eq!(w.mem.pages.free(), free - 2);
    let all = read_all(w, "/tmp/f");
    assert_eq!(all.len(), 3 * 4096 + 13);
    assert!(all[11..3 * 4096 + 10].iter().all(|&b| b == 0));
    let mut part = [0u8; 5];
    assert_eq!(files::read(w, id, Some(6), &mut part), Io::Done(5));
    assert_eq!(&part, b"world");
    assert_eq!(
        files::read(w, id, Some(1 << 30), &mut part),
        Io::Done(0),
        "behind the end"
    );
    // Cut it, and let it grow again: what was cut off reads as zeros.
    let ino = find(w, "/tmp/f").unwrap();
    files::truncate_node(w, ino, 3).unwrap();
    assert_eq!(w.mem.pages.free(), free - 1);
    assert_eq!(files::write(w, id, Some(8), b"!"), Io::Done(1));
    assert_eq!(read_all(w, "/tmp/f"), b"hel\0\0\0\0\0!");
    files::release(w, id);
    // O_APPEND writes at the end, O_TRUNC empties, O_EXCL refuses what exists.
    let id = open(w, "/tmp/f", O_WRONLY | O_APPEND).unwrap();
    assert_eq!(files::write(w, id, None, b"+"), Io::Done(1));
    assert_eq!(
        files::read(w, id, None, &mut part),
        Io::Fail(EBADF),
        "opened for writing only"
    );
    files::release(w, id);
    assert_eq!(read_all(w, "/tmp/f"), b"hel\0\0\0\0\0!+");
    assert_eq!(open(w, "/tmp/f", O_WRONLY | O_CREAT | O_EXCL), Err(EEXIST));
    let id = open(w, "/tmp/f", O_WRONLY | O_TRUNC).unwrap();
    files::release(w, id);
    assert_eq!(read_all(w, "/tmp/f"), b"");
    assert_eq!(w.mem.pages.free(), free);
    assert_eq!(open(w, "/tmp/missing", O_RDONLY), Err(ENOENT));
    assert_eq!(open(w, "/tmp", O_WRONLY), Err(EISDIR));
}

#[test]
fn a_removed_file_lives_until_it_is_closed() {
    let mut t = testing::world(2048, &[]);
    let w = &mut t.w;
    let free = w.mem.pages.free();
    let id = open(w, "/tmp/gone", O_RDWR | O_CREAT).unwrap();
    assert_eq!(files::write(w, id, None, &[7u8; 5000]), Io::Done(5000));
    let pid = t.start();
    t.poke(pid, 0x7000_0000, b"/tmp/gone\0");
    t.call(pid, nr("unlink"), [0x7000_0000, 0, 0, 0, 0, 0]);
    assert_eq!(t.result(pid), 0);
    let w = &mut t.w;
    assert_eq!(find(w, "/tmp/gone"), Err(ENOENT));
    let mut back = [0u8; 4];
    assert_eq!(
        files::read(w, id, Some(4998), &mut back),
        Io::Done(2),
        "the open file still has its bytes"
    );
    let before = w.mem.pages.free();
    files::release(w, id);
    assert_eq!(
        w.mem.pages.free(),
        before + 2,
        "the last close gives the pages back"
    );
    assert!(
        w.mem.pages.free() < free,
        "the process still holds its own pages"
    );
}

#[test]
fn file_numbers_are_shared_by_fork_and_closed_by_execve() {
    let mut t = testing::world(2048, &[]);
    let w = &mut t.w;
    let a = open(w, "/tmp/a", O_RDWR | O_CREAT).unwrap();
    let b = open(w, "/tmp/b", O_RDWR | O_CREAT).unwrap();
    let mut fds = Fds::new();
    assert_eq!(fds.add(a, false, 0), Ok(0));
    assert_eq!(fds.add(b, true, 0), Ok(1));
    files::hold(w, a);
    assert_eq!(
        fds.add(a, false, 10),
        Ok(10),
        "the lowest free number from 10 on"
    );
    assert_eq!(
        (fds.get(0), fds.get(1), fds.get(10), fds.get(2), fds.get(-1)),
        (Ok(a), Ok(b), Ok(a), Err(EBADF), Err(EBADF))
    );
    assert_eq!(files::open_count(w), 2);
    // fork: the same open files, so the position is shared.
    let mut child = fds.fork(w);
    assert_eq!(
        files::write(w, child.get(0).unwrap(), None, b"child"),
        Io::Done(5)
    );
    assert_eq!(
        files::write(w, fds.get(10).unwrap(), None, b"+parent"),
        Io::Done(7)
    );
    assert_eq!(read_all(w, "/tmp/a"), b"child+parent");
    // execve closes what was opened with O_CLOEXEC, and only in that process.
    child.close_on_exec(w, 5);
    assert_eq!((child.get(0), child.get(1)), (Ok(a), Err(EBADF)));
    assert_eq!(fds.get(1), Ok(b));
    child.close_all(w, 5);
    assert_eq!(files::open_count(w), 2);
    fds.close_all(w, 4);
    assert_eq!(files::open_count(w), 0);
}

#[test]
fn the_devices_of_8_6() {
    let mut t = testing::world(2048, &[]);
    let w = &mut t.w;
    let mut buffer = [9u8; 16];
    let null = open(w, "/dev/null", O_RDWR).unwrap();
    assert_eq!(files::read(w, null, None, &mut buffer), Io::Done(0));
    assert_eq!(files::write(w, null, None, b"anything"), Io::Done(8));
    let zero = open(w, "/dev/zero", O_RDONLY).unwrap();
    assert_eq!(files::read(w, zero, None, &mut buffer), Io::Done(16));
    assert_eq!(buffer, [0; 16]);
    let full = open(w, "/dev/full", O_WRONLY).unwrap();
    assert_eq!(files::write(w, full, None, b"x"), Io::Fail(ENOSPC));
    let random = open(w, "/dev/urandom", O_RDONLY).unwrap();
    assert_eq!(files::read(w, random, None, &mut buffer), Io::Done(16));
    assert!(buffer != [0; 16]);
    assert_eq!(
        open(w, "/dev/tty", O_RDWR),
        Err(ENXIO),
        "there is no terminal"
    );
    // /dev/world reads and writes any byte of the world by its offset (8.3).
    let world = open(w, "/dev/world", O_RDWR).unwrap();
    let mut magic = [0u8; 8];
    assert_eq!(files::read(w, world, Some(0), &mut magic), Io::Done(8));
    assert_eq!(&magic, b"PILOTWLD");
    let page = w.mem.pages.alloc().unwrap();
    assert_eq!(
        files::write(w, world, Some(page as u64 * 4096 + 5), b"root was here"),
        Io::Done(13)
    );
    assert_eq!(&w.mem.pages.bytes(page)[5..18], b"root was here");
    assert_eq!(
        files::read(w, world, Some(w.pages as u64 * 4096), &mut magic),
        Io::Done(0),
        "the end of the world"
    );
    assert_eq!(
        w.files.stat(find(w, "/dev/null").unwrap()).unwrap().mode & S_IFMT,
        S_IFCHR
    );
    for id in [null, zero, full, random, world] {
        files::release(w, id);
    }
}

#[test]
fn proc_shows_the_processes() {
    let mut t = testing::world(2048, &[]);
    let pid = t.start();
    let w = &mut t.w;
    let folder = format!("/proc/{pid}");
    assert!(matches!(
        w.files.node(find(w, &folder).unwrap()).unwrap().kind,
        Kind::Folder(_)
    ));
    // /proc/self is the process whose call runs; calls.rs says who that is.
    w.files.caller = pid;
    assert_eq!(find(w, "/proc/self"), find(w, &folder));
    assert_eq!(find(w, "/proc/self/exe"), find(w, "/bin/sh"));
    let status = String::from_utf8(read_text(w, &format!("{folder}/status"))).unwrap();
    assert!(
        status.contains("Name:\tsh\n")
            && status.contains(&format!("Pid:\t{pid}\n"))
            && status.contains("PPid:\t1\n"),
        "{status}"
    );
    assert_eq!(read_text(w, &format!("{folder}/cmdline")), b"/bin/sh\0");
    let maps = String::from_utf8(read_text(w, &format!("{folder}/maps"))).unwrap();
    // As Linux writes it: the range, the rights, the place in the file, the
    // device, the node, and the name at column 73.
    let sh = w.files.walk(ROOT, b"/bin/sh", true).unwrap();
    let line = format!("00400000-00401000 r-xp 00000000 00:10 {sh} ");
    assert!(maps.contains(&format!("{line:<73}/bin/sh\n")), "{maps}");
    assert!(maps.contains("[stack]\n"), "{maps}");
    let meminfo = String::from_utf8(read_text(w, "/proc/meminfo")).unwrap();
    assert!(
        meminfo.contains(&format!(
            "MemTotal:           8192 kB\nMemFree:        {:8} kB\n",
            w.mem.pages.free() * 4
        )),
        "{meminfo}"
    );
    // A call that is not known is counted in /proc/pilot/refused.
    t.call(pid, 999, [0; 6]);
    assert_eq!(t.result(pid), -(ENOSYS as i64));
    assert_eq!(read_text(&mut t.w, "/proc/pilot/refused"), b"999 1 ?\n");
    // When the process is gone, so is its folder.
    t.call(pid, nr("exit_group"), [0; 6]);
    assert_eq!(find(&t.w, &folder), Err(ENOENT));
}

fn read_text(w: &mut World, path: &str) -> Vec<u8> {
    let id = open(w, path, O_RDONLY).unwrap();
    let mut text = vec![0u8; 4096];
    let Io::Done(n) = files::read(w, id, None, &mut text) else {
        panic!("cannot read {path}")
    };
    files::release(w, id);
    text.truncate(n);
    text
}
