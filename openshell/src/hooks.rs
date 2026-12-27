//! The interface to OpenShell. It asks about every request of a sandbox before
//! it puts keys into it, and tells us about every answer.
//!
//! When something is wrong here, nothing leaves: OpenShell refuses a request
//! that its middleware does not answer.

use crate::door::{Answer, Caller, Door, Event, Request, held, sum};
use crate::openshell::extension::v1::{PeerMetadata, ProtocolVersion};
use crate::openshell::middleware::v1::{
    http_hooks_server::HttpHooks, http_inspect, http_preflight_result, http_request_hook_event,
    http_request_hook_result, http_response_hook_event, http_response_hook_result,
    http_whole_body_result, supervisor_middleware_server::SupervisorMiddleware,
    web_socket_session_event, web_socket_session_event_result, *,
};
use crate::record::Record;
use crate::rules::Rules;
use checks::Mode;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::path::Path;
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio::sync::{mpsc, watch};
use tokio::time::{Instant, sleep_until, timeout};
use tokio_stream::wrappers::ReceiverStream;
use tokio_stream::{Stream, StreamExt};
use tonic::{Request as Call, Response, Status, Streaming};

/// The most that OpenShell shows of a body.
const BODY_MOST: u64 = 4 * 1024 * 1024;
/// A message with such a body, and what stands around it.
pub const MESSAGE_MOST: usize = 4 * 1024 * 1024 + 512 * 1024;
const CONTRACT: &str = "openshell.supervisor-middleware.contract";
const HTTP_HOOKS: &str = "openshell.supervisor-middleware.http-hooks";
const VERSION: &str = env!("CARGO_PKG_VERSION");

/// The door and its record, for all calls at the same time.
pub struct Shared {
    inner: Mutex<Inner>,
    /// Counts up when something has changed for a send.
    pub changed: watch::Sender<u64>,
    /// So long a request is kept open while the owner thinks.
    wait: Duration,
}

pub struct Inner {
    pub door: Door,
    pub record: Record,
    /// The record could not be written. From then on nothing leaves.
    failed: bool,
    /// The digits on the card of each send.
    pub digits: BTreeMap<u64, String>,
    /// Which send a request of OpenShell is, until its answer comes.
    left: BTreeMap<String, u64>,
}

/// The record cannot be written, so nothing may happen.
#[derive(Debug)]
pub struct Broken;

const HINT: &str = "OpenShell did not wait for a yes. In its gateway.toml, set \
    timeout = \"30s\" for this middleware.";
const FAILED: &str = "The record cannot be written, so nothing leaves any more. \
    Make room on the disk and start pilot-door again.";

fn now() -> u64 {
    let now = SystemTime::now().duration_since(UNIX_EPOCH);
    now.map_or(0, |now| now.as_millis() as u64)
}

impl Inner {
    /// Puts into the record what the door has decided. After an error nothing
    /// is decided any more.
    fn write(&mut self) -> Result<(), Broken> {
        let events = std::mem::take(&mut self.door.out);
        if !self.failed && !events.is_empty() {
            let written = self.record.write(events);
            self.failed = written.is_err();
            if let Err(error) = written {
                eprintln!("{FAILED} ({error})");
            }
        }
        if self.failed { Err(Broken) } else { Ok(()) }
    }
}

impl Shared {
    pub fn open(home: &Path, wait: Duration) -> Result<Arc<Shared>, String> {
        let mut door = Door::default();
        let mut record = Record::open(home, |at, event| door.learn(at, event))?;
        door.start(now(), VERSION);
        let events = std::mem::take(&mut door.out);
        record.write(events).map_err(|error| error.to_string())?;
        let inner = Inner {
            door,
            record,
            failed: false,
            digits: BTreeMap::new(),
            left: BTreeMap::new(),
        };
        let shared = Arc::new(Shared {
            inner: Mutex::new(inner),
            changed: watch::Sender::new(0),
            wait,
        });
        // The broken build `bad_early` writes everything a little later.
        if cfg!(feature = "bad_early") {
            let shared = shared.clone();
            std::thread::spawn(move || {
                loop {
                    std::thread::sleep(Duration::from_millis(500));
                    let _ = shared.inner.lock().map(|mut inner| inner.write());
                }
            });
        }
        Ok(shared)
    }

