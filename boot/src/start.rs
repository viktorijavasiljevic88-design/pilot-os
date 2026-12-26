//! The seven steps of the boot program, in the order of section 4.

use crate::acpi::{self, Device, Keyboard};
use crate::elf::Elf;
use crate::ram::Ram;
use crate::tables::{self, NO_RUN, Tables, WRITE};
use abi::layout::{DIRECT_MAP, KERNEL_BASE, KERNEL_STACKS};
use abi::{ABI, BOOT_MAGIC, BootInfo, PROGRAM_FILES, Range, WORLDS};
use core::arch::asm;
use core::arch::x86_64::{__cpuid, __cpuid_count};
use core::fmt::{self, Write};
use core::sync::atomic::{AtomicBool, Ordering};
use sha2::{Digest, Sha256};
use uefi::boot::{
    self, AllocateType, MemoryType, OpenProtocolAttributes, OpenProtocolParams, SearchType,
};
use uefi::mem::memory_map::MemoryMap;
use uefi::proto::console::gop::{GraphicsOutput, Mode, PixelFormat};
use uefi::runtime::{self, VariableAttributes, VariableVendor};
use uefi::table::cfg::ConfigTableEntry;
use uefi::{CStr16, Identify, Status, cstr16, guid, system};

/// The kernel file and the six program files, in the order of
/// `BootInfo.programs`. tools/build.py names each file in an environment
/// variable. A program that is not built yet is an empty file.
static KERNEL: &[u8] = include_bytes!(env!("PILOT_KERNEL"));
static PROGRAMS: [&[u8]; 6] = [
    include_bytes!(env!("PILOT_SCREEN")),
    include_bytes!(env!("PILOT_HISTORY")),
    include_bytes!(env!("PILOT_DOOR")),
    include_bytes!(env!("PILOT_SENDER")),
    include_bytes!(env!("PILOT_NET")),
    include_bytes!(env!("PILOT_PORT")),
];

const PAGE: u64 = 4096;

/// How many pages of memory each world gets; 0 = this image has no such
/// world. "The tool puts the world sizes into the boot file" (section 15.2):
/// tools/build.py, and later the image tool, finds the mark in the finished
/// file and writes the numbers behind it.
#[repr(C)]
struct WorldSizes {
    mark: [u8; 16],
    pages: [u32; WORLDS as usize],
}
#[used]
static WORLD_SIZES: WorldSizes = WorldSizes {
    mark: *b"PILOT WORLD SIZE",
    pages: [0; WORLDS as usize],
};

// ---------------------------------------------------------------------------
// Saying something, and stopping
// ---------------------------------------------------------------------------

/// True once the firmware's services are gone. From then on only the first
/// serial port can carry a message.
static ALONE: AtomicBool = AtomicBool::new(false);

struct Com1;

impl Write for Com1 {
    fn write_str(&mut self, text: &str) -> fmt::Result {
        for byte in text.bytes() {
            // SAFETY: ports 0x3F8 to 0x3FF are the first serial port of a PC.
            // The firmware has set it up. A port that never gets ready is skipped.
            unsafe {
                let mut tries = 100_000;
                let mut state: u8 = 0;
                while state & 0x20 == 0 && tries > 0 {
                    asm!("in al, dx", in("dx") 0x3FDu16, out("al") state);
                    tries -= 1;
                }
                asm!("out dx, al", in("dx") 0x3F8u16, in("al") byte);
            }
        }
        Ok(())
    }
}

fn say(text: fmt::Arguments) {
    if ALONE.load(Ordering::Relaxed) {
        let _ = writeln!(Com1, "{text}");
    } else {
        uefi::println!("{text}");
    }
}

macro_rules! say {
    ($($text:tt)*) => { say(format_args!($($text)*)) };
}

/// Says why Pilot OS does not start, and stops this PC for good.
fn stop(text: fmt::Arguments) -> ! {
    say(text);
    loop {
        // SAFETY: the processor sleeps and nothing wakes it.
        unsafe { asm!("cli", "hlt") };
    }
}

macro_rules! stop {
    ($($text:tt)*) => { stop(format_args!($($text)*)) };
}

#[panic_handler]
fn panic(info: &core::panic::PanicInfo) -> ! {
    stop!("Pilot OS cannot start. The boot program found a fault in itself: {info}")
}

// ---------------------------------------------------------------------------
// Step 1: the processor
// ---------------------------------------------------------------------------

