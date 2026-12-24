#!/usr/bin/env python3
"""The boot program refuses a PC that Pilot OS cannot run on (section 4).

Image: the test program "hello" in the place of the screen.
Broken build: bad_nofence_ok goes on without an IOMMU; the first check fails.

    python3 kernel/devtests/boot_refuses.py
"""

import time

from pc import Pc, build, run_test

NO_IOMMU = "This PC has no usable IOMMU. Pilot OS does not start without it."


def refused(c, options, name, what, message, **pc_options):
    """Starts a PC that must be refused with `message`, and checks that nothing runs."""
    image = build("hello", ["screen=hello"], options.bad, options.target_dir)
    pc = Pc(image, options.runs / name, **pc_options).start()
    try:
        # The kernel's first line would mean: not refused. Wait for whichever comes.
        found = pc.wait_for(r"Pilot OS kernel\.|Pilot OS cannot run|Pilot OS does not start", 90)
        text = pc.text()
        c.check(f"{what}: the boot program refuses", message in text and "Pilot OS kernel." not in text, text[-300:])
        before = pc.cpu_seconds()
        time.sleep(3)
        text = pc.text()
        c.check(f"{what}: nothing runs afterwards", "Pilot OS kernel." not in text and "boot:" not in text and pc.cpu_seconds() - before < 0.5,
                f"{pc.cpu_seconds() - before:.2f} s of processor time in 3 s")
    finally:
        pc.stop()


def test(c, options):
    refused(c, options, "no-iommu", "without an IOMMU", NO_IOMMU, iommu=False)
    # The processor checks, in the order of section 4. NX, FXSAVE and SSE2
    # cannot be taken away from a 64-bit processor in QEMU, so three are left.
    for feature in ("SMEP", "SMAP", "RDRAND"):
        message = f"Pilot OS cannot run on this PC: {feature} is missing."
        refused(c, options, "no-" + feature.lower(), f"without {feature}", message, cpu=f"max,-pcid,-x2apic,-{feature.lower()}")
    # Two are missing: the first of the list is named.
    refused(c, options, "no-two", "without SMAP and RDRAND", "Pilot OS cannot run on this PC: SMAP is missing.", cpu="max,-pcid,-x2apic,-rdrand,-smap")


if __name__ == "__main__":
    run_test("boot_refuses", test)
