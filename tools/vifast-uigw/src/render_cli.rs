// SPDX-License-Identifier: MIT OR Apache-2.0
//! Lệnh `vifast-uigw render` — **G5 (lát đầu)**: đọc cây Semantic UI từ gateway và vẽ ra **SVG**.
//!
//! Đây là renderer **không dùng browser** đầu tiên; cùng một protocol, cùng một cây, chỉ khác đầu ra.

use std::process::ExitCode;

use vifast_uigw::client::GatewayClient;
use vifast_uigw::render::render_svg;
use vifast_uigw::render_png::render_png;

fn usage() {
    eprintln!(
        "dùng: vifast-uigw render --addr 127.0.0.1:8787 --out ui.svg|ui.png [--role local] [--title NHÃN]"
    );
}

pub fn run(args: &[String]) -> ExitCode {
    let mut addr = String::from("127.0.0.1:8787");
    let mut out = String::from("ui.svg");
    let mut role = String::from("local");
    let mut title = String::from("ViFastOs — Semantic UI");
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
            "-h" | "--help" => {
                usage();
                return ExitCode::SUCCESS;
            }
            _ => i += 1,
        }
    }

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
    let nodes = cli.mirror.sorted_nodes();
    // Đuôi tệp chọn encoder: `.png` ⇒ raster (font 8×8 của GPU console), còn lại ⇒ SVG.
    let png = out.to_ascii_lowercase().ends_with(".png");
    let bytes = if png {
        render_png(&nodes, &title)
    } else {
        render_svg(&nodes, &title).into_bytes()
    };
    if let Err(e) = std::fs::write(&out, &bytes) {
        eprintln!("render: ghi `{out}` lỗi: {e}");
        return ExitCode::from(1);
    }
    println!(
        "# render: nodes={} out={} fmt={} bytes={}",
        nodes.len(),
        out,
        if png { "png" } else { "svg" },
        bytes.len()
    );
    ExitCode::SUCCESS
}
