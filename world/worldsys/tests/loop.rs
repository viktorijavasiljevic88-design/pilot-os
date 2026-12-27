//! The main loop on an ordinary computer: the door, the hand, the restart
//! rule, signals and the clock, with a fake kernel under the world kernel and
//! the test playing the Linux programs.

use abi::kinds::{tool, world as kind};
use worldsys::linux::*;
use worldsys::msg::{Get, Put};
use worldsys::testing::{self, TestWorld};

const SCRATCH: u64 = 0x7000_0000;

/// (ok, exit, job, len, text) of a DONE with the given id.
fn done(m: &[u8], id: u32) -> (u8, i32, u32, u64, Vec<u8>) {
    let (what, got_id, mut get) = Get::open(m).unwrap();
    assert_eq!((what, got_id), (kind::DONE, id));
    let fields = (
        get.u8().unwrap(),
        get.u32().unwrap() as i32,
        get.u32().unwrap(),
        get.u64().unwrap(),
        get.str(100_000).unwrap().to_vec(),
    );
    get.end().unwrap();
    fields
}

fn call_run(id: u32, step: u32, cmd: &str, seconds: u32) -> Vec<u8> {
    Put::new(kind::CALL, id)
        .u8(tool::RUN)
        .u32(step)
        .str(cmd.as_bytes())
        .str(b"")
        .u32(seconds)
        .done()
}

/// The one process that is not `but`.
fn other(t: &TestWorld, but: &[u32]) -> u32 {
    let pids: Vec<u32> =
        t.w.procs
            .pids()
            .into_iter()
            .filter(|p| !but.contains(p))
            .collect();
    assert_eq!(pids.len(), 1, "{pids:?}");
    pids[0]
}

fn fork(t: &mut TestWorld, pid: u32) -> u32 {
    t.call(pid, nr("clone"), [SIGCHLD as u64, 0, 0, 0, 0, 0]);
    let child = t.result(pid) as u32;
    assert!(child > pid && t.lives(child));
    assert_eq!(
        t.result(child),
        0,
        "the child sees 0 as the result of the same call"
    );
    child
}

#[test]
fn the_first_round_says_hello_and_nothing_is_taken_before_places() {
    let mut t = testing::world(2048, &[]);
    t.turn();
    let hello = t.sent().pop().unwrap();
    let (what, id, mut get) = Get::open(&hello).unwrap();
    assert_eq!(
        (what, get.u16()),
        (kind::HELLO, Some(0)),
        "HELLO, and no step runs"
    );
    // A CALL that comes before PLACES belongs to another time and is dropped (8.2).
    t.deliver(call_run(70_000, 1, "true", 5));
    assert_eq!((t.w.core.dropped, t.w.procs.pids().len()), (1, 0));
    // PLACES with another id is not the answer to our HELLO.
    t.deliver(Put::new(kind::PLACES, id + 1).u16(0).done());
    assert!(!t.w.core.door_ready);
    t.deliver(
        Put::new(kind::PLACES, id)
            .u16(1)
            .u8(3)
            .str(b"news")
            .str(b"news.test")
            .done(),
    );
    assert!(t.w.core.door_ready);
    assert_eq!(
        t.w.core.places,
        vec![(3, b"news".to_vec(), b"news.test".to_vec())]
    );
    assert!(t.sent().is_empty());
}

