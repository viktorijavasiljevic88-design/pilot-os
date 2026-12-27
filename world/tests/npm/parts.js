// What Node does with the system below it, in one program. It runs on real
// Linux and in a world, and must print the same on both (world/test.py N20).
// So it prints no times, no process numbers and no other thing that may differ.
'use strict';
const assert = require('assert');
const cp = require('child_process');
const crypto = require('crypto');
const fs = require('fs');
const http = require('http');
const net = require('net');
const os = require('os');
const path = require('path');
const zlib = require('zlib');
const { pipeline } = require('stream/promises');
const { Worker, MessageChannel, isMainThread, parentPort, workerData } = require('worker_threads');
const { setTimeout: sleep } = require('timers/promises');

const sum = (data) => crypto.createHash('sha256').update(data).digest('hex').slice(0, 16);
const say = (...words) => console.log(...words);

if (!isMainThread) return worker(workerData);
if (process.argv[2] === 'child') return child();

const parts = { timers, files, streams, children, threads, servers, signals, memory, modules };

(async () => {
  const wanted = process.argv.slice(2);
  for (const [name, run] of Object.entries(parts)) {
    if (wanted.length > 0 && !wanted.includes(name)) continue;
    say(`== ${name}`);
    await run();
  }
  say('all parts done');
})().catch((error) => { say('FAILED', error); process.exitCode = 1; });

async function timers() {
  const order = [];
  await new Promise((done) => {
    setTimeout(() => { order.push('timeout 30'); done(); }, 30);
    setTimeout(() => order.push('timeout 1'), 1);
    setImmediate(() => order.push('immediate'));
    process.nextTick(() => order.push('tick'));
    Promise.resolve().then(() => order.push('promise'));
    order.push('now');
  });
  say(order.filter((o) => o !== 'immediate' && o !== 'timeout 1').join(', '), '|', order.length);
  const start = process.hrtime.bigint();
  await sleep(200);
  const took = Number(process.hrtime.bigint() - start) / 1e6;
  say('a sleep of 200 ms takes that long:', took >= 199 && took < 2000);
  let count = 0;
  await new Promise((done) => { const i = setInterval(() => { if (++count === 5) { clearInterval(i); done(); } }, 5); });
  const cancelled = setTimeout(() => say('NEVER'), 10);
  clearTimeout(cancelled);
  const all = await Promise.all([1, 2, 3].map(async (n) => { await sleep(10 * (4 - n)); return n * n; }));
  const race = await Promise.race([sleep(500, 'slow'), sleep(5, 'fast')]);
  say(count, all, race, await Promise.allSettled([Promise.reject(new Error('no')), 1]).then((r) => r.map((x) => x.status)));
}

