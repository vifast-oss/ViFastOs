// SPDX-License-Identifier: MIT OR Apache-2.0
//! Test host cho bridge G1 (`KT-739`): 0 QEMU, 0 kernel, 0 thay đổi `spec/`.
//!
//! Bốn nhóm: (1) text/khung lẫn nhau không mất khung; (2) khung hỏng chỉ đếm, không panic;
//! (3) `Snapshot` từ guest tới `ClientMirror`; (4) bảng `ps` console → `Snapshot` (đường lui `--ps-cmd`).

use vifast_gateway_core::{ClientMirror, Policy};
use vifast_gateway_hosted::DemoWorkspace;
use vifast_ui_proto::{frame, Actor, Event, Role};
use vifast_uigw::bridge::{
    parse_ps_text, ps_event, ps_snapshot, Bridge, BridgeStats, PsEntry, BRIDGE_ACTOR,
};

fn new_bridge() -> Bridge<DemoWorkspace> {
    Bridge::new(
        DemoWorkspace::new(),
        "ViFastOs Guest",
        150,
        Policy::new(120),
    )
}

fn entry(pid: u64, state: &str, suspended: bool) -> PsEntry {
    PsEntry {
        pid,
        state: String::from(state),
        suspended,
    }
}

const PS_TABLE: &str = "# shell: ps n=2\n  pid=1 state=Running\n  pid=2 state=Ready\n";

#[test]
fn text_and_frames_mixed_keep_both() {
    let mut b = new_bridge();
    let mut stream = Vec::new();
    stream.extend_from_slice(b"shell>\n# shell: ps n=1\n");
    stream.extend(Bridge::<DemoWorkspace>::encode_frame(&ps_event(
        &[entry(1, "Running", false)],
        "ViFastOs Guest",
    )));
    stream.extend_from_slice(b"  pid=1 state=Running\n");

    let ds = b.feed(&stream);
    let st = b.stats();
    assert_eq!(
        st.frames_ok, 1,
        "khung Snapshot lành phải giải mã được (stats={st:?})"
    );
    assert_eq!(st.frames_bad, 0, "không được có khung hỏng (stats={st:?})");
    assert!(ds.is_empty(), "không client nào attach ⇒ không phát");

    let text = String::from_utf8(b.take_text()).expect("text console là UTF-8");
    assert!(text.contains("shell>"), "mất text trước khung: {text:?}");
    assert!(
        text.contains("  pid=1 state=Running"),
        "mất text sau khung: {text:?}"
    );
}

#[test]
fn back_to_back_frames_are_both_decoded() {
    let mut b = new_bridge();
    let mut stream = Vec::new();
    stream.extend(Bridge::<DemoWorkspace>::encode_frame(&ps_event(
        &[entry(1, "Running", false)],
        "ViFastOs Guest",
    )));
    stream.extend(Bridge::<DemoWorkspace>::encode_frame(&ps_event(
        &[entry(3, "Blocked", true)],
        "ViFastOs Guest",
    )));
    b.feed(&stream);
    let st = b.stats();
    assert_eq!(st.frames_ok, 2, "hai khung liền nhau (stats={st:?})");
    assert_eq!(st.frames_bad, 0, "không khung nào được hỏng (stats={st:?})");
}

#[test]
fn corrupt_frame_is_counted_not_fatal() {
    let mut b = new_bridge();
    // COBS hỏng: mã nhóm 5 vượt quá cuối thân khung.
    b.feed(&[0, 5, 1, 0]);
    assert_eq!(b.stats().frames_bad, 1);
    assert_eq!(b.stats().frames_ok, 0);

    // Trạng thái vẫn dùng được: khung lành kế tiếp vào bình thường.
    b.feed_event(&ps_event(&[entry(7, "Ready", false)], "ViFastOs Guest"));
    let st = b.stats();
    assert_eq!(st.frames_ok, 1, "khung lành sau khung hỏng (stats={st:?})");
    assert_eq!(st.frames_bad, 1);
}

