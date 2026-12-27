#!/usr/bin/env python3
"""The mirror: a test server with the saved answers of the npm registry (contract, 15.7).

    python3 bench/mirror.py --record      save the answers of the real registry, once
    python3 bench/mirror.py               serve them on 127.0.0.1:9445, plain HTTP
    python3 bench/mirror.py --list        say what is saved

    --listen HOST:PORT   another address
    --cert FILE --key FILE   speak TLS with this certificate and key
    --log FILE           write every byte that comes in to this file
    --folder DIR         where the answers lie (default out/mirror)

--record runs `npm install` and `npm test` for the project of appendix A once on
this Linux, in a private copy of seed/npm. Every request of that npm comes to
this server, which asks the real registry and saves the answer. So the saved
answers are exactly those that this npm asks for. Afterwards the server gives
only what it has saved: every other request gets 404, and it is counted.

What is saved of an answer: the status, the bytes of the body as they came
(packed, if they came packed), and a few headers (`KEPT`). Everything else is
left out: dates, cookies, names of machines. Every answer closes its connection.
A request with `if-none-match` that names the saved answer gets 304.

The answers are other people's programs. They lie in out/mirror, which git
ignores, and they never go into git.

As a module: `Mirror(store, address).start()`; see world/tests/npm/linux.py.
"""

import argparse
import hashlib
import importlib.util
import json
import shutil
import socketserver
import ssl
import sys
import tempfile
import threading
import urllib.error
import urllib.request
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
FOLDER = ROOT / "out" / "mirror"
REGISTRY = "https://registry.npmjs.org"
ADDRESS = ("127.0.0.1", 9445)
# The headers of an answer that are saved and given again.
KEPT = ["content-type", "content-encoding", "cache-control", "etag", "last-modified", "vary", "location"]
# The headers of a request that reach the registry: those that the door lets through for a read (contract, 10.3).
PASSED = ["accept", "accept-encoding"]
HEAD_MOST = 65_536


def say(message):
    print(f"mirror.py: {message}", flush=True)


class Store:
    """The saved answers: {"GET /path": [{"accept", "status", "headers", "body", "length"}, ...]}.

    npm asks for the same path in two forms, which differ in the header `accept`.
    """

    def __init__(self, folder=FOLDER):
        self.folder = Path(folder)
        self.answers = {}
        self.lock = threading.Lock()
        index = self.folder / "index.json"
        if index.is_file():
            self.answers = json.loads(index.read_text())

    def find(self, method, path, accept):
        forms = self.answers.get(f"{method} {path}", [])
        return next((f for f in forms if f["accept"] == accept), forms[0] if forms else None)

    def body(self, answer):
        return (self.folder / answer["body"]).read_bytes()

    def add(self, method, path, accept, status, headers, body):
        """Saves an answer. If two requests for the same thing ran at once, the first answer counts for both."""
        name = hashlib.sha256(body).hexdigest() + ".body"
        kept = {name: value for name, value in headers.items() if name in KEPT}
        answer = {"accept": accept, "status": status, "headers": kept, "body": name, "length": len(body)}
        with self.lock:
            forms = self.answers.setdefault(f"{method} {path}", [])
            before = next((f for f in forms if f["accept"] == accept), None)
            if before:
                return before
            self.folder.mkdir(parents=True, exist_ok=True)
            (self.folder / name).write_bytes(body)
            forms.append(answer)
        return answer

    def save(self):
        index = self.folder / "index.json"
        index.with_suffix(".new").write_text(json.dumps(self.answers, indent=1, sort_keys=True) + "\n")
        index.with_suffix(".new").replace(index)


class Handler(socketserver.BaseRequestHandler):
    def handle(self):
        self.request.settimeout(30)
        head = b""
        try:
            while b"\r\n\r\n" not in head and len(head) < HEAD_MOST:
                more = self.request.recv(65_536)
                if not more:
                    break
                head += more
            self.server.note(head)
            answer = self.answer(head)
            if answer:
                self.request.sendall(answer)
                if isinstance(self.request, ssl.SSLSocket):
                    # Says that this was all. Without that an answer counts as cut off (contract, 13.3).
                    self.request.unwrap()
        except (OSError, ssl.SSLError):
            pass  # the other side has gone; nobody is left to be told

    def answer(self, head):
        lines = head.split(b"\r\n\r\n")[0].decode("latin-1").split("\r\n")
        words = lines[0].split(" ")
        if len(words) != 3 or b"\r\n\r\n" not in head:
            return b"HTTP/1.1 400 Bad Request\r\ncontent-length: 0\r\nconnection: close\r\n\r\n" if head else None
        method, path = words[0], words[1]
        headers = {}
        for line in lines[1:]:
            name, _, value = line.partition(":")
            headers[name.strip().lower()] = value.strip()
        server = self.server
        server.requests += 1
        accept = headers.get("accept", "")
        saved = server.store.find(method, path, accept)
        if server.recording and (saved is None or saved["accept"] != accept):
            saved = server.record(method, path, headers)
        if saved is None:
            server.unknown.append(f"{method} {path}")
            return self.build(404, {"content-type": "application/json"}, b'{"error":"this answer was not saved"}', method)
        tag = saved["headers"].get("etag")
        if tag and headers.get("if-none-match") == tag:
            return self.build(304, saved["headers"], b"", method)
        return self.build(saved["status"], saved["headers"], server.store.body(saved), method)

    @staticmethod
    def build(status, headers, body, method):
        words = {200: "OK", 304: "Not Modified", 404: "Not Found"}.get(status, "Saved")
        lines = [f"HTTP/1.1 {status} {words}"] + [f"{name}: {value}" for name, value in headers.items()]
        if status != 304:
            lines.append(f"content-length: {len(body)}")
        lines += ["connection: close", "", ""]
        return "\r\n".join(lines).encode("latin-1") + (body if method != "HEAD" else b"")


