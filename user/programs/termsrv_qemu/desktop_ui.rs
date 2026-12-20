// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-890`** — input/UI/Editor của `Desktop` (`handle_ui_key`, `editor_*`, `poll_keyboard`,
//! `poll_tablet`, `on_click`), tách nguyên văn từ `termsrv_qemu.rs`.
//!
//! Nạp bằng `mod desktop_ui;` (chỉ `desktop_gpu`) ở crate root `termsrv_qemu/main.rs`; `use super::*`
//! lấy struct/hằng/import của root.
use super::*;

impl Desktop {
    /// Đẩy mọi sự kiện bàn phím đang chờ vào hàng đợi input của `termsrv`.
    /// KT-831: phím UI đi qua DesktopState để giữ marker UX; hành động destructive
    /// và select được route qua gateway (guest authority) để Audit/Policy/Upsert thống nhất.
    /// **`KT-840`** — xử lý một phím UI (tách khỏi `poll_keyboard` để click chuột dùng lại
    /// đúng đường Confirm gateway/local). `true` ⇔ phím đã bị UI nuốt (không gửi shell).
    fn handle_ui_key(&mut self, key: UiKey, counts: &[usize]) -> bool {
        let confirm_open = self.ui.confirm.is_some();
        let gateway_pending = self.gw.pending_confirm().is_some();
        // **`KT-866`** (`D-08`) — modal của phiếu gateway nhưng phiếu đã bị huỷ/hết hạn ⇒
        // đóng modal, nuốt phím; không chạy nhánh Confirm local (tránh xoá tệp ngoài ý muốn).
        if confirm_open && !gateway_pending && self.confirm_from_gateway {
            self.ui.confirm = None;
            self.confirm_from_gateway = false;
            return true;
        }
        // **`KT-842`** — phím tắt Editor/clipboard chỉ nuốt khi focus Files (cửa sổ Files
        // theo `files_window_id`, không hard-code index) và không ở modal.
        let files_focus = self.files_panel() == Some(self.ui.focus);
        let browser_cmd = !confirm_open
            && matches!(key, UiKey::Copy | UiKey::Paste | UiKey::Save | UiKey::Edit)
            && files_focus;
        // Cửa sổ 0 là Terminal (shell input): giữ đường shell; cửa sổ khác có mục thì UI nuốt.
        let intercepted = key == UiKey::Tab
            || confirm_open
            || browser_cmd
            || (self.ui.focus != 0
                && counts.get(self.ui.focus).copied().unwrap_or(0) > 0
                && key != UiKey::Esc);
        if !intercepted {
            return false;
        }
        // Case 1: gateway confirm pending (remote agent) => approve/reject via gateway.
        if gateway_pending && confirm_open {
            match key {
                UiKey::Enter => {
                    let (panel, index) = (
                        self.ui
                            .confirm
                            .map(|c| c.panel)
                            .unwrap_or_else(|| self.files_panel().unwrap_or(0)),
                        self.ui.confirm.map(|c| c.index).unwrap_or(0),
                    );
                    let ticket = self.gw.pending_confirm().map(|p| p.ticket).unwrap_or(0);
                    self.gw.confirm_approve();
                    self.ui.confirm = None;
                    self.confirm_from_gateway = false;
                    // **`KT-849`** — vẽ khung (dialog đã đóng) TRƯỚC marker harness chờ.
                    self.render_now();
                    uigw_line!("confirm=approved ticket={}", ticket);
                    uigw_line!(
                        "audit seq={} actor=local op=confirm decision=approved reason=- ticket={}",
                        self.gw.seq(),
                        ticket
                    );
                    term_line!(
                        "desktop: confirm=ok panel={} index={}",
                        self.panel_label(panel),
                        index
                    );
                    term_line!(
                        "desktop: audit confirm=approved panel={} index={}",
                        self.panel_label(panel),
                        index
                    );
                    // Ticket gateway có thể vừa xoá nút Files ⇒ clamp selection native.
                    self.sync_selection_from_gateway();
                    self.flush_gateway_out();
                }
                UiKey::Esc => {
                    let (panel, index) = (
                        self.ui
                            .confirm
                            .map(|c| c.panel)
                            .unwrap_or_else(|| self.files_panel().unwrap_or(0)),
                        self.ui.confirm.map(|c| c.index).unwrap_or(0),
                    );
                    let ticket = self.gw.pending_confirm().map(|p| p.ticket).unwrap_or(0);
                    self.gw.confirm_reject();
                    self.ui.confirm = None;
                    self.confirm_from_gateway = false;
                    // **`KT-849`** — vẽ khung (dialog đã đóng) TRƯỚC marker harness chờ.
                    self.render_now();
                    uigw_line!("confirm=rejected ticket={}", ticket);
                    uigw_line!(
                        "audit seq={} actor=local op=confirm decision=rejected reason=- ticket={}",
                        self.gw.seq(),
                        ticket
                    );
                    term_line!(
                        "desktop: confirm=cancel panel={} index={}",
                        self.panel_label(panel),
                        index
                    );
                    term_line!(
                        "desktop: audit confirm=rejected panel={} index={}",
                        self.panel_label(panel),
                        index
                    );
                    self.sync_selection_from_gateway();
                    self.flush_gateway_out();
                }
                _ => {
                    // modal: nuốt
                }
            }
            return true;
        }

        // **`KT-842`** — lệnh clipboard/Editor ở chế độ Browse (panel Files), không khi modal.
        if !confirm_open {
            match key {
                UiKey::Copy if self.files_panel() == Some(self.ui.focus) => {
                    self.editor_copy_action();
                    self.flush_gateway_out();
                    return true;
                }
                UiKey::Edit if self.files_panel() == Some(self.ui.focus) => {
                    self.editor_open_selected();
                    return true;
                }
                UiKey::Paste | UiKey::Save if self.files_panel() == Some(self.ui.focus) => {
                    return true;
                }
                _ => {}
            }
        }

        // Case 2: local UX state machine.
        if let Some(action) = self.ui.on_key(key, counts) {
            self.apply_ui_action(action);
        }
        true
    }

