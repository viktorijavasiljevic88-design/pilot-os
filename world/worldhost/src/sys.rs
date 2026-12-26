//! Child processes of the host under ptrace: the building blocks of 15.4.
//!
//! A `Child` is one process of the host that is always stopped unless
//! worldhost lets it run and waits for it. It is made by `fork`, and then
//! emptied: everything it had is unmapped. What is left is one small piece of
//! memory, the *control pages*, which worldhost shares with all its children.
//! They hold a few instructions (the stub) and a table of host calls. To
//! change the memory of a child, worldhost writes `mmap` and `munmap` calls
//! into the table and lets the child run the stub: one round trip for up to
//! 1,000 calls.
//!
//! - The world kernel process is such a child with world memory mapped at
//!   4000_0000. Before it starts, its control pages are unmapped too, so it
//!   has exactly the flat view of section 5.3.
//! - A space is such a child that holds what MAP put there, and the control
//!   pages. They are the one thing a space has here and not on our kernel;
//!   `World::map` moves them out of the way if a world kernel maps their address.
//!
//! As 15.4 says: a space holds a few control pages with a stub, and worldhost
//! takes the rseq registration of a child back itself, so `GLIBC_TUNABLES`
//! is not needed. The stub has a table of calls and lies far from the top.
//!
//! No child ever makes a call to the host on its own: it runs under
//! `PTRACE_SYSEMU`, which stops it at every `syscall` instruction and skips
//! the call. If worldhost dies, the host kills all children (`PTRACE_O_EXITKILL`).

use libc::{c_int, c_void, pid_t};
use std::os::linux::net::SocketAddrExt;
use std::os::unix::net::{SocketAddr, UnixDatagram};
use std::time::Instant;

pub type Res<T> = Result<T, String>;

pub const CTRL_LEN: u64 = 0x1_0000;
/// Where the control pages of a new child lie: far from everything a Linux
/// program usually uses, at the start of a 2 MB piece.
pub const CTRL_FIRST: u64 = 0x6FFF_FFE0_0000;
/// The end of what a process of the host can map.
pub const HOST_TOP: u64 = 0x7FFF_FFFF_F000;
const TABLE: u64 = 256;
const COMMAND: u64 = 56;
/// How many host calls one run of the stub can make.
pub const COMMANDS_MAX: usize = ((CTRL_LEN - TABLE) / COMMAND - 1) as usize;

// Numbers of the host's calls (Linux, x86-64) that children are made to run.
pub const HOST_MMAP: u64 = 9;
pub const HOST_MUNMAP: u64 = 11;
pub const HOST_MREMAP: u64 = 25;
pub const HOST_ARCH_PRCTL: u64 = 158;
pub const HOST_RSEQ: u64 = 334;
const ARCH_SET_CPUID: u64 = 0x1012;
const PTRACE_GET_RSEQ_CONFIGURATION: libc::c_uint = 0x420f;

core::arch::global_asm!(
    // One host call and a stop. A new child runs this inside the copy of
    // worldhost's own code that it still has, to get its control pages.
    ".globl worldhost_boot_stub",
    "worldhost_boot_stub:",
    "syscall",
    "int3",
    // The stub of the control pages. rbx points into the table. Each entry
    // is the number of a host call and its six arguments. It stops at the
    // entry with number -1, or after a call that failed.
    ".globl worldhost_stub",
    ".globl worldhost_stub_end",
    "worldhost_stub:",
    "2:",
    "mov rax, [rbx]",
    "cmp rax, -1",
    "je 3f",
    "mov rdi, [rbx + 8]",
    "mov rsi, [rbx + 16]",
    "mov rdx, [rbx + 24]",
    "mov r10, [rbx + 32]",
    "mov r8, [rbx + 40]",
    "mov r9, [rbx + 48]",
    "syscall",
    "cmp rax, -4096",
    "ja 3f",
    "add rbx, 56",
    "jmp 2b",
    "3:",
    "int3",
    "worldhost_stub_end:",
);

