// SPDX-License-Identifier: MIT OR Apache-2.0
// Codec JS cho protocol Semantic UI v1 — khớp byte-cho-byte với `lib/vifast-ui-proto/golden/v1.txt`.
(function (root) {
  'use strict';

  const PROTOCOL_VERSION = 1;
  const ROLE_NAMES = [
    'Root', 'Window', 'Terminal', 'List', 'ListItem',
    'Button', 'TextField', 'Label', 'Group',
  ];
  const te = new TextEncoder();
  const td = new TextDecoder('utf-8', { fatal: true });

  class Writer {
    constructor() { this.b = []; }
    u8(v) { this.b.push(v & 0xff); }
    uv(v) {
      let x = BigInt(v);
      while (true) {
        const byte = Number(x & 0x7fn);
        x >>= 7n;
        if (x === 0n) { this.b.push(byte); return; }
        this.b.push(byte | 0x80);
      }
    }
    iv(v) {
      const x = BigInt(v);
      const zz = x >= 0n ? (x << 1n) : ((-x << 1n) - 1n);
      this.uv(zz);
    }
    bool(v) { this.u8(v ? 1 : 0); }
    str(s) {
      const bytes = te.encode(s);
      this.uv(bytes.length);
      for (let i = 0; i < bytes.length; i++) this.b.push(bytes[i]);
    }
    optStr(s) {
      if (s === null || s === undefined) this.u8(0);
      else { this.u8(1); this.str(s); }
    }
    optUv(v) {
      if (v === null || v === undefined) this.u8(0);
      else { this.u8(1); this.uv(v); }
    }
    bytes() { return new Uint8Array(this.b); }
  }

  class Reader {
    constructor(buf) {
      this.b = buf instanceof Uint8Array ? buf : new Uint8Array(buf);
      this.p = 0;
    }
    finish() {
      if (this.p !== this.b.length) throw new Error('Trailing');
    }
    u8() {
      if (this.p >= this.b.length) throw new Error('Truncated');
      return this.b[this.p++];
    }
    uvBig() {
      let out = 0n;
      for (let i = 0; i < 10; i++) {
        const byte = this.u8();
        const part = BigInt(byte & 0x7f);
        if (i === 9 && part > 1n) throw new Error('Overflow');
        out |= part << BigInt(7 * i);
        if ((byte & 0x80) === 0) return out;
      }
      throw new Error('Overflow');
    }
    uv() { return Number(this.uvBig()); }
    iv() {
      const u = this.uvBig();
      const s = (u >> 1n) ^ -(u & 1n);
      return Number(s);
    }
    bool() {
      const t = this.u8();
      if (t === 0) return false;
      if (t === 1) return true;
      throw new Error('BadTag:' + t);
    }
    str() {
      const n = this.uv();
      if (this.p + n > this.b.length) throw new Error('Truncated');
      const slice = this.b.subarray(this.p, this.p + n);
      this.p += n;
      return td.decode(slice);
    }
    optStr() { return this.bool() ? this.str() : null; }
    optUv() { return this.bool() ? this.uv() : null; }
  }

  function wValue(w, v) {
    if (!v || v.kind === 'None') w.u8(0);
    else if (v.kind === 'Text') { w.u8(1); w.str(v.value); }
    else if (v.kind === 'Int') { w.u8(2); w.iv(v.value); }
    else if (v.kind === 'Bool') { w.u8(3); w.bool(v.value); }
    else throw new Error('BadValue');
  }
  function rValue(r) {
    const t = r.u8();
    if (t === 0) return { kind: 'None' };
    if (t === 1) return { kind: 'Text', value: r.str() };
    if (t === 2) return { kind: 'Int', value: r.iv() };
    if (t === 3) return { kind: 'Bool', value: r.bool() };
    throw new Error('BadTag:' + t);
  }
  function wActor(w, a) {
    if (a.kind === 'Local') w.u8(0);
    else if (a.kind === 'Remote') { w.u8(1); w.uv(a.id); }
    else if (a.kind === 'Agent') { w.u8(2); w.uv(a.id); }
    else if (a.kind === 'App') { w.u8(3); w.uv(a.id); } // **KT-870** — tag 3 append-only
    else throw new Error('BadActor');
  }
  function rActor(r) {
    const t = r.u8();
    if (t === 0) return { kind: 'Local' };
    if (t === 1) return { kind: 'Remote', id: r.uv() };
    if (t === 2) return { kind: 'Agent', id: r.uv() };
    if (t === 3) return { kind: 'App', id: r.uv() }; // **KT-870** — audit/lifecycle app
    throw new Error('BadTag:' + t);
  }
  function roleCode(role) {
    if (typeof role === 'number') return role;
    const idx = ROLE_NAMES.indexOf(role);
    if (idx >= 0) return idx;
    if (typeof role === 'object' && role.Unknown !== undefined) return role.Unknown;
    throw new Error('BadRole:' + role);
  }
  function roleFromCode(c) {
    return c < ROLE_NAMES.length ? ROLE_NAMES[c] : { Unknown: c };
  }
  function wNode(w, n) {
    w.uv(n.id);
    w.optUv(n.parent);
    w.uv(roleCode(n.role));
    w.optStr(n.label);
    wValue(w, n.value);
    w.uv(n.actions.length);
    for (const a of n.actions) w.str(a);
    w.uv(n.state);
    w.uv(n.children.length);
    for (const c of n.children) w.uv(c);
    w.uv(n.version);
  }
  function rNode(r) {
    const id = r.uv();
    const parent = r.optUv();
    const role = roleFromCode(r.uv());
    const label = r.optStr();
    const value = rValue(r);
    const na = r.uv();
    const actions = [];
    for (let i = 0; i < na; i++) actions.push(r.str());
    const state = r.uv();
    const nc = r.uv();
    const children = [];
    for (let i = 0; i < nc; i++) children.push(r.uv());
    const version = r.uv();
    return { id, parent, role, label, value, actions, state, children, version };
  }
  function wReason(w, x) {
    switch (x.kind) {
      case 'VersionMismatch': w.u8(0); w.uv(x.current); break;
      case 'NoWriteLease': w.u8(1); break;
      case 'Forbidden': w.u8(2); break;
      case 'UnknownNode': w.u8(3); break;
      case 'UnknownAction': w.u8(4); break;
      case 'NeedsConfirmation': w.u8(5); w.uv(x.ticket); break;
      case 'RateLimited': w.u8(6); break;
      case 'NotAttached': w.u8(7); break;
      case 'Denied': w.u8(8); break;
      case 'App': w.u8(9); w.str(x.message); break;
      // **KT-879/KT-880b** — input/IME (thẻ 10..13 append-only).
      case 'NotFocused': w.u8(10); break;
      case 'Unsupported': w.u8(11); break;
      case 'InputOverflow': w.u8(12); break;
      case 'Input': w.u8(13); w.str(x.message); break;
      default: throw new Error('BadReason');
    }
  }
  function rReason(r) {
    const t = r.u8();
    switch (t) {
      case 0: return { kind: 'VersionMismatch', current: r.uv() };
      case 1: return { kind: 'NoWriteLease' };
      case 2: return { kind: 'Forbidden' };
      case 3: return { kind: 'UnknownNode' };
      case 4: return { kind: 'UnknownAction' };
      case 5: return { kind: 'NeedsConfirmation', ticket: r.uv() };
      case 6: return { kind: 'RateLimited' };
      case 7: return { kind: 'NotAttached' };
      case 8: return { kind: 'Denied' };
      case 9: return { kind: 'App', message: r.str() };
      case 10: return { kind: 'NotFocused' };
      case 11: return { kind: 'Unsupported' };
      case 12: return { kind: 'InputOverflow' };
      case 13: return { kind: 'Input', message: r.str() };
      default: throw new Error('BadTag:' + t);
    }
  }

  function encodeEnvelope(e) {
    const w = new Writer();
    w.uv(PROTOCOL_VERSION);
    w.uv(e.action_id);
    w.optUv(e.expected_version);
    const a = e.action;
    if (a.kind === 'Invoke') {
      w.u8(0); w.uv(a.node); w.str(a.name); wValue(w, a.arg);
    } else if (a.kind === 'SetValue') {
      w.u8(1); w.uv(a.node); wValue(w, a.value);
    } else if (a.kind === 'Focus') {
      w.u8(2); w.uv(a.node);
    } else if (a.kind === 'Key') {
      w.u8(3); w.uv(a.node); w.str(a.key);
    } else if (a.kind === 'Resize') {
      // **KT-841b** — thẻ 5: đổi kích thước logic terminal (cần writer lease ở gateway).
      w.u8(5); w.uv(a.cols); w.uv(a.rows);
    } else if (a.kind === 'Input') {
      // **KT-879/KT-880b** — thẻ action 6; sub-tag 0 RawKey, 1 Surrounding, 2 ToggleIme, 3 Blur.
      w.u8(6);
      const ia = a.input || {};
      if (ia.kind === 'RawKey') {
        w.u8(0); w.uv(ia.node); w.uv(ia.session); w.uv(ia.key); w.u8(ia.modifiers); w.u8(ia.phase);
      } else if (ia.kind === 'Surrounding') {
        w.u8(1); w.uv(ia.node); w.uv(ia.session); w.uv(ia.cursor); w.str(ia.text);
      } else if (ia.kind === 'ToggleIme') {
        w.u8(2); w.u8(ia.mode);
      } else if (ia.kind === 'Blur') {
        w.u8(3);
      } else throw new Error('BadInputAction');
    } else if (a.kind === 'Session') {
      w.u8(4);
      const op = a.op;
      if (op.kind === 'Attach') { w.u8(0); w.optUv(op.last_seq); }
      else if (op.kind === 'Detach') w.u8(1);
      else if (op.kind === 'Heartbeat') w.u8(2);
      else if (op.kind === 'RequestWrite') w.u8(3);
      else if (op.kind === 'ReleaseWrite') w.u8(4);
      else if (op.kind === 'Confirm') { w.u8(5); w.uv(op.ticket); w.bool(op.approve); }
      else throw new Error('BadSessionOp');
    } else {
      throw new Error('BadAction');
    }
    return w.bytes();
  }

  function decodeEnvelope(buf) {
    const r = new Reader(buf);
    const v = r.uv();
    if (v !== PROTOCOL_VERSION) throw new Error('BadVersion:' + v);
    const action_id = r.uv();
    const expected_version = r.optUv();
    const t = r.u8();
    let action;
    if (t === 0) action = { kind: 'Invoke', node: r.uv(), name: r.str(), arg: rValue(r) };
    else if (t === 1) action = { kind: 'SetValue', node: r.uv(), value: rValue(r) };
    else if (t === 2) action = { kind: 'Focus', node: r.uv() };
    else if (t === 3) action = { kind: 'Key', node: r.uv(), key: r.str() };
    else if (t === 5) action = { kind: 'Resize', cols: r.uv(), rows: r.uv() };
    else if (t === 6) {
      const it = r.u8();
      let input;
      if (it === 0) input = { kind: 'RawKey', node: r.uv(), session: r.uv(), key: r.uv(), modifiers: r.u8(), phase: r.u8() };
      else if (it === 1) input = { kind: 'Surrounding', node: r.uv(), session: r.uv(), cursor: r.uv(), text: r.str() };
      else if (it === 2) input = { kind: 'ToggleIme', mode: r.u8() };
      else if (it === 3) input = { kind: 'Blur' };
      else throw new Error('BadTag:' + it);
      action = { kind: 'Input', input };
    } else if (t === 4) {
      const st = r.u8();
      let op;
      if (st === 0) op = { kind: 'Attach', last_seq: r.optUv() };
      else if (st === 1) op = { kind: 'Detach' };
      else if (st === 2) op = { kind: 'Heartbeat' };
      else if (st === 3) op = { kind: 'RequestWrite' };
      else if (st === 4) op = { kind: 'ReleaseWrite' };
      else if (st === 5) op = { kind: 'Confirm', ticket: r.uv(), approve: r.bool() };
      else throw new Error('BadTag:' + st);
      action = { kind: 'Session', op };
    } else throw new Error('BadTag:' + t);
    r.finish();
    return { action_id, expected_version, action };
  }

  function encodeEvent(e) {
    const w = new Writer();
    w.uv(PROTOCOL_VERSION);
    switch (e.kind) {
      case 'Hello': w.u8(0); w.uv(e.client); wActor(w, e.actor); break;
      case 'Snapshot':
        w.u8(1); w.uv(e.seq); w.uv(e.root); w.uv(e.nodes.length);
        for (const n of e.nodes) wNode(w, n);
        break;
      case 'Upsert': w.u8(2); w.uv(e.seq); wNode(w, e.node); break;
      case 'Remove': w.u8(3); w.uv(e.seq); w.uv(e.id); break;
      case 'Lease':
        w.u8(4); w.uv(e.seq);
        if (!e.holder) w.u8(0);
        else { w.u8(1); w.uv(e.holder.client); wActor(w, e.holder.actor); }
        break;
      case 'Ack': w.u8(5); w.uv(e.action_id); w.uv(e.seq); break;
      case 'Rejected': w.u8(6); w.uv(e.action_id); wReason(w, e.reason); break;
      case 'ConfirmRequest': w.u8(7); w.uv(e.ticket); wActor(w, e.actor); w.str(e.summary); break;
      // **KT-879/KT-880b** — thẻ event 8 (InputEvent; không vào EventLog/seq).
      case 'Input': {
        w.u8(8);
        const ie = e.input || {};
        if (ie.kind === 'Focus') { w.u8(0); w.uv(ie.session); w.uv(ie.node); w.u8(ie.field_kind); }
        else if (ie.kind === 'Blur') { w.u8(1); w.uv(ie.session); w.uv(ie.node); }
        else if (ie.kind === 'Preedit') { w.u8(2); w.uv(ie.session); w.uv(ie.node); w.str(ie.text); w.uv(ie.cursor); w.u8(ie.mode); }
        else if (ie.kind === 'PreeditClear') { w.u8(3); w.uv(ie.session); w.uv(ie.node); }
        else if (ie.kind === 'Commit') { w.u8(4); w.uv(ie.session); w.uv(ie.node); w.str(ie.text); }
        else if (ie.kind === 'Replace') { w.u8(5); w.uv(ie.session); w.uv(ie.node); w.uv(ie.start); w.uv(ie.end); w.str(ie.text); }
        else if (ie.kind === 'PassThrough') { w.u8(6); w.uv(ie.session); w.uv(ie.node); w.uv(ie.key); w.u8(ie.modifiers); w.u8(ie.phase); w.str(ie.text); }
        else throw new Error('BadInputEvent');
        break;
      }
      default: throw new Error('BadEvent');
    }
    return w.bytes();
  }

  function decodeEvent(buf) {
    const r = new Reader(buf);
    const v = r.uv();
    if (v !== PROTOCOL_VERSION) throw new Error('BadVersion:' + v);
    const t = r.u8();
    let ev;
    if (t === 0) ev = { kind: 'Hello', client: r.uv(), actor: rActor(r) };
    else if (t === 1) {
      const seq = r.uv(), rootId = r.uv(), n = r.uv(), nodes = [];
      for (let i = 0; i < n; i++) nodes.push(rNode(r));
      ev = { kind: 'Snapshot', seq, root: rootId, nodes };
    } else if (t === 2) ev = { kind: 'Upsert', seq: r.uv(), node: rNode(r) };
    else if (t === 3) ev = { kind: 'Remove', seq: r.uv(), id: r.uv() };
    else if (t === 4) {
      const seq = r.uv();
      const holder = r.bool() ? { client: r.uv(), actor: rActor(r) } : null;
      ev = { kind: 'Lease', seq, holder };
    } else if (t === 5) ev = { kind: 'Ack', action_id: r.uv(), seq: r.uv() };
    else if (t === 6) ev = { kind: 'Rejected', action_id: r.uv(), reason: rReason(r) };
    else if (t === 7) ev = { kind: 'ConfirmRequest', ticket: r.uv(), actor: rActor(r), summary: r.str() };
    else if (t === 8) {
      const it = r.u8();
      let input;
      if (it === 0) input = { kind: 'Focus', session: r.uv(), node: r.uv(), field_kind: r.u8() };
      else if (it === 1) input = { kind: 'Blur', session: r.uv(), node: r.uv() };
      else if (it === 2) input = { kind: 'Preedit', session: r.uv(), node: r.uv(), text: r.str(), cursor: r.uv(), mode: r.u8() };
      else if (it === 3) input = { kind: 'PreeditClear', session: r.uv(), node: r.uv() };
      else if (it === 4) input = { kind: 'Commit', session: r.uv(), node: r.uv(), text: r.str() };
      else if (it === 5) input = { kind: 'Replace', session: r.uv(), node: r.uv(), start: r.uv(), end: r.uv(), text: r.str() };
      else if (it === 6) input = { kind: 'PassThrough', session: r.uv(), node: r.uv(), key: r.uv(), modifiers: r.u8(), phase: r.u8(), text: r.str() };
      else throw new Error('BadTag:' + it);
      ev = { kind: 'Input', input };
    }
    else throw new Error('BadTag:' + t);
    r.finish();
    return ev;
  }

  const api = { PROTOCOL_VERSION, encodeEnvelope, decodeEnvelope, encodeEvent, decodeEvent };
  if (typeof module !== 'undefined' && module.exports) module.exports = api;
  else root.VifastProto = api;
})(typeof globalThis !== 'undefined' ? globalThis : this);