    /// **`KT-842`** — marker Editor kèm heap (đo 0 B tăng sau 10 lần mở/lưu bằng QEMU log).
    ///
    /// **`KT-849`** — Editor chỉ đánh dấu bẩn, vẽ thưa (xem `log_editor_open`).
    /// chỉ tới sau khi vẽ xong (không tràn 16 đệm `virtio-input`).
    fn log_editor_open(&mut self, ok: bool) {
        // **`KT-849`** — Editor không có harness chụp ảnh theo marker (chỉ `editor.sh`): chỉ
        // đánh dấu, vẽ thưa; không chặn 150–500 ms trong đường phím (10 chu kỳ QMP phải xong
        // trong TTL lease 15 s).
        self.mark_render_dirty();
        let (used, cap) = vifast_user_abi::heap::heap_stats();
        uigw_line!(
            "editor op=open ok={} path={} status={} heap={}/{}",
            ok as u8,
            self.gw.editor_path(),
            self.gw.editor_status(),
            used,
            cap
        );
        term_line!(
            "desktop: editor open ok={} path={} status={}",
            ok as u8,
            self.gw.editor_path(),
            self.gw.editor_status()
        );
    }

    fn editor_open_selected(&mut self) {
        // **`KT-880`** — mở Editor (đổi field) ⇒ huỷ preedit cũ trước khi đổi đích.
        self.ime_cancel();
        let files_sel = self
            .files_panel()
            .and_then(|p| self.ui.selected.get(p).copied())
            .unwrap_or(0);
        let node = self
            .gw
            .selected_file_node()
            .or_else(|| self.gw.find_file_index(files_sel));
        let ok = match node {
            Some(n) => self.gw.editor_open_node(n),
            None => false,
        };
        self.log_editor_open(ok);
    }

    fn editor_save_action(&mut self) {
        let ok = self.gw.editor_save();
        // **`KT-849`** — vẽ thưa (xem `log_editor_open`), không chặn đường phím.
        self.mark_render_dirty();
        let (used, cap) = vifast_user_abi::heap::heap_stats();
        uigw_line!(
            "editor op=save ok={} path={} len={} status={} heap={}/{}",
            ok as u8,
            self.gw.editor_path(),
            self.gw.editor_text().len(),
            self.gw.editor_status(),
            used,
            cap
        );
    }

