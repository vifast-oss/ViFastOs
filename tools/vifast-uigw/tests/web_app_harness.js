// SPDX-License-Identifier: MIT OR Apache-2.0
// Harness Node không phụ thuộc cho `web/app.js`: DOM + WebSocket + timer giả, nạp
// `web/proto.js` rồi `web/app.js` trong `vm`, rồi kiểm A (cửa sổ Files generic), B (tự nối lại),
// C (run/version/Rejected/paste nhiều dòng), D (hàng đợi ConfirmRequest), F (KT-821: vai
// `Local` tự xin `RequestWrite` khi lease trống; Remote/lease người khác giữ thì không),
// G/H (System/Processes/Ứng dụng vẽ generic), I/J (KT-822: File Manager guest — Mở thư mục/tệp,
// Lên (..), tạo thư mục/tệp, đổi tên, lưu qua node ngữ nghĩa; Rejected::App hiện lỗi) và
// L (KT-860: cửa sổ/ứng dụng mới tự hiện; mọi Role + action generic điều khiển được),
// N (KT-883: cây fixture dùng chung Web/Native `test/fixtures/kt883-tree.tsv`),
// O (KT-880b: TextField IME guest), P (KT-901: Rejected chỉ bỏ draft đúng action_id),
// Q (KT-903: TextField chèn/xoá tại con trỏ — click, Arrow/Home/End, Backspace),
// R (KT-904: vùng chọn TextField — Shift+Arrow/Shift+End, Commit thay vùng chọn, thu gọn),
// S (KT-905: Tab/Shift+Tab chuyển focus giữa hai ô TextField, không gửi RawKey Tab).
'use strict';

const fs = require('fs');
const vm = require('vm');
const assert = require('assert');

const protoPath = process.argv[2];
const appPath = process.argv[3];
const protoSrc = fs.readFileSync(protoPath, 'utf8');
const appSrc = fs.readFileSync(appPath, 'utf8');
const FAKE_TOKEN = 'vf1_' + 'a'.repeat(64);

function FakeElement(tag) {
  this.tagName = String(tag).toUpperCase();
  this.children = [];
  this._text = '';
  this._html = '';
  this.value = '';
  this.className = '';
  this.disabled = false;
  this.style = {};
  this.attributes = {};
  this.scrollHeight = 0;
  this.scrollTop = 0;
  this.clientHeight = 0;
  this.onclick = null;
  this.onsubmit = null;
  this.onchange = null;
  this._id = '';
  this._onId = null;
}

Object.defineProperties(FakeElement.prototype, {
  id: {
    get() {
      return this._id;
    },
    set(v) {
      this._id = String(v);
      if (this._onId) this._onId(this._id);
    },
  },
  textContent: {
    get() {
      if (this.children.length === 0) return this._text;
      return this._text + this.children.map((c) => c.textContent).join('');
    },
    set(v) {
      this._text = String(v);
      this._html = '';
      this.children = [];
    },
  },
  innerHTML: {
    get() {
      return this._html;
    },
    set(v) {
      this._html = String(v);
      this._text = '';
      this.children = [];
    },
  },
  lastChild: {
    get() {
      return this.children[this.children.length - 1] || null;
    },
  },
});

FakeElement.prototype.append = function (...kids) {
  for (const k of kids) this.children.push(typeof k === 'string' ? textNode(k) : k);
};
FakeElement.prototype.prepend = function (...kids) {
  const arr = kids.map((k) => (typeof k === 'string' ? textNode(k) : k));
  this.children.unshift(...arr);
};
FakeElement.prototype.removeChild = function (k) {
  const i = this.children.indexOf(k);
  if (i >= 0) this.children.splice(i, 1);
  return k;
};
FakeElement.prototype.setAttribute = function (k, v) {
  if (k === 'id') this.id = v;
  else this.attributes[k] = String(v);
};
FakeElement.prototype.getAttribute = function (k) {
  return Object.prototype.hasOwnProperty.call(this.attributes, k) ? this.attributes[k] : null;
};
FakeElement.prototype.addEventListener = function () {};
FakeElement.prototype.querySelectorAll = function () {
  return [];
};

function textNode(s) {
  const el = new FakeElement('span');
  el.textContent = s;
  return el;
}

function makeHarness(opts) {
  opts = opts || {};
  const elements = new Map();
  const getEl = (id) => {
    if (!elements.has(id)) {
      const tag = id === 'token' ? 'input' : id.startsWith('btn') ? 'button' : 'div';
      const el = new FakeElement(tag);
      elements.set(id, el);
    }
    return elements.get(id);
  };
  // **KT-880b** — phần tử tạo bằng `document.createElement` (renderer cây) tra được theo `id`
  // (`document.getElementById('ui-field-N')`/`ui-preedit-N`) + `focus()`/`blur()` kích hoạt
  // `onfocus`/`onblur` như trình duyệt (đủ cho luồng TextField/IME).
  const byId = new Map();
  const document = {
    activeElement: null,
    getElementById: (id) => {
      if (byId.has(id)) return byId.get(id);
      return getEl(id);
    },
    createElement: (tag) => {
      const el = new FakeElement(tag);
      el._onId = (id) => byId.set(id, el);
      el.focus = () => {
        const prev = document.activeElement;
        if (prev === el) return;
        document.activeElement = el;
        if (prev && typeof prev.onblur === 'function') prev.onblur({});
        if (typeof el.onfocus === 'function') el.onfocus({});
      };
      el.blur = () => {
        if (document.activeElement !== el) return;
        document.activeElement = null;
        if (typeof el.onblur === 'function') el.onblur({});
      };
      return el;
    },
  };

  const timers = new Map();
  let nextTimer = 1;
  const intervals = [];
  function setTimeoutFake(fn, ms) {
    const id = nextTimer++;
    timers.set(id, { fn, ms: Number(ms) || 0 });
    return id;
  }
  function clearTimeoutFake(id) {
    timers.delete(id);
  }
  function setIntervalFake(fn, ms) {
    const id = nextTimer++;
    intervals.push({ id, fn, ms });
    return id;
  }
  function clearIntervalFake(id) {
    const i = intervals.findIndex((x) => x.id === id);
    if (i >= 0) intervals.splice(i, 1);
  }
  function runTimers() {
    const delays = [];
    for (const [id, t] of Array.from(timers.entries())) {
      timers.delete(id);
      delays.push(t.ms);
      t.fn();
    }
    return delays;
  }
  function pendingDelays() {
    return Array.from(timers.values()).map((t) => t.ms);
  }

  const sockets = [];
  class FakeWebSocket {
    constructor(url, protocols) {
      this.url = url;
      this.protocols = protocols || [];
      this.readyState = 0;
      this.binaryType = '';
      this.sent = [];
      this.onopen = null;
      this.onmessage = null;
      this.onclose = null;
      this.onerror = null;
      sockets.push(this);
    }
    send(data) {
      if (this.readyState !== 1) throw new Error('FakeWebSocket.send khi chưa OPEN');
      this.sent.push(new Uint8Array(data));
    }
    close() {
      if (this.readyState === 3) return;
      this.readyState = 3;
      if (this.onclose) this.onclose({ code: 1000, wasClean: true });
    }
    open() {
      this.readyState = 1;
      if (this.onopen) this.onopen({});
    }
    drop() {
      this.readyState = 3;
      if (this.onclose) this.onclose({ code: 1006, wasClean: false });
    }
    deliver(bytes) {
      if (this.onmessage) this.onmessage({ data: bytes });
    }
  }
  FakeWebSocket.CONNECTING = 0;
  FakeWebSocket.OPEN = 1;
  FakeWebSocket.CLOSING = 2;
  FakeWebSocket.CLOSED = 3;

  const listeners = {};
  const fetches = [];
  const fetchImpl =
    opts.fetch ||
    (() => Promise.resolve({ ok: false, text: () => Promise.resolve('') }));
  function fireIntervals(ms) {
    const out = [];
    for (const it of intervals.slice()) {
      if (it.ms === ms) out.push(it.fn());
    }
    return out;
  }
  const sandbox = {
    console,
    document,
    location: { protocol: 'http:', host: 'localhost:8080' },
    WebSocket: FakeWebSocket,
    setTimeout: setTimeoutFake,
    clearTimeout: clearTimeoutFake,
    setInterval: setIntervalFake,
    clearInterval: clearIntervalFake,
    fetch: (url) => {
      fetches.push(String(url));
      return fetchImpl(String(url));
    },
    TextEncoder,
    TextDecoder,
    addEventListener: (type, fn) => {
      (listeners[type] = listeners[type] || []).push(fn);
    },
    removeEventListener: () => {},
  };
  sandbox.window = sandbox;
  sandbox.globalThis = sandbox;
  sandbox.self = sandbox;
  if (opts.endpoint) sandbox.VIFAST_ENDPOINT = opts.endpoint;

  vm.createContext(sandbox);
  vm.runInContext(protoSrc, sandbox, { filename: protoPath });
  const P = sandbox.VifastProto;
  if (!P || !P.encodeEvent || !P.decodeEnvelope) {
    throw new Error('proto.js không gán window.VifastProto');
  }
  vm.runInContext(appSrc, sandbox, { filename: appPath });
  // **KT-865b** — app không auto-connect khi chưa có token: nạp token giả rồi bấm Kết nối.
  const tokEl = getEl('token');
  tokEl.value = opts.token === undefined ? FAKE_TOKEN : opts.token;
  getEl('btn-connect').onclick();

  return {
    sandbox,
    P,
    elements,
    sockets,
    listeners,
    el: (id) => (byId.has(id) ? byId.get(id) : getEl(id)),
    text: (id) => getEl(id).textContent,
    runTimers,
    fireIntervals,
    fetches,
    pendingDelays,
    ws: sockets[0],
  };
}

function node(id, parent, role, label, value, actions, children, version) {
  return {
    id,
    parent,
    role,
    label: label === undefined ? null : label,
    value: value || { kind: 'None' },
    actions: actions || [],
    state: 0,
    children: children || [],
    version: version || 0,
  };
}

function deliverEvent(h, sock, ev) {
  sock.deliver(h.P.encodeEvent(ev));
}

function findButton(el, label) {
  for (const c of el.children) {
    if (c.tagName === 'BUTTON' && c.textContent.trim() === label) return c;
    const nested = findButton(c, label);
    if (nested) return nested;
  }
  return null;
}

// **KT-860** — cửa sổ không còn bảng riêng theo nhãn: tìm section Window trong `#windows`
// bằng thuộc tính `data-label` (do renderer generic gắn theo node.label), rồi kiểm hành vi.
function findWindowSection(h, label) {
  const walk = (el) => {
    if (
      el &&
      el.getAttribute &&
      el.getAttribute('data-role') === 'Window' &&
      el.getAttribute('data-label') === label
    ) {
      return el;
    }
    for (const c of (el && el.children) || []) {
      const found = walk(c);
      if (found) return found;
    }
    return null;
  };
  return walk(h.el('windows'));
}

function findInputValue(el, value) {
  if (el.tagName === 'INPUT' && el.value === value) return el;
  for (const c of el.children || []) {
    const found = findInputValue(c, value);
    if (found) return found;
  }
  return null;
}

