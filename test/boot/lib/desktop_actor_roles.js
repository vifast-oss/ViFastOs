#!/usr/bin/env node
// SPDX-License-Identifier: MIT OR Apache-2.0
// **`KT-846a`** — driver cho `test/boot/desktop-actor-roles.sh`: relay `hub --desktop-relay`
// (403 trước upgrade cho `role=local`/role lạ/thiếu id; 101 + accept RFC cho
// `remote|agent&id=N`), 2 WS client đồng thời (`?role=remote&id=1`, `?role=agent&id=2`),
// Local console native (phím Tab qua monitor HMP) cướp lease + marker serial.
//
// In ra stdout:
//   `# …`                    chẩn đoán
//   `RESULT <n> ok|fail|skip <chi tiết>` cho check n = 2..5 (bash in TAP; check 1 do bash).
// Exit 0 khi mọi check 2..4 xanh; 1 khi có check đỏ. Check 5 là TAP SKIP có chủ đích:
// guest hiện chỉ có **một** `remote_client` `Agent(1)` nên 2 WS client chưa thấy actor
// Remote(1)/Agent(2) khác nhau — tách actor thật trong guest thuộc `KT-846b` (không bịa xanh).
'use strict';

const fs = require('fs');
const net = require('net');
const path = require('path');

