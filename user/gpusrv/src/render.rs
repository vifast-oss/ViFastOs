// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-754`/`KT-757`** — renderer Semantic UI **trong guest** (lát G5 MVP one-shot): vẽ cây
//! `vifast_ui_proto::{Node, Role, Value}` thẳng vào framebuffer bằng `fill_rect` và `draw_text16`
//! (font 16×16 tiếng Việt + CJK của `vifast-virtio`, cùng đường `flush` với host `render_png.rs` —
//! một nguồn, `D2-110A`). Terminal byte thuần (`term.rs`) giữ font 8×8 riêng không đổi.
//!
//! # Vì sao không bê nguyên `render_png.rs` xuống
//!
//! Bản host cấp `Vec` canvas ~1,8 MB; heap guest chỉ có `BumpAlloc` 8 KiB không thu hồi, stack
//! U-mode 32 KiB phải chứa cây rất nhỏ (bài học `Term` ở `term.rs:28-40`). Module này vì thế:
//!
//! * tô **trực tiếp** lên slice framebuffer DMA của người gọi — không canvas trung gian;
//! * chỉ tiêu thụ `&[Node]` (dữ liệu thuần), không `Gateway`/`AppBackend`/`TreeStore` trong guest;
//! * mỗi chuỗi đi qua `draw_text16` vốn kiểm biên **fail-closed** (không kẹp thầm) — chuỗi vượt
//!   biên thì bỏ qua có giới hạn, không panic, không ghi tràn.
//!
//! Renderer *thường trú* hai chiều (nhận event sống từ host/shell, phím → `Action`) là
//! `DM-02`/`DM-04` (cần ô tiến trình + cap cho rig GPU ⇒ chạm `kernel/`/`spec/`) — cố ý
//! **không** nằm trong lát này (`D2-371`). Lát này chứng minh đúng một điều bằng pixel thật:
//! cây Semantic UI vẽ được trong guest bằng đúng font/flush đã đo trên QEMU.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use vifast_ui_proto::{Node, NodeId, Role, Value};
use vifast_virtio::gpu::{bgra, draw_text16, fill_rect, DrawError, Rect, GLYPH16_H, GLYPH16_W};

/// Màu nền toàn khung (khớp tông host `render_png::BG`).
pub const COLOR_BG: u32 = bgra(17, 21, 28);
/// Màu thân cửa sổ (khớp host `WIN`).
pub const COLOR_WIN: u32 = bgra(27, 34, 48);
/// Màu viền cửa sổ (khớp host `EDGE`).
pub const COLOR_EDGE: u32 = bgra(58, 74, 99);
/// Màu chữ tiêu đề/nhãn cửa sổ.
pub const COLOR_FG_TOP: u32 = bgra(255, 255, 255);
/// Màu chữ Terminal (khớp host `GREEN`).
pub const COLOR_FG_TERM: u32 = bgra(155, 228, 155);
/// Màu chữ nhãn cấu trúc (List đầu mục, Label/Button/TextField).
pub const COLOR_FG_MID: u32 = bgra(158, 203, 255);
/// Màu chữ ListItem (khớp host `YELLOW`).
pub const COLOR_FG_ITEM: u32 = bgra(230, 211, 138);

/// Hình học cửa sổ MVP: một cửa sổ duy nhất chiếm phần lớn khung 640×480 (đủ cho bằng chứng
/// pixel; đa cửa sổ chia cột là việc của renderer sống sau này).
pub const WIN_X: usize = 16;
pub const WIN_Y: usize = 28;
pub const WIN_W: usize = 608;
pub const WIN_H: usize = 428;

const PAD: usize = 8;
const HEADER: usize = 24;
/// Số dòng Terminal tối đa vẽ trong một khung (đủ cho `next_y` không cấp phát thừa).
const TERM_MAX_LINES: usize = 26;

