//! MCP text on one side, messages of the door on the other (contract, section 12).
//!
//! MCP over a serial port: JSON-RPC 2.0 in UTF-8, one message per line. The
//! agent sends requests, this server answers. It sends nothing else.
//!
//! | Request | Answer |
//! |---|---|
//! | `initialize`, `ping`, `tools/list` | at once |
//! | `tools/call` | a TOOL message to the door; its REPLY becomes the result |
//! | `notifications/...` | none |
//! | everything else | error -32601 |
//! | not JSON / wrong arguments / line too long | error -32700 / -32602 / -32600 |
//!
//! Nothing here is trusted: neither the bytes of the agent nor those of the
//! door can make this code panic. That is what tests/mcp.rs tries.

use crate::words;
use abi::WORLDS;
use abi::kinds::{port as kind, tool};
use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::mem::take;
use rt::Put;
use serde_json::{Map, Value};

/// The most bytes of one line, without its line end (12).
const LINE_MOST: usize = 64_000;
/// Versions of the protocol that this server speaks. An unknown one gets the first.
const VERSIONS: [&str; 4] = ["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];

// Error numbers of JSON-RPC, as section 12 uses them.
const NOT_JSON: i32 = -32700;
const NO_MESSAGE: i32 = -32600; // too long, or no message of JSON-RPC 2.0
const NO_METHOD: i32 = -32601;
const WRONG: i32 = -32602; // wrong arguments, and also a tool that is not there

/// The text of section 12.
const INSTRUCTIONS: &str = "You are root in a whole computer called a world. You may change or break \
anything in it. Every answer names a saved moment. `back` returns the whole computer to a moment, running \
programs included. The moments are on the disk: after a power cut the computer goes on from the last one. \
Nothing leaves this computer except to the places that `status` lists, by their rules. Programs reach a \
place by its name, for example `wget http://news.test/`. What has left cannot be taken back.";

/// The answer to `tools/list`. A test checks that this is JSON, and that the
/// arguments here are the ones that `Mcp::tool` reads.
const TOOLS: &str = r#"{"tools":[
{"name":"status","description":"Shows the world: its state, its present moment, the step that runs, steps that wait, and jobs; the places outside with their rules, what has been read there, and what waits to be sent. Works also when the world is wrecked.","inputSchema":{"type":"object","properties":{},"additionalProperties":false}},
{"name":"run","description":"Runs a shell command as root in the world, with bash if the world has it, else with BusyBox sh. Output and errors come as one text. If it is not done after `seconds`, it goes on as a job: use `job` with its number.","inputSchema":{"type":"object","properties":{"cmd":{"type":"string","description":"The command, as for bash -c."},"seconds":{"type":"integer","minimum":1,"maximum":600,"description":"How long to wait for it. 60 if left out."},"dir":{"type":"string","description":"The folder to start in. /root if left out."}},"required":["cmd"],"additionalProperties":false}},
{"name":"job","description":"Waits more for a command that still runs, gives the result of one that has ended, or stops one.","inputSchema":{"type":"object","properties":{"job":{"type":"integer","minimum":1,"description":"The number of the job: the step that started it."},"seconds":{"type":"integer","minimum":0,"maximum":600,"description":"How long to wait more. 60 if left out, 0 only looks."},"stop":{"type":"boolean","description":"true stops it, with all programs that it started."}},"required":["job"],"additionalProperties":false}},
{"name":"read","description":"Reads a file. The answer says how many bytes it has and which ones it shows.","inputSchema":{"type":"object","properties":{"path":{"type":"string"},"from":{"type":"integer","minimum":0,"description":"The first byte to show. 0 if left out."},"most":{"type":"integer","minimum":1,"maximum":8000,"description":"How many bytes at most. 8000 if left out."}},"required":["path"],"additionalProperties":false}},
{"name":"write","description":"Writes a file. Makes it, and the folders on the way to it, if they are not there. With `old` it replaces that text in the file, which must occur exactly once.","inputSchema":{"type":"object","properties":{"path":{"type":"string"},"text":{"type":"string","description":"The new text."},"old":{"type":"string","description":"The text to replace. The whole file is written if this is left out."}},"required":["path","text"],"additionalProperties":false}},
{"name":"steps","description":"Lists what was done in this world: step, moment, how it ended, command.","inputSchema":{"type":"object","properties":{"from":{"type":"integer","minimum":1,"description":"The first step to list. The newest steps if left out."},"count":{"type":"integer","minimum":1,"maximum":50,"description":"How many lines. 20 if left out."}},"additionalProperties":false}},
{"name":"back","description":"Puts the whole world back to a moment: files, memory and running programs. The state before is kept as a new moment. Works also when the world is wrecked or a step still runs.","inputSchema":{"type":"object","properties":{"to":{"type":"integer","minimum":0,"description":"The number of the moment."},"note":{"type":"string","description":"Why, for the list of steps."}},"required":["to","note"],"additionalProperties":false}},
{"name":"send","description":"Asks to send something to one of the places that `status` lists. If the place takes a form, give `fields`; else `method`, `path`, `headers` and `body`. What the rules allow leaves at once, and you get the answer. Everything else waits for the owner: the answer gives its number for `wait`. To read from a place use a program in the world instead, for example wget.","inputSchema":{"type":"object","properties":{"place":{"type":"string","description":"The name of the place."},"fields":{"type":"object","additionalProperties":{"type":"string"},"description":"All fields of its form, each as a text: {\"amount\":\"12.34\"}."},"method":{"type":"string","description":"For a place without a form, for example POST."},"path":{"type":"string","description":"The path at the server, from / on."},"headers":{"type":"object","additionalProperties":{"type":"string"}},"body":{"type":"string"}},"required":["place"],"additionalProperties":false}},
{"name":"sent","description":"Lists what this world has asked to send: what left, what waits, what came back. With `number` it shows this one in full, with the whole request and the answer.","inputSchema":{"type":"object","properties":{"number":{"type":"integer","minimum":1,"description":"The number of the send."}},"additionalProperties":false}},
{"name":"withdraw","description":"Takes back a send that still waits for the owner.","inputSchema":{"type":"object","properties":{"number":{"type":"integer","minimum":1}},"required":["number"],"additionalProperties":false}},
{"name":"wait","description":"Waits until the owner has decided about a send and its answer is there.","inputSchema":{"type":"object","properties":{"number":{"type":"integer","minimum":1},"seconds":{"type":"integer","minimum":0,"maximum":600,"description":"How long to wait. 60 if left out."}},"required":["number"],"additionalProperties":false}}
]}"#;

