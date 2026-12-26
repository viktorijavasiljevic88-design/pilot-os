//! The kernel calls (section 7).
//!
//! Number in rax, arguments in rdi, rsi, rdx; result in rax, a second one in
//! rdx. A pointer range that is not fully mapped (or not writable, for
//! results) gives BAD, and then nothing has happened. Only WAIT blocks.

use crate::console::Plain;
use crate::kernel::Kernel;
use crate::mem::{self, Checked};
use crate::program::{NAMES, RAX, RDI, RDX, RSI, State};
use crate::wire::{ENDS, Queue, Who, end_of};
use crate::world::TIME_IS_UP;
use crate::{cpu, println, stop};
use abi::{
    BAD, BIG, DOOR, EMPTY, FULL, GATE, GATE_CLOSED, GATE_OPEN, HISTORY, LOOK_BROKEN, LOOK_EMPTY,
    LOOK_GATE, LOOK_PAUSED, LOOK_RUNNING, MAP_MAX, MAX_SPACES, MSG_MAX, MapEntry, NO, PAGE, PORT,
    PUTBACK, RANDOM_MAX, SAY_MAX, SCREEN, SENDER, STATE, UNTIL, USER_TOP, WorldLook, WorldRegs,
};

/// What a call answers: rax, and rdx if the call has a second result.
type Answer = (u64, Option<u64>);

fn fine(result: u64) -> Answer {
    (result, None)
}

fn error(code: i64) -> Answer {
    (code as u64, None)
}

/// One call of `me`. Its registers are already saved.
pub fn call(k: &mut Kernel, me: Who, now: u64) {
    let regs = &k.regs(me).gpr;
    let (number, a, b, c) = (regs[RAX], regs[RDI], regs[RSI], regs[RDX]);
    let answer = match number {
        abi::SEND => send(k, me, a, b, c),
        abi::RECV => recv(k, me, a, b, c),
        abi::WAIT => match wait(k, me, a, b, now) {
            Some(events) => fine(events),
            None => return, // it sleeps; the call runs again later
        },
        abi::TIME => (now, Some(k.chips.add_for_1970)),
        abi::RANDOM => random(k, me, a, b),
        _ => match me {
            Who::Program(id) => of_program(k, id, number, a, b, c, now),
            Who::World(w) => match of_world(k, w as usize, number, a, b, c, now) {
                Some(answer) => answer,
                None => return,
            },
        },
    };
    let regs = &mut k.regs(me).gpr;
    regs[RAX] = answer.0;
    if let Some(second) = answer.1 {
        regs[RDX] = second;
    }
}

/// The calls that belong to certain floor programs.
fn of_program(k: &mut Kernel, id: u8, number: u64, a: u64, b: u64, c: u64, now: u64) -> Answer {
    let me = Who::Program(id);
    match (number, id) {
        (abi::SAY, _) => say(k, me, a, b),
        (abi::KEY, SCREEN) => match k.keys.pop() {
            Some((code, stops)) => (code as u64, Some(stops as u64)),
            None => error(EMPTY),
        },
        (abi::GO, SCREEN) => go(k, a),
        (abi::LOOK, SCREEN | DOOR) => look(k, id, a, b),
        (abi::RESET, DOOR) if (SENDER as u64..=PORT as u64).contains(&a) => {
            k.reset(a as usize);
            fine(0)
        }
        (abi::PAUSE..=abi::RUN, HISTORY) => of_history(k, number, a, b, c, now),
        // An unknown number, or a call that is not yours.
        _ => error(NO),
    }
}

/// Checks a pointer of `me`.
fn check(k: &Kernel, me: Who, start: u64, len: u64, write: bool) -> Option<Checked> {
    mem::check(k.memory(me), start, len, write)
}

/// The bytes of one of the plain structures that the kernel shares with programs.
fn bytes_of<T>(value: &T) -> &[u8] {
    // SAFETY: only called with structures of `abi` that are plain numbers without gaps.
    unsafe { core::slice::from_raw_parts((&raw const *value).cast(), size_of::<T>()) }
}

// --- the calls of a world --------------------------------------------------------

