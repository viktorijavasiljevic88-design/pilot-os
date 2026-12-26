/* A child that is killed, stopped and let go on; children that end by
 * themselves; a child whose parent ends first.
 *
 * Needs: kill, wait4 with WUNTRACED and WCONTINUED, SIGCHLD with its details,
 * SIGKILL for a process that blocks everything, SIGSTOP and SIGCONT, and the
 * handing on of a child to process 1.
 */
#define _GNU_SOURCE
#include <errno.h>
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/wait.h>
#include <unistd.h>

static volatile sig_atomic_t chld_count, chld_pid, chld_code, chld_status;

static void on_chld(int s, siginfo_t *i, void *u) {
    (void)s; (void)u;
    chld_count++;
    chld_pid = i->si_pid;
    chld_code = i->si_code;
    chld_status = i->si_status;
}

static void nap(int ms) { usleep(ms * 1000); }

int main(void) {
    int st;
    /* 1. Killed by SIGTERM while it waits. */
    pid_t p = fork();
    if (p == 0) { for (;;) pause(); }
    nap(100);
    kill(p, SIGTERM);
    waitpid(p, &st, 0);
    printf("term: signaled %d, signal %d\n", WIFSIGNALED(st), WTERMSIG(st));

    /* 2. It blocks every signal and ignores SIGTERM: only SIGKILL ends it. */
    p = fork();
    if (p == 0) {
        sigset_t all; sigfillset(&all); sigprocmask(SIG_BLOCK, &all, 0);
        signal(SIGTERM, SIG_IGN);
        for (;;) pause();
    }
    nap(100);
    kill(p, SIGTERM);
    nap(100);
    printf("ignored: still there %d\n", waitpid(p, &st, WNOHANG) == 0);
    kill(p, SIGKILL);
    waitpid(p, &st, 0);
    printf("kill: signaled %d, signal %d\n", WIFSIGNALED(st), WTERMSIG(st));

    /* 3. Stopped and let go on. */
    p = fork();
    if (p == 0) { for (;;) nap(10); }
    nap(50);
    kill(p, SIGSTOP);
    pid_t got = waitpid(p, &st, WUNTRACED);
    printf("stop: %d, stopped %d, signal %d\n", got == p, WIFSTOPPED(st), WSTOPSIG(st));
    printf("stop: told once %d\n", waitpid(p, &st, WUNTRACED | WNOHANG) == 0);
    kill(p, SIGCONT);
    got = waitpid(p, &st, WCONTINUED);
    printf("cont: %d, continued %d\n", got == p, WIFCONTINUED(st));
    kill(p, SIGTERM);
    waitpid(p, &st, 0);
    printf("cont: then signaled %d, signal %d\n", WIFSIGNALED(st), WTERMSIG(st));

    /* 4. SIGCHLD tells who ended and how. */
    struct sigaction sa;
    memset(&sa, 0, sizeof sa);
    sa.sa_sigaction = on_chld;
    sa.sa_flags = SA_SIGINFO | SA_RESTART;
    sigaction(SIGCHLD, &sa, 0);
    p = fork();
    if (p == 0) _exit(7);
    while (!chld_count) nap(10);
    printf("chld: handler ran %d, right child %d, code %d (CLD_EXITED %d), status %d\n",
           (int)chld_count, chld_pid == p, (int)chld_code, CLD_EXITED, (int)chld_status);
    waitpid(p, &st, 0);
    printf("chld: exited %d, code %d\n", WIFEXITED(st), WEXITSTATUS(st));
    signal(SIGCHLD, SIG_DFL);

    /* 5. A child that nobody waits for: with SIGCHLD ignored it leaves nothing behind. */
    signal(SIGCHLD, SIG_IGN);
    p = fork();
    if (p == 0) _exit(0);
    nap(100);
    got = waitpid(p, &st, 0);
    printf("nowait: %d %s\n", (int)got, strerror(errno));
    signal(SIGCHLD, SIG_DFL);

    /* 6. A grandchild whose parent ends: process 1 becomes its parent. */
    int fd[2];
    if (pipe(fd)) return 1;
    p = fork();
    if (p == 0) {
        if (fork() == 0) {
            close(fd[0]);
            while (getppid() != 1) nap(10);
            int one = getppid();
            write(fd[1], &one, sizeof one);
            _exit(0);
        }
        _exit(0);
    }
    close(fd[1]);
    waitpid(p, &st, 0);
    int parent = 0;
    read(fd[0], &parent, sizeof parent);
    printf("orphan: its parent is %d\n", parent);

    /* 7. kill with signal 0 only asks; a process that is gone is not found. */
    printf("ask: myself %d, gone %d %s\n", kill(getpid(), 0), kill(p, 0), strerror(errno));
    return 0;
}
