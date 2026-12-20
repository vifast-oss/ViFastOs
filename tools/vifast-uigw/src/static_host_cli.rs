// SPDX-License-Identifier: MIT OR Apache-2.0
//! `vifast-uigw static` — host tĩnh của đường sản phẩm **guest-direct** (`KT-859`, `D2-387`,
//! `ADR-877-04`).
//!
//! Host chỉ phục vụ tài nguyên tĩnh (`/`, `/app.js`, `/proto.js`) + cấu hình endpoint
//! `/config.js` do launcher truyền vào. Host **không** mở `/ws`, **không** giữ cây/lease/
//! snapshot/state, **không** nối serial/console, **không** chạy workspace/hub/relay.
//! Trình duyệt nối thẳng `ws://127.0.0.1:<hostfwd>/ws…` tới guest (`ws_guest`) — guest là
//! authority duy nhất.
//!
//! Bất biến (loopback + **`KT-865b`**):
//! * `--bind` chỉ nhận địa chỉ loopback; bind non-loopback ⇒ từ chối trước khi phục vụ.
//! * `--ws-url` chỉ nhận `ws(|s)://127.0.0.1|localhost|[::1]:<port>/ws` — **không query**
//!   (mọi `?role=`/`?id=`/`?token=`/`?…` ⇒ từ chối ngay lúc khởi động), không host
//!   non-loopback, không userinfo/token/fragment trong URL. Token do người dùng nhập vào Web
//!   (bộ nhớ tab) và gửi qua `Sec-WebSocket-Protocol`, không nằm trong URL/cấu hình.

use std::net::{TcpListener, TcpStream};
use std::process::ExitCode;
use std::thread;
use std::time::Duration;

use vifast_uigw::{net_guard, ws};

const INDEX_HTML: &[u8] = include_bytes!("../web/index.html");
const PROTO_JS: &[u8] = include_bytes!("../web/proto.js");
const APP_JS: &[u8] = include_bytes!("../web/app.js");

/// Kiểm `--ws-url` do launcher cung cấp: chỉ loopback, đúng `/ws`, **không query/fragment**,
/// cấm userinfo/token trong URL. Trả `Err` kèm lý do để launcher fail-closed (`KT-865b`).
pub fn validate_ws_url(raw: &str) -> Result<(), String> {
    if raw.is_empty() {
        return Err(String::from("ws-url rỗng"));
    }
    if !raw.bytes().all(|b| {
        b.is_ascii_graphic() && b != b'"' && b != b'\'' && b != b'\\' && b != b'<' && b != b'>'
    }) {
        return Err(String::from(
            "ws-url chứa ký tự điều khiển/khoảng trắng/trích dẫn",
        ));
    }
    let (scheme, rest) = raw
        .split_once("://")
        .ok_or_else(|| String::from("ws-url thiếu scheme ws:// hoặc wss://"))?;
    if scheme != "ws" && scheme != "wss" {
        return Err(format!("ws-url scheme không hỗ trợ: {scheme}"));
    }
    let (authority, path_and_query) = match rest.find('/') {
        Some(i) => (&rest[..i], &rest[i..]),
        None => (rest, ""),
    };
    if authority.contains('@') {
        return Err(String::from(
            "ws-url không nhận userinfo/token trong URL (token sẽ thuộc KT-865)",
        ));
    }
    let (host, port) = split_host_port(authority)?;
    if !is_loopback_host(host) {
        return Err(format!(
            "ws-url chỉ nhận host loopback (127.0.0.1|localhost|[::1]), nhận: {host}"
        ));
    }
    let port: u16 = port
        .parse()
        .ok()
        .filter(|p| *p != 0)
        .ok_or_else(|| String::from("ws-url thiếu cổng 1..65535"))?;
    let _ = port;
    if path_and_query.contains('?') || path_and_query.contains('#') {
        return Err(String::from(
            "ws-url không nhận query/fragment (bỏ ?role=/?id=/?token=; token qua subprotocol)",
        ));
    }
    if path_and_query != "/ws" {
        return Err(format!("ws-url phải trỏ tới /ws, nhận: {path_and_query}"));
    }
    Ok(())
}

fn split_host_port(authority: &str) -> Result<(&str, &str), String> {
    if let Some(rest) = authority.strip_prefix('[') {
        let (host, after) = rest
            .split_once(']')
            .ok_or_else(|| String::from("ws-url IPv6 thiếu ']'"))?;
        let port = after
            .strip_prefix(':')
            .ok_or_else(|| String::from("ws-url thiếu cổng"))?;
        return Ok((&authority[..host.len() + 2], port));
    }
    let (host, port) = authority
        .rsplit_once(':')
        .ok_or_else(|| String::from("ws-url thiếu cổng"))?;
    Ok((host, port))
}

fn is_loopback_host(host: &str) -> bool {
    matches!(host, "127.0.0.1" | "localhost" | "[::1]")
}

/// Nội dung `/config.js` do launcher cấu hình. `validate_ws_url` đã chặn ký tự trích dẫn nên
/// chèn trực tiếp an toàn; vẫn escape phòng thủ (single quote/backslash) để không phụ thuộc.
pub fn config_js(ws_url: &str) -> String {
    let safe: String = ws_url
        .chars()
        .flat_map(|c| match c {
            '\'' => "\\'".chars().collect::<Vec<_>>(),
            '\\' => "\\\\".chars().collect::<Vec<_>>(),
            other => vec![other],
        })
        .collect();
    format!(
        "// vifast-uigw static (KT-859): endpoint guest-direct do launcher cấp; host chỉ tĩnh.\n\
         window.VIFAST_ENDPOINT = {{ mode: 'guest-direct', wsUrl: '{safe}' }};\n"
    )
}

