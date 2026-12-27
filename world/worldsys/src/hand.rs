//! hand.rs: the agent's four inside tools: run, job, read, write (contract, 8.8, 12.1).
//!
//! Owner: agent C (with core.rs, proc.rs, http.rs, calls.rs).
//!
//! The door sends a CALL for each use of a tool, and the hand answers with
//! DONE (section 11): `ok u8, exit i32, job u32, len u64, text str`.
//!
//! - `run` starts a new shell with `-c CMD` in the folder `dir` (`/root` if not
//!   given), with empty input, and with output and errors in one stream. The
//!   programs write straight into the file `/var/pilot/out/STEP`. The shell
//!   leads a process group and a session of its own. When the command ends,
//!   DONE holds its exit code, the full length of the output, and its first
//!   2,000 and last 6,000 bytes. If the time is up first, DONE says `job` =
//!   the step, and the command keeps running as that job.
//! - `job` waits more for a job, gives the result of one that has ended, or
//!   stops it: then every process that belongs to the step gets SIGKILL, not
//!   only the shell. The hand keeps the results of the newest 100 steps; the
//!   output file of an older one is removed.
//! - `read` gives up to 8,000 bytes of a file from a place on.
//! - `write` writes a file whole, and makes the folders on the way to it that
//!   are missing; or it replaces one text in it (`old`), which must occur
//!   exactly once. Before it changes anything it looks whether
//!   the world has room, so a write that fails has changed nothing.
//!
//! A path of `read`, `write` or `dir` that does not start with `/` counts
//! from `/root`, the folder in which `run` starts a command (8.8).
//!
//! After a put-back the door has forgotten every open CALL (8.2). The
//! commands go on: `after_put_back` tells which steps still run, core.rs puts
//! them into HELLO, and the agent reaches them with `job N`.
//!
//! The values of DONE (section 11, door and world): `ok` = 1 if the tool did
//! its work, else 0 with the reason in `text`. `exit` = the exit code of the
//! command, or 128 + the signal that ended it. `job` = 0 if the command has
//! ended, else its step. `len` = the length of the whole output (run, job) or
//! of the whole file (read, write). If the output is longer than 8,000 bytes,
//! `text` is its first 2,000 and its last 6,000 bytes, one after the other.

use crate::files::{self, Fs, Kind};
use crate::linux::*;
use crate::msg::{Get, Put};
use crate::{Errno, Ino, Io, Pid, World, proc};
use abi::kinds::{tool, world as kind};
use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

/// What a command gets as its environment. The tests on Linux use the same (seed/fetch.py).
const ENVIRONMENT: [&[u8]; 2] = [b"PATH=/usr/sbin:/usr/bin:/sbin:/bin", b"HOME=/root"];
const OUT_FOLDER: &[u8] = b"/var/pilot/out";
/// Where a command starts, and where paths start that do not begin with `/`.
const HOME: &[u8] = b"/root";
const STEPS_KEPT: usize = 100;
const HEAD: usize = 2000;
const TAIL: usize = 6000;
/// How many bytes `read` gives at most (12.1).
const READ_MOST: usize = 8000;
/// Pages that a write of the hand leaves free for the programs of the world.
const PAGES_SPARE: u64 = 8;