function filesSnapshotNodes() {
  return [
    node(1, null, 'Root', null, null, [], [2, 4, 8, 11], 0),
    node(2, 1, 'Window', 'Terminal', null, [], [3], 0),
    node(3, 2, 'Terminal', 'Shell', { kind: 'Text', value: 'sẵn sàng' }, ['run'], [], 2),
    node(4, 1, 'Window', 'Files', null, [], [5, 7], 0),
    node(5, 4, 'List', '/', null, ['create'], [6, 9], 0),
    node(6, 5, 'ListItem', 'README.txt', { kind: 'Text', value: '12 B' }, ['open', 'delete'], [], 0),
    node(9, 5, 'ListItem', 'notes.txt', { kind: 'Text', value: '30 B' }, ['open', 'delete'], [], 0),
    node(7, 4, 'Label', 'Preview', { kind: 'Text', value: '(chọn tệp để xem)' }, [], [], 0),
    node(8, 1, 'Window', 'Processes', null, [], [10], 0),
    node(10, 8, 'List', 'Tiến trình', null, [], [12], 0),
    node(12, 10, 'ListItem', 'proc-guest-1', { kind: 'Text', value: 'PID 7' }, [], [], 0),
    node(11, 1, 'Window', 'Files (guest)', null, [], [13], 0),
    node(13, 11, 'List', '/', null, [], [14], 0),
    node(14, 13, 'ListItem', 'guest-secret.txt', { kind: 'Text', value: '/guest-secret.txt' }, ['open', 'delete'], [], 0),
  ];
}

function caseA() {
  const h = makeHarness();
  const ws = h.ws;
  ws.open();
  deliverEvent(h, ws, { kind: 'Snapshot', seq: 5, root: 1, nodes: filesSnapshotNodes() });
  // **KT-860** — mỗi Window được vẽ generic trong `#windows`; cửa sổ tệp workspace và guest
  // tách nhau theo cửa sổ (không còn panel hard-code `#file-list`/`#guest-list`).
  const filesWin = findWindowSection(h, 'Files');
  assert.ok(filesWin, 'cửa sổ Files phải được vẽ generic trong #windows');
  const files = filesWin.textContent;
  assert.ok(files.includes('README.txt'), `cửa sổ Files thiếu README.txt: ${JSON.stringify(files)}`);
  assert.ok(files.includes('notes.txt'), `cửa sổ Files thiếu notes.txt: ${JSON.stringify(files)}`);
  assert.ok(!files.includes('guest-secret.txt'), `cửa sổ Files vẽ nhầm mục guest: ${JSON.stringify(files)}`);
  assert.ok(!files.includes('proc-guest-1'), `cửa sổ Files vẽ nhầm tiến trình: ${JSON.stringify(files)}`);
  const guestWin = findWindowSection(h, 'Files (guest)');
  assert.ok(guestWin, 'cửa sổ Files (guest) phải được vẽ generic trong #windows');
  assert.ok(guestWin.textContent.includes('guest-secret.txt'), 'cửa sổ Files (guest) phải vẽ');
  const procWin = findWindowSection(h, 'Processes');
  assert.ok(procWin, 'cửa sổ Processes phải được vẽ generic trong #windows');
  assert.ok(procWin.textContent.includes('proc-guest-1'), 'cửa sổ Processes phải vẽ');
  // Terminal chính (dò theo Role) vẫn nằm ở panel Terminal, không lặp trong cây.
  assert.ok(h.text('term-out').includes('sẵn sàng'), '#term-out phải theo Terminal chính');
  assert.ok(!h.text('windows').includes('sẵn sàng'), 'Terminal chính không được vẽ trùng trong #windows');
}

function caseB() {
  const h = makeHarness();
  const ws0 = h.ws;
  ws0.open();
  assert.strictEqual(ws0.sent.length, 1, 'onopen đầu phải gửi Attach');
  const first = h.P.decodeEnvelope(ws0.sent[0]);
  assert.strictEqual(first.action.kind, 'Session');
  assert.strictEqual(first.action.op.kind, 'Attach');
  assert.strictEqual(first.action.op.last_seq, null, 'lần nối đầu last_seq=null');
  deliverEvent(h, ws0, {
    kind: 'Snapshot',
    seq: 7,
    root: 1,
    nodes: [
      node(1, null, 'Root', null, null, [], [2], 0),
      node(2, 1, 'Window', 'Terminal', null, [], [3], 0),
      node(3, 2, 'Terminal', 'Shell', { kind: 'Text', value: 'giữ trạng thái' }, ['run'], [], 3),
    ],
  });
  assert.strictEqual(h.text('seq'), 'seq=7');

  ws0.drop();
  assert.ok(h.text('status').includes('Mất kết nối'), `badge phải báo mất kết nối: ${h.text('status')}`);
  assert.strictEqual(h.sockets.length, 1, 'chưa được tạo socket mới trước khi hết backoff');
  assert.deepStrictEqual(h.pendingDelays(), [500], 'backoff đầu phải là 0,5 s');

  const delays = [];
  delays.push(...h.runTimers());
  assert.deepStrictEqual(delays, [500]);
  assert.strictEqual(h.sockets.length, 2, 'hết hẹn phải tạo WebSocket mới');

  // Socket mới đóng ngay (chưa OPEN) ⇒ backoff tăng 1→2→4→5 s và thử lại vô hạn.
  let cur = h.sockets[1];
  for (const expect of [1000, 2000, 4000, 5000, 5000]) {
    cur.drop();
    assert.deepStrictEqual(h.pendingDelays(), [expect], `backoff kỳ vọng ${expect} ms`);
    const ran = h.runTimers();
    assert.deepStrictEqual(ran, [expect]);
    cur = h.sockets[h.sockets.length - 1];
  }
  assert.ok(h.sockets.length >= 7, 'phải thử lại nhiều lần');

  cur.open();
  assert.strictEqual(cur.sent.length, 1, 'onopen sau nối lại phải gửi Attach');
  const env = h.P.decodeEnvelope(cur.sent[0]);
  assert.strictEqual(env.action.kind, 'Session');
  assert.strictEqual(env.action.op.kind, 'Attach');
  assert.strictEqual(env.action.op.last_seq, 7, 'Attach phải xin delta từ seq cũ');
  assert.strictEqual(h.text('seq'), 'seq=7', 'state seq phải được giữ');
  assert.ok(h.text('tree').includes('giữ trạng thái'), 'state cây phải được giữ');
  assert.ok(h.text('status').includes('Đã kết nối'), `badge phải xanh lại: ${h.text('status')}`);
}

function caseC() {
  const h = makeHarness();
  const ws = h.ws;
  ws.open();
  deliverEvent(h, ws, {
    kind: 'Snapshot',
    seq: 3,
    root: 1,
    nodes: [
      node(1, null, 'Root', null, null, [], [2], 0),
      node(2, 1, 'Window', 'Terminal', null, [], [3], 0),
      node(3, 2, 'Terminal', 'Shell', { kind: 'Text', value: 'console' }, ['run'], [], 9),
    ],
  });
  const inp = h.el('term-in');
  const form = h.el('term-form');
  const submit = () => form.onsubmit({ preventDefault() {} });
  const framesSince = (n) => ws.sent.slice(n).map((b) => h.P.decodeEnvelope(b));

  let before = ws.sent.length;
  inp.value = 'echo xin-chao';
  submit();
  let frames = framesSince(before);
  assert.strictEqual(frames.length, 1, `kỳ vọng 1 envelope run, nhận ${frames.length}`);
  let env = frames[0];
  assert.strictEqual(env.action.kind, 'Invoke');
  assert.strictEqual(env.action.name, 'run');
  assert.strictEqual(env.action.arg.kind, 'Text');
  assert.strictEqual(env.action.arg.value, 'echo xin-chao');
  assert.strictEqual(env.expected_version, null, 'run phải gửi expected_version null như CLI');
  const aid = env.action_id;
  assert.strictEqual(inp.value, 'echo xin-chao', 'chưa Ack thì chưa xoá input');
  deliverEvent(h, ws, {
    kind: 'Rejected',
    action_id: aid,
    reason: { kind: 'VersionMismatch', current: 10 },
  });
  assert.strictEqual(inp.value, 'echo xin-chao', 'Rejected không được xoá mất lệnh');
  assert.ok(h.text('log').includes('VersionMismatch'), 'log phải hiện lý do Rejected');

  before = ws.sent.length;
  inp.value = 'ls';
  submit();
  frames = framesSince(before);
  assert.strictEqual(frames.length, 1);
  assert.strictEqual(frames[0].action.arg.value, 'ls');
  assert.strictEqual(inp.value, 'ls', 'chưa Ack thì chưa xoá input');
  deliverEvent(h, ws, { kind: 'Ack', action_id: frames[0].action_id, seq: 4 });
  assert.strictEqual(inp.value, '', 'Ack xong mới xoá input');

  before = ws.sent.length;
  inp.value = 'echo mot\nls\n';
  submit();
  frames = framesSince(before);
  assert.strictEqual(frames.length, 2, `paste 2 dòng phải thành 2 lệnh run, nhận ${frames.length}`);
  assert.deepStrictEqual(
    frames.map((f) => `${f.action.kind}:${f.action.name}`),
    ['Invoke:run', 'Invoke:run'],
  );
  assert.deepStrictEqual(frames.map((f) => f.action.arg.value), ['echo mot', 'ls']);
  for (const f of frames) assert.strictEqual(f.expected_version, null);
  assert.strictEqual(inp.value, 'echo mot\nls\n', 'chưa Ack hết thì chưa xoá input');
  deliverEvent(h, ws, { kind: 'Ack', action_id: frames[0].action_id, seq: 5 });
  deliverEvent(h, ws, { kind: 'Ack', action_id: frames[1].action_id, seq: 6 });
  assert.strictEqual(inp.value, '');

  ws.drop();
  assert.strictEqual(inp.disabled, true, 'form phải disable khi mất kết nối');
  before = ws.sent.length;
  inp.value = 'echo khi-mat-mang';
  submit();
  assert.strictEqual(ws.sent.length, before, 'không được gửi khi socket đóng');
  assert.strictEqual(inp.value, 'echo khi-mat-mang', 'không được xoá input khi chưa gửi');
  assert.ok(h.text('log').includes('Chưa kết nối'), 'phải báo trạng thái khi không gửi được');
}

function caseD() {
  const h = makeHarness();
  const ws = h.ws;
  ws.open();
  deliverEvent(h, ws, {
    kind: 'ConfirmRequest',
    ticket: 11,
    actor: { kind: 'Remote', id: 2 },
    summary: 'rm notes.txt',
  });
  deliverEvent(h, ws, {
    kind: 'ConfirmRequest',
    ticket: 12,
    actor: { kind: 'Agent', id: 7 },
    summary: 'rm README.txt',
  });
  const box = h.el('confirm-box');
  assert.strictEqual(box.style.display, 'block');
  let txt = h.text('confirm-box');
  assert.ok(txt.includes('#11'), `phiếu đầu phải hiện #11: ${JSON.stringify(txt)}`);
  assert.ok(txt.includes('rm notes.txt'), `phiếu đầu thiếu summary: ${JSON.stringify(txt)}`);
  assert.ok(!txt.includes('rm README.txt'), 'phiếu 2 không được ghi đè phiếu 1');
  assert.ok(txt.includes('còn 1 phiếu'), `phải báo còn 1 phiếu: ${JSON.stringify(txt)}`);

  const ok1 = findButton(box, 'Duyệt');
  assert.ok(ok1, 'thiếu nút Duyệt');
  let before = ws.sent.length;
  ok1.onclick();
  let frames = ws.sent.slice(before).map((b) => h.P.decodeEnvelope(b));
  assert.strictEqual(frames.length, 1, 'duyệt phải gửi 1 Confirm');
  assert.strictEqual(frames[0].action.kind, 'Session');
  assert.strictEqual(frames[0].action.op.kind, 'Confirm');
  assert.strictEqual(frames[0].action.op.ticket, 11);
  assert.strictEqual(frames[0].action.op.approve, true);

  txt = h.text('confirm-box');
  assert.ok(txt.includes('#12'), `sau khi duyệt phải hiện phiếu 2: ${JSON.stringify(txt)}`);
  assert.ok(txt.includes('rm README.txt'));
  assert.ok(!txt.includes('#11'), 'phiếu 1 không còn trên màn hình');
  assert.ok(!txt.includes('còn 1 phiếu'), 'hết hàng đợi thì không báo còn phiếu');

  const no2 = findButton(box, 'Từ chối');
  assert.ok(no2, 'thiếu nút Từ chối');
  before = ws.sent.length;
  no2.onclick();
  frames = ws.sent.slice(before).map((b) => h.P.decodeEnvelope(b));
  assert.strictEqual(frames.length, 1);
  assert.strictEqual(frames[0].action.op.kind, 'Confirm');
  assert.strictEqual(frames[0].action.op.ticket, 12);
  assert.strictEqual(frames[0].action.op.approve, false);
  assert.strictEqual(box.style.display, 'none', 'hết phiếu phải ẩn hộp xác nhận');
}

