# Build notes: bash, git, Python, the usual commands, and a project with React

The programs that a coding agent uses every day, unchanged, in a world.
Written on 27 December 2026 against `docs/first-version.md`.

## 0. Read this first

1. **bash 5.2, git 2.43, Python 3.12, curl 8.5, jq 1.7, GNU make 4.3 and the
   usual commands work**, in the test bench on Linux and on our own kernel in
   QEMU: `python3 bench/run.py W04`. The usual commands are the real ones of
   Ubuntu: GNU coreutils, find, grep, sed, awk, tar, diff and patch, `ps`, `top`,
   `pgrep` and `pkill`, `lsof`, `fuser`, `netstat` and `ss`, `rg`, `sqlite3`,
   `openssl`, a small Perl, `zip`, `xz` and others. Five long scripts
   print what they print on Linux, byte for byte. In the bench they do so also
   when the world is put back to a moment in the middle of them, and with
   shaken spaces: `python3 world/tests/process.py --dev --all`.
2. **They go on after a power cut.** In W04 the power fails while one script
   makes 60 commits and a Python program writes 300 rows into a database. After
   the next start both go on by themselves. Every commit and every row is there
   once, and `git fsck` and the database find nothing wrong.
3. **The agent's commands run in bash** when the world has it, else in the
   shell of BusyBox (8.8 of the contract).
4. The files come from Ubuntu 24.04, unchanged: `python3 seed/fetch_dev.py`
   makes `seed/dev`, 238 MB, with Node and npm in it, too (40 MB of packages).
5. **A real project works**, in the test bench: React 19, TypeScript 5 and
   Vite 7. `npm ci`, the type check and the build give the same output and the
   same files as on Linux, byte for byte. The development server runs, and when
   the agent changes a file the browser is told and gets the new page. All of
   this goes on after the world was put back: `python3 world/tests/project.py`.
6. All 153 Linux calls that [../next/linux-programs.md](../next/linux-programs.md)
   asks for before the first public release are built, and 24 more. Named pipes
   are still refused.
7. There is no network yet. `git clone` works from a folder, not from a
   server, and `pip install` only from files that are in the world.

## 1. Commands

```
python3 seed/fetch.py                            # BusyBox
python3 seed/fetch_npm.py                        # Node and npm
python3 seed/fetch_dev.py                        # bash, git, Python, the usual commands and what they need: seed/dev
python3 world/build.py
python3 world/tests/process.py                   # C programs of our own: calls one by one, about 40 s
python3 world/tests/process.py --dev --all       # these programs: plain, 5 put-backs, shaken; about 15 minutes
python3 world/tests/project.py --record          # once: the 69 packages of the React project, 16 MB
python3 world/tests/project.py                   # that project on Linux and in a world, about 45 s
python3 tools/build.py dev-slice                 # the image out/dev-slice/, world 0 with 1 GB
python3 bench/run.py W04                         # on our own kernel, about 90 s
```

By hand: `out/world/worldhost --mb 1024 --run 'python3 --version' seed/dev`.

## 2. What is here

| File | What it is |
|---|---|
| `seed/fetch_dev.py` | builds `seed/dev`. Every package has its SHA-256 in the file; anything else is refused |
| `seed/LICENCES` | also names every file of `seed/dev`, and which sources must be shipped with an image |
| `images/dev.json` | the disk of `dev-slice` |
| `bench/tests/w04_git_python.py` | W04 |
| `world/tests/dev/*.sh`, `*.txt` | the five scripts, and what Linux prints. `gnu.sh` is the one of the usual commands: about 200 of them, one after the other. `process.py --dev --write` writes the texts anew; without it a difference is a failure |
| `world/tests/process/{names,locks,groups,rings,waits,shared,watch}.c` | the new calls one by one, against Linux |
| `world/tests/process/called.c` | what a process is called, and what `/proc/PID/{comm,stat,status}` tell. A program is called by the end of the path that started it: for a link the name of the link, for a script its own. So `ps` in a world shows `node` and `npm`, and not twice the file behind them |
| `world/tests/process/datagrams.c` | datagrams (UDP) between programs of a world, call by call, against Linux |
| `world/tests/project.py`, `world/tests/project/` | the React project: its files, its list of packages with their sums, and a program that plays the browser |
| `world/worldsys/src/files/names.rs` | names in the tree: links, owners, rights, `unlinkat`, `renameat2` |
| `world/worldsys/src/files/locks.rs` | `flock`, and the locks of `fcntl`, of both kinds |
| `world/worldsys/src/files/watch.rs` | `inotify` |
| `world/worldsys/src/dgram.rs` | datagram sockets |
| `world/worldsys/src/files/nets.rs` | `/proc/net/{tcp,udp,unix}`: the sockets of the world, for `netstat`, `ss`, `lsof` and `fuser` |
| `world/worldsys/src/proc/groups.rs` | process groups, sessions, users, `nice`, `waitid` |
| `world/worldsys/src/proc/timers.rs` | clocks that ring: `alarm`, `setitimer`, `timer_create` |

## 3. What was built or changed

**76 calls beside the lists of 8.4.** The contract names them by the program
that asked for them. Each does its work in full. What it does not do is refused
and counted in `/proc/pilot/refused`: a named pipe, a user other than 0, two
names changed for each other, clocks of processor time.

