"""One PC in QEMU: its run folder, its process, its controls.

The harness starts QEMU itself, keeps the process id, and stops only that
process (contract, sections 2 and 15.3). Every wait has a time limit, and no
wait outlives the PC: if QEMU ends, or the kernel says that the PC stops, the
wait ends at once and says so.
"""

import atexit
import ctypes
import errno
import hashlib
import os
import shlex
import shutil
import signal
import subprocess
import time
from pathlib import Path

from . import pilot
from .serial import Com1, TimedOut
from .qmp import Qmp, QmpError
from .screen import Screen

# The command of the contract, section 15.3, word for word. RUN stands for the
# run folder. The self-test compares this text with the contract.
QEMU_COMMAND = r"""
qemu-system-x86_64 -machine q35,accel=tcg,kernel-irqchip=off -cpu max,-pcid,-x2apic -smp 1 -m 1024 \
 -drive if=pflash,format=raw,readonly=on,file=/usr/share/OVMF/OVMF_CODE_4M.fd \
 -drive if=pflash,format=raw,file=RUN/vars.fd \
 -device intel-iommu,intremap=off \
 -drive id=d0,if=none,format=raw,file=RUN/disk.img,cache=writeback \
 -device virtio-blk-pci,drive=d0,disable-legacy=on,iommu_platform=on,bootindex=0 \
 -netdev user,id=n0 -object filter-dump,id=f0,netdev=n0,file=RUN/net.pcap \
 -device virtio-net-pci,netdev=n0,disable-legacy=on,iommu_platform=on,romfile= \
 -vga std -display none \
 -serial file:RUN/com1.log -serial null -serial unix:RUN/agent0.sock,server=on,wait=off -serial unix:RUN/agent1.sock,server=on,wait=off \
 -qmp unix:RUN/qmp.sock,server=on,wait=off -no-reboot
"""

# With PILOT_KVM=1 the processor of this computer runs the programs of the PC itself, and nothing
# imitates it (Linux with /dev/kvm). The rest of the PC stays the same. New versions of KVM bring
# the interrupt chips themselves and refuse to do without them.
REAL_PROCESSOR = {"-machine": "q35,accel=kvm,kernel-irqchip=on", "-cpu": "host,-pcid,-x2apic"}

# The fresh state of the PC's own small memory (15.3): vars.fd begins as a copy of this.
OVMF_VARS = "/usr/share/OVMF/OVMF_VARS_4M.fd"

SOCKETS = ("agent0.sock", "agent1.sock", "qmp.sock")
# A unix socket path is limited to about 107 bytes by the system.
SOCKET_PATH_MAX = 100


class MachineGone(Exception):
    """QEMU ended by itself, or the kernel stopped the PC."""


def qemu_arguments(run, memory_mb=1024):
    """The command of section 15.3 for one run folder, as a list of arguments."""
    arguments = [word.replace("RUN/", f"{run}/") for word in shlex.split(QEMU_COMMAND.replace("\\\n", " "))]
    arguments[arguments.index("-m") + 1] = str(memory_mb)      # 2048 for the npm image
    for option, value in REAL_PROCESSOR.items() if os.environ.get("PILOT_KVM") == "1" else ():
        arguments[arguments.index(option) + 1] = value
    return arguments


def filled(file):
    """The parts of an open file that are no hole, as (place, bytes). A disk image is mostly holes."""
    size, at = os.fstat(file.fileno()).st_size, 0
    while at < size:
        try:
            start = os.lseek(file.fileno(), at, os.SEEK_DATA)
            end = os.lseek(file.fileno(), start, os.SEEK_HOLE)
        except OSError as problem:
            if problem.errno == errno.ENXIO:            # only a hole is left
                return
            start, end = at, size                       # this system cannot tell holes: take the rest
        except AttributeError:
            start, end = at, size
        if end <= start:                                # never stand still on an odd answer
            start, end = at, size
        while start < end:
            piece = os.pread(file.fileno(), min(1 << 20, end - start), start)
            if not piece:
                break
            yield start, piece
            start += len(piece)
        at = end


def copy_sparse(source, to):
    """Copies a file and keeps its holes."""
    with open(source, "rb") as old, open(to, "wb") as new:
        new.truncate(os.fstat(old.fileno()).st_size)
        for at, piece in filled(old):
            os.pwrite(new.fileno(), piece, at)


def sum_of(path):
    """The SHA-256 over what a file holds. A hole and zeros count the same, so it only changes when a byte does."""
    found, empty = hashlib.sha256(), bytes(4096)
    with open(path, "rb") as file:
        for at, piece in filled(file):
            # The parts begin at multiples of 4,096: that is how holes are kept.
            for start in range(0, len(piece), 4096):
                if (block := piece[start:start + 4096]) != empty[:len(block)]:
                    found.update(b"%d:" % (at + start))
                    found.update(block)
        found.update(b"%d" % os.fstat(file.fileno()).st_size)
    return found.hexdigest()


try:
    _PRCTL = ctypes.CDLL(None).prctl
