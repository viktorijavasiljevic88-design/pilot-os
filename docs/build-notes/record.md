# Build notes: the record

History with a real disk, and a door that keeps nothing of its own: what it
knows after a start it reads from the record. Written on 27 December 2026
against `docs/first-version.md`.

## 0. Read this first

1. **It works in QEMU.** Every step of the agent is on the disk before the
   agent gets its answer. The power can go at any time. After the next start
   and the key G each world goes on from its newest moment, with its running
   programs. `python3 bench/run.py W02` shows it.
2. **Node and npm run on our own kernel**, unchanged, in a world of 1 GB:
   `python3 bench/run.py W03`. There is no network yet, so npm installs only
   what is in the world already. A web server in the world goes on after a
   power cut, too.
3. The door still has no rules and no places. Nothing can leave the PC. The
   three senders and the program for the network are not in any image yet.
4. One tool makes every disk now: `tools/image`. `tools/firstmoment` is gone.
5. **Two parts are almost full.** History with histfmt has 1,983 of its 2,000
   own lines. The door has 1,599 of 1,800, without rules, places and sends.
   Section 5 says what to do about it. (The door has room again:
   [step-3.md](step-3.md).)

## 1. What works, and how I know

| Command | Result |
|---|---|
| `python3 bench/run.py T00` | passed, 7 checks |
| `python3 bench/run.py W00` | passed, 6 checks, 16 s |
| `python3 bench/run.py W01` | passed, 7 checks, 21 s |
| `python3 bench/run.py W02` | passed, 5 checks, 30 s |
| `python3 bench/run.py W03` | passed, 4 checks, 64 s |
| `python3 bench/run.py --broken` | `bad_strip`, `bad_stop_world`, `bad_mcp`, `bad_noreturn`, `bad_starts` and `bad_wx`: each caught at its named check |
| `cargo test --workspace` | 324 passed |

The tests of the libraries that belong to this part:

| Test | What it does |
|---|---|
| `floor/history/tests/disk.rs` | the partition table and the joining of neighbouring blocks, on a disk in memory |
| `floor/history/tests/virtio.rs` | the driver against a small device in memory that gives wrong answers, too |
| `floor/history/tests/keeper.rs` | what history decides, with a kernel and a disk that are played: starts, steps, put-backs, the timer, a full record, a disk that fails |
| `floor/door/tests/record.rs` | the door with the real history: after every message it is switched off, and a new door that reads the record must say the same as the old one |

**Damage, tried by hand.** I changed one block of a disk with ten steps on it
and started a PC with it:

| What was damaged | What the PC did |
|---|---|
| nothing that is in use | a normal start |
| one block in the middle of the record | `THE RECORD IS DAMAGED AT BLOCK 5`. Nothing runs, the key G does nothing, and the PC writes nothing to the disk |
| the first block of the partition | `THIS IS NOT A DISK OF PILOT OS`, the same |
| a page that only the newest moment has | the world starts one moment earlier, and the strip says `WORLD 0 IS AT 4: MOMENT 5 IS DAMAGED` |
| a page that all moments share | the world stays stopped |

T09 in the bench does this with random blocks now: [step-2.md](step-2.md).

**Numbers of this emulator, without hardware help. They are not promises.**

| What | World of 64 MB | World of 1 GB |
|---|---|---|
| `status` | 2 ms | 2 ms |
| `run true`, with its moment on the disk | 15 ms | 19 ms |
| `write` of 10 bytes, the same | 8 ms | 12 ms |
| `run` that writes 1 MB of random bytes | 0.17 s | 0.18 s |
| `run` that writes 10 MB of random bytes | 1.5 s | 1.6 s |
| `back` by one step | 13 ms | 21 ms |

