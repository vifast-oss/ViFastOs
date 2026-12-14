// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-780`** — API glyph **8×16** cho terminal tiếng Việt (`DM-12`), **song song** với 8×8.
//!
//! Terminal 80×24 trước đây vẽ bằng ô 8×8 (`gpu::glyph`), nên byte ngoài `32..=126` trả glyph
//! **rỗng**: không có cách nào hiện tiếng Việt có dấu. Đo thật cho thấy **8 px rộng là đủ**, cái
//! thiếu là **16 hàng** — để dấu thanh ở trên và dấu nặng ở dưới cùng một chữ (`ộ`) có chỗ riêng.
//!
//! Ràng buộc đã kiểm:
//! * Terminal 80 cột × 24 dòng × 16 hàng = **640×384 px** — vẫn vừa khung 640×480 (`WIN_H`/`H=480`).
//! * Bảng [`crate::glyph8x16_table::FONT8X16`] **không** thay `FONT_8X8`: `gpu_console` và mọi mốc
//!   PPM cũ của ô 8×8 giữ nguyên từng pixel; chỉ `user/gpusrv/src/term.rs` chuyển sang API này.
//! * Ô vẫn **1 byte** trong lưới ký tự; chữ Việt dùng mã ô `0x80..` ([`crate::glyph8x16_table::FONT8X16_VI_BASE`]).
//!   Đổi sang `u16`/ô sẽ làm bộ đệm dòng phình quá stack U-mode 32 KiB.
//!
//! Ánh xạ ký tự → mã ô nằm ở [`cell_of_char`]: ASCII in được giữ nguyên mã, chữ Việt lấy
//! `0x80 + vị trí` trong [`crate::glyph8x16_table::FONT8X16_VI`].

pub use crate::glyph8x16_table::{
    FONT8X16, FONT8X16_EXTRA, FONT8X16_EXTRA_BASE, FONT8X16_EXTRA_LEN, FONT8X16_FIRST,
    FONT8X16_LAST, FONT8X16_VI, FONT8X16_VI_BASE, FONT8X16_VI_LEN, GLYPH8X16_H, GLYPH8X16_W,
};

/// Glyph 8×16 của **mã ô** `code`. Mã ngoài bảng trả glyph rỗng (không panic, không đọc ngoài bảng —
/// cùng luật fail-closed của [`crate::gpu::glyph`]).
pub const fn glyph8x16(code: u8) -> [u8; GLYPH8X16_H] {
    let idx = if code >= FONT8X16_FIRST && code <= FONT8X16_LAST {
        (code - FONT8X16_FIRST) as usize
    } else if code >= FONT8X16_VI_BASE {
        let vi = (code - FONT8X16_VI_BASE) as usize;
        if vi < FONT8X16_VI_LEN {
            (FONT8X16_LAST - FONT8X16_FIRST + 1) as usize + vi
        } else if code >= FONT8X16_EXTRA_BASE {
            let extra = (code - FONT8X16_EXTRA_BASE) as usize;
            if extra < FONT8X16_EXTRA_LEN {
                (FONT8X16_LAST - FONT8X16_FIRST + 1) as usize + FONT8X16_VI_LEN + extra
            } else {
                return [0u8; GLYPH8X16_H];
            }
        } else {
            return [0u8; GLYPH8X16_H];
        }
    } else {
        return [0u8; GLYPH8X16_H];
    };
    FONT8X16[idx]
}

/// `true` ⇔ `code` có glyph **thật** (ASCII in được hoặc một trong 62 ký tự Việt).
pub const fn glyph8x16_supported(code: u8) -> bool {
    if code >= FONT8X16_FIRST && code <= FONT8X16_LAST {
        return true;
    }
    if code < FONT8X16_VI_BASE {
        return false;
    }
    let vi = (code - FONT8X16_VI_BASE) as usize;
    if vi < FONT8X16_VI_LEN {
        return true;
    }
    if code < FONT8X16_EXTRA_BASE {
        return false;
    }
    ((code - FONT8X16_EXTRA_BASE) as usize) < FONT8X16_EXTRA_LEN
}

/// `true` ⇔ pixel `(col, row)` của glyph `bits` được bật (bit 0 = trái nhất).
pub const fn glyph8x16_pixel(bits: &[u8; GLYPH8X16_H], col: usize, row: usize) -> bool {
    if col >= GLYPH8X16_W || row >= GLYPH8X16_H {
        return false;
    }
    bits[row] >> col & 1 != 0
}

/// Số pixel bật của một glyph (mô hình mực cho test).
pub const fn glyph8x16_ink(bits: &[u8; GLYPH8X16_H]) -> usize {
    let mut total = 0;
    let mut row = 0;
    while row < GLYPH8X16_H {
        total += bits[row].count_ones() as usize;
        row += 1;
    }
    total
}

