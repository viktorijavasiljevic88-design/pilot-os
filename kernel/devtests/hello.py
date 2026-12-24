#!/usr/bin/env python3
"""The kernel starts, says its first lines, and runs one program in ring 3.

Image: the test program "hello" in the place of the screen.

    python3 kernel/devtests/hello.py
"""

import re
import struct
import time
import uuid

from pc import Pc, build, floor_sum, run_test

PROGRAMS = ["screen", "history", "door", "sender 0", "sender 1", "sender 2", "sender 3", "net", "port"]
VENDOR = uuid.UUID("6b1f0f5e-7c1d-4b61-9c55-70696c6f7431")


def saved_value(vars_fd, name):
    """The value that the firmware keeps under `name` in the PC's own small memory (vars.fd).

    Returns (attributes, vendor, value) of the copy that counts, or None.
    The firmware's layout: 60 bytes of head, the name in UTF-16, the value.
    """
    data, key, at = vars_fd.read_bytes(), name.encode("utf-16-le") + b"\0\0", -1
    while (at := data.find(key, at + 1)) >= 0:
        head = at - 60
        start, state, _, attributes = struct.unpack_from("<HBBI", data, head)
        name_len, value_len = struct.unpack_from("<II", data, head + 36)
        if start == 0x55AA and state == 0x3F:  # 0x3F = this copy counts
            value = data[at + name_len:at + name_len + value_len]
            return attributes, uuid.UUID(bytes_le=data[head + 44:head + 60]), value
    return None


