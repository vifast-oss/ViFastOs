// SPDX-License-Identifier: MIT OR Apache-2.0
// **KT-740** (M1, G2) — `vifast-termsrv`: lõi dịch vụ terminal theo `spec/protocols/term.vidl`.
// **0 `unsafe`** khoá bằng máy: mọi `unsafe` thêm vào (kể cả trong macro) là lỗi biên dịch.
#![forbid(unsafe_code)]
#![cfg_attr(not(test), no_std)]
//! `vifast-termsrv` — **lõi terminal** `put`/`get` của `spec/protocols/term.vidl` (`KT-740` M1)
//! + `resize`/`get_size` **append-only** (`KT-841b`, `DM-04`, `D2-379`).
//!
//! # Vì sao có crate này
//!
//! `term.vidl` là hợp đồng **typed** của `termsrv` thay cho đường debug `DebugPutStr` + ring UART
//! (mốc TUI, `D2-262`). Spec có **4 method**: `put` (client → console, `returns unit`), `get`
//! (client ← input, `returns u32 = status | (value << 8)`), `resize` (đổi kích thước logic,
//! `returns u32 = status` trần: 0 OK, biên sai ⇒ `InvalidArgument` 5) và `get_size` (0 tham số,
//! `returns u64 = status | cols << 8 | rows << 24`, mặc định `80×24`). **Authority duy nhất của
//! `(cols, rows)` là crate này**; gateway/UI chỉ gửi action rồi phản chiếu.
//!
//! Crate **không** sửa tay `lib/vifast-idl/src/generated_term.rs` (sinh bởi `./bin/vifast-idl gen`).
//!
//! Crate là **lõi thuần host-test** (`no_std`, 0 cấp phát động, 0 `unsafe`):
//!
//! ```text
//! client (ViShell/ViTerm) ── put(len, cap text) ──►  TermSrv.output (Ring<OUTPUT_BYTES>)
//!                                                     │ drain_output()
//!                                                     ▼  UART / màn hình / console (tầng ngoài)
//! driver (inputsrv/UART)  ── push_input(bytes) ──►  TermSrv.input  (Ring<INPUT_BYTES>)
//!                                                     │ get(len, cap text)  ──► client
//!                                                     ▼
//! ```
//!
//! # Mô hình hai chiều (quyết định thiết kế — ghi rõ)
//!
//! `term.vidl` định nghĩa **hai hướng độc lập**, không phải một vòng echo:
//!
//! | Method | Hướng | Hàng đợi trong [`TermSrv`] | Ai đẩy / ai hút |
//! |---|---|---|---|
//! | `put` | client → termsrv (output/console) | `Ring` `output`, [`OUTPUT_BYTES`] byte | client `put`; tầng ngoài hút bằng [`TermSrv::drain_output`] |
//! | `get` | termsrv → client (input bàn phím) | `Ring` `input`, [`INPUT_BYTES`] byte | driver đẩy bằng [`TermSrv::push_input`]; client `get` |
//!
//! * `put` **không** echo vào `input` và `get` **không** đọc `output` — echo/KLISO là việc của
//!   terminal/shell phía trên (`term.vidl` không có method echo).
//! * Bộ đệm là **vòng tĩnh** (không `alloc`, `size_of::<TermSrv>()` cố định): `put` tràn ⇒ nhận
//!   đúng chỗ còn trống, phần dư **đếm** [`TermSrv::output_dropped`]; `push_input` tràn ⇒ đếm
//!   [`TermSrv::input_dropped`]. Không panic, không ghi đè dữ liệu cũ. Đây là "nuốt lỗi + ghi
//!   evidence" của `put` mà `term.vidl` mô tả (lỗi ghi terminal không được treo chương trình gọi).
//!
//! # Chính sách lỗi (fail-closed, đã chốt)
//!
//! | Đầu vào | Kết quả |
//! |---|---|
//! | `len == 0` (cả `put` và `get`) | **lỗi**: `put` ⇒ [`TermError::InvalidArgument`]; `get` ⇒ reply `ERR \| (5 << 8)` — **không** phải END (END chỉ dành cho `len > 0` mà hàng đợi rỗng) |
//! | `len > len(buffer)` hoặc thiếu cap buffer | `put` ⇒ [`TermError::InvalidArgument`]; `get` ⇒ reply `ERR \| (5 << 8)`; **không** tiêu thụ input, không ghi output |
//! | label lạ / bit reply lẫn trong request / `length` (arity) sai / MR0 > `u32::MAX` | [`TermError::BadRequest`] (`vifast_idl::term::decode` từ chối) |
//! | `put`/`get` hợp lệ, buffer vừa `len` | `put` ⇒ [`Reply::Put`] (`unit`); `get` rỗng ⇒ [`Reply::Get`] với `status=1` (END); có byte ⇒ `status=0 \| (n << 8)` |
//! | `put` hợp lệ nhưng output đầy | vẫn [`Reply::Put`]; phần dư đếm `output_dropped` |
//!
//! Mã lỗi không bịa số: [`ABI_INVALID_ARGUMENT`] = 5 được test host đối chiếu
//! `vifast_abi::ERRORS` (sinh từ `spec/abi.toml [error]`); `status` `0/1/2` đúng bảng KT-77c mà
//! `term.vidl` dẫn. Mọi request bị từ chối đều tăng [`TermSrv::errors`].
//!
//! # Cách nối vào cổng IPC (việc của Lead — **không** nằm trong crate này)
//!
//! Vòng `Recv`/`Reply` của ảnh (chưa có ở nhánh M1; **không** sửa `bin/`):
//!
//! 1. Từ `MessageInfo` nhận được: `label = (info & LABEL_MASK) as u32`,
//!    `length = ((info >> 28) & 0x7F) as u8` (`spec/abi.toml [message_info]`);
//! 2. Cap `text` của request (nếu có) là vùng buffer đã map từ receive window ⇒
//!    `Some(&mut buf[..])`, không có cap ⇒ `None`;
//! 3. Gọi [`TermSrv::handle`]`(label, length, &mr, cap)`:
//!    * `Ok(reply)` ⇒ `let (info, mr) = reply.encode();` rồi `Reply(info, mr)`;
//!    * `Err(error)` ⇒ `error.name()`/`error.abi_code()` là evidence để ghi log; `put` không có
//!      trường lỗi trên dây (`returns unit`) nên server tự ghi, còn `get` đã trả `ERR` ngay trong
//!      `Reply` (client đọc được);
//! 4. Đổi qua lại: [`TermSrv::push_input`] gọi từ nguồn input (UART/`inputsrv`), còn
//!    [`TermSrv::drain_output`] gọi sau mỗi `put` để đẩy byte ra console/UART.
//!
//! # Kiểm chứng
//!
//! `cargo test --manifest-path user/Cargo.toml -p vifast-termsrv` (host, `tests/term_v0.rs`) và
//! `cargo clippy --manifest-path user/Cargo.toml -p vifast-termsrv -- -D warnings`.

