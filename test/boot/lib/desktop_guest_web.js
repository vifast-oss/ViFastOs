#!/usr/bin/env node
// SPDX-License-Identifier: MIT OR Apache-2.0
// **KT-859** — driver cho `test/boot/guest-direct-web.sh`: chứng minh đường sản phẩm Web
// **guest-direct** (không relay/không host state):
//   * host tĩnh chỉ trả `/`, `/config.js`, `/app.js`, `/proto.js`; `/ws`, `/audit` ⇒ 404;
//   * Web lấy endpoint WS guest từ `/config.js` (`window.VIFAST_ENDPOINT`), không dùng
//     `location.host`; 2 tab cùng nhận cây/`seq`/Lease của guest;
//   * tắt host tĩnh sau khi tải trang ⇒ phiên WS trực tiếp vẫn sống (host không nằm trên luồng dữ liệu);
//   * 1 tab đóng rồi nối lại `Attach{last_seq}` nhận delta (không Snapshot), lease không lệch;
//   * Confirm vẫn chỉ Local: Agent gửi Confirm ⇒ Rejected Forbidden, không Remove, không ConfirmRequest tới Web;
//   * query legacy (`/ws?role=local`, `/ws?role=agent`), thiếu token ⇒ 403 trước upgrade.
//
// Không dùng relay `hub`/serial; chỉ fetch host tĩnh + WS thẳng guest qua hostfwd loopback.
'use strict';

const net = require('net');
const path = require('path');

function usage() {
  process.stderr.write(
    'dùng: desktop_guest_web.js --static-url http://127.0.0.1:PORT --static-pid PID --token vf1_… --proto <web/proto.js>\n'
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
if (!args['static-url'] || !args['static-pid'] || !args.token || !args.proto) {
  usage();
  process.exit(2);
}
const P = require(path.resolve(args.proto));
const STATIC = args['static-url'].replace(/\/$/, '');
const STATIC_PID = Number(args['static-pid']);
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const diag = (msg) => console.log('# ' + String(msg).replace(/\r?\n/g, ' '));

function matchVal(actual, spec) {
  if (spec === null || typeof spec !== 'object') return actual === spec;
  if (Array.isArray(spec)) {
    if (!Array.isArray(actual)) return false;
    return spec.every((s, i) => matchVal(actual[i], s));
  }
  if (actual === null || typeof actual !== 'object') return false;
  for (const k of Object.keys(spec)) {
    if (!(k in actual)) return false;
    if (!matchVal(actual[k], spec[k])) return false;
  }
  return true;
}

async function httpText(url) {
  const res = await fetch(url, { signal: AbortSignal.timeout(3000) });
  return { status: res.status, text: await res.text() };
}

function parseConfig(js) {
  const m = /wsUrl:\s*'([^']+)'/.exec(js);
  if (!m) throw new Error('config.js thiếu wsUrl');
  const mode = /mode:\s*'([^']+)'/.exec(js);
  return { wsUrl: m[1], mode: mode ? mode[1] : '' };
}

// ------------------------------------------------------------------ WS client
function applyEvent(state, ev) {
  switch (ev.kind) {
    case 'Snapshot':
      state.seq = ev.seq;
      state.root = ev.root;
      state.nodes = new Map(ev.nodes.map((n) => [n.id, n]));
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

function connectWs(url, timeoutMs) {
  return new Promise((resolve, reject) => {
    let sock;
    try {
      sock = new WebSocket(url, ['vifast-ui', 'vifast-token.' + args.token]);
    } catch (e) {
      reject(e);
      return;
    }
    sock.binaryType = 'arraybuffer';
    const c = { sock, url, events: [], state: { seq: 0, root: 0, nodes: new Map(), lease: null } };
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
    }, timeoutMs || 8000);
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
      if (!bytes) return;
      try {
        const ev = P.decodeEvent(bytes);
        c.events.push(ev);
        applyEvent(c.state, ev);
      } catch (e) {
        diag('frame WS hỏng (bỏ qua): ' + e.message);
      }
    });
    sock.addEventListener('error', () => {
      if (!settled) {
        settled = true;
        clearTimeout(timer);
        reject(new Error('WS error khi mở ' + url));
      }
    });
    sock.addEventListener('close', () => {
      if (!settled) {
        settled = true;
        clearTimeout(timer);
        reject(new Error('WS đóng trước khi mở ' + url));
      }
    });
  });
}

