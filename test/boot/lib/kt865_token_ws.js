#!/usr/bin/env node
// SPDX-License-Identifier: MIT OR Apache-2.0
// **`KT-865`** — driver QEMU cho auth core: Local mint token qua phím native (`alt-p`/`alt-t`/
// `alt-r`) + WS `Authorization: Bearer` (token → actor), token giả/query bị từ chối, thu hồi
// đóng kết nối, token ngắn hạn hết hạn đóng kết nối, và token không lộ trong marker serial.
//
// In `RESULT <id> ok|fail <chi tiết>`; harness `test/boot/kt865-auth.sh` in TAP. Dùng WS thô
// qua `net` (để đặt được header `Authorization`) + codec `tools/vifast-uigw/web/proto.js`.
'use strict';

const crypto = require('crypto');
const fs = require('fs');
const net = require('net');
const path = require('path');

function usage() {
  process.stderr.write(
    'dùng: kt865_token_ws.js --host H --port N --monitor <hmp-sock> --serial <log> --proto <proto.js>\n'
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
if (!args.host || !args.port || !args.monitor || !args.serial || !args.proto) {
  usage();
  process.exit(2);
}
const P = require(path.resolve(args.proto));
const HOST = args.host;
const PORT = Number(args.port);
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const diag = (msg) => console.log('# ' + String(msg).replace(/\r?\n/g, ' '));

function serialText() {
  try {
    return fs.readFileSync(args.serial, 'latin1');
  } catch (_) {
    return '';
  }
}

let serialPos = 0;

async function waitSerial(pattern, timeoutMs, what) {
  const re = new RegExp(pattern);
  const deadline = Date.now() + (timeoutMs || 5000);
  for (;;) {
    const text = serialText().slice(serialPos);
    const m = re.exec(text);
    if (m) {
      const at = serialPos + m.index;
      const end = at + m[0].length;
      serialPos = end;
      return { match: m, full: m[0], at, end };
    }
    if (Date.now() >= deadline) {
      throw new Error(`timeout chờ serial ${what || pattern}`);
    }
    await sleep(50);
  }
}

// ------------------------------------------------------------------ HMP monitor (sendkey)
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
      }, timeoutMs || 4000);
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
    await this.waitPrompt(3000);
    await sleep(gapMs === undefined ? 80 : gapMs);
  }
  close() {
    try {
      if (this.sock) this.sock.end();
    } catch (_) {
      /* ignore */
    }
  }
}

// ------------------------------------------------------------------ raw HTTP / WS
function handshakeRequest(pathname, token) {
  const key = crypto.randomBytes(16).toString('base64');
  let req =
    `GET ${pathname} HTTP/1.1\r\nHost: ${HOST}:${PORT}\r\nUpgrade: websocket\r\n` +
    `Connection: Upgrade\r\nSec-WebSocket-Key: ${key}\r\nSec-WebSocket-Version: 13\r\n`;
  if (token !== null && token !== undefined) req += `Authorization: Bearer ${token}\r\n`;
  req += '\r\n';
  return req;
}

/// Bắt tay thô: trả status line + head; luôn đóng socket ngay sau head (dùng cho ca 403).
function rawHandshake(pathname, token, timeoutMs) {
  return new Promise((resolve) => {
    let buf = '';
    let done = false;
    let sock;
    const finish = (timedOut) => {
      if (done) return;
      done = true;
      clearTimeout(timer);
      try {
        if (sock) sock.destroy();
      } catch (_) {
        /* ignore */
      }
      resolve({ head: buf, timedOut: !!timedOut });
    };
    const timer = setTimeout(() => finish(true), timeoutMs || 3000);
    try {
      sock = net.createConnection({ host: HOST, port: PORT });
    } catch (_) {
      finish(false);
      return;
    }
    sock.on('connect', () => {
      sock.write(handshakeRequest(pathname, token));
    });
    sock.on('data', (d) => {
      buf += d.toString('latin1');
      if (buf.includes('\r\n\r\n')) finish(false);
    });
    sock.on('error', () => finish(false));
    sock.on('close', () => finish(false));
  });
}

