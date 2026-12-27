"""T02 "real root": the agent may change everything in its world, the running world kernel too, and going back undoes it.

The image out/test/, world 0. A program of the agent runs in the background
all the time and prints one of its variables every half second.

    1  `id -u` says 0.
    2  Through /dev/world, at the place that /boot/world.map names, root
       overwrites the function `uname_major` of the world kernel that is
       running: `uname -r` begins with 9.
    3  Through /proc/PID/mem root changes the variable of the other program:
       it prints the new value.
    4  `rm -rf /bin /lib /etc`: all of it is gone, and no command can be run.
    5  back to the moment before 2: every file is there again with the same
       rights and the same bytes, `uname -r` begins with 6, and the other
       program still runs and prints its old value.

The broken build bad_world_ro makes code of the world kernel read-only: the
world breaks instead of answering 9. It must fail at check 2.

The test builds nothing. Build first: python3 tools/build.py test.
"""

import re

import t00_first_light as t00
from harness.agent import Caller, output
from harness.testing import Failed
from t01_start_and_record_code import go, start

NAME = "T02"
TITLE = "real root"
BUILD = "test"
BROKEN = {"bad_world_ro": 2}

CHECKS = {
    1: "the agent is user 0",
    2: "root changes a function of the running world kernel: uname -r begins with 9",
    3: "root changes a variable of another running program",
    4: "root deletes /bin, /lib and /etc",
    5: "back to the moment before: every file, every byte and both changed programs are as they were",
}

# mov eax, 9; ret
NINE = rb"\270\011\000\000\000\303".decode()
OLD, NEW = "the-old-value", "the-new-value"
LOOP = f"value={OLD}; echo $$; while :; do echo $value; sleep 0.5; done"
# Every name with its kind, its rights, its size and its target, and the sum of every file.
ALL_FILES = "cd / && for d in bin lib etc boot root; do [ -e $d ] && find $d | sort | xargs ls -ldn; find $d -type f | sort | xargs md5sum; done 2>&1 | md5sum"


def says_nine(t, agent):
    """Check 2."""
    before, _ = agent.run("uname -r")
    at, size, _ = agent.run("grep ' uname_major$' /boot/world.map")[0].split()
    if not before.startswith("6.") or int(size) < 6:
        raise Failed(f"before the change uname -r must begin with 6, and its function must have room for 6 bytes, but there is {before!r} and {size}")
    text, _ = agent.run(f"printf '{NINE}' | dd of=/dev/world bs=1 seek={at} conv=notrunc 2>/dev/null; uname -r; uname -s")
    if text.split() != ["9" + before.strip()[1:], "Linux"]:
        raise Failed(f"after the change uname -r must begin with 9, but it says {text!r}")
    t.say(f"uname -r said {before.strip()}, and after 6 new bytes at {at} of /dev/world {text.split()[0]}")


def newest(agent, job):
    """What the background program printed last. Its first line is its process number."""
    lines = output(agent.good("job", job=job, seconds=1)[0])[1].split()
    return lines[0], lines[-1]


def changes_a_variable(t, agent, job):
    """Check 3."""
    pid, value = newest(agent, job)
    if value != OLD:
        raise Failed(f"the program must print {OLD}, but it prints {value!r}")
    # Looks through everything that the program may write to, and changes the value wherever it stands.
    script = f"""
for area in $(awk '$2 ~ /^rw/ {{ print $1 }}' /proc/{pid}/maps); do
  from=$((0x${{area%-*}})); to=$((0x${{area#*-}}))
  for at in $(dd if=/proc/{pid}/mem bs=4096 skip=$((from / 4096)) count=$(((to - from) / 4096)) 2>/dev/null | strings -t d | awk '/{OLD}/ {{ print $1 + index($0, "{OLD}") - index($0, $2) }}'); do
    printf {NEW} | dd of=/proc/{pid}/mem bs=1 seek=$((from + at)) conv=notrunc 2>/dev/null
    echo changed $((from + at))
  done
done"""
    text, _ = agent.run(script)
    _, value = newest(agent, job)
    if value != NEW:
        raise Failed(f"after the change the program must print {NEW}, but it prints {value!r}; the change said {text!r}")
    t.say(f"process {pid}: {text.count('changed')} places in its memory changed, and now it prints {value}")


def deletes_everything(t, agent):
    """Check 4."""
    agent.good("run", cmd="rm -rf /bin /lib /etc")
    if "no such file" not in (text := agent.bad("read", path="/bin/busybox")).lower():
        raise Failed(f"/bin/busybox must be gone, but reading it gives {text!r}")
    text, error, _ = agent.call("run", cmd="echo still here")
    if "still here" in text.replace("echo still here", ""):
        raise Failed(f"without /bin no command can run, but it gives {text!r}")
    t.say(f"/bin, /lib and /etc are gone; a command now gives {text.splitlines()[0]!r}")


def run(t):
    x = t00.TABLE
    pc = t.machine()
    with t.check(1, CHECKS[1]):
        start(t, pc, x, 1)
        go(pc, x, 1)
        agent = Caller(pc)
        if (text := agent.run("id -u")[0]).strip() != "0":
            raise Failed(f"id -u must say 0, but it says {text!r}")
    with t.check(2, CHECKS[2]):
        job = agent.job(LOOP)
        files, before = agent.run(ALL_FILES)
        says_nine(t, agent)
    with t.check(3, CHECKS[3]):
        changes_a_variable(t, agent, job)
    with t.check(4, CHECKS[4]):
        deletes_everything(t, agent)
    with t.check(5, CHECKS[5]):
        agent.good("back", to=before, note="T02")
        again, _ = agent.run(ALL_FILES)
        release, _ = agent.run("uname -r")
        _, value = newest(agent, job)
        if again != files or not release.startswith("6.") or value != OLD:
            raise Failed(f"after going back all must be as before, but the files are {again!r} instead of {files!r}, "
                         f"uname -r says {release!r}, and the program prints {value!r}")
        t.say(f"back at moment {before}: the same files, uname -r says {release.strip()}, and the program prints {value}")
        t.disk_is_right(pc)
