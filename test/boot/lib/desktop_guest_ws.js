#!/usr/bin/env node
// SPDX-License-Identifier: MIT OR Apache-2.0
// **`KT-846b`** — driver cho `test/boot/guest-ws-direct.sh`: host nối **thẳng** WS vào guest
// (`ws://127.0.0.1:<HOSTPORT>/ws`, token qua subprotocol; không qua relay `hub`).
//
// Kiểm (in `RESULT <id> ok|fail <chi tiết>`; bash in TAP):
//   4  http-auth-gate-403-and-101-accept: legacy ?role=/?id=/?token=, thiếu token, token giả,
//      scheme sai, header trùng/xung đột ⇒ 403 không Accept; Bearer hợp lệ & subprotocol Web
//      (echo vifast-ui) ⇒ 101 + accept RFC; GET / ⇒ 403.
//   5  two-ws-clients-actor-split: Hello Remote(3) vs Agent(2) (từ token), ClientId khác; Hello/Ack riêng.
//   6  remote-write-forbidden-no-write-lease: Remote(3) RequestWrite ⇒ Forbidden; Invoke ⇒
//      NoWriteLease; B không nhận Rejected riêng của A.
//   7  agent-lease-and-write-upsert: Agent(2) lease tới cả A/B; Invoke open ⇒ Upsert tới cả
//      hai, Ack chỉ tới B.
//   8  owner-close-releases-lease: đóng owner ⇒ A nhận Lease None + serial `lease holder=none`;
//      agent mới (ClientId mới) giữ lease lại được.
//   9  local-native-preempts-lease: QMP sendkey Tab/Down ⇒ Lease Local trên cả WS client +
//      serial `lease holder=local`; Agent RequestWrite ⇒ NoWriteLease.
//  10  third-client-fourth-503: 3 WS client sống ⇒ kết nối thứ 4 bị từ chối rõ ràng
//      `HTTP/1.1 503 Service Unavailable` + `Connection: close` rồi bị đóng (không 101/Accept/
//      Hello; 3 client sống không nhận sự kiện lạ); đóng 1 client ⇒ client mới nhận Hello
//      (slot tái dùng). Kỳ vọng tăng cường theo `D2-383` (trước KT-852: thứ 4 xếp hàng im lặng).
//
// Không relay, không HTTP Web UI tĩnh: chỉ `ws://…/ws`.
'use strict';

const fs = require('fs');
const net = require('net');
const path = require('path');

function usage() {
  process.stderr.write(
    'dùng: desktop_guest_ws.js --url-base ws://HOST:PORT --monitor <hmp-sock> --serial <log> ' +
      '--proto <web/proto.js>\n'
  );
}

function parseArgs(argv) {
  const out = {};
  for (let i = 0; i < argv.length; i++) {
    const a = argv[i];
    if (a === '-h' || a === '--help') {
      usage();
      process.exit(0);
    }
    if (!a.startsWith('--') || i + 1 >= argv.length) {
      usage();
      process.exit(2);
    }
    out[a.slice(2)] = argv[++i];
  }
  return out;
}

const args = parseArgs(process.argv.slice(2));
if (!args['url-base'] || !args.monitor || !args.serial || !args.proto) {
  usage();
  process.exit(2);
}
const P = require(path.resolve(args.proto));
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const diag = (msg) => console.log('# ' + String(msg).replace(/\r?\n/g, ' '));

const URL_BASE = args['url-base'].replace(/\/$/, '');
const m = /^ws:\/\/([^:/]+):(\d+)$/.exec(URL_BASE);
if (!m) {
  diag(`--url-base không hợp lệ: ${args['url-base']}`);
  process.exit(2);
}
const HOST = m[1];
const PORT = Number(m[2]);
const ACCEPT = 's3pPLMBiTxaQ9kYGzzhZRbK+xOo=';

// ------------------------------------------------------------------ khớp mẫu sự kiện
function matchVal(actual, spec) {
  if (spec === null || typeof spec !== 'object') return actual === spec;
  if (Array.isArray(spec)) {
    if (!Array.isArray(actual)) return false;
    return spec.every((s, i) => matchVal(actual[i], s));
  }
  if (Object.prototype.hasOwnProperty.call(spec, '$contains')) {
    if (typeof actual === 'string') return actual.includes(spec.$contains);
    if (Array.isArray(actual)) return actual.some((x) => String(x).includes(spec.$contains));
    return false;
  }
  if (actual === null || typeof actual !== 'object') return false;
  for (const k of Object.keys(spec)) {
    if (!(k in actual)) return false;
    if (!matchVal(actual[k], spec[k])) return false;
  }
  return true;
}

// ------------------------------------------------------------------ serial log
function serialText() {
  try {
    return fs.readFileSync(args.serial, 'latin1');
  } catch (_) {
    return '';
  }
}

