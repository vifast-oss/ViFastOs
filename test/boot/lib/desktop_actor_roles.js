#!/usr/bin/env node
// SPDX-License-Identifier: MIT OR Apache-2.0
// **`KT-846a` + `KT-865b`** — driver cho `test/boot/desktop-actor-roles.sh`: WS guest-direct
// (token Local qua `Authorization: Bearer`/`Sec-WebSocket-Protocol`; `/ws` không query/role).
//   * check 2: gate auth — query/legacy/thiếu token/token giả/header trùng/xung đột ⇒ 403
//     không Accept; Bearer hợp lệ & subprotocol Web (echo `vifast-ui`) ⇒ 101 + Accept RFC.
//   * check 3: 2 WS client đồng thời (Remote(3) subprotocol, Agent(2) Bearer) Hello actor
//     đúng từ token + ClientId khác; Attach ⇒ Ack + Snapshot.
//   * check 4: Agent(2) giữ lease; phím native Tab/Down ⇒ Local preempt (Lease holder=Local).
//   * check 6: scope từ token — Remote(3) RequestWrite ⇒ Forbidden; Agent(2) RequestWrite
//     khi Local giữ lease ⇒ NoWriteLease (scope khác nhau, không còn SKIP).
//
// In ra stdout: `# …` chẩn đoán; `RESULT <n> ok|fail <chi tiết>` cho check 2,3,4,6
// (check 1,5 do bash in TAP). Exit 0 khi mọi check xanh; 1 khi có check đỏ.
'use strict';

const fs = require('fs');
const net = require('net');
const path = require('path');

function usage() {
  process.stderr.write(
    'dùng: desktop_actor_roles.js --url ws://HOST:PORT/ws --bind HOST:PORT --serial <serial-log> ' +
      '--monitor <hmp-sock> --token-agent <vf1_…> --token-remote <vf1_…> --proto <web/proto.js> --qemu-pid <pid>\n'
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
if (
  !args.url ||
  !args.bind ||
  !args.serial ||
  !args.monitor ||
  !args['token-agent'] ||
  !args['token-remote'] ||
  !args.proto ||
  !args['qemu-pid']
) {
  usage();
  process.exit(2);
}
const P = require(path.resolve(args.proto));
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const diag = (msg) => console.log('# ' + String(msg).replace(/\r?\n/g, ' '));
const bindIdx = args.bind.lastIndexOf(':');
const bindHost = args.bind.slice(0, bindIdx);
const bindPort = Number(args.bind.slice(bindIdx + 1));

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
      const m = text.slice(start).match(re);
      if (m) return { match: m, index: start + m.index, full: m[0] };
    }
    if (Date.now() >= deadline) {
      throw new Error(`timeout ${timeoutMs}ms chờ serial ${o.what || re}`);
    }
    await sleep(50);
  }
}

// ------------------------------------------------------------------ monitor HMP (sendkey)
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
    await this.waitPrompt(timeoutMs);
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

// ------------------------------------------------------------------ HTTP thô (403/101)
function rawHandshake(reqPath, timeoutMs, headers) {
  headers = headers || [];
  return new Promise((resolve) => {
    const sock = net.createConnection({ host: bindHost, port: bindPort });
    let buf = '';
    let done = false;
    const finish = () => {
      if (done) return;
      done = true;
      clearTimeout(timer);
      try {
        sock.destroy();
      } catch (_) {
        /* ignore */
      }
      resolve(buf);
    };
    const timer = setTimeout(finish, timeoutMs || 3000);
    sock.on('connect', () => {
      let req =
        `GET ${reqPath} HTTP/1.1\r\nHost: ${bindHost}:${bindPort}\r\nUpgrade: websocket\r\n` +
        'Connection: Upgrade\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\n' +
        'Sec-WebSocket-Version: 13\r\n';
      for (const h of headers) req += h + '\r\n';
      sock.write(req + '\r\n');
    });
    sock.on('data', (d) => {
      buf += d.toString('latin1');
      if (buf.includes('\r\n\r\n')) finish();
    });
    sock.on('error', finish);
    sock.on('close', finish);
  });
}

