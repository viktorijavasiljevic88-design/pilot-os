//! Section 11: the kind of every message.
//!
//! Every message is `kind u16, zero u16, id u32`, then its fields one after
//! another without gaps. `rt::Put` builds one and `rt::Get` reads one. The
//! same name can stand for two kinds (PART, END, BACK, CLEAR), so each pair of
//! programs has its own module here.

/// Bytes of a message before its fields: kind, zero, id.
pub const HEAD: usize = 8;

/// Door and history, wire 1.
pub mod history {
    pub const LOG: u16 = 0x0101;      pub const LOGGED: u16 = 0x0181;
    pub const SAVE: u16 = 0x0102;     pub const SAVED: u16 = 0x0182;
    pub const BACK: u16 = 0x0103;     pub const BACKED: u16 = 0x0183;
    pub const REPLAY: u16 = 0x0105;   pub const RECORDS: u16 = 0x0185;
    pub const HOLD: u16 = 0x0106;     pub const HELD: u16 = 0x0186;
    pub const FAILED: u16 = 0x018F;
}

/// Door and world, wires 3 and 4.
pub mod world {
    pub const PLACES: u16 = 0x0201;   pub const HELLO: u16 = 0x0281;
    pub const CALL: u16 = 0x0202;     pub const DONE: u16 = 0x0282;
    pub const PART: u16 = 0x0203;     pub const ASK: u16 = 0x0283;
    pub const END: u16 = 0x0204;      pub const GONE: u16 = 0x0284;
    pub const OWN: u16 = 0x0205;
}

/// What became of a request that the door answers itself (10.5): in OWN, and
/// under the result of the step whose command asked.
pub mod fate {
    pub const HELD: u8 = 1;           pub const REFUSED: u8 = 2;
    pub const LOOKS_LIKE: u8 = 3;     pub const DONE: u8 = 4;
    pub const NEVER_LEFT: u8 = 5;     pub const UNCLEAR: u8 = 6;
}

/// Door and sender, wires 5 to 8.
pub mod sender {
    pub const JOB: u16 = 0x0301;      pub const PART: u16 = 0x0381;
    pub const END: u16 = 0x0382;
}

/// Sender and net, wires 9 to 12.
pub mod net {
    pub const OPEN: u16 = 0x0401;     pub const OPENED: u16 = 0x0481;
    pub const OUT: u16 = 0x0402;      pub const IN: u16 = 0x0482;
    pub const SHUT: u16 = 0x0403;     pub const CLOSED: u16 = 0x0483;
}

/// Door and screen, wire 0.
pub mod screen {
    pub const STRIP: u16 = 0x0501;    pub const RELEASE: u16 = 0x0581;
    pub const PAGE: u16 = 0x0502;     pub const DROP: u16 = 0x0582;
    pub const CARD: u16 = 0x0503;     pub const SHOW: u16 = 0x0583;
    pub const GOOK: u16 = 0x0504;     pub const SETKEY: u16 = 0x0585;
    pub const SAID: u16 = 0x0505;     pub const CLEAR: u16 = 0x0586;
    pub const PLACE: u16 = 0x0506;    pub const BACKTO: u16 = 0x0587;
    pub const WANTGO: u16 = 0x0588;
}

/// Door and port, wire 2.
pub mod port {
    pub const REPLY: u16 = 0x0601;    pub const TOOL: u16 = 0x0681;
}

/// What a REPLY says. The door gives the facts, numbers and texts, and the port
/// makes the words from them. The table in section 11 has the facts of each.
pub mod say {
    // The answers of a tool that has done its work.
    pub const RESULT: u16 = 1;           pub const STATUS: u16 = 2;
    pub const STEPS: u16 = 3;            pub const BACK: u16 = 4;
    pub const SEND: u16 = 5;             pub const SENDS: u16 = 6;
    // Errors.
    pub const FAILED: u16 = 11;          pub const NO_WORLD: u16 = 12;
    pub const TOO_MANY_STEPS: u16 = 13;  pub const TOO_MANY_BACKS: u16 = 14;
    pub const NO_ANSWER: u16 = 15;       pub const NO_HELLO: u16 = 16;
    pub const ANEW: u16 = 17;            pub const NEWS: u16 = 18;
    pub const STOPPED_IN_LINE: u16 = 19; pub const STOPPED_WHILE_IT_RAN: u16 = 20;
    pub const BACK_IN_LINE: u16 = 21;    pub const BACK_WHILE_IT_RAN: u16 = 22;
    pub const BROKE_AFTER: u16 = 23;     pub const NOT_KEPT: u16 = 24;
    pub const NOT_BACK: u16 = 25;        pub const REFUSED: u16 = 26;
    pub const NO_SEND: u16 = 27;
    /// Why nothing runs in a world: the first number of the two STOPPED and of STATUS.
    pub const BROKE: u8 = 1;             pub const NO_WAY_BACK: u8 = 2;
    pub const NO_ROOM: u8 = 3;           pub const DAMAGED: u8 = 4;
    pub const LOST: u8 = 5;
    /// The state of a world in STATUS.
    pub const RUNNING: u8 = 1;           pub const STARTING: u8 = 2;
    pub const PAUSED: u8 = 3;            pub const BROKEN: u8 = 4;
    pub const STOPPED: u8 = 5;
    /// What SEND tells of a send: its answer; its request too; that what was
    /// asked for now is this older send; or how it stands with it after `withdraw`.
    pub const ANSWER: u8 = 0;            pub const IN_FULL: u8 = 1;
    pub const OLDER: u8 = 2;             pub const TAKEN_BACK: u8 = 3;
    /// How it stands with a send.
    pub const WAITS: u8 = 1;             pub const LET_GO: u8 = 2;
    pub const LEFT: u8 = 3;              pub const COMPLETE: u8 = 4;
    pub const NEVER_LEFT: u8 = 5;        pub const UNCLEAR: u8 = 6;
    pub const DROPPED: u8 = 7;           pub const WITHDRAWN: u8 = 8;
    /// At most so many steps or jobs are named in one REPLY.
    pub const NAMES_MOST: usize = 2_000;
}

/// The number of each tool, as it travels in TOOL and CALL.
pub mod tool {
    pub const RUN: u8 = 1;      pub const JOB: u8 = 2;       pub const READ: u8 = 3;
    pub const WRITE: u8 = 4;    pub const STATUS: u8 = 5;    pub const STEPS: u8 = 6;
    pub const BACK: u8 = 7;     pub const SEND: u8 = 8;      pub const SENT: u8 = 9;
    pub const WITHDRAW: u8 = 10; pub const WAIT: u8 = 11;
}