async function files() {
  const top = fs.mkdtempSync('/tmp/node-');
  say(top.length, fs.statSync(top).mode.toString(8));
  const at = (...names) => path.join(top, ...names);
  fs.mkdirSync(at('a/b/c'), { recursive: true });
  fs.writeFileSync(at('a/one'), 'one\n');
  fs.appendFileSync(at('a/one'), 'two\n');
  fs.writeFileSync(at('a/run'), '#!/bin/sh\n', { mode: 0o755 });
  await fs.promises.writeFile(at('a/b/three'), Buffer.alloc(300000, 'xyz'));
  fs.symlinkSync('../one', at('a/b/link'));
  fs.linkSync(at('a/one'), at('a/b/c/same'));
  fs.renameSync(at('a/run'), at('a/b/run'));
  fs.copyFileSync(at('a/b/three'), at('a/copy'));
  fs.chmodSync(at('a/copy'), 0o600);
  fs.utimesSync(at('a/one'), new Date(1e12), new Date(1.1e12));
  say(fs.statSync(at('a/one')).atimeMs); // now: Linux moves it when the file is read, a world does not
  fs.truncateSync(at('a/b/three'), 100001);
  const list = [];
  (function walk(folder) {
    for (const e of fs.readdirSync(folder, { withFileTypes: true }).sort((x, y) => (x.name < y.name ? -1 : 1))) {
      const full = path.join(folder, e.name);
      const s = fs.lstatSync(full);
      const kind = e.isDirectory() ? 'folder' : e.isSymbolicLink() ? `link to ${fs.readlinkSync(full)}` : `file ${s.size} ${sum(fs.readFileSync(full))}`;
      list.push(`${path.relative(top, full)} ${s.mode.toString(8)} ${e.isDirectory() ? '-' : s.nlink} ${kind}`);
      if (e.isDirectory()) walk(full);
    }
  })(top);
  say(list.join('\n'));
  const s = fs.statSync(at('a/one'));
  say(s.mtimeMs, fs.realpathSync(at('a/b/link')) === at('a/one'), fs.existsSync(at('nothing')));
  for (const [what, call] of Object.entries({
    'open what is not there': () => fs.readFileSync(at('nothing')),
    'read a folder': () => fs.readFileSync(top),
    'remove a full folder': () => fs.rmdirSync(at('a')),
    'make it twice': () => fs.mkdirSync(at('a')),
    'open for a new file': () => fs.openSync(at('a/one'), 'wx'),
    'through a file': () => fs.statSync(at('a/one/more')),
  })) {
    try { call(); say(what, 'worked?'); } catch (e) { say(what, e.code, e.errno, e.syscall); }
  }
  const handle = await fs.promises.open(at('random'), 'w+');
  await handle.write(Buffer.from('0123456789'), 0, 10, 0);
  await handle.write('AB', 4);
  const { bytesRead, buffer } = await handle.read(Buffer.alloc(20), 0, 20, 2);
  say(bytesRead, buffer.toString('latin1', 0, bytesRead), (await handle.stat()).size);
  await handle.sync();
  await handle.writev([Buffer.from('x'), Buffer.from('yz')], 10);
  await handle.close();
  say(fs.readFileSync(at('random'), 'latin1'));
  const many = await Promise.all(Array.from({ length: 200 }, async (_, i) => {
    await fs.promises.writeFile(at(`many-${i}`), String(i).repeat(i));
    return (await fs.promises.readFile(at(`many-${i}`))).length;
  }));
  say(many.reduce((a, b) => a + b));
  let seen = 0;
  for await (const e of await fs.promises.opendir(top)) seen += e.name.length;
  say(seen);
  await fs.promises.cp(at('a'), at('all'), { recursive: true });
  say(fs.readdirSync(at('all'), { recursive: true }).sort().join(' '));
  await fs.promises.rm(top, { recursive: true });
  say(fs.existsSync(top));
}

async function streams() {
  const top = fs.mkdtempSync('/tmp/node-');
  const big = Buffer.alloc(5 << 20);
  for (let i = 0, x = 1; i < big.length; i += 4) { x = (Math.imul(x, 1103515245) + 12345) >>> 0; big.writeUInt32LE(i % 64 < 40 ? 7 : x, i); }
  fs.writeFileSync(top + '/big', big);
  await pipeline(fs.createReadStream(top + '/big'), zlib.createGzip(), fs.createWriteStream(top + '/big.gz'));
  await pipeline(fs.createReadStream(top + '/big.gz'), zlib.createGunzip(), fs.createWriteStream(top + '/again'));
  say(sum(fs.readFileSync(top + '/big.gz')), sum(fs.readFileSync(top + '/again')) === sum(big));
  say(sum(zlib.brotliCompressSync(big.subarray(0, 200000))), sum(zlib.deflateSync(big)));
  const keys = await Promise.all(['a', 'b', 'c', 'd', 'e', 'f'].map((p) => new Promise((ok, no) => crypto.pbkdf2(p, 'salt', 20000, 16, 'sha256', (e, k) => (e ? no(e) : ok(k.toString('hex')))))));
  say(keys.join(' '));
  say(crypto.randomBytes(16).length, new Set(Array.from({ length: 100 }, () => crypto.randomUUID())).size);
  fs.rmSync(top, { recursive: true });
}

