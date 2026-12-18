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
//! `DM-02`/`DM-04` (cần ô tiến trình + cap cho rig GPU ⇒ chạm `kernel/`/`spec/`).
//! **`KT-830`** nâng module này thành renderer desktop thường trú **đa panel**
//! ([`render_desktop`]: status bar + Terminal/Files/Processes + focus + Confirm nổi +
//! dirty-rect theo panel + [`DesktopState`] phím→hành động); [`render_tree`] one-shot ở
//! trên giữ nguyên cho bằng chứng pixel `KT-754`/`KT-757`.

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
/// Màu viền **đang focus** + viền dialog Confirm (`KT-830`): vàng nổi trên tông khung.
pub const COLOR_FOCUS: u32 = bgra(255, 213, 74);
/// Màu nền status bar dưới cùng (`KT-830`).
pub const COLOR_STATUS_BG: u32 = bgra(21, 27, 38);

/// Số panel desktop (`KT-830`): Terminal / Files / Processes — ba cửa sổ đầu tiên của cây
/// theo thứ tự mảng lần lượt chiếm ba panel này.
pub const PANEL_COUNT: usize = 3;
/// Panel terminal (trái-trên).
pub const PANEL_TERMINAL: usize = 0;
/// Panel tệp (phải-trên).
pub const PANEL_FILES: usize = 1;
/// Panel tiến trình (dưới, chạyfull bề ngang nội dung).
pub const PANEL_PROCESSES: usize = 2;
/// Chiều cao thanh tiêu đề trên cùng (px).
pub const TITLE_H: usize = 24;
/// Chiều cao status bar dưới cùng (px).
pub const STATUS_H: usize = 24;

/// Tên panel theo chỉ số — `Unknown` ngoài 0..3 (không panic).
pub fn panel_name(panel: usize) -> &'static str {
    match panel {
        PANEL_TERMINAL => "Terminal",
        PANEL_FILES => "Files",
        PANEL_PROCESSES => "Processes",
        _ => "Unknown",
    }
}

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
    selected: Option<NodeId>,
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
                        selected,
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
                // **`KT-830`** — mục đang chọn trong panel focus nổi nền viền (chỉ khi
                // `selected` khớp id này); đường cũ (`None`) giữ pixel nguyên văn.
                let (fg, bg) = if selected == Some(node.id) {
                    (COLOR_FG_TOP, COLOR_EDGE)
                } else {
                    (COLOR_FG_ITEM, COLOR_WIN)
                };
                try_text(fb, width, height, stride, x, y, &text, fg, bg);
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
    // **`KT-830`** — thân cửa sổ dùng chung [`draw_window`] với renderer desktop đa panel;
    // cờ `focused=false`/`selected=None` giữ pixel đúng nguyên văn của `KT-754`/`KT-778`.
    let rect = Rect::new(win_x as u32, win_y as u32, win_w as u32, win_h as u32);
    let seen = draw_window(fb, width, height, stride, nodes, win, rect, false, None)?;
    Ok(RenderStats {
        windows: 1,
        nodes_seen: seen,
    })
}

/// Viền một hình chữ nhật bằng bốn `fill_rect` (không helper outline riêng ở guest).
fn draw_border(
    fb: &mut [u8],
    width: usize,
    height: usize,
    stride: usize,
    rect: Rect,
    color: u32,
    thick: u32,
) -> Result<(), RenderError> {
    if rect.is_empty() {
        return Ok(());
    }
    let t = thick.max(1).min(rect.width).min(rect.height);
    fill_rect(
        fb,
        width,
        height,
        stride,
        Rect::new(rect.x, rect.y, rect.width, t),
        color,
    )?;
    fill_rect(
        fb,
        width,
        height,
        stride,
        Rect::new(rect.x, rect.bottom() - t, rect.width, t),
        color,
    )?;
    fill_rect(
        fb,
        width,
        height,
        stride,
        Rect::new(rect.x, rect.y, t, rect.height),
        color,
    )?;
    fill_rect(
        fb,
        width,
        height,
        stride,
        Rect::new(rect.right() - t, rect.y, t, rect.height),
        color,
    )?;
    Ok(())
}

/// Vẽ một cửa sổ vào `rect` (nền + viền + nhãn cắt theo bề ngang + con đã thu hẹp đệ quy).
/// `focused` ⇒ viền [`COLOR_FOCUS`] dày 2 px; `selected` khớp id nút con ⇒ nút đó nổi nền
/// viền. Trả số nút con trực tiếp đã xét (khớp nghĩa cũ của `RenderStats.nodes_seen`).
fn draw_window(
    fb: &mut [u8],
    width: usize,
    height: usize,
    stride: usize,
    nodes: &[Node],
    win: &Node,
    rect: Rect,
    focused: bool,
    selected: Option<NodeId>,
) -> Result<usize, RenderError> {
    let (x, y, w, h) = (
        rect.x as usize,
        rect.y as usize,
        rect.width as usize,
        rect.height as usize,
    );
    fill_rect(fb, width, height, stride, rect, COLOR_WIN)?;
    let (border_color, border_thick) = if focused {
        (COLOR_FOCUS, 2)
    } else {
        (COLOR_EDGE, 1)
    };
    draw_border(fb, width, height, stride, rect, border_color, border_thick)?;

    // **`KT-778`** (giữ nguyên cho cả hai đường vẽ) — nhãn phải **cắt** theo bề ngang cửa sổ:
    // chuỗi dài từng biến mất lặng vì `draw_text16` kiểm biên fail-closed.
    let label = win.label.clone().unwrap_or_else(|| String::from("Window"));
    let title_w = w.saturating_sub(PAD * 2) / GLYPH16_W;
    let label = clip(&label, title_w);
    try_text(
        fb,
        width,
        height,
        stride,
        x + PAD,
        y + 4,
        &label,
        COLOR_FG_TOP,
        COLOR_WIN,
    );

    let text_w = w.saturating_sub(PAD * 2) / GLYPH16_W;
    let bottom = y + h.saturating_sub(4);
    let mut yy = y + HEADER;
    let mut seen = 0usize;
    for cid in &win.children {
        let Some(child) = find(nodes, *cid) else {
            continue;
        };
        seen += 1;
        yy = draw_node(
            fb,
            width,
            height,
            stride,
            nodes,
            child,
            x + PAD,
            yy,
            text_w,
            bottom,
            selected,
        );
        let _ = next_y(nodes, child, yy, text_w, bottom);
    }
    Ok(seen)
}

// ============================================================================ KT-830: desktop

/// Kết quả một lần [`render_desktop`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DesktopStats {
    /// Số cửa sổ đã vẽ (tối đa [`PANEL_COUNT`] — cửa sổ thừa bị bỏ qua tường minh).
    pub windows: usize,
    /// Số panel đã vẽ khung (3 khi khung đủ lớn, kể cả panel trống không có cửa sổ).
    pub panels: usize,
    /// Tổng nút con đã xét trong các cửa sổ đã vẽ.
    pub nodes_seen: usize,
    /// Dirty-rect của toàn lần vẽ (hợp của tiêu đề + panel + status bar + Confirm nếu có).
    /// Đường **hẹp** khi chỉ đổi focus: [`focus_change_rects`] (caller flush đúng hai panel).
    pub dirty: Rect,
    /// Dialog Confirm có đang nổi không.
    pub confirm: bool,
}

