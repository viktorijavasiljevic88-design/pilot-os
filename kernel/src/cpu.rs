//! The processor: ports, special registers, and the kernel's own tables for
//! segments and interrupts (section 4, kernel steps 1 and 2; section 7.3).

use crate::program::Program;
use crate::trap;
use abi::layout::KERNEL_STACKS;
use core::arch::asm;
use core::cell::UnsafeCell;

/// A value that exists once and is changed in place. The kernel runs on one
/// processor with interrupts off, so nothing ever uses it at the same time.
#[repr(transparent)]
pub struct Global<T>(UnsafeCell<T>);

// SAFETY: one processor, interrupts off in the kernel (7.3).
unsafe impl<T> Sync for Global<T> {}

impl<T> Global<T> {
    pub const fn new(value: T) -> Global<T> {
        Global(UnsafeCell::new(value))
    }

    pub const fn get(&self) -> *mut T {
        self.0.get()
    }
}

// --- ports ------------------------------------------------------------------

pub fn outb(port: u16, value: u8) {
    // SAFETY: the kernel owns every port; callers name ports of real PC parts.
    unsafe {
        asm!("out dx, al", in("dx") port, in("al") value, options(nomem, nostack, preserves_flags))
    }
}

pub fn inb(port: u16) -> u8 {
    let value;
    // SAFETY: as in `outb`.
    unsafe {
        asm!("in al, dx", in("dx") port, out("al") value, options(nomem, nostack, preserves_flags))
    };
    value
}

pub fn outl(port: u16, value: u32) {
    // SAFETY: as in `outb`.
    unsafe {
        asm!("out dx, eax", in("dx") port, in("eax") value, options(nomem, nostack, preserves_flags))
    }
}

pub fn inl(port: u16) -> u32 {
    let value;
    // SAFETY: as in `outb`.
    unsafe {
        asm!("in eax, dx", in("dx") port, out("eax") value, options(nomem, nostack, preserves_flags))
    };
    value
}

// --- special registers --------------------------------------------------------

pub const EFER: u32 = 0xC000_0080;
const STAR: u32 = 0xC000_0081;
const LSTAR: u32 = 0xC000_0082;
const CSTAR: u32 = 0xC000_0083;
const SFMASK: u32 = 0xC000_0084;
const SYSENTER_CS: u32 = 0x174;
const FS_BASE: u32 = 0xC000_0100;
const GS_BASE: u32 = 0xC000_0101;
const OTHER_GS_BASE: u32 = 0xC000_0102;
const PAT: u32 = 0x277;
pub const APIC_BASE: u32 = 0x1B;

pub fn rdmsr(register: u32) -> u64 {
    let (low, high): (u32, u32);
    // SAFETY: only registers that every 64-bit processor has are read.
    unsafe {
        asm!("rdmsr", in("ecx") register, out("eax") low, out("edx") high, options(nomem, nostack, preserves_flags))
    };
    (high as u64) << 32 | low as u64
}

/// # Safety
/// A wrong value in one of these registers breaks the kernel.
pub unsafe fn wrmsr(register: u32, value: u64) {
    // SAFETY: the caller's.
    unsafe {
        asm!("wrmsr", in("ecx") register, in("eax") value as u32, in("edx") (value >> 32) as u32, options(nomem, nostack, preserves_flags))
    }
}

pub fn cr2() -> u64 {
    let value;
    // SAFETY: reading the address of the last page fault changes nothing.
    unsafe { asm!("mov {}, cr2", out(reg) value, options(nomem, nostack, preserves_flags)) };
    value
}

pub fn cr3() -> u64 {
    let value;
    // SAFETY: reading changes nothing.
    unsafe { asm!("mov {}, cr3", out(reg) value, options(nomem, nostack, preserves_flags)) };
    value
}

/// Loads a top page table. This also empties the processor's address cache,
/// because PCID and global pages are off (section 7, TAKE).
///
/// # Safety
/// `top` must be a top table that holds the kernel half.
pub unsafe fn set_cr3(top: u64) {
    // SAFETY: the caller's.
    unsafe { asm!("mov cr3, {}", in(reg) top, options(nostack, preserves_flags)) }
}

