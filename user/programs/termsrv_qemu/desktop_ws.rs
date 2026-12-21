// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-890`** — máy chủ WS trong `Desktop` (`ws_setup`/`ws_*_slot`/`poll_ws`), tách nguyên văn
//! từ `termsrv_qemu.rs`.
//!
//! Nạp bằng `mod desktop_ws;` (chỉ `desktop_gpu`) ở crate root `termsrv_qemu/main.rs`; `use super::*`
//! lấy struct/hằng/import của root.
use super::*;

impl Desktop {
    /// **`KT-846b`** — mở listener WS cổng 8080 một lần (`open(proto=1 TCP)` + `listen`).
    /// Hỏng/vắng cap net ⇒ `failed=1` + marker `ok=0`; desktop vẫn chạy (fail-soft).
    fn ws_setup(&mut self) {
        let (ready, failed) = match &self.ws {
            Some(ws) => (ws.ready, ws.failed),
            None => (false, false),
        };
        if ready || failed {
            return;
        }
        let deadline = ws_now_ns().saturating_add(WS_CALL_DEADLINE_NS);
        let Some(open) = ws_net_call(socket::METHOD_OPEN, 2, [1, 0, 0, 0], None, deadline) else {
            if let Some(ws) = self.ws.as_mut() {
                ws.failed = true;
            }
            uigw_line!("ws listen port={} ok=0 stage=open", WS_LISTEN_PORT);
            return;
        };
        let code = open & 0xff;
        let listener = open >> 8;
        if code != 0 || listener == 0 {
            if let Some(ws) = self.ws.as_mut() {
                ws.failed = true;
            }
            uigw_line!(
                "ws listen port={} ok=0 stage=open code={}",
                WS_LISTEN_PORT,
                code
            );
            return;
        }
        let Some(list) = ws_net_call(
            socket::METHOD_LISTEN,
            3,
            [u64::from(listener), u64::from(WS_LISTEN_PORT), 4, 0],
            None,
            deadline,
        ) else {
            let _ = ws_net_call(
                socket::METHOD_CLOSE,
                1,
                [u64::from(listener), 0, 0, 0],
                None,
                deadline,
            );
            if let Some(ws) = self.ws.as_mut() {
                ws.failed = true;
            }
            uigw_line!("ws listen port={} ok=0 stage=listen", WS_LISTEN_PORT);
            return;
        };
        if list & 0xff != 0 {
            let _ = ws_net_call(
                socket::METHOD_CLOSE,
                1,
                [u64::from(listener), 0, 0, 0],
                None,
                deadline,
            );
            if let Some(ws) = self.ws.as_mut() {
                ws.failed = true;
            }
            uigw_line!(
                "ws listen port={} ok=0 stage=listen code={}",
                WS_LISTEN_PORT,
                list & 0xff
            );
            return;
        }
        if let Some(ws) = self.ws.as_mut() {
            ws.listener = listener;
            ws.ready = true;
        }
        uigw_line!("ws listen port={} ok=1", WS_LISTEN_PORT);
    }

    /// Đóng một slot WS: `close` handle netsrv + `Gateway::disconnect` (nhả lease ngay nếu owner).
    fn ws_close_slot(&mut self, slot: usize, handle: u32, deadline: u64, reason: &str) {
        let _ = ws_net_call(
            socket::METHOD_CLOSE,
            1,
            [u64::from(handle), 0, 0, 0],
            None,
            deadline,
        );
        self.gw.ws_close(slot as u8);
        let clients = match self.ws.as_mut() {
            Some(ws) => {
                ws.handles[slot] = 0;
                (0..WS_MAX_CLIENTS).filter(|i| ws.handles[*i] != 0).count()
            }
            None => 0,
        };
        uigw_line!(
            "ws close slot={} handle={} reason={} clients={}",
            slot,
            handle,
            reason,
            clients
        );
    }

