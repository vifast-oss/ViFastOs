// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-884`** — test host cho nguồn **process thật**: giải mã `PS_REPLY` (bảng TCB kernel
//! trả cho `PS_REQ`, cùng định dạng shell `ps` đọc), định dạng nhãn `pid=… state=<tên>`, và
//! refresh panel Processes trong cây Gateway (Web/remote nhận `Upsert`, Native đọc cùng cây).
//! Nhãn mục đọc thẳng cây Gateway (`processes_window_id` + `ListItem`).
//!
//! Đỏ-trước: các API `decode_ps_reply`/`format_proc_label`/`proc_state_name`/`refresh_processes`/
//! `process_count`/`ProcEntry`/`PS_PANEL_MAX` chưa tồn tại trên
//! mã base ⇒ `cargo test -p vifast-uigw-guest` đỏ (E0432/E0599) trước khi cài đặt.

use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use vifast_ui_proto::Role;

use crate::{
    decode_ps_reply, format_proc_label, proc_state_name, GuestDesktop, ProcEntry, PS_PANEL_MAX,
};

/// Nhãn các `ListItem` con của Window Processes — đọc thẳng cây Gateway (cùng cây Web/Native).
fn labels(d: &GuestDesktop) -> Vec<String> {
    let win = d.gw.backend().processes_window_id();
    let mut out = Vec::new();
    if let Some(node) = d.gw.tree().get(win) {
        for &cid in &node.children {
            if let Some(child) = d.gw.tree().get(cid) {
                if child.role == Role::ListItem {
                    out.push(child.label.clone().unwrap_or_default());
                }
            }
        }
    }
    out
}

/// Đóng gói danh sách mục như kernel `proc_spawn_pool::ps_words`: mỗi ô 16-bit
/// `(pid << 5) | (state << 1) | suspended`, hai ô mỗi word, tối đa 4 word = 8 ô.
fn words(entries: &[(u32, u8, bool)]) -> [u64; 4] {
    let mut w = [0u64; 4];
    for (i, (pid, state, suspended)) in entries.iter().enumerate() {
        let e = (u64::from(*pid) << 5) | (u64::from(*state) << 1) | u64::from(*suspended);
        w[i / 2] |= (e & 0xFFFF) << ((i % 2) * 16);
    }
    w
}

/// **`KT-884`** — vế đỏ-trước: bảng `PS_REPLY` 4 word phải giải mã đúng `pid`/`state`/
/// `suspended` (cùng bố cục shell đọc), bỏ ô 0, và nhãn hiển thị là chuỗi có `pid=` + `state=`.
#[test]
fn kt884_ps_reply_giai_ma_pid_state_that() {
    let w = words(&[
        (49, 4, false),
        (51, 5, true),
        (53, 0, false),
        (61, 1, false),
    ]);
    let (entries, n) = decode_ps_reply(&w);
    assert_eq!(n, 4, "4 ô khác 0 trong PS_REPLY");
    assert_eq!(
        entries[0],
        ProcEntry {
            pid: 49,
            state: 4,
            suspended: false
        }
    );
    assert_eq!(
        entries[1],
        ProcEntry {
            pid: 51,
            state: 5,
            suspended: true
        }
    );
    assert_eq!(
        entries[2],
        ProcEntry {
            pid: 53,
            state: 0,
            suspended: false
        }
    );
    assert_eq!(
        entries[3],
        ProcEntry {
            pid: 61,
            state: 1,
            suspended: false
        }
    );
    // Tên trạng thái cùng bảng với `shell::state_name` (TcbState index 0..=10).
    assert_eq!(proc_state_name(4), "BlockedOnRecv");
    assert_eq!(proc_state_name(5), "BlockedOnReply");
    assert_eq!(proc_state_name(0), "Inactive");
    assert_eq!(proc_state_name(1), "Ready");
    assert_eq!(proc_state_name(2), "Running");
    assert_eq!(proc_state_name(15), "Unknown");
    // Nhãn hiển thị 0 cấp phát: `pid=` + tên state đọc được (cùng bảng shell `ps`).
    let mut buf = [0u8; 48];
    assert_eq!(
        format_proc_label(&entries[0], &mut buf),
        "pid=49 state=BlockedOnRecv"
    );
    assert_eq!(
        format_proc_label(&entries[1], &mut buf),
        "pid=51 state=BlockedOnReply"
    );
    assert_eq!(
        format_proc_label(&entries[2], &mut buf),
        "pid=53 state=Inactive"
    );
    // Bảng rỗng (chưa có TCB nào) ⇒ 0 mục, không bịa.
    let (empty, n0) = decode_ps_reply(&[0u64; 4]);
    assert_eq!(n0, 0);
    assert_eq!(empty[0], ProcEntry::EMPTY);
    // Ô 0 xen giữa bị bỏ qua (kernel không gửi nhưng biên phải chặn).
    let sparse = words(&[(7, 1, false), (0, 0, false), (9, 2, false)]);
    let (sparse_entries, n2) = decode_ps_reply(&sparse);
    assert_eq!(n2, 2);
    assert_eq!((sparse_entries[0].pid, sparse_entries[1].pid), (7, 9));
}

/// `NodeId` các `ListItem` con của Window Processes (thứ tự children).
fn item_ids(d: &GuestDesktop) -> Vec<u32> {
    let win = d.gw.backend().processes_window_id();
    let mut out = Vec::new();
    if let Some(node) = d.gw.tree().get(win) {
        out.extend(node.children.iter().copied());
    }
    out
}