async function caseE() {
  // Nhật ký kiểm toán giả: mỗi phần tử là một dòng JSONL.
  const lines = ['{"seq":1,"summary":"mot"}', '{"seq":2,"summary":"hai"}'];
  const jsonl = (xs) => xs.map((l) => l + '\n').join('');
  const h = makeHarness({
    fetch: (url) => {
      if (url === '/audit') {
        return Promise.resolve({ ok: true, text: () => Promise.resolve(jsonl(lines)) });
      }
      const m = /^\/audit\?since=(\d+)$/.exec(url);
      if (m) {
        const start = Number(m[1]);
        return Promise.resolve({ ok: true, text: () => Promise.resolve(jsonl(lines.slice(start))) });
      }
      return Promise.resolve({ ok: true, text: () => Promise.resolve('') });
    },
  });
  assert.strictEqual(h.fetches.length, 0, 'chưa tới nhịp poll đầu thì chưa fetch');

  // Lần poll đầu: lấy toàn bộ `/audit` (chưa có mốc `since`).
  await Promise.all(h.fireIntervals(2000));
  assert.deepStrictEqual(h.fetches, ['/audit'], 'lần đầu phải lấy hết không kèm since');
  assert.ok(
    h.text('audit').includes('"summary":"mot"'),
    `thiếu bản ghi đầu: ${JSON.stringify(h.text('audit'))}`,
  );
  assert.ok(
    h.text('audit').includes('"summary":"hai"'),
    `thiếu bản ghi cuối: ${JSON.stringify(h.text('audit'))}`,
  );

  // Server có thêm bản ghi mới; poll sau chỉ xin phần sau mốc 2 bản ghi đã nhận.
  lines.push('{"seq":3,"summary":"ba"}');
  await Promise.all(h.fireIntervals(2000));
  assert.deepStrictEqual(
    h.fetches,
    ['/audit', '/audit?since=2'],
    `poll sau phải xin delta kể từ mốc đã nhận: ${JSON.stringify(h.fetches)}`,
  );
  const auditText = h.text('audit');
  assert.ok(auditText.includes('"summary":"mot"'), `mất bản ghi cũ khi nối delta: ${auditText}`);
  assert.ok(auditText.includes('"summary":"ba"'), `thiếu bản ghi mới: ${auditText}`);

  // Không có bản ghi mới ⇒ vẫn gửi cửa sổ since hiện tại, không lùi mốc.
  await Promise.all(h.fireIntervals(2000));
  assert.deepStrictEqual(
    h.fetches,
    ['/audit', '/audit?since=2', '/audit?since=3'],
    `empty delta phải giữ mốc và chỉ xin sau mốc: ${JSON.stringify(h.fetches)}`,
  );
}

function caseF() {
  // **KT-865b** — Web không bao giờ là Local và không tự xin quyền ghi: Hello Local (nếu bị
  // giả) cũng không sinh RequestWrite; Remote/Agent cũng không.
  const h = makeHarness();
  const ws = h.ws;
  ws.open();
  const reqWrites = (frames) =>
    frames.filter((f) => f.action.kind === 'Session' && f.action.op.kind === 'RequestWrite').length;
  const frameList = (sock, from) => sock.sent.slice(from).map((b) => h.P.decodeEnvelope(b));

  let before = ws.sent.length;
  deliverEvent(h, ws, { kind: 'Hello', client: 7, actor: { kind: 'Local' } });
  let frames = frameList(ws, before);
  assert.strictEqual(
    reqWrites(frames),
    0,
    `Hello Local không được tự xin RequestWrite (Web không có Local), nhận ${JSON.stringify(frames.map((f) => f.action))}`,
  );
  assert.strictEqual(frames.length, 0, 'Hello không được kèm hành động khác');

  // Lease về tay mình rồi trả trống: vẫn không tự xin.
  before = ws.sent.length;
  deliverEvent(h, ws, { kind: 'Lease', seq: 2, holder: { client: 7, actor: { kind: 'Agent', id: 2 } } });
  deliverEvent(h, ws, { kind: 'Lease', seq: 3, holder: null });
  frames = frameList(ws, before);
  assert.strictEqual(reqWrites(frames), 0, 'không được tự RequestWrite khi lease trống');

  // Vai Remote/Agent: không tự xin quyền ghi.
  const hr = makeHarness();
  const wsr = hr.ws;
  wsr.open();
  before = wsr.sent.length;
  deliverEvent(hr, wsr, { kind: 'Hello', client: 8, actor: { kind: 'Remote', id: 3 } });
  frames = frameList(wsr, before);
  assert.strictEqual(reqWrites(frames), 0, 'Remote không được tự xin quyền ghi');

  // Đã biết lease do client khác giữ: Local giả không tự cướp.
  const hk = makeHarness();
  const wsk = hk.ws;
  wsk.open();
  deliverEvent(hk, wsk, {
    kind: 'Lease',
    seq: 1,
    holder: { client: 99, actor: { kind: 'Remote', id: 3 } },
  });
  before = wsk.sent.length;
  deliverEvent(hk, wsk, { kind: 'Hello', client: 9, actor: { kind: 'Local' } });
  frames = frameList(wsk, before);
  assert.strictEqual(reqWrites(frames), 0, 'Local giả không được tự xin/cướp lease');
}

// **KT-823** — cửa sổ `System`: Label uname/uptime/date/RAM/Disk hiện đủ và 4 nút
// refresh/sync/reboot/shutdown gửi đúng `Invoke{name}` (schema hiện có).
function guestFsSnapshotNodes() {
  return [
    node(1, null, 'Root', null, null, [], [2, 4, 20], 0),
    node(2, 1, 'Window', 'Terminal', null, [], [3], 0),
    node(3, 2, 'Terminal', 'Shell', { kind: 'Text', value: 'shell>' }, ['run'], [], 3),
    node(4, 1, 'Window', 'Files', null, [], [5, 7], 0),
    node(5, 4, 'List', '/', null, ['create'], [6], 0),
    node(6, 5, 'ListItem', 'demo.txt', { kind: 'Text', value: '5 B' }, ['open', 'delete'], [], 0),
    node(7, 4, 'Label', 'Preview: /app/a.txt', { kind: 'Text', value: 'nội dung cũ' }, [], [], 2),
    node(20, 1, 'Window', 'Files (guest)', null, [], [21], 0),
    node(21, 20, 'List', '/app', null, ['up', 'mkdir', 'create'], [22, 23], 0),
    node(22, 21, 'ListItem', 'd sub', { kind: 'Text', value: '/app/sub' }, ['open'], [], 0),
    node(23, 21, 'ListItem', 'f a.txt', { kind: 'Text', value: '/app/a.txt' }, ['open', 'delete', 'save', 'rename'], [], 0),
  ];
}

function findButtonByAria(el, aria) {
  for (const c of el.children) {
    if (c.tagName === 'BUTTON' && c.getAttribute('aria-label') === aria) return c;
    const nested = findButtonByAria(c, aria);
    if (nested) return nested;
  }
  return null;
}
function caseG() {
  const h = makeHarness();
  const ws = h.ws;
  ws.open();
  deliverEvent(h, ws, {
    kind: 'Snapshot',
    seq: 9,
    root: 1,
    nodes: [
      node(1, null, 'Root', null, null, [], [2, 10], 0),
      node(2, 1, 'Window', 'Terminal', null, [], [3], 0),
      node(3, 2, 'Terminal', 'Shell', { kind: 'Text', value: 'shell>' }, ['run'], [], 2),
      node(10, 1, 'Window', 'System', null, [], [11, 13, 14, 15, 16, 17, 18, 19, 20], 0),
      node(11, 10, 'Label', 'uname', { kind: 'Text', value: 'ViFastOs riscv64 bootinfo-v3' }, [], [], 0),
      node(13, 10, 'Label', 'uptime', { kind: 'Text', value: '12345 ms' }, [], [], 0),
      node(14, 10, 'Label', 'date', { kind: 'Text', value: 'epoch=1767225600 utc=2026-01-01T00:00:00Z' }, [], [], 0),
      node(15, 10, 'Label', 'RAM', { kind: 'Text', value: '6000/8192 KiB' }, [], [], 0),
      node(16, 10, 'Label', 'Disk', { kind: 'Text', value: '6/8162 block' }, [], [], 0),
      node(17, 10, 'Button', 'Làm mới', null, ['refresh'], [], 1),
      node(18, 10, 'Button', 'Đồng bộ đĩa', null, ['sync'], [], 1),
      node(19, 10, 'Button', 'Khởi động lại', null, ['reboot'], [], 1),
      node(20, 10, 'Button', 'Tắt máy', null, ['shutdown'], [], 1),
    ],
  });
  const systemWin = findWindowSection(h, 'System');
  assert.ok(systemWin, 'cửa sổ System phải được vẽ generic trong #windows');
  const systemText = systemWin.textContent;
  for (const needle of [
    'uname', 'ViFastOs riscv64 bootinfo-v3',
    'uptime', '12345 ms',
    'date', 'epoch=1767225600 utc=2026-01-01T00:00:00Z',
    'RAM', '6000/8192 KiB',
    'Disk', '6/8162 block',
  ]) {
    assert.ok(systemText.includes(needle), `cửa sổ System thiếu ${needle}: ${JSON.stringify(systemText)}`);
  }
  assert.ok(h.text('tree').includes('System'), 'cây ngữ nghĩa phải có cửa sổ System');
  const click = (label, name, nodeId) => {
    const b = findButton(systemWin, label);
    assert.ok(b, `thiếu nút System ${label}`);
    const before = ws.sent.length;
    b.onclick();
    const frames = ws.sent.slice(before).map((x) => h.P.decodeEnvelope(x));
    assert.strictEqual(frames.length, 1, `nút ${label} phải gửi đúng 1 Invoke`);
    assert.strictEqual(frames[0].action.kind, 'Invoke');
    assert.strictEqual(frames[0].action.name, name, `nút ${label} phải dùng action ${name}`);
    assert.strictEqual(frames[0].action.node, nodeId);
    assert.strictEqual(frames[0].action.arg.kind, 'None');
  };
  click('Làm mới', 'refresh', 17);
  click('Đồng bộ đĩa', 'sync', 18);
  click('Khởi động lại', 'reboot', 19);
  click('Tắt máy', 'shutdown', 20);
}

