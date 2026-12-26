//! `history::keep` against a plain model that copies the whole world for each
//! moment. A world of 200 pages takes many random steps: pages are written,
//! moments are kept, and it goes back to any of them.

use history::keep::{Keep, Limits, PAGE, Page};
use std::collections::BTreeMap;

/// Small, fast, and the same numbers for the same seed (xorshift64*).
struct Random(u64);

impl Random {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() >> 8) as usize % n
    }
}

const PAGES: usize = 200;

/// A first moment: half of the pages have something in them.
fn first() -> &'static [u8] {
    let mut bytes = vec![0u8; PAGES / 2 * PAGE];
    for (page, bytes) in bytes.chunks_mut(PAGE).enumerate() {
        bytes.fill(page as u8 + 1);
    }
    Box::leak(bytes.into_boxed_slice())
}

fn world_of(first: &[u8]) -> Vec<Page> {
    let mut world = vec![[0u8; PAGE]; PAGES];
    for (page, bytes) in first.chunks(PAGE).enumerate() {
        world[page].copy_from_slice(bytes);
    }
    world
}

/// Writes a page and gives the bitmap of TAKE for it.
fn write(world: &mut [Page], page: usize, value: u8) -> Vec<u64> {
    world[page].fill(value);
    let mut marks = vec![0u64; PAGES.div_ceil(64)];
    marks[page / 64] |= 1 << (page % 64);
    marks
}

/// The present moment stays until the new one is there, so two whole worlds must fit.
const LIMITS: Limits = Limits {
    pages: 2 * PAGES,
    leaves: 60,
    moments: 40,
};

#[test]
fn every_moment_that_is_there_comes_back_whole() {
    let seed = std::env::var("SEED").map_or(1, |seed| seed.parse().unwrap());
    println!("SEED={seed}");
    let random = &mut Random(seed * 2 + 1);
    let first = first();
    for _ in 0..12 {
        let mut world = world_of(first);
        let mut keep = Keep::new(first, PAGES, vec![0], 0, LIMITS);
        // The model: for each moment the whole world and its registers.
        let mut model = BTreeMap::from([(0, (world.clone(), vec![0u8]))]);
        let mut dropped = 0;
        for time in 0..400u64 {
            match random.below(8) {
                0..=4 => {
                    for _ in 0..random.below(30) {
                        let page = random.below(PAGES);
                        // Often zero, often what was there before.
                        let value = [0, 0, page as u8 + 1, random.next() as u8][random.below(4)];
                        keep.note(&write(&mut world, page, value));
                    }
                }
                5 | 6 => {
                    let regs = vec![time as u8, 7];
                    let present = keep.present();
                    let before: Vec<u32> = keep.list().map(|about| about.number).collect();
                    let Some((number, _)) = keep.save(&world, regs.clone(), (1, 9, time), 0) else {
                        panic!(
                            "two worlds of {PAGES} pages do not fit into {} pages",
                            LIMITS.pages
                        );
                    };
                    model.insert(number, (world.clone(), regs));
                    // The oldest go first, but never the first and the present one.
                    let now: Vec<u32> = keep.list().map(|about| about.number).collect();
                    let gone: Vec<u32> = before
                        .iter()
                        .copied()
                        .filter(|n| !now.contains(n))
                        .collect();
                    let could: Vec<u32> = before
                        .iter()
                        .copied()
                        .filter(|n| *n != 0 && *n != present)
                        .collect();
                    assert_eq!(gone, could[..gone.len()]);
                    dropped += gone.len();
                }
                _ => {
                    let all: Vec<u32> = keep.list().map(|about| about.number).collect();
                    let to = all[random.below(all.len())];
                    let (regs, _) = keep.back(&mut world, to).unwrap();
                    assert!(
                        world == model[&to].0,
                        "moment {to} came back with other pages"
                    );
                    assert_eq!(regs, model[&to].1);
                }
            }
            assert!(keep.used() <= LIMITS.pages && keep.list().count() <= LIMITS.moments);
            // The world differs from its present moment exactly when the model says so.
            let same = world == model[&keep.present()].0;
            assert_eq!(keep.changed(&world, 0..0), !same);
        }
        assert!(
            dropped > 20,
            "only {dropped} moments were dropped: this test shows nothing"
        );
        // Whatever is still there comes back whole.
        let all: Vec<u32> = keep.list().map(|about| about.number).collect();
        for to in all.into_iter().rev() {
            keep.back(&mut world, to).unwrap();
            assert!(world == model[&to].0, "moment {to}");
        }
    }
}

