# Build notes: the disk

The library for section 9, its simulation with power cuts, and the tool that
makes a disk. Written on 26 December 2026 against `docs/first-version.md`
(SHA-256 `6b621ded...`). Since then the plan has answered all questions of
section 5, and `full` has a third number, for the floor's part of the record.

**Later:** the system runs with these disks, `tools/build.py` calls the image
tool, and what section 6 asks for is done but the keys: `record.md`.

## 0. Read this first

1. **The library works in the simulation.** 37,601 power cuts in 4,900 random
   histories, and no confirmed thing was lost. All ten broken builds are caught.
2. **The image tool works.** It makes `images/disk.json`, `test.json` and
   `npm.json`. No PC has started from such a disk yet: that was not my part.
3. **The keys of the test servers do not exist yet.** `test.json` and
   `npm.json` need `bench/keys/mirror.pub`, `bank.pub` and `evil.pub`. Without
   them the tool stops and says which file is missing and how to make it.
4. **No real disk was used.** The driver is the next step: section 4 is for it.
5. `crates/histfmt` has 1,149 own lines. That leaves 651 for the history program.

## 1. What is here, and how I know that it works

| Command | What it does | Result |
|---|---|---|
| `cargo run --release -p floorsim -- cuts --runs 400 --seed 1` | power cuts (T10, T24) | 3,051 cuts, 1,816 of them inside a call, and 397 resets; 0 faults, 8 s |
| the same with `--runs 4500 --seed 1000` | | 34,550 cuts, 0 faults, 84 to 97 s |
| `cargo run --release -p floorsim -- damage --runs 20 --seed 1` | flipped bits, old copies, a cut end, unknown kinds (T09) | 3,350 flips, 0 faults, 3 s |
| `python3 tools/floorsim/broken.py` | the ten broken builds, then the normal one | all caught, normal build clean, 90 s |
| `cargo run --release -p floorsim -- numbers` | what a save and a start cost on a full 8 GB disk | section 3 |
| `cargo test --release -p histfmt --test strange` | 20,000 disks with nonsense whose sums are right | no panic, no endless loop, no request above 16 MB; 25 s |
| `cargo test -p histfmt -p floorsim -p image` | the short form of all this | ok, 10 s |

A run is repeated with its seed: every fault prints the command. Without
`--release` floorsim is about 28 times slower.

**How `cuts` works.** Two worlds start from one shared image. Then come steps,
timer saves, records of the door, going back, thinning, full shares, a full
record, and power cuts at random writes and flushes. The disk keeps every
block since the last flush in a list; a cut keeps a random part of it in
random order, one block half written. Sometimes the PC only starts again and
the disk never loses power. After each start a **second reader**, written from
section 9 without histfmt (`tools/floorsim/src/reader.rs`), reads the disk and
compares it with books that the simulation keeps itself. The checks:

| Check | What must be true |
|---|---|
| `opens` | the disk opens |
| `records` | every confirmed record is there with its bytes, and after them at most the whole group that was on its way |
| `memory` | every kept moment has the right memory and registers |
| `start` | each world starts with its present moment and a new epoch |
| `works` | nothing fails that must work |
| `code` | the record code is the one on the disk |
| `share` | no world uses more pages or record blocks than its share |
| `keeps` | the moments of 9.6 stay |

15.5 also wants "nothing was sent that is not in the record". There is no door
in floorsim yet, so nobody checks that.

**The image tool.**

```
cargo build --release -p image
target/release/image images/disk.json --boot out/NAME/BOOTX64.EFI \
    --worldsys out/world/worldsys --out out/disk [--keys DIR]
target/release/image --look out/disk/disk.img [--all]
```

The first call writes `disk.img` and the boot file with the world sizes in it.
It reads the new disk again before it gives it its name. The second one prints
every moment (`whole` or `DAMAGED`) and the last 40 records, or all of them;
it never changes the disk. Without places no key is needed.

| Image | File | Takes on this disk | Time |
|---|---|---|---|
| `disk.json` | 1,024 MB | 9 MB | 0.06 s |
| `test.json` (keys made for the trial) | 1,024 MB | 12 MB | 0.08 s |
| `npm.json` (the same) | 8,192 MB | 152 MB | 0.8 s |

A throwaway script with only Python's `struct` and `hashlib` read all three
disks from the text of section 9: every sum was right, unused bytes were zero,
and every world was byte for byte the one that `tools/firstmoment` makes. The
partition table was byte for byte the one of `gpt()` in `tools/build.py`.

## 2. Broken builds

Cargo features of histfmt. `broken.py` fails if one is not caught, if the
normal build has a fault, or if a feature is missing in its list.

