//! Wires, the gate and the keys (section 6). Plain data and plain rules,
//! tested on an ordinary computer.

use abi::{DOOR, HISTORY, KEYS_MAX, MSG_COST, NET, PORT, SCREEN, SENDER, WIRES};

/// Who can be at the end of a wire.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Who {
    Program(u8),
    World(u8),
}

/// The 13 wires and their two ends (section 7: "Programs and wires").
pub const ENDS: [[Who; 2]; WIRES as usize] = {
    use Who::{Program as P, World as W};
    [
        [P(SCREEN), P(DOOR)],
        [P(HISTORY), P(DOOR)],
        [P(PORT), P(DOOR)],
        [P(DOOR), W(0)],
        [P(DOOR), W(1)],
        [P(DOOR), P(SENDER)],
        [P(DOOR), P(SENDER + 1)],
        [P(DOOR), P(SENDER + 2)],
        [P(DOOR), P(SENDER + 3)],
        [P(SENDER), P(NET)],
        [P(SENDER + 1), P(NET)],
        [P(SENDER + 2), P(NET)],
        [P(SENDER + 3), P(NET)],
    ]
};

/// Which end of wire `wire` is `who`: 0 or 1. `None` = not your wire.
pub fn end_of(wire: u64, who: Who) -> Option<usize> {
    ENDS.get(usize::try_from(wire).ok()?)?
        .iter()
        .position(|end| *end == who)
}

/// Each message lies in the queue as 8 bytes of length and then its bytes.
const HEAD: usize = MSG_COST;
/// A queue holds exactly two longest messages (section 6).
pub use abi::QUEUE_BYTES;

/// The messages that wait in one direction of a wire: a ring of bytes.
// Section 6 shows a field `wanted` in Queue and lets a kernel leave it out.
// This one does not need it: `msg` and `room` are worked out from the queue
// at every WAIT.
pub struct Queue {
    bytes: *mut u8,
    head: usize,
    used: usize,
}

impl Queue {
    pub const fn none() -> Queue {
        Queue {
            bytes: core::ptr::null_mut(),
            head: 0,
            used: 0,
        }
    }

    /// # Safety
    /// `bytes` must be `QUEUE_BYTES` bytes that belong to this queue alone, for good.
    pub unsafe fn new(bytes: *mut u8) -> Queue {
        Queue {
            bytes,
            head: 0,
            used: 0,
        }
    }

    pub fn clear(&mut self) {
        (self.head, self.used) = (0, 0);
    }

    /// Does a message of `len` bytes fit?
    pub fn fits(&self, len: usize) -> bool {
        HEAD + len <= QUEUE_BYTES - self.used
    }

    /// The length of the oldest message, if there is one.
    pub fn first(&self) -> Option<usize> {
        if self.used == 0 {
            return None;
        }
        let mut head = [0u8; HEAD];
        // SAFETY: a full head lies at `head`, because messages are only put in whole.
        unsafe { self.copy(self.head, head.as_mut_ptr(), HEAD, false) };
        Some(u64::from_le_bytes(head) as usize)
    }

    /// Copies `len` bytes between the ring at `at` and `outside`, around the end if needed.
    unsafe fn copy(&self, at: usize, outside: *mut u8, len: usize, into_ring: bool) {
        let at = at % QUEUE_BYTES;
        let first = len.min(QUEUE_BYTES - at);
        for (ring, other, n) in [(at, 0, first), (0, first, len - first)] {
            // SAFETY: the caller gives `len` bytes at `outside`; both parts lie inside the ring.
            unsafe {
                let (ring, other) = (self.bytes.add(ring), outside.add(other));
                if into_ring {
                    ring.copy_from_nonoverlapping(other, n)
                } else {
                    other.copy_from_nonoverlapping(ring, n)
                }
            }
        }
    }

    /// Starts a new message of `len` bytes. The caller has asked `fits`
    /// and now adds exactly `len` bytes with `add`.
    pub fn begin(&mut self, len: usize) {
        let head = (len as u64).to_le_bytes();
        // SAFETY: 8 bytes that we own.
        unsafe { self.add(head.as_ptr(), HEAD) };
    }

    /// # Safety
    /// `from` must be `len` readable bytes, and they must fit (see `begin`).
    pub unsafe fn add(&mut self, from: *const u8, len: usize) {
        // SAFETY: the caller's.
        unsafe { self.copy(self.head + self.used, from.cast_mut(), len, true) };
        self.used += len;
    }

    /// Takes the head of the oldest message away. The caller has asked
    /// `first` and now takes exactly that many bytes with `take`.
    pub fn open(&mut self) {
        self.head = (self.head + HEAD) % QUEUE_BYTES;
        self.used -= HEAD;
    }

