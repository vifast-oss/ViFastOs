// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-863`** — test `GuestDesktop`: lease/confirm, terminal sync, resize queue.

use alloc::boxed::Box;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use vifast_gateway_core::FsError;
use vifast_ui_proto::{
    decode_event, encode_envelope, frame, Action, Actor, Envelope, Event, NodeId, RejectReason,
    Role, SessionOp, Value,
};

use crate::{DesktopFs, FeedResult, FileItem, GuestDesktop};

/// **KT-842** — vế đỏ-trước: Agent gửi `save` phải dừng ở `pending_confirm` (chưa ghi
/// FS), chỉ `confirm_approve` (Local) mới ghi đè thật. Trên mã cũ `save` không có trong
/// danh sách action của node ⇒ gateway từ chối `UnknownAction`, không có phiếu xác nhận.
#[test]
fn kt842_agent_save_requires_confirm_then_writes() {
    use alloc::rc::Rc;
    use core::cell::RefCell;

    type Writes = Rc<RefCell<Vec<(String, Vec<u8>)>>>;

    struct RecordingFiles {
        writes: Writes,
    }

    impl DesktopFs for RecordingFiles {
        fn list_root(&mut self) -> Result<Vec<FileItem>, FsError> {
            Ok(vec![FileItem {
                name: String::from("hello.txt"),
                size: 5,
            }])
        }

        fn read_preview(&mut self, _name: &str, _max: usize) -> Result<Vec<u8>, FsError> {
            Ok(b"hello".to_vec())
        }

        fn delete_root(&mut self, _name: &str) -> Result<(), FsError> {
            Ok(())
        }

        fn read_file(&mut self, _name: &str, _buf: &mut [u8]) -> Result<usize, FsError> {
            Ok(0)
        }

        fn write_text(&mut self, name: &str, data: &[u8]) -> Result<(), FsError> {
            self.writes
                .borrow_mut()
                .push((String::from(name), data.to_vec()));
            Ok(())
        }
    }

    let writes = Rc::new(RefCell::new(Vec::new()));
    let mut d = GuestDesktop::new_with_files(Box::new(RecordingFiles {
        writes: Rc::clone(&writes),
    }));
    let hello = d.find_file_index(0).expect("hello.txt phải có trong Files");
    d.send_remote_envelope(Envelope {
        action_id: 9001,
        expected_version: None,
        action: Action::Session(SessionOp::RequestWrite),
    });
    assert_eq!(d.lease_kind(), "agent", "Agent phải giữ writer lease");
    d.send_remote_envelope(Envelope {
        action_id: 9002,
        expected_version: None,
        action: Action::Invoke {
            node: hello,
            name: String::from("save"),
            arg: Value::Text(String::from("new-text")),
        },
    });
    assert!(
        d.pending_confirm().is_some(),
        "Agent save phải mở pending_confirm, chưa được ghi FS"
    );
    assert!(
        writes.borrow().is_empty(),
        "chưa Local duyệt ⇒ MockFs chưa được ghi"
    );
    d.confirm_approve();
    assert_eq!(
        writes.borrow().as_slice(),
        &[(String::from("hello.txt"), b"new-text".to_vec())],
        "Local confirm_approve mới ghi đè nội dung mới vào MockFs"
    );
}

/// **KT-831 / A2** — `sync_terminal_text` phải tăng `seq`, phát `Event::Upsert` (incremental)
/// cho remote đã attach, và no-op khi text không đổi. Trên mã trước A2 (`tree_mut()`),
/// `seq` đứng yên và `out` rỗng ⇒ ca ĐỎ.
#[test]
fn terminal_sync_updates_seq_and_delivers_delta() {
    let mut d = GuestDesktop::new();
    let _ = d.drain_out();
    let seq0 = d.seq();

    d.sync_terminal_text("ViFast desktop\nhello sync\n");
    assert_eq!(d.seq(), seq0 + 1, "terminal sync phải tăng seq đúng 1");
    let bytes = d.drain_out();
    assert!(
        !bytes.is_empty(),
        "terminal sync phải phát khung tới remote"
    );
    let mut seen = 0usize;
    for encoded in bytes.split(|b| *b == 0).filter(|s| !s.is_empty()) {
        let payload = frame::decode(encoded).expect("COBS payload terminal phải hợp lệ");
        if let Event::Upsert { seq, node } = decode_event(&payload).expect("Event hợp lệ") {
            assert_eq!(seq, seq0 + 1);
            if let Value::Text(text) = &node.value {
                if text.contains("hello sync") {
                    seen += 1;
                }
            }
        }
    }
    assert_eq!(seen, 1, "remote phải nhận đúng 1 Upsert chứa text terminal");

    // Text giống hệt ⇒ no-op: không tăng seq, không phát khung.
    d.sync_terminal_text("ViFast desktop\nhello sync\n");
    assert_eq!(d.seq(), seq0 + 1);
    assert!(d.drain_out().is_empty());
}

