/* The calls that make, move and remove names, with the number of a folder and
 * without; rights, owners and attributes.
 *
 * Needs: mkdirat, openat, creat, symlinkat, linkat, renameat, renameat2,
 * unlinkat, mknodat, fchmodat, chown, lchown, fchownat, fchown, fchdir, truncate,
 * faccessat, fstatfs, syncfs, getxattr, listxattr and their kin.
 */
#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <sys/statfs.h>
#include <sys/syscall.h>
#include <sys/sysmacros.h>
#include <sys/xattr.h>
#include <unistd.h>

static void say(const char *what, long r) {
    if (r < 0) printf("  %s: %s\n", what, strerrorname_np(errno));
    else printf("  %s: %ld\n", what, r);
}

static void show(int dir, const char *path) {
    struct stat s;
    if (fstatat(dir, path, &s, AT_SYMLINK_NOFOLLOW) < 0) {
        printf("  %s: %s\n", path, strerrorname_np(errno));
        return;
    }
    char to[64] = "";
    if (S_ISLNK(s.st_mode)) {
        ssize_t n = readlinkat(dir, path, to, sizeof to - 1);
        to[n > 0 ? n : 0] = 0;
    }
    printf("  %s: %o links %ld owner %d:%d size %ld%s%s\n", path, s.st_mode, (long)s.st_nlink, s.st_uid, s.st_gid,
           S_ISDIR(s.st_mode) ? 0 : (long)s.st_size, *to ? " -> " : "", to);
}

static void write_to(int dir, const char *path, const char *text) {
    int fd = openat(dir, path, O_CREAT | O_WRONLY | O_TRUNC, 0644);
    if (write(fd, text, strlen(text)) < 0) say("write", -1);
    close(fd);
}

