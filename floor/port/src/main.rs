//! Floor program 8, the ports of the agents (contract, section 12): the thin half.
//!
//! COM3 is the agent of world 0, COM4 the agent of world 1. This program moves
//! bytes between the serial chips and the library `port::mcp`, and messages
//! between the library and the door. Every decision is in the library, which
//! is tested on an ordinary computer.
//!
//! Not COM2: the firmware of the PC reads and writes that one before the boot
//! program runs. An agent that speaks early would type into its menus.
//!
//! The port is a program behind the gate (7.2). While the PC is stopped it
//! does not run, so nothing is read and nothing is answered. The bytes of an
//! agent wait in the chip and in front of it.
#![cfg_attr(target_os = "none", no_std, no_main)]

#[cfg(target_os = "none")]
rt::program!(program::main);

/// On an ordinary computer (`cargo test`) there is no program.
#[cfg(not(target_os = "none"))]
fn main() {}

#[cfg(target_os = "none")]
mod program {
    extern crate alloc;

    use abi::{DEV0, DEV1, FULL, NO_LIMIT, W_PORT, WORLDS, msg, room};
    use alloc::collections::VecDeque;
    use alloc::format;
    use alloc::vec::Vec;
    use core::arch::asm;
    use port::mcp::{Do, Mcp};

    /// The serial chip of the agent of each world: its name and its first I/O port.
    const CHIPS: [(&str, u16); WORLDS as usize] = [("COM3", 0x3E8), ("COM4", 0x2E8)];

    // The registers of the serial chip (16550), counted from its first port.
    const DATA: u16 = 0; // read and write a byte
    const ASKS: u16 = 1; // which interrupts it may raise
    const BUFFERS: u16 = 2;
    const LINE: u16 = 3;
    const MODEM: u16 = 4;
    const STATE: u16 = 5;
    const SPARE: u16 = 7; // keeps what was written, and does nothing
    // Bits of these registers.
    const ASK_IN: u8 = 1; // "bytes came"
    const ASK_OUT: u8 = 2; // "there is room for more bytes"
    const HAS_BYTE: u8 = 1; // in STATE
    const TAKES: u8 = 0x20; // in STATE: it can take ROOM more bytes
    /// The chip takes this many bytes at once when it has room.
    const ROOM: usize = 16;
    /// So many bytes for one agent, and then it is the turn of the other one.
    /// A virtual chip has room all the time, but it can be slow with each byte.
    const PIECE: usize = 16 * ROOM;

    /// So many bytes of the agent at most before they are worked on.
    const IN_MOST: usize = 4096;
    /// So many bytes for the agent may wait before this program reads no more
    /// from it. An agent that asks and never reads must not fill the memory.
    const OUT_MOST: usize = 256 * 1024;
    /// The bytes of one line come in pieces of up to 14. While a world runs,
    /// a WAIT can last 10 ms, so in the middle of a line this program looks a
    /// little longer first: this long after the last byte.
    const PATIENCE: u64 = 300_000;
    /// At the start: when nothing has come for so long, nothing waits any
    /// more. In the middle of a line there is more, however long it takes the
    /// other side; unless that agent has gone.
    const QUIET: u64 = 20_000_000;
    const QUIET_IN_A_LINE: u64 = 1_000_000_000;

    fn write(port: u16, value: u8) {
        // SAFETY: the kernel lets this program, and only this one, use COM3 and COM4 (section 6).
        unsafe { asm!("out dx, al", in("dx") port, in("al") value, options(nomem, nostack)) };
    }

    fn read(port: u16) -> u8 {
        let value;
        // SAFETY: as in `write`.
        unsafe { asm!("in al, dx", in("dx") port, out("al") value, options(nomem, nostack)) };
        value
    }

    /// One serial chip.
    ///
    /// Its interrupts are on only while this program sleeps. While it is
    /// awake it looks by itself. That is not only simpler: QEMU raises an
    /// interrupt at every single byte that is read or written as long as
    /// there is a reason for one. With a second question of the agent waiting
    /// in the chip, the answer to the first one was 20 times slower.
    struct Serial {
        base: u16,
        /// What the agent will get.
        out: VecDeque<u8>,
        /// Read nothing for now.
        hold: bool,
    }

    impl Serial {
        /// Sets the chip up. Gives the bytes that came before. `None`: this
        /// PC has no such chip. Then every read gives 0xFF, for ever.
        fn start(base: u16) -> Option<(Serial, Vec<u8>)> {
            write(base + SPARE, 0x5A);
            if read(base + SPARE) != 0x5A {
                return None;
            }
            let mut before = Vec::new();
            write(base + ASKS, 0);
            write(base + LINE, 0x80); // set the speed: 115,200
            write(base + DATA, 1);
            write(base + ASKS, 0);
            write(base + LINE, 0x03); // 8 bits, no parity, 1 stop
            write(base + MODEM, 0x0B); // ready lines on, and the interrupt line connected
            // An agent can have sent its first line long before this. Until
            // the buffers are on, the chip holds one byte, and the next one
            // comes a little after it is taken. Switching the buffers on
            // throws away what the chip holds, so first take everything. An
            // agent waits for the answer to its first line, so after a whole
            // line nothing is on its way.
            let mut until = rt::now().0 + QUIET;
            while rt::now().0 < until && before.len() < IN_MOST {
                if read(base + STATE) & HAS_BYTE != 0 {
                    let byte = read(base + DATA);
                    before.push(byte);
                    let whole = byte == b'\n';
                    until = rt::now().0 + if whole { QUIET } else { QUIET_IN_A_LINE };
                }
            }
            write(base + BUFFERS, 0xC1); // on; "bytes came" at 14 of 16
            let serial = Serial {
                base,
                out: VecDeque::new(),
                hold: false,
            };
            Some((serial, before))
        }