/// **`KT-841b`** — nút `Label "size"` khởi tạo `80x24`; `Resize` không lease bị
/// `NoWriteLease`; có lease → `pending_resize` chờ `termsrv`, `finish_resize` cập nhật cây
/// và phát `Upsert`; biên sai `Rejected(App("InvalidArgument"))`; 200 lần luân phiên giữ
/// bất biến (host không đo bump heap — QEMU harness `term-resize.sh` đo).
#[test]
fn kt841b_size_node_va_resize_qua_gateway() {
    fn frame_env(d: &mut GuestDesktop, env: &Envelope) -> FeedResult {
        let payload = encode_envelope(env);
        let mut bytes = alloc::vec![0u8];
        bytes.extend_from_slice(&frame::encode(&payload));
        d.feed_serial(&bytes)
    }
    fn env(action_id: u64, action: Action) -> Envelope {
        Envelope {
            action_id,
            expected_version: None,
            action,
        }
    }
    fn events(bytes: &[u8]) -> Vec<Event> {
        let mut out = Vec::new();
        for encoded in bytes.split(|b| *b == 0).filter(|s| !s.is_empty()) {
            let payload = frame::decode(encoded).expect("COBS hop le");
            out.push(decode_event(&payload).expect("Event hop le"));
        }
        out
    }
    fn size_value(d: &GuestDesktop, id: NodeId) -> String {
        match &d.gw.tree().get(id).expect("size node").value {
            Value::Text(text) => text.clone(),
            other => panic!("size node phai Text, duoc {other:?}"),
        }
    }

    let mut d = GuestDesktop::new();
    let size_id = d.gw.backend().size_node_id();
    assert_ne!(size_id, 0, "phai co nut size");
    let node = d.gw.tree().get(size_id).expect("size node");
    assert_eq!(node.role, Role::Label);
    assert_eq!(node.label.as_deref(), Some("size"));
    assert_eq!(node.value, Value::Text(String::from("80x24")));
    assert_eq!(size_value(&d, size_id), "80x24");
    let _ = d.drain_out();

    // Chưa lease: Resize bị từ chối NoWriteLease, không xếp pending, cây giữ 80x24.
    let r = frame_env(
        &mut d,
        &env(
            10,
            Action::Resize {
                cols: 120,
                rows: 40,
            },
        ),
    );
    assert_eq!((r.frames_ok, r.frames_bad), (1, 0));
    assert!(r.changed);
    assert!(d.take_pending_resize().is_none());
    assert_eq!(size_value(&d, size_id), "80x24");
    let evs = events(&d.drain_out());
    assert!(evs.iter().any(|e| matches!(
        e,
        Event::Rejected {
            action_id: 10,
            reason: RejectReason::NoWriteLease
        }
    )));

    // Remote xin lease (RequestWrite) ⇒ lease Agent; Resize ⇒ pending, cây chưa đổi.
    let _ = frame_env(&mut d, &env(11, Action::Session(SessionOp::RequestWrite)));
    let _ = d.drain_out();
    assert_eq!(
        d.gw.lease_holder().map(|(_, actor)| actor),
        Some(Actor::Agent(1))
    );
    let r = frame_env(
        &mut d,
        &env(
            12,
            Action::Resize {
                cols: 120,
                rows: 40,
            },
        ),
    );
    assert_eq!((r.frames_ok, r.frames_bad), (1, 0));
    assert_eq!(d.take_pending_resize(), Some((120, 40)));
    assert!(d.take_pending_resize().is_none());
    assert_eq!(size_value(&d, size_id), "80x24");
    let evs = events(&d.drain_out());
    assert!(evs
        .iter()
        .any(|e| matches!(e, Event::Ack { action_id: 12, .. })));

    // termsrv xác nhận: finish_resize(120, 40, 0) ⇒ Upsert size=120x40, seq +1.
    let seq0 = d.seq();
    assert!(d.finish_resize(120, 40, 0));
    assert_eq!(d.seq(), seq0 + 1);
    assert_eq!(size_value(&d, size_id), "120x40");
    let evs = events(&d.drain_out());
    assert!(evs.iter().any(|e| matches!(
        e,
        Event::Upsert { seq, node }
            if *seq == seq0 + 1
                && node.id == size_id
                && node.value == Value::Text(String::from("120x40"))
    )));

    // Biên sai do authority: Rejected(App("InvalidArgument")), không pending/cây giữ nguyên.
    let before = size_value(&d, size_id);
    let r = frame_env(&mut d, &env(13, Action::Resize { cols: 0, rows: 24 }));
    assert_eq!((r.frames_ok, r.frames_bad), (1, 0));
    assert!(d.take_pending_resize().is_none());
    let evs = events(&d.drain_out());
    assert!(evs.iter().any(|e| matches!(
        e,
        Event::Rejected {
            action_id: 13,
            reason: RejectReason::App(msg)
        } if msg == "InvalidArgument"
    )));
    assert_eq!(size_value(&d, size_id), before);
    // status != 0 từ termsrv: không đổi cây, không phát gì thêm.
    assert!(!d.finish_resize(0, 24, 5));
    assert_eq!(size_value(&d, size_id), before);
    assert!(d.drain_out().is_empty());

    // 200 lần finish_resize luân phiên (biên 256×128/1×1): cây cập nhật đúng, không panic.
    for i in 0..200u32 {
        let cols = 1 + (i % 256);
        let rows = 1 + (i % 128);
        assert!(d.finish_resize(cols, rows, 0));
        assert_eq!(size_value(&d, size_id), alloc::format!("{cols}x{rows}"));
    }
    let _ = d.drain_out();
    // Biên 257×24 vẫn bị từ chối.
    let r = frame_env(
        &mut d,
        &env(
            14,
            Action::Resize {
                cols: 257,
                rows: 24,
            },
        ),
    );
    assert_eq!((r.frames_ok, r.frames_bad), (1, 0));
    assert!(d.take_pending_resize().is_none());
    let before = size_value(&d, size_id);
    assert_eq!(size_value(&d, size_id), before);
}