async function waitEvent(c, spec, opts) {
  const o = opts || {};
  const since = o.since === undefined ? 0 : o.since;
  const timeoutMs = o.timeoutMs || 7000;
  const deadline = Date.now() + timeoutMs;
  for (;;) {
    for (let i = since; i < c.events.length; i++) {
      if (matchVal(c.events[i], spec)) return { ev: c.events[i], index: i };
    }
    if (Date.now() >= deadline) {
      throw new Error(`timeout ${timeoutMs}ms chờ ${o.what || JSON.stringify(spec)}`);
    }
    await sleep(25);
  }
}

// Chờ 2 client cùng `seq` và ổn định (guest có thể phát chùm nhiều Upsert cho một action).
async function waitSameSeq(clients, timeoutMs) {
  const deadline = Date.now() + (timeoutMs || 6000);
  let last = -1;
  let stableSince = Date.now();
  for (;;) {
    const seqs = clients.map((c) => c.state.seq);
    const same = seqs.every((s) => s === seqs[0]);
    if (same && seqs[0] !== last) {
      last = seqs[0];
      stableSince = Date.now();
    }
    if (same && Date.now() - stableSince >= 400) return seqs[0];
    if (Date.now() >= deadline) {
      throw new Error(`2 tab lệch seq: ${clients.map((c) => c.state.seq).join('/')}`);
    }
    await sleep(25);
  }
}

function sendAction(c, action, actionId) {
  if (!c.sock || c.sock.readyState !== 1) throw new Error('WS chưa mở');
  c.sock.send(P.encodeEnvelope({ action_id: actionId, expected_version: null, action }));
  return actionId;
}

function findFileNode(c, label) {
  for (const n of c.state.nodes.values()) {
    if (n.role === 'ListItem' && n.label === label) return n;
  }
  return null;
}

function rawHandshake(host, port, pathName, headers) {
  headers = headers || [];
  return new Promise((resolve) => {
    let buf = '';
    let done = false;
    const finish = () => {
      if (done) return;
      done = true;
      try {
        sock.destroy();
      } catch (_) {
        /* ignore */
      }
      resolve(buf);
    };
    const sock = net.createConnection({ host, port });
    const timer = setTimeout(finish, 3000);
    sock.on('connect', () => {
      let req =
        `GET ${pathName} HTTP/1.1\r\nHost: ${host}:${port}\r\nUpgrade: websocket\r\n` +
        'Connection: Upgrade\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\n' +
        'Sec-WebSocket-Version: 13\r\n';
      for (const h of headers) req += h + '\r\n';
      sock.write(req + '\r\n');
    });
    sock.on('data', (d) => {
      buf += d.toString('latin1');
      if (buf.includes('\r\n\r\n')) {
        clearTimeout(timer);
        finish();
      }
    });
    sock.on('error', () => {
      clearTimeout(timer);
      finish();
    });
    sock.on('close', () => {
      clearTimeout(timer);
      finish();
    });
  });
}

// ------------------------------------------------------------------ state giữa các check
const state = { cfg: null, tabA: null, tabB: null, tabB2: null, seqBeforeReconnect: 0, oldTabBClient: -1 };
let failures = 0;
async function runCheck(id, fn) {
  try {
    const detail = await fn();
    console.log(`RESULT ${id} ok ${String(detail).replace(/\r?\n/g, ' ')}`);
  } catch (e) {
    failures++;
    console.log(`RESULT ${id} fail ${String((e && e.stack) || e).replace(/\r?\n/g, ' ')}`);
  }
}

