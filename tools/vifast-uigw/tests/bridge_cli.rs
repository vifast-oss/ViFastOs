// SPDX-License-Identifier: MIT OR Apache-2.0
//! Test **CLI** của bridge G1 (`KT-739`): chạy thật `vifast-uigw bridge` nói chuyện với một console
//! giả (TCP chardev) — 0 QEMU, 0 kernel. Kiểm cả hai đường: `--ps-cmd` (đường lui 0-kernel) và
//! `--frames` (khung COBS thật do guest gửi).

use std::io::{Read, Write};
use std::net::TcpListener;
use std::process::{Command, Stdio};
use std::thread;
use std::time::Duration;

use vifast_ui_proto::frame;
use vifast_uigw::bridge::{ps_event, PsEntry};

fn entry(pid: u64, state: &str) -> PsEntry {
    PsEntry {
        pid,
        state: String::from(state),
        suspended: false,
    }
}

/// Console giả: in `hello`, nếu có `reply` thì chờ **một** lệnh từ bridge rồi in `reply`.
fn fake_console(hello: Vec<u8>, reply: Option<Vec<u8>>) -> (String, thread::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind 127.0.0.1:0");
    let addr = listener.local_addr().expect("local_addr");
    let h = thread::spawn(move || {
        let (mut s, _) = listener.accept().expect("accept");
        s.write_all(&hello).expect("ghi hello");
        s.flush().expect("flush");
        if let Some(reply) = reply {
            let mut buf = [0u8; 64];
            let _ = s.read(&mut buf);
            s.write_all(&reply).expect("ghi reply");
            s.flush().expect("flush");
        }
        thread::sleep(Duration::from_millis(200));
    });
    (format!("tcp:{addr}"), h)
}

fn run_bridge(serial: &str, extra: &[&str]) -> std::process::Output {
    let mut args: Vec<&str> = vec!["bridge", "--serial", serial, "--timeout-ms", "700"];
    args.extend_from_slice(extra);
    Command::new(env!("CARGO_BIN_EXE_vifast-uigw"))
        .args(&args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .expect("chạy vifast-uigw bridge")
}

const PS_TABLE: &[u8] =
    b"# shell: ps n=2\n  pid=1 state=Running\n  pid=4 state=Blocked suspended\n";

#[test]
fn cli_ps_cmd_boots_handshake_then_reads_table() {
    // Guest in lời chào, bridge chờ byte đầu rồi bơm `ps\n`; guest trả bảng thật.
    let (serial, guest) = fake_console(
        b"# viFastOs riscv64: boot ok\nshell>\n".to_vec(),
        Some(PS_TABLE.to_vec()),
    );
    let out = run_bridge(&serial, &["--ps-cmd", "ps\\n"]);
    guest.join().expect("guest join");

    let text = String::from_utf8_lossy(&out.stdout);
    assert!(
        text.contains("# ps: n=2 src=console"),
        "phải dựng Snapshot từ bảng console (stdout={text:?})"
    );
    assert!(
        text.contains("  pid=1 state=Running"),
        "thiếu tiến trình 1 (stdout={text:?})"
    );
    assert!(
        text.contains("frames_ok=0"),
        "`--ps-cmd` không được giả làm khung guest (stdout={text:?})"
    );
    assert_eq!(out.status.code(), Some(0), "stdout={text:?}");
}

#[test]
fn cli_ps_cmd_keeps_suspended_flag() {
    let (serial, guest) = fake_console(b"shell>\n".to_vec(), Some(PS_TABLE.to_vec()));
    let out = run_bridge(&serial, &["--ps-cmd", "ps\\n"]);
    guest.join().expect("guest join");
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(
        text.contains("  pid=4 state=Blocked suspended"),
        "mất cờ suspended (stdout={text:?})"
    );
    assert_eq!(out.status.code(), Some(0));
}

#[test]
fn cli_frames_counts_real_guest_frame() {
    // Guest gửi text rồi **khung thật** (`0x00 ++ COBS`); bridge đếm đúng và thoát 0 với `--frames 1`.
    let payload = vifast_ui_proto::encode_event(&ps_event(
        &[entry(1, "Running"), entry(3, "Ready")],
        "ViFastOs Guest",
    ));
    let mut body = b"console text truoc khung\n".to_vec();
    body.push(0);
    body.extend(frame::encode(&payload));
    let (serial, guest) = fake_console(body, None);
    let out = run_bridge(&serial, &["--frames", "1"]);
    guest.join().expect("guest join");

    let text = String::from_utf8_lossy(&out.stdout);
    assert!(
        text.contains("frames_ok=1"),
        "phải đếm đúng một khung (stdout={text:?})"
    );
    assert!(
        text.contains("events=1"),
        "phải áp được một sự kiện (stdout={text:?})"
    );
    assert_eq!(out.status.code(), Some(0));
}

#[test]
fn cli_no_frame_exits_3_with_no_link() {
    // Chỉ có text, không có khung: không panic, hết trần `--wall-ms` ⇒ in `no link`, mã 3.
    let (serial, guest) = fake_console(b"chi co text\n".to_vec(), None);
    let out = run_bridge(&serial, &["--frames", "1", "--wall-ms", "400"]);
    guest.join().expect("guest join");

    let text = String::from_utf8_lossy(&out.stdout);
    let err = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(3), "stdout={text:?} stderr={err:?}");
    assert!(
        err.contains("# bridge: no link"),
        "phải báo no link ở stderr (stderr={err:?})"
    );
    assert!(
        text.contains("frames_ok=0"),
        "phải in thống kê (stdout={text:?})"
    );
}

