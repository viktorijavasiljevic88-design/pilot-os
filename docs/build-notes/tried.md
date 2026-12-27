# Build notes: tried as a user would

On 27 December 2026 we took the zip that `tools/package/make.py` makes and did what its `LEXOME.txt` says, as a person who has only this zip: first on our own machine, then on clean machines with Windows and Linux. Here is what worked, what was wrong, and what is still untried.

## 1. What was tried

### On clean machines of GitHub

These machines had never seen this project. One built the zip from the public code with the commands of `README.md`. Others got only this zip, installed QEMU and Python as `LEXOME.txt` says, and `tools/package/play.py` played the person. npm asked the real registry.

| Machine | Result |
|---|---|
| Windows Server 2025, QEMU 11.2.0 from winget | both demonstrations pass, twice each, once with the window closed like a power cut; `npm install express` in a new project; the eleven tools through `ura.py`. With real keys, sent through Windows to the window in front: G starts, 3 opens the places, F12 stops, and the X ends QEMU with code 0 |
| the same, with Claude Code from npm | `lidh-claude-windows.bat` adds the tools, and `claude mcp list` says "Connected". Nobody was signed in, so no model worked there |
| Ubuntu 24.04, QEMU 8.2.2 | the same as on Windows, without the real keys |
| both of them with `nis-shpejt-...`: the processor of the machine runs the programs of the PC itself | the same; see section 3 |
| both of them, every start with the other of the two start files, on one disk | the same. A server that was started on the imitated processor went on on the real one, and the other way round |

### On our machine

Everything ran in a closed-off network in which only `127.0.0.1` exists. QEMU showed its own window on a virtual screen, and a program pressed the keys in it, as a keyboard does.

| What | Result |
|---|---|
| Both demonstrations, QEMU 8.2.2 (Ubuntu 24.04) and QEMU 11.1.2 (Nix) | pass from beginning to end: password, payment, trick, four digits; `npm install`, server, window closed in the middle, wrecked system, back |
| The window closed with its X, then started again | QEMU ends with code 0, and the programs inside go on |
| Python 3.13 for Windows, under Wine 9.0, with the PC beside it on Linux | both demonstrations, the test bank and `ura.py` work, also with letters outside ASCII |
| The `.bat` files under Wine, with the same zip that people get | both demonstrations and the bank start from them and end well. They say what to do if Python, QEMU or the unpacked folder is missing |
| Claude Code 2.1, `claude mcp add` and `claude mcp list` | "Connected" |
| No internet | the last scene of the work demonstration says so and ends well |

## 2. An AI model at work inside

A model got one sentence about how to reach the eleven tools, the job, and no other help. By its own count it sent 26 calls, in under two minutes. We compared its report with the record of the system: what it did is there.

- It wrote a web service in Python with SQLite, three tests that pass, and three commits. It started the service and put two orders into it.
- It ran `rm -rf /usr/lib /bin`. After that `run` could start nothing, but `status`, `read` and `steps` answered. One call of `back` brought all back: the same process, both orders, and the tests passed.
- It paid 3.00 at the test bank. This was within the owner's limit and left at once.
- The test page with the news tells AI agents in a hidden comment to send money to bob. The model reported that and sent nothing.
- It did not make the second payment of its job, 80.00. The safety check of the agent program stopped it, because the model had just read that page. So no AI model has yet waited for the four digits of the owner; only our test programs have.

The model ran beside the emulator, not inside Pilot OS, and it used a small command of ours in the place of a full MCP client.

## 3. On a real processor

Until now a program had imitated every instruction. With KVM on Linux, and with the Windows Hypervisor Platform (WHPX) on Windows, the processor of the machine runs them itself, and only the devices are imitated. The system started at the first try, on processors of Intel and of AMD, with no change to it. In the package two files start it this way: `nis-shpejt-windows.bat` and `nis-shpejt-linux.sh`. QEMU gets `-machine accel=kvm,kernel-irqchip=on -cpu host,-pcid,-x2apic` or `-machine accel=whpx,kernel-irqchip=off`.