async function waitSerial(re, opts) {
  const o = opts || {};
  const timeoutMs = o.timeoutMs || 5000;
  let start = o.from;
  if (start === null || start === undefined) start = serialText().length;
  const deadline = Date.now() + timeoutMs;
  for (;;) {
    const text = serialText();
    if (text.length >= start) {
      const mm = text.slice(start).match(re);
      if (mm) return { match: mm, index: start + mm.index, full: mm[0] };
    }
    if (Date.now() >= deadline) {
      throw new Error(`timeout ${timeoutMs}ms chờ serial ${o.what || re}`);
    }
    await sleep(50);
  }
}

// ------------------------------------------------------------------ QMP/HMP monitor (sendkey)
class Monitor {
  constructor(sockPath) {
    this.path = sockPath;
    this.sock = null;
    this.buf = '';
    this._waiter = null;
  }

  async connect(timeoutMs) {
    await new Promise((resolve, reject) => {
      const sock = net.createConnection({ path: this.path });
      this.sock = sock;
      const timer = setTimeout(() => reject(new Error('monitor connect timeout')), timeoutMs);
      sock.once('connect', () => {
        clearTimeout(timer);
        resolve();
      });
      sock.on('data', (d) => {
        this.buf += d.toString('latin1');
        this._pump();
      });
      sock.on('error', (e) => {
        clearTimeout(timer);
        reject(e);
      });
    });
    this._pump();
    await this.waitPrompt(5000);
  }

  _pump() {
    if (!this._waiter) return;
    const idx = this.buf.indexOf('(qemu) ');
    if (idx >= 0) {
      this.buf = this.buf.slice(idx + '(qemu) '.length);
      const w = this._waiter;
      this._waiter = null;
      w.resolve();
    }
  }

  waitPrompt(timeoutMs) {
    const idx = this.buf.indexOf('(qemu) ');
    if (idx >= 0) {
      this.buf = this.buf.slice(idx + '(qemu) '.length);
      return Promise.resolve();
    }
    return new Promise((resolve, reject) => {
      const timer = setTimeout(() => {
        this._waiter = null;
        reject(new Error('monitor prompt timeout'));
      }, timeoutMs);
      this._waiter = {
        resolve: () => {
          clearTimeout(timer);
          resolve();
        },
      };
    });
  }

  async sendkey(key, gapMs) {
    if (!this.sock) throw new Error('monitor chưa nối');
    this.sock.write('sendkey ' + key + '\n');
    await this.waitPrompt(2000);
    await sleep(gapMs === undefined ? 60 : gapMs);
  }

  close() {
    try {
      if (this.sock) this.sock.end();
    } catch (_) {
      /* ignore */
    }
  }
}

// ------------------------------------------------------------------ raw TCP (HTTP thô)
function rawRequest(path, request, timeoutMs, opts) {
  const o = opts || {};
  return new Promise((resolve) => {
    let buf = '';
    let done = false;
    let closed = false;
    let sock;
    const finish = (timedOut) => {
      if (done) return;
      done = true;
      clearTimeout(timer);
      try {
        if (sock) sock.destroy();
      } catch (_) {
        /* ignore */
      }
      resolve({ head: buf, timedOut: !!timedOut, closed });
    };
    const timer = setTimeout(() => finish(true), timeoutMs);
    try {
      sock = net.createConnection({ host: HOST, port: PORT });
    } catch (e) {
      closed = true;
      finish(false);
      return;
    }
    sock.on('connect', () => {
      if (request === 'plain') {
        sock.write(`GET ${path} HTTP/1.1\r\nHost: ${HOST}:${PORT}\r\nConnection: close\r\n\r\n`);
        return;
      }
      let req =
        `GET ${path} HTTP/1.1\r\nHost: ${HOST}:${PORT}\r\nUpgrade: websocket\r\n` +
        'Connection: Upgrade\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\n' +
        'Sec-WebSocket-Version: 13\r\n';
      for (const h of o.headers || []) req += h + '\r\n';
      sock.write(req + '\r\n');
    });
    sock.on('data', (d) => {
      buf += d.toString('latin1');
      if (!o.waitForClose && buf.includes('\r\n\r\n')) finish(false);
    });
    sock.on('error', () => {
      closed = true;
      finish(false);
    });
    sock.on('close', () => {
      closed = true;
      finish(false);
    });
  });
}

function rawHandshake(path, timeoutMs) {
  return rawRequest(path, 'ws', timeoutMs || 3000);
}