def test(c, options):
    image = build("hello", ["screen=hello"], options.bad, options.target_dir)
    pc = Pc(image, options.runs / "a").start()
    try:
        c.wait("the kernel's first line comes within 90 s", pc, r"^Pilot OS kernel\. Broken builds: (none|bad_\w+)$", 90)
        ready = c.wait("the kernel gets ready", pc, r"^kernel ready", 30)
        text = pc.text()
        kernel = text[text.find("Pilot OS kernel."):]
        c.check("this is start 1", re.search(r"^start 1$", kernel, re.M) is not None)
        said = re.search(r"^floor_sum ([0-9a-f]{64})$", kernel, re.M)
        c.check("floor_sum is the SHA-256 of the kernel file and the program files", said is not None and said.group(1) == floor_sum(image),
                f"the kernel says {said and said.group(1)}, the files give {floor_sum(image)}")
        memory = dict((name, (int(at, 16), int(size, 16))) for name, at, size in re.findall(r"^MEM (.+) (0x[0-9a-f]+) (0x[0-9a-f]+)$", kernel, re.M))
        wanted = ["kernel", "screen"] + [f"wire{n}" for n in range(13)]
        c.check("a MEM line for the kernel, each wire and the program", sorted(memory) == sorted(wanted), str(sorted(memory)))
        pieces = sorted(memory.values())
        apart = all(a + a_len <= b for (a, a_len), (b, _) in zip(pieces, pieces[1:]))
        c.check("the pieces of memory do not overlap and are whole pages", apart and all(at % 4096 == 0 and size % 4096 == 0 for at, size in pieces))
        # 4 MB heap, 64 KB stack, one page of StartInfo, and the file (section 3).
        c.check("the screen has its 4 MB heap and 64 KB stack", memory.get("screen", (0, 0))[1] >= (4 << 20) + (64 << 10) + 2 * 4096)
        absent = re.findall(r"^no program (.+) in this build$", kernel, re.M)
        c.check("one line for each program that is not in the image", absent == PROGRAMS[1:], str(absent))
        c.check("the missing parts are named", "not in this build: the disk, the network card" in kernel)

        c.wait("the program says its line", pc, r"^screen: hello from program 0, start 1$", 10)
        # WAIT with a time, and TIME: one line a second.
        first = c.wait("the program counts seconds", pc, r"^screen: 2 s$", 15)
        began = time.time()
        if c.wait("... and goes on counting", pc, r"^screen: 5 s$", 15):
            took = time.time() - began
            c.check("three seconds of the program are about three seconds", 2.0 <= took <= 5.0, f"{took:.1f} s")

        # Section 17.2: "Does the kernel run with SMAP on?"
        r = pc.registers()
        cr4, cr0, efer = r.get("CR4", 0), r.get("CR0", 0), r.get("EFER", 0)
        c.check("CR4: SMEP, SMAP and UMIP are on", cr4 >> 20 & 1 and cr4 >> 21 & 1 and cr4 >> 11 & 1, hex(cr4))
        c.check("CR4 is exactly what section 4 lists", cr4 == 0x300E60, hex(cr4))
        c.check("CR0 is exactly what section 4 lists", cr0 == 0x80010033, hex(cr0))
        c.check("EFER: SCE, LME, LMA, NXE", efer == 0xD01, hex(efer))
        c.check("no UMIP line on a processor that has UMIP", "no UMIP" not in pc.text())
        # The MEM lines are for looking into memory (15.3). Look: the last
        # page of the program's memory is its StartInfo.
        at, size = memory.get("screen", (0, 4096))
        dump = options.runs / "startinfo.bin"
        pc.qmp("pmemsave", val=at + size - 4096, size=16, filename=str(dump))
        c.check("the MEM line of the program leads to its memory", dump.read_bytes() == b"PILOTSTA" + bytes([1, 0, 0, 0, 0, 0, 0, 0]), str(dump.read_bytes()))

        # Kernel step 4: bus mastering is off for every device on PCI bus 0.
        # The firmware had it on for the disk it started from.
        on = []
        for device in range(32):
            # QEMU's q35 PC shows the settings of bus 0 from 0xB0000000 or 0xE0000000 on, 4 KB for each function.
            for base in (0xB000_0000, 0xE000_0000):
                words = pc.qmp("human-monitor-command", **{"command-line": f"xp /2xw {base + (device << 15):#x}"})
                found = re.findall(r"0x([0-9a-f]{8})", words)
                if len(found) == 2 and found[0] not in ("ffffffff", "00000000") and int(found[1], 16) & 4:
                    on.append(f"device {device}: {found[0]}")
        seen = pc.qmp("human-monitor-command", **{"command-line": "xp /1xw 0xb0010000"}) + pc.qmp("human-monitor-command", **{"command-line": "xp /1xw 0xe0010000"})
        c.check("the test can see the devices (the disk is device 2)", "10421af4" in seen, seen)
        c.check("bus mastering is off for every device on PCI bus 0", not on, str(on))

        idle = pc.cpu_seconds()
        time.sleep(3)
        c.check("a PC whose one program sleeps uses little processor time", pc.cpu_seconds() - idle < 1.0, f"{pc.cpu_seconds() - idle:.2f} s in 3 s")
    finally:
        pc.stop()

    # Section 4, step 4: the two saved values. Attributes 3 = kept without
    # power, and readable only before the kernel starts.
    vars_fd = options.runs / "a" / "vars.fd"
    starts, key = saved_value(vars_fd, "PilotStarts"), saved_value(vars_fd, "PilotKey")
    c.check("PilotStarts is saved as 1, hidden after the start", starts == (3, VENDOR, (1).to_bytes(8, "little")), str(starts))
    c.check("PilotKey is saved, 32 bytes, hidden after the start", key is not None and key[:2] == (3, VENDOR) and len(key[2]) == 32 and any(key[2]))

    # The same PC again: the count of starts goes up, the key stays.
    pc = Pc(image, options.runs / "a", keep_vars=True).start()
    try:
        c.wait("the second start says start 2", pc, r"^start 2$", 90)
        c.wait("... and the program sees it too", pc, r"^screen: hello from program 0, start 2$", 30)
    finally:
        pc.stop()
    starts = saved_value(vars_fd, "PilotStarts")
    c.check("PilotStarts is saved as 2", starts == (3, VENDOR, (2).to_bytes(8, "little")), str(starts))
    c.check("PilotKey is made once and then kept", key is not None and saved_value(vars_fd, "PilotKey") == key)

    # A processor without UMIP: the kernel says so and starts all the same.
    pc = Pc(image, options.runs / "b", cpu="max,-pcid,-x2apic,-umip").start()
    try:
        c.wait("without UMIP the kernel says: no UMIP", pc, r"^no UMIP$", 90)
        c.wait("... and runs the program", pc, r"^screen: hello from program 0, start 1$", 30)
        c.check("... with UMIP off in CR4", pc.registers().get("CR4") == 0x300660, hex(pc.registers().get("CR4", 0)))
    finally:
        pc.stop()


if __name__ == "__main__":
    run_test("hello", test)
