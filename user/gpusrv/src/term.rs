// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-435`** (`D2-294`, `D2-296`) — **terminal đồ hoạ** trên framebuffer `virtio-gpu`:
//! lưới ký tự 8×8, **scrollback vòng**, và API `write`/`puts` cho shell/vishell.
//!
//! # Vì sao là **mô-đun của `gpusrv`**, không phải crate mới
//!
//! Terminal chỉ có nghĩa khi có **thiết bị vẽ**: `gpusrv` đã sở hữu `GpuSrv` (create_2d →
//! attach_backing → set_scanout → flush) và framebuffer 640×480 nằm trong khung DMA 2 MiB của nó.
//! Đặt mô-đun ở đây nghĩa là `gpu_qemu` (probe U-mode) gọi **một** API — không mở thêm crate,
//! không thêm khe `Untyped`, không đụng `spec/` (`term.vidl` **không** đổi: terminal này là đường
//! **hiển thị** thêm vào, cạnh console UART đang chạy).
//!
//! # Một nguồn cho font và cho phép vẽ
//!
//! Bảng **font 8×8 ASCII 32..126** và ba hàm `fill_rect`/`put_pixel`/`glyph_pixel` đã nằm ở
//! `vifast_virtio::gpu` (`KT-263`/`KT-271`, crate **thuần**, host-test được). Mô-đun này **không**
//! chép lại một bit font nào (`D2-110A`): nó chỉ thêm phần **mô hình terminal** — hàng đợi dòng,
//! con trỏ, cuộn, scrollback — rồi vẽ từng ô bằng đúng bảng font đó.
//!
//! # Vì sao màn hình là **cửa sổ của scrollback** (không copy khi cuộn)
//!
//! Một terminal thật không "dời" ký tự khi cuộn: nó chỉ **dịch cửa sổ** trên một vòng dòng. Ở đây
//! dòng thứ `v` (đánh số ảo, tăng vô hạn) nằm ở `lines[v % SCROLLBACK_LINES]`, và màn hình là
//! `[total - ROWS, total)` — nên `\n` ở dòng cuối chỉ **tăng một con số**, không `memmove` 1.920 ô.
//! Hệ quả đo được: cuộn 1.000 dòng vẫn là O(1) mỗi dòng, và lịch sử vẫn đọc lại được
//! ([`Term::line`]) cho tới khi vòng ghi đè dòng cũ nhất.
//!
//! # Ngân sách bộ nhớ (lý do của [`SCROLLBACK_LINES`] = **160**, không phải 400)
//!
//! Stack U-mode của rig `product-gpu` là **32 KiB** (`USER_STACK_BYTES = 0x8000`,
//! `v2/kernel/vifast-plat-riscv64/src/user.rs`). Ba mức đã **đo trên ảnh thật**:
//!
//! | `SCROLLBACK_LINES` | bộ nhớ `Term` | kết quả boot |
//! |---:|---:|---|
//! | 400 (đề xuất ban đầu) | 32.000 B | không dựng nổi — một mình nó chiếm cả stack |
//! | 256 | 20.480 B | **tràn** stack (`# u-mode fault … reason=NotMapped` dưới đáy stack) khi giá trị bị sao chép thêm một lần lúc dựng |
//! | **160** | **12.800 B** (~39 % stack) | **boot được**, còn chỗ cho khung gọi và biến của probe |
//!
//! Con số **đo được** này in ra evidence (`# term: screen … capacity=160`), không phải hằng trang
//! trí. Vá đúng chỗ tràn: `term::EMPTY` (const) để probe dựng **một** bản thay vì qua giá trị tạm.
//!
//! # Phần **không** thuộc mô-đun này
//!
//! Con trỏ **nhấp nháy** cần đồng hồ (U-mode không có cap timer — `D2-275` Q5 #2) nên dùng con
//! trỏ khối **đứng yên** (`_` ở ô hiện tại); hiệu ứng thời gian thuộc một task sau. Đọc bàn phím
//! là việc của `inputsrv` (`term.vidl` `get`), không phải của terminal hiển thị.

use vifast_virtio::glyph8x16::{
    cell_of_char, glyph8x16, glyph8x16_pixel, GLYPH8X16_H, GLYPH8X16_W,
};
use vifast_virtio::gpu::{fill_rect, put_pixel, DrawError, Rect, COLOR_BLACK, COLOR_WHITE};