async function expect403(pathname, token, what) {
  const r = await rawHandshake(pathname, token, 3000);
  const line = r.head.split('\r\n')[0] || '(rỗng)';
  if (!r.head.startsWith('HTTP/1.1 403 Forbidden')) {
    throw new Error(`${what}: phải 403, nhận ${line}${r.timedOut ? ' (timeout)' : ''}`);
  }
  if (r.head.includes('Sec-WebSocket-Accept')) {
    throw new Error(`${what}: không được 101/Accept`);
  }
}

class RawWs {
  constructor(token) {
    this.token = token;
    this.events = [];
    this.buf = Buffer.alloc(0);
    this.closed = false;
    this.closeWhy = '';
    this.closeResolvers = [];
    this.sock = null;
  }
  async open(pathname, timeoutMs) {
    return new Promise((resolve, reject) => {
      const sock = net.createConnection({ host: HOST, port: PORT });
      this.sock = sock;
      let rawbuf = Buffer.alloc(0);
      let handshaken = false;
      const timer = setTimeout(() => {
        try {
          sock.destroy();
        } catch (_) {
          /* ignore */
        }
        reject(new Error('WS open timeout'));
      }, timeoutMs || 6000);
      sock.on('connect', () => {
        sock.write(handshakeRequest(pathname, this.token));
      });
      sock.on('data', (d) => {
        if (handshaken) {
          this._onBytes(d);
          return;
        }
        rawbuf = Buffer.concat([rawbuf, d]);
        const idx = rawbuf.indexOf('\r\n\r\n');
        if (idx < 0) return;
        const head = rawbuf.subarray(0, idx + 4).toString('latin1');
        const rest = rawbuf.subarray(idx + 4);
        handshaken = true;
        clearTimeout(timer);
        if (!head.startsWith('HTTP/1.1 101 Switching Protocols')) {
          this._markClosed('handshake-fail');
          try {
            sock.destroy();
          } catch (_) {
            /* ignore */
          }
          reject(new Error('handshake không 101: ' + (head.split('\r\n')[0] || '?')));
          return;
        }
        if (!head.includes('Sec-WebSocket-Accept')) {
          reject(new Error('101 thiếu Sec-WebSocket-Accept'));
          return;
        }
        resolve();
        if (rest.length) this._onBytes(rest);
      });
      sock.on('error', (e) => {
        if (!handshaken) {
          clearTimeout(timer);
          reject(e);
        }
      });
      sock.on('end', () => this._markClosed('tcp-end'));
      sock.on('close', () => this._markClosed('tcp-close'));
    });
  }
  _markClosed(why) {
    if (this.closed) return;
    this.closed = true;
    this.closeWhy = why;
    const list = this.closeResolvers;
    this.closeResolvers = [];
    for (const r of list) r(why);
  }
  waitClose(timeoutMs) {
    if (this.closed) return Promise.resolve(this.closeWhy || 'closed');
    return new Promise((resolve, reject) => {
      const timer = setTimeout(() => reject(new Error('timeout chờ WS đóng')), timeoutMs || 5000);
      this.closeResolvers.push((why) => {
        clearTimeout(timer);
        resolve(why);
      });
    });
  }
  _onBytes(chunk) {
    this.buf = Buffer.concat([this.buf, chunk]);
    this._parse();
  }
  _parse() {
    while (this.buf.length >= 2) {
      const b0 = this.buf[0];
      const b1 = this.buf[1];
      const opcode = b0 & 0x0f;
      const masked = (b1 & 0x80) !== 0;
      let len = b1 & 0x7f;
      let off = 2;
      if (len === 126) {
        if (this.buf.length < 4) return;
        len = this.buf.readUInt16BE(2);
        off = 4;
      } else if (len === 127) {
        if (this.buf.length < 10) return;
        len = Number(this.buf.readBigUInt64BE(2));
        off = 10;
      }
      let mask = null;
      if (masked) {
        if (this.buf.length < off + 4) return;
        mask = this.buf.subarray(off, off + 4);
        off += 4;
      }
      if (this.buf.length < off + len) return;
      const payload = Buffer.from(this.buf.subarray(off, off + len));
      if (mask) {
        for (let i = 0; i < payload.length; i++) payload[i] ^= mask[i % 4];
      }
      this.buf = this.buf.subarray(off + len);
      if (opcode === 0x1 || opcode === 0x2) {
        try {
          this.events.push(P.decodeEvent(new Uint8Array(payload)));
        } catch (e) {
          this.decodeErrors = (this.decodeErrors || 0) + 1;
        }
      } else if (opcode === 0x8) {
        this._markClosed('ws-close');
      } else if (opcode === 0x9) {
        this._sendFrame(0xa, payload);
      }
    }
  }
  _sendFrame(opcode, payload) {
    const mask = crypto.randomBytes(4);
    let header;
    if (payload.length < 126) {
      header = Buffer.from([0x80 | opcode, 0x80 | payload.length]);
    } else if (payload.length < 65536) {
      header = Buffer.alloc(4);
      header[0] = 0x80 | opcode;
      header[1] = 0x80 | 126;
      header.writeUInt16BE(payload.length, 2);
    } else {
      header = Buffer.alloc(10);
      header[0] = 0x80 | opcode;
      header[1] = 0x80 | 127;
      header.writeBigUInt64BE(BigInt(payload.length), 2);
    }
    const masked = Buffer.from(payload);
    for (let i = 0; i < masked.length; i++) masked[i] ^= mask[i % 4];
    this.sock.write(Buffer.concat([header, mask, masked]));
  }
  sendEnvelope(env) {
    this._sendFrame(0x2, Buffer.from(P.encodeEnvelope(env)));
  }
  async waitEvent(pred, timeoutMs, since, what) {
    const start = since === undefined ? 0 : since;
    const deadline = Date.now() + (timeoutMs || 5000);
    for (;;) {
      for (let i = start; i < this.events.length; i++) {
        if (pred(this.events[i])) return this.events[i];
      }
      if (Date.now() >= deadline) {
        throw new Error(`timeout chờ event ${what || '?'} (có ${this.events.length - start} mới)`);
      }
      await sleep(25);
    }
  }
  close() {
    try {
      if (this.sock) this.sock.destroy();
    } catch (_) {
      /* ignore */
    }
  }
}

