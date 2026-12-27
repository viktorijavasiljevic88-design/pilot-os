/* The names of processes and threads, and what /proc tells about them.
 *
 * Needs: prctl PR_SET_NAME and PR_GET_NAME, fork, execve (of a program, a link
 * and a script), clone, and /proc/PID/{comm,stat,status}.
 */
#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <pthread.h>
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/prctl.h>
#include <sys/stat.h>
#include <sys/wait.h>
#include <time.h>
#include <unistd.h>

/* The text of /proc/PID/FILE, without its last newline. */
static const char *text(pid_t pid, const char *file) {
    static char buffer[4096];
    char path[64];
    snprintf(path, sizeof path, "/proc/%d/%s", (int)pid, file);
    int fd = open(path, O_RDONLY);
    if (fd < 0) return "(no file)";
    ssize_t n = read(fd, buffer, sizeof buffer - 1);
    close(fd);
    if (n < 0) return "(cannot be read)";
    buffer[n] = 0;
    if (n > 0 && buffer[n - 1] == '\n') buffer[n - 1] = 0;
    return buffer;
}

/* The three places that give the name of a process must agree. */
static void named(const char *what, pid_t pid) {
    char comm[64], stat[64] = "?", status[64] = "?";
    snprintf(comm, sizeof comm, "%s", text(pid, "comm"));
    const char *line = text(pid, "stat"), *from = strchr(line, '('), *to = strrchr(line, ')');
    if (from && to) snprintf(stat, sizeof stat, "%.*s", (int)(to - from - 1), from + 1);
    sscanf(text(pid, "status"), "Name:\t%63[^\n]", status);
    printf("  %s: comm '%s', stat '%s', status '%s'\n", what, comm, stat, status);
}

/* Field N of /proc/PID/stat, counted from 1 as in the manual. */
static long long field(pid_t pid, int n) {
    const char *at = strrchr(text(pid, "stat"), ')');
    if (!at) return -99;
    at += 2;
    for (int i = 3; i < n && at; i++) {
        at = strchr(at, ' ');
        if (at) at++;
    }
    return at ? atoll(at) : -98;
}

static char letter(pid_t pid) {
    const char *at = strrchr(text(pid, "stat"), ')');
    return at ? at[2] : '?';
}

static void own(const char *what) {
    char name[17] = "";
    prctl(PR_GET_NAME, name);
    printf("  %s: prctl '%s'\n", what, name);
}

static void *thread(void *arg) {
    (void)arg;
    own("a new thread has the name of its maker");
    prctl(PR_SET_NAME, "helper");
    own("the thread after it named itself");
    named("the process keeps its name", getpid());
    /* A child of this thread is called like the thread. */
    fflush(stdout);
    pid_t child = fork();
    if (child == 0) {
        named("a child of the thread", getpid());
        fflush(stdout);
        _exit(0);
    }
    waitpid(child, NULL, 0);
    return NULL;
}

/* Runs `path` with the word `show`: this program again, under another name. */
static void run_as(const char *what, const char *path) {
    printf("%s\n", what);
    fflush(stdout);
    pid_t child = fork();
    if (child == 0) {
        execl(path, "any-first-word", "show", (char *)NULL);
        printf("  cannot start: %s\n", strerrorname_np(errno));
        fflush(stdout);
        _exit(1);
    }
    waitpid(child, NULL, 0);
}

static void write_file(const char *path, const char *what, int mode) {
    int fd = open(path, O_WRONLY | O_CREAT | O_TRUNC, mode);
    if (fd < 0 || write(fd, what, strlen(what)) < 0) exit(9);
    close(fd);
}

static void nap(int ms) {
    struct timespec t = {ms / 1000, ms % 1000 * 1000000L};
    while (nanosleep(&t, &t) < 0 && errno == EINTR) {
    }
}

