#!/usr/bin/env python3
"""A first look at speed: the same work in Linux and in Pilot OS, one after the other, on this computer.

    python3 bench/speed/look.py FOLDER KERNEL [--runs 5] [--imitated]

FOLDER is what tools/package/make.py has made, KERNEL a Linux kernel (vmlinuz).
Both systems get the same virtual PC from QEMU: one processor of this computer
(KVM), 2 GB of memory. Both have the same files, seed/package/, in memory, so
the same programs do the same work. Linux runs twice: as it is, and without its
protections against leaks in the processor, which Pilot OS does not have yet.

The clock of the guest measures the work itself. For Pilot OS there is a second
number: how long the agent waits for its answer, together with the save of the
whole world that follows each step. Linux saves nothing.

This is for our own use, not for the public (docs/next/speed.md, 8.1, and
docs/next/claims.md, F2): most computers on which it runs are virtual machines
themselves. With --imitated no KVM is needed. That tests only this script.
"""

import argparse
import os
import re
import shutil
import stat
import statistics
import subprocess
import sys
import tempfile
import time
from pathlib import Path

sys.dont_write_bytecode = True
ROOT = Path(__file__).resolve().parents[2]
sys.path[:0] = [str(ROOT / "bench"), str(ROOT / "tools/package")]

import play  # noqa: E402

TREE = ROOT / "seed/package"

# What is measured: (name, what a person calls it, what comes before, the work).
WORK = [
    ("install", "npm install, 68 packages from npm's own store", "cd /root/demo; rm -rf node_modules", "npm install"),
    ("node", "start Node 10 times", ":", "for i in {1..10}; do node -e 0; done"),
    ("python", "start Python 20 times", ":", "for i in {1..20}; do python3 -c 'import json, sqlite3'; done"),
    ("programs", "start a small program 500 times", ":", "for i in {1..500}; do /bin/true; done"),
    ("commits", "40 git commits", "rm -rf /root/look; mkdir /root/look; cd /root/look; git init -q .",
     "for i in {1..40}; do echo $i > f$i; git add f$i; git -c user.name=a -c user.email=a@b commit -qm $i; done"),
    ("files", "write, read and delete 3,000 small files", "rm -rf /root/many; mkdir /root/many; cd /root/many",
     "for i in {1..3000}; do echo $i > $i; done; cat * | wc -c; cd /; rm -r /root/many"),
    ("calls", "200,000 calls of the system (dd, one byte each)", ":", "dd if=/dev/zero of=/dev/null bs=1 count=100000"),
    ("pipe", "2 million lines through two pipes", ":", "seq 1 2000000 | grep 7 | wc -l"),
    ("counting", "only counting, in Python", ":", "python3 -c 'x = 0\nfor i in range(6000000): x += i * i'"),
]

SCRIPT = "export HOME=/root PATH=/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin npm_config_update_notifier=false\ncase $1 in\n" + "".join(
    f"{name}) before() {{ {before}; }}; work() {{ {work}; }};;\n" for name, _, before, work in WORK) + """esac
before > /dev/null 2>&1
from=$EPOCHREALTIME
work > /tmp/said 2>&1
code=$? to=$EPOCHREALTIME
echo "LOOK $1 $(( ${to/./} - ${from/./} )) $code"
[ $code = 0 ] || tail -3 /tmp/said
"""

INIT = """#!/bin/bash
export PATH=/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin HOME=/root
mount -t proc proc /proc; mount -t sysfs sys /sys; mount -t devtmpfs dev /dev
exec > /dev/ttyS0 2>&1 < /dev/null
ip link set lo up
echo "LINUX $(uname -r)"
grep . /sys/devices/system/cpu/vulnerabilities/* | sed 's/.*vulnerabilities.//' | head -40
for run in {1..RUNS}; do for name in NAMES; do bash /look.sh $name; done; done
echo "LINUX the end"
echo o > /proc/sysrq-trigger
sleep 60
"""


def archive(tree, more):
    """The files of a folder, and some more, as Linux wants its first files (cpio, "newc"). All belong to root."""
    out, number = bytearray(), 0

    def add(name, mode, data=b""):
        nonlocal number
        number += 1
        name = name.encode() + b"\0"
        fields = (number, mode, 0, 0, 1, 0, len(data), 0, 0, 0, 0, len(name), 0)
        for piece in (b"070701" + b"".join(b"%08X" % field for field in fields) + name, data):
            out.extend(piece)
            out.extend(bytes(-len(out) % 4))

    for folder, folders, files in os.walk(tree):
        folders.sort()
        for name in sorted(files + [one for one in folders if os.path.islink(os.path.join(folder, one))]):
            path = Path(folder, name)
            data = os.readlink(path).encode() if path.is_symlink() else path.read_bytes()
            add(str(path.relative_to(tree)), path.lstat().st_mode, data)
        for name in folders:
            path = Path(folder, name)
            if not path.is_symlink():
                add(str(path.relative_to(tree)), path.stat().st_mode)
    for name in ("proc", "sys", "dev", "tmp"):
        if not (tree / name).exists():
            add(name, stat.S_IFDIR | 0o755)
    for name, text in more.items():
        add(name, stat.S_IFREG | 0o755, text.encode())
    add("TRAILER!!!", 0)
    return bytes(out)


