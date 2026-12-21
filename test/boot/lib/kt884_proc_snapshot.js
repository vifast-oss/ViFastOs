#!/usr/bin/env node
// SPDX-License-Identifier: MIT OR Apache-2.0
// **`KT-884`** — WS client guest-direct đọc **Snapshot** và in danh sách mục của Window
// `Processes` (nguồn: `PS_REPLY` thật trong guest; Web là renderer generic trên cùng cây).
//
// Dùng:
//   node kt884_proc_snapshot.js --url-base ws://127.0.0.1:PORT --token vf1_… --proto tools/vifast-uigw/web/proto.js
// **KT-865b** — token qua `Sec-WebSocket-Protocol`; WS `/ws` không query/role.
//
// Ra stdout: `PROCITEM i=<i> <label>` cho từng `ListItem` con của Window Processes + dòng chẩn
// đoán `# kt884-ws: …`. Với `--watch-ms <ms>`: giữ kết nối, in `PROCCHANGE seq=… <label>` cho
// mỗi `Upsert` đổi nhãn ListItem Processes (bằng chứng refresh thật) + `# kt884-ws: watch
// changes=…`. Exit 0 = đọc được Snapshot; 1 = lỗi/timeout; 2 = dùng sai.
'use strict';

const fs = require('fs');
const path = require('path');

function usage() {
  process.stderr.write(
    'dùng: kt884_proc_snapshot.js --url-base ws://HOST:PORT --token vf1_… --proto <web/proto.js> [--timeout-ms N]\n'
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
if (!args['url-base'] || !args.token || !args.proto) {
  usage();
  process.exit(2);
}
if (!fs.existsSync(path.resolve(args.proto))) {
  process.stderr.write(`kt884_proc_snapshot: không thấy proto.js: ${args.proto}\n`);
  process.exit(2);
}
const P = require(path.resolve(args.proto));
const URL_BASE = args['url-base'].replace(/\/$/, '');
const TIMEOUT_MS = Number(args['timeout-ms'] || 8000);
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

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
    default:
      break;
  }
}

async function main() {
  const url = URL_BASE + '/ws';
  const c = {
    events: [],
    state: { seq: 0, root: 0, nodes: new Map() },
    sock: null,
  };
  await new Promise((resolve, reject) => {
    let sock;
    try {
      sock = new WebSocket(url, ['vifast-ui', 'vifast-token.' + args.token]);
    } catch (e) {
      reject(e);
      return;
    }
    c.sock = sock;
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
      reject(new Error('WS open timeout ' + url));
    }, TIMEOUT_MS);
    sock.addEventListener('open', () => {
      if (settled) return;
      settled = true;
      clearTimeout(timer);
      resolve();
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
        process.stderr.write(`kt884_proc_snapshot: frame hỏng: ${e.message}\n`);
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

  const deadline = Date.now() + TIMEOUT_MS;
  // 1) Hello (actor gán theo kết nối).
  while (!c.events.some((e) => e.kind === 'Hello')) {
    if (Date.now() >= deadline) throw new Error('timeout chờ Hello');
    await sleep(25);
  }
  const hello = c.events.find((e) => e.kind === 'Hello');
  console.log(`# kt884-ws: hello client=${hello.client} actor=${hello.actor.kind}`);
  // 2) Attach { last_seq: null } ⇒ Snapshot tươi của cây Gateway trong guest.
  const attach = {
    action_id: 1,
    expected_version: null,
    action: { kind: 'Session', op: { kind: 'Attach', last_seq: null } },
  };
  c.sock.send(P.encodeEnvelope(attach));
  while (!c.events.some((e) => e.kind === 'Snapshot')) {
    if (Date.now() >= deadline) throw new Error('timeout chờ Snapshot sau Attach');
    await sleep(25);
  }
  // 3) Window "Processes" + các ListItem con (đúng thứ tự children).
  let win = null;
  for (const n of c.state.nodes.values()) {
    if (n.role === 'Window' && n.label === 'Processes') {
      win = n;
      break;
    }
  }
  if (!win) throw new Error('Snapshot không có Window "Processes"');
  const items = [];
  for (const cid of win.children) {
    const n = c.state.nodes.get(cid);
    if (n && n.role === 'ListItem' && typeof n.label === 'string' && n.label.length > 0) {
      items.push(n.label);
    }
  }
  const windows = [...c.state.nodes.values()].filter((n) => n.role === 'Window').length;
  console.log(
    `# kt884-ws: snapshot seq=${c.state.seq} windows=${windows} processes_window=${win.id} items=${items.length}`
  );
  items.forEach((label, i) => console.log(`PROCITEM i=${i} ${label}`));
  // 4) Tuỳ chọn `--watch-ms <ms>`: giữ kết nối sau Snapshot, ghi mọi `Upsert`/`Remove`
  //    của ListItem Processes (`pid=… state=…`) do refresh thật của guest đẩy ra.
  const watchMs = Number(args['watch-ms'] || 0);
  if (watchMs > 0) {
    const seen = new Map();
    for (const cid of win.children) {
      const n = c.state.nodes.get(cid);
      if (n && n.role === 'ListItem' && typeof n.label === 'string') seen.set(n.id, n.label);
    }
    let changes = 0;
    let idx = c.events.length;
    const endAt = Date.now() + watchMs;
    console.log(`# kt884-ws: watch start ms=${watchMs}`);
    while (Date.now() < endAt) {
      while (idx < c.events.length) {
        const ev = c.events[idx++];
        if (
          ev.kind === 'Upsert' &&
          ev.node &&
          ev.node.role === 'ListItem' &&
          typeof ev.node.label === 'string' &&
          /^pid=[0-9]+ state=(Inactive|Ready|Running|BlockedOnSend|BlockedOnRecv|BlockedOnReply|BlockedOnNotification|BlockedOnAddress|Sleeping|Stopping|Dead)$/.test(
            ev.node.label
          )
        ) {
          if (seen.get(ev.node.id) !== ev.node.label) {
            seen.set(ev.node.id, ev.node.label);
            changes += 1;
            if (changes <= 32) {
              console.log(`PROCCHANGE seq=${ev.seq} node=${ev.node.id} ${ev.node.label}`);
            }
          }
        } else if (ev.kind === 'Remove') {
          seen.delete(ev.id);
        }
      }
      await sleep(30);
    }
    console.log(`# kt884-ws: watch changes=${changes} seq=${c.state.seq}`);
  }
  try {
    c.sock.close();
  } catch (_) {
    /* ignore */
  }
  process.exit(0);
}

main().catch((e) => {
  process.stderr.write(`kt884_proc_snapshot: ${e.message}\n`);
  process.exit(1);
});
