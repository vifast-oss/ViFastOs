// SPDX-License-Identifier: MIT OR Apache-2.0
//! Lỗi của driver PCI U-mode — **đúng** các mã ABI mà tầng trên cần, lấy **số** từ
//! [`vifast_abi::ERRORS`] (sinh từ `spec/abi.toml`; `D2-11`: không chép tay số lỗi).
//!
//! Không có biến thể "đoán": mọi đường hỏng đều có tên (fail-closed — `D2-53` Q11).

use vifast_abi::ERRORS;

/// Lỗi của [`crate`]. Mỗi biến thể ánh xạ **một** mã ABI của `spec/abi.toml [error]`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DriverError {
    /// `InvalidCapability` (1) — ô cap rỗng/cap đã chết.
    InvalidCapability,
    /// `WrongObjectType` (2) — cap không phải loại cần gọi.
    WrongObjectType,
    /// `InsufficientRights` (3) — thiếu `RIGHT_READ`/`RIGHT_WRITE`.
    InsufficientRights,
    /// `InvalidArgument` (5) — tham số vô nghĩa (BAR ngoài dải, slot 0, …).
    InvalidArgument,
    /// `Alignment` (6) — `va`/`iova`/PA không căn cỡ Frame.
    Alignment,
    /// `NotEnoughMemory` (9) — Untyped hết byte/không còn khe.
    NotEnoughMemory,
    /// `AlreadyMapped` (10) — `va`/`iova` đã có mapping.
    AlreadyMapped,
    /// `NotSupported` (18) — nền tảng/cap **không** có (fail-closed, không `Ok` giả).
    NotSupported,
}

/// Số hiệu ABI **sinh từ spec** (`spec/abi.toml [error]`, `D2-11`) — một nguồn cho cả kernel lẫn
/// driver; lệch số là lỗi của *spec*, không phải của driver.
const fn abi(name: &str) -> u64 {
    let mut i = 0;
    while i < ERRORS.len() {
        if str_eq(ERRORS[i].0, name) {
            return ERRORS[i].1 as u64;
        }
        i += 1;
    }
    // Không có tên ⇒ spec đã đổi tên mã mà driver chưa cập nhật. Trả `u64::MAX` (không phải một
    // mã ABI hợp lệ) để lỗi lộ ra ngay thay vì im lặng nhận một mã sai; ca test
    // `err_not_supported_la_18` chốt `NotSupported = 18`.
    u64::MAX
}

/// So **hai `&str` trong `const fn`** (không có `==` cho `str` ở const context) — so từng byte,
/// cùng độ dài trước.
const fn str_eq(a: &str, b: &str) -> bool {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    if a.len() != b.len() {
        return false;
    }
    let mut i = 0;
    while i < a.len() {
        if a[i] != b[i] {
            return false;
        }
        i += 1;
    }
    true
}

impl DriverError {
    /// Mã ABI (`u64`) của lỗi — dùng cho log/`Exit(code)` của chương trình U-mode.
    pub const fn code(self) -> u64 {
        match self {
            DriverError::InvalidCapability => abi("InvalidCapability"),
            DriverError::WrongObjectType => abi("WrongObjectType"),
            DriverError::InsufficientRights => abi("InsufficientRights"),
            DriverError::InvalidArgument => abi("InvalidArgument"),
            DriverError::Alignment => abi("Alignment"),
            DriverError::NotEnoughMemory => abi("NotEnoughMemory"),
            DriverError::AlreadyMapped => abi("AlreadyMapped"),
            DriverError::NotSupported => abi("NotSupported"),
        }
    }

    /// Tên để in evidence (D2-102: in **tên**, không in số trần).
    pub const fn name(self) -> &'static str {
        match self {
            DriverError::InvalidCapability => "InvalidCapability",
            DriverError::WrongObjectType => "WrongObjectType",
            DriverError::InsufficientRights => "InsufficientRights",
            DriverError::InvalidArgument => "InvalidArgument",
            DriverError::Alignment => "Alignment",
            DriverError::NotEnoughMemory => "NotEnoughMemory",
            DriverError::AlreadyMapped => "AlreadyMapped",
            DriverError::NotSupported => "NotSupported",
        }
    }

    /// Chiếu **mã ABI** mà kernel trả (qua [`crate::Invoke`]) về biến thể gần nhất.
    ///
    /// Mã lạ **không** bị đoán: trả [`DriverError::NotSupported`] (fail-closed) — driver dừng
    /// đường đó thay vì coi như thành công.
    pub fn from_abi(code: u64) -> Self {
        if code == Self::InvalidCapability.code() {
            Self::InvalidCapability
        } else if code == Self::WrongObjectType.code() {
            Self::WrongObjectType
        } else if code == Self::InsufficientRights.code() {
            Self::InsufficientRights
        } else if code == Self::InvalidArgument.code() {
            Self::InvalidArgument
        } else if code == Self::Alignment.code() {
            Self::Alignment
        } else if code == Self::NotEnoughMemory.code() {
            Self::NotEnoughMemory
        } else if code == Self::AlreadyMapped.code() {
            Self::AlreadyMapped
        } else {
            Self::NotSupported
        }
    }
}
