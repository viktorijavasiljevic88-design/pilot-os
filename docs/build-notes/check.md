# check.py, the second opinion about the disk

`tools/check.py` reads a disk of Pilot OS and says what is on it and what is wrong with it. It was written only from [first-version.md](../first-version.md), section 9 first of all. Its writer has not seen the code that writes the disk, and no other build note. So if the two do not agree, one side has read the text wrongly, or the text is not clear. Do not settle that by copying from the other side: look at the text, and make it clearer if it was not.

## How to use it

```
python3 tools/check.py DISK                      record, every sum of every kept moment, list of moments
python3 tools/check.py DISK --code CODE          is this point still in the record? yes or no
python3 tools/check.py DISK --left               what left or may have left, with exact bytes
python3 tools/check.py DISK --mem WORLD MOMENT   SHA-256 over the pages 1 to the last
```

It is one file for Python 3.8 or newer and needs nothing else. DISK is an image file or a block device; it is never written. What it finds begins with one of three words:

- `wrong`: the text is clear, and the disk is not as it says.
- `strange`: the text leaves it open, but version 1 should not do it.
- `note`: good to know, and all right.

Exit code 0: nothing is wrong. 1: something is wrong with the disk, or the answer is no; so `--code` can say yes and still end with 1. 2: the disk cannot be read, it is no disk of Pilot OS, or the command line is wrong. A disk of a newer version gives 1.

The PC stops reading at the first damaged record block. `check.py` goes on behind it, so that it can name every damaged block. After that it judges less: a rule that needs the lost records is not used, and a damaged block that only older moments use is `strange`, because the lost part may hold the THIN that gave it free.

No number on the disk is trusted, no text of it reaches the terminal raw, and memory has limits. An image of 8 GB with 4,000 moments and 1.6 GB of real data takes about 15 seconds and 60 MB. The worst disks that were tried took less than 200 MB.

## Where the text left room, and how it was read

The writer found these places in the text and chose a reading for each. The code that writes the disk had chosen the same one everywhere. Since then the contract says it in words (9.1, 9.2, 9.5, 9.6, 10.5), and `kept` is settled: the first 60,000 bytes. `check.py` still calls most of these `strange` and not `wrong`, so a test asks for the last line `all is right` and not only for exit code 0.

| Section | Open question | check.py |
|---|---|---|
| 9.1 | What does `SuperBlock.blocks` count? | The blocks of partition 2, as on the real disks. Else strange |
| 9.1 | A group without a first or last block, or with more than 1,024 | Wrong, and its records are not used |
| 9.1 | Must a reader look at fields called zero, unknown flags, bytes behind `used`? | Strange if they are not zero |
| 9.1 | Block 0 with a sum; a page or a node that is all zero but has a block | The first two are strange, the node is accepted |
| 9.2 | Does THIN list the moments that go or those that stay? | Those that go, as on the real disks |
| 9.2 | What is `parent`? | The state before the save. Another older moment is strange |
| 9.2 | `pages_written` of moment 0, which is its own parent | By the letter 0; the real disks count the pages that are not zero. Both are accepted |
| 9.2 | How long is `regs`? Is `machine` in FORMAT the one in the superblock? | 672 bytes, as in section 8; yes. Else strange |
| 9.2 | May a number be left out? "Counted" does not say it | No. A gap in moments, steps, reads or sends is wrong |
| 9.2 | Where does the moment of `kept_as` stand? | Right before the BACK. Only section 11 says so |
| 9.2 | What does `kept` hold if an answer has more than 60,000 bytes? | The beginning or nothing. The sum is checked only if all of it is there |
| 9.2, 10.7 | `times` of BROKE | Counted from the text. Another number is strange, above 3 is wrong |
| 9.3 | Must MOMENT be the first record of its group? | Strange if not, after the first start |
| 9.5 | Block `e` itself is whole and has flag 1, but does not follow | By the letter a cut end. No power cut leaves that: strange |
| 9.6 | Whose share do SENDING, ANSWER, SHOWN and the agent's DECIDE use? | That of the send's world. Else strange. BROKE and BACK by 3 are not in the floor's list, so they count for the world |
| 9.6 | May one block stand at two places of a tree? | Strange. At the same place of other trees it is right, also between worlds |
| 9.6 | How is a share rounded? | One block more is accepted |
| 4, 10.5 | Must everything between BOOT and GO be on disk before GO? | A moment of a step or of the timer there is wrong. A world without its BACK or an open request without its ANSWER at GO is strange |
| 10.2 | Does a read that the owner has released become READ or SENDING? | SENDING is accepted, a READ at such a place is strange |

## What it cannot see

- **A record that was cut off cleanly, an older copy of the whole disk, or one on which someone has made all sums new.** All sums are right then, and the whole check says so. Only `--code` with a code that was written down shows it (T09, c and d).
- **Damage in the last group.** It looks like a power cut (9.5), so it is only a note.
- **What the text says about programs, not about the disk:** most of what the door decides (10.2), the totals and the label, that a refusal is recorded once per step, no new reads and sends at 90% of a share, and which moments `keep` drops. `--left` knows the record, not the network: T17 compares it with the servers' logs.
- Partition 1, the clock, the contents of page 0, of the registers and of a sealed key.

## Tests

`python3 tools/check_test.py` runs 108 tests in about 5 seconds. They build small disks with a writer of their own, with every kind of record from 1 to 19, and damage them. Each test says which findings must come, and that no others come. Random lives of two worlds, with all that the text allows, must give no finding at all. To test the tests, a script changed `check.py` in one place at a time: 1,637 changes, and 74 of them were not noticed. Each of the 74 was looked at: they touch only speed, memory, the look of a line or the limits of the tool, or they change nothing.

On real disks (one fresh, five after one to five power cuts) nothing is wrong or strange. A script compared 4,287 facts from the side of the agent and the owner with `check.py`, among them `--mem` against the memory of the running PC. All agree. On copies of two of these disks 200 flipped bits in pages and nodes and 82 in record blocks were each named rightly.

Not tested:

- The real disks have one world, no place, and only groups of one block. The kinds 8 to 14, 17 and 19, a second world and longer groups come only from the writer in the tests, made by the same hand as the checker. When programs write them, compare again.
- Python 3.8 to 3.10: only the syntax was checked. 3.11, 3.12 and 3.13 ran.
- Real read errors (they were only simulated), a real disk with sectors of 4,096 bytes, systems other than Linux. A block device was tried as a loop device.
