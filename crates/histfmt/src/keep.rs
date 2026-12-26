//! Which moments stay (9.6).

use crate::Moment;
use abi::rec;
use alloc::collections::BTreeSet;
use alloc::vec::Vec;

const MINUTE: u64 = 60 * 1_000_000_000;
const DAY: u64 = 24 * 60 * MINUTE;

/// Which of these moments of one world stay: the first one, the present one,
/// the newest 20, the newest 100 ends of steps, the newest of every 10
/// minutes for 24 hours, and the newest of every day.
///
/// `moments` is sorted, the oldest first. "Newest" means the highest number,
/// not the latest time, because the clock of a PC can be set back.
///
/// The 10 minutes and the days are counted from 1970, so the answer does not
/// hang on when it is asked.
pub fn keep(moments: &[Moment], present: u32, now: u64) -> Vec<bool> {
    let (mut steps, mut tens, mut days) = (0, BTreeSet::new(), BTreeSet::new());
    let mut stays: Vec<bool> = moments
        .iter()
        .rev()
        .enumerate()
        .map(|(newer, m)| {
            let end_of_step = m.why == rec::WHY_STEP;
            steps += end_of_step as u32;
            let fresh = m.time > now.saturating_sub(DAY);
            let of_ten_minutes = fresh && tens.insert(m.time / (10 * MINUTE));
            let of_day = days.insert(m.time / DAY);
            newer < 20
                || newer + 1 == moments.len()
                || m.moment == present
                || (end_of_step && steps <= 100)
                || of_ten_minutes
                || of_day
        })
        .collect();
    stays.reverse();
    stays
}