/// Writes everything that is only in the processor's cache to memory. It is
/// slow, so only the start uses it.
pub fn write_back_cache() {
    // SAFETY: changes nothing that a program can see. Not `nomem`: what was written before must be out of the compiler's hands.
    unsafe { asm!("wbinvd", options(nostack, preserves_flags)) }
}

pub fn tsc() -> u64 {
    let (low, high): (u32, u32);
    // SAFETY: reading the processor's counter changes nothing.
    unsafe {
        asm!("rdtsc", out("eax") low, out("edx") high, options(nomem, nostack, preserves_flags))
    };
    (high as u64) << 32 | low as u64
}

/// One 64-bit random number from the processor, or `None` if it has none right now.
pub fn rdrand() -> Option<u64> {
    let (value, ok): (u64, u8);
    // SAFETY: the boot program has checked that the processor has RDRAND.
    unsafe {
        asm!("rdrand {v}", "setc {ok}", v = out(reg) value, ok = out(reg_byte) ok, options(nomem, nostack))
    };
    (ok == 1).then_some(value)
}

fn cpuid(leaf: u32) -> (u32, u32, u32) {
    let found = core::arch::x86_64::__cpuid_count(leaf, 0);
    (found.ebx, found.ecx, found.edx)
}

/// Saves the floating-point registers of the program that used them.
pub fn fxsave(to: &mut [u8; 512]) {
    // SAFETY: `to` is 512 bytes inside a `WorldRegs`, which puts it at a multiple of 16.
    unsafe { asm!("fxsave64 [{}]", in(reg) to.as_mut_ptr(), options(nostack, preserves_flags)) }
}

/// Loads floating-point registers. The kernel only loads what it saved
/// itself or made itself, so no bit in it can be wrong.
pub fn fxrstor(from: &[u8; 512]) {
    // SAFETY: as in `fxsave`.
    unsafe { asm!("fxrstor64 [{}]", in(reg) from.as_ptr(), options(nostack, preserves_flags)) }
}

/// The bits of MXCSR that this processor knows. Any other bit in a saved
/// MXCSR would be an exception in ring 0.
static MXCSR_BITS: Global<u32> = Global::new(0);

pub fn mxcsr_bits() -> u32 {
    // SAFETY: set once by `registers`, before any world exists.
    unsafe { *MXCSR_BITS.get() }
}

/// Where fs and gs of ring 3 point now. A program cannot set them freely
/// (FSGSBASE is off), but it changes them when it loads the selectors.
pub fn segment_bases() -> (u64, u64) {
    (rdmsr(FS_BASE), rdmsr(GS_BASE))
}

/// The segments for ring 3: every selector 0, so that nothing of the one who
/// ran before shows, and then where fs and gs point. In this order: to load
/// a selector changes where fs or gs points.
pub fn set_segments(fs_base: u64, gs_base: u64) {
    // SAFETY: 64-bit code needs no data segments, the kernel does not use fs
    // or gs, and both addresses lie in the lower half.
    unsafe {
        asm!("mov ds, {z:x}", "mov es, {z:x}", "mov fs, {z:x}", "mov gs, {z:x}",
            z = in(reg) 0u16, options(nomem, nostack, preserves_flags));
        wrmsr(FS_BASE, fs_base);
        wrmsr(GS_BASE, gs_base);
    }
}

/// Stops the processor for good.
pub fn halt() -> ! {
    loop {
        // SAFETY: interrupts off and asleep: nothing runs any more.
        unsafe { asm!("cli", "hlt", options(nomem, nostack)) };
    }
}

// --- step 2: control registers ------------------------------------------------