async function children() {
  say(cp.execSync('echo from the shell; exit 0').toString().trim());
  try { cp.execSync('echo bad >&2; exit 3', { stdio: 'pipe' }); } catch (e) { say('exit', e.status, e.stderr.toString().trim()); }
  const r = cp.spawnSync('sort', ['-r'], { input: 'a\nc\nb\n' });
  say(r.status, JSON.stringify(r.stdout.toString()));
  say(cp.spawnSync('no-such-program').error.code);
  say(cp.spawnSync('sh', ['-c', 'kill -TERM $$']).signal);
  // A pipe in both directions, with more bytes than a pipe holds.
  const cat = cp.spawn('cat');
  const chunks = [];
  cat.stdout.on('data', (d) => chunks.push(d));
  const text = Buffer.alloc(1 << 20, 'pipe ');
  cat.stdin.end(text);
  const code = await new Promise((done) => cat.on('close', done));
  say(code, sum(Buffer.concat(chunks)) === sum(text));
  // Many at once.
  const many = await Promise.all(Array.from({ length: 12 }, (_, i) => new Promise((done) => cp.exec(`echo ${i}; exit ${i % 3}`, (e, out) => done(`${out.trim()}:${e ? e.code : 0}`)))));
  say(many.join(' '));
  // A Node program as a child, with a channel for messages.
  const kid = cp.fork(__filename, ['child'], { stdio: ['ignore', 'pipe', 'pipe', 'ipc'], env: { ...process.env, WORD: 'secret' } });
  let out = '';
  kid.stdout.on('data', (d) => { out += d; });
  const answers = [];
  kid.on('message', (m) => { answers.push(m); if (m.kind === 'echo' && m.n < 3) kid.send({ n: m.n + 1, pad: 'p'.repeat(m.n * 50000) }); else if (m.kind === 'echo') kid.send('stop'); });
  kid.send({ n: 1, pad: '' });
  const end = await new Promise((done) => kid.on('close', (c, s) => done([c, s])));
  say(end, answers, JSON.stringify(out));
  // Time limits and signals.
  const slow = cp.spawn('sleep', ['30']);
  setTimeout(() => slow.kill('SIGINT'), 50);
  say(await new Promise((done) => slow.on('exit', (c, s) => done([c, s]))));
  say(cp.spawnSync('sleep', ['30'], { timeout: 100 }).error.code);
  const own = cp.spawnSync(process.execPath, ['-e', 'process.stdout.write("x".repeat(200000)); process.stderr.write("done"); process.exitCode = 4']);
  say(own.status, own.stdout.length, own.stderr.toString());
  const inherit = cp.spawnSync('sh', ['-c', 'echo straight to our own output'], { stdio: 'inherit' });
  say(inherit.status);
}

function child() {
  console.log('child says', process.env.WORD);
  process.on('message', (m) => {
    if (m === 'stop') { process.disconnect(); process.exitCode = 5; return; }
    process.send({ kind: 'echo', n: m.n, length: m.pad.length });
  });
}

async function threads() {
  const shared = new SharedArrayBuffer(16);
  const cells = new Int32Array(shared);
  const workers = Array.from({ length: 6 }, (_, n) => new Worker(__filename, { workerData: { n, shared } }));
  const results = await Promise.all(workers.map((w) => new Promise((ok, no) => {
    let last;
    w.on('message', (m) => { last = m; });
    w.on('error', no);
    w.on('exit', (code) => ok([last, code]));
  })));
  say(JSON.stringify(results), cells[0]);
  const { port1, port2 } = new MessageChannel();
  const heard = new Promise((done) => port2.once('message', done));
  port1.postMessage({ list: [1, 2n, new Date(0), new Map([['k', /x/]])] });
  say(await heard);
  port1.close();
  const waiter = new Worker(`const { workerData: s } = require('worker_threads'); const c = new Int32Array(s);
    const said = Atomics.wait(c, 1, 0, 5000); require('worker_threads').parentPort.postMessage([said, c[1], Atomics.wait(c, 2, 0, 50)]);`, { eval: true, workerData: shared });
  const gone = new Promise((done) => waiter.once('exit', done)); // from the start: it may end before anybody asks
  await new Promise((done) => waiter.once('online', done));
  await sleep(50);
  Atomics.store(cells, 1, 7);
  Atomics.notify(cells, 1);
  const [said, seen, late] = await new Promise((done) => waiter.once('message', done));
  say(['ok', 'not-equal'].includes(said), seen, late);
  await gone;
  const bad = new Worker('throw new TypeError("from a thread")', { eval: true });
  say(await new Promise((done) => bad.on('error', (e) => done(`${e.name}: ${e.message}`))));
  const endless = new Worker('for (;;);', { eval: true });
  await new Promise((done) => endless.once('online', done));
  say(await endless.terminate());
}

