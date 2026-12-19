// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-866`** (`AUD-02`, `AUD-07`, `AUD-09`, `AUD-12`/`AUD-26`) — host test tầng guest:
//! Local save đi qua **cùng cổng** Gateway (policy + audit), summary không chứa nội dung tệp;
//! read-only khi audit lỗi/Boot Tamper chặn ghi trước backend; Confirm TTL có hiệu lực ở
//! `GuestDesktop`; scan tĩnh không còn đường ghi thẳng backend ngoài cổng.

use alloc::boxed::Box;
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec;
use alloc::vec::Vec;
use core::cell::RefCell;
use core::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use vifast_gateway_core::{AuditEntry, AuditSinkError, FsError};
use vifast_ui_proto::{Action, Envelope, Role, SessionOp, Value};

use crate::{DesktopFs, FileItem, GuestDesktop};

struct SpyFiles {
    data: RefCell<Vec<u8>>,
    writes: Arc<AtomicUsize>,
}

impl SpyFiles {
    fn new(initial: &[u8]) -> (Self, Arc<AtomicUsize>) {
        let writes = Arc::new(AtomicUsize::new(0));
        (
            Self {
                data: RefCell::new(initial.to_vec()),
                writes: Arc::clone(&writes),
            },
            writes,
        )
    }
}

impl DesktopFs for SpyFiles {
    fn list_root(&mut self) -> Result<Vec<FileItem>, FsError> {
        Ok(vec![FileItem {
            name: String::from("hello.txt"),
            size: self.data.borrow().len() as u64,
        }])
    }

    fn read_preview(&mut self, _name: &str, _max: usize) -> Result<Vec<u8>, FsError> {
        Ok(self.data.borrow().clone())
    }

    fn delete_root(&mut self, _name: &str) -> Result<(), FsError> {
        Ok(())
    }

    fn read_file(&mut self, _name: &str, buf: &mut [u8]) -> Result<usize, FsError> {
        let data = self.data.borrow();
        if data.len() > buf.len() {
            return Err(FsError::TooLarge);
        }
        buf[..data.len()].copy_from_slice(&data);
        Ok(data.len())
    }

    fn write_text(&mut self, name: &str, data: &[u8]) -> Result<(), FsError> {
        if name == "audit.log" || name == "/audit.log" {
            return Err(FsError::BadPath);
        }
        self.writes.fetch_add(1, Ordering::SeqCst);
        *self.data.borrow_mut() = data.to_vec();
        Ok(())
    }
}

/// AUD-02/AUD-26 — Local sửa Editor + lưu: có entry audit actor `local`, summary `save` + tên
/// tệp + `len=`, outcome `Allowed`, **không** chứa nội dung tệp; nội dung chỉ tới backend.
#[test]
fn aud02_local_save_duoc_audit_va_khong_lo_noi_dung() {
    let secret = "NOI-DUNG-BI-MAT-0123456789";
    let (files, writes) = SpyFiles::new(b"hello");
    let mut d = GuestDesktop::new_with_files(Box::new(files));
    let calls = Arc::new(AtomicUsize::new(0));
    let calls_sink = Arc::clone(&calls);
    // Sink bền giả: đếm đúng số lần gateway gọi sink (audit được ghi trước khi save trả về).
    d.gw.set_audit_sink(Box::new(move |_e: &AuditEntry| {
        calls_sink.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }));
    let hello = d.find_file_index(0).expect("hello.txt");
    assert!(d.editor_open_node(hello));
    for _ in 0..d.editor_text().len() {
        d.editor_backspace();
    }
    d.editor_insert_bytes(secret.as_bytes());
    assert!(d.editor_dirty());
    let sink_before = calls.load(Ordering::SeqCst);
    assert!(d.editor_save(), "Local save phải thành công");
    assert_eq!(d.editor_status(), "saved");
    assert_eq!(d.editor_text(), secret);
    assert_eq!(writes.load(Ordering::SeqCst), 1, "backend ghi đúng 1 lần");
    assert!(
        calls.load(Ordering::SeqCst) > sink_before,
        "Local save phải gọi sink audit bền trước khi trả về"
    );
    let log = d.audit_log();
    let e = log
        .iter()
        .rev()
        .find(|e| e.summary.contains("save"))
        .expect("phải có entry audit save");
    assert_eq!(e.actor, vifast_ui_proto::Actor::Local);
    assert_eq!(e.outcome, vifast_gateway_core::AuditOutcome::Allowed);
    assert_eq!(e.node, Some(hello));
    assert!(
        e.summary.contains("hello.txt") && e.summary.contains("len="),
        "summary phải có tên tệp + độ dài, được {:?}",
        e.summary
    );
    assert!(
        !e.summary.contains(secret),
        "summary không được chứa nội dung tệp: {:?}",
        e.summary
    );
    assert!(
        log.iter().all(|e| !e.summary.contains(secret)),
        "mọi audit entry không được chứa nội dung tệp"
    );
    assert!(e.summary.len() <= 300, "summary ≤ 300 B");
}