// **KT-823** — Processes có nút `Dừng` (kill), `Ứng dụng` có nút `Chạy (spawn)` và ô nhập
// `spawn <path> [args]` gửi lệnh qua Terminal.
function caseH() {
  const h = makeHarness();
  const ws = h.ws;
  ws.open();
  deliverEvent(h, ws, {
    kind: 'Snapshot',
    seq: 11,
    root: 1,
    nodes: [
      node(1, null, 'Root', null, null, [], [2, 4, 8, 20], 0),
      node(2, 1, 'Window', 'Terminal', null, [], [3], 0),
      node(3, 2, 'Terminal', 'Shell', { kind: 'Text', value: 'shell>' }, ['run'], [], 2),
      node(4, 1, 'Window', 'Processes', null, [], [5], 0),
      node(5, 4, 'List', 'Tiến trình', null, [], [6, 7], 0),
      node(6, 5, 'ListItem', 'pid=1 state=Running', { kind: 'Int', value: 1 }, ['kill'], [], 0),
      node(7, 5, 'ListItem', 'pid=7 state=Blocked', { kind: 'Int', value: 7 }, ['kill'], [], 0),
      node(8, 1, 'Window', 'Files (guest)', null, [], [9], 0),
      node(9, 8, 'List', '/', null, [], [10], 0),
      node(10, 9, 'ListItem', 'f hello.elf', { kind: 'Text', value: '/hello.elf' }, ['open', 'delete', 'spawn'], [], 0),
      node(20, 1, 'Window', 'Ứng dụng', null, [], [21], 0),
      node(21, 20, 'List', 'ELF', null, [], [22], 0),
      node(22, 21, 'ListItem', 'hello.elf', { kind: 'Text', value: '/hello.elf' }, ['spawn'], [], 0),
    ],
  });
  const procWin = findWindowSection(h, 'Processes');
  assert.ok(procWin, 'cửa sổ Processes phải được vẽ generic trong #windows');
  assert.ok(
    procWin.textContent.includes('pid=1 state=Running'),
    `cửa sổ Processes thiếu tiến trình: ${procWin.textContent}`,
  );
  const killBtn = findButton(procWin, 'Dừng');
  assert.ok(killBtn, 'cửa sổ Processes thiếu nút Dừng (kill)');
  let before = ws.sent.length;
  killBtn.onclick();
  let frames = ws.sent.slice(before).map((x) => h.P.decodeEnvelope(x));
  assert.strictEqual(frames.length, 1, 'kill phải gửi 1 Invoke');
  assert.strictEqual(frames[0].action.kind, 'Invoke');
  assert.strictEqual(frames[0].action.name, 'kill');
  assert.strictEqual(frames[0].action.node, 6);

  const appsWin = findWindowSection(h, 'Ứng dụng');
  assert.ok(appsWin, 'cửa sổ Ứng dụng phải được vẽ generic trong #windows');
  assert.ok(
    appsWin.textContent.includes('hello.elf'),
    `cửa sổ Ứng dụng thiếu hello.elf: ${appsWin.textContent}`,
  );
  const spawnBtn = findButton(appsWin, 'Chạy (spawn)');
  assert.ok(spawnBtn, 'cửa sổ Ứng dụng thiếu nút Chạy (spawn)');
  before = ws.sent.length;
  spawnBtn.onclick();
  frames = ws.sent.slice(before).map((x) => h.P.decodeEnvelope(x));
  assert.strictEqual(frames.length, 1, 'spawn phải gửi 1 Invoke');
  assert.strictEqual(frames[0].action.kind, 'Invoke');
  assert.strictEqual(frames[0].action.name, 'spawn');
  assert.strictEqual(frames[0].action.node, 22);

  const inp = h.el('app-spawn');
  inp.value = 'spawn /hello.elf a b';
  before = ws.sent.length;
  h.el('app-form').onsubmit({ preventDefault() {} });
  frames = ws.sent.slice(before).map((x) => h.P.decodeEnvelope(x));
  assert.strictEqual(frames.length, 1, 'ô nhập spawn phải gửi 1 lệnh Terminal run');
  assert.strictEqual(frames[0].action.kind, 'Invoke');
  assert.strictEqual(frames[0].action.name, 'run');
  assert.strictEqual(frames[0].action.node, 3);
  assert.strictEqual(frames[0].action.arg.kind, 'Text');
  assert.strictEqual(frames[0].action.arg.value, 'spawn /hello.elf a b');
  assert.strictEqual(frames[0].expected_version, null);
  assert.strictEqual(inp.value, '', 'gửi xong thì xoá ô nhập spawn');
}

// **`KT-822`** — File Manager guest: cwd/up/mkdir/create/open/save/rename đi qua node ngữ nghĩa
// của `Files (guest)`, không rơi vào map demo.
function caseI() {
  const h = makeHarness();
  const ws = h.ws;
  ws.open();
  deliverEvent(h, ws, { kind: 'Snapshot', seq: 5, root: 1, nodes: guestFsSnapshotNodes() });
  const framesSince = (n) => ws.sent.slice(n).map((b) => h.P.decodeEnvelope(b));
  const guestWin = findWindowSection(h, 'Files (guest)');
  assert.ok(guestWin, 'cửa sổ Files (guest) phải được vẽ generic trong #windows');

  assert.strictEqual(h.text('guest-cwd'), '/app', 'phải hiện cwd từ nhãn List Files (guest)');
  assert.strictEqual(h.el('btn-guest-up').disabled, false, 'cwd /app ⇒ nút Lên (..) bật');

  // Mở thư mục `d sub`: gửi open lên đúng ListItem id 22.
  const moDir = findButtonByAria(guestWin, 'Mở d sub');
  assert.ok(moDir, 'thiếu nút Mở cho thư mục d sub');
  let before = ws.sent.length;
  moDir.onclick();
  let frames = framesSince(before);
  assert.strictEqual(frames.length, 1, `Mở thư mục phải gửi 1 action, nhận ${frames.length}`);
  assert.strictEqual(frames[0].action.kind, 'Invoke');
  assert.strictEqual(frames[0].action.node, 22);
  assert.strictEqual(frames[0].action.name, 'open');
  assert.strictEqual(frames[0].action.arg.kind, 'None');

  // Mở tệp `f a.txt`: gửi open lên ListItem id 23.
  const moFile = findButtonByAria(guestWin, 'Mở f a.txt');
  assert.ok(moFile, 'thiếu nút Mở cho tệp f a.txt');
  before = ws.sent.length;
  moFile.onclick();
  frames = framesSince(before);
  assert.strictEqual(frames.length, 1);
  assert.strictEqual(frames[0].action.node, 23);
  assert.strictEqual(frames[0].action.name, 'open');

  // Lên (..): gửi up lên List Files (guest) id 21.
  before = ws.sent.length;
  h.el('btn-guest-up').onclick();
  frames = framesSince(before);
  assert.strictEqual(frames.length, 1, 'nút Lên (..) phải gửi 1 action');
  assert.strictEqual(frames[0].action.kind, 'Invoke');
  assert.strictEqual(frames[0].action.node, 21);
  assert.strictEqual(frames[0].action.name, 'up');

  // Tạo thư mục: gửi mkdir lên List Files (guest) id 21 (KHÔNG phải workspace list id 5).
  h.el('guest-mkdir-name').value = 'app2';
  before = ws.sent.length;
  h.el('guest-mkdir-form').onsubmit({ preventDefault() {} });
  frames = framesSince(before);
  assert.strictEqual(frames.length, 1, `tạo thư mục phải gửi 1 action, nhận ${frames.length}`);
  assert.strictEqual(frames[0].action.kind, 'Invoke');
  assert.strictEqual(frames[0].action.node, 21, 'mkdir phải đi về node Files (guest), không map demo');
  assert.strictEqual(frames[0].action.name, 'mkdir');
  assert.strictEqual(frames[0].action.arg.kind, 'Text');
  assert.strictEqual(frames[0].action.arg.value, 'app2');

  // Tạo tệp: gửi create lên List Files (guest) id 21 với arg `tên\nnội dung`.
  h.el('guest-create-name').value = 'new.txt';
  h.el('guest-create-text').value = 'xin chào';
  before = ws.sent.length;
  h.el('guest-create-form').onsubmit({ preventDefault() {} });
  frames = framesSince(before);
  assert.strictEqual(frames.length, 1, `tạo tệp phải gửi 1 action, nhận ${frames.length}`);
  assert.strictEqual(frames[0].action.kind, 'Invoke');
  assert.strictEqual(frames[0].action.node, 21, 'create phải đi về node Files (guest), không map demo');
  assert.strictEqual(frames[0].action.name, 'create');
  assert.strictEqual(frames[0].action.arg.kind, 'Text');
  assert.strictEqual(frames[0].action.arg.value, 'new.txt\nxin chào');

  // Đổi tên: bấm Đổi tên trên f a.txt rồi gửi rename lên ListItem id 23.
  const renameBtn = findButtonByAria(guestWin, 'Đổi tên f a.txt');
  assert.ok(renameBtn, 'thiếu nút Đổi tên cho tệp f a.txt');
  renameBtn.onclick();
  h.el('guest-rename-to').value = 'b.txt';
  before = ws.sent.length;
  h.el('guest-rename-form').onsubmit({ preventDefault() {} });
  frames = framesSince(before);
  assert.strictEqual(frames.length, 1, `đổi tên phải gửi 1 action, nhận ${frames.length}`);
  assert.strictEqual(frames[0].action.kind, 'Invoke');
  assert.strictEqual(frames[0].action.node, 23);
  assert.strictEqual(frames[0].action.name, 'rename');
  assert.strictEqual(frames[0].action.arg.value, 'b.txt');

  // Lưu sửa tệp: editor được nạp từ Preview, bấm Lưu gửi save lên ListItem id 23 khớp path /app/a.txt.
  assert.strictEqual(h.el('guest-edit-text').value, 'nội dung cũ', 'editor phải nạp nội dung Preview');
  h.el('guest-edit-text').value = 'nội dung mới';
  before = ws.sent.length;
  h.el('guest-save-form').onsubmit({ preventDefault() {} });
  frames = framesSince(before);
  assert.strictEqual(frames.length, 1, `lưu tệp phải gửi 1 action, nhận ${frames.length}`);
  assert.strictEqual(frames[0].action.kind, 'Invoke');
  assert.strictEqual(frames[0].action.node, 23, 'save phải nhắm ListItem tệp đang mở');
  assert.strictEqual(frames[0].action.name, 'save');
  assert.strictEqual(frames[0].action.arg.value, 'nội dung mới');

  // Không action nào của form guest nhắm nhầm List `Files` của workspace (id 5).
  const touched = framesSince(0).filter((f) => f.action.kind === 'Invoke').map((f) => f.action.node);
  assert.ok(!touched.includes(5), `form guest nhắm nhầm node workspace: ${JSON.stringify(touched)}`);
}


function caseJ() {
  // KT-822: Rejected::App (vd. write vượt MAX_LINE) phải hiện thông báo rõ trên #guest-error.
  const h = makeHarness();
  const ws = h.ws;
  ws.open();
  deliverEvent(h, ws, { kind: 'Snapshot', seq: 5, root: 1, nodes: guestFsSnapshotNodes() });
  const before = ws.sent.length;
  h.el('guest-edit-text').value = 'nội dung mới';
  h.el('guest-save-form').onsubmit({ preventDefault() {} });
  const frames = ws.sent.slice(before).map((b) => h.P.decodeEnvelope(b));
  assert.strictEqual(frames.length, 1);
  deliverEvent(h, ws, {
    kind: 'Rejected',
    action_id: frames[0].action_id,
    reason: { kind: 'App', message: 'lệnh `write` dài 93 byte vượt giới hạn 64 byte' },
  });
  assert.ok(
    h.text('guest-error').includes('64'),
    `#guest-error phải nêu rõ lỗi từ chối: ${JSON.stringify(h.text('guest-error'))}`,
  );
  assert.ok(h.text('log').includes('64'), 'log phải ghi lý do từ chối');}

// **KT-841b** (`DM-04`) — terminal resize: nút Maximize gửi `Action::Resize {cols, rows}` tính
// theo khung (mặc định 120×40 khi không đo được layout), render kích thước từ nút `Label`
// `size` trong cây semantic, bấm lại trở về 80×24; codec JS `proto.js` round-trip thẻ 5.
function resizeSnapshotNodes(sizeText) {
  return [
    node(1, null, 'Root', null, null, [], [2], 0),
    node(2, 1, 'Window', 'Terminal', null, [], [3], 0),
    node(3, 2, 'Terminal', 'Shell', { kind: 'Text', value: 'shell>' }, ['run'], [30], 3),
    node(30, 3, 'Label', 'size', { kind: 'Text', value: sizeText || '80x24' }, [], [], 1),
  ];
}