    fn editor_copy_action(&mut self) {
        let src = if self.gw.editor_open() {
            "edit"
        } else {
            "file"
        };
        let ok = self.gw.editor_copy();
        self.mark_render_dirty();
        let (used, cap) = vifast_user_abi::heap::heap_stats();
        uigw_line!(
            "editor op=copy ok={} src={} len={} heap={}/{}",
            ok as u8,
            src,
            self.gw.clipboard_bytes().len(),
            used,
            cap
        );
    }

    fn editor_paste_action(&mut self) {
        let ok = self.gw.editor_paste();
        self.mark_render_dirty();
        let (used, cap) = vifast_user_abi::heap::heap_stats();
        uigw_line!(
            "editor op=paste ok={} len={} status={} heap={}/{}",
            ok as u8,
            self.gw.editor_text().len(),
            self.gw.editor_status(),
            used,
            cap
        );
    }

    /// **`KT-842`** — byte bàn phím khi Editor đang mở: gõ chữ/Enter/Backspace, `Alt+C`,
    /// `Alt+V`, `Ctrl+S`/`Alt+S`, `Esc` đóng; chuỗi escape khác (mũi tên) bị bỏ qua — **không**
    /// lọt xuống shell (nên `Ctrl+C` 0x03 cũng không tới shell khi đang sửa tệp).
    fn handle_editor_bytes(&mut self, bytes: &[u8]) {
        if bytes.len() >= 2 && bytes[0] == 0x1b {
            match bytes {
                [0x1b, b'c'] => self.editor_copy_action(),
                [0x1b, b'v'] => self.editor_paste_action(),
                [0x1b, b's'] => self.editor_save_action(),
                _ => {}
            }
            return;
        }
        match bytes {
            [0x1b] => {
                // **`KT-880`** — đóng Editor khi còn preedit ⇒ gỡ preedit khỏi buffer trước.
                self.ime_cancel();
                self.gw.editor_close();
                // **`KT-849`** — vẽ thưa, không chặn đường phím.
                self.mark_render_dirty();
                // **`KT-873`** — Editor dựng metadata trên SDK ⇒ `editor_close` phát delivery
                // (Label `editor`, khung COBS trong `out`). Đẩy khung đang chờ ra UART trước khi
                // đo heap để marker `editor op=close` ổn định giữa các chu kỳ (chỉ còn trạng
                // thái bền, không phụ thuộc số khung dồn từ các phím trước).
                if self.gw.has_out() {
                    self.gw.flush_out(|bytes| vifast_user_abi::put(bytes));
                    vifast_user_abi::put(b"\n");
                }
                let (used, cap) = vifast_user_abi::heap::heap_stats();
                uigw_line!(
                    "editor op=close path={} len={} heap={}/{}",
                    self.gw.editor_path(),
                    self.gw.editor_text().len(),
                    used,
                    cap
                );
            }
            [0x13] => self.editor_save_action(),
            [0x08] | [0x7f] => {
                self.gw.editor_backspace();
                // **`KT-849`** — không có marker ⇒ chỉ đánh dấu, vẽ thưa (không chặn giữa lúc gõ).
                self.mark_render_dirty();
            }
            _ => {
                self.gw.editor_insert_bytes(bytes);
                let status = self.gw.editor_status();
                if status == "full" || status == "truncated" {
                    self.mark_render_dirty();
                    let (used, cap) = vifast_user_abi::heap::heap_stats();
                    uigw_line!(
                        "editor op=input status={} len={} heap={}/{}",
                        status,
                        self.gw.editor_text().len(),
                        used,
                        cap
                    );
                } else {
                    // **`KT-849`** — gõ chữ không in marker: chỉ đánh dấu, gộp mọi ký tự của đợt
                    // gõ vào **một** lần vẽ thưa sau khi phím im — không vẽ 150–500 ms mỗi phím.
                    self.mark_render_dirty();
                }
            }
        }
    }

