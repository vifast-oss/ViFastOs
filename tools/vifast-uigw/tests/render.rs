// SPDX-License-Identifier: MIT OR Apache-2.0
//! **G5 (lát đầu)**: cùng cây Semantic UI → SVG, không cần browser. Kiểm nội dung + CLI thật.

use std::process::{Command, Stdio};
use std::thread;
use std::time::Duration;

use vifast_gateway_core::{Gateway, Policy};
use vifast_gateway_hosted::DemoWorkspace;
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

// ------------------------------------------------------------------ G5 raster (PNG)

fn crc32_check(data: &[u8]) -> u32 {
    let mut table = [0u32; 256];
    for (n, slot) in table.iter_mut().enumerate() {
        let mut c = n as u32;
        for _ in 0..8 {
            c = if c & 1 != 0 {
                0xEDB8_8320 ^ (c >> 1)
            } else {
                c >> 1
            };
        }
        *slot = c;
    }
    let mut crc = 0xFFFF_FFFFu32;
    for &b in data {
        crc = table[((crc ^ b as u32) & 0xFF) as usize] ^ (crc >> 8);
    }
    crc ^ 0xFFFF_FFFF
}

fn parse_png(png: &[u8]) -> Vec<(String, Vec<u8>)> {
    assert_eq!(
        &png[..8],
        &[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A],
        "chữ ký PNG"
    );
    let mut at = 8;
    let mut chunks = Vec::new();
    while at < png.len() {
        let len = u32::from_be_bytes([png[at], png[at + 1], png[at + 2], png[at + 3]]) as usize;
        let kind = String::from_utf8(png[at + 4..at + 8].to_vec()).expect("tên chunk");
        let data = png[at + 8..at + 8 + len].to_vec();
        let crc = u32::from_be_bytes([
            png[at + 8 + len],
            png[at + 8 + len + 1],
            png[at + 8 + len + 2],
            png[at + 8 + len + 3],
        ]);
        let mut payload = png[at + 4..at + 8].to_vec();
        payload.extend_from_slice(&data);
        assert_eq!(crc, crc32_check(&payload), "CRC của chunk {kind}");
        chunks.push((kind, data));
        at += 12 + len;
    }
    chunks
}

#[test]
fn png_has_valid_chunks_and_dimensions() {
    let tree = Gateway::new(DemoWorkspace::new(), "ViFastOs", 150, Policy::new(120));
    let png = vifast_uigw::render_png::render_png(&tree.tree().snapshot(), "ViFastOs & <png>");
    let chunks = parse_png(&png);
    let kinds: Vec<&str> = chunks.iter().map(|(k, _)| k.as_str()).collect();
    assert_eq!(kinds.first(), Some(&"IHDR"));
    assert_eq!(kinds.last(), Some(&"IEND"));
    assert!(kinds.contains(&"IDAT"));
    let ihdr = &chunks[0].1;
    assert_eq!(
        u32::from_be_bytes([ihdr[0], ihdr[1], ihdr[2], ihdr[3]]),
        960
    );
    assert_eq!(
        u32::from_be_bytes([ihdr[4], ihdr[5], ihdr[6], ihdr[7]]),
        640
    );
    assert_eq!(ihdr[8], 8, "8 bit/pixel");
    assert_eq!(ihdr[9], 2, "truecolor RGB");
}

#[test]
fn png_zlib_stored_stream_is_decodable() {
    let raw = vec![7u8; 100_000]; // vượt 65535 ⇒ nhiều block stored
    let z = vifast_uigw::render_png::zlib_for_test(&raw);
    assert_eq!(&z[..2], &[0x78, 0x01]);
    let mut at = 2;
    let mut out = Vec::new();
    loop {
        let hdr = z[at];
        let len = u16::from_le_bytes([z[at + 1], z[at + 2]]) as usize;
        let nlen = u16::from_le_bytes([z[at + 3], z[at + 4]]);
        assert_eq!(nlen, !(len as u16), "NLEN phải là bù của LEN");
        out.extend_from_slice(&z[at + 5..at + 5 + len]);
        at += 5 + len;
        assert_eq!(hdr & 0b110, 0, "stored block (BTYPE=00)");
        if hdr & 1 == 1 {
            break;
        }
    }
    assert_eq!(out, raw);
    let adler = u32::from_be_bytes([z[at], z[at + 1], z[at + 2], z[at + 3]]);
    let (mut a, mut b) = (1u32, 0u32);
    for &byte in &raw {
        a = (a + byte as u32) % 65521;
        b = (b + a) % 65521;
    }
    assert_eq!(adler, (b << 16) | a, "Adler32");
}

