#!/bin/sh
# Adds Pilot OS to Claude Code for this folder, then starts Claude Code here.
cd "$(dirname "$0")" || exit 1
command -v claude >/dev/null 2>&1 || { echo "Claude Code nuk u gjet."; exit 1; }
command -v python3 >/dev/null 2>&1 || { echo "Python 3 mungon."; exit 1; }
claude mcp remove pilot-os >/dev/null 2>&1
claude mcp add pilot-os -- python3 "$PWD/ura.py" 127.0.0.1:4555 && exec claude
