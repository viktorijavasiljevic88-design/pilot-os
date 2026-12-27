#!/bin/sh
# Starts the same PC as nis-linux-mac.sh, but the processor of this computer runs its programs itself (KVM).
cd "$(dirname "$0")" || exit 1
if ! [ -w /dev/kvm ]; then
  echo "Linux nuk ia jep procesorin Pilot OS (/dev/kvm). Provo: sudo usermod -aG kvm \$USER, pastaj dil dhe hyr prape."
  echo "Ose perdor: sh nis-linux-mac.sh (punon kudo, por me ngadale)"
  exit 1
fi
exec sh nis-linux-mac.sh -machine accel=kvm,kernel-irqchip=on -cpu host,-pcid,-x2apic "$@"
