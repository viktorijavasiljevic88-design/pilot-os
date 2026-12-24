//! What exists only inside a world (target `x86_64-unknown-none`): the start
//! code, the heap, the panic path and the real kernel calls.
//!
//! What the start code expects (contract, 8.1): rip = `_start`, rsp = the end
//! of a stack of 256 KB, `WorldInfo` at the start of world memory, and all
//! world pages present, readable, writable and runnable at `abi::WBASE`.
//!
//! Panic = one line in the log, then `ud2`. The exception breaks the world
//! (contract, 7.1), and the floor puts it back to its last moment (10.7).

use crate::kernel::Kernel;
use crate::{Layout, layout};
use abi::{
    ABI, CLEAR, ENTER, MAP, MapEntry, RANDOM, RANDOM_MAX, RECV, SEND, TIME, UNMAP, WAIT, WBASE,
    WORLD_MAGIC, WorldInfo,
};
use core::alloc::GlobalAlloc;
use core::arch::{asm, naked_asm};
use core::cell::UnsafeCell;
use core::panic::PanicInfo;
use core::ptr::{NonNull, null_mut};
use core::sync::atomic::{AtomicBool, Ordering};
use linked_list_allocator::Heap;

unsafe extern "C" {
    /// The main function of the program, named with `worldsys::world_kernel!`.
    fn pilot_world_main() -> !;
}

/// Names the main function of a world kernel. It never returns.
#[macro_export]
macro_rules! world_kernel {
    ($main:path) => {
        #[unsafe(no_mangle)]
        extern "C" fn pilot_world_main() -> ! {
            let main: fn() -> ! = $main;
            main()
        }
    };
}

/// Where a world starts.
#[unsafe(naked)]
#[unsafe(no_mangle)]
unsafe extern "C" fn _start() -> ! {
    naked_asm!(
        "xor ebp, ebp", // the chain of stack frames ends here
        "and rsp, -16", // a call needs the stack at a multiple of 16
        "call {start}",
        "ud2",
        start = sym start,
    )
}

extern "C" fn start() -> ! {
    let info = info();
    // A world kernel and a floor from different builds must not run one step together.
    assert!(
        info.magic == WORLD_MAGIC && info.abi == ABI,
        "this world kernel and this world do not fit together"
    );
    let Some(Layout {
        heap_page,
        heap_pages,
        ..
    }) = layout(info.pages, info.seed, info.seed_len)
    else {
        panic!("this world is too small: {} pages", info.pages);
    };
    // SAFETY: these pages lie behind the seed, nothing else uses them (see
    // `layout`), and nothing has asked for memory yet.
    unsafe {
        (*HEAP.0.get()).init(
            (WBASE + heap_page as u64 * 4096) as *mut u8,
            heap_pages as usize * 4096,
        )
    };
    // SAFETY: `world_kernel!` defines this function in every world kernel.
    unsafe { pilot_world_main() }
}

/// What the image tool wrote at the start of world page 0. History writes
/// `epoch` and `moment` anew at every put-back, so read them each time.
pub fn info() -> &'static WorldInfo {
    // SAFETY: page 0 of every world starts with its WorldInfo (8.1), and the flat view shows it at WBASE.
    unsafe { &*(WBASE as *const WorldInfo) }
}

/// The heap. A world kernel is one thread without interrupts, so no lock is needed.
struct OneThread(UnsafeCell<Heap>);

// SAFETY: there is only one thread.
unsafe impl Sync for OneThread {}

#[global_allocator]
static HEAP: OneThread = OneThread(UnsafeCell::new(Heap::empty()));

// SAFETY: the heap gives each piece of memory to one owner at a time, and only one thread uses it.
unsafe impl GlobalAlloc for OneThread {
    unsafe fn alloc(&self, layout: core::alloc::Layout) -> *mut u8 {
        // SAFETY: one thread, so nobody else holds the heap now.
        let heap = unsafe { &mut *self.0.get() };
        heap.allocate_first_fit(layout)
            .map_or(null_mut(), NonNull::as_ptr)
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: core::alloc::Layout) {
        // SAFETY: one thread; the caller gives back what `alloc` gave, so `ptr` is not null.
        unsafe { (*self.0.get()).deallocate(NonNull::new_unchecked(ptr), layout) };
    }
}

