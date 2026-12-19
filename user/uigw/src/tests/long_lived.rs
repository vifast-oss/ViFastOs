// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-863`** — stress app lâu dài: 300 chu kỳ `sync_terminal_text` (mỗi chu kỳ 1 `Upsert`
//! thật) + drain hết khung; cây/audit/seq phải bounded, bộ đệm không giữ khung cũ. Số byte
//! heap guest (free-list 64 KiB) đo bằng `test/boot/kt863-heap-leak.sh`; host test này khoá phần
//! trạng thái app mà QEMU chỉ thấy gián tiếp qua `heap=`.

use alloc::format;

use vifast_ui_proto::{decode_event, frame, Event, Role, Value};

use crate::GuestDesktop;

/// **KT-863** — app desktop chạy dài hạn: sau warm-up, mỗi chu kỳ terminal sync phát đúng 1
/// `Upsert`, `seq` tăng đúng 1, `drain_out` rỗng, số node/audit không đổi; text cuối còn nguyên.
#[test]
fn kt863_long_lived_terminal_sync_cycles_stay_bounded() {
    let mut d = GuestDesktop::new();
    let _ = d.drain_out();
    // Warm-up: cấp text ban đầu cho Terminal (một lần, ngoài chu kỳ đo).
    d.sync_terminal_text("ViFast desktop\n");
    let _ = d.drain_out();
    let base_nodes = d.nodes().len();
    let base_audit = d.audit_len();
    let mut last_seq = d.seq();
    assert!(base_nodes > 0, "desktop phải có cây node sau warm-up");

    for i in 0..300 {
        let text = format!("ViFast desktop\ncycle {i}\n");
        d.sync_terminal_text(&text);
        assert_eq!(d.seq(), last_seq + 1, "seq phải tăng đúng 1 ở chu kỳ {i}");
        last_seq = d.seq();
        let out = d.drain_out();
        assert!(!out.is_empty(), "phải phát Upsert ở chu kỳ {i}");
        let mut upserts = 0usize;
        for encoded in out.split(|b| *b == 0).filter(|s| !s.is_empty()) {
            let payload = frame::decode(encoded).expect("COBS payload hợp lệ");
            match decode_event(&payload).expect("Event hợp lệ") {
                Event::Upsert { seq, .. } => {
                    assert_eq!(seq, last_seq, "Upsert seq khớp ở chu kỳ {i}");
                    upserts += 1;
                }
                _ => panic!("chỉ mong Event::Upsert ở chu kỳ {i}"),
            }
        }
        assert_eq!(upserts, 1, "đúng 1 Upsert ở chu kỳ {i}");
        assert!(!d.has_out(), "drain phải rỗng bộ đệm sau chu kỳ {i}");
        assert_eq!(d.nodes().len(), base_nodes, "số node đổi ở chu kỳ {i}");
        assert_eq!(d.audit_len(), base_audit, "audit tăng ở chu kỳ {i}");
    }

    // Không rơi mất cập nhật: Terminal còn text của chu kỳ cuối.
    let nodes = d.nodes();
    let terminal = nodes
        .iter()
        .find(|n| n.role == Role::Terminal)
        .expect("phải còn node Terminal");
    match &terminal.value {
        Value::Text(text) => assert!(text.contains("cycle 299"), "text cuối lạc: {text:?}"),
        other => panic!("Terminal không phải Text: {other:?}"),
    }
}
