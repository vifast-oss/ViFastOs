// SPDX-License-Identifier: MIT OR Apache-2.0
//! `KT-822` — File Manager guest: `cwd`/điều hướng (`cd`/`..`), `open`/`save`/`rename`/`delete`/
//! `mkdir`/`create`, chặn tràn `MAX_LINE` fail-closed, capture `cat` đa chunk vào `Preview`.
//!
//! Bộ test đỏ-trước chạy **không QEMU**: server hosted + `GatewayClient` + `CommandSink` thu lệnh
//! (và một console giả TCP cho đường `hub --serial` end-to-end).

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpListener};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::thread;
use std::time::{Duration, Instant};

use vifast_gateway_hosted::CommandSink;
use vifast_ui_proto::{Action, Event, RejectReason, Role, Value};
use vifast_uigw::bridge::parse_ls_text;
use vifast_uigw::client::GatewayClient;
use vifast_uigw::server::HostedServer;

struct Collector(mpsc::Sender<String>);

impl CommandSink for Collector {
    fn send_command(&mut self, cmd: &str) {
        let _ = self.0.send(String::from(cmd));
    }
}

fn start() -> (HostedServer, mpsc::Receiver<String>) {
    let srv = HostedServer::start("127.0.0.1:0", 100).expect("server");
    let (tx, rx) = mpsc::channel::<String>();
    srv.set_command_sink(Box::new(Collector(tx)));
    (srv, rx)
}

fn local(addr: &str) -> GatewayClient {
    let mut cli = GatewayClient::connect(addr, "local", 0).expect("client local");
    cli.attach(None).expect("attach");
    cli.request_write().expect("lease");
    cli
}

fn invoke(cli: &mut GatewayClient, node: u32, name: &str, arg: Value) -> Event {
    cli.call(
        None,
        Action::Invoke {
            node,
            name: String::from(name),
            arg,
        },
    )
    .expect("gửi invoke")
}

fn recv_cmd(rx: &mpsc::Receiver<String>) -> String {
    rx.recv_timeout(Duration::from_secs(2))
        .unwrap_or_else(|e| panic!("phải có lệnh gửi guest, nhận: {e:?}"))
}

fn assert_no_cmd(rx: &mpsc::Receiver<String>) {
    match rx.recv_timeout(Duration::from_millis(250)) {
        Err(RecvTimeoutError::Timeout) => {}
        other => panic!("KHÔNG được gửi lệnh (fail-closed) nhưng đã gửi: {other:?}"),
    }
}

fn find_node(cli: &GatewayClient, label: &str) -> vifast_ui_proto::Node {
    cli.mirror
        .sorted_nodes()
        .into_iter()
        .find(|n| n.label.as_deref() == Some(label))
        .unwrap_or_else(|| {
            let all: Vec<_> = cli
                .mirror
                .sorted_nodes()
                .into_iter()
                .filter_map(|n| n.label)
                .collect();
            panic!("không thấy node `{label}` trong cây: {all:?}")
        })
}

fn guest_list(cli: &GatewayClient) -> vifast_ui_proto::Node {
    let win = cli
        .mirror
        .sorted_nodes()
        .into_iter()
        .find(|n| n.role == Role::Window && n.label.as_deref() == Some("Files (guest)"))
        .expect("phải có cửa sổ Files (guest)");
    cli.mirror
        .sorted_nodes()
        .into_iter()
        .find(|n| n.role == Role::List && n.parent == Some(win.id))
        .expect("Files (guest) phải có List con")
}

