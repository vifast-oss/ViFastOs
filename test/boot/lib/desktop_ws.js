#!/usr/bin/env node
// SPDX-License-Identifier: MIT OR Apache-2.0
// **`KT-831` A4** — driver cho `test/boot/desktop-sync.sh`: WebSocket (relay
// `vifast-uigw hub --desktop-relay`) + monitor HMP (`sendkey`) + serial log.
//
// Không tự mã hoá protocol: dùng `tools/vifast-uigw/web/proto.js` (`encodeEnvelope`,
// `decodeEvent`). Helper này **chỉ** kiểm những gì quan sát được từ WS, serial `# …` và
// trạng thái monitor; **không** kiểm pixel renderer native (xem ghi chú trong
// `desktop-sync.sh`).
//
// In ra stdout:
//   `# …`                chẩn đoán (log lại trong `$LOGDIR/driver.out`)
//   `RESULT <n> ok|fail [chi tiết]` cho check n = 2..15 (bash in TAP `ok N - mô tả`)
// Exit 0 khi mọi check 2..15 xanh; 1 khi có check đỏ.
//
// Dùng:
//   node test/boot/lib/desktop_ws.js --url "ws://127.0.0.1:PORT/ws?role=agent&id=1" --serial SERIAL_LOG \
//     --monitor MONITOR_SOCK --proto tools/vifast-uigw/web/proto.js --qemu-pid PID
'use strict';

const fs = require('fs');
const net = require('net');
const path = require('path');

function usage() {
  process.stderr.write(
    'dùng: desktop_ws.js --url "ws://HOST:PORT/ws?role=agent&id=1" --serial <serial-log> --monitor <hmp-sock> ' +
      '--proto <web/proto.js> --qemu-pid <pid>\n'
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
    if (!a.startsWith('--')) {
      usage();
      process.exit(2);
    }
    if (i + 1 >= argv.length) {
      usage();
      process.exit(2);
    }
    out[a.slice(2)] = argv[++i];
  }
  return out;
}

const args = parseArgs(process.argv.slice(2));
if (!args.url || !args.serial || !args.monitor || !args.proto || !args['qemu-pid']) {
  usage();
  process.exit(2);
}
const P = require(path.resolve(args.proto));
const QEMU_PID = Number(args['qemu-pid']);

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const diag = (msg) => console.log('# ' + String(msg).replace(/\r?\n/g, ' '));

// ------------------------------------------------------------------ khớp mẫu sự kiện
// Partial-match: object con khớp từng khoá; `$contains` cho chuỗi/mảng; `$gt`/`$gte`/`$lt`
// cho số; `$ne` phủ định. Đủ cho các assertion trong script (không phụ thuộc thư viện ngoài).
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
  if (Object.prototype.hasOwnProperty.call(spec, '$gt')) {
    return typeof actual === 'number' && actual > spec.$gt;
  }
  if (Object.prototype.hasOwnProperty.call(spec, '$gte')) {
    return typeof actual === 'number' && actual >= spec.$gte;
  }
  if (Object.prototype.hasOwnProperty.call(spec, '$lt')) {
    return typeof actual === 'number' && actual < spec.$lt;
  }
  if (Object.prototype.hasOwnProperty.call(spec, '$ne')) return !matchVal(actual, spec.$ne);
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

// Chờ regex xuất hiện trong phần serial ghi **sau** `from` (mặc định: độ dài lúc gọi).
// Trả `{match, index}` với `index` tuyệt đối trong chuỗi serial (latin1 ⇒ 1 ký tự = 1 byte).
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

// ------------------------------------------------------------------ WebSocket + mirror
let ws = null;
let connSeq = 0;
const events = []; // { conn, ev }
let decodeErrors = 0;
const state = { nodes: new Map(), seq: 0, root: 0, lease: null };
let nextAid = 1000;