#[test]
fn run_starts_a_shell_and_done_brings_exit_code_and_output() {
    let mut t = testing::world(2048, &[]);
    t.greet();
    t.deliver(call_run(70_001, 7, "echo out", 60));
    let pid = other(&t, &[]);
    let proc = t.w.procs.get(pid).unwrap();
    assert_eq!(
        proc.args,
        [b"/bin/sh".to_vec(), b"-c".to_vec(), b"echo out".to_vec()]
    );
    assert_eq!(
        (proc.parent, proc.step, t.w.files.path_of(proc.fs.cwd)),
        (1, 7, b"/root".to_vec())
    );
    // The program writes to its output and to its errors: one stream, in the file of the step.
    t.poke(pid, SCRATCH, b"out\nerr\n");
    t.call(pid, nr("write"), [1, SCRATCH, 4, 0, 0, 0]);
    t.call(pid, nr("write"), [2, SCRATCH + 4, 4, 0, 0, 0]);
    assert_eq!(t.result(pid), 4);
    assert!(t.sent().is_empty(), "no DONE while the command runs");
    t.call(pid, nr("exit_group"), [3, 0, 0, 0, 0, 0]);
    assert_eq!(
        done(&t.sent().pop().unwrap(), 70_001),
        (1, 3, 0, 8, b"out\nerr\n".to_vec())
    );
    let out =
        t.w.files
            .walk(worldsys::files::ROOT, b"/var/pilot/out/7", true)
            .unwrap();
    assert_eq!(
        worldsys::files::read_all(&mut t.w, out).unwrap(),
        b"out\nerr\n"
    );
    assert!(
        t.w.procs.pids().is_empty() && worldsys::files::open_count(&t.w) == 0,
        "nothing is left of the process"
    );
    // `job` still answers for a step that has ended.
    t.deliver(
        Put::new(kind::CALL, 70_002)
            .u8(tool::JOB)
            .u32(8)
            .u32(7)
            .u32(5)
            .u8(0)
            .done(),
    );
    assert_eq!(
        done(&t.sent().pop().unwrap(), 70_002),
        (1, 3, 0, 8, b"out\nerr\n".to_vec())
    );
    t.deliver(
        Put::new(kind::CALL, 70_003)
            .u8(tool::JOB)
            .u32(9)
            .u32(99)
            .u32(5)
            .u8(0)
            .done(),
    );
    assert_eq!(
        done(&t.sent().pop().unwrap(), 70_003).0,
        0,
        "there is no job 99"
    );
}

#[test]
fn a_long_output_comes_as_its_first_2000_and_last_6000_bytes() {
    let mut t = testing::world(2048, &[]);
    t.greet();
    t.deliver(call_run(1, 1, "x", 60));
    let pid = other(&t, &[]);
    let text: Vec<u8> = (0..10_000u32).map(|i| b'a' + (i % 26) as u8).collect();
    t.poke(pid, SCRATCH, &text);
    t.call(pid, nr("write"), [1, SCRATCH, 10_000, 0, 0, 0]);
    t.call(pid, nr("exit_group"), [0; 6]);
    let (ok, _, _, len, got) = done(&t.sent().pop().unwrap(), 1);
    assert_eq!((ok, len, got.len()), (1, 10_000, 8000));
    assert_eq!((&got[..2000], &got[2000..]), (&text[..2000], &text[4000..]));
}

#[test]
fn when_the_time_is_up_the_command_goes_on_as_a_job() {
    let mut t = testing::world(2048, &[]);
    t.greet();
    t.deliver(call_run(5, 4, "sleep 100", 2));
    let pid = other(&t, &[]);
    t.pass(3_000_000_000); // three seconds
    assert_eq!(
        done(&t.sent().pop().unwrap(), 5),
        (1, 0, 4, 0, vec![]),
        "job = the step: it still runs"
    );
    assert!(t.lives(pid));
    // The agent waits more with `job 4`, and gets the result when the command ends.
    t.deliver(
        Put::new(kind::CALL, 6)
            .u8(tool::JOB)
            .u32(5)
            .u32(4)
            .u32(60)
            .u8(0)
            .done(),
    );
    assert!(t.sent().is_empty());
    t.call(pid, nr("exit_group"), [9, 0, 0, 0, 0, 0]);
    assert_eq!(done(&t.sent().pop().unwrap(), 6), (1, 9, 0, 0, vec![]));
}

#[test]
fn job_with_stop_ends_the_command() {
    let mut t = testing::world(2048, &[]);
    t.greet();
    t.deliver(call_run(5, 1, "sleep 100", 600));
    let pid = other(&t, &[]);
    t.deliver(
        Put::new(kind::CALL, 6)
            .u8(tool::JOB)
            .u32(2)
            .u32(1)
            .u32(0)
            .u8(1)
            .done(),
    );
    assert!(!t.lives(pid));
    assert_eq!(
        done(&t.sent().pop().unwrap(), 6),
        (1, 128 + 9, 0, 0, vec![]),
        "ended by signal 9"
    );
}

