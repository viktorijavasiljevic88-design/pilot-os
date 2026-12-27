#!/bin/sh
# Runs the second demonstration, with the test bank. Pilot OS must be on (nis-linux-mac.sh).
cd "$(dirname "$0")" || exit 1
command -v python3 >/dev/null 2>&1 || { echo "Python 3 mungon."; exit 1; }
exec python3 demo-pagesa.py