function mirror(ev) {
  switch (ev.kind) {
    case 'Snapshot':
      // Cache replay của relay có thể cũ (seq thấp) — chỉ nhận Snapshot không lùi seq.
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

function onEvent(conn, ev) {
  events.push({ conn, ev });
  mirror(ev);
}

function connect(timeoutMs) {
  return new Promise((resolve, reject) => {
    const conn = ++connSeq;
    let sock;
    try {
      sock = new WebSocket(args.url);
    } catch (e) {
      reject(e);
      return;
    }
    sock.binaryType = 'arraybuffer';
    let settled = false;
    const timer = setTimeout(() => {
      if (settled) return;
      settled = true;
      try {
        sock.close();
      } catch (_) {
        /* ignore */
      }
      reject(new Error('WS open timeout'));
    }, timeoutMs);
    sock.addEventListener('open', () => {
      if (settled) return;
      settled = true;
      clearTimeout(timer);
      ws = sock;
      resolve(conn);
    });
    sock.addEventListener('message', (m) => {
      let bytes = null;
      if (m.data instanceof ArrayBuffer) {
        bytes = new Uint8Array(m.data);
      } else if (ArrayBuffer.isView(m.data)) {
        bytes = new Uint8Array(m.data.buffer, m.data.byteOffset, m.data.byteLength);
      }
      if (!bytes) {
        decodeErrors++;
        return;
      }
      let ev;
      try {
        ev = P.decodeEvent(bytes);
      } catch (e) {
        decodeErrors++;
        diag(`frame WS hỏng (bỏ qua): ${e.message}`);
        return;
      }
      onEvent(conn, ev);
    });
    sock.addEventListener('error', () => {
      if (settled) return;
      settled = true;
      clearTimeout(timer);
      reject(new Error('WS error khi mở'));
    });
    sock.addEventListener('close', () => {
      if (ws === sock) ws = null;
      if (settled) return;
      settled = true;
      clearTimeout(timer);
      reject(new Error('WS đóng trước khi mở'));
    });
  });
}

async function ensureWs() {
  if (ws && ws.readyState === 1) return;
  await connect(6000);
}

function closeWs(timeoutMs) {
  return new Promise((resolve) => {
    const sock = ws;
    if (!sock) {
      resolve();
      return;
    }
    let done = false;
    const finish = () => {
      if (done) return;
      done = true;
      if (ws === sock) ws = null;
      resolve();
    };
    const timer = setTimeout(finish, timeoutMs || 3000);
    sock.addEventListener('close', () => {
      clearTimeout(timer);
      finish();
    });
    try {
      sock.close();
    } catch (_) {
      clearTimeout(timer);
      finish();
    }
  });
}

function sendAction(action, expectedVersion) {
  if (!ws || ws.readyState !== 1) throw new Error('WS chưa mở');
  const action_id = nextAid++;
  const buf = P.encodeEnvelope({
    action_id,
    expected_version: expectedVersion === undefined ? null : expectedVersion,
    action,
  });
  ws.send(buf);
  return action_id;
}

async function waitEvent(spec, opts) {
  const o = opts || {};
  const since = o.since === undefined ? 0 : o.since;
  const timeoutMs = o.timeoutMs || 5000;
  const deadline = Date.now() + timeoutMs;
  for (;;) {
    for (let i = since; i < events.length; i++) {
      if (matchVal(events[i].ev, spec)) {
        return { ev: events[i].ev, index: i, conn: events[i].conn };
      }
    }
    if (Date.now() >= deadline) {
      throw new Error(
        `timeout ${timeoutMs}ms chờ ${o.what || JSON.stringify(spec)} ` +
          `(có ${Math.max(0, events.length - since)} sự kiện mới)`
      );
    }
    await sleep(25);
  }
}

async function waitState(pred, timeoutMs, what) {
  const deadline = Date.now() + timeoutMs;
  for (;;) {
    if (pred()) return;
    if (Date.now() >= deadline) throw new Error(`timeout ${timeoutMs}ms chờ state: ${what}`);
    await sleep(25);
  }
}

function textOf(node) {
  return node && node.value && node.value.kind === 'Text' ? node.value.value : '';
}

function countFiles() {
  const files = state.nodes.get(ctx.filesId);
  if (!files) return 0;
  return files.children.filter((cid) => {
    const n = state.nodes.get(cid);
    return n && n.role === 'ListItem';
  }).length;
}

// Focus hiện tại của native đọc từ marker cuối `# term: desktop: focus panel=… index=0` trong
// serial log. `sync_confirm_from_gateway` có thể đặt focus=Files mà không in marker, nhưng sau
// check 10 (confirm đóng) + check 12 (vòng Tab) marker cuối luôn phản ánh đúng; chưa có marker
// ⇒ trạng thái khởi đầu là Terminal.
function currentFocusFromSerial() {
  const re = /desktop: focus panel=(Terminal|Files|Processes) index=0\r?\n/g;
  let last = null;
  let m;
  const text = serialText();
  while ((m = re.exec(text)) !== null) last = m[1];
  return last || 'Terminal';
}

// Đưa focus về Terminal bằng số Tab **tối thiểu** (tránh tạo thêm `select_file_node` mỗi lần
// đi ngang panel Files — mỗi lần là một write action + audit + 2 Upsert, tốn heap bump 64 KiB).
async function focusToTerminal(mon) {
  for (let attempt = 0; attempt < 5; attempt++) {
    if (currentFocusFromSerial() === 'Terminal') return;
    const from = serialText().length;
    await mon.sendkey('tab');
    try {
      await waitSerial(/desktop: focus panel=(Terminal|Files|Processes) index=0\r?\n/, {
        from,
        timeoutMs: 3000,
        what: 'marker focus panel',
      });
    } catch (e) {
      // Modal Confirm có thể nuốt phím Tab — đóng bằng Esc rồi thử lại.
      await mon.sendkey('esc');
    }
  }
  throw new Error('không đưa được focus về Terminal (vòng Tab)');
}

// ------------------------------------------------------------------ ngữ cảnh các check
const ctx = {
  terminalId: null,
  filesId: null,
  helloId: null,
  notesId: null,
  t1: null,
  t2: null,
  aid6: null,
  aid9: null,
};

function ensureIds() {
  for (const n of state.nodes.values()) {
    if (n.role === 'Terminal' && ctx.terminalId === null) ctx.terminalId = n.id;
    if (n.role === 'Window' && n.label === 'Files') ctx.filesId = n.id;
  }
  if (ctx.filesId === null) return;
  for (const n of state.nodes.values()) {
    if (n.parent !== ctx.filesId || n.role !== 'ListItem') continue;
    if (n.label === 'hello.txt' && ctx.helloId === null) ctx.helloId = n.id;
    if (n.label === 'notes.txt' && ctx.notesId === null) ctx.notesId = n.id;
  }
}

function fileNode(label) {
  for (const n of state.nodes.values()) {
    if (n.role === 'ListItem' && n.label === label && (ctx.filesId === null || n.parent === ctx.filesId)) {
      return n;
    }
  }
  return null;
}

function snapshotHasFixture(snap) {
  if (!snap || !Array.isArray(snap.nodes)) return false;
  const files = snap.nodes.find((n) => n.role === 'Window' && n.label === 'Files');
  if (!files) return false;
  const term = snap.nodes.find((n) => n.role === 'Terminal');
  if (!term) return false;
  const hello = snap.nodes.find((n) => n.role === 'ListItem' && n.label === 'hello.txt');
  const notes = snap.nodes.find((n) => n.role === 'ListItem' && n.label === 'notes.txt');
  // KT-835: tệp thật ngoài fixture cũ — chỉ có khi panel Files đọc `/` thật (seed z-alpha.txt).
  const alpha = snap.nodes.find((n) => n.role === 'ListItem' && n.label === 'z-alpha.txt');
  return (
    !!hello &&
    !!notes &&
    !!alpha &&
    hello.parent === files.id &&
    notes.parent === files.id &&
    alpha.parent === files.id
  );
}

// ------------------------------------------------------------------ 15 checks (2..15); check 16 do shell
// Check 1 (boot sẵn sàng) do `desktop-sync.sh` in; helper bắt đầu từ check 2.

async function check2() {
  if (!ws) throw new Error('chưa nối được WS tới relay');
  const hello = await waitEvent({ kind: 'Hello' }, { since: 0, timeoutMs: 4000, what: 'Hello replay' });
  if (!hello.ev.actor || hello.ev.actor.kind !== 'Agent') {
    throw new Error('Hello replay không phải Actor::Agent: ' + JSON.stringify(hello.ev.actor));
  }
  // Snapshot cache của relay (guest push lúc boot) phải tới **không cần** gửi gì.
  const replay = await waitEvent(
    { kind: 'Snapshot' },
    { since: 0, timeoutMs: 3000, what: 'Snapshot cache relay sau khi nối WS' }
  );
  if (!snapshotHasFixture(replay.ev)) {
    throw new Error('Snapshot cache relay thiếu panel Terminal/Files hoặc hello.txt/notes.txt/z-alpha.txt (Files thật?)');
  }
  // Gửi tiếp Attach { last_seq: None } → guest trả Snapshot tươi.
  const mark = events.length;
  const aid = sendAction({ kind: 'Session', op: { kind: 'Attach', last_seq: null } });
  await waitEvent({ kind: 'Ack', action_id: aid }, { since: mark, timeoutMs: 5000, what: 'Ack Attach' });
  const fresh = await waitEvent(
    { kind: 'Snapshot' },
    { since: mark, timeoutMs: 5000, what: 'Snapshot tươi từ guest sau Attach' }
  );
  if (!snapshotHasFixture(fresh.ev)) {
    throw new Error('Snapshot tươi thiếu panel Terminal/Files hoặc hello.txt/notes.txt/z-alpha.txt (Files thật?)');
  }
  ensureIds();
  const files = fresh.ev.nodes.find((n) => n.role === 'Window' && n.label === 'Files');
  ctx.filesId = files.id;
  ctx.terminalId = fresh.ev.nodes.find((n) => n.role === 'Terminal').id;
  ctx.helloId = fresh.ev.nodes.find((n) => n.role === 'ListItem' && n.label === 'hello.txt').id;
  ctx.notesId = fresh.ev.nodes.find((n) => n.role === 'ListItem' && n.label === 'notes.txt').id;
  return (
    `Hello client=${hello.ev.client} actor=Agent; cache Snapshot seq=${replay.ev.seq} ` +
    `${replay.ev.nodes.length} nút; Attach(None) → Snapshot seq=${fresh.ev.seq} ` +
    `${fresh.ev.nodes.length} nút (hello=${ctx.helloId} notes=${ctx.notesId})`
  );
}

async function check3() {
  await ensureWs();
  ensureIds();
  const notes = fileNode('notes.txt');
  if (!notes) throw new Error('không thấy notes.txt trong state');
  const versionBefore = notes.version;
  const mark = events.length;
  const aid = sendAction({ kind: 'Invoke', node: notes.id, name: 'open', arg: { kind: 'None' } });
  await waitEvent(
    { kind: 'Rejected', action_id: aid, reason: { kind: 'NoWriteLease' } },
    { since: mark, timeoutMs: 5000, what: 'Rejected NoWriteLease (chưa xin lease)' }
  );
  await sleep(200);
  const after = state.nodes.get(notes.id);
  if (!after) throw new Error('notes.txt biến mất sau khi bị reject');
  if (after.version !== versionBefore) {
    throw new Error(`version notes.txt đổi ${versionBefore} → ${after.version} dù bị reject`);
  }
  for (let i = mark; i < events.length; i++) {
    const ev = events[i].ev;
    if (ev.kind === 'Upsert' && ev.node.id === notes.id) {
      throw new Error('có Upsert cho notes.txt dù bị reject');
    }
    if (ev.kind === 'Remove' && ev.id === notes.id) throw new Error('có Remove notes.txt dù bị reject');
  }
  return `action=${aid} (Invoke open notes.txt) → Rejected(NoWriteLease); version=${versionBefore} không đổi`;
}

async function check4() {
  await ensureWs();
  const serialFrom = serialText().length;
  const mark = events.length;
  const aid = sendAction({ kind: 'Session', op: { kind: 'RequestWrite' } });
  await waitEvent({ kind: 'Ack', action_id: aid }, { since: mark, timeoutMs: 5000, what: 'Ack RequestWrite' });
  const lease = await waitEvent(
    { kind: 'Lease', holder: { actor: { kind: 'Agent' } } },
    { since: mark, timeoutMs: 5000, what: 'Lease holder=Agent' }
  );
  await waitSerial(/# \[UIGW\] lease holder=agent seq=\d+\r?\n/, {
    from: serialFrom,
    timeoutMs: 6000,
    what: 'marker # [UIGW] lease holder=agent',
  });
  return `action=${aid} RequestWrite → Ack + Lease seq=${lease.ev.seq} holder=Agent(${lease.ev.holder.client}); serial lease holder=agent`;
}

async function check5() {
  await ensureWs();
  ensureIds();
  const notes = fileNode('notes.txt');
  if (!notes) throw new Error('không thấy notes.txt trong state');
  // Vị trí của notes.txt trong danh sách Items của panel Files (hello.txt đang đứng trước).
  const files = state.nodes.get(ctx.filesId);
  const items = files
    ? files.children
        .map((cid) => state.nodes.get(cid))
        .filter((n) => n && n.role === 'ListItem')
    : [];
  const notesIndex = items.findIndex((n) => n.id === notes.id);
  const serialFrom = serialText().length;
  const mark = events.length;
  const aid = sendAction({ kind: 'Invoke', node: notes.id, name: 'open', arg: { kind: 'None' } });
  await waitEvent({ kind: 'Ack', action_id: aid }, { since: mark, timeoutMs: 5000, what: 'Ack open notes' });
  const upNotes = await waitEvent(
    { kind: 'Upsert', node: { id: notes.id } },
    { since: mark, timeoutMs: 5000, what: 'Upsert notes.txt' }
  );
  await waitState(
    () => {
      const n = state.nodes.get(notes.id);
      return !!n && (n.state & 4) !== 0;
    },
    5000,
    'notes.txt SELECTED (bit 4)'
  );
  // KT-835: `open` phải đọc nội dung THẬT từ fs.vidl (không phải value fixture `notes`).
  const notesText = textOf(state.nodes.get(notes.id));
  if (notesText !== 'real-notes-content') {
    throw new Error(
      `notes.txt value=${JSON.stringify(notesText)} != "real-notes-content" — panel Files chưa đọc nội dung thật`
    );
  }
  // Native phản ánh trạng thái selection từ cây gateway (marker `[UIGW] native sel=<i>`).
  // Không kiểm pixel renderer — chỉ kiểm native-state mirror tất định này.
  let nativeSel = null;
  try {
    const r = await waitSerial(/# \[UIGW\] native sel=(\d+)\r?\n/, {
      from: serialFrom,
      timeoutMs: 4000,
      what: 'marker # [UIGW] native sel=<i>',
    });
    nativeSel = Number(r.match[1]);
  } catch (_) {
    nativeSel = null;
  }
  if (nativeSel === null) {
    throw new Error('không thấy marker # [UIGW] native sel=<i> (native chưa đồng bộ selection từ gateway)');
  }
  if (nativeSel !== notesIndex) {
    throw new Error(`native sel=${nativeSel} != vị trí notes.txt (${notesIndex}) trong Files`);
  }
  return (
    `action=${aid} → Ack + Upsert notes=${notes.id} (seq=${upNotes.ev.seq}) state SELECTED; ` +
    `value="real-notes-content" (đọc thật); native sel=${nativeSel} ` +
    '(native mirror từ cây gateway — KHÔNG kiểm pixel renderer)'
  );
}

