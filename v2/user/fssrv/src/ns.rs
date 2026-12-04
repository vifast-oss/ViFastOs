// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-425`** (`D2-280`) — **client `ns.vidl`** của `fssrv`/`nvmesrv`: tra `blk` qua
//! **`namesrv` thật** (tiến trình U-mode độc lập), thay `NameTable` **tạm** của `KT-423h`.
//!
//! # Vì sao là **client có wire tách được**, không phải bảng tên thứ hai
//!
//! `KT-423h` phải giữ một `NameTable` bounded **trong** `fssrv` vì ảnh chưa có tiến trình
//! `namesrv`. `KT-425` dựng tiến trình đó (`v2/user/namesrv` + `namesrv_qemu.rs`) ⇒ `fssrv`
//! không còn lý do giữ bảng: mọi thao tác đi qua `Call(NS_EP)` đúng `spec/protocols/ns.vidl`.
//! Tệp này chỉ còn **bộ chuyển**: byte dây (`vifast_idl::ns`) + ánh xạ mã trạng thái **có tên**
//! (`spec/abi.toml [error]`, tra bảng — không chép số tay) + một trait [`NsWire`] để host test
//! chạy **toàn bộ** logic mà không cần QEMU (`D2-05`: đỏ trước).
//!
//! # Fail-closed **có tên**
//!
//! | tình huống | `NsError` | mã ABI |
//! |---|---|---|
//! | `NS_EP` không có cap (namesrv vắng) | [`NsError::NoService`] | `InvalidCapability` 1 |
//! | tên sai `[a-z0-9_-]{1,16}` | [`NsError::BadName`] | `InvalidArgument` 5 |
//! | đăng ký trùng tên | [`NsError::Occupied`] | `SlotOccupied` 7 |
//! | tra tên chưa đăng ký | [`NsError::Missing`] | `SlotEmpty` 8 |
//! | bảng namesrv đầy | [`NsError::Busy`] | `Busy` 14 |
//!
//! `lookup` thành công **phải** mang cap (reply cap của `ns.vidl`); thiếu cap ⇒ `BadReply`
//! — không đoán slot, không dùng cap cũ.
//!
//! # `NS_EP = 28` là hằng bố cục boot
//!
//! `NS_EP` thuộc `BootCapLayout` (`KT-420b`), không phải hằng của dịch vụ. Chương trình U-mode
//! không link crate kernel ⇒ bản sao ở đây được `v2/tools/check-boot-abi.py` đối chiếu **từng
//! giá trị** với `proc_abi.rs` (luật 3 của checker).

use vifast_idl::ns;

/// Endpoint `namesrv` trong bố cục boot (`boot_abi = 3`, `KT-420b`/`KT-425`).
pub const NS_EP: u32 = 28;

/// Tên dịch vụ FS đăng ký với `namesrv` (`ns.vidl`: `bytes16` ⇒ tối đa [`NAME_MAX`] byte).
pub const SERVICE_NAME: &[u8] = b"fs";

/// Tên endpoint NVMe mà `nvmesrv` đăng ký (`spec/protocols/ns.vidl` `bytes16`).
pub const BLK_NAME: &[u8] = b"blk";

/// Độ dài tối đa của tên trong `ns.vidl` (`bytes16`).
pub const NAME_MAX: usize = 16;

/// Request `ns.register("fs")` — trả `(MessageInfo, MR0..MR3)` để gửi tới [`NS_EP`].
///
/// Đường sản phẩm: `Call(NS_EP, info, mr)` kèm cap `Endpoint` của `fssrv` trong send window;
/// `namesrv` giữ CPTR + badge rồi trả `u32` status. Hàm này **không** gửi gì (0 syscall) nên
/// host test kiểm được đúng byte dây.
pub fn register_request() -> (u64, [u64; 4]) {
    ns::encode_register(field(SERVICE_NAME), SERVICE_NAME.len() as u32)
}

/// Request `ns.lookup(name)` — client (`fs_qemu`, `nvmesrv`) dùng để tìm endpoint dịch vụ.
pub fn lookup_request(name: &[u8]) -> Option<(u64, [u64; 4])> {
    if !valid_name(name) {
        return None;
    }
    Some(ns::encode_lookup(field(name), name.len() as u32))
}

