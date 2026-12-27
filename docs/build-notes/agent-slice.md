# Build notes: agent slice

The third slice of the system: an MCP client on the PC works as root in world
0. Written on 26 December 2026 against `docs/first-version.md`.

**Later:** history is the real one now, with a disk. The door reads the record
and says so, and it is smaller. The rest of section 8 is still open: `record.md`.

## 0. Read this first

1. **It works.** `python3 tools/build.py agent-slice` builds the image. Any MCP
   client that can start a program can use it, for example Claude Code: section 2.
   `python3 bench/run.py W01` passes: 7 checks in 20 s, with the official
   Python client (mcp 2.4.1).
2. The agent has eleven tools: `status`, `run`, `job`, `read`, `write`, `steps`,
   `back`, and since 27 December 2026 also `send`, `sent`, `withdraw`, `wait` for
   what goes out (`step-3.md`). Each step gets a moment. If the agent wrecks its
   own computer, the world comes back by itself, in about 40 ms here.
3. **History and the door are still stand-ins and say so.** No disk, no record,
   no rules, no places. Nothing can leave the computer. All moments are lost
   when the PC is switched off.
4. The real port is built: the library `mcp` (section 14.2) and the serial port
   by interrupts, for one agent, because no image has a world 1.
   **Changed on 27 December 2026: the agent's port is COM3, not COM2.** The
   firmware of the PC uses COM1 and COM2 as its console. It wrote 240 bytes to
   COM2 at each start, and took what a client sent before our boot program ran as
   keys for its menus. COM3 and COM4 it leaves alone. W01, check 8, tests it.
   **The same day: an image with two worlds has a second agent port, COM4.** One more
   `-serial unix:agent1.sock,server=on,wait=off` at the end of the command in section 2
   gives it to QEMU. None of the images for trying by hand has a second world.
5. **For the next builder: the door is big already.** It has 1,378 of its 1,800
   own lines, and rules, totals and the record are still to come.

## 1. What works, and how I know

All of this was run on the final tree.

| Command | Result |
|---|---|
| `python3 bench/run.py W01`, three times in a row | passed, 7 checks, 20 s each |
| the same with mcp 2.3.0 | passed |
| `python3 bench/run.py --broken W01` | `bad_mcp` caught at check 1, `bad_noreturn` at check 6 |
| `python3 bench/run.py W00` | passed, 6 checks, 17 s |
| `python3 tools/build.py first-light`, then `python3 bench/run.py T00` | passed, 7 checks, 11 s |
| `cargo test --workspace` | 249 passed (205 before) |
| `python3 kernel/devtests/all.py` | 13 tests passed; `worlds` uses the new history |
| `python3 bench/run.py selftest`, `python3 tools/build.py selftest` and `check` | passed |
| clippy with `-D warnings` for this computer and for the bare target; `cargo fmt --check` | clean |

Tried by hand on the running image, and not in W01:

- A hung world kernel (T03 b): `run` with 2 s ends after 7.0 s with an error
  that offers `back`, and `back` repairs the world.
- A time bomb (T03 c): a program that wrecks the world 1 s after its step.
  After three breaks the world stays stopped, the strip says so, `run` is
  refused, and `back` to an older moment repairs it.
- A client that is killed in the middle of a `run`: the next client gets only
  its own answers.
- A line of 5 MB, 4,000 requests in one go, and 60 calls of `back` with notes
  of 20,000 bytes: the port is not restarted, nothing is lost or mixed up.
- The commands of section 2, with the TCP port. `claude mcp add` and
  `claude mcp list` of Claude Code say "Connected"; no model was used.

The libraries `mcp`, `doorcore` and `keep` get random bytes and random events
with a printed seed (`SEED=N cargo test -p door`). The random test of the door
found a real fault: a second `back` right after the first one lost the answer
of the first. Trying the time bomb by hand found another: the door asked
history without end while a world stays stopped. Both have a test now.

Numbers of this emulator, not promises: `status` 1.5 ms, `run true` 12 ms, a
`read` of 7,700 bytes 15 ms, a line of 64,000 bytes 0.6 s (1.2 s while a
program in the world is busy).

