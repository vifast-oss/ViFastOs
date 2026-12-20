// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-880`** — nối IME native (`vifast_uigw_guest::ime`) vào Terminal/Editor của
//! `termsrv_desktop`: phím thô (`EV_KEY`) → preedit (không vào cây/`seq`/audit) → commit tới
//! shell (Terminal) hoặc buffer Editor (replace theo từng ký tự, cursor = cuối buffer).
//!
//! * Toggle: `Alt+I` vòng `Off → Telex → VNI → Off` (không đụng `Alt+P/T/O/R`/pairing).
//! * Field gating: Editor đang mở ⇒ `Editor`; focus cửa sổ 0 (Terminal) ⇒ `Terminal`;
//!   còn lại (Files/Processes/Text/Confirm) ⇒ `None` — Password/URL/Number không có UI native
//!   trong v0.1, hợp đồng gating chứng minh ở `ImeService` + host test.
//! * Huỷ preedit (không commit) khi mất field/đổi cửa sổ/đóng Editor/tắt toggle/Ctrl/Alt/Esc/Tab.
//! * Log chỉ số (`len`/`heap`), **không** nội dung phím/preedit; preedit Terminal hiển thị ở
//!   status bar, preedit Editor nằm trong buffer (được thay bằng replace rồi commit/khôi phục).
//! * **`KT-880b`** — `TextField` trong cây (cửa sổ `Text` hoặc app subtree): field kind `Text`
//!   khi cửa sổ đang focus có node `Role::TextField`; commit/Backspace/ASCII ghi giá trị node
//!   qua gateway `SetValue` (`GuestDesktop::set_text_field_value`, lease/policy/audit/Upsert);
//!   preedit hiển thị native qua `FieldView`, **không** vào cây/`seq`/audit; marker `ime-tf:`
//!   chỉ có số (`len`/`total`/`dseq`/`daudit`/`heap`).
// **`KT-872`** — ảnh rig `app-rig-kt872*` (app mẫu + bridge) chạy với heap `termsrv` 64 KiB
// sát trần: `ImeState` inline (~160 B) làm lệch free-list khiến lần relaunch thứ 2 không còn
// khối 2304 B liền (đo trên merge KT-880+KT-872: alloc fail used=43088/65536). Ảnh rig đó
// dùng stub ZST (Desktop giữ nguyên kích thước như nhánh KT-872) và không có IME; ảnh sản phẩm,
// `app-rig` và harness `kt880-ime.sh` vẫn dùng IME thật. Nợ: đo/giảm heap để ảnh gộp có cả hai.
use super::*;

#[cfg(not(app_rig_kt872))]
use alloc::string::String;

use vifast_ui_proto::{FieldKind, ImeMode};
#[cfg(not(app_rig_kt872))]
use vifast_ui_proto::{KeyCode, KeyPhase, NodeId, Value};
#[cfg(not(app_rig_kt872))]
use vifast_uigw_guest::ime::{ImeService, ViFastKeyEngine};

/// Trạng thái IME native thường trú của `Desktop`.
#[cfg(not(app_rig_kt872))]
pub(super) struct ImeState {
    /// Service compose (engine ViFastKey vendored qua port `ImeEngine` của gateway-core).
    pub(super) service: ImeService<ViFastKeyEngine>,
    /// Phần preedit Editor đang nằm trong buffer (đã thay bằng replace); rỗng nếu không có.
    pub(super) editor_display: String,
    /// `len` preedit đã in marker gần nhất (chỉ in khi đổi).
    pub(super) logged_preedit_len: usize,
}

#[cfg(not(app_rig_kt872))]
impl ImeState {
    pub(super) fn new() -> Self {
        Self {
            service: ImeService::new(ViFastKeyEngine),
            editor_display: String::new(),
            logged_preedit_len: 0,
        }
    }
}

/// **`KT-880b`** — tìm node `Role::TextField` con của cửa sổ (đệ quy tối đa vài tầng Group/List;
/// không hard-code tên cửa sổ).
#[cfg(not(app_rig_kt872))]
fn find_text_field(nodes: &TreeNodes<'_>, id: NodeId, depth: u8) -> Option<NodeId> {
    let n = nodes.get_node(id)?;
    for &c in &n.children {
        let Some(child) = nodes.get_node(c) else {
            continue;
        };
        if child.role == vifast_ui_proto::Role::TextField {
            return Some(c);
        }
        if depth > 0 {
            if let Some(found) = find_text_field(nodes, c, depth - 1) {
                return Some(found);
            }
        }
    }
    None
}

