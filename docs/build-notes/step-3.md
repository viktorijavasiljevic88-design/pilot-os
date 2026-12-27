# Build notes: step 3

The real door, the sender and the network: the third of the five steps in which
the parts are joined (contract, 15.1). Written against `docs/first-version.md`.

## 0. Read this first

1. **The door has its rules.** It takes the requests of programs and of the agent,
   decides about each one by section 10.2, writes the record, and remembers everything
   from the record after a start.
2. **The whole way is there.** In the emulated PC a program asks for something, the door holds
   it, the owner reads every byte of it on the screen and types four digits, a sender makes one
   encrypted connection, and the server has the request once. All acceptance tests of this step pass
   (T06, T12 to T18, and the network parts of T07, T08 and T24), and each of their 32 broken builds is caught.
3. The rules are tested **on the host**: the real door and the real history on a
   disk in memory. The worlds, the senders, the servers, the agents and the owner are
   played by the test.
4. **The sender** makes a real TLS 1.3 connection and is tested on the host too, against
   the test servers of the bench.
5. Each of the 20 protections of the door and the 5 of the sender has a broken build, and each
   is noticed by its test. `python3 floor/broken.py` shows it in four minutes.
6. The door has 3,185 own lines now. The contract gave it 1,800. It got 1,450 of the
   other parts, and the sum of 12,000 stays (contract, 14.1).

| Piece | What | State |
|---|---|---|
| A | the words of an answer are written by the port, not by the door | done |
| B | the rules, the places, the way of a request, the tools `send`, `sent`, `withdraw`, `wait` | done, on the host |
| C | the sender: one encrypted exchange | done |
| D | the network program | done |
| E | the screen: cards, keys, the views Waiting, Places and Record | done |
| F | T06, T12 to T18, and the network parts of T07, T08 and T24 in QEMU | done |

## 1. Where everything is

| File in `floor/door/src` | What |
|---|---|
| `places.rs` | the body of a RULE record; what is a read; how a request is built from checked parts (10.1, 10.3); forms |
| `doorcore.rs` | the wires; the worlds, their steps and put-backs |
| `doorcore/learn.rs` | what the door knows from each record |
| `doorcore/sends.rs` | the facts for `checks::may_send`: what waits, what is unclear, what a world has seen (10.6), totals, the label |
| `doorcore/ways.rs` | the way of a request to a sender and of its answer back; who waits for word |
| `doorcore/owner.rs` | what the owner does, and the lines of the views |
| `doorcore/tell.rs` | the facts for the agent |
| `main.rs` | the thin half: it waits, receives and sends |

The words are in `floor/port/src/words.rs` and `sends.rs`. The HTTP answers that the
door gives itself (403 Held, 409 Looks like and so on) are written by the world kernel,
`world/worldsys/src/http.rs`. Neither is trusted.

## 2. Three ideas that keep it small

**It learns in one way only.** A record that the door writes is learned at once, by the same
code that reads the whole record at a start. So nothing is known that would be
forgotten, and `tests/record.rs` compares: after each step a second door that only reads the
record must know the same.

**Record first, in one place.** Until history says that a record is on the disk, it has a number
that no real one has. `is_written` is the only question: a send leaves, a program hears the end of its
answer, an agent hears of a send, only if the record that allows it is written. If it found
no room, the number becomes 0 and the request ends as never left.

**One flush for many.** All records that one message brings go into one LOG. When three
requests leave together, their records go to the disk together.

## 3. How a reply is made

`doorcore/tell.rs` collects the facts and `To::reply()` packs them: `say`, the
numbers, the texts. A `say` below 11 is a result, from 11 on it is an error.
`crates/abi/src/kinds.rs` has the numbers (`say`), and
`crates/abi/tests/contract.rs` compares them with the table of the contract.
`floor/port/tests/words.rs` checks that every number has words, and that 20,000
random replies keep the form of 12.2: one first line, one last line, at most
8,000 bytes, four lines for an error.

An unknown `say`, or facts that are missing, never stop the port. A missing
number counts as 0, a missing text as empty. The port is not trusted: a wrong word can
mislead an agent, but it lets nothing out, and the owner never reads it.

## 4. How it is tested

`floor/door/tests/pc/mod.rs` is the bench: a PC without hardware. What can happen at the same
time is taken in a random order, and most tests run in 13 orders. At the end of a test
`tools/check.py` reads the disk. It is written from the contract alone.