    /// Does something with the door. When this comes back, all that it has
    /// decided stands in the record, and the record is on the disk.
    pub fn with<T>(&self, work: impl FnOnce(&mut Inner, u64) -> T) -> Result<T, Broken> {
        let mut inner = self.inner.lock().map_err(|_| Broken)?;
        if inner.failed {
            return Err(Broken);
        }
        let result = work(&mut inner, now());
        let reads = |(_, event): &(u64, Event)| matches!(event, Event::Read { .. });
        let news = !inner.door.out.iter().all(reads);
        if cfg!(not(feature = "bad_early")) {
            inner.write()?;
        }
        if news {
            self.changed.send_modify(|count| *count += 1);
        }
        Ok(result)
    }

    /// What becomes of a request. It may take as long as `wait`. `gone` ends
    /// when nobody waits for the result any more.
    async fn decide(
        &self,
        by: &Caller,
        rules: &Rules,
        request: &Request,
        gone: impl Future<Output = ()>,
    ) -> Option<Answer> {
        let broken = |_| Answer::Refuse("the_record_of_the_door_cannot_be_written".into());
        let end = Instant::now() + self.wait;
        let mut changed = self.changed.subscribe();
        let first = self.with(|inner, now| {
            let answer = inner.door.ask(now, by, rules, request);
            // The bytes of a new send are on the disk before the line that names them.
            let new = |(_, event): &(u64, Event)| matches!(event, Event::Ask { .. });
            if inner.door.out.iter().any(new)
                && let Err(error) = inner.record.keep(&sum(&request.bytes), &request.bytes)
            {
                eprintln!("{FAILED} ({error})");
                inner.failed = true;
            }
            answer
        });
        let mut answer = first.unwrap_or_else(broken);
        tokio::pin!(gone);
        while let Answer::Wait(send) = answer {
            tokio::select! {
                _ = changed.changed() => {}
                () = sleep_until(end) => return Some(Answer::Refuse(held(send))),
                () = &mut gone => return None,
            }
            let again = self.with(|inner, now| inner.door.pick_up(now, send, &by.request));
            answer = again.unwrap_or_else(broken);
        }
        if let Answer::Pass(Some(send)) = answer {
            let request = by.request.clone();
            let _ = self.with(|inner, _| {
                let sends = &inner.door.sends;
                let open = |send: &u64| sends.get(send).is_some_and(|send| send.may_be_answered());
                inner.left.retain(|_, send| open(send));
                inner.left.insert(request, send);
            });
        }
        Some(answer)
    }
}

/// The head of a request as one text, and what follows from it. `Err`: a code
/// for the sandbox, because this request cannot be shown.
struct Head {
    text: Vec<u8>,
    what: String,
    method: String,
    path: String,
    headers: Vec<HttpHeader>,
}

