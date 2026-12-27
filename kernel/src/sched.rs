//! Who runs (section 7.2). A pure rule, tested on an ordinary computer.
//!
//! 1. screen, then history, then door run first when they have something to
//!    do, but at most 10 ms without a WAIT. After that they take turns with
//!    the others until their next WAIT.
//! 2. After them senders, net, port and worlds take turns of at most 10 ms.
//!    Only while the gate is open. The next turn goes to the one that has had
//!    the least so far. Whoever wakes up and has had less than the one that
//!    runs takes over after the first millisecond of that turn.
//! 3. A world also needs a lease. `checks::may_run` decides that, and the
//!    gate for worlds with it, before this rule is asked.
//! 4. Nothing to do: the processor sleeps.

use abi::{PROGRAMS, SLICE, WORLDS};

/// The programs that rule 1 names: numbers 0, 1 and 2.
pub const FIRST: usize = 3;
/// In the list of those that can run, the worlds follow the programs.
pub const FIRST_WORLD: usize = PROGRAMS as usize;
/// All that can run.
pub const RUNNERS: usize = FIRST_WORLD + WORLDS as usize;
/// So much of a turn nobody can take away. Else one world could cut the time
/// of the other into pieces that are too short to get anything done.
const FIRST_PART: u64 = SLICE / 10;

/// What the rule needs to know about one program or world.
#[derive(Clone, Copy)]
pub struct Runner {
    /// It is not waiting and not frozen. For a world: and it may run now.
    pub ready: bool,
    /// Processor time it has used since its last WAIT.
    pub used: u64,
}

pub struct Sched {
    /// Whose turn it is among those that take turns, and since when.
    turn: usize,
    began: u64,
    /// Since when it has the processor in this turn. `None`: somebody else has it, or nobody.
    since: Option<u64>,
    /// The processor time of each in its turns, and never more than one
    /// SLICE behind `level`: what sleeps saves nothing up.
    account: [u64; RUNNERS],
    /// How far the last of those is that can run.
    level: u64,
    /// It has slept, and has had no turn since.
    slept: [bool; RUNNERS],
}

impl Sched {
    pub const fn new() -> Sched {
        Sched {
            turn: 0,
            began: 0,
            since: None,
            account: [0; RUNNERS],
            level: 0,
            slept: [true; RUNNERS],
        }
    }