/// (1) Mục loại `d` mang hành động `["open"]` và bấm `open` gửi `cd <full_path>` + `ls` (không `cat`).
/// Trước sửa: `d sub` mang `["open","delete"]`, `open` gửi `cat /sub` ⇒ ĐỎ.
#[test]
fn mo_thu_muc_gui_cd_va_ls_khong_phai_cat() {
    let (srv, rx) = start();
    let entries = parse_ls_text("  f a.txt\n  d sub\n# shell: ls n=2 path=/\n");
    assert_eq!(srv.ingest_guest_files(&entries), 2);
    let addr = srv.addr().to_string();
    let mut cli = local(&addr);

    let dir = find_node(&cli, "d sub");
    assert_eq!(
        dir.actions,
        vec![String::from("open")],
        "mục thư mục chỉ mang hành động open: {:?}",
        dir.actions
    );
    let ev = invoke(&mut cli, dir.id, "open", Value::None);
    assert!(matches!(ev, Event::Ack { .. }), "open thư mục: {ev:?}");
    assert_eq!(
        recv_cmd(&rx),
        "cd /sub",
        "open thư mục phải gửi cd tới guest"
    );
    assert_eq!(recv_cmd(&rx), "ls", "open thư mục phải gửi ls ngay sau");
    assert_no_cmd(&rx);
}

/// (2) Mục loại `f` có `open`/`delete`/`save`/`rename`; thư mục không có delete/save/rename.
/// Trước sửa: mục tệp chỉ có `["open","delete"]` ⇒ ĐỎ.
#[test]
fn muc_tep_co_save_rename_va_khong_phai_thu_muc() {
    let (srv, _rx) = start();
    let entries = parse_ls_text("  f a.txt\n  d sub\n# shell: ls n=2 path=/\n");
    assert_eq!(srv.ingest_guest_files(&entries), 2);
    let addr = srv.addr().to_string();
    let cli = local(&addr);

    let file = find_node(&cli, "f a.txt");
    for act in ["open", "delete", "save", "rename"] {
        assert!(
            file.actions.iter().any(|a| a == act),
            "mục tệp thiếu hành động `{act}`: {:?}",
            file.actions
        );
    }
    let dir = find_node(&cli, "d sub");
    for act in ["delete", "save", "rename"] {
        assert!(
            !dir.actions.iter().any(|a| a == act),
            "mục thư mục KHÔNG được mang `{act}`: {:?}",
            dir.actions
        );
    }
}

/// (3) `save` vượt `MAX_LINE = 64` byte (cả dòng `write <path> <text>`) bị từ chối `Rejected::App`
/// rõ ràng, **không gửi** lệnh nào xuống console; 40 ký tự thì gửi `write ...` + `sync`.
/// Trước sửa: `save` không nằm trong actions ⇒ `UnknownAction` (không phải `App`) ⇒ ĐỎ.
#[test]
fn write_vuot_max_line_bi_tu_choi_khong_gui_gi() {
    let (srv, rx) = start();
    let entries = parse_ls_text("  f a.txt\n# shell: ls n=1 path=/\n");
    assert_eq!(srv.ingest_guest_files(&entries), 1);
    let addr = srv.addr().to_string();
    let mut cli = local(&addr);
    let file = find_node(&cli, "f a.txt");

    let dai = "a".repeat(80);
    match invoke(&mut cli, file.id, "save", Value::Text(dai)) {
        Event::Rejected {
            reason: RejectReason::App(msg),
            ..
        } => assert!(
            msg.contains("64"),
            "thông báo phải nêu giới hạn 64 byte: {msg:?}"
        ),
        other => panic!("write 80 byte phải bị Rejected::App, gặp {other:?}"),
    }
    assert_no_cmd(&rx);

    let vua = "b".repeat(40);
    let ev = invoke(&mut cli, file.id, "save", Value::Text(vua.clone()));
    assert!(matches!(ev, Event::Ack { .. }), "write 40 byte: {ev:?}");
    let cmd = recv_cmd(&rx);
    assert_eq!(cmd, format!("write /a.txt {vua}"));
    assert!(cmd.len() <= 64, "lệnh gửi phải ≤ 64 byte: {}", cmd.len());
    assert_eq!(recv_cmd(&rx), "sync", "save phải gửi sync sau write");
    assert_no_cmd(&rx);
}

