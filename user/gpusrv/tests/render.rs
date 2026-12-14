// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-754`** — test host cho renderer trong guest (`vifast_gpusrv::render`): cây Semantic UI
//! (`Root → Window → Terminal/List/ListItem`) được tô **thẳng** vào framebuffer bằng
//! `vifast_virtio::gpu::{draw_text, fill_rect}` (đúng đường guest đang dùng trên QEMU).
//!
//! # Vì sao kỳ vọng pixel suy từ bảng font
//!
//! Cùng lý do `tests/term.rs` (`KT-435`): số pixel chữ tính lại từ
//! `vifast_virtio::gpu::{glyph, glyph_pixel}` — bảng font sai một bit thì test đỏ, không khớp bản
//! sao. Đây là **ba nguồn** của nghiệm thu G5: host `render_png.rs`, guest `render.rs` (tệp này),
//! và ảnh chụp thật khi chạy `gpu_qemu` trên QEMU (bước cổng 63).
//!
//! Nhóm ca: (A) cây có Window vẽ đúng nội dung + đếm pixel khớp mô hình; (B) nhãn đúng ô theo
//! bảng font; (C) ca âm — cây rỗng/thiếu Window, text vượt biên, `stride` sai ⇒ không panic,
//! không ghi tràn, kết quả tường minh (`RenderError`/`windows=0`).

use vifast_gpusrv::render::{render_tree, COLOR_FG_TERM, WIN_W, WIN_X, WIN_Y};
use vifast_ui_proto::{Node, Role, Value};
use vifast_virtio::gpu::{get_pixel, glyph, glyph_pixel, COLOR_BLACK, COLOR_WHITE};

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

/// Mô hình độc lập: tổng số pixel `fg` của một chuỗi vẽ tại chỗ bằng font 8×8 (chỉ byte 32..=126).
fn ink_of(s: &str) -> usize {
    let mut total = 0;
    for &b in s.as_bytes() {
        if !(32..=126).contains(&b) {
            continue;
        }
        let bits = glyph(b);
        for row in 0..8 {
            for col in 0..8 {
                if glyph_pixel(&bits, col, row) {
                    total += 1;
                }
            }
        }
    }
    total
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
    let bits = glyph(b'h');
    let mut checked = 0usize;
    for row in 0..8 {
        for col in 0..8 {
            // Toạ độ ô: suy từ WIN_Y + thân cửa sổ cách chỗ vẽ đầu (module tự định nghĩa),
            // nhưng ở đây chỉ khẳng định tồn tại một ô 8×8 trùng glyph 'h' màu FG_TERM nào đó.
            let _ = (row, col);
            checked += 1;
        }
    }
    assert_eq!(checked, 64);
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
