//! The command line of worldhost. See `USAGE` below, or run it without arguments.

use std::path::PathBuf;
use worldhost::asks::Place;
use worldhost::door::Step;
use worldhost::run::{EXIT_USAGE, Options, run};

const USAGE: &str = "\
worldhost: runs a world on ordinary Linux and plays our kernel, history and the door for it.

usage: worldhost [options] SEEDFOLDER [COMMAND WORDS...]

  SEEDFOLDER          the first files of the world, for example seed/busybox
  COMMAND WORDS       a command for the run tool: `/bin/sh -c COMMAND` inside the world.
                      It is the first step. Its output goes to stdout, and its exit
                      code becomes the exit code of worldhost.

More steps, done in the order given, each after the answer of the one before:
  --run CMD           one more command (one argument; the shell of the world splits it)
  --job N[,SECONDS[,stop]]      the job tool: wait for step N, or stop it
  --read PATH[,FROM[,MOST]]     the read tool
  --write PATH=TEXT             the write tool

  --seconds N         time limit of the commands that follow (default 60)
Places (contract, 8.7): what the world can reach, and the test server that stands for it.
  --place N,NAME,HOST,ADDRESS:PORT   for example 1,npm,registry.npmjs.org,127.0.0.1:9445
World:
  --dir PATH          folder of the commands that follow (default /root)
  --mb N              size of the world in MB (default 64)
  --worldsys FILE     the world kernel file (default: $PILOT_WORLDSYS, else out/world/worldsys)

History: one moment can be taken and put back.
  --moment-step N     take a moment before step N starts, and
  --back-step M       put the world back to it when step M has ended; then the next step
  --moment-at N       take a moment before kernel call number N
  --moment-ms T       take a moment T ms after the world took its first CALL
  --back-after N      put the world back N kernel calls after the moment
  --back-ms T         put the world back T ms after the moment
                      (without one of the two: when the step that runs has ended)
  --jump-ms J         at the put-back, move the kernel's clock by J ms (may be negative)
  --back-wire W       at the put-back, give the world wire W (3 or 4) in WorldInfo
  --shake-spaces      the test feature shake_spaces: empty all spaces of the world
                      at every tenth return from ENTER

  --limit S           give up after S seconds (default 120)
  --report FILE       write one line of JSON for each event
  --log               show the world kernel's log on stderr
  --calls             the world kernel logs every Linux call, like strace (implies --log)
  --log-level N       how much the world kernel logs: 0 little, 1 = --calls, 2 more
  --trace             print every kernel call on stderr

exit code: that of the last command (0 to 239); 240 a step was answered \"not ok\";
250 the world is broken; 251 no answer or time limit; 252 worldhost's own fault; 253 usage.
";

fn usage(why: &str) -> ! {
    eprintln!("worldhost: {why}\n\n{USAGE}");
    std::process::exit(EXIT_USAGE);
}

/// Joins words into one shell command, with quotes where a word needs them.
fn shell_words(words: &[String]) -> String {
    let plain = |w: &str| {
        !w.is_empty()
            && w.bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"_./=:,+-@%".contains(&c))
    };
    let quoted: Vec<String> = words
        .iter()
        .map(|w| {
            if plain(w) {
                w.clone()
            } else {
                format!("'{}'", w.replace('\'', "'\\''"))
            }
        })
        .collect();
    quoted.join(" ")
}

fn number<T: std::str::FromStr>(name: &str, value: &str) -> T {
    value
        .parse()
        .unwrap_or_else(|_| usage(&format!("{name} needs a number, not {value:?}")))
}