/// Số cột ký tự của lưới (`640 / 8`).
pub const COLS: usize = 80;
/// Số dòng **hiển thị** của lưới (màn hình terminal cổ điển 80×24; 24 × 8 = 192 px).
pub const ROWS: usize = 24;
/// Số dòng **lịch sử** của vòng scrollback — xem đầu tệp (ngân sách stack 32 KiB).
///
/// `KT-435` đo trên ảnh thật: `Term` là một giá trị ~`LINES × 80` byte **nằm trên stack** của
/// probe (`v2/user/programs/gpu_qemu.rs`), và stack U-mode của rig là 32 KiB
/// (`USER_STACK_BYTES = 0x8000`). 160 dòng × 80 cột = **12.800 B** là mức đã **đo boot được**;
/// **256** dòng (20.480 B) từng làm tràn stack (`# u-mode fault … reason=NotMapped` dưới đáy stack)
/// khi giá trị bị sao chép thêm một lần lúc dựng. Con số này in ra evidence, không phải ẩn.
pub const SCROLLBACK_LINES: usize = 160;

/// Số byte một dòng (`COLS` — mỗi ô một byte ASCII, không UTF-8 nhiều byte).
pub const LINE_BYTES: usize = COLS;
/// Rộng một ô ký tự (pixel) — `GLYPH8X16_W` (8).
///
/// **`KT-780`** (`DM-12`): terminal đổi từ ô 8×8 sang **8×16** để có chỗ cho dấu tiếng Việt
/// (thanh ở trên + nặng ở dưới cùng một chữ). 8 px rộng vẫn đủ nét; 16 hàng mới là thứ 8×8 thiếu.
pub const CELL_W: usize = GLYPH8X16_W;
/// Cao một ô ký tự (pixel) — `GLYPH8X16_H` (16).
pub const CELL_H: usize = GLYPH8X16_H;
/// Rộng vùng chữ (pixel) = `COLS × CELL_W`.
pub const TEXT_WIDTH: usize = COLS * CELL_W;
/// Cao vùng chữ (pixel) = `ROWS × CELL_H`.
pub const TEXT_HEIGHT: usize = ROWS * CELL_H;
/// Màu nền của terminal (`0xff000000` — đen đặc, không trong suốt).
pub const BACKGROUND: u32 = COLOR_BLACK;
/// Màu chữ.
pub const FOREGROUND: u32 = COLOR_WHITE;
/// Cao (pixel) của con trỏ khối: gạch chân 2 hàng cuối của ô.
pub const CURSOR_H: usize = 2;
/// Hàng pixel bắt đầu của con trỏ trong ô (`GLYPH8X16_H - CURSOR_H`).
pub const CURSOR_TOP: usize = GLYPH8X16_H - CURSOR_H;

// Bất biến biên dịch: lưới phải phủ **đúng** vùng chữ của framebuffer 640×480, và vòng lịch sử
// phải chứa được ít nhất một màn hình (nếu không, "scrollback" là nói suông).
const _: () = assert!(COLS == 80);
const _: () = assert!(TEXT_WIDTH == 640);
const _: () = assert!(TEXT_HEIGHT == 384);
const _: () = assert!(SCROLLBACK_LINES >= ROWS);

/// Bộ đếm của terminal — in **nguyên văn** vào evidence (`D2-102`: số đo, không phải số trang trí).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TermStats {
    /// Số ký tự ASCII in được **đã ghi** vào lưới.
    pub chars: u64,
    /// Số `\n` người gọi gửi (kể cả tự xuống dòng khi hết cột? **không** — xem [`Self::wraps`]).
    pub newlines: u64,
    /// Số lần **tự** xuống dòng vì hết cột.
    pub wraps: u64,
    /// Số dòng đã bị **cuộn khỏi** màn hình (cửa sổ dịch xuống).
    pub scrolls: u64,
    /// Số `\r`.
    pub carriage_returns: u64,
    /// Số `\x08`.
    pub backspaces: u64,
    /// Số byte điều khiển/không ASCII **bỏ qua** (không vẽ, có đếm — không im lặng).
    pub skipped: u64,
}

