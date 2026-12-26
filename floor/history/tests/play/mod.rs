//! A kernel that a test plays, with the calls that history makes (contract,
//! section 7), and the memory of the worlds. The tests of the door use it too.
#![allow(dead_code)]

#[path = "../../../../crates/histfmt/tests/common/mod.rs"]
pub mod common;

use abi::LEASE;
use common::Memory;
use histfmt::Pages;
use history::keeper::Kernel;
use std::cell::{RefCell, RefMut};
use std::rc::Rc;

pub const SECOND: u64 = 1_000_000_000;
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum State {
    Empty,
    Paused,
    Running,
    Broken,
}

pub struct World {
    pub memory: Memory,
    pub regs: Vec<u8>,
    pub state: State,
    pub ran: bool,
    pub lease: u64,
    /// Since when something is there that history has not taken.
    pub unsaved: Option<u64>,
}

pub struct Play {
    pub now: u64,
    pub worlds: Vec<World>,
    pub said: Vec<String>,
}

/// The kernel of section 7, as far as history sees it.
#[derive(Clone)]
pub struct Fake(Rc<RefCell<Play>>);

/// `memory` gives a reference that lives longer than a `RefMut`, so the pages
/// go through this.
pub struct Window {
    play: Rc<RefCell<Play>>,
    world: usize,
}

pub struct Calls {
    fake: Fake,
    windows: Vec<Window>,
}

impl Pages for Window {
    fn count(&self) -> u32 {
        self.play.borrow().worlds[self.world].memory.count()
    }

    fn read(&self, page: u32, to: &mut [u8; 4096]) {
        let play = self.play.borrow();
        assert_ne!(
            play.worlds[self.world].state,
            State::Running,
            "looks into a running world"
        );
        play.worlds[self.world].memory.read(page, to);
    }

    fn write(&mut self, page: u32, from: &[u8; 4096]) {
        let mut play = self.play.borrow_mut();
        assert_ne!(
            play.worlds[self.world].state,
            State::Running,
            "writes into a running world"
        );
        play.worlds[self.world].memory.write(page, from);
    }
}

impl Fake {
    /// A kernel with so many worlds, all Empty, of these many pages each.
    pub fn new(worlds: usize, pages: u32) -> Fake {
        let world = || World {
            memory: Memory::new(pages),
            regs: Vec::new(),
            state: State::Empty,
            ran: false,
            lease: 0,
            unsaved: None,
        };
        let worlds = (0..worlds).map(|_| world()).collect();
        let now = 7 * SECOND;
        Fake(Rc::new(RefCell::new(Play {
            now,
            worlds,
            said: Vec::new(),
        })))
    }

    pub fn get(&self) -> RefMut<'_, Play> {
        self.0.borrow_mut()
    }

    /// Since the start, and since 1970.
    pub fn now(&self) -> (u64, u64) {
        let now = self.get().now;
        (now, now + 1_000_000 * SECOND)
    }

    pub fn calls(&self) -> Calls {
        let count = self.get().worlds.len();
        let window = |world| Window {
            play: self.0.clone(),
            world,
        };
        Calls {
            fake: self.clone(),
            windows: (0..count).map(window).collect(),
        }
    }

    pub fn may_run(&self, w: usize) -> bool {
        let play = self.get();
        play.worlds[w].state == State::Running && play.now < play.worlds[w].lease
    }

    /// The world runs a moment and writes a page. False: it may not.
    pub fn work(&self, w: usize, page: usize, byte: u8) -> bool {
        let may = self.may_run(w);
        let mut play = self.get();
        let now = play.now;
        let world = &mut play.worlds[w];
        if may {
            world.memory.fill(page, byte);
            world.regs = vec![byte; 5];
            world.ran = true;
            world.unsaved.get_or_insert(now);
        }
        may
    }

    pub fn page(&self, w: usize, page: usize) -> u8 {
        self.get().worlds[w].memory.pages[page][9]
    }
}

impl Kernel for Calls {
    fn now(&self) -> (u64, u64) {
        self.fake.now()
    }

    fn say(&mut self, text: &str) {
        assert!(text.len() <= 200, "SAY takes 200 bytes");
        self.fake.get().said.push(text.into());
    }

    fn pause(&mut self, world: u8) -> bool {
        let mut play = self.fake.get();
        let world = &mut play.worlds[world as usize];
        if world.state == State::Running {
            world.state = State::Paused;
        }
        world.ran && world.state != State::Empty
    }

    fn take(&mut self, world: u8, written: &mut [u64]) -> Option<Vec<u8>> {
        let mut play = self.fake.get();
        let world = &mut play.worlds[world as usize];
        assert_ne!(world.state, State::Running);
        if world.state == State::Empty {
            return None;
        }
        written.copy_from_slice(&world.memory.take());
        // That it does not run if the save then fails, other tests show.
        (world.ran, world.unsaved) = (false, None);
        Some(world.regs.clone())
    }

    fn put(&mut self, world: u8, regs: &[u8]) -> bool {
        let mut play = self.fake.get();
        let world = &mut play.worlds[world as usize];
        assert_ne!(world.state, State::Running);
        if regs == b"bad" {
            return false;
        }
        world.memory.take();
        (world.regs, world.ran, world.unsaved) = (regs.to_vec(), false, None);
        world.state = State::Paused;
        true
    }

    fn run(&mut self, world: u8, lease: u64) -> bool {
        let mut play = self.fake.get();
        let now = play.now;
        let world = &mut play.worlds[world as usize];
        assert!(lease <= now + LEASE);
        if world.state != State::Paused {
            assert_eq!(
                world.state,
                State::Broken,
                "RUN of a world that is not paused"
            );
            return false;
        }
        if lease > now
            && let Some(since) = world.unsaved
        {
            // "No record, no run": a new lease only for what is on disk, or
            // while the save that is due every 10 s is not late.
            assert!(now - since <= 10 * SECOND, "unsaved for {} ns", now - since);
        }
        (world.state, world.lease) = (State::Running, lease);
        true
    }

    fn memory(&mut self, world: u8) -> &mut dyn Pages {
        &mut self.windows[world as usize]
    }
}