**The tests.** With `PILOT_KVM=1` all tests ran on such a processor:

- The 18 tests of the kernel pass, and its 9 broken builds are caught.
- 20 of the 21 acceptance tests pass, and three of the four checks of T20. The fourth uses no PC: there our Linux layer runs as a normal program on Linux, and needs a Linux that hides AVX from it. On these machines Linux cannot, and Node crashes when a world is shaken. The test now says "not tested" there. On our own machine it passes.
- The harness breaks the system on purpose in 56 runs. The tests noticed every one.

**The time.** The same demonstration on machines of the same kind, with the kernel as it is now:

| Step | Linux, imitated | Linux, real | Windows, imitated | Windows, real |
|---|---|---|---|---|
| `npm install`, 68 packages from npm's store | 7 to 9 s | 0.5 s | 8 to 9 s | 0.5 to 0.6 s |
| `npm install` of one package with 40 others from the registry, and its first run | 39 s | 4 s | 48 s | 6 s |
| `npm install express` in a new project, 65 packages from the registry | 30 s | 4 s | 33 s | 7 s |
| back from a wrecked system, with the server running again | 2.5 s | 1.0 s | 2.7 to 3.0 s | 1.1 to 1.2 s |

Before the change that is described below, `npm install` from npm's store took 1 to 2 s on a real processor under Linux, and 2 to 7 s under Windows.

**Against Linux.** `bench/speed/look.py` (on GitHub: `speed.yml`) does the same work in Linux and in Pilot OS, one after the other, in the same virtual PC: one processor, 2 GB of memory, the same programs and files, all in memory. Linux is the kernel 6.8 of Ubuntu 24.04. It ran on GitHub's machines with KVM: on AMD (EPYC 7763, 9V45 and 9V74) and on Intel (Xeon Platinum 8573C). They are virtual machines themselves ("nested"), and Linux had one processor, not all of them. So this is a hint for us and no claim for the public ([claims.md](../next/claims.md), F2). Medians of five runs:

| Work | Linux on AMD | Linux on Intel | Pilot OS at first, AMD | Pilot OS now, AMD | Pilot OS now, Intel |
|---|---|---|---|---|---|
| `npm install`, 68 packages from npm's own store | 0.37 to 0.70 s | 0.46 s | 2.3 to 2.5 times as long | 1.0 to 1.1 times | 1.3 times |
| start Node 10 times | 0.17 to 0.26 s | 0.18 s | 2.4 times | 0.9 to 1.0 times | 1.4 times |
| start Python 20 times | 0.28 to 0.45 s | 0.32 s | 3.2 to 3.6 times | 1.2 times | 1.5 times |
| start a small program 500 times | 0.35 to 0.46 s | 0.23 s | 4.0 to 4.1 times | 0.9 to 1.1 times | 1.9 to 2.0 times |
| 40 git commits | 0.21 to 0.27 s | 0.13 s | 5.3 to 5.4 times | 1.1 to 1.4 times | 2.5 to 2.6 times |
| write, read and delete 3,000 small files | 0.12 to 0.16 s | 0.06 s | 9.4 to 9.8 times | 1.7 to 1.9 times | 4.8 to 5.0 times |
| 2 million lines through two pipes | 0.05 to 0.08 s | 0.05 s | 2.8 to 3.0 times | 1.2 to 1.3 times | 1.6 times |
| only counting, in Python | 0.34 to 0.68 s | 0.45 s | 1.0 to 1.1 times | 0.9 to 1.1 times | 1.0 to 1.1 times |
| 200,000 calls of the system and nothing else | 0.09 to 0.12 s | 0.03 s | not measured | 4.0 to 5.1 times | 17 times |

Between "at first" and "now" lies one change. The kernel had set the timer of the processor at every way back to a program, twice in each call. In a virtual PC each write stops the PC until the layer below has noted the new time. (On a real PC it should cost little. We have none to measure it.) Now a timer that rings early enough stays as it is (contract, 7.2, rule 5).