#[test]
fn read_and_write_tools_work_on_files() {
    let mut t = testing::world(2048, &[("/etc/motd", "one two three\n")]);
    t.greet();
    t.deliver(
        Put::new(kind::CALL, 1)
            .u8(tool::READ)
            .u32(1)
            .str(b"/etc/motd")
            .u64(4)
            .u32(3)
            .done(),
    );
    assert_eq!(
        done(&t.sent().pop().unwrap(), 1),
        (1, 0, 0, 14, b"two".to_vec())
    );
    t.deliver(
        Put::new(kind::CALL, 2)
            .u8(tool::READ)
            .u32(2)
            .str(b"/etc/nothing")
            .u64(0)
            .u32(100)
            .done(),
    );
    assert_eq!(done(&t.sent().pop().unwrap(), 2).0, 0);
    // write with `old`: that text must occur exactly once.
    let write = |id, old: &[u8], text: &[u8]| {
        Put::new(kind::CALL, id)
            .u8(tool::WRITE)
            .u32(3)
            .str(b"/etc/motd")
            .u8(1)
            .str(old)
            .str(text)
            .done()
    };
    t.deliver(write(3, b"two", b"2"));
    assert_eq!(done(&t.sent().pop().unwrap(), 3), (1, 0, 0, 12, vec![]));
    t.deliver(write(4, b"e", b"E"));
    let (ok, _, _, _, why) = done(&t.sent().pop().unwrap(), 4);
    assert!(
        ok == 0 && String::from_utf8_lossy(&why).contains("occurs 3 times"),
        "{}",
        String::from_utf8_lossy(&why)
    );
    // write without `old`: the whole file, made if it is not there.
    t.deliver(
        Put::new(kind::CALL, 5)
            .u8(tool::WRITE)
            .u32(4)
            .str(b"/tmp/new")
            .u8(0)
            .str(b"")
            .str(b"fresh")
            .done(),
    );
    assert_eq!(done(&t.sent().pop().unwrap(), 5), (1, 0, 0, 5, vec![]));
    // The folders on the way to it are made, too. A file in their place is an error.
    let deep = |id, path: &[u8]| {
        Put::new(kind::CALL, id)
            .u8(tool::WRITE)
            .u32(5)
            .str(path)
            .u8(0)
            .str(b"")
            .str(b"deep")
            .done()
    };
    t.deliver(deep(6, b"a/b/../c/new"));
    assert_eq!(done(&t.sent().pop().unwrap(), 6), (1, 0, 0, 4, vec![]));
    for folder in [b"/root/a/b".as_slice(), b"/root/a/c"] {
        let ino = t.w.files.walk(worldsys::files::ROOT, folder, true).unwrap();
        assert!(t.w.files.folder(ino).is_ok());
    }
    t.deliver(deep(7, b"/etc/motd/new"));
    let (ok, _, _, _, why) = done(&t.sent().pop().unwrap(), 7);
    assert_eq!(
        (ok, String::from_utf8_lossy(&why).into_owned()),
        (
            0,
            "cannot write /etc/motd/new: a part of the path is not a folder".into()
        )
    );
    let motd =
        t.w.files
            .walk(worldsys::files::ROOT, b"/etc/motd", true)
            .unwrap();
    assert_eq!(
        worldsys::files::read_all(&mut t.w, motd).unwrap(),
        b"one 2 three\n"
    );
}

