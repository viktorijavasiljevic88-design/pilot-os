# Build notes: foundation

Step "foundation" of the workflow "first light". It went first and alone.
Everything the other builders of this workflow do stands on these files.

## 0. Read this first

1. **`/dev/null` is broken on this machine.** Since 16:55:19 UTC on 24 December
   2026 it is a plain file, not the null device. I did not do this: at that
   second my only running command was a `sleep`. Some other program replaced
   it. A plain file keeps what is written "to /dev/null". Cargo starts the
   compiler with `/dev/null` as its input, the compiler reads that text as
   source code, and cargo stops with
   `failed to run rustc to learn about target-specific information`.
   It happens only in a fresh target folder, and only when the file is not
   empty, so it comes and goes. Section 6 has the proof.
   - The repair, as root: `mknod -m 666 /dev/null.new c 1 3 && mv -f /dev/null.new /dev/null`.
     I did not do it, because the file is not mine to delete.
   - Until then: `tools/build.py` empties the file before each cargo run and
     says so. Before a plain `cargo` command in a fresh target folder, run `: > /dev/null`.
   - Other tools read `/dev/null` too. Expect odd faults until it is repaired.
2. **The contract was corrected several times while this step ran.** I saw six
   new versions between 16:51 and 17:12 UTC. These notes and the four crates
   fit `docs/first-version.md` as it was at 17:12 UTC
   (SHA-256 `f2b39f8b43e288370d043f0d7a3d8b7409084a346390d6e869aa80c46df373bf`).
   Section 8 says how to see at once whether it has changed since.
3. **There is no provisional call 57.** The contract now has its own way to
   read the gate: `LOOK` with 3 (section 3.3).
4. **Do not use the glyph functions of the library `spleen-font`.** They are
   wrong for the 8x16 font. Use `bench/font8x16.bin` (section 3.7 and question 9).

## 1. What is here

| File or folder | What it is |
|---|---|
| `Cargo.toml`, `Cargo.lock` | one cargo workspace; every library of section 14.4 with its exact version |
| `rust-toolchain.toml` | Rust 1.97.0 with both targets |
| `.gitignore` | `target/`, `out/`, Python leftovers |
| `crates/abi` | structures and numbers of sections 4, 5, 7, 8, 9 and the message kinds of 11 |
| `crates/checks` | `may_send`, `may_map`, `may_run`, `may_write` |
| `crates/rt` | start code, heap, kernel calls, `Put` and `Get`, panic; `link.ld` |
| `crates/seal` | `seal` and `open` for keys |
| `tools/build.py` | the build tool: `check`, `first-light`, `selftest` |
| `tools/fontdump` | writes the font file |
| `bench/font8x16.bin`, `bench/font8x16.LICENSE` | the font, and the licence of its letter shapes |
| `boot`, `kernel`, `floor/screen`, `floor/port` | placeholders. Each compiles and says in its first comment who writes it |

Own lines (not blank, not comment, not test): abi 336, checks 144, rt 278, seal 51.
Together 809. The limit for these four is 1,200.

## 2. Commands and results

All of these were run on 24 December 2026 from a clean tree (no `target/`, no
`out/`), in this order. Because of the broken `/dev/null` I ran `: > /dev/null` first.

| Command | Result |
|---|---|
| `cargo test` | 87 tests passed, 0 failed (10 s) |
| `python3 tools/build.py selftest` | passed |
| `python3 tools/build.py first-light` | wrote `out/first-light/disk.img` (82 MB) and `out/first-light/vars.fd` (11 s) |
| `python3 tools/build.py check` | passed: every crate compiles for its target (19 s when nothing is built yet) |
| `python3 tools/build.py first-light --bad bad_strip` | wrote `out/first-light-bad_strip/disk.img` and `vars.fd` |
| `cargo fmt --all -- --check` | clean |
| `cargo clippy --workspace --all-targets` | no warning; the same for the bare target and for the UEFI target |

