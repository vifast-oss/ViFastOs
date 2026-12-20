// SPDX-License-Identifier: MIT OR Apache-2.0
//! Kiểm thử E2E thật qua TCP/WebSocket (2 client đồng bộ, Agent + xác nhận Local, HTTP tài nguyên,
//! và khớp 19 vector vàng `golden/v1.txt` bằng `node` chạy `web/proto.js`).

use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::PathBuf;
use std::process::Command;

use vifast_ui_proto::{Action, Actor, Event, RejectReason, Role, SessionOp, Value};
use vifast_uigw::client::GatewayClient;
use vifast_uigw::server::HostedServer;

#[test]
fn http_serves_web_assets() {
    let srv = HostedServer::start("127.0.0.1:0", 100).expect("khởi động server");
    for (path, needle) in [
        ("/", "ViFastOs Headless UI Gateway"),
        ("/proto.js", "PROTOCOL_VERSION"),
        ("/app.js", "VifastProto"),
    ] {
        let mut s = TcpStream::connect(srv.addr()).expect("kết nối HTTP");
        let req = format!("GET {path} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n");
        s.write_all(req.as_bytes()).unwrap();
        let mut body = String::new();
        s.read_to_string(&mut body).unwrap();
        assert!(body.starts_with("HTTP/1.1 200 OK"), "{path}: {body}");
        assert!(body.contains(needle), "{path} thiếu `{needle}`");
    }
}

/// **`KT-775`** — trang web phải **responsive** (G5 "Native + Mobile"): có `viewport` cho thiết bị
/// di động và **ít nhất một** `@media` đổi bố cục. Trước đây tính năng này có trong HTML nhưng
/// **không** có máy kiểm, nên một lần dọn CSS là mất âm thầm.
#[test]
fn web_index_co_viewport_va_media_responsive() {
    let srv = HostedServer::start("127.0.0.1:0", 100).expect("khởi động server");
    let mut s = TcpStream::connect(srv.addr()).expect("kết nối HTTP");
    s.write_all(b"GET / HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n")
        .unwrap();
    let mut body = String::new();
    s.read_to_string(&mut body).unwrap();
    assert!(body.starts_with("HTTP/1.1 200 OK"), "{body}");
    assert!(
        body.contains("name=\"viewport\""),
        "trang thiếu thẻ viewport (mobile sẽ co theo 980px mặc định)"
    );
    assert!(
        body.contains("@media"),
        "trang thiếu @media — không có bố cục riêng cho màn hẹp"
    );
    // Bố cục hẹp phải thật sự **đổi** grid, không chỉ khai báo suông.
    let media_idx = body.find("@media").expect("@media");
    let after = &body[media_idx..];
    let end = after.find('}').map(|i| i + 1).unwrap_or(after.len());
    assert!(
        after[..end].contains("grid-template-columns"),
        "khối @media đầu tiên không đổi grid-template-columns: {:?}",
        &after[..end.min(160)]
    );
}

#[test]
fn two_ws_clients_sync_and_reconnect_delta() {
    let srv = HostedServer::start("127.0.0.1:0", 100).expect("khởi động server");
    let addr = srv.addr().to_string();

    let mut local = GatewayClient::connect(&addr, "local", 0).unwrap();
    let mut remote = GatewayClient::connect(&addr, "remote", 1).unwrap();
    assert_eq!(local.actor, Actor::Local);
    assert_eq!(remote.actor, Actor::Remote(1));

    assert!(matches!(local.attach(None).unwrap(), Event::Ack { .. }));
    assert!(matches!(remote.attach(None).unwrap(), Event::Ack { .. }));
    assert_eq!(local.mirror.sorted_nodes(), remote.mirror.sorted_nodes());

    // Remote #1 mặc định read-only ⇒ xin lease phải bị Forbidden
    assert!(matches!(
        remote.request_write().unwrap(),
        Event::Rejected {
            reason: RejectReason::Forbidden,
            ..
        }
    ));

    // Local lấy lease và chạy lệnh `echo hello-e2e`
    assert!(matches!(local.request_write().unwrap(), Event::Ack { .. }));
    assert!(matches!(
        local.run_terminal_cmd("echo hello-e2e").unwrap(),
        Event::Ack { .. }
    ));

    // Remote nhận được broadcast qua WebSocket thật mà không cần refresh
    let mut saw = false;
    for _ in 0..8 {
        let ev = remote.recv_event().unwrap();
        if let Event::Upsert { node, .. } = ev {
            if node.role == Role::Terminal {
                if let Value::Text(s) = &node.value {
                    if s.contains("hello-e2e") {
                        saw = true;
                        break;
                    }
                }
            }
        }
    }
    assert!(saw, "client 2 phải thấy thay đổi từ client 1 qua WebSocket");
    let saved_seq = remote.mirror.seq;
    let saved_mirror = remote.mirror.clone();
    drop(remote);

    // Local chạy thêm 1 lệnh trong lúc client 2 ngắt kết nối
    assert!(matches!(
        local.run_terminal_cmd("echo after-drop").unwrap(),
        Event::Ack { .. }
    ));

    // Client 2 kết nối lại với last_seq ⇒ khôi phục bằng DELTA và chứa `after-drop`
    let mut remote2 = GatewayClient::connect(&addr, "remote", 1).unwrap();
    remote2.mirror = saved_mirror;
    let aid = remote2
        .send(
            None,
            Action::Session(SessionOp::Attach {
                last_seq: Some(saved_seq),
            }),
        )
        .unwrap();
    let mut got_snapshot = false;
    loop {
        let ev = remote2.recv_event().unwrap();
        if matches!(ev, Event::Snapshot { .. }) {
            got_snapshot = true;
        }
        if matches!(ev, Event::Ack { action_id, .. } if action_id == aid) {
            break;
        }
    }
    assert!(
        !got_snapshot,
        "reconnect gần phải dùng delta, không gửi Snapshot"
    );
    let term_id = remote2.find_by_role(Role::Terminal).unwrap();
    assert!(matches!(
        &remote2.mirror.nodes[&term_id].value,
        Value::Text(s) if s.contains("after-drop")
    ));
}

