# Pilot OS: Linux programs after version 1

*Pilot OS is a working name. This is a plan, written on 24 December 2026 while version 1 was being built. Facts: [research.md](../research.md) and [research-2.md](../research-2.md). Version 1: [first-version.md](../first-version.md). The stages and the build workflows N0a to N18: [road.md](road.md). World copies, the cost of one Linux call and the benchmark rows: [speed.md](speed.md).*

**What this file decides**

- The promise about Linux programs, in words that a test can prove.
- Engine 1, our own Linux layer: five rungs A to E. For each rung the programs, the Linux calls by name, the special files, the pass rule and the known traps.
- What the world kernel must become, in order: more processors, time through a vDSO page, the futex path, signals with AVX, files that load from disk, tables for namespaces.
- A trial with gVisor's kernel, with a time limit and a rule that ends it.
- Engine 2, the Linux guest: the new kernel object, its rules, its tests and the machines it needs.
- What works on machines that cannot run a guest.
- What version 1 must change so that this plan stays possible. The requests are in [changes-to-v1.md](changes-to-v1.md); section 9 names them. Nothing in version 1's files was changed.

**What it leaves open**

- The door for `https` names and for long requests. That is workflow N3 of road.md.
- The speed of one Linux call. Its steps, targets and tests are in speed.md, section 5. This file adds only what futex, fork and signals need.
- The owner's decisions. They are in [decisions-for-the-owner.md](decisions-for-the-owner.md); section 10 names them. And every number marked "estimate".
- The numbers of kernel calls, events and messages. One list for all plan files is in road.md, section 8.

**How to read it.** `(research-2, Linux programs, finding 2)` points into research-2.md. "Checker" is the second agent that tried to refute each finding; where it corrected something, its text is used. "Measured here" means a small test run for this plan on 24 December 2026; section 2.2 says how. "The checker of this plan" is the agent that attacked this file on the same day; its tests are named where they changed the plan. "Opened" means a source read on that day. An estimate is our own guess and is never quoted in public. Where this file defines a test more exactly than road.md, this text holds (road.md says so itself).

| Word | Meaning |
|---|---|
| Linux call | a system call that a Linux program makes, such as `openat` |
| world kernel | the ordinary program `worldsys` inside a world that answers Linux calls (first-version, section 8) |
| refused | the world kernel answers -38, "not implemented", and counts the call in `/proc/pilot/refused` |
| engine 1 | our own Linux layer: the world kernel |
| engine 2 | a real Linux kernel that runs as a guest inside a world |
| rung | one step of engine 1, with its own list of programs and calls |
| monitor | the ordinary program inside a world that starts a guest and plays its devices |
| hardware virtualization | the processor feature that lets a guest kernel run directly: Intel VT-x or AMD-V |
| nested paging | the part of that feature that gives the guest its own second layer of page tables: Intel EPT, AMD NPT |

Contents: 1 The promise, 2 Engine 1 as a ladder, 3 What the world kernel must become, 4 The gVisor trial, 5 Engine 2: the Linux guest, 6 Machines without a guest, 7 New languages and runtimes, 8 Table of software classes, 9 What this file asks of version 1, 10 Decisions for the owner and open questions, Appendix.

## 1. The promise

This is the sentence we want to be able to say. It may be said in public only as far as its tests have passed (claims.md, entries 2.10 and 2.38).

**Pilot OS runs unmodified x86-64 Linux programs from a tested list. The list is published, every program on it is compared with real Linux on every release, and the list grows with every release. Software that needs a real Linux kernel is planned to run in a real Linux kernel, as a guest inside a world, on machines whose processor allows it. We do not promise that every Linux program runs.**

The second half has a condition that is not met yet. The guest needs new code in our kernel, and the floor's line limit is fixed. By today's estimates that code does not fit next to everything else that asks for room (section 5.2; road.md, question Q3). Workflow N0b and step H0 count. The first build is for Intel processors only: on a PC with an AMD processor there is no guest until a second back end is built.

Why not more: no project has reached all Linux calls on a kernel that is not Linux. gVisor lists 228 calls as fully supported and 68 as partly supported after eight years. Linux itself answers 370 of the 386 entries in its table. Microsoft gave up translating calls and put a real Linux kernel into a virtual machine (research-2, Linux programs, findings 5 and 8).

Why this is still worth building: everyday tools need a small part of Linux. Eight developer workloads together made 156 different calls. Twelve test programs still passed when 93 of those calls were switched off (research-2, Linux programs, findings 1 and 2). Section 2.2 repeats that test from the other side for this plan.

**Speed.** A Linux layer does not make Linux programs faster than Linux. The kernel's share of processor time in real jobs was 7% to 35%, so even a kernel that took no time would give 1.1 to 1.5 times. gVisor, an existing layer, ran real jobs 2 to 4 times slower than Linux (research-2, Linux programs, checker's added facts). Our target is "at most 1.5 times the time of Linux on the listed jobs". The research has two views of it: the checker of the Linux topic calls it a fair target for a first release, and the checker of the speed topic says that no comparable system stands behind even 1.4 and that it should be treated as a hope (research-2, Linux programs, checker's remark 4; speed, checker's remark on point 5). speed.md, 5.5, gives our own estimate for the first release: 1.5 to 2.5 times for `npm ci` with its save. We publish the measured ratio, also where we lose.

**What will never be complete on our own layer** (research-2, Linux programs, recommendation; the checker agreed with the list):

- Linux kernel modules.
- NVIDIA's driver and CUDA.
- eBPF programs and tools such as bpftrace.
- KVM for virtual machines inside.
- Docker's full network and storage stack: packet filter rules, bridges, virtual network pairs, layered file systems.
- File systems that live in the Linux kernel, such as btrfs, ZFS and NFS.
- Full io_uring, perf and the corners of ptrace.
- The hundreds of files under `/proc` and `/sys` and the device control codes that rare packages read. One study found 224 calls, 208 control codes and hundreds of such files in use on every Ubuntu installation (research-2, Linux programs, finding 7, from search summaries).
- New calls that every Linux release adds.
- Exact timing and behaviour that copies Linux's bugs.
- 32-bit programs (first-version, 18.1; our own limit, not from the research).

Engine 2 is the answer for five of the first six lines, on machines that have hardware virtualization. The sixth, KVM inside, is never offered: rule 2 of section 5.1 forbids guests inside guests. File systems that need a server outside, such as NFS, do not work in the guest either, because the guest's network reaches only the listed places (section 5.3). For the rest the answer is: the program is not on the list, and the public text says so.

## 2. Engine 1: our own Linux layer, as a ladder

### 2.1 The rules of every rung

1. **A rung is a list of programs, not a number of calls.** A program is on the public list when its test passes on our kernel. The number of calls is a weak measure (research-2, Linux programs, finding 5).
2. **Three answers only.** A call works as on Linux, or it is refused, or it answers the Linux error for "this feature is absent" where the lists below say so. No call answers "done" without doing its work. Faking `munmap`, `fdatasync`, `flock` or `unlinkat` passed a short test and is not safe (research-2, Linux programs, finding 2). **The exceptions are listed by name, each with its reason, and there are no others:** (a) `fsync`, `fdatasync`, `sync`, `syncfs` and `msync`: what they mean here is said in section 3.5, because the unit of safety is the moment and not the file; (b) the options in the tables of each rung that say "answers 0" or "write without effect", such as the keep-alive options of a socket and a new limit in `prlimit64`: they change nothing that a program in a world can observe; (c) `madvise` hints that the tables name.

   **Rule 2a. A call that cannot report an error is never refused.** From rung B on, a call whose C function has no way to return an error must work: `alarm`, `pause`, `sync`, `umask`, `sched_yield`, `time`, and the family of `getpid` (`getpid getppid gettid getuid geteuid getgid getegid getpgrp`). A program cannot notice that such a call was refused, so it goes on with a wrong value. Measured by the checker of this plan: with `alarm` and the timer calls refused, `timeout 1 sleep 3` ended with code 0 after 3.0 s, where Linux ends it with 124 after 1.0 s. Version 1 found the same with `umask` (first-version, 8.5). For every call on a "stay refused" list, the list names the program that was run without it and the check that showed no harm.

3. **A group is added whole or refused whole.** With `io_uring_setup` working and `io_uring_enter` missing, Node breaks. With `pkey_alloc` working and `pkey_mprotect` missing, Chromium breaks (same finding).
4. **Build by measured need.** A call is added when a program on the next rung asks for it and the test fails or the files differ without it. `/proc/pilot/refused` and `/proc/pilot/missing` (changes-to-v1.md, CH-14) show what was asked.
5. **The pass rule is the one of T20:** same exit code, same output and the same list of files with kind, rights, link target and SHA-256 as on Linux with the same program files. An exit code alone proves nothing. Measured here: Codex ended with code 0 and had not written its file (section 2.2). **Each script names the paths that are compared.** Some files differ between two runs on Linux itself: git's index file holds the inode number and the change time of each file (measured by the checker of this plan: the same git script run twice gave 40 of 41 equal files; `.git/index` differed). So `progs.py linux` runs every script twice and refuses a script whose two Linux runs differ in what it compares.
6. **glibc first.** The programs come from Ubuntu 24.04 packages, built on glibc 2.39, not from a small test system. A layer tested only with the smaller musl library misses what glibc programs do (research-2, Linux programs, finding 12).
7. **Three places to run.** `linux`: the reference run on the test host. `host`: the world kernel in worldhost (first-version, 15.4), fast, for building. `image`: our kernel in QEMU. A rung has passed when `image` equals `linux`. Under software emulation programs ran 26 to 39 times slower in an earlier test of this project, and that was before our own layer's cost: one Linux call took 8.6 to 11.6 millionths of a second there against 0.07 to 0.09 on Linux (first-version, 17.1). So in emulation time is not part of any pass rule until T19 and T20 have been timed there. Until then a test in emulation has a wide limit of 200 times the Linux time (our own number, to catch a hang, not to judge speed), and a test that fails only by time is run again once before it counts (research-2, Linux programs, checker's remark 5).
8. **Every list has a broken build.** As in first-version 15.8, each rung names world kernel features `bad_...` that remove one call. The rung's test must then fail at the named check.
9. **The refused counter is part of the result.** After a rung's tests, `/proc/pilot/refused` may show only calls from that rung's "stay refused" list. This is the rule that road.md's test R2 uses. ("No call that Linux answered" could not hold: version 1 itself keeps `clone3`, `rseq` and the io_uring calls refused, and Linux answers them.)
10. **A list is frozen only after its own scripts have run against it.** Every script of a rung runs on Linux under `refuse.py` with that rung's list, and under rule 9, before the list is called final. The first list of rung B was written from six light programs and two agent turns and could not run rung B's own scripts (section 2.2). This gate is part of workflow N0a of road.md.

**The files.** One root file tree is made from a pinned list of Ubuntu 24.04 packages with their SHA-256 sums: `images/ubuntu-24.04.lock`. The tool `tools/rootfs.py` unpacks them into `seed/ubuntu/`. The same tree is the seed of the world and the root of the reference run on Linux. So "the same program files" is true byte for byte.

**Licences and size of that tree.** A tree made from Ubuntu packages holds many programs under GPL-2.0 and GPL-3.0 (bash, coreutils, tar, gcc, git). first-version, rule 5, names only BusyBox, the C library, libgcc, Node and npm, and test T22 refuses a seed file that `seed/LICENCES` does not name. So:

- `tools/rootfs.py` writes `seed/LICENCES` from the lock file, one line per file with its package and licence, and fetches the source package of every package into `out/sources/`. The rule for release images is request L-08 of changes-to-v1.md.
- The tree is large: for rung B several hundred MB to a few GB (the trees measured in section 3.5). A release file may have at most 2 GiB (road.md, R7). So the Ubuntu tree is a second part of the release, next to the small system image.
- Whether we ship that second part, with the licence texts and sources that come with it, or the user's computer builds it from Ubuntu's own servers with `tools/rootfs.py`, is the owner's decision 28. A lawyer reads it together with the guest's GPL part (section 5.6). Open: pinned package versions must stay fetchable for years; whether Ubuntu's servers keep them was not checked.

**The commands** (new tools, none of them in the floor):

```
python3 tools/rootfs.py images/ubuntu-24.04.lock seed/ubuntu     make the root tree
python3 bench/progs.py linux B     run every script of rung B on Linux, inside seed/ubuntu, as user 0, in /root/w, twice
python3 bench/progs.py host  B     the same on the world kernel in worldhost
python3 bench/progs.py image B     the same in QEMU through the agent port, then `back`, then once more
python3 bench/progs.py diff  B     passes only if NAME.code, NAME.out and NAME.files are byte-equal in all runs (NAME.files lists the paths that NAME.sh names)
python3 bench/progs.py broken B    every bad_ build of the rung must fail at its named check
python3 bench/refuse.py LIST -- CMD   on Linux: run CMD with every call outside LIST answering -38 (Appendix B)
```

Each script lies in `bench/progs/RUNG/NAME.sh` and must give the same bytes on every run: fixed dates (`SOURCE_DATE_EPOCH=1`), fixed names, sorted output, no process numbers in the output. `NAME.files` is the list, as in T20, of the files under `/root/w` that the script names for comparing; by default all of them.

**The reference Linux for rungs A and B** is started the way a world of those rungs looks: without the vDSO page, without XSAVE (so no AVX) and with one processor. The tests of section 2.2 ran with all three present, so they do not show how programs behave without them. (The kernel options `vdso=0` and `noxsave` and a virtual machine with one processor should give this; that is our own knowledge and is checked in N0a.)

**Speed** is not measured here a second time. The rows B6 to B11 and B15 of the benchmark set (speed.md, 8.3) and the tests S1 to S3 that run on every change (speed.md, 5.6) are the speed check of the Linux layer. They run on a machine with hardware virtualization, with Linux on the same machine as the baseline (research-2, Linux programs, checker's remark 4).

### 2.2 What was measured for this plan

The research switched calls off one at a time. For this plan the test was turned around: **every call that is not on a list was refused, all at once**, with a seccomp filter (a Linux feature that catches calls). This is the method of first-version 17.1. All of it ran on Linux 6.18 with Ubuntu 24.04 programs, on a shared machine with 4 processors. It shows which calls must exist. It does not show that our own versions of them behave right.

| List | Calls | What passed with all other calls refused |
|---|---|---|
| version 1, must work | 55 | bash pipeline; `npm --version`. Failed: Node with a child program, Python, git, gcc |
| version 1, must and may | 82 | also git and gcc. Failed: Node with a child program, Python |
| rung B as first written | 125 | the six light programs of the research test (bash, Node with a child, npm, Python with SQLite, a thread and a child, git init and commit, gcc compile and run); a Go program; a Rust program; rustc; Java hello; **one full turn with one tool call of Claude Code 2.1.358 and of Codex CLI 0.180.0** against a test model on the same machine. Failed: `go build`, headless Chromium |
| rung B plus `capset fallocate mkdirat ppoll sendmsg` | 130 | all 12 programs of the research test, headless Chromium (started with `--no-sandbox`) included |
| rung C as first written | 178 | all 12 programs and both agent turns |
| rung B as corrected (checker of this plan) | 140 of the 153 | The first list could not run rung B's own scripts. With GNU tools the script of first-version, Appendix B, stopped at its second line: `mkdir -p` asks `fchdir` and printed "Function not implemented". `python3 -m venv` failed on `listxattr`. `chmod +x`, `cp -r`, `tar x`, `ln`, `find`, `install` and `tsc --outDir` failed on `fchmodat`, `mkdirat`, `creat`, `linkat`, `symlinkat` or `fchdir`. With 15 calls added (`fchdir symlinkat linkat fchmodat mkdirat creat fchownat fstatfs inotify_init` and the six calls that read extended attributes) all of these passed and the script printed the right 111 bytes. The first of these was run again for this file: same result. The other 13 calls of rung B's 153 were added by reasoning and not yet run under the filter (section 2.4) |

The agent turns in detail (the research's task "Create hello.txt with the text OK", its test model, a placeholder key, each agent's own sandbox off):

- With the 125 calls both agents ended with code 0, made two model calls and wrote `hello.txt` with `OK`. The tree of files in the agent's home (kind, rights, path) was the same as in a run without the filter.
- Calls they asked for and that were refused without harm: `rseq` (54 times by Codex, once by Claude Code), `clone3`, `epoll_pwait2`, `close_range`.
- With `ftruncate`, `fchmod` and the inotify calls refused, Claude Code still ended with code 0 and wrote the file. But `ftruncate` had failed 7 times and `fchmod` 5 times, and the folder that its file watcher makes was missing from its home. Only the file list showed it.
- With `flock` and `ftruncate` refused, Codex stopped at start: "Function not implemented (os error 38)".
- With only `setsid` refused, Codex ended with code 0 after two model calls and had **not** written the file. With only `renameat2` or only `setpgid` refused it passed.
- Codex with its own sandbox on (`--sandbox workspace-write`) passed on plain Linux. Under the rung C list it ended with code 0 and had not written the file. It asks for `mount`, `pivot_root`, `umount2`, `seccomp`, `fork` and a `clone` with five namespace flags. That is rung D.
- The two requests of one Claude Code turn were about 50,000 and 50,500 bytes long, those of Codex about 37,600 and 37,900. Version 1's door takes requests up to 60,000 bytes (first-version, 18.1). A small tool call adds about 500 bytes, so the limit is passed when tool results add about 9,500 bytes: one file of 10 kB read by the agent is enough.
- Claude Code itself made 70 different calls in that turn and Codex 82. Claude Code maps 168 MB of its program file in one `mmap` at a fixed address, and reserves 32 GiB without access rights and 4 GiB and 1 GiB with the no-reserve flag. It asks the kernel with `prctl(PR_SET_MDWE)` to refuse memory that is writable and runnable at once, for itself. It passed the same when that call answered -22 or did nothing, and it never asked for such memory in this turn.

Calls that the 12 programs asked for under the rung C list and that were refused without harm: `rseq` 11 times, `clone3` 5, `io_uring_setup` 3, `pkey_alloc` 2, `unshare` 1, `pidfd_open` 1, `landlock_create_ruleset` 1. Under the 130-call list also `setpriority` 58, `memfd_create` 50, `fstatfs` 44, `sched_setaffinity` 2, `inotify_init` 2, `creat` 2 and four more, once each. So Chromium's page test passes without `memfd_create`. The research names its other way: files in `/dev/shm` (research-2, Linux programs, checker's remark 6).

