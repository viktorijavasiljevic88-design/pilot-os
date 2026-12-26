//! The floor without hardware (contract, section 15.5). Today: the disk
//! library on a disk that loses writes when the power fails.
//!
//! ```text
//! cargo run --release -p floorsim -- cuts --runs 400 --seed 1
//! ```
//!
//! Every run has its own seed, and the seed decides everything in it. A fault
//! is printed with the command that repeats it.

mod damage;
mod day;
mod dice;
mod disk;
mod image;
mod memory;
mod numbers;
mod reader;
#[cfg(test)]
mod tests;

use day::{Count, Day, Fault, Kind, Stop};
use dice::Dice;
use std::cell::Cell;
use std::collections::BTreeMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

const USAGE: &str = "floorsim cuts   [--runs N] [--seed S]   power cuts (T10)
floorsim damage [--runs N] [--seed S]   flipped bits, old copies, unknown records (T09)
floorsim numbers                        what a save and a start cost on a full 8 GB disk";

#[global_allocator]
static HEAP: numbers::Counting = numbers::Counting;

thread_local!(static SEED: Cell<u64> = const { Cell::new(0) });

/// One run of `cuts`: a random disk, and days on it with so many power cuts.
fn cuts(seed: u64) -> Result<Count, Fault> {
    let mut day = match Day::new(seed) {
        Ok(day) => day,
        Err(Stop::Fault(fault)) => return Err(fault),
        Err(_) => unreachable!("the power does not fail while the image is made"),
    };
    let cuts = match day.kind {
        Kind::Large | Kind::Long => 5,
        _ => 6 + Dice::new(seed).between(0, 5),
    };
    day.run(cuts).map(|()| day.count)
}

/// How many runs failed at each check.
type Faults = BTreeMap<&'static str, u64>;

/// Does all runs on all processors. Prints the first faults.
fn all<T: Send>(
    command: &str,
    seeds: std::ops::Range<u64>,
    run: impl Fn(u64) -> Result<T, Fault> + Sync,
) -> (Vec<T>, Faults) {
    let next = AtomicU64::new(seeds.start);
    let (done, faults) = (Mutex::new(Vec::new()), Mutex::new(Faults::new()));
    let work = || {
        loop {
            let seed = next.fetch_add(1, Ordering::Relaxed);
            if !seeds.contains(&seed) {
                break;
            }
            SEED.set(seed);
            match run(seed) {
                Ok(count) => done.lock().unwrap().push(count),
                Err(Fault { check, text }) => {
                    let mut faults = faults.lock().unwrap();
                    *faults.entry(check).or_default() += 1;
                    if faults.values().sum::<u64>() <= 5 {
                        println!("FAULT at check `{check}`: {text:.300}");
                        println!("  again: floorsim {command} --runs 1 --seed {seed}");
                    }
                }
            }
        }
    };
    std::thread::scope(|scope| {
        for _ in 0..std::thread::available_parallelism().map_or(1, |n| n.get()) {
            scope.spawn(work);
        }
    });
    (done.into_inner().unwrap(), faults.into_inner().unwrap())
}

/// The number after `name` on the command line.
fn number(args: &[String], name: &str, other: u64) -> u64 {
    let Some(at) = args.iter().position(|arg| arg == name) else {
        return other;
    };
    let value = args.get(at + 1).and_then(|value| value.parse().ok());
    value.unwrap_or_else(|| panic!("a number must follow {name}"))
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (runs, seed) = (number(&args, "--runs", 400), number(&args, "--seed", 1));
    // A panic ends the program, as in the floor. The seed must not get lost.
    let usual = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        println!("FAULT at check `panic`: seed {}", SEED.get());
        usual(info);
    }));
    let (begin, seeds) = (Instant::now(), seed..seed + runs);
    let faults = match args.first().map(String::as_str) {
        Some("cuts") => {
            let (counts, faults) = all("cuts", seeds, cuts);
            let mut sum = Count::default();
            counts.iter().for_each(|count| sum.add(count));
            println!("{sum}");
            faults
        }
        Some("damage") => {
            let (counts, faults) = all("damage", seeds, damage::run);
            let mut sum = damage::Tried::default();
            counts.iter().for_each(|count| sum.add(count));
            println!("{sum}");
            faults
        }
        Some("numbers") => return numbers::print(),
        _ => {
            println!("{USAGE}");
            std::process::exit(2);
        }
    };
    let time = begin.elapsed().as_secs_f32();
    let bad: u64 = faults.values().sum();
    println!("{runs} runs from seed {seed}: {bad} with a fault, {time:.1} s");
    // tools/floorsim/broken.py reads these lines.
    faults
        .iter()
        .for_each(|(check, count)| println!("  at check `{check}`: {count}"));
    std::process::exit(if bad == 0 { 0 } else { 1 });
}