// ------------------------------------------------------------------ checks
let failures = 0;
function emit(id, status, detail) {
  console.log(`RESULT ${id} ${status} ${String(detail).replace(/\r?\n/g, ' ')}`);
  if (status === 'fail') failures++;
}

async function main() {
  const monitor = new Monitor(args.monitor);
  await monitor.connect(5000);
  serialPos = serialText().length;
  const tokens = [];

  // ---- 1: mint token Agent qua phím Local (alt-p) + RNG guest + audit durable ------------
  let agent;
  try {
    await monitor.sendkey('alt-p');
    const r = await waitSerial(
      '# \\[LOCAL\\] pair mint id=(\\d+) actor=(agent|remote):(\\d+) profile=([a-z-]+) ttl=(\\d+) token=(vf1_[0-9a-f]{64})',
      6000,
      'pair mint (alt-p)'
    );
    agent = {
      id: Number(r.match[1]),
      kind: r.match[2],
      actorId: Number(r.match[3]),
      profile: r.match[4],
      ttl: Number(r.match[5]),
      token: r.match[6],
    };
    tokens.push({ token: agent.token, line: r.full });
    if (agent.kind !== 'agent' || agent.profile !== 'agent') {
      throw new Error(`profile phải agent, nhận ${agent.kind}/${agent.profile}`);
    }
    if (agent.actorId < 2) throw new Error(`actor id phải >= 2 (Agent(1) reserve), nhận ${agent.actorId}`);
    if (agent.token.length !== 68) throw new Error('token phải 68 ký tự');
    if (agent.ttl !== 36000) throw new Error(`ttl mặc định phải 36000, nhận ${agent.ttl}`);
    await waitSerial('# \\[UIGW\\] audit-durable seq=\\d+ ok=1', 4000, 'audit-durable mint');
    const uigw = serialText()
      .split('\n')
      .filter((l) => l.includes('[UIGW]'));
    if (uigw.some((l) => l.includes(agent.token))) {
      throw new Error('token lộ trong dòng [UIGW]');
    }
    emit(1, 'ok', `id=${agent.id} actor=agent:${agent.actorId} ttl=${agent.ttl} len=${agent.token.length}`);
  } catch (e) {
    emit(1, 'fail', e.message);
    return;
  }

  // ---- 2 + 3: WS token (actor từ token) + token giả/query bị từ chối ----------------------
  let ws = null;
  try {
    ws = new RawWs(agent.token);
    await ws.open('/ws', 6000);
    const hello = await ws.waitEvent((e) => e.kind === 'Hello', 4000, 0, 'Hello');
    if (hello.actor.kind !== 'Agent' || hello.actor.id !== agent.actorId) {
      throw new Error(`Hello actor phải Agent(${agent.actorId}), nhận ${JSON.stringify(hello.actor)}`);
    }
    const before = ws.events.length;
    ws.sendEnvelope({
      action_id: 1,
      expected_version: null,
      action: { kind: 'Session', op: { kind: 'Attach', last_seq: null } },
    });
    await ws.waitEvent((e) => e.kind === 'Ack' && e.action_id === 1, 4000, before, 'Ack Attach');
    const beforeLease = ws.events.length;
    ws.sendEnvelope({
      action_id: 2,
      expected_version: null,
      action: { kind: 'Session', op: { kind: 'RequestWrite' } },
    });
    await ws.waitEvent(
      (e) => e.kind === 'Lease' && e.holder && e.holder.actor.kind === 'Agent' && e.holder.actor.id === agent.actorId,
      4000,
      beforeLease,
      'Lease Agent từ token'
    );
    await ws.waitEvent((e) => e.kind === 'Ack' && e.action_id === 2, 4000, beforeLease, 'Ack RequestWrite');
    const serialLease = await waitSerial('# \\[UIGW\\] lease holder=agent', 4000, 'lease holder=agent');
    emit(2, 'ok', `Hello=Agent(${agent.actorId}) Attach=Ack RequestWrite=Lease+${serialLease.full.replace('# [UIGW] ', '')}`);

    await expect403('/ws', `vf1_${'0'.repeat(64)}`, 'token giả');
    await expect403('/ws?role=agent&id=7', agent.token, 'token + query role');
    await expect403('/ws?role=local', agent.token, 'token + role=local');
    await expect403('/ws?role=agent&id=7', `vf1_${'0'.repeat(64)}`, 'token giả + query role');
    emit(3, 'ok', 'fake/token+query/token+role=local ⇒ 403, không 101');
  } catch (e) {
    if (ws) ws.close();
    emit(2, 'fail', e.message);
    emit(3, 'fail', 'không chạy do lỗi check 2');
    return;
  }

  // ---- 4: Local thu hồi (alt-r) đóng WS + token cũ bị từ chối ----------------------------
  try {
    await monitor.sendkey('alt-r');
    const rev = await waitSerial('# \\[LOCAL\\] pair revoke ok=(\\d+) fail=(\\d+) unaudited=(\\d+)', 5000, 'pair revoke');
    const okCount = Number(rev.match[1]);
    const failCount = Number(rev.match[2]);
    if (okCount < 1 || failCount !== 0) {
      throw new Error(`revoke phải ok>=1 fail=0, nhận ok=${okCount} fail=${failCount}`);
    }
    const why = await ws.waitClose(5000);
    ws = null;
    await expect403('/ws', agent.token, 'token đã thu hồi');
    emit(4, 'ok', `revoke ok=${okCount} đóng WS (${why}) + token cũ 403`);
  } catch (e) {
    if (ws) ws.close();
    emit(4, 'fail', e.message);
    return;
  }

  // ---- 5: token Remote-ro ngắn hạn (alt-t): scope từ token + hết hạn đóng kết nối -------
  let remote = null;
  try {
    await monitor.sendkey('alt-t');
    const r = await waitSerial(
      '# \\[LOCAL\\] pair mint id=(\\d+) actor=(agent|remote):(\\d+) profile=([a-z-]+) ttl=(\\d+) token=(vf1_[0-9a-f]{64})',
      6000,
      'pair mint remote (alt-t)'
    );
    remote = {
      id: Number(r.match[1]),
      kind: r.match[2],
      actorId: Number(r.match[3]),
      profile: r.match[4],
      ttl: Number(r.match[5]),
      token: r.match[6],
    };
    tokens.push({ token: remote.token, line: r.full });
    if (remote.kind !== 'remote' || remote.profile !== 'remote-ro' || remote.ttl !== 100) {
      throw new Error(`remote-ro ttl=100, nhận ${remote.kind}/${remote.profile}/${remote.ttl}`);
    }
    const rws = new RawWs(remote.token);
    await rws.open('/ws', 6000);
    const hello = await rws.waitEvent((e) => e.kind === 'Hello', 4000, 0, 'Hello remote');
    if (hello.actor.kind !== 'Remote' || hello.actor.id !== remote.actorId) {
      throw new Error(`Hello actor phải Remote(${remote.actorId}), nhận ${JSON.stringify(hello.actor)}`);
    }
    const before = rws.events.length;
    rws.sendEnvelope({
      action_id: 1,
      expected_version: null,
      action: { kind: 'Session', op: { kind: 'Attach', last_seq: null } },
    });
    await rws.waitEvent((e) => e.kind === 'Ack' && e.action_id === 1, 4000, before, 'Ack Attach remote');
    const beforeReq = rws.events.length;
    rws.sendEnvelope({
      action_id: 2,
      expected_version: null,
      action: { kind: 'Session', op: { kind: 'RequestWrite' } },
    });
    await rws.waitEvent(
      (e) => e.kind === 'Rejected' && e.action_id === 2 && e.reason.kind === 'Forbidden',
      4000,
      beforeReq,
      'Forbidden RequestWrite Remote-ro'
    );
    if (rws.events.some((e) => e.kind === 'Lease' && e.holder)) {
      throw new Error('Remote-ro không được có lease');
    }
    const why = await rws.waitClose(16000);
    await expect403('/ws', remote.token, 'token hết hạn');
    emit(5, 'ok', `Hello=Remote(${remote.actorId}) RequestWrite=Forbidden; hết hạn đóng WS (${why}); token cũ 403`);
  } catch (e) {
    emit(5, 'fail', e.message);
    return;
  }

  // ---- 6: token chỉ xuất hiện ở dòng Local seat một lần, không ở marker/log khác --------
  try {
    const lines = serialText().split('\n');
    for (const t of tokens) {
      const hits = lines.filter((l) => l.includes(t.token));
      if (hits.length !== 1) throw new Error(`token phải xuất hiện đúng 1 dòng, nhận ${hits.length}`);
      if (!hits[0].startsWith('# [LOCAL] pair mint ')) {
        throw new Error('token xuất hiện ngoài dòng [LOCAL] pair mint');
      }
      const bad = lines.filter(
        (l) => l.includes(t.token) && (l.includes('[UIGW]') || l.startsWith('# term:') || l.includes('shell>'))
      );
      if (bad.length > 0) throw new Error('token lộ trong marker/shell');
    }
    emit(6, 'ok', `token xuất hiện đúng 1 lần/dòng [LOCAL] cho ${tokens.length} token; 0 hit [UIGW]/term`);
  } catch (e) {
    emit(6, 'fail', e.message);
  }
  monitor.close();
}

main()
  .then(() => {
    process.exit(failures === 0 ? 0 : 1);
  })
  .catch((e) => {
    console.error('# driver lỗi: ' + (e && e.message ? e.message : String(e)));
    process.exit(2);
  });
