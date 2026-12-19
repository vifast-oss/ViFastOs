// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-823`** — System Dashboard, Process/App Launcher & điều khiển nguồn (`Sync`/`Reboot`/
//! `Shutdown`). Test 0 QEMU: parser log console thật của shell (`uname`/`uptime`/`date`/`free`/
//! `df`), cửa sổ `System` + nút điều khiển nguồn, `Processes` mang `kill`, `Ứng dụng` từ `*.elf`
//! với `spawn`, bộ lọc Terminal ẩn poll nội bộ, và hub `--serial` thật trên console giả (chứng
//! minh `uname` chỉ hỏi một lần, `free`/`df`/`uptime`/`date` theo chu kỳ).

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpListener};
use std::process::{Child, Command, Stdio};
use std::sync::{mpsc, Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use vifast_gateway_hosted::CommandSink;
use vifast_ui_proto::{Action, Event, RejectReason, Role, SessionOp, Value};
use vifast_uigw::bridge::{parse_ls_text, parse_ps_text, parse_system_text, ps_event, SystemInfo};
use vifast_uigw::client::GatewayClient;
use vifast_uigw::server::HostedServer;

const REAL_LOG: &str = "\
shell>
# shell: uname ViFastOs riscv64 bootinfo-v3
shell>
# shell: uptime ms=12345
shell>
# shell: date epoch=1767225600 utc=2026-01-01T00:00:00Z
shell>
# shell: free 6000/8192 KiB
shell>
# shell: df 6/8162 block
shell>
";

fn system_window_id(cli: &GatewayClient) -> u32 {
    cli.mirror
        .sorted_nodes()
        .into_iter()
        .find(|n| n.role == Role::Window && n.label.as_deref() == Some("System"))
        .expect("cửa sổ System")
        .id
}

fn button_id(cli: &GatewayClient, label: &str) -> u32 {
    let win = system_window_id(cli);
    cli.mirror
        .sorted_nodes()
        .into_iter()
        .find(|n| {
            n.parent == Some(win) && n.role == Role::Button && n.label.as_deref() == Some(label)
        })
        .unwrap_or_else(|| panic!("thiếu nút System `{label}`"))
        .id
}

fn system_label_text(cli: &GatewayClient, label: &str) -> String {
    let win = system_window_id(cli);
    let n = cli
        .mirror
        .sorted_nodes()
        .into_iter()
        .find(|n| {
            n.parent == Some(win) && n.role == Role::Label && n.label.as_deref() == Some(label)
        })
        .unwrap_or_else(|| panic!("thiếu Label `{label}` trong cửa sổ System"));
    match n.value {
        Value::Text(t) => t,
        other => panic!("Label `{label}` phải là Text, gặp {other:?}"),
    }
}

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

struct Collector(mpsc::Sender<String>);

impl CommandSink for Collector {
    fn send_command(&mut self, cmd: &str) {
        let _ = self.0.send(String::from(cmd));
    }
}

/// (1) Parser đọc đủ `uname`, `uptime`, `date`, `free`, `df` từ **đúng định dạng** shell sản phẩm
/// in ra (`user/programs/shell.rs` + `shell_cmds.rs`).
#[test]
fn parse_system_text_doc_du_nam_lenh_that_cua_shell() {
    let info = parse_system_text(REAL_LOG);
    assert_eq!(
        info.uname.as_deref(),
        Some("ViFastOs riscv64 bootinfo-v3"),
        "uname: {info:?}"
    );
    assert_eq!(info.uptime_ms, Some(12345), "uptime: {info:?}");
    assert_eq!(
        info.date.as_deref(),
        Some("epoch=1767225600 utc=2026-01-01T00:00:00Z"),
        "date: {info:?}"
    );
    assert_eq!(info.mem_kib, Some((6000, 8192)), "free: {info:?}");
    assert_eq!(info.disk_blocks, Some((6, 8162)), "df: {info:?}");
    assert!(!info.is_empty());
}

/// Dòng lỗi (`free khong san sang`, `df loi code=…`) không ghi đè giá trị hợp lệ đã có; `date err=`
/// được giữ để hiện lên dashboard; log không có marker hệ thống ⇒ rỗng, không đoán.
#[test]
fn parse_system_text_giu_gia_tri_tot_va_khong_doan_khi_loi() {
    let log = "\
# shell: free 0/0 KiB
# shell: free khong san sang
# shell: df 6/8162 block
# shell: df loi code=14
# shell: date err=18 name=NotSupported
";
    let info = parse_system_text(log);
    assert_eq!(
        info.mem_kib,
        Some((0, 0)),
        "dòng lỗi free không được xoá giá trị"
    );
    assert_eq!(info.disk_blocks, Some((6, 8162)));
    assert_eq!(info.date.as_deref(), Some("err=18 name=NotSupported"));
    assert!(info.uname.is_none());
    assert!(info.uptime_ms.is_none());
    assert!(!info.is_empty());
    assert!(
        parse_system_text("shell>\n# shell: echo hi\n").is_empty(),
        "không có marker hệ thống thì không được bịa số"
    );
}

/// Cửa sổ `System` có đủ 5 Label và 4 Button đúng tên hành động ngay khi hub khởi động.
#[test]
fn system_window_co_du_label_va_nut_dieu_khien() {
    let srv = HostedServer::start_live("127.0.0.1:0", 100).expect("server live");
    let addr = srv.addr().to_string();
    let mut cli = GatewayClient::connect(&addr, "local", 0).expect("client");
    cli.attach(None).expect("attach");
    let nodes = cli.mirror.sorted_nodes();
    let win = nodes
        .iter()
        .find(|n| n.role == Role::Window && n.label.as_deref() == Some("System"))
        .expect("phải có cửa sổ System");
    let kids: Vec<_> = win
        .children
        .iter()
        .filter_map(|id| cli.mirror.nodes.get(id))
        .collect();
    for label in ["uname", "uptime", "date", "RAM", "Disk"] {
        assert!(
            kids.iter()
                .any(|n| n.role == Role::Label && n.label.as_deref() == Some(label)),
            "thiếu Role::Label `{label}` trong System: {kids:?}"
        );
    }
    for (label, action) in [
        ("Làm mới", "refresh"),
        ("Đồng bộ đĩa", "sync"),
        ("Khởi động lại", "reboot"),
        ("Tắt máy", "shutdown"),
    ] {
        let b = kids
            .iter()
            .find(|n| n.role == Role::Button && n.label.as_deref() == Some(label))
            .unwrap_or_else(|| panic!("thiếu Role::Button `{label}` trong System"));
        assert!(
            b.actions.iter().any(|a| a == action),
            "nút `{label}` phải có action `{action}`, đang có {:?}",
            b.actions
        );
    }
}

/// Hub cập nhật đúng 5 `Role::Label` từ `SystemInfo`; lần cập nhật thiếu trường không xoá trường cũ.
#[test]
fn ingest_system_text_cap_nhat_nhan_uname_uptime_date_ram_disk() {
    let srv = HostedServer::start_live("127.0.0.1:0", 100).expect("server live");
    let info = parse_system_text(REAL_LOG);
    assert_eq!(srv.ingest_system_text(&info), 5, "phải cập nhật đủ 5 nhãn");
    let addr = srv.addr().to_string();
    let mut cli = GatewayClient::connect(&addr, "local", 0).expect("client");
    cli.attach(None).expect("attach");
    assert_eq!(
        system_label_text(&cli, "uname"),
        "ViFastOs riscv64 bootinfo-v3"
    );
    assert_eq!(system_label_text(&cli, "uptime"), "12345 ms");
    assert_eq!(
        system_label_text(&cli, "date"),
        "epoch=1767225600 utc=2026-01-01T00:00:00Z"
    );
    assert_eq!(system_label_text(&cli, "RAM"), "6000/8192 KiB");
    assert_eq!(system_label_text(&cli, "Disk"), "6/8162 block");

    let partial = SystemInfo {
        mem_kib: Some((1, 2)),
        ..Default::default()
    };
    assert_eq!(srv.ingest_system_text(&partial), 1, "chỉ RAM đổi");
    let mut cli2 = GatewayClient::connect(&addr, "local", 0).expect("client 2");
    cli2.attach(None).expect("attach 2");
    assert_eq!(system_label_text(&cli2, "RAM"), "1/2 KiB");
    assert_eq!(
        system_label_text(&cli2, "uname"),
        "ViFastOs riscv64 bootinfo-v3",
        "thiếu trường thì không được xoá nhãn cũ"
    );
}

/// Nút `System` (Local) gửi đúng lệnh thật ra `CommandSink`: `sync`/`reboot`/`shutdown` và
/// `refresh` → `free`,`df`,`uptime`,`date` (không gửi `uname`).
#[test]
fn nut_system_gui_lenh_that_vao_guest_va_refresh_gui_bon_lenh_poll() {
    let srv = HostedServer::start_live("127.0.0.1:0", 100).expect("server live");
    let (tx, rx) = mpsc::channel::<String>();
    srv.set_command_sink(Box::new(Collector(tx)));
    let addr = srv.addr().to_string();
    let mut cli = GatewayClient::connect(&addr, "local", 0).expect("client");
    cli.attach(None).expect("attach");
    cli.request_write().expect("xin quyền ghi (Local)");
    for (label, action) in [
        ("Đồng bộ đĩa", "sync"),
        ("Khởi động lại", "reboot"),
        ("Tắt máy", "shutdown"),
    ] {
        let node = button_id(&cli, label);
        let ev = cli
            .call(
                None,
                Action::Invoke {
                    node,
                    name: String::from(action),
                    arg: Value::None,
                },
            )
            .expect("gửi Invoke nút System");
        assert!(
            matches!(ev, Event::Ack { .. }),
            "nút `{label}` phải Ack: {ev:?}"
        );
        assert_eq!(
            rx.recv_timeout(Duration::from_secs(2))
                .expect("lệnh nút System phải ra CommandSink"),
            action,
            "nút `{label}` phải gửi `{action}`"
        );
    }
    let node = button_id(&cli, "Làm mới");
    let ev = cli
        .call(
            None,
            Action::Invoke {
                node,
                name: String::from("refresh"),
                arg: Value::None,
            },
        )
        .expect("gửi refresh");
    assert!(matches!(ev, Event::Ack { .. }), "refresh phải Ack: {ev:?}");
    for cmd in ["free", "df", "uptime", "date"] {
        assert_eq!(
            rx.recv_timeout(Duration::from_secs(2))
                .expect("refresh phải gửi bốn lệnh poll"),
            cmd
        );
    }
    assert!(
        rx.recv_timeout(Duration::from_millis(100)).is_err(),
        "refresh không được gửi thêm lệnh ngoài bốn lệnh poll"
    );
}

/// `Agent` bấm nút `Khởi động lại` ⇒ `NeedsConfirmation`; `Local` nhận `ConfirmRequest`, duyệt
/// xong mới gửi `reboot` xuống guest. Trước sửa `Agent` bị `Deny` (không nằm trong scope) ⇒ ĐỎ.
#[test]
fn agent_bam_nut_nguon_phai_cho_local_duyet_roi_moi_gui_lenh() {
    let srv = HostedServer::start_live("127.0.0.1:0", 100).expect("server live");
    let (tx, rx) = mpsc::channel::<String>();
    srv.set_command_sink(Box::new(Collector(tx)));
    let addr = srv.addr().to_string();
    let mut local = GatewayClient::connect(&addr, "local", 0).expect("local");
    local.attach(None).expect("local attach");
    let mut agent = GatewayClient::connect(&addr, "agent", 7).expect("agent");
    agent.attach(None).expect("agent attach");
    agent.request_write().expect("agent lease");

    let node = button_id(&agent, "Khởi động lại");
    let rej = agent
        .call(
            None,
            Action::Invoke {
                node,
                name: String::from("reboot"),
                arg: Value::None,
            },
        )
        .expect("gửi Invoke reboot");
    let ticket = match rej {
        Event::Rejected {
            reason: RejectReason::NeedsConfirmation { ticket },
            ..
        } => ticket,
        other => panic!("Agent bấm nút nguồn phải bị NeedsConfirmation, gặp {other:?}"),
    };
    assert!(
        rx.recv_timeout(Duration::from_millis(150)).is_err(),
        "chưa được Local duyệt thì không được gửi `reboot` xuống guest"
    );
    let mut got_confirm = false;
    for _ in 0..8 {
        match local.recv_event() {
            Ok(Event::ConfirmRequest { ticket: t, .. }) if t == ticket => {
                got_confirm = true;
                break;
            }
            Ok(_) => {}
            Err(e) => panic!("local không nhận được ConfirmRequest: {e}"),
        }
    }
    assert!(got_confirm, "Local phải nhận ConfirmRequest cho nút nguồn");
    let ev = local
        .call(
            None,
            Action::Session(SessionOp::Confirm {
                ticket,
                approve: true,
            }),
        )
        .expect("Local duyệt");
    assert!(matches!(ev, Event::Ack { .. }), "duyệt phải Ack: {ev:?}");
    assert_eq!(
        rx.recv_timeout(Duration::from_secs(2))
            .expect("sau khi duyệt phải gửi reboot"),
        "reboot"
    );
}

/// `Processes` mang action `kill`: `Local` gọi `kill <pid>` thẳng; `Agent` phải qua
/// `NeedsConfirmation` rồi `Local` duyệt mới gửi lệnh.
#[test]
fn kill_tu_processes_local_goi_thang_agent_phai_cho_xac_nhan() {
    let srv = HostedServer::start_live("127.0.0.1:0", 100).expect("server live");
    let (tx, rx) = mpsc::channel::<String>();
    srv.set_command_sink(Box::new(Collector(tx)));
    let table = "# shell: ps n=2\n  pid=1 state=Running\n  pid=7 state=Blocked suspended\n";
    assert_eq!(
        srv.ingest_guest_snapshot(&ps_event(&parse_ps_text(table), "ViFastOs Guest")),
        2
    );
    let addr = srv.addr().to_string();
    let mut local = GatewayClient::connect(&addr, "local", 0).expect("local");
    local.attach(None).expect("local attach");
    let mut agent = GatewayClient::connect(&addr, "agent", 7).expect("agent");
    agent.attach(None).expect("agent attach");
    agent.request_write().expect("agent lease");

    let item = agent
        .mirror
        .sorted_nodes()
        .into_iter()
        .find(|n| n.role == Role::ListItem && n.value == Value::Int(1))
        .expect("mục tiến trình pid=1");
    assert!(
        item.actions.iter().any(|a| a == "kill"),
        "mục Processes phải mang action kill: {:?}",
        item.actions
    );
    let rej = agent
        .call(
            Some(item.version),
            Action::Invoke {
                node: item.id,
                name: String::from("kill"),
                arg: Value::None,
            },
        )
        .expect("agent kill");
    let ticket = match rej {
        Event::Rejected {
            reason: RejectReason::NeedsConfirmation { ticket },
            ..
        } => ticket,
        other => panic!("Agent kill phải NeedsConfirmation, gặp {other:?}"),
    };
    let mut got_confirm = false;
    for _ in 0..8 {
        match local.recv_event() {
            Ok(Event::ConfirmRequest { ticket: t, .. }) if t == ticket => {
                got_confirm = true;
                break;
            }
            Ok(_) => {}
            Err(e) => panic!("local không nhận được ConfirmRequest: {e}"),
        }
    }
    assert!(got_confirm);
    local
        .call(
            None,
            Action::Session(SessionOp::Confirm {
                ticket,
                approve: true,
            }),
        )
        .expect("Local duyệt kill");
    assert_eq!(
        rx.recv_timeout(Duration::from_secs(2))
            .expect("sau duyệt phải gửi kill"),
        "kill 1"
    );

    // Local tự lấy lease (được phép giành lại) và kill pid=7 gọi thẳng.
    local.request_write().expect("local lease");
    let item7 = local
        .mirror
        .sorted_nodes()
        .into_iter()
        .find(|n| n.role == Role::ListItem && n.value == Value::Int(7))
        .expect("mục tiến trình pid=7");
    let ev = local
        .call(
            Some(item7.version),
            Action::Invoke {
                node: item7.id,
                name: String::from("kill"),
                arg: Value::None,
            },
        )
        .expect("local kill");
    assert!(
        matches!(ev, Event::Ack { .. }),
        "Local kill phải Ack: {ev:?}"
    );
    assert_eq!(
        rx.recv_timeout(Duration::from_secs(2))
            .expect("local kill phải gửi lệnh"),
        "kill 7"
    );
}

/// Panel `Ứng dụng` liệt kê đúng các `*.elf` (loại `f`) từ `Files (guest)`, mỗi mục có action
/// `spawn`; bấm `spawn` gửi `spawn <path>`; danh sách không còn `*.elf` thì panel rỗng.
#[test]
fn apps_tu_files_guest_loc_elf_va_spawn_gui_lenh() {
    let srv = HostedServer::start_live("127.0.0.1:0", 100).expect("server live");
    let (tx, rx) = mpsc::channel::<String>();
    srv.set_command_sink(Box::new(Collector(tx)));
    let entries = parse_ls_text(
        "  f hello.elf\n  f readme.txt\n  d sub\n  f world.elf\n# shell: ls n=4 path=/\n",
    );
    assert_eq!(srv.ingest_guest_files(&entries), 4);
    let addr = srv.addr().to_string();
    let mut cli = GatewayClient::connect(&addr, "local", 0).expect("client");
    cli.attach(None).expect("attach");
    let nodes = cli.mirror.sorted_nodes();
    let win = nodes
        .iter()
        .find(|n| n.role == Role::Window && n.label.as_deref() == Some("Ứng dụng"))
        .expect("phải có cửa sổ Ứng dụng");
    let list = nodes
        .iter()
        .find(|n| n.parent == Some(win.id) && n.role == Role::List)
        .expect("List ELF");
    let labels: Vec<String> = list
        .children
        .iter()
        .filter_map(|id| cli.mirror.nodes.get(id))
        .filter_map(|n| n.label.clone())
        .collect();
    assert!(labels.iter().any(|l| l == "hello.elf"), "{labels:?}");
    assert!(labels.iter().any(|l| l == "world.elf"), "{labels:?}");
    assert!(
        !labels.iter().any(|l| l == "readme.txt" || l == "sub"),
        "chỉ tệp *.elf được vào Ứng dụng: {labels:?}"
    );
    let app = cli
        .mirror
        .sorted_nodes()
        .into_iter()
        .find(|n| n.label.as_deref() == Some("hello.elf"))
        .expect("mục hello.elf");
    assert!(
        app.actions.iter().any(|a| a == "spawn"),
        "mục ứng dụng phải có action spawn: {:?}",
        app.actions
    );
    assert_eq!(app.value, Value::Text(String::from("/hello.elf")));
    cli.request_write().expect("lease");
    let ev = cli
        .call(
            Some(app.version),
            Action::Invoke {
                node: app.id,
                name: String::from("spawn"),
                arg: Value::None,
            },
        )
        .expect("spawn");
    assert!(matches!(ev, Event::Ack { .. }), "spawn phải Ack: {ev:?}");
    assert_eq!(
        rx.recv_timeout(Duration::from_secs(2))
            .expect("spawn phải gửi lệnh"),
        "spawn /hello.elf"
    );

    // Không còn `*.elf` ⇒ panel `Ứng dụng` rỗng (không giữ ảnh chụp cũ).
    let non_elf = parse_ls_text("  f readme.txt\n# shell: ls n=1 path=/\n");
    assert_eq!(srv.ingest_guest_files(&non_elf), 1);
    let mut cli2 = GatewayClient::connect(&addr, "local", 0).expect("client 2");
    cli2.attach(None).expect("attach 2");
    let nodes2 = cli2.mirror.sorted_nodes();
    let win2 = nodes2
        .iter()
        .find(|n| n.role == Role::Window && n.label.as_deref() == Some("Ứng dụng"))
        .expect("vẫn phải có cửa sổ Ứng dụng");
    let list2 = nodes2
        .iter()
        .find(|n| n.parent == Some(win2.id) && n.role == Role::List)
        .expect("List ELF");
    assert!(
        list2.children.is_empty(),
        "không còn tệp .elf thì panel Ứng dụng phải rỗng: {:?}",
        list2.children
    );
}

/// Bộ lọc Terminal ẩn kết quả poll `System` nội bộ (`uname`/`uptime`/`date`/`free`/`df`) khi
/// không có lệnh người dùng; khi hub báo lệnh người dùng chạy thì hiện đầy đủ. Node `System` vẫn
/// cập nhật từ log thô (không đi qua bộ lọc) — kiểm ở `ingest_system_text`.
#[test]
fn append_console_an_ket_qua_poll_system_khi_khong_co_lenh_nguoi_dung() {
    let srv = HostedServer::start_live("127.0.0.1:0", 100).expect("server live");
    let addr = srv.addr().to_string();
    let mut cli = GatewayClient::connect(&addr, "local", 0).expect("client");
    cli.attach(None).expect("attach");
    let poll = "shell>\n# shell: uname ViFastOs riscv64 bootinfo-v3\n# shell: free 6000/8192 KiB\n# shell: df 6/8162 block\n# shell: uptime ms=123\n# shell: date epoch=1767225600 utc=2026-01-01T00:00:00Z\n";
    assert_eq!(
        srv.append_console(poll),
        1,
        "prompt còn hiển thị nên phải cập nhật Terminal"
    );
    let _ = cli.recv_event().expect("Upsert Terminal");
    let text = terminal_text(&cli);
    assert!(text.contains("shell>"), "prompt phải còn: {text:?}");
    for hidden in [
        "uname ViFastOs",
        "free 6000/8192",
        "df 6/8162",
        "uptime ms=",
        "date epoch=",
    ] {
        assert!(
            !text.contains(hidden),
            "Terminal lọt kết quả poll System `{hidden}`: {text:?}"
        );
    }

    srv.set_console_user(true);
    assert_eq!(
        srv.append_console("# shell: uname ViFastOs riscv64 bootinfo-v3\n"),
        1
    );
    let _ = cli.recv_event().expect("Upsert Terminal người dùng");
    assert!(
        terminal_text(&cli).contains("uname ViFastOs riscv64 bootinfo-v3"),
        "lệnh người dùng gõ phải hiện: {:?}",
        terminal_text(&cli)
    );
}

struct FakeConsole {
    addr: SocketAddr,
    handle: thread::JoinHandle<()>,
    seen: Arc<Mutex<Vec<String>>>,
}

/// Console giả trả lời đúng định dạng shell sản phẩm cho 5 lệnh hệ thống; ghi lại mọi dòng hub gửi.
fn fake_system_console() -> FakeConsole {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind console giả");
    let addr = listener.local_addr().expect("addr console");
    let seen = Arc::new(Mutex::new(Vec::new()));
    let seen2 = Arc::clone(&seen);
    let handle = thread::spawn(move || {
        let (mut sock, _) = listener.accept().expect("accept hub");
        let _ = sock.set_read_timeout(Some(Duration::from_millis(100)));
        let _ = sock.write_all(b"shell>\n");
        let mut pending: Vec<u8> = Vec::new();
        let mut buf = [0u8; 256];
        let deadline = Instant::now() + Duration::from_secs(15);
        while Instant::now() < deadline {
            match sock.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => {
                    pending.extend_from_slice(&buf[..n]);
                    while let Some(pos) = pending.iter().position(|&b| b == b'\n') {
                        let line: Vec<u8> = pending.drain(..=pos).collect();
                        let line = String::from_utf8_lossy(&line).trim().to_string();
                        if line.is_empty() {
                            continue;
                        }
                        if let Ok(mut log) = seen2.lock() {
                            log.push(line.clone());
                        }
                        let reply = match line.as_str() {
                            "uname" => "# shell: uname ViFastOs riscv64 bootinfo-v3\n",
                            "uptime" => "# shell: uptime ms=12345\n",
                            "date" => "# shell: date epoch=1767225600 utc=2026-01-01T00:00:00Z\n",
                            "free" => "# shell: free 6000/8192 KiB\n",
                            "df" => "# shell: df 6/8162 block\n",
                            _ => "",
                        };
                        if !reply.is_empty() {
                            let _ = sock.write_all(reply.as_bytes());
                        }
                        let _ = sock.write_all(b"shell>\n");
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
    FakeConsole { addr, handle, seen }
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

/// End-to-end `hub --serial` trên console giả: `uname` chỉ được gửi **đúng một lần** sau prompt
/// đầu; `free`/`df`/`uptime`/`date` được hỏi lại theo chu kỳ (`--sys-every-ms 300`); các nhãn
/// `System` được cập nhật; output poll nội bộ bị ẩn khỏi Terminal.
#[test]
fn hub_poll_system_uname_mot_lan_va_cap_nhat_nhan_khong_lot_terminal() {
    let console = fake_system_console();
    let (mut child, addr) = spawn_hub(console.addr, &["--sys-every-ms", "300"]);
    let mut cli = GatewayClient::connect(&addr, "local", 0).expect("client");
    cli.attach(None).expect("attach");
    let deadline = Instant::now() + Duration::from_secs(8);
    loop {
        let ram = cli
            .mirror
            .sorted_nodes()
            .into_iter()
            .find(|n| n.label.as_deref() == Some("RAM"))
            .map(|n| n.value);
        if ram == Some(Value::Text(String::from("6000/8192 KiB"))) {
            break;
        }
        if Instant::now() >= deadline {
            panic!(
                "nhãn System không được cập nhật kịp: {:?}",
                cli.mirror.sorted_nodes()
            );
        }
        let _ = cli.recv_event().expect("event từ hub");
    }
    assert_eq!(
        system_label_text(&cli, "uname"),
        "ViFastOs riscv64 bootinfo-v3"
    );
    assert_eq!(system_label_text(&cli, "uptime"), "12345 ms");
    assert_eq!(
        system_label_text(&cli, "date"),
        "epoch=1767225600 utc=2026-01-01T00:00:00Z"
    );
    assert_eq!(system_label_text(&cli, "RAM"), "6000/8192 KiB");
    assert_eq!(system_label_text(&cli, "Disk"), "6/8162 block");

    // Vài nhịp poll nữa: `uname` vẫn chỉ một lần; `free`/`df`/`uptime`/`date` lặp theo chu kỳ.
    thread::sleep(Duration::from_millis(1200));
    let seen = console.seen.lock().expect("khoá seen").clone();
    assert_eq!(
        seen.iter().filter(|c| c.as_str() == "uname").count(),
        1,
        "uname chỉ được hỏi đúng một lần: {seen:?}"
    );
    for cmd in ["free", "df", "uptime", "date"] {
        assert!(
            seen.iter().filter(|c| c.as_str() == cmd).count() >= 2,
            "`{cmd}` phải được poll lặp lại theo chu kỳ: {seen:?}"
        );
    }
    let term = terminal_text(&cli);
    assert!(
        !term.contains("ViFastOs riscv64 bootinfo-v3")
            && !term.contains("6000/8192 KiB")
            && !term.contains("6/8162 block"),
        "output poll System nội bộ phải bị ẩn khỏi Terminal: {term:?}"
    );

    child.kill().expect("SIGKILL hub");
    child.wait().expect("wait hub");
    console.handle.join().expect("console task");
}
