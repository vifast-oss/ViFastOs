// SPDX-License-Identifier: MIT OR Apache-2.0
//! Đăng ký `fssrv` với `namesrv` qua `ns.vidl` (endpoint `NS_EP = 28`).
//!
//! # Vì sao chỉ là **request builder**, không phải client đầy đủ
//!
//! `namesrv` đã có lõi kiểm chứng trên host (`v2/user/namesrv/`, `KT-420`); `KT-422c` là nơi nối
//! vòng IPC thật (`Recv` → lookup → reply) trong ảnh sản phẩm. Tệp này giữ phần **thuần** mà
//! `fssrv` cần và kiểm được trên host: hằng bố cục boot [`NS_EP`], tên dịch vụ, và request
//! `ns.register` đóng gói bằng stub sinh tự động — **một nguồn** với `spec/protocols/ns.vidl`.
//!
//! # Vì sao `NS_EP = 28` là hằng **chép** (và được canh bằng máy)
//!
//! `NS_EP` thuộc **bố cục boot** (`BootCapLayout`, `boot_abi = 2` — `KT-420b`), không phải hằng
//! của dịch vụ này. Chương trình U-mode không link crate kernel nên phải có bản sao; bản sao được
//! `v2/tools/check-boot-abi.py` đối chiếu **từng giá trị** với
//! `v2/kernel/vifast-kbin-riscv64/src/proc_abi.rs` (luật 3 của checker). Ở đây chỉ **một** chỗ
//! khai, để `KT-422c` không phải chép lại lần thứ ba.

use vifast_idl::ns;

/// Endpoint `namesrv` trong bố cục boot (`boot_abi = 2`, `KT-420b`).
pub const NS_EP: u32 = 28;

/// Tên dịch vụ đăng ký với `namesrv` (`ns.vidl`: `bytes16` ⇒ tối đa [`NAME_MAX`] byte).
pub const SERVICE_NAME: &[u8] = b"fs";

/// Độ dài tối đa của tên trong `ns.vidl` (`bytes16`).
pub const NAME_MAX: usize = 16;

/// Request `ns.register("fs")` — trả `(MessageInfo, MR0..MR3)` để gửi tới [`NS_EP`].
///
/// Đường sản phẩm (`KT-422c`): `Send(ns_ep, info, mr)` kèm cap `Endpoint` của `fssrv` trong
/// send window; `namesrv` giữ CPTR + badge. Hàm này **không** gửi gì (0 syscall) nên host test
/// kiểm được đúng byte dây.
pub fn register_request() -> (u64, [u64; 4]) {
    ns::encode_register(field(SERVICE_NAME), SERVICE_NAME.len() as u32)
}

/// Request `ns.lookup(name)` — client (`shell`, `rt::exec`) dùng để tìm endpoint `fs`.
pub fn lookup_request(name: &[u8]) -> Option<(u64, [u64; 4])> {
    if name.is_empty() || name.len() > NAME_MAX {
        return None;
    }
    Some(ns::encode_lookup(field(name), name.len() as u32))
}

/// Đệm `name` vào trường nội tuyến `bytes16` (đệm 0). `name` dài hơn [`NAME_MAX`] bị **cắt** ở
/// đây chỉ vì hàm là `const`-friendly; caller phải kiểm trước (`lookup_request` trả `None`).
fn field(name: &[u8]) -> [u8; NAME_MAX] {
    let mut out = [0u8; NAME_MAX];
    let len = core::cmp::min(name.len(), NAME_MAX);
    out[..len].copy_from_slice(&name[..len]);
    out
}

