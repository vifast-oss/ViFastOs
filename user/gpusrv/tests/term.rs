// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-435`** — test host cho **terminal đồ hoạ** (`vifast_gpusrv::term`): lưới 80×24 ô 8×8,
//! tự xuống dòng, `\r`/`\x08`, **cuộn** (dịch cửa sổ, không copy), **scrollback vòng** 160 dòng,
//! và **vẽ** lên framebuffer + **số pixel chữ** khớp với mô hình.
//!
//! # Vì sao các kỳ vọng pixel suy từ **bảng font**, không chép bitmap
//!
//! Cùng lý do `v2/lib/vifast-virtio/tests/gpu_console.rs` (`D2-110A`): mọi con số ở đây tính lại
//! từ `vifast_virtio::gpu::{glyph, glyph_pixel}` — bảng font sai một bit thì test đỏ, chứ không
//! phải "test khớp bản sao". Đây cũng là **ba nguồn khớp nhau** của nghiệm thu `KT-435`: mô hình
//! (`ink_pixels`), lần vẽ trên host (`render` trả về), và ảnh chụp PPM thật (`term_ppm.py`).
//!
//! Nhóm ca: (A) hình học + API `write`/`puts`; (B) điều khiển `\n`/`\r`/`\x08`; (C) cuộn +
//! scrollback vòng (kể cả ghi đè dòng cũ); (D) `render`/`ink` + ca âm (khung hẹp, `stride` sai).

use vifast_gpusrv::term::{
    Term, BACKGROUND, CELL_H, CELL_W, COLS, CURSOR_H, CURSOR_TOP, FOREGROUND, ROWS,
    SCROLLBACK_LINES, TEXT_HEIGHT, TEXT_WIDTH,
};
use vifast_virtio::glyph8x16::{glyph8x16, glyph8x16_pixel, GLYPH8X16_H};
use vifast_virtio::gpu::{get_pixel, DrawError, COLOR_BLACK, COLOR_WHITE};

const W: usize = TEXT_WIDTH; // 640
const H: usize = 480;
const STRIDE: usize = W * 4;

/// Framebuffer 640×480 — khởi tạo **khác** cả nền lẫn chữ: nếu `render` không phủ toàn khung thì
/// pixel `0x7f7f7f` còn lại sẽ lộ ra ngay.
fn fb() -> Vec<u8> {
    vec![0x7fu8; STRIDE * H]
}

fn pixel(buffer: &[u8], x: usize, y: usize) -> u32 {
    get_pixel(buffer, W, H, STRIDE, x, y).expect("pixel trong biên")
}

/// Số pixel `FOREGROUND` trong framebuffer (đếm **toàn bộ**, không lấy mẫu).
fn count_fg(buffer: &[u8]) -> usize {
    let mut count = 0;
    for y in 0..H {
        for x in 0..W {
            if pixel(buffer, x, y) == FOREGROUND {
                count += 1;
            }
        }
    }
    count
}

/// Mô hình **độc lập** của mực một ô: đếm bit bật trong bảng **8×16** (`KT-780`).
fn glyph_ink(byte: u8) -> usize {
    glyph8x16(byte)
        .iter()
        .map(|row| usize::from(row.count_ones() as u8))
        .sum()
}

/// `"line-<index>"` — nội dung dòng thứ `index` của [`term_with`].
fn line_bytes(index: usize) -> Vec<u8> {
    format!("line-{index}").into_bytes()
}

/// Một `Term` đã ghi `lines` dòng `"line-N"` (N từ 0), **không** có `\n` sau dòng cuối.
fn term_with(lines: usize) -> Term {
    let mut term = Term::new();
    for index in 0..lines {
        let text = line_bytes(index);
        assert_eq!(term.write(&text), text.len());
        if index + 1 < lines {
            term.putc(b'\n');
        }
    }
    term
}

// ---------------------------------------------------------------- A) hình học + write/puts