unsafe extern "C" {
    fn worldhost_boot_stub();
    fn worldhost_stub();
    fn worldhost_stub_end();
}

fn errno() -> i32 {
    std::io::Error::last_os_error().raw_os_error().unwrap_or(0)
}

fn os_error(what: &str) -> String {
    format!("{what}: {}", std::io::Error::last_os_error())
}

/// A memory file of the host, mapped into worldhost, readable and writable.
pub struct Shared {
    pub fd: c_int,
    pub at: *mut u8,
    pub len: usize,
}

impl Shared {
    pub fn new(name: &str, len: usize) -> Res<Shared> {
        let name = std::ffi::CString::new(name).map_err(|e| e.to_string())?;
        // MFD_EXEC says that pages of this file may be mapped runnable. Older hosts do not know the flag.
        const MFD_EXEC: libc::c_uint = 0x10;
        // SAFETY: plain calls to the host with our own values.
        unsafe {
            let mut fd = libc::memfd_create(name.as_ptr(), MFD_EXEC);
            if fd < 0 {
                fd = libc::memfd_create(name.as_ptr(), 0);
            }
            if fd < 0 {
                return Err(os_error("memfd_create"));
            }
            if libc::ftruncate(fd, len as libc::off_t) != 0 {
                return Err(os_error("ftruncate of a memory file"));
            }
            let at = libc::mmap(
                std::ptr::null_mut(),
                len,
                libc::PROT_READ | libc::PROT_WRITE,
                libc::MAP_SHARED,
                fd,
                0,
            );
            if at == libc::MAP_FAILED {
                return Err(os_error("mmap of a memory file"));
            }
            Ok(Shared {
                fd,
                at: at as *mut u8,
                len,
            })
        }
    }

    pub fn bytes(&mut self) -> &mut [u8] {
        // SAFETY: the mapping is ours, `len` bytes long, and lives as long as `self`.
        unsafe { std::slice::from_raw_parts_mut(self.at, self.len) }
    }
}

impl Drop for Shared {
    fn drop(&mut self) {
        // SAFETY: both were made in `new` and are not used after this.
        unsafe {
            libc::munmap(self.at as *mut c_void, self.len);
            libc::close(self.fd);
        }
    }
}

/// The control pages, shared by all children.
pub struct Ctrl {
    pages: Shared,
}

impl Ctrl {
    pub fn new() -> Res<Ctrl> {
        let mut pages = Shared::new("pilot-worldhost-control", CTRL_LEN as usize)?;
        let (from, to) = (
            worldhost_stub as *const () as usize,
            worldhost_stub_end as *const () as usize,
        );
        // SAFETY: the two labels frame the stub in our own code.
        let code = unsafe { std::slice::from_raw_parts(from as *const u8, to - from) };
        assert!(code.len() <= TABLE as usize);
        pages.bytes()[..code.len()].copy_from_slice(code);
        Ok(Ctrl { pages })
    }

    fn write_table(&mut self, commands: &[[u64; 7]]) {
        assert!(commands.len() <= COMMANDS_MAX);
        let bytes = self.pages.bytes();
        let mut at = TABLE as usize;
        for value in commands.iter().flatten().chain(&[u64::MAX]) {
            bytes[at..at + 8].copy_from_slice(&value.to_le_bytes());
            at += 8;
        }
    }
}

/// Why a child stopped.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stop {
    /// It reached a `syscall` instruction; the host did not run the call.
    Syscall,
    /// A signal of the host: SIGSEGV for a page fault, SIGTRAP for `int3`, ...
    Signal(i32),
    Exited(i32),
    Killed(i32),
}

pub struct Child {
    pub pid: pid_t,
    /// When the host started it, as /proc/PID/stat tells it. Together with
    /// the pid this names one process for ever.
    pub born: u64,
    /// Where its control pages lie. 0 = it has none (the world kernel process).
    pub ctrl: u64,
    /// A SIGSTOP was sent to end an ENTER, and the child stopped for another
    /// reason first. The signal will show up at the next run.
    late_stop: bool,
    template: libc::user_regs_struct,
}

