// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-867`** — test đỏ-trước cho **loopback guard** host-side (không đụng guest WS auth):
//! mọi chế độ bind của `vifast-uigw` (`static` sản phẩm + dev `serve`/`hub`/`--desktop-relay`)
//! phải **từ chối non-loopback trước khi gọi `TcpListener::bind`**, và chỉ nhận loopback
//! (`127.0.0.1`, `[::1]`, `localhost`).
//!
//! Cách test phân biệt "từ chối trước khi bind" với "bind rồi mới kiểm":
//! * giữ một listener loopback trên cổng `P` (để `bind 0.0.0.0:P`/`[::]:P` của mã cũ fail
//!   `EADDRINUSE`),
//! * `192.0.2.1:P` (TEST-NET-1) không gán được ⇒ mã cũ fail `EADDRNOTAVAIL`,
//! * mã mới phải trả lỗi **từ chối non-loopback** với exit code xác định, **không** lỗi OS
//!   bind, và không treo.
//!
//! Đỏ-trước trên base `eac98dcc`: `static` bind trước rồi mới kiểm (exit 1 `Address already in
//! use` / `Can't assign requested address`), `serve`/`hub`/relay không có guard (cũng lỗi OS
//! hoặc bind+phục vụ). Xanh sau KT-867.

use std::io::Read;
use std::net::TcpListener;
use std::process::{Child, Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

const WS_URL: &str = "ws://127.0.0.1:18080/ws";

struct Run {
    code: Option<i32>,
    stdout: String,
    stderr: String,
    timed_out: bool,
}

fn bin() -> &'static str {
    env!("CARGO_BIN_EXE_vifast-uigw")
}

/// Chạy binary, chặn trần `timeout`; quá hạn thì kill đúng PID con này (không pkill).
fn run_bounded(args: &[&str], timeout: Duration) -> Run {
    let mut child = Command::new(bin())
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("chạy vifast-uigw");
    let deadline = Instant::now() + timeout;
    let mut timed_out = false;
    let status;
    loop {
        match child.try_wait().expect("try_wait") {
            Some(st) => {
                status = Some(st);
                break;
            }
            None if Instant::now() >= deadline => {
                timed_out = true;
                let _ = child.kill();
                status = child.wait().ok();
                break;
            }
            None => thread::sleep(Duration::from_millis(20)),
        }
    }
    let mut out = String::new();
    if let Some(mut s) = child.stdout.take() {
        let mut buf = Vec::new();
        let _ = s.read_to_end(&mut buf);
        out = String::from_utf8_lossy(&buf).into_owned();
    }
    let mut err = String::new();
    if let Some(mut s) = child.stderr.take() {
        let mut buf = Vec::new();
        let _ = s.read_to_end(&mut buf);
        err = String::from_utf8_lossy(&buf).into_owned();
    }
    Run {
        code: status.and_then(|s| s.code()),
        stdout: out,
        stderr: err,
        timed_out,
    }
}

struct ChildGuard(Child);