#[test]
fn agent_ws_client_destructive_confirm_flow() {
    let srv = HostedServer::start("127.0.0.1:0", 100).expect("khởi động server");
    let addr = srv.addr().to_string();

    let mut local = GatewayClient::connect(&addr, "local", 0).unwrap();
    let mut agent = GatewayClient::connect(&addr, "agent", 7).unwrap();
    assert_eq!(agent.actor, Actor::Agent(7));
    local.attach(None).unwrap();
    agent.attach(None).unwrap();

    // Agent xin lease và chạy lệnh an toàn trong scope (`echo agent-ok`)
    assert!(matches!(agent.request_write().unwrap(), Event::Ack { .. }));
    assert!(matches!(
        agent.run_terminal_cmd("echo agent-ok").unwrap(),
        Event::Ack { .. }
    ));

    // Agent chạy lệnh phá huỷ (`rm notes.txt`) ⇒ bị chặn đòi `NeedsConfirmation`
    let rej = agent.run_terminal_cmd("rm notes.txt").unwrap();
    let ticket = match rej {
        Event::Rejected {
            reason: RejectReason::NeedsConfirmation { ticket },
            ..
        } => ticket,
        other => panic!("kỳ vọng NeedsConfirmation, nhận {other:?}"),
    };

    // Local nhận `ConfirmRequest` cho đúng `ticket` rồi duyệt
    let mut got_confirm = false;
    for _ in 0..8 {
        let ev = local.recv_event().unwrap();
        if matches!(ev, Event::ConfirmRequest { ticket: t, .. } if t == ticket) {
            got_confirm = true;
            break;
        }
    }
    assert!(got_confirm, "Local phải nhận ConfirmRequest");
    assert!(matches!(
        local
            .call(
                None,
                Action::Session(SessionOp::Confirm {
                    ticket,
                    approve: true,
                }),
            )
            .unwrap(),
        Event::Ack { .. }
    ));

    // Agent nhận Remove nút tệp + Ack
    let mut saw_remove = false;
    for _ in 0..8 {
        let ev = agent.recv_event().unwrap();
        if matches!(ev, Event::Remove { .. }) {
            saw_remove = true;
            break;
        }
    }
    assert!(saw_remove, "tệp phải bị xoá sau khi Local duyệt");
    assert!(srv.audit_len() >= 3, "phải ghi đầy đủ audit log");
}

/// Kiểm hợp đồng chéo ngôn ngữ: `web/proto.js` (Node.js) giải mã và mã hoá lại khớp 100 % cả 19
/// vector vàng trong `lib/vifast-ui-proto/golden/v1.txt` (**KT-870** thêm 3 vector `ev-app-*`
/// cho `Actor::App` tag 3 append-only; 16 vector cũ giữ nguyên byte).
#[test]
fn js_decoder_matches_golden_v1() {
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let proto_js = manifest_dir.join("web/proto.js");
    let golden = manifest_dir.join("../../lib/vifast-ui-proto/golden/v1.txt");
    let script = r#"
const fs = require('fs');
const P = require(process.argv[1]);
const lines = fs.readFileSync(process.argv[2], 'utf8')
  .split(/\r?\n/).filter((l) => l.trim() && !l.startsWith('#'));
let count = 0;
for (const line of lines) {
  const [name, hex] = line.split(' ');
  const bytes = Uint8Array.from(Buffer.from(hex.trim(), 'hex'));
  let re;
  if (name.startsWith('env-')) {
    re = P.encodeEnvelope(P.decodeEnvelope(bytes));
  } else {
    re = P.encodeEvent(P.decodeEvent(bytes));
  }
  const got = Buffer.from(re).toString('hex');
  if (got !== hex.trim()) {
    console.error(`MISMATCH ${name}: want=${hex} got=${got}`);
    process.exit(1);
  }
  count++;
}
console.log(`js-golden-ok count=${count}`);
"#;
    let out = Command::new("node")
        .arg("-e")
        .arg(script)
        .arg(&proto_js)
        .arg(&golden)
        .output()
        .expect("chạy node kiểm web/proto.js");
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        out.status.success(),
        "node golden check lỗi: stdout={stdout} stderr={stderr}"
    );
    assert!(
        stdout.contains("js-golden-ok count=19"),
        "kỳ vọng 19 vector vàng (16 cũ + 3 app KT-870), thấy: {stdout}"
    );
}

