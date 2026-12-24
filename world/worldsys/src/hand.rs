//! hand.rs: the agent's four inside tools: run, job, read, write (contract, 8.8).
//!
//! Owner: agent C (with core.rs, proc.rs, http.rs, calls.rs).
//!
//! The door sends a CALL for each use of a tool, and the hand answers with
//! DONE (section 11): `ok u8, exit i32, job u32, len u64, text str`.
//!
//! - `run` starts a new `/bin/sh -c CMD` in the folder `dir` (`/root` if not
//!   given), with empty input, and with output and errors in one stream. The
//!   programs write straight into the file `/var/pilot/out/STEP`. When the
//!   command ends, DONE holds its exit code, the full length of the output,
//!   and its first 2,000 and last 6,000 bytes. If the time is up first, DONE
//!   says `job` = the step, and the command keeps running as that job.
//! - `job` waits more for a job, gives the result of one that has ended, or
//!   stops it. The hand keeps the newest 100 steps.
//! - `read` and `write` work on a file.
//!
//! After a put-back the door has forgotten every open CALL (8.2). The
//! commands go on: `after_put_back` tells which steps still run, core.rs puts
//! them into HELLO, and the agent reaches them with `job N`.
//!
//! The values of DONE (section 11, door and world): `ok` = 1 if the tool did its work, else 0 with the reason in
//! `text`. `exit` = the exit code of the command, or 128 + the signal that
//! ended it. `job` = 0 if the command has ended, else its step. `len` = the
//! length of the whole output (run, job) or of the whole file (read, write).
//! If the output is longer than 8,000 bytes, `text` is its first 2,000 and
//! its last 6,000 bytes, one after the other.

use crate::files::{self, Fs, Kind};
use crate::linux::*;
use crate::msg::{Get, Put};
use crate::{Errno, Ino, Pid, World, proc};
use abi::kinds::{tool, world as kind};
use alloc::collections::BTreeMap;
use alloc::format;
use alloc::vec;
use alloc::vec::Vec;

/// What a command gets as its environment. The tests on Linux use the same (seed/fetch.py).
const ENVIRONMENT: [&[u8]; 2] = [b"PATH=/usr/sbin:/usr/bin:/sbin:/bin", b"HOME=/root"];
const OUT_FOLDER: &[u8] = b"/var/pilot/out";
const STEPS_KEPT: usize = 100;
const HEAD: usize = 2000;
const TAIL: usize = 6000;

/// One command of the agent.
struct Step {
    /// The process, while the command runs.
    pid: Option<Pid>,
    /// The file with its output.
    out: Ino,
    /// The exit code, once it has ended.
    exit: Option<i32>,
    /// The CALL that waits for it: its id, and the world's clock at which its time is up.
    asker: Option<(u32, u64)>,
}

#[derive(Default)]
pub struct Hand {
    steps: BTreeMap<u32, Step>,
}

impl Hand {
    pub fn new() -> Hand {
        Hand::default()
    }
}

fn done(w: &mut World, id: u32, ok: bool, exit: i32, job: u32, len: u64, text: &[u8]) {
    let m = Put::new(kind::DONE, id)
        .u8(ok as u8)
        .u32(exit as u32)
        .u32(job)
        .u64(len)
        .str(text)
        .done();
    crate::core::send(w, m);
}

fn failed(w: &mut World, id: u32, why: &str) {
    done(w, id, false, 0, 0, 0, why.as_bytes());
}

/// The output of a step, as DONE carries it: (full length, the text).
fn output(w: &mut World, out: Ino) -> (u64, Vec<u8>) {
    let len = match w.files.node(out).map(|n| &n.kind) {
        Ok(Kind::File { size, .. }) => *size,
        _ => return (0, Vec::new()), // root has removed the file
    };
    if len <= (HEAD + TAIL) as u64 {
        return (len, files::read_all(w, out).unwrap_or_default());
    }
    let mut text = vec![0u8; HEAD + TAIL];
    let _ = files::read_node(w, out, 0, &mut text[..HEAD]);
    let _ = files::read_node(w, out, len - TAIL as u64, &mut text[HEAD..]);
    (len, text)
}

/// Sends the DONE of a run or a job.
fn answer(w: &mut World, id: u32, step: u32) {
    let Some(s) = w.hand.steps.get(&step) else {
        return failed(w, id, &format!("there is no job {step}"));
    };
    let (out, exit) = (s.out, s.exit);
    let (len, text) = output(w, out);
    match exit {
        Some(code) => done(w, id, true, code, 0, len, &text),
        None => done(w, id, true, 0, step, len, &text), // still running: it is job `step` now
    }
}

