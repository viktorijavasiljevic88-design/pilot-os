//! The driver against a device that this test plays, built from the text of
//! virtio 1.2. It reads the queue only through the addresses that the driver
//! has put into the registers.

use abi::StartInfo;
use histfmt::Fail;
use history::disk::{Drive, MOST};
use history::virtio::Virtio;
use std::cell::RefCell;
use std::rc::Rc;

const BLOCKS: usize = 300;
const MUL: u32 = 4;
const BELL: u16 = 3;

/// Memory that the driver and the device share, on whole pages.
struct Shared(*mut u8);

impl Shared {
    fn new(bytes: usize) -> Shared {
        let bytes = vec![0u8; bytes + 4096].leak();
        let at = bytes.as_ptr().align_offset(4096);
        Shared(bytes[at..].as_mut_ptr())
    }

    fn get<T>(&self, at: usize) -> T {
        unsafe { self.0.add(at).cast::<T>().read_volatile() }
    }

    fn set<T>(&self, at: usize, value: T) {
        unsafe { self.0.add(at).cast::<T>().write_volatile(value) }
    }
}

/// Reads memory at an address that the driver gave.
fn at<T>(address: u64) -> T {
    unsafe { (address as *const T).read_unaligned() }
}

struct Device {
    common: Shared,
    notify: Shared,
    config: Shared,
    pool: Shared,
    disk: Vec<u8>,
    done: u16,
    /// It answers only at every n-th look: so many times the driver wakes up for nothing.
    lazy: u32,
    looks: u32,
    /// The answer byte of the next request.
    answer: u8,
    flushes: u32,
    longest: usize,
}

impl Device {
    fn new() -> Rc<RefCell<Device>> {
        let device = Device {
            common: Shared::new(64),
            notify: Shared::new(4096),
            config: Shared::new(64),
            pool: Shared::new(4 << 20),
            disk: (0..BLOCKS * 4096).map(|i| (i / 4096) as u8).collect(),
            done: 0,
            lazy: 1,
            looks: 0,
            answer: 0,
            flushes: 0,
            longest: 0,
        };
        device.common.set(4, (1u32 << 9) | 3); // the features, the same in both halves
        device.common.set(24, 256u16);
        device.common.set(26, 0xFFFFu16);
        device.common.set(30, BELL);
        device.notify.set(BELL as usize * MUL as usize, 0xFFFFu16);
        device.config.set(0, BLOCKS as u64 * 8);
        Rc::new(RefCell::new(device))
    }

    fn info(&self) -> StartInfo {
        let mut info: StartInfo = unsafe { std::mem::zeroed() };
        info.dma = self.pool.0 as u64;
        info.dev_common = self.common.0 as u64;
        info.dev_notify = self.notify.0 as u64;
        info.dev_notify_mul = MUL;
        info.dev_cfg = self.config.0 as u64;
        info
    }

    /// What the device does while the driver sleeps.
    fn look(&mut self) {
        self.looks += 1;
        if !self.looks.is_multiple_of(self.lazy) {
            return;
        }
        assert_eq!(
            self.common.get::<u8>(20),
            0b1111,
            "the driver has said DRIVER_OK"
        );
        assert_eq!(self.common.get::<u16>(28), 1, "the queue is on");
        assert_eq!(
            self.notify.get::<u16>(BELL as usize * MUL as usize),
            0,
            "the bell was rung"
        );
        let size = self.common.get::<u16>(24);
        let places: [u64; 3] = [32, 40, 48].map(|at| self.common.get(at));
        let [table, asked, done] = places;
        let sent: u16 = at(asked + 2);
        assert_eq!(sent, self.done.wrapping_add(1), "one request at a time");
        let first: u16 = at(asked + 4 + 2 * (self.done % size) as u64);
        let pool = self.pool.0 as u64..self.pool.0 as u64 + (4 << 20);
        let (mut pieces, mut next) = (Vec::new(), first);
        loop {
            assert!(next < size && pieces.len() < size as usize);
            let entry = table + 16 * next as u64;
            let (address, len): (u64, u32) = (at(entry), at(entry + 8));
            let (flags, then): (u16, u16) = (at(entry + 12), at(entry + 14));
            assert!(pool.contains(&address) && address + len as u64 <= pool.end);
            pieces.push((address, len as usize, flags & 2 != 0));
            next = then;
            if flags & 1 == 0 {
                break;
            }
        }
        let head = pieces.remove(0);
        assert_eq!((head.1, head.2), (16, false));
        let (kind, sector): (u32, u64) = (at(head.0), at(head.0 + 8));
        let answer = pieces.pop().unwrap();
        assert_eq!((answer.1, answer.2), (1, true));
        let place = sector as usize * 512;
        match (kind, pieces.as_slice()) {
            (0, [(to, len, true)]) => unsafe {
                self.disk[place..place + len]
                    .as_ptr()
                    .copy_to(*to as *mut u8, *len)
            },
            (1, [(from, len, false)]) => unsafe {
                self.disk[place..place + len]
                    .as_mut_ptr()
                    .copy_from(*from as *const u8, *len)
            },
            (4, []) => self.flushes += 1,
            other => panic!("not a request: {other:?}"),
        }
        self.longest = self.longest.max(pieces.first().map_or(0, |piece| piece.1));
        unsafe { (answer.0 as *mut u8).write_volatile(self.answer) };
        self.notify.set(BELL as usize * MUL as usize, 0xFFFFu16);
        self.done = sent;
        unsafe { ((done + 2) as *mut u16).write_volatile(sent) };
    }
}