/// **KT-841b** — hàng đợi resize cố định (16 ô) nhận **nhiều frame trong một lần feed**
/// (một slot ring có thể chứa >1 envelope): mọi resize đã `Ack` được xếp theo thứ tự, lấy ra
/// FIFO; ô thứ 17 (chưa lấy) bị `Rejected(App("busy"))` chứ không ghi đè ô cũ.
#[test]
fn kt841b_pending_resize_xep_hang_nhieu_frame() {
    fn env(action_id: u64, action: Action) -> Envelope {
        Envelope {
            action_id,
            expected_version: None,
            action,
        }
    }
    fn frame_bytes(env: &Envelope) -> Vec<u8> {
        let mut bytes = alloc::vec![0u8];
        bytes.extend_from_slice(&frame::encode(&encode_envelope(env)));
        bytes
    }
    fn events(bytes: &[u8]) -> Vec<Event> {
        let mut out = Vec::new();
        for encoded in bytes.split(|b| *b == 0).filter(|s| !s.is_empty()) {
            let payload = frame::decode(encoded).expect("COBS hop le");
            out.push(decode_event(&payload).expect("Event hop le"));
        }
        out
    }

    let mut d = GuestDesktop::new();
    let _ = d.feed_serial(&frame_bytes(&env(
        11,
        Action::Session(SessionOp::RequestWrite),
    )));
    let _ = d.drain_out();
    assert_eq!(
        d.gw.lease_holder().map(|(_, actor)| actor),
        Some(Actor::Agent(1))
    );

    // Hai envelope Resize nối nhau trong **một** buffer ⇒ 2 frame, 2 pending theo thứ tự.
    let mut both = frame_bytes(&env(
        20,
        Action::Resize {
            cols: 120,
            rows: 40,
        },
    ));
    both.extend_from_slice(&frame_bytes(&env(
        21,
        Action::Resize { cols: 80, rows: 24 },
    )));
    let r = d.feed_serial(&both);
    assert_eq!((r.frames_ok, r.frames_bad), (2, 0));
    assert_eq!(d.take_pending_resize(), Some((120, 40)));
    assert_eq!(d.take_pending_resize(), Some((80, 24)));
    assert!(d.take_pending_resize().is_none());

    // Đổ đầy 16 ô, ô thứ 17 bị từ chối "busy"; không ô nào bị ghi đè.
    for i in 0..16u64 {
        let r = d.feed_serial(&frame_bytes(&env(
            30 + i,
            Action::Resize {
                cols: 10 + i as u32,
                rows: 10 + i as u32,
            },
        )));
        assert_eq!((r.frames_ok, r.frames_bad), (1, 0));
    }
    let mut overflow = frame_bytes(&env(
        60,
        Action::Resize {
            cols: 200,
            rows: 100,
        },
    ));
    // Cùng buffer thêm 1 resize nữa để chắc chỉ frame dư bị từ chối.
    overflow.extend_from_slice(&frame_bytes(&env(
        61,
        Action::Resize {
            cols: 201,
            rows: 101,
        },
    )));
    let r = d.feed_serial(&overflow);
    assert_eq!((r.frames_ok, r.frames_bad), (2, 0));
    let evs = events(&d.drain_out());
    assert!(evs.iter().any(|e| matches!(
        e,
        Event::Rejected {
            action_id: 60,
            reason: RejectReason::App(msg)
        } if msg == "busy"
    )));
    assert!(evs.iter().any(|e| matches!(
        e,
        Event::Rejected {
            action_id: 61,
            reason: RejectReason::App(msg)
        } if msg == "busy"
    )));
    for i in 0..16u32 {
        assert_eq!(d.take_pending_resize(), Some((10 + i, 10 + i)));
    }
    assert!(d.take_pending_resize().is_none());
}