def found_in(text, got):
    """Reads the lines of the script. Every work must end well."""
    for name, micro, code in re.findall(r"^LOOK (\w+) (\d+) (\d+)\s*$", text, re.M):
        if code != "0":
            raise SystemExit(f"look.py: {name} ended with exit code {code}: {text[-600:]}")
        got.setdefault(name, []).append(int(micro) / 1e6)


def linux(args, scratch, options):
    """All work in a Linux guest. Gives the times in seconds, and what Linux says about itself."""
    init = INIT.replace("RUNS", str(args.runs)).replace("NAMES", " ".join(name for name, *_ in WORK))
    first, log = scratch / "first-files", scratch / "linux.txt"
    if not first.is_file():
        first.write_bytes(archive(TREE, {"init": init, "look.sh": SCRIPT}))
    log.unlink(missing_ok=True)
    subprocess.run(["qemu-system-x86_64", "-machine", "q35,accel=" + ("tcg" if args.imitated else "kvm"), "-cpu", "max" if args.imitated else "host",
                    "-smp", "1", "-m", "2048", "-kernel", str(args.kernel), "-initrd", str(first), "-append", f"console=ttyS0 quiet rdinit=/init {options}",
                    "-display", "none", "-serial", f"file:{log}", "-nic", "none", "-no-reboot"], stdin=subprocess.DEVNULL, check=True, timeout=1500)
    text, got = log.read_text(errors="replace"), {}
    found_in(text, got)
    if "LINUX the end" not in text:
        raise SystemExit(f"look.py: Linux did not come to the end: {text[-600:]}")
    return got, text


def pilot(args, scratch):
    """All work in Pilot OS. Gives the times of the work, and the times until the agent had its answer."""
    folder = scratch / "pc"
    shutil.copytree(args.folder, folder)
    play.Window.starts = iter([play.START if args.imitated else play.FAST])
    pc = play.Window(folder)
    try:
        pc.com1.wait("history: world 0: it is at moment", 120.0)
        pc.sleep(2)
        pc.press("g")
        sys.path.insert(0, str(folder))
        from demo import Pilot
        agent, inside, outside = Pilot("look.py: the PC is off"), {}, {}
        agent.run(f"cat > /look.sh <<'END OF SCRIPT'\n{SCRIPT}END OF SCRIPT")
        for _ in range(args.runs):
            for name, *_ in WORK:
                began = time.monotonic()
                text, _ = agent.run(f"bash /look.sh {name}", seconds=600)
                outside.setdefault(name, []).append(time.monotonic() - began)
                found_in(text, inside)
        return inside, outside
    finally:
        pc.stop()


def shown(times):
    return f"{statistics.median(times):6.2f} ({min(times):.2f} to {max(times):.2f})"


def main():
    parser = argparse.ArgumentParser(description="The same work in Linux and in Pilot OS.")
    parser.add_argument("folder", type=Path, help="the folder that tools/package/make.py has made")
    parser.add_argument("kernel", type=Path, help="a Linux kernel, for example /boot/vmlinuz-...")
    parser.add_argument("--runs", type=int, default=5, help="how often everything is done")
    parser.add_argument("--imitated", action="store_true", help="without KVM, only to test this script")
    args = parser.parse_args()
    if not (TREE / "bin/bash").exists():
        raise SystemExit("look.py: seed/package is not there: python3 tools/package/make.py")
    with tempfile.TemporaryDirectory() as folder:
        scratch = Path(folder)
        plain, text = linux(args, scratch, "")
        inside, outside = pilot(args, scratch)
        bare, _ = linux(args, scratch, "mitigations=off")
    model = re.search(r"model name\s*: (.*)", Path("/proc/cpuinfo").read_text())
    print(f"processor: {model[1] if model else '?'}; this computer is {'a virtual machine itself' if 'hypervisor' in Path('/proc/cpuinfo').read_text() else 'a real one'}")
    print("\n".join(line for line in text.splitlines() if line.startswith("LINUX") or "Mitigation" in line))
    print(f"\nseconds, the median of {args.runs} runs (the shortest to the longest)\n")
    print(f"{'':48}{'Linux':>24}{'without protections':>24}{'Pilot OS':>24}{'and saved, for the agent':>26}   Pilot / Linux")
    for name, what, *_ in WORK:
        ratio = statistics.median(inside[name]) / statistics.median(plain[name])
        print(f"{what:48}{shown(plain[name]):>24}{shown(bare[name]):>24}{shown(inside[name]):>24}{shown(outside[name]):>26}   {ratio:.2f}")


if __name__ == "__main__":
    main()