fn start_time(pid: pid_t) -> u64 {
    let Ok(stat) = std::fs::read_to_string(format!("/proc/{pid}/stat")) else {
        return 0;
    };
    // The second field is a name in brackets and may hold spaces.
    let rest = stat.rsplit(')').next().unwrap_or("");
    rest.split_whitespace()
        .nth(19)
        .and_then(|v| v.parse().ok())
        .unwrap_or(0)
}

impl Child {
    /// Makes a new child: forked, traced, emptied, with the control pages at `CTRL_FIRST`.
    pub fn spawn(ctrl: &mut Ctrl) -> Res<Child> {
        // SAFETY: fork in a program with one thread. The child calls only
        // what is allowed after fork, and then never runs our code again.
        let pid = unsafe { libc::fork() };
        if pid < 0 {
            return Err(os_error("fork"));
        }
        if pid == 0 {
            // SAFETY: see above.
            unsafe {
                libc::ptrace(libc::PTRACE_TRACEME, 0, 0, 0);
                libc::raise(libc::SIGSTOP);
                libc::_exit(127);
            }
        }
        // SAFETY: zeroed registers are a valid value; they are filled below.
        let mut child = Child {
            pid,
            born: 0,
            ctrl: 0,
            late_stop: false,
            template: unsafe { std::mem::zeroed() },
        };
        match child.setup(ctrl) {
            Ok(()) => Ok(child),
            Err(e) => {
                child.kill_and_reap();
                Err(format!("could not make a child process: {e}"))
            }
        }
    }

    fn setup(&mut self, ctrl: &mut Ctrl) -> Res<()> {
        match self.wait(None)?.0 {
            Stop::Signal(libc::SIGSTOP) => {}
            other => return Err(format!("the new child did not stop as expected: {other:?}")),
        }
        self.born = start_time(self.pid);
        let options = libc::PTRACE_O_EXITKILL | libc::PTRACE_O_TRACESYSGOOD;
        self.ptrace(
            libc::PTRACE_SETOPTIONS,
            0,
            options as u64,
            "PTRACE_SETOPTIONS",
        )?;
        self.template = self.regs()?;
        self.template.orig_rax = u64::MAX;
        self.template.eflags = 0x202;
        self.template.fs_base = 0;
        self.template.gs_base = 0;

        // The C library has told the host about a piece of memory that the
        // host writes to when the process is moved between processors (rseq).
        // Once that memory is gone, the host would kill the child. So take
        // the registration back first.
        #[repr(C)]
        #[derive(Default)]
        struct RseqConfiguration {
            pointer: u64,
            size: u32,
            signature: u32,
            flags: u32,
            pad: u32,
        }
        let mut rseq = RseqConfiguration::default();
        // SAFETY: the host writes at most the size we give.
        let got = unsafe {
            libc::ptrace(
                PTRACE_GET_RSEQ_CONFIGURATION,
                self.pid,
                size_of::<RseqConfiguration>(),
                &mut rseq as *mut RseqConfiguration,
            )
        };
        if got > 0 && rseq.pointer != 0 {
            let done = self.boot_call(
                HOST_RSEQ,
                [
                    rseq.pointer,
                    rseq.size as u64,
                    1,
                    rseq.signature as u64,
                    0,
                    0,
                ],
            )?;
            if done != 0 {
                return Err(format!(
                    "the child could not take back its rseq registration: {done}"
                ));
            }
        }

        // The control pages. MAP_FIXED_NOREPLACE: never on top of something
        // that the child still needs for the next lines.
        let mut at = CTRL_FIRST;
        loop {
            let prot = (libc::PROT_READ | libc::PROT_EXEC) as u64;
            let flags = (libc::MAP_SHARED | libc::MAP_FIXED_NOREPLACE) as u64;
            let got = self.boot_call(
                HOST_MMAP,
                [at, CTRL_LEN, prot, flags, ctrl.pages.fd as u64, 0],
            )?;
            if got == at as i64 {
                break;
            }
            if got != -(libc::EEXIST as i64) || at < CTRL_FIRST - 64 * 0x20_0000 {
                return Err(format!("the child could not map the control pages: {got}"));
            }
            at -= 0x20_0000;
        }
        self.ctrl = at;

        // Empty the child, and make the instruction CPUID stop it, so that
        // worldhost can answer it the way our kernel's processor would.
        let commands = [
            [HOST_MUNMAP, 0, at, 0, 0, 0, 0],
            [
                HOST_MUNMAP,
                at + CTRL_LEN,
                HOST_TOP - (at + CTRL_LEN),
                0,
                0,
                0,
                0,
            ],
            [HOST_ARCH_PRCTL, ARCH_SET_CPUID, 0, 0, 0, 0, 0],
        ];
        match self.run_table(ctrl, &commands)? {
            Ok(()) => {}
            Err((2, _)) => cpuid_cannot_be_hidden(),
            Err((n, e)) => {
                return Err(format!("the child could not be emptied: step {n} gave {e}"));
            }
        }
        Ok(())
    }