use vifast_idl::term;

/// Sức chứa **input queue** (byte chờ `get` đọc) — hàng đợi vòng tĩnh, không cấp phát.
pub const INPUT_BYTES: usize = 256;

/// Sức chứa **output ring** (byte `put` đã ghi, chờ tầng ngoài hút) — hàng đợi vòng tĩnh.
pub const OUTPUT_BYTES: usize = 1024;

/// `status` của `term.get`: thành công, `value` = số byte đã ghi vào `text`.
pub const STATUS_OK: u32 = 0;

/// `status` của `term.get`: END — chưa có byte nào (không chặn, không lỗi).
pub const STATUS_END: u32 = 1;

/// `status` của `term.get`: ERR — **byte 1** mang mã lỗi ABI (`[error]` của `spec/abi.toml`).
pub const STATUS_ERR: u32 = 2;

/// Mã lỗi ABI `InvalidArgument` (5) — `spec/abi.toml [error]`; test đối chiếu `vifast_abi::ERRORS`.
pub const ABI_INVALID_ARGUMENT: u8 = 5;

/// Kích thước logic mặc định (`[TK]`, `KT-841b`): `80×24`.
pub const DEFAULT_COLS: u32 = 80;
/// Kích thước logic mặc định (`[TK]`, `KT-841b`): `80×24`.
pub const DEFAULT_ROWS: u32 = 24;
/// Trần cột của `term.resize` (`[TK]`, `KT-841b`): **256**.
pub const MAX_TERM_COLS: u32 = 256;
/// Trần hàng của `term.resize` (`[TK]`, `KT-841b`): **128**.
pub const MAX_TERM_ROWS: u32 = 128;