/// Hình học ba panel cho khung `width`×`height`: Terminal trái-trên (60%×60% nội dung),
/// Files phải-trên, Processes dưới chạy full bề ngang nội dung; lề 8 px, khe 8 px, chừa
/// thanh tiêu đề trên (24 px) và status bar dưới (24 px). Tại 640×480 cho ba rect rời nhau
/// hoàn toàn nằm trong khung (ca `kt830_panels_disjoint_inside_and_all_drawn`).
pub fn panel_rects(width: usize, height: usize) -> [Rect; PANEL_COUNT] {
    let (w, h) = (width as u32, height as u32);
    let margin = 8u32;
    let gap = 8u32;
    let content_x = margin.min(w);
    let content_y = (TITLE_H as u32 + margin).min(h);
    let content_w = w.saturating_sub(margin * 2);
    let content_bottom = h.saturating_sub(STATUS_H as u32 + margin);
    let content_h = content_bottom.saturating_sub(content_y);
    let top_h = content_h * 3 / 5;
    let bottom_h = content_h.saturating_sub(top_h + gap);
    let inner_w = content_w.saturating_sub(gap);
    let left_w = inner_w * 3 / 5;
    let right_w = inner_w.saturating_sub(left_w);
    [
        Rect::new(content_x, content_y, left_w, top_h),
        Rect::new(content_x + left_w + gap, content_y, right_w, top_h),
        Rect::new(content_x, content_y + top_h + gap, content_w, bottom_h),
    ]
}

/// Status bar dưới cùng (chạy full bề ngang trừ lề).
fn status_rect(width: usize, height: usize) -> Rect {
    Rect::new(
        8.min(width as u32),
        (height as u32).saturating_sub(STATUS_H as u32),
        (width as u32).saturating_sub(16),
        (STATUS_H as u32).min(height as u32),
    )
}

/// Dirty-rect **hẹp** khi focus đổi `from -> to`: hai panel liên quan (caller chỉ flush
/// đúng hai rect này thay vì toàn khung). Chỉ số ngoài 0..3 được rút gọn modulo panel.
pub fn focus_change_rects(width: usize, height: usize, from: usize, to: usize) -> [Rect; 2] {
    let panels = panel_rects(width, height);
    [panels[from % PANEL_COUNT], panels[to % PANEL_COUNT]]
}

fn rect_union(a: Rect, b: Rect) -> Rect {
    if a.is_empty() {
        return b;
    }
    if b.is_empty() {
        return a;
    }
    let x = a.x.min(b.x);
    let y = a.y.min(b.y);
    Rect::new(
        x,
        y,
        a.right().max(b.right()) - x,
        a.bottom().max(b.bottom()) - y,
    )
}

/// Các cửa sổ của cây theo thứ tự mảng (panel 0/1/2 lần lượt là phần tử 0/1/2).
fn window_panels(nodes: &[Node]) -> Vec<&Node> {
    nodes.iter().filter(|n| n.role == Role::Window).collect()
}

/// Id các mục **chọn được** trong panel `panel`: con `ListItem`/`Button` trực tiếp của cửa
/// sổ, hoặc con của `List` con của cửa sổ (đúng hình Files/Processes). Panel Terminal
/// (con là nút `Terminal`) ⇒ rỗng — phím Enter ở đó đi tiếp xuống shell.
fn panel_item_ids(nodes: &[Node], panel: usize) -> Vec<NodeId> {
    let windows = window_panels(nodes);
    let Some(win) = windows.get(panel) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for cid in &win.children {
        let Some(child) = find(nodes, *cid) else {
            continue;
        };
        match child.role {
            Role::List => {
                for gid in &child.children {
                    if let Some(g) = find(nodes, *gid) {
                        if g.role == Role::ListItem || g.role == Role::Button {
                            out.push(g.id);
                        }
                    }
                }
            }
            Role::ListItem | Role::Button => out.push(child.id),
            _ => {}
        }
    }
    out
}

/// Phím điều hướng/ca của desktop thuần hoá từ mọi nguồn phím (chuột/Alt/Ctrl rơi ra None).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UiKey {
    /// Chuyển panel focus vòng tròn.
    Tab,
    /// Mở Confirm (hoặc chấp nhận khi dialog đang mở).
    Enter,
    /// Huỷ Confirm đang mở.
    Esc,
    /// Lên một mục trong panel đang focus.
    Up,
    /// Xuống một mục trong panel đang focus.
    Down,
    /// **`KT-842`** — `Alt+C`: copy (Editor: buffer; Files: tên tệp đang chọn).
    Copy,
    /// **`KT-842`** — `Alt+V`: paste clipboard vào Editor.
    Paste,
    /// **`KT-842`** — `Ctrl+S`/`Alt+S`: lưu tệp Editor.
    Save,
    /// **`KT-842`** — `Alt+E`: mở tệp đang chọn trong panel Files vào Editor.
    Edit,
}

/// Ánh xạ **chuỗi byte terminal** (đường `TermIn` của termsrv desktop: Tab=`\t`, mũi tên
/// = escape sequence, Enter=`\n`/`\r`, Esc=`0x1b` đơn) sang [`UiKey`]; còn lại `None`.
/// So khớp **toàn bộ** chuỗi — byte lẻ gộp nhiều sự kiện không khớp và đi tiếp xuống shell.
pub fn ui_key_from_bytes(bytes: &[u8]) -> Option<UiKey> {
    match bytes {
        [b'\t'] => Some(UiKey::Tab),
        [b'\n'] | [b'\r'] => Some(UiKey::Enter),
        [0x1b] => Some(UiKey::Esc),
        [0x1b, b'[', b'A'] => Some(UiKey::Up),
        [0x1b, b'[', b'B'] => Some(UiKey::Down),
        // **`KT-842`** — `TermIn` sinh `ESC + ký tự` cho Alt+chữ (`KT-842` thêm Alt vào
        // `TermIn`); Ctrl+S là byte điều khiển ASCII `0x13` (S = 0x53 & 0x1f).
        [0x13] => Some(UiKey::Save),
        [0x1b, b'c'] => Some(UiKey::Copy),
        [0x1b, b'v'] => Some(UiKey::Paste),
        [0x1b, b'e'] => Some(UiKey::Edit),
        [0x1b, b's'] => Some(UiKey::Save),
        _ => None,
    }
}

/// Hành động tường minh sau một lần [`DesktopState::on_key`] — caller (termsrv) in_log
/// nguyên văn để harness đối chiếu, không suy từ pixel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UiAction {
    /// Focus đổi panel.
    FocusChanged { from: usize, to: usize },
    /// Mục chọn trong panel đổi.
    SelectionChanged { panel: usize, index: usize },
    /// Enter mở Confirm cho mục đã chọn.
    ConfirmOpened { panel: usize, index: usize },
    /// Enter chấp nhận Confirm đang mở.
    ConfirmAccepted { panel: usize, index: usize },
    /// Esc huỷ Confirm đang mở.
    ConfirmCancelled { panel: usize, index: usize },
}