async function check6() {
  await ensureWs();
  ensureIds();
  const hello = fileNode('hello.txt');
  if (!hello) throw new Error('không thấy hello.txt trong state');
  const serialFrom = serialText().length;
  const mark = events.length;
  const aid = sendAction({ kind: 'Invoke', node: hello.id, name: 'delete', arg: { kind: 'None' } });
  const rej = await waitEvent(
    { kind: 'Rejected', action_id: aid, reason: { kind: 'NeedsConfirmation' } },
    { since: mark, timeoutMs: 5000, what: 'Rejected NeedsConfirmation(delete hello.txt)' }
  );
  const ticket = rej.ev.reason.ticket;
  if (typeof ticket !== 'number') throw new Error('reason.ticket không phải số: ' + JSON.stringify(rej.ev.reason));
  ctx.t1 = ticket;
  ctx.aid6 = aid;
  await waitSerial(new RegExp(`# \\[UIGW\\] confirm=pending ticket=${ticket}\\r?\\n`), {
    from: serialFrom,
    timeoutMs: 6000,
    what: `marker # [UIGW] confirm=pending ticket=${ticket}`,
  });
  await sleep(200);
  if (!state.nodes.has(hello.id)) throw new Error('hello.txt đã bị xoá dù chưa được Local duyệt');
  for (let i = mark; i < events.length; i++) {
    const ev = events[i].ev;
    if (ev.kind === 'Remove' && ev.id === hello.id) throw new Error('có Remove hello.txt trước khi duyệt');
  }
  return `action=${aid} delete hello.txt → Rejected(NeedsConfirmation) ticket=${ticket}; pending marker ok; hello.txt vẫn còn`;
}

