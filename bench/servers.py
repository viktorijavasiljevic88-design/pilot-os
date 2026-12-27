#!/usr/bin/env python3
"""The test servers bank and evil (contract, section 15.7). The third one is bench/mirror.py.

    python3 bench/servers.py --log FOLDER

        bank    127.0.0.1:9443    the bank, and notes.test
        evil    127.0.0.1:9444    repeats what it gets; news.test, web.test and fake.test

    --any       take any free ports, and say which: `bank 40123`
    --tls12     speak only TLS 1.2, which nobody here may accept

The PC in QEMU sees these addresses as 10.0.2.2. Each server speaks TLS 1.3 with
a key of its own (bench/keys.py) and a certificate that it makes itself. Every
byte that comes in goes into a file of its connection at once: FOLDER/bank-1,
FOLDER/bank-2, ... A connection that has brought nothing has no file.

What a server does with a request stands in the request, behind the "?" of its path:

    wait=3        waits 3 seconds, then answers
    never         takes the request and never answers
    empty         closes the connection cleanly, but does not answer
    cut=40        cuts the connection after 40 bytes of the answer
    split=40      sends the answer in two parts, cut at byte 40
    pieces=1      sends the answer in pieces of 1 byte
    chunks=7      does not say how long the answer is, but sends its body in chunks of 7 bytes
    rude          gives the whole answer and closes without the goodbye of TLS
    stays         gives the whole answer and does not close at all
    bytes=N       an answer with a body of N bytes (`pattern`)
    endless       an answer that never ends
    broken        an answer that is no HTTP
    controls      an answer with control characters for a screen
    say=TEXT      an answer with this text
    as=FORM       evil only: the request in one of FORMS; without it, in all of them

A test that runs in the same Python can also say what the next request gets,
whatever its path is: `servers.bank.next.append("never")`.

As a module: `with Servers(folder) as servers: ...`; see `Server` for what it knows.
"""

import argparse
import base64
import gzip
import html
import json
import socketserver
import ssl
import subprocess
import sys
import tempfile
import threading
import time
import urllib.parse
from pathlib import Path

import keys

PORTS = {"bank": 9443, "evil": 9444}
HEAD_MOST = 65_536