impl Drop for ChildGuard {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// Khẳng định lỗi là do guard (từ chối non-loopback, trước khi bind), không phải lỗi OS bind.
fn assert_guard_refusal(label: &str, run: &Run, max_code: i32) {
    assert!(
        !run.timed_out,
        "{label}: tiến trình không được treo/khởi động (stdout={} stderr={})",
        run.stdout, run.stderr
    );
    assert!(
        run.code.is_some_and(|c| c != 0 && c <= max_code),
        "{label}: phải exit khác 0 (≤{max_code}), nhận {:?} stderr={}",
        run.code,
        run.stderr
    );
    let err = &run.stderr;
    assert!(
        err.contains("non-loopback"),
        "{label}: stderr phải nói non-loopback: {err}"
    );
    assert!(
        err.contains("từ chối"),
        "{label}: stderr phải nói từ chối: {err}"
    );
    for os_err in [
        "Address already in use",
        "Can't assign requested address",
        "Cannot assign requested address",
        "os error",
    ] {
        assert!(
            !err.contains(os_err),
            "{label}: phải bị từ chối TRƯỚC khi bind (không gặp `{os_err}`): {err}"
        );
    }
}

#[test]
fn static_tu_choi_non_loopback_truoc_khi_bind() {
    // Giữ cổng loopback P: nếu mã cũ bind 0.0.0.0:P/[::]:P trước ⇒ EADDRINUSE (exit 1, OS error).
    let held = TcpListener::bind("127.0.0.1:0").expect("giữ cổng loopback");
    let port = held.local_addr().expect("local_addr").port();
    for addr in [
        format!("0.0.0.0:{port}"),
        format!("[::]:{port}"),
        format!("192.0.2.1:{port}"),
    ] {
        let run = run_bounded(
            &["static", "--bind", &addr, "--ws-url", WS_URL],
            Duration::from_secs(5),
        );
        assert_guard_refusal(&format!("static --bind {addr}"), &run, 2);
        assert_eq!(
            run.code,
            Some(2),
            "static --bind {addr}: guard phải trả exit 2: stderr={}",
            run.stderr
        );
        assert!(
            run.stderr.contains("trước khi bind"),
            "static --bind {addr}: thông điệp phải nói rõ từ chối trước khi bind: {}",
            run.stderr
        );
    }
    drop(held);
}

#[test]
fn static_tu_choi_bind_khong_hop_le_va_khong_phai_loopback() {
    for bad in [
        "",
        "127.0.0.1",
        ":8787",
        "example.com:8787",
        "127.0.0.1:0:1",
        "ws://127.0.0.1:8787",
        "127.0.0.1:notaport",
    ] {
        let run = run_bounded(
            &["static", "--bind", bad, "--ws-url", WS_URL],
            Duration::from_secs(5),
        );
        assert!(!run.timed_out, "static --bind `{bad}` treo");
        assert_eq!(
            run.code,
            Some(2),
            "static --bind `{bad}` phải exit 2: stderr={}",
            run.stderr
        );
        assert!(
            run.stderr.contains("từ chối") && run.stderr.contains("bind"),
            "static --bind `{bad}`: stderr phải nêu từ chối bind: {}",
            run.stderr
        );
    }
}

#[test]
fn static_chap_nhan_loopback_v4_localhost_v6() {
    // IPv4 127.0.0.1 + localhost (chuẩn hoá về 127.0.0.1) + IPv6 [::1].
    let cases = [
        ("127.0.0.1", "http://127.0.0.1:"),
        ("localhost", "http://127.0.0.1:"),
        ("[::1]", "http://[::1]:"),
    ];
    for (host, expect_prefix) in cases {
        let probe = if host == "[::1]" {
            TcpListener::bind("[::1]:0").expect("lấy cổng [::1]")
        } else {
            TcpListener::bind("127.0.0.1:0").expect("lấy cổng 127.0.0.1")
        };
        let port = probe.local_addr().expect("local_addr").port();
        drop(probe);
        let bind = format!("{host}:{port}");
        let mut child = Command::new(bin())
            .args(["static", "--bind", &bind, "--ws-url", WS_URL])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("chạy static loopback");
        let mut stdout = child.stdout.take().expect("stdout");
        let _guard = ChildGuard(child);
        let mut text = String::new();
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            let mut buf = [0u8; 256];
            match stdout.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => {
                    text.push_str(&String::from_utf8_lossy(&buf[..n]));
                    if text.contains("static: http://") {
                        break;
                    }
                }
                Err(_) => break,
            }
            if Instant::now() >= deadline {
                break;
            }
        }
        let want = format!("{expect_prefix}{port}");
        assert!(
            text.contains(&want),
            "static --bind {bind}: readiness phải chứa `{want}`, nhận `{text}`"
        );
    }
}

#[test]
fn serve_tu_choi_non_loopback_truoc_khi_bind() {
    let held = TcpListener::bind("127.0.0.1:0").expect("giữ cổng loopback");
    let port = held.local_addr().expect("local_addr").port();
    for addr in [
        format!("0.0.0.0:{port}"),
        format!("[::]:{port}"),
        format!("192.0.2.1:{port}"),
    ] {
        let run = run_bounded(&["serve", "--bind", &addr], Duration::from_secs(5));
        assert_guard_refusal(&format!("serve --bind {addr}"), &run, 2);
    }
    drop(held);
}

#[test]
fn hub_tu_choi_non_loopback_truoc_khi_bind() {
    let held = TcpListener::bind("127.0.0.1:0").expect("giữ cổng loopback");
    let port = held.local_addr().expect("local_addr").port();
    for addr in [
        format!("0.0.0.0:{port}"),
        format!("[::]:{port}"),
        format!("192.0.2.1:{port}"),
    ] {
        let run = run_bounded(
            &["hub", "--bind", &addr, "--demo-workspace"],
            Duration::from_secs(5),
        );
        assert_guard_refusal(&format!("hub --bind {addr}"), &run, 2);
    }
    drop(held);
}

#[test]
fn relay_tu_choi_non_loopback_truoc_khi_bind() {
    let held = TcpListener::bind("127.0.0.1:0").expect("giữ cổng loopback");
    let port = held.local_addr().expect("local_addr").port();
    for addr in [
        format!("0.0.0.0:{port}"),
        format!("[::]:{port}"),
        format!("192.0.2.1:{port}"),
    ] {
        let run = run_bounded(
            &[
                "hub",
                "--bind",
                &addr,
                "--desktop-relay",
                "--serial",
                "tcp:127.0.0.1:1",
            ],
            Duration::from_secs(5),
        );
        assert_guard_refusal(&format!("relay --bind {addr}"), &run, 2);
    }
    drop(held);
}
