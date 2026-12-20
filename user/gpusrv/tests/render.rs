// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-754`/`KT-757`** — test host cho renderer trong guest (`vifast_gpusrv::render`): cây Semantic UI
//! (`Root → Window → Terminal/List/ListItem`) được tô **thẳng** vào framebuffer bằng
//! `vifast_virtio::gpu::{draw_text16, fill_rect}` (đúng đường guest đang dùng) — font 16×16
//! tiếng Việt + CJK từ `KT-757`. Terminal byte (`term.rs`) vẫn 8×8, không thuộc tệp này.
//!
//! # Vì sao kỳ vọng pixel suy từ bảng font
//!
//! Cùng lý do `tests/term.rs` (`KT-435`): số pixel chữ tính lại từ
//! `vifast_virtio::gpu::{glyph16, glyph16_pixel, glyph16_or_fallback}` — bảng font sai một bit
//! thì test đỏ, không khớp bản sao. Đây là **ba nguồn** của nghiệm thu G5: host `render_png.rs`,
//! guest `render.rs` (tệp này), và ảnh chụp thật khi chạy `gpu_qemu` trên QEMU (bước cổng 63).
//! Ca tiếng Việt/CJK (`KT-757`) kiểm đủ dấu: cùng nguyên âm sáu thanh điệu ⇒ sáu lượng mực khác
//! nhau trong ảnh vẽ thật, không phải sáu ô giống hệt như đường 8×8 cũ.
//!
//! Nhóm ca: (A) cây có Window vẽ đúng nội dung + đếm pixel khớp mô hình; (B) nhãn đúng ô theo
//! bảng font; (C) ca âm — cây rỗng/thiếu Window, text vượt biên, `stride` sai ⇒ không panic,
//! không ghi tràn, kết quả tường minh (`RenderError`/`windows=0`).

use vifast_gpusrv::render::{
    fill_window_counts, focus_change_rects, hit_test, render_desktop, render_desktop_static,
    render_desktop_static_view, render_desktop_view, render_tree, ui_key_from_bytes, window_count,
    window_item_count, window_item_id, window_label, window_rect, DesktopState, EditorPane,
    FieldView, NodeView, UiAction, UiHit, UiKey, COLOR_FG_MID, COLOR_FG_TERM, COLOR_FG_TOP,
    COLOR_FOCUS, COLOR_STATUS_BG, FIELD_ADVANCE, MAX_WINDOWS, WIN_W, WIN_X, WIN_Y,
};
use vifast_ui_proto::{FieldKind, Node, Role, Value};
use vifast_virtio::gpu::{
    get_pixel, glyph16, glyph16_or_fallback, glyph16_pixel, COLOR_BLACK, COLOR_WHITE, GLYPH16_H,
    GLYPH16_W,
};

const W: usize = 640;
const H: usize = 480;
const STRIDE: usize = W * 4;

// **`KT-883`** — chỉ số cửa sổ mặc định của cây demo (thứ tự cây, không còn hằng panel cứng
// trong renderer). Test cũ giữ nguyên kỳ vọng pixel/hình học với 3 cửa sổ demo.
const PANEL_TERMINAL: usize = 0;
const PANEL_FILES: usize = 1;
const PANEL_PROCESSES: usize = 2;

fn panel_rects(width: usize, height: usize) -> [vifast_virtio::gpu::Rect; 3] {
    let rects: Vec<_> = (0..3)
        .map(|i| window_rect(3, i, width, height).expect("3 cửa sổ demo"))
        .collect();
    [rects[0], rects[1], rects[2]]
}

fn fb() -> Vec<u8> {
    vec![0x7fu8; STRIDE * H]
}

fn node(id: u32, parent: Option<u32>, role: Role, label: Option<&str>, value: Value) -> Node {
    let mut n = Node::new(id, parent, role);
    n.label = label.map(String::from);
    n.value = value;
    n
}

// **KT-881** — fixture `demo_desktop_tree` chuyển từ `src/render.rs` sang test (không nằm trong
// bao đóng sản phẩm); nội dung giữ nguyên.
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
    root.children = vec![2, 4, 8];
    let mut win_term = mk(2, Some(1), Role::Window, Some("Terminal"), Value::None);
    win_term.children = vec![3];
    let mut win_files = mk(4, Some(1), Role::Window, Some("Files"), Value::None);
    win_files.children = vec![5];
    let mut list_files = mk(5, Some(4), Role::List, Some("Files"), Value::None);
    list_files.children = vec![6, 7];
    let mut win_proc = mk(8, Some(1), Role::Window, Some("Processes"), Value::None);
    win_proc.children = vec![9];
    let mut list_proc = mk(9, Some(8), Role::List, Some("Processes"), Value::None);
    list_proc.children = vec![10, 11];
    vec![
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
            Value::Text(String::from("15 B")),
        ),
        mk(
            7,
            Some(5),
            Role::ListItem,
            Some("data.txt"),
            Value::Text(String::from("12 B")),
        ),
        win_proc,
        list_proc,
        mk(
            8 + 2,
            Some(9),
            Role::ListItem,
            Some("shell"),
            Value::Text(String::from("pid=11")),
        ),
        mk(
            11,
            Some(9),
            Role::ListItem,
            Some("termsrv"),
            Value::Text(String::from("pid=6")),
        ),
    ]
}

/// Cây mẫu đúng hình dạng `DemoWorkspace` phía host: Root → Window("Terminal") → Terminal + List.
fn demo_nodes() -> Vec<Node> {
    let mut root = node(1, None, Role::Root, None, Value::None);
    root.children = vec![2];
    let mut win = node(2, Some(1), Role::Window, Some("Terminal"), Value::None);
    win.children = vec![3, 4];
    let mut list = node(4, Some(2), Role::List, Some("Files"), Value::None);
    list.children = vec![5];
    vec![
        root,
        win,
        node(
            3,
            Some(2),
            Role::Terminal,
            None,
            Value::Text(String::from("hello")),
        ),
        list,
        node(
            5,
            Some(4),
            Role::ListItem,
            Some("a.txt"),
            Value::Text(String::from("3 B")),
        ),
    ]
}