async function check7() {
  await ensureWs();
  if (ctx.t1 === null) throw new Error('thiếu ticket t1 (check 6 đỏ)');
  const serialFrom = serialText().length;
  const mark = events.length;
  const aid = sendAction({ kind: 'Session', op: { kind: 'Confirm', ticket: ctx.t1, approve: true } });
  await waitEvent(
    { kind: 'Rejected', action_id: aid, reason: { kind: 'Forbidden' } },
    { since: mark, timeoutMs: 5000, what: 'Rejected Forbidden (Agent tự duyệt Confirm)' }
  );
  await sleep(250);
  if (!state.nodes.has(ctx.helloId)) throw new Error('hello.txt bị xoá do Agent tự duyệt Confirm!');
  for (let i = mark; i < events.length; i++) {
    const ev = events[i].ev;
    if (ev.kind === 'Remove' && ev.id === ctx.helloId) throw new Error('có Remove hello.txt sau khi tự duyệt');
  }
  const slice = serialText().slice(serialFrom);
  if (new RegExp(`confirm=approved ticket=${ctx.t1}\\b`).test(slice)) {
    throw new Error(`có marker confirm=approved ticket=${ctx.t1} sau khi Agent tự duyệt`);
  }
  return `action=${aid} Confirm(ticket=${ctx.t1}, approve=true) từ Agent → Rejected(Forbidden); ticket=${ctx.t1} vẫn mở; hello.txt còn`;
}

