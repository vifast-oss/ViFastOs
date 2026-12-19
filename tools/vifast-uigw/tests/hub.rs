// SPDX-License-Identifier: MIT OR Apache-2.0
//! Test G1-a2 (`KT-739`): `Snapshot` dựng từ console guest đi vào **server thật** rồi client WS
//! (đúng đường browser dùng) đọc được danh sách tiến trình. 0 QEMU, 0 kernel.

use std::io::{Read, Write};
use std::thread;
use std::time::Duration;

use vifast_gateway_core::{DemoWorkspace, Policy};
use vifast_ui_proto::{frame, Actor};
use vifast_uigw::bridge::{parse_ps_text, ps_event, Bridge, BRIDGE_ACTOR};
use vifast_uigw::client::GatewayClient;
use vifast_uigw::server::HostedServer;

const PS_TABLE: &str = "# shell: ps n=2\n  pid=1 state=Running\n  pid=7 state=Blocked suspended\n";

#[test]
fn server_snapshot_from_console_reaches_ws_client() {
    let srv = HostedServer::start("127.0.0.1:0", 100).expect("khởi động server");
    let entries = parse_ps_text(PS_TABLE);
    assert_eq!(entries.len(), 2, "bảng ps phải đọc được 2 dòng");
    assert_eq!(
        srv.ingest_events(vec![ps_event(&entries, "ViFastOs Guest")]),
        1,
        "phải áp được một Snapshot"
    );

    let addr = srv.addr().to_string();
    let mut cli = GatewayClient::connect(&addr, "local", 0).expect("kết nối WS");
    cli.attach(None).expect("attach");
    let labels: Vec<String> = cli
        .mirror
        .sorted_nodes()
        .into_iter()
        .filter_map(|n| n.label.clone())
        .collect();
    assert!(
        labels.iter().any(|l| l == "pid=1 state=Running"),
        "client thiếu tiến trình 1: {labels:?}"
    );
    assert!(
        labels.iter().any(|l| l == "pid=7 state=Blocked suspended"),
        "client thiếu tiến trình treo: {labels:?}"
    );
}

#[test]
fn server_ignores_invalid_event_but_keeps_serving() {
    let srv = HostedServer::start("127.0.0.1:0", 100).expect("khởi động server");
    // Snapshot hỏng (gốc không tồn tại) ⇒ 0 sự kiện áp được, server vẫn phục vụ.
    let bad = vifast_ui_proto::Event::Snapshot {
        seq: 0,
        root: 999,
        nodes: Vec::new(),
    };
    assert_eq!(srv.ingest_events(vec![bad]), 0);
    let addr = srv.addr().to_string();
    let mut cli = GatewayClient::connect(&addr, "local", 0).expect("kết nối WS");
    cli.attach(None).expect("attach");
    assert!(
        cli.mirror
            .sorted_nodes()
            .iter()
            .all(|n| n.label.as_deref() != Some("pid=1 state=Running")),
        "Snapshot hỏng không được làm bẩn cây"
    );
}

#[test]
fn bridge_events_forwarded_to_server_keep_pid_data() {
    // Đúng đường G1: guest phát khung → Bridge (gateway riêng) → lấy `Delivery.event` → server.
    let srv = HostedServer::start("127.0.0.1:0", 100).expect("khởi động server");
    let mut bridge = Bridge::new(
        DemoWorkspace::new(),
        "ViFastOs Guest",
        150,
        Policy::new(120),
    );
    let _client = bridge.attach(BRIDGE_ACTOR);
    let payload =
        vifast_ui_proto::encode_event(&ps_event(&parse_ps_text(PS_TABLE), "ViFastOs Guest"));
    let mut stream = vec![0u8];
    stream.extend(frame::encode(&payload));
    let deliveries = bridge.feed(&stream);
    assert_eq!(deliveries.len(), 1, "một client attach ⇒ một Delivery");
    let events: Vec<_> = deliveries.into_iter().map(|d| d.event).collect();
    assert_eq!(srv.ingest_events(events), 1);

    let addr = srv.addr().to_string();
    let mut cli = GatewayClient::connect(&addr, "remote", 3).expect("kết nối WS");
    cli.attach(None).expect("attach");
    let labels: Vec<String> = cli
        .mirror
        .sorted_nodes()
        .into_iter()
        .filter_map(|n| n.label.clone())
        .collect();
    assert!(labels.iter().any(|l| l.starts_with("pid=7 ")), "{labels:?}");
    assert_eq!(bridge.stats().frames_ok, 1, "bridge phải đếm khung thật");
    assert_eq!(Actor::Local, BRIDGE_ACTOR);
}

// ------------------------------------------------------------------ G2-hosted: console ↔ terminal

use std::sync::{Arc, Mutex};

use vifast_gateway_core::CommandSink;
use vifast_ui_proto::{Action, Role, Value};

struct CaptureSink(Arc<Mutex<Vec<String>>>);

impl CommandSink for CaptureSink {
    fn send_command(&mut self, cmd: &str) {
        self.0.lock().expect("khoá sink").push(String::from(cmd));
    }
}

fn terminal_value(cli: &GatewayClient) -> String {
    let term = cli
        .mirror
        .sorted_nodes()
        .into_iter()
        .find(|n| n.role == Role::Terminal)
        .expect("phải có nút Terminal");
    match term.value {
        Value::Text(t) => t,
        other => panic!("Terminal phải là text, gặp {other:?}"),
    }
}