/// (4) Giới hạn tính theo **byte UTF-8**, không theo số ký tự: 20 chữ `ệ` = 60 byte, cộng tiền tố
/// `write /v.txt ` (13 byte) = 73 > 64 ⇒ từ chối; 10 chữ `ệ` = 30 byte ⇒ 43 ≤ 64 ⇒ gửi.
#[test]
fn write_tieng_viet_tinh_dung_byte_utf8() {
    let (srv, rx) = start();
    let entries = parse_ls_text("  f v.txt\n# shell: ls n=1 path=/\n");
    assert_eq!(srv.ingest_guest_files(&entries), 1);
    let addr = srv.addr().to_string();
    let mut cli = local(&addr);
    let file = find_node(&cli, "f v.txt");

    let dai = "ệ".repeat(20);
    assert_eq!(dai.len(), 60, "20 chữ ệ = 60 byte UTF-8");
    match invoke(&mut cli, file.id, "save", Value::Text(dai)) {
        Event::Rejected {
            reason: RejectReason::App(msg),
            ..
        } => assert!(msg.contains("64"), "phải nêu giới hạn: {msg:?}"),
        other => panic!("60 byte nội dung vượt 64 byte dòng ⇒ Rejected::App: {other:?}"),
    }
    assert_no_cmd(&rx);

    let vua = "ệ".repeat(10);
    let ev = invoke(&mut cli, file.id, "save", Value::Text(vua.clone()));
    assert!(matches!(ev, Event::Ack { .. }), "30 byte nội dung: {ev:?}");
    assert_eq!(recv_cmd(&rx), format!("write /v.txt {vua}"));
    assert_eq!(recv_cmd(&rx), "sync");
    assert_no_cmd(&rx);

    // Biên chính xác: `write /v.txt ` = 13 byte; 51 byte nội dung = 64 ⇒ nhận; 52 byte = 65 ⇒ từ chối.
    let mut cli2 = local(&addr);
    let file2 = find_node(&cli2, "f v.txt");
    let ev = invoke(&mut cli2, file2.id, "save", Value::Text("x".repeat(51)));
    assert!(
        matches!(ev, Event::Ack { .. }),
        "đúng 64 byte phải nhận: {ev:?}"
    );
    assert_eq!(recv_cmd(&rx).len(), 64);
    assert_eq!(recv_cmd(&rx), "sync");
    let ev = invoke(&mut cli2, file2.id, "save", Value::Text("x".repeat(52)));
    assert!(
        matches!(
            ev,
            Event::Rejected {
                reason: RejectReason::App(_),
                ..
            }
        ),
        "65 byte phải từ chối: {ev:?}"
    );
    assert_no_cmd(&rx);
}

/// (5) Nội dung chứa `\n`/`\r` bị từ chối rõ, không cắt bớt và không gửi lệnh.
#[test]
fn write_chua_xuong_dong_bi_tu_choi() {
    let (srv, rx) = start();
    let entries = parse_ls_text("  f a.txt\n# shell: ls n=1 path=/\n");
    assert_eq!(srv.ingest_guest_files(&entries), 1);
    let addr = srv.addr().to_string();
    let mut cli = local(&addr);
    let file = find_node(&cli, "f a.txt");

    for text in ["dong1\ndong2", "dong1\rdong2"] {
        match invoke(&mut cli, file.id, "save", Value::Text(String::from(text))) {
            Event::Rejected {
                reason: RejectReason::App(msg),
                ..
            } => assert!(
                msg.contains("\\n") || msg.contains("xuống dòng") || msg.contains("dòng"),
                "thông báo phải nói rõ xuống dòng: {msg:?}"
            ),
            other => panic!("nội dung `{text:?}` phải bị từ chối: {other:?}"),
        }
        assert_no_cmd(&rx);
    }
}

