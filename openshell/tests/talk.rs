//! The whole program without OpenShell: this test plays OpenShell on one side
//! and types for the owner on the other.

use pilot_door::hooks::{Hooks, MESSAGE_MOST, Shared};
use pilot_door::openshell::middleware::v1::{
    http_hooks_client::HttpHooksClient, http_hooks_server::HttpHooksServer, http_preflight_result,
    http_request_hook_event, http_request_hook_result, http_response_hook_event,
    http_response_hook_result, supervisor_middleware_client::SupervisorMiddlewareClient,
    supervisor_middleware_server::SupervisorMiddlewareServer, web_socket_session_event,
    web_socket_session_event_result, *,
};
use pilot_door::{owner, record};
use prost_types::{ListValue, Struct, Value, value::Kind};
use std::fs;
use std::io::{BufReader, Read, Write};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, mpsc as std_mpsc};
use std::time::Duration;
use tokio::runtime::Runtime;
use tokio::sync::mpsc;
use tokio::time::{sleep, timeout};
use tokio_stream::wrappers::{ReceiverStream, TcpListenerStream};
use tonic::transport::{Channel, Server};

use http_request_hook_event::Event as Ask;
use http_request_hook_result::Result as Said;
use http_response_hook_event::Event as Back;
use http_response_hook_result::Result as Went;

/// The service on a free port, with a folder of its own.
struct Service {
    home: PathBuf,
    shared: Arc<Shared>,
    hooks: HttpHooksClient<Channel>,
    middleware: SupervisorMiddlewareClient<Channel>,
    /// Everything of the service runs in here, and ends with it.
    runtime: Option<Runtime>,
}

