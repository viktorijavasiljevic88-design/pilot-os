/* The frame that a handler gets (contract, 8.5), seen from a program.
 *
 * 1. A read from a bad address: the details name the address and the reason.
 *    The handler moves the saved instruction pointer and writes new values
 *    into the saved rax and xmm3. rt_sigreturn must load them.
 * 2. A write to memory that may only be read: another reason.
 * 3. A division by zero and an instruction that is none.
 * 4. Where the frame lies, and what the handler starts with.
 * 5. A handler on a stack of its own (sigaltstack).
 * 6. The mask inside a handler, and the flags NODEFER and RESETHAND.
 *
 * The word of flags in the context is 7 on a Linux with XSAVE and 6 in a
 * world (8.5), so only the two bits that both have are printed.
 */
#define _GNU_SOURCE
#include <errno.h>
#include <signal.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mman.h>
#include <ucontext.h>
#include <unistd.h>

/* probe_read(addr, out): xmm3 = 0; rax = *addr; out[0] = rax; out[1] = low half of xmm3.
 * probe_write(addr): *addr = 1. probe_divide(): 1 / 0. probe_none(): ud2.
 * Each has a label where the handler lets the program go on. */
long probe_read(long *addr, uint64_t *out);
long probe_write(long *addr);
long probe_divide(void);
long probe_none(void);
extern char probe_read_at[], probe_read_on[], probe_write_at[], probe_write_on[];
extern char probe_divide_at[], probe_divide_on[], probe_none_at[], probe_none_on[];
__asm__(
    ".text\n"
    ".globl probe_read\nprobe_read:\n"
    "  pxor %xmm3, %xmm3\n"
    "probe_read_at:\n"
    "  movq (%rdi), %rax\n"
    "probe_read_on:\n"
    "  movq %rax, (%rsi)\n"
    "  movq %xmm3, 8(%rsi)\n"
    "  ret\n"
    ".globl probe_write\nprobe_write:\n"
    "  xorl %eax, %eax\n"
    "probe_write_at:\n"
    "  movq $1, (%rdi)\n"
    "probe_write_on:\n"
    "  ret\n"
    ".globl probe_divide\nprobe_divide:\n"
    "  movl $1, %eax\n  xorl %edx, %edx\n  xorl %ecx, %ecx\n"
    "probe_divide_at:\n"
    "  idivl %ecx\n"
    "probe_divide_on:\n"
    "  ret\n"
    ".globl probe_none\nprobe_none:\n"
    "  xorl %eax, %eax\n"
    "probe_none_at:\n"
    "  ud2\n"
    "probe_none_on:\n"
    "  ret\n");

static struct {
    int signal, code, errno_field;
    uintptr_t addr, rip;
    int frame_at, image_at, flags, rsi_is_info;
    unsigned mxcsr;
} seen;
static char *go_on;

static void on_fault(int s, siginfo_t *i, void *u) {
    ucontext_t *uc = u;
    unsigned mxcsr;
    __asm__ volatile("stmxcsr %0" : "=m"(mxcsr));
    seen.signal = s;
    seen.code = i->si_code;
    seen.errno_field = i->si_errno;
    seen.addr = (uintptr_t)i->si_addr;
    seen.rip = uc->uc_mcontext.gregs[REG_RIP];
    seen.frame_at = (int)(((uintptr_t)uc - 8) % 16);                 /* the frame starts 8 below the context */
    seen.image_at = (int)((uintptr_t)uc->uc_mcontext.fpregs % 64);   /* the floating-point image */
    seen.flags = (int)(uc->uc_flags & 6);
    seen.rsi_is_info = (void *)i == (void *)((char *)uc + sizeof(ucontext_t) - sizeof(uc->__fpregs_mem) - sizeof(uc->__ssp))
        || (uintptr_t)i > (uintptr_t)uc;                               /* the details lie behind the context */
    seen.mxcsr = mxcsr;
    /* Let the program go on behind the instruction, with new values in two registers. */
    uc->uc_mcontext.gregs[REG_RIP] = (greg_t)go_on;
    uc->uc_mcontext.gregs[REG_RAX] = 0x1234;
    uc->uc_mcontext.fpregs->_xmm[3].element[0] = 0xAABBCCDD;
    uc->uc_mcontext.fpregs->_xmm[3].element[1] = 0x11223344;
}