| Feature | Test | Found by | At check |
|---|---|---|---|
| `bad_flush1` | T10 | `cuts`: 51 of 400 runs | `memory` |
| `bad_flush2` | T10 | `cuts`: 399 of 400 | `records`, `opens` |
| `bad_early_free` | T10 | `cuts`: 36 of 400 | `memory` |
| `bad_room` | T24 | `cuts`: 133 of 400 | `works` |
| `bad_share` | T24 | `cuts`: 16 of 400 | `share` |
| `bad_code` | T01 | `cuts`: 400 of 400 | `code` |
| `bad_sum` | T09 | `damage`: 20 of 20 | `damage a` |
| `bad_middle` | T09 | `damage`: 20 of 20 | `damage b` |
| `bad_starts` | T09 | `damage`: 20 of 20 | `damage c` |
| `bad_newer` | T09 | `damage`: 20 of 20 | `damage e` |

## 3. Numbers

`floorsim numbers`: a disk of 8 GB with a record of 1 GB, world 0 of 1 GB,
world 1 of 64 MB. Time of the library alone, without disk and memory, on this
computer. Left: SHA-256 by the processor (1,750 MB/s). Right: in software, the
way of the real floor (363 MB/s). The emulator does 57 to 90 MB/s, so there
the times are 4 to 6 times those on the right.

| What | Blocks read | Written | ms | ms in software |
|---|---|---|---|---|
| a small step, 3 pages in 3 places | 0 | 11 | 0.06 | 0.15 |
| 4,000 pages side by side | 0 | 4,037 | 9.5 | 44 |
| 4,000 pages, each alone | 0 | 5,740 | 16 | 65 |
| 4,000 pages in pieces of 16 | 0 | 4,278 | 10 | 48 |
| a small step, all shares full, 156 moments kept | 0 | 10 | 0.08 | 0.15 |
| back by 60,000 pages | 55,519 | 1 | 155 | 611 |
| **start, record 89% full**: `open` | 305,623 | 0 | 780 | 3,386 |
| `load` of world 0 (84,000 pages in use) | 84,033 | 1 | 204 | 929 |
| `load` of world 1 (16,384 pages in use) | 16,514 | 1 | 39 | 190 |
| `replay` of 16,634 records, 957 MB | 233,584 | 0 | 562 | 2,574 |

- Three pages side by side need 8 blocks: 3 pages, 2 leaves, 1 middle node,
  1 root, 1 record block. Every save has two flushes, going back has one.
- **Heap: 17 MB at most** in all of this. The rule: 32 bytes for each page of a
  world, 4 bytes for each block of the page area (with two worlds), and about
  100 bytes for each kept moment. So 64 MB of heap are enough up to a disk of
  about 45 GB. The record is never held in memory, only one group of it.
- **Stack:** 48 KB are enough for the library with the fake disk of `numbers`;
  32 KB are not.
- **A start with a full record is slow in the emulator:** `open` 14 to 22 s, the
  worlds 5 to 7 s, `replay` 11 to 17 s. The contract wants every sum checked.
  With the small images it is about 0.1 s of SHA-256.

## 4. For the next builder: the history program with a real driver

**A start.** `open`, then `older(starts)`, then `log` BOOT, then `load` for each
world, then `replay(1)` for the door. BOOT comes before `load`, because `load`
writes the BACK. The texts of 9.5:

| Answer | Text |
|---|---|
| `open`: `Damaged(n)` | THE RECORD IS DAMAGED AT BLOCK n |
| `open`: `Newer` | THIS DISK WAS WRITTEN BY A NEWER PILOT OS |
| `open`: `BadFormat` | not one of our disks; stop with a message |
| `older`: 1, 2 | THIS DISK IS OLDER THAN THIS PC EXPECTS / ... LAST USED ON ANOTHER PC |
| `load`: `Damaged` | WORLD n IS DAMAGED, this world stays stopped |
| `load`: `skipped` is not empty | the world starts from an older moment; say so |

**The rules of the calls.**

- `load` takes a world whose memory is all zero, once after each `open`. The
  library believes that. Check that `regs` has 672 bytes before PUT: a strange
  disk can hold any length.
- `save` with why 3: give the target of the put-back as `step`, so that making
  room does not drop it. The record gets step 0.
- TAKE forgets the written pages, the library does not: after `Full` it keeps
  the list for the next `save` or `back`.
- `back` answers `Damaged`: the memory is as before, and the world may go on. (Not
  if the save before it was refused with `Full`: question 11.) It answers `Io`:
  the memory is no moment at all, never RUN.
- After one `Io` every call that writes answers `Io` until the next start. That
  is "no record, no run". Do not try again.
- Call `thin` after every save. With up to 100 moments it returns at once.
- At 100% of its share a world gets `Full` for `save`, `log`, `thin`, and `back` by
  1 and 3. `back` by 2 (the owner) and `load` use the part of the floor.