// ---------------------------------------------------------------------------------------------
// **`KT-423h`** — bảng đăng ký tên **trong ảnh** (`fssrv` là chủ sở hữu tạm khi chưa có tiến
// trình `namesrv` riêng — nợ `KT-420b`/`KT-424`) + tra cứu `blk` fail-closed.
//
// Vì sao ở đây: ảnh `product-all` chưa có rig `namesrv` (chưa có tiến trình thứ 6 — `MAX_PROCS`
// là hằng bố cục, không nới). `fssrv` vì thế giữ **bảng tên** đúng ngữ nghĩa `ns.vidl`
// (`register`/`lookup`/`unregister`, tên `[a-z0-9_-]{1,16}`, trùng ⇒ `SlotOccupied`, không có ⇒
// `SlotEmpty`, đầy ⇒ `Busy`) để `nvmesrv` đăng ký `blk` và `fssrv` **tra ra** endpoint trước khi
// mount. Hợp đồng dây vẫn là `vifast-idl::ns` (một nguồn với `spec/protocols/ns.vidl`); host test
// đối chiếu bảng này với **lõi `vifast-namesrv` thật** (`tests` dưới) nên không có bản sao ngữ
// nghĩa thứ hai. Khi `KT-420b` dựng `namesrv` thành tiến trình, chỗ này chỉ đổi thành `Call`.
// ---------------------------------------------------------------------------------------------

/// Tên endpoint NVMe mà `nvmesrv` đăng ký (`spec/protocols/ns.vidl` `bytes16`).
pub const BLK_NAME: &[u8] = b"blk";

/// Số tên tối đa của bảng trong một ảnh (bounded — đầy ⇒ [`ABI_BUSY`]).
pub const MAX_NAMES: usize = 4;

/// Mã trạng thái của `ns.vidl` — **số** lấy từ bảng `[error]` (test `ma_trang_thai_khop_bang_abi`
/// ở cuối tệp đối chiếu `vifast_abi::ERRORS`).
pub const ABI_OK: u32 = 0;
/// `SlotOccupied` (7) — tên đã có (không ghi đè cap cũ — chống đánh tráo dịch vụ).
pub const ABI_OCCUPIED: u32 = 7;
/// `SlotEmpty` (8) — tên chưa đăng ký.
pub const ABI_SLOT_EMPTY: u32 = 8;
/// `Busy` (14) — bảng đầy.
pub const ABI_BUSY: u32 = 14;

/// Lỗi tra cứu của `fssrv` — **fail-closed có tên** khi `namesrv` chưa có endpoint.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NsLookupError {
    /// Bảng không có tên `blk` (`SlotEmpty` 8) — `fssrv` **không** mount.
    NoEndpoint,
    /// Tên sai `ns.vidl` (rỗng/quá 16/ký tự lạ).
    BadName,
}

impl NsLookupError {
    /// Tên để in evidence (`D2-102`).
    pub const fn name(self) -> &'static str {
        match self {
            NsLookupError::NoEndpoint => "NoEndpoint",
            NsLookupError::BadName => "BadName",
        }
    }

    /// Mã ABI gốc (`SlotEmpty` 8 / `InvalidArgument` 5).
    pub const fn code(self) -> u32 {
        match self {
            NsLookupError::NoEndpoint => ABI_SLOT_EMPTY,
            NsLookupError::BadName => crate::status::ABI_INVALID_ARGUMENT,
        }
    }
}

/// Một ô: tên + CPTR endpoint của dịch vụ (bảng **không** giữ cap — cap đã ở CSpace của ảnh).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct NameEntry {
    name: [u8; NAME_MAX],
    len: u8,
    ep: u32,
}

impl NameEntry {
    const EMPTY: NameEntry = NameEntry {
        name: [0; NAME_MAX],
        len: 0,
        ep: 0,
    };

    fn name_bytes(&self) -> &[u8] {
        &self.name[..self.len as usize]
    }
}

/// Bảng tên **có biên** của ảnh (`ns.vidl` thu nhỏ, xem đầu mục).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NameTable {
    entries: [NameEntry; MAX_NAMES],
    len: usize,
}

impl Default for NameTable {
    fn default() -> Self {
        Self::new()
    }
}

impl NameTable {
    /// Bảng rỗng.
    pub const fn new() -> Self {
        Self {
            entries: [NameEntry::EMPTY; MAX_NAMES],
            len: 0,
        }
    }

    /// Số tên đã đăng ký.
    pub fn len(&self) -> usize {
        self.len
    }