/// **`KT-846a`** — hosted mode tách `Remote(id)`/`Agent(id)` theo query: 4 client đồng thời
/// (Local console loopback + Remote #1 read-only + Remote #2 control + Agent #2) nhận `Hello`
/// đúng actor; lease giữ đúng actor `Agent(2)`; `Remote(2)` không cướp được; `Local` cướp lease
/// bất cứ lúc nào và sau đó `Agent(2)` bị `NoWriteLease`. (Hosted loopback=Local giữ nguyên làm
/// console dev theo chốt lead; non-loopback vẫn không bao giờ thành Local — xem unit test
/// `parse_actor` trong `server.rs`.)
#[test]
fn hosted_tach_remote_agent_va_local_preempt() {
    let srv = HostedServer::start("127.0.0.1:0", 100).expect("khởi động server");
    let addr = srv.addr().to_string();

    let mut local = GatewayClient::connect(&addr, "local", 0).unwrap();
    let mut remote1 = GatewayClient::connect(&addr, "remote", 1).unwrap();
    let mut remote2 = GatewayClient::connect(&addr, "remote", 2).unwrap();
    let mut agent2 = GatewayClient::connect(&addr, "agent", 2).unwrap();
    assert_eq!(local.actor, Actor::Local);
    assert_eq!(remote1.actor, Actor::Remote(1));
    assert_eq!(remote2.actor, Actor::Remote(2));
    assert_eq!(agent2.actor, Actor::Agent(2));
    for c in [&mut local, &mut remote1, &mut remote2, &mut agent2] {
        assert!(matches!(c.attach(None).unwrap(), Event::Ack { .. }));
    }

    // Remote #1 read-only: xin lease bị Forbidden.
    assert!(matches!(
        remote1.request_write().unwrap(),
        Event::Rejected {
            reason: RejectReason::Forbidden,
            ..
        }
    ));

    // Agent(2) giữ lease: Lease mang đúng actor Agent(2).
    assert!(matches!(agent2.request_write().unwrap(), Event::Ack { .. }));
    assert_eq!(
        agent2.mirror.lease,
        Some((agent2.client_id, Actor::Agent(2)))
    );

    // Remote(2) có scope control nhưng lease đang do Agent(2) giữ ⇒ NoWriteLease; không gộp actor.
    assert!(matches!(
        remote2.request_write().unwrap(),
        Event::Rejected {
            reason: RejectReason::NoWriteLease,
            ..
        }
    ));

    // Local cướp lease bất cứ lúc nào ⇒ Lease(Local); client Agent(2) nhận broadcast Lease Local.
    assert!(matches!(local.request_write().unwrap(), Event::Ack { .. }));
    assert_eq!(local.mirror.lease, Some((local.client_id, Actor::Local)));
    let mut saw_local_lease = false;
    for _ in 0..8 {
        if let Event::Lease {
            holder: Some((_, Actor::Local)),
            ..
        } = agent2.recv_event().unwrap()
        {
            saw_local_lease = true;
            break;
        }
    }
    assert!(
        saw_local_lease,
        "Agent(2) phải nhận Lease holder=Local sau khi Local preempt"
    );

    // Agent(2) ghi ngay sau preempt ⇒ NoWriteLease.
    assert!(matches!(
        agent2.run_terminal_cmd("echo after-local-preempt").unwrap(),
        Event::Rejected {
            reason: RejectReason::NoWriteLease,
            ..
        }
    ));
    assert!(
        srv.audit_len() >= 4,
        "audit phải ghi đủ các lần lease/reject"
    );
}

/// **`KT-846a` + `KT-865b`** — Web UI dùng chung cho hosted và relay: không chào vai
/// `local` từ mạng (Local chỉ console phần cứng guest) và nay **bỏ hẳn** dropdown vai/query
/// `?role=…`: người dùng nhập token Local vào `#token` (bộ nhớ tab) rồi bấm `#btn-connect`;
/// token đi trong `Sec-WebSocket-Protocol`, actor/scope do guest suy từ token.
#[test]
fn web_index_khong_con_vai_local_tren_mang() {
    let html = include_str!("../web/index.html");
    for gone in [
        "value=\"local\"",
        "id=\"role\"",
        "id=\"role-row\"",
        "value=\"remote&id=1\"",
        "value=\"remote&id=2\"",
        "value=\"agent&id=7\"",
        "?role=",
    ] {
        assert!(
            !html.contains(gone),
            "index.html còn vai/query cũ trên mạng: {gone}"
        );
    }
    assert!(
        html.contains("id=\"token\"") && html.contains("id=\"btn-connect\""),
        "index.html thiếu ô token + nút kết nối (KT-865b)"
    );
}
