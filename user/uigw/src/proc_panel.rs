// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-884`** — nguồn **process thật** cho panel Processes: giải mã `PS_REPLY` (bảng TCB
//! kernel trả cho `PS_REQ`, cùng bố cục shell `ps` đọc — **không** parse console), định dạng
//! nhãn `pid=… state=…`, và refresh panel trên `GuestDesktop` (cây Gateway: Web/remote nhận
//! `Upsert`/`Remove`, Native đọc cùng cây).
//!
//! # Vì sao ở user-space (`vifast-uigw-guest`) chứ không ở kernel/`spec/`
//!
//! Kernel đã có sẵn nguồn sự thật: `Machine::tcb_state` → `PS_REPLY` (4 word × 2 ô = 8 mục,
//! `(id << 5) | (state << 1) | suspended`). Bài này **không** thêm loại message/syscall/`.vidl`
//! nào; termsrv gửi `PS_REQ_TERM` (nhãn nội bộ ảnh) vào cap `ep::PS` được kernel copy và nhận
//! `PS_REPLY` trên endpoint reply riêng của termsrv (xem `proc_termsrv.rs`). Phần giải mã/
//! định dạng/refresh là logic thuần, host-test được ở đây.
//!
//! # Biên bộ nhớ
//!
//! - Tối đa [`PS_PANEL_MAX`] = **8** mục (đúng số ô `PS_REPLY` hiện có — **không** nới
//!   `MAX_PROCS`/hằng nào). `n` lớn hơn bị kẹp còn 8.
//! - `refresh_processes` chỉ mutation khi nhãn hoặc số mục đổi; cùng dữ liệu ⇒ 0 cấp phát/
//!   0 `seq`/0 khung. State đổi ⇒ `update_node` tại chỗ (giữ `NodeId`), không thêm node.
//! - Không giữ `Vec`/buffer process riêng: nhãn định dạng vào bộ đệm stack 48 B.

use alloc::string::String;

use vifast_gateway_core::store::TreeStore;
use vifast_ui_proto::{NodeId, Role, Value};

use crate::{DesktopBackend, GuestDesktop};

/// Số ô tối đa của một `PS_REPLY` 4 word × 2 ô 16-bit = **8** (cùng trần kernel/shell).
/// Đây là biên của **dữ liệu nguồn**, không phải hằng cấu hình được nới.
pub const PS_PANEL_MAX: usize = 8;

/// Cỡ bộ đệm stack cho một nhãn process (`pid=` + up to 10 digits + ` state=` + tên dài nhất
/// 20 B + ` suspended` = 42 B; 48 B dư).
pub const PROC_LABEL_BUF: usize = 48;

/// Một mục process thật đọc từ `PS_REPLY` (không chứa tên/đường dẫn — kernel không có).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ProcEntry {
    /// `ObjId` của TCB (cũng là `pid` shell `ps` in).
    pub pid: u32,
    /// Chỉ số `TcbState` (0..=10, xem [`proc_state_name`]).
    pub state: u8,
    /// Cờ `Tcb.suspended`.
    pub suspended: bool,
}

impl ProcEntry {
    /// Mục rỗng (ô 0 của `PS_REPLY` — không phải process).
    pub const EMPTY: Self = Self {
        pid: 0,
        state: 0,
        suspended: false,
    };
}

/// Tên trạng thái TCB — **cùng bảng** với `shell::state_name` (một ngữ nghĩa, hai chỗ đọc
/// cùng một chỉ số kernel).
pub fn proc_state_name(state: u8) -> &'static str {
    match state {
        0 => "Inactive",
        1 => "Ready",
        2 => "Running",
        3 => "BlockedOnSend",
        4 => "BlockedOnRecv",
        5 => "BlockedOnReply",
        6 => "BlockedOnNotification",
        7 => "BlockedOnAddress",
        8 => "Sleeping",
        9 => "Stopping",
        10 => "Dead",
        _ => "Unknown",
    }
}

/// Giải mã 4 word `PS_REPLY`: mỗi word hai ô 16-bit `(pid << 5) | (state << 1) | suspended`
/// (đúng `proc_spawn_pool::ps_words` phía kernel). Bỏ ô 0; trả `(mục, số mục)`.
pub fn decode_ps_reply(words: &[u64; 4]) -> ([ProcEntry; PS_PANEL_MAX], usize) {
    let mut out = [ProcEntry::EMPTY; PS_PANEL_MAX];
    let mut n = 0usize;
    for word in words {
        for half in 0..2 {
            let raw = if half == 0 { word & 0xFFFF } else { word >> 16 };
            if raw == 0 {
                continue;
            }
            if n == PS_PANEL_MAX {
                return (out, n);
            }
            out[n] = ProcEntry {
                pid: (raw >> 5) as u32,
                state: ((raw >> 1) & 0x0F) as u8,
                suspended: raw & 1 != 0,
            };
            n += 1;
        }
    }
    (out, n)
}

fn push_bytes(buf: &mut [u8; PROC_LABEL_BUF], at: usize, src: &[u8]) -> usize {
    let room = buf.len().saturating_sub(at);
    let n = src.len().min(room);
    buf[at..at + n].copy_from_slice(&src[..n]);
    n
}

fn push_u32(buf: &mut [u8; PROC_LABEL_BUF], at: usize, mut value: u32) -> usize {
    let mut digits = [0u8; 10];
    let mut i = digits.len();
    if value == 0 {
        i -= 1;
        digits[i] = b'0';
    }
    while value > 0 {
        i -= 1;
        digits[i] = b'0' + (value % 10) as u8;
        value /= 10;
    }
    push_bytes(buf, at, &digits[i..])
}