/// Terminal 80×24 với vòng scrollback [`SCROLLBACK_LINES`] dòng.
///
/// API theo `KT-435`: [`Term::write`] (bytes) và [`Term::puts`] (str); `\n` xuống dòng, `\r` về
/// cột 0, `\x08` lùi và **xoá** ô (đúng ngữ nghĩa shell `\b \b`), byte khác ASCII 32..126 bị bỏ
/// qua **có đếm** ([`TermStats::skipped`]).
///
/// `Term` **không** sở hữu framebuffer: [`Term::render`] nhận `&mut [u8]` (cùng khuôn
/// `vifast_virtio::gpu::draw_text`) nên chạy được cả trên QEMU lẫn host test.
#[derive(Clone)]
pub struct Term {
    /// `lines[v % SCROLLBACK_LINES]` = dòng ảo thứ `v` (mỗi ô một byte ASCII).
    lines: [[u8; LINE_BYTES]; SCROLLBACK_LINES],
    /// Số byte có nghĩa của từng dòng (`0..=COLS`) — đuôi dòng là ô trống, không cần ghi.
    lens: [u8; SCROLLBACK_LINES],
    /// **`KT-829`** — hàng **màn hình** (`0..ROWS`) đã thay đổi từ lần [`Term::take_dirty`] gần
    /// nhất (kể cả ô có con trỏ khối — render vẽ con trỏ vào ô nên di chuyển con trỏ cũng bẩn).
    /// Cuộn màn hình ⇒ **mọi** hàng bẩn (cửa sổ dịch). Terminal thường trú (`termsrv` desktop)
    /// chỉ flush đúng dải này thay vì toàn khung 640×480 mỗi ký tự.
    dirty: [bool; ROWS],
    /// Số dòng ảo đã **mở** (≥ 1; dòng cuối là dòng con trỏ đang đứng).
    total: usize,
    /// Cột con trỏ (`0..=COLS`; `COLS` chỉ thoáng qua trước khi tự xuống dòng).
    col: usize,
    /// Bộ đếm.
    stats: TermStats,
}

impl Default for Term {
    fn default() -> Self {
        Self::new()
    }
}

/// `Term` rỗng ở dạng **const** — chương trình U-mode dùng `let mut term = term::EMPTY;` để dựng
/// giá trị **một lần** từ `.rodata` thay vì qua một giá trị tạm trên stack (bài học tràn stack
/// `KT-435`: `let term = Term::new()` sinh thêm một bản 12,8 KiB trong khung gọi).
pub const EMPTY: Term = Term::new();

impl Term {
    /// Terminal rỗng: một dòng trống (con trỏ ở `(0, 0)`).
    pub const fn new() -> Self {
        Self {
            lines: [[0u8; LINE_BYTES]; SCROLLBACK_LINES],
            lens: [0u8; SCROLLBACK_LINES],
            dirty: [true; ROWS],
            total: 1,
            col: 0,
            stats: TermStats {
                chars: 0,
                newlines: 0,
                wraps: 0,
                scrolls: 0,
                carriage_returns: 0,
                backspaces: 0,
                skipped: 0,
            },
        }
    }

    /// Số cột của lưới ([`COLS`]).
    pub const fn cols(&self) -> usize {
        COLS
    }

    /// Số dòng hiển thị ([`ROWS`]).
    pub const fn rows(&self) -> usize {
        ROWS
    }

    /// Sức chứa vòng lịch sử ([`SCROLLBACK_LINES`]).
    pub const fn scrollback_capacity(&self) -> usize {
        SCROLLBACK_LINES
    }

    /// Số dòng **còn giữ được** trong vòng (`min(total, SCROLLBACK_LINES)`).
    pub fn scrollback_kept(&self) -> usize {
        self.total.min(SCROLLBACK_LINES)
    }

    /// Tổng số dòng ảo đã mở (kể cả dòng đang đứng) — `≥ 1`.
    pub const fn total_lines(&self) -> usize {
        self.total
    }

    /// Cột con trỏ hiện tại.
    pub const fn col(&self) -> usize {
        self.col
    }

    /// Dòng con trỏ hiện tại **trong màn hình** (`0..ROWS`).
    pub fn row(&self) -> usize {
        self.cursor_row()
    }

