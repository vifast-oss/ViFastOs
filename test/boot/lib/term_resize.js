#!/usr/bin/env node
// SPDX-License-Identifier: MIT OR Apache-2.0
// **`KT-841b`** (`DM-04`) — driver cho `test/boot/term-resize.sh`: WebSocket thật tới relay
// `vifast-uigw hub --desktop-relay`, codec `tools/vifast-uigw/web/proto.js` (cùng codec mà
// `web/app.js` dùng). Gửi đúng action mà nút Maximize terminal của Web UI gửi:
// `{ kind: 'Resize', cols: 120, rows: 40 }` (và 80×24 khi thu nhỏ).
//
// Không tự mã hoá protocol; chỉ kiểm những gì quan sát được từ WS (`Ack`/`Rejected`/
// `Upsert` nút `size`), dòng `# [UIGW]`/`# term:` trong serial log và trạng thái QEMU.
//
// In ra stdout:
//   `# …`                chẩn đoán (log lại trong `$LOGDIR/driver.out`)
//   `RESULT <n> ok|fail [chi tiết]` cho check n = 3..8 (bash in TAP `ok N - mô tả`)
// Exit 0 khi mọi check 3..8 xanh; 1 khi có check đỏ.
//
// Dùng:
//   node test/boot/lib/term_resize.js --url ws://127.0.0.1:PORT/ws --serial SERIAL_LOG \
//     --proto tools/vifast-uigw/web/proto.js --qemu-pid PID
'use strict';

const fs = require('fs');
const path = require('path');

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

function usage() {
  process.stderr.write(
    'dùng: term_resize.js --url ws://HOST:PORT/ws --serial <serial-log> ' +
      '--proto <web/proto.js> --qemu-pid <pid>\n'
  );
  process.exit(2);
}

function parseArgs(argv) {
  const out = {};
  for (let i = 0; i < argv.length; i++) {
    const a = argv[i];
    if (a === '-h' || a === '--help') usage();
    if (!a.startsWith('--') || i + 1 >= argv.length) usage();
    out[a.slice(2)] = argv[++i];
  }
  return out;
}

const args = parseArgs(process.argv.slice(2));
if (!args.url || !args.serial || !args.proto || !args['qemu-pid']) usage();
const P = require(path.resolve(args.proto));
const QEMU_PID = Number(args['qemu-pid']);

// **`KT-850`** (`DM-17`) — thời gian giãn giữa các action trong burst (ms). Mặc định 120
// (workaround `D2-381`); `0` = **unpaced** để tái hiện/hồi quy lỗi preemption U-mode
// (`test/boot/dm17-preempt.sh`). Khi unpaced, khoảng chờ giữa các đợt phải dài hơn cửa sổ
// rate-limit thật của gateway (120 tick × 10 Hz = 12 s): lúc paced, chính 24 × 120 ms của mỗi
// đợt đẩy cửa sổ qua biên; bỏ giãn mà giữ 10,5 s sẽ bị `RateLimited` oan ở action 31.
const ACTION_DELAY_MS =
  process.env.KT841B_ACTION_DELAY_MS === undefined ? 120 : Number(process.env.KT841B_ACTION_DELAY_MS);
if (!Number.isFinite(ACTION_DELAY_MS) || ACTION_DELAY_MS < 0) {
  process.stderr.write('KT841B_ACTION_DELAY_MS phải là số >= 0\n');
  process.exit(2);
}
const INITIAL_PAUSE_MS = ACTION_DELAY_MS > 0 ? 11000 : 12500;
const WAVE_PAUSE_MS = ACTION_DELAY_MS > 0 ? 10500 : 12500;

const diag = (msg) => console.log('# ' + String(msg).replace(/\r?\n/g, ' '));
const result = (n, ok, detail) => console.log(`RESULT ${n} ${ok ? 'ok' : 'fail'} ${detail}`);