async function check1() {
  const index = await httpText(STATIC + '/');
  if (index.status !== 200 || !index.text.includes('/config.js')) {
    throw new Error(`GET / không phải trang tĩnh có config.js (status=${index.status})`);
  }
  const config = await httpText(STATIC + '/config.js');
  if (config.status !== 200) throw new Error(`GET /config.js status=${config.status}`);
  if (!config.text.includes("mode: 'guest-direct'")) throw new Error('config.js thiếu mode guest-direct');
  const cfg = parseConfig(config.text);
  if (!/^ws:\/\/127\.0\.0\.1:\d+\/ws$/.test(cfg.wsUrl)) {
    throw new Error(`wsUrl phải là loopback guest WS /ws không query: ${cfg.wsUrl}`);
  }
  if (cfg.wsUrl.includes('?') || cfg.wsUrl.includes('role=') || cfg.wsUrl.includes('token')) {
    throw new Error('wsUrl không được có query/role/token (token qua subprotocol khi nối)');
  }
  state.cfg = cfg;

  for (const p of ['/ws', '/ws?role=agent&id=2', '/audit', '/health']) {
    const r = await httpText(STATIC + p);
    if (r.status !== 404) throw new Error(`host tĩnh GET ${p} phải 404, nhận ${r.status}`);
  }
  const app = await httpText(STATIC + '/app.js');
  if (app.status !== 200 || !app.text.includes('VIFAST_ENDPOINT')) {
    throw new Error('GET /app.js phải là renderer guest-direct');
  }
  return `host tĩnh: / + /config.js (ws=${cfg.wsUrl}) + /app.js OK; /ws,/audit,/health ⇒ 404; không relay`;
}

async function check2() {
  const wsUrl = state.cfg.wsUrl;
  const a = await connectWs(wsUrl);
  state.tabA = a;
  const hA = await waitEvent(a, { kind: 'Hello' }, { what: 'Hello A' });
  if (hA.ev.actor.kind !== 'Agent' || hA.ev.actor.id !== 2) {
    throw new Error(`tab A Hello phải Agent(2), nhận ${JSON.stringify(hA.ev.actor)}`);
  }
  sendAction(a, { kind: 'Session', op: { kind: 'Attach', last_seq: null } }, 11);
  await waitEvent(a, { kind: 'Ack', action_id: 11 }, { what: 'Ack Attach A' });
  await waitEvent(a, { kind: 'Snapshot' }, { what: 'Snapshot A' });
  if (!findFileNode(a, 'hello.txt') || !findFileNode(a, 'notes.txt')) {
    throw new Error('Snapshot A thiếu hello.txt/notes.txt (Files guest thật)');
  }

  await sleep(150);
  const b = await connectWs(wsUrl);
  state.tabB = b;
  const hB = await waitEvent(b, { kind: 'Hello' }, { what: 'Hello B' });
  if (hB.ev.actor.kind !== 'Agent' || hB.ev.actor.id !== 2) {
    throw new Error(`tab B Hello phải Agent(2), nhận ${JSON.stringify(hB.ev.actor)}`);
  }
  if (hA.ev.client === hB.ev.client) {
    throw new Error(`2 tab phải có ClientId riêng, cùng ${hA.ev.client}`);
  }
  sendAction(b, { kind: 'Session', op: { kind: 'Attach', last_seq: null } }, 21);
  await waitEvent(b, { kind: 'Ack', action_id: 21 }, { what: 'Ack Attach B' });
  await waitEvent(b, { kind: 'Snapshot' }, { what: 'Snapshot B' });
  if (a.state.seq !== b.state.seq) {
    throw new Error(`2 tab phải cùng seq sau Attach: A=${a.state.seq} B=${b.state.seq}`);
  }
  if (!findFileNode(b, 'hello.txt') || !findFileNode(b, 'notes.txt')) {
    throw new Error('Snapshot B thiếu tệp guest');
  }

  // Tab A xin lease (Agent(2)); Lease phải tới cả 2 tab, chủ là ClientId của A.
  const markA = a.events.length;
  const markB = b.events.length;
  sendAction(a, { kind: 'Session', op: { kind: 'RequestWrite' } }, 12);
  await waitEvent(a, { kind: 'Ack', action_id: 12 }, { since: markA, what: 'Ack RequestWrite A' });
  const leaseA = await waitEvent(
    a,
    { kind: 'Lease', holder: { actor: { kind: 'Agent', id: 2 } } },
    { since: markA, what: 'Lease Agent(2) trên A' }
  );
  if (leaseA.ev.holder.client !== hA.ev.client) {
    throw new Error(`Lease phải do A (client ${hA.ev.client}) giữ, nhận ${leaseA.ev.holder.client}`);
  }
  const leaseB = await waitEvent(
    b,
    { kind: 'Lease', holder: { actor: { kind: 'Agent', id: 2 } } },
    { since: markB, what: 'Lease Agent(2) broadcast tới B' }
  );
  if (leaseB.ev.holder.client !== hA.ev.client) {
    throw new Error(`B thấy Lease client=${leaseB.ev.holder.client}, phải ${hA.ev.client}`);
  }

  // Tab A mở notes.txt: Upsert tới cả 2 tab, cùng seq; Ack chỉ tới A.
  const markA2 = a.events.length;
  const markB2 = b.events.length;
  const notes = findFileNode(a, 'notes.txt');
  sendAction(a, { kind: 'Invoke', node: notes.id, name: 'open', arg: { kind: 'None' } }, 13);
  await waitEvent(a, { kind: 'Ack', action_id: 13 }, { since: markA2, what: 'Ack Invoke A' });
  await waitEvent(a, { kind: 'Upsert' }, { since: markA2, what: 'Upsert trên A' });
  await waitEvent(b, { kind: 'Upsert' }, { since: markB2, what: 'Upsert broadcast trên B' });
  if (a.events.slice(markA2).some((e) => e.kind === 'Ack' && e.action_id === 13) === false) {
    throw new Error('A thiếu Ack Invoke');
  }
  if (b.events.slice(markB2).some((e) => e.kind === 'Ack' && e.action_id === 13)) {
    throw new Error('B nhận Ack Invoke riêng của A');
  }
  const seq = await waitSameSeq([a, b]);
  return (
    `2 tab WS guest-direct (client=${hA.ev.client}/${hB.ev.client}) cùng cây/seq=${seq}; ` +
    'Lease Agent(2) tới cả 2; Upsert broadcast, Ack chỉ tới chủ'
  );
}