/// Đệm `name` vào trường nội tuyến `bytes16` (đệm 0); caller phải kiểm `valid_name` trước.
fn field(name: &[u8]) -> [u8; NAME_MAX] {
    let mut out = [0u8; NAME_MAX];
    let len = core::cmp::min(name.len(), NAME_MAX);
    out[..len].copy_from_slice(&name[..len]);
    out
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

/// Mã lỗi ABI — **tra bảng** `spec/abi.toml [error]` (sinh vào `vifast_abi::ERRORS`), `D2-11`.
const fn abi_u32(name: &str) -> u32 {
    let mut index = 0;
    while index < vifast_abi::ERRORS.len() {
        if str_eq(vifast_abi::ERRORS[index].0, name) {
            return vifast_abi::ERRORS[index].1 as u32;
        }
        index += 1;
    }
    0
}

/// So `&str` trong `const fn`.
const fn str_eq(left: &str, right: &str) -> bool {
    let (left, right) = (left.as_bytes(), right.as_bytes());
    if left.len() != right.len() {
        return false;
    }
    let mut index = 0;
    while index < left.len() {
        if left[index] != right[index] {
            return false;
        }
        index += 1;
    }
    true
}

/// Lỗi client `ns.vidl` — **có tên**, mỗi biến thể mang mã ABI gốc.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NsError {
    /// `NS_EP` không có cap (namesrv vắng) — `InvalidCapability` 1: **không** mount nửa đường.
    NoService,
    /// Tên sai `ns.vidl` — `InvalidArgument` 5.
    BadName,
    /// Tên đã đăng ký — `SlotOccupied` 7 (không ghi đè cap cũ).
    Occupied,
    /// Tên chưa đăng ký — `SlotEmpty` 8.
    Missing,
    /// Bảng namesrv đầy — `Busy` 14.
    Busy,
    /// Lỗi transport khác (mã syscall/`Call`).
    Transport(u32),
    /// Reply sai hình (label/length/thiếu cap) — fail-closed, không đoán.
    BadReply,
}

impl NsError {
    /// Tên để in evidence (`D2-102`) — **trùng** tên mã `spec/abi.toml [error]` khi có.
    pub const fn name(self) -> &'static str {
        match self {
            NsError::NoService => "InvalidCapability",
            NsError::BadName => "InvalidArgument",
            NsError::Occupied => "SlotOccupied",
            NsError::Missing => "SlotEmpty",
            NsError::Busy => "Busy",
            NsError::Transport(_) => "Transport",
            NsError::BadReply => "BadReply",
        }
    }

    /// Mã ABI gốc (`0` cho lỗi không có mã tương ứng — `Transport`/`BadReply` in kèm số).
    pub const fn code(self) -> u32 {
        match self {
            NsError::NoService => abi_u32("InvalidCapability"),
            NsError::BadName => abi_u32("InvalidArgument"),
            NsError::Occupied => abi_u32("SlotOccupied"),
            NsError::Missing => abi_u32("SlotEmpty"),
            NsError::Busy => abi_u32("Busy"),
            NsError::Transport(code) => code,
            NsError::BadReply => 0,
        }
    }
}

/// Reply thô một lời gọi `ns.vidl` — đủ cho mọi method của interface.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NsReply {
    /// `label` của `MessageInfo` (có `REPLY_BIT`).
    pub label: u32,
    /// `length` (số MR) của `MessageInfo`.
    pub length: u8,
    /// `MR0..MR3` của reply.
    pub mr: [u64; 4],
    /// CPTR cap nhận được trong reply (`lookup` thành công) — từ receive window.
    pub cap: Option<u64>,
}

/// Lỗi tầng transport của client — tách khỏi ngữ nghĩa `ns.vidl`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NsWireError {
    /// `Call` trả `InvalidCapability` (1): `NS_EP` vắng/không phải Endpoint (namesrv vắng).
    NoService,
    /// Lỗi syscall khác (mã gốc).
    Transport(u32),
    /// Reply sai hình (label/arity) — fail-closed.
    BadReply,
}

/// Tầng vận chuyển một lời gọi `ns.vidl` — **biên duy nhất** giữa client và IPC của ảnh.
///
/// `cap`: CPTR nguồn của cap `Endpoint` dịch vụ cần **trao** cho namesrv (`register`); `None`
/// cho `lookup`/`unregister`. Reply **có** cap ⇒ `NsReply.cap = Some(cptr)`.
pub trait NsWire {
    /// `Call(NS_EP, raw_info, mr)`; `cap = Some(cptr)` ⇒ `set_send_caps([cptr])` trước khi gửi.
    fn call(
        &mut self,
        raw_info: u64,
        mr: [u64; 4],
        cap: Option<u64>,
    ) -> Result<NsReply, NsWireError>;
}

/// Client `ns.vidl` — thuần logic trên [`NsWire`], host-test được toàn bộ.
pub struct NsClient<W: NsWire> {
    wire: W,
}