/// **`KT-883`** — vế đỏ-trước: cây desktop sản phẩm phải có **cửa sổ thứ 4** (Window) chứa
/// `Role::TextField` (node trong cây) — renderer generic Native vẽ theo cây; base chỉ có 3 cửa sổ.
#[test]
fn kt883_product_tree_has_fourth_window_with_text_field_node() {
    let d = GuestDesktop::new();
    let nodes = d.nodes();
    let windows: Vec<&vifast_ui_proto::Node> =
        nodes.iter().filter(|n| n.role == Role::Window).collect();
    assert_eq!(
        windows.len(),
        4,
        "cây desktop phải có 4 Window (Terminal/Files/Processes/Text)"
    );
    let fourth = windows[3];
    let has_field = fourth.children.iter().any(|cid| {
        nodes
            .iter()
            .any(|n| n.id == *cid && n.role == Role::TextField)
    });
    assert!(
        has_field,
        "cửa sổ thứ 4 phải có node Role::TextField trong cây"
    );
}

/// **`KT-883`** — TextField là node trong cây: `SetValue` cập nhật `Value` node (và phát
/// Upsert), từ chối `too_long` khi vượt `MAX_INPUT_TEXT_BYTES`, giữ giá trị cũ.
#[test]
fn kt883_text_field_set_value_updates_node_with_bound() {
    let mut d = GuestDesktop::new();
    let field_id = d
        .nodes()
        .iter()
        .find(|n| n.role == Role::TextField)
        .expect("cây sản phẩm phải có Role::TextField")
        .id;
    assert_eq!(
        d.gw.tree().get(field_id).expect("field node").value,
        Value::Text(String::from("ViFastOs"))
    );
    assert!(
        d.send_local_write(
            Action::SetValue {
                node: field_id,
                value: Value::Text(String::from("xin chào")),
            },
            Some(field_id),
        ),
        "SetValue local trên TextField phải qua gateway/audit"
    );
    assert_eq!(
        d.gw.tree().get(field_id).expect("field node").value,
        Value::Text(String::from("xin chào")),
        "SetValue trên TextField phải cập nhật node trong cây"
    );
    let mut too_long = String::new();
    for _ in 0..513 {
        too_long.push('x');
    }
    assert!(
        !d.send_local_write(
            Action::SetValue {
                node: field_id,
                value: Value::Text(too_long),
            },
            Some(field_id),
        ),
        "quá MAX_INPUT_TEXT_BYTES phải bị từ chối"
    );
    assert_eq!(
        d.gw.tree().get(field_id).expect("field node").value,
        Value::Text(String::from("xin chào")),
        "quá MAX_INPUT_TEXT_BYTES phải giữ giá trị cũ"
    );
}