**The image starts.** I started `out/first-light/disk.img` with the exact QEMU
command of section 15.3. After 1.8 s the first serial port showed the lines of
the boot placeholder. The placeholder prints `floor_sum`, the SHA-256 over the
kernel file and the six program files. It was the value that `build.py` had
printed (`59b5fe48...bc09c`). So the files inside the boot program are the
files that were built, bit for bit. The image built with `--bad bad_strip`
started too and showed its own, different sum. A screenshot is in
`out/shots/foundation-boot-placeholder.png` (not part of the repository). In
all I started QEMU five times, one at a time, and stopped each by its process id.

**The same source gives the same image.** I copied the source to another folder,
gave cargo another home folder, and built again. `BOOTX64.EFI`, `disk.img`, the
kernel file and the program files were the same, byte for byte, and so was
`floor_sum`. Tried on this machine only. For the record, at the end of this
step: `floor_sum` `59b5fe4805bb5f8305bd25dd60a63694f81933e99760a3436f89682c4a2bc09c`,
SHA-256 of `out/first-light/disk.img`
`5cbf7ad07f0484792fd708bb095dbc0d374a7104bd3effe1d62b0cdfe5d1cf21`.

**Every protection has a test that fails without it.** Each line is one run of
`cargo test -p CRATE --features FEATURE`:

| Feature | Removes | Tests that then fail |
|---|---|---|
| `checks/bad_map` | page number check in `may_map` | 2, for example `map_refuses_pages_outside_the_world` |
| `checks/bad_lease` | lease in `may_run` | 3, for example `run_stops_when_the_lease_ends` |
| `checks/bad_stop_world` | gate in `may_run` | 3, for example `run_stops_when_the_gate_is_closed` |
| `checks/bad_repeat` | rules 4 and 5 of `may_send` | 9, for example `rule_5_same_bytes_not_yet_seen_is_that_send` |
| `checks/bad_like` | rule 7 of `may_send` | 6, for example `rule_7_looks_like_an_older_send_is_refused` |
| `seal/bad_keyhost` | everything but the place number in the bound text | 8, for example `wrong_host_is_refused` |

I also changed the final source in 118 small ways, one at a time (a rule
removed, a `<` turned into `<=`, two fields swapped, a number changed), and ran
the tests each time; for the 8 changes to `build.py` that was its `selftest`.
110 changes made a test fail. 7 stopped the build: 3 at the layout checks of
`abi`, 4 because the tests use the changed interface. 1 was not noticed:
`fontdump` skips character lists that stand for a pair of characters, and the
Spleen font has no such list for ASCII, so no test can see that line.

**Do not run `cargo test --all-features`.** It switches on the `bad_` features, and then tests fail on purpose.

## 3. What builders need to know

### 3.1 The workspace

- A folder under `crates/`, `floor/` or `tools/` is a member as soon as it has a
  `Cargo.toml` and a `src` folder. Nobody edits the root `Cargo.toml` for it.
- **Write `Cargo.toml` before `src/`.** A folder with `src/` and without
  `Cargo.toml` stops cargo for everybody.
- Why the member patterns end in `src/..`: with a plain `tools/*`, cargo 1.97
  stops at every folder that is not a crate, for example `tools/__pycache__`. I
  tried it. Files that are not crates were never a problem.
- Each pattern must match at least one crate, or cargo stops. So there is no
  pattern yet for `world/`, `attacks/` or `bench/`. Who creates the first crate
  there asks the lead to add `"world/*/src/.."` (or the like) to the root file.
- Take a library with `name = { workspace = true }`. Versions and settings of
  section 14.4 are in the root `Cargo.toml` and nowhere else.
- Every crate builds on an ordinary computer too, so that plain `cargo test`
  works. A program for Pilot OS is an empty program there. The pattern is in
  the placeholders and in the first comment of `crates/rt/src/lib.rs`.
