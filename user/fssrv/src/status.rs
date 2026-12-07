// SPDX-License-Identifier: MIT OR Apache-2.0
//! Trạng thái dây của `fs.vidl`: `status | (value << 8)` (24 bit `value`).
//!
//! # Bảng `status` — **chép từ `spec/protocols/fs.vidl`**, không bịa số
//!
//! | Mã | Tên | Nghĩa |
//! |---|---|---|
//! | `0` | [`OK`] | thành công, `value` = fd/số byte/độ dài tên/`kind` |
//! | `1` | [`END`] | hết entry (`readdir`) |
//! | `2` | [`ERR`] | lỗi; **byte 1** = mã lỗi ABI (bảng `[error]` của `spec/abi.toml`) |
//! | `3` | [`NOFS`] | dịch vụ chưa sẵn sàng (chưa mount) |
//!
//! Bốn mã trên là bảng `ST_OK/ST_END/ST_ERR/ST_NOFS` của KT-77c mà `fs.vidl` dẫn nguyên văn.
//!
//! # Vì sao byte lỗi là mã **ABI**
//!
//! `fs.vidl` ghi rõ "(mã lỗi ABI ở **byte 1**)" và nêu hai ánh xạ cụ thể: fd không tồn tại/of
//! tenant khác ⇒ `InvalidCapability` **(1)**; `unlink` thư mục còn con ⇒ `Busy` **(14)**. Vì vậy
//! [`code`] chiếu [`FsError`] sang **tên** trong `spec/abi.toml [error]`; số lấy từ hằng
//! `vifast_abi::ERRORS` lúc kiểm (test `ma_loi_khop_bang_abi`) — sửa spec mà quên tệp này là ĐỎ
//! (cùng khuôn `namesrv`, `KT-420`).
//!
//! `[error]` **không** có mã riêng cho "không tìm thấy tệp" và "lỗi phương tiện"; hai trường hợp
//! đó chiếu sang mã **có tên** gần nhất (`SlotEmpty` 8, `IllegalOperation` 17) — **không** bịa
//! số mới (QD §9.3; D2-11). Ánh xạ 1-1 này là *hợp đồng* với client: `rt::exec` đọc
//! [`ABI_SLOT_EMPTY`] để trả `NotFound` (xem `v2/user/rt/exec.rs`).

use vifast_fs::FsError;

/// `status` = thành công.
pub const OK: u32 = 0;
/// `status` = hết entry (`readdir`).
pub const END: u32 = 1;
/// `status` = lỗi; `value` = mã lỗi ABI.
pub const ERR: u32 = 2;
/// `status` = dịch vụ hệ thống tệp chưa sẵn sàng.
pub const NOFS: u32 = 3;

/// Mặt nạ `status` (byte 0) và độ rộng `value` (24 bit) — đúng `fs.vidl`.
const STATUS_MASK: u32 = 0xFF;
const VALUE_MASK: u32 = 0x00FF_FFFF;

// ---------------------------------------------------------------------------------------------
// Mã ABI dùng trong `fs.vidl` — **số** do `spec/abi.toml [error]` quyết; test đối chiếu
// `vifast_abi::ERRORS` nên không thể lệch âm thầm.
// ---------------------------------------------------------------------------------------------

/// `InvalidCapability` (1) — fd không tồn tại hoặc thuộc badge khác (`fs.vidl` nói rõ).
pub const ABI_INVALID_CAPABILITY: u32 = 1;
/// `WrongObjectType` (2) — fd trỏ thư mục nhưng method cần tệp (và ngược lại).
pub const ABI_WRONG_OBJECT_TYPE: u32 = 2;
/// `InsufficientRights` (3) — thiếu quyền đọc/ghi.
pub const ABI_INSUFFICIENT_RIGHTS: u32 = 3;
/// `InvalidArgument` (5) — tham số/đường dẫn/buffer không hợp lệ.
pub const ABI_INVALID_ARGUMENT: u32 = 5;
/// `SlotOccupied` (7) — tên đã tồn tại (`exists`).
pub const ABI_SLOT_OCCUPIED: u32 = 7;
/// `SlotEmpty` (8) — tên không có trong không gian tên (`not found`; cùng ánh xạ `namesrv`).
pub const ABI_SLOT_EMPTY: u32 = 8;
/// `NotEnoughMemory` (9) — hết block/inode hoặc ảnh lớn hơn frame.
pub const ABI_NOT_ENOUGH_MEMORY: u32 = 9;
/// `Busy` (14) — thư mục còn con (`fs.vidl` nói rõ), bảng fd/bản ghi đầy.
pub const ABI_BUSY: u32 = 14;
/// `IllegalOperation` (17) — lỗi phương tiện/dữ liệu hỏng (`[error]` không có mã riêng).
pub const ABI_ILLEGAL_OPERATION: u32 = 17;
/// `RangeError` (19) — tên/đường dẫn quá dài.
pub const ABI_RANGE_ERROR: u32 = 19;

