# Build notes: screen

Step "screen" of the workflow "first light": the owner's screen program with
the strip, the stand-in for the port, and the tool that writes pictures of
the screen.

**These notes are about the first slice.** Since 27 December the rows 2 to 47 show the
four views, the cards and the typing of keys: `step-3.md`, section 9. What is said here
about the strip, the colours, the font and the picture tool still holds.

## 0. Read this first

1. **It works on the real kernel, as the tree was at 18:28 UTC on 24 December
   2026.** I built a private image from the tree (not into `out/first-light`)
   and ran the harness's own test T00 on it. It passed, 7 checks in 10 s. The
   same with `bad_strip` failed at check 2 and nowhere earlier. Kernel, boot
   program and harness are the work of other agents and were still changing.
   The join agent must run T00 again on the final tree.
2. **The key G opens the gate without a record.** There is no door in this
   slice (since 27 December it does not: `record.md`). The contract wants
   WANTGO and GOOK first (10.4, 11). Whoever joins
   the screen to the door must change `View::key`. See question 1.
3. **The harness already uses my numbers.** `bench/tests/t00_first_light.py`
   has the colours and the clock text of section 2 below in its table. If
   someone changes a text or a colour of the screen, that table changes too.
4. **The body text of the screen names what is not built.** It is a fixed text
   in `floor/screen/src/body.rs`. Whoever builds one of the missing parts
   changes it in the same step, or the screen says something false.
5. The contract did not change while I worked. I used the version of 17:12
   UTC (SHA-256 `f2b39f8b...`).

## 1. What is here

| File or folder | What it is |
|---|---|
| `floor/screen/src/lib.rs` | the library half: no kernel call, tested on an ordinary computer |
| `floor/screen/src/view.rs` | `Grid`, `Do`, `View`: the interface of section 14.2, word for word |
| `floor/screen/src/strip.rs` | rows 0 and 1: the columns of 13.1, the STRIP message of section 11 |
| `floor/screen/src/body.rs` | rows 2 to 47 of the first slice; the four views and the cards will take this place |
| `floor/screen/src/keys.rs` | the keyboard table: scan code set 1, US layout |
| `floor/screen/src/text.rs` | text into cells: the escape rule of 13.1, the rule for texts that do not fit |
| `floor/screen/src/font.rs` | the font (`bench/font8x16.bin`), the colours, the drawing of points |
| `floor/screen/src/main.rs` | the program: waits, reads gate, keys and wire, draws |
| `floor/screen/tests/` | 53 tests, and 2 more for the broken build |
| `floor/port/src/main.rs` | STAND-IN for test T00, not the real port: says `tick N` |
| `tools/shot/` | host tool: pictures of the screen as PNG or text, made by the screen's own code |
| `tools/shot/screens/*.txt` | the three scenes as text; a test fails when the screen changes |
| `tools/shot/barehost/` | runs the real `screen` and `port` files on Linux with a stand-in for the kernel calls |

The library is the crate `screen`. The interface of 14.2 is its module
`screen::view`. The keyboard table is `screen::keys`, font and drawing are
`screen::font` (question 11).

Own lines (not blank, not comment, not test): screen 620 of 1,200; port 21.
`tools/shot` is a workbench tool and has no limit: 156 lines of Rust without
its tests, and the Python and C of `barehost`.

`Cargo.lock` changed: cargo added the package `shot` to it, for my new crate.

## 2. What the screen shows: exact texts, columns and colours

128 x 48 characters of 8 x 16 points at the top left. All of this is what the
code does now, and the tests pin it.

### 2.1 Colours (red, green, blue)

| Where | Letters | Ground |
|---|---|---|
| rows 0 and 1 while stopped | white (255, 255, 255) | red (170, 0, 0) |
| rows 0 and 1 while running | white (255, 255, 255) | blue (0, 0, 170) |
| rows 2 to 47 | grey (192, 192, 192) | black (0, 0, 0) |
| the rest of a bigger screen | | black (0, 0, 0) |