function caseK() {
  const h = makeHarness();
  const ws = h.ws;
  ws.open();
  deliverEvent(h, ws, { kind: 'Snapshot', seq: 5, root: 1, nodes: resizeSnapshotNodes('80x24') });

  // Codec JS: thẻ 5 round-trip + từ chối thẻ lạ/cụt.
  const env = {
    action_id: 9,
    expected_version: null,
    action: { kind: 'Resize', cols: 120, rows: 40 },
  };
  const rt = h.P.decodeEnvelope(h.P.encodeEnvelope(env));
  assert.strictEqual(rt.action.kind, 'Resize', 'proto.js Resize roundtrip');
  assert.strictEqual(rt.action.cols, 120);
  assert.strictEqual(rt.action.rows, 40);
  assert.strictEqual(rt.action_id, 9);
  assert.strictEqual(rt.expected_version, null);
  assert.deepStrictEqual(Array.from(h.P.encodeEnvelope(env)), [1, 9, 0, 5, 120, 40]);
  // **KT-880b** — thẻ action 6 là `Action::Input` (KT-879) ⇒ thẻ lạ giờ là 7.
  assert.throws(() => h.P.decodeEnvelope(new Uint8Array([1, 9, 0, 7])), /BadTag:7/);
  assert.throws(() => h.P.decodeEnvelope(new Uint8Array([1, 9, 0, 5, 120])), /Truncated/);

  const before = ws.sent.length;
  h.el('btn-term-max').onclick();
  let frames = ws.sent.slice(before).map((b) => h.P.decodeEnvelope(b));
  assert.strictEqual(frames.length, 1, `Maximize phải gửi đúng 1 action, được ${frames.length}`);
  assert.strictEqual(frames[0].action.kind, 'Resize');
  assert.strictEqual(frames[0].action.cols, 120);
  assert.strictEqual(frames[0].action.rows, 40);
  assert.strictEqual(frames[0].expected_version, null);

  // Upsert nút size từ guest phản ánh kích thước mới; render hiện đúng.
  deliverEvent(h, ws, {
    kind: 'Upsert',
    seq: 6,
    node: node(30, 3, 'Label', 'size', { kind: 'Text', value: '120x40' }, [], [], 2),
  });
  assert.ok(
    h.text('term-size').includes('120') && h.text('term-size').includes('40'),
    `#term-size phải phản ánh 120x40: ${JSON.stringify(h.text('term-size'))}`,
  );
  assert.ok(h.text('tree').includes('120x40'), 'cây semantic phải có 120x40');
  assert.ok(h.el('term-out').className.includes('term-max'), 'panel Terminal phải bật term-max khi maximize');

  // Bấm lại ⇒ trở về 80×24.
  const before2 = ws.sent.length;
  h.el('btn-term-max').onclick();
  frames = ws.sent.slice(before2).map((b) => h.P.decodeEnvelope(b));
  assert.strictEqual(frames.length, 1);
  assert.strictEqual(frames[0].action.kind, 'Resize');
  assert.strictEqual(frames[0].action.cols, 80);
  assert.strictEqual(frames[0].action.rows, 24);
  deliverEvent(h, ws, {
    kind: 'Upsert',
    seq: 7,
    node: node(30, 3, 'Label', 'size', { kind: 'Text', value: '80x24' }, [], [], 3),
  });
  assert.ok(h.text('term-size').includes('80'), `trở về 80×24: ${JSON.stringify(h.text('term-size'))}`);
  assert.ok(!h.el('term-out').className.includes('term-max'), 'bỏ term-max khi thu nhỏ');

  // Rejected từ gateway (vd. NoWriteLease) phải hiện lỗi cho người dùng.
  const before3 = ws.sent.length;
  h.el('btn-term-max').onclick();
  frames = ws.sent.slice(before3).map((b) => h.P.decodeEnvelope(b));
  deliverEvent(h, ws, {
    kind: 'Rejected',
    action_id: frames[0].action_id,
    reason: { kind: 'NoWriteLease' },
  });
  assert.ok(
    h.text('term-size').includes('NoWriteLease') || h.text('log').includes('NoWriteLease'),
    'Rejected phải hiện rõ lý do',
  );
}

// **KT-860** — cửa sổ/ứng dụng mới (không có bảng riêng) phải tự hiện trong `#windows` và mọi
// Role được vẽ/điều khiển generic: Window, Group, Label, TextField (SetValue), Button/ListItem
// (Invoke kể cả action lạ), Terminal phụ và Role::Unknown(900) không làm sập renderer.
function syntheticAppNodes() {
  return [
    node(1, null, 'Root', null, null, [], [2, 40, 50], 0),
    node(2, 1, 'Window', 'Terminal', null, [], [3], 0),
    node(3, 2, 'Terminal', 'Shell', { kind: 'Text', value: 'shell>' }, ['run'], [], 0),
    node(40, 1, 'Window', 'Ghi chú mới', null, [], [41, 42, 43, 44, 46, 48], 0),
    node(41, 40, 'Label', 'title', { kind: 'Text', value: 'Xin chào' }, [], [], 0),
    node(42, 40, 'TextField', 'note', { kind: 'Text', value: 'nháp' }, [], [], 2),
    node(43, 40, 'Button', 'Phát', null, ['launch'], [], 1),
    node(44, 40, 'Group', 'Nhóm', null, [], [45], 0),
    node(45, 44, 'Label', 'inside', { kind: 'Text', value: 'bên trong' }, [], [], 0),
    node(46, 40, 'List', 'Mục', null, ['refresh'], [47], 0),
    node(47, 46, 'ListItem', 'alpha', { kind: 'Text', value: '1 B' }, ['open', 'inspect'], [], 0),
    node(48, 40, { Unknown: 900 }, 'bí ẩn', { kind: 'Text', value: 'giá trị lạ' }, [], [49], 0),
    node(49, 48, 'Label', 'con', { kind: 'Text', value: 'con của lạ' }, [], [], 0),
    node(50, 1, 'Window', 'Cửa sổ phụ', null, [], [51], 0),
    node(51, 50, 'Terminal', 'Shell phụ', { kind: 'Text', value: 'terminal phụ' }, ['run'], [], 0),
  ];
}

function caseL() {
  const h = makeHarness();
  const ws = h.ws;
  ws.open();
  deliverEvent(h, ws, { kind: 'Snapshot', seq: 5, root: 1, nodes: syntheticAppNodes() });
  const framesSince = (n) => ws.sent.slice(n).map((b) => h.P.decodeEnvelope(b));

  const notes = findWindowSection(h, 'Ghi chú mới');
  assert.ok(notes, 'cửa sổ mới không cần bảng riêng phải tự xuất hiện trong #windows');
  const text = notes.textContent;
  for (const needle of [
    'title', 'Xin chào', 'Nhóm', 'bên trong', 'Mục', 'alpha', '1 B',
    'bí ẩn', 'giá trị lạ', 'con của lạ', 'Unknown(900)',
  ]) {
    assert.ok(text.includes(needle), `cửa sổ generic thiếu ${needle}: ${JSON.stringify(text)}`);
  }
  assert.ok(h.text('tree').includes('Ghi chú mới'), 'dump cây vẫn chứa cửa sổ mới');

  // Terminal phụ (không phải Terminal chính) được vẽ generic bằng Role::Terminal.
  const aux = findWindowSection(h, 'Cửa sổ phụ');
  assert.ok(aux && aux.textContent.includes('terminal phụ'), 'cửa sổ mới với Terminal role phải vẽ theo Role');
  assert.ok(!h.text('term-out').includes('terminal phụ'), '#term-out chỉ theo Terminal chính (đầu tiên)');

  // TextField: sửa giá trị ⇒ generic SetValue (không cần action/panel riêng).
  const input = findInputValue(notes, 'nháp');
  assert.ok(input, 'TextField phải render <input> với giá trị nút');
  input.value = 'đã sửa';
  let before = ws.sent.length;
  input.onchange();
  let frames = framesSince(before);
  assert.strictEqual(frames.length, 1, 'TextField change phải gửi 1 SetValue');
  assert.strictEqual(frames[0].action.kind, 'SetValue');
  assert.strictEqual(frames[0].action.node, 42);
  assert.strictEqual(frames[0].action.value.kind, 'Text');
  assert.strictEqual(frames[0].action.value.value, 'đã sửa');
  assert.strictEqual(frames[0].expected_version, 2);

  // Button generic + action lạ: Invoke đúng node, đúng expected_version.
  const launch = findButton(notes, 'Phát');
  assert.ok(launch, 'Button trong cửa sổ mới phải có nút');
  before = ws.sent.length;
  launch.onclick();
  frames = framesSince(before);
  assert.strictEqual(frames.length, 1, 'Button phải gửi 1 Invoke');
  assert.strictEqual(frames[0].action.kind, 'Invoke');
  assert.strictEqual(frames[0].action.node, 43);
  assert.strictEqual(frames[0].action.name, 'launch');
  assert.strictEqual(frames[0].action.arg.kind, 'None');
  assert.strictEqual(frames[0].expected_version, 1);

  // List action generic (refresh) — không cần biết cửa sổ nào.
  const refresh = findButton(notes, 'Làm mới');
  assert.ok(refresh, 'List action refresh phải render nút generic');
  before = ws.sent.length;
  refresh.onclick();
  frames = framesSince(before);
  assert.strictEqual(frames.length, 1);
  assert.strictEqual(frames[0].action.node, 46);
  assert.strictEqual(frames[0].action.name, 'refresh');

  // ListItem action lạ (inspect) và action chuẩn (open): Invoke + expected_version của nút.
  const inspect = findButton(notes, 'inspect');
  assert.ok(inspect, 'ListItem action lạ phải render nút generic');
  before = ws.sent.length;
  inspect.onclick();
  frames = framesSince(before);
  assert.strictEqual(frames.length, 1);
  assert.strictEqual(frames[0].action.node, 47);
  assert.strictEqual(frames[0].action.name, 'inspect');
  assert.strictEqual(frames[0].action.arg.kind, 'None');
  assert.strictEqual(frames[0].expected_version, 0);

  const open = findButtonByAria(notes, 'Mở alpha');
  assert.ok(open, 'ListItem open phải có nút Mở');
  before = ws.sent.length;
  open.onclick();
  frames = framesSince(before);
  assert.strictEqual(frames.length, 1);
  assert.strictEqual(frames[0].action.node, 47);
  assert.strictEqual(frames[0].action.name, 'open');
}