/// CR0, CR4, EFER and the registers of the `syscall` instruction, exactly as
/// sections 4 and 7.3 list them. Returns false if the processor has no UMIP.
pub fn registers() -> bool {
    // PE, MP, ET, NE, WP, PG on; EM, TS and everything else off.
    const CR0: u64 = 1 | 1 << 1 | 1 << 4 | 1 << 5 | 1 << 16 | 1 << 31;
    // PAE, MCE, OSFXSR, OSXMMEXCPT, SMEP, SMAP on. OSXSAVE, FSGSBASE, PCIDE,
    // PCE, PGE and everything else off.
    const CR4: u64 = 1 << 5 | 1 << 6 | 1 << 9 | 1 << 10 | 1 << 20 | 1 << 21;
    const UMIP: u64 = 1 << 11;
    let has_umip = cpuid(7).1 & 4 != 0;
    let cr4 = if has_umip { CR4 | UMIP } else { CR4 };
    // SAFETY: the boot program has checked that the processor has all of
    // this, and the kernel's page tables already use the "not runnable" mark.
    unsafe {
        // EFER: SCE, LME, NXE. Bit 10 only says "long mode is on" and is kept as it is.
        wrmsr(EFER, rdmsr(EFER) & 1 << 10 | 1 | 1 << 8 | 1 << 11);
        asm!("mov cr0, {}", in(reg) CR0, options(nostack, preserves_flags));
        asm!("mov cr4, {}", in(reg) cr4, options(nostack, preserves_flags));
        // The cache kinds of page-table entries, as the processor has them
        // after power-on. "Uncached" in section 5 counts on entry 3.
        wrmsr(PAT, 0x0007_0406_0007_0406);
        // `syscall` loads kernel code 0x10 and stack 0x18. The flags it
        // clears: single step, interrupts, direction, I/O level, nested
        // task, and AC, which would switch SMAP off.
        wrmsr(STAR, 0x0023_0010 << 32);
        wrmsr(SFMASK, 0x47700);
        let entry = trap::syscall_entry as *const () as u64;
        wrmsr(LSTAR, entry);
        // 32-bit code cannot run (GDT entry 0x20 is empty). If it ever did,
        // its `syscall` must not land at address 0, and `sysenter` nowhere.
        wrmsr(
            CSTAR,
            if cfg!(feature = "bad_compat") {
                0
            } else {
                entry
            },
        );
        wrmsr(SYSENTER_CS, 0);
        // The kernel does not use gs, so there is no `swapgs` (7.3).
        for register in [FS_BASE, GS_BASE, OTHER_GS_BASE] {
            wrmsr(register, 0);
        }
        // Bytes 28 to 31 of what FXSAVE writes. 0 = an old processor, with the bits of FFBF.
        let mut saved = Program::none().regs;
        fxsave(&mut saved.fx);
        let bits = u32::from_le_bytes([saved.fx[28], saved.fx[29], saved.fx[30], saved.fx[31]]);
        *MXCSR_BITS.get() = if bits == 0 { 0xFFBF } else { bits };
    }
    has_umip
}

// --- step 1: GDT, TSS, IDT -----------------------------------------------------

pub const KERNEL_CODE: u64 = 0x10;
const KERNEL_DATA: u16 = 0x18;
const TSS_SELECTOR: u16 = 0x40;

/// The top of the kernel stack, and of the four emergency stacks (1 to 4).
/// The boot program has mapped them in exactly this order (5.1).
pub const KERNEL_STACK_TOP: u64 = KERNEL_STACKS + 0x9000;
const fn emergency_stack_top(n: u64) -> u64 {
    KERNEL_STACK_TOP + n * 0x5000
}

/// The ports that the program `port` may use: COM2 and COM3 (section 6).
const PORT_RANGES: [(u16, u16); 2] = [(0x2F8, 0x2FF), (0x3E8, 0x3EF)];
const PORT_MAP_BYTES: usize = 0x3F0 / 8;

#[repr(C, packed)]
struct Tss {
    zero0: u32,
    /// The stack for an interrupt that comes while ring 3 runs.
    rsp0: u64,
    unused: [u64; 3],
    /// Stacks 1 to 4: #DB, NMI, #DF, #MC. They can come at moments when the
    /// stack pointer still belongs to a program, or is broken.
    emergency: [u64; 7],
    zero1: [u8; 10],
    /// Where the map of allowed ports starts, counted from the start of the TSS.
    port_map_at: u16,
    /// One bit per port, 0 = allowed. The last byte must be all ones.
    port_map: [u8; PORT_MAP_BYTES + 1],
}

const TSS_LEN: usize = size_of::<Tss>();
/// A start beyond the end of the TSS means: no port is allowed.
const NO_PORTS: u16 = TSS_LEN as u16;

static TSS: Global<Tss> = Global::new(Tss {
    zero0: 0,
    rsp0: KERNEL_STACK_TOP,
    unused: [0; 3],
    emergency: [
        emergency_stack_top(1),
        emergency_stack_top(2),
        emergency_stack_top(3),
        emergency_stack_top(4),
        0,
        0,
        0,
    ],
    zero1: [0; 10],
    port_map_at: NO_PORTS,
    port_map: [0xFF; PORT_MAP_BYTES + 1],
});