/// (6) List `Files (guest)` có `up`/`mkdir`/`create`: `mkdir` → `mkdir <full>`, `create` →
/// `write <full> <text>` + `sync`, `up` → `cd ..` + `ls`. Trước sửa: list không có actions ⇒ ĐỎ.
#[test]
fn guest_list_co_up_mkdir_create() {
    let (srv, rx) = start();
    let entries = parse_ls_text("  f a.txt\n# shell: ls n=1 path=/\n");
    assert_eq!(srv.ingest_guest_files(&entries), 1);
    let addr = srv.addr().to_string();
    let mut cli = local(&addr);
    let list = guest_list(&cli);
    for act in ["up", "mkdir", "create"] {
        assert!(
            list.actions.iter().any(|a| a == act),
            "List Files (guest) thiếu `{act}`: {:?}",
            list.actions
        );
    }

    let ev = invoke(&mut cli, list.id, "mkdir", Value::Text(String::from("app")));
    assert!(matches!(ev, Event::Ack { .. }), "mkdir: {ev:?}");
    assert_eq!(recv_cmd(&rx), "mkdir /app");
    assert_no_cmd(&rx);

    let ev = invoke(
        &mut cli,
        list.id,
        "create",
        Value::Text(String::from("new.txt\nnội dung")),
    );
    assert!(matches!(ev, Event::Ack { .. }), "create: {ev:?}");
    assert_eq!(recv_cmd(&rx), "write /new.txt nội dung");
    assert_eq!(recv_cmd(&rx), "sync");
    assert_no_cmd(&rx);

    let ev = invoke(&mut cli, list.id, "up", Value::None);
    assert!(matches!(ev, Event::Ack { .. }), "up: {ev:?}");
    assert_eq!(recv_cmd(&rx), "cd ..");
    assert_eq!(recv_cmd(&rx), "ls");
    assert_no_cmd(&rx);
}

/// (7) `rename` trên mục tệp gửi `mv <old> <new>` cùng thư mục; tên mới chứa khoảng trắng bị từ chối.
#[test]
fn rename_gui_mv_va_chan_ten_la() {
    let (srv, rx) = start();
    let entries = parse_ls_text("  f a.txt\n# shell: ls n=1 path=/\n");
    assert_eq!(srv.ingest_guest_files(&entries), 1);
    let addr = srv.addr().to_string();
    let mut cli = local(&addr);
    let file = find_node(&cli, "f a.txt");

    let ev = invoke(
        &mut cli,
        file.id,
        "rename",
        Value::Text(String::from("b.txt")),
    );
    assert!(matches!(ev, Event::Ack { .. }), "rename: {ev:?}");
    assert_eq!(recv_cmd(&rx), "mv /a.txt /b.txt");
    assert_no_cmd(&rx);

    for bad in ["co khoang trang", "a/b", "", "..", "."] {
        match invoke(&mut cli, file.id, "rename", Value::Text(String::from(bad))) {
            Event::Rejected {
                reason: RejectReason::App(_),
                ..
            } => {}
            other => panic!("tên mới `{bad:?}` phải bị từ chối: {other:?}"),
        }
        assert_no_cmd(&rx);
    }
}

/// Tiện ích: đọc console giả cho hub.
struct FakeConsole {
    addr: SocketAddr,
    handle: thread::JoinHandle<()>,
}

impl FakeConsole {
    fn stop(self) {
        self.handle.join().expect("console thread");
    }
}