- To test only your own crate: `cargo test -p NAME`.
- Random tests print their seed. `PILOT_SEED=123 cargo test -p checks` runs them with another one.
- Formatting is plain `cargo fmt`. Four files of `abi` keep the line breaks of the contract and are skipped.

### 3.2 `abi`

- `abi::start`, `calls`, `world`, `disk` are also at the root: `abi::BootInfo`, `abi::SEND`, `abi::Frame`, `abi::SuperBlock`.
- Record kinds are in `abi::rec` (`abi::rec::MOMENT`), because their names clash with calls (`KEY`, `GO`, `CLEAR`).
- Message kinds are in `abi::kinds`, one module for each pair of programs: `abi::kinds::screen::STRIP`, `abi::kinds::history::SAVE`. Tool numbers: `abi::kinds::tool::RUN`.
- Addresses of section 5 are in `abi::layout`. This is more than the table in 14.1 says ("sections 4, 7, 8 and 9"). Boot, kernel, `rt` and the build tool need the same addresses, so I put them in one place.
- Numbers that the contract gives only in a table, a comment or a sentence have names too, for example `abi::SAY_MAX`, `abi::LOOK_GATE`, `abi::GATE_OPEN`, `abi::WHO_FLOOR`, `abi::rec::WHY_TIMER`, `abi::rec::VERDICT_REFUSED`. Each file lists them below the copied code.
- Not in `abi`: numbers that only one part uses, such as the interrupt vectors and selectors of 7.1 and 7.3 (kernel) and the limits of 9.6 (history, door).

### 3.3 The gate

The contract now has its own way to ask whether the gate is open: `LOOK` with 3
as its first argument, also allowed for the screen. The answer is in
`WorldLook`: `state` is 1 for open and 0 for closed, and `vector` is `stops`,
the number of F12 presses. So `abi` has `LOOK_GATE`, `GATE_OPEN` and
`GATE_CLOSED`, and no call 57. Two more things are new in the contract and
matter for kernel and screen: `KEY` returns `stops` in rdx, and `GO` takes that
`stops` as its argument and answers `STATE` if F12 was pressed since.

The task text of this workflow lists the calls of the first slice without
`LOOK`. The kernel of this slice needs `LOOK` at the gate all the same, or the
screen cannot know the state.

### 3.4 `rt`

What a floor program gets: `rt::send`, `recv`, `wait`, `now`, `random`, `info`,
`say`, `Put`, `Get`, the heap, and a panic handler (one line through SAY, then
`ud2`). Name the main function once with `rt::program!(main);`. It has the type
`fn() -> !`.

- `rt::call(number, a, b, c)` is one raw kernel call and gives `(rax, rdx)`. It
  is `unsafe`. Use it for the calls that belong to one program: GO, KEY and
  LOOK at the gate (screen), RESET and LOOK (door), PAUSE, TAKE, PUT, RUN (history).
- On an ordinary computer only `Put` and `Get` exist. The kernel calls are absent there, not faked.
- `rt::say` cuts a text longer than 200 bytes into several lines.
- `rt::random` panics if the kernel gives an error. It never returns bytes that are not random.
- `rt::recv` empties `to` first. Keep one `Vec` for many calls.
- `Get` never panics. A read that fails takes nothing. `Get::open` refuses a message whose `zero` field is not 0.

**What `rt` expects from the kernel when a program starts or is reset**
(the kernel builder must do exactly this):

1. rip is the entry of the ELF file (`_start`).
2. rsp is `abi::layout::STACK_TOP` (0x2000_0000).
3. The `StartInfo` page is mapped read-only at `abi::layout::START_INFO`, with `magic` = `START_MAGIC` and `abi` = `abi::ABI`. If not, the program panics at once.
4. The heap named in `StartInfo` is mapped and at least one page long.
5. No register carries an argument.

### 3.5 `checks`

