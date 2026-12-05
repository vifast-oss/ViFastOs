// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-421b`** (`D2-275` Q3b) — **client `spec/protocols/ns.vidl`** của `netsrv`: đăng ký tên
//! dịch vụ (mặc định `net`, `D2-279`) với **`vifast-namesrv`** qua cap **`ns_ep = 28`**.
//!
//! # Vì sao `ns_ep` lấy từ `vifast_abi`, không chép số
//!
//! `ns_ep = 28` là **ô cap boot** trong `spec/abi.toml` (`[boot_caps]`), sinh vào
//! `vifast_abi::BOOT_CAPS.ns_ep` (`KT-420e`, `boot_abi = 3`). [`NS_EP`]/[`NS_BOOT_SLOT`] đọc thẳng
//! từ đó — đổi spec là crate này đổi theo, **không** có hằng `28` viết tay (`D2-11`). Tên dịch vụ
//! và endpoint do **tầng IPC** cấp (`Call` trên `Endpoint`), ở đây chỉ có hợp đồng dây.
//!
//! # Hợp đồng dây (đúng [`spec/protocols/ns.vidl`](../../../../spec/protocols/ns.vidl))
//!
//! * **Tên** nội tuyến: `name` = `bytes16` (2 word little-endian, đệm 0) + `len` (1..16); tên là
//!   ASCII `[a-z0-9_-]`. `len` > 16/rỗng ⇒ từ chối **trước khi gửi** ([`NsError::BadName`]).
//! * `register` mang **cap `Endpoint`** (client trao namesrv giữ); `lookup` trả cap đó trong
//!   **reply** (`MessageInfo.caps = 1`), không nằm trong MR — đúng `ns.vidl`.
//! * Trả `u32` = `0` OK | mã ABI có tên (`InvalidArgument` 5, `SlotOccupied` 7, `SlotEmpty` 8,
//!   `Busy` 14 …) — **không bịa số** ([`status`]).
//!
//! # `NsTransport` — biên duy nhất với IPC
//!
//! Crate **không** gọi syscall, không biết `Endpoint`/`CSpace`: một trait [`NsTransport`] mô tả
//! đúng một lời `Call(ep, info, MR0..MR3, cap)` → reply. Ảnh sản phẩm cài nó bằng syscall `Call`
//! (`KT-421c`); host test cài nó bằng **`vifast-namesrv` thật** ([`NameService::handle`]) — nhờ
//! vậy "xử lý NS request" được kiểm bằng chính lõi namesrv của `KT-420`, không có bản sao thứ hai.
//!
//! [`NameService::handle`]: ../../namesrv/struct.NameService.html

#![forbid(unsafe_code)]

use vifast_abi::BOOT_CAPS;
use vifast_idl::ns;

/// Ô cap `ns_ep` lúc boot (đọc từ `spec/abi.toml` — **không** chép số `28`).
pub const NS_BOOT_SLOT: u16 = BOOT_CAPS.ns_ep;

/// CPTR của cap namesrv trong CSpace của tiến trình (dạng `u64` cho lời gọi IPC).
pub const NS_EP: u64 = NS_BOOT_SLOT as u64;

/// Tên dịch vụ mà `netsrv` đăng ký với namesrv.
///
/// **`KT-436`** — `net`, không phải `socket`: `D2-279` chốt danh sách tên **dịch vụ** đăng ký
/// runtime `blk`/`rng`/`net`/`fs` (tên dịch vụ theo *thành phần*, không theo tên tệp `.vidl` mà
/// nó phục vụ). `socket.vidl` vẫn là **hợp đồng dây** của dịch vụ — tên đăng ký không đổi giao
/// thức, chỉ là khoá tra cứu trong bảng `namesrv`.
pub const SERVICE_NAME: &[u8] = b"net";

/// Số byte tối đa của một tên — trùng `bytes16` của `ns.vidl`.
pub const NAME_MAX: usize = 16;

/// Trần gọi IPC trong một lượt (giữ chỗ cho trần thời gian của syscall `Call`).
pub const DEFAULT_CALL_TIMEOUT_NS: u64 = 1_000_000_000;

/// Mã trạng thái — **mã có tên** của `spec/abi.toml` `[error]` (test host đối chiếu từng số).
pub mod status {
    /// Thành công (`0` không nằm trong bảng `[error]`).
    pub const OK: u32 = 0;
    /// `InvalidCapability` (1): `register` không mang cap `Endpoint`.
    pub const INVALID_CAPABILITY: u32 = 1;
    /// `InvalidArgument` (5): tên rỗng/quá 16 byte/ký tự ngoài `[a-z0-9_-]`.
    pub const INVALID_ARGUMENT: u32 = 5;
    /// `SlotOccupied` (7): tên đã đăng ký — không ghi đè cap cũ.
    pub const OCCUPIED: u32 = 7;
    /// `SlotEmpty` (8): tên chưa đăng ký.
    pub const EMPTY: u32 = 8;
    /// `Busy` (14): bảng namesrv đầy.
    pub const BUSY: u32 = 14;
    /// `Timeout` (16): IPC không trả lời trong trần.
    pub const TIMEOUT: u32 = 16;
}

