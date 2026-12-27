#!/bin/bash
# Python: files, processes, threads, a database, servers, locks, timers.
cd /tmp; cat > t.py <<'END'
import asyncio, ctypes, fcntl, hashlib, http.client, http.server, json, mmap, multiprocessing, os, pathlib, queue, re, select, selectors
import shutil, signal, socket, socketserver, sqlite3, stat, subprocess, sys, tempfile, threading, time, zipfile, tarfile, zlib, ssl, struct, uuid, resource, glob
from concurrent.futures import ThreadPoolExecutor, ProcessPoolExecutor

def part(name): print(f'-- {name}', flush=True)

part('system'); print(sys.version.split()[0], sys.platform, os.name, os.getuid(), os.cpu_count() >= 1, sys.getfilesystemencoding())
part('files')
with tempfile.TemporaryDirectory() as folder:
    p = pathlib.Path(folder)
    (p / 'a' / 'b').mkdir(parents=True); (p / 'a' / 'x.txt').write_text('hello'); (p / 'a' / 'ln').symlink_to('x.txt'); os.link(p / 'a' / 'x.txt', p / 'a' / 'hard')
    print(sorted(str(q.relative_to(p)) for q in p.rglob('*')), (p / 'a' / 'x.txt').stat().st_nlink, os.readlink(p / 'a' / 'ln'))
    shutil.copytree(p / 'a', p / 'c', symlinks=True); shutil.make_archive(str(p / 'z'), 'zip', p / 'c'); shutil.make_archive(str(p / 't'), 'gztar', p / 'c')
    print(sorted(zipfile.ZipFile(p / 'z.zip').namelist()), sorted(tarfile.open(p / 't.tar.gz').getnames()))
    os.replace(p / 'c' / 'x.txt', p / 'c' / 'y.txt'); os.chmod(p / 'c' / 'y.txt', 0o640); os.utime(p / 'c' / 'y.txt', (1, 2)); s = os.stat(p / 'c' / 'y.txt'); print(oct(s.st_mode), s.st_mtime)
    fd = os.open(p / 'm', os.O_RDWR | os.O_CREAT); os.ftruncate(fd, 8192); m = mmap.mmap(fd, 8192); m[5000:5003] = b'abc'; m.flush(); print(os.pread(fd, 3, 5000)); m.close(); os.close(fd)
    dfd = os.open(p, os.O_RDONLY); os.mkdir('byfd', dir_fd=dfd); print(os.path.isdir(p / 'byfd'), os.stat('byfd', dir_fd=dfd).st_nlink); os.rmdir('byfd', dir_fd=dfd); os.close(dfd)
    print([e.name for e in sorted(os.scandir(p), key=lambda e: e.name)], shutil.disk_usage(p).total > 0)
print(os.path.exists(folder))
part('processes')
print(subprocess.run(['sh', '-c', 'echo out; echo err >&2; exit 3'], capture_output=True, text=True))
q = subprocess.Popen(['cat'], stdin=subprocess.PIPE, stdout=subprocess.PIPE); print(q.communicate(b'x' * 200000)[0].count(b'x'), q.returncode)
try: subprocess.run(['sleep', '5'], timeout=0.2)
except subprocess.TimeoutExpired as e: print(type(e).__name__)
q = subprocess.Popen(['sleep', '50'], start_new_session=True); print(os.getsid(q.pid) == q.pid, os.getpgid(q.pid) == q.pid); os.killpg(q.pid, signal.SIGTERM); print(q.wait())
print(subprocess.check_output('echo $((6*7))', shell=True), os.popen('echo popen').read(), os.system('exit 7') >> 8)
r, w = os.pipe(); pid = os.fork()
if pid == 0: os.write(w, b'child'); os._exit(9)
print(os.read(r, 10), os.waitstatus_to_exitcode(os.waitpid(pid, 0)[1]))
print(subprocess.run([sys.executable, '-c', 'import sys; print(sys.stdin.read())'], input='over stdin', text=True, capture_output=True, cwd='/', env={'A': 'b'}).stdout)
part('threads')
lock, total = threading.Lock(), 0
def add():
    global total
    for _ in range(1000):
        with lock: total += 1
ts = [threading.Thread(target=add) for _ in range(8)]; [t.start() for t in ts]; [t.join() for t in ts]; print(total)
with ThreadPoolExecutor(4) as pool: print(list(pool.map(lambda x: x * x, range(6))))
qu = queue.Queue(); threading.Timer(0.05, lambda: qu.put('late')).start(); print(qu.get(timeout=5))
ev = threading.Event(); print(ev.wait(0.05))
part('more processors')
def square(x): return x * x
if __name__ == '__main__':
    with multiprocessing.get_context('fork').Pool(3) as pool: print(pool.map(square, range(5)))
    with ProcessPoolExecutor(2) as pool: print(list(pool.map(square, range(4))))
    a, b = multiprocessing.Pipe(); a.send({'k': [1, 2]}); print(b.recv())
    v = multiprocessing.Value('i', 5); print(v.value)