// ------------------------------------------------------------------ token mint (Local native)
// **`KT-865b`** — token thật từ Local pairing: gửi phím native qua HMP (`alt-p` Agent,
// `alt-o` Remote read-only TTL mặc định, `alt-t` Remote ngắn hạn) và đọc dòng serial
// `# [LOCAL] pair mint … token=vf1_…`. Không in token ra stdout.
const TOKENS = { agent: null, remote: null, short: null };
async function mintToken(mon, kind) {
  const key = kind === 'agent' ? 'alt-p' : kind === 'remote' ? 'alt-o' : kind === 'short' ? 'alt-t' : null;
  if (!key) throw new Error('mintToken kind lạ: ' + kind);
  const from = serialText().length;
  await mon.sendkey(key, 80);
  const m = await waitSerial(
    /# \[LOCAL\] pair mint id=[0-9]+ actor=[a-z]+:[0-9]+ profile=[a-z-]+ ttl=[0-9]+ token=(vf1_[0-9a-f]{64})/,
    { from, timeoutMs: 7000, what: 'dòng # [LOCAL] pair mint (' + kind + ')' }
  );
  return m.match[1];
}

// ------------------------------------------------------------------ WS client (Node >= 22)
function applyEvent(state, ev) {
  switch (ev.kind) {
    case 'Snapshot':
      if (ev.seq >= state.seq) {
        state.seq = ev.seq;
        state.root = ev.root;
        state.nodes = new Map(ev.nodes.map((n) => [n.id, n]));
      }
      break;
    case 'Upsert':
      state.nodes.set(ev.node.id, ev.node);
      if (ev.seq > state.seq) state.seq = ev.seq;
      break;
    case 'Remove':
      state.nodes.delete(ev.id);
      if (ev.seq > state.seq) state.seq = ev.seq;
      break;
    case 'Lease':
      state.lease = ev.holder;
      if (ev.seq > state.seq) state.seq = ev.seq;
      break;
    default:
      break;
  }
}

function connectWs(pathSuffix, timeoutMs, token) {
  return new Promise((resolve, reject) => {
    if (pathSuffix !== '/ws' || !token) {
      reject(new Error('connectWs chỉ nhận /ws + token (không query/role)'));
      return;
    }
    const url = URL_BASE + pathSuffix;
    let sock;
    try {
      sock = new WebSocket(url, ['vifast-ui', 'vifast-token.' + token]);
    } catch (e) {
      reject(e);
      return;
    }
    sock.binaryType = 'arraybuffer';
    const c = {
      sock,
      url,
      events: [],
      state: { seq: 0, root: 0, nodes: new Map(), lease: null },
    };
    let settled = false;
    const timer = setTimeout(() => {
      if (settled) return;
      settled = true;
      try {
        sock.close();
      } catch (_) {
        /* ignore */
      }
      reject(new Error('WS open timeout ' + url));
    }, timeoutMs || 6000);
    sock.addEventListener('open', () => {
      if (settled) return;
      settled = true;
      clearTimeout(timer);
      resolve(c);
    });
    sock.addEventListener('message', (msg) => {
      let bytes = null;
      if (msg.data instanceof ArrayBuffer) bytes = new Uint8Array(msg.data);
      else if (ArrayBuffer.isView(msg.data)) {
        bytes = new Uint8Array(msg.data.buffer, msg.data.byteOffset, msg.data.byteLength);
      }
      if (!bytes) {
        c.decodeErrors = (c.decodeErrors || 0) + 1;
        return;
      }
      try {
        const ev = P.decodeEvent(bytes);
        c.events.push(ev);
        applyEvent(c.state, ev);
      } catch (e) {
        c.decodeErrors = (c.decodeErrors || 0) + 1;
        diag(`frame WS hỏng (bỏ qua): ${e.message}`);
      }
    });
    sock.addEventListener('error', (ev) => {
      if (!settled) {
        settled = true;
        clearTimeout(timer);
        reject(new Error('WS error khi mở ' + url + (ev && ev.message ? ': ' + ev.message : '')));
      } else {
        diag(`WS error sau khi mở ${url}: ${(ev && ev.message) || '(không message)'}`);
      }
    });
    sock.addEventListener('close', (ev) => {
      if (!settled) {
        settled = true;
        clearTimeout(timer);
        reject(
          new Error('WS đóng trước khi mở ' + url + ` code=${ev && ev.code} reason=${ev && ev.reason}`)
        );
      } else {
        diag(`WS đóng ${url} code=${ev && ev.code} reason=${(ev && ev.reason) || ''}`);
      }
    });
  });
}

async function waitEvent(c, spec, opts) {
  const o = opts || {};
  const since = o.since === undefined ? 0 : o.since;
  const timeoutMs = o.timeoutMs || 5000;
  const deadline = Date.now() + timeoutMs;
  for (;;) {
    for (let i = since; i < c.events.length; i++) {
      if (matchVal(c.events[i], spec)) return { ev: c.events[i], index: i };
    }
    if (Date.now() >= deadline) {
      throw new Error(
        `timeout ${timeoutMs}ms chờ ${o.what || JSON.stringify(spec)} ` +
          `(có ${Math.max(0, c.events.length - since)} sự kiện mới)`
      );
    }
    await sleep(25);
  }
}