#[test]
fn console_text_lands_in_terminal_node() {
    let srv = HostedServer::start("127.0.0.1:0", 100).expect("server");
    let addr = srv.addr().to_string();
    let mut cli = GatewayClient::connect(&addr, "local", 0).expect("kết nối WS");
    cli.attach(None).expect("attach");

    assert_eq!(srv.append_console("# boot ok\n"), 1);
    let ev = cli.recv_event().expect("phải nhận Upsert console");
    assert!(
        matches!(ev, vifast_ui_proto::Event::Upsert { .. }),
        "kỳ vọng Upsert, gặp {ev:?}"
    );
    let text = terminal_value(&cli);
    assert!(
        text.contains("# boot ok"),
        "nút Terminal thiếu log: {text:?}"
    );
}

#[test]
fn terminal_command_goes_to_console_sink_not_demo() {
    let srv = HostedServer::start("127.0.0.1:0", 100).expect("server");
    let log = Arc::new(Mutex::new(Vec::new()));
    srv.set_command_sink(Box::new(CaptureSink(Arc::clone(&log))));

    let addr = srv.addr().to_string();
    let mut cli = GatewayClient::connect(&addr, "local", 0).expect("kết nối WS");
    cli.attach(None).expect("attach");
    cli.request_write().expect("xin lease");
    let term = cli.find_by_role(Role::Terminal).expect("nút Terminal");
    cli.send(
        None,
        Action::Invoke {
            node: term,
            name: String::from("run"),
            arg: Value::Text(String::from("ps")),
        },
    )
    .expect("gửi lệnh");

    // Đọc tới `Ack` — lệnh đã đi qua policy/lease của gateway.
    loop {
        let ev = cli.recv_event().expect("phải nhận phản hồi");
        if matches!(ev, vifast_ui_proto::Event::Ack { .. }) {
            break;
        }
        assert!(
            !matches!(ev, vifast_ui_proto::Event::Rejected { .. }),
            "lệnh bị từ chối: {ev:?}"
        );
    }
    assert_eq!(
        log.lock().expect("khoá sink").as_slice(),
        &[String::from("ps")],
        "lệnh phải ra console guest, không chạy demo cục bộ"
    );
}

#[test]
fn console_scrollback_is_capped() {
    let srv = HostedServer::start("127.0.0.1:0", 100).expect("server");
    let addr = srv.addr().to_string();
    let mut cli = GatewayClient::connect(&addr, "local", 0).expect("kết nối WS");
    cli.attach(None).expect("attach");
    for _ in 0..64 {
        assert_eq!(srv.append_console(&"x".repeat(1024)), 1);
    }
    let text = terminal_value(&cli);
    assert!(
        text.len() <= 32 * 1024,
        "scrollback phải bị cắt theo trần, gặp {} B",
        text.len()
    );
}

// ------------------------------------------------------------------ adapter: giữ Terminal khi ps tới

#[test]
fn guest_snapshot_keeps_terminal_and_builds_processes_window() {
    let srv = HostedServer::start("127.0.0.1:0", 100).expect("server");
    assert_eq!(srv.append_console("boot ok\n"), 1);
    assert_eq!(
        srv.ingest_guest_snapshot(&ps_event(&parse_ps_text(PS_TABLE), "ViFastOs Guest")),
        2,
        "phải áp 2 tiến trình từ Snapshot của guest"
    );
    // Client attach **sau** hai thao tác ⇒ nhận Snapshot cuối của cây (không phải chờ Upsert).
    let addr = srv.addr().to_string();
    let mut cli = GatewayClient::connect(&addr, "local", 0).expect("kết nối WS");
    cli.attach(None).expect("attach");
    let nodes = cli.mirror.sorted_nodes();
    let term = nodes
        .iter()
        .find(|n| n.role == Role::Terminal)
        .expect("Terminal phải còn sau Snapshot của guest");
    match &term.value {
        Value::Text(t) => assert!(t.contains("boot ok"), "mất scrollback: {t:?}"),
        other => panic!("Terminal phải là text, gặp {other:?}"),
    }
    let win = nodes
        .iter()
        .find(|n| n.role == Role::Window && n.label.as_deref() == Some("Processes"))
        .expect("phải có cửa sổ Processes");
    assert!(
        !win.children.is_empty(),
        "cửa sổ Processes phải có List con"
    );
    let labels: Vec<&str> = nodes.iter().filter_map(|n| n.label.as_deref()).collect();
    assert!(labels.contains(&"pid=1 state=Running"), "{labels:?}");
}

#[test]
fn guest_snapshot_replaces_items_without_duplicating() {
    let srv = HostedServer::start("127.0.0.1:0", 100).expect("server");
    let first = ps_event(&parse_ps_text(PS_TABLE), "ViFastOs Guest");
    assert_eq!(srv.ingest_guest_snapshot(&first), 2);
    let second = ps_event(
        &[vifast_uigw::bridge::PsEntry {
            pid: 9,
            state: String::from("Ready"),
            suspended: false,
        }],
        "ViFastOs Guest",
    );
    assert_eq!(srv.ingest_guest_snapshot(&second), 1);
    // Client mới nhận Snapshot **sau cùng** ⇒ thấy đúng trạng thái (không phải đọc delta).
    let addr = srv.addr().to_string();
    let mut cli = GatewayClient::connect(&addr, "local", 0).expect("kết nối WS");
    cli.attach(None).expect("attach");
    let labels: Vec<String> = cli
        .mirror
        .sorted_nodes()
        .into_iter()
        .filter_map(|n| n.label)
        .collect();
    assert!(
        labels.iter().any(|l| l == "pid=9 state=Ready"),
        "{labels:?}"
    );
    assert!(
        !labels.iter().any(|l| l == "pid=1 state=Running"),
        "item cũ phải bị xoá: {labels:?}"
    );
}