#[test]
fn a_read_from_an_empty_pipe_waits_and_runs_again_when_bytes_come() {
    let mut t = testing::world(2048, &[]);
    let parent = t.start();
    t.poke(parent, SCRATCH, &[0; 64]);
    t.call(parent, nr("pipe2"), [SCRATCH, 0, 0, 0, 0, 0]);
    assert_eq!(
        (t.result(parent), t.peek(parent, SCRATCH, 8)),
        (0, [3, 0, 0, 0, 4, 0, 0, 0].to_vec())
    );
    let child = fork(&mut t, parent);
    let rip = worldsys::core::frame(&mut t.w, parent).rip;
    t.call(parent, nr("read"), [3, SCRATCH + 16, 10, 0, 0, 0]);
    // The restart rule: nothing has changed, and rip is back on the `syscall` instruction.
    assert!(t.waits(parent));
    assert_eq!(worldsys::core::frame(&mut t.w, parent).rip, rip);
    assert_eq!(t.peek(parent, SCRATCH + 16, 2), [0, 0]);
    // The child writes. When it stops running, the parent's read runs again and ends.
    t.poke(child, SCRATCH + 32, b"hi");
    t.call(child, nr("write"), [4, SCRATCH + 32, 2, 0, 0, 0]);
    assert_eq!(t.result(child), 2);
    t.call(child, nr("exit_group"), [0; 6]);
    assert!(!t.waits(parent));
    assert_eq!(
        (t.result(parent), t.peek(parent, SCRATCH + 16, 2)),
        (2, b"hi".to_vec())
    );
    assert_eq!(
        worldsys::core::frame(&mut t.w, parent).rip,
        rip + 2,
        "the call is over: rip is behind the instruction"
    );
    // The parent still has the writing end open itself, so the next read waits ...
    t.call(parent, nr("read"), [3, SCRATCH + 16, 10, 0, 0, 0]);
    assert!(t.waits(parent));
    // ... and with O_NONBLOCK it says EAGAIN instead. (A waiting thread cannot call; use a second one.)
    let third = t.start();
    t.poke(third, SCRATCH, &[0; 64]);
    t.call(third, nr("pipe2"), [SCRATCH, O_NONBLOCK as u64, 0, 0, 0, 0]);
    t.call(third, nr("read"), [3, SCRATCH + 16, 10, 0, 0, 0]);
    assert_eq!(t.result(third), -(EAGAIN as i64));
    // When the last writing end is closed, a read gives 0: the end.
    t.call(third, nr("close"), [4, 0, 0, 0, 0, 0]);
    t.call(third, nr("read"), [3, SCRATCH + 16, 10, 0, 0, 0]);
    assert_eq!(t.result(third), 0);
    // And a write to a pipe that nobody reads gives EPIPE and the signal SIGPIPE, which ends the process.
    t.call(third, nr("pipe2"), [SCRATCH, 0, 0, 0, 0, 0]);
    t.call(third, nr("close"), [4, 0, 0, 0, 0, 0]); // 4 is the reading end now: 3 was still open
    t.call(third, nr("write"), [5, SCRATCH, 1, 0, 0, 0]);
    assert!(!t.lives(third), "SIGPIPE ended it");
    assert_eq!(t.w.pipes.count(), 1, "only the first pipe is left");
}

#[test]
fn wait4_waits_for_a_child_and_gives_its_status() {
    let mut t = testing::world(2048, &[]);
    let parent = t.start();
    t.poke(parent, SCRATCH, &[0; 16]);
    t.call(parent, nr("wait4"), [u64::MAX, SCRATCH, 0, 0, 0, 0]);
    assert_eq!(t.result(parent), -(ECHILD as i64));
    let child = fork(&mut t, parent);
    t.call(
        parent,
        nr("wait4"),
        [u64::MAX, SCRATCH, WNOHANG as u64, 0, 0, 0],
    );
    assert_eq!(t.result(parent), 0, "WNOHANG: no child has ended yet");
    t.call(parent, nr("wait4"), [u64::MAX, SCRATCH, 0, 0, 0, 0]);
    assert!(t.waits(parent));
    t.call(child, nr("exit_group"), [5, 0, 0, 0, 0, 0]);
    assert_eq!(t.result(parent), child as i64);
    assert_eq!(t.peek(parent, SCRATCH, 4), (5i32 << 8).to_le_bytes());
    assert_eq!(
        t.w.procs.pids(),
        [parent],
        "the child is forgotten once its parent has asked"
    );
    // A child that a signal ended: the status is the signal.
    let second = fork(&mut t, parent);
    t.call(
        parent,
        nr("kill"),
        [second as u64, SIGTERM as u64, 0, 0, 0, 0],
    );
    t.call(parent, nr("wait4"), [second as u64, SCRATCH, 0, 0, 0, 0]);
    assert_eq!(
        (t.result(parent), t.peek(parent, SCRATCH, 4)),
        (second as i64, (SIGTERM as i32).to_le_bytes().to_vec())
    );
}