    fn ptrace(&self, request: libc::c_uint, addr: u64, data: u64, what: &str) -> Res<i64> {
        // SAFETY: a ptrace request for our own stopped child; `addr` and
        // `data` are numbers or point to our own memory, as each request needs.
        let got = unsafe { libc::ptrace(request, self.pid, addr, data) };
        if got == -1 && errno() != 0 {
            return Err(os_error(&format!("{what} for child {}", self.pid)));
        }
        Ok(got)
    }

    pub fn regs(&self) -> Res<libc::user_regs_struct> {
        // SAFETY: zeroed registers are a valid value, and the host fills them.
        let mut regs: libc::user_regs_struct = unsafe { std::mem::zeroed() };
        self.ptrace(
            libc::PTRACE_GETREGS,
            0,
            &mut regs as *mut _ as u64,
            "PTRACE_GETREGS",
        )?;
        Ok(regs)
    }

    pub fn set_regs(&self, regs: &libc::user_regs_struct) -> Res<()> {
        self.ptrace(
            libc::PTRACE_SETREGS,
            0,
            regs as *const _ as u64,
            "PTRACE_SETREGS",
        )
        .map(|_| ())
    }

    /// The 512 bytes of FXSAVE64.
    pub fn fx(&self) -> Res<[u8; 512]> {
        let mut fx = [0u8; 512];
        self.ptrace(
            libc::PTRACE_GETFPREGS,
            0,
            fx.as_mut_ptr() as u64,
            "PTRACE_GETFPREGS",
        )?;
        Ok(fx)
    }

    pub fn set_fx(&self, fx: &[u8; 512]) -> Res<()> {
        self.ptrace(
            libc::PTRACE_SETFPREGS,
            0,
            fx.as_ptr() as u64,
            "PTRACE_SETFPREGS",
        )
        .map(|_| ())
    }

    /// Registers for a start from nothing: the right segments, everything else zero.
    pub fn blank_regs(&self) -> libc::user_regs_struct {
        let t = &self.template;
        // SAFETY: zeroed registers are a valid value.
        let mut regs: libc::user_regs_struct = unsafe { std::mem::zeroed() };
        (regs.cs, regs.ss, regs.ds, regs.es, regs.fs, regs.gs) = (t.cs, t.ss, t.ds, t.es, 0, 0);
        regs.orig_rax = u64::MAX;
        regs.eflags = 0x202;
        regs
    }

    /// What the host knows about the signal that stopped the child: its code and its address.
    pub fn signal_info(&self) -> Res<(i32, u64)> {
        // SAFETY: zeroed is a valid value, and the host fills it.
        let mut info: libc::siginfo_t = unsafe { std::mem::zeroed() };
        self.ptrace(
            libc::PTRACE_GETSIGINFO,
            0,
            &mut info as *mut _ as u64,
            "PTRACE_GETSIGINFO",
        )?;
        // SAFETY: for the fault signals the host fills the address.
        Ok((info.si_code, unsafe { info.si_addr() } as u64))
    }