/// Console giả: giả lập shell sản phẩm cho `ls` ở `/app` và `cat /app/a.txt` (phản hồi **hai chunk**).
fn fake_console_kt822() -> FakeConsole {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind console giả");
    listener.set_nonblocking(true).expect("nonblocking");
    let addr = listener.local_addr().expect("addr console");
    let handle = thread::spawn(move || {
        let deadline = Instant::now() + Duration::from_secs(10);
        let mut sock = loop {
            match listener.accept() {
                Ok((s, _)) => break Some(s),
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    if Instant::now() >= deadline {
                        break None;
                    }
                    thread::sleep(Duration::from_millis(20));
                }
                Err(_) => break None,
            }
        };
        let Some(mut sock) = sock.take() else {
            return;
        };
        let _ = sock.set_read_timeout(Some(Duration::from_millis(100)));
        let _ = sock.write_all(b"shell>\n");
        let mut pending: Vec<u8> = Vec::new();
        let mut buf = [0u8; 512];
        let deadline = Instant::now() + Duration::from_secs(10);
        while Instant::now() < deadline {
            match sock.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => {
                    pending.extend_from_slice(&buf[..n]);
                    while let Some(pos) = pending.iter().position(|&b| b == b'\n') {
                        let line: Vec<u8> = pending.drain(..=pos).collect();
                        let line = String::from_utf8_lossy(&line).trim().to_string();
                        if line == "ls" {
                            let _ = sock.write_all(
                                b"  f a.txt\n  d sub\n# shell: ls n=2 path=/app\nshell>\n",
                            );
                        } else if line == "cat /app/a.txt" {
                            let _ = sock.write_all(b"Xin chao ");
                            let _ = sock.flush();
                            thread::sleep(Duration::from_millis(30));
                            let _ = sock.write_all(
                                b"ViFastOs\n# shell: cat ok bytes=17 first=Xin chao\nshell>\n",
                            );
                        } else if line == "write /app/a.txt xin-chao-2" {
                            let _ = sock
                                .write_all(b"# shell: write /app/a.txt bytes=10 sync=ok\nshell>\n");
                        }
                    }
                }
                Err(e)
                    if matches!(
                        e.kind(),
                        std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                    ) => {}
                Err(_) => break,
            }
        }
    });
    FakeConsole { addr, handle }
}

fn spawn_hub_kt822(serial: SocketAddr) -> (Child, String) {
    let mut child = Command::new(env!("CARGO_BIN_EXE_vifast-uigw"))
        .args(["hub", "--bind", "127.0.0.1:0", "--serial"])
        .arg(format!("tcp:{serial}"))
        .args(["--timeout-ms", "200", "--ls-every-ms", "200"])
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .expect("spawn hub");
    let stdout = child.stdout.take().expect("stdout hub");
    let mut br = BufReader::new(stdout);
    let mut line = String::new();
    let _ = br.read_line(&mut line);
    thread::spawn(move || {
        let mut rest = String::new();
        let _ = br.read_to_string(&mut rest);
    });
    let addr = line
        .split("http://")
        .nth(1)
        .map(|t| t.trim().to_string())
        .filter(|t| !t.is_empty())
        .unwrap_or_else(|| panic!("banner hub không có địa chỉ: {line:?}"));
    (child, addr)
}