/// AUD-07 — audit read-only (Tamper lúc boot / sink lỗi) ⇒ Local save bị từ chối **trước**
/// backend, không ghi tệp; đọc/Editor vẫn mở được.
#[test]
fn aud07_audit_read_only_chan_local_save_truoc_backend() {
    let (files, writes) = SpyFiles::new(b"hello");
    let mut d = GuestDesktop::new_with_files(Box::new(files));
    let hello = d.find_file_index(0).expect("hello.txt");
    assert!(
        d.editor_open_node(hello),
        "đọc/mở Editor vẫn được khi read-only"
    );
    d.editor_insert_bytes(b"!");
    d.set_audit_read_only("tamper");
    assert_eq!(d.audit_read_only(), Some("tamper"));
    assert!(!d.editor_save(), "read-only phải từ chối save");
    assert_eq!(d.editor_status(), "read-only");
    assert_eq!(writes.load(Ordering::SeqCst), 0, "backend không được ghi");
    assert_eq!(
        d.audit_log().last().map(|e| e.actor),
        None,
        "chưa có action ghi nào được audit"
    );
}

/// AUD-08 — sink lỗi runtime: action ghi không được Ack/coi là thành công; policy chuyển
/// read-only; lần ghi kế tiếp bị chặn trước backend.
#[test]
fn aud08_sink_loi_runtime_khong_ack_va_chuyen_read_only() {
    let (files, writes) = SpyFiles::new(b"hello");
    let mut d = GuestDesktop::new_with_files(Box::new(files));
    let calls = Arc::new(AtomicUsize::new(0));
    let fail = Arc::new(AtomicBool::new(false));
    let calls_sink = Arc::clone(&calls);
    let fail_sink = Arc::clone(&fail);
    d.gw.set_audit_sink(Box::new(move |_e: &AuditEntry| {
        calls_sink.fetch_add(1, Ordering::SeqCst);
        if fail_sink.load(Ordering::SeqCst) {
            Err(AuditSinkError("io"))
        } else {
            Ok(())
        }
    }));
    let hello = d.find_file_index(0).expect("hello.txt");
    // Có lease Local trước khi sink hỏng (ensure_local_lease cũng là một audit).
    d.select_file_node(hello);
    assert_eq!(d.lease_kind(), "local");
    fail.store(true, Ordering::SeqCst);
    assert!(d.editor_open_node(hello));
    d.editor_insert_bytes(b"!");
    let log_before = d.audit_log().len();
    // Lần save đầu: backend chạy (audit chưa biết lỗi trước), sink lỗi ⇒ gateway không Ack
    // Allowed, `send_local_write` trả false; tệp có thể đã đổi (cửa sổ hiệu ứng trước audit).
    assert!(!d.editor_save(), "sink lỗi ⇒ không coi là đã lưu");
    assert_eq!(d.editor_status(), "read-only");
    assert_eq!(d.audit_read_only(), Some("io"));
    assert!(calls.load(Ordering::SeqCst) >= 1, "sink đã được gọi");
    assert_eq!(
        d.audit_log().len(),
        log_before,
        "sink lỗi ⇒ không có entry Allowed mới nào được giữ"
    );
    // Lần save kế tiếp: policy read-only ⇒ từ chối trước backend, không ghi thêm.
    writes.store(0, Ordering::SeqCst);
    assert!(!d.editor_save());
    assert_eq!(d.editor_status(), "read-only");
    assert_eq!(
        writes.load(Ordering::SeqCst),
        0,
        "read-only chặn trước backend"
    );
}

/// AUD-22 — phiếu Confirm của Agent hết TTL: `GuestDesktop::pending_confirm` không còn hiện
/// phiếu, `confirm_approve` không thực thi backend.
#[test]
fn aud22_guest_confirm_het_ttl_khong_thuc_thi() {
    let (files, writes) = SpyFiles::new(b"hello");
    let mut d = GuestDesktop::new_with_files(Box::new(files));
    let _ = d.drain_out();
    let hello = d.find_file_index(0).expect("hello.txt");
    d.send_remote_envelope(Envelope {
        action_id: 1,
        expected_version: None,
        action: Action::Session(SessionOp::RequestWrite),
    });
    d.send_remote_envelope(Envelope {
        action_id: 2,
        expected_version: None,
        action: Action::Invoke {
            node: hello,
            name: String::from("save"),
            arg: Value::Text(String::from("agent-content")),
        },
    });
    assert!(d.pending_confirm().is_some(), "Agent save phải mở phiếu");
    d.tick(10_000);
    assert!(
        d.pending_confirm().is_none(),
        "phiếu quá TTL phải biến mất khỏi UI"
    );
    d.confirm_approve();
    assert_eq!(
        writes.load(Ordering::SeqCst),
        0,
        "phiếu hết hạn không được ghi"
    );
    assert!(d
        .audit_log()
        .iter()
        .any(|e| e.outcome == vifast_gateway_core::AuditOutcome::Rejected("confirm_expired")));
}

