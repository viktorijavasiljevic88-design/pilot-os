//! Who runs (section 7.2). A pure rule, tested on an ordinary computer.
//!
//! 1. screen, then history, then door run first when they have something to
//!    do, but at most 10 ms without a WAIT. After that they take turns with
//!    the others until their next WAIT.
//! 2. After them, 10 ms each in turn: senders, net, port, worlds. Only while
//!    the gate is open.
//! 3. A world also needs a lease. `checks::may_run` decides that, and the
//!    gate for worlds with it, before this rule is asked.
//! 4. Nothing to do: the processor sleeps.

use abi::{PROGRAMS, SLICE};

/// The programs that rule 1 names: numbers 0, 1 and 2.
pub const FIRST: usize = 3;
/// In the list of those that can run, the worlds follow the programs.
pub const FIRST_WORLD: usize = PROGRAMS as usize;

/// What the rule needs to know about one program or world.
#[derive(Clone, Copy)]
pub struct Runner {
    /// It is not waiting and not frozen. For a world: and it may run now.
    pub ready: bool,
    /// Processor time it has used since its last WAIT.
    pub used: u64,
}

pub struct Sched {
    /// Whose turn it is among those that take turns, and until when.
    turn: usize,
    turn_end: u64,
}

impl Sched {
    pub const fn new() -> Sched {
        Sched {
            turn: 0,
            turn_end: 0,
        }
    }

    /// Who gets the processor now, and until when at most. `None` = nobody.
    pub fn pick(&mut self, now: u64, gate_open: bool, runners: &[Runner]) -> Option<(usize, u64)> {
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
        if !(may_run(self.turn) && now < self.turn_end) {
            let after = |step: usize| (self.turn + step) % runners.len();
            self.turn = (1..=runners.len()).map(after).find(|who| may_run(*who))?;
            self.turn_end = now + SLICE;
        }
        Some((self.turn, self.turn_end))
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

    fn nobody() -> [Runner; 9] {
        [Runner {
            ready: false,
            used: 0,
        }; 9]
    }

    fn ready(who: &[usize]) -> [Runner; 9] {
        let mut runners = nobody();
        who.iter().for_each(|w| runners[*w].ready = true);
        runners
    }

    #[test]
    fn nobody_ready_means_sleep() {
        assert!(Sched::new().pick(0, true, &nobody()).is_none());
        assert!(Sched::new().pick(0, false, &nobody()).is_none());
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
        assert_eq!(
            sched
                .pick(22 * MS, true, &ready(&[DOOR, NET, PORT]))
                .unwrap()
                .0,
            DOOR
        );
    }

    #[test]
    fn a_closed_gate_stops_senders_net_and_port() {
        let mut sched = Sched::new();
        let waiting_for_gate = ready(&[3, 4, 5, 6, NET, PORT]);
        for now in 0..100 {
            assert_eq!(sched.pick(now * MS, false, &waiting_for_gate), None);
        }
        // The screen still runs.
        assert_eq!(
            sched.pick(0, false, &ready(&[SCREEN, PORT])).unwrap().0,
            SCREEN
        );
        // With the gate open they all get the processor.
        let mut seen = [false; 9];
        for now in 0..100 {
            seen[sched.pick(now * MS, true, &waiting_for_gate).unwrap().0] = true;
        }
        assert_eq!(
            seen,
            [false, false, false, true, true, true, true, true, true]
        );
    }

    #[test]
    fn the_others_take_turns_of_10_ms() {
        let mut sched = Sched::new();
        let two = ready(&[NET, PORT]);
        let mut time_of = [0u64; 9];
        let mut last = (usize::MAX, 0);
        let mut changes = 0;
        for now in 0..1000 {
            let (who, until) = sched.pick(now * MS, true, &two).unwrap();
            assert!(until > now * MS && until <= now * MS + SLICE);
            time_of[who] += 1;
            if who != last.0 {
                changes += 1;
                assert!(
                    now - last.1 == 10 || last.0 == usize::MAX,
                    "a turn of {} ms",
                    now - last.1
                );
                last = (who, now);
            }
        }
        assert_eq!(time_of[NET], 500);
        assert_eq!(time_of[PORT], 500);
        assert_eq!(changes, 100);
    }

    #[test]
    fn worlds_take_turns_with_the_programs_behind_the_gate() {
        const WORLD: usize = FIRST_WORLD;
        let mut sched = Sched::new();
        let mut runners = [Runner {
            ready: false,
            used: 0,
        }; FIRST_WORLD + 2];
        for who in [PORT, WORLD, WORLD + 1] {
            runners[who].ready = true;
        }
        let mut time_of = [0u64; FIRST_WORLD + 2];
        for now in 0..300 {
            time_of[sched.pick(now * MS, true, &runners).unwrap().0] += 1;
        }
        assert_eq!(time_of[PORT..], [100, 100, 100]);
        // The screen comes before a world, also in the middle of its turn.
        runners[SCREEN].ready = true;
        assert_eq!(sched.pick(301 * MS, true, &runners).unwrap().0, SCREEN);
        // With the gate closed `checks::may_run` says no for every world,
        // so none of them is ready here.
        for who in [SCREEN, WORLD, WORLD + 1] {
            runners[who].ready = false;
        }
        assert_eq!(sched.pick(302 * MS, false, &runners), None);
    }

    #[test]
    fn a_turn_goes_on_after_the_screen_came_between() {
        let mut sched = Sched::new();
        let (who, until) = sched.pick(0, true, &ready(&[NET, PORT])).unwrap();
        assert_eq!(
            sched
                .pick(3 * MS, true, &ready(&[SCREEN, NET, PORT]))
                .unwrap()
                .0,
            SCREEN
        );
        assert_eq!(
            sched.pick(4 * MS, true, &ready(&[NET, PORT])),
            Some((who, until))
        );
    }

    #[test]
    fn one_of_the_first_three_takes_turns_after_10_ms_without_a_wait() {
        let mut sched = Sched::new();
        let mut runners = ready(&[SCREEN, PORT]);
        runners[SCREEN].used = 4 * MS;
        assert_eq!(sched.pick(0, true, &runners), Some((SCREEN, 6 * MS)));
        runners[SCREEN].used = SLICE;
        // Now both take turns. The port is no longer shut out.
        let mut time_of = [0u64; 9];
        for now in 0..200 {
            time_of[sched.pick(now * MS, true, &runners).unwrap().0] += 1;
        }
        assert_eq!((time_of[SCREEN], time_of[PORT]), (100, 100));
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
}