- An empty cell has only the ground colour. So column 127 of row 0 is all red or all blue.
- In memory a point is four bytes: red, green, blue, 0 (`fb_format` 0) or blue, green, red, 0 (`fb_format` 1). QEMU gives format 1.
- A byte without a glyph (below 0x20, above 0x7E) would show as a full block in the letter colour. `View` never puts such a byte into the grid.
- With `bad_strip` rows 0 and 1 are empty and have the colours of the other rows. The rest of the screen is drawn as always.

### 2.2 The strip

The last column of every field stays empty. A text that does not fit is cut,
and the last cell that the field may use then holds `>`.

| Row | Columns | Before the door has spoken | After a STRIP message |
|---|---|---|---|
| 0 | 0 to 7 | `PILOT` | `PILOT` |
| 0 | 8 to 17 | `STOPPED` or `RUNNING`, from the gate | the same |
| 0 | 18 to 29 | `start N`, N from `StartInfo.starts` | `start N`, N from the message |
| 0 | 30 to 78 | `no door yet` | `world 0 running step 12 moment 57 saved 3 s ago` |
| 0 | 79 to 127 | `no door yet` | the same for world 1 |
| 1 | 0 to 31 | `no door yet` | `record 1234-7f3a9c21d0b4e6f8` |
| 1 | 32 to 47 | empty | `waiting 1` |
| 1 | 48 to 79 | empty | the text `totals` of the message |
| 1 | 80 to 127 | `F12 stops everything` | the warning, or `F12 stops everything` |

- State of a world: 0 `empty`, 1 `paused`, 2 `running`, 3 `broken`; any other number N shows as `state N`.
- Age: `N s` below one minute, then `N min`, from one hour `N h`, from 48 hours `N d`. A `saved_at` after the present time shows as `saved ? ago`.
- If the world text does not fit, the step is left out: `world 0 running moment 1234 saved 3 s ago`.
- A world that the message does not list leaves its field empty.
- The record code is the number, a `-`, and the 8 bytes of `code` as 16 small hex digits.
- Warning: `older` 1 gives `THIS DISK IS OLDER THAN THIS PC EXPECTS`, `older` 2 gives `THIS DISK WAS LAST USED ON ANOTHER PC`. Else the text `alert`. If both are there, each shows for two seconds in turn.
- A byte that is not printable ASCII shows as `\x1b` (backslash, x, two small hex digits). A backslash shows as `\x5c`.

### 2.3 The other rows

- Rows 3 to 14: the fixed text of the first slice. See `tools/shot/screens/stopped.txt`.
- Row 16: `Messages from the door: none`, later `Messages from the door: 3 read, 1 dropped`. Starts at column 2.
- Row 47, from column 0: `G = go   F12 = stop everything` while stopped, `F12 = stop everything` while running.
- Row 47, ending in column 127: `on for N s`, the whole seconds since the start. A pattern for it: `on for (\d+) s\s*$`.

### 2.4 Lines on COM1

The kernel puts the name in front. The screen says:

| Line | When |
|---|---|
| `screen: first picture drawn: 1024 x 768 points, start 1` | after the first picture is on the screen |
| `screen: the gate is closed` | right after the line above, and each time the state that the screen draws has changed to closed |
| `screen: the gate is open` | each time it has changed to open |
| `screen: G: F12 was pressed after it, so the gate stays closed` | GO answered STATE |
| `screen: G: the kernel did not open the gate: error N` | GO answered another error |
| `screen: a message for the door is lost: error N` | SEND failed; nothing sends in this slice |
| `screen: panic at floor/screen/src/main.rs:LINE: ...` | the screen stops; see below |

The two gate lines come after the drawing. A test can wait for one and then
take its screenshot. They say what the program saw, not what the picture
shows: with `bad_strip` they still come.

