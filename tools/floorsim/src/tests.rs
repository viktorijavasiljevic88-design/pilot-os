//! A few runs with every `cargo test`. The long ones are commands: `main.rs`.

use crate::{all, cuts, damage, day::Count};

/// These seeds are quick, and all the rare things happen in them.
#[test]
fn no_power_cut_loses_anything() {
    let (counts, faults) = all("cuts", 34..53, cuts);
    assert!(faults.is_empty(), "{faults:?}");
    let mut sum = Count::default();
    counts.iter().for_each(|count| sum.add(count));
    // Who changes the days must find other seeds, or this test is worth less.
    assert!(sum.cuts > 100 && sum.inside > 50 && sum.resets > 5, "{sum}");
    assert!(
        sum.backs > 0 && sum.thins > 0 && sum.rooms > 0 && sum.full > 0,
        "{sum}"
    );
}

#[test]
fn damage_is_noticed() {
    let (counts, faults) = all("damage", 1..2, damage::run);
    assert!(faults.is_empty(), "{faults:?}");
    let tried = &counts[0];
    assert!(
        tried.present > 0 && tried.older > 0 && tried.record > 0,
        "{tried}"
    );
}