Each is the middle one of 3 to 50 tries. The disk was a file on this computer
with QEMU's `cache=writeback`. In W03, `node --version` takes 0.1 s, `npm
--version` 2.7 s, and `npm install` of one small package with `npm test`
11 to 13 s. By hand: `npm install` of 69 packages from npm's own store took
17 to 20 s. When the power failed in the middle of it, it went on after the
next start and ended well.

**Do other systems do this?** An ordinary Linux does not go on with its running
programs after a power cut. A virtual machine with snapshots, or CRIU, can do
something similar. What is ours is that it happens at every step, under an
agent that is root, and together with the record.

## 2. What is here

| File or folder | What it is |
|---|---|
| `floor/history/src/keeper.rs` | what history decides: the start, SAVE, LOG, BACK, KEEP, REPLAY, the timer of 10 s |
| `floor/history/src/disk.rs` | the partition, and one long request instead of many short ones |
| `floor/history/src/virtio.rs` | the driver: one queue, one request at a time |
| `floor/history/src/main.rs` | kernel calls, world memory, the main loop |
| `floor/door/src/doorcore/learn.rs` | what the door learns from records: the same code for new ones and for old ones after a start |
| `floor/door/src/doorcore/tell.rs` | the facts for the answers. Their words were here too; since step 3 they are in `floor/port/src/words.rs` |
| `floor/doorlist/` | still the stand-in with the fixed list, for `world-slice` and `first-light` |
| `images/disk.json`, `images/node.json` | what is on the disks of the images |
| `bench/tests/w02_power_fails.py`, `w03_node_works.py` | the two new tests |

## 3. How it works, for the next builder

- **There is no second way to know something.** The door changes what it knows
  only when it learns a record: a new one after SAVED or LOGGED, or an old one
  from REPLAY. So after a start it cannot know anything else than before.
  `tests/record.rs` compares the two after every message.
- **First the disk, then the answer.** The door sends REPLY only when SAVED has
  come. If history cannot write, the answer is an error, no world runs until
  the next start, and the strip says `THE DISK FAILED`.
- **A step without an end.** If the power goes while a step runs, no STEP was
  written. The first record after the next start tells the door that this step
  is over. It is in the list as `not known: the PC went off while this step ran`,
  and `run` tells the agent.
- **A job goes on, a step does not.** The program is in the moment either way. What
  ended is the talk about it: an agent finds it with `job`.
- **RECORDS carries the record code.** So the strip has the right code and the
  right warnings at once after a start, before anything new is written.
- **G goes through the door.** The screen sends WANTGO, the door writes GO,
  and only GOOK opens the gate. `stops` in both says for which stop the answer
  is, so an old answer cannot open the gate after a new F12.
- **After F12 history may save once more.** Its timer runs on. The pause for it
  ends an open ENTER, and then the kernel puts the registers of the Linux
  program into world memory. So up to two pages of world memory can change
  once while the PC is stopped. No program of the world runs. W00 allows that
  and nothing else.
- **History does not try again.** After one failed write or flush every call that
  writes fails until the next start.

## 4. Contract questions

All are answered in the plan.

1. **How does the strip get the code after a start?** (11) RECORDS now ends with
   `code_no`, `code` and `full`.
2. **What does the list show for a step that the power cut off?** (9.6, 12.3) `tool`
   0 and `exit` -2; the words are the door's.
3. **Does G need the record?** (13.2) Yes: WANTGO, GO in the record, GOOK.
4. **What does an empty world show?** (13.1) Only `world 0 empty`.
5. **What does the strip say if the record cannot be used?** `no record`, and the
   warning in red.
6. **A disk without worlds** (15.2) is allowed. `first-light` and the tests of the
   kernel use it.
7. **The limits of 14.1.** History got 200 lines from the kernel: 2,000 and
   4,100 instead of 1,800 and 4,300. The sum stays 12,000.

## 5. What the next step needs

1. **Room in the door.** Rules, places, sends and totals do not fit into the
   200 lines that are left. The words of the answers (`tell.rs`, `text.rs`) do
   not have to be trusted: a wrong word cannot let anything out. So REPLY gets
   fields instead of a text, and `floor/port`, which is not in the trusted sum,
   writes the words. That moves about 300 lines.
   (Done since: [step-3.md](step-3.md).)
2. **History has 17 lines left.** What comes next for it must take the place of
   something else.
3. `tools/check.py` (9.7) must be written by someone who has not read histfmt.
   (Done since: [check.md](check.md).)
4. The brake of the bench (15.3) with this driver, and T10 on a real image.
   (Done since: [step-2.md](step-2.md).)

## 6. Not tested, and known limits

- Only QEMU without hardware help, with one kind of disk. T00, W00, W01, W02
  and W03 passed with version 8.2.2 and with version 11.0.3. Never a real PC,
  never KVM, never Windows or macOS as the host.
- "Power cut" in the bench means that QEMU is killed. What the computer below
  has taken is then safe, so this does not test the flushes. The simulation
  does: `floorsim cuts` loses and tears blocks that were not flushed.
- No disk that fails while it runs, in QEMU. Only in the tests of the library.
- Never two worlds at once in QEMU. (Done since: [step-2.md](step-2.md).)
- `check.py` did not exist when this was written. It does now, and its writer
  had not seen our code: it finds nothing wrong on the disks of real runs, see
  [check.md](check.md).
- A start with a full record is slow in the emulator: see `disk.md`, section 3.
- No AI model has worked in it, only the official MCP client.
