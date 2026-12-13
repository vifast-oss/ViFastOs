// SPDX-License-Identifier: MIT OR Apache-2.0
//! **G5 (lát đầu)**: cùng cây Semantic UI → SVG, không cần browser. Kiểm nội dung + CLI thật.

use std::process::{Command, Stdio};
use std::thread;
use std::time::Duration;

use vifast_gateway_core::{DemoWorkspace, Gateway, Policy};
use vifast_ui_proto::{Node, NodeId, Role, Value};
use vifast_uigw::render::render_svg;

fn node(id: NodeId, parent: Option<NodeId>, role: Role, label: &str) -> Node {
    let mut n = Node::new(id, parent, role);
    n.label = Some(String::from(label));
    n
}

#[test]
fn svg_contains_windows_and_text() {
    // Workspace demo đã có sẵn Terminal + Files.
    let tree = Gateway::new(DemoWorkspace::new(), "ViFastOs", 150, Policy::new(120));
    let nodes = tree.tree().snapshot();
    let svg = render_svg(&nodes, "ViFastOs & <test>");
    assert!(
        svg.starts_with("<svg"),
        "phải là SVG: {}",
        &svg[..40.min(svg.len())]
    );
    assert!(svg.contains("Terminal"), "phải có cửa sổ Terminal");
    assert!(svg.contains("README.txt"), "phải có tệp demo");
    assert!(
        svg.contains("ViFastOs &amp; &lt;test&gt;"),
        "tiêu đề phải được thoát XML"
    );
}

#[test]
fn svg_handles_empty_tree() {
    let svg = render_svg(&[], "trống");
    assert!(svg.contains("<svg"));
    assert!(svg.contains("</svg>"));
}

#[test]
fn svg_renders_guest_window_and_escapes_label() {
    let mut root = node(1, None, Role::Root, "ViFastOs");
    root.children = vec![2];
    let mut win = node(2, Some(1), Role::Window, "Files (guest)");
    win.children = vec![3];
    let mut list = node(3, Some(2), Role::List, "/");
    list.children = vec![4];
    let mut item = node(4, Some(3), Role::ListItem, "f a&b.txt");
    item.value = Value::Text(String::from("/a&b.txt"));
    let nodes = vec![root, win, list, item];
    let svg = render_svg(&nodes, "t");
    assert!(svg.contains("Files (guest)"));
    assert!(svg.contains("f a&amp;b.txt"), "nhãn phải được thoát: {svg}");
}

#[test]
fn cli_render_writes_svg_from_live_hub() {
    let srv = vifast_uigw::server::HostedServer::start("127.0.0.1:0", 100).expect("server");
    let addr = srv.addr().to_string();
    let out = std::env::temp_dir().join(format!("uigw-render-{}.svg", std::process::id()));
    let child = Command::new(env!("CARGO_BIN_EXE_vifast-uigw"))
        .args([
            "render",
            "--addr",
            &addr,
            "--out",
            out.to_str().expect("đường dẫn utf-8"),
            "--title",
            "hub & <svg>",
        ])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn render");
    let out_res = child.wait_with_output().expect("chờ render");
    assert!(out_res.status.success(), "render phải thoát 0: {out_res:?}");
    let text = std::fs::read_to_string(&out).expect("phải ghi tệp SVG");
    assert!(text.contains("Terminal"), "SVG thiếu Terminal");
    assert!(text.contains("hub &amp; &lt;svg&gt;"), "tiêu đề chưa thoát");
    thread::sleep(Duration::from_millis(50));
    let _ = std::fs::remove_file(&out);
}
