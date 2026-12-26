/* A signal that interrupts a sleep, and other calls that wait.
 *
 * Needs: alarm, clock_nanosleep that ends with "interrupted" and tells the
 * time that was left, read that goes on or ends as the handler's flags say
 * (SA_RESTART), rt_sigsuspend, a blocked signal that arrives once, pause,
 * and a sleep that really takes its time (8.5: "sleep hides a missing
 * clock_nanosleep").
 */
#define _GNU_SOURCE
#include <errno.h>
#include <signal.h>
#include <stdio.h>
#include <string.h>
#include <sys/wait.h>
#include <time.h>
#include <unistd.h>

static volatile sig_atomic_t got, count;
static void on(int s) { got = s; count++; }

static long ms_now(void) {
    struct timespec t;
    clock_gettime(CLOCK_MONOTONIC, &t);
    return t.tv_sec * 1000 + t.tv_nsec / 1000000;
}

static void handle(int sig, int flags) {
    struct sigaction sa;
    memset(&sa, 0, sizeof sa);
    sa.sa_handler = on;
    sa.sa_flags = flags;
    sigaction(sig, &sa, 0);
}

/* A child that sends `sig` to its parent after `ms`, then writes one byte into `fd` after `ms` more. */
static pid_t helper(int sig, int ms, int fd) {
    pid_t p = fork();
    if (p == 0) {
        usleep(ms * 1000);
        kill(getppid(), sig);
        if (fd >= 0) { usleep(ms * 1000); write(fd, "x", 1); }
        _exit(0);
    }
    return p;
}

int main(void) {
    /* 1. A sleep takes its time. */
    long before = ms_now();
    usleep(300 * 1000);
    long took = ms_now() - before;
    printf("sleep: 300 ms took %s\n", took >= 300 && took < 900 ? "300 to 900 ms" : "the wrong time");

    /* 2. alarm interrupts a sleep of 5 s after 1 s; 4 s are left. */
    handle(SIGALRM, 0);
    printf("alarm: none before %u\n", alarm(1));
    struct timespec want = {5, 0}, left = {0, 0};
    before = ms_now();
    int r = nanosleep(&want, &left);
    took = ms_now() - before;
    printf("alarm: nanosleep %d %s, handler saw %d, took %s, left %s\n", r, strerror(errno), (int)got,
           took >= 1000 && took < 2500 ? "about 1 s" : "the wrong time",
           left.tv_sec == 3 || (left.tv_sec == 4 && left.tv_nsec < 100000000) ? "about 4 s" : "the wrong time");
    alarm(3);
    printf("alarm: taken back with %u s left\n", alarm(0));

    /* 3. A handler without SA_RESTART ends a waiting read with "interrupted". */
    int fd[2];
    if (pipe(fd)) return 1;
    char c = 0;
    got = 0;
    handle(SIGUSR1, 0);
    pid_t p = helper(SIGUSR1, 150, -1);
    errno = 0;
    r = read(fd[0], &c, 1);
    printf("read: %d %s, handler saw %d\n", r, strerror(errno), (int)got);
    waitpid(p, 0, 0);

    /* 4. With SA_RESTART the read goes on after the handler and gets the byte. */
    got = 0;
    handle(SIGUSR1, SA_RESTART);
    p = helper(SIGUSR1, 150, fd[1]);
    errno = 0;
    r = read(fd[0], &c, 1);
    printf("read again: %d '%c', handler saw %d\n", r, c, (int)got);
    waitpid(p, 0, 0);

    /* 5. A sleep ends with "interrupted" even with SA_RESTART. */
    got = 0;
    p = helper(SIGUSR1, 150, -1);
    want = (struct timespec){3, 0};
    errno = 0;
    r = nanosleep(&want, 0);
    printf("sleep with SA_RESTART: %d %s\n", r, strerror(errno));
    waitpid(p, 0, 0);

    /* 6. rt_sigsuspend: the signal is blocked, and taken only inside the call. */
    sigset_t block, old, none;
    sigemptyset(&block); sigaddset(&block, SIGUSR1);
    sigprocmask(SIG_BLOCK, &block, &old);
    got = 0;
    p = helper(SIGUSR1, 100, -1);
    usleep(300 * 1000);
    int early = got;
    sigemptyset(&none);
    errno = 0;
    r = sigsuspend(&none);
    sigset_t now;
    sigprocmask(SIG_SETMASK, &old, &now);
    printf("sigsuspend: before %d, %d %s, handler saw %d, blocked again afterwards %d\n",
           early, r, strerror(errno), (int)got, sigismember(&now, SIGUSR1));
    waitpid(p, 0, 0);

    /* 7. A blocked signal that is sent twice arrives once. */
    count = 0;
    sigprocmask(SIG_BLOCK, &block, 0);
    kill(getpid(), SIGUSR1);
    kill(getpid(), SIGUSR1);
    sigset_t waiting;
    sigemptyset(&waiting);
    int before_unblock = count;
    sigprocmask(SIG_UNBLOCK, &block, 0);
    printf("blocked: handler ran %d times before, %d after\n", before_unblock, (int)count);

    /* 8. pause ends when a handler has run. */
    handle(SIGALRM, SA_RESTART);
    alarm(1);
    errno = 0;
    r = pause();
    printf("pause: %d %s\n", r, strerror(errno));

    /* 9. raise sends a signal to this thread; an ignored signal does nothing. */
    got = 0;
    raise(SIGUSR1);
    signal(SIGUSR2, SIG_IGN);
    raise(SIGUSR2);
    printf("raise: handler saw %d; still here after an ignored signal\n", (int)got);
    return 0;
}