function usage() {
  process.stderr.write(
    'dùng: desktop_actor_roles.js --url ws://HOST:PORT/ws --bind HOST:PORT --serial <serial-log> ' +
      '--monitor <hmp-sock> --proto <web/proto.js> --qemu-pid <pid>\n'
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
function rawHandshake(reqPath, timeoutMs) {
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
      sock.write(
        `GET ${reqPath} HTTP/1.1\r\nHost: ${bindHost}:${bindPort}\r\nUpgrade: websocket\r\n` +
          'Connection: Upgrade\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\n' +
          'Sec-WebSocket-Version: 13\r\n\r\n'
      );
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
function connectWs(url, timeoutMs) {
  return new Promise((resolve, reject) => {
    let sock;
    try {
      sock = new WebSocket(url);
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

// Check 2 — transport relay: chỉ remote|agent&id=N được 101; local/role lạ/thiếu/hỏng bị 403.
async function checkRelayGate() {
  const forbidden = [
    '/ws?role=local',
    '/ws?role=local&id=1',
    '/ws?role=admin&id=3',
    '/ws',
    '/ws?role=remote',
    '/ws?role=agent&id=abc',
    '/ws?role=remote&id=1&role=local',
  ];
  for (const p of forbidden) {
    const resp = await rawHandshake(p, 3000);
    const line = resp.split('\r\n')[0] || '(rỗng)';
    if (!resp.startsWith('HTTP/1.1 403 Forbidden')) throw new Error(`${p}: phải 403, nhận ${line}`);
    if (resp.includes('Sec-WebSocket-Accept')) throw new Error(`${p}: không được nâng cấp WebSocket`);
  }
  const allowed = ['/ws?role=remote&id=1', '/ws?role=agent&id=2'];
  for (const p of allowed) {
    const resp = await rawHandshake(p, 3000);
    const line = resp.split('\r\n')[0] || '(rỗng)';
    if (!resp.startsWith('HTTP/1.1 101 Switching Protocols')) throw new Error(`${p}: phải 101, nhận ${line}`);
    if (!resp.includes('Sec-WebSocket-Accept: ' + ACCEPT)) {
      throw new Error(`${p}: thiếu Sec-WebSocket-Accept RFC 6455 đúng`);
    }
  }
  return `${forbidden.length} đường cấm ⇒ 403 trước upgrade (không Accept); ${allowed.length} đường remote/agent ⇒ 101 + accept RFC`;
}

// Check 3 — 2 WS client đồng thời (?role=remote&id=1, ?role=agent&id=2), cùng thấy Hello/Snapshot
// replay của relay + Attach(Ack). Actor guest hiện vẫn là Agent(1) cho cả hai (giới hạn đã biết).
async function checkTwoClients() {
  const [a, b] = await Promise.all([
    connectWs(args.url + '?role=remote&id=1', 5000),
    connectWs(args.url + '?role=agent&id=2', 5000),
  ]);
  roleClients = { a, b };
  const hA = await waitEvent(a, { kind: 'Hello' }, { timeoutMs: 4000, what: 'Hello replay remote&id=1' });
  const hB = await waitEvent(b, { kind: 'Hello' }, { timeoutMs: 4000, what: 'Hello replay agent&id=2' });
  await waitEvent(a, { kind: 'Snapshot' }, { timeoutMs: 3500, what: 'Snapshot cache client A' });
  await waitEvent(b, { kind: 'Snapshot' }, { timeoutMs: 3500, what: 'Snapshot cache client B' });
  sendAction(a, { kind: 'Session', op: { kind: 'Attach', last_seq: null } }, 1101);
  sendAction(b, { kind: 'Session', op: { kind: 'Attach', last_seq: null } }, 2101);
  await waitEvent(a, { kind: 'Ack', action_id: 1101 }, { timeoutMs: 5000, what: 'Ack Attach A' });
  await waitEvent(b, { kind: 'Ack', action_id: 2101 }, { timeoutMs: 5000, what: 'Ack Attach B' });
  const actorA = JSON.stringify(hA.ev.actor);
  const actorB = JSON.stringify(hB.ev.actor);
  if (hA.ev.actor.kind !== 'Agent' || hB.ev.actor.kind !== 'Agent') {
    diag(`check 3: Hello actor không còn là Agent(1) như giới hạn đã biết: ${actorA}/${actorB}`);
  }
  return (
    `2 WS client đồng thời (remote&id=1, agent&id=2) đều Hello+Snapshot+Attach(Ack); ` +
    `Hello actor hiện tại: A=${actorA} B=${actorB} — guest chỉ có 1 remote_client Agent(1) (giới hạn KT-846b)`
  );
}

// Check 4 — 1 client mạng giữ lease (guest thấy Agent(1)); phím vật lý (Tab) làm Local console
// native cướp lease (Lease holder=Local + marker serial); sau đó client mạng bị NoWriteLease.
async function checkLocalPreempt(mon) {
  if (!roleClients) throw new Error('check 3 chưa nối được 2 WS client');
  const { a } = roleClients;
  const mark0 = a.events.length;
  sendAction(a, { kind: 'Session', op: { kind: 'RequestWrite' } }, 1102);
  await waitEvent(a, { kind: 'Ack', action_id: 1102 }, {
    since: mark0,
    timeoutMs: 5000,
    what: 'Ack RequestWrite client A',
  });
  const leaseAgent = await waitEvent(
    a,
    { kind: 'Lease', holder: { actor: { kind: 'Agent' } } },
    { since: mark0, timeoutMs: 5000, what: 'Lease holder=Agent (guest remote_client)' }
  );
  const serialFrom = serialText().length;
  await sleep(300);
  let leaseLocal = null;
  for (let i = 0; i < 4 && !leaseLocal; i++) {
    const mark = a.events.length;
    await mon.sendkey('tab');
    try {
      leaseLocal = await waitEvent(a, { kind: 'Lease', holder: { actor: { kind: 'Local' } } }, {
        since: mark,
        timeoutMs: 1500,
        what: 'Lease holder=Local sau Tab',
      });
    } catch (_) {
      leaseLocal = null;
    }
  }
  if (!leaseLocal) {
    const mark = a.events.length;
    await mon.sendkey('down');
    try {
      leaseLocal = await waitEvent(a, { kind: 'Lease', holder: { actor: { kind: 'Local' } } }, {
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
  const mark2 = a.events.length;
  sendAction(a, { kind: 'Session', op: { kind: 'RequestWrite' } }, 1103);
  await waitEvent(
    a,
    { kind: 'Rejected', action_id: 1103, reason: { kind: 'NoWriteLease' } },
    { since: mark2, timeoutMs: 5000, what: 'Rejected NoWriteLease sau Local preempt' }
  );
  return (
    `client remote&id=1 giữ lease ⇒ guest Lease actor=${JSON.stringify(leaseAgent.ev.holder.actor)}; ` +
    `phím Tab native ⇒ Lease actor=Local (seq ${leaseAgent.ev.seq}→${leaseLocal.ev.seq}); ` +
    'serial lease holder=local; RequestWrite#1103 ⇒ Rejected(NoWriteLease)'
  );
}

async function main() {
  const mon = new Monitor(args.monitor);
  await mon.connect(5000);
  await runCheck(2, checkRelayGate);
  await runCheck(3, checkTwoClients);
  await runCheck(4, () => checkLocalPreempt(mon));
  emit(
    6,
    'skip',
    'guest chỉ có 1 remote_client Agent(1) — 2 WS client chưa thấy actor Remote(1)/Agent(2) khác nhau; tách actor thật trong guest thuộc KT-846b'
  );
  try {
    if (roleClients) {
      roleClients.a.sock.close();
      roleClients.b.sock.close();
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
