// SPDX-License-Identifier: MIT OR Apache-2.0
//! `KT-821` — chế độ **Live Guest Workspace** sạch: `hub --serial` (OS thật) không được gieo
//! `README.txt`/`notes.txt` giả của demo vào cây; cờ `--demo-workspace` giữ tương thích demo; và
//! `HostedServer::append_console` không để dòng khung `# shell: ps-frame … hex=…` lọt vào nút
//! `Terminal` (log thô `--log` do hub ghi riêng, không đi qua hàm này).

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpListener};
use std::process::{Child, Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use vifast_gateway_hosted::CommandSink;
use vifast_ui_proto::{Action, Event, Role, Value};
use vifast_uigw::client::GatewayClient;
use vifast_uigw::server::HostedServer;

fn terminal_text(cli: &GatewayClient) -> String {
    let term = cli
        .mirror
        .sorted_nodes()
        .into_iter()
        .find(|n| n.role == Role::Terminal)
        .expect("phải có nút Terminal");
    match term.value {
        Value::Text(t) => t,
        other => panic!("Terminal phải là Text, gặp {other:?}"),
    }
}

/// `KT-821` (test đỏ-trước): `append_console` phải bỏ dòng khung hex khỏi nút `Terminal` (hub
/// không báo lệnh người dùng đang chạy) và bỏ cả bảng `ps`/`ls` của nhịp poll nội bộ.
/// Trước sửa: Terminal chứa nguyên dòng `ps-frame` ⇒ ĐỎ.
#[test]
fn append_console_bo_khung_ps_frame_hex_khoi_terminal() {
    let srv = HostedServer::start("127.0.0.1:0", 100).expect("server");
    let addr = srv.addr().to_string();
    let mut cli = GatewayClient::connect(&addr, "local", 0).expect("client");
    cli.attach(None).expect("attach");

    let n = srv.append_console(
        "shell>\n# shell: ps n=1\n  pid=1 state=Running\n# shell: ps-frame n=1 bytes=3 hex=000102\n",
    );
    assert_eq!(n, 1, "text còn phần hiển thị nên phải cập nhật Terminal");
    let ev = cli.recv_event().expect("Upsert Terminal");
    assert!(
        matches!(ev, vifast_ui_proto::Event::Upsert { .. }),
        "kỳ vọng Upsert, gặp {ev:?}"
    );
    let text = terminal_text(&cli);
    assert!(
        !text.contains("ps-frame"),
        "Terminal còn dòng khung hex `ps-frame`: {text:?}"
    );
    assert!(
        !text.contains("hex="),
        "Terminal còn đuôi hex của khung: {text:?}"
    );
    assert!(text.contains("shell>"), "prompt phải còn: {text:?}");
    assert!(
        !text.contains("pid=1 state=Running"),
        "bảng ps của nhịp poll nội bộ (không có lệnh người dùng) phải bị ẩn: {text:?}"
    );
    // Chunk cắt ngang dòng poll: nửa đầu bị giữ chờ, không lọt ra Terminal.
    assert_eq!(
        srv.append_console("# shell: ps"),
        0,
        "nửa dòng poll bị giữ chờ"
    );
    assert_eq!(
        srv.append_console(" n=1\n  pid=1 state=Running\n"),
        0,
        "phần còn lại bị ẩn"
    );
    assert!(
        !terminal_text(&cli).contains("ps n="),
        "lọt nửa dòng/bảng poll: {:?}",
        terminal_text(&cli)
    );
}

struct FakeConsole {
    addr: SocketAddr,
    handle: thread::JoinHandle<()>,
}

/// Console giả: nhận kết nối của hub rồi đọc bỏ byte tới khi hub đóng kênh.
fn fake_console() -> FakeConsole {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind console giả");
    listener.set_nonblocking(true).expect("nonblocking");
    let addr = listener.local_addr().expect("addr console");
    let handle = thread::spawn(move || {
        let deadline = Instant::now() + Duration::from_secs(5);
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
        let mut buf = [0u8; 256];
        loop {
            match sock.read(&mut buf) {
                Ok(0) => break,
                Ok(_) => {}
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

fn spawn_hub(serial: SocketAddr, extra: &[&str]) -> (Child, String) {
    let mut child = Command::new(env!("CARGO_BIN_EXE_vifast-uigw"))
        .args(["hub", "--bind", "127.0.0.1:0", "--serial"])
        .arg(format!("tcp:{serial}"))
        .args(["--timeout-ms", "200"])
        .args(extra)
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .expect("spawn hub");
    let stdout = child.stdout.take().expect("stdout hub");
    let mut br = BufReader::new(stdout);
    let mut line = String::new();
    let _ = br.read_line(&mut line);
    // Giữ ống stdout được đọc tiếp để hub không chết vì SIGPIPE khi in log chẩn đoán.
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

fn labels_of(addr: &str) -> Vec<String> {
    let mut cli = GatewayClient::connect(addr, "local", 0).expect("client WS");
    cli.attach(None).expect("attach");
    cli.mirror
        .sorted_nodes()
        .into_iter()
        .filter_map(|n| n.label)
        .collect()
}

/// `KT-821` (test đỏ-trước): `hub --serial` mặc định là OS thật ⇒ cây **không** có tệp demo giả.
/// Trước sửa: hub luôn dùng `DemoWorkspace::new()` ⇒ có `README.txt`/`notes.txt` ⇒ ĐỎ.
#[test]
fn hub_serial_mac_dinh_dung_live_workspace_khong_tep_demo() {
    let console = fake_console();
    let (mut child, addr) = spawn_hub(console.addr, &[]);
    let labels = labels_of(&addr);
    child.kill().expect("SIGKILL hub");
    child.wait().expect("wait hub");
    console.handle.join().expect("console task");

    assert!(
        !labels.iter().any(|l| l == "README.txt"),
        "hub live còn tệp demo README.txt: {labels:?}"
    );
    assert!(
        !labels.iter().any(|l| l == "notes.txt"),
        "hub live còn tệp demo notes.txt: {labels:?}"
    );
}

/// Cờ `--demo-workspace` giữ tương thích cho harness live cũ cần `README.txt`/`notes.txt`.
#[test]
fn hub_demo_workspace_giu_tep_demo() {
    let console = fake_console();
    let (mut child, addr) = spawn_hub(console.addr, &["--demo-workspace"]);
    let labels = labels_of(&addr);
    child.kill().expect("SIGKILL hub");
    child.wait().expect("wait hub");
    console.handle.join().expect("console task");

    assert!(
        labels.iter().any(|l| l == "README.txt"),
        "demo workspace phải còn README.txt: {labels:?}"
    );
    assert!(
        labels.iter().any(|l| l == "notes.txt"),
        "demo workspace phải còn notes.txt: {labels:?}"
    );
}

struct Collector(std::sync::mpsc::Sender<String>);

impl CommandSink for Collector {
    fn send_command(&mut self, cmd: &str) {
        if self.0.send(String::from(cmd)).is_err() {
            eprintln!("collector: kênh đã đóng");
        }
    }
}

/// `KT-821`: `HostedServer::start_live` dựng cây sạch (không `README.txt`/`notes.txt`) và mọi thao
/// tác terminal/tệp đi qua `CommandSink` — kể cả `create` không rơi vào map demo trong RAM.
#[test]
fn hosted_server_live_cay_sach_va_lenh_di_ve_sink() {
    let srv = HostedServer::start_live("127.0.0.1:0", 100).expect("server live");
    let (tx, rx) = std::sync::mpsc::channel::<String>();
    srv.set_command_sink(Box::new(Collector(tx)));
    // `Files (guest)` từ `ls`: dựng trước khi client attach để cây Snapshot có sẵn mục guest.
    let entries = vifast_uigw::bridge::parse_ls_text("  f hello.elf\n# shell: ls n=1 path=/\n");
    assert_eq!(srv.ingest_guest_files(&entries), 1);

    let addr = srv.addr().to_string();
    let mut cli = GatewayClient::connect(&addr, "local", 0).expect("client");
    cli.attach(None).expect("attach");
    let labels: Vec<String> = cli
        .mirror
        .sorted_nodes()
        .into_iter()
        .filter_map(|n| n.label)
        .collect();
    assert!(
        !labels.iter().any(|l| l == "README.txt"),
        "live còn README.txt demo: {labels:?}"
    );
    assert!(
        !labels.iter().any(|l| l == "notes.txt"),
        "live còn notes.txt demo: {labels:?}"
    );
    let term = cli
        .mirror
        .sorted_nodes()
        .into_iter()
        .find(|n| n.role == Role::Terminal)
        .expect("phải có Terminal");

    cli.request_write().expect("xin quyền ghi");
    let ev = cli
        .call(
            None,
            Action::Invoke {
                node: term.id,
                name: String::from("run"),
                arg: Value::Text(String::from("echo live-ok")),
            },
        )
        .expect("gửi run");
    assert!(
        matches!(ev, Event::Ack { .. }),
        "run trên live phải được chấp nhận: {ev:?}"
    );
    assert_eq!(
        rx.recv_timeout(Duration::from_secs(2))
            .expect("run phải ra CommandSink"),
        "echo live-ok"
    );

    // `Files (guest)` từ `ls`: open ⇒ `cat`, delete ⇒ `rm` trên guest thật.
    let item = cli
        .mirror
        .sorted_nodes()
        .into_iter()
        .find(|n| n.label.as_deref() == Some("f hello.elf"))
        .expect("phải có mục f hello.elf");
    let ev = cli
        .call(
            None,
            Action::Invoke {
                node: item.id,
                name: String::from("open"),
                arg: Value::None,
            },
        )
        .expect("gửi open");
    assert!(matches!(ev, Event::Ack { .. }), "open bị từ chối: {ev:?}");
    assert_eq!(
        rx.recv_timeout(Duration::from_secs(2))
            .expect("open phải ra CommandSink"),
        "cat /hello.elf"
    );
    let ev = cli
        .call(
            None,
            Action::Invoke {
                node: item.id,
                name: String::from("delete"),
                arg: Value::None,
            },
        )
        .expect("gửi delete");
    assert!(matches!(ev, Event::Ack { .. }), "delete bị từ chối: {ev:?}");
    assert_eq!(
        rx.recv_timeout(Duration::from_secs(2))
            .expect("delete phải ra CommandSink"),
        "rm /hello.elf"
    );

    // `create` trên list `Files` của workspace: gửi `write <path> <nội dung>` + `sync` xuống guest
    // (`KT-822`: arg là `tên\nnội dung`; `write /<tên> ` thiếu nội dung của KT-821 là lỗi).
    let list = cli
        .mirror
        .sorted_nodes()
        .into_iter()
        .find(|n| n.role == Role::List && n.actions.iter().any(|a| a == "create"))
        .expect("phải có list Files/create");
    let ev = cli
        .call(
            None,
            Action::Invoke {
                node: list.id,
                name: String::from("create"),
                arg: Value::Text(String::from("moi.txt\nnội dung")),
            },
        )
        .expect("gửi create");
    assert!(matches!(ev, Event::Ack { .. }), "create bị từ chối: {ev:?}");
    assert_eq!(
        rx.recv_timeout(Duration::from_secs(2))
            .expect("create phải ra CommandSink"),
        "write /moi.txt nội dung"
    );
    assert_eq!(
        rx.recv_timeout(Duration::from_secs(2))
            .expect("create phải ra CommandSink (sync)"),
        "sync"
    );
    let labels: Vec<String> = cli
        .mirror
        .sorted_nodes()
        .into_iter()
        .filter_map(|n| n.label)
        .collect();
    assert!(
        !labels.iter().any(|l| l == "moi.txt"),
        "create live không được rơi vào map demo trong RAM: {labels:?}"
    );
}

/// `KT-821`: khi hub **không** báo lệnh người dùng đang chạy, bảng `ps`/`ls` của nhịp poll nội bộ
/// bị lọc khỏi Terminal (kể cả khi chunk serial cắt ngang dòng); khi hub báo lệnh người dùng
/// (`set_console_user(true)`) thì bảng `ps`/`ls` người dùng gõ hiện đầy đủ, khung hex vẫn bị bỏ.
#[test]
fn append_console_loc_bang_poll_noi_bo_theo_co_hub() {
    let srv = HostedServer::start_live("127.0.0.1:0", 100).expect("server live");
    let addr = srv.addr().to_string();
    let mut cli = GatewayClient::connect(&addr, "local", 0).expect("client");
    cli.attach(None).expect("attach");

    // Poll `ps` nội bộ (mặc định hub không báo lệnh người dùng): bảng + khung hex bị bỏ, prompt còn.
    assert_eq!(
        srv.append_console(
            "shell>\n# shell: ps n=1\n  pid=1 state=Running\n# shell: ps-frame n=1 bytes=3 hex=000102\n"
        ),
        1,
        "phần prompt còn hiển thị nên trả 1"
    );
    let _ = cli.recv_event().expect("Upsert prompt");
    // Chunk cắt ngang dòng: nửa đầu dòng poll vẫn phải được giữ, không lọt ra Terminal.
    assert_eq!(
        srv.append_console("# shell: ps"),
        0,
        "nửa dòng poll bị giữ chờ"
    );
    assert_eq!(
        srv.append_console(" n=1\n  pid=1 state=Running\n"),
        0,
        "phần còn lại bị lọc"
    );
    let text = terminal_text(&cli);
    assert!(!text.contains("ps n="), "lọt bảng ps poll nội bộ: {text:?}");
    assert!(!text.contains("pid="), "lọt dòng pid poll nội bộ: {text:?}");
    assert!(!text.contains("ps-frame"), "lọt khung hex: {text:?}");
    assert!(text.contains("shell>"), "prompt phải còn: {text:?}");

    // Lệnh người dùng (`ps`/`ls`) — hub báo user=true ⇒ hiện đầy đủ (trừ khung hex).
    srv.set_console_user(true);
    assert_eq!(
        srv.append_console(
            "# shell: ps n=1\n  pid=1 state=Running\n# shell: ps-frame n=1 bytes=3 hex=000102\n"
        ),
        1
    );
    let _ = cli.recv_event().expect("Upsert bảng ps người dùng");
    let text = terminal_text(&cli);
    assert!(
        text.contains("pid=1 state=Running"),
        "bảng ps của người dùng phải hiện: {text:?}"
    );
    assert!(
        !text.contains("ps-frame"),
        "khung hex vẫn phải bị bỏ: {text:?}"
    );
    srv.set_console_user(false);

    // Poll `ls` nội bộ: entry + dòng neo bị bỏ.
    assert_eq!(
        srv.append_console("  f hello.elf\n# shell: ls n=1 path=/\n"),
        0,
        "poll ls bị lọc trọn"
    );
    let text = terminal_text(&cli);
    assert!(
        !text.contains("hello.elf"),
        "lọt entry ls poll nội bộ: {text:?}"
    );
    assert!(
        !text.contains("ls n="),
        "lọt dòng neo ls poll nội bộ: {text:?}"
    );

    // Lệnh `ls` người dùng gõ: entry + dòng neo hiện.
    srv.set_console_user(true);
    assert_eq!(
        srv.append_console("  f hello.elf\n# shell: ls n=1 path=/\n"),
        1
    );
    let _ = cli.recv_event().expect("Upsert bảng ls người dùng");
    let text = terminal_text(&cli);
    assert!(
        text.contains("f hello.elf"),
        "ls người dùng phải hiện: {text:?}"
    );
    assert!(
        text.contains("ls n=1 path=/"),
        "dòng neo ls người dùng phải hiện: {text:?}"
    );
}

/// `KT-821` (end-to-end `hub --serial`, không QEMU): bảng `ps` + khung `ps-frame` của nhịp poll nội
/// bộ **không** lọt vào Terminal, nhưng `--log` vẫn nhận nguyên văn; lệnh người dùng gõ thì hiện đầy
/// đủ. Đây là kiểm cả đường pump (cờ `set_console_user`) chứ không chỉ `append_console`.
#[test]
fn hub_live_an_bang_poll_nhung_hien_lenh_nguoi_dung() {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind console giả");
    let console_addr = listener.local_addr().expect("addr console");
    let console = thread::spawn(move || {
        let (mut sock, _) = listener.accept().expect("accept hub");
        let _ = sock.set_read_timeout(Some(Duration::from_millis(100)));
        sock.write_all(b"shell>\n").expect("gửi prompt đầu");
        let mut buf = [0u8; 512];
        let mut pending: Vec<u8> = Vec::new();
        let deadline = Instant::now() + Duration::from_secs(10);
        while Instant::now() < deadline {
            match sock.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => {
                    pending.extend_from_slice(&buf[..n]);
                    while let Some(pos) = pending.iter().position(|&b| b == b'\n') {
                        let line: Vec<u8> = pending.drain(..=pos).collect();
                        let line = String::from_utf8_lossy(&line).trim().to_string();
                        if line == "ps" {
                            // Hex phải là khung COBS **đủ hai đầu 0x00** (`00 01 00`), nếu không
                            // bridge ở host sẽ kẹt mode Frame và không trả text console nữa.
                            sock.write_all(
                                b"# shell: ps n=1\n  pid=7 state=Running\n# shell: ps-frame n=1 bytes=3 hex=000100\nshell>\n",
                            )
                            .expect("ghi khung giả vào socket console");
                        } else if line == "echo user-ok" {
                            sock.write_all(b"# shell: echo user-ok\nshell>\n")
                                .expect("ghi khung giả vào socket console");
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

    let log = std::env::temp_dir().join(format!("uigw-kt821-hub-{}.log", std::process::id()));
    let _ = std::fs::remove_file(&log);
    let log_str = log.to_string_lossy().to_string();
    let (mut child, addr) = spawn_hub(
        console_addr,
        &[
            "--ps-cmd",
            "ps\\n",
            "--ps-every-ms",
            "300",
            "--log",
            &log_str,
        ],
    );

    let mut cli = GatewayClient::connect(&addr, "local", 0).expect("client WS");
    cli.attach(None).expect("attach");
    // Chờ ít nhất hai prompt (prompt giả đầu + prompt của lượt poll) đã chảy vào mirror.
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline && terminal_text(&cli).matches("shell>").count() < 2 {
        if cli.recv_event().is_err() {
            break;
        }
    }
    let text = terminal_text(&cli);
    assert!(
        text.matches("shell>").count() >= 2,
        "phải thấy prompt của guest: {text:?}"
    );
    assert!(
        !text.contains("ps-frame"),
        "Terminal lọt dòng khung hex: {text:?}"
    );
    assert!(
        !text.contains("pid=7"),
        "Terminal lọt bảng ps của nhịp poll nội bộ: {text:?}"
    );

    // `--log` (nguồn của harness `grep -a`) vẫn phải có nguyên văn cả bảng lẫn khung.
    let deadline = Instant::now() + Duration::from_secs(3);
    let mut raw = String::new();
    while Instant::now() < deadline {
        raw = std::fs::read_to_string(&log).unwrap_or_default();
        if raw.contains("ps-frame n=1") {
            break;
        }
        thread::sleep(Duration::from_millis(50));
    }
    assert!(
        raw.contains("# shell: ps n=1"),
        "log thô mất bảng ps: {raw:?}"
    );
    assert!(
        raw.contains("  pid=7 state=Running"),
        "log thô mất dòng pid: {raw:?}"
    );
    assert!(
        raw.contains("# shell: ps-frame n=1 bytes=3 hex=000100"),
        "log thô mất nguyên văn khung ps-frame: {raw:?}"
    );

    // Lệnh người dùng gõ qua Terminal ⇒ hiện đầy đủ trên Terminal.
    cli.request_write().expect("xin lease");
    let term = cli
        .mirror
        .sorted_nodes()
        .into_iter()
        .find(|n| n.role == Role::Terminal)
        .expect("phải có Terminal");
    let ev = cli
        .call(
            None,
            Action::Invoke {
                node: term.id,
                name: String::from("run"),
                arg: Value::Text(String::from("echo user-ok")),
            },
        )
        .expect("gửi run");
    assert!(
        matches!(ev, Event::Ack { .. }),
        "run phải được chấp nhận: {ev:?}"
    );
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline && !terminal_text(&cli).contains("# shell: echo user-ok") {
        if cli.recv_event().is_err() {
            break;
        }
    }
    let text = terminal_text(&cli);
    assert!(
        text.contains("# shell: echo user-ok"),
        "kết quả lệnh người dùng phải hiện trên Terminal: {text:?}"
    );
    assert!(
        !text.contains("pid=7"),
        "sau lệnh người dùng vẫn không được lọt bảng ps poll: {text:?}"
    );

    child.kill().expect("SIGKILL hub");
    child.wait().expect("wait hub");
    console.join().expect("console task");
    let _ = std::fs::remove_file(&log);
}
