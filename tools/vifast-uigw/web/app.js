// SPDX-License-Identifier: MIT OR Apache-2.0
// Renderer DOM thuần cho Semantic UI Tree (không giữ state nghiệp vụ phía client).
// **KT-860**: mọi nút do gateway phát được vẽ theo `Role` (Root/Window/List/ListItem/Terminal/
// Button/TextField/Label/Group + Role lạ); không dò cửa sổ theo nhãn. Cửa sổ/ứng dụng mới tự hiện.
(function () {
  'use strict';
  const P = window.VifastProto;
  const $ = (id) => document.getElementById(id);

  let ws = null;
  let myClient = 0;
  let seq = 0;
  let nextAid = 1;
  let nodes = new Map();
  let lease = null;
  let reconnectTimer = null;
  let reconnectDelay = 500;
  let unloading = false;
  let confirmQueue = [];
  let confirmCurrent = null;
  let pendingRuns = [];
  let cmdHistory = [];
  let histPos = 0;
  // **KT-865b** — token đang dùng cho phiên tab (chỉ trong bộ nhớ; xoá khi rời trang).
  let activeToken = '';
  // **KT-822**: mục tệp đang chọn để đổi tên, và khoá nội dung Preview đã nạp vào editor.
  let renameTarget = null;
  let lastPreviewKey = '';
  // **KT-841b** — panel Terminal đang maximize (nút `#btn-term-max`); kích thước gửi gateway
  // tính theo khung hiển thị (fallback 120×40; trần/thấp nhất theo biên `term.vidl`).
  let termMax = false;
  // **KT-860** — bản nháp TextField trong cây (giữ giá trị khi một event khác gây render lại).
  const pendingText = new Map();
  // **KT-880b** — ô TextField trong cây do **IME guest** compose, trình duyệt KHÔNG compose:
  // keydown thô → `Action::Input(RawKey)` → event Preedit/PreeditClear/Commit/Replace/PassThrough
  // → ghi giá trị node qua `SetValue`. Chrome ngoài cây (`#token`, `#term-in`, form…) không đổi.
  // **KT-903/KT-904** — `caret` là vị trí con trỏ (UTF-16 code unit, giống `selectionStart`) trong
  // giá trị TextField đang focus; `anchor` là đầu kia của vùng chọn (`null` ⇒ không chọn). Không
  // gửi `Surrounding`: gateway/engine vẫn không biết con trỏ/vùng chọn, nhưng Web chèn/xoá đúng.
  let fieldFocus = {
    node: null, session: 0, mode: 0, preedit: '', restoring: false, rendering: false,
    caret: null, anchor: null,
  };
  const fieldDraft = new Map(); // nodeId → giá trị đã ghi lạc quan (chờ Upsert)
  // **KT-901** — action_id SetValue lạc quan gần nhất của từng TextField: Rejected chỉ bỏ draft
  // khi đúng action_id này (Rejected của action khác không được xoá bản nháp đang gõ).
  const fieldSetAid = new Map(); // nodeId → action_id
  let fieldPendingKeys = []; // raw key chờ `InputEvent::Focus` cấp session
  const KEY_CODES = {
    Escape: 1, Digit1: 2, Digit2: 3, Digit3: 4, Digit4: 5, Digit5: 6, Digit6: 7, Digit7: 8,
    Digit8: 9, Digit9: 10, Digit0: 11, Minus: 12, Equal: 13, Backspace: 14, Tab: 15,
    KeyQ: 16, KeyW: 17, KeyE: 18, KeyR: 19, KeyT: 20, KeyY: 21, KeyU: 22, KeyI: 23, KeyO: 24,
    KeyP: 25, BracketLeft: 26, BracketRight: 27, Enter: 28, ControlLeft: 29,
    KeyA: 30, KeyS: 31, KeyD: 32, KeyF: 33, KeyG: 34, KeyH: 35, KeyJ: 36, KeyK: 37, KeyL: 38,
    Semicolon: 39, Quote: 40, Backquote: 41, ShiftLeft: 42, Backslash: 43,
    KeyZ: 44, KeyX: 45, KeyC: 46, KeyV: 47, KeyB: 48, KeyN: 49, KeyM: 50,
    Comma: 51, Period: 52, Slash: 53, ShiftRight: 54, AltLeft: 56, Space: 57, CapsLock: 58,
    ControlRight: 97, AltRight: 100, Home: 102, ArrowUp: 103, PageUp: 104, ArrowLeft: 105,
    ArrowRight: 106, End: 107, ArrowDown: 108, PageDown: 109, Insert: 110, Delete: 111,
    MetaLeft: 125, MetaRight: 126,
  };

  // **KT-859** — endpoint do launcher/host tĩnh cung cấp (`/config.js` → `window.VIFAST_ENDPOINT`).
  // Có cấu hình ⇒ đường sản phẩm guest-direct: Web nối thẳng WS của guest (hostfwd loopback), không
  // suy `location.host`, không nhận Local qua query/URL, không tự chọn vai/không tự xin lease.
  // **KT-865b** — mọi transport dùng `/ws` **không query**; token do người dùng nhập (chỉ giữ
  // trong bộ nhớ tab, không lưu vào storage/URL/history/log) và gửi qua
  // `Sec-WebSocket-Protocol: vifast-ui, vifast-token.<token>`; actor/scope do guest suy từ token.
  // Không có cấu hình ⇒ vẫn `ws://${location.host}/ws` (dev, cùng token subprotocol; không query role).
  function endpoint() {
    const ep = window.VIFAST_ENDPOINT;
    if (ep && typeof ep.wsUrl === 'string' && ep.wsUrl) return ep;
    return null;
  }

  // Nhãn nút theo *hành động* (không phụ thuộc cửa sổ nào); hành động lạ hiện nguyên tên.
  const ACTION_LABELS = {
    open: 'Mở',
    delete: 'Xoá',
    rename: 'Đổi tên',
    save: 'Lưu',
    spawn: 'Chạy (spawn)',
    kill: 'Dừng',
    up: 'Lên (..)',
    mkdir: 'Tạo thư mục',
    create: 'Tạo tệp',
    run: 'Chạy',
    refresh: 'Làm mới',
    sync: 'Đồng bộ đĩa',
    reboot: 'Khởi động lại',
    shutdown: 'Tắt máy',
  };
  const DANGER_ACTIONS = new Set(['delete', 'kill', 'reboot', 'shutdown']);
  // Hành động cần tham số có cấu trúc do thanh công cụ chuyên dụng đảm nhiệm (create/mkdir cho
  // danh sách tệp, save cho editor, run cho terminal). Renderer cây không vẽ nút Invoke thiếu arg.
  const TOOLBAR_ACTIONS = new Set(['save', 'run', 'create', 'mkdir']);

  function log(msg) {
    const el = $('log');
    const line = document.createElement('div');
    line.textContent = `[seq=${seq}] ${msg}`;
    el.prepend(line);
    while (el.children.length > 40) el.removeChild(el.lastChild);
  }

  function actorStr(a) {
    if (!a) return 'không';
    return a.kind === 'Local' ? 'Local' : `${a.kind}#${a.id}`;
  }

  function isOpen() {
    return !!ws && ws.readyState === WebSocket.OPEN;
  }

  function setStatus(text, cls) {
    const el = $('status');
    if (!el) return;
    el.textContent = text;
    el.className = 'badge' + (cls ? ' ' + cls : '');
  }

  function setConnectedUi(connected) {
    for (const id of [
      'term-in', 'btn-run', 'btn-term-max', 'file-new', 'btn-file-create',
      'app-spawn', 'btn-app-spawn',
      'btn-guest-up', 'guest-mkdir-name', 'btn-guest-mkdir',
      'guest-create-name', 'guest-create-text', 'btn-guest-create',
      'guest-rename-to', 'btn-guest-rename', 'guest-edit-text', 'btn-guest-save',
    ]) {
      const el = $(id);
      if (el) el.disabled = !connected;
    }
  }

  function setRunError(msg) {
    const el = $('run-error');
    if (el) el.textContent = msg || '';
  }

  function setGuestError(msg) {
    const el = $('guest-error');
    if (el) el.textContent = msg || '';
  }

  function send(action, expectedVersion = null) {
    if (!isOpen()) return null;
    const aid = nextAid++;
    const buf = P.encodeEnvelope({ action_id: aid, expected_version: expectedVersion, action });
    try {
      ws.send(buf);
    } catch (err) {
      log(`Không gửi được action#${aid}: ${err}`);
      return null;
    }
    return aid;
  }

  // ---------------------------------------------------------------------------------------------
  // **KT-860** — truy vấn cây theo Role/hành động (không theo nhãn cửa sổ).
  // ---------------------------------------------------------------------------------------------
  function roleName(role) {
    if (typeof role === 'string') return role;
    if (role && typeof role === 'object' && role.Unknown !== undefined) return `Unknown(${role.Unknown})`;
    return String(role);
  }

  function valueText(v) {
    if (!v) return '';
    if (v.kind === 'Text') return v.value;
    if (v.kind === 'Int') return String(v.value);
    if (v.kind === 'Bool') return v.value ? 'true' : 'false';
    return '';
  }

  function hasAction(n, name) {
    return !!n && (n.actions || []).includes(name);
  }

  function rootNodes() {
    const roots = [];
    for (const n of nodes.values()) {
      if (n.parent === null || n.parent === undefined || !nodes.has(n.parent)) roots.push(n);
    }
    roots.sort((a, b) => {
      const ar = roleName(a.role) === 'Root' ? 0 : 1;
      const br = roleName(b.role) === 'Root' ? 0 : 1;
      if (ar !== br) return ar - br;
      return a.id - b.id;
    });
    return roots;
  }

  // Thứ tự DFS từ Root (ổn định); nút mồ côi vẫn được liệt kê ở cuối để không biến mất.
  function orderedNodes() {
    const out = [];
    const seen = new Set();
    const visit = (n) => {
      if (!n || seen.has(n.id)) return;
      seen.add(n.id);
      out.push(n);
      for (const cid of n.children || []) visit(nodes.get(cid));
    };
    for (const r of rootNodes()) visit(r);
    const rest = Array.from(nodes.values()).sort((a, b) => a.id - b.id);
    for (const n of rest) visit(n);
    return out;
  }

  function findPrimaryTerminal() {
    return orderedNodes().find((n) => roleName(n.role) === 'Terminal') || null;
  }

  // List của trình quản lý tệp guest: có action điều hướng/tạo (up/mkdir) thay vì chỉ `create`.
  function findFileManagerList() {
    const lists = orderedNodes().filter((n) => roleName(n.role) === 'List');
    return lists.find((n) => hasAction(n, 'up') && hasAction(n, 'mkdir'))
      || lists.find((n) => hasAction(n, 'up') || hasAction(n, 'mkdir'))
      || null;
  }

  // List tạo tệp của workspace: ưu tiên List chỉ có `create` (không kèm up/mkdir của guest).
  function findWorkspaceFilesList() {
    const creates = orderedNodes().filter(
      (n) => roleName(n.role) === 'List' && hasAction(n, 'create'),
    );
    return creates.find((n) => !hasAction(n, 'up') && !hasAction(n, 'mkdir')) || creates[0] || null;
  }

  // Preview là Label cùng cửa sổ với List tạo tệp workspace (cấu trúc, không theo nhãn cửa sổ).
  function findPreviewLabel() {
    const labels = orderedNodes().filter((n) => roleName(n.role) === 'Label');
    // Ưu tiên Label có đuôi đường dẫn trỏ tới một ListItem `save` (tệp đang mở).
    const open = labels.find((l) => findSaveItemByPath(previewPath(l)));
    if (open) return open;
    const list = findWorkspaceFilesList();
    if (list && list.parent !== null && list.parent !== undefined) {
      const win = nodes.get(list.parent);
      if (win) {
        for (const cid of win.children || []) {
          const c = nodes.get(cid);
          if (c && roleName(c.role) === 'Label') return c;
        }
      }
    }
    return labels[0] || null;
  }

  // Kích thước terminal: Label con có giá trị dạng `<cols>x<rows>` (không dò theo tên nhãn).
  function findTermSize(term) {
    if (!term) return null;
    for (const cid of term.children || []) {
      const c = nodes.get(cid);
      if (c && roleName(c.role) === 'Label' && /^\d+x\d+$/.test(valueText(c.value))) return c;
    }
    return null;
  }

  function findSaveItemByPath(path) {
    if (!path) return null;
    return orderedNodes().find(
      (n) => roleName(n.role) === 'ListItem' && hasAction(n, 'save') && valueText(n.value) === path,
    ) || null;
  }

  // Nhãn Preview mang đường dẫn tệp đang mở sau dấu `: ` (hoặc chính nhãn nếu là đường dẫn).
  function previewPath(preview) {
    const label = preview && preview.label ? String(preview.label) : '';
    const idx = label.lastIndexOf(': ');
    if (idx >= 0) return label.slice(idx + 2).trim();
    return label.startsWith('/') ? label.trim() : '';
  }

  // ---------------------------------------------------------------------------------------------
  // **KT-860** — dispatch generic: `Invoke`/`SetValue` với `expected_version` của nút.
  // ---------------------------------------------------------------------------------------------
  function invokeAction(action, expectedVersion, label) {
    const aid = send(action, expectedVersion);
    if (aid === null) log(`Chưa kết nối — không gửi được ${label}`);
    return aid;
  }

  function invokeNodeAction(node, name, arg, label, expectedVersion) {
    const ev = expectedVersion === undefined ? node.version : expectedVersion;
    return invokeAction(
      { kind: 'Invoke', node: node.id, name, arg: arg || { kind: 'None' } },
      ev,
      label || name,
    );
  }

  function setNodeValue(node, value) {
    return invokeAction(
      { kind: 'SetValue', node: node.id, value },
      node.version,
      `set_value #${node.id}`,
    );
  }

  function selectRenameTarget(node) {
    renameTarget = node;
    const info = $('guest-rename-info');
    if (info) {
      const p = valueText(node.value) || node.label || `#${node.id}`;
      info.textContent = `Đổi tên: ${p}`;
    }
    const inp = $('guest-rename-to');
    if (inp && typeof inp.focus === 'function') inp.focus();
  }

  // ---------------------------------------------------------------------------------------------
  // **KT-860** — renderer cây ngữ nghĩa: mỗi Role có hàm vẽ riêng; Role lạ vẫn vẽ kèm con/action.
  // ---------------------------------------------------------------------------------------------
  function make(tag, className) {
    const el = document.createElement(tag);
    if (className) el.className = className;
    return el;
  }

  function decorate(el, node, role) {
    el.setAttribute('data-node-id', String(node.id));
    el.setAttribute('data-role', role);
    if (node.label !== null && node.label !== undefined) el.setAttribute('data-label', String(node.label));
    return el;
  }

  function markSubtreeVisited(node, ctx) {
    for (const cid of node.children || []) {
      const c = nodes.get(cid);
      if (!c || ctx.visited.has(c.id)) continue;
      ctx.visited.add(c.id);
      markSubtreeVisited(c, ctx);
    }
  }

  function renderNode(node, ctx, parentRole) {
    if (!node || ctx.visited.has(node.id)) return null;
    ctx.visited.add(node.id);
    // Terminal chính được panel Terminal (dò theo Role) hiển thị; không vẽ trùng trong cây.
    if (ctx.primaryTerminal && node.id === ctx.primaryTerminal.id) {
      markSubtreeVisited(node, ctx);
      return null;
    }
    const role = roleName(node.role);
    const fn = ROLE_RENDERERS[role] || renderUnknownNode;
    return fn(node, ctx, parentRole);
  }

  function renderChildren(container, node, ctx) {
    const parentRole = roleName(node.role);
    for (const cid of node.children || []) {
      const child = nodes.get(cid);
      if (!child) continue;
      const el = renderNode(child, ctx, parentRole);
      if (el) container.append(el);
    }
  }

  // Nút cho các action không cần tham số cấu trúc; `rename` chọn đích cho toolbar đổi tên.
  function renderActionButtons(node) {
    const acts = (node.actions || []).filter((name) => !TOOLBAR_ACTIONS.has(name));
    if (acts.length === 0) return null;
    const row = make('div', 'row node-actions');
    const base = node.label ? String(node.label) : `#${node.id}`;
    for (const name of acts) {
      const label = ACTION_LABELS[name] || name;
      const b = make('button', 'node-action');
      b.type = 'button';
      b.textContent = label;
      b.setAttribute('aria-label', `${label} ${base}`);
      if (DANGER_ACTIONS.has(name)) b.className = 'danger';
      if (name === 'rename') {
        b.onclick = () => selectRenameTarget(node);
      } else {
        b.onclick = () => invokeNodeAction(node, name, { kind: 'None' }, label);
      }
      row.append(b);
    }
    return row;
  }

  function renderRootNode(node, ctx) {
    const el = make('div', 'node root');
    decorate(el, node, 'Root');
    const actions = renderActionButtons(node);
    if (actions) el.append(actions);
    renderChildren(el, node, ctx);
    return el;
  }

  function renderWindowNode(node, ctx) {
    const el = make('section', 'window');
    decorate(el, node, 'Window');
    const title = make('h2', 'window-title');
    title.textContent = node.label ? String(node.label) : `#${node.id}`;
    el.append(title);
    const body = make('div', 'window-body');
    const actions = renderActionButtons(node);
    if (actions) body.append(actions);
    renderChildren(body, node, ctx);
    // Cửa sổ chỉ có Terminal chính (đã hiển thị ở panel Terminal) thì không để khung rỗng.
    if (body.children.length === 0 && onlyPrimaryTerminal(node, ctx)) return null;
    el.append(body);
    return el;
  }

  // Cửa sổ chỉ chứa đúng Terminal chính (mọi con hiện có đều là Terminal đó).
  function onlyPrimaryTerminal(node, ctx) {
    const ids = node.children || [];
    if (ids.length === 0 || !ctx.primaryTerminal) return false;
    let saw = false;
    for (const cid of ids) {
      const c = nodes.get(cid);
      if (!c) continue;
      saw = true;
      if (c.id !== ctx.primaryTerminal.id) return false;
    }
    return saw;
  }

  function renderGroup(node, ctx) {
    const el = make('div', 'node group');
    decorate(el, node, 'Group');
    if (node.label) {
      const title = make('h3', 'node-title');
      title.textContent = String(node.label);
      el.append(title);
    }
    const actions = renderActionButtons(node);
    if (actions) el.append(actions);
    renderChildren(el, node, ctx);
    return el;
  }

  function renderList(node, ctx) {
    const el = make('div', 'node list');
    decorate(el, node, 'List');
    if (node.label !== null && node.label !== undefined && node.label !== '') {
      const title = make('div', 'node-title');
      title.textContent = String(node.label);
      el.append(title);
    }
    const ul = make('ul', 'files');
    const extras = [];
    for (const cid of node.children || []) {
      const child = nodes.get(cid);
      if (!child) continue;
      const childEl = renderNode(child, ctx, 'List');
      if (!childEl) continue;
      if (roleName(child.role) === 'ListItem') ul.append(childEl);
      else extras.push(childEl);
    }
    if (ul.children.length > 0) el.append(ul);
    for (const x of extras) el.append(x);
    const actions = renderActionButtons(node);
    if (actions) el.append(actions);
    return el;
  }

  function renderListItem(node, ctx, parentRole) {
    const el = make(parentRole === 'List' ? 'li' : 'div', 'node list-item');
    decorate(el, node, 'ListItem');
    const info = make('span', 'node-info');
    const name = node.label ? String(node.label) : `#${node.id}`;
    const val = node.value && node.value.kind === 'Text' ? ` (${node.value.value})` : '';
    info.textContent = `${name}${val}`;
    el.append(info);
    const actions = renderActionButtons(node);
    if (actions) el.append(actions);
    renderChildren(el, node, ctx);
    return el;
  }

  function renderTerminalNode(node, ctx) {
    const el = make('div', 'node terminal-node');
    decorate(el, node, 'Terminal');
    if (node.label) {
      const title = make('div', 'node-title');
      title.textContent = String(node.label);
      el.append(title);
    }
    const pre = make('pre', 'term');
    pre.textContent = valueText(node.value);
    el.append(pre);
    const actions = renderActionButtons(node);
    if (actions) el.append(actions);
    renderChildren(el, node, ctx);
    return el;
  }

  function renderButtonNode(node) {
    const el = make('span', 'node button-node');
    decorate(el, node, 'Button');
    const base = node.label ? String(node.label) : `#${node.id}`;
    const acts = (node.actions || []).slice();
    if (acts.length === 0) {
      const b = make('button', 'node-action');
      b.type = 'button';
      b.textContent = base;
      b.disabled = true;
      el.append(b);
      return el;
    }
    for (const act of acts) {
      const b = make('button', 'node-action');
      b.type = 'button';
      b.textContent = acts.length === 1 ? base : `${base} (${act})`;
      b.setAttribute('aria-label', `${base} (${act})`);
      if (DANGER_ACTIONS.has(act)) b.className = 'danger';
      b.onclick = () => invokeNodeAction(node, act, { kind: 'None' }, base);
      el.append(b);
    }
    return el;
  }

  // **KT-880b** — modifier bits (khớp `Modifiers` protocol: Shift 1, Ctrl 2, Alt 4, Meta 8).
  function fieldModifiers(e) {
    let m = 0;
    if (e.shiftKey) m |= 1;
    if (e.ctrlKey) m |= 2;
    if (e.altKey) m |= 4;
    if (e.metaKey) m |= 8;
    return m;
  }

  function fieldValueOf(nodeId) {
    if (fieldDraft.has(nodeId)) return fieldDraft.get(nodeId);
    const n = nodes.get(nodeId);
    return n ? valueText(n.value) : '';
  }

  // **KT-903** — con trỏ theo code point để không tách đôi surrogate; giá trị lưu là UTF-16.
  function clampFieldCaret(value, pos) {
    if (typeof pos !== 'number' || !Number.isFinite(pos)) return value.length;
    return Math.max(0, Math.min(value.length, Math.floor(pos)));
  }

  function fieldCaretAt(nodeId) {
    const value = fieldValueOf(nodeId);
    if (fieldFocus.node !== nodeId || fieldFocus.caret === null) return value.length;
    return clampFieldCaret(value, fieldFocus.caret);
  }

  function caretStepLeft(value, pos) {
    if (pos <= 0) return 0;
    const lo = value.charCodeAt(pos - 1);
    if (lo >= 0xdc00 && lo <= 0xdfff && pos >= 2) {
      const hi = value.charCodeAt(pos - 2);
      if (hi >= 0xd800 && hi <= 0xdbff) return pos - 2;
    }
    return pos - 1;
  }

  function caretStepRight(value, pos) {
    if (pos >= value.length) return value.length;
    const hi = value.charCodeAt(pos);
    if (hi >= 0xd800 && hi <= 0xdbff && pos + 1 < value.length) {
      const lo = value.charCodeAt(pos + 1);
      if (lo >= 0xdc00 && lo <= 0xdfff) return pos + 2;
    }
    return pos + 1;
  }

  function setInputSelection(input, start, end) {
    if (!input) return;
    if (typeof input.setSelectionRange === 'function') {
      try { input.setSelectionRange(start, end); return; } catch (err) { /* trình duyệt cũ/readOnly */ }
    }
    input.selectionStart = start;
    input.selectionEnd = end;
  }

  // **KT-904** — vùng chọn [start,end) của node; node không focus hoặc không chọn ⇒ con trỏ cuối.
  function fieldSelectionAt(nodeId) {
    const value = fieldValueOf(nodeId);
    if (fieldFocus.node !== nodeId) return { start: value.length, end: value.length };
    const end = clampFieldCaret(value, fieldFocus.caret);
    if (fieldFocus.anchor === null || fieldFocus.anchor === undefined) {
      return { start: end, end };
    }
    const anchor = clampFieldCaret(value, fieldFocus.anchor);
    return { start: Math.min(anchor, end), end: Math.max(anchor, end) };
  }

  function syncCaretFromInput(input, nodeId) {
    if (!input || fieldFocus.node !== nodeId) return;
    if (typeof input.selectionStart === 'number') {
      const value = fieldValueOf(nodeId);
      const start = clampFieldCaret(value, input.selectionStart);
      const end = typeof input.selectionEnd === 'number'
        ? clampFieldCaret(value, input.selectionEnd)
        : start;
      fieldFocus.caret = end;
      fieldFocus.anchor = start === end ? null : start;
    }
  }

  // **KT-905** — Tab/Shift+Tab chuyển focus giữa các ô TextField đang render trong cây; giữ
  // nguyên hành vi cũ (gửi RawKey) khi chỉ có một ô. Không chuyển focus cửa sổ/panel.
  function focusAdjacentTextField(nodeId, backwards) {
    const fields = orderedNodes().filter((n) => roleName(n.role) === 'TextField');
    if (fields.length < 2) return false;
    const idx = fields.findIndex((n) => n.id === nodeId);
    if (idx < 0) return false;
    const dir = backwards ? -1 : 1;
    for (let step = 1; step < fields.length; step++) {
      const cand = fields[(((idx + dir * step) % fields.length) + fields.length) % fields.length];
      const input = document.getElementById(`ui-field-${cand.id}`);
      if (input && typeof input.focus === 'function') {
        input.focus();
        return true;
      }
    }
    return false;
  }

  function syncFieldDisplay() {
    if (fieldFocus.node === null) return;
    const pre = document.getElementById(`ui-preedit-${fieldFocus.node}`);
    if (pre) pre.textContent = fieldFocus.preedit;
    const input = document.getElementById(`ui-field-${fieldFocus.node}`);
    if (input) {
      const value = fieldValueOf(fieldFocus.node);
      input.value = value;
      const sel = fieldSelectionAt(fieldFocus.node);
      fieldFocus.caret = sel.end;
      fieldFocus.anchor = sel.start === sel.end ? null : sel.start;
      setInputSelection(input, sel.start, sel.end);
    }
  }

  function restoreFieldFocus() {
    const id = fieldFocus.node;
    if (id === null) return;
    const input = document.getElementById(`ui-field-${id}`);
    if (!input) return;
    if (typeof input.focus === 'function') {
      fieldFocus.restoring = true;
      try { input.focus(); } finally { fieldFocus.restoring = false; }
    }
    syncFieldDisplay();
  }

  function sendFieldRawKey(node, key, modifiers, phase) {
    if (!fieldFocus.session) {
      if (fieldPendingKeys.length < 32) fieldPendingKeys.push({ node, key, modifiers, phase });
      return;
    }
    send({
      kind: 'Input',
      input: { kind: 'RawKey', node, session: fieldFocus.session, key, modifiers, phase },
    });
  }

  // Ghi text đã chốt (Commit/PassThrough) vào node: `expected_version: null` để chuỗi commit
  // liên tiếp không bị VersionMismatch khi Upsert chưa về; giá trị node vẫn do gateway quyết.
  function applyFieldText(node, text) {
    if (!text) return;
    const cur = fieldValueOf(node);
    const sel = fieldSelectionAt(node);
    const hasSel = sel.start < sel.end;
    let next = cur;
    let nextCaret = sel.end;
    if (text === '\u0008') {
      if (hasSel) {
        next = cur.slice(0, sel.start) + cur.slice(sel.end);
        nextCaret = sel.start;
      } else if (sel.start > 0) {
        const before = caretStepLeft(cur, sel.start);
        next = cur.slice(0, before) + cur.slice(sel.end);
        nextCaret = before;
      }
    } else {
      let clean = '';
      for (const ch of Array.from(text)) {
        const c = ch.codePointAt(0);
        if (c >= 0x20 && c !== 0x7f) clean += ch;
      }
      if (!clean) return;
      next = cur.slice(0, sel.start) + clean + cur.slice(sel.end);
      nextCaret = sel.start + clean.length;
    }
    if (next === cur) return;
    if (fieldFocus.node === node) {
      fieldFocus.caret = nextCaret;
      fieldFocus.anchor = null;
    }
    fieldDraft.set(node, next);
    syncFieldDisplay();
    const aid = invokeAction(
      { kind: 'SetValue', node, value: { kind: 'Text', value: next } },
      null,
      `set_value #${node}`,
    );
    if (aid !== null) fieldSetAid.set(node, aid);
  }

  function handleInputEvent(inp) {
    if (!inp) return;
    if (inp.kind === 'Focus') {
      if (fieldFocus.node === inp.node) {
        fieldFocus.session = inp.session;
        const pending = fieldPendingKeys;
        fieldPendingKeys = [];
        for (const k of pending) {
          send({
            kind: 'Input',
            input: {
              kind: 'RawKey', node: k.node, session: inp.session, key: k.key,
              modifiers: k.modifiers, phase: k.phase,
            },
          });
        }
      }
    } else if (inp.kind === 'Blur') {
      if (fieldFocus.node === inp.node) {
        fieldFocus.session = 0;
        fieldFocus.preedit = '';
        syncFieldDisplay();
      }
    } else if (inp.kind === 'Preedit') {
      if (fieldFocus.node === inp.node) {
        fieldFocus.preedit = inp.text || '';
        syncFieldDisplay();
      }
    } else if (inp.kind === 'PreeditClear') {
      if (fieldFocus.node === inp.node) {
        fieldFocus.preedit = '';
        syncFieldDisplay();
      }
    } else if (inp.kind === 'Commit') {
      if (fieldFocus.node === inp.node) fieldFocus.preedit = '';
      applyFieldText(inp.node, inp.text);
    } else if (inp.kind === 'Replace') {
      if (fieldFocus.node === inp.node) fieldFocus.preedit = '';
      const cur = fieldValueOf(inp.node);
      const chars = Array.from(cur);
      if (inp.start <= inp.end && inp.end <= chars.length) {
        const prefix = chars.slice(0, inp.start).join('');
        const middle = inp.text || '';
        const next = prefix + middle + chars.slice(inp.end).join('');
        if (next !== cur) {
          if (fieldFocus.node === inp.node) {
            fieldFocus.caret = (prefix + middle).length;
            fieldFocus.anchor = null;
          }
          fieldDraft.set(inp.node, next);
          syncFieldDisplay();
          const aid = invokeAction(
            { kind: 'SetValue', node: inp.node, value: { kind: 'Text', value: next } },
            null,
            `set_value #${inp.node}`,
          );
          if (aid !== null) fieldSetAid.set(inp.node, aid);
        }
      }
    } else if (inp.kind === 'PassThrough') {
      if (inp.phase === 2) return;
      if (!inp.text) return;
      if (inp.key === 14) {
        applyFieldText(inp.node, '\u0008');
      } else if (inp.key === 28 || inp.key === 15 || inp.key === 1) {
        // Enter/Tab/Esc: không chèn ký tự điều khiển vào giá trị field.
      } else {
        applyFieldText(inp.node, inp.text);
      }
    }
  }

  function renderTextField(node, ctx) {
    const el = make('div', 'node text-field');
    decorate(el, node, 'TextField');
    const key = make('label', 'node-key');
    const fieldId = `ui-field-${node.id}`;
    key.setAttribute('for', fieldId);
    key.textContent = node.label ? String(node.label) : `#${node.id}`;
    const input = make('input');
    input.type = 'text';
    input.id = fieldId;
    input.value = fieldDraft.has(node.id) ? fieldDraft.get(node.id) : valueText(node.value);
    input.setAttribute('aria-label', node.label ? String(node.label) : `Trường #${node.id}`);
    // **`KT-880b`** — ô trong cây semantic: KHÔNG cho trình duyệt compose/chèn ký tự.
    // `readOnly` chặn IME của trình duyệt; `inputmode=none` tránh bàn phím ảo; keydown gửi
    // raw key tới guest + `preventDefault`; composition* chặn phòng thủ (không double-compose).
    input.readOnly = true;
    input.setAttribute('readonly', '');
    input.setAttribute('inputmode', 'none');
    input.setAttribute('autocomplete', 'off');
    input.setAttribute('spellcheck', 'false');
    input.setAttribute('data-ime', 'guest');
    input.oncompositionstart = (e) => { if (e && e.preventDefault) e.preventDefault(); };
    input.oncompositionupdate = (e) => { if (e && e.preventDefault) e.preventDefault(); };
    input.oncompositionend = (e) => { if (e && e.preventDefault) e.preventDefault(); };
    input.onbeforeinput = (e) => { if (e && e.preventDefault) e.preventDefault(); };
    input.oninput = () => { input.value = fieldValueOf(node.id); };
    // Tương thích harness KT-883 (lập trình): người dùng gõ vào ô readOnly không sinh change.
    input.onchange = () => { setNodeValue(node, { kind: 'Text', value: input.value }); };
    // **KT-903** — click chuột vào ô readOnly đặt con trỏ theo `selectionStart` của browser.
    input.onclick = () => syncCaretFromInput(input, node.id);
    input.onfocus = () => {
      if (fieldFocus.restoring && fieldFocus.node === node.id) return;
      fieldFocus = {
        node: node.id, session: 0, mode: fieldFocus.mode, preedit: '',
        restoring: false, rendering: fieldFocus.rendering,
        caret: fieldValueOf(node.id).length, anchor: null,
      };
      fieldPendingKeys = [];
      send({ kind: 'Focus', node: node.id }, null);
    };
    input.onblur = () => {
      // Re-render (Upsert) thay phần tử đang focus: không gửi Blur giả (giữ session/preedit).
      if (fieldFocus.rendering) return;
      if (fieldFocus.node === node.id) {
        send({ kind: 'Input', input: { kind: 'Blur' } });
        fieldFocus = {
          node: null, session: 0, mode: fieldFocus.mode, preedit: '',
          restoring: false, rendering: false, caret: null, anchor: null,
        };
        fieldPendingKeys = [];
        syncFieldDisplay();
      }
    };
    input.onkeydown = (e) => {
      const ev = e || {};
      if (ev.altKey && ev.code === 'KeyI') {
        if (ev.preventDefault) ev.preventDefault();
        if (ev.repeat) return;
        // **KT-880b** — Alt+I: Off → Telex → VNI → Off (cùng vòng với native); guest compose.
        fieldFocus.mode = (fieldFocus.mode + 1) % 3;
        send({ kind: 'Input', input: { kind: 'ToggleIme', mode: fieldFocus.mode } });
        return;
      }
      // **KT-905** — Tab/Shift+Tab chuyển ô TextField; chỉ khi có ô đích mới chặn browser và
      // không gửi RawKey. Một ô duy nhất giữ đường RawKey/PassThrough như trước.
      if (ev.code === 'Tab' && !ev.altKey && !ev.ctrlKey && !ev.metaKey
        && focusAdjacentTextField(node.id, ev.shiftKey)) {
        if (ev.preventDefault) ev.preventDefault();
        return;
      }
      const key = KEY_CODES[ev.code];
      if (key === undefined) return;
      // Mọi phím trong ô cây do guest xử lý — không để browser tự chèn/soạn.
      if (ev.preventDefault) ev.preventDefault();
      // **KT-903/KT-904** — điều hướng con trỏ/vùng chọn cục bộ (browser không tự làm vì đã
      // preventDefault): Left/Right/Home/End đổi `caret`; Shift giữ `anchor`; không Shift thì
      // thu gọn vùng chọn. Vẫn gửi RawKey để guest chốt preedit như cũ.
      if (fieldFocus.node === node.id) {
        const cur = fieldValueOf(node.id);
        const sel = fieldSelectionAt(node.id);
        const hadSel = sel.start < sel.end;
        const isNav = ev.code === 'ArrowLeft' || ev.code === 'ArrowRight'
          || ev.code === 'Home' || ev.code === 'End';
        if (isNav) {
          let pos = fieldCaretAt(node.id);
          let anchor = ev.shiftKey
            ? (fieldFocus.anchor === null ? pos : fieldFocus.anchor)
            : null;
          if (!ev.shiftKey && hadSel) {
            // Không Shift + đang chọn: thu gọn về biên theo chiều phím (như browser).
            pos = (ev.code === 'ArrowLeft' || ev.code === 'Home') ? sel.start : sel.end;
          } else if (ev.code === 'ArrowLeft') {
            pos = caretStepLeft(cur, pos);
          } else if (ev.code === 'ArrowRight') {
            pos = caretStepRight(cur, pos);
          } else if (ev.code === 'Home') {
            pos = 0;
          } else {
            pos = cur.length;
          }
          fieldFocus.caret = pos;
          fieldFocus.anchor = anchor;
          if (anchor !== null && anchor === pos) fieldFocus.anchor = null;
          const nextSel = fieldSelectionAt(node.id);
          setInputSelection(input, nextSel.start, nextSel.end);
        }
      }
      sendFieldRawKey(node.id, key, fieldModifiers(ev), ev.repeat ? 1 : 0);
    };
    input.onkeyup = (e) => {
      const ev = e || {};
      const key = KEY_CODES[ev.code];
      if (key === undefined) return;
      if (ev.preventDefault) ev.preventDefault();
      sendFieldRawKey(node.id, key, fieldModifiers(ev), 2);
    };
    el.append(key, input);
    // Preedit guest hiển thị cạnh ô (rỗng khi không compose; không vào cây/seq).
    const pre = make('span', 'node-preedit');
    pre.id = `ui-preedit-${node.id}`;
    pre.textContent = fieldFocus.node === node.id ? fieldFocus.preedit : '';
    el.append(pre);
    const actions = renderActionButtons(node);
    if (actions) el.append(actions);
    renderChildren(el, node, ctx);
    return el;
  }

  function renderLabel(node) {
    const el = make('div', 'node label-node');
    decorate(el, node, 'Label');
    if (node.label) {
      const key = make('span', 'node-key');
      key.textContent = String(node.label);
      el.append(key);
    }
    const val = make('span', 'node-value');
    val.textContent = valueText(node.value);
    el.append(val);
    const actions = renderActionButtons(node);
    if (actions) el.append(actions);
    return el;
  }

  function renderUnknownNode(node, ctx) {
    const el = make('div', 'node unknown-role');
    const role = roleName(node.role);
    decorate(el, node, role);
    const badge = make('span', 'badge warn');
    badge.textContent = role;
    el.append(badge);
    if (node.label) {
      const key = make('span', 'node-key');
      key.textContent = String(node.label);
      el.append(key);
    }
    const val = make('span', 'node-value');
    val.textContent = valueText(node.value);
    el.append(val);
    const actions = renderActionButtons(node);
    if (actions) el.append(actions);
    renderChildren(el, node, ctx);
    return el;
  }

  const ROLE_RENDERERS = {
    Root: renderRootNode,
    Window: renderWindowNode,
    Terminal: renderTerminalNode,
    List: renderList,
    ListItem: renderListItem,
    Button: renderButtonNode,
    TextField: renderTextField,
    Label: renderLabel,
    Group: renderGroup,
  };

  function renderSemanticTree(primaryTerminal) {
    const host = $('windows');
    if (!host) return;
    host.innerHTML = '';
    const ctx = { primaryTerminal: primaryTerminal || null, visited: new Set() };
    for (const root of rootNodes()) {
      const el = renderNode(root, ctx, null);
      if (el) host.append(el);
    }
    // Nút không nối tới Root (snapshot lạ) vẫn phải hiện thay vì biến mất.
    for (const n of orderedNodes()) {
      if (ctx.visited.has(n.id)) continue;
      const el = renderNode(n, ctx, null);
      if (el) host.append(el);
    }
  }

  // ---------------------------------------------------------------------------------------------
  // **KT-841b** — (cols, rows) theo khung Terminal; không đo được layout ⇒ 120×40 (thu nhỏ
  // ⇒ 80×24). Clamp theo biên `term.vidl`: 1..256 × 1..128 (dùng 20×5 làm sàn hiển thị).
  // ---------------------------------------------------------------------------------------------
  function termResizeTarget(maximized) {
    if (!maximized) return { cols: 80, rows: 24 };
    const pre = $('term-out');
    let cols = 120;
    let rows = 40;
    if (pre && pre.clientWidth > 0) cols = Math.floor(pre.clientWidth / 8);
    if (pre && pre.clientHeight > 0) rows = Math.floor(pre.clientHeight / 16);
    cols = Math.max(20, Math.min(256, cols));
    rows = Math.max(5, Math.min(128, rows));
    return { cols, rows };
  }

  function render() {
    $('seq').textContent = `seq=${seq}`;
    const leaseEl = $('lease');
    if (lease) {
      const mine = lease.client === myClient ? ' (bạn)' : '';
      leaseEl.textContent = `Lease: ${actorStr(lease.actor)} #${lease.client}${mine}`;
      leaseEl.className = 'badge ' + (mine ? 'ok' : 'warn');
    } else {
      leaseEl.textContent = 'Lease: trống';
      leaseEl.className = 'badge';
    }

    const termNode = findPrimaryTerminal();
    const sizeNode = findTermSize(termNode);
    const sizeTextNode = sizeNode ? valueText(sizeNode.value) : '80x24';
    const sizeEl = $('term-size');
    if (sizeEl) sizeEl.textContent = `Kích thước: ${sizeTextNode.replace('x', '×')}`;
    const termEl = $('term-out');
    if (termEl) termEl.className = 'term' + (termMax ? ' term-max' : '');
    if (termNode && termNode.value && termNode.value.kind === 'Text') {
      const pre = $('term-out');
      if (pre) {
        // Chỉ tự cuộn đáy khi người dùng đang ở sát đáy sẵn — tôn trọng việc cuộn lên đọc scrollback.
        const atBottom = pre.scrollHeight - pre.scrollTop - pre.clientHeight < 40;
        pre.textContent = termNode.value.value;
        if (atBottom) pre.scrollTop = pre.scrollHeight;
      }
    }

    // Preview/editor: nội dung Label Preview cùng cửa sổ với danh sách tệp workspace.
    const previewNode = findPreviewLabel();
    if (previewNode && previewNode.value && previewNode.value.kind === 'Text') {
      const edit = $('guest-edit-text');
      if (edit) {
        const key = `${previewNode.id}:${previewNode.version}:${previewNode.label || ''}`;
        if (key !== lastPreviewKey) {
          lastPreviewKey = key;
          edit.value = previewNode.value.value;
        }
      }
    }

    // Vẽ **mọi** nút theo Role (mọi cửa sổ, kể cả dữ liệu guest và ứng dụng mới). **KT-880b** —
    // đánh dấu đang dựng lại cây để Blur do thay phần tử không gửi nhầm InputAction::Blur.
    fieldFocus.rendering = true;
    renderSemanticTree(termNode);
    // **KT-880b** — Upsert/Remove dựng lại cây ⇒ trả focus + preedit cho ô TextField đang focus.
    restoreFieldFocus();
    fieldFocus.rendering = false;

    const treeEl = $('tree');
    if (treeEl) {
      const rows = [];
      for (const n of nodes.values()) {
        const val = JSON.stringify(n.value);
        const label = n.label ? JSON.stringify(n.label) : '';
        rows.push({ id: n.id, line: `#${n.id}\t${roleName(n.role)}\t${label}\t${val}`.trim() });
      }
      rows.sort((a, b) => a.id - b.id);
      treeEl.textContent = rows.map((r) => r.line).join('\n');
    }

    // Thanh công cụ tệp guest: cwd + nút Lên (..) theo List có action up/mkdir.
    const guestList = findFileManagerList();
    const guestCwd = guestList && guestList.label ? guestList.label : '/';
    const cwdEl = $('guest-cwd');
    if (cwdEl) cwdEl.textContent = guestCwd;
    const upBtn = $('btn-guest-up');
    if (upBtn) upBtn.disabled = !isOpen() || !guestList || !hasAction(guestList, 'up') || guestCwd === '/';
  }

  // Hàng đợi phiếu xác nhận: nhiều `ConfirmRequest` tới liền nhau không được ghi đè nhau.
  function showNextConfirm() {
    const box = $('confirm-box');
    if (!box) return;
    if (!confirmCurrent && confirmQueue.length > 0) confirmCurrent = confirmQueue.shift();
    if (!confirmCurrent) {
      box.style.display = 'none';
      box.innerHTML = '';
      return;
    }
    const ev = confirmCurrent;
    box.style.display = 'block';
    box.innerHTML = '';
    const txt = document.createElement('span');
    const rest = confirmQueue.length;
    txt.textContent =
      `Yêu cầu xác nhận #${ev.ticket} từ ${actorStr(ev.actor)}: ${ev.summary}` +
      (rest > 0 ? ` (còn ${rest} phiếu)` : '') + ' ';
    const ok = document.createElement('button');
    ok.textContent = 'Duyệt';
    ok.setAttribute('aria-label', `Duyệt yêu cầu #${ev.ticket}`);
    ok.onclick = () => decideConfirm(true);
    const no = document.createElement('button');
    no.textContent = 'Từ chối';
    no.className = 'danger';
    no.setAttribute('aria-label', `Từ chối yêu cầu #${ev.ticket}`);
    no.onclick = () => decideConfirm(false);
    box.append(txt, ok, no);
  }

  function decideConfirm(approve) {
    if (!confirmCurrent) return;
    const ev = confirmCurrent;
    const aid = send({ kind: 'Session', op: { kind: 'Confirm', ticket: ev.ticket, approve } });
    if (aid === null) {
      log(`Chưa kết nối — chưa gửi duyệt phiếu #${ev.ticket}`);
      return;
    }
    confirmCurrent = null;
    showNextConfirm();
  }

  function reasonText(reason) {
    if (!reason) return 'không rõ';
    if (reason.kind === 'VersionMismatch') return `VersionMismatch (hiện tại ${reason.current})`;
    if (reason.kind === 'NeedsConfirmation') return `NeedsConfirmation (ticket #${reason.ticket})`;
    if (reason.kind === 'App') return `App: ${reason.message}`;
    return reason.kind || JSON.stringify(reason);
  }

  function onAckAction(aid) {
    let acked = false;
    for (let i = pendingRuns.length - 1; i >= 0; i--) {
      const batch = pendingRuns[i];
      if (!batch.ids.has(aid)) continue;
      batch.ids.delete(aid);
      acked = true;
      if (batch.ids.size === 0) {
        pendingRuns.splice(i, 1);
        if (!batch.rejected) {
          const inp = $('term-in');
          if (inp && inp.value === batch.value) inp.value = '';
        }
      }
    }
    if (acked) setRunError('');
  }

  function onRejectedAction(aid) {
    for (let i = pendingRuns.length - 1; i >= 0; i--) {
      const batch = pendingRuns[i];
      if (!batch.ids.has(aid)) continue;
      batch.rejected = true;
      batch.ids.delete(aid);
      if (batch.ids.size === 0) pendingRuns.splice(i, 1);
    }
  }

  function scheduleReconnect() {
    if (unloading || reconnectTimer !== null) return;
    const delay = reconnectDelay;
    reconnectDelay = Math.min(reconnectDelay * 2, 5000);
    setStatus(`Mất kết nối — thử lại sau ${(delay / 1000).toFixed(1)}s`, 'warn');
    log(`Mất kết nối — hẹn nối lại sau ${delay} ms`);
    reconnectTimer = setTimeout(() => {
      reconnectTimer = null;
      if (unloading) return;
      connect(activeToken, seq || null);
    }, delay);
  }

  function connect(rawToken, resumeSeq = null) {
    if (reconnectTimer !== null) {
      clearTimeout(reconnectTimer);
      reconnectTimer = null;
    }
    const tok = String(rawToken || '').trim();
    if (!tok) {
      setStatus('Chưa kết nối — nhập token', '');
      setConnectedUi(false);
      return;
    }
    activeToken = tok;
    const old = ws;
    ws = null;
    pendingRuns = [];
    if (old) {
      try { old.close(); } catch (_) { /* socket cũ đã đóng */ }
    }
    const ep = endpoint();
    const proto = location.protocol === 'https:' ? 'wss:' : 'ws:';
    const url = ep ? ep.wsUrl : `${proto}//${location.host}/ws`;
    // Token chỉ đi trong subprotocol handshake (không URL/query); server echo `vifast-ui`.
    const sock = new WebSocket(url, ['vifast-ui', 'vifast-token.' + tok]);
    ws = sock;
    sock.binaryType = 'arraybuffer';
    setConnectedUi(false);
    setStatus('Đang kết nối…', '');
    sock.onopen = () => {
      if (ws !== sock) return;
      reconnectDelay = 500;
      setStatus('Đã kết nối', 'ok');
      setConnectedUi(true);
      const last = resumeSeq !== null && resumeSeq !== undefined ? resumeSeq : (seq || null);
      send({ kind: 'Session', op: { kind: 'Attach', last_seq: last } });
    };
    sock.onerror = () => {
      if (ws !== sock) return;
      log('Lỗi WebSocket');
    };
    sock.onclose = () => {
      // socket cũ đóng muộn không được ghi đè trạng thái socket mới; đóng chủ động (đổi vai/unload,
      // lúc đó `ws` đã khác `sock`) không hẹn nối lại.
      if (ws !== sock) return;
      ws = null;
      pendingRuns = [];
      setConnectedUi(false);
      if (unloading) return;
      scheduleReconnect();
    };
    sock.onmessage = (m) => {
      if (ws !== sock) return;
      let ev;
      try {
        ev = P.decodeEvent(new Uint8Array(m.data));
      } catch (err) {
        log(`Khung hỏng, bỏ qua: ${err}`);
        return;
      }
      if (ev.kind === 'Hello') {
        myClient = ev.client;
        log(`Hello client=#${ev.client} actor=${actorStr(ev.actor)}`);
        // **KT-865b** — actor từ token (không bao giờ Local qua WS); Web không tự xin lease.
      } else if (ev.kind === 'Snapshot') {
        seq = ev.seq;
        nodes = new Map(ev.nodes.map((n) => [n.id, n]));
        renameTarget = null;
        pendingText.clear();
        fieldSetAid.clear();
        log(`Snapshot (${ev.nodes.length} nút)`);
      } else if (ev.kind === 'Upsert') {
        if (seq && ev.seq !== seq + 1) {
          log(`Hở seq (${seq}→${ev.seq}), xin đồng bộ lại`);
          send({ kind: 'Session', op: { kind: 'Attach', last_seq: seq } });
          return;
        }
        seq = ev.seq;
        nodes.set(ev.node.id, ev.node);
        // **KT-880b** — Upsert xác nhận giá trị node: bỏ bản nháp lạc quan của TextField.
        if (fieldDraft.has(ev.node.id)) fieldDraft.delete(ev.node.id);
        fieldSetAid.delete(ev.node.id);
      } else if (ev.kind === 'Remove') {
        if (seq && ev.seq !== seq + 1) {
          log(`Hở seq (${seq}→${ev.seq}), xin đồng bộ lại`);
          send({ kind: 'Session', op: { kind: 'Attach', last_seq: seq } });
          return;
        }
        seq = ev.seq;
        nodes.delete(ev.id);
        pendingText.delete(ev.id);
        fieldSetAid.delete(ev.id);
      } else if (ev.kind === 'Lease') {
        if (ev.seq > seq) seq = ev.seq;
        lease = ev.holder;
        log(`Lease → ${lease ? actorStr(lease.actor) : 'trống'}`);
      } else if (ev.kind === 'Rejected') {
        const why = reasonText(ev.reason);
        log(`Từ chối action#${ev.action_id}: ${why}`);
        onRejectedAction(ev.action_id);
        // **KT-880b/KT-901** — chỉ SetValue của TextField bị từ chối (đúng action_id) mới bỏ
        // bản nháp và hiển thị lại giá trị node; Rejected của action khác giữ nguyên draft.
        let rejectedFieldNode = null;
        for (const [nodeId, pendingAid] of fieldSetAid) {
          if (pendingAid === ev.action_id) {
            rejectedFieldNode = nodeId;
            break;
          }
        }
        if (rejectedFieldNode !== null) {
          fieldSetAid.delete(rejectedFieldNode);
          fieldDraft.delete(rejectedFieldNode);
          if (fieldFocus.node === rejectedFieldNode) syncFieldDisplay();
        }
        setRunError(`Bị từ chối: ${why} — giữ nguyên lệnh để thử lại`);
        // **KT-822** — lỗi File Manager guest (vd. `write` vượt `MAX_LINE` 64 byte) hiện rõ.
        setGuestError(`Bị từ chối: ${why}`);
      } else if (ev.kind === 'ConfirmRequest') {
        log(`Cần duyệt #${ev.ticket}: ${ev.summary}`);
        confirmQueue.push(ev);
        showNextConfirm();
      } else if (ev.kind === 'Ack') {
        // Ack không đổi cây; render toàn bộ mỗi Ack (heartbeat 5 s) phá focus nút đang bấm.
        onAckAction(ev.action_id);
        setGuestError('');
        return;
      } else if (ev.kind === 'Input') {
        // **KT-880b** — preedit/commit/replace của IME guest: cập nhật DOM tại chỗ, không dựng
        // lại cây (không cướp focus). Commit/PassThrough ghi node qua SetValue (Upsert mới render).
        handleInputEvent(ev.input);
        return;
      }
      render();
    };
  }

  // **KT-865b** — nạp token vào ô nhập rồi Kết nối; token chỉ ở bộ nhớ tab (không lưu URL/storage).
  const btnConnect = $('btn-connect');
  if (btnConnect) {
    btnConnect.onclick = () => {
      seq = 0;
      nodes = new Map();
      lease = null;
      confirmQueue = [];
      confirmCurrent = null;
      pendingText.clear();
      showNextConfirm();
      connect($('token').value, null);
    };
  }
  const tokenInput = $('token');
  if (tokenInput && typeof tokenInput.addEventListener === 'function') {
    tokenInput.addEventListener('keydown', (e) => {
      if (e.key === 'Enter' && btnConnect) {
        e.preventDefault();
        btnConnect.onclick();
      }
    });
  }
  $('btn-lease').onclick = () => invokeAction({ kind: 'Session', op: { kind: 'RequestWrite' } }, null, 'xin quyền ghi');
  // **KT-841b** — Maximize/thu nhỏ panel Terminal: gửi `Action::Resize { cols, rows }` (chỉ
  // client đang giữ writer lease được gateway nhận; không lease ⇒ Rejected NoWriteLease).
  if ($('btn-term-max')) {
    $('btn-term-max').onclick = () => {
      termMax = !termMax;
      const target = termResizeTarget(termMax);
      invokeAction(
        { kind: 'Resize', cols: target.cols, rows: target.rows },
        null,
        termMax ? 'maximize terminal' : 'thu nhỏ terminal',
      );
      render();
    };
  }
  $('btn-release').onclick = () => invokeAction({ kind: 'Session', op: { kind: 'ReleaseWrite' } }, null, 'nhả quyền');

  $('term-form').onsubmit = (e) => {
    e.preventDefault();
    const inp = $('term-in');
    const raw = inp.value;
    const cmds = raw.split(/\r?\n/).map((s) => s.trim()).filter(Boolean);
    if (cmds.length === 0) return;
    if (!isOpen()) {
      log('Chưa kết nối — chưa gửi lệnh, giữ nguyên nội dung');
      return;
    }
    const term = findPrimaryTerminal();
    if (!term) {
      log('Chưa có nút Terminal để chạy lệnh');
      return;
    }
    const ids = new Set();
    for (const cmd of cmds) {
      // `expected_version: null` như CLI: terminal tăng `version` liên tục nên gửi version cũ
      // sẽ bị Rejected{VersionMismatch} và mất lệnh. Mỗi dòng là một `run` riêng.
      const aid = invokeNodeAction(term, 'run', { kind: 'Text', value: cmd }, 'chạy lệnh', null);
      if (aid === null) break;
      ids.add(aid);
    }
    if (ids.size > 0) {
      pendingRuns.push({ ids, value: raw, rejected: false });
      const entry = raw.trim();
      if (entry && cmdHistory[cmdHistory.length - 1] !== entry) cmdHistory.push(entry);
      histPos = cmdHistory.length;
    }
  };

  $('term-in').addEventListener('keydown', (e) => {
    if (e.key !== 'ArrowUp' && e.key !== 'ArrowDown') return;
    if (cmdHistory.length === 0) return;
    if (e.key === 'ArrowUp') {
      if (histPos === 0) return;
      histPos--;
    } else {
      if (histPos >= cmdHistory.length) return;
      histPos++;
    }
    e.preventDefault();
    $('term-in').value = histPos === cmdHistory.length ? '' : cmdHistory[histPos];
  });

  $('file-form').onsubmit = (e) => {
    e.preventDefault();
    const inp = $('file-new');
    const name = inp.value.trim();
    if (!name) return;
    if (!isOpen()) {
      log('Chưa kết nối — chưa tạo tệp, giữ nguyên tên');
      return;
    }
    const list = findWorkspaceFilesList();
    if (!list) {
      log('Chưa có danh sách tệp của workspace');
      return;
    }
    if (!hasAction(list, 'create')) {
      log('Danh sách không hỗ trợ tạo tệp');
      return;
    }
    const aid = invokeNodeAction(list, 'create', { kind: 'Text', value: name }, `tạo ${name}`);
    if (aid !== null) inp.value = '';
  };

  // **KT-823** — ô nhập tuỳ chọn `spawn <path> [args]`: gửi qua nút Terminal (`run`) như người
  // dùng gõ lệnh; thiếu tiền tố `spawn ` thì tự thêm. Không cắt/xoá gì nếu chưa gửi được.
  $('app-form').onsubmit = (e) => {
    e.preventDefault();
    const inp = $('app-spawn');
    const raw = inp.value.trim();
    if (!raw) return;
    if (!isOpen()) {
      log('Chưa kết nối — chưa gửi lệnh spawn, giữ nguyên nội dung');
      return;
    }
    const term = findPrimaryTerminal();
    if (!term) {
      log('Chưa có nút Terminal để chạy spawn');
      return;
    }
    const cmd = raw.startsWith('spawn ') ? raw : `spawn ${raw}`;
    const aid = invokeNodeAction(term, 'run', { kind: 'Text', value: cmd }, 'spawn', null);
    if (aid === null) {
      log('Chưa gửi được lệnh spawn');
      return;
    }
    inp.value = '';
  };

  // ---------------------------------------------------------------------------------------------
  // **`KT-822`** — File Manager guest: up/mkdir/create/rename/save đi qua node ngữ nghĩa của
  // List/ListItem (dò theo action, không theo nhãn cửa sổ); policy/lease do gateway kiểm.
  // ---------------------------------------------------------------------------------------------
  $('btn-guest-up').onclick = () => {
    const list = findFileManagerList();
    if (!list) {
      setGuestError('Chưa có danh sách tệp guest');
      return;
    }
    if (!hasAction(list, 'up')) {
      setGuestError('Danh sách không hỗ trợ lên thư mục cha');
      return;
    }
    invokeNodeAction(list, 'up', { kind: 'None' }, 'lên thư mục cha');
  };

  $('guest-mkdir-form').onsubmit = (e) => {
    e.preventDefault();
    const inp = $('guest-mkdir-name');
    const name = (inp.value || '').trim();
    const list = findFileManagerList();
    if (!list) {
      setGuestError('Chưa có danh sách tệp guest');
      return;
    }
    if (!name) {
      setGuestError('Tên thư mục rỗng');
      return;
    }
    if (!isOpen()) {
      setGuestError('Chưa kết nối — chưa tạo thư mục');
      return;
    }
    if (!hasAction(list, 'mkdir')) {
      setGuestError('Danh sách không hỗ trợ tạo thư mục');
      return;
    }
    const aid = invokeNodeAction(list, 'mkdir', { kind: 'Text', value: name }, 'tạo thư mục');
    if (aid !== null) inp.value = '';
  };

  $('guest-create-form').onsubmit = (e) => {
    e.preventDefault();
    const nameInp = $('guest-create-name');
    const textInp = $('guest-create-text');
    const name = (nameInp.value || '').trim();
    const text = textInp.value || '';
    const list = findFileManagerList();
    if (!list) {
      setGuestError('Chưa có danh sách tệp guest');
      return;
    }
    if (!name) {
      setGuestError('Tên tệp rỗng');
      return;
    }
    if (!text) {
      setGuestError('Nội dung tệp rỗng: shell `write` từ chối nội dung rỗng');
      return;
    }
    if (!isOpen()) {
      setGuestError('Chưa kết nối — chưa tạo tệp');
      return;
    }
    if (!hasAction(list, 'create')) {
      setGuestError('Danh sách không hỗ trợ tạo tệp');
      return;
    }
    // Server nhận `arg = "tên\nnội dung"` rồi kiểm `MAX_LINE` 64 byte / xuống dòng fail-closed.
    const aid = invokeNodeAction(
      list,
      'create',
      { kind: 'Text', value: `${name}\n${text}` },
      'tạo tệp',
    );
    if (aid !== null) {
      nameInp.value = '';
      textInp.value = '';
    }
  };

  $('guest-rename-form').onsubmit = (e) => {
    e.preventDefault();
    const inp = $('guest-rename-to');
    const name = (inp.value || '').trim();
    if (!renameTarget) {
      setGuestError('Chưa chọn tệp để đổi tên (bấm Đổi tên trên tệp)');
      return;
    }
    if (!name) {
      setGuestError('Tên mới rỗng');
      return;
    }
    if (!isOpen()) {
      setGuestError('Chưa kết nối — chưa đổi tên');
      return;
    }
    const aid = invokeNodeAction(renameTarget, 'rename', { kind: 'Text', value: name }, 'đổi tên');
    if (aid !== null) inp.value = '';
  };

  $('guest-save-form').onsubmit = (e) => {
    e.preventDefault();
    const content = $('guest-edit-text').value || '';
    const preview = findPreviewLabel();
    if (!preview) {
      setGuestError('Chưa mở tệp nào để lưu (bấm Mở trên tệp)');
      return;
    }
    if (!isOpen()) {
      setGuestError('Chưa kết nối — chưa lưu tệp');
      return;
    }
    const path = previewPath(preview);
    const target = findSaveItemByPath(path);
    if (!target) {
      setGuestError('Tệp đang mở không có trong thư mục hiện tại của guest');
      return;
    }
    invokeNodeAction(target, 'save', { kind: 'Text', value: content }, 'lưu tệp');
  };

  setInterval(() => {
    if (isOpen()) {
      send({ kind: 'Session', op: { kind: 'Heartbeat' } });
    }
  }, 5000);

  // Kiểm toán: cùng dữ liệu `GET /audit` mà agent đọc — người vận hành nhìn thấy ngay trên web.
  if ($('audit') && !endpoint()) {
    // Poll **delta**: lần đầu lấy toàn bộ `/audit` để lập mốc; các nhịp sau chỉ xin
    // `/audit?since=N` (N = số bản ghi đã nhận) thay vì tải lại cả nhật ký mỗi 2 s.
    let auditLines = [];
    let auditSeen = 0;
    let auditFirst = true;
    setInterval(async () => {
      try {
        const res = await fetch(auditFirst ? '/audit' : `/audit?since=${auditSeen}`);
        if (!res.ok) return;
        const text = await res.text();
        const lines = text.trim().split('\n').filter(Boolean);
        if (auditFirst) {
          auditLines = lines;
          auditSeen = lines.length;
          auditFirst = false;
        } else {
          auditLines = auditLines.concat(lines);
          auditSeen += lines.length;
        }
        $('audit').textContent = auditLines.slice(-8).join('\n') || '(chưa có bản ghi)';
        $('audit').scrollTop = $('audit').scrollHeight;
      } catch (_) {
        /* server tạm mất — để nhịp sau thử lại */
      }
    }, 2000);
  }

  function handleUnload() {
    unloading = true;
    activeToken = '';
    const ti = $('token');
    if (ti) ti.value = '';
    if (reconnectTimer !== null) {
      clearTimeout(reconnectTimer);
      reconnectTimer = null;
    }
    const sock = ws;
    ws = null;
    if (sock) {
      try { sock.close(); } catch (_) { /* đã đóng */ }
    }
  }
  if (window && typeof window.addEventListener === 'function') {
    window.addEventListener('beforeunload', handleUnload);
  }

  // **KT-859/KT-865b** — guest-direct: endpoint WS do launcher cấu hình (không query, không role);
  // token nhập ở ô `#token` rồi bấm Kết nối. Không auto-connect khi chưa có token; không log URL/token.
  const configured = endpoint();
  if (configured) {
    log('Guest-direct: host tĩnh; WS guest do launcher cấu hình (mode=guest-direct)');
  }
  setStatus('Chưa kết nối — nhập token', '');
})();