#[test]
fn frame_without_leading_nul_is_not_recovered() {
    // Luật kênh: khung **bắt buộc** bắt đầu bằng `0x00`; thiếu byte mở thì body bị coi là text và
    // byte `0x00` cuối khung lại mở một khung mới ⇒ khung mất (đúng rủi ro #5 của recon).
    let mut b = new_bridge();
    let payload = vifast_ui_proto::encode_event(&ps_event(&[entry(9, "Ready", false)], "x"));
    b.feed(&frame::encode(&payload));
    b.feed(b"tail\n");
    let st = b.stats();
    assert_eq!(st.frames_ok, 0, "thiếu `0x00` mở ⇒ không có khung nào");
    let text = String::from_utf8(b.take_text()).expect("text console là UTF-8");
    assert!(
        text.starts_with("tail") || !text.is_empty(),
        "body/đuôi phải rơi vào text, không mất âm thầm: {text:?}"
    );
}

#[test]
fn snapshot_from_guest_reaches_client_mirror() {
    let mut b = new_bridge();
    b.attach(BRIDGE_ACTOR);
    let ds = b.feed_event(&ps_event(
        &[entry(1, "Running", false), entry(5, "Blocked", true)],
        "ViFastOs Guest",
    ));
    assert_eq!(ds.len(), 1, "một client đã attach ⇒ đúng một Delivery");

    let mut mirror = ClientMirror::new();
    assert!(mirror.apply(&ds[0].event), "mirror phải áp được Snapshot");
    let labels: Vec<String> = mirror
        .sorted_nodes()
        .into_iter()
        .filter_map(|n| n.label.clone())
        .collect();
    assert!(
        labels.iter().any(|l| l == "pid=1 state=Running"),
        "mirror thiếu tiến trình 1: {labels:?}"
    );
    assert!(
        labels.iter().any(|l| l == "pid=5 state=Blocked suspended"),
        "mirror thiếu tiến trình 5 (suspended): {labels:?}"
    );
}

#[test]
fn ingest_rejects_invalid_snapshot_without_touching_tree() {
    let mut b = new_bridge();
    let before = b.gateway().tree().len();
    // Gốc trỏ tới NodeId không tồn tại trong ảnh chụp.
    let ev = Event::Snapshot {
        seq: 0,
        root: 42,
        nodes: Vec::new(),
    };
    assert!(b.gateway_mut().ingest(&ev).is_err());
    let after = b.gateway().tree().len();
    assert_eq!(before, after, "Snapshot hỏng không được đổi cây");
}

#[test]
fn parse_ps_table_reads_entries() {
    let entries = parse_ps_text(PS_TABLE);
    assert_eq!(entries.len(), 2);
    assert_eq!(entries[0], entry(1, "Running", false));
    assert_eq!(entries[1], entry(2, "Ready", false));

    let suspended = parse_ps_text("# shell: ps n=1\n  pid=4 state=Blocked suspended\n");
    assert_eq!(suspended, vec![entry(4, "Blocked", true)]);
}

#[test]
fn parse_ps_table_stops_at_next_section() {
    let text = format!("{PS_TABLE}# shell: exit code=0\n  pid=99 state=Ready\n");
    let entries = parse_ps_text(&text);
    assert_eq!(entries.len(), 2, "dòng ngoài bảng không được thành entry");
    assert!(parse_ps_text("không có bảng").is_empty());
    assert!(parse_ps_text("# shell: ps n=0\n").is_empty());
}

#[test]
fn ps_snapshot_builds_root_and_list_items() {
    let entries = parse_ps_text(PS_TABLE);
    let (root, nodes) = ps_snapshot(&entries, "ViFastOs Guest");
    assert_eq!(nodes.len(), 3, "1 gốc + 2 tiến trình");
    let root_node = nodes.iter().find(|n| n.id == root).expect("phải có gốc");
    assert_eq!(root_node.role, Role::Root);
    assert_eq!(root_node.children.len(), 2);
    assert!(nodes
        .iter()
        .filter(|n| n.id != root)
        .all(|n| n.role == Role::ListItem));
}

#[test]
fn stats_line_is_machine_readable() {
    let mut b = new_bridge();
    b.feed_event(&ps_event(&[entry(1, "Running", false)], "ViFastOs Guest"));
    let line = b.stats().line();
    assert!(line.starts_with("# bridge: "), "khuôn dòng: {line}");
    assert!(line.contains("frames_ok=1"), "phải có số khung: {line}");
    let BridgeStats { bytes, .. } = b.stats();
    assert!(bytes > 0, "phải đếm byte kênh");
    assert_eq!(
        Actor::Local,
        BRIDGE_ACTOR,
        "bridge loopback dùng Actor::Local"
    );
}