    /// **`KT-865b`** — áp các yêu cầu `Resize` mà WS trực tiếp đã `Ack` (hàng đợi cố định trong
    /// `DesktopBackend`). Trên đường relay cũ, `drain_ring_desktop` làm việc này sau khi ring
    /// serial có frame; WS trực tiếp không đi qua ring nên phải gọi cùng logic tại đây: authority
    /// `termsrv` (`srv.resize`), `finish_resize` phản chiếu `Label "size"` + Upsert tới WS/serial,
    /// rồi in marker `term resize` qua `flush_gateway_out` (hoãn nếu dòng shell đang mở).
    fn after_ws_feed(&mut self, srv: &mut TermSrv) {
        while let Some((cols, rows)) = self.gw.take_pending_resize() {
            let status = srv.resize(cols, rows);
            let _ = self.gw.finish_resize(cols, rows, status);
            let word = srv.get_size();
            if self.resize_markers.capacity() == 0 {
                self.resize_markers.reserve(32);
            }
            self.resize_markers
                .push((cols, rows, status, size_cols(word), size_rows(word)));
        }
        self.sync_selection_from_gateway();
        // **`KT-900`** — phiếu Confirm mới từ Web/Agent phải **vẽ modal native ngay** trong lượt
        // WS feed, không chờ `render_if_quiet` (3 s) hay output shell. `sync_confirm_from_gateway`
        // đặt `ui.confirm`; nếu nó vừa mở từ `None`, vẽ+flush ngay rồi log cùng tên sự kiện với
        // modal local (`desktop: confirm=open …`) để harness/native thấy modal đã render.
        let confirm_before = self.ui.confirm.is_some();
        self.sync_confirm_from_gateway();
        if !confirm_before {
            if let Some(c) = self.ui.confirm {
                self.render_now();
                term_line!(
                    "desktop: confirm=open panel={} index={}",
                    self.panel_label(c.panel),
                    c.index
                );
            }
        }
        self.flush_gateway_out();
    }

    /// Đọc HTTP Upgrade (≤1 s, 64 B/lời `recv`) rồi giao `GuestDesktop::ws_handshake` (101/403).
    fn ws_handshake_slot(&mut self, slot: usize, handle: u32) {
        let deadline = ws_now_ns().saturating_add(WS_HANDSHAKE_DEADLINE_NS);
        let hsbuf_cap = self.ws.as_ref().map(|ws| ws.hsbuf.len()).unwrap_or(0);
        let mut len = 0usize;
        let mut closed = false;
        loop {
            if hsbuf_cap == 0 {
                closed = true;
                break;
            }
            let have_header = self
                .ws
                .as_ref()
                .is_some_and(|ws| ws_header_end(&ws.hsbuf[..len]).is_some());
            if have_header || len >= hsbuf_cap {
                break;
            }
            let mut chunk = [0u8; WS_NET_CHUNK];
            match ws_recv_chunk(handle, &mut chunk, deadline) {
                Some(n) if n > 0 => {
                    if let Some(ws) = self.ws.as_mut() {
                        let take = n.min(ws.hsbuf.len() - len);
                        ws.hsbuf[len..len + take].copy_from_slice(&chunk[..take]);
                        len += take;
                    }
                }
                Some(0) => {
                    // Chưa có byte: peer đóng (poll bit 2 = CLOSED) hay chờ tiếp.
                    if let Some(word) = ws_net_call(
                        socket::METHOD_POLL,
                        1,
                        [u64::from(handle), 0, 0, 0],
                        None,
                        deadline,
                    ) {
                        if word & 0xff != 0 || ((word >> 8) & 4) != 0 {
                            closed = true;
                            break;
                        }
                    } else {
                        closed = true;
                        break;
                    }
                    if ws_now_ns() >= deadline {
                        break;
                    }
                    ws_yield();
                }
                _ => {
                    closed = true;
                    break;
                }
            }
            if ws_now_ns() >= deadline {
                break;
            }
        }
        if closed && len == 0 {
            // Peer đóng trước khi gửi HTTP — không cần 403, nhả slot ngay.
            self.ws_close_slot(slot, handle, deadline, "handshake-eof");
            return;
        }
        let result = {
            let Some(ws) = self.ws.as_ref() else {
                return;
            };
            self.gw.ws_handshake(slot as u8, &ws.hsbuf[..len])
        };
        match result {
            Ok(()) => {
                let actor = self.gw.ws_actor(slot as u8);
                let client = self.gw.ws_client_id(slot as u8).unwrap_or(0);
                let (kind, id) = match actor {
                    Some(Actor::Remote(i)) => ("remote", i),
                    Some(Actor::Agent(i)) => ("agent", i),
                    Some(Actor::App(i)) => ("app", i),
                    Some(Actor::Local) => ("local", 0),
                    None => ("none", 0),
                };
                uigw_line!(
                    "ws hello slot={} actor={} id={} client={}",
                    slot,
                    kind,
                    id,
                    client
                );
            }
            Err(reason) => {
                uigw_line!("ws reject slot={} reason={}", slot, reason.name());
            }
        }
    }