class Mirror(socketserver.ThreadingTCPServer):
    allow_reuse_address = True
    daemon_threads = True
    request_queue_size = 128

    def __init__(self, store, address=ADDRESS, log=None, context=None):
        super().__init__(address, Handler)
        self.store = store
        self.recording = False
        self.requests = 0
        self.unknown = []
        self.log = open(log, "ab") if log else None
        self.log_lock = threading.Lock()
        if context:
            self.socket = context.wrap_socket(self.socket, server_side=True, do_handshake_on_connect=False)

    def note(self, data):
        if self.log:
            with self.log_lock:
                self.log.write(data)
                self.log.flush()

    def record(self, method, path, headers):
        """Asks the real registry and saves what it answers."""
        if method != "GET":
            return None
        asked = {name: headers[name] for name in PASSED if name in headers}
        request = urllib.request.Request(REGISTRY + path, headers=dict(asked, **{"user-agent": "pilot"}))
        try:
            with urllib.request.urlopen(request, timeout=60) as answer:
                status, got, body = answer.status, answer.headers, answer.read()
        except urllib.error.HTTPError as e:
            status, got, body = e.code, e.headers, e.read()
        got = {name.lower(): value for name, value in got.items()}
        return self.store.add(method, path, headers.get("accept", ""), status, got, body)

    def start(self):
        """Serves in a thread of its own until `stop`."""
        threading.Thread(target=self.serve_forever, daemon=True).start()
        return self

    def stop(self):
        self.shutdown()
        self.server_close()
        if self.log:
            self.log.close()


def tool(name):
    """A script of seed/ as a module."""
    sys.dont_write_bytecode = True
    spec = importlib.util.spec_from_file_location("seed_" + name, ROOT / "seed" / f"{name}.py")
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def record(folder):
    fetch, npm = tool("fetch"), tool("fetch_npm")
    wrong = npm.check()
    if wrong:
        sys.exit(f"mirror.py: seed/npm is not complete ({wrong[0]}): run python3 seed/fetch_npm.py first")
    work = ROOT / "out" / "world"
    work.mkdir(parents=True, exist_ok=True)
    private = Path(tempfile.mkdtemp(prefix="record-", dir=work))
    # First into a new folder. Only a whole record takes the place of an old one.
    new = Path(tempfile.mkdtemp(prefix="mirror-", dir=work))
    server = Mirror(Store(new), ("127.0.0.1", 0))
    server.recording = True
    server.start()
    try:
        tree = fetch.private_root(str(private / "root"), npm.TREE)
        port = server.server_address[1]
        command = f"cd /root/demo && npm install --registry=http://127.0.0.1:{port}/ && npm test"
        say("npm install for the project of appendix A, with the answers of the real registry ...")
        code, output = fetch.run_in_private_root(tree, ["/bin/sh", "-c", command], seconds=300)
        if code != 0 or b"2 checks passed" not in output:
            sys.stdout.write(output.decode(errors="replace"))
            sys.exit(f"mirror.py: npm ended with {code}. Nothing was saved.")
        failed = [key for key, forms in server.store.answers.items() if any(f["status"] != 200 for f in forms)]
        if failed:
            sys.exit(f"mirror.py: the registry did not answer {failed[0]} with 200. Nothing was saved.")
        server.store.save()
        if Path(folder).exists():
            shutil.rmtree(folder)
        Path(folder).parent.mkdir(parents=True, exist_ok=True)
        new.rename(folder)
        Path(folder).chmod(0o755)
        say(f"{server.requests} requests")
    finally:
        server.stop()
        shutil.rmtree(private, ignore_errors=True)
        shutil.rmtree(new, ignore_errors=True)


def told(folder):
    store = Store(folder)
    forms = [f for answers in store.answers.values() for f in answers]
    if not forms:
        sys.exit("mirror.py: nothing is saved: run python3 bench/mirror.py --record first")
    say(f"{len(forms)} answers for {len(store.answers)} paths, {sum(f['length'] for f in forms):,} bytes, in {folder}")
    return store


def main():
    parser = argparse.ArgumentParser(description="A test server with the saved answers of the npm registry.")
    parser.add_argument("--record", action="store_true", help="save the answers of the real registry")
    parser.add_argument("--list", action="store_true", help="say what is saved")
    parser.add_argument("--listen", default="%s:%d" % ADDRESS, metavar="HOST:PORT")
    parser.add_argument("--cert", metavar="FILE", help="speak TLS with this certificate")
    parser.add_argument("--key", metavar="FILE", help="the key of the certificate")
    parser.add_argument("--log", metavar="FILE", help="write every byte that comes in to this file")
    parser.add_argument("--folder", default=str(FOLDER), help="where the answers lie")
    args = parser.parse_args()
    if args.record:
        record(args.folder)
    store = told(args.folder)
    if args.list:
        for key, forms in sorted(store.answers.items()):
            for f in forms:
                print(f"{f['status']} {f['length']:9} {key}")
    if args.record or args.list:
        return
    context = None
    if args.cert:
        context = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
        context.load_cert_chain(args.cert, args.key)
    host, _, port = args.listen.rpartition(":")
    server = Mirror(store, (host, int(port)), args.log, context)
    say(f"listening on {'https' if context else 'http'}://{host}:{server.server_address[1]}")
    try:
        server.serve_forever()
    except KeyboardInterrupt:
        pass
    say(f"{server.requests} requests, {len(server.unknown)} for answers that were not saved")


if __name__ == "__main__":
    main()
