//! One direction of a wire, as the kernel keeps it (contract, section 6):
//! `Queue { bytes: [u8; 131_088], .. }`, which "fits two longest messages".
//!
//! A message takes 8 bytes and its own length (section 6). So two messages of
//! 65,536 bytes fill a queue exactly, and `room` is true while 65,544 bytes
//! are free.

use std::collections::VecDeque;

pub const QUEUE_BYTES: usize = 131_088;
pub const MSG_COST: usize = 8;

#[derive(Default)]
pub struct Queue {
    waiting: VecDeque<Vec<u8>>,
    used: usize,
}

impl Queue {
    pub fn new() -> Queue {
        Queue::default()
    }

    /// Puts a message in: all of it or nothing. `false` = FULL.
    pub fn send(&mut self, m: &[u8]) -> bool {
        if self.used + MSG_COST + m.len() > QUEUE_BYTES {
            return false;
        }
        self.used += MSG_COST + m.len();
        self.waiting.push_back(m.to_vec());
        true
    }

    /// The length of the oldest message, if there is one.
    pub fn next_len(&self) -> Option<usize> {
        self.waiting.front().map(Vec::len)
    }

    /// Takes the oldest message out.
    pub fn recv(&mut self) -> Option<Vec<u8>> {
        let m = self.waiting.pop_front()?;
        self.used -= MSG_COST + m.len();
        Some(m)
    }

    /// The event `msg`: a message is waiting.
    pub fn has_message(&self) -> bool {
        !self.waiting.is_empty()
    }

    /// The event `room`: a longest message fits again.
    pub fn has_room(&self) -> bool {
        QUEUE_BYTES - self.used >= MSG_COST + abi::MSG_MAX
    }

    /// PUT empties both queues of the world's wire.
    pub fn clear(&mut self) {
        self.waiting.clear();
        self.used = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_longest_messages_fit_and_a_third_byte_does_not() {
        let mut q = Queue::new();
        let longest = vec![7u8; abi::MSG_MAX];
        assert!(q.has_room());
        assert!(q.send(&longest));
        assert!(q.has_room(), "a second longest message still fits");
        assert!(q.send(&longest));
        assert!(!q.has_room());
        assert!(!q.send(&[1]), "FULL: all or nothing");
        assert_eq!(q.next_len(), Some(abi::MSG_MAX));
        assert_eq!(q.recv().unwrap().len(), abi::MSG_MAX);
        assert!(q.has_room());
        assert!(q.send(&[1]));
    }

    #[test]
    fn messages_keep_their_order_and_their_bytes() {
        let mut q = Queue::new();
        assert!(!q.has_message());
        assert!(q.send(b"one"));
        assert!(q.send(b"second"));
        assert!(q.has_message());
        assert_eq!(q.recv().unwrap(), b"one");
        assert_eq!(q.recv().unwrap(), b"second");
        assert_eq!(q.recv(), None);
    }

    #[test]
    fn many_small_messages_fill_it_too() {
        let mut q = Queue::new();
        let mut n = 0;
        while q.send(&[0u8; 8]) {
            n += 1;
        }
        assert_eq!(n, QUEUE_BYTES / 16);
        q.clear();
        assert!(q.has_room() && !q.has_message());
    }
}
