//! worldhost and worldsys are two programs that never share code. These
//! tests check that they still agree: on the first moment and its seed, on
//! the messages of the wire, and on where the world kernel's log lies.

use std::path::Path;
use worldhost::first::{self, Entry, Kind};
use worldhost::{door, host, msg, tree, wire};
use worldsys::kernel::Fake;
use worldsys::{World, files};

/// World memory for a test: zeroed, at an address that fits a page.
struct Memory {
    at: *mut u8,
    layout: std::alloc::Layout,
}

impl Memory {
    fn new(pages: u32) -> Memory {
        let layout = std::alloc::Layout::from_size_align(pages as usize * 4096, 4096).unwrap();
        // SAFETY: a fresh zeroed buffer, freed in `drop`.
        Memory {
            at: unsafe { std::alloc::alloc_zeroed(layout) },
            layout,
        }
    }

    fn bytes(&mut self) -> &mut [u8] {
        // SAFETY: the buffer of `new`.
        unsafe { std::slice::from_raw_parts_mut(self.at, self.layout.size()) }
    }
}

impl Drop for Memory {
    fn drop(&mut self) {
        // SAFETY: made in `new` with this layout.
        unsafe { std::alloc::dealloc(self.at, self.layout) };
    }
}

/// Lays out a first moment with worldhost and starts the world kernel's library on it.
fn world_from(pages: u32, entries: &[Entry], memory: &mut Memory) -> World {
    let elf = first::test_elf(
        &[0x90; 64],
        0,
        &[("uname_major", abi::WBASE + 0x10_0010, 11)],
    );
    first::first_moment(
        pages,
        abi::W_WORLD,
        b"world 0",
        &elf,
        entries,
        memory.bytes(),
    )
    .unwrap();
    let kernel = Box::new(Fake::new(memory.at, pages));
    World::new(kernel, memory.at)
        .expect("the world kernel accepts the first moment that worldhost made")
}

fn read(w: &mut World, path: &str) -> Vec<u8> {
    let ino = w
        .files
        .walk(files::ROOT, path.as_bytes(), true)
        .unwrap_or_else(|e| panic!("{path}: error {e}"));
    files::read_all(w, ino).unwrap()
}

#[test]
fn the_world_kernel_reads_the_seed_that_worldhost_wrote() {
    let entry = |path: &str, mode: u16, kind: Kind| Entry {
        path: path.as_bytes().to_vec(),
        mode,
        kind,
    };
    let big: Vec<u8> = (0..20_000u32).map(|i| (i * 7 % 256) as u8).collect();
    let entries = [
        entry("/bin", 0o755, Kind::Folder),
        entry("/bin/tool", 0o755, Kind::File(big.clone())),
        entry("/bin/sh", 0o777, Kind::Link(b"/bin/tool".to_vec())),
        entry("/etc", 0o755, Kind::Folder),
        entry("/etc/empty", 0o600, Kind::File(Vec::new())),
        entry("/tmp", 0o1777, Kind::Folder),
    ];
    let mut memory = Memory::new(2048);
    let mut w = world_from(2048, &entries, &mut memory);
    assert_eq!(read(&mut w, "/bin/tool"), big);
    assert_eq!(read(&mut w, "/bin/sh"), big, "through the link");
    assert_eq!(read(&mut w, "/etc/empty"), b"");
    assert_eq!(
        read(&mut w, "/boot/world.map"),
        b"1048592 11 uname_major\n",
        "the map that the first moment adds"
    );
    let mode = |w: &World, path: &str| {
        w.files
            .stat(w.files.walk(files::ROOT, path.as_bytes(), false).unwrap())
            .unwrap()
            .mode
    };
    assert_eq!(mode(&w, "/tmp"), 0o040000 | 0o1777);
    assert_eq!(mode(&w, "/bin/tool"), 0o100000 | 0o755);
    assert_eq!(mode(&w, "/etc/empty"), 0o100000 | 0o600);
    assert_eq!(mode(&w, "/bin/sh") & 0o170000, 0o120000);
    // The world kernel added what a seed cannot hold.
    assert_eq!(mode(&w, "/dev/null") & 0o170000, 0o020000);
    assert_eq!(mode(&w, "/proc/meminfo") & 0o170000, 0o100000);
}

