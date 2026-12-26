/* memtest: what a Linux program sees of its memory.
 *
 * It runs on real Linux and in a world of Pilot OS, and must print the same
 * on both (world/tests/memory-test.py compares). Each check prints one line.
 * Built as a static program: gcc -static -O1 -o memtest memtest.c
 *
 *   memtest            all checks
 *   memtest NAME ...   only these checks
 *   memtest child ...  what the checks start with execve
 */
#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <setjmp.h>
#include <signal.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/auxv.h>
#include <sys/mman.h>
#include <sys/stat.h>
#include <sys/wait.h>
#include <unistd.h>

#define PAGE 4096UL
#ifndef MAP_FIXED_NOREPLACE
#define MAP_FIXED_NOREPLACE 0x100000
#endif
#ifndef MADV_WIPEONFORK
#define MADV_WIPEONFORK 18
#endif

static const char *self_path;
static int failed;

static void ok(const char *name) { printf("ok   %s\n", name); }

static void bad(const char *name, const char *why, long a, long b) {
    printf("FAIL %s: %s (%ld, %ld)\n", name, why, a, b);
    failed = 1;
}

#define CHECK(name, cond, a, b)                                                 \
    do {                                                                        \
        if (!(cond)) {                                                          \
            bad(name, #cond, (long)(a), (long)(b));                             \
            return;                                                             \
        }                                                                       \
    } while (0)

/* A fault that is expected: the handler jumps back and tells the signal. */
static sigjmp_buf back;
static volatile sig_atomic_t fault_addr_ok;
static void *volatile fault_at;

static void on_fault(int signal, siginfo_t *info, void *context) {
    (void)context;
    fault_addr_ok = info->si_addr == fault_at;
    siglongjmp(back, signal);
}

static void catch_faults(void) {
    struct sigaction action;
    memset(&action, 0, sizeof action);
    action.sa_sigaction = on_fault;
    action.sa_flags = SA_SIGINFO | SA_NODEFER;
    sigaction(SIGSEGV, &action, 0);
    sigaction(SIGBUS, &action, 0);
}

/* The signal that a read (write = 0) or a write of the byte at p gives; 0 if none. */
static int touch(volatile char *p, int write) {
    int signal = sigsetjmp(back, 1);
    if (signal)
        return fault_addr_ok ? signal : -signal;
    fault_at = (void *)p;
    if (write)
        *p = 1;
    else
        (void)*p;
    return 0;
}

static void *anon(size_t len, int prot) {
    return mmap(0, len, prot, MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);
}

/* Runs f in a child and gives its exit code (or 1000 + the signal that ended it). */
static int in_child(int (*f)(void *), void *arg) {
    fflush(stdout);
    pid_t pid = fork();
    if (pid < 0)
        return -1;
    if (pid == 0)
        _exit(f(arg));
    int status = 0;
    if (waitpid(pid, &status, 0) != pid)
        return -2;
    return WIFEXITED(status) ? WEXITSTATUS(status) : 1000 + WTERMSIG(status);
}

/* ------------------------------------------------------------------------- */

static void check_pages(void) {
    const char *name = "1000 pages of new memory are zero, keep what is written, and go back";
    size_t len = 1000 * PAGE;
    unsigned char *p = anon(len, PROT_READ | PROT_WRITE);
    CHECK(name, p != MAP_FAILED, errno, 0);
    for (size_t i = 0; i < len; i += PAGE)
        CHECK(name, p[i] == 0 && p[i + PAGE - 1] == 0, i, p[i]);
    for (size_t i = 0; i < len; i += PAGE)
        p[i + (i / PAGE) % PAGE] = (unsigned char)(i / PAGE);
    for (size_t i = 0; i < len; i += PAGE)
        CHECK(name, p[i + (i / PAGE) % PAGE] == (unsigned char)(i / PAGE), i, 0);
    CHECK(name, munmap(p, len) == 0, errno, 0);
    CHECK(name, touch((char *)p, 0) == SIGSEGV, 0, 0);
    ok(name);
}

static void check_reserve(void) {
    const char *name = "537 MB can be reserved without rights, and a part of it used";
    size_t len = 537UL << 20;
    char *p = mmap(0, len, PROT_NONE, MAP_PRIVATE | MAP_ANONYMOUS | MAP_NORESERVE, -1, 0);
    CHECK(name, p != MAP_FAILED, errno, 0);
    CHECK(name, touch(p + (5UL << 20), 0) == SIGSEGV, 0, 0);
    CHECK(name, mprotect(p + (100UL << 20), 1UL << 20, PROT_READ | PROT_WRITE) == 0, errno, 0);
    for (size_t i = 0; i < (1UL << 20); i += PAGE)
        p[(100UL << 20) + i] = 7;
    CHECK(name, p[(100UL << 20) + 5 * PAGE] == 7, 0, 0);
    CHECK(name, touch(p + (101UL << 20), 1) == SIGSEGV, 0, 0);
    CHECK(name, munmap(p, len) == 0, errno, 0);
    /* Far more than any world holds, promised freely. */
    char *huge = mmap(0, 8UL << 30, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS | MAP_NORESERVE, -1, 0);
    CHECK(name, huge != MAP_FAILED, errno, 0);
    huge[7UL << 30] = 1;
    CHECK(name, huge[7UL << 30] == 1 && huge[3UL << 30] == 0, 0, 0);
    CHECK(name, munmap(huge, 8UL << 30) == 0, errno, 0);
    ok(name);
}

static void check_run(void) {
    const char *name = "memory can be written and run at once";
    /* mov eax, 42; ret */
    static const unsigned char code[] = {0xB8, 42, 0, 0, 0, 0xC3};
    unsigned char *p = anon(2 * PAGE, PROT_READ | PROT_WRITE | PROT_EXEC);
    CHECK(name, p != MAP_FAILED, errno, 0);
    memcpy(p, code, sizeof code);
    CHECK(name, ((int (*)(void))p)() == 42, 0, 0);
    p[1] = 43; /* written again while it may run */
    CHECK(name, ((int (*)(void))p)() == 43, 0, 0);
    /* The other way: write first, then give the right to run with mprotect. */
    unsigned char *q = anon(PAGE, PROT_READ | PROT_WRITE);
    memcpy(q, code, sizeof code);
    CHECK(name, mprotect(q, PAGE, PROT_READ | PROT_WRITE | PROT_EXEC) == 0, errno, 0);
    q[1] = 44;
    CHECK(name, ((int (*)(void))q)() == 44, 0, 0);
    CHECK(name, mprotect(q, PAGE, PROT_READ | PROT_EXEC) == 0, errno, 0);
    CHECK(name, ((int (*)(void))q)() == 44, 0, 0);
    CHECK(name, touch((char *)q, 1) == SIGSEGV, 0, 0);
    ok(name);
}

static void check_protect(void) {
    const char *name = "mprotect and munmap of a part cut an area right";
    char *p = anon(8 * PAGE, PROT_READ | PROT_WRITE);
    CHECK(name, p != MAP_FAILED, errno, 0);
    for (int i = 0; i < 8; i++)
        p[i * PAGE] = (char)(i + 1);
    CHECK(name, mprotect(p + 2 * PAGE, 3 * PAGE, PROT_READ) == 0, errno, 0);
    for (int i = 0; i < 8; i++) {
        int want = (i >= 2 && i < 5) ? SIGSEGV : 0;
        CHECK(name, p[i * PAGE] == i + 1, i, p[i * PAGE]);
        CHECK(name, touch(p + i * PAGE + 1, 1) == want, i, want);
    }
    CHECK(name, mprotect(p + 3 * PAGE, PAGE, PROT_NONE) == 0, errno, 0);
    CHECK(name, touch(p + 3 * PAGE, 0) == SIGSEGV && touch(p + 4 * PAGE, 0) == 0, 0, 0);
    CHECK(name, mprotect(p + 1, PAGE, PROT_READ) == -1 && errno == EINVAL, errno, 0);
    CHECK(name, munmap(p + 5 * PAGE, 2 * PAGE) == 0, errno, 0);
    CHECK(name, touch(p + 5 * PAGE, 0) == SIGSEGV && touch(p + 6 * PAGE, 0) == SIGSEGV, 0, 0);
    CHECK(name, p[7 * PAGE] == 8 && p[4 * PAGE] == 5, 0, 0);
    CHECK(name, mprotect(p + 4 * PAGE, 4 * PAGE, PROT_READ) == -1 && errno == ENOMEM, errno, 0);
    CHECK(name, munmap(p, 8 * PAGE) == 0, errno, 0);
    ok(name);
}

static void check_advise(void) {
    const char *name = "madvise DONTNEED gives zeros";
    char *p = anon(16 * PAGE, PROT_READ | PROT_WRITE);
    memset(p, 9, 16 * PAGE);
    CHECK(name, madvise(p + 4 * PAGE, 8 * PAGE, MADV_DONTNEED) == 0, errno, 0);
    for (int i = 0; i < 16; i++) {
        int want = (i >= 4 && i < 12) ? 0 : 9;
        CHECK(name, p[i * PAGE] == want && p[i * PAGE + PAGE - 1] == want, i, p[i * PAGE]);
    }
    p[5 * PAGE] = 3;
    CHECK(name, p[5 * PAGE] == 3, 0, 0);
    CHECK(name, madvise(p, 16 * PAGE, MADV_DONTFORK) == 0, errno, 0);
    CHECK(name, madvise(p, 16 * PAGE, MADV_DOFORK) == 0, errno, 0);
    CHECK(name, madvise(p, 16 * PAGE, MADV_WILLNEED) == 0, errno, 0);
    CHECK(name, madvise(p + 1, PAGE, MADV_DONTNEED) == -1 && errno == EINVAL, errno, 0);
    CHECK(name, madvise(p, PAGE, 1234) == -1 && errno == EINVAL, errno, 0);
    ok(name);
}

static void check_fixed(void) {
    const char *name = "fixed addresses and wishes";
    char *room = anon(64 * PAGE, PROT_NONE);
    CHECK(name, room != MAP_FAILED, errno, 0);
    char *p = mmap(room + 8 * PAGE, 4 * PAGE, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS | MAP_FIXED, -1, 0);
    CHECK(name, p == room + 8 * PAGE, 0, 0);
    p[0] = 5;
    /* MAP_FIXED replaces what is there, with new zeros. */
    char *q = mmap(p, PAGE, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS | MAP_FIXED, -1, 0);
    CHECK(name, q == p && p[0] == 0, 0, 0);
    q = mmap(p, PAGE, PROT_READ, MAP_PRIVATE | MAP_ANONYMOUS | MAP_FIXED_NOREPLACE, -1, 0);
    CHECK(name, q == MAP_FAILED && errno == EEXIST, errno, 0);
    q = mmap(p + 1, PAGE, PROT_READ, MAP_PRIVATE | MAP_ANONYMOUS | MAP_FIXED, -1, 0);
    CHECK(name, q == MAP_FAILED && errno == EINVAL, errno, 0);
    /* A wish for a free place is granted; a wish for a taken place gives another place. */
    CHECK(name, munmap(room + 32 * PAGE, 8 * PAGE) == 0, errno, 0);
    q = mmap(room + 32 * PAGE, 2 * PAGE, PROT_READ, MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);
    CHECK(name, q == room + 32 * PAGE, 0, 0);
    q = mmap(p, PAGE, PROT_READ, MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);
    CHECK(name, q != MAP_FAILED && q != p, 0, 0);
    CHECK(name, mmap(0, 0, PROT_READ, MAP_PRIVATE | MAP_ANONYMOUS, -1, 0) == MAP_FAILED && errno == EINVAL, errno, 0);
    CHECK(name, mmap(0, PAGE, PROT_READ, MAP_ANONYMOUS, -1, 0) == MAP_FAILED && errno == EINVAL, errno, 0);
    CHECK(name, mmap(0, PAGE, PROT_READ, MAP_PRIVATE, 77, 0) == MAP_FAILED && errno == EBADF, errno, 0);
    CHECK(name, munmap(room, 64 * PAGE) == 0, errno, 0);
    ok(name);
}

static int child_writes(void *arg) {
    char **p = arg;
    p[0][0] = 'c';        /* shared: the parent sees it */
    p[0][3 * PAGE] = 'd'; /* a page that nobody touched before the fork */
    p[1][0] = 'c';        /* private: the parent does not */
    return p[1][PAGE] == 'p' ? 7 : 8;
}

static void check_fork(void) {
    const char *name = "after fork private memory is copied when written, shared memory stays one";
    char *p[2];
    p[0] = mmap(0, 4 * PAGE, PROT_READ | PROT_WRITE, MAP_SHARED | MAP_ANONYMOUS, -1, 0);
    p[1] = anon(4 * PAGE, PROT_READ | PROT_WRITE);
    CHECK(name, p[0] != MAP_FAILED && p[1] != MAP_FAILED, errno, 0);
    p[0][0] = 'p';
    p[1][0] = 'p';
    p[1][PAGE] = 'p';
    int code = in_child(child_writes, p);
    CHECK(name, code == 7, code, 0);
    CHECK(name, p[0][0] == 'c' && p[0][3 * PAGE] == 'd', p[0][0], p[0][3 * PAGE]);
    CHECK(name, p[1][0] == 'p', p[1][0], 0);
    p[1][0] = 'q'; /* the parent writes after the child is gone */
    CHECK(name, p[1][0] == 'q' && p[1][PAGE] == 'p', 0, 0);
    ok(name);
}

static int child_sums(void *arg) {
    unsigned char *p = arg;
    unsigned sum = 0;
    for (int i = 0; i < 64; i++) {
        sum += p[i * PAGE];
        p[i * PAGE] = 0xFF;
    }
    return sum == 64 * 3 ? 0 : 1;
}

static void check_many_forks(void) {
    const char *name = "50 children in a row each see the parent's memory and change only their own";
    unsigned char *p = anon(64 * PAGE, PROT_READ | PROT_WRITE);
    memset(p, 3, 64 * PAGE);
    for (int i = 0; i < 50; i++) {
        int code = in_child(child_sums, p);
        CHECK(name, code == 0, i, code);
        p[(i % 64) * PAGE + 1] = (unsigned char)i; /* the parent writes between the forks */
    }
    for (int i = 0; i < 64; i++)
        CHECK(name, p[i * PAGE] == 3, i, p[i * PAGE]);
    ok(name);
}

static int child_wiped(void *arg) {
    char *p = arg;
    /* 0: wiped, kept and missing as asked */
    if (p[0] != 0)
        return 1;
    if (p[4 * PAGE] != 'k')
        return 2;
    return touch(p + 8 * PAGE, 0) == SIGSEGV ? 0 : 3;
}

static void check_fork_advice(void) {
    const char *name = "madvise can keep memory from a child, or hand it over empty";
    char *p = anon(12 * PAGE, PROT_READ | PROT_WRITE);
    memset(p, 'k', 12 * PAGE);
    int wipe = madvise(p, 4 * PAGE, MADV_WIPEONFORK);
    CHECK(name, wipe == 0, errno, 0);
    CHECK(name, madvise(p + 8 * PAGE, 4 * PAGE, MADV_DONTFORK) == 0, errno, 0);
    int code = in_child(child_wiped, p);
    CHECK(name, code == 0, code, 0);
    CHECK(name, p[0] == 'k' && p[8 * PAGE] == 'k', 0, 0);
    ok(name);
}

static void check_files(void) {
    const char *name = "a shared file mapping writes the file, a private one does not";
    const char *path = "/tmp/memtest.file";
    char block[3 * PAGE];
    memset(block, 'x', sizeof block);
    int fd = open(path, O_RDWR | O_CREAT | O_TRUNC, 0644);
    CHECK(name, fd >= 0 && write(fd, block, sizeof block) == (ssize_t)sizeof block, errno, 0);
    char *shared = mmap(0, 3 * PAGE, PROT_READ | PROT_WRITE, MAP_SHARED, fd, 0);
    char *private = mmap(0, 3 * PAGE, PROT_READ | PROT_WRITE, MAP_PRIVATE, fd, 0);
    CHECK(name, shared != MAP_FAILED && private != MAP_FAILED, errno, 0);
    shared[5] = 'S';
    char byte = 0;
    CHECK(name, pread(fd, &byte, 1, 5) == 1 && byte == 'S', byte, 0);
    CHECK(name, private[5] == 'S', private[5], 0);
    private[PAGE] = 'P';
    CHECK(name, pread(fd, &byte, 1, PAGE) == 1 && byte == 'x' && shared[PAGE] == 'x', byte, 0);
    CHECK(name, pwrite(fd, "W", 1, 2 * PAGE + 1) == 1, errno, 0);
    CHECK(name, shared[2 * PAGE + 1] == 'W' && private[2 * PAGE + 1] == 'W', 0, 0);
    /* The mapping outlives the file number, and the name. */
    close(fd);
    unlink(path);
    CHECK(name, shared[5] == 'S' && private[PAGE] == 'P', 0, 0);
    /* A part of a file, from a page in its middle. */
    fd = open(path, O_RDWR | O_CREAT | O_TRUNC, 0644);
    for (int i = 0; i < 3; i++) {
        memset(block, 'a' + i, PAGE);
        CHECK(name, write(fd, block, PAGE) == (ssize_t)PAGE, errno, 0);
    }
    CHECK(name, write(fd, "tail", 4) == 4, errno, 0);
    char *part = mmap(0, 4 * PAGE, PROT_READ, MAP_PRIVATE, fd, PAGE);
    CHECK(name, part != MAP_FAILED, errno, 0);
    CHECK(name, part[0] == 'b' && part[PAGE] == 'c' && part[2 * PAGE] == 't', part[0], part[PAGE]);
    CHECK(name, part[2 * PAGE + 4] == 0 && part[3 * PAGE - 1] == 0, 0, 0); /* the rest of the last page is zero */
    CHECK(name, touch(part + 3 * PAGE, 0) == SIGBUS, 0, 0);                /* behind the end of the file */
    CHECK(name, mmap(0, PAGE, PROT_READ, MAP_PRIVATE, fd, 5) == MAP_FAILED && errno == EINVAL, errno, 0);
    close(fd);
    /* What was opened for reading cannot be shared and written. */
    fd = open(path, O_RDONLY);
    CHECK(name, mmap(0, PAGE, PROT_READ | PROT_WRITE, MAP_SHARED, fd, 0) == MAP_FAILED && errno == EACCES, errno, 0);
    char *look = mmap(0, PAGE, PROT_READ, MAP_SHARED, fd, 0);
    CHECK(name, look != MAP_FAILED && mprotect(look, PAGE, PROT_READ | PROT_WRITE) == -1 && errno == EACCES, errno, 0);
    char *own = mmap(0, PAGE, PROT_READ | PROT_WRITE, MAP_PRIVATE, fd, 0);
    CHECK(name, own != MAP_FAILED, errno, 0);
    own[0] = 'o';
    CHECK(name, look[0] == 'a', look[0], 0);
    close(fd);
    unlink(path);
    /* /dev/zero is memory without a file. */
    fd = open("/dev/zero", O_RDWR);
    char *zero = mmap(0, 2 * PAGE, PROT_READ | PROT_WRITE, MAP_PRIVATE, fd, 0);
    CHECK(name, fd >= 0 && zero != MAP_FAILED && zero[PAGE] == 0, errno, 0);
    zero[PAGE] = 1;
    close(fd);
    /* A folder and a pipe cannot be mapped. */
    fd = open("/tmp", O_RDONLY);
    CHECK(name, mmap(0, PAGE, PROT_READ, MAP_PRIVATE, fd, 0) == MAP_FAILED && errno == ENODEV, errno, 0);
    close(fd);
    ok(name);
}

static unsigned long depth_sum(int depth) {
    volatile char frame[4096];
    frame[0] = (char)depth;
    frame[4095] = 1;
    if (depth == 0)
        return 0;
    return depth_sum(depth - 1) + frame[4095];
}

static void check_stack(void) {
    const char *name = "the stack grows as it is used";
    /* About 4 MB of stack, far below where it started. */
    CHECK(name, depth_sum(1000) == 1000, 0, 0);
    /* Memory that grows down like a stack. It needs free room below it: Linux
     * keeps 256 pages between a growing stack and the mapping below. */
    char *room = anon(600 * PAGE, PROT_NONE);
    munmap(room, 600 * PAGE);
    char *top = room + 600 * PAGE;
    char *p = mmap(top - PAGE, PAGE, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS | MAP_FIXED | MAP_GROWSDOWN, -1, 0);
    CHECK(name, p == top - PAGE, errno, 0);
    top[-1] = 1;
    top[-3 * (long)PAGE] = 2; /* below it: it grows */
    CHECK(name, top[-3 * (long)PAGE] == 2 && top[-2 * (long)PAGE] == 0, 0, 0);
    ok(name);
}

static void check_heap(void) {
    const char *name = "the heap grows and shrinks, with brk and with malloc";
    char *start = sbrk(0);
    CHECK(name, start != (void *)-1, errno, 0);
    char *more = sbrk(1 << 20);
    CHECK(name, more == start, 0, 0);
    for (size_t i = 0; i < (1 << 20); i += PAGE)
        CHECK(name, start[i] == 0, i, start[i]);
    memset(start, 5, 1 << 20);
    CHECK(name, sbrk(-(1 << 20)) == start + (1 << 20) && sbrk(0) == start, 0, 0);
    CHECK(name, sbrk(1 << 16) == start && start[100] == 0, start[100], 0); /* what comes back is zero */
    sbrk(-(1 << 16));
    /* Many blocks of many sizes, written, grown and freed. */
    enum { N = 200 };
    static unsigned char *block[N];
    size_t total = 0;
    for (int round = 0; round < 3; round++) {
        for (int i = 0; i < N; i++) {
            size_t size = 16 + (size_t)(i * 7919 % 300000);
            block[i] = malloc(size);
            CHECK(name, block[i] != 0, i, size);
            memset(block[i], i, size);
            total += size;
        }
        for (int i = 0; i < N; i += 2) {
            size_t size = 16 + (size_t)(i * 7919 % 300000);
            block[i] = realloc(block[i], size * 2);
            CHECK(name, block[i] != 0 && block[i][size - 1] == (unsigned char)i, i, size);
        }
        for (int i = 0; i < N; i++) {
            CHECK(name, block[i][0] == (unsigned char)i, i, block[i][0]);
            free(block[i]);
        }
    }
    CHECK(name, total == 3 * 28591300UL, total, 0);
    ok(name);
}

static void check_far(void) {
    const char *name = "64 pages, each in another gigabyte";
    size_t len = 64UL << 30;
    char *p = mmap(0, len, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS | MAP_NORESERVE, -1, 0);
    CHECK(name, p != MAP_FAILED, errno, 0);
    for (size_t i = 0; i < 64; i++)
        p[(i << 30) + i * PAGE] = (char)(i + 1);
    for (int round = 0; round < 2; round++)
        for (size_t i = 0; i < 64; i++)
            CHECK(name, p[(i << 30) + i * PAGE] == (char)(i + 1), i, round);
    CHECK(name, munmap(p, len) == 0, errno, 0);
    ok(name);
}

static void check_exec(void) {
    const char *name = "execve gives a new program its words, its environment and new memory";
    char *block = anon(256 * PAGE, PROT_READ | PROT_WRITE);
    memset(block, 1, 256 * PAGE); /* the old memory must not reach the new program */
    fflush(stdout);
    pid_t pid = fork();
    if (pid == 0) {
        char address[32];
        snprintf(address, sizeof address, "%p", (void *)block);
        char *words[] = {"memtest-as-child", "child", "one two", "", address, 0};
        char *environment[] = {"A=1", "EMPTY=", "LONG=a b c", 0};
        execve(self_path, words, environment);
        _exit(99);
    }
    int status = 0;
    CHECK(name, waitpid(pid, &status, 0) == pid, errno, 0);
    CHECK(name, WIFEXITED(status) && WEXITSTATUS(status) == 0, status, 0);
    /* A long list of words: 200 words of 1,000 letters. */
    pid = fork();
    if (pid == 0) {
        static char word[1001];
        static char *words[203];
        memset(word, 'w', 1000);
        words[0] = "memtest";
        words[1] = "count";
        for (int i = 2; i < 202; i++)
            words[i] = word;
        execve(self_path, words, 0);
        _exit(99);
    }
    CHECK(name, waitpid(pid, &status, 0) == pid, errno, 0);
    CHECK(name, WIFEXITED(status) && WEXITSTATUS(status) == 200, status, 0);
    /* A script. */
    const char *script = "/tmp/memtest.sh";
    int fd = open(script, O_WRONLY | O_CREAT | O_TRUNC, 0755);
    const char *text = "#!/bin/sh\necho \"script: $0 $1 $2\"\nexit 5\n";
    CHECK(name, fd >= 0 && write(fd, text, strlen(text)) == (ssize_t)strlen(text), errno, 0);
    close(fd);
    pid = fork();
    if (pid == 0) {
        char *words[] = {"ignored", "first", "second word", 0};
        execve(script, words, 0);
        _exit(99);
    }
    CHECK(name, waitpid(pid, &status, 0) == pid, errno, 0);
    CHECK(name, WIFEXITED(status) && WEXITSTATUS(status) == 5, status, 0);
    unlink(script);
    /* What cannot be run. */
    char *none[] = {"x", 0};
    CHECK(name, execve("/tmp/memtest.nothing", none, 0) == -1 && errno == ENOENT, errno, 0);
    CHECK(name, execve("/tmp", none, 0) == -1 && errno == EACCES, errno, 0);
    CHECK(name, execve("/etc/passwd", none, 0) == -1 && errno == EACCES, errno, 0);
    ok(name);
}

/* What `check_exec` starts: prints what it was given. */
static int as_child(int argc, char **argv, char **envp) {
    printf("  child: %d words:", argc);
    for (int i = 0; i < argc - 1; i++)
        printf(" [%s]", argv[i]);
    printf("\n  child: environment:");
    for (char **e = envp; *e; e++)
        printf(" [%s]", *e);
    printf("\n");
    /* The start values that are the same on Linux and in a world. */
    const unsigned char *random = (const unsigned char *)getauxval(AT_RANDOM);
    int random_ok = random != 0;
    printf("  child: page size %lu, ticks %lu, uid %lu, secure %lu, platform %s, random bytes %s\n", getauxval(AT_PAGESZ),
           getauxval(AT_CLKTCK), getauxval(AT_UID), getauxval(AT_SECURE), (const char *)getauxval(AT_PLATFORM),
           random_ok ? "there" : "missing");
    printf("  child: called as %s, entry %s, stack pointer %s\n", (const char *)getauxval(AT_EXECFN),
           getauxval(AT_ENTRY) ? "there" : "missing", ((unsigned long)__builtin_frame_address(0) & 0xF) == 0 ? "even" : "odd");
    /* The memory of the program before is gone. */
    char *old = (char *)strtoul(argv[argc - 1], 0, 16);
    printf("  child: the memory of the old program: %s\n", touch(old, 0) == SIGSEGV ? "gone" : "STILL THERE");
    return 0;
}

/* Facts that are true in a world and not on Linux, on purpose (contract, 8.5).
 * Not part of the comparison with Linux: `memtest world` prints them. */
static void check_world(void) {
    char *first = anon(PAGE, PROT_READ);
    errno = 0;
    unsigned long rseq = getauxval(27);
    int rseq_missing = rseq == 0 && errno == ENOENT;
    printf("  no vdso page: %s\n", getauxval(AT_SYSINFO_EHDR) == 0 ? "yes" : "no");
    printf("  AT_HWCAP2: %lu\n", getauxval(AT_HWCAP2));
    printf("  AT_MINSIGSTKSZ and the rseq values left out: %s\n", getauxval(51) == 0 && rseq_missing ? "yes" : "no");
    printf("  memory without an address starts at %p\n", (void *)first);
    /* The name of the program is the last text of the stack: its page is the last page. */
    printf("  the stack lies below %p\n", (void *)((getauxval(AT_EXECFN) | (PAGE - 1)) + 1));
    printf("  the heap starts at %p\n", sbrk(0));
}

struct check {
    const char *name;
    void (*run)(void);
    int always;
};

static const struct check checks[] = {
    {"pages", check_pages, 1},     {"reserve", check_reserve, 1}, {"run", check_run, 1},
    {"protect", check_protect, 1}, {"advise", check_advise, 1},   {"fixed", check_fixed, 1},
    {"fork", check_fork, 1},       {"forks", check_many_forks, 1}, {"wipe", check_fork_advice, 1},
    {"files", check_files, 1},     {"stack", check_stack, 1},     {"heap", check_heap, 1},
    {"far", check_far, 1},         {"exec", check_exec, 1},       {"world", check_world, 0},
};

int main(int argc, char **argv, char **envp) {
    self_path = "/root/mem/memtest";
    catch_faults();
    if (argc > 1 && strcmp(argv[1], "child") == 0)
        return as_child(argc, argv, envp);
    if (argc > 1 && strcmp(argv[1], "count") == 0)
        return argc - 2;
    for (unsigned i = 0; i < sizeof checks / sizeof checks[0]; i++) {
        int wanted = argc == 1 && checks[i].always;
        for (int a = 1; a < argc; a++)
            wanted |= strcmp(argv[a], checks[i].name) == 0;
        if (wanted)
            checks[i].run();
    }
    printf(failed ? "memtest: FAILED\n" : "memtest: all checks passed\n");
    return failed;
}