Own lines: door 1,378 of 1,800; history 549; screen 699 of 1,200; port 498 of
1,200. The two old stand-ins: tick 20, doorlist 336.

## 2. How a person connects an MCP client

Build the image, and copy `disk.img` and `vars.fd` from `out/agent-slice/` into
an empty folder. Start QEMU in that folder:

```
qemu-system-x86_64 -machine q35,accel=tcg,kernel-irqchip=off -cpu max,-pcid,-x2apic -smp 1 -m 1024 \
 -drive if=pflash,format=raw,readonly=on,file=/usr/share/OVMF/OVMF_CODE_4M.fd \
 -drive if=pflash,format=raw,file=vars.fd \
 -device intel-iommu,intremap=off \
 -drive id=d0,if=none,format=raw,file=disk.img,cache=writeback \
 -device virtio-blk-pci,drive=d0,disable-legacy=on,iommu_platform=on,bootindex=0 \
 -netdev user,id=n0,restrict=on -device virtio-net-pci,netdev=n0,disable-legacy=on,iommu_platform=on,romfile= \
 -vga std -display gtk -no-reboot \
 -serial file:com1.log -serial null -serial unix:agent0.sock,server=on,wait=off
```

The kernel wants a network card and does not start without one. Nobody drives it
yet, and `restrict=on` keeps it away from your network.

**Press G in the window of QEMU first.** Before that, and after F12, the port
answers nobody, and a client may give up. Then add the server, for Claude Code:

```
claude mcp add pilot-os -- python3 /FULL/PATH/bench/bridge.py /FULL/PATH/agent0.sock
```

For another client: the command is `python3`, its arguments are the paths of
`bridge.py` and of the socket.

On Windows, Python has no unix sockets. There, and wherever a socket file is in
the way, QEMU gives a TCP port instead:
`-serial tcp:127.0.0.1:4555,server=on,wait=off` in the place of the last
`-serial`, and `bridge.py` gets
`127.0.0.1:4555`. This port has no password, so use 127.0.0.1 only.

One client at a time. A second one waits until the first has gone.

## 3. What is here

| File or folder | What it is |
|---|---|
| `floor/port/` | the real port. `src/mcp.rs` is the library, `src/main.rs` the serial port |
| `floor/door/` | stand-in without rules, but with the real way of a step (10.8). `src/doorcore.rs` decides everything, `src/main.rs` waits, looks and sends |
| `floor/history/` | stand-in in RAM. `src/keep.rs` keeps many moments in 48 MB |
| `floor/screen/` | `src/body.rs` has the view Steps; the strip says `no record yet` |
| `floor/tick/`, `floor/doorlist/` | the two old stand-ins, for the images `first-light` and `world-slice` |
| `tools/build.py` | new: `agent-slice`. `IMAGES` says which crate is in which place |
| `bench/bridge.py` | standard input and output to the agent port |
| `bench/tests/w01_agent_port.py`, `_mcp_client.py` | the test W01 and its client |
| `floor/*/tests/` | tests of the libraries |

## 4. How it works, for the next builder

- **The door has one place that decides the next thing: `Door::go_on`.** The
  handlers of messages only change the state of a world. After each of them,
  `go_on` runs until nothing more follows. One question to history at a time.
- **A break is always known before the message after it.** The program looks at
  the worlds (LOOK) after every message of history and before it hands that
  message on. So the door never takes a moment of a broken world for a good one.
- `status`, `steps` and `back` never wait in the line of steps.
- **While the PC is stopped no time counts.** All limits of the door move by
  the length of the stop, and the answer says how long that was.
- **Moments share pages.** `keep` has a table of 64-entry leaves for each moment,
  and two moments share every leaf in which nothing changed. When the 48 MB are
  full, the oldest moment goes; never moment 0 and never the present one. The
  answer to a moment that is gone names the nearest ones that are there.
- **The port reads only what it can work on.** If the door or the agent does not
  take what is there, it reads no more from the chip. Only then does the
  interrupt of the chip stay off.
- **A new `initialize` starts a new talk.** Answers to requests before it are
  dropped, because a new client counts its requests from the start again.
  `bridge.py` sends an empty line first, so that half a line of an earlier
  client ends there.
- **The broken builds**: `bad_mcp` in `floor/port`, `bad_noreturn` in `floor/door`.

