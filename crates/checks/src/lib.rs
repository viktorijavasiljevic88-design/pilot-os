//! The four checks of Pilot OS (contract, section 14.2).
//!
//! Each one is a pure function: it reads its arguments and nothing else, it
//! has no memory of its own, and it cannot fail. So each can be tested on an
//! ordinary computer with every value, and the kernel and the door use the
//! very same code that was tested.
//!
//! | Check       | Asked by        | Question                                      |
//! |-------------|-----------------|-----------------------------------------------|
//! | `may_send`  | door            | may this request leave, wait, or be refused?  |
//! | `may_map`   | kernel (MAP)    | may a world map this page at this address?    |
//! | `may_run`   | kernel          | may this world have the processor now?        |
//! | `may_write` | history         | may this block of the disk be written now?    |
#![no_std]

use abi::{MAP_RUN, MAP_WRITE, MapEntry, PAGE, SuperBlock, USER_TOP};

/// How a place treats reads, or sends (10.1): 0 closed, 1 hold, 2 free.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    Closed,
    Hold,
    Free,
}

/// The rules of one place, from its RULE record (10.1).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Rules {
    /// False if the place is switched off, and also if the record does not know it.
    pub on: bool,
    pub read: Mode,
    pub send: Mode,
    /// The places that may have been read if a free send shall stay free,
    /// one bit per place. All ones = any.
    pub only_after: u64,
    /// Cents in any 24 hours for free sends. All ones = no limit.
    pub day_limit: u64,
}

