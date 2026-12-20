#!/usr/bin/env node
// SPDX-License-Identifier: MIT OR Apache-2.0
// **KT-845** (`DM-05`) — driver cho `test/boot/desktop-lease-timeout.sh`.
//
// Kịch bản (WebSocket thật **guest-direct**, token qua `Sec-WebSocket-Protocol` + serial log):
//   * A (`Remote`/`Agent` qua WS như mọi client) lấy writer lease.
//   * A **ngừng gửi mọi envelope** nhưng **không đóng WS**; B vẫn gửi `Heartbeat` mỗi giây.
//     TTL guest là 15 s (150 tick × 100 ms): A phải mất lease trong 15–18 s **dù B heartbeat**,
//     và không được mất trước 14 s (không nới/không cắt TTL).
//   * B nhận `Event::Lease { holder: null }` rồi `RequestWrite` thành công.
//   * Ca kill: một tiến trình con (helper) giữ lease; cha `SIGKILL` nó ⇒ lease phải nhả
//     ngay (≤ 5 s) và B xin lại được.
//   * Đọc serial: marker `# [UIGW] lease holder=...`, `stats ... heap=used/65536`, không PANIC.
//
// In `RESULT <n> ok|fail <chi tiết>` cho check 2..5 (check 1 boot do bash in).
//
// Dùng:
//   node test/boot/lib/desktop_lease.js --url ws://127.0.0.1:PORT/ws --token vf1_… --serial SERIAL_LOG \
//     --proto tools/vifast-uigw/web/proto.js
// (chế độ helper nội bộ: `node desktop_lease.js helper <url> <token> <proto>`)
// **KT-865b** — token qua `Sec-WebSocket-Protocol`; URL `/ws` không query/role.
'use strict';

const fs = require('fs');
const path = require('path');
const { spawn } = require('child_process');

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

function parseArgs(argv) {
  const out = {};
  for (let i = 0; i < argv.length; i++) {
    const a = argv[i];
    if (!a.startsWith('--') || i + 1 >= argv.length) {
      process.stderr.write('desktop_lease.js: cờ sai: ' + a + '\n');
      process.exit(2);
    }
    out[a.slice(2)] = argv[++i];
  }
  return out;
}

// ------------------------------------------------------------------ helper mode (kill test)
async function helperMain(url, token, proto) {
  const P = require(path.resolve(proto));
  const events = [];
  let sock;
  try {
    sock = new WebSocket(url, ['vifast-ui', 'vifast-token.' + token]);
  } catch (e) {
    process.stderr.write('helper: WS error ' + e.message + '\n');
    process.exit(1);
  }
  sock.binaryType = 'arraybuffer';
  sock.addEventListener('message', (m) => {
    let bytes = null;
    if (m.data instanceof ArrayBuffer) bytes = new Uint8Array(m.data);
    else if (ArrayBuffer.isView(m.data)) bytes = new Uint8Array(m.data.buffer, m.data.byteOffset, m.data.byteLength);
    if (!bytes) return;
    try {
      events.push(P.decodeEvent(bytes));
    } catch (_) {
      /* bỏ khung hỏng */
    }
  });
  await new Promise((resolve, reject) => {
    const timer = setTimeout(() => reject(new Error('open timeout')), 6000);
    sock.addEventListener('open', () => {
      clearTimeout(timer);
      resolve();
    });
    sock.addEventListener('error', () => {
      clearTimeout(timer);
      reject(new Error('ws error'));
    });
  });
  const send = (action_id, action) => {
    sock.send(P.encodeEnvelope({ action_id, expected_version: null, action }));
  };
  const matchVal = (actual, spec) => {
    if (spec === null || typeof spec !== 'object') return actual === spec;
    if (Array.isArray(spec)) {
      return Array.isArray(actual) && spec.every((s, i) => matchVal(actual[i], s));
    }
    if (actual === null || typeof actual !== 'object') return false;
    for (const k of Object.keys(spec)) {
      if (!(k in actual) || !matchVal(actual[k], spec[k])) return false;
    }
    return true;
  };
  const waitEv = async (spec, since, timeoutMs) => {
    const deadline = Date.now() + timeoutMs;
    for (;;) {
      for (let i = since; i < events.length; i++) {
        if (matchVal(events[i], spec)) return events[i];
      }
      if (Date.now() >= deadline) return null;
      await sleep(20);
    }
  };
  console.error('helper: open');
  const mark = events.length;
  send(1, { kind: 'Session', op: { kind: 'Attach', last_seq: null } });
  if (!(await waitEv({ kind: 'Ack', action_id: 1 }, mark, 5000))) {
    process.stderr.write('helper: no Ack Attach\n');
    process.exit(1);
  }
  const mark2 = events.length;
  send(2, { kind: 'Session', op: { kind: 'RequestWrite' } });
  const lease = await waitEv({ kind: 'Lease', holder: { actor: { kind: 'Agent' } } }, mark2, 5000);
  const ack = await waitEv({ kind: 'Ack', action_id: 2 }, mark2, 5000);
  if (!lease || !ack) {
    process.stderr.write('helper: RequestWrite không được cấp\n');
    process.exit(1);
  }
  process.stdout.write('HELPER_READY\n');
  setInterval(() => {}, 1000); // giữ socket tới khi bị SIGKILL
}

