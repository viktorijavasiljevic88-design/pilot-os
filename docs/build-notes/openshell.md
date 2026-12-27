# Build notes: the door as an add-on for OpenShell (N19)

Written on 27 December 2026. The program is in [openshell/](../../openshell/README.md); that page says how to use it.
The plan for it is N19 in [../next/road.md](../next/road.md).

## 0. Read this first

1. **It works with the released OpenShell.** One agent in a sandbox, one small bank, one owner: the bank gets nothing
   before the four digits, and afterwards exactly the request of the card, once. `tests/with_openshell.py` plays that and
   more: 16 checks, all passed.
2. **Two versions were tried:** 0.1.12 whole, and 0.1.14 with the Docker driver of 0.1.12. In the releases 0.1.13 and
   0.1.14 the driver is not included; its source has moved to another repository.
3. **The interface is the new one, `HttpHooks`.** Its files are the same in 0.1.12 and 0.1.14. OpenShell says that it will still change.
4. **Nobody outside has used it or looked at it.** No real AI agent was in the sandbox, only small programs and `git`.
5. It is not part of the trusted floor and not in any image. So its libraries (gRPC, 104 crates) do not touch the
   limits of the contract.

## 1. How it talks with OpenShell

| What happens | What the door does |
|---|---|
| A policy is set | `ValidateConfig`: it reads the `config`, and an error in it comes back in words |
| A request comes. OpenShell shows address, headers and the program that asks | It builds the text of the card. What cannot be shown is refused here |
| | A read without a body goes on at once, if the rules say so |
| OpenShell sends the whole body | `checks::may_send` decides, as in version 1. What waits is written to the disk first |
| It waits | The call stays open for up to 20 seconds. OpenShell allows 30 at most. Then `deny` with `held_as_7_...` |
| The owner says yes | `leaves` goes into the record and onto the disk, and then the answer is `unchanged` |
| The answer of the server comes | It goes through piece by piece, unchanged. The record gets its status, size and sum |
| The door is not there | OpenShell refuses everything for these hosts (`fail_closed`, and nothing else is possible with `HttpHooks`) |

The yes belongs to the bytes, not to the connection. When the agent repeats the same request within 10 minutes, it goes through once.

**What is different from the door of version 1.** It keeps no answers to give them out again, because OpenShell can only pass on or refuse.
So a repeat of something done is refused with its number and status. What looks like an older send waits instead of being refused.
It has no keys: OpenShell adds them after it. And it does not know what the agent has read before, so there is no rule about that.

## 2. What was tried by hand

With OpenShell 0.1.14 as above, on 27 December 2026.

| What | What came out |
|---|---|
| `git clone`, `git fetch` | go without a question, with `reads: ["/git-upload-pack"]` |
| `git push` | waits. The card says in words which branch goes from where to where. After the yes the branch is there |
| the owner says no, or is slow | git says `403` and nothing else. The same push again goes through after the yes |
| `git push --force` to an older commit | the card shows it like any other push. Whoever wants to know compares the two commits |
| a push of 2 MB | git sends an empty request first, so the owner is asked twice. The card shows 400 of 85,646 rows and says so |
| a push of 5 MB | refused: OpenShell shows a middleware 4 MiB at most |
| a server with HTTPS | the same, and the card says `https://` |
| headers | see below |
| addresses | `/a%3Ab` stands on the card as `/a:b`, `/a%26b` as `/a&b`. All others that we tried stand there as they leave: `%20`, `%3F`, `%7C`, `%C3%AB`, `%2526`. `/x/../b` leaves as `/b`, and `/a;x=1` as `/a`. `%2F` is refused by OpenShell |
| a body in pieces | arrives whole, with its length. With a trailer it is refused |
| a packed body (`content-encoding`) | refused, with a word that tells the agent to send it plain |
| a WebSocket | refused by the add-on, or by OpenShell itself where the policy does not allow it. The server gets nothing |
| the gateway is started while the add-on is not there | it does not start, and its message names the add-on |
| only the file of the example in `~/.config/openshell/gateway.d`, and no `gateway.toml` | the gateway takes it. `openshell-gateway config preflight` says so |

**Headers that the server gets and the card does not show:** `authorization`, `cookie`, `proxy-authorization`, `keep-alive`,
`x-amz-...`, `x-openshell-credential...`. OpenShell shows them to no middleware. A header that the agent hides with
`connection: close, x-hop` does not leave. So an agent can send a note in `cookie`, and the owner does not see it. The page of the
add-on and every card say so.

## 3. What went wrong on the way

- **A read could wait with half a card.** With `read: hold`, a packed body stayed hidden, and the card did not say it. Now nothing waits
  that the owner cannot see. Found while reading the code again; the test was missing.
- A repeat was called settled when the owner said yes. It is settled when it leaves: between the two, a third one came through. The random days found it.
- Another sandbox could repeat a request that had been on its way for minutes. Now it counts as unclear after 5 seconds, for all.
- The broken build `bad_early` writes the record too late. Nobody noticed it at first, because the next call wrote the lines. Now it waits
  half a second, and the test looks at once.
- The program said "listens" before it did.

## 4. Numbers

This machine, a small bank in Python, 300 requests each, twice. No question was asked. We measured by hand; the script is not in the repository.

| | without the add-on | with it |
|---|---|---|
| a read on a new connection | 5.2 to 5.4 ms | 6.8 to 6.9 ms |
| a read on one connection | 44.0 ms | 47.7 to 47.9 ms |
| a send within the limit, written to the disk before it leaves | 44.0 ms | 48.0 ms |

The 44 ms come from the bank and the way it writes its answers. The add-on costs 2 to 4 ms. The program has 2,416 lines of our own and is 2.6 MB large.

## 5. How to run the trial

```
cd openshell
cargo test                  28 tests, about 20 s
python3 tests/broken.py     7 builds in which one protection is missing, about 1 minute
cargo build --release
python3 tests/with_openshell.py --openshell FOLDER     needs Docker 28 or later, about 30 s
```

FOLDER has `openshell`, `openshell-gateway` and, if it is not installed elsewhere, `openshell-driver-docker`.

OpenShell takes its two images from quay.io. Where that is not possible, build them from the released programs, as its own Dockerfiles do: `openshell-sandbox`
alone in an empty image, and `openshell-supervisor` on `gcr.io/distroless/base-nossl-debian13`. Then give their names:

```
    --driver 'supervisor_image = "localhost/openshell/supervisor:0.1.12"' \
    --driver 'sandbox_runtime_image = "localhost/openshell/sandbox:0.1.12"' \
    --driver 'image_pull_policy = "if_not_present"'
```

So it was done here. The programs came from the releases on GitHub, and their sums were right.

## 6. Open

- TLS between OpenShell and the add-on, and the check of its token. Until then both have to be on one computer.
- Docker Desktop, Podman, Kubernetes, macOS, Windows: not tried.
- A real agent, for example Claude Code, in the sandbox.
- A key that OpenShell adds (a "provider"), and any real server: GitHub, a bank. The examples were tried against servers on
  the same computer, with the address replaced.
- A program for the desktop that shows the cards. Today it is a terminal.
- The licence.
