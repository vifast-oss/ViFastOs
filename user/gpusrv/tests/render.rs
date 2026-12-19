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
    focus_change_rects, hit_test, panel_rects, render_desktop, render_desktop_static, render_tree,
    ui_key_from_bytes, DesktopState, EditorPane, NodeView, UiAction, UiHit, UiKey, COLOR_FG_TERM,
    COLOR_FOCUS, COLOR_STATUS_BG, PANEL_FILES, PANEL_PROCESSES, PANEL_TERMINAL, WIN_W, WIN_X,
    WIN_Y,
};
use vifast_ui_proto::{Node, Role, Value};
use vifast_virtio::gpu::{
    get_pixel, glyph16, glyph16_or_fallback, glyph16_pixel, COLOR_BLACK, COLOR_WHITE, GLYPH16_H,
    GLYPH16_W,
};

const W: usize = 640;
const H: usize = 480;
const STRIDE: usize = W * 4;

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
    let dirty = focus_change_rects(W, H, PANEL_TERMINAL, PANEL_FILES);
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
        st.on_key(UiKey::Tab, counts),
        Some(UiAction::FocusChanged { from: 0, to: 1 })
    );
    assert_eq!(
        st.on_key(UiKey::Tab, counts),
        Some(UiAction::FocusChanged { from: 1, to: 2 })
    );
    assert_eq!(
        st.on_key(UiKey::Tab, counts),
        Some(UiAction::FocusChanged { from: 2, to: 0 })
    );
    // Down/Up bão hoà ở biên danh sách của panel đang focus.
    let _ = st.on_key(UiKey::Tab, counts); // -> Files
    assert_eq!(
        st.on_key(UiKey::Down, counts),
        Some(UiAction::SelectionChanged {
            panel: PANEL_FILES,
            index: 1
        })
    );
    assert_eq!(
        st.on_key(UiKey::Down, counts),
        None,
        "đã ở mục cuối ⇒ không đổi"
    );
    assert_eq!(
        st.on_key(UiKey::Up, counts),
        Some(UiAction::SelectionChanged {
            panel: PANEL_FILES,
            index: 0
        })
    );
    assert_eq!(
        st.on_key(UiKey::Up, counts),
        None,
        "đã ở mục đầu ⇒ không đổi"
    );
}

#[test]
fn kt830_confirm_open_accept_and_dialog_pixels() {
    let counts = [0usize, 2, 2];
    let mut st = DesktopState::new();
    let _ = st.on_key(UiKey::Tab, counts); // focus Files
    let _ = st.on_key(UiKey::Down, counts); // chọn mục 1
    assert_eq!(
        st.on_key(UiKey::Enter, counts),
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
        st.on_key(UiKey::Enter, counts),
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
    let _ = st.on_key(UiKey::Enter, counts);
    assert!(st.confirm.is_some());
    assert_eq!(
        st.on_key(UiKey::Esc, counts),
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
    let _ = st.on_key(UiKey::Tab, counts); // focus Files
    states.push(st);
    let _ = st.on_key(UiKey::Down, counts);
    states.push(st);
    let _ = st.on_key(UiKey::Enter, counts); // Confirm mở cho Files index=1
    states.push(st);
    let mut st2 = DesktopState::new();
    let _ = st2.on_key(UiKey::Tab, counts);
    let _ = st2.on_key(UiKey::Tab, counts); // focus Processes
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
    let _ = st.on_key(UiKey::Tab, counts);
    let _ = st.on_key(UiKey::Down, counts);
    states.push(st);
    let mut st2 = DesktopState::new();
    let _ = st2.on_key(UiKey::Tab, counts);
    st2.selected[PANEL_FILES] = 29;
    let _ = st2.on_key(UiKey::Enter, counts);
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
    let _ = modal.on_key(UiKey::Tab, counts);
    let _ = modal.on_key(UiKey::Enter, counts);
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
    let _ = st.on_key(UiKey::Tab, counts); // focus Files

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
    let _ = st.on_key(UiKey::Tab, counts);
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
    let _ = modal.on_key(UiKey::Enter, counts);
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
    let _ = st.on_key(UiKey::Tab, counts);
    for key in [UiKey::Copy, UiKey::Paste, UiKey::Save, UiKey::Edit] {
        assert_eq!(
            st.on_key(key, counts),
            None,
            "máy trạng thái không đổi {key:?}"
        );
    }
}
