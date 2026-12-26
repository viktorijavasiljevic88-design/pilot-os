//! Floor program 2, the door: the thin half.
//!
//! NOT THE WHOLE DOOR YET: it has NO RULES AND NO PLACES. The whole one
//! (contract, section 10) decides what may leave. Nothing can leave through
//! this one: there is no sender behind it, and no world hears of a place.
//! What is here is the way of a step from an agent and back (10.8), and the
//! record of everything that was done.
//!
//! This program waits, looks, receives, asks the library `door::doorcore`,
//! and sends. Only at its start it waits for one answer, the whole record.
//! After that it serves all its wires.
#![cfg_attr(target_os = "none", no_std, no_main)]

#[cfg(target_os = "none")]
rt::program!(program::main);

/// On an ordinary computer (`cargo test`) there is no program.
#[cfg(not(target_os = "none"))]
fn main() {}

#[cfg(target_os = "none")]
mod program {
    extern crate alloc;

    use abi::kinds::history;
    use abi::{
        BROKE, FULL, GATE, GATE_OPEN, LOOK, LOOK_BROKEN, LOOK_GATE, MSG_MAX, NO_LIMIT, UNTIL,
        W_HISTORY, W_PORT, W_SCREEN, WIRES, WORLDS, WorldLook, fresh, msg, room,
    };
    use alloc::collections::VecDeque;
    use alloc::format;
    use alloc::vec::Vec;
    use door::doorcore::{Door, In, Out};
    use histfmt::Rec;
    use rt::{Get, Put};

    /// So many messages of one wire at most, before the others are looked at.
    const AT_ONCE: usize = 32;

    /// LOOK at a world or at the gate.
    fn look_at(what: u64) -> WorldLook {
        let mut look = WorldLook {
            state: 0,
            vector: 0,
            error: 0,
            addr: 0,
            rip: 0,
        };
        // SAFETY: the kernel writes one `WorldLook` to the address it gets.
        let (result, _) = unsafe { rt::call(LOOK, what, &raw mut look as u64, 0) };
        assert!(result == 0, "LOOK at {what}: error {}", result as i64);
        look
    }

    struct Program {
        door: Door,
        /// For each wire what could not be sent yet. While something waits
        /// here, the door takes no message from that wire, so no other
        /// program can fill the memory of the door by asking and not reading.
        waits: Vec<VecDeque<Vec<u8>>>,
        out: Vec<Out>,
    }

    pub fn main() -> ! {
        rt::say("this door has no rules and no places yet: nothing can leave through it.");
        let info = rt::info();
        let mut program = Program {
            door: Door::new(),
            waits: (0..WIRES).map(|_| VecDeque::new()).collect(),
            out: Vec::new(),
        };
        let other = program.read_record();
        let (starts, pages) = (info.starts, &info.world_pages);
        program
            .door
            .begin(rt::now(), starts, pages, &mut program.out);
        if let Some(m) = other {
            // The disk cannot be used: FAILED with id 0.
            let wire = W_HISTORY;
            program.on(In::Msg { wire, m: &m });
        }
        program.look_at_worlds();
        program.send();
        rt::say("the record is read");
        let mut message = Vec::new();
        loop {
            let wires = program.door.reads_from();
            let mut mask = GATE | BROKE | fresh(W_PORT) | UNTIL;
            for wire in 0..WIRES {
                if wires & msg(wire) != 0 {
                    let empty = program.waits[wire as usize].is_empty();
                    mask |= if empty { msg(wire) } else { room(wire) };
                }
            }
            let news = rt::wait(mask, program.door.wake_at());
            if news & GATE != 0 {
                program.look_at_gate();
            }
            if news & fresh(W_PORT) != 0 {
                program.on(In::Fresh { wire: W_PORT });
            }
            program.look_at_worlds();
            program.on(In::Time);
            for wire in (0..WIRES).filter(|wire| wires & msg(*wire) != 0) {
                for _ in 0..AT_ONCE {
                    if !program.waits[wire as usize].is_empty()
                        || rt::recv(wire, &mut message).is_err()
                    {
                        break;
                    }
                    if wire == W_SCREEN {
                        // The key G counts from the F12 before it on.
                        program.look_at_gate();
                    }
                    if wire == W_HISTORY {
                        // If a world broke before history saved it, that was
                        // before this message. The door must hear of the break
                        // first: what was saved then may be a broken world.
                        program.look_at_worlds();
                    }
                    program.on(In::Msg { wire, m: &message });
                    if wire == W_HISTORY {
                        // A put-back clears a break from before it. If the
                        // world has broken again since, the door must hear it
                        // now, and not at the next thing that happens.
                        program.look_at_worlds();
                    }
                }
            }
        }
    }