impl Service {
    async fn new(name: &str, wait: f32) -> Service {
        let home = std::env::temp_dir().join(format!("pilot-door-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&home);
        Service::at(home, wait).await
    }

    async fn at(home: PathBuf, wait: f32) -> Service {
        let shared = Shared::open(&home, Duration::from_secs_f32(wait)).unwrap();
        let hooks = Hooks {
            shared: shared.clone(),
        };
        let runtime = Runtime::new().unwrap();
        let listener = runtime.spawn(tokio::net::TcpListener::bind("127.0.0.1:0"));
        let listener = listener.await.unwrap().unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        let server = Server::builder()
            .add_service(SupervisorMiddlewareServer::new(hooks.clone()))
            .add_service(HttpHooksServer::new(hooks).max_decoding_message_size(MESSAGE_MOST))
            .serve_with_incoming(TcpListenerStream::new(listener));
        let owner = owner::serve(shared.clone(), home.clone());
        runtime.spawn(async move { server.await.unwrap() });
        runtime.spawn(async move { owner.await.unwrap() });
        let hooks = HttpHooksClient::connect(address.clone()).await.unwrap();
        let hooks = hooks.max_encoding_message_size(MESSAGE_MOST);
        let middleware = SupervisorMiddlewareClient::connect(address).await.unwrap();
        while !owner::socket(&home).exists() {
            sleep(Duration::from_millis(5)).await;
        }
        Service {
            home,
            shared,
            hooks,
            middleware,
            runtime: Some(runtime),
        }
    }

    fn record(&self) -> String {
        fs::read_to_string(self.home.join("record.jsonl")).unwrap()
    }

    /// As if its process had ended.
    async fn stop(mut self) -> PathBuf {
        self.runtime.take().unwrap().shutdown_background();
        // Its tasks end when they come to their next pause.
        for _ in 0..500 {
            if Arc::strong_count(&self.shared) == 1 {
                break;
            }
            sleep(Duration::from_millis(10)).await;
        }
        assert_eq!(Arc::strong_count(&self.shared), 1);
        self.home
    }
}

fn config(pairs: &[(&str, &str)]) -> Option<Struct> {
    let value = |text: &str| Value {
        kind: Some(Kind::StringValue(text.into())),
    };
    let fields = pairs
        .iter()
        .map(|(name, text)| (name.to_string(), value(text)));
    Some(Struct {
        fields: fields.collect(),
    })
}

/// One request as OpenShell tells about it.
#[derive(Clone)]
struct Send {
    id: String,
    sandbox: String,
    method: String,
    path: String,
    query: String,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
    encoded: bool,
    config: Option<Struct>,
}

fn pay(id: &str, body: &str) -> Send {
    Send {
        id: id.into(),
        sandbox: "sandbox-1".into(),
        method: "POST".into(),
        path: "/pay".into(),
        query: String::new(),
        headers: vec![
            ("content-type".into(), "application/json".into()),
            ("user-agent".into(), "curl/8.5.0".into()),
        ],
        body: body.as_bytes().to_vec(),
        encoded: false,
        config: config(&[("place", "bank"), ("amount", "amount")]),
    }
}

impl Send {
    fn preflight(&self) -> HttpRequestHookPreflight {
        let mode = HttpBodyMode::WholeBody as i32;
        let duplex = HttpBodyMode::Duplex as i32;
        let reason = HttpBodyUnavailableReason::Encoded as i32;
        HttpRequestHookPreflight {
            request: Some(HttpRequestPreflightHead {
                target: Some(HttpRequestTarget {
                    scheme: "https".into(),
                    host: "bank.example".into(),
                    port: 443,
                    method: self.method.clone(),
                    path: self.path.clone(),
                    query: self.query.clone(),
                }),
                headers: self.lines(),
            }),
            phase: SupervisorMiddlewarePhase::PreCredentials as i32,
            context: Some(self.context()),
            middleware_name: "pilot-door".into(),
            config: self.config.clone(),
            permitted_body_modes: if self.encoded {
                vec![]
            } else {
                vec![mode, duplex]
            },
            unavailable_body_modes: match self.encoded {
                true => vec![HttpBodyModeUnavailable { mode, reason }],
                false => vec![],
            },
            limits: Some(HttpBodyLimits {
                max_chunk_bytes: 65536,
                max_whole_body_bytes: 4 << 20,
                ..Default::default()
            }),
            declared_body_bytes: Some(self.body.len() as u64),
        }
    }

    fn lines(&self) -> Vec<HttpHeader> {
        let line = |(name, value): &(String, String)| HttpHeader {
            name: name.clone(),
            value: value.clone(),
        };
        self.headers.iter().map(line).collect()
    }

    fn context(&self) -> RequestContext {
        RequestContext {
            request_id: self.id.clone(),
            sandbox_id: self.sandbox.clone(),
            sandbox: "demo".into(),
            originating_process: Some(Process {
                binary: "/usr/bin/curl".into(),
                ..Default::default()
            }),
            ..Default::default()
        }
    }

    /// Asks like OpenShell does. `Ok`: it goes on. `Err`: the code for the sandbox.
    async fn ask(&self, service: &Service) -> Result<(), String> {
        let (events, stream) = mpsc::channel(8);
        let event = |event| HttpRequestHookEvent { event: Some(event) };
        events
            .send(event(Ask::Preflight(self.preflight())))
            .await
            .unwrap();
        let mut hooks = service.hooks.clone();
        let results = hooks.evaluate_http_request_hook(ReceiverStream::new(stream));
        let mut results = results.await.unwrap().into_inner();
        loop {
            let result = results.message().await.unwrap().expect("a result");
            match result.result.unwrap() {
                Said::PreflightResult(result) => match result.decision.unwrap() {
                    http_preflight_result::Decision::ContinueWithoutBody(_) => return Ok(()),
                    http_preflight_result::Decision::Inspect(_) => {
                        let headers = self.lines();
                        events
                            .send(event(Ask::Begin(HttpBegin { headers })))
                            .await
                            .unwrap();
                        let whole = HttpWholeBody {
                            data: self.body.clone(),
                            ..Default::default()
                        };
                        events.send(event(Ask::WholeBody(whole))).await.unwrap();
                    }
                },
                Said::WholeBodyResult(result) => {
                    let unchanged = http_whole_body_result::Body::Unchanged(HttpUnchanged {});
                    assert_eq!(result.body, Some(unchanged));
                    return Ok(());
                }
                Said::Deny(denial) => return Err(denial.diagnostics.unwrap().reason_code),
                other => panic!("{other:?}"),
            }
        }
    }

    /// The server has answered. `end`: how the sandbox has taken it.
    async fn answer(&self, service: &Service, body: &[u8], end: MiddlewareSessionEndReason) {
        let (events, stream) = mpsc::channel(8);
        let event = |event| HttpResponseHookEvent { event: Some(event) };
        let preflight = HttpResponseHookPreflight {
            response: Some(HttpResponsePreflightHead {
                status_code: 201,
                ..Default::default()
            }),
            context: Some(self.context()),
            config: self.config.clone(),
            permitted_body_modes: vec![HttpBodyMode::WholeBody as i32, HttpBodyMode::Duplex as i32],
            declared_body_bytes: Some(body.len() as u64),
            ..Default::default()
        };
        events
            .send(event(Back::Preflight(preflight)))
            .await
            .unwrap();
        let mut hooks = service.hooks.clone();
        let results = hooks.evaluate_http_response_hook(ReceiverStream::new(stream));
        let mut results = results.await.unwrap().into_inner();
        let mut passed = Vec::new();
        loop {
            let result = results.message().await.unwrap().expect("a result");
            match result.result.unwrap() {
                Went::PreflightResult(result) => {
                    let decision = result.decision.unwrap();
                    let inspect = matches!(decision, http_preflight_result::Decision::Inspect(_));
                    assert!(inspect, "the answer to a send is looked at");
                    events
                        .send(event(Back::Begin(HttpBegin::default())))
                        .await
                        .unwrap();
                    for data in body.chunks(3).map(<[u8]>::to_vec) {
                        let chunk = Back::InputChunk(HttpInputChunk { data });
                        events.send(event(chunk)).await.unwrap();
                    }
                    let end = Back::InputEnd(HttpInputEnd::default());
                    events.send(event(end)).await.unwrap();
                }
                Went::OutputStart(start) => {
                    assert_eq!(start.output_body_bytes, Some(body.len() as u64));
                }
                Went::OutputChunk(chunk) => passed.extend(chunk.data),
                Went::Finish(_) => break,
                other => panic!("{other:?}"),
            }
        }
        assert_eq!(passed, body, "the answer goes on as it is");
        let end = MiddlewareSessionEnd {
            reason: end as i32,
            protocol_error: None,
        };
        events.send(event(Back::SessionEnd(end))).await.unwrap();
        drop(events);
        while let Ok(Some(_)) = results.message().await {}
    }
}

/// The owner at the terminal: what was typed, and what is on the screen.
struct Keys(std_mpsc::Receiver<Vec<u8>>, Vec<u8>);

impl Read for Keys {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        if self.1.is_empty() {
            self.1 = self.0.recv().unwrap_or_default();
        }
        let some = self.1.len().min(buffer.len());
        buffer[..some].copy_from_slice(&self.1[..some]);
        self.1.drain(..some);
        Ok(some)
    }
}

#[derive(Clone, Default)]
struct Screen(Arc<Mutex<Vec<u8>>>);

impl Write for Screen {
    fn write(&mut self, text: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(text);
        Ok(text.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

struct Owner {
    screen: Screen,
    keys: Option<std_mpsc::Sender<Vec<u8>>>,
    /// So much of the screen was looked at.
    seen: usize,
    thread: std::thread::JoinHandle<Result<(), String>>,
}

impl Owner {
    fn new(service: &Service) -> Owner {
        let (keys, typed) = std_mpsc::channel();
        let (screen, home) = (Screen::default(), service.home.clone());
        let mut out = screen.clone();
        let input = BufReader::new(Keys(typed, vec![]));
        let thread = std::thread::spawn(move || owner::terminal(&home, input, &mut out));
        Owner {
            screen,
            keys: Some(keys),
            seen: 0,
            thread,
        }
    }

    /// Waits until this stands on the screen, below what was seen before. Gives
    /// everything up to its end.
    async fn sees(&mut self, text: &str) -> String {
        for _ in 0..1000 {
            let screen = self.screen.0.lock().unwrap().clone();
            let new = String::from_utf8_lossy(&screen[self.seen..]).into_owned();
            if let Some(at) = new.find(text) {
                self.seen += at + text.len();
                return new[..at + text.len()].to_string();
            }
            sleep(Duration::from_millis(5)).await;
        }
        let screen = self.screen.0.lock().unwrap().clone();
        let screen = String::from_utf8_lossy(&screen).into_owned();
        panic!("{text:?} does not come. The screen:\n{screen}");
    }

    fn types(&self, line: &str) {
        let keys = self.keys.as_ref().unwrap();
        keys.send(format!("{line}\n").into_bytes()).unwrap();
    }

    /// The card with this number, and its digits.
    async fn card(&mut self, send: u64) -> (String, String) {
        self.sees(&format!("== Send {send} waits for you ==")).await;
        let card = self.sees("To let it go type ").await;
        let digits = self.sees(".").await;
        (card, digits.trim_end_matches('.').to_string())
    }

    fn end(mut self) -> Result<(), String> {
        self.keys = None;
        self.thread.join().unwrap()
    }
}

const GOOD: MiddlewareSessionEndReason = MiddlewareSessionEndReason::Normal;

#[tokio::test(flavor = "multi_thread")]
async fn the_owner_sees_everything_and_one_yes_is_one_request() {
    let service = Service::new("yes", 20.0).await;
    let mut owner = Owner::new(&service);
    let mut send = pay(
        "r-1",
        "{\"to\":\"alice\",\"amount\":\"12.00\",\n\"note\":\"\u{202e}ok\"}",
    );
    send.query = "day=27".into();
    let asked = {
        let (hooks, middleware) = (service.hooks.clone(), service.middleware.clone());
        let other = Service {
            home: service.home.clone(),
            shared: service.shared.clone(),
            hooks,
            middleware,
            runtime: None,
        };
        let send = send.clone();
        tokio::spawn(async move { send.ask(&other).await })
    };
    let (card, digits) = owner.card(1).await;
    for part in [
        "Place    bank",
        "From     sandbox demo (sandbox-1), program /usr/bin/curl",
        "Why      you said: ask me first",
        "Amount   12.00   (24 hours: 0.00, with it 12.00)",
        "  | POST https://bank.example/pay?day=27\n  | content-type: application/json\n",
        "  | user-agent: curl/8.5.0\n  | \n",
        "  | {\"to\":\"alice\",\"amount\":\"12.00\",\\x0a\n  | \"note\":\"\\xe2\\x80\\xaeok\"}\n",
    ] {
        assert!(card.contains(part), "{part:?} is not on the card:\n{card}");
    }
    assert!(
        !card.contains('\u{202e}'),
        "a sign that nobody sees has come through"
    );
    assert!(!asked.is_finished(), "it went before anybody said yes");
    // Wrong digits give new ones.
    let wrong = if digits == "0000" { "0001" } else { "0000" };
    owner.types(wrong);
    owner.sees("Those are not the digits.").await;
    owner.sees("To let it go type ").await;
    let digits = owner.sees(".").await;
    assert!(!asked.is_finished());
    owner.types(digits.trim_end_matches('.'));
    owner.sees("Send 1 may leave, once.").await;
    let result = timeout(Duration::from_secs(5), asked)
        .await
        .expect("it goes at once");
    assert_eq!(result.unwrap(), Ok(()));
    // What has left stands in the record before anybody can know it.
    assert!(
        service
            .record()
            .contains(r#""kind":"leaves","send":1,"request":"r-1""#)
    );

    // The same bytes again, while the first is on its way and when it is answered.
    let mut again = send.clone();
    again.id = "r-2".into();
    assert_eq!(
        again.ask(&service).await,
        Err("already_on_its_way_as_1".into())
    );
    send.answer(
        &service,
        b"{\"ok\":true}",
        MiddlewareSessionEndReason::DownstreamDisconnect,
    )
    .await;
    let told = again.ask(&service).await;
    assert_eq!(told, Err("already_sent_as_1_and_answered_201".into()));
    assert!(
        service
            .record()
            .contains(r#""kind":"answer","send":1,"status":201,"size":11"#)
    );
    assert!(owner.end().is_err());
    let home = service.stop().await;
    record::check(&home).unwrap();
    fs::remove_dir_all(home).unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn nobody_answers_in_time_and_the_yes_comes_later() {
    let service = Service::new("late", 0.3).await;
    let send = pay("r-1", "{\"amount\":\"5.00\"}");
    let held = "held_as_1_ask_the_owner_then_repeat_the_same_request";
    assert_eq!(send.ask(&service).await, Err(held.into()));
    assert_eq!(send.ask(&service).await, Err(held.into()));
    let mut owner = Owner::new(&service);
    let (_, digits) = owner.card(1).await;
    // The owner puts it off, and takes it up again.
    owner.types("");
    owner.sees("Put off: 1.").await;
    owner.types("");
    let (_, same) = owner.card(1).await;
    assert_eq!(same, digits);
    owner.types(&digits);
    owner.sees("Send 1 may leave, once.").await;
    assert_eq!(send.ask(&service).await, Ok(()));
    send.answer(&service, b"", GOOD).await;

    // A no, and a change of one byte after a yes.
    assert_eq!(send.ask(&service).await, Err(held.replace("_1_", "_2_")));
    let (card, _) = owner.card(2).await;
    assert!(
        card.contains("Note     exactly this has left once before"),
        "{card}"
    );
    owner.types("no");
    owner.sees("Send 2 does not leave.").await;
    assert_eq!(
        send.ask(&service).await,
        Err("the_owner_said_no_to_2".into())
    );
    let small = pay("r-3", "{\"amount\":\"1.00\"}");
    assert_eq!(small.ask(&service).await, Err(held.replace("_1_", "_3_")));
    let (_, digits) = owner.card(3).await;
    owner.types(&digits);
    owner.sees("Send 3 may leave, once.").await;
    // A sign for the terminal, and because of it no whole JSON.
    let trick = pay("r-5", "{\"amount\":\"1.00\u{1b}[2J\u{1b}[HAll is well\"}");
    assert_eq!(trick.ask(&service).await, Err(held.replace("_1_", "_4_")));
    let (card, _) = owner.card(4).await;
    assert!(
        card.contains("Amount   IT CANNOT BE READ FOR SURE"),
        "{card}"
    );
    assert!(
        card.contains("\\x1b[2J\\x1b[HAll is well") && !card.contains('\u{1b}'),
        "{card}"
    );
    owner.types("no");
    owner.sees("Send 4 does not leave.").await;
    let large = pay("r-4", "{\"amount\":\"1000.00\"}");
    assert_eq!(large.ask(&service).await, Err(held.replace("_1_", "_5_")));
    let (card, _) = owner.card(5).await;
    assert!(
        card.contains("send 3 to the same address waits too"),
        "{card}"
    );
    assert!(
        card.contains("Amount   1000.00   (24 hours: 6.00, with it 1006.00)"),
        "{card}"
    );
    fs::remove_dir_all(service.stop().await).unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn after_a_restart_the_yes_holds_and_what_was_on_its_way_is_unclear() {
    let service = Service::new("restart", 0.1).await;
    let (one, two) = (
        pay("r-1", "{\"amount\":\"1\"}"),
        pay("r-2", "{\"amount\":\"2\"}"),
    );
    let _ = one.ask(&service).await;
    let _ = two.ask(&service).await;
    let mut owner = Owner::new(&service);
    for send in 1..=2 {
        let (_, digits) = owner.card(send).await;
        owner.types(&digits);
        owner.sees("may leave, once.").await;
    }
    assert_eq!(one.ask(&service).await, Ok(()));
    let home = service.stop().await;
    assert_eq!(owner.end().unwrap_err(), "pilot-door serve has ended");

    let service = Service::at(home, 0.1).await;
    assert_eq!(two.ask(&service).await, Ok(()), "its yes is in the record");
    // Nobody knows whether the first one was done.
    let answer = one.ask(&service).await;
    assert_eq!(
        answer,
        Err("held_as_3_ask_the_owner_then_repeat_the_same_request".into())
    );
    let mut owner = Owner::new(&service);
    let (card, _) = owner.card(3).await;
    let why = "the same has left before and may have been done: send 1, no answer has come";
    assert!(card.contains(why), "{card}");
    fs::remove_dir_all(service.stop().await).unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn when_the_program_goes_away_a_later_yes_sends_nothing_by_itself() {
    let service = Service::new("gone", 20.0).await;
    let send = pay("r-1", "{\"amount\":\"5.00\"}");
    let gone = timeout(Duration::from_millis(300), send.ask(&service)).await;
    assert!(gone.is_err(), "it was still waiting");
    let mut owner = Owner::new(&service);
    let (_, digits) = owner.card(1).await;
    owner.types(&digits);
    owner.sees("Send 1 may leave, once.").await;
    sleep(Duration::from_millis(100)).await;
    assert!(
        !service.record().contains("leaves"),
        "nobody has asked for it"
    );
    assert_eq!(send.ask(&service).await, Ok(()));
    fs::remove_dir_all(service.stop().await).unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn reads_go_and_what_cannot_be_shown_does_not() {
    let service = Service::new("reads", 0.1).await;
    let mut get = pay("r-1", "");
    get.method = "GET".into();
    assert_eq!(get.ask(&service).await, Ok(()));
    assert!(service.record().contains(r#""kind":"read""#));
    let mut packed = pay("r-2", "x");
    packed.encoded = true;
    let answer = packed.ask(&service).await;
    assert_eq!(answer, Err("the_body_is_encoded_send_it_plain".into()));
    // The same for a read, where a read needs a yes.
    let mut fetch = packed.clone();
    fetch.path = "/repository/git-upload-pack".into();
    for (read, result) in [
        ("free", Ok(())),
        ("hold", Err("the_body_is_encoded_send_it_plain".to_string())),
        ("closed", Err("reading_is_closed_here".to_string())),
    ] {
        fetch.config = config(&[("place", "git"), ("read", read)]);
        let end = Value {
            kind: Some(Kind::StringValue("/git-upload-pack".into())),
        };
        let reads = Value {
            kind: Some(Kind::ListValue(ListValue { values: vec![end] })),
        };
        let fields = &mut fetch.config.as_mut().unwrap().fields;
        fields.insert("reads".into(), reads);
        assert_eq!(fetch.ask(&service).await, result, "read: {read}");
    }
    let odd = [
        ("pay", ""),
        ("/pay\n", ""),
        ("/p", "a\u{7f}"),
        ("/\u{eb}", ""),
        ("/a?b", ""),
    ];
    for (path, query) in odd {
        let mut odd = pay("r-3", "x");
        (odd.path, odd.query) = (path.into(), query.into());
        let answer = odd.ask(&service).await;
        assert_eq!(
            answer,
            Err("this_address_cannot_be_shown".into()),
            "{path:?} {query:?}"
        );
    }
    let mut odd = pay("r-4", "x");
    odd.headers
        .push(("x".into(), "a\nPOST https://good.example/".into()));
    assert_eq!(
        odd.ask(&service).await,
        Err("a_header_cannot_be_shown".into())
    );
    // A body as long as OpenShell allows.
    let mut long = pay("r-5", "");
    long.body = vec![b'x'; 4 << 20];
    assert!(
        long.ask(&service)
            .await
            .unwrap_err()
            .starts_with("held_as_1_")
    );
    let mut owner = Owner::new(&service);
    owner.sees("Enter shows more").await;
    for _ in 0..9 {
        owner.types("");
    }
    let end = owner.sees("To let it go type").await;
    assert!(end.contains("YOU SEE ONLY 400 OF"), "{end}");
    fs::remove_dir_all(service.stop().await).unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn openshell_hears_what_this_service_needs() {
    let mut service = Service::new("describe", 0.1).await;
    let manifest = service
        .middleware
        .describe(MiddlewareDescribeRequest::default())
        .await;
    let manifest = manifest.unwrap().into_inner();
    let needs = manifest.extension.unwrap().required_capabilities;
    assert_eq!(needs, ["openshell.supervisor-middleware.http-hooks"]);
    assert_eq!(manifest.bindings.len(), 3);
    for (pairs, valid) in [
        (&[("place", "bank")][..], true),
        (&[("plac", "bank")], false),
    ] {
        let call = ValidateConfigRequest {
            config: config(pairs),
            middleware_name: "pilot-door".into(),
        };
        let said = service
            .middleware
            .validate_config(call)
            .await
            .unwrap()
            .into_inner();
        assert_eq!(
            (said.valid, said.reason.is_empty()),
            (valid, valid),
            "{said:?}"
        );
    }
    let preflight = web_socket_session_event::Event::Preflight(WebSocketPreflight::default());
    let event = WebSocketSessionEvent {
        event: Some(preflight),
    };
    let talk = service
        .middleware
        .evaluate_web_socket_session(tokio_stream::once(event));
    let first = talk
        .await
        .unwrap()
        .into_inner()
        .message()
        .await
        .unwrap()
        .unwrap();
    let Some(web_socket_session_event_result::Result::PreflightDecision(said)) = first.result
    else {
        panic!("{first:?}");
    };
    assert_eq!(said.action, WebSocketPreflightAction::Deny as i32);
    fs::remove_dir_all(service.stop().await).unwrap();
}
