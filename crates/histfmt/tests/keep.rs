//! Which moments stay (9.6). `keep` against the sentences of the contract,
//! first with moments whose answer is plain, then with random ones and a slow
//! copy of the rule.

#[path = "../../abi/tests/dice/mod.rs"]
mod dice;

use dice::Dice;
use histfmt::{Moment, keep};
use std::collections::BTreeSet;

const SECOND: u64 = 1_000_000_000;
const MINUTE: u64 = 60 * SECOND;
const HOUR: u64 = 60 * MINUTE;
const DAY: u64 = 24 * HOUR;
/// Noon of some day.
const NOON: u64 = 20_000 * DAY + 12 * HOUR;
const STEP: u8 = 1;
const TIMER: u8 = 2;

fn moment(moment: u32, time: u64, why: u8) -> Moment {
    let (no, step) = (moment as u64 + 5, 0);
    #[rustfmt::skip]
    let new = Moment { moment, no, time, why, step };
    new
}

fn stays(all: &[Moment], present: u32, now: u64) -> Vec<u32> {
    let stays = keep(all, present, now);
    assert_eq!(stays.len(), all.len());
    let kept = all.iter().zip(stays).filter(|(_, stays)| *stays);
    kept.map(|(moment, _)| moment.moment).collect()
}

/// `n` moments of the timer, one every `every`, the last one now.
fn timer(n: u32, every: u64) -> Vec<Moment> {
    let time = |i: u32| NOON - (n - 1 - i) as u64 * every;
    (0..n).map(|i| moment(i, time(i), TIMER)).collect()
}

#[test]
fn few_moments_all_stay() {
    assert!(keep(&[], 0, NOON).is_empty());
    let all = timer(20, SECOND);
    assert_eq!(stays(&all, 19, NOON), (0..20).collect::<Vec<_>>());
}

#[test]
fn the_first_the_present_and_the_newest_20_stay() {
    // 60 moments in one minute of one day, none at the end of a step.
    let all = timer(60, SECOND);
    let mut want = vec![0, 7];
    want.extend(40..60);
    // 12:00:00 begins new 10 minutes, so 11:59:59 is the last of the ones before. It stays anyway.
    assert_eq!(stays(&all, 7, NOON), want);
}

#[test]
fn the_newest_100_ends_of_steps_stay() {
    let mut all = timer(300, SECOND);
    all.iter_mut()
        .filter(|m| m.moment % 2 == 0)
        .for_each(|m| m.why = STEP);
    let kept = stays(&all, 299, NOON);
    // 100 even numbers from the end: 100, 102, .. 298.
    assert!((100..300).step_by(2).all(|m| kept.contains(&m)));
    assert!(!kept.contains(&98) && !kept.contains(&99) && !kept.contains(&277));
    // The first one, 100 ends of steps, 10 odd ones among the newest 20.
    assert_eq!(kept.len(), 1 + 100 + 10);
}

#[test]
fn one_of_every_ten_minutes_stays_for_a_day_and_one_of_every_day_for_ever() {
    // One moment every minute for three and a half days: noon to midnight.
    let all: Vec<Moment> = (0..84 * 60)
        .map(|i| moment(i, NOON + i as u64 * MINUTE, TIMER))
        .collect();
    let now = NOON + (84 * 60 - 1) as u64 * MINUTE; // 23:59 of the fourth day
    let kept = stays(&all, 0, now);
    let day_ends = [12 * 60 - 1, 36 * 60 - 1, 60 * 60 - 1]; // 23:59 of the first three days
    let last_day = 60 * 60u32;
    let tens = (0..144).map(|i| last_day + 10 * i + 9); // xx:x9 of the fourth day
    let newest = 84 * 60 - 20..84 * 60;
    let want: BTreeSet<u32> = [0]
        .into_iter()
        .chain(day_ends)
        .chain(tens)
        .chain(newest)
        .collect();
    assert_eq!(kept, want.into_iter().collect::<Vec<_>>());
}

#[test]
fn newest_means_the_highest_number_when_the_clock_was_set_back() {
    // Moment 1 has a later time than moment 2 of the same day.
    let mut all = vec![
        moment(0, NOON - DAY, 0),
        moment(1, NOON + HOUR, TIMER),
        moment(2, NOON, TIMER),
    ];
    let old = NOON + 100 * DAY;
    all.extend((3..23).map(|i| moment(i, old, TIMER)));
    assert_eq!(
        stays(&all, 22, old),
        [0, 2].into_iter().chain(3..23).collect::<Vec<_>>()
    );
}

/// The sentence of 9.6, one part after another, for one moment.
fn slow(all: &[Moment], m: &Moment, present: u32, now: u64) -> bool {
    let newer =
        |of: &dyn Fn(&Moment) -> bool| all.iter().filter(|o| o.moment > m.moment && of(o)).count();
    let fresh = |o: &Moment| o.time + DAY > now;
    let slot = |o: &Moment| o.time / (10 * MINUTE);
    m.moment == all[0].moment
        || m.moment == present
        || newer(&|_| true) < 20
        || m.why == STEP && newer(&|o| o.why == STEP) < 100
        || fresh(m) && newer(&|o| fresh(o) && slot(o) == slot(m)) == 0
        || newer(&|o| o.time / DAY == m.time / DAY) == 0
}

#[test]
fn keep_is_the_rule_of_9_6() {
    let mut dice = Dice::new("keep", 6);
    for _ in 0..60 {
        let mut time = NOON;
        let n = 1 + dice.below(400) as u32;
        let step = dice.pick(&[SECOND, 40 * SECOND, 9 * MINUTE, 3 * HOUR]);
        let mut number = 0;
        let all: Vec<Moment> = (0..n)
            .map(|_| {
                number += 1 + dice.below(3) as u32;
                time += dice.below(2 * step);
                if dice.one_in(50) {
                    time -= dice.below(DAY); // the clock was set back
                }
                moment(number, time, dice.pick(&[STEP, STEP, TIMER, 3]))
            })
            .collect();
        let present = all[dice.below(n as u64) as usize].moment;
        let now = time + dice.below(2 * step);
        let want: Vec<bool> = all.iter().map(|m| slow(&all, m, present, now)).collect();
        assert_eq!(keep(&all, present, now), want);
    }
}