except (OSError, AttributeError, TypeError):            # not a system with prctl; TypeError comes from Windows
    _PRCTL = None


def die_with_parent():
    """Runs in a new process just before it becomes QEMU (or one run of the harness).

    Asks the system to stop that process if the harness dies without stopping
    it, for example when the harness itself is killed. Otherwise such a QEMU
    would run on for ever, and nobody else is allowed to stop it.
    """
    if _PRCTL is not None:
        _PRCTL(1, int(signal.SIGKILL))                  # 1 = PR_SET_PDEATHSIG


# Every PC that is on. They are all stopped when the harness ends, however it ends.
_ON = set()


def stop_all():
    for machine in list(_ON):
        machine.stop()


atexit.register(stop_all)


class Machine:
    """One PC. `image` is a folder with disk.img and vars.fd; `run` gets fresh copies of both."""

    def __init__(self, image, run, memory_mb=1024, edit=None, say=print):
        self.image, self.run = Path(image).resolve(), Path(run).resolve()
        self.memory_mb, self.edit, self.say = memory_mb, edit, say
        self.process = self.qmp = self.com1 = self.screen = None
        self.starts = 0
        self.started = None
        # Tests that expect the kernel to stop the PC set this to False.
        self.stop_is_failure = True
        self._stop_seen = 0
        self._off = False           # switched off by `stop`, not by itself
        self._keys_free = 0.0       # when QEMU has let go of the keys pressed last
        self.key_sent = None        # the moment just before the last press was sent to QEMU

        if "," in str(self.run):
            raise ValueError(f"the run folder {self.run} has a comma in its name; QEMU would read it as the end of an option")
        if len(str(self.run / max(SOCKETS, key=len)).encode()) > SOCKET_PATH_MAX:
            raise ValueError(f"the run folder {self.run} is too deep: the path of a socket in it would be too long for the system")
        self.run.mkdir(parents=True, exist_ok=True)
        for name in ("disk.img", "vars.fd"):
            if not (self.image / name).is_file():
                raise FileNotFoundError(f"{self.image / name} is missing")
            copy_sparse(self.image / name, self.run / name)

    # --- on and off -------------------------------------------------------

    def arguments(self):
        """The command that starts this PC: the one of section 15.3, unless the test changed it with `edit`.

        A test that must start the PC in another way, for example without the
        IOMMU (T05), gives `edit`: a function from the list of arguments to
        the changed list.
        """
        arguments = qemu_arguments(self.run, self.memory_mb)
        return list(self.edit(arguments)) if self.edit is not None else arguments

    def alive(self):
        return self.process is not None and self.process.poll() is None

    @property
    def pid(self):
        return self.process.pid if self.process is not None else None

    def start(self):
        """Switches the PC on. It keeps the disk.img and vars.fd of its run folder from the start before."""
        if self.alive():
            raise RuntimeError("this PC is already on")
        # QEMU begins these files anew at every start. Keep those of the start before.
        for name in ("com1.log", "net.pcap"):
            old = self.run / name
            if old.exists():
                old.rename(old.with_name(f"{old.stem}.start{self.starts}{old.suffix}"))
        for name in SOCKETS:
            (self.run / name).unlink(missing_ok=True)
        self.starts += 1

        arguments = self.arguments()
        if shutil.which(arguments[0]) is None:
            raise MachineGone(f"{arguments[0]} is not installed")
        with open(self.run / "qemu.log", "ab") as log:
            log.write(f"--- start {self.starts}: {shlex.join(arguments)}\n".encode())
            log.flush()
            self.process = subprocess.Popen(arguments, stdin=subprocess.DEVNULL, stdout=log, stderr=subprocess.STDOUT,
                                            cwd=self.run, preexec_fn=die_with_parent)
        _ON.add(self)
        self.started = time.monotonic()
        self.screen = None
        self._stop_seen = 0
        self._off = False
        self.com1 = Com1(self.run / "com1.log", check=self.check)
        try:
            self.qmp = Qmp(self.run / "qmp.sock", limit=15.0)
        except QmpError as problem:
            self.check()                                # says more if QEMU has ended
            self.stop()
            raise MachineGone(f"QEMU started (process {self.pid}) but its control socket did not answer: {problem}") from None
        return self

    def stop(self):
        """Switches the PC off like a power cut: kills the QEMU process that this object started, by its process id."""
        if self.qmp is not None:
            self.qmp.close()
            self.qmp = None
        if self.process is not None and self.process.poll() is None:
            self.process.kill()
            self.process.wait(timeout=30)
            self._off = True
        _ON.discard(self)

    power_cut = stop

    def qemu_said(self):
        """What QEMU itself wrote, for people who read a failure."""
        try:
            text = (self.run / "qemu.log").read_text(errors="replace").strip()
        except FileNotFoundError:
            return ""
        return "\n".join("  | " + line for line in text.splitlines()[-12:])

    def check(self):
        """Raises MachineGone if this PC cannot do anything any more."""
        if self.process is None:
            raise MachineGone("this PC was never switched on")
        if self._off:
            raise MachineGone("this PC is switched off")
        code = self.process.poll()
        if code is not None:
            # With -no-reboot QEMU ends with code 0 when the PC resets itself.
            why = ("It was started with -no-reboot, so this is what a reset of the PC looks like, for example after a fault "
                   "that the kernel did not catch." if code == 0 else "QEMU itself gave up:")
            raise MachineGone(f"QEMU (process {self.process.pid}) ended by itself with code {code}, "
                              f"{self.since_start():.1f} s after its start. {why}\n{self.qemu_said()}")
        if self.stop_is_failure and self.com1 is not None:
            self.com1.look()
            lines = self.com1.lines
            while self._stop_seen < len(lines):
                found = pilot.STOPS.search(lines[self._stop_seen].text)
                self._stop_seen += 1
                if found:
                    raise MachineGone(f"the kernel stopped the PC: {found.group(1)}")

    def since_start(self):
        return time.monotonic() - self.started

    def cpu_seconds(self):
        """The processor time that this QEMU has used so far."""
        fields = Path(f"/proc/{self.pid}/stat").read_text().rsplit(")", 1)[1].split()
        return (int(fields[11]) + int(fields[12])) / os.sysconf("SC_CLK_TCK")

    def sleep(self, seconds):
        """Waits, and notices if the PC goes away meanwhile."""
        end = time.monotonic() + seconds
        while (left := end - time.monotonic()) > 0:
            self.check()
            time.sleep(min(0.05, left))

    # --- the owner's hands and eyes ---------------------------------------

    def press(self, *keys, hold_ms=100):
        """Presses keys together as the owner would, and lets them go after `hold_ms`.

        Returns the moment (time.monotonic) at which QEMU had taken the keys;
        `key_sent` is the moment just before they were sent to it. The key
        went down between the two. QEMU puts a key into a line behind keys
        that it still holds, so this waits first until the keys pressed before
        are free.
        """
        self.check()
        while (left := self._keys_free - time.monotonic()) > 0:
            time.sleep(min(0.02, left))
        self.key_sent = time.monotonic()
        self.qmp.send_key(*keys, hold_ms=hold_ms)
        pressed = time.monotonic()
        # QEMU holds the keys for hold_ms and then waits as long again.
        self._keys_free = pressed + 2 * hold_ms / 1000 + 0.05
        return pressed

    def screenshot(self):
        """Takes a picture of the screen and reads the text on it."""
        self.screen, picture = self._picture()
        if os.environ.get("PILOT_KVM") == "1":
            # A real processor goes on drawing while QEMU reads the picture. Two equal ones in a row are whole.
            for _ in range(20):
                before = picture
                self.screen, picture = self._picture()
                if picture == before:
                    break
        return self.screen

    def _picture(self):
        self.check()
        path = self.run / "screen.ppm"
        self.qmp.screendump(path)
        end = time.monotonic() + 2.0
        while True:
            try:
                picture = path.read_bytes()
                return Screen.from_ppm(picture), picture
            except (ValueError, FileNotFoundError) as problem:
                if time.monotonic() >= end:
                    raise MachineGone(f"the screenshot that QEMU wrote cannot be read: {problem}") from None
                time.sleep(0.01)

    def wait_screen(self, problem_of, limit, every=0.05):
        """Takes pictures until `problem_of(screen)` finds nothing wrong, which it says by returning None.

        Returns (screen, seconds it took). A picture counts if it was asked
        for within `limit`. Raises TimedOut with the problem of the last one.
        """
        began = time.monotonic()
        while True:
            asked = time.monotonic()
            screen = self.screenshot()
            problem = problem_of(screen)
            if problem is None:
                return screen, asked - began
            if asked - began >= limit:
                raise TimedOut(f"after {limit:g} s the screen still does not show it: {problem}")
            time.sleep(max(0.0, min(every, began + limit - time.monotonic())))

    # --- looking inside ---------------------------------------------------

    def memory(self, address, length):
        """`length` bytes of the PC's memory from physical `address` on."""
        self.check()
        path = self.run / "memory.bin"
        self.qmp.pmemsave(address, length, path)
        data = path.read_bytes()
        path.unlink()
        if len(data) != length:
            raise MachineGone(f"QEMU saved {len(data)} bytes of memory, not {length}")
        return data

    def mem_lines(self):
        """The MEM lines of COM1 so far: name -> (physical address, length)."""
        self.com1.look()
        found = {}
        for line in self.com1.lines:
            if (one := pilot.MEM.search(line.text)):
                found[one.group(1)] = (int(one.group(2), 16), int(one.group(3), 16))
        return found

    # --- the disk ---------------------------------------------------------

    def flushes(self):
        """How often the PC has asked the disk to make everything safe (`flush_operations` of d0)."""
        return self.qmp.blockstats("d0")["flush_operations"]

    def brake(self, on):
        """Puts the brake on the disk, or takes it off (15.3).

        With the brake on, the PC may write 1 byte per second. The first write
        after that still passes at once, so "put the brake on" always means
        both: call this, then let the PC use that one write up.
        """
        self.qmp.io_throttle("d0", bps_wr=1 if on else 0)
