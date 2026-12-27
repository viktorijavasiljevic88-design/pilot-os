# Build notes: Node and npm on the Linux layer

Written on 26 December 2026 against `docs/first-version.md`. This is step 5 of
the contract, first in the test bench on ordinary Linux.

## 0. Read this first

1. **Test T20 passes in the bench.** In a world of 1 GB, `npm install` and `npm
   test` for the project of appendix A give exit code 0 and `2 checks passed`,
   and every file of the world is as after the same run on Linux: 4,843 files,
   folders and links. The same after going back to the moment before the
   install, and with shaken spaces. Logs, times and compiled code cannot be
   equal in two runs; question 9 in section 5 says how they are compared.
2. Node and npm are unchanged programs. The test is `python3 world/test.py N20`.
3. **Nothing here ran Node on our own kernel.** Only BusyBox runs there; W01
   passes with this world kernel. Section 6 says what a world of 1 GB needs.
   **Later:** test T20 passes on our own kernel, through the real door:
   [step-4.md](step-4.md).
4. The Node file is the one of nodejs.org. Appendix C named another build of the
   same version before; N20 passed with both.
5. Local git works already. Python needs a dozen more calls (section 7).
   **Later:** both work whole, and bash: [tools.md](tools.md).
6. **All questions of section 5 are answered** in `docs/first-version.md` since
   26 December 2026, as they were built. And a page is now set to zero when it is
   given back, not when it is taken (8.5). So after an install a save has to
   write about 4,000 pages, not 33,500 (sections 4 and 6 below are from before).

## 1. Commands

```
python3 seed/fetch.py                  # BusyBox: seed/busybox
python3 seed/fetch_npm.py              # Node, npm, their libraries: seed/npm (141 MB, not in git)
python3 bench/mirror.py --record       # once: the answers of the npm registry, out/mirror (not in git)
python3 world/build.py
python3 world/test.py N20              # checks a to f, h and i, about 30 s
python3 world/test.py N20 g            # the shaken install, about 2 minutes
python3 world/test.py --broken N20     # bad_wx and bad_umask, about 1 minute
```

N20 needs root: it uses `unshare`, `chroot` and `mknod` for the Linux side. By hand:

```
python3 bench/mirror.py &              # 127.0.0.1:9445
out/world/worldhost --mb 1024 --place 1,npm,registry.npmjs.org,127.0.0.1:9445 \
    seed/npm --run 'cd demo && npm install && npm test; cat /proc/pilot/refused'
```

## 2. What is here

| File | What it is |
|---|---|
| `seed/fetch_npm.py` | builds `seed/npm`. Every download has its SHA-256 in the file; anything else is refused |
| `seed/npm/root/` | our own files: `.npmrc` of 8.7, and `demo/`, the project of appendix A |
| `seed/LICENCES` | also names every file of `seed/npm`: Node, the libraries, and each of the 195 packages inside npm |
| `bench/mirror.py` | the mirror of 15.7. `--record` saves 133 answers (1.8 MB); then it gives only these. It can also speak TLS (`--cert`, `--key`; tried with curl) |
| `world/worldsys/src/http.rs` | the network of 8.7 and all socket calls |
| `world/worldhost/src/asks.rs` | the door's side: ASK goes to a test server; the request is built as in 10.3 |
| `world/tests/npm/` | `n20.py` the test, `parts.js` and `network.js` the programs, `linux.py` the Linux side |
| `world/worldsys/tests/net.rs` | host tests for requests, connections, put-backs, pairs of sockets |

New options of worldhost: `--place` (several times), and `--moment-step N` with
`--back-step M`: a moment before step N, a put-back when step M has ended.

## 3. What was built or changed

**A full world (8.5).** The world kernel stopped when the biggest process was
the one that asked for the last page: it was ended in the middle of its own
call. Now it is only noted, its call fails, and the main loop ends it before it
runs again (`mem::end_doomed`). The two other failing memory cases were
mistakes of the test itself: one computed the end of the stack wrongly, one
waited one second for a program that needed longer.