/// AUD-26 — Agent `save` cần Confirm: summary gửi Local/audit không chứa nội dung; `Key`/`SetValue`
/// không ghi ký tự/giá trị vào summary.
#[test]
fn aud26_agent_save_confirm_summary_khong_lo_noi_dung_va_key_khong_lo_secret() {
    let secret = "TOKEN-SECRET-XYZ-123456";
    let (files, _writes) = SpyFiles::new(b"hello");
    let mut d = GuestDesktop::new_with_files(Box::new(files));
    let hello = d.find_file_index(0).expect("hello.txt");
    d.send_remote_envelope(Envelope {
        action_id: 10,
        expected_version: None,
        action: Action::Session(SessionOp::RequestWrite),
    });
    d.send_remote_envelope(Envelope {
        action_id: 11,
        expected_version: None,
        action: Action::Invoke {
            node: hello,
            name: String::from("save"),
            arg: Value::Text(String::from(secret)),
        },
    });
    let pending = d.pending_confirm().expect("phiếu Agent save");
    assert!(
        !pending.summary.contains(secret),
        "ConfirmRequest.summary không được chứa nội dung: {:?}",
        pending.summary
    );
    assert!(pending.summary.contains("save") && pending.summary.contains("hello.txt"));
    assert!(pending.summary.len() <= 300);
    // Local từ chối phiếu Agent save ⇒ entry ConfirmDenied cũng không chứa nội dung.
    d.confirm_reject();
    let log = d.audit_log();
    assert!(
        log.iter().all(|e| !e.summary.contains(secret)),
        "mọi audit entry (kể cả confirm denied) không chứa nội dung"
    );
    // Agent gửi `Key` tới Terminal (không có trong actions ⇒ Rejected); summary `key(<node>)`
    // không được chứa ký tự bí mật (có thể là mật khẩu).
    let terminal =
        d.gw.tree()
            .iter()
            .find(|n| n.role == Role::Terminal)
            .map(|n| n.id)
            .expect("desktop phải có nút Terminal");
    d.send_remote_envelope(Envelope {
        action_id: 13,
        expected_version: None,
        action: Action::Key {
            node: terminal,
            key: String::from(secret),
        },
    });
    assert!(
        d.audit_log().iter().all(|e| !e.summary.contains(secret)),
        "Key summary không được chứa ký tự"
    );
    // SetValue với text bí mật cũng vậy (summary chỉ có nút đích).
    d.send_remote_envelope(Envelope {
        action_id: 14,
        expected_version: None,
        action: Action::SetValue {
            node: hello,
            value: Value::Text(String::from(secret)),
        },
    });
    assert!(
        d.audit_log().iter().all(|e| !e.summary.contains(secret)),
        "SetValue summary không được chứa giá trị"
    );
}

/// AUD-09 — scan tĩnh: không còn đường ghi FS trực tiếp ngoài cổng Gateway trong module UI;
/// `editor_save` gọi `send_local_write` (cùng `handle_envelope` như mọi action ghi).
#[test]
fn aud09_scan_tinh_khong_con_ghi_truc_tiep_ngoai_cong() {
    const EDITOR: &str = include_str!("../editor.rs");
    const GUEST: &str = include_str!("../guest.rs");
    const FILE_PANEL: &str = include_str!("../file_panel.rs");
    const WS_GUEST: &str = include_str!("../ws_guest.rs");
    for (name, src) in [
        ("editor.rs", EDITOR),
        ("guest.rs", GUEST),
        ("file_panel.rs", FILE_PANEL),
        ("ws_guest.rs", WS_GUEST),
    ] {
        assert!(
            !src.contains(".write_file("),
            "{name} gọi write_file trực tiếp ngoài cổng policy"
        );
        assert!(
            !src.contains("write_text("),
            "{name} gọi write_text trực tiếp ngoài cổng policy"
        );
        assert!(
            !src.contains("delete_root("),
            "{name} gọi delete_root trực tiếp ngoài cổng policy"
        );
    }
    assert!(
        EDITOR.contains("send_local_write("),
        "editor_save phải đi qua Gateway::handle_envelope (send_local_write)"
    );
}