/// Entries 0x10 and 0x18: kernel code and data. 0x28 and 0x30: data and
/// 64-bit code of ring 3, used as 0x2B and 0x33. Entry 0x20, where Linux has
/// its 32-bit code, stays empty (7.3). 0x40: the TSS, filled in at start.
static GDT: Global<[u64; 10]> = Global::new([
    0,
    0,
    0x00AF_9A00_0000_FFFF,
    0x00CF_9200_0000_FFFF,
    if cfg!(feature = "bad_compat") {
        0x00CF_FA00_0000_FFFF
    } else {
        0
    },
    0x00CF_F200_0000_FFFF,
    0x00AF_FA00_0000_FFFF,
    0,
    0,
    0,
]);

static IDT: Global<[[u64; 2]; 256]> = Global::new([[0; 2]; 256]);

#[repr(C, packed)]
struct TablePointer {
    limit: u16,
    address: u64,
}

/// Loads the kernel's own GDT, TSS and IDT.
pub fn tables() {
    // SAFETY: start code, one processor, interrupts off; the tables live for good.
    unsafe {
        let tss = TSS.get() as u64;
        for (start, end) in PORT_RANGES {
            for port in start..=end {
                (*TSS.get()).port_map[port as usize / 8] &= !(1 << (port % 8));
            }
        }
        let gdt = &mut *GDT.get();
        // A TSS entry is two entries long: address and length of the TSS, kind 9, present.
        gdt[8] =
            (TSS_LEN as u64 - 1) | (tss & 0xFF_FFFF) << 16 | 0x89 << 40 | (tss >> 24 & 0xFF) << 56;
        gdt[9] = tss >> 32;

        let idt = &mut *IDT.get();
        for (vector, entry) in idt.iter_mut().enumerate() {
            let code = trap::interrupt_stubs as *const () as u64 + vector as u64 * 16;
            let stack = match vector {
                1 => 1,  // #DB
                2 => 2,  // NMI
                8 => 3,  // #DF
                18 => 4, // #MC
                _ => 0,
            };
            // An interrupt gate (interrupts stay off inside) that only ring 0
            // and the hardware can use: `int N` in a program is an exception.
            // Only `int3` is open to ring 3, as on Linux (7.1), so that it is
            // exception 3 and not 13. A
            // debugger inside a world waits for it, and worldsys and its probe count on it.
            let open = if vector == 3 { 3 << 5 } else { 0 };
            entry[0] = code & 0xFFFF
                | KERNEL_CODE << 16
                | stack << 32
                | (0x8E | open) << 40
                | (code >> 16 & 0xFFFF) << 48;
            entry[1] = code >> 32;
        }

        let gdt_at = TablePointer {
            limit: 10 * 8 - 1,
            address: GDT.get() as u64,
        };
        let idt_at = TablePointer {
            limit: 256 * 16 - 1,
            address: IDT.get() as u64,
        };
        asm!(
            "lgdt [{gdt}]",
            // A far return is the way to load the code segment.
            "push {code}",
            "lea {tmp}, [rip + 2f]",
            "push {tmp}",
            "retfq",
            "2:",
            "mov ss, {data:x}",
            // 64-bit code needs no data segments; the kernel does not use gs (7.3).
            "mov ds, {zero:x}",
            "mov es, {zero:x}",
            "mov fs, {zero:x}",
            "mov gs, {zero:x}",
            "ltr {tss:x}",
            "lidt [{idt}]",
            gdt = in(reg) &gdt_at,
            idt = in(reg) &idt_at,
            code = const KERNEL_CODE,
            tmp = out(reg) _,
            data = in(reg) KERNEL_DATA,
            zero = in(reg) 0u16,
            tss = in(reg) TSS_SELECTOR,
        );
    }
}

/// Opens COM2 and COM3 for the program that runs next, or no port at all.
pub fn allow_ports(yes: bool) {
    // SAFETY: one processor, interrupts off; the processor reads this field at every port access of ring 3.
    unsafe {
        (*TSS.get()).port_map_at = if yes {
            core::mem::offset_of!(Tss, port_map) as u16
        } else {
            NO_PORTS
        }
    };
}