/// `true` ⇔ `(cols, rows)` trong biên `[TK]` (`1..=256 × 1..=128`) — dùng chung với gateway
/// guest (`DesktopBackend` kiểm trước khi xếp yêu cầu) để authority `termsrv` là một nguồn.
pub const fn valid_size(cols: u32, rows: u32) -> bool {
    cols >= 1 && cols <= MAX_TERM_COLS && rows >= 1 && rows <= MAX_TERM_ROWS
}

/// Đóng gói `get_size` (`KT-841b`): `status` (bits 0..7) `| cols << 8` (bits 8..23)
/// `| rows << 24` (bits 24..39); bits 40..63 = 0. `status = 0` (OK) cho kích thước hợp lệ.
pub const fn size_word(cols: u32, rows: u32) -> u64 {
    ((cols as u64 & 0xFFFF) << 8) | ((rows as u64 & 0xFFFF) << 24)
}

/// `status` (byte 0) của một word `get_size`.
pub const fn size_status(word: u64) -> u32 {
    (word & 0xFF) as u32
}

/// `cols` (16 bit, bits 8..23) của một word `get_size`.
pub const fn size_cols(word: u64) -> u32 {
    ((word >> 8) & 0xFFFF) as u32
}

/// `rows` (16 bit, bits 24..39) của một word `get_size`.
pub const fn size_rows(word: u64) -> u32 {
    ((word >> 24) & 0xFFFF) as u32
}

/// Mặt nạ `status` (byte 0) và độ rộng `value` (24 bit) — đúng `term.vidl`.
const STATUS_MASK: u32 = 0xFF;
const VALUE_MASK: u32 = 0x00FF_FFFF;

/// Status word của `get` khi đã ghi `bytes` byte: `OK | (n << 8)` (`value` 24 bit).
pub const fn status_ok(bytes: usize) -> u32 {
    STATUS_OK | (((bytes as u32) & VALUE_MASK) << 8)
}

/// Status word của `get` khi chưa có byte nào.
pub const fn status_end() -> u32 {
    STATUS_END
}

/// Status word của `get` khi lỗi: `2 | (mã ABI << 8)` (byte 1 = mã lỗi ABI).
pub const fn status_err(abi_code: u8) -> u32 {
    STATUS_ERR | ((abi_code as u32) << 8)
}

/// `status` (byte 0) của một status word `get`.
pub const fn status_of(word: u32) -> u32 {
    word & STATUS_MASK
}

/// `value` (24 bit) của một status word `get` — số byte đã ghi, hoặc mã lỗi ABI khi `ERR`.
pub const fn value_of(word: u32) -> u32 {
    (word >> 8) & VALUE_MASK
}

/// Lỗi **có tên** của một request `term.vidl` (không phải panic, không phải `Ok` giả).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TermError {
    /// Label lạ, bit reply lẫn trong request, `length` (arity) sai, hoặc tham số tràn `u32` —
    /// `vifast_idl::term::decode` từ chối.
    BadRequest,
    /// `len == 0`, `len > len(buffer)`, hoặc thiếu cap buffer (`put` trả `Err` này; `get` trả
    /// `ERR | (5 << 8)` trong status word vì `get` có trường lỗi trên dây).
    InvalidArgument,
}

