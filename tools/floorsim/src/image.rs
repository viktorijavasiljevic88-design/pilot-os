//! Makes a disk by hand, without histfmt: two worlds that start from one
//! shared image (contract, 15.5). Their first moments have the same tree
//! nodes and pages. histfmt itself never shares blocks between worlds, but it
//! must keep them right when it meets them (9.6).

use crate::dice::Dice;
use crate::disk::{Block, SimDisk};
use crate::memory::Image;
use crate::reader::{Areas, Chain, Link, Sum, sum};
use histfmt::{Body, Put};
use std::collections::HashMap;

/// A moment that both worlds have.
pub struct Start {
    pub why: u8,
    pub step: u32,
    pub time: u64,
    pub image: Image,
    pub regs: Vec<u8>,
}

/// Writes blocks the way section 9 describes them.
pub struct Maker {
    pub disk: SimDisk,
    pub areas: Areas,
    pub end: u64,
    pub last: Sum,
    pub next_no: u64,
    /// The next block of the page area to try, and where the same bytes lie already.
    place: u64,
    known: HashMap<Sum, Link>,
}

fn sealed(mut block: Block) -> (Block, Sum) {
    let seal = sum(&block[..4064]);
    block[4064..].copy_from_slice(&seal);
    (block, seal)
}

impl Maker {
    pub fn new(rec_blocks: u64, page_blocks: u64, dice: &mut Dice) -> Maker {
        let areas = Areas {
            blocks: 1 + rec_blocks + page_blocks,
            rec_start: 1,
            rec_blocks,
            page_start: 1 + rec_blocks,
            page_blocks,
        };
        let mut head = b"PILOTDSK\x01\0\0\0\0\x10\0\0".to_vec();
        let numbers = [
            areas.blocks,
            areas.rec_start,
            areas.rec_blocks,
            areas.page_start,
            areas.page_blocks,
        ];
        head.extend(numbers.iter().flat_map(|n| n.to_le_bytes()));
        head.extend(dice.bytes(48)); // machine, salt
        let mut block = [0; 4096];
        block[..head.len()].copy_from_slice(&head);
        let (block, last) = sealed(block);
        let mut disk = SimDisk::new(areas.blocks);
        disk.set(0, block);
        Maker {
            disk,
            areas,
            end: 0,
            last,
            next_no: 1,
            place: 0,
            known: HashMap::new(),
        }
    }

    /// Goes on after the end of a record that is there.
    pub fn after(disk: SimDisk, chain: &Chain) -> Maker {
        Maker {
            disk,
            areas: chain.areas,
            end: chain.end,
            last: chain.last,
            next_no: chain.next_no,
            place: 0,
            known: HashMap::new(),
        }
    }

    /// Adds one group to the record.
    pub fn group(&mut self, now: u64, who: u8, recs: &[Body]) {
        let mut data = Vec::new();
        for (kind, body) in recs {
            data.extend(kind.to_le_bytes());
            data.extend([0, 0]);
            data.extend((body.len() as u32).to_le_bytes());
            data.extend(self.next_no.to_le_bytes());
            data.extend(now.to_le_bytes());
            data.extend(body);
            self.next_no += 1;
        }
        let parts: Vec<&[u8]> = data.chunks(4008).collect();
        for (i, part) in parts.iter().enumerate() {
            let flags = (i == 0) as u16 | ((i + 1 == parts.len()) as u16) << 1;
            let mut block = [0; 4096];
            block[..8].copy_from_slice(b"PILOTREC");
            block[8..16].copy_from_slice(&self.end.to_le_bytes());
            block[16..18].copy_from_slice(&flags.to_le_bytes());
            block[18..20].copy_from_slice(&(part.len() as u16).to_le_bytes());
            block[20] = who;
            block[24..56].copy_from_slice(&self.last);
            block[56..56 + part.len()].copy_from_slice(part);
            let (block, last) = sealed(block);
            self.disk.set(self.areas.rec_start + self.end, block);
            self.last = last;
            self.end += 1;
        }
    }

    /// Writes a page or a node, or finds that its bytes are there already.
    fn store(&mut self, block: Block, dice: &mut Dice) -> Link {
        if block == [0; 4096] {
            return (0, [0; 24]);
        }
        let all = sum(&block);
        if let Some(link) = self.known.get(&all) {
            return *link;
        }
        self.place += if dice.chance(20) { 2 } else { 1 };
        let at = self.areas.page_start + self.place - 1;
        self.disk.set(at, block);
        let link = (at, all[..24].try_into().unwrap());
        self.known.insert(all, link);
        link
    }

    fn node(&mut self, links: &[Link], dice: &mut Dice) -> Link {
        let mut block = [0; 4096];
        for (place, (at, sum)) in block.chunks_exact_mut(32).zip(links) {
            place[..8].copy_from_slice(&at.to_le_bytes());
            place[8..].copy_from_slice(sum);
        }
        self.store(block, dice)
    }

    /// Writes a whole tree, and shares with the earlier ones what is equal.
    fn tree(&mut self, image: &Image, dice: &mut Dice) -> Link {
        let mut links: Vec<Link> = (0..image.leaves.len() as u32 * 128)
            .map(|page| self.store(image.bytes(page), dice))
            .collect();
        for _ in 0..3 {
            links = links
                .chunks(128)
                .map(|refs| self.node(refs, dice))
                .collect();
        }
        links[0]
    }

    /// Two worlds, and as many moments as in `starts`, which both have.
    pub fn worlds(&mut self, starts: &[Start], now: u64, dice: &mut Dice) {
        let pages = starts[0].image.pages;
        let mut recs = vec![(1, Put::new().raw(&dice.bytes(16)).str(b"floorsim").done())];
        for world in 0..2 {
            let name = format!("world {world}");
            let body = Put::new().u8(world).u32(pages).u8(3).str(name.as_bytes());
            recs.push((3, body.done()));
        }
        self.group(now, 255, &recs);
        for (moment, start) in (0u32..).zip(starts) {
            let (at, sum) = self.tree(&start.image, dice);
            for world in 0..2 {
                let body = Put::new()
                    .u8(world)
                    .u32(moment)
                    .u32(moment.saturating_sub(1))
                    .u8(start.why)
                    .u32(start.step)
                    .u64(at)
                    .raw(&sum)
                    .u32(0)
                    .str(&start.regs)
                    .str(b"shared");
                self.group(start.time, world, &[(4, body.done())]);
            }
        }
    }
}