- `may_send` has the eleven rules of 10.2 in their order. A place that the record does not know is given as `Rules { on: false, .. }`.
- `Facts.waiting` counts the waiting requests of this world. More than 32 cannot wait (`MAX_WAITING`).
- `Why::HasRead(bits)`: the bits are the places of the label that are not in `only_after`.
- `Why::LooksLike(n)` names one send. Rule 7 says "name all such sends": the door has the list and must add the others itself.
- `may_map` refuses: a page number outside the world, an address that is not a multiple of 4,096, an address from `USER_TOP` on, and any rights bit other than 1 and 2.
- `may_write`: see question 5 below for what `next_record` means.

### 3.6 `seal`

`seal(machine_key, &To { place, host, port, trust, pin }, nonce, key)`. The
result is the nonce, the sealed bytes, the tag. One test compares the result
with another implementation of the cipher (the Python package `cryptography`).
So the form on the disk cannot change by accident.

### 3.7 The font

`bench/font8x16.bin`: 95 glyphs for the characters 0x20 to 0x7E in order, 16
bytes each, one byte per row from top to bottom, bit 7 is the leftmost point.
The glyph of character `c` starts at byte `(c - 0x20) * 16`. SHA-256
`d95ca3f50c1b271488dbbacdb0d7097bce3290e54deda4db0bbbc02055bb2004`.
To make it again: `cargo run -p fontdump -- bench/font8x16.bin`. A test fails if the file in the repository is not what the tool writes.

The screen program takes the file in with `include_bytes!`; the placeholder shows the line.

### 3.8 `tools/build.py`

The steps of a build: floor programs, kernel, boot program, disk image.

- Floor programs are those of `screen, history, door, sender, net, port` whose folder `floor/NAME` exists. The others are empty files in this build, and the tool says so.
- The boot program gets the files through environment variables and takes them in with `include_bytes!(env!("PILOT_KERNEL"))`, and the same with `PILOT_SCREEN`, `PILOT_HISTORY`, `PILOT_DOOR`, `PILOT_SENDER`, `PILOT_NET`, `PILOT_PORT`. An empty file means: not built yet, so `Range { base: 0, len: 0 }`.
- The exact files that went into an image are kept in `out/NAME/parts/` (`kernel`, `screen`, ...). They still have their symbols. Use them to turn an address into a function name (`llvm-nm`, `llvm-objdump -d`).
- `floor_sum` is printed at every build.
- `--bad NAME` switches the feature on in every workspace crate of the build that has it, also in crates that are only used by others. The tool stops before it builds anything if no crate has the feature, or if no crate of this build has it.
- A broken image goes to `out/first-light-NAME/`, never to `out/first-light/`.
- Every cargo run gets the environment variable `PILOT_BAD`: the name of the broken build, or empty. The kernel can read it with `option_env!("PILOT_BAD")` for its first line on COM1 (15.8). I checked that the name arrives in the kernel file.
- `--target-dir DIR`: cargo's folder. Inside it the tool uses `floor/`, `kernel/` and `boot/`, because each group has its own compile settings.
- After every build the tool checks each kernel and floor file: linked at a fixed address, starts at its BASE, stays in its room, no part writable and runnable at once, entry inside code.
- The disk: GPT; partition 1 from 1 MB, 64 MB, FAT32 with one sector per cluster, made with `mformat`, `mmd`, `mcopy`; partition 2 with the type of section 9, 16 MB, all zero. The file is sparse.
- `vars.fd` is a copy of `/usr/share/OVMF/OVMF_VARS_4M.fd`.

Compile settings beyond 14.4, and why:

- Every build: `--remap-path-prefix=<cargo's home folder>=/cargo`. Libraries carry the path of their source file in their panic texts. Without this setting the folder name of the person who builds would be inside every image, and `floor_sum` would differ from machine to machine.
- Boot program: `-C link-arg=/DEBUG:NONE -C link-arg=/Brepro`. Without them the linker writes the time of the build and a changing number into the file, and the same source gives another image every time.
- Boot program: none of the "soft" settings. They are for the bare target. `sha2` picks its software code for UEFI by itself, and the sum it printed in QEMU was right.