**Loose ends.** `/etc/hosts` follows PLACES. `utimensat` is in the group
`Beside`, and the case `touch` is off the list of known differences. The 16
`AT_RANDOM` bytes come through `core::random` like all others. A test for
`bad_random_pool` exists now. `/proc/pilot/missing` and
`/proc/sys/vm/overcommit_memory` were there already.

**The network (http.rs).** A connection to a place exists at once; there is no
TCP. The bytes that a program writes are read as one HTTP request (`parse`).
When it is whole it becomes ASK, with the step of the process that connected.
PART goes into world pages until the program reads it. END ends the connection.
After a put-back an open GET or HEAD gives "connection reset"; anything else is
asked again with `had`, as soon as PLACES has come.

**Pairs of sockets (pipes.rs).** Node joins every child process to itself with
`socketpair`. A pair is two pipes and can do what the socket calls ask for:
`shutdown`, `recvmsg`, `MSG_PEEK`, the options.

**Long writes.** A write that fills a pipe or a socket now waits and goes on
until all bytes are through, as on Linux. The count so far is in the thread's
note (8.2). If a signal ends the wait, the call gives the count.

**New calls:** `fchmod` and `ftruncate` (Node's `copyFile` fails without them),
`socketpair`, `shutdown`, `recvfrom`, `recvmsg`, `sendto`, `getsockopt`,
`setsockopt`, `getsockname`, `getpeername`. `bind`, `listen` and `accept4`
still answer -38: nothing could connect to a program in a world.
**Later (27 December):** programs of one world reach each other now, on
127.0.0.1 and through Unix sockets (8.7, `worldsys/src/local.rs`). So a server
in a world works, for example Express. Check c of N20 has a part for it.

**Fewer page faults.** A program that fills memory in order gets up to 16 pages
ahead (`mem::take_ahead`). An install went from 19,500 faults to 4,950.

**Emptied spaces.** A memory now remembers up to 32,768 pages that it showed
lately, not 512. With 512, Node came to a standstill in a shaken world: in 50 s
it did not finish `npm --version`. How many come back at once follows how well
the program gets on (`mem::miss_all`).

**worldhost keeps to one processor of the host.** The world kernel, its
programs and worldhost take turns. Handing a turn to another processor cost
more than the work itself. Several worldhosts each take their own processor.

## 4. Numbers

Bench, this machine, world of 1 GB:

| What | World | Linux |
|---|---|---|
| `npm install` | 6.1 s (13 s before the changes above) | 0.9 s |
| `npm test` | 1.3 s | 0.1 s |
| `npm --version` | 0.5 s | 0.07 s |
| install and test, spaces emptied 27,337 times | 108 s | |

- Install and test make 80,144 Linux calls of 74 kinds, in 88,500 ENTERs.
  **A third of the calls ask for the time**: 26,121 `clock_gettime` and 2,442
  `gettimeofday`. Each costs an ENTER and a TIME.
- **Refused in an install and test:** `io_uring_setup` 9 times, `rseq` 10,
  `clone3` 3. All three must stay refused (8.4). Of codes: `ioctl` TCGETS on
  what is no terminal, the socket families netlink and unix. Missing files:
  `/proc/self/cgroup` and `/proc/version_signature`. Nothing else.
- npm makes 133 to 137 requests, on Linux too: it asks for a package twice when
  two answers cross.
- An install changes 33,500 pages (131 MB), but only about 3,300 pages more are
  in use afterwards. The rest is memory that Node has given back.
- The install also works in a world of 320 MB.
- A kernel call of the bench takes 20 microseconds, an ENTER that comes back
  with SYSCALL 42.

## 5. Contract questions (all answered, see section 0)

Each has a `CONTRACT?` comment where the code took a side.

1. **Appendix C, Node.** The file with SHA-256 `e3484c40...` cannot be fetched
   by anyone else. The package of nodejs.org for v22.24.0 holds
   `72e21d49...` (124,721,368 bytes). It also needs `libstdc++`. Proposal: name
   the official file in appendix C. An image that ships should hold that one.
2. **8.4:** may `fchmod` and `ftruncate` stand beside the lists?
3. **8.6:** may `/proc/stat` exist? Without it `os.cpus()` of Node is empty,
   and programs that start one helper for each processor start none.
4. **8.5, "a page is taken when it is first touched":** may a program that
   fills memory in order get a few pages ahead?
5. **8.7, requests that cannot be asked** (too long, no HTTP): the world kernel
   answers itself with 413, 431, 400, 501 or 505, and with `100 Continue`.
6. **11, END:** what does a program see for the results 1 and 2? Here: a reset,
   except after an answer that the door wrote itself (result 1 with bytes).
7. **11, flow control:** all connections of a world share one wire with CALL.
   So one slow reader cannot be held back, and its answer fills world pages.
   If none is left, that connection is reset.
8. **8.7:** the world has no address of its own. `getsockname` says 10.77.0.254.
9. **T20, "the list of all files":** three things can never be equal in two
   runs: the names of npm's logs, the times in npm's cache index, and Node's
   compiled code in `/tmp/node-compile-cache`, which depends on the processor.
   N20 compares them without the times, and the last one by name only.
10. An older mark: 8.7 gives a place "its name in `/etc/hosts`". The host
   stands first there (`registry.npmjs.org`), then the name (`npm`).

## 6. What our own kernel needs for a world of 1 GB

Read from the code of the kernel; nothing of it was tried. **Later:** it runs on
our own kernel, with the real history: W03 in `record.md`.

- 1 GB of RAM **in one piece** (`Frames::take`), so 2,048 MB for the PC (5.6).
  On top: 18 MB for the pool of page tables (4,608 frames; an install used
  537), 2 MB for the flat view, 2 MB for the kernel's lists.
- **A first moment of about 36,000 pages.** The stand-in for history carries
  it inside its own program, and the partition for programs has 64 MB. So the
  npm image needs the real history with its disk.
- Saving after an install: 33,500 pages. With the 30 to 50 ms for each
  megabyte of 18.1 the world stands still for 4 to 6.5 s. Nine of ten of these
  pages are free by then. If the world kernel could tell history which pages
  are free, it would be about half a second.
- The processor of the harness (`-cpu max`) fits. AVX stays off as in the bench.
- Node needs memory that is writable and runnable at once. MAP allows it.

## 7. What git and Python will need

**Since then all of this was built, except the network:** [tools.md](tools.md).

Tried once with the programs of this machine, in a scratch seed.

- **git 2.43, local use, works**: init, add, commit, diff, branch, merge, clone
  of a folder, fsck, gc. It only asks for `setitimer` (refused, does no harm).
  Over the network it needs `http://` places and the `reads` of 10.1; not tried.
- **Python 3.12** starts, runs programs and threads. Missing: `unlinkat`
  (`shutil.rmtree`), `epoll_wait` (`asyncio`), `flock`, the `fcntl` locks 6
  and 7 (sqlite), `chown`, `setsid`, the calls for extended attributes
  (`shutil.copy2`), the folder `/dev/shm` (`multiprocessing`), `bind`, `listen`
  and `accept4` on 127.0.0.1 (servers), `mremap` and `close_range` (only speed).

## 8. Not done, not tested

- Node on our own kernel (done since: W03). A world with several places of the real door.
- `sendmsg`: a Node program cannot hand an open connection to its child.
- `fs.watch`: inotify is refused whole (8.4). (Built since: [tools.md](tools.md).)
- The put-back tests of N20 use one moment per run.
- `cp -p` of BusyBox says that it cannot keep the owner: `chown` is refused. (Built since.)
- `docs/build-notes/world-requests.md` was not changed. Two requests in it are
  done now: `files::places_changed`, and `utimensat` in the group `Beside`.