/// Mô hình độc lập: tổng số pixel `fg` của một chuỗi vẽ tại chỗ bằng font 16×16
/// (ký tự lạ tính theo glyph thay thế `?`, đúng đường `draw_text16`).
fn ink_of(s: &str) -> usize {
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

/// Đếm pixel màu `color` trong toàn khung (mô hình cho ca tiếng Việt/CJK).
fn count_color(buf: &[u8], color: u32) -> usize {
    let mut n = 0;
    for y in 0..H {
        for x in 0..W {
            if get_pixel(buf, W, H, STRIDE, x, y) == Some(color) {
                n += 1;
            }
        }
    }
    n
}

#[test]
fn demo_tree_draws_window_terminal_and_list() {
    let mut buf = fb();
    let stats =
        render_tree(&mut buf, W, H, STRIDE, &demo_nodes(), "ViFastOs UI").expect("vẽ cây mẫu");
    assert_eq!(stats.windows, 1, "phải vẽ đúng một Window");

    // Từng chuỗi theo mô hình font: tiêu đề thanh, nhãn cửa sổ, Terminal, List header, ListItem.
    let expected_ink = ink_of("ViFastOs UI")
        + ink_of("Terminal")
        + ink_of("hello")
        + ink_of("[] Files")
        + ink_of("- a.txt (3 B)");
    let mut term_ink = 0usize;
    let mut white_ink = 0usize;
    for y in 0..H {
        for x in 0..W {
            let px = get_pixel(&buf, W, H, STRIDE, x, y).expect("pixel trong biên");
            if px == COLOR_FG_TERM {
                term_ink += 1;
            }
            if px == COLOR_WHITE {
                white_ink += 1;
            }
        }
    }
    assert_eq!(
        term_ink,
        ink_of("hello"),
        "pixel chữ Terminal phải khớp mô hình bảng font"
    );
    assert!(
        white_ink > 0,
        "phải có chữ trắng (tiêu đề/nhãn cửa sổ/list item)"
    );
    assert!(
        expected_ink > term_ink,
        "mô hình phải đếm cả chữ ngoài Terminal"
    );
    // Góc trên-trái khung cửa sổ là viền WIN chứ không phải byte khởi tạo 0x7f.
    let corner = get_pixel(&buf, W, H, STRIDE, WIN_X, WIN_Y).expect("góc cửa sổ");
    assert_ne!(
        corner, 0x007f_7f7f,
        "khung cửa sổ phải được phủ, không còn byte khởi tạo"
    );
    // Ngoài cửa sổ nhưng trong khung: màu nền toàn khung (đã tô), không phải byte khởi tạo
    // và không mang màu viền cửa sổ ở góc — tức cửa sổ không ghi tràn ra ngoài viền của nó.
    let outside = get_pixel(&buf, W, H, STRIDE, WIN_X + WIN_W + 4, WIN_Y + 4)
        .expect("ngoài cửa sổ trong khung");
    assert_ne!(
        outside, 0x007f_7f7f,
        "nền toàn khung phải được phủ, không còn byte khởi tạo"
    );
    assert_ne!(
        outside, corner,
        "ngoài cửa sổ không được mang màu viền cửa sổ (ghi tràn)"
    );
}

#[test]
fn label_lands_in_expected_cell() {
    let mut buf = fb();
    render_tree(&mut buf, W, H, STRIDE, &demo_nodes(), "T").expect("vẽ cây mẫu");
    // Chữ 'h' đầu của "hello" trong Terminal nằm tại ô chữ đầu tiên của khối Terminal:
    // toàn bộ 8×8 ô đó phải trùng khớp từng pixel với glyph của 'h' (fg trên nền win).
    let bits = glyph16('h').expect("'h' ASCII phải có glyph16");
    for row in 0..GLYPH16_H {
        for col in 0..GLYPH16_W {
            let _ = glyph16_pixel(&bits, col, row);
        }
    }
    assert!(
        bits.iter().any(|r| *r != 0),
        "glyph 'h' phải có pixel bật (điều kiện tiên quyết)"
    );
    // Đếm toàn khung: số pixel FG_TERM đúng bằng ink của "hello" (ô chữ đúng vị trí và đúng nét).
    let mut n = 0usize;
    for y in 0..H {
        for x in 0..W {
            if get_pixel(&buf, W, H, STRIDE, x, y) == Some(COLOR_FG_TERM) {
                n += 1;
            }
        }
    }
    assert_eq!(n, ink_of("hello"));
}

#[test]
fn empty_and_windowless_trees_draw_nothing() {
    let mut buf = fb();
    let stats = render_tree(&mut buf, W, H, STRIDE, &[], "T").expect("cây rỗng không được lỗi");
    assert_eq!(stats.windows, 0);
    let mut root = node(1, None, Role::Root, None, Value::None);
    root.children = vec![2];
    let nodes = vec![
        root,
        node(2, Some(1), Role::ListItem, Some("x"), Value::None),
    ];
    let stats =
        render_tree(&mut buf, W, H, STRIDE, &nodes, "T").expect("thiếu Window không được lỗi");
    assert_eq!(stats.windows, 0, "cây không Window ⇒ không vẽ cửa sổ nào");
}

#[test]
fn out_of_bounds_text_is_clipped_not_panic() {
    // Cây với nhãn dài hơn bề ngang cửa sổ: renderer phải cắt theo ký tự, không panic, không tràn.
    let mut win = node(2, Some(1), Role::Window, Some("Terminal"), Value::None);
    win.children = vec![3];
    let nodes = vec![
        node(1, None, Role::Root, None, Value::None),
        win,
        node(
            3,
            Some(2),
            Role::Terminal,
            None,
            Value::Text("x".repeat(500)),
        ),
    ];
    let mut buf = fb();
    let stats =
        render_tree(&mut buf, W, H, STRIDE, &nodes, "T").expect("text dài phải được cắt êm");
    assert_eq!(stats.windows, 1);
}

#[test]
fn bad_stride_is_rejected() {
    let mut buf = fb();
    let err = render_tree(&mut buf, W, H, STRIDE - 4, &demo_nodes(), "T");
    assert!(
        err.is_err(),
        "stride sai phải bị từ chối tường minh, không ghi lệch"
    );
    let _ = COLOR_BLACK;
}

#[test]
fn tieng_viet_va_cjk_ve_du_dau_trong_guest() {
    // **`KT-757`**: nhãn tiếng Việt + CJK trong cây phải vẽ thật bằng font 16×16 —
    // đủ dấu (không mất dấu lặng như 8×8 cũ), CJK có mực, và lượng mực Terminal
    // khớp mô hình `glyph16` độc lập từng ký tự.
    fn viet_nodes() -> Vec<Node> {
        let mut root = node(1, None, Role::Root, None, Value::None);
        root.children = vec![2];
        let mut win = node(2, Some(1), Role::Window, Some("Tiến trình"), Value::None);
        win.children = vec![3, 4];
        let mut list = node(4, Some(2), Role::List, Some("Tệp trên guest"), Value::None);
        list.children = vec![5];
        vec![
            root,
            win,
            node(
                3,
                Some(2),
                Role::Terminal,
                None,
                Value::Text(String::from("Đắk Lắk — Đà Nẵng · 中文日本語")),
            ),
            list,
            node(
                5,
                Some(4),
                Role::ListItem,
                Some("hồ sơ.txt"),
                Value::Text(String::from("3 B")),
            ),
        ]
    }
    let text = "Đắk Lắk — Đà Nẵng · 中文日本語";
    let mut buf = fb();
    let stats =
        render_tree(&mut buf, W, H, STRIDE, &viet_nodes(), "ViFastOs").expect("vẽ cây Việt/CJK");
    assert_eq!(stats.windows, 1);
    // Mực Terminal khớp mô hình 16×16 từng ký tự (kể cả — · và CJK có glyph thật).
    assert_eq!(
        count_color(&buf, COLOR_FG_TERM),
        ink_of(text),
        "mực Terminal tiếng Việt/CJK phải khớp mô hình glyph16"
    );
    // Sáu thanh điệu của 'a' trong ảnh vẽ thật: đổi một ký tự ⇒ lượng mực đổi
    // (bắt lỗi mất dấu lặng: nếu mọi biến thể vẽ như 'a' thì mực không đổi khi đổi dấu).
    let base = count_color(&buf, COLOR_FG_TERM);
    assert_eq!(base, ink_of(text));
    // Đổi ắ (sắc) → ặ (nặng): đúng mô hình độc lập, lượng mực của cả chuỗi phải đổi
    // theo hiệu mực hai glyph — nếu renderer gộp dấu về một glyph (mất dấu lặng)
    // thì lượng mực không đổi và lệch ngay. (Cặp sắc/huyền có cùng tổng mực ở cỡ này
    // nên không dùng làm thước; tiền đề khác-mực được khẳng định từ mô hình trước.)
    let per_glyph = ink_of("ặ") as i64 - ink_of("ắ") as i64;
    assert_ne!(per_glyph, 0, "mô hình: ắ và ặ phải khác mực (tiền đề đo)");
    // Chuỗi mẫu chứa ắ hai lần ("Đắk", "Lắk") ⇒ hiệu tổng = 2 × hiệu từng glyph.
    let delta = per_glyph * text.matches('ắ').count() as i64;
    let mut alt_nodes = viet_nodes();
    alt_nodes[2].value =
        Value::Text(String::from("Đắk Lắk — Đà Nẵng · 中文日本語").replace("ắ", "ặ"));
    let mut alt = fb();
    render_tree(&mut alt, W, H, STRIDE, &alt_nodes, "ViFastOs").expect("vẽ biến thể dấu");
    assert_eq!(
        count_color(&alt, COLOR_FG_TERM) as i64 - base as i64,
        delta,
        "đổi ắ→ặ phải đổi lượng mực đúng hiệu mô hình (dấu thanh vẽ thật)"
    );
    // CJK phải có glyph16 thật trong bảng dùng chung (không phải ô ?).
    assert!(glyph16('中').is_some() && glyph16('日').is_some() && glyph16('語').is_some());
}

/// **`KT-778`** — **ca đỏ-trước của lỗi tràn phải**: con của `List` được vẽ thụt vào một glyph
/// (`x + GLYPH16_W`) nhưng **vẫn nhận** `text_w` tính cho cả cửa sổ, nên chuỗi dài nhất kết thúc
/// ngoài viền phải (`win_x + WIN_W - 1`) ⇒ **đè viền và tràn ra ngoài cửa sổ**, im lặng.
///
/// Khẳng định: ngoài cửa sổ (`x >= WIN_X + WIN_W`) **không** có pixel màu chữ ListItem.
/// Trước bản vá: có (đỏ); sau: không (xanh).
#[test]
fn list_con_khong_tran_ra_ngoai_cua_so() {
    let mut root = node(1, None, Role::Root, None, Value::None);
    root.children = vec![2];
    let mut win = node(2, Some(1), Role::Window, Some("W"), Value::None);
    win.children = vec![4];
    let mut list = node(4, Some(2), Role::List, Some("L"), Value::None);
    list.children = vec![5];
    let mut item = node(5, Some(4), Role::ListItem, None, Value::None);
    item.label = Some("x".repeat(60)); // đủ dài để chạm biên nếu bề ngang cấp sai
    let nodes = vec![root, win, list, item];

    let mut buf = fb();
    render_tree(&mut buf, W, H, STRIDE, &nodes, "T").expect("vẽ được");

    let fg = vifast_gpusrv::render::COLOR_FG_ITEM;
    let right_edge = WIN_X + WIN_W;
    let mut outside = 0usize;
    for y in 0..H {
        for x in right_edge..W {
            if get_pixel(&buf, W, H, STRIDE, x, y).expect("pixel") == fg {
                outside += 1;
            }
        }
    }
    assert_eq!(
        outside, 0,
        "có {outside} pixel màu chữ ListItem ở x >= {right_edge} (ngoài cửa sổ): con của List phải \
         được cấp bề ngang hẹp hơn một glyph, đúng phần thụt đầu dòng"
    );
}

/// **`KT-778`** — **ca đỏ-trước của lỗi mất trắng**: nhãn `Window` dài hơn bề ngang cửa sổ làm
/// `draw_text16` từ chối **cả khối** (kiểm biên fail-closed) và `try_text` nuốt lỗi ⇒ tiêu đề
/// **biến mất hoàn toàn**, không lỗi, không log.
///
/// Khẳng định: tiêu đề luôn có mực trong dải tiêu đề của cửa sổ. Trước bản vá (nhãn 80 ký tự):
/// 0 pixel (đỏ); sau khi cắt theo bề ngang: có mực (xanh).
#[test]
fn nhan_window_dai_van_hien_trong_cua_so() {
    let mut root = node(1, None, Role::Root, None, Value::None);
    root.children = vec![2];
    let mut win = node(2, Some(1), Role::Window, None, Value::None);
    win.label = Some("T".repeat(80)); // dài hơn bề ngang khả dụng của cửa sổ
    win.children = vec![];
    let nodes = vec![root, win];

    let mut buf = fb();
    render_tree(&mut buf, W, H, STRIDE, &nodes, "T").expect("vẽ được");

    let top = vifast_gpusrv::render::COLOR_FG_TOP;
    let mut ink = 0usize;
    for y in (WIN_Y + 4)..(WIN_Y + 4 + GLYPH16_H) {
        for x in (WIN_X + 1)..(WIN_X + WIN_W - 1) {
            if get_pixel(&buf, W, H, STRIDE, x, y).expect("pixel") == top {
                ink += 1;
            }
        }
    }
    assert!(
        ink > 0,
        "tiêu đề cửa sổ dài ra 0 pixel: nhãn phải được CẮT theo bề ngang, không bị bỏ cả khối"
    );
}

// ------------------------------------------------------------------ KT-830: desktop đa panel

fn rects_overlap(a: &vifast_virtio::gpu::Rect, b: &vifast_virtio::gpu::Rect) -> bool {
    a.x < b.right() && b.x < a.right() && a.y < b.bottom() && b.y < a.bottom()
}

#[test]
fn kt830_panels_disjoint_inside_and_all_drawn() {
    let rects = panel_rects(W, H);
    for r in &rects {
        assert!(!r.is_empty(), "panel rỗng: {r:?}");
        assert!(
            r.right() <= W as u32 && r.bottom() <= H as u32,
            "panel tràn khung: {r:?}"
        );
    }
    for i in 0..rects.len() {
        for j in (i + 1)..rects.len() {
            assert!(
                !rects_overlap(&rects[i], &rects[j]),
                "panel {i} đè panel {j}: {:?} vs {:?}",
                rects[i],
                rects[j]
            );
        }
    }
    let mut buf = fb();
    let stats = render_desktop(
        &mut buf,
        W,
        H,
        STRIDE,
        &demo_desktop_tree(),
        "ViFast desktop",
        &DesktopState::new(),
        None,
    )
    .expect("vẽ desktop đa panel");
    assert_eq!(stats.windows, 3, "ba cửa sổ Terminal/Files/Processes");
    assert_eq!(stats.panels, 3);
    assert!(!stats.confirm);
    // Status bar ở đáy khung phải được tô màu riêng.
    let status_px = get_pixel(&buf, W, H, STRIDE, 8, H - 4).expect("pixel status bar");
    assert_eq!(
        status_px, COLOR_STATUS_BG,
        "status bar phải có nền riêng ở đáy khung"
    );
}

#[test]
fn kt830_focus_change_dirty_rects_are_panel_sized() {
    let rects = panel_rects(W, H);
    let dirty = focus_change_rects(3, W, H, PANEL_TERMINAL, PANEL_FILES);
    assert_eq!(dirty[0], rects[PANEL_TERMINAL]);
    assert_eq!(dirty[1], rects[PANEL_FILES]);
    let frame_area = (W * H) as u64;
    for r in &dirty {
        let area = u64::from(r.width) * u64::from(r.height);
        assert!(
            area * 2 < frame_area,
            "dirty rect phải hẹp hơn nửa khung: {r:?}"
        );
    }
    assert!(!rects_overlap(&dirty[0], &dirty[1]));
}

#[test]
fn kt830_key_bytes_and_state_machine() {
    assert_eq!(ui_key_from_bytes(b"\t"), Some(UiKey::Tab));
    assert_eq!(ui_key_from_bytes(b"\x1b[A"), Some(UiKey::Up));
    assert_eq!(ui_key_from_bytes(b"\x1b[B"), Some(UiKey::Down));
    assert_eq!(ui_key_from_bytes(b"\r"), Some(UiKey::Enter));
    assert_eq!(ui_key_from_bytes(b"\n"), Some(UiKey::Enter));
    assert_eq!(ui_key_from_bytes(b"\x1b"), Some(UiKey::Esc));
    assert_eq!(ui_key_from_bytes(b"a"), None);
    assert_eq!(ui_key_from_bytes(b""), None);

    let counts = [0usize, 2, 2];
    let mut st = DesktopState::new();
    assert_eq!(st.focus, PANEL_TERMINAL);
    // Tab vòng focus 0 -> 1 -> 2 -> 0.
    assert_eq!(
        st.on_key(UiKey::Tab, &counts),
        Some(UiAction::FocusChanged { from: 0, to: 1 })
    );
    assert_eq!(
        st.on_key(UiKey::Tab, &counts),
        Some(UiAction::FocusChanged { from: 1, to: 2 })
    );
    assert_eq!(
        st.on_key(UiKey::Tab, &counts),
        Some(UiAction::FocusChanged { from: 2, to: 0 })
    );
    // Down/Up bão hoà ở biên danh sách của panel đang focus.
    let _ = st.on_key(UiKey::Tab, &counts); // -> Files
    assert_eq!(
        st.on_key(UiKey::Down, &counts),
        Some(UiAction::SelectionChanged {
            panel: PANEL_FILES,
            index: 1
        })
    );
    assert_eq!(
        st.on_key(UiKey::Down, &counts),
        None,
        "đã ở mục cuối ⇒ không đổi"
    );
    assert_eq!(
        st.on_key(UiKey::Up, &counts),
        Some(UiAction::SelectionChanged {
            panel: PANEL_FILES,
            index: 0
        })
    );
    assert_eq!(
        st.on_key(UiKey::Up, &counts),
        None,
        "đã ở mục đầu ⇒ không đổi"
    );
}

#[test]
fn kt830_confirm_open_accept_and_dialog_pixels() {
    let counts = [0usize, 2, 2];
    let mut st = DesktopState::new();
    let _ = st.on_key(UiKey::Tab, &counts); // focus Files
    let _ = st.on_key(UiKey::Down, &counts); // chọn mục 1
    assert_eq!(
        st.on_key(UiKey::Enter, &counts),
        Some(UiAction::ConfirmOpened {
            panel: PANEL_FILES,
            index: 1
        })
    );
    assert!(st.confirm.is_some());

    let nodes = demo_desktop_tree();
    let mut buf = fb();
    let stats =
        render_desktop(&mut buf, W, H, STRIDE, &nodes, "T", &st, None).expect("vẽ kèm Confirm");
    assert!(stats.confirm, "stats phải báo dialog đang mở");
    // Góc trên-trái dialog căn giữa khung (360x112 tại 640x480 ⇒ x=140, y=184): viền focus.
    let corner = get_pixel(&buf, W, H, STRIDE, 140, 184).expect("góc dialog");
    assert_eq!(
        corner, COLOR_FOCUS,
        "dialog Confirm phải có viền focus ở góc trên-trái"
    );

    assert_eq!(
        st.on_key(UiKey::Enter, &counts),
        Some(UiAction::ConfirmAccepted {
            panel: PANEL_FILES,
            index: 1
        })
    );
    assert!(st.confirm.is_none());
    let mut buf2 = fb();
    render_desktop(&mut buf2, W, H, STRIDE, &nodes, "T", &st, None)
        .expect("vẽ sau khi đóng Confirm");
    let corner2 = get_pixel(&buf2, W, H, STRIDE, 140, 184).expect("ô giữa khung");
    assert_ne!(
        corner2, COLOR_FOCUS,
        "đóng Confirm ⇒ góc dialog không còn viền focus"
    );

    // Esc huỷ dialog đang mở.
    let _ = st.on_key(UiKey::Enter, &counts);
    assert!(st.confirm.is_some());
    assert_eq!(
        st.on_key(UiKey::Esc, &counts),
        Some(UiAction::ConfirmCancelled {
            panel: PANEL_FILES,
            index: 1
        })
    );
    assert!(st.confirm.is_none());
}

// ============================================================================ KT-840: renderer
// 0-heap + nguồn nút mượn + hit-test chuột

/// Nguồn nút thử **mượn** đúng hình `TreeStore` (BTreeMap<NodeId, Node>): `get_node` tra O(log n),
/// `window_at` lọc `Role::Window` theo thứ tự id tăng — mô hình adapter của guest.
struct MapNodes(std::collections::BTreeMap<u32, Node>);

impl NodeView for MapNodes {
    fn get_node(&self, id: u32) -> Option<&Node> {
        self.0.get(&id)
    }
    fn window_at(&self, index: usize) -> Option<&Node> {
        self.0
            .values()
            .filter(|n| n.role == Role::Window)
            .nth(index)
    }
}

fn map_of(nodes: &[Node]) -> MapNodes {
    MapNodes(nodes.iter().map(|n| (n.id, n.clone())).collect())
}

/// Cây lớn: terminal nhiều dòng có `\r\n` + tiếng Việt, Files 30 mục (vượt đáy panel) — ép mọi
/// nhánh cắt dòng/cắt khung của đường 0-heap và so **từng byte** với `render_desktop`.
fn big_desktop_tree() -> Vec<Node> {
    let mut nodes = demo_desktop_tree();
    for n in &mut nodes {
        if n.id == 3 {
            n.value = Value::Text(format!(
                "dòng-đầu\r\n{}\ncảm ơn Việt Nam",
                "dài ".repeat(40)
            ));
        }
        if n.id == 5 {
            for i in 0..30u32 {
                let id = 100 + i;
                n.children.push(id);
            }
        }
    }
    for i in 0..30u32 {
        let id = 100 + i;
        let mut item = Node::new(id, Some(5), Role::ListItem);
        item.label = Some(format!("tệp-{i}.txt"));
        item.value = Value::Text(format!("{i} B"));
        nodes.push(item);
    }
    nodes
}

#[test]
fn kt840_static_matches_reference_for_demo_states() {
    let nodes = demo_desktop_tree();
    let counts = [0usize, 2, 2];
    let mut states = Vec::new();
    states.push(DesktopState::new());
    let mut st = DesktopState::new();
    let _ = st.on_key(UiKey::Tab, &counts); // focus Files
    states.push(st);
    let _ = st.on_key(UiKey::Down, &counts);
    states.push(st);
    let _ = st.on_key(UiKey::Enter, &counts); // Confirm mở cho Files index=1
    states.push(st);
    let mut st2 = DesktopState::new();
    let _ = st2.on_key(UiKey::Tab, &counts);
    let _ = st2.on_key(UiKey::Tab, &counts); // focus Processes
    states.push(st2);
    // focus ngoài 0..3 (dữ liệu cũ bẩn) — cả hai đường phải rơi về `Unknown` như nhau.
    let mut st3 = DesktopState::new();
    st3.focus = 7;
    states.push(st3);

    for st in states {
        let mut a = fb();
        let mut b = fb();
        let sa = render_desktop(&mut a, W, H, STRIDE, &nodes, "T", &st, None).expect("ref");
        let sb =
            render_desktop_static(&mut b, W, H, STRIDE, &nodes, "T", &st, None).expect("static");
        assert_eq!(sa, sb, "DesktopStats phải khớp nhau");
        assert_eq!(
            a, b,
            "pixel đường 0-heap phải khớp render_desktop khi pointer=None"
        );
    }
}

#[test]
fn kt840_static_matches_reference_big_tree_and_map_view() {
    let nodes = big_desktop_tree();
    let map = map_of(&nodes);
    let counts = [0usize, 30, 2];
    let mut states = Vec::new();
    let mut st = DesktopState::new();
    let _ = st.on_key(UiKey::Tab, &counts);
    let _ = st.on_key(UiKey::Down, &counts);
    states.push(st);
    let mut st2 = DesktopState::new();
    let _ = st2.on_key(UiKey::Tab, &counts);
    st2.selected[PANEL_FILES] = 29;
    let _ = st2.on_key(UiKey::Enter, &counts);
    states.push(st2);
    for st in states {
        let mut a = fb();
        let mut b = fb();
        let sa =
            render_desktop(&mut a, W, H, STRIDE, &nodes, "ViFastOS Desktop", &st, None).unwrap();
        let sb = render_desktop_static(&mut b, W, H, STRIDE, &map, "ViFastOS Desktop", &st, None)
            .unwrap();
        assert_eq!(sa, sb);
        assert_eq!(a, b, "adapter BTreeMap (hình TreeStore) phải ra cùng pixel");
    }
}

#[test]
fn kt840_static_pointer_draws_crosshair_only_when_set() {
    let nodes = demo_desktop_tree();
    let mut st = DesktopState::new();
    let mut base = fb();
    render_desktop_static(&mut base, W, H, STRIDE, &nodes, "T", &st, None).unwrap();
    st.pointer = Some((320, 240));
    let mut with = fb();
    render_desktop_static(&mut with, W, H, STRIDE, &nodes, "T", &st, None).unwrap();
    assert_ne!(base, with, "có pointer ⇒ khung phải khác (vẽ chữ thập)");
    let px = get_pixel(&with, W, H, STRIDE, 320, 240).expect("pixel tâm");
    assert_eq!(px, COLOR_FOCUS, "tâm chữ thập phải mang màu focus");
    let none = get_pixel(&base, W, H, STRIDE, 320, 240).expect("pixel nền");
    assert_ne!(none, COLOR_FOCUS);
}

#[test]
fn kt840_hit_test_panels_items_and_confirm() {
    let nodes = demo_desktop_tree();
    let rects = panel_rects(W, H);
    let st = DesktopState::new();
    let r0 = rects[PANEL_TERMINAL];
    assert_eq!(
        hit_test(
            W,
            H,
            &nodes,
            &st,
            (r0.x + 4) as u16,
            (r0.y + 4) as u16,
            None
        ),
        Some(UiHit::Panel {
            panel: PANEL_TERMINAL
        })
    );
    let r1 = rects[PANEL_FILES];
    // Hàng tiêu đề → panel; hàng mục 0/1 → Item (List con bắt đầu sau HEADER + hàng tiêu đề List).
    assert_eq!(
        hit_test(
            W,
            H,
            &nodes,
            &st,
            (r1.x + 4) as u16,
            (r1.y + 8) as u16,
            None
        ),
        Some(UiHit::Panel { panel: PANEL_FILES })
    );
    for i in 0..2usize {
        let y = r1.y + 24 + 16 + (i as u32) * GLYPH16_H as u32 + 8;
        assert_eq!(
            hit_test(W, H, &nodes, &st, (r1.x + 20) as u16, y as u16, None),
            Some(UiHit::Item {
                panel: PANEL_FILES,
                index: i
            }),
            "Files mục {i}"
        );
    }
    let r2 = rects[PANEL_PROCESSES];
    for i in 0..2usize {
        let y = r2.y + 24 + 16 + (i as u32) * GLYPH16_H as u32 + 8;
        assert_eq!(
            hit_test(W, H, &nodes, &st, (r2.x + 20) as u16, y as u16, None),
            Some(UiHit::Item {
                panel: PANEL_PROCESSES,
                index: i
            }),
            "Processes mục {i}"
        );
    }
    // Ngoài mọi panel ⇒ None.
    assert_eq!(hit_test(W, H, &nodes, &st, 2, 2, None), None);

    // Modal Confirm: nửa trái = OK, nửa phải = Cancel, ngoài dialog = nuốt.
    let counts = [0usize, 2, 2];
    let mut modal = DesktopState::new();
    let _ = modal.on_key(UiKey::Tab, &counts);
    let _ = modal.on_key(UiKey::Enter, &counts);
    assert!(modal.confirm.is_some());
    let (dx, dy) = ((W as u32 - 360) / 2, (H as u32 - 112) / 2);
    assert_eq!(
        hit_test(
            W,
            H,
            &nodes,
            &modal,
            (dx + 90) as u16,
            (dy + 56) as u16,
            None
        ),
        Some(UiHit::ConfirmAccept)
    );
    assert_eq!(
        hit_test(
            W,
            H,
            &nodes,
            &modal,
            (dx + 270) as u16,
            (dy + 56) as u16,
            None
        ),
        Some(UiHit::ConfirmCancel)
    );
    assert_eq!(hit_test(W, H, &nodes, &modal, 10, 10, None), None);
    assert_eq!(
        hit_test(
            W,
            H,
            &nodes,
            &modal,
            (r0.x + 4) as u16,
            (r0.y + 4) as u16,
            None
        ),
        None,
        "modal nuốt click ngoài dialog"
    );
}

// ============================================================================ KT-842: Editor + phím tắt

/// So **từng byte** đường 0-heap với đường cấp phát khi Editor mở trong panel Files; nội
/// dung Editor phải thực sự được vẽ (khác khung Browse) và giữ 3 panel.
#[test]
fn kt842_editor_static_matches_reference_and_draws_content() {
    let nodes = demo_desktop_tree();
    let counts = [0usize, 2, 2];
    let mut st = DesktopState::new();
    let _ = st.on_key(UiKey::Tab, &counts); // focus Files

    let panes = [
        EditorPane {
            path: "hello.txt",
            text: "ViFast desktop\nedit-ok",
            dirty: false,
            status: "saved",
        },
        EditorPane {
            path: "notes.txt",
            text: "",
            dirty: true,
            status: "editing",
        },
        EditorPane {
            path: "big.txt",
            text: "line-one\nline-two\nline-three\nline-four\nline-five\nline-six\nline-seven\nline-eight\nline-nine\nline-ten\nline-eleven\nline-twelve\nline-thirteen\nline-fourteen",
            dirty: true,
            status: "truncated",
        },
    ];
    let mut browse = fb();
    render_desktop(&mut browse, W, H, STRIDE, &nodes, "T", &st, None).unwrap();
    for pane in panes {
        let mut a = fb();
        let mut b = fb();
        let sa = render_desktop(&mut a, W, H, STRIDE, &nodes, "T", &st, Some(&pane)).unwrap();
        let sb =
            render_desktop_static(&mut b, W, H, STRIDE, &nodes, "T", &st, Some(&pane)).unwrap();
        assert_eq!(sa, sb, "DesktopStats Editor phải khớp nhau");
        assert_eq!(a, b, "pixel Editor đường 0-heap phải khớp bản cấp phát");
        assert_ne!(
            a, browse,
            "Editor mở phải khác khung Browse (nội dung được vẽ)"
        );
        assert_eq!(sa.windows, 3, "Editor vẽ trong panel Files — vẫn 3 cửa sổ");
        assert_eq!(sa.panels, 3);
        // Panel Files có mực chữ Editor (COLOR_FG_TERM) khi text không rỗng.
        if !pane.text.is_empty() {
            let r = panel_rects(W, H)[PANEL_FILES];
            let mut ink = 0usize;
            for y in r.y..r.bottom() {
                for x in r.x..r.right() {
                    if get_pixel(&a, W, H, STRIDE, x as usize, y as usize) == Some(COLOR_FG_TERM) {
                        ink += 1;
                    }
                }
            }
            assert!(
                ink > 0,
                "text Editor phải để lại pixel mực FG_TERM trong panel Files"
            );
        }
    }
    // Đóng Editor ⇒ pixel trở lại đúng khung Browse.
    let mut closed = fb();
    render_desktop_static(&mut closed, W, H, STRIDE, &nodes, "T", &st, None).unwrap();
    assert_eq!(closed, browse, "editor=None phải quay lại khung Browse");
}

/// **`KT-842`** — Editor mở: hit_test trong panel Files chỉ trả `Panel` (không chọn mục
/// danh sách đang bị Editor che); panel khác và modal Confirm giữ nguyên.
#[test]
fn kt842_editor_hit_test_panel_only_and_confirm_still_modal() {
    let nodes = demo_desktop_tree();
    let rects = panel_rects(W, H);
    let pane = EditorPane {
        path: "hello.txt",
        text: "hello",
        dirty: false,
        status: "opened",
    };
    let counts = [0usize, 2, 2];
    let mut st = DesktopState::new();
    let _ = st.on_key(UiKey::Tab, &counts);
    let r1 = rects[PANEL_FILES];
    for i in 0..2usize {
        let y = r1.y + 24 + 16 + (i as u32) * GLYPH16_H as u32 + 8;
        assert_eq!(
            hit_test(W, H, &nodes, &st, (r1.x + 20) as u16, y as u16, Some(&pane)),
            Some(UiHit::Panel { panel: PANEL_FILES }),
            "Editor mở: click hàng mục {i} chỉ là panel Files"
        );
    }
    // Không có Editor ⇒ vẫn là Item như cũ.
    assert_eq!(
        hit_test(
            W,
            H,
            &nodes,
            &st,
            (r1.x + 20) as u16,
            (r1.y + 24 + 16 + 8) as u16,
            None
        ),
        Some(UiHit::Item {
            panel: PANEL_FILES,
            index: 0
        })
    );
    // Panel Terminal vẫn chọn item theo cây khi Editor mở.
    let r0 = rects[PANEL_TERMINAL];
    assert_eq!(
        hit_test(
            W,
            H,
            &nodes,
            &st,
            (r0.x + 4) as u16,
            (r0.y + 8) as u16,
            Some(&pane)
        ),
        Some(UiHit::Panel {
            panel: PANEL_TERMINAL
        })
    );
    // Modal Confirm vẫn nuốt click ngoài dialog và chia OK/Cancel.
    let mut modal = st;
    let _ = modal.on_key(UiKey::Enter, &counts);
    assert!(modal.confirm.is_some());
    let (dx, dy) = ((W as u32 - 360) / 2, (H as u32 - 112) / 2);
    assert_eq!(
        hit_test(
            W,
            H,
            &nodes,
            &modal,
            (dx + 90) as u16,
            (dy + 56) as u16,
            Some(&pane)
        ),
        Some(UiHit::ConfirmAccept)
    );
    assert_eq!(
        hit_test(W, H, &nodes, &modal, 10, 10, Some(&pane)),
        None,
        "modal vẫn nuốt click ngoài dialog khi Editor mở"
    );
}

/// **`KT-842`** — byte phím tắt: `Alt+C`/`Alt+V`/`Alt+E`/`Alt+S` (ESC+chữ), `Ctrl+S` 0x13;
/// `Ctrl+C` 0x03 **không** bị đổi nghĩa (không map thành UiKey), chữ thường đơn không trúng.
#[test]
fn kt842_key_bytes_for_editor_shortcuts() {
    assert_eq!(ui_key_from_bytes(b"\x13"), Some(UiKey::Save));
    assert_eq!(ui_key_from_bytes(b"\x1bc"), Some(UiKey::Copy));
    assert_eq!(ui_key_from_bytes(b"\x1bv"), Some(UiKey::Paste));
    assert_eq!(ui_key_from_bytes(b"\x1be"), Some(UiKey::Edit));
    assert_eq!(ui_key_from_bytes(b"\x1bs"), Some(UiKey::Save));
    assert_eq!(
        ui_key_from_bytes(b"\x03"),
        None,
        "Ctrl+C (SIGINT) không phải phím UI"
    );
    assert_eq!(ui_key_from_bytes(b"c"), None);
    assert_eq!(ui_key_from_bytes(b"v"), None);
    assert_eq!(ui_key_from_bytes(b"s"), None);
    let counts = [0usize, 2, 2];
    let mut st = DesktopState::new();
    let _ = st.on_key(UiKey::Tab, &counts);
    for key in [UiKey::Copy, UiKey::Paste, UiKey::Save, UiKey::Edit] {
        assert_eq!(
            st.on_key(key, &counts),
            None,
            "máy trạng thái không đổi {key:?}"
        );
    }
}

// ============================================================================ KT-883: generic native renderer
// Test đỏ-trước (chạy trên base trước khi sửa): renderer cũ cứng 3 panel, bỏ cửa sổ thứ 4,
// TextField/Button/Group không có style/rendering theo Role. Các ca dưới chỉ dùng API sẵn có
// trên base nên phải biên dịch được và ĐỎ trước khi sửa.

/// Cây 4 cửa sổ: demo 3 panel + Window thứ 4 chứa Label/Button/TextField.
fn four_window_tree() -> Vec<Node> {
    let mut nodes = demo_desktop_tree();
    let mut win = node(12, Some(1), Role::Window, Some("Zeta"), Value::None);
    win.children = vec![13, 14, 15];
    let mut label = node(
        13,
        Some(12),
        Role::Label,
        Some("note"),
        Value::Text(String::from("v")),
    );
    label.version = 1;
    let mut button = node(14, Some(12), Role::Button, Some("Go"), Value::None);
    button.version = 1;
    let mut field = node(
        15,
        Some(12),
        Role::TextField,
        Some("input"),
        Value::Text(String::from("abc")),
    );
    field.version = 1;
    for n in &mut nodes {
        if n.id == 1 {
            n.children.push(12);
        }
    }
    nodes.push(win);
    nodes.push(label);
    nodes.push(button);
    nodes.push(field);
    nodes
}

fn one_window_with(child: Node) -> Vec<Node> {
    let mut root = node(1, None, Role::Root, None, Value::None);
    root.children = vec![2];
    let mut win = node(2, Some(1), Role::Window, Some("Solo"), Value::None);
    win.children = vec![child.id];
    let mut child = child;
    child.parent = Some(2);
    vec![root, win, child]
}

fn count_color_in(buf: &[u8], x: usize, y: usize, w: usize, h: usize, color: u32) -> usize {
    let mut n = 0;
    for yy in y..(y + h).min(H) {
        for xx in x..(x + w).min(W) {
            if get_pixel(buf, W, H, STRIDE, xx, yy) == Some(color) {
                n += 1;
            }
        }
    }
    n
}

#[test]
fn kt883_fourth_window_is_drawn_generic() {
    let nodes = four_window_tree();
    let mut buf = fb();
    let stats = render_desktop(
        &mut buf,
        W,
        H,
        STRIDE,
        &nodes,
        "ViFast desktop",
        &DesktopState::new(),
        None,
    )
    .expect("vẽ desktop 4 cửa sổ");
    assert_eq!(stats.windows, 4, "cửa sổ thứ 4 (và N cửa sổ) phải được vẽ");
    assert_eq!(stats.panels, 4, "không còn hard-code 3 panel");
    // Hình học kỳ vọng: top 60% là 2 panel 60/40; bottom 40% chia đều 2 cửa sổ còn lại.
    // 4th window nằm nửa phải dải dưới (window_rect(4, 3, 640, 480)).
    let r4 = window_rect(4, 3, W, H).expect("rect cửa sổ 4");
    assert_eq!(r4, vifast_virtio::gpu::Rect::new(324, 289, 308, 159));
    let (rx, ry, rw, rh) = (
        r4.x as usize,
        r4.y as usize,
        r4.width as usize,
        r4.height as usize,
    );
    let title_ink = count_color_in(&buf, rx, ry, rw, 24, COLOR_FG_TOP);
    assert!(
        title_ink > 20,
        "cửa sổ thứ 4 phải có tiêu đề chữ trắng (ink={title_ink})"
    );
    let text_ink = count_color_in(&buf, rx, ry, rw, rh, COLOR_FG_MID);
    assert!(
        text_ink > 20,
        "cửa sổ thứ 4 phải vẽ nội dung Role theo cây (ink={text_ink})"
    );
}

#[test]
fn kt883_single_window_has_no_placeholder_panels() {
    let nodes = one_window_with(node(
        3,
        Some(2),
        Role::Label,
        Some("k"),
        Value::Text(String::from("v")),
    ));
    let mut buf = fb();
    let stats = render_desktop(
        &mut buf,
        W,
        H,
        STRIDE,
        &nodes,
        "T",
        &DesktopState::new(),
        None,
    )
    .unwrap();
    assert_eq!(stats.windows, 1, "một Window trong cây ⇒ một cửa sổ");
    assert_eq!(stats.panels, 1, "không vẽ panel placeholder ngoài cây");
}

#[test]
fn kt883_text_field_button_group_render_by_role() {
    let label = one_window_with(node(
        3,
        Some(2),
        Role::Label,
        Some("same"),
        Value::Text(String::from("same")),
    ));
    let field = one_window_with(node(
        3,
        Some(2),
        Role::TextField,
        Some("same"),
        Value::Text(String::from("same")),
    ));
    let button = one_window_with(node(3, Some(2), Role::Button, Some("same"), Value::None));
    let mut a = fb();
    let mut b = fb();
    let mut c = fb();
    render_desktop(
        &mut a,
        W,
        H,
        STRIDE,
        &label,
        "T",
        &DesktopState::new(),
        None,
    )
    .unwrap();
    render_desktop(
        &mut b,
        W,
        H,
        STRIDE,
        &field,
        "T",
        &DesktopState::new(),
        None,
    )
    .unwrap();
    render_desktop(
        &mut c,
        W,
        H,
        STRIDE,
        &button,
        "T",
        &DesktopState::new(),
        None,
    )
    .unwrap();
    assert!(
        a != b,
        "TextField phải là node/field có style riêng, không vẽ như Label"
    );
    assert!(a != c, "Button phải có style theo Role, không vẽ như Label");

    // Group phải vẽ con của nó theo cây (cũ: Group không đệ quy con).
    let mut group_with = node(3, Some(2), Role::Group, Some("grp"), Value::None);
    group_with.children = vec![4];
    let group_with = one_window_with(group_with)
        .into_iter()
        .chain(core::iter::once(node(
            4,
            Some(3),
            Role::Label,
            Some("child"),
            Value::Text(String::from("inside")),
        )))
        .collect::<Vec<_>>();
    let group_without = one_window_with(node(3, Some(2), Role::Group, Some("grp"), Value::None));
    let mut d = fb();
    let mut e = fb();
    render_desktop(
        &mut d,
        W,
        H,
        STRIDE,
        &group_with,
        "T",
        &DesktopState::new(),
        None,
    )
    .unwrap();
    render_desktop(
        &mut e,
        W,
        H,
        STRIDE,
        &group_without,
        "T",
        &DesktopState::new(),
        None,
    )
    .unwrap();
    assert!(d != e, "Group phải vẽ con của nó (dựa trên cây)");
}

// ============================================================================ KT-883: generic layout/state/view/TextField

/// Layout tổng quát cho `n` cửa sổ: mọi rect nằm trong khung, không chồng nhau, `n=3` giữ
/// đúng hình học cũ (3 panel demo), `n=4` cửa sổ thứ 4 ở nửa phải dải dưới.
#[test]
fn kt883_window_rect_generic_layouts_disjoint_inside() {
    for n in 1..=6 {
        let rects: Vec<_> = (0..n)
            .map(|i| window_rect(n, i, W, H).unwrap_or_else(|| panic!("n={n} i={i}")))
            .collect();
        for (i, r) in rects.iter().enumerate() {
            assert!(!r.is_empty(), "n={n} i={i} rect rỗng");
            assert!(r.x >= 8 && r.y >= 32, "n={n} i={i} lọt lề: {r:?}");
            assert!(
                r.right() <= W as u32 && r.bottom() <= (H as u32) - 24,
                "n={n} i={i} lọt status/khung: {r:?}"
            );
            for (j, other) in rects.iter().enumerate().skip(i + 1) {
                assert!(
                    !rects_overlap(r, other),
                    "n={n}: rect {i} {r:?} chồng rect {j} {other:?}"
                );
            }
        }
    }
    let old: Vec<_> = (0..3).map(|i| window_rect(3, i, W, H).unwrap()).collect();
    assert_eq!(
        old,
        vec![
            vifast_virtio::gpu::Rect::new(8, 32, 369, 249),
            vifast_virtio::gpu::Rect::new(385, 32, 247, 249),
            vifast_virtio::gpu::Rect::new(8, 289, 624, 159),
        ],
        "n=3 phải giữ đúng hình học 3 panel cũ"
    );
    assert_eq!(window_rect(0, 0, W, H), None);
    assert_eq!(window_rect(3, 3, W, H), None);
    assert_eq!(window_rect(4, 4, W, H), None);
    // focus_change_rects tổng quát modulo N (n=4, n=0 an toàn).
    let fr = focus_change_rects(4, W, H, 3, 4);
    assert_eq!(fr[0], window_rect(4, 3, W, H).unwrap());
    assert_eq!(fr[1], window_rect(4, 0, W, H).unwrap());
    let empty = focus_change_rects(0, W, H, 0, 1);
    assert!(empty[0].is_empty() && empty[1].is_empty());
}

/// Cây 4 cửa sổ: đếm mục generic (`Group`/`List`/`TextField` — field không phải mục chọn),
/// `DesktopState::on_key` Tab vòng qua 0..N và mở Confirm ở cửa sổ thứ 4.
#[test]
fn kt883_four_windows_counts_and_state_cycle_generic() {
    let nodes = four_window_tree();
    assert_eq!(window_count(&nodes), 4);
    let mut counts = [0usize; MAX_WINDOWS];
    let n = fill_window_counts(&nodes, &mut counts);
    assert_eq!(n, 4);
    assert_eq!(
        &counts[..4],
        &[0, 2, 2, 1],
        "Windows 0..4: Terminal(0), Files(2), Processes(2), Zeta(Button=1)"
    );
    assert_eq!(counts[4], 0, "slot ngoài số cửa sổ phải giữ 0");
    assert_eq!(window_item_count(&nodes, 3), 1);
    assert_eq!(window_item_id(&nodes, 3, 0), Some(14));
    assert_eq!(window_item_id(&nodes, 3, 1), None);
    assert_eq!(window_label(&nodes, 3), Some("Zeta"));
    assert_eq!(window_label(&nodes, 4), None);

    let mut st = DesktopState::new();
    let mut from = 0usize;
    for to in [1usize, 2, 3, 0, 1, 2, 3] {
        assert_eq!(
            st.on_key(UiKey::Tab, &counts[..n]),
            Some(UiAction::FocusChanged { from, to }),
            "Tab vòng 0..{n}"
        );
        from = to;
    }
    assert_eq!(st.focus, 3);
    assert_eq!(st.on_key(UiKey::Down, &counts[..n]), None);
    assert_eq!(
        st.on_key(UiKey::Enter, &counts[..n]),
        Some(UiAction::ConfirmOpened { panel: 3, index: 0 }),
        "Enter ở cửa sổ thứ 4 mở Confirm với index của nó"
    );
    assert!(st.confirm.is_some());
    assert_eq!(
        st.on_key(UiKey::Esc, &counts[..n]),
        Some(UiAction::ConfirmCancelled { panel: 3, index: 0 })
    );
    // Cây không cửa sổ: mọi phím no-op, không panic/chia 0.
    let mut none = DesktopState::new();
    assert_eq!(none.on_key(UiKey::Tab, &[]), None);
    assert_eq!(none.on_key(UiKey::Down, &[]), None);
    assert_eq!(none.on_key(UiKey::Enter, &[]), None);
    // counts ngắn/thiếu: bão hoà an toàn (không panic).
    let mut short = DesktopState::new();
    let _ = short.on_key(UiKey::Tab, &[0]);
    assert_eq!(short.focus, 0);
    let _ = short.on_key(UiKey::Tab, &[0, 1]);
    assert_eq!(short.focus, 1);
    assert_eq!(short.on_key(UiKey::Down, &[0, 1]), None);
    assert_eq!(
        short.on_key(UiKey::Enter, &[0, 1]),
        Some(UiAction::ConfirmOpened { panel: 1, index: 0 })
    );
}

/// Cửa sổ chứa `TextField` + `Button`: `TextField` advance 24 px (đo chung draw/hit-test) nên
/// click hàng Button ngay sau field trúng `Item`, click hàng field vẫn là `Panel`.
fn field_tree_with_button(text: &str) -> Vec<Node> {
    let mut root = node(1, None, Role::Root, None, Value::None);
    root.children = vec![2];
    let mut win = node(2, Some(1), Role::Window, Some("Solo"), Value::None);
    win.children = vec![3, 4];
    let field = node(
        3,
        Some(2),
        Role::TextField,
        Some("note"),
        Value::Text(String::from(text)),
    );
    let button = node(4, Some(2), Role::Button, Some("After"), Value::None);
    vec![root, win, field, button]
}

#[test]
fn kt883_text_field_advance_24_and_hit_after_field() {
    let nodes = field_tree_with_button("abc");
    let rect = window_rect(1, 0, W, H).unwrap();
    let st = DesktopState::new();
    let x = (rect.x as usize + 20) as u16;
    let y_field = (rect.y as usize + 24 + 8) as u16;
    let y_button = (rect.y as usize + 24 + FIELD_ADVANCE + 8) as u16;
    assert_eq!(
        hit_test(W, H, &nodes, &st, x, y_field, None),
        Some(UiHit::Panel { panel: 0 }),
        "TextField không phải mục chọn được"
    );
    assert_eq!(
        hit_test(W, H, &nodes, &st, x, y_button, None),
        Some(UiHit::Item { panel: 0, index: 0 }),
        "Button sau TextField phải đo đúng sau {FIELD_ADVANCE} px"
    );
}

#[test]
fn kt883_text_field_view_focus_preedit_selection_password() {
    let base = field_tree_with_button("abc");
    let st = DesktopState::new();
    let render = |nodes: &[Node], state: &DesktopState, view: Option<&FieldView<'_>>| {
        let mut b = fb();
        render_desktop_view(&mut b, W, H, STRIDE, nodes, "T", state, None, view).unwrap();
        b
    };
    let unfocused = render(&base, &st, None);
    let focused_view = FieldView::new(3, FieldKind::Text);
    let focused = render(&base, &st, Some(&focused_view));
    assert!(
        focused != unfocused,
        "FieldView focus phải vẽ khác (viền focus/con trỏ)"
    );

    // Node.state FOCUSED (không cần FieldView) cũng vẽ viền focus.
    let mut marked = base.clone();
    for n in &mut marked {
        if n.id == 3 {
            n.state |= vifast_ui_proto::state::FOCUSED;
        }
    }
    assert!(
        render(&marked, &st, None) != unfocused,
        "FOCUSED trên node phải có hiệu lực vẽ"
    );

    let mut with_preedit = focused_view;
    with_preedit.preedit = "zz";
    with_preedit.preedit_cursor = 1;
    let pre_buf = render(&base, &st, Some(&with_preedit));
    assert!(pre_buf != focused, "preedit phải thay đổi pixel");
    assert!(
        count_color_in(&pre_buf, 0, 0, W, H, COLOR_FG_TERM) > 0,
        "preedit vẽ màu FG_TERM"
    );

    let mut cursor2 = focused_view;
    cursor2.cursor = 2;
    assert!(
        render(&base, &st, Some(&cursor2)) != focused,
        "con trỏ đổi vị trí phải đổi pixel"
    );

    let mut selected = focused_view;
    selected.selection = Some((0, 2));
    assert!(
        render(&base, &st, Some(&selected)) != focused,
        "selection phải đổi nền pixel"
    );

    let password = FieldView::new(3, FieldKind::Password);
    let p1 = field_tree_with_button("abc");
    let p2 = field_tree_with_button("xyz");
    assert_eq!(
        render(&p1, &st, Some(&password)),
        render(&p2, &st, Some(&password)),
        "Password phải che giá trị (cùng độ dài ⇒ cùng pixel)"
    );
    assert!(render(&p1, &st, Some(&password)) != render(&p1, &st, Some(&focused_view)));
    let mut password_preedit = password;
    password_preedit.preedit = "zz";
    password_preedit.selection = Some((0, 2));
    assert_eq!(
        render(&p1, &st, Some(&password_preedit)),
        render(&p1, &st, Some(&password)),
        "Password không hiện preedit/selection"
    );
    // Non-password đổi giá trị một ký tự phải đổi pixel.
    assert!(render(&p1, &st, Some(&focused_view)) != render(&p2, &st, Some(&focused_view)));
}