async function check8() {
  await ensureWs();
  if (ctx.t1 === null || ctx.aid6 === null) throw new Error('thiếu t1/aid6 (check 6 đỏ)');
  const serialFrom = serialText().length;
  const mark = events.length;
  await mon.sendkey('esc');
  await waitEvent(
    { kind: 'Rejected', action_id: ctx.aid6, reason: { kind: 'Denied' } },
    { since: mark, timeoutMs: 6000, what: 'Rejected(Denied) cho delete gốc sau Esc' }
  );
  await waitSerial(new RegExp(`# \\[UIGW\\] confirm=rejected ticket=${ctx.t1}\\r?\\n`), {
    from: serialFrom,
    timeoutMs: 6000,
    what: `marker # [UIGW] confirm=rejected ticket=${ctx.t1}`,
  });
  await sleep(200);
  if (!state.nodes.has(ctx.helloId)) throw new Error('hello.txt mất sau khi Local từ chối');
  for (let i = mark; i < events.length; i++) {
    const ev = events[i].ev;
    if (ev.kind === 'Remove' && ev.id === ctx.helloId) throw new Error('có Remove hello.txt dù Local từ chối');
  }
  return `sendkey esc → serial confirm=rejected ticket=${ctx.t1}; WS Rejected(Denied) action=${ctx.aid6}; hello.txt còn`;
}

async function check9() {
  await ensureWs();
  ensureIds();
  if (ctx.t1 === null) throw new Error('thiếu t1 (check 6 đỏ)');
  if (!state.nodes.has(ctx.helloId)) throw new Error('hello.txt không còn để đề xuất delete lần 2');
  const serialFrom = serialText().length;
  const mark = events.length;
  const aid = sendAction({ kind: 'Invoke', node: ctx.helloId, name: 'delete', arg: { kind: 'None' } });
  const rej = await waitEvent(
    { kind: 'Rejected', action_id: aid, reason: { kind: 'NeedsConfirmation' } },
    { since: mark, timeoutMs: 5000, what: 'Rejected NeedsConfirmation lần 2' }
  );
  const ticket = rej.ev.reason.ticket;
  if (typeof ticket !== 'number') throw new Error('reason.ticket lần 2 không phải số');
  if (ticket === ctx.t1) throw new Error(`ticket lần 2 trùng t1=${ctx.t1}`);
  ctx.t2 = ticket;
  ctx.aid9 = aid;
  await waitSerial(new RegExp(`# \\[UIGW\\] confirm=pending ticket=${ticket}\\r?\\n`), {
    from: serialFrom,
    timeoutMs: 6000,
    what: `marker # [UIGW] confirm=pending ticket=${ticket}`,
  });
  await sleep(250);
  if (!state.nodes.has(ctx.helloId)) throw new Error('hello.txt mất khi mới pending lần 2');
  return `action=${aid} delete hello.txt lần 2 → ticket=${ticket} (khác t1=${ctx.t1}); pending marker ok`;
}

