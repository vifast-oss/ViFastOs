// SPDX-License-Identifier: MIT OR Apache-2.0
//! **G5** — renderer raster: cùng cây **Semantic UI v1** vẽ ra **PNG** bằng font **16×16** của
//! `vifast-virtio` (`KT-757`: tiếng Việt đầy đủ dấu + CJK phổ thông; ASCII là bản phóng 2× của
//! bảng 8×8 cũ nên ảnh ASCII không đổi nét) — không browser, không crate ảnh.
//!
//! PNG ở đây dùng **deflate stored block** (không nén) để khỏi kéo `flate2`: đủ chuẩn, mở được bằng
//! mọi trình xem ảnh, và test kiểm được từng chunk CRC + Adler32.

use vifast_ui_proto::{Node, Role, Value};
use vifast_virtio::gpu::{glyph16_or_fallback, glyph16_pixel, GLYPH16_H, GLYPH16_W};

const WIDTH: usize = 960;
const HEIGHT: usize = 640;
const PAD: usize = 16;
const HEADER: usize = 24;

type Rgb = [u8; 3];
const BG: Rgb = [17, 21, 28];
const WIN: Rgb = [27, 34, 48];
const EDGE: Rgb = [58, 74, 99];
const WHITE: Rgb = [255, 255, 255];
const GREEN: Rgb = [155, 228, 155];
const YELLOW: Rgb = [230, 211, 138];
const BLUE: Rgb = [158, 203, 255];

struct Canvas {
    px: Vec<u8>,
}

impl Canvas {
    fn new(w: usize, h: usize, bg: Rgb) -> Self {
        let mut px = Vec::with_capacity(w * h * 3);
        for _ in 0..w * h {
            px.extend_from_slice(&bg);
        }
        Self { px }
    }

    fn put(&mut self, x: usize, y: usize, c: Rgb) {
        if x >= WIDTH || y >= HEIGHT {
            return;
        }
        let i = (y * WIDTH + x) * 3;
        self.px[i..i + 3].copy_from_slice(&c);
    }

    fn rect(&mut self, x: usize, y: usize, w: usize, h: usize, c: Rgb) {
        for yy in y..y.saturating_add(h).min(HEIGHT) {
            for xx in x..x.saturating_add(w).min(WIDTH) {
                self.put(xx, yy, c);
            }
        }
    }

    fn outline(&mut self, x: usize, y: usize, w: usize, h: usize, c: Rgb) {
        self.rect(x, y, w, 1, c);
        self.rect(x, y + h.saturating_sub(1), w, 1, c);
        self.rect(x, y, 1, h, c);
        self.rect(x + w.saturating_sub(1), y, 1, h, c);
    }

    /// Vẽ một ký tự bằng font 16×16 (bit 0 = pixel trái nhất). Ký tự chưa có trong bảng
    /// dùng glyph thay thế `?` — không mất dấu lặng, không tô đặc ô (`KT-757`).
    fn glyph(&mut self, x: usize, y: usize, ch: char, c: Rgb) {
        let rows = glyph16_or_fallback(ch);
        for dy in 0..GLYPH16_H {
            for dx in 0..GLYPH16_W {
                if glyph16_pixel(&rows, dx, dy) {
                    self.put(x + dx, y + dy, c);
                }
            }
        }
    }

    fn text(&mut self, x: usize, y: usize, s: &str, c: Rgb) {
        for (i, ch) in s.chars().enumerate() {
            self.glyph(x + i * GLYPH16_W, y, ch, c);
        }
    }
}

/// Bọc text thành các dòng ≤ `cols` ký tự.
/// `cols == 0` được kẹp về 1 (mỗi dòng một ký tự); `max_lines == 0` trả về rỗng.
fn wrap(text: &str, cols: usize, max_lines: usize) -> Vec<String> {
    if max_lines == 0 {
        return Vec::new();
    }
    let cols = cols.max(1);
    let mut out = Vec::new();
    for raw in text.lines() {
        let mut cur = String::new();
        let mut chars = 0usize;
        for ch in raw.chars() {
            if ch == '\r' {
                continue;
            }
            if chars >= cols {
                out.push(std::mem::take(&mut cur));
                if out.len() >= max_lines {
                    return out;
                }
                chars = 0;
            }
            cur.push(ch);
            chars += 1;
        }
        out.push(cur);
        if out.len() >= max_lines {
            return out;
        }
    }
    out
}

fn value_text(v: &Value) -> String {
    match v {
        Value::Text(t) => t.clone(),
        Value::Int(i) => i.to_string(),
        Value::Bool(b) => b.to_string(),
        Value::None => String::new(),
    }
}