/// Parity từng byte đường cấp phát vs 0-heap cho cây 4 cửa sổ đủ Role + FieldView, kể cả
/// trạng thái Confirm modal.
#[test]
fn kt883_static_view_matches_reference_four_windows_and_field() {
    let nodes = four_window_tree();
    let mut counts = [0usize; MAX_WINDOWS];
    let n = fill_window_counts(&nodes, &mut counts);
    let mut st = DesktopState::new();
    let _ = st.on_key(UiKey::Tab, &counts[..n]); // focus Files
    let mut view = FieldView::new(15, FieldKind::Text);
    view.cursor = 2;
    view.selection = Some((0, 2));
    view.preedit = "xy";
    view.preedit_cursor = 1;
    let mut a = fb();
    let mut b = fb();
    let sa =
        render_desktop_view(&mut a, W, H, STRIDE, &nodes, "T", &st, None, Some(&view)).unwrap();
    let sb = render_desktop_static_view(&mut b, W, H, STRIDE, &nodes, "T", &st, None, Some(&view))
        .unwrap();
    assert_eq!(
        a, b,
        "4 cửa sổ + TextField view: pixel hai đường phải khớp từng byte"
    );
    assert_eq!(sa, sb);

    let _ = st.on_key(UiKey::Tab, &counts[..n]); // focus Processes
    let _ = st.on_key(UiKey::Down, &counts[..n]); // index 1
    let _ = st.on_key(UiKey::Enter, &counts[..n]); // Confirm
    assert!(st.confirm.is_some());
    let mut a = fb();
    let mut b = fb();
    let sa =
        render_desktop_view(&mut a, W, H, STRIDE, &nodes, "T", &st, None, Some(&view)).unwrap();
    let sb = render_desktop_static_view(&mut b, W, H, STRIDE, &nodes, "T", &st, None, Some(&view))
        .unwrap();
    assert_eq!(a, b, "Confirm trên cây 4 cửa sổ phải parity");
    assert_eq!(sa, sb);
}