**Locks (`locks.rs`).** Three kinds, as on Linux: `flock` belongs to the open
file, the old record locks to the process, the newer ones (`F_OFD_SETLK`) to the
open file. SQLite and git need them. All are in world memory, so they are in
every moment. A circle of waiting processes is found (`EDEADLK`).

**Words in shared memory (`mem::shared_place`).** A `futex` in memory that
several processes share is now one word for all of them. Before, each process
waited on its own, and Python's `multiprocessing` hung. If a process ends while
it holds a lock in shared memory, the next one is told so, as on Linux.

**One waiting for many files (`pipes.rs`).** `poll`, `ppoll`, `select`,
`pselect6` and `epoll_wait` ask the same function. A wait that a put-back cuts
goes on for the rest of its time.

**Datagrams (`dgram.rs`).** `python3 -m http.server` did not start. It asks the
C library which of its addresses comes first, and the C library finds that out
with a datagram socket, which a world did not have. Now programs of one world
can send each other datagrams, as they could already make connections.

**The usual commands are GNU's, not BusyBox's.** An agent writes commands for
Ubuntu: `grep -P`, `ps aux`, `pkill -f`, `find -printf`, `nohup SERVER &`. The
BusyBox of Ubuntu has none of these, and it has no `nohup` at all: a server that
was started with it was simply not there, and the error had gone to `/dev/null`.
The shell of BusyBox also runs its own commands, whatever `PATH` says, so `/bin/sh`
is dash now, as on Ubuntu. BusyBox stays for what is not in the list (`vi`,
`ping`, `wget` and others), and in a world without `seed/dev` it does everything.

**More of `/proc`.** These tools look at the system through it: the threads of a
process (`PID/task`), `statm`, `cgroup`, `mountinfo`, `vmstat`, and the sockets in
`/proc/net`. A number of `nice` is kept and told, but it does not change who runs.

**`echo x > /dev/stdout`.** It opens the file of the step's output once more,
and that emptied it: everything the command had printed was gone. The file only
grows now, whatever a program asks for when it opens it.

**The tool `write` makes the folders** on the way to a file, as agents expect.

**Watching files (`watch.rs`).** Whatever changes a file tells those who watch
it or its folder, in the order of Linux 6.18: `watch.c` compares 144
events one by one. What the agent's tool `write` does is told, too. So a server
under `node --watch` starts anew when the agent changes its file (check i of
`python3 world/test.py N20`), and Vite sends the new page to the browser.

**Three small libraries of the C library** (librt, libutil, libresolv) are in
`seed/npm` now. Node does not name them, but the native part of rollup does,
and with it every project with Vite.

## 4. Numbers

The same script, once each. Seconds.

| Script | Linux | Bench | Our own kernel in QEMU, without hardware help |
|---|---|---|---|
| `bash.sh` | 0.9 | 1.7 | 1.4 |
| `git.sh`, 120,000 kernel calls | 0.5 | 6.4 | 7.2 |
| `python.sh`, 126,000 kernel calls | 1.8 | 7.3 | 18.2 |

The React project, in the bench only: `npm ci` 13 s (Linux 1.4 s), type check 5 s
(0.7 s), build 14 s (0.9 s).

These are not promises. The bench pays 20 microseconds for each kernel call,
and QEMU without hardware help translates every instruction. How fast this is
on a real processor is not known yet.

One thing is known: **reading the clock is the most frequent call by far.** In
the build with Vite it is 118,060 of 129,481 Linux calls. Linux answers it
without a call. The plan for that is in
[../next/linux-programs.md](../next/linux-programs.md), 3.2.

## 5. Traps

- The Linux manual says that `FUTEX_REQUEUE` counts the woken threads only. The
  real kernel counts the moved ones, too.
- A signal of a timer that was set anew or deleted in the meantime does not
  come. Linux does this since 6.13. The count of rings that were missed is told
  when the signal is taken, not when it was sent.
- `chown` with an empty path answers `ENOENT`, not `ENOTDIR`.
- bash prints the process number when it says "Aborted". No test may compare it.
- Python makes compiled copies of its library (`.pyc`) at the first start in a
  new world. They are not in the seed, so the first start is slower.
- A file with two names is told to a watcher under the name by which it was
  opened last, not under the newest one. `readlink` of `/proc/PID/fd/N` shows
  that name, too.
- Linux answers `utimensat` that changes neither time with 0, also when the
  file is not there. And a list of a removed folder is `ENOENT`, not empty.

## 6. Not done, not tested

- Named pipes: `mkfifo` is refused.
- The React project on our own kernel.
- `/proc/1`: process 1 is not there, and `pstree` shows it as `?`.
- `ss` and `lsof` see no address of version 6, and `ip` is not in the list: a
  world has no network cards.
- `strace`, `gdb`, `man`, and languages other than English: there are no texts
  and no locales for them.
- Handing an open file to another process through a socket (`sendmsg` with
  more than bytes): refused and counted.
- git over the network. The programs for it are not in `seed/dev`, because they
  need another build of libcurl.
- curl with `https://`: there is no list of certificates in `seed/dev`, and no
  way out of a world yet.
- pip with a server, a package with a compiled part, and gcc.
- Some of the special files that [../next/linux-programs.md](../next/linux-programs.md)
  lists for the first public release (`coredump_filter`, `personality`, `uid_map`,
  `ns/pid`, and all of `/sys`). None of these programs needs them.
- KVM, a real PC, Windows, a Mac.