#[test]
fn guest_files_build_window_and_keep_terminal() {
    let srv = HostedServer::start("127.0.0.1:0", 100).expect("server");
    assert_eq!(srv.append_console("boot ok\n"), 1);
    let entries =
        vifast_uigw::bridge::parse_ls_text("  f hello.elf\n  d sub\n# shell: ls n=2 path=/\n");
    assert_eq!(srv.ingest_guest_files(&entries), 2);
    let addr = srv.addr().to_string();
    let mut cli = GatewayClient::connect(&addr, "local", 0).expect("kết nối WS");
    cli.attach(None).expect("attach");
    let nodes = cli.mirror.sorted_nodes();
    assert!(
        nodes.iter().any(|n| n.role == Role::Terminal),
        "Terminal phải còn"
    );
    let win = nodes
        .iter()
        .find(|n| n.role == Role::Window && n.label.as_deref() == Some("Files (guest)"))
        .expect("phải có cửa sổ Files (guest)");
    assert!(!win.children.is_empty());
    let labels: Vec<&str> = nodes.iter().filter_map(|n| n.label.as_deref()).collect();
    assert!(labels.contains(&"f hello.elf"), "{labels:?}");
    assert!(labels.contains(&"d sub"), "{labels:?}");
}

#[test]
fn audit_jsonl_lists_allowed_terminal_command() {
    let srv = HostedServer::start("127.0.0.1:0", 100).expect("server");
    let addr = srv.addr().to_string();
    let mut cli = GatewayClient::connect(&addr, "local", 0).expect("kết nối WS");
    cli.attach(None).expect("attach");
    cli.request_write().expect("xin quyền ghi");
    let ev = cli.run_terminal_cmd("ls").expect("gửi lệnh terminal");
    let _ = ev;
    let mut jsonl = String::new();
    for _ in 0..40 {
        jsonl = srv.audit_jsonl();
        if jsonl.contains("\"summary\":\"run\"") {
            break;
        }
        thread::sleep(Duration::from_millis(25));
    }
    assert!(
        jsonl.contains("\"outcome\":\"allowed\""),
        "audit: {jsonl:?}"
    );
    assert!(jsonl.contains("\"actor\":\"local\""), "audit: {jsonl:?}");
    assert!(jsonl.contains("\"seq\":"), "audit: {jsonl:?}");
}

fn fetch_text(addr: &str, path: &str) -> String {
    let mut sock = std::net::TcpStream::connect(addr).expect("mở TCP");
    sock.write_all(
        format!("GET {path} HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n").as_bytes(),
    )
    .expect("gửi request");
    let mut raw = String::new();
    sock.read_to_string(&mut raw).expect("đọc đáp án");
    raw
}

#[test]
fn http_audit_route_serves_jsonl() {
    let srv = HostedServer::start("127.0.0.1:0", 100).expect("server");
    let addr = srv.addr().to_string();
    let mut cli = GatewayClient::connect(&addr, "local", 0).expect("kết nối WS");
    cli.attach(None).expect("attach");
    cli.request_write().expect("xin quyền ghi");
    cli.run_terminal_cmd("help").expect("gửi lệnh");
    let mut sock = std::net::TcpStream::connect(&addr).expect("mở TCP");
    use std::io::{Read, Write};
    sock.write_all(b"GET /audit HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n")
        .expect("gửi request");
    let mut raw = String::new();
    sock.read_to_string(&mut raw).expect("đọc đáp án");
    assert!(raw.starts_with("HTTP/1.1 200 OK"), "{raw}");
    assert!(raw.contains("application/x-ndjson"), "{raw}");
    assert!(raw.contains("\"outcome\":\"allowed\""), "{raw}");

    // Trang chủ phải có hai bảng mới (cây ngữ nghĩa + kiểm toán) — thứ người dùng thấy.
    let mut sock = std::net::TcpStream::connect(&addr).expect("mở TCP");
    sock.write_all(b"GET / HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n")
        .expect("gửi request");
    let mut html = String::new();
    sock.read_to_string(&mut html).expect("đọc HTML");
    assert!(
        html.contains("id=\"tree\""),
        "trang thiếu bảng cây ngữ nghĩa"
    );
    assert!(html.contains("id=\"audit\""), "trang thiếu bảng kiểm toán");
    // Hai tệp tĩnh của web (JS) phải được phục vụ đúng content-type — trước đây chưa test nào chạm.
    for (path, ctype) in [
        ("/app.js", "application/javascript"),
        ("/proto.js", "application/javascript"),
    ] {
        let mut sock = std::net::TcpStream::connect(&addr).expect("mở TCP");
        sock.write_all(
            format!("GET {path} HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n").as_bytes(),
        )
        .expect("gửi request");
        let mut raw = String::new();
        sock.read_to_string(&mut raw).expect("đọc đáp án");
        assert!(raw.starts_with("HTTP/1.1 200 OK"), "{path}: {raw}");
        assert!(
            raw.contains(ctype),
            "{path} thiếu content-type {ctype}: {raw}"
        );
    }
    // Khoá khớp tĩnh web↔server: mọi id trong HTML đúng một lần. **KT-860** — app.js vẽ cây theo
    // Role trong `#windows`, không còn panel hard-code theo nhãn cửa sổ.
    for id in [
        "status",
        "lease",
        "seq",
        "role",
        "btn-lease",
        "btn-release",
        "confirm-box",
        "term-size",
        "btn-term-max",
        "term-out",
        "term-form",
        "term-in",
        "btn-run",
        "run-error",
        "file-form",
        "file-new",
        "btn-file-create",
        "guest-cwd",
        "btn-guest-up",
        "guest-mkdir-form",
        "guest-mkdir-name",
        "btn-guest-mkdir",
        "guest-create-form",
        "guest-create-name",
        "guest-create-text",
        "btn-guest-create",
        "guest-rename-form",
        "guest-rename-info",
        "guest-rename-to",
        "btn-guest-rename",
        "guest-save-form",
        "guest-edit-text",
        "btn-guest-save",
        "guest-error",
        "app-form",
        "app-spawn",
        "btn-app-spawn",
        "windows",
        "tree",
        "audit",
        "log",
    ] {
        assert_eq!(
            html.matches(&format!("id=\"{id}\"")).count(),
            1,
            "id={id} phải đúng một lần"
        );
    }
    let appjs = fetch_text(&addr, "/app.js");
    // **KT-860** — thay panel hard-code bằng renderer cây theo Role: không dò nhãn cửa sổ; mọi
    // Role (kể cả Unknown) có renderer và cửa sổ/app mới tự hiện trong `#windows`.
    for old in [
        "findWindowByLabel",
        "renderGuestWindow",
        "findGuestFilesList",
    ] {
        assert!(
            !appjs.contains(old),
            "app.js còn dò cửa sổ theo nhãn: {old}"
        );
    }
    for role in [
        "Root",
        "Window",
        "Terminal",
        "List",
        "ListItem",
        "Button",
        "TextField",
        "Label",
        "Group",
    ] {
        assert!(
            appjs.contains(&format!("'{role}'")),
            "app.js thiếu renderer cho Role::{role}"
        );
    }
    assert!(
        appjs.contains("Unknown"),
        "app.js thiếu xử lý Role::Unknown"
    );
    assert!(
        html.contains("id=\"windows\""),
        "trang thiếu #windows cho cây ngữ nghĩa generic"
    );
}