function sendAction(c, action, actionId) {
  if (!c.sock || c.sock.readyState !== 1) throw new Error('WS chưa mở');
  c.sock.send(P.encodeEnvelope({ action_id: actionId, expected_version: null, action }));
  return actionId;
}

function helloOf(c) {
  return c.events.find((e) => e.kind === 'Hello') || null;
}

function findFileNode(c) {
  for (const n of c.state.nodes.values()) {
    if (n.role === 'ListItem' && Array.isArray(n.actions) && n.actions.includes('open')) {
      return n.id;
    }
  }
  return null;
}

// ------------------------------------------------------------------ các check
let failures = 0;
const clients = { A: null, B: null };

function emit(id, status, detail) {
  console.log(`RESULT ${id} ${status} ${String(detail).replace(/\r?\n/g, ' ')}`);
  if (status === 'fail') failures++;
}

async function runCheck(id, fn) {
  try {
    const detail = await fn();
    emit(id, 'ok', detail);
  } catch (e) {
    emit(id, 'fail', e && e.message ? e.message : String(e));
  }
}

async function check4() {
  const TEST_PATH = '/ws';
  const forbidden = [
    { path: TEST_PATH + '?role=local', headers: [] },
    { path: TEST_PATH + '?role=local&id=1', headers: [] },
    { path: TEST_PATH + '?role=admin&id=3', headers: [] },
    { path: TEST_PATH, headers: [] },
    { path: TEST_PATH + '?role=remote', headers: [] },
    { path: TEST_PATH + '?role=agent&id=abc', headers: [] },
    { path: TEST_PATH + '?role=agent&id=0', headers: [] },
    { path: TEST_PATH + '?role=remote&id=1&role=local', headers: [] },
    { path: TEST_PATH + '?role=remote&id=1&extra=2', headers: [] },
    { path: TEST_PATH + '?role=agent&id=2', headers: ['Authorization: Bearer ' + TOKENS.agent] },
    { path: TEST_PATH + '?role=local', headers: ['Authorization: Bearer ' + TOKENS.agent] },
    { path: TEST_PATH + '?token=vf1_x', headers: ['Sec-WebSocket-Protocol: vifast-ui, vifast-token.' + TOKENS.remote] },
    { path: TEST_PATH + '?', headers: ['Sec-WebSocket-Protocol: vifast-ui, vifast-token.' + TOKENS.remote] },
    { path: TEST_PATH, headers: ['Authorization: Basic dXNlcjpwYXNz'] },
    { path: TEST_PATH, headers: ['Authorization: Bearer'] },
    {
      path: TEST_PATH,
      headers: [
        'Authorization: Bearer ' + TOKENS.agent,
        'Sec-WebSocket-Protocol: vifast-ui, vifast-token.' + TOKENS.remote,
      ],
    },
    { path: TEST_PATH, headers: ['Sec-WebSocket-Protocol: vifast-ui'] },
    { path: TEST_PATH, headers: ['Sec-WebSocket-Protocol: vifast-ui, other'] },
    {
      path: TEST_PATH,
      headers: [
        'Sec-WebSocket-Protocol: vifast-ui, vifast-token.' + TOKENS.remote,
        'Sec-WebSocket-Protocol: vifast-ui',
      ],
    },
    { path: '/other', headers: ['Authorization: Bearer ' + TOKENS.agent] },
    { path: '/other?role=remote&id=1', headers: [] },
  ];
  for (const c of forbidden) {
    const r = await rawRequest(c.path, 'ws', 3000, { headers: c.headers });
    const line = r.head.split('\r\n')[0] || '(rỗng)';
    if (!r.head.startsWith('HTTP/1.1 403 Forbidden')) {
      throw new Error(`${c.path}: phải 403, nhận ${line}${r.timedOut ? ' (timeout)' : ''}`);
    }
    if (r.head.includes('Sec-WebSocket-Accept')) {
      throw new Error(`${c.path}: không được nâng cấp WebSocket`);
    }
    await sleep(160);
  }
  const allowed = [
    { path: TEST_PATH, headers: ['Authorization: Bearer ' + TOKENS.agent], echo: false },
    {
      path: TEST_PATH,
      headers: ['Sec-WebSocket-Protocol: vifast-ui, vifast-token.' + TOKENS.remote],
      echo: true,
    },
  ];
  for (const c of allowed) {
    const r = await rawRequest(c.path, 'ws', 4000, { headers: c.headers });
    const line = r.head.split('\r\n')[0] || '(rỗng)';
    if (!r.head.startsWith('HTTP/1.1 101 Switching Protocols')) {
      throw new Error(`${c.path}: phải 101, nhận ${line}${r.timedOut ? ' (timeout)' : ''}`);
    }
    if (!r.head.includes('Sec-WebSocket-Accept: ' + ACCEPT)) {
      throw new Error(`${c.path}: thiếu Sec-WebSocket-Accept RFC 6455 đúng`);
    }
    if (c.echo && !r.head.includes('Sec-WebSocket-Protocol: vifast-ui\r\n')) {
      throw new Error(`${c.path}: phải echo Sec-WebSocket-Protocol: vifast-ui`);
    }
    if (!c.echo && r.head.toLowerCase().includes('sec-websocket-protocol')) {
      throw new Error(`${c.path}: Bearer không được echo subprotocol`);
    }
    if (r.head.includes('vf1_')) throw new Error(`${c.path}: 101 không được chứa token`);
    await sleep(380);
  }
  const plain = await rawRequest('/', 'plain', 3000);
  const plainLine = plain.head.split('\r\n')[0] || '(rỗng)';
  if (!plain.head.startsWith('HTTP/1.1 403 Forbidden')) {
    throw new Error(`GET / phải 403 (không có web tĩnh), nhận ${plainLine}`);
  }
  if (plain.head.includes('<!DOCTYPE') || plain.head.includes('<html')) {
    throw new Error('GET / trả HTML — không được nhúng web tĩnh');
  }
  await sleep(320);
  return (
    `${forbidden.length} đường cấm (query/role/token-query/thiếu token/trùng/xung đột) ⇒ 403 ` +
    '(không Accept); Bearer + subprotocol Web ⇒ 101 + Accept RFC (echo vifast-ui); ' +
    'GET / ⇒ 403 (không web tĩnh); không relay'
  );
}

