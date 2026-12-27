# Pilot OS: what we may say in public

*Pilot OS is a working name. Written on 24 December 2026. Facts: [research.md](../research.md) and [research-2.md](../research-2.md).*

**What this file decides**

- Every public sentence about Pilot OS must fit this file: the README, release notes, the website, posts, talks, answers to issues. The plan files and research files in the repository are public too, but they are working papers: each carries one head line that says it is a plan and that nothing in it is a result, and is otherwise exempt. design.md is not exempt: it reads like a promise, and changes-to-v1.md lists its sentences that break this file.
- It gives three lists: what may be said today (section 1), what may be said only after a named test has passed (section 2), and what must never be said (section 3).
- It gives the form that every number, every product name and every goal must have (rules F1 to F14), and the lines that every release must carry (section 4).
- It is the one place where public sentences are written. The plan files name entries of this file and do not repeat the sentences.

**What it leaves open**

- The numbers themselves. Nothing has been measured on Pilot OS but in an emulator, and those numbers stay in the build notes. Every `[X]` below is filled in by a test, never by a guess.
- The licence and the name. They are the owner's decisions ([decisions-for-the-owner.md](decisions-for-the-owner.md)).
- Legal questions. This file is not legal advice. Section 5 lists what a lawyer must read first.

Citations look like this: `(research-2, speed, finding 4)`. "Checker" means the second agent that tried to refute each finding. Where the checker corrected something, the corrected text is used here.

## How a coding agent uses this file

Do this before any text becomes public, and again for every release.

1. List every sentence that says something about Pilot OS, about another product, or about a number.
2. Give each sentence one kind: **status**, **goal**, **test result**, **number**, **fact about others**, or **limit**.
3. Find the entry in section 1 or 2 that allows it. Write the entry number next to the sentence.
4. If the entry is in section 2, name the test run that passed: test name, version of Pilot OS, date, machine, script.
5. If no entry fits, or section 3 forbids it, remove the sentence. Do not soften it and keep it.
6. Put the finished table into the release: `sentence | entry | evidence`. A release without this table is not public.

When a test that carried a sentence fails later, the sentence goes away with the next release.

## Rules of form

**F1. One number, one operation.** A number names: the operation; the rival and its version; the machine (processor, cores, memory, disk); the host system and whether hardware virtualization was on; the date; how many runs and that the median is shown; the script; the limits of the test. The model is uv's "10-100x faster than pip": one operation, one rival, a linked benchmark page with machine, versions, test project and a warning that results vary (research-2, companies, checker's added facts).

**F2. Same machine, same day.** Both systems are measured on the same real hardware: Linux on the hardware itself, Pilot OS as its direct guest (speed.md, 8.1). No number measured in emulation is ever set against a rival: in an earlier test of this project npm ran 26 to 39 times slower in emulation (research-2, speed, finding 12; companies, check of claims 5). That figure itself has no script in the repository yet; workflow N0a of road.md repeats the test, and until then public text says "many times slower" and gives no number.

**F3. Rows where we lose are published.** They are printed like the others (research-2, speed, recommendation 6).

**F4. The best rival, not the slowest.** A copy or reset is compared with npm, and also with bun with a warm cache, a hard-link copy, a btrfs snapshot and an overlay mount. Against npm a snapshot was about 1,000 times faster on Linux. Against bun with a warm cache it was about 14 times (research-2, speed, finding 4 and checker's added facts).

**F5. Whole tasks.** A factor for a whole agent task may be said only if that task was measured, with the model named. No large whole-task number is ever said. The limit from system speed alone is about 1.05 times for normal sessions and 3.9 times for the most set-up-heavy test set found (research-2, speed, finding 2; companies, check of claims).

**F6. Goals look like goals.** A sentence about something not yet tested contains the word "goal", "plan" or "aim". It never stands next to a number.

**F7. Other people's numbers.** They carry the source and the date. If the maker says it about itself, add "by its own account". Use only facts from the research files or from a page that was opened and saved. Many findings are marked "search summary only": read the source itself before quoting them in public. Example of the form: "E2B said in a press release of 5 November 2026 that more than 3 billion sandboxes have been started." A started sandbox is not a paying customer (research-2, companies, finding 2, check, and check of claims 4).

**F8. Product names.** Plain text only, with the exact version: "tested with Claude Code 2.1.358 on 24 December 2026". No logos. Never "partner of", "backed by", "endorsed by", "official", "certified", "used by", or any wording that suggests the maker built, approves or works with Pilot OS. Anthropic's rules say this in so many words for Claude Code (research-2, any AI, checker's added facts). We apply the same rule to every maker. A list of users needs each user's permission.

**F9. Counts are not safety, and stars are not users.** A break-in challenge gives a count. It never proves safety (research-2, companies, checker's remark 4). Stars can be bought (research-2, companies, checker's added facts). Count downloads, weekly users and named users.

**F10. Line counts.** Say what is counted, and count both sides the same way. Our limit of 12,000 counts our own lines that are not blank, not comment and not test; the libraries of the floor add about 260,000 (first-version, 14.1), and the two numbers are always said together. The 811,649 lines of two Linux folders in research.md count every line of every text file and must not stand next to our 12,000. design.md gives "about 530,000" for those folders "counted the same way"; no script for that count is in the repository, so it is used in public only after workflow N0a has one.

