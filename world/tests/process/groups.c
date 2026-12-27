/* Process groups and sessions, waitid, the calls about users, and nice.
 *
 * Needs: setpgid, getpgid, getpgrp, setsid, getsid, waitid, fork, kill,
 * pipe, getresuid, setresuid, setgroups and their kin, getpriority,
 * setpriority.
 */
#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <grp.h>
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/resource.h>
#include <sys/syscall.h>
#include <sys/wait.h>
#include <unistd.h>

static void say(const char *what, long r) {
    if (r < 0) printf("  %s: %s\n", what, strerrorname_np(errno));
    else printf("  %s: %ld\n", what, r);
}

static void is(const char *what, long a, long b) { printf("  %s: %s\n", what, a == b ? "yes" : "no"); }

static int to_child[2], to_parent[2];

static void tell(int fd) {
    if (write(fd, "x", 1) < 0) _exit(9);
}

static void hear(int fd) {
    char c;
    if (read(fd, &c, 1) != 1) _exit(8);
}

/* What waitid tells. The numbers of processes differ from run to run. */
static void ask(const char *what, idtype_t kind, id_t id, pid_t child, int options) {
    siginfo_t info;
    memset(&info, 0x55, sizeof info);
    int r = waitid(kind, id, &info, options);
    if (r < 0) {
        say(what, r);
        return;
    }
    static const char *codes[] = {"nothing", "exited", "killed", "dumped", "trapped", "stopped", "continued"};
    printf("  %s: signal %d, %s, child %s, status %d\n", what, info.si_signo, codes[info.si_code],
           info.si_pid == child ? "right" : info.si_pid == 0 ? "none" : "wrong", info.si_status);
}

