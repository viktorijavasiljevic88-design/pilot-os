//! A second reader of the disk, written from section 9 of the contract and
//! not with histfmt, so that a mistake of the library is not made twice. The
//! numbers here are the byte offsets of 9.1 and 9.2, written out on purpose.
//!
//! It looks at the disk from outside and never writes. Every block that it
//! uses is summed again whenever its bytes have changed.

use crate::disk::{Block, SimDisk};
use crate::memory::{Image, number_of};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashMap};
use std::rc::Rc;

pub type Sum = [u8; 32];

pub fn sum(bytes: &[u8]) -> Sum {
    Sha256::digest(bytes).into()
}

pub fn u16_at(b: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([b[at], b[at + 1]])
}

pub fn u32_at(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(b[at..at + 4].try_into().unwrap())
}

pub fn u64_at(b: &[u8], at: usize) -> u64 {
    u64::from_le_bytes(b[at..at + 8].try_into().unwrap())
}

/// The numbers of the superblock.
#[derive(Clone, Copy, Debug)]
pub struct Areas {
    pub blocks: u64,
    pub rec_start: u64,
    pub rec_blocks: u64,
    pub page_start: u64,
    pub page_blocks: u64,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Record {
    pub kind: u16,
    pub no: u64,
    pub time: u64,
    pub body: Vec<u8>,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Group {
    pub start: u64,
    pub blocks: u64,
    pub who: u8,
    pub recs: Vec<Record>,
}

/// The record of a disk, from block 0 to its end.
#[derive(Clone)]
pub struct Chain {
    pub areas: Areas,
    pub groups: Vec<Group>,
    /// `e` of 9.5: the first block that is not part of the record.
    pub end: u64,
    /// The sum of the block before `end`.
    pub last: Sum,
    pub next_no: u64,
}

/// A record block, if it is whole by itself: magic, `n` and sum.
fn whole(disk: &SimDisk, areas: &Areas, n: u64) -> Option<Rc<Block>> {
    let block = disk
        .look(areas.rec_start + n)
        .filter(|_| n < areas.rec_blocks)?;
    let good = block[..8] == *b"PILOTREC" && u64_at(&block[..], 8) == n;
    (good && sum(&block[..4064]) == block[4064..]).then(|| block.clone())
}

impl Chain {
    /// Reads all of it.
    pub fn read(disk: &SimDisk) -> Result<Chain, String> {
        let block = disk.look(0).ok_or("there is no superblock")?;
        let b = &block[..];
        let last = sum(&b[..4064]);
        if b[..8] != *b"PILOTDSK" || u32_at(b, 8) != 1 || u32_at(b, 12) != 4096 || b[4064..] != last
        {
            return Err("the superblock is wrong".into());
        }
        let areas = Areas {
            blocks: u64_at(b, 16),
            rec_start: u64_at(b, 24),
            rec_blocks: u64_at(b, 32),
            page_start: u64_at(b, 40),
            page_blocks: u64_at(b, 48),
        };
        let mut chain = Chain {
            areas,
            groups: Vec::new(),
            end: 0,
            last,
            next_no: 1,
        };
        chain.go_on(disk)?;
        Ok(chain)
    }

    /// Reads the groups that have come since. Says how many.
    pub fn go_on(&mut self, disk: &SimDisk) -> Result<usize, String> {
        let before = self.groups.len();
        while self.group(disk)? {}
        for n in self.end + 1..=self.end + 1024 {
            if n >= self.areas.rec_blocks {
                break;
            }
            if whole(disk, &self.areas, n).is_some_and(|b| b[16] & 1 != 0) {
                return Err(format!("the record is damaged at block {}", self.end));
            }
        }
        Ok(self.groups.len() - before)
    }

    fn group(&mut self, disk: &SimDisk) -> Result<bool, String> {
        let (mut n, mut last, mut data, mut who) = (self.end, self.last, Vec::new(), None);
        loop {
            let Some(block) = whole(disk, &self.areas, n) else {
                return Ok(false);
            };
            let (flags, used) = (u16_at(&block[..], 16), u16_at(&block[..], 18) as usize);
            if block[24..56] != last || used > 4008 || (flags & 1 != 0) != (n == self.end) {
                return Ok(false);
            }
            if block[21..24] != [0; 3]
                || flags > 3
                || block[56 + used..4064].iter().any(|b| *b != 0)
            {
                return Err(format!("record block {n} has bytes that are not in 9.1"));
            }
            if *who.get_or_insert(block[20]) != block[20] {
                return Err(format!(
                    "record block {n} belongs to somebody else than its group"
                ));
            }
            data.extend_from_slice(&block[56..56 + used]);
            last = block[4064..].try_into().unwrap();
            n += 1;
            if flags & 2 != 0 {
                break;
            }
        }
        let mut recs = Vec::new();
        let mut rest = &data[..];
        while !rest.is_empty() {
            let len = if rest.len() < 24 {
                usize::MAX
            } else {
                u32_at(rest, 4) as usize
            };
            if len > rest.len() - 24 || u16_at(rest, 2) != 0 || u64_at(rest, 8) != self.next_no {
                return Err(format!(
                    "the group at record block {} makes no sense",
                    self.end
                ));
            }
            recs.push(Record {
                kind: u16_at(rest, 0),
                no: self.next_no,
                time: u64_at(rest, 16),
                body: rest[24..24 + len].to_vec(),
            });
            self.next_no += 1;
            rest = &rest[24 + len..];
        }
        let (start, blocks, who) = (self.end, n - self.end, who.unwrap());
        self.groups.push(Group {
            start,
            blocks,
            who,
            recs,
        });
        (self.end, self.last) = (n, last);
        Ok(true)
    }

    /// Record blocks that `who` has used.
    pub fn spent(&self, who: u8) -> u64 {
        let groups = self.groups.iter().filter(|group| group.who == who);
        groups.map(|group| group.blocks).sum()
    }
}

/// A MOMENT record, taken apart.
#[derive(Clone, PartialEq, Debug)]
pub struct Moment {
    pub world: u8,
    pub moment: u32,
    pub parent: u32,
    pub why: u8,
    pub step: u32,
    pub root: Link,
    pub written: u32,
    pub regs: Vec<u8>,
    pub note: Vec<u8>,
}

/// A `Ref`: the number of a block and the start of its sum.
pub type Link = (u64, [u8; 24]);

fn link_at(b: &[u8], at: usize) -> Link {
    (u64_at(b, at), b[at + 8..at + 32].try_into().unwrap())
}

impl Moment {
    pub fn of(record: &Record) -> Option<Moment> {
        let b = &record.body[..];
        let regs_at = 50 + 4;
        let regs_len = u32_at(b.get(..regs_at)?, 50) as usize;
        let note_at = regs_at + regs_len + 4;
        let note_len = u32_at(b.get(..note_at)?, note_at - 4) as usize;
        (b.len() == note_at + note_len).then(|| Moment {
            world: b[0],
            moment: u32_at(b, 1),
            parent: u32_at(b, 5),
            why: b[9],
            step: u32_at(b, 10),
            root: link_at(b, 14),
            written: u32_at(b, 46),
            regs: b[regs_at..regs_at + regs_len].to_vec(),
            note: b[note_at..].to_vec(),
        })
    }
}

/// The body of a THIN record: a world and the moments that went.
pub fn thin_of(record: &Record) -> Option<(u8, Vec<u32>)> {
    let b = &record.body[..];
    let count = u16_at(b.get(..3)?, 1) as usize;
    let items = || (0..count).map(|i| u32_at(b, 3 + 4 * i)).collect();
    (b.len() == 3 + 4 * count).then(|| (b[0], items()))
}

/// What 9.5, point 3, and 9.6 say about one world.
#[derive(Default, Clone)]
pub struct Known {
    pub pages: u32,
    pub moments: BTreeMap<u32, (Record, Moment)>,
    pub present: u32,
}

/// All worlds, from the records alone.
pub fn worlds(chain: &Chain) -> Result<Vec<Known>, String> {
    let mut all: Vec<Known> = Vec::new();
    for record in chain.groups.iter().flat_map(|group| &group.recs) {
        let odd = || format!("record {} makes no sense", record.no);
        match record.kind {
            3 => all.push(Known {
                pages: u32_at(&record.body, 1),
                ..Known::default()
            }),
            4 => {
                let moment = Moment::of(record).ok_or_else(odd)?;
                let world = all.get_mut(moment.world as usize).ok_or_else(odd)?;
                world.present = moment.moment;
                world
                    .moments
                    .insert(moment.moment, (record.clone(), moment));
            }
            5 => {
                let (world, gone) = thin_of(record).ok_or_else(odd)?;
                for moment in gone {
                    let world = all.get_mut(world as usize).ok_or_else(odd)?;
                    world.moments.remove(&moment).ok_or_else(odd)?;
                }
            }
            6 => {
                let world = all.get_mut(record.body[0] as usize).ok_or_else(odd)?;
                world.present = u32_at(&record.body, 1);
            }
            _ => {}
        }
    }
    Ok(all)
}

/// Bytes that were looked at before, so that nothing is summed twice.
struct Seen {
    bytes: Rc<Block>,
    sum: [u8; 24],
    page: Option<(u64, Option<[u8; 12]>)>,
}

/// Reads trees. It remembers sums, but only for as long as the bytes stay.
#[derive(Default)]
pub struct Trees {
    seen: HashMap<u64, Seen>,
}

/// A block that is not what the tree says, with its number.
#[derive(Debug, PartialEq)]
pub enum Wrong {
    Damaged(u64),
    Memory(String),
}

impl Trees {
    fn look(&mut self, disk: &SimDisk, areas: &Areas, link: &Link) -> Result<&Seen, Wrong> {
        let inside = (areas.page_start..areas.page_start + areas.page_blocks).contains(&link.0);
        let bytes = disk.look(link.0).filter(|_| inside);
        let bytes = bytes.ok_or(Wrong::Damaged(link.0))?;
        let old = self.seen.get(&link.0);
        if old.is_none_or(|old| !Rc::ptr_eq(&old.bytes, bytes)) {
            let new = Seen {
                sum: sum(&bytes[..])[..24].try_into().unwrap(),
                page: number_of(bytes),
                bytes: bytes.clone(),
            };
            self.seen.insert(link.0, new);
        }
        let seen = &self.seen[&link.0];
        if seen.sum != link.1 {
            return Err(Wrong::Damaged(link.0));
        }
        Ok(seen)
    }

    fn node(
        &mut self,
        disk: &SimDisk,
        areas: &Areas,
        link: &Link,
        blocks: &mut Vec<u64>,
    ) -> Result<Option<Rc<Block>>, Wrong> {
        if link.0 == 0 {
            return Ok(None);
        }
        blocks.push(link.0);
        Ok(Some(self.look(disk, areas, link)?.bytes.clone()))
    }

    /// Is the memory below `root` the one of `want`? Gives all blocks of the tree.
    pub fn compare(
        &mut self,
        disk: &SimDisk,
        areas: &Areas,
        root: &Link,
        want: &Image,
    ) -> Result<Vec<u64>, Wrong> {
        let mut blocks = Vec::new();
        let zero = (0, [0; 24]);
        let entry = |node: &Option<Rc<Block>>, i: usize| match node {
            Some(node) => link_at(&node[..], i * 32),
            None => zero,
        };
        let top = self.node(disk, areas, root, &mut blocks)?;
        for m in 0..128 {
            let link = entry(&top, m);
            if link == zero && m * 128 >= want.leaves.len() {
                continue;
            }
            let middle = self.node(disk, areas, &link, &mut blocks)?;
            for l in 0..128 {
                let link = entry(&middle, l);
                let Some(numbers) = want.leaves.get(m * 128 + l) else {
                    if link != zero {
                        return Err(Wrong::Memory("a node behind the last page".into()));
                    }
                    continue;
                };
                let leaf = self.node(disk, areas, &link, &mut blocks)?;
                for (p, number) in numbers.iter().enumerate() {
                    let page = (m * 128 + l) * 128 + p;
                    let link = entry(&leaf, p);
                    // 9.3: a page of zeros has Ref 0. So has every page behind the last one.
                    let mut right = *number == 0 && (page != 0 || want.own == [0; 12]);
                    if link.0 != 0 {
                        blocks.push(link.0);
                        let seen = self.look(disk, areas, &link)?;
                        right = !right
                            && match seen.page {
                                Some((found, _)) if page == 0 => {
                                    found == *number && seen.bytes[16..28] == want.own
                                }
                                Some((found, None)) => found == *number,
                                _ => false,
                            };
                    }
                    if !right {
                        return Err(Wrong::Memory(format!("page {page} has other bytes")));
                    }
                }
            }
        }
        Ok(blocks)
    }
}