/// What the program must do.
#[derive(Debug, PartialEq, Eq)]
pub enum Do {
    /// Send these bytes to the agent: one whole line.
    ToAgent(Vec<u8>),
    /// Send this message to the door.
    ToDoor(Vec<u8>),
}

/// Why a request gets an error instead of a result.
struct Wrong(i32, String);

pub struct Mcp {
    world: u8,
    /// The bytes of the line that has not ended yet.
    line: Vec<u8>,
    /// That line is too long: nothing of it counts until its end.
    skip: bool,
    /// The id of the next TOOL. The agents of the worlds count in steps of
    /// `WORLDS`, each from its own start, so no two of them ever have the
    /// same id: the REPLY of the door names no world. The start grows with
    /// the time, so a port that was started again uses no id of the one before.
    next_id: u32,
    /// The requests that wait for the door: the id of the TOOL, and the id that the agent gave.
    open: BTreeMap<u32, Value>,
}

impl Mcp {
    /// `now`: the time since the PC was started, in ns.
    pub fn new(world: u8, now: u64) -> Mcp {
        let steps = (now / 1_000_000) as u32; // nobody asks more often than once in a ms
        Mcp {
            world,
            line: Vec::new(),
            skip: false,
            next_id: steps.wrapping_mul(WORLDS).wrapping_add(1 + world as u32),
            open: BTreeMap::new(),
        }
    }

    /// Takes bytes of the agent, in pieces of any size.
    pub fn from_agent(&mut self, bytes: &[u8], out: &mut Vec<Do>) {
        let mut rest = bytes;
        while !rest.is_empty() {
            let end = rest.iter().position(|byte| *byte == b'\n');
            let (piece, after) = match end {
                Some(at) => (&rest[..at], &rest[at + 1..]),
                None => (rest, &rest[rest.len()..]),
            };
            rest = after;
            if !self.skip && self.line.len() + piece.len() > LINE_MOST {
                self.skip = true;
                self.line = Vec::new();
                let why = format!(
                    "a line has at most {LINE_MOST} bytes; the rest of this one is skipped"
                );
                out.push(error(&Value::Null, Wrong(NO_MESSAGE, why)));
            } else if !self.skip {
                self.line.extend_from_slice(piece);
            }
            if end.is_some() {
                let line = take(&mut self.line);
                // An empty line is nothing. The bridge sends one first, so
                // that half a line of an earlier client ends there.
                if !take(&mut self.skip) && !line.iter().all(u8::is_ascii_whitespace) {
                    self.message(&line, out);
                }
            }
        }
    }

