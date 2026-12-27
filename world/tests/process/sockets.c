/* Sockets inside one world: a server and its clients on 127.0.0.1 (contract,
 * 8.7), and Unix sockets with a path and with a name.
 *
 * Needs: socket, bind, listen, accept, accept4, connect, getsockname,
 * getpeername, getsockopt, setsockopt, shutdown, sendto, sendmsg, recvfrom,
 * recvmsg, poll, epoll, fork, threads.
 *
 * Every line says what one call gave: 0 or more, or the name of the error.
 * Port numbers and process numbers differ from run to run, so they are only
 * compared. Only one call stands in a line, because C may work out the
 * arguments of a function in any order.
 */
#define _GNU_SOURCE
#include <arpa/inet.h>
#include <errno.h>
#include <fcntl.h>
#include <netinet/in.h>
#include <poll.h>
#include <pthread.h>
#include <signal.h>
#include <stddef.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/epoll.h>
#include <sys/ioctl.h>
#include <sys/sendfile.h>
#include <sys/socket.h>
#include <sys/stat.h>
#include <sys/uio.h>
#include <sys/un.h>
#include <sys/wait.h>
#include <unistd.h>

typedef struct sockaddr SA;
typedef struct sockaddr_in IN;
typedef struct sockaddr_un UN;

static void say(const char *what, long r) {
    if (r < 0) printf("  %s: %s\n", what, strerrorname_np(errno));
    else printf("  %s: %ld\n", what, r);
}

/* Time for what is on its way inside Linux to arrive. */
static void settle(void) { usleep(20000); }

static void events(const char *what, int fd) {
    struct pollfd p = {fd, POLLIN | POLLOUT | POLLRDHUP, 0};
    settle();
    poll(&p, 1, 0);
    printf("  %s: events%s%s%s%s%s%s\n", what, p.revents & POLLIN ? " in" : "", p.revents & POLLOUT ? " out" : "",
           p.revents & POLLRDHUP ? " rdhup" : "", p.revents & POLLHUP ? " hup" : "",
           p.revents & POLLERR ? " err" : "", p.revents ? "" : " none");
}

static IN at(const char *ip, int port) {
    IN a = {.sin_family = AF_INET, .sin_port = htons(port)};
    inet_pton(AF_INET, ip, &a.sin_addr);
    return a;
}

static int tcp(void) { return socket(AF_INET, SOCK_STREAM | SOCK_CLOEXEC, 0); }
static int to(int fd, const char *ip, int port) { IN a = at(ip, port); return connect(fd, (SA *)&a, sizeof a); }
static int bound(int fd, const char *ip, int port) { IN a = at(ip, port); return bind(fd, (SA *)&a, sizeof a); }

static int port_of(int fd) {
    IN a = {0};
    socklen_t n = sizeof a;
    return getsockname(fd, (SA *)&a, &n) ? -1 : ntohs(a.sin_port);
}

/* Both addresses of a socket. `server`: the port to compare with. */
static void names(const char *what, int fd, int server) {
    for (int other = 0; other < 2; other++) {
        IN a = {0};
        socklen_t n = sizeof a;
        if ((other ? getpeername : getsockname)(fd, (SA *)&a, &n)) { say("  the other one", -1); continue; }
        printf("  %s: %s %s, %s, length %u\n", what, other ? "the other one" : "own address", inet_ntoa(a.sin_addr),
               ntohs(a.sin_port) == server ? "the port of the server" : a.sin_port ? "another port" : "no port", n);
    }
}

static int option(int fd, int what) {
    int v = -1;
    socklen_t n = sizeof v;
    return getsockopt(fd, SOL_SOCKET, what, &v, &n) ? -1 : v;
}
static void error_of(int fd) {
    int e = option(fd, SO_ERROR);
    printf("  SO_ERROR: %s\n", e ? strerrorname_np(e) : "0");
}
static void share(int fd) { int one = 1; setsockopt(fd, SOL_SOCKET, SO_REUSEADDR, &one, sizeof one); }

/* A server on a free port of `ip`; *port gets the port. */
static int server(const char *ip, int *port) {
    int fd = tcp();
    if (bound(fd, ip, 0) || listen(fd, 16)) say("no server", -1);
    *port = port_of(fd);
    return fd;
}

