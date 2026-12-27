# Pilot OS: the road after version 1

*Pilot OS is a working name. This is a plan, written on 24 December 2026 while version 1 was being built. Nothing in it is a result. Facts: [research.md](../research.md) and [research-2.md](../research-2.md). Version 1: [first-version.md](../first-version.md).*

**What this file decides**

- The stages from version 1 to a system that people and companies use. For each stage: what is built, the tests that end it, what it needs from outside, what may be said in public then, and when we stop or change course.
- What the first public release contains. The other plan files point here for that.
- The order of the build workflows after version 1, and the one table of trusted lines for all plan files (question Q3).
- The one list of numbers and names that all plan files use (section 8).
- Which rivals we measure against, and what we must show before they do.

**What it leaves open**

- The owner's decisions. They are in [decisions-for-the-owner.md](decisions-for-the-owner.md). The table after the stages says by which stage each one is needed.
- The exact build rules of each block. They are in the plan files of this folder: [speed.md](speed.md) (world copies, the call path, the benchmark), [linux-programs.md](linux-programs.md) (the lists of Linux programs, the Linux guest), [any-ai.md](any-ai.md) (the model door, agent programs, MCP). Where such a file defines a test more exactly, its text holds.
- Eight open questions (section 6) and every number marked "estimate".

**How to read it.** `(research-2, speed, finding 4)` points into research-2.md. "Checker" means the second agent that tried to refute each finding; its corrections are used here. "Opened" means a source that was read on the day of writing. An estimate is our own guess. A measurement replaces it as soon as one exists, and no estimate is ever quoted in public ([claims.md](claims.md)).

## 1. The goals, and what the evidence allows

