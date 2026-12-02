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
