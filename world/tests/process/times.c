/* Clocks and sleeps (contract, 8.2 and 8.5).
 *
 * Needs: clock_gettime (the clock that only counts never goes back),
 * clock_nanosleep for a length of time and until a time of either clock,
 * clock_getres, gettimeofday and time that agree with the date's clock,
 * getrandom that gives other bytes each time, sched_yield, uname.
 */
#define _GNU_SOURCE
#include <errno.h>
#include <sched.h>
#include <stdio.h>
#include <string.h>
#include <sys/random.h>
#include <sys/time.h>
#include <sys/utsname.h>
#include <time.h>
#include <unistd.h>

static long long ns(clockid_t clock) {
    struct timespec t;
    if (clock_gettime(clock, &t)) return -1;
    return t.tv_sec * 1000000000LL + t.tv_nsec;
}

static const char *about(long long took, long long want) {
    return took >= want && took < want + 600000000LL ? "right" : "wrong";
}

int main(void) {
    /* 1. The counting clock never goes back. */
    long long last = ns(CLOCK_MONOTONIC), back = 0;
    for (int i = 0; i < 2000; i++) { long long now = ns(CLOCK_MONOTONIC); back += now < last; last = now; }
    printf("monotonic: went back %lld times\n", back);

    /* 2. Sleeps: a length of time, and until a time of each clock. */
    struct timespec t = {0, 120 * 1000000};
    long long before = ns(CLOCK_MONOTONIC);
    int r = clock_nanosleep(CLOCK_MONOTONIC, 0, &t, 0);
    printf("sleep 120 ms: %d, time %s\n", r, about(ns(CLOCK_MONOTONIC) - before, 120000000));
    for (int which = 0; which < 2; which++) {
        clockid_t clock = which ? CLOCK_REALTIME : CLOCK_MONOTONIC;
        before = ns(clock);
        long long until = before + 120000000;
        t = (struct timespec){until / 1000000000, until % 1000000000};
        r = clock_nanosleep(clock, TIMER_ABSTIME, &t, 0);
        printf("sleep until a time of clock %d: %d, time %s\n", which, r, about(ns(clock) - before, 120000000));
    }
    t = (struct timespec){0, 0};
    before = ns(CLOCK_MONOTONIC);
    r = clock_nanosleep(CLOCK_MONOTONIC, TIMER_ABSTIME, &t, 0);
    printf("sleep until a time that has passed: %d, at once %d\n", r, ns(CLOCK_MONOTONIC) - before < 100000000);
    t = (struct timespec){0, 2000000000};
    printf("sleep with a bad time: %d\n", clock_nanosleep(CLOCK_MONOTONIC, 0, &t, 0));
    printf("sleep on a clock that is none: %d\n", clock_nanosleep(77, 0, &t, 0));

    /* 3. The three ways to ask for the date agree. */
    struct timeval tv;
    gettimeofday(&tv, 0);
    long long date = ns(CLOCK_REALTIME) / 1000000000;
    time_t seconds = time(0);
    printf("date: gettimeofday %s, time %s, after 2024 %d\n",
           tv.tv_sec - date >= -1 && tv.tv_sec - date <= 1 ? "agrees" : "differs",
           seconds - date >= -1 && seconds - date <= 1 ? "agrees" : "differs", date > 1704067200LL);

    /* 4. The step of the clocks, and clocks that do not exist. */
    struct timespec res;
    r = clock_getres(CLOCK_MONOTONIC, &res);
    printf("getres: %d, %ld s %ld ns\n", r, (long)res.tv_sec, res.tv_nsec);
    errno = 0;
    r = clock_gettime(77, &t);
    printf("a clock that is none: %d %s\n", r, strerror(errno));

    /* 5. The time that this process used: it grows while the process works. */
    long long used = ns(CLOCK_PROCESS_CPUTIME_ID);
    volatile unsigned long x = 0;
    long long start = ns(CLOCK_MONOTONIC);
    while (ns(CLOCK_MONOTONIC) - start < 200000000) for (int i = 0; i < 100000; i++) x += i;
    long long more = ns(CLOCK_PROCESS_CPUTIME_ID) - used;
    printf("processor time: after 200 ms of work it grew by %s\n", more > 50000000 && more < 600000000 ? "50 to 600 ms" : "a wrong amount");

    /* 6. Random bytes are new each time. */
    unsigned char a[32], b[32];
    long got = getrandom(a, sizeof a, 0);
    getrandom(b, sizeof b, GRND_NONBLOCK);
    printf("getrandom: %ld bytes, the second 32 are %s\n", got, memcmp(a, b, 32) ? "other bytes" : "THE SAME");
    errno = 0;
    printf("getrandom with a flag that is none: %zd %s\n", getrandom(a, 1, 0x40), strerror(errno));

    /* 7. Small facts. */
    printf("sched_yield: %d\n", sched_yield());
    struct utsname u;
    uname(&u);
    printf("uname: %s %s\n", u.sysname, u.machine);
    return 0;
}
