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
//! - `refresh_processes` là **keyed diff theo thứ tự mục, NodeId ổn định**: mục thứ i chỉ
//!   `update_node` tại chỗ khi nhãn đổi (1 `Upsert`), thêm khi `n` tăng, gỡ từ cuối khi `n`
//!   giảm; y nguyên ⇒ 0 cấp phát/0 `seq`/0 khung. Tối đa 8 node (free-list thu hồi).
//! - Không giữ `Vec`/buffer process riêng: nhãn định dạng vào bộ đệm stack 48 B.
//! - **Tên state trong production (`KT-895`, trả `DEBT-1`)**: nhãn dùng bảng tên [`proc_state_name`]
//!   (tối đa `BlockedOnNotification` = 20 B; 48 B đủ), cùng bảng shell `ps`; không còn dùng mã số
//!   0..=10 trong panel. Bảng tên đã được link vào `termsrv_desktop.elf`.

use alloc::string::String;
use vifast_gateway_core::store::TreeStore;
use vifast_ui_proto::{Role, Value};

use crate::elm_desktop::{Msg, ProcRow};
use crate::{DesktopBackend, GuestDesktop};

/// Số ô tối đa của một `PS_REPLY` 4 word × 2 ô 16-bit = **8** (cùng trần kernel/shell).
/// Đây là biên của **dữ liệu nguồn**, không phải hằng cấu hình được nới.
pub const PS_PANEL_MAX: usize = 8;

/// Cỡ bộ đệm stack cho một nhãn process (`pid=` + 10 chữ số + ` state=` + tên dài nhất
/// `BlockedOnNotification` 20 B = 41 B; 48 B dư, giữ biên cũ cho API).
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
/// cùng một chỉ số kernel). Production dùng tên trong nhãn Processes (`KT-895`).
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
        for raw in [word & 0xFFFF, word >> 16] {
            if raw == 0 {
                continue;
            }
            if let Some(slot) = out.get_mut(n) {
                *slot = ProcEntry {
                    pid: (raw >> 5) as u32,
                    state: ((raw >> 1) & 0x0F) as u8,
                    suspended: raw & 1 != 0,
                };
                n += 1;
            }
        }
    }
    (out, n)
}

fn push_bytes(buf: &mut [u8; PROC_LABEL_BUF], mut at: usize, src: &[u8]) -> usize {
    for &byte in src {
        if let Some(slot) = buf.get_mut(at) {
            *slot = byte;
            at += 1;
        }
    }
    at
}

fn push_u32(buf: &mut [u8; PROC_LABEL_BUF], at: usize, mut value: u32) -> usize {
    let mut digits = [0u8; 10];
    let mut i = digits.len();
    loop {
        i -= 1;
        if let Some(slot) = digits.get_mut(i) {
            *slot = b'0' + (value % 10) as u8;
        }
        value /= 10;
        if value == 0 {
            break;
        }
    }
    match digits.get(i..) {
        Some(slice) => push_bytes(buf, at, slice),
        None => at,
    }
}

/// Nhãn hiển thị cho một mục process (`pid=<pid> state=<tên>`), 0 cấp phát.
/// Tên lấy từ [`proc_state_name`] (cùng bảng shell `ps`; `KT-895` trả `DEBT-1`). Bộ đệm quá
/// nhỏ ⇒ cắt ở biên (không panic). Cờ `suspended` vẫn được giải mã trong [`ProcEntry`] nhưng
/// không in vào nhãn.
pub fn format_proc_label<'a>(entry: &ProcEntry, buf: &'a mut [u8; PROC_LABEL_BUF]) -> &'a str {
    let mut len = 0usize;
    len = push_bytes(buf, len, b"pid=");
    len = push_u32(buf, len, entry.pid);
    len = push_bytes(buf, len, b" state=");
    len = push_bytes(buf, len, proc_state_name(entry.state).as_bytes());
    core::str::from_utf8(buf.get(..len).unwrap_or(&[])).unwrap_or("")
}

/// **`KT-873`** — bí danh tương thích của [`format_proc_label`] (nay cũng trả tên; `KT-895`).
pub fn format_proc_label_named<'a>(
    entry: &ProcEntry,
    buf: &'a mut [u8; PROC_LABEL_BUF],
) -> &'a str {
    format_proc_label(entry, buf)
}