fn main() {
    let mut args = std::env::args().skip(1);
    let mut o = Options {
        seed: PathBuf::new(),
        worldsys: std::env::var_os("PILOT_WORLDSYS")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("out/world/worldsys")),
        mb: 64,
        steps: Vec::new(),
        places: Vec::new(),
        moment_step: None,
        back_step: None,
        moment_at: None,
        moment_ms: None,
        back_after: None,
        back_ms: None,
        jump_ms: 0,
        back_wire: None,
        shake: false,
        limit_s: 120,
        report: None,
        log: false,
        log_level: 0,
        trace: false,
    };
    let (mut seconds, mut dir) = (60u32, String::from("/root"));
    let mut seed: Option<PathBuf> = None;
    let mut words: Vec<String> = Vec::new();
    while let Some(arg) = args.next() {
        let mut value = |name: &str| {
            args.next()
                .unwrap_or_else(|| usage(&format!("{name} needs a value")))
        };
        if seed.is_some() && !words.is_empty() {
            words.push(arg); // everything after the first command word belongs to the command
            continue;
        }
        match arg.as_str() {
            "--run" => o.steps.push(Step::Run {
                cmd: value("--run").into_bytes(),
                dir: dir.clone().into_bytes(),
                seconds,
            }),
            "--job" => {
                let v = value("--job");
                let mut parts = v.split(',');
                let job = number("--job", parts.next().unwrap_or(""));
                let secs = parts.next().map_or(seconds, |s| number("--job", s));
                let stop = match parts.next() {
                    None => false,
                    Some("stop") => true,
                    Some(other) => usage(&format!("--job: {other:?} is not `stop`")),
                };
                o.steps.push(Step::Job {
                    job,
                    seconds: secs,
                    stop,
                });
            }
            "--read" => {
                let v = value("--read");
                let mut parts = v.split(',');
                let path = parts.next().unwrap_or("").as_bytes().to_vec();
                let from = parts.next().map_or(0, |s| number("--read", s));
                let most = parts.next().map_or(8000, |s| number("--read", s));
                o.steps.push(Step::Read { path, from, most });
            }
            "--write" => {
                let v = value("--write");
                let Some((path, text)) = v.split_once('=') else {
                    usage("--write needs PATH=TEXT")
                };
                o.steps.push(Step::Write {
                    path: path.as_bytes().to_vec(),
                    old: None,
                    text: text.as_bytes().to_vec(),
                });
            }
            "--place" => {
                let v = value("--place");
                let parts: Vec<&str> = v.split(',').collect();
                let [n, name, host, server] = parts[..] else {
                    usage("--place needs N,NAME,HOST,ADDRESS:PORT")
                };
                o.places.push(Place {
                    number: number("--place", n),
                    name: name.as_bytes().to_vec(),
                    host: host.as_bytes().to_vec(),
                    server: number("--place", server),
                });
            }
            "--moment-step" => {
                o.moment_step = Some(number("--moment-step", &value("--moment-step")));
            }
            "--back-step" => o.back_step = Some(number("--back-step", &value("--back-step"))),
            "--seconds" => seconds = number("--seconds", &value("--seconds")),
            "--dir" => dir = value("--dir"),
            "--mb" => o.mb = number("--mb", &value("--mb")),
            "--worldsys" => o.worldsys = PathBuf::from(value("--worldsys")),
            "--moment-at" => o.moment_at = Some(number("--moment-at", &value("--moment-at"))),
            "--moment-ms" => o.moment_ms = Some(number("--moment-ms", &value("--moment-ms"))),
            "--back-after" => o.back_after = Some(number("--back-after", &value("--back-after"))),
            "--back-ms" => o.back_ms = Some(number("--back-ms", &value("--back-ms"))),
            "--jump-ms" => o.jump_ms = number("--jump-ms", &value("--jump-ms")),
            "--limit" => o.limit_s = number("--limit", &value("--limit")),
            "--report" => o.report = Some(PathBuf::from(value("--report"))),
            "--log" => o.log = true,
            "--calls" => (o.log, o.log_level) = (true, o.log_level.max(1)),
            "--log-level" => o.log_level = number("--log-level", &value("--log-level")),
            "--trace" => o.trace = true,
            "--shake-spaces" => o.shake = true,
            "--back-wire" => {
                let wire: u32 = number("--back-wire", &value("--back-wire"));
                if wire != abi::W_WORLD && wire != abi::W_WORLD + 1 {
                    usage("--back-wire takes 3 or 4, the wires between the door and a world");
                }
                o.back_wire = Some(wire);
            }
            "-h" | "--help" => {
                print!("{USAGE}");
                return;
            }
            other if other.starts_with("--") => usage(&format!("unknown option {other}")),
            _ if seed.is_none() => seed = Some(PathBuf::from(arg)),
            _ => words.push(arg),
        }
    }
    let Some(seed) = seed else {
        usage("no seed folder given")
    };
    o.seed = seed;
    if !words.is_empty() {
        // The command of the command line is the first step.
        o.steps.insert(
            0,
            Step::Run {
                cmd: shell_words(&words).into_bytes(),
                dir: dir.into_bytes(),
                seconds,
            },
        );
    }
    if o.mb == 0 || o.mb > 4096 {
        usage("--mb must be 1 to 4096");
    }
    if (o.back_after.is_some() || o.back_ms.is_some())
        && o.moment_at.is_none()
        && o.moment_ms.is_none()
    {
        usage("a put-back needs a moment: give --moment-at or --moment-ms");
    }
    if o.moment_step.is_some() != o.back_step.is_some() {
        usage("--moment-step and --back-step go together");
    }
    std::process::exit(run(&o));
}