fn check_processor() {
    let leaf = |number: u32| {
        // Asking for more than the processor knows gives rubbish, so ask how far it goes first.
        if number > __cpuid(number & 0x8000_0000).eax {
            return [0; 3];
        }
        let found = __cpuid_count(number, 0);
        [found.ebx, found.ecx, found.edx]
    };
    let ([_, one_c, one_d], [seven_b, ..], [_, _, more_d]) = (leaf(1), leaf(7), leaf(0x8000_0001));
    let needed = [
        ("NX", more_d >> 20),
        ("FXSAVE", one_d >> 24),
        ("SSE2", one_d >> 26),
        ("SMEP", seven_b >> 7),
        ("SMAP", seven_b >> 20),
        ("RDRAND", one_c >> 30),
    ];
    for (name, bit) in needed {
        if bit & 1 == 0 {
            stop!("Pilot OS cannot run on this PC: {name} is missing.");
        }
    }
    let cr4: u64;
    // SAFETY: reading a control register changes nothing. The firmware runs us in ring 0.
    unsafe { asm!("mov {}, cr4", out(reg) cr4, options(nomem, nostack)) };
    // Five-level page tables are on at hand-over (CR4, bit 12). The tables
    // of step 7 have four levels, and the number of levels cannot be changed
    // here. The words are those of section 4, step 1.
    if cr4 & (1 << 12) != 0 {
        stop!("Pilot OS cannot run on this PC: five-level page tables are on.");
    }
}

// ---------------------------------------------------------------------------
// Step 2: the screen mode
// ---------------------------------------------------------------------------

struct Screen {
    memory: u64,
    per_line: u32,
    format: u32,
}

fn set_screen_mode() -> Screen {
    let fits = |mode: &Mode| {
        let info = mode.info();
        info.resolution() == (1024, 768)
            && matches!(info.pixel_format(), PixelFormat::Rgb | PixelFormat::Bgr)
    };
    let screens = boot::locate_handle_buffer(SearchType::ByProtocol(&GraphicsOutput::GUID));
    for &handle in screens.iter().flat_map(|all| all.iter()) {
        let params = OpenProtocolParams {
            handle,
            agent: boot::image_handle(),
            controller: None,
        };
        // SAFETY: we only look and set the mode, and keep nothing of the
        // firmware's after this function. Taking the screen for ourselves
        // alone would cut the firmware's own text off it.
        let opened = unsafe {
            boot::open_protocol::<GraphicsOutput>(params, OpenProtocolAttributes::GetProtocol)
        };
        let Ok(mut screen) = opened else { continue };
        let Some(mode) = screen.modes().find(fits) else {
            continue;
        };
        if screen.set_mode(&mode).is_ok() {
            let now = screen.current_mode_info();
            return Screen {
                memory: screen.frame_buffer().as_mut_ptr() as u64,
                per_line: now.stride() as u32,
                // UEFI's numbers are the ones of `abi::FB_RGB` and `abi::FB_BGR`.
                format: now.pixel_format() as u32,
            };
        }
    }
    // The words of section 4, step 2.
    stop!(
        "This PC has no 1024 x 768 screen mode with 32-bit colour. Pilot OS does not start without it."
    )
}

// ---------------------------------------------------------------------------
// Step 3: ACPI
// ---------------------------------------------------------------------------

/// A table in the PC's memory, as bytes. Its own length field says how long it is.
///
/// # Safety
/// `address` must be the address of an ACPI table, as the firmware gave it.
unsafe fn table(address: u64) -> &'static [u8] {
    // SAFETY: every ACPI table starts with 4 bytes of name and 4 of length.
    let length = acpi::length(unsafe { core::slice::from_raw_parts(address as *const u8, 8) });
    // SAFETY: the firmware keeps the whole table in memory for good.
    unsafe { core::slice::from_raw_parts(address as *const u8, length.unwrap_or(0)) }
}

fn find_table(name: &[u8; 4]) -> Option<&'static [u8]> {
    let acpi2 = |all: &[ConfigTableEntry]| {
        all.iter()
            .find(|e| e.guid == ConfigTableEntry::ACPI2_GUID)
            .map(|e| e.address)
    };
    let root = system::with_config_table(acpi2)?;
    // SAFETY: the firmware says an ACPI 2 root table is here. It holds the
    // address of the list of all tables at byte 24.
    let list = unsafe { table(root.cast::<u64>().byte_add(24).read_unaligned()) };
    // SAFETY: the list names the addresses of the tables. 0 is not one.
    let mut all = acpi::listed(list)
        .filter(|a| *a != 0)
        .map(|a| unsafe { table(a) });
    all.find(|t| acpi::is(t, name))
}

