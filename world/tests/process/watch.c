/* Watching files (inotify): what a program is told when files are opened,
 * read, written, made, moved and removed. Every piece of news is printed by
 * name, so its order is compared with Linux, too.
 *
 * Needs: inotify, poll, epoll, fork, wait, alarm, sendfile, mmap, and a shell
 * with cp and rm.
 */
#define _GNU_SOURCE
#include <dirent.h>
#include <errno.h>
#include <fcntl.h>
#include <poll.h>
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/epoll.h>
#include <sys/inotify.h>
#include <sys/ioctl.h>
#include <sys/mman.h>
#include <sys/sendfile.h>
#include <sys/stat.h>
#include <sys/syscall.h>
#include <sys/wait.h>
#include <time.h>
#include <unistd.h>

static void check(const char *what, int ok) {
    printf("%s: %s\n", what, ok ? "yes" : "NO");
    fflush(stdout);
}

static void failed_with(const char *what, long result) {
    int e = errno;
    printf("%s: %s\n", what, result >= 0 ? "went well" : strerrorname_np(e));
    fflush(stdout);
}

static const char *NAMES[] = {"ACCESS", "MODIFY", "ATTRIB", "CLOSE_WRITE", "CLOSE_NOWRITE", "OPEN", "MOVED_FROM", "MOVED_TO",
                              "CREATE", "DELETE", "DELETE_SELF", "MOVE_SELF", "?", "UNMOUNT", "Q_OVERFLOW", "IGNORED"};

static int fd, wd_dir, wd_other;
static unsigned last_cookie;

// Reads all news that wait and prints one line for each.
static void news(const char *title) {
    char room[8192] __attribute__((aligned(8)));
    printf("-- %s\n", title);
    for (;;) {
        ssize_t n = read(fd, room, sizeof room);
        if (n <= 0) {
            if (n < 0 && errno != EAGAIN) printf("   read: %s\n", strerrorname_np(errno));
            break;
        }
        for (char *at = room; at < room + n;) {
            struct inotify_event *e = (void *)at;
            const char *where = e->wd == wd_dir ? "d" : e->wd == wd_other ? "other" : e->wd == -1 ? "none" : "file";
            printf("   %s", where);
            for (int bit = 0; bit < 16; bit++)
                if (e->mask & 1u << bit) printf(" %s", NAMES[bit]);
            if (e->mask & IN_ISDIR) printf(" folder");
            if (e->len) printf(" \"%s\" (%u)", e->name, e->len);
            if (e->cookie) {
                printf(e->cookie == last_cookie ? " the same move" : " a move");
                last_cookie = e->cookie;
            }
            printf("\n");
            at += sizeof *e + e->len;
        }
    }
    fflush(stdout);
}

static int touch(const char *path, int flags, const char *text) {
    int f = open(path, flags, 0644);
    if (f >= 0 && text) (void)!write(f, text, strlen(text));
    return f;
}

