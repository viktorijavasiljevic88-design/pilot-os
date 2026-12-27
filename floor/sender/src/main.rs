//! Floor programs 3 to 6, the senders: the thin half.
//!
//! A sender does one job of the door. Then it waits until the door wipes it.
//! So nothing of an exchange, no key and no answer, is still there at the next
//! one. What it does with the bytes is in the library `sender::sendcore`; here
//! are only the wires to the door and to net, and how long it waits.
#![cfg_attr(target_os = "none", no_std, no_main)]

#[cfg(target_os = "none")]
rt::program!(program::main);

/// On an ordinary computer (`cargo test`) there is no program.
#[cfg(not(target_os = "none"))]
fn main() {}

#[cfg(target_os = "none")]
mod program {
    extern crate alloc;

    use ::sender::sendcore::{Gone, Job, Line, Safe};
    use abi::kinds::{net, sender};
    use abi::rec::{COMPLETE, NEVER_LEFT, UNCLEAR};
    use abi::{FULL, MSG_MAX, NO_LIMIT, SENDER, W_NET, W_SENDER, fresh, msg, room};
    use alloc::format;
    use alloc::string::String;
    use alloc::vec::Vec;
    use core::slice;
    use rt::{Get, Put};

    const SECOND: u64 = 1_000_000_000;
    /// So long it may take to find the server and to agree with it on a key.
    const TO_CONNECT: u64 = 20 * SECOND;
    /// So long nothing may come after that.
    const SILENCE: u64 = 120 * SECOND;
    const NONSENSE: &str = "net has said something that makes no sense";
    /// So many bytes at most go into one message.
    const PART_MOST: usize = 16_384;

    /// The crypto libraries take their random bytes from here (crate getrandom).
    #[unsafe(no_mangle)]
    unsafe extern "Rust" fn __getrandom_v03_custom(
        to: *mut u8,
        len: usize,
    ) -> Result<(), getrandom::Error> {
        // SAFETY: the library gives room for `len` bytes. They get a value before they are a slice.
        rt::random(unsafe {
            to.write_bytes(0, len);
            slice::from_raw_parts_mut(to, len)
        });
        Ok(())
    }

    /// The wire to net, and the connection behind it.
    struct Net {
        wire: u32,
        /// The id of the job. What has another one is about an earlier connection.
        id: u32,
        /// So long it still waits, and so long again after each byte.
        left: u64,
        again: u64,
        message: Vec<u8>,
    }

    impl Net {
        /// Waits for `what`, a second at most.
        fn wait(&mut self, what: u64) -> Result<(), Gone> {
            if self.left == 0 {
                return Err(Gone("nothing came from the server in time"));
            }
            let (before, _) = rt::now();
            let news = rt::wait(what | fresh(self.wire), before + self.left.min(SECOND));
            // While the PC is stopped the clock goes on, but no sender runs.
            // So each wait counts as one second at most.
            let took = (rt::now().0 - before).min(SECOND);
            self.left = self.left.saturating_sub(took);
            if news & fresh(self.wire) == 0 {
                Ok(())
            } else {
                Err(Gone("the program for the network was started again"))
            }
        }

        fn send(&mut self, m: &[u8]) -> Result<(), Gone> {
            loop {
                match rt::send(self.wire, m) {
                    Ok(()) => return Ok(()),
                    Err(FULL) => self.wait(room(self.wire))?,
                    Err(_) => return Err(Gone("the wire to net is broken")),
                }
            }
        }

        /// The next message about this connection: its kind and its fields.
        fn next(&mut self) -> Result<(u16, Get<'_>), Gone> {
            loop {
                if rt::recv(self.wire, &mut self.message).is_err() {
                    self.wait(msg(self.wire))?;
                } else if Get::open(&self.message).is_some_and(|(_, id, _)| id == self.id) {
                    break;
                }
            }
            let (kind, _, fields) = Get::open(&self.message).ok_or(Gone(NONSENSE))?;
            Ok((kind, fields))
        }

