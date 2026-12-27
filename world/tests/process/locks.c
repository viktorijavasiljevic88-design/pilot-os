/* Locks on files: flock, record locks of a process (F_SETLK) and of an open
 * file (F_OFD_SETLK). Who may have what at the same time, what waits, and
 * what a close does.
 *
 * Needs: flock, fcntl, fork, dup, pipe, wait, alarm with a handler.
 */
#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/file.h>
#include <sys/wait.h>
#include <unistd.h>

static void say(const char *what, long r) {
    if (r < 0) printf("  %s: %s\n", what, strerrorname_np(errno));
    else printf("  %s: %ld\n", what, r);
}

static int part(int fd, int how, int kind, long from, long len) {
    struct flock f = {.l_type = kind, .l_whence = SEEK_SET, .l_start = from, .l_len = len};
    return fcntl(fd, how, &f);
}

/* Who stands in the way of a lock for writing or reading on these bytes? */
static void ask(const char *what, int fd, int how, int kind, long from, long len, pid_t parent) {
    struct flock f = {.l_type = kind, .l_whence = SEEK_SET, .l_start = from, .l_len = len};
    if (fcntl(fd, how, &f) < 0) {
        say(what, -1);
        return;
    }
    if (f.l_type == F_UNLCK) printf("  %s: free\n", what);
    else
        printf("  %s: %s from %ld len %ld, held by %s\n", what, f.l_type == F_WRLCK ? "write" : "read", (long)f.l_start,
               (long)f.l_len, f.l_pid == parent ? "the parent" : f.l_pid == -1 ? "an open file" : "another");
}

static void run(void (*child)(void)) {
    fflush(stdout);
    pid_t pid = fork();
    if (pid == 0) {
        child();
        fflush(stdout);
        _exit(0);
    }
    int status;
    waitpid(pid, &status, 0);
    if (status) printf("  the child ended with %x\n", status);
}

static int fd, other;
static pid_t parent;

static void whole_in_child(void) {
    int own = open("/tmp/locks", O_RDWR);
    say("child, same open file, alone", flock(fd, LOCK_EX | LOCK_NB));
    say("child, own open file, alone", flock(own, LOCK_EX | LOCK_NB));
    say("child, own open file, shared", flock(own, LOCK_SH | LOCK_NB));
}

static void parts_in_child(void) {
    int own = open("/tmp/locks", O_RDWR);
    ask("bytes 0-9 for writing", own, F_GETLK, F_WRLCK, 0, 10, parent);
    ask("bytes 0-9 for reading", own, F_GETLK, F_RDLCK, 0, 10, parent);
    ask("bytes 10-19 for reading", own, F_GETLK, F_RDLCK, 10, 10, parent);
    ask("bytes 10-19 for writing", own, F_GETLK, F_WRLCK, 10, 10, parent);
    ask("everything for writing", own, F_GETLK, F_WRLCK, 0, 0, parent);
    ask("bytes from 100", own, F_GETLK, F_WRLCK, 100, 0, parent);
    say("take 0-9", part(own, F_SETLK, F_WRLCK, 0, 10));
    say("take 10-19 for reading", part(own, F_SETLK, F_RDLCK, 10, 10));
    say("take 10-19 for writing", part(own, F_SETLK, F_WRLCK, 10, 10));
    say("take 50-59", part(own, F_SETLK, F_WRLCK, 50, 10));
}

static void see_all(void) {
    int own = open("/tmp/locks", O_RDWR);
    for (long at = 0; at < 60; at += 5) {
        char name[32];
        snprintf(name, sizeof name, "byte %ld", at);
        ask(name, own, F_GETLK, F_WRLCK, at, 1, parent);
    }
}

static void rang(int signal) { (void)signal; }