#[test]
fn hinh_hoc_luoi_phu_dung_vung_chu_framebuffer() {
    assert_eq!(COLS, 80);
    assert_eq!(ROWS, 24);
    assert_eq!(TEXT_WIDTH, 640);
    // **`KT-780`**: ô 8×16 ⇒ 24 dòng × 16 hàng = 384 px, vẫn nằm trong khung 480.
    assert_eq!(TEXT_HEIGHT, 384);
    assert_eq!(CELL_W, 8);
    assert_eq!(CELL_H, 16);
    let term = Term::new();
    // Vòng lịch sử phải chứa được **nhiều hơn** một màn hình (nếu không, "scrollback" là nói suông).
    assert!(term.scrollback_capacity() > term.rows() * 4);
    assert_eq!(term.cols(), 80);
    assert_eq!(term.rows(), 24);
    assert_eq!(term.scrollback_capacity(), SCROLLBACK_LINES);
    assert_eq!(term.total_lines(), 1);
    assert_eq!(term.scrollback_kept(), 1);
    assert_eq!((term.col(), term.row()), (0, 0));
}

#[test]
fn font_phu_ascii_in_duoc() {
    // Mọi byte in được phải có glyph **không rỗng** (trừ dấu cách) — nếu bảng font hụt, chữ trên
    // màn hình mất ký tự mà lệnh vẫn "thành công".
    for byte in 0x21u8..=0x7e {
        assert!(glyph_ink(byte) > 0, "glyph 0x{byte:02x} rỗng");
    }
    assert_eq!(glyph_ink(b' '), 0);
}

#[test]
fn write_tra_so_byte_va_puts_tien_con_tro() {
    let mut term = Term::new();
    assert_eq!(term.write(b"ab"), 2);
    assert_eq!((term.col(), term.row()), (2, 0));
    assert_eq!(term.line(0), Some(&b"ab"[..]));
    assert_eq!(term.stats().chars, 2);
    // `write` nhận **UTF-8** (`KT-780`): `0x07` là byte điều khiển lạ và `0x80` là byte mở UTF-8
    // không hợp lệ ⇒ cả hai bị **đếm** vào `skipped` và `0x80` thành dấu `?` (không nuốt im lặng).
    assert_eq!(term.write(&[0x07, 0x80, b'c']), 3);
    assert_eq!(term.stats().skipped, 2);
    assert_eq!(term.line(0), Some(&[b'a', b'b', b'?', b'c'][..]));
}

/// **`KT-780`** — đường **`putc` theo mã ô** (khác `write` UTF-8): mã `0x80..` là ô tiếng Việt thật,
/// và chuỗi UTF-8 của cùng ký tự phải cho **cùng một ô** (một ký tự = một ô, không phải nhiều ô rác).
#[test]
fn ma_o_tieng_viet_va_utf8_cho_cung_mot_o() {
    use vifast_virtio::glyph8x16::cell_of_char;
    let mut a = Term::new();
    a.putc(cell_of_char('ộ').expect("ộ"));
    let mut b = Term::new();
    b.puts("ộ");
    assert_eq!(
        a.line(0),
        b.line(0),
        "putc(mã ô) và puts(UTF-8) phải cùng một ô"
    );
    assert_eq!(
        b.stats().skipped,
        0,
        "ký tự tiếng Việt không được tính là bỏ"
    );
    assert_eq!(b.stats().chars, 1, "một ký tự = một ô");
    assert_eq!(b.col(), 1, "một ký tự = một cột");
}

#[test]
fn puts_tieng_viet_ascii_khong_bi_bo_qua() {
    let mut term = Term::new();
    let line = "  ViFastOS -- he dieu hanh hoc thuat, moi thu deu do duoc.";
    assert_eq!(term.puts(line), line.len());
    assert_eq!(term.stats().skipped, 0);
    assert_eq!(term.line(0), Some(line.as_bytes()));
}

#[test]
fn dong_toi_da_bang_so_cot() {
    let mut term = Term::new();
    let mut bytes = [b'x'; COLS + 20];
    bytes[COLS + 19] = b'y';
    term.write(&bytes);
    // 100 ký tự trên lưới 80 cột ⇒ một lần **tự** xuống dòng, dòng trước đầy 80 cột.
    assert_eq!(term.stats().wraps, 1);
    assert_eq!(term.line(1).map(<[u8]>::len), Some(COLS));
    assert_eq!(term.line(0).map(<[u8]>::len), Some(20));
    assert_eq!((term.col(), term.row()), (20, 1));
}

// ---------------------------------------------------------------- B) điều khiển