Limits of these tests: short programs; one machine; the control codes inside `ioctl`, `prctl` and `fcntl`, the socket kinds and the special files were not restricted; the Chromium run used the research machine's launcher. The machine had a vDSO page, AVX-512 and 4 processors; rungs A and B have none of the three. The checker of this plan took the vDSO page away from Node, Java, Python, git, npm and a Go program: they then made only `clock_gettime`, `gettimeofday`, `time` and `clock_getres` as real calls, which are all on rung B's list (`java Hello` alone made 5,612 `clock_gettime` calls). The two agents and the rung's scripts were not tried that way, and nothing was tried without AVX. One agent run failed first because another job on the shared machine used the same network port; with other ports it passed. The scripts are in the scratch folder `plan-linux-programs` of this session, which may be cleared. Appendix B holds the filter tool so that the test can be made again. Workflow N0a of road.md copies the scripts into the repository.

### 2.3 Rung A: version 1

- **Programs:** the BusyBox shell with its tools; Node 22 with npm 10 (first-version, 1 and Appendix C).
- **Calls that must work (55):** the list of first-version 8.4. In full in Appendix A.
- **May be refused at first (27), must stay refused (4):** as in first-version 8.4. The four are `clone3`, `io_uring_setup`, `io_uring_enter`, `rseq`.
- **Special files:** first-version 8.6.
- **Pass rule:** T19 and T20.
- **Traps:** first-version 8.5.

Nothing here changes rung A. Section 9 asks for small additions that keep the way open.

### 2.4 Rung B: the first public release

This is test R2 and the agent part of R3 of road.md, and the work of workflow N2.

**Programs that must run unmodified and pass**

| Test | Program, from Ubuntu 24.04 unless said | Script, in short |
|---|---|---|
| UB1 | bash 5.2 with GNU coreutils, findutils, sed, mawk, tar, gzip, diffutils | the script of first-version Appendix B run by `/bin/bash`, plus `find`, `xargs`, `diff`, `sort`, `tar c` and `tar x`, `cp -r`, `chmod +x`, `chown -R`, `ln`, `install`, `mkfifo`, `ls -l`, `sync` and `timeout 1 sleep 3` (which must end with 124) on a tree of 200 files |
| UB2 | git 2.43 | `git init`, add, commit with `-c commit.gpgsign=false`, branch, merge, `git clone http://git.test/demo.git` from a place, `git gc`, `git fsck`, `git log --oneline \| wc -l`. Compared: the outputs of `git ls-files -s`, `git rev-parse HEAD` and `git fsck`, and the work tree. Not compared: `.git/index` and the other files under `.git` (rule 5) |
| UB3 | Python 3 with pip (3.13 on the research machine) | `python3 -m venv v`; `v/bin/pip install --no-compile` of one pure-Python package and one package with a compiled part, from a mirror place; a script that uses SQLite, a thread and a child program |
| UB4 | gcc 13.3, make 4.3, binutils | a C program of three files and a C++ file, built by `make -j2`, then run |
| UB5 | Node 22, npm 10 (the files of first-version Appendix C) | `npm install esbuild typescript` from the mirror; `npx tsc`; a script with a worker thread and `execSync` |
| UB6 | Claude Code 2.1.358, glibc build | `claude -p "Create hello.txt with the text OK, then show it" --output-format json --allowedTools Write`, with `ANTHROPIC_BASE_URL` set to the place of the test model, a placeholder in `ANTHROPIC_AUTH_TOKEN` and `CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC=1` |
| UB7 | Codex CLI 0.180.0, static build | `codex exec --skip-git-repo-check --dangerously-bypass-approvals-and-sandbox "Create hello.txt with the text OK, then show it"`, with a provider in `~/.codex/config.toml`: `base_url`, `env_key`, `wire_api = "responses"` |
| UB8 | `sigtest`, our own C program, built once on Linux, dynamic and static | section 3.4 |
| UB9 | `fstest.sh`, our own script | delete a file that is open and go on reading it; rename over a file while another program reads it; hard and symbolic links; `flock` and record locks between two programs; a sparse file of 1 GB with one byte written; a file mapped as shared by two programs |
| UB10 | one program built with Rattle on Linux (section 7). It is built once, on a Linux machine with AVX2 and at least 16 GiB of memory; the build machine of this project has 15 GiB, so not there | run it; compare the output |

UB6 and UB7 are tests A1 and A2 of [any-ai.md](any-ai.md), section 10, which is the one place where the agent tests are defined: the task, the options, the pass rule and the hosts each agent may ask for. road.md's test R3 points there too. This file adds one check to their pass rule, in place of rule 5, because the agents' output and file names carry session numbers and dates: the list of kind, rights and path of all files in the agent's home, with those numbers and dates replaced by a mark, equals the one from Linux. Codex runs with `--dangerously-bypass-approvals-and-sandbox`. The option `--sandbox workspace-write`, which the research used on Linux, switches Codex's own sandbox on and needs rung D (measured here, section 2.2). The gate uses exactly the two versions named; a newer version joins the list by its own run. The runs of section 2.2 used the shorter task without "then show it". The agent programs are fetched by the test from the npm mirror. Whether they may lie inside our image is the owner's decision 14 in decisions-for-the-owner.md.

**Calls added, by name.** Rung B has 153 calls today: the 55 of rung A and these 98. The list is not final before the gate of rule 10 has passed.

- The 27 that version 1 may refuse at first: `access bind brk capget clock_getres getegid geteuid getgid getgroups getppid getsockname gettid getuid lseek prctl prlimit64 pwritev readlinkat recvmsg sched_getaffinity sendfile sendto set_robust_list set_tid_address statfs statx time`.
- The 19 that first-version 8.4 lists as "needed later": `accept4 faccessat2 fadvise64 fchown fdatasync fsync getpeername getpgrp getrusage link listen lstat open pwrite64 shutdown socketpair stat sysinfo writev`.
- 15 that the research traces of git, Python with pip, the C build and npm with esbuild and TypeScript show and version 1's list lacks: `dup dup3 epoll_wait mremap nanosleep pselect6 sched_yield setitimer setresgid setresuid sigaltstack tgkill unlinkat utimensat waitid` (research-2, Linux programs, finding 1, trace summaries).
- 9 from the agent turns (measured here): `fchmod flock ftruncate inotify_add_watch inotify_init1 inotify_rm_watch renameat2 setpgid setsid`. The turns fail or change their files without `flock`, `ftruncate`, `fchmod`, the inotify group and `setsid`. `setpgid` belongs to the same group as `setsid`, and `renameat2` is a thin second form of `rename`; both were asked for.
- 15 that the rung's own scripts need (measured by the checker of this plan, section 2.2): `fchdir symlinkat linkat fchmodat mkdirat creat fchownat fstatfs`; `inotify_init`, so that the inotify group is whole (rule 3); and the six calls that read extended attributes, `listxattr llistxattr flistxattr getxattr lgetxattr fgetxattr`, which answer "no attributes". The research's own traces of shell tools and of pip hold most of them.
- 13 added by rule and not yet run under the filter. By rule 2a: `alarm`, `pause`, `sync`, and with `alarm` the whole timer group `timer_create timer_settime timer_gettime timer_delete timer_getoverrun` (the tool `timeout` uses it). For owners of files: `chown lchown`, which like `fchownat` always succeed for user 0 until rung C checks rights; GNU tar and `cp -a` restore owners and failed without them. For named pipes: `mknodat`, for pipes only. With `sync`: `syncfs` and `msync` (section 3.5).

**Built so far (27 December 2026):** all 153, and 24 calls more. Missing are named pipes from `mknodat`, and some of the special files below (`cgroup`, `mountinfo`, `statm` and those of `/dev` are there). bash, git, Python and the usual GNU tools pass our own scripts, not yet UB1 to UB3 as they stand above. A project with React, TypeScript and Vite gives the same files as on Linux: [../build-notes/tools.md](../build-notes/tools.md).

**Stay refused on rung B.** For each: who asked for it and passed without it.

| Call | Run without it | Check that showed no harm |
|---|---|---|
| `clone3 rseq io_uring_setup io_uring_enter` | as in version 1 (first-version, 8.4): Node and npm | T20's file list |
| `epoll_pwait2` | the two agent turns | the agents' file lists (section 2.2) |
| `fanotify_init pidfd_open pidfd_send_signal` | the 12 research programs | their outputs |
| `copy_file_range openat2 fchmodat2 fsetxattr` | GNU `cp`, `tar`, `chmod`, `install` in the checker's runs | the script's 111 bytes and the file list |

`listxattr` stood on this list in the first draft, "asked for and passed without it". That was true for the agent turns and false for `python3 -m venv`. A call stays on this list only as long as every script of the rung passes rule 5 without it.

**Control codes and kinds that must work** (from the traces of these programs):