int main(void) {
    setbuf(stdout, NULL);
    parent = getpid();
    fd = open("/tmp/locks", O_CREAT | O_RDWR, 0644);
    other = open("/tmp/locks", O_RDWR);

    puts("flock");
    say("shared", flock(fd, LOCK_SH));
    say("shared, second open file", flock(other, LOCK_SH | LOCK_NB));
    say("alone while two share", flock(fd, LOCK_EX | LOCK_NB));
    say("the second one can be alone now", flock(other, LOCK_EX | LOCK_NB));
    say("the first one again", flock(fd, LOCK_SH | LOCK_NB));
    say("let go", flock(other, LOCK_UN));
    say("the first one alone", flock(fd, LOCK_EX | LOCK_NB));
    say("again", flock(fd, LOCK_EX | LOCK_NB));
    run(whole_in_child);
    int copy = dup(fd);
    close(fd);
    say("held by the copy", flock(other, LOCK_SH | LOCK_NB));
    close(copy);
    say("free after the last close", flock(other, LOCK_SH | LOCK_NB));
    say("let go what is not held", flock(other, LOCK_UN) + flock(other, LOCK_UN));
    say("no such lock", flock(other, 3));
    say("nothing", flock(other, 0));
    say("bad number", flock(99, LOCK_SH));

    puts("flock waits");
    fd = open("/tmp/locks", O_RDWR);
    int go[2];
    if (pipe(go) < 0) return 1;
    flock(fd, LOCK_EX);
    pid_t pid = fork();
    if (pid == 0) {
        int own = open("/tmp/locks", O_RDWR);
        close(go[0]);
        if (write(go[1], "w", 1) < 0) _exit(1);
        int r = flock(own, LOCK_EX);
        if (write(go[1], r == 0 ? "g" : "x", 1) < 0) _exit(1);
        _exit(0);
    }
    char got[2] = "";
    if (read(go[0], got, 1) != 1) return 1;
    usleep(50000);
    fcntl(go[0], F_SETFL, O_NONBLOCK);
    say("the child has it already", read(go[0], got, 1));
    fcntl(go[0], F_SETFL, 0);
    flock(fd, LOCK_UN);
    if (read(go[0], got, 1) != 1) return 1;
    printf("  after letting go: %s\n", got);
    waitpid(pid, NULL, 0);

    puts("a signal ends the waiting");
    struct sigaction quick = {.sa_handler = rang};
    sigaction(SIGALRM, &quick, NULL);
    pid = fork();
    if (pid == 0) {
        flock(fd, LOCK_EX);
        if (write(go[1], "h", 1) < 0) _exit(1);
        pause();
        _exit(0);
    }
    if (read(go[0], got, 1) != 1) return 1;
    alarm(1);
    say("flock with an alarm", flock(other, LOCK_EX));
    kill(pid, SIGKILL);
    waitpid(pid, NULL, 0);
    say("the lock belongs to the open file, which lives on", flock(other, LOCK_EX | LOCK_NB));
    say("this process holds it too", flock(fd, LOCK_UN));
    say("free", flock(other, LOCK_EX | LOCK_NB));
    flock(other, LOCK_UN);

    puts("parts of a file");
    say("write 0-9", part(fd, F_SETLK, F_WRLCK, 0, 10));
    say("read 10-19", part(fd, F_SETLK, F_RDLCK, 10, 10));
    say("write from 100 to the end", part(fd, F_SETLK, F_WRLCK, 100, 0));
    ask("own locks do not hinder", fd, F_GETLK, F_WRLCK, 0, 0, parent);
    run(parts_in_child);
    say("write 0-49", part(fd, F_SETLK, F_WRLCK, 0, 50));
    say("let go 20-24", part(fd, F_SETLK, F_UNLCK, 20, 5));
    say("read 30-34", part(fd, F_SETLK, F_RDLCK, 30, 5));
    run(see_all);
    say("write 20-24 joins", part(fd, F_SETLK, F_WRLCK, 20, 5));
    run(see_all);
    int brief = open("/tmp/locks", O_RDONLY);
    close(brief);
    puts("  after closing another number of the file:");
    run(see_all);

    puts("errors");
    int reads = open("/tmp/locks", O_RDONLY), writes = open("/tmp/locks", O_WRONLY);
    say("write lock, opened for reading", part(reads, F_SETLK, F_WRLCK, 0, 1));
    say("read lock, opened for writing", part(writes, F_SETLK, F_RDLCK, 0, 1));
    say("no such kind", part(fd, F_SETLK, 7, 0, 1));
    say("before the start", part(fd, F_SETLK, F_WRLCK, -5, 1));
    say("ends before the start", part(fd, F_SETLK, F_WRLCK, 5, -10));
    say("a negative length", part(fd, F_SETLK, F_WRLCK, 10, -5));
    run(see_all);
    say("too far", part(fd, F_SETLK, F_WRLCK, 0x7FFFFFFFFFFFFFFF, 2));
    say("ask with F_UNLCK", part(fd, F_GETLK, F_UNLCK, 0, 1));
    struct flock f = {.l_type = F_WRLCK, .l_whence = SEEK_END, .l_start = 0, .l_len = 0};
    if (ftruncate(fd, 40) < 0) return 1;
    say("from the end", fcntl(fd, F_SETLK, &f));
    run(see_all);
    say("let go of everything", part(fd, F_SETLK, F_UNLCK, 0, 0));

    puts("locks of an open file");
    say("take 0-9", part(fd, F_OFD_SETLK, F_WRLCK, 0, 10));
    say("the other open file", part(other, F_OFD_SETLK, F_WRLCK, 5, 10));
    say("the other open file, a process lock", part(other, F_SETLK, F_WRLCK, 5, 10));
    ask("who has it", other, F_OFD_GETLK, F_WRLCK, 0, 0, parent);
    f = (struct flock){.l_type = F_WRLCK, .l_pid = 1};
    say("with a process number", fcntl(fd, F_OFD_SETLK, &f));
    close(fd);
    say("free after the close", part(other, F_OFD_SETLK, F_WRLCK, 5, 10));
    say("let go", part(other, F_OFD_SETLK, F_UNLCK, 0, 0));

    puts("waiting for a part, and for each other");
    int back[2];
    if (pipe(back) < 0) return 1;
    part(other, F_SETLKW, F_WRLCK, 0, 1);
    pid = fork();
    if (pid == 0) {
        int own = open("/tmp/locks", O_RDWR);
        part(own, F_SETLKW, F_WRLCK, 1, 1);
        if (write(go[1], "r", 1) < 0) _exit(1);
        int r = part(own, F_SETLKW, F_WRLCK, 0, 1); /* waits for the parent */
        if (write(go[1], r == 0 ? "g" : "x", 1) < 0) _exit(1);
        if (read(back[0], got, 1) != 1) _exit(1);
        _exit(0);
    }
    if (read(go[0], got, 1) != 1) return 1;
    usleep(100000);
    say("both would wait for ever", part(other, F_SETLKW, F_WRLCK, 1, 1));
    say("let go", part(other, F_SETLK, F_UNLCK, 0, 1));
    if (read(go[0], got, 1) != 1) return 1;
    printf("  the child: %s\n", got);
    say("the child has both", part(other, F_SETLK, F_WRLCK, 0, 2));
    if (write(back[1], "e", 1) < 0) return 1;
    say("free when the child ends", part(other, F_SETLKW, F_WRLCK, 0, 2));
    waitpid(pid, NULL, 0);
    unlink("/tmp/locks");
    return 0;
}