/// Vẽ cây ra buffer RGB 960×640 (row-major, 3 byte/pixel).
pub fn render_rgb(nodes: &[Node], title: &str) -> Vec<u8> {
    let mut cv = Canvas::new(WIDTH, HEIGHT, BG);
    // Thanh tiêu đề trên cùng.
    cv.text(PAD, 4, title, WHITE);

    let windows: Vec<&Node> = nodes.iter().filter(|n| n.role == Role::Window).collect();
    let cols = windows.len().max(1);
    let gap = PAD.saturating_mul(cols.saturating_add(1));
    let col_w = WIDTH.saturating_sub(gap) / cols;
    let body_top = PAD + 12;
    let body_h = HEIGHT - body_top - PAD;

    for (i, win) in windows.iter().enumerate() {
        let x = PAD + i * (col_w + PAD);
        cv.rect(x, body_top, col_w, body_h, WIN);
        cv.outline(x, body_top, col_w, body_h, EDGE);
        cv.text(
            x + 8,
            body_top + 4,
            win.label.as_deref().unwrap_or("Window"),
            WHITE,
        );
        let mut y = body_top + HEADER;
        let text_w = (col_w.saturating_sub(16)) / GLYPH16_W;
        for child_id in &win.children {
            let Some(child) = nodes.iter().find(|n| n.id == *child_id) else {
                continue;
            };
            let frame = Frame {
                text_w,
                bottom: body_top + body_h - 4,
            };
            draw_node(&mut cv, nodes, child, x + 8, y, &frame);
            y = next_y(nodes, child, y, text_w);
        }
    }
    cv.px
}

struct Frame {
    text_w: usize,
    bottom: usize,
}

fn next_y(nodes: &[Node], node: &Node, y: usize, text_w: usize) -> usize {
    match node.role {
        Role::Terminal => y + (wrap(&value_text(&node.value), text_w, 26).len() + 1) * GLYPH16_H,
        Role::List => {
            let mut yy = y + GLYPH16_H;
            for cid in &node.children {
                if let Some(c) = nodes.iter().find(|n| n.id == *cid) {
                    yy = next_y(nodes, c, yy, text_w);
                }
            }
            yy
        }
        _ => y + GLYPH16_H,
    }
}

fn draw_node(cv: &mut Canvas, nodes: &[Node], node: &Node, x: usize, y: usize, frame: &Frame) {
    let mut y = y;
    let clipped = |y: usize| y + GLYPH16_H > frame.bottom;
    match node.role {
        Role::Terminal => {
            for line in wrap(&value_text(&node.value), frame.text_w, 26) {
                if clipped(y) {
                    return;
                }
                cv.text(x, y, &line, GREEN);
                y += GLYPH16_H;
            }
        }
        Role::List => {
            if clipped(y) {
                return;
            }
            cv.text(
                x,
                y,
                &format!("[] {}", node.label.clone().unwrap_or_default()),
                BLUE,
            );
            y += GLYPH16_H;
            for cid in &node.children {
                if let Some(c) = nodes.iter().find(|n| n.id == *cid) {
                    draw_node(cv, nodes, c, x + 12, y, frame);
                    y = next_y(nodes, c, y, frame.text_w);
                }
            }
        }
        Role::ListItem => {
            if clipped(y) {
                return;
            }
            let label = node.label.clone().unwrap_or_default();
            let val = match &node.value {
                Value::Text(t) if !t.is_empty() => format!(" ({t})"),
                _ => String::new(),
            };
            cv.text(x, y, &format!("- {label}{val}"), YELLOW);
        }
        Role::Label | Role::TextField | Role::Button => {
            if clipped(y) {
                return;
            }
            let label = node.label.clone().unwrap_or_default();
            let val = value_text(&node.value);
            cv.text(x, y, &format!("{label}: {val}"), BLUE);
        }
        _ => {
            if !clipped(y) {
                let label = node.label.clone().unwrap_or_default();
                cv.text(x, y, &label, WHITE);
            }
        }
    }
}

// ------------------------------------------------------------------ PNG (stored deflate)

fn crc32(data: &[u8]) -> u32 {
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

fn adler32(data: &[u8]) -> u32 {
    let (mut a, mut b) = (1u32, 0u32);
    for &byte in data {
        a = (a + byte as u32) % 65521;
        b = (b + a) % 65521;
    }
    (b << 16) | a
}

fn chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    let mut payload = Vec::with_capacity(4 + data.len());
    payload.extend_from_slice(kind);
    payload.extend_from_slice(data);
    out.extend_from_slice(&payload);
    out.extend_from_slice(&crc32(&payload).to_be_bytes());
}