// ------------------------------------------------------------------ WS client (Node >= 22)
function connectWs(url, token, timeoutMs) {
  return new Promise((resolve, reject) => {
    if (!/^wss?:\/\/[^/]+\/ws$/.test(url) || !token) {
      reject(new Error('connectWs cần ws://HOST:PORT/ws + token (không query)'));
      return;
    }
    let sock;
    try {
      sock = new WebSocket(url, ['vifast-ui', 'vifast-token.' + token]);
    } catch (e) {
      reject(e);
      return;
    }
    sock.binaryType = 'arraybuffer';
    const c = { sock, url, events: [], decodeErrors: 0 };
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
    }, timeoutMs || 5000);
    sock.addEventListener('open', () => {
      if (settled) return;
      settled = true;
      clearTimeout(timer);
      resolve(c);
    });
    sock.addEventListener('message', (m) => {
      let bytes = null;
      if (m.data instanceof ArrayBuffer) bytes = new Uint8Array(m.data);
      else if (ArrayBuffer.isView(m.data)) {
        bytes = new Uint8Array(m.data.buffer, m.data.byteOffset, m.data.byteLength);
      }
      if (!bytes) {
        c.decodeErrors++;
        return;
      }
      try {
        c.events.push(P.decodeEvent(bytes));
      } catch (e) {
        c.decodeErrors++;
        diag(`frame WS hỏng (bỏ qua): ${e.message}`);
      }
    });
    sock.addEventListener('error', () => {
      if (settled) return;
      settled = true;
      clearTimeout(timer);
      reject(new Error('WS error khi mở ' + url));
    });
    sock.addEventListener('close', () => {
      if (settled) return;
      settled = true;
      clearTimeout(timer);
      reject(new Error('WS đóng trước khi mở ' + url));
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

// ------------------------------------------------------------------ các check
const ACCEPT = 's3pPLMBiTxaQ9kYGzzhZRbK+xOo=';
let failures = 0;
let roleClients = null;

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

// Check 2 — auth gate guest-direct: query/legacy/thiếu token/token giả/header trùng/xung đột
// ⇒ 403 không Accept; Bearer hợp lệ & subprotocol Web ⇒ 101 + Accept RFC.
async function checkAuthGate() {
  const AGENT = args['token-agent'];
  const REMOTE = args['token-remote'];
  const forbidden = [
    { path: '/ws?role=local', headers: [] },
    { path: '/ws?role=local&id=1', headers: [] },
    { path: '/ws?role=remote&id=1', headers: [] },
    { path: '/ws?role=agent&id=2', headers: ['Authorization: Bearer ' + AGENT] },
    { path: '/ws?token=' + AGENT, headers: [] },
    { path: '/ws', headers: [] },
    { path: '/ws', headers: ['Authorization: Bearer vf1_' + '0'.repeat(64)] },
    { path: '/ws', headers: ['Authorization: Basic dXNlcjpwYXNz'] },
    {
      path: '/ws',
      headers: ['Authorization: Bearer ' + AGENT, 'Authorization: Bearer ' + REMOTE],
    },
    {
      path: '/ws',
      headers: [
        'Authorization: Bearer ' + AGENT,
        'Sec-WebSocket-Protocol: vifast-ui, vifast-token.' + REMOTE,
      ],
    },
    { path: '/ws', headers: ['Sec-WebSocket-Protocol: vifast-ui, other'] },
    { path: '/other', headers: ['Authorization: Bearer ' + AGENT] },
  ];
  for (const c of forbidden) {
    const resp = await rawHandshake(c.path, 3000, c.headers);
    const line = resp.split('\r\n')[0] || '(rỗng)';
    if (!resp.startsWith('HTTP/1.1 403 Forbidden')) throw new Error(`${c.path}: phải 403, nhận ${line}`);
    if (resp.includes('Sec-WebSocket-Accept')) throw new Error(`${c.path}: không được nâng cấp WebSocket`);
    await sleep(140);
  }
  const allowed = [
    { path: '/ws', headers: ['Authorization: Bearer ' + AGENT], echo: false },
    {
      path: '/ws',
      headers: ['Sec-WebSocket-Protocol: vifast-ui, vifast-token.' + REMOTE],
      echo: true,
    },
  ];
  for (const c of allowed) {
    const resp = await rawHandshake(c.path, 3000, c.headers);
    const line = resp.split('\r\n')[0] || '(rỗng)';
    if (!resp.startsWith('HTTP/1.1 101 Switching Protocols')) throw new Error(`${c.path}: phải 101, nhận ${line}`);
    if (!resp.includes('Sec-WebSocket-Accept: ' + ACCEPT)) {
      throw new Error(`${c.path}: thiếu Sec-WebSocket-Accept RFC 6455 đúng`);
    }
    if (c.echo && !resp.includes('Sec-WebSocket-Protocol: vifast-ui\r\n')) {
      throw new Error(`${c.path}: phải echo Sec-WebSocket-Protocol: vifast-ui`);
    }
    if (!c.echo && resp.toLowerCase().includes('sec-websocket-protocol')) {
      throw new Error(`${c.path}: Bearer không được echo subprotocol`);
    }
    await sleep(450);
  }
  return (
    `${forbidden.length} đường cấm (query/legacy/thiếu token/token giả/trùng/xung đột/path lạ) ⇒ 403 ` +
    'trước upgrade (không Accept); Bearer Agent & subprotocol Remote ⇒ 101 + Accept RFC (echo vifast-ui)'
  );
}

// Check 3 — 2 WS client đồng thời (Remote(3) subprotocol, Agent(2) Bearer), Hello actor từ token;
// ClientId khác; Attach ⇒ Ack + Snapshot (guest-direct không có cache relay).
async function checkTwoClients() {
  const a = await connectWs(args.url, args['token-remote'], 5000);
  roleClients = { a, b: null };
  await sleep(150);
  const b = await connectWs(args.url, args['token-agent'], 5000);
  roleClients = { a, b };
  const hA = await waitEvent(a, { kind: 'Hello' }, { timeoutMs: 4000, what: 'Hello Remote(3) subprotocol' });
  const hB = await waitEvent(b, { kind: 'Hello' }, { timeoutMs: 4000, what: 'Hello Agent(2) Bearer' });
  if (hA.ev.actor.kind !== 'Remote' || hA.ev.actor.id !== 3) {
    throw new Error(`A Hello phải Remote(3) (từ token), nhận ${JSON.stringify(hA.ev.actor)}`);
  }
  if (hB.ev.actor.kind !== 'Agent' || hB.ev.actor.id !== 2) {
    throw new Error(`B Hello phải Agent(2) (từ token), nhận ${JSON.stringify(hB.ev.actor)}`);
  }
  if (hA.ev.client === hB.ev.client) {
    throw new Error(`2 client phải có ClientId khác, cùng ${hA.ev.client}`);
  }
  sendAction(a, { kind: 'Session', op: { kind: 'Attach', last_seq: null } }, 1101);
  sendAction(b, { kind: 'Session', op: { kind: 'Attach', last_seq: null } }, 2101);
  await waitEvent(a, { kind: 'Ack', action_id: 1101 }, { timeoutMs: 5000, what: 'Ack Attach A' });
  await waitEvent(b, { kind: 'Ack', action_id: 2101 }, { timeoutMs: 5000, what: 'Ack Attach B' });
  await waitEvent(a, { kind: 'Snapshot' }, { timeoutMs: 4000, what: 'Snapshot A' });
  await waitEvent(b, { kind: 'Snapshot' }, { timeoutMs: 4000, what: 'Snapshot B' });
  return (
    `2 WS client đồng thời: A client=${hA.ev.client} actor=Remote(3) (subprotocol); ` +
    `B client=${hB.ev.client} actor=Agent(2) (Bearer); Attach ⇒ Ack+Snapshot`
  );
}

// Check 4 — Agent(2) giữ lease; phím vật lý (Tab/Down) làm Local console native cướp lease
// (Lease holder=Local + marker serial); sau đó Agent gửi RequestWrite ⇒ NoWriteLease.
async function checkLocalPreempt(mon) {
  if (!roleClients) throw new Error('check 3 chưa nối được 2 WS client');
  const { b } = roleClients;
  const mark0 = b.events.length;
  sendAction(b, { kind: 'Session', op: { kind: 'RequestWrite' } }, 2102);
  await waitEvent(b, { kind: 'Ack', action_id: 2102 }, {
    since: mark0,
    timeoutMs: 5000,
    what: 'Ack RequestWrite Agent B',
  });
  const leaseAgent = await waitEvent(
    b,
    { kind: 'Lease', holder: { actor: { kind: 'Agent', id: 2 } } },
    { since: mark0, timeoutMs: 5000, what: 'Lease holder=Agent(2)' }
  );
  const serialFrom = serialText().length;
  await sleep(300);
  let leaseLocal = null;
  for (let i = 0; i < 4 && !leaseLocal; i++) {
    const mark = b.events.length;
    await mon.sendkey('tab');
    try {
      leaseLocal = await waitEvent(b, { kind: 'Lease', holder: { actor: { kind: 'Local' } } }, {
        since: mark,
        timeoutMs: 1500,
        what: 'Lease holder=Local sau Tab',
      });
    } catch (_) {
      leaseLocal = null;
    }
  }
  if (!leaseLocal) {
    const mark = b.events.length;
    await mon.sendkey('down');
    try {
      leaseLocal = await waitEvent(b, { kind: 'Lease', holder: { actor: { kind: 'Local' } } }, {
        since: mark,
        timeoutMs: 2500,
        what: 'Lease holder=Local sau Down',
      });
    } catch (_) {
      leaseLocal = null;
    }
  }
  if (!leaseLocal) {
    throw new Error('phím vật lý (tab/down) không làm Local preempt lease — không nhận Lease holder=Local');
  }
  await waitSerial(/# \[UIGW\] lease holder=local seq=\d+\r?\n/, {
    from: serialFrom,
    timeoutMs: 6000,
    what: 'marker # [UIGW] lease holder=local',
  });
  const mark2 = b.events.length;
  sendAction(b, { kind: 'Session', op: { kind: 'RequestWrite' } }, 2103);
  await waitEvent(
    b,
    { kind: 'Rejected', action_id: 2103, reason: { kind: 'NoWriteLease' } },
    { since: mark2, timeoutMs: 5000, what: 'Rejected NoWriteLease sau Local preempt' }
  );
  return (
    `Agent(2) giữ lease (seq ${leaseAgent.ev.seq}); phím Tab/Down native ⇒ Lease actor=Local ` +
    `(seq ${leaseLocal.ev.seq}); serial lease holder=local; Agent RequestWrite#2103 ⇒ NoWriteLease`
  );
}

// Check 6 — scope lấy từ token: Remote(3) RequestWrite ⇒ Forbidden; Agent(2) RequestWrite
// khi Local giữ lease ⇒ NoWriteLease (không phải Forbidden). Chứng minh tách actor/scope.
async function checkTokenScope() {
  if (!roleClients) throw new Error('check 3 chưa nối được 2 WS client');
  const { a, b } = roleClients;
  const markA = a.events.length;
  sendAction(a, { kind: 'Session', op: { kind: 'RequestWrite' } }, 1104);
  await waitEvent(
    a,
    { kind: 'Rejected', action_id: 1104, reason: { kind: 'Forbidden' } },
    { since: markA, timeoutMs: 5000, what: 'Remote(3) RequestWrite ⇒ Forbidden' }
  );
  const markB = b.events.length;
  sendAction(b, { kind: 'Session', op: { kind: 'RequestWrite' } }, 2104);
  await waitEvent(
    b,
    { kind: 'Rejected', action_id: 2104, reason: { kind: 'NoWriteLease' } },
    { since: markB, timeoutMs: 5000, what: 'Agent(2) RequestWrite ⇒ NoWriteLease (Local giữ)' }
  );
  return (
    'Remote(3) RequestWrite#1104 ⇒ Forbidden (scope read-only từ token); ' +
    'Agent(2) RequestWrite#2104 ⇒ NoWriteLease (Local đang giữ lease) — actor/scope tách đúng theo token'
  );
}

async function main() {
  const mon = new Monitor(args.monitor);
  await mon.connect(5000);
  await runCheck(2, checkAuthGate);
  await runCheck(3, checkTwoClients);
  await runCheck(4, () => checkLocalPreempt(mon));
  await runCheck(6, checkTokenScope);
  try {
    if (roleClients) {
      for (const c of [roleClients.a, roleClients.b]) {
        if (c && c.sock) c.sock.close();
      }
    }
  } catch (_) {
    /* ignore */
  }
  mon.close();
  await sleep(100);
  process.exit(failures ? 1 : 0);
}

main().catch((e) => {
  diag('driver lỗi: ' + (e && e.stack ? e.stack : String(e)));
  process.exit(1);
});