/* Two joined ends: a = who connected, b = who accepted. */
static void joined(int *a, int *b) {
    int port, s = server("127.0.0.1", &port);
    *a = tcp();
    if (to(*a, "127.0.0.1", port)) say("no connection", -1);
    *b = accept(s, 0, 0);
    if (*b < 0) say("not accepted", -1);
    close(s);
}

static void addresses(void) {
    char x[8];
    int a = tcp(), b = tcp(), c = tcp(), d;
    puts("a new socket");
    names("new", a, -1);
    events("new", a);
    say("listens", option(a, SO_ACCEPTCONN));
    say("kind", option(a, SO_TYPE));
    say("family", option(a, SO_DOMAIN));
    say("protocol", option(a, SO_PROTOCOL));
    say("read", recv(a, x, 4, 0));
    say("write", send(a, x, 4, MSG_NOSIGNAL));

    puts("bind");
    say("a free port", bound(a, "127.0.0.1", 0));
    int port = port_of(a);
    say("it got one", port > 1023);
    names("bound", a, port);
    say("once more", bound(a, "127.0.0.1", 0));
    say("the same port", bound(b, "127.0.0.1", port));
    say("the same port on all addresses", bound(b, "0.0.0.0", port));
    say("the same port on 127.0.0.2", bound(b, "127.0.0.2", port));
    say("an address that nobody here has", bound(c, "192.0.2.7", 0));
    UN u = {.sun_family = AF_UNIX, .sun_path = "/tmp/x"};
    IN i = at("127.0.0.1", 0);
    say("a wrong family", bind(c, (SA *)&u, sizeof u));
    say("too short", bind(c, (SA *)&i, 8));
    say("connect with a wrong family", connect(c, (SA *)&u, sizeof u));
    say("connect, too short", connect(c, (SA *)&i, 8));
    say("no memory there", bind(c, (SA *)16, sizeof i));

    puts("listen");
    say("accept before it", accept(a, 0, 0));
    say("connect before it", to(c, "127.0.0.1", port));
    say("listen", listen(a, 5));
    say("listen again with another number", listen(a, 9));
    say("listens", option(a, SO_ACCEPTCONN));
    events("nobody has come", a);
    fcntl(a, F_SETFL, O_NONBLOCK);
    say("accept without waiting", accept4(a, 0, 0, 0));
    say("connect to it", to(c, "127.0.0.1", port));
    names("the client", c, port);
    say("connect again", to(c, "127.0.0.1", port));
    say("bind it now", bound(c, "127.0.0.1", 0));
    say("listen with it", listen(c, 1));
    say("accept with it", accept(c, 0, 0));
    say("the server connects", to(a, "127.0.0.1", port));
    say("the server reads", recv(a, x, 4, 0));
    say("the server writes", send(a, x, 4, MSG_NOSIGNAL));
    events("one has come", a);
    say("accept with wrong flags", accept4(a, 0, 0, 1));

    puts("accept");
    IN who = {0};
    socklen_t n = sizeof who;
    d = accept4(a, (SA *)&who, &n, SOCK_NONBLOCK | SOCK_CLOEXEC);
    say("it came", d >= 0);
    say("length of the address", n);
    say("the address is that of the client", ntohs(who.sin_port) == port_of(c) && who.sin_addr.s_addr == htonl(INADDR_LOOPBACK));
    say("it does not wait", !!(fcntl(d, F_GETFL) & O_NONBLOCK));
    say("closed at exec", fcntl(d, F_GETFD));
    say("it listens", option(d, SO_ACCEPTCONN));
    names("accepted", d, port);
    int f = open("/etc/passwd", O_RDONLY);
    say("listen with a file", listen(f, 1));
    say("accept with a file", accept(f, 0, 0));
    say("accept with nothing", accept(99, 0, 0));
    close(a); close(b); close(c); close(d); close(f);

    puts("all addresses of this computer");
    a = tcp(); b = tcp(); c = tcp(); d = tcp();
    bound(a, "0.0.0.0", 0);
    listen(a, 3);
    port = port_of(a);
    names("the server", a, port);
    say("through 127.0.0.1", to(b, "127.0.0.1", port)); names("client 1", b, port);
    say("through 127.1.2.3", to(c, "127.1.2.3", port)); names("client 2", c, port);
    say("through 0.0.0.0", to(d, "0.0.0.0", port)); names("client 3", d, port);
    for (int k = 0; k < 3; k++) {
        int e = accept(a, 0, 0);
        names("accepted", e, port);
        close(e);
    }
    close(a); close(b); close(c); close(d);
    a = tcp(); b = tcp();
    say("nobody listens any more", to(a, "127.0.0.1", port));
    error_of(a);
    say("listen without bind", listen(b, 1));
    names("it got one", b, port_of(b));
    say("the refused one connects now", to(a, "127.0.0.1", port_of(b)));
    close(a); close(b);

    puts("one port for two");
    a = tcp(); b = tcp(); c = tcp();
    share(a); share(b); share(c);
    say("bind the first", bound(a, "127.0.0.1", 0));
    port = port_of(a);
    say("bind the second", bound(b, "127.0.0.1", port));
    say("listen with the first", listen(a, 1));
    say("listen with the second", listen(b, 1));
    say("bind a third", bound(c, "127.0.0.1", port));
    close(a); close(b);
    say("bind it when both are closed", bound(c, "127.0.0.1", port));
    say("listen", listen(c, 1));
    a = tcp();
    say("a client with an address of its own", bound(a, "127.0.0.9", 0));
    say("connects", to(a, "127.0.0.1", port));
    names("the client", a, port);
    b = accept(c, 0, 0);
    names("accepted", b, port);
    close(a); close(b); close(c);
}