// **KT-859** — đường sản phẩm guest-direct: endpoint WS do host tĩnh/launcher cấp qua
// `window.VIFAST_ENDPOINT` (không suy `location.host`), 2 tab cùng cây/seq, reconnect gửi
// `Attach{last_seq}` nhận delta, không tự xin lease cho `Local`, và dev fallback vẫn dùng
// `location.host` khi không có cấu hình.
function caseM() {
  const ep = { mode: 'guest-direct', wsUrl: 'ws://127.0.0.1:18080/ws' };
  const tab1 = makeHarness({ endpoint: ep });
  const s1 = tab1.ws;
  assert.strictEqual(s1.url, ep.wsUrl, 'guest-direct: phải nối WS guest do launcher cấp');
  assert.ok(!s1.url.includes('localhost:8080'), 'không được dựng WS từ location.host của host tĩnh');
  assert.ok(!s1.url.includes('?') && !s1.url.includes('role='), 'WS URL không được chứa query/role');
  assert.strictEqual(
    JSON.stringify(s1.protocols),
    JSON.stringify(['vifast-ui', 'vifast-token.' + FAKE_TOKEN]),
    'token phải đi qua Sec-WebSocket-Protocol, không URL',
  );
  assert.ok(!s1.url.includes(FAKE_TOKEN), 'token không được nằm trong URL');
  assert.ok(tab1.el('token-row'), 'index có token-row (không còn select vai)');
  assert.strictEqual(tab1.elements.has('role'), false, 'app không dùng #role (đã bỏ select vai)');
  s1.open();

  const tab2 = makeHarness({ endpoint: ep });
  const s2 = tab2.ws;
  assert.strictEqual(s2.url, ep.wsUrl, 'tab 2 cũng nối thẳng cùng WS guest');
  s2.open();

  const smallTree = (txt) => [
    node(1, null, 'Root', null, null, [], [2], 0),
    node(2, 1, 'Window', 'Terminal', null, [], [3], 0),
    node(3, 2, 'Terminal', 'Shell', { kind: 'Text', value: txt }, ['run'], [], 1),
  ];
  deliverEvent(tab1, s1, { kind: 'Snapshot', seq: 7, root: 1, nodes: smallTree('cây chung') });
  deliverEvent(tab2, s2, { kind: 'Snapshot', seq: 7, root: 1, nodes: smallTree('cây chung') });
  assert.strictEqual(tab1.text('seq'), 'seq=7');
  assert.strictEqual(tab2.text('seq'), 'seq=7');
  assert.ok(tab1.text('tree').includes('cây chung'));
  assert.ok(tab2.text('tree').includes('cây chung'));

  // Cùng một Upsert phát cho cả 2 tab ⇒ cùng seq, cùng cây.
  const upsert8 = {
    kind: 'Upsert',
    seq: 8,
    node: node(3, 2, 'Terminal', 'Shell', { kind: 'Text', value: 'cây chung + delta' }, ['run'], [], 2),
  };
  deliverEvent(tab1, s1, upsert8);
  deliverEvent(tab2, s2, upsert8);
  for (const h of [tab1, tab2]) {
    assert.strictEqual(h.text('seq'), 'seq=8');
    assert.ok(h.text('tree').includes('cây chung + delta'), 'cả 2 tab phải thấy cùng cập nhật');
  }

  // Tab 1 giữ lease (qua UI) rồi tab 2 mất mạng/nối lại: Attach{last_seq} nhận delta, không lệch lease.
  const before = s1.sent.length;
  tab1.el('btn-lease').onclick();
  const req = tab1.P.decodeEnvelope(s1.sent[before]);
  assert.strictEqual(req.action.kind, 'Session');
  assert.strictEqual(req.action.op.kind, 'RequestWrite');
  const lease9 = { kind: 'Lease', seq: 9, holder: { client: 3, actor: { kind: 'Agent', id: 2 } } };
  deliverEvent(tab1, s1, lease9);
  deliverEvent(tab2, s2, lease9);
  assert.strictEqual(tab1.text('lease').includes('Agent#2'), true, 'tab 1 thấy lease Agent#2');
  assert.strictEqual(tab2.text('lease').includes('Agent#2'), true, 'tab 2 thấy cùng lease');

  s2.drop();
  assert.ok(tab2.text('status').includes('Mất kết nối'));
  assert.deepStrictEqual(tab2.pendingDelays(), [500]);
  tab2.runTimers();
  const s2b = tab2.sockets[tab2.sockets.length - 1];
  assert.notStrictEqual(s2b, s2);
  assert.strictEqual(s2b.url, ep.wsUrl, 'reconnect phải dùng lại endpoint guest-direct');
  assert.strictEqual(
    JSON.stringify(s2b.protocols),
    JSON.stringify(['vifast-ui', 'vifast-token.' + FAKE_TOKEN]),
    'reconnect phải gửi lại token qua subprotocol (từ bộ nhớ tab)',
  );
  s2b.open();
  const attach = tab2.P.decodeEnvelope(s2b.sent[0]);
  assert.strictEqual(attach.action.kind, 'Session');
  assert.strictEqual(attach.action.op.kind, 'Attach');
  assert.strictEqual(attach.action.op.last_seq, 9, 'reconnect phải gửi Attach{last_seq} cũ');
  deliverEvent(tab2, s2b, {
    kind: 'Upsert',
    seq: 10,
    node: node(3, 2, 'Terminal', 'Shell', { kind: 'Text', value: 'reconnect-delta' }, ['run'], [], 3),
  });
  assert.strictEqual(tab2.text('seq'), 'seq=10');
  assert.ok(tab2.text('tree').includes('reconnect-delta'));
  assert.ok(!tab2.text('tree').includes('cây chung + delta'), 'delta thay node, không lệch cây');

  // Guest-direct: Web không bao giờ là Local — Hello Local (nếu bị giả) không tự xin lease.
  const beforeLocal = s1.sent.length;
  deliverEvent(tab1, s1, { kind: 'Hello', client: 1, actor: { kind: 'Local' } });
  const localSent = s1.sent.slice(beforeLocal).map((b) => tab1.P.decodeEnvelope(b));
  assert.strictEqual(
    localSent.filter((f) => f.action.kind === 'Session' && f.action.op.kind === 'RequestWrite').length,
    0,
    'guest-direct không tự xin lease cho Local',
  );

  // Dev fallback: không có `window.VIFAST_ENDPOINT` ⇒ vẫn `ws://location.host/ws` (không query),
  // token vẫn qua subprotocol.
  const legacy = makeHarness();
  assert.strictEqual(
    legacy.ws.url,
    'ws://localhost:8080/ws',
    'dev fallback dùng location.host + /ws không query/role',
  );
  assert.strictEqual(
    JSON.stringify(legacy.ws.protocols),
    JSON.stringify(['vifast-ui', 'vifast-token.' + FAKE_TOKEN]),
    'dev fallback cũng gửi token qua subprotocol',
  );
  // Không nối khi chưa có token (không tạo socket).
  const blank = makeHarness({ token: '' });
  assert.strictEqual(blank.ws, undefined, 'chưa có token thì không mở WS');
  assert.ok(blank.text('status').includes('nhập token'), 'trạng thái phải nhắc nhập token');
}

// **`KT-883`** — cây **dùng chung** Web/Native: đọc `test/fixtures/kt883-tree.tsv` (cùng tệp
// `user/gpusrv/tests/render.rs` đọc) — 4 Window + mọi Role + action generic, không bảng riêng.
function parseTreeFixture() {
  const raw = fs.readFileSync(
    require('path').join(__dirname, '../../../test/fixtures/kt883-tree.tsv'),
    'utf8',
  );
  const nodes = [];
  for (const line of raw.split(/\r?\n/)) {
    if (!line || line.startsWith('#')) continue;
    const cols = line.split('\t');
    assert.strictEqual(cols.length, 10, `fixture chung sai cột: ${line}`);
    const [idS, parentS, roleS, labelS, valueKind, valueS, versionS, stateS, actionsS, childrenS] = cols;
    let value = { kind: 'None' };
    if (valueKind === 'text') value = { kind: 'Text', value: valueS };
    else if (valueKind === 'int') value = { kind: 'Int', value: Number(valueS) };
    const role = roleS.startsWith('Unknown(')
      ? { Unknown: Number(roleS.slice('Unknown('.length, -1)) }
      : roleS;
    nodes.push({
      id: Number(idS),
      parent: parentS === '-' ? null : Number(parentS),
      role,
      label: labelS === '-' ? null : labelS,
      value,
      actions: actionsS === '-' ? [] : actionsS.split(','),
      state: Number(stateS),
      children: childrenS === '-' ? [] : childrenS.split(',').map(Number),
      version: Number(versionS),
    });
  }
  return nodes;
}

function caseN() {
  const h = makeHarness();
  const ws = h.ws;
  ws.open();
  const nodes = parseTreeFixture();
  deliverEvent(h, ws, { kind: 'Snapshot', seq: 21, root: 1, nodes });

  // Web vẽ Terminal chính vào #term-out (không lặp lại trong #windows); các Window còn lại
  // trong #windows theo Role. Cùng cây fixture với native.
  assert.ok(h.text('term-out').includes('shell>'), 'fixture chung: Terminal chính phải vào #term-out');
  for (const label of ['Files', 'Processes', 'Ghi chú']) {
    assert.ok(findWindowSection(h, label), `fixture chung: Web thiếu cửa sổ ${label}`);
  }
  const files = findWindowSection(h, 'Files');
  assert.ok(files.textContent.includes('hello.txt') && files.textContent.includes('notes.txt'));
  const proc = findWindowSection(h, 'Processes');
  for (const needle of ['Tiến trình', 'shell', 'Nhóm', 'bên trong', 'Phát']) {
    assert.ok(proc.textContent.includes(needle), `fixture chung: Processes thiếu ${needle}`);
  }
  const notes = findWindowSection(h, 'Ghi chú');
  for (const needle of ['title', 'Xin chào', 'bí ẩn', 'giá trị lạ', 'con của lạ']) {
    assert.ok(notes.textContent.includes(needle), `fixture chung: Ghi chú thiếu ${needle}`);
  }

  // TextField node 32 (từ fixture chung): generic SetValue.
  const input = findInputValue(notes, 'nháp');
  assert.ok(input, 'fixture chung: TextField "note" phải render <input>');
  input.value = 'từ web';
  let before = ws.sent.length;
  input.onchange();
  let frames = ws.sent.slice(before).map((b) => h.P.decodeEnvelope(b));
  assert.strictEqual(frames.length, 1);
  assert.strictEqual(frames[0].action.kind, 'SetValue');
  assert.strictEqual(frames[0].action.node, 32);
  assert.strictEqual(frames[0].action.value.value, 'từ web');

  // Button node 27 nằm trong Group node 25: generic Invoke.
  const launch = findButton(proc, 'Phát');
  assert.ok(launch, 'fixture chung: Button trong Group phải render nút');
  before = ws.sent.length;
  launch.onclick();
  frames = ws.sent.slice(before).map((b) => h.P.decodeEnvelope(b));
  assert.strictEqual(frames.length, 1);
  assert.strictEqual(frames[0].action.kind, 'Invoke');
  assert.strictEqual(frames[0].action.node, 27);
  assert.strictEqual(frames[0].action.name, 'launch');
}