Profiles in the root `Cargo.toml`, and why:

- `panic = "abort"` in both profiles: nothing in Pilot OS can unwind. Tests on the host are not touched by this; cargo always builds tests so that a failed test does not stop the others.
- Images are built with `release`. `overflow-checks = true`: a sum that does not fit stops the part with a panic. It must never go on with a wrong number, least of all an amount of money or a page number.
- No debug data in `release`, so the files inside the boot program stay small. For file and line of an address, build once with `CARGO_PROFILE_RELEASE_DEBUG=line-tables-only python3 tools/build.py check --target-dir target/NAME`, then `addr2line -e target/NAME/check-parts/screen -f -C 0x400000`. I tried it: it named `screen::main` and its line. The screen file grows from 21 KB to 991 KB that way.
- Everything else is cargo's default.

## 4. Contract questions

Each of these is a place where the contract is silent or unclear. I took the
smallest safe reading. The spot in the code has a comment that starts with
`CONTRACT?`, where there is code.

1. **Value of the field `abi`** in `BootInfo`, `StartInfo` and `WorldInfo`: not given. I set `abi::ABI = 1` for all three.
2. **`fb_format` and `fb_stride`** (section 4): no meaning given. Reading: both are what UEFI reports. Format 0 = bytes red, green, blue, unused; 1 = blue, green, red, unused (`abi::FB_RGB`, `abi::FB_BGR`). Stride counts points per line.
3. **Registers at the start of a floor program**: section 5.2 gives addresses, but no section says what rsp and the other registers hold. Reading: the five points of 3.4.
4. **`may_map`**: the contract does not say what happens with an address inside a page or with rights bits other than 1 and 2. Reading: both are refused.
5. **`may_write`**: 14.2 gives only the signature. Reading, from 9.1, 9.3 and 9.5: block 0 is never written; a block past the end of the disk never; a record block only inside the record area and only at block number `next_record` or later, where `next_record` is the number `n` of the first block that is not yet part of the record; a page or node only inside the page area and only if `page_in_use` is false.
6. **`BOOT.older`** (9.5): "0, 1 or 2" without saying which is which. Reading: 0 = fits, 1 = the disk is older, 2 = the disk was used on another PC.
7. **Rule 2 of 10.2**, "Read with mode hold: rule 5, then hold": no reason is named for this hold. Reading: `AskFirst`. Rules 6 and 7 are not applied to reads.
8. **Bound text of a sealed key** (13.2): the parts are named, their bytes are not. Reading: one after another, `pilot-key-1`, place (1 byte), host, port (2 bytes, little-endian), trust (1 byte), pin (32 bytes). Only the host has no fixed length, so two servers never give the same text.
9. **The library `spleen-font` 0.2.0 reads its own 8x16 font wrongly.** Section 14.4 gives it to the screen. The font file in it has the old PSF1 form. The library takes the two head bytes `mode` and `height` the other way round and believes a glyph has 3 rows. Its glyph functions give rubbish for this font. (Test `the_librarys_own_reader_gets_this_file_wrong` in `tools/fontdump` shows it.) What I did: `fontdump` takes only the bytes of the file from the library (`FONT_8X16`) and reads the PSF1 form itself. I checked the glyphs by eye and against the character list in the file. The screen placeholder has no dependency on the library. Section 14.4 should say "used by tools/fontdump", and that the screen includes `bench/font8x16.bin`.
10. **A crate needs a `src` folder and each folder pattern needs a crate** (see 3.1). Sections 14.1 and 15 do not know this limit of cargo.

Smaller things I noticed and did not decide, because they belong to other builders:

- `SAY` prints `name: text`. Which name do the four senders get?
- `WAIT` with a time and an empty mask: does it return `UNTIL` although the bit was not chosen?
- The `state u8` of each world in the `STRIP` message has no list of values.