/// Bytes of the heap that are in use, and its size. For /proc/meminfo and the log.
pub fn heap_use() -> (usize, usize) {
    // SAFETY: one thread.
    let heap = unsafe { &*HEAP.0.get() };
    (heap.used(), heap.size())
}

#[panic_handler]
fn panic(info: &PanicInfo) -> ! {
    static SAID: AtomicBool = AtomicBool::new(false);
    // If writing the line panics as well, do not try a second time.
    if !SAID.swap(true, Ordering::Relaxed) {
        match info.location() {
            Some(at) => crate::log!("PANIC at {}:{}: {}", at.file(), at.line(), info.message()),
            None => crate::log!("PANIC: {}", info.message()),
        }
    }
    // SAFETY: `ud2` is the instruction that is never valid. It does not return.
    unsafe { asm!("ud2", options(noreturn)) }
}

/// One kernel call, as it is: gives rax and rdx (contract, section 7).
///
/// # Safety
/// The kernel reads and writes the memory that the arguments name.
pub unsafe fn call(number: u64, a: u64, b: u64, c: u64) -> (u64, u64) {
    let (rax, rdx): (u64, u64);
    // SAFETY: `syscall` enters the kernel. It loses rcx and r11 and keeps every other register.
    unsafe {
        asm!("syscall",
            inlateout("rax") number => rax, in("rdi") a, in("rsi") b, inlateout("rdx") c => rdx,
            lateout("rcx") _, lateout("r11") _, options(nostack));
    }
    (rax, rdx)
}

/// The real kernel under this world.
///
/// It keeps no value of `WorldInfo`: after a put-back the wire can be another
/// one (8.2, after_put_back). So the wire is read from page 0 at every call.
pub struct Real {}

impl Real {
    pub fn new() -> Real {
        Real {}
    }

    /// This world's wire to the door, as `WorldInfo` names it now.
    fn wire(&self) -> u32 {
        info().wire
    }
}

impl Default for Real {
    fn default() -> Real {
        Real::new()
    }
}

impl Kernel for Real {
    fn enter(&mut self, space: u32, frame: u64, until: u64) -> i64 {
        // SAFETY: the kernel checks the frame; the world kernel gives one of its own.
        unsafe { call(ENTER, space as u64, frame, until).0 as i64 }
    }

    fn map(&mut self, space: u32, entries: &[MapEntry]) -> i64 {
        // SAFETY: the kernel only reads the entries.
        unsafe {
            call(
                MAP,
                space as u64,
                entries.as_ptr() as u64,
                entries.len() as u64,
            )
            .0 as i64
        }
    }

    fn unmap(&mut self, space: u32, vaddr: u64, pages: u64) -> i64 {
        // SAFETY: touches no memory of the world kernel.
        unsafe { call(UNMAP, space as u64, vaddr, pages).0 as i64 }
    }

    fn clear(&mut self, space: u32) -> i64 {
        // SAFETY: touches no memory of the world kernel.
        unsafe { call(CLEAR, space as u64, 0, 0).0 as i64 }
    }

    fn send(&mut self, m: &[u8]) -> i64 {
        // SAFETY: the kernel only reads the bytes of `m`.
        unsafe { call(SEND, self.wire() as u64, m.as_ptr() as u64, m.len() as u64).0 as i64 }
    }

    fn recv(&mut self, to: &mut [u8]) -> i64 {
        // SAFETY: the kernel writes at most `to.len()` bytes into `to`.
        unsafe {
            call(
                RECV,
                self.wire() as u64,
                to.as_mut_ptr() as u64,
                to.len() as u64,
            )
            .0 as i64
        }
    }

    fn wait(&mut self, mask: u64, until: u64) -> u64 {
        // SAFETY: touches no memory.
        unsafe { call(WAIT, mask, until, 0).0 }
    }

    fn time(&mut self) -> (u64, u64) {
        // SAFETY: touches no memory.
        unsafe { call(TIME, 0, 0, 0) }
    }

    fn random(&mut self, to: &mut [u8]) {
        for part in to.chunks_mut(RANDOM_MAX) {
            // SAFETY: the kernel writes exactly the bytes of `part`.
            let (result, _) =
                unsafe { call(RANDOM, part.as_mut_ptr() as u64, part.len() as u64, 0) };
            // Going on with bytes that are not random would be worse than stopping.
            assert!(result == 0, "the kernel gave no random bytes");
        }
    }
}