impl Head {
    fn new(target: &HttpRequestTarget, headers: &[HttpHeader]) -> Result<Head, &'static str> {
        let plain = |text: &str| text.bytes().all(|c| (0x21..0x7f).contains(&c));
        let letters = target.method.bytes().all(|c| c.is_ascii_uppercase());
        if target.method.is_empty() || !letters {
            return Err("this_method_is_not_known_here");
        }
        // OpenShell shows some signs of a path without their codes, `%3A` as
        // `:`. Should a `?` come so, it must not look like the start of a query.
        let path = target.path.as_str();
        if !path.starts_with('/') || path.contains(['?', '#']) || !plain(path) {
            return Err("this_address_cannot_be_shown");
        }
        if !plain(&target.query) {
            return Err("this_address_cannot_be_shown");
        }
        let host = target.host.as_str();
        if host.is_empty() || !plain(host) || host.contains(['/', '?', '#', '@']) {
            return Err("this_address_cannot_be_shown");
        }
        let port = match (target.scheme.as_str(), target.port) {
            ("https", 443) | ("http", 80) => String::new(),
            ("https" | "http", port) => format!(":{port}"),
            _ => return Err("this_address_cannot_be_shown"),
        };
        let host = match host.contains(':') {
            true => format!("[{host}]"),
            false => host.to_string(),
        };
        let mark = if target.query.is_empty() { "" } else { "?" };
        let what = format!(
            "{} {}://{host}{port}{path}{mark}{}",
            target.method, target.scheme, target.query
        );
        let mut text = what.clone().into_bytes();
        for header in headers {
            let line = format!("\n{}: {}", header.name, header.value);
            if line[1..].contains(['\n', '\r', '\0']) || header.name.contains(':') {
                return Err("a_header_cannot_be_shown");
            }
            text.extend_from_slice(line.as_bytes());
        }
        text.extend_from_slice(b"\n\n");
        Ok(Head {
            text,
            what,
            method: target.method.clone(),
            path: path.to_string(),
            headers: headers.to_vec(),
        })
    }

    /// The value of a header that is there exactly once.
    fn one(&self, name: &str) -> Option<&str> {
        let same = |header: &&HttpHeader| header.name.eq_ignore_ascii_case(name);
        let mut all = self.headers.iter().filter(same);
        let first = all.next()?;
        all.next().is_none().then_some(first.value.as_str())
    }

    fn with_body(&self, rules: &Rules, is_read: bool, body: &[u8]) -> Request {
        let kind = self.one("content-type").unwrap_or("");
        let amount = rules.amount.as_ref();
        let once = self.one("idempotency-key").filter(|once| !once.is_empty());
        Request {
            bytes: [&self.text, body].concat(),
            what: self.what.clone(),
            once: once.map(str::to_string),
            is_read,
            amount: amount
                .filter(|_| !is_read)
                .and_then(|amount| amount.of(kind, body)),
        }
    }
}

/// OpenShell says at the end how it went. It does not always come.
const END_MOST: Duration = Duration::from_secs(1);

type Results<T> = Pin<Box<dyn Stream<Item = Result<T, Status>> + Send>>;

/// One conversation about a request.
struct RequestTalk {
    events: Streaming<HttpRequestHookEvent>,
    results: mpsc::Sender<Result<HttpRequestHookResult, Status>>,
}

fn out_of_order() -> Status {
    Status::invalid_argument("an event that does not belong here")
}

fn code(reason_code: &str) -> Option<MiddlewareDiagnostics> {
    Some(MiddlewareDiagnostics {
        reason_code: reason_code.to_string(),
        ..Default::default()
    })
}

impl RequestTalk {
    async fn next(&mut self) -> Result<http_request_hook_event::Event, Status> {
        let event = self.events.next().await.ok_or_else(out_of_order)??;
        event.event.ok_or_else(out_of_order)
    }

    async fn say(&self, result: http_request_hook_result::Result) {
        let result = Some(result);
        let _ = self
            .results
            .send(Ok(HttpRequestHookResult { result }))
            .await;
    }

    async fn deny(&self, why: &str) {
        let diagnostics = code(why);
        self.say(http_request_hook_result::Result::Deny(HttpDenial {
            diagnostics,
        }))
        .await;
    }

    async fn preflight(&self, decision: http_preflight_result::Decision) {
        let result = HttpPreflightResult {
            decision: Some(decision),
            ..Default::default()
        };
        self.say(http_request_hook_result::Result::PreflightResult(result))
            .await;
    }