static char mail[300000], got[300000];

static void the_end(void) {
    char x[64];
    int a, b, n = 0;
    puts("bytes both ways");
    joined(&a, &b);
    events("nothing yet", a);
    say("send", send(a, "hello", 5, 0));
    events("there", b);
    ioctl(b, FIONREAD, &n);
    say("bytes there", n);
    say("a look", recv(b, x, 64, MSG_PEEK));
    say("read", read(b, x, 64));
    say("no more", recv(b, x, 64, MSG_DONTWAIT));
    struct iovec two[2] = {{"abc", 3}, {"defg", 4}}, into[2] = {{x, 2}, {x + 10, 20}};
    struct msghdr m = {.msg_iov = two, .msg_iovlen = 2};
    say("sendmsg", sendmsg(b, &m, 0));
    settle();
    m.msg_iov = into;
    say("recvmsg", recvmsg(a, &m, 0));
    printf("  %.2s %.5s\n", x, x + 10);
    IN w = at("127.0.0.1", 9);
    socklen_t len = sizeof w;
    say("sendto with an address", sendto(a, "qq", 2, 0, (SA *)&w, sizeof w));
    settle();
    say("recvfrom", recvfrom(b, x, 64, 0, (SA *)&w, &len));
    say("length of the address", len);

    puts("one direction ends");
    say("shutdown", shutdown(a, SHUT_WR));
    events("here", a);
    events("there", b);
    say("there read", read(b, x, 64));
    say("there send", send(b, "still", 5, 0));
    settle();
    say("here read", read(a, x, 64));
    say("here send", send(a, "no", 2, MSG_NOSIGNAL));
    say("the other direction too", shutdown(b, SHUT_WR));
    events("here", a);
    events("there", b);
    say("here read", read(a, x, 64));
    close(a); close(b);

    puts("closed, and all was read");
    joined(&a, &b);
    send(b, "last", 4, 0);
    close(b);
    events("here", a);
    say("read", read(a, x, 64));
    say("read the end", read(a, x, 64));
    say("send", send(a, "x", 1, MSG_NOSIGNAL));
    events("after it", a);
    error_of(a);
    events("after the error", a);
    say("send again", send(a, "x", 1, MSG_NOSIGNAL));
    say("read", read(a, x, 64));
    close(a);

    puts("closed, and two writes");
    joined(&a, &b);
    close(b);
    settle();
    signal(SIGPIPE, SIG_IGN);
    say("write", write(a, "x", 1));
    settle();
    say("write", write(a, "x", 1));
    events("after it", a);
    say("write", write(a, "x", 1));
    close(a);

    puts("closed, and not all was read");
    joined(&a, &b);
    send(a, "unread", 6, 0);
    send(b, "last", 4, 0);
    settle();
    close(b);
    events("here", a);
    say("read", read(a, x, 64));
    say("read", read(a, x, 64));
    say("read", read(a, x, 64));
    events("after the error", a);
    say("send", send(a, "x", 1, MSG_NOSIGNAL));
    close(a);
    joined(&a, &b);
    send(a, "unread", 6, 0);
    settle();
    close(b);
    settle();
    say("write first", send(a, "x", 1, MSG_NOSIGNAL));
    say("write again", send(a, "x", 1, MSG_NOSIGNAL));
    error_of(a);
    say("read", read(a, x, 64));
    close(a);

    puts("one side reads no more");
    joined(&a, &b);
    say("shutdown", shutdown(a, SHUT_RD));
    events("here", a);
    say("read", read(a, x, 64));
    events("there", b);
    say("there send", send(b, "late", 4, MSG_NOSIGNAL));
    settle();
    say("here read", read(a, x, 64));
    say("shutdown with a wrong number", shutdown(a, 3));
    close(a); close(b);

    puts("a server ends while a client waits");
    int port, s = server("127.0.0.1", &port);
    a = tcp();
    say("connect", to(a, "127.0.0.1", port));
    say("send", send(a, "hi", 2, 0));
    settle();
    close(s);
    events("here", a);
    say("read", read(a, x, 64));
    say("read", read(a, x, 64));
    close(a);

    puts("a client ends before it is accepted");
    s = server("127.0.0.1", &port);
    a = tcp();
    to(a, "127.0.0.1", port);
    send(a, "early", 5, 0);
    close(a);
    settle();
    b = accept(s, 0, 0);
    say("accept", b >= 0);
    say("read", read(b, x, 64));
    say("read", read(b, x, 64));
    close(b); close(s);
}

