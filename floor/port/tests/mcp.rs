//! The library `port::mcp` against section 12 of the contract, and against
//! random bytes: whatever comes from the agent or from the door, it never
//! panics, and the next request works.
//!
//! With the broken build `bad_mcp` the test `the_id_comes_back` fails, as it must:
//! `cargo test -p port --features bad_mcp`.

use abi::WORLDS;
use abi::kinds::{port as kind, say, tool};
use port::mcp::{Do, Mcp};
use rt::Put;
use serde_json::{Value, json};

/// What comes out for one piece of input.
fn take(mcp: &mut Mcp, bytes: &[u8]) -> Vec<Do> {
    let mut out = Vec::new();
    mcp.from_agent(bytes, &mut out);
    out
}

/// The one answer to one line.
fn ask(mcp: &mut Mcp, line: &str) -> Value {
    let mut out = take(mcp, format!("{line}\n").as_bytes());
    match (out.pop(), out.is_empty()) {
        (Some(Do::ToAgent(bytes)), true) => one_line(&bytes),
        other => panic!("{line}: {other:?}"),
    }
}

/// Exactly one line of JSON.
fn one_line(bytes: &[u8]) -> Value {
    assert_eq!(bytes.last(), Some(&b'\n'));
    assert_eq!(bytes.iter().filter(|b| **b == b'\n').count(), 1);
    serde_json::from_slice(bytes).unwrap()
}

fn code(answer: &Value) -> i64 {
    assert!(answer["error"]["message"].as_str().unwrap().len() > 10);
    assert!(answer.get("result").is_none());
    answer["error"]["code"].as_i64().unwrap()
}

fn call(id: u32, name: &str, arguments: Value) -> String {
    json!({"jsonrpc": "2.0", "id": id, "method": "tools/call",
           "params": {"name": name, "arguments": arguments}})
    .to_string()
}

/// The TOOL message for one call.
fn tool_of(mcp: &mut Mcp, line: &str) -> Vec<u8> {
    let mut out = take(mcp, format!("{line}\n").as_bytes());
    match (out.pop(), out.is_empty()) {
        (Some(Do::ToDoor(m)), true) => m,
        other => panic!("{line}: {other:?}"),
    }
}

/// The id of the TOOL number `n`, from 0 on, that the agent of a world makes.
fn nth(world: u32, n: u32) -> u32 {
    1 + world + n * WORLDS
}

/// A REPLY as the door sends it: what there is to say, and the facts for it.
fn reply(id: u32, code_no: u64, what: u16, facts: &[u64], texts: &[&[u8]]) -> Vec<u8> {
    let code = [0x9a, 0xb3, 0xc0, 0xd1, 0x5e, 0x77, 0xf2, 0x04];
    let m = Put::new(kind::REPLY, id)
        .u8((what <= say::SENDS) as u8)
        .u32(58)
        .u64(code_no)
        .raw(&code)
        .u16(what)
        .u16(facts.len() as u16);
    let m = facts.iter().fold(m, |m, fact| m.u64(*fact));
    let m = m.u16(texts.len() as u16);
    texts.iter().fold(m, |m, text| m.str(text)).done()
}

/// The answer to `steps`, with this one line.
fn one_step(id: u32, line: &[u8]) -> Vec<u8> {
    reply(id, 0, say::STEPS, &[0, 1], &[line])
}

fn answered(mcp: &mut Mcp, m: &[u8]) -> Vec<Value> {
    let mut out = Vec::new();
    mcp.from_door(m, &mut out);
    out.into_iter()
        .map(|what| match what {
            Do::ToAgent(bytes) => one_line(&bytes),
            other => panic!("{other:?}"),
        })
        .collect()
}