impl UiAction {
    /// Bộ ba log thống nhất `(tên sự kiện, panel, index)` cho caller in một dòng
    /// `# desktop: <event> panel=<tên> index=<n>` (khuôn `KT-830` cho termsrv).
    pub const fn log_fields(&self) -> (&'static str, usize, usize) {
        match self {
            UiAction::FocusChanged { to, .. } => ("focus", *to, 0),
            UiAction::SelectionChanged { panel, index } => ("select", *panel, *index),
            UiAction::ConfirmOpened { panel, index } => ("confirm=open", *panel, *index),
            UiAction::ConfirmAccepted { panel, index } => ("confirm=ok", *panel, *index),
            UiAction::ConfirmCancelled { panel, index } => ("confirm=cancel", *panel, *index),
        }
    }
}

impl Default for DesktopState {
    fn default() -> Self {
        Self::new()
    }
}

/// **`KT-842`** — khung nhìn Editor **mượn** từ `GuestDesktop` (0 cấp phát): tên tệp, nội
/// dung buffer cố định, cờ dirty và chuỗi trạng thái ngắn (`saved`/`full`/`truncated`/…).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EditorPane<'a> {
    /// Tên tệp đang sửa (≤ 24 byte).
    pub path: &'a str,
    /// Nội dung Editor (≤ `EDITOR_MAX` byte, UTF-8 hợp lệ).
    pub text: &'a str,
    /// Có thay đổi chưa lưu.
    pub dirty: bool,
    /// Trạng thái ngắn hiển thị ở status bar.
    pub status: &'a str,
}

/// Dialog Confirm đang nổi: thuộc panel/index nào (nhãn mục tra từ cây khi vẽ).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ConfirmState {
    /// Panel chứa mục bị hỏi.
    pub panel: usize,
    /// Chỉ số mục trong danh sách chọn được của panel.
    pub index: usize,
}

/// Trạng thái desktop **thường trú** (`KT-830`): panel focus, mục chọn từng panel, dialog
/// Confirm. Thuần dữ liệu (Copy, không cấp phát) để tiến trình thường trú giữ nguyên vòng
/// đời — số mục từng panel do caller truyền vào [`DesktopState::on_key`] (từ cây thật
/// hoặc hằng panel mẫu của rig), máy trạng thái tự bão hoà ở biên danh sách.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DesktopState {
    /// Panel đang focus (0..3).
    pub focus: usize,
    /// Mục chọn hiện tại của từng panel (chỉ số vào danh sách chọn được).
    pub selected: [usize; PANEL_COUNT],
    /// Dialog Confirm đang nổi, nếu có (modal: phím khác Enter/Esc bị nuốt).
    pub confirm: Option<ConfirmState>,
    /// **`KT-840`** — vị trí con trỏ (pixel `(x, y)`) khi có thiết bị trỏ; `None` = không vẽ
    /// (pixel giữ nguyên văn đường `KT-830` cũ). Caller đặt từ event tablet (`PointerState`).
    pub pointer: Option<(u16, u16)>,
}

impl DesktopState {
    /// Focus ở Terminal, chưa chọn gì, không dialog.
    pub const fn new() -> Self {
        Self {
            focus: PANEL_TERMINAL,
            selected: [0; PANEL_COUNT],
            confirm: None,
            pointer: None,
        }
    }

    /// Thi hành một phím; `counts[p]` = số mục chọn được của panel `p` hiện tại.
    /// Trả `None` khi phím không đổi trạng thái (đã ở biên, Esc không dialog, panel rỗng,
    /// hoặc dialog modal nuốt phím khác) — caller quyết định có chuyển phím xuống shell
    /// hay không dựa trên [`UiKey`] + ngữ cảnh của chính nó.
    pub fn on_key(&mut self, key: UiKey, counts: [usize; PANEL_COUNT]) -> Option<UiAction> {
        if self.focus >= PANEL_COUNT {
            self.focus = 0;
        }
        for slot in self.selected.iter_mut().zip(counts.iter()) {
            if *slot.1 == 0 {
                *slot.0 = 0;
            } else if *slot.0 >= *slot.1 {
                *slot.0 = *slot.1 - 1;
            }
        }
        if let Some(c) = self.confirm {
            return match key {
                UiKey::Enter => {
                    self.confirm = None;
                    Some(UiAction::ConfirmAccepted {
                        panel: c.panel,
                        index: c.index,
                    })
                }
                UiKey::Esc => {
                    self.confirm = None;
                    Some(UiAction::ConfirmCancelled {
                        panel: c.panel,
                        index: c.index,
                    })
                }
                _ => None,
            };
        }
        match key {
            UiKey::Tab => {
                let from = self.focus;
                self.focus = (from + 1) % PANEL_COUNT;
                Some(UiAction::FocusChanged {
                    from,
                    to: self.focus,
                })
            }
            UiKey::Up => {
                let panel = self.focus;
                if counts[panel] == 0 || self.selected[panel] == 0 {
                    None
                } else {
                    self.selected[panel] -= 1;
                    Some(UiAction::SelectionChanged {
                        panel,
                        index: self.selected[panel],
                    })
                }
            }
            UiKey::Down => {
                let panel = self.focus;
                if counts[panel] == 0 || self.selected[panel] + 1 >= counts[panel] {
                    None
                } else {
                    self.selected[panel] += 1;
                    Some(UiAction::SelectionChanged {
                        panel,
                        index: self.selected[panel],
                    })
                }
            }
            UiKey::Enter => {
                let panel = self.focus;
                if counts[panel] == 0 {
                    None
                } else {
                    let index = self.selected[panel];
                    self.confirm = Some(ConfirmState { panel, index });
                    Some(UiAction::ConfirmOpened { panel, index })
                }
            }
            // **`KT-842`** — Copy/Paste/Save/Edit do `termsrv` xử lý trên Editor/clipboard
            // (máy trạng thái focus/selection không giữ nội dung); ở đây là no-op.
            UiKey::Esc | UiKey::Copy | UiKey::Paste | UiKey::Save | UiKey::Edit => None,
        }
    }
}

/// Vẽ dialog Confirm căn giữa khung (360×112, thu nhỏ theo khung nhỏ hơn): viền focus,
/// nhãn mục bị hỏi tra từ cây, chân phím Enter/Esc.
fn draw_confirm(
    fb: &mut [u8],
    width: usize,
    height: usize,
    stride: usize,
    nodes: &[Node],
    confirm: ConfirmState,
) -> Result<Rect, RenderError> {
    let dw = (360u32).min((width as u32).saturating_sub(32));
    let dh = (112u32).min((height as u32).saturating_sub(32));
    if dw == 0 || dh == 0 {
        return Ok(Rect::new(0, 0, 0, 0));
    }
    let x = ((width as u32) - dw) / 2;
    let y = ((height as u32) - dh) / 2;
    let rect = Rect::new(x, y, dw, dh);
    fill_rect(fb, width, height, stride, rect, COLOR_WIN)?;
    draw_border(fb, width, height, stride, rect, COLOR_FOCUS, 2)?;
    let inner_w = (dw as usize).saturating_sub(PAD * 2) / GLYPH16_W;
    try_text(
        fb,
        width,
        height,
        stride,
        x as usize + PAD,
        y as usize + 8,
        "Confirm",
        COLOR_FG_TOP,
        COLOR_WIN,
    );
    let item_label = panel_item_ids(nodes, confirm.panel)
        .get(confirm.index)
        .and_then(|id| find(nodes, *id))
        .and_then(|n| n.label.clone())
        .unwrap_or_else(|| String::from("item"));
    let body = clip(
        &format!("{}: {}", panel_name(confirm.panel), item_label),
        inner_w,
    );
    try_text(
        fb,
        width,
        height,
        stride,
        x as usize + PAD,
        y as usize + 8 + 24,
        &body,
        COLOR_FG_MID,
        COLOR_WIN,
    );
    try_text(
        fb,
        width,
        height,
        stride,
        x as usize + PAD,
        y as usize + 8 + 48,
        "Enter=OK Esc=Cancel",
        COLOR_FG_TERM,
        COLOR_WIN,
    );
    Ok(rect)
}

