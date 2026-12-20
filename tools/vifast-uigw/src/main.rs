// SPDX-License-Identifier: MIT OR Apache-2.0
//! CLI cho Headless UI Gateway (`serve` / `agent`).
#![forbid(unsafe_code)]

use std::env;
use std::process::ExitCode;
use std::thread;
use std::time::{Duration, Instant};

mod audit_verify_cli;
mod bridge_cli;
mod desktop_relay_cli;
mod hub_cli;
mod render_cli;
mod static_host_cli;

use vifast_ui_proto::{Action, Event, Role, Value};
use vifast_uigw::client::GatewayClient;
use vifast_uigw::server::HostedServer;

/// Một dòng mô tả sự kiện semantic (cho `agent --follow`).
fn describe(ev: &Event) -> String {
    match ev {
        Event::Hello { client, actor } => format!("hello client={client} actor={actor:?}"),
        Event::Snapshot { seq, root, nodes } => {
            format!("snapshot seq={seq} root={root} nodes={}", nodes.len())
        }
        Event::Upsert { seq, node } => format!(
            "upsert seq={seq} id={} role={:?} label={:?}",
            node.id, node.role, node.label
        ),
        Event::Remove { seq, id } => format!("remove seq={seq} id={id}"),
        Event::Lease { seq, holder } => format!("lease seq={seq} holder={holder:?}"),
        Event::Ack { action_id, seq } => format!("ack action={action_id} seq={seq}"),
        Event::Rejected { action_id, reason } => {
            format!("rejected action={action_id} reason={reason:?}")
        }
        Event::ConfirmRequest {
            ticket,
            actor,
            summary,
        } => format!("confirm ticket={ticket} actor={actor:?} summary={summary}"),
        // **`KT-879`** — input/IME: chỉ in loại sự kiện, **không** in nội dung phím/preedit/commit.
        Event::Input(ie) => {
            let kind = match ie {
                vifast_ui_proto::InputEvent::Focus { .. } => "focus",
                vifast_ui_proto::InputEvent::Blur { .. } => "blur",
                vifast_ui_proto::InputEvent::Preedit { .. } => "preedit",
                vifast_ui_proto::InputEvent::PreeditClear { .. } => "preedit_clear",
                vifast_ui_proto::InputEvent::Commit { .. } => "commit",
                vifast_ui_proto::InputEvent::Replace { .. } => "replace",
                vifast_ui_proto::InputEvent::PassThrough { .. } => "pass_through",
            };
            format!("input {kind}")
        }
    }
}

fn usage() {
    eprintln!(
        "dùng:\n  \
         vifast-uigw serve [--bind 127.0.0.1:8787]\n  \
         vifast-uigw render --addr 127.0.0.1:8787 --out ui.svg [--role local] [--title NHÃN]\n  \
         vifast-uigw hub [--bind 127.0.0.1:8787] [--serial tcp:HOST:PORT] [--ps-cmd 'ps\\n']\n  \
         [--ps-every-ms MS] [--ls-every-ms MS] [--ls-cmd 'ls\\n'] [--log tệp] [--audit-log tệp]\n  \
         vifast-uigw agent --addr 127.0.0.1:8787 [--role agent|local|remote] [--id 1]\n  \
         [--tree | --cmd \"ls\" | --follow <giây> | --resume-test | --fs-sync-test]\n  \
         vifast-uigw static --bind 127.0.0.1:8787 --ws-url ws://127.0.0.1:<port>/ws?role=remote|agent&id=N\n  \
         (host tĩnh guest-direct KT-859: chỉ `/`, `/app.js`, `/proto.js`, `/config.js`; KHÔNG `/ws`)\n  \
         vifast-uigw audit-verify --log <audit.log> [--serial <serial.log> | --head-file <head.txt>]\n  \
         [--anchor <anchor.txt>] [--strict] [--allow-unanchored-tail] [--init-anchor] [--no-update-anchor]\n  \
         (KT-866b host-only: head ngoài + anchor bền + verifier; 0 OK, 2 TAMPER/TRUNCATED/ROLLBACK, 3 UNVERIFIED)"
    );
}

/// `seq` của sự kiện nằm trong log gateway (nếu có) — dùng để ghi nhớ mốc nối lại `last_seq`.
fn event_seq(ev: &Event) -> Option<u64> {
    match ev {
        Event::Snapshot { seq, .. }
        | Event::Upsert { seq, .. }
        | Event::Remove { seq, .. }
        | Event::Lease { seq, .. }
        | Event::Ack { seq, .. } => Some(*seq),
        _ => None,
    }
}

