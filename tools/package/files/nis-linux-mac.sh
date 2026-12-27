#!/bin/sh
# Starts Pilot OS in QEMU. The agent port is 127.0.0.1:4555. Close the window to end it.
cd "$(dirname "$0")" || exit 1
if ! command -v qemu-system-x86_64 >/dev/null 2>&1; then
  echo "QEMU mungon. Linux (Ubuntu, Debian): sudo apt install qemu-system-x86 qemu-system-gui   Mac: brew install qemu"
  exit 1
fi
exec qemu-system-x86_64 -name "Pilot OS" \
  -machine q35,accel=tcg,kernel-irqchip=off -cpu max,-pcid,-x2apic -smp 1 -m 2048 \
  -drive if=pflash,format=raw,readonly=on,file=firmware.fd \
  -drive if=pflash,format=raw,file=vars.fd \
  -device intel-iommu,intremap=off \
  -drive id=d0,if=none,format=qcow2,file=disk.qcow2,cache=writeback \
  -device virtio-blk-pci,drive=d0,disable-legacy=on,iommu_platform=on,bootindex=0 \
  -netdev user,id=n0,restrict=on \
  -device virtio-net-pci,netdev=n0,disable-legacy=on,iommu_platform=on,romfile= \
  -vga std -serial file:ditari.txt -serial null -serial tcp:127.0.0.1:4555,server=on,wait=off -no-reboot "$@"