    /// Gửi tối đa 16 chunk × 64 B từ tx của slot (101/Hello/event/403/Close). `false` ⇔ lỗi
    /// `send` (caller đóng kết nối).
    fn ws_flush_slot(&mut self, slot: usize, handle: u32, deadline: u64) -> bool {
        for _ in 0..16 {
            let take = {
                let out = self.gw.ws_out(slot as u8);
                if out.is_empty() {
                    return true;
                }
                let take = out.len().min(WS_NET_CHUNK);
                let mut chunk = [0u8; WS_NET_CHUNK];
                chunk[..take].copy_from_slice(&out[..take]);
                if !ws_send_chunk(handle, &chunk[..take], deadline) {
                    return false;
                }
                take
            };
            self.gw.ws_consume(slot as u8, take);
        }
        true
    }

    /// **`KT-846b`** — một lượt phục vụ WS trong guest (1 lần/tick 10 Hz):
    /// `accept` khi còn slot Free (hết 3 ⇒ **không accept** + marker `ws full`), mỗi kết nối
    /// handshake/recv/send/close qua `socket.vidl`; client ngắt ⇒ `ws_close` nhả lease ngay.
    pub(super) fn poll_ws(&mut self, srv: &mut TermSrv, input_bytes: &mut u64) {
        if self.ws.is_none() {
            self.ws = Some(Box::new(WsIo::new()));
        }
        let (ready, failed) = match &self.ws {
            Some(ws) => (ws.ready, ws.failed),
            None => (false, false),
        };
        if !ready {
            if failed {
                return;
            }
            self.ws_setup();
            let ready = self.ws.as_ref().is_some_and(|ws| ws.ready);
            if !ready {
                return;
            }
        }
        // **`KT-849`** — vét bàn phím trước lượt socket.vidl (accept có thể ~100 ms).
        self.poll_keyboard(srv, input_bytes);
        let deadline = ws_now_ns().saturating_add(WS_CALL_DEADLINE_NS);
        let listener = self.ws.as_ref().map(|ws| ws.listener).unwrap_or(0);
        let free_exists = (0..WS_MAX_CLIENTS).any(|i| {
            let handle = self.ws.as_ref().map(|ws| ws.handles[i]).unwrap_or(0);
            handle == 0 && self.gw.ws_state(i as u8) == WsState::Free
        });
        if free_exists {
            if let Some(word) = ws_net_call(
                socket::METHOD_ACCEPT,
                1,
                [u64::from(listener), 0, 0, 0],
                None,
                deadline,
            ) {
                let code = word & 0xff;
                let handle = word >> 8;
                if code == 0 && handle != 0 {
                    if let Some(slot) = self.gw.ws_alloc() {
                        let s = slot as usize;
                        let n = match self.ws.as_mut() {
                            Some(ws) => {
                                ws.handles[s] = handle;
                                ws.full_logged = false;
                                (0..WS_MAX_CLIENTS).filter(|i| ws.handles[*i] != 0).count()
                            }
                            None => 0,
                        };
                        uigw_line!("ws accept slot={} handle={} clients={}", s, handle, n);
                    } else {
                        let _ = ws_net_call(
                            socket::METHOD_CLOSE,
                            1,
                            [u64::from(handle), 0, 0, 0],
                            None,
                            deadline,
                        );
                    }
                }
            }
        } else {
            let already = self.ws.as_ref().is_some_and(|ws| ws.full_logged);
            if !already {
                if let Some(ws) = self.ws.as_mut() {
                    ws.full_logged = true;
                }
                uigw_line!("ws full clients=3 khong-accept");
            }
        }
        // **`KT-849`** — vét bàn phím sau accept, trước vòng từng slot.
        self.poll_keyboard(srv, input_bytes);
        for slot in 0..WS_MAX_CLIENTS {
            // **`KT-849`** — mỗi slot là vài `socket.vidl` IPC liên tiếp; vét giữa các slot.
            self.poll_keyboard(srv, input_bytes);
            let handle = self.ws.as_ref().map(|ws| ws.handles[slot]).unwrap_or(0);
            if handle == 0 {
                continue;
            }
            let state = self.gw.ws_state(slot as u8);
            if state == WsState::Handshake {
                self.ws_handshake_slot(slot, handle);
            } else if state == WsState::Open {
                let mut closed = false;
                if let Some(word) = ws_net_call(
                    socket::METHOD_POLL,
                    1,
                    [u64::from(handle), 0, 0, 0],
                    None,
                    deadline,
                ) {
                    let code = word & 0xff;
                    let mask = word >> 8;
                    if code != 0 || (mask & 4) != 0 {
                        closed = true;
                    } else if (mask & 1) != 0 {
                        let mut chunk = [0u8; WS_NET_CHUNK];
                        for _ in 0..8 {
                            // **`KT-849`** — vét bàn phím giữa các lời `recv` (mỗi lời 1 IPC).
                            self.poll_keyboard(srv, input_bytes);
                            match ws_recv_chunk(handle, &mut chunk, deadline) {
                                Some(n) if n > 0 => {
                                    self.gw.ws_feed(slot as u8, &chunk[..n]);
                                    // **`KT-865b`** — WS trực tiếp đi thẳng `ws_feed` (không qua
                                    // ring serial): phải chạy cùng hậu xử lý như `drain_ring_desktop`
                                    // sau khi ring đổi — áp `Resize` đã `Ack` (authority `srv.resize`,
                                    // `finish_resize` phát Upsert), đồng bộ selection/Confirm native
                                    // (mở modal `Confirm` cho `NeedsConfirmation` từ WS) và flush
                                    // marker/khung ra serial. Thiếu bước này, Resize treo không đổi
                                    // size và Esc/Enter native không thấy modal confirm của WS.
                                    self.after_ws_feed(srv);
                                    if self.gw.ws_state(slot as u8) != WsState::Open {
                                        break;
                                    }
                                }
                                Some(_) => break,
                                None => {
                                    closed = true;
                                    break;
                                }
                            }
                        }
                        // `recv` 0 có thể là EOF: poll lại để phân biệt với "chưa có byte".
                        if !closed && self.gw.ws_state(slot as u8) == WsState::Open {
                            if let Some(w2) = ws_net_call(
                                socket::METHOD_POLL,
                                1,
                                [u64::from(handle), 0, 0, 0],
                                None,
                                deadline,
                            ) {
                                if w2 & 0xff != 0 || ((w2 >> 8) & 4) != 0 {
                                    closed = true;
                                }
                            } else {
                                closed = true;
                            }
                        }
                    }
                } else {
                    closed = true;
                }
                if closed && self.gw.ws_state(slot as u8) == WsState::Open {
                    // TCP peer đóng: guest là authority ⇒ nhả lease ngay.
                    self.ws_close_slot(slot, handle, deadline, "peer-closed");
                    continue;
                }
            }
            if self.ws.as_ref().map(|ws| ws.handles[slot]).unwrap_or(0) == 0 {
                continue;
            }
            if !self.ws_flush_slot(slot, handle, deadline) {
                self.ws_close_slot(slot, handle, deadline, "send-err");
                continue;
            }
            if self.gw.ws_should_close(slot as u8) && self.gw.ws_out(slot as u8).is_empty() {
                self.ws_close_slot(slot, handle, deadline, "close");
            }
        }
    }
}