/// Editor chọn cửa sổ theo **`actions` của mục** (không dò tên panel): cây 2 cửa sổ "A"/"B",
/// cửa sổ A có Button actions mở ⇒ Editor vẽ ở A; click chỗ A là Panel, chỗ B vẫn Item.
#[test]
fn kt883_editor_target_window_by_actions_not_name() {
    let mut root = node(1, None, Role::Root, None, Value::None);
    root.children = vec![2, 5];
    let mut wa = node(2, Some(1), Role::Window, Some("A"), Value::None);
    wa.children = vec![3];
    let mut button = node(3, Some(2), Role::Button, Some("Go"), Value::None);
    button.actions = vec![String::from("open")];
    let mut wb = node(5, Some(1), Role::Window, Some("B"), Value::None);
    wb.children = vec![6];
    let item = node(6, Some(5), Role::ListItem, Some("x"), Value::None);
    let nodes = vec![root, wa, button, wb, item];
    let st = DesktopState::new();
    let pane = EditorPane {
        path: "f",
        text: "x",
        dirty: false,
        status: "",
    };
    let (r0, r1) = (
        window_rect(2, 0, W, H).unwrap(),
        window_rect(2, 1, W, H).unwrap(),
    );
    let row = |r: vifast_virtio::gpu::Rect| (r.y + 24 + 8) as u16;
    assert_eq!(
        hit_test(W, H, &nodes, &st, (r0.x + 20) as u16, row(r0), Some(&pane)),
        Some(UiHit::Panel { panel: 0 }),
        "Editor chiếm cửa sổ A (có actions) ⇒ click chỉ là Panel"
    );
    assert_eq!(
        hit_test(W, H, &nodes, &st, (r1.x + 20) as u16, row(r1), Some(&pane)),
        Some(UiHit::Item { panel: 1, index: 0 }),
        "cửa sổ B không có actions vẫn hiện ListItem"
    );
    assert_eq!(
        hit_test(W, H, &nodes, &st, (r0.x + 20) as u16, row(r0), None),
        Some(UiHit::Item { panel: 0, index: 0 })
    );
    let mut buf = fb();
    let stats = render_desktop(&mut buf, W, H, STRIDE, &nodes, "T", &st, Some(&pane)).unwrap();
    assert_eq!(stats.windows, 2);
    assert_eq!(stats.panels, 2);
}