// **KT-880b** — Web boundary: TextField trong cây semantic do **IME guest** compose (browser
// KHÔNG compose): keydown thô → `Action::Input(RawKey)`; `Preedit/PreeditClear/Commit/
// PassThrough` từ gateway hiển thị/ghi node qua `SetValue`; không double-compose; chrome
// ngoài cây (`#token`) vẫn là <input> thường (browser compose bình thường).
function caseO() {
  const h = makeHarness();
  const ws = h.ws;
  ws.open();
  const textNodes = [
    node(1, null, 'Root', null, null, [], [2], 0),
    node(2, 1, 'Window', 'Text', null, [], [3], 0),
    node(3, 2, 'TextField', 'note', { kind: 'Text', value: 'ViFastOs' }, ['set_value'], [], 0),
  ];
  deliverEvent(h, ws, { kind: 'Snapshot', seq: 20, root: 1, nodes: textNodes });
  const input = h.el('ui-field-3');
  assert.ok(input, 'TextField node phải render input id=ui-field-3');
  // (1) Không cho browser compose/chèn: readOnly + inputmode=none + handler composition chặn.
  assert.strictEqual(input.readOnly, true, 'ô trong cây phải readOnly (chặn IME trình duyệt)');
  assert.strictEqual(input.getAttribute('inputmode'), 'none');
  assert.strictEqual(input.getAttribute('data-ime'), 'guest');
  assert.strictEqual(typeof input.oncompositionstart, 'function');
  let prevented = 0;
  const pe = () => { prevented++; };
  input.oncompositionstart({ preventDefault: pe });
  input.oncompositionupdate({ preventDefault: pe });
  input.oncompositionend({ preventDefault: pe });
  input.onbeforeinput({ preventDefault: pe });
  assert.strictEqual(prevented, 4, 'composition*/beforeinput phải bị preventDefault');
  // Chrome ngoài cây (#token): KHÔNG readOnly, không data-ime ⇒ trình duyệt tự compose bình thường.
  const token = h.el('token');
  assert.notStrictEqual(token.readOnly, true, '#token ngoài cây không bị tắt compose');
  assert.strictEqual(token.getAttribute('data-ime'), null);
  assert.strictEqual(token.oncompositionstart, undefined);

  // (2) Focus gửi Action::Focus; Focus event cấp session.
  let before = ws.sent.length;
  input.focus();
  let frames = ws.sent.slice(before).map((b) => h.P.decodeEnvelope(b));
  assert.strictEqual(frames.length, 1);
  assert.strictEqual(frames[0].action.kind, 'Focus');
  assert.strictEqual(frames[0].action.node, 3);
  deliverEvent(h, ws, {
    kind: 'Input',
    input: { kind: 'Focus', session: 9, node: 3, field_kind: 3 },
  });

  // (3) Gõ `tieengs` (Telex): mỗi keydown → RawKey Press (keycode Linux) + preventDefault;
  //     KHÔNG có SetValue nào (browser không tự chèn ký tự).
  const textKeys = [
    ['KeyT', 20], ['KeyI', 23], ['KeyE', 18], ['KeyE', 18],
    ['KeyN', 49], ['KeyG', 34], ['KeyS', 31],
  ];
  before = ws.sent.length;
  for (const [code] of textKeys) {
    let pd = 0;
    input.onkeydown({ code, shiftKey: false, ctrlKey: false, altKey: false, metaKey: false, repeat: false, preventDefault: () => { pd++; } });
    assert.strictEqual(pd, 1, `keydown ${code} phải preventDefault`);
  }
  frames = ws.sent.slice(before).map((b) => h.P.decodeEnvelope(b));
  assert.strictEqual(frames.length, 7, '7 phím ⇒ 7 RawKey, không SetValue');
  for (let i = 0; i < textKeys.length; i++) {
    assert.strictEqual(frames[i].action.kind, 'Input');
    assert.strictEqual(frames[i].action.input.kind, 'RawKey');
    assert.strictEqual(frames[i].action.input.node, 3);
    assert.strictEqual(frames[i].action.input.session, 9);
    assert.strictEqual(frames[i].action.input.key, textKeys[i][1]);
    assert.strictEqual(frames[i].action.input.phase, 0);
    assert.strictEqual(frames[i].action.input.modifiers, 0);
  }

  // (4) Preedit từ guest hiển thị (span riêng), KHÔNG vào node/input value.
  let pre = h.el('ui-preedit-3');
  for (const t of ['t', 'ti', 'tie', 'tiee', 'tieen', 'tieeng', 'tiếng']) {
    deliverEvent(h, ws, {
      kind: 'Input',
      input: { kind: 'Preedit', session: 9, node: 3, text: t, cursor: Array.from(t).length, mode: 1 },
    });
    pre = h.el('ui-preedit-3');
    assert.strictEqual(pre.textContent, t, 'preedit phải hiển thị');
    assert.strictEqual(h.el('ui-field-3').value, 'ViFastOs', 'preedit không được ghi vào node');
  }

  // (5) Space: PreeditClear + Commit `tiếng` + PassThrough `" "` ⇒ đúng 2 SetValue (không double).
  before = ws.sent.length;
  deliverEvent(h, ws, { kind: 'Input', input: { kind: 'PreeditClear', session: 9, node: 3 } });
  deliverEvent(h, ws, { kind: 'Input', input: { kind: 'Commit', session: 9, node: 3, text: 'tiếng' } });
  deliverEvent(h, ws, { kind: 'Input', input: { kind: 'PassThrough', session: 9, node: 3, key: 57, modifiers: 0, phase: 0, text: ' ' } });
  frames = ws.sent.slice(before).map((b) => h.P.decodeEnvelope(b));
  assert.strictEqual(frames.length, 2, 'Commit + PassThrough ⇒ 2 SetValue (một lần mỗi lần chốt)');
  assert.strictEqual(frames[0].action.kind, 'SetValue');
  assert.strictEqual(frames[0].action.node, 3);
  assert.strictEqual(frames[0].action.value.value, 'ViFastOstiếng');
  assert.strictEqual(frames[0].expected_version, null);
  assert.strictEqual(frames[1].action.value.value, 'ViFastOstiếng ');
  assert.strictEqual(h.el('ui-preedit-3').textContent, '', 'preedit clear sau khi chốt');
  // Upsert xác nhận giá trị node (gateway ghi) ⇒ render lại + giữ focus.
  deliverEvent(h, ws, {
    kind: 'Upsert', seq: 21,
    node: node(3, 2, 'TextField', 'note', { kind: 'Text', value: 'ViFastOstiếng ' }, ['set_value'], [], 1),
  });
  const input2 = h.el('ui-field-3');
  assert.strictEqual(input2.value, 'ViFastOstiếng ', 'node value mới phải hiển thị');
  assert.strictEqual(h.sandbox.document.activeElement, input2, 'focus được trả lại sau Upsert');

  // (6) Backspace ngoài preedit: gateway PassThrough 0x08 ⇒ SetValue xoá char cuối.
  before = ws.sent.length;
  emitRawKey(input2, 'Backspace');
  deliverEvent(h, ws, { kind: 'Input', input: { kind: 'PassThrough', session: 9, node: 3, key: 14, modifiers: 0, phase: 0, text: '\u0008' } });
  frames = ws.sent.slice(before).map((b) => h.P.decodeEnvelope(b));
  const sets = frames.filter((f) => f.action.kind === 'SetValue');
  assert.strictEqual(frames.length, 2, 'RawKey Backspace + SetValue xoá');
  assert.strictEqual(sets.length, 1);
  assert.strictEqual(sets[0].action.value.value, 'ViFastOstiếng');

  // (7) Alt+I: ToggleIme vòng Off→Telex→VNI→Off (không gửi RawKey chữ I).
  const toggleModes = [];
  for (let i = 0; i < 3; i++) {
    before = ws.sent.length;
    let pd = 0;
    input2.onkeydown({ code: 'KeyI', altKey: true, shiftKey: false, ctrlKey: false, metaKey: false, repeat: false, preventDefault: () => { pd++; } });
    assert.strictEqual(pd, 1);
    frames = ws.sent.slice(before).map((b) => h.P.decodeEnvelope(b));
    assert.strictEqual(frames.length, 1);
    assert.strictEqual(frames[0].action.kind, 'Input');
    assert.strictEqual(frames[0].action.input.kind, 'ToggleIme');
    toggleModes.push(frames[0].action.input.mode);
  }
  assert.deepStrictEqual(toggleModes, [1, 2, 0], 'Alt+I: Telex → VNI → Off');

  // (8) Blur gửi InputAction::Blur; không còn preedit/session.
  before = ws.sent.length;
  input2.blur();
  frames = ws.sent.slice(before).map((b) => h.P.decodeEnvelope(b));
  assert.strictEqual(frames.length, 1);
  assert.strictEqual(frames[0].action.kind, 'Input');
  assert.strictEqual(frames[0].action.input.kind, 'Blur');

  // (9) Không double-compose: keydown/composition của browser không sinh SetValue nào.
  assert.ok(!frames.some((f) => f.action.kind === 'SetValue'));
}

// **KT-901** — `Rejected` không được xoá draft lạc quan của TextField nếu action_id không khớp
// SetValue đang chờ của ô đó; chỉ Rejected đúng action_id mới bỏ draft + hiển thị lại node.
function caseP() {
  const h = makeHarness();
  const ws = h.ws;
  ws.open();
  deliverEvent(h, ws, {
    kind: 'Snapshot',
    seq: 20,
    root: 1,
    nodes: [
      node(1, null, 'Root', null, null, [], [2], 0),
      node(2, 1, 'Window', 'Text', null, [], [3], 0),
      node(3, 2, 'TextField', 'note', { kind: 'Text', value: 'ViFastOs' }, ['set_value'], [], 0),
    ],
  });
  const input = h.el('ui-field-3');
  assert.ok(input, 'TextField node phải render input id=ui-field-3');
  input.focus();
  let before = ws.sent.length;
  deliverEvent(h, ws, {
    kind: 'Input',
    input: { kind: 'Focus', session: 9, node: 3, field_kind: 3 },
  });
  assert.ok(ws.sent.length >= before, 'Focus qua Action::Focus');

  before = ws.sent.length;
  deliverEvent(h, ws, {
    kind: 'Input',
    input: { kind: 'Commit', session: 9, node: 3, text: 'tiếng' },
  });
  let frames = ws.sent.slice(before).map((b) => h.P.decodeEnvelope(b));
  assert.strictEqual(frames.length, 1, 'Commit ⇒ đúng 1 SetValue');
  assert.strictEqual(frames[0].action.kind, 'SetValue');
  const aid = frames[0].action_id;
  assert.strictEqual(h.el('ui-field-3').value, 'ViFastOstiếng', 'draft lạc quan phải hiển thị');

  // Rejected của action khác (vd. Invoke delete/run) không được làm mất draft của ô đang focus.
  deliverEvent(h, ws, {
    kind: 'Rejected',
    action_id: aid + 1000,
    reason: { kind: 'NoWriteLease' },
  });
  assert.strictEqual(
    h.el('ui-field-3').value,
    'ViFastOstiếng',
    'Rejected khác action_id không được xoá draft TextField',
  );

  // Rejected đúng action_id SetValue đang chờ ⇒ bỏ draft, hiển thị lại giá trị node.
  deliverEvent(h, ws, {
    kind: 'Rejected',
    action_id: aid,
    reason: { kind: 'VersionMismatch', current: 0 },
  });
  assert.strictEqual(
    h.el('ui-field-3').value,
    'ViFastOs',
    'Rejected đúng action_id phải bỏ draft và hiển thị lại node',
  );
}

