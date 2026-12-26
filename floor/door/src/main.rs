//! Floor program 2, the door: the thin half.
//!
//! STAND-IN: it has NO RULES, NO PLACES and NO RECORD. NOT THE REAL DOOR. The
//! real door (contract, section 10) decides what may leave. Nothing can leave
//! through this one: there is no sender behind it, and no world hears of a
//! place. What is real is the way of a step from an agent and back (10.8).
//!
//! This program waits, looks, receives, asks the library `door::doorcore`,
//! and sends. It never waits for one answer: it serves all its wires.
#![cfg_attr(target_os = "none", no_std, no_main)]

#[cfg(target_os = "none")]
rt::program!(program::main);

/// On an ordinary computer (`cargo test`) there is no program.
#[cfg(not(target_os = "none"))]
fn main() {}

#[cfg(target_os = "none")]
mod program {
    extern crate alloc;

    use abi::{
        BROKE, FULL, GATE, GATE_OPEN, LOOK, LOOK_BROKEN, LOOK_EMPTY, LOOK_GATE, UNTIL, W_HISTORY,
        W_PORT, W_SCREEN, WIRES, WORLDS, WorldLook, fresh, msg, room,
    };
    use alloc::collections::VecDeque;
    use alloc::format;
    use alloc::vec::Vec;
    use door::doorcore::{Door, In, Out};

    /// So many messages of one wire at most, before the others are looked at.
    const AT_ONCE: usize = 32;
    /// How long the door waits at its start for history to put in the worlds.
    const START_MOST: u64 = 2_000_000_000;
    const A_MOMENT: u64 = 10_000_000;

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
        rt::say("STAND-IN, not the real door: it has no rules, no places and no record.");
        rt::say("Nothing can leave through it. An agent on COM2 can work in world 0.");
        let info = rt::info();
        // Which worlds this image has is in StartInfo. History puts them in
        // at its start; until then LOOK says Empty.
        while (0..WORLDS as usize)
            .any(|w| info.world_pages[w] > 0 && look_at(w as u64).state == LOOK_EMPTY)
            && rt::now().0 < START_MOST
        {
            rt::wait(0, rt::now().0 + A_MOMENT);
        }
        let looks: Vec<u32> = (0..WORLDS).map(|w| look_at(w as u64).state).collect();
        let mut program = Program {
            door: Door::new(),
            waits: (0..WIRES).map(|_| VecDeque::new()).collect(),
            out: Vec::new(),
        };
        program
            .door
            .begin(rt::now(), info.starts, &looks, &mut program.out);
        program.send();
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
                let gate = look_at(LOOK_GATE);
                program.on(In::Gate {
                    open: gate.state == GATE_OPEN,
                    stops: gate.vector,
                });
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

    impl Program {
        fn on(&mut self, i: In) {
            self.door.on(rt::now(), i, &mut self.out);
            self.send();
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
