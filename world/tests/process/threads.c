/* A thread pool that passes work around.
 *
 * Eight workers take jobs from one queue (a mutex and two condition
 * variables). A job goes through three stages; after each stage the worker
 * puts it back, so another worker may take it. Then a token goes round a ring
 * of four threads 4,000 times. Every count is exact, so the output is the
 * same on every run: on Linux, in a world, and in a world that is put back in
 * the middle.
 *
 * Needs: clone for threads, futex (WAIT, WAKE, WAIT_BITSET), a thread pointer
 * of its own for each thread, CLONE_CHILD_CLEARTID for pthread_join.
 */
#define _GNU_SOURCE
#include <pthread.h>
#include <stdio.h>
#include <stdlib.h>
#include <unistd.h>

#define WORKERS 8
#define JOBS 2000
#define STAGES 3
#define ROOM 64

struct job { int number, stage; long value; };

/* New jobs come through a small queue: the maker waits when it is full.
 * Jobs that go round again lie in a second one that has room for all. */
static pthread_mutex_t lock = PTHREAD_MUTEX_INITIALIZER;
static pthread_cond_t not_empty = PTHREAD_COND_INITIALIZER, not_full = PTHREAD_COND_INITIALIZER;
static struct job fresh[ROOM], again[JOBS];
static int fresh_head, fresh_count, again_head, again_count, finished, closed;
static long total;
static __thread long mine;          /* every thread has its own */
static long done_by[WORKERS];

static void *worker(void *arg) {
    long me = (long)arg;
    pthread_mutex_lock(&lock);
    for (;;) {
        while (fresh_count + again_count == 0 && !closed) pthread_cond_wait(&not_empty, &lock);
        if (fresh_count + again_count == 0) break;
        struct job j;
        if (again_count) {
            j = again[again_head];
            again_head = (again_head + 1) % JOBS;
            again_count--;
        } else {
            j = fresh[fresh_head];
            fresh_head = (fresh_head + 1) % ROOM;
            fresh_count--;
            pthread_cond_signal(&not_full);
        }
        pthread_mutex_unlock(&lock);
        /* The work, outside the lock. */
        j.value = j.value * 31 + j.number + j.stage;
        j.stage++;
        mine++;
        if (j.number % 97 == 0) sched_yield();
        pthread_mutex_lock(&lock);
        if (j.stage < STAGES) {
            again[(again_head + again_count++) % JOBS] = j;   /* another worker may take it */
            pthread_cond_signal(&not_empty);
        } else {
            total += j.value % 1000003;
            if (++finished == JOBS) { closed = 1; pthread_cond_broadcast(&not_empty); }
        }
    }
    pthread_mutex_unlock(&lock);
    done_by[me] = mine;
    return (void *)(me + 100);
}

static pthread_mutex_t ring_lock = PTHREAD_MUTEX_INITIALIZER;
static pthread_cond_t ring_turn = PTHREAD_COND_INITIALIZER;
static int token, ring_done;
static long turns[4];

static void *ring(void *arg) {
    long me = (long)arg;
    for (;;) {
        pthread_mutex_lock(&ring_lock);
        while (token % 4 != me && !ring_done) pthread_cond_wait(&ring_turn, &ring_lock);
        if (ring_done) { pthread_mutex_unlock(&ring_lock); break; }
        turns[me]++;
        if (++token >= 4000) ring_done = 1;
        pthread_cond_broadcast(&ring_turn);
        pthread_mutex_unlock(&ring_lock);
    }
    return 0;
}

int main(void) {
    pthread_t t[WORKERS];
    for (long i = 0; i < WORKERS; i++)
        if (pthread_create(&t[i], 0, worker, (void *)i)) { puts("pthread_create failed"); return 1; }
    pthread_mutex_lock(&lock);
    for (int i = 0; i < JOBS; i++) {
        while (fresh_count == ROOM) pthread_cond_wait(&not_full, &lock);
        fresh[(fresh_head + fresh_count++) % ROOM] = (struct job){i, 0, i};
        pthread_cond_signal(&not_empty);
    }
    pthread_mutex_unlock(&lock);
    long sum = 0, joined = 0;
    for (int i = 0; i < WORKERS; i++) {
        void *r;
        pthread_join(t[i], &r);
        joined += (long)r == i + 100;
        sum += done_by[i];
    }
    printf("pool: %d jobs finished, total %ld, %ld stages done, %ld workers joined, main did %ld\n",
           finished, total, sum, joined, mine);

    pthread_t r[4];
    for (long i = 0; i < 4; i++) pthread_create(&r[i], 0, ring, (void *)i);
    for (int i = 0; i < 4; i++) pthread_join(r[i], 0);
    printf("ring: %ld %ld %ld %ld turns\n", turns[0], turns[1], turns[2], turns[3]);
    return 0;
}