/// One command of the agent.
struct Step {
    /// The process, while the command runs.
    pid: Option<Pid>,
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

/// A path as a person reads it.
fn shown(path: &[u8]) -> String {
    String::from_utf8_lossy(path).into_owned()
}

/// Why something with a file did not work, in plain words.
fn why(e: Errno) -> String {
    let text = match e {
        ENOENT => "there is no such file or folder",
        ENOTDIR => "a part of the path is not a folder",
        EISDIR => "it is a folder",
        ELOOP => "too many links lead in a circle",
        ENAMETOOLONG => "the name is too long",
        ENOSPC | ENOMEM => "the world has no room left",
        EACCES => "it cannot be written",
        ENXIO | ENODEV | EINVAL | ESPIPE => "it is not a file",
        _ => return format!("error {e}"),
    };
    String::from(text)
}

/// The folder that a path of a tool starts from.
fn start_of(w: &World, path: &[u8]) -> Ino {
    if path.first() == Some(&b'/') {
        files::ROOT
    } else {
        w.files.walk(files::ROOT, HOME, true).unwrap_or(files::ROOT)
    }
}

fn out_path(step: u32) -> Vec<u8> {
    let mut path = OUT_FOLDER.to_vec();
    path.extend_from_slice(format!("/{step}").as_bytes());
    path
}

/// The output of a step, as DONE carries it: (full length, the text).
fn output(w: &mut World, step: u32) -> (u64, Vec<u8>) {
    let Ok(out) = w.files.walk(files::ROOT, &out_path(step), true) else {
        return (0, Vec::new()); // root has removed the file
    };
    let len = match w.files.node(out).map(|n| &n.kind) {
        Ok(Kind::File { size, .. }) => *size,
        _ => return (0, Vec::new()),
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
        return failed(
            w,
            id,
            &format!(
                "there is no job {step}. The results of the newest {STEPS_KEPT} steps are kept."
            ),
        );
    };
    let exit = s.exit;
    let (len, text) = output(w, step);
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
            self::job(w, id, job, seconds, stop != 0);
        }
        tool::READ => {
            let (path, from, most) = (get.str(4096)?.to_vec(), get.u64()?, get.u32()?);
            get.end()?;
            match read(w, &path, from, (most as usize).min(READ_MOST)) {
                Ok((len, text)) => done(w, id, true, 0, 0, len, &text),
                Err(e) => failed(w, id, &format!("cannot read {}: {}", shown(&path), why(e))),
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
                Err(reason) => failed(w, id, &reason),
            }
        }
        _ => return None,
    }
    Some(())
}

/// The shell of `run`: bash if this world has it, because agents write their
/// commands for bash, else `/bin/sh`.
fn shell(w: &World) -> &'static [u8] {
    const BASH: &[u8] = b"/bin/bash";
    let bash = w.files.walk(files::ROOT, BASH, true);
    match bash.and_then(|ino| w.files.node(ino)) {
        Ok(node) if matches!(node.kind, Kind::File { .. }) && node.mode & 0o111 != 0 => BASH,
        _ => b"/bin/sh",
    }
}

fn run(w: &mut World, id: u32, step: u32, cmd: &[u8], dir: &[u8], seconds: u32) {
    // Steps are never used twice (9.2). If the door does it all the same, the
    // command that still runs under this number must not lose its output.
    if w.hand.steps.get(&step).is_some_and(|s| s.pid.is_some()) {
        return failed(
            w,
            id,
            &format!("step {step} still runs here. Use job {step} to wait for it or to stop it."),
        );
    }
    let dir = if dir.is_empty() { HOME } else { dir };
    let cwd = match w.files.walk(start_of(w, dir), dir, true) {
        Ok(ino) if matches!(w.files.node(ino).map(|n| &n.kind), Ok(Kind::Folder(_))) => ino,
        _ => return failed(w, id, &format!("there is no folder {}", shown(dir))),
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
                &format!(
                    "cannot open /dev/null and the output file {}: {}",
                    shown(&out_path(step)),
                    why(e)
                ),
            );
        }
    };
    files::hold(w, out); // file number 2 points to the same open file as 1
    files::only_grows(w, out);
    let shell = shell(w);
    let argv = [shell.to_vec(), b"-c".to_vec(), cmd.to_vec()];
    let envp: Vec<Vec<u8>> = ENVIRONMENT.iter().map(|text| text.to_vec()).collect();
    let spawn = proc::Spawn {
        path: shell,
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
                    exit: None,
                    asker: Some((id, until)),
                },
            );
            forget_old(w);
            crate::core::look_soon(w);
        }
        Err(e) => {
            let text = format!("cannot start {}: {}", shown(shell), why(e));
            failed(w, id, &text)
        }
    }
}

/// The job tool: waits more, gives a result, or stops.
fn job(w: &mut World, id: u32, job: u32, seconds: u32, stop: bool) {
    let now = crate::core::now(w);
    let Some(s) = w.hand.steps.get_mut(&job) else {
        return answer(w, id, job); // says that there is no such job
    };
    let runs = s.pid.is_some();
    // A CALL that still waited for this job gets its answer now: the job goes on.
    if let Some((older, _)) = s.asker.take().filter(|_| runs) {
        answer(w, older, job);
    }
    if stop {
        if runs {
            // The shell's end sends the answer (`ended`).
            w.hand.steps.get_mut(&job).unwrap().asker = Some((id, now));
        }
        stop_step(w, job);
        if !runs {
            answer(w, id, job);
        }
    } else if runs {
        let until = now.saturating_add(seconds as u64 * 1_000_000_000);
        w.hand.steps.get_mut(&job).unwrap().asker = Some((id, until));
        crate::core::look_soon(w);
    } else {
        answer(w, id, job);
    }
}

