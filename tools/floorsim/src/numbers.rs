//! How much one save, one put-back and one start cost, and how much heap the
//! library needs, on the disk of the npm image when it is nearly full: 8 GB
//! with a record of 1 GB, one world of 1 GB and one of 64 MB (15.2).
//!
//! The time of the fake disk and the fake memory is measured apart, so the
//! numbers are those of the library alone. Most of it is SHA-256.

use crate::dice::Dice;
use crate::disk::Block;
use crate::memory::{Memory, number_of, page};
use abi::rec;
use histfmt::{Disk, Fail, History, Pages, Put};
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::time::{Duration, Instant};

const MB: u64 = 256; // blocks
const DISK: u64 = 8192 * MB;
const RECORD: u64 = 1024 * MB;
const WORLDS: [u32; 2] = [262_144, 16_384];

thread_local! {
    /// True while the library runs, so that only its memory is counted.
    static INSIDE: Cell<bool> = const { Cell::new(false) };
    static HEAP: Cell<(usize, usize)> = const { Cell::new((0, 0)) }; // now, most
    static OUTSIDE: Cell<Duration> = const { Cell::new(Duration::ZERO) };
}

/// Counts the heap of the library.
pub struct Counting;

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if INSIDE.get() {
            let (now, most) = HEAP.get();
            let now = now + layout.size();
            HEAP.set((now, most.max(now)));
        }
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, at: *mut u8, layout: Layout) {
        if INSIDE.get() {
            let (now, most) = HEAP.get();
            HEAP.set((now.saturating_sub(layout.size()), most));
        }
        unsafe { System.dealloc(at, layout) }
    }
}

/// Work of the fake disk or the fake memory, in the middle of a call.
fn outside<T>(work: impl FnOnce() -> T) -> T {
    let was = INSIDE.replace(false);
    let begin = Instant::now();
    let value = work();
    OUTSIDE.set(OUTSIDE.get() + begin.elapsed());
    INSIDE.set(was);
    value
}

/// A big disk that costs little: a page of a fake world is one number.
#[derive(Default)]
struct Big {
    numbers: HashMap<u64, u64>,
    others: HashMap<u64, Box<Block>>,
    reads: u64,
    writes: u64,
    flushes: u64,
}

#[derive(Clone, Default)]
struct Handle(Rc<RefCell<Big>>);

impl Disk for Handle {
    fn blocks(&self) -> u64 {
        DISK - 66 * MB
    }

    fn read(&mut self, block: u64, to: &mut Block) -> Result<(), Fail> {
        outside(|| {
            let mut big = self.0.borrow_mut();
            big.reads += 1;
            match (big.numbers.get(&block), big.others.get(&block)) {
                (Some(number), _) => *to = page(*number),
                (_, Some(bytes)) => *to = **bytes,
                _ => to.fill(0),
            }
        });
        Ok(())
    }

    fn write(&mut self, block: u64, from: &Block) -> Result<(), Fail> {
        outside(|| {
            let mut big = self.0.borrow_mut();
            big.writes += 1;
            match number_of(from) {
                Some((number, None)) => {
                    big.others.remove(&block);
                    big.numbers.insert(block, number);
                }
                _ => {
                    big.numbers.remove(&block);
                    big.others.insert(block, Box::new(*from));
                }
            }
        });
        Ok(())
    }

    fn flush(&mut self) -> Result<(), Fail> {
        self.0.borrow_mut().flushes += 1;
        Ok(())
    }
}

struct Outside(Memory);

impl Pages for Outside {
    fn count(&self) -> u32 {
        self.0.count()
    }
    fn read(&self, page: u32, to: &mut Block) {
        outside(|| self.0.read(page, to));
    }
    fn write(&mut self, page: u32, from: &Block) {
        outside(|| self.0.write(page, from));
    }
}

/// Runs one call of the library and prints what it cost.
fn cost<T>(disk: &Handle, what: &str, call: impl FnOnce() -> Result<T, Fail>) -> T {
    let before = {
        let big = disk.0.borrow();
        (big.reads, big.writes, big.flushes)
    };
    OUTSIDE.set(Duration::ZERO);
    HEAP.set((HEAP.get().0, HEAP.get().0));
    let begin = Instant::now();
    INSIDE.set(true);
    let answer = call();
    INSIDE.set(false);
    let time = begin.elapsed().saturating_sub(OUTSIDE.get());
    if !what.is_empty() {
        let big = disk.0.borrow();
        let (reads, writes) = (big.reads - before.0, big.writes - before.1);
        let (ms, flushes) = (time.as_secs_f64() * 1e3, big.flushes - before.2);
        let heap = HEAP.get().1 as f64 / 1e6;
        println!(
            "{what:<46}{ms:>9.2} ms {reads:>8} read {writes:>6} written {flushes} flushes {heap:>6.1} MB heap"
        );
    }
    answer.unwrap_or_else(|fail| panic!("{what}: {fail:?}"))
}

struct Pc {
    disk: Handle,
    history: History<Handle>,
    memory: Vec<Outside>,
    dice: Dice,
    now: u64,
}