#[test]
fn newline_cr_va_backspace() {
    let mut term = Term::new();
    assert_eq!(term.puts("abc\ndef"), 7);
    assert_eq!((term.col(), term.row()), (3, 1));
    assert_eq!(term.line(1), Some(&b"abc"[..]));
    term.putc(b'\r');
    assert_eq!(term.col(), 0);
    assert_eq!(term.stats().carriage_returns, 1);
    // `\x08` lùi **và** xoá ô (ngữ nghĩa `\b \b` của shell).
    term.puts("xy");
    term.putc(0x08);
    assert_eq!(term.col(), 1);
    // `\r` **không** xoá đuôi dòng: "def" → "xyf" (ghi đè 2 ô đầu), rồi `\x08` xoá ô cột 1.
    assert_eq!(term.line(0), Some(&b"x f"[..]));
    assert_eq!(term.stats().backspaces, 1);
    // Lùi ở cột 0 không đi xuống dưới 0 và không đụng dòng trước.
    term.putc(b'\r');
    term.putc(0x08);
    assert_eq!(term.col(), 0);
    assert_eq!(term.line(1), Some(&b"abc"[..]));
}

#[test]
fn cr_ghi_de_tu_dau_dong() {
    let mut term = Term::new();
    term.puts("abcdef");
    term.putc(b'\r');
    term.puts("XY");
    // Ghi đè **tại chỗ**, không nối vào đuôi dòng cũ.
    assert_eq!(term.line(0), Some(&b"XYcdef"[..]));
}

#[test]
fn byte_dieu_khien_bi_bo_qua_co_dem() {
    let mut term = Term::new();
    term.write(&[0x07, 0x00, 0x1b, 0x7f]);
    assert_eq!(term.stats().skipped, 4);
    assert_eq!(term.stats().chars, 0);
    assert_eq!(term.line(0), Some(&b""[..]));
    assert_eq!((term.col(), term.row()), (0, 0));
}

// ---------------------------------------------------------------- C) cuộn + scrollback

#[test]
fn man_hinh_chua_day_thi_khong_cuon() {
    let term = term_with(ROWS);
    assert_eq!(term.total_lines(), ROWS);
    assert_eq!(term.stats().scrolls, 0);
    assert_eq!(term.row(), ROWS - 1);
    assert_eq!(term.screen_line(0), Some(&line_bytes(0)[..]));
    assert_eq!(term.screen_line(ROWS), None);
}

#[test]
fn tran_man_hinh_thi_cuon_dung_so_dong() {
    let term = term_with(ROWS + 6);
    assert_eq!(term.total_lines(), ROWS + 6);
    assert_eq!(term.stats().scrolls, 6);
    // Cửa sổ dịch đúng 6 dòng: hàng 0 màn hình là dòng thứ 6, hàng cuối là dòng đang viết.
    assert_eq!(term.screen_line(0), Some(&line_bytes(6)[..]));
    assert_eq!(term.screen_line(ROWS - 1), Some(&line_bytes(ROWS + 5)[..]));
    assert_eq!(term.row(), ROWS - 1);
}

#[test]
fn scrollback_doc_lai_duoc_dong_cu() {
    let term = term_with(ROWS + 6);
    // `back = 0` là dòng con trỏ; `back = ROWS + 5` là dòng đầu tiên đã bị cuộn khỏi màn hình.
    assert_eq!(term.line(0), Some(&line_bytes(ROWS + 5)[..]));
    assert_eq!(term.line(1), Some(&line_bytes(ROWS + 4)[..]));
    assert_eq!(term.line(ROWS + 5), Some(&line_bytes(0)[..]));
    assert_eq!(term.line(ROWS + 6), None);
}

#[test]
fn vong_scrollback_ghi_de_dong_cu_nhat() {
    let total = SCROLLBACK_LINES + 50;
    let term = term_with(total);
    assert_eq!(term.total_lines(), total);
    assert_eq!(term.scrollback_kept(), SCROLLBACK_LINES);
    // `SCROLLBACK_LINES - 1` dòng gần nhất còn đọc được; xa hơn thì đã bị vòng ghi đè ⇒ `None`
    // (không trả dữ liệu rác của dòng khác).
    assert!(term.line(SCROLLBACK_LINES - 1).is_some());
    assert_eq!(term.line(SCROLLBACK_LINES), None);
    assert_eq!(term.line(total), None);
    // Dòng mới nhất vẫn đúng nội dung (vòng không làm lệch chỉ số).
    assert_eq!(term.line(0), Some(&line_bytes(total - 1)[..]));
}

// ---------------------------------------------------------------- D) render + ink

