// SPDX-License-Identifier: MIT OR Apache-2.0
//! **KT-859/KT-865b** — host tĩnh guest-direct (`vifast-uigw static`): chỉ phục vụ `/`,
//! `/app.js`, `/proto.js`, `/config.js`; **không** `/ws` (kể cả khi có Upgrade), không
//! `/audit`/`/health`, không state/relay; chỉ bind loopback và từ chối `--ws-url` có query/
//! role/token (mọi query), non-loopback hay userinfo.
//!
//! Đỏ-trước: trên mã trước KT-859 host là `hub --desktop-relay` — có `/ws` 101 và cache
//! Hello/Snapshot/lease; test `GET /ws` (Upgrade) đòi 404 sẽ đỏ.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::process::{Child, Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

const KEY: &str = "dGhlIHNhbXBsZSBub25jZQ==";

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

fn bin() -> &'static str {
    env!("CARGO_BIN_EXE_vifast-uigw")
}

fn start_static(addr: &str, ws_url: &str) -> ChildGuard {
    let child = Command::new(bin())
        .args(["static", "--bind", addr, "--ws-url", ws_url])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("chạy vifast-uigw static");
    let guard = ChildGuard(child);
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        if TcpStream::connect(addr).is_ok() {
            return guard;
        }
        assert!(
            Instant::now() < deadline,
            "static host không listen {addr} (ws-url {ws_url})"
        );
        thread::sleep(Duration::from_millis(25));
    }
}

struct HttpResponse {
    status: String,
    head: String,
    body: String,
}

fn http_get(addr: &str, path: &str, upgrade: bool) -> HttpResponse {
    let mut s = TcpStream::connect(addr).expect("kết nối static host");
    s.set_read_timeout(Some(Duration::from_secs(3)))
        .expect("timeout đọc");
    let req = if upgrade {
        format!(
            "GET {path} HTTP/1.1\r\nHost: {addr}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: {KEY}\r\nSec-WebSocket-Version: 13\r\n\r\n"
        )
    } else {
        format!("GET {path} HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\n\r\n")
    };
    s.write_all(req.as_bytes()).expect("ghi request");
    s.flush().expect("flush");
    let mut raw = Vec::new();
    s.read_to_end(&mut raw).expect("đọc response");
    let text = String::from_utf8_lossy(&raw).into_owned();
    let (head, body) = text.split_once("\r\n\r\n").unwrap_or((&text, ""));
    let status = head.lines().next().unwrap_or("").to_string();
    HttpResponse {
        status,
        head: head.to_string(),
        body: body.to_string(),
    }
}