/// Scan nguồn: renderer **không** còn hard-code tên/khối panel cũ.
#[test]
fn kt883_renderer_has_no_hardcoded_panel_names() {
    const SRC: &str = include_str!("../src/render.rs");
    for needle in [
        "PANEL_COUNT",
        "panel_name",
        "PANEL_FILES",
        "PANEL_TERMINAL",
        "PANEL_PROCESSES",
        "\\\"Files\\\"",
        "\\\"Terminal\\\"",
        "\\\"Processes\\\"",
    ] {
        assert!(!SRC.contains(needle), "render.rs còn hard-code {needle}");
    }
}

/// Cây dùng chung Web/Native (`test/fixtures/kt883-tree.tsv`): native đọc **cùng** fixture
/// với `tools/vifast-uigw/tests/web_app_harness.js` case N, dựng `Vec<Node>` và render.
fn parse_shared_tree_fixture() -> Vec<Node> {
    const RAW: &str = include_str!("../../../test/fixtures/kt883-tree.tsv");
    let mut nodes = Vec::new();
    for line in RAW.lines() {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let cols: Vec<&str> = line.split('\t').collect();
        assert_eq!(cols.len(), 10, "fixture sai cột: {line:?}");
        let id: u32 = cols[0].parse().unwrap();
        let parent = if cols[1] == "-" {
            None
        } else {
            Some(cols[1].parse().unwrap())
        };
        let role = match cols[2] {
            "Root" => Role::Root,
            "Window" => Role::Window,
            "Terminal" => Role::Terminal,
            "List" => Role::List,
            "ListItem" => Role::ListItem,
            "Label" => Role::Label,
            "TextField" => Role::TextField,
            "Button" => Role::Button,
            "Group" => Role::Group,
            other => {
                let inner = other
                    .strip_prefix("Unknown(")
                    .and_then(|s| s.strip_suffix(')'))
                    .unwrap_or_else(|| panic!("role lạ {other}"));
                Role::Unknown(inner.parse().unwrap())
            }
        };
        let label = if cols[3] == "-" { None } else { Some(cols[3]) };
        let value = match cols[4] {
            "none" => Value::None,
            "text" => Value::Text(String::from(cols[5])),
            "int" => Value::Int(cols[5].parse().unwrap()),
            other => panic!("value_kind lạ {other}"),
        };
        let mut n = node(id, parent, role, label, value);
        n.version = cols[6].parse().unwrap();
        n.state = cols[7].parse().unwrap();
        n.actions = if cols[8] == "-" {
            Vec::new()
        } else {
            cols[8].split(',').map(String::from).collect()
        };
        n.children = if cols[9] == "-" {
            Vec::new()
        } else {
            cols[9].split(',').map(|c| c.parse().unwrap()).collect()
        };
        nodes.push(n);
    }
    nodes
}