    /// # Safety
    /// `to` must be `len` writable bytes of the message that `open` started.
    pub unsafe fn take(&mut self, to: *mut u8, len: usize) {
        // SAFETY: the caller's.
        unsafe { self.copy(self.head, to, len, false) };
        self.head = (self.head + len) % QUEUE_BYTES;
        self.used -= len;
    }
}

/// A message queue between two fixed programs, one queue per direction:
/// `queue[n]` holds what end `n` has sent.
pub struct Wire {
    pub queue: [Queue; 2],
}

/// The gate: closed at every start. Programs that are not trusted, and the
/// worlds, run only while it is open (7.2).
pub struct Gate {
    pub open: bool,
    pub closed_at: u64,
    /// F12 presses since the start.
    pub stops: u32,
}

/// Keyboard codes that the screen has not taken yet, each with the value of
/// `stops` when it came.
pub struct Keys {
    codes: [(u8, u32); KEYS_MAX],
    head: usize,
    len: usize,
}

impl Keys {
    pub const fn new() -> Keys {
        Keys {
            codes: [(0, 0); KEYS_MAX],
            head: 0,
            len: 0,
        }
    }

    /// A full list drops the new code (section 6). F12 has closed the gate
    /// before that.
    fn push(&mut self, code: u8, stops: u32) {
        if self.len < KEYS_MAX {
            self.codes[(self.head + self.len) % KEYS_MAX] = (code, stops);
            self.len += 1;
        }
    }

    pub fn pop(&mut self) -> Option<(u8, u32)> {
        if self.len == 0 {
            return None;
        }
        let first = self.codes[self.head];
        self.head = (self.head + 1) % KEYS_MAX;
        self.len -= 1;
        Some(first)
    }
}

/// The code of the key F12 going down (keyboard code set 1).
const F12: u8 = 0x58;

impl Gate {
    pub const fn closed() -> Gate {
        // The broken build `bad_stop_forget` starts with an open gate.
        Gate {
            open: cfg!(feature = "bad_stop_forget"),
            closed_at: 0,
            stops: 0,
        }
    }

    /// What the keyboard interrupt does with one code (7.1): F12 closes the
    /// gate and counts, all at once, and every code goes to `keys` with the
    /// value of `stops`. Returns true if it was F12.
    pub fn key(&mut self, keys: &mut Keys, code: u8, now: u64) -> bool {
        if code == F12 {
            self.open = false;
            self.closed_at = now;
            self.stops += 1;
        }
        keys.push(code, self.stops);
        code == F12
    }