    /// Who gets the processor now, and until when at most. `None` = nobody.
    pub fn pick(
        &mut self,
        now: u64,
        gate_open: bool,
        runners: &[Runner; RUNNERS],
    ) -> Option<(usize, u64)> {
        if let Some(since) = self.since.take() {
            self.account[self.turn] += now - since;
        }
        // Rule 1: the first three, in their order, while their 10 ms last.
        for (who, runner) in runners.iter().enumerate().take(FIRST) {
            if runner.ready && runner.used < SLICE {
                return Some((who, now + (SLICE - runner.used)));
            }
        }
        // Rule 2: all others in turn, and only while the gate is open. One
        // of the first three that has used up its 10 ms takes turns here too;
        // the gate does not stop it.
        let may_run = |who: usize| {
            let held = (FIRST..FIRST_WORLD).contains(&who) && !gate_open;
            runners[who].ready && (!held || cfg!(feature = "bad_stop_net"))
        };
        for who in (0..RUNNERS).filter(|who| !may_run(*who)) {
            self.slept[who] = true;
            self.account[who] = self.account[who].max(self.level.saturating_sub(SLICE));
        }
        // Those that can run, in their order after the one whose turn it is.
        let last = self.turn;
        let after = |step: usize| (last + step) % RUNNERS;
        let ready = (1..=RUNNERS).map(after).filter(|who| may_run(*who));
        let next = ready.clone().min_by_key(|who| self.account[*who])?;
        self.level = self.level.max(self.account[next]);
        if !may_run(self.turn) || now >= self.began + SLICE {
            (self.turn, self.began) = (next, now);
        }
        // Who has slept need not wait for the end of a turn. It comes in as
        // soon as the one that runs has had as much as itself. Then there may
        // be another one, but nobody comes in at the start of a turn.
        let mut end = self.began + SLICE;
        let awake = ready.filter(|who| self.slept[*who]);
        while let Some(early) =
            (awake.clone().filter(|who| *who != self.turn)).min_by_key(|who| self.account[*who])
        {
            let behind = self.account[early].saturating_sub(self.account[self.turn]);
            let at = (now + behind).max(self.began + FIRST_PART);
            if now < at {
                end = end.min(at);
                break;
            }
            (self.turn, self.began) = (early, now);
            end = now + SLICE;
        }
        self.slept[self.turn] = false;
        self.since = Some(now);
        Some((self.turn, end))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MS: u64 = 1_000_000;
    const SCREEN: usize = 0;
    const DOOR: usize = 2;
    const NET: usize = 7;
    const PORT: usize = 8;
    const WORLD_0: usize = FIRST_WORLD;
    const WORLD_1: usize = FIRST_WORLD + 1;

    fn ready(who: &[usize]) -> [Runner; RUNNERS] {
        let mut runners = [Runner {
            ready: false,
            used: 0,
        }; RUNNERS];
        who.iter().for_each(|w| runners[*w].ready = true);
        runners
    }

    /// Runs `ms` milliseconds with these always ready: the time of each, in ms.
    fn shares(sched: &mut Sched, from: u64, ms: u64, runners: &[Runner; RUNNERS]) -> Vec<u64> {
        let mut time_of = vec![0; RUNNERS];
        for now in from..from + ms {
            time_of[sched.pick(now * MS, true, runners).unwrap().0] += 1;
        }
        time_of
    }

    #[test]
    fn nobody_ready_means_sleep() {
        assert!(Sched::new().pick(0, true, &ready(&[])).is_none());
        assert!(Sched::new().pick(0, false, &ready(&[])).is_none());
    }

    #[test]
    fn the_screen_runs_first_whenever_it_has_work() {
        let mut sched = Sched::new();
        let all = ready(&[SCREEN, DOOR, NET, PORT]);
        assert_eq!(sched.pick(5 * MS, true, &all), Some((SCREEN, 15 * MS)));
        // Also in the middle of the turn of another program.
        let others = ready(&[NET, PORT]);
        let (who, _) = sched.pick(20 * MS, true, &others).unwrap();
        assert_eq!(who, NET);
        assert_eq!(sched.pick(21 * MS, true, &all).unwrap().0, SCREEN);
        // And then the door, before the others.
        let all = ready(&[DOOR, NET, PORT]);
        assert_eq!(sched.pick(22 * MS, true, &all).unwrap().0, DOOR);
    }

    #[test]
    fn a_closed_gate_stops_senders_net_and_port() {
        let mut sched = Sched::new();
        let waiting_for_gate = ready(&[3, 4, 5, 6, NET, PORT]);
        for now in 0..100 {
            assert_eq!(sched.pick(now * MS, false, &waiting_for_gate), None);
        }
        // The screen still runs.
        let two = ready(&[SCREEN, PORT]);
        assert_eq!(sched.pick(0, false, &two).unwrap().0, SCREEN);
        // With the gate open they all get the processor.
        let time_of = shares(&mut sched, 0, 600, &waiting_for_gate);
        assert_eq!(time_of[..FIRST], [0; FIRST]);
        for (who, time) in time_of.iter().enumerate().skip(FIRST).take(6) {
            assert!((90..=110).contains(time), "{} has {time} ms of 600", who);
        }
    }

    #[test]
    fn the_others_take_turns_of_10_ms() {
        let mut sched = Sched::new();
        let two = ready(&[NET, PORT]);
        let mut time_of = [0u64; RUNNERS];
        let mut last = (usize::MAX, 0);
        let mut changes = 0;
        // At the start both have just woken up, and the first turns are short.
        shares(&mut sched, 0, 11, &two);
        for now in 11..1011 {
            let (who, until) = sched.pick(now * MS, true, &two).unwrap();
            assert!(until > now * MS && until <= now * MS + SLICE);
            time_of[who] += 1;
            if who != last.0 {
                changes += 1;
                let turn = now - last.1;
                assert!(turn == 10 || last.0 == usize::MAX, "a turn of {turn} ms");
                last = (who, now);
            }
        }
        assert_eq!((time_of[NET], time_of[PORT]), (500, 500));
        assert_eq!(changes, 100);
        assert_eq!(last.1 % 10, 1);
    }

    #[test]
    fn worlds_take_turns_with_the_programs_behind_the_gate() {
        let mut sched = Sched::new();
        let three = ready(&[PORT, WORLD_0, WORLD_1]);
        for time in &shares(&mut sched, 0, 300, &three)[PORT..] {
            assert!((90..=110).contains(time), "{time} ms of 300");
        }
        // The screen comes before a world, also in the middle of its turn.
        let four = ready(&[SCREEN, PORT, WORLD_0, WORLD_1]);
        assert_eq!(sched.pick(301 * MS, true, &four).unwrap().0, SCREEN);
        // With the gate closed `checks::may_run` says no for every world,
        // so none of them is ready here.
        assert_eq!(sched.pick(302 * MS, false, &ready(&[PORT])), None);
    }

    #[test]
    fn a_turn_goes_on_after_the_screen_came_between() {
        let mut sched = Sched::new();
        let two = ready(&[NET, PORT]);
        shares(&mut sched, 0, 11, &two); // the first turns are short
        let turn = sched.pick(11 * MS, true, &two);
        let three = ready(&[SCREEN, NET, PORT]);
        assert_eq!(sched.pick(14 * MS, true, &three).unwrap().0, SCREEN);
        assert_eq!(sched.pick(15 * MS, true, &two), turn);
    }

    #[test]
    fn one_of_the_first_three_takes_turns_after_10_ms_without_a_wait() {
        let mut sched = Sched::new();
        let mut runners = ready(&[SCREEN, PORT]);
        runners[SCREEN].used = 4 * MS;
        assert_eq!(sched.pick(0, true, &runners), Some((SCREEN, 6 * MS)));
        runners[SCREEN].used = SLICE;
        // Now both take turns. The port is no longer shut out.
        let time_of = shares(&mut sched, 0, 200, &runners);
        assert!((90..=110).contains(&time_of[SCREEN]), "{time_of:?}");
        assert_eq!(time_of[SCREEN] + time_of[PORT], 200);
        // With the gate closed it runs alone, and still runs.
        for now in 200..300 {
            assert_eq!(sched.pick(now * MS, false, &runners).unwrap().0, SCREEN);
        }
        // After its next WAIT it is first again.
        runners[SCREEN].used = 0;
        assert_eq!(sched.pick(300 * MS, true, &runners).unwrap().0, SCREEN);
    }

    #[test]
    fn a_program_that_stops_being_ready_loses_its_turn() {
        let mut sched = Sched::new();
        let (who, _) = sched.pick(0, true, &ready(&[NET, PORT])).unwrap();
        let other = if who == NET { PORT } else { NET };
        assert_eq!(
            sched.pick(MS, true, &ready(&[other])),
            Some((other, MS + SLICE))
        );
        // And closing the gate takes the processor away in the middle of a turn.
        assert_eq!(sched.pick(2 * MS, false, &ready(&[other])), None);
    }

    /// One of those that take turns: it works for so long, sleeps for so
    /// long, and begins again. Sleep 0: it is always ready.
    struct Job {
        who: usize,
        works: u64,
        sleeps: u64,
        left: u64,
        wakes: u64,
        /// What came out: its processor time, the longest time from waking up
        /// to the processor, and the shortest time after which it lost the
        /// processor although it had more to do.
        got: u64,
        waited: u64,
        piece: u64,
    }

    fn job(who: usize, works: u64, sleeps: u64) -> Job {
        Job {
            who,
            works,
            sleeps,
            left: works,
            wakes: 0,
            got: 0,
            waited: 0,
            piece: u64::MAX,
        }
    }

    /// Plays the kernel for so long: it asks the rule when somebody wakes up
    /// or goes to sleep, and when the time that the rule gave is over.
    fn play(jobs: &mut [Job], end: u64) {
        let mut sched = Sched::new();
        let mut now = 0;
        let mut first_wait = vec![true; jobs.len()];
        // Who has the processor, and since when without a break.
        let mut has = (usize::MAX, 0);
        while now < end {
            let awake: Vec<usize> = jobs
                .iter()
                .filter(|j| j.wakes <= now)
                .map(|j| j.who)
                .collect();
            let next_wake = jobs.iter().map(|j| j.wakes).filter(|at| *at > now).min();
            let next_wake = next_wake.unwrap_or(end);
            let Some((who, until)) = sched.pick(now, true, &ready(&awake)) else {
                now = next_wake;
                continue;
            };
            let at = jobs.iter().position(|j| j.who == who).unwrap();
            if has.0 != at {
                if let Some(last) = jobs.get_mut(has.0).filter(|last| last.wakes <= now) {
                    last.piece = last.piece.min(now - has.1);
                }
                has = (at, now);
            }
            let job = &mut jobs[at];
            if core::mem::take(&mut first_wait[at]) {
                job.waited = job.waited.max(now - job.wakes);
            }
            assert!(until > now);
            let piece = (until.min(next_wake) - now).min(job.left);
            job.got += piece;
            job.left -= piece;
            now += piece;
            if job.left == 0 {
                (job.left, first_wait[at]) = (job.works, job.sleeps > 0);
                job.wakes = now + job.sleeps;
            }
        }
    }

    #[test]
    fn who_wakes_up_does_not_wait_for_a_busy_world_to_end_its_turn() {
        let us = MS / 1000;
        // The port answers a question of an agent: a few short pieces of work.
        // World 1 does short steps. World 0 only computes.
        let mut jobs = [
            job(PORT, 200 * us, 3_300 * us),
            job(WORLD_0, SLICE, 0),
            job(WORLD_1, 700 * us, 5_100 * us),
        ];
        play(&mut jobs, 2_000 * MS);
        let [port, busy, steps] = &jobs;
        // The first part of a turn, and the work of one that came before.
        assert!(port.waited <= 2 * MS, "the port waited {} ns", port.waited);
        assert!(steps.waited <= 2 * MS, "world 1 waited {}", steps.waited);
        assert!(busy.got > 1_600 * MS);
    }

    #[test]
    fn nobody_gets_more_than_its_share_by_sleeping_often() {
        // World 1 sleeps for a moment whenever it has worked for a moment.
        for (works, sleeps) in [(100, 100), (20_000, 1_000), (2 * MS, 10), (15 * MS, 1)] {
            let mut jobs = [job(WORLD_0, SLICE, 0), job(WORLD_1, works, sleeps)];
            play(&mut jobs, 1_000 * MS);
            let (fair, greedy) = (jobs[0].got, jobs[1].got);
            assert!(fair >= 490 * MS, "{works} {sleeps}: {fair}, {greedy}");
            // And it does not cut the time of the other one into crumbs.
            assert!(jobs[0].piece >= FIRST_PART, "{works} {sleeps}");
        }
    }

    #[test]
    fn a_long_sleep_is_not_saved_up() {
        let mut sched = Sched::new();
        shares(&mut sched, 0, 5_000, &ready(&[WORLD_0]));
        let both = ready(&[WORLD_0, WORLD_1]);
        let time_of = shares(&mut sched, 5_000, 200, &both);
        assert_eq!(time_of[WORLD_0] + time_of[WORLD_1], 200);
        assert!(time_of[WORLD_1] <= 110, "{} of 200 ms", time_of[WORLD_1]);
        // Nor does it cost anything: the one that ran alone does not have to wait for it.
        assert!(time_of[WORLD_0] >= 90);
    }
}