/// ENTER, MAP, UNMAP and CLEAR of world `w`. `None` = ENTER gives its answer
/// itself, when the Linux program stops (`Kernel::leave`).
fn of_world(
    k: &mut Kernel,
    w: usize,
    number: u64,
    a: u64,
    b: u64,
    c: u64,
    now: u64,
) -> Option<Answer> {
    let space = a as usize;
    Some(match number {
        abi::ENTER if k.enter(w, a, b, c, now) => return None,
        abi::ENTER => error(BAD),
        abi::MAP..=abi::CLEAR if a >= MAX_SPACES as u64 => error(BAD),
        abi::MAP => map(k, w, space, b, c),
        abi::UNMAP => {
            let end = c.checked_mul(PAGE).and_then(|len| b.checked_add(len));
            match end {
                Some(end) if end <= USER_TOP && b.is_multiple_of(PAGE) => {
                    k.worlds[w].unmap(space, b, end);
                    fine(0)
                }
                _ => error(BAD),
            }
        }
        abi::CLEAR => {
            k.worlds[w].clear(space);
            fine(0)
        }
        _ => error(NO),
    })
}

/// MAP: gives the number of entries done.
fn map(k: &mut Kernel, w: usize, space: usize, from: u64, count: u64) -> Answer {
    const LEN: usize = size_of::<MapEntry>();
    if count == 0 || count > MAP_MAX as u64 {
        return error(BAD);
    }
    let Some(list) = check(k, Who::World(w as u8), from, count * LEN as u64, false) else {
        return error(BAD);
    };
    let mut entries = [0u8; MAP_MAX * LEN];
    list.read(&mut entries[..count as usize * LEN]);
    for done in 0..count as usize {
        // SAFETY: 16 bytes of the list above; any bytes are a valid `MapEntry`.
        let at = unsafe { entries.as_ptr().add(done * LEN) };
        // SAFETY: as above.
        let entry = unsafe { at.cast::<MapEntry>().read_unaligned() };
        if !checks::may_map(k.worlds[w].pages.count(), &entry) {
            // The first bad entry ends the list. If it is the very first, all of it is BAD.
            return if done == 0 {
                error(BAD)
            } else {
                fine(done as u64)
            };
        }
        if !k.worlds[w].map(space, &entry, k.top) {
            return fine(done as u64); // the page tables are used up
        }
    }
    fine(count)
}

// --- the calls of history --------------------------------------------------------

/// PAUSE, TAKE, PUT and RUN of world `a`.
// CONTRACT? The table of section 7 does not say what a number that is no
// world gives. Reading: BAD, "a number is not allowed". So does PUT into a
// world that has no memory in this image; such a world stays Empty.
fn of_history(k: &mut Kernel, number: u64, a: u64, b: u64, c: u64, now: u64) -> Answer {
    let mine = k.memory(Who::Program(HISTORY));
    if number == abi::PAUSE && a < k.worlds.len() as u64 {
        k.leave(a as usize, TIME_IS_UP); // an ENTER in progress comes back
    }
    let Some(world) = k.worlds.get_mut(a as usize) else {
        return error(BAD);
    };
    match (number, world.state) {
        (abi::PAUSE, LOOK_PAUSED | LOOK_RUNNING | LOOK_BROKEN) => {
            world.pause();
            fine(world.ran as u64)
        }
        (abi::TAKE, LOOK_PAUSED | LOOK_BROKEN) => {
            let pages = world.pages;
            let to = (
                mem::check(mine, b, size_of::<WorldRegs>() as u64, true),
                mem::check(mine, c, pages.marks().len() as u64, true),
            );
            let (Some(to_regs), Some(to_marks)) = to else {
                return error(BAD);
            };
            world.collect();
            to_regs.write(bytes_of(&world.regs));
            to_marks.write(pages.marks());
            let count = pages.count_marks();
            pages.forget_marks();
            world.ran = false;
            fine(count as u64)
        }
        (abi::PUT, LOOK_EMPTY | LOOK_PAUSED | LOOK_BROKEN) => {
            let from = mem::check(mine, b, size_of::<WorldRegs>() as u64, false);
            // A world without memory is not in this build. Nothing can be put into it.
            let Some(from) = from.filter(|_| world.pages.count() > 0) else {
                return error(BAD);
            };
            let mut regs = [0u8; size_of::<WorldRegs>()];
            from.read(&mut regs);
            // SAFETY: as many bytes as the structure has, and any bytes are valid in it.
            let regs = unsafe { regs.as_ptr().cast::<WorldRegs>().read_unaligned() };
            if !world.put(&regs) {
                return error(BAD);
            }
            // What was on its way belongs to another time: the world's wire is empty.
            for (wire, ends) in k.wires.iter_mut().zip(ENDS) {
                if ends.contains(&Who::World(a as u8)) {
                    wire.queue.iter_mut().for_each(Queue::clear);
                }
            }
            fine(0)
        }
        (abi::RUN, LOOK_PAUSED) => match world.run(b, now) {
            true => fine(0),
            false => error(BAD),
        },
        _ => error(STATE),
    }
}

