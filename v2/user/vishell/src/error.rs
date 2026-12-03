// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-424b`** — lỗi của ViScript gọn: **mỗi lỗi có tên** ([`VsError::name`]) + **mã thoát**
//! ([`VsError::code`]), để ELF probe in một dòng kiểm được và thoát khác 0 (fail-closed).
//!
//! # Bảng mã thoát (ổn định, dùng trong `scripts/qemu-vishell.sh`)
//!
//! | Nhóm | Mã | Nghĩa |
//! |---|---:|---|
//! | Cú pháp (parse) | `64` | script sai ngữ pháp / tên lệnh lạ / trần cấu trúc |
//! | Dữ liệu (runtime) | `65` | biến chưa đặt, giá trị không phải số, giá trị quá dài |
//! | Không có đầu vào | `66` | `run` mất tệp / thư mục chưa có (`NotFound`) |
//! | Dịch vụ | `69` | FS server chưa sẵn sàng (`FsUnavailable`) |
//! | Phần mềm | `70` | vòng lặp vượt [`crate::MAX_STEPS`] hoặc `exec` hỏng |
//! | I/O | `74` | lỗi thiết bị/FS khác |
//!
//! `exit N` của kịch bản **không** đổi bảng này: đó là mã người viết chọn (0..=255), in thành
//! `# vishell: exit code=N`.

use core::fmt;

/// Lỗi của lexer/parser/interpreter. Mọi biến thể mang **số dòng 1-based** để in được vị trí.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum VsError {
    // ---------------------------------------------------------------- cú pháp (mã 64)
    /// Lệnh không thuộc tập con ViScript gọn (hoặc tên lệnh bị quote).
    UnknownCommand { line: u16 },
    /// Lệnh thiếu tham số bắt buộc.
    MissingArgument { line: u16 },
    /// Lệnh thừa tham số.
    ExtraArgument { line: u16 },
    /// Tên biến không hợp lệ (`[A-Za-z_][A-Za-z0-9_]*`, ≤ [`crate::MAX_VAR_NAME`]).
    BadVariableName { line: u16 },
    /// Chuỗi `"..."` không có dấu đóng.
    UnterminatedQuote { line: u16 },
    /// Sau dấu `"` đóng còn ký tự dính liền (vd `"a"b`) — không hỗ trợ nối chuỗi.
    BadQuote { line: u16 },
    /// Dòng có quá [`crate::MAX_WORDS`] word.
    TooManyWords { line: u16 },
    /// Điều kiện `if`/`while` sai dạng (không đúng 3 word, trái không phải `$NAME`, op lạ).
    BadCondition { line: u16 },
    /// Toán tử của `set NAME a <op> b` không phải `+`/`-`.
    BadOperator { line: u16 },
    /// Đường dẫn sai: rỗng, không bắt đầu bằng `/`, quá dài (`run` ≤ 16 B theo ABI kernel).
    BadPath { line: u16 },
    /// `fi` không khớp `if`/`while` đang mở (hoặc không có khối nào).
    UnmatchedFi { line: u16 },
    /// `done` không khớp `while` đang mở (hoặc không có khối nào).
    UnmatchedDone { line: u16 },
    /// Hết tệp mà còn `if` chưa đóng — dòng là dòng mở khối.
    MissingFi { line: u16 },
    /// Hết tệp mà còn `while` chưa đóng — dòng là dòng mở khối.
    MissingDone { line: u16 },
    /// Khối lồng quá [`crate::parser::MAX_DEPTH`].
    NestingTooDeep { line: u16 },
    /// Script có quá [`crate::MAX_ITEMS`] mục.
    TooManyItems { line: u16 },
    /// Script dài quá [`crate::MAX_SCRIPT_BYTES`].
    ScriptTooLarge,
    /// `exit N` với `N` ngoài `0..=255`.
    ExitOutOfRange { line: u16 },

    // ---------------------------------------------------------------- runtime (65/66/69/70/74)
    /// Dùng `$NAME` khi biến chưa được `set`.
    UnsetVariable { line: u16 },
    /// `set` vượt [`crate::MAX_VARS`] biến.
    TooManyVariables { line: u16 },
    /// Giá trị sau thay biến dài quá đệm của interpreter.
    ValueTooLong { line: u16 },
    /// Word phải là số nguyên nhưng không parse được (hoặc tràn `i64`).
    BadNumber { line: u16 },
    /// Thân `set` cộng/trừ bị tràn `i64`.
    ArithmeticOverflow { line: u16 },
    /// Vòng lặp/mục vượt [`crate::MAX_STEPS`] — fail-closed, không treo ảnh.
    TooManySteps { line: u16 },
    /// Tệp/thư mục không có (`run` mất tệp ⇒ đúng biến thể này).
    NotFound { line: u16 },
    /// FS server chưa sẵn sàng (ảnh không có `product-fs` hoặc chưa mount).
    FsUnavailable { line: u16 },
    /// Lỗi FS khác (quyền/đầy đĩa/hỏng dữ liệu…).
    FsError { line: u16 },
    /// `run` thất bại: ảnh không phải ELF hợp lệ hoặc kernel từ chối.
    ExecFailed { line: u16 },
}

