/* select, pselect6 and ppoll; dup and dup3; close_range; mremap and msync.
 *
 * Needs: those, pipe, fork, signals.
 */
#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <poll.h>
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mman.h>
#include <sys/select.h>
#include <sys/stat.h>
#include <sys/syscall.h>
#include <sys/wait.h>
#include <time.h>
#include <unistd.h>

static volatile sig_atomic_t rung;

static void say(const char *what, long r) {
    if (r < 0) printf("  %s: %s\n", what, strerrorname_np(errno));
    else printf("  %s: %ld\n", what, r);
}

static void ring(int signal) { rung = signal; }

static void sets(const char *what, long r, fd_set *in, fd_set *out, fd_set *ex) {
    printf("  %s: ", what);
    if (r < 0) printf("%s,", strerrorname_np(errno));
    else printf("%ld,", r);
    fd_set *all[] = {in, out, ex};
    const char *names[] = {" in", " out", " special"};
    for (int k = 0; k < 3; k++) {
        printf("%s", names[k]);
        for (int fd = 0; all[k] && fd < 64; fd++)
            if (FD_ISSET(fd, all[k])) printf(" %d", fd);
    }
    puts("");
}

static void set_of(fd_set *s, int a, int b) {
    FD_ZERO(s);
    if (a >= 0) FD_SET(a, s);
    if (b >= 0) FD_SET(b, s);
}

static void content(const char *what, const unsigned char *at, long len, long page) {
    printf("  %s:", what);
    for (long i = 0; i < len; i += page) printf(" %d", at[i]);
    puts("");
}