async function check10() {
  await ensureWs();
  if (ctx.t2 === null || ctx.aid9 === null) throw new Error('thiếu t2/aid9 (check 9 đỏ)');
  await sleep(150);
  const serialFrom = serialText().length;
  const mark = events.length;
  await mon.sendkey('ret');
  await waitEvent(
    { kind: 'Remove', id: ctx.helloId },
    { since: mark, timeoutMs: 6000, what: 'Remove hello.txt sau khi Local duyệt' }
  );
  await waitEvent(
    { kind: 'Ack', action_id: ctx.aid9 },
    { since: mark, timeoutMs: 6000, what: 'Ack delete gốc sau khi Local duyệt' }
  );
  await waitSerial(new RegExp(`# \\[UIGW\\] confirm=approved ticket=${ctx.t2}\\r?\\n`), {
    from: serialFrom,
    timeoutMs: 6000,
    what: `marker # [UIGW] confirm=approved ticket=${ctx.t2}`,
  });
  await sleep(150);
  if (state.nodes.has(ctx.helloId)) throw new Error('state vẫn còn hello.txt sau khi Local duyệt');
  return `sendkey ret (Agent vẫn giữ lease) → serial confirm=approved ticket=${ctx.t2}; WS Remove hello=${ctx.helloId} + Ack action=${ctx.aid9}`;
}

async function check11() {
  if (ctx.t1 === null || ctx.t2 === null) throw new Error('thiếu t1/t2 để kiểm audit chain');
  const patterns = [
    /# \[UIGW\] audit seq=\d+ actor=agent op=action decision=deny reason=no_write_lease ticket=-\r?\n/,
    /# \[UIGW\] audit seq=\d+ actor=agent op=req_write decision=allow reason=\S+ ticket=-\r?\n/,
    /# \[UIGW\] audit seq=\d+ actor=agent op=confirm decision=deny reason=\S+ ticket=-\r?\n/,
    new RegExp(`# \\[UIGW\\] audit seq=\\d+ actor=local op=confirm decision=rejected reason=\\S+ ticket=${ctx.t1}\\r?\\n`),
    new RegExp(`# \\[UIGW\\] audit seq=\\d+ actor=local op=confirm decision=approved reason=\\S+ ticket=${ctx.t2}\\r?\\n`),
  ];
  const labels = [
    'agent op=action deny reason=no_write_lease',
    'agent op=req_write allow',
    'agent op=confirm deny (tự duyệt)',
    `local op=confirm rejected ticket=${ctx.t1}`,
    `local op=confirm approved ticket=${ctx.t2}`,
  ];
  const deadline = Date.now() + 6000;
  let lastReport = [];
  for (;;) {
    const text = serialText();
    let pos = 0;
    let ok = true;
    const report = [];
    for (let i = 0; i < patterns.length; i++) {
      const m = text.slice(pos).match(patterns[i]);
      if (!m) {
        ok = false;
        report.push(`thiếu #${i + 1} (${labels[i]})`);
        break;
      }
      pos += m.index + m[0].length;
      report.push(`#${i + 1}@${pos}`);
    }
    if (ok) return `đủ 5 marker # [UIGW] audit đúng thứ tự (${report.join(', ')})`;
    lastReport = report;
    if (Date.now() >= deadline) throw new Error(`audit chain thiếu: ${report.join('; ')}`);
    await sleep(100);
  }
}

async function check12() {
  await ensureWs();
  const serialFrom = serialText().length;
  let leaseEv = null;
  // Local preempt chỉ xảy ra khi phím vật lý chạm đường ghi: `FocusChanged{to: Files}` gọi
  // `select_file_node` (write) ⇒ `ensure_local_lease()`. Vòng tối đa 4 Tab để chắc chắn đi
  // qua Files (focus sau check 10 đang ở Files; 3 Tab sẽ về lại Files).
  for (let i = 0; i < 4 && !leaseEv; i++) {
    const mark = events.length;
    await mon.sendkey('tab');
    try {
      leaseEv = await waitEvent(
        { kind: 'Lease', holder: { actor: { kind: 'Local' } } },
        { since: mark, timeoutMs: 1200, what: 'Lease holder=Local sau Tab' }
      );
    } catch (_) {
      leaseEv = null;
    }
  }
  if (!leaseEv) {
    // Dự phòng theo kế hoạch: `down` trong panel Files (chỉ có tác dụng khi focus Files).
    const mark = events.length;
    await mon.sendkey('down');
    try {
      leaseEv = await waitEvent(
        { kind: 'Lease', holder: { actor: { kind: 'Local' } } },
        { since: mark, timeoutMs: 1500, what: 'Lease holder=Local sau down' }
      );
    } catch (_) {
      leaseEv = null;
    }
  }
  if (!leaseEv) throw new Error('sendkey tab/down không làm Local preempt lease (không nhận Lease holder=Local)');
  await waitSerial(/# \[UIGW\] lease holder=local seq=\d+\r?\n/, {
    from: serialFrom,
    timeoutMs: 6000,
    what: 'marker # [UIGW] lease holder=local',
  });
  await ensureWs();
  ensureIds();
  const notes = fileNode('notes.txt');
  if (!notes) throw new Error('không thấy notes.txt để thử ghi sau preempt');
  const mark = events.length;
  const aid = sendAction({ kind: 'Invoke', node: notes.id, name: 'open', arg: { kind: 'None' } });
  await waitEvent(
    { kind: 'Rejected', action_id: aid, reason: { kind: 'NoWriteLease' } },
    { since: mark, timeoutMs: 5000, what: 'Rejected NoWriteLease sau khi Local giành lease' }
  );
  return `phím vật lý → Lease seq=${leaseEv.ev.seq} holder=Local(client=${leaseEv.ev.holder.client}); serial lease holder=local; WS action=${aid} → Rejected(NoWriteLease)`;
}