| File in `floor/door/tests` | What |
|---|---|
| `sends.rs` | T12, T13, T14 and T16 in small, step by step as section 16 says them. T08: the power fails at each write in turn. Two random tests, below |
| `limits.rs` | what is too much, too late or too long; senders, port and worlds that break; F12 at every moment; a full record; nonsense from everybody |
| `places.rs` | requests, headers, forms, rules |
| `doorcore.rs` | steps, breaks, put-backs, stop and go |
| `record.rs` | after a start the door knows what it knew |

- **A random agent** (`t13_an_agent_that_does_its_work_again_and_again`). It has 12 commands with
  up to four requests, some of them equal. It goes back, the world breaks, the power fails, a sender breaks, the
  owner says yes or no. At the end every request must have arrived as often as it stands in the list.
- **A random day** (`t17_a_random_day`). Two agents and an owner do what they like, with
  power cuts. Then the test reads the record alone, looks at each decision once more with rules
  of its own, and compares the lists of the servers, of `check.py --left` and of the Record view.

`SEEDS=1-1000 cargo test --release -p door --test sends` plays more of them.

| What was run on the final code | Result |
|---|---|
| all tests of the door (31, 19, 8, 3 and 18) and of the port (15) | pass |
| random agents, seeds 1501 to 3000 | pass, 139 s |
| random days, seeds 601 to 1300 | pass, 273 s |
| `python3 floor/broken.py door` | 20 of 20 noticed |
| the 12 tests in the emulated PC that exist so far (T00, T01, T07 to T10, T24, W00 to W04), with this door | pass. W01 now also looks that nothing can leave an image without places |
| the 10 broken builds of T01, T07, T08 and T09 | all caught |
| the tests of the world kernel (`world/`), which now writes the answers from `OWN` | pass |

Two tests were too tight and are repaired. T07 asked for 100 answers of the door in 2 s, but `status`
has a line for each place now and is four times as long: the flood asks for short answers. And one test of the
world kernel took the time a moment too late, so that 150 ms could look like 149.

## 5. What the tests and the second reading found

These were real faults or gaps, each one repaired:

1. **Going back forgot too little.** The agent looks at a send with `sent`, and goes back to
   before that look. Rule 7 then let the request pass, because the look was in the record. Now a look counts
   only as long as the world remembers it.
2. **A number was given twice.** The power fails while a command runs, and the command has asked for something.
   The record knew the number of the step only from that request, and the next command got the same one. Now
   the door writes the missing step at the first word of the world.
3. **The agent could not know whether its last command was done** when the power failed right after its end.
   The news after a start now names the last step that is done.
4. **The door and history could wait for each other**, each for room on the wire. The door now takes the messages of
   history always.
5. **Old words of a world.** What a world had said before it was put back could be read after it. The door now
   reads nothing from a world while history puts it back.
6. **Old answers for a new port.** A port that was started again counted its questions from 1, and an answer
   for the old port could fit. Now it counts from the time since the start.
7. **Only the last place would have reached the screen.** Found by reading, in the thin half of the door, which the
   host tests do not run. `main.rs` kept only the newest waiting message of each kind for the screen. That
   is right for the strip and the page, and wrong for the list of places.
8. **A hidden key made the answer shorter.** Found by T12, at the first program that read such an answer. A server says how long its
   answer is. When `[key hidden]` stood in place of a longer key, `wget` waited for the missing bytes and called the
   answer cut off. Now what stands there is exactly as long as the key was.

## 6. What changed in the contract

