// SPDX-License-Identifier: MIT OR Apache-2.0
//! Test CLI `agent --follow` (G1/G2-hosted): dòng sự kiện semantic chảy về client agent — đúng
//! đường một AI agent "nhìn" UI. Chạy tiến trình thật, 0 QEMU.

use std::io::Write;
use std::process::{Command, Stdio};
use std::thread;
use std::time::Duration;

use vifast_uigw::bridge::{ps_event, PsEntry};
use vifast_uigw::server::HostedServer;

#[test]
fn agent_follow_prints_snapshot_event() {
    let srv = HostedServer::start("127.0.0.1:0", 100).expect("khởi động server");
    let addr = srv.addr().to_string();
    let mut child = Command::new(env!("CARGO_BIN_EXE_vifast-uigw"))
        .args(["agent", "--addr", &addr, "--role", "local", "--follow", "3"])
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .expect("chạy agent --follow");

    // Chờ agent attach xong rồi bơm một Snapshot từ "console guest".
    thread::sleep(Duration::from_millis(500));
    srv.ingest_events(vec![ps_event(
        &[PsEntry {
            pid: 1,
            state: String::from("Running"),
            suspended: false,
        }],
        "ViFastOs Guest",
    )]);

    let out = child.wait_with_output().expect("chờ agent");
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(
        text.contains("# event: snapshot"),
        "agent --follow phải in sự kiện snapshot: {text:?}"
    );
    assert!(
        text.contains("nodes=2"),
        "snapshot phải có gốc + 1 tiến trình: {text:?}"
    );
}