/// Đóng gói `status | (value << 8)`; `value` bị cắt còn 24 bit **có kiểm** ở tầng gọi
/// (fd/độ dài đều ≤ 24 bit nên không mất dữ liệu; cắt là fail-closed theo `fs.vidl`).
pub const fn pack(status: u32, value: u32) -> u32 {
    (status & STATUS_MASK) | ((value & VALUE_MASK) << 8)
}

/// Reply thành công mang `value`.
pub const fn ok(value: u32) -> u32 {
    pack(OK, value)
}

/// Reply hết entry.
pub const fn end() -> u32 {
    END
}

/// Reply lỗi với **mã ABI** `code`.
pub const fn err_code(code: u32) -> u32 {
    pack(ERR, code)
}

/// `status` của một reply.
pub const fn status(reply: u32) -> u32 {
    reply & STATUS_MASK
}

/// `value` (24 bit) của một reply.
pub const fn value(reply: u32) -> u32 {
    (reply >> 8) & VALUE_MASK
}

/// Reply cho `FsError` — bảng ánh xạ ở đầu tệp, **không** có nhánh "khác".
pub const fn err(error: FsError) -> u32 {
    err_code(code(error))
}

/// `FsError` ⇒ mã ABI (bảng: xem doc đầu tệp).
pub const fn code(error: FsError) -> u32 {
    match error {
        FsError::Io => ABI_ILLEGAL_OPERATION,
        FsError::Invalid => ABI_INVALID_ARGUMENT,
        FsError::NoSpace | FsError::NoInode => ABI_NOT_ENOUGH_MEMORY,
        FsError::NotFound => ABI_SLOT_EMPTY,
        FsError::Exists => ABI_SLOT_OCCUPIED,
        FsError::NotDir | FsError::IsDir => ABI_WRONG_OBJECT_TYPE,
        FsError::NotEmpty => ABI_BUSY,
        FsError::NoAccess => ABI_INSUFFICIENT_RIGHTS,
        FsError::NameTooLong => ABI_RANGE_ERROR,
        FsError::BadFd => ABI_INVALID_CAPABILITY,
        FsError::TooManyWrites => ABI_BUSY,
        FsError::Corrupt => ABI_ILLEGAL_OPERATION,
    }
}