int main(void) {
    setbuf(stdout, NULL);
    struct sigaction act = {.sa_handler = ring};
    sigaction(SIGALRM, &act, NULL);
    sigaction(SIGUSR1, &act, NULL);
    int a[2], b[2];
    if (pipe(a) < 0 || pipe(b) < 0) return 1;
    int most = b[1] + 1;
    fd_set in, out, ex;

    puts("select");
    struct timeval none = {0, 0}, soon = {0, 20000};
    set_of(&in, a[0], b[0]);
    set_of(&out, a[1], b[1]);
    long r = syscall(SYS_select, most, &in, &out, NULL, &none);
    sets("empty pipes can be written", r, &in, &out, NULL);
    set_of(&in, a[0], b[0]);
    r = syscall(SYS_select, most, &in, NULL, NULL, &soon);
    sets("nothing to read", r, &in, NULL, NULL);
    printf("  time left: %ld %ld\n", (long)soon.tv_sec, (long)soon.tv_usec);
    if (write(a[1], "abc", 3) < 0) return 1;
    set_of(&in, a[0], b[0]);
    set_of(&ex, a[0], b[0]);
    struct timeval late = {50, 0};
    r = syscall(SYS_select, most, &in, NULL, &ex, &late);
    sets("three bytes", r, &in, NULL, &ex);
    printf("  time left: %s\n", late.tv_sec >= 40 && late.tv_sec <= 50 ? "right" : "wrong");
    set_of(&in, 40, -1);
    sets("a closed number", syscall(SYS_select, 41, &in, NULL, NULL, &none), NULL, NULL, NULL);
    set_of(&in, 40, a[0]);
    sets("a closed number behind the end", syscall(SYS_select, most, &in, NULL, NULL, &none), NULL, NULL, NULL);
    say("a negative count", syscall(SYS_select, -1, NULL, NULL, NULL, &none));
    struct timeval bad = {-1, 0};
    say("a negative time", syscall(SYS_select, 0, NULL, NULL, NULL, &bad));
    say("only a pause", syscall(SYS_select, 0, NULL, NULL, NULL, &(struct timeval){0, 10000}));
    pid_t pid = fork();
    if (pid == 0) {
        usleep(30000);
        if (write(b[1], "z", 1) < 0) _exit(1);
        _exit(0);
    }
    set_of(&in, b[0], -1);
    r = syscall(SYS_select, most, &in, NULL, NULL, NULL);
    sets("a byte that comes later", r, &in, NULL, NULL);
    waitpid(pid, NULL, 0);
    char c;
    if (read(b[0], &c, 1) != 1) return 1;

    puts("pselect and ppoll with a mask");
    sigset_t block, before;
    sigemptyset(&block);
    sigaddset(&block, SIGUSR1);
    sigprocmask(SIG_BLOCK, &block, &before);
    raise(SIGUSR1);
    printf("  blocked: %d\n", (int)rung);
    set_of(&in, b[0], -1);
    struct timespec ten = {10, 0};
    say("pselect with the signal open", pselect(most, &in, NULL, NULL, &ten, &before));
    printf("  came: %d\n", rung == SIGUSR1);
    sigset_t now;
    sigprocmask(SIG_BLOCK, NULL, &now);
    printf("  blocked again: %d\n", sigismember(&now, SIGUSR1));
    rung = 0;
    raise(SIGUSR1);
    struct pollfd p[2] = {{b[0], POLLIN, 0}, {a[0], POLLIN, 0}};
    say("ppoll with the signal open", ppoll(p, 1, &ten, &before));
    printf("  came: %d\n", rung == SIGUSR1);
    say("ppoll finds bytes", ppoll(p, 2, NULL, NULL));
    printf("  %d %d\n", p[0].revents, p[1].revents);
    say("ppoll, time over", ppoll(p, 1, &(struct timespec){0, 10000000}, NULL));
    say("ppoll, bad time", ppoll(p, 1, &(struct timespec){0, -1}, NULL));
    say("pselect, time over", pselect(most, &in, NULL, NULL, &(struct timespec){0, 10000000}, NULL));
    sigprocmask(SIG_SETMASK, &before, NULL);

    puts("dup and dup3");
    int d = dup(a[0]);
    say("dup gives the lowest", d);
    say("the bytes come through it", read(d, &c, 1));
    say("dup3", dup3(a[0], 20, O_CLOEXEC));
    say("its flag", fcntl(20, F_GETFD));
    say("dup3 onto itself", dup3(a[0], a[0], 0));
    say("dup3 with a bad flag", dup3(a[0], 21, O_APPEND));
    say("dup3 of a closed number", dup3(50, 21, 0));
    say("dup3 too high", dup3(a[0], 1 << 20, 0));
    say("dup of a closed number", dup(50));
    say("dup3 over it", dup3(a[0], 20, 0));
    say("its flag", fcntl(20, F_GETFD));

    puts("close_range");
    for (int fd = 30; fd < 36; fd++) dup2(a[0], fd);
    say("mark 32 and 33", syscall(SYS_close_range, 32, 33, 4));
    printf("  flags: %d %d %d %d\n", fcntl(31, F_GETFD), fcntl(32, F_GETFD), fcntl(33, F_GETFD), fcntl(34, F_GETFD));
    say("close 31 to 34", syscall(SYS_close_range, 31, 34, 0));
    printf("  open: %d %d %d %d\n", fcntl(30, F_GETFD), fcntl(31, F_GETFD), fcntl(34, F_GETFD), fcntl(35, F_GETFD));
    say("close the rest", syscall(SYS_close_range, 20, ~0U, 0));
    printf("  open: %d %d\n", fcntl(a[0], F_GETFD), fcntl(35, F_GETFD));
    say("the wrong way round", syscall(SYS_close_range, 9, 8, 0));
    say("a bad flag", syscall(SYS_close_range, 60, 61, 1));

    puts("mremap");
    long page = 4096;
    unsigned char *m = mmap(NULL, 4 * page, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);
    for (int i = 0; i < 4; i++) m[i * page] = i + 1;
    unsigned char *shorter = mremap(m, 4 * page, 2 * page, 0);
    printf("  shorter, same place: %d\n", shorter == m);
    content("content", m, 2 * page, page);
    unsigned char *longer = mremap(m, 2 * page, 3 * page, 0);
    printf("  longer, same place: %d\n", longer == m);
    content("content", m, 3 * page, page);
    unsigned char *wall = mmap(m + 3 * page, page, PROT_READ, MAP_PRIVATE | MAP_ANONYMOUS | MAP_FIXED, -1, 0);
    say("a wall behind it", wall == m + 3 * page);
    say("longer, no room, may not move", mremap(m, 3 * page, 5 * page, 0) == MAP_FAILED ? -1 : 0);
    unsigned char *moved = mremap(m, 3 * page, 600 * page, MREMAP_MAYMOVE);
    printf("  moved: %d\n", moved != MAP_FAILED && moved != m);
    content("content", moved, 5 * page, page);
    moved[599 * page] = 9;
    say("the old place is free", msync(m, page, MS_ASYNC));
    unsigned char *goal = mmap(NULL, 8 * page, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);
    memset(goal, 7, 8 * page);
    unsigned char *there = mremap(moved, 600 * page, 2 * page, MREMAP_MAYMOVE | MREMAP_FIXED, goal + 2 * page);
    printf("  at the wanted place: %d\n", there == goal + 2 * page);
    content("content", goal, 8 * page, page);
    say("overlapping", mremap(goal, 4 * page, 4 * page, MREMAP_MAYMOVE | MREMAP_FIXED, goal + page) == MAP_FAILED ? -1 : 0);
    say("fixed alone", mremap(goal, page, page, MREMAP_FIXED, goal) == MAP_FAILED ? -1 : 0);
    say("to nothing", mremap(goal, page, 0, MREMAP_MAYMOVE) == MAP_FAILED ? -1 : 0);
    say("not on a page", mremap(goal + 1, page, 2 * page, MREMAP_MAYMOVE) == MAP_FAILED ? -1 : 0);
    say("nothing there", mremap((void *)0x10000, page, 2 * page, MREMAP_MAYMOVE) == MAP_FAILED ? -1 : 0);
    int fd = open("/tmp/waits", O_CREAT | O_RDWR | O_TRUNC, 0644);
    if (ftruncate(fd, 6 * page) < 0) return 1;
    for (int i = 0; i < 6; i++)
        if (pwrite(fd, &(char){i + 10}, 1, i * page) < 0) return 1;
    unsigned char *file = mmap(NULL, 2 * page, PROT_READ | PROT_WRITE, MAP_SHARED, fd, page);
    content("a file from its second page", file, 2 * page, page);
    file = mremap(file, 2 * page, 5 * page, MREMAP_MAYMOVE);
    content("longer", file, 5 * page, page);
    file[4 * page] = 99;
    say("msync", msync(file, 5 * page, MS_SYNC));
    unsigned char byte;
    if (pread(fd, &byte, 1, 5 * page) != 1) return 1;
    say("the file has the byte", byte);
    say("msync of both kinds", msync(file, page, MS_SYNC | MS_ASYNC));
    say("msync not on a page", msync(file + 1, page, MS_SYNC));
    say("msync of a hole", msync((void *)0x10000, page, MS_SYNC));
    unsigned char *big = malloc(300000);
    memset(big, 5, 300000);
    big = realloc(big, 30000000);
    memset(big + 300000, 6, 1000);
    printf("  realloc keeps the bytes: %d %d %d\n", big[0], big[299999], big[300000]);
    unlink("/tmp/waits");
    return 0;
}