function worker({ n, shared }) {
  const cells = new Int32Array(shared);
  let x = 0;
  for (let i = 0; i < 200000; i++) { x = (x * 31 + i) % 1000003; if (i % 20 === 0) Atomics.add(cells, 0, 1); }
  const text = fs.readFileSync(__filename);
  parentPort.postMessage({ n, x, text: sum(text) });
  if (n === 5) process.exit(9);
}

// Servers on 127.0.0.1, asked by this program and by others (contract, 8.7).
async function servers() {
  const listening = (server, ...where) => new Promise((ok, no) => server.once('error', no).listen(...where, ok));
  const closed = (server) => new Promise((done) => { server.close(done); server.closeAllConnections?.(); });
  const web = http.createServer(async (asks, answers) => {
    const parts = [];
    for await (const part of asks) parts.push(part);
    const body = Buffer.concat(parts);
    if (asks.url === '/pieces') {
      for (const word of ['one ', 'two ', 'three']) { answers.write(word); await sleep(5); }
      answers.end();
    } else if (asks.url === '/cut') asks.socket.destroy();
    else answers.writeHead(asks.url === '/' ? 200 : 404, { 'x-was': asks.method }).end(`${body.length} ${sum(body)}`);
  });
  await listening(web, 0, '127.0.0.1');
  const { address, family, port } = web.address();
  const url = `http://127.0.0.1:${port}`;
  say(address, family, port > 1023);
  const ask = async (path, options) => { const r = await fetch(url + path, options); return [r.status, r.headers.get('x-was'), await r.text()]; };
  say(await ask('/'), await ask('/nothing'), await ask('/pieces'));
  say(await ask('/', { method: 'POST', body: Buffer.alloc(3 << 20, 'upload ') }));
  const many = await Promise.all(Array.from({ length: 60 }, (_, i) => ask('/', { method: 'PUT', body: 'n'.repeat(i * 999) })));
  say(many.every(([status, was], i) => status === 200 && was === 'PUT' && many[i][2].startsWith(`${i * 999} `)));
  say(await ask('/cut').catch((e) => e.cause.code));
  const agent = new http.Agent({ keepAlive: true, maxSockets: 1 });
  const ports = new Set();
  for (let i = 0; i < 5; i++) await new Promise((done, no) => http.get(url, { agent }, (r) => { ports.add(r.socket.localPort); r.resume().on('end', done); }).on('error', no));
  agent.destroy();
  say('five requests over', ports.size, 'connection');
  const kid = await new Promise((done) => cp.execFile(process.execPath, ['-e', `fetch('${url}/', { method: 'POST', body: 'from a child' }).then((r) => r.text()).then(console.log)`], (e, out) => done([e, out.trim()])));
  say(kid);
  const second = http.createServer();
  say(await listening(second, port, '127.0.0.1').catch((e) => [e.code, e.syscall]));
  await closed(web);
  say(await ask('/').catch((e) => [e.cause.code, e.cause.syscall]));
  // Two kinds of address, the same conversation. One side ends, the other one still talks.
  const top = fs.mkdtempSync('/tmp/node-');
  for (const where of [[0, '127.0.0.1'], [top + '/door']]) {
    const talk = net.createServer({ allowHalfOpen: true }, (c) => { let n = 0; c.on('data', (d) => { n += d.length; }).on('end', () => c.end(`${n} bytes`)); });
    await listening(talk, ...where);
    const to = where.length === 1 ? { path: where[0] } : { port: talk.address().port, host: '127.0.0.1' };
    const heard = await new Promise((done, no) => {
      let text = '';
      const c = net.connect(to, () => c.end(Buffer.alloc(1 << 20, 'x')));
      c.setEncoding('utf8').on('data', (d) => { text += d; }).on('close', (bad) => done([text, bad])).on('error', no);
    });
    say(heard, talk.address().address ?? fs.lstatSync(talk.address()).isSocket());
    await closed(talk);
    say(fs.readdirSync(top));
  }
  fs.rmSync(top, { recursive: true });
}