/// One 32-bit value from the settings of a device on PCI bus 0, by ports 0xCF8 and 0xCFC.
fn pci_read(device: u8, function: u8, offset: u8) -> u32 {
    let address = 0x8000_0000 | (device as u32) << 11 | (function as u32) << 8 | offset as u32;
    let value: u32;
    // SAFETY: these two ports are how every PC reads the settings of its PCI devices.
    unsafe {
        asm!("out dx, eax", in("dx") 0xCF8u16, in("eax") address);
        asm!("in eax, dx", in("dx") 0xCFCu16, out("eax") value);
    }
    value
}

/// Every device that is really there on PCI bus 0, to compare with the list of the IOMMU.
fn devices_on_bus_0() -> ([Device; 256], usize) {
    let (mut found, mut count) = ([(0, 0); 256], 0);
    for device in 0..32 {
        // A device with bit 7 in its header type has up to eight functions.
        let many = pci_read(device, 0, 0x0C) & 0x80_0000 != 0;
        for function in 0..if many { 8 } else { 1 } {
            if pci_read(device, function, 0) & 0xFFFF != 0xFFFF {
                found[count] = (device, function);
                count += 1;
            }
        }
    }
    (found, count)
}

fn read_acpi() -> (u64, Keyboard) {
    let (devices, count) = devices_on_bus_0();
    let iommu = find_table(b"DMAR").and_then(|dmar| acpi::iommu(dmar, &devices[..count]));
    // The broken build goes on without the fence, with 0 as the address.
    #[cfg(feature = "bad_nofence_ok")]
    let iommu = Some(iommu.unwrap_or(0));
    let Some(iommu) = iommu else {
        stop!("This PC has no usable IOMMU. Pilot OS does not start without it.");
    };
    // The words of section 4, step 3, for a PC without an I/O APIC.
    let Some(keyboard) = find_table(b"APIC").and_then(acpi::keyboard) else {
        stop!("This PC has no I/O APIC. Pilot OS does not start without it.");
    };
    (iommu, keyboard)
}

// ---------------------------------------------------------------------------
// Step 4: the two saved values
// ---------------------------------------------------------------------------

const VENDOR: VariableVendor = VariableVendor(guid!("6b1f0f5e-7c1d-4b61-9c55-70696c6f7431"));
/// Kept when the power is off, and readable only before the firmware's
/// services end. So nothing that runs later can read the two values.
const HIDDEN: VariableAttributes =
    VariableAttributes::NON_VOLATILE.union(VariableAttributes::BOOTSERVICE_ACCESS);

/// A saved value of exactly `N` bytes. `None` if it was never saved.
fn saved<const N: usize>(name: &CStr16) -> Option<[u8; N]> {
    let mut room = [0u8; 64];
    match runtime::get_variable(name, &VENDOR, &mut room) {
        Ok((value, how)) if value.len() == N && how == HIDDEN => value.try_into().ok(),
        Err(error) if error.status() == Status::NOT_FOUND => None,
        // A value of another length or with other attributes (section 4,
        // step 4): Pilot OS did not write it that way, so something else
        // did, and may know it. Say so and stop.
        _ => stop!(
            "The saved value {name} of this PC is not as Pilot OS wrote it. Pilot OS does not start."
        ),
    }
}

fn save(name: &CStr16, value: &[u8]) {
    if runtime::set_variable(name, &VENDOR, HIDDEN, value).is_err() {
        stop!("This PC cannot save the value {name}. Pilot OS does not start without it.");
    }
}

fn random() -> u64 {
    for _ in 0..100 {
        let (value, ok): (u64, u8);
        // SAFETY: step 1 has checked that the processor has RDRAND.
        unsafe {
            asm!("rdrand {v}", "setc {ok}", v = out(reg) value, ok = out(reg_byte) ok, options(nomem, nostack))
        };
        if ok == 1 {
            return value;
        }
    }
    stop!("The processor gives no random numbers. Pilot OS does not start without them.")
}

