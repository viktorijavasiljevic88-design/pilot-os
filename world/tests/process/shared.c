/* Memory that processes share, and waiting on it: semaphores, a lock and a
 * condition of the C library that are made for several processes, in memory
 * without a file and in a file of /dev/shm that each process has at another
 * address.
 *
 * Needs: mmap MAP_SHARED, fork, futex without PRIVATE, set_robust_list.
 */
#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <linux/futex.h>
#include <pthread.h>
#include <semaphore.h>
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mman.h>
#include <sys/syscall.h>
#include <sys/wait.h>
#include <time.h>
#include <unistd.h>

struct shared {
    sem_t ask, answer;
    pthread_mutex_t lock, robust;
    pthread_cond_t full;
    int count, items, word, second;
};

static void say(const char *what, long r) {
    if (r < 0) printf("  %s: %s\n", what, strerrorname_np(errno));
    else printf("  %s: %ld\n", what, r);
}

static struct shared *map(const char *path) {
    int fd = -1, kind = MAP_SHARED | MAP_ANONYMOUS;
    if (path) {
        fd = open(path, O_RDWR | O_CREAT, 0600);
        if (ftruncate(fd, 8192) < 0) exit(9);
        kind = MAP_SHARED;
    }
    struct shared *s = mmap(NULL, 8192, PROT_READ | PROT_WRITE, kind, fd, 0);
    if (s == MAP_FAILED) exit(8);
    if (fd >= 0) close(fd);
    return s;
}

static void prepare(struct shared *s) {
    pthread_mutexattr_t m;
    pthread_condattr_t c;
    pthread_mutexattr_init(&m);
    pthread_mutexattr_setpshared(&m, PTHREAD_PROCESS_SHARED);
    pthread_mutex_init(&s->lock, &m);
    pthread_mutexattr_setrobust(&m, PTHREAD_MUTEX_ROBUST);
    pthread_mutex_init(&s->robust, &m);
    pthread_condattr_init(&c);
    pthread_condattr_setpshared(&c, PTHREAD_PROCESS_SHARED);
    pthread_cond_init(&s->full, &c);
    sem_init(&s->ask, 1, 0);
    sem_init(&s->answer, 1, 0);
}

static long futex(int *at, int op, int value, const struct timespec *limit, int *second) {
    return syscall(SYS_futex, at, op, value, limit, second, 0);
}

static void work(struct shared *s, const char *path) {
    pid_t pid[4];
    fflush(stdout);
    for (int i = 0; i < 4; i++)
        if ((pid[i] = fork()) == 0) {
            if (path) { /* the same bytes at another address */
                struct shared *hole = mmap(NULL, 65536, PROT_NONE, MAP_PRIVATE | MAP_ANONYMOUS, -1, 0), *own = map(path);
                if (own == s || own == hole) _exit(7);
                s = own;
            }
            for (int n = 0; n < 200; n++) {
                pthread_mutex_lock(&s->lock);
                s->count++;
                if (n % 50 == 0) sched_yield();
                pthread_mutex_unlock(&s->lock);
            }
            sem_wait(&s->ask);
            pthread_mutex_lock(&s->lock);
            s->items++;
            pthread_cond_signal(&s->full);
            pthread_mutex_unlock(&s->lock);
            sem_post(&s->answer);
            _exit(0);
        }
    for (int i = 0; i < 4; i++) sem_post(&s->ask);
    pthread_mutex_lock(&s->lock);
    while (s->items < 4) pthread_cond_wait(&s->full, &s->lock);
    pthread_mutex_unlock(&s->lock);
    for (int i = 0; i < 4; i++) sem_wait(&s->answer);
    for (int i = 0; i < 4; i++) {
        int status;
        waitpid(pid[i], &status, 0);
        if (status) printf("  a child ended with %x\n", status);
    }
    printf("  counted to %d, %d items\n", s->count, s->items);
}

int main(void) {
    setbuf(stdout, NULL);
    puts("memory without a file");
    struct shared *s = map(NULL);
    prepare(s);
    work(s, NULL);

    puts("a file in /dev/shm");
    struct shared *f = map("/dev/shm/shared-test");
    prepare(f);
    work(f, "/dev/shm/shared-test");
    unlink("/dev/shm/shared-test");

    puts("a named semaphore");
    sem_t *named = sem_open("/shared-test", O_CREAT | O_EXCL, 0600, 1);
    say("made", named == SEM_FAILED ? -1 : 0);
    say("again", sem_open("/shared-test", O_CREAT | O_EXCL, 0600, 1) == SEM_FAILED ? -1 : 0);
    if (fork() == 0) {
        sem_t *own = sem_open("/shared-test", 0);
        sem_wait(own);
        usleep(20000);
        sem_post(own);
        _exit(0);
    }
    wait(NULL);
    int value;
    sem_getvalue(named, &value);
    say("value", value);
    sem_wait(named);
    struct timespec limit;
    clock_gettime(CLOCK_REALTIME, &limit);
    limit.tv_nsec += 20000000;
    if (limit.tv_nsec >= 1000000000) limit.tv_sec++, limit.tv_nsec -= 1000000000;
    say("nobody gives it back", sem_timedwait(named, &limit));
    say("unlink", sem_unlink("/shared-test"));

    puts("the owner of a lock dies");
    pid_t pid = fork();
    if (pid == 0) {
        pthread_mutex_lock(&s->robust);
        sem_post(&s->ask);
        pause();
        _exit(0);
    }
    sem_wait(&s->ask);
    pid_t waiter = fork();
    if (waiter == 0) {
        int r = pthread_mutex_lock(&s->robust);
        printf("  the one that waits gets: %s\n", r ? strerrorname_np(r) : "0");
        pthread_mutex_consistent(&s->robust);
        pthread_mutex_unlock(&s->robust);
        _exit(0);
    }
    usleep(50000);
    kill(pid, SIGKILL);
    waitpid(pid, NULL, 0);
    waitpid(waiter, NULL, 0);
    say("the lock works again", pthread_mutex_lock(&s->robust));

    puts("waking and moving by hand");
    for (int i = 0; i < 3; i++)
        if (fork() == 0) {
            sem_post(&s->ask);
            long r = futex(&s->word, FUTEX_WAIT, 0, NULL, NULL);
            _exit(r == 0 ? 0 : 1);
        }
    for (int i = 0; i < 3; i++) sem_wait(&s->ask);
    usleep(50000);
    say("a private wake finds nobody", futex(&s->second, FUTEX_WAKE | FUTEX_PRIVATE_FLAG, 9, NULL, NULL));
    say("wake one, move two", futex(&s->word, FUTEX_REQUEUE, 1, (void *)2, &s->second));
    say("nobody is left at the first", futex(&s->word, FUTEX_WAKE, 9, NULL, NULL));
    say("two at the second", futex(&s->second, FUTEX_WAKE, 9, NULL, NULL));
    int bad = 0, status;
    while (wait(&status) > 0) bad += status != 0;
    say("children that went wrong", bad);
    return 0;
}