/// **`KT-884`** — vế đỏ-trước: `refresh_processes` dựng ListItem dưới Window Processes từ mục
/// thật, chỉ sửa cây khi dữ liệu đổi (cùng dữ liệu ⇒ 0 `seq`/0 khung), dựng lại mục khi state
/// đổi, thêm/gỡ khi process xuất hiện/biến mất, và kẹp ≤ 8 ô. Nhãn dùng tên state.
#[test]
fn kt884_refresh_processes_tao_node_that_va_cap_nhat() {
    let mut d = GuestDesktop::new();
    assert_eq!(d.process_count(), 0, "chưa có PS_REPLY ⇒ panel rỗng");
    let seq0 = d.seq();
    let _ = d.drain_out();

    let (entries, n) = decode_ps_reply(&words(&[(49, 4, false), (51, 5, false), (53, 0, false)]));
    assert_eq!(n, 3);
    assert!(d.refresh_processes(&entries, n), "lần đầu phải tạo node");
    assert_eq!(d.process_count(), 3);
    assert_eq!(
        labels(&d),
        vec![
            String::from("pid=49 state=BlockedOnRecv"),
            String::from("pid=51 state=BlockedOnReply"),
            String::from("pid=53 state=Inactive")
        ]
    );
    assert!(d.seq() > seq0, "mutation cây phải tăng seq Gateway");
    assert!(
        !d.drain_out().is_empty(),
        "Web/remote phải nhận khung Upsert cho mục process"
    );
    let seq1 = d.seq();

    // Cùng dữ liệu: 0 mutation/0 seq/0 khung (nhịp poll định kỳ không phình cây/heap).
    assert!(!d.refresh_processes(&entries, n));
    assert_eq!(d.process_count(), 3);
    assert_eq!(d.seq(), seq1, "dữ liệu y nguyên ⇒ 0 Upsert");
    assert!(d.drain_out().is_empty());

    // NodeId ổn định: lưu 3 id con của Window Processes sau lần dựng đầu.
    let ids0 = item_ids(&d);
    assert_eq!(ids0.len(), 3);
    // State đổi (pid 51 mã 5 → 1): cập nhật tại chỗ đúng mục đổi ⇒ +1 seq, giữ NodeId.
    let (entries2, n2) = decode_ps_reply(&words(&[(49, 4, false), (51, 1, false), (53, 0, false)]));
    assert_eq!(n2, 3);
    assert!(d.refresh_processes(&entries2, n2));
    assert_eq!(d.process_count(), 3);
    assert_eq!(item_ids(&d), ids0, "state đổi ⇒ NodeId giữ nguyên");
    assert_eq!(
        labels(&d),
        vec![
            String::from("pid=49 state=BlockedOnRecv"),
            String::from("pid=51 state=Ready"),
            String::from("pid=53 state=Inactive")
        ]
    );
    assert_eq!(
        d.seq(),
        seq1 + 1,
        "chỉ 1 Upsert cho đúng mục đổi (không churn 3 mục)"
    );
    assert!(!d.drain_out().is_empty());
    let seq2 = d.seq();

    // Con spawn xuất hiện (pid 61 Ready) ⇒ có thêm mục thứ 4.
    let (entries3, n3) = decode_ps_reply(&words(&[
        (49, 4, false),
        (51, 1, false),
        (53, 0, false),
        (61, 1, false),
    ]));
    assert_eq!(n3, 4);
    assert!(d.refresh_processes(&entries3, n3));
    assert_eq!(d.process_count(), 4);
    assert_eq!(
        labels(&d).last().map(String::as_str),
        Some("pid=61 state=Ready")
    );
    let ids1 = item_ids(&d);
    assert_eq!(
        &ids1[..3],
        &ids0[..],
        "thêm mục mới không đổi NodeId 3 mục cũ"
    );
    assert_eq!(
        d.seq(),
        seq2 + 2,
        "thêm 1 mục ⇒ Upsert mục mới + Upsert parent (children đổi)"
    );
    let seq3 = d.seq();

    // Con chết ⇒ danh sách ngắn lại, mục thừa bị gỡ (không rò node).
    assert!(d.refresh_processes(&entries2, n2));
    assert_eq!(d.process_count(), 3);
    assert_eq!(
        labels(&d).last().map(String::as_str),
        Some("pid=53 state=Inactive")
    );
    assert_eq!(
        item_ids(&d),
        ids0,
        "gỡ mục thừa không đổi NodeId mục còn lại"
    );
    assert_eq!(
        d.seq(),
        seq3 + 2,
        "gỡ 1 mục ⇒ Remove + Upsert parent (children đổi)"
    );

    // Trần 8 ô của PS_REPLY: `n > 8` bị kẹp, cây không mọc quá 8 mục.
    let mut w8 = [0u64; 4];
    for i in 0..PS_PANEL_MAX {
        let e = (u64::from(100 + i as u32) << 5) | (1 << 1);
        w8[i / 2] |= e << ((i % 2) * 16);
    }
    let (entries8, n8) = decode_ps_reply(&w8);
    assert_eq!(n8, PS_PANEL_MAX);
    assert_eq!(
        PS_PANEL_MAX, 8,
        "đúng 8 ô PS_REPLY hiện có — không nới hằng"
    );
    assert!(
        d.refresh_processes(&entries8, n8 + 7),
        "n vượt trần phải bị kẹp"
    );
    assert_eq!(d.process_count(), PS_PANEL_MAX);
    assert_eq!(
        labels(&d).last().map(String::as_str),
        Some("pid=107 state=Ready")
    );
    assert_eq!(labels(&d).len(), PS_PANEL_MAX, "không có mục thứ 9");
}