    /// **`KT-840`** — ghi log + thi hành một `UiAction` local (phím UI và click chuột dùng
    /// chung một đường: chọn/confirm File đi qua gateway, audit/Upsert thống nhất).
    fn apply_ui_action(&mut self, action: UiAction) {
        // **`KT-880`** — đổi focus/cửa sổ/modal ⇒ huỷ preedit IME (không commit).
        self.ime_cancel();
        // **`KT-849`** — vẽ khung trước marker `desktop: <event> …` mà harness chờ.
        self.render_now();
        let (event, panel, index) = action.log_fields();
        term_line!(
            "desktop: {} panel={} index={}",
            event,
            self.panel_label(panel),
            index
        );
        match action {
            UiAction::SelectionChanged { panel: p, index: i } => {
                if self.files_panel() == Some(p) {
                    if let Some(node) = self.gw.find_file_index(i) {
                        self.gw.select_file_node(node);
                    }
                    self.flush_gateway_out();
                }
            }
            UiAction::ConfirmAccepted { panel: p, index: i } => {
                // Local confirm accepted (no gateway pending ticket): execute via gateway.
                if self.files_panel() == Some(p) {
                    if let Some(node) = self.gw.find_file_index(i) {
                        // **`KT-873`** — thư mục: `open` đi vào thư mục con; tệp: xoá như cũ.
                        let is_dir = self
                            .gw
                            .tree()
                            .get(node)
                            .and_then(|n| n.label.as_deref())
                            .is_some_and(|label| label.ends_with('/'));
                        if is_dir {
                            self.gw.open_file_node(node);
                        } else {
                            self.gw.delete_file_node(node);
                        }
                    }
                    self.sync_selection_from_gateway();
                    self.flush_gateway_out();
                }
            }
            UiAction::FocusChanged { to, .. } if self.files_panel() == Some(to) => {
                let selected = self.ui.selected.get(to).copied().unwrap_or(0);
                if let Some(node) = self.gw.find_file_index(selected) {
                    self.gw.select_file_node(node);
                    self.sync_selection_from_gateway();
                }
                self.flush_gateway_out();
            }
            UiAction::ConfirmCancelled { .. }
            | UiAction::ConfirmOpened { .. }
            | UiAction::FocusChanged { .. } => {}
        }
    }

