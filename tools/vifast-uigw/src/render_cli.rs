// SPDX-License-Identifier: MIT OR Apache-2.0
//! Lệnh `vifast-uigw render` — **G5 (lát đầu)**: đọc cây Semantic UI từ gateway và vẽ ra **SVG**.
//!
//! Đây là renderer **không dùng browser** đầu tiên; cùng một protocol, cùng một cây, chỉ khác đầu ra.

use std::process::ExitCode;

use vifast_gateway_core::Policy;
use vifast_gateway_hosted::DemoWorkspace;
use vifast_uigw::bridge::{parse_ps_text, ps_event, Bridge, HexFrameScanner, BRIDGE_ACTOR};
use vifast_uigw::client::GatewayClient;
use vifast_uigw::render::render_svg;
use vifast_uigw::render_png::render_png_scaled;

fn usage() {
    eprintln!(
        "dùng: vifast-uigw render --addr 127.0.0.1:8787 --out ui.svg|ui.png [--role local] [--title NHÃN] [--scale 1..4]\\n  \
         hoặc: vifast-uigw render --from-log <log QEMU> --out ui.png [--scale 2]   (không cần QEMU/hub)"
    );
}

pub fn run(args: &[String]) -> ExitCode {
    let mut addr = String::from("127.0.0.1:8787");
    let mut out = String::from("ui.svg");
    let mut role = String::from("local");
    let mut title = String::from("ViFastOs — Semantic UI");
    let mut from_log: Option<String> = None;
    let mut scale = 1usize;
    let mut i = 0;
    while i < args.len() {
        let need = |i: usize| args.get(i + 1).cloned();
        match args[i].as_str() {
            "--addr" => match need(i) {
                Some(v) => {
                    addr = v;
                    i += 2;
                }
                None => {
                    usage();
                    return ExitCode::from(2);
                }
            },
            "--out" => {
                out = need(i).unwrap_or(out);
                i += 2;
            }
            "--role" => {
                role = need(i).unwrap_or(role);
                i += 2;
            }
            "--title" => {
                title = need(i).unwrap_or(title);
                i += 2;
            }
            "--from-log" => {
                from_log = need(i);
                i += 2;
            }
            "--scale" => {
                scale = need(i)
                    .and_then(|v| v.parse::<usize>().ok())
                    .unwrap_or(scale)
                    .clamp(1, 4);
                i += 2;
            }
            "-h" | "--help" => {
                usage();
                return ExitCode::SUCCESS;
            }
            _ => i += 1,
        }
    }

    let from_log_src = from_log.is_some();
    let nodes = match from_log.as_deref() {
        Some(path) => match render_from_log(path) {
            Ok(nodes) => nodes,
            Err(msg) => {
                eprintln!("render: {msg}");
                return ExitCode::from(1);
            }
        },
        None => {
            let mut cli = match GatewayClient::connect(&addr, &role, 0) {
                Ok(c) => c,
                Err(e) => {
                    eprintln!("render: kết nối `{addr}` lỗi: {e}");
                    return ExitCode::from(1);
                }
            };
            if let Err(e) = cli.attach(None) {
                eprintln!("render: attach lỗi: {e}");
                return ExitCode::from(1);
            }
            cli.mirror.sorted_nodes()
        }
    };
    // Đuôi tệp chọn encoder: `.png` ⇒ raster (font 16×16 `glyph16`), còn lại ⇒ SVG.
    let png = out.to_ascii_lowercase().ends_with(".png");
    let bytes = if png {
        render_png_scaled(&nodes, &title, scale)
    } else {
        render_svg(&nodes, &title).into_bytes()
    };
    if let Err(e) = std::fs::write(&out, &bytes) {
        eprintln!("render: ghi `{out}` lỗi: {e}");
        return ExitCode::from(1);
    }
    println!(
        "# render: nodes={} out={} fmt={} bytes={} scale={}{}",
        nodes.len(),
        out,
        if png { "png" } else { "svg" },
        bytes.len(),
        if png { scale } else { 1 },
        if from_log_src { " src=log" } else { "" }
    );
    ExitCode::SUCCESS
}

/// **Phát lại log** (console QEMU) → cây, không cần QEMU/hub: text đi qua parser `ps`, khung hex đi
/// qua `HexFrameScanner` → cùng một đường giải mã như khi chạy sống.
fn render_from_log(path: &str) -> Result<Vec<vifast_ui_proto::Node>, String> {
    let data = std::fs::read(path).map_err(|e| format!("đọc `{path}` lỗi: {e}"))?;
    let mut bridge = Bridge::new(
        DemoWorkspace::new(),
        "ViFastOs Replay",
        150,
        Policy::new(120),
    );
    bridge.attach(BRIDGE_ACTOR);
    let mut scanner = HexFrameScanner::new();
    let _ = bridge.feed(&data);
    let text = bridge.take_text();
    let text = String::from_utf8_lossy(&text).into_owned();
    let entries = parse_ps_text(&text);
    if !entries.is_empty() {
        let _ = bridge.feed_event(&ps_event(&entries, "ViFastOs Replay"));
    }
    let mut frames = Vec::new();
    scanner.push(text.as_bytes(), &mut frames);
    for frame in frames {
        let _ = bridge.feed(&frame);
    }

    // Ảnh phát lại có **hai** cửa sổ: console (nguyên text log, cắt bớt) và bảng tiến trình đọc được
    // từ chính log đó — để mở ảnh là thấy bằng chứng, không cần đọc file log thô.
    use vifast_ui_proto::{Node, NodeId, Role, Value};
    let mut root = Node::new(1, None, Role::Root);
    root.label = Some(String::from("ViFastOs Replay"));
    root.children = vec![2, 5];
    let mut console_win = Node::new(2, Some(1), Role::Window);
    console_win.label = Some(String::from("Console (log)"));
    console_win.children = vec![3];
    let mut console = Node::new(3, Some(2), Role::Terminal);
    console.label = Some(String::from("console"));
    console.value = Value::Text(text.chars().take(6000).collect());
    let mut proc_win = Node::new(5, Some(1), Role::Window);
    proc_win.label = Some(String::from("Processes"));
    proc_win.children = vec![6];
    let mut list = Node::new(6, Some(5), Role::List);
    list.label = Some(String::from("Tiến trình"));
    let mut out = vec![root, console_win, console, proc_win, list];
    let mut id: NodeId = 7;
    for (label, value) in bridge
        .gateway()
        .tree()
        .snapshot()
        .into_iter()
        .filter(|n| n.parent.is_some())
        .map(|n| (n.label, n.value))
    {
        let mut item = Node::new(id, Some(6), Role::ListItem);
        item.label = label;
        item.value = value;
        out.push(item);
        id += 1;
    }
    if let Some(list) = out.iter_mut().find(|n| n.id == 6) {
        list.children = (7..id).collect();
    }
    Ok(out)
}