function serialText() {
  try {
    return fs.readFileSync(args.serial, 'latin1');
  } catch (_) {
    return '';
  }
}

function serialCount(re) {
  return (serialText().match(re) || []).length;
}

async function waitSerialCount(re, want, timeoutMs, what) {
  const deadline = Date.now() + timeoutMs;
  for (;;) {
    if (serialCount(re) >= want) return serialCount(re);
    if (Date.now() >= deadline) throw new Error(`timeout ${timeoutMs}ms chờ serial ${what || re}`);
    await sleep(50);
  }
}

async function waitSerial(re, timeoutMs, what) {
  const deadline = Date.now() + timeoutMs;
  for (;;) {
    if (re.test(serialText())) return true;
    if (Date.now() >= deadline) throw new Error(`timeout ${timeoutMs}ms chờ serial ${what || re}`);
    await sleep(50);
  }
}

// ------------------------------------------------------------------ WS + state cây
const state = { nodes: new Map(), seq: 0, root: 0, lease: null, actions: new Map(), events: [] };
let ws = null;
let waiters = [];

function findNode(pred) {
  for (const n of state.nodes.values()) if (pred(n)) return n;
  return null;
}

function terminalNode() {
  return findNode((n) => n.role === 'Terminal');
}

function sizeNode() {
  const term = terminalNode();
  if (!term) return null;
  for (const cid of term.children || []) {
    const c = state.nodes.get(cid);
    if (c && c.role === 'Label' && c.label === 'size') return c;
  }
  return null;
}

function sizeText() {
  const n = sizeNode();
  return n && n.value && n.value.kind === 'Text' ? n.value.value : null;
}

function deliver(ev) {
  state.events.push(ev);
  if (ev.kind === 'Hello') {
    state.client = ev.client;
  } else if (ev.kind === 'Snapshot') {
    state.seq = ev.seq;
    state.root = ev.root;
    state.nodes = new Map(ev.nodes.map((n) => [n.id, n]));
  } else if (ev.kind === 'Upsert') {
    if (state.seq && ev.seq !== state.seq + 1) {
      diag(`hở seq ${state.seq}→${ev.seq} (không gửi Attach lại trong driver này)`);
    }
    state.seq = ev.seq;
    state.nodes.set(ev.node.id, ev.node);
  } else if (ev.kind === 'Remove') {
    state.seq = ev.seq;
    state.nodes.delete(ev.id);
  } else if (ev.kind === 'Lease') {
    if (ev.seq > state.seq) state.seq = ev.seq;
    state.lease = ev.holder;
  } else if (ev.kind === 'Ack') {
    state.actions.set(ev.action_id, { kind: 'Ack', seq: ev.seq });
  } else if (ev.kind === 'Rejected') {
    state.actions.set(ev.action_id, { kind: 'Rejected', reason: ev.reason });
  }
  // Đánh thức mọi waiter đang chờ (snapshot rồi dựng lại mảng — resolver tự gỡ khỏi mảng).
  const snapshot = waiters;
  waiters = [];
  for (const w of snapshot) {
    if (w.done) continue;
    try {
      if (w.pred()) {
        w.resolve(w);
        continue;
      }
    } catch (_) {
      /* predicate chưa đủ dữ liệu — thử lại ở sự kiện kế */
    }
    if (Date.now() >= w.deadline) {
      w.reject(new Error(`timeout ${w.what}`));
      continue;
    }
    waiters.push(w);
  }
}

function waitFor(pred, timeoutMs, what) {
  if (pred()) return Promise.resolve();
  return new Promise((resolve, reject) => {
    const w = { pred, what, done: false, deadline: Date.now() + timeoutMs };
    const finish = (ok, arg) => {
      if (w.done) return;
      w.done = true;
      clearTimeout(w.timer);
      if (ok) resolve(arg);
      else reject(arg);
    };
    w.resolve = (x) => finish(true, x);
    w.reject = (e) => finish(false, e);
    // **KT-841b** — hết hạn cả khi **không có sự kiện nào** (trước đây deadline chỉ được kiểm
    // tra trong `deliver` ⇒ guest chết không gửi event thì driver treo tới watchdog ngoài).
    w.timer = setTimeout(() => {
      const i = waiters.indexOf(w);
      if (i >= 0) waiters.splice(i, 1);
      finish(false, new Error(`timeout ${what}`));
    }, timeoutMs);
    waiters.push(w);
  });
}