/// Lỗi vẽ tường minh (không nuốt lặng): hình học đệm sai bị từ chối trước khi ghi byte nào.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RenderError {
    /// `stride` nhỏ hơn `width * 4` hoặc đệm ngắn hơn `stride * height`.
    BadGeometry,
    /// Lỗi nguyên ngữ vẽ bên dưới (vượt biên/wrapping) khi tô nền/viền bắt buộc.
    Draw(DrawError),
}

impl From<DrawError> for RenderError {
    fn from(e: DrawError) -> Self {
        RenderError::Draw(e)
    }
}

/// Kết quả một lần vẽ (để `gpu_qemu` in bằng chứng, không chép số đo viết tay).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RenderStats {
    /// Số cửa sổ đã vẽ (0 khi cây không có `Role::Window` — ca cây `ps` hiện nay).
    pub windows: usize,
    /// Số nút đã xét trong các cửa sổ đó.
    pub nodes_seen: usize,
}

/// Kiểm hình học trước khi ghi: `stride >= width*4` và đệm đủ `stride*height`.
fn check_geometry(
    fb_len: usize,
    width: usize,
    height: usize,
    stride: usize,
) -> Result<(), RenderError> {
    if stride < width.saturating_mul(4) {
        return Err(RenderError::BadGeometry);
    }
    let need = stride.checked_mul(height).ok_or(RenderError::BadGeometry)?;
    if fb_len < need {
        return Err(RenderError::BadGeometry);
    }
    Ok(())
}

/// Cắt chuỗi cho vừa bề ngang `max_chars` theo **ký tự** (font 16×16 vẽ mọi scalar có trong
/// bảng; ký tự lạ thành dấu `?`, không lệch cột).
fn clip(s: &str, max_chars: usize) -> String {
    s.chars().take(max_chars).collect()
}

/// Vẽ một chuỗi nếu khối chữ nằm trọn trong khung hình học đã kiểm; vượt biên ⇒ bỏ qua yên lặng
/// (đúng khuôn "cắt có giới hạn" của `draw_text16` fail-closed — không panic, không tràn).
#[allow(clippy::too_many_arguments)]
fn try_text(
    fb: &mut [u8],
    width: usize,
    height: usize,
    stride: usize,
    x: usize,
    y: usize,
    s: &str,
    fg: u32,
    bg: u32,
) {
    let _ = draw_text16(fb, width, height, stride, x, y, s, fg, bg);
}

fn value_text(v: &Value) -> String {
    match v {
        Value::Text(t) => t.clone(),
        Value::Int(i) => {
            let mut buf = String::new();
            let mut n = *i;
            if n == 0 {
                return String::from("0");
            }
            let neg = n < 0;
            let mut digits = String::new();
            while n != 0 {
                let d = (n % 10).unsigned_abs() as u8;
                digits.push((b'0' + d) as char);
                n /= 10;
            }
            if neg {
                buf.push('-');
            }
            buf.extend(digits.chars().rev());
            buf
        }
        Value::Bool(b) => String::from(if *b { "true" } else { "false" }),
        Value::None => String::new(),
    }
}

/// Bọc text thành tối đa `max_lines` dòng, mỗi dòng tối đa `cols` ký tự (thuần dữ liệu chuỗi,
/// không vẽ) — dùng chung cho đo chiều cao (`next_y`) và vẽ để hai đường không lệch nhau.
fn wrap(text: &str, cols: usize, max_lines: usize) -> Vec<String> {
    let mut out = Vec::new();
    if cols == 0 || max_lines == 0 {
        return out;
    }
    for raw in text.lines() {
        let mut cur = String::new();
        for ch in raw.chars() {
            if ch == '\r' {
                continue;
            }
            if cur.chars().count() >= cols {
                out.push(core::mem::take(&mut cur));
                if out.len() >= max_lines {
                    return out;
                }
            }
            cur.push(ch);
        }
        out.push(cur);
        if out.len() >= max_lines {
            return out;
        }
    }
    if out.is_empty() {
        out.push(String::new());
    }
    out
}