def pattern(n):
    """n bytes in which every place looks different."""
    line = b"".join(b"%08d." % (i * 9) for i in range(n // 9 + 1))
    return line[:n]


def percent(data):
    return "".join(f"%{b:02x}" for b in data).encode()


FORMS = {
    "typed": lambda data: data,
    "hex": lambda data: data.hex().encode(),
    "HEX": lambda data: data.hex().upper().encode(),
    # Three offsets: the key begins at another place of the groups of three bytes.
    "base64": lambda data: b"\n".join(base64.b64encode(b"-" * n + data) for n in range(3)),
    "base64url": lambda data: b"\n".join(base64.urlsafe_b64encode(b"-" * n + data) for n in range(3)),
    "quoted": lambda data: urllib.parse.quote(data, safe="").encode(),
    "percent": percent,
    "PERCENT": lambda data: percent(data).upper(),
    "json": lambda data: json.dumps(data.decode("latin-1")).encode(),
    "php": lambda data: json.dumps(data.decode("latin-1")).replace("/", "\\/").encode(),
    "unicode": lambda data: "".join(f"\\u{b:04x}" for b in data).encode(),
    "html": lambda data: html.escape(data.decode("latin-1")).encode(),
    "decimal": lambda data: "".join(f"&#{b};" for b in data).encode(),
    "xhtml": lambda data: "".join(f"&#x{b:X};" for b in data).encode(),
}


class Request:
    """One request: its bytes, and what they say."""

    def __init__(self, data):
        self.bytes = data
        self.head, self.end, rest = data.partition(b"\r\n\r\n")
        lines = self.head.decode("latin-1").split("\r\n")
        self.line = lines[0]
        self.method, self.path = (self.line.split(" ") + ["", ""])[:2]
        self.headers = [line.partition(":")[::2] for line in lines[1:]]
        self.headers = [(name, value.strip()) for name, value in self.headers]
        length = self.header("content-length") or "0"
        self.length = int(length) if length.isdigit() else 0
        self.body = rest

    def header(self, wanted):
        return next((value for name, value in self.headers if name.lower() == wanted), None)

    def is_whole(self):
        return bool(self.end) and len(self.body) >= self.length


class Handler(socketserver.BaseRequestHandler):
    def handle(self):
        server, line = self.server, self.request
        line.settimeout(server.patience)
        data, file = b"", None
        try:
            line.do_handshake()
            while not (request := Request(data)).is_whole():
                more = line.recv(65_536)
                if not more:
                    return
                file = file or server.new_file()
                file.write(more)
                file.flush()
                data += more
                server.last_byte = time.monotonic()
            number = server.has_got(request)
            if self.answer(request, number):
                # Says that this was all, and waits until the other side closes.
                line.unwrap()
        except (OSError, ssl.SSLError):
            pass  # the other side has gone; nobody is left to be told
        finally:
            if file:
                file.close()

    def answer(self, request, number):
        """Gives False if the connection shall be cut."""
        server, line = self.server, self.request
        asked = request.path.partition("?")[2]
        if server.next:
            asked = server.next.pop(0)
        orders = dict(urllib.parse.parse_qsl(asked, keep_blank_values=True))
        if "never" in orders:
            server.stopped.wait()
            return False
        if server.stopped.wait(float(orders.get("wait", 0))):
            return False
        if "empty" in orders:
            return True
        if "endless" in orders:
            line.sendall(b"HTTP/1.1 200 OK\r\nconnection: close\r\n\r\n")
            while not server.stopped.is_set():
                line.sendall(b"and so on, " * 1000)
        answer = self.build(request, orders, number)
        if "broken" in orders:
            answer = b"\x00HTTP? no\r\r\n\n" + answer
        if "cut" in orders:
            line.sendall(answer[:int(orders["cut"])])
            return False
        first, size = int(orders.get("split", 0)), int(orders.get("pieces", 0)) or len(answer)
        for part in (answer[:first], *(answer[at:at + size] for at in range(first, len(answer), size))):
            if part:
                line.sendall(part)
        if "stays" in orders:
            server.stopped.wait()
        return "rude" not in orders

    def build(self, request, orders, number):
        kind, status = "application/json", "200 OK"
        if "bytes" in orders:
            kind, body = "text/plain", pattern(int(orders["bytes"]))
        elif "controls" in orders:
            kind, body = "text/plain", b"\x1b[2J\x1b[31mred\x07\x00\x9b" + bytes(range(256))
        elif "say" in orders:
            kind, body = "text/plain", orders["say"].encode()
        elif self.server.name == "evil":
            kind, body = "text/plain", b"\n".join(FORMS[form](request.bytes) for form in orders.get("as", ",".join(FORMS)).split(","))
        elif request.path == "/pay":
            status, body = "201 Created", b'{"paid":%s,"number":%d}\n' % (request.body, number)
        else:
            body = json.dumps({"got": request.line, "number": number}).encode() + b"\n"
        more = []
        # An honest server packs its answer or gives a part of it if it is asked to.
        if "gzip" in (request.header("accept-encoding") or ""):
            more, body = ["content-encoding: gzip"], gzip.compress(body)
        wanted = (request.header("range") or "").removeprefix("bytes=").split("-")
        if len(wanted) == 2 and wanted[0].isdigit():
            whole, first = len(body), int(wanted[0])
            last = min(int(wanted[1] or whole), whole - 1)
            status, body = "206 Partial Content", body[first:last + 1]
            more.append(f"content-range: bytes {first}-{last}/{whole}")
        length = f"content-length: {len(body)}"
        if size := int(orders.get("chunks", 0)):
            length, pieces = "transfer-encoding: chunked", [body[at:at + size] for at in range(0, len(body), size)] + [b""]
            body = b"".join(b"%x\r\n%s\r\n" % (len(piece), piece) for piece in pieces)
        head = [f"HTTP/1.1 {status}", f"content-type: {kind}", length, *more, "connection: close", "", ""]
        return "\r\n".join(head).encode() + (b"" if request.method == "HEAD" else body)


class Server(socketserver.ThreadingTCPServer):
    """One server, in threads of its own.

    requests    all whole requests so far (`Request`)
    next        what the coming requests get, the first one first
    last_byte   when the last byte of a request came (time.monotonic), or None
    """

    allow_reuse_address = True
    daemon_threads = True
    request_queue_size = 128
    patience = 300

    def __init__(self, name, port, folder, context):
        super().__init__(("127.0.0.1", port), Handler)
        self.name, self.folder = name, Path(folder)
        self.port = self.server_address[1]
        self.requests, self.next, self.last_byte = [], [], None
        self.stopped = threading.Event()
        self.lock, self.files = threading.Lock(), 0
        self.socket = context.wrap_socket(self.socket, server_side=True, do_handshake_on_connect=False)

    def new_file(self):
        with self.lock:
            self.files += 1
            return open(self.folder / f"{self.name}-{self.files}", "wb")

    def has_got(self, request):
        with self.lock:
            self.requests.append(request)
            return len(self.requests)

    def handle_error(self, request, address):
        """Without this, a client that goes away early fills the screen."""

    def start(self):
        threading.Thread(target=self.serve_forever, kwargs={"poll_interval": 0.05}, daemon=True).start()
        return self

    def stop(self):
        self.stopped.set()
        self.shutdown()
        self.server_close()


def context_of(name, tls12=False):
    """TLS with the key of this server and a certificate that it has made itself."""
    keys.make()
    private = keys.KEYS / f"{name}.key"
    with tempfile.TemporaryDirectory() as folder:
        certificate = Path(folder) / "certificate"
        command = ["openssl", "req", "-x509", "-new", "-key", private, "-subj", f"/CN={name}.test", "-days", "3650", "-out", certificate]
        subprocess.run(command, check=True, capture_output=True)
        context = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
        context.load_cert_chain(certificate, private)
    context.minimum_version = ssl.TLSVersion.TLSv1_2 if tls12 else ssl.TLSVersion.TLSv1_3
    context.maximum_version = ssl.TLSVersion.TLSv1_2 if tls12 else ssl.TLSVersion.TLSv1_3
    return context


class Servers:
    def __init__(self, folder, ports=PORTS, tls12=False):
        Path(folder).mkdir(parents=True, exist_ok=True)
        self.all = [Server(name, port, folder, context_of(name, tls12)) for name, port in ports.items()]
        self.bank, self.evil = self.all

    def __enter__(self):
        for server in self.all:
            server.start()
        return self

    def __exit__(self, *_):
        for server in self.all:
            server.stop()


def main():
    parser = argparse.ArgumentParser(description="The test servers bank and evil.")
    parser.add_argument("--log", required=True, metavar="FOLDER", help="where the requests go")
    parser.add_argument("--any", action="store_true", help="take any free ports")
    parser.add_argument("--tls12", action="store_true", help="speak only TLS 1.2")
    args = parser.parse_args()
    ports = dict.fromkeys(PORTS, 0) if args.any else PORTS
    with Servers(args.log, ports, args.tls12) as servers:
        for server in servers.all:
            print(server.name, server.port, flush=True)
        # Until the program that has started this one ends or closes its side.
        sys.stdin.read()


if __name__ == "__main__":
    main()