    /// The call GO: opens the gate, but only if no F12 came since the key G
    /// that the caller means (7.2).
    pub fn go(&mut self, stops: u64) -> bool {
        let no_f12_since = stops == self.stops as u64 || cfg!(feature = "bad_late_go");
        if no_f12_since {
            self.open = true;
        }
        no_f12_since
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use abi::MSG_MAX;

    fn queue() -> (Vec<u8>, Queue) {
        let mut room = vec![0u8; QUEUE_BYTES];
        let q = unsafe { Queue::new(room.as_mut_ptr()) };
        (room, q)
    }

    fn put(q: &mut Queue, message: &[u8]) -> bool {
        if !q.fits(message.len()) {
            return false;
        }
        q.begin(message.len());
        // Two pieces, as the kernel adds a message page by page.
        let (a, b) = message.split_at(message.len() / 3);
        unsafe {
            q.add(a.as_ptr(), a.len());
            q.add(b.as_ptr(), b.len());
        }
        true
    }

    fn get(q: &mut Queue) -> Option<Vec<u8>> {
        let len = q.first()?;
        let mut message = vec![0u8; len];
        q.open();
        let (a, b) = message.split_at_mut(len / 2);
        unsafe {
            q.take(a.as_mut_ptr(), a.len());
            q.take(b.as_mut_ptr(), b.len());
        }
        Some(message)
    }

    #[test]
    fn messages_come_out_whole_and_in_order() {
        let (_room, mut q) = queue();
        assert_eq!(get(&mut q), None);
        assert!(put(&mut q, b"one"));
        assert!(put(&mut q, b"second message"));
        assert_eq!(q.first(), Some(3));
        assert_eq!(get(&mut q).unwrap(), b"one");
        assert_eq!(get(&mut q).unwrap(), b"second message");
        assert_eq!(get(&mut q), None);
    }

    #[test]
    fn exactly_two_longest_messages_fit() {
        let (_room, mut q) = queue();
        let long = vec![7u8; MSG_MAX];
        assert!(put(&mut q, &long));
        assert!(q.fits(MSG_MAX));
        assert!(put(&mut q, &long));
        assert!(!q.fits(1) && !put(&mut q, b"x"));
        assert_eq!(get(&mut q).unwrap(), long);
        assert!(q.fits(MSG_MAX) && !q.fits(MSG_MAX + 1));
    }

    #[test]
    fn the_ring_goes_round_many_times() {
        let (_room, mut q) = queue();
        let mut sent = std::collections::VecDeque::new();
        let mut seed = 12345u64;
        for round in 0..20_000u32 {
            seed = seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            let len = 1 + (seed >> 33) as usize % if round % 50 == 0 { MSG_MAX } else { 3000 };
            let message: Vec<u8> = (0..len).map(|i| (i as u32 ^ round) as u8).collect();
            if put(&mut q, &message) {
                sent.push_back(message);
            }
            if seed & 3 != 0 || sent.len() > 40 {
                assert_eq!(get(&mut q), sent.pop_front());
            }
        }
        while let Some(message) = sent.pop_front() {
            assert_eq!(get(&mut q).unwrap(), message);
        }
        assert_eq!(get(&mut q), None);
    }

    #[test]
    fn a_wire_belongs_to_its_two_ends_only() {
        use Who::{Program as P, World as W};
        assert_eq!(end_of(0, P(SCREEN)), Some(0));
        assert_eq!(end_of(0, P(DOOR)), Some(1));
        assert_eq!(end_of(0, P(PORT)), None);
        assert_eq!(end_of(2, P(PORT)), Some(0));
        assert_eq!(end_of(4, W(1)), Some(1));
        assert_eq!(end_of(4, W(0)), None);
        assert_eq!(end_of(8, P(6)), Some(1));
        assert_eq!(end_of(12, P(NET)), Some(1));
        assert_eq!(end_of(12, P(6)), Some(0));
        for wire in [13, 14, 1 << 32, u64::MAX] {
            assert_eq!(end_of(wire, P(DOOR)), None);
        }
        // Every wire has two different ends, and the table has the wires of section 7.
        assert!(ENDS.iter().all(|ends| ends[0] != ends[1]));
        assert_eq!(
            ENDS.iter().filter(|ends| ends.contains(&P(DOOR))).count(),
            9
        );
        assert_eq!(ENDS.iter().filter(|ends| ends.contains(&P(NET))).count(), 4);
    }

    #[test]
    fn f12_closes_the_gate_and_counts() {
        let (mut gate, mut keys) = (
            Gate {
                open: true,
                closed_at: 0,
                stops: 0,
            },
            Keys::new(),
        );
        assert!(!gate.key(&mut keys, 0x22, 5)); // G down
        assert!(gate.open);
        assert!(gate.key(&mut keys, 0x58, 7)); // F12 down
        assert!(!gate.open);
        assert_eq!((gate.closed_at, gate.stops), (7, 1));
        assert!(!gate.key(&mut keys, 0xD8, 8)); // F12 up is just a code
        assert_eq!(gate.stops, 1);
        assert_eq!(keys.pop(), Some((0x22, 0)));
        assert_eq!(keys.pop(), Some((0x58, 1)));
        assert_eq!(keys.pop(), Some((0xD8, 1)));
        assert_eq!(keys.pop(), None);
    }

    #[test]
    fn go_after_a_later_f12_stays_closed() {
        let (mut gate, mut keys) = (
            Gate {
                open: false,
                closed_at: 0,
                stops: 0,
            },
            Keys::new(),
        );
        gate.key(&mut keys, 0x22, 1); // G, with stops 0
        gate.key(&mut keys, 0x58, 2); // then F12
        let (_, stops_of_g) = keys.pop().unwrap();
        assert!(!gate.go(stops_of_g as u64));
        assert!(!gate.open);
        gate.key(&mut keys, 0x22, 3); // G again, now with stops 1
        keys.pop();
        let (_, stops_of_g) = keys.pop().unwrap();
        assert!(gate.go(stops_of_g as u64));
        assert!(gate.open);
        // A late GO for the first G is still refused, and changes nothing.
        assert!(!gate.go(0));
        assert!(gate.open);
        assert!(
            !Gate {
                open: false,
                closed_at: 0,
                stops: 1
            }
            .go(1 << 32 | 1)
        );
    }

    #[test]
    fn the_gate_is_closed_at_the_start() {
        assert!(!Gate::closed().open);
    }

    #[test]
    fn a_full_key_list_drops_new_codes_but_f12_still_stops() {
        let (mut gate, mut keys) = (
            Gate {
                open: true,
                closed_at: 0,
                stops: 0,
            },
            Keys::new(),
        );
        for code in 0..70 {
            gate.key(&mut keys, code, 0);
        }
        gate.key(&mut keys, 0x58, 9);
        assert!(!gate.open);
        for code in 0..64 {
            assert_eq!(keys.pop(), Some((code, 0)));
        }
        assert_eq!(keys.pop(), None);
    }
}
