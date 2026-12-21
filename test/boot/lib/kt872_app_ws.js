#!/usr/bin/env node
// SPDX-License-Identifier: MIT OR Apache-2.0
// **`KT-872`** (`v0.1-17`) — driver WS guest-direct cho app ngoài mẫu (`kt872_app.elf`):
// Web/Agent nhận **cùng cây** gateway với Native (Snapshot/Upsert/Remove); Invoke `go` ⇒ app
// `update(Msg::Inc)` → `ActionDone` + `Patch` (Upsert Label/TextField); Invoke `sleep` ⇒ app ngừng
// heartbeat 6 s ⇒ gateway timeout 50 tick gỡ subtree (`app_removed`) rồi app **Register lại**
// (kênh/block id mới, hiển thị lại đúng cây). Chế độ `crash`: app fault ⇒ chờ gỡ subtree, gateway
// còn sống (Session Heartbeat Ack) và Processes vẫn thấy pid app thật.
//
// In `RESULT <id> ok|fail <chi tiết>` (bash in TAP). Không phụ thuộc thư viện ngoài
// (`fw` của Node ≥ 22 + `proto.js`).
'use strict';

const path = require('path');

function usage() {
  process.stderr.write(
    'dùng: kt872_app_ws.js --url ws://HOST:PORT/ws --token <vf1_…> --proto <web/proto.js> ' +
      '--mode relaunch|crash --app-pid <pid>\n'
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
if (!args.url || !args.token || !args.proto || !args.mode || !args['app-pid']) {
  usage();
  process.exit(2);
}
if (!/^wss?:\/\/[^/]+\/ws$/.test(args.url)) {
  process.stderr.write('kt872_app_ws.js: --url phải là ws(s)://HOST:PORT/ws (không query)\n');
  process.exit(2);
}
const P = require(path.resolve(args.proto));
const APP_PID = Number(args['app-pid']);
const MODE = args.mode;
const st = { oldRoot: 0 };
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const diag = (msg) => console.log('# ' + String(msg).replace(/\r?\n/g, ' '));
let failures = 0;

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
    const c = { sock, events: [], state: { seq: 0, root: 0, nodes: new Map(), lease: null } };
    let settled = false;
    const timer = setTimeout(() => {
      if (settled) return;
      settled = true;
      try {
        sock.close();
      } catch (_) {}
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
  const timeoutMs = o.timeoutMs || 10000;
  const deadline = Date.now() + timeoutMs;
  for (;;) {
    for (let i = since; i < c.events.length; i++) {
      if (matchVal(c.events[i], spec)) return { ev: c.events[i], index: i };
    }
    if (Date.now() >= deadline) throw new Error(`timeout ${timeoutMs}ms chờ ${o.what || JSON.stringify(spec)}`);
    await sleep(25);
  }
}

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

async function waitFor(fn, what, timeoutMs) {
  const deadline = Date.now() + (timeoutMs || 10000);
  for (;;) {
    const value = fn();
    if (value) return value;
    if (Date.now() >= deadline) throw new Error(`timeout ${timeoutMs || 10000}ms chờ ${what}`);
    await sleep(25);
  }
}

function sendAction(c, action, actionId) {
  if (!c.sock || c.sock.readyState !== 1) throw new Error('WS chưa mở');
  c.sock.send(P.encodeEnvelope({ action_id: actionId, expected_version: null, action }));
}

function windows(c) {
  const list = [];
  for (const n of c.state.nodes.values()) if (n.role === 'Window') list.push(n);
  return list.sort((a, b) => a.id - b.id);
}

function childrenOf(c, parentId) {
  return [...c.state.nodes.values()].filter((n) => n.parent === parentId);
}

function appWindow(c) {
  return windows(c).find((w) => w.label === 'Sample') || null;
}

function processesWindow(c) {
  return windows(c).find((w) => w.label === 'Processes') || null;
}

function processLabel(c) {
  const w = processesWindow(c);
  if (!w) return null;
  for (const n of c.state.nodes.values()) {
    if (
      n.role === 'ListItem' &&
      n.parent === w.id &&
      new RegExp(
        '^pid=' +
          APP_PID +
          ' state=(Inactive|Ready|Running|BlockedOnSend|BlockedOnRecv|BlockedOnReply|BlockedOnNotification|BlockedOnAddress|Sleeping|Stopping|Dead)$'
      ).test(n.label || '')
    ) {
      return n.label;
    }
  }
  return null;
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

async function main() {
  const c = await connectWs(args.url);
  await runCheck(1, async () => {
    const h = await waitEvent(c, { kind: 'Hello' }, { what: 'Hello' });
    if (!h.ev.actor || h.ev.actor.kind !== 'Agent') {
      throw new Error(`Hello phải Agent (token WS), nhận ${JSON.stringify(h.ev.actor)}`);
    }
    sendAction(c, { kind: 'Session', op: { kind: 'Attach', last_seq: null } }, 1);
    await waitEvent(c, { kind: 'Ack', action_id: 1 }, { what: 'Ack Attach' });
    return `WS guest-direct Hello Agent(${h.ev.actor.id}) + Attach Ack; seq=${c.state.seq} windows=${windows(c).length}`;
  });

  await runCheck(2, async () => {
    const w = await waitFor(() => appWindow(c), 'app Window "Sample" trong cây WS', 12000);
    const kids = childrenOf(c, w.id);
    const labels = kids.map((n) => n.label);
    const count = kids.find((n) => n.role === 'Label' && (n.label || '').startsWith('Count: '));
    const go = kids.find((n) => n.role === 'Button' && (n.label || '') === 'Go');
    const sleepBtn = kids.find((n) => n.role === 'Button' && (n.label || '') === 'Sleep');
    const note = kids.find((n) => n.role === 'TextField');
    if (!count || !go || !sleepBtn || !note) {
      throw new Error(`thiếu node app: labels=${JSON.stringify(labels)}`);
    }
    if (!go.actions.includes('go') || !sleepBtn.actions.includes('sleep')) {
      throw new Error(`actions sai: go=${JSON.stringify(go.actions)} sleep=${JSON.stringify(sleepBtn.actions)}`);
    }
    if (!note.value || note.value.kind !== 'Text' || note.value.value !== 'ViFastOs') {
      throw new Error(`TextField note value sai: ${JSON.stringify(note.value)}`);
    }
    if (count.label !== 'Count: 0') throw new Error(`Label count phải "Count: 0", nhận ${count.label}`);
    return `app Window id=${w.id} label=Sample children=${kids.length} [${labels.join(', ')}] TextField=ViFastOs; seq=${c.state.seq}`;
  });

  await runCheck(3, async () => {
    const label = await waitFor(() => processLabel(c), `Processes ListItem pid=${APP_PID}`, 8000);
    return `Processes (KT-884) hiển thị ${label} (pid app thật từ PS_REPLY)`;
  });

  if (MODE === 'relaunch') {
    sendAction(c, { kind: 'Session', op: { kind: 'RequestWrite' } }, 2);
    await waitEvent(c, { kind: 'Ack', action_id: 2 }, { what: 'Ack RequestWrite' });
    const go = [...c.state.nodes.values()].find((n) => n.role === 'Button' && n.label === 'Go');
    const sleepBtn = [...c.state.nodes.values()].find((n) => n.role === 'Button' && n.label === 'Sleep');

    await runCheck(4, async () => {
      const mark = c.events.length;
      sendAction(c, { kind: 'Invoke', node: go.id, name: 'go', arg: { kind: 'None' } }, 3);
      await waitEvent(c, { kind: 'Ack', action_id: 3 }, { since: mark, what: 'Ack Invoke go' });
      await waitFor(
        () => {
          const count = [...c.state.nodes.values()].find((n) => n.role === 'Label' && n.label === 'Count: 1');
          const note = [...c.state.nodes.values()].find(
            (n) => n.role === 'TextField' && n.value && n.value.kind === 'Text' && n.value.value === 'ViFastOs 1'
          );
          return count && note;
        },
        'Upsert Count: 1 + TextField "ViFastOs 1"',
        10000
      );
      return `Invoke go ⇒ Ack + Upsert Label "Count: 1" + TextField "ViFastOs 1" (app update(Msg::Inc) → Patch); seq=${c.state.seq}`;
    });

    await runCheck(5, async () => {
      const oldRoot = (appWindow(c) || { id: 0 }).id;
      st.oldRoot = oldRoot;
      const mark = c.events.length;
      sendAction(c, { kind: 'Invoke', node: sleepBtn.id, name: 'sleep', arg: { kind: 'None' } }, 4);
      const rej = await waitEvent(
        c,
        { kind: 'Rejected', action_id: 4, reason: { kind: 'App', message: 'app_timeout' } },
        { since: mark, timeoutMs: 14000, what: 'Rejected/App app_timeout sau timeout 50 tick' }
      );
      if (oldRoot === 0) throw new Error('mất app Window trước timeout');
      await waitFor(() => !appWindow(c), 'gỡ subtree app khỏi cây WS', 5000);
      return `sleep ⇒ ngừng heartbeat ⇒ gateway timeout 50 tick: Rejected/App app_timeout + gỡ subtree (old root=${oldRoot}); seq=${c.state.seq}`;
    });

    await runCheck(6, async () => {
      const w = await waitFor(
        () => {
          const win = appWindow(c);
          return win && win.id !== st.oldRoot && childrenOf(c, win.id).length >= 4 ? win : null;
        },
        'app Register lại + cây hiển thị lại',
        18000
      );
      const kids = childrenOf(c, w.id);
      const count = kids.find((n) => n.role === 'Label' && n.label === 'Count: 0');
      const note = kids.find(
        (n) => n.role === 'TextField' && n.value && n.value.kind === 'Text' && n.value.value === 'ViFastOs'
      );
      if (!count || !note) throw new Error('cây sau relaunch không đúng (thiếu Count: 0/TextField ViFastOs)');
      const proc = await waitFor(() => processLabel(c), 'Processes sau relaunch', 5000);
      return `relaunch (Register lại kênh mới) Window id=${w.id}≠${st.oldRoot} Count: 0 + TextField ViFastOs + ${proc}; seq=${c.state.seq}`;
    });
  } else {
    await runCheck(4, async () => {
      const oldRoot = (appWindow(c) || { id: 0 }).id;
      const deadline = Date.now() + 14000;
      for (;;) {
        const win = appWindow(c);
        if (!win) return `crash: app Window cũ (root=${oldRoot}) bị gỡ khỏi cây WS; seq=${c.state.seq}`;
        if (Date.now() >= deadline) throw new Error(`app Window còn sau ${8000}ms (root=${win.id})`);
        await sleep(50);
      }
    });
    await runCheck(5, async () => {
      sendAction(c, { kind: 'Session', op: { kind: 'Heartbeat' } }, 9);
      await waitEvent(c, { kind: 'Ack', action_id: 9 }, { what: 'Ack Session Heartbeat (gateway sống)' });
      return 'gateway còn sống sau app fault: Session Heartbeat ⇒ Ack, WS không rớt';
    });
    await runCheck(6, async () => {
      const label = await waitFor(
        () => {
          const l = processLabel(c);
          return l && / state=Inactive$/.test(l) ? l : null;
        },
        'Processes cập nhật state=Inactive của app sau fault',
        8000
      );
      return `Processes vẫn thấy app pid thật sau fault, state chuyển Ready→Inactive: ${label}`;
    });
  }
  c.sock.close();
  process.exit(failures === 0 ? 0 : 1);
}

main().catch((e) => {
  console.log('# fatal: ' + String((e && e.stack) || e));
  process.exit(2);
});