    /// Takes one message of the door. One that is not a good REPLY, or that
    /// answers nothing that is open, is dropped (section 11).
    pub fn from_door(&mut self, m: &[u8], out: &mut Vec<Do>) {
        let Some(reply) = words::read(m) else {
            return;
        };
        if let Some(id) = self.open.remove(&reply.id) {
            let (error, text) = (!reply.ok, Value::String(reply.whole()));
            let result =
                format!(r#"{{"content":[{{"type":"text","text":{text}}}],"isError":{error}}}"#);
            out.push(answer(&id, "result", &result));
        }
    }

    /// One whole line of the agent.
    fn message(&mut self, line: &[u8], out: &mut Vec<Do>) {
        let message = match serde_json::from_slice(line) {
            Ok(Value::Object(message)) => message,
            Ok(_) => {
                let why = "a message is one JSON object. Lists of messages are not taken";
                return out.push(error(&Value::Null, Wrong(NO_MESSAGE, why.into())));
            }
            Err(why) => {
                let why = format!("this line is not JSON: {why}");
                return out.push(error(&Value::Null, Wrong(NOT_JSON, why)));
            }
        };
        let (method, id) = (message.get("method"), message.get("id"));
        if method.is_none() && (message.contains_key("result") || message.contains_key("error")) {
            return; // an answer, but this server has asked nothing
        }
        let good_id = matches!(id, None | Some(Value::String(_) | Value::Number(_)));
        let version = message.get("jsonrpc").and_then(Value::as_str);
        let Some(method) = method
            .and_then(Value::as_str)
            .filter(|_| good_id && version == Some("2.0"))
        else {
            let why = r#"not a message of JSON-RPC 2.0: it needs "jsonrpc":"2.0", a "method", and an "id" that is a text or a number"#;
            let id = id.filter(|_| good_id).unwrap_or(&Value::Null);
            return out.push(error(id, Wrong(NO_MESSAGE, why.into())));
        };
        let params = message.get("params");
        let Some(id) = id else {
            // A notification gets no answer, whatever it says.
            if method == "notifications/cancelled" {
                // The agent does not want this answer any more. The step goes on.
                let asked = params.and_then(|params| params.get("requestId"));
                self.open.retain(|_, open| Some(&*open) != asked);
            }
            return;
        };
        let params = match params {
            None => &Map::new(),
            Some(Value::Object(params)) => params,
            Some(_) => {
                let why = "\"params\" must be an object".into();
                return out.push(error(id, Wrong(WRONG, why)));
            }
        };
        match method {
            "initialize" => {
                // A new client. The numbers of its requests begin again, so an
                // answer for the client before it must not reach it.
                self.open.clear();
                out.push(answer(id, "result", &initialize(params)));
            }
            "ping" => out.push(answer(id, "result", "{}")),
            // As one line: a line end is the end of a message.
            "tools/list" => out.push(answer(id, "result", &TOOLS.replace('\n', ""))),
            "tools/call" => match self.tool(params) {
                Ok(message) => {
                    self.open.insert(self.next_id, id.clone());
                    self.next_id = self.next_id.wrapping_add(WORLDS);
                    out.push(Do::ToDoor(message));
                }
                Err(wrong) => out.push(error(id, wrong)),
            },
            _ => {
                let why = format!("there is no method {}", short(method));
                out.push(error(id, Wrong(NO_METHOD, why)));
            }
        }
    }

    /// Makes a TOOL message (section 11) from the `params` of `tools/call`.
    fn tool(&self, params: &Map<String, Value>) -> Result<Vec<u8>, Wrong> {
        let Some(name) = params.get("name").and_then(Value::as_str) else {
            return Err(Wrong(WRONG, "\"name\" must be the name of a tool".into()));
        };
        let none = Map::new();
        let all = match params.get("arguments") {
            None | Some(Value::Null) => &none,
            Some(Value::Object(all)) => all,
            Some(_) => return Err(Wrong(WRONG, "\"arguments\" must be an object".into())),
        };
        let args = Args { tool: name, all };
        let put = |tool: u8| Put::new(kind::TOOL, self.next_id).u8(self.world).u8(tool);
        let m = match name {
            "run" => {
                args.only(&["cmd", "seconds", "dir"])?;
                let cmd = args.must(args.text("cmd")?, "cmd")?;
                let dir = args.text("dir")?.unwrap_or("");
                let seconds = args.number("seconds", 1, 600)?.unwrap_or(60);
                put(tool::RUN)
                    .str(cmd.as_bytes())
                    .str(dir.as_bytes())
                    .u32(seconds as u32)
            }
            "job" => {
                args.only(&["job", "seconds", "stop"])?;
                let job = args.must(args.number("job", 1, u32::MAX as u64)?, "job")?;
                // 60 if left out, as for run (12.1).
                let seconds = args.number("seconds", 0, 600)?.unwrap_or(60);
                let stop = args.yes("stop")?.unwrap_or(false);
                put(tool::JOB)
                    .u32(job as u32)
                    .u32(seconds as u32)
                    .u8(stop as u8)
            }
            "read" => {
                args.only(&["path", "from", "most"])?;
                let path = args.must(args.text("path")?, "path")?;
                let from = args.number("from", 0, u64::MAX)?.unwrap_or(0);
                let most = args.number("most", 1, 8_000)?.unwrap_or(8_000);
                put(tool::READ)
                    .str(path.as_bytes())
                    .u64(from)
                    .u32(most as u32)
            }
            "write" => {
                args.only(&["path", "text", "old"])?;
                let path = args.must(args.text("path")?, "path")?;
                let text = args.must(args.text("text")?, "text")?;
                let old = args.text("old")?;
                if old == Some("") {
                    return Err(args.wrong("\"old\" must not be empty"));
                }
                put(tool::WRITE)
                    .str(path.as_bytes())
                    .u8(old.is_some() as u8)
                    .str(old.unwrap_or("").as_bytes())
                    .str(text.as_bytes())
            }
            "status" => {
                args.only(&[])?;
                put(tool::STATUS)
            }
            "steps" => {
                args.only(&["from", "count"])?;
                // 0 = the newest ones.
                let from = args.number("from", 1, u32::MAX as u64)?.unwrap_or(0);
                let count = args.number("count", 1, 50)?.unwrap_or(20);
                put(tool::STEPS).u32(from as u32).u32(count as u32)
            }
            "back" => {
                args.only(&["to", "note"])?;
                let to = args.must(args.number("to", 0, u32::MAX as u64)?, "to")?;
                let note = args.must(args.text("note")?, "note")?;
                put(tool::BACK).u32(to as u32).str(note.as_bytes())
            }
            "send" => {
                args.only(&["place", "fields", "method", "path", "headers", "body"])?;
                let place = args.must(args.text("place")?, "place")?;
                let m = put(tool::SEND).str(place.as_bytes());
                let plain = ["method", "path", "headers", "body"];
                match args.texts("fields")? {
                    Some(_) if plain.iter().any(|name| args.get(name).is_some()) => {
                        let why = "give either \"fields\", or \"method\", \"path\", \"headers\" and \"body\"";
                        return Err(args.wrong(why));
                    }
                    Some(fields) => pairs(m.u8(1), &fields),
                    None => {
                        let method = args.must(args.text("method")?, "method")?;
                        let path = args.must(args.text("path")?, "path")?;
                        let headers = args.texts("headers")?.unwrap_or_default();
                        let body = args.text("body")?.unwrap_or("");
                        let m = m.u8(0).str(method.as_bytes()).str(path.as_bytes());
                        pairs(m, &headers).str(body.as_bytes())
                    }
                }
            }
            "sent" => {
                args.only(&["number"])?;
                // 0 = the newest ones.
                let send = args.number("number", 1, u32::MAX as u64)?.unwrap_or(0);
                put(tool::SENT).u32(send as u32)
            }
            "withdraw" => {
                args.only(&["number"])?;
                let send = args.must(args.number("number", 1, u32::MAX as u64)?, "number")?;
                put(tool::WITHDRAW).u32(send as u32)
            }
            "wait" => {
                args.only(&["number", "seconds"])?;
                let send = args.must(args.number("number", 1, u32::MAX as u64)?, "number")?;
                let seconds = args.number("seconds", 0, 600)?.unwrap_or(60);
                put(tool::WAIT).u32(send as u32).u32(seconds as u32)
            }
            _ => {
                let why = format!("there is no tool {}", short(name));
                return Err(Wrong(WRONG, why));
            }
        };
        Ok(m.done())
    }
}

/// The arguments of one call of a tool.
struct Args<'a> {
    tool: &'a str,
    all: &'a Map<String, Value>,
}

