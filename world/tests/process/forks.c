/* Two hundred forks in a row, then twenty children by vfork and execve, and
 * twenty by posix_spawn (the C library makes those with clone and the flags
 * VM, VFORK, SIGCHLD).
 *
 * Needs: clone as fork, vfork, execve, wait4, exit_group. The process numbers
 * of the children must all be different: a number is not used again quickly.
 */
#define _GNU_SOURCE
#include <errno.h>
#include <spawn.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/wait.h>
#include <unistd.h>

extern char **environ;

int main(void) {
    static pid_t seen[240];
    int n = 0, right = 0, twice = 0;
    volatile int shared = 5;
    for (int i = 0; i < 200; i++) {
        pid_t p = fork();
        if (p < 0) { printf("fork %d failed: %s\n", i, strerror(errno)); return 1; }
        if (p == 0) { shared = i; _exit(shared & 0x7F); }   /* the child writes its own copy */
        int st = 0;
        if (waitpid(p, &st, 0) == p && WIFEXITED(st) && WEXITSTATUS(st) == (i & 0x7F)) right++;
        seen[n++] = p;
    }
    printf("fork: %d of 200 children gave the right code; the parent still has %d\n", right, shared);

    right = 0;
    for (int i = 0; i < 20; i++) {
        pid_t p = vfork();
        if (p == 0) { execl("/bin/busybox", "true", (char *)0); _exit(99); }
        int st = 0;
        if (p > 0 && waitpid(p, &st, 0) == p && WIFEXITED(st) && WEXITSTATUS(st) == 0) right++;
        seen[n++] = p;
    }
    printf("vfork: %d of 20 children ran /bin/busybox true\n", right);

    right = 0;
    for (int i = 0; i < 20; i++) {
        pid_t p;
        char *argv[] = {"false", 0};
        if (posix_spawn(&p, "/bin/busybox", 0, 0, argv, environ) != 0) continue;
        int st = 0;
        if (waitpid(p, &st, 0) == p && WIFEXITED(st) && WEXITSTATUS(st) == 1) right++;
        seen[n++] = p;
    }
    printf("posix_spawn: %d of 20 children ran /bin/busybox false\n", right);

    for (int i = 0; i < n; i++)
        for (int j = 0; j < i; j++) twice += seen[i] == seen[j];
    printf("numbers: %d children, %d numbers used twice\n", n, twice);
    int none = (int)waitpid(-1, 0, 0);   /* no child is left */
    printf("wait: %d %s\n", none, strerror(errno));
    return 0;
}