#[test]
fn initialize_gives_the_version_the_name_and_the_instructions() {
    let mcp = &mut Mcp::new(0, 0);
    for (asked, given) in [
        ("2025-11-25", "2025-11-25"),
        ("2025-06-18", "2025-06-18"),
        ("2025-03-26", "2025-03-26"),
        ("2024-11-05", "2024-11-05"),
        ("2099-01-01", "2025-11-25"),
        ("", "2025-11-25"),
    ] {
        let line = json!({"jsonrpc": "2.0", "id": 7, "method": "initialize", "params": {
            "protocolVersion": asked, "capabilities": {}, "clientInfo": {"name": "x", "version": "1"}}});
        let got = ask(mcp, &line.to_string());
        assert_eq!(got["id"], 7);
        let result = &got["result"];
        assert_eq!(result["protocolVersion"], given);
        assert_eq!(result["capabilities"], json!({"tools": {}}));
        assert_eq!(
            result["serverInfo"],
            json!({"name": "pilot-os", "version": "0.1.0"})
        );
        let text = result["instructions"].as_str().unwrap();
        assert!(text.starts_with("You are root in a whole computer called a world."));
        let only = "Nothing leaves this computer except to the places that `status` lists, by their rules.";
        assert!(text.contains(only));
        assert!(text.ends_with("What has left cannot be taken back."));
    }
}

#[test]
fn the_id_comes_back() {
    let mcp = &mut Mcp::new(0, 0);
    for id in [
        json!(0),
        json!(7),
        json!(-3),
        json!("a-1"),
        json!("x\"\\\u{1b}"),
    ] {
        let line = json!({"jsonrpc": "2.0", "id": id, "method": "ping"}).to_string();
        assert_eq!(
            ask(mcp, &line),
            json!({"jsonrpc": "2.0", "id": id, "result": {}})
        );
    }
}

#[test]
fn notifications_and_answers_of_the_agent_get_nothing() {
    let mcp = &mut Mcp::new(0, 0);
    for line in [
        r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
        r#"{"jsonrpc":"2.0","method":"notifications/unheard-of","params":[1]}"#,
        r#"{"jsonrpc":"2.0","method":"tools/call","params":{}}"#,
        r#"{"jsonrpc":"2.0","id":3,"result":{}}"#,
        r#"{"jsonrpc":"2.0","id":3,"error":{"code":-1,"message":"no"}}"#,
        "",
        "   \r",
    ] {
        assert_eq!(take(mcp, format!("{line}\n").as_bytes()), [], "{line}");
    }
}

#[test]
fn the_list_names_the_eleven_tools() {
    let got = ask(
        &mut Mcp::new(0, 0),
        r#"{"jsonrpc":"2.0","id":1,"method":"tools/list"}"#,
    );
    let tools = got["result"]["tools"].as_array().unwrap();
    let names: Vec<_> = tools
        .iter()
        .map(|tool| tool["name"].as_str().unwrap())
        .collect();
    assert_eq!(
        names,
        [
            "status", "run", "job", "read", "write", "steps", "back", "send", "sent", "withdraw",
            "wait"
        ]
    );
    assert!(got["result"].get("nextCursor").is_none());
    for tool in tools {
        assert_eq!(tool["inputSchema"]["type"], "object");
        assert!(tool["description"].as_str().unwrap().len() > 20);
        let has: Vec<_> = tool["inputSchema"]["properties"]
            .as_object()
            .unwrap()
            .keys()
            .cloned()
            .collect();
        for must in tool["inputSchema"]["required"]
            .as_array()
            .unwrap_or(&Vec::new())
        {
            assert!(has.contains(&must.as_str().unwrap().to_string()));
        }
    }
}

