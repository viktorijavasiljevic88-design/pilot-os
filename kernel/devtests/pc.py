"""What the kernel's own tests (kernel/devtests) share.

- `Pc`: one PC in QEMU, started with the command of the contract
  (docs/first-version.md, section 15.3). It reads the first serial port from
  a file, presses keys and takes screenshots through QMP, and stops only the
  QEMU it started, by process id.
- `Checks`: counts the checks of one test and prints one line for each.
- `run_test`: what every test script does: read the options, build the
  image with tools/build.py, run the checks, end with 0 or 1.

Python standard library only (Pillow is used if a test asks for a PNG).
"""

import argparse
import hashlib
import json
import os
import re
import shutil
import signal
import socket
import subprocess
import sys
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent.parent
OVMF_CODE = "/usr/share/OVMF/OVMF_CODE_4M.fd"
OVMF_VARS = "/usr/share/OVMF/OVMF_VARS_4M.fd"
# Screen control codes that the firmware writes on the serial port.
CONTROL = re.compile(r"\x1b\[[0-9;=?]*[A-Za-z]")


class Failed(Exception):
    """A check of a test did not hold."""


def build(name, places, bad=None, target_dir=None):
    """Builds the test image `name` with tools/build.py and returns its folder.

    `places` says which test program stands in for which floor program, for
    example ["screen=hello", "port=ticker"].
    """
    command = [sys.executable, str(ROOT / "tools" / "build.py"), "devtest", name, *places]
    if bad:
        command += ["--bad", bad]
    if target_dir:
        command += ["--target-dir", str(target_dir)]
    done = subprocess.run(command, capture_output=True, text=True)
    if done.returncode != 0:
        raise Failed(f"the image {name} could not be built:\n{done.stdout[-3000:]}{done.stderr[-3000:]}")
    return ROOT / "out" / (f"devtest-{name}" + (f"-{bad}" if bad else ""))


def floor_sum(image):
    """SHA-256 over the kernel file and the six program files, as section 4 defines it."""
    parts = Path(image) / "parts"
    names = ["kernel", "screen", "history", "door", "sender", "net", "port"]
    return hashlib.sha256(b"".join((parts / name).read_bytes() for name in names)).hexdigest()


