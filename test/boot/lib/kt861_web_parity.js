#!/usr/bin/env node
// SPDX-License-Identifier: MIT OR Apache-2.0
// **KT-861** — driver cho `test/boot/kt861-web-parity.sh`: Web parity E2E **guest-direct**
// (host chỉ tĩnh; WS thẳng guest qua hostfwd loopback; KHÔNG relay/hub/serial).
//
// Kiểm (in `RESULT <id> ok|fail <chi tiết>`; bash in TAP):
//   1  host-static-guest-direct-no-relay: host tĩnh trả `/`, `/config.js` (mode guest-direct,
//      wsUrl loopback `/ws` không query; token Agent(2) từ Local qua subprotocol), `/app.js`,
//      `/proto.js`; `/ws`, `/audit`, `/health` ⇒ 404.
//   2  two-clients-same-tree-real: 2 Web client (Agent(2), ClientId khác) Attach ⇒ cùng
//      Snapshot/seq/cây; Window Terminal/Files/Processes; Files có tệp thật đã seed; Processes
//      có đúng 3 ListItem `pid=… state=<tên>` (nguồn `PS_REPLY` thật).
//   3  files-real-open-sync: A xin lease (Lease tới cả 2); A Invoke `open notes.txt` ⇒ Ack chỉ
//      tới A + Upsert value `real-notes-content` (đọc `fs.vidl` thật) broadcast tới cả 2.
//   4  processes-real-ps-crosscheck: gõ `ps` thật bằng phím ảo (monitor `sendkey`) → shell in
//      `# shell: ps n=3` + pid; tập pid khớp tập pid Window Processes mà Web thấy.
//   5  processes-refresh-shared: 4 lượt `ps` ⇒ state TCB đổi thật ⇒ cả 2 client nhận Upsert
//      ListItem Processes (nhãn `pid=… state=<tên>` đổi), pid giữ nguyên, cùng cây/seq.
//   6  terminal-real-shared: `echo parity-ok` qua phím ảo → shell thật → cả 2 client nhận
//      Upsert Terminal có `parity-ok`; sau đó A `Invoke run` (`KT-899`) `echo web-run-ok` ⇒
//      Ack + Upsert Terminal cả 2 + shell chạy thật (cùng cây/seq).
//   7  confirm-local-only: A `delete hello.txt` ⇒ NeedsConfirmation(ticket), marker
//      `confirm=pending`; không `ConfirmRequest` tới Web, không Remove, hello.txt còn.
//   8  confirm-agent-forbidden: A gửi `Confirm` ⇒ Rejected Forbidden; phiếu còn, hello.txt còn.
//   9  confirm-native-reject: Esc (native Local) ⇒ `confirm=rejected`; A nhận Rejected(Denied).
//  10  confirm-native-approve: A `delete hello.txt` lần 2 (ticket mới) → Enter (native Local) ⇒
//      `confirm=approved`; A nhận Ack + cả 2 nhận Remove hello.txt; hello.txt biến mất khỏi cây.
//  11  reconnect-delta-no-lease-drift: đóng B, gõ native `echo reconn-ok` (A nhận Upsert),
//      B2 Attach{last_seq=S} ⇒ delta (không Snapshot) chứa Terminal `reconn-ok`, cùng cây;
//      lease A giữ nguyên, A ghi ngay được (không NoWriteLease).
//  12  static-host-off-ws-alive: tắt host tĩnh ⇒ phiên WS A/B2 vẫn sống; A Invoke open notes.txt
//      vẫn Ack + Upsert tới cả 2 (host không nằm trên luồng dữ liệu).
//
// Lưu ý: `KT-899` đã nối `Invoke run` trên Terminal → hàng đợi lệnh của `DesktopBackend` →
// `termsrv_qemu` `TermSrv::push_input`; check 6 chứng minh Web/Agent gõ được lệnh vào shell thật.
// Shell chạy thật bằng phím native vẫn được kiểm trước đó; cây Terminal thật broadcast/Upsert
// tới cả 2 Web client.
'use strict';

const fs = require('fs');
const net = require('net');
const path = require('path');

function usage() {
  process.stderr.write(
    'dùng: kt861_web_parity.js --static-url http://127.0.0.1:PORT --static-pid PID ' +
      '--serial <serial-log> --monitor <hmp-sock> --proto <web/proto.js>\n'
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
if (!args['static-url'] || !args['static-pid'] || !args.serial || !args.monitor || !args.proto) {
  usage();
  process.exit(2);
}
const P = require(path.resolve(args.proto));
const STATIC = args['static-url'].replace(/\/$/, '');
const STATIC_PID = Number(args['static-pid']);
const SERIAL = args.serial;
const MONITOR = args.monitor;
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const diag = (msg) => console.log('# ' + String(msg).replace(/\r?\n/g, ' '));
let TOKEN = '';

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

// ------------------------------------------------------------------ serial log (QEMU stdout)
function serialText() {
  try {
    return fs.readFileSync(SERIAL, 'latin1');
  } catch (_) {
    return '';
  }
}

async function waitSerial(re, opts) {
  const o = opts || {};
  const from = o.from === undefined ? 0 : o.from;
  const timeoutMs = o.timeoutMs || 7000;
  const deadline = Date.now() + timeoutMs;
  for (;;) {
    const text = serialText().slice(from);
    const m = re.exec(text);
    if (m) return { match: m, index: from + m.index };
    if (Date.now() >= deadline) {
      throw new Error(`timeout ${timeoutMs}ms chờ serial ${o.what || re}`);
    }
    await sleep(50);
  }
}

// ------------------------------------------------------------------ monitor HMP (sendkey)
const KEYMAP = {
  ' ': 'spc',
  '-': 'minus',
  '.': 'dot',
  '/': 'slash',
  '\n': 'ret',
};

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
      const timer = setTimeout(() => reject(new Error('monitor connect timeout')), timeoutMs || 5000);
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
      }, timeoutMs || 3000);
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
  async type(text) {
    for (const ch of text) await this.sendkey(KEYMAP[ch] || ch);
  }
  close() {
    try {
      if (this.sock) this.sock.end();
    } catch (_) {
      /* ignore */
    }
  }
}