## 5. Contract questions

Answered on 26 December 2026: the readings below are now in `docs/first-version.md`.

Those with a comment `CONTRACT?` in the code come first.

1. **"Up to 64,000 bytes per line" (12).** Reading: without the line end.
2. **Does an error end with its moment (12.2)?** The text says "always", the
   example has four lines and no moment. Reading: exactly the four lines.
3. **`job` without `seconds`.** Reading: 60, as for `run`.
4. **No time limit is given for `read` and `write`.** Reading: 10 s, and then
   the 5 s of 10.8.
5. **`read` may ask for 8,000 bytes, and a whole answer has 8,000.** Reading: the
   answer keeps its limit. `read` gives at most 7,700 bytes and says where to read on.
6. **SAVE of a Broken world (9.3).** Reading: history keeps it, but the door does
   not count on that moment. It goes back to the one before, and the step ends
   with an error.
7. **`code_no` for "no record".** Reading: 0, because records count from 1.
8. **Going back when the state before does not fit** (stand-in only). Reading: it
   goes back all the same, and the answer says that nothing was kept.
9. **An unknown tool.** Reading: -32602, as the MCP specification does.
10. **The news of 10.7 after a break.** If a step was running, its error tells the
    news, and the next `run` works. Only if no step was running is the next `run`
    or `write` refused with the news.
11. **`steps` without `from`** gives the newest lines; `count` is 20 if left out.
12. **PAGE.** Reading: after one SHOW the door sends a new PAGE at every change.
    Line 0 is the newest.
13. **The interface of `doorcore` (14.2).** Added: `begin` (starts, worlds) and
    `looked` (LOOK of a world). `replay` is left out, because there is no record.
14. **G still opens the gate without WANTGO and GOOK**, as before. There is no
    record in which the door could write a GO.

## 6. Changed outside my own files

- `floor/screen`: the strip says `no record yet`, the view Steps, and the text
  for images without a door. Its tests follow, `tests/steps.rs` is new.
- `tools/shot`: the picture `test-strip` shows the view Steps, too.
  `barehost.py` looks for dropped messages in the bottom row.
- `bench/tests/w00_world_runs.py`: one comment, because the fixed list moved.
- `bench/README.md`: W01 and the bridge. `Cargo.lock`: the two new crates.
- Nothing in `kernel/`, `boot/`, `crates/` and `world/`.

## 7. Not tested, and known limits

- Only QEMU 8.2.2 without hardware help. Never a real PC, never KVM. A real
  serial port carries about 11 KB in a second, so a long answer takes most of one.
- `bridge.py` was not tried on Windows or macOS. Its code avoids what differs
  there. The window of QEMU (`-display gtk`) was not tried here either.
- No agent with a real model has worked in it yet.
- No timer saves (9.3). What a job does between two steps is in no moment.
- 48 MB for moments. A world that has more than about 40 MB of changed pages
  gets no new moment. Its commands still run, and the agent is told. Freed pages
  count too, because the world kernel does not clear them.
- Many requests at the same moment were slow in QEMU, about 10 ms each. Repaired on
  27 December 2026: [step-2.md](step-2.md), section 2.
- The port switches on the buffers of its serial chip, and that throws away what the
  chip holds. So it first takes what is there: a line until its end, and after that
  until nothing has come for 20 ms. With 2 ms and no regard for lines, one of four runs
  of W01 with QEMU 11.0.3 lost a byte in the middle of the first line. A client that
  does not wait for the answer to its first line can still lose a byte, if this computer
  is busy for more than 20 ms just then.
- The test takes the Python of `PILOT_MCP_PYTHON`, else its own. In this
  container the default Python has mcp 2.3.0.

## 8. What the next step needs

1. The real history (section 9): SAVE takes the STEP record with it, and the
   code goes into SAVED. The door already reads all these fields and drops them.
2. The door: `replay`, rules, places, senders. Its size is the main risk: see
   section 0.
3. The tools `send`, `sent`, `withdraw` and `wait`: their places in `mcp.rs`
   are `TOOLS` and `Mcp::tool`, and the text `INSTRUCTIONS` must change with them.
4. The screen: the other views, moving in a list, B to go back, and WANTGO.
