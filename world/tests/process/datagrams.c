/* Datagram sockets (UDP) between programs of one world (contract, 8.7).
 *
 * Needs: socket, bind, connect, getsockname, getpeername, getsockopt,
 * setsockopt, shutdown, sendto, sendmsg, recvfrom, recvmsg, read, write,
 * writev, ioctl, poll, epoll, fork, threads.
 *
 * Every line says what one call gave: 0 or more, or the name of the error.
 * Port numbers differ from run to run, so they are only compared. Only one
 * call stands in a line, because C may work out the arguments of a function
 * in any order.
 */
#define _GNU_SOURCE
#include <arpa/inet.h>
#include <errno.h>
#include <fcntl.h>
#include <netinet/in.h>
#include <netinet/tcp.h>
#include <poll.h>
#include <pthread.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/epoll.h>
#include <sys/ioctl.h>
#include <sys/socket.h>
#include <sys/stat.h>
#include <sys/uio.h>
#include <sys/un.h>
#include <sys/wait.h>
#include <unistd.h>

typedef struct sockaddr SA;
typedef struct sockaddr_in IN;

static void say(const char *what, long r) {
    if (r < 0) printf("  %s: %s\n", what, strerrorname_np(errno));
    else printf("  %s: %ld\n", what, r);
}

