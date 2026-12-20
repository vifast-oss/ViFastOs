#!/usr/bin/env node
// SPDX-License-Identifier: MIT OR Apache-2.0
// **KT-855** — đo latency action round-trip tới WS **trực tiếp trong guest** (`/ws`, hostfwd):
// `RequestWrite` → `Invoke open` (lặp N lần) → đo `Ack` từ lúc gửi frame (performance.now()).
// Không sửa code sản phẩm; dùng codec `tools/vifast-uigw/web/proto.js`.
//
// Dùng (chỉ `kt855-baseline.sh` gọi):
//   node test/boot/lib/kt855_latency.js --url ws://127.0.0.1:<port> --token vf1_… --proto <proto.js> --iters 20
// **KT-865b** — token qua `Sec-WebSocket-Protocol`; WS `/ws` không query/role.
// In một dòng `# kt855-latency: ...` + `RESULT ok|fail ...`; exit 0/1.
'use strict';

function parseArgs(argv) {
  const out = {};
  for (let i = 0; i < argv.length; i++) {
    const a = argv[i];
    if (!a.startsWith('--') || i + 1 >= argv.length) {
      process.stderr.write(`tham số lạ: ${a}\n`);
      process.exit(2);
    }
    out[a.slice(2)] = argv[++i];
  }
  return out;
}
const args = parseArgs(process.argv.slice(2));
if (!args.url || !args.token || !args.proto) {
  process.stderr.write('cần --url, --token và --proto\n');
  process.exit(2);
}
const P = require(require('path').resolve(args.proto));
const URL = args.url.replace(/\/$/, '');
const ITERS = Number(args.iters || 20);
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const now = () => performance.now();

class Client {
  constructor(url) {
    this.sock = new WebSocket(url, ['vifast-ui', 'vifast-token.' + args.token]);
    this.sock.binaryType = 'arraybuffer';
    this.events = []; // { ev, t }
    this.nodes = new Map();
    this.seq = 0;
    this.lease = null;
    this.decodeErrors = 0;
    this.closed = false;
    this.error = null;
    this.sock.addEventListener('message', (msg) => {
      let bytes = null;
      if (msg.data instanceof ArrayBuffer) bytes = new Uint8Array(msg.data);
      else if (ArrayBuffer.isView(msg.data)) {
        bytes = new Uint8Array(msg.data.buffer, msg.data.byteOffset, msg.data.byteLength);
      }
      if (!bytes) return;
      let ev;
      try {
        ev = P.decodeEvent(bytes);
      } catch (_) {
        this.decodeErrors++;
        return;
      }
      const t = now();
      this._apply(ev);
      this.events.push({ ev, t });
    });
    this.sock.addEventListener('close', () => {
      this.closed = true;
    });
    this.sock.addEventListener('error', (e) => {
      this.error = (e && e.message) || 'ws error';
    });
  }
  _apply(ev) {
    if (ev.kind === 'Snapshot' && ev.seq >= this.seq) {
      this.seq = ev.seq;
      this.nodes = new Map(ev.nodes.map((n) => [n.id, n]));
    } else if (ev.kind === 'Upsert') {
      this.nodes.set(ev.node.id, ev.node);
      if (ev.seq > this.seq) this.seq = ev.seq;
    } else if (ev.kind === 'Remove') {
      this.nodes.delete(ev.id);
      if (ev.seq > this.seq) this.seq = ev.seq;
    } else if (ev.kind === 'Lease') {
      this.lease = ev.holder;
      if (ev.seq > this.seq) this.seq = ev.seq;
    }
  }
  waitOpen(timeoutMs) {
    return new Promise((resolve, reject) => {
      const deadline = now() + timeoutMs;
      const tick = () => {
        if (this.sock.readyState === 1) return resolve();
        if (this.closed || this.error || now() > deadline) {
          return reject(new Error(`WS không mở được (${this.error || 'timeout'})`));
        }
        setTimeout(tick, 5);
      };
      tick();
    });
  }
  // Chờ một event khớp `pred` xuất hiện sau mốc `since`; trả {ev, t}.
  wait(pred, since, timeoutMs, what) {
    const deadline = now() + timeoutMs;
    return new Promise((resolve, reject) => {
      const tick = () => {
        for (let i = since; i < this.events.length; i++) {
          if (pred(this.events[i].ev)) return resolve({ ev: this.events[i].ev, t: this.events[i].t, index: i });
        }
        if (this.closed) return reject(new Error(`WS đóng khi chờ ${what}`));
        if (now() > deadline) {
          return reject(
            new Error(`timeout ${timeoutMs}ms chờ ${what} (có ${this.events.length - since} event mới)`)
          );
        }
        setTimeout(tick, 2);
      };
      tick();
    });
  }
  send(action, actionId) {
    const t = now();
    this.sock.send(P.encodeEnvelope({ action_id: actionId, expected_version: null, action }));
    return t;
  }
  close() {
    try {
      this.sock.close();
    } catch (_) {
      /* ignore */
    }
  }
}