#[test]
fn http_audit_route_since_cat_dung_phan_sau_moc() {
    // C: `/audit` không query = toàn bộ (như cũ); `?since=N` (N = số bản ghi đã nhận) chỉ trả các
    // bản ghi có chỉ số ≥ N để web poll delta thay vì tải lại cả nhật ký mỗi 2 s.
    let srv = HostedServer::start("127.0.0.1:0", 100).expect("server");
    let addr = srv.addr().to_string();
    let mut cli = GatewayClient::connect(&addr, "local", 0).expect("kết nối WS");
    cli.attach(None).expect("attach");
    cli.request_write().expect("xin quyền ghi");
    cli.run_terminal_cmd("help").expect("gửi lệnh 1");
    cli.run_terminal_cmd("echo moc-since").expect("gửi lệnh 2");

    let body_of = |raw: &str| -> String {
        raw.split_once("\r\n\r\n")
            .map(|(_, b)| String::from(b))
            .unwrap_or_default()
    };
    let raw_all = fetch_text(&addr, "/audit");
    assert!(raw_all.starts_with("HTTP/1.1 200 OK"), "{raw_all}");
    assert!(raw_all.contains("application/x-ndjson"), "{raw_all}");
    let all = body_of(&raw_all);
    let lines: Vec<&str> = all.lines().filter(|l| !l.is_empty()).collect();
    assert!(lines.len() >= 2, "cần ≥2 bản ghi audit: {all:?}");
    assert!(
        lines.iter().any(|l| l.contains("moc-since")),
        "audit thiếu lệnh 2: {all:?}"
    );

    let total = lines.len();
    let tail = body_of(&fetch_text(&addr, &format!("/audit?since={}", total - 1)));
    let tail_lines: Vec<&str> = tail.lines().filter(|l| !l.is_empty()).collect();
    assert_eq!(
        tail_lines,
        vec![lines[total - 1]],
        "since={} phải chỉ trả đúng dòng cuối (total={total}): {tail:?}",
        total - 1
    );
    assert_eq!(
        body_of(&fetch_text(&addr, &format!("/audit?since={total}"))),
        "",
        "since=total phải rỗng (không có bản ghi mới)"
    );
    assert_eq!(
        body_of(&fetch_text(&addr, "/audit?since=0")),
        all,
        "since=0 phải trả toàn bộ như cũ"
    );
    assert_eq!(
        body_of(&fetch_text(&addr, "/audit?since=khong-phai-so")),
        all,
        "since hỏng ⇒ trả toàn bộ (không mất bằng chứng)"
    );
}

// ------------------------------------------------------------------ G3: hai client + resume

#[test]
fn two_clients_see_same_console_updates() {
    let srv = HostedServer::start("127.0.0.1:0", 100).expect("server");
    let addr = srv.addr().to_string();
    let mut a = GatewayClient::connect(&addr, "local", 0).expect("client A");
    a.attach(None).expect("A attach");
    let mut b = GatewayClient::connect(&addr, "remote", 2).expect("client B");
    b.attach(None).expect("B attach");

    srv.append_console("dong-1\n");
    for cli in [&mut a, &mut b] {
        let ev = cli.recv_event().expect("nhận Upsert");
        assert!(
            matches!(ev, vifast_ui_proto::Event::Upsert { .. }),
            "phải là Upsert: {ev:?}"
        );
    }
    for cli in [&a, &b] {
        assert!(
            terminal_value(cli).contains("dong-1"),
            "cả hai tab phải thấy cùng nội dung: {:?}",
            terminal_value(cli)
        );
    }
}