The screen program stops (panic, so the PC stops by 7.1) when: `StartInfo.fb`
is not 0x5000_0000; the screen is smaller than 1024 x 768; `fb_format` is not
0 or 1; LOOK at the gate gives an error. Each time one line says which.

The stand-in port says `port: STAND-IN for test T00, not the real port: it
only counts while it runs` once, then `port: tick 1`, `port: tick 2` and so
on, 100 ms after each other. After a stop it goes on with the next number as
soon as the gate opens, and then again every 100 ms. There is no burst.

### 2.5 Keys

- G (code 0x22, with or without Shift or Caps Lock) while stopped: the program calls GO with the `stops` that came with the code. While running G does nothing.
- F12: the kernel acts. The screen only draws what LOOK says.
- No other key does anything yet. The table knows them: characters with Shift and Caps Lock, Enter, Esc, Backspace, Tab, arrows, page up and down, Home, End, Insert, Delete, F1 to F12.
- Not followed: Ctrl, Alt, Num Lock. The number block gives no digits.

## 3. How it was tested

All on 24 December 2026, with my own cargo folder `target/screen`.

| Command | Result |
|---|---|
| `cargo test -p screen -p shot -p port` | 59 passed, 0 failed (screen 53, shot 6) |
| `cargo test -p screen --features bad_strip --test bad_strip` | 2 passed: rows 0 and 1 are empty and have no colour of their own |
| `cargo test -p screen --features bad_strip --no-fail-fast` | 34 of the 53 other tests fail, as they must |
| `cargo test --workspace` | 188 passed, 0 failed, with the crates of the other agents as they were at 18:21 UTC |
| `cargo fmt -p screen -p port -p shot -- --check` | clean |
| `cargo clippy -p screen -p port -p shot --all-targets -- -D warnings` | no warning; the same for the bare target with the settings of `tools/build.py` |
| `python3 tools/build.py check --target-dir target/screen` | passed: screen 48,024 bytes, port 28,360 bytes |
| `cargo run -p shot -- stopped out/shots/view-stopped.png` (and `running`, `test-strip`) | three PNG files of 1024 x 768 |
| `python3 tools/shot/barehost/barehost.py --parts target/screen/check-parts` | every check passed (39 checks) |
| the same with the `bad_strip` files and `--broken bad_strip` | passed: the check of the strip fails, the rest is drawn |
| the harness's T00 on a private image of the tree (see below) | passed, 7 checks, 10 s |
| the same with `bad_strip` | FAILED at check 2: `row 0, columns 0 to 7 show "        ", not "PILOT"` |

**What the host tests cover.** The strip columns of 13.1 for stopped and
running; every field of a STRIP message with normal and with largest values;
every proper beginning of a good message, wrong kinds, bytes left over (all
dropped and counted); 60,000 random messages (never a panic, every cell stays
printable, every field stays in its columns); the escape rule for all 256
bytes and for 20,000 random texts, which must read back as the text; the
keyboard table against a second table in the test; G while stopped and while
running; the painter read back cell by cell with the font, in both colour
formats, with longer lines and a bigger screen; that only changed cells are
drawn again. Three tests read the contract and fail when the interface of
14.2, the table of 13.1 or the fields of STRIP change there.

**Pictures read with the harness's reader.** I opened the PNG files of `shot`
with `bench/harness/screen.py`, which another agent wrote. It read every
block, and the strip check of T00 found nothing wrong.

**The real programs before the kernel existed.** `tools/shot/barehost` loads
the files that were built for the bare target into Linux processes at the
addresses of 5.2 and answers their kernel calls under ptrace, as section 1 of
`docs/build-notes/kernel.md` promises. It is not Pilot OS and not test T00.
It plays the steps of T00 and more: start, 3 s stopped, G, ticks, F12, G
again, G and F12 in one go (GO must be refused), messages on the screen's
wire, a second start, other screens, and four things that must stop the
screen. For me this was the first run of any code of `rt`: start code, heap,
kernel calls, the panic line. The screen used 7,616 of its 65,536 bytes of
stack.