/// Reply thô của một lời gọi NS (đúng thứ mà tầng IPC giao lại).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NsReply {
    /// `MessageInfo` của reply (label/length/caps).
    pub info: u64,
    /// `MR0..MR3` của reply.
    pub mr: [u64; 4],
    /// Cap mà **reply mang** (`MessageInfo.caps = 1`) — `lookup` thành công trả cap `Endpoint`.
    pub cap: Option<u32>,
}

impl NsReply {
    /// `label` (20 bit) của reply.
    pub const fn label(&self) -> u32 {
        (self.info & ns::LABEL_MASK as u64) as u32
    }

    /// `length` (bit 28..34) của reply.
    pub const fn length(&self) -> u8 {
        ((self.info >> ns::INFO_LENGTH_SHIFT) & 0x7f) as u8
    }

    /// Số cap mà reply khai (`MessageInfo.caps`, bit 20..22).
    pub const fn caps(&self) -> u8 {
        ((self.info >> ns::INFO_CAPS_SHIFT) & 0x7) as u8
    }
}

/// Biên **duy nhất** giữa client NS và tầng IPC.
///
/// Ảnh sản phẩm cài bằng syscall `Call`; host test cài bằng `vifast-namesrv` thật. `Err(code)`
/// là lỗi **tầng IPC** (mã ABI) — không phải lỗi ngữ nghĩa namesrv (lỗi ngữ nghĩa nằm trong MR0
/// của reply, đúng `ns.vidl`).
pub trait NsTransport {
    /// `Call(ns_ep, info, MR0..MR3, cap)` → reply thô.
    fn call(&mut self, ep: u64, info: u64, mr: [u64; 4], cap: Option<u32>) -> Result<NsReply, u32>;
}

/// Lỗi của client NS.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NsError {
    /// Tên rỗng/quá [`NAME_MAX`] byte — từ chối **trước khi gửi** (không cắt ngầm).
    BadName,
    /// Failure của tầng IPC khi gửi `Call` (mã ABI).
    Transport(u32),
    /// Reply không giải mã được (sai `label`/`length`, hoặc `lookup` thiếu cap).
    BadReply,
    /// Namesrv từ chối (mã ngữ nghĩa trong bảng `[error]`).
    Refused(u32),
}

impl NsError {
    /// Tên để in evidence (`D2-102`: in tên, không in số trần).
    pub const fn name(self) -> &'static str {
        match self {
            NsError::BadName => "BadName",
            NsError::Transport(_) => "Transport",
            NsError::BadReply => "BadReply",
            NsError::Refused(_) => "Refused",
        }
    }

    /// Mã ABI gốc (nếu có) — dùng để in `err=<mã>` ở `KT-421c`.
    pub const fn code(self) -> Option<u32> {
        match self {
            NsError::Refused(code) | NsError::Transport(code) => Some(code),
            NsError::BadReply => Some(status::INVALID_ARGUMENT),
            NsError::BadName => Some(status::INVALID_ARGUMENT),
        }
    }
}

/// Đóng gói tên thành `(bytes16, len)` của `ns.vidl`; `Err(BadName)` nếu rỗng/quá [`NAME_MAX`].
pub fn name_words(name: &[u8]) -> Result<([u8; NAME_MAX], u32), NsError> {
    if name.is_empty() || name.len() > NAME_MAX {
        return Err(NsError::BadName);
    }
    let mut field = [0u8; NAME_MAX];
    field[..name.len()].copy_from_slice(name);
    Ok((field, name.len() as u32))
}

/// Client NS: giữ CPTR namesrv + transport, cấp 3 lời gọi typed của `ns.vidl`.
pub struct NsClient<T: NsTransport> {
    ep: u64,
    transport: T,
    calls: u32,
    last_status: u32,
}

impl<T: NsTransport> NsClient<T> {
    /// Client trên cap namesrv **mặc định** (`ns_ep = 28` từ `spec/abi.toml`).
    pub fn new(transport: T) -> Self {
        Self::at(transport, NS_EP)
    }

    /// Client trên một CPTR namesrv tuỳ chọn (test/ảnh khác bố cục CSpace).
    pub fn at(transport: T, ep: u64) -> Self {
        Self {
            ep,
            transport,
            calls: 0,
            last_status: status::OK,
        }
    }

    /// CPTR namesrv đang dùng.
    pub fn ep(&self) -> u64 {
        self.ep
    }

    /// Số lời `Call` đã thực hiện — evidence.
    pub fn calls(&self) -> u32 {
        self.calls
    }

    /// Mã trạng thái **ngữ nghĩa** của lời gọi thành công gần nhất (`0` = OK).
    pub fn last_status(&self) -> u32 {
        self.last_status
    }

    /// Transport bên dưới (đọc).
    pub fn transport(&self) -> &T {
        &self.transport
    }

    /// Transport bên dưới (ghi — host test đọc bảng namesrv sau mỗi lời gọi).
    pub fn transport_mut(&mut self) -> &mut T {
        &mut self.transport
    }

