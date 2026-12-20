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

use vifast_ui_proto::{FieldKind, ImeMode, Node, NodeId, Role, Value};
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

/// **`KT-883`** — số cửa sổ tối đa giữ trạng thái chọn/focus **không cấp phát** (`DesktopState`).
/// Renderer vẫn vẽ **mọi** `Window` trong cây; trần này chỉ chặn mảng trạng thái stack.
pub const MAX_WINDOWS: usize = 16;
/// Chiều cao thanh tiêu đề trên cùng (px).
pub const TITLE_H: usize = 24;
/// Chiều cao status bar dưới cùng (px).
pub const STATUS_H: usize = 24;
/// **`KT-883`** — chiều cao hàng (`advance`) của node `Role::TextField` (đo/draw/hit-test chung).
pub const FIELD_ADVANCE: usize = 24;
const FIELD_H: usize = 22;
const FIELD_PAD_X: usize = 4;

/// **`KT-883`** — trạng thái nhập/IME của `TextField` đang focus, **mượn** từ protocol input
/// (`InputEvent::Focus`/`Preedit`/`Surrounding`): field kind, preedit (không vào cây), con trỏ
/// và vùng chọn tính bằng **Unicode scalar** (cùng đơn vị `cursor`/`start`/`end` protocol).
/// Renderer chỉ đọc để vẽ; không sở hữu cây/seq/audit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FieldView<'a> {
    /// Node `Role::TextField` đang focus.
    pub node: NodeId,
    /// Loại field do gateway/tree quyết (`Password` không echo/preedit).
    pub field_kind: FieldKind,
    /// Chế độ IME hiện hành của client (chẩn đoán; preedit đã được gateway lọc).
    pub ime_mode: ImeMode,
    /// Preedit đang hiển thị (rỗng = không có).
    pub preedit: &'a str,
    /// Vị trí con trỏ trong `preedit` (char).
    pub preedit_cursor: u32,
    /// Vị trí con trỏ trong giá trị đã commit của node (char).
    pub cursor: u32,
    /// Vùng chọn `[start, end)` trong giá trị đã commit (char).
    pub selection: Option<(u32, u32)>,
}