impl TermError {
    /// Tên lỗi để ghi evidence (`# term: err=InvalidArgument`).
    pub const fn name(self) -> &'static str {
        match self {
            TermError::BadRequest => "BadRequest",
            TermError::InvalidArgument => "InvalidArgument",
        }
    }

    /// Mã lỗi ABI tương ứng — cả hai ánh xạ `InvalidArgument` (5) (cùng quy ước decode hỏng của
    /// `fssrv`/`namesrv`: tham số dây sai ⇒ `InvalidArgument`).
    pub const fn abi_code(self) -> u8 {
        match self {
            TermError::BadRequest | TermError::InvalidArgument => ABI_INVALID_ARGUMENT,
        }
    }
}

/// Reply đã encode của `term.vidl` — đổi sang `(MessageInfo, MR0..MR3)` bằng [`Reply::encode`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reply {
    /// Reply của `put` (`returns unit`): `vifast_idl::term::encode_put_reply()`.
    Put,
    /// Reply của `get` (`returns u32`): `status | (value << 8)` — `encode_get_reply(value)`.
    Get(u32),
    /// Reply của `resize` (`returns u32`) — **status trần** (`0` OK, `5` InvalidArgument).
    Resize(u32),
    /// Reply của `get_size` (`returns u64`) — `status | cols << 8 | rows << 24`.
    GetSize(u64),
}

impl Reply {
    /// `(MessageInfo, MR0..MR3)` sẵn sàng gửi qua `Reply` — một nguồn với stub sinh từ IDL.
    pub fn encode(self) -> (u64, [u64; 4]) {
        match self {
            Reply::Put => term::encode_put_reply(),
            Reply::Get(value) => term::encode_get_reply(value),
            Reply::Resize(value) => term::encode_resize_reply(value),
            Reply::GetSize(value) => term::encode_get_size_reply(value),
        }
    }
}

/// Hàng đợi vòng tĩnh `N` byte, không cấp phát: tràn ⇒ **đếm** `dropped`, không ghi đè.
#[derive(Clone)]
struct Ring<const N: usize> {
    buf: [u8; N],
    head: usize,
    len: usize,
    dropped: u32,
}

impl<const N: usize> Ring<N> {
    const fn new() -> Self {
        Self {
            buf: [0; N],
            head: 0,
            len: 0,
            dropped: 0,
        }
    }

    const fn len(&self) -> usize {
        self.len
    }

    const fn is_empty(&self) -> bool {
        self.len == 0
    }

    const fn dropped(&self) -> u32 {
        self.dropped
    }

    /// Vị trí ghi kế tiếp (chỉ gọi khi `len < N` nên `head + len < 2N`).
    fn tail(&self) -> usize {
        let tail = self.head + self.len;
        if tail >= N {
            tail - N
        } else {
            tail
        }
    }

    /// Đẩy `bytes`; trả số byte **thực sự** nhận (phần dư tăng `dropped`).
    fn push(&mut self, bytes: &[u8]) -> usize {
        let mut accepted = 0usize;
        for &byte in bytes {
            if self.len == N {
                self.dropped = self.dropped.saturating_add(1);
                continue;
            }
            let tail = self.tail();
            self.buf[tail] = byte;
            self.len += 1;
            accepted += 1;
        }
        accepted
    }

    /// Lấy tối đa `max` byte (và không quá `out.len()`) vào `out`; trả số byte đã lấy.
    fn pop_into(&mut self, out: &mut [u8], max: usize) -> usize {
        let count = self.len.min(max).min(out.len());
        let mut index = 0usize;
        while index < count {
            out[index] = self.buf[self.head];
            self.head += 1;
            if self.head == N {
                self.head = 0;
            }
            index += 1;
        }
        self.len -= count;
        count
    }
}