async function check3() {
  const a = state.tabA;
  const b = state.tabB;
  if (!a || !b) throw new Error('check 2 chưa có 2 tab');
  try {
    process.kill(STATIC_PID, 'SIGTERM');
  } catch (e) {
    diag('kill static host: ' + e.message);
  }
  let dead = false;
  for (let i = 0; i < 30; i++) {
    try {
      const r = await httpText(STATIC + '/');
      diag(`static host còn trả ${r.status} (lần ${i})`);
    } catch (_) {
      dead = true;
      break;
    }
    await sleep(100);
  }
  if (!dead) throw new Error('host tĩnh không tắt sau SIGTERM');
  if (a.sock.readyState !== 1) throw new Error('phiên WS A chết khi tắt host tĩnh');

  // Sau khi host tĩnh tắt, phiên WS trực tiếp vẫn chạy: action mở hello.txt vẫn tới guest/đến 2 tab.
  const markA = a.events.length;
  const markB = b.events.length;
  const hello = findFileNode(a, 'hello.txt');
  sendAction(a, { kind: 'Invoke', node: hello.id, name: 'open', arg: { kind: 'None' } }, 14);
  await waitEvent(a, { kind: 'Ack', action_id: 14 }, { since: markA, what: 'Ack Invoke A sau tắt host' });
  await waitEvent(a, { kind: 'Upsert' }, { since: markA, what: 'Upsert trên A sau tắt host' });
  await waitEvent(b, { kind: 'Upsert' }, { since: markB, what: 'Upsert trên B sau tắt host' });
  const seq = await waitSameSeq([a, b]);
  return `host tĩnh đã tắt; WS A/B vẫn sống, Invoke open ⇒ Upsert tới 2 tab (seq=${seq}) — host không nằm trên luồng dữ liệu`;
}