    /// Lets the child run until its next `syscall` instruction or signal.
    pub fn go(&self) -> Res<()> {
        self.ptrace(libc::PTRACE_SYSEMU, 0, 0, "PTRACE_SYSEMU")
            .map(|_| ())
    }

    /// Lets the child run and really make its calls to the host (only the stub does).
    fn go_real(&self) -> Res<()> {
        self.ptrace(libc::PTRACE_CONT, 0, 0, "PTRACE_CONT")
            .map(|_| ())
    }

    /// Waits until the child stops. After `deadline` it is stopped from
    /// outside. Gives the reason, and whether a stop was sent.
    pub fn wait(&self, deadline: Option<Instant>) -> Res<(Stop, bool)> {
        let mut sent = false;
        loop {
            let mut status = 0;
            // SAFETY: waits for our own child.
            let got = unsafe { libc::waitpid(self.pid, &mut status, libc::__WALL) };
            if got < 0 {
                if errno() != libc::EINTR {
                    return Err(os_error(&format!("waitpid for child {}", self.pid)));
                }
                // The tick came (see `start_tick`). Look at the clock.
                if !sent && deadline.is_some_and(|d| Instant::now() >= d) {
                    // SAFETY: a signal to our own child, by its process id.
                    unsafe { libc::kill(self.pid, libc::SIGSTOP) };
                    sent = true;
                }
                continue;
            }
            let stop = if libc::WIFEXITED(status) {
                Stop::Exited(libc::WEXITSTATUS(status))
            } else if libc::WIFSIGNALED(status) {
                Stop::Killed(libc::WTERMSIG(status))
            } else if libc::WIFSTOPPED(status) {
                match libc::WSTOPSIG(status) {
                    s if s == libc::SIGTRAP | 0x80 => Stop::Syscall,
                    s => Stop::Signal(s),
                }
            } else {
                continue;
            };
            return Ok((stop, sent));
        }
    }

    /// Lets the child run for one ENTER or one piece of the world kernel:
    /// until a `syscall` instruction, a signal, or the deadline. A stop that
    /// was sent for an earlier run and came too late is swallowed here.
    /// `Signal(SIGSTOP)` then always means: the time is up.
    pub fn run(&mut self, deadline: Option<Instant>) -> Res<Stop> {
        loop {
            self.go()?;
            let (stop, sent) = self.wait(deadline)?;
            match stop {
                Stop::Signal(libc::SIGSTOP) if !sent && self.late_stop => self.late_stop = false,
                Stop::Signal(libc::SIGSTOP) => {
                    self.late_stop = false;
                    return Ok(stop);
                }
                _ => {
                    self.late_stop |= sent;
                    return Ok(stop);
                }
            }
        }
    }

    /// One call to the host through the boot stub in the child's copy of our code.
    fn boot_call(&mut self, number: u64, a: [u64; 6]) -> Res<i64> {
        let mut regs = self.template;
        regs.rip = worldhost_boot_stub as *const () as u64;
        regs.rax = number;
        (regs.rdi, regs.rsi, regs.rdx, regs.r10, regs.r8, regs.r9) =
            (a[0], a[1], a[2], a[3], a[4], a[5]);
        self.set_regs(&regs)?;
        self.go_real()?;
        match self.wait(None)?.0 {
            Stop::Signal(libc::SIGTRAP) => Ok(self.regs()?.rax as i64),
            other => Err(format!("a host call of a new child ended with {other:?}")),
        }
    }