int main(void) {
    setbuf(stdout, NULL);
    umask(022);
    if (chdir("/tmp") < 0) return 1;
    say("mkdir", mkdir("names", 0755));
    int top = open("names", O_RDONLY | O_DIRECTORY);
    int path_only = open("names", O_PATH | O_DIRECTORY);

    puts("making");
    say("mkdirat", mkdirat(top, "a", 0777));
    say("mkdirat O_PATH", mkdirat(path_only, "b", 02755));
    say("mkdirat again", mkdirat(top, "a", 0777));
    say("mkdirat in nothing", mkdirat(top, "x/y", 0777));
    say("mkdirat bad number", mkdirat(99, "c", 0777));
    say("mkdirat absolute, bad number", mkdirat(99, "/tmp/names/c", 0700));
    write_to(top, "a/file", "some text\n");
    int file = openat(top, "a/file", O_RDWR);
    say("mkdirat below a file", mkdirat(file, "d", 0777));
    say("symlinkat", symlinkat("file", top, "a/link"));
    say("symlinkat again", symlinkat("file", top, "a/link"));
    say("symlinkat to nothing", symlinkat("nothing", top, "a/dangling"));
    say("symlinkat empty", symlinkat("", top, "a/empty"));
    int made = creat("names/a/created", 0666);
    say("creat", made >= 0 ? 0 : -1);
    say("creat writes", write(made, "xyz", 3));
    close(made);
    show(top, "a");
    show(top, "b");
    show(top, "c");
    show(top, "a/file");
    show(top, "a/link");
    show(top, "a/created");

    puts("links");
    say("linkat", linkat(top, "a/file", path_only, "b/second", 0));
    say("linkat again", linkat(top, "a/file", path_only, "b/second", 0));
    say("linkat of a link", linkat(top, "a/link", top, "b/link", 0));
    say("linkat through a link", linkat(top, "a/link", top, "b/third", AT_SYMLINK_FOLLOW));
    say("linkat by number", linkat(file, "", top, "b/fourth", AT_EMPTY_PATH));
    say("linkat through /proc", linkat(AT_FDCWD, "/proc/self/fd/5", top, "b/fifth", AT_SYMLINK_FOLLOW));
    say("linkat folder", linkat(top, "a", top, "b/folder", 0));
    say("linkat bad flag", linkat(top, "a/file", top, "b/x", 0x100));
    say("linkat missing", linkat(top, "a/none", top, "b/x", 0));
    show(top, "a/file");
    show(top, "b/link");
    show(top, "b/fourth");

    puts("renaming");
    say("renameat", renameat(top, "b/third", top, "a/moved"));
    say("renameat missing", renameat(top, "b/third", top, "a/moved"));
    say("renameat2 no replace", renameat2(top, "a/moved", top, "b/moved", RENAME_NOREPLACE));
    say("renameat2 no replace, taken", renameat2(top, "a/created", top, "b/moved", RENAME_NOREPLACE));
    say("renameat2 no replace, dot", renameat2(top, "a/created", top, "b/.", RENAME_NOREPLACE));
    say("renameat2 bad flag", renameat2(top, "a/created", top, "b/moved", 64));
    say("renameat over a file", renameat(top, "a/created", top, "b/moved"));
    say("renameat folder over file", renameat(top, "c", top, "b/moved"));
    say("renameat file over folder", renameat(top, "b/moved", top, "c"));
    say("renameat into itself", renameat(top, "a", top, "a/in"));
    say("renameat over a full folder", renameat(top, "c", top, "a"));
    say("renameat folder", renameat(top, "c", top, "b/c"));
    say("rename same file", renameat(top, "a/file", top, "b/second"));
    show(top, "b/moved");
    show(top, "b/c");
    show(top, "a/file");

    puts("nodes");
    say("mknodat file", mknodat(top, "node", S_IFREG | 0666, 0));
    say("mknodat plain", mknodat(top, "plain", 0600, 0));
    say("mknodat again", mknodat(top, "plain", 0600, 0));
    say("mknodat socket", mknodat(top, "socket", S_IFSOCK | 0755, 0));
    say("mknodat folder", mknodat(top, "folder", S_IFDIR | 0755, 0));
    say("mknodat strange", mknodat(top, "strange", 0150000 | 0755, 0));
    show(top, "node");
    show(top, "plain");
    show(top, "socket");

    puts("rights and owners");
    say("fchmodat", fchmodat(top, "a/link", 06775, 0));
    show(top, "a/file");
    say("fchownat", fchownat(top, "a/file", 12, 34, 0));
    show(top, "a/file");
    say("fchownat keeps", fchownat(top, "a/file", -1, 35, 0));
    show(top, "a/file");
    say("fchownat link", fchownat(top, "a/link", 1, 2, AT_SYMLINK_NOFOLLOW));
    show(top, "a/link");
    say("fchownat number", fchownat(file, "", 0, 0, AT_EMPTY_PATH));
    show(top, "a/file");
    say("fchownat empty", fchownat(file, "", 0, 0, 0));
    say("fchownat bad flag", fchownat(top, "a/file", 0, 0, 1));
    say("chown", chown("names/a/link", 5, 6));
    show(top, "a/file");
    say("lchown", lchown("names/a/link", 7, 8));
    show(top, "a/link");
    say("chown missing", chown("names/none", 0, 0));
    say("chmod sgid", fchmodat(top, "a/file", 02664, 0));
    say("fchown", fchown(file, 9, 9));
    show(top, "a/file");
    say("chown folder", chown("names/b", 3, 4));
    say("chmod folder", chmod("names/b", 06775));
    say("chown folder again", chown("names/b", 3, 44));
    show(top, "b");
    say("mkdirat below sgid", mkdirat(top, "b/inside", 0755));
    show(top, "b/inside");
    write_to(top, "b/inside/leaf", "x");
    show(top, "b/inside/leaf");

    puts("looking and lengths");
    say("faccessat", syscall(SYS_faccessat, top, "a/file", R_OK | W_OK));
    say("faccessat run", syscall(SYS_faccessat, top, "a/created", X_OK));
    say("faccessat plain, run", syscall(SYS_faccessat, top, "plain", X_OK));
    say("truncate", truncate("names/a/file", 4));
    show(top, "a/file");
    say("truncate longer", truncate("names/a/link", 5000));
    show(top, "a/file");
    say("truncate folder", truncate("names/a", 0));
    say("truncate missing", truncate("names/none", 0));
    say("truncate negative", truncate("names/a/file", -1));
    struct statfs room;
    say("fstatfs", fstatfs(file, &room));
    printf("  room: %s\n", room.f_bsize > 0 && room.f_blocks >= room.f_bfree && room.f_namelen == 255 ? "right" : "wrong");
    say("fstatfs bad number", fstatfs(99, &room));
    say("syncfs", syncfs(file));

    puts("attributes");
    char value[64];
    say("listxattr", listxattr("names/a/file", value, sizeof value));
    say("llistxattr", llistxattr("names/a/link", value, sizeof value));
    say("flistxattr", flistxattr(file, value, sizeof value));
    say("getxattr", getxattr("names/a/file", "user.note", value, sizeof value));
    say("lgetxattr", lgetxattr("names/a/link", "security.capability", value, sizeof value));
    say("fgetxattr", fgetxattr(file, "user.note", value, sizeof value));
    say("getxattr strange", getxattr("names/a/file", "strange", value, sizeof value));
    say("getxattr missing", getxattr("names/none", "user.note", value, sizeof value));
    say("listxattr missing", listxattr("names/none", value, sizeof value));

    puts("standing in a folder");
    int sub = openat(top, "b/inside", O_PATH | O_DIRECTORY);
    say("fchdir", fchdir(sub));
    show(AT_FDCWD, "leaf");
    say("fchdir file", fchdir(file));
    say("fchdir bad number", fchdir(99));
    if (chdir("/tmp") < 0) return 1;

    puts("removing");
    say("unlinkat", unlinkat(top, "b/inside/leaf", 0));
    say("unlinkat missing", unlinkat(top, "b/inside/leaf", 0));
    say("unlinkat folder", unlinkat(top, "b/inside", 0));
    say("unlinkat removes a file as a folder", unlinkat(top, "a/file", AT_REMOVEDIR));
    say("unlinkat full folder", unlinkat(top, "a", AT_REMOVEDIR));
    say("unlinkat dot", unlinkat(top, "a/.", AT_REMOVEDIR));
    say("unlinkat dot dot", unlinkat(top, "a/..", AT_REMOVEDIR));
    say("unlinkat bad flag", unlinkat(top, "a/file", 1));
    say("unlinkat empty folder", unlinkat(top, "b/inside", AT_REMOVEDIR));
    say("unlinkat with a slash", unlinkat(top, "a/file/", 0));
    show(top, "b/inside");
    say("the open folder is still there", fchdir(sub));
    say("mkdir in it", mkdir("new", 0755));
    if (chdir("/tmp") < 0) return 1;
    say("rm", system("rm -r names; ls -d names 2>&1 | grep -c 'No such'"));
    return 0;
}