/// Số dòng [`for_each_wrapped`] sẽ phát cho `text` (0 cấp phát) — để vẽ **cửa sổ cuối**
/// (dòng mới gõ luôn nhìn thấy) trong panel Editor nhỏ.
fn wrapped_line_count(text: &str, cols: usize) -> usize {
    if cols == 0 {
        return 0;
    }
    let mut lines = 0usize;
    for_each_wrapped(text, cols, usize::MAX, |_| lines += 1);
    lines
}

/// Vẽ nội dung Editor trong panel Files (`KT-842`) — bản cấp phát (tham chiếu pixel).
#[allow(clippy::too_many_arguments)]
fn draw_editor(
    fb: &mut [u8],
    width: usize,
    height: usize,
    stride: usize,
    rect: Rect,
    focused: bool,
    editor: &EditorPane<'_>,
) -> Result<usize, RenderError> {
    let (x, y, w, h) = (
        rect.x as usize,
        rect.y as usize,
        rect.width as usize,
        rect.height as usize,
    );
    fill_rect(fb, width, height, stride, rect, COLOR_WIN)?;
    let (border_color, border_thick) = if focused {
        (COLOR_FOCUS, 2)
    } else {
        (COLOR_EDGE, 1)
    };
    draw_border(fb, width, height, stride, rect, border_color, border_thick)?;
    try_text(
        fb,
        width,
        height,
        stride,
        x + PAD,
        y + 4,
        "Edit",
        COLOR_FG_TOP,
        COLOR_WIN,
    );
    let text_w = w.saturating_sub(PAD * 2) / GLYPH16_W;
    let bottom = y + h.saturating_sub(4);
    let start = y + HEADER;
    let max_lines = if bottom > start {
        (bottom - start) / GLYPH16_H
    } else {
        0
    };
    if text_w > 0 && max_lines > 0 {
        let total = wrapped_line_count(editor.text, text_w);
        let skip = total.saturating_sub(max_lines);
        let mut index = 0usize;
        let mut yy = start;
        for_each_wrapped(editor.text, text_w, total.max(1), |line| {
            if index >= skip && yy + GLYPH16_H <= bottom {
                try_text(
                    fb,
                    width,
                    height,
                    stride,
                    x + PAD,
                    yy,
                    line,
                    COLOR_FG_TERM,
                    COLOR_WIN,
                );
                yy += GLYPH16_H;
            }
            index += 1;
        });
    }
    Ok(0)
}

/// Vẽ **desktop đa panel** (`KT-830`): nền + thanh tiêu đề + ba panel Terminal/Files/
/// Processes (cửa sổ thứ 0/1/2 của cây; panel trống vẫn vẽ khung + tên) + status bar;
/// dialog Confirm nổi trên cùng khi [`DesktopState`] có. Panel focus có viền vàng, mục
/// chọn của từng panel nổi nền. Cây không cửa sổ ⇒ vẫn vẽ khung panel + status bar và
/// trả `windows=0` tường minh (không màn hình trống lặng).
///
/// **`KT-842`** — `editor = Some` ⇒ panel Files vẽ **Editor** (tiêu đề `Edit`, nội dung text
/// cuộn tới dòng cuối, status bar `edit <tệp> <dirty?> <trạng thái>`) thay danh sách tệp;
/// cùng pixel với [`render_desktop_static`] (host test so từng byte).
#[allow(clippy::too_many_arguments)]
pub fn render_desktop(
    fb: &mut [u8],
    width: usize,
    height: usize,
    stride: usize,
    nodes: &[Node],
    title: &str,
    state: &DesktopState,
    editor: Option<&EditorPane<'_>>,
) -> Result<DesktopStats, RenderError> {
    check_geometry(fb.len(), width, height, stride)?;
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
    let dirty = Rect::new(0, 0, width as u32, TITLE_H as u32);

    let rects = panel_rects(width, height);
    let windows = window_panels(nodes);
    let mut stats = DesktopStats {
        windows: 0,
        panels: 0,
        nodes_seen: 0,
        dirty,
        confirm: state.confirm.is_some(),
    };
    for (panel, rect) in rects.iter().enumerate() {
        let focused = state.focus == panel;
        let selected = panel_item_ids(nodes, panel)
            .get(state.selected[panel.min(PANEL_COUNT - 1)])
            .copied();
        match windows.get(panel) {
            Some(win) => {
                if panel == PANEL_FILES {
                    if let Some(pane) = editor {
                        stats.nodes_seen +=
                            draw_editor(fb, width, height, stride, *rect, focused, pane)?;
                        stats.windows += 1;
                    } else {
                        stats.nodes_seen += draw_window(
                            fb, width, height, stride, nodes, win, *rect, focused, selected,
                        )?;
                        stats.windows += 1;
                    }
                } else {
                    stats.nodes_seen += draw_window(
                        fb, width, height, stride, nodes, win, *rect, focused, selected,
                    )?;
                    stats.windows += 1;
                }
            }
            None => {
                // Panel trống: khung + tên panel (vẫn là bề mặt tường minh, không trống lặng).
                fill_rect(fb, width, height, stride, *rect, COLOR_WIN)?;
                let (color, thick) = if focused {
                    (COLOR_FOCUS, 2)
                } else {
                    (COLOR_EDGE, 1)
                };
                draw_border(fb, width, height, stride, *rect, color, thick)?;
                try_text(
                    fb,
                    width,
                    height,
                    stride,
                    rect.x as usize + PAD,
                    rect.y as usize + 4,
                    panel_name(panel),
                    COLOR_FG_MID,
                    COLOR_WIN,
                );
            }
        }
        stats.panels += 1;
        stats.dirty = rect_union(stats.dirty, *rect);
    }

    // Status bar: focus + panel + mục chọn + trạng thái Confirm (hoặc trạng thái Editor).
    let srect = status_rect(width, height);
    fill_rect(fb, width, height, stride, srect, COLOR_STATUS_BG)?;
    let status_w = (srect.width as usize).saturating_sub(PAD * 2) / GLYPH16_W;
    let status = status_line(state, status_w, editor);
    try_text(
        fb,
        width,
        height,
        stride,
        srect.x as usize + PAD,
        srect.y as usize + 4,
        status.as_str(),
        COLOR_FG_MID,
        COLOR_STATUS_BG,
    );
    stats.dirty = rect_union(stats.dirty, srect);

    if let Some(c) = state.confirm {
        let crect = draw_confirm(fb, width, height, stride, nodes, c)?;
        stats.dirty = rect_union(stats.dirty, crect);
    }
    Ok(stats)
}