    /// Một lời `Call` + giải mã reply theo đúng method.
    fn call(
        &mut self,
        method: u32,
        info: u64,
        mr: [u64; 4],
        cap: Option<u32>,
    ) -> Result<(u32, Option<u32>), NsError> {
        self.calls = self.calls.saturating_add(1);
        let reply = self
            .transport
            .call(self.ep, info, mr, cap)
            .map_err(NsError::Transport)?;
        let label = reply.label();
        let length = reply.length();
        let status = match method {
            ns::METHOD_REGISTER => ns::decode_register_reply(label, length, &reply.mr),
            ns::METHOD_LOOKUP => ns::decode_lookup_reply(label, length, &reply.mr),
            ns::METHOD_UNREGISTER => ns::decode_unregister_reply(label, length, &reply.mr),
            _ => None,
        }
        .ok_or(NsError::BadReply)?;
        self.last_status = status;
        if status != status::OK {
            return Err(NsError::Refused(status));
        }
        // `ns.vidl`: chỉ `lookup` thành công mang cap trong reply (`reply_cap_count`).
        let want_cap = ns::reply_cap_count(method) == Some(1);
        let reply_cap = if want_cap {
            if reply.caps() == 0 || reply.cap.is_none() {
                return Err(NsError::BadReply);
            }
            reply.cap
        } else {
            None
        };
        Ok((status, reply_cap))
    }

    /// `register`: đăng ký `name` cho cap `Endpoint` `cap_slot` (namesrv giữ cap đó).
    pub fn register(&mut self, name: &[u8], cap_slot: u32) -> Result<(), NsError> {
        let (field, len) = name_words(name)?;
        let (info, mr) = ns::encode_register(field, len);
        self.call(ns::METHOD_REGISTER, info, mr, Some(cap_slot))
            .map(|_| ())
    }

    /// `register` tên dịch vụ mặc định ([`SERVICE_NAME`] = `net`) với cap `Endpoint` của server.
    pub fn register_self(&mut self, cap_slot: u32) -> Result<(), NsError> {
        self.register(SERVICE_NAME, cap_slot)
    }

    /// `lookup`: tra cap `Endpoint` của `name` — trả CPTR cap do **reply** mang.
    pub fn lookup(&mut self, name: &[u8]) -> Result<u32, NsError> {
        let (field, len) = name_words(name)?;
        let (info, mr) = ns::encode_lookup(field, len);
        let (_, cap) = self.call(ns::METHOD_LOOKUP, info, mr, None)?;
        cap.ok_or(NsError::BadReply)
    }

    /// `unregister`: bỏ đăng ký `name` (`SlotEmpty` (8) nếu chưa có — đúng `ns.vidl`).
    pub fn unregister(&mut self, name: &[u8]) -> Result<(), NsError> {
        let (field, len) = name_words(name)?;
        let (info, mr) = ns::encode_unregister(field, len);
        self.call(ns::METHOD_UNREGISTER, info, mr, None).map(|_| ())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use vifast_abi::ERRORS;

    /// Mã trạng thái của crate **phải** trùng bảng `[error]` của `spec/abi.toml`.
    #[test]
    fn ma_trang_thai_khop_bang_abi() {
        fn code(name: &str) -> u32 {
            let mut found = None;
            for (index, (entry, value)) in ERRORS.iter().enumerate() {
                if *entry == name {
                    found = Some((index, *value));
                }
            }
            let (index, value) = found.expect("mã phải có trong bảng [error]");
            assert_eq!(index + 1, value as usize);
            value as u32
        }
        assert_eq!(status::INVALID_CAPABILITY, code("InvalidCapability"));
        assert_eq!(status::INVALID_ARGUMENT, code("InvalidArgument"));
        assert_eq!(status::OCCUPIED, code("SlotOccupied"));
        assert_eq!(status::EMPTY, code("SlotEmpty"));
        assert_eq!(status::BUSY, code("Busy"));
        assert_eq!(status::TIMEOUT, code("Timeout"));
    }

    /// `ns_ep` **không** chép tay: phải bằng ô `ns_ep` của `boot_abi` trong spec.
    #[test]
    fn ns_ep_doc_tu_boot_caps() {
        assert_eq!(NS_BOOT_SLOT, BOOT_CAPS.ns_ep);
        assert_eq!(NS_EP, u64::from(BOOT_CAPS.ns_ep));
    }

    /// `name_words` từ chối rỗng/quá 16 byte, đệm 0 đúng `bytes16`.
    #[test]
    fn ten_dong_goi_dung_bytes16() {
        let (field, len) = name_words(b"socket").expect("tên hợp lệ");
        assert_eq!(len, 6);
        assert_eq!(&field[..6], b"socket");
        assert!(field[6..].iter().all(|byte| *byte == 0));
        assert_eq!(name_words(b""), Err(NsError::BadName));
        assert_eq!(name_words(&[b'a'; NAME_MAX + 1]), Err(NsError::BadName));
        assert!(name_words(&[b'a'; NAME_MAX]).is_ok());
    }
}