| Goal of the project | What cannot be promised | The nearest thing that can be built and measured | Stage |
|---|---|---|---|
| Every tool that Linux runs also runs here | No system that is not Linux runs them all. gVisor fully supports 228 Linux calls and partly 68 after eight years. Microsoft stopped translating calls and put a real Linux kernel into a virtual machine (research-2, Linux programs, findings 5 and 8) | A public list of tested programs that grows with every release. Everything else through a real Linux as a guest, on real PCs with an Intel processor, if its kernel part fits under the line limit | 2, 3, 5 |
| Agents work far faster than on Linux or Windows | The model takes most of the time. In a GitHub sample of June 2026 model calls took 85.4% of the time and tools 4.7%. A faster system wins about 5% in such sessions and under 4 times in the most set-up-heavy batch jobs. Our Linux layer costs more per call than Linux (research-2, speed, findings 1, 2 and 11) | Workspaces that are copied, reset and taken back in milliseconds instead of built again in seconds. One number per operation, against the best Linux tools. Later: fewer model calls per task, measured. No comparison with Windows is planned: the research found only old single reports, and we would have to measure both systems on one machine ourselves (research-2, speed, check of claims) | 2, 3 |
| It feels native for agents, with nothing in their way | "No limits" is false. What leaves the computer passes the door | Full root inside. No questions inside the world. Errors that name the next step. Only what leaves can be held | 1, 2 |
| It works with any AI, by API key or in other ways | "Any AI in any way" cannot be tested. The makers themselves do not support any agent with any model (research-2, any AI, checker's added facts) | A door that passes four model API formats on unchanged. MCP for tools. ACP, a way for one program to drive a coding agent. A public list of tested agents and services | 2, 3 |
| Browsers and every programming language run, new ones too | A language runs when its tools pass a test here. A browser needs about 100 Linux calls and much more (research-2, Linux programs, finding 10) | Language tools on the tested list. Headless Chromium with CPU rendering. Programs from new languages such as Rattle as test cases | 2, 3 |
| Large companies want to work with it | Companies came to projects with many users, to projects their own product already ran on, or to rare teams. We found none that came to a new kernel (research-2, companies, findings 3 to 5) | Counted users. One safety result that others do not show, with a standing break-in challenge and an outside review. A plug-in so that other products can run on it | 2, 3, 7 |

## 2. The stages

These are stages, not dates. A stage starts when the one before has passed. Stages 2 to 5 have a review point: if the stage has not passed after the time named in it, the owner decides whether it goes on, shrinks or stops. All such times are our own proposals.

| Stage | In one line | Passed when |
|---|---|---|
| 1. Version 1 | The promise holds in tests, in an emulator | every test of first-version, section 16, passes, and every broken build that test T23 names fails |
| 2. First public release | An image that a person runs the same day on the PC they own, with an agent inside | R1 to R11 pass |
| 3. Proof | Others attack it, review it and use it | V1, C1 to C4 and D1 to D3 pass |
| 4. First real PC | One or two named Intel models, network by cable | M1 to M5 pass |
| 5. Linux guest and Wi-Fi | Docker and graphics-card programs in a real Linux inside a world | G1 to G6 pass |
| 6. Normal PCs | Signed start; strangers install it | I1 and I2 pass |
| 7. The end goal | A company's product runs on it, or companies pay | one named company, with its permission |

design.md has six stages. Its stage 2 is split here into stages 2 and 3, because the research asks for a break-in challenge, an outside review and a demand test before more is built. Three things in this table are the owner's to confirm, because design.md is the owner's text: the split itself; the name of the last stage, which design.md calls "Rival of Linux" (decision 16); and "approve by phone", which design.md has in stage 2 and which is in no stage here, because no finding asks for it and people approve 93% to 97% of prompts anyway (research-2, any AI, finding 13) (decision 17).

**Which decision is needed when**

| Decision | Needed before | What stops without it |
|---|---|---|
| 10 (patent) | anything that is not yet public is pushed: the code, this folder, the build notes | nothing stops; but pushing is a publication and cannot be undone |
| 8 (dated notes), 9 (second copy) | now | nothing stops; a loss cannot be repaired later |
| 5 (benchmark machine), 11 (money) | workflow N1, right after version 1 | no first public release: R1 and R6 need a machine with hardware virtualization |
| 15 (which wish gives way when lines run out) | workflow N0b has counted | the order of question Q3 is used |
| 1 (licence), 2 (name), 4 (Arm), 13 (counting users), 14 (agent programs in the image), 28 (what lies in the image) | the first public release | no release (1); or the default of each |
| 6 (keys for real services) | test R4 | R4 runs with the test model server only, and the release says so |
| 18 to 21, 25, 26 (design choices of the release) | the workflow that builds each | the default named in each |
| 7 (prize), 12 (second person), and again 11 | stage 3 | no challenge; no review, so stage 3 cannot pass and the road ends there |
| 9 again: an account at a second host for downloads | workflow N6 | one download place only; R7 fails |
| 16, 17, 30 (wording of design.md and README) | those files are changed | the present text stays, with the faults that changes-to-v1.md names |
| 22, 23, 24, 27 | the step each belongs to | the default named in each |
| 3 (who holds the rights) | the first contract, grant or investor; at the latest stage 6 | no signed start |

### Stage 1. Version 1

- **Built:** what first-version.md says. Nothing is added.
- **Tests:** every test of first-version, section 16, on the normal build. Every broken build fails at its named check (T23). The commands are in first-version, 15.2. The counts of tests and builds are not written here: they changed twice on the day this file was written.
- **Alongside, needing nothing from version 1:** workflow N0a (section 3) rescues the research test programs now. A first round of the talks of test D2 can start: talks need no build.
- **Needs from outside:** nothing for the build. It runs in an emulator on the build machine.
- **May be said:** the entries of claims.md whose own condition is met. This is not a release: first-version, section 1, forbids one here.
- **Stop or change:** first-version, 15.1: stop after a finished step and say which one. If a question in 17.2 gets the answer no, that file changes first.

### Stage 2. First public release

One image. A person downloads it, starts it the same day on the PC they already own, and lets an agent work inside it.

**Built** (workflows N1 to N7, section 3). This list is the one answer to "what is in the first public release"; the other plan files point here.

1. Version 1 runs with hardware virtualization (N1).
2. A longer list of Linux programs: git, Python, a C build, and agent programs. This is rung B of linux-programs.md (N2). The tools reach their package places through plain addresses with shipped settings, as version 1 does for npm.
3. An agent program inside Pilot OS that reaches its model through the door: version A of any-ai.md, section 2 (N3). No real key is typed into Pilot OS; a real model service is reached through a relay on the user's own computer (Q5).
4. World copies, and the newest moments kept in memory: speed.md, section 2 (N4). If they do not fit or are not done in time, the fallback of speed.md, 2.14, holds.
5. The public benchmark set, with its scripts: rows B1 to B17 of speed.md, 8.3 (N5).
6. The download: image, launcher, relay, limits page, checksums, two download places (N6).
7. MCP in the old and the new style; `pilot-mcp` and `pilot-acp` inside a world (N7).

**Not in it,** although an earlier draft of one of the plan files had it: names with `https` (any-ai.md, step VB1); the page for clock reads (linux-programs.md, 3.2); several processors; AVX; files loaded from disk; editing places on the screen (a new place is added with the image tool while Pilot OS is stopped: any-ai.md, DP13).

**On which computers the image runs fast.** QEMU can use the processor's virtualization only for a guest of the same processor family. On an Arm host, KVM, Apple's Hypervisor framework and the Windows Hypervisor Platform run Arm guests only (QEMU's build file `meson.build` and its page on accelerators, opened 24 December 2026). Pilot OS is an Intel and AMD (x86-64) system. So:

| The person's computer | How the image runs | Speed | Known today |
|---|---|---|---|
| Linux on an Intel or AMD processor | QEMU with KVM | hardware speed | not tested; first target |
| Windows on an Intel or AMD processor | QEMU with the Windows Hypervisor Platform | hardware speed | not tested |
| Mac with an Intel processor | QEMU with Apple's Hypervisor framework | hardware speed | not tested; listed only if a tester has one |
| Mac with an Arm processor, other Arm computers | QEMU in software emulation | slow | in an earlier test of this project npm ran 26 to 39 times slower in emulation on an Intel host (research-2, speed, finding 12); no script of that test is in the repository, so N0a repeats it; not measured on Arm |
| A rented cloud machine | fast only where the provider passes virtualization on, for example AWS on listed Intel types; by third-party reports not Hetzner Cloud (research-2, Linux programs, finding 9) | else slow | not tested |

The host needs memory for a world of about 4 GB, because all files of a world are kept in memory until files can load from disk (linux-programs.md, 2.4 and 3.5): about 8 GB of RAM (estimate).

Version 1 is built and tested in emulation only. Two things can fail on the fast hosts and are tested first. One: version 1 refuses to start without NX, FXSAVE, SSE2, SMEP, SMAP and RDRAND (first-version, section 4), and nobody knows yet which PCs lack one of them. Without UMIP it starts and says so; the release names that limit. Two: version 1 needs QEMU's imitated Intel IOMMU. Its start code has conditions only for interrupt remapping, which version 1 switches off, and names no accelerator that it would refuse (files `hw/i386/x86-iommu.c` and `intel_iommu.c`, opened 24 December 2026). But it was never run with KVM or with the Windows or Apple accelerator here.

**What the research says about Macs with Arm processors.**

- Our image can only be emulated there (see above). An Arm Mac needs an Arm version of our kernel: new start code, new kernel entry and a new device fence. That is the owner's decision 4.
- Rivals run an Arm kernel on such Macs: Apple's own container tool starts one small Linux virtual machine per container and runs x86 programs through Rosetta; Docker's free sandbox tool runs on macOS; TimeTravelContainer runs on Apple silicon through Apple's hypervisor (research-2, Linux programs, findings 8 and 13; companies, finding 6).
- A virtual machine inside a virtual machine needs an M3 chip or newer and macOS 15 (research.md, other systems, checker's additions). That matters for a Linux guest, not for this stage.
- How many people this leaves out: in Stack Overflow's 2025 survey about a third of developers used macOS at work (32.9%, taken from write-ups of the survey; the survey's own page could not be opened from here; not every Mac has an Arm processor).

**QEMU is a wall of this release, and a weak one in emulation.** An agent with root in a world that breaks QEMU reaches the user's own computer and files. QEMU's security page says: "Bugs affecting the non-virtualization use case are not considered security bugs at this time", and users of that mode "must not rely on QEMU to provide guest isolation or any security guarantees" (file `docs/system/security.rst`, opened by the checker of this plan on 24 December 2026; "non-virtualization" is software emulation). research.md reports that an AI agent escaped a QEMU machine with KVM three times in about 12 hours, once through the network code that `-netdev user` uses (agents, checker's additions; a search summary). So the launcher prints a warning in emulation mode, and the limits page carries the line of claims.md, section 4.

**Tests that end the stage.** An outsider can repeat each one with the scripts in the repository.

| Test | Do | Pass |
|---|---|---|
| R1 Hosts | On a Linux PC with an Intel processor, run every test of first-version, section 16, and all broken builds with QEMU using KVM. Repeat on every other kind of host we want to name | All pass, and every broken build fails at its named check. A host kind is named in the release only if this passed on it. For Arm: T01, T04 and T11 pass in emulation and the launcher prints the warning |
| R2 Programs | Tests UB1 to UB5, UB8 and UB9 of linux-programs.md, 2.4: bash with the GNU tools; git; Python with venv, pip, SQLite, a thread and a child; gcc and make; Node with npm, esbuild and TypeScript; signals; files. T19 and T20 again. The same files run on Linux | The pass rule of linux-programs.md, 2.1: same exit code, same output and the same list of the compared files as on Linux. `/proc/pilot/refused` shows only calls from rung B's "stay refused" list. Each program that passes goes on the public list with version, date and test. Go, Rust and Java join the list when they pass (rung C); the gate does not wait for them |
| R3 Agent inside | Tests A1 and A2 of any-ai.md, section 10, on Pilot OS: Claude Code 2.1.358 with `--allowedTools Write`; Codex CLI 0.180.0 with `--dangerously-bypass-approvals-and-sandbox`, which switches its own sandbox off. (The option `--sandbox workspace-write` of the research's Linux test runs Codex inside its own sandbox, which needs Linux namespaces: linux-programs.md, 2.2.) The model is our test server. Then test A6 (Q1). A3 (Gemini CLI), A4 (opencode) and A5 (goose) join the list when they pass | The five checks of any-ai.md, 10.1: `hello.txt` holds `OK` (the exit code proves nothing: three of five agents ended with 0 without writing the file); the record lists every model call; no key in the world's memory or on the disk; the world kernel's list of refused names holds only the hosts named for that agent; the agent's own sandbox did not start |
| R4 Real services | Tests P1, P2 and P3 of any-ai.md, 10.4, through the door and the relay: a streamed reply; a tool call and its result; an image; the same long prompt twice; a reply longer than five minutes | All five work, the second long prompt reports tokens read from the cache, and no key is in the world. A failed check is named in the release. Without keys from the owner this test is skipped. A skipped R4 counts as passed only if the release says in plain sight: "tested with a test model server only" |
| R5 World copies | W1 to W8 below and W9 to W14 of speed.md, 2.14. In the fallback: the tests of what was built | all pass |
| R6 Benchmark set | B1 to B17 on one named machine with hardware virtualization, five runs each (speed.md, section 8) | An agent that did not write the scripts reruns them from the README alone. Its medians lie within 20% of ours on the same machine (estimate; it holds only on a quiet machine, see the noise rule of speed.md, 5.4). Rows where we lose are printed like the others |
| R7 Same-day run | Someone who has never seen the repository follows only the README: download, check the checksum, start, press G, connect an MCP client, run `echo hi`, go `back`. Then: install one listed agent program inside, point it at the test model server that comes with the download, let it do the task of R3, go `back`. Then: stop, add one place with the image tool, start again | Done within 15 minutes on each named host kind by three fresh agents out of three, and by three people out of three if people are at hand. The 15 minutes are an estimate of "the same day"; the measured time is published. After the place was added, the world's newest moment and its record are as before. Each file is under 2 GiB, the limit for a GitHub release file (research-2, hosting, finding 7). Two download places exist |
| R8 MCP in both styles | T18 again with one old-style client (the official Python client 2.4.1) and one client of revision 2026-07-28 (any-ai.md, 5.3) | Both list the tools and call each once |
| R9 Limits | Compare the release text with claims.md, section 4 | Every line there that is still true is in the README and in the release note |
| R10 Claims and ship | Run the check of claims.md. Build with `--ship`. Run T22 and T23. Run `licences.py` over every program in the release image | Every public sentence has its entry and its evidence. A licence file is in the repository. The owner has answered decision 2 on the name, whatever the answer. Every program in the image has its licence text, and every GPL or LGPL program its source or a written offer (changes-to-v1.md, L-08) |
| R11 A night of calls | Test MD18 of any-ai.md: a scripted agent makes model calls for 8 hours on the release image | The door refuses none because a record share is full. The release note names the image's `record_mb` and how many model calls a world can make before its share is full (any-ai.md, DP8) |

World copies. A copy is a second world that starts as an exact copy of a running one and shares memory with it until one of them writes. The rules are in speed.md, section 2. A trial copy is a copy that cannot send until it is kept.

| Test | Do | Pass |
|---|---|---|
| W1 | World A runs Node with 1 GiB in use and a counter. Copy A to B | Both counters go on from the same value. The memory sums of A and B are equal at the moment of the copy. The time from the request until both run is printed, split into "save" and "copy" |
| W2 | B writes every page, once through its world kernel and once from a Linux program. Then B writes one page in each 2 MiB region | A's memory sum is unchanged. The time per GiB and per write is printed. On Linux a full rewrite costs about 0.6 s per GiB (research-2, speed, finding 5) |
| W3 | Remove B | The count of free memory frames is as before W1. The time per GiB is printed |
| W4 | Make 100 trial copies of a world that has its packages installed. Run `npm test` in each | 100 times `2 checks passed`. Total time and peak memory are printed |
| W5 | Write marker values in A after the copy, and in B. Run the attack kit of T04 in B | No marker of A is in B and none of B is in A. The floor's markers are unchanged. Broken build `bad_copy_shared` (no copy on write) fails here |
| W6 | With worlds made from one template, or a trial copy after `keep`: T13 (a) with a copy in place of `back`; T14 with copies; T16: read from news in A, copy, pay in B. And one send from a trial copy before `keep` | One payment in the bank's log. One total for all copies. B's payment is held as "has read news": the label is one for all worlds and copies. The send from the trial copy is held as "trial copy". Broken builds `bad_copy_once` and `bad_copy_label` fail here |
| W7 | Read 32 bytes from `/dev/urandom` in A and in B right after the copy | They differ. B has a new `epoch`. Programs that keep their own random state may still repeat it; the test lists which run-times do, and the release says so (first-version, 18.1) |
| W8 | 2,000 simulated power cuts during copies, in floorsim | None of the faults of first-version, 15.5 |

The benchmark set. speed.md, section 8, is its one definition: the method, the three systems per row, and the rows. In one line each:

| Row | Operation |
|---|---|
| B1 | A new workspace with all packages ready, against npm, bun, copies, snapshots and overlay mounts |
| B2 | From request to the first output of a clean workspace, against `docker run`, runc and bare namespaces |
| B3 | Copy a running workspace with 1 GiB in use; the copy rewrites all of it; it is kept; it ends |
| B4 | Go back after a wrecked workspace: from memory, from memory after changes, from disk |
| B5 | 100 trial copies that each run the tests |
| B6, B7 | Start a small program 1,000 times; start Node and Python fresh and from a ready copy |
| B8 | `npm ci --offline` with a warm cache, command and save |
| B9 | Build a small Go program in a fresh copy with a warm build cache (when Go is on the list) |
| B10, B11 | Compile and test on one processor; one Linux call in a loop |
| B12 | Save a step: standstill, what running programs pay after it, bytes written |
| B13 | Memory of one idle copy |
| B14 | Time to the first byte of a model reply through the door, and direct |
| B15 to B17 | Files; search with ripgrep; fetch 100 MB through the door |

**Needs from outside.**

- One computer with an Intel processor, Linux and KVM, for N1 and N5. GitHub's hosted test machines may do for pass and fail: they are free for public repositories, have 4 processors and 16 GB, and GitHub's documents speak of hardware acceleration. One trial job must first show `/dev/kvm` there (research-2, hosting, checker's added facts). They are shared virtual machines, so published numbers need one named machine on which Linux runs on the hardware itself (decision 5; speed.md, 8.1).
- One Windows PC and one PC with an AMD processor for R1. Without them those hosts are not named.
- API keys for R4, given only through the secure form (decision 6).
- The owner's decisions in the table above.
- Three people who have never seen the project, for R7. Without them, agents only.

**May be said after it has passed:** the entries of claims.md whose own condition is met, with the lines of its section 4. The plain summary: what runs, on which hosts, with which agents, the measured numbers with their scripts, and where it is slower than Linux.

**Stop or change.**

- If version 1 does not pass R1 with KVM after two rounds of fixes, there is no release. An emulation-only image would be the slow path and is not announced.
- If no agent program passes R3, there is no release (first-version, section 1).
- If no named benchmark machine exists when N4 ends, the owner chooses between a release without any number about Pilot OS and no release.
- World copies: the one fallback rule is in speed.md, 2.14. In short: if the lines for all of it do not fit, or the work is not done 8 weeks after N1 to N3 have passed, the release goes out with held moments and `back` from memory only, or with version 1's `back`; no public text then leads with copy speed.
- If `npm ci` takes more than 2 times as long as on Linux (B8), the release note opens with that limit. If it takes more than 5 times, the release waits for N11. The two thresholds are our own. They come from WSL 1, which was 2 to 5 times slower than Linux on such work and was replaced (research-2, speed, finding 12; research.md, other systems, finding 8). Our own estimate for the first release is 1.5 to 2.5 times (speed.md, 5.5).
- If there is no release, for any of these reasons, the owner chooses among the four paths named under stage 3.
- Review point: 6 months of work after version 1 has passed.

### Stage 3. Proof

Nothing large is built until three questions have answers: does it hold against attackers, does an outside person agree, and does anyone use it?

**Built** (workflows N8 to N12): the challenge server; the packet for the reviewer; fixes for what users and attackers find; the sandbox plug-in for other products; a wider programs list with headless Chromium and databases (rung C of linux-programs.md); the speed of the Linux layer. The tests of N10 to N12 and the plug-in test K1 are not gates of this stage. Each program and each plug-in joins the public list when its test passes.

**Tests that end the stage.**

| Test | Do | Pass |
|---|---|---|
| C1 Challenge works | Run the attack kit of T04 through the public entry of the challenge server | Same result as T04 |
| C2 A break-in would be seen | On a second server built with the broken build `bad_map`, a script reads the secret and hands it in | The claim is accepted. This shows that the prize can be won when the floor has a hole |
| C3 Open counts | Read the challenge page | It shows the prize, the rules, the checksum and version of the image, the version of QEMU and its accelerator, the number of sessions, steps and addresses, and the date of the last reset. It never says "unbreakable" |
| C4 It has stood open | The challenge has been open for at least 60 days (a proposal) | The counts are published, whatever they are |
| V1 Outside review | One person from outside with kernel or security experience reads the floor at a named commit: boot, kernel, history with histfmt, door, screen, sender, and the shared parts abi, checks, rt and seal. They may also attack it | Their report is public with every finding. It says for each outside library of the floor "reviewed", "not reviewed" or "replaced"; the sender's encryption library is one of them (Q5). Each serious finding is fixed or stands in the release as open |
| D1 Weekly users | Count for 12 weeks from the release day | 25 different people ran it in each of four weeks in a row (the number is from design.md). What counts depends on decision 13: with named testers, 25 of them report in each of four weeks; with a count that users switch on, the count; with downloads only, D1 cannot be checked and is not a gate, and the raw download counts are published |
| D2 Talks | Ask 10 to 20 people who let agents work alone today the same questions (research-2, companies, open questions). The questions and the answers are published without names | At least 5 name a job for which they keep using it and agree to be asked about it by others. A foundation such as CNCF asks for 5 to 7 such adopters (research-2, companies, finding 7) |
| D3 Fair comparison | One task set, fixed in the repository before the release, picked from a public source by an agent that did not build Pilot OS. Run it on Pilot OS and on Linux with: a virtual machine whose snapshots include memory (smolvm or microsandbox); OpenShell; TimeTravelContainer; Docker's sandbox tool. The model is named, or it is the test server; tool time is reported apart from model time. Both sides are compared on both lists: the points of section 4, and what the other side is strong in (programs that run, hosts, set-up time, speed) | "We clearly win" is defined in numbers before the run (proposals): at least two points of section 4 that no tool on the other side shows, and that at least 5 people in D2 named as their reason; every task that passes on Linux passes here; the tool time of the set is at most 1.5 times Linux's, measured with the test server, so that the model's time cannot hide it. If one of the three fails, D3 fails |

C1 to C3 show that the challenge can be won and is counted. They are not proof that the system is safe, and neither is C4 (claims.md, rule F9).

The rules of the challenge, as a proposal for decision 7: the target is a secret value that only the floor holds, and its SHA-256 is published. Whoever hands in the value has won. Other break-ins (a changed record that the checker accepts, a send against the rules, a world that runs after Stop) are confirmed by replay and listed with thanks. Reports without a working proof are closed unread: curl ended its paid programme in January 2026 because of low-quality AI-written reports (research-2, companies, finding 12). The server must be ours. In a copy on the attacker's own computer the secret is not secret, because whoever controls the host can read it.

**The server is part of the target, and the rules must say so.** The secret lies in the memory of the QEMU process. Whoever breaks QEMU or the host reads it without touching the floor. So: the server runs QEMU with KVM, never in emulation, with a current QEMU, without `-netdev user` on the attacker's side, and with nothing else on the host. The rules say that a break of QEMU or of the host also yields the secret, and what it earns (proposal: it is listed, with a smaller fixed sum; a break of the floor must replay on a clean copy). With a prize that pays itself (decision 7, option D) a hole in QEMU takes the money at once.

**Needs from outside.**

- A reviewer. This is the second human the research asks for first (research-2, companies, finding 11). The only prices the research found are for whole audits: those arranged by OSTIF cost $74,000 on average in one programme, and one quote fell from $143,000 to $71,000 (finding 14). No price for a single reviewer was found. Whether a grant pays for the review of code that is mostly written by AI is open: NLnet pays human work of 5,000 to 50,000 euros, and one of its posts is reported to say that work mostly made by AI is not eligible (finding 10, not checked at the source). Ask the fund before planning on it.
- A rented machine with hardware virtualization for the challenge, its monthly cost, somebody who operates a public server that runs attackers' code, a privacy note for the addresses it stores, and the prize (decision 7).
- People for D2.

**May be said after it has passed:** the entries of claims.md whose own condition is met.

**Stop or change.**

- **If D1 to D3 fail,** stage 4 does not start. The owner then chooses, with the numbers in hand: (a) keep the one job where the numbers were best and drop the rest; (b) put the work into the plug-in, so that Pilot OS runs under products people already use; (c) publish the results and the write-up and pause; (d) end the project. The research found no evidence of demand for a system like this (research-2, companies, open questions), so this outcome is likely enough to plan for.
- **If there is no reviewer 6 months after the release** (a proposal), stage 3 ends as "not reviewed". The owner chooses among the same four paths, and stage 4 does not start. With the defaults of decisions 11 and 12 (no money, no second person) this is what happens.
- **If the secret is read,** the prize is paid, the hole and its fix are published, and the count starts again from zero. Two holes in the same part mean that part is designed again before any new public text about it.
- **If the review finds a fault in the design** and not only in the code, it is fixed before stage 4.
- **If a rival ships the points of section 4,** this file is read again within two weeks and what remains ours is written down. If nothing remains, the owner decides. The watch list is the table of section 4, most of all Airlock, FrankenOS, AaOS and nanvix/hv.
- Review point: 9 months after the release (a proposal).

### Stage 4. First real PC

- **Built:** start from a USB stick on one or two named Intel models; a disk driver and a network driver for cable, each a floor program behind the IOMMU; the keyboard of that model; interrupt remapping and the usual processor protections, which first-version, 18.1, asks for before a real PC; disk encryption; several processors; an installer; editing places on the owner's screen, because a real PC has no system below it from which the image tool could run; a record that can be closed and continued (N17), if it does not exist yet; a way for an agent to drive and measure the test PC from afar. All of the floor work here is trusted code and none of it is estimated; it is likely the largest block.
- **Tests:** M1: every test of first-version, section 16, on the PC where it applies. M2: T05 with a real network card. M3: 100 real power cuts while steps run; the disk opens every time and `check.py` is content. M4: the same on a second unit of the model. M5: for 30 days a scripted agent runs a fixed daily task set on the PC, and one person uses it for their own work; `check.py` runs after every day; no day's check fails and no step whose result was seen is missing.
- **Needs from outside:** money for two units of the named model; a person's hands for power cuts and keys. SlopOS reached an installable system on one laptop only after a year of work, and 8 of its 17 builds there failed on bugs the emulator had rarely shown (research.md, real PC, findings 2 and 3). The research calls "installable on one or two named machines within about a year" realistic (same findings); that is another project's history, not a promise.
- **May be said:** claims.md, entry 2.37. From here on you trust the floor, its libraries (about 260,000 lines today, mostly encryption: first-version, 14.1), the PC's firmware and its processor, and nothing above them.
- **Stop or change:** if the first model does not pass M1 to M3, try one other model. If that fails too, Pilot OS stays a virtual machine image and a plug-in. Review point: 12 months of work on the first model (a proposal, from the anchor above).

### Stage 5. Linux guest and Wi-Fi

- **Built:** the small part of a hypervisor that the kernel needs, so that a world can run a real Linux kernel as a guest. The guest lives inside a world and never above the floor. The design, its steps H0 to H5 and its machines are in linux-programs.md, section 5. Intel processors first; no guest on AMD processors until a second back end is built. Later a graphics card handed to the guest on a named PC. Wi-Fi with OpenBSD's drivers, as design.md plans.
- **Tests:** G1: Docker's own check script passes in the guest. G2: `docker run hello-world` and `docker build`. G3: two containers talk over a bridge. G4: a Debian system starts and `apt install` works. G5: a bpftrace one-liner prints events. G6, on a named PC only: `nvidia-smi` shows the card in the guest and a CUDA sample runs (research-2, Linux programs, table).
- **Needs from outside:** a real PC with virtualization. As a virtual machine image Pilot OS cannot count on a guest (research.md, other systems, checker's additions). The research's anchor for time: 2 to 4 months to a first start of a guest once a hypervisor exists (research-2, Linux programs, recommendation).
- **May be said:** claims.md, entry 2.38.
- **Stop or change:** if the kernel's part does not fit under its line limit, there is no hardware guest. By today's estimates it does not fit next to everything else (Q3). Then Docker with all features stays outside Pilot OS, and the public text says so. Review points: one for each step H0 to H5 (linux-programs.md, 5.7).

### Stage 6. Normal PCs

- **Built:** more models; signed start, so that a PC with Secure Boot starts Pilot OS without changes to its settings.
- **Tests:** I1: 8 of 10 strangers install it on a listed model within 30 minutes without help (estimate). I2: a PC with Secure Boot on starts the signed image.
- **Needs from outside:** a registered company; a certificate; two security contacts; a person who understands the start code and answers for it. The reviewers of start code reject work made mostly by AI without that, warn about one-person projects, and may take two to three months (research.md, other systems, finding 14; real PC, finding 17).
- **The odds, plainly:** no small system in the research reached "most PCs". Redox has no machine rated "Recommended" after ten years: of its 18 newest hardware reports 8 are "Booting" and 10 "Broken" (research.md, real PC, finding 4). Drivers are most of Linux's code.
- **Stop or change:** without a company and such a person, users switch Secure Boot off or add their own key, as in stage 4. If more models do not come, Pilot OS stays at named models, and the public text says so.

### Stage 7. The end goal

- **Passed when:** one company's product runs on Pilot OS in public, with the company's permission, or companies pay. design.md names this stage "Rival of Linux"; the research found no new system since 2015 that took Linux's place (section 5). Which name the stage carries in public is the owner's decision 16.
- **Needs from outside:** a company to sign contracts. For a paid offer in the European Union, a lawyer for the Cyber Resilience Act. By secondary sources it names operating systems and hypervisors and applies in full from 11 December 2027; the legal text was not read, some duties may start earlier, and open-source software has its own chapter (research-2, companies, checker's added facts). So a lawyer is asked at the first public release too.
- **What the evidence says pays:** a hosted service, hardware with a partner, or paid support. A system given away as a download does not pay for itself (research-2, companies, finding 5).

## 3. The order of the build workflows after version 1

"Trusted lines" are lines of the floor, which may have 12,000 in all, with a limit for each part (first-version, 14.1). These limits are fixed. Every figure in that column is an estimate until N0b has counted. Parts that are not trusted (the world kernel, `port`, `net`, tools on the host, programs in a world) cost none. The table of question Q3 splits the figures by floor part.

| No | Builds | Needs first | Tests | Trusted lines |
|---|---|---|---|---|
| N0a | Rescue: the research test programs copied into the repository; the emulation test repeated with a script; the gate for the rung lists | nothing; now | the scripts run from the repository | 0 |
| N0b | The count: lines used and free per floor part | version 1 | T22 | 0 |
| N1 | Version 1 with hardware virtualization; the launcher; the first numbers (X3 of speed.md). Begun on 27 December 2026: every test that is written passes on GitHub's machines with KVM, and the package starts there with KVM and on Windows with WHPX ([tried.md](../build-notes/tried.md), section 3) | N0b; a computer with KVM | R1, which waits for T04 and T05 | 0 to 100 |
| N2 | Programs: rung B of linux-programs.md | version 1 | R2 | 0 |
| N3 | The model door, version A; the agent inside; the relay; `add-place` | N2 | R3, R4, R11, A6 | about 1,000; at the least about 650 (any-ai.md, 2.5) |
| N4 | World copies; moments in memory; more than two worlds | N0b, N1 | R5 | 1,250 to 1,800 (speed.md, 2.14) |
| N5 | Benchmark set | N1, N4 | R6 | 0 |
| N6 | The download | N1 to N5 | R7, R9, R10 | 0 |
| N7 | MCP in both styles; `pilot-mcp`; the agent launcher; later the sandbox plug-in | version 1 | R8, K1 | about 30 (a tool call from inside a world) |
| N8 | Challenge server | N6; decision 7 | C1 to C4 | 0 |
| N9 | Packet for the reviewer | version 1 | V1 | 0 |
| N10 | Rung C of linux-programs.md: headless Chromium, databases, Go, Rust, Java; the page for clock reads; AVX | N2, N3 | UC1 to UC11 | 100 to 200 for AVX |
| N11 | Speed of the Linux layer; protections against processors that leak data from one program to another (Spectre and its kin; they cost time in each call, so both are designed together; not estimated); several processors | N1, N2 | B6, B8, B10, B11; S1 to S4 | 130 to 250 for the call path; 500 to 900 for processors |
| N12 | Tools with short output; count of model calls per task | N3 | X2 of speed.md, 6.4 | 0 |
| N13 | First real PC | stage 3 passed | M1 to M5 | not estimated; likely the largest |
| N14 | Linux guest | N13, or earlier by decision 22 | G1 to G6 | 1,000 to 1,600 for Intel; 400 to 700 more for a graphics card |
| N15 | Wi-Fi; more models | N13 | per model | not estimated |
| N16 | Signed start | N13; a company | I2 | not estimated |
| N17 | A record that can be closed and continued in a new area | N3 | a world outlives its first record share | not designed; no plan file has it yet. The saves by the timer alone fill about 34 MB a day while a program works ([step-2.md](../build-notes/step-2.md)) |
| N18 | Files that load from disk; worlds larger than memory | N4 | UL1 to UL5 of linux-programs.md | 700 to 1,100; the design is open |
| N19 | The door as an add-on for OpenShell: built, [../build-notes/openshell.md](../build-notes/openshell.md) | the decision function of version 1's door | one held send, one yes, one request in the log | 0 |

N2 and N4 can run side by side: N2 changes only the world kernel, N4 the kernel, history and door. N7 and N9 can start as soon as version 1 has passed.

**N0a. Rescue, now.** Copy the research test programs into the repository: the baseline timers, the call filter, the 12-program test, the test gateway and test model server, the agent scripts, the trace scripts, and the small tests of the plan files and their checkers. They lie in scratch folders that may be cleared (`r2-speed`, `r2-check-speed`, `r2-linux-tools`, `r2-check-linux-tools`, `r2-any-ai`, `r2-check-any-ai`, `plan-speed`, `plan-linux-programs`, `plan-any-ai`, `plan-road`, and the checkers' folders). Without them no Linux baseline can be published (claims.md, rule 1.8). Repeat the emulation test with a script: the same npm job on the machine and in a Linux guest under QEMU's emulation on that machine; until then the figure "26 to 39 times" has no record behind it and is not used in public. Run every script of rung B on Linux under the call filter before that list is frozen (linux-programs.md, 2.1, rule 10). None of this needs version 1.

**N0b. Count.** Run `tools/lines.py` and write down, per floor part, lines used, limit and lines free. Every later workflow gets its budget from this table. On 24 December 2026 only the shared part was counted: 809 of 1,200 (docs/build-notes/foundation.md).

**N1. Hardware speed.**
- Builds: a launcher that finds QEMU, picks KVM, the Windows Hypervisor Platform or Apple's Hypervisor framework, and falls back to emulation with the warning of stage 2. It prints which processor feature is missing when Pilot OS refuses to start; UMIP is not one of them. It asks for the steady-counter flag where the host has it (linux-programs.md, 3.2). It checks once that the firmware hands over with five-level page tables off, as it did in emulation (linux-programs.md, 3.7).
- Why first: a real processor finds faults that emulation hides. And no number from emulation may be published.
- Known times, emulation only: start in 1.7 to 5 s; one entry into a Linux program and back 8.6 to 11.6 microseconds (first-version, 17.1).
- Drop rule: none. Without it there is no release.

**N2. Programs.**
- Builds, all in the world kernel: rung B of linux-programs.md, 2.4. Its list has 153 calls today and is not frozen. Every other call answers a clean "not implemented". Never half of a feature group, such as io_uring or protection keys (research-2, Linux programs, finding 2 and checker's remark 1). Programs from Ubuntu built on glibc, not only small test systems (finding 12).
- Method: first in worldhost on Linux, then in QEMU. Compare every run with Linux and fuzz the calls, as Picobox does (finding 6). The counter of refused calls shows what is missing.
- Each tool reaches its package place through a plain address and a shipped setting, as version 1 does for npm (checked on the build machine for pip, git and go: linux-programs.md, 2.4).
- Cost: no trusted lines. The research estimates 4 to 8 weeks for common tools, and the checker calls that a lower bound (Linux programs, recommendation; checker's remark 3).
- Drop rule: a program that does not pass is left off the list. Only git, Python, the C build, Node and one agent program can hold the release.

**N3. Model door and the agent inside.** The build file is any-ai.md, section 2 (version A). In short:
- Each model service is a place of a new kind with its own address: `10.77.0.i` as in version 1, and also `127.0.0.1` with one port per place, because one agent program takes plain HTTP only from its own machine by its documents.
- The body passes unchanged, in pieces, up to 32 MiB. Headers pass except two fixed lists. The place takes only the paths its rule names.
- A model call is a third kind next to read and send: never held, never answered from the record, limited by calls and bytes in 24 hours, recorded with two record blocks for ever and its bytes in a store that the owner's rule thins.
- A WebSocket request gets the answer 426 from the world kernel.
- Agents run with their own sandbox switched off. The world is the wall.
- A new place is added with the image tool while Pilot OS is stopped; the world is kept.
- No real key in Pilot OS: the relay (Q5).
- Names with `https` are a separate later step (any-ai.md, VB1) and no test of this stage waits for them. They are ended by a small program inside the world, as first-version, 18.2, says.
- Drop rule: a format that cannot pass unchanged is listed as "not yet". "Record first" (first-version, 10.4) is never weakened.
- Before any code: questions Q1, Q2 and Q8 of section 6.

**N4. World copies.** The build file is speed.md, section 2. In short:
- Parent and copy share memory frames and leaf page tables until one writes. Plain copying of page tables cost 9 to 19 ms per GiB on Linux here, and Linux itself does not share them (research-2, speed, finding 5 and checker's added facts).
- A copy starts like a world that was put back: empty spaces, a new `epoch`, fresh random bytes from the kernel.
- The door rules for copies are speed.md, 2.10: one label and one total for all worlds and copies; a trial copy cannot send; model calls are allowed and counted.
- The newest moments stay in memory as shared frames. Going back to them needs no disk and no page sums, if nothing changed since the last save.
- **Any third world needs a new ABI number.** ABI 1 holds exactly two worlds: the start structures, history's two views of world memory, the field `who` and the two record shares, three messages with `full [2]`, one agent port per world, and the strip (first-version, sections 4, 5.2, 9.1, 9.6, 11, 12, 13.1). W1 to W3 can run with the two worlds of ABI 1; W4, B5 and B13 cannot.
- Target time: 2 ms or less for the tables of a copy of a world with 1 GiB in use, plus one record with its flush (speed.md, 2.13).
- Drop rule: the fallback of speed.md, 2.14. And if a copy takes longer than 100 ms after tuning, copies stay a feature, and no public text leads with their speed: a hard-link copy on Linux takes 170 ms and bun with a warm cache 80 ms (speed, finding 4).

**N5. Benchmark set.** Scripts for rows B1 to B17 with one command to run them all (speed.md, section 8). Start from the research programs rescued in N0a. No trusted lines. No drop rule: a row we lose stays in.

**N6. The download.** Two parts, each file under 2 GiB. The system image: floor, world kernel and the small seed of version 1. The programs of rung B: a tree made from pinned Ubuntu packages, which we ship with licence texts and sources or which the user's computer builds from Ubuntu's own servers (decision 28; linux-programs.md, 2.1). Also: the launcher; the relay; the test model server; a README that R7 can follow; the limits page; the table of claims; checksums. QEMU is not shipped: the README names the version and how to install it. A second download place besides GitHub (decision 9).

**N7. Plugs.**
- `port` learns MCP revision 2026-07-28 next to the older ones (any-ai.md, 5.3). `port` is not trusted.
- `pilot-mcp` and `pilot-acp`, ordinary programs inside a world (any-ai.md, 5.4 and 6.2). The launcher is done when goose answers `initialize`, `session/new` and `session/prompt` inside a world, as it did on Linux (research-2, any AI, finding 4).
- The plug-in (test K1): a package for the OpenAI Agents SDK that makes Pilot OS its sandbox (any-ai.md, section 9). K1 passes when the five checks of the SDK's document pass with its scripted model. It needs more than two worlds and the tools `get` and `put`.
- Drop rule: the SDK's document warns that its hooks may change between versions. If the package breaks twice within three months, keep MCP and ACP only, and say in public that the plug-in was dropped.
- Why: gVisor spread because it plugs into systems people already run, not because it could be downloaded (research.md, other systems, finding 17).

**N8. Challenge server.** Builds: the set-up of the server as stage 3 says (KVM, a current QEMU, nothing else on the host), the public page, the check of a handed-in secret. Cost: no trusted lines; one rented machine with hardware virtualization, each month. Tests: C1 to C4. Drop rule: without a server and rules from decision 7 there is no challenge, and the release says so.

**N9. Packet for the reviewer.** Builds: a threat model written by a human (who attacks, and what is protected); the table of first-version, section 3, with the counted lines per promise; the test results; the list of libraries with versions and lines. Cost: none in code. Test: V1. Without a review the line "not yet checked" stays, and stage 3 ends as "not reviewed".

**N10. The wider programs list.** The build file is linux-programs.md, rung C (2.5) and sections 3.2 and 3.4: headless Chromium with `--no-sandbox`, Redis and PostgreSQL with a power cut, Go, Rust, Java, pseudo terminals, the page for clock reads, AVX. A browser needs many hosts, so it needs `https` names (any-ai.md, VB1), a rule for "the open web" as one place, and the rule that a web page cannot call a model place (any-ai.md, DP14). Cost: AVX state in the kernel, 100 to 200 trusted lines (estimate). Time: more likely four to eight months than four to eight weeks (linux-programs.md, 2.5). Drop rule: a program that does not pass stays off the list. Chromium's own sandbox needs rung D or the gVisor trial; until then it runs with that sandbox off, and every text says so.

**N11. Speed of the Linux layer; several processors.** The build files are speed.md, section 5, and linux-programs.md, 3.1 and 3.3. Targets: one Linux call and its reply in 1 millionth of a second or less; `npm ci` within 1.5 times of Linux, which one checker of the research calls a fair target and the other a hope with no comparable system behind it. Drop rule: if several processors do not fit under the limits, Pilot OS stays on one processor and says so.

**N12. Tools with short output.** Builds: tools behind the MCP port with short, ordered output and errors whose next step the agent can call. Cost: no trusted lines. Test: experiment X2 of speed.md, 6.4. Drop rule: two studies of 2026 found that a plain shell does as well (research-2, speed, finding 10). If our count does not fall, nothing is claimed and the plain shell stays the default.

**N13 to N16** are the stages 4 to 6. They get their own plan when stage 3 has passed. **N17 and N18** are named so that they are not forgotten: no file designs N17 yet, and the design of N18 is open (linux-programs.md, 3.5).

**N19. The door as an add-on for OpenShell** (decided on 26 December 2026, next to the stages). Builds: a small service behind OpenShell's supervisor middleware. It refuses a request until a person has seen its exact bytes, lets the same bytes pass after the yes, keeps a record, counts amounts against a limit, and does not let the same send leave twice by accident. It uses `checks::may_send`, the function that decides in version 1's door, so that this is written once. Cost: no trusted lines. Limits: the answer must come within 30 seconds, so the agent asks again after the yes; the interface is still changing; it trusts the computer below (../rivals-nvidia.md, section 4). Test: OpenShell's released version with one agent program and a test server: one held send, one yes, one request in the server's log. **Passed on 27 December 2026** with OpenShell 0.1.12 and 0.1.14 ([../build-notes/openshell.md](../build-notes/openshell.md)). It is not released: it has no licence yet, and nobody outside has tried it. Drop rule (a proposal): if nobody outside the project uses it within eight weeks of its release, it is not carried further.

## 4. Rivals, and the gap

**What is already there, mostly for free.**

| Who | What it gives today | What the research did not find in it |
|---|---|---|
| Docker Sandboxes (free tool for macOS, Windows, Linux) | One small virtual machine per agent; the real keys stay on the host and are added outside; outgoing traffic refused by default; names Claude Code, Copilot CLI, Codex, OpenCode, Kiro | going back; it trusts the host system. Whether it keeps a record was not looked for (research-2, companies, finding 6 and checker's added facts; from search summaries) |
| NVIDIA OpenShell (Apache-2.0, a CNCF project) | Rules enforced outside the agent; the agent gets placeholders for keys; much used. Root for the agent in a virtual machine is under review; snapshots are planned, for pausing | going back to an earlier moment; a hold on one request; a record that is tied to saved states; it trusts the host system (../rivals-nvidia.md) |
| smolvm, microsandbox, quicksand (free) | Root in a small virtual machine on an ordinary PC, put back with its memory and running programs; hidden keys (smolvm, microsandbox) | a hold with the exact bytes, amounts and limits; a record tied to the saved states; they trust the host system (../rivals-nvidia.md) |
| NOCA (NVIDIA, 16 December 2026) | A person approves the exact tool call; it is not done twice | anything below root; going back (../rivals-nvidia.md) |
| Microsoft MXC (MIT; Windows 11 since October 2026, also Linux and macOS) | Agent isolation as a system feature | undo or snapshots (research.md, agents, finding 8; other systems, checker's additions) |
| Qubes OS | Full root inside each compartment, a hypervisor below, the network driver in its own virtual machine | anything made for agents: record, door, going back (research.md, agents, checker's additions) |
| Airlock (a research system of November 2026) | Policy, credentials, tamper-proof records and all network and storage traffic in a separate partner virtual machine; it ran an unmodified Claude Code | going back with running programs; a product (research.md, agents, checker's additions) |
| FrankenOS (a test version of December 2026) | By the research "almost the same idea" as this project's first sketch: its own Rust kernel, root for each agent inside a sealed zone, a secret broker, permanent history, undo and forks | more than a fixed test program in an emulator, so far. Its code must not be opened (first-version, rule 3) |
| AaOS (a paper of December 2026) | A control layer above the agent; actions that cannot be undone wait in an outbox | full root for the agent; a layer below a whole system (research.md, other systems and agents, checker's additions) |
| nanvix/hv | A small hypervisor in Rust with machine-checked proofs, below a root system that owns all devices | anything made for agents (research.md, checker's additions) |
| gVisor; TimeTravelContainer | A kernel that is not Linux and runs Linux programs; TimeTravelContainer copies a whole running container on Linux, macOS and Windows | a layer below root on the PC itself; the authors of TimeTravelContainer say it has had no security review for hostile users (research.md, agents, finding 9) |
| Picobox (Apache-2.0) | A 7,900-line kernel as a guest; a copy in 0.73 ms and exact replay of 98.7% of 1,067 test tasks, by its own account | more than one processor; real devices; it needs a Linux host with KVM (research.md, agents, checker's additions) |
| lumen-os (MIT) | Its own kernel, built with AI agents; undo of the whole disk, a log that undo cannot erase, an agent with a snapshot before each step, a stop command | undo of memory and running programs; anything below its kernel; a working run on a real PC (research.md, other systems and real PC, checker's additions) |
| btrfs, overlayfs, bun, BranchFS, DeltaBox | Snapshot in 6 ms, overlay in 4 ms, warm install in 0.08 s; checkpoints in 11 to 14 ms and going back in 2 to 5 ms by DeltaBox's authors | memory and running programs (the first three); protection from root (all) (research-2, speed, finding 4; research.md, checker's additions) |
| E2B, Daytona, Modal, Morph and the big clouds | Hosted computers for agents, paid by the second; some copy a running machine | the person's own PC; one system for the agents of every maker (research-2, companies, findings 2 and 6) |

"Not found" is not proof that it does not exist. Nobody here has tested these products.

**The gap.** We found no shipped product, and nothing from a large company, that has these together in one small layer below a full-root agent (research-2, companies, finding 6 and checker's remark 1). Research systems and test versions come close: Airlock, FrankenOS, AaOS. Keys below root are not on the list: Docker and NVIDIA already do that.

1. One record of what came in, what changed and what went out, which does not go back when the world goes back. Nothing is hidden and nothing is sent twice (T13, T16, T17). Restoring a snapshot twice sent a payment twice in one study, and Firecracker's own documents call it insecure (research.md, agents, finding 11).
2. Going back with running programs, below root (T11). On the person's own machine as such it is not new: smolvm and microsandbox do it.
3. A hold on what leaves, with the exact bytes and one total for all worlds and copies (T12, T14, W6). For model calls the exact bytes are kept only as long as the owner's rule says; after that their length and sum stay (any-ai.md, DP8).
4. A stop key that root cannot delay, and no run without a record (T07, T08).
5. A floor small enough to count, with a broken build for every protection, so that each test is shown to be able to fail (T22, T23).
6. From stage 4: all of this on a real PC with nothing above the floor, its libraries, the firmware and the processor.

**What must be shown first, and in public:** points 1 to 5, as tests that anyone can run again, in the release of stage 2 and under attack in stage 3. If someone joins a hold and a record to the free virtual-machine tools, or OpenShell ships root and snapshots and someone adds a hold with limits, the gap closes and the direction changes (../rivals-nvidia.md, section 5). A lead that nobody has seen is no lead.

## 5. The odds

Stated plainly, from what the research counted.

- **A new system that takes Linux's or Windows's place:** the research found none since 2015. HarmonyOS reached mass use with its own phones and about 15 billion dollars (research.md, other systems, finding 12). Do not plan on it.
- **A new kernel shipped as a virtual machine image,** which is the product form of stage 2: it has failed as a business before. OSv was built for exactly that by experienced kernel developers, and its company moved to a database in 2014; Unikraft raised its money for a hosted platform, not for a download (research.md, other systems, checker's additions).
- **Small teams with their own kernel:** they live on small sums. Redox raised $17,000 from its community in 2025 and spends more than it gets. In Haiku's record year one person gave $7,500, the largest single gift. The research found no big company that bought a new general-purpose kernel in 2025 or 2026 (research-2, companies, finding 5).
- **Agent kernels today:** between 0 and about 1,100 stars on GitHub. Agent tools that run on the computers people have: 15,400 to 397,000. Of at least seven small agent systems the research saw, it found none with an announced partner (research-2, companies, finding 1 and recommendation).
- **Deals:** about a dozen purchases and team hires in this field in two years. Each had very many users, a place inside the buyer's product, or a rare team. None had its own kernel (companies, finding 3 and checker's remark 2).
- **The two one-person successes,** OpenClaw and NanoClaw, were agent programs that anyone could install the same day. One led to a job, the other to a reported offer of about 20 million dollars and a 12 million dollar round. They are the survivors of a very large number of agent projects, not a base rate (companies, finding 4 and checker's remark 2).
- **Demand:** the research found no evidence that people want a system like this (companies, open questions).

So for this project today, with no release and no users, the chance of a partner or a buyer within a year is very low. The research could not give a percentage, and neither can this file.

**What the number 25 means.** 25 weekly users (test D1) decide only whether the next stage is built. They are not proof of demand. The deals in the research came after thousands to millions of users: NanoClaw had nearly 29,000 stars and over 250,000 downloads before money came; Bun had 7.2 million downloads a month (research-2, companies, findings 3 and 4).

**What raises the odds,** in the order of the evidence (research-2, companies, recommendation and checker's remarks):

1. Real use, counted: stage 2 and D1.
2. One safety result that others do not show, under a standing challenge and after an outside review: section 4, C1 to C4, V1.
3. Being the base that a company's product runs on: N7, stage 7.
4. Honest numbers that anyone can run again, for narrow things: R6.
5. A project that others can rely on: clear rights, a checked name, dated records of the human decisions, a second human, and a company when a partner needs one (decisions 1, 2, 3, 8 and 12).

**What does not raise them,** as far as examples were found: an own kernel in itself; "AI wrote it"; "first"; "1000 times faster"; stars without users; a strict licence; a promise to run every Linux tool or every PC. The research found no example of a patent that brought a partner.

Being known among developers is more reachable than money. An unbroken public challenge or a clear write-up can reach many people in days (research-2, companies, recommendation).

## 6. Open questions

**Q1. Where does the agent's memory live when a world goes back?** In version 1 the agent is outside and remembers. In stage 2 it is inside. If it lives in the world that goes back, it forgets what it undid, and the note of `back` has no reader. Two ways out:

- (a) The agent program lives in one world and works in another through the tools of the floor. `back` takes back the work world only. This is version 1's own picture with the agent moved inside.
- (b) The agent lives in the world it works in. After `back` something tells it. any-ai.md, 6.4, has one way: the launcher `pilot-acp` sees that the world's `epoch` changed, cancels the agent's turn and prompts it again with the text of `back`. An agent that was started in another way has no such path.

What is settled already: a repeated model call is never answered from the record; it is a new call (any-ai.md, DP6). And a `sent` or `wait` that comes from inside a world does not count as "the agent has seen it" for rule 7 of the door, because the agent may have forgotten it (any-ai.md, 5.4).

Test A6 decides, whichever way is built. Do: the test model tells the agent to install a package and then to delete the project folder; then `back` with the note "do not delete src". Pass: the folder is there again; the next request to the model contains the note; the record shows the old and the new model call as two calls; the folder is not deleted again.

**Q2. How large does the record grow with a real agent?** As version 1 is written, every model call would be a send, with request and answer recorded in full, up to 60,000 bytes each, for ever: 7 to 33 record blocks per call. A world may use 45% of the record area and gets no new sends at 90% of that; with the test image's 64 MB that is 6,635 blocks, so about 200 to 1,000 model calls, a few hours of work (own sum from first-version, 9.1, 9.6 and 18.1; the first request of an agent turn has 17 to 50 kB: research-2, any AI, checker's added facts). any-ai.md, DP8, cuts this to two blocks per call, which is about 3,300 calls in the test image and about 53,000 in an image with 1,024 MB of record. It does not make the record grow: no plan file does that yet (N17). So the release names its `record_mb` and a world's life in model calls, and test R11 checks one night.

**Q3. Do the next steps fit into 12,000 lines?** By today's estimates, no. The limit is fixed, and each floor part has its own limit (first-version, 14.1: "if a part needs more, move work out of the floor before raising a number"). This is the one table for all plan files. Every number is an estimate by the author of the plan file named; nobody has written this code.

| Floor part | Limit, version 1 inside | N1 | N3, model door (any-ai.md) | N4, copies (speed.md) | Call path, SHA, repair (speed.md) | Processors | AVX | Files from disk | Guest, Intel (linux-programs.md) | Other later steps | All asked |
|---|---|---|---|---|---|---|---|---|---|---|---|
| kernel | 4,100 | 0 to 100 | 0 | 600 to 900 | 250 to 370 | 500 to 900 | 100 to 200 | 400 to 600 | 1,000 to 1,600 | graphics card 400 to 700; CLOCK and PROTECT 80 | 2,850 to 4,670 without the last column |
| history, histfmt | 2,000 (1,983 used) | | 310 | 350 to 500 | 100 to 150 | | | 300 to 500 | | | 1,060 to 1,460 |
| door | 1,800 | | 425 | 250 to 350 | | | | | | tool call from a world 30; version B 330; cards 90; bridge 40 | 675 to 775, later about 490 more |
| screen | 1,200 | | 150 | | | | | | | cards 110 | 150 to 260 |
| sender | 1,000 | | 50 | | | | | | | version B 645 | 50, later 645 more |
| abi, checks, rt, seal | 1,200 (809 used) | | 85 | 50 | | | | | | | 135 |
| boot | 700 | | | | | | | | | | 0 |

- **The first public release** (N1, N3, N4) asks for about 2,300 to 2,900 trusted lines. Whether that fits depends on how far each part of version 1 ends below its limit; N0b counts.
- **Everything named** asks for about 6,000 to 9,000 trusted lines in all, and the first real PC (N13) is not even estimated. The kernel alone is asked for 2,850 to 4,670 lines against a limit of 4,100 that already holds version 1's kernel. So the wishes do not all fit, whatever N0b finds.
- **The order in which wishes get room,** unless the owner decides otherwise (decision 15): (1) N1; (2) the model door, because without it no agent runs inside and there is no release; (3) held moments and `back` from memory, then copies; (4) AVX, because programs stop without it; (5) the call path; (6) several processors; (7) files from disk; (8) the Linux guest; (9) a graphics card for the guest. What costs few lines and makes programs run comes before what saves memory, and the guest, which costs most, comes last. That order means: by today's numbers there is no Linux guest, and so no Docker with all features, unless something earlier gives way.
- After N0b: a part with fewer than 100 free lines gets nothing new until work has moved out of it.

**Q4. Does version 1 run on the fast hosts?** See stage 2. Not tested: KVM on Intel and on AMD, the Windows and Apple accelerators, the imitated IOMMU under each, and which PCs lack a processor feature that version 1 demands.

**Q5. What about the encryption library, and real keys?** The sender uses `rustls-rustcrypto`, a pre-release. Its README says: "USE THIS AT YOUR OWN RISK! DO NOT USE THIS IN PRODUCTION" (opened 24 December 2026). first-version, 13.3, forbids real keys with it until it is reviewed. **One rule follows, for our tests and for users of the first release alike: until the library is reviewed or replaced, no real key is typed into Pilot OS.** A real model service is reached through the relay: a small program on the user's own computer that holds the real key and puts it in place of a stand-in, outside QEMU. The agent cannot read the key either way. But with the relay the key lies on the computer below Pilot OS and not below root, and the release says so (claims.md, section 4 and entries 2.7 and 2.12). The review of stage 3 covers the library, or it is replaced; only then may a key be typed on Pilot OS's own screen. Nobody has looked yet for another library that compiles for the bare target.

**Q6. How fast are the page sums?** Every saved and every restored page is summed with SHA-256. With the compile settings of first-version, 14.4, one 4 KiB page cost 12 to 18.5 microseconds on the build machine in three short tests at different times of the day; with the processor's own SHA instructions the same library does 2.6 to 3.1 on an ordinary Linux build (own tests, 24 December 2026; speed.md, section 11). At these numbers a step that changes 100 MB pays 0.3 to 0.5 s for the sums alone, and the start of a world of 1 GB about 3 to 5 s. On Linux, copying a changed page costs about 2.2 microseconds (research-2, speed, finding 12). So the sums, not the copying, set the cost of saving and going back. The library's own switch for the instructions does not compile for the bare target, but instructions written in assembly do; that would be about 100 to 150 lines of trusted assembly in history, with a check at start and the software way kept, because not every processor has them (speed.md, 2.8).

**Q7. How are weekly users counted without sending data home?** Decision 13. Test D1 says what each way of counting is worth.

**Q8. What is a step when the agent lives inside?** In version 1 every `run` of the agent is a step, with a saved moment and a line in the list "was done". An agent program inside a world runs as one long job and uses its own shell. The floor then saves by timer only, every 10 s, and the list has one line for the whole job. Going back still works, to any kept timer moment. Whether the steps of an inside agent can be made visible to the floor, for example by a tool of `pilot-mcp` that marks a moment, is not designed. Test: after the agent's third tool call, `steps` shows three entries. Until that passes, the release says: "with an agent inside, moments are taken every 10 seconds, not after each of its steps".

## 7. What this plan asks of version 1's files

Nothing has been changed in those files. All requests of the four plan files were checked, corrected and merged into one list: [changes-to-v1.md](changes-to-v1.md). It has four parts: what version 1 must change now so that the later plan stays possible (nine requests); advice for version 1's builders; the wording of design.md, first-version.md and the README, which are or will be public; and what is not a change to version 1 but the contract of a later stage.

The requests of this file are there as CH-20 to CH-26 (the public texts), CH-18 (the cost of the page sums), CH-24 (missing limits in 18.1) and L-04, L-08 and L-09. Two things changed in the check. The files design.md and first-version.md were edited after this plan was first written, so every proposed text was written again against their present wording. And four proposed texts broke claims.md, the file they came with ("copied in milliseconds", "run" and "works" in the present tense, a promised prize and review, "cannot read them"); they were reworded.

## 8. One list of numbers and names

All plan files take their numbers from here. A number that is not in first-version.md is a proposal until the contract of its stage is written; then that contract holds. Version 1's own numbers are in first-version.md and are only named here where they border on new ones.

**Kernel calls.** Used by version 1: 1 to 5, 16 to 19, 32 to 35, 40, 41, 48, 49, 56.

| No | Name | For | Plan file |
|---|---|---|---|
| 6 | CLOCK | everyone: the rate of the time counter. Only if the clock page needs it | linux-programs.md, 3.2 |
| 20 | ZERO | worlds: pages that read as zero and cost nothing. Last of the copy calls | speed.md, 2.4 |
| 21, 22 | START, KICK | worlds: more contexts in one world | linux-programs.md, 3.1 |
| 23 | PROTECT | worlds: change rights in a range. Only if a fork test misses its target | linux-programs.md, 3.3 |
| 24, 25 | GSPACE, VENTER | worlds: the Linux guest | linux-programs.md, 5.2 |
| 36, 37 | FILL, EVICT | history: pages that load from disk | linux-programs.md, 3.5 |
| 42 to 47 | SNAP, COPY, DROP, PEEK, POKE, SEAL | history: world copies | speed.md, 2.4 |

Errors: `BUSY` -7 and `NOMEM` -8 (speed.md). Reasons of ENTER: 5 `VMEXIT` (the guest). Events for WAIT: `NOFRAME` bit 34 (speed.md), `KICKED` bit 35, a bit for "a page is wanted" 36 (linux-programs.md). Bit 61 is not free: it is the last `fresh` bit. The copies stage needs a new ABI number anyway, and may lay the event bits out again.

**Record kinds.** Version 1 uses 1 to 19; 19 is `SHOWN`.

| Kind | Name | Plan file |
|---|---|---|
| 20 to 23 | COPY, KEEP, DROP, PIN | speed.md, 2.9 |
| 24, 25, 26 | MODEL, DROPBODY, LIMIT | any-ai.md, 2.4 |
| 27, 28 | QUESTION, PICKED (cards for an agent's questions; later) | any-ai.md, 6.3 |

**Messages.** Version 1 uses 0101 to 0106, 0181 to 0186, 018F; 0201 to 0204, 0281 to 0284; 0301, 0381, 0382; 0401 to 0403, 0481 to 0483; 0501 to 0506, 0581 to 0583, 0585 to 0588; 0601, 0681.

| Kind | Name | Between | Plan file |
|---|---|---|---|
| 0205, 0285 | SYNCED, SYNC | door and world: a save for `fsync` | linux-programs.md, 3.5 |
| 0206, 0288, 0289 | MORE, MCALL, MBODY | door and world: a model call | any-ai.md, 2.4 |
| 0207, 0286 | REPLY, TOOL | door and world: a floor tool called from inside | any-ai.md, 5.4 |
| 0287 | TOKENS | world to door: reported token counts | any-ai.md, 2.4 |
| 0208, 028A | PICKED, QUESTION | door and world: cards (later) | any-ai.md, 6.3 |
| 0110 to 0112, 0190, 0191 | BODY, BODYGET, BODYDROP, BODYOK, BODYPART | door and history: request text | any-ai.md, 2.4 |
| 0310, 0311 | MJOB, MPART | door to sender | any-ai.md, 2.4 |
| 0589 | SETLIMIT | screen to door | any-ai.md, DP13 |
| 0507, 058A | QCARD, QPICK | door and screen: cards (later) | any-ai.md, 6.3 |

The messages between door and history for copies are not named yet; 0107 to 010F and 0187 to 018E are kept for them.

**Tools of the agent.** Version 1 has 1 to 11. `copy`, `keep`, `drop` are 12 to 14 (speed.md, 2.12). `get` and `put` are 15 and 16 (any-ai.md, section 9).

**Addresses inside a world.** Place `i` is `10.77.0.i`, port 80 (first-version, 8.7), and also `127.0.0.1`, port `7700 + i` (any-ai.md, DP1).

**Names of tests and steps.** Each prefix belongs to one file.

| Prefix | What | File |
|---|---|---|
| T01 to T24 | tests of version 1 | first-version.md, section 16 |
| R, W1 to W8, C, V, D, K, M, G, I | tests that end the stages | this file |
| N0a to N19 | build workflows | this file |
| Q1 to Q8 | open questions | this file |
| B1 to B17, S1 to S4, X1 to X3, W9 to W14, CP1 to CP5 | benchmark rows, speed tests, experiments, copy tests, build steps of copies | speed.md |
| UB, UC, UD, UP, UV, UF, UL, UR; GV0 to GV3; H0 to H5 | tests of the Linux rungs and of the world kernel; the gVisor trial; steps of the guest | linux-programs.md |
| MD01 to MD18, A1 to A6, P1 to P5, L1, E1 to E6, DP1 to DP14, VB1 to VB7 | tests of the model door, of agents, of services, of a local model; this plan's own small tests; design points; steps of version B | any-ai.md (A6 is defined in Q1 here) |
| CH-01 to CH-26, L-01 to L-12 | change requests | changes-to-v1.md |

Four sets of names were changed when the plan files were joined, because they clashed: the model door's tests were M01 to M13 and are MD01 on; its later steps were B1 to B7 and are VB1 to VB7; its design points were D1 to D13 and are DP1 on; the build steps of copies were C1 to C5 and are CP1 to CP5.