impl<'a> FieldView<'a> {
    /// Field text thường, chưa có preedit/selection (con trỏ ở đầu).
    pub const fn new(node: NodeId, field_kind: FieldKind) -> Self {
        Self {
            node,
            field_kind,
            ime_mode: ImeMode::Off,
            preedit: "",
            preedit_cursor: 0,
            cursor: 0,
            selection: None,
        }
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

/// **`KT-883`** — vẽ một ô chữ của TextField (nền ô + glyph) tại cột `col`.
#[allow(clippy::too_many_arguments)]
fn field_put(
    fb: &mut [u8],
    width: usize,
    height: usize,
    stride: usize,
    inner_x: usize,
    text_y: usize,
    col: usize,
    ch: char,
    fg: u32,
    bg: u32,
) {
    let cx = inner_x + col * GLYPH16_W;
    let _ = fill_rect(
        fb,
        width,
        height,
        stride,
        Rect::new(cx as u32, text_y as u32, GLYPH16_W as u32, GLYPH16_H as u32),
        bg,
    );
    let mut tmp = [0u8; 4];
    let s = ch.encode_utf8(&mut tmp);
    try_text(fb, width, height, stride, cx, text_y, s, fg, bg);
}

/// **`KT-883`** — TextField là **node trong cây**: render/đo/focus/preedit/cursor/selection
/// theo `FieldView` (protocol input). Style **cố định theo role** (không theo tên panel):
/// nền `COLOR_WIN`, viền `COLOR_EDGE` (focus `COLOR_FOCUS` dày 2), nhãn `COLOR_FG_MID`, giá trị
/// `COLOR_FG_TOP`, preedit `COLOR_FG_TERM`, vùng chọn nền `COLOR_EDGE`, con trỏ `COLOR_FOCUS`.
/// Password (`FieldKind::Password`) không echo/preedit/chọn (che `*`). Con trỏ/selection tính
/// bằng char (Unicode scalar) đúng protocol. Trả cao độ đo [`FIELD_ADVANCE`] (dùng chung với
/// hit-test).
#[allow(clippy::too_many_arguments)]
fn draw_text_field(
    fb: &mut [u8],
    width: usize,
    height: usize,
    stride: usize,
    node: &Node,
    x: usize,
    y: usize,
    text_w: usize,
    bottom: usize,
    field: Option<&FieldView<'_>>,
) -> usize {
    let row_h = FIELD_ADVANCE;
    let box_w = text_w
        .saturating_mul(GLYPH16_W)
        .min(width.saturating_sub(x));
    if text_w == 0 || box_w < FIELD_PAD_X * 2 + GLYPH16_W || y + FIELD_H > bottom {
        return y + row_h;
    }
    let view = field.filter(|f| f.node == node.id);
    let focused = (node.state & vifast_ui_proto::state::FOCUSED) != 0 || view.is_some();
    let selected_whole = (node.state & vifast_ui_proto::state::SELECTED) != 0;
    let kind = view.map(|v| v.field_kind).unwrap_or(FieldKind::Text);
    let secret = kind.is_secret();
    let inner_bg = if selected_whole {
        COLOR_EDGE
    } else {
        COLOR_WIN
    };
    let rect = Rect::new(x as u32, y as u32, box_w as u32, FIELD_H as u32);
    let _ = fill_rect(fb, width, height, stride, rect, inner_bg);
    let (border_color, border_thick) = if focused {
        (COLOR_FOCUS, 2)
    } else {
        (COLOR_EDGE, 1)
    };
    let _ = draw_border(fb, width, height, stride, rect, border_color, border_thick);
    let inner_x = x + FIELD_PAD_X;
    let text_y = y + 3;
    let max_cols = box_w.saturating_sub(FIELD_PAD_X * 2) / GLYPH16_W;
    let mut col = 0usize;
    if let Some(label) = node.label.as_deref() {
        for ch in label.chars() {
            if col >= max_cols {
                break;
            }
            field_put(
                fb,
                width,
                height,
                stride,
                inner_x,
                text_y,
                col,
                ch,
                COLOR_FG_MID,
                inner_bg,
            );
            col += 1;
        }
        if col + 1 < max_cols {
            field_put(
                fb,
                width,
                height,
                stride,
                inner_x,
                text_y,
                col,
                ':',
                COLOR_FG_MID,
                inner_bg,
            );
            col += 1;
            field_put(
                fb,
                width,
                height,
                stride,
                inner_x,
                text_y,
                col,
                ' ',
                COLOR_FG_MID,
                inner_bg,
            );
            col += 1;
        }
    }
    let mut value_buf = ClipBuf::new(usize::MAX);
    with_value(&node.value, |v| value_buf.push(v));
    let value = value_buf.as_str();
    let value_chars = value.chars().count();
    let cursor = view
        .map(|v| (v.cursor as usize).min(value_chars))
        .unwrap_or(0);
    let sel = if secret {
        None
    } else {
        view.and_then(|v| v.selection)
            .filter(|&(s, e)| s < e)
            .map(|(s, e)| ((s as usize).min(value_chars), (e as usize).min(value_chars)))
    };
    let preedit = if secret {
        ""
    } else {
        view.map(|v| v.preedit).unwrap_or("")
    };
    let preedit_chars = preedit.chars().count();
    let preedit_cursor = view
        .map(|v| (v.preedit_cursor as usize).min(preedit_chars))
        .unwrap_or(0);
    let mut cursor_col: Option<usize> = None;
    let pstart_col = |col: usize| col.min(max_cols);
    for (i, ch) in value.chars().enumerate() {
        if !preedit.is_empty() && i == cursor {
            let pstart = pstart_col(col);
            for pch in preedit.chars() {
                if col >= max_cols {
                    break;
                }
                field_put(
                    fb,
                    width,
                    height,
                    stride,
                    inner_x,
                    text_y,
                    col,
                    pch,
                    COLOR_FG_TERM,
                    inner_bg,
                );
                col += 1;
            }
            cursor_col = Some((pstart + preedit_cursor).min(max_cols));
        }
        if preedit.is_empty() && i == cursor {
            cursor_col = Some(col.min(max_cols));
        }
        if col >= max_cols {
            continue;
        }
        let in_sel = sel.map(|(s, e)| i >= s && i < e).unwrap_or(false);
        let (fg, bg) = if in_sel {
            (COLOR_FG_TOP, COLOR_EDGE)
        } else {
            (COLOR_FG_TOP, inner_bg)
        };
        let shown = if secret { '*' } else { ch };
        field_put(
            fb, width, height, stride, inner_x, text_y, col, shown, fg, bg,
        );
        col += 1;
    }
    if !preedit.is_empty() && cursor >= value_chars {
        let pstart = pstart_col(col);
        for pch in preedit.chars() {
            if col >= max_cols {
                break;
            }
            field_put(
                fb,
                width,
                height,
                stride,
                inner_x,
                text_y,
                col,
                pch,
                COLOR_FG_TERM,
                inner_bg,
            );
            col += 1;
        }
        cursor_col = Some((pstart + preedit_cursor).min(max_cols));
    }
    if preedit.is_empty() && cursor >= value_chars {
        cursor_col = Some(col.min(max_cols));
    }
    if focused {
        if let Some(c) = cursor_col {
            if c < max_cols {
                let cx = inner_x + c * GLYPH16_W;
                let _ = fill_rect(
                    fb,
                    width,
                    height,
                    stride,
                    Rect::new(cx as u32, text_y as u32, 2, GLYPH16_H as u32),
                    COLOR_FOCUS,
                );
            }
        }
    }
    y + row_h
}

/// **`KT-883`** — vẽ một nút theo `Role` (style cố định theo role, không theo tên panel).
/// `List`/`Group` đệ quy con; `TextField` gọi [`draw_text_field`]; `Button` có nền/viền role.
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
    field: Option<&FieldView<'_>>,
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
        Role::List | Role::Group => {
            if clipped {
                return y;
            }
            let label = node.label.clone().unwrap_or_default();
            let head = clip(
                &if node.role == Role::List {
                    format!("[] {label}")
                } else {
                    format!("{{{label}}}")
                },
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
            // Bề ngang con thụt đúng một glyph (giữ luật KT-778 cho List).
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
                        field,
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
                let (fg, bg) = if selected == Some(node.id) {
                    (COLOR_FG_TOP, COLOR_EDGE)
                } else {
                    (COLOR_FG_ITEM, COLOR_WIN)
                };
                try_text(fb, width, height, stride, x, y, &text, fg, bg);
            }
            y + GLYPH16_H
        }
        Role::TextField => {
            draw_text_field(fb, width, height, stride, node, x, y, text_w, bottom, field)
        }
        Role::Button => {
            if !clipped {
                let label = node.label.clone().unwrap_or_default();
                let text = clip(&format!("[{label}]"), text_w);
                try_text(
                    fb,
                    width,
                    height,
                    stride,
                    x,
                    y,
                    &text,
                    COLOR_FG_TOP,
                    COLOR_EDGE,
                );
            }
            y + GLYPH16_H
        }
        Role::Label | Role::Unknown(_) => {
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

/// Cây Semantic UI **tiếng Việt + CJK** cho ca QEMU (`KT-760`): hình dạng
/// Root → Window("Tiến trình") → Terminal + List("Tệp trên guest") → ListItem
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
    let seen = draw_window(
        fb, width, height, stride, nodes, win, rect, false, None, None,
    )?;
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
    field: Option<&FieldView<'_>>,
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
            field,
        );
    }
    Ok(seen)
}

