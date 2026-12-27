//! Floor program 2, the door: the thin half.
//!
//! This program waits, looks, receives, asks the library `door::doorcore`,
//! and sends. What may leave is decided there. Only at its start this program
//! waits for one answer, the whole record. After that it serves all its wires.
#![cfg_attr(target_os = "none", no_std, no_main)]

#[cfg(target_os = "none")]
rt::program!(program::main);

/// On an ordinary computer (`cargo test`) there is no program.
#[cfg(not(target_os = "none"))]
fn main() {}

#[cfg(target_os = "none")]
mod program {
    extern crate alloc;

    use abi::kinds::{history, screen};
    use abi::{
        BROKE, FULL, GATE, GATE_OPEN, LOOK, LOOK_BROKEN, LOOK_GATE, NO_LIMIT, SENDER, UNTIL,
        W_HISTORY, W_SCREEN, W_SENDER, WORLDS, WorldLook, fresh, msg, room,
    };
    use alloc::collections::VecDeque;
    use alloc::format;
    use alloc::vec::Vec;
    use door::doorcore::{Door, In, Out};
    use rt::Put;

    /// So many messages of one wire at most, before the others are looked at.
    const AT_ONCE: usize = 32;
    /// The wires of the door: 0 to 8.
    const WIRES: u32 = W_SENDER + 4;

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
            let mut mask = GATE | BROKE | UNTIL | program.reads_from();
            (W_SENDER..WIRES).for_each(|wire| mask |= fresh(wire));
            for (wire, waits) in program.waits.iter().enumerate() {
                mask |= if waits.is_empty() {
                    0
                } else {
                    room(wire as u32)
                };
            }
            let news = rt::wait(mask, program.door.wake_at());
            if news & GATE != 0 {
                program.look_at_gate();
            }
            for wire in (W_SENDER..WIRES).filter(|wire| news & fresh(*wire) != 0) {
                program.on(In::Fresh { wire });
            }
            program.look_at_worlds();
            program.on(In::Time);
            for wire in 0..WIRES {
                for _ in 0..AT_ONCE {
                    // Each message can change what the door takes next.
                    if program.reads_from() & msg(wire) == 0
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
                match self.door.replay(&m) {
                    Some(true) => return None,
                    Some(false) => {}
                    None => return Some(m),
                }
            }
        }

        /// The wires that a message is taken from now.
        fn reads_from(&self) -> u64 {
            let mut full = 0;
            for (wire, waits) in self.waits.iter().enumerate() {
                full |= if waits.is_empty() {
                    0
                } else {
                    msg(wire as u32)
                };
            }
            // History only answers. Its answers are taken always, so the two
            // never wait for each other.
            self.door.reads_from(full) & (!full | msg(W_HISTORY))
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
                        // Only the newest STRIP and the newest PAGE or CARD
                        // count. All other messages arrive, each PLACE too.
                        let one = [screen::STRIP, screen::PAGE, screen::CARD];
                        let is = |kind: &u16| m.starts_with(&kind.to_le_bytes());
                        if wire == W_SCREEN && one.iter().any(is) {
                            waits.retain(|older| older.get(..2) != m.get(..2));
                        }
                        waits.push_back(m);
                    }
                    Out::Reset { program } => {
                        // SAFETY: the call takes a number and touches no memory of this program.
                        unsafe { rt::call(abi::RESET, program as u64, 0, 0) };
                        // Its wire says `fresh` now. That is no news: only
                        // when it breaks by itself, its work has no clear end.
                        rt::wait(fresh(W_SENDER + (program - SENDER) as u32), 0);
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