    /// Lets the child make these host calls, in order. `Err((n, e))`: call
    /// number `n` failed with the error `e`, and the later ones were not made.
    pub fn run_table(
        &mut self,
        ctrl: &mut Ctrl,
        commands: &[[u64; 7]],
    ) -> Res<Result<(), (usize, i64)>> {
        for part in commands.chunks(COMMANDS_MAX) {
            ctrl.write_table(part);
            match self.run_stub()? {
                Stop::Signal(libc::SIGTRAP) => {}
                other => {
                    return Err(format!(
                        "the stub of child {} ended with {other:?}",
                        self.pid
                    ));
                }
            }
            let regs = self.regs()?;
            let done = ((regs.rbx - self.ctrl - TABLE) / COMMAND) as usize;
            if done != part.len() {
                return Ok(Err((done, regs.rax as i64)));
            }
        }
        Ok(Ok(()))
    }

    /// Like `run_table`, for one host call that takes the control pages away
    /// from under the stub: it moves them to `new_ctrl`, or unmaps them
    /// (`new_ctrl` = 0). The stub then cannot go on, and the host stops the
    /// child with SIGSEGV at once. That is the sign that the call worked.
    pub fn run_last(&mut self, ctrl: &mut Ctrl, command: [u64; 7], new_ctrl: u64) -> Res<()> {
        ctrl.write_table(&[command]);
        match self.run_stub()? {
            Stop::Signal(libc::SIGSEGV) => {
                self.ctrl = new_ctrl;
                Ok(())
            }
            Stop::Signal(libc::SIGTRAP) => Err(format!(
                "child {} could not move its control pages: {}",
                self.pid,
                self.regs()?.rax as i64
            )),
            other => Err(format!(
                "the stub of child {} ended with {other:?}",
                self.pid
            )),
        }
    }

    fn run_stub(&mut self) -> Res<Stop> {
        let mut regs = self.template;
        regs.rip = self.ctrl;
        regs.rbx = self.ctrl + TABLE;
        self.set_regs(&regs)?;
        loop {
            self.go_real()?;
            match self.wait(None)?.0 {
                // A stop that was sent for an earlier ENTER and came too late.
                Stop::Signal(libc::SIGSTOP) => self.late_stop = false,
                stop => return Ok(stop),
            }
        }
    }

    /// Ends the child. After this its process id is free again.
    pub fn kill_and_reap(&mut self) {
        if self.pid <= 0 {
            return;
        }
        // SAFETY: our own child, by its process id; then wait until the host has taken it away.
        unsafe {
            libc::kill(self.pid, libc::SIGKILL);
            loop {
                let mut status = 0;
                let got = libc::waitpid(self.pid, &mut status, libc::__WALL);
                if got < 0 && errno() == libc::EINTR {
                    continue;
                }
                if got < 0 || libc::WIFEXITED(status) || libc::WIFSIGNALED(status) {
                    break;
                }
            }
        }
        self.pid = 0;
    }
}

impl Drop for Child {
    fn drop(&mut self) {
        self.kill_and_reap();
    }
}

fn cpuid_cannot_be_hidden() {
    use std::sync::atomic::{AtomicBool, Ordering};
    static SAID: AtomicBool = AtomicBool::new(false);
    if !SAID.swap(true, Ordering::Relaxed) {
        eprintln!(
            "worldhost: WARNING: this host cannot stop the instruction CPUID. Programs in the world will see the host's \
             processor as it is, with AVX switched on. Our kernel leaves AVX off (contract 18.1). A world that is put \
             back can then lose the upper halves of vector registers."
        );
    }
}

/// What the instruction CPUID answers inside a world. Our kernel leaves
/// CR4.OSXSAVE off (section 4), and the processor then reports the bit
/// OSXSAVE as 0, so programs do not use AVX. The host has it on.
pub fn cpuid(leaf: u32, sub: u32, as_the_host: bool) -> [u32; 4] {
    let r = std::arch::x86_64::__cpuid_count(leaf, sub);
    let mut out = [r.eax, r.ebx, r.ecx, r.edx];
    if leaf == 1 && !as_the_host {
        out[2] &= !(1 << 27);
    }
    out
}

extern "C" fn tick(_: c_int) {}