impl<'a> Args<'a> {
    fn wrong(&self, why: &str) -> Wrong {
        Wrong(WRONG, format!("{}: {why}", self.tool))
    }

    /// Nothing else than these names. A name that is written wrong would
    /// otherwise be left out without a word.
    fn only(&self, names: &[&str]) -> Result<(), Wrong> {
        match self.all.keys().find(|name| !names.contains(&name.as_str())) {
            Some(name) => Err(self.wrong(&format!("there is no argument \"{}\"", short(name)))),
            None => Ok(()),
        }
    }

    /// An argument; `null` counts as left out.
    fn get(&self, name: &str) -> Option<&'a Value> {
        self.all.get(name).filter(|value| !value.is_null())
    }

    fn must<T>(&self, value: Option<T>, name: &str) -> Result<T, Wrong> {
        value.ok_or_else(|| self.wrong(&format!("\"{name}\" is missing")))
    }

    fn text(&self, name: &str) -> Result<Option<&'a str>, Wrong> {
        match self.get(name) {
            None => Ok(None),
            Some(Value::String(text)) => Ok(Some(text)),
            Some(_) => Err(self.wrong(&format!("\"{name}\" must be a text"))),
        }
    }

    /// An object whose values are texts.
    fn texts(&self, name: &str) -> Result<Option<Vec<(&'a str, &'a str)>>, Wrong> {
        let why = format!("\"{name}\" must be an object, and each value in it a text");
        let all = match self.get(name) {
            None => return Ok(None),
            Some(Value::Object(all)) => all.iter(),
            Some(_) => return Err(self.wrong(&why)),
        };
        let one = |(name, value): (&'a String, &'a Value)| Some((&name[..], value.as_str()?));
        let all: Option<Vec<_>> = all.map(one).collect();
        all.map(Some).ok_or_else(|| self.wrong(&why))
    }

    fn yes(&self, name: &str) -> Result<Option<bool>, Wrong> {
        match self.get(name) {
            None => Ok(None),
            Some(Value::Bool(yes)) => Ok(Some(*yes)),
            Some(_) => Err(self.wrong(&format!("\"{name}\" must be true or false"))),
        }
    }

    fn number(&self, name: &str, least: u64, most: u64) -> Result<Option<u64>, Wrong> {
        let Some(value) = self.get(name) else {
            return Ok(None);
        };
        // JSON knows no whole numbers: 60.0 is 60.
        let number = value.as_u64().or_else(|| {
            let float = value.as_f64()?;
            let whole = float as u64;
            (whole as f64 == float && whole < 1 << 53).then_some(whole)
        });
        match number.filter(|number| (least..=most).contains(number)) {
            Some(number) => Ok(Some(number)),
            None => Err(self.wrong(&format!(
                "\"{name}\" must be a whole number from {least} to {most}"
            ))),
        }
    }
}

