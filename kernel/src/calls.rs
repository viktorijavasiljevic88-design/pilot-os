//! The kernel calls of floor programs (section 7).
//!
//! Number in rax, arguments in rdi, rsi, rdx; result in rax, a second one in
//! rdx. A pointer range that is not fully mapped (or not writable, for
//! results) gives BAD, and then nothing has happened. Only WAIT blocks.

use crate::console::Plain;
use crate::kernel::Kernel;
use crate::mem::{self, Checked};
use crate::program::{NAMES, RAX, RDI, RDX, RSI, State};
use crate::wire::{Who, end_of};
use crate::{cpu, println, stop};
use abi::{
    BAD, BIG, DOOR, EMPTY, FULL, GATE, GATE_CLOSED, GATE_OPEN, LOOK_GATE, MSG_MAX, NO, PORT,
    RANDOM_MAX, SAY_MAX, SCREEN, SENDER, STATE, UNTIL, WorldLook,
};

/// What a call answers: rax, and rdx if the call has a second result.
type Answer = (u64, Option<u64>);

fn fine(result: u64) -> Answer {
    (result, None)
}

fn error(code: i64) -> Answer {
    (code as u64, None)
}

/// One call of the program `me`. Its registers are already saved.
pub fn call(k: &mut Kernel, me: usize, now: u64) {
    let regs = &k.programs[me].regs.gpr;
    let (number, a, b, c) = (regs[RAX], regs[RDI], regs[RSI], regs[RDX]);
    let (screen, door) = (me == SCREEN as usize, me == DOOR as usize);
    let answer = match number {
        abi::SEND => send(k, me, a, b, c),
        abi::RECV => recv(k, me, a, b, c),
        abi::WAIT => match wait(k, me, a, b, now) {
            Some(events) => fine(events),
            None => return, // it sleeps; the call runs again later
        },
        abi::TIME => (now, Some(k.chips.add_for_1970)),
        abi::RANDOM => random(k, me, a, b),
        abi::SAY => say(k, me, a, b),
        abi::KEY if screen => match k.keys.pop() {
            Some((code, stops)) => (code as u64, Some(stops as u64)),
            None => error(EMPTY),
        },
        abi::GO if screen => go(k, a),
        abi::LOOK if screen || door => look(k, me, a, b),
        abi::RESET if door && (SENDER as u64..=PORT as u64).contains(&a) => {
            k.reset(a as usize);
            fine(0)
        }
        // An unknown number, or a call that is not yours. The calls of
        // worlds (16 to 19) and of history (32 to 35) come with the worlds.
        _ => error(NO),
    };
    let regs = &mut k.programs[me].regs.gpr;
    regs[RAX] = answer.0;
    if let Some(second) = answer.1 {
        regs[RDX] = second;
    }
}

/// Checks a pointer of the program `me`.
fn check(k: &Kernel, me: usize, start: u64, len: u64, write: bool) -> Option<Checked> {
    mem::check(k.programs[me].cr3, start, len, write)
}

fn send(k: &mut Kernel, me: usize, wire: u64, from: u64, len: u64) -> Answer {
    let Some(mine) = end_of(wire, Who::Program(me as u8)) else {
        return error(NO);
    };
    if len == 0 || len > MSG_MAX as u64 {
        return error(BAD);
    }
    let Some(message) = check(k, me, from, len, false) else {
        return error(BAD);
    };
    let queue = &mut k.wires[wire as usize].queue[mine];
    if !queue.fits(len as usize) {
        return error(FULL);
    }
    // All or nothing: from here on nothing can fail.
    queue.begin(len as usize);
    for (piece, len) in message.pieces() {
        // SAFETY: `check` found these bytes readable, and the message fits.
        unsafe { queue.add(piece, len) };
    }
    fine(0)
}

fn recv(k: &mut Kernel, me: usize, wire: u64, to: u64, room: u64) -> Answer {
    let Some(mine) = end_of(wire, Who::Program(me as u8)) else {
        return error(NO);
    };
    // Section 7, RECV: of the room, at most the first MSG_MAX bytes are
    // checked and written, because no message is longer. The room can be
    // any number, so checking all of it could take for ever (7.3).
    let room_checked = room.min(MSG_MAX as u64);
    #[cfg(not(feature = "bad_copy"))]
    let space = check(k, me, to, room_checked, true);
    #[cfg(feature = "bad_copy")]
    let space = mem::unchecked(k.programs[me].cr3, to, room_checked);
    let Some(space) = space else {
        return error(BAD);
    };
    let queue = &mut k.wires[wire as usize].queue[1 - mine];
    let Some(len) = queue.first() else {
        return error(EMPTY);
    };
    if len as u64 > room {
        return (BIG as u64, Some(len as u64)); // the message stays
    }
    queue.open();
    let mut left = len;
    for (piece, piece_len) in space.pieces() {
        if left == 0 {
            break;
        }
        let now = piece_len.min(left);
        // SAFETY: `check` found these bytes writable; `now` bytes of the message are left.
        unsafe { queue.take(piece, now) };
        left -= now;
    }
    fine(len as u64)
}