async function check13() {
  await ensureWs();
  await focusToTerminal(mon);
  const serialFrom = serialText().length;
  const mark = events.length;
  await mon.type('echo sync-ok\n');
  await waitSerial(/# shell: echo sync-ok\r?\n/, {
    from: serialFrom,
    timeoutMs: 10000,
    what: 'shell in "# shell: echo sync-ok"',
  });
  const up = await waitEvent(
    { kind: 'Upsert', node: { role: 'Terminal', value: { kind: 'Text', value: { $contains: 'sync-ok' } } } },
    { since: mark, timeoutMs: 6000, what: 'Event::Upsert Terminal chứa "sync-ok"' }
  );
  return `gõ native "echo sync-ok"+ret → shell echo; WS nhận Upsert (không phải Snapshot) seq=${up.ev.seq} node Terminal chứa "sync-ok"`;
}

async function check14() {
  await ensureWs();
  await focusToTerminal(mon);
  // S = seq cuối client đã thấy (state mirror của kết nối hiện tại) — đúng nghĩa last_seq
  // client lưu trước khi đóng. Không gửi thêm Attach(None): tránh một Snapshot nữa tốn heap
  // bump 64 KiB (check 2 đã kiểm đường Attach(None) rồi).
  const S = state.seq;
  await closeWs();
  diag(`check 14: đóng WS, last_seq S=${S}`);
  const serialFrom = serialText().length;
  await mon.type('echo reconn-ok\n');
  const r = await waitSerial(/# shell: echo reconn-ok\r?\n/, {
    from: serialFrom,
    timeoutMs: 10000,
    what: 'shell in "# shell: echo reconn-ok"',
  });
  // Output đi qua `put` → `mirror` → gom `term_dirty` → flush sau khi dòng serial đóng (prompt).
  // WS đang đóng nên tín hiệu "gateway đã flush" là marker `stats` kế tiếp (emit ở cuối
  // `flush_gateway_out`, sau khi drain khung); nếu không thấy thì chờ ngắn rồi nối lại.
  let flushedSeen = false;
  try {
    await waitSerial(/# \[UIGW\] stats audit=\d+ seq=\d+ heap=\d+\/\d+\r?\n/, {
      from: r.index,
      timeoutMs: 4000,
      what: 'marker stats sau khi flush terminal "reconn-ok" (trước khi nối lại WS)',
    });
    flushedSeen = true;
  } catch (_) {
    flushedSeen = false;
  }
  await sleep(250);
  const markOpen = events.length;
  await connect(6000);
  try {
    await waitEvent({ kind: 'Hello' }, { since: markOpen, timeoutMs: 3000, what: 'Hello replay sau reconnect' });
  } catch (e) {
    diag('check 14: không thấy Hello replay: ' + e.message);
  }
  try {
    await waitEvent(
      { kind: 'Snapshot' },
      { since: markOpen, timeoutMs: 1500, what: 'Snapshot cache relay sau reconnect' }
    );
  } catch (e) {
    diag('check 14: relay không replay Snapshot cache: ' + e.message);
  }
  await sleep(100);
  const mark = events.length;
  const aidB = sendAction({ kind: 'Session', op: { kind: 'Attach', last_seq: S } });
  const up = await waitEvent(
    {
      kind: 'Upsert',
      seq: { $gt: S },
      node: { role: 'Terminal', value: { kind: 'Text', value: { $contains: 'reconn-ok' } } },
    },
    { since: mark, timeoutMs: 8000, what: `Upsert delta seq>${S} Terminal chứa "reconn-ok"` }
  );
  await waitEvent({ kind: 'Ack', action_id: aidB }, { since: mark, timeoutMs: 8000, what: 'Ack Attach(last_seq=S)' });
  await sleep(150);
  const badSnaps = events
    .slice(mark)
    .filter((e) => e.ev.kind === 'Snapshot' && e.ev.seq > S);
  if (badSnaps.length > 0) {
    throw new Error('guest trả Snapshot mới thay vì delta khi Attach { last_seq: Some(S) }');
  }
  return `đóng WS tại S=${S}; gõ native "echo reconn-ok" (flush thấy=${flushedSeen}); mở WS mới + Attach(last_seq=${S}) → Upsert seq=${up.ev.seq}>S chứa "reconn-ok" (resume từ EventLog, không Snapshot)`;
}