/// What is true about one request. The door works these out from the
/// record, never from what a world says.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Facts {
    /// The request is a read (10.1). Everything else is a send.
    pub is_read: bool,
    /// The place has no form, or the fields fit its form exactly.
    pub form_ok: bool,
    /// The amount of this send in cents; 0 if it has none.
    pub amount: u64,
    /// The total of the place in the last 24 hours in cents, over all worlds (10.7).
    pub total: u64,
    /// The label (10.7): the places that have been read since the last CLEAR, one bit per place.
    pub has_read: u64,
    /// The send that used this `once` value at this place with the same fields.
    pub once_same: Option<u32>,
    /// The send that used this `once` value at this place with other fields.
    pub once_other: Option<u32>,
    /// Rule 5: the send with the same request bytes that still waits, or whose
    /// answer this world has not seen (10.6).
    pub twin_unseen: Option<u32>,
    /// Rule 6: the send with the same bytes or the same `once` value and an unclear end.
    pub twin_unclear: Option<u32>,
    /// Rule 7: a program asks, and this send to the same address with other
    /// bytes has an answer that this world has not seen. `None` when one of
    /// the two exceptions of rule 7 lets the request pass.
    pub looks_like: Option<u32>,
    /// How many requests of this world wait for the owner now.
    pub waiting: u32,
    /// This world's share of the record is 90% full (9.6).
    pub record_nearly_full: bool,
}
// Which older sends count for these facts is said under the rules of 10.2:
// rules 4, 5 and 7 ignore sends that were dropped, withdrawn or never left,
// and rules 4 and 5 also those with an unclear end.

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Verdict {
    /// It may leave now.
    Go,
    /// It waits for the owner.
    Hold(Why),
    /// It is this older send: give that one's present state or its recorded answer.
    Answered(u32),
    /// It does not leave and does not wait. Only the refusal of rule 7 and
    /// the one of the full waiting list are recorded, once per step (10.2).
    Refuse(Why),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Why {
    /// Rule 1: the place is unknown or switched off.
    NotListed,
    /// Rule 1: the place is closed for this kind of request.
    Closed,
    /// Rule 3: the place has a form and the fields do not fit it.
    BadForm,
    /// Rule 4: "already used by send N".
    OnceUsed(u32),
    /// Rule 6: "send N may already have done this".
    MaybeDone(u32),
    /// Rule 7: "looks like send N".
    LooksLike(u32),
    /// Rule 8: "you said: ask me first". Rule 2 gives the same reason for a
    /// read at a place that holds reads.
    AskFirst,
    /// Rule 9: "has read X". The bits are the places of the label that are not in `only_after`.
    HasRead(u64),
    /// Rule 10: "over the day limit".
    OverLimit,
    /// 32 requests of this world wait for the owner already.
    TooManyWait,
    /// Rule 1: this world's share of the record is 90% full.
    RecordFull,
}

/// At most this many requests of each world wait for the owner at the same time (10.2).
pub const MAX_WAITING: u32 = 32;

/// May this request leave? The decision of 10.2: the first rule that fits wins.
pub fn may_send(r: &Rules, f: &Facts) -> Verdict {
    match rules(r, f) {
        // One more waiting request than a world may have is refused.
        Verdict::Hold(_) if f.waiting >= MAX_WAITING => Verdict::Refuse(Why::TooManyWait),
        verdict => verdict,
    }
}

fn rules(r: &Rules, f: &Facts) -> Verdict {
    // The broken build bad_repeat leaves out rules 4 and 5, and bad_like
    // leaves out rule 7: each forgets the facts that its rules look at.
    let repeat = !cfg!(feature = "bad_repeat");
    let once_same = f.once_same.filter(|_| repeat);
    let once_other = f.once_other.filter(|_| repeat);
    let twin_unseen = f.twin_unseen.filter(|_| repeat);
    let looks_like = f.looks_like.filter(|_| !cfg!(feature = "bad_like"));

    // Rule 1: the place is unknown or off, its mode is closed, or this
    // world's share of the record is 90% full.
    if !r.on {
        return Verdict::Refuse(Why::NotListed);
    }
    let mode = if f.is_read { r.read } else { r.send };
    if mode == Mode::Closed {
        return Verdict::Refuse(Why::Closed);
    }
    if f.record_nearly_full {
        return Verdict::Refuse(Why::RecordFull);
    }
    // Rule 2: a free read goes. A read on hold: rule 5, then hold.
    if f.is_read {
        if mode == Mode::Free {
            return Verdict::Go;
        }
        return match twin_unseen {
            Some(n) => Verdict::Answered(n),
            None => Verdict::Hold(Why::AskFirst),
        };
    }
    // Rule 3: the place has a form and the fields do not fit it exactly.
    if !f.form_ok {
        return Verdict::Refuse(Why::BadForm);
    }
    // Rule 4: this `once` value was used before at this place.
    if let Some(n) = once_same {
        return Verdict::Answered(n);
    }
    if let Some(n) = once_other {
        return Verdict::Refuse(Why::OnceUsed(n));
    }
    // Rule 5: this world asked for the same bytes before, and that send
    // still waits or its answer was not seen.
    if let Some(n) = twin_unseen {
        return Verdict::Answered(n);
    }
    // Rule 6: a send with the same bytes or `once` value may already have done this.
    if let Some(n) = f.twin_unclear {
        return Verdict::Hold(Why::MaybeDone(n));
    }
    // Rule 7: it looks like an older send whose answer this world has not seen.
    if let Some(n) = looks_like {
        return Verdict::Refuse(Why::LooksLike(n));
    }
    // Rule 8: the owner said: ask me first.
    if mode == Mode::Hold {
        return Verdict::Hold(Why::AskFirst);
    }
    // Rule 9: the label holds a place that is not in `only_after`.
    let strangers = f.has_read & !r.only_after;
    if strangers != 0 {
        return Verdict::Hold(Why::HasRead(strangers));
    }
    // Rule 10: the total of the last 24 hours plus this amount is above the
    // day limit. A sum too big for 64 bits counts as all ones, the value
    // that means "no limit".
    if f.total.saturating_add(f.amount) > r.day_limit {
        return Verdict::Hold(Why::OverLimit);
    }
    // Rule 11.
    Verdict::Go
}

/// May a world map its page `e.wpage` at `e.vaddr` with `e.rights`? (MAP, section 7)
///
/// Root owns every page of its own world, so every page of the world may be
/// mapped anywhere below `USER_TOP`, also writable and runnable at once.
/// Section 7 names what is bad: a page that is not in the world, an address
/// that is not a multiple of 4,096 or not below `USER_TOP`, and any rights
/// bit other than 1 and 2.
pub fn may_map(world_pages: u32, e: &MapEntry) -> bool {
    let page_is_in_world = e.wpage < world_pages || cfg!(feature = "bad_map");
    let whole_page_below_top = e.vaddr.is_multiple_of(PAGE) && e.vaddr < USER_TOP;
    let rights_are_known = e.rights & !(MAP_WRITE | MAP_RUN) == 0;
    page_is_in_world && whole_page_below_top && rights_are_known
}

/// May this world have the processor now? (7.2, rules 2 and 3)
///
/// Only while the gate is open, only a world that is Running, and only before
/// its lease ends. The lease ends at `lease`; that moment itself is too late.
pub fn may_run(gate_open: bool, running: bool, now: u64, lease: u64) -> bool {
    let gate_open = gate_open || cfg!(feature = "bad_stop_world");
    let in_lease = now < lease || cfg!(feature = "bad_lease");
    gate_open && running && in_lease
}

/// May history write `block` now? (9.3, last paragraph)
///
/// - The superblock, block 0, is never written again, and no block past the
///   end of the disk.
/// - The record only grows: a record block goes into the record area, at or
///   after the end of the record. `next_record` is the number `n` of the
///   first block that is not yet part of the record (`e` in 9.5).
/// - A page or a tree node goes into the page area, and only into a block
///   that is free (9.6): no kept moment of any world reaches it, so
///   `page_in_use` is false.
pub fn may_write(
    sb: &SuperBlock,
    next_record: u64,
    page_in_use: bool,
    is_record: bool,
    block: u64,
) -> bool {
    if block == 0 || block >= sb.blocks {
        return false;
    }
    if is_record {
        within(block, sb.rec_start, sb.rec_blocks) && block - sb.rec_start >= next_record
    } else {
        within(block, sb.page_start, sb.page_blocks) && !page_in_use
    }
}

/// Is `block` one of the `len` blocks from `start` on? Written so that no sum can overflow.
fn within(block: u64, start: u64, len: u64) -> bool {
    block >= start && block - start < len
}