/// Ends every process that belongs to a step: the shell and all that it
/// started (a child has the step of its parent). The shell comes last, so
/// its end finds the others gone.
fn stop_step(w: &mut World, step: u32) {
    let shell = w.hand.steps.get(&step).and_then(|s| s.pid);
    for pid in w.procs.pids() {
        let of_step = w
            .procs
            .get(pid)
            .is_some_and(|p| p.step == step && p.ended.is_none());
        if of_step && Some(pid) != shell {
            proc::signal_process(w, pid, SIGKILL);
        }
    }
    if let Some(shell) = shell {
        proc::signal_process(w, shell, SIGKILL);
    }
}

/// Keeps the newest 100 steps. A step that still runs is never forgotten.
/// The output file of a forgotten step goes too: else the files of all
/// steps that ever ran would fill the world.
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
        if let Ok(folder) = w.files.walk(files::ROOT, OUT_FOLDER, true) {
            let name = format!("{old}");
            if files::unlink_name(w, folder, name.as_bytes()).is_err() {
                // Not built in files.rs yet: at least give its pages back.
                if let Ok(ino) = w.files.walk(folder, name.as_bytes(), false) {
                    let _ = files::truncate_node(w, ino, 0);
                }
            }
        }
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
    if !w
        .hand
        .steps
        .values()
        .any(|s| s.asker.is_some_and(|a| now >= a.1))
    {
        return;
    }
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

/// The read tool: up to `most` bytes of a file from byte `from` on, and the length of the whole file.
fn read(w: &mut World, path: &[u8], from: u64, most: usize) -> Result<(u64, Vec<u8>), Errno> {
    let ino = w.files.walk(start_of(w, path), path, true)?;
    match &w.files.node(ino)?.kind {
        Kind::File { size, .. } => {
            let len = *size;
            let mut text = vec![0u8; (len.saturating_sub(from)).min(most as u64) as usize];
            files::read_node(w, ino, from, &mut text)?;
            Ok((len, text))
        }
        Kind::Folder(_) => Err(EISDIR),
        // A file of /proc: its text is made when it is opened, and it is short.
        Kind::Text(_) => {
            let open = files::open_node(w, ino, O_RDONLY)?;
            let mut all = Vec::new();
            let mut piece = [0u8; 4096];
            while all.len() < 1 << 20 {
                match files::read(w, open, Some(all.len() as u64), &mut piece) {
                    Io::Done(n) if n > 0 => all.extend_from_slice(&piece[..n]),
                    _ => break,
                }
            }
            files::release(w, open);
            let start = (from.min(all.len() as u64)) as usize;
            let end = (start + most).min(all.len());
            Ok((all.len() as u64, all[start..end].to_vec()))
        }
        _ => Err(EINVAL),
    }
}

/// Where the text `old` occurs in a file of `size` bytes: how often, and the
/// first place. It reads the file piece by piece and takes time in line
/// with its length, whatever the two texts look like.
fn find(w: &mut World, ino: Ino, size: u64, old: &[u8]) -> Result<(u64, u64), Errno> {
    // For each prefix of `old`: the longest shorter prefix that is also its end.
    let mut back = vec![0usize; old.len()];
    let mut k = 0;
    for i in 1..old.len() {
        while k > 0 && old[i] != old[k] {
            k = back[k - 1];
        }
        if old[i] == old[k] {
            k += 1;
        }
        back[i] = k;
    }
    let (mut count, mut first, mut at, mut k) = (0u64, 0u64, 0u64, 0usize);
    let mut piece = vec![0u8; 65_536];
    while at < size {
        let n = files::read_node(w, ino, at, &mut piece)?;
        if n == 0 {
            break;
        }
        for (i, &byte) in piece[..n].iter().enumerate() {
            while k > 0 && byte != old[k] {
                k = back[k - 1];
            }
            if byte == old[k] {
                k += 1;
            }
            if k == old.len() {
                if count == 0 {
                    first = at + i as u64 + 1 - old.len() as u64;
                }
                count += 1;
                k = back[k - 1];
            }
        }
        at += n as u64;
    }
    Ok((count, first))
}

