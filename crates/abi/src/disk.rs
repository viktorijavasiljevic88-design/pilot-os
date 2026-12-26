//! Section 9: the disk format. Partition 2 belongs to history; its blocks are
//! numbered from 0 and are 4,096 bytes each.

use core::mem::{offset_of, size_of};

#[repr(C)]
pub struct SuperBlock {            // block 0, never changed after the image was made
    pub magic: [u8; 8],            // "PILOTDSK"
    pub version: u32, pub block: u32,            // 1, 4096
    pub blocks: u64,
    pub rec_start: u64, pub rec_blocks: u64,     // the record
    pub page_start: u64, pub page_blocks: u64,   // the pages
    pub machine: [u8; 16], pub salt: [u8; 32],
    pub zero: [u8; 3960],
    pub sum: [u8; 32],             // SHA-256 of the 4,064 bytes before it
}
#[repr(C)]
pub struct RecBlock {              // block rec_start + n
    pub magic: [u8; 8],            // "PILOTREC"
    pub n: u64,
    pub flags: u16,                // 1 = first block of a group, 2 = last block of a group
    pub used: u16,                 // bytes used in data
    pub who: u8, pub zero: [u8; 3],              // whose share it uses (9.6): 0 or 1 = that world, 255 = the floor
    pub prev: [u8; 32],            // sum of block n - 1; for n = 0 the sum of the superblock
    pub data: [u8; 4008],
    pub sum: [u8; 32],             // SHA-256 of the 4,064 bytes before it
}
#[repr(C)]
pub struct RecHead { pub kind: u16, pub zero: u16, pub len: u32, pub no: u64, pub time: u64 }   // then len bytes
#[repr(C)] #[derive(Clone, Copy)]
pub struct Ref { pub block: u64, pub sum: [u8; 24] }   // block 0 = all zero; sum = first 24 bytes of SHA-256
#[repr(C)]
pub struct Node { pub refs: [Ref; 128] }

// The block above is the code of section 9.1, word for word. What follows
// are the other numbers of section 9, which the contract gives in comments,
// tables and text.
pub const DISK_MAGIC: [u8; 8] = *b"PILOTDSK";
pub const REC_MAGIC: [u8; 8] = *b"PILOTREC";
pub const DISK_VERSION: u32 = 1;
pub const BLOCK: usize = 4096;
pub const SUMMED: usize = 4064;                // a sum covers the bytes before it
pub const GROUP_FIRST: u16 = 1;  pub const GROUP_LAST: u16 = 2;   // `RecBlock.flags`
pub const WHO_FLOOR: u8 = 255;                 // `RecBlock.who`: 0 or 1 = that world, 255 = the floor
pub const CODE_LEN: usize = 8;                 // the record code shows the first 8 bytes (16 hex digits) of a sum
pub const REFS: usize = 128;                   // entries of a tree node
pub const LEVELS: u8 = 3;                      // `WORLD.levels`: root, middle, leaf
pub const REQUEST_MAX: usize = 60_000;         // 9.2: `request` and `kept`
pub const LOOK_AHEAD: u64 = 1024;              // 9.5: blocks looked at after the end of the record
/// The type of partition 2, `50494c4f-5448-4953-544f-525900000001`, as its
/// 16 bytes lie in the partition table (the first three groups turned round).
pub const PART_TYPE: [u8; 16] = [0x4f, 0x4c, 0x49, 0x50, 0x48, 0x54, 0x53, 0x49, 0x54, 0x4f, 0x52, 0x59, 0x00, 0x00, 0x00, 0x01];