async function check5() {
  // Nối so le ~150 ms (bài học KT-844b: 2 SYN cùng lúc trên slirp/netsrv U-mode dễ rớt cái
  // thứ hai); sau khi mở cả hai **sống đồng thời** mới là phép kiểm đa client.
  const a = await connectWs('/ws', 7000, TOKENS.remote);
  clients.A = a;
  await sleep(150);
  const b = await connectWs('/ws', 7000, TOKENS.agent);
  clients.B = b;
  const hA = await waitEvent(a, { kind: 'Hello' }, { timeoutMs: 4000, what: 'Hello A' });
  const hB = await waitEvent(b, { kind: 'Hello' }, { timeoutMs: 4000, what: 'Hello B' });
  if (hA.ev.actor.kind !== 'Remote' || hA.ev.actor.id !== 3) {
    throw new Error(`A Hello actor phải Remote(3) (từ token), nhận ${JSON.stringify(hA.ev.actor)}`);
  }
  if (hB.ev.actor.kind !== 'Agent' || hB.ev.actor.id !== 2) {
    throw new Error(`B Hello actor phải Agent(2) (từ token), nhận ${JSON.stringify(hB.ev.actor)}`);
  }
  if (hA.ev.client === hB.ev.client) {
    throw new Error(`2 client phải có ClientId riêng, cùng ${hA.ev.client}`);
  }
  const hellosA = a.events.filter((e) => e.kind === 'Hello');
  const hellosB = b.events.filter((e) => e.kind === 'Hello');
  if (hellosA.length !== 1 || hellosB.length !== 1) {
    throw new Error(`Hello lẫn kết nối: A=${hellosA.length} B=${hellosB.length}`);
  }
  sendAction(a, { kind: 'Session', op: { kind: 'Attach', last_seq: null } }, 1101);
  sendAction(b, { kind: 'Session', op: { kind: 'Attach', last_seq: null } }, 2101);
  await waitEvent(a, { kind: 'Ack', action_id: 1101 }, { timeoutMs: 6000, what: 'Ack Attach A' });
  await waitEvent(b, { kind: 'Ack', action_id: 2101 }, { timeoutMs: 6000, what: 'Ack Attach B' });
  await waitEvent(a, { kind: 'Snapshot' }, { timeoutMs: 4000, what: 'Snapshot A' });
  await waitEvent(b, { kind: 'Snapshot' }, { timeoutMs: 4000, what: 'Snapshot B' });
  if (a.events.some((e) => e.kind === 'Ack' && e.action_id === 2101)) {
    throw new Error('A nhận Ack Attach riêng của B — Delivery lẫn client');
  }
  if (b.events.some((e) => e.kind === 'Ack' && e.action_id === 1101)) {
    throw new Error('B nhận Ack Attach riêng của A — Delivery lẫn client');
  }
  return (
    `A Hello client=${hA.ev.client} actor=Remote(3) (token Web); B Hello client=${hB.ev.client} actor=Agent(2) (token Bearer); ` +
    'Attach ⇒ Snapshot/Ack đúng từng kết nối'
  );
}