int main(int argc, char **argv) {
    (void)argv;
    if (argc > 1) return 7; /* the copy of this program that is started below */
    struct stat st;
    char text[64];
    umask(022);
    (void)!system("rm -rf /tmp/watch");
    mkdir("/tmp/watch", 0755);
    (void)!chdir("/tmp/watch");
    mkdir("d", 0755);
    mkdir("other", 0755);
    close(touch("d/old", O_CREAT | O_WRONLY, "old text\n"));

    // What is refused.
    failed_with("a flag that does not exist", inotify_init1(1));
    fd = inotify_init1(IN_NONBLOCK | IN_CLOEXEC);
    check("a watcher", fd >= 0);
    check("it is closed by execve", fcntl(fd, F_GETFD) == FD_CLOEXEC);
    check("it does not wait", fcntl(fd, F_GETFL) == O_NONBLOCK);
    failed_with("no mask", inotify_add_watch(fd, "d", 0));
    failed_with("no such path", inotify_add_watch(fd, "nothing", IN_ALL_EVENTS));
    failed_with("only a folder", inotify_add_watch(fd, "d/old", IN_ALL_EVENTS | IN_ONLYDIR));
    failed_with("add and create", inotify_add_watch(fd, "d", IN_ALL_EVENTS | IN_MASK_ADD | IN_MASK_CREATE));
    failed_with("no watcher", inotify_add_watch(1, "d", IN_ALL_EVENTS));
    failed_with("no file number", inotify_add_watch(77, "d", IN_ALL_EVENTS));
    failed_with("no such watch", inotify_rm_watch(fd, 5));
    failed_with("a write", write(fd, "x", 1));
    failed_with("nothing to read", read(fd, text, sizeof text));
    snprintf(text, sizeof text, "/proc/self/fd/%d", fd);
    char shown[64] = {0};
    (void)!readlink(text, shown, sizeof shown - 1);
    printf("it is %s\n", shown);

    wd_dir = inotify_add_watch(fd, "d", IN_ALL_EVENTS);
    wd_other = inotify_add_watch(fd, "other", IN_ALL_EVENTS);
    check("numbers from 1 on", wd_dir == 1 && wd_other == 2);
    check("the same folder has the same number", inotify_add_watch(fd, "../watch/d/", IN_ALL_EVENTS) == wd_dir);
    failed_with("only a new one", inotify_add_watch(fd, "d", IN_ALL_EVENTS | IN_MASK_CREATE));

    // A file in the folder.
    int f = touch("d/new", O_CREAT | O_RDWR | O_TRUNC, "hello");
    news("made and written");
    (void)!write(f, "a", 1);
    (void)!write(f, "b", 1);
    (void)!pwrite(f, "c", 1, 0);
    news("three writes are told once");
    (void)!pread(f, text, 3, 0);
    (void)!lseek(f, 0, SEEK_END);
    (void)!read(f, text, 3);
    news("read, and once more at the end");
    (void)!ftruncate(f, 2);
    fchmod(f, 0600);
    (void)!fchown(f, 1, -1);
    (void)!fchown(f, -1, -1);
    close(f);
    news("cut, rights, owner, closed");
    close(open("d/new", O_RDONLY));
    close(open("d/new", O_WRONLY | O_TRUNC));
    close(open("d/new", O_PATH));
    news("opened to read, to empty it, and only its name");
    (void)!truncate("d/new", 100);
    chmod("d/new", 0644);
    struct timespec both[2] = {{1, 0}, {1, 0}}, first[2] = {{1, 0}, {0, UTIME_OMIT}}, second[2] = {{0, UTIME_OMIT}, {1, 0}},
                    none[2] = {{0, UTIME_OMIT}, {0, UTIME_OMIT}};
    utimensat(AT_FDCWD, "d/new", both, 0);
    news("truncate, chmod, both times");
    utimensat(AT_FDCWD, "d/new", first, 0);
    utimensat(AT_FDCWD, "d/new", second, 0);
    utimensat(AT_FDCWD, "d/new", none, 0);
    news("one time, the other time, none");
    stat("d/new", &st);
    access("d/new", R_OK);
    failed_with("stat of a file that is not there", stat("d/nothing", &st));
    news("looking tells nothing");

    // Names.
    (void)!link("d/new", "d/second");
    (void)!symlink("new", "d/link");
    (void)!readlink("d/link", text, sizeof text);
    mknod("d/sock", S_IFSOCK | 0600, 0);
    mkdir("d/folder", 0755);
    news("one more name, a link, a socket, a folder");
    rename("d/link", "d/a-much-longer-name");
    rename("d/folder", "other/folder");
    rename("d/second", "other/second");
    rename("other/second", "d/old");
    news("moved");
    unlink("d/a-much-longer-name");
    unlink("d/sock");
    rmdir("other/folder");
    unlink("d/old");
    news("removed");

    // The folder itself.
    DIR *dir = opendir("d");
    while (readdir(dir)) {}
    closedir(dir);
    chmod("d", 0700);
    news("the folder read, and its rights");

    // A file that is watched itself, together with its folder.
    int wd_file = inotify_add_watch(fd, "d/new", IN_ALL_EVENTS);
    check("a third watch", wd_file == 3);
    f = touch("d/new", O_WRONLY | O_APPEND, "more");
    news("told twice: to the folder, and to the file");
    (void)!link("d/new", "d/third");
    rename("d/new", "d/fourth");
    news("one more name, and moved");
    unlink("d/third");
    unlink("d/fourth");
    (void)!write(f, "still", 5);
    news("its last name is gone, but it is open");
    close(f);
    news("closed: now it is gone");
    failed_with("its watch is gone, too", inotify_rm_watch(fd, wd_file));

    // What takes a file away by putting another one in its place.
    close(touch("d/x", O_CREAT | O_WRONLY, "x"));
    close(touch("d/y", O_CREAT | O_WRONLY, "y"));
    inotify_add_watch(fd, "d/x", IN_ALL_EVENTS);
    inotify_add_watch(fd, "d/y", IN_ALL_EVENTS);
    news("two files");
    rename("d/x", "d/y");
    news("one in the place of the other");
    unlink("d/y");
    news("and removed");

    // Changing a watch, and ending it.
    check("the same number", inotify_add_watch(fd, "d", IN_CREATE) == wd_dir);
    close(touch("d/a", O_CREAT | O_WRONLY, "a"));
    unlink("d/a");
    check("the same number", inotify_add_watch(fd, "d", IN_DELETE | IN_MASK_ADD) == wd_dir);
    close(touch("d/a", O_CREAT | O_WRONLY, "a"));
    unlink("d/a");
    news("only names that are made; then also those that are removed");
    failed_with("end the watch", inotify_rm_watch(fd, wd_dir));
    failed_with("once more", inotify_rm_watch(fd, wd_dir));
    close(touch("d/a", O_CREAT | O_WRONLY, "a"));
    news("ended");
    wd_dir = inotify_add_watch(fd, "d", IN_MODIFY | IN_ONESHOT);
    check("a new number", wd_dir > wd_other + 3);
    close(touch("d/a", O_WRONLY, "a"));
    close(touch("d/a", O_WRONLY, "b"));
    news("told once only");
    wd_dir = inotify_add_watch(fd, "d", IN_ALL_EVENTS | IN_EXCL_UNLINK);
    f = touch("d/a", O_RDWR, "text");
    unlink("d/a");
    (void)!write(f, "more", 4);
    close(f);
    news("nothing about a file without a name");
    (void)!symlink("d", "to-d");
    int wd_link = inotify_add_watch(fd, "to-d", IN_ALL_EVENTS | IN_DONT_FOLLOW);
    check("the link itself is watched", wd_link > wd_dir);
    check("through the link it is the folder", inotify_add_watch(fd, "to-d", IN_ALL_EVENTS) == wd_dir);
    unlink("to-d");
    news("the link is removed");

    // sendfile, and memory that is the file.
    close(touch("other/from", O_CREAT | O_WRONLY, "0123456789"));
    int from = open("other/from", O_RDONLY), to = open("d/to", O_CREAT | O_RDWR, 0644);
    news("two open files");
    (void)!sendfile(to, from, NULL, 10);
    news("sendfile");
    char *m = mmap(NULL, 4096, PROT_READ | PROT_WRITE, MAP_SHARED, to, 0);
    m[0] = 'X';
    munmap(m, 4096);
    news("memory that is a file tells nothing");
    close(from);
    close(to);
    news("both closed");

    // How it is read.
    mkdir("d/one", 0755);
    mkdir("d/a-name-of-20-letters", 0755);
    int waiting = 0;
    ioctl(fd, FIONREAD, &waiting);
    printf("%d bytes wait\n", waiting);
    failed_with("too little room", read(fd, text, 31));
    check("one piece, whole", read(fd, text, 63) == 32);
    struct pollfd p = {fd, POLLIN, 0};
    check("poll says there is more", poll(&p, 1, 0) == 1 && p.revents == POLLIN);
    check("the second piece", read(fd, text, 48) == 48);
    check("poll says there is no more", poll(&p, 1, 0) == 0);
    failed_with("nothing left", read(fd, text, sizeof text));

    // Another process makes news while this one waits, with epoll and without.
    int set = epoll_create1(0);
    struct epoll_event asks = {EPOLLIN | EPOLLET, {.fd = fd}}, got;
    epoll_ctl(set, EPOLL_CTL_ADD, fd, &asks);
    for (int round = 0; round < 3; round++) {
        pid_t child = fork();
        if (child == 0) {
            usleep(20000);
            mkdir("d/by-the-child", 0755);
            rmdir("d/by-the-child");
            _exit(0);
        }
        if (round < 2) {
            check("epoll wakes", epoll_wait(set, &got, 1, 5000) == 1 && got.events == EPOLLIN);
        } else {
            fcntl(fd, F_SETFL, 0);
            check("a read that waits wakes", read(fd, text, sizeof text) >= 32);
            fcntl(fd, F_SETFL, O_NONBLOCK);
        }
        waitpid(child, NULL, 0);
        news("from the child");
    }
    check("epoll is quiet", epoll_wait(set, &got, 1, 0) == 0);
    fcntl(fd, F_SETFL, 0);
    pid_t child = fork();
    if (child == 0) {
        struct sigaction act = {.sa_handler = SIG_DFL};
        sigaction(SIGALRM, &act, NULL);
        alarm(1);
        (void)!read(fd, text, sizeof text);
        _exit(1);
    }
    int how;
    waitpid(child, &how, 0);
    check("a signal ends a wait", WIFSIGNALED(how) && WTERMSIG(how) == SIGALRM);
    fcntl(fd, F_SETFL, O_NONBLOCK);

    // A program that is started from the folder.
    news("nothing so far");
    (void)!system("cp /proc/$PPID/exe d/program");
    chmod("d/program", 0755);
    news("copied");
    how = system("d/program and a word");
    check("it ran", WIFEXITED(how) && WEXITSTATUS(how) == 7);
    news("a program was started and has ended");
    close(touch("d/script", O_CREAT | O_WRONLY, "#!/bin/sh\nexit 5\n"));
    chmod("d/script", 0755);
    news("a script");
    how = system("d/script");
    check("it ran, too", WIFEXITED(how) && WEXITSTATUS(how) == 5);
    news("a script was started and has ended");
    unlink("d/script");
    news("the script is gone");

    // Two watchers do not disturb each other.
    int second_fd = inotify_init1(IN_NONBLOCK);
    check("the second counts from 1", inotify_add_watch(second_fd, "d", IN_CREATE) == 1);
    mkdir("d/for-both", 0755);
    check("the second hears it", read(second_fd, text, sizeof text) == 32);
    close(second_fd);
    news("so does the first");

    // Too much news.
    int most = 0;
    FILE *limit = fopen("/proc/sys/fs/inotify/max_queued_events", "r");
    check("the limit is told", limit && fscanf(limit, "%d", &most) == 1 && most == 16384);
    for (int i = 0; i < most / 2 + 10; i++) {
        mkdir("d/full", 0755);
        rmdir("d/full");
    }
    char *room = malloc(1 << 20);
    long count = 0, lost = 0;
    for (ssize_t n; (n = read(fd, room, 1 << 20)) > 0;)
        for (char *at = room; at < room + n;) {
            struct inotify_event *e = (void *)at;
            if (e->mask & IN_Q_OVERFLOW)
                lost += e->wd == -1 && e->len == 0;
            else
                count++;
            at += sizeof *e + e->len;
        }
    printf("%ld pieces, and %ld that says some are lost\n", count, lost);
    mkdir("d/after", 0755);
    news("afterwards it goes on");

    // The folder goes away. The order in which rm finds the names differs, so one by one.
    (void)!system("for n in a-name-of-20-letters after for-both one program to; do rm -r d/$n; done");
    news("rm -r of everything in it");
    int open_dir = open("d", O_RDONLY | O_DIRECTORY);
    rmdir("d");
    news("and the folder itself, while it is open");
    failed_with("what is in it", syscall(SYS_getdents64, open_dir, text, sizeof text));
    close(open_dir);
    news("closed: now it is gone");
    failed_with("its watch is gone", inotify_rm_watch(fd, wd_dir));
    close(fd);
    printf("end\n");
    return 0;
}