function connect(url) {
  return new Promise((resolve, reject) => {
    const sock = new WebSocket(url);
    sock.binaryType = 'arraybuffer';
    ws = sock;
    const timer = setTimeout(() => reject(new Error('timeout mở WebSocket')), 8000);
    sock.onopen = () => {
      clearTimeout(timer);
      resolve();
    };
    sock.onerror = (e) => {
      clearTimeout(timer);
      reject(new Error('WebSocket lỗi: ' + (e && e.message ? e.message : e)));
    };
    sock.onclose = () => {
      diag('WS đóng');
    };
    sock.onmessage = (m) => {
      let ev;
      try {
        ev = P.decodeEvent(new Uint8Array(m.data));
      } catch (err) {
        diag('khung hỏng: ' + err.message);
        return;
      }
      deliver(ev);
    };
  });
}

let nextAid = 1;
function sendAction(action, expectedVersion) {
  const aid = nextAid++;
  const buf = P.encodeEnvelope({
    action_id: aid,
    expected_version: expectedVersion === undefined ? null : expectedVersion,
    action,
  });
  ws.send(buf);
  return aid;
}

async function sendResize(cols, rows) {
  const aid = sendAction({ kind: 'Resize', cols, rows });
  await waitFor(
    () => state.actions.has(aid),
    8000,
    `phản hồi action Resize#${aid} (${cols}x${rows})`
  );
  return { aid, outcome: state.actions.get(aid) };
}

function alive() {
  try {
    process.kill(QEMU_PID, 0);
    return true;
  } catch (_) {
    return false;
  }
}

const RE_RESIZE_MARK = /# \[UIGW\] term resize cols=(\d+) rows=(\d+) status=(\d+) size=(\d+)x(\d+)/g;
const RE_STATS = /# \[UIGW\] stats audit=\d+ seq=\d+ heap=(\d+)\/(\d+)/g;

function lastMatch(re) {
  let m;
  let last = null;
  re.lastIndex = 0;
  const text = serialText();
  for (;;) {
    const x = re.exec(text);
    if (!x) break;
    last = x;
  }
  return last;
}

function countMatches(re) {
  return serialCount(new RegExp(re.source, 'g'));
}

// ------------------------------------------------------------------ checks 2..7

async function check2() {
  // Relay replay Hello + Snapshot (cache) rồi Attach{None} ⇒ Snapshot tươi từ guest.
  await waitFor(() => state.nodes.size > 0, 5000, 'Snapshot đầu tiên');
  const aid = sendAction({ kind: 'Session', op: { kind: 'Attach', last_seq: null } });
  await waitFor(() => state.actions.has(aid), 5000, `Ack Attach#${aid}`);
  const term = terminalNode();
  if (!term) throw new Error('Snapshot thiếu node Role::Terminal');
  const size = sizeNode();
  if (!size) throw new Error('Snapshot thiếu node Label "size" con của Terminal (chưa có KT-841b?)');
  if (sizeText() !== '80x24') throw new Error(`size khởi tạo phải 80x24, được ${sizeText()}`);
  state.terminalId = term.id;
  state.sizeId = size.id;
  return `Terminal#${term.id} size#${size.id}=${sizeText()} (mặc định 80x24), seq=${state.seq}`;
}