**Small changes to the source.** In a copy of the repository I changed the
final source in 113 small ways, one at a time: 97 in the library and in
`shot`, 16 in the two programs. The first run showed three things. One change
no test noticed: a held Caps Lock key switching again and again. My test had
pressed it three times; I made it four and two. One change did not compile; I
wrote it another way. One change made a program spin without a kernel call,
and `barehost` waited for ever; it now ends such a program after 5 s. After
that all 113 changes made a test or the rehearsal fail.

**On the real kernel.** A scratch script built an image from the tree with
the functions of `tools/build.py`, into my scratch folder, and ran the
function `run` of `bench/tests/t00_first_light.py` on it with the name
`screen-builder-T00`. So it wrote nothing into `out/first-light` and did not
touch the pictures `out/shots/T00-*.png` of other runs. Runs at 18:06, 18:20,
18:24 and 18:28 UTC passed, the last one with the final files of the screen
(`floor_sum` `4307264c...`). Each time the run with `bad_strip` failed at
check 2. In the run of 18:20 the strip was there 1.7 s after the start of
QEMU, RUNNING 0.07 s after G, STOPPED at the first screenshot after F12.
One more start of the script, at 18:20 with `bad_strip`, ended before T00
began. I did not keep its output and do not know why; the kernel source was
being edited in those minutes. I started it again and it ran as above.

### Pictures

None of these are in the repository (`out/` is ignored).

| File under `out/shots/` | What it is |
|---|---|
| `screen-builder-T00-2-stopped.png`, `-4-running.png`, `-5-stopped-again.png` | **screenshots of QEMU**: Pilot OS started from the disk image, taken by the harness's T00 |
| `screen-builder-T00-bad_strip-failed.png` | the same for the broken build: no strip |
| `barehost-1-stopped.png`, `-2-running.png`, `-3-stopped-again.png`, `-4-test-strip.png` | the framebuffer of the real screen program, run on Linux with a stand-in for the kernel. Not a started OS |
| `view-stopped.png`, `view-running.png`, `view-test-strip.png` | made by `shot` on an ordinary computer with the screen's own code. Not a started OS |

The two `test-strip` pictures show a STRIP message that a tool made up, to see
every field. No door exists. The warning field says so in the picture:
`TEST PICTURE: NO DOOR SENT THIS`.

## 4. Contract questions

Each has a comment that starts with `CONTRACT?` in the code, where there is code.

1. **G and the record.** By 10.4 the GO record must be on disk before the gate
   opens: the screen sends WANTGO, the door answers GOOK, then the screen calls
   GO. But `View::msg` has no `out` (14.2), so the view cannot ask for GO when
   GOOK arrives. And this slice has no door. Reading: G while stopped gives
   `Do::Go` at once. The contract should give `msg` an `out`, or say how GOOK
   leads to GO.
2. **Which clock is `now` in `View::draw`, and which is `saved_at` in STRIP?**
   Reading: both are the time since the start, as TIME gives it in rax. That
   cannot be right for long: a moment that was saved before this start has no
   time since the start. It needs the clock that counts from 1970. `draw` gets
   one number, and the clock in the bottom row needs the time since the start.
   Until this is decided, a `saved_at` that lies after `now` shows as
   `saved ? ago`, not as a wrong age.
3. **The values of `state` for a world in STRIP** have no list. Reading: the
   numbers of LOOK (0 empty, 1 paused, 2 running, 3 broken). Other numbers
   show as `state N`. Where do "damaged" and "stays stopped" go: into `alert`?
4. **The world field is too narrow.** The example of 13.1 has 47 characters,
   the field 49 columns. With step 100 and moment 100 it does not fit.
   Reading: then the step is left out. The record field has the same limit at
   10 million records, and `start N` at 100,000 starts; these are cut and marked.