class Pc:
    def __init__(self, image, run, iommu=True, cpu="max,-pcid,-x2apic", keep_vars=False, card=True, around=(), mac=None, extra=()):
        """`image` is a folder with disk.img (out/NAME); `run` is the folder of this PC.

        The run folder is emptied and gets a fresh copy of disk.img and a
        fresh vars.fd (the PC's own small memory). With `keep_vars` the
        vars.fd of an earlier start in the same folder is kept: this is the
        same PC, started again.

        `card` = False leaves the network card out. `around` names devices
        ("disk", "card") that go around the IOMMU. `mac` is the network
        address of the card, `extra` more options for QEMU.
        """
        self.image, self.run = Path(image), Path(run)
        self.iommu, self.cpu, self.card, self.around, self.mac, self.extra = iommu, cpu, card, around, mac, list(extra)
        self.process = None
        self.qmp_file = None
        if self.run.exists() and not keep_vars:
            shutil.rmtree(self.run)
        self.run.mkdir(parents=True, exist_ok=True)
        subprocess.run(["cp", "--sparse=always", str(self.image / "disk.img"), str(self.run / "disk.img")], check=True)
        if not (self.run / "vars.fd").exists():
            shutil.copyfile(OVMF_VARS, self.run / "vars.fd")

    def command(self):
        r = self.run
        machine, cpu = "q35,accel=tcg,kernel-irqchip=off", self.cpu
        if os.environ.get("PILOT_KVM") == "1":      # the processor of this computer, not an imitated one (bench/harness/machine.py)
            machine, cpu = "q35,accel=kvm,kernel-irqchip=on", cpu.replace("max", "host", 1)
        c = ["qemu-system-x86_64", "-machine", machine, "-cpu", cpu, "-smp", "1", "-m", "1024",
             "-drive", f"if=pflash,format=raw,readonly=on,file={OVMF_CODE}",
             "-drive", f"if=pflash,format=raw,file={r}/vars.fd"]
        if self.iommu:
            c += ["-device", "intel-iommu,intremap=off"]
        # A PC without an IOMMU (test of the refusal): the devices cannot ask for one either.
        disk, card = ("on" if self.iommu and name not in self.around else "off" for name in ("disk", "card"))
        mac = f",mac={self.mac}" if self.mac else ""
        c += ["-drive", f"id=d0,if=none,format=raw,file={r}/disk.img,cache=writeback",
              "-device", f"virtio-blk-pci,drive=d0,disable-legacy=on,iommu_platform={disk},bootindex=0"]
        if self.card:
            c += ["-netdev", "user,id=n0", "-object", f"filter-dump,id=f0,netdev=n0,file={r}/net.pcap",
                  "-device", f"virtio-net-pci,netdev=n0,disable-legacy=on,iommu_platform={card},romfile={mac}"]
        c += ["-vga", "std", "-display", "none",
              # COM1: the kernel's lines. COM2: nobody, because the firmware listens there. COM3 and COM4: the agents.
              "-serial", f"file:{r}/com1.log", "-serial", "null", "-serial", f"unix:{r}/agent0.sock,server=on,wait=off",
              "-serial", f"unix:{r}/agent1.sock,server=on,wait=off",
              "-qmp", f"unix:{r}/qmp.sock,server=on,wait=off", "-no-reboot"]
        return c + self.extra

    def start(self):
        for name in ("com1.log", "qmp.sock", "agent0.sock", "agent1.sock"):
            (self.run / name).unlink(missing_ok=True)
        self.process = subprocess.Popen(self.command(), stdout=open(self.run / "qemu.out", "w"), stderr=subprocess.STDOUT)
        end = time.time() + 10
        while not (self.run / "qmp.sock").exists():
            if time.time() > end or self.process.poll() is not None:
                raise Failed("QEMU did not start: " + (self.run / "qemu.out").read_text()[-500:])
            time.sleep(0.05)
        link = socket.socket(socket.AF_UNIX)
        link.connect(str(self.run / "qmp.sock"))
        self.qmp_file = link.makefile("rw")
        self.qmp_file.readline()
        self.qmp("qmp_capabilities")
        self.started = time.time()
        return self

    def qmp(self, command, **arguments):
        message = {"execute": command}
        if arguments:
            message["arguments"] = arguments
        try:
            self.qmp_file.write(json.dumps(message) + "\n")
            self.qmp_file.flush()
            while True:
                answer = json.loads(self.qmp_file.readline())
                if "return" in answer:
                    return answer["return"]
                if "error" in answer:
                    raise Failed(f"QMP {command}: {answer['error']}")
        except (OSError, ValueError):
            # No answer: the PC is gone, for example because it restarted itself.
            raise Failed(f"QEMU has ended (at the QMP command {command})") from None

    def text(self):
        """All whole lines on the first serial port so far, without the firmware's screen control codes.

        The last line may still be on its way. Then it is left out: a check
        must not see half of it.
        """
        path = self.run / "com1.log"
        raw = path.read_bytes().decode("latin-1") if path.exists() else ""
        return CONTROL.sub("", raw[:raw.rfind("\n") + 1]).replace("\r", "")

    def lines(self, start=0):
        return self.text()[start:].split("\n")

    def wait_for(self, pattern, seconds, start=0):
        """Waits until the regular expression `pattern` is on the serial port (after position `start`).

        Returns the match. Raises Failed when the time is over.
        """
        end = time.time() + seconds
        while True:
            found = re.search(pattern, self.text()[start:], re.M)
            if found:
                return found
            if time.time() > end:
                raise Failed(f"no {pattern!r} on COM1 within {seconds} s. The last lines: " + " | ".join(self.lines()[-6:]))
            if self.process.poll() is not None:
                raise Failed(f"QEMU ended while waiting for {pattern!r}")
            time.sleep(0.05)

    def here(self):
        """The position on the serial port now, for a later `start=`."""
        return len(self.text())

    def count(self, pattern, start=0):
        return len(re.findall(pattern, self.text()[start:], re.M))

    def key(self, name):
        """Presses and lets go one key, for example "g" or "f12"."""
        self.qmp("send-key", keys=[{"type": "qcode", "data": name}], **{"hold-time": 60})

    def screenshot(self, path):
        """Saves what the screen shows. `path` ends in .ppm, or in .png (needs Pillow)."""
        path = Path(path)
        path.parent.mkdir(parents=True, exist_ok=True)
        ppm = path.with_suffix(".ppm")
        ppm.unlink(missing_ok=True)
        self.qmp("screendump", filename=str(ppm))
        end = time.time() + 5
        while not ppm.exists() or ppm.stat().st_size == 0:
            if time.time() > end:
                raise Failed("no screenshot from QEMU")
            time.sleep(0.05)
        if path.suffix == ".png":
            from PIL import Image
            Image.open(ppm).save(path)
            ppm.unlink()
        return path

    def monitor(self, line):
        """One command of QEMU's own monitor, and what it prints."""
        return self.qmp("human-monitor-command", **{"command-line": line}).replace("\r", "")

    def memory(self, at, size):
        """`size` bytes of the PC's memory from the physical address `at` on."""
        dump = self.run / "memory.bin"
        self.qmp("pmemsave", val=at, size=size, filename=str(dump))
        return dump.read_bytes()

    def memory_lines(self):
        """The kernel's MEM lines (15.3): {name: (address, length)}."""
        found = re.findall(r"^MEM (.+) (0x[0-9a-f]+) (0x[0-9a-f]+)$", self.text(), re.M)
        return {name: (int(at, 16), int(size, 16)) for name, at, size in found}

    def settings(self, device, offset=0):
        """4 bytes of the settings of a device on PCI bus 0, as the PC sees them. The disk is device 2, the card device 3."""
        # QEMU's q35 PC shows them from 0xB0000000 or 0xE0000000 on, 4 KB for each function.
        for base in (0xB000_0000, 0xE000_0000):
            words = re.findall(r": 0x([0-9a-f]{8})", self.monitor(f"xp /1xw {base:#x}") + self.monitor(f"xp /1xw {base + (device << 15) + offset:#x}"))
            if len(words) == 2 and words[0] == "29c08086":  # device 0 of this PC
                return int(words[1], 16)
        raise Failed("the settings of the devices cannot be seen")

    def registers(self):
        """The processor's control registers, as QEMU shows them: {"CR0": ..., "CR4": ..., "EFER": ...}."""
        text = self.monitor("info registers")
        return {name: int(value, 16) for name, value in re.findall(r"\b(CR0|CR3|CR4|EFER)=([0-9a-fA-F]+)", text)}

    def agent(self, number):
        """A connection to the agent port: 0 is COM3, 1 is COM4."""
        link = socket.socket(socket.AF_UNIX)
        link.connect(str(self.run / f"agent{number}.sock"))
        return link

    def cpu_seconds(self):
        """Processor time that this QEMU has used so far."""
        fields = Path(f"/proc/{self.process.pid}/stat").read_text().rsplit(")", 1)[1].split()
        return (int(fields[11]) + int(fields[12])) / os.sysconf("SC_CLK_TCK")

    def stop(self):
        """Stops this QEMU, and only this one, by its process id. This is a power cut."""
        if self.process and self.process.poll() is None:
            os.kill(self.process.pid, signal.SIGKILL)
            self.process.wait(timeout=10)
        self.process = None


