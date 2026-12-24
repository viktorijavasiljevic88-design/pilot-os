//! Test helper, shared by abi, checks, rt and seal: random numbers that are
//! the same for the same seed.
//!
//! Every random test prints its seed. To run a test again with another seed:
//! `PILOT_SEED=1234 cargo test -p checks`.
#![allow(dead_code)]

pub struct Dice(u64);

impl Dice {
    /// `default` is the seed of an ordinary run, so an ordinary run always
    /// tests the same values. PILOT_SEED replaces it.
    pub fn new(test: &str, default: u64) -> Dice {
        let seed = match std::env::var("PILOT_SEED") {
            Ok(text) => text.parse().expect("PILOT_SEED must be a number"),
            Err(_) => default,
        };
        println!("{test}: seed {seed} (repeat with PILOT_SEED={seed})");
        Dice(seed)
    }

    /// The next random number (splitmix64).
    pub fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// A number from 0 to n - 1.
    pub fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }

    /// True once in `n` times.
    pub fn one_in(&mut self, n: u64) -> bool {
        self.below(n) == 0
    }

    pub fn pick<T: Copy>(&mut self, of: &[T]) -> T {
        of[self.below(of.len() as u64) as usize]
    }

    /// A number that likes the edges: 0, 1, all ones, powers of two and their
    /// neighbours, and the neighbours of `near`. Else anything.
    pub fn edge(&mut self, near: &[u64]) -> u64 {
        match self.below(6) {
            0 => self.pick(&[0, 1, 2, u64::MAX, u64::MAX - 1]),
            1 => (1u64 << self.below(64))
                .wrapping_add(self.below(3))
                .wrapping_sub(1),
            2 | 3 if !near.is_empty() => {
                self.pick(near).wrapping_add(self.below(5)).wrapping_sub(2)
            }
            4 => self.below(1 << 20),
            _ => self.next(),
        }
    }

    pub fn bytes(&mut self, n: usize) -> Vec<u8> {
        (0..n).map(|_| self.next() as u8).collect()
    }
}
