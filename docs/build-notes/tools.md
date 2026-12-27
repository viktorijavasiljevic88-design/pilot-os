# Build notes: bash, git and Python

The programs that a coding agent uses every day, unchanged, in a world.
Written on 27 December 2026 against `docs/first-version.md`.

## 0. Read this first

1. **bash 5.2, git 2.43 and Python 3.12 work**, in the test bench on Linux and
   on our own kernel in QEMU: `python3 bench/run.py W04`. Three long scripts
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
   makes `seed/dev`, 187 MB, with Node and npm in it, too.
5. Of the 153 Linux calls that [../next/linux-programs.md](../next/linux-programs.md)
   asks for before the first public release, 149 are built. The four that are
   missing belong together: they watch files (`inotify`).
6. There is no network yet. `git clone` works from a folder, not from a
   server, and `pip install` only from files that are in the world.

## 1. Commands

```
python3 seed/fetch.py                            # BusyBox
python3 seed/fetch_npm.py                        # Node and npm
python3 seed/fetch_dev.py                        # bash, git, Python and what they need: seed/dev
python3 world/build.py
python3 world/tests/process.py                   # C programs of our own: calls one by one, about 40 s
python3 world/tests/process.py --dev --all       # bash, git, Python: plain, 5 put-backs, shaken; about 9 minutes
python3 tools/build.py dev-slice                 # the image out/dev-slice/, world 0 with 1 GB
python3 bench/run.py W04                         # on our own kernel, 67 s
```

By hand: `out/world/worldhost --mb 1024 --run 'python3 --version' seed/dev`.

## 2. What is here

| File | What it is |
|---|---|
| `seed/fetch_dev.py` | builds `seed/dev`. Every package has its SHA-256 in the file; anything else is refused |
| `seed/LICENCES` | also names every file of `seed/dev`, and which sources must be shipped with an image |
| `images/dev.json` | the disk of `dev-slice` |
| `bench/tests/w04_git_python.py` | W04 |
| `world/tests/dev/*.sh`, `*.txt` | the three scripts, and what Linux prints. `process.py --dev --write` writes the texts anew; without it a difference is a failure |
| `world/tests/process/{names,locks,groups,rings,waits,shared}.c` | the new calls one by one, against Linux |
| `world/worldsys/src/files/names.rs` | names in the tree: links, owners, rights, `unlinkat`, `renameat2` |
| `world/worldsys/src/files/locks.rs` | `flock`, and the locks of `fcntl`, of both kinds |
| `world/worldsys/src/proc/groups.rs` | process groups, sessions, users, `waitid` |
| `world/worldsys/src/proc/timers.rs` | clocks that ring: `alarm`, `setitimer`, `timer_create` |

## 3. What was built or changed

**69 calls beside the lists of 8.4.** The contract names them by the program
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

**`echo x > /dev/stdout`.** It opens the file of the step's output once more,
and that emptied it: everything the command had printed was gone. The file only
grows now, whatever a program asks for when it opens it.

**The tool `write` makes the folders** on the way to a file, as agents expect.

## 4. Numbers

The same script, once each. Seconds.

| Script | Linux | Bench | Our own kernel in QEMU, without hardware help |
|---|---|---|---|
| `bash.sh` | 0.9 | 1.7 | 1.4 |
| `git.sh`, 120,000 kernel calls | 0.5 | 6.4 | 7.2 |
| `python.sh`, 121,000 kernel calls | 1.8 | 7.3 | 18.2 |

These are not promises. The bench pays 20 microseconds for each kernel call,
and QEMU without hardware help translates every instruction. How fast this is
on a real processor is not known yet.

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

## 6. Not done, not tested

- `inotify`. `node --watch`, `tail -f` of GNU and most development servers want
  it. Named pipes: `mkfifo` is refused.
- Handing an open file to another process through a socket (`sendmsg` with
  more than bytes): refused and counted.
- git over the network. The programs for it are not in `seed/dev`, because they
  need one more library.
- pip with a server, a package with a compiled part, gcc and make.
- The special files that [../next/linux-programs.md](../next/linux-programs.md)
  lists for the first public release (`/proc/self/cgroup`, `mountinfo`, `statm`
  and others). None of the three programs asked for them.
- KVM, a real PC, Windows, a Mac.