async function check15() {
  await ensureWs();
  await focusToTerminal(mon);
  let h20Pos = 0;
  try {
    for (let i = 1; i <= 20; i++) {
      const tag = 'h' + String(i).padStart(2, '0');
      const cmd = 'echo ' + tag;
      const serialFrom = serialText().length;
      const mark = events.length;
      await mon.type(cmd + '\n');
      const r = await waitSerial(new RegExp(`# shell: echo ${tag}\\r?\\n`), {
        from: serialFrom,
        timeoutMs: 10000,
        what: `shell in "# shell: echo ${tag}"`,
      });
      if (i === 20) h20Pos = r.index;
      await waitEvent(
        { kind: 'Upsert', node: { role: 'Terminal', value: { kind: 'Text', value: { $contains: tag } } } },
        { since: mark, timeoutMs: 6000, what: `Upsert Terminal chứa ${tag}` }
      );
    }
  } catch (e) {
    const m = serialText().match(/# u1a: alloc fail[^\r\n]*/);
    throw new Error(e.message + (m ? ` [serial: ${m[0]}]` : ''));
  }
  const sLast = state.seq;
  // Marker stats mới sau chu kỳ 20; Lead phát stats ở cuối `flush_gateway_out` (sau khi drain
  // khung) nên `seq` phải >= seq Upsert cuối. Chờ tối đa 15 s; lấy stats **cuối** sau khi
  // ổn định ngắn (có thể có 2 dòng stats cùng seq cho một đợt flush).
  const deadline = Date.now() + 15000;
  let chosen = null;
  let anyStats = null;
  const scanStats = () => {
    const slice = serialText().slice(h20Pos);
    const re = /# \[UIGW\] stats audit=(\d+) seq=(\d+) heap=(\d+)\/(\d+)\r?\n/g;
    let m;
    let last = null;
    while ((m = re.exec(slice)) !== null) {
      const rec = { audit: Number(m[1]), seq: Number(m[2]), used: Number(m[3]), cap: Number(m[4]) };
      anyStats = rec;
      if (rec.seq >= sLast) last = rec;
    }
    return last;
  };
  while (Date.now() < deadline) {
    chosen = scanStats();
    if (chosen) break;
    await sleep(100);
  }
  if (chosen) {
    await sleep(300);
    const last = scanStats();
    if (last) chosen = last;
  }
  if (!chosen && anyStats) {
    diag(`check 15: stats muộn nhất có seq=${anyStats.seq} < seq Upsert cuối=${sLast} (dùng stats muộn nhất đã thấy)`);
    chosen = anyStats;
  }
  if (!chosen) throw new Error('không thấy marker # [UIGW] stats ... sau 20 chu kỳ echo');
  if (serialText().includes('# term: panic')) throw new Error('guest panic (# term: panic) trong serial log');
  let qemuAlive = true;
  try {
    process.kill(QEMU_PID, 0);
  } catch (_) {
    qemuAlive = false;
  }
  if (!qemuAlive) throw new Error('QEMU đã thoát trước khi đọc stats (không "thoát sạch")');
  if (chosen.cap !== 65536) throw new Error(`heap cap=${chosen.cap} != 65536`);
  if (!(chosen.used < 60000)) throw new Error(`heap used=${chosen.used} >= 60000`);
  return `20 chu kỳ echo h01..h20 (có Upsert từng chu kỳ); stats audit=${chosen.audit} seq=${chosen.seq} heap=${chosen.used}/${chosen.cap} (S_last=${sLast}); không panic; QEMU còn sống`;
}

// ------------------------------------------------------------------ điều phối
const mon = new Monitor(args.monitor);
const results = {};

async function runCheck(n, fn) {
  try {
    const detail = await fn();
    results[n] = true;
    console.log(`RESULT ${n} ok ${String(detail || '').replace(/[\r\n]+/g, ' ')}`);
  } catch (e) {
    results[n] = false;
    const msg = (e && e.message) || String(e);
    console.log(`RESULT ${n} fail ${msg.replace(/[\r\n]+/g, ' ')}`);
  }
}

async function main() {
  try {
    await mon.connect(8000);
  } catch (e) {
    diag('không nối được monitor HMP: ' + e.message);
  }
  try {
    await connect(6000);
  } catch (e) {
    diag('không nối được WS relay: ' + e.message);
  }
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
  await runCheck(13, check13);
  await runCheck(14, check14);
  await runCheck(15, check15);
  if (decodeErrors > 0) diag(`tổng frame WS hỏng: ${decodeErrors}`);
  await closeWs();
  mon.close();
  const failed = Object.keys(results).filter((k) => !results[k]);
  process.exit(failed.length === 0 ? 0 : 1);
}

main().catch((e) => {
  diag('driver lỗi ngoài dự kiến: ' + ((e && e.stack) || e));
  try {
    mon.close();
  } catch (_) {
    /* ignore */
  }
  process.exit(1);
});
