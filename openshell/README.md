# pilot-door: ask me before my agent sends

An add-on for [OpenShell](https://github.com/ai-openshell/openshell), NVIDIA's open-source sandbox for AI agents.

OpenShell decides which servers an agent may reach. This add-on asks you before the agent sends something to one of them:

- **Reading goes on.** A `GET` without a body leaves at once.
- **Sending waits.** For a `POST`, a `PUT`, a `DELETE` and everything else you see the request in your terminal. Below its last row stand four digits. When you type them, exactly this request leaves, and only once.
- **Nothing twice by accident.** If the server takes a payment and gives no answer, the same request does not leave again without asking you. The card then says that it may have been done.
- **Small amounts can go alone,** if you want that. You name the field with the amount and a limit for 24 hours. Within it nothing waits.
- **Everything is written down** before it leaves, in a file that only grows. `pilot-door check` notices a changed line, and one that is missing in the middle.

It is the way out of [Pilot OS](../README.md), with the same decision function (`crates/checks`, `may_send`), but without the rest of the system. It trusts OpenShell, the Linux below it and your user account.

A payment, as it came from the real OpenShell:

```
== Send 1 waits for you ==
  Place    bank
  From     sandbox first (35c11d1c-5786-4006-a588-b1d3df6cbbee), program /usr/local/bin/python3.13
  Why      you said: ask me first
  Amount   12.00   (24 hours: 0.00, with it 12.00)

  | POST http://host.openshell.internal:46873/pay
  | accept-encoding: identity
  | user-agent: Python-urllib/3.13
  | content-type: application/json
  | 
  | {"to": "alice", "amount": "12.00"}

  Not here: headers in which a key may stand, such as authorization and
  cookie. OpenShell does not show them to us, and adds its own keys later.
To let it go type 8360. To drop it type no. Enter = later:
```

And one line from the card of a `git push`:

```
  Note     git push: refs/heads/main from e9cb2a0625c3 to d0a1448d0572
```

## Try it

You need Linux, Rust 1.97 or later, and OpenShell with Docker. It was tried with OpenShell 0.1.12, and with 0.1.14 and the Docker driver of 0.1.12.

1. Build it: `cargo build --release` in this folder.
2. Tell OpenShell's gateway about it:
   ```
   mkdir -p ~/.config/openshell/gateway.d
   cp example/gateway.toml ~/.config/openshell/gateway.d/50-pilot-door.toml
   ```
   If you have other middleware there already, put all of it into one file: OpenShell takes the list from the last file only.
3. Start it, and leave it running: `target/release/pilot-door serve`
4. Start the gateway again, for example with `systemctl --user restart openshell-gateway`. It asks every middleware at its start, and does not start without it.
5. Give a sandbox a policy like [example/git.yaml](example/git.yaml) (one repository on GitHub) or [example/policy.yaml](example/policy.yaml) (one bank): `openshell sandbox create --policy FILE ...`
6. In a second terminal: `target/release/pilot-door owner`. Every send that waits comes there.

`pilot-door list` shows the sends of the last days. `pilot-door check` reads the record again and says whether it is whole.

To see all of it at once, with a small bank on your computer and an agent that pays:

```
python3 tests/with_openshell.py --openshell /usr/bin
```

`/usr/bin` stands for the folder with `openshell` and `openshell-gateway`. It starts a gateway of its own and leaves yours alone.

## What you can set

In the policy, under `config`. OpenShell shows an error when something is not understood.

| Name | Values | Without it |
|---|---|---|
| `place` | a name that you give, a-z, digits and `-`. All sandboxes with this name share one limit | must be there |
| `send` | `hold`: ask me. `free`: go, within the limit. `closed`: never | `hold` |
| `read` | the same for reading | `free` |
| `reads` | endings of paths whose `POST` only reads, such as `["/git-upload-pack"]` | none |
| `amount` | the field with the amount, in JSON or in a form: `amount`, or `payment.amount` | nothing is counted |
| `amount_in` | `units` (`12.00`) or `cents` (`1200`) | `units` |
| `day_limit` | so much may leave in any 24 hours without a question, such as `"20.00"` | no limit |

With a named `amount`, a request in which it cannot be read for sure waits: no number, two fields with this name, another format.

## What the agent gets

A held request stays open for 20 seconds (`--wait`), so a quick yes needs nothing from the agent. After that, and after a no, OpenShell answers with 403, and the field `reason_code` says what to do. An agent reads it like any other error.

| `reason_code` | |
|---|---|
| `held_as_7_ask_the_owner_then_repeat_the_same_request` | it waits. After your yes the same request goes through, within 10 minutes |
| `the_owner_said_no_to_7` | you have dropped it |
| `already_on_its_way_as_7` | the same request has just left |
| `already_sent_as_7_and_answered_200` | the first one is done, and its answer did not reach the agent |
| `too_many_requests_wait_for_the_owner` | 32 of this sandbox wait already |
| `idempotency_key_was_used_for_send_7` | the same `Idempotency-Key` with another request |
| `sending_is_closed_here`, `reading_is_closed_here` | your rule |
| `websockets_are_closed_here` | nothing goes through a WebSocket, see below |
| `the_body_is_encoded_send_it_plain`, `the_body_is_too_large_to_show`, `trailers_cannot_be_shown`, ... | what you could not see does not leave |

`git` shows none of this, only `403`. So tell your agent: "If a push fails with 403, it waits for my yes. Tell me, and push the same again."

## What it does not do

- **It does not see all headers.** OpenShell hides from every middleware the headers in which a key may stand: `Authorization`, `Cookie`, `X-Amz-...` and some others. An agent could put a message of its own into them, and it could change them after your yes.
- **A `GET` can carry something out,** in its address or in such a header. If you do not trust a server, set `read: hold`, or do not allow it.
- **Nobody reads a long request.** More than 400 rows are not shown; the card then says so in capitals and names the file with all bytes. More than 4 MiB cannot leave at all, so a very large `git push` fails.
- **The same request must come again.** Some programs build it anew each time, with the time of day or a random mark in it. They get through only while the first one is still open: answer within 20 seconds.
- **In a path, `%3A` and `:` look the same,** and so do `%26` and `&`. OpenShell shows them so.
- **It must be the last middleware** (the highest `order`). One that comes later could still change the request.
- **It guards the hosts that you list** under `endpoints`, and nothing else that the policy allows.
- **WebSockets stay closed** at these hosts.
- **Who is on your computer as you** can do what you can: read the record, say yes, and also write the whole record anew or cut off its end. `pilot-door check` prints the last code of the record. Note it somewhere else from time to time if that matters.
- **A power cut can take the last lines about reads.** For a send it waits until the line is safe on the disk; for a read it does not.
- **It listens without TLS on 127.0.0.1.** So it has to run on the computer of the gateway, and no sandbox may be allowed to reach its port, 50061. Nobody has tried it with Docker Desktop on Windows or macOS, with Podman, or with Kubernetes.
- OpenShell's interface still changes.

## How it is tested

```
cargo test                 rules, amounts, the card, the record, and 400 random days
python3 tests/broken.py    leaves out one protection at a time: the tests must notice
python3 tests/with_openshell.py ...    the real thing, with one agent and one bank
```

What was tried by hand, and what nobody has tried, stands in [docs/build-notes/openshell.md](../docs/build-notes/openshell.md).

`proto/` is from OpenShell, under its Apache-2.0 licence (`proto/LICENSE`). For our own files no licence has been chosen yet.