impl<W: NsWire> NsClient<W> {
    /// Bọc một transport.
    pub const fn new(wire: W) -> Self {
        Self { wire }
    }

    /// Transport bên dưới (evidence/đổi trần).
    pub fn wire(&self) -> &W {
        &self.wire
    }

    /// Transport bên dưới (ghi).
    pub fn wire_mut(&mut self) -> &mut W {
        &mut self.wire
    }

    /// `register(name, cap)`; `cap` = CPTR cap `Endpoint` của dịch vụ trong cspace **của ảnh**.
    pub fn register(&mut self, name: &[u8], cap: u64) -> Result<(), NsError> {
        if !valid_name(name) {
            return Err(NsError::BadName);
        }
        let (raw, mr) = ns::encode_register(field(name), name.len() as u32);
        let reply = self.wire.call(raw, mr, Some(cap)).map_err(wire_error)?;
        let status = ns::decode_register_reply(reply.label, reply.length, &reply.mr)
            .ok_or(NsError::BadReply)?;
        status_result(status)
    }

    /// `lookup(name)` → CPTR cap `Endpoint` **đã cài** vào receive window của ảnh gọi.
    ///
    /// Hợp đồng `ns.vidl`: `lookup` **thành công phải** mang cap ⇒ thiếu cap là
    /// [`NsError::BadReply`] (fail-closed, không đoán slot). Client đã **có** cap dịch vụ từ
    /// đường khác (ảnh này: rig `proc_nvme::publish`) dùng [`NsClient::lookup_cap`].
    pub fn lookup(&mut self, name: &[u8]) -> Result<u64, NsError> {
        self.lookup_cap(name)?.ok_or(NsError::BadReply)
    }

    /// Như [`NsClient::lookup`] nhưng trả `Ok(None)` khi `namesrv` xác nhận tên **mà** tầng IPC
    /// không cài cap vào reply (ca **không** có cap thật).
    ///
    /// # `D2-290` — cap thật là đường chính
    ///
    /// `D2-290` sửa ngữ nghĩa chuyển cap: cap cài sang receiver **giữ đúng quyền cap nguồn**
    /// (kể cả `RIGHT_GRANT`) — trước đó bị lọc mất `RIGHT_GRANT` nên `namesrv` U-mode **không
    /// thể** chuyển tiếp cap dịch vụ nhận từ `register` (cài thất bại mềm, `MessageInfo.caps`
    /// của reply = 0). Nay reply `lookup` mang **cap thật** (`MessageInfo.caps = 1`) và caller
    /// dùng đúng cap đó (`docs/k1c-ipc-semantics.md` §10).
    ///
    /// `Ok(None)` chỉ còn là **ca lùi có tên**: `namesrv` sống, status `OK`, nhưng reply không
    /// kèm cap (vd bảng tên giữ CPTR đã chết). Caller được phép dùng cap **rig** của **chính nó**
    /// — ảnh `product-all`: `proc_nvme::publish` cấp cùng object `Endpoint` cho `fs_qemu` lẫn
    /// `nvmesrv` — nhưng **phải in lý do** (`# fs: ns lookup cap=none fallback=rig`), không đoán ô.
    pub fn lookup_cap(&mut self, name: &[u8]) -> Result<Option<u64>, NsError> {
        if !valid_name(name) {
            return Err(NsError::BadName);
        }
        let (raw, mr) = ns::encode_lookup(field(name), name.len() as u32);
        let reply = self.wire.call(raw, mr, None).map_err(wire_error)?;
        let status = ns::decode_lookup_reply(reply.label, reply.length, &reply.mr)
            .ok_or(NsError::BadReply)?;
        if status != 0 {
            return Err(status_error(status).unwrap_or(NsError::BadReply));
        }
        Ok(reply.cap)
    }

    /// `unregister(name)` — idempotent theo nghĩa trả `SlotEmpty` nếu chưa có.
    pub fn unregister(&mut self, name: &[u8]) -> Result<(), NsError> {
        if !valid_name(name) {
            return Err(NsError::BadName);
        }
        let (raw, mr) = ns::encode_unregister(field(name), name.len() as u32);
        let reply = self.wire.call(raw, mr, None).map_err(wire_error)?;
        let status = ns::decode_unregister_reply(reply.label, reply.length, &reply.mr)
            .ok_or(NsError::BadReply)?;
        status_result(status)
    }

    /// Đăng ký tên `blk` (endpoint của `nvmesrv`).
    pub fn register_blk(&mut self, cap: u64) -> Result<(), NsError> {
        self.register(BLK_NAME, cap)
    }