        /// Asks net for a connection to the server of this job.
        fn open(&mut self, job: &Job) -> Result<(), String> {
            let m = Put::new(net::OPEN, self.id).str(job.host.as_bytes());
            let m = m.u16(job.port).str(job.addr).done();
            let why = match self.send(&m).and_then(|()| self.next()) {
                Ok((net::OPENED, mut fields)) => match (fields.u8(), fields.str(MSG_MAX)) {
                    (Some(1), Some(_)) => return Ok(()),
                    (_, why) => why.unwrap_or(NONSENSE.as_bytes()),
                },
                Ok(_) => NONSENSE.as_bytes(),
                Err(Gone(why)) => why.as_bytes(),
            };
            // net is not trusted, so its words are cut and cleaned.
            let clean = |b: &u8| {
                if (0x20..0x7F).contains(b) {
                    *b as char
                } else {
                    '?'
                }
            };
            let why: String = why.iter().take(100).map(clean).collect();
            Err(format!("no connection to {}: {why}", job.host))
        }
    }

    impl Line for Net {
        fn put(&mut self, b: &[u8]) -> Result<(), Gone> {
            for part in b.chunks(PART_MOST) {
                self.send(&Put::new(net::OUT, self.id).str(part).done())?;
            }
            Ok(())
        }

        fn get(&mut self, to: &mut Vec<u8>) -> Result<bool, Gone> {
            loop {
                match self.next()? {
                    (net::IN, mut fields) => {
                        to.extend_from_slice(fields.str(MSG_MAX).ok_or(Gone(NONSENSE))?)
                    }
                    (net::CLOSED, _) => return Ok(false),
                    _ => continue,
                }
                self.left = self.left.max(self.again);
                return Ok(true);
            }
        }
    }

    /// The door takes every message, sooner or later.
    fn to_door(wire: u32, m: Put) {
        let m = m.done();
        while rt::send(wire, &m) == Err(FULL) {
            rt::wait(room(wire), NO_LIMIT);
        }
    }

    /// Everything up to the first byte of the request.
    fn connect<'a>(
        net: &mut Net,
        fields: Get<'a>,
        machine_key: &[u8; 32],
    ) -> Result<(Job<'a>, Safe), String> {
        let job = Job::read(fields, machine_key, webpki_roots::TLS_SERVER_ROOTS)?;
        net.open(&job)?;
        let safe = Safe::connect(net, &job, rt::now().1)?;
        Ok((job, safe))
    }

    pub fn main() -> ! {
        let info = rt::info();
        let n = info.me - SENDER as u32;
        let (door, wire) = (W_SENDER + n, W_NET + n);
        let mut m = Vec::new();
        while rt::recv(door, &mut m).is_err() {
            rt::wait(msg(door), NO_LIMIT);
        }
        if let Some((sender::JOB, id, fields)) = Get::open(&m) {
            // A new start of net before this job is no news.
            rt::wait(fresh(wire), 0);
            let mut net = Net {
                wire,
                id,
                left: TO_CONNECT,
                again: 0,
                message: Vec::new(),
            };
            let (result, why) = match connect(&mut net, fields, &info.key) {
                Err(why) => (NEVER_LEFT, why),
                Ok((job, safe)) => {
                    (net.left, net.again) = (SILENCE, SILENCE);
                    let mut part = |data: &[u8]| {
                        for data in data.chunks(PART_MOST) {
                            to_door(door, Put::new(sender::PART, id).str(data));
                        }
                    };
                    match safe.exchange(&mut net, &job, &mut part) {
                        Ok(()) => (COMPLETE, String::new()),
                        Err(why) => (UNCLEAR, why),
                    }
                }
            };
            to_door(
                door,
                Put::new(sender::END, id).u8(result).str(why.as_bytes()),
            );
            // If net does not take this, it hears of the end when the door wipes this program.
            let _ = net.send(&Put::new(net::SHUT, id).done());
        }
        loop {
            rt::wait(0, NO_LIMIT);
        }
    }
}
