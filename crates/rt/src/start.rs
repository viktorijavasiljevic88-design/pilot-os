//! Start, heap and panic of a floor program.
//!
//! What this code expects from the kernel when a program starts or is reset:
//! - rip is `_start`, the entry of the program's ELF file;
//! - rsp is the top of the program's stack (`abi::layout::STACK_TOP`);
//! - the `StartInfo` page is mapped at `abi::layout::START_INFO`, read-only;
//! - the heap named in the `StartInfo` is mapped, readable and writable;
//! - no register carries an argument.
//!
//! The contract says the same in section 4, "A floor program starts": rip =
//! the entry of the file, rsp = `2000_0000`, rflags = 0x202, FCW 0x37F,
//! MXCSR 0x1F80, every other register 0.

use crate::line::Line;
use crate::sys;
use abi::{ABI, PAGE, START_MAGIC};
use core::alloc::{GlobalAlloc, Layout};
use core::arch::{asm, naked_asm};
use core::cell::UnsafeCell;
use core::fmt::Write;
use core::panic::PanicInfo;
use core::ptr::{NonNull, null_mut};
use core::sync::atomic::{AtomicBool, Ordering};
use linked_list_allocator::Heap;

unsafe extern "C" {
    /// The program's main function, named with `rt::program!`.
    fn pilot_main() -> !;
}

/// Where the kernel starts a floor program.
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
    let info = sys::info();
    // A program and a kernel from different builds must not run one step together.
    assert!(
        info.magic == START_MAGIC && info.abi == ABI,
        "this program and the kernel do not fit together"
    );
    assert!(
        info.heap_len >= PAGE,
        "the kernel gave this program no heap"
    );
    // SAFETY: the kernel gave this memory to the program as its heap, nothing
    // else uses it, and nothing has asked for memory yet.
    unsafe { (*HEAP.0.get()).init(info.heap as *mut u8, info.heap_len as usize) };
    // SAFETY: `rt::program!` defines this function in every floor program.
    unsafe { pilot_main() }
}

/// The heap. A floor program is one thread and nothing ever interrupts it
/// into its own code, so no lock is needed.
struct OneThread(UnsafeCell<Heap>);

// SAFETY: see above: there is only one thread.
unsafe impl Sync for OneThread {}

#[global_allocator]
static HEAP: OneThread = OneThread(UnsafeCell::new(Heap::empty()));

// SAFETY: the heap gives each piece of memory to one owner at a time, and
// only one thread ever uses it.
unsafe impl GlobalAlloc for OneThread {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        // SAFETY: one thread, so nobody else holds the heap now.
        let heap = unsafe { &mut *self.0.get() };
        heap.allocate_first_fit(layout)
            .map_or(null_mut(), NonNull::as_ptr)
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        // SAFETY: one thread; and the caller gives back what `alloc` gave, so `ptr` is not null.
        unsafe { (*self.0.get()).deallocate(NonNull::new_unchecked(ptr), layout) };
    }
}

/// Panic = one line through SAY, then `ud2`. The exception makes the kernel
/// restart this program or stop the PC, as section 7.1 says for it.
#[panic_handler]
fn panic(info: &PanicInfo) -> ! {
    static SAID: AtomicBool = AtomicBool::new(false);
    // If writing the line panics as well, do not try a second time.
    if !SAID.swap(true, Ordering::Relaxed) {
        let mut line = Line::new();
        let _ = match info.location() {
            Some(at) => write!(
                line,
                "panic at {}:{}: {}",
                at.file(),
                at.line(),
                info.message()
            ),
            None => write!(line, "panic: {}", info.message()),
        };
        sys::say_bytes(line.bytes());
    }
    // SAFETY: `ud2` is the instruction that is never valid. It does not return.
    unsafe { asm!("ud2", options(noreturn)) }
}