/// Dịch vụ terminal: hai hàng đợi vòng tĩnh + bộ đếm evidence (không cấp phát, không `unsafe`).
///
/// Xem mô hình hai chiều ở [đầu crate](self).
#[derive(Clone)]
pub struct TermSrv {
    input: Ring<INPUT_BYTES>,
    output: Ring<OUTPUT_BYTES>,
    errors: u32,
    /// **`KT-841b`** (`DM-04`) — kích thước logic hiện tại; authority duy nhất của `(cols, rows)`.
    cols: u32,
    rows: u32,
}

impl Default for TermSrv {
    fn default() -> Self {
        Self::new()
    }
}

impl TermSrv {
    /// Dịch vụ rỗng (input/output rỗng, mọi bộ đếm 0).
    pub const fn new() -> Self {
        Self {
            input: Ring::new(),
            output: Ring::new(),
            errors: 0,
            cols: DEFAULT_COLS,
            rows: DEFAULT_ROWS,
        }
    }

    /// Số byte đang chờ `get` đọc.
    pub const fn input_len(&self) -> usize {
        self.input.len()
    }

    /// Số byte `put` đã ghi còn trong output ring (chờ tầng ngoài hút).
    pub const fn output_len(&self) -> usize {
        self.output.len()
    }

    /// Tổng số byte `put`/`push_input` bị **rơi** vì hàng đợi đầy (evidence, không im lặng).
    pub const fn output_dropped(&self) -> u32 {
        self.output.dropped()
    }

    /// Số byte input bị rơi vì input queue đầy (chưa `get`).
    pub const fn input_dropped(&self) -> u32 {
        self.input.dropped()
    }

    /// Số request bị từ chối có tên (`BadRequest`/`InvalidArgument` — kể cả `ERR` của `get`).
    pub const fn errors(&self) -> u32 {
        self.errors
    }

    /// Số cột logic hiện tại (`KT-841b`; authority `termsrv`).
    pub const fn cols(&self) -> u32 {
        self.cols
    }

    /// Số hàng logic hiện tại (`KT-841b`; authority `termsrv`).
    pub const fn rows(&self) -> u32 {
        self.rows
    }

    /// **`KT-841b`** — `resize` mức lõi: đổi `(cols, rows)` nếu trong biên `[TK]`; trả **status
    /// trần** (`0` OK; biên sai ⇒ [`ABI_INVALID_ARGUMENT`] = 5). Biên sai **không đổi state**,
    /// tăng [`TermSrv::errors`]. Không cấp phát, không đụng hai hàng đợi.
    pub fn resize(&mut self, cols: u32, rows: u32) -> u32 {
        if !valid_size(cols, rows) {
            self.errors = self.errors.saturating_add(1);
            return u32::from(ABI_INVALID_ARGUMENT);
        }
        self.cols = cols;
        self.rows = rows;
        STATUS_OK
    }

    /// **`KT-841b`** — `get_size` mức lõi: word đóng gói
    /// `status | cols << 8 | rows << 24` (mặc định `80×24`, `status = 0`).
    pub const fn get_size(&self) -> u64 {
        size_word(self.cols, self.rows)
    }

    /// Nguồn input (UART/`inputsrv`) đẩy byte vào hàng chờ `get`; trả số byte **thực sự** nhận.
    ///
    /// Tràn ([`INPUT_BYTES`]) ⇒ phần dư tăng [`TermSrv::input_dropped`], không panic, không ghi đè.
    pub fn push_input(&mut self, bytes: &[u8]) -> usize {
        self.input.push(bytes)
    }

    /// Ghi `bytes` ra output ring (đường `put` mức lõi); trả số byte **thực sự** nhận.
    ///
    /// Tràn ([`OUTPUT_BYTES`]) ⇒ phần dư tăng [`TermSrv::output_dropped`], không panic, không ghi
    /// đè byte cũ.
    pub fn put(&mut self, bytes: &[u8]) -> usize {
        self.output.push(bytes)
    }