/// Cây desktop mẫu ba panel (`KT-830`) cho bằng chứng khách/host: Root → Window
/// "Terminal" (nút Terminal), Window "Files" (List 2 mục), Window "Processes" (List 2 mục).
pub fn demo_desktop_tree() -> Vec<Node> {
    fn mk(id: u32, parent: Option<u32>, role: Role, label: Option<&str>, value: Value) -> Node {
        let mut n = Node::new(id, parent, role);
        n.label = label.map(String::from);
        n.value = value;
        n
    }
    let mut root = mk(1, None, Role::Root, None, Value::None);
    root.children = alloc::vec![2, 4, 8];
    let mut win_term = mk(2, Some(1), Role::Window, Some("Terminal"), Value::None);
    win_term.children = alloc::vec![3];
    let mut win_files = mk(4, Some(1), Role::Window, Some("Files"), Value::None);
    win_files.children = alloc::vec![5];
    let mut list_files = mk(5, Some(4), Role::List, Some("Files"), Value::None);
    list_files.children = alloc::vec![6, 7];
    let mut win_proc = mk(8, Some(1), Role::Window, Some("Processes"), Value::None);
    win_proc.children = alloc::vec![9];
    let mut list_proc = mk(9, Some(8), Role::List, Some("Processes"), Value::None);
    list_proc.children = alloc::vec![10, 11];
    alloc::vec![
        root,
        win_term,
        mk(
            3,
            Some(2),
            Role::Terminal,
            None,
            Value::Text(String::from("term-ok")),
        ),
        win_files,
        list_files,
        mk(
            6,
            Some(5),
            Role::ListItem,
            Some("hello.txt"),
            Value::Text(String::from("15 B"))
        ),
        mk(
            7,
            Some(5),
            Role::ListItem,
            Some("data.txt"),
            Value::Text(String::from("12 B"))
        ),
        win_proc,
        list_proc,
        mk(
            8 + 2,
            Some(9),
            Role::ListItem,
            Some("shell"),
            Value::Text(String::from("pid=11"))
        ),
        mk(
            11,
            Some(9),
            Role::ListItem,
            Some("termsrv"),
            Value::Text(String::from("pid=6"))
        ),
    ]
}

// ============================================================================ KT-840: renderer 0-heap
// Nguồn nút **mượn** + renderer thường trú **không cấp phát** + hit-test chuột.
//
// # Vì sao cần đường thứ hai (không thay `render_desktop`)
//
// `render_desktop` (`KT-830`) cấp phát `Vec`/`String` mỗi khung (`snapshot`, `panel_item_ids`,
// `wrap`, `format!`) — host test chấp nhận được, nhưng guest `termsrv_desktop` chạy trên
// `BumpAlloc` **không thu hồi**: vài khung là cạn heap 64 KiB. Đường này đi **cùng hình học**
// (`panel_rects`/`status_rect`/`draw_confirm` 360×112) nhưng chỉ dùng bộ đệm stack và nguồn nút
// mượn ([`NodeView`]) nên 0 cấp phát/khung. Ca host
// `kt840_static_matches_reference_for_demo_states` so **từng byte** với `render_desktop`.

/// Nguồn nút **mượn** cho renderer thường trú (`KT-840`): host test dùng `&[Node]`/`Vec<Node>`,
/// guest dùng adapter trên `TreeStore` nên **không clone** cây mỗi khung.
pub trait NodeView {
    /// Nút theo id (con của cửa sổ / mục danh sách).
    fn get_node(&self, id: NodeId) -> Option<&Node>;
    /// Cửa sổ thứ `index` theo thứ tự `NodeId` tăng (đúng thứ tự ảnh chụp cây).
    fn window_at(&self, index: usize) -> Option<&Node>;
}

impl NodeView for [Node] {
    fn get_node(&self, id: NodeId) -> Option<&Node> {
        self.iter().find(|n| n.id == id)
    }
    fn window_at(&self, index: usize) -> Option<&Node> {
        self.iter().filter(|n| n.role == Role::Window).nth(index)
    }
}

impl NodeView for Vec<Node> {
    fn get_node(&self, id: NodeId) -> Option<&Node> {
        self.as_slice().get_node(id)
    }
    fn window_at(&self, index: usize) -> Option<&Node> {
        self.as_slice().window_at(index)
    }
}

/// Cỡ bộ đệm chữ **stack** của đường 0-heap: đủ cho 40 cột glyph16 × 4 byte UTF-8 (160 B).
const STATIC_LINE_BYTES: usize = 256;

/// Bộ đệm chữ trên stack, cắt theo **số ký tự** (cùng nghĩa `clip` bản cấp phát).
struct ClipBuf {
    buf: [u8; STATIC_LINE_BYTES],
    len: usize,
    left: usize,
}

impl ClipBuf {
    fn new(cols: usize) -> Self {
        Self {
            buf: [0u8; STATIC_LINE_BYTES],
            len: 0,
            left: cols,
        }
    }

    fn push(&mut self, s: &str) {
        for ch in s.chars() {
            if self.left == 0 {
                break;
            }
            let mut tmp = [0u8; 4];
            let enc = ch.encode_utf8(&mut tmp);
            if self.len + enc.len() > STATIC_LINE_BYTES {
                break;
            }
            self.buf[self.len..self.len + enc.len()].copy_from_slice(enc.as_bytes());
            self.len += enc.len();
            self.left -= 1;
        }
    }

    fn as_str(&self) -> &str {
        core::str::from_utf8(&self.buf[..self.len]).unwrap_or("")
    }
}

impl core::fmt::Write for ClipBuf {
    fn write_str(&mut self, s: &str) -> core::fmt::Result {
        self.push(s);
        Ok(())
    }
}

/// Nội dung status bar (0 cấp phát) — dùng chung cho `render_desktop` và
/// `render_desktop_static` để hai đường vẽ khớp **từng byte**. Ở mode Editor (`KT-842`):
/// `edit <tệp><* nếu dirty> <trạng thái>`; bình thường: `focus=… <panel> sel=… [confirm=open]`.
fn status_line(state: &DesktopState, cols: usize, editor: Option<&EditorPane<'_>>) -> ClipBuf {
    let mut out = ClipBuf::new(cols);
    if let Some(pane) = editor {
        let _ = core::fmt::write(
            &mut out,
            format_args!(
                "edit {}{} {}",
                pane.path,
                if pane.dirty { "*" } else { "" },
                pane.status
            ),
        );
    } else {
        let _ = core::fmt::write(
            &mut out,
            format_args!(
                "focus={} {} sel={}{}",
                state.focus,
                panel_name(state.focus),
                state.selected[state.focus.min(PANEL_COUNT - 1)],
                if state.confirm.is_some() {
                    " confirm=open"
                } else {
                    ""
                }
            ),
        );
    }
    out
}

/// `true` ⇔ `value_text` cũ sẽ trả chuỗi rỗng (`None` hoặc `Text("")`).
fn value_empty(value: &Value) -> bool {
    match value {
        Value::None => true,
        Value::Text(t) => t.is_empty(),
        _ => false,
    }
}