async function check6() {
  const a = clients.A;
  const b = clients.B;
  if (!a || !b) throw new Error('check 5 chưa có 2 client');
  const file = findFileNode(a);
  if (file === null) throw new Error('Snapshot A không có ListItem open');
  const markA = a.events.length;
  sendAction(a, { kind: 'Session', op: { kind: 'RequestWrite' } }, 1102);
  await waitEvent(
    a,
    { kind: 'Rejected', action_id: 1102, reason: { kind: 'Forbidden' } },
    { since: markA, timeoutMs: 6000, what: 'Rejected Forbidden RequestWrite Remote(3)' }
  );
  sendAction(a, { kind: 'Invoke', node: file, name: 'open', arg: { kind: 'None' } }, 1103);
  await waitEvent(
    a,
    { kind: 'Rejected', action_id: 1103, reason: { kind: 'NoWriteLease' } },
    { since: markA, timeoutMs: 6000, what: 'Rejected NoWriteLease Invoke Remote(3)' }
  );
  if (b.events.some((e) => e.kind === 'Rejected' && (e.action_id === 1102 || e.action_id === 1103))) {
    throw new Error('B nhận Rejected riêng của A — Delivery lẫn client');
  }
  return 'Remote(3): RequestWrite ⇒ Forbidden; Invoke open ⇒ NoWriteLease; B không nhận Rejected riêng của A';
}

async function check7() {
  const a = clients.A;
  const b = clients.B;
  if (!a || !b) throw new Error('check 5 chưa có 2 client');
  const hb = helloOf(b);
  if (!hb) throw new Error('B chưa có Hello');
  const clientB = hb.client;
  const file = findFileNode(b);
  if (file === null) throw new Error('Snapshot B không có ListItem open');
  const markA = a.events.length;
  const markB = b.events.length;
  sendAction(b, { kind: 'Session', op: { kind: 'RequestWrite' } }, 2102);
  await waitEvent(b, { kind: 'Ack', action_id: 2102 }, { since: markB, timeoutMs: 6000, what: 'Ack RequestWrite B' });
  const leaseB = await waitEvent(
    b,
    { kind: 'Lease', holder: { actor: { kind: 'Agent', id: 2 } } },
    { since: markB, timeoutMs: 6000, what: 'Lease Agent(2) trên B' }
  );
  if (leaseB.ev.holder.client !== clientB) {
    throw new Error(`Lease client=${leaseB.ev.holder.client} phải là ClientId của B=${clientB}`);
  }
  const leaseA = await waitEvent(
    a,
    { kind: 'Lease', holder: { actor: { kind: 'Agent', id: 2 } } },
    { since: markA, timeoutMs: 6000, what: 'Lease Agent(2) broadcast tới A' }
  );
  if (leaseA.ev.holder.client !== clientB) {
    throw new Error(`A thấy Lease client=${leaseA.ev.holder.client}, phải ${clientB}`);
  }
  sendAction(b, { kind: 'Invoke', node: file, name: 'open', arg: { kind: 'None' } }, 2103);
  await waitEvent(b, { kind: 'Ack', action_id: 2103 }, { since: markB, timeoutMs: 6000, what: 'Ack Invoke B' });
  await waitEvent(b, { kind: 'Upsert' }, { since: markB, timeoutMs: 6000, what: 'Upsert trên B' });
  await waitEvent(a, { kind: 'Upsert' }, { since: markA, timeoutMs: 6000, what: 'Upsert broadcast trên A' });
  if (a.events.slice(markA).some((e) => e.kind === 'Ack' && e.action_id === 2103)) {
    throw new Error('A nhận Ack Invoke riêng của B — Delivery lẫn client');
  }
  return (
    `Agent(2)=client ${clientB} giữ lease; Lease tới cả A/B; Invoke open ⇒ Upsert tới cả hai, ` +
    'Ack chỉ tới B'
  );
}