    pub(super) fn poll_keyboard(&mut self, srv: &mut TermSrv, input_bytes: &mut u64) {
        loop {
            match self.input.poll(&mut self.kbd_bus, &mut self.kbd_dma) {
                Poll::Event(event) => {
                    self.files_poll_defer = true;
                    // **`KT-849`** — hoạt động bàn phím đẩy lùi vẽ khung thưa.
                    self.render_activity = true;
                    // **`KT-880`** — IME native nhận phím thô TRƯỚC khi `TermIn` chuyển ASCII:
                    // phím compose/preedit/Backspace preedit/Alt+I bị nuốt; còn lại đi tiếp.
                    if self.ime_handle_event(event, srv, input_bytes) {
                        continue;
                    }
                    let _ = self.term_in.feed(event);
                    let mut buf = [0u8; 16];
                    let status = self.term_in.get(buf.len(), &mut buf);
                    let n = usize::try_from((status >> 8) & 0x00FF_FFFF)
                        .unwrap_or(0)
                        .min(buf.len());
                    if n == 0 {
                        continue;
                    }
                    // **`KT-842`** — modal Confirm nuốt mọi phím (chỉ Enter/Esc là UI key).
                    let modal = self.ui.confirm.is_some() || self.gw.pending_confirm().is_some();
                    if modal {
                        if let Some(key) = ui_key_from_bytes(&buf[..n]) {
                            let (counts, nwin) = self.window_counts();
                            // **`KT-849`** — `handle_ui_key` vẽ trước marker (nếu có); không vẽ
                            // đồng bộ sau mỗi phím.
                            let _ = self.handle_ui_key(key, &counts[..nwin]);
                        }
                        continue;
                    }
                    // **`KT-842`** — Editor đang mở: byte tới Editor (gõ/chèn/save/copy/paste/Esc),
                    // không đẩy xuống shell.
                    if self.gw.editor_open() {
                        self.handle_editor_bytes(&buf[..n]);
                        continue;
                    }
                    // **`KT-873`** — prompt nhập tên (tạo tệp/thư mục/đổi tên) đang mở: mọi phím
                    // vào prompt; Enter gửi action gateway (policy/audit), Esc huỷ.
                    if self.gw.file_prompt_active() {
                        match self.gw.file_prompt_key(&buf[..n]) {
                            PromptOutcome::Pending => {}
                            PromptOutcome::Cancel => {
                                term_line!("desktop: prompt cancel");
                            }
                            PromptOutcome::Submit { op, ok } => {
                                // marker: tên lệnh + kết quả audit; không in tên tệp (đã có trong
                                // audit summary nếu là save; tạo/đổi tên chỉ tên action).
                                term_line!("desktop: prompt submit op={} ok={}", op, ok as u8);
                            }
                        }
                        self.mark_render_dirty();
                        continue;
                    }
                    // **`KT-873`** — phím Files (focus Files, không modal): `Alt+N` tạo tệp,
                    // `Alt+M` tạo thư mục, `Alt+W` đổi tên mục đang chọn, `Alt+U` lên thư mục
                    // cha. Đều đi qua gateway Local (lease/policy/audit); không bypass quyền.
                    if self.files_panel() == Some(self.ui.focus) && self.ui.confirm.is_none() {
                        let prompt = match &buf[..n] {
                            [0x1b, b'n'] => Some(PromptKind::CreateFile),
                            [0x1b, b'm'] => Some(PromptKind::CreateDir),
                            [0x1b, b'w'] => Some(PromptKind::Rename),
                            _ => None,
                        };
                        if let Some(kind) = prompt {
                            let ok = self.gw.file_prompt_begin(kind);
                            if ok {
                                self.mark_render_dirty();
                                term_line!("desktop: prompt begin kind={} ok=1", kind.name());
                            }
                            continue;
                        }
                        if &buf[..n] == [0x1b, b'u'] {
                            let ok = self.gw.files_up_action();
                            self.mark_render_dirty();
                            term_line!(
                                "desktop: files op=up ok={} cwd={}",
                                ok as u8,
                                self.gw.files_cwd()
                            );
                            continue;
                        }
                    }
                    // **`KT-865`** — pairing chỉ Local (native): Alt+P mint Agent, Alt+T mint
                    // Remote-ro ngắn hạn, Alt+R thu hồi tất cả. Không nhận từ mạng/query.
                    if self.handle_pair_key(&buf[..n]) {
                        continue;
                    }
                    // **`KT-880b`** — `TextField` trong cây đang focus: phím thô đã qua IME ở trên;
                    // byte ASCII/Backspace còn lại sửa giá trị node (không xuống shell); Tab/Esc
                    // vẫn đi đường `handle_ui_key` để đổi cửa sổ/huỷ preedit.
                    if self.ime_field_kind() == vifast_ui_proto::FieldKind::Text {
                        if let Some(key) = ui_key_from_bytes(&buf[..n]) {
                            let (counts, nwin) = self.window_counts();
                            if self.handle_ui_key(key, &counts[..nwin]) {
                                continue;
                            }
                        }
                        self.ime_text_field_bytes(&buf[..n]);
                        continue;
                    }
                    if let Some(key) = ui_key_from_bytes(&buf[..n]) {
                        let (counts, nwin) = self.window_counts();
                        if self.handle_ui_key(key, &counts[..nwin]) {
                            // **`KT-849`** — phím UI đổi trạng thái đã vẽ trong `apply_ui_action`
                            // (trước marker) hoặc đánh dấu vẽ thưa.
                            continue;
                        }
                    }
                    let accepted = srv.push_input(&buf[..n]);
                    *input_bytes += accepted as u64;
                }
                Poll::NoInput => break,
            }
        }
    }