/// Gọi `f` với chuỗi của `Value` (0 cấp phát) — `Int`/`Bool` định dạng vào [`ClipBuf`] stack.
fn with_value<R>(value: &Value, f: impl FnOnce(&str) -> R) -> R {
    match value {
        Value::Text(t) => f(t),
        Value::Int(i) => {
            let mut b = ClipBuf::new(usize::MAX);
            let _ = core::fmt::write(&mut b, format_args!("{i}"));
            f(b.as_str())
        }
        Value::Bool(b) => f(if *b { "true" } else { "false" }),
        Value::None => f(""),
    }
}

/// Bọc text thành dòng `<= cols` ký tự, tối đa `max_lines` dòng — bản **0 cấp phát** của `wrap`:
/// bỏ `\r` trong dòng, cắt theo ký tự, dòng cuối cùng của text rỗng vẫn phát một dòng rỗng.
fn for_each_wrapped(text: &str, cols: usize, max_lines: usize, mut f: impl FnMut(&str)) {
    if cols == 0 || max_lines == 0 {
        return;
    }
    let mut line = [0u8; STATIC_LINE_BYTES];
    let mut len = 0usize;
    let mut count = 0usize;
    let mut emitted = 0usize;
    let mut any = false;
    for raw in text.lines() {
        any = true;
        for ch in raw.chars() {
            if ch == '\r' {
                continue;
            }
            if count >= cols {
                f(core::str::from_utf8(&line[..len]).unwrap_or(""));
                emitted += 1;
                if emitted >= max_lines {
                    return;
                }
                len = 0;
                count = 0;
            }
            let mut tmp = [0u8; 4];
            let enc = ch.encode_utf8(&mut tmp);
            if len + enc.len() <= STATIC_LINE_BYTES {
                line[len..len + enc.len()].copy_from_slice(enc.as_bytes());
                len += enc.len();
                count += 1;
            }
        }
        f(core::str::from_utf8(&line[..len]).unwrap_or(""));
        emitted += 1;
        if emitted >= max_lines {
            return;
        }
        len = 0;
        count = 0;
    }
    if !any {
        f("");
    }
}

/// Mục chọn được thứ `index` của panel — bản **0 cấp phát** của `panel_item_ids(..).get(index)`.
fn static_panel_item<N: NodeView + ?Sized>(
    nodes: &N,
    panel: usize,
    index: usize,
) -> Option<NodeId> {
    let win = nodes.window_at(panel)?;
    let mut count = 0usize;
    for cid in &win.children {
        let Some(child) = nodes.get_node(*cid) else {
            continue;
        };
        match child.role {
            Role::List => {
                for gid in &child.children {
                    let Some(g) = nodes.get_node(*gid) else {
                        continue;
                    };
                    if g.role == Role::ListItem || g.role == Role::Button {
                        if count == index {
                            return Some(g.id);
                        }
                        count += 1;
                    }
                }
            }
            Role::ListItem | Role::Button => {
                if count == index {
                    return Some(child.id);
                }
                count += 1;
            }
            _ => {}
        }
    }
    None
}

/// Bản 0-heap của `draw_node`.
#[allow(clippy::too_many_arguments)]
fn static_draw_node<N: NodeView + ?Sized>(
    fb: &mut [u8],
    width: usize,
    height: usize,
    stride: usize,
    nodes: &N,
    node: &Node,
    x: usize,
    y: usize,
    text_w: usize,
    bottom: usize,
    selected: Option<NodeId>,
) -> usize {
    let clipped = y + GLYPH16_H > bottom;
    match node.role {
        Role::Terminal => {
            let mut yy = y;
            with_value(&node.value, |text| {
                for_each_wrapped(text, text_w, TERM_MAX_LINES, |line| {
                    if yy + GLYPH16_H > bottom {
                        return;
                    }
                    try_text(
                        fb,
                        width,
                        height,
                        stride,
                        x,
                        yy,
                        line,
                        COLOR_FG_TERM,
                        COLOR_WIN,
                    );
                    yy += GLYPH16_H;
                });
            });
            yy
        }
        Role::List => {
            if clipped {
                return y;
            }
            let mut head = ClipBuf::new(text_w);
            let _ = core::fmt::write(
                &mut head,
                format_args!("[] {}", node.label.as_deref().unwrap_or("")),
            );
            try_text(
                fb,
                width,
                height,
                stride,
                x,
                y,
                head.as_str(),
                COLOR_FG_MID,
                COLOR_WIN,
            );
            let mut yy = y + GLYPH16_H;
            let child_w = text_w.saturating_sub(1);
            for cid in &node.children {
                if let Some(c) = nodes.get_node(*cid) {
                    yy = static_draw_node(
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
                        selected,
                    );
                }
            }
            yy
        }
        Role::ListItem => {
            if !clipped {
                let mut text = ClipBuf::new(text_w);
                text.push("- ");
                text.push(node.label.as_deref().unwrap_or(""));
                match &node.value {
                    Value::Text(t) if !t.is_empty() => {
                        text.push(" (");
                        text.push(t);
                        text.push(")");
                    }
                    Value::Int(i) => {
                        let _ = core::fmt::write(&mut text, format_args!(" ({i})"));
                    }
                    _ => {}
                }
                let (fg, bg) = if selected == Some(node.id) {
                    (COLOR_FG_TOP, COLOR_EDGE)
                } else {
                    (COLOR_FG_ITEM, COLOR_WIN)
                };
                try_text(fb, width, height, stride, x, y, text.as_str(), fg, bg);
            }
            y + GLYPH16_H
        }
        Role::Label | Role::TextField | Role::Button | Role::Group | Role::Unknown(_) => {
            if !clipped {
                let mut text = ClipBuf::new(text_w);
                text.push(node.label.as_deref().unwrap_or(""));
                if !value_empty(&node.value) {
                    text.push(": ");
                    with_value(&node.value, |val| text.push(val));
                }
                try_text(
                    fb,
                    width,
                    height,
                    stride,
                    x,
                    y,
                    text.as_str(),
                    COLOR_FG_MID,
                    COLOR_WIN,
                );
            }
            y + GLYPH16_H
        }
        Role::Root | Role::Window => y,
    }
}

/// Bản 0-heap của `draw_window`.
fn static_draw_window<N: NodeView + ?Sized>(
    fb: &mut [u8],
    width: usize,
    height: usize,
    stride: usize,
    nodes: &N,
    win: &Node,
    rect: Rect,
    focused: bool,
    selected: Option<NodeId>,
) -> Result<usize, RenderError> {
    let (x, y, w, h) = (
        rect.x as usize,
        rect.y as usize,
        rect.width as usize,
        rect.height as usize,
    );
    fill_rect(fb, width, height, stride, rect, COLOR_WIN)?;
    let (border_color, border_thick) = if focused {
        (COLOR_FOCUS, 2)
    } else {
        (COLOR_EDGE, 1)
    };
    draw_border(fb, width, height, stride, rect, border_color, border_thick)?;
    let title_w = w.saturating_sub(PAD * 2) / GLYPH16_W;
    let mut label = ClipBuf::new(title_w);
    label.push(win.label.as_deref().unwrap_or("Window"));
    try_text(
        fb,
        width,
        height,
        stride,
        x + PAD,
        y + 4,
        label.as_str(),
        COLOR_FG_TOP,
        COLOR_WIN,
    );
    let text_w = w.saturating_sub(PAD * 2) / GLYPH16_W;
    let bottom = y + h.saturating_sub(4);
    let mut yy = y + HEADER;
    let mut seen = 0usize;
    for cid in &win.children {
        let Some(child) = nodes.get_node(*cid) else {
            continue;
        };
        seen += 1;
        yy = static_draw_node(
            fb,
            width,
            height,
            stride,
            nodes,
            child,
            x + PAD,
            yy,
            text_w,
            bottom,
            selected,
        );
    }
    Ok(seen)
}