impl VsError {
    /// Tên **ổn định** của lỗi — dùng trong log/evidence (`# vishell: loi <tên> line=N`).
    pub const fn name(&self) -> &'static str {
        match self {
            Self::UnknownCommand { .. } => "UnknownCommand",
            Self::MissingArgument { .. } => "MissingArgument",
            Self::ExtraArgument { .. } => "ExtraArgument",
            Self::BadVariableName { .. } => "BadVariableName",
            Self::UnterminatedQuote { .. } => "UnterminatedQuote",
            Self::BadQuote { .. } => "BadQuote",
            Self::TooManyWords { .. } => "TooManyWords",
            Self::BadCondition { .. } => "BadCondition",
            Self::BadOperator { .. } => "BadOperator",
            Self::BadPath { .. } => "BadPath",
            Self::UnmatchedFi { .. } => "UnmatchedFi",
            Self::UnmatchedDone { .. } => "UnmatchedDone",
            Self::MissingFi { .. } => "MissingFi",
            Self::MissingDone { .. } => "MissingDone",
            Self::NestingTooDeep { .. } => "NestingTooDeep",
            Self::TooManyItems { .. } => "TooManyItems",
            Self::ScriptTooLarge => "ScriptTooLarge",
            Self::ExitOutOfRange { .. } => "ExitOutOfRange",
            Self::UnsetVariable { .. } => "UnsetVariable",
            Self::TooManyVariables { .. } => "TooManyVariables",
            Self::ValueTooLong { .. } => "ValueTooLong",
            Self::BadNumber { .. } => "BadNumber",
            Self::ArithmeticOverflow { .. } => "ArithmeticOverflow",
            Self::TooManySteps { .. } => "TooManySteps",
            Self::NotFound { .. } => "NotFound",
            Self::FsUnavailable { .. } => "FsUnavailable",
            Self::FsError { .. } => "FsError",
            Self::ExecFailed { .. } => "ExecFailed",
        }
    }

    /// Số dòng 1-based của lỗi (`None` cho [`Self::ScriptTooLarge`]).
    pub const fn line(&self) -> Option<u16> {
        match *self {
            Self::UnknownCommand { line }
            | Self::MissingArgument { line }
            | Self::ExtraArgument { line }
            | Self::BadVariableName { line }
            | Self::UnterminatedQuote { line }
            | Self::BadQuote { line }
            | Self::TooManyWords { line }
            | Self::BadCondition { line }
            | Self::BadOperator { line }
            | Self::BadPath { line }
            | Self::UnmatchedFi { line }
            | Self::UnmatchedDone { line }
            | Self::MissingFi { line }
            | Self::MissingDone { line }
            | Self::NestingTooDeep { line }
            | Self::TooManyItems { line }
            | Self::ExitOutOfRange { line }
            | Self::UnsetVariable { line }
            | Self::TooManyVariables { line }
            | Self::ValueTooLong { line }
            | Self::BadNumber { line }
            | Self::ArithmeticOverflow { line }
            | Self::TooManySteps { line }
            | Self::NotFound { line }
            | Self::FsUnavailable { line }
            | Self::FsError { line }
            | Self::ExecFailed { line } => Some(line),
            Self::ScriptTooLarge => None,
        }
    }

    /// Mã thoát của probe khi kịch bản dừng vì lỗi này (bảng ở doc module).
    pub const fn code(&self) -> u8 {
        match self {
            Self::UnknownCommand { .. }
            | Self::MissingArgument { .. }
            | Self::ExtraArgument { .. }
            | Self::BadVariableName { .. }
            | Self::UnterminatedQuote { .. }
            | Self::BadQuote { .. }
            | Self::TooManyWords { .. }
            | Self::BadCondition { .. }
            | Self::BadOperator { .. }
            | Self::BadPath { .. }
            | Self::UnmatchedFi { .. }
            | Self::UnmatchedDone { .. }
            | Self::MissingFi { .. }
            | Self::MissingDone { .. }
            | Self::NestingTooDeep { .. }
            | Self::TooManyItems { .. }
            | Self::ScriptTooLarge
            | Self::ExitOutOfRange { .. } => 64,
            Self::UnsetVariable { .. }
            | Self::TooManyVariables { .. }
            | Self::ValueTooLong { .. }
            | Self::BadNumber { .. }
            | Self::ArithmeticOverflow { .. } => 65,
            Self::NotFound { .. } => 66,
            Self::FsUnavailable { .. } => 69,
            Self::TooManySteps { .. } | Self::ExecFailed { .. } => 70,
            Self::FsError { .. } => 74,
        }
    }

    /// `true` ⇔ lỗi phát hiện lúc **parse** (dừng trước khi chạy lệnh nào).
    pub const fn is_parse(&self) -> bool {
        self.code() == 64
    }
}