/// Mã ô cho `ch`: ASCII in được giữ nguyên; chữ Việt lấy `0x80 + vị trí`; còn lại `None`
/// (người gọi quyết định — `term.rs` vẽ dấu `?` qua [`crate::gpu::glyph8x16`] của `b'?'`).
pub fn cell_of_char(ch: char) -> Option<u8> {
    let cp = ch as u32;
    if (FONT8X16_FIRST as u32..=FONT8X16_LAST as u32).contains(&cp) {
        return Some(cp as u8);
    }
    let mut i = 0;
    while i < FONT8X16_VI.len() {
        if FONT8X16_VI[i] == ch {
            return Some(FONT8X16_VI_BASE + i as u8);
        }
        i += 1;
    }
    let mut j = 0;
    while j < FONT8X16_EXTRA.len() {
        if FONT8X16_EXTRA[j] == ch {
            return Some(FONT8X16_EXTRA_BASE + j as u8);
        }
        j += 1;
    }
    None
}

/// `true` ⇔ [`cell_of_char`] trả `Some` (dùng cho test/chẩn đoán).
pub fn cell_supported(ch: char) -> bool {
    cell_of_char(ch).is_some()
}

/// Số pixel rộng của chuỗi `s` khi vẽ bằng ô 8×16 (ký tự không có mã ô vẫn chiếm một ô — vẽ `?`).
pub fn text8x16_width(s: &str) -> usize {
    s.chars().count() * GLYPH8X16_W
}