/// Writes all of `bytes` into a file at `at`, or says that the world is full.
fn write_all(w: &mut World, ino: Ino, at: u64, bytes: &[u8]) -> Result<(), Errno> {
    match files::write_node(w, ino, at, bytes) {
        Ok(n) if n == bytes.len() => Ok(()),
        Ok(_) => Err(ENOSPC),
        Err(e) => Err(e),
    }
}

/// Moves `len` bytes of a file from `from` to `to`, piece by piece, in the
/// order that never writes over bytes that are still to be moved.
fn shift(w: &mut World, ino: Ino, from: u64, to: u64, len: u64) -> Result<(), Errno> {
    let mut piece = vec![0u8; 65_536];
    let mut done = 0;
    while done < len && from != to {
        let n = (len - done).min(piece.len() as u64) as usize;
        // Toward the start: the first piece first. Toward the end: the last piece first.
        let offset = if to < from {
            done
        } else {
            len - done - n as u64
        };
        if files::read_node(w, ino, from + offset, &mut piece[..n])? != n {
            return Err(EIO);
        }
        write_all(w, ino, to + offset, &piece[..n])?;
        done += n as u64;
    }
    Ok(())
}

/// How many more world pages a file needs to hold `new_len` bytes, if every
/// page from byte `from` on is written. Pages that it has already are not
/// counted; a page that was never written (a hole) is.
fn pages_needed(w: &World, ino: Ino, from: u64, new_len: u64) -> u64 {
    let Ok(Kind::File { pages, .. }) = w.files.node(ino).map(|n| &n.kind) else {
        return new_len.div_ceil(4096);
    };
    (from / 4096..new_len.div_ceil(4096))
        .filter(|&n| pages.get(n as usize).is_none_or(|&page| page >= w.pages))
        .count() as u64
}

/// The write tool. Gives the length of the file afterwards, or the reason
/// why nothing was written.
fn write(w: &mut World, path: &[u8], old: Option<&[u8]>, text: &[u8]) -> Result<u64, String> {
    let name = shown(path);
    let error = |e: Errno| format!("cannot write {name}: {}", why(e));
    let no_room =
        || format!("cannot write {name}: the world has no room for it. Nothing was changed.");
    let start = start_of(w, path);
    let free = w.mem.pages.free() as u64;
    let Some(old) = old else {
        // The whole file, made if it is not there.
        if free < text.len().div_ceil(4096) as u64 + PAGES_SPARE {
            return Err(no_room());
        }
        if let Some(end) = path.iter().rposition(|&c| c == b'/') {
            files::make_folders_from(w, start, &path[..end]).map_err(error)?;
        }
        let fs = Fs::default();
        let flags = O_WRONLY | O_CREAT | O_TRUNC;
        let open = files::open_path(w, &fs, start, path, flags, 0o644).map_err(error)?;
        let result = files::write(w, open, None, text);
        files::watch::written(w, open);
        files::release(w, open);
        return match result {
            Io::Done(n) if n == text.len() => Ok(n as u64),
            Io::Fail(e) => Err(error(e)),
            _ => Err(error(ENOSPC)),
        };
    };
    // One text in the file is replaced. It must be there exactly once.
    let ino = w.files.walk(start, path, true).map_err(error)?;
    let size = match &w.files.node(ino).map_err(error)?.kind {
        Kind::File { size, .. } => *size,
        Kind::Folder(_) => return Err(error(EISDIR)),
        _ => return Err(error(EINVAL)),
    };
    let (count, at) = if old.is_empty() {
        (0, 0)
    } else {
        find(w, ino, size, old).map_err(error)?
    };
    if count != 1 {
        return Err(format!(
            "the old text must occur exactly once in {name}, but it occurs {count} times. Nothing was changed."
        ));
    }
    let tail = at + old.len() as u64;
    let new_len = size - old.len() as u64 + text.len() as u64;
    // Bytes from `at` on are written: the new text, and the rest of the file if it moves.
    let rewritten_to = if text.len() == old.len() {
        at + text.len() as u64
    } else {
        new_len
    };
    if free < pages_needed(w, ino, at, rewritten_to) + PAGES_SPARE {
        return Err(no_room());
    }
    shift(w, ino, tail, at + text.len() as u64, size - tail).map_err(error)?;
    write_all(w, ino, at, text).map_err(error)?;
    if new_len < size {
        files::truncate_node(w, ino, new_len).map_err(error)?;
    }
    files::watch::rewritten(w, ino);
    Ok(new_len)
}