fn start(device: &Rc<RefCell<Device>>) -> Result<Virtio<impl FnMut()>, &'static str> {
    let (info, other) = (device.borrow().info(), device.clone());
    unsafe { Virtio::start(&info, move || other.borrow_mut().look()) }
}

#[test]
fn reads_writes_and_flushes() {
    let device = Device::new();
    device.borrow_mut().lazy = 3;
    let mut drive = start(&device).unwrap();
    assert_eq!(drive.blocks(), BLOCKS as u64);
    let mut bytes = vec![0; MOST * 4096];
    drive.read(200, &mut bytes).unwrap();
    assert!((0..MOST).all(|i| bytes[i * 4096..][..4096] == [(200 + i) as u8; 4096]));
    drive.write(10, &[0xAB; 3 * 4096]).unwrap();
    drive.read(9, &mut bytes[..5 * 4096]).unwrap();
    let first: Vec<u8> = (0..5).map(|i| bytes[i * 4096 + 4095]).collect();
    assert_eq!(first, [9, 0xAB, 0xAB, 0xAB, 13]);
    drive.flush().unwrap();
    assert_eq!(
        (device.borrow().flushes, device.borrow().longest),
        (1, 256 * 1024)
    );
    // The counters have 16 bits, and they go round.
    for _ in 0..70_000 {
        drive.flush().unwrap();
    }
    assert_eq!(device.borrow().flushes, 70_001);
}

#[test]
fn a_bad_answer_or_a_bad_length_is_an_error() {
    let device = Device::new();
    let mut drive = start(&device).unwrap();
    let mut bytes = vec![0; (MOST + 1) * 4096];
    device.borrow_mut().answer = 1;
    assert_eq!(drive.read(0, &mut bytes[..4096]), Err(Fail::Io));
    assert_eq!(drive.write(0, &bytes[..4096]), Err(Fail::Io));
    assert_eq!(drive.flush(), Err(Fail::Io));
    device.borrow_mut().answer = 0;
    let looks = device.borrow().looks;
    assert_eq!(
        drive.read(0, &mut bytes),
        Err(Fail::Io),
        "more than one request may have"
    );
    assert_eq!(drive.read(0, &mut []), Err(Fail::Io));
    assert_eq!(drive.write(0, &bytes[..100]), Err(Fail::Io));
    assert_eq!(drive.read(BLOCKS as u64, &mut bytes[..4096]), Err(Fail::Io));
    assert_eq!(
        drive.write(BLOCKS as u64 - 1, &bytes[..8192]),
        Err(Fail::Io)
    );
    assert_eq!(drive.read(u64::MAX, &mut bytes[..4096]), Err(Fail::Io));
    assert_eq!(
        device.borrow().looks,
        looks,
        "the device was not asked at all"
    );
    drive.read(BLOCKS as u64 - 1, &mut bytes[..4096]).unwrap();
}

#[test]
fn a_device_that_does_not_fit_is_refused() {
    let change: [fn(&Device); 4] = [
        |device| device.common.set(4, 3u32),       // no flush
        |device| device.common.set(4, 1u32 << 9),  // an old device, or one beside the IOMMU
        |device| device.common.set(24, 2u16),      // a queue of two
        |device| device.common.set(30, 0x4000u16), // a bell outside of its registers
    ];
    for change in change {
        let device = Device::new();
        change(&device.borrow());
        assert!(start(&device).is_err());
        let status: u8 = device.borrow().common.get(20);
        assert_eq!(status & 4, 0, "it was never told to work");
    }
}