#[test]
fn a_signal_runs_the_handler_and_rt_sigreturn_goes_back() {
    let mut t = testing::world(2048, &[]);
    let pid = t.start();
    let (handler, restorer) = (0x40_0010u64, 0x40_0020u64);
    let action = SigAction {
        handler,
        flags: SA_RESTORER,
        restorer,
        mask: 1 << (SIGUSR2 - 1),
    };
    let bytes: Vec<u8> = [action.handler, action.flags, action.restorer, action.mask]
        .iter()
        .flat_map(|v| v.to_le_bytes())
        .collect();
    t.poke(pid, SCRATCH, &bytes);
    t.call(
        pid,
        nr("rt_sigaction"),
        [SIGUSR1 as u64, SCRATCH, 0, 8, 0, 0],
    );
    assert_eq!(t.result(pid), 0);
    // Registers that the handler must not disturb.
    let f = worldsys::core::frame(&mut t.w, pid);
    (f.gpr[12], f.gpr[7]) = (0x1212, 0x7FFF_FFFF_0000);
    f.fx[100] = 0x5A;
    let (stack, after_kill) = (f.gpr[7], f.rip + 2);
    t.call(pid, nr("kill"), [pid as u64, SIGUSR1 as u64, 0, 0, 0, 0]);
    // The thread is in the handler now: play it. It returns into the restorer, which calls rt_sigreturn.
    let space = t.w.space_of(pid).unwrap();
    t.k.0
        .borrow_mut()
        .plays
        .entry(space)
        .or_default()
        .push_back(Box::new(move |_, f| {
            assert_eq!(
                (f.rip, f.gpr[5]),
                (handler, SIGUSR1 as u64),
                "in the handler, with the signal's number"
            );
            assert!(
                f.gpr[7] < stack - 128 - 512 && f.gpr[7] % 16 == 8,
                "a new frame below the old stack"
            );
            (f.gpr[12], f.fx[100]) = (0xDEAD, 0); // the handler uses registers
            f.gpr[7] += 8; // `ret` took the return address
            f.rip = restorer + 2;
            f.gpr[0] = nr("rt_sigreturn");
            abi::SYSCALL as i64
        }));
    let blocked = t.w.core.thread(pid).unwrap().mask;
    assert_eq!(
        blocked,
        1 << (SIGUSR1 - 1) | 1 << (SIGUSR2 - 1),
        "in the handler its own signal and the mask of the action are blocked"
    );
    t.settle();
    let f = worldsys::core::frame(&mut t.w, pid);
    assert_eq!(
        (f.rip, f.gpr[0], f.gpr[12], f.gpr[7], f.fx[100]),
        (after_kill, 0, 0x1212, stack, 0x5A),
        "everything is as before the signal"
    );
    assert_eq!(
        t.w.core.thread(pid).unwrap().mask,
        0,
        "the mask is the old one again"
    );
}

#[test]
fn a_handler_ends_a_waiting_call_with_eintr() {
    let mut t = testing::world(2048, &[]);
    let parent = t.start();
    let action: Vec<u8> = [0x40_0010u64, SA_RESTORER, 0x40_0020, 0]
        .iter()
        .flat_map(|v| v.to_le_bytes())
        .collect();
    t.poke(parent, SCRATCH, &action);
    t.call(
        parent,
        nr("rt_sigaction"),
        [SIGCHLD as u64, SCRATCH, 0, 8, 0, 0],
    );
    let child = fork(&mut t, parent);
    // rt_sigsuspend waits for a signal, with an empty mask.
    t.poke(parent, SCRATCH + 64, &[0; 8]);
    t.call(parent, nr("rt_sigsuspend"), [SCRATCH + 64, 8, 0, 0, 0, 0]);
    assert!(t.waits(parent));
    t.call(child, nr("exit_group"), [0; 6]);
    // The child's end sends SIGCHLD: the parent is in its handler now, and the call it left says EINTR.
    assert!(!t.waits(parent));
    let f = worldsys::core::frame(&mut t.w, parent);
    assert_eq!((f.rip, f.gpr[5]), (0x40_0010, SIGCHLD as u64));
    let rsp = f.gpr[7];
    let saved_rax = t.peek(parent, rsp + 8 + 40 + 13 * 8, 8);
    assert_eq!(
        i64::from_le_bytes(saved_rax.try_into().unwrap()),
        -(EINTR as i64)
    );
}