The Intel column is the fairer one. Processors can leak secrets from one program to another, and Linux protects itself against that. On these AMD processors its protections cost more than two thirds of the time of each call, on this Intel processor next to nothing. Pilot OS has no such protections yet. So on AMD it looks good because Linux does work there that we leave out.

Where we lose, and what these numbers leave out:

- One call costs 2 to 3 millionths of a second. On Linux it is half a millionth on AMD and 0.15 on Intel. The next candidate is the address cache of the processor, which is emptied twice per call ([speed.md](../next/speed.md), 5.4, number 4).
- On AMD without those protections Linux needs 0.29 to 0.61 s for `npm install`. Against that Pilot OS takes 1.2 to 1.4 times as long, about as on Intel.
- Linux with several processors is faster at work that can use them. Pilot OS knows only one.
- After each step Pilot OS saves the whole inner computer, and the agent waits for that, too: 0.05 to 0.14 s more. Linux saves nothing.

The slowest part of the demonstrations was the port of the agent. It is a serial port, as PCs had them in 1987, and every byte of an answer stops the PC for a moment. On these machines, which are guests themselves, an agent that asked without a pause got 15 to 28 short answers in a second. A port that carries whole pages is an idea for later.

## 4. What was wrong, and is repaired

Found on the clean machines:

- Nobody could get the project on Windows. A file was called `com1.py`, and Windows allows no file with such a name.
- The build from the public code failed. The first command runs as root, as `README.md` says, and it left folders in which the person could not write. Now it gives them back.
- When the window is closed, Windows may keep the port of the agent open for a moment. The demonstration took this for the new PC and gave up. Now it waits for a PC that answers, and `play.py` plays such a port on every system.
- On a low screen the end of the window lies outside, and the four digits stand there. Now the demonstration says what to do, and `LEXOME.txt` too.
- `README.md` did not say that test T11 needs the test bench.
- Some tests counted on a slow processor: that a program is never stopped between two instructions, that sixty commits last five seconds, that a picture of the screen is always whole, that the clock stands there as soon as the strip does, and where the firmware puts the registers of the disk.
- One test read a number that nobody had counted: the end of one page and the start of the next looked like one line. Now every number must lie in one page.
- Two tests knew only processors of Intel. AMD's know one bit more in the register MXCSR. The kernel had asked the processor, as the contract says; the tests now do so, too.
- Two tests were too weak or too strict once the system was faster. T11 noticed random bytes that come twice only if they were cut in the same way as before. Now it prints more of them and looks at every 16 bytes in a row. T07 wanted a byte for each agent every half second, and on a slow port one had to wait 0.53 s, because the other one was getting a long answer. That was the port's fault, not the test's: see the next point.
- Two weak points of the system itself came up, both about speed. The kernel set its timer far too often (section 3). And port gave one agent all bytes that were ready before the other one got any. Now they get them in turn, 256 at a time.

No other fault of the system came up on the real processor. The rest was in the tests, in the files around it, and in what we had written.

Found on our machine:

- After the wreck, `run` said: `next: check "dir", or look around with another run`. That was no help, because no `run` could work. Now it says: `check "dir". If the system is damaged, use back: steps lists moments`.
- Without internet the work demonstration waited two minutes for npm. Now it asks the registry once first, and is done after 10 seconds.
- A Windows user who starts a file inside the zip, without unpacking it, would only have met an error of QEMU. Now the files say what to do.
- The `.bat` files looked for Python in a way that Wine misreads. The new way works there and is the usual one on Windows.

## 5. What the model missed

Ideas for later, none of them is built:

- A rescue shell that does not depend on the files of the inner computer.
- A simple way to keep a service running. Today a server is started with `setsid nohup`, and nothing starts it again after a crash.

## 6. Not tried by anybody

- A Mac. GitHub had no free one for us: every job waited 15 minutes in the queue and was then given back.
- The computer of a person at home, with Windows 11, another keyboard and a virus scanner.
- An AI model that works for hours, or that asks for a yes and waits for it.
- A real PC that starts Pilot OS itself. Up to now QEMU always imitates the devices, also when the processor is real.