#[test]
fn png_raster_has_pixels_where_text_is_drawn() {
    let mut root = node(1, None, Role::Root, "ViFastOs");
    root.children = vec![2];
    let mut win = node(2, Some(1), Role::Window, "Terminal");
    win.children = vec![3];
    let mut term = node(3, Some(2), Role::Terminal, "Shell");
    term.value = Value::Text(String::from("HELLO"));
    let nodes = vec![root, win, term];
    let rgb = vifast_uigw::render_png::render_rgb(&nodes, "t");
    // Vùng header cửa sổ (y≈28..52) phải có pixel chữ trắng.
    let mut white = 0usize;
    for y in 20..60 {
        for x in 16..300 {
            let i = (y * 960 + x) * 3;
            if rgb[i] == 255 && rgb[i + 1] == 255 && rgb[i + 2] == 255 {
                white += 1;
            }
        }
    }
    assert!(white > 20, "phải có pixel chữ trong vùng tiêu đề: {white}");
    // Vùng nền ngoài cửa sổ phải là màu nền.
    let i = (630 * 960 + 950) * 3;
    assert_eq!(&rgb[i..i + 3], &[17, 21, 28]);
}

#[test]
fn cli_render_png_by_extension() {
    let srv = vifast_uigw::server::HostedServer::start("127.0.0.1:0", 100).expect("server");
    let addr = srv.addr().to_string();
    let out = std::env::temp_dir().join(format!("uigw-render-{}.png", std::process::id()));
    let res = Command::new(env!("CARGO_BIN_EXE_vifast-uigw"))
        .args([
            "render",
            "--addr",
            &addr,
            "--out",
            out.to_str().expect("utf-8"),
        ])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .expect("chạy render");
    assert!(res.status.success(), "render png phải thoát 0: {res:?}");
    let bytes = std::fs::read(&out).expect("phải ghi PNG");
    assert_eq!(
        &bytes[..8],
        &[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]
    );
    let _ = std::fs::remove_file(&out);
}

// ------------------------------------------------------------------ render --from-log / --scale

fn synthetic_console_log(dir: &std::path::Path) -> std::path::PathBuf {
    use vifast_uigw::bridge::{ps_event, PsEntry};
    let payload = vifast_ui_proto::encode_event(&ps_event(
        &[
            PsEntry {
                pid: 5,
                state: String::from("Running"),
                suspended: false,
            },
            PsEntry {
                pid: 6,
                state: String::from("Ready"),
                suspended: false,
            },
        ],
        "ViFastOs Guest",
    ));
    let mut wire = vec![0u8];
    wire.extend(vifast_ui_proto::frame::encode(&payload));
    let mut hex = String::new();
    for b in &wire {
        hex.push_str(&format!("{b:02x}"));
    }
    let mut log = String::from("# viFastOs riscv64: boot ok\nshell>\n# shell: ps n=2\n  pid=5 state=Running\n  pid=6 state=Ready\n");
    log.push_str(&format!(
        "# shell: ps-frame n=2 bytes={} hex={hex}\n",
        wire.len()
    ));
    let path = dir.join("console.log");
    std::fs::write(&path, log).expect("ghi log");
    path
}