// ============================================================================ KT-830: desktop

/// Kết quả một lần [`render_desktop`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DesktopStats {
    /// Số cửa sổ đã vẽ (mọi `Role::Window` trong cây, **không** giới hạn 3).
    pub windows: usize,
    /// Số panel/cửa sổ đã vẽ khung (= số `Window` trong cây; 0 nếu cây không có Window).
    pub panels: usize,
    /// Tổng nút con đã xét trong các cửa sổ đã vẽ.
    pub nodes_seen: usize,
    /// Dirty-rect của toàn lần vẽ (hợp của tiêu đề + panel + status bar + Confirm nếu có).
    /// Đường **hẹp** khi chỉ đổi focus: [`focus_change_rects`] (caller flush đúng hai panel).
    pub dirty: Rect,
    /// Dialog Confirm có đang nổi không.
    pub confirm: bool,
}

/// **`KT-883`** — hình học cửa sổ thứ `index` trong **`n`** cửa sổ (không cứng 3): lề 8, khe 8,
/// chừa thanh tiêu đề 24 + status bar 24. Với `n >= 3`: dải trên (60% chiều cao nội dung) chia
/// 60/40 cho cửa sổ 0/1; dải dưới chia **đều** cho `n-2` cửa sổ còn lại (`n=3` ⇒ một cửa sổ
/// full bề ngang, đúng hình học cũ; `n=4` ⇒ hai cửa sổ; `n=5` ⇒ ba…). `n=1` full nội dung,
/// `n=2` hai cột 60/40 full chiều cao. `None` nếu `index >= n` hoặc `n == 0` (không panic).
pub fn window_rect(n: usize, index: usize, width: usize, height: usize) -> Option<Rect> {
    if n == 0 || index >= n {
        return None;
    }
    let (w, h) = (width as u32, height as u32);
    let margin = 8u32;
    let gap = 8u32;
    let cx = margin.min(w);
    let cy = (TITLE_H as u32 + margin).min(h);
    let cw = w.saturating_sub(margin * 2);
    let cbottom = h.saturating_sub(STATUS_H as u32 + margin);
    let ch = cbottom.saturating_sub(cy);
    match n {
        1 => Some(Rect::new(cx, cy, cw, ch)),
        2 => {
            let inner = cw.saturating_sub(gap);
            let left = inner * 3 / 5;
            let right = inner.saturating_sub(left);
            Some(if index == 0 {
                Rect::new(cx, cy, left, ch)
            } else {
                Rect::new(cx.saturating_add(left).saturating_add(gap), cy, right, ch)
            })
        }
        _ => {
            let top_h = ch * 3 / 5;
            let bottom_h = ch.saturating_sub(top_h.saturating_add(gap));
            if index < 2 {
                let inner = cw.saturating_sub(gap);
                let left = inner * 3 / 5;
                let right = inner.saturating_sub(left);
                Some(if index == 0 {
                    Rect::new(cx, cy, left, top_h)
                } else {
                    Rect::new(
                        cx.saturating_add(left).saturating_add(gap),
                        cy,
                        right,
                        top_h,
                    )
                })
            } else {
                let k = (n - 2) as u32;
                let j = (index - 2) as u32;
                let inner = cw.saturating_sub(gap.saturating_mul(k.saturating_sub(1)));
                let base = inner / k;
                let rem = inner % k;
                let mut x = cx;
                let mut i = 0u32;
                while i < j {
                    x = x
                        .saturating_add(base + u32::from(i < rem))
                        .saturating_add(gap);
                    i += 1;
                }
                let wj = base + u32::from(j < rem);
                Some(Rect::new(
                    x,
                    cy.saturating_add(top_h).saturating_add(gap),
                    wj,
                    bottom_h,
                ))
            }
        }
    }
}