- 8.7, 10.5, 11: the door says what became of a request (`0205 OWN`), and the world kernel writes the HTTP answer.
- 9.2: SHOWN with step 0; `tool` 0 of a step whose end nobody knows. 9.6: what happens if the floor's part has no room.
- 10.2: rule 7 and a look that the world has forgotten; four refusals of the door itself (a request that cannot be built,
  too many in line, no key yet, the agent's `send` for something that only reads).
- 10.5: a send that still stands in line never leaves when nobody waits for it any more.
- 10.7, 10.8: the news names the last step that is done, and every send that the world does not know any more.
- 11: the facts of STATUS, BACK, NEWS and RESULT; SEND, SENDS, REFUSED, NO_SEND; an exchange in which nothing
  moves ends after 180 s, not 120, because the sender itself gives up after 120 (13.3).
- 12: the text for the agent at `initialize`; the four tools in detail. 13.1: the lines of the views. 14.1: the lines of code.
- 11, with the screen: PLACE comes once for each place that needs a key, with all that the key is bound to; a SHOW
  with the number of a send is answered with its card, as long as it waits; the lists of both worlds are one list.
- 13.1, with the screen: which key does what, the two questions, the rows of a card and how the request stands on them.

## 7. The sender

| File | What |
|---|---|
| `floor/sender/src/sendcore.rs` | a job and its key; who the server must be; the exchange, as bytes that come and go |
| `floor/sender/src/sendcore/scrub.rs` | hides the key in what comes back |
| `floor/sender/src/sendcore/length.rs` | how long an answer is, as it says itself |
| `floor/sender/src/main.rs` | the thin half: the wires to the door and to net, and how long it waits |
| `bench/servers.py` | the servers `bank` and `evil`. What they do with a request stands behind the `?` of its path |

`Safe::connect` and `Safe::exchange` are two steps on purpose. As long as the first one has not come back
with an `Ok`, the request does not exist for TLS, so an error of it always means "never left".
From the second one on every error means "it may have left".

The words in which it says what went wrong are its own: a server must not be able to write to
the agent through the reason of a failure.

**When is an answer complete?** At first only the clean end of TLS counted (`close_notify`), and the
sender read no HTTP at all. Then a whole answer from a server that leaves this end out looked like a cut one,
and the owner was asked whether the send may have been done twice. The other way round, half an answer with a
clean end looked complete. So now the sender follows how long an answer is by its own words: `content-length` or
chunks. Where these are missing or doubtful, only the clean end counts, as before. This costs 117 lines
and nothing else of HTTP is read. The limit of the sender went from 750 to 800 lines, that of the kernel from 3,250 to 3,200.

| What was run | Result |
|---|---|
| `tests/exchange.rs`: a server in memory, with the same TLS library. However the bytes are cut; the line dies at every byte; wrong key, wrong name, wrong date; whole, short and doubtful answers with a clean end, a cut and silence; a job that is opened for another place | 8 tests pass |
| `tests/length.rs`: whole answers in pieces of every size are whole at their last byte; 20 doubtful ones never are; 20,000 random ones: how they are cut changes nothing | 3 tests pass |
| `tests/scrub.rs`: each form of a key, cut at each byte; what only looks like a key stays | 4 tests pass |
| `tests/servers.rs`: real connections to `bench/servers.py`, with the TLS of OpenSSL. Nothing reaches a wrong server, one that knows only TLS 1.2, or one without TLS | 4 tests pass |
| `python3 floor/broken.py sender` | 5 of 5 noticed |
| by hand: three real servers of the web, one plain read each | three right answers. One server closed without `close_notify`, so its answer counted as cut. This was before `length.rs` |
| by hand: the same with the list of authorities that is built in | refused, and rightly: in our build environment a gateway stands in between and signs for all servers. So the built-in list has not been seen to accept a real server yet |
| by hand, without a connection: the certificates of two real servers (`aws.amazon.com` and `letsencrypt.org`), as the tests of the library `rustls-platform-verifier` 0.6.2 bring them, against the built-in list | accepted on a day when they were valid. Refused: another name, a later day, the chain of the other server, one changed bit |

The three real servers were seen through that gateway. Whether they themselves leave out
`close_notify`, we do not know.

## 8. The network program

| File | What |
|---|---|
| `floor/net/src/stack.rs` | the connections of the four senders: address of this PC, name of the server, connect, bytes both ways, goodbye. No kernel call |
| `floor/net/src/card.rs` | the driver of the virtio network card |
| `floor/net/src/main.rs` | the thin half: the wires to the senders, the card, how long it sleeps |
| `floor/net/tests/stack.rs` | the played network: a router that gives addresses and knows names, and servers that echo, give, cut, or say nothing |

TCP/IP comes from the library smoltcp. The driver is our own: the library that the plan
named would have needed two adapters of ours, and the kernel tests already had a small
driver for this card that worked. So one library less.

A sender that is wiped, and a new OPEN on the same wire, meet in one place: the kernel raises
`fresh` for the wire, and the OPEN lies in it. net must not take the `fresh` for news about
the new connection. So when it reads an OPEN it asks the kernel for that `fresh` once and forgets it.

| What was run | Result |
|---|---|
| `tests/stack.rs`: echo, a megabyte, names, every reason why there is no connection, a line that is cut, a sender that does not read, a sender that is wiped at 40 different moments, goodbye with bytes still on the way, messages about an older connection; four senders at once on a line that loses, doubles and swaps packets | 9 tests pass; 300 random networks |
| by hand: 12 things taken out of `stack.rs`, one at a time | 11 noticed. The 12th changes nothing: the library already does the same |
| by hand, in the emulated PC: files of the npm registry from `bench/mirror.py`, over TLS | the right bytes; 0.15 to 0.2 s for a file of up to 190 KB; 20 at once give 20 right files |
| by hand, in the emulated PC: a server with a home-made certificate, and one with another key than the place wants | `never left`, and the server has got no request |
| by hand, in the emulated PC: a card that stops working in the middle, 4 times | net and the card are set up anew after 5 s at most. The answer that was under way ends as cut off, and the next request works |

One thing about the library: as a server that closes first it can stop for good if its last packet is lost and three
equal answers come. We found it in the played servers of the test. In net the time for the
goodbye (3 s, then cut) takes care of it.

## 9. The owner's screen

| File in `floor/screen/src` | What |
|---|---|
| `view.rs` | the four views, what lies over a list, what each key does. No kernel call |
| `body.rs` | the list on the screen, and the texts when there is none |
| `card.rs` | a send with all its bytes, and the digits that let it go |
| `places.rs` | the typing of a key. It is sealed for its server at Enter, and wiped |
| `keys.rs`, `text.rs` | the keyboard; text into cells and rows |
| `strip.rs`, `font.rs` | rows 0 and 1; the points |

`bench/harness/owner.py` is the owner for the tests in the emulated PC. It presses keys and reads the
picture, as a person does, and nothing else.

**The digits stand behind the last byte.** A card shows 33 rows of the request at a time. The four digits are on the
screen only while its last row is, so nobody can let go what was never there. They are new for each card and after
each wrong digit.

**The rows stand for exactly one request.** Nothing is left out and nothing looks like something else: a line
break in the body, a space at the end, a backslash, a row that goes on. So a test can put the bytes together again from
the picture alone and compare them with what the server got.

**Nothing comes over the list by itself.** What waits shows in the strip as a number. The owner opens it. So no
agent can put a card under the fingers of an owner who is typing something else.

| What was run | Result |
|---|---|
| `cargo test -p screen`: lists, cards, typing, keys, strip, escapes, painting | 84 tests pass |
| `tests/random.rs`: messages and keys in any order, also cut and wrong messages | 241 random sequences, no panic. An earlier version stopped here: a card that came again with fewer rows |
| by hand, in the emulated PC: three keys typed, a payment held, read, let go | the bank got nothing before the digits, and then once the bytes of the card, with the key in place of `[key]` |
| by hand: a request of 14 KB on 92 pages | what was read from the pictures is what the server got |
| by hand: a wrong digit, `N`, `C`, `B` | new digits and nothing left; dropped; the next payment needs no yes any more; world 1 is back at that step |
| by hand: F12 in front of a card, then the digits | nothing leaves; after G it does |

A person needs the patience for 92 pages. That is meant so: who does not want to read it says no.

## 10. The acceptance tests in the emulated PC

`bench/tests/_outside.py` is what they share: a fresh PC, an owner who types new keys, and the servers `bank` and
`evil` on this computer. One test at a time can have the servers, because their ports are fixed.

| Test | What it looks at besides the screen and the agents |
|---|---|
| T06 | all memory of the network program and its wires, and every packet: no text, no answer, no key. As a counter-check it must find the name of the server there |
| T07 | the counters of both worlds in the memory of the PC; the last byte at the server; the number of packets |
| T08 | the same counters; the server has nothing for 60 s |
| T12 | the bytes of the card, put together from the pictures, against the bytes at the server |
| T13, T14, T16 | how many requests the servers have |
| T15 | the whole memory of the PC (1 GB), the disk, every packet and COM1: neither key, as typed, in hex or in base64 at any of its three places |
| T17 | after 200 random things: `check.py --left` against what the servers got, byte for byte; every line of the Record view against the record; every connection |
| T18 | the official MCP client. In the middle the port program is broken from outside with QEMU's debugger (`bench/harness/debugger.py`): the kernel starts it again |
| T24 | which record block belongs to whom |

What they found:

1. The screen showed the number of the new page while the lines of the old one still stood there, for some
   milliseconds. Now no line is chosen and no number is shown until its page is there.
2. `check.py --left` said "may have left" for a read whose answer had come, but whose program had closed the
   connection a moment before the end. That was so for most reads of a random day. If at least one byte of an answer came, it has left.

| What was run | Result |
|---|---|
| T17 with three seeds | 98 to 125 requests a day; between 80 and 85 of 100 "left", the others "may have left"; at most one of these did not arrive |

## 11. Open

- A place counts as read as soon as a request to it has been given to a sender, also if it then never
  left. That is on the safe side, but the owner may read "has read news" although the server was not there.
- One record of a send takes about 400 bytes in the memory of the door, which has 32 MB. With a record
  much larger than 64 MB this could get too much. Nothing checks it yet.
- The rules cannot be changed while the PC runs. That is meant so in version 1.