/// `PilotStarts`, plus 1 at every start, and `PilotKey`, made once.
fn count_and_key() -> (u64, [u8; 32]) {
    let starts = saved(cstr16!("PilotStarts")).map_or(0, u64::from_le_bytes) + 1;
    save(cstr16!("PilotStarts"), &starts.to_le_bytes());
    let key = saved(cstr16!("PilotKey")).unwrap_or_else(|| {
        let mut key = [0u8; 32];
        key.chunks_mut(8)
            .for_each(|part| part.copy_from_slice(&random().to_le_bytes()));
        save(cstr16!("PilotKey"), &key);
        key
    });
    (starts, key)
}

// ---------------------------------------------------------------------------
// Step 5: the kernel
// ---------------------------------------------------------------------------

/// Fresh pages from the firmware, all zero. They are not "free memory" in
/// the firmware's list, so they never get into `BootInfo.ram`.
fn pages(count: u64) -> u64 {
    let Ok(at) = boot::allocate_pages(
        AllocateType::AnyPages,
        MemoryType::LOADER_DATA,
        count as usize,
    ) else {
        stop!("This PC has too little memory to start Pilot OS.");
    };
    // SAFETY: the firmware has just given us these pages.
    unsafe { at.as_ptr().write_bytes(0, (count * PAGE) as usize) };
    at.as_ptr() as u64
}

struct Kernel {
    file: Elf<'static>,
    memory: Range,
}

fn load_kernel() -> Kernel {
    let found = Elf::open(KERNEL).and_then(|file| Some((file.span()?, file)));
    let Some(((start, end), file)) =
        found.filter(|((start, end), _)| *start == KERNEL_BASE && *end <= KERNEL_STACKS)
    else {
        stop!("The kernel file inside the boot program is damaged. Pilot OS does not start.");
    };
    let memory = Range {
        base: pages((end - start) / PAGE),
        len: end - start,
    };
    for part in file.parts() {
        let (bytes, to) = (file.bytes(&part), memory.base + (part.addr - start));
        // SAFETY: `Elf::open` has checked that the part lies inside the span, which is the memory we got.
        unsafe { core::ptr::copy_nonoverlapping(bytes.as_ptr(), to as *mut u8, bytes.len()) };
    }
    Kernel { file, memory }
}

fn floor_sum() -> [u8; 32] {
    let mut sum = Sha256::new();
    sum.update(KERNEL);
    PROGRAMS.iter().for_each(|file| sum.update(file));
    sum.finalize().into()
}

// ---------------------------------------------------------------------------
// Steps 6 and 7, and the order of everything
// ---------------------------------------------------------------------------

/// What the direct map must reach: every kind of the firmware's list that is
/// ordinary memory, whoever uses it. In UEFI's numbers: 1 to 7 (loaders,
/// firmware, free memory) and 9 and 10 (the ACPI tables). Not 0 and 8
/// (reserved, broken) and not 11 and above (device registers and the like).
fn is_ram(kind: MemoryType) -> bool {
    matches!(kind.0, 1..=7 | 9 | 10)
}