/// Số cửa sổ hiện có trong nguồn nút (lọc `Role::Window`, thứ tự nguồn/z-order).
pub fn window_count<N: NodeView + ?Sized>(nodes: &N) -> usize {
    nodes.window_count()
}

/// Nhãn cửa sổ thứ `window` từ cây (rỗng/không tên ⇒ `None`; renderer tự fallback).
pub fn window_label<N: NodeView + ?Sized>(nodes: &N, window: usize) -> Option<&str> {
    nodes.window_at(window).and_then(|w| w.label.as_deref())
}

fn is_selectable(role: Role) -> bool {
    matches!(role, Role::ListItem | Role::Button)
}

fn is_item_container(role: Role) -> bool {
    matches!(role, Role::List | Role::Group)
}

fn count_items<N: NodeView + ?Sized>(nodes: &N, children: &[NodeId]) -> usize {
    let mut count = 0usize;
    for cid in children {
        let Some(child) = nodes.get_node(*cid) else {
            continue;
        };
        if is_selectable(child.role) {
            count += 1;
        } else if is_item_container(child.role) {
            count += count_items(nodes, &child.children);
        }
    }
    count
}

fn nth_item<N: NodeView + ?Sized>(
    nodes: &N,
    children: &[NodeId],
    index: &mut usize,
) -> Option<NodeId> {
    for cid in children {
        let Some(child) = nodes.get_node(*cid) else {
            continue;
        };
        if is_selectable(child.role) {
            if *index == 0 {
                return Some(child.id);
            }
            *index -= 1;
        } else if is_item_container(child.role) {
            if let Some(found) = nth_item(nodes, &child.children, index) {
                return Some(found);
            }
        }
    }
    None
}

fn first_actionable_item<N: NodeView + ?Sized>(nodes: &N, children: &[NodeId]) -> bool {
    for cid in children {
        let Some(child) = nodes.get_node(*cid) else {
            continue;
        };
        if is_selectable(child.role) {
            if !child.actions.is_empty() {
                return true;
            }
        } else if is_item_container(child.role) && first_actionable_item(nodes, &child.children) {
            return true;
        }
    }
    false
}

/// Số mục chọn được (`ListItem`/`Button`, kể cả trong `List`/`Group` lồng) của cửa sổ.
pub fn window_item_count<N: NodeView + ?Sized>(nodes: &N, window: usize) -> usize {
    nodes
        .window_at(window)
        .map(|win| count_items(nodes, &win.children))
        .unwrap_or(0)
}

/// Id mục chọn được thứ `index` của cửa sổ (thứ tự cây; `None` nếu quá cuối).
pub fn window_item_id<N: NodeView + ?Sized>(
    nodes: &N,
    window: usize,
    index: usize,
) -> Option<NodeId> {
    let win = nodes.window_at(window)?;
    let mut i = index;
    nth_item(nodes, &win.children, &mut i)
}

/// Điền số mục chọn được của từng cửa sổ vào `out`; trả số cửa sổ thực (≤ `out.len()`).
pub fn fill_window_counts<N: NodeView + ?Sized>(nodes: &N, out: &mut [usize]) -> usize {
    let n = nodes.window_count();
    for (i, slot) in out.iter_mut().enumerate().take(n) {
        *slot = window_item_count(nodes, i);
    }
    n
}