fn mode_name(mode: ImeMode) -> &'static str {
    match mode {
        ImeMode::Off => "off",
        ImeMode::Telex => "telex",
        ImeMode::Vni => "vni",
    }
}

/// Khoảng khác nhau giữa preedit cũ (đang nằm trong buffer Editor) và preedit mới: trả
/// `(số ký tự cần pop ở cuối buffer, byte index bắt đầu phần chèn trong `new`)`.
fn preedit_diff(old: &str, new: &str) -> (usize, usize) {
    let mut old_it = old.char_indices().peekable();
    let mut new_it = new.char_indices().peekable();
    loop {
        match (old_it.peek(), new_it.peek()) {
            (Some((_, a)), Some((_, b))) if a == b => {
                let _ = old_it.next();
                let _ = new_it.next();
            }
            (_, new_peek) => {
                let delete = old_it.count();
                let insert_at = new_peek.map(|(idx, _)| *idx).unwrap_or(new.len());
                return (delete, insert_at);
            }
        }
    }
}

#[cfg(not(app_rig_kt872))]
impl Desktop {
    /// Mode hiển thị ở status bar (view; stub `app-rig-kt872` trả `Off`).
    pub(super) fn ime_mode_view(&self) -> ImeMode {
        self.ime.service.mode()
    }

    /// Preedit hiển thị (rỗng khi không compose; stub trả rỗng).
    pub(super) fn ime_preedit_view(&self) -> &str {
        self.ime.service.preedit()
    }

    /// Field kind hiện tại cho IME (modal Confirm ⇒ `None`; Editor mở ⇒ `Editor`; focus cửa sổ
    /// 0 ⇒ `Terminal`; cửa sổ focus có `TextField` (`**KT-880b**`) ⇒ `Text`; còn lại ⇒ `None`).
    pub(super) fn ime_field_kind(&self) -> FieldKind {
        if self.ui.confirm.is_some() || self.gw.pending_confirm().is_some() {
            FieldKind::None
        } else if self.gw.editor_open() {
            FieldKind::Editor
        } else if self.ui.focus == 0 {
            FieldKind::Terminal
        } else if self.focused_text_field().is_some() {
            FieldKind::Text
        } else {
            FieldKind::None
        }
    }

    /// Node `Role::TextField` trong cửa sổ đang focus (theo cây, không hard-code nhãn); stub
    /// `app-rig-kt872` trả `None` (xem ghi chú đầu tệp).
    #[cfg(not(app_rig_kt872))]
    pub(super) fn focused_text_field(&self) -> Option<NodeId> {
        let nodes = TreeNodes(self.gw.tree());
        let win = nodes.window_at(self.ui.focus)?;
        find_text_field(&nodes, win.id, 3)
    }

    /// Giá trị hiện tại của node TextField (chỉ đọc `Value::Text`).
    #[cfg(not(app_rig_kt872))]
    fn text_field_value(&self, node: NodeId) -> Option<String> {
        match &self.gw.tree().get(node)?.value {
            Value::Text(t) => Some(t.clone()),
            _ => None,
        }
    }

    /// Ghi giá trị mới cho node TextField qua gateway (`SetValue` local write) + marker chỉ số.
    #[cfg(not(app_rig_kt872))]
    fn ime_text_field_store(&mut self, node: NodeId, new_value: String, kind: &str, len: usize) {
        let seq0 = self.gw.seq();
        let audit0 = self.gw.audit_len();
        let ok = self.gw.set_text_field_value(node, &new_value);
        let (used, cap) = vifast_user_abi::heap::heap_stats();
        term_line!(
            "ime-tf: {} len={} total={} ok={} dseq={} daudit={} heap={}/{}",
            kind,
            len,
            new_value.len(),
            ok as u8,
            self.gw.seq().saturating_sub(seq0),
            self.gw.audit_len().saturating_sub(audit0),
            used,
            cap
        );
        if ok {
            self.mark_render_dirty();
        }
    }