| Call | Must work on rung B |
|---|---|
| `clone` | thread: `VM FS FILES SIGHAND THREAD SYSVSEM SETTLS PARENT_SETTID CHILD_CLEARTID`; the same without the last two (Go) and with `DETACHED` (musl, Codex); child: `CHILD_CLEARTID CHILD_SETTID` with SIGCHLD; `VM VFORK` with SIGCHLD |
| `futex` | WAIT, WAKE, WAIT_BITSET; each also with PRIVATE; WAIT_BITSET with CLOCK_REALTIME. These are all seven forms seen in eleven traces (research-2, Linux programs, checker's added facts) |
| `ioctl` | FIONBIO, FIONREAD, FIOCLEX; TCGETS, TIOCGWINSZ, TIOCGPGRP and TIOCGPTN answer "not a terminal" on pipes and files. Python asked TCGETS 3,582 times in one pip run |
| `fcntl` | F_GETFD F_SETFD F_GETFL F_SETFL F_DUPFD F_DUPFD_CLOEXEC F_SETLK F_GETLK F_GETPIPE_SZ. Codex set 800 record locks in one turn |
| `prctl` | PR_SET_NAME, PR_GET_NAME, PR_SET_PDEATHSIG; PR_SET_VMA may answer -22; PR_GET_MDWE answers 0 and PR_SET_MDWE answers -22, as Linux before 6.3 does. Claude Code passed with that answer (section 2.2) |
| `madvise` | DONTNEED (must give zeros), FREE, DONTFORK, DOFORK, WILLNEED, NORMAL, NOHUGEPAGE, POPULATE_READ, POPULATE_WRITE (all seen in the Claude Code turn). WIPEONFORK answers -22 until it really wipes |
| `socket` | AF_UNIX stream, with `bind`, `listen`, `accept4`, `connect`, `socketpair`; AF_INET stream to a place and to 127.0.0.1; AF_INET datagrams between programs of the world (first-version.md, 8.7). Every other family answers -97 (CH-13) |
| `setsockopt` | TCP_NODELAY, SO_KEEPALIVE, TCP_KEEPIDLE, TCP_KEEPINTVL, TCP_KEEPCNT, TCP_USER_TIMEOUT answer 0; `getsockopt` SO_ERROR works |
| `prlimit64` | RLIMIT_STACK, RLIMIT_NOFILE, RLIMIT_NPROC, RLIMIT_AS: read, and write without effect (a listed exception of rule 2) |
| `mmap` without an address | the world kernel places the mapping top down below the stack, as Linux does. Programs and their checkers rely on where memory lands (research-2, Linux programs, recommendation, point 1). UB3 and UB8 show it |

**Special files added**

| Path | Content |
|---|---|
| `/proc/self/cgroup` | `0::/` |
| `/proc/self/mountinfo` | one line each for `/`, `/proc`, `/sys`, `/dev`, `/dev/shm`, `/tmp` in Linux's format; no control group line |
| `/proc/self/statm`, `/proc/self/fd` as a folder to list, `/proc/self/coredump_filter`, `/proc/self/personality` (`00000000`), `/proc/self/uid_map` (`0 0 4294967295`), `/proc/self/ns/pid` as a link | as on Linux |
| `/proc/sys/vm/overcommit_memory` | `1` (CH-12). The reference Linux must be set to the same value, or programs that print a warning about it, as Redis does, give other output |
| `/proc/sys/vm/mmap_min_addr`, `/proc/sys/kernel/arch` | `65536`, `x86_64` |
| `/sys/devices/system/cpu/online` | `0`, later `0-N` |
| `/sys/kernel/mm/transparent_hugepage/enabled`, `hpage_pmd_size` | `always madvise [never]`, `2097152` |
| `/dev/fd`, `/dev/stdin`, `/dev/stdout`, `/dev/stderr` | links into `/proc/self/fd` |
| `/dev/shm`, `/tmp`, `/run`, `/var/tmp` | folders |

Left out on purpose: every file under `/sys/fs/cgroup`, `/sys/fs/selinux`, `/proc/version_signature`, `/proc/sys/fs/binfmt_misc/WSLInterop`. About a third of the special files that the tools touched are absent inside gVisor, the control group files among them, and all 12 programs pass there (research-2, Linux programs, checker's added facts).

**Broken builds:** `bad_flock` (UB7 must fail at start), `bad_setsid` (UB7: no `hello.txt`), `bad_ftruncate` (UB6: the file lists differ), `bad_sigstack` (UB8 fails). The first three were seen to fail this way on Linux (section 2.2).

**Traps known from the research and from section 2.2**

- An agent can end with code 0 and have done nothing. Three of five agents did so without a permission option (research-2, any AI, checker's added facts).
- The agents try other hosts. Claude Code asked api.anthropic.com four times without the switch above. Codex asked github.com, api.github.com, chatgpt.com and ab.chatgpt.com in the run measured here and still finished (also research-2, any AI, finding 2). The door refuses them; the test lists them.
- Program size: 326 MB (Claude Code) and 317 MB plus a helper of 59 MB (Codex) (research-2, any AI, finding 7). Starting them needs file pages used in place (first-version, 8.1) and section 3.5.
- git: signing of commits must be off in the test. On the research machine a signing helper needed the network (research-2, Linux programs, finding 4). `git clone` over HTTP sends a POST to `/git-upload-pack`. first-version has a field for exactly this: a POST whose path ends with an entry of `reads` is a read (10.1, T12 (c)). So the git test place lists `/git-upload-pack` under `reads` and keeps sending closed.
- pip, cargo, go and git ask for `https` by default. Each has a setting for a plain address or for another server (checked on the build machine for pip, git and go by the checker of road.md: `--index-url` with `--trusted-host`, `url.*.insteadOf`, `GOPROXY` with `GOINSECURE`; cargo was not checked). The tests use mirror places with plain addresses and these settings, as T20 does for npm, and the image ships the settings. Names with `https` are a separate later item (any-ai.md, step VB1) and no test of this rung waits for them.
- Version 1's traps stay: `umask`, `sleep`, memory that is writable and runnable, reserved memory that costs nothing (first-version, 8.5).

**Cost.** No trusted lines: the world kernel is not part of the floor. Time: the research estimates 4 to 8 weeks for common glibc tools once processes, memory and files exist, and the checker calls that a lower bound, because the anchor project answers calls inside its kernel and tested musl programs only (research-2, Linux programs, recommendation and checker's remark 3). Memory: all files of the world are in memory until section 3.5 is built, so a world for rung B needs about 4 GB and the host about 8 GB (estimate from the tree sizes in 3.5).

**Drop rule** (road.md, N2): a program that does not pass is left off the list. Only git, Python, the C build, Node and one agent program can hold the release.

### 2.5 Rung C: the everyday tools

This is the "wider programs list" of stage 3 in road.md (workflows N10 and N11).

**Programs that must run unmodified and pass**

| Test | Program | Script, in short |
|---|---|---|
| UC1 | the 12 programs of the research test (research-2, Linux programs, finding 2) | the checker's script, unchanged |
| UC2 | Rust 1.97 with cargo | `cargo build` of a program with one dependency from a mirror place; run it |
| UC3 | Go (1.27 on the research machine) | `go build` with an empty build cache, with a C part so that gcc runs; run it |
| UC4 | OpenJDK 21 | `javac Hello.java`; `java Hello` |
| UC5 | Redis and PostgreSQL 16 | `chown -R postgres DIR`; start both; write 1,000 rows; stop cleanly; start; count the rows. PostgreSQL runs as the user `postgres`, because it refuses to run as user 0. Compared: the output only, because a database folder holds times and numbers that differ between two Linux runs (our own knowledge; rule 5's double run shows it). Run once with each setting of `fsync` (section 3.5), with the time printed |
| UC6 | the same on Pilot OS with a power cut | write rows in three steps; kill QEMU during the third; start again. Pass: every row of a step whose result the agent has seen is there (the rule of T10), and both servers answer |
| UC7 | Chromium through Playwright, started with `--no-sandbox` | the research page test: JavaScript, canvas, WebAssembly, a worker, a screenshot. Pass: the page's own result says `"ok":true` and the picture has the right size. The picture's bytes are not compared |
| UC8 | shell tools with Ruby, PHP, Perl and Bun | the research's "shell tools" workload |
| UC9 | a small local model on the processor | llama.cpp with a tiny model file writes 48 tokens (research-2, any AI, finding 11) |
| UC10 | `script -qc 'tty; stty size' /dev/null` | a pseudo terminal works |
| UC11 | rows B6 to B11 and B15 of speed.md, measured with this rung's world kernel | the targets of speed.md 8.3; the ratio to Linux is published for every row |

**Calls added, by name.** Rung C has 188 calls today: the 153 of rung B and these 35.

| Group | Calls | Why |
|---|---|---|
| measured here | `capset fallocate ppoll sendmsg` | with these and `mkdirat` (now on rung B) added to the first rung B list, `go build` and Chromium pass (section 2.2) |
| file calls | `renameat copy_file_range close_range sync_file_range` | traces of cargo, Go, Java, PostgreSQL, Chromium, shell tools |
| user and group | `getresuid getresgid setuid setgid setreuid setregid setgroups setfsuid setfsgid` | a second user for PostgreSQL; from this rung files have owners and rights are checked, and `chown`, `lchown`, `fchown` and `fchownat` change real owners |
| priority | `getpriority setpriority sched_setaffinity sched_getparam sched_getscheduler sched_setscheduler sched_get_priority_max sched_get_priority_min` | Chromium asked `setpriority` 58 times; answers come from a table |
| System V shared memory | `shmget shmat shmdt shmctl` | PostgreSQL |
| signals as a file | `signalfd4` | PostgreSQL |
| sockets | `accept epoll_create epoll_pwait2` | PostgreSQL, Redis, Claude Code (224 calls in one turn on Linux) |
| memory as a file | `memfd_create`, with the `fcntl` codes F_ADD_SEALS and F_GET_SEALS | Chromium: 27 calls and 59 seals for one page |
| musl's way to make a child | `fork` | Codex's own copy of bubblewrap uses it (section 2.2); so does every program built on musl |

Extended attributes on this rung: the six reading calls of rung B go on answering "no attributes". The calls that set or remove attributes (`setxattr lsetxattr fsetxattr removexattr lremovexattr fremovexattr`) are one group and stay refused whole.

Of the 156 calls in the research's union, 125 are in rung B and 139 in rung C. The other 17 are `restart_syscall`, which is Linux's own way to go on after a signal and not a call of ours, and 16 that stay refused or wait for rung D: `clone3 rseq io_uring_setup io_uring_enter pkey_alloc pkey_mprotect landlock_create_ruleset fanotify_init pidfd_open pidfd_send_signal openat2 seccomp unshare setns chroot mount`.

A note on numbers. The research says that about 80 of the 156 calls need real work (63 so that the short test passes, 16 more because faking is unsafe). That is the least for twelve short programs. Our pass rule compares the files of longer jobs, so rung C has 188 calls. Most of the added ones are small: they answer from a table or are a second form of a call that exists.

**Sockets and the network on rung C:** Unix sockets that pass open files (`sendmsg` and `recvmsg` with rights; Chromium did so 68 times for one page); TCP and UDP on 127.0.0.1 and `::1` inside the world; a netlink socket that answers two questions, "list the interfaces" and "list the addresses", with `lo` and one more interface. Node's `os.networkInterfaces()` throws an error when netlink is missing (measured here). The second netlink kind, for device events, answers -97.

**Pseudo terminals.** `/dev/ptmx`, `/dev/pts`, the terminal control codes (TCGETS, TCSETS and its two sisters, TIOCGWINSZ, TIOCSWINSZ, TIOCSCTTY, TIOCGPGRP, TIOCSPGRP, TIOCGPTN, TIOCSPTLCK, TIOCNOTTY), line editing, and Ctrl-C as a signal. No research trace used one, because every traced program ran without a terminal. They are on this rung by our own judgement: tools that agents drive (ssh, tmux, test runners, `docker run -t` later) ask for them. Test UC10.

**Special files added**

| Path | For |
|---|---|
| `/proc/stat`, `/proc/cgroups`, `/proc/self/smaps`, `/proc/self/oom_score_adj` (takes a write), `/proc/PID/task/` with `TID/status` | Java, PostgreSQL, Chromium (77 reads of a thread's status for one page) |
| `/proc/sys/kernel/cap_last_cap`, `/proc/sys/net/core/somaxconn` | PostgreSQL's helper, Redis |
| `/sys/devices/system/cpu/possible`, `present`, `kernel_max` | Java, Chromium |
| `/sys/devices/system/clocksource/clocksource0/current_clocksource` (`tsc`) | Redis |
| `/dev/shm/NAME` files; `/dev/ptmx`, `/dev/pts/N` | PostgreSQL (22 opens), Chromium; terminals |
| fonts and their settings: the packages `fonts-liberation`, `fonts-dejavu-core`, `fontconfig-config` in the root tree | Chromium opened font files and settings 205 times (research-2, Linux programs, finding 10) |

May stay absent, as inside gVisor: the processor frequency and capacity files, `/sys/kernel/mm/hugepages`, `/proc/sys/fs/inotify/max_user_watches`, `/sys/bus/pci`, `/dev/dri`.

**Broken builds:** `bad_fdpass` (UC7 fails), `bad_shm` (UC5 fails), `bad_netlink` (a Node script that lists interfaces fails), `bad_chown` (`chown` answers 0 and changes nothing: UC5's PostgreSQL refuses its data folder). `bad_sigctx` belongs to rung B, where its named check is check 2 of `sigtest` (UB8). That UC4 would fail on it too is our guess: the research did not measure whether Java's handler changes the saved state.

**Traps known from the research**

- Java takes deliberate faults: 1 for `java Hello`, 5 to 6 for `javac` plus `java`. That its handler then changes the saved processor state is our own knowledge of such run-times; the research's checker says it was not measured (finding 12, check). It reserves 3.3 GiB at a fixed address and reads `/proc/cpuinfo` (research-2, Linux programs, findings 3 and 12).
- Go sent itself 4,293 SIGURG signals in one build, made 1,297 threads, and tried to start 1,027 programs of which 595 were failed searches for a file. So a failed path lookup must be cheap (finding 1).
- cargo used `flock` 25 times, `statx` 540 times and `sigaltstack` 177 times (finding 12).
- PostgreSQL made 1,039 `fsync` calls in a tiny run (finding 12). Section 3.5 says what `fsync` means here.
- Chromium reserves 1,380 GiB in one call, plus pools of 32 and 16 GiB, and marks 512 MiB as readable, writable and runnable under a protection key. So the pkey group must be refused whole. It used 83 processes and threads and 27,664 calls for one page. It asks for the processor time of a thread with a real `clock_gettime` call: without that call the page test failed in 5 of 8 runs (findings 2, 3 and 10).
- Chromium refuses its own sandbox as user 0 (finding 1). On this rung it runs with `--no-sandbox`. The world is the wall, and the public text says that the browser's own sandbox is off.
- A headed Chromium tried to reach www.google.com five times while it loaded a local file (checker's added facts). The door will see such traffic.
- Builds with the address or thread checker of gcc map 14 TiB and 32 TiB of writable memory at fixed addresses, up to 0x7a0000000000 (finding 3). They need the rules of CH-12.
- Bun reserves 1 GiB that is readable, writable and runnable (finding 3).

**Cost.** No trusted lines for the calls. The speed targets need floor work, counted in section 3. Time, per group of tests:

| Tests | Estimate | What it rests on |
|---|---|---|
| UC1 and UC7, headless Chromium | 4 to 8 more weeks, as a lower bound | the research's estimate; its anchor did it on one processor and on a Linux host (research-2, Linux programs, recommendation and checker's remark 3) |
| UC2 to UC4, Rust, Go and Java | about as much again | our own guess; no measured history |
| UC5 and UC6, two databases, with users, rights and owners | about as much again | our own guess. After four years Asterinas lists neither Chromium nor PostgreSQL (finding 6) |
| UC8 to UC10 and the clock page: more shell tools, a local model, pseudo terminals | about as much again | our own guess |

So rung C is more likely four to eight months of work than four to eight weeks. The first group that is finished replaces these guesses. Each group has a check after 8 weeks of work: if it has not passed, its programs stay off the list and the next group starts.

**Drop rule.** A program that does not pass after its calls are in stays off the list and is named in the limits page. For speed the rule of speed.md 5.5 holds: above 2 times the time of Linux for `npm ci`, the release note opens with that limit. We add: work on rung D then stops until the ratio is under 2.

### 2.6 Rung D: namespaces and call filters

Namespaces give a program a private view of process numbers, mounts, users or the network. A call filter (seccomp) lets a program forbid calls for itself and its children. Sandboxes inside the world are built from these two.

**Programs that must run unmodified and pass**

| Test | Program | Pass |
|---|---|---|
| UD1 | bubblewrap: `bwrap --ro-bind / / --dev /dev --proc /proc --unshare-user --unshare-pid --unshare-net --unshare-ipc --unshare-uts /bin/echo ok` | prints `ok`; inside, `/proc` shows only its own processes |
| UD2 | Chromium started as an ordinary user without `--no-sandbox` | the page `chrome://sandbox` says "You are adequately sandboxed", with PID namespaces, network namespaces and the Seccomp-BPF sandbox at Yes; the page test UC7 passes. This text was seen inside gVisor (research-2, Linux programs, checker's added facts) |
| UD3 | Codex with `--sandbox workspace-write`; Claude Code with its sandbox on (it needs bubblewrap and socat) | the file is written in the work folder; a write outside is refused with the agent's own message |
| UD4 | `podman load` of an Alpine image from an archive file in the seed, then `podman run --network=none alpine echo ok`, as an ordinary user, with plain-copy storage. The image is not pulled from the internet, so that anybody can repeat the test with the same bytes | prints `ok` |

**Calls added:** `unshare setns chroot pivot_root mount umount2 seccomp sethostname setdomainname openat2 execveat`, and `mknodat` for device nodes too; the `clone` flags NEWNS, NEWUTS, NEWIPC, NEWUSER, NEWPID, NEWNET; real meaning for `capget`, `capset` and the `prctl` codes PR_SET_NO_NEW_PRIVS, PR_SET_SECCOMP, PR_CAPBSET_READ, PR_CAPBSET_DROP, PR_CAP_AMBIENT, PR_SET_DUMPABLE, PR_SET_SECUREBITS. The bubblewrap that ships with Codex made 55 different calls, among them one `clone` with six namespace flags, 45 `mount` calls, two `pivot_root` and `capset` (research-2, any AI, finding 7; its trace was read again here).

**Special files added:** `/proc/PID/uid_map`, `gid_map` and `setgroups` that take writes; `/proc/PID/ns/` with six links; `/proc/sys/kernel/overflowuid` and `overflowgid`; the folders `/proc/irq`, `/proc/bus`, `/proc/sys` and the file `/proc/kcore`, which bubblewrap covers; mounts of the kinds `proc`, `sysfs`, `tmpfs`, `devpts`, bind and remount.

**Traps.** Chromium's sandbox installs one real filter of 666 instructions and makes three probe calls with an empty filter that must fail the way Linux fails them. It wants all threads to take the filter at once (TSYNC). A forbidden call must arrive as the signal SIGSYS with the right details. Asterinas reached Podman after about four years (research-2, Linux programs, finding 1 as corrected, finding 10, recommendation).

**Cost.** The research estimates 3 to 6 months "and never finished", and its checker reads such estimates as lower bounds. No trusted lines.

**This rung may be skipped.** If the trial of section 4 ends with yes, gVisor's kernel supplies UD1 to UD3, and UD4 if it passes there; our own world kernel stays at rung C plus speed. Decide after the trial, not before.

**Drop rule.** If UD1 and UD2 do not pass within 3 months of work, stop. Three months is the low end of the research's estimate, so stopping is the likely end of this rung, and the plan counts on it: sandboxes then come from the wide mode of section 4 or from engine 2, and the limits page says that the agents' own sandboxes and Chromium's sandbox are off on our own layer.

### 2.7 Rung E: the long tail

Aim at 200 to 250 calls and accept that it will not grow to 386 (research-2, Linux programs, finding 5). The order comes from what users' programs ask for: the counters of refused calls and missing files, and stub tests in the way of the Loupe tool (finding 7). Likely next groups: `timerfd`, `readv` and `preadv`, `recvmmsg` and `sendmmsg`, `mincore`, `msync`, `mlock`, `membarrier`, `getcpu`, System V semaphores and message queues, real extended attributes, a part of `ptrace` for gdb and strace, the pidfd group, protection keys together with section 3.4.

Refused for good on engine 1: the io_uring group, `bpf`, `perf_event_open`, `userfaultfd`, the module calls, `kexec`, swap and quota calls. gVisor keeps io_uring off by default. The traced everyday tools asked for `io_uring_setup` three times and passed without it, and none of them asked for any of the other calls on this list (research-2, Linux programs, findings 1 and 6; section 2.2).

**Pass rule.** Each new program gets a script in `bench/progs/E/` and enters the public list when it passes.

**Drop rule.** A program that needs a call from the "for good" list goes to engine 2, and the list says so.

### 2.8 The rungs in one table

| Rung | When (road.md) | Programs | Calls | Trusted lines | Test | Dropped when |
|---|---|---|---|---|---|---|
| A | stage 1 | BusyBox shell, npm | 55 | 0 | T19, T20 | first-version 15.1 |
| B | stage 2, N2 | git, Python with pip, C build, Node's children, two agent programs | 153, not yet frozen | 0 | UB1 to UB10 | a program stays off the list; only five can hold the release |
| C | stage 3, N10 and N11 | Go, Rust, Java, databases, headless Chromium without its sandbox | 188 | 0 for the calls; section 3 and speed.md for speed | UC1 to UC11 | a program stays off the list |
| D | after the trial of section 4 | bubblewrap, Chromium's sandbox, the agents' own sandboxes, rootless Podman | about 200 | 0 | UD1 to UD4 | 3 months without UD1 and UD2; this is the expected end |
| E | always | by measured need | 200 to 250 | 0 | one script per program | the program needs a call that is refused for good |

## 3. What the world kernel must become

Version 1's world kernel is one thread on one processor. It keeps all files in memory, gives programs no vDSO page and no AVX. That is right for 55 calls. This section says what changes, in which order, what each change costs in the floor, and which test proves it.

| Change | Needed for | Floor work (trusted lines, estimates) | Section |
|---|---|---|---|
| Exact signals, without AVX | rung B | none | 3.4 |
| Tables per thread | rung B code, rung D use | none | 3.6 |
| Time through a vDSO page | rung C speed | 0 to 20 | 3.2 |
| AVX | programs that otherwise stop with an illegal instruction: Rattle tools, local models, parts of rung C | 100 to 200 (road.md, N10) | 3.4 |
| Cost of one call: the futex path | rung C speed | 130 to 250 (speed.md, 5.4), and about 60 for one call of ours | 3.3 |
| More processors, more contexts | rung C speed | 500 to 900 (road.md, N11) | 3.1 |
| Files loaded from disk | worlds bigger than memory; saves RAM, makes no program run that did not run | kernel 400 to 600, history 300 to 500; the design is still open | 3.5 |

The floor may have 12,000 lines in all, and each part has its own limit (first-version, 14.1). These limits are fixed. Workflow N0b of road.md counts what is free. By today's estimates the wishes of all plan files do not fit together; the one table and the order in which they get room are in road.md, question Q3. This table is in that order: what costs few trusted lines and makes programs run comes first, what saves memory comes later, the guest of section 5 last. Each section says what happens without it. Changing the order is the owner's decision 15.

### 3.1 More than one thread, more than one processor

**Why.** Correct programs need neither: version 1 runs any number of Linux threads on one processor, in turns of at most 10 ms. Speed needs both. One Go build made 1,297 threads, one Chromium page 83 processes and threads (research-2, Linux programs, findings 1 and 10).

**Built in this order**

1. **Processors for the floor.** The kernel starts the other processors and puts one lock around itself (first-version, 18.2). Each processor runs the scheduler of first-version 7.2. Worlds still have one context each, so two worlds, or a world and its copies, can run at the same time. This is also the first step of speed.md (5.4, change 8). F12 must stop every processor: the keyboard interrupt sends a message to the others.
2. **Contexts.** A world gets up to 8 contexts. A context is what version 1 calls "the registers of a world's one context": a `WorldRegs` and the Linux thread it has entered. Proposal for the calls, from the free numbers 20 to 31:

   ```rust
   pub const START: u64 = 21;        // worlds: start context n (1 to 7) with the registers at ptr; STATE if it runs
   pub const KICK: u64 = 22;         // worlds: context n comes back from ENTER (with TIMEUP) or from WAIT
   pub const KICKED: u64 = 1 << 35;  // event for WAIT: another context of my world kicked me
   ```

   Number 20 is taken by the call `ZERO` that speed.md proposes. Bit 61 is not free for `KICKED`: it is the last `fresh` bit, the room for one more wire. The one list of numbers is in road.md, section 8.

   A moment then holds all register sets: `regs` in the MOMENT record already carries its own length. PAUSE stops every context. TAKE and PUT handle all sets (or SNAP and COPY, once world copies are built: speed.md, 2.4). LOOK names the context that broke. When UNMAP, CLEAR or a MAP that replaces an entry changes a space, the kernel makes every other processor that is inside that space forget its cached entries before the call returns.
3. **The world kernel with one lock.** One world kernel thread per context. Each takes the lock when its ENTER comes back and gives it up before the next ENTER or WAIT. Linux threads then compute side by side, and Linux calls are answered one at a time. On Linux the kernel's share of real jobs was 7% to 35% (research-2, Linux programs, checker's added facts). Our share will be larger, because one call costs at least ten times more here. So how much of the gain one lock gives is our own guess, and UP5 measures it.
4. **Split locks**, only if step 3 is measured as the limit: one lock per futex bucket, per process memory map, per file, and a run queue per context.

Programs see the count in `sched_getaffinity`, `/proc/cpuinfo` and `/sys/devices/system/cpu/online`.

**Cost.** Trusted lines: 500 to 900 (the estimate of road.md, N11; our own split: 300 to 500 for step 1, 200 to 400 for step 2). Memory: one register set per context. No message between processors is needed for a Linux call, only to wake a sleeping thread, as on Linux. That matters: a message between two processors cost 24 to 176 millionths of a second on the research machine (research-2, speed, finding 11).

**Tests**

- UP1: every test of the rung with 1, 2 and 4 processors, 20 runs each. All runs give the same bytes. A race shows as one run that differs.
- UP2: T11 with a program of four threads that count in shared memory. After going back, all four go on from their saved values.
- UP3: one thread unmaps a page while a second thread reads it in a loop. The reader gets its fault within 10 ms. Broken build `bad_shoot` (other processors are not told): the reader goes on reading.
- UP4: T04 and T07 with 4 processors: markers unchanged; the counters of all contexts stand still after F12.
- UP5, with hardware virtualization only: four threads that only compute finish at least 3 times sooner with 4 contexts than with 1 (the 3 is an estimate).

**Dropped when** the kernel's part does not fit into the free lines. Then worlds keep one context, several worlds run side by side, and the limits page says that the threads of one world take turns.

### 3.2 Time through a vDSO page

On Linux a program reads the clock without a call: a small piece of kernel code, the vDSO, is mapped into every program. Seven of eight traced workloads made no real clock call at all (research-2, Linux programs, finding 12).

**Why version 1 leaves it out** (first-version, 8.5, gives the fact, the reasons are our reading): every clock read then passes the world kernel, which owns the world's clock and must make it go on from its last value after a put back (first-version, 8.2). That is one moving part less while moments are being proven. glibc and musl work without the page. The price is one full trip per clock read: about 16,400 in one `npm install`.

**When it comes back:** with rung C, in stage 3. This is the one answer for both files: speed.md lists it as change 3 of its call path (5.4) and no longer puts it into the first public release. It must be there for rung C: Go, Java and Chromium read the clock all the time. **Measured since (27 December 2026):** in `vite build` of a small React project, 118,060 of 129,481 Linux calls read the clock. So the page would help web projects on rung B already, and it is worth trying earlier. Rung B is built and tested without it; that its programs pass without the page was tried for six of them (section 2.2) and not yet for the two agents.

**How**

1. The world kernel must know how fast the processor's time counter runs and what it showed at kernel time zero. Two ways. Without any trusted line, as speed.md counts it: the world kernel reads the counter around two TIME calls and works the rate out, and reads the "steady counter" flag from the processor itself. Or one new kernel call for everyone from the free numbers 6 to 15, `CLOCK = 6`, which answers the kernel's own rate in rax (0 if the counter is not steady) and the counter's value at time zero in rdx: about 20 trusted lines (estimate). The first way is built first. The call is added only if the page and the kernel's timers drift apart by more than 1 millionth of a second in 10 ms (our own limit).
2. The world kernel keeps two world pages. The code page is a tiny shared object named `linux-vdso.so.1` with the functions `__vdso_clock_gettime`, `__vdso_gettimeofday`, `__vdso_time`, `__vdso_clock_getres` and `__vdso_getcpu`, each with the version name `LINUX_2.6`. Those are the names in the vDSO of Linux 6.18 (measured here; it also has `__vdso_getrandom`, which we leave out). The data page holds a change counter, the two numbers that turn ticks into nanoseconds, and the start values of the clocks.
3. At program start the world kernel maps both pages into the space and sets the start value `AT_SYSINFO_EHDR`.
4. A function reads the change counter, reads the time counter, computes, and reads the change counter again. If it is odd or has changed, it starts over.
5. The page answers the wall clock, the steady clock, the clock that counts stopped time and their coarse forms. Every other clock, such as the processor time of one thread, stays a real call. Chromium asks for that one, and without it the page test failed in 5 of 8 runs (research-2, Linux programs, finding 2).
6. **After a put back** the world kernel finds the rate and the start value again and writes new values into the data page before any thread runs. No thread can run earlier: PUT empties all spaces (first-version, section 7). The steady clock must go on from a value that no thread has seen yet. The world kernel cannot know that value by itself: a thread reads the page without asking, at any instant of its ENTER. And "one ENTER lasts at most 10 ms" is true only as our kernel's timer counts: when Pilot OS is itself a virtual machine, the host can take the processor away in the middle of an ENTER while the time counter runs on. So no fixed allowance is safe. The floor gives the exact instant instead: history writes into `WorldInfo` the kernel time at which the state was frozen (`saved_at`, a field of ABI 2: speed.md, 2.9). Every thread had stopped before that instant. The world kernel sets the steady clock to its value at `saved_at`. This costs no change in version 1.
7. The wall clock shows the PC's time, so it jumps forward after a put back, as on a laptop that was closed. The steady clock stands still while the world is stopped.
8. If the counter is not steady, the world kernel leaves the page out and programs make real calls, as in version 1. QEMU's software emulation does not offer the steady-counter flag (measured here: `invtsc` is off for `-cpu max` in QEMU 8.2.2), so the tests in emulation use a build switch that forces the page. **In a release** the page exists only on hosts that show the flag to Pilot OS. With hardware virtualization QEMU passes it on only when asked (our own knowledge, to be checked in N1), so the launcher of N1 asks for it where the host has it, and the list of hosts in the release says for each whether clock reads are calls or not.

**Tests.** UV1: a program with 8 threads reads three clocks 1,000,000 times each. `/proc/pilot/refused` and the call counter show no clock call. No thread sees the steady clock go back, also across a `back` to a moment that is 30 s old, and also when QEMU is stopped for 200 ms in the middle of an ENTER (QMP `stop` and `cont`) right before the save. After that `back` the wall clock shows the present time. Broken build `bad_vdso_stale` (the data page is not written again after a put back): the steady clock goes back. UV2: the sleep check of first-version 8.5 still measures at least 1 s. UV3: UC3, UC4 and UC5 pass with the page (Go, Java and Node read the page in their own ways).

**Dropped when** a listed program fails only with the page. Then the page is off for that program by a list in the world kernel.

### 3.3 The futex path and the cost of one call

`futex` is how threads wait for each other. It is the most frequent call: 54% of the 833,115 calls of one warm `npm ci` (research-2, speed, finding 11).

**The path in version 1.** The program's `syscall` enters the kernel. ENTER comes back in the world kernel. The world kernel answers and calls ENTER again. That is two kernel entries, two changes of page tables, and two saves and two loads of the floating-point state for each Linux call (first-version, 7 and 7.3). The only measured time is from software emulation, 8.6 to 11.6 millionths of a second, and says nothing about a real processor (first-version, 17.1).

**For comparison** (research-2, speed, finding 11; Linux programs, finding 4): one simple call on Linux 0.07 to 0.09 millionths of a second; the best small kernel, seL4, 0.40 to 0.53 for a message there and back; gVisor in its default mode 2.6.

**Targets and steps are those of speed.md, section 5.** One call there and back in at most 1 millionth of a second (row B11); `npm ci` at most 1.5 times the time of Linux as the fair target, with the true ratio published (5.5). Its changes come in a fixed order, each after a measurement (5.4): answer the 27 calls properly and map ahead; write the timer less often; the vDSO page; tagged address spaces (PCID); leave the floating-point state in the processor when the same thread goes on; fixed answers for `getpid`; several processors. Together about 130 to 250 trusted lines by its estimates, without the processors. Two of these we checked from our side: the world kernel's target `x86_64-unknown-none` makes no SSE code (measured here: the compiler lists only `fxsr` for it), so the kernel may leave a thread's floating-point state alone; and with PCID on, TAKE, UNMAP and CLEAR must flush the tags themselves, or written pages are missed.

speed.md also says why futex cannot be answered inside the program: the world kernel is the scheduler. So the round trip must be cheap, and the world kernel's own part must be short.

**What this file adds**

1. **The futex table, in the world kernel only.** One hash table. The key is (process, address) for private futexes and (world page, offset) for shared ones. Shared memory is the same world page in two spaces, so the second key needs no extra work. A wake with nobody waiting returns after one look-up. Nothing is allocated on this path. The wait note of the restart rule stays (first-version, 8.2). No trusted lines.
2. **Forms beyond version 1's three** are added when a listed program asks: requeue, wake-op, the robust list at thread exit. None was seen in eleven traces (research-2, Linux programs, checker's added facts).
3. **One call to change rights in a range:** `PROTECT = 23` (worlds: space, address, pages, rights). For a fork the world kernel must take write access from every writable page of the parent. With MAP that is one entry per page, 256 per call. Linux forks a process with 1 GiB in use in 9 to 19 ms (research-2, speed, finding 5). Target: at most twice that. Estimate: 60 trusted lines. It is built only if test UF3 misses the target.
4. **A vfork child shares its parent's space** until it starts a program or ends. No table is copied. That is the research's point 6 and costs nothing here.
5. **With several contexts** (section 3.1) a wake must start a thread on another processor. That is the only place where a Linux call sends a message between processors.

This file asks for no Linux call to be answered inside the floor: Linux's rules stay out of the trusted part. speed.md keeps one small option open, fixed answers for `getpid` and `gettid`, for the case that a trace shows them hot.

**Tests.** Rows B8 and B11 and tests S1 to S3 of speed.md. UF1: 8 threads lock and unlock one mutex 1,000,000 times each and pass a token over a condition variable; the counts are exact; 20 runs with 4 processors. UF2: UF1 with a save and a put back every 50 ms; it still ends with the right counts. Broken build `bad_futex_note` (the wait note is dropped at a put back): UF2 hangs. UF3: a process with 1 GiB in use forks 100 times; the time per fork is printed next to Linux's.

**Dropped when** one call still costs more than 2 millionths of a second after the changes of speed.md. Then the number is published as it is, rung C keeps its list, and programs that live on calls are pointed to engine 2.

### 3.4 Signals with the full saved processor state, and AVX

A signal interrupts a program and runs its handler. Linux puts the interrupted state on the program's stack, and the handler may change it. Run-times rely on that. Measured in the research: Java takes deliberate faults, and Go interrupts its own threads thousands of times in one build (research-2, Linux programs, findings 1 and 12). That Java's handler changes the saved state and that V8 catches faults of WebAssembly code is our own knowledge; the research did not measure either.

**What must be exact.** The frame on the stack is Linux's `rt_sigframe`: the return address, the context with all registers, the signal's details, and the floating-point image. The stack is lowered by 128 bytes first and aligned. A second stack from `sigaltstack` is used when the handler asks for it. `rt_sigreturn` takes every register from the frame as the handler left it. A call that was interrupted goes on or ends with "interrupted", as the handler's flags say. A blocked signal waits and arrives once.

**Measured here on Linux 6.18** (a small C program): the context's flag word is 7 on a processor with XSAVE. The floating-point image starts with the 512 bytes of FXSAVE. Its bytes 464 to 511 then hold the number 0x46505853, the size of the image plus 4, the set of saved parts and the size of the image, and four more marker bytes follow the image. Without XSAVE the flag word is 6 and the image is the 512 bytes alone. Version 1 is in the second case: it switches XSAVE off, so programs see no AVX.

**What "no AVX" costs.** Programs that need AVX or AVX2 stop with an illegal-instruction signal; the Rattle tools need AVX2 (research-2, Linux programs, finding 11). Programs that choose at start, such as glibc's string functions, V8 and Java, take their slower paths; nothing was measured for that. A local model on the processor loses most: the research measured its 5 to 7 tokens per second on a processor with AVX-512 (research-2, any AI, checker's added facts).

**Sizes, measured here** (CPUID leaf 0xD of the research machine): the AVX part is 256 bytes at offset 576, so the image is 832 bytes. With AVX-512 it is 2,688 bytes, with protection keys 2,696. The AMX parts would make it 11,008; Linux keeps them off until a program asks, and so do we.

**What the frame needs so that AVX comes without a new format** (changes-to-v1.md, CH-02):

- The length of a `Frame` follows the ABI number of the world: 1,024 bytes in ABI 1, 2,048 with AVX (512 + 832 fit), 4,096 with AVX-512 (512 + 2,696 fit).
- The save area stays at byte 512. Its first 512 bytes stay the FXSAVE image, because the XSAVE image begins with exactly that.
- Bytes 192 to 511 stay zero in ABI 1: the world kernel does not use them, and the kernel does not look at them. The first later use is a word at 192 that names the saved parts. The structure in `crates/abi` needs no change for this; it has `zero: [u64; 40]` there already.
- The kernel takes a world's ABI number from history, which read it from the record. It never takes it from world page 0, which root can write.
- A world made under ABI 1 keeps its old world kernel in its memory. A newer kernel runs it with XSAVE switched off, so its programs still see no AVX and its frames stay right.
- `WorldRegs` grows in the same way. The MOMENT record carries the length of the registers (first-version, 18.2).

**Kernel work for AVX** (workflow N10; road.md estimates 100 to 200 trusted lines): switch XSAVE on with the parts x87, SSE and AVX; save and load with XSAVE and XRSTOR; clean the image before loading it, because root can write anything there. The 64-byte header may name only parts that are on and must be zero elsewhere, and MXCSR is cut as today. A bad image must come back as `EXC`. It must never fault inside the kernel. seL4 had exactly this class of fault: values from user level that the kernel loaded without cleaning stopped the kernel (seL4's CHANGES.md, release 17.0.0, opened).

**World kernel work:** the frame with the full image, the flag bit, the start value `AT_MINSIGSTKSZ` (11,952 on the research machine, because of AVX-512 and AMX), and the smallest size that `sigaltstack` accepts.

**Test UB8, `sigtest`.** One C file, built once on Linux, in a dynamic and a static form. It prints one line per check:

1. The layout it sees: the flag word, the marker numbers and sizes, the offset of the saved instruction pointer.
2. It reads from address 0 on purpose. The handler moves the saved instruction pointer past the faulting instruction and writes new values into the saved rax and xmm3 (and ymm3 in the AVX form). After the return the main code prints them.
3. A handler on a second stack prints whether its stack pointer lies in that stack.
4. A second thread sends 100,000 signals with `tgkill` while the first sits in `read` and later in `nanosleep`. It waits until each signal was handled before it sends the next, so the count of handled signals is exactly 100,000. (Without that wait the count cannot be compared: Linux merges plain signals that are still waiting, and of 100,000 sent it ran the handler 3,297, 2,124 and 9,593 times in three runs by the checker of this plan.) With the restart flag `read` goes on; without it it ends with "interrupted".
5. A signal is blocked, raised twice and unblocked. The handler runs once.

Pass: the same output as on Linux. The reference for the form without AVX is taken on the reference Linux of section 2.1, which runs without XSAVE. Broken builds: `bad_sigctx` (the handler's changes are thrown away): check 2 fails. `bad_sigstack`: check 3 fails. In the kernel, `bad_xsave_clean`: T04 with random images in the save area stops the PC.

**Dropped when:** signals are never dropped. AVX stays off if cleaning the image cannot be made safe within the free lines; then programs that need AVX stay off the list.

### 3.5 Files that live on disk and load on demand, and what `fsync` means

**The problem.** In version 1 all files are world pages in memory, loaded at start (first-version, 8.1, 8.6 and section 4). Sizes measured on the research machine, which carries more than a small set: the Node tree 718 MB, the Python tree 749 MB, the Rust tools 2,203 MB, Go 283 MB, Java 288 MB, gcc 155 MB, the shared libraries 1,134 MB. The two agent programs are 326 MB and 376 MB (research-2, any AI, finding 7). A world for rung C holds several GB of files before any program runs, and version 1 allows 8 GB per world.

**Decision: one store, bigger than memory. The design is open and is written after world copies exist (N4).** File bytes stay world pages. What changes is that a world page is either in memory or only on disk, in the page area of first-version 9.1. The floor loads it at its first touch. The world kernel sees nothing of this except time. Version 1 already leaves room for it: "every page has its own reference and sum, so it can be loaded at its first use" (first-version, 18.2). The whole world then lives on disk and memory is a copy of the part in use. KeyKOS saved whole running computers in this way (research.md, other systems, checker's additions).

Two other ways were weighed and not taken:

- A file service in the floor. File system code would be trusted, every file call would cross into the floor, and going back would need a second mechanism. gVisor removed such a detour and real workloads ran 12% shorter (research-2, speed, checker's added facts).
- A disk that the world owns, with a file system in the world kernel. Its blocks would be pages under another name, mapped twice.

**What is built, in outline**

- **Kernel.** A world page can be "not here". That is one more state in the tables of frames that world copies bring (speed.md, 2.3), next to "shared" and "all zero". When the world kernel or a Linux program touches such a page, the kernel stops that context and raises an event for history, a sister of the event `NOFRAME` there. Two calls from the numbers that version 1 keeps free for history: `FILL = 36` (world, page, ptr: here is its content) and `EVICT = 37` (world, page: take it out of memory; the kernel refuses if the page was written since the last save).
- **History.** It knows which pages are in memory. When memory is short it takes pages out. Only a page that is unchanged since the last saved moment can go, because then the disk holds it. So no page is ever written outside a moment, and the rule "two flushes, never fewer" holds as it is (first-version, 9.3).
- **Start.** History loads page 0 of each world and lets the rest come.
- **Going back.** Pages that differ are marked "not here" with their old reference. Nothing is copied before it is used.
- **World kernel.** Nothing must change. The call `ZERO` of speed.md (2.4) helps: with it freed pages are neither kept nor saved.

**What this outline does not solve yet.** The checker of this plan found seven hard parts. Until each has an answer and a test, the estimate below has nothing behind it.

1. **Which pages are old.** "Not touched for the longest time" needs a way to tell history which pages were touched. No call does that.
2. **EVICT of a page that a space maps.** The kernel cannot find the space entries that point to a frame (speed.md, 2.5, rule 7). It must refuse, or empty all spaces of the world.
3. **A kernel call whose pointer hits a page that is not here.** Today the answer is `BAD` (first-version, section 7). It must become "load the page and run the call again".
4. **An event is one bit.** It cannot carry a page number. History needs a call that asks which page of which world is wanted.
5. **A page that fails its sum when it is loaded.** "Use the newest whole moment" (first-version, 9.5) cannot be done in the middle of a running world. The world must stop, and the strip must say so.
6. **Two worlds, one history.** While history loads pages for one world, the other world still needs its lease, its saves and F12 (first-version, 18.1: a long save lets the other world's lease run out).
7. **Forced moments.** If too few pages are unchanged, history must save a moment to make room, and every moment writes at least one block into the record, which never shrinks.

**Cost.** Estimate: 400 to 600 trusted lines in the kernel, 300 to 500 in history. That may be all the room these two parts have left (limits 4,100 and 2,000); N0b counts. The kernel's table of frames takes 4 bytes per world page, so 64 MB for a world of 64 GiB. Time for a first touch: one disk read and one SHA-256 sum of 4 KiB. From version 1's emulation numbers (57 to 90 MB/s for the sum, 62 to 128 millionths of a second to write a block; reading was not timed) that is about 0.2 ms per page in emulation (our own sum). History's driver already reads 256 KB ahead. A real disk was not measured; the cost of the sums is question Q6 of road.md.

**Tests**

- UL1: a world with 16 GiB of files on a machine that gives it 2 GiB. `sha256sum` over every file equals the list from the image tool. Memory in use stays under the limit.
- UL2: T10 and T11 while 1,000 pages are forced out of memory every 100 ms. Both pass. Broken build `bad_evict_dirty` (a written page is taken out without being saved): the memory sums of T11 differ.
- UL3: T09 (a) for a page that is only on disk: the flipped bit is found when the page is loaded, the world does not get the page, the world stops, and the strip says so. Broken build `bad_fill_sum` (no sum check at loading): the damaged page reaches the world.
- UL4: a world of 16 GiB starts in at most twice the time of a world of 64 MB.
- UL5: two worlds. One touches pages faster than they can be loaded. The other's step times stay within 2 times of its times alone, and T07 passes meanwhile.
- Broken build `bad_fill_restart` (a kernel call that hit a missing page is not run again): a `RECV` into such a page loses its message.

**Dropped when** the two parts do not fit into the free lines, or the seven points have no tested answer. Then worlds stay in memory, rung C names a machine with 16 GB, and the limits page keeps the line "all files of a world are kept in memory".

**When.** After N4, before the large trees of rung C. Rung B passes without it in a world of 4 GB.

**What `fsync` means.** This part does not wait for files on disk. It holds from rung B on, because `fsync` and `fdatasync` are rung B calls.

The world's unit of safety is the moment. After a power cut the whole world comes back at its last saved moment: files and running programs together. So no program inside a world can ever find that its synced data is gone while it kept running. What can be lost is the time since the last saved moment, for the whole world at once. A moment is saved at the end of each step of the agent and after 10 s of running (first-version, 9.3).

A save for every `fsync` would have a price that the first draft of this plan left out: every save writes at least one block of 4,096 bytes into the record, and the record of version 1 never shrinks (first-version, 9.1 and 9.6). PostgreSQL made 1,039 `fsync` calls in a tiny run. One save per second, all day, would be about 350 MB of record a day (own sum), and a world whose record share is full is finished.

So there are three settings per world, and the first is the usual one until the record can be continued (road.md, N17):

| Setting | `fsync`, `fdatasync`, `sync`, `syncfs`, `msync` with MS_SYNC | A power cut loses | Cost |
|---|---|---|---|
| `moment` (usual) | return 0 at once and ask for nothing | up to 10 s of the world, also after `fsync` | none |
| `soon` | return 0 at once and ask for a moment with the new message `SYNC` (kind 0285, from the world to the door). The door asks history for at most one such save per second | up to about 1 s plus the time of the save | one record block per save |
| `strict` | wait for the message `SYNCED` (kind 0205, from the door: moment u32), which comes when a moment that was started after the call is on disk. Calls that arrive during one save share the next one | nothing that was synced | at most one commit per second and per save; a database becomes slow |

This is the listed exception (a) of rule 2 in section 2.1. It is not a faked call in the sense of the research (finding 2): a faked `fdatasync` on Linux lets a program run on after its data was lost. Here program and data go back together.

What must be said on the limits page, in these words: "After a power cut a world comes back at its last saved moment, also after `fsync`: up to 10 seconds old with the usual setting. What the world sent out in that time is in the record. The world itself no longer knows it." The second sentence is version 1's own rule: the record never goes back, and no moment is saved before a send leaves (first-version, 10.4).

Which setting is the usual one is the owner's decision 21. Test UC5 runs with each setting and prints the time; test UC6 cuts the power.

### 3.6 Tables per thread, so that namespaces can come later

A world already has everything of its own: process numbers, files, users, addresses. That is true by construction, because each world has its own world kernel (first-version, 3 and 8). What rung D needs in addition is that two programs **inside one world** can have different tables.

Rule for the world kernel from the first line of code (changes-to-v1.md, CH-08): every **thread** holds seven handles: `pids`, `pids_for_children`, `mounts`, `users`, `net`, `uts` and `ipc`. A new thread or process copies the handles of its maker. Version 1 makes one table of each kind at start, and all threads share them. Code reaches process numbers, the root of the file tree, user numbers, addresses, the host name and System V objects only through the handles.

Why per thread and why seven: on Linux a namespace belongs to a thread, not to a process ("allows the calling thread to move into different namespaces"), and joining a namespace of process numbers "changes only the PID namespace that subsequently created child processes of the caller will be placed in" (Linux manual page of `setns`, opened by the checker of this plan). Rung D's own list has six `clone` flags, with NEWUTS and NEWIPC, and System V shared memory comes already on rung C.

- `pids` and `pids_for_children`: a table from number to process, with a parent table. A process has one number in each table it is seen from. The second handle names the table that new children are put into.
- `mounts`: a list of (place in the tree, tree). Path look-up starts here. Version 1 has `/`, `/proc`, `/dev`.
- `users`: user and group numbers, the capability sets, and a map to the parent table. Until rung C every process is user 0 and no rights are checked (first-version, 8.3).
- `net`: interfaces, addresses and the tables of bound ports.
- `uts`: the host name and domain name. `ipc`: the System V objects.

The call filter of rung D needs one hook: `calls.rs` asks the thread's filter list before it looks up the call (first-version, 14.3). In version 1 the list is empty.

No floor work. No kernel number limits it, except that a world has 256 spaces (first-version, section 8). 256 processes at once are enough for rungs B and C; containers on rung D may need more, and that number is then raised with an ABI change.

### 3.7 The research's 12 points, one by one

"What the first kernel must not get wrong" (research-2, Linux programs, recommendation) with the checker's additions (checker's remark 6). For each point: where version 1 already satisfies it, and what is still asked for.

| No | Point | Satisfied in first-version by | Still missing | Where it is asked for |
|---|---|---|---|---|
| 1 | The same 47-bit address space as Linux, 4-level tables, fixed addresses honoured anywhere | 5.4: the whole range 0 to `7FFF_FFFF_EFFF` is free and holds only what MAP put there. `USER_TOP` is Linux's own limit (measured here: Linux maps a page at `7FFF_FFFF_E000` and refuses one at `7FFF_FFFF_F000`). Section 4, kernel step 2, switches no 5-level tables on | where the world kernel puts a mapping when the program names no address: top down below the stack, as Linux does. What the boot program does if the firmware hands over with 5-level tables on: measured by the checker of this plan in one short QEMU run with the settings of first-version 15.3, the firmware ran with that feature off (CR4 = 0x668 in three samples), so the test set-up is safe; a guard for real PCs is advice CH-16 | the row `mmap` in the table of rung B (2.4); CH-04 for the tables |
| 2 | Lazy memory; more promised than exists; a process ends only when memory truly runs out | 8.5: reserved memory costs nothing; `Memory::fault` in 14.3 | the no-reserve flag, the promise itself, and who ends when the world is full | CH-12 |
| 3 | Writable and runnable memory allowed; protection keys whole or absent | 5.2, 5.3, 7 (MAP rights), 8.5, T20 with `bad_wx`; keys are not switched on in section 4, so programs see none | the group rule in words | CH-15 |
| 4 | Exact signals with the saved state, AVX included; second stacks; restart; thousands per second | 8.4 has `rt_sigaction`, `rt_sigprocmask`, `rt_sigreturn`, `kill`; 8.2 the restart rule | the exact frame; `sigaltstack`; AVX | CH-02 and CH-10; section 3.4; rung B |
| 5 | Threads and futex; thread set-up as glibc does it; `clone3` and `rseq` may fail cleanly | 8.5 (the clone flags, three futex forms), 8.4 (both stay refused; `arch_prctl`, the one call whose absence broke every program, is in the 55) | the path's speed | section 3.3 |
| 6 | Copy-on-write fork; vfork without copying tables; fast start of programs of 100 to 300 MB from the file cache | T19 with `bad_cow`; `vfork` in the 55; 8.1: program files are mapped in place | a vfork child shares the parent's space until it starts a program; fork of a big process | section 3.3, points 3 and 4 |
| 7 | Files: delete while open, atomic rename, links, locks, real fsync, shared mappings, sparse files, inotify, a memory file system at `/dev/shm` | 8.6: one tree, file bytes are world pages, so a shared mapping is the same page in two spaces | locks, sparse files, inotify, what fsync means | rung B (UB9), section 3.5 |
| 8 | About 100 files under `/proc`, `/sys`, `/dev` with exact formats | 8.6 lists 9 kinds under `/proc` and 7 under `/dev`; nothing under `/sys` | the lists of rungs B, C and D; a counter of missing files | sections 2.4 to 2.6; CH-14 |
| 9 | Unix sockets that pass open files, TCP and UDP, a small netlink answer, epoll, eventfd, timerfd, signalfd, System V shared memory | epoll and eventfd in 8.4; TCP to places in 8.7 | all the rest; timerfd was in no trace and waits for rung E | rungs B and C; CH-13 |
| 10 | Time through a vDSO page | left out on purpose in 8.5 | the page | section 3.2 |
| 11 | A path of well under a millionth of a second from a program to the layer | 7 (ENTER); no message is sent per call | a time on a real processor; the changes | speed.md, section 5; section 3.3; N1 of road.md |
| 12 | Tables for process numbers, mounts, users and network, so that namespaces come later | each world has its own world kernel (3, 8) | tables per thread inside the world kernel | CH-08; section 3.6 |

The checker's additions:

| Addition | Satisfied in first-version by | Still missing |
|---|---|---|
| `clock_gettime` as a real call next to the page | 8.4: it is one of the 55 | stays real for processor-time clocks (section 3.2, point 5) |
| `getrandom` from the first day | 8.4, with the kernel call RANDOM | nothing |
| `memfd_create` or files in `/dev/shm` | nothing in version 1 | `/dev/shm` on rung B, `memfd_create` on rung C. Chromium passed with `/dev/shm` alone (section 2.2) |
| The no-reserve flag for mappings of 14 to 32 TiB | 8.5 in part | CH-12 |
| Fonts in the world | nothing | the root tree of rung C |
| `arch_prctl` | 8.4 | nothing |
| A correct block of start values | 8.5 names two of them | CH-11 |

## 4. The gVisor trial

gVisor is a kernel written in Go that is not Linux and answers Linux calls. Its kernel part, the Sentry, is an ordinary program. The research ran all 12 test programs on its current release, also Chromium with its own sandbox on (research-2, Linux programs, finding 4 and checker's added facts). If the Sentry ran inside a world, wide coverage would arrive early, as a program that can be replaced. This section makes that a research task with a time limit. It is not a plan to depend on.

**What the Sentry needs from a host**

1. **Host calls.** Its main filter list names 80 calls for the running phase (the file `runsc/boot/filter/config/config_main.go`, opened and counted here; the research counted the same). The files for x86-64 and for its two trap methods add `clone`, `epoll_wait`, `ptrace`, `rt_tgsigqueueinfo`, `setpriority`, `wait4` and `waitid`. What it calls during start is in no list. Of the 80, 63 are in rung B and 67 in rung C. Missing after rung C are 13: `restart_syscall`, which is Linux's own way to go on after a signal and not a call of ours, and 12 small calls: `fremovexattr fsetxattr getcpu membarrier mincore mlock munlock preadv2 pwritev2 readv recvmmsg sendmmsg`.
2. **A way to trap the guest's calls.** gVisor calls it the platform. Its guide says that a platform must "implement interception of syscalls, basic context switching, and memory mapping" (file `g3doc/architecture_guide/platforms.md`, opened). Three exist. KVM needs hardware virtualization from the host. systrap, the default since 2023, needs Linux's call filter with its trap answer. ptrace needs Linux's ptrace, and the guide says it "is no longer supported and is expected to eventually be removed". The one move of gVisor to a host that is not Linux used that host's hypervisor (research-2, Linux programs, finding 13).
3. **Memory as a file.** The Sentry keeps the guests' memory in a file in memory and maps pieces of it into the guests' address spaces.

**How ENTER, MAP and UNMAP can be the trap method.** The platform is a small interface (file `pkg/sentry/platform/platform.go`, opened). Each of its requests has a kernel call of ours behind it. The world kernel offers them to one program through a device file, `/dev/pilot/vm`:

| gVisor's platform asks for | Command on the device | What the world kernel does |
|---|---|---|
| `NewAddressSpace` | `VM_SPACE` | takes a free space number |
| `AddressSpace.MapFile(addr, file, range, access)` | `VM_MAP` | turns the file's pages into `MapEntry` items and calls MAP. File bytes are world pages, so the Sentry and its guest share the page |
| `AddressSpace.Unmap(addr, length)` | `VM_UNMAP` | UNMAP |
| `AddressSpace.Release` | `VM_FREE` | CLEAR |
| `Context.Switch(...)`: run guest code until it makes a call, faults or is interrupted | `VM_RUN` | writes the registers into a frame and calls ENTER. When ENTER comes back it does not answer the call itself. It wakes the Sentry's thread with the reason and the registers |
| `Context.Interrupt` | `VM_KICK` | makes that ENTER come back |

This needs no new kernel call and no trusted line. The Sentry itself runs as a Linux program on our world kernel. We do not move Go's run-time system to a new system; running the Sentry in place of the world kernel would need that.

**The price is known in kind.** Every call of a guest program makes two trips instead of one: to the world kernel and on to the Sentry, then back. On Linux gVisor costs 2.6 millionths of a second per call, 2 to 4 times the time of Linux on real jobs, 7 times for 200 program starts, and about 55 MB for an idle sandbox (research-2, Linux programs, checker's added facts). Here it will cost more. How much is what the trial measures.

**One known risk matters less here.** In December 2026 a chain of four flaws let a container image reach root on the host below gVisor (research.md, other systems, checker's additions). On Pilot OS the Sentry runs inside a world, where root owns everything already. A break-out ends in the world, not in the floor.

**Licence.** Apache-2.0 (file `LICENSE`, opened). The Sentry ships as a separate program with its licence text. Our platform is a change to gVisor's code and is published under the same licence. It fits rule 2 of first-version. No GPL is involved.

**What to build first, and the time limit: the trial ends 8 weeks of work after its start, whatever the gates.** A gate that is missed by more than one week ends it earlier. The research's checker says that one or two weeks are too short, that it is "a trial of weeks to months", and that it should be decided by measurement (research-2, Linux programs, checker's remark 2); so a no after 8 weeks is a likely end, and the plan counts on it. It starts when rung C passes and N1 has given us a machine with hardware virtualization.

| Step | Weeks | Work | Gate |
|---|---|---|---|
| GV0 | 1 | On Linux only. Build the current release from source. Trace the Sentry's start and run. Write down every host call, every special file, and what gVisor sets up around the Sentry: its own call filters, its namespaces, its helper process for files. Find the switches that turn those off | The Sentry starts on Linux without filters and namespaces of its own, and needs fewer than 30 calls that rung C lacks |
| GV1 | 2 to 4 | The device in the world kernel. The platform "pilot" in Go, shaped like gVisor's ptrace platform. All of it in worldhost, without our kernel | `busybox echo` runs as a guest of the Sentry on the world kernel |
| GV2 | 5 to 7 | The 12-program test inside the Sentry, in worldhost and then in QEMU. Then UD1 to UD4 inside. The research tried only Chromium's sandbox inside gVisor; bubblewrap, the agents' own sandboxes and Podman there are new | 12 of 12 |
| GV3 | 8 | The nine jobs that the research timed for gVisor (research-2, Linux programs, finding 4): one call in a loop, 200 program starts, 2,000 small files, compile and link with gcc, `npm install` from a warm cache, `tsc`, Java hello, the Chromium page test, a warm Go build. Four ways on one machine: Linux, gVisor on Linux with its default platform (systrap), our world kernel, the Sentry on our world kernel. The last two run in our image under KVM on the nested-KVM machine of section 5.7, not in worldhost and not in emulation: worldhost costs 28 millionths of a second per ENTER (first-version, 17.1) and would say nothing. Memory of one idle Sentry | numbers exist |

**The rule that ends the trial**

- **Yes**, if all of these hold at the end of week 8: 12 of 12 programs pass; UD1, UD2 and UD3 pass inside; over the nine jobs the median ratio to Linux is at most twice gVisor's own median ratio on the same machine; an idle Sentry takes at most 150 MB (the last two numbers are our own choice). UD4, Podman, is tried and its result written down; if it fails, simple containers go to engine 2 and the public list says so.
- **No**, if a gate is missed by more than one week, or week 8 ends without the above.
- Either way the numbers are written down in the repository.

**After a yes:** the Sentry becomes a second way to run programs inside a world, "wide mode", switched on per command or per world. Whether it lies inside the image, and how it is named in public, is the owner's decision 24. Rung D is not built in our own world kernel. Our own layer stays the fast way for the listed programs. The public list says for each program which way it was tested. One gVisor release is pinned per release of ours, and our platform is carried along. That is a lasting cost: a changed copy of a program of about 333,000 lines, which nobody has run on a new small kernel before (research-2, Linux programs, finding 13). Our own guess is one to two weeks of work for each new pin; the trial writes down the real number for its one pin.

**After a no:** the device stays, because section 6 can use it. Rung D is decided on its own drop rule.

## 5. Engine 2: the Linux guest

A real Linux kernel runs as a guest inside a world. It is for what section 1 lists as never complete on our own layer. Its tests are G1 to G6 of road.md, stage "Linux guest and Wi-Fi": Docker's own check script passes in the guest; `docker run hello-world` and `docker build`; two containers talk over a bridge; a Debian system starts and `apt install` works; a bpftrace one-liner prints events; and on one named PC `nvidia-smi` shows the card in the guest and a CUDA sample runs.

### 5.1 The rules

1. **The chip's nested paging only.** The kernel makes a virtual processor only on a chip that has it, with flags for written pages. No shadow paging: the kernel never builds page tables from the guest's own. Two of the three published escapes from Linux's KVM in 2026 were in its shadow paging on x86 chips (research.md, Linux, checker's additions).
2. **No guests inside guests.** The guest sees no virtualization feature. Any such instruction comes back to the monitor as an exit. One of those escapes, Januscape, needed a host that offered guests inside guests (research.md, agents, finding 3).
3. **Virtual devices outside the kernel.** The kernel imitates no device, no interrupt controller and no timer, and it decodes no instruction of the guest. All of that is the monitor's work, inside the world. The third KVM escape of 2026 was in its imitation of an interrupt controller, on Arm chips.
4. **Never a guest with paging switched off.** The kernel refuses a guest state without paging and without 64-bit mode. Two reasons. On Intel chips a guest without paging runs directly only with the feature "unrestricted guest": it "allows guest software to run in unpaged protected mode or in real-address mode" (seL4's CHANGES.md, release 15.0.0, opened). Without that feature a hypervisor must imitate the guest's instructions, and such code is where holes are found (our own knowledge). And the emulator that our tests use has a known hole there: QEMU's software emulation of AMD's nested paging did not apply the nested tables to a guest with paging off, so that the guest reached the memory of the system above it. The fix says that guests "end up with GPA==HPA mappings which means the guest accesses host code and data" (QEMU commit b56617bb, "Walk NPT in guest real mode", with the follow-up 8fa11a4d; both opened on GitHub; the patch is from September 2024). The QEMU in our container is 8.2.2, from before that fix, and its package notes do not mention it. Guest tests in emulation need a QEMU that has both commits.
5. **Every value from the world is hostile.** The monitor and the guest both belong to root, so they work together against the kernel. seL4 fixed exactly this case in July 2026: a monitor together with its guest made the entry into the guest fail and the kernel then jumped to an address they had chosen (seL4's CHANGES.md, release 16.0.0, opened). Release 17.0.0 fixed more: host registers that were not put back after an exit, and one start region shared by all processors.
6. **A guest writes its own page tables, and some processors leak through that.** A program in ring 3 under version 1 cannot write page table entries; a guest kernel can. On some Intel processors a guest that writes chosen entries can read memory that is not its own through the processor's first-level cache (the fault known as L1TF, 2018). This is our own knowledge and is not in the research. Before step H0, Intel's own advisory is read and a check is written: the kernel makes a virtual processor only on a processor that reports itself free of this fault, or it empties that cache at every VENTER and runs without the second thread of each core. first-version, 18.1, already says that the usual processor protections are needed before the first real PC.

### 5.2 The new kernel object: a virtual processor inside a world

It is a second kind of what a world already has. Proposal, to be fixed in the build plan of workflow N14:

- **A guest space** is a space whose addresses are the guest's physical addresses. `GSPACE = 24` (worlds: space) turns an empty space into one. (The numbers 24 and 25 are in the one list of road.md, section 8.) MAP, UNMAP and CLEAR work on it as on any space, with world pages as content. The kernel builds nested tables for it. On AMD chips these have the format of ordinary tables (our own knowledge of the chip manuals).
- **A guest frame** lies in world memory like a `Frame`. It holds the guest's general registers, its instruction pointer and flags, its control and segment registers, the save area, one slot for an event to deliver, and the kernel's answer.
- **`VENTER = 25`** (worlds: guest space, frame offset, until) runs the guest until an exit. It comes back like ENTER, with the new reason `VMEXIT = 5` and the cause and its details in the frame. One VENTER never lasts longer than 10 ms. A real interrupt always ends it, so F12 works as before.
- **What the kernel checks at every VENTER:** paging on and 64-bit mode on; the virtualization bits off; every register that must be a clean address is one; the save area is cleaned as in section 3.4. A state that fails comes back as `BAD`. An entry that the processor itself refuses comes back as an exit, by a path that loads nothing from the frame.
- **What always exits:** every port access; every access to a model-specific register except a short list that the kernel switches itself at entry and exit (the bases of fs and gs and the registers of the `syscall` instruction); the instruction that asks for the processor's features; every virtualization instruction; a touch of guest memory that is not mapped. Also, from the checker of this plan and from seL4's notes of its coming release ("always intercept guest writes to CR0.CD, CR0.NW and the reserved CR0 bits"): writes to the cache bits and the reserved bits of CR0; the debug registers; HLT and MWAIT; the instruction that reads performance counters; the cache-flush instructions. The full list is written from the processor manual in step H0, not from this paragraph.
- **Written pages.** If world copies are built first, as road.md orders, there is no TAKE any more. A guest space then follows rules 4 to 7 of speed.md, 2.5, like any space: a frame that is shared with a held moment or a copy is read-only in the nested tables, the guest's first write comes to the kernel as a fault of the nested tables, and the kernel copies the page and marks it in `written`. The processor's own written flags are then not used. If copies are not built (their drop rule), TAKE reads the written flags of the nested tables as it reads those of spaces, and the rule of first-version, section 7, holds for them too: the processor keeps such flags in its address cache, so after TAKE has cleared them the kernel must empty that cache for the guest space, or later writes are missed and `back` gives wrong memory. Either way a moment holds a guest without any new record: its memory is world pages, its registers lie in world memory, and the monitor is a program in the world.
- **Two rules of version 1 get a second code path, and both must be written again in the build plan of N14:** first-version, 7.3, lets the kernel leave ring 0 "only with `iretq`, and only through one function that asks 7.2 first". VENTER is a second way out of ring 0, and it must ask 7.2 in the same way. And the table of 7.1 gets rows for the exits of a guest.
- **Fixed at start**, like everything in the kernel (first-version, section 6): at most 8 virtual processors per world, with their control blocks.

The kernel does not start the guest, does not know Linux, and holds no state of the guest that a moment would miss.

**Cost.** Our own sum of the parts for Intel chips is 1,000 to 1,600 trusted lines, and road.md now uses this number: switch-on per processor and the control block 250 to 400, entry and exit with the host state 200 to 300, the checks 200 to 300, nested tables 150 to 250, exits, events and the register list 150 to 250, time limit and interrupts 50 to 100. AMD chips need a second back end of similar size. All of these are guesses until step H0 has counted. They do not fit next to the changes of section 3 and world copies: the kernel part alone is asked for about 2,700 to 4,500 more lines by all plans together, and its limit is 4,100 with version 1 inside (road.md, question Q3). The limit is fixed. So by today's numbers the guest is built only if other wishes give way; which, is the owner's decision 15.

### 5.3 How the guest lives inside a world

Nothing in the floor learns the word "guest" except the kernel's two calls.

- **Moments and going back.** The guest's memory is world pages. Its registers and the monitor's state are world memory. So a moment holds the running guest, and `back` brings it back. PUT empties all spaces, guest spaces too. The monitor goes on at its saved instruction, and the restart rule runs its call again (first-version, 8.2).
- **The stop key.** A guest runs only inside VENTER, which is a world running. The gate, the lease and the 10 ms limit apply unchanged (first-version, 7.2).
- **The door.** The guest's network card is played by the monitor. The monitor ends the guest's connections with a small TCP/IP library (smoltcp is already on version 1's list) and opens ordinary sockets of the world kernel. So every byte that the guest sends out passes the door like any program's, under the same places and rules. That also means: the guest's network is HTTP requests to listed places, and nothing else. `ssh`, `ping`, a file server outside and a registry that is not a place do not work from the guest.
- **Copies and going back.** A guest kernel keeps its own pool of random numbers in its memory. After `back`, and in every copy of the world, it would hand out the same numbers again; the rule "the world kernel keeps no random state" (speed.md, 2.11) does not reach into a guest. So the monitor must tell the guest that it was put back or copied, and give it new random bytes from RANDOM. Linux has a device for exactly this message (the "VM generation ID"; our own knowledge, to be checked in step H2). Test in H2: 32 bytes from the guest's `/dev/urandom` after `back` differ from those it printed before. A world that holds a graphics card cannot be copied or frozen at all (5.5).
- **Its disk** is a file in the world, for example `/var/pilot/guest/disk.img`. The monitor plays a virtio block device on it. File bytes are world pages, so the disk is in every moment and loads on demand (section 3.5). Later the monitor maps file pages straight into the guest, so that nothing is kept twice.
- **Folders shared with the rest of the world** come later, with virtio-fs. Crossing between two file systems was a weak point under WSL: one clone across it took 82 minutes against 4.6 (research-2, speed, checker's added facts). So build trees stay on the guest's own disk.
- **Memory given back.** The guest reports free pages (a virtio feature). The monitor passes them to the world kernel, which forgets them. An idle guest is stopped, as WSL 2 does after 60 seconds; with section 3.5 a stopped guest costs disk only (research-2, Linux programs, finding 8).
- **Time.** After a put back the guest's time counter must go on from its saved value. The kernel adds an offset that the monitor sets. The guest's wall clock is set again by a small helper in the guest.

### 5.4 The monitor

An ordinary Linux program of ours inside the world, started by the owner or the agent: `pilot-guest`. It is not trusted. It reaches VENTER and guest spaces through the device `/dev/pilot/vm` of section 4, with two more commands.

- **Start without firmware.** Linux's own boot rules allow it: "At entry, the CPU must be in 64-bit mode with paging enabled" (Linux, `Documentation/arch/x86/boot.rst`, the 64-bit boot protocol, opened). The monitor loads the kernel file, fills the parameter block, builds small page tables in guest memory and enters. No real mode is ever needed, which rule 4 demands.
- **Devices,** written from the virtio specification: a block device, a network card, a console, a source of random bytes, the free-page report. Firecracker, a small monitor, shows that a guest needs little more: it offers virtio network and block devices, a serial console and a part of a keyboard controller, and takes the interrupt controllers and the timer from Linux's KVM (Firecracker, `docs/design.md`, opened). In our case the monitor plays the interrupt controller and the timer itself (rule 3). Each access costs one exit, and each exit costs two trips through the world kernel, because the monitor is a Linux program that reaches VENTER through a device file. Step H1 measures whether that is bearable, against a number (5.7).
- **More than one virtual processor.** A second processor normally starts in real mode, which rule 4 forbids. Linux has a way to wake further processors through a mailbox named in the ACPI tables (file `arch/x86/kernel/acpi/madt_wakeup.c`, opened). Whether our monitor can use it is the first question of step H4. Until then a guest has one processor.
- **Code we may study:** Firecracker and cloud-hypervisor (Apache-2.0) and crosvm (BSD). Rule 4 of first-version applies: name the file and its licence before any reuse. QEMU and Linux's own drivers are GPL and are not translated.

### 5.5 A graphics card for the guest

CUDA in a guest means handing the whole card to the guest (research-2, Linux programs, finding 8). That needs, in the floor:

1. The IOMMU limits the card to the memory of that one world, and **interrupt remapping** is on. Version 1 has none (first-version, 18.1), and seL4's documents say that without it devices cannot be handed safely to untrusted guests (research.md, agents, finding 6).
2. All memory of that world stays in place. Section 3.5 is off for it.
3. **No moment and no copy while the card is attached.** The card's inner state cannot be saved. Firecracker refuses a snapshot in the same case (research.md, agents, finding 10). The guest must give the card back first. So a world that holds a graphics card cannot go back in time and cannot be copied while it holds it, and the strip says so.
4. A second way to show our own screen. The strip must not pass through a card that the guest owns. So: a PC whose processor has its own graphics for our screen, plus an NVIDIA card for the guest. Whether a laptop with one graphics unit can do it is an open question of the research.
5. NVIDIA's driver is installed by the owner inside the guest. We ship none of it.

What is not designed yet: how the card's registers reach the guest (MAP maps world pages only, so this needs a new kind of entry or a new call); who writes the card's configuration space; and that the device fence must forget a page at the moment the guest space loses it. seL4 fixed that last fault in 2026: "VT-d unmap operations did not invalidate the IOMMU caches correctly" (its CHANGES.md, release 17.0.0, opened by the checker of this plan).

Machines: one named desktop PC with an Intel processor, VT-d with interrupt remapping, built-in graphics and one NVIDIA card. Trusted lines: 400 to 700 more by a first guess, to be estimated again when the three open points have an answer. This is the last step, and the first to drop.

### 5.6 What is GPL, and how it ships

- **GPL-2.0:** the Linux kernel image of the guest, with its configuration. It is a separate file that runs as a guest. The research's reading, which is not legal advice: Linux run as a separate program or image binds only that image (research.md, real PC, finding 10). We ship the licence text, the exact source and the configuration next to the image, as first-version rule 5 does for BusyBox. We change no line of Linux.
- **Not GPL:** the kernel's two calls, the world kernel's device and the monitor. They contain no Linux code and are written from the processor manuals and the virtio specification.
- **Inside the guest:** a tiny first program of ours, then a Debian system for the tests. Docker and NVIDIA's driver are fetched by the owner through the door.
- A lawyer reads this before the first release with a guest (research.md, real PC, still open).

### 5.7 Steps, tests and machines

| Step | Built | Test and pass rule | Machine | Weeks of work, our own guess |
|---|---|---|---|---|
| H0 | The two calls for Intel chips. A test guest of 200 lines that counts in memory | T04 with a guest: the attack kit plays monitor and guest together; every wrong state, paging off and the virtualization bits among them; 1,000,000 random guest frames. Markers unchanged, the strip moves, F12 works. Broken builds: `bad_guest_pg` (paging off is let through), `bad_guest_map` (a guest space maps any frame), `bad_guest_host` (host registers are not put back), `bad_guest_gate` (VENTER goes on without asking 7.2: the guest's counter moves after F12), `bad_guest_flush` (a guest page is unmapped while the guest reads it in a loop: it goes on reading). The lines are counted | nested-KVM machine | 6 to 10 |
| H1 | `pilot-guest` with console and block device. A trimmed Linux with a first program | Linux prints its start lines and a shell answers `uname -r`. Exits per second and their cost are printed. Pass number: a build of the Linux kernel's `tinyconfig` inside the guest takes at most 5 times as long as on Linux on the same machine (the 5 is our own choice). Above it, the timer and the interrupt controller are the first things to look at; if it stays above 10 times after that, the guest is offered as "slow" or dropped | nested-KVM machine | 8 to 16: the research's "2 to 4 months to a first start once a hypervisor exists" |
| H2 | Moments, stop, network through the door | T11 with a guest: a counter inside the guest goes on from its saved value after `back`, and the memory sum equals `check.py --mem`. T07: the guest's counter stands still after F12. T17: every connection of the guest is in the record. The random bytes test of 5.3. Broken build `bad_guest_dirty` (a guest's writes are not noticed: the written flags of the nested tables are not read, or the cache is not emptied, or the copy on first write is skipped): the memory sum of T11 differs | nested-KVM machine | 3 to 6 |
| H3 | A Debian disk; Docker inside | G1 to G5 of road.md. The registry is a mirror place, as in T20 | nested-KVM machine | 4 to 8 |
| H4 | More virtual processors; memory given back | G2 with 4 processors; an idle guest shrinks to under 300 MB (estimate) | nested-KVM machine | 4 to 8 |
| H5 | The graphics card | G6. And a test like T05 with a hostile guest: the card is told to write to a floor address; false interrupts are sent; a page is unmapped and then written by the device. Markers unchanged. Broken builds `bad_guest_fence`, `bad_guest_irq`, `bad_guest_unmap` | graphics PC | not estimated |

Each step has a check when its upper number of weeks is used up: if it has not passed, the owner decides whether it goes on, shrinks or stops. The weeks are guesses with no measured history behind them, and the research's checker reads such numbers as lower bounds.

**Before any public sentence about the guest:** H0 and H2 run again on the first real PC. On the nested-KVM machine the processor's virtualization is imitated by Linux's KVM, so an attack test there proves less than on a real processor. claims.md, entry 2.38, names PC models for that reason.

**Machines**

- **The nested-KVM machine:** a PC or a rented whole server with an Intel processor, running Linux with KVM. Its KVM must pass the processor's virtualization on to its guests; Linux calls that nested virtualization. Pilot OS runs there as a guest and can then make its own guest. This is also the machine of workflow N1.
- **The first real PC:** the first named PC of stage 4 of road.md.
- **The graphics PC:** the desktop PC of section 5.5.
- **Not this container.** It has no `/dev/kvm`. Its QEMU, in software emulation, offers AMD's virtualization with nested paging and no Intel virtualization at all (measured here: `svm` and `npt` on, `vmx` off, and "TCG doesn't support requested feature: CPUID.01H:ECX.vmx"). It lacks three AMD helpers that real chips have (next instruction pointer, decode help, flush by tag), and it has the hole of rule 4. So the Intel back end cannot be tried here at all.
- **Not most rented virtual machines.** AWS names only KVM and Hyper-V as supported inner hypervisors, and Hetzner Cloud offers none by third-party reports (research-2, Linux programs, finding 9).

**When.** road.md places the guest after the first real PC (workflow N14 after N13). Steps H0 to H3 need only the nested-KVM machine, so they can be built earlier if the owner wants Docker sooner; that is decision 22.

**Where engine 2 will work:** on the real PCs on our list that have an Intel processor, and in our virtual machine image on a Linux host with an Intel processor and KVM. Not on AMD processors until a second back end is built. Not in the image on Windows: Hyper-V does not support other virtualization software inside its machines (research.md, other systems, checker's additions). Not on Macs with Arm processors, where the image runs in emulation (road.md, stage 2).

**Dropped when** (road.md, stage 5): the kernel's part does not fit under its line limit. Then there is no guest, Docker with all features stays outside Pilot OS, and the public text says so. Also dropped: step H5 alone, if interrupt remapping does not fit.

## 6. Machines without a guest

Two kinds of machine cannot run engine 2, and they are very different.

| Kind | Examples | Speed of engine 1 | What works |
|---|---|---|---|
| **Fast, no guest.** Our image runs with hardware virtualization, but that host does not let us make a guest inside | a Windows host; most rented virtual machines; a PC with an AMD processor until a second back end exists | hardware speed | engine 1 with all its rungs. Headless Chromium with CPU rendering is on rung C. With rung D, or with the wide mode of section 4, also sandboxes and simple containers |
| **Emulated.** Our image runs in software emulation | a Mac with an Arm processor; this container | 26 to 39 times slower than Linux in an earlier test of this project, before the cost of our own layer; nothing was measured for our layer there | the same programs in principle, slowly. Time is not part of any pass rule there (2.1, rule 7), and no list of "runs on" is published for emulated hosts before T19 and T20 have been timed on one |

**What does not work on either kind:** engine 2, and so everything on the "never complete" list of section 1: Docker with all features, CUDA, eBPF tools, kernel modules, file systems of the Linux kernel.

**Always shown:** which engine ran a program. The research asks for that (research-2, Linux programs, recommendation 6).

**Is a real kernel as an ordinary program worth a trial?** Three ways exist (research-2, Linux programs, finding 9):

| Way | What it is | What speaks for it | What speaks against it |
|---|---|---|---|
| User-Mode Linux | Linux built as a normal program; in mainline 7.4 | It is real Linux: its own packet filter, bridges, layered file systems, modules. A small project runs Docker in it | Its manual says "its userspace is slow". It needs ptrace or call filters from the system below. Threads of one program do not run in parallel. Nobody could time it for the research |
| A port of Linux onto our kernel calls, as L4Linux does on L4 | Linux as a second kind of world kernel | L4Linux was 5% to 10% slower than Linux in 1997 (search summary) | Months of work. A change to Linux is GPL. It must follow every Linux release |
| Full emulation of a PC | QEMU inside a world | works today in principle | 26 to 39 times slower (the project's earlier test) |

User-Mode Linux has a faster mode with call filters that its authors mark as "insecure and should only be used with a trusted userspace" (research-2, Linux programs, checker's added facts). In a world that warning weighs little: the programs and the kernel above them belong to the same root.

**Decision: one trial of User-Mode Linux, after the gVisor trial, and only if that trial does not give Docker.** gVisor comes first because it is Apache-2.0, proven on 12 of 12 programs, and already runs Docker with partial network rules (research-2, Linux programs, finding 6).

Unchanged User-Mode Linux needs ptrace or call filters from the system below it. Our world kernel has neither before rung D. So the trial runs on something different in each case, and the 4 weeks never include building that something:

| What happened before | What the trial runs on | Condition |
|---|---|---|
| The gVisor trial ended with yes; rung D is not built | inside the wide mode: User-Mode Linux as a guest program of the Sentry | first show on Linux that gVisor can run User-Mode Linux at all. If it cannot, there is no trial |
| The gVisor trial ended with no; rung D passed UD1 | our own call filters | starts only after UD1 has passed |
| The gVisor trial ended with no; rung D was dropped | the device `/dev/pilot/vm` of section 4, with a change inside Linux's own code | that change can only be GPL-2.0. first-version, rule 2, says "write everything so that it can be released as MIT or Apache-2.0", so this needs the owner's exception to that rule (decision 23). Without it there is no trial |

**The trial, 4 weeks at most:** build User-Mode Linux; run it on Linux first and time the nine jobs of section 4 inside it, which nobody has done for us; then run it as the table says. **Yes** if Docker's check script, G2 and G3 pass inside it and the median job is at most 10 times slower than Linux (our own number). **No** otherwise. A port in the way of L4Linux is not started: it is reconsidered only if both trials end with no and users ask for Docker on such machines by name.

## 7. New languages and runtimes

**What "works with whatever comes next" means.** New tools appear for 64-bit Linux first. The research's reading: it means "runs unmodified x86-64 Linux programs and can fetch from npm, PyPI and GitHub" (research-2, any AI, finding 14).

**What new runtimes ask of a kernel** (research-2, Linux programs, findings 3 and 12; section 2.2):

- Memory that is writable and runnable at once, or the same memory mapped twice with different rights.
- Very large reservations that cost nothing, and mappings at fixed addresses.
- Signals whose handlers change the saved state, by the thousand.
- `futex`, and threads made the way glibc, musl and Go make them.
- Programs without a C library that make Linux calls directly: Go, and Rattle.
- New features that may be absent, as long as they are absent whole: io_uring, the pidfd group, `clone3`, `rseq`, protection keys. The programs measured here fell back in every such case.
- AVX2 for tools that are built for newer processors.
- The files that tell how many processors and how much memory there are.

The eight tool sets we traced needed nothing beyond rungs B and C. A new one may: Rattle's own tools already need AVX2 and 16 GiB of memory. So a new language is named only after `newlang.sh` (below) has passed for it.

**Rattle** is Anthropic's research language of December 2026. Its programs are plain x86-64 Linux programs without glibc. Its tools need AVX2, 16 GiB of memory, gcc and Bazel, a build tool that runs on Java; building its compiler takes four to six hours on 12 processors with 32 GiB (research-2, Linux programs, finding 11). Nobody on this project has run a Rattle program yet.

| Test | What | Needs | Pass |
|---|---|---|---|
| UB10 | one program built with Rattle on Linux, for example its `cat` | rung B | same output as on Linux |
| UR2 | `bazel run //tests/programs/cat` from the Rattle repository, inside a world | rung C with Java, gcc and Rust; AVX (section 3.4); a world of 16 GiB, so section 3.5 | it builds and prints the same as on Linux |
| UR3, optional | Rattle's written model of "a process under Linux 6.18" as a second reference for our layer | a Lean build; nobody has tried it | a list of calls where our layer and the model disagree |

Three sentences for the public text, from the research's check: a Rattle program's proof ends at a model of Linux 6.18, and Rattle's own documents say that an operating system must be shown separately to match it. Our kernel cannot be written in Rattle today, because it has no target without an operating system. And "supports Rattle" may be said only after UR2.

**How any new language gets on the list.** One script, `bench/newlang.sh NAME`: fetch the language's Linux release through a place; build its hello program and one real project; run the smallest part of its own tests; save `/proc/pilot/refused` and `/proc/pilot/missing`. If nothing it needs is missing, it joins the list in the next release. If calls are missing, they join rung E by need. The public text names the language only after its script passes (claims.md, entry 3.15).

## 8. Table of software classes

"May say" gives the entry of claims.md whose wording is used when the test has passed, with the checked wording of the research in short. Nothing in this column may be said before its test passes on our kernel.

| Class of software | Engine | Rung or step | Test | What we may say when it passes |
|---|---|---|---|---|
| Shell and core tools: bash, coreutils, tar, git | 1 | B | UB1, UB2 | claims 2.10: "Runs these unmodified Linux programs: [name and version], tested on [date]. Other programs may fail. The list grows." Never "runs Linux programs" alone |
| Language tools on glibc: Python and pip, Node and npm, gcc and make | 1 | B | UB3 to UB5 | the same, one line per program |
| Agent programs: Claude Code, Codex | 1 | B | UB6, UB7 (R3 of road.md) | "Tested with [program and version] on [date], with its own sandbox switched off and a test model." Plain names only; no word that suggests the maker's approval (research-2, any AI, check of claims) |
| Go, Rust and cargo, Java, Ruby, PHP, Perl, Bun | 1 | C | UC2 to UC4, UC8 | claims 2.10 |
| Databases: SQLite, Redis, PostgreSQL | 1 | C | UC5, UC6 | claims 2.10, with the line on `fsync` from section 3.5 |
| Headless browser: Chromium through Playwright | 1 | C | UC7 | claims 2.31: "Headless Chromium runs with CPU rendering. The test loads a page with JavaScript, canvas, WebAssembly and a worker and takes a screenshot. The browser's own sandbox is off." |
| The browser's own sandbox | 1 on rung D, or wide mode | D or GV2 | UD2 | the same sentence with "on", and which engine |
| Sandboxes inside the world: bubblewrap, the agents' own sandboxes | 1 on rung D, or wide mode | D or GV2 | UD1, UD3 | "bubblewrap [version] runs [test] here." |
| Simple containers: rootless Podman | 1 on rung D, or wide mode | D or GV2 | UD4 | claims 2.41: "[podman] runs [test] without a Linux guest." Until then claims 3.12 holds |
| A local model on the processor | 1 | C | UC9 | "A local model can run on the processor as an ordinary program", with the measured tokens per second (research-2, any AI, check of claims) |
| Programs in new languages: Rattle | 1 | B, then C with AVX | UB10, UR2 | claims 2.32: "A program built with Rattle ran here." with the sentence about its proofs. "Supports Rattle" only after UR2 |
| Desktop and Electron programs: VS Code, a browser with a window | 1 with CPU rendering | E | a headed Chromium takes a screenshot on a virtual display; VS Code opens and saves a file | claims 2.10. The headed run needed 143 calls and System V shared memory (research-2, Linux programs, finding 10) |
| A full system with systemd | 2 | H3 | G4 | claims 2.38 |
| Docker with all features | 2 | H3 | G1 to G3 | claims 2.38: "Software that needs a real Linux kernel, such as Docker with all features, runs in a built-in Linux guest on [PC models]. It needs hardware virtualization and an Intel processor." |
| eBPF tools, kernel modules, file systems of the Linux kernel | 2 | H3 | G5; a test module loads; `mkfs.btrfs` and mount | claims 2.38 |
| CUDA and other work on a graphics card | 2 with the card handed over | H5 | G6 | claims 2.38 with "CUDA also needs a graphics card that can be handed to the guest", and the PC model |
| KVM inside | none | never: not on engine 1, and not in the guest (rule 2 of 5.1) | | nothing. It is on the limits page |
| Any Linux tool on a fast machine that cannot run a guest (section 6) | 1; wide mode; perhaps User-Mode Linux | B to E; sections 4 and 6 | the tests of the rungs, run in a virtual machine without virtualization inside | "On this machine these run: [list]. Docker with all features does not." |
| Any Linux tool on an emulated host (Macs with Arm processors) | 1 | B to E | T19 and T20 timed there first | nothing but "it starts, slowly" until then |
| Speed of all of the above | | C | UC11: rows B6 to B11 and B15 of speed.md | claims 1.6 until measured; then the ratio per row, also where we lose. Never "faster than Linux" (claims 3.3) |

## 9. What this file asks of version 1

None of these is applied. The twelve requests of this file were checked, corrected and merged with those of the other plan files. Their full text, ready to paste, is in [changes-to-v1.md](changes-to-v1.md), and only there.

| Request there | In one line | What the check changed |
|---|---|---|
| CH-02 | The size of a `Frame` belongs to the ABI number; its bytes 192 to 511 stay zero; unknown rights bits are bad; reasons 5 and above are kept | No new field and no new check in ENTER. A check of `parts` would have made nearly every random frame of test T04 end at `BAD`, and the structure in `crates/abi` is already written. So this is now text only, and the code agrees with it today |
| CH-04 | What a world kernel must not assume: mappings stay, tables never run out, a page is in memory | The world kernel frees tables with CLEAR only; first-version says only for CLEAR that "its tables are free" |
| CH-08 | Tables for process numbers, mounts, users and more | Per thread, not per process, and seven handles, not four (section 3.6) |
| CH-09 | The rooms this plan uses in "Room left" (18.2) | merged with the rows of the other plans |
| CH-10 | The signal frame is Linux's | more detail, and: write it from the public headers and from `sigtest`, not by translating Linux's code |
| CH-11 | The start values of a program, in full | none; checked again on this machine |
| CH-12 | Memory is promised freely; who ends when the world is full | a file write that finds no page answers -28; the kill rule is for program memory |
| CH-13 | Socket families that are not there answer -97 | none |
| CH-14 | Count refused control codes and missing special files | a bound of 1,000 lines per file |
| CH-15 | A group of calls is answered whole or refused whole; calls that cannot report an error are never refused | no count of calls in the contract; every group's members by name |
| CH-16 | A guard in the boot program for five-level page tables | new, optional; measured off in the test set-up |
| CH-23 | design.md: where browsers and Docker come | merged with road.md's request for the same sentence |
| L-08 | Licence texts and sources for every program in a release image | new: rule 5 names only version 1's five programs |
| L-12 | The rules of first-version 7.1 and 7.3 when VENTER comes | new: a second way out of ring 0 |

Requests CH-02 and CH-08 are the ones to settle before code is written: CH-02 before the kernel's ENTER, CH-08 before the first file of the world kernel.

## 10. Decisions for the owner, and open questions

### Decisions that only the owner can take

All decisions are in one file, [decisions-for-the-owner.md](decisions-for-the-owner.md). These come from this plan:

| Decision there | In one line |
|---|---|
| 14 | Agent programs in the image. The tests fetch Claude Code and Codex from a mirror |
| 15 | The line limit of the floor is fixed. The guest does not fit next to everything else by today's estimates. Which wish gives way? |
| 21 | What `fsync` means by default: nothing extra, a save within a second, or wait for the save (section 3.5) |
| 22 | The guest before the first real PC? Steps H0 to H3 need only a Linux machine with KVM |
| 23 | GPL code written by us, as an exception to rule 2 of first-version, for example to run User-Mode Linux on our device |
| 24 | After a yes in the gVisor trial: whether the wide mode ships in the image and is named in public as "gVisor's kernel inside a world" |
| 28 | What lies inside the release image: the Ubuntu programs shipped by us, or fetched and built on the user's computer |
| 30 | The new wording of design.md about browsers and Docker (request CH-23); design.md is the owner's text |

### Questions this plan could not settle

1. **What one call costs on a real processor.** The only number is from emulation. Workflow N1 answers it (the first numbers, X3 of speed.md); every speed target waits for it.
2. **Whether the Sentry starts without its own filters and namespaces,** and what it calls at start. Step GV0.
3. **Whether our monitor can start further guest processors without real mode.** Step H4.
4. **Whether the QEMU 8.2.2 of the container has the hole of rule 4.** The fix is from September 2024, the package notes do not mention it, and it was not tried. The plan treats the hole as present.
5. **How fast User-Mode Linux is.** Nobody could time it for the research.
6. **Which special files may be absent and which must hold right values.** Known only: 27 of 74 are absent inside gVisor and the 12 programs pass (research-2, Linux programs, checker's added facts).
7. **The tests of section 2.2 ran on Linux, not on our layer,** with a vDSO page, AVX and 4 processors, and did not restrict control codes or special files. They show which calls must exist, no more. 13 calls of rung B's list were not run under the filter at all.
8. **Go, Java and Node read the vDSO page in their own ways.** Not tried here; tests UV3.
9. **pip from a mirror with a plain address** needs its "trusted host" setting; the checker of road.md saw the option in pip's help. Whether cargo has such a setting was not checked.
10. **The exact figures of the 2016 study of all Ubuntu packages.** The research had search summaries only.
11. **The processor fault of rule 6 in section 5.1,** and the full list of what must exit from a guest. Both are our own knowledge today. Intel's advisory and the processor manual are read in step H0.
12. **The seven open points of files on disk** (section 3.5).
13. **Whether pinned Ubuntu packages stay fetchable for years,** and where the source packages of a release are kept (section 2.1).
14. **How the guest learns that its world was copied** (section 5.3).

Closed since the first draft: five-level page tables are off at hand-over with the firmware of the test set-up (section 3.7, row 1). road.md's tests R2 and R3 now agree with this file.

## Appendix

### A. The call lists in full

**Rung A, version 1: 55 calls** (first-version, 8.4)

```
arch_prctl chdir chmod clock_gettime clock_nanosleep clone close connect dup2 epoll_create1 epoll_ctl
epoll_pwait eventfd2 execve exit exit_group fcntl fstat futex getcwd getdents64 getpid getrandom getsockopt
gettimeofday ioctl kill madvise mkdir mmap mprotect munmap newfstatat openat pipe2 poll pread64 read readlink
recvfrom rename rmdir rt_sigaction rt_sigprocmask rt_sigreturn rt_sigsuspend setsockopt socket symlink umask
uname unlink vfork wait4 write
```

**Rung B: 153 calls, not yet frozen.** The first 125 passed the tests of section 2.2 as the list `B`. Fifteen were added and measured by the checker of this plan. Thirteen were added by rule and wait for the gate of section 2.1, rule 10: `alarm chown lchown mknodat msync pause sync syncfs timer_create timer_delete timer_getoverrun timer_gettime timer_settime`.

```
accept4 access alarm arch_prctl bind brk capget chdir chmod chown clock_getres clock_gettime clock_nanosleep
clone close connect creat dup dup2 dup3 epoll_create1 epoll_ctl epoll_pwait epoll_wait eventfd2 execve exit
exit_group faccessat2 fadvise64 fchdir fchmod fchmodat fchown fchownat fcntl fdatasync fgetxattr flistxattr
flock fstat fstatfs fsync ftruncate futex getcwd getdents64 getegid geteuid getgid getgroups getpeername
getpgrp getpid getppid getrandom getrusage getsockname getsockopt gettid gettimeofday getuid getxattr
inotify_add_watch inotify_init inotify_init1 inotify_rm_watch ioctl kill lchown lgetxattr link linkat listen
listxattr llistxattr lseek lstat madvise mkdir mkdirat mknodat mmap mprotect mremap msync munmap nanosleep
newfstatat open openat pause pipe2 poll prctl pread64 prlimit64 pselect6 pwrite64 pwritev read readlink
readlinkat recvfrom recvmsg rename renameat2 rmdir rt_sigaction rt_sigprocmask rt_sigreturn rt_sigsuspend
sched_getaffinity sched_yield sendfile sendto set_robust_list set_tid_address setitimer setpgid setresgid
setresuid setsid setsockopt shutdown sigaltstack socket socketpair stat statfs statx symlink symlinkat sync
syncfs sysinfo tgkill time timer_create timer_delete timer_getoverrun timer_gettime timer_settime umask uname
unlink unlinkat utimensat vfork wait4 waitid write writev
```

**Rung C: 188 calls.** The list `C` of the test in section 2.2 had 178 of them; `fork` and the nine later additions of rung B that it lacked (`alarm chown fchownat lchown mknodat msync pause sync syncfs`) were added after it.

```
accept accept4 access alarm arch_prctl bind brk capget capset chdir chmod chown clock_getres clock_gettime
clock_nanosleep clone close close_range connect copy_file_range creat dup dup2 dup3 epoll_create epoll_create1
epoll_ctl epoll_pwait epoll_pwait2 epoll_wait eventfd2 execve exit exit_group faccessat2 fadvise64 fallocate
fchdir fchmod fchmodat fchown fchownat fcntl fdatasync fgetxattr flistxattr flock fork fstat fstatfs fsync
ftruncate futex getcwd getdents64 getegid geteuid getgid getgroups getpeername getpgrp getpid getppid
getpriority getrandom getresgid getresuid getrusage getsockname getsockopt gettid gettimeofday getuid getxattr
inotify_add_watch inotify_init inotify_init1 inotify_rm_watch ioctl kill lchown lgetxattr link linkat listen
listxattr llistxattr lseek lstat madvise memfd_create mkdir mkdirat mknodat mmap mprotect mremap msync munmap
nanosleep newfstatat open openat pause pipe2 poll ppoll prctl pread64 prlimit64 pselect6 pwrite64 pwritev read
readlink readlinkat recvfrom recvmsg rename renameat renameat2 rmdir rt_sigaction rt_sigprocmask rt_sigreturn
rt_sigsuspend sched_get_priority_max sched_get_priority_min sched_getaffinity sched_getparam
sched_getscheduler sched_setaffinity sched_setscheduler sched_yield sendfile sendmsg sendto set_robust_list
set_tid_address setfsgid setfsuid setgid setgroups setitimer setpgid setpriority setregid setresgid setresuid
setreuid setsid setsockopt setuid shmat shmctl shmdt shmget shutdown sigaltstack signalfd4 socket socketpair
stat statfs statx symlink symlinkat sync sync_file_range syncfs sysinfo tgkill time timer_create timer_delete
timer_getoverrun timer_gettime timer_settime umask uname unlink unlinkat utimensat vfork wait4 waitid write
writev
```

One call was let through in every test and is on no list: `restart_syscall`. Linux uses it by itself to go on with a sleep after a signal. Our world kernel does the same with its restart rule (first-version, 8.2).

### B. The filter tool of section 2.2

`bench/refuse.py LIST -- COMMAND`: on Linux, every call that is not named in the file LIST answers -38 for COMMAND and everything it starts. `syscall_64.tbl` is the call table from the Linux source.

```python
#!/usr/bin/env python3
import ctypes, os, re, struct, sys
numbers = {}
for line in open(os.path.join(os.path.dirname(__file__), 'syscall_64.tbl')):
    m = re.match(r'^(\d+)\s+(common|64)\s+(\S+)', line)
    if m: numbers[m.group(3)] = int(m.group(1))
names = sorted(set(open(sys.argv[1]).read().split()) | {'restart_syscall'})
assert sys.argv[2] == '--' and len(names) <= 250
def ins(code, jt, jf, k): return struct.pack('HBBI', code, jt, jf, k & 0xffffffff)
prog = ins(0x20, 0, 0, 0)                                   # load the call number
for i, n in enumerate(names):
    prog += ins(0x15, len(names) - i, 0, numbers[n])        # on the list: jump to "allow"
prog += ins(0x06, 0, 0, 0x00050000 | 38)                    # not on the list: answer -38
prog += ins(0x06, 0, 0, 0x7fff0000)                         # allow
buf = ctypes.create_string_buffer(prog, len(prog))
class Filter(ctypes.Structure):
    _fields_ = [('len', ctypes.c_ushort), ('filter', ctypes.c_void_p)]
f = Filter(len(prog) // 8, ctypes.cast(buf, ctypes.c_void_p))
libc = ctypes.CDLL(None, use_errno=True)
assert libc.prctl(38, 1, 0, 0, 0) == 0                      # no new rights for children
assert libc.prctl(22, 2, ctypes.byref(f), 0, 0) == 0        # install the filter
os.execvp(sys.argv[3], sys.argv[3:])
```

How the tests ran: the 12 programs are the checker's script of the research (`r2-check-linux-tools/stub/smoke.sh`), run as `smoke.sh FOLDER refuse.py LIST --`. An agent turn is the checker's test gateway (`r2-check-any-ai/lab/chk.py`) with its fake model that asks for one file write, and the agent started as in tests UB6 and UB7 behind `refuse.py LIST --`. Refused calls were counted by running the same under `strace -f -e status=failed`. The home folders of a filtered and an unfiltered run were compared as lists of kind, rights and path.