impl fmt::Display for VsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.line() {
            Some(line) => write!(f, "{} line={}", self.name(), line),
            None => f.write_str(self.name()),
        }
    }
}

/// Lỗi của tầng FS (lõi **không** biết codec: host mock và wire đều trả về đây).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum FsError {
    /// Không có tệp/thư mục.
    NotFound,
    /// Đường dẫn không phải thư mục (hoặc ngược lại).
    NotDir,
    /// Thiếu quyền.
    Denied,
    /// Tên đã tồn tại.
    Exists,
    /// Thư mục còn con.
    NotEmpty,
    /// Lỗi phương tiện/dữ liệu.
    Io,
    /// Tham số/đường dẫn không hợp lệ.
    Invalid,
    /// FS server chưa sẵn sàng (chưa mount).
    NoService,
}

impl FsError {
    /// Chiếu lỗi FS sang mã lỗi có tên của interpreter.
    pub const fn as_vs(self, line: u16) -> VsError {
        match self {
            Self::NoService => VsError::FsUnavailable { line },
            Self::NotFound | Self::NotDir => VsError::NotFound { line },
            _ => VsError::FsError { line },
        }
    }
}

/// Lỗi của `run <path>` (exec).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ExecError {
    /// Tệp ảnh không có (hoặc rỗng).
    NotFound,
    /// Không phải ELF64/LE, hoặc kernel từ chối ảnh (W^X, quá lớn…).
    BadImage,
    /// Kernel/exec trả lỗi khác (thiếu bộ nhớ, timeout).
    Refused,
}

impl ExecError {
    /// Chiếu lỗi `exec` sang mã lỗi có tên của interpreter.
    pub const fn as_vs(self, line: u16) -> VsError {
        match self {
            Self::NotFound => VsError::NotFound { line },
            Self::BadImage | Self::Refused => VsError::ExecFailed { line },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Mỗi lỗi có **tên riêng** (không trùng) và mã thoát thuộc bảng đã công bố.
    #[test]
    fn ten_va_ma_thoat_on_dinh() {
        let all = [
            VsError::UnknownCommand { line: 1 },
            VsError::MissingArgument { line: 1 },
            VsError::BadCondition { line: 1 },
            VsError::MissingFi { line: 2 },
            VsError::MissingDone { line: 3 },
            VsError::UnsetVariable { line: 4 },
            VsError::TooManySteps { line: 5 },
            VsError::NotFound { line: 6 },
            VsError::FsUnavailable { line: 7 },
            VsError::ExecFailed { line: 8 },
        ];
        for (index, error) in all.iter().enumerate() {
            assert!(!error.name().is_empty());
            for (other_index, other) in all.iter().enumerate() {
                if index != other_index {
                    assert_ne!(error.name(), other.name(), "tên lỗi phải khác nhau");
                }
            }
            if !matches!(error, VsError::ScriptTooLarge) {
                assert!(error.line().is_some());
            }
        }
        assert_eq!(VsError::UnsetVariable { line: 9 }.code(), 65);
        assert_eq!(VsError::NotFound { line: 9 }.code(), 66);
        assert_eq!(VsError::TooManySteps { line: 9 }.code(), 70);
        assert_eq!(VsError::MissingFi { line: 9 }.code(), 64);
        assert!(VsError::MissingFi { line: 9 }.is_parse());
        assert!(!VsError::UnsetVariable { line: 9 }.is_parse());
    }

    /// `Display` của lỗi in cả tên + dòng; lỗi không dòng in tên trần.
    #[test]
    fn display_co_ten_va_dong() {
        assert_eq!(
            VsError::UnsetVariable { line: 7 }.to_string(),
            "UnsetVariable line=7"
        );
        assert_eq!(VsError::ScriptTooLarge.to_string(), "ScriptTooLarge");
    }
}