int main(void) {
    setbuf(stdout, NULL);
    if (pipe(to_child) < 0 || pipe(to_parent) < 0) return 1;
    /* The program itself may or may not lead a group; work in a child that does not. */
    pid_t first = fork();
    if (first) {
        int status;
        waitpid(first, &status, 0);
        return WEXITSTATUS(status);
    }

    puts("groups");
    pid_t me = getpid(), old = getpgrp(), session = getsid(0);
    is("getpgid of 0 is getpgrp", getpgid(0), old);
    is("getpgid of the own number", getpgid(me), old);
    say("getpgid of nobody", getpgid(999999));
    say("getpgid of -1", getpgid(-1));
    say("getsid of nobody", getsid(999999));
    say("setpgid own group", setpgid(0, 0));
    is("the group is the own number", getpgrp(), me);
    is("the session is the old one", getsid(0), session);
    say("setsid of a leader of a group", setsid());
    say("setpgid to a group that does not exist", setpgid(0, 999999));
    say("setpgid negative", setpgid(0, -5));
    say("setpgid of somebody else", setpgid(getppid(), 0));
    say("setpgid of nobody", setpgid(999999, 0));

    puts("a child gets a group");
    pid_t child = fork();
    if (child == 0) {
        hear(to_child[0]);
        is("the child: own group", getpgrp(), getpid());
        tell(to_parent[1]);
        hear(to_child[0]);
        is("the child: the group of its parent", getpgrp(), getppid());
        tell(to_parent[1]);
        hear(to_child[0]);
        execl("/proc/self/exe", "groups", "sleep", (char *)NULL);
        execl("/bin/sleep", "sleep", "100", (char *)NULL);
        _exit(7);
    }
    say("setpgid of the child", setpgid(child, child));
    is("getpgid of the child", getpgid(child), child);
    tell(to_child[1]);
    hear(to_parent[0]);
    say("setpgid back into the own group", setpgid(child, me));
    tell(to_child[1]);
    hear(to_parent[0]);
    say("kill the group with signal 0", kill(-me, 0));
    say("setpgid once more", setpgid(child, child));
    say("kill the new group", kill(-child, SIGTERM));
    ask("the end of the child", P_PGID, child, child, WEXITED);
    say("the group is gone", kill(-child, 0));

    puts("a session");
    child = fork();
    if (child == 0) {
        pid_t made = setsid();
        is("setsid gives the own number", made, getpid());
        is("the session", getsid(0), getpid());
        is("the group", getpgrp(), getpid());
        say("setsid again", setsid());
        say("setpgid of a leader of a session", setpgid(0, 0));
        tell(to_parent[1]);
        hear(to_child[0]);
        _exit(3);
    }
    hear(to_parent[0]);
    is("getsid of the child", getsid(child), child);
    say("setpgid of a child in another session", setpgid(child, me));
    say("join its group", setpgid(0, child));
    tell(to_child[1]);
    ask("the end of the child", P_PID, child, child, WEXITED);

    puts("waitid");
    child = fork();
    if (child == 0) {
        raise(SIGSTOP);
        hear(to_child[0]);
        _exit(42);
    }
    ask("stopped", P_PID, child, child, WSTOPPED);
    ask("stopped, told already", P_PID, child, child, WSTOPPED | WNOHANG);
    kill(child, SIGCONT);
    ask("continued, only looked at", P_ALL, 0, child, WCONTINUED | WNOWAIT);
    ask("continued", P_ALL, 0, child, WCONTINUED);
    ask("nothing yet", P_ALL, 0, child, WEXITED | WNOHANG);
    tell(to_child[1]);
    ask("ended, only looked at", P_PID, child, child, WEXITED | WNOWAIT);
    ask("ended", P_PGID, 0, child, WEXITED);
    ask("no child", P_ALL, 0, child, WEXITED);
    ask("no options", P_ALL, 0, child, WNOHANG);
    ask("bad options", P_ALL, 0, child, WEXITED | 0x40);
    ask("bad kind", 9, 0, child, WEXITED);
    ask("process 0", P_PID, 0, child, WEXITED);
    child = fork();
    if (child == 0) abort();
    struct rusage usage;
    memset(&usage, 0x55, sizeof usage);
    say("raw waitid with usage", syscall(SYS_waitid, P_PID, child, NULL, WEXITED | WNOWAIT, &usage));
    printf("  usage: %s\n", usage.ru_utime.tv_sec < 60 && usage.ru_stime.tv_sec < 60 ? "right" : "wrong");
    int status;
    is("wait4 finds it still", wait4(child, &status, 0, &usage), child);
    say("its signal", WTERMSIG(status));

    puts("the old fork");
    long made = syscall(SYS_fork);
    if (made == 0) _exit(5);
    waitpid(made, &status, 0);
    say("exit code", WEXITSTATUS(status));

    puts("users");
    uid_t r = 9, e = 9, s = 9;
    say("getresuid", getresuid(&r, &e, &s));
    printf("  %d %d %d\n", r, e, s);
    say("getresgid", getresgid(&r, &e, &s));
    printf("  %d %d %d\n", r, e, s);
    say("setresuid 0", setresuid(0, 0, 0));
    say("setresuid as it is", setresuid(-1, -1, -1));
    say("setresgid 0", setresgid(0, 0, 0));
    say("setuid 0", setuid(0));
    say("setgid 0", setgid(0));
    say("setreuid", setreuid(-1, 0));
    say("setregid", setregid(0, -1));
    say("setuid -1", setuid(-1));
    say("setgroups none", setgroups(0, NULL));
    gid_t groups[2] = {0, 0};
    say("setgroups 0", setgroups(1, groups));
    say("setgroups too many", syscall(SYS_setgroups, 70000, groups));

    puts("nice"); // the bare calls answer 20 less the number, so that nothing is below 0
    say("at the start", syscall(SYS_getpriority, PRIO_PROCESS, 0));
    say("setpriority 5", setpriority(PRIO_PROCESS, 0, 5));
    child = fork();
    if (child == 0) {
        say("the child", syscall(SYS_getpriority, PRIO_PROCESS, getpid()));
        say("nice 100", nice(100));
        hear(to_child[0]);
        _exit(0);
    }
    usleep(30000);
    say("the child, asked from here", syscall(SYS_getpriority, PRIO_PROCESS, child));
    say("the highest of the group", syscall(SYS_getpriority, PRIO_PGRP, 0));
    say("the whole group to -3", setpriority(PRIO_PGRP, 0, -3));
    say("the child has it, too", syscall(SYS_getpriority, PRIO_PROCESS, child));
    say("far too low", setpriority(PRIO_PROCESS, child, -99));
    say("is the lowest", syscall(SYS_getpriority, PRIO_PROCESS, child));
    char stat[400] = "";
    snprintf(stat, sizeof stat, "/proc/%d/stat", child);
    int at = open(stat, O_RDONLY);
    if (read(at, stat, sizeof stat - 1) < 0) say("read", -1);
    close(at);
    long priority = 0, number = 0;
    sscanf(strrchr(stat, ')'), ") %*c %*d %*d %*d %*d %*d %*d %*d %*d %*d %*d %*d %*d %*d %*d %ld %ld", &priority, &number);
    printf("  /proc says %ld and %ld\n", priority, number);
    tell(to_child[1]);
    waitpid(child, &status, 0);
    say("of nobody", getpriority(PRIO_PROCESS, 999999));
    say("set of nobody", setpriority(PRIO_PROCESS, 999999, 1));
    say("a group of nobody", getpriority(PRIO_PGRP, 999999));
    say("a bad kind", getpriority(7, 0));
    return 0;
}