#[test]
fn hex_frame_line_from_console_is_decoded() {
    // Đúng đường G1 thật: shell in `# shell: ps-frame … hex=…` (text thuần, không byte NUL).
    let mut b = new_bridge();
    b.attach(BRIDGE_ACTOR);
    let mut payload = Vec::new();
    payload.extend_from_slice(&vifast_ui_proto::encode_event(&ps_event(
        &[entry(1, "Running", false), entry(2, "Ready", false)],
        "ViFastOs Guest",
    )));
    let mut wire = vec![0u8];
    wire.extend(frame::encode(&payload));
    let mut hex = String::new();
    for b in &wire {
        hex.push_str(&format!("{b:02x}"));
    }
    let line = format!(
        "shell>\n# shell: ps n=2\n  pid=1 state=Running\n  pid=2 state=Ready\n# shell: ps-frame n=2 bytes={} hex={hex}\n",
        wire.len()
    );
    let mut scanner = vifast_uigw::bridge::HexFrameScanner::new();
    let mut frames = Vec::new();
    assert_eq!(scanner.push(line.as_bytes(), &mut frames), 1);
    let ds = b.feed(&frames[0]);
    assert_eq!(b.stats().frames_ok, 1, "khung hex phải giải được");
    assert_eq!(b.stats().frames_bad, 0);
    assert_eq!(ds.len(), 1, "một client attach ⇒ một Delivery");
    assert!(
        b.take_text().is_empty(),
        "khung hex không được rơi vào text"
    );
}

#[test]
fn hex_scanner_survives_split_reads() {
    let mut payload =
        vifast_ui_proto::encode_event(&ps_event(&[entry(5, "Blocked", true)], "ViFastOs Guest"));
    let mut wire = vec![0u8];
    wire.extend(frame::encode(&payload));
    let mut hex = String::new();
    for b in &wire {
        hex.push_str(&format!("{b:02x}"));
    }
    let line = format!("# shell: ps-frame n=1 bytes={} hex={hex}\n", wire.len());
    let (a, b) = line.split_at(line.len() / 2);
    let mut scanner = vifast_uigw::bridge::HexFrameScanner::new();
    let mut frames = Vec::new();
    assert_eq!(scanner.push(a.as_bytes(), &mut frames), 0);
    assert_eq!(scanner.push(b.as_bytes(), &mut frames), 1);
    assert_eq!(frames.len(), 1);
    payload.clear();
    let _ = payload;
}

#[test]
fn ls_entries_are_read_from_real_log_shape() {
    // Khuôn thật (log QEMU): entry đứng **trước** dòng tổng kết.
    let text = "shell>\n  f hello.elf\n  f u1a.elf\n# shell: ls n=2 path=/\nshell>\n";
    let entries = vifast_uigw::bridge::parse_ls_text(text);
    assert_eq!(entries.len(), 2, "{entries:?}");
    assert_eq!(entries[0].kind, 'f');
    assert_eq!(entries[0].name, "hello.elf");
    assert_eq!(entries[1].name, "u1a.elf");
}

#[test]
fn ls_entries_ignore_unfinished_listing() {
    // Chưa có dòng tổng kết ⇒ chưa phải một lần liệt kê hoàn chỉnh (không dựng nửa chừng).
    let text = "  f a.txt\n  d sub\n";
    assert!(vifast_uigw::bridge::parse_ls_text(text).is_empty());
    // Hai lần liệt kê liên tiếp ⇒ lấy lần **cuối** (đang hiển thị gần nhất).
    let text = "  f a.txt\n# shell: ls n=1 path=/\n  d sub\n# shell: ls n=1 path=/d\n";
    let entries = vifast_uigw::bridge::parse_ls_text(text);
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].name, "sub");
}

#[test]
fn ls_count_distinguishes_empty_from_unfinished() {
    // Chưa có dòng tổng kết ⇒ `None` (không được "đoán" là rỗng).
    assert_eq!(vifast_uigw::bridge::parse_ls_count("  f a.txt\n"), None);
    // Rỗng thật ⇒ `Some(0)`.
    assert_eq!(
        vifast_uigw::bridge::parse_ls_count("shell>\n# shell: ls n=0 path=/\n"),
        Some(0)
    );
    // Nhiều lần ⇒ lấy lần cuối.
    assert_eq!(
        vifast_uigw::bridge::parse_ls_count(
            "# shell: ls n=2 path=/\n  f a\n# shell: ls n=1 path=/d\n"
        ),
        Some(1)
    );
}
