//! Floor program 8, the agent's port (contract, section 12): the thin half.
//!
//! COM3 is the agent of world 0. This program moves bytes between the serial
//! chip and the library `port::mcp`, and messages between the library and the
//! door. Every decision is in the library, which is tested on an ordinary
//! computer.
//!
//! Not COM2: the firmware of the PC reads and writes that one before the boot
//! program runs. An agent that speaks early would type into its menus.
//!
//! The port is a program behind the gate (7.2). While the PC is stopped it
//! does not run, so nothing is read and nothing is answered. The bytes of the
//! agent wait in the chip and in front of it.
//!
//! NOT BUILT: COM4, the agent of world 1, because no image has a world 1 yet.
#![cfg_attr(target_os = "none", no_std, no_main)]

#[cfg(target_os = "none")]
rt::program!(program::main);

/// On an ordinary computer (`cargo test`) there is no program.
#[cfg(not(target_os = "none"))]
fn main() {}

#[cfg(target_os = "none")]
mod program {
    extern crate alloc;

    use abi::{DEV0, FULL, NO_LIMIT, W_PORT, msg, room};
    use alloc::collections::VecDeque;
    use alloc::format;
    use alloc::vec::Vec;
    use core::arch::asm;
    use port::mcp::{Do, Mcp};

    /// The world whose agent sits on COM3, and the first I/O port of COM3.
    const WORLD: u8 = 0;
    const COM3: u16 = 0x3E8;

    // The registers of the serial chip (16550), counted from its first port.
    const DATA: u16 = 0; // read and write a byte
    const ASKS: u16 = 1; // which interrupts it may raise
    const WHY: u16 = 2; // read: why it raised one; write: its buffers
    const LINE: u16 = 3;
    const MODEM: u16 = 4;
    const STATE: u16 = 5;
    const MODEM_STATE: u16 = 6;
    // Bits of these registers.
    const ASK_IN: u8 = 1; // "bytes came"
    const ASK_OUT: u8 = 2; // "there is room for more bytes"
    const HAS_BYTE: u8 = 1; // in STATE
    const TAKES: u8 = 0x20; // in STATE: it can take ROOM more bytes
    /// The chip takes this many bytes at once when it has room.
    const ROOM: usize = 16;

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
        // SAFETY: the kernel lets this program, and only this one, use COM3 (section 6).
        unsafe { asm!("out dx, al", in("dx") port, in("al") value, options(nomem, nostack)) };
    }

    fn read(port: u16) -> u8 {
        let value;
        // SAFETY: as in `write`.
        unsafe { asm!("in al, dx", in("dx") port, out("al") value, options(nomem, nostack)) };
        value
    }

    /// One serial chip.
    struct Serial {
        base: u16,
        /// What the agent will get.
        out: VecDeque<u8>,
        /// The interrupts that are on now.
        asks: u8,
        /// Read nothing for now.
        hold: bool,
    }

    impl Serial {
        /// Sets the chip up. Gives the bytes that came before.
        fn start(base: u16) -> (Serial, Vec<u8>) {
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
            write(base + WHY, 0xC1); // buffers on; "bytes came" at 14 of 16
            let serial = Serial {
                base,
                out: VecDeque::new(),
                asks: 0,
                hold: false,
            };
            (serial, before)
        }

        /// Does what the chip asks for, until it asks for nothing more. Only
        /// then does its line go down, and only a line that goes up again
        /// gives the next interrupt. False: it stopped before that, because
        /// `got` is full. Then nobody may wait for an interrupt.
        fn serve(&mut self, got: &mut Vec<u8>) -> bool {
            while got.len() < IN_MOST {
                match read(self.base + WHY) & 0x0F {
                    // Bytes came, or a few have waited for a while.
                    0x04 | 0x0C => {
                        while read(self.base + STATE) & HAS_BYTE != 0 {
                            got.push(read(self.base + DATA));
                        }
                    }
                    // There is room for more bytes.
                    0x02 => self.push(),
                    0x06 => drop(read(self.base + STATE)), // a broken byte: the line is no JSON then
                    0x00 => drop(read(self.base + MODEM_STATE)),
                    _ => return true, // bit 0 is set: it asks for nothing
                }
            }
            false
        }

        /// Gives the chip bytes as long as it takes them. Only when it is
        /// full does its interrupt say when there is room again: asked for
        /// every byte, that interrupt alone would cost most of the time.
        fn push(&mut self) {
            while !self.out.is_empty() && read(self.base + STATE) & TAKES != 0 {
                for byte in self.out.drain(..self.out.len().min(ROOM)) {
                    write(self.base + DATA, byte);
                }
            }
            self.ask();
        }

        /// Switches on the interrupts that are wanted now. Switching one on
        /// raises it at once if there is something to do.
        fn ask(&mut self) {
            let mut asks = 0;
            if !self.hold {
                asks |= ASK_IN;
            }
            if !self.out.is_empty() {
                asks |= ASK_OUT;
            }
            if asks != self.asks {
                write(self.base + ASKS, asks);
                self.asks = asks;
            }
        }
    }

    pub fn main() -> ! {
        let (mut com, before) = Serial::start(COM3);
        let mut mcp = Mcp::new(WORLD);
        let (mut got, mut todo) = (before, Vec::new());
        let mut to_door: VecDeque<Vec<u8>> = VecDeque::new();
        let mut message = Vec::new();
        // In the middle of a line: until when to look for the rest of it.
        let mut patient = 0;
        rt::say("COM3 is the agent of world 0");
        loop {
            // From the agent.
            let all = com.serve(&mut got);
            if !got.is_empty() {
                patient = match got.last() {
                    Some(b'\n') => 0,
                    _ => rt::now().0 + PATIENCE,
                };
                mcp.from_agent(&got, &mut todo);
                got.clear();
            }
            // From the door.
            while rt::recv(W_PORT, &mut message).is_ok() {
                mcp.from_door(&message, &mut todo);
            }
            for what in todo.drain(..) {
                match what {
                    Do::ToAgent(line) => com.out.extend(line),
                    Do::ToDoor(m) => to_door.push_back(m),
                }
            }
            // To the door. A message that does not fit waits until there is room.
            while let Some(m) = to_door.front() {
                match rt::send(W_PORT, m) {
                    Err(FULL) => break,
                    Err(error) => {
                        rt::say(&format!("a message for the door is lost: error {error}"))
                    }
                    Ok(()) => {}
                }
                to_door.pop_front();
            }
            // Read no more while the door or the agent does not take what is there.
            com.hold = !to_door.is_empty() || com.out.len() > OUT_MOST;
            com.push();
            if !all || !com.hold && patient > 0 && rt::now().0 < patient {
                continue;
            }
            patient = 0;
            let mut mask = DEV0 | msg(W_PORT);
            if !to_door.is_empty() {
                mask |= room(W_PORT);
            }
            rt::wait(mask, NO_LIMIT);
        }
    }
}