static void list(const char *what, int e) {
    struct epoll_event out[4];
    settle();
    int n = epoll_wait(e, out, 4, 0);
    printf("  %s: %d", what, n);
    /* In the order of our numbers, whatever order they come in. */
    for (int k = 1; k < 5; k++)
        for (int i = 0; i < n; i++)
            if (out[i].data.fd == k) printf(", number %d bits %x", k, out[i].events);
    puts("");
}

static void with_epoll(void) {
    puts("epoll, every change once");
    int port, s = server("127.0.0.1", &port), e = epoll_create1(0);
    fcntl(s, F_SETFL, O_NONBLOCK);
    struct epoll_event v = {EPOLLIN | EPOLLET, {.fd = 1}};
    say("add the server", epoll_ctl(e, EPOLL_CTL_ADD, s, &v));
    int a = tcp();
    v.events = EPOLLIN | EPOLLOUT | EPOLLRDHUP | EPOLLET;
    v.data.fd = 2;
    say("add a new socket", epoll_ctl(e, EPOLL_CTL_ADD, a, &v));
    list("before", e);
    list("nothing new", e);
    say("connect", to(a, "127.0.0.1", port));
    list("connected", e);
    list("nothing new", e);
    int b = accept4(s, 0, 0, SOCK_NONBLOCK);
    v.data.fd = 3;
    say("add the accepted one", epoll_ctl(e, EPOLL_CTL_ADD, b, &v));
    list("accepted", e);
    send(a, "ping", 4, 0);
    list("bytes", e);
    send(a, "ping", 4, 0);
    list("more bytes, the old ones not read", e);
    close(a);
    list("closed", e);
    a = tcp();
    to(a, "127.0.0.1", port);
    list("another client", e);
    close(b);
    b = tcp();
    to(b, "127.0.0.1", port);
    list("and one more", e);
    /* A connect that does not wait: done at once, or on its way. */
    int c = socket(AF_INET, SOCK_STREAM | SOCK_NONBLOCK, 0), r = to(c, "127.0.0.1", port);
    say("connect without waiting", r == 0 || errno == EINPROGRESS);
    events("soon", c);
    error_of(c);
    close(a); close(b); close(c); close(e); close(s);
}