/// Nhãn hiển thị cho một mục process (`pid=<pid> state=<Tên>[ suspended]`), 0 cấp phát.
/// Bộ đệm quá nhỏ ⇒ cắt ở biên (không panic).
pub fn format_proc_label<'a>(entry: &ProcEntry, buf: &'a mut [u8; PROC_LABEL_BUF]) -> &'a str {
    let mut len = 0usize;
    len += push_bytes(buf, len, b"pid=");
    len += push_u32(buf, len, entry.pid);
    len += push_bytes(buf, len, b" state=");
    len += push_bytes(buf, len, proc_state_name(entry.state).as_bytes());
    if entry.suspended {
        len += push_bytes(buf, len, b" suspended");
    }
    core::str::from_utf8(&buf[..len]).unwrap_or("")
}

impl DesktopBackend {
    /// **`KT-884`** — dựng lại các mục con của Window Processes từ `entries[..n]` (kẹp
    /// `PS_PANEL_MAX`). Chỉ sửa cây khi nhãn/số mục đổi:
    /// * mục chung: `update_node` nhãn tại chỗ (giữ `NodeId` cho Native/Web);
    /// * mục thừa: `remove_subtree` (free-list thu hồi — không rò theo thời gian);
    /// * mục thiếu: `add_node` (tối đa 8 node).
    /// Trả `true` nếu cây đổi.
    pub(crate) fn refresh_processes(
        &mut self,
        tree: &mut TreeStore,
        entries: &[ProcEntry; PS_PANEL_MAX],
        n: usize,
    ) -> bool {
        let window = self.processes_window_id();
        let n = n.min(PS_PANEL_MAX);
        let mut existing = [0u32; PS_PANEL_MAX];
        let mut have = 0usize;
        {
            let Some(win) = tree.get(window) else {
                return false;
            };
            for &cid in &win.children {
                if have == PS_PANEL_MAX {
                    break;
                }
                if tree
                    .get(cid)
                    .map(|node| node.role == Role::ListItem)
                    .unwrap_or(false)
                {
                    existing[have] = cid;
                    have += 1;
                }
            }
        }
        let mut changed = false;
        let common = have.min(n);
        for (i, &id) in existing.iter().enumerate().take(common) {
            let mut buf = [0u8; PROC_LABEL_BUF];
            let label = format_proc_label(&entries[i], &mut buf);
            let same = tree
                .get(id)
                .and_then(|node| node.label.as_deref())
                .map(|current| current == label)
                .unwrap_or(false);
            if !same {
                // Nhãn mới cấp phát một `String`; nhãn cũ được free-list thu hồi (KT-862).
                let label = String::from(label);
                if tree.update_node(id, |node| node.label = Some(label)) {
                    changed = true;
                }
            }
        }
        for i in (common..have).rev() {
            if tree.remove_subtree(existing[i]) {
                changed = true;
            }
        }
        for entry in entries.iter().take(n).skip(common) {
            let mut buf = [0u8; PROC_LABEL_BUF];
            let label = format_proc_label(entry, &mut buf);
            if tree
                .add_node(window, Role::ListItem, Some(label), Value::None, &[])
                .is_some()
            {
                changed = true;
            }
        }
        changed
    }
}

impl GuestDesktop {
    /// Số mục process hiện có trong panel Processes — **không clone Node**.
    pub fn process_count(&self) -> usize {
        let window = self.gw.backend().processes_window_id();
        let Some(win) = self.gw.tree().get(window) else {
            return 0;
        };
        win.children
            .iter()
            .filter(|&&cid| {
                self.gw
                    .tree()
                    .get(cid)
                    .map(|node| node.role == Role::ListItem)
                    .unwrap_or(false)
            })
            .count()
    }

    /// `NodeId` của mục process thứ `index` — **không clone Node**.
    pub fn process_node(&self, index: usize) -> Option<NodeId> {
        let window = self.gw.backend().processes_window_id();
        let win = self.gw.tree().get(window)?;
        let mut seen = 0usize;
        for &cid in &win.children {
            if let Some(node) = self.gw.tree().get(cid) {
                if node.role == Role::ListItem {
                    if seen == index {
                        return Some(cid);
                    }
                    seen += 1;
                }
            }
        }
        None
    }

    /// Nhãn của mục process thứ `index` (vd `pid=49 state=BlockedOnRecv`) — đọc thẳng cây.
    pub fn process_label(&self, index: usize) -> Option<&str> {
        let id = self.process_node(index)?;
        self.gw.tree().get(id)?.label.as_deref()
    }

    /// **`KT-884`** — một lượt refresh Processes từ mục `PS_REPLY` thật: backend so nhãn và
    /// chỉ sửa cây khi đổi; `capture_deliveries` phát `Upsert`/`Remove` cho remote/WS (Web và
    /// Native đọc **cùng** cây). Trả `true` khi cây đổi.
    pub fn refresh_processes(&mut self, entries: &[ProcEntry; PS_PANEL_MAX], n: usize) -> bool {
        let mut changed = false;
        let deliveries = self.gw.with_backend_and_tree(|backend, tree| {
            changed = backend.refresh_processes(tree, entries, n);
        });
        self.capture_deliveries(deliveries, None);
        changed
    }
}