#[test]
fn cli_render_from_log_without_qemu() {
    let dir = std::env::temp_dir().join(format!("uigw-renderlog-{}", std::process::id()));
    let _ = std::fs::create_dir_all(&dir);
    let log = synthetic_console_log(&dir);
    let out = dir.join("ui.png");
    let res = Command::new(env!("CARGO_BIN_EXE_vifast-uigw"))
        .args([
            "render",
            "--from-log",
            log.to_str().expect("utf-8"),
            "--out",
            out.to_str().expect("utf-8"),
        ])
        .output()
        .expect("chạy render --from-log");
    let stdout = String::from_utf8_lossy(&res.stdout);
    assert!(res.status.success(), "phải thoát 0: {stdout} {:?}", res);
    assert!(stdout.contains("src=log"), "phải ghi nguồn log: {stdout}");
    let chunks = parse_png(&std::fs::read(&out).expect("PNG"));
    let ihdr = &chunks[0].1;
    assert_eq!(
        u32::from_be_bytes([ihdr[0], ihdr[1], ihdr[2], ihdr[3]]),
        960
    );
    assert_eq!(
        u32::from_be_bytes([ihdr[4], ihdr[5], ihdr[6], ihdr[7]]),
        640
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn cli_render_scale_doubles_png_dimensions() {
    let dir = std::env::temp_dir().join(format!("uigw-renderscale-{}", std::process::id()));
    let _ = std::fs::create_dir_all(&dir);
    let log = synthetic_console_log(&dir);
    let out = dir.join("ui2x.png");
    let res = Command::new(env!("CARGO_BIN_EXE_vifast-uigw"))
        .args([
            "render",
            "--from-log",
            log.to_str().expect("utf-8"),
            "--out",
            out.to_str().expect("utf-8"),
            "--scale",
            "2",
        ])
        .output()
        .expect("chạy render --scale 2");
    assert!(res.status.success(), "{res:?}");
    let chunks = parse_png(&std::fs::read(&out).expect("PNG"));
    let ihdr = &chunks[0].1;
    assert_eq!(
        u32::from_be_bytes([ihdr[0], ihdr[1], ihdr[2], ihdr[3]]),
        1920
    );
    assert_eq!(
        u32::from_be_bytes([ihdr[4], ihdr[5], ihdr[6], ihdr[7]]),
        1280
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn png_raster_tieng_viet_va_cjk_co_muc_that() {
    // **`KT-757`**: đường PNG host vẽ tiếng Việt đủ dấu + CJK bằng font 16×16 —
    // vùng chữ phải có mực; đổi dấu thanh (ắ→ặ) phải đổi lượng mực đúng hiệu mô
    // hình `glyph16` độc lập (nếu mất dấu lặng như 8×8 cũ thì mực không đổi).
    use vifast_virtio::gpu::{glyph16_or_fallback, glyph16_pixel, GLYPH16_H, GLYPH16_W};
    fn ink16_of(s: &str) -> usize {
        let mut total = 0;
        for ch in s.chars() {
            let bits = glyph16_or_fallback(ch);
            for row in 0..GLYPH16_H {
                for col in 0..GLYPH16_W {
                    if glyph16_pixel(&bits, col, row) {
                        total += 1;
                    }
                }
            }
        }
        total
    }
    fn viet_nodes(text: &str) -> Vec<Node> {
        let mut root = node(1, None, Role::Root, "ViFastOs");
        root.children = vec![2];
        let mut win = node(2, Some(1), Role::Window, "Tiến trình");
        win.children = vec![3];
        let mut term = node(3, Some(2), Role::Terminal, "Shell");
        term.value = Value::Text(String::from(text));
        vec![root, win, term]
    }
    fn green_ink(rgb: &[u8]) -> usize {
        // `GREEN` của render_png = [155,228,155]
        let mut n = 0;
        for px in rgb.as_chunks::<3>().0 {
            if *px == [155, 228, 155] {
                n += 1;
            }
        }
        n
    }
    let text = "Đắk Lắk — Đà Nẵng · 中文日本語";
    let rgb = vifast_uigw::render_png::render_rgb(&viet_nodes(text), "ViFastOs");
    assert_eq!(
        green_ink(&rgb),
        ink16_of(text),
        "mực Terminal PNG tiếng Việt/CJK phải khớp mô hình glyph16"
    );
    let per_glyph = ink16_of("ặ") as i64 - ink16_of("ắ") as i64;
    assert_ne!(per_glyph, 0, "mô hình: ắ và ặ phải khác mực (tiền đề đo)");
    let alt_text = text.replace("ắ", "ặ");
    let rgb_alt = vifast_uigw::render_png::render_rgb(&viet_nodes(&alt_text), "ViFastOs");
    assert_eq!(
        green_ink(&rgb_alt) as i64 - green_ink(&rgb) as i64,
        per_glyph * text.matches('ắ').count() as i64,
        "đổi ắ→ặ trong PNG phải đổi mực đúng hiệu mô hình (dấu vẽ thật)"
    );
    // CJK trong bảng thật (không phải ô '?'): hai ký tự Hán khác nhau cho hai lượng mực khác ô '?'.
    for ch in ['中', '文', '日', '本', '語'] {
        assert!(
            vifast_virtio::gpu::glyph16(ch).is_some(),
            "thiếu glyph16 cho CJK mẫu {ch}"
        );
    }
}

// ------------------------------------------------------------------ biên layout (nhiều Window)

fn many_windows(n: usize) -> Vec<Node> {
    let mut root = node(1, None, Role::Root, "ViFastOs");
    let mut children = Vec::new();
    let mut nodes = Vec::new();
    for i in 0..n {
        let win_id = (2 + i * 2) as NodeId;
        let term_id = (3 + i * 2) as NodeId;
        let mut win = node(win_id, Some(1), Role::Window, &format!("W{i}"));
        win.children = vec![term_id];
        let mut term = node(term_id, Some(win_id), Role::Terminal, "Shell");
        term.value = Value::Text(String::from("dòng văn bản dài để kiểm bọc"));
        children.push(win_id);
        nodes.push(win);
        nodes.push(term);
    }
    root.children = children;
    let mut all = vec![root];
    all.extend(nodes);
    all
}

#[test]
fn svg_handles_many_windows_without_panic() {
    for n in [26usize, 27, 59, 60, 200] {
        let svg = render_svg(&many_windows(n), "nhiều cửa sổ");
        assert!(svg.starts_with("<svg"), "n={n}");
        assert!(svg.trim_end().ends_with("</svg>"), "n={n}");
    }
}

#[test]
fn png_handles_many_windows_without_panic() {
    for n in [26usize, 27, 59, 60, 200] {
        let rgb = vifast_uigw::render_png::render_rgb(&many_windows(n), "nhiều cửa sổ");
        assert_eq!(rgb.len(), 960 * 640 * 3, "n={n}");
    }
}