async function check4() {
  const a = state.tabA;
  const b = state.tabB;
  if (!a || !b) throw new Error('check 3 chưa có 2 tab');
  const hB = b.events.find((e) => e.kind === 'Hello');
  state.oldTabBClient = hB ? hB.client : -1;
  state.seqBeforeReconnect = b.state.seq;
  b.sock.close();
  await sleep(150);

  // Trong lúc tab B vắng: tab A (đang giữ lease) mở notes.txt ⇒ sinh Upsert mới.
  const markA = a.events.length;
  const notes = findFileNode(a, 'notes.txt');
  sendAction(a, { kind: 'Invoke', node: notes.id, name: 'open', arg: { kind: 'None' } }, 15);
  await waitEvent(a, { kind: 'Ack', action_id: 15 }, { since: markA, what: 'Ack Invoke A khi B vắng' });
  await waitEvent(a, { kind: 'Upsert' }, { since: markA, what: 'Upsert khi B vắng' });
  if (a.state.seq <= state.seqBeforeReconnect) {
    throw new Error('Upsert khi B vắng phải tăng seq');
  }

  // Tab B nối lại cùng endpoint guest-direct, Attach{last_seq=seq cũ} ⇒ delta (không Snapshot).
  const b2 = await connectWs(state.cfg.wsUrl);
  state.tabB2 = b2;
  const hB2 = await waitEvent(b2, { kind: 'Hello' }, { what: 'Hello B2' });
  if (hB2.ev.actor.kind !== 'Agent' || hB2.ev.actor.id !== 2) {
    throw new Error(`B2 Hello phải Agent(2), nhận ${JSON.stringify(hB2.ev.actor)}`);
  }
  if (hB2.ev.client === state.oldTabBClient) {
    throw new Error(`B2 ClientId=${hB2.ev.client} phải mới (B cũ=${state.oldTabBClient})`);
  }
  const markB2 = b2.events.length;
  sendAction(b2, { kind: 'Session', op: { kind: 'Attach', last_seq: state.seqBeforeReconnect } }, 22);
  await waitEvent(b2, { kind: 'Ack', action_id: 22 }, { since: markB2, what: 'Ack Attach B2' });
  await waitEvent(b2, { kind: 'Upsert' }, { since: markB2, what: 'Upsert delta trên B2' });
  if (b2.events.slice(markB2).some((e) => e.kind === 'Snapshot')) {
    throw new Error('B2 Attach last_seq phải nhận delta, không Snapshot');
  }
  const seqAfter = await waitSameSeq([a, b2]);
  if (!findFileNode(b2, 'notes.txt') || !findFileNode(b2, 'hello.txt')) {
    throw new Error('B2 sau delta thiếu tệp (cây lệch)');
  }

  // Lease không lệch: tab A vẫn ghi được ngay (không cần RequestWrite mới), B2 không tự chiếm.
  const markA2 = a.events.length;
  const hello = findFileNode(a, 'hello.txt');
  sendAction(a, { kind: 'Invoke', node: hello.id, name: 'open', arg: { kind: 'None' } }, 16);
  await waitEvent(a, { kind: 'Ack', action_id: 16 }, { since: markA2, what: 'Ack Invoke A giữ lease' });
  const rejectedA = a.events
    .slice(markA2)
    .filter((e) => e.kind === 'Rejected' && e.reason && e.reason.kind === 'NoWriteLease');
  if (rejectedA.length > 0) throw new Error('lease của A bị lệch sau reconnect B2');
  // Cập nhật seq B2 tới sau Upsert của A.
  const seqFinal = await waitSameSeq([a, b2]);
  return (
    `B cũ client=${state.oldTabBClient} đóng; A Upsert trong lúc vắng (seq ${state.seqBeforeReconnect}→${seqAfter}); ` +
    `B2 client=${hB2.ev.client} Attach{last_seq=${state.seqBeforeReconnect}} ⇒ delta không Snapshot, cùng cây (seq=${seqFinal}); lease A giữ nguyên`
  );
}