#[uefi::entry]
fn main() -> Status {
    check_processor(); // 1
    let screen = set_screen_mode(); // 2
    let (iommu, keyboard) = read_acpi(); // 3
    let (starts, key) = count_and_key(); // 4
    let kernel = load_kernel(); // 5
    let floor_sum = floor_sum();

    // Memory for what is built after the firmware has gone: then nothing can be asked for any more.
    let info = pages(1) as *mut BootInfo;
    let stacks = pages(tables::STACK_PAGES);
    let Ok(before) = boot::memory_map(MemoryType::LOADER_DATA) else {
        stop!("The firmware does not say what memory this PC has. Pilot OS does not start.");
    };
    let ram_end = before
        .entries()
        .filter(|p| is_ram(p.ty))
        .map(|p| p.phys_start + p.page_count * PAGE)
        .max();
    // One table for every GB of the direct map and every 2 MB of the kernel, and the fixed ones.
    let pool = 24 + (ram_end.unwrap_or(0) >> 30) + (kernel.memory.len >> 21);
    drop(before);
    // SAFETY: the pages are zero and ours alone.
    let mut tables = unsafe { Tables::new(pages(pool), pool) };
    // The switch to the new tables happens in this code, which must be inside their 1:1 map.
    if load_kernel as *const () as u64 >= 1 << 32 {
        stop!("The firmware put the boot program above 4 GB. Pilot OS cannot start from there.");
    }

    // 6. From here on the firmware is gone. No interrupt may reach its handlers.
    // SAFETY: nothing of the firmware is used after this line. Messages go to COM1.
    let map = unsafe { boot::exit_boot_services(None) };
    unsafe { asm!("cli") };
    ALONE.store(true, Ordering::Relaxed);

    let mut ram = Ram::new();
    let mut built = tables.low_4g().and(tables.io_room());
    for piece in map.entries() {
        let len = piece.page_count * PAGE;
        if piece.ty == MemoryType::CONVENTIONAL {
            ram.add(piece.phys_start, len);
        }
        if is_ram(piece.ty) {
            built = built.and(tables.direct(piece.phys_start, len));
        }
    }

    // 7. The kernel half of 5.1: the kernel file with the rights of its
    // parts (code runs, constants are read, data is written), and the stacks.
    let (start, _) = kernel.file.span().unwrap_or_default();
    for part in kernel.file.parts() {
        let rights = if part.write {
            WRITE | NO_RUN
        } else if part.run {
            0
        } else {
            NO_RUN
        };
        built = built.and(tables.pages(
            part.addr,
            kernel.memory.base + (part.addr - start),
            part.len,
            rights,
        ));
    }
    let stack = built.and(tables.stacks(stacks));
    let Some(stack) = stack else {
        stop!("The boot program made too few page tables. Pilot OS does not start.");
    };

    // A program that is not built yet is an empty file: Range { base: 0, len: 0 }.
    let mut programs = [Range { base: 0, len: 0 }; 6];
    for (i, file) in PROGRAMS
        .iter()
        .enumerate()
        .filter(|(_, file)| !file.is_empty())
    {
        (programs[i].base, programs[i].len) = (file.as_ptr() as u64, file.len() as u64);
    }
    let all = BootInfo {
        magic: BOOT_MAGIC,
        abi: ABI,
        n_ram: ram.n,
        ram: ram.list,
        kernel: kernel.memory,
        programs,
        fb: screen.memory,
        fb_width: 1024,
        fb_height: 768,
        fb_stride: screen.per_line,
        fb_format: screen.format,
        iommu,
        ioapic: keyboard.ioapic,
        kbd_pin: keyboard.pin,
        kbd_flags: keyboard.flags,
        // SAFETY: a plain static. Volatile, because the finished file can hold other numbers than the source.
        world_pages: unsafe { core::ptr::read_volatile(&raw const WORLD_SIZES.pages) },
        starts,
        floor_sum,
        key,
    };
    report(&all);
    // SAFETY: `info` is a page of our own; the kernel reads it through the direct map.
    unsafe { info.write(all) };

    // SAFETY: the new tables hold this code (1:1), the kernel and its stack.
    // Bit 11 of the EFER register makes the processor accept the mark "not
    // runnable" in them. The kernel starts as if it had been called: a
    // return address of 0 lies on its stack, and rdi holds the BootInfo.
    unsafe {
        asm!("rdmsr", "bts eax, 11", "wrmsr", in("ecx") 0xC000_0080u32, out("eax") _, out("edx") _);
        asm!("mov cr3, {tables}", "mov rsp, {stack}", "push 0", "jmp {kernel}",
            tables = in(reg) tables.top, stack = in(reg) stack, kernel = in(reg) kernel.file.entry,
            in("rdi") DIRECT_MAP + info as u64, options(noreturn));
    }
}

/// Prints the `BootInfo` on COM1, without the key (section 14.1: how the
/// boot program is tested alone).
fn report(info: &BootInfo) {
    let free: u64 = info.ram[..info.n_ram as usize].iter().map(|r| r.len).sum();
    let (starts, pieces, free) = (info.starts, info.n_ram, free >> 20);
    say!("boot: start {starts}, {free} MB of free memory in {pieces} pieces");
    let all = [("kernel", info.kernel)].into_iter();
    for (name, Range { base, len }) in all.chain(PROGRAM_FILES.into_iter().zip(info.programs)) {
        say!("boot: file {name} at {base:#x}, {len} bytes");
    }
    let (at, line, format) = (info.fb, info.fb_stride, info.fb_format);
    say!("boot: screen memory at {at:#x}, 1024 x 768, {line} points per line, format {format}");
    let (iommu, ioapic, pin, flags) = (info.iommu, info.ioapic, info.kbd_pin, info.kbd_flags);
    say!("boot: IOMMU at {iommu:#x}, I/O APIC at {ioapic:#x}, keyboard pin {pin}, flags {flags}");
}