/// **`KT-899`** — vế đỏ-trước: Agent (có lease) `Invoke run` trên node Terminal phải được
/// gateway **Ack** (policy Agent đã cho `Terminal/run`), không bị `Rejected(App("unknown
/// action"))` như khi `DesktopBackend` chỉ khai báo `set_value`. Test chỉ dùng API cũ nên
/// chạy được trên mã nền để chứng minh đỏ.
#[test]
fn kt899_terminal_run_action_duoc_gateway_chap_nhan() {
    let mut d = GuestDesktop::new();
    let terminal = d
        .nodes()
        .iter()
        .find(|n| n.role == Role::Terminal)
        .expect("cây desktop phải có node Terminal")
        .id;
    d.send_remote_envelope(Envelope {
        action_id: 1,
        expected_version: None,
        action: Action::Session(SessionOp::RequestWrite),
    });
    assert_eq!(d.lease_kind(), "agent", "Agent phải giữ writer lease");
    d.send_remote_envelope(Envelope {
        action_id: 2,
        expected_version: None,
        action: Action::Invoke {
            node: terminal,
            name: String::from("run"),
            arg: Value::Text(String::from("echo web-run-ok")),
        },
    });
    let bytes = d.drain_out();
    let mut events = Vec::new();
    for encoded in bytes.split(|b| *b == 0).filter(|s| !s.is_empty()) {
        let payload = frame::decode(encoded).expect("COBS hop le");
        events.push(decode_event(&payload).expect("Event hop le"));
    }
    assert!(
        events
            .iter()
            .any(|e| matches!(e, Event::Ack { action_id: 2, .. })),
        "Agent Invoke run trên Terminal phải được Ack (nhận: {events:?})"
    );
    assert!(
        !events
            .iter()
            .any(|e| matches!(e, Event::Rejected { action_id: 2, .. })),
        "Agent Invoke run không được bị Rejected (nhận: {events:?})"
    );
    assert_eq!(
        d.pending_terminal_run(),
        b"echo web-run-ok\n",
        "run phải xếp lệnh + newline vào hàng đợi cho termsrv"
    );
    d.consume_terminal_run(5);
    assert_eq!(d.pending_terminal_run(), b"web-run-ok\n");
    d.consume_terminal_run(usize::MAX);
    assert!(d.pending_terminal_run().is_empty());
}

/// **`KT-899`** — hàng đợi `run` cố định: lệnh vượt trần bị từ chối `too_long`, lệnh rỗng bị
/// `InvalidArgument`, không ghi đè lệnh đang chờ; lệnh thứ hai hợp lệ được nối sau lệnh đầu.
#[test]
fn kt899_terminal_run_co_bien_va_khong_ghi_de() {
    let mut d = GuestDesktop::new();
    let terminal = d
        .nodes()
        .iter()
        .find(|n| n.role == Role::Terminal)
        .expect("cây desktop phải có node Terminal")
        .id;
    d.send_remote_envelope(Envelope {
        action_id: 1,
        expected_version: None,
        action: Action::Session(SessionOp::RequestWrite),
    });
    d.send_remote_envelope(Envelope {
        action_id: 2,
        expected_version: None,
        action: Action::Invoke {
            node: terminal,
            name: String::from("run"),
            arg: Value::Text(String::from("echo first")),
        },
    });
    let mut too_long = String::new();
    for _ in 0..super::super::backend::MAX_TERMINAL_RUN {
        too_long.push('x');
    }
    d.send_remote_envelope(Envelope {
        action_id: 3,
        expected_version: None,
        action: Action::Invoke {
            node: terminal,
            name: String::from("run"),
            arg: Value::Text(too_long),
        },
    });
    d.send_remote_envelope(Envelope {
        action_id: 4,
        expected_version: None,
        action: Action::Invoke {
            node: terminal,
            name: String::from("run"),
            arg: Value::Text(String::from("echo second")),
        },
    });
    d.send_remote_envelope(Envelope {
        action_id: 5,
        expected_version: None,
        action: Action::Invoke {
            node: terminal,
            name: String::from("run"),
            arg: Value::Text(String::new()),
        },
    });
    let bytes = d.drain_out();
    let mut events = Vec::new();
    for encoded in bytes.split(|b| *b == 0).filter(|s| !s.is_empty()) {
        let payload = frame::decode(encoded).expect("COBS hop le");
        events.push(decode_event(&payload).expect("Event hop le"));
    }
    assert!(
        events.iter().any(|e| matches!(
            e,
            Event::Rejected {
                action_id: 3,
                reason: RejectReason::App(msg)
            } if msg == "too_long"
        )),
        "lệnh vượt trần phải bị Rejected(App(too_long)): {events:?}"
    );
    assert!(
        events
            .iter()
            .any(|e| matches!(e, Event::Ack { action_id: 2, .. }))
            && events
                .iter()
                .any(|e| matches!(e, Event::Ack { action_id: 4, .. })),
        "hai lệnh hợp lệ phải được Ack: {events:?}"
    );
    assert!(
        events.iter().any(|e| matches!(
            e,
            Event::Rejected {
                action_id: 5,
                reason: RejectReason::App(msg)
            } if msg == "InvalidArgument"
        )),
        "lệnh rỗng phải bị Rejected(App(InvalidArgument)): {events:?}"
    );
    assert_eq!(
        d.pending_terminal_run(),
        b"echo first\necho second\n",
        "lệnh thứ hai nối sau lệnh đầu, lệnh lỗi không ghi đè"
    );
}