async function check5() {
  const a = state.tabA;
  const b2 = state.tabB2;
  if (!a || !b2) throw new Error('check 4 chưa có A/B2');
  const hello = findFileNode(a, 'hello.txt');
  if (!hello) throw new Error('không thấy hello.txt');
  const markA = a.events.length;
  sendAction(a, { kind: 'Invoke', node: hello.id, name: 'delete', arg: { kind: 'None' } }, 17);
  const need = await waitEvent(
    a,
    { kind: 'Rejected', action_id: 17, reason: { kind: 'NeedsConfirmation' } },
    { since: markA, what: 'NeedsConfirmation cho delete' }
  );
  const ticket = need.ev.reason.ticket;
  if (!ticket) throw new Error('NeedsConfirmation thiếu ticket');
  // Agent/Web tự duyệt ⇒ Forbidden; Confirm chỉ Local (native).
  const markA2 = a.events.length;
  sendAction(a, { kind: 'Session', op: { kind: 'Confirm', ticket, approve: true } }, 18);
  await waitEvent(
    a,
    { kind: 'Rejected', action_id: 18, reason: { kind: 'Forbidden' } },
    { since: markA2, timeoutMs: 6000, what: 'Rejected Forbidden Confirm từ Agent' }
  );
  await sleep(200);
  if (a.events.slice(markA2).some((e) => e.kind === 'Remove')) {
    throw new Error('delete đã được thực thi dù Confirm bị Forbidden');
  }
  if (!findFileNode(a, 'hello.txt')) throw new Error('hello.txt biến mất sau Confirm bị từ chối');
  for (const c of [a, b2]) {
    if (c.events.some((e) => e.kind === 'ConfirmRequest')) {
      throw new Error('Web/Agent không được nhận ConfirmRequest');
    }
  }
  return `Agent delete ⇒ NeedsConfirmation ticket=${ticket}; Agent Confirm ⇒ Forbidden; không Remove, hello.txt còn, không ConfirmRequest tới Web`;
}

async function check6() {
  if (!state.cfg) throw new Error('chưa có config');
  const u = new URL(state.cfg.wsUrl);
  const cases = [
    ['/ws?role=local&id=1', [], 'legacy ?role=local'],
    ['/ws?role=agent&id=2', [], 'legacy ?role=agent'],
    ['/ws?role=agent&id=2', ['Authorization: Bearer ' + args.token], 'query kể cả có token'],
    ['/ws?token=' + args.token, [], 'token trong query'],
    ['/ws', [], 'thiếu token'],
    ['/ws', ['Authorization: Basic dXNlcjpwYXNz'], 'scheme lạ'],
  ];
  for (const [p, headers, what] of cases) {
    const head = await rawHandshake(u.hostname, Number(u.port), p, headers);
    const line = head.split('\r\n')[0] || '';
    if (!line.includes('403')) throw new Error(`${what}: phải 403 trước upgrade, nhận: ${line}`);
    if (/Sec-WebSocket-Accept/i.test(head) || /101/.test(line)) {
      throw new Error(`${what}: không được Accept: ${head}`);
    }
    await sleep(140);
  }
  return `${cases.length} ca query/legacy/thiếu-token/scheme-sai ⇒ 403 không Accept (Local/token chỉ native+subprotocol)`;
}

async function main() {
  await runCheck(1, check1);
  await runCheck(2, check2);
  await runCheck(3, check3);
  await runCheck(4, check4);
  await runCheck(5, check5);
  await runCheck(6, check6);
  for (const c of [state.tabA, state.tabB, state.tabB2]) {
    try {
      if (c && c.sock) c.sock.close();
    } catch (_) {
      /* ignore */
    }
  }
  await sleep(150);
  diag(`guest-direct-web: ${failures === 0 ? 'OK' : 'FAIL'} failures=${failures}`);
  process.exit(failures ? 1 : 0);
}

main().catch((e) => {
  diag('driver lỗi: ' + (e && e.stack ? e.stack : String(e)));
  process.exit(1);
});