#[test]
fn static_chi_phuc_vu_file_tinh_va_config_guest_direct() {
    let port = free_port();
    let addr = format!("127.0.0.1:{port}");
    let ws_url = "ws://127.0.0.1:18080/ws";
    let _guard = start_static(&addr, ws_url);

    let index = http_get(&addr, "/", false);
    assert!(
        index.status.contains("200 OK"),
        "GET / status={}",
        index.status
    );
    assert!(
        index.body.contains("id=\"token-row\"") && index.body.contains("id=\"token\""),
        "index thiếu #token/#token-row"
    );
    assert!(
        !index.body.contains("id=\"role\""),
        "index không còn selector role"
    );
    assert!(
        index.body.contains("<script src=\"/config.js\"></script>"),
        "index phải nạp /config.js"
    );

    let app = http_get(&addr, "/app.js", false);
    assert!(app.status.contains("200 OK"));
    assert!(
        app.body.contains("window.VIFAST_ENDPOINT") && app.body.contains("guest-direct"),
        "app.js phải đọc endpoint guest-direct"
    );
    let proto = http_get(&addr, "/proto.js", false);
    assert!(proto.status.contains("200 OK"));
    assert!(proto.body.contains("VifastProto"));

    let config = http_get(&addr, "/config.js", false);
    assert!(
        config.status.contains("200 OK"),
        "GET /config.js status={}",
        config.status
    );
    assert!(
        config.body.contains("window.VIFAST_ENDPOINT") && config.body.contains(ws_url),
        "config.js phải chứa ws-url guest: {}",
        config.body
    );
    assert!(config.body.contains("mode: 'guest-direct'"));

    // Không có `/ws` (kể cả Upgrade): không 101/Accept, host tĩnh không giữ state/relay.
    let ws = http_get(&addr, "/ws", true);
    assert!(
        !ws.status.contains("101") && !ws.head.contains("Sec-WebSocket-Accept"),
        "host tĩnh KHÔNG được nâng cấp /ws: status={} head={}",
        ws.status,
        ws.head
    );
    assert!(ws.status.contains("404"), "GET /ws phải 404: {}", ws.status);
    for q in [
        "/ws?role=local&id=1",
        "/ws?role=agent&id=2",
        "/ws?token=vf1_x",
    ] {
        let wsq = http_get(&addr, q, true);
        assert!(
            wsq.status.contains("404"),
            "GET {q} phải 404 (host tĩnh không có /ws): {}",
            wsq.status
        );
    }

    // Không lộ route của hosted/relay dev.
    for p in ["/audit", "/health", "/config", "/index.js"] {
        let r = http_get(&addr, p, false);
        assert!(r.status.contains("404"), "GET {p} phải 404: {}", r.status);
    }
}

#[test]
fn static_tu_choi_ws_url_query_role_token_va_non_loopback() {
    for bad in [
        "ws://127.0.0.1:18080/ws?role=local&id=1",
        "ws://127.0.0.1:18080/ws?role=agent&id=2",
        "ws://127.0.0.1:18080/ws?token=vf1_x",
        "ws://127.0.0.1:18080/ws?",
        "ws://user:pass@127.0.0.1:18080/ws",
    ] {
        let out = Command::new(bin())
            .args(["static", "--bind", "127.0.0.1:0", "--ws-url", bad])
            .output()
            .expect("chạy static với ws-url xấu");
        assert!(!out.status.success(), "ws-url phải bị từ chối: {bad}");
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(stderr.contains("ws-url"), "stderr phải nêu lý do: {stderr}");
    }

    let out = Command::new(bin())
        .args([
            "static",
            "--bind",
            "127.0.0.1:0",
            "--ws-url",
            "ws://0.0.0.0:18080/ws",
        ])
        .output()
        .expect("chạy static với host non-loopback");
    assert!(!out.status.success(), "ws-url non-loopback phải bị từ chối");

    // Bind non-loopback bị từ chối trước khi phục vụ.
    let port = free_port();
    let out = Command::new(bin())
        .args([
            "static",
            "--bind",
            &format!("0.0.0.0:{port}"),
            "--ws-url",
            "ws://127.0.0.1:18080/ws",
        ])
        .output()
        .expect("chạy static bind 0.0.0.0");
    assert!(!out.status.success(), "bind 0.0.0.0 phải bị từ chối");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("non-loopback"),
        "stderr phải nói non-loopback: {stderr}"
    );
}

#[test]
fn static_loopback_guard_khong_mo_cong_khac() {
    // Bind 127.0.0.1 cố định ⇒ listener chỉ loopback; kiểm local_addr do tiến trình in ra.
    let port = free_port();
    let addr = format!("127.0.0.1:{port}");
    let mut child = Command::new(bin())
        .args([
            "static",
            "--bind",
            &addr,
            "--ws-url",
            "ws://127.0.0.1:18080/ws",
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .expect("chạy static");
    let mut stdout = child.stdout.take().expect("stdout");
    let _guard = ChildGuard(child);
    // Chờ dòng readiness `static: http://127.0.0.1:<port>`.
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
    assert!(
        text.contains(&format!("static: http://{addr}")),
        "readiness phải in đúng loopback: {text}"
    );
}