/// WAIT: returns the chosen events that are true, or `None` if the program
/// now sleeps. `UNTIL` is true when the time given has come.
// Section 7, WAIT: the wait always ends when the time has come, and UNTIL
// is in the result only if it was chosen. So `WAIT(0, t)` sleeps until `t`
// and returns 0.
fn wait(k: &mut Kernel, me: usize, mask: u64, until: u64, now: u64) -> Option<u64> {
    let late = now >= until; // "no limit" is all ones and never comes
    let chosen = (k.signals(me) | if late { UNTIL } else { 0 }) & mask;
    let program = &mut k.programs[me];
    program.used = 0;
    if chosen != 0 || late {
        // Remembered events are returned once.
        program.events &= !chosen;
        return Some(chosen);
    }
    // While it sleeps, its saved registers are those from before the
    // `syscall` instruction (2 bytes): WAIT simply runs again when something
    // happens. rax still holds the number of WAIT, rdi and rsi its arguments.
    (program.state, program.mask, program.until) = (State::Waiting, mask, until);
    program.regs.rip -= 2;
    None
}

fn random(k: &mut Kernel, me: usize, to: u64, len: u64) -> Answer {
    if len > RANDOM_MAX as u64 {
        return error(BAD);
    }
    let Some(space) = check(k, me, to, len, true) else {
        return error(BAD);
    };
    for (piece, len) in space.pieces() {
        for at in (0..len).step_by(8) {
            // The processor may have no number ready; it never takes long.
            let Some(number) = (0..100).find_map(|_| cpu::rdrand()) else {
                stop!("the processor gives no random numbers");
            };
            // SAFETY: `check` found these bytes writable.
            unsafe {
                piece
                    .add(at)
                    .copy_from_nonoverlapping(number.to_le_bytes().as_ptr(), (len - at).min(8))
            };
        }
    }
    fine(0)
}

fn say(k: &mut Kernel, me: usize, from: u64, len: u64) -> Answer {
    if len > SAY_MAX as u64 {
        return error(BAD);
    }
    let Some(text) = check(k, me, from, len, false) else {
        return error(BAD);
    };
    let mut line = [0u8; SAY_MAX];
    text.read(&mut line[..len as usize]);
    // Section 7, SAY: a line break or another odd byte is written as `\x`
    // and two hex digits, see `Plain`. A length of 0 gives an empty text.
    println!("{}: {}", NAMES[me], Plain(&line[..len as usize]));
    fine(0)
}

/// GO: the gate opens, unless F12 was pressed since the key G that came with `stops`.
// GATE is raised for the screen and the door (section 7, WAIT), the two
// programs that act on it: here when the gate opens, and at every F12.
fn go(k: &mut Kernel, stops: u64) -> Answer {
    let was_open = k.gate.open;
    if !k.gate.go(stops) {
        return error(STATE);
    }
    if !was_open {
        k.raise(SCREEN, GATE);
        k.raise(DOOR, GATE);
    }
    fine(0)
}

/// LOOK at the gate: state 1 open, 0 closed; `vector` = `stops`.
fn look(k: &mut Kernel, me: usize, what: u64, to: u64) -> Answer {
    if what != LOOK_GATE {
        // LOOK at a world (0, 1) or at the network card (2) comes with them.
        // Until then it is a call that nobody has: NO. It must not answer
        // "Empty", which a later builder could take for the real thing.
        return error(if what < LOOK_GATE { NO } else { BAD });
    }
    let Some(space) = check(k, me, to, size_of::<WorldLook>() as u64, true) else {
        return error(BAD);
    };
    let state = if k.gate.open { GATE_OPEN } else { GATE_CLOSED };
    let mut look = [0u8; size_of::<WorldLook>()];
    look[..4].copy_from_slice(&state.to_le_bytes());
    look[4..8].copy_from_slice(&k.gate.stops.to_le_bytes());
    space.write(&look);
    fine(0)
}