impl DesktopBackend {
    /// **`KT-884`** — **keyed diff theo thứ tự mục** (NodeId ổn định) cho Window Processes từ
    /// `entries[..n]` (kẹp `PS_PANEL_MAX`): mục thứ i đã có ⇒ so nhãn, đổi mới `update_node` tại
    /// chỗ (1 `Upsert`); chưa có ⇒ `add_node`; `n` giảm ⇒ gỡ từ cuối (`Remove`). Cùng dữ liệu ⇒
    /// `false` (0 mutation/0 cấp phát/0 sự kiện EventLog). Trả `true` nếu cây đổi.
    /// **`KT-873`** — mục Processes qua SDK Elm: dựng `Vec<ProcRow>` (nhãn `pid=<pid>
    /// state=<tên>` — `KT-895` trả `DEBT-1`), so state hiện tại; giống ⇒ 0 op/0 `seq`; khác ⇒
    /// `Msg::Processes` → keyed diff (mục đổi nhãn = 1 `Upsert` giữ `NodeId`; thêm/gỡ = +1
    /// `Upsert`/`Remove` cho mục + 1 `Upsert` cha do children đổi).
    pub(crate) fn refresh_processes(
        &mut self,
        tree: &mut TreeStore,
        entries: &[ProcEntry; PS_PANEL_MAX],
        n: usize,
    ) -> bool {
        let n = n.min(PS_PANEL_MAX);
        // **compat `app-rig-kt872`** — keyed diff trực tiếp (không Elm) như KT-884 gốc.
        if self.legacy_ids {
            let window = self.processes_window;
            let mut changed = false;
            for (i, entry) in entries.iter().take(n).enumerate() {
                let mut buf = [0u8; PROC_LABEL_BUF];
                let label = format_proc_label(entry, &mut buf);
                let existing = tree
                    .get(window)
                    .and_then(|win| win.children.get(i).copied());
                let Some(id) = existing else {
                    if tree
                        .add_node(window, Role::ListItem, Some(label), Value::None, &[])
                        .is_some()
                    {
                        changed = true;
                    }
                    continue;
                };
                if tree.get(id).and_then(|node| node.label.as_deref()) == Some(label) {
                    continue;
                }
                if tree.update_node(id, |node| node.label = Some(String::from(label))) {
                    changed = true;
                }
            }
            while tree
                .get(window)
                .map(|win| win.children.len() > n)
                .unwrap_or(false)
            {
                let Some(&last) = tree.get(window).and_then(|win| win.children.last()) else {
                    break;
                };
                if !tree.remove_subtree(last) {
                    break;
                }
                changed = true;
            }
            if changed {
                self.proc_count = n;
            }
            return changed;
        }
        let mut rows: alloc::vec::Vec<ProcRow> = alloc::vec::Vec::with_capacity(n);
        for entry in entries.iter().take(n) {
            let mut buf = [0u8; PROC_LABEL_BUF];
            let label = format_proc_label(entry, &mut buf);
            rows.push(ProcRow {
                pid: entry.pid,
                label: String::from(label),
            });
        }
        let same = match self.elm_state() {
            Some(state) => {
                state.procs.len() == rows.len()
                    && state
                        .procs
                        .iter()
                        .zip(rows.iter())
                        .all(|(a, b)| a.pid == b.pid && a.label == b.label)
            }
            None => false,
        };
        if same {
            return false;
        }
        // KT-897: shell đổi state process chỉ làm nhãn đổi (số mục giữ nguyên). Cập nhật tại
        // chỗ, tránh view/render toàn cây (~10 KiB đỉnh heap) mỗi nhịp; thêm/gỡ vẫn qua Elm.
        if let Some(changed) = self.elm_set_processes_in_place(tree, &mut rows) {
            if changed {
                self.proc_count = n;
            }
            return changed;
        }
        let changed = self.elm_dispatch(tree, Msg::Processes(rows));
        if changed {
            self.proc_count = n;
        }
        changed
    }
}

impl GuestDesktop {
    /// Số mục process hiện có trong panel Processes — **không clone Node**.
    pub fn process_count(&self) -> usize {
        self.gw.backend().proc_count
    }

    /// **`KT-884`** — một lượt refresh Processes từ mục `PS_REPLY` thật: backend keyed-diff
    /// (NodeId ổn định, chỉ Upsert mục đổi nhãn/Remove mục thừa); `capture_deliveries` phát
    /// `Upsert`/`Remove` cho remote/WS (Web và Native đọc **cùng** cây). Trả `true` khi cây đổi.
    pub fn refresh_processes(&mut self, entries: &[ProcEntry; PS_PANEL_MAX], n: usize) -> bool {
        let mut changed = false;
        let deliveries = self.gw.with_backend_and_tree(|backend, tree| {
            changed = backend.refresh_processes(tree, entries, n);
        });
        self.capture_deliveries(deliveries, None);
        changed
    }
}