#[test]
fn the_real_seed_folder_becomes_the_tree_of_a_world() {
    let seed = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../seed/busybox");
    if !seed.join("bin/busybox").is_file() {
        eprintln!("seed/busybox is not fetched (python3 seed/fetch.py): not tested");
        return;
    }
    let entries = tree::read_folder(&seed).unwrap();
    let mut memory = Memory::new(16_384);
    let mut w = world_from(16_384, &entries, &mut memory);
    let program = std::fs::read(seed.join("bin/busybox")).unwrap();
    assert_eq!(read(&mut w, "/bin/sh").len(), program.len());
    assert!(
        read(&mut w, "/usr/bin/awk") == program,
        "every applet is a link to the one program"
    );
    assert_eq!(
        read(&mut w, "/root/shell-test.sh"),
        std::fs::read(seed.join("root/shell-test.sh")).unwrap()
    );
    assert_eq!(
        read(&mut w, "/etc/passwd"),
        b"root:x:0:0:root:/root:/bin/sh\n"
    );
    // In place: the pages of the program are pages of the seed, not copies.
    let (seed_at, seed_len) = (w.info().seed, w.info().seed_len);
    let (seed_from, seed_to) = (seed_at / 4096, (seed_at + seed_len) / 4096);
    let ino = w.files.walk(files::ROOT, b"/bin/busybox", true).unwrap();
    let open = files::open_node(&mut w, ino, 0).unwrap();
    for n in [0, 1, 100, 500] {
        let page = files::page(&mut w, open, n).unwrap() as u64;
        assert!(
            seed_from <= page && page < seed_to,
            "page {n} of the program lies at world page {page}"
        );
    }
    // Everything behind the heap is free, minus what the tree itself took: nothing was copied.
    files::release(&mut w, open);
    // `free` leaves out the pages that the world kernel keeps for its own last steps.
    let plan = worldsys::layout(16_384, seed_at, seed_len).unwrap();
    assert_eq!(
        w.mem.pages.free(),
        16_384 - plan.free_page - worldsys::mem::KEPT_BACK
    );
}

#[test]
fn both_sides_build_and_read_the_same_messages() {
    use abi::kinds::{tool, world as kind};
    // HELLO as the world kernel builds it, read by worldhost's door.
    let hello = worldsys::msg::Put::new(kind::HELLO, 5)
        .u16(2)
        .u32(7)
        .u32(9)
        .done();
    let (mut to_door, mut to_world, mut news) =
        (wire::Queue::new(), wire::Queue::new(), Vec::new());
    let step = door::Step::Run {
        cmd: b"echo hi".to_vec(),
        dir: b"/tmp".to_vec(),
        seconds: 30,
    };
    let mut the_door = door::Door::new(vec![step]);
    to_door.send(&hello);
    the_door.poll(&mut to_door, &mut to_world, &mut news);
    assert!(matches!(&news[0], door::News::Hello(steps) if steps == &[7, 9]));
    // PLACES and CALL as the door builds them, read with the world kernel's reader.
    let places = to_world.recv().unwrap();
    let (what, id, mut get) = worldsys::msg::Get::open(&places).unwrap();
    assert_eq!(
        (what, id, get.u16(), get.end()),
        (kind::PLACES, 5, Some(0), Some(()))
    );
    let call = to_world.recv().unwrap();
    let (what, call_id, mut get) = worldsys::msg::Get::open(&call).unwrap();
    assert_eq!(
        (what, get.u8(), get.u32()),
        (kind::CALL, Some(tool::RUN), Some(1))
    );
    assert_eq!(
        (get.str(100), get.str(100), get.u32(), get.end()),
        (
            Some(&b"echo hi"[..]),
            Some(&b"/tmp"[..]),
            Some(30),
            Some(())
        )
    );
    // DONE as the world kernel builds it, read by the door.
    let done = worldsys::msg::Put::new(kind::DONE, call_id)
        .u8(1)
        .u32(-3i32 as u32)
        .u32(0)
        .u64(2)
        .str(b"hi")
        .done();
    news.clear();
    to_door.send(&done);
    the_door.poll(&mut to_door, &mut to_world, &mut news);
    let door::News::Done(d) = &news[0] else {
        panic!("{news:?}")
    };
    assert_eq!(
        (d.ok, d.exit, d.job, d.len, d.text.as_slice()),
        (1, -3, 0, 2, &b"hi"[..])
    );
    // And the same bytes from both builders.
    assert_eq!(
        msg::Put::new(1, 2).u8(3).u64(4).str(b"x").done(),
        worldsys::msg::Put::new(1, 2).u8(3).u64(4).str(b"x").done()
    );
}

#[test]
fn both_sides_know_the_same_place_for_the_log() {
    assert_eq!(host::LOG_AT as usize, worldsys::log::LOG_AT);
    assert_eq!(host::LOG_MAGIC, worldsys::log::LOG_MAGIC);
    assert_eq!(host::LOG_HEAD as usize, worldsys::log::LOG_HEAD);
    assert_eq!(host::LOG_BYTES as usize, worldsys::log::LOG_BYTES);
    // The log ends before page 17, inside the pages that 8.1 leaves zero.
    const { assert!(host::LOG_AT + host::LOG_HEAD + host::LOG_BYTES == 17 * 4096) };
}