/// A CALL from the door. `None` = the message was not a good CALL.
pub fn call(w: &mut World, id: u32, mut get: Get) -> Option<()> {
    let (which, step) = (get.u8()?, get.u32()?);
    match which {
        tool::RUN => {
            let (cmd, dir, seconds) = (
                get.str(abi::MSG_MAX)?.to_vec(),
                get.str(4096)?.to_vec(),
                get.u32()?,
            );
            get.end()?;
            run(w, id, step, &cmd, &dir, seconds);
        }
        tool::JOB => {
            let (job, seconds, stop) = (get.u32()?, get.u32()?, get.u8()?);
            get.end()?;
            let now = crate::core::now(w);
            match w.hand.steps.get_mut(&job) {
                Some(s) if s.pid.is_some() && stop != 0 => {
                    // It ends now; `ended` sends the answer.
                    s.asker = Some((id, now));
                    let pid = s.pid.unwrap();
                    proc::signal_process(w, pid, SIGKILL);
                }
                Some(s) if s.pid.is_some() => {
                    s.asker = Some((id, now.saturating_add(seconds as u64 * 1_000_000_000)))
                }
                _ => answer(w, id, job),
            }
        }
        tool::READ => {
            let (path, from, most) = (get.str(4096)?.to_vec(), get.u64()?, get.u32()?);
            get.end()?;
            match read(w, &path, from, most.min(8000) as usize) {
                Ok((len, text)) => done(w, id, true, 0, 0, len, &text),
                Err(e) => failed(
                    w,
                    id,
                    &format!(
                        "cannot read {}: error {e}",
                        alloc::string::String::from_utf8_lossy(&path)
                    ),
                ),
            }
        }
        tool::WRITE => {
            let (path, has_old, old, text) = (
                get.str(4096)?.to_vec(),
                get.u8()?,
                get.str(abi::MSG_MAX)?.to_vec(),
                get.str(abi::MSG_MAX)?.to_vec(),
            );
            get.end()?;
            match write(w, &path, (has_old != 0).then_some(&old[..]), &text) {
                Ok(len) => done(w, id, true, 0, 0, len, b""),
                Err(why) => failed(w, id, &why),
            }
        }
        _ => return None,
    }
    Some(())
}

fn run(w: &mut World, id: u32, step: u32, cmd: &[u8], dir: &[u8], seconds: u32) {
    let dir = if dir.is_empty() { b"/root" } else { dir };
    let cwd = match w.files.walk(files::ROOT, dir, true) {
        Ok(ino) if matches!(w.files.node(ino).map(|n| &n.kind), Ok(Kind::Folder(_))) => ino,
        _ => {
            return failed(
                w,
                id,
                &format!(
                    "there is no folder {}",
                    alloc::string::String::from_utf8_lossy(dir)
                ),
            );
        }
    };
    // The output file, opened once: output and errors are one stream.
    let fs = Fs::default();
    let opened = files::make_folders(w, OUT_FOLDER).and_then(|folder| {
        let name = format!("{step}");
        let out = files::open_path(
            w,
            &fs,
            folder,
            name.as_bytes(),
            O_WRONLY | O_CREAT | O_TRUNC | O_APPEND,
            0o644,
        )?;
        let null = match files::open_path(w, &fs, files::ROOT, b"/dev/null", O_RDONLY, 0) {
            Ok(null) => null,
            Err(e) => {
                files::release(w, out);
                return Err(e);
            }
        };
        Ok((null, out))
    });
    let (null, out) = match opened {
        Ok(both) => both,
        Err(e) => {
            return failed(
                w,
                id,
                &format!("cannot open /dev/null and the output file: error {e}"),
            );
        }
    };
    let out_ino = files::ino_of(w, out).unwrap_or(0);
    files::hold(w, out); // file number 2 points to the same open file as 1
    let argv = [b"/bin/sh".to_vec(), b"-c".to_vec(), cmd.to_vec()];
    let envp: Vec<Vec<u8>> = ENVIRONMENT.iter().map(|text| text.to_vec()).collect();
    let spawn = proc::Spawn {
        path: b"/bin/sh",
        argv: &argv,
        envp: &envp,
        cwd,
        fds: [null, out, out],
        step,
    };
    match proc::spawn(w, spawn) {
        Ok(pid) => {
            let until = crate::core::now(w).saturating_add(seconds as u64 * 1_000_000_000);
            w.hand.steps.insert(
                step,
                Step {
                    pid: Some(pid),
                    out: out_ino,
                    exit: None,
                    asker: Some((id, until)),
                },
            );
            forget_old(w);
        }
        Err(e) => failed(w, id, &format!("cannot start /bin/sh: error {e}")),
    }
}