    /// Bảng rỗng?
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Đăng ký `name` cho endpoint `ep`; trả mã `ns.vidl` (`OK`/`INVALID`/`OCCUPIED`/`BUSY`).
    pub fn register(&mut self, name: &[u8], ep: u32) -> u32 {
        if !valid_name(name) {
            return crate::status::ABI_INVALID_ARGUMENT;
        }
        if self.find(name).is_some() {
            return ABI_OCCUPIED;
        }
        if self.len == MAX_NAMES {
            return ABI_BUSY;
        }
        let mut field = [0u8; NAME_MAX];
        field[..name.len()].copy_from_slice(name);
        self.entries[self.len] = NameEntry {
            name: field,
            len: name.len() as u8,
            ep,
        };
        self.len += 1;
        ABI_OK
    }

    /// Tra `name` → CPTR endpoint; `Err(mã ns.vidl)` nếu sai/không có.
    pub fn lookup(&self, name: &[u8]) -> Result<u32, u32> {
        if !valid_name(name) {
            return Err(crate::status::ABI_INVALID_ARGUMENT);
        }
        match self.find(name) {
            Some(index) => Ok(self.entries[index].ep),
            None => Err(ABI_SLOT_EMPTY),
        }
    }

    /// Bỏ đăng ký (dồn ô — `len` luôn là số ô đang dùng).
    pub fn unregister(&mut self, name: &[u8]) -> u32 {
        let Some(mut index) = self.find(name) else {
            return if valid_name(name) {
                ABI_SLOT_EMPTY
            } else {
                crate::status::ABI_INVALID_ARGUMENT
            };
        };
        while index + 1 < self.len {
            self.entries[index] = self.entries[index + 1];
            index += 1;
        }
        self.len -= 1;
        self.entries[self.len] = NameEntry::EMPTY;
        ABI_OK
    }

    /// tra `blk` — lỗi **có tên** để `fssrv` dừng trước khi mount (fail-closed).
    pub fn lookup_blk(&self) -> Result<u32, NsLookupError> {
        match self.lookup(BLK_NAME) {
            Ok(ep) => Ok(ep),
            Err(ABI_SLOT_EMPTY) => Err(NsLookupError::NoEndpoint),
            Err(_) => Err(NsLookupError::BadName),
        }
    }

    fn find(&self, name: &[u8]) -> Option<usize> {
        let mut index = 0;
        while index < self.len {
            if self.entries[index].name_bytes() == name {
                return Some(index);
            }
            index += 1;
        }
        None
    }
}

