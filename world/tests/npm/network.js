// What a program in a world sees of the network (contract, 8.7). It runs only
// in a world, for check d of N20; network.txt is what it must print. Place 1 is
// the mirror of the npm registry, place 2 a server that answers with what it
// got, and behind place 3 nobody listens.
'use strict';
const http = require('http');
const net = require('net');
const dgram = require('dgram');
const cp = require('child_process');

const say = (...words) => console.log(...words);

function ask(options, body) {
  return new Promise((done) => {
    const request = http.request({ host: 'echo.test', ...options }, (answer) => {
      const pieces = [];
      answer.on('data', (d) => pieces.push(d));
      answer.on('end', () => done({ status: answer.statusCode, words: answer.statusMessage, text: Buffer.concat(pieces).toString() }));
      answer.on('error', (e) => done({ error: e.code, text: Buffer.concat(pieces).toString() }));
    });
    request.on('error', (e) => done({ error: e.code }));
    if (typeof body === 'function') body(request); else request.end(body);
  });
}

/** Writes text to a plain connection, and gives what comes back until it closes. */
function raw(host, port, text) {
  return new Promise((done) => {
    let all = '';
    const line = net.connect({ host, port }, () => line.write(text));
    line.on('data', (d) => { all += d; });
    line.on('error', (e) => done(`error ${e.code}`));
    line.on('close', () => done(all));
  });
}

/** Five words to a datagram server in this program, and what comes back, sorted: each send looks the name up for itself. */
function datagrams() {
  return new Promise((done) => {
    const server = dgram.createSocket('udp4'), client = dgram.createSocket('udp4'), back = [];
    server.on('message', (text, from) => server.send(text.toString().toUpperCase(), from.port, from.address));
    client.on('message', (text) => { if (back.push(text.toString()) === 5) { client.close(); server.close(); done(back.sort().join(' ')); } });
    server.bind(0, () => { for (const word of ['one', 'two', 'three', 'four', 'five']) client.send(word, server.address().port, 'localhost'); });
  });
}

/** The error that a datagram to another computer gives. */
function datagramTo(host) {
  return new Promise((done) => {
    const line = dgram.createSocket('udp4');
    const failed = (e) => { line.close(); done(e.code); };
    line.on('error', failed);
    line.connect(53, host, (e) => { if (e) failed(e); else line.send('x'); });
  });
}

(async () => {
  const one = await ask({ path: '/hello?x=1', headers: { accept: 'text/*', 'x-mine': 'yes', cookie: 'a=b' } });
  say('a read:', one.status, one.text);
  const post = await ask({ path: '/pay', method: 'POST', headers: { 'content-type': 'text/plain', 'x-mine': 'yes' } }, 'twelve');
  say('a send:', post.status, post.text);
  const chunks = await ask({ path: '/chunks', method: 'PUT' }, (r) => { r.write('x'.repeat(30000)); setTimeout(() => { r.write('y'.repeat(20000)); r.end(); }, 20); });
  say('in chunks:', chunks.status, chunks.text);
  const waits = await ask({ path: '/waits', method: 'POST', headers: { expect: '100-continue', 'content-length': 5 } }, (r) => { r.on('continue', () => r.end('12345')); r.flushHeaders(); });
  say('expect 100-continue:', waits.status, waits.text);
  say('head only:', JSON.stringify(await ask({ path: '/', method: 'HEAD' })));
  const big = await ask({ path: '/big/3000000' });
  say('three million bytes:', big.status, big.text.length, big.text.endsWith('789'));
  const long = await ask({ path: '/long', method: 'POST' }, 'z'.repeat(60000));
  say('too long:', long.status, long.words, '|', long.text.trim());
  const head = await ask({ path: '/', headers: { 'x-long': 'h'.repeat(16500) } });
  say('head too long:', head.status, head.words, '|', head.text.trim());
  say('no HTTP:', JSON.stringify((await raw('echo.test', 80, 'hello there\r\n\r\n')).split('\r\n')[0]));
  say('a cut line:', JSON.stringify(await ask({ path: '/cut' })));
  const agent = new http.Agent({ keepAlive: true, maxSockets: 1 });
  const kept = [];
  for (let i = 0; i < 3; i++) kept.push((await ask({ path: `/kept/${i}`, agent })).status);
  agent.destroy();
  say('three with a kept connection:', kept.join(' '));
  const many = await Promise.all(Array.from({ length: 40 }, (_, i) => ask({ path: `/many/${i}` })));
  say('forty at once:', many.filter((a, i) => a.status === 200 && a.text.startsWith(`GET /many/${i} `)).length);
  say('nobody listens there:', JSON.stringify(await ask({ host: 'dead.test' })));
  say('not a place, a name:', (await ask({ host: 'example.com' })).error);
  say('not a place, an address:', (await ask({ host: '10.77.0.9' })).error, (await ask({ host: '127.0.0.1' })).error, (await ask({ host: '93.184.215.14' })).error);
  say('a place, another port:', (await ask({ port: 81 })).error);
  say('IPv6:', (await ask({ host: '::1' })).error);
  await new Promise((done) => {
    const line = net.connect(80, 'echo.test', () => {
      const ends = line.address();
      say('the ends of a connection:', line.remoteAddress, line.remotePort, ends.family, ends.address, ends.port >= 32768);
      line.setNoDelay(true);
      line.setKeepAlive(true, 1000);
      line.destroy();
      done();
    });
  });
  say('datagrams inside:', await datagrams());
  say('a datagram to a place:', await datagramTo('echo.test'), require('fs').readFileSync('/proc/pilot/refused', 'utf8').match(/datagram.*/g));
  say('a datagram to another address:', await datagramTo('93.184.215.14'));
  say('wget:', cp.spawnSync('sh', ['-c', 'wget -q -O - http://echo/w; echo; wget -q -O - http://nowhere.test/; echo $?'], { encoding: 'utf8' }).stdout.trim().split('\n').join(' | '));
  say('/etc/hosts:', require('fs').readFileSync('/etc/hosts', 'utf8').trim().split('\n').join(' | '));
  let networks;
  try { networks = Object.keys(require('os').networkInterfaces()).length; } catch (e) { networks = e.code; }
  say('os.networkInterfaces:', networks);
})();