static void handle(int sig, void (*f)(int, siginfo_t *, void *), int flags) {
    struct sigaction sa;
    memset(&sa, 0, sizeof sa);
    sa.sa_sigaction = f;
    sa.sa_flags = SA_SIGINFO | flags;
    sigaction(sig, &sa, 0);
}

static char alt[65536];
static int on_alt_stack, alt_flag_inside, alt_saved_flags, alt_saved_right;
static void on_alt(int s, siginfo_t *i, void *u) {
    (void)s; (void)i;
    ucontext_t *uc = u;
    char here;
    on_alt_stack = &here >= alt && &here < alt + sizeof alt;
    stack_t now;
    sigaltstack(0, &now);
    alt_flag_inside = now.ss_flags;
    alt_saved_flags = uc->uc_stack.ss_flags;      /* what the frame says about the second stack */
    alt_saved_right = uc->uc_stack.ss_sp == (void *)alt && uc->uc_stack.ss_size == sizeof alt;
}

static int blocked_usr1, blocked_usr2, depth, deepest;
static void on_mask(int s, siginfo_t *i, void *u) {
    (void)s; (void)i; (void)u;
    sigset_t now;
    sigprocmask(SIG_BLOCK, 0, &now);
    blocked_usr1 = sigismember(&now, SIGUSR1);
    blocked_usr2 = sigismember(&now, SIGUSR2);
}
static void on_deep(int s, siginfo_t *i, void *u) {
    (void)i; (void)u;
    if (++depth > deepest) deepest = depth;
    if (depth < 3) kill(getpid(), s);     /* with NODEFER the handler is entered again at once */
    depth--;
}
static int once_count;
static void on_once(int s, siginfo_t *i, void *u) { (void)s; (void)i; (void)u; once_count++; }