/// Bản 0-heap của [`draw_editor`] (`KT-842`) — cùng khung/tiêu đề `Edit`/cửa sổ text cuối/
/// pixel với bản cấp phát.
fn static_draw_editor(
    fb: &mut [u8],
    width: usize,
    height: usize,
    stride: usize,
    rect: Rect,
    focused: bool,
    editor: &EditorPane<'_>,
) -> Result<usize, RenderError> {
    let (x, y, w, h) = (
        rect.x as usize,
        rect.y as usize,
        rect.width as usize,
        rect.height as usize,
    );
    fill_rect(fb, width, height, stride, rect, COLOR_WIN)?;
    let (border_color, border_thick) = if focused {
        (COLOR_FOCUS, 2)
    } else {
        (COLOR_EDGE, 1)
    };
    draw_border(fb, width, height, stride, rect, border_color, border_thick)?;
    try_text(
        fb,
        width,
        height,
        stride,
        x + PAD,
        y + 4,
        "Edit",
        COLOR_FG_TOP,
        COLOR_WIN,
    );
    let text_w = w.saturating_sub(PAD * 2) / GLYPH16_W;
    let bottom = y + h.saturating_sub(4);
    let start = y + HEADER;
    let max_lines = if bottom > start {
        (bottom - start) / GLYPH16_H
    } else {
        0
    };
    if text_w > 0 && max_lines > 0 {
        let total = wrapped_line_count(editor.text, text_w);
        let skip = total.saturating_sub(max_lines);
        let mut index = 0usize;
        let mut yy = start;
        for_each_wrapped(editor.text, text_w, total.max(1), |line| {
            if index >= skip && yy + GLYPH16_H <= bottom {
                try_text(
                    fb,
                    width,
                    height,
                    stride,
                    x + PAD,
                    yy,
                    line,
                    COLOR_FG_TERM,
                    COLOR_WIN,
                );
                yy += GLYPH16_H;
            }
            index += 1;
        });
    }
    Ok(0)
}

/// Bản 0-heap của `draw_confirm` (cùng kích thước 360×112 căn giữa, cùng chuỗi).
fn static_draw_confirm<N: NodeView + ?Sized>(
    fb: &mut [u8],
    width: usize,
    height: usize,
    stride: usize,
    nodes: &N,
    confirm: ConfirmState,
) -> Result<Rect, RenderError> {
    let dw = (360u32).min((width as u32).saturating_sub(32));
    let dh = (112u32).min((height as u32).saturating_sub(32));
    if dw == 0 || dh == 0 {
        return Ok(Rect::new(0, 0, 0, 0));
    }
    let x = ((width as u32) - dw) / 2;
    let y = ((height as u32) - dh) / 2;
    let rect = Rect::new(x, y, dw, dh);
    fill_rect(fb, width, height, stride, rect, COLOR_WIN)?;
    draw_border(fb, width, height, stride, rect, COLOR_FOCUS, 2)?;
    let inner_w = (dw as usize).saturating_sub(PAD * 2) / GLYPH16_W;
    try_text(
        fb,
        width,
        height,
        stride,
        x as usize + PAD,
        y as usize + 8,
        "Confirm",
        COLOR_FG_TOP,
        COLOR_WIN,
    );
    let mut body = ClipBuf::new(inner_w);
    body.push(panel_name(confirm.panel));
    body.push(": ");
    match static_panel_item(nodes, confirm.panel, confirm.index)
        .and_then(|id| nodes.get_node(id))
        .and_then(|n| n.label.as_deref())
    {
        Some(label) => body.push(label),
        None => body.push("item"),
    }
    try_text(
        fb,
        width,
        height,
        stride,
        x as usize + PAD,
        y as usize + 8 + 24,
        body.as_str(),
        COLOR_FG_MID,
        COLOR_WIN,
    );
    try_text(
        fb,
        width,
        height,
        stride,
        x as usize + PAD,
        y as usize + 8 + 48,
        "Enter=OK Esc=Cancel",
        COLOR_FG_TERM,
        COLOR_WIN,
    );
    Ok(rect)
}

/// Vẽ con trỏ chuột (`KT-840`): chữ thập 9×9 màu focus tại `(px, py)` (kẹp trong khung).
fn draw_pointer(
    fb: &mut [u8],
    width: usize,
    height: usize,
    stride: usize,
    pointer: Option<(u16, u16)>,
) {
    let Some((px, py)) = pointer else {
        return;
    };
    if width == 0 || height == 0 {
        return;
    }
    let cx = (px as usize).min(width - 1) as u32;
    let cy = (py as usize).min(height - 1) as u32;
    let left = cx.saturating_sub(4);
    let right = (cx + 4).min(width as u32 - 1);
    let top = cy.saturating_sub(4);
    let bottom = (cy + 4).min(height as u32 - 1);
    let _ = fill_rect(
        fb,
        width,
        height,
        stride,
        Rect::new(left, cy, right + 1 - left, 1),
        COLOR_FOCUS,
    );
    let _ = fill_rect(
        fb,
        width,
        height,
        stride,
        Rect::new(cx, top, 1, bottom + 1 - top),
        COLOR_FOCUS,
    );
}

