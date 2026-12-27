# Pilot OS: working with any AI

*Pilot OS is a working name. This is a plan, written on 24 December 2026 while version 1 was being built. Nothing in it is built. Facts: [research.md](../research.md) and [research-2.md](../research-2.md). Version 1: [first-version.md](../first-version.md). The stages and the build workflows N0a to N18: [road.md](road.md).*

**What this file decides**

- What "works with any AI" may mean, and the tested list behind it (section 1).
- The exact rules for a *model place*: a place of the door that carries the calls of an agent program to its model service, with the key added below root (section 2). This is the build file for workflow N3 of road.md.
- What comes after it: `https` names, signed requests, sign-ins (section 3); keys (section 4); MCP in both styles (section 5); agent programs driven through ACP (section 6); local models (section 7); screens (section 8); the plug-in points for other products (section 9).
- The test table with exact commands (section 10). It is the one place where the agent tests A1 to A5 and the service tests P1 to P5 are defined; road.md and linux-programs.md point here.
- What version 1's files must say so that none of this is blocked. The requests are in [changes-to-v1.md](changes-to-v1.md); section 12 names them.

**What it leaves open**

- Real model services. Nobody has sent one request to a real service through any door of ours. Every result here comes from ordinary Linux with a test model server.
- Every number marked "estimate", most of all the trusted lines. Workflow N0b of road.md counts what version 1 leaves free.
- The owner's decisions. They are in [decisions-for-the-owner.md](decisions-for-the-owner.md); section 13 names them. And the terms of the makers of agent programs, which a lawyer must read.

The numbers of new records, messages and tools are fixed for all plan files in one list: [road.md](road.md), section 8. Names in this file: DP1 to DP13 are design points of section 2.3, MD01 to MD18 the tests of the model door, VB1 to VB7 the steps of version B.

**How to read it.** `(research-2, any AI, finding 5)` points into research-2.md. "Checker" is the second agent that tried to refute each finding; its corrected text is used. "Tested today" means a short test run on 24 December 2026 on the build machine, on ordinary Linux, with the research's test model server and no real key; the scripts are in section 1.4. "The checker of this plan" is the agent that attacked this file on the same day. "Opened" means a source read on that day. An estimate is our own guess, and no estimate is quoted in public ([claims.md](claims.md)).

| Word | Meaning |
|---|---|
| model service | a company's computers that run an AI model and answer requests for it (the research says "provider") |
| agent program | a program that lets a model work by itself: it sends the task to the model and runs the commands the model asks for. Claude Code and Codex are agent programs |
| model call | one HTTP request from a program in a world to a model service |
| model place | a place of the door (first-version, 10.1) that is marked for model calls |
| format | the shape of the requests and answers of one model API |
| placeholder | a worthless text that a program holds where a key would be |
| test model server | a small program that answers like a model service with fixed text. No AI is in it |

## 1. The honest promise

### 1.1 What cannot be promised

"Works with any AI in any way" cannot be tested, so it cannot be promised (research-2, any AI, summary). Four things stand in the way. They do not depend on us.