int main(void) {
    uint64_t out[2] = {0, 0};
    unsigned mxcsr = 0x1f80 | 0x6000;      /* round toward zero: a value that is not the first one */
    __asm__ volatile("ldmxcsr %0" : : "m"(mxcsr));

    /* 1. A read from an address where nothing is. */
    handle(SIGSEGV, on_fault, 0);
    go_on = probe_read_on;
    probe_read((long *)0x10, out);
    printf("read: signal %d, reason %d (SEGV_MAPERR %d), errno %d, address %#lx, at the instruction %d\n",
           seen.signal, seen.code, SEGV_MAPERR, seen.errno_field, (unsigned long)seen.addr, seen.rip == (uintptr_t)probe_read_at);
    printf("read: afterwards rax %#lx, xmm3 %#lx\n", (unsigned long)out[0], (unsigned long)out[1]);
    /* (The flags of a second stack that was never named are not printed: on Linux they are
     * handed down from the program that started this one, and differ from machine to machine.) */
    printf("frame: the frame lies at 16n+%d, the image at 64n+%d, flags&6 = %d, details behind the context %d\n",
           seen.frame_at, seen.image_at, seen.flags, seen.rsi_is_info);
    __asm__ volatile("stmxcsr %0" : "=m"(mxcsr));
    printf("frame: the handler started with MXCSR %#x, the program has %#x again\n", seen.mxcsr, mxcsr);

    /* 2. A write to memory that may only be read. */
    long *page = mmap(0, 4096, PROT_READ, MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);
    go_on = probe_write_on;
    probe_write(page + 5);
    printf("write: signal %d, reason %d (SEGV_ACCERR %d), the right address %d, at the instruction %d\n",
           seen.signal, seen.code, SEGV_ACCERR, seen.addr == (uintptr_t)(page + 5), seen.rip == (uintptr_t)probe_write_at);
    /* The same in memory that was touched before. */
    long *used = mmap(0, 4096, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);
    used[7] = 42;
    mprotect(used, 4096, PROT_READ);
    probe_write(used + 7);
    printf("write: after mprotect reason %d, the right address %d, the old value is still there %d\n",
           seen.code, seen.addr == (uintptr_t)(used + 7), used[7] == 42);

    /* 3. A division by zero, and an instruction that is none. */
    handle(SIGFPE, on_fault, 0);
    go_on = probe_divide_on;
    long r = probe_divide();
    printf("divide: signal %d, reason %d (FPE_INTDIV %d), the address is the instruction %d, rax %#lx\n",
           seen.signal, seen.code, FPE_INTDIV, seen.addr == (uintptr_t)probe_divide_at, r);
    handle(SIGILL, on_fault, 0);
    go_on = probe_none_on;
    r = probe_none();
    printf("none: signal %d, reason %d (ILL_ILLOPN %d), the address is the instruction %d, rax %#lx\n",
           seen.signal, seen.code, ILL_ILLOPN, seen.addr == (uintptr_t)probe_none_at, r);

    /* 4. A handler on a stack of its own. */
    stack_t st = {.ss_sp = alt, .ss_size = sizeof alt, .ss_flags = 0}, old;
    printf("altstack: set %d, small one refused %d\n", sigaltstack(&st, &old),
           sigaltstack(&(stack_t){.ss_sp = alt, .ss_size = 100}, 0) == -1 && errno == ENOMEM);
    printf("altstack: before there was none %d\n", old.ss_flags == SS_DISABLE);
    handle(SIGUSR1, on_alt, SA_ONSTACK);
    kill(getpid(), SIGUSR1);
    printf("altstack: handler on it %d, flag inside %d (SS_ONSTACK %d), the frame names it %d with flags %d\n",
           on_alt_stack, alt_flag_inside, SS_ONSTACK, alt_saved_right, alt_saved_flags);
    handle(SIGUSR1, on_alt, 0);
    kill(getpid(), SIGUSR1);
    printf("altstack: a handler that did not ask stays off it %d\n", !on_alt_stack);
    sigaltstack(0, &old);
    printf("altstack: afterwards flag %d, size %zu\n", old.ss_flags, old.ss_size);
    st.ss_flags = SS_DISABLE;
    sigaltstack(&st, 0);
    handle(SIGUSR1, on_alt, SA_ONSTACK);
    kill(getpid(), SIGUSR1);
    printf("altstack: switched off: handler on it %d, the frame says flags %d\n", on_alt_stack, alt_saved_flags);

    /* 5. The mask inside a handler: its own signal and what the program named. */
    struct sigaction sa;
    memset(&sa, 0, sizeof sa);
    sa.sa_sigaction = on_mask;
    sa.sa_flags = SA_SIGINFO;
    sigaddset(&sa.sa_mask, SIGUSR2);
    sigaction(SIGUSR1, &sa, 0);
    kill(getpid(), SIGUSR1);
    sigset_t now;
    sigprocmask(SIG_BLOCK, 0, &now);
    printf("mask: inside USR1 %d USR2 %d, afterwards USR1 %d USR2 %d\n", blocked_usr1, blocked_usr2,
           sigismember(&now, SIGUSR1), sigismember(&now, SIGUSR2));

    /* 6. NODEFER lets the handler be entered again; RESETHAND takes it away after one use. */
    handle(SIGUSR1, on_deep, SA_NODEFER);
    kill(getpid(), SIGUSR1);
    printf("nodefer: the handler went %d deep\n", deepest);
    handle(SIGUSR2, on_once, SA_RESETHAND);
    kill(getpid(), SIGUSR2);
    struct sigaction after;
    sigaction(SIGUSR2, 0, &after);
    printf("resethand: ran %d, then back to the default %d\n", once_count, after.sa_handler == SIG_DFL);

    /* 7. A fault without a handler ends the program with that signal. */
    fflush(stdout);
    signal(SIGSEGV, SIG_DFL);
    probe_read((long *)0x10, out);
    puts("not reached");
    return 0;
}