/// (8) End-to-end `hub --serial`: `# shell: ls ... path=/app` ⇒ List `Files (guest)` nhãn `/app`,
/// mục `f a.txt` mang đường dẫn đầy đủ `/app/a.txt`; `open` trên tệp gửi `cat /app/a.txt` và
/// nội dung `cat` (đến **hai chunk** + marker) được bắt vào nút `Preview` (`Value::Text`).
/// Trước sửa: List nhãn `/`, đường dẫn `/a.txt`, `open` gửi `cat /a.txt`, không có capture ⇒ ĐỎ.
#[test]
fn hub_bat_cat_da_chunk_va_cwd_day_du() {
    let console = fake_console_kt822();
    let (mut child, addr) = spawn_hub_kt822(console.addr);
    let mut cli = GatewayClient::connect(&addr, "local", 0).expect("client WS");
    cli.attach(None).expect("attach");

    // Chờ hub nhận `ls` poll đầu và dựng `Files (guest)` (nhãn List = cwd `/app`).
    let deadline = Instant::now() + Duration::from_secs(6);
    let mut seen = false;
    while Instant::now() < deadline {
        if let Ok(Event::Snapshot { .. } | Event::Upsert { .. }) = cli.recv_event() {
            if cli
                .mirror
                .sorted_nodes()
                .iter()
                .any(|n| n.role == Role::Window && n.label.as_deref() == Some("Files (guest)"))
                && cli
                    .mirror
                    .sorted_nodes()
                    .iter()
                    .any(|n| n.label.as_deref() == Some("f a.txt"))
            {
                seen = true;
                break;
            }
        }
    }
    assert!(seen, "hub phải dựng Files (guest) từ `ls` của console giả");

    let list = guest_list(&cli);
    assert_eq!(
        list.label.as_deref(),
        Some("/app"),
        "List Files (guest) phải phản ánh cwd từ `path=` của ls"
    );
    let file = find_node(&cli, "f a.txt");
    assert_eq!(
        file.value,
        Value::Text(String::from("/app/a.txt")),
        "mục tệp phải mang đường dẫn đầy đủ theo cwd"
    );

    cli.request_write().expect("lease");
    let ev = invoke(&mut cli, file.id, "open", Value::None);
    assert!(matches!(ev, Event::Ack { .. }), "open tệp: {ev:?}");

    // Chờ nội dung `cat` (hai chunk) chảy vào nút Preview.
    let deadline = Instant::now() + Duration::from_secs(6);
    let mut preview_content: Option<String> = None;
    while Instant::now() < deadline {
        if let Some(p) = cli.mirror.sorted_nodes().into_iter().find(|n| {
            n.label
                .as_deref()
                .is_some_and(|l| l.starts_with("Preview: /app/a.txt"))
        }) {
            if let Value::Text(t) = &p.value {
                if t == "Xin chao ViFastOs" {
                    preview_content = Some(t.clone());
                    break;
                }
            }
        }
        if cli.recv_event().is_err() {
            break;
        }
    }
    assert_eq!(
        preview_content.as_deref(),
        Some("Xin chao ViFastOs"),
        "Preview phải chứa đúng nội dung `cat` bắt giữa lệnh và marker (loại prompt/echo)"
    );

    child.kill().expect("SIGKILL hub");
    child.wait().expect("wait hub");
    console.stop();
}

/// (9) G4: `Agent` gọi `delete`/`save`/`rename`/`create` phải qua `NeedsConfirmation`; `Local` được
/// phép (`Allow`). `rm`/`mv`/ghi đè từ `Agent`/`Remote` vẫn phải chờ `Local` duyệt.
///
/// Ghi chú merge: phần `save`/`rename`/`create` của `Agent` cần hunk `policy.rs` của `KT-823`
/// (thêm `save`/`rename`/`create` vào `default_destructive()` + `allowed_actions` của Agent).
/// Trên nhánh `KT-822` đơn lẻ (không chạm `policy.rs`), test này đỏ đúng ở các ca đó cho tới khi
/// merge; phần `delete` + `Local` đã xanh.
#[test]
fn g4_agent_delete_save_rename_create_qua_needs_confirmation() {
    let (srv, rx) = start();
    let entries = parse_ls_text("  f a.txt\n  f d.txt\n# shell: ls n=2 path=/\n");
    assert_eq!(srv.ingest_guest_files(&entries), 2);
    let addr = srv.addr().to_string();
    let mut local_cli = local(&addr);
    let mut agent = GatewayClient::connect(&addr, "agent", 7).expect("agent");
    agent.attach(None).expect("agent attach");

    let file = find_node(&agent, "f a.txt");
    let delete_file = find_node(&agent, "f d.txt");
    let list = guest_list(&agent);

    // Local: mọi thao tác được Allow (Ack) — và ra lệnh guest thật.
    let ev = invoke(&mut local_cli, file.id, "save", Value::Text("b".repeat(40)));
    assert!(
        matches!(ev, Event::Ack { .. }),
        "Local save phải được phép: {ev:?}"
    );
    let _ = recv_cmd(&rx);
    let _ = recv_cmd(&rx);
    let ev = invoke(
        &mut local_cli,
        file.id,
        "rename",
        Value::Text(String::from("b.txt")),
    );
    assert!(
        matches!(ev, Event::Ack { .. }),
        "Local rename phải được phép: {ev:?}"
    );
    let _ = recv_cmd(&rx);
    let ev = invoke(
        &mut local_cli,
        list.id,
        "create",
        Value::Text(String::from("c.txt\nnoi dung")),
    );
    assert!(
        matches!(ev, Event::Ack { .. }),
        "Local create phải được phép: {ev:?}"
    );
    let _ = recv_cmd(&rx);
    let _ = recv_cmd(&rx);
    let ev = invoke(&mut local_cli, delete_file.id, "delete", Value::None);
    assert!(
        matches!(ev, Event::Ack { .. }),
        "Local delete phải được phép: {ev:?}"
    );
    let _ = recv_cmd(&rx);

    // Nhả lease của Local để Agent xin được writer lease (chỉ một lease tại một thời điểm).
    let ev = local_cli
        .call(
            None,
            Action::Session(vifast_ui_proto::SessionOp::ReleaseWrite),
        )
        .expect("Local nhả lease");
    assert!(matches!(ev, Event::Ack { .. }), "nhả lease: {ev:?}");
    let ev = agent.request_write().expect("agent xin lease");
    assert!(matches!(ev, Event::Ack { .. }), "agent lease: {ev:?}");

    // Agent: delete/save/rename/create đều phải chờ Local xác nhận.
    for (node, name, arg) in [
        (file.id, "save", Value::Text("b".repeat(10))),
        (file.id, "rename", Value::Text(String::from("z.txt"))),
        (
            list.id,
            "create",
            Value::Text(String::from("e.txt\nnoi dung")),
        ),
        (file.id, "delete", Value::None),
    ] {
        match invoke(&mut agent, node, name, arg) {
            Event::Rejected {
                reason: RejectReason::NeedsConfirmation { .. },
                ..
            } => {}
            other => panic!("Agent `{name}` phải NeedsConfirmation, gặp {other:?}"),
        }
    }
    assert_no_cmd(&rx);
}

