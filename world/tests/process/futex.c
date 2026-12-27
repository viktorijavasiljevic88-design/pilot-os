/* futex as the contract lists it (8.5): WAIT, WAKE and WAIT_BITSET, also
 * with PRIVATE and with an absolute CLOCK_REALTIME time.
 *
 * The fourth check is the lost wake-up of 8.2: a waiter is woken without a
 * change of the word. A world kernel that compares the word again when the
 * waiter runs again would let it sleep for ever.
 */
#define _GNU_SOURCE
#include <errno.h>
#include <linux/futex.h>
#include <pthread.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>
#include <sys/syscall.h>
#include <time.h>
#include <unistd.h>

static long futex(uint32_t *at, int op, uint32_t value, const struct timespec *time, uint32_t *at2, uint32_t value3) {
    return syscall(SYS_futex, at, op, value, time, at2, value3);
}

static long ms(clockid_t clock) {
    struct timespec t;
    clock_gettime(clock, &t);
    return t.tv_sec * 1000 + t.tv_nsec / 1000000;
}

static uint32_t word, other, asleep;
static int results[4];

static void *waiter(void *arg) {
    long me = (long)arg;
    __atomic_add_fetch(&asleep, 1, __ATOMIC_SEQ_CST);
    long r = futex(&word, FUTEX_WAIT_PRIVATE, 0, 0, 0, 0);
    results[me] = r == 0 ? 0 : errno;
    return 0;
}

/* Waits until `n` threads are inside their futex call (as far as a program can tell). */
static void settle(uint32_t n) {
    while (__atomic_load_n(&asleep, __ATOMIC_SEQ_CST) < n) usleep(1000);
    usleep(100 * 1000);
}

int main(void) {
    struct timespec t;
    /* 1. The word does not hold the value: "try again". */
    word = 1;
    long r = futex(&word, FUTEX_WAIT, 0, 0, 0, 0);
    printf("wait on another value: %ld %s\n", r, strerror(errno));

    /* 2. A time limit: 150 ms from now. */
    word = 0;
    t = (struct timespec){0, 150 * 1000000};
    long before = ms(CLOCK_MONOTONIC);
    r = futex(&word, FUTEX_WAIT_PRIVATE, 0, &t, 0, 0);
    long took = ms(CLOCK_MONOTONIC) - before;
    printf("wait 150 ms: %ld %s, took %s\n", r, strerror(errno), took >= 150 && took < 800 ? "150 to 800 ms" : "the wrong time");

    /* 3. A time of the date's clock: 150 ms ahead, then one that has passed. */
    clock_gettime(CLOCK_REALTIME, &t);
    before = t.tv_sec * 1000L + t.tv_nsec / 1000000;
    t.tv_nsec += 150 * 1000000;
    if (t.tv_nsec >= 1000000000) { t.tv_sec++; t.tv_nsec -= 1000000000; }
    r = futex(&word, FUTEX_WAIT_BITSET | FUTEX_CLOCK_REALTIME, 0, &t, 0, FUTEX_BITSET_MATCH_ANY);
    took = ms(CLOCK_REALTIME) - before;
    printf("wait until a date: %ld %s, took %s\n", r, strerror(errno), took >= 150 ? "150 ms or more" : "too short");
    t.tv_sec -= 10;
    r = futex(&word, FUTEX_WAIT_BITSET_PRIVATE | FUTEX_CLOCK_REALTIME, 0, &t, 0, FUTEX_BITSET_MATCH_ANY);
    printf("wait until a date that has passed: %ld %s\n", r, strerror(errno));
    r = futex(&word, FUTEX_WAIT_BITSET, 0, 0, 0, 0);
    printf("wait with no bits: %ld %s\n", r, strerror(errno));

    /* 4. A wake without a change of the word must not be lost. */
    pthread_t th[4];
    pthread_create(&th[0], 0, waiter, (void *)0);
    settle(1);
    r = futex(&word, FUTEX_WAKE_PRIVATE, 1, 0, 0, 0);
    pthread_join(th[0], 0);
    printf("wake one: woke %ld, the waiter got %d\n", r, results[0]);
    printf("wake nobody: %ld\n", futex(&word, FUTEX_WAKE, 5, 0, 0, 0));

    /* 5. Three waiters: wake two, then the rest. */
    asleep = 0;
    for (long i = 1; i < 4; i++) pthread_create(&th[i], 0, waiter, (void *)i);
    settle(3);
    long first = futex(&word, FUTEX_WAKE_PRIVATE, 2, 0, 0, 0);
    long rest = futex(&word, FUTEX_WAKE_PRIVATE, 5, 0, 0, 0);
    for (int i = 1; i < 4; i++) pthread_join(th[i], 0);
    printf("wake two of three: %ld, then %ld; they got %d %d %d\n", first, rest, results[1], results[2], results[3]);

    /* 6. Waiters are moved to another word and woken there. */
    asleep = 0;
    for (long i = 1; i < 3; i++) pthread_create(&th[i], 0, waiter, (void *)i);
    settle(2);
    long moved = futex(&word, FUTEX_CMP_REQUEUE_PRIVATE, 0, (void *)(long)2, &other, 0);
    long here = futex(&word, FUTEX_WAKE_PRIVATE, 5, 0, 0, 0);
    long there = futex(&other, FUTEX_WAKE_PRIVATE, 5, 0, 0, 0);
    for (int i = 1; i < 3; i++) pthread_join(th[i], 0);
    printf("requeue: moved %ld, woke %ld on the first word and %ld on the second\n", moved, here, there);

    /* 7. A kind of futex that the world kernel does not have says so. */
    r = futex(&word, 99, 0, 0, 0, 0);
    printf("unknown kind: %ld %s\n", r, strerror(errno));
    return 0;
}