    /// One RECORDS (section 11): was it the last one, and its records.
    fn records(m: &[u8]) -> Option<(bool, Vec<Rec>)> {
        let (what, 0, mut get) = Get::open(m)? else {
            return None;
        };
        let (last, count) = (get.u8()? != 0, get.u16()?);
        let one = |_| {
            Some(Rec {
                no: get.u64()?,
                time: get.u64()?,
                kind: get.u16()?,
                body: get.str(MSG_MAX)?.to_vec(),
            })
        };
        let all = (0..count).map(one).collect::<Option<_>>()?;
        (what == history::RECORDS).then_some((last, all))
    }

    impl Program {
        /// The start (section 4): the door takes the whole record from history.
        /// `Some`: something else came in its place.
        fn read_record(&mut self) -> Option<Vec<u8>> {
            let all = Put::new(history::REPLAY, 0).u64(1).u32(0).done();
            rt::send(W_HISTORY, &all).expect("the first message on this wire");
            let mut m = Vec::new();
            loop {
                rt::wait(msg(W_HISTORY), NO_LIMIT);
                if rt::recv(W_HISTORY, &mut m).is_err() {
                    continue;
                }
                let Some((last, records)) = records(&m) else {
                    return Some(m);
                };
                records.iter().for_each(|record| self.door.replay(record));
                if last {
                    return None;
                }
            }
        }

        fn on(&mut self, i: In) {
            self.door.on(rt::now(), i, &mut self.out);
            self.send();
        }

        fn look_at_gate(&mut self) {
            let gate = look_at(LOOK_GATE);
            let (open, stops) = (gate.state == GATE_OPEN, gate.vector);
            self.on(In::Gate { open, stops });
        }

        fn look_at_worlds(&mut self) {
            for w in 0..WORLDS as u8 {
                let look = look_at(w as u64);
                self.door.looked(w, look.state);
                if look.state == LOOK_BROKEN {
                    self.on(In::Broke { world: w, look });
                }
            }
        }

        /// Sends what the door wants to send, as far as there is room.
        fn send(&mut self) {
            for what in self.out.drain(..) {
                match what {
                    Out::Msg { wire, m } => {
                        let waits = &mut self.waits[wire as usize];
                        if wire == W_SCREEN {
                            // Only the newest STRIP and the newest PAGE count.
                            waits.retain(|older| older.get(..2) != m.get(..2));
                        }
                        waits.push_back(m);
                    }
                    Out::Reset { program } => {
                        // SAFETY: the call takes a number and touches no memory of this program.
                        let (result, _) = unsafe { rt::call(abi::RESET, program as u64, 0, 0) };
                        rt::say(&format!("RESET of program {program}: {}", result as i64));
                    }
                }
            }
            for (wire, waits) in self.waits.iter_mut().enumerate() {
                while let Some(m) = waits.front() {
                    match rt::send(wire as u32, m) {
                        Err(FULL) => break,
                        Err(error) => {
                            rt::say(&format!("a message for wire {wire} is lost: error {error}"))
                        }
                        Ok(()) => {}
                    }
                    waits.pop_front();
                }
            }
        }
    }
}