/// Mirror của client có node mang đúng nhãn `label` chưa.
fn has_label(cli: &GatewayClient, label: &str) -> bool {
    cli.mirror
        .sorted_nodes()
        .into_iter()
        .any(|n| n.label.as_deref() == Some(label))
}

/// Chờ mirror có node nhãn `label` (nhận và áp sự kiện trong lúc chờ, cập nhật `last_seq`).
fn wait_for_label(cli: &mut GatewayClient, label: &str, secs: u64, last_seq: &mut u64) -> bool {
    let started = Instant::now();
    loop {
        if has_label(cli, label) {
            return true;
        }
        if started.elapsed() > Duration::from_secs(secs) {
            return false;
        }
        match cli.recv_event() {
            Ok(ev) => {
                if let Some(seq) = event_seq(&ev) {
                    *last_seq = (*last_seq).max(seq);
                }
            }
            Err(_) => thread::sleep(Duration::from_millis(50)),
        }
    }
}

/// Chờ mirror **không còn** node nhãn `label` (dùng dọn tệp sau ca kiểm).
fn wait_for_absent(cli: &mut GatewayClient, label: &str, secs: u64, last_seq: &mut u64) -> bool {
    let started = Instant::now();
    loop {
        if !has_label(cli, label) {
            return true;
        }
        if started.elapsed() > Duration::from_secs(secs) {
            return false;
        }
        match cli.recv_event() {
            Ok(ev) => {
                if let Some(seq) = event_seq(&ev) {
                    *last_seq = (*last_seq).max(seq);
                }
            }
            Err(_) => thread::sleep(Duration::from_millis(50)),
        }
    }
}

