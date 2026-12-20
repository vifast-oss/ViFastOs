// SPDX-License-Identifier: MIT OR Apache-2.0
//! `KT-867` — **loopback guard** host-side cho mọi đường bind của `vifast-uigw` (host tĩnh
//! sản phẩm `static` + các chế độ dev còn lại `serve`/`hub`/`--desktop-relay`).
//!
//! Vì sao có tệp này: `tools/vifast-uigw/src/server.rs` và `desktop_relay_cli.rs` từng gọi
//! `TcpListener::bind(bind)` với bất kỳ chuỗi nào; `static_host_cli.rs` bind trước rồi mới kiểm
//! `local_addr().ip().is_loopback()`. Một endpoint HTTP/WS trần chỉ được phục vụ trên loopback;
//! non-loopback phải bị **từ chối trước khi gọi bind** (exit khác 0, không có listener nào).
//!
//! Trong v0.1 không có TLS trong guest/ELF: TLS chỉ là **edge dev preview** trên host
//! (`tools/uigw-edge.py`, ngoài ảnh sản phẩm). Edge bind non-loopback chỉ khi có cert/key; mọi
//! đường HTTP/WS trần ở đây đều loopback-only.
//!
//! Hàm thuần, 0 dependency, `#![forbid(unsafe_code)]`; test hợp đồng ở
//! `tests/kt867_bind_guard.rs` (binary thật) + `#[cfg(test)]` dưới đây.

use std::net::{IpAddr, Ipv4Addr, SocketAddr};

/// Phân tích `host:port` và chỉ nhận địa chỉ **loopback**:
/// * `127.0.0.0/8` (vd. `127.0.0.1`) và `::1` (dạng `[::1]:port`),
/// * `localhost:port` ⇒ chuẩn hoá `127.0.0.1:port` (không phụ thuộc DNS `/etc/hosts`).
///
/// Từ chối kèm lý do (không bao giờ trả `Ok` cho non-loopback): `0.0.0.0`, `::`, `192.0.2.1`,
/// hostname khác `localhost`, thiếu/sai cổng, IPv6 không bọc `[]`, khoảng trắng, rỗng.
pub fn parse_loopback_bind(raw: &str) -> Result<SocketAddr, String> {
    if raw.is_empty() {
        return Err(String::from("bind rỗng"));
    }
    if raw
        .bytes()
        .any(|b| b.is_ascii_whitespace() || b.is_ascii_control())
    {
        return Err(String::from("bind chứa khoảng trắng/ký tự điều khiển"));
    }
    let bracketed = raw.starts_with('[');
    let (host, port_str) = split_host_port(raw)?;
    if port_str.is_empty() || !port_str.bytes().all(|b| b.is_ascii_digit()) {
        return Err(format!("cổng không hợp lệ: `{port_str}`"));
    }
    let port: u16 = port_str
        .parse()
        .map_err(|_| format!("cổng ngoài 0..=65535: `{port_str}`"))?;
    if bracketed && !host.contains(':') {
        return Err(format!("`[{host}]` không phải IPv6"));
    }
    if host.eq_ignore_ascii_case("localhost") && !bracketed {
        return Ok(SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), port));
    }
    let ip: IpAddr = host
        .parse()
        .map_err(|_| format!("host `{host}` không phải địa chỉ IP loopback hay localhost"))?;
    if !ip.is_loopback() {
        return Err(format!(
            "non-loopback `{ip}` (chỉ nhận loopback 127.0.0.1/::1/localhost)"
        ));
    }
    Ok(SocketAddr::new(ip, port))
}

fn split_host_port(raw: &str) -> Result<(&str, &str), String> {
    if let Some(rest) = raw.strip_prefix('[') {
        let (host, after) = rest
            .split_once(']')
            .ok_or_else(|| String::from("IPv6 thiếu `]`"))?;
        if host.is_empty() {
            return Err(String::from("host rỗng trong `[]`"));
        }
        let port = after
            .strip_prefix(':')
            .ok_or_else(|| String::from("thiếu `:cổng` sau `]`"))?;
        return Ok((host, port));
    }
    if raw.contains('[') || raw.contains(']') {
        return Err(String::from("ngoặc `[]` không hợp lệ"));
    }
    let (host, port) = raw
        .rsplit_once(':')
        .ok_or_else(|| String::from("thiếu `:cổng` (dạng host:port)"))?;
    if host.is_empty() {
        return Err(String::from("host rỗng"));
    }
    if host.contains(':') {
        return Err(String::from("IPv6 phải bọc trong `[::1]:port`"));
    }
    if host.contains('/') || host.contains('@') || host.contains('\\') {
        return Err(format!("host `{host}` chứa ký tự không hợp lệ"));
    }
    Ok((host, port))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nhan_loopback_v4_v6_localhost() {
        assert_eq!(
            parse_loopback_bind("127.0.0.1:8787").unwrap().to_string(),
            "127.0.0.1:8787"
        );
        assert_eq!(
            parse_loopback_bind("127.0.0.2:0").unwrap().to_string(),
            "127.0.0.2:0"
        );
        assert_eq!(
            parse_loopback_bind("[::1]:9443").unwrap().to_string(),
            "[::1]:9443"
        );
        assert_eq!(
            parse_loopback_bind("localhost:8787").unwrap().to_string(),
            "127.0.0.1:8787"
        );
        assert_eq!(
            parse_loopback_bind("LOCALHOST:1").unwrap().to_string(),
            "127.0.0.1:1"
        );
    }

    #[test]
    fn tu_choi_non_loopback_kem_ly_do() {
        for bad in [
            "0.0.0.0:8787",
            "[::]:8787",
            "192.0.2.1:8787",
            "10.0.0.1:8787",
            "example.com:8787",
            "0:8787",
        ] {
            let err = parse_loopback_bind(bad).expect_err(bad);
            assert!(
                err.contains("non-loopback") || err.contains("không phải địa chỉ IP"),
                "{bad}: lý do sai: {err}"
            );
        }
    }

    #[test]
    fn tu_choi_cu_phap_hong() {
        for bad in [
            "",
            "127.0.0.1",
            "127.0.0.1:",
            ":8787",
            "127.0.0.1:abc",
            "127.0.0.1:65536",
            "127.0.0.1:0:1",
            "::1:8787",
            "[::1]",
            "[::1:8787",
            "127.0.0.1:8787 ",
            " 127.0.0.1:8787",
            "ws://127.0.0.1:8787",
            "127.0.0.1:8787/ws",
            "user@127.0.0.1:8787",
            "[localhost]:8787",
            "[]:8787",
        ] {
            assert!(
                parse_loopback_bind(bad).is_err(),
                "phải từ chối bind `{bad}`"
            );
        }
    }
}