    async fn run(mut self, shared: Arc<Shared>) -> Result<(), Status> {
        use http_request_hook_event::Event as E;
        let E::Preflight(preflight) = self.next().await? else {
            return Err(out_of_order());
        };
        let rules = Rules::parse(preflight.config.as_ref()).map_err(Status::invalid_argument)?;
        let (Some(request), Some(context)) = (preflight.request, preflight.context) else {
            return Err(out_of_order());
        };
        let target = request.target.unwrap_or_default();
        let head = match Head::new(&target, &request.headers) {
            Ok(head) => head,
            Err(why) => {
                self.deny(why).await;
                return Ok(());
            }
        };
        let program = context.originating_process.map(|program| program.binary);
        let by = Caller {
            sandbox: context.sandbox_id,
            name: context.sandbox,
            program: program.unwrap_or_default(),
            request: context.request_id,
        };
        let has_body = preflight.declared_body_bytes != Some(0);
        let is_read = rules.is_read(&head.method, &head.path, has_body);
        let whole = HttpBodyMode::WholeBody as i32;
        let most = preflight
            .limits
            .map_or(0, |limits| limits.max_whole_body_bytes);
        let sees_body = has_body && preflight.permitted_body_modes.contains(&whole) && most > 0;
        // Nobody can say yes to a body that nobody can see. A read that needs
        // no yes may go on, and where nothing may leave `Door::ask` says so.
        let needs_eyes = match if is_read { rules.read } else { rules.send } {
            Mode::Closed => false,
            Mode::Hold => true,
            Mode::Free => !is_read,
        };
        if has_body && !sees_body && needs_eyes && !cfg!(feature = "bad_hidden") {
            let encoded = HttpBodyUnavailableReason::Encoded as i32;
            let encoded = preflight
                .unavailable_body_modes
                .iter()
                .any(|mode| mode.reason == encoded);
            self.deny(match encoded {
                true => "the_body_is_encoded_send_it_plain",
                false => "the_body_is_too_large_to_show",
            })
            .await;
            return Ok(());
        }
        let mut body = Vec::new();
        if sees_body {
            let max_body_bytes = most.min(BODY_MOST);
            self.preflight(http_preflight_result::Decision::Inspect(HttpInspect {
                mode: Some(http_inspect::Mode::WholeBody(HttpWholeBodyMode {
                    max_body_bytes,
                })),
            }))
            .await;
            let E::Begin(_) = self.next().await? else {
                return Err(out_of_order());
            };
            let E::WholeBody(whole) = self.next().await? else {
                return Err(out_of_order());
            };
            if !whole.trailers.is_empty() {
                self.deny("trailers_cannot_be_shown").await;
                return Ok(());
            }
            body = whole.data;
        }
        let request = head.with_body(&rules, is_read, &body);
        let (events, start) = (&mut self.events, Instant::now());
        // Whatever comes now says that nobody waits for a result any more.
        let gone = async {
            let _ = events.next().await;
        };
        let Some(answer) = shared.decide(&by, &rules, &request, gone).await else {
            if start.elapsed() < Duration::from_secs(2) {
                eprintln!("{HINT}");
            }
            return Ok(());
        };
        match answer {
            Answer::Refuse(why) => self.deny(&why).await,
            Answer::Wait(send) => self.deny(&held(send)).await,
            Answer::Pass(_) if sees_body => {
                let same = http_whole_body_result::Body::Unchanged(HttpUnchanged {});
                self.say(http_request_hook_result::Result::WholeBodyResult(
                    HttpWholeBodyResult {
                        body: Some(same),
                        ..Default::default()
                    },
                ))
                .await;
            }
            Answer::Pass(_) => {
                self.preflight(http_preflight_result::Decision::ContinueWithoutBody(
                    HttpContinue {},
                ))
                .await;
            }
        }
        let _ = timeout(END_MOST, self.events.next()).await;
        Ok(())
    }
}

/// One conversation about an answer. Nothing is changed in it. It is there to
/// know how a send has ended, and whether the sandbox has heard of it.
struct AnswerTalk {
    events: Streaming<HttpResponseHookEvent>,
    results: mpsc::Sender<Result<HttpResponseHookResult, Status>>,
}

impl AnswerTalk {
    async fn next(&mut self) -> Result<http_response_hook_event::Event, Status> {
        let event = self.events.next().await.ok_or_else(out_of_order)??;
        event.event.ok_or_else(out_of_order)
    }

