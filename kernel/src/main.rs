//! The Pilot OS kernel (contract, sections 4 to 7).
//!
//! It runs floor programs and worlds in ring 3:
//!
//! | File         | What                                                        |
//! |--------------|-------------------------------------------------------------|
//! | `main.rs`    | the start, in the order of section 4                        |
//! | `cpu.rs`     | ports, special registers, GDT, TSS, IDT                     |
//! | `trap.rs`    | every way into the kernel: interrupts, exceptions, `syscall` |
//! | `kernel.rs`  | the kernel's state, RESET, the one way back to ring 3        |
//! | `calls.rs`   | the kernel calls of section 7                                |
//! | `sched.rs`   | who runs (7.2)                                               |
//! | `program.rs` | floor programs and their memory (5.2)                        |
//! | `world.rs`   | worlds: their memory, spaces and context (5.3, 5.4, 6, 7)    |
//! | `wire.rs`    | wires, queues, the gate, the keys (6)                        |
//! | `mem.rs`     | free memory, page tables, checked access to program memory   |
//! | `chips.rs`   | interrupt controllers, timer, clock, keyboard                |
//! | `device.rs`  | the disk and the network card: find, reset, interrupt        |
//! | `pci.rs`     | what a PCI device says about itself, checked                 |
//! | `iommu.rs`   | the IOMMU: on, and what it has refused                       |
//! | `fence.rs`   | the tables that the IOMMU reads (5.5), and its fault records |
//! | `console.rs` | COM1                                                         |
//! | `time.rs`    | the date                                                     |
//!
//! The parts without hardware in them (`sched`, `wire`, `time`, `pci`,
//! `fence`, and the file reader shared with the boot program) are tested on an
//! ordinary computer with `cargo test -p kernel`. Everything else is tested
//! in QEMU by the scripts in `kernel/devtests`.
//!
//! The kernel uses no library from outside (7.3): only `abi` and `checks`.
#![cfg_attr(target_os = "none", no_std, no_main)]
// On an ordinary computer only the tests use these parts.
#![cfg_attr(not(target_os = "none"), allow(dead_code))]

// The reader of program files is the same code as in the boot program: one
// source file, compiled into both. Its tests run with `cargo test -p boot`.
#[cfg(target_os = "none")]
#[path = "../../boot/src/elf.rs"]
mod elf;
mod fence;
mod pci;
mod sched;
mod time;
mod wire;

#[cfg(target_os = "none")]
mod calls;
#[cfg(target_os = "none")]
mod chips;
#[cfg(target_os = "none")]
mod console;
#[cfg(target_os = "none")]
mod cpu;
#[cfg(target_os = "none")]
mod device;
#[cfg(target_os = "none")]
mod iommu;
#[cfg(target_os = "none")]
mod kernel;
#[cfg(target_os = "none")]
mod mem;
#[cfg(target_os = "none")]
mod program;
#[cfg(target_os = "none")]
mod trap;
#[cfg(target_os = "none")]
mod world;

#[cfg(target_os = "none")]
mod start {
    use crate::device::{self, CARD, DISK, Device, WANTED};
    use crate::iommu::Iommu;
    use crate::kernel::kernel;
    use crate::program::{NAMES, State};
    use crate::wire::{QUEUE_BYTES, Queue};
    use crate::{console, cpu, mem, println, stop, trap};
    use abi::{ABI, BOOT_MAGIC, BootInfo, HISTORY, LOOK_RUNNING, NET, PAGE, Range};