/// **`KT-840`** — `render_desktop` **không cấp phát** + nguồn nút mượn [`NodeView`] cho guest
/// (`termsrv_desktop`). Cùng hình học/pixel với [`render_desktop`] khi `state.pointer == None`;
/// có `pointer` thì vẽ thêm chữ thập focus sau dialog Confirm. Trả cùng [`DesktopStats`].
/// **`KT-842`** — `editor = Some` vẽ Editor trong panel Files (cùng pixel với `render_desktop`).
#[allow(clippy::too_many_arguments)]
pub fn render_desktop_static<N: NodeView + ?Sized>(
    fb: &mut [u8],
    width: usize,
    height: usize,
    stride: usize,
    nodes: &N,
    title: &str,
    state: &DesktopState,
    editor: Option<&EditorPane<'_>>,
) -> Result<DesktopStats, RenderError> {
    check_geometry(fb.len(), width, height, stride)?;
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
    let dirty = Rect::new(0, 0, width as u32, TITLE_H as u32);

    let rects = panel_rects(width, height);
    let mut stats = DesktopStats {
        windows: 0,
        panels: 0,
        nodes_seen: 0,
        dirty,
        confirm: state.confirm.is_some(),
    };
    for (panel, rect) in rects.iter().enumerate() {
        let focused = state.focus == panel;
        let selected = static_panel_item(nodes, panel, state.selected[panel.min(PANEL_COUNT - 1)]);
        match nodes.window_at(panel) {
            Some(win) => {
                if panel == PANEL_FILES {
                    if let Some(pane) = editor {
                        stats.nodes_seen +=
                            static_draw_editor(fb, width, height, stride, *rect, focused, pane)?;
                        stats.windows += 1;
                    } else {
                        stats.nodes_seen += static_draw_window(
                            fb, width, height, stride, nodes, win, *rect, focused, selected,
                        )?;
                        stats.windows += 1;
                    }
                } else {
                    stats.nodes_seen += static_draw_window(
                        fb, width, height, stride, nodes, win, *rect, focused, selected,
                    )?;
                    stats.windows += 1;
                }
            }
            None => {
                fill_rect(fb, width, height, stride, *rect, COLOR_WIN)?;
                let (color, thick) = if focused {
                    (COLOR_FOCUS, 2)
                } else {
                    (COLOR_EDGE, 1)
                };
                draw_border(fb, width, height, stride, *rect, color, thick)?;
                try_text(
                    fb,
                    width,
                    height,
                    stride,
                    rect.x as usize + PAD,
                    rect.y as usize + 4,
                    panel_name(panel),
                    COLOR_FG_MID,
                    COLOR_WIN,
                );
            }
        }
        stats.panels += 1;
        stats.dirty = rect_union(stats.dirty, *rect);
    }

    let srect = status_rect(width, height);
    fill_rect(fb, width, height, stride, srect, COLOR_STATUS_BG)?;
    let status_w = (srect.width as usize).saturating_sub(PAD * 2) / GLYPH16_W;
    let status = status_line(state, status_w, editor);
    try_text(
        fb,
        width,
        height,
        stride,
        srect.x as usize + PAD,
        srect.y as usize + 4,
        status.as_str(),
        COLOR_FG_MID,
        COLOR_STATUS_BG,
    );
    stats.dirty = rect_union(stats.dirty, srect);

    if let Some(c) = state.confirm {
        let crect = static_draw_confirm(fb, width, height, stride, nodes, c)?;
        stats.dirty = rect_union(stats.dirty, crect);
    }
    draw_pointer(fb, width, height, stride, state.pointer);
    Ok(stats)
}

/// Đích của một cú click chuột (`KT-840`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UiHit {
    /// Click vào một panel (đổi focus).
    Panel {
        /// Chỉ số panel 0..3.
        panel: usize,
    },
    /// Click vào một mục chọn được của panel (chọn mục — có thể kèm đổi focus).
    Item {
        /// Chỉ số panel 0..3.
        panel: usize,
        /// Chỉ số mục theo thứ tự `panel_item_ids`.
        index: usize,
    },
    /// Click nửa trái dialog Confirm = chấp nhận (nghĩa phím Enter).
    ConfirmAccept,
    /// Click nửa phải dialog Confirm = huỷ (nghĩa phím Esc).
    ConfirmCancel,
}

/// Độ cao đã vẽ của nút Terminal trong `hit_test` (đúng luật dừng của `static_draw_node`).
fn terminal_advance(value: &Value, cols: usize, y: usize, bottom: usize) -> usize {
    let avail = if bottom > y {
        (bottom - y) / GLYPH16_H
    } else {
        0
    };
    let mut lines = 0usize;
    with_value(value, |text| {
        for_each_wrapped(text, cols, avail.min(TERM_MAX_LINES), |_| {
            lines += 1;
        });
    });
    lines * GLYPH16_H
}

/// `hit_test` — đổi `(px, py)` thành [`UiHit`] theo **cùng** hình học `render_desktop_static`:
/// click nửa trái/nửa phải dialog Confirm khi modal mở; ngược lại panel chứa điểm và hàng mục
/// (List/ListItem/Button) neo theo `HEADER`/`GLYPH16_H`, con List thụt `GLYPH16_W`. Ngoài panel
/// ⇒ `None`. 0 cấp phát. **`KT-842`** — khi Editor đang mở (`editor = Some`) panel Files chỉ
/// trả [`UiHit::Panel`] (không chọn mục danh sách đang bị Editor che).
pub fn hit_test<N: NodeView + ?Sized>(
    width: usize,
    height: usize,
    nodes: &N,
    state: &DesktopState,
    px: u16,
    py: u16,
    editor: Option<&EditorPane<'_>>,
) -> Option<UiHit> {
    let px = px as u32;
    let py = py as u32;
    if state.confirm.is_some() {
        let dw = (360u32).min((width as u32).saturating_sub(32));
        let dh = (112u32).min((height as u32).saturating_sub(32));
        if dw == 0 || dh == 0 {
            return None;
        }
        let dx = ((width as u32) - dw) / 2;
        let dy = ((height as u32) - dh) / 2;
        if px >= dx && px < dx + dw && py >= dy && py < dy + dh {
            return Some(if px < dx + dw / 2 {
                UiHit::ConfirmAccept
            } else {
                UiHit::ConfirmCancel
            });
        }
        // Modal: click ngoài dialog bị nuốt.
        return None;
    }
    let rects = panel_rects(width, height);
    for (panel, rect) in rects.iter().enumerate() {
        if px < rect.x || py < rect.y || px >= rect.right() || py >= rect.bottom() {
            continue;
        }
        if panel == PANEL_FILES && editor.is_some() {
            return Some(UiHit::Panel { panel });
        }
        if let Some(hit) = hit_panel(nodes, panel, *rect, py) {
            return Some(hit);
        }
        return Some(UiHit::Panel { panel });
    }
    None
}

/// Hàng mục trong panel chứa `py` (nếu có) — phần còn lại là click vào panel.
fn hit_panel<N: NodeView + ?Sized>(nodes: &N, panel: usize, rect: Rect, py: u32) -> Option<UiHit> {
    let win = nodes.window_at(panel)?;
    let text_w = (rect.width as usize).saturating_sub(PAD * 2) / GLYPH16_W;
    let bottom = rect.y as usize + rect.height as usize - 4;
    let mut yy = rect.y as usize + HEADER;
    let mut index = 0usize;
    for cid in &win.children {
        let Some(child) = nodes.get_node(*cid) else {
            continue;
        };
        match child.role {
            Role::List => {
                if yy + GLYPH16_H > bottom {
                    continue;
                }
                yy += GLYPH16_H;
                let child_w = text_w.saturating_sub(1);
                for gid in &child.children {
                    let Some(g) = nodes.get_node(*gid) else {
                        continue;
                    };
                    match g.role {
                        Role::ListItem | Role::Button => {
                            let visible = yy + GLYPH16_H <= bottom;
                            if visible && (py as usize) >= yy && (py as usize) < yy + GLYPH16_H {
                                return Some(UiHit::Item { panel, index });
                            }
                            index += 1;
                            yy += GLYPH16_H;
                        }
                        Role::Terminal => {
                            yy += terminal_advance(&g.value, child_w, yy, bottom);
                        }
                        _ => {
                            yy += GLYPH16_H;
                        }
                    }
                }
            }
            Role::ListItem | Role::Button => {
                let visible = yy + GLYPH16_H <= bottom;
                if visible && (py as usize) >= yy && (py as usize) < yy + GLYPH16_H {
                    return Some(UiHit::Item { panel, index });
                }
                index += 1;
                yy += GLYPH16_H;
            }
            Role::Terminal => {
                yy += terminal_advance(&child.value, text_w, yy, bottom);
            }
            _ => {
                yy += GLYPH16_H;
            }
        }
    }
    None
}