impl Pc {
    fn save(&mut self, w: usize, why: u8, what: &str) -> u32 {
        self.now += 20_000_000_000;
        let dirty = self.memory[w].0.take();
        let step = Put::new()
            .u32(1)
            .u8(w as u8)
            .u8(1)
            .str(&[b'x'; 200])
            .u32(0)
            .u64(9)
            .done();
        let with = if why == 1 {
            vec![(rec::STEP, step)]
        } else {
            vec![]
        };
        let (history, memory, now) = (&mut self.history, &self.memory[w], self.now);
        let regs = [7; 672];
        let call = || history.save(now, w as u8, why, 1, &regs, &dirty, memory, &with, b"");
        cost(&self.disk, what, call).moment
    }

    /// The world writes `n` pages, in pieces of `piece` side by side.
    fn run(&mut self, w: usize, n: u32, piece: u32) {
        let pages = WORLDS[w];
        for _ in 0..n / piece {
            let first = self.dice.below((pages - piece) as usize) as u32;
            for page in first..first + piece {
                self.memory[w].0.store(page, self.dice.next() | 1);
            }
        }
    }
}

pub fn print() {
    let mut dice = Dice::new(1);
    let disk = Handle::default();
    let format = || History::format(disk.clone(), [1; 16], [2; 32], RECORD);
    let mut history = cost(&disk, "", format);
    let mut recs = vec![(
        rec::FORMAT,
        Put::new().raw(&[1; 16]).str(b"floorsim").done(),
    )];
    for (world, pages) in (0u8..).zip(WORLDS) {
        recs.push((
            rec::WORLD,
            Put::new().u8(world).u32(pages).u8(3).str(b"w").done(),
        ));
    }
    cost(&disk, "", || history.log(1, 255, &recs));
    let memory = WORLDS.map(|pages| Outside(Memory::new(pages))).into();
    let now = 1_800_000_000_000_000_000 + dice.next() % 1_000_000;
    let disk2 = disk.clone();
    let mut pc = Pc {
        disk: disk2,
        history,
        memory,
        dice,
        now,
    };

    println!("SHA-256 of 256 MB in memory: {:.0} MB/s", speed());
    pc.run(0, 100_000, 100);
    pc.save(0, 0, "moment 0, about 85,000 pages of 1 GB");
    pc.run(1, 8_000, 100);
    pc.save(1, 0, "moment 0, about 6,500 pages of 64 MB");
    pc.run(0, 3, 1);
    pc.save(0, 1, "a small step: 3 pages");
    pc.run(0, 4_000, 4_000);
    pc.save(0, 1, "4,000 pages side by side");
    pc.run(0, 4_000, 1);
    pc.save(0, 1, "4,000 pages all over the world");
    pc.run(0, 4_000, 16);
    pc.save(0, 1, "4,000 pages in pieces of 16");

    // Now many days, until the shares and the record are full.
    for i in 0..700 {
        let w = (i % 4 == 3) as usize;
        pc.run(w, 4_000, 16);
        pc.save(w, 1 + (i % 2) as u8, "");
        cost(&disk, "", || pc.history.thin(pc.now, w as u8));
    }
    let long = vec![(rec::READ, vec![5; 60_000])];
    while pc.history.full()[..2] != [99, 99] {
        for w in 0..2u8 {
            if pc.history.full()[w as usize] < 99 {
                cost(&disk, "", || pc.history.log(pc.now, w, &long));
            }
        }
    }
    let there = pc.history.moments(0);
    println!(
        "then 700 more saves of 4,000 pages: {} and {} moments are kept, the record is full to 99%",
        there.len(),
        pc.history.moments(1).len()
    );

    pc.run(0, 3, 1);
    pc.save(0, 1, "a small step: 3 pages");
    cost(&disk, "thin", || pc.history.thin(pc.now, 0));
    pc.run(0, 60_000, 16);
    pc.save(0, 1, "60,000 pages; perhaps room must be made");
    let last = pc.history.moments(0);
    let (one, first) = (last[last.len() - 2].moment, last[0].moment);
    for (to, what) in [
        (one, "back by one moment (60,000 pages)"),
        (first, "back to the first moment"),
    ] {
        let (history, memory) = (&mut pc.history, &mut pc.memory[0]);
        cost(&disk, what, || {
            history.back(pc.now, 0, to, rec::KEPT_NOTHING, 2, b"", memory)
        });
    }

    drop(pc.history);
    HEAP.set((0, 0));
    let (mut history, _) = cost(&disk, "a start: open", || History::open(disk.clone()));
    for (w, pages) in (0u8..).zip(WORLDS) {
        let mut memory = Outside(Memory::new(pages));
        let what = format!("a start: load world {w}");
        cost(&disk, &what, || history.load(pc.now, w, &mut memory));
    }
    let count = RefCell::new(0u64);
    let mut each = |_: &histfmt::Rec| {
        *count.borrow_mut() += 1;
        true
    };
    cost(&disk, "a start: replay the whole record", || {
        history.replay(1, &mut each)
    });
    println!("{} records", count.borrow());
}

fn speed() -> f64 {
    use sha2::Digest;
    let bytes = vec![7u8; 1 << 20];
    let begin = Instant::now();
    let mut all = sha2::Sha256::new();
    (0..256).for_each(|_| all.update(&bytes));
    let sum = all.finalize();
    assert_ne!(sum[..4], [0; 4]);
    256.0 / begin.elapsed().as_secs_f64()
}
