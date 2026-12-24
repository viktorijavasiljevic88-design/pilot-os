//! Section 7: kernel calls, their errors, the events for WAIT, programs and wires.
//!
//! `syscall` with the number in rax and the arguments in rdi, rsi, rdx. The
//! result is in rax, a second one in rdx. rcx and r11 are lost, all other
//! registers are kept. Only WAIT blocks.

// Kernel calls. Number in rax, arguments in rdi rsi rdx, result in rax (second result in rdx).
pub const SEND: u64 = 1;    pub const RECV: u64 = 2;   pub const WAIT: u64 = 3;
pub const TIME: u64 = 4;    pub const RANDOM: u64 = 5;                                  // everyone
pub const ENTER: u64 = 16;  pub const MAP: u64 = 17;
pub const UNMAP: u64 = 18;  pub const CLEAR: u64 = 19;                                  // worlds
pub const PAUSE: u64 = 32;  pub const TAKE: u64 = 33;
pub const PUT: u64 = 34;    pub const RUN: u64 = 35;                                    // history
pub const RESET: u64 = 40;  pub const LOOK: u64 = 41;                                   // door (LOOK at the gate: screen too)
pub const GO: u64 = 48;     pub const KEY: u64 = 49;                                    // screen
pub const SAY: u64 = 56;                                                                // floor programs
// Errors, in rax.
pub const BAD: i64 = -1;    // a pointer, length or number is not allowed
pub const NO: i64 = -2;     // unknown call, or this caller may not use it
pub const FULL: i64 = -3;   // no room in the queue
pub const EMPTY: i64 = -4;  // nothing there
pub const BIG: i64 = -5;    // your buffer is too small, rdx says how much is needed
pub const STATE: i64 = -6;  // the world is in the wrong state for this
// Why ENTER came back.
pub const SYSCALL: u64 = 1; pub const TIMEUP: u64 = 2; pub const FAULT: u64 = 3; pub const EXC: u64 = 4;
// Events for WAIT.
pub const fn msg(wire: u32) -> u64 { 1 << wire }            // a message is waiting
pub const fn room(wire: u32) -> u64 { 1 << (16 + wire) }    // a longest message fits again
pub const DEV0: u64 = 1 << 32;  pub const DEV1: u64 = 1 << 33;   // device interrupt
pub const KEYS: u64 = 1 << 40;  pub const GATE: u64 = 1 << 41;   // key pressed; gate opened, or F12
pub const BROKE: u64 = 1 << 42;                             // a world broke
pub const fn want(world: u32) -> u64 { 1 << (43 + world) }  // the world could run, but its lease is over
pub const fn fresh(wire: u32) -> u64 { 1 << (48 + wire) }   // the program at the other end was restarted
pub const PUTBACK: u64 = 1 << 62;                           // your memory was put back (worlds, always chosen)
pub const UNTIL: u64 = 1 << 63;                             // the time given to WAIT has come
// Programs and wires.
pub const SCREEN: u8 = 0;   pub const HISTORY: u8 = 1; pub const DOOR: u8 = 2;
pub const SENDER: u8 = 3;   pub const NET: u8 = 7;     pub const PORT: u8 = 8;          // senders are 3 to 6
pub const W_SCREEN: u32 = 0; pub const W_HISTORY: u32 = 1; pub const W_PORT: u32 = 2;   // all three to the door
pub const W_WORLD: u32 = 3;     // 3 and 4: door and world 0, 1
pub const W_SENDER: u32 = 5;    // 5 to 8: door and sender 0 to 3
pub const W_NET: u32 = 9;       // 9 to 12: sender 0 to 3 and net
pub const WORLDS: u32 = 2;      // version 1 has two worlds; code takes the number from here
pub const MSG_MAX: usize = 65_536;
pub const SLICE: u64 = 10_000_000;       // 10 ms
pub const LEASE: u64 = 30_000_000_000;   // 30 s

// The block above is the code of section 7, word for word. What follows are
// the other numbers of that section, which the contract gives in its table
// and its text.
pub const PROGRAMS: u8 = 9;              // section 3: floor programs 0 to 8
pub const WIRES: u32 = 13;               // section 6: wires 0 to 12
pub const QUEUE_BYTES: usize = 131_088;  // section 6: one direction of a wire
pub const MSG_COST: usize = 8;           // section 6: in a queue each message takes 8 bytes and its own length
pub const KEYS_MAX: usize = 64;          // section 6: keyboard codes that can wait; one more is dropped
pub const NO_LIMIT: u64 = u64::MAX;      // WAIT: `until` of all ones = no limit
pub const RANDOM_MAX: usize = 4096;      // RANDOM: len up to 4,096
pub const SAY_MAX: usize = 200;          // SAY: len up to 200
pub const FRAME_ALIGN: u64 = 1024;       // ENTER: the frame offset is a multiple of 1,024
pub const RFLAGS_KEEP: u64 = 0x240DD5;   // ENTER: rflags = (rflags & RFLAGS_KEEP) | RFLAGS_SET
pub const RFLAGS_SET: u64 = 0x202;
// LOOK: what to look at. 0 or 1 = that world, 2 = the network card, 3 = the gate.
pub const LOOK_NET: u64 = 2;    pub const LOOK_GATE: u64 = 3;
// LOOK at a world or at the card: what it writes into `WorldLook.state`.
pub const LOOK_EMPTY: u32 = 0;  pub const LOOK_PAUSED: u32 = 1;
pub const LOOK_RUNNING: u32 = 2; pub const LOOK_BROKEN: u32 = 3;   // 3 also means: fenced off
// LOOK at the gate: `WorldLook.state` is one of these two, and
// `WorldLook.vector` is `stops`, the number of F12 presses since the start.
// The screen may look at the gate too. It gives the `stops` that KEY returned
// in rdx with the key G to GO, which answers STATE if F12 was pressed since.
pub const GATE_CLOSED: u32 = 0; pub const GATE_OPEN: u32 = 1;
/// SAY: the name in front of each line on COM1, by program number. The same
/// names stand in the `MEM` lines of the kernel (section 4).
pub const SAY_NAMES: [&str; PROGRAMS as usize] =
    ["screen", "history", "door", "sender 0", "sender 1", "sender 2", "sender 3", "net", "port"];

// Two longest messages fill a queue exactly (section 6).
const _: () = assert!(QUEUE_BYTES == 2 * (MSG_COST + MSG_MAX));