fn handle_conn(mut stream: TcpStream, ws_url: &str) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(3)));
    let Ok(req) = ws::read_http_request(&mut stream) else {
        return;
    };
    let clean_path = req
        .path
        .split_once('?')
        .map(|(p, _)| p)
        .unwrap_or(&req.path);
    match clean_path {
        "/" | "/index.html" => {
            let _ = ws::write_http_response(
                &mut stream,
                "200 OK",
                "text/html; charset=utf-8",
                INDEX_HTML,
            );
        }
        "/proto.js" => {
            let _ = ws::write_http_response(
                &mut stream,
                "200 OK",
                "application/javascript; charset=utf-8",
                PROTO_JS,
            );
        }
        "/app.js" => {
            let _ = ws::write_http_response(
                &mut stream,
                "200 OK",
                "application/javascript; charset=utf-8",
                APP_JS,
            );
        }
        "/config.js" => {
            let body = config_js(ws_url);
            let _ = ws::write_http_response(
                &mut stream,
                "200 OK",
                "application/javascript; charset=utf-8",
                body.as_bytes(),
            );
        }
        // Không có `/ws` (kể cả khi client gửi Upgrade): host tĩnh không giữ state/relay.
        _ => {
            let _ = ws::write_http_response(
                &mut stream,
                "404 Not Found",
                "text/plain; charset=utf-8",
                b"not found",
            );
        }
    }
}

pub fn run(bind: &str, ws_url: &str) -> ExitCode {
    if let Err(e) = validate_ws_url(ws_url) {
        eprintln!("static: --ws-url bị từ chối: {e}");
        return ExitCode::from(2);
    }
    // **`KT-867`** — loopback guard **trước khi bind**: non-loopback bị từ chối rõ ràng (exit 2),
    // không có listener nào được mở (trước đây bind trước rồi mới kiểm `local_addr`).
    let bind_addr = match net_guard::parse_loopback_bind(bind) {
        Ok(a) => a,
        Err(e) => {
            eprintln!("static: từ chối bind {bind} trước khi bind: {e}");
            return ExitCode::from(2);
        }
    };
    let listener = match TcpListener::bind(bind_addr) {
        Ok(l) => l,
        Err(e) => {
            eprintln!("static: bind {bind_addr}: {e}");
            return ExitCode::from(1);
        }
    };
    let addr = match listener.local_addr() {
        Ok(a) => a,
        Err(e) => {
            eprintln!("static: local_addr: {e}");
            return ExitCode::from(1);
        }
    };
    // Phòng thủ nhiều lớp: địa chỉ bind đã được kiểm loopback từ trước; giữ kiểm lại `local_addr`.
    if !addr.ip().is_loopback() {
        eprintln!("static: từ chối bind non-loopback {addr} (chỉ 127.0.0.1/::1)");
        return ExitCode::from(2);
    }
    println!("static: http://{addr}");
    let ws_url = String::from(ws_url);
    for stream in listener.incoming() {
        match stream {
            Ok(s) => {
                let ws_url = ws_url.clone();
                thread::spawn(move || handle_conn(s, &ws_url));
            }
            Err(_) => break,
        }
    }
    ExitCode::SUCCESS
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ws_url_loopback_ws_khong_query_hop_le() {
        assert!(validate_ws_url("ws://127.0.0.1:18080/ws").is_ok());
        assert!(validate_ws_url("wss://localhost:18080/ws").is_ok());
        assert!(validate_ws_url("ws://[::1]:18080/ws").is_ok());
    }

    #[test]
    fn ws_url_tu_choi_moi_query_ke_ca_role_token() {
        for bad in [
            "ws://127.0.0.1:18080/ws?role=local&id=1",
            "ws://127.0.0.1:18080/ws?role=local",
            "ws://127.0.0.1:18080/ws?role=remote&id=1&role=local",
            "ws://127.0.0.1:18080/ws?role=admin&id=1",
            "ws://127.0.0.1:18080/ws?id=1",
            "ws://127.0.0.1:18080/ws?role=agent&id=0",
            "ws://127.0.0.1:18080/ws?role=agent&id=abc",
            "ws://127.0.0.1:18080/ws?role=agent&id=1&token=x",
            "ws://127.0.0.1:18080/ws?token=vf1_deadbeef",
            "ws://127.0.0.1:18080/ws?x=1",
            "ws://127.0.0.1:18080/ws?",
            "ws://127.0.0.1:18080/ws#vf1_x",
            "ws://127.0.0.1:18080/other?role=agent&id=1",
            "ws://127.0.0.1:18080/other",
            "ws://127.0.0.1:18080/ws/",
        ] {
            assert!(validate_ws_url(bad).is_err(), "phải từ chối: {bad}");
        }
    }

    #[test]
    fn ws_url_tu_choi_non_loopback_va_userinfo() {
        for bad in [
            "ws://0.0.0.0:18080/ws",
            "ws://192.168.1.10:18080/ws",
            "ws://example.com:18080/ws",
            "ws://user:pass@127.0.0.1:18080/ws",
            "ws://127.0.0.1:18080/ws?token=x",
            "http://127.0.0.1:18080/ws",
            "ws://127.0.0.1/ws",
            "ws://127.0.0.1:18080/ws\";alert(1)//",
        ] {
            assert!(validate_ws_url(bad).is_err(), "phải từ chối: {bad}");
        }
    }

    #[test]
    fn config_js_chua_ws_url_va_mode_guest_direct() {
        let js = config_js("ws://127.0.0.1:18080/ws");
        assert!(js.contains("window.VIFAST_ENDPOINT"));
        assert!(js.contains("mode: 'guest-direct'"));
        assert!(js.contains("ws://127.0.0.1:18080/ws"));
        assert!(!js.contains("role="));
    }
}