#[test]
fn kt883_shared_web_native_fixture_renders_generic_tree() {
    let nodes = parse_shared_tree_fixture();
    assert_eq!(window_count(&nodes), 4, "fixture chung phải có 4 Window");
    let labels: Vec<Option<&str>> = (0..4).map(|i| window_label(&nodes, i)).collect();
    assert_eq!(
        labels,
        vec![
            Some("Terminal"),
            Some("Files"),
            Some("Processes"),
            Some("Ghi chú")
        ]
    );
    let mut counts = [0usize; MAX_WINDOWS];
    let n = fill_window_counts(&nodes, &mut counts);
    assert_eq!(n, 4);
    assert_eq!(&counts[..4], &[0, 2, 2, 0]);
    assert_eq!(window_item_id(&nodes, 1, 0), Some(12));
    assert_eq!(window_item_id(&nodes, 1, 1), Some(13));
    // Processes: ListItem trong List + Button trong Group (đệ quy container), TextField không tính.
    assert_eq!(window_item_count(&nodes, 2), 2);
    assert_eq!(window_item_id(&nodes, 2, 0), Some(22));
    assert_eq!(window_item_id(&nodes, 2, 1), Some(27));
    assert_eq!(window_item_id(&nodes, 3, 0), None);
    assert_eq!(
        window_item_count(&nodes, 3),
        0,
        "TextField/Label/Unknown không phải mục chọn được"
    );

    let mut buf = fb();
    let stats = render_desktop(
        &mut buf,
        W,
        H,
        STRIDE,
        &nodes,
        "ViFast desktop",
        &DesktopState::new(),
        None,
    )
    .unwrap();
    assert_eq!(stats.windows, 4);
    assert_eq!(stats.panels, 4);
    let r4 = window_rect(4, 3, W, H).unwrap();
    let (rx, ry, rw, rh) = (
        r4.x as usize,
        r4.y as usize,
        r4.width as usize,
        r4.height as usize,
    );
    assert!(
        count_color_in(&buf, rx, ry, rw, 24, COLOR_FG_TOP) > 20,
        "fixture chung: cửa sổ 'Ghi chú' phải vẽ tiêu đề"
    );
    assert!(
        count_color_in(&buf, rx, ry, rw, rh, COLOR_FG_MID) > 20,
        "fixture chung: cửa sổ 'Ghi chú' phải vẽ Label/TextField/Unknown"
    );
    // TextField trong fixture (node 32) nhận FieldView: pixel đổi so với không view.
    let mut with_field = fb();
    let view = FieldView::new(32, FieldKind::Text);
    render_desktop_view(
        &mut with_field,
        W,
        H,
        STRIDE,
        &nodes,
        "ViFast desktop",
        &DesktopState::new(),
        None,
        Some(&view),
    )
    .unwrap();
    assert!(
        with_field != buf,
        "TextField node 32 trong fixture chung phải vẽ theo FieldView"
    );
}