static void stats(void) {
    int pipes[2];
    if (pipe(pipes) < 0) _exit(1);
    fflush(stdout);
    pid_t child = fork();
    if (child == 0) {
        char c;
        close(pipes[1]);
        while (read(pipes[0], &c, 1) < 0 && errno == EINTR) {
        }
        _exit(3);
    }
    close(pipes[0]);
    setpgid(child, child);
    while (letter(child) != 'S') nap(5);
    printf("  a child that waits: %c, parent %s, group %s, session %s, no terminal: %lld %lld\n", letter(child),
           field(child, 4) == getpid() ? "right" : "wrong", field(child, 5) == child ? "right" : "wrong",
           field(child, 6) == getpid() ? "right" : "wrong", field(child, 7), field(child, 8));
    printf("  priority %lld, nice %lld, threads %lld\n", field(child, 18), field(child, 19), field(child, 20));
    printf("  %s\n", strstr(text(child, "status"), "State:\tS (sleeping)") ? "S (sleeping)" : "wrong state");
    kill(child, SIGSTOP);
    waitpid(child, NULL, WUNTRACED);
    printf("  stopped: %c, %s\n", letter(child), strstr(text(child, "status"), "State:\tT (stopped)") ? "T (stopped)" : "wrong state");
    kill(child, SIGCONT);
    while (letter(child) != 'S') nap(5);
    close(pipes[1]);
    while (letter(child) != 'Z') nap(5);
    named("ended, not asked for yet", child);
    printf("  ended: %c, %s\n", letter(child), strstr(text(child, "status"), "State:\tZ (zombie)") ? "Z (zombie)" : "wrong state");
    int status = 0;
    waitpid(child, &status, 0);
    printf("  exit %d, then %s\n", WEXITSTATUS(status), text(child, "comm"));

    /* The time of the start and the time used, in hundredths of a second. */
    long long before = field(getpid(), 14) + field(getpid(), 15), born = field(getpid(), 22);
    struct timespec start, now;
    clock_gettime(CLOCK_PROCESS_CPUTIME_ID, &start);
    do {
        /* Work between two looks at the clock: the number of calls stays about the same from run to run. */
        for (volatile int i = 0; i < 3000000; i++) {
        }
        clock_gettime(CLOCK_PROCESS_CPUTIME_ID, &now);
    } while ((now.tv_sec - start.tv_sec) * 1000 + (now.tv_nsec - start.tv_nsec) / 1000000 < 300);
    long long used = field(getpid(), 14) + field(getpid(), 15) - before;
    printf("  300 ms of work are counted: %s\n", used >= 20 && used < 200 ? "yes" : "no");
    printf("  the time of the start stays: %s\n", field(getpid(), 22) == born ? "yes" : "no");
    nap(60);
    fflush(stdout);
    child = fork();
    if (child == 0) _exit(0);
    printf("  a child starts later: %s\n", field(child, 22) > born ? "yes" : "no");
    waitpid(child, NULL, 0);
}

int main(int argc, char **argv) {
    if (argc > 1 && !strcmp(argv[1], "show")) {
        named("it is called", getpid());
        own("it is called");
        return 0;
    }
    char exe[256];
    ssize_t n = readlink("/proc/self/exe", exe, sizeof exe - 1);
    if (n < 0) return 1;
    exe[n] = 0;

    printf("names\n");
    named("at the start", getpid());
    own("at the start");
    prctl(PR_SET_NAME, "a name that is much too long");
    named("after prctl", getpid());
    own("after prctl");
    prctl(PR_SET_NAME, "with ) in it");
    named("a bracket in the name", getpid());
    prctl(PR_SET_NAME, "");
    named("no name at all", getpid());
    prctl(PR_SET_NAME, "maker");

    printf("a child and a thread\n");
    fflush(stdout);
    pid_t child = fork();
    if (child == 0) {
        named("a child has the name of its maker", getpid());
        fflush(stdout);
        _exit(0);
    }
    waitpid(child, NULL, 0);
    fflush(stdout);
    pthread_t t;
    pthread_create(&t, NULL, thread, NULL);
    pthread_join(t, NULL);
    named("the maker afterwards", getpid());

    char dir[] = "/tmp/called-XXXXXX", path[300], script[600];
    if (!mkdtemp(dir)) return 1;
    snprintf(path, sizeof path, "%s/a-link-with-a-long-name", dir);
    if (symlink(exe, path) < 0) return 1;
    run_as("a link: the name of the link counts", path);
    unlink(path);
    run_as("by its own path", exe);
    snprintf(path, sizeof path, "%s/words.sh", dir);
    snprintf(script, sizeof script, "#!%s show\n", exe);
    write_file(path, script, 0755);
    run_as("a script: its own name counts, not that of its program", path);
    unlink(path);
    rmdir(dir);

    /* In a session of its own, so that there is no terminal, whoever runs this. */
    printf("what stat tells\n");
    fflush(stdout);
    child = fork();
    if (child == 0) {
        setsid();
        stats();
        fflush(stdout);
        _exit(0);
    }
    waitpid(child, NULL, 0);
    return 0;
}