// --- the calls of everyone --------------------------------------------------------

fn send(k: &mut Kernel, me: Who, wire: u64, from: u64, len: u64) -> Answer {
    let Some(mine) = end_of(wire, me) else {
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

fn recv(k: &mut Kernel, me: Who, wire: u64, to: u64, room: u64) -> Answer {
    let Some(mine) = end_of(wire, me) else {
        return error(NO);
    };
    // Section 7, RECV: of the room, at most the first MSG_MAX bytes are
    // checked and written, because no message is longer. The room can be
    // any number, so checking all of it could take for ever (7.3).
    let room_checked = room.min(MSG_MAX as u64);
    #[cfg(not(feature = "bad_copy"))]
    let space = check(k, me, to, room_checked, true);
    #[cfg(feature = "bad_copy")]
    let space = mem::unchecked(k.memory(me), to, room_checked);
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
    let (mut left, mut pieces) = (len, space.pieces());
    // Not one page more than the message needs: a page of a world that
    // `pieces` comes to is marked as written.
    while left > 0
        && let Some((piece, piece_len)) = pieces.next()
    {
        let now = piece_len.min(left);
        // SAFETY: `check` found these bytes writable; `now` bytes of the message are left.
        unsafe { queue.take(piece, now) };
        left -= now;
    }
    fine(len as u64)
}

/// WAIT: returns the chosen events that are true, or `None` if the caller
/// now sleeps. `UNTIL` is true when the time given has come.
// Section 7, WAIT: the wait always ends when the time has come, and UNTIL
// is in the result only if it was chosen. So `WAIT(0, t)` sleeps until `t`
// and returns 0.
fn wait(k: &mut Kernel, me: Who, mask: u64, until: u64, now: u64) -> Option<u64> {
    let late = now >= until; // "no limit" is all ones and never comes
    let always = if let Who::World(_) = me { PUTBACK } else { 0 };
    let chosen = (k.signals(me) | if late { UNTIL } else { 0 }) & (mask | always);
    let events = match me {
        Who::Program(id) => {
            let program = &mut k.programs[id as usize];
            program.used = 0;
            &mut program.events
        }
        Who::World(w) => &mut k.worlds[w as usize].events,
    };
    if chosen != 0 || late {
        // Remembered events are returned once.
        *events &= !chosen;
        return Some(chosen);
    }
    // While it sleeps, its saved registers are those from before the
    // `syscall` instruction (2 bytes): WAIT simply runs again when something
    // happens. rax still holds the number of WAIT, rdi and rsi its arguments.
    match me {
        Who::Program(id) => {
            let program = &mut k.programs[id as usize];
            (program.state, program.mask, program.until) = (State::Waiting, mask, until);
        }
        Who::World(w) => {
            let world = &mut k.worlds[w as usize];
            (world.waiting, world.mask, world.until) = (true, mask, until);
        }
    }
    k.regs(me).rip -= 2;
    None
}

fn random(k: &mut Kernel, me: Who, to: u64, len: u64) -> Answer {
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

fn say(k: &mut Kernel, me: Who, from: u64, len: u64) -> Answer {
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
    if let Who::Program(id) = me {
        println!("{}: {}", NAMES[id as usize], Plain(&line[..len as usize]));
    }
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

/// LOOK at the gate (state 1 open, 0 closed; `vector` = `stops`), or, for the
/// door only, at a world.
fn look(k: &mut Kernel, id: u8, what: u64, to: u64) -> Answer {
    let found = match k.worlds.get(what as usize) {
        Some(world) if id == DOOR => world.look(),
        None if what == LOOK_GATE => WorldLook {
            state: if k.gate.open { GATE_OPEN } else { GATE_CLOSED },
            vector: k.gate.stops,
            error: 0,
            addr: 0,
            rip: 0,
        },
        // LOOK at the network card (2) comes with it. Until then it is a call
        // that nobody has: NO. So is LOOK at a world for the screen.
        _ => return error(if what < LOOK_GATE { NO } else { BAD }),
    };
    let Some(space) = check(k, Who::Program(id), to, size_of::<WorldLook>() as u64, true) else {
        return error(BAD);
    };
    space.write(bytes_of(&found));
    fine(0)
}