    /// Bộ đếm (copy — in evidence).
    pub const fn stats(&self) -> TermStats {
        self.stats
    }

    /// Ghi `bytes` (API `term.write`): mỗi byte theo bảng điều khiển ở đầu [`Term`].
    ///
    /// Trả số byte **đã tiêu thụ** (luôn bằng `bytes.len()` — terminal không từ chối byte nào;
    /// byte lạ bị bỏ qua **có đếm** chứ không làm nghẽn người gọi).
    pub fn write(&mut self, bytes: &[u8]) -> usize {
        // **`KT-780`** — văn bản là **UTF-8**: giải mã để ký tự tiếng Việt (nhiều byte) thành **một**
        // ô, thay vì mỗi byte thành một ô rác. Byte điều khiển (`\n`, `\r`, `0x08`) và ASCII vẫn đi
        // thẳng đường cũ nên hành vi cũ không đổi. Ký tự ngoài bảng vẽ `?` và **đếm** vào `skipped`
        // (không bỏ im lặng hoàn toàn).
        let mut i = 0;
        while i < bytes.len() {
            let b = bytes[i];
            if b < 0x80 {
                self.putc(b);
                i += 1;
                continue;
            }
            let len = if b >= 0xf0 {
                4
            } else if b >= 0xe0 {
                3
            } else if b >= 0xc0 {
                2
            } else {
                0
            };
            if len == 0 || i + len > bytes.len() {
                self.stats.skipped += 1;
                self.put_printable(b'?');
                i += 1;
                continue;
            }
            match core::str::from_utf8(&bytes[i..i + len]) {
                Ok(text) => {
                    let ch = text.chars().next().unwrap_or('?');
                    match cell_of_char(ch) {
                        // `put_printable` **đã** tăng `stats.chars` — không cộng lần hai.
                        Some(cell) => self.put_printable(cell),
                        None => {
                            self.stats.skipped += 1;
                            self.put_printable(b'?');
                        }
                    }
                }
                Err(_) => {
                    self.stats.skipped += 1;
                    self.put_printable(b'?');
                }
            }
            i += len;
        }
        bytes.len()
    }

    /// Ghi một chuỗi (`term.puts`).
    pub fn puts(&mut self, text: &str) -> usize {
        self.write(text.as_bytes())
    }

    /// Ghi **một** byte (đơn vị của mọi đường khác).
    pub fn putc(&mut self, byte: u8) {
        match byte {
            b'\n' => {
                self.stats.newlines += 1;
                self.advance_line();
                self.col = 0;
            }
            b'\r' => {
                self.stats.carriage_returns += 1;
                self.col = 0;
                self.mark_cursor_row();
            }
            0x08 => {
                self.stats.backspaces += 1;
                if self.col > 0 {
                    self.col -= 1;
                    self.erase_cell();
                }
            }
            // ASCII in được **hoặc** mã ô tiếng Việt `0x80..` (`KT-780`).
            0x20..=0x7e => self.put_printable(byte),
            0x80..=0xff => self.put_printable(byte),
            _ => self.stats.skipped += 1,
        }
    }

    /// Dòng **lịch sử** thứ `back` (0 = dòng con trỏ, 1 = dòng trước, …) — `None` khi đã bị vòng
    /// ghi đè hoặc `back` vượt quá lịch sử còn giữ.
    pub fn line(&self, back: usize) -> Option<&[u8]> {
        let virtual_line = self.total.checked_sub(1)?.checked_sub(back)?;
        if virtual_line < self.first_kept() {
            return None;
        }
        let index = self.index_of(virtual_line);
        let len = self.lens[index] as usize;
        self.lines[index].get(..len)
    }

    /// Dòng **màn hình** thứ `row` (`0..ROWS`) — `None` khi `row` ngoài lưới hoặc dòng ảo chưa
    /// được mở (màn hình ngắn hơn lưới).
    pub fn screen_line(&self, row: usize) -> Option<&[u8]> {
        if row >= ROWS {
            return None;
        }
        let virtual_line = self.top() + row;
        if virtual_line >= self.total || virtual_line < self.first_kept() {
            return None;
        }
        let index = self.index_of(virtual_line);
        let len = self.lens[index] as usize;
        self.lines[index].get(..len)
    }