/// Starts a signal of the host that comes every millisecond and does
/// nothing. It only makes `waitpid` come back, so that worldhost can look at
/// the clock while a child runs. Without it an endless loop in a world would
/// hang worldhost for ever.
pub fn start_tick() -> Res<()> {
    // SAFETY: installs a handler that does nothing, and a timer of the host.
    unsafe {
        let mut action: libc::sigaction = std::mem::zeroed();
        action.sa_sigaction = tick as extern "C" fn(c_int) as usize;
        // No SA_RESTART: the wait must come back.
        if libc::sigaction(libc::SIGALRM, &action, std::ptr::null_mut()) != 0 {
            return Err(os_error("sigaction"));
        }
        let every = libc::timeval {
            tv_sec: 0,
            tv_usec: 1000,
        };
        let timer = libc::itimerval {
            it_interval: every,
            it_value: every,
        };
        if libc::setitimer(libc::ITIMER_REAL, &timer, std::ptr::null_mut()) != 0 {
            return Err(os_error("setitimer"));
        }
    }
    Ok(())
}

/// Keeps this process, and every child it makes later, on one processor of
/// the host. worldhost, the world kernel and the programs of the world take
/// turns; never do two of them run at once. On one processor each turn is
/// handed over at once; on several, the host first has to wake another
/// processor, which takes most of the time of a kernel call.
///
/// Several worldhosts that run side by side must not share a processor. Each
/// takes one that no other has: the mark is a socket with a name that only one
/// process can hold, and the host takes it back when this process ends. If
/// none is free, nothing is changed. The mark must be kept as long as the world runs.
pub fn take_processor() -> Option<UnixDatagram> {
    const PROCESSORS: usize = 1024;
    // SAFETY: plain calls with a set of the size that they are told.
    unsafe {
        let mut allowed: libc::cpu_set_t = std::mem::zeroed();
        if libc::sched_getaffinity(0, size_of::<libc::cpu_set_t>(), &mut allowed) != 0 {
            return None;
        }
        // Start with the one that the host has chosen for us: it was free a moment ago.
        let here = libc::sched_getcpu().max(0) as usize;
        for n in (here..PROCESSORS).chain(0..here.min(PROCESSORS)) {
            if !libc::CPU_ISSET(n, &allowed) {
                continue;
            }
            let name = format!("pilot-os-worldhost-processor-{n}");
            let Ok(name) = SocketAddr::from_abstract_name(name.as_bytes()) else {
                return None;
            };
            let Ok(mark) = UnixDatagram::bind_addr(&name) else {
                continue; // another worldhost has it
            };
            let mut one: libc::cpu_set_t = std::mem::zeroed();
            libc::CPU_SET(n, &mut one);
            if libc::sched_setaffinity(0, size_of::<libc::cpu_set_t>(), &one) == 0 {
                return Some(mark);
            }
        }
    }
    None
}

/// Random bytes from the host, for the kernel call RANDOM.
pub fn random(to: &mut [u8]) -> Res<()> {
    let mut done = 0;
    while done < to.len() {
        // SAFETY: the host writes at most the bytes that are left.
        let got =
            unsafe { libc::getrandom(to[done..].as_mut_ptr() as *mut c_void, to.len() - done, 0) };
        if got < 0 {
            if errno() == libc::EINTR {
                continue;
            }
            return Err(os_error("getrandom"));
        }
        done += got as usize;
    }
    Ok(())
}

/// Sleeps until `until`, or less: the tick may end the sleep early. Callers loop.
pub fn nap(until: Instant) {
    let left = until.saturating_duration_since(Instant::now());
    if left.is_zero() {
        return;
    }
    let time = libc::timespec {
        tv_sec: left.as_secs() as libc::time_t,
        tv_nsec: left.subsec_nanos() as libc::c_long,
    };
    // SAFETY: a plain sleep; coming back early is fine.
    unsafe { libc::nanosleep(&time, std::ptr::null_mut()) };
}