async function check3() {
  // Client CHƯA xin lease gửi Resize ⇒ gateway từ chối NoWriteLease, không đổi state.
  const before = serialText().length;
  const resizeMarkBefore = countMatches(RE_RESIZE_MARK);
  const { aid, outcome } = await sendResize(120, 40);
  if (outcome.kind !== 'Rejected') {
    throw new Error(`Resize không lease phải Rejected, được ${JSON.stringify(outcome)}`);
  }
  if (!outcome.reason || outcome.reason.kind !== 'NoWriteLease') {
    throw new Error(`Resize không lease phải NoWriteLease, được ${JSON.stringify(outcome.reason)}`);
  }
  await sleep(400);
  if (sizeText() !== '80x24') throw new Error(`state đổi dù bị từ chối: ${sizeText()}`);
  if (countMatches(RE_RESIZE_MARK) !== resizeMarkBefore) {
    throw new Error('có marker term resize dù client không lease');
  }
  const tail = serialText().slice(before);
  if (/term resize cols=120 rows=40/.test(tail)) throw new Error('serial có resize 120x40 dù bị từ chối');
  return `Resize#${aid} 120x40 không lease → Rejected(NoWriteLease); size vẫn ${sizeText()}; 0 marker`;
}

async function check4() {
  // Xin writer lease (như nút "Xin quyền ghi"/Web UI) rồi gửi đúng action của nút Maximize.
  const rw = sendAction({ kind: 'Session', op: { kind: 'RequestWrite' } });
  await waitFor(() => state.actions.has(rw), 5000, `Ack RequestWrite#${rw}`);
  const acked = state.actions.get(rw);
  if (acked.kind !== 'Ack') throw new Error(`RequestWrite bị từ chối: ${JSON.stringify(acked)}`);
  await waitFor(
    () => state.lease && state.lease.actor && state.lease.actor.kind === 'Agent',
    5000,
    'Lease holder=Agent'
  );
  await waitSerial(/# \[UIGW\] lease holder=agent seq=\d+/, 5000, 'lease holder=agent');

  const resizeMarkBefore = countMatches(RE_RESIZE_MARK);
  const { aid, outcome } = await sendResize(120, 40);
  if (outcome.kind !== 'Ack') throw new Error(`Resize có lease phải Ack, được ${JSON.stringify(outcome)}`);
  await waitFor(() => sizeText() === '120x40', 5000, 'Upsert size=120x40');
  await waitSerialCount(RE_RESIZE_MARK, resizeMarkBefore + 1, 5000, 'marker term resize 120x40');
  const m = lastMatch(RE_RESIZE_MARK);
  if (!m) throw new Error('không đọc được marker term resize');
  const detail = `Resize#${aid} 120x40 → Ack + Upsert size=${sizeText()}; marker "${m[0]}"`;
  if (m[1] !== '120' || m[2] !== '40' || m[3] !== '0' || m[4] !== '120' || m[5] !== '40') {
    throw new Error(`marker resize sai: ${m[0]}`);
  }
  return detail;
}

async function check5() {
  // Biên sai bị authority termsrv/gateway từ chối (InvalidArgument=5); biên trần được nhận.
  const before = serialText().length;
  for (const [cols, rows] of [
    [0, 24],
    [24, 0],
    [257, 24],
    [80, 129],
    [0, 0],
  ]) {
    const { aid, outcome } = await sendResize(cols, rows);
    if (outcome.kind !== 'Rejected') {
      throw new Error(`Resize ${cols}x${rows} phải Rejected, được ${JSON.stringify(outcome)}`);
    }
    const why = outcome.reason && outcome.reason.kind === 'App' ? outcome.reason.message : '';
    if (!why.includes('InvalidArgument')) {
      throw new Error(`Resize ${cols}x${rows} phải App(InvalidArgument), được ${JSON.stringify(outcome.reason)}`);
    }
    diag(`Resize#${aid} ${cols}x${rows} → Rejected(App: ${why})`);
  }
  if (sizeText() !== '120x40') throw new Error(`state đổi sau biên sai: ${sizeText()}`);
  if (serialCount(/term resize cols=0 rows=0|term resize cols=257 |term resize cols=80 rows=129/) > 0) {
    throw new Error('serial có marker resize cho biên sai');
  }
  // Biên trần hợp lệ 256x128, rồi về 80x24.
  if ((await sendResize(256, 128)).outcome.kind !== 'Ack') throw new Error('256x128 phải Ack');
  await waitFor(() => sizeText() === '256x128', 5000, 'Upsert size=256x128');
  await waitSerial(/# \[UIGW\] term resize cols=256 rows=128 status=0 size=256x128/, 5000, 'marker 256x128');
  // Trong lúc đang 256x128, biên 257x128 vẫn bị từ chối.
  const over = await sendResize(257, 128);
  if (over.outcome.kind !== 'Rejected' || !(over.outcome.reason.kind === 'App')) {
    throw new Error(`257x128 phải Rejected(App), được ${JSON.stringify(over.outcome)}`);
  }
  if ((await sendResize(80, 24)).outcome.kind !== 'Ack') throw new Error('80x24 phải Ack');
  await waitFor(() => sizeText() === '80x24', 5000, 'Upsert size=80x24');
  await waitSerial(/# \[UIGW\] term resize cols=80 rows=24 status=0 size=80x24/, 5000, 'marker 80x24');
  const tail = serialText().slice(before);
  if (/term resize cols=0 rows=0|term resize cols=257 rows=24|term resize cols=80 rows=129|term resize cols=257 rows=128/.test(tail)) {
    throw new Error('serial có marker resize cho biên sai');
  }
  return 'biên 0/257/129 → Rejected(App: InvalidArgument), state giữ 120x40; 256x128 + 80x24 → Ack/Upsert/marker';
}

async function check6() {
  // 120 lần resize qua đường Web (agent giữ lease), mỗi cửa sổ rate-limit 30 action/10 s:
  // 5 đợt × 24. Đo heap `# [UIGW] stats` trước/sau — đường nóng 0 cấp phát.
  // Chờ hết cửa sổ rate cũ (check 3–5 đã dùng ~11 action) để đợt đầu không bị RateLimited.
  await sleep(INITIAL_PAUSE_MS);
  const baseStats = countMatches(RE_STATS);
  const m0 = lastMatch(RE_STATS);
  if (!m0) throw new Error('không thấy marker stats trước burst');
  const heapBefore = Number(m0[1]);
  const cap = Number(m0[2]);
  if (cap !== 65536) throw new Error(`heap cap bất thường: ${cap}`);
  const resizeBefore = countMatches(RE_RESIZE_MARK);
  const ackBefore = state.seq;
  const N = 120;
  let sent = 0;
  let wave = 0;
  while (sent < N) {
    const batch = Math.min(24, N - sent);
    for (let i = 0; i < batch; i++) {
      const cols = sent % 2 === 0 ? 120 : 80;
      const rows = sent % 2 === 0 ? 40 : 24;
      const aid = sendAction({ kind: 'Resize', cols, rows });
      await waitFor(
        () => state.actions.has(aid),
        5000,
        `Ack Resize#${aid} (${cols}x${rows}, đợt ${wave + 1})`
      );
      const out = state.actions.get(aid);
      if (out.kind !== 'Ack') throw new Error(`Resize#${aid} trong burst bị Rejected: ${JSON.stringify(out)}`);
      sent++;
      // **KT-841b** — một action mỗi 120 ms (vẫn 24 action/đợt, không chờ giữa các action
      // ngoài phản hồi của chính nó): burst 24 frame dồn trong một lượt U-mode làm timer cắt
      // lượt `termsrv`, kernel đổi ngữ cảnh giữa `run_task` để lại `Task.tf` lệch VSpace (fault
      // `Execute` 0x400049d4 của `netsrv` hoặc `# term: reply err`). Hạn chế **của kernel**,
      // ngoài phạm vi KT-841b; vẫn 120 resize, 5 đợt × 24, cùng cửa sổ rate/lease, heap 0 tăng.
      // **`KT-850`** (`DM-17`) — giãn này là workaround `D2-381`; `KT841B_ACTION_DELAY_MS=0` bỏ
      // nó để chạy unpaced (test/boot/dm17-preempt.sh).
      if (ACTION_DELAY_MS > 0) await sleep(ACTION_DELAY_MS);
    }
    wave++;
    if (sent < N) await sleep(WAVE_PAUSE_MS); // qua cửa sổ rate 120 tick × 10 Hz = 12 s
  }
  // Chờ guest tiêu hoá hết marker resize và in stats mới.
  await waitSerialCount(RE_RESIZE_MARK, resizeBefore + N, 30000, `${N} marker term resize`);
  await waitSerialCount(RE_STATS, baseStats + 1, 15000, 'stats sau burst');
  // Stats in khi flush_gateway_out thấy hoạt động; đợi tới khi marker cuối + stats ổn định.
  let m1 = lastMatch(RE_STATS);
  for (let i = 0; i < 100; i++) {
    await sleep(100);
    const now = lastMatch(RE_STATS);
    if (now && Number(now[1]) >= Number(m1[1])) {
      m1 = now;
      const marks = countMatches(RE_RESIZE_MARK);
      if (marks >= resizeBefore + N) break;
    }
  }
  const heapAfter = Number(m1[1]);
  if (!alive()) throw new Error('QEMU chết sau burst resize');
  if (serialCount(/# term: panic|PANIC/) > 0) throw new Error('serial có PANIC');
  if (heapAfter > heapBefore) {
    throw new Error(`heap tăng sau ${N} resize: ${heapBefore} → ${heapAfter} (cap ${cap})`);
  }
  if (heapAfter >= 65536) throw new Error(`heap chạm trần: ${heapAfter}/${cap}`);
  if (!state.lease || state.lease.actor.kind !== 'Agent') throw new Error('mất lease Agent giữa burst');
  return `${N} resize (5 đợt × 24) → Ack đủ; heap ${heapBefore} → ${heapAfter}/${cap} (0 tăng); QEMU sống; 0 PANIC`;
}

async function check7() {
  // Trạng thái cuối: sau 120 lần (chẵn) size = 80x24; marker count lớn; không PANIC; QEMU sống.
  const want = sizeText();
  if (want !== '80x24') throw new Error(`size cuối phải 80x24, được ${want}`);
  const marks = countMatches(RE_RESIZE_MARK);
  if (marks < 120) throw new Error(`quá ít marker term resize: ${marks}`);
  const last = lastMatch(RE_RESIZE_MARK);
  if (!last) throw new Error('không có marker resize');
  if (!alive()) throw new Error('QEMU không còn sống');
  if (serialCount(/# term: panic|PANIC/) > 0) throw new Error('serial có PANIC');
  const m = lastMatch(RE_STATS);
  if (!m) throw new Error('không có stats cuối');
  return `size cuối ${want}; ${marks} marker term resize (cuối "${last[0]}"); stats "${m[0]}"; QEMU pid ${QEMU_PID} sống; 0 PANIC`;
}

const checks = [
  [3, check2],
  [4, check3],
  [5, check4],
  [6, check5],
  [7, check6],
  [8, check7],
];

(async () => {
  let failed = 0;
  try {
    await connect(args.url);
  } catch (err) {
    console.log('# term_resize.js: không nối được WS: ' + err.message);
    for (const [n] of checks) result(n, false, 'không nối được WS');
    process.exit(1);
  }
  for (const [n, fn] of checks) {
    try {
      const detail = await fn();
      result(n, true, detail);
    } catch (err) {
      failed++;
      result(n, false, err && err.message ? err.message : String(err));
    }
  }
  try {
    if (ws) ws.close();
  } catch (_) {
    /* đã đóng */
  }
  process.exit(failed > 0 ? 1 : 0);
})();
