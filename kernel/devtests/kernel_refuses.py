#!/usr/bin/env python3
"""The kernel refuses a PC whose devices it cannot fence in (T05, parts b and
c; section 4, steps 1, 4 and 5).

Image: that of disk.py. First the fence itself: a network card that goes
around the IOMMU, a disk that does (QEMU's option `iommu_platform=off`), and
no IOMMU at all. Then PCs without a card, with two cards, with two disks. And
a card whose registers seem to lie where something else is; this script writes
such an address into it before the kernel starts. Each PC must say why it
stops, no program may run, and no device may reach memory.
Broken build: bad_nofence_ok goes on; the first check fails.

    python3 kernel/devtests/kernel_refuses.py
"""

import time

from boot_refuses import NO_IOMMU
from debugger import SETTINGS, at_kernel_start, option
from disk import PLACES, orders
from pc import Pc, build, run_test

SECOND_CARD = ["-netdev", "user,id=n1", "-device", "virtio-net-pci,netdev=n1,disable-legacy=on,iommu_platform=on,romfile="]
SECOND_DISK = ["-drive", "id=d1,if=none,format=raw,file=/dev/null,readonly=on", "-device", "virtio-blk-pci,drive=d1,disable-legacy=on,iommu_platform=on"]
DISK, CARD = SETTINGS + (2 << 15), SETTINGS + (3 << 15)  # their settings: they are the devices 2 and 3
ELSEWHERE = "THE PC STOPS: the network card cannot be used: its registers lie where something else is"


def registers_at(address):
    """Writes another address into memory bar 4 of the card, where its registers are."""
    def change(debugger):
        debugger.write32(CARD + 0x20, address & 0xFFFF_FFFF)
        debugger.write32(CARD + 0x24, address >> 32)
    return change


def registers_over_disk(debugger):
    """Where the firmware puts the registers of the disk depends on the processor."""
    for half in (0x20, 0x24):
        debugger.write32(CARD + half, debugger.read32(DISK + half) & (0xFFFF_FFF0 if half == 0x20 else 0xFFFF_FFFF))


def table_over_disk(debugger):
    """The table of the card's interrupts lies over registers of the disk that only the disk's driver uses."""
    debugger.write32(DISK + 0x20, 0x9000_0000)
    debugger.write32(DISK + 0x24, 0)
    debugger.write32(CARD + 0x14, 0x9000_3000)


def refused(c, image, run, what, message, change=None, **pc_options):
    pc = Pc(image, run, **{"extra": option(run) if change else (), **pc_options})
    orders(pc, 1)
    pc.start()
    try:
        if change:
            at_kernel_start(pc, change)
        # "kernel ready" would mean: it has not stopped. Wait for whichever comes.
        pc.wait_for(r"^kernel ready|THE PC STOPS|does not start without", 90)
        c.check(f"{what}: the PC stops and says why", message in pc.text().split("\n") and "kernel ready" not in pc.text(), pc.text()[-300:])
        before, here = pc.cpu_seconds(), pc.here()
        pc.key("g")
        time.sleep(1.5)
        c.check(f"{what}: nothing runs afterwards", pc.here() == here and "MEM " not in pc.text() and pc.cpu_seconds() - before < 0.5, pc.text()[-300:])
        if message != NO_IOMMU:  # there the kernel never ran, and the devices are as the firmware left them
            on = [device for device in range(32) if pc.settings(device) != 0xFFFF_FFFF and pc.settings(device, 4) >> 2 & 1]
            c.check(f"{what}: no device can reach memory", not on, f"devices {on}")
    finally:
        pc.stop()


def test(c, options):
    image = build("devices", PLACES, options.bad, options.target_dir)
    no_card, no_disk = (f"THE PC STOPS: this PC has no {name}, or more than one (1AF4:{kind})" for name, kind in (("network card", 1041), ("disk", 1042)))
    cases = [
        ("a card that goes around the IOMMU", "THE PC STOPS: the network card ignores the IOMMU.", {"around": ("card",)}),
        ("a disk that goes around the IOMMU", "THE PC STOPS: the disk ignores the IOMMU.", {"around": ("disk",)}),
        ("no IOMMU", NO_IOMMU, {"iommu": False}),
        ("no network card", no_card, {"card": False}),
        ("two network cards", no_card, {"extra": SECOND_CARD}),
        ("two disks", no_disk, {"extra": SECOND_DISK}),
        # Memory bar 4 is 16 KB long and its address can be any multiple of that.
        ("registers over free memory", ELSEWHERE, {"change": registers_at(0x3000_0000)}),
        ("registers over the kernel", ELSEWHERE, {"change": registers_at(0x3E4E_4000)}),
        ("registers over the IOMMU", ELSEWHERE, {"change": registers_at(0xFED9_0000)}),
        ("registers over the screen", ELSEWHERE, {"change": registers_at(0x8000_4000)}),
        ("registers over the registers of the disk", ELSEWHERE, {"change": registers_over_disk}),
        ("a table over the bells of the disk", ELSEWHERE, {"change": table_over_disk}),
        ("registers without an address", "THE PC STOPS: the network card cannot be used: it does not show its registers", {"change": registers_at(0)}),
    ]
    for number, (what, message, pc_options) in enumerate(cases):
        refused(c, image, options.runs / str(number), what, message, **pc_options)


if __name__ == "__main__":
    run_test("kernel_refuses", test)