#[test]
fn client_resumes_with_last_seq_after_reconnect() {
    let srv = HostedServer::start("127.0.0.1:0", 100).expect("server");
    let addr = srv.addr().to_string();
    let mut a = GatewayClient::connect(&addr, "local", 0).expect("client A");
    a.attach(None).expect("A attach");
    srv.append_console("truoc-khi-mat-mang\n");
    let ev = a.recv_event().expect("Upsert đầu");
    let last_seq = match ev {
        vifast_ui_proto::Event::Upsert { seq, .. } => seq,
        other => panic!("cần Upsert, gặp {other:?}"),
    };
    drop(a);

    // Tab cũ nối lại: `last_seq` trùng seq hiện tại ⇒ gateway **không** gửi lại Snapshot, chỉ Ack;
    // đúng ý đồ "giữ trạng thái trong trang, chỉ xin phần thiếu" (G3).
    let mut c = GatewayClient::connect(&addr, "local", 0).expect("client C");
    let first = c.attach(Some(last_seq)).expect("C attach với last_seq");
    assert!(
        matches!(first, vifast_ui_proto::Event::Ack { .. }),
        "resume cùng seq phải là Ack, gặp {first:?}"
    );
    assert!(
        c.mirror.sorted_nodes().is_empty(),
        "resume cùng seq **không** được gửi Snapshot (trang giữ trạng thái của nó)"
    );

    // Sự kiện mới ⇒ chỉ phát **delta** đúng seq kế tiếp.
    srv.append_console("sau-khi-noi-lai\n");
    let ev = c.recv_event().expect("Upsert sau resume");
    match &ev {
        vifast_ui_proto::Event::Upsert { seq, .. } => {
            assert_eq!(*seq, last_seq + 1, "delta phải liền mạch")
        }
        other => panic!("cần Upsert delta, gặp {other:?}"),
    }
}

#[test]
fn stale_last_seq_falls_back_to_snapshot() {
    let srv = HostedServer::start("127.0.0.1:0", 100).expect("server");
    let addr = srv.addr().to_string();
    // Đẩy log vượt trần `MAX_EVENT_LOG` (256) để mốc đầu bị đẩy khỏi cửa sổ.
    for i in 0..300 {
        srv.append_console(&format!("dong-{i}\n"));
    }
    let mut c = GatewayClient::connect(&addr, "remote", 5).expect("client C");
    let ack = c
        .attach(Some(1))
        .expect("attach với last_seq đã rơi khỏi log");
    assert!(matches!(ack, vifast_ui_proto::Event::Ack { .. }), "{ack:?}");
    // `attach` trả Ack (client bỏ qua delta/Snapshot khi chờ Ack) ⇒ kiểm **hiệu ứng**: mirror có cây
    // nghĩa là gateway đã gửi Snapshot đầy đủ.
    assert!(
        c.mirror
            .sorted_nodes()
            .iter()
            .any(|n| n.role == Role::Terminal),
        "last_seq ngoài cửa sổ log phải dựng lại cây bằng Snapshot"
    );
}

#[test]
fn guest_file_open_routes_to_cat_and_updates_preview() {
    use vifast_gateway_core::CommandSink;

    struct Collector(std::sync::mpsc::Sender<String>);
    impl CommandSink for Collector {
        fn send_command(&mut self, cmd: &str) {
            if self.0.send(String::from(cmd)).is_err() {
                eprintln!("collector: kênh đã đóng");
            }
        }
    }

    let srv = HostedServer::start("127.0.0.1:0", 100).expect("server");
    let (tx, rx) = std::sync::mpsc::channel::<String>();
    srv.set_command_sink(Box::new(Collector(tx)));
    let addr = srv.addr().to_string();
    let entries = vifast_uigw::bridge::parse_ls_text("  f hello.elf\n# shell: ls n=1 path=/\n");
    assert_eq!(srv.ingest_guest_files(&entries), 1);

    let mut cli = GatewayClient::connect(&addr, "local", 0).expect("client");
    cli.attach(None).expect("attach");
    let item = cli
        .mirror
        .sorted_nodes()
        .into_iter()
        .find(|n| n.label.as_deref() == Some("f hello.elf"))
        .expect("phải có mục f hello.elf");
    cli.request_write().expect("xin quyền ghi");
    let ev = cli
        .call(
            None,
            vifast_ui_proto::Action::Invoke {
                node: item.id,
                name: String::from("open"),
                arg: vifast_ui_proto::Value::None,
            },
        )
        .expect("gửi open");
    assert!(
        matches!(ev, vifast_ui_proto::Event::Ack { .. }),
        "mở phải được chấp nhận: {ev:?}"
    );
    let cmd = rx
        .recv_timeout(Duration::from_secs(2))
        .unwrap_or_else(|_| panic!("phải chuyển thành lệnh shell; event={ev:?}"));
    assert_eq!(cmd, "cat /hello.elf", "lệnh phải là cat trên guest");
    // Sau open, Preview phải mang **value** nói rõ nội dung nằm ở Terminal — không giữ nội dung demo cũ.
    let preview = cli
        .mirror
        .sorted_nodes()
        .into_iter()
        .find(|n| {
            n.label
                .as_deref()
                .is_some_and(|l| l.starts_with("Preview: /hello.elf"))
        })
        .expect("Preview phải trỏ tới tệp vừa mở");
    match &preview.value {
        vifast_ui_proto::Value::Text(t) => assert!(
            t.contains("Terminal"),
            "giá trị Preview phải chỉ sang Terminal: {t:?}"
        ),
        other => panic!("Preview phải là Text, gặp {other:?}"),
    }
}