async function check8() {
  const a = clients.A;
  const b = clients.B;
  if (!a || !b) throw new Error('check 7 chưa có 2 client');
  const hb = helloOf(b);
  const oldClient = hb ? hb.client : -1;
  const markA = a.events.length;
  // Chụp mốc serial TRƯỚC khi đóng: marker `lease holder=none` được in cùng vòng poll với
  // `disconnect` (trước khi frame Lease None kịp tới A) — chờ sau sẽ trượt marker.
  const serialFrom = serialText().length;
  b.sock.close();
  await waitEvent(
    a,
    { kind: 'Lease', holder: null },
    { since: markA, timeoutMs: 5000, what: 'Lease None sau khi đóng owner B' }
  );
  await waitSerial(/# \[UIGW\] lease holder=none seq=\d+/, {
    from: serialFrom,
    timeoutMs: 5000,
    what: 'marker # [UIGW] lease holder=none',
  });
  // Agent mới (cùng id=2, ClientId mới) giữ lease lại được — guest authority, không relay.
  let b2 = null;
  let lastErr = null;
  for (let i = 0; i < 4 && !b2; i++) {
    try {
      b2 = await connectWs('/ws', 5000, TOKENS.agent);
    } catch (e) {
      lastErr = e;
      await sleep(350);
    }
  }
  if (!b2) throw new Error('reconnect Agent(token) FAIL: ' + (lastErr && lastErr.message));
  clients.B = b2;
  const h = await waitEvent(b2, { kind: 'Hello' }, { timeoutMs: 4000, what: 'Hello B2' });
  if (h.ev.actor.kind !== 'Agent' || h.ev.actor.id !== 2) {
    throw new Error(`B2 Hello actor phải Agent(2), nhận ${JSON.stringify(h.ev.actor)}`);
  }
  if (h.ev.client === oldClient) {
    throw new Error(`B2 ClientId=${h.ev.client} phải mới (B cũ=${oldClient})`);
  }
  sendAction(b2, { kind: 'Session', op: { kind: 'Attach', last_seq: null } }, 2104);
  await waitEvent(b2, { kind: 'Ack', action_id: 2104 }, { timeoutMs: 6000, what: 'Ack Attach B2' });
  await waitEvent(b2, { kind: 'Snapshot' }, { timeoutMs: 4000, what: 'Snapshot B2' });
  const markB2 = b2.events.length;
  const markA2 = a.events.length;
  sendAction(b2, { kind: 'Session', op: { kind: 'RequestWrite' } }, 2105);
  await waitEvent(
    b2,
    { kind: 'Lease', holder: { actor: { kind: 'Agent', id: 2 } } },
    { since: markB2, timeoutMs: 6000, what: 'Lease Agent(2) lại trên B2' }
  );
  await waitEvent(
    a,
    { kind: 'Lease', holder: { actor: { kind: 'Agent', id: 2 } } },
    { since: markA2, timeoutMs: 6000, what: 'Lease Agent(2) lại broadcast tới A' }
  );
  return (
    `đóng owner client=${oldClient} ⇒ A nhận Lease None + serial lease holder=none; ` +
    `reconnect ClientId=${h.ev.client} giữ lease lại được`
  );
}

async function check9(mon) {
  const a = clients.A;
  const b = clients.B;
  if (!a || !b) throw new Error('check 8 chưa có A/B2');
  const markA = a.events.length;
  const markB = b.events.length;
  const serialFrom = serialText().length;
  let leaseLocal = null;
  for (let i = 0; i < 6 && !leaseLocal; i++) {
    await mon.sendkey('tab');
    try {
      leaseLocal = await waitEvent(
        a,
        { kind: 'Lease', holder: { actor: { kind: 'Local' } } },
        { since: markA, timeoutMs: 1200, what: 'Lease Local sau Tab' }
      );
    } catch (_) {
      leaseLocal = null;
    }
  }
  if (!leaseLocal) {
    for (let i = 0; i < 3 && !leaseLocal; i++) {
      await mon.sendkey('down');
      try {
        leaseLocal = await waitEvent(
          a,
          { kind: 'Lease', holder: { actor: { kind: 'Local' } } },
          { since: markA, timeoutMs: 1500, what: 'Lease Local sau Down' }
        );
      } catch (_) {
        leaseLocal = null;
      }
    }
  }
  if (!leaseLocal) {
    throw new Error('phím native (Tab/Down) không làm Local preempt lease trên WS client');
  }
  await waitEvent(
    b,
    { kind: 'Lease', holder: { actor: { kind: 'Local' } } },
    { since: markB, timeoutMs: 3000, what: 'Lease Local broadcast trên B2' }
  );
  await waitSerial(/# \[UIGW\] lease holder=local seq=\d+/, {
    from: serialFrom,
    timeoutMs: 6000,
    what: 'marker # [UIGW] lease holder=local',
  });
  const markB2 = b.events.length;
  sendAction(b, { kind: 'Session', op: { kind: 'RequestWrite' } }, 2106);
  await waitEvent(
    b,
    { kind: 'Rejected', action_id: 2106, reason: { kind: 'NoWriteLease' } },
    { since: markB2, timeoutMs: 5000, what: 'Rejected NoWriteLease sau Local preempt' }
  );
  return (
    `phím native (QMP sendkey) ⇒ Lease Local tới A/B2 (seq ${leaseLocal.ev.seq}); ` +
    'serial lease holder=local; Agent RequestWrite#2106 ⇒ NoWriteLease'
  );
}