/// Cửa sổ hiển thị Editor: cửa sổ đầu có mục chọn kèm `actions` (Files — không dò tên), nếu
/// không có thì cửa sổ đầu có mục chọn. `None` nếu cây không có mục chọn (Editor không có
/// chỗ hiện tường minh, không vẽ đè cửa sổ khác).
fn editor_target_window<N: NodeView + ?Sized>(nodes: &N, n: usize) -> Option<usize> {
    for i in 0..n {
        let Some(win) = nodes.window_at(i) else {
            continue;
        };
        if first_actionable_item(nodes, &win.children) {
            return Some(i);
        }
    }
    (0..n).find(|i| window_item_count(nodes, *i) > 0)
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

/// Dirty-rect **hẹp** khi focus đổi `from -> to` trong **`n`** cửa sổ: hai panel liên quan
/// (caller chỉ flush đúng hai rect này thay vì toàn khung). Chỉ số ngoài `0..n` rút gọn modulo.
pub fn focus_change_rects(
    n: usize,
    width: usize,
    height: usize,
    from: usize,
    to: usize,
) -> [Rect; 2] {
    if n == 0 {
        let empty = Rect::new(0, 0, 0, 0);
        return [empty, empty];
    }
    let a = window_rect(n, from % n, width, height).unwrap_or(Rect::new(0, 0, 0, 0));
    let b = window_rect(n, to % n, width, height).unwrap_or(Rect::new(0, 0, 0, 0));
    [a, b]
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

/// **`KT-880`** — IME native (preedit hiển thị ở status bar; **không** vào cây/`seq`/audit).
/// `preedit` rỗng = không có preedit; `mode` là `Off/Telex/VNI` của service native.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ImeView<'a> {
    /// Mode IME đang bật.
    pub mode: ImeMode,
    /// Field kind đang focus (chẩn đoán; `Password` không bao giờ có preedit).
    pub field_kind: FieldKind,
    /// Preedit đang hiển thị (rỗng = không có).
    pub preedit: &'a str,
}

/// Dialog Confirm đang nổi: thuộc panel/index nào (nhãn mục tra từ cây khi vẽ).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ConfirmState {
    /// Panel chứa mục bị hỏi.
    pub panel: usize,
    /// Chỉ số mục trong danh sách chọn được của panel.
    pub index: usize,
}

/// Trạng thái desktop **thường trú** (`KT-830`, tổng quát `KT-883`): focus theo chỉ số cửa
/// sổ trong cây, mục chọn từng cửa sổ, dialog Confirm. Thuần dữ liệu (Copy, không cấp phát)
/// — số cửa sổ/mục do caller truyền vào [`DesktopState::on_key`] (từ cây thật); máy trạng thái
/// bão hoà ở biên và **không hard-code 3**: focus vòng `0..counts.len()`, mảng chọn tối đa
/// [`MAX_WINDOWS`] (cửa sổ ngoài trần vẫn được renderer vẽ nhưng không giữ selection).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DesktopState {
    /// Cửa sổ đang focus (0..số cửa sổ trong cây).
    pub focus: usize,
    /// Mục chọn hiện tại của từng cửa sổ (chỉ số vào danh sách chọn được của cửa sổ đó).
    pub selected: [usize; MAX_WINDOWS],
    /// Dialog Confirm đang nổi, nếu có (modal: phím khác Enter/Esc bị nuốt).
    pub confirm: Option<ConfirmState>,
    /// **`KT-840`** — vị trí con trỏ (pixel `(x, y)`) khi có thiết bị trỏ; `None` = không vẽ
    /// (pixel giữ nguyên văn đường `KT-830` cũ). Caller đặt từ event tablet (`PointerState`).
    pub pointer: Option<(u16, u16)>,
}

impl DesktopState {
    /// Focus ở cửa sổ đầu, chưa chọn gì, không dialog.
    pub const fn new() -> Self {
        Self {
            focus: 0,
            selected: [0; MAX_WINDOWS],
            confirm: None,
            pointer: None,
        }
    }