#[test]
fn guest_file_delete_routes_to_shell_command() {
    use vifast_gateway_core::CommandSink;

    struct Collector(std::sync::mpsc::Sender<String>);
    impl CommandSink for Collector {
        fn send_command(&mut self, cmd: &str) {
            // Kênh chỉ đóng khi test kết thúc; lỗi gửi ở đây không phải điều cần khẳng định.
            if self.0.send(String::from(cmd)).is_err() {
                eprintln!("collector: kênh đã đóng");
            }
        }
    }

    let srv = HostedServer::start("127.0.0.1:0", 100).expect("server");
    let (tx, rx) = std::sync::mpsc::channel::<String>();
    srv.set_command_sink(Box::new(Collector(tx)));
    let addr = srv.addr().to_string();
    let entries = vifast_uigw::bridge::parse_ls_text("  f hello.elf\n# shell: ls n=1 path=/\n");
    assert_eq!(srv.ingest_guest_files(&entries), 1);

    let mut cli = GatewayClient::connect(&addr, "local", 0).expect("client");
    cli.attach(None).expect("attach");
    let item = cli
        .mirror
        .sorted_nodes()
        .into_iter()
        .find(|n| n.label.as_deref() == Some("f hello.elf"))
        .expect("phải có mục f hello.elf");
    assert!(
        item.actions.iter().any(|a| a == "delete"),
        "mục tệp guest phải có hành động delete: {:?}",
        item.actions
    );
    cli.request_write().expect("xin quyền ghi");
    let ev = cli
        .call(
            None,
            vifast_ui_proto::Action::Invoke {
                node: item.id,
                name: String::from("delete"),
                arg: vifast_ui_proto::Value::None,
            },
        )
        .expect("gửi delete");
    assert!(
        matches!(ev, vifast_ui_proto::Event::Ack { .. }),
        "xoá phải được chấp nhận: {ev:?}"
    );
    let cmd = rx
        .recv_timeout(Duration::from_secs(2))
        .unwrap_or_else(|_| panic!("phải chuyển thành lệnh shell; event={ev:?}"));
    assert_eq!(cmd, "rm /hello.elf", "lệnh phải là rm trên guest");
}

#[test]
fn agent_rate_limit_rejects_extra_actions() {
    use vifast_gateway_core::CommandSink;

    struct NullSink;
    impl CommandSink for NullSink {
        fn send_command(&mut self, _cmd: &str) {}
    }

    let srv = HostedServer::start("127.0.0.1:0", 100).expect("server");
    srv.set_command_sink(Box::new(NullSink));
    let addr = srv.addr().to_string();
    let mut cli = GatewayClient::connect(&addr, "agent", 7).expect("client agent");
    cli.attach(None).expect("attach");
    cli.request_write().expect("xin quyền ghi");
    let term = cli.find_by_role(Role::Terminal).expect("có Terminal");
    let mut ok = 0u32;
    let mut limited = 0u32;
    for k in 0..35u32 {
        let ev = cli.call(
            None,
            vifast_ui_proto::Action::Invoke {
                node: term,
                name: String::from("run"),
                arg: vifast_ui_proto::Value::Text(format!("echo spam-{k}")),
            },
        );
        match ev {
            Ok(vifast_ui_proto::Event::Ack { .. }) => ok += 1,
            Ok(vifast_ui_proto::Event::Rejected { reason, .. }) => {
                assert_eq!(
                    reason,
                    vifast_ui_proto::RejectReason::RateLimited,
                    "chỉ hạn mức mới được từ chối ở đây"
                );
                limited += 1;
            }
            Ok(other) => panic!("sự kiện lạ: {other:?}"),
            Err(e) => panic!("lỗi gửi: {e}"),
        }
    }
    assert_eq!(ok, 30, "agent mặc định được 30 hành động/cửa sổ");
    assert_eq!(limited, 5, "phần vượt hạn mức phải bị chặn");
    let audit = srv.audit_jsonl();
    assert!(
        audit.contains("\"outcome\":\"rejected:"),
        "audit phải ghi lần bị chặn: {audit}"
    );
    assert!(
        audit.matches("\"outcome\":\"allowed\"").count() == 30,
        "audit phải có đúng 30 lần allowed: {audit}"
    );
}

#[test]
fn destructive_action_needs_local_confirmation_then_applies() {
    let srv = HostedServer::start("127.0.0.1:0", 100).expect("server");
    let addr = srv.addr().to_string();
    // Người vận hành (`local`) phải attach **trước** để nhận `ConfirmRequest`.
    let mut local = GatewayClient::connect(&addr, "local", 0).expect("local");
    local.attach(None).expect("local attach");

    let mut agent = GatewayClient::connect(&addr, "agent", 7).expect("agent");
    agent.attach(None).expect("agent attach");
    agent.request_write().expect("agent lease");
    let item = agent
        .mirror
        .sorted_nodes()
        .into_iter()
        .find(|n| n.label.as_deref() == Some("README.txt"))
        .expect("phải có README.txt");
    let ticket = match agent.call(
        Some(item.version),
        vifast_ui_proto::Action::Invoke {
            node: item.id,
            name: String::from("delete"),
            arg: vifast_ui_proto::Value::None,
        },
    ) {
        Ok(vifast_ui_proto::Event::Rejected {
            reason: vifast_ui_proto::RejectReason::NeedsConfirmation { ticket },
            ..
        }) => ticket,
        other => panic!("hành động phá huỷ phải chờ xác nhận, gặp {other:?}"),
    };

    let mut seen_confirm = false;
    for _ in 0..8 {
        match local.recv_event() {
            Ok(vifast_ui_proto::Event::ConfirmRequest {
                ticket: t, summary, ..
            }) => {
                assert_eq!(t, ticket);
                assert!(summary.contains("delete"), "summary: {summary}");
                seen_confirm = true;
                break;
            }
            Ok(_) => {}
            Err(e) => panic!("local không nhận được ConfirmRequest: {e}"),
        }
    }
    assert!(seen_confirm, "phải có ConfirmRequest cho local");

    // Chưa duyệt thì tệp còn nguyên.
    assert!(
        agent
            .mirror
            .sorted_nodes()
            .iter()
            .any(|n| n.label.as_deref() == Some("README.txt")),
        "chưa duyệt thì tệp phải còn"
    );

    local
        .call(
            None,
            vifast_ui_proto::Action::Session(vifast_ui_proto::SessionOp::Confirm {
                ticket,
                approve: true,
            }),
        )
        .expect("duyệt");
    // `call` ở trên đã đọc hết sự kiện tới `Ack` và áp chúng vào mirror ⇒ kiểm **hiệu ứng** trên mirror
    // (Remove nằm trong đó), không chờ thêm một Remove nữa.
    assert!(
        local.mirror.sorted_nodes().iter().all(|n| n.id != item.id),
        "duyệt xong phải xoá nút README.txt khỏi mirror"
    );
    assert!(
        srv.audit_jsonl().contains("\"outcome\":\"confirmed:"),
        "audit phải ghi confirmed: {}",
        srv.audit_jsonl()
    );
}