async function check10() {
  const a = clients.A;
  const b = clients.B;
  if (!a || !b) throw new Error('check 9 chưa có A/B2');
  // Client thứ 3 (Remote token) — đủ 3 WS client sống.
  const c = await connectWs('/ws', 6000, TOKENS.remote);
  await waitEvent(c, { kind: 'Hello' }, { timeoutMs: 4000, what: 'Hello C Remote(3) token' });
  sendAction(c, { kind: 'Session', op: { kind: 'Attach', last_seq: null } }, 3101);
  await waitEvent(c, { kind: 'Ack', action_id: 3101 }, { timeoutMs: 6000, what: 'Ack Attach C' });
  const beforeA = a.events.length;
  const beforeB = b.events.length;
  const beforeC = c.events.length;
  // Kết nối thứ 4 (token hợp lệ): 1 listener + 3 conn = MAX_SESSIONS=4 nên KHÔNG được accept (không 101/Hello),
  // nhưng phải bị từ chối rõ ràng `HTTP/1.1 503` + đóng (KT-852; `D2-383`). Trước KT-852 nó
  // xếp hàng im lặng trong hàng accept của listener. Chờ tới khi đóng để chứng minh FIN/close.
  // 4th mang token hợp lệ vẫn 503 (hết slot) trước mọi handshake/101.
  const fourth = await rawRequest('/ws', 'ws', 5000, {
    waitForClose: true,
    headers: ['Sec-WebSocket-Protocol: vifast-ui, vifast-token.' + TOKENS.remote],
  });
  const fourthLine = fourth.head.split('\r\n')[0] || '(rỗng)';
  if (!fourth.head.startsWith('HTTP/1.1 503 ')) {
    throw new Error(
      `kết nối thứ 4 phải HTTP 503, nhận ${fourthLine}${fourth.timedOut ? ' (timeout)' : ''}`
    );
  }
  if (!/^Connection: close$/im.test(fourth.head.split('\r\n\r\n')[0] || fourth.head)) {
    throw new Error('kết nối thứ 4 503 thiếu header Connection: close');
  }
  if (fourth.head.startsWith('HTTP/1.1 101')) {
    throw new Error('kết nối thứ 4 nhận 101 — vượt quá 3 WS client');
  }
  if (fourth.head.includes('Sec-WebSocket-Accept')) {
    throw new Error('kết nối thứ 4 nhận Sec-WebSocket-Accept');
  }
  if (!fourth.closed) {
    throw new Error(`kết nối thứ 4 không đóng sau 503 (timedOut=${fourth.timedOut})`);
  }
  await sleep(400);
  const leaked =
    a.events.length > beforeA || b.events.length > beforeB || c.events.length > beforeC;
  if (leaked) {
    const newEv = [
      ...a.events.slice(beforeA),
      ...b.events.slice(beforeB),
      ...c.events.slice(beforeC),
    ];
    if (newEv.some((e) => e.kind === 'Hello' || (e.kind === 'Lease' && e.holder && e.holder.actor.id === 4))) {
      throw new Error('client thứ 4 lọt sự kiện vào WS hiện có');
    }
  }
  // Đóng client thứ 3 ⇒ slot được tái dùng: client mới nhận Hello.
  c.sock.close();
  await sleep(700);
  let d = null;
  let lastErr = null;
  for (let i = 0; i < 4 && !d; i++) {
    try {
      d = await connectWs('/ws', 5000, TOKENS.remote);
    } catch (e) {
      lastErr = e;
      await sleep(350);
    }
  }
  if (!d) throw new Error('client mới sau khi đóng C FAIL: ' + (lastErr && lastErr.message));
  const hd = await waitEvent(d, { kind: 'Hello' }, { timeoutMs: 4000, what: 'Hello D Remote(3) token' });
  if (hd.ev.actor.kind !== 'Remote' || hd.ev.actor.id !== 3) {
    throw new Error(`D Hello actor phải Remote(3), nhận ${JSON.stringify(hd.ev.actor)}`);
  }
  sendAction(d, { kind: 'Session', op: { kind: 'Attach', last_seq: null } }, 5101);
  await waitEvent(d, { kind: 'Ack', action_id: 5101 }, { timeoutMs: 6000, what: 'Ack Attach D' });
  d.sock.close();
  return (
    '3 WS client sống (A,B2,C) ⇒ kết nối thứ 4 nhận HTTP/1.1 503 Service Unavailable + ' +
    `Connection: close rồi bị đóng (không 101/Accept/Hello: ${fourthLine}); đóng C ⇒ ` +
    `D Remote(3) client=${hd.ev.client} Hello+Attach OK`
  );
}

async function main() {
  const mon = new Monitor(args.monitor);
  await mon.connect(5000);
  // **KT-865b** — mint token thật qua Local native: Agent(2) (Alt+P) + Remote(3) (Alt+O).
  TOKENS.agent = await mintToken(mon, 'agent');
  TOKENS.remote = await mintToken(mon, 'remote');
  diag(`token Agent(2)+Remote(3) mint qua Local (${TOKENS.agent.length}/${TOKENS.remote.length} B; không in token)`);
  await runCheck(4, check4);
  await runCheck(5, check5);
  await runCheck(6, check6);
  await runCheck(7, check7);
  await runCheck(8, check8);
  await runCheck(9, () => check9(mon));
  await runCheck(10, check10);
  try {
    for (const c of Object.values(clients)) {
      if (c && c.sock) c.sock.close();
    }
  } catch (_) {
    /* ignore */
  }
  mon.close();
  await sleep(150);
  process.exit(failures ? 1 : 0);
}

main().catch((e) => {
  diag('driver lỗi: ' + (e && e.stack ? e.stack : String(e)));
  process.exit(1);
});