fn find(nodes: &[Node], id: NodeId) -> Option<&Node> {
    nodes.iter().find(|n| n.id == id)
}

/// Chiều cao (pixel) một nút + con cháu nó chiếm, theo cùng luật với [`draw_node`].
fn next_y(nodes: &[Node], node: &Node, y: usize, text_w: usize, bottom: usize) -> usize {
    match node.role {
        Role::Terminal => {
            y + (wrap(&value_text(&node.value), text_w, TERM_MAX_LINES).len() + 1) * GLYPH16_H
        }
        Role::List => {
            let mut yy = y + GLYPH16_H;
            for cid in &node.children {
                if let Some(c) = find(nodes, *cid) {
                    yy = next_y(nodes, c, yy, text_w, bottom);
                }
            }
            yy.min(bottom.saturating_add(GLYPH16_H))
        }
        _ => y + GLYPH16_H,
    }
}

/// Vẽ một nút (và đệ quy con của `List`) tại `(x, y)` trong khung `bottom` (pixel, không vẽ quá).
#[allow(clippy::too_many_arguments)]
fn draw_node(
    fb: &mut [u8],
    width: usize,
    height: usize,
    stride: usize,
    nodes: &[Node],
    node: &Node,
    x: usize,
    y: usize,
    text_w: usize,
    bottom: usize,
) -> usize {
    let clipped = y + GLYPH16_H > bottom;
    match node.role {
        Role::Terminal => {
            let mut yy = y;
            for line in wrap(&value_text(&node.value), text_w, TERM_MAX_LINES) {
                if yy + GLYPH16_H > bottom {
                    break;
                }
                try_text(
                    fb,
                    width,
                    height,
                    stride,
                    x,
                    yy,
                    &line,
                    COLOR_FG_TERM,
                    COLOR_WIN,
                );
                yy += GLYPH16_H;
            }
            yy
        }
        Role::List => {
            if clipped {
                return y;
            }
            let head = clip(
                &format!("[] {}", node.label.clone().unwrap_or_default()),
                text_w,
            );
            try_text(
                fb,
                width,
                height,
                stride,
                x,
                y,
                &head,
                COLOR_FG_MID,
                COLOR_WIN,
            );
            let mut yy = y + GLYPH16_H;
            // **`KT-778`** — con thụt vào **một glyph** (`x + GLYPH16_W`), nên bề ngang phải bớt đúng
            // một glyph. Trước bản vá con vẫn nhận `text_w` của cả cửa sổ ⇒ chuỗi dài nhất kết thúc
            // ở `x + GLYPH16_W + text_w*16` = 632 px trong khi viền phải ở `win_x + WIN_W - 1` = 623:
            // **đè viền + tràn ra ngoài cửa sổ**, im lặng (ca `list_con_khong_tran_ra_ngoai_cua_so`).
            let child_w = text_w.saturating_sub(1);
            for cid in &node.children {
                if let Some(c) = find(nodes, *cid) {
                    yy = draw_node(
                        fb,
                        width,
                        height,
                        stride,
                        nodes,
                        c,
                        x + GLYPH16_W,
                        yy,
                        child_w,
                        bottom,
                    );
                }
            }
            yy
        }
        Role::ListItem => {
            if !clipped {
                let label = node.label.clone().unwrap_or_default();
                let val = match &node.value {
                    Value::Text(t) if !t.is_empty() => format!(" ({t})"),
                    Value::Int(i) => format!(" ({i})"),
                    _ => String::new(),
                };
                let text = clip(&format!("- {label}{val}"), text_w);
                try_text(
                    fb,
                    width,
                    height,
                    stride,
                    x,
                    y,
                    &text,
                    COLOR_FG_ITEM,
                    COLOR_WIN,
                );
            }
            y + GLYPH16_H
        }
        Role::Label | Role::TextField | Role::Button | Role::Group | Role::Unknown(_) => {
            if !clipped {
                let label = node.label.clone().unwrap_or_default();
                let val = value_text(&node.value);
                let text = if val.is_empty() {
                    clip(&label, text_w)
                } else {
                    clip(&format!("{label}: {val}"), text_w)
                };
                try_text(
                    fb,
                    width,
                    height,
                    stride,
                    x,
                    y,
                    &text,
                    COLOR_FG_MID,
                    COLOR_WIN,
                );
            }
            y + GLYPH16_H
        }
        Role::Root | Role::Window => y,
    }
}