/// Each call becomes the TOOL message of section 11, with its default values.
#[test]
fn calls_become_messages_for_the_door() {
    let cases = [
        (
            "run",
            json!({"cmd": "id -u"}),
            tool::RUN,
            Put::new(0, 0).str(b"id -u").str(b"").u32(60),
        ),
        (
            "run",
            json!({"cmd": "ls", "dir": "/tmp", "seconds": 600}),
            tool::RUN,
            Put::new(0, 0).str(b"ls").str(b"/tmp").u32(600),
        ),
        (
            "run",
            json!({"cmd": "ls", "dir": null, "seconds": 2.0}),
            tool::RUN,
            Put::new(0, 0).str(b"ls").str(b"").u32(2),
        ),
        (
            "job",
            json!({"job": 12}),
            tool::JOB,
            Put::new(0, 0).u32(12).u32(60).u8(0),
        ),
        (
            "job",
            json!({"job": 12, "seconds": 0, "stop": true}),
            tool::JOB,
            Put::new(0, 0).u32(12).u32(0).u8(1),
        ),
        (
            "read",
            json!({"path": "/etc/x"}),
            tool::READ,
            Put::new(0, 0).str(b"/etc/x").u64(0).u32(8000),
        ),
        (
            "read",
            json!({"path": "x", "from": 5_000_000_000u64, "most": 1}),
            tool::READ,
            Put::new(0, 0).str(b"x").u64(5_000_000_000).u32(1),
        ),
        (
            "write",
            json!({"path": "/a", "text": "é\n"}),
            tool::WRITE,
            Put::new(0, 0)
                .str(b"/a")
                .u8(0)
                .str(b"")
                .str("é\n".as_bytes()),
        ),
        (
            "write",
            json!({"path": "/a", "text": "", "old": "b"}),
            tool::WRITE,
            Put::new(0, 0).str(b"/a").u8(1).str(b"b").str(b""),
        ),
        ("status", json!({}), tool::STATUS, Put::new(0, 0)),
        (
            "steps",
            json!({}),
            tool::STEPS,
            Put::new(0, 0).u32(0).u32(20),
        ),
        (
            "steps",
            json!({"from": 3, "count": 50}),
            tool::STEPS,
            Put::new(0, 0).u32(3).u32(50),
        ),
        (
            "back",
            json!({"to": 0, "note": "n"}),
            tool::BACK,
            Put::new(0, 0).u32(0).str(b"n"),
        ),
        (
            "send",
            json!({"place": "bank", "fields": {"to": "alice", "amount": "12.34"}}),
            tool::SEND,
            Put::new(0, 0)
                .str(b"bank")
                .u8(1)
                .u16(2)
                .str(b"amount")
                .str(b"12.34")
                .str(b"to")
                .str(b"alice"),
        ),
        (
            "send",
            json!({"place": "news", "method": "POST", "path": "/a?b", "headers": {"X-A": "b"}, "body": "é"}),
            tool::SEND,
            Put::new(0, 0)
                .str(b"news")
                .u8(0)
                .str(b"POST")
                .str(b"/a?b")
                .u16(1)
                .str(b"X-A")
                .str(b"b")
                .str("é".as_bytes()),
        ),
        (
            "send",
            json!({"place": "news", "method": "DELETE", "path": "/a", "fields": null}),
            tool::SEND,
            Put::new(0, 0)
                .str(b"news")
                .u8(0)
                .str(b"DELETE")
                .str(b"/a")
                .u16(0)
                .str(b""),
        ),
        ("sent", json!({}), tool::SENT, Put::new(0, 0).u32(0)),
        (
            "sent",
            json!({"number": 7}),
            tool::SENT,
            Put::new(0, 0).u32(7),
        ),
        (
            "withdraw",
            json!({"number": 7}),
            tool::WITHDRAW,
            Put::new(0, 0).u32(7),
        ),
        (
            "wait",
            json!({"number": 7}),
            tool::WAIT,
            Put::new(0, 0).u32(7).u32(60),
        ),
        (
            "wait",
            json!({"number": 7, "seconds": 0}),
            tool::WAIT,
            Put::new(0, 0).u32(7).u32(0),
        ),
    ];
    let mcp = &mut Mcp::new(1, 0);
    for (number, (name, arguments, tool, fields)) in cases.into_iter().enumerate() {
        let id = nth(1, number as u32);
        let got = tool_of(mcp, &call(100 + id, name, arguments));
        let head = Put::new(kind::TOOL, id).u8(1).u8(tool).done();
        assert_eq!(got, [head, fields.done()[8..].to_vec()].concat(), "{name}");
    }
    // Without "arguments" at all.
    let line = r#"{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"status"}}"#;
    assert_eq!(tool_of(mcp, line).len(), 10);
}

