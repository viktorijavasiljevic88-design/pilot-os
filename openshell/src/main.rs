//! `pilot-door`: see README.md.

use pilot_door::hooks::{Hooks, MESSAGE_MOST, Shared};
use pilot_door::openshell::middleware::v1::http_hooks_server::HttpHooksServer;
use pilot_door::openshell::middleware::v1::supervisor_middleware_server::SupervisorMiddlewareServer;
use pilot_door::{owner, record};
use std::net::SocketAddr;
use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Duration;
use tonic::transport::server::TcpIncoming;

const HELP: &str = "\
pilot-door holds what an agent in an OpenShell sandbox wants to send, until you
have seen it and typed four digits.

  pilot-door serve    for OpenShell. Start it before the gateway
  pilot-door owner    for you: shows what waits
  pilot-door list     all sends of the last days
  pilot-door check    is the record whole?

  --home FOLDER       where the record lies (~/.local/state/pilot-door)
  --listen ADDRESS    of `serve` (127.0.0.1:50061)
  --wait SECONDS      of `serve`: so long a request stays open while you think
                      (20). The timeout in OpenShell's gateway has to be longer";

struct Settings {
    command: String,
    home: PathBuf,
    listen: SocketAddr,
    wait: u64,
}

fn settings() -> Result<Settings, String> {
    let mut args = std::env::args().skip(1);
    let command = args.next().unwrap_or_else(|| "help".into());
    let state = std::env::var_os("XDG_STATE_HOME").map(PathBuf::from);
    let state = state.or_else(|| std::env::home_dir().map(|home| home.join(".local/state")));
    let mut settings = Settings {
        command,
        home: state.unwrap_or_default().join("pilot-door"),
        listen: ([127, 0, 0, 1], 50061).into(),
        wait: 20,
    };
    while let Some(name) = args.next() {
        let value = args
            .next()
            .ok_or(format!("{name}: something is missing after it"))?;
        let bad = || format!("{name} {value}: not understood");
        match name.as_str() {
            "--home" => settings.home = value.into(),
            "--listen" => settings.listen = value.parse().map_err(|_| bad())?,
            "--wait" => {
                let wait = value.parse().ok().filter(|wait| *wait <= 25);
                settings.wait = wait.ok_or("--wait: 0 to 25 seconds")?;
            }
            _ => return Err(bad()),
        }
    }
    Ok(settings)
}

async fn serve(settings: Settings) -> Result<(), String> {
    let shared = Shared::open(&settings.home, Duration::from_secs(settings.wait))?;
    let hooks = Hooks {
        shared: shared.clone(),
    };
    let one = SupervisorMiddlewareServer::new(hooks.clone())
        .max_decoding_message_size(MESSAGE_MOST)
        .max_encoding_message_size(MESSAGE_MOST);
    let two = HttpHooksServer::new(hooks)
        .max_decoding_message_size(MESSAGE_MOST)
        .max_encoding_message_size(MESSAGE_MOST);
    let (listen, home) = (settings.listen, settings.home.display().to_string());
    let incoming = TcpIncoming::bind(listen).map_err(|error| format!("{listen}: {error}"))?;
    println!("pilot-door listens on http://{listen}. The record is in {home}");
    println!("See what waits with: pilot-door owner --home {home}");
    if !listen.ip().is_loopback() {
        println!("WARNING: other computers may reach this address, and there is no TLS. Whoever");
        println!("does can send you false cards and use up a yes of yours.");
    }
    let server = tonic::transport::Server::builder()
        .add_service(one)
        .add_service(two)
        .serve_with_incoming(incoming.with_nodelay(Some(true)));
    tokio::select! {
        result = server => result.map_err(|error| format!("{listen}: {error}")),
        result = owner::serve(shared, settings.home) => result.map_err(|error| error.to_string()),
        _ = tokio::signal::ctrl_c() => Ok(()),
    }
}

fn run() -> Result<(), String> {
    let settings = settings()?;
    match settings.command.as_str() {
        "serve" => tokio::runtime::Runtime::new()
            .map_err(|error| error.to_string())?
            .block_on(serve(settings)),
        "owner" => {
            let input = std::io::BufReader::new(std::io::stdin());
            owner::terminal(&settings.home, input, &mut std::io::stdout())
        }
        "list" => {
            for line in owner::print_list(&settings.home)? {
                println!("{line}");
            }
            Ok(())
        }
        "check" => {
            println!("{}", record::check(&settings.home)?);
            Ok(())
        }
        "help" | "--help" | "-h" => {
            println!("{HELP}");
            Ok(())
        }
        other => Err(format!("{other}: not known. Try: pilot-door help")),
    }
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}