function pct(sorted, p) {
  if (sorted.length === 0) return NaN;
  const idx = Math.min(sorted.length - 1, Math.ceil((p / 100) * sorted.length) - 1);
  return sorted[Math.max(0, idx)];
}

async function main() {
  const c = new Client(`${URL}/ws`);
  const tOpen0 = now();
  await c.waitOpen(8000);
  const wsOpenMs = now() - tOpen0;
  const hello = await c.wait((e) => e.kind === 'Hello', 0, 5000, 'Hello');
  const helloMs = hello.t - tOpen0;
  if (hello.ev.actor.kind !== 'Agent' || hello.ev.actor.id !== 2) {
    throw new Error(`Hello actor phải Agent(2), nhận ${JSON.stringify(hello.ev.actor)}`);
  }
  let mark = c.events.length;
  let t = c.send({ kind: 'Session', op: { kind: 'Attach', last_seq: null } }, 1);
  await c.wait((e) => e.kind === 'Ack' && e.action_id === 1, mark, 6000, 'Ack Attach');
  const attachMs = now() - t;
  await c.wait((e) => e.kind === 'Snapshot', mark, 5000, 'Snapshot');
  mark = c.events.length;
  t = c.send({ kind: 'Session', op: { kind: 'RequestWrite' } }, 2);
  await c.wait((e) => e.kind === 'Ack' && e.action_id === 2, mark, 6000, 'Ack RequestWrite');
  const leaseMs = now() - t;
  await c.wait(
    (e) => e.kind === 'Lease' && e.holder && e.holder.actor && e.holder.actor.kind === 'Agent',
    mark,
    6000,
    'Lease Agent(2)'
  );
  let file = null;
  for (const n of c.nodes.values()) {
    if (n.role === 'ListItem' && Array.isArray(n.actions) && n.actions.includes('open')) {
      file = n.id;
      break;
    }
  }
  if (file === null) throw new Error('Snapshot không có ListItem open');
  const samples = [];
  for (let i = 0; i < ITERS; i++) {
    const id = 100 + i;
    mark = c.events.length;
    const t0 = c.send({ kind: 'Invoke', node: file, name: 'open', arg: { kind: 'None' } }, id);
    const ack = await c.wait((e) => e.kind === 'Ack' && e.action_id === id, mark, 6000, `Ack Invoke ${id}`);
    samples.push(ack.t - t0);
    const rejected = c.events
      .slice(mark)
      .find((x) => x.ev.kind === 'Rejected' && x.ev.action_id === id);
    if (rejected) throw new Error(`Invoke ${id} bị Rejected: ${JSON.stringify(rejected.ev.reason)}`);
    await sleep(10);
  }
  await sleep(200);
  c.close();
  const sorted = [...samples].sort((a, b) => a - b);
  const fmt = (x) => x.toFixed(3);
  const detail =
    `ws_open_ms=${fmt(wsOpenMs)} hello_ms=${fmt(helloMs)} attach_ms=${fmt(attachMs)} lease_ms=${fmt(leaseMs)} ` +
    `iters=${ITERS} invoke_node=${file} p50_ms=${fmt(pct(sorted, 50))} p95_ms=${fmt(pct(sorted, 95))} ` +
    `min_ms=${fmt(sorted[0])} max_ms=${fmt(sorted[sorted.length - 1])} ` +
    `samples_ms=[${samples.map(fmt).join(',')}]`;
  console.log(`# kt855-latency: ${detail}`);
  console.log(`RESULT ok ${detail}`);
  return 0;
}

main()
  .then((rc) => process.exit(rc))
  .catch((e) => {
    const msg = (e && e.message) || String(e);
    console.log(`# kt855-latency: FAIL ${msg}`);
    console.log(`RESULT fail ${msg}`);
    process.exit(1);
  });
