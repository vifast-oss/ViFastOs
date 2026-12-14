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

  function send(action, expectedVersion = null) {
    if (!ws || ws.readyState !== WebSocket.OPEN) return;
    const aid = nextAid++;
    const buf = P.encodeEnvelope({ action_id: aid, expected_version: expectedVersion, action });
    ws.send(buf);
    return aid;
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

    let termNode = null, listNode = null, previewNode = null;
    for (const n of nodes.values()) {
      if (n.role === 'Terminal') termNode = n;
      else if (n.role === 'List') listNode = n;
      else if (n.role === 'Label') previewNode = n;
    }

    if (termNode && termNode.value.kind === 'Text') {
      const pre = $('term-out');
      // Chỉ tự cuộn đáy khi người dùng đang ở sát đáy sẵn — tôn trọng việc cuộn lên đọc scrollback.
      const atBottom = pre.scrollHeight - pre.scrollTop - pre.clientHeight < 40;
      pre.textContent = termNode.value.value;
      if (atBottom) pre.scrollTop = pre.scrollHeight;
    }
    if (previewNode && previewNode.value.kind === 'Text') {
      $('preview').textContent = `${previewNode.label || 'Preview'}\n${previewNode.value.value}`;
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
      for (const cid of listNode.children) {
        const item = nodes.get(cid);
        if (!item) continue;
        const li = document.createElement('li');
        const info = document.createElement('span');
        const sz = item.value.kind === 'Text' ? ` (${item.value.value})` : '';
        info.textContent = `${item.label || '#' + item.id}${sz}`;
        const btns = document.createElement('div');
        btns.className = 'row';
        const bOpen = document.createElement('button');
        bOpen.textContent = 'Mở';
        bOpen.onclick = () => send({ kind: 'Invoke', node: item.id, name: 'open', arg: { kind: 'None' } }, item.version);
        const bDel = document.createElement('button');
        bDel.textContent = 'Xoá';
        bDel.className = 'danger';
        bDel.onclick = () => send({ kind: 'Invoke', node: item.id, name: 'delete', arg: { kind: 'None' } }, item.version);
        btns.append(bOpen, bDel);
        li.append(info, btns);
        ul.append(li);
      }
    }
    renderGuestWindow('Processes', 'proc-list');
    renderGuestWindow('Files (guest)', 'guest-list');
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
      info.textContent = `${item.label || '#' + item.id}${val}`;
      li.append(info);
      const acts = item.actions || [];
      if (acts.includes('open') || acts.includes('delete')) {
        const btns = document.createElement('div');
        btns.className = 'row';
        if (acts.includes('open')) {
          const b = document.createElement('button');
          b.textContent = 'Mở';
          b.onclick = () => send({ kind: 'Invoke', node: item.id, name: 'open', arg: { kind: 'None' } }, item.version);
          btns.append(b);
        }
        if (acts.includes('delete')) {
          const b = document.createElement('button');
          b.textContent = 'Xoá';
          b.className = 'danger';
          b.onclick = () => send({ kind: 'Invoke', node: item.id, name: 'delete', arg: { kind: 'None' } }, item.version);
          btns.append(b);
        }
        li.append(btns);
      }
      ul.append(li);
    }
  }

  function showConfirm(ev) {
    const box = $('confirm-box');
    box.style.display = 'block';
    box.innerHTML = '';
    const txt = document.createElement('span');
    txt.textContent = `Yêu cầu xác nhận #${ev.ticket} từ ${actorStr(ev.actor)}: ${ev.summary} `;
    const ok = document.createElement('button');
    ok.textContent = 'Duyệt';
    ok.onclick = () => {
      send({ kind: 'Session', op: { kind: 'Confirm', ticket: ev.ticket, approve: true } });
      box.style.display = 'none';
    };
    const no = document.createElement('button');
    no.textContent = 'Từ chối';
    no.className = 'danger';
    no.onclick = () => {
      send({ kind: 'Session', op: { kind: 'Confirm', ticket: ev.ticket, approve: false } });
      box.style.display = 'none';
    };
    box.append(txt, ok, no);
  }

  function connect(roleParam, resumeSeq = null) {
    if (ws) { try { ws.close(); } catch (_) {} }
    const proto = location.protocol === 'https:' ? 'wss:' : 'ws:';
    ws = new WebSocket(`${proto}//${location.host}/ws?role=${roleParam}`);
    ws.binaryType = 'arraybuffer';
    const sock = ws;
    ws.onopen = () => {
      $('status').textContent = 'Đã kết nối';
      $('status').className = 'badge ok';
      send({ kind: 'Session', op: { kind: 'Attach', last_seq: resumeSeq } });
    };
    ws.onclose = () => {
      if (ws !== sock) return; // socket cũ đóng muộn không được ghi đè trạng thái socket mới
      $('status').textContent = 'Mất kết nối';
      $('status').className = 'badge warn';
    };
    ws.onmessage = (m) => {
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
      } else if (ev.kind === 'Snapshot') {
        seq = ev.seq;
        nodes = new Map(ev.nodes.map((n) => [n.id, n]));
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
        log(`Từ chối action#${ev.action_id}: ${JSON.stringify(ev.reason)}`);
      } else if (ev.kind === 'ConfirmRequest') {
        log(`Cần duyệt #${ev.ticket}: ${ev.summary}`);
        showConfirm(ev);
      } else if (ev.kind === 'Ack') {
        // Ack không đổi cây; render toàn bộ mỗi Ack (heartbeat 5 s) phá focus nút đang bấm.
        return;
      }
      render();
    };
  }

  $('role').onchange = () => { seq = 0; nodes = new Map(); lease = null; connect($('role').value, null); };
  $('btn-lease').onclick = () => send({ kind: 'Session', op: { kind: 'RequestWrite' } });
  $('btn-release').onclick = () => send({ kind: 'Session', op: { kind: 'ReleaseWrite' } });

  $('term-form').onsubmit = (e) => {
    e.preventDefault();
    const inp = $('term-in');
    const cmd = inp.value.trim();
    if (!cmd) return;
    for (const n of nodes.values()) {
      if (n.role === 'Terminal') {
        send({ kind: 'Invoke', node: n.id, name: 'run', arg: { kind: 'Text', value: cmd } }, n.version);
        inp.value = '';
        break;
      }
    }
  };

  $('file-form').onsubmit = (e) => {
    e.preventDefault();
    const inp = $('file-new');
    const name = inp.value.trim();
    if (!name) return;
    for (const n of nodes.values()) {
      if (n.role === 'List') {
        send({ kind: 'Invoke', node: n.id, name: 'create', arg: { kind: 'Text', value: name } }, n.version);
        inp.value = '';
        break;
      }
    }
  };

  setInterval(() => {
    if (ws && ws.readyState === WebSocket.OPEN) {
      send({ kind: 'Session', op: { kind: 'Heartbeat' } });
    }
  }, 5000);

  // Kiểm toán: cùng dữ liệu `GET /audit` mà agent đọc — người vận hành nhìn thấy ngay trên web.
  if ($('audit')) {
    setInterval(async () => {
      try {
        const res = await fetch('/audit');
        if (!res.ok) return;
        const text = await res.text();
        const lines = text.trim().split('\n').filter(Boolean);
        $('audit').textContent = lines.slice(-8).join('\n') || '(chưa có bản ghi)';
        $('audit').scrollTop = $('audit').scrollHeight;
      } catch (_) {
        /* server tạm mất — để nhịp sau thử lại */
      }
    }, 2000);
  }

  connect($('role').value, null);
})();