/// Vẽ `s` bằng ô **8×16** tại `(x, y)`, mỗi ô nền `bg` rồi glyph màu `fg`.
///
/// Ký tự không có trong bảng ([`cell_of_char`] trả `None`) vẽ dấu `?` — **không** bỏ qua im lặng:
/// terminal phải cho người dùng thấy "ký tự này không hiển thị được", đúng luật glyph thay thế.
///
/// Kiểm biên **fail-closed** như [`crate::gpu::draw_text16`]: cả khối phải nằm trong khung, nếu
/// không thì trả lỗi và **không** ghi gì (không nửa vời).
///
/// **Chín tham số là chủ ý** — giữ đúng chữ ký [`crate::gpu::draw_text16`] để `term.rs` đổi cỡ ô
/// mà không phải viết lại đường gọi.
#[allow(clippy::too_many_arguments)]
pub fn draw_text8x16(
    fb: &mut [u8],
    width: usize,
    height: usize,
    stride: usize,
    x: usize,
    y: usize,
    s: &str,
    fg: u32,
    bg: u32,
) -> Result<(), crate::gpu::DrawError> {
    use crate::gpu::{fill_rect, put_pixel, DrawError, Rect};
    let block_w = text8x16_width(s);
    let right = x.checked_add(block_w).ok_or(DrawError::Overflow)?;
    let bottom = y.checked_add(GLYPH8X16_H).ok_or(DrawError::Overflow)?;
    if right > width || bottom > height {
        return Err(DrawError::OutOfBounds);
    }
    let mut cx = x;
    for ch in s.chars() {
        let code = cell_of_char(ch).unwrap_or(b'?');
        let bits = glyph8x16(code);
        fill_rect(
            fb,
            width,
            height,
            stride,
            Rect::new(cx as u32, y as u32, GLYPH8X16_W as u32, GLYPH8X16_H as u32),
            bg,
        )?;
        for (row, bits_row) in bits.iter().enumerate() {
            if *bits_row == 0 {
                continue;
            }
            for col in 0..GLYPH8X16_W {
                if bits_row >> col & 1 != 0 {
                    put_pixel(fb, width, height, stride, cx + col, y + row, fg)?;
                }
            }
        }
        cx += GLYPH8X16_W;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Bảng phải phủ **đủ** ASCII in được 95 ký tự — thiếu một cái là terminal mất chữ.
    #[test]
    fn bang_phu_du_ascii_in_duoc() {
        for cp in 0x20u8..=0x7E {
            assert!(
                glyph8x16_supported(cp),
                "mã ô 0x{cp:02X} không có glyph trong bảng 8×16"
            );
            // Dấu cách **đúng là** rỗng (0 pixel) — chỉ kiểm có nét từ `!` trở đi.
            if cp != b' ' {
                assert!(
                    glyph8x16_ink(&glyph8x16(cp)) > 0,
                    "glyph của 0x{cp:02X} rỗng"
                );
            }
        }
    }

    /// Đủ **68** ký tự tiếng Việt: 12 nguyên âm × 6 dạng (trừ 6 nguyên âm ASCII trơn) + `đ`/`Đ`. Đây là bất biến của
    /// "OS tiếng Việt là chính" ở tầng terminal (`DM-12`).
    #[test]
    fn bang_phu_du_chu_tieng_viet() {
        let tat_ca = "ăâêôơưàáảãạằắẳẵặầấẩẫậèéẻẽẹềếểễệìíỉĩịòóỏõọồốổỗộờớởỡợùúủũụừứửữựỳýỷỹỵđĐ";
        assert_eq!(tat_ca.chars().count(), 68, "danh sách phải đủ 68");
        for ch in tat_ca.chars() {
            let cell = cell_of_char(ch).unwrap_or_else(|| panic!("thiếu mã ô cho {ch}"));
            assert!(
                glyph8x16_supported(cell),
                "{ch} có mã ô 0x{cell:02X} nhưng không trong bảng"
            );
            assert!(glyph8x16_ink(&glyph8x16(cell)) > 0, "glyph của {ch} rỗng");
        }
    }

    /// Ký tự ngoài bảng phải trả `None` **và** glyph rỗng — không panic, không đọc ngoài mảng.
    #[test]
    fn ky_tu_ngoai_bang_tra_none_va_glyph_rong() {
        for ch in ['漢', 'あ', '한', '\u{FFFD}', '☃'] {
            assert_eq!(cell_of_char(ch), None, "{ch} không được có mã ô");
        }
        // Dải hợp lệ: ASCII `0x20..0x7E`, Việt `0x80..=0xC3`, dấu câu `0xC4..=0xD2`;
        // nên mã ngoài bảng bắt đầu từ `0xD3`.
        for code in [0x00u8, 0x1F, 0x7F, 0xD3, 0xE0, 0xFF] {
            assert!(!glyph8x16_supported(code), "0x{code:02X} không được hỗ trợ");
            assert_eq!(
                glyph8x16(code),
                [0u8; GLYPH8X16_H],
                "0x{code:02X} phải rỗng"
            );
        }
    }

    /// Mã ô ASCII phải **giữ nguyên** `0x20..=0x7E` (không dồn lại) để lưới ký tự cũ không đổi.
    #[test]
    fn ma_o_ascii_giu_nguyen() {
        for cp in 0x20u8..=0x7E {
            assert_eq!(cell_of_char(cp as char), Some(cp));
        }
        // Chữ Việt bắt đầu đúng `0x80` và không đè lên ASCII.
        assert_eq!(cell_of_char('à'), Some(FONT8X16_VI_BASE));
        assert!(cell_of_char('Đ').expect("Đ") > 0x7E);
    }

    /// Dấu **nặng** phải nằm ở **nửa dưới** ô (hàng ≥ 12) đối với `ộ` — nếu không thì ô 8×16
    /// chẳng giải quyết gì so với 8×8. Đây là ca khẳng định *lý do* đổi cỡ ô.
    #[test]
    fn dau_nang_nam_nua_duoi_o() {
        let cell = cell_of_char('ộ').expect("ộ");
        let bits = glyph8x16(cell);
        let lower: usize = (12..GLYPH8X16_H)
            .map(|r| bits[r].count_ones() as usize)
            .sum();
        assert!(
            lower > 0,
            "dấu nặng của 'ộ' phải có pixel ở nửa dưới ô (hàng ≥ 12) — nếu không, ô 8×16 vô nghĩa"
        );
    }

    /// **`KT-784`** — 15 dấu câu/tiền tệ hay gặp trong văn bản tiếng Việt phải có ô thật (trước đây
    /// hiện `?`): gạch ngang dài, ngoặc kép/đơn cong, ellipsis, bullet, `₫` và vài ký hiệu tiền tệ/độ.
    #[test]
    fn dau_cau_tieng_viet_co_o_that() {
        let ds = "—–“”‘’…•₫€£¥°×÷";
        assert_eq!(ds.chars().count(), 15, "danh sách phải đủ 15");
        for ch in ds.chars() {
            let cell = cell_of_char(ch)
                .unwrap_or_else(|| panic!("thiếu mã ô cho {ch:?} (U+{:04X})", ch as u32));
            assert!(
                cell >= FONT8X16_EXTRA_BASE,
                "{ch:?} phải nằm trong dải mở rộng (>= 0x{base:02X}), được 0x{cell:02X}",
                base = FONT8X16_EXTRA_BASE
            );
            assert!(
                glyph8x16_supported(cell),
                "{ch:?} có mã nhưng không trong bảng"
            );
            assert!(glyph8x16_ink(&glyph8x16(cell)) > 0, "glyph của {ch:?} rỗng");
        }
        // Đồng tiền Việt phải hiện được — OS tiếng Việt không được hiện `?` cho `₫`.
        assert!(cell_supported('₫'), "thiếu ô cho ký hiệu đồng");
    }
}