**F11. Words that need a condition.** Do not write these unless an entry in section 1 or 2 allows the exact sentence: first, only, best, fastest, number one, secure, safe, unhackable, unbreakable, verified, guaranteed, all, any, every, never, no limits, from scratch, native speed, instant, and every "N times faster" with no operation named.

**F12. Every sentence carries its version and date.** "Tested" always means: this version, this date. Old results are not carried over to new code.

**F13. How it is built.** Say it exactly: which parts AI agents wrote, and what a human reviewed. Both "hand-written" and "AI wrote it" claims were attacked in public in 2026 (research-2, companies, checker's added facts).

**F14. Nothing about the owner as a person.** No name, country, money or hopes in any public text.

## 1. What may be said today

"Today" means: before any test of section 2 has passed. Each entry is true on 24 December 2026. Two conditions hold for all of them, by this file's own rules. An entry with a number or a test result (1.6, 1.7, 1.10, 1.11, 1.12, 1.21, 1.22, 1.23) is used in public only after its script is in the repository; today the scripts lie in scratch folders, and workflow N0a of road.md moves them. An entry about another product (1.3, 1.16) that rests on a search summary is used only after the source itself was opened and saved (rule F7); the facts on Docker Sandboxes and NVIDIA OpenShell are of that kind.

**1.1 Status.** "Pilot OS (working name) is an operating system for AI agents that is being built, with its own small kernel in Rust. It is not based on Linux. Version 1 is not finished. Of its 24 acceptance tests, 21 pass in an emulator. T04 and T05, in which somebody attacks the system from the inside, are not written yet, and T23, the test of all tests, waits for them."
- Keep the status line true. Change it on the day it stops being true. (Last changed on 27 December 2026.)
- The tests that pass say nothing about attacks from the inside. Do not call the system secure because of them (F11).
- In T20 npm asks a test server with saved answers. With the real npm registry `npm install` was seen to work on 27 December 2026, on clean machines with Windows and Linux ([tried.md](../build-notes/tried.md)). Say it like this, with the date; it is no acceptance test.
- "Small" needs its number: "the trusted part may have at most 12,000 lines of our own code".

**1.2 The goal.** "Our goal: the agent has full root in its own computer. The history, the keys, the stop key and the way out lie below root, where root cannot change them." (research-2, companies, what we can say)

**1.3 Linux and root.** "Linux's own threat model says that what root does on the main system is not a security hole. We plan a layer below root, as a hypervisor has. Qubes OS and the free sandbox tools also put a layer below the agent's machine, and each part of our plan exists somewhere, most of them free (../rivals-nvidia.md). Until stage 4 our layer runs on a computer whose own system must be trusted too. Our plan differs in having these together in one small layer: one record that never goes back, the whole computer taken back with its running programs, a stop key, and a hold on what leaves." (research.md, Linux, finding 1; research-2, companies, check of claims 2)

**1.4 Where agents spend their time.** "In a sample of GitHub Copilot agent sessions in VS Code and Visual Studio from the first week of June 2026 (13.5 million sessions), model calls took 85.4% of the wall-clock time and tool calls 4.7%." Do not say "all agents". (research-2, speed, finding 1 and check of claims)

**1.5 Our aim for speed.** "We do not make code run faster. Our aim is less waiting around the code: a workspace is copied or taken back instead of built again."

**1.6 Where we expect to be slower.** "We expect to be slower than Linux at first for programs that make very many system calls, and for work that uses several processors. Without hardware virtualization Pilot OS runs in emulation, which is many times slower." After workflow N0a has repeated the test with a script: "In a test of ours with Linux inside the same emulator, npm ran [X] times slower." The earlier figure of 26 to 39 times was a test with Linux tools, not with Pilot OS, and has no script. (research-2, speed, findings 11 and 12)

**1.7 Linux baselines.** Numbers measured on Linux on 24 December 2026 may be published as baselines, with their scripts in the repository and with this remark: "measured on a virtual machine with 4 processors; such numbers moved by up to 2 times within one afternoon". Examples: fresh `npm ci` of a project with 520 packages 7.7 to 8.8 s; with a warm cache 5.8 s; bun 1.4.5 with a warm cache 0.08 s; hard-link copy 0.17 s; btrfs snapshot about 6 ms. They are Linux numbers. They say nothing about Pilot OS. (research-2, speed, finding 4, check of claims, checker's added facts)

**1.8 Our rule for numbers.** "Every number we publish comes with the script that produced it."

**1.9 Linux programs.** "Linux programs will run from a tested list that grows. This is not a promise for every program. No system that is not Linux runs every Linux program: gVisor lists 228 Linux calls as fully supported and 68 as partly supported after eight years." (research-2, Linux programs, finding 5)

**1.10 What everyday tools need.** "On Linux, eight everyday developer workloads (headless Chromium, Python with pip, git, C, Rust, Go, Java, Node with npm) made 156 different Linux calls in our short traces. In a second test, 12 programs still passed with 93 of these calls switched off." Add: "short runs on one machine". (research-2, Linux programs, findings 1 and 2)

**1.11 npm on Linux with few calls.** "On Linux we refused all but 47 system calls. `npm install` still gave the same files and `npm test` passed." Add "on Linux": this was not run on Pilot OS. (first-version, 17.1)

**1.12 Agents and a key gateway, on Linux.** "In a test on ordinary Linux with a test model server, Claude Code 2.1.358, Codex CLI 0.180.0, Gemini CLI 0.74.1, opencode 1.19.6 and goose 1.64.0 each finished a turn with a tool call through a small gateway that put the real key in place of a placeholder. Pilot OS is designed to do the same at its door. This test did not run on Pilot OS." All three limits must stay in the sentence. (research-2, any AI, findings 1 and 2, check of claims 1 and 3)

**1.13 How it is built.** Until the owner has written, in their own words, what they decided and reviewed: "Built with AI coding agents under the direction of one person. No outside person has reviewed the code." The longer form, which says who did the design work, is not used before that: copyright and any patent rest on what the human decided (research-2, companies, findings 8 and 9), and a public sentence that gives the design work to the agents speaks against the owner's own position. A lawyer reads the longer sentence first (section 5). The README has the longer form today; changes-to-v1.md, CH-26, asks to change it.

**1.14 Honest status.** "Not yet checked by an outside party. Do not trust it with real secrets." (research-2, companies, what we can say)

**1.15 Licence status.** "No licence has been chosen yet, so no permission to reuse these files is given. Most of the code was written with AI tools; what copyright covers there is not settled." GitHub's documentation says that without a licence the normal copyright rules apply (page "Licensing a repository", opened 24 December 2026). The older form "all rights are reserved" says more than is known, next to entry 3.36; a lawyer reads this entry (section 5). Never add "we own the copyright in all the code".

**1.16 Work of others.** Naming earlier work in plain words is allowed and wanted: Qubes OS (root inside, protection below, network driver in its own virtual machine), KeyKOS (saved whole running computers), virtual machine snapshots (take a whole running machine back) and TimeTravelContainer (copies a whole running container), Airlock (policy, keys and records in a partner virtual machine; a research system), lumen-os (undo and a log on its own kernel), Docker Sandboxes and NVIDIA OpenShell (keys kept outside the agent's machine, free; root for OpenShell's agents is under review), smolvm, microsandbox and quicksand (root in a small virtual machine that can be put back with running programs, free), NVIDIA's NOCA (a person approves the exact tool call). The sources are in ../rivals-nvidia.md, read on 24 December 2026. (research.md, agents, findings 8 and 9 and checker's additions; research-2, companies, finding 6)

**1.17 "Our design".** Say "our design" or "our combination of these parts". (research-2, companies, finding 9)

**1.18 Rattle.** "Rattle, a research language that Anthropic released in December 2026, makes plain x86-64 Linux programs that use no C library. Such programs are on our test list. We have not run one yet." (research-2, Linux programs, finding 11; any AI, check of claims)

**1.19 Limits of the design.** These may always be said, and section 4 makes some of them a duty: what has left cannot be taken back; a read can carry data out in its address; a bad web page can trick the agent, and the floor limits the damage but does not stop the trick. (design.md, "What could go wrong")

**1.20 Hosting.** "Hosting costs nothing today. It uses free plans that the provider can change." (research-2, hosting, check of claims)

**1.21 Small windows and tokens.** "In our test in Chromium, a typed list of the 12 controls of a small window cost 147 tokens. A screenshot of the same window cost about 1,365." This is a test on Linux. It says nothing about task speed or success. (research-2, any AI, finding 10 and check of claims)

**1.22 A local model on a CPU.** "On 4 processor cores a model file shaped like an 8-billion-parameter model wrote 5 to 7 tokens per second in our test with llama.cpp. A coding agent's first request has 3,800 to 11,200 tokens, so its first answer would take minutes." A Linux test with random weights. (research-2, any AI, checker's added facts)

**1.23 Two results of the plans' own tests, on Linux.** "In a test on Linux, five agent programs showed the gateway's own message and stopped within 7 seconds when it refused with status 403. With status 429 two of them were still trying after 50 seconds." Only after that test has run three times on a quiet machine, with the number of runs in the sentence. And: "In a test on Linux, the five agent programs made 118 different Linux calls in one turn." (any-ai.md, 1.4)

## 2. What may be said only after a named test has passed

The tests of version 1 are in [first-version.md](../first-version.md), section 16. Tests R, W1 to W8, K, C, V, D, M and G are in [road.md](road.md). Rows B1 to B17, tests W9 to W14 and experiments X1 and X2 are in [speed.md](speed.md). Tests UB, UC, UD and UR and steps H0 to H5 are in [linux-programs.md](linux-programs.md). Tests A1 to A5, P1 to P5, L1 and MD01 to MD18 are in [any-ai.md](any-ai.md). road.md, section 8, lists every prefix. Each sentence is said with the version and the date of the passing run.

### 2a. Version 1

**2.1** After every test of first-version, section 16, passes and every broken build that T23 names fails at its named check: "Version [v] of Pilot OS passes its [N] acceptance tests in an emulator. Each protection also has a broken build, and its test fails on that build. Tests and builds are in the repository." N is filled in from the run. Add 1.14, and: "The emulator is slow. We publish no speed numbers from it."

**2.2** After T22: "The trusted floor has [N] lines of our own code (limit 12,000), counted without blank lines, comments and tests, plus these libraries: [name, version, lines]." Add: "Linux programs run through a separate layer that is not part of the floor." (research-2, companies, check of claims 6)

**2.3** After T04: "In test T04 a program with full root in a world made 1,000,000 random kernel calls and the listed attacks. The 64 marker values in the floor's memory stayed unchanged." Never turn this into "cannot be broken".

**2.4** After T02 and T11: "In test T02, root inside a world changed its own running world kernel and deleted its system folders. In test T11, going back returned the whole computer to an earlier moment, running programs included."

**2.5** After T07 and T08: "In test T07, F12 stopped both worlds, and no byte left later than one second after the key."

**2.6** After T12, T13 and T17: "A held send left only after the person at the PC typed four digits, and the bytes on the wire were the bytes on the screen (T12). Going back did not send a payment twice (T13). After 200 random actions and three power cuts, the list of what left matched the servers' logs byte for byte (T17)."

**2.7** After T15, after the key scan of test R3 and after MD07 pass on Pilot OS: "Keys typed into Pilot OS's own screen are stored below root. The agent can use them only through the door and under your rules. In our tests it could not read them." Add all four: "A server that sends request content back can reveal a key. A service may give out new credentials or start work of its own when it is asked on a path you opened. A sign-in to a subscription stays inside the world and is not protected. Tokens for remote MCP servers are not covered." Until the encryption library is reviewed or replaced (road.md, Q5), these tests use test keys only, and the sentence says so: "Tested with test keys. For a real model service the key stays in a relay program on your own computer, not in Pilot OS." (research-2, any AI, check of claims 2; any-ai.md, DP14 and 4.1)

**2.8** After T20: "`npm install` and `npm test` for our test project gave the same files as on Linux with the same Node, npm and package mirror."

### 2b. First public release

**2.9** After R1: "Runs with hardware virtualization on: [host system, processor kind, QEMU version]. On computers with Arm processors, Macs included, it runs only in emulation, which is slow." A host is named only if R1 passed on it.

**2.10** After R2: "Runs these unmodified Linux programs: [name and version], tested on [date]. Other programs may fail. The list grows." Never shorten this to "runs Linux programs".

**2.11** After R3 (tests A1 and A2 of any-ai.md; A3 to A5 for the other agents): "Tested with these agent programs inside Pilot OS: [name, version, date], with a test model server. Their own sandboxes were switched off. We started them with [options]. Each asked for these hosts and did not get them: [list]." (research-2, any AI, check of claims 5)

**2.12** After R4: "Tested with these model services: [service, API format, date]. A streamed reply, a tool call, an image, prompt caching and a reply of more than five minutes worked through the door." Name every check that failed. While the relay is used, add: "The key was held by a relay program on the test computer, not by Pilot OS."

**2.13** After A1 to A4 and MD01 pass on Pilot OS: "The door passes four model API formats on without changing them: Anthropic Messages, OpenAI Responses, OpenAI Chat Completions and Gemini. Amazon Bedrock and Google Vertex need signed requests, which are not built." (research-2, any AI, check of claims 3)

**2.14** After MD12 of any-ai.md: "A new model service that takes one normal API key in one header over HTTPS is added with one rule, if the agent already speaks a format that the service offers. Protected code does not change. In this release the rule is added with a tool while Pilot OS is stopped; your world is kept. Tested with: [list]." Both conditions and the list stay in. (research-2, any AI, check of claims 4)

**2.15** After the record check of R3 and MD09: "Every model call and every use of a key that goes through the door is recorded. A model that runs inside the world is not recorded. The list of model calls is complete. The text of a request is kept [as long as the user's rule says]; after that its length and its checksum stay." (research-2, any AI, check of claims 7; any-ai.md, DP8)

**2.16** After W1 to W3, W9 and B3, on a machine with hardware virtualization: "A running world with 1 GiB in use is copied in [X] ms. The copy then pays about [Y] s for each GiB it rewrites, and ending a copy takes [Z] ms per GiB. The copy lives in memory until it is kept and is lost in a power cut. Keeping it takes [K] s per GiB it changed." All four numbers, always. X is the time from the request until both worlds run, with any save that had to come first; the copy alone may be given as a second number. Z says which end it is: of a copy that wrote nothing, or of one that rewrote all. (research-2, speed, check of claims; speed.md, 2.7)

**2.17** After B1: "A new workspace with all its packages is ready in [X] ms. Installing them again with npm ci takes [Y] s for this project on the same machine. bun with a warm cache takes [Z] s and a Linux btrfs snapshot [W] ms." npm, bun and the snapshot are all named. (research-2, speed, check of claims)

**2.18** After B4: "Going back to a saved moment takes [X] ms when the moment is still in memory and nothing changed since the last save. Saving what changed first takes [S] s per GiB. From disk it takes [Y]." All three cases, always.

**2.19** After B2, with Docker measured on the same machine: "From request to first output a new world takes [X] ms, `docker run` [version] takes [Y] ms and runc [Z] ms on [machine]." A factor against Docker may be said only from these numbers. (research-2, speed, check of claims)

**2.20** After B8, B10 and B11: "On one processor, [task] took [ratio] times as long as on Linux. `npm ci` took [ratio] times as long. One Linux call costs [x] against [y] on Linux. We publish where we are slower."

**2.21** After B7: "Starting [Node or Python] from a ready copy takes [X] ms against [Y] ms for a fresh start."

**2.22** After R8: "Speaks MCP revisions [list], in the old and the new style. Tested with [client, version]."

**2.23** After a whole task set was measured as in test D3 of road.md (F5): "[Task set] with [model] finished [ratio] times faster than on [rival, version] on [machine]."

**2.24** After downloads exist: "Anyone can download the release without an account. Each file has a published checksum."

**2.25** After the licence file is added: "Open source under [licence]" if the licence is one that the Open Source Initiative approves, else "source available under [licence]". Add: "Most of the code was written with AI tools. A licence covers only what copyright protects." (research-2, companies, check of claims 7)

### 2c. Proof

**2.26** After the challenge has run (C1 to C4): "Break-in challenge: [N] attempts from [M] addresses in [D] days, on QEMU [version] with [accelerator]. The prize of [amount] was not claimed. Rules: [link]. This shows that nobody collected the prize. It does not show that the system is safe." (research-2, companies, finding 12 and check of claims 3)

**2.27** After V1: "[Reviewer, with permission] reviewed the floor at commit [id] in [month, year]. Report: [link]. Findings: [N]. Fixed: [M]. Open: [K]."

**2.28** After D1: "[N] people ran it in each of four weeks in a row, counted by [method]."

**2.29** After K1: "Can be used as the sandbox of the OpenAI Agents SDK [versions] through our provider package. Tested with the SDK's scripted model." This is a tested fact, not a partnership.

**2.30** After experiment X2 of speed.md, 6.4, if its claim rule is met: "In our test with [model], [agent program] and [task set], agents needed [range]% fewer model calls with our tools." The range of the result, not one number. (research-2, speed, what we can say)

**2.31** After the page test passes (UC7 of linux-programs.md; UD2 for "on"): "Headless Chromium runs with CPU rendering. The test loads a page with JavaScript, canvas, WebAssembly and a worker and takes a screenshot. The browser's own sandbox is [on or off]." (research-2, Linux programs, check of claims)

**2.32** After a program built with Rattle ran (UB10 of linux-programs.md; "supports Rattle" only after UR2): "A program built with Rattle ran here." Add: "This says nothing about its proofs. They end at a model of Linux 6.18, and Rattle's own documents say an operating system must be shown separately to match it." (research-2, Linux programs, checker's added facts)

**2.33** After a local model ran inside a world (L1b of any-ai.md): "A local model ran on the CPU inside a world at [X] tokens per second on [machine]. A coding agent's first answer took [Y] minutes."

**2.34** After the test of step VB3 of any-ai.md, and after a lawyer has read the maker's terms: "You can sign in to the maker's own agent with your own subscription. That sign-in stays inside the world and is not protected by the door." (research-2, any AI, check of claims)

**2.35** After a second copy exists and a restore from it was tried: "No single company can make the project disappear. A full copy is kept at [place]." (research-2, hosting, check of claims)

**2.36** After the job runs on every push: "Each push to the main branch gets an automatic build and boot check." Not "every change". (research-2, hosting, check of claims)

### 2d. Real PCs and later

**2.37** After M1 to M5: "Runs on [PC model]. On this PC you trust the floor ([N] lines of our own code and [L] lines of libraries), the PC's firmware and its processor, and nothing above them."

**2.38** After G1 to G6 on named PCs, with the attack tests of steps H0 and H2 of linux-programs.md run on those PCs: "Software that needs a real Linux kernel, such as Docker with all features, runs in a built-in Linux guest on [PC models]. It needs hardware virtualization and an Intel processor. CUDA also needs a graphics card that can be handed to the guest." (research-2, Linux programs, check of claims)

**2.39** After a machine-checked proof exists for the code that ships: "[Property] is proven for [files] at commit [id]. Proof: [link]." Only then the word "verified".

**2.40** After our own test on one machine in the same year: any comparison with Windows. Until then, none. (research-2, speed, check of claims)

**2.41** After basic containers pass a test on our own Linux layer (UD4 of linux-programs.md): "[podman or docker] runs [test] without a Linux guest." Until then entry 3.12 holds. (research-2, Linux programs, check of claims)

**2.42** After a row of the benchmark table has run on the release build (rows B5, B6, B9 and B12 to B17 of speed.md, which have no sentence of their own): the row is shown in the table, in the form of rule F1, with the Linux side beside it. No sentence is made from it.

## 3. What must never be said

Each entry gives the forbidden words and the reason in one line.

### Speed

| No | Never say | Reason |
|---|---|---|
| 3.1 | "1000 times faster than Linux or Windows", or any factor with no operation named | False for almost everything a computer does (research-2, speed, what we must not say) |
| 3.2 | "Agents finish their work 1000, 100 or 10 times faster" | System speed alone gives at most about 1.05 times in normal sessions and 3.9 times in the most set-up-heavy test set (speed, finding 2) |
| 3.3 | "Programs, compilers or browsers run faster than on Linux" | The processor does the same work. The kernel's share of such jobs was 7% to 35%, so even a kernel that took no time would give 1.1 to 1.5 times (Linux programs, checker's added facts) |
| 3.4 | "Same speed as Linux", "pure computing runs at near Linux speed" | Our layer adds cost to every call. Our own estimate is 6% to 40% slower on a package install (speed, check of claims). The second sentence was the research checker's own proposal, for a system with hardware virtualization; with one processor and no AVX a job with 4 threads can take up to 4 times as long here. Say what entry 2.20 measured |
| 3.5 | "Faster system calls than Linux", "the fastest kernel" | The best small kernel needs 0.4 to 0.5 millionths of a second for a message round trip. A simple Linux call took about 0.075 (speed, finding 11) |
| 3.6 | "No limits", "fast everywhere" | In emulation programs ran 26 to 39 times slower (speed, finding 12) |
| 3.7 | "Starts 1000 times faster than Docker" | Not measured. runc already starts in 24 ms (speed, finding 6). Only entry 2.19 is allowed |
| 3.8 | "Nobody else has instant copies or undo", "nobody else can take back a whole running computer" | Virtual machine snapshots, E2B, Morph, Picobox, Zeroboot, DeltaBox, TimeTravelContainer, smolvm, microsandbox, quicksand, btrfs and overlayfs offer all or part of it (speed, what we must not say; research.md, agents, finding 9; ../rivals-nvidia.md) |
| 3.9 | "Process start is 1000 times faster" | Not possible. About 10 times for heavy programs from a ready copy, and only after entry 2.21 (speed, check of claims) |
| 3.10 | Any number about Pilot OS before the benchmark has run on the release build with hardware virtualization | Until then they are targets, not results (speed, what we must not say) |
| 3.52 | "Up to 1,000 times faster" for a copy or reset without naming npm, the project, bun and the Linux snapshot | Against bun with a warm cache a snapshot was about 14 times faster, and Linux snapshots are in the same range as ours (speed.md, 1.3) |
| 3.53 | "Copied in milliseconds" without the cost of rewriting, of keeping and of ending the copy | A trial copy only puts the disk work off (speed.md, 2.9; entry 2.16) |
| 3.54 | "Back in milliseconds" without "when the moment is still in memory and nothing changed since the last save" | Entry 2.18 |
| 3.55 | "Runs many copies at the same time" while there is one processor | Copies take turns on one processor (speed.md, 2.13) |
| 3.56 | Any gain in model calls or tokens before experiment X2 | Entry 2.30 |
| 3.57 | A target or an estimate from a plan file, as if it were a result | Rule F6 |

### Linux programs

| No | Never say | Reason |
|---|---|---|
| 3.11 | "Runs all Linux software", "100% Linux compatible", "runs Linux programs" with no list | No project has reached it (Linux programs, finding 5) |
| 3.12 | "Docker with all features, CUDA, eBPF or kernel modules run on our kernel" | They need a real Linux kernel as a guest (Linux programs, finding 8) |
| 3.13 | "Works the same on any PC or cloud server", "runs on any PC" | The guest needs hardware virtualization, which many rented machines do not pass on. Real PCs are supported model by model (Linux programs, finding 9; research.md, real PC, finding 4) |
| 3.14 | "The first system that runs Linux programs without Linux" | FreeBSD, gVisor, WSL 1, Asterinas and Picobox did it before (Linux programs, what we must not say) |
| 3.15 | "Supports every programming language, also new ones", "supports Rattle" | A language is supported when its tools passed a test here. The Rattle tools need AVX2 and 16 to 32 GiB of memory and were not run (Linux programs, finding 11) |
| 3.16 | "Chromium runs fully sandboxed" while it is started with `--no-sandbox` | It would be false (Linux programs, what we must not say) |
| 3.17 | "We built the 156 calls that tools use", "156 of Linux's 386 calls" | About half of them only answer "not implemented", and Linux itself answers 370 of the 386 table entries (Linux programs, findings 1 and 2, check of claims) |

### Any AI

| No | Never say | Reason |
|---|---|---|
| 3.18 | "Works with any AI", "works with every AI in any way" | Only tested agents and services may be named (any AI, what we must not say) |
| 3.19 | "Any agent works with any model" | The makers do not support it: Claude Code is not supported with other models, Codex speaks one format only, Gemini CLI another (any AI, checker's added facts) |
| 3.20 | "Agents can do anything without limitations" | The door limits what leaves, and the programs list is finite |
| 3.21 | "Your keys can never leak", "the agent never sees your keys" as a promise | A server can send a key back in a form the filter does not know. A subscription sign-in lives inside the world (any AI, finding 9; first-version, 18.1) |
| 3.22 | "The agent holds only a placeholder that is useless" | The agent can still use the key through the door for all that the rules allow (any AI, check of claims 2) |
| 3.23 | "The first system where the agent never sees your keys", "keys are safe below root" as something new | Docker, Deno, Cloudflare, Vercel, E2B, NVIDIA OpenShell, smolvm and microsandbox already add keys outside the agent's machine (any AI, finding 8; companies, check of claims; ../rivals-nvidia.md) |
| 3.63 | "Linux cannot easily copy it", "NVIDIA gives its agents no root", "nobody else approves the exact action" | OpenShell's root is under review, NOCA and others approve the exact tool call, and a snapshot of a whole machine is ordinary Linux work (../rivals-nvidia.md, 24 December 2026) |
| 3.24 | "Every agent program runs with all of its features" | Their own sandboxes, sign-in and self-update may not work (any AI, check of claims 5) |
| 3.25 | "Works with every sign-in, also Claude, ChatGPT or Google subscriptions" | The makers' terms decide. The door must not hold a Claude subscription token (any AI, finding 9) |
| 3.26 | "Model calls are faster on this system" | The door adds time. The model's own time cannot be shortened by an operating system (any AI, check of claims) |
| 3.27 | "Computer use is faster because of our typed screen" | No test supports a claim about task speed or success (any AI, check of claims) |
| 3.28 | "Fast local models on any PC" | Graphics cards need the Linux guest. On 4 CPU cores a mid-size model wrote 5 to 7 tokens per second (any AI, checker's added facts) |
| 3.29 | "Compatible with every MCP server and every future protocol" | MCP changed in a breaking way on 28 July 2026, and the next revision is planned for 30 March 2027 (any AI, finding 3) |
| 3.30 | "Every model call is recorded" without "through the door" | A model inside the world is not recorded (any AI, check of claims 7) |
| 3.58 | "Pilot OS limits what you spend on AI" | It limits calls and bytes. Only a cap at the service limits money (any-ai.md, DP7) |
| 3.59 | "Everything sent to a model can be read back for ever" | Only as long as the user's rule keeps the text (any-ai.md, DP8) |
| 3.60 | "Works with Amazon Bedrock", "works with Google Vertex", "supports WebSocket", "supports sign-in with a subscription", before the steps of any-ai.md, section 3, are built and tested | Not built |
| 3.61 | "Nothing leaves without a record", next to a model service that acts on its own computers | What the service fetches or calls never passes the door (any-ai.md, 2.7) |
| 3.62 | "The agent asks you before it acts" | Inside a world nobody is asked. A card from inside a world decides nothing for the floor (any-ai.md, 6.3) |

### The project, companies and safety

| No | Never say | Reason |
|---|---|---|
| 3.31 | "The first OS for AI agents", "an invention nobody made" | AgentOS, lumen-os, FrankenOS, Anunix, Huawei Agate, HarmonyOS 7, Qubes OS and Airlock exist (companies, what we must not say) |
| 3.32 | "Number one OS", "top 1 in the world", "better than Linux" | No evidence. The research found no new system since 2015 that did this (companies, recommendation) |
| 3.33 | "Secure", "unhackable", "unbreakable", "safe for real passwords" | Not before an outside review or a proof, and then only what the review says (companies, what we must not say) |
| 3.34 | "The prize was not claimed, so it is safe" | An unclaimed prize shows that nobody collected it (companies, checker's remark 4) |
| 3.35 | "Written from scratch" | Libraries are used. Say: "own kernel, built with these open-source libraries: [list]" (companies, check of claims) |
| 3.36 | "We own the copyright in all the code" | AI-written parts probably have no copyright in the United States (companies, finding 8) |
| 3.37 | "Patented", "patent pending" | Only with a real filing (companies, what we must not say) |
| 3.38 | "Formally verified" | Only with a machine-checked proof of the code that ships (entry 2.39) |
| 3.39 | "Partner of", "backed by", "used by" a company | Only with that company's agreement (rule F8) |
| 3.40 | "Faster or safer than E2B, Daytona, Modal, Docker or Windows" | Only with a test on the same machine that others can run again (rule F2) |
| 3.41 | "Big companies are interested" | Not without proof (companies, what we must not say) |
| 3.42 | "You only have to trust 12,000 lines" | Never true as worded. About 260,000 lines of libraries, the PC's firmware and its processor are trusted too; while Pilot OS runs as a virtual machine, also the host system, its hypervisor and QEMU. Entry 2.37 has the sentence for a real PC |
| 3.43 | "Stops prompt injection", "the agent cannot be tricked" | The floor limits the damage. It does not stop the trick. A study broke all 12 published defences it tried (design.md; research.md, agents, checker's additions) |
| 3.44 | "Nothing can leave", "takes back anything" without "inside that computer" | What has left cannot be taken back, and a read can carry data out (design.md) |
| 3.45 | "Hand-written", "no AI", or "AI wrote it" with no detail | Say exactly who wrote and who reviewed what (rule F13) |

### Hosts and hosting

| No | Never say | Reason |
|---|---|---|
| 3.46 | "Hosted on Codeberg or SourceHut", "welcome on every open-source platform" | By reports, both refuse projects written mostly with AI tools since 2026 (hosting, finding 2) |
| 3.47 | "Free hosting is guaranteed", "unlimited free hosting" | Several hosts cut their free plans in 2025 and 2026 (hosting, what we must not say) |
| 3.48 | "Independent of big tech companies", "the project does not need GitHub" | The repository lives on GitHub, which belongs to Microsoft |
| 3.49 | "Every change is tested at full speed by the host" | Only after one trial job has shown hardware virtualization on the hosted machines (hosting, check of claims) |
| 3.50 | "Being on this host will bring companies to us" | No source supports it for any host (hosting, what we must not say) |
| 3.51 | "Runs on Windows, Mac and Linux", "runs on Macs" with no list of tested hosts | Only hosts that passed test R1 are named. On Arm processors, Macs included, the image can only be emulated (entry 2.9; QEMU's build file, opened 24 December 2026) |

## 4. Lines that every release must carry

They stand in the README and in every release note, in plain sight, until the named condition ends them.

| Line | Until |
|---|---|
| "Not yet checked by an outside party. Do not trust it with real secrets." | the report of entry 2.27 says so, no serious finding of it is open, and the encryption library is reviewed or replaced |
| "Pilot OS runs as a virtual machine here. The system below it, its hypervisor and QEMU must be trusted too. Whoever controls that system can read the disk and the machine key." | entry 2.37 |
| "The encryption library of the door is a pre-release. Its makers write: 'USE THIS AT YOUR OWN RISK! DO NOT USE THIS IN PRODUCTION'. Do not type a real key into Pilot OS. To use a real model service, use the relay program on your own computer: your key stays there, with a low spending limit that you can withdraw. The agent cannot read it, but it lies on your computer and not below root." (README of rustls-rustcrypto, opened 24 December 2026; first-version, 13.3; road.md, Q5) | the library is reviewed or replaced |
| "Pilot OS runs inside QEMU on your computer. A fault in QEMU can let an agent reach that computer. Without hardware virtualization QEMU's makers promise no isolation: use that mode only to look, never with an agent you do not trust." (QEMU's security page, opened 24 December 2026) | entry 2.37 |
| "What has left this computer cannot be taken back. A read can carry data out in its address. A bad web page can trick the agent." | always |
| "The model service sees everything the agent sends to it." | always |
| "A model service can search the web, fetch pages or call other services on its own computers when a request asks it to. Pilot OS does not see or record that. A service may also give out new credentials or start work of its own when it is asked on a path you opened." | always, from the first release with a model place |
| "The limits for model calls count calls and bytes. They do not count money. Set a spending cap at the service." | always |
| "Going back does not undo what a model service has kept of a talk." | always |
| "The text of requests to a model lies on this computer's disk, which is not encrypted, for as long as your rule keeps it. The address and the headers of each call always stay." | the disk is encrypted (stage 4) |
| "After a power cut a world comes back at its last saved moment, also after `fsync`: up to 10 seconds old with the usual setting. What the world sent out in that time is in the record; the world itself no longer knows it." | always, with the true number |
| "A trial copy lives in memory only and is lost in a power cut." | while trial copies are built that way |
| "With an agent inside, moments are taken every 10 seconds, not after each of its steps." | the test of road.md, Q8, passes |
| "A world can make about [N] model calls before its record is full. Then it must be started fresh." | the record can be continued (road.md, N17) |
| "Slower than Linux for programs that make very many system calls. One processor. No AVX. All files of a world are kept in memory." | each part until a test shows otherwise |
| Every line of first-version, section 18.1, that is still true | each until fixed |
| "Written mostly by AI coding agents. [What a human reviewed.]" | always |
| "Linux programs outside the tested list may fail." | always |

## 5. Where a lawyer reads first

This file is information, not legal advice. A lawyer reads before any of these become public:

- ready-made settings for other makers' agent programs, published set-up steps for a named agent program, or such programs shipped inside the image (Anthropic's terms for Claude Code; the terms of OpenAI and Google were not checked: research-2, any AI, checker's remark 5);
- the licences of the programs inside a release image, and whether we ship them or the user's computer fetches them (decision 28);
- entries 1.13 and 1.15: who made the design, and what the missing licence means;
- entry 2.34, the subscription sign-in;
- the rules and the payment of a break-in prize;
- any sentence about copyright, patents or trade marks;
- the first public release and any paid offer, for the European Union's Cyber Resilience Act: by secondary sources it names operating systems and hypervisors and applies in full from 11 December 2027; the legal text was not read, and some duties may start earlier (research-2, companies, checker's added facts).

## 6. Open points

- Every entry of section 1 with a number or a test result needs its script inside the repository. Today the scripts lie in scratch folders that may be cleared. Workflow N0a of road.md moves them.
- Entry 1.13 needs a true sentence, in the owner's own words, about what a human decided and reviewed. Nobody has written that sentence yet.
- Several facts in sections 1 and 3 rest on search summaries. Rule F7 asks for the source itself before they are quoted outside this repository. The research files name the hosts that must be opened for that.
- design.md and the README were brought in line with this file on 26 December 2026 (changes-to-v1.md, CH-20 to CH-23 and CH-26). Check them again before each release.