#[test]
fn the_error_numbers_of_section_12() {
    let mcp = &mut Mcp::new(0, 0);
    for (line, wanted) in [
        ("hello", -32700),
        (r#"{"jsonrpc":"2.0","id":1,"method":"ping""#, -32700),
        ("\u{0}", -32700),
        (r#"[{"jsonrpc":"2.0","id":1,"method":"ping"}]"#, -32600),
        ("7", -32600),
        (r#"{"id":1,"method":"ping"}"#, -32600),
        (r#"{"jsonrpc":"2.0","id":1}"#, -32600),
        (r#"{"jsonrpc":"2.0","id":null,"method":"ping"}"#, -32600),
        (r#"{"jsonrpc":"2.0","id":{},"method":"ping"}"#, -32600),
        (
            r#"{"jsonrpc":"2.0","id":1,"method":"server/discover"}"#,
            -32601,
        ),
        (
            r#"{"jsonrpc":"2.0","id":1,"method":"resources/list"}"#,
            -32601,
        ),
        (
            r#"{"jsonrpc":"2.0","id":1,"method":"tools/call","params":[]}"#,
            -32602,
        ),
        (r#"{"jsonrpc":"2.0","id":1,"method":"tools/call"}"#, -32602),
    ] {
        assert_eq!(code(&ask(mcp, line)), wanted, "{line}");
    }
    for (name, arguments) in [
        ("send", json!({"place": "bank"})),
        ("RUN", json!({"cmd": "x"})),
        ("run", json!({})),
        ("run", json!({"cmd": 7})),
        ("run", json!({"cmd": null})),
        ("run", json!({"cmd": "x", "seconds": 0})),
        ("run", json!({"cmd": "x", "seconds": 601})),
        ("run", json!({"cmd": "x", "seconds": 1.5})),
        ("run", json!({"cmd": "x", "seconds": "60"})),
        ("run", json!({"cmd": "x", "second": 5})),
        ("job", json!({"job": 0})),
        ("job", json!({"job": 4294967296u64})),
        ("job", json!({"job": 1, "stop": "yes"})),
        ("read", json!({"path": "/x", "most": 8001})),
        ("read", json!({"path": "/x", "from": -1})),
        ("write", json!({"path": "/x"})),
        ("write", json!({"path": "/x", "text": "a", "old": ""})),
        ("status", json!({"world": 1})),
        ("steps", json!({"count": 51})),
        ("back", json!({"to": 3})),
        ("back", json!({"note": "x"})),
        ("send", json!({"fields": {}})),
        (
            "send",
            json!({"place": "bank", "fields": {"amount": 12.34}}),
        ),
        ("send", json!({"place": "bank", "fields": ["amount"]})),
        ("send", json!({"place": "bank", "fields": {}, "path": "/"})),
        ("send", json!({"place": "news", "method": "POST"})),
        ("send", json!({"place": "news", "path": "/"})),
        (
            "send",
            json!({"place": "news", "method": "POST", "path": "/", "headers": "X-A: b"}),
        ),
        (
            "send",
            json!({"place": "news", "method": "POST", "path": "/", "body": {}}),
        ),
        ("sent", json!({"number": 0})),
        ("withdraw", json!({})),
        ("wait", json!({"number": 1, "seconds": 601})),
        ("wait", json!({"seconds": 1})),
    ] {
        let got = ask(mcp, &call(9, name, arguments.clone()));
        assert_eq!(code(&got), -32602, "{name} {arguments}");
        assert_eq!(got["id"], 9);
    }
    assert_eq!(
        ask(mcp, r#"{"jsonrpc":"2.0","id":2,"method":"ping"}"#)["result"],
        json!({})
    );
}

#[test]
fn a_line_of_64_000_bytes_works_and_one_more_does_not() {
    let line = |len: usize| {
        let empty = call(1, "run", json!({"cmd": ""}));
        call(1, "run", json!({"cmd": "x".repeat(len - empty.len())}))
    };
    let mcp = &mut Mcp::new(0, 0);
    assert_eq!(line(64_000).len(), 64_000);
    let m = tool_of(mcp, &line(64_000));
    assert!(m.len() > 63_900 && m.len() <= abi::MSG_MAX);
    // The error comes once, and what follows in the line is skipped.
    let long = line(64_001);
    let mut out = Vec::new();
    for piece in long.as_bytes().chunks(1_000) {
        mcp.from_agent(piece, &mut out);
    }
    mcp.from_agent(&[b'y'; 200_000], &mut out);
    let [Do::ToAgent(bytes)] = &out[..] else {
        panic!("{} answers", out.len());
    };
    let got = one_line(bytes);
    assert_eq!((code(&got), &got["id"]), (-32600, &Value::Null));
    assert_eq!(take(mcp, b"rest of it\n"), []);
    assert_eq!(
        ask(mcp, r#"{"jsonrpc":"2.0","id":2,"method":"ping"}"#)["id"],
        2
    );
}

#[test]
fn a_reply_becomes_the_result() {
    let mcp = &mut Mcp::new(0, 0);
    let ids = [0, 1, 2].map(|n| nth(0, n)); // what the door sees
    tool_of(mcp, &call(41, "status", json!({})));
    tool_of(mcp, &call(42, "run", json!({"cmd": "x"})));
    let result = |text: &str, error: bool| json!({"content": [{"type": "text", "text": text}], "isError": error});

    let run = |code_no, out: &[u8]| {
        let facts = [
            tool::RUN as u64,
            7,
            1_250_000_000,
            0,
            0,
            0,
            out.len() as u64,
        ];
        let id = if code_no == 0 { ids[1] } else { ids[0] };
        reply(id, code_no, say::RESULT, &facts, &[b"run x", out])
    };
    let got = answered(mcp, &run(0, b"hi"));
    assert_eq!(got.len(), 1);
    assert_eq!(got[0]["id"], 42);
    assert_eq!(
        got[0]["result"],
        result("exit 0, 1.2 s, 2 bytes\nhi\n[moment 58, no record]", false)
    );
    // The same reply a second time answers nothing.
    assert_eq!(answered(mcp, &run(0, b"hi")), Vec::<Value>::new());

    // With a record, the last line is that of 12.2.
    let got = answered(mcp, &run(1240, b"x\n"));
    let text = "exit 0, 1.2 s, 2 bytes\nx\n[moment 58, record 1240-9ab3c0d15e77f204]";
    assert_eq!(got[0]["result"], result(text, false));

    // An error keeps its four lines and gets no more.
    let four = "failed: read x\nwhy: there is no such file\nchanged: nothing\n\
                next: look at its folder with run, for example ls -la";
    tool_of(mcp, &call(43, "status", json!({})));
    let texts: [&[u8]; 2] = [b"read x", b"there is no such file"];
    let m = reply(ids[2], 0, say::FAILED, &[tool::READ as u64], &texts);
    assert_eq!(answered(mcp, &m)[0]["result"], result(four, true));
}

/// The first AI model that worked here had deleted /bin on purpose, and was told to check "dir".
#[test]
fn a_command_that_cannot_start_gets_the_way_back_too() {
    let mcp = &mut Mcp::new(0, 0);
    tool_of(mcp, &call(44, "run", json!({"cmd": "ls"})));
    let why = b"cannot start /bin/sh: there is no such file or folder";
    let texts: [&[u8]; 2] = [b"run ls", why];
    let m = reply(nth(0, 0), 0, say::FAILED, &[tool::RUN as u64], &texts);
    let got = answered(mcp, &m)[0]["result"].to_string();
    assert!(got.contains("use back: steps lists moments"), "{got}");
}

#[test]
fn a_text_that_is_not_utf_8_or_too_long_still_becomes_an_answer() {
    let mcp = &mut Mcp::new(0, 0);
    for (number, text) in [
        &b"\xff\x00\x1b[2J \"\\ ok"[..],
        &[0xff; 9_000],
        "\u{fffd}é".repeat(3_000).as_bytes(),
        b"",
    ]
    .into_iter()
    .enumerate()
    {
        tool_of(mcp, &call(5, "status", json!({})));
        let facts = [tool::READ as u64, 0, 0, 0, 0, 0, text.len() as u64];
        let id = nth(0, number as u32);
        let got = answered(mcp, &reply(id, 0, say::RESULT, &facts, &[b"read x", text]));
        let shown = got[0]["result"]["content"][0]["text"].as_str().unwrap();
        assert!(shown.ends_with("[moment 58, no record]"), "{shown}");
        assert!(
            shown.len() <= 8_000,
            "{} bytes from {} bytes",
            shown.len(),
            text.len()
        );
    }
}

#[test]
fn a_new_client_does_not_get_the_answers_of_the_old_one() {
    let mcp = &mut Mcp::new(0, 0);
    tool_of(mcp, &call(3, "run", json!({"cmd": "sleep 60"})));
    ask(
        mcp,
        r#"{"jsonrpc":"2.0","id":0,"method":"initialize","params":{"protocolVersion":"2025-11-25"}}"#,
    );
    tool_of(mcp, &call(3, "status", json!({})));
    assert_eq!(
        answered(mcp, &one_step(nth(0, 0), b"late")),
        Vec::<Value>::new()
    );
    let now = answered(mcp, &one_step(nth(0, 1), b"now"));
    assert_eq!(now[0]["id"], 3);
    // And a request that the agent has cancelled gets none either.
    tool_of(mcp, &call(4, "status", json!({})));
    let cancel = r#"{"jsonrpc":"2.0","method":"notifications/cancelled","params":{"requestId":4}}"#;
    assert_eq!(take(mcp, format!("{cancel}\n").as_bytes()), []);
    let none = answered(mcp, &one_step(nth(0, 2), b"x"));
    assert_eq!(none, Vec::<Value>::new());
}

/// REPLY names no world. The program gives it to the agents of both worlds,
/// and only the one that has asked may answer its client.
#[test]
fn an_answer_reaches_only_the_agent_that_has_asked() {
    let mut agents = [Mcp::new(0, 0), Mcp::new(1, 0)];
    let mut open = Vec::new();
    for round in 0..50 {
        // The world 1 asks more often.
        for world in [0, 1, 1] {
            let id = 1_000 * world as u32 + round; // the same numbers again and again
            let m = tool_of(&mut agents[world], &call(id, "status", json!({})));
            assert_eq!(m[8], world as u8);
            open.push((world, id, u32::from_le_bytes(m[4..8].try_into().unwrap())));
        }
    }
    for (world, id, tool) in open {
        let m = one_step(tool, b"x");
        let [mine, other] = [world, 1 - world].map(|w| answered(&mut agents[w], &m));
        assert_eq!((mine.len(), other.len()), (1, 0));
        assert_eq!(mine[0]["id"], id);
    }
}

/// The door does not know that the port was started again, and answers the
/// old questions. Nobody gets these answers.
#[test]
fn a_port_that_was_started_again_gets_no_old_answers() {
    for world in [0, 1] {
        let before = &mut Mcp::new(world, 7_000_000);
        // More questions in a ms than any serial port can carry.
        let ask = |mcp: &mut Mcp, id| {
            let m = tool_of(mcp, &call(id, "status", json!({})));
            u32::from_le_bytes(m[4..8].try_into().unwrap())
        };
        let old: Vec<u32> = (0..3).map(|id| ask(before, id)).collect();
        let after = &mut Mcp::new(world, 10_000_000);
        let new: Vec<u32> = (0..3).map(|id| ask(after, id)).collect();
        for id in old {
            assert_eq!(answered(after, &one_step(id, b"x")), Vec::<Value>::new());
        }
        assert!(
            new.iter()
                .all(|id| id % WORLDS == (1 + world as u32) % WORLDS)
        );
        for id in new {
            assert_eq!(answered(after, &one_step(id, b"x")).len(), 1);
        }
    }
    // After many days the numbers begin again, and nothing breaks.
    let mcp = &mut Mcp::new(1, u64::MAX);
    tool_of(mcp, &call(1, "status", json!({})));
}

/// Small, fast, and the same numbers for the same seed (xorshift64*).
struct Random(u64);

impl Random {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}

#[test]
fn random_bytes_never_make_it_panic() {
    let seed = std::env::var("SEED").map_or(1, |seed| seed.parse().unwrap());
    println!("SEED={seed}");
    let random = &mut Random(seed * 2 + 1);
    let good = [
        call(1, "run", json!({"cmd": "id -u", "seconds": 5, "dir": "/"})),
        call(2, "write", json!({"path": "/a", "text": "b\n", "old": "c"})),
        call(3, "back", json!({"to": 3, "note": "\u{1F600}"})),
        json!({"jsonrpc": "2.0", "id": "x", "method": "initialize", "params": {}}).to_string(),
        "[".repeat(400),
        "[0,".repeat(9_000),
    ];
    let pieces: Vec<&[u8]> = vec![
        b"\"",
        b"\\",
        b"{",
        b"}",
        b"[",
        b"]",
        b":",
        b",",
        b"\n",
        b"\\u",
        b"\\ud800",
        b"null",
        b"1e999",
        b"-",
        b"99999999999999999999",
        b"\xff",
        b"\"id\"",
        b"\"method\"",
        b"\"params\"",
    ];
    for _ in 0..300 {
        let mcp = &mut Mcp::new(0, 0);
        let mut out = Vec::new();
        for _ in 0..30 {
            let mut bytes = match random.below(4) {
                0 => (0..random.below(300))
                    .map(|_| random.next() as u8)
                    .collect(),
                _ => good[random.below(good.len())].clone().into_bytes(),
            };
            for _ in 0..random.below(6) {
                let at = random.below(bytes.len() + 1);
                match random.below(3) {
                    0 => bytes.truncate(at),
                    1 if at < bytes.len() => bytes[at] = random.next() as u8,
                    _ => {
                        let piece = pieces[random.below(pieces.len())];
                        bytes.splice(at..at, piece.iter().copied());
                    }
                }
            }
            bytes.push(b'\n');
            for piece in bytes.chunks(random.below(100) + 1) {
                mcp.from_agent(piece, &mut out);
            }
            // The door, with ids that are open, and with rubbish.
            let (id, code_no) = (random.below(8) as u32, random.below(2) as u64);
            let (what, facts) = (random.below(30) as u16, [random.next(), 1]);
            let mut m = reply(id, code_no, what, &facts, &[&bytes]);
            for _ in 0..random.below(3) {
                let at = random.below(m.len());
                match random.below(2) {
                    0 => m[at] = random.next() as u8,
                    _ => m.truncate(at + 1),
                }
            }
            mcp.from_door(&m, &mut out);
        }
        for what in out.drain(..) {
            match what {
                Do::ToAgent(bytes) => drop(one_line(&bytes)),
                Do::ToDoor(m) => assert!(!m.is_empty() && m.len() <= abi::MSG_MAX),
            }
        }
        // What was left of a line is ended, and then a request works as always.
        take(mcp, b"\n");
        assert_eq!(
            ask(mcp, r#"{"jsonrpc":"2.0","id":2,"method":"ping"}"#)["id"],
            2
        );
    }
}