    /// Số pixel **chữ** (FG) mà [`Term::render`] sẽ tô: tổng bit bật của mọi glyph hiển thị, trừ
    /// phần bị con trỏ khối ghi đè rồi cộng đúng `CELL_W × CURSOR_H` của con trỏ.
    ///
    /// Đây là **phép đo độc lập** với framebuffer: `render` trả cùng con số, và bộ kiểm PPM đếm
    /// lại trên ảnh chụp — ba nguồn phải khớp (`KT-435` nghiệm thu).
    pub fn ink_pixels(&self) -> usize {
        let mut ink = 0usize;
        for row in 0..ROWS {
            let Some(line) = self.screen_line(row) else {
                continue;
            };
            for &byte in line {
                ink += glyph_ink(byte, 0);
            }
        }
        if self.cursor_visible() {
            if let Some(&byte) = self
                .screen_line(self.cursor_row())
                .and_then(|line| line.get(self.col))
            {
                // Con trỏ khối nằm **đè** lên ô hiện tại: bỏ phần glyph ở hai hàng cuối rồi cộng
                // đúng diện tích con trỏ (nếu không, con số sẽ lệch theo ký tự dưới con trỏ).
                ink -= glyph_ink(byte, CURSOR_TOP);
            }
            ink += CELL_W * CURSOR_H;
        }
        ink
    }

    /// Vẽ màn hình lên framebuffer `width × height` / `stride` byte mỗi hàng.
    ///
    /// (1) tô **toàn khung** bằng [`BACKGROUND`] (không để lại pixel cũ ngoài vùng chữ),
    /// (2) vẽ từng ô đã ghi bằng glyph **8×16** (`vifast_virtio::glyph8x16`) màu [`FOREGROUND`],
    /// (3) vẽ con trỏ khối ở ô hiện tại.
    ///
    /// Trả **số pixel FG đã tô** — phải bằng [`Term::ink_pixels`] (bất biến của test host, và là
    /// con số bộ kiểm PPM so lại trên ảnh chụp thật).
    pub fn render(
        &self,
        fb: &mut [u8],
        width: usize,
        height: usize,
        stride: usize,
    ) -> Result<usize, DrawError> {
        if width < TEXT_WIDTH || height < TEXT_HEIGHT {
            return Err(DrawError::OutOfBounds);
        }
        let screen = Rect::new(0, 0, width as u32, height as u32);
        fill_rect(fb, width, height, stride, screen, BACKGROUND)?;
        let mut drawn = 0usize;
        for row in 0..ROWS {
            let Some(line) = self.screen_line(row) else {
                continue;
            };
            let y = row * CELL_H;
            for (col, &byte) in line.iter().enumerate() {
                let x = col * CELL_W;
                let bits = glyph8x16(byte);
                for bit_row in 0..GLYPH8X16_H {
                    for bit_col in 0..GLYPH8X16_W {
                        if glyph8x16_pixel(&bits, bit_col, bit_row) {
                            put_pixel(
                                fb,
                                width,
                                height,
                                stride,
                                x + bit_col,
                                y + bit_row,
                                FOREGROUND,
                            )?;
                            drawn += 1;
                        }
                    }
                }
            }
        }
        if self.cursor_visible() {
            if let Some(&byte) = self
                .screen_line(self.cursor_row())
                .and_then(|line| line.get(self.col))
            {
                drawn -= glyph_ink(byte, CURSOR_TOP);
            }
            let rect = Rect::new(
                (self.col * CELL_W) as u32,
                (self.cursor_row() * CELL_H + CURSOR_TOP) as u32,
                CELL_W as u32,
                CURSOR_H as u32,
            );
            fill_rect(fb, width, height, stride, rect, FOREGROUND)?;
            drawn += CELL_W * CURSOR_H;
        }
        Ok(drawn)
    }