static void events(const char *what, int fd) {
    struct pollfd p = {fd, POLLIN | POLLOUT | POLLRDHUP, 0};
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

static int udp(void) { return socket(AF_INET, SOCK_DGRAM | SOCK_CLOEXEC, 0); }
static int to(int fd, const char *ip, int port) { IN a = at(ip, port); return connect(fd, (SA *)&a, sizeof a); }
static int bound(int fd, const char *ip, int port) { IN a = at(ip, port); return bind(fd, (SA *)&a, sizeof a); }
static int nobody(int fd) { SA a = {.sa_family = AF_UNSPEC}; return connect(fd, &a, sizeof a); }
static long post(int fd, const char *text, const char *ip, int port) {
    IN a = at(ip, port);
    return sendto(fd, text, strlen(text), 0, (SA *)&a, sizeof a);
}

static int port_of(int fd) {
    IN a = {0};
    socklen_t n = sizeof a;
    return getsockname(fd, (SA *)&a, &n) ? -1 : ntohs(a.sin_port);
}

/* A socket with a free port of `ip`; *port gets the port. */
static int box(const char *ip, int *port) {
    int fd = udp();
    if (bound(fd, ip, 0)) say("no box", -1);
    *port = port_of(fd);
    return fd;
}

static const char *which(IN a, int port) { return ntohs(a.sin_port) == port ? "the known port" : a.sin_port ? "another port" : "no port"; }

/* Both addresses of a socket. `port`: the one to compare with. */
static void names(const char *what, int fd, int port) {
    for (int other = 0; other < 2; other++) {
        IN a = {0};
        socklen_t n = sizeof a;
        if ((other ? getpeername : getsockname)(fd, (SA *)&a, &n)) { say("the other one", -1); continue; }
        printf("  %s: %s %s, %s, length %u\n", what, other ? "the other one" : "own address", inet_ntoa(a.sin_addr), which(a, port), n);
    }
}

static int option(int fd, int what) {
    int v = -1;
    socklen_t n = sizeof v;
    return getsockopt(fd, SOL_SOCKET, what, &v, &n) ? -1 : v;
}
static void set(const char *name, int fd, int level, int what, int v) { say(name, setsockopt(fd, level, what, &v, sizeof v)); }
static void error_of(int fd) {
    int e = option(fd, SO_ERROR);
    printf("  SO_ERROR: %s\n", e ? strerrorname_np(e) : "0");
}

/* Takes a message without waiting and says what it is. `port`: the sender to compare with. */
static void take(const char *what, int fd, int port) {
    char x[64];
    IN a = {0};
    socklen_t n = sizeof a;
    long r = recvfrom(fd, x, sizeof x, MSG_DONTWAIT, (SA *)&a, &n);
    if (r < 0) say(what, r);
    else printf("  %s: %ld bytes \"%.*s\" from %s, %s, length %u\n", what, r, (int)r, x, inet_ntoa(a.sin_addr), which(a, port), n);
}

static void addresses(void) {
    char x[8];
    int a = udp(), b = udp(), c = udp(), port;
    puts("a new socket");
    names("new", a, -1);
    events("new", a);
    say("kind", option(a, SO_TYPE));
    say("family", option(a, SO_DOMAIN));
    say("protocol", option(a, SO_PROTOCOL));
    say("listens", option(a, SO_ACCEPTCONN));
    say("listen", listen(a, 1));
    say("accept", accept(a, 0, 0));
    say("read without waiting", recv(a, x, 8, MSG_DONTWAIT));
    say("send to nobody", send(a, "x", 1, 0));
    printf("  it has a port now: %d\n", port_of(a) > 0);
    say("the protocol of TCP", socket(AF_INET, SOCK_DGRAM, IPPROTO_TCP));
    int d = socket(AF_INET, SOCK_DGRAM | SOCK_NONBLOCK, IPPROTO_UDP);
    say("its own protocol", d >= 0);
    say("it does not wait", recv(d, x, 8, 0));
    close(d);
    set("may send to all", a, SOL_SOCKET, SO_BROADCAST, 1);
    say("it may", option(a, SO_BROADCAST));
    set("an option of TCP", a, IPPROTO_TCP, TCP_NODELAY, 1);
    close(a);

    puts("bind");
    a = box("127.0.0.1", &port);
    say("it got a port", port > 1023);
    names("bound", a, port);
    say("once more", bound(a, "127.0.0.1", 0));
    say("the same port", bound(b, "127.0.0.1", port));
    say("the same port on all addresses", bound(b, "0.0.0.0", port));
    say("the same port on 127.0.0.2", bound(b, "127.0.0.2", port));
    say("an address that nobody here has", bound(c, "192.0.2.7", 0));
    struct sockaddr_un u = {.sun_family = AF_UNIX, .sun_path = "/tmp/x"};
    IN i = at("127.0.0.1", 0);
    say("a wrong family", bind(c, (SA *)&u, sizeof u));
    say("too short", bind(c, (SA *)&i, 8));
    d = socket(AF_INET, SOCK_STREAM, 0);
    say("the same port for TCP", bound(d, "127.0.0.1", port));
    close(a);
    say("the port is free again", bound(c, "127.0.0.1", port));
    close(b); close(c); close(d);
}

static void messages(void) {
    char x[64], y[64];
    int pa, pb, a = box("127.0.0.1", &pa), b = box("0.0.0.0", &pb), n = -1;
    puts("messages");
    events("nothing yet", b);
    say("send", post(a, "hello", "127.0.0.1", pb));
    say("send", post(a, "you", "127.0.0.1", pb));
    say("send through 127.9.9.9", post(a, "there", "127.9.9.9", pb));
    say("send through 0.0.0.0", post(a, "any", "0.0.0.0", pb));
    events("there", b);
    ioctl(b, FIONREAD, &n);
    say("bytes of the first", n);
    say("a look", recv(b, x, 64, MSG_PEEK));
    say("a short look", recv(b, x, 2, MSG_PEEK));
    say("a short look asks for the length", recv(b, x, 2, MSG_PEEK | MSG_TRUNC));
    take("the first", b, pa);
    take("the second", b, pa);
    take("the third", b, pa);
    take("the fourth", b, pa);
    take("no more", b, pa);
    events("there", b);

    puts("cut");
    post(a, "abcdef", "127.0.0.1", pb);
    post(a, "next", "127.0.0.1", pb);
    say("3 of 6 bytes", recv(b, x, 3, 0));
    take("the rest is lost", b, pa);
    post(a, "abcdef", "127.0.0.1", pb);
    say("its real length", recv(b, x, 3, MSG_TRUNC));
    post(a, "abcdef", "127.0.0.1", pb);
    say("read", read(b, x, 4));
    IN from = {0};
    struct iovec two[2] = {{x, 2}, {y, 3}};
    struct msghdr m = {.msg_name = &from, .msg_namelen = sizeof from, .msg_iov = two, .msg_iovlen = 2};
    post(a, "abcdef", "127.0.0.1", pb);
    say("recvmsg", recvmsg(b, &m, 0));
    printf("  \"%.2s\" \"%.3s\" from %s, %s, length %u, cut %d\n", x, y, inet_ntoa(from.sin_addr), which(from, pa), m.msg_namelen, !!(m.msg_flags & MSG_TRUNC));
    post(a, "abcd", "127.0.0.1", pb);
    m.msg_namelen = 4;
    say("recvmsg with little room for the name", recvmsg(b, &m, 0));
    printf("  length %u, cut %d\n", m.msg_namelen, !!(m.msg_flags & MSG_TRUNC));
    post(a, "abcd", "127.0.0.1", pb);
    m.msg_name = 0;
    say("recvmsg without a name", recvmsg(b, &m, 0));
    printf("  length %u, cut %d\n", m.msg_namelen, !!(m.msg_flags & MSG_TRUNC));

    puts("empty, long, and wrong");
    say("an empty message", post(a, "", "127.0.0.1", pb));
    events("there", b);
    take("it comes", b, pa);
    IN name = at("127.0.0.1", pb);
    struct iovec parts[3] = {{"one ", 4}, {"", 0}, {"two", 3}};
    struct msghdr out = {.msg_name = &name, .msg_namelen = sizeof name, .msg_iov = parts, .msg_iovlen = 3};
    say("sendmsg", sendmsg(a, &out, 0));
    take("in one piece", b, pa);
    static char big[70000], got[70000];
    memset(big, 'b', sizeof big);
    say("65507 bytes", sendto(a, big, 65507, 0, (SA *)&name, sizeof name));
    say("they come", recv(b, got, sizeof got, 0));
    say("they are right", !memcmp(big, got, 65507));
    say("65508 bytes", sendto(a, big, 65508, 0, (SA *)&name, sizeof name));
    say("70000 bytes", sendto(a, big, 70000, 0, (SA *)&name, sizeof name));
    say("to port 0", post(a, "x", "127.0.0.1", 0));
    say("a short address", sendto(a, "x", 1, 0, (SA *)&name, 8));
    name.sin_family = AF_UNIX;
    say("a wrong family", sendto(a, "x", 1, 0, (SA *)&name, sizeof name));
    name.sin_family = AF_INET;
    say("from no memory", sendto(a, (void *)16, 9, 0, (SA *)&name, sizeof name));
    say("an address in no memory", sendto(a, "x", 1, 0, (SA *)16, sizeof name));
    say("with MSG_CONFIRM", sendto(a, "sure", 4, MSG_CONFIRM, (SA *)&name, sizeof name));
    take("it comes", b, pa);
    say("nobody is there", post(a, "x", "127.0.0.1", pa + 1 == pb ? pa + 2 : pa + 1));
    usleep(20000);
    events("nobody tells it", a);
    say("to itself", post(a, "me", "127.0.0.1", pa));
    take("it comes", a, pa);
    int c = udp();
    say("a socket without a port sends", post(c, "new", "127.0.0.1", pb));
    take("it got one", b, port_of(c));
    names("it is still on all addresses", c, port_of(c));
    close(a); close(b); close(c);
}

static void connected(void) {
    char x[64];
    int pa, pb, pc, a = udp(), b = box("127.0.0.1", &pb), c = box("127.0.0.1", &pc);
    puts("connected");
    say("connect", to(a, "127.0.0.1", pb));
    pa = port_of(a);
    names("a", a, pb);
    say("send", send(a, "one", 3, 0));
    say("write", write(a, "two", 3));
    struct iovec parts[2] = {{"three ", 6}, {"parts", 5}};
    say("writev", writev(a, parts, 2));
    say("write nothing", write(a, "", 0));
    for (int k = 0; k < 4; k++) take("it comes", b, pa);
    say("a sendto beside it", post(a, "beside", "127.0.0.1", pc));
    take("it comes", c, pa);
    post(b, "from b", "127.0.0.1", pa);
    post(c, "from c", "127.0.0.1", pa);
    take("only b is heard", a, pb);
    take("only b is heard", a, pb);
    say("connect again", to(a, "127.0.0.1", pc));
    post(c, "from c", "127.0.0.1", pa);
    take("now c is heard", a, pc);
    names("a", a, pc);
    say("connect to 0.0.0.0", to(a, "0.0.0.0", pc));
    names("a", a, pc);
    say("a wrong family", connect(a, (SA *)&(struct sockaddr_un){.sun_family = AF_UNIX}, sizeof(struct sockaddr_un)));

    puts("nobody named any more");
    say("connect to nobody", nobody(a));
    names("a", a, pa);
    say("send", send(a, "x", 1, 0));
    say("it got a new port", port_of(a) > 0);
    close(a);
    a = box("127.0.0.1", &pa);
    to(a, "127.0.0.1", pb);
    nobody(a);
    names("bound to port 0 before", a, pa);
    close(a);
    a = udp();
    bound(a, "0.0.0.0", pa);
    to(a, "127.0.0.1", pb);
    names("bound to a port before", a, pa);
    nobody(a);
    names("and now", a, pa);

    puts("connection refused");
    close(c);
    say("connect to a closed port", to(a, "127.0.0.1", pc));
    say("send", send(a, "x", 1, 0));
    usleep(20000);
    events("it came back", a);
    say("send again", send(a, "x", 1, 0));
    events("told", a);
    say("send again", send(a, "x", 1, 0));
    usleep(20000);
    say("read", recv(a, x, 64, MSG_DONTWAIT));
    say("read again", recv(a, x, 64, MSG_DONTWAIT));
    send(a, "x", 1, 0);
    usleep(20000);
    error_of(a);
    error_of(a);
    say("a sendto to somebody", post(a, "y", "127.0.0.1", pb));
    take("it comes", b, pa);

    puts("shutdown");
    say("of a connected one", shutdown(a, SHUT_WR));
    say("send", send(a, "x", 1, MSG_NOSIGNAL));
    events("a", a);
    say("the other direction", shutdown(a, SHUT_RD));
    events("a", a);
    say("read", recv(a, x, 64, 0));
    say("of one that names nobody", shutdown(b, SHUT_RD));
    say("read", recv(b, x, 64, 0));
    events("b", b);
    close(a); close(b);
}

static void share(int fd) { int one = 1; setsockopt(fd, SOL_SOCKET, SO_REUSEADDR, &one, sizeof one); }

static void who_gets_it(void) {
    int p, s, sender = box("127.0.0.1", &s), a = udp(), b = udp(), c = udp(), d = udp();
    puts("one port for several");
    share(a); share(b); share(c);
    say("the first", bound(a, "0.0.0.0", 0));
    p = port_of(a);
    say("the second, on one address", bound(b, "127.0.0.1", p));
    say("the third, on the same", bound(c, "127.0.0.1", p));
    say("one that did not ask for it", bound(d, "127.0.0.1", p));
    post(sender, "1", "127.0.0.1", p);
    take("the first", a, s); take("the second", b, s); take("the third", c, s);
    say("the second names the sender", to(b, "127.0.0.1", s));
    post(sender, "2", "127.0.0.1", p);
    take("the first", a, s); take("the second", b, s); take("the third", c, s);
    post(sender, "3", "127.0.0.2", p);
    take("the first", a, s); take("the second", b, s); take("the third", c, s);
    close(a); close(b); close(c); close(d); close(sender);
}

static void full(void) {
    int p, a = box("127.0.0.1", &p), b = udp(), sent = 0, came = 0, first = -1;
    puts("a box that is full");
    to(b, "127.0.0.1", p);
    for (int k = 0; k < 2000; k++) sent += send(b, &k, sizeof k, 0) == sizeof k;
    say("all were sent", sent);
    for (int k; recv(a, &k, sizeof k, MSG_DONTWAIT) == sizeof k; came++) if (first < 0) first = k;
    say("the first one came", first);
    say("many came", came > 100);
    say("some were lost", came < 2000);
    say("there is room again", send(b, "again", 5, 0));
    take("it comes", a, port_of(b));
    static char big[60000];
    for (int k = 0; k < 50; k++) send(b, big, sizeof big, 0);
    for (came = 0; recv(a, big, sizeof big, MSG_DONTWAIT) == sizeof big; came++) {}
    say("long ones: some came", came > 0);
    say("long ones: some were lost", came < 50);
    close(a); close(b);
}

static int door[2];
static void *reads(void *arg) {
    char x[64];
    int fd = *(int *)arg;
    long n = recv(fd, x, sizeof x, 0);
    printf("  the thread: %ld bytes \"%.*s\"\n", n, (int)n, x);
    fflush(stdout);
    write(door[1], "x", 1);
    return 0;
}

static void waits(void) {
    char x[4];
    int p, a = box("127.0.0.1", &p), b = udp();
    pthread_t t;
    puts("waiting");
    if (pipe(door)) say("no pipe", -1);
    pthread_create(&t, 0, reads, &a);
    usleep(30000);
    post(b, "wake up", "127.0.0.1", p);
    read(door[0], x, 1);
    pthread_join(t, 0);
    pthread_create(&t, 0, reads, &a);
    usleep(30000);
    p = shutdown(a, SHUT_RDWR); // the thread prints now, and only then this one
    int why = errno;
    read(door[0], x, 1);
    pthread_join(t, 0);
    errno = why;
    say("shutdown woke it, too", p);
    close(a);

    a = box("127.0.0.1", &p);
    struct pollfd one = {a, POLLIN, 0};
    say("poll for 20 ms", poll(&one, 1, 20));
    if (!fork()) {
        usleep(30000);
        for (int k = 0; k < 3; k++) post(b, "child", "127.0.0.1", p);
        _exit(0);
    }
    say("poll until the child sends", poll(&one, 1, 5000));
    wait(0);
    int e = epoll_create1(0);
    struct epoll_event ev = {.events = EPOLLIN | EPOLLET}, out;
    epoll_ctl(e, EPOLL_CTL_ADD, a, &ev);
    say("edge: three wait", epoll_wait(e, &out, 1, 0));
    say("edge: told once", epoll_wait(e, &out, 1, 0));
    for (int k = 0; k < 3; k++) take("one", a, port_of(b));
    say("edge: nothing", epoll_wait(e, &out, 1, 0));
    post(b, "more", "127.0.0.1", p);
    say("edge: one more", epoll_wait(e, &out, 1, 1000));
    close(a); close(b); close(e); close(door[0]); close(door[1]);
}

/* A small server and three clients in processes of their own. */
static void server(void) {
    int p, s = box("0.0.0.0", &p), good = 0;
    puts("a server and three clients");
    for (int k = 0; k < 3; k++) {
        if (fork()) continue;
        int c = udp(), fine = 0;
        char out[2000], in[3000];
        to(c, "127.0.0.1", p);
        for (int n = 0; n < 40; n++) {
            int len = 1 + (n * 53 + k * 7) % 1999;
            memset(out, 'a' + (n + k) % 26, len);
            send(c, out, len, 0);
            fine += recv(c, in, sizeof in, 0) == len && !memcmp(in, out, len);
        }
        _exit(fine == 40 ? 0 : 1);
    }
    for (int n = 0; n < 120; n++) {
        char x[3000];
        IN a;
        socklen_t len = sizeof a;
        long r = recvfrom(s, x, sizeof x, 0, (SA *)&a, &len);
        if (r < 0 || sendto(s, x, r, 0, (SA *)&a, len) != r) say("the server", -1);
    }
    for (int k = 0, code; k < 3; k++) {
        wait(&code);
        good += WIFEXITED(code) && WEXITSTATUS(code) == 0;
    }
    say("clients that got every answer", good);
    close(s);
}

int main(void) {
    setvbuf(stdout, 0, _IOLBF, 0);
    addresses();
    messages();
    connected();
    who_gets_it();
    full();
    waits();
    server();
    struct stat st;
    int fd = udp();
    say("fstat", fstat(fd, &st));
    say("it is a socket", S_ISSOCK(st.st_mode));
    return 0;
}