// ---------------------------------------------------------------------------------------------
// Parser thuần trong `bridge.rs` (`KT-822`): `cwd`, bảng `ls` kèm `path=`, capture `cat` đa chunk.
// ---------------------------------------------------------------------------------------------

/// `cwd` theo `# shell: cd`/`pwd`/`ls path=`; dòng lỗi (`cd khong co`, `cd loi code=`, `cd khong
/// phai thu muc`) và dòng chưa hoàn chỉnh không được đổi `cwd`.
#[test]
fn parse_cwd_theo_dau_vet_shell_va_bo_dong_loi() {
    use vifast_uigw::bridge::parse_cwd;
    assert_eq!(parse_cwd("shell>\n"), None);
    assert_eq!(
        parse_cwd("shell>\n# shell: cd khong co /khong-co\n# shell: cd loi code=11 /x\n# shell: cd khong phai thu muc /f\n"),
        None,
        "dòng lỗi cd không được thành cwd"
    );
    assert_eq!(
        parse_cwd("# shell: cd /app\nshell>\n# shell: pwd /app\n"),
        Some(String::from("/app"))
    );
    // `path=` của ls cũng là nguồn cwd; lần cuối thắng.
    assert_eq!(
        parse_cwd("# shell: ls n=1 path=/\n  f a\n# shell: ls n=2 path=/app/sub\n"),
        Some(String::from("/app/sub"))
    );
    assert_eq!(
        parse_cwd("# shell: cd /app\n# shell: pwd /app/\n# shell: ls n=0 path=/app/\n"),
        Some(String::from("/app/"))
    );
}