// **KT-903** — TextField Web chèn/xoá tại con trỏ giữa chuỗi: click đặt con trỏ theo
// `selectionStart`; ArrowLeft/Right/Home/End đổi con trỏ cục bộ (vẫn gửi RawKey); Commit/
// PassThrough chèn tại con trỏ; Backspace xoá code point ngay trước con trỏ.
function caseQ() {
  const h = makeHarness();
  const ws = h.ws;
  ws.open();
  deliverEvent(h, ws, {
    kind: 'Snapshot',
    seq: 30,
    root: 1,
    nodes: [
      node(1, null, 'Root', null, null, [], [2], 0),
      node(2, 1, 'Window', 'Text', null, [], [3], 0),
      node(3, 2, 'TextField', 'note', { kind: 'Text', value: 'ViFastOs' }, ['set_value'], [], 0),
    ],
  });
  let input = h.el('ui-field-3');
  assert.ok(input, 'TextField node phải render input id=ui-field-3');
  input.focus();
  deliverEvent(h, ws, {
    kind: 'Input',
    input: { kind: 'Focus', session: 9, node: 3, field_kind: 3 },
  });

  // (1) Click giữa chuỗi (browser cập nhật selectionStart); Commit chèn đúng tại con trỏ.
  input.selectionStart = 2;
  input.selectionEnd = 2;
  assert.strictEqual(typeof input.onclick, 'function', 'input phải có onclick theo dõi con trỏ');
  input.onclick({});
  deliverEvent(h, ws, {
    kind: 'Input',
    input: { kind: 'Commit', session: 9, node: 3, text: 'X' },
  });
  input = h.el('ui-field-3');
  assert.strictEqual(input.value, 'ViXFastOs', 'Commit phải chèn tại con trỏ giữa chuỗi');
  assert.strictEqual(input.selectionStart, 3, 'con trỏ sau Commit phải sau ký tự vừa chèn');

  // (2) ArrowRight đổi con trỏ 3 → 4, vẫn gửi RawKey (guest chốt preedit như cũ).
  let before = ws.sent.length;
  let pd = 0;
  input.onkeydown({
    code: 'ArrowRight', shiftKey: false, ctrlKey: false, altKey: false, metaKey: false,
    repeat: false, preventDefault: () => { pd++; },
  });
  assert.strictEqual(pd, 1, 'ArrowRight trong ô phải preventDefault');
  const keys = ws.sent.slice(before).map((b) => h.P.decodeEnvelope(b));
  assert.strictEqual(keys.length, 1);
  assert.strictEqual(keys[0].action.kind, 'Input');
  assert.strictEqual(keys[0].action.input.kind, 'RawKey');
  assert.strictEqual(keys[0].action.input.key, 106);
  assert.strictEqual(input.selectionStart, 4, 'ArrowRight phải đổi con trỏ cục bộ');

  // (3) PassThrough ' ' chèn tại con trỏ 4 → 'ViXF astOs'; Backspace xoá đúng dấu cách.
  deliverEvent(h, ws, {
    kind: 'Input',
    input: { kind: 'PassThrough', session: 9, node: 3, key: 57, modifiers: 0, phase: 0, text: ' ' },
  });
  input = h.el('ui-field-3');
  assert.strictEqual(input.value, 'ViXF astOs', 'PassThrough phải chèn tại con trỏ');
  deliverEvent(h, ws, {
    kind: 'Input',
    input: { kind: 'PassThrough', session: 9, node: 3, key: 14, modifiers: 0, phase: 0, text: '\u0008' },
  });
  input = h.el('ui-field-3');
  assert.strictEqual(input.value, 'ViXFastOs', 'Backspace phải xoá ký tự ngay trước con trỏ');

  // (4) Home → 0, gõ '>' đầu chuỗi; End → cuối, gõ '!' cuối chuỗi.
  let pdh = 0;
  input.onkeydown({
    code: 'Home', shiftKey: false, ctrlKey: false, altKey: false, metaKey: false,
    repeat: false, preventDefault: () => { pdh++; },
  });
  assert.strictEqual(pdh, 1);
  assert.strictEqual(input.selectionStart, 0, 'Home phải đưa con trỏ về đầu');
  deliverEvent(h, ws, {
    kind: 'Input',
    input: { kind: 'PassThrough', session: 9, node: 3, key: 57, modifiers: 0, phase: 0, text: '>' },
  });
  input = h.el('ui-field-3');
  assert.strictEqual(input.value, '>ViXFastOs', 'gõ ở đầu chuỗi');
  input.onkeydown({
    code: 'End', shiftKey: false, ctrlKey: false, altKey: false, metaKey: false,
    repeat: false, preventDefault: () => {},
  });
  deliverEvent(h, ws, {
    kind: 'Input',
    input: { kind: 'PassThrough', session: 9, node: 3, key: 57, modifiers: 0, phase: 0, text: '!' },
  });
  input = h.el('ui-field-3');
  assert.strictEqual(input.value, '>ViXFastOs!', 'End rồi gõ phải thêm ở cuối chuỗi');
}

// **KT-904** — vùng chọn trong TextField Web: Shift+Arrow/Shift+End mở rộng vùng chọn;
// Commit thay vùng chọn; Arrow không Shift thu gọn về biên; Backspace xoá vùng chọn.
function caseR() {
  const h = makeHarness();
  const ws = h.ws;
  ws.open();
  deliverEvent(h, ws, {
    kind: 'Snapshot',
    seq: 40,
    root: 1,
    nodes: [
      node(1, null, 'Root', null, null, [], [2], 0),
      node(2, 1, 'Window', 'Text', null, [], [3], 0),
      node(3, 2, 'TextField', 'note', { kind: 'Text', value: 'ViFastOs' }, ['set_value'], [], 0),
    ],
  });
  let input = h.el('ui-field-3');
  input.focus();
  deliverEvent(h, ws, {
    kind: 'Input',
    input: { kind: 'Focus', session: 9, node: 3, field_kind: 3 },
  });
  const key = (code, shiftKey) => {
    let pd = 0;
    input.onkeydown({
      code, shiftKey, ctrlKey: false, altKey: false, metaKey: false, repeat: false,
      preventDefault: () => { pd++; },
    });
    assert.strictEqual(pd, 1, `${code} trong ô phải preventDefault`);
  };

  // (1) Click tại 2, Shift+ArrowRight ×2 ⇒ chọn [2,4) = "Fa"; RawKey có modifier Shift.
  input.selectionStart = 2;
  input.selectionEnd = 2;
  input.onclick({});
  let before = ws.sent.length;
  key('ArrowRight', true);
  key('ArrowRight', true);
  const keys = ws.sent.slice(before).map((b) => h.P.decodeEnvelope(b));
  assert.strictEqual(keys.length, 2, '2 phím mũi tên ⇒ 2 RawKey');
  assert.strictEqual(keys[0].action.input.kind, 'RawKey');
  assert.strictEqual(keys[0].action.input.key, 106);
  assert.strictEqual(keys[0].action.input.modifiers, 1, 'Shift+ArrowRight có modifier Shift');
  assert.strictEqual(input.selectionStart, 2, 'đầu vùng chọn phải giữ tại 2');
  assert.strictEqual(input.selectionEnd, 4, 'cuối vùng chọn phải tới 4');

  // (2) Commit 'Y' thay vùng chọn [2,4) ⇒ 'ViYstOs', con trỏ sau Y (3).
  deliverEvent(h, ws, {
    kind: 'Input',
    input: { kind: 'Commit', session: 9, node: 3, text: 'Y' },
  });
  input = h.el('ui-field-3');
  assert.strictEqual(input.value, 'ViYstOs', 'Commit phải thay vùng chọn');
  assert.strictEqual(input.selectionStart, 3);
  assert.strictEqual(input.selectionEnd, 3);

  // (3) Chọn [2,5) như kéo chuột; ArrowLeft không Shift thu gọn về biên trái (2).
  input.selectionStart = 2;
  input.selectionEnd = 5;
  input.onclick({});
  key('ArrowLeft', false);
  assert.strictEqual(input.selectionStart, 2, 'ArrowLeft thu gọn về đầu vùng chọn');
  assert.strictEqual(input.selectionEnd, 2);
  deliverEvent(h, ws, {
    kind: 'Input',
    input: { kind: 'PassThrough', session: 9, node: 3, key: 14, modifiers: 0, phase: 0, text: '\u0008' },
  });
  input = h.el('ui-field-3');
  assert.strictEqual(input.value, 'VYstOs', 'Backspace sau thu gọn xoá ký tự trước con trỏ');

  // (4) Shift+End từ con trỏ 2 chọn tới cuối; Commit 'Z' ⇒ 'VYZ'.
  input.selectionStart = 2;
  input.selectionEnd = 2;
  input.onclick({});
  key('End', true);
  assert.strictEqual(input.selectionStart, 2, 'Shift+End giữ đầu vùng chọn');
  assert.strictEqual(input.selectionEnd, input.value.length, 'Shift+End chọn tới cuối');
  deliverEvent(h, ws, {
    kind: 'Input',
    input: { kind: 'Commit', session: 9, node: 3, text: 'Z' },
  });
  input = h.el('ui-field-3');
  assert.strictEqual(input.value, 'VYZ', 'Commit thay vùng chọn tới cuối');
  assert.strictEqual(input.selectionStart, 3);
  assert.strictEqual(input.selectionEnd, 3);
}

function emitRawKey(input, code) {
  let pd = 0;
  input.onkeydown({ code, shiftKey: false, ctrlKey: false, altKey: false, metaKey: false, repeat: false, preventDefault: () => { pd++; } });
  assert.strictEqual(pd, 1, `keydown ${code} phải preventDefault`);
  return pd;
}

// **KT-905** — Tab/Shift+Tab giữa hai ô TextField: chuyển focus thật (blur ô cũ + focus ô mới),
// gửi Focus của ô đích và KHÔNG gửi RawKey Tab; vẫn preventDefault.
function caseS() {
  const h = makeHarness();
  const ws = h.ws;
  ws.open();
  deliverEvent(h, ws, {
    kind: 'Snapshot',
    seq: 50,
    root: 1,
    nodes: [
      node(1, null, 'Root', null, null, [], [2], 0),
      node(2, 1, 'Window', 'Text', null, [], [3, 4], 0),
      node(3, 2, 'TextField', 'a', { kind: 'Text', value: 'a' }, ['set_value'], [], 0),
      node(4, 2, 'TextField', 'b', { kind: 'Text', value: 'b' }, ['set_value'], [], 0),
    ],
  });
  let a = h.el('ui-field-3');
  const b = h.el('ui-field-4');
  a.focus();
  deliverEvent(h, ws, {
    kind: 'Input',
    input: { kind: 'Focus', session: 9, node: 3, field_kind: 3 },
  });

  // (1) Tab từ ô 3 ⇒ focus ô 4; frame có Focus node 4, không RawKey Tab.
  let before = ws.sent.length;
  let pd = 0;
  a.onkeydown({
    code: 'Tab', shiftKey: false, ctrlKey: false, altKey: false, metaKey: false,
    repeat: false, preventDefault: () => { pd++; },
  });
  assert.strictEqual(pd, 1, 'Tab chuyển ô phải preventDefault');
  assert.strictEqual(h.sandbox.document.activeElement, b, 'Tab phải focus ô TextField kế');
  let frames = ws.sent.slice(before).map((x) => h.P.decodeEnvelope(x).action);
  assert.ok(frames.some((x) => x.kind === 'Focus' && x.node === 4), 'phải gửi Focus node 4');
  assert.ok(frames.some((x) => x.kind === 'Input' && x.input && x.input.kind === 'Blur'),
    'phải gửi Blur ô cũ');
  assert.ok(!frames.some((x) => x.kind === 'Input' && x.input && x.input.kind === 'RawKey'),
    'Tab chuyển ô không được gửi RawKey');

  // (2) Shift+Tab từ ô 4 ⇒ quay lại ô 3; Focus node 3, không RawKey.
  deliverEvent(h, ws, {
    kind: 'Input',
    input: { kind: 'Focus', session: 10, node: 4, field_kind: 3 },
  });
  before = ws.sent.length;
  pd = 0;
  b.onkeydown({
    code: 'Tab', shiftKey: true, ctrlKey: false, altKey: false, metaKey: false,
    repeat: false, preventDefault: () => { pd++; },
  });
  assert.strictEqual(pd, 1, 'Shift+Tab chuyển ô phải preventDefault');
  assert.strictEqual(h.sandbox.document.activeElement, h.el('ui-field-3'), 'Shift+Tab quay lại ô 3');
  frames = ws.sent.slice(before).map((x) => h.P.decodeEnvelope(x).action);
  assert.ok(frames.some((x) => x.kind === 'Focus' && x.node === 3), 'phải gửi Focus node 3');
  assert.ok(!frames.some((x) => x.kind === 'Input' && x.input && x.input.kind === 'RawKey'),
    'Shift+Tab chuyển ô không được gửi RawKey');
}

const cases = [
  ['A', caseA],
  ['B', caseB],
  ['C', caseC],
  ['D', caseD],
  ['E', caseE],
  ['F', caseF],
  ['G', caseG],
  ['H', caseH],
  ['I', caseI],
  ['J', caseJ],
  ['K', caseK],
  ['L', caseL],
  ['M', caseM],
  ['N', caseN],
  ['O', caseO],
  ['P', caseP],
  ['Q', caseQ],
  ['R', caseR],
  ['S', caseS],
];

(async () => {
  let failed = 0;
  for (const [name, fn] of cases) {
    try {
      await fn();
      console.log(`webapp-case-${name} ok`);
    } catch (err) {
      failed++;
      console.error(`webapp-case-${name} FAIL: ${err && err.stack ? err.stack : err}`);
    }
  }
  if (failed > 0) {
    console.error(`webapp-failed count=${failed}`);
    process.exit(1);
  }
  console.log('webapp-ok A B C D E F G H I J K L M N O P Q R S');
})();