/// **Tên** của một mã ABI theo `spec/abi.toml [error]` (`vifast_abi::ERRORS` — một nguồn).
///
/// Dùng để in evidence của dịch vụ (`# fs: err=SlotEmpty code=8`) mà **không** phải chép bảng
/// chữ; đồng thời là chỗ duy nhất crate này *đọc* bảng spec lúc chạy, nên `vifast-abi` không
/// phải dev-dependency (bảng phải khớp cả trong ảnh sản phẩm, không chỉ lúc test).
pub fn abi_name(code: u32) -> Option<&'static str> {
    let mut index = 0;
    while index < vifast_abi::ERRORS.len() {
        let (name, value) = vifast_abi::ERRORS[index];
        if u32::from(value) == code {
            return Some(name);
        }
        index += 1;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Mọi mã ABI ở tệp này phải **có tên** trong `spec/abi.toml [error]` với **đúng số**. Đây là
    /// nguồn độc lập (`vifast_abi::ERRORS` sinh từ spec): sửa spec mà quên tệp này là ĐỎ.
    #[test]
    fn ma_loi_khop_bang_abi() {
        fn abi(name: &str) -> u32 {
            let mut index = 0;
            while index < vifast_abi::ERRORS.len() {
                let (abi_name, abi_code) = vifast_abi::ERRORS[index];
                if abi_name.as_bytes() == name.as_bytes() {
                    return u32::from(abi_code);
                }
                index += 1;
            }
            panic!("spec/abi.toml [error] thiếu mã {name}");
        }
        assert_eq!(ABI_INVALID_CAPABILITY, abi("InvalidCapability"));
        assert_eq!(ABI_WRONG_OBJECT_TYPE, abi("WrongObjectType"));
        assert_eq!(ABI_INSUFFICIENT_RIGHTS, abi("InsufficientRights"));
        assert_eq!(ABI_INVALID_ARGUMENT, abi("InvalidArgument"));
        assert_eq!(ABI_SLOT_OCCUPIED, abi("SlotOccupied"));
        assert_eq!(ABI_SLOT_EMPTY, abi("SlotEmpty"));
        assert_eq!(ABI_NOT_ENOUGH_MEMORY, abi("NotEnoughMemory"));
        assert_eq!(ABI_BUSY, abi("Busy"));
        assert_eq!(ABI_ILLEGAL_OPERATION, abi("IllegalOperation"));
        assert_eq!(ABI_RANGE_ERROR, abi("RangeError"));
    }

    /// Bốn `status` đúng bảng KT-77c mà `fs.vidl` dẫn: `0 OK`, `1 END`, `2 ERR`, `3 NOFS`; và
    /// `value` 24 bit không tràn sang `status`.
    #[test]
    fn bang_status_va_dong_goi_24_bit() {
        assert_eq!((OK, END, ERR, NOFS), (0, 1, 2, 3));
        assert_eq!(pack(OK, 0x12_3456), 0x1234_5600);
        assert_eq!(status(pack(ERR, 5)), ERR);
        assert_eq!(value(pack(ERR, 5)), 5);
        // `value` 24 bit: phần vượt bị cắt, **không** làm bẩn `status`.
        assert_eq!(status(pack(OK, 0xFFFF_FFFF)), OK);
        assert_eq!(value(pack(OK, 0xFFFF_FFFF)), 0x00FF_FFFF);
        // fd/độ dài tối đa của giao thức đều nằm trong 24 bit ⇒ round-trip không mất byte.
        for value_out in [1u32, 511, 512, 0x00FF_FFFF] {
            assert_eq!(value(ok(value_out)), value_out);
        }
    }

    /// `err(FsError)` phải bằng `err_code(code(FsError))` cho **mọi** biến thể, và hai ca
    /// `fs.vidl` nói rõ: fd sai ⇒ 1, thư mục còn con ⇒ 14.
    #[test]
    fn anh_xa_fs_error_va_hai_ca_spec_noi_ro() {
        let all = [
            FsError::Io,
            FsError::Invalid,
            FsError::NoSpace,
            FsError::NoInode,
            FsError::NotFound,
            FsError::Exists,
            FsError::NotDir,
            FsError::IsDir,
            FsError::NotEmpty,
            FsError::NoAccess,
            FsError::NameTooLong,
            FsError::BadFd,
            FsError::TooManyWrites,
            FsError::Corrupt,
        ];
        for error in all {
            assert_eq!(err(error), err_code(code(error)));
            assert_eq!(status(err(error)), ERR);
            assert!(code(error) > 0, "mã lỗi 0 = OK, không được dùng cho lỗi");
        }
        assert_eq!(code(FsError::BadFd), ABI_INVALID_CAPABILITY);
        assert_eq!(code(FsError::NotEmpty), ABI_BUSY);
        // Mọi mã phát ra phải **có tên** trong `[error]` — không có mã "trần" nào.
        for error in all {
            assert!(
                abi_name(code(error)).is_some(),
                "mã {} không có tên trong spec/abi.toml [error]",
                code(error)
            );
        }
        assert_eq!(abi_name(ABI_BUSY), Some("Busy"));
        assert_eq!(abi_name(0), None);
        assert_eq!(abi_name(99), None);
        // `end()` không mang `value`; `NOFS` là status riêng (không phải `ERR` + mã).
        assert_eq!(end(), 1);
        assert_eq!(status(end()), END);
        assert_ne!(NOFS, ERR);
    }
}