    /// The names of the broken builds that are inside this image (15.8).
    /// tools/build.py gives the name it was asked for; a kernel that was
    /// built by hand knows at least its own features.
    fn broken_builds() -> impl Iterator<Item = &'static str> {
        let asked = option_env!("PILOT_BAD").unwrap_or("");
        let own = [
            (cfg!(feature = "bad_copy"), "bad_copy"),
            (cfg!(feature = "bad_compat"), "bad_compat"),
            (cfg!(feature = "bad_stop_net"), "bad_stop_net"),
            (cfg!(feature = "bad_stop_forget"), "bad_stop_forget"),
            (cfg!(feature = "bad_late_go"), "bad_late_go"),
            (cfg!(feature = "bad_tick"), "bad_tick"),
            (cfg!(feature = "bad_fence"), "bad_fence"),
            (cfg!(feature = "bad_nofence_ok"), "bad_nofence_ok"),
            (cfg!(feature = "bad_world_ro"), "bad_world_ro"),
            (cfg!(feature = "bad_dirty"), "bad_dirty"),
            (cfg!(feature = "bad_regs"), "bad_regs"),
            (cfg!(feature = "bad_nothing"), "bad_nothing"),
            (cfg!(feature = "shake_spaces"), "shake_spaces"),
        ];
        let own = own
            .into_iter()
            .filter(move |(on, name)| *on && *name != asked)
            .map(|(_, name)| name);
        Some(asked)
            .into_iter()
            .filter(|name| !name.is_empty())
            .chain(own)
    }

    /// Where the boot program jumps to, with the address of the `BootInfo`
    /// in rdi, on the kernel stack, with interrupts off.
    #[unsafe(no_mangle)]
    extern "C" fn _start(boot: &'static BootInfo) -> ! {
        console::start();
        // The first line on COM1 names the broken builds (15.8).
        let mut line = console::Com1;
        let _ = core::fmt::Write::write_str(&mut line, "Pilot OS kernel. Broken builds:");
        let mut none = true;
        for name in broken_builds() {
            let _ = core::fmt::Write::write_fmt(&mut line, format_args!(" {name}"));
            none = false;
        }
        println!("{}", if none { " none" } else { "" });
        if boot.magic != BOOT_MAGIC || boot.abi != ABI {
            stop!("the boot program and the kernel do not fit together");
        }

        // SAFETY: the start is the first way into the kernel; nothing else runs yet.
        let k = unsafe { kernel() };
        k.boot = Some(boot);

        // 1. Own GDT, TSS, IDT and stacks. Remove the 1:1 map.
        cpu::tables();
        k.frames.top = cpu::cr3();
        mem::remove_low_half(k.frames.top);

        // 2. Control registers.
        if !cpu::registers() {
            println!("no UMIP");
        }
        println!("start {}", boot.starts);
        let [a, b, c, d] = [0, 8, 16, 24]
            .map(|at| u64::from_be_bytes(boot.floor_sum[at..at + 8].try_into().unwrap()));
        println!("floor_sum {a:016x}{b:016x}{c:016x}{d:016x}");

        // The free memory, and the screen for the red bar of "the PC stops".
        k.frames.fill(&boot.ram[..(boot.n_ram as usize).min(64)]);
        let (base, len) = (boot.fb, boot.fb_stride as u64 * boot.fb_height as u64 * 4);
        let screen = k.frames.show_kernel(Range { base, len });
        k.screen = (screen, boot.fb_stride, boot.fb_format);

        // 3. Interrupt controllers, timer, clock; and the keyboard's way in.
        k.chips.start(boot, &mut k.frames);

        // 4. Bus mastering off for every device on PCI bus 0. Where are the two that we use?
        device::bus_mastering_off();
        let functions = WANTED.map(device::find);

        // 5. The IOMMU on with empty tables: now every device is refused. Then
        // a pool for each of the two (5.5). They get their bus mastering last,
        // when both are found to be good.
        if boot.iommu == 0 && !cfg!(feature = "bad_nofence_ok") {
            stop!("this PC has no usable IOMMU");
        }
        let (at, frames) = (boot.iommu, &mut k.frames);
        k.iommu = (at != 0).then(|| Iommu::start(at, &k.chips, frames));
        let open = |n: usize| Device::open(WANTED[n], functions[n], &k.chips, frames);
        for (number, device) in [DISK, CARD].map(open).into_iter().enumerate() {
            if let Some(iommu) = &k.iommu {
                iommu.let_in(&device, number as u8 + 1, &k.chips, &mut k.frames);
            }
            device.function.bus_mastering(true);
            k.devices[number] = Some(device);
        }

        // 6. Wires, programs and worlds. The gate is closed.
        // `MEM name phys len` (section 4): the numbers are hex with 0x. One
        // line for both directions of a wire, and one line for each program,
        // whose memory is one piece. So is the memory of a world today, but
        // only the tests count on it (7.3).
        println!("MEM kernel {:#x} {:#x}", boot.kernel.base, boot.kernel.len);
        for (number, wire) in k.wires.iter_mut().enumerate() {
            let pages = (2 * QUEUE_BYTES as u64).div_ceil(PAGE);
            let at = k.frames.take(pages);
            // SAFETY: fresh memory, QUEUE_BYTES for each direction, used by this wire alone.
            wire.queue = unsafe {
                [
                    Queue::new(mem::at(at)),
                    Queue::new(mem::at(at).add(QUEUE_BYTES)),
                ]
            };
            println!("MEM wire{number} {at:#x} {:#x}", pages * PAGE);
        }
        for (id, name) in NAMES.iter().enumerate() {
            let device = match id as u8 {
                HISTORY => k.devices[DISK].as_mut(),
                NET => k.devices[CARD].as_mut(),
                _ => None,
            };
            if k.programs[id].build(id, boot, device, &mut k.frames) {
                let memory = k.programs[id].memory;
                println!("MEM {name} {:#x} {:#x}", memory.base, memory.len);
            } else {
                println!("no program {name} in this build");
            }
        }
        for (device, name) in k.devices.iter().flatten().zip(["history", "net"]) {
            let pool = device.pool;
            println!("MEM pool {name} {:#x} {:#x}", pool.base, pool.len);
        }
        if k.programs[NET as usize].state != State::Frozen {
            k.card.state = LOOK_RUNNING;
        }
        for (number, world) in k.worlds.iter_mut().enumerate() {
            let count = boot.world_pages[number];
            if count == 0 {
                println!("no world {number} in this build");
                continue;
            }
            world.build(count, &mut k.frames);
            let at = world.pages.for_reading(0).unwrap_or(0);
            println!("MEM world {number} {at:#x} {:#x}", count as u64 * PAGE);
            k.programs[HISTORY as usize].show_world(number, world, &mut k.frames);
        }
        println!("kernel ready, {} MB of memory left", k.frames.left() >> 20);
        // SAFETY: the start is over; the state is let go, and `run` takes it.
        unsafe { trap::leave() }
    }

    #[panic_handler]
    fn panic(info: &core::panic::PanicInfo) -> ! {
        stop!("the kernel found a fault in itself: {info}")
    }
}

#[cfg(not(target_os = "none"))]
fn main() {}