/// Keeps the newest 100 steps. A step that still runs is never forgotten.
fn forget_old(w: &mut World) {
    while w.hand.steps.len() > STEPS_KEPT {
        let Some(old) = w
            .hand
            .steps
            .iter()
            .find(|(_, s)| s.pid.is_none())
            .map(|(n, _)| *n)
        else {
            break;
        };
        w.hand.steps.remove(&old);
    }
}

/// proc.rs tells: a process that the world kernel is the parent of has ended.
pub fn ended(w: &mut World, pid: Pid, status: i32) {
    let Some((&step, s)) = w.hand.steps.iter_mut().find(|(_, s)| s.pid == Some(pid)) else {
        return;
    };
    s.pid = None;
    // A process that a signal ended gives 128 + the signal, as a shell shows it.
    s.exit = Some(if status & 0x7F == 0 {
        (status >> 8) & 0xFF
    } else {
        128 + (status & 0x7F)
    });
    if let Some((id, _)) = s.asker.take() {
        answer(w, id, step);
    }
}

/// The time limits of the CALLs that wait.
pub fn tick(w: &mut World, now: u64) {
    let late: Vec<(u32, u32)> = w
        .hand
        .steps
        .iter()
        .filter_map(|(step, s)| s.asker.filter(|a| now >= a.1).map(|a| (*step, a.0)))
        .collect();
    for (step, id) in late {
        w.hand.steps.get_mut(&step).unwrap().asker = None;
        answer(w, id, step); // "the program keeps running as job N"
    }
}

/// The nearest time limit, on the world's clock.
pub fn next_time(w: &World) -> Option<u64> {
    w.hand
        .steps
        .values()
        .filter_map(|s| s.asker.map(|a| a.1))
        .min()
}

/// The world was put back: the door has forgotten every CALL. Gives the steps whose command still runs.
pub fn after_put_back(w: &mut World) -> Vec<u32> {
    let mut running = Vec::new();
    for (step, s) in w.hand.steps.iter_mut() {
        s.asker = None;
        if s.pid.is_some() {
            running.push(*step);
        }
    }
    running
}

fn read(w: &mut World, path: &[u8], from: u64, most: usize) -> Result<(u64, Vec<u8>), Errno> {
    let ino = w.files.walk(files::ROOT, path, true)?;
    let len = match &w.files.node(ino)?.kind {
        Kind::File { size, .. } => *size,
        Kind::Folder(_) => return Err(EISDIR),
        _ => return Err(EINVAL),
    };
    let mut text = vec![0u8; (len.saturating_sub(from) as usize).min(most)];
    files::read_node(w, ino, from, &mut text)?;
    Ok((len, text))
}

fn write(
    w: &mut World,
    path: &[u8],
    old: Option<&[u8]>,
    text: &[u8],
) -> Result<u64, alloc::string::String> {
    let shown = alloc::string::String::from_utf8_lossy(path).into_owned();
    let error = |e: Errno| format!("cannot write {shown}: error {e}");
    let new = match old {
        None => text.to_vec(),
        Some(old) => {
            let ino = w.files.walk(files::ROOT, path, true).map_err(error)?;
            let now = files::read_all(w, ino).map_err(error)?;
            let places: Vec<usize> = (0..now.len().saturating_sub(old.len().saturating_sub(1)))
                .filter(|&i| now[i..].starts_with(old))
                .collect();
            if old.is_empty() || places.len() != 1 {
                return Err(format!(
                    "the old text must occur exactly once in {shown}, but it occurs {} times",
                    if old.is_empty() { 0 } else { places.len() }
                ));
            }
            [&now[..places[0]], text, &now[places[0] + old.len()..]].concat()
        }
    };
    let fs = Fs::default();
    let open = files::open_path(
        w,
        &fs,
        files::ROOT,
        path,
        O_WRONLY | O_CREAT | O_TRUNC,
        0o644,
    )
    .map_err(error)?;
    let result = files::write(w, open, None, &new);
    files::release(w, open);
    match result {
        crate::Io::Done(n) if n == new.len() => Ok(n as u64),
        crate::Io::Fail(e) => Err(error(e)),
        _ => Err(error(ENOSPC)),
    }
}