// ------------------------------------------------------------------ main driver
async function main() {
  const args = parseArgs(process.argv.slice(2));
  if (!args.url || !args.token || !args.serial || !args.proto) {
    process.stderr.write('desktop_lease.js: cần --url --token --serial --proto\n');
    process.exit(2);
  }
  if (!/^wss?:\/\/[^/]+\/ws$/.test(args.url)) {
    process.stderr.write('desktop_lease.js: --url phải là ws(s)://HOST:PORT/ws (không query/role)\n');
    process.exit(2);
  }
  const P = require(path.resolve(args.proto));
  const events = []; // { conn, ev, at }
  let connSeq = 0;

  function serialText() {
    try {
      return fs.readFileSync(args.serial, 'latin1');
    } catch (_) {
      return '';
    }
  }

  function connect(tag) {
    return new Promise((resolve, reject) => {
      const conn = tag + ':' + ++connSeq;
      let sock;
      try {
        sock = new WebSocket(args.url, ['vifast-ui', 'vifast-token.' + args.token]);
      } catch (e) {
        reject(e);
        return;
      }
      sock.binaryType = 'arraybuffer';
      const timer = setTimeout(() => reject(new Error('WS open timeout ' + conn)), 6000);
      sock.addEventListener('open', () => {
        clearTimeout(timer);
        resolve({ conn, sock });
      });
      sock.addEventListener('message', (m) => {
        let bytes = null;
        if (m.data instanceof ArrayBuffer) bytes = new Uint8Array(m.data);
        else if (ArrayBuffer.isView(m.data)) bytes = new Uint8Array(m.data.buffer, m.data.byteOffset, m.data.byteLength);
        if (!bytes) return;
        try {
          events.push({ conn, ev: P.decodeEvent(bytes), at: Date.now() });
        } catch (_) {
          /* bỏ khung hỏng */
        }
      });
      sock.addEventListener('error', () => {
        clearTimeout(timer);
        reject(new Error('WS error ' + conn));
      });
    });
  }

  function send(c, action_id, action) {
    c.sock.send(P.encodeEnvelope({ action_id, expected_version: null, action }));
  }

  async function waitEvent(pred, since, timeoutMs, what) {
    const deadline = Date.now() + timeoutMs;
    for (;;) {
      for (let i = since; i < events.length; i++) {
        if (pred(events[i].ev, events[i])) return { i, ...events[i] };
      }
      if (Date.now() >= deadline) {
        throw new Error(`timeout ${timeoutMs}ms chờ ${what}`);
      }
      await sleep(20);
    }
  }

  function leaseNoneSince(since) {
    for (let i = since; i < events.length; i++) {
      const ev = events[i].ev;
      if (ev.kind === 'Lease' && ev.holder === null) return events[i];
    }
    return null;
  }

  function countAcksSince(actionIds, since, conn) {
    let n = 0;
    for (let i = since; i < events.length; i++) {
      const e = events[i];
      if (e.conn === conn && e.ev.kind === 'Ack' && actionIds.includes(e.ev.action_id)) n++;
    }
    return n;
  }

  const results = [];
  async function runCheck(n, fn) {
    try {
      const detail = await fn();
      results.push(n);
      console.log(`RESULT ${n} ok ${detail}`);
    } catch (e) {
      console.log(`RESULT ${n} fail ${String(e.message || e).replace(/\r?\n/g, ' ')}`);
    }
  }

  // ---- mở 2 WS client + attach -------------------------------------------------------
  const A = await connect('A');
  const B = await connect('B');
  try {
    await waitEvent((ev) => ev.kind === 'Hello', 0, 4000, 'Hello replay A');
    await waitEvent((ev) => ev.kind === 'Hello', 0, 4000, 'Hello replay B');
  } catch (e) {
    console.log('# driver: ' + e.message);
  }
  let mark = events.length;
  send(A, 1001, { kind: 'Session', op: { kind: 'Attach', last_seq: null } });
  await waitEvent((ev) => ev.kind === 'Ack' && ev.action_id === 1001, mark, 5000, 'Ack Attach A');
  mark = events.length;
  send(B, 2001, { kind: 'Session', op: { kind: 'Attach', last_seq: null } });
  await waitEvent((ev) => ev.kind === 'Ack' && ev.action_id === 2001, mark, 5000, 'Ack Attach B');

  // ---- check 2 + 3: A giữ lease, A im lặng, B heartbeat đều --------------------------
  const tReq = Date.now();
  const markReq = events.length;
  send(A, 1002, { kind: 'Session', op: { kind: 'RequestWrite' } });
  try {
    await waitEvent(
      (ev) => ev.kind === 'Lease' && ev.holder && ev.holder.actor && ev.holder.actor.kind === 'Agent',
      markReq,
      5000,
      'Lease(Some) cấp cho A'
    );
    await waitEvent(
      (ev) => ev.kind === 'Ack' && ev.action_id === 1002,
      markReq,
      5000,
      'Ack RequestWrite A'
    );
  } catch (e) {
    console.log('# driver: setup RequestWrite A: ' + e.message);
  }

  await runCheck(2, async () => {
    const hbIds = [];
    let hbNext = 2100;
    let early = null;
    const ackAtStart = events.length;
    while (Date.now() - tReq < 14000) {
      if (Date.now() - tReq >= 1000 * (hbIds.length + 1) && hbIds.length < 14) {
        const aid = hbNext++;
        hbIds.push(aid);
        if (B.sock.readyState === 1) {
          send(B, aid, { kind: 'Session', op: { kind: 'Heartbeat' } });
        }
      }
      const none = leaseNoneSince(markReq);
      if (none) {
        early = none.at - tReq;
        break;
      }
      if (A.sock.readyState !== 1) throw new Error('A đóng WS ngoài ý muốn (phải giữ mở)');
      await sleep(100);
    }
    if (early !== null) {
      throw new Error(`Lease None sớm sau ${early} ms (< 14000 ms) dù TTL 15 s`);
    }
    // chờ thêm chút để Ack các heartbeat cuối về
    await sleep(700);
    const acks = countAcksSince(hbIds, ackAtStart, B.conn);
    if (acks < 10) {
      throw new Error(`chỉ nhận ${acks}/${hbIds.length} Ack Heartbeat của B trong 14 s`);
    }
    const none = leaseNoneSince(markReq);
    if (none) {
      const ms = none.at - tReq;
      if (ms < 14500) throw new Error(`Lease None sớm ${ms} ms (< 14500 ms)`);
      return `B gửi ${hbIds.length} Heartbeat, nhận ${acks} Ack; Lease None ở ${ms} ms (chưa quá sớm)`;
    }
    return `B gửi ${hbIds.length} Heartbeat, nhận ${acks} Ack tới 14 s; A vẫn giữ lease (đúng TTL)`;
  });

  await runCheck(3, async () => {
    const deadline = tReq + 18000;
    let none = leaseNoneSince(markReq);
    while (!none && Date.now() < deadline) {
      await sleep(20);
      none = leaseNoneSince(markReq);
    }
    if (!none) {
      const remaining = Math.max(0, deadline - Date.now());
      void remaining;
      throw new Error(
        `không nhận Event::Lease { holder: null } trong 18 s (TTL 15 s; B heartbeat không được kéo dài A)`
      );
    }
    const ms = none.at - tReq;
    if (ms < 14500 || ms > 18000) {
      throw new Error(`Lease None ở ${ms} ms ngoài cửa sổ 14500–18000 ms`);
    }
    const markB = events.length;
    send(B, 2002, { kind: 'Session', op: { kind: 'RequestWrite' } });
    await waitEvent((ev) => ev.kind === 'Ack' && ev.action_id === 2002, markB, 3000, 'Ack RequestWrite B');
    const leaseB = await waitEvent(
      (ev) => ev.kind === 'Lease' && ev.holder && ev.holder.actor && ev.holder.actor.kind === 'Agent',
      markB,
      3000,
      'Lease(Some) cho B sau khi A hết'
    );
    return `Lease None sau ${ms} ms (TTL 15 s, cửa sổ 14.5–18 s); B RequestWrite → Ack + Lease seq=${leaseB.ev.seq} holder=${leaseB.ev.holder.actor.kind}`;
  });

  await runCheck(4, async () => {
    // B nhả lease trước khi helper xin.
    const markRel = events.length;
    if (B.sock.readyState === 1) {
      send(B, 2003, { kind: 'Session', op: { kind: 'ReleaseWrite' } });
      await waitEvent((ev) => ev.kind === 'Ack' && ev.action_id === 2003, markRel, 3000, 'Ack ReleaseWrite B');
    }
    // chờ Lease None (nếu có) rồi spawn helper giữ lease
    await sleep(150);
    const markH = events.length;
    const child = spawn(process.execPath, [__filename, 'helper', args.url, args.token, args.proto], {
      stdio: ['ignore', 'pipe', 'pipe'],
    });
    let out = '';
    let err = '';
    child.stdout.on('data', (d) => (out += d.toString()));
    child.stderr.on('data', (d) => (err += d.toString()));
    const readyDeadline = Date.now() + 8000;
    while (!out.includes('HELPER_READY') && Date.now() < readyDeadline && child.exitCode === null) {
      await sleep(50);
    }
    if (!out.includes('HELPER_READY')) {
      try {
        child.kill('SIGKILL');
      } catch (_) {
        /* ignore */
      }
      throw new Error('helper không giữ được lease: ' + (err || out).replace(/\r?\n/g, ' '));
    }
    await waitEvent(
      (ev) => ev.kind === 'Lease' && ev.holder && ev.holder.actor && ev.holder.actor.kind === 'Agent',
      markH,
      3000,
      'Lease(Some) cho helper'
    );
    // kill đột ngột: SIGKILL tiến trình helper (socket chết, không có Close/ReleaseWrite)
    const tKill = Date.now();
    const markK = events.length;
    child.kill('SIGKILL');
    await new Promise((resolve) => {
      if (child.exitCode !== null || child.signalCode !== null) resolve();
      else child.once('exit', () => resolve());
    });
    let none = leaseNoneSince(markK);
    const deadline = tKill + 5000;
    while (!none && Date.now() < deadline) {
      await sleep(20);
      none = leaseNoneSince(markK);
    }
    if (!none) {
      throw new Error('không nhận Lease None trong 5 s sau khi kill WS giữ lease');
    }
    const ms = none.at - tKill;
    // B xin lại được ngay
    const markB = events.length;
    send(B, 2004, { kind: 'Session', op: { kind: 'RequestWrite' } });
    await waitEvent((ev) => ev.kind === 'Ack' && ev.action_id === 2004, markB, 3000, 'Ack RequestWrite B sau kill');
    await waitEvent(
      (ev) => ev.kind === 'Lease' && ev.holder && ev.holder.actor && ev.holder.actor.kind === 'Agent',
      markB,
      3000,
      'Lease(Some) cho B sau kill'
    );
    return `SIGKILL helper giữ lease → Lease None sau ${ms} ms; B RequestWrite lại thành công`;
  });

  await runCheck(5, async () => {
    const text = serialText();
    const stats = [...text.matchAll(/# \[UIGW\] stats audit=(\d+) seq=(\d+) heap=(\d+)\/(\d+)/g)];
    if (stats.length === 0) throw new Error('không thấy marker # [UIGW] stats ... heap=');
    const last = stats[stats.length - 1];
    const used = Number(last[3]);
    const cap = Number(last[4]);
    if (cap !== 65536) throw new Error(`heap cap=${cap} (phải 65536)`);
    if (!(used < 60000)) throw new Error(`heap used=${used} >= 60000 (cap ${cap})`);
    if (/PANIC|panic!|alloc fail/.test(text)) {
      throw new Error('serial có PANIC/alloc fail');
    }
    const noneMarkers = [...text.matchAll(/# \[UIGW\] lease holder=none seq=\d+/g)].length;
    const agentMarkers = [...text.matchAll(/# \[UIGW\] lease holder=agent seq=\d+/g)].length;
    if (noneMarkers < 1 || agentMarkers < 1) {
      throw new Error(`thiếu marker lease: none=${noneMarkers} agent=${agentMarkers}`);
    }
    return `stats cuối audit=${last[1]} seq=${last[2]} heap=${used}/${cap} (<60000, cap=65536); marker lease agent=${agentMarkers} none=${noneMarkers}; không PANIC`;
  });

  console.log(`# driver: xong ${results.length}/4 check (2..5); event log=${events.length}`);
  process.exit(results.length === 4 ? 0 : 1);
}

if (process.argv[2] === 'helper') {
  helperMain(process.argv[3], process.argv[4], process.argv[5]).catch((e) => {
    process.stderr.write('helper: ' + (e && e.stack ? e.stack : e) + '\n');
    process.exit(1);
  });
} else {
  main().catch((e) => {
    console.log('# driver lỗi: ' + (e && e.stack ? e.stack : e).toString().replace(/\r?\n/g, ' '));
    process.exit(1);
  });
}
