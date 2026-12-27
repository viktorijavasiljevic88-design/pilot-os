//! Floor program 7, net: the thin half.
//!
//! It connects the library `net::stack` with the network card and with the
//! wires of the senders. It is not trusted. It sees the names of servers, how
//! much goes there and when, and encrypted bytes.
//!
//! It is a program behind the gate (7.2): while the PC is stopped it does not
//! run, so nothing new leaves. What the card has already got can still leave.
#![cfg_attr(target_os = "none", no_std, no_main)]

#[cfg(target_os = "none")]
extern crate alloc;

#[cfg(target_os = "none")]
rt::program!(program::main);

/// On an ordinary computer (`cargo test`) there is no program.
#[cfg(not(target_os = "none"))]
fn main() {}

#[cfg(target_os = "none")]
mod card;

#[cfg(target_os = "none")]
mod program {
    use crate::card::Card;
    use ::net::stack::{SENDERS, Stack, Wires};
    use abi::kinds::net;
    use abi::{DEV0, NO_LIMIT, W_NET, fresh, msg, room};
    use alloc::format;
    use alloc::vec::Vec;
    use rt::Get;

    const MS: u64 = 1_000_000;
    /// So often it looks whether the card still works, if nothing else happens.
    const LOOK: u64 = 5000 * MS;

    struct Kernel;

    impl Wires for Kernel {
        fn send(&mut self, n: usize, m: &[u8]) -> bool {
            rt::send(W_NET + n as u32, m).is_ok()
        }

        fn recv(&mut self, n: usize, to: &mut Vec<u8>) -> bool {
            let wire = W_NET + n as u32;
            let came = rt::recv(wire, to).is_ok();
            if came && Get::open(to).is_some_and(|(kind, ..)| kind == net::OPEN) {
                // If this sender was started again, it was before it said
                // this. So that is no news any more.
                rt::wait(fresh(wire), 0);
            }
            came
        }
    }

    pub fn main() -> ! {
        // SAFETY: the kernel promises this to the program of the card (5.2, 5.5).
        let mut card = match unsafe { Card::start(rt::info()) } {
            Ok(card) => card,
            Err(why) => {
                rt::say(&format!("the network card cannot be used: {why}"));
                loop {
                    rt::wait(0, NO_LIMIT);
                }
            }
        };
        let (mut random, mac) = ([0; 8], card.mac);
        rt::random(&mut random);
        let random = u64::from_le_bytes(random);
        let mut stack = Stack::new(&mut card, mac, random, rt::now().0);
        loop {
            let wish = stack.turn(rt::now().0, &mut card, &mut Kernel);
            card.ring();
            let mut events = DEV0;
            for (n, wire) in (0..SENDERS).zip(W_NET..) {
                events |= fresh(wire);
                events |= if wish.msg[n] { msg(wire) } else { 0 };
                events |= if wish.room[n] { room(wire) } else { 0 };
            }
            let now = rt::now().0;
            let mut until = wish.until.unwrap_or(NO_LIMIT).min(now + LOOK);
            if !card.has_free() {
                // Nobody tells when a packet has left, so it looks again.
                until = until.max(now + MS);
            }
            let news = rt::wait(events, until);
            if news == 0 && card.is_broken() {
                // The kernel sets up the card anew and starts this program again.
                panic!("the network card has stopped working");
            }
            for (n, wire) in (0..SENDERS).zip(W_NET..) {
                if news & fresh(wire) != 0 {
                    stack.fresh(n);
                }
            }
        }
    }
}