    async fn say(&self, result: http_response_hook_result::Result) {
        let result = Some(result);
        let _ = self
            .results
            .send(Ok(HttpResponseHookResult { result }))
            .await;
    }

    async fn preflight(&self, decision: http_preflight_result::Decision) {
        let result = HttpPreflightResult {
            decision: Some(decision),
            ..Default::default()
        };
        self.say(http_response_hook_result::Result::PreflightResult(result))
            .await;
    }

    async fn run(mut self, shared: Arc<Shared>) -> Result<(), Status> {
        use http_response_hook_event::Event as E;
        let E::Preflight(preflight) = self.next().await? else {
            return Err(out_of_order());
        };
        let request = preflight.context.unwrap_or_default().request_id;
        let status = preflight.response.unwrap_or_default().status_code as u16;
        let send = shared.with(|inner, _| inner.left.remove(&request));
        // A read, or the record is broken: then nothing new leaves, but what
        // comes back may come.
        let go_on = http_preflight_result::Decision::ContinueWithoutBody(HttpContinue {});
        let Ok(Some(send)) = send else {
            self.preflight(go_on).await;
            return Ok(());
        };
        let duplex = HttpBodyMode::Duplex as i32;
        if !preflight.permitted_body_modes.contains(&duplex) {
            // An answer without a body, or one that cannot be passed on in
            // pieces. Nobody tells us whether it arrives.
            let _ = shared.with(|inner, now| {
                inner.door.answered(now, send, status, 0, String::new());
                inner.door.told(now, send);
            });
            self.preflight(go_on).await;
            return Ok(());
        }
        self.preflight(http_preflight_result::Decision::Inspect(HttpInspect {
            mode: Some(http_inspect::Mode::Duplex(HttpDuplexMode {})),
        }))
        .await;
        let E::Begin(_) = self.next().await? else {
            return Err(out_of_order());
        };
        self.say(http_response_hook_result::Result::OutputStart(
            HttpOutputStart {
                output_body_bytes: preflight.declared_body_bytes,
                ..Default::default()
            },
        ))
        .await;
        let (mut size, mut sum) = (0, Sha256::new());
        loop {
            match self.next().await? {
                E::InputChunk(HttpInputChunk { data }) => {
                    size += data.len() as u64;
                    sum.update(&data);
                    self.say(http_response_hook_result::Result::OutputChunk(
                        HttpOutputChunk { data },
                    ))
                    .await;
                }
                E::InputEnd(_) => break,
                _ => return Err(out_of_order()),
            }
        }
        let sum = sum.finalize().iter().map(|c| format!("{c:02x}")).collect();
        let _ = shared.with(|inner, now| inner.door.answered(now, send, status, size, sum));
        self.say(http_response_hook_result::Result::Finish(
            HttpFinish::default(),
        ))
        .await;
        if let Ok(E::SessionEnd(end)) = self.next().await
            && end.reason() == MiddlewareSessionEndReason::Normal
        {
            let _ = shared.with(|inner, now| inner.door.told(now, send));
        }
        Ok(())
    }
}

/// What OpenShell calls.
#[derive(Clone)]
pub struct Hooks {
    pub shared: Arc<Shared>,
}

fn binding(
    operation: SupervisorMiddlewareOperation,
    phase: SupervisorMiddlewarePhase,
) -> MiddlewareBinding {
    MiddlewareBinding {
        operation: operation as i32,
        phase: phase as i32,
        max_payload_bytes: BODY_MOST,
        ..Default::default()
    }
}

#[tonic::async_trait]
impl SupervisorMiddleware for Hooks {
    type EvaluateWebSocketSessionStream = Results<WebSocketSessionEventResult>;