    /// **`KT-880b`** — commit text đã chốt vào `TextField` node (append ở cuối giá trị, biên
    /// `MAX_INPUT_TEXT_BYTES`; quá dài ⇒ không ghi, có marker `full`).
    pub(super) fn ime_text_field_commit(&mut self, text: &str) {
        let Some(node) = self.focused_text_field() else {
            return;
        };
        let Some(mut value) = self.text_field_value(node) else {
            return;
        };
        if value.len() + text.len() > vifast_ui_proto::MAX_INPUT_TEXT_BYTES {
            let (used, cap) = vifast_user_abi::heap::heap_stats();
            term_line!(
                "ime-tf: full total={} add={} heap={}/{}",
                value.len(),
                text.len(),
                used,
                cap
            );
            return;
        }
        value.push_str(text);
        self.ime_text_field_store(node, value, "commit", text.len());
    }

    /// **`KT-880b`** — byte ASCII/Backspace đi qua `ImeService` (mode Off hoặc ký tự ranh giới):
    /// in được `0x20..=0x7e` chèn vào cuối giá trị; `0x08` xoá `char` cuối; byte khác bỏ qua.
    #[cfg(not(app_rig_kt872))]
    pub(super) fn ime_text_field_bytes(&mut self, bytes: &[u8]) {
        let Some(node) = self.focused_text_field() else {
            return;
        };
        let Some(mut value) = self.text_field_value(node) else {
            return;
        };
        let mut add = 0usize;
        let mut del = 0usize;
        for &b in bytes {
            if b == 0x08 {
                if value.pop().is_some() {
                    del += 1;
                }
            } else if (0x20..=0x7e).contains(&b)
                && value.len() + 1 <= vifast_ui_proto::MAX_INPUT_TEXT_BYTES
            {
                value.push(b as char);
                add += 1;
            }
        }
        if add > 0 || del > 0 {
            self.ime_text_field_store(node, value, "edit", add + del);
        }
    }

    /// Thay phần preedit đang nằm cuối buffer Editor bằng `new` (pop + chèn; 0 cấp phát ngoài
    /// `editor_display`). `new` rỗng ⇒ xoá preedit (cancel).
    fn ime_editor_apply(&mut self, new: &str) {
        let (delete, insert_at) = preedit_diff(&self.ime.editor_display, new);
        for _ in 0..delete {
            // KT-880 fix: preedit không phát metadata cây/seq trong cùng lời gọi IME.
            self.gw.editor_backspace_quiet();
        }
        if insert_at < new.len() {
            self.gw
                .editor_insert_bytes_quiet(new[insert_at..].as_bytes());
        }
        self.ime.editor_display.clear();
        self.ime.editor_display.push_str(new);
    }

    /// Đồng bộ preedit hiện tại vào buffer Editor (nếu Editor đang mở).
    fn ime_sync_editor(&mut self) {
        if !self.gw.editor_open() {
            self.ime.editor_display.clear();
            return;
        }
        let new = String::from(self.ime.service.preedit());
        if new == self.ime.editor_display {
            return;
        }
        self.ime_editor_apply(&new);
    }

    /// Huỷ preedit (mất focus/đổi cửa sổ/đóng Editor/tắt toggle); không commit. Gỡ preedit khỏi
    /// buffer Editor (nếu có) và in marker `ime: cancel` (không nội dung).
    pub(super) fn ime_cancel(&mut self) {
        let seq0 = self.gw.seq();
        let audit0 = self.gw.audit_len();
        let had = self.ime.service.cancel();
        self.ime_sync_editor();
        self.ime.logged_preedit_len = 0;
        if had {
            let (used, cap) = vifast_user_abi::heap::heap_stats();
            term_line!(
                "ime: cancel dseq={} daudit={} heap={}/{}",
                self.gw.seq().saturating_sub(seq0),
                self.gw.audit_len().saturating_sub(audit0),
                used,
                cap
            );
            self.mark_render_dirty();
        }
    }