#[test]
fn a_sleep_ends_on_the_worlds_own_clock_also_after_a_put_back() {
    let mut t = testing::world(2048, &[]);
    t.greet();
    let pid = t.start();
    let one_second: Vec<u8> = [1u64, 0].iter().flat_map(|v| v.to_le_bytes()).collect();
    t.poke(pid, SCRATCH, &one_second);
    let started = worldsys::core::now(&mut t.w);
    t.call(
        pid,
        nr("clock_nanosleep"),
        [CLOCK_MONOTONIC as u64, 0, SCRATCH, 0, 0, 0],
    );
    assert!(t.waits(pid));
    // The world is put back, on another day: the kernel's clock is far ahead, and all spaces are empty.
    t.k.0.borrow_mut().now += 86_400_000_000_000;
    t.k.0.borrow_mut().putback = true;
    // SAFETY: page 0 of the test world; history writes the new epoch there.
    unsafe { *(t.w.base.add(16) as *mut u64) = 2 };
    t.settle();
    assert!(
        t.waits(pid),
        "a day on the kernel's clock does not end the sleep"
    );
    let hello = t.sent().pop().unwrap();
    assert_eq!(Get::open(&hello).unwrap().0, kind::HELLO);
    assert!(
        t.k.0.borrow().clears.contains(&t.w.space_of(pid).unwrap()),
        "the space was cleared after the put-back"
    );
    assert!(
        worldsys::core::now(&mut t.w) - started < 100_000_000,
        "the world's clock went on from its last value"
    );
    // Half a second later it still sleeps; after the whole second it is over.
    t.pass(500_000_000);
    assert!(t.waits(pid));
    t.pass(510_000_000);
    assert!(!t.waits(pid) && t.result(pid) == 0);
    let slept = worldsys::core::now(&mut t.w) - started;
    assert!(
        (1_000_000_000..1_100_000_000).contains(&slept),
        "slept {slept} ns on the world's clock"
    );
}

#[test]
fn a_call_that_comes_before_the_loop_has_seen_the_put_back_still_has_the_old_time() {
    let mut t = testing::world(2048, &[]);
    t.greet();
    let pid = t.start();
    t.call(pid, nr("alarm"), [3, 0, 0, 0, 0, 0]);
    let before = worldsys::core::now(&mut t.w);
    // The moment was taken while the program ran. It is put back a day later,
    // and the program goes on with its next call.
    t.k.0.borrow_mut().now += 86_400_000_000_000;
    t.k.0.borrow_mut().putback = true;
    // SAFETY: page 0 of the test world; history writes the new epoch there.
    unsafe { *(t.w.base.add(16) as *mut u64) += 1 };
    let f = worldsys::core::frame(&mut t.w, pid);
    (f.gpr[0], f.gpr[5]) = (nr("alarm"), 0);
    assert_eq!(
        worldsys::calls::call(&mut t.w, pid),
        Ok(3),
        "three seconds are left, not none"
    );
    t.settle();
    assert!(worldsys::core::now(&mut t.w) - before < 100_000_000);
    assert!(t.lives(pid));
}

#[test]
fn poll_tells_what_can_be_read_and_waits_no_longer_than_asked() {
    let mut t = testing::world(2048, &[]);
    let pid = t.start();
    t.poke(pid, SCRATCH, &[0; 64]);
    t.call(pid, nr("pipe2"), [SCRATCH, 0, 0, 0, 0, 0]);
    let pollfd = |fd: i32, events: i16| {
        [
            fd.to_le_bytes().to_vec(),
            events.to_le_bytes().to_vec(),
            vec![0xEE, 0xEE],
        ]
        .concat()
    };
    t.poke(
        pid,
        SCRATCH + 16,
        &[
            pollfd(3, POLLIN as i16),
            pollfd(4, POLLOUT as i16),
            pollfd(-1, POLLIN as i16),
            pollfd(77, POLLIN as i16),
        ]
        .concat(),
    );
    t.call(pid, nr("poll"), [SCRATCH + 16, 4, 0, 0, 0, 0]);
    assert_eq!(
        t.result(pid),
        2,
        "the writing end has room, and 77 is no file number"
    );
    let revents = |t: &mut TestWorld, i: u64| {
        i16::from_le_bytes(t.peek(pid, SCRATCH + 16 + 8 * i + 6, 2).try_into().unwrap()) as u32
    };
    assert_eq!(
        (
            revents(&mut t, 0),
            revents(&mut t, 1),
            revents(&mut t, 2),
            revents(&mut t, 3)
        ),
        (0, POLLOUT, 0, POLLNVAL)
    );
    t.call(pid, nr("write"), [4, SCRATCH, 1, 0, 0, 0]);
    t.call(pid, nr("poll"), [SCRATCH + 16, 1, u64::MAX, 0, 0, 0]);
    assert_eq!((t.result(pid), revents(&mut t, 0)), (1, POLLIN));
    // Nothing to read on a second pipe: poll waits 50 ms on the world's clock and gives 0.
    t.call(pid, nr("pipe2"), [SCRATCH, 0, 0, 0, 0, 0]);
    t.poke(pid, SCRATCH + 16, &pollfd(5, POLLIN as i16));
    t.call(pid, nr("poll"), [SCRATCH + 16, 1, 50, 0, 0, 0]);
    assert!(t.waits(pid));
    t.pass(20_000_000);
    assert!(t.waits(pid), "20 ms are not 50");
    t.pass(31_000_000);
    assert_eq!((t.waits(pid), t.result(pid)), (false, 0));
}