async function signals() {
  const got = [];
  for (const s of ['SIGUSR2', 'SIGHUP']) process.on(s, () => got.push(s));
  process.kill(process.pid, 'SIGUSR2');
  await sleep(20);
  cp.execSync(`kill -HUP ${process.pid}`);
  await sleep(20);
  say(got);
  for (const s of ['SIGUSR2', 'SIGHUP']) process.removeAllListeners(s);
  const kid = cp.spawn(process.execPath, ['-e', 'process.on("SIGTERM", () => { console.log("caught"); process.exit(6); }); setInterval(() => {}, 1000); console.log("ready")']);
  let out = '';
  kid.stdout.on('data', (d) => { if (out === '') kid.kill('SIGTERM'); out += d; });
  say(await new Promise((done) => kid.on('close', (c, s) => done([c, s]))), JSON.stringify(out));
  try { process.kill(1 << 21, 0); } catch (e) { say(e.code); }
}

async function memory() {
  let total = 0;
  for (let round = 0; round < 4; round++) {
    const blocks = Array.from({ length: 40 }, (_, i) => Buffer.alloc(1 << 20, i + round));
    total += blocks.reduce((a, b) => a + b[12345], 0);
  }
  let objects = [];
  for (let i = 0; i < 300000; i++) { objects.push({ i, s: 'n' + i }); if (objects.length > 100000) objects = objects.slice(50000); }
  const bytes = new Uint8Array([0, 97, 115, 109, 1, 0, 0, 0, 1, 7, 1, 96, 2, 127, 127, 1, 127, 3, 2, 1, 0, 7, 7, 1, 3, 97, 100, 100, 0, 0, 10, 9, 1, 7, 0, 32, 0, 32, 1, 106, 11]);
  const { instance } = await WebAssembly.instantiate(bytes);
  const use = process.memoryUsage();
  say(total, objects.length, objects.at(-1).s, instance.exports.add(40, 2), use.rss > 20e6 && use.heapUsed > 1e6);
  const fib = (n) => (n < 2 ? n : fib(n - 1) + fib(n - 2));
  say(fib(27), [3, 1, 2].toSorted().join(), 'x'.padStart(3, '-'), /(\d+)-(\d+)/u.exec('10-20').slice(1), 2n ** 100n);
}

async function modules() {
  const top = fs.mkdtempSync('/tmp/node-');
  fs.mkdirSync(top + '/node_modules/thing', { recursive: true });
  fs.writeFileSync(top + '/node_modules/thing/package.json', '{"name":"thing","version":"1.2.3","exports":{"import":"./m.mjs","require":"./c.cjs"}}');
  fs.writeFileSync(top + '/node_modules/thing/m.mjs', 'export default "as a module"; export const here = import.meta.url.endsWith("m.mjs");');
  fs.writeFileSync(top + '/node_modules/thing/c.cjs', 'module.exports = "as commonjs";');
  fs.writeFileSync(top + '/main.mjs', 'import t, { here } from "thing"; import { createRequire } from "module"; console.log(t, here, createRequire(import.meta.url)("thing")); await new Promise((d) => setTimeout(d, 5)); console.log("awaited");');
  say(cp.execFileSync(process.execPath, [top + '/main.mjs']).toString().trim());
  say(process.title.length > 0, process.cwd(), os.EOL === '\n', os.homedir(), os.type(), os.arch(), os.endianness(), process.umask().toString(8), process.getuid());
  say(os.cpus().length > 0, os.cpus()[0].model.length > 0, os.availableParallelism() > 0, os.totalmem() > os.freemem(), os.uptime() > 0);
  say(new Intl.DateTimeFormat('de', { dateStyle: 'long', timeZone: 'Europe/Berlin' }).format(new Date(0)), (1234567.891).toLocaleString('en-US'));
  const failed = cp.spawnSync(process.execPath, ['-e', 'null.x'], { encoding: 'utf8' });
  say(failed.status, failed.stderr.split('\n').find((l) => l.startsWith('TypeError')));
  const empty = cp.spawnSync(process.execPath, ['-'], { input: 'console.log("from standard input")', encoding: 'utf8' });
  say(empty.status, empty.stdout.trim());
  assert.deepStrictEqual({ a: [1, { b: 2 }] }, { a: [1, { b: 2 }] });
  fs.rmSync(top, { recursive: true });
}
