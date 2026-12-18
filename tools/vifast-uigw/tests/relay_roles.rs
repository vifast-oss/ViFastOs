// SPDX-License-Identifier: MIT OR Apache-2.0
//! **KT-846a** — host test cho transport relay `hub --desktop-relay`:
//! chỉ `?role=remote|agent&id=N` được nâng cấp; `role=local`, role lạ, thiếu role/id hoặc id
//! hỏng bị **HTTP 403 trước upgrade**. Guest hiện chỉ có **một** `remote_client` `Agent(1)`
//! (relay replay `Hello` đó cho mọi WS client), nên actor thực trong guest chưa tách — phần đó
//! để `KT-846b` (WS/multiplex trực tiếp trong guest); tệp này khoá phần transport của relay.
//!
//! Đỏ-trước: trên mã trước KT-846a relay bỏ qua query (`path_only`) nên `?role=local` vẫn
//! được `101 Switching Protocols` ⇒ các ca 403 dưới đây đỏ.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

const KEY: &str = "dGhlIHNhbXBsZSBub25jZQ==";
const ACCEPT: &str = "s3pPLMBiTxaQ9kYGzzhZRbK+xOo=";

struct ChildGuard(Child);

impl Drop for ChildGuard {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn free_port() -> u16 {
    TcpListener::bind("127.0.0.1:0")
        .expect("bind cổng tạm")
        .local_addr()
        .expect("địa chỉ tạm")
        .port()
}

/// Gửi handshake WS tối giản và đọc phần đầu HTTP trả lời (tới `\r\n\r\n`).
fn raw_handshake(addr: &str, path: &str) -> String {
    let mut s = TcpStream::connect(addr).expect("kết nối relay");
    s.set_read_timeout(Some(Duration::from_secs(3)))
        .expect("timeout đọc");
    let req = format!(
        "GET {path} HTTP/1.1\r\nHost: {addr}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: {KEY}\r\nSec-WebSocket-Version: 13\r\n\r\n"
    );
    s.write_all(req.as_bytes()).expect("ghi handshake");
    s.flush().expect("flush");
    let mut buf = Vec::new();
    let mut chunk = [0u8; 256];
    loop {
        match s.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => {
                buf.extend_from_slice(&chunk[..n]);
                if buf.windows(4).any(|w| w == b"\r\n\r\n") {
                    break;
                }
            }
            Err(_) => break,
        }
    }
    String::from_utf8_lossy(&buf).into_owned()
}

#[test]
fn relay_chi_nhan_remote_agent_va_tu_choi_local_role_la_truoc_upgrade() {
    // Serial giả: relay cần `tcp:HOST:PORT` mở được trước khi listen HTTP.
    let serial_listener = TcpListener::bind("127.0.0.1:0").expect("bind serial giả");
    let serial_port = serial_listener
        .local_addr()
        .expect("địa chỉ serial giả")
        .port();
    let stop = Arc::new(AtomicBool::new(false));
    let stop_serial = Arc::clone(&stop);
    let serial_thread = thread::spawn(move || {
        if let Ok((mut s, _)) = serial_listener.accept() {
            let _ = s.set_read_timeout(Some(Duration::from_millis(50)));
            let mut buf = [0u8; 256];
            while !stop_serial.load(Ordering::Relaxed) {
                match s.read(&mut buf) {
                    Ok(0) => break,
                    Ok(_) => {}
                    Err(e)
                        if e.kind() == std::io::ErrorKind::WouldBlock
                            || e.kind() == std::io::ErrorKind::TimedOut => {}
                    Err(_) => break,
                }
            }
        }
    });
    let http_port = free_port();
    let addr = format!("127.0.0.1:{http_port}");
    let child = Command::new(env!("CARGO_BIN_EXE_vifast-uigw"))
        .args([
            "hub",
            "--desktop-relay",
            "--serial",
            &format!("tcp:127.0.0.1:{serial_port}"),
            "--bind",
            &addr,
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("chạy vifast-uigw hub --desktop-relay");
    let guard = ChildGuard(child);

    // Chờ relay listen (tối đa 5 s).
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        if TcpStream::connect(&addr).is_ok() {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "relay không listen {addr} (serial giả cổng {serial_port})"
        );
        thread::sleep(Duration::from_millis(25));
    }

    // Đường mạng cấm/không hợp lệ: 403 TRƯỚC upgrade, không có Sec-WebSocket-Accept.
    for path in [
        "/ws?role=local",
        "/ws?role=local&id=1",
        "/ws?role=admin&id=3",
        "/ws",
        "/ws?role=remote",
        "/ws?role=agent&id=abc",
        "/ws?role=remote&id=1&role=local",
    ] {
        let resp = raw_handshake(&addr, path);
        assert!(
            resp.starts_with("HTTP/1.1 403 Forbidden"),
            "{path}: phải 403, nhận: {:?}",
            resp.lines().next().unwrap_or("")
        );
        assert!(
            !resp.contains("Sec-WebSocket-Accept"),
            "{path}: không được nâng cấp WebSocket"
        );
    }

    // Chỉ `remote|agent&id=N` được 101 + Sec-WebSocket-Accept đúng RFC 6455 §1.3.
    for path in [
        "/ws?role=remote&id=1",
        "/ws?role=agent&id=2",
        "/ws?role=remote&id=1&role=agent&id=7",
    ] {
        let resp = raw_handshake(&addr, path);
        assert!(
            resp.starts_with("HTTP/1.1 101 Switching Protocols"),
            "{path}: phải 101, nhận: {:?}",
            resp.lines().next().unwrap_or("")
        );
        assert!(
            resp.contains(&format!("Sec-WebSocket-Accept: {ACCEPT}")),
            "{path}: thiếu accept RFC đúng: {resp:?}"
        );
    }

    stop.store(true, Ordering::Relaxed);
    drop(guard);
    serial_thread.join().expect("serial thread join");
}