#[test]
fn execve_keeps_the_process_and_closes_what_was_marked() {
    let mut t = testing::world(2048, &[("/etc/data", "x")]);
    let pid = t.start();
    t.poke(pid, SCRATCH, b"/etc/data\0/bin/sh\0new\0");
    t.call(
        pid,
        nr("openat"),
        [
            AT_FDCWD as u64,
            SCRATCH,
            (O_RDONLY | O_CLOEXEC) as u64,
            0,
            0,
            0,
        ],
    );
    t.call(
        pid,
        nr("openat"),
        [AT_FDCWD as u64, SCRATCH, O_RDONLY as u64, 0, 0, 0],
    );
    assert_eq!(t.result(pid), 4);
    let argv: Vec<u8> = [SCRATCH + 18, 0]
        .iter()
        .flat_map(|v: &u64| v.to_le_bytes())
        .collect();
    t.poke(pid, SCRATCH + 64, &argv);
    let old_space = t.w.space_of(pid).unwrap();
    // A program that is not there: the caller goes on, nothing has changed.
    t.call(pid, nr("execve"), [SCRATCH, SCRATCH + 64, 0, 0, 0, 0]);
    assert_eq!(t.result(pid), -(EACCES as i64), "/etc/data may not be run");
    assert_eq!(t.w.space_of(pid), Ok(old_space));
    t.call(pid, nr("execve"), [SCRATCH + 10, SCRATCH + 64, 0, 0, 0, 0]);
    let proc = t.w.procs.get(pid).unwrap();
    assert_eq!(
        (proc.args.clone(), proc.fds.get(3), proc.fds.get(4).is_ok()),
        (vec![b"new".to_vec()], Err(EBADF), true)
    );
    let f = worldsys::core::frame(&mut t.w, pid);
    assert_eq!(
        (f.rip, f.gpr[0], f.gpr[7] % 16),
        (0x40_0078, 0, 0),
        "new registers: the entry of the program, an aligned stack"
    );
    let rsp = f.gpr[7];
    assert_eq!(
        t.peek(pid, rsp, 8),
        1u64.to_le_bytes(),
        "the count of words is on the stack"
    );
}

