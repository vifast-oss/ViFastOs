// SPDX-License-Identifier: MIT OR Apache-2.0
//! Test hồi quy `hub --serial` **không có** `--ps-cmd`/`--ls-every-ms`: console đã in `shell>`
//! từ trước khi hub nối vào (nên hub không bao giờ thấy prompt mới). Lệnh browser vẫn phải được
//! ghi xuống console sau cửa sổ chờ prompt có trần — không kẹt mãi trong `queued_cmds` dù
//! gateway đã `Ack`.

use std::io::{BufRead, BufReader, Read};
use std::net::TcpListener;
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use vifast_uigw::client::GatewayClient;

#[test]
fn hub_serial_flushes_browser_command_khi_khong_co_prompt_moi() {
    // Console giả: nhận kết nối hub, **không gửi byte nào** (hub nối muộn sau lời nhắc `shell>`).
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind console giả");
    let serial_addr = listener.local_addr().expect("addr console");
    let (got_tx, got_rx) = std::sync::mpsc::channel::<Vec<u8>>();
    let guest = thread::spawn(move || {
        let (mut sock, _) = listener.accept().expect("accept hub");
        sock.set_read_timeout(Some(Duration::from_millis(100)))
            .expect("timeout console");
        let mut buf = [0u8; 256];
        let mut got = Vec::new();
        let deadline = Instant::now() + Duration::from_secs(4);
        while Instant::now() < deadline {
            match sock.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => {
                    got.extend_from_slice(&buf[..n]);
                    if got_tx.send(got.clone()).is_err() {
                        break;
                    }
                    if String::from_utf8_lossy(&got).contains("echo prompt-gate") {
                        break;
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

    let mut child = Command::new(env!("CARGO_BIN_EXE_vifast-uigw"))
        .args(["hub", "--bind", "127.0.0.1:0", "--serial"])
        .arg(format!("tcp:{serial_addr}"))
        .args(["--timeout-ms", "200"])
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .expect("spawn hub");
    let stdout = child.stdout.take().expect("stdout hub");
    let banner = thread::spawn(move || {
        let mut line = String::new();
        let mut br = BufReader::new(stdout);
        let _ = br.read_line(&mut line);
        line
    })
    .join()
    .expect("đọc banner");
    let addr = banner
        .split("http://")
        .nth(1)
        .map(|t| t.trim())
        .filter(|t| !t.is_empty())
        .unwrap_or_else(|| panic!("banner hub không có địa chỉ: {banner:?}"))
        .to_string();

    let mut cli = GatewayClient::connect(&addr, "local", 0).expect("client WS");
    cli.attach(None).expect("attach");
    cli.request_write().expect("xin lease");
    cli.run_terminal_cmd("echo prompt-gate")
        .expect("gửi lệnh qua WS");

    let got = got_rx
        .recv_timeout(Duration::from_millis(3000))
        .unwrap_or_default();
    child.kill().expect("SIGKILL hub");
    child.wait().expect("wait hub");
    guest.join().expect("console task");

    let text = String::from_utf8_lossy(&got);
    assert!(
        text.contains("echo prompt-gate"),
        "lệnh browser phải xuống console sau cửa sổ chờ prompt (nhận: {text:?})"
    );
}