/// A list of (name str, value str).
fn pairs(m: Put, pairs: &[(&str, &str)]) -> Put {
    let one = |m: Put, (name, value): &(&str, &str)| m.str(name.as_bytes()).str(value.as_bytes());
    pairs.iter().fold(m.u16(pairs.len() as u16), one)
}

fn initialize(params: &Map<String, Value>) -> String {
    let asked = params.get("protocolVersion").and_then(Value::as_str);
    let version = VERSIONS
        .into_iter()
        .find(|version| Some(*version) == asked)
        .unwrap_or(VERSIONS[0]);
    let instructions = Value::from(INSTRUCTIONS);
    format!(
        r#"{{"protocolVersion":"{version}","capabilities":{{"tools":{{}}}},"serverInfo":{{"name":"pilot-os","version":"0.1.0"}},"instructions":{instructions}}}"#
    )
}

/// One line for the agent. The broken build `bad_mcp` leaves out the id (T18).
fn answer(id: &Value, what: &str, text: &str) -> Do {
    let id = match cfg!(feature = "bad_mcp") {
        true => String::new(),
        false => format!(r#""id":{id},"#),
    };
    Do::ToAgent(format!("{{\"jsonrpc\":\"2.0\",{id}\"{what}\":{text}}}\n").into_bytes())
}

fn error(id: &Value, Wrong(code, why): Wrong) -> Do {
    let why = Value::String(why);
    answer(
        id,
        "error",
        &format!(r#"{{"code":{code},"message":{why}}}"#),
    )
}

/// A name that somebody else chose, cut to a length for a message.
fn short(name: &str) -> String {
    match name.len() {
        0..=60 => format!("{name:?}"),
        _ => format!("{:?}...", &name[..name.floor_char_boundary(60)]),
    }
}