    /// Nuốt một `InputEvent` thô nếu IME xử lý (compose/toggle/Backspace preedit); trả `true`
    /// ⇔ không được đưa tiếp vào `term_in`/UI. Commit Terminal đi thẳng `srv.push_input` (PTY).
    pub(super) fn ime_handle_event(
        &mut self,
        event: vifast_virtio::input::InputEvent,
        srv: &mut TermSrv,
        input_bytes: &mut u64,
    ) -> bool {
        if event.event_type != vifast_virtio::input::EV_KEY {
            return false;
        }
        // Vế chứng minh "preedit không vào cây/seq/audit": đo trước/sau **trong cùng một
        // lời gọi** (đơn luồng) — mọi thay đổi seq/audit quanh đây là của vòng poll khác.
        let seq0 = self.gw.seq();
        let audit0 = self.gw.audit_len();
        let field = self.ime_field_kind();
        if self.ime.service.set_field(field) {
            self.ime_sync_editor();
        }
        let phase = match event.value {
            0 => KeyPhase::Release,
            1 => KeyPhase::Press,
            _ => KeyPhase::Repeat,
        };
        let before_mode = self.ime.service.mode();
        let decision = self.ime.service.on_key(KeyCode(event.code), phase);
        let after_mode = self.ime.service.mode();
        if let Some(text) = self.ime.service.take_commit() {
            if self.gw.editor_open() {
                // Commit thay preedit trong buffer Editor rồi thành nội dung đã chốt.
                self.ime_editor_apply(&text);
                self.ime.editor_display.clear();
            } else if field == FieldKind::Terminal {
                let accepted = srv.push_input(text.as_bytes());
                *input_bytes += accepted as u64;
            } else if field == FieldKind::Text {
                // **`KT-880b`** — TextField trong cây: ghi giá trị node qua gateway `SetValue`.
                self.ime_text_field_commit(&text);
            }
            let (used, cap) = vifast_user_abi::heap::heap_stats();
            term_line!(
                "ime: commit len={} dseq={} daudit={} heap={}/{}",
                text.len(),
                self.gw.seq().saturating_sub(seq0),
                self.gw.audit_len().saturating_sub(audit0),
                used,
                cap
            );
        }
        if let Some((start, end, text)) = self.ime.service.take_replace() {
            // Adapter ViFastKey chỉ phát Preedit/finish; nhánh này để trọn hợp đồng port.
            let (used, cap) = vifast_user_abi::heap::heap_stats();
            term_line!(
                "ime: replace start={} end={} len={} dseq={} daudit={} heap={}/{}",
                start,
                end,
                text.len(),
                self.gw.seq().saturating_sub(seq0),
                self.gw.audit_len().saturating_sub(audit0),
                used,
                cap
            );
        }
        if self.gw.editor_open() {
            self.ime_sync_editor();
        }
        if after_mode != before_mode {
            let (used, cap) = vifast_user_abi::heap::heap_stats();
            term_line!(
                "ime: mode={} dseq={} daudit={} heap={}/{}",
                mode_name(after_mode),
                self.gw.seq().saturating_sub(seq0),
                self.gw.audit_len().saturating_sub(audit0),
                used,
                cap
            );
            self.mark_render_dirty();
        }
        let plen = self.ime.service.preedit().len();
        if plen != self.ime.logged_preedit_len {
            self.ime.logged_preedit_len = plen;
            let (used, cap) = vifast_user_abi::heap::heap_stats();
            term_line!(
                "ime: preedit len={} dseq={} daudit={} heap={}/{}",
                plen,
                self.gw.seq().saturating_sub(seq0),
                self.gw.audit_len().saturating_sub(audit0),
                used,
                cap
            );
            self.mark_render_dirty();
        }
        // KT-880 fix: đồng bộ metadata Editor SAU khi marker `ime:` đã đo dseq/daudit (preedit/
        // commit/cancel không được làm đổi seq/audit trong cùng lời gọi xử lý phím).
        if self.gw.editor_open() {
            self.gw.sync_editor_meta_now();
        }
        if !decision.pass {
            return true;
        }
        false
    }
}

// ---- stub cho ảnh `app-rig-kt872*` (ZST, 0 hành vi IME; xem ghi chú đầu tệp) ----
#[cfg(app_rig_kt872)]
pub(super) struct ImeState;

#[cfg(app_rig_kt872)]
impl ImeState {
    pub(super) fn new() -> Self {
        Self
    }
}

#[cfg(app_rig_kt872)]
impl Desktop {
    pub(super) fn ime_field_kind(&self) -> FieldKind {
        FieldKind::None
    }

    pub(super) fn focused_text_field(&self) -> Option<u32> {
        None
    }

    pub(super) fn ime_text_field_bytes(&mut self, _bytes: &[u8]) {}

    pub(super) fn ime_mode_view(&self) -> ImeMode {
        ImeMode::Off
    }

    pub(super) fn ime_preedit_view(&self) -> &'static str {
        ""
    }

    pub(super) fn ime_cancel(&mut self) {}

    pub(super) fn ime_handle_event(
        &mut self,
        _event: vifast_virtio::input::InputEvent,
        _srv: &mut TermSrv,
        _input_bytes: &mut u64,
    ) -> bool {
        false
    }
}