/// `parse_ls_listing` trả đúng lần liệt kê hoàn chỉnh gần nhất kèm `path=`; `n=0` là rỗng thật
/// (khác "chưa có lần liệt kê nào"); `parse_ls_text` giữ nguyên hợp đồng cũ.
#[test]
fn parse_ls_listing_kem_path_va_phan_biet_rong() {
    use vifast_uigw::bridge::{parse_ls_listing, parse_ls_text};
    assert!(
        parse_ls_listing("  f a.txt\n  d sub\n").is_none(),
        "chưa có dòng tổng kết"
    );
    let l = parse_ls_listing("  f a.txt\n  d sub\n# shell: ls n=2 path=/app\n").expect("listing");
    assert_eq!(l.path, "/app");
    assert_eq!(l.entries.len(), 2);
    assert_eq!(l.entries[0].kind, 'f');
    assert_eq!(l.entries[0].name, "a.txt");
    assert_eq!(l.entries[1].kind, 'd');
    assert_eq!(l.entries[1].name, "sub");
    let empty =
        parse_ls_listing("# shell: ls n=0 path=/app\n").expect("n=0 là rỗng, không phải None");
    assert_eq!(empty.path, "/app");
    assert!(empty.entries.is_empty());
    assert_eq!(
        parse_ls_text("  f a.txt\n# shell: ls n=1 path=/\n  d sub\n# shell: ls n=1 path=/d\n")
            .len(),
        1,
        "parse_ls_text giữ hành vi cũ: lần cuối"
    );
}

/// Ghép/cha đường dẫn guest: gốc `/`, không nhân đôi dấu `/`.
#[test]
fn join_va_parent_path_guest() {
    use vifast_uigw::bridge::{join_path, parent_path};
    assert_eq!(join_path("/", "a.txt"), "/a.txt");
    assert_eq!(join_path("/app", "a.txt"), "/app/a.txt");
    assert_eq!(join_path("/app/", "sub"), "/app/sub");
    assert_eq!(join_path("/app", "/tuyet-doi"), "/tuyet-doi");
    assert_eq!(parent_path("/"), "/");
    assert_eq!(parent_path("/a.txt"), "/");
    assert_eq!(parent_path("/app/a.txt"), "/app");
    assert_eq!(parent_path("/app/sub/"), "/app");
}

/// Capture `cat` đa chunk: marker `# shell: cat ok bytes=<n>` chưa đủ dòng thì chưa nhận; nội dung
/// được cắt đúng `<n>` byte phía trước `\n# shell: cat ok …`, không gồm prompt; nội dung nhiều
/// dòng/rỗng/giống prompt đều đúng.
#[test]
fn parse_cat_captures_da_chunk_va_bo_prompt() {
    use vifast_uigw::bridge::parse_cat_captures;
    // Chunk 1: nội dung mới được một phần + marker chưa có `\n` cuối dòng.
    let mut buf: Vec<u8> = Vec::new();
    buf.extend_from_slice(b"shell>\n  shell>\n\n# shell: cat ok bytes=9 first=  shell");
    assert!(
        parse_cat_captures(&buf).is_empty(),
        "marker chưa đủ dòng (chunk cắt ngang) ⇒ chưa nhận"
    );
    buf.extend_from_slice(b">\n");
    let caps = parse_cat_captures(&buf);
    assert_eq!(caps.len(), 1, "đủ dòng ⇒ đúng 1 capture: {caps:?}");
    assert_eq!(caps[0].bytes, 9);
    assert_eq!(
        caps[0].content,
        b"  shell>\n".to_vec(),
        "lấy đúng 9 byte nội dung (gồm dòng giống prompt), không lấy prompt trước đó"
    );

    // Hai capture liên tiếp + nội dung có xuống dòng thật.
    let text = b"shell>\ndong1\ndong2\n# shell: cat ok bytes=11 first=dong1\nd\nshell>\n\n# shell: cat ok bytes=0 first=\n";
    let caps = parse_cat_captures(text);
    assert_eq!(caps.len(), 2, "{caps:?}");
    assert_eq!(caps[0].content, b"dong1\ndong2".to_vec());
    assert_eq!(caps[1].bytes, 0);
    assert!(
        caps[1].content.is_empty(),
        "tệp rỗng ⇒ bytes=0, nội dung rỗng"
    );

    // Chưa đủ `bytes` byte trong buffer ⇒ không đoán nửa vời.
    let short = b"abc\n# shell: cat ok bytes=99 first=abc\n";
    assert!(parse_cat_captures(short).is_empty());
}
