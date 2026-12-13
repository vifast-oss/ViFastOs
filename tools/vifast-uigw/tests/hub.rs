// SPDX-License-Identifier: MIT OR Apache-2.0
//! Test G1-a2 (`KT-739`): `Snapshot` dựng từ console guest đi vào **server thật** rồi client WS
//! (đúng đường browser dùng) đọc được danh sách tiến trình. 0 QEMU, 0 kernel.

use vifast_gateway_core::{DemoWorkspace, Policy};
use vifast_ui_proto::{frame, Actor};
use vifast_uigw::bridge::{parse_ps_text, ps_event, Bridge, BRIDGE_ACTOR};
use vifast_uigw::client::GatewayClient;
use vifast_uigw::server::HostedServer;

const PS_TABLE: &str = "# shell: ps n=2\n  pid=1 state=Running\n  pid=7 state=Blocked suspended\n";

#[test]
fn server_snapshot_from_console_reaches_ws_client() {
    let srv = HostedServer::start("127.0.0.1:0", 100).expect("khởi động server");
    let entries = parse_ps_text(PS_TABLE);
    assert_eq!(entries.len(), 2, "bảng ps phải đọc được 2 dòng");
    assert_eq!(
        srv.ingest_events(vec![ps_event(&entries, "ViFastOs Guest")]),
        1,
        "phải áp được một Snapshot"
    );

    let addr = srv.addr().to_string();
    let mut cli = GatewayClient::connect(&addr, "local", 0).expect("kết nối WS");
    cli.attach(None).expect("attach");
    let labels: Vec<String> = cli
        .mirror
        .sorted_nodes()
        .into_iter()
        .filter_map(|n| n.label.clone())
        .collect();
    assert!(
        labels.iter().any(|l| l == "pid=1 state=Running"),
        "client thiếu tiến trình 1: {labels:?}"
    );
    assert!(
        labels.iter().any(|l| l == "pid=7 state=Blocked suspended"),
        "client thiếu tiến trình treo: {labels:?}"
    );
}

#[test]
fn server_ignores_invalid_event_but_keeps_serving() {
    let srv = HostedServer::start("127.0.0.1:0", 100).expect("khởi động server");
    // Snapshot hỏng (gốc không tồn tại) ⇒ 0 sự kiện áp được, server vẫn phục vụ.
    let bad = vifast_ui_proto::Event::Snapshot {
        seq: 0,
        root: 999,
        nodes: Vec::new(),
    };
    assert_eq!(srv.ingest_events(vec![bad]), 0);
    let addr = srv.addr().to_string();
    let mut cli = GatewayClient::connect(&addr, "local", 0).expect("kết nối WS");
    cli.attach(None).expect("attach");
    assert!(
        cli.mirror
            .sorted_nodes()
            .iter()
            .all(|n| n.label.as_deref() != Some("pid=1 state=Running")),
        "Snapshot hỏng không được làm bẩn cây"
    );
}

#[test]
fn bridge_events_forwarded_to_server_keep_pid_data() {
    // Đúng đường G1: guest phát khung → Bridge (gateway riêng) → lấy `Delivery.event` → server.
    let srv = HostedServer::start("127.0.0.1:0", 100).expect("khởi động server");
    let mut bridge = Bridge::new(
        DemoWorkspace::new(),
        "ViFastOs Guest",
        150,
        Policy::new(120),
    );
    let _ = bridge.attach(BRIDGE_ACTOR);
    let payload =
        vifast_ui_proto::encode_event(&ps_event(&parse_ps_text(PS_TABLE), "ViFastOs Guest"));
    let mut stream = vec![0u8];
    stream.extend(frame::encode(&payload));
    let deliveries = bridge.feed(&stream);
    assert_eq!(deliveries.len(), 1, "một client attach ⇒ một Delivery");
    let events: Vec<_> = deliveries.into_iter().map(|d| d.event).collect();
    assert_eq!(srv.ingest_events(events), 1);

    let addr = srv.addr().to_string();
    let mut cli = GatewayClient::connect(&addr, "remote", 3).expect("kết nối WS");
    cli.attach(None).expect("attach");
    let labels: Vec<String> = cli
        .mirror
        .sorted_nodes()
        .into_iter()
        .filter_map(|n| n.label.clone())
        .collect();
    assert!(labels.iter().any(|l| l.starts_with("pid=7 ")), "{labels:?}");
    assert_eq!(bridge.stats().frames_ok, 1, "bridge phải đếm khung thật");
    assert_eq!(Actor::Local, BRIDGE_ACTOR);
}