/// Cây Semantic UI mẫu cho bằng chứng one-shot trong guest (`KT-754`): đúng hình dạng
/// `DemoWorkspace` phía host (Root → Window("Terminal") → Terminal + List("Files") → ListItem).
/// Cây rất nhỏ có chủ ý — heap guest là `BumpAlloc` 8 KiB không thu hồi; đủ cho bằng chứng pixel.
pub fn demo_tree() -> Vec<Node> {
    fn mk(id: u32, parent: Option<u32>, role: Role, label: Option<&str>, value: Value) -> Node {
        let mut n = Node::new(id, parent, role);
        n.label = label.map(String::from);
        n.value = value;
        n
    }
    let mut root = mk(1, None, Role::Root, None, Value::None);
    root.children = alloc::vec![2];
    let mut win = mk(2, Some(1), Role::Window, Some("Terminal"), Value::None);
    win.children = alloc::vec![3, 4];
    let mut list = mk(4, Some(2), Role::List, Some("Files"), Value::None);
    list.children = alloc::vec![5];
    alloc::vec![
        root,
        win,
        mk(
            3,
            Some(2),
            Role::Terminal,
            None,
            Value::Text(String::from("hello from guest ui")),
        ),
        list,
        mk(
            5,
            Some(4),
            Role::ListItem,
            Some("a.txt"),
            Value::Text(String::from("3 B"))
        ),
    ]
}

/// Cây Semantic UI **tiếng Việt + CJK** cho ca QEMU (`KT-760`): cùng hình dạng [`demo_tree`]
/// nhưng nhãn/giá trị mang dấu thật và chữ Hán — bằng chứng pixel rằng font 16×16 (`KT-757`)
/// vẽ được tiếng Việt **trong guest**, không chỉ trên host test.
///
/// Vẫn rất nhỏ (5 nút) vì heap guest là `BumpAlloc` 8 KiB không thu hồi.
pub fn demo_tree_vi() -> Vec<Node> {
    fn mk(id: u32, parent: Option<u32>, role: Role, label: Option<&str>, value: Value) -> Node {
        let mut n = Node::new(id, parent, role);
        n.label = label.map(String::from);
        n.value = value;
        n
    }
    let mut root = mk(1, None, Role::Root, None, Value::None);
    root.children = alloc::vec![2];
    let mut win = mk(2, Some(1), Role::Window, Some("Tiến trình"), Value::None);
    win.children = alloc::vec![3, 4];
    let mut list = mk(4, Some(2), Role::List, Some("Tệp trên guest"), Value::None);
    list.children = alloc::vec![5];
    alloc::vec![
        root,
        win,
        mk(
            3,
            Some(2),
            Role::Terminal,
            None,
            Value::Text(String::from("Đắk Lắk — Đà Nẵng 中文")),
        ),
        list,
        mk(
            5,
            Some(4),
            Role::ListItem,
            Some("hồ sơ.txt"),
            Value::Text(String::from("3 B")),
        ),
    ]
}