#[test]
fn cli_log_file_gets_console_text() {
    let dir = std::env::temp_dir().join(format!("uigw-bridge-{}", std::process::id()));
    let _ = std::fs::create_dir_all(&dir);
    let log = dir.join("console.log");
    let (serial, guest) = fake_console(b"dong console 1\ndong console 2\n".to_vec(), None);
    let out = run_bridge(
        &serial,
        &[
            "--frames",
            "1",
            "--wall-ms",
            "400",
            "--log",
            log.to_str().unwrap(),
        ],
    );
    guest.join().expect("guest join");
    assert_eq!(out.status.code(), Some(3));
    let logged = std::fs::read_to_string(&log).expect("đọc --log");
    assert!(
        logged.contains("dong console 1") && logged.contains("dong console 2"),
        "--log phải giữ text console: {logged:?}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn cli_replays_frame_from_log_file() {
    // Đúng đường "chấm lại log QEMU": đọc **tệp** console đã ghi (text + khung) mà không cần QEMU.
    let dir = std::env::temp_dir().join(format!("uigw-replay-{}", std::process::id()));
    let _ = std::fs::create_dir_all(&dir);
    let log = dir.join("console.log");
    let payload = vifast_ui_proto::encode_event(&ps_event(
        &[entry(1, "Running"), entry(2, "Ready")],
        "ViFastOs Guest",
    ));
    let mut bytes = b"# viFastOs riscv64: boot ok\nshell>\n# shell: ps n=2\n".to_vec();
    bytes.extend_from_slice(b"  pid=1 state=Running\n  pid=2 state=Ready\n");
    bytes.push(0);
    bytes.extend(frame::encode(&payload));
    bytes.extend_from_slice(b"\n# shell: ps-frame n=2 bytes=90\n");
    std::fs::write(&log, &bytes).expect("ghi log");

    let out = run_bridge(&format!("file:{}", log.display()), &["--frames", "1"]);
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(
        text.contains("frames_ok=1"),
        "phải giải được đúng một khung từ log: {text:?}"
    );
    assert!(
        text.contains("events=1"),
        "khung phải áp được vào gateway: {text:?}"
    );
    assert_eq!(out.status.code(), Some(0), "stdout={text:?}");
    let _ = std::fs::remove_dir_all(&dir);
}