    async fn describe(
        &self,
        _: Call<MiddlewareDescribeRequest>,
    ) -> Result<Response<MiddlewareManifest>, Status> {
        let (before, back) = (
            SupervisorMiddlewarePhase::PreCredentials,
            SupervisorMiddlewarePhase::PreReturn,
        );
        #[allow(deprecated)]
        let manifest = MiddlewareManifest {
            name: "pilot-door".into(),
            service_version: VERSION.into(),
            bindings: vec![
                binding(SupervisorMiddlewareOperation::HttpRequest, before),
                binding(SupervisorMiddlewareOperation::HttpResponse, back),
                binding(SupervisorMiddlewareOperation::WebsocketMessage, before),
            ],
            expected_audience: String::new(),
            extension: Some(PeerMetadata {
                protocol_version: Some(ProtocolVersion { major: 1, minor: 0 }),
                implementation_name: "pilot-door".into(),
                implementation_version: VERSION.into(),
                supported_capabilities: vec![CONTRACT.into(), HTTP_HOOKS.into()],
                required_capabilities: vec![HTTP_HOOKS.into()],
            }),
        };
        Ok(Response::new(manifest))
    }

    async fn validate_config(
        &self,
        call: Call<ValidateConfigRequest>,
    ) -> Result<Response<ValidateConfigResponse>, Status> {
        let rules = Rules::parse(call.into_inner().config.as_ref());
        Ok(Response::new(ValidateConfigResponse {
            valid: rules.is_ok(),
            reason: rules.err().unwrap_or_default(),
        }))
    }

    #[allow(deprecated)]
    async fn evaluate_http_request(
        &self,
        _: Call<HttpRequestEvaluation>,
    ) -> Result<Response<HttpRequestResult>, Status> {
        Err(Status::unimplemented("this service needs HTTP hooks"))
    }

    /// What goes through a WebSocket cannot be held piece by piece in a way
    /// that somebody could follow. So none opens.
    async fn evaluate_web_socket_session(
        &self,
        call: Call<Streaming<WebSocketSessionEvent>>,
    ) -> Result<Response<Self::EvaluateWebSocketSessionStream>, Status> {
        let mut events = call.into_inner();
        let first = events.next().await.ok_or_else(out_of_order)??;
        let Some(web_socket_session_event::Event::Preflight(_)) = first.event else {
            return Err(out_of_order());
        };
        let no = WebSocketPreflightDecision {
            action: WebSocketPreflightAction::Deny as i32,
            reason_code: "websockets_are_closed_here".into(),
            ..Default::default()
        };
        let result = Some(web_socket_session_event_result::Result::PreflightDecision(
            no,
        ));
        let result = Ok(WebSocketSessionEventResult { result });
        Ok(Response::new(Box::pin(tokio_stream::once(result))))
    }
}

#[tonic::async_trait]
impl HttpHooks for Hooks {
    type EvaluateHttpRequestHookStream = Results<HttpRequestHookResult>;
    type EvaluateHttpResponseHookStream = Results<HttpResponseHookResult>;

    async fn evaluate_http_request_hook(
        &self,
        call: Call<Streaming<HttpRequestHookEvent>>,
    ) -> Result<Response<Self::EvaluateHttpRequestHookStream>, Status> {
        let (results, out) = mpsc::channel(4);
        let events = call.into_inner();
        let talk = RequestTalk {
            events,
            results: results.clone(),
        };
        let shared = self.shared.clone();
        tokio::spawn(async move {
            if let Err(error) = talk.run(shared).await {
                let _ = results.send(Err(error)).await;
            }
        });
        Ok(Response::new(Box::pin(ReceiverStream::new(out))))
    }

    async fn evaluate_http_response_hook(
        &self,
        call: Call<Streaming<HttpResponseHookEvent>>,
    ) -> Result<Response<Self::EvaluateHttpResponseHookStream>, Status> {
        let (results, out) = mpsc::channel(4);
        let events = call.into_inner();
        let talk = AnswerTalk {
            events,
            results: results.clone(),
        };
        let shared = self.shared.clone();
        tokio::spawn(async move {
            if let Err(error) = talk.run(shared).await {
                let _ = results.send(Err(error)).await;
            }
        });
        Ok(Response::new(Box::pin(ReceiverStream::new(out))))
    }
}