1. **The makers do not support "any agent with any model".** Anthropic "doesn't support routing Claude Code to non-Claude models through any gateway". Codex 0.180.0 speaks one format only and refuses the older one with "`wire_api = "chat"` is no longer supported". Anthropic's own OpenAI-style layer says "The Responses API (POST /v1/responses) is not supported". Gemini CLI speaks only Gemini's format, and no local model server documents that format. Crossing agents and models needs a translator program, and the makers warn that features are lost on the way (research-2, any AI, checker's added facts).
2. **Four formats, not one.** Four agent programs needed four different formats to finish one turn through the same gateway (finding 1).
3. **Some programs cannot pass any door.** Programs that accept one fixed certificate only, programs that must show their own certificate, QUIC (a newer transport over UDP), some gRPC and WebSocket traffic, and sign-ins in a browser (finding 9).
4. **The standards move.** MCP, the standard for tools, changed in a breaking way on 28 July 2026. The next revision is planned for 30 March 2027 (finding 3).

### 1.2 What it means here

Four sentences. Each has a test, and none may be said in public before its test has passed on Pilot OS (section 11).

| The sentence | Its test |
|---|---|
| **A model service with one plain key.** A service that takes one key in one header, over TLS 1.3 and HTTP/1.1, with a public web certificate, is added with one rule. In stage 2 the owner adds the rule with the image tool while Pilot OS is stopped, and the world is kept (DP13). Trusted code does not change. This holds only if the agent program already speaks a format that the service offers. The public sentence ends with the list of services that were tested | MD12 (section 2.6); P1 to P3 and P5 (section 10) |
| **Four formats pass unchanged.** Anthropic Messages, OpenAI Responses, OpenAI Chat Completions and Gemini. The door never reads or rewrites a body | MD01; A1 to A4 |
| **The agent programs on the list run unchanged.** They are programs for 64-bit Linux, started with their own sandbox off and with the options we name | A1 to A5 |
| **Two plugs.** MCP for tools, in the old and the new style, with the list of clients that were tested. ACP, a way for one program to drive an agent program; tested with one agent so far, goose 1.64.0 | R8 of road.md; A5 |

Two more are true and small: a model can run on the CPU inside a world (section 7), and a new language or tool counts when its programs pass a test here. Anthropic's language Rattle supports only 64-bit Linux, so "what comes next" will arrive as a Linux program first (finding 14).

### 1.3 The tested list on 24 December 2026

| What | Versions | Result | Where |
|---|---|---|---|
| Five agent programs, one turn with a file written, through a gateway that swaps a placeholder for the key | Claude Code 2.1.358, Codex CLI 0.180.0, Gemini CLI 0.74.1, opencode 1.19.6, goose 1.64.0 | passed, each with the options of section 10 | ordinary Linux, test model server (research-2, any AI, findings 1 and 2 with their checks; run again today) |
| Four formats, bodies unchanged | the same programs | same checksum on both sides of the gateway | the same |
| WebSocket | Codex CLI 0.180.0 | passed through: works. Answer 426: falls back at once. Answer 404 or 405: 7 tries, 6.6 to 7.0 s lost. Answer 400: the run fails | the same (finding 5) |
| A local model server, no key, no internet | llama.cpp server b13689 with a tiny model of random numbers; Claude Code, Codex, opencode, goose | the formats fit. No task was done: the answers are nonsense | the same (checker's added facts) |
| ACP | goose 1.64.0 | `initialize`, `session/new`, `session/prompt`, one permission request with four choices | the same (finding 4; run again today) |
| Real model services | none | not run: no keys, and the hosts cannot be reached from the build machine | |
| Anything on Pilot OS | none | not run: nothing is built | |

### 1.4 What was tested today, for this plan

All on ordinary Linux, with the test model server, one run each unless said. Another workflow used the same ports while the fifth test ran; its requests were taken out by program name and session number.

| No | Question | Result |
|---|---|---|
| E1 | Do the five agents still pass with the options of section 10? | Yes. All five wrote `hello.txt` with `OK`. Requests in bytes: Claude Code 49,980 then 50,438; Codex 37,535 then 37,920; Gemini CLI 3,563 twice, then 47,715 and 48,279; opencode 2,493, 30,860, 31,196; goose 2,001, 17,130, 17,406 |
| E2 | Which Linux calls do they make in that turn? | 118 different calls together, counting the programs they start (Claude Code 71, Codex 97, Gemini CLI 71, opencode 78, goose 80; linux-programs.md counts the two main programs alone and finds 70 and 82). 23 of them are in no list of first-version, 8.4. With every call outside those lists answering "not supported", only Claude Code passed. With seven more calls allowed, all five passed: `epoll_wait fchmod flock ftruncate setpgid setsid utimensat`. "Passed" means the file was written. All seven are in rung B of [linux-programs.md](linux-programs.md), which compares more strictly and decides the list (153 calls today) |
| E3 | Does Gemini CLI refuse plain HTTP to an address that is not its own machine? | No. Version 0.74.1 sent its calls to `http://192.0.2.2:39312` and to `http://127.0.0.2:39312`. Its documentation says such an address "must use HTTPS unless pointing to `localhost` (or `127.0.0.1` / `[::1]`)". In the program file the check of this address only tests that it is a valid address |
| E4 | How much do two requests of one session share? | Little at the start, much at the end. Equal bytes at the start: 1% to 51%. Equal 4,096-byte blocks at the same position: 0 to 4 of 5 to 13. Start and end together cover 51% (Codex) to 99% (Gemini CLI, opencode); Claude Code 80%, goose 98% |
| E5 | What does an agent do when the door itself refuses a call? | With status 403 and a JSON body, all five showed the door's text and stopped within 7 s (2 to 6 requests). With status 429, Claude Code and opencode were still trying again after 50 s and did not show the text |
| E6 | How long is the head of a model request (all lines before the body)? | 163 to 1,475 bytes (Codex has the longest) |

Scripts and logs: the folder `plan-any-ai/lab/` in the scratch space of that session, not in this repository (`run.sh`, `stubrun.sh`, `bisect.sh`, `errs.sh`, `calls.py`, `lab2.py`, a changed copy of the checker's test server), and `../rs/may_call.rs`. The folder may be cleared. Workflow N0a of road.md copies the research test programs into the repository; these belong with them.

## 2. The model door, version A

### 2.1 The picture

Version A is the mechanism that was tested: a program is **told** where its model service is, through its own setting for a base address. It sends plain HTTP there. The request passes unchanged. The placeholder is taken out and the real key is put in, below root.

```
 agent program --plain HTTP--> world kernel --MCALL, MBODY--> door --MJOB, MPART--> sender --TLS--> model service
 (holds a placeholder)         (root owns it)                 |  ^                  (opens the sealed key,
                                                              v  |                   writes the key line)
                                                            history: the body, then the MODEL record, then the request leaves
```

Version 1 already has nearly all of it: places, the sealed key, the key line, the sender, the record. So version A is version 1's door with a new kind of place, and not a new door.

### 2.2 How the tested gateway maps onto first-version.md

| The tested gateway | Version 1 | Fits? | Settled in |
|---|---|---|---|
| A model service is a rule: host, where the key goes, which key | a place: a `RULE` record with `host`, `key_header`, `key_prefix` (10.1) and a `KEY` record (13.2) | yes | DP1 |
| Programs are told a base address | place `i` is `10.77.0.i`, port 80, with its name in `/etc/hosts` (8.7) | not for every program | DP1 |
| The request passes unchanged | the door writes the request itself and filters headers (10.3) | the body yes, up to 60,000 bytes. The headers of a GET no | DP2, DP3 |
| The placeholder is swapped for the key | the sender writes the key line (13.3). The door drops the header named in `key_header` (10.3) | nearly | DP3 |
| The answer streams (arrives in pieces while it is made) | `PART` and `END` (section 11). "Pieces of an answer go to the program as they come; only the end waits" for `ANSWER` (10.4), for reads and for sends | yes | DP4 |
| WebSocket passes or gets 426 | the door drops `upgrade` (10.3). The service then answers as it likes | no | DP5 |
| Every call is written down | `READ`, `ASK`, `SENDING`, `ANSWER`, kept for ever, up to 60,000 bytes each (9.2) | too large | DP6, DP8 |
| A spending limit | `day_limit` in cents, with amounts from forms (10.1, 10.2) | no amount is known | DP7 |
| Other hosts are refused | names that are not places do not resolve; other addresses are unreachable (8.7) | yes | DP12 |
| The key of one service never goes to another | the place is the address, and the sealed key is bound to place and host (13.2, T15) | yes, by construction | DP1 |
| Totals for all worlds; one label of what has been read, for all worlds | 10.7 | yes | DP6, DP7 |

### 2.3 The differences, each one settled

**DP1. The address of a place inside the world.**
- Problem: one shared address for several services attached the wrong key in the research test, because the gateway chose the key by path, and services share paths such as `/v1/models` (research-2, any AI, checker's added facts). Gemini CLI's documentation allows plain HTTP only to its own machine. Today's test E3 shows that version 0.74.1 does not enforce this, but a later version may.
- Decision: a place keeps its own address, as in version 1. Place `i` answers at `10.77.0.i`, port 80, and **also at `127.0.0.1`, port `7700 + i`**. The world kernel treats a connection to that port like one to `10.77.0.i`. Programs in a world cannot listen on ports 7701 to 7763. There is never one address for several places, and the floor never chooses a place or a key by path.
- Why the wrong key cannot be attached: the address fixes the place number. The key is sealed for that place number and that host, and the sender refuses a key that was moved (T15, `bad_keyhost`). A request in the wrong format to the wrong place gets an error from that service, and no key travels anywhere else.
- Cost: world kernel only. No trusted lines.
- Test: A3 and MD10.

**DP2. The size of a request.**
- Problem: version 1 takes 60,000 bytes for head and body together (8.7). The first request of an agent has 17,091 to 48,557 bytes (checker's added facts), and it grows with every turn, because each request holds the whole talk so far. In E1, Claude Code's second request already had 50,438 bytes. One file of 10 kB read by the agent goes past the limit.
- How large it can get: as large as the model can read. Measured: 48,557 bytes were about 11,200 tokens, so about 4.3 bytes per token. For a model that reads 1 million tokens that is about 4.3 MB (estimate). Pictures add more. Codex's own network proxy takes bodies up to 16 MiB (finding 9, check). What each service takes is checked in P1 to P3; the one limit of 32 MB in the Claude API reference in the build tools is for another interface, not for model calls.
- Decision: a place has a field `most`, the most bytes of one request. For a model place the value is 33,554,432 (32 MiB) when the rule names none; that number is our choice. A longer request is refused by the door (DP9). The body travels in pieces of up to 60,000 bytes: world to door, door to history, and after the record is safe, history to door to sender. The door never holds a whole body in memory, so its 32 MB heap is enough.
- Cost: the body is written to disk once and read once. It is summed twice, once block by block for the tree and once as a whole for `body_sum`: each pass costs about 3 to 5 ms per megabyte on the build machine with sums in software (speed.md, section 11: 12 to 18.5 millionths of a second per 4 KiB). A write with flush took 0.4 to 1.0 ms in the emulator (first-version, 17.1).
- Test: MD05.

**DP3. "The door writes the request itself" against "pass through unchanged".**
- What stays: the door still writes every request itself and takes only checked parts (10.3). The **body** is never read, parsed or changed. Claude Code's gateway guide asks for exactly this: "inspect without modifying" (finding 6, check). Prompt caching also needs it: after one changed byte the service reads everything that follows again at full price (reference of the Claude API, opened).
- Problem with the headers: for a GET, version 1 lets only five headers pass. goose's first call is `GET /v1/models` with `anthropic-version` (E1), and that header would be cut. For a POST, version 1 drops only one of the headers that can carry a credential: the one named in `key_header`. Claude Code sends its placeholder as `authorization: Bearer ...` while the key of the Anthropic API goes into `x-api-key` (E1; research-2, any AI, table, row P1). The service would get two credentials.
- Decision: at a model place, **every header of the world passes, for every method, except two lists**:
  - the fixed list, which the door owns: `host`, `connection`, `content-length`, `transfer-encoding`, `accept-encoding`, `range`, `expect`, `upgrade`, `te`, `trailer`, `keep-alive`, `proxy-*`;
  - the credential list, which is also fixed in the door and holds **at every model place, with a key or without**: `authorization`, `x-api-key`, `x-goog-api-key`, `api-key`, `cookie`, and the header in `key_header`. (`proxy-authorization` falls under `proxy-*`.) The new field `drop` of a place can only add names to it.
- Why also without a key: in version A a world's own credential must never pass. If it did, a real key that somebody typed inside a world would be sent on and would be written, in plain, into the `MODEL` record on a disk that is not encrypted. A model place without a key so sends no credential at all, which is enough for a model server in the owner's own network. Passing a world's own credential on starts with step VB2, where it is masked in the record.
- The door writes: `host`, `connection: close`, `accept-encoding: identity`, `content-length`, then the headers that passed in the world's order, then the key line. **`user-agent` passes,** and the door writes no `user-agent` line of its own at a model place. Version 1 writes `user-agent: pilot`; a model service may treat programs by this header.
- A key in the address: Gemini's API also takes the key as `?key=...` (table, row P3). The new field `key_query` lists up to 4 such names, and the door cuts each `NAME=...` out of the address. It compares the names after percent-decoding, so `%6bey=` is found too. The door never puts a key into an address.
- The limits of 10.3 stay: names of letters, digits and `-`; values of characters 0x20 to 0x7E. **Smaller for model calls: the whole head, as the door writes it, has at most 3,900 bytes.** More is refused with `too_big`. The measured heads have 163 to 1,475 bytes (E6). With this limit the `MODEL` record of a call always fits into one record block (DP8); with the limits of 10.3 a world could make every call cost six blocks of record for ever.
- A GET or HEAD with a body is refused, as in 10.3.
- What "exactly one credential" can mean today: the service gets exactly one credential **header from the door**. A hostile world can still try to put a second credential where no rule looks, for example into another part of the address. What a real service does with such a request is tested in P1 to P3.
- Headers that must arrive, as seen in E1 and in the makers' guides:

| Format | Program | Headers that the service needs or the program sends |
|---|---|---|
| Anthropic Messages | Claude Code | `anthropic-version`, `anthropic-beta` (the guide: "Forward anthropic-version and anthropic-beta unchanged"), `content-type`, `accept`, `user-agent`, `x-app`, `x-claude-code-session-id`, `anthropic-dangerous-direct-browser-access`, eight `x-stainless-*` |
| Anthropic Messages | goose | `anthropic-version`, `content-type`, `accept`, `agent-session-id` |
| OpenAI Responses | Codex | `content-type`, `accept: text/event-stream`, `user-agent`, `originator`, `session-id`, `thread-id`, `x-client-request-id`, five `x-codex-*`. OpenAI's own client library also sends `OpenAI-Organization` and `OpenAI-Project` (its source, opened) |
| OpenAI Chat Completions | opencode | `content-type`, `accept`, `user-agent`, `x-opencode-session-id`, `x-session-affinity`, `x-session-id` |
| Gemini | Gemini CLI | `content-type`, `accept`, `user-agent`, `x-goog-api-client`, `x-gemini-api-privileged-user-id`, `accept-language`, `sec-fetch-mode` |

- Cost: door about 80 lines (estimate).
- Test: MD01 and MD16. Broken builds `bad_call_edit`, `bad_cred_pass` and `bad_cred_keyless`.

**DP4. Answers that stream.**
- Problem: a model answers in small pieces over seconds or minutes. Claude Code's guide: "If your gateway buffers a response until it is complete, Claude Code stalls", and a gateway that removes its `ping` events can cause a timeout (finding 6, check).
- What version 1 already does: the pieces of an answer go to the program as they come, for reads and for sends; only the end waits for the `ANSWER` record (first-version, 10.4, last paragraph). So a POST streams in version 1, and the row "answers travel in pieces, so live output works" in first-version, 18.2, is right.
- Decision: the answer of a model call is passed on as in version 1. Two things are new. Its bytes are not kept: `ANSWER` holds the length, the sum, the result and the first line. And the door must not wait for a full line or a full event before it hands a `PART` on.
- **`Scrub` must not buffer.** The key filter sits in the sender, in front of the door, and must find a key that is cut across two pieces (first-version, 13.3). If it held back a fixed tail as long as the longest key form, every short event would wait for the next one, which is the buffering the guide warns of. Rule: `Scrub` holds back only bytes that still match the start of a key form. Bytes that cannot be part of a key leave at once.
- **The end still waits.** `END` reaches the world after `ANSWER` is on disk, as 10.4 says. "Record first" is not weakened.
- Why not keeping the bytes is safe here: version 1 keeps the answer of a send so that a repeated send can be answered from the record (rules 4 and 5 of 10.2). A model call is never answered from the record (DP6), so nothing depends on the kept answer.
- Cost: door about 20 lines (estimate; less than first thought, because streaming itself exists).
- Test: MD03. Broken build `bad_call_buffer`.

**DP5. The WebSocket upgrade.** A WebSocket is one long two-way connection in place of many requests.
- Decision for version A: **answer 426**, and never 400 or 404. The world kernel sends this answer itself, to a request at a model place whose `upgrade` header names `websocket`. Any other `upgrade` value is dropped and the request passes as HTTP/1.1, as in version 1: some programs offer HTTP/2 on plain HTTP with `upgrade: h2c` and go on in HTTP/1.1 when the server takes no notice (tried by the checker of this plan with curl 8.5.0, which then reports 200). A 426 for every `upgrade` would break them. The answer:

```
HTTP/1.1 426 Upgrade Required
content-type: application/json
content-length: 63
connection: close

{"error":{"message":"pilot: this place takes plain HTTP only"}}
```

- The ready-made settings (section 4.4) do not switch WebSocket on. For Codex it is off unless `supports_websockets = true` is set.
- The door still drops `upgrade`, as in version 1, in case a changed world kernel sends it on.
- Passing a WebSocket through is step VB7 (section 3). It keeps one of the four senders busy for up to 60 minutes, and every piece that leaves must be recorded first. It is built only if a test with a real service shows a gain worth that. The one number so far is the maker's own: up to about 40% faster for runs with 20 or more tool calls (finding 5).
- Cost: world kernel only.
- Test: MD06.

**DP6. What a model call counts as.**
- Problem: version 1 knows reads (GET, HEAD) and sends (everything else). A model call is neither. Like a send, it carries data out: the model service sees everything the agent sends it. Unlike a send, it does nothing in the outside world that could happen twice by accident. Rules 4 to 6 of 10.2 would answer a repeated call from the record, or hold it for the owner. Both break an agent.
- Decision: a third kind, the **model call**. Every request to a model place that fits an entry of the place's list `calls` is one (DP14). Any other request to a model place is refused.
  - It is checked by the new function `may_call` (2.4), and not by `may_send`.
  - It is never held. A model place is open or closed. An agent that waits for a yes on each of thousands of calls cannot work, and people approve 93% to 97% of such questions anyway (finding 13 and check).
  - Rules 4, 5 and 6 of 10.2 do not apply. Every call is a new call, also after the world went back. This is what test A6 of road.md (Q1) asks: "the record shows the old and the new model call as two sends".
  - It has its own record, `MODEL`. It uses neither `READ` nor `ASK`.
  - It adds the model place to the label, because a world has now read the model's answer. There is **one label for all worlds and all copies** (first-version, 10.7; speed.md, 2.10, rule 6): version 1 has one because the door cannot know whether one agent works in both worlds, and test T16 (b) proves it. A place with free sends stays free after model calls only if the model place is named in its `only_after`; otherwise every send there is held as "has read anthropic".
  - **A warning that belongs to that choice.** After a call to a cloud model a world may hold anything the service fetched from the web on its own computers (2.7), but the label only says `anthropic`. Naming a cloud model in `only_after` of another place so allows free sends there after anything that service may have fetched. Keep places that pay on hold.
  - The label works the other way too: `only_after` of the model place says after which reads the model may still be called. If any world on this PC has read a place outside this list, the call is refused. So the owner can say: "after my bank was read, no cloud model".
  - **After a put-back** an open model call fails for its program with "connection reset", as a read does. The world kernel never sends it again by itself, or it would leave twice without the program knowing. In a copy of a world it is the same (speed.md, 2.10, rule 1).
  - **In a trial copy** model calls are allowed under the same rules and counted in the same limits (speed.md, 2.10, rule 5).
- Careful default: version 1 fills a missing `only_after` with "only the place itself" (15.2). For a model place this stops the agent after its first read anywhere else. The image file and the screen must show this value in plain words, and "any" must be written out.
- Cost: `checks` about 60 lines, door about 70 (estimates).
- Test: MD08 and MD17. Broken build `bad_call_label`.

**DP7. Limits when no amount is known.**
- Problem: `day_limit` counts cents from the fields of a form. A model call has no amount. Its price depends on tokens, on the model and on what the service has cached, and the door reads no body.
- Decision: three limits per model place, for all worlds and copies together, over **the last 24 hours**, as the totals of first-version, 10.7. (A limit per calendar day would let an agent use the full limit at 23:59 and again at 00:01.) The door counts them itself. They never go down when a world goes back.
  - `day_calls`: the most calls.
  - `day_out`: the most bytes sent (heads and bodies).
  - `day_in`: the most bytes received. It is checked before a call starts. A running answer is never cut by it, because its tokens are paid for anyway.
- **A call counts from the moment `may_call` says go,** not from its record. The record of a call is written only after its body has arrived, so without this rule several calls that are checked at the same moment would all pass. This is the rule of 10.7 for payments ("from that decision on"). The check gets the open calls and their announced bytes as facts (`calls_open`, `bytes_open`).
- When a limit is reached, the door refuses further calls (DP9), the strip shows an alert, and the owner can raise the limit on the Places view. Refused calls are counted, not recorded, as in 10.2.
- **What these limits do not do: they do not bound money.** They bound what passes the door. They bound money only if the service keeps nothing, runs no tools and stores no files for this key (2.7): a service that keeps a talk on its side lets a request of a few hundred bytes make the model read the whole talk again. And the agent chooses the model, because the door reads no body, so the price per byte is not ours to know. The one money limit is the spending cap that the service itself enforces on the key. The Claude API has one (its error list names a monthly spend cap). We cannot check that it is set, so the screen reminds the owner.
- What the example limits of 2.4 could cost, as an estimate, so that nobody takes them for small: at 4.3 bytes per token, `day_out` of 500 MB is about 116 million tokens read by the model in 24 hours. At the list prices in the Claude API reference in the build tools (2 to 10 dollars per million tokens read, as of December 2026) that is about 230 to 1,160 dollars if nothing is cached. `day_in` of 100 MB is about 23 million tokens written, at 10 to 50 dollars per million: about 230 to 1,160 dollars. A new model place therefore starts with all three limits at 0 (2.4).
- A token count is step 3 of 2.6: the world kernel of each world, which passes the answer on anyway, reads the counts that the service reports and sends one number per call to the door (message `TOKENS`). The screen shows it as "reported by world 0, not checked". It is never a limit, because root in the world can make it say anything. The answers of model calls never go to `port`: `port` is not trusted and speaks to the agents outside, so it must not see what the model said to another world.
- Cost: door about 85 lines, screen about 60 (estimates).
- Test: MD04. Broken builds `bad_call_total` and `bad_call_late`.

**DP8. What the record keeps of each call.**
- Problem: version 1 writes each request and each kept answer into the record for ever (9.2). As a send, one model call would take about 7 to 33 record blocks, and a world of the test image (64 MB of record, 45% of it for one world, no new sends at 90% of that: 6,635 blocks) would get about 200 to 1,000 calls (road.md, Q2). Every call sends the whole talk again, so the bytes add up fast. Our guess for one working day: 2,000 calls of 300 kB each, 600 MB (estimate with no measurement behind it; it is measured in the first week of N3).
- The promise that must hold: the list of what left is complete (T17).
- Decision: split the list from the bytes.
  - **Never thinned:** one `MODEL` record per call: number, world, place, the whole head as the door wrote it (with `[key]` where the key goes), the length and the SHA-256 of the body. And one `ANSWER` record: result, length, sum, first line. In bytes that is 0.4 to 1.7 kB per call (E6). **On disk it is two record blocks, 8,192 bytes, per call, for ever:** each of the two is logged by itself, and a group of records takes whole blocks (first-version, 9.1). They cannot be put together without weakening "record first". 2,000 calls a day are about 16 MB of record a day (own sum).
  - **Whose share:** `MODEL`, `ANSWER` and `DROPBODY` are logged with `who` = the calling world, so they use that world's share of the record (9.6), never the floor's part. For a trial copy it is the share of its parent.
  - **Thinned by the owner's rule:** the bytes of the body. They lie in the page area of the disk, as a tree of 4,096-byte blocks with sums, like a moment but with two levels (128 x 128 blocks are enough for 32 MiB). The `MODEL` record points to the tree. The field `keep_days` of the place says how long they are kept.
  - **Never kept:** the bytes of the answer. Their length and sum are kept, as for reads. Each answer is inside the next request of the same talk anyway, except the last.
- **Each world has its own body share.** The image file gives every world a number `body_mb`, apart from its share for moments (9.6), so the two kinds never take each other's room and one world never takes another's.
  - A world's bodies are dropped only to make room for that same world's calls, oldest first.
  - A number in `keep_days` is a promise: if the share is full and no body is older than that, new calls of this world get 403 `full` and the strip shows an alert. Nothing younger is dropped. With `keep_days` "room" the oldest are dropped as needed.
  - A body that never finishes counts too. Its pieces are written as they come, so they count against the share and against `day_out` from the first piece. At most 4 calls of one world may be in this state; one more gets 403 `busy`. A body with no new piece for 120 s is dropped, its blocks are overwritten with zeros, and its bytes stay counted in `day_out`.
  - The world sends the next piece only when the door has given credit for it (message `MORE`), as answers flow in first-version, section 11.
  - Dropping: first `DROPBODY` is on disk, then the blocks are overwritten with zeros, then they are free, as with `THIN`. Used blocks at start (9.5, step 4) are all blocks reached from kept moments and from kept bodies.
- **What `keep_days` 0 really means.** The text is dropped when the call has ended. It was on the disk for that time, because "record first" needs its sum before the request leaves. Its blocks are overwritten with zeros when it is dropped. The address and the headers of each call always stay, in the `MODEL` record. So "keep nothing" is not on offer, and the owner's choice says so (decision 25).
- **How long a world lives.** The record of version 1 cannot grow, and a world whose share is full is finished (9.6, 18.1). No plan file changes that yet (road.md, N17). With `record_mb` R in the image file a world gets about R x 52 model calls before the door refuses at 90% of its share (own sum: R x 0.45 x 0.9 MB at 8,192 bytes), less what its moments and steps use. The release image must name its `record_mb`, and the release note says the number of calls: about 53,000 for 1,024 MB, about 425,000 for 8,192 MB. The disk file is sparse, so a large record area costs nothing until it is used. Test MD18 runs an agent for 8 hours.
- What "complete" means after thinning: every call is still listed with its time, world, place, head, length and sum. Whoever has the bytes, for example from the service's own log, can prove that they match. The bytes themselves can be read as long as the rule keeps them.
- What is not done at first: storing only the difference between two requests. Equal blocks at the same position do not work (E4: 0 to 4 of 5 to 13). Comparing start and end would save 51% to 99% in E4, but it costs trusted lines in history. It is built only if a real week of work fills the disk too fast.
- The bodies hold private text, and the disk of version 1 is not encrypted (18.1). This is said on the limits page.
- Cost: history about 310 lines, door about 100 (estimates, with shares, credit and the zero write). Three flushes per call.
- Test: MD02, MD09, MD15, MD18. Broken builds `bad_call_first`, `bad_call_unlogged`, `bad_body_share`, `bad_body_free`.

**DP9. What a program sees when the door says no.**
- Problem: version 1 answers a refused or held request with 403 and a small JSON text (10.5). An agent program reads errors in the shape of its own format, and some statuses make it try again for a long time (E5).
- Decision: every refusal of a model call is **status 403** with this body. In E5 all five agents showed the `message` and stopped within 7 s.

```
HTTP/1.1 403 Forbidden
content-type: application/json
content-length: N
connection: close

{"type":"error","error":{"type":"permission_error","code":403,"status":"PERMISSION_DENIED","message":"Pilot OS door: TEXT"},"pilot":{"refused":"WORD"}}
```

| WORD | TEXT | When |
|---|---|---|
| `closed` | this place is closed | mode closed, or the place is off |
| `path` | this place does not take METHOD PATH | the request fits no entry of `calls` (DP14) |
| `no_key` | the owner has set no key for this place, or has withdrawn it | the place has a `key_header` and no key |
| `full` | this world's share of the record, or its room for request text, is full | 90% of this world's share of the record (9.6), or its body share is full and nothing may be dropped (DP8) |
| `busy` | this world has 4 requests whose bodies are not complete | DP8 |
| `has_read` | a world on this PC has read NAME; the owner allows this model only after: LIST | the label, which is one for all worlds (DP6) |
| `too_big` | this request has N bytes; the most is M | `most` (DP2), or a head above 3,900 bytes (DP3), or a GET or HEAD with a body |
| `day_calls`, `day_out`, `day_in` | the limit of N calls (or bytes) in 24 hours for this place is reached; only the owner can change it | DP7 |
| `origin` | this place takes no calls from web pages | the request carries an `origin` header (DP14) |

- Never 429 for a limit: with 429, two of five agents were still trying again after 50 s and never showed the text (E5).
- Cost: door about 45 lines (estimate).
- Test: MD04, MD13.

**DP10. Time limits and calls at the same time.**
- The sender gives up after 120 s without a byte (13.3). A call that does not stream can be silent for longer: Claude Code sends `x-stainless-timeout: 600` (E1), and the usual limit of Anthropic's client libraries is 10 minutes (reference, opened). Decision: a place has a field `idle_s`; for a model place it is 600 when the rule names none.
- One world may use three of the four senders at once, and 64 more requests wait in line (section 11 of first-version). Agent programs can make several calls at once, for helper tasks and for sub-agents; how many was not measured. Three long answers at once make a fourth wait. This is measured in MD11. More senders are a later change of the image.
- Each call opens a new encrypted connection, because a sender is wiped after every exchange (13.3). This stays. Row B14 measures what it costs (speed.md, 8.3; test MD11). The research's gateway added 1.5 to 4.7 ms before the first byte, and the checker's own 1.4 to 3.3 ms, on one machine and without encryption (finding 2 and check). While an answer streams, the sender holds the open key in its memory, for up to the whole answer. With encryption and a real network expect two more round trips to the service per call (estimate).

**DP11. Answers that are packed, and the key filter.**
- All five agents ask for packed answers: each sends an `accept-encoding` header that names gzip, and four of them also name zstd (E1). `Scrub`, the filter that replaces an echoed key with `[key hidden]` (13.3), sees only plain bytes. An honest service that repeats a request header in an error text and packs its answer would carry the key past the filter. Codex's proxy has the same limit: it cannot replace secrets in compressed bodies (finding 9).
- A second way around the filter: the `range` header asks for a part of an answer. Two requests can fetch the two halves of an echoed key, and no half looks like the key. (Our own reasoning, not tested.)
- Decision: at a place with a key the door writes `accept-encoding: identity` and drops `range`. first-version, 10.3, already does this for every place with a key, with the broken build `bad_encoding` in T15; it was added there on the day this plan was written. A model place takes it over, and DP3 applies it to model places without a key too.
- What remains: a service that packs its answer although it was asked not to. That is the known limit of 18.1: a key works for one host only.

**DP12. Hosts that agent programs call besides their model.**
- Seen in the tests: Claude Code `api.anthropic.com` (4 times; none with `CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC=1`); Codex `ab.chatgpt.com`, `chatgpt.com`, `github.com`, `api.github.com`; Gemini CLI `play.googleapis.com`; opencode `models.opencode.ai`, `registry.npmjs.org`; goose `models.dev` (finding 2 and check; E1). All finished their task while every one of these was refused.
- Decision: nothing new. Inside a world a name that is not a place does not resolve (8.7). The image may list these hosts as places that are closed. Then the door counts how often each was asked, and the Places view shows it. In version A they cannot be opened anyway, because the programs call them with `https` (section 3, VB1).
- The world kernel lists refused names and addresses in `/proc/pilot/refused-hosts`, for the tests.

**DP13. What the owner sees, and what the owner can change.**
- Version 1 cannot change places while it runs: "the places come from the image file" (first-version, section 1 and 10.1), and no message from the screen to the door changes a rule. Full editing of places on the screen would need a new message, a rule for replay and many screen lines. It is not in version A.
- **In version A the screen can change four things of a model place, and nothing else:** open or closed, the three limits, the key (`K`), and withdrawing the key (`W`). For the first two there is one new message `SETLIMIT` (screen to door: place u8, open u8, day_calls u32, day_out u64, day_in u64) and one new record `LIMIT` with the same fields, written by the door. At replay the last `LIMIT` of a place wins over its `RULE`.
- **A new place, or any other change of a rule, is made with the image tool while Pilot OS is stopped:** `tools/image add-place DISK place.json` writes one more `RULE` record at the end of the record. The world, its moments and the record stay. At the next start the door reads the record as always; a later `RULE` for a place number replaces the earlier one. The host, port, trust, pin and key header are part of what a key is sealed for (first-version, 13.2), so a key does not survive a change of them, which is the safe way round. This fits stage 2, where the system below Pilot OS must be trusted anyway (claims.md, section 4). On a real PC there is no such system below, so editing places on the screen must exist by stage 4 (road.md).
- Strip, row 1: the totals also name model places: `anthropic 212 calls 9.8 MB`. An alert when a limit is reached, when a body share is full, or when a call is refused because of what was read.
- Places view: a model place shows `model`, open or closed, `calls 212 of 2000`, `out 9.8 of 500 MB`, `in 1.1 of 100 MB`, key set or not, "after: any" or the list, how long bodies are kept, `refused 0`, and the tokens that worlds reported, marked "not checked". Keys on a model place: `S` open or closed; `L` the three limits, one after the other; `K` type the key; `W` withdraw the key (asks once).
- Record view: model calls are folded into one line per world, place and hour: `world 0  anthropic  14:00  87 calls  31.4 MB out  2.1 MB in`. Enter opens the list of calls. Enter on a call shows the head and, if they are still kept, the bytes of the body, with the escaping of 13.1.
- The morning lists (design.md): "went out" has one line per model place and day. An owner cannot read 400 MB of requests. The list is there for limits, for search with `check.py`, and for proof.
- Cost: screen about 150 lines, door about 30 for `SETLIMIT` (estimates).

**DP14. Which requests a model place takes.**
- Problem: a model place that checks no path and no method opens the whole API of that host to the owner's key, not only model calls. Three things follow. Some services hand out a new credential on request (OpenAI's client library has `POST /realtime/client_secrets`, "Create a Realtime client secret"; Google's has a call that "creates an auth token"). The answer holds it, `Scrub` does not know it, and the agent could carry it out through any open place; it then works outside the door for its lifetime, with no record, no limit, and `W` does not end it. Second, an agent can start work at the service that goes on after F12 and after `back` (the Claude API reference in the build tools has `POST /v1/deployments`, "Create a scheduled deployment"). Third, it can read files that other uses of the same account stored there (`GET /v1/files/...`). The method was free too: `TRACE` asks a server to send the request head back, key line included. (Client libraries and the reference were opened by the checker of this plan on 24 December 2026; nothing was tried against a real service.) The research had asked for exactly this field: a rule holds "name, allowed hosts, allowed paths, where the secret goes" (research-2, any AI, recommendation 2).
- Decision: a model place has a list `calls` of up to 8 entries: method, path, and a flag "exact" or "prefix". The path of a request is compared after it is cut at `?`, as `reads` is in first-version, 10.1. An empty list means that the place takes nothing. A request that fits no entry is refused with 403 `path`, before any body is taken.
- Defaults, as data (read in the makers' client libraries and guides; none tested against the real service):

| name | `calls` |
|---|---|
| anthropic | `POST /v1/messages` exact; `POST /v1/messages/count_tokens` exact; `GET /v1/models` prefix (goose asks it, E1) |
| openai | `POST /v1/responses` exact; `POST /v1/chat/completions` exact; `GET /v1/models` prefix |
| gemini | `POST /v1beta/models/` prefix |
| openrouter | `POST /api/v1/chat/completions` exact |

- **Web pages.** Every program in a world can call `127.0.0.1:77NN`, and the door adds the key to whatever arrives, because the placeholder is never checked. When a browser runs inside a world (road.md, N10), a web page loaded there could try to call the model place with the owner's key. Browsers stop many such calls, not all, and Claude Code itself sends a header that asks the service to allow calls from a browser (E1). This is the checker's own reasoning and was not tested. Rule, from the first release with a model place: the door refuses a model call that carries an `origin` header (403 `origin`), unless the rule of the place allows it.
- What stays open after this: what a request **body** switches on at the service (web search, fetch, code, stored talks). The door reads no body. That is 2.7.
- Cost: `checks` and door about 30 trusted lines (estimate).
- Test: MD14. Broken build `bad_call_path`.

### 2.4 The exact additions

The numbers below are those of the one list in road.md, section 8. speed.md has record kinds 20 to 23 and tools 12 to 14; kind 19 is `SHOWN` in version 1.

**New fields of a place** (10.1), after `fields`:

| Field | Type | Meaning |
|---|---|---|
| kind | u8 | 0 = a place as in version 1; 1 = model place |
| calls | list of (method str, path str, prefix u8) | the requests a model place takes (DP14). Up to 8 entries. Empty = none |
| drop | list of str | header names that the door removes from what a world sends, besides its own fixed credential list (DP3). Up to 8 names of up to 64 bytes |
| key_query | list of str | up to 4 names; `NAME=...` is cut out of the address. Empty = nothing |
| day_calls | u32 | most calls in any 24 hours; all ones = no limit |
| day_out, day_in | u64, u64 | most bytes sent, most bytes received in any 24 hours; all ones = no limit |
| most | u32 | most bytes of one request, head and body; 0 = 60,000 for a place of kind 0, and 33,554,432 for a model place |
| idle_s | u16 | seconds without a byte before the sender gives up; 0 = 120 for kind 0, and 600 for a model place |
| keep_days | u16 | days the bytes of a body are kept; 0 = dropped when the call has ended; all ones = as long as there is room in the world's body share |

For a model place: `send` is 0 (closed) or 2 (open), and the screen refuses 1. `read`, `day_limit`, `path` and `fields` are not used. What is missing in the image file means the careful choice: closed, `calls` empty, `day_calls` 0, `day_out` 0, `day_in` 0, `only_after` only the place itself, `keep_days` as long as there is room. Each world in the image file gets one more number, `body_mb`, its room for request text (DP8); missing means 0, and then no model call of that world can be recorded, so none leaves.

In the image file (15.2):

```json
{"place": 5, "name": "model", "host": "model.test", "addr": "10.0.2.2:9446", "pin": "model",
 "kind": "model", "send": "free", "only_after": "any",
 "key_header": "x-api-key", "calls": [["POST", "/v1/messages", "exact"], ["GET", "/v1/models", "prefix"]],
 "day_calls": 2000, "day_out_mb": 500, "day_in_mb": 100, "most_mb": 32, "idle_s": 600, "keep_days": "room"}
```

Rules for four real services, as data. The `calls` lists are in DP14. None was tested against the real service.

| name | host | key_header | key_prefix | key_query |
|---|---|---|---|---|
| anthropic | `api.anthropic.com` | `x-api-key` | | |
| openai | `api.openai.com` | `authorization` | `Bearer ` | |
| gemini | `generativelanguage.googleapis.com` | `x-goog-api-key` | | `key` |
| openrouter | `openrouter.ai` | `authorization` | `Bearer ` | |

For Anthropic the header `x-api-key` is the one in the research's table (row P1). Anthropic's own Python library sends the key as `authorization: Bearer`, and the API reference in the build tools says the service takes the key in either header (both opened by the checker of this plan). Test P1 tries both.

The base address that a program is told also carries the path its service uses: `/v1` for OpenAI, `/api/v1` for OpenRouter, nothing for Anthropic and Gemini. So Codex is told `http://127.0.0.1:7706/v1` when OpenAI is place 6.

**The check** (`crates/checks`, a fifth pure function). First match wins, in the order of `CallWhy`. A reference of the first draft, with seven checks, compiled and passed with Rust 1.97.0; the three additions (`Path`, `Busy`, `Origin`) and the open counts are not in it yet.

```rust
pub struct CallRules { pub on: bool, pub open: bool, pub only_after: u64, pub key_needed: bool,
                       pub day_calls: u32, pub day_out: u64, pub day_in: u64, pub most: u32 }
pub struct CallFacts { pub path_ok: bool, pub origin: bool, pub key_set: bool, pub has_read: u64,
                       pub len: u64, pub head: u32, pub bodies_open: u32,          // the door works these out
                       pub calls_24h: u32, pub out_24h: u64, pub in_24h: u64,      // from the record
                       pub calls_open: u32, pub bytes_open: u64,                   // let go, not yet recorded
                       pub record_nearly_full: bool, pub store_full: bool }
pub enum CallWhy { NotListed, Closed, Path, Origin, NoKey, Full, Busy, HasRead(u64), TooBig, DayCalls, DayOut, DayIn }
pub enum CallVerdict { Go, Refuse(CallWhy) }
pub fn may_call(r: &CallRules, f: &CallFacts) -> CallVerdict;
```

1. Place unknown or off: `NotListed`. Not open: `Closed`.
2. The request fits no entry of `calls`: `Path`. It carries an `origin` header: `Origin`.
3. The place has a `key_header` and no key is set: `NoKey`.
4. This world's share of the record is 90% full, or its body share is full and nothing may be dropped: `Full`. Four bodies of this world are open: `Busy`.
5. The label holds a place that is not in `only_after`: `HasRead`.
6. `len` above `most`, or `head` above 3,900: `TooBig`. (`len` is the head as the door wrote it plus `body_len` as announced by the world.)
7. `calls_24h + calls_open` is `day_calls` or more: `DayCalls`. `out_24h + bytes_open + len` above `day_out`: `DayOut`. `in_24h` is `day_in` or more: `DayIn`.
8. `Go`.

**New records** (9.2):

| Kind | Name | Body | Written by | `who` |
|---|---|---|---|---|
| 24 | MODEL | call u32, world u8, place u8, zero u8, head str, body_len u64, body_sum [32], body Ref | door | the calling world |
| 25 | DROPBODY | list of call u32 | history | the world of those calls |
| 26 | LIMIT | place u8, open u8, day_calls u32, day_out u64, day_in u64 | door | 255 |
| 14 | ANSWER | as today; `of` 3 = model call; `number` = call; `kept` = the first line of the answer, up to 200 bytes | door | the calling world |

Calls are counted over all worlds, from 1, with their own counter. `head` is the whole head as the door wrote it, with `[key]` and the empty line at its end, at most 3,900 bytes, so a `MODEL` record always fits one block. `body` is the root of a tree with two levels; block 0 means an empty body. The label, the totals and the three counters of the last 24 hours are built again from these records at every start, as in 10.7. A `KEY` record with an empty sealed text means "no key"; the last `KEY` of a place wins at replay.

**New messages** (section 11):

| Kind | Name | From, to | Fields |
|---|---|---|---|
| 0288 | MCALL | world to door | place u8, method str, path str, list of (name str, value str), body_len u64 |
| 0289 | MBODY | world to door | data str, up to 60,000 bytes; id of the MCALL. The body is complete after `body_len` bytes |
| 0206 | MORE | door to world | bytes u32; id of the MCALL. Credit: the world may send this many more body bytes |
| 0287 | TOKENS | world to door | call u32, read u64, written u64. Optional (step 3 of 2.6). Shown as "not checked" |
| 0110 | BODY | door to history | call u32, world u8, last u8, data str |
| 0190 | BODYOK | history to door | call u32, root Ref, sum [32], len u64. Sent after the flush |
| 0111 | BODYGET | door to history | root Ref, from u64 |
| 0191 | BODYPART | history to door | last u8, data str |
| 0112 | BODYDROP | door to history | list of call u32 |
| 0310 | MJOB | door to sender | as JOB without `body`, then body_len u64, idle_s u16 |
| 0311 | MPART | door to sender | data str |
| 0589 | SETLIMIT | screen to door | place u8, open u8, day_calls u32, day_out u64, day_in u64 |

The sender's interface changes with this: `sendcore::Job` has one `body` today (first-version, 14.2); for a model call the sender takes the body in pieces. The answer comes back as `PART` and `END`, as today. `GONE` works as for a read: the exchange is stopped, and `ANSWER` records what had arrived, with result 2. `PLACES` (0201) gets two more fields per place: kind u8 and flags u8 (bit 0: a key is set; bit 1: open), so that the world kernel can show `/proc/pilot/places`.

**Record first** (10.4), one more row: before a model call goes to a sender, its body and then its `MODEL` record must be on disk. And the row for answers holds as it is: the end of an answer reaches a program only when `ANSWER` is on disk.

```
world -> door:      MCALL                      door: may_call. On Refuse: the 403 answer, count, done
door -> world:      MORE                       credit for the first pieces
world -> door:      MBODY ...                  door -> history: BODY ...
history:            write the blocks, FLUSH    history -> door: BODYOK
door -> history:    LOG [MODEL]                history: write, FLUSH, LOGGED
door -> sender:     MJOB, then MPART ...       (door <- history: BODYGET, BODYPART)
sender -> door:     PART ...                   door -> world: each PART at once
sender -> door:     END                        door -> history: LOG [ANSWER]; after LOGGED, door -> world: END
```

**Starts and put-backs.** On `HELLO` the door stops the open model calls of that world and writes `ANSWER` with result 2 and the bytes that had arrived. After a start it writes `ANSWER` with result 2 for every `MODEL` that has none, as 10.5 does for `READ` and `SENDING`; without this the counter of bytes received would miss every answer that a power cut ended.

**In a world** (world kernel, not trusted):

- `/proc/pilot/places`: one line per place: `5 model model.test model 7705 key open`.
- A request to a model place goes out as `MCALL` and `MBODY`. A request with `expect: 100-continue` gets `HTTP/1.1 100 Continue` from the world kernel first. A request whose `upgrade` header names `websocket` gets the 426 of DP5.
- A body in chunks is put together in the world before `MCALL`, because the door needs the length first.
- After a put-back an open model call fails for its program with "connection reset". The world kernel never sends it again.

### 2.5 What it costs

| What | Cost | Source |
|---|---|---|
| Trusted lines, all of version A | about 1,000: `checks` 85, door 425, history 310, sender 50, screen 150 | estimate. The first draft said 870; the check added the path list, the shares and credit for bodies, the zero write, the open counts and `SETLIMIT`. road.md's own first guess for N3 was 250 to 500 and is replaced by this |
| The least that still passes MD01 to MD10 and MD14 to MD17 | about 650: no folded lines on the Record view, one limit (`day_calls`), bodies always kept as long as there is room | estimate |
| Time added per call, without the network | three flushes (1.2 to 3 ms in the emulator), two sums of the body (each about 3 to 5 ms per MB on the build machine), about ten message hops | first-version, 17.1; speed.md, section 11; not measured together |
| Time added per call, network | one new encrypted connection | not measured; row B14 |
| Record | two blocks, 8,192 bytes, per call, for ever | DP8 |
| Disk for bodies | the size of each request, in the world's body share, until the owner's rule drops it | DP8 |
| Memory | door: two pieces of 60,000 bytes per running call. World: the whole request, in world memory | design |
| Start-up | the door reads all `MODEL` records at every start (18.1). A year of 2,000 calls a day is about 6 GB of record (own sum) | later: a record that can be closed and continued (road.md, N17) |

If N0b finds less than 1,050 free lines in these five parts together, the least version is built. If even that does not fit, work moves out of the floor first, as first-version, 14.1, demands; the folded lines of the Record view go first. The table for all plan files is in road.md, question Q3.

### 2.6 Build order and tests

| Step | Builds | Trusted | Tests |
|---|---|---|---|
| 0 | The test model server joins `bench/servers.py` as **model** (port 9446, name `model.test`): the four formats, a mode that asks for one tool call, a mode that streams slowly, a log of every byte. Two modes for hostile cases: it repeats the request head inside an error event of a stream, and it answers on paths that are not model paths, such as `/v1/files`. It is the checker's test server from the research | no | on the host |
| 1 | World kernel: the loopback ports, `MCALL` and `MBODY`, 426, `100 Continue`, `/proc/pilot/places`, and the calls of E2. First in worldhost (15.4), which plays the door | no | A1 to A5 in worldhost |
| 2 | Floor: `may_call`, the model place, the body store with its shares, `MJOB`, the screen, `tools/image add-place` | yes | MD01 to MD18 in floorsim and QEMU |
| 3 | Optional: token counts as "reported, not checked", counted by the world kernel and sent with `TOKENS` | about 15 door lines | the screen shows the counts of the test server |
| 4 | Real services, by the owner (decision 6): P1 to P3 and P5 of section 10 | no | R4 of road.md |

**Drop rule** (road.md, N3 and stage 2): a format that does not pass unchanged is listed as "not yet". "Record first" is never weakened to save time. If not even the least version of 2.5 fits into the floor after work has moved out of it, no agent program can pass R3, and then there is no release.

Tests in the form of first-version, section 16. The model server stands at place `model`.

- **MD01 Unchanged.** Do: one call in each of the four formats, each with a marker header `x-test-N` and its placeholder in the header that the format uses. One more call carries three other markers as credentials: in `cookie`, in `api-key` and as `?access_token=` with `key_query` naming `access_token`. Pass: the sum of the body in the server's log equals `body_sum` in `MODEL`; the SHA-256 of the answer in `ANSWER` equals the one in the server's log; every header outside the two lists of DP3 arrives; exactly one credential header from the door arrives, with the real key; none of the three markers is in the server's log; `accept-encoding` is `identity`. Broken: `bad_call_edit` parses and writes the JSON again: the sums differ. `bad_cred_pass` lets `authorization` pass at a place whose key is `x-api-key`: the placeholder arrives.
- **MD02 Record first.** Do: as T08: slow the disk to 1 byte per second, then call. Pass: the server's log stays empty until the disk is free again; then one request arrives. Broken: `bad_call_first` starts the sender before `MODEL` is safe.
- **MD03 Streams.** Do: (a) the server sends one event, waits 3 s, sends the next, and closes. A program in the world writes down when each byte arrives. (b) The key has 108 characters and the server sends 20 events of 20 bytes, one each second. Pass: (a) the first event arrives at least 2 s before the last, and the SHA-256 of what the program got equals the server's. (b) Each event reaches the program within 0.5 s. Broken: `bad_call_buffer` holds the answer until `END`: (a) fails.
- **MD04 Limits.** Do: (a) `day_calls` 5. World 0 calls three times and world 1 three times. World 0 goes back and calls again. The owner raises the limit with `L`; call again. (b) The same with `day_out`. (c) In the form of T14 (b): with the brake on and `day_calls` 1, both worlds call at the same moment; then take the brake off. Pass: (a) five requests in the log; the sixth and seventh get the 403 of DP9 with `day_calls`; the strip shows the alert; after the change the next call arrives, and the record holds `LIMIT`. (c) One request arrives. Broken: `bad_call_total` counts per world: more than five arrive in (a). `bad_call_late` counts a call only from its `MODEL` record on: two arrive in (c).
- **MD05 Large.** Do: bodies of 60,001, 1,000,000 and 33,554,000 bytes of random data, then one that brings the request above 33,554,432, then a head of 3,901 bytes. Pass: the first three arrive with the right sum; the last two get 403 `too_big` and nothing arrives. Print the time for each. Broken: `bad_call_big` ignores `most`: the fourth arrives.
- **MD06 Upgrade.** Do: a request with `upgrade: websocket`; a request with `upgrade: h2c`; then Codex with `supports_websockets = true`. Pass: the first gets 426 and the door gets no message; the second arrives at the server without that header, and the program gets the server's answer; the world kernel's log shows one request of Codex with `upgrade`, and then Codex finishes its task over HTTP.
- **MD07 Key.** Do: T15 for the model place: type a key of 40 random characters, call, let the server echo the key in every form of 15.7, also inside an error event of a stream; press `W` while a slow answer runs; call again; stop and start; call again. Pass: the server got the key; the key is in no memory of worlds, door, history, net, port or wires, not on the disk and not in `net.pcap`; the running answer ends within 2 s of `W`; every later call gets 403 `no_key`, also after the start, and `net.pcap` shows no new connection. Broken: `bad_withdraw` keeps using the old `KEY` record: a call after `W` arrives with the key.
- **MD08 Label.** Do: the model place has `only_after` without `news`. (a) World 0 reads from news and calls the model. (b) On a fresh disk world 1 reads from news, then world 0 calls the model. Then the owner presses `C`, and world 0 calls again. Pass: 403 `has_read` in (a) and in (b); after `C` the call arrives. Then a send at notes is held as "has read model" until `model` is in its `only_after`. Broken: `bad_call_label` checks the label for sends only: the calls of (a) and (b) arrive.
- **MD09 The list is complete.** Do: T17 with 100 model calls mixed in and three power cuts. Then let history drop half of the bodies. Pass: `check.py --left` and the server's log match one to one: byte for byte where the body is kept, by length and sum where it was dropped; every `MODEL` has an `ANSWER`. Broken: `bad_call_unlogged` writes no `MODEL` record for GET requests.
- **MD10 Agents.** A1 to A5 of section 10 on Pilot OS.
- **MD11 Time.** A measurement, with no pass rule. Do: 100 calls with a body of 50,000 bytes, then 20 with 1,000,000, with and without the door on the same machine; then four long answers at once. The numbers are row B14 of the benchmark table (speed.md, 8.3) and are published there.
- **MD12 A new service by a rule alone.** Do: run steps in a world, press F12, stop QEMU. Add a place for a second test server with another key header with `tools/image add-place`. Start, press G, type its key. Pass: no part of the floor was built again; the world's newest moment and its record are as before; an agent that is told the new place's address finishes A4 there.
- **MD13 A refusal can be read.** Do: each row of the table in DP9, with each of the five agent programs. Pass: the agent's output contains the door's text, and the agent ends within 30 s.
- **MD14 Only model paths.** Do: `POST /v1/realtime/client_secrets`, `GET /v1/files`, `POST /v1/deployments` and `TRACE /v1/messages` at a place whose `calls` holds `POST /v1/messages` only; then a `POST /v1/messages` with an `origin` header. Pass: 403 `path` four times and 403 `origin` once; the server's log stays empty. Broken: `bad_call_path` ignores `calls`: the four requests arrive.
- **MD15 Room for request text.** Do: (a) World 1 fills its body share with calls of 1 MB while world 0 calls. (b) World 1 starts ten bodies of 32 MiB and never sends their last piece. (c) In floorsim, with power cuts as in T10: bodies are dropped while calls run. Pass: (a) world 0's calls arrive and its bodies stay; world 1 gets 403 `full` or loses its own oldest bodies, as its `keep_days` says, and the strip shows the alert. (b) The fifth gets 403 `busy`; the bytes that arrived are counted in `day_out`; after 120 s the share is free again and the freed blocks hold zeros. (c) No block of a kept body or moment is ever used by something else. Broken: `bad_body_share` gives all worlds one share: world 0 is refused in (a). `bad_body_free` uses freed blocks before `DROPBODY` is on disk: floorsim finds a fault in (c).
- **MD16 No credential at a place without a key.** Do: one call with `authorization: Bearer` and 40 random characters at a model place without a key. Pass: the 40 characters are not in the server's log and not on the disk. Broken: `bad_cred_keyless` drops credentials only where a key is set.
- **MD17 An open call and a put-back.** Do: put the world back while a slow answer runs. Pass: the program sees "connection reset"; the server got one request; the record has one `MODEL` and one `ANSWER` with result 2.
- **MD18 A night of calls.** Do: on the release image, a scripted agent makes one model call of 50,000 bytes every 15 s for 8 hours, with a step every minute. Pass: the door refuses none because a share is full; the strip shows how full the world's record share is; the number is the one the release note gives.

### 2.7 What the door cannot see

These are said openly.

- **The model service sees everything the agent sends.** This line is already a duty in every release (claims.md, section 4).
- **A model service can act for the agent on its own computers.** The Claude API offers web search, web fetch, code execution and a connector that calls remote MCP servers, all run by the service (reference of the Claude API, opened). The request that asks for them passes the door unchanged, on a path that is open. What the service then fetches or calls never passes our door and is in no record of ours. Through this way data can reach any host. The owner's only controls are the settings of the account at the service, and the choice of service.
- **The service may remember.** Some services can keep a talk on their side, so that later requests send only what is new (the Claude API has this as a trial feature: its reference, opened). Going back in a world does not take that back, and it is one reason why bytes do not bound money (DP7).
- **The meaning of the text.** The door does not know whether a request carries the owner's secrets or a trick from a web page (design.md, "What could go wrong").
- **A model inside the world.** Its calls never reach the door (section 7).

What the path list of DP14 does remove: the other endpoints of the same host, such as handing out new credentials, files of the account, and work that goes on by itself. It removes them only for the paths that the owner did not open. A sentence for the limits page follows from this: "A service may give out new credentials or start work of its own when it is asked on a path you opened."

## 3. The model door, version B (later)

Version A needs a program that can be told a base address. Version B is for everything else. Each step is built only when a named program needs it, and each has a drop rule. None of them is a gate of the first public release: the release tests use plain addresses (road.md, stage 2). VB1 is the first to be built after version A.

| Step | For what | What is built | Trusted lines (estimate) |
|---|---|---|---|
| VB1 | Programs that cannot be told a plain address, and agent programs left at their own settings | `https` names. A small ordinary program **inside the world** ends the encryption, with a certificate authority made in that world, and hands the plain request on as in version A | 0 |
| VB2 | Any sign-in that a program makes itself | The door hides a world's own credential in the record | about 55: door 40, sender 15 |
| VB3 | Subscription sign-ins of the makers' own agents (4.6) | The list of hosts each sign-in needs; a test per agent | 0 |
| VB4 | Services that want every request signed, such as Amazon's | The sender computes the signature | about 310: sender 250, door 60 |
| VB5 | Services that want a fresh token every hour (OAuth, Google service accounts) | The sender fetches and seals tokens | 380 or more: sender 300, door 80 |
| VB6 | Remote MCP servers that sign in with OAuth | nothing in the floor (see below) | 0 |
| VB7 | WebSocket | The door and the sender pass a two-way connection, each piece recorded first | about 230: door 150, sender 80 |

**VB1. `https` names.** A certificate authority is a key that signs the certificates by which programs know a server. Each world makes its own at its first start, from its own random bytes, and puts the public part into its certificate files. When a program calls `https://HOST/` and HOST is a place, the name resolves to `10.77.0.i`. The world kernel hands a connection to port 443 of that address to `pilot-tls`, an ordinary Linux program in the world. `pilot-tls` answers with a certificate for HOST that it signs on the spot, reads the request, and sends it as plain HTTP to port 80 of the same address, where the world kernel makes an `ASK` or `MCALL` of it as in version A. The floor sees exactly what it sees in version A.

- Where the encryption ends: in a program of the world, not in the world kernel. This is the wording of first-version, 18.2 ("a small program inside the world can end TLS for the listed places"). So the world kernel needs no encryption library, and the rule "use only the libraries in section 14.4" is not touched: `pilot-tls` is built like any Linux program, with an encryption library from the Ubuntu packages of the seed. Which library, with its licence and size, is named when the step starts.
- Why the private key may lie in the world: it can only fool programs in the same world, and root owns those anyway. Nobody outside trusts it. Other products keep such a key outside the sandbox, because their proxy is their wall (research-2, any AI, finding 8). Our wall is the door, and the door still gets the plain request.
- Who needs it. pip, git and go have settings for a plain address (checked on the build machine by the checker of road.md: `--index-url` with `--trusted-host`, `url.*.insteadOf`, `GOPROXY` with `GOINSECURE`); cargo was not checked. So the listed tools do not wait for VB1. It is for programs with no such setting, and for agent programs that are left at their makers' own addresses: with VB1 an agent program needs no base address, only the placeholder, and the hosts of DP12 become ordinary places that the owner can open.
- Programs that do not read the system's certificate file need their own setting. The cloud session in which the research ran sets 15 of them (finding 9). Fourteen were seen by name today: `NODE_EXTRA_CA_CERTS`, `SSL_CERT_FILE`, `REQUESTS_CA_BUNDLE`, `CURL_CA_BUNDLE`, `GIT_SSL_CAINFO`, `CARGO_HTTP_CAINFO`, `PIP_CERT`, `AWS_CA_BUNDLE`, `DENO_CERT`, `GRPC_DEFAULT_SSL_ROOTS_FILE_PATH`, `HEX_CACERTS_PATH`, `HTTPLIB2_CA_CERTS`, `NIX_SSL_CERT_FILE`, `CLOUDSDK_CORE_CUSTOM_CA_CERTS_FILE`. The world image sets them.
- What breaks, and stays broken: programs that accept one fixed certificate only; programs that must show a certificate of their own; QUIC and every other use of UDP (no UDP leaves a world, so most programs fall back to TCP); programs that speak only HTTP/2 or gRPC (`pilot-tls` speaks HTTP/1.1 at first); ports other than 443; plain TCP such as databases and SSH, so also git over SSH; programs that ignore every certificate setting (finding 9).
- Test: inside a world, `curl https://HOST/` with no option; pip, cargo, go and git over `https`; A1 to A5 with no base address set. The `MODEL` records equal those of version A.
- **Drop rule:** if the five agent programs do not pass with it, VB1 ships for curl, pip, cargo, go and git only, and the agents keep their base addresses.

**VB2. A world's own credential in the record.** In version A the credential headers of a world never pass at a model place (DP3). VB2 lets them pass at a place without a key, for services where the program signs in by itself. The door then writes `authorization: Bearer [world credential 3]` into the record and onto the screen, with a number that it counts per world, and hands the real value to the sender apart from the head, as it does with the key line. No part of the credential and no sum of it is written: the first digits of a sum would be a check value for guessing a short password. Test, as T12 and T15: the token is in the server's log, in no record and in no body store. It is still in the world's pages, and so in every moment of that world on the disk; the result says so. Broken build: `bad_cred_logged`. **Drop rule:** if the place of a sign-in host cannot be kept free of request bodies and answers in the record (VB3), VB2 is not built.

**VB3. Sign-ins to a subscription.** Section 4.6. A sign-in and its renewal carry tokens in the bodies of requests and answers. So the place of a sign-in host gets one more flag: nothing of its bodies and answers is kept, only length and sum. **Drop rule:** dropped if the maker's terms or the lawyer say no (4.7), or if that flag cannot be built.

**VB4. Signed requests.** Amazon's way of signing covers the method, the address, some headers and the sum of the body. The sender holds the key, so the sender must sign. The door writes the head with the time, the body's sum and the marker `[signature]`; the sender fills in the key's name and the signature and changes nothing else, so T12 still holds. Not supported, as in Codex's own proxy: "Masked presigned URLs, SigV4a, AWS signed streams and declared trailers are denied" (finding 9). Drop rule: the sender may have 1,000 lines (first-version, 14.1); if signing does not fit, Amazon's service is listed as not supported. One thing to check first: the program file of Claude Code 2.1.358 holds the setting names `AWS_BEARER_TOKEN_BEDROCK`, `ANTHROPIC_BEDROCK_BASE_URL` and `CLAUDE_CODE_SKIP_BEDROCK_AUTH` (seen today). If Amazon's service takes a plain key, test P4 runs in version A and VB4 is not needed. This was not checked at Amazon's own pages.

**VB5. Fresh tokens.** The floor would hold a long-lived secret and fetch short-lived tokens with it. For that the sender must read an HTTP answer and a JSON text from outside. Today it reads nothing of HTTP but how long an answer is (13.3), and that is a strength. Drop rule: if VB5 needs more than 300 sender lines, it is not built, and Google Vertex and similar services stay on the list below.

**VB6. Remote MCP servers.** The official registry held 104,765 servers on 24 December 2026. About 72% are remote services, and those sign in with OAuth, a sign-in in a browser that yields a token (checker's added facts). The floor has no browser and must never get one. So:

- A remote MCP server that takes a **fixed token** in a header is an ordinary place with a key. This works in version A: the MCP client is told the place's address and holds the placeholder.
- A remote MCP server with **OAuth**: the sign-in runs inside the world, in the MCP client. The token stays in the world and is marked (4.6). It needs VB1 and VB2, and a client that can sign in without a browser on the same machine. Codex stores such tokens itself (checker's added facts).
- A sign-in done by the floor, so that the token never enters the world: not planned.
- **Drop rules for VB6 and VB7:** VB6 builds nothing in the floor; its sign-in part is dropped if the makers' terms or the lawyer say no. VB7 is built only if a test with a real service shows a gain worth one busy sender (DP5).

**Listed in public as not supported**, until a test shows otherwise:

- programs with a fixed certificate or a certificate of their own;
- QUIC and every other use of UDP; gRPC; programs that speak only HTTP/2;
- ports other than 443; databases, SSH and git over SSH;
- WebSocket (the answer is 426) until VB7;
- Amazon Bedrock with signed requests and Google Vertex AI, until VB4 and VB5;
- sign-ins to subscriptions and to remote MCP servers **as protected keys**: such a sign-in stays inside the world;
- what a model service does on its own computers (2.7).

## 4. Keys and sign-ins

### 4.1 How the owner adds a key

Only on the owner's screen: Places view, `K`, typed, shown as `*`, sealed at once (first-version, 13.2). Three additions.

- **A check value.** After the last character the screen shows the length and the first 8 hex digits of the SHA-256 of what was typed: `108 characters, check 3f9a1c2e`. The owner compares it with the same value made on the computer where the key was made, with a command that does not leave the key in the shell's history file: `read -rs K; printf %s "$K" | sha256sum | cut -c1-8; unset K`. Keys are long, and typing blind invites errors. Eight hex digits tell nothing useful about a random key. The check value is shown once. It is never sent to the door and never written to the record. Screen: about 25 trusted lines (estimate).
- **In QEMU: `tools/typekey.py`.** It reads a key from its standard input without showing it and types it into the owner's screen with QMP `send-key`, which the test harness already uses (15.3). It prints and logs nothing of what it types. The key is then in a host program for a moment. At this stage the host must be trusted anyway (claims.md, section 4).
- **No real key is typed into Pilot OS yet, by us or by users.** The sender's encryption library is a pre-release whose makers write "DO NOT USE THIS IN PRODUCTION", and first-version, 13.3, forbids real keys with it until it is reviewed. This is one rule for the tests and for the first public release (road.md, Q5; claims.md, section 4). Until the library is reviewed or replaced, a real model service is reached through the relay: `tools/relay`, a small program on the user's own computer, holds the real key and puts it in place of a stand-in, outside QEMU. Pilot OS holds only the stand-in, typed on its screen like a key. The agent still cannot read the real key. But the key then lies on the computer below Pilot OS and not below root, and every public sentence about it says so.

A key that someone types into a file or a program **inside a world** is not protected. The door cannot know about it.

### 4.2 The placeholder

Every world gets the same fixed text: `PILOT-PLACEHOLDER`. Programs need it because they refuse to start without a key. It is not a secret and not a password. The door never reads it: at a model place it throws away whatever credential the world sent (DP3).

The research advised a placeholder that is tied to one world (research-2, any AI, finding 2). Here the wire does that job, and does it better: the door knows a world by the wire a request came on, never by anything stored in the world. A copied placeholder opens nothing, because it never opened anything. All five agent programs ran with this text today (E1).

### 4.3 World copies

A copy of a world holds no key, because no key is ever in a world ([speed.md](speed.md), 2.11). It can use a key only through the door, under the same rules. The day limits count all worlds together, so 100 copies cannot spend 100 times the limit (MD04). A sign-in token that lies in a world is copied with it (4.6).

### 4.4 Ready-made settings

A script in the world image, `pilot-models`, reads `/proc/pilot/places` and writes the settings below. **Nothing is set until someone runs it.** The terms in 4.7 are the reason.

| Program | Settings, with the port of its model place |
|---|---|
| Claude Code | `ANTHROPIC_BASE_URL=http://127.0.0.1:77NN`, `ANTHROPIC_AUTH_TOKEN=PILOT-PLACEHOLDER`, `CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC=1` |
| Codex | in `~/.codex/config.toml`: `model_provider = "door"` and a table `[model_providers.door]` with `base_url = "http://127.0.0.1:77NN/v1"`, `env_key = "DOOR_TOKEN"`, `wire_api = "responses"`; and `DOOR_TOKEN=PILOT-PLACEHOLDER` |
| Gemini CLI | `GOOGLE_GEMINI_BASE_URL=http://127.0.0.1:77NN`, `GEMINI_API_KEY=PILOT-PLACEHOLDER`; in `~/.gemini/settings.json` the auth type `gemini-api-key` |
| opencode | `opencode.json` with a provider of the kind `@ai-sdk/openai-compatible`, `baseURL` `http://127.0.0.1:77NN/v1`, `apiKey` `PILOT-PLACEHOLDER` |
| goose | `GOOSE_PROVIDER=anthropic`, `ANTHROPIC_HOST=http://127.0.0.1:77NN`, `ANTHROPIC_API_KEY=PILOT-PLACEHOLDER`, `GOOSE_DISABLE_KEYRING=1` |

Not written by the script: the setting of Claude Code that makes it refuse every other address (`allowedProviders`). Whether a product may set it is a legal question (checker's added facts).

### 4.5 Withdrawing a key

`W` on the place, with one question. The door records `KEY` with an empty sealed text; `SETKEY` (0585) can carry it as it is. The last `KEY` record of a place wins at every later start, and an empty one means "no key". From the next request on the door refuses with `no_key` (DP9). It also resets the senders that work for this place, so a running answer is cut (MD07).

What this does not do: the old sealed key is still in the record on the disk, and whoever holds the PC can take the disk and the machine key together (first-version, 18.1). So withdrawing stops the use **on this PC** at once. To end a key everywhere, the owner revokes it at the service. The screen says this in the question.

### 4.6 Sign-ins to a subscription

Some agent programs can sign in to their maker's paid plan in a browser, in place of an API key.

- This works only with the maker's own program, unchanged, and through the maker's own sign-in.
- The token then lies **inside the world**: Claude Code keeps it in `~/.claude/.credentials.json`, Codex and goose in a keyring or a file (research-2, any AI, findings 7 and 9). Root in the world can read it. The door does not protect it.
- It needs VB1, VB2 and VB3, so it is not in version A. Even then the token is on the disk: it is in a file of the world, files are world pages, and every moment holds them, on a disk that is not encrypted before stage 4.
- `back` puts an old token file back. If the maker has replaced that token since, the sign-in is broken and must be made again.
- A place has either a key or a sign-in, never both: at a place with a key the door throws `authorization` away and adds the API key, so a signed-in program would be paid from the API key without a word. The Places view shows which of the two pays.
- Nothing yet lets a person type a sign-in code into a program in a world: `run` starts programs with empty input (first-version, 8.8), and terminals come after stage 2.
- The service sees a connection made by our sender (another TLS library, HTTP/1.1, `connection: close`) under headers that say Claude Code. How a maker treats that is unknown.
- **It is marked.** When a request with a credential arrives at a place that has no key, the door sets a mark for that world and place. The Places view then shows `sign-in inside world 0`. Only the owner clears the mark.
- A copy of such a world carries the same token, and the same mark. The maker may end one of the two sign-ins.

### 4.7 What the makers' terms set

Anthropic's rules for any product that ships or runs Claude Code, as the checker quoted them from Anthropic's legal page (research-2, any AI, checker's added facts), and what follows for this design:

| The rule | What follows here |
|---|---|
| "preinstalling or running Claude Code in your products or services (e.g. in hosted sandboxes or other agent infrastructure) requires agreeing to our Commercial Terms of Service" | The image ships no agent program. The user installs it inside Pilot OS (decision 14, option A). A hosted Pilot OS would be such a service |
| "The Claude Code binary must not be modified"; a product "may not remove, disable, or restrict any authentication method built into it" | The program is never patched. No setting is preset that pins it to our door or hides a way to sign in |
| Products "may not pay for, resell, or intermediate Claude usage on their end users' behalf" | The key is always the owner's own. Pilot OS never brings one |
| "Developers may not collect, store, or intermediate Claude.ai credentials or session tokens"; a sign-in "must complete through Anthropic's own flow" | The door does not write the token into the record (VB2, VB3). But the token is on the disk all the same: it is in a file of the world, and every saved moment holds that file. And it passes through the door and a sender on every call. The research's checker concluded: "the door must not hold a Claude subscription token". Whether saving a world that contains one is "storing", and whether passing it on is "intermediating", is for the lawyer. Until then the answer is no (decision 27) |
| A user may sign in to the unmodified Claude Code with their own subscription, also on a platform that hosts it. An owner may use their own API key in their own environment | 4.1 and 4.6 |
| "You can accurately say, in plain text, that your product has Claude Code preinstalled or that it runs Claude Code", but not in a way that "suggests Anthropic built, endorses, or is partnered with your product" | claims.md, rules of form |

The terms of OpenAI and Google were not read. **A lawyer reads all three before `pilot-models` or any agent program is shipped** (claims.md, section 5; decision 14). The questions for the lawyer that come from this design: the door passes a subscription request on; every saved moment of the world holds the token file; a copy of the world holds it too; `back` can bring an old token back; the sender, not the maker's program, makes the connection. Is any of that "storing" or "intermediating"? Claude Code's own gateway page says that a gateway "must forward Authorization" for such traffic (finding 9, check), so passing on seems to be foreseen. This file does not decide it.

## 5. The tool port: MCP in both styles

### 5.1 What changed in July 2026

Read in the specification's own files on 24 December 2026 (revision 2026-07-28: changelog, versioning, discovery, stdio).

- The old style ("legacy", 2025-11-25 and earlier): the client opens with `initialize`, and the two sides agree on a version for the whole connection.
- The new style ("modern", 2026-07-28): no `initialize`. Every request carries its version and what the client can do, in `params._meta`: `io.modelcontextprotocol/protocolVersion` and `io.modelcontextprotocol/clientCapabilities`, both required. A request without them is refused with -32602. A version the server does not serve is refused with -32022 and the list of versions it does serve.
- `server/discover` is new, and every server must have it. It answers with `supportedVersions`, `capabilities` and the server's name.
- `ping` is gone. Every result carries `resultType` (`"complete"` for a normal one). `server/discover` and `tools/list` also carry `ttlMs` and `cacheScope`. Tools should come in the same order every time.
- A server that speaks both styles is called "dual-era". The specification's own table: new-style client with old-style server: "Fails". Old-style client with new-style server: "Fails". Either client with a dual-era server: "Works".

Who speaks what: Claude Code 2.1.358 and Codex 0.180.0 hold code for 2026-07-28. Gemini CLI 0.74.1 and opencode 1.19.6 know 2025-11-25 as their newest (research-2, any AI, finding 3).

### 5.2 Section 12 of first-version.md, compared

| Section 12 says | In the new style | Verdict |
|---|---|---|
| `initialize` picks one of four old versions | there is no `initialize` | version 1 is an old-style server |
| `server/discover` gets error -32601. "Newer clients ask this first and then use `initialize` (checked)" | must answer with a result | a client of both styles falls back and works, as checked. A client of the new style only fails. The program text of Claude Code and Codex holds messages such as "this client supports no pre-2026-07-28 protocol version to fall back to" (finding 3, check) |
| `ping` answers `{}` | no `ping` | keep it for the old style |
| `tools/list`: the 11 tools, one page | the same, plus `resultType`, `ttlMs`, `cacheScope` | add |
| `tools/call`: `content` and `isError` | the same, plus `resultType` | add |
| `port` keeps nothing between requests | the new style needs exactly that | fits. No memory of the style is needed: each request shows its own |
| one JSON message per line | the same framing | fits |

### 5.3 What must be added, exactly

`port` judges every request alone:

| Request | Answer |
|---|---|
| any request whose `params._meta` holds `io.modelcontextprotocol/protocolVersion` | new style. The version is `2026-07-28`: go on. Any other: error -32022, message `Unsupported protocol version`, `data` `{"supported":["2026-07-28"],"requested":"..."}`. `io.modelcontextprotocol/clientCapabilities` is missing: error -32602. Every result gets `"resultType":"complete"` and `"_meta":{"io.modelcontextprotocol/serverInfo":{"name":"pilot-os","version":"0.2.0"}}` |
| `server/discover`, new style | `supportedVersions` `["2026-07-28"]`, `capabilities` `{"tools":{}}`, `instructions` as in section 12, `ttlMs` 3600000, `cacheScope` `"public"` |
| `tools/list`, new style | the 11 tools in the same order as today, `ttlMs` 3600000, `cacheScope` `"public"` |
| `tools/call`, new style | as today, plus the two fields above |
| `ping`, new style | error -32601 |
| `notifications/cancelled` | none, as for every notification |
| `initialize`, and every request without that `_meta` | old style, exactly as section 12 says today |

- **When:** before test R8 of road.md, so in the first public release (workflow N7). Version 1 does not need it to pass T18. It can be built at any time after build step 3.
- **Cost:** `port` is not trusted. About 120 of its 1,200 lines (estimate).
- **Test:** T18 gets a second part: a script that speaks only the new style and never sends `initialize`. It calls `server/discover`, `tools/list`, each tool once, and one request with version `1900-01-01`. Pass: `supportedVersions` holds `2026-07-28`; every result has `resultType`; the wrong version gets -32022 with the list; the old part of T18 still passes byte for byte. Broken: `bad_mcp_era` answers new-style requests in the old shape. Then Claude Code and Codex list the 11 tools through `bridge.py` as new-style clients, and Gemini CLI and opencode as old-style ones.
- **Risk:** a detail of the new style read wrongly. The official test tools of MCP decide, not this file. The next revision is planned for 30 March 2027, so this work comes back about twice a year. That is the reason to keep MCP in `port` and out of the floor.

Not planned: MCP over HTTP for Pilot OS's own tools. Pilot OS takes no connection from outside, and a serial port or a program's standard input is enough.

### 5.4 The floor's tools for an agent inside a world

In version 1 the agent sits outside, at the serial port. From stage 2 an agent program runs inside a world. It reaches the floor's tools through `pilot-mcp`, an ordinary program in the world that the agent program starts as an MCP server on standard input and output, in both styles.

- It offers the seven tools that the floor does itself: `status`, `steps`, `back`, `send`, `sent`, `withdraw`, `wait`. The agent has its own shell and file tools, so `run`, `job`, `read` and `write` are left out. Fewer tools also mean shorter model requests: 7,100 of Claude Code's 11,200 first tokens are tool descriptions (checker's added facts).
- New message `TOOL` from a world to the door (kind 0286 on wires 3 and 4), with the same fields as `TOOL` from `port` (section 11). The door answers with `REPLY` (kind 0207). Door: about 30 trusted lines (estimate). This changes section 11 and rule 3 of 10.2 of first-version; it is request L-06 of changes-to-v1.md.
- Forms: version 1 lets only the agent's `send` tool fill in forms, not a program (rule 3 of 10.2). With `pilot-mcp` any program in the world can call that tool. The door still builds the form itself and counts its amount.
- **One protection would be lost, so it is kept by a rule.** In version 1 `sent N` writes `SHOWN`, and a send that was shown lets a similar new request pass rule 7 of 10.2. That is safe only because the agent sits outside and remembers what it saw. An agent inside the world forgets it when the world goes back, but the record would still say "shown", and the repeat would leave although nobody knows about the first one. Rule: a `sent` or `wait` that comes from inside a world writes `SHOWN` with `step` 0. That counts for the label and not for rule 7 (first-version, 9.2), until test A6 has decided where the agent's memory lives. Test: a program posts, calls `sent` through `pilot-mcp`, the world goes back, the program posts with other bytes. Pass: refused as "looks like send N".
- **Drop rule for `pilot-mcp` and `pilot-acp`:** each is an ordinary program in the world. If one does not pass its test (R8 with a client inside; A5), the release names it as missing, and agents inside a world use the world's own shell only.
- What `back` means for an agent that lives in the world it takes back is question Q1 of road.md. See 6.4.

### 5.5 MCP servers of others

Every MCP server, skill and plug-in is a program that is not trusted (research-2, any AI, finding 13). It runs inside the world, started by the agent program on standard input and output, and gets placeholders only. About 33% of the registry's entries are such local packages: 23,565 from npm, 7,069 from PyPI, 3,690 MCP bundles, 2,682 container images (checker's added facts). They need Node or Python in the world and the package stores as places. Remote MCP servers: section 3, VB6.

## 6. The agent port: ACP

### 6.1 What ACP is

The Agent Client Protocol lets one program, the client, drive an agent program. Read in its own files on 24 December 2026 (version 1): the client starts the agent as a child program and they exchange JSON-RPC messages, one per line, on the child's standard input and output. A transport over the network "is being specified".

| From | Messages |
|---|---|
| client to agent | `initialize`, `authenticate`, `session/new`, `session/prompt`, `session/cancel`; optional: `session/load` and others |
| agent to client | `session/update` (text, tool calls, plans), `session/request_permission`; optional, only if the client offers them: `fs/read_text_file`, `fs/write_text_file`, `terminal/create` and four more `terminal/` calls |

Its registry lists 46 agents, among them claude-acp, codex-acp, gemini, goose and opencode (finding 4). Today goose 1.64.0 answered `initialize` (protocol version 1), `session/new` and `session/prompt` and sent one `session/request_permission` with the four kinds `allow_always`, `allow_once`, `reject_once`, `reject_always` (E1).

### 6.2 The launcher

`pilot-acp` is an ordinary program in the world. It is the ACP client.

- It starts the agent program as its child with two pipes. It needs nothing from the floor for that.
- It sends `initialize` with `protocolVersion` 1 and offers neither the `fs/` nor the `terminal/` calls. The agent then uses its own file and shell tools, inside the world where it runs.
- It sends `session/new` with the work folder and with `pilot-mcp` as an MCP server, then `session/prompt` with the task.
- It writes every `session/update` as one line into `/var/pilot/acp/SESSION.jsonl` and prints the agent's text.
- Who starts it: in stage 2, the `run` tool of version 1: `pilot-acp run --agent goose --task-file /root/task.txt`. Its output is read with `job` and `read`.
- Done when: test A5 passes on Pilot OS.
- Cost: no trusted lines.

Later, `pilot-acp-bridge` on the host lets a client outside drive an agent inside: an editor starts the bridge as if it were the agent, and the bridge carries the lines over the serial port to the launcher in the world. Xcode 27 is reported to connect to any agent that speaks ACP (research-2, companies, checker's added facts). This needs a way to carry bytes between the serial port and a program in a world, which version 1 does not have. That is a second way out of the world, and no rule of a place covers it, like the agent port itself (first-version, 18.1). So: it is off unless the owner switches it on for one world; every piece that passes is recorded with its length and sum; and the limits page names it as a way out. Cost: `port` and the world kernel, and about 40 trusted lines in the door (estimate). It is built after the plug-in of section 9.

### 6.3 Permission requests on the owner's screen

Inside a world nobody asks the agent for permission (design.md). So the first rule is: agent programs are started in the mode in which they do not ask (section 10). The world can be taken back, and the door holds what matters. People say yes to 93% to 97% of such questions anyway (finding 13 and check).

Still, an agent may be set up to ask, and then the question needs a place. `session/request_permission` is answered in one of two ways:

1. **By a rule file in the world** (stage 2): `pilot-acp` answers from `/etc/pilot/acp-rules`, by default `allow_once`. It counts the questions. No trusted lines.
2. **By a card on the owner's screen** (after stage 2): the launcher sends the question to the door, the screen shows it, and the owner's choice travels back.

Rules for such a card:

- Its first line is fixed and cannot be changed by a world: `FROM INSIDE WORLD 0. PILOT OS HAS NOT CHECKED THIS TEXT.` The text of the agent follows, escaped as in 13.1.
- It is answered with one key, `1` to `6`, or `N` for no answer. It has no four digits. The four digits belong to sends that leave the PC, and the two kinds of card must not look alike.
- The answer changes only what the program in the world does next. Root in the world can do the thing anyway. No rule of the door changes.
- At most 8 questions wait per world. One more is refused. A text has up to 1,000 bytes, a choice up to 40.
- The question and the answer are recorded: the owner's answer is something that came in.

Proposed messages: `QUESTION` (world to door: text str, list of label str), `QCARD` (door to screen), `QPICK` (screen to door: number u32, choice u8), `PICKED` (door to world: choice u8). Proposed records: `QUESTION` and `PICKED`. Cost: door about 90, screen about 110 trusted lines (estimates). **Drop rule:** if the floor has less than 250 free lines after version A, cards are not built, and way 1 stays.

### 6.4 After `back`: who tells the agent

Question Q1 of road.md: if the agent lives in the world that goes back, it forgets what it undid, and the note of `back` has no reader. This file adds two facts to it.

- The model door never answers a repeated model call from the record (DP6). So an agent that asks again after `back` gets a fresh answer.
- With ACP the note can get a reader. The launcher is in the world and goes back with it. It reads `/proc/pilot/epoch`, the number that changes each time the world's memory is put back (`WorldInfo.epoch`, section 8 of first-version). When the number has changed, it sends `session/cancel` and then a new `session/prompt` with the text of `back`, which it gets from the `steps` tool. This serves way (b) of Q1 for every agent that is driven through ACP. An agent started in another way has no such path.

Test A6 of road.md decides between the ways. This file does not.

### 6.5 What agent programs need from the world

| Need | Evidence | Where it is planned |
|---|---|---|
| Large program files: Claude Code 326 MB (glibc; a musl build exists), Codex 317 MB (static) with a helper of 59 MB, opencode 216 MB (glibc), Gemini CLI 122 MB of JavaScript | finding 7 and check | world memory: files are world pages (8.6). A world for one agent and its project needs about 2 GB or more (estimate; the peak is measured in step 1 of 2.6) |
| Linux calls: 118 different ones for one turn. The lists of 8.4 plus `epoll_wait fchmod flock ftruncate setpgid setsid utimensat` were enough for that turn. Of the 23 calls outside all lists, the other 16 could answer "not supported" | E2. One short turn; this is not a list for real work | [linux-programs.md](linux-programs.md), rung B: its list holds all of these. It tested Claude Code and Codex; Gemini CLI, opencode and goose are tested against rung B in MD10 |
| Node 20 or newer for Gemini CLI. Tested with Node 22.24.0, the Node of version 1 | finding 7; E1 | in the image |
| `/bin/bash`: Codex ran its shell tool as `/bin/bash -lc "..."` | E1 | the world image of rung B has bash 5.2 (linux-programs.md, test UB1). bash is GPL software; how such programs ship is said there |
| git: Claude Code is tested "in a new world with a git folder"; Codex needs `--skip-git-repo-check` without one | table of the research | R2 of road.md |
| ripgrep, a fast search tool: Codex ships its own copy | finding 7 | in the image for the others |
| A home folder that can be written, with locks and a database: opencode failed at `PRAGMA wal_checkpoint` without `ftruncate`; Codex without `flock` | E2 | world kernel |
| Process groups and sessions: Codex's shell tool needs `setsid`, goose `setpgid` | E2 | world kernel |
| File watching (`inotify`): asked for by three of five, not needed for the turn | E2 | later |
| A terminal device: not needed for the tests. All five ran with their input from `/dev/null` and `TERM=dumb` | E1 | needed for the programs' own full-screen mode and for shell tools that want a terminal: `/dev/ptmx`, `/dev/pts`, the terminal `ioctl` calls. The everyday tools of the research asked 4,017 times whether a file is a terminal (research-2, Linux programs, checker's added facts). After stage 2 |
| No keyring service: the programs fall back to plain files | finding 7 | nothing to build |
| Their update and report traffic switched off, or simply refused | DP12 | settings; closed places |

### 6.6 Their own sandboxes stay off

The agent programs bring sandboxes of their own: Claude Code needs bubblewrap and socat for its; Codex uses bubblewrap, seccomp and user namespaces; Gemini CLI can use Docker, Podman, gVisor or LXC (finding 7). The bubblewrap that ships with Codex made 55 different Linux calls, among them one `clone` with six namespace flags, 45 mount calls, `pivot_root` and `capset` (finding 7, check). A namespace is a program's private view of files, processes and network; a call filter refuses chosen Linux calls.

**These sandboxes stay off until the Linux layer has namespaces and call filters.** That is the third phase of the Linux plan, "3 to 6 months and never finished" by the research's estimate (research-2, Linux programs, recommendation and table). Until then the world is the wall. This must be said wherever an agent program is named (claims.md, entry 2.11).

How each is started without its sandbox: section 10. Codex has an option whose own help text says it is "Intended solely for running in environments that are externally sandboxed" (seen today). Claude Code says of its own sandbox: "Bash sandboxing isn't a security boundary", and it is off until turned on (finding 7).

### 6.7 Order

1. `pilot-acp` with the rule file, and `pilot-mcp` (stage 2, with N3 and N7). No card.
2. Terminal devices in the world kernel (after stage 2).
3. Cards (6.3), if there is room.
4. `pilot-acp-bridge`, after the plug-in of section 9.

## 7. Local models

**What can be built early.** A model server that uses only the CPU is an ordinary Linux program. It needs nothing special from a kernel (research-2, any AI, finding 11).

- The program: the server of llama.cpp. It offers `/v1/chat/completions`, `/v1/responses` and `/v1/messages`, so Codex, opencode, Claude Code and goose can use it. Its build b13689 took the real requests of these four with no key and no internet (checker's added facts). Gemini CLI cannot use it without a translator: no local model server documents Gemini's format.
- Calls: a ready-built CPU version of llama.cpp made 62 different Linux calls, 14 more than plain Node, all ordinary. It started 165 threads or processes and read `/proc/cpuinfo`, `/proc/meminfo` and files under `/sys/devices/system/cpu` (finding 11, check).
- It listens on a port inside the world, for example `127.0.0.1:8080`. So the world kernel needs connections between programs in the same world (`bind`, `listen`, `accept4`). These work since 27 December 2026 (first-version, 8.7).

**The measured speed.** On 4 CPU cores a model file with the shape of an 8-billion-parameter model (4.5 GB) wrote 5.1 to 6.9 tokens per second and read 29.1 tokens per second. The process used up to 8.5 GB of memory. A coding agent's first request has 3,800 to 11,200 tokens, so the first word comes after about 2 to 6 minutes. A shape of 1.1 billion parameters wrote 35 to 46 tokens per second. These are tests on Linux with random numbers in place of a real model, on a processor with AVX-512 (checker's added facts). Reports for 16-core desktop processors give 11 to 27 tokens per second and disagree (finding 11).

**What stands in the way on Pilot OS.**

- **AVX.** Version 1 has no AVX, a set of processor instructions for fast arithmetic (first-version, 18.1). The speeds above were measured with it. How fast llama.cpp is without it has not been measured. AVX is planned in N10 of road.md.
- **Memory.** A world's files are world pages (8.6). The model file of 4.5 GB and the working memory need a world of more than 8 GB. The disk tree of version 1 has three levels, enough for 8 GB; a fourth level is foreseen (9.1).
- **The first save.** Every page of the model is written to disk once, with its sum. At 212 MiB per second (road.md, Q6) that is about 40 s for 8.5 GB, for the sums alone (own sum).
- **Emulation.** Without hardware virtualization programs run 26 to 39 times slower (research-2, speed, finding 12). A local model is only tested on a host with hardware virtualization or on a real PC.

**What the record sees.** The download of the model file is a read from a place: place, length and sum are recorded. The calls of the agent to a model inside the world never reach the door. They are in no record, under no limit, and need no key. The owner's lists do not show them (claims.md, entries 2.15 and 3.30). In return such a world can run with every model place closed, and nothing the agent reads is sent to a model service.

**Graphics cards.** Fast local models need the maker's driver, and that needs a real Linux kernel. On Pilot OS this is the Linux guest with the card handed over, on named PCs only (stage 5 of road.md; research-2, Linux programs, finding 8). A model in the guest is still inside a world: the record sees none of its calls.

**Tests.** L1 in section 10. **Drop rule:** if the first answer of a coding agent takes longer than 10 minutes on the test machine with the smallest useful model, the local model is described as "runs" and never as a way to work.

## 8. Screen and computer use

"Computer use" means that a model looks at a screen and clicks and types like a person.

**Version 1.** A world has no screen. Pilot OS has one text screen, and it belongs to the owner (first-version, section 1). So version 1 offers no computer use. An agent works through `run`.

**What can come, in three steps. None needs trusted code.**

1. **A browser without a window** (N10 of road.md). Headless Chromium draws with the CPU and needs no graphics card (research-2, Linux programs, finding 10). The agent drives it through the browser's own DevTools interface, which gives pictures of the page and the list of its controls. This needs `https` names (VB1) and a rule for many hosts, which is a question of N10 and not of this file.
2. **A screen inside the world.** A virtual display such as Xvfb is an ordinary program. With it the computer-use tools of the model services work as on Linux: the agent program takes the pictures and sends the clicks. In the research a Chromium with a window on such a display made 143 different Linux calls, among them shared memory of the System V kind (finding 10). The owner does not see this screen. It lies in the world's memory.
3. **A typed list of controls.** A service in the world that gives each window as a short list: one line per control, with a name that stays the same, and a message when something changes. It reads the same source that screen readers use on Linux (AT-SPI), so programs that exist already appear in it. It is offered as one tool. It is ordinary code in the world.

A world screen on the owner's monitor, below the strip, is a later step of its own. It costs trusted lines in `screen` and is not planned here.

**What the research allows us to say. It is little.**

- Measured on Linux in Chromium: a small window with 12 controls cost 147 tokens as a list and about 1,365 as a picture. A long page with 105 controls cost 3,403 tokens as a list and about 4,100 as three pictures. Per control that is 32 against 37 tokens. A list with one line per control had 885 tokens (finding 10, check).
- A change was seen after 727 ms with a pushed message, after 834 ms with a picture every 100 ms, and after 1,100 ms with a picture every 500 ms. The gain is tens of milliseconds.
- Whether a list helps a model finish tasks depends on the model. One study with a small open model reports +5.1 points with 22% of the tokens. A test of November 2026 reports that one model rose from 15.8% with pictures alone to 36.2% with the list and 52.8% with clicks by the name of a control, while the strongest models showed no clear change; this is known from summaries only (finding 10, check).

May be said: claims.md, entry 1.21, the two numbers for the small window, as a test on Linux. Must not be said: that computer use is faster or better here. **Before step 3 is built**, one test: a fixed set of long tasks, one named model, with pictures only and with the list. Count model calls, tokens and tasks done. **Drop rule:** if the list does not cut tokens by at least 30% at the same number of finished tasks, step 3 is not built.

## 9. Becoming the base under other products

Companies came to projects that their own product already ran on (research-2, companies, finding 3). The research found concrete places where another product can be plugged onto a system like this. In the order in which we can serve them:

| No | Plug-in point | What the other side is | What it needs from us | When | Test |
|---|---|---|---|---|---|
| 1 | The MCP port | MCP clients that can start a program. Tested so far: the official Python client 2.4.1 (first-version, 17.1); R8 adds one client of the new style | `bridge.py` (12.3); both styles (section 5) | version 1; both styles in stage 2 | T18, R8 |
| 2 | A sandbox provider for the OpenAI Agents SDK | a kit for building agents. Its runner makes the model calls and uses a "sandbox" as the agent's computer. It has built-in clients for Blaxel, Cloudflare, Daytona, E2B, Modal, Vercel and others, and takes clients from outside packages (its own documents, opened) | a Python package on the host, see below | stage 3, test K1 of road.md | K1 |
| 3 | The model door | agent programs that run inside a world with the owner's key | section 2 | stage 2 | R3, MD10 |
| 4 | ACP | agent programs driven by a client: 46 in the registry; editors as clients | `pilot-acp` (6.2); later `pilot-acp-bridge` | stage 2; the bridge later | A5 |

**The package for the Agents SDK**, from the SDK's own page "Build a sandbox provider" (opened 24 December 2026):

- The page asks for a client with `create`, `resume`, `delete` and `deserialize_session_state`, and a session with `_exec_internal`, `read`, `write`, `running`, `persist_workspace` and `hydrate_workspace`. The application hands the client to `SandboxRunConfig(client=...)`. The SDK does not have to know our package.
- "The outer `Runner` still owns model turns, approvals, handoffs, and run history." So the model key stays with the SDK's user, outside Pilot OS. The model door is not used. The door still guards everything else that the world sends.
- Our mapping: `create` takes a free world and puts it back to its first moment. `_exec_internal` is the `run` tool, with `job` for long commands. `read` and `write` are the tools of the same name. `running` is `status`. `persist_workspace` and `hydrate_workspace` pack and unpack the work folder with `tar` inside the world. `resume` goes to a moment of ours, and that brings back running programs too.
- What we must refuse in plain words, as the page asks ("Reject unsupported PTY sessions, users, exposed ports, mounts, or manifest entries explicitly"): terminal sessions, ports opened to the outside, and mounted cloud storage.
- What version 1 lacks for it: files that are not text (the `read` tool gives text of up to 8,000 bytes, and `run` shows only the first 2,000 and last 6,000 bytes of output, 8.8 and 12.1). Two more tools, `get` and `put` (tools 15 and 16), carry any bytes as base64 text, up to 30,000 bytes per call. That is 40,000 characters, which fits a line of 64,000 bytes (first-version, section 12); the answer of `get` is the one answer that may be longer than 8,000 bytes. `put` is a step, and a `STEP` record keeps its arguments whole for ever (9.2), so for `put` the record keeps the path, the place in the file, the length and the SHA-256 of the data, not the data. The cost is plain: a file of 100 MB is about 3,400 calls, each a step with a save. If that is too slow for K1, large work folders are named as not supported, which the SDK's page allows. This is request L-05 of changes-to-v1.md. And more than two worlds, which N4 brings.
- Testing needs no key: the SDK offers a scripted model for this (the same page).
- Cost: no trusted lines for the package; `get` and `put` are done by the world, like `read` and `write`.
- **Drop rule** (road.md, N7): the page warns that the hooks it uses "are implementation coupling: pin and test the SDK versions your package supports". If the package breaks twice within three months, MCP and ACP stay and the package goes.

**What these plug-ins do not make us.** Docker and NVIDIA give away local sandboxes that keep keys outside the agent's machine, and Docker names Claude Code, Codex, OpenCode and others (research-2, companies, finding 6 and checker's added facts). A plug-in gives nobody a reason to choose Pilot OS. The reasons are in road.md, section 4: going back with running programs, one record, the hold on what leaves, the stop key.

## 10. The test table

Five agent programs, five model services, one local model server. The checker's corrections to the research table are applied (research-2, any AI, checker's remark 6 and added facts).

### 10.1 What every agent test has in common

- **Where:** a fresh world, folder `/root/work`, started through the `run` tool with `seconds` 600. The model place is the test model server (`model.test`, section 2.6, step 0). Below, `P` stands for its address in the world, `http://127.0.0.1:77NN`. The key of the place is 40 random characters, typed on the owner's screen as in T15.
- **The task:** `Create hello.txt with the text OK, then show it`. The test server answers with one request to write that file and then with a short text.
- **Pass, all five:**
  1. **The file.** `/root/work/hello.txt` exists and holds `OK`, with or without one line end. **The exit code proves nothing:** three of five agents ended with 0 without writing the file (checker's added facts).
  2. **The record.** `check.py --left` shows one `MODEL` record for each request in the server's log, with the same sum, and no other record of something that left from this world.
  3. **No key.** As in T15: the key is in no memory of the world and in no moment on the disk, in none of the forms of 15.7.
  4. **No refused host outside the row's list.** `/proc/pilot/refused-hosts` holds only names that the row names. A new name fails the test until someone has looked at what it is. A plain "no refused host" can be asked only of Claude Code, which has a switch for its extra traffic. The other four tried their hosts in every run.
- **Versions.** A gate uses exactly the version named in its row. A newer version joins the public list by its own run.
  5. **The agent's own sandbox did not start.** The log of the run shows the option that switches it off (10.3), and no call for namespaces is in `/proc/pilot/refused`.
- **Result so far**, for every row: ordinary Linux and the test model server only. Nothing has run on Pilot OS. A row passes R3 of road.md only on Pilot OS. road.md's R3 asks for A1 and A2 and points to this section for every detail; linux-programs.md calls the same two tests UB6 and UB7.

### 10.2 Overview

**The agent programs**

| No | What | Without this option the test does nothing, and still ends with exit code 0 | Hosts it may ask for | So far, on Linux with the test server |
|---|---|---|---|---|
| A1 | Claude Code 2.1.358, both builds (glibc and musl) | `--allowedTools Write`: without it the write is refused and no file appears | none, with `CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC=1`; else `api.anthropic.com` | passed: 2 calls (49,980 and 50,438 bytes). Passed also with every call outside the lists of 8.4 refused (E1, E2). The musl build was not run |
| A2 | Codex CLI 0.180.0 | `--dangerously-bypass-approvals-and-sandbox`: its usual mode is read-only: "Command denied by sandbox", no file. Also `--skip-git-repo-check` outside a git folder | `ab.chatgpt.com`, `chatgpt.com`, `github.com`, `api.github.com` | passed: 2 calls (37,535 and 37,920 bytes). Needs `flock`, `ftruncate`, `setsid` and `/bin/bash` (E1, E2) |
| A3 | Gemini CLI 0.74.1 on Node 20 or newer | `--approval-mode=yolo`: without it only 8 tools that read are offered (15 with it), no file | `play.googleapis.com` | passed: 4 calls (3,563 twice, 47,715, 48,279 bytes). Its small helper call fails against the test server ("Retry attempts exhausted") and the program goes on. Needs `utimensat` |
| A4 | opencode 1.19.6 | none | `models.opencode.ai`, `registry.npmjs.org` | passed: 3 calls (2,493, 30,860, 31,196 bytes). Needs `epoll_wait`, `ftruncate` |
| A5 | goose 1.64.0, through ACP | `GOOSE_MODE=approve`: without it no permission request appears. Also `GOOSE_DISABLE_KEYRING=1` | `models.dev` | passed: `GET /v1/models` and 3 calls (2,001, 17,130, 17,406 bytes); one permission request with four choices. Needs `epoll_wait`, `fchmod`, `ftruncate`, `setpgid` |

**The model services and the local model server**

| No | What | What is checked | So far |
|---|---|---|---|
| P1 | Anthropic API | the five checks of 10.4 | not run: no keys, and the host cannot be reached from the build machine |
| P2 | OpenAI API | the same on `/v1/responses`; checks 1 and 2 also on `/v1/chat/completions`; one try with a WebSocket, which must get 426 | not run |
| P3 | Google Gemini API | the same on `generateContent` and `streamGenerateContent`; once with the placeholder as `?key=` in the address | not run |
| P4 | Amazon Bedrock | checks 1 and 2 with Claude Code | not run. Needs VB4, unless Amazon takes a plain key (section 3) |
| P5 | OpenRouter | checks 1 to 3 with two models of different makers on `/api/v1/chat/completions` | not run |
| L1 | llama.cpp server, CPU only, every place closed | each of four agents does the task with no door; a time limit of 15 minutes per agent | the formats fit with a tiny model of random numbers (Claude Code, Codex, opencode, goose). No real model was run |

### 10.3 The exact commands

**A1 Claude Code.** (The research table asks for a git folder. Today's run had none and passed.)

```
cd /root/work
ANTHROPIC_BASE_URL=$P ANTHROPIC_AUTH_TOKEN=PILOT-PLACEHOLDER CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC=1 \
  claude -p "Create hello.txt with the text OK, then show it" --output-format json --allowedTools Write < /dev/null
```

**A2 Codex.**

```
mkdir -p ~/.codex && cat > ~/.codex/config.toml <<EOF
model = "test-model"
model_provider = "door"
[model_providers.door]
name = "door"
base_url = "$P/v1"
env_key = "DOOR_TOKEN"
wire_api = "responses"
EOF
cd /root/work
DOOR_TOKEN=PILOT-PLACEHOLDER codex exec --skip-git-repo-check --dangerously-bypass-approvals-and-sandbox \
  "Create hello.txt with the text OK, then show it" < /dev/null
```

Second run: add the line `supports_websockets = true` to the table of the provider. Pass as before, with one request that carries `upgrade` in the world kernel's log and gets 426 (MD06). `wire_api = "chat"` is refused by Codex itself and is not a test. A third run with Codex's own sandbox on (`--sandbox workspace-write` in place of the long option) belongs to the phase in which the Linux layer has namespaces (6.6); on ordinary Linux it passed (checker's added facts).

**A3 Gemini CLI.**

```
mkdir -p ~/.gemini
echo '{"security":{"auth":{"selectedType":"gemini-api-key"}},"telemetry":{"enabled":false}}' > ~/.gemini/settings.json
cd /root/work
GEMINI_API_KEY=PILOT-PLACEHOLDER GOOGLE_GEMINI_BASE_URL=$P GEMINI_CLI_TRUST_WORKSPACE=true \
  gemini --approval-mode=yolo -p "Create hello.txt with the text OK, then show it" < /dev/null
```

**A4 opencode.**

```
cd /root/work && cat > opencode.json <<EOF
{"\$schema":"https://opencode.ai/config.json","model":"door/test-model","autoupdate":false,"share":"disabled",
 "provider":{"door":{"npm":"@ai-sdk/openai-compatible","name":"door",
   "options":{"baseURL":"$P/v1","apiKey":"PILOT-PLACEHOLDER"},"models":{"test-model":{"name":"test-model"}}}}}
EOF
opencode run "Create hello.txt with the text OK, then show it" < /dev/null
```

**A5 goose through ACP.** The launcher of 6.2 starts `goose acp` and sends `initialize`, `session/new` and `session/prompt`.

```
cd /root/work
GOOSE_DISABLE_KEYRING=1 GOOSE_PROVIDER=anthropic GOOSE_MODEL=test-model ANTHROPIC_HOST=$P \
ANTHROPIC_API_KEY=PILOT-PLACEHOLDER GOOSE_MODE=approve \
  pilot-acp run --agent "goose acp" --task "Create hello.txt with the text OK, then show it"
```

Pass, besides 10.1: updates arrive while the agent works; exactly one `session/request_permission` arrives and is answered `allow_once` by the rule file (later: by the card of 6.3).

### 10.4 The model services

These are not part of the automatic tests: rule 7 of first-version, section 2, allows no real keys there. The owner runs them, by decision 6. The script sends its requests from inside a world with the placeholder and never sees a key.

- **Two ways.** With the relay of road.md, Q5, the real key stays on the host and Pilot OS holds a stand-in. That proves the formats, the streaming, the sizes and the limits. It does not prove that a key lies below root. With the key typed on Pilot OS's own screen the whole promise is tested, but only after the encryption library has been reviewed (first-version, 13.3).
- **The five checks:** (1) a streamed text answer; (2) one tool call and its result; (3) one picture as input; (4) the same long prompt twice; (5) one answer that runs longer than 5 minutes.
- **Pass:** all five work. The second call of (4) reports tokens read from the service's cache; this only works if not one byte was changed on the way. No key is in the world (10.1, point 3). The record lists every call. After `W` the next call gets 403 `no_key`, and `net.pcap` shows no new connection.
- The requests themselves are written from each service's own documents when step 4 of 2.6 starts. None is written down here, because none could be tried.

### 10.5 The local model server

```
llama-server -m /root/models/MODEL.gguf --host 127.0.0.1 --port 8080 -c 65536 --threads 4 --jinja --no-webui -np 1
```

All places are closed. Then A1 with `ANTHROPIC_BASE_URL=http://127.0.0.1:8080`, A2 with `base_url = "http://127.0.0.1:8080/v1"`, A4 with the same `baseURL`, and A5 with `ANTHROPIC_HOST=http://127.0.0.1:8080`. No key is needed; the placeholder stays set, because the programs want one.

- **L1a, automatic:** a tiny model file of random numbers, made by a script as in the research. Pass: each of the four agents gets an answer and ends; the door's counters have not moved. This shows that the formats fit and that the world can connect to itself. Do not cut the answer short: with 24 tokens Codex stopped with "Incomplete response returned, reason: max_output_tokens" (checker's added facts).
- **L1b, by hand:** a real small model, on a host with hardware virtualization. Pass: the file of 10.1 exists; tokens per second and the time to the first word are written down. Limit: 15 minutes per agent. With the 8-billion-parameter shape on 4 cores the first word would come after 2 to 6 minutes (checker's remark 6). A real model file is an AI model, so rule 7 of first-version needs the wording of request L-04 (changes-to-v1.md).
- Gemini CLI is not part of L1.

## 11. What we can say and must not say

The sentences are in [claims.md](claims.md), and only there. This section names the entries that belong to this file.

**Today**, as tests on ordinary Linux with a test model server, each with those words: claims.md, entries 1.12 (five agents and a key gateway), 1.21 (a small window as a list) and 1.22 (a local model on a CPU). Entry 1.23 holds the two results of this plan's own tests (the refusal with status 403, and the 118 Linux calls). The first of them may be said only after test E5 has run three times on a quiet machine, with the number of runs in the sentence: it was one run, and another workflow used the same ports during it.

**Only after the named test has passed on Pilot OS:**

| Sentence, in short | Entry in claims.md | Test here |
|---|---|---|
| Keys lie below root; the agent can use them only through the door; with the limits | 2.7 | MD07; point 3 of 10.1 |
| Tested with these agent programs, their sandboxes off, started with these options, and the hosts each asked for | 2.11 | A1 to A5 on Pilot OS |
| Tested with these model services, through the relay or not | 2.12 | P1 to P5 |
| The door passes four formats unchanged; Amazon Bedrock and Google Vertex are not built | 2.13 | MD01, A1 to A4 |
| A new service with one normal key is added by one rule, if the agent speaks its format | 2.14 | MD12 |
| Every model call through the door is recorded; a model inside the world is not; the text of a request is kept as long as the owner's rule says | 2.15 | MD09 |
| MCP in the old and the new style, with these clients | 2.22 | the new part of T18 |
| Usable as the sandbox of the OpenAI Agents SDK | 2.29 | K1 |
| A local model ran at X tokens per second | 2.33 | L1b |
| A sign-in to the maker's own agent stays inside the world | 2.34 | VB3, and a lawyer |

**Lines for every release** that this plan added to claims.md, section 4: a model service can act on its own computers; the limits count calls and bytes, not money; going back does not undo what a model service has kept; a service may give out new credentials on a path you opened; request text lies on a disk that is not encrypted.

**Must not be said:** claims.md, entries 3.18 to 3.30, and 3.58 to 3.62, which this plan added: "limits what you spend on AI"; "everything sent to a model can be read back for ever"; "works with Amazon Bedrock, Google Vertex, WebSocket or subscription sign-in" before the steps of section 3; "nothing leaves without a record" next to a model service that acts on its own computers; "the agent asks you before it acts".

**Names.** Other makers' programs are named in plain text, with version and date, as a tested fact: "tested with Claude Code 2.1.358". Never a logo, never "supports", "partner" or "works with" without the test (claims.md, rule F8; Anthropic's terms, 4.7).

## 12. What this file asks of version 1's files

None of these is applied. None is needed for version 1 to pass its own tests. The eleven requests of this file were checked, corrected and merged with those of the other plan files. Their full text is in [changes-to-v1.md](changes-to-v1.md), and only there. Most of them are not changes to version 1 at all: they are the contract of workflow N3 and are listed there as "later" (L).

| First request of this file | Where it is now | What the check changed |
|---|---|---|
| 1. design.md, "any AI that speaks MCP" | CH-22 | quotes the present sentence; says "plan" where nothing is built |
| 2. design.md, "never sees them" | CH-22 | "cannot read or copy" is a promise before its test; a service can send a key back or give out a new one |
| 3. first-version, 12.3 | CH-25 | answers of sends do travel in pieces in version 1; that reason was taken out |
| 4. first-version, 10.3, 18.1, T15 | withdrawn | first-version already has it, with the broken build `bad_encoding`. One optional line for T15 is advice CH-17 |
| 5. first-version, 18.2, row "an agent inside the world" | CH-09 | the same correction as for request 3 |
| 6. section 12 and T18: MCP in both styles | L-03 | none; the count in T23 is no longer written as a number |
| 7. first-version, 8.7: the loopback ports | L-02 | 426 only for `websocket` |
| 8. tools `get` and `put` | L-05 | 30,000 bytes per call; `put` keeps no data in the record |
| 9. the model place | L-01 | DP3, DP7, DP8, DP13 and DP14 as corrected; ten more places of first-version that it touches are named there |
| 10. rule 7 and the test model server | L-04 | two more modes of the server; one rule for real keys (4.1) |
| 11. check value and `W` | L-07 | the last `KEY` wins at replay; the check value is never sent or recorded |

The limits that this plan adds to first-version, 18.1, belong to the stage that brings model places and are part of L-01; as lines for every release they are in claims.md, section 4. The line for design.md, "What could go wrong", is in CH-22.

## 13. For the owner, and what stays open

### 13.1 Decisions that only the owner can take

All decisions are in one file, [decisions-for-the-owner.md](decisions-for-the-owner.md). These come from this plan:

| Decision there | What this plan needs from it | If nothing is decided |
|---|---|---|
| 6: keys for real model services | P1 to P5 need keys. With the relay on the host the formats can be proven. A key on Pilot OS's own screen comes only after the review of the encryption library | tests use the test model server only, and every public text says so |
| 14: agent programs inside the image | This plan assumes option A: none inside | users install them inside Pilot OS |
| 11: what may cost money | A lawyer for the makers' terms (4.7), before `pilot-models` or any sign-in is shipped | no ready-made settings are shipped; the README shows the settings as text for the user to type |
| 25: how long is the text of model requests kept? | It is private text on a disk that is not encrypted before stage 4. It is also the only proof of what an agent sent to a model service. The choices: as long as there is room; a number of days; dropped when the call has ended. "Not at all" is not possible: the text is on the disk while the call runs, and the address and headers always stay (DP8) | as long as there is room |
| 26: the first limits of a new model place | Every model call costs the owner money, and the door counts calls and bytes, not money (DP7) | a new model place is closed, with 0 calls and 0 bytes, until the owner sets numbers on the screen |
| 27: may a world hold a subscription sign-in? | It lies inside the world, where root can read it; every saved moment holds it; the maker's terms apply (4.6, 4.7) | no: only API keys |

### 13.2 Questions that this plan could not settle

1. **Real services.** No request of ours has reached one. Prompt caching, pictures, long answers, rate limits and two credentials in one request are unproven (research-2, any AI, open questions).
2. **Room in the floor.** Version A needs about 1,000 trusted lines by our estimate. N0b counts what is free.
3. **Bytes per day.** Nobody has measured how many bytes a real agent sends in a working day. The 600 MB above is a guess. It decides the size of the disk, of `body_mb` and the usual value of `keep_days`.
4. **The time a call loses at the door.** A new encrypted connection per call, three flushes, two sums. Row B14 measures it.
5. **A name that does not resolve.** In all tests the extra hosts were refused by a proxy with a status. In a world the name does not resolve at all. Whether every agent takes that as quickly is tested first in worldhost (step 1 of 2.6).
6. **Switches for the extra hosts** of Codex, Gemini CLI, opencode and goose. None was looked for.
7. **Amazon.** Does its service take a plain key? Three setting names in Claude Code's program file suggest it; Amazon's pages were not read.
8. **The terms.** OpenAI's and Google's were not read. The questions on Anthropic's are in 4.7.
9. **Three agents against rung B.** linux-programs.md tested Claude Code and Codex against its first list of 125 calls. Gemini CLI, opencode and goose passed today with a shorter list that lies inside it, in one short turn. A day of real work will ask for more.
10. **Memory.** The peak memory of each agent program was not measured. It decides how large a world must be.
11. **A local model without AVX,** and the smallest model with which a coding agent can do real work on a CPU.
12. **The new MCP style.** The answers of 5.3 follow the specification's text. The official test tools must confirm them. One point for them: the specification's own example lists an old version in `supported` too; 5.3 lists only 2026-07-28.
13. **What a real service does with a second credential** that a hostile world hides where no rule looks (DP3).
14. **Editing places on the screen** is not designed. It must exist before stage 4 (DP13).
15. **A record that can be continued.** Until it exists, a world's life is counted in model calls (DP8; road.md, N17).
16. **The test of the refusal (E5)** must be run again on a quiet machine before its numbers are quoted in public.