/// Vẽ toàn bộ cây lên **một** cửa sổ 640×480 (tô nền, tiêu đề, khung cửa sổ đầu tiên trong cây
/// theo thứ tự mảng, rồi các con của nó) — tô thẳng vào `fb`, không cấp canvas trung gian.
///
/// Cây không có `Window` (như Snapshot `ps` hiện nay của shell) ⇒ nền + tiêu đề vẫn vẽ,
/// `windows=0` trả về tường minh thay vì màn hình trống lặng.
pub fn render_tree(
    fb: &mut [u8],
    width: usize,
    height: usize,
    stride: usize,
    nodes: &[Node],
    title: &str,
) -> Result<RenderStats, RenderError> {
    check_geometry(fb.len(), width, height, stride)?;
    // Nền toàn khung + thanh tiêu đề (bắt buộc thành công; lỗi nguyên ngữ ở đây là lỗi thật).
    fill_rect(
        fb,
        width,
        height,
        stride,
        Rect::new(0, 0, width as u32, height as u32),
        COLOR_BG,
    )?;
    try_text(
        fb,
        width,
        height,
        stride,
        PAD,
        4,
        title,
        COLOR_FG_TOP,
        COLOR_BG,
    );

    let Some(win) = nodes.iter().find(|n| n.role == Role::Window) else {
        return Ok(RenderStats {
            windows: 0,
            nodes_seen: 0,
        });
    };
    let win_x = WIN_X.min(width);
    let win_y = WIN_Y.min(height);
    let win_w = WIN_W.min(width.saturating_sub(win_x));
    let win_h = WIN_H.min(height.saturating_sub(win_y));
    if win_w == 0 || win_h == 0 {
        return Ok(RenderStats {
            windows: 0,
            nodes_seen: 0,
        });
    }
    fill_rect(
        fb,
        width,
        height,
        stride,
        Rect::new(win_x as u32, win_y as u32, win_w as u32, win_h as u32),
        COLOR_WIN,
    )?;
    // Viền 1px quanh cửa sổ bằng bốn `fill_rect` (không helper outline riêng ở guest).
    let edge = |fb: &mut [u8], x: usize, y: usize, w: usize, h: usize| -> Result<(), RenderError> {
        fill_rect(
            fb,
            width,
            height,
            stride,
            Rect::new(x as u32, y as u32, w as u32, h as u32),
            COLOR_EDGE,
        )?;
        Ok(())
    };
    edge(fb, win_x, win_y, win_w, 1)?;
    edge(fb, win_x, win_y + win_h - 1, win_w, 1)?;
    edge(fb, win_x, win_y, 1, win_h)?;
    edge(fb, win_x + win_w - 1, win_y, 1, win_h)?;

    // **`KT-778`** — nhãn phải **cắt** theo bề ngang cửa sổ. `draw_text16` kiểm biên **fail-closed**
    // (từ chối cả khối khi vượt), còn `try_text` nuốt lỗi, nên nhãn dài từng làm tiêu đề **biến mất
    // hoàn toàn** mà không lỗi, không log (ca `nhan_window_dai_van_hien_trong_cua_so`).
    let label = win.label.clone().unwrap_or_else(|| String::from("Window"));
    let title_w = win_w.saturating_sub(PAD * 2) / GLYPH16_W;
    let label = clip(&label, title_w);
    try_text(
        fb,
        width,
        height,
        stride,
        win_x + PAD,
        win_y + 4,
        &label,
        COLOR_FG_TOP,
        COLOR_WIN,
    );

    let text_w = win_w.saturating_sub(PAD * 2) / GLYPH16_W;
    let bottom = win_y + win_h - 4;
    let mut y = win_y + HEADER;
    let mut seen = 0usize;
    for cid in &win.children {
        let Some(child) = find(nodes, *cid) else {
            continue;
        };
        seen += 1;
        y = draw_node(
            fb,
            width,
            height,
            stride,
            nodes,
            child,
            win_x + PAD,
            y,
            text_w,
            bottom,
        );
        let _ = next_y(nodes, child, y, text_w, bottom);
    }
    Ok(RenderStats {
        windows: 1,
        nodes_seen: seen,
    })
}