        /// Takes the bytes that are there, up to a limit. False: there are more.
        fn pull(&mut self, got: &mut Vec<u8>) -> bool {
            while !self.hold && read(self.base + STATE) & HAS_BYTE != 0 {
                if got.len() == IN_MOST {
                    return false;
                }
                got.push(read(self.base + DATA));
            }
            true
        }

        /// Gives the chip bytes as long as it takes them, up to a limit. False: there are more.
        fn push(&mut self) -> bool {
            for _ in 0..PIECE / ROOM {
                if self.out.is_empty() || read(self.base + STATE) & TAKES == 0 {
                    return true;
                }
                for byte in self.out.drain(..self.out.len().min(ROOM)) {
                    write(self.base + DATA, byte);
                }
            }
            self.out.is_empty()
        }

        /// Before this program sleeps, `on`: the chip wakes it up when bytes
        /// come, or when there is room for those that did not fit. Switching
        /// an interrupt on raises it at once if there is a reason already,
        /// so nothing is missed in between.
        fn ask(&mut self, on: bool) {
            let bytes = if on && !self.hold { ASK_IN } else { 0 };
            let room = if on && !self.out.is_empty() {
                ASK_OUT
            } else {
                0
            };
            write(self.base + ASKS, bytes | room);
        }
    }

    /// The agent of one world: its chip, its server, and what is on the way.
    struct Agent {
        com: Serial,
        mcp: Mcp,
        got: Vec<u8>,
        to_door: VecDeque<Vec<u8>>,
        /// In the middle of a line: until when to look for the rest of it.
        patient: u64,
    }

    impl Agent {
        /// Reads what has come from the agent. False: there is more.
        fn read(&mut self) -> bool {
            let all = self.com.pull(&mut self.got);
            if !self.got.is_empty() {
                self.patient = match self.got.last() {
                    Some(b'\n') => 0,
                    _ => rt::now().0 + PATIENCE,
                };
                let mut todo = Vec::new();
                self.mcp.from_agent(&self.got, &mut todo);
                self.got.clear();
                self.take(todo);
            }
            all
        }

        fn take(&mut self, todo: Vec<Do>) {
            for what in todo {
                match what {
                    Do::ToAgent(line) => self.com.out.extend(line),
                    Do::ToDoor(m) => self.to_door.push_back(m),
                }
            }
        }
    }

    /// Sends the door one message of each agent in turn, as many as fit, so
    /// that no agent can crowd out the other. `turn` is the agent whose
    /// message comes next: the one that did not fit is the first next time.
    fn to_door(agents: &mut [Agent], turn: &mut usize) {
        let mut empty = 0;
        while empty < agents.len() {
            let line = &mut agents[*turn].to_door;
            match line.front().map(|m| rt::send(W_PORT, m)) {
                None => empty += 1,
                Some(Err(FULL)) => return,
                Some(sent) => {
                    if let Err(error) = sent {
                        rt::say(&format!("a message for the door is lost: error {error}"));
                    }
                    line.pop_front();
                    empty = 0;
                }
            }
            *turn = (*turn + 1) % agents.len();
        }
    }

    pub fn main() -> ! {
        let mut agents = Vec::new();
        for (world, (name, base)) in (0..).zip(CHIPS) {
            let Some((com, got)) = Serial::start(base) else {
                rt::say(&format!("there is no {name}: no agent for world {world}"));
                continue;
            };
            rt::say(&format!("{name} is the agent of world {world}"));
            agents.push(Agent {
                com,
                mcp: Mcp::new(world, rt::now().0),
                got,
                to_door: VecDeque::new(),
                patient: 0,
            });
        }
        let (mut message, mut turn) = (Vec::new(), 0);
        loop {
            let mut all = true;
            for agent in &mut agents {
                all &= agent.read();
            }
            // An answer of the door. Only the agent that has asked knows its id.
            while rt::recv(W_PORT, &mut message).is_ok() {
                for agent in &mut agents {
                    let mut todo = Vec::new();
                    agent.mcp.from_door(&message, &mut todo);
                    agent.take(todo);
                }
            }
            to_door(&mut agents, &mut turn);
            let (now, mut mask) = (rt::now().0, DEV0 | DEV1 | msg(W_PORT));
            for agent in &mut agents {
                let waits = !agent.to_door.is_empty();
                if waits {
                    mask |= room(W_PORT);
                }
                // Read no more while the door or the agent does not take what is there.
                agent.com.hold = waits || agent.com.out.len() > OUT_MOST;
                all &= agent.com.push();
                all &= agent.com.hold || agent.patient <= now;
            }
            if all {
                agents.iter_mut().for_each(|agent| agent.com.ask(true));
                rt::wait(mask, NO_LIMIT);
                agents.iter_mut().for_each(|agent| agent.com.ask(false));
            }
        }
    }
}