#[test]
fn guest_files_window_is_cleared_when_listing_becomes_empty() {
    let srv = HostedServer::start("127.0.0.1:0", 100).expect("server");
    let entries = vifast_uigw::bridge::parse_ls_text("  f hello.elf\n# shell: ls n=1 path=/\n");
    assert_eq!(srv.ingest_guest_files(&entries), 1);
    assert_eq!(
        srv.ingest_guest_files(&[]),
        0,
        "danh sách rỗng phải xoá mục cũ (không thêm mục nào)"
    );
    let addr = srv.addr().to_string();
    let mut cli = GatewayClient::connect(&addr, "local", 0).expect("client");
    cli.attach(None).expect("attach");
    let win = cli
        .mirror
        .sorted_nodes()
        .into_iter()
        .find(|n| n.role == Role::Window && n.label.as_deref() == Some("Files (guest)"))
        .expect("cửa sổ phải còn");
    let list = win.children.first().copied().expect("List con");
    let list_node = cli
        .mirror
        .sorted_nodes()
        .into_iter()
        .find(|n| n.id == list)
        .expect("nút List");
    assert!(
        list_node.children.is_empty(),
        "sau khi rỗng, mục cũ phải bị xoá: {:?}",
        list_node.children
    );
}

#[test]
fn guest_files_reingest_does_not_leak_registry() {
    let srv = HostedServer::start("127.0.0.1:0", 100).expect("server");
    let entries =
        vifast_uigw::bridge::parse_ls_text("  f hello.elf\n  d sub\n# shell: ls n=2 path=/\n");
    assert_eq!(srv.ingest_guest_files(&entries), 2);
    assert_eq!(srv.ingest_guest_files(&entries), 2);
    assert_eq!(
        srv.guest_files_len(),
        2,
        "re-ingest `ls` phải thay entry cũ trong map guest_files, không cộng dồn vô hạn"
    );
}

#[test]
fn reattach_outside_event_window_gets_snapshot() {
    let srv = HostedServer::start("127.0.0.1:0", 100).expect("server");
    let addr = srv.addr().to_string();
    let mut b1 = GatewayClient::connect(&addr, "remote", 2).expect("B1");
    let last_seq = match b1.attach(None).expect("attach B1") {
        vifast_ui_proto::Event::Ack { seq, .. } => seq,
        other => panic!("chờ Ack, gặp {other:?}"),
    };
    drop(b1);

    let mut a = GatewayClient::connect(&addr, "local", 0).expect("A");
    a.attach(None).expect("attach A");
    a.request_write().expect("lease A");
    // 300 sự kiện > `MAX_EVENT_LOG` (256) ⇒ `last_seq` của B rơi khỏi cửa sổ.
    for n in 0..300 {
        a.run_terminal_cmd(&format!("echo over-{n}"))
            .unwrap_or_else(|e| panic!("lệnh {n} lỗi: {e}"));
    }

    let mut b2 = GatewayClient::connect(&addr, "remote", 3).expect("B2");
    b2.attach(Some(last_seq)).expect("attach B2");
    assert_eq!(
        b2.snapshots, 1,
        "phải nhận đúng một Snapshot (log đã trượt khỏi cửa sổ)"
    );
    assert!(
        b2.mirror
            .sorted_nodes()
            .iter()
            .any(|n| matches!(&n.value, vifast_ui_proto::Value::Text(t) if t.contains("over-299"))),
        "Snapshot phải dựng lại text mới nhất"
    );
}

#[test]
fn remote_cannot_obtain_write_lease_but_local_can_write() {
    let srv = HostedServer::start("127.0.0.1:0", 100).expect("server");
    let addr = srv.addr().to_string();

    let mut remote = GatewayClient::connect(&addr, "remote", 9).expect("remote");
    remote.attach(None).expect("attach remote");
    match remote.request_write() {
        Ok(vifast_ui_proto::Event::Rejected {
            reason: vifast_ui_proto::RejectReason::Forbidden,
            ..
        }) => {}
        other => panic!("remote phải bị chặn lease, gặp {other:?}"),
    }
    let item = remote
        .mirror
        .sorted_nodes()
        .into_iter()
        .find(|n| n.label.as_deref() == Some("notes.txt"))
        .expect("phải có notes.txt");
    match remote.call(
        Some(item.version),
        vifast_ui_proto::Action::Invoke {
            node: item.id,
            name: String::from("delete"),
            arg: vifast_ui_proto::Value::None,
        },
    ) {
        Ok(vifast_ui_proto::Event::Rejected { .. }) => {}
        other => panic!("remote không được xoá, gặp {other:?}"),
    }

    let mut local = GatewayClient::connect(&addr, "local", 0).expect("local");
    local.attach(None).expect("attach local");
    local.request_write().expect("lease local");
    let item = local
        .mirror
        .sorted_nodes()
        .into_iter()
        .find(|n| n.label.as_deref() == Some("notes.txt"))
        .expect("local thấy notes.txt");
    local
        .call(
            Some(item.version),
            vifast_ui_proto::Action::Invoke {
                node: item.id,
                name: String::from("delete"),
                arg: vifast_ui_proto::Value::None,
            },
        )
        .expect("local xoá");
    assert!(
        local
            .mirror
            .sorted_nodes()
            .iter()
            .all(|n| n.label.as_deref() != Some("notes.txt")),
        "local xoá notes.txt xong thì cây không còn nó"
    );
}

