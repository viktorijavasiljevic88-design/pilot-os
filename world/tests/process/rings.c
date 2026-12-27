/* Clocks that ring: setitimer, getitimer, the timers of timer_create, and
 * nanosleep. No line depends on how fast the machine is.
 *
 * Needs: setitimer, getitimer, timer_create, timer_settime, timer_gettime,
 * timer_getoverrun, timer_delete, nanosleep, sigprocmask, sigwaitinfo is not used.
 */
#define _GNU_SOURCE
#include <errno.h>
#include <signal.h>
#include <stdio.h>
#include <string.h>
#include <sys/syscall.h>
#include <sys/time.h>
#include <time.h>
#include <unistd.h>

static volatile sig_atomic_t rung, last, code, value, overrun;
static timer_t made;

static void say(const char *what, long r) {
    if (r < 0) printf("  %s: %s\n", what, strerrorname_np(errno));
    else printf("  %s: %ld\n", what, r);
}

static void ring(int signal, siginfo_t *info, void *context) {
    (void)context;
    rung++;
    last = signal;
    code = info->si_code;
    value = info->si_value.sival_int;
    if (code == SI_TIMER) overrun = info->si_overrun;
}

static double since(const struct timespec *t) {
    struct timespec now;
    clock_gettime(CLOCK_MONOTONIC, &now);
    return now.tv_sec - t->tv_sec + (now.tv_nsec - t->tv_nsec) / 1e9;
}

static void about(const char *what, double got, double least, double most) {
    if (got >= least && got <= most) printf("  %s: right\n", what);
    else printf("  %s: WRONG, %f\n", what, got);
}

static double seconds(struct timespec t) { return t.tv_sec + t.tv_nsec / 1e9; }