/* Reads until the end; gives the number of bytes. */
static long all(int fd, char *into, long room) {
    long n = 0, k;
    while (n < room && (k = read(fd, into + n, room - n)) > 0) n += k;
    return n;
}

static int put(int fd, const char *from, long size) {
    for (long i = 0, k; i < size; i += k)
        if ((k = write(fd, from + i, size - i)) <= 0) return 0;
    return 1;
}

static long size_of(int client) { return 1000 + client * 40000L; }

/* Sends its bytes from one process while another one reads the answer: each byte plus one. */
static int client(int number, int fd) {
    long size = size_of(number), right = 1;
    int st = 1;
    for (long i = 0; i < size; i++) mail[i] = i * 7 + number;
    if (fork() == 0) {
        int ok = put(fd, mail, size);
        shutdown(fd, SHUT_WR);
        _exit(!ok);
    }
    long n = all(fd, got, sizeof got);
    for (long i = 0; i < size; i++) right &= got[i] == (char)(i * 7 + number + 1);
    wait(&st);
    return n == size && right && st == 0;
}

static int answer(int fd) {
    char part[7000];
    long k;
    while ((k = read(fd, part, sizeof part)) > 0) {
        for (long i = 0; i < k; i++) part[i]++;
        if (!put(fd, part, k)) return 0;
    }
    return k == 0;
}

/* A server with a process for each client, as many programs do it. */
static void many(int s, int family, const SA *where, socklen_t len, int clients) {
    long bytes = 0, right = 0;
    fflush(stdout);
    for (int c = 0; c < clients; c++) {
        bytes += size_of(c);
        if (fork() == 0) {
            int fd = socket(family, SOCK_STREAM, 0);
            _exit(connect(fd, where, len) || !client(c, fd));
        }
    }
    for (int c = 0; c < clients; c++) {
        int fd = accept(s, 0, 0);
        if (fd < 0) say("accept", -1);
        if (fork() == 0) { close(s); _exit(!answer(fd)); }
        close(fd);
    }
    for (int st, i = 0; i < 2 * clients; i++) right += wait(&st) > 0 && st == 0;
    printf("  %ld bytes each way; of %d processes ended well: %ld\n", bytes, 2 * clients, right);
}

static void *waits(void *s) {
    int fd = accept(*(int *)s, 0, 0);
    return fd < 0 ? (void *)(long)errno : 0;
}

static void processes(void) {
    puts("a server with six clients");
    int port, s = server("127.0.0.1", &port), x, y;
    IN a = at("127.0.0.1", port);
    many(s, AF_INET, (SA *)&a, sizeof a, 6);

    puts("shutdown of a server");
    pthread_t t;
    void *why;
    pthread_create(&t, 0, waits, &s);
    usleep(50000);
    say("shutdown", shutdown(s, SHUT_RDWR));
    pthread_join(t, &why);
    printf("  the thread in accept: %s\n", strerrorname_np((long)why));
    say("listens", option(s, SO_ACCEPTCONN));
    close(s);

    puts("sendfile");
    int f = open("/tmp/page", O_CREAT | O_TRUNC | O_RDWR, 0644);
    memset(mail, 'p', 100000);
    say("write the file", write(f, mail, 100000));
    joined(&x, &y);
    off_t from = 0;
    long sent = 0, k;
    while ((k = sendfile(x, f, &from, 100000 - sent)) > 0) sent += k;
    say("sent", sent);
    close(x);
    say("there", all(y, got, sizeof got));
    close(y); close(f); unlink("/tmp/page");
}

/* A path, or a name without a file when it starts with `@`. */
static socklen_t local(UN *u, const char *path) {
    memset(u, 0, sizeof *u);
    u->sun_family = AF_UNIX;
    strcpy(u->sun_path, path);
    if (path[0] == '@') u->sun_path[0] = 0;
    return offsetof(UN, sun_path) + strlen(path) + (path[0] != '@');
}
static int un(void) { return socket(AF_UNIX, SOCK_STREAM, 0); }
static int un_bind(int fd, const char *path) { UN u; socklen_t n = local(&u, path); return bind(fd, (SA *)&u, n); }
static int un_to(int fd, const char *path) { UN u; socklen_t n = local(&u, path); return connect(fd, (SA *)&u, n); }
static void un_names(const char *what, int fd) {
    for (int other = 0; other < 2; other++) {
        UN u = {0};
        socklen_t n = sizeof u;
        if ((other ? getpeername : getsockname)(fd, (SA *)&u, &n)) { say("the other one", -1); continue; }
        if (n > 2 && !u.sun_path[0]) u.sun_path[0] = '@';
        printf("  %s: %s \"%.*s\", length %u\n", what, other ? "the other one" : "own name", (int)n - 2, u.sun_path, n);
    }
}