    /// Thi hành một phím; `counts[p]` = số mục chọn được của cửa sổ `p` hiện tại, độ dài mảng
    /// là số cửa sổ `Window` trong cây (không giới hạn 3).
    /// Trả `None` khi phím không đổi trạng thái (đã ở biên, Esc không dialog, cửa sổ rỗng,
    /// hoặc dialog modal nuốt phím khác) — caller quyết định có chuyển phím xuống shell
    /// hay không dựa trên [`UiKey`] + ngữ cảnh của chính nó.
    pub fn on_key(&mut self, key: UiKey, counts: &[usize]) -> Option<UiAction> {
        let n = counts.len().min(MAX_WINDOWS);
        if n == 0 || self.focus >= n {
            self.focus = 0;
        }
        for (i, slot) in self.selected.iter_mut().enumerate() {
            let c = if i < n { counts[i] } else { 0 };
            if c == 0 {
                *slot = 0;
            } else if *slot >= c {
                *slot = c - 1;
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
        let panel = self.focus;
        let count = counts.get(panel).copied().unwrap_or(0);
        if n == 0 {
            return None;
        }
        match key {
            UiKey::Tab => {
                let from = self.focus;
                self.focus = (from + 1) % n;
                Some(UiAction::FocusChanged {
                    from,
                    to: self.focus,
                })
            }
            UiKey::Up => {
                if count == 0 || self.selected[panel] == 0 {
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
                if count == 0 || self.selected[panel] + 1 >= count {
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
                if count == 0 {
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
/// nhãn **cửa sổ + mục** bị hỏi tra từ cây (không hard-code tên panel), chân phím Enter/Esc.
/// Dùng chung cho đường cấp phát và 0-heap (0 cấp phát).
fn draw_confirm<N: NodeView + ?Sized>(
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
    body.push(window_label(nodes, confirm.panel).unwrap_or("Unknown"));
    body.push(": ");
    let item_label = window_item_id(nodes, confirm.panel, confirm.index)
        .and_then(|id| nodes.get_node(id))
        .and_then(|n| n.label.as_deref())
        .unwrap_or("item");
    body.push(item_label);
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

/// **`KT-883`** — desktop **generic theo Role/Action**, bỏ hard-code 3 panel: mọi
/// `Role::Window` trong cây (thứ tự/z-order theo nguồn nút) được vẽ vào [`window_rect`] của
/// nó; cửa sổ thứ 4/N hiện tự động, cây không Window ⇒ 0 panel (không placeholder tên cứng).
/// Mỗi nút con vẽ theo `Role` cố định (`Window/List/ListItem/Button/TextField/Label/Group/
/// Terminal/Unknown`); TextField nhận [`FieldView`] (focus/preedit/cursor/selection).
/// `editor = Some` ⇒ Editor vẽ trong cửa sổ đầu có mục `actions` (Files — không dò tên).
/// Cùng pixel với [`render_desktop_static_view`] (host test so từng byte).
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
    render_desktop_view(fb, width, height, stride, nodes, title, state, editor, None)
}

/// **`KT-883`** — bản có trạng thái `TextField` (protocol input) cho đường cấp phát.
#[allow(clippy::too_many_arguments)]
pub fn render_desktop_view(
    fb: &mut [u8],
    width: usize,
    height: usize,
    stride: usize,
    nodes: &[Node],
    title: &str,
    state: &DesktopState,
    editor: Option<&EditorPane<'_>>,
    field: Option<&FieldView<'_>>,
) -> Result<DesktopStats, RenderError> {
    render_desktop_with_ime(
        fb, width, height, stride, nodes, title, state, editor, field, None,
    )
}

/// **`KT-880`** — như [`render_desktop_view`] nhưng kèm [`ImeView`] (mode/preedit ở status bar).
#[allow(clippy::too_many_arguments)]
pub fn render_desktop_with_ime(
    fb: &mut [u8],
    width: usize,
    height: usize,
    stride: usize,
    nodes: &[Node],
    title: &str,
    state: &DesktopState,
    editor: Option<&EditorPane<'_>>,
    field: Option<&FieldView<'_>>,
    ime: Option<&ImeView<'_>>,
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

    let n = window_count(nodes);
    let editor_win = editor.and_then(|_| editor_target_window(nodes, n));
    let mut stats = DesktopStats {
        windows: 0,
        panels: 0,
        nodes_seen: 0,
        dirty,
        confirm: state.confirm.is_some(),
    };
    for panel in 0..n {
        let Some(rect) = window_rect(n, panel, width, height) else {
            continue;
        };
        let Some(win) = nodes.window_at(panel) else {
            continue;
        };
        let focused = state.focus == panel;
        let selected = window_item_id(
            nodes,
            panel,
            state.selected.get(panel).copied().unwrap_or(0),
        );
        if editor_win == Some(panel) {
            if let Some(pane) = editor {
                stats.nodes_seen += draw_editor(fb, width, height, stride, rect, focused, pane)?;
            } else {
                stats.nodes_seen += draw_window(
                    fb, width, height, stride, nodes, win, rect, focused, selected, field,
                )?;
            }
        } else {
            stats.nodes_seen += draw_window(
                fb, width, height, stride, nodes, win, rect, focused, selected, field,
            )?;
        }
        stats.windows += 1;
        stats.panels += 1;
        stats.dirty = rect_union(stats.dirty, rect);
    }

    // Status bar: focus + nhãn cửa sổ + mục chọn + trạng thái Confirm (hoặc Editor).
    let srect = status_rect(width, height);
    fill_rect(fb, width, height, stride, srect, COLOR_STATUS_BG)?;
    let status_w = (srect.width as usize).saturating_sub(PAD * 2) / GLYPH16_W;
    let status = status_line(nodes, state, status_w, editor, ime);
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
    /// Cửa sổ thứ `index` theo thứ tự nguồn/z-order (không giới hạn 3).
    fn window_at(&self, index: usize) -> Option<&Node>;
    /// Số cửa sổ (`Role::Window`) hiện có — mặc định đếm tới khi `window_at` hết.
    fn window_count(&self) -> usize {
        let mut n = 0usize;
        while self.window_at(n).is_some() {
            n += 1;
        }
        n
    }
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
/// `edit <tệp><* nếu dirty> <trạng thái>`; bình thường: `focus=… <nhãn cửa sổ từ cây> sel=…
/// [confirm=open]` (không hard-code tên panel).
fn status_line<N: NodeView + ?Sized>(
    nodes: &N,
    state: &DesktopState,
    cols: usize,
    editor: Option<&EditorPane<'_>>,
    ime: Option<&ImeView<'_>>,
) -> ClipBuf {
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
        let label = window_label(nodes, state.focus).unwrap_or("Unknown");
        let sel = state.selected.get(state.focus).copied().unwrap_or(0);
        let _ = core::fmt::write(
            &mut out,
            format_args!(
                "focus={} {} sel={}{}",
                state.focus,
                label,
                sel,
                if state.confirm.is_some() {
                    " confirm=open"
                } else {
                    ""
                }
            ),
        );
    }
    if let Some(view) = ime {
        let mode = match view.mode {
            ImeMode::Off => "off",
            ImeMode::Telex => "telex",
            ImeMode::Vni => "vni",
        };
        let _ = core::fmt::write(&mut out, format_args!(" ime={mode}"));
        if !view.preedit.is_empty() {
            let _ = core::fmt::write(&mut out, format_args!(" [{}]", view.preedit));
        }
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

/// Bản 0-heap của [`draw_node`]: cùng style/đo theo Role; `TextField` dùng chung
/// [`draw_text_field`], `List`/`Group` đệ quy con thụt một glyph.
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
    field: Option<&FieldView<'_>>,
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
        Role::List | Role::Group => {
            if clipped {
                return y;
            }
            let mut head = ClipBuf::new(text_w);
            let label = node.label.as_deref().unwrap_or("");
            if node.role == Role::List {
                head.push("[] ");
                head.push(label);
            } else {
                head.push("{");
                head.push(label);
                head.push("}");
            }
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
                        field,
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
        Role::TextField => {
            draw_text_field(fb, width, height, stride, node, x, y, text_w, bottom, field)
        }
        Role::Button => {
            if !clipped {
                let mut text = ClipBuf::new(text_w);
                text.push("[");
                text.push(node.label.as_deref().unwrap_or(""));
                text.push("]");
                try_text(
                    fb,
                    width,
                    height,
                    stride,
                    x,
                    y,
                    text.as_str(),
                    COLOR_FG_TOP,
                    COLOR_EDGE,
                );
            }
            y + GLYPH16_H
        }
        Role::Label | Role::Unknown(_) => {
            if !clipped {
                let mut text = ClipBuf::new(text_w);
                text.push(node.label.as_deref().unwrap_or(""));
                if !value_empty(&node.value) {
                    text.push(": ");
                    with_value(&node.value, |v| text.push(v));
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
    field: Option<&FieldView<'_>>,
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
            field,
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
/// **`KT-842`** — `editor = Some` vẽ Editor trong cửa sổ Files (cùng pixel với `render_desktop`).
/// **`KT-883`** — mọi cửa sổ theo cây; `render_desktop_static_view` nhận thêm [`FieldView`].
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
    render_desktop_static_view(fb, width, height, stride, nodes, title, state, editor, None)
}

/// **`KT-883`** — bản 0-heap có trạng thái `TextField` (protocol input: focus/preedit/cursor/
/// selection); cùng công thức layout [`window_rect`] cho N cửa sổ, cùng style theo Role.
#[allow(clippy::too_many_arguments)]
pub fn render_desktop_static_view<N: NodeView + ?Sized>(
    fb: &mut [u8],
    width: usize,
    height: usize,
    stride: usize,
    nodes: &N,
    title: &str,
    state: &DesktopState,
    editor: Option<&EditorPane<'_>>,
    field: Option<&FieldView<'_>>,
) -> Result<DesktopStats, RenderError> {
    render_desktop_static_with_ime(
        fb, width, height, stride, nodes, title, state, editor, field, None,
    )
}

/// **`KT-880`** — bản 0-heap của [`render_desktop_with_ime`] (dùng cho guest `termsrv_desktop`).
#[allow(clippy::too_many_arguments)]
pub fn render_desktop_static_with_ime<N: NodeView + ?Sized>(
    fb: &mut [u8],
    width: usize,
    height: usize,
    stride: usize,
    nodes: &N,
    title: &str,
    state: &DesktopState,
    editor: Option<&EditorPane<'_>>,
    field: Option<&FieldView<'_>>,
    ime: Option<&ImeView<'_>>,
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

    let n = nodes.window_count();
    let editor_win = editor.and_then(|_| editor_target_window(nodes, n));
    let mut stats = DesktopStats {
        windows: 0,
        panels: 0,
        nodes_seen: 0,
        dirty,
        confirm: state.confirm.is_some(),
    };
    for panel in 0..n {
        let Some(rect) = window_rect(n, panel, width, height) else {
            continue;
        };
        let Some(win) = nodes.window_at(panel) else {
            continue;
        };
        let focused = state.focus == panel;
        let selected = window_item_id(
            nodes,
            panel,
            state.selected.get(panel).copied().unwrap_or(0),
        );
        if editor_win == Some(panel) {
            if let Some(pane) = editor {
                stats.nodes_seen +=
                    static_draw_editor(fb, width, height, stride, rect, focused, pane)?;
            } else {
                stats.nodes_seen += static_draw_window(
                    fb, width, height, stride, nodes, win, rect, focused, selected, field,
                )?;
            }
        } else {
            stats.nodes_seen += static_draw_window(
                fb, width, height, stride, nodes, win, rect, focused, selected, field,
            )?;
        }
        stats.windows += 1;
        stats.panels += 1;
        stats.dirty = rect_union(stats.dirty, rect);
    }

    let srect = status_rect(width, height);
    fill_rect(fb, width, height, stride, srect, COLOR_STATUS_BG)?;
    let status_w = (srect.width as usize).saturating_sub(PAD * 2) / GLYPH16_W;
    let status = status_line(nodes, state, status_w, editor, ime);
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
    draw_pointer(fb, width, height, stride, state.pointer);
    Ok(stats)
}

/// Đích của một cú click chuột (`KT-840`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UiHit {
    /// Click vào một panel (đổi focus).
    Panel {
        /// Chỉ số cửa sổ trong cây (0..N, không giới hạn 3).
        panel: usize,
    },
    /// Click vào một mục chọn được của panel (chọn mục — có thể kèm đổi focus).
    Item {
        /// Chỉ số cửa sổ trong cây (0..N).
        panel: usize,
        /// Chỉ số mục theo thứ tự cây (`window_item_id`).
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
    let n = nodes.window_count();
    let editor_win = editor.and_then(|_| editor_target_window(nodes, n));
    for panel in 0..n {
        let Some(rect) = window_rect(n, panel, width, height) else {
            continue;
        };
        if px < rect.x || py < rect.y || px >= rect.right() || py >= rect.bottom() {
            continue;
        }
        if editor_win == Some(panel) {
            return Some(UiHit::Panel { panel });
        }
        if let Some(hit) = hit_panel(nodes, panel, rect, py) {
            return Some(hit);
        }
        return Some(UiHit::Panel { panel });
    }
    None
}

/// Duyệt con của một cửa sổ/container theo **cùng** luật đo với `static_draw_node`:
/// `TextField` chiếm [`FIELD_ADVANCE`], `Group`/`List` đệ quy con thụt một glyph, `ListItem`/
/// `Button` là mục chọn được (đếm `index`). Trả hit (nếu `py` trúng mục) + `yy` cuối.
#[allow(clippy::too_many_arguments)]
fn hit_walk<N: NodeView + ?Sized>(
    nodes: &N,
    children: &[NodeId],
    text_w: usize,
    mut yy: usize,
    bottom: usize,
    py: u32,
    panel: usize,
    index: &mut usize,
) -> (Option<UiHit>, usize) {
    for cid in children {
        let Some(child) = nodes.get_node(*cid) else {
            continue;
        };
        match child.role {
            Role::List | Role::Group => {
                if yy + GLYPH16_H > bottom {
                    continue;
                }
                yy += GLYPH16_H;
                let child_w = text_w.saturating_sub(1);
                let (hit, next) = hit_walk(
                    nodes,
                    &child.children,
                    child_w,
                    yy,
                    bottom,
                    py,
                    panel,
                    index,
                );
                yy = next;
                if hit.is_some() {
                    return (hit, yy);
                }
            }
            Role::ListItem | Role::Button => {
                let visible = yy + GLYPH16_H <= bottom;
                if visible && (py as usize) >= yy && (py as usize) < yy + GLYPH16_H {
                    return (
                        Some(UiHit::Item {
                            panel,
                            index: *index,
                        }),
                        yy + GLYPH16_H,
                    );
                }
                *index += 1;
                yy += GLYPH16_H;
            }
            Role::TextField => {
                yy += FIELD_ADVANCE;
            }
            Role::Terminal => {
                yy += terminal_advance(&child.value, text_w, yy, bottom);
            }
            _ => {
                yy += GLYPH16_H;
            }
        }
    }
    (None, yy)
}

/// Hàng mục trong panel chứa `py` (nếu có) — phần còn lại là click vào panel.
fn hit_panel<N: NodeView + ?Sized>(nodes: &N, panel: usize, rect: Rect, py: u32) -> Option<UiHit> {
    let win = nodes.window_at(panel)?;
    let text_w = (rect.width as usize).saturating_sub(PAD * 2) / GLYPH16_W;
    let bottom = (rect.y as usize + rect.height as usize).saturating_sub(4);
    let yy = rect.y as usize + HEADER;
    let mut index = 0usize;
    hit_walk(
        nodes,
        &win.children,
        text_w,
        yy,
        bottom,
        py,
        panel,
        &mut index,
    )
    .0
}