    /// Hút tối đa `out.len()` byte output đã `put` ra khỏi ring (tầng ngoài ghi UART/màn hình);
    /// trả số byte đã hút.
    pub fn drain_output(&mut self, out: &mut [u8]) -> usize {
        self.output.pop_into(out, out.len())
    }

    /// `get` mức lõi: lấy tối đa `max` byte input vào `out`; trả **status word** của `term.vidl`
    /// (`END` khi rỗng; `OK | (n << 8)` khi có byte; `ERR | (5 << 8)` nếu `max == 0` hoặc
    /// `max > out.len()` — fail-closed, không tiêu thụ input).
    pub fn get(&mut self, max: usize, out: &mut [u8]) -> u32 {
        if max == 0 || max > out.len() {
            self.errors = self.errors.saturating_add(1);
            return status_err(ABI_INVALID_ARGUMENT);
        }
        if self.input.is_empty() {
            return status_end();
        }
        let count = self.input.pop_into(out, max);
        status_ok(count)
    }

    /// Phục vụ **một** request `term.vidl` qua stub sinh tự động: decode → thực thi `put`/`get`
    /// → encode reply.
    ///
    /// * `label`/`length`/`mr` — nguyên văn từ `Recv`/`NBRecv` (`length` = arity, chính xác);
    /// * `buf` — vùng cap `text` đã map (`None` khi request không mang cap). `handle` không tự
    ///   cấp buffer: cap thiếu ⇒ [`TermError::InvalidArgument`] (`put`) hoặc `ERR | 5` (`get`).
    ///
    /// Lỗi: decode hỏng ⇒ [`TermError::BadRequest`]; `put` sai `len`/thiếu buffer ⇒
    /// [`TermError::InvalidArgument`]; `get` sai `len`/thiếu buffer ⇒ `Ok(Reply::Get(ERR|5))`
    /// (client đọc được qua status word) — mọi trường hợp đều tăng [`TermSrv::errors`].
    pub fn handle(
        &mut self,
        label: u32,
        length: u8,
        mr: &[u64; 4],
        buf: Option<&mut [u8]>,
    ) -> Result<Reply, TermError> {
        let request = match term::decode(label, length, mr) {
            Some(request) => request,
            None => {
                self.errors = self.errors.saturating_add(1);
                return Err(TermError::BadRequest);
            }
        };
        match request {
            term::Request::Put { len } => {
                let buffer = match checked_buffer(buf, len) {
                    Some(buffer) => buffer,
                    None => {
                        self.errors = self.errors.saturating_add(1);
                        return Err(TermError::InvalidArgument);
                    }
                };
                self.put(buffer);
                Ok(Reply::Put)
            }
            term::Request::Get { len } => {
                let buffer = match checked_buffer(buf, len) {
                    Some(buffer) => buffer,
                    None => {
                        self.errors = self.errors.saturating_add(1);
                        return Ok(Reply::Get(status_err(ABI_INVALID_ARGUMENT)));
                    }
                };
                let max = buffer.len();
                Ok(Reply::Get(self.get(max, buffer)))
            }
            term::Request::Resize { cols, rows } => {
                // Không mang cap: bỏ qua `buf` (không ghi/không tiêu thụ); authority là lõi.
                Ok(Reply::Resize(self.resize(cols, rows)))
            }
            term::Request::GetSize => Ok(Reply::GetSize(self.get_size())),
        }
    }
}

/// Buffer cap `text` đã kiểm: `len` phải trong `1..=buf.len()`; `None` nếu vi phạm/thiếu cap.
fn checked_buffer(buf: Option<&mut [u8]>, len: u32) -> Option<&mut [u8]> {
    let len = usize::try_from(len).ok()?;
    if len == 0 {
        return None;
    }
    let buffer = buf?;
    if len > buffer.len() {
        return None;
    }
    Some(&mut buffer[..len])
}