#[test]
fn render_to_mau_va_so_pixel_khop_mo_hinh() {
    let term = term_with(3);
    let mut buffer = fb();
    let drawn = term
        .render(&mut buffer, W, H, STRIDE)
        .expect("khung 640×480 vẽ được");
    // Ba nguồn phải khớp: số trả về, mô hình, và đếm lại trên framebuffer.
    assert_eq!(drawn, term.ink_pixels());
    assert_eq!(count_fg(&buffer), term.ink_pixels());
    // Ngoài vùng chữ (y ≥ 192) **không** còn pixel nào khác nền.
    for y in TEXT_HEIGHT..H {
        assert_eq!(pixel(&buffer, 0, y), BACKGROUND, "hàng {y} phải là nền");
        assert_eq!(pixel(&buffer, W - 1, y), BACKGROUND, "hàng {y} phải là nền");
    }
    // Ô đầu tiên của dòng 0 là 'l' — kiểm **theo bảng font** thay vì chép bitmap.
    let bits = glyph8x16(b'l');
    for row in 0..GLYPH8X16_H {
        for col in 0..CELL_W {
            let want = if glyph8x16_pixel(&bits, col, row) {
                FOREGROUND
            } else {
                BACKGROUND
            };
            assert_eq!(pixel(&buffer, col, row), want, "ô 'l' tại ({col},{row})");
        }
    }
}

#[test]
fn con_tro_khong_lam_lech_so_pixel() {
    // Con trỏ đứng **đè** lên một ô có glyph (sau `\r` vẫn còn chữ cũ): ink phải trừ phần bị che
    // rồi cộng đúng diện tích con trỏ — không đếm hai lần, không hụt.
    let mut term = Term::new();
    term.puts("MMMM");
    term.putc(b'\r');
    let mut buffer = fb();
    let drawn = term
        .render(&mut buffer, W, H, STRIDE)
        .expect("khung 640×480 vẽ được");
    assert_eq!(drawn, term.ink_pixels());
    assert_eq!(count_fg(&buffer), term.ink_pixels());
    // Hai hàng cuối của ô (0,0) là con trỏ ⇒ toàn FG.
    for col in 0..CELL_W {
        assert_eq!(pixel(&buffer, col, CURSOR_TOP), FOREGROUND);
        assert_eq!(pixel(&buffer, col, GLYPH8X16_H - 1), FOREGROUND);
    }
}

#[test]
fn terminal_rong_chi_co_con_tro() {
    let term = Term::new();
    assert_eq!(term.ink_pixels(), CELL_W * CURSOR_H);
    let mut buffer = fb();
    let drawn = term
        .render(&mut buffer, W, H, STRIDE)
        .expect("khung 640×480 vẽ được");
    assert_eq!(drawn, CELL_W * CURSOR_H);
    assert_eq!(count_fg(&buffer), drawn);
}

#[test]
fn ink_tang_theo_ky_tu() {
    let mut term = Term::new();
    let empty = term.ink_pixels();
    term.puts("A");
    // Sau khi gõ 'A', con trỏ sang ô kế ⇒ 'A' hiện đủ glyph, không bị che.
    assert_eq!(term.ink_pixels(), empty + glyph_ink(b'A'));
    term.puts("M");
    assert_eq!(term.ink_pixels(), empty + glyph_ink(b'A') + glyph_ink(b'M'));
}

#[test]
fn render_tu_choi_khung_hep_va_stride_sai() {
    let term = Term::new();
    let mut small = vec![0u8; 320 * 240 * 4];
    assert_eq!(
        term.render(&mut small, 320, 240, 320 * 4),
        Err(DrawError::OutOfBounds)
    );
    // Đủ rộng nhưng `stride` hẹp hơn `width * 4` ⇒ từ chối (không ghi tràn hàng).
    let mut buffer = fb();
    assert_eq!(
        term.render(&mut buffer, W, H, W * 4 - 1),
        Err(DrawError::BadStride)
    );
}

#[test]
fn render_lap_lai_cho_cung_ket_qua() {
    // Vẽ hai lần liên tiếp: lần hai phải cho **cùng** số pixel và ảnh không đổi — chứng minh
    // `render` không để lại pixel dở dang của lần trước.
    let term = term_with(2);
    let mut buffer = fb();
    let first = term.render(&mut buffer, W, H, STRIDE).expect("lần 1");
    let snapshot = buffer.clone();
    let second = term.render(&mut buffer, W, H, STRIDE).expect("lần 2");
    assert_eq!(first, second);
    assert_eq!(snapshot, buffer);
    assert_eq!(count_fg(&buffer), first);
}

// ---------------------------------------------------------------- màu

