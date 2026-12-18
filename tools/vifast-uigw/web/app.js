// SPDX-License-Identifier: MIT OR Apache-2.0
// Renderer DOM thuần cho Semantic UI Tree (không giữ state nghiệp vụ phía client).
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
  // **KT-821**: đã tự xin `RequestWrite` cho kết nối này chưa (một lần mỗi kết nối, không lặp).
  let autoLeaseTried = false;
  // **KT-822**: mục tệp đang chọn để đổi tên, và khoá nội dung Preview đã nạp vào editor.
  let renameTarget = null;
  let lastPreviewKey = '';
  // **KT-841b** — panel Terminal đang maximize (nút `#btn-term-max`); kích thước gửi gateway
  // tính theo khung hiển thị (fallback 120×40; trần/thấp nhất theo biên `term.vidl`).
  let termMax = false;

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

  function findWindowByLabel(label) {
    for (const n of nodes.values()) {
      if (n.role === 'Window' && n.label === label) return n;
    }
    return null;
  }

  // Panel `Files` thuộc **workspace**: Window `Files` (khác cửa sổ `Files (guest)` của guest), hoặc
  // `List` có hành động `create`. Không quét cả Map theo role để tránh lấy nhầm list guest.
  function findWorkspaceFiles() {
    const win = findWindowByLabel('Files');
    if (win) {
      for (const cid of win.children || []) {
        const c = nodes.get(cid);
        if (c && c.role === 'List' && (c.actions || []).includes('create')) return c;
      }
      for (const cid of win.children || []) {
        const c = nodes.get(cid);
        if (c && c.role === 'List') return c;
      }
    }
    for (const n of nodes.values()) {
      if (n.role === 'List' && (n.actions || []).includes('create')) return n;
    }
    return null;
  }

  function findPreview() {
    const win = findWindowByLabel('Files');
    if (win) {
      for (const cid of win.children || []) {
        const c = nodes.get(cid);
        if (c && c.role === 'Label') return c;
      }
    }
    for (const n of nodes.values()) {
      if (n.role === 'Label') return n;
    }
    return null;
  }

  // **KT-841b** — nút `Label "size"` con của Terminal (giá trị `<cols>x<rows>` do guest phát).
  function findTermSize() {
    const term = findTerminal();
    if (!term) return null;
    for (const cid of term.children || []) {
      const c = nodes.get(cid);
      if (c && c.role === 'Label' && c.label === 'size') return c;
    }
    return null;
  }

  // **KT-841b** — (cols, rows) theo khung Terminal; không đo được layout ⇒ 120×40 (thu nhỏ
  // ⇒ 80×24). Clamp theo biên `term.vidl`: 1..256 × 1..128 (dùng 20×5 làm sàn hiển thị).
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

  function findTerminal() {
    const win = findWindowByLabel('Terminal');
    if (win) {
      for (const cid of win.children || []) {
        const c = nodes.get(cid);
        if (c && c.role === 'Terminal') return c;
      }
    }
    for (const n of nodes.values()) {
      if (n.role === 'Terminal') return n;
    }
    return null;
  }

  // **KT-822** — `List` của cửa sổ `Files (guest)` (nhãn = `cwd` hiện tại của guest).
  function findGuestFilesList() {
    const win = findWindowByLabel('Files (guest)');
    if (!win) return null;
    for (const cid of win.children || []) {
      const c = nodes.get(cid);
      if (c && c.role === 'List') return c;
    }
    return null;
  }

  // **KT-822** — mục tệp trong `Files (guest)` có đường dẫn đầy đủ `path` (để gửi `save`).
  function findGuestFileByPath(path) {
    const list = findGuestFilesList();
    if (!list || !path) return null;
    for (const cid of list.children || []) {
      const item = nodes.get(cid);
      if (!item) continue;
      if (!(item.actions || []).includes('save')) continue;
      if (item.value.kind === 'Text' && item.value.value === path) return item;
    }
    return null;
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

    const termNode = findTerminal();
    const listNode = findWorkspaceFiles();
    const previewNode = findPreview();

    const sizeNode = findTermSize();
    const sizeTextNode =
      sizeNode && sizeNode.value.kind === 'Text' ? sizeNode.value.value : '80x24';
    const sizeEl = $('term-size');
    if (sizeEl) sizeEl.textContent = `Kích thước: ${sizeTextNode.replace('x', '×')}`;
    const termEl = $('term-out');
    if (termEl) termEl.className = 'term' + (termMax ? ' term-max' : '');
    if (termNode && termNode.value.kind === 'Text') {
      const pre = $('term-out');
      // Chỉ tự cuộn đáy khi người dùng đang ở sát đáy sẵn — tôn trọng việc cuộn lên đọc scrollback.
      const atBottom = pre.scrollHeight - pre.scrollTop - pre.clientHeight < 40;
      pre.textContent = termNode.value.value;
      if (atBottom) pre.scrollTop = pre.scrollHeight;
    }
    if (previewNode && previewNode.value.kind === 'Text') {
      $('preview').textContent = `${previewNode.label || 'Preview'}\n${previewNode.value.value}`;
      const edit = $('guest-edit-text');
      if (edit) {
        const key = `${previewNode.id}:${previewNode.version}:${previewNode.label || ''}`;
        if (key !== lastPreviewKey) {
          lastPreviewKey = key;
          edit.value = previewNode.value.value;
        }
      }
    }

    const treeEl = $('tree');
    if (treeEl) {
      // Dump **mọi** nút: trình duyệt thấy cả cửa sổ do guest đẩy lên (`Processes`, `Files (guest)`),
      // không phụ thuộc bảng điều khiển riêng nào.
      const rows = [];
      for (const n of nodes.values()) {
        const val = JSON.stringify(n.value);
        const label = n.label ? JSON.stringify(n.label) : '';
        rows.push({ id: n.id, line: `#${n.id}\t${n.role}\t${label}\t${val}`.trim() });
      }
      rows.sort((a, b) => a.id - b.id);
      treeEl.textContent = rows.map((r) => r.line).join('\n');
    }

    const ul = $('file-list');
    ul.innerHTML = '';
    if (listNode) {
      for (const cid of listNode.children || []) {
        const item = nodes.get(cid);
        if (!item) continue;
        const li = document.createElement('li');
        const info = document.createElement('span');
        const sz = item.value.kind === 'Text' ? ` (${item.value.value})` : '';
        const name = item.label || `#${item.id}`;
        info.textContent = `${name}${sz}`;
        const btns = document.createElement('div');
        btns.className = 'row';
        const bOpen = document.createElement('button');
        bOpen.textContent = 'Mở';
        bOpen.setAttribute('aria-label', `Mở ${name}`);
        bOpen.onclick = () => invokeAction(
          { kind: 'Invoke', node: item.id, name: 'open', arg: { kind: 'None' } },
          item.version,
          `mở ${name}`,
        );
        const bDel = document.createElement('button');
        bDel.textContent = 'Xoá';
        bDel.className = 'danger';
        bDel.setAttribute('aria-label', `Xoá ${name}`);
        bDel.onclick = () => invokeAction(
          { kind: 'Invoke', node: item.id, name: 'delete', arg: { kind: 'None' } },
          item.version,
          `xoá ${name}`,
        );
        btns.append(bOpen, bDel);
        li.append(info, btns);
        ul.append(li);
      }
    }
    renderGuestWindow('Processes', 'proc-list');
    renderGuestWindow('Files (guest)', 'guest-list');
    // **KT-823** — panel `Ứng dụng` (`*.elf` từ Files (guest)) và cửa sổ `System`.
    renderGuestWindow('Ứng dụng', 'apps-list');
    renderSystemWindow();
    // **KT-822** — hiện `cwd` và bật/tắt nút `Lên (..)` theo nhãn List của `Files (guest)`.
    const guestList = findGuestFilesList();
    const guestCwd = guestList && guestList.label ? guestList.label : '/';
    const cwdEl = $('guest-cwd');
    if (cwdEl) cwdEl.textContent = guestCwd;
    const upBtn = $('btn-guest-up');
    if (upBtn) upBtn.disabled = !isOpen() || !guestList || guestCwd === '/';
  }

  function invokeAction(action, expectedVersion, label) {
    const aid = send(action, expectedVersion);
    if (aid === null) log(`Chưa kết nối — không gửi được ${label}`);
    return aid;
  }

  // **G1/G2-hosted** — dựng panel riêng cho cửa sổ do guest đẩy lên (`Processes`, `Files (guest)`),
  // thay vì bắt người dùng đọc bảng dump. Nút Mở/Xoá chỉ hiện khi nút **có** hành động đó.
  function renderGuestWindow(windowLabel, ulId) {
    const ul = $(ulId);
    if (!ul) return;
    ul.innerHTML = '';

    let win = null;
    for (const n of nodes.values()) {
      if (n.role === 'Window' && n.label === windowLabel) {
        win = n;
        break;
      }
    }
    if (!win) {
      const li = document.createElement('li');
      li.textContent = '(chưa có dữ liệu — chờ shell trả lời)';
      ul.append(li);
      return;
    }
    const list = win.children.map((id) => nodes.get(id)).find((n) => n && n.role === 'List');
    if (!list || list.children.length === 0) {
      const li = document.createElement('li');
      li.textContent = '(trống)';
      ul.append(li);
      return;
    }
    for (const cid of list.children) {
      const item = nodes.get(cid);
      if (!item) continue;
      const li = document.createElement('li');
      const info = document.createElement('span');
      const val = item.value.kind === 'Text' ? ` (${item.value.value})` : '';
      const name = item.label || `#${item.id}`;
      info.textContent = `${name}${val}`;
      li.append(info);
      const acts = item.actions || [];
      if (acts.includes('open') || acts.includes('delete') || acts.includes('rename') || acts.includes('kill') || acts.includes('spawn')) {
        const btns = document.createElement('div');
        btns.className = 'row';
        if (acts.includes('open')) {
          const b = document.createElement('button');
          b.textContent = 'Mở';
          b.setAttribute('aria-label', `Mở ${name}`);
          b.onclick = () => invokeAction(
            { kind: 'Invoke', node: item.id, name: 'open', arg: { kind: 'None' } },
            item.version,
            `mở ${name}`,
          );
          btns.append(b);
        }
        if (acts.includes('delete')) {
          const b = document.createElement('button');
          b.textContent = 'Xoá';
          b.className = 'danger';
          b.setAttribute('aria-label', `Xoá ${name}`);
          b.onclick = () => invokeAction(
            { kind: 'Invoke', node: item.id, name: 'delete', arg: { kind: 'None' } },
            item.version,
            `xoá ${name}`,
          );
          btns.append(b);
        }
        if (acts.includes('spawn')) {
          // **KT-823** — ứng dụng `.elf`: `spawn <path>` (giữ ảnh shell, khác `run`).
          const b = document.createElement('button');
          b.textContent = 'Chạy (spawn)';
          b.setAttribute('aria-label', `Chạy (spawn) ${name}`);
          b.onclick = () => invokeAction(
            { kind: 'Invoke', node: item.id, name: 'spawn', arg: { kind: 'None' } },
            item.version,
            `chạy ${name}`,
          );
          btns.append(b);
        }
        if (acts.includes('kill')) {
          // **KT-823** — `kill <pid>`; policy bắt Agent/Remote phải chờ Local xác nhận.
          const b = document.createElement('button');
          b.textContent = 'Dừng';
          b.className = 'danger';
          b.setAttribute('aria-label', `Dừng ${name} (kill)`);
          b.onclick = () => invokeAction(
            { kind: 'Invoke', node: item.id, name: 'kill', arg: { kind: 'None' } },
            item.version,
            `dừng ${name}`,
          );
          btns.append(b);
        }
        // **KT-822** — chọn tệp để đổi tên (`rename` gửi `mv <old> <new>`).
        if (acts.includes('rename')) {
          const b = document.createElement('button');
          b.textContent = 'Đổi tên';
          b.setAttribute('aria-label', `Đổi tên ${name}`);
          b.onclick = () => {
            renameTarget = item;
            const info = $('guest-rename-info');
            if (info) {
              const p = item.value.kind === 'Text' ? item.value.value : name;
              info.textContent = `Đổi tên: ${p}`;
            }
          };
          btns.append(b);
        }
        li.append(btns);
      }
      ul.append(li);
    }
  }

  // **KT-823** — cửa sổ `System`: Label `uname`/`uptime`/`date`/`RAM`/`Disk` + Button
  // `refresh`/`sync`/`reboot`/`shutdown`. Nút nguồn gửi đúng `Invoke{name}` theo schema.
  function renderSystemWindow() {
    const ul = $('system-list');
    const btns = $('system-buttons');
    if (!ul || !btns) return;
    ul.innerHTML = '';
    if (btns) btns.innerHTML = '';
    let win = null;
    for (const n of nodes.values()) {
      if (n.role === 'Window' && n.label === 'System') {
        win = n;
        break;
      }
    }
    if (!win) {
      const li = document.createElement('li');
      li.textContent = '(chưa có cửa sổ System)';
      ul.append(li);
      return;
    }
    for (const cid of win.children || []) {
      const c = nodes.get(cid);
      if (!c) continue;
      if (c.role === 'Label') {
        const li = document.createElement('li');
        const k = document.createElement('span');
        k.textContent = c.label || `#${c.id}`;
        const v = document.createElement('span');
        v.textContent = c.value && c.value.kind === 'Text' ? c.value.value : '';
        li.append(k, v);
        ul.append(li);
      } else if (c.role === 'Button') {
        for (const act of c.actions || []) {
          const b = document.createElement('button');
          b.textContent = c.label || act;
          b.setAttribute('aria-label', `${c.label || act} (${act})`);
          if (act === 'reboot' || act === 'shutdown') b.className = 'danger';
          b.onclick = () => invokeAction(
            { kind: 'Invoke', node: c.id, name: act, arg: { kind: 'None' } },
            c.version,
            `${c.label || act}`,
          );
          btns.append(b);
        }
      }
    }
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
      connect($('role').value, seq || null);
    }, delay);
  }

  function connect(roleParam, resumeSeq = null) {
    if (reconnectTimer !== null) {
      clearTimeout(reconnectTimer);
      reconnectTimer = null;
    }
    const old = ws;
    ws = null;
    pendingRuns = [];
    autoLeaseTried = false;
    if (old) {
      try { old.close(); } catch (_) { /* socket cũ đã đóng */ }
    }
    const proto = location.protocol === 'https:' ? 'wss:' : 'ws:';
    const sock = new WebSocket(`${proto}//${location.host}/ws?role=${roleParam}`);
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
        // **KT-821** — vai `Local` tự xin quyền ghi khi lease trống (một lần mỗi kết nối). `Remote`
        // không xin; lease client khác đang giữ (`lease !== null`) thì không tự cướp.
        if (ev.actor && ev.actor.kind === 'Local' && lease === null && !autoLeaseTried) {
          autoLeaseTried = true;
          const aid = invokeAction(
            { kind: 'Session', op: { kind: 'RequestWrite' } },
            null,
            'tự xin quyền ghi',
          );
          if (aid !== null) log('Tự xin quyền ghi (Local, lease trống)');
        }
      } else if (ev.kind === 'Snapshot') {
        seq = ev.seq;
        nodes = new Map(ev.nodes.map((n) => [n.id, n]));
        renameTarget = null;
        log(`Snapshot (${ev.nodes.length} nút)`);
      } else if (ev.kind === 'Upsert') {
        if (seq && ev.seq !== seq + 1) {
          log(`Hở seq (${seq}→${ev.seq}), xin đồng bộ lại`);
          send({ kind: 'Session', op: { kind: 'Attach', last_seq: seq } });
          return;
        }
        seq = ev.seq;
        nodes.set(ev.node.id, ev.node);
      } else if (ev.kind === 'Remove') {
        if (seq && ev.seq !== seq + 1) {
          log(`Hở seq (${seq}→${ev.seq}), xin đồng bộ lại`);
          send({ kind: 'Session', op: { kind: 'Attach', last_seq: seq } });
          return;
        }
        seq = ev.seq;
        nodes.delete(ev.id);
      } else if (ev.kind === 'Lease') {
        if (ev.seq > seq) seq = ev.seq;
        lease = ev.holder;
        log(`Lease → ${lease ? actorStr(lease.actor) : 'trống'}`);
      } else if (ev.kind === 'Rejected') {
        const why = reasonText(ev.reason);
        log(`Từ chối action#${ev.action_id}: ${why}`);
        onRejectedAction(ev.action_id);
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
      }
      render();
    };
  }

  $('role').onchange = () => {
    seq = 0;
    nodes = new Map();
    lease = null;
    confirmQueue = [];
    confirmCurrent = null;
    showNextConfirm();
    connect($('role').value, null);
  };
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
    const term = findTerminal();
    if (!term) {
      log('Chưa có nút Terminal để chạy lệnh');
      return;
    }
    const ids = new Set();
    for (const cmd of cmds) {
      // `expected_version: null` như CLI: terminal tăng `version` liên tục nên gửi version cũ
      // sẽ bị Rejected{VersionMismatch} và mất lệnh. Mỗi dòng là một `run` riêng.
      const aid = send({ kind: 'Invoke', node: term.id, name: 'run', arg: { kind: 'Text', value: cmd } }, null);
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
    const list = findWorkspaceFiles();
    if (!list) {
      log('Chưa có danh sách Files của workspace');
      return;
    }
    if (!(list.actions || []).includes('create')) {
      log('Danh sách không hỗ trợ tạo tệp');
      return;
    }
    const aid = send({ kind: 'Invoke', node: list.id, name: 'create', arg: { kind: 'Text', value: name } }, list.version);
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
    const term = findTerminal();
    if (!term) {
      log('Chưa có nút Terminal để chạy spawn');
      return;
    }
    const cmd = raw.startsWith('spawn ') ? raw : `spawn ${raw}`;
    const aid = send({ kind: 'Invoke', node: term.id, name: 'run', arg: { kind: 'Text', value: cmd } }, null);
    if (aid === null) {
      log('Chưa gửi được lệnh spawn');
      return;
    }
    inp.value = '';
  };

  // ---------------------------------------------------------------------------------------------
  // **`KT-822`** — File Manager guest: `up`/`mkdir`/`create`/`rename`/`save` đi qua node ngữ nghĩa
  // của `Files (guest)` (không rơi vào map demo); policy/lease do gateway kiểm như mọi action.
  // ---------------------------------------------------------------------------------------------
  $('btn-guest-up').onclick = () => {
    const list = findGuestFilesList();
    if (!list) {
      setGuestError('Chưa có danh sách Files (guest)');
      return;
    }
    invokeAction(
      { kind: 'Invoke', node: list.id, name: 'up', arg: { kind: 'None' } },
      list.version,
      'lên thư mục cha',
    );
  };

  $('guest-mkdir-form').onsubmit = (e) => {
    e.preventDefault();
    const inp = $('guest-mkdir-name');
    const name = (inp.value || '').trim();
    const list = findGuestFilesList();
    if (!list) {
      setGuestError('Chưa có danh sách Files (guest)');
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
    const aid = invokeAction(
      { kind: 'Invoke', node: list.id, name: 'mkdir', arg: { kind: 'Text', value: name } },
      list.version,
      'tạo thư mục',
    );
    if (aid !== null) inp.value = '';
  };

  $('guest-create-form').onsubmit = (e) => {
    e.preventDefault();
    const nameInp = $('guest-create-name');
    const textInp = $('guest-create-text');
    const name = (nameInp.value || '').trim();
    const text = textInp.value || '';
    const list = findGuestFilesList();
    if (!list) {
      setGuestError('Chưa có danh sách Files (guest)');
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
    // Server nhận `arg = "tên\nnội dung"` rồi kiểm `MAX_LINE` 64 byte / xuống dòng fail-closed.
    const aid = invokeAction(
      { kind: 'Invoke', node: list.id, name: 'create', arg: { kind: 'Text', value: `${name}\n${text}` } },
      list.version,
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
    const aid = invokeAction(
      { kind: 'Invoke', node: renameTarget.id, name: 'rename', arg: { kind: 'Text', value: name } },
      renameTarget.version,
      'đổi tên',
    );
    if (aid !== null) inp.value = '';
  };

  $('guest-save-form').onsubmit = (e) => {
    e.preventDefault();
    const content = $('guest-edit-text').value || '';
    const preview = findPreview();
    if (!preview) {
      setGuestError('Chưa mở tệp nào để lưu (bấm Mở trên tệp)');
      return;
    }
    if (!isOpen()) {
      setGuestError('Chưa kết nối — chưa lưu tệp');
      return;
    }
    const label = preview.label || '';
    const path = label.startsWith('Preview: ') ? label.slice('Preview: '.length) : '';
    const target = findGuestFileByPath(path);
    if (!target) {
      setGuestError('Tệp đang mở không có trong thư mục hiện tại của Files (guest)');
      return;
    }
    invokeAction(
      { kind: 'Invoke', node: target.id, name: 'save', arg: { kind: 'Text', value: content } },
      target.version,
      'lưu tệp',
    );
  };

  setInterval(() => {
    if (isOpen()) {
      send({ kind: 'Session', op: { kind: 'Heartbeat' } });
    }
  }, 5000);

  // Kiểm toán: cùng dữ liệu `GET /audit` mà agent đọc — người vận hành nhìn thấy ngay trên web.
  if ($('audit')) {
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

  connect($('role').value, null);
})();