// ------------------------------------------------------------------ WS client (Web guest-direct)
function applyEvent(st, ev) {
  switch (ev.kind) {
    case 'Snapshot':
      st.seq = ev.seq;
      st.root = ev.root;
      st.nodes = new Map(ev.nodes.map((n) => [n.id, n]));
      break;
    case 'Upsert':
      st.nodes.set(ev.node.id, ev.node);
      if (ev.seq > st.seq) st.seq = ev.seq;
      break;
    case 'Remove':
      st.nodes.delete(ev.id);
      if (ev.seq > st.seq) st.seq = ev.seq;
      break;
    case 'Lease':
      st.lease = ev.holder;
      if (ev.seq > st.seq) st.seq = ev.seq;
      break;
    default:
      break;
  }
}

function connectWs(url, timeoutMs) {
  return new Promise((resolve, reject) => {
    if (!/^ws:\/\/127\.0\.0\.1:\d+\/ws$/.test(url) || !TOKEN) {
      reject(new Error('connectWs cần ws://127.0.0.1:PORT/ws + token (không query)'));
      return;
    }
    let sock;
    try {
      sock = new WebSocket(url, ['vifast-ui', 'vifast-token.' + TOKEN]);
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
      nextAid: 1,
      client: null,
      actor: null,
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
        if (ev.kind === 'Hello') {
          c.client = ev.client;
          c.actor = ev.actor;
        }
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

function sendAction(c, action, expectedVersion) {
  if (!c.sock || c.sock.readyState !== 1) throw new Error('WS chưa mở');
  const actionId = c.nextAid++;
  c.sock.send(
    P.encodeEnvelope({
      action_id: actionId,
      expected_version: expectedVersion === undefined ? null : expectedVersion,
      action,
    })
  );
  return actionId;
}

async function waitEvent(c, spec, opts) {
  return waitPred(c, (ev) => matchVal(ev, spec), opts);
}

async function waitPred(c, pred, opts) {
  const o = opts || {};
  const since = o.since === undefined ? 0 : o.since;
  const timeoutMs = o.timeoutMs || 7000;
  const deadline = Date.now() + timeoutMs;
  for (;;) {
    for (let i = since; i < c.events.length; i++) {
      if (pred(c.events[i], i)) return { ev: c.events[i], index: i };
    }
    if (Date.now() >= deadline) {
      throw new Error(
        `timeout ${timeoutMs}ms chờ ${o.what || 'sự kiện'} (client=${c.client}, seq=${c.state.seq}, ` +
          `events=${c.events.length - since} mới)`
      );
    }
    await sleep(25);
  }
}

// ------------------------------------------------------------------ cây ngữ nghĩa
function textOf(node) {
  return node && node.value && node.value.kind === 'Text' ? node.value.value : '';
}

function treeDigest(c) {
  const nodes = [...c.state.nodes.values()]
    .sort((a, b) => a.id - b.id)
    .map((n) => ({
      id: n.id,
      parent: n.parent,
      role: n.role,
      label: n.label,
      value: n.value,
      actions: n.actions,
      state: n.state,
      children: n.children,
      version: n.version,
    }));
  return JSON.stringify({ root: c.state.root, nodes });
}

function treeDiff(a, b) {
  const ids = new Set([...a.state.nodes.keys(), ...b.state.nodes.keys()]);
  const out = [];
  for (const id of [...ids].sort((x, y) => x - y)) {
    const na = a.state.nodes.get(id);
    const nb = b.state.nodes.get(id);
    if (JSON.stringify(na) === JSON.stringify(nb)) continue;
    const view = (n) =>
      n
        ? JSON.stringify({
            role: n.role,
            label: n.label,
            value: n.value,
            version: n.version,
            state: n.state,
            children: n.children,
          })
        : '∅';
    out.push(`id=${id} A=${view(na)} B=${view(nb)}`);
    if (out.length >= 3) break;
  }
  return out.join(' | ');
}

async function waitTreeSame(a, b, timeoutMs) {
  const o = timeoutMs || 9000;
  const deadline = Date.now() + o;
  let stable = 0;
  for (;;) {
    const sameSeq = a.state.seq === b.state.seq;
    const sameTree = sameSeq && treeDigest(a) === treeDigest(b);
    if (sameTree) {
      stable += 1;
      if (stable >= 8) return a.state.seq;
    } else {
      stable = 0;
    }
    if (Date.now() >= deadline) {
      throw new Error(
        `2 client lệch cây/seq: A=${a.state.seq} B=${b.state.seq} digestEq=${treeDigest(a) === treeDigest(b)} ` +
          `diff: ${treeDiff(a, b)}`
      );
    }
    await sleep(25);
  }
}

async function waitProcesses(c, minCount, timeoutMs) {
  const deadline = Date.now() + (timeoutMs || 9000);
  for (;;) {
    const items = processItems(c);
    const ok =
      items.length >= minCount &&
      items.every((n) =>
        /^pid=\d+ state=(Inactive|Ready|Running|BlockedOnSend|BlockedOnRecv|BlockedOnReply|BlockedOnNotification|BlockedOnAddress|Sleeping|Stopping|Dead)$/.test(
          n.label || ''
        )
      );
    if (ok) return items;
    if (Date.now() >= deadline) {
      throw new Error(
        `timeout chờ Window Processes có ${minCount} ListItem pid/state (nhận ${items.length}, seq=${c.state.seq})`
      );
    }
    await sleep(50);
  }
}

function winByLabel(c, label) {
  for (const n of c.state.nodes.values()) {
    if (n.role === 'Window' && n.label === label) return n;
  }
  return null;
}

function listItems(c, winId) {
  const win = c.state.nodes.get(winId);
  if (!win) return [];
  const out = [];
  for (const cid of win.children) {
    const n = c.state.nodes.get(cid);
    if (n && n.role === 'ListItem') out.push(n);
  }
  return out;
}

function fileNode(c, label) {
  for (const n of listItems(c, state.filesWinId)) {
    if (n.label === label) return n;
  }
  return null;
}

function processItems(c) {
  return listItems(c, state.procWinId);
}

function processPids(c) {
  return processItems(c)
    .map((n) => /^pid=(\d+) state=/.exec(n.label || ''))
    .filter(Boolean)
    .map((m) => Number(m[1]));
}

function findRole(c, role) {
  for (const n of c.state.nodes.values()) {
    if (n.role === role) return n;
  }
  return null;
}

function collectProcChanges(c, mark, init) {
  const cur = new Map(init);
  const out = [];
  for (let i = mark; i < c.events.length; i++) {
    const ev = c.events[i];
    if (
      ev.kind !== 'Upsert' ||
      !ev.node ||
      ev.node.role !== 'ListItem' ||
      ev.node.parent !== state.procWinId ||
      !/^pid=\d+ state=(Inactive|Ready|Running|BlockedOnSend|BlockedOnRecv|BlockedOnReply|BlockedOnNotification|BlockedOnAddress|Sleeping|Stopping|Dead)$/.test(
        ev.node.label || ''
      )
    ) {
      continue;
    }
    if (cur.get(ev.node.id) !== ev.node.label) {
      cur.set(ev.node.id, ev.node.label);
      out.push({ id: ev.node.id, label: ev.node.label, seq: ev.seq });
    }
  }
  return out;
}

// ------------------------------------------------------------------ trạng thái giữa các check
const state = {
  cfg: null,
  tabA: null,
  tabB: null,
  tabB2: null,
  filesWinId: 0,
  procWinId: 0,
  terminalId: 0,
  helloId: 0,
  notesId: 0,
  ticket1: null,
  delAid1: null,
  leaseTouchedByTab: false,
};
let failures = 0;
let mon = null;
let heartbeatTimer = null;

// Giữ heartbeat cho A: lease TTL 15 s tính từ envelope cuối của holder; harness có các pha chờ
// render 5 s + gõ phím nên nếu không heartbeat lease A sẽ hết hạn giữa reconnect/host-off.
function startHeartbeat() {
  if (heartbeatTimer) return;
  heartbeatTimer = setInterval(() => {
    const a = state.tabA;
    if (!a || !a.sock || a.sock.readyState !== 1) return;
    try {
      sendAction(a, { kind: 'Session', op: { kind: 'Heartbeat' } });
    } catch (_) {
      /* ignore */
    }
  }, 3000);
  if (heartbeatTimer.unref) heartbeatTimer.unref();
}

async function openTab() {
  const c = await connectWs(state.cfg.wsUrl);
  const h = await waitEvent(c, { kind: 'Hello' }, { timeoutMs: 7000, what: 'Hello' });
  if (!h.ev.actor || h.ev.actor.kind !== 'Agent' || h.ev.actor.id !== 2) {
    throw new Error(`Hello phải Agent(2), nhận ${JSON.stringify(h.ev.actor)}`);
  }
  c.client = h.ev.client;
  c.actor = h.ev.actor;
  const aid = sendAction(c, { kind: 'Session', op: { kind: 'Attach', last_seq: null } });
  await waitEvent(c, { kind: 'Ack', action_id: aid }, { timeoutMs: 7000, what: 'Ack Attach' });
  await waitEvent(c, { kind: 'Snapshot' }, { timeoutMs: 7000, what: 'Snapshot sau Attach' });
  return c;
}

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
    throw new Error(`wsUrl phải là loopback guest WS /ws không query, nhận ${cfg.wsUrl}`);
  }
  if (cfg.wsUrl.includes('?') || cfg.wsUrl.includes('role=') || cfg.wsUrl.includes('token')) {
    throw new Error('wsUrl không được có query/role/token (token qua subprotocol)');
  }
  state.cfg = cfg;
  for (const p of ['/ws', '/ws?role=agent&id=2', '/audit', '/health']) {
    const r = await httpText(STATIC + p);
    if (r.status !== 404) throw new Error(`host tĩnh GET ${p} phải 404, nhận ${r.status}`);
  }
  const app = await httpText(STATIC + '/app.js');
  if (app.status !== 200 || !app.text.includes('VIFAST_ENDPOINT')) {
    throw new Error('GET /app.js phải là renderer guest-direct (VIFAST_ENDPOINT)');
  }
  const proto = await httpText(STATIC + '/proto.js');
  if (proto.status !== 200 || !proto.text.includes('decodeEvent')) {
    throw new Error('GET /proto.js phải là codec protocol (decodeEvent)');
  }
  diag(`static host: ${STATIC} -> ${cfg.wsUrl} (host tĩnh không có /ws, không state/relay)`);
  return `host tĩnh: / + /config.js (ws=${cfg.wsUrl}) + /app.js + /proto.js; /ws,/audit,/health ⇒ 404; không relay`;
}

async function check2() {
  const a = await openTab();
  const b = await openTab();
  state.tabA = a;
  state.tabB = b;
  if (a.client === b.client) throw new Error(`2 tab phải có ClientId riêng, cùng ${a.client}`);
  const seq = await waitTreeSame(a, b, 9000);
  const filesWin = winByLabel(a, 'Files');
  const procWin = winByLabel(a, 'Processes');
  const termWin = winByLabel(a, 'Terminal');
  if (!filesWin || !procWin || !termWin) {
    throw new Error('Snapshot thiếu Window Terminal/Files/Processes');
  }
  state.filesWinId = filesWin.id;
  state.procWinId = procWin.id;
  const term = findRole(a, 'Terminal');
  if (!term) throw new Error('Snapshot thiếu Role::Terminal');
  state.terminalId = term.id;
  const files = listItems(a, filesWin.id).map((n) => n.label);
  for (const f of ['hello.txt', 'notes.txt', 'z-alpha.txt']) {
    if (!files.includes(f)) throw new Error(`Window Files thiếu ${f} (Files thật từ fs.vidl?)`);
  }
  const hello = fileNode(a, 'hello.txt');
  const notes = fileNode(a, 'notes.txt');
  state.helloId = hello.id;
  state.notesId = notes.id;
  // `refresh_processes` chạy nhịp 1 s sau boot ⇒ chờ cả 2 client nhận đủ 3 ListItem thật
  // (Snapshot đầu tiên có thể còn rỗng — Window Processes dựng rỗng lúc init).
  const procsA = await waitProcesses(a, 3, 10000);
  await waitProcesses(b, 3, 10000);
  const procs = procsA;
  if (procs.length !== 3) {
    throw new Error(`Window Processes phải có 3 ListItem (nguồn PS_REPLY thật), nhận ${procs.length}`);
  }
  await waitTreeSame(a, b, 9000);
  const termText = textOf(term);
  if (!termText.includes('shell>') && !termText.includes('ViFast desktop')) {
    throw new Error(`Terminal value không phải text shell thật: "${termText.slice(0, 80)}"`);
  }
  diag(
    `terminal node id=${term.id} actions=[${(term.actions || []).join(',')}] value="${termText.replace(/\s+/g, ' ').slice(0, 90)}"`
  );
  startHeartbeat();
  return (
    `2 Web client Agent(2) client=${a.client}/${b.client} Attach ⇒ cùng cây/seq=${seq}; ` +
    `Window Terminal/Files/Processes; Files=${files.join(',')}; ` +
    `Processes=3 ListItem pid/state (${procs.map((p) => p.label).join('; ')}); Terminal thật (id=${term.id})`
  );
}

async function check3() {
  const a = state.tabA;
  const b = state.tabB;
  let markA = a.events.length;
  let markB = b.events.length;
  const reqAid = sendAction(a, { kind: 'Session', op: { kind: 'RequestWrite' } });
  await waitEvent(a, { kind: 'Ack', action_id: reqAid }, { since: markA, timeoutMs: 7000, what: 'Ack RequestWrite A' });
  await waitEvent(
    a,
    { kind: 'Lease', holder: { actor: { kind: 'Agent', id: 2 }, client: a.client } },
    { since: markA, timeoutMs: 7000, what: 'Lease Agent(2) chủ A' }
  );
  await waitEvent(
    b,
    { kind: 'Lease', holder: { actor: { kind: 'Agent', id: 2 }, client: a.client } },
    { since: markB, timeoutMs: 7000, what: 'Lease Agent(2) broadcast tới B' }
  );
  const notes = fileNode(a, 'notes.txt');
  if (!notes) throw new Error('không thấy notes.txt');
  markA = a.events.length;
  markB = b.events.length;
  const aid = sendAction(a, { kind: 'Invoke', node: notes.id, name: 'open', arg: { kind: 'None' } });
  await waitEvent(a, { kind: 'Ack', action_id: aid }, { since: markA, timeoutMs: 7000, what: 'Ack Invoke open notes A' });
  const upA = await waitPred(
    a,
    (ev) => ev.kind === 'Upsert' && ev.node.id === notes.id && textOf(ev.node).includes('real-notes-content'),
    { since: markA, timeoutMs: 7000, what: 'Upsert notes.txt (A) chứa nội dung thật' }
  );
  const upB = await waitPred(
    b,
    (ev) => ev.kind === 'Upsert' && ev.node.id === notes.id && textOf(ev.node).includes('real-notes-content'),
    { since: markB, timeoutMs: 7000, what: 'Upsert notes.txt (B) broadcast' }
  );
  if (b.events.slice(markB).some((e) => e.kind === 'Ack' && e.action_id === aid)) {
    throw new Error('B nhận Ack riêng của A');
  }
  const seq = await waitTreeSame(a, b, 9000);
  const bNotes = b.state.nodes.get(notes.id);
  if (textOf(bNotes) !== 'real-notes-content') {
    throw new Error(`B notes.txt value lệch: "${textOf(bNotes)}"`);
  }
  return (
    `Lease Agent(2) chủ client=${a.client} tới cả 2; A Invoke open notes.txt (node=${notes.id}) ⇒ Ack chỉ tới A + ` +
    `Upsert value="real-notes-content" (đọc fs.vidl thật) trên A(seq=${upA.ev.seq}) và B(seq=${upB.ev.seq}); ` +
    `2 client cùng cây/seq=${seq}`
  );
}

function psPidsFromSerial(from) {
  const text = serialText().slice(from);
  const m = /# shell: ps n=(\d+)\r?\n/.exec(text);
  if (!m) return null;
  const n = Number(m[1]);
  const rest = text.slice(m.index + m[0].length);
  const re = /^  pid=(\d+) state=([A-Za-z]+)[^\r\n]*/gm;
  const pids = [];
  let mm;
  let guard = 0;
  while ((mm = re.exec(rest)) !== null && pids.length < n && guard < 64) {
    pids.push(Number(mm[1]));
    guard += 1;
  }
  return { n, pids };
}

async function waitPsPids(from, timeoutMs) {
  const deadline = Date.now() + (timeoutMs || 4000);
  for (;;) {
    const p = psPidsFromSerial(from);
    if (p && p.pids.length === p.n && p.n > 0) return p;
    if (Date.now() >= deadline) throw new Error(`timeout chờ đủ pid dòng shell ps (nhận ${JSON.stringify(p)})`);
    await sleep(50);
  }
}

async function check4() {
  const a = state.tabA;
  const b = state.tabB;
  await waitTreeSame(a, b, 7000);
  const from = serialText().length;
  await mon.type('ps');
  await mon.sendkey('ret');
  await waitSerial(/# shell: ps n=3\r?\n/, { from, timeoutMs: 10000, what: 'shell ps n=3' });
  const parsed = await waitPsPids(from, 4000);
  const seq = await waitTreeSame(a, b, 9000);
  const norm = (arr) => [...arr].sort((x, y) => x - y).join(' ');
  const wsPids = processPids(a);
  if (norm(wsPids) !== norm(parsed.pids)) {
    throw new Error(`pid WS Processes [${norm(wsPids)}] ≠ shell ps thật [${norm(parsed.pids)}]`);
  }
  const procs = processItems(a);
  if (procs.length !== 3) throw new Error(`Processes phải còn 3 mục, nhận ${procs.length}`);
  return (
    `shell ps (phím ảo monitor 'ps') n=${parsed.n} pid=[${norm(parsed.pids)}] = WS Window Processes pid=[${norm(wsPids)}]; ` +
    `3 ListItem pid=… state=<tên>; 2 client cùng cây/seq=${seq}`
  );
}

async function check5() {
  const a = state.tabA;
  const b = state.tabB;
  await waitTreeSame(a, b, 7000);
  const init = new Map(processItems(a).map((n) => [n.id, n.label]));
  const initPids = processPids(a).sort((x, y) => x - y);
  const markA = a.events.length;
  const markB = b.events.length;
  for (let i = 0; i < 4; i++) {
    await mon.type('ps');
    await mon.sendkey('ret');
    await sleep(1300);
  }
  const deadline = Date.now() + 12000;
  let chA = [];
  let chB = [];
  for (;;) {
    chA = collectProcChanges(a, markA, init);
    chB = collectProcChanges(b, markB, init);
    if (chA.length > 0 && chB.length > 0) break;
    if (Date.now() >= deadline) break;
    await sleep(100);
  }
  if (chA.length === 0 || chB.length === 0) {
    throw new Error(`không thấy Upsert ListItem Processes (A=${chA.length}, B=${chB.length})`);
  }
  const seq = await waitTreeSame(a, b, 9000);
  const pidsAfter = processPids(a).sort((x, y) => x - y);
  if (pidsAfter.join(' ') !== initPids.join(' ')) {
    throw new Error(`pid Processes đổi: [${initPids.join(' ')}] → [${pidsAfter.join(' ')}]`);
  }
  for (const p of processItems(a)) {
    if (
      !/^pid=\d+ state=(Inactive|Ready|Running|BlockedOnSend|BlockedOnRecv|BlockedOnReply|BlockedOnNotification|BlockedOnAddress|Sleeping|Stopping|Dead)$/.test(
        p.label || ''
      )
    ) {
      throw new Error(`nhãn Processes sai dạng: ${p.label}`);
    }
  }
  const distinct = [...new Set(chA.map((c) => c.label))];
  return (
    `4 lượt 'ps' (native) ⇒ state TCB đổi thật: A nhận ${chA.length} PROCCHANGE, B nhận ${chB.length}; ` +
    `nhãn đổi (${distinct.join(', ')}); pid giữ [${pidsAfter.join(' ')}]; cùng cây/seq=${seq}`
  );
}

async function check6() {
  const a = state.tabA;
  const b = state.tabB;
  await waitTreeSame(a, b, 7000);
  const from = serialText().length;
  const markA = a.events.length;
  const markB = b.events.length;
  await mon.type('echo parity-ok');
  await mon.sendkey('ret');
  await waitSerial(/# shell: echo parity-ok\r?\n/, { from, timeoutMs: 10000, what: 'shell echo parity-ok' });
  const upA = await waitPred(
    a,
    (ev) => ev.kind === 'Upsert' && ev.node.id === state.terminalId && textOf(ev.node).includes('parity-ok'),
    { since: markA, timeoutMs: 10000, what: 'Upsert Terminal (A) chứa parity-ok' }
  );
  const upB = await waitPred(
    b,
    (ev) => ev.kind === 'Upsert' && ev.node.id === state.terminalId && textOf(ev.node).includes('parity-ok'),
    { since: markB, timeoutMs: 10000, what: 'Upsert Terminal (B) chứa parity-ok' }
  );
  // **KT-899** — Web/Agent `Invoke run` trên Terminal: shell thật nhận lệnh qua `push_input`.
  const runMarkA = a.events.length;
  const runMarkB = b.events.length;
  const runFrom = serialText().length;
  const runAid = sendAction(a, {
    kind: 'Invoke',
    node: state.terminalId,
    name: 'run',
    arg: { kind: 'Text', value: 'echo web-run-ok' },
  });
  await waitEvent(a, { kind: 'Ack', action_id: runAid }, {
    since: runMarkA,
    timeoutMs: 7000,
    what: 'Ack Invoke run Terminal A',
  });
  await waitSerial(/# shell: echo web-run-ok\r?\n/, {
    from: runFrom,
    timeoutMs: 10000,
    what: 'shell echo web-run-ok',
  });
  const runUpA = await waitPred(
    a,
    (ev) =>
      ev.kind === 'Upsert' &&
      ev.node.id === state.terminalId &&
      textOf(ev.node).includes('web-run-ok'),
    { since: runMarkA, timeoutMs: 10000, what: 'Upsert Terminal (A) chứa web-run-ok' }
  );
  const runUpB = await waitPred(
    b,
    (ev) =>
      ev.kind === 'Upsert' &&
      ev.node.id === state.terminalId &&
      textOf(ev.node).includes('web-run-ok'),
    { since: runMarkB, timeoutMs: 10000, what: 'Upsert Terminal (B) chứa web-run-ok' }
  );
  const seq = await waitTreeSame(a, b, 9000);
  const tail = textOf(a.state.nodes.get(state.terminalId)).slice(-140).replace(/\s+/g, ' ');
  return (
    `native 'echo parity-ok'+ret ⇒ shell thật; WS Upsert Terminal (node=${state.terminalId}) tới A seq=${upA.ev.seq} ` +
    `& B seq=${upB.ev.seq}; A Invoke run 'echo web-run-ok' ⇒ Ack + shell chạy thật, Upsert tới A ` +
    `seq=${runUpA.ev.seq} & B seq=${runUpB.ev.seq}; cùng cây/seq=${seq}; terminal tail="${tail}"`
  );
}

async function pressUntilMarker(key, markerRe, from, timeoutMs, what) {
  const deadline = Date.now() + timeoutMs;
  for (;;) {
    await mon.sendkey(key);
    try {
      const r = await waitSerial(markerRe, { from, timeoutMs: 1800, what });
      return r;
    } catch (e) {
      if (Date.now() >= deadline) throw e;
      await sleep(700);
    }
  }
}

async function check7() {
  const a = state.tabA;
  const b = state.tabB;
  await waitTreeSame(a, b, 7000);
  const hello = fileNode(a, 'hello.txt');
  if (!hello) throw new Error('không thấy hello.txt');
  // Chuẩn bị render thật: gõ echo (chưa có phiếu Confirm) rồi gửi delete trong cửa sổ im 3 s.
  // `render_if_quiet` gọi `sync_confirm_from_gateway` ⇒ modal native hiện phiếu của Web.
  const echoFrom = serialText().length;
  const echoMark = a.events.length;
  await mon.type('echo kt861-render-1');
  await mon.sendkey('ret');
  await waitSerial(/# shell: echo kt861-render-1\r?\n/, { from: echoFrom, timeoutMs: 10000, what: 'shell echo render-1' });
  await waitPred(
    a,
    (ev) => ev.kind === 'Upsert' && ev.node.id === state.terminalId && textOf(ev.node).includes('kt861-render-1'),
    { since: echoMark, timeoutMs: 10000, what: 'Upsert Terminal chứa kt861-render-1' }
  );
  const from = serialText().length;
  const markA = a.events.length;
  const markB = b.events.length;
  const aid = sendAction(a, { kind: 'Invoke', node: hello.id, name: 'delete', arg: { kind: 'None' } });
  const rej = await waitEvent(
    a,
    { kind: 'Rejected', action_id: aid, reason: { kind: 'NeedsConfirmation' } },
    { since: markA, timeoutMs: 7000, what: 'NeedsConfirmation delete hello.txt' }
  );
  const ticket = rej.ev.reason.ticket;
  if (!Number.isInteger(ticket)) throw new Error(`ticket không hợp lệ: ${JSON.stringify(rej.ev.reason)}`);
  await waitSerial(new RegExp(`# \\[UIGW\\] confirm=pending ticket=${ticket}\\r?\\n`), {
    from,
    timeoutMs: 7000,
    what: `marker confirm=pending ticket=${ticket}`,
  });
  if (a.events.some((e) => e.kind === 'ConfirmRequest') || b.events.some((e) => e.kind === 'ConfirmRequest')) {
    throw new Error('Web/Agent không được nhận ConfirmRequest');
  }
  if (a.events.slice(markA).some((e) => e.kind === 'Remove' && e.id === hello.id)) {
    throw new Error('A nhận Remove hello.txt trước khi Local duyệt');
  }
  if (b.events.slice(markB).some((e) => e.kind === 'Remove' && e.id === hello.id)) {
    throw new Error('B nhận Remove hello.txt trước khi Local duyệt');
  }
  if (b.events.slice(markB).some((e) => e.kind === 'Rejected' && e.action_id === aid)) {
    throw new Error('B nhận Rejected riêng của A');
  }
  if (!a.state.nodes.has(hello.id) || !b.state.nodes.has(hello.id)) {
    throw new Error('hello.txt biến mất dù chưa duyệt');
  }
  state.ticket1 = ticket;
  state.delAid1 = aid;
  state.helloId = hello.id;
  return (
    `Agent Invoke delete hello.txt (node=${hello.id}) ⇒ Rejected(NeedsConfirmation) ticket=${ticket}; ` +
    `marker confirm=pending; không ConfirmRequest tới 2 Web client; không Remove; hello.txt còn`
  );
}

async function check8() {
  const a = state.tabA;
  if (state.ticket1 === null) throw new Error('thiếu ticket1 (check 7 đỏ)');
  const mark = a.events.length;
  const from = serialText().length;
  const aid = sendAction(a, { kind: 'Session', op: { kind: 'Confirm', ticket: state.ticket1, approve: true } });
  await waitEvent(
    a,
    { kind: 'Rejected', action_id: aid, reason: { kind: 'Forbidden' } },
    { since: mark, timeoutMs: 7000, what: 'Rejected Forbidden Confirm từ Agent' }
  );
  await sleep(250);
  const hello = fileNode(a, 'hello.txt');
  if (!hello) throw new Error('hello.txt bị xoá do Agent tự duyệt Confirm');
  const slice = serialText().slice(from);
  if (new RegExp(`confirm=approved ticket=${state.ticket1}\\b`).test(slice)) {
    throw new Error(`có marker confirm=approved ticket=${state.ticket1} sau khi Agent tự duyệt`);
  }
  return (
    `Agent Confirm(ticket=${state.ticket1}, approve=true) ⇒ Rejected(Forbidden); ticket còn mở; ` +
    `không confirm=approved; hello.txt còn`
  );
}

async function check9() {
  const a = state.tabA;
  const b = state.tabB;
  if (state.ticket1 === null || state.delAid1 === null) throw new Error('thiếu ticket1/aid (check 7 đỏ)');
  // Modal native chỉ được sync khi có render (render_if_quiet sau echo ở check 7).
  await sleep(5200);
  const from = serialText().length;
  const mark = a.events.length;
  await pressUntilMarker(
    'esc',
    new RegExp(`# \\[UIGW\\] confirm=rejected ticket=${state.ticket1}\\r?\\n`),
    from,
    14000,
    `marker confirm=rejected ticket=${state.ticket1}`
  );
  await waitEvent(
    a,
    { kind: 'Rejected', action_id: state.delAid1, reason: { kind: 'Denied' } },
    { since: mark - 1 < 0 ? 0 : mark, timeoutMs: 7000, what: 'Rejected(Denied) cho delete gốc sau Esc' }
  );
  await sleep(250);
  if (!fileNode(a, 'hello.txt') || !fileNode(b, 'hello.txt')) {
    throw new Error('hello.txt mất sau khi Local từ chối');
  }
  if (a.events.slice(mark).some((e) => e.kind === 'Remove' && e.id === state.helloId)) {
    throw new Error('A nhận Remove hello.txt dù Local từ chối');
  }
  const seq = await waitTreeSame(a, b, 7000);
  return (
    `native Esc (Local) ⇒ marker confirm=rejected ticket=${state.ticket1}; A nhận Rejected(Denied) action=${state.delAid1}; ` +
    `hello.txt còn; cùng cây/seq=${seq}`
  );
}

async function focusToTerminalFromFiles() {
  let cur = 'Files';
  for (let i = 0; i < 6 && cur !== 'Terminal'; i++) {
    const from = serialText().length;
    await mon.sendkey('tab');
    const r = await waitSerial(/desktop: focus panel=(.+?) index=\d+\r?\n/, {
      from,
      timeoutMs: 3000,
      what: 'marker focus panel',
    });
    cur = r.match[1];
    diag(`focusToTerminal: tab -> ${cur}`);
    if (cur === 'Files') state.leaseTouchedByTab = true;
  }
  if (cur !== 'Terminal') throw new Error(`không đưa được focus về Terminal (đang ${cur})`);
}

async function check10() {
  const a = state.tabA;
  const b = state.tabB;
  if (state.ticket1 === null) throw new Error('thiếu ticket1 (check 7 đỏ)');
  // Sau Esc, focus native đang ở Files (sync_confirm_from_gateway đặt khi modal hiện) ⇒ về Terminal.
  await focusToTerminalFromFiles();
  // Render kế tiếp: gõ echo (không modal) rồi gửi delete trong cửa sổ im 3 s.
  const echoFrom = serialText().length;
  const echoMark = a.events.length;
  await mon.type('echo kt861-render-2');
  await mon.sendkey('ret');
  await waitSerial(/# shell: echo kt861-render-2\r?\n/, { from: echoFrom, timeoutMs: 10000, what: 'shell echo render-2' });
  await waitPred(
    a,
    (ev) => ev.kind === 'Upsert' && ev.node.id === state.terminalId && textOf(ev.node).includes('kt861-render-2'),
    { since: echoMark, timeoutMs: 10000, what: 'Upsert Terminal chứa kt861-render-2' }
  );
  const hello = fileNode(a, 'hello.txt');
  if (!hello) throw new Error('hello.txt không còn để đề xuất delete lần 2');
  const from = serialText().length;
  const markA = a.events.length;
  const markB = b.events.length;
  const aid = sendAction(a, { kind: 'Invoke', node: hello.id, name: 'delete', arg: { kind: 'None' } });
  const rej = await waitEvent(
    a,
    { kind: 'Rejected', action_id: aid, reason: { kind: 'NeedsConfirmation' } },
    { since: markA, timeoutMs: 7000, what: 'NeedsConfirmation lần 2' }
  );
  const ticket2 = rej.ev.reason.ticket;
  if (ticket2 === state.ticket1) throw new Error(`ticket lần 2 trùng ticket1=${state.ticket1}`);
  await waitSerial(new RegExp(`# \\[UIGW\\] confirm=pending ticket=${ticket2}\\r?\\n`), {
    from,
    timeoutMs: 7000,
    what: `marker confirm=pending ticket=${ticket2}`,
  });
  await sleep(5200);
  await pressUntilMarker(
    'ret',
    new RegExp(`# \\[UIGW\\] confirm=approved ticket=${ticket2}\\r?\\n`),
    from,
    14000,
    `marker confirm=approved ticket=${ticket2}`
  );
  const ack = await waitEvent(a, { kind: 'Ack', action_id: aid }, { since: markA, timeoutMs: 8000, what: 'Ack delete gốc sau khi Local duyệt' });
  const remA = await waitEvent(a, { kind: 'Remove', id: hello.id }, { since: markA, timeoutMs: 8000, what: 'Remove hello.txt (A)' });
  const remB = await waitEvent(b, { kind: 'Remove', id: hello.id }, { since: markB, timeoutMs: 8000, what: 'Remove hello.txt (B)' });
  await sleep(250);
  if (fileNode(a, 'hello.txt') || fileNode(b, 'hello.txt')) throw new Error('hello.txt vẫn còn trong cây sau khi duyệt');
  if (!fileNode(a, 'notes.txt') || !fileNode(b, 'notes.txt')) throw new Error('notes.txt mất ngoài ý muốn');
  const seq = await waitTreeSame(a, b, 9000);
  return (
    `A delete hello.txt lần 2 ⇒ ticket=${ticket2} (khác t1=${state.ticket1}); marker pending; native Enter (Local) ⇒ ` +
    `marker confirm=approved; A nhận Ack(seq=${ack.ev.seq}) + Remove hello=${hello.id} (A/B), hello.txt biến mất khỏi cây; ` +
    `notes.txt còn; cùng cây/seq=${seq}`
  );
}

async function check11() {
  const a = state.tabA;
  const b = state.tabB;
  await waitTreeSame(a, b, 7000);
  await focusToTerminalFromFiles();
  if (state.leaseTouchedByTab) {
    throw new Error(
      'focusToTerminal bắt đầu từ Terminal nên Tab vừa chạm Files (Local chiếm lease); thứ tự focus sai'
    );
  }
  const bOldClient = b.client;
  const S = b.state.seq;
  b.sock.close();
  {
    const deadline = Date.now() + 3000;
    while (b.sock.readyState !== 3 && Date.now() < deadline) await sleep(25);
  }
  await sleep(250);
  // Trong lúc B vắng: native `echo reconn-ok` ⇒ A nhận Upsert Terminal (delta).
  const from = serialText().length;
  const markA = a.events.length;
  await mon.type('echo reconn-ok');
  await mon.sendkey('ret');
  await waitSerial(/# shell: echo reconn-ok\r?\n/, { from, timeoutMs: 10000, what: 'shell echo reconn-ok' });
  const upA = await waitPred(
    a,
    (ev) => ev.kind === 'Upsert' && ev.node.id === state.terminalId && textOf(ev.node).includes('reconn-ok'),
    { since: markA, timeoutMs: 10000, what: 'Upsert Terminal (A) chứa reconn-ok khi B vắng' }
  );
  // B2 nối lại cùng endpoint guest-direct, Attach{last_seq=S} ⇒ phải nhận delta, không Snapshot.
  const b2 = await connectWs(state.cfg.wsUrl);
  state.tabB2 = b2;
  const hB2 = await waitEvent(b2, { kind: 'Hello' }, { timeoutMs: 7000, what: 'Hello B2' });
  if (!hB2.ev.actor || hB2.ev.actor.kind !== 'Agent' || hB2.ev.actor.id !== 2) {
    throw new Error(`B2 Hello phải Agent(2), nhận ${JSON.stringify(hB2.ev.actor)}`);
  }
  if (hB2.ev.client === bOldClient) throw new Error(`B2 ClientId=${hB2.ev.client} phải mới (B cũ=${bOldClient})`);
  b2.client = hB2.ev.client;
  // Cùng "tab" B nối lại: trình duyệt giữ cây đã nhận trong bộ nhớ; seed state B cũ trước khi
  // nhận delta (`Attach{last_seq=S}` chỉ gửi phần thay đổi sau S, không Snapshot toàn cây).
  b2.state = {
    seq: b.state.seq,
    root: b.state.root,
    nodes: new Map(b.state.nodes),
    lease: b.state.lease,
  };
  const markB2 = b2.events.length;
  const aidB = sendAction(b2, { kind: 'Session', op: { kind: 'Attach', last_seq: S } });
  const ackB = await waitEvent(b2, { kind: 'Ack', action_id: aidB }, { since: markB2, timeoutMs: 7000, what: 'Ack Attach B2' });
  const upB2 = await waitPred(
    b2,
    (ev) => ev.kind === 'Upsert' && ev.node.id === state.terminalId && textOf(ev.node).includes('reconn-ok'),
    { since: markB2, timeoutMs: 7000, what: 'Upsert delta Terminal (B2) chứa reconn-ok' }
  );
  if (b2.events.slice(markB2).some((e) => e.kind === 'Snapshot')) {
    throw new Error('B2 Attach{last_seq} nhận Snapshot thay vì delta (EventLog rỗng/thiếu?)');
  }
  const seq = await waitTreeSame(a, b2, 9000);
  // Lease không lệch: A vẫn giữ lease, ghi được ngay (không NoWriteLease).
  if (!a.state.lease || a.state.lease.client !== a.client) {
    throw new Error(`lease A bị lệch sau reconnect B2: ${JSON.stringify(a.state.lease)}`);
  }
  const notes = fileNode(a, 'notes.txt');
  if (!notes) throw new Error('notes.txt không còn');
  const markA2 = a.events.length;
  const markB2b = b2.events.length;
  const aid = sendAction(a, { kind: 'Invoke', node: notes.id, name: 'open', arg: { kind: 'None' } });
  await waitEvent(a, { kind: 'Ack', action_id: aid }, { since: markA2, timeoutMs: 7000, what: 'Ack open notes A sau reconnect' });
  if (a.events.slice(markA2).some((e) => e.kind === 'Rejected' && e.reason && e.reason.kind === 'NoWriteLease')) {
    throw new Error('lease A bị lệch: NoWriteLease sau reconnect');
  }
  await waitPred(
    b2,
    (ev) => ev.kind === 'Upsert' && ev.node.id === notes.id,
    { since: markB2b, timeoutMs: 7000, what: 'Upsert notes.txt tới B2 sau reconnect' }
  );
  const seq2 = await waitTreeSame(a, b2, 9000);
  return (
    `B cũ client=${bOldClient} đóng tại S=${S}; A nhận Upsert Terminal reconn-ok (seq=${upA.ev.seq}); ` +
    `B2 client=${b2.client} Attach{last_seq=${S}} ⇒ Ack(seq=${ackB.ev.seq}) + delta Upsert Terminal (seq=${upB2.ev.seq}), ` +
    `KHÔNG Snapshot; cùng cây/seq=${seq}; lease A (client=${a.client}) giữ nguyên, A open notes.txt ⇒ Ack + Upsert tới B2 ` +
    `(seq=${seq2})`
  );
}

async function check12() {
  const a = state.tabA;
  const b2 = state.tabB2;
  if (!a || !b2) throw new Error('check 11 chưa có A/B2');
  try {
    process.kill(STATIC_PID, 'SIGTERM');
  } catch (e) {
    diag('kill static host: ' + e.message);
  }
  let dead = false;
  for (let i = 0; i < 40; i++) {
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
  if (b2.sock.readyState !== 1) throw new Error('phiên WS B2 chết khi tắt host tĩnh');
  const notes = fileNode(a, 'notes.txt');
  if (!notes) throw new Error('notes.txt không còn');
  const markA = a.events.length;
  const markB = b2.events.length;
  const aid = sendAction(a, { kind: 'Invoke', node: notes.id, name: 'open', arg: { kind: 'None' } });
  await waitEvent(a, { kind: 'Ack', action_id: aid }, { since: markA, timeoutMs: 7000, what: 'Ack open notes sau tắt host' });
  await waitPred(
    a,
    (ev) => ev.kind === 'Upsert' && ev.node.id === notes.id,
    { since: markA, timeoutMs: 7000, what: 'Upsert notes A sau tắt host' }
  );
  await waitPred(
    b2,
    (ev) => ev.kind === 'Upsert' && ev.node.id === notes.id,
    { since: markB, timeoutMs: 7000, what: 'Upsert notes B2 sau tắt host' }
  );
  const seq = await waitTreeSame(a, b2, 9000);
  return (
    `host tĩnh đã tắt; WS A/B2 vẫn mở; A Invoke open notes.txt ⇒ Ack + Upsert tới cả 2 (cùng cây/seq=${seq}) — ` +
    `host không nằm trên luồng dữ liệu (không relay)`
  );
}

async function main() {
  mon = new Monitor(MONITOR);
  await mon.connect(6000);
  // **KT-865b** — token Agent(2) thật từ Local pairing (Alt+P); WS gửi qua subprotocol.
  const from = serialText().length;
  await mon.sendkey('alt-p', 80);
  const m = await waitSerial(
    /# \[LOCAL\] pair mint id=[0-9]+ actor=agent:[0-9]+ profile=[a-z-]+ ttl=[0-9]+ token=(vf1_[0-9a-f]{64})/,
    { from, timeoutMs: 8000, what: 'dòng # [LOCAL] pair mint (Alt+P Agent)' }
  );
  TOKEN = m.match[1];
  diag(`token Agent(2) mint qua Local (${TOKEN.length} B; không in token)`);
  await runCheck(1, check1);
  await runCheck(2, check2);
  await runCheck(3, check3);
  await runCheck(4, check4);
  await runCheck(5, check5);
  await runCheck(6, check6);
  await runCheck(7, check7);
  await runCheck(8, check8);
  await runCheck(9, check9);
  await runCheck(10, check10);
  await runCheck(11, check11);
  await runCheck(12, check12);
  for (const c of [state.tabA, state.tabB, state.tabB2]) {
    try {
      if (c && c.sock) c.sock.close();
    } catch (_) {
      /* ignore */
    }
  }
  try {
    mon.close();
  } catch (_) {
    /* ignore */
  }
  if (heartbeatTimer) clearInterval(heartbeatTimer);
  await sleep(150);
  diag(`kt861-web-parity: ${failures === 0 ? 'OK' : 'FAIL'} failures=${failures}`);
  process.exit(failures ? 1 : 0);
}

main().catch((e) => {
  diag('driver lỗi: ' + (e && e.stack ? e.stack : String(e)));
  process.exit(1);
});