int main(void) {
    setbuf(stdout, NULL);
    struct sigaction act = {.sa_sigaction = ring, .sa_flags = SA_SIGINFO};
    sigaction(SIGALRM, &act, NULL);
    sigaction(SIGUSR1, &act, NULL);
    sigaction(SIGRTMIN, &act, NULL);
    struct timespec start;

    puts("setitimer");
    struct itimerval set = {{0, 0}, {5, 0}}, was;
    memset(&was, 0x55, sizeof was);
    say("set", setitimer(ITIMER_REAL, &set, &was));
    printf("  before: %ld %ld %ld %ld\n", was.it_interval.tv_sec, was.it_interval.tv_usec, was.it_value.tv_sec, was.it_value.tv_usec);
    say("get", getitimer(ITIMER_REAL, &was));
    about("left", was.it_value.tv_sec + was.it_value.tv_usec / 1e6, 3, 5);
    say("alarm knows it", alarm(0) >= 4);
    say("get", getitimer(ITIMER_REAL, &was));
    about("nothing left", was.it_value.tv_sec + was.it_value.tv_usec / 1e6, 0, 0);
    set = (struct itimerval){{0, 20000}, {0, 50000}};
    clock_gettime(CLOCK_MONOTONIC, &start);
    setitimer(ITIMER_REAL, &set, NULL);
    while (rung < 5) pause();
    about("five rings", since(&start), 0.125, 30);
    printf("  signal %d, code %d\n", last, code);
    getitimer(ITIMER_REAL, &was);
    printf("  again after %ld\n", was.it_interval.tv_usec);
    set = (struct itimerval){{1, 0}, {0, 0}};
    say("turn it off", setitimer(ITIMER_REAL, &set, NULL));
    getitimer(ITIMER_REAL, &was);
    printf("  off: %ld %ld\n", was.it_interval.tv_sec, was.it_value.tv_sec);
    set.it_value.tv_usec = 1000000;
    say("a million microseconds", setitimer(ITIMER_REAL, &set, NULL));
    say("no such clock", setitimer(7, &set, NULL));

    puts("timer_create");
    struct sigevent event = {.sigev_notify = SIGEV_SIGNAL, .sigev_signo = SIGRTMIN, .sigev_value.sival_int = 77};
    say("make", timer_create(CLOCK_MONOTONIC, &event, &made));
    struct itimerspec spec = {{0, 0}, {0, 0}}, left;
    say("get", timer_gettime(made, &left));
    about("not set", seconds(left.it_value), 0, 0);
    spec.it_value.tv_nsec = 30000000;
    rung = 0;
    clock_gettime(CLOCK_MONOTONIC, &start);
    say("set", timer_settime(made, 0, &spec, NULL));
    while (rung < 1) pause();
    about("one ring", since(&start), 0.03, 30);
    printf("  signal right %d, code %d, value %d\n", last == SIGRTMIN, code, value);
    say("overrun", timer_getoverrun(made));
    spec = (struct itimerspec){{0, 10000000}, {0, 10000000}};
    sigset_t block, old;
    sigemptyset(&block);
    sigaddset(&block, SIGRTMIN);
    sigprocmask(SIG_BLOCK, &block, &old);
    rung = 0;
    timer_settime(made, 0, &spec, NULL);
    usleep(100000);
    timer_gettime(made, &left);
    about("interval", seconds(left.it_interval), 0.01, 0.01);
    printf("  blocked: %d\n", (int)rung);
    sigprocmask(SIG_SETMASK, &old, NULL);
    printf("  open: rang %d, and missed some %d\n", rung >= 1, overrun >= 3);
    timer_settime(made, 0, &(struct itimerspec){{0, 0}, {0, 0}}, NULL);
    struct timespec date;
    clock_gettime(CLOCK_REALTIME, &date);
    timer_t dated;
    event.sigev_signo = SIGUSR1;
    say("make a dated one", timer_create(CLOCK_REALTIME, &event, &dated));
    spec = (struct itimerspec){{0, 0}, {date.tv_sec - 1, 0}};
    rung = 0;
    say("a date that has passed", timer_settime(dated, TIMER_ABSTIME, &spec, NULL));
    while (rung < 1) pause();
    printf("  rang, signal right %d\n", last == SIGUSR1);
    spec.it_value.tv_sec = date.tv_sec + 100;
    timer_settime(dated, TIMER_ABSTIME, &spec, NULL);
    timer_gettime(dated, &left);
    about("a date to come", seconds(left.it_value), 60, 100);
    timer_t plain, silent;
    say("make a plain one", timer_create(CLOCK_REALTIME, NULL, &plain));
    spec = (struct itimerspec){{0, 0}, {0, 1000000}};
    rung = 0;
    timer_settime(plain, 0, &spec, NULL);
    while (rung < 1) pause();
    printf("  signal %d\n", last);
    event.sigev_notify = SIGEV_NONE;
    say("make a silent one", timer_create(CLOCK_MONOTONIC, &event, &silent));
    say("a bad length", timer_settime(silent, 0, &(struct itimerspec){{0, 0}, {0, 1000000000}}, NULL));
    say("delete", timer_delete(made));
    say("delete again", timer_delete(made));
    say("no such timer", syscall(SYS_timer_gettime, 4711, &left));
    event.sigev_notify = SIGEV_SIGNAL;
    event.sigev_signo = 99;
    say("a bad signal", timer_create(CLOCK_MONOTONIC, &event, &made));
    say("a bad clock", timer_create(55, NULL, &made));

    puts("nanosleep");
    struct timespec wish = {0, 30000000}, rest = {9, 9};
    clock_gettime(CLOCK_MONOTONIC, &start);
    say("sleep", syscall(SYS_nanosleep, &wish, &rest));
    about("slept", since(&start), 0.03, 30);
    set = (struct itimerval){{0, 0}, {0, 20000}};
    setitimer(ITIMER_REAL, &set, NULL);
    wish = (struct timespec){50, 0};
    say("a sleep that is broken off", syscall(SYS_nanosleep, &wish, &rest));
    about("the rest", seconds(rest), 20, 49.99);
    wish.tv_nsec = -1;
    say("a bad length", syscall(SYS_nanosleep, &wish, &rest));
    return 0;
}
