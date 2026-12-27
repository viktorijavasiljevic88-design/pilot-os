#!/bin/sh
# Runs only the test bank, for Claude Code. It listens on this PC only.
cd "$(dirname "$0")" || exit 1
command -v python3 >/dev/null 2>&1 || { echo "Python 3 mungon."; exit 1; }
exec python3 banka.py