- A start costs up to 3 record blocks from the floor's 10%. With a record of
  2 MB that is enough for about 17 starts, with 64 MB for more than 500.
- `replay` can stop (when `each` says false) and go on later from any number without
  reading from the start again. It checks every sum once more.

**The driver.** `Disk` works block by block. The library helps it: `open` and
`replay` read the record in rising order, a save writes in rising order and
side by side where there is room, and `load` finds the pages of one save in
the same order again. So read 256 KB ahead and join neighbouring writes, as
14.1 says. `write` may return early. `flush` must wait for all writes before
it, send FLUSH, and report **any** write that failed since the last flush.

**The broken builds in an image.** `floor/history/Cargo.toml` needs features with
the same names that pass on to histfmt (`bad_sum = ["histfmt/bad_sum"]`).

## 5. Contract questions, and my reading

All are answered in the plan, on 26 December 2026. Numbers 1 to 14 are as read
here. For number 15 see section 9.6: the third number of `full` warns before.

1. **9.5, point 7** has a text that 14.2 cannot tell apart: `Fail::Newer` is new. A
   superblock with a version above 1 and a WORLD with more than 3 levels say
   the same.
2. **9.5, point 6**: the comparison of the start counters is `Opened::older`, new too.
   `bad_starts` needs a place in a library.
3. **9.5, point 2**: the `n` of the text is the first record block with which the
   chain does not go on. After a flipped bit that is the damaged block itself.
4. **9.5** does not know the reset without power loss. The disk can then show
   blocks that are not safe yet. `open` begins with a flush.
5. **9.1** sets no limit for a group, but the 1,024 blocks of 9.5 need one. So
   a longer group (4.1 MB) is refused with `BadFormat`.
6. **9.6, "or the one it is going back to"**: `save` has no parameter for it. With
   why 3 it is `step`.
7. **9.2**: `parent` of moment 0 is 0. `pages_written` counts pages that are other
   than in the parent.
8. **9.6**: THIN is counted in the record share of its world. The floor may use
   record blocks that the worlds left free, not only its 10%.
9. **9.6, `keep`**: the 10 minutes and the days are counted from 1970. "Newest"
   is the highest number, because a clock can be set back.
10. **9.6** gives no greatest number of moments. I took 10,000, so that a strange
    disk cannot ask for all the memory.
11. **9.4**: if a put-back is refused and the pages from before cannot be read again
    either, `back` answers `Io` and the world stays stopped. If the save of step 1
    was not possible (`Full`), a refused put-back loses what was not saved. Then
    the world must be put back to another moment before it runs again.
12. **15.2** has no word for "any place" and "no limit". The tool knows
    `"only_after": "any"` and `"day_limit": "none"`.
13. **10.1**: place p is bit p of `only_after`. Several `choices` lie in one text with
    a line break between them, which no field can hold. `most` counts cents for
    an amount and bytes for a text, and is 0 for the other kinds. **The door must
    read it the same way.**
14. **15.2**: a `pin` NAME is `bench/keys/NAME.pub`, a PEM text `PUBLIC KEY` as openssl
    writes it. The pin is the SHA-256 of its bytes. `disk_mb` is the whole file.
15. **9.6** does not say what happens when the floor's part of the record is used up
    too. `log` and `load` then answer `Full`, so no start works any more. There is
    no text for it, and nothing warns before.

## 6. Needed in files that are not mine

- `tools/build.py`: for an image that has a file in `images/`, call the tool above
  instead of `make_disk` and `tools/firstmoment`. `vars.fd` stays as it is.
- `bench/keys/`: `mirror`, `bank` and `evil`, each with `openssl pkey -in NAME.key
  -pubout -out NAME.pub`.
- `floor/history`: its stand-in `keep.rs` goes; `histfmt::keep` is the real one.
- `Cargo.toml` of the workspace does not list `histfmt` under
  `[workspace.dependencies]`. floorsim and image name its path instead; history
  can do the same. Another line there would be nicer.
- `Cargo.lock` has three new entries: `floorsim`, `histfmt` and `image`.

## 7. Not tested

- A real disk, a real driver, QEMU, a start from one of these images.
- `check.py`: it did not exist for me. Only my own two readers saw the disks.
  (Since then it does, see [check.md](check.md).)
- Blocks that tear inside a sector of 512 bytes. A torn block here has its first
  or its last sectors new and the others old.
- A disk on which a record block cannot be read at all: `open` then answers `Io`,
  and the PC does not start. For a page it counts as damage.
- Disks above 8 GB and worlds above 1 GB.
- Two equal keys in one object of the JSON file: the last one counts, silently.