/// Section 9.2: the kinds of records, and the small numbers inside them.
pub mod rec {
    pub const FORMAT: u16 = 1;   pub const BOOT: u16 = 2;     pub const WORLD: u16 = 3;
    pub const MOMENT: u16 = 4;   pub const THIN: u16 = 5;     pub const BACK: u16 = 6;
    pub const STEP: u16 = 7;     pub const RULE: u16 = 8;     pub const KEY: u16 = 9;
    pub const READ: u16 = 10;    pub const ASK: u16 = 11;     pub const DECIDE: u16 = 12;
    pub const SENDING: u16 = 13; pub const ANSWER: u16 = 14;  pub const STOP: u16 = 15;
    pub const GO: u16 = 16;      pub const CLEAR: u16 = 17;   pub const BROKE: u16 = 18;
    pub const SHOWN: u16 = 19;
    pub const LATER: u16 = 20;   // kinds 20 and above are kept for later versions; a disk that has one is newer (9.5)

    // MOMENT.why
    pub const WHY_FIRST: u8 = 0;  pub const WHY_STEP: u8 = 1;
    pub const WHY_TIMER: u8 = 2;  pub const WHY_BACK: u8 = 3;
    // BACK.by and DECIDE.by
    pub const BY_AGENT: u8 = 1;   pub const BY_OWNER: u8 = 2;
    pub const BY_FLOOR: u8 = 3;   pub const BY_START: u8 = 4;
    pub const KEPT_NOTHING: u32 = u32::MAX;   // BACK.kept_as when nothing had to be kept
    // STEP.exit when there is no exit code
    pub const EXIT_FAILED: i32 = -1;     pub const EXIT_JOB: i32 = -2;       // `ok` was 0; the command runs on as a job
    pub const EXIT_NO_ANSWER: i32 = -3;  pub const EXIT_UNDONE: i32 = -4;    // no DONE came: no moment belongs to this step
    // ASK.step and ASK.verdict
    pub const STEP_OF_TOOL: u32 = 0;          // not a program asked, but the agent's `send` tool
    pub const VERDICT_GO: u8 = 1; pub const VERDICT_HOLD: u8 = 2;
    pub const VERDICT_ANSWERED: u8 = 3;       // answered from send `other`
    pub const VERDICT_REFUSED: u8 = 4;        // it looks like send `other`; with `other` 0: 32 requests wait already
    // DECIDE.what
    pub const RELEASE: u8 = 1;    pub const DROP: u8 = 2;      pub const WITHDRAWN: u8 = 3;
    // ANSWER.of and ANSWER.result
    pub const OF_READ: u8 = 1;    pub const OF_SEND: u8 = 2;
    pub const COMPLETE: u8 = 0;   pub const NEVER_LEFT: u8 = 1; pub const UNCLEAR: u8 = 2;
    // STOP.by
    pub const STOP_F12: u8 = 1;   pub const STOP_FLOOR: u8 = 2;
    // BOOT.older (9.5, point 6), and `older` in the STRIP message.
    pub const OLDER_NO: u8 = 0;         // the counter fits, or there is no BOOT record yet
    pub const OLDER_DISK: u8 = 1;       // THIS DISK IS OLDER THAN THIS PC EXPECTS
    pub const OLDER_OTHER_PC: u8 = 2;   // THIS DISK WAS LAST USED ON ANOTHER PC
}

// The compiler checks the layout. Every structure of a block is one block.
const _: () = {
    assert!(size_of::<SuperBlock>() == BLOCK);
    assert!(offset_of!(SuperBlock, machine) == 56);
    assert!(offset_of!(SuperBlock, zero) == 104);
    assert!(offset_of!(SuperBlock, sum) == SUMMED);
    assert!(size_of::<RecBlock>() == BLOCK);
    assert!(offset_of!(RecBlock, who) == 20);
    assert!(offset_of!(RecBlock, prev) == 24);
    assert!(offset_of!(RecBlock, data) == 56);
    assert!(offset_of!(RecBlock, sum) == SUMMED);
    assert!(size_of::<RecHead>() == 24);
    assert!(size_of::<Ref>() == 32);
    assert!(size_of::<Node>() == BLOCK);
};