5. **A backslash in the escape rule.** 13.1 escapes only bytes that are not
   printable. Then the four characters `\x1b`, typed by an agent, look the same
   as the one byte 0x1b, and two different requests look the same on a card.
   Reading: a backslash shows as `\x5c`.
6. **A text that does not fit its field.** 13.1 does not say. Reading: the
   last column of a field stays empty; a longer text is cut and the last cell
   it may use holds `>`; an escape is never cut in two. A text that fills its
   field and ends in `>` looks like a cut one. The other way round cannot happen.
7. **Two warnings, one field.** STRIP has `older` and `alert`; 13.1 has one
   field for "warning". Reading: if both are set they take turns, two seconds
   each. A test that waits for one of them may have to wait 2 s.
8. **Two start counts.** `View::new` gets `starts` from the kernel, and STRIP
   brings `starts` from the door. Reading: the kernel's shows until the first
   STRIP, then the door's.
9. **The bottom row.** 13.1 says "the keys that work here", and message SAID
   is "for the bottom row". This slice also puts its clock there, because T00
   needs a sign of life. Where does the clock go when SAID is built?
10. **Unknown values in STRIP.** More than two worlds, or an `older` above 2:
    the whole message is dropped and counted, like one with a missing field.
11. **The name of the library.** 14.2 says "each `mod` is one library" and
    names `view`; 14.1 lists "`view`, keyboard table, font" for `floor/screen`.
    Reading: one crate `screen` with the modules `view`, `keys` and `font`.
    `view` holds exactly the interface of 14.2.
12. **`StartInfo.fb`.** The contract does not say whether it is the address in
    the program. The kernel notes say it is 0x5000_0000. The screen draws at
    the address of 5.2 and stops if `fb` names another one.
13. **The exact colours.** 13.1 says white on blue and white on red. The
    values of 2.1 are my choice.
14. Foundation question 9 still stands: 14.4 gives `spleen-font` to the
    screen, but the screen takes `bench/font8x16.bin`.

## 5. What is not done, and what was not tested

- Not built: the four views, the cards, the typing of keys, the messages PAGE, CARD, GOOK, SAID and PLACE (they are dropped and counted), and every message from the screen to the door. `View::key` takes `random` and `View::new` takes the machine key; neither is used or kept yet. The crate `seal` is a dependency and is not used.
- A message for the door that finds no room is lost, with a line on COM1. With a door it must wait for `room`.
- Tried only in QEMU 8.2.2 without hardware help, on this machine. Never on a real PC.
- Colour format 0, lines longer than the screen is wide, and a bigger screen were tried in the host tests and in `barehost`, not in QEMU. QEMU always gave 1024 x 768, format 1.
- `barehost` answers kernel calls as the kernel notes promise. It shows nothing about the real kernel.
- The T00 runs used the kernel and the harness as they were between 18:06 and 18:28 UTC. Both were still being changed.
- The stand-in port has no tests of its own. `barehost` and T00 check its lines.
- I did not time the first picture on slow hardware. It is about 790,000 points; in QEMU it was there before the first screenshot.

## 6. Things outside my files

- `Cargo.lock`: cargo added the package `shot`.
- `tools/shot/barehost/` is more than my task named: a Python file and a C file next to the crate `shot`. It imports `bench/harness/screen.py` to read pictures and changes nothing there. If the lead does not want it in the repository, the folder can go; nothing else needs it.
- I created `out/shots/screen-builder-T00-*.png`, `out/shots/barehost-*.png` and `out/shots/view-*.png`. I removed the run folders of my T00 runs from `out/runs/`.
- `/dev/null` was still a plain file on this machine. I emptied it before cargo runs in a fresh folder, as the foundation notes say.
- I started QEMU thirteen times, one at a time, through the harness's `Machine`. It stopped each by its process id. I stopped no other process.