#[test]
fn too_much_is_refused_and_nothing_is_lost() {
    let first = first();
    let mut world = world_of(first);
    let limits = Limits {
        pages: 50,
        ..LIMITS
    };
    let mut keep = Keep::new(first, PAGES, vec![0], 0, limits);
    keep.note(&write(&mut world, 3, 200));
    let (one, pages) = keep.save(&world, vec![1], (1, 1, 1), 0).unwrap();
    assert_eq!((one, pages), (1, 1));
    keep.note(&write(&mut world, 3, 201));
    keep.save(&world, vec![2], (1, 2, 2), 0).unwrap();
    for page in 0..60 {
        keep.note(&write(&mut world, page, 99));
    }
    let full = world.clone();
    assert!(keep.save(&world, vec![3], (1, 3, 3), 0).is_none());
    assert_eq!(keep.list().map(|m| m.number).collect::<Vec<_>>(), [0, 1, 2]);
    // The change is not forgotten: it is in the next moment that fits.
    for page in 0..20 {
        keep.note(&write(&mut world, page, 0)); // a page of zeros costs nothing
    }
    let (number, _) = keep.save(&world, vec![4], (1, 4, 4), 0).unwrap();
    let kept = world.clone();
    keep.back(&mut world, 1).unwrap();
    assert_eq!(world[3], [200; PAGE]);
    assert_eq!(world[59], [60; PAGE]); // as in the first moment
    keep.back(&mut world, number).unwrap();
    assert!(world == kept && world != full);
}

#[test]
fn the_moment_that_the_world_goes_to_is_not_dropped_for_the_one_before() {
    let first = first();
    let mut world = world_of(first);
    let limits = Limits {
        pages: 10,
        ..LIMITS
    };
    let mut keep = Keep::new(first, PAGES, vec![0], 0, limits);
    for number in 1..=3u8 {
        for page in 0..3 {
            keep.note(&write(&mut world, page, 100 + number));
        }
        keep.save(&world, vec![number], (1, 1, 1), 0).unwrap();
    }
    for page in 0..3 {
        keep.note(&write(&mut world, page, 120));
    }
    // There is room for one of the older moments only if 1 is spared.
    let (kept_as, _) = keep.save(&world, vec![9], (3, 0, 2), 1).unwrap();
    assert!(keep.has(1) && !keep.has(2));
    keep.back(&mut world, 1).unwrap();
    assert_eq!(world[0], [101; PAGE]);
    keep.back(&mut world, kept_as).unwrap();
    assert_eq!(world[0], [120; PAGE]);
}

#[test]
fn what_history_writes_itself_is_no_change() {
    let first = first();
    let mut world = world_of(first);
    let mut keep = Keep::new(first, PAGES, vec![0], 0, LIMITS);
    let marks = vec![1u64, 0, 0, 0];
    world[0][16..28].fill(77); // the epoch and the moment in WorldInfo
    keep.note(&marks);
    assert!(!keep.changed(&world, 16..28));
    world[0][28] ^= 1;
    assert!(keep.changed(&world, 16..28));
}

#[test]
fn the_nearest_moments_of_one_that_is_gone() {
    let first = first();
    let world = world_of(first);
    let limits = Limits {
        moments: 6,
        ..LIMITS
    };
    let mut keep = Keep::new(first, PAGES, vec![0], 0, limits);
    for step in 1..=9 {
        keep.save(&world, vec![1], (1, step, 1), 0).unwrap();
    }
    assert_eq!(
        keep.list().map(|m| m.number).collect::<Vec<_>>(),
        [0, 5, 6, 7, 8, 9]
    );
    assert_eq!(keep.near(3), [0, 5, 6, 7]);
    assert_eq!(keep.near(40), [7, 8, 9]);
    assert!(!keep.has(3) && keep.has(5));
}
