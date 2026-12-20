#!/usr/bin/env node
// SPDX-License-Identifier: MIT OR Apache-2.0
// **`KT-867`** — driver QEMU cho TLS edge host-only (`tools/uigw-edge.py`): HTTPS static qua
// edge (TLS 1.2+, self-signed dev) + WSS `/ws` qua edge tới guest WS (token subprotocol/Bearer).
// Kiểm: (1) HTTPS GET `/`, `/app.js`, `/proto.js`, `/config.js` 200 qua edge; (2) WSS `/ws`
// token subprotocol ⇒ 101 + echo `vifast-ui` + Accept + Hello Agent(2) + Attach Ack/Snapshot;
// (3) WSS `/ws` Bearer ⇒ 101 + Hello; (4) WSS không token ⇒ 403 trước 101 (guest từ chối, edge
// không cấp quyền); (5) query `?role=...`/`?token=...` ⇒ 403; (6) token giả ⇒ 403.
// In `RESULT <id> ok|fail <chi tiết>`; không in token.
'use strict';

const crypto = require('crypto');
const fs = require('fs');
const path = require('path');
const tls = require('tls');

function usage() {
  process.stderr.write(
    'dùng: kt867_edge_ws.js --host H --port N --token <vf1_…> --proto <web/proto.js> ' +
      '--expect-config <wss-url>\n'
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
if (!args.host || !args.port || !args.token || !args.proto || !args['expect-config']) {
  usage();
  process.exit(2);
}
const P = require(path.resolve(args.proto));
const HOST = args.host;
const PORT = Number(args.port);
const TOKEN = args.token;
const EXPECT_CONFIG = args['expect-config'];
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const diag = (msg) => console.log('# ' + String(msg).replace(/\r?\n/g, ' '));

let failures = 0;
function emit(id, status, detail) {
  console.log(`RESULT ${id} ${status} ${String(detail).replace(/\r?\n/g, ' ')}`);
  if (status === 'fail') failures++;
}

function tlsConnect(timeoutMs) {
  return new Promise((resolve, reject) => {
    const sock = tls.connect({
      host: HOST,
      port: PORT,
      servername: 'localhost',
      rejectUnauthorized: false,
    });
    const timer = setTimeout(() => {
      try {
        sock.destroy();
      } catch (_) {
        /* ignore */
      }
      reject(new Error('TLS connect timeout'));
    }, timeoutMs || 5000);
    sock.once('secureConnect', () => {
      clearTimeout(timer);
      resolve(sock);
    });
    sock.once('error', (e) => {
      clearTimeout(timer);
      reject(e);
    });
  });
}

function rawTlsExchange(requestBuf, timeoutMs) {
  return new Promise((resolve, reject) => {
    let buf = Buffer.alloc(0);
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
    let sock;
    const timer = setTimeout(finish, timeoutMs || 6000);
    tlsConnect(timeoutMs)
      .then((s) => {
        sock = s;
        sock.on('data', (d) => {
          buf = Buffer.concat([buf, d]);
        });
        sock.on('end', finish);
        sock.on('close', finish);
        sock.on('error', () => finish());
        sock.write(requestBuf);
      })
      .catch((e) => {
        if (done) return;
        done = true;
        clearTimeout(timer);
        reject(e);
      });
  });
}

async function httpsGet(pathname) {
  const req =
    `GET ${pathname} HTTP/1.1\r\nHost: ${HOST}:${PORT}\r\n` +
    `Connection: close\r\n\r\n`;
  const raw = await rawTlsExchange(Buffer.from(req), 6000);
  const text = raw.toString('latin1');
  const idx = text.indexOf('\r\n\r\n');
  if (idx < 0) throw new Error(`không có header HTTP cho ${pathname}`);
  const head = text.slice(0, idx);
  const body = text.slice(idx + 4);
  return { head, status: head.split('\r\n')[0], body };
}

function handshakeReq(pathname, mode, token) {
  const key = crypto.randomBytes(16).toString('base64');
  let req =
    `GET ${pathname} HTTP/1.1\r\nHost: ${HOST}:${PORT}\r\nUpgrade: websocket\r\n` +
    `Connection: Upgrade\r\nSec-WebSocket-Key: ${key}\r\nSec-WebSocket-Version: 13\r\n`;
  if (mode === 'subprotocol' && token) {
    req += `Sec-WebSocket-Protocol: vifast-ui, vifast-token.${token}\r\n`;
  } else if (mode === 'bearer' && token) {
    req += `Authorization: Bearer ${token}\r\n`;
  }
  return req + '\r\n';
}

function rawTlsHandshake(pathname, mode, token, timeoutMs) {
  return new Promise((resolve, reject) => {
    let buf = '';
    let done = false;
    let sock;
    const finish = (res) => {
      if (done) return;
      done = true;
      clearTimeout(timer);
      try {
        if (sock) sock.destroy();
      } catch (_) {
        /* ignore */
      }
      resolve(res);
    };
    const timer = setTimeout(
      () => finish({ head: buf, timedOut: true }),
      timeoutMs || 4000
    );
    tlsConnect(timeoutMs)
      .then((s) => {
        sock = s;
        s.on('data', (d) => {
          buf += d.toString('latin1');
          if (buf.includes('\r\n\r\n')) finish({ head: buf, timedOut: false });
        });
        s.on('error', () => finish({ head: buf, timedOut: false }));
        s.on('close', () => finish({ head: buf, timedOut: false }));
        s.write(handshakeReq(pathname, mode, token));
      })
      .catch((e) => {
        if (done) return;
        done = true;
        clearTimeout(timer);
        reject(e);
      });
  });
}

async function expect403(pathname, mode, token, what) {
  const r = await rawTlsHandshake(pathname, mode, token, 5000);
  const line = (r.head || '').split('\r\n')[0] || '(rỗng)';
  if (!r.head.startsWith('HTTP/1.1 403 Forbidden')) {
    throw new Error(`${what}: phải 403, nhận ${line}${r.timedOut ? ' (timeout)' : ''}`);
  }
  if (r.head.includes('Sec-WebSocket-Accept') || r.head.includes('101')) {
    throw new Error(`${what}: không được 101/Accept`);
  }
}

class TlsWs {
  constructor(mode, token) {
    this.mode = mode;
    this.token = token;
    this.events = [];
    this.buf = Buffer.alloc(0);
    this.sock = null;
    this.closed = false;
  }

  async open(pathname, timeoutMs) {
    const sock = await tlsConnect(timeoutMs || 6000);
    this.sock = sock;
    return new Promise((resolve, reject) => {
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
      sock.on('data', (d) => {
        if (handshaken) {
          this.buf = Buffer.concat([this.buf, d]);
          this._parse();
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
        this.head = head;
        if (rest.length) {
          this.buf = Buffer.concat([this.buf, rest]);
          this._parse();
        }
        resolve(head);
      });
      sock.on('error', (e) => {
        if (!handshaken) {
          clearTimeout(timer);
          reject(e);
        }
      });
      sock.on('close', () => {
        this.closed = true;
      });
      sock.write(handshakeReq(pathname, this.mode, this.token));
    });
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
        this.closed = true;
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

async function main() {
  // ---- 1: HTTPS static qua edge -----------------------------------------------------------
  try {
    const idx = await httpsGet('/');
    if (!idx.status.includes('200 OK')) throw new Error(`GET / status=${idx.status}`);
    if (!idx.body.includes('id="token"') || !idx.body.includes('/config.js')) {
      throw new Error('index qua edge thiếu #token/config.js');
    }
    const app = await httpsGet('/app.js');
    if (!app.status.includes('200 OK') || !app.body.includes('VIFAST_ENDPOINT')) {
      throw new Error(`GET /app.js status=${app.status}`);
    }
    const proto = await httpsGet('/proto.js');
    if (!proto.status.includes('200 OK') || !proto.body.includes('VifastProto')) {
      throw new Error(`GET /proto.js status=${proto.status}`);
    }
    const config = await httpsGet('/config.js');
    if (!config.status.includes('200 OK')) throw new Error(`GET /config.js status=${config.status}`);
    if (!config.body.includes(EXPECT_CONFIG) || !config.body.includes("mode: 'guest-direct'")) {
      throw new Error(`config.js thiếu ${EXPECT_CONFIG} guest-direct: ${config.body.slice(0, 120)}`);
    }
    emit(1, 'ok', `https / /app.js /proto.js /config.js=200 (config chứa ${EXPECT_CONFIG})`);
  } catch (e) {
    emit(1, 'fail', e.message);
    return;
  }

  // ---- 2: WSS token subprotocol qua edge → Hello + Attach Ack/Snapshot --------------------
  try {
    const ws = new TlsWs('subprotocol', TOKEN);
    const head = await ws.open('/ws', 6000);
    if (!head.includes('Sec-WebSocket-Protocol: vifast-ui')) {
      throw new Error('101 thiếu echo subprotocol vifast-ui');
    }
    const hello = await ws.waitEvent((e) => e.kind === 'Hello', 5000, 0, 'Hello');
    if (hello.actor.kind !== 'Agent' || !(hello.actor.id >= 2)) {
      throw new Error(`Hello actor phải Agent(id≥2), nhận ${JSON.stringify(hello.actor)}`);
    }
    const before = ws.events.length;
    ws.sendEnvelope({
      action_id: 1,
      expected_version: null,
      action: { kind: 'Session', op: { kind: 'Attach', last_seq: null } },
    });
    await ws.waitEvent((e) => e.kind === 'Ack' && e.action_id === 1, 5000, before, 'Ack Attach');
    const snap = await ws.waitEvent((e) => e.kind === 'Snapshot', 5000, before, 'Snapshot');
    ws.close();
    emit(2, 'ok', `WSS subprotocol 101 + Hello Agent(${hello.actor.id}) + Attach Ack + Snapshot nodes=${snap.nodes.length}`);
    await sleep(250);
  } catch (e) {
    emit(2, 'fail', e.message);
    await sleep(250);
  }

  // ---- 3: WSS Bearer qua edge → 101 + Hello ------------------------------------------------
  try {
    const ws = new TlsWs('bearer', TOKEN);
    await ws.open('/ws', 6000);
    const hello = await ws.waitEvent((e) => e.kind === 'Hello', 5000, 0, 'Hello');
    if (hello.actor.kind !== 'Agent' || !(hello.actor.id >= 2)) {
      throw new Error(`Hello actor phải Agent(id≥2), nhận ${JSON.stringify(hello.actor)}`);
    }
    ws.close();
    emit(3, 'ok', `WSS Bearer 101 + Hello Agent(${hello.actor.id})`);
    await sleep(250);
  } catch (e) {
    emit(3, 'fail', e.message);
    await sleep(250);
  }

  // ---- 4: WSS không token ⇒ 403 trước 101 (guest từ chối; edge không cấp quyền) -------------
  try {
    await expect403('/ws', 'none', null, 'không token');
    emit(4, 'ok', 'WSS /ws không token ⇒ 403 (không 101/Accept)');
  } catch (e) {
    emit(4, 'fail', e.message);
  }

  // ---- 5: query legacy ⇒ 403 --------------------------------------------------------------
  try {
    await expect403('/ws?role=agent&id=7', 'subprotocol', TOKEN, 'token + ?role=agent&id=7');
    await expect403('/ws?role=local', 'subprotocol', TOKEN, 'token + ?role=local');
    await expect403('/ws?token=vf1_' + '0'.repeat(64), 'subprotocol', TOKEN, 'query ?token=');
    await expect403('/ws?', 'subprotocol', TOKEN, 'query rỗng ?');
    emit(5, 'ok', 'WSS query legacy (?role=/?token=/? rỗng) ⇒ 403 (không 101/Accept)');
  } catch (e) {
    emit(5, 'fail', e.message);
  }

  // ---- 6: token giả ⇒ 403 -----------------------------------------------------------------
  try {
    await expect403('/ws', 'subprotocol', 'vf1_' + '0'.repeat(64), 'token giả');
    emit(6, 'ok', 'WSS token giả ⇒ 403 (guest xác thực token, edge chỉ forward)');
  } catch (e) {
    emit(6, 'fail', e.message);
  }
}

main()
  .then(() => {
    process.exit(failures === 0 ? 0 : 1);
  })
  .catch((e) => {
    console.error('# driver lỗi: ' + e.message);
    process.exit(1);
  });