    /// **`KT-829`** — lấy dải hàng đã bẩn (`min..=max`) dưới dạng [`Rect`] pixel (x=0, rộng
    /// toàn hàng chữ) và **xoá** cờ bẩn; `None` khi không có gì thay đổi. Mới tạo ⇒ toàn bộ
    /// vùng chữ (hàng nào cũng "chưa vẽ lần nào").
    pub fn take_dirty(&mut self) -> Option<Rect> {
        let mut lo: Option<usize> = None;
        let mut hi = 0usize;
        for (row, &is_dirty) in self.dirty.iter().enumerate() {
            if is_dirty {
                if lo.is_none() {
                    lo = Some(row);
                }
                hi = row;
            }
        }
        let lo = lo?;
        self.dirty = [false; ROWS];
        Some(Rect::new(
            0,
            (lo * CELL_H) as u32,
            TEXT_WIDTH as u32,
            ((hi - lo + 1) * CELL_H) as u32,
        ))
    }

    /// **`KT-829`** — như [`Term::render`] nhưng chỉ vẽ trong `rect`: tô nền, vẽ ô giao `rect`,
    /// vẽ phần con trỏ giao `rect`. Trả số pixel FG đã tô **trong** `rect` (cùng phép trừ glyph
    /// dưới con trỏ như `render`, giới hạn trong `rect`). Bất biến cần giữ: sau khi ghi thêm,
    /// `render_rect(take_dirty())` trên framebuffer cũ cho **đúng** kết quả của `render` toàn
    /// khung trong dải đó (test host của KT-829).
    pub fn render_rect(
        &self,
        fb: &mut [u8],
        width: usize,
        height: usize,
        stride: usize,
        rect: Rect,
    ) -> Result<usize, DrawError> {
        if width < TEXT_WIDTH || height < TEXT_HEIGHT {
            return Err(DrawError::OutOfBounds);
        }
        if rect.width == 0 || rect.height == 0 {
            return Ok(0);
        }
        let x_lo = rect.x as usize;
        let x_hi = x_lo.saturating_add(rect.width as usize);
        let y_lo = rect.y as usize;
        let y_hi = y_lo.saturating_add(rect.height as usize);
        fill_rect(fb, width, height, stride, rect, BACKGROUND)?;
        let mut drawn = 0usize;
        let row_lo = (y_lo / CELL_H).min(ROWS - 1);
        let row_hi = ((y_hi.saturating_sub(1) / CELL_H).min(ROWS - 1)).max(row_lo);
        for row in row_lo..=row_hi {
            let Some(line) = self.screen_line(row) else {
                continue;
            };
            let y = row * CELL_H;
            for (col, &byte) in line.iter().enumerate() {
                let x = col * CELL_W;
                if x + CELL_W <= x_lo || x >= x_hi {
                    continue;
                }
                let bits = glyph8x16(byte);
                for bit_row in 0..GLYPH8X16_H {
                    let py = y + bit_row;
                    if py < y_lo || py >= y_hi {
                        continue;
                    }
                    for bit_col in 0..GLYPH8X16_W {
                        let px = x + bit_col;
                        if px < x_lo || px >= x_hi {
                            continue;
                        }
                        if glyph8x16_pixel(&bits, bit_col, bit_row) {
                            put_pixel(fb, width, height, stride, px, py, FOREGROUND)?;
                            drawn += 1;
                        }
                    }
                }
            }
        }
        if self.cursor_visible() {
            let cx = self.col * CELL_W;
            let cy = self.cursor_row() * CELL_H + CURSOR_TOP;
            // Trừ đúng số pixel glyph đã đếm ở phần hai hàng cuối của ô con trỏ trong `rect`.
            if let Some(&byte) = self
                .screen_line(self.cursor_row())
                .and_then(|line| line.get(self.col))
            {
                let bits = glyph8x16(byte);
                let mut overdrawn = 0usize;
                for bit_row in CURSOR_TOP..GLYPH8X16_H {
                    let py = self.cursor_row() * CELL_H + bit_row;
                    if py < y_lo || py >= y_hi {
                        continue;
                    }
                    for bit_col in 0..GLYPH8X16_W {
                        let px = cx + bit_col;
                        if px < x_lo || px >= x_hi {
                            continue;
                        }
                        if glyph8x16_pixel(&bits, bit_col, bit_row) {
                            overdrawn += 1;
                        }
                    }
                }
                drawn = drawn.saturating_sub(overdrawn);
            }
            let ix_lo = x_lo.max(cx);
            let ix_hi = x_hi.min(cx + CELL_W);
            let iy_lo = y_lo.max(cy);
            let iy_hi = y_hi.min(cy + CURSOR_H);
            if ix_hi > ix_lo && iy_hi > iy_lo {
                let inter = Rect::new(
                    ix_lo as u32,
                    iy_lo as u32,
                    (ix_hi - ix_lo) as u32,
                    (iy_hi - iy_lo) as u32,
                );
                fill_rect(fb, width, height, stride, inter, FOREGROUND)?;
                drawn += (ix_hi - ix_lo) * (iy_hi - iy_lo);
            }
        }
        Ok(drawn)
    }