    /// Tra tên `blk` — trả CPTR cap `Endpoint` cài trong receive window của ảnh gọi.
    pub fn lookup_blk(&mut self) -> Result<u64, NsError> {
        self.lookup(BLK_NAME)
    }
}

/// `Result<u32, NsWireError>` → `Result<(), NsError>` theo mã trạng thái `ns.vidl`.
fn status_result(status: u32) -> Result<(), NsError> {
    match status {
        0 => Ok(()),
        other => Err(status_error(other).unwrap_or(NsError::BadReply)),
    }
}

/// Mã trạng thái `ns.vidl` → [`NsError`] **có tên**; `None` ⇔ mã lạ (fail-closed ở caller).
fn status_error(status: u32) -> Option<NsError> {
    if status == abi_u32("InvalidArgument") {
        Some(NsError::BadName)
    } else if status == abi_u32("SlotOccupied") {
        Some(NsError::Occupied)
    } else if status == abi_u32("SlotEmpty") {
        Some(NsError::Missing)
    } else if status == abi_u32("Busy") {
        Some(NsError::Busy)
    } else if status == abi_u32("InvalidCapability") {
        Some(NsError::NoService)
    } else {
        None
    }
}

/// Lỗi transport của wire → [`NsError`] (giữ mã gốc khi có).
fn wire_error(error: NsWireError) -> NsError {
    match error {
        NsWireError::NoService => NsError::NoService,
        NsWireError::Transport(code) => NsError::Transport(code),
        NsWireError::BadReply => NsError::BadReply,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use vifast_namesrv::{status, NameService};

    /// Wire **giả** chạy đúng `NameService` của `vifast-namesrv` (một nguồn ngữ nghĩa
    /// `ns.vidl`) — mô phỏng namesrv mà **không** cần QEMU. CPTR đăng ký chính là "slot" mà
    /// `NameService` ghi lại, nên reply `lookup` cài đúng cap đó (đúng hợp đồng reply cap).
    struct FakeNs {
        service: NameService,
        calls: u32,
        absent: bool,
    }

    impl FakeNs {
        fn new() -> Self {
            Self {
                service: NameService::new(),
                calls: 0,
                absent: false,
            }
        }
    }

    impl NsWire for FakeNs {
        fn call(
            &mut self,
            raw_info: u64,
            mr: [u64; 4],
            cap: Option<u64>,
        ) -> Result<NsReply, NsWireError> {
            self.calls += 1;
            if self.absent {
                return Err(NsWireError::NoService);
            }
            let label = (raw_info & u64::from(ns::LABEL_MASK)) as u32;
            let length = ((raw_info >> u64::from(ns::INFO_LENGTH_SHIFT)) & 0x7F) as u8;
            let request = ns::decode(label, length, &mr).ok_or(NsWireError::BadReply)?;
            match request {
                ns::Request::Register { name, len } => {
                    let status = match cap {
                        Some(slot) => self.service.register(&name[..len as usize], slot as u32),
                        None => status::INVALID_CAP,
                    };
                    let (info, words) = ns::encode_register_reply(status);
                    Ok(NsReply {
                        label: (info & u64::from(ns::LABEL_MASK)) as u32,
                        length: ((info >> u64::from(ns::INFO_LENGTH_SHIFT)) & 0x7F) as u8,
                        mr: words,
                        cap: None,
                    })
                }
                ns::Request::Lookup { name, len } => {
                    match self.service.lookup(&name[..len as usize]) {
                        Ok(slot) => {
                            let (info, words) = ns::encode_lookup_reply(status::OK);
                            Ok(NsReply {
                                label: (info & u64::from(ns::LABEL_MASK)) as u32,
                                length: ((info >> u64::from(ns::INFO_LENGTH_SHIFT)) & 0x7F) as u8,
                                mr: words,
                                cap: Some(u64::from(slot)),
                            })
                        }
                        Err(code) => {
                            let (info, words) = ns::encode_lookup_reply(code);
                            Ok(NsReply {
                                label: (info & u64::from(ns::LABEL_MASK)) as u32,
                                length: ((info >> u64::from(ns::INFO_LENGTH_SHIFT)) & 0x7F) as u8,
                                mr: words,
                                cap: None,
                            })
                        }
                    }
                }
                ns::Request::Unregister { name, len } => {
                    let status = self.service.unregister(&name[..len as usize]);
                    let (info, words) = ns::encode_unregister_reply(status);
                    Ok(NsReply {
                        label: (info & u64::from(ns::LABEL_MASK)) as u32,
                        length: ((info >> u64::from(ns::INFO_LENGTH_SHIFT)) & 0x7F) as u8,
                        mr: words,
                        cap: None,
                    })
                }
            }
        }
    }

    /// Đăng ký `blk` (cap 46) → tra ra **đúng** cap trong receive window; trùng ⇒ `SlotOccupied`
    /// **có tên**; `unregister` rồi tra lại ⇒ `SlotEmpty` **có tên** (đúng `ns.vidl`).
    #[test]
    fn dang_ky_tra_cuu_va_ca_am_co_ten() {
        let mut client = NsClient::new(FakeNs::new());
        assert_eq!(client.lookup_blk(), Err(NsError::Missing));
        assert_eq!(client.register_blk(46), Ok(()));
        assert_eq!(client.lookup_blk(), Ok(46));
        assert_eq!(client.register_blk(47), Err(NsError::Occupied));
        assert_eq!(client.lookup_blk(), Ok(46), "cap cũ phải giữ nguyên");
        assert_eq!(client.unregister(BLK_NAME), Ok(()));
        assert_eq!(client.lookup_blk(), Err(NsError::Missing));
        assert_eq!(client.unregister(BLK_NAME), Err(NsError::Missing));
        assert_eq!(client.register(b"HOA", 1), Err(NsError::BadName));
        assert_eq!(client.lookup(b""), Err(NsError::BadName));
        // Mã in ra trùng bảng `spec/abi.toml [error]`.
        assert_eq!(NsError::Missing.code(), abi_u32("SlotEmpty"));
        assert_eq!(NsError::Occupied.code(), abi_u32("SlotOccupied"));
        assert_eq!(NsError::BadName.code(), abi_u32("InvalidArgument"));
        assert_eq!(NsError::NoService.code(), abi_u32("InvalidCapability"));
        assert_eq!(NsError::Busy.code(), abi_u32("Busy"));
        assert_eq!(NsError::Busy.name(), "Busy");
    }

    /// **Namesrv vắng** (`NS_EP` không có cap) ⇒ `NoService` **có tên** ngay, không mount nửa
    /// đường; không lần gọi nào chạm bảng.
    #[test]
    fn namesrv_vang_fail_closed_co_ten() {
        let mut ns = FakeNs::new();
        ns.absent = true;
        let mut client = NsClient::new(ns);
        assert_eq!(client.lookup_blk(), Err(NsError::NoService));
        assert_eq!(client.register_blk(46), Err(NsError::NoService));
        assert_eq!(NsError::NoService.name(), "InvalidCapability");
        assert_eq!(NsError::NoService.code(), 1);
    }

    /// Reply thiếu cap cho `lookup` thành công ⇒ `BadReply` (không đoán slot/không dùng cap cũ).
    #[test]
    fn lookup_thieu_cap_la_bad_reply() {
        struct Wire;
        impl NsWire for Wire {
            fn call(
                &mut self,
                _raw_info: u64,
                _mr: [u64; 4],
                _cap: Option<u64>,
            ) -> Result<NsReply, NsWireError> {
                let (info, words) = ns::encode_lookup_reply(0);
                Ok(NsReply {
                    label: (info & u64::from(ns::LABEL_MASK)) as u32,
                    length: 1,
                    mr: words,
                    cap: None,
                })
            }
        }
        let mut client = NsClient::new(Wire);
        assert_eq!(client.lookup_blk(), Err(NsError::BadReply));
    }

    /// **`D2-290`** — reply `OK` **không** cap (ca lùi: namesrv không có cap thật để trả):
    /// `lookup` strict vẫn `BadReply` — **không** nới hợp đồng `ns.vidl` — còn
    /// [`NsClient::lookup_cap`] trả `Ok(None)` để caller fallback cap rig **của chính nó** và in
    /// lý do; không đoán slot, không bịa cap.
    #[test]
    fn lookup_ok_khong_cap_thi_lookup_cap_tra_none() {
        struct Wire;
        impl NsWire for Wire {
            fn call(
                &mut self,
                _raw_info: u64,
                _mr: [u64; 4],
                _cap: Option<u64>,
            ) -> Result<NsReply, NsWireError> {
                let (info, words) = ns::encode_lookup_reply(0);
                Ok(NsReply {
                    label: (info & u64::from(ns::LABEL_MASK)) as u32,
                    length: 1,
                    mr: words,
                    cap: None,
                })
            }
        }
        let mut client = NsClient::new(Wire);
        assert_eq!(client.lookup_cap(BLK_NAME), Ok(None));
        assert_eq!(client.lookup(BLK_NAME), Err(NsError::BadReply));
    }

    /// Request đăng ký phải decode lại được thành **đúng** `ns.Request::Register` với tên `fs`,
    /// `label = METHOD_REGISTER`, `caps = 1`, `length = 3` (bytes16 = 2 word + len).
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