/// Đóng gói zlib: header + **stored block** (BTYPE=00) + Adler32.
fn zlib_stored(raw: &[u8]) -> Vec<u8> {
    let mut out = vec![0x78, 0x01];
    let mut rest = raw;
    loop {
        let n = rest.len().min(65535);
        let final_block = n == rest.len();
        out.push(if final_block { 0x01 } else { 0x00 });
        out.extend_from_slice(&(n as u16).to_le_bytes());
        out.extend_from_slice(&(!(n as u16)).to_le_bytes());
        out.extend_from_slice(&rest[..n]);
        rest = &rest[n..];
        if final_block {
            break;
        }
    }
    out.extend_from_slice(&adler32(raw).to_be_bytes());
    out
}

/// Chỉ để test: đóng gói zlib stored (kiểm được header/block/Adler32 từ ngoài).
pub fn zlib_for_test(raw: &[u8]) -> Vec<u8> {
    zlib_stored(raw)
}

/// PNG RGB8 từ buffer `render_rgb`.
pub fn png_from_rgb(width: usize, height: usize, rgb: &[u8]) -> Vec<u8> {
    let mut raw = Vec::with_capacity(height * (1 + width * 3));
    for y in 0..height {
        raw.push(0); // filter: none
        let start = y * width * 3;
        raw.extend_from_slice(&rgb[start..start + width * 3]);
    }
    let mut out = Vec::new();
    out.extend_from_slice(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]);
    let mut ihdr = Vec::with_capacity(13);
    ihdr.extend_from_slice(&(width as u32).to_be_bytes());
    ihdr.extend_from_slice(&(height as u32).to_be_bytes());
    ihdr.extend_from_slice(&[8, 2, 0, 0, 0]); // 8 bit, truecolor RGB, deflate, filter 0, no interlace
    chunk(&mut out, b"IHDR", &ihdr);
    chunk(&mut out, b"IDAT", &zlib_stored(&raw));
    chunk(&mut out, b"IEND", &[]);
    out
}

/// Vẽ cây ra PNG (tỉ lệ 1×).
pub fn render_png(nodes: &[Node], title: &str) -> Vec<u8> {
    render_png_scaled(nodes, title, 1)
}

/// Kích thước PNG theo tỉ lệ `scale` (pixel-art phóng to bằng nearest-neighbour).
pub fn png_dims(scale: usize) -> (usize, usize) {
    let k = scale.max(1);
    (WIDTH * k, HEIGHT * k)
}

/// Vẽ cây ra PNG phóng to `scale`× — ảnh 2× dễ đọc hơn khi dán vào báo cáo.
pub fn render_png_scaled(nodes: &[Node], title: &str, scale: usize) -> Vec<u8> {
    let k = scale.max(1);
    if k == 1 {
        return png_from_rgb(WIDTH, HEIGHT, &render_rgb(nodes, title));
    }
    let (w, h) = png_dims(k);
    let base = render_rgb(nodes, title);
    let mut big = vec![0u8; w * h * 3];
    for y in 0..h {
        let sy = y / k;
        for x in 0..w {
            let sx = x / k;
            let src = (sy * WIDTH + sx) * 3;
            let dst = (y * w + x) * 3;
            big[dst..dst + 3].copy_from_slice(&base[src..src + 3]);
        }
    }
    png_from_rgb(w, h, &big)
}

#[cfg(test)]
mod tests {
    use super::wrap;

    #[test]
    fn wrap_giu_hanh_vi_thuong() {
        assert_eq!(wrap("abcdef", 3, 10), vec!["abc", "def"]);
        assert_eq!(wrap("abcdef", 2, 2), vec!["ab", "cd"]);
        assert_eq!(wrap("a\n\nb", 5, 10), vec!["a", "", "b"]);
        assert_eq!(wrap("abc", 3, 10), vec!["abc"]);
    }

    #[test]
    fn wrap_chuoi_rong_la_rong() {
        assert!(wrap("", 5, 5).is_empty());
        assert!(wrap("", 0, 0).is_empty());
    }

    #[test]
    fn wrap_cols_0_kep_thanh_1_ky_tu_moi_dong() {
        assert_eq!(wrap("abc", 0, 10), vec!["a", "b", "c"]);
    }

    #[test]
    fn wrap_max_lines_0_la_rong() {
        assert!(wrap("abc", 5, 0).is_empty());
        assert!(wrap("", 5, 0).is_empty());
    }

    #[test]
    fn wrap_bo_cr_va_xu_ly_crlf() {
        assert_eq!(wrap("a\rb", 5, 5), vec!["ab"]);
        assert_eq!(wrap("abc\r\ndef", 5, 5), vec!["abc", "def"]);
        assert_eq!(wrap("\r\r", 5, 5), vec![""]);
    }
}