/// **`KT-741`** — ca QEMU thật: **2 client** cùng thấy danh sách tệp `Files (guest)` cập nhật,
/// client B ngắt rồi nối lại bằng `Attach { last_seq }` **không** nhận `Snapshot` và không mất
/// state (vẫn thấy cả tệp cũ lẫn tệp mới). Trả mã thoát 0 khi mọi phép kiểm xanh.
fn run_fs_sync_test(addr: &str) -> ExitCode {
    const FILE_A: &str = "/kt741-a.txt";
    const FILE_B: &str = "/kt741-b.txt";
    const LABEL_A: &str = "f kt741-a.txt";
    const LABEL_B: &str = "f kt741-b.txt";
    let fail = |msg: &str| -> ExitCode {
        eprintln!("# fs-sync: FAIL {msg}");
        ExitCode::from(1)
    };

    // A = Local (được ghi, giữ writer lease); B = Remote(id 21) chỉ đọc.
    let mut a = match GatewayClient::connect(addr, "local", 0) {
        Ok(c) => c,
        Err(e) => return fail(&format!("kết nối A: {e}")),
    };
    if let Err(e) = a.attach(None).and_then(|_| a.request_write()) {
        return fail(&format!("A attach/lease: {e}"));
    }
    // Dọn tệp còn sót của lần chạy trước (shell báo lỗi nếu chưa có — bỏ qua, không phải phép kiểm).
    let _ = a.run_terminal_cmd(&format!("rm {FILE_A}"));
    let _ = a.run_terminal_cmd(&format!("rm {FILE_B}"));
    thread::sleep(Duration::from_millis(600));

    let mut b = match GatewayClient::connect(addr, "remote", 21) {
        Ok(c) => c,
        Err(e) => return fail(&format!("kết nối B: {e}")),
    };
    let mut b_seq = match b.attach(None) {
        Ok(Event::Ack { seq, .. }) => seq,
        Ok(other) => return fail(&format!("B attach không phải Ack: {other:?}")),
        Err(e) => return fail(&format!("B attach: {e}")),
    };

    // (1) A tạo tệp A; **cả A và B** phải thấy node tệp mới trong `Files (guest)`.
    if let Err(e) = a.run_terminal_cmd(&format!("write {FILE_A} kt741-sync")) {
        return fail(&format!("A gửi write {FILE_A}: {e}"));
    }
    let mut a_seq = 0u64;
    if !wait_for_label(&mut a, LABEL_A, 25, &mut a_seq) {
        return fail(&format!("A không thấy node `{LABEL_A}` sau 25 s"));
    }
    if !wait_for_label(&mut b, LABEL_A, 25, &mut b_seq) {
        return fail(&format!(
            "B không thấy node `{LABEL_A}` sau 25 s — 2 client KHÔNG đồng bộ danh sách tệp"
        ));
    }

    // (2) B mất mạng (đóng kết nối); A tạo thêm tệp B.
    drop(b);
    if let Err(e) = a.run_terminal_cmd(&format!("write {FILE_B} kt741-sync")) {
        return fail(&format!("A gửi write {FILE_B}: {e}"));
    }
    let mut a_seq2 = 0u64;
    if !wait_for_label(&mut a, LABEL_B, 25, &mut a_seq2) {
        return fail(&format!("A không thấy node `{LABEL_B}` sau 25 s"));
    }

    // (3) B nối lại bằng `Attach { last_seq }` ⇒ delta, KHÔNG Snapshot, giữ cả hai tệp.
    let mut b2 = match GatewayClient::connect(addr, "remote", 22) {
        Ok(c) => c,
        Err(e) => return fail(&format!("kết nối lại B: {e}")),
    };
    if let Err(e) = b2.attach(Some(b_seq)) {
        return fail(&format!("B attach(last_seq={b_seq}): {e}"));
    }
    let mut b2_seq = b_seq;
    let caught_up = wait_for_label(&mut b2, LABEL_B, 10, &mut b2_seq);
    let has_a = has_label(&b2, LABEL_A);
    let has_b = has_label(&b2, LABEL_B);
    let snapshots = b2.snapshots;
    let nodes = b2.mirror.sorted_nodes().len();

    // Dọn tệp của ca kiểm để lần chạy sau sạch (chờ guest xoá xong).
    let _ = a.run_terminal_cmd(&format!("rm {FILE_A}"));
    let _ = a.run_terminal_cmd(&format!("rm {FILE_B}"));
    let mut a_seq3 = 0u64;
    let cleaned = wait_for_absent(&mut a, LABEL_A, 15, &mut a_seq3)
        && wait_for_absent(&mut a, LABEL_B, 15, &mut a_seq3);

    let ok = caught_up && has_a && has_b && snapshots == 0;
    println!(
        "# fs-sync: two_clients=1 sync_a={} sync_b={} resume_delta={} snapshot={} last_seq={} b_nodes={} cleanup={}",
        (has_a && caught_up) as u8,
        has_b as u8,
        (snapshots == 0 && caught_up) as u8,
        snapshots,
        b_seq,
        nodes,
        cleaned as u8
    );
    if ok {
        println!("# fs-sync: OK — 2 client đồng bộ danh sách tệp + nối lại last_seq không mất state (b_nodes={nodes})");
        ExitCode::SUCCESS
    } else {
        fail(&format!(
            "kỳ vọng delta không Snapshot và còn cả 2 tệp: caught_up={caught_up} has_a={has_a} has_b={has_b} snapshots={snapshots}"
        ))
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    let Some(cmd) = args.first().map(String::as_str) else {
        usage();
        return ExitCode::from(2);
    };

    match cmd {
        "audit-verify" => audit_verify_cli::run(&args[1..]),
        "bridge" => bridge_cli::run(&args[1..]),
        "hub" => hub_cli::run(&args[1..]),
        "render" => render_cli::run(&args[1..]),
        "static" => {
            let mut bind = String::from("127.0.0.1:8787");
            let mut ws_url: Option<String> = None;
            let mut i = 1;
            while i < args.len() {
                match args[i].as_str() {
                    "--bind" if i + 1 < args.len() => {
                        bind = args[i + 1].clone();
                        i += 2;
                    }
                    "--ws-url" if i + 1 < args.len() => {
                        ws_url = Some(args[i + 1].clone());
                        i += 2;
                    }
                    "-h" | "--help" => {
                        usage();
                        return ExitCode::SUCCESS;
                    }
                    _ => i += 1,
                }
            }
            let Some(ws_url) = ws_url else {
                usage();
                return ExitCode::from(2);
            };
            static_host_cli::run(&bind, &ws_url)
        }
        "serve" => {
            let mut bind = String::from("127.0.0.1:8787");
            let mut i = 1;
            while i < args.len() {
                if args[i] == "--bind" && i + 1 < args.len() {
                    bind = args[i + 1].clone();
                    i += 2;
                } else {
                    i += 1;
                }
            }
            match HostedServer::start(&bind, 150) {
                Ok(srv) => {
                    println!("vifast-uigw listening on http://{}", srv.addr());
                    loop {
                        thread::sleep(Duration::from_secs(60));
                    }
                }
                Err(e) => {
                    eprintln!("lỗi khởi động server: {e}");
                    ExitCode::from(1)
                }
            }
        }
        "agent" => {
            let mut addr = String::from("127.0.0.1:8787");
            let mut role = String::from("agent");
            let mut id: u32 = 1;
            let mut run_cmd: Option<String> = None;
            let mut show_tree = false;
            let mut follow: Option<u64> = None;
            let mut spam: Option<u64> = None;
            let mut resume = false;
            let mut overflow = 0u32;
            let mut delete_label: Option<String> = None;
            let mut confirm_ticket: Option<u64> = None;
            let mut fs_open_label: Option<String> = None;
            let mut try_write = false;
            let mut fs_sync_test = false;
            let mut i = 1;
            while i < args.len() {
                match args[i].as_str() {
                    "--addr" if i + 1 < args.len() => {
                        addr = args[i + 1].clone();
                        i += 2;
                    }
                    "--role" if i + 1 < args.len() => {
                        role = args[i + 1].clone();
                        i += 2;
                    }
                    "--id" if i + 1 < args.len() => {
                        id = args[i + 1].parse().unwrap_or(1);
                        i += 2;
                    }
                    "--cmd" if i + 1 < args.len() => {
                        run_cmd = Some(args[i + 1].clone());
                        i += 2;
                    }
                    "--tree" => {
                        show_tree = true;
                        i += 1;
                    }
                    "--follow" if i + 1 < args.len() => {
                        follow = args[i + 1].parse().ok().or(Some(5));
                        i += 2;
                    }
                    "--spam" if i + 1 < args.len() => {
                        spam = args[i + 1].parse().ok();
                        i += 2;
                    }
                    "--resume-test" => {
                        resume = true;
                        i += 1;
                    }
                    "--overflow" if i + 1 < args.len() => {
                        overflow = args[i + 1].parse().unwrap_or(0);
                        i += 2;
                    }
                    "--delete" if i + 1 < args.len() => {
                        delete_label = Some(args[i + 1].clone());
                        i += 2;
                    }
                    "--try-write" => {
                        try_write = true;
                        i += 1;
                    }
                    "--fs-sync-test" => {
                        fs_sync_test = true;
                        i += 1;
                    }
                    "--fs-open" if i + 1 < args.len() => {
                        fs_open_label = Some(args[i + 1].clone());
                        i += 2;
                    }
                    "--confirm" if i + 1 < args.len() => {
                        confirm_ticket = args[i + 1].parse().ok();
                        i += 2;
                    }
                    _ => i += 1,
                }
            }
            if fs_sync_test {
                return run_fs_sync_test(&addr);
            }
            let mut cli = match GatewayClient::connect(&addr, &role, id) {
                Ok(c) => c,
                Err(e) => {
                    eprintln!("kết nối thất bại: {e}");
                    return ExitCode::from(1);
                }
            };
            if let Err(e) = cli.attach(None) {
                eprintln!("attach lỗi: {e}");
                return ExitCode::from(1);
            }
            if let Some(c) = run_cmd.clone() {
                match cli.request_write() {
                    Ok(Event::Ack { .. }) => {}
                    Ok(Event::Rejected { reason, .. }) => {
                        eprintln!("# cmd: lease bị từ chối ({reason:?}) — client khác đang giữ");
                        return ExitCode::from(3);
                    }
                    Ok(_) => {}
                    Err(e) => {
                        eprintln!("# cmd: xin lease lỗi: {e}");
                        return ExitCode::from(1);
                    }
                }
                match cli.run_terminal_cmd(&c) {
                    Ok(ev) => println!("kết quả: {ev:?}"),
                    Err(e) => {
                        eprintln!("gửi lệnh lỗi: {e}");
                        return ExitCode::from(1);
                    }
                }
                // **Luôn trả lease**: nếu không, tiến trình kế tiếp (vd. tab B) bị TTL 150 s chặn —
                // đây là lỗi thật gặp khi chạy `--fs --two-tabs` (tab A giữ lease của `rm`).
                match cli.call(
                    None,
                    Action::Session(vifast_ui_proto::SessionOp::ReleaseWrite),
                ) {
                    Ok(_) => {}
                    Err(e) => eprintln!("# cmd: trả lease lỗi (bỏ qua): {e}"),
                }
            }
            if try_write {
                // **G4-hosted** — chứng minh luật scope: `remote` **không** ghi được, `local` ghi được.
                let node = cli
                    .mirror
                    .sorted_nodes()
                    .into_iter()
                    .find(|n| n.label.as_deref() == Some("notes.txt"));
                let Some(node) = node else {
                    eprintln!("write: không thấy notes.txt trong cây");
                    return ExitCode::from(1);
                };
                let lease = match cli.request_write() {
                    Ok(Event::Ack { .. }) => String::from("ok"),
                    Ok(Event::Rejected { reason, .. }) => format!("rejected:{reason:?}"),
                    Ok(_) => String::from("ok"),
                    Err(e) => {
                        eprintln!("write: xin lease lỗi: {e}");
                        return ExitCode::from(1);
                    }
                };
                let outcome = match cli.call(
                    Some(node.version),
                    Action::Invoke {
                        node: node.id,
                        name: String::from("delete"),
                        arg: Value::None,
                    },
                ) {
                    Ok(Event::Rejected {
                        reason: vifast_ui_proto::RejectReason::Forbidden,
                        ..
                    }) => String::from("forbidden"),
                    Ok(Event::Rejected {
                        reason: vifast_ui_proto::RejectReason::NoWriteLease,
                        ..
                    }) => String::from("no-lease"),
                    Ok(Event::Rejected { reason, .. }) => format!("rejected:{reason:?}"),
                    Ok(_) => String::from("ok"),
                    Err(e) => {
                        eprintln!("write: gửi lỗi: {e}");
                        return ExitCode::from(1);
                    }
                };
                println!("# write: role={role} lease={lease} outcome={outcome}");
                // Trả lease để tiến trình kế tiếp (cùng cổng) không bị chặn bởi TTL 150 s.
                match cli.call(
                    None,
                    Action::Session(vifast_ui_proto::SessionOp::ReleaseWrite),
                ) {
                    Ok(_) => {}
                    Err(e) => eprintln!("# write: trả lease lỗi (bỏ qua): {e}"),
                }
            }
            // **`KT-741` guest (`DM-16`)** — mở một node tệp/thư mục của `Files (guest)` bằng
            // action `open`: thư mục ⇒ `FsRequest::List`, tệp ⇒ `Read` (qua `FsSink` khi hub
            // bật `--fs-bridge`); in outcome để harness grep.
            if let Some(label) = fs_open_label.clone() {
                let node = cli
                    .mirror
                    .sorted_nodes()
                    .into_iter()
                    .find(|n| n.label.as_deref() == Some(label.as_str()));
                let Some(node) = node else {
                    eprintln!("fs-open: không thấy node nhãn `{label}` trong cây");
                    return ExitCode::from(1);
                };
                let _ = cli.request_write();
                match cli.call(
                    Some(node.version),
                    Action::Invoke {
                        node: node.id,
                        name: String::from("open"),
                        arg: Value::None,
                    },
                ) {
                    Ok(ev) => println!("# fs-open: label={label} outcome={ev:?}"),
                    Err(e) => {
                        eprintln!("fs-open: gửi lỗi: {e}");
                        return ExitCode::from(1);
                    }
                }
                let _ = cli.call(
                    None,
                    Action::Session(vifast_ui_proto::SessionOp::ReleaseWrite),
                );
            }
            if let Some(label) = delete_label.clone() {
                // **G4-hosted** — hành động **phá huỷ** trên nút của workspace: agent bị policy đòi
                // xác nhận từ `Local`; in ra vé để người/tiến trình khác duyệt.
                if let Err(e) = cli.request_write() {
                    eprintln!("delete: xin lease lỗi: {e}");
                    return ExitCode::from(1);
                }
                let node = cli
                    .mirror
                    .sorted_nodes()
                    .into_iter()
                    .find(|n| n.label.as_deref().is_some_and(|l| l.contains(&label)));
                let Some(node) = node else {
                    eprintln!("delete: không thấy nút chứa `{label}`");
                    return ExitCode::from(1);
                };
                let deleted = cli.call(
                    Some(node.version),
                    Action::Invoke {
                        node: node.id,
                        name: String::from("delete"),
                        arg: Value::None,
                    },
                );
                match deleted {
                    Ok(Event::Rejected {
                        reason: vifast_ui_proto::RejectReason::NeedsConfirmation { ticket },
                        ..
                    }) => println!("# delete: ticket={ticket} reason=needs-confirmation"),
                    Ok(ev) => println!("# delete: event={ev:?}"),
                    Err(e) => {
                        eprintln!("delete: gửi lỗi: {e}");
                        return ExitCode::from(1);
                    }
                }
                // Nhường lease ngay: vé xác nhận đã in ra, tiến trình duyệt (`--confirm`) là client khác.
                match cli.call(
                    None,
                    Action::Session(vifast_ui_proto::SessionOp::ReleaseWrite),
                ) {
                    Ok(_) => {}
                    Err(e) => eprintln!("# delete: trả lease lỗi (bỏ qua): {e}"),
                }
            }
            if let Some(ticket) = confirm_ticket {
                if let Err(e) = cli.call(
                    None,
                    Action::Session(vifast_ui_proto::SessionOp::Confirm {
                        ticket,
                        approve: true,
                    }),
                ) {
                    eprintln!("confirm: lỗi: {e}");
                    return ExitCode::from(1);
                }
                println!("# confirm: ticket={ticket} approve=1");
            }
            if resume {
                // **G3-hosted** — mô phỏng tab mất mạng rồi nối lại **trên cùng gateway thật**:
                //  1) tab B (remote, chỉ đọc) attach, ghi nhớ `seq`;
                //  2) đóng B; tab A (local) gõ một lệnh ⇒ console đổi ⇒ sinh sự kiện trong lúc B vắng;
                //  3) B nối lại bằng `Attach { last_seq }` ⇒ **không** nhận Snapshot, chỉ nhận delta.
                let cmd = run_cmd
                    .clone()
                    .unwrap_or_else(|| String::from("echo resume-check"));
                let mut b1 = match GatewayClient::connect(&addr, "remote", 2) {
                    Ok(c) => c,
                    Err(e) => {
                        eprintln!("resume: kết nối B lỗi: {e}");
                        return ExitCode::from(1);
                    }
                };
                let ack = match b1.attach(None) {
                    Ok(ev) => ev,
                    Err(e) => {
                        eprintln!("resume: attach B lỗi: {e}");
                        return ExitCode::from(1);
                    }
                };
                let last_seq = match ack {
                    Event::Ack { seq, .. } => seq,
                    other => {
                        eprintln!("resume: chờ Ack, gặp {other:?}");
                        return ExitCode::from(1);
                    }
                };
                drop(b1); // "mất mạng"
                let mut a = match GatewayClient::connect(&addr, "local", 0) {
                    Ok(c) => c,
                    Err(e) => {
                        eprintln!("resume: kết nối A lỗi: {e}");
                        return ExitCode::from(1);
                    }
                };
                if let Err(e) = a.attach(None).and_then(|_| a.request_write()) {
                    eprintln!("resume: A chuẩn bị lỗi: {e}");
                    return ExitCode::from(1);
                }
                if let Err(e) = a.run_terminal_cmd(&cmd) {
                    eprintln!("resume: A gửi lệnh lỗi: {e}");
                    return ExitCode::from(1);
                }
                // `--overflow N`: sinh N sự kiện trong lúc B vắng mặt để `last_seq` của B **rơi khỏi**
                // `MAX_EVENT_LOG` (256) ⇒ lần attach sau phải nhận **Snapshot**, không phải delta.
                for n in 0..overflow {
                    if let Err(e) = a.run_terminal_cmd(&format!("echo over-{n}")) {
                        eprintln!("resume: A gửi lệnh overflow lỗi: {e}");
                        return ExitCode::from(1);
                    }
                }
                if overflow > 0 {
                    if let Err(e) = a.run_terminal_cmd(&cmd) {
                        eprintln!("resume: A gửi lệnh cuối lỗi: {e}");
                        return ExitCode::from(1);
                    }
                }
                thread::sleep(Duration::from_millis(1500));
                let mut b2 = match GatewayClient::connect(&addr, "remote", 3) {
                    Ok(c) => c,
                    Err(e) => {
                        eprintln!("resume: kết nối lại lỗi: {e}");
                        return ExitCode::from(1);
                    }
                };
                if let Err(e) = b2.attach(Some(last_seq)) {
                    eprintln!("resume: attach last_seq lỗi: {e}");
                    return ExitCode::from(1);
                }
                let mut delta = 0u32;
                let mut snapshot = 0u32;
                let started = Instant::now();
                loop {
                    let text_ok = b2
                        .mirror
                        .sorted_nodes()
                        .iter()
                        .any(|n| matches!(&n.value, Value::Text(t) if t.contains(&cmd)));
                    if text_ok || started.elapsed() > Duration::from_secs(4) {
                        let ok = if text_ok { 1 } else { 0 };
                        let nodes = b2.mirror.sorted_nodes().len();
                        println!(
                            "# resume: last_seq={last_seq} delta_after_ack={delta} nodes={nodes} snapshot={snapshot} snapshot_seen={} overflow={overflow} text_ok={ok}",
                            b2.snapshots
                        );
                        if ok == 0 {
                            return ExitCode::from(1);
                        }
                        if overflow > 0 && b2.snapshots == 0 {
                            eprintln!(
                                "resume: overflow mà không thấy Snapshot — luật last_seq sai"
                            );
                            return ExitCode::from(1);
                        }
                        break;
                    }
                    match b2.recv_event() {
                        Ok(Event::Upsert { .. }) | Ok(Event::Remove { .. }) => delta += 1,
                        Ok(Event::Snapshot { .. }) => snapshot += 1,
                        Ok(_) => {}
                        Err(_) => {
                            let nodes = b2.mirror.sorted_nodes().len();
                            println!(
                                "# resume: last_seq={last_seq} delta_after_ack={delta} nodes={nodes} snapshot={snapshot} text_ok=0"
                            );
                            return ExitCode::from(1);
                        }
                    }
                }
            }
            if let Some(n) = spam {
                // **G4-hosted** — gửi dồn để thấy **scope** chặn thật: gateway có hạn mức
                // `max_actions_per_window` (agent mặc định 30) ⇒ phần vượt bị `Rejected`.
                if let Err(e) = cli.request_write() {
                    eprintln!("spam: xin lease lỗi: {e}");
                }
                if let Some(term) = cli.find_by_role(Role::Terminal) {
                    let mut ok = 0u64;
                    let mut rejected = 0u64;
                    let mut first_reason = String::new();
                    for k in 0..n {
                        let cmd = format!("echo spam-{k}");
                        match cli.call(
                            None,
                            Action::Invoke {
                                node: term,
                                name: String::from("run"),
                                arg: Value::Text(cmd),
                            },
                        ) {
                            Ok(Event::Ack { .. }) => ok += 1,
                            Ok(Event::Rejected { reason, .. }) => {
                                rejected += 1;
                                if first_reason.is_empty() {
                                    first_reason = format!("{reason:?}");
                                }
                            }
                            Ok(_) => ok += 1,
                            Err(e) => {
                                eprintln!("spam dừng: {e}");
                                break;
                            }
                        }
                    }
                    println!(
                        "# spam: sent={n} ok={ok} rejected={rejected} first_reason={first_reason}"
                    );
                } else {
                    eprintln!("spam: không thấy nút Terminal");
                }
            }
            if let Some(secs) = follow {
                let started = Instant::now();
                let span = Duration::from_secs(secs.max(1));
                while started.elapsed() < span {
                    match cli.recv_event() {
                        Ok(ev) => println!("# event: {}", describe(&ev)),
                        Err(e)
                            if matches!(
                                e.kind(),
                                std::io::ErrorKind::WouldBlock
                                    | std::io::ErrorKind::TimedOut
                                    | std::io::ErrorKind::Interrupted
                            ) => {}
                        Err(e) => {
                            eprintln!("dừng theo dõi: {e}");
                            break;
                        }
                    }
                }
            }
            if show_tree || cli.mirror.nodes.is_empty() {
                for n in cli.mirror.sorted_nodes() {
                    println!(
                        "#{:<3} {:?} label={:?} ver={} actions={:?} val={:?}",
                        n.id, n.role, n.label, n.version, n.actions, n.value
                    );
                }
            }
            ExitCode::SUCCESS
        }
        _ => {
            usage();
            ExitCode::from(2)
        }
    }
}