#[test]
fn vfork_lends_the_memory_and_the_parent_waits_until_execve_or_the_end() {
    let mut t = testing::world(2048, &[]);
    let parent = t.start();
    let space = t.w.space_of(parent).unwrap();
    t.poke(parent, SCRATCH, b"/bin/sh\0");
    t.poke(
        parent,
        SCRATCH + 64,
        &[SCRATCH.to_le_bytes(), 0u64.to_le_bytes()].concat(),
    );
    let pages = t.w.mem.pages.free();
    t.call(parent, nr("vfork"), [0; 6]);
    assert!(t.waits(parent), "the parent waits");
    let child = other(&t, &[parent]);
    assert_eq!(
        t.w.space_of(child),
        Ok(space),
        "the child runs in the parent's memory"
    );
    assert_eq!(t.w.mem.pages.free(), pages, "no page was copied or taken");
    // A signal does not get the parent to run while it has lent its memory.
    t.call(
        child,
        nr("kill"),
        [parent as u64, SIGUSR1 as u64, 0, 0, 0, 0],
    );
    // (SIGUSR1 has its default action here, which ends a process: it must wait too.)
    assert!(
        t.lives(parent) && t.waits(parent),
        "the signal waits with the parent"
    );
    t.call(child, nr("execve"), [SCRATCH, SCRATCH + 64, 0, 0, 0, 0]);
    assert!(
        t.w.space_of(child).unwrap() != space,
        "after execve the child has its own memory"
    );
    // Now the parent goes on, and the signal that waited ends it (its default action).
    assert!(
        !t.lives(parent),
        "the waiting signal was taken once the parent could run"
    );

    // The other end of a vfork: the child ends without execve.
    let parent = t.start();
    t.call(
        parent,
        nr("clone"),
        [
            CLONE_VM | CLONE_VFORK | SIGCHLD as u64,
            0x7000_8000,
            0,
            0,
            0,
            0,
        ],
    );
    assert!(t.waits(parent));
    let second = other(&t, &[parent, child]);
    assert_eq!(
        worldsys::core::frame(&mut t.w, second).gpr[7],
        0x7000_8000,
        "the child runs on the stack it was given"
    );
    t.call(second, nr("exit_group"), [4, 0, 0, 0, 0, 0]);
    assert_eq!((t.waits(parent), t.result(parent)), (false, second as i64));
    t.poke(parent, SCRATCH, &[0; 8]);
    t.call(parent, nr("wait4"), [second as u64, SCRATCH, 0, 0, 0, 0]);
    assert_eq!(
        (t.result(parent), t.peek(parent, SCRATCH, 4)),
        (second as i64, (4i32 << 8).to_le_bytes().to_vec())
    );
}

#[test]
fn a_new_process_copies_the_tables_of_its_maker() {
    let mut t = testing::world(2048, &[]);
    let parent = t.start();
    assert_eq!(
        t.w.core.thread(parent).unwrap().tables,
        worldsys::Tables::default(),
        "table 0 of each kind"
    );
    // No second table of any kind exists in version 1. The test gives the maker
    // other handles by hand, to see that they are copied and not made new.
    let odd = worldsys::Tables {
        pids: 1,
        pids_for_children: 2,
        mounts: 3,
        users: 4,
        net: 5,
        uts: 6,
        ipc: 7,
    };
    t.w.core.thread_mut(parent).unwrap().tables = odd;
    t.call(parent, nr("clone"), [SIGCHLD as u64, 0, 0, 0, 0, 0]);
    let child = other(&t, &[parent]);
    assert_eq!(t.w.core.thread(child).unwrap().tables, odd);
}

#[test]
fn clone_with_the_pidfd_flag_is_refused_with_22() {
    let mut t = testing::world(2048, &[]);
    let parent = t.start();
    t.call(
        parent,
        nr("clone"),
        [0x1000 | SIGCHLD as u64, 0, 0, 0, 0, 0],
    );
    assert_eq!(t.result(parent), -(EINVAL as i64));
    assert_eq!(t.w.procs.pids().len(), 1, "no child was made");
}

/// 8.5: random bytes come straight from the kernel when they are asked for.
/// The world kernel keeps none back, so a world that was put back never gives
/// the same ones twice (T11; the broken build `bad_random_pool` fails here).
#[test]
fn random_bytes_come_from_the_kernel_at_every_request() {
    let mut t = testing::world(2048, &[]);
    let calls = |t: &TestWorld| t.k.0.borrow().randoms;
    let none = calls(&t);
    let pid = t.start();
    assert_eq!(calls(&t) - none, 1, "the 16 bytes of a new program");
    t.poke(pid, SCRATCH, b"/dev/urandom\0");
    let before = calls(&t);
    for _ in 0..3 {
        t.call(pid, nr("getrandom"), [SCRATCH + 64, 16, 0, 0, 0, 0]);
    }
    assert_eq!(calls(&t) - before, 3, "getrandom");
    t.call(pid, nr("open"), [SCRATCH, 0, 0, 0, 0, 0]);
    let fd = t.result(pid) as u64;
    let before = calls(&t);
    for _ in 0..3 {
        t.call(pid, nr("read"), [fd, SCRATCH + 64, 16, 0, 0, 0]);
        assert_eq!(t.result(pid), 16);
    }
    assert_eq!(calls(&t) - before, 3, "/dev/urandom");
}