def read_ppm(path):
    """A screenshot as (width, height, bytes): 3 bytes per point, red green blue."""
    data = Path(path).read_bytes()
    kind, width, height, most = data.split(None, 4)[:4]
    assert kind == b"P6" and most == b"255", "not a plain colour picture"
    start = len(data) - int(width) * int(height) * 3
    return int(width), int(height), data[start:]


class Checks:
    """Counts the checks of one test and prints one line for each.

    With `stop_at_first` the first check that does not hold ends the test:
    that is how a broken build is run, where only the first failure counts.
    """

    def __init__(self, name, stop_at_first=False):
        self.name, self.failed, self.passed, self.stop_at_first = name, [], 0, stop_at_first

    def check(self, what, ok, detail=""):
        if ok:
            self.passed += 1
            print(f"  ok    {what}", flush=True)
        else:
            self.failed.append(what)
            print(f"  FAIL  {what}" + (f": {detail}" if detail else ""), flush=True)
            if self.stop_at_first:
                raise Failed(what)
        return ok

    def wait(self, what, pc, pattern, seconds, start=0):
        """A check that `pattern` comes on the serial port in time. Returns the match or None."""
        try:
            found = pc.wait_for(pattern, seconds, start)
        except Failed as problem:
            self.check(what, False, str(problem))
            return None
        self.check(what, True)
        return found


def run_test(name, test):
    """Runs one test script: `test(checks, options)` does the checks.

    Options: --bad NAME runs the same checks on the broken build NAME (they
    must then fail); --target-dir DIR is given to tools/build.py.
    The script ends with 0 if every check held, else with 1, and its last
    line names the checks that failed, the first one first.
    """
    parser = argparse.ArgumentParser(description=(test.__doc__ or name).strip().split("\n")[0])
    parser.add_argument("--bad", metavar="NAME", help="run on the broken build NAME (contract, section 15.8)")
    parser.add_argument("--target-dir", metavar="DIR", help="where cargo keeps its files")
    parser.add_argument("--seed", type=int, default=int(time.time()), help="for a test with random choices: run it again with the seed it printed")
    options = parser.parse_args()
    options.runs = ROOT / "out" / "devtests" / (name + (f"-{options.bad}" if options.bad else ""))
    checks = Checks(name + (f" [{options.bad}]" if options.bad else ""), stop_at_first=bool(options.bad))
    print(f"{checks.name}:", flush=True)
    try:
        test(checks, options)
    except Failed as problem:
        if str(problem) not in checks.failed:
            checks.failed.append(f"(the test could not go on) {problem}")
            print(f"  FAIL  {problem}", flush=True)
    except Exception as problem:  # a fault of the test script itself must not look like a pass
        checks.failed.append(f"(the test script broke) {type(problem).__name__}: {problem}")
        print(f"  FAIL  {checks.failed[-1]}", flush=True)
    if checks.failed:
        # One line, the first failed check first: kernel/devtests/all.py reads it.
        print(f"{checks.name}: FAILED at: " + "; ".join(what.split("\n")[0] for what in checks.failed), flush=True)
        sys.exit(1)
    print(f"{checks.name}: passed ({checks.passed} checks)", flush=True)