/// Tên hợp lệ theo `ns.vidl`: `1..=NAME_MAX` byte, `[a-z0-9_-]`.
pub fn valid_name(name: &[u8]) -> bool {
    if name.is_empty() || name.len() > NAME_MAX {
        return false;
    }
    let mut index = 0;
    while index < name.len() {
        let byte = name[index];
        if !(byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_' || byte == b'-') {
            return false;
        }
        index += 1;
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Request đăng ký phải decode lại được thành **đúng** `ns.Request::Register` với tên `fs`,
    /// `label = METHOD_REGISTER`, `caps = 0`, `length = 3` (bytes16 = 2 word + len).
    #[test]
    fn dang_ky_giai_ma_lai_dung_ten_va_arity() {
        let (info, mr) = register_request();
        let label = (info & u64::from(ns::LABEL_MASK)) as u32;
        let length = ((info >> u64::from(ns::INFO_LENGTH_SHIFT)) & 0x7F) as u8;
        let caps = ((info >> u64::from(ns::INFO_CAPS_SHIFT)) & 0x7) as u8;
        assert_eq!(label, ns::METHOD_REGISTER);
        assert_eq!(length, 3);
        // `ns.register` mang **một** cap `Endpoint` của dịch vụ trong send window (spec
        // `ns.vidl`: `cap endpoint`); MessageInfo.caps đếm cap, không phải MR.
        assert_eq!(caps, 1, "register mang 1 cap Endpoint");
        match ns::decode(label, length, &mr) {
            Some(ns::Request::Register { name, len }) => {
                assert_eq!(len, SERVICE_NAME.len() as u32);
                assert_eq!(&name[..2], SERVICE_NAME);
            }
            other => panic!("decode register: {other:?}"),
        }
    }

    /// **`KT-423h`** — bảng tên trong ảnh: đăng ký `blk`, tra ra đúng endpoint; trùng ⇒
    /// `SlotOccupied`, tên lạ ⇒ `SlotEmpty`, bảng đầy ⇒ `Busy` — **không** ghi đè.
    #[test]
    fn bang_ten_dang_ky_va_tra_cuu_blk() {
        let mut table = NameTable::new();
        assert_eq!(table.lookup_blk(), Err(NsLookupError::NoEndpoint));
        assert_eq!(table.register(BLK_NAME, 46), ABI_OK);
        assert_eq!(table.lookup_blk(), Ok(46));
        assert_eq!(table.register(BLK_NAME, 99), ABI_OCCUPIED);
        assert_eq!(table.lookup_blk(), Ok(46), "cap cũ phải giữ nguyên");
        assert_eq!(table.unregister(BLK_NAME), ABI_OK);
        assert_eq!(table.lookup_blk(), Err(NsLookupError::NoEndpoint));
        assert_eq!(table.unregister(BLK_NAME), ABI_SLOT_EMPTY);
        assert_eq!(
            table.register(b"HOA", 1),
            crate::status::ABI_INVALID_ARGUMENT
        );
        assert_eq!(table.register(b"", 1), crate::status::ABI_INVALID_ARGUMENT);
    }

    /// **`KT-423h`** — ngữ nghĩa `register`/`lookup`/`unregister` của bảng phải **trùng** lõi
    /// `vifast-namesrv` thật trên cùng chuỗi thao tác (một nguồn `ns.vidl`, không bản sao lệch).
    #[test]
    fn bang_ten_khop_loi_namesrv_that() {
        let ops: [(&[u8], u32); 6] = [
            (b"blk", 46),
            (b"fs", 7),
            (b"blk", 99),
            (b"blk-too-long-name", 1),
            (b"", 2),
            (b"blk", 0),
        ];
        let mut mine = NameTable::new();
        let mut theirs = vifast_namesrv::NameService::new();
        for (name, ep) in ops {
            assert_eq!(
                mine.register(name, ep),
                theirs.register(name, ep),
                "register {name:?}"
            );
        }
        for name in [&b"blk"[..], b"fs", b"missing", b"blk-too-long-name"] {
            assert_eq!(mine.lookup(name), theirs.lookup(name), "lookup {name:?}");
        }
        assert_eq!(mine.unregister(b"fs"), theirs.unregister(b"fs"));
        assert_eq!(mine.lookup(b"fs"), theirs.lookup(b"fs"));
        assert_eq!(mine.len(), theirs.len());
    }

    /// Mã trạng thái của bảng **khớp bảng `spec/abi.toml` `[error]`** (sinh vào `vifast_abi`).
    #[test]
    fn ma_trang_thai_bang_ten_khop_abi() {
        fn code(name: &str) -> u32 {
            let mut index = 0;
            while index < vifast_abi::ERRORS.len() {
                let (entry, value) = vifast_abi::ERRORS[index];
                if entry.as_bytes() == name.as_bytes() {
                    return u32::from(value);
                }
                index += 1;
            }
            panic!("spec/abi.toml [error] thiếu mã {name}");
        }
        assert_eq!(ABI_OK, 0);
        assert_eq!(ABI_OCCUPIED, code("SlotOccupied"));
        assert_eq!(ABI_SLOT_EMPTY, code("SlotEmpty"));
        assert_eq!(ABI_BUSY, code("Busy"));
        assert_eq!(NsLookupError::NoEndpoint.code(), code("SlotEmpty"));
        assert_eq!(NsLookupError::BadName.code(), code("InvalidArgument"));
    }

    /// `NS_EP` là hằng bố cục boot `KT-420b` — ghim **đúng 28** (bản sao U-mode; máy kiểm
    /// `check-boot-abi.py` đối chiếu `proc_abi.rs`). Tên dịch vụ vừa `NAME_MAX`.
    #[test]
    fn ns_ep_va_ten_dich_vu() {
        assert_eq!(NS_EP, 28);
        assert!(SERVICE_NAME.len() <= NAME_MAX);
        assert_eq!(SERVICE_NAME, b"fs");
        assert!(lookup_request(b"fs").is_some());
        assert!(lookup_request(b"").is_none());
        assert!(lookup_request(&[b'x'; NAME_MAX + 1]).is_none());
    }
}
