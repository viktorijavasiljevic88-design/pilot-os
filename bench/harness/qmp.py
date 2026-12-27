"""QEMU's control socket (QMP), over a unix socket, or over TCP where there are none (Windows).

One question at a time, each with a time limit. QEMU also sends news of its
own ("events"); they are kept in `events` and never mistaken for an answer.
"""

import json
import socket
import time


class QmpError(Exception):
    """QEMU refused a command, did not answer in time, or closed the socket."""


class Qmp:
    def __init__(self, path, limit=10.0):
        """Connects to the socket at `path`, or to `path` = (host, port). QEMU makes it a moment after it starts."""
        kind, self.path = (socket.AF_INET, path) if isinstance(path, tuple) else (socket.AF_UNIX, str(path))
        self.events = []
        self._buffer = b""
        self._next_id = 0
        self._socket = None
        end = time.monotonic() + limit
        while True:
            one = socket.socket(kind, socket.SOCK_STREAM)
            try:
                one.connect(self.path)
                self._socket = one
                break
            except OSError as problem:
                one.close()
                if time.monotonic() >= end:
                    raise QmpError(f"no connection to {self.path} within {limit:g} s: {problem}") from None
                time.sleep(0.02)
        hello = self._read(end)
        if "QMP" not in hello:
            raise QmpError(f"{self.path} did not greet like QEMU: {hello}")
        self.version = hello["QMP"].get("version", {}).get("qemu", {})
        self.command("qmp_capabilities", limit=max(0.5, end - time.monotonic()))

    def close(self):
        if self._socket is not None:
            try:
                self._socket.close()
            except OSError:
                pass
            self._socket = None

    def _read(self, end):
        """The next message from QEMU, as a dictionary."""
        while b"\n" not in self._buffer:
            left = end - time.monotonic()
            if left <= 0:
                raise QmpError("QEMU did not answer in time")
            self._socket.settimeout(left)
            try:
                piece = self._socket.recv(65536)
            except socket.timeout:
                raise QmpError("QEMU did not answer in time") from None
            except OSError as problem:
                raise QmpError(f"the control socket broke: {problem}") from None
            if not piece:
                raise QmpError("QEMU closed the control socket (it has probably ended)")
            self._buffer += piece
        line, self._buffer = self._buffer.split(b"\n", 1)
        return json.loads(line)

    def command(self, name, arguments=None, limit=10.0):
        """Runs one command and returns what QEMU answers. Raises QmpError if QEMU refuses."""
        if self._socket is None:
            raise QmpError("the control socket is closed")
        self._next_id += 1
        message = {"execute": name, "id": self._next_id}
        if arguments:
            message["arguments"] = arguments
        end = time.monotonic() + limit
        try:
            self._socket.settimeout(limit)
            self._socket.sendall(json.dumps(message).encode() + b"\n")
        except OSError as problem:
            raise QmpError(f"{name}: the control socket broke: {problem}") from None
        while True:
            try:
                answer = self._read(end)
            except QmpError as problem:
                raise QmpError(f"{name}: {problem}") from None
            if "event" in answer:
                self.events.append(answer)
            elif answer.get("id") != self._next_id:
                continue                                    # the late answer to a question that timed out
            elif "error" in answer:
                raise QmpError(f"{name}: QEMU says: {answer['error'].get('desc', answer['error'])}")
            else:
                return answer.get("return")

    # --- the commands of section 15.3 -------------------------------------

    def send_key(self, *keys, hold_ms=100):
        """Presses the keys together and lets them go after `hold_ms`. Names are QEMU's: "g", "f12", "ret"."""
        self.command("send-key", {"keys": [{"type": "qcode", "data": key} for key in keys], "hold-time": hold_ms})

    def screendump(self, path):
        """Writes a picture of the screen (PPM) to `path`. The file is complete when this returns."""
        self.command("screendump", {"filename": str(path)}, limit=20.0)

    def pmemsave(self, address, length, path):
        """Writes `length` bytes of the PC's memory, from physical `address` on, to `path`."""
        self.command("pmemsave", {"val": address, "size": length, "filename": str(path)}, limit=60.0)

    def blockstats(self, device="d0"):
        """The counters of one disk, for example `flush_operations`."""
        for one in self.command("query-blockstats"):
            if one.get("device") == device:
                return one["stats"]
        raise QmpError(f"query-blockstats: QEMU knows no disk {device}")

    def io_throttle(self, device="d0", bps_wr=0):
        """Limits the bytes per second that the PC may write to one disk. 0 = no limit."""
        self.command("block_set_io_throttle", {"device": device, "bps": 0, "bps_rd": 0, "bps_wr": bps_wr, "iops": 0, "iops_rd": 0, "iops_wr": 0})

    def throttle_now(self, device="d0"):
        """The write limit that is set for one disk, in bytes per second."""
        for one in self.command("query-block"):
            if one.get("device") == device:
                return one["inserted"]["bps_wr"]
        raise QmpError(f"query-block: QEMU knows no disk {device}")