    // -- nội bộ --------------------------------------------------------------

    /// Chỉ số vòng của dòng ảo `virtual_line`.
    const fn index_of(&self, virtual_line: usize) -> usize {
        virtual_line % SCROLLBACK_LINES
    }

    /// Dòng ảo **cũ nhất** còn giữ được.
    fn first_kept(&self) -> usize {
        self.total.saturating_sub(SCROLLBACK_LINES)
    }

    /// Dòng ảo của hàng **đầu** màn hình (`total - ROWS`, 0 khi màn hình chưa đầy).
    fn top(&self) -> usize {
        self.total.saturating_sub(ROWS)
    }

    /// Hàng màn hình của con trỏ.
    fn cursor_row(&self) -> usize {
        self.total.saturating_sub(1).saturating_sub(self.top())
    }

    /// `true` ⇔ con trỏ đang ở trong vùng vẽ (luôn đúng sau `new`, giữ để `render`/`ink` cùng
    /// **một** điều kiện).
    const fn cursor_visible(&self) -> bool {
        true
    }

    /// Mở dòng mới (dùng chung cho `\n` và tự xuống dòng khi hết cột).
    fn advance_line(&mut self) {
        let old_row = self.cursor_row();
        let before = self.top();
        self.total = self.total.saturating_add(1);
        let index = self.index_of(self.total - 1);
        self.lines[index] = [0u8; LINE_BYTES];
        self.lens[index] = 0;
        if self.top() > before {
            self.stats.scrolls += 1;
            // Cửa sổ màn hình dịch xuống: **mọi** hàng hiện khác vị trí cũ.
            self.dirty = [true; ROWS];
        } else {
            // Con trỏ rời hàng cũ (khối cũ phải xoá) và đứng ở hàng mới.
            self.mark_row(old_row);
            self.mark_cursor_row();
        }
    }

    /// Đánh dấu một hàng màn hình đã thay đổi (`KT-829`).
    fn mark_row(&mut self, row: usize) {
        if row < ROWS {
            self.dirty[row] = true;
        }
    }

    /// Đánh dấu hàng con trỏ (ô chứa khối con trỏ đổi nội dung/vị trí).
    fn mark_cursor_row(&mut self) {
        let row = self.cursor_row();
        self.mark_row(row);
    }

    /// Ghi một ký tự ASCII in được ở vị trí con trỏ, rồi tiến (tự xuống dòng khi hết cột).
    fn put_printable(&mut self, byte: u8) {
        self.mark_cursor_row();
        let index = self.index_of(self.total - 1);
        if self.col < LINE_BYTES {
            self.lines[index][self.col] = byte;
            if self.col + 1 > self.lens[index] as usize {
                self.lens[index] = (self.col + 1) as u8;
            }
        }
        self.stats.chars += 1;
        self.col += 1;
        if self.col >= LINE_BYTES {
            self.stats.wraps += 1;
            self.advance_line();
            self.col = 0;
        }
    }

    /// `\x08`: xoá ô vừa lùi tới (cùng ngữ nghĩa `\b \b` của shell), giữ đuôi dòng đúng.
    fn erase_cell(&mut self) {
        self.mark_cursor_row();
        let index = self.index_of(self.total - 1);
        let len = self.lens[index] as usize;
        if self.col < len {
            self.lines[index][self.col] = b' ';
            if self.col + 1 == len {
                self.lens[index] = self.col as u8;
            }
        }
    }
}

/// Số pixel bật của glyph `byte` từ hàng `from_row` trở xuống (`from_row = 0` ⇒ cả glyph).
fn glyph_ink(byte: u8, from_row: usize) -> usize {
    let bits = glyph8x16(byte);
    bits.iter()
        .skip(from_row)
        .map(|row| usize::from(row.count_ones() as u8))
        .sum()
}