#[test]
fn mau_nen_va_mau_chu_dung_hang_so_mot_nguon() {
    // `BACKGROUND`/`FOREGROUND` phải đúng hằng của `vifast_virtio::gpu`: ảnh PPM (đen/trắng đặc)
    // được so theo đúng hai giá trị này.
    assert_eq!(BACKGROUND, COLOR_BLACK);
    assert_eq!(FOREGROUND, COLOR_WHITE);
}

// ---------------------------------------------------------------- KT-829: dirty rows

#[test]
fn dirty_moi_tao_la_toan_vung_chu_rong_tay_la_none() {
    // `KT-829`: `Term` mới ⇒ mọi hàng bẩn (chưa vẽ lần nào) ⇒ dải = toàn vùng chữ 640×384;
    // lấy ra lần hai (không ghi gì thêm) ⇒ `None`. Đây là hợp đồng để tiến trình thường trú
    // biết "không có gì để flush" thay vì đoán.
    let mut term = Term::new();
    let rect = term.take_dirty().expect("mới tạo phải bẩn toàn vùng");
    assert_eq!((rect.x, rect.y, rect.width, rect.height), (0, 0, 640, 384));
    assert!(term.take_dirty().is_none());
}

#[test]
fn dirty_ghi_dong_dau_chi_danh_dau_hang_0() {
    let mut term = Term::new();
    let _ = term.take_dirty();
    term.puts("ab");
    let rect = term.take_dirty().expect("ghi phải làm bẩn");
    assert_eq!(
        (rect.x, rect.y, rect.width, rect.height),
        (0, 0, 640, CELL_H as u32)
    );
    assert!(term.take_dirty().is_none());
}

#[test]
fn dirty_xuong_dong_danh_dau_ca_hai_hang_ke() {
    // `\n`: con trỏ rời hàng 0 (khối con trỏ cũ phải bị xoá ở lần vẽ sau) và đứng hàng 1.
    let mut term = Term::new();
    let _ = term.take_dirty();
    term.puts("ab\ncd");
    let rect = term.take_dirty().expect("ghi + xuống dòng phải bẩn");
    assert_eq!(rect.y, 0);
    assert_eq!(rect.height, (2 * CELL_H) as u32);
}

#[test]
fn dirty_cuon_man_hinh_danh_dau_toan_bo() {
    // Ghi 30 dòng ⇒ cửa sổ dịch ⇒ **mọi** hàng màn hình đều đổi vị trí ⇒ dải bẩn toàn vùng.
    let mut term = Term::new();
    let _ = term.take_dirty();
    for i in 0..30 {
        term.puts(&format!("dong{i}\n"));
    }
    assert!(term.stats().scrolls > 0);
    let rect = term.take_dirty().expect("cuộn phải bẩn");
    assert_eq!((rect.y, rect.height), (0, TEXT_HEIGHT as u32));
}

#[test]
fn render_rect_sau_ghi_them_khop_render_toan_khung() {
    // Bất biến cốt lõi của `KT-829`: framebuffer đã vẽ cũ + `render_rect(take_dirty())` sau
    // khi ghi thêm == framebuffer vẽ lại toàn khung bằng `render`, **từng byte**.
    let mut term = Term::new();
    term.puts("ViFast desktop\nshell> ls\n");
    let mut buffer = fb();
    term.render(&mut buffer, W, H, STRIDE).expect("vẽ lần đầu");
    let _ = term.take_dirty();
    // Ghi thêm ở hàng hiện tại + một ca xoá bằng `\x08` (đường bẩn khác `put_printable`).
    term.puts("f hello.elf");
    term.putc(0x08);
    term.putc(0x08);
    term.puts("g\n");
    let rect = term.take_dirty().expect("phải có dải bẩn");
    let mut patched = buffer.clone();
    term.render_rect(&mut patched, W, H, STRIDE, rect)
        .expect("vẽ dải bẩn");
    let mut full = fb();
    term.render(&mut full, W, H, STRIDE).expect("vẽ toàn khung");
    assert_eq!(patched, full);
}

#[test]
fn render_rect_tu_choi_khung_hep() {
    let term = Term::new();
    let rect = vifast_virtio::gpu::Rect::new(0, 0, 640, 16);
    let mut buffer = fb();
    assert_eq!(
        term.render_rect(&mut buffer, TEXT_WIDTH - 8, H, STRIDE, rect),
        Err(DrawError::OutOfBounds)
    );
}