static void unix_sockets(void) {
    char x[64];
    puts("unix sockets with a path");
    unlink("/tmp/s");
    int a = un(), b = un(), c = un();
    un_names("new", a);
    events("new", a);
    say("read", read(a, x, 4));
    say("write", send(a, x, 4, MSG_NOSIGNAL));
    say("listen without a name", listen(a, 1));
    say("connect to nothing", un_to(b, "/tmp/s"));
    say("connect to a file", un_to(b, "/etc/passwd"));
    say("connect to a folder", un_to(b, "/etc"));
    say("bind", un_bind(a, "/tmp/s"));
    say("once more", un_bind(a, "/tmp/s2"));
    say("the same path for another one", un_bind(b, "/tmp/s"));
    say("in a folder that is not there", un_bind(b, "/tmp/no/s"));
    struct stat st;
    say("stat", stat("/tmp/s", &st));
    say("it is a socket", S_ISSOCK(st.st_mode));
    say("open", open("/tmp/s", O_RDWR));
    say("nobody listens there", un_to(b, "/tmp/s"));
    say("listen", listen(a, 4));
    say("connect", un_to(b, "/tmp/../tmp/s"));
    un_names("the client", b);
    UN who;
    socklen_t n = sizeof who;
    int d = accept(a, (SA *)&who, &n);
    say("accept", d >= 0);
    say("length of the address", n);
    un_names("accepted", d);
    struct ucred cred = {0};
    n = sizeof cred;
    say("SO_PEERCRED", getsockopt(d, SOL_SOCKET, SO_PEERCRED, &cred, &n));
    say("it is this process", cred.pid == getpid());
    say("send", send(b, "12345", 5, 0));
    say("read", read(d, x, 64));
    say("connect again", un_to(b, "/tmp/s"));
    close(d);
    events("the other one is closed", b);
    say("read", read(b, x, 64));
    say("send", send(b, "1", 1, MSG_NOSIGNAL));
    say("the server connects", un_to(a, "/tmp/s"));
    say("the server reads", read(a, x, 1));
    close(b);
    b = un();
    say("one waits", un_to(b, "/tmp/s"));
    say("the path is removed", unlink("/tmp/s"));
    say("a new one", un_to(c, "/tmp/s"));
    close(a);
    say("who waited reads", read(b, x, 64));
    say("again", read(b, x, 64));
    close(b); close(c);
    a = un(); un_bind(a, "/tmp/s"); listen(a, 1); close(a);
    c = un();
    say("the path stays when the server ends", un_to(c, "/tmp/s"));
    say("bind it", un_bind(c, "/tmp/s"));
    unlink("/tmp/s");
    say("bind it when it is removed", un_bind(c, "/tmp/s"));
    unlink("/tmp/s"); close(c);

    puts("unix sockets with a name");
    a = un(); b = un(); c = un();
    say("bind", un_bind(a, "@pilot-test"));
    say("the same name for another one", un_bind(b, "@pilot-test"));
    say("listen", listen(a, 1));
    say("connect", un_to(b, "@pilot-test"));
    say("to a shorter name", un_to(c, "@pilot-tes"));
    un_names("the client", b);
    close(a); close(b);
    say("the name is free again", un_bind(c, "@pilot-test"));
    close(c);
    puts("a server with five clients");
    a = un(); un_bind(a, "@pilot-many"); listen(a, 8);
    UN u;
    n = local(&u, "@pilot-many");
    many(a, AF_UNIX, (SA *)&u, n, 5);
    close(a);
}

int main(void) {
    setvbuf(stdout, 0, _IOLBF, 0);
    addresses();
    the_end();
    with_epoll();
    processes();
    unix_sockets();
    puts("end");
    return 0;
}