part('database')
db = sqlite3.connect('/tmp/t.db'); db.execute('pragma journal_mode=wal'); db.execute('create table t (a int, b text)'); db.executemany('insert into t values (?, ?)', [(i, str(i)) for i in range(500)]); db.commit()
other = sqlite3.connect('/tmp/t.db'); print(other.execute('select count(*), sum(a) from t').fetchone(), sqlite3.sqlite_version); db.close(); other.close(); [os.remove(f) for f in glob.glob('/tmp/t.db*')]
part('servers')
class H(http.server.BaseHTTPRequestHandler):
    def do_POST(self):
        d = json.loads(self.rfile.read(int(self.headers['content-length']))); out = json.dumps({'sum': sum(d)}).encode()
        self.send_response(200); self.send_header('content-length', str(len(out))); self.end_headers(); self.wfile.write(out)
    def log_message(self, *a): pass
srv = http.server.ThreadingHTTPServer(('127.0.0.1', 0), H); threading.Thread(target=srv.serve_forever, daemon=True).start()
for n in range(3):
    c = http.client.HTTPConnection('localhost', srv.server_port); c.request('POST', '/', json.dumps(list(range(n + 3)))); print(c.getresponse().read()); c.close()
srv.shutdown(); srv.server_close()
async def echo(r, w): w.write((await r.readline()).upper()); await w.drain(); w.close()
async def main():
    s = await asyncio.start_server(echo, '127.0.0.1', 0); port = s.sockets[0].getsockname()[1]
    async def ask(i):
        r, w = await asyncio.open_connection('127.0.0.1', port); w.write(f'word {i}\n'.encode()); a = await r.readline(); w.close(); return a
    print(await asyncio.gather(*(ask(i) for i in range(5))))
    p = await asyncio.create_subprocess_exec('sh', '-c', 'read x; echo got $x', stdin=-1, stdout=-1); print(await p.communicate(b'line\n'))
    try: await asyncio.wait_for(asyncio.sleep(5), 0.05)
    except asyncio.TimeoutError: print('limit')
asyncio.run(main())
a, b = socket.socketpair(); a.sendall(b'pair'); print(b.recv(10), select.select([b], [b], [], 0)[0] == []); a.close(); print(b.recv(1)); b.close()
try: socket.create_connection(('127.0.0.1', 1), 1)
except OSError as e: print(type(e).__name__)
# The server that everyone starts by hand. It asks the C library which of its own addresses comes first.
os.mkdir('/tmp/www'); pathlib.Path('/tmp/www/page.txt').write_text('a page\n')
q = subprocess.Popen([sys.executable, '-u', '-m', 'http.server', '0', '-d', '/tmp/www'], stdout=subprocess.PIPE, stderr=subprocess.DEVNULL)
line = q.stdout.readline().decode(); port = re.search(r'port (\d+)', line)[1]; print(line.replace(port, 'PORT').strip())
c = http.client.HTTPConnection('localhost', int(port)); c.request('GET', '/page.txt'); print(c.getresponse().read()); c.close(); q.terminate(); print(q.wait()); q.stdout.close(); shutil.rmtree('/tmp/www')
class U(socketserver.BaseRequestHandler):
    def handle(self): self.request[1].sendto(self.request[0].upper(), self.client_address)
srv = socketserver.UDPServer(('localhost', 0), U); threading.Thread(target=srv.serve_forever, daemon=True).start()
s = socket.socket(socket.AF_INET, socket.SOCK_DGRAM); s.settimeout(5); s.sendto(b'datagram', srv.server_address); print(s.recvfrom(100)[0]); s.close(); srv.shutdown(); srv.server_close()
part('locks and clocks')
with open('/tmp/l', 'w') as f, open('/tmp/l', 'w') as g:
    fcntl.flock(f, fcntl.LOCK_EX)
    try: fcntl.flock(g, fcntl.LOCK_EX | fcntl.LOCK_NB)
    except BlockingIOError as e: print(e)
    fcntl.lockf(f, fcntl.LOCK_EX, 10)
os.remove('/tmp/l'); hits = []
signal.signal(signal.SIGALRM, lambda s, f: hits.append(s)); signal.setitimer(signal.ITIMER_REAL, 0.03, 0.03)
while len(hits) < 3: signal.pause()
signal.setitimer(signal.ITIMER_REAL, 0); print(len(hits) >= 3); t = time.monotonic(); time.sleep(0.05); print(time.monotonic() - t >= 0.05)
part('libraries'); print(hashlib.sha256(b'x').hexdigest()[:16], zlib.crc32(b'abc'), len(os.urandom(16)), uuid.uuid5(uuid.NAMESPACE_DNS, 'example.com'), ssl.OPENSSL_VERSION.split()[0], struct.pack('<I', 7), ctypes.CDLL(None).abs(-5), resource.getrlimit(resource.RLIMIT_CORE)[0] >= -1)
END
python3 t.py; echo "python gives $?"
mkdir -p mod; echo 'def f(): return "from a module"' > mod/__init__.py; python3 -c 'import mod; print(mod.f())'; echo | python3 -m json.tool 2>&1 | tail -1; echo '{"b": 1, "a": [1,2]}' | python3 -m json.tool --sort-keys --compact
python3 -c 'raise ValueError("x")'; echo "an error gives $?"; { python3 -c 'import os; os.abort()'; } 2>/dev/null; echo "abort gives $?"; echo 'print("from stdin")' | python3 -
python3 -m unittest -h | head -1; python3 -m venv --without-pip v && v/bin/python -c 'import sys; print(sys.prefix)'; ls v/bin | sort | head -4
rm -rf t.py mod v __pycache__