#[test]
fn nhieu_client_ket_noi_roi_ngat_khong_de_rac_cache() {
    let srv = HostedServer::start("127.0.0.1:0", 100).expect("server");
    let addr = srv.addr().to_string();
    for i in 0..40 {
        let mut cli = GatewayClient::connect(&addr, "local", 0).expect("connect");
        cli.attach(None).expect("attach");
        let _ = i;
        drop(cli);
    }
    // Cho server kịp xử lý đóng socket của các client vừa rồi.
    let mut ok = false;
    for _ in 0..40 {
        if srv.dedupe_len() == 0 {
            ok = true;
            break;
        }
        thread::sleep(Duration::from_millis(50));
    }
    assert!(
        ok,
        "sau khi mọi client ngắt, cache khử trùng lặp phải rỗng (đo được: {})",
        srv.dedupe_len()
    );
    // Vẫn phục vụ client mới bình thường.
    let mut last = GatewayClient::connect(&addr, "remote", 1).expect("client mới");
    last.attach(None).expect("attach mới");
    assert!(
        !last.mirror.sorted_nodes().is_empty(),
        "server phải còn phục vụ sau 40 lần kết nối/ngắt"
    );
}

#[test]
fn health_endpoint_reports_live_counters() {
    let srv = HostedServer::start("127.0.0.1:0", 100).expect("server");
    let addr = srv.addr().to_string();
    let fetch = |path: &str| -> String {
        let mut sock = std::net::TcpStream::connect(&addr).expect("mở TCP");
        sock.write_all(
            format!("GET {path} HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n").as_bytes(),
        )
        .expect("gửi request");
        let mut raw = String::new();
        sock.read_to_string(&mut raw).expect("đọc đáp án");
        raw
    };
    let field = |body: &str, key: &str| -> i64 {
        body.split(&format!("\"{key}\":"))
            .nth(1)
            .and_then(|t| t.split(',').next())
            .and_then(|t| t.trim().trim_matches('}').trim().parse().ok())
            .unwrap_or(-1)
    };

    let before = srv.health_jsonl();
    assert!(before.contains("\"seq\":"), "thiếu seq: {before}");
    assert!(
        before.contains("\"dedupe_keys\":"),
        "thiếu dedupe_keys: {before}"
    );
    assert!(field(&before, "nodes") >= 0, "nodes trước: {before}");

    let mut cli = GatewayClient::connect(&addr, "local", 0).expect("client");
    cli.attach(None).expect("attach");
    // `attach` là `SessionOp` (đường riêng, không qua dedupe) ⇒ một hành động thật mới tạo khoá.
    cli.request_write().expect("xin lease");
    cli.run_terminal_cmd("echo health-check").expect("gửi lệnh");
    let after = srv.health_jsonl();
    assert!(field(&after, "nodes") > 0, "nodes sau attach: {after}");
    assert!(
        field(&after, "dedupe_keys") >= 1,
        "phải có khoá dedupe sau lệnh thật: {after}"
    );
    assert!(
        field(&after, "clients") >= 1,
        "phải thấy client đang gắn: {after}"
    );
    assert!(field(&after, "audit") >= 1, "audit phải được ghi: {after}");

    let http = fetch("/health");
    assert!(http.starts_with("HTTP/1.1 200 OK"), "{http}");
    assert!(http.contains("application/json"), "{http}");
    assert!(http.contains("\"seq\":"), "body /health thiếu seq: {http}");
    drop(cli);
}

#[test]
fn audit_log_survives_hub_kill9_after_ack() {
    // **DM-11 lát host (`KT-753`)**: gửi lệnh qua WS, nhận Ack, rồi SIGKILL hub NGAY (trước nhịp
    // poll 300 ms cũ). Entry audit phải còn trên đĩa vì sink ghi + sync_all nằm **trước** Ack.
    // Mã cũ (poll thread): entry sinh trước lúc chết chưa kịp ghi ⇒ file thiếu dòng ⇒ đỏ.
    let tmp = std::env::temp_dir().join(format!("uigw-audit-kill9-{}.jsonl", std::process::id()));
    let _ = std::fs::remove_file(&tmp);
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_vifast-uigw"))
        .args(["hub", "--bind", "127.0.0.1:0", "--audit-log"])
        .arg(&tmp)
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .spawn()
        .expect("spawn hub");
    let stdout = child.stdout.take().expect("stdout hub");
    let reader = std::thread::spawn(move || {
        let mut line = String::new();
        let mut br = std::io::BufReader::new(stdout);
        use std::io::BufRead as _;
        let _ = br.read_line(&mut line);
        line
    });
    let banner = reader.join().expect("đọc banner");
    let addr = banner
        .split("http://")
        .nth(1)
        .map(|t| t.trim())
        .filter(|t| !t.is_empty())
        .unwrap_or_else(|| panic!("banner hub không có địa chỉ: {banner:?}"));
    let addr = addr.to_string();

    let mut cli = GatewayClient::connect(&addr, "local", 0).expect("client");
    cli.attach(None).expect("attach");
    cli.request_write().expect("xin lease");
    cli.run_terminal_cmd("echo kill9-check").expect("gửi lệnh");
    // Ack đã về ⇒ theo hợp đồng mới, bản ghi audit đã sync xuống đĩa.
    child.kill().expect("SIGKILL hub");
    let status = child.wait().expect("hub phải thoát sau kill");
    assert!(
        !status.success(),
        "hub bị SIGKILL nên mã thoát phải là thất bại: {status:?}"
    );

    let body = std::fs::read_to_string(&tmp).expect("đọc audit-log sau kill");
    assert!(
        body.contains("\"outcome\":\"allowed\""),
        "thiếu dòng allowed sau kill-9: {body:?}"
    );
    assert!(
        body.contains("kill9-check"),
        "thiếu summary của lệnh: {body:?}"
    );
    let _ = std::fs::remove_file(&tmp);
}