## 5. What was not tested

- **No code of `rt` for Pilot OS has run.** There is no kernel yet. The start code, the heap, the kernel calls and the panic handler compile and link, and the machine code of `_start` looks right. That is all. `Put`, `Get` and the panic line are tested on the host.
- The kernel placeholder and the floor placeholders have never run. Only the boot placeholder has.
- `checks` and `seal` are tested on the host only. For the bare target they compile.
- The build was tried on this machine only: Linux, QEMU 8.2.2, mtools 4.0.43, OVMF at the path of 15.3.
- "The same source gives the same image" was tried in two folders of this machine, not on a second computer.
- The image was started in QEMU, never on a real PC.
- `--bad` was tested as a build step: the right crates get the feature, and the files differ. No test of section 16 has run with it.
- I did not look for what replaced `/dev/null`, and I did not repair it.

## 6. The broken `/dev/null`, with proof

`stat /dev/null` says: regular file, birth 2026-12-24 16:55:19 UTC. The other
entries of `/dev` are from 23 December. At 16:55:19 my shell was inside a
`sleep 10` of a loop that waited for the contract to stop changing. The
contract itself was written again at 16:55:30, so another agent was at work in
those seconds. A program that runs as root and writes its output "to
/dev/null" by making a new file and renaming it does exactly this. I do not
know which program it was.

How it shows:

```
$ echo 'this is not rust `' > /dev/null
$ CARGO_TARGET_DIR=target/fresh cargo build --release --target x86_64-unknown-none -p screen
error: failed to run `rustc` to learn about target-specific information
  error: unknown start of token: `
  1 | this is not rust `
$ : > /dev/null          # empty it
$ CARGO_TARGET_DIR=target/fresh cargo build ...      # works
```

Build scripts of libraries write their error texts to `/dev/null` all the time,
so the file fills by itself. A target folder that already holds cargo's answer
(`.rustc_info.json`) is not hit, which is why the fault comes and goes. It hit
my own clean-tree run twice before I found the cause.

## 7. Things outside my files

- The lead should keep `Cargo.lock` in the repository.
- `bench/font8x16.LICENSE` is a file my task did not name. The Spleen licence asks that its text goes with the glyphs.
- rustup installed the toolchain `1.97.0` on this machine when I added `rust-toolchain.toml`. It is the same compiler as the `stable` that was there (2d8144b78).
- `/dev/null`: see section 0.

## 8. If the contract changes again

`crates/abi`, `checks`, `rt` and `seal` each have a test `tests/contract.rs`. It
reads `docs/first-version.md` and compares it with the source: the code of
sections 4, 7, 8, 9.1 and 14.2 word for word, the addresses of section 5, the
record kinds, the message kinds, the tool numbers, the linker script, and
every other number in `abi` together with the sentence of the contract that
gives it. It ignores only comments, white space and the comma after a last item.

So after any correction of the contract run:

```
cargo test -p abi -p checks -p rt -p seal
```

A failing test names the section and prints what the source lacks. That is
how I found out that the contract was being corrected under me: first the
tests for section 9 failed, a minute later also the one for section 11. The
corrections reached sections 7, 9, 10, 11, 13 and 14: the gate got `LOOK` 3,
`RecBlock` got `who`, record 19 and message 0506 came, message 0584 went,
`may_send` got an eleventh rule, and `seal` got `To`. I then read the whole
contract again and brought the four crates up to it. A builder who sees such a
test fail has not broken anything: the contract moved. Tell the lead. Do not
edit the four crates.

What these tests cannot see: a change of meaning that leaves the code and the
numbers alone. The last correction I saw (17:12 UTC) was of that kind: the
wording of rules 5 and 7, and a second meaning for verdict 4. I read it in
full. It touched one name in `abi` (`rec::VERDICT_REFUSED`) and nothing else
in the four crates.