    /// **`KT-840`** — vét sự kiện tablet: `PointerState` scale `ABS` → pixel, cập nhật con trỏ;
    /// click trái ⇒ [`Desktop::on_click`] (hit-test theo hình học `render_desktop_static`). Vẽ
    /// lại khung khi có di chuyển/click (tối đa một lần mỗi vòng poll).
    pub(super) fn poll_tablet(&mut self) {
        let Some(mut tablet) = self.tablet.take() else {
            return;
        };
        let mut moved = false;
        let mut click = None;
        loop {
            match tablet.input.poll(&mut tablet.bus, &mut tablet.dma) {
                Poll::Event(event) => {
                    if let Some(pointer_event) = tablet.pointer.feed(event) {
                        match pointer_event {
                            PointerEvent::Move { x, y } => {
                                self.ui.pointer = Some((x, y));
                                moved = true;
                                self.render_activity = true;
                            }
                            PointerEvent::Left { pressed: true } => {
                                click = Some(tablet.pointer.position());
                                moved = true;
                                self.render_activity = true;
                            }
                            PointerEvent::Left { pressed: false } => {}
                        }
                    }
                }
                Poll::NoInput => break,
            }
        }
        self.tablet = Some(tablet);
        if let Some((x, y)) = click {
            self.on_click(x, y);
        } else if moved {
            // **`KT-849`** — di chuột: chỉ đánh dấu, vẽ thưa (không chặn giữa lúc bàn phím gõ).
            self.render_dirty = true;
        }
    }

    /// **`KT-840`** — một cú click chuột tại `(x, y)` pixel: hit-test rồi thi hành **cùng**
    /// đường phím UI (`apply_ui_action`/`handle_ui_key`): panel → đổi focus; mục → chọn; nửa
    /// trái/phải dialog Confirm → OK/Cancel (kể cả ticket gateway đang chờ).
    fn on_click(&mut self, x: u16, y: u16) {
        self.ui.pointer = Some((x, y));
        // **`KT-849`** — con trỏ đổi ⇒ khung bẩn; hành động bên dưới vẽ trước marker của nó
        // (`apply_ui_action`/`handle_ui_key`) hoặc để vẽ thưa nếu chỉ đổi con trỏ.
        self.mark_render_dirty();
        let (counts, nwin) = self.window_counts();
        let editor = if self.gw.editor_open() {
            Some(EditorPane {
                path: self.gw.editor_path(),
                text: self.gw.editor_text(),
                dirty: self.gw.editor_dirty(),
                status: self.gw.editor_status(),
            })
        } else {
            None
        };
        let hit = {
            let nodes = TreeNodes(self.gw.tree());
            hit_test(
                FB_WIDTH as usize,
                FB_HEIGHT as usize,
                &nodes,
                &self.ui,
                x,
                y,
                editor.as_ref(),
            )
        };
        term_line!(
            "desktop: click x={} y={} hit={}",
            x,
            y,
            match hit {
                Some(UiHit::Panel { panel }) | Some(UiHit::Item { panel, .. }) => {
                    self.panel_label(panel)
                }
                Some(UiHit::ConfirmAccept) => "confirm-ok",
                Some(UiHit::ConfirmCancel) => "confirm-cancel",
                None => "none",
            }
        );
        match hit {
            Some(UiHit::ConfirmAccept) => {
                let _ = self.handle_ui_key(UiKey::Enter, &counts[..nwin]);
            }
            Some(UiHit::ConfirmCancel) => {
                let _ = self.handle_ui_key(UiKey::Esc, &counts[..nwin]);
            }
            Some(UiHit::Panel { panel }) => {
                if self.ui.confirm.is_none() && self.ui.focus != panel {
                    let from = self.ui.focus;
                    self.ui.focus = panel;
                    self.apply_ui_action(UiAction::FocusChanged { from, to: panel });
                }
            }
            Some(UiHit::Item { panel, index }) => {
                let count = counts.get(panel).copied().unwrap_or(0);
                if self.ui.confirm.is_none() && index < count {
                    // Đặt selection trước để FocusChanged (gateway `select_file_node`) chọn đúng nút.
                    if let Some(slot) = self.ui.selected.get_mut(panel) {
                        *slot = index;
                    }
                    let from = self.ui.focus;
                    if from != panel {
                        self.ui.focus = panel;
                        self.apply_ui_action(UiAction::FocusChanged { from, to: panel });
                    }
                    if self.files_panel() == Some(panel) {
                        self.apply_ui_action(UiAction::SelectionChanged { panel, index });
                    } else {
                        // **`KT-849`** — marker trực tiếp (không qua `apply_ui_action`): vẽ trước.
                        self.render_now();
                        term_line!(
                            "desktop: select panel={} index={}",
                            self.panel_label(panel),
                            index
                        );
                    }
                }
            }
            None => {}
        }
    }
}
