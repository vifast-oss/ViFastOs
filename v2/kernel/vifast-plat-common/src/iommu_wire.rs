// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-419d`** (`D2-269`/`D2-271`/`D2-274`) — codec **thuần** của virtio-iommu 1.0 + hình
//! virtqueue split, chạy được trên host.
//!
//! # Vì sao ở `vifast-plat-common` (không `vifast-virtio`, không `virtio_*`)
//!
//! `D2-271` mục 4 chốt: codec IOMMU thuộc tầng **MMU/platform** (như PLIC/GIC/IOAPIC), nằm ở
//! crate **an toàn** dùng chung 3 arch. Tên tệp `iommu_wire.rs` **không** khớp mẫu driver
//! `virtio_*` của ratchet B1.1, nên `KT-423f` vẫn đạt `grep -rn "vifast-virtio" v2/kernel/*/Cargo.toml
//! = 0` mà không mâu thuẫn với `KT-419d`. Crate này `#![forbid(unsafe_code)]` ⇒ mọi byte ở đây
//! được **mã hoá/giải mã** qua slice an toàn, test trên host (không cần QEMU).
//!
//! # Dây (wire) — nguồn: Linux UAPI `include/uapi/linux/virtio_iommu.h` (v0.12) + Virtio 1.0
//!
//! ```text
//! struct virtio_iommu_req_head { u8 type; u8 reserved; u16 len; }   // 4 B — xem ghi chú
//! struct virtio_iommu_req_tail { u8 status; u8 reserved[3]; }      // 4 B
//! ```
//!
//! Ghi chú **quan trọng**: spec gốc để `reserved[3]` (3 byte 0). Hợp đồng nội bộ `KT-419d` chốt
//! head mang thêm `len` 16-bit little-endian ở byte 2..4 (tổng **độ dài cả request, gồm tail**)
//! để codec tự kiểm độ dài **trước khi** gửi — QEMU/`virtio-iommu` chỉ đọc `type` ở byte 0 và
//! **bỏ qua** 3 byte reserved (đã đối chiếu `hw/virtio/virtio-iommu.c:1059`), nên trường `len`
//! không đổi hành vi thiết bị mà vẫn cho phép **lỗi đóng** khi decode.
//!
//! Kích thước request (little-endian, mọi trường theo đúng UAPI):
//!
//! | Type | Tên | Tổng | Payload sau head |
//! |---|---:|---:|---|
//! | `0x01` | `ATTACH` | 24 | `domain u32`, `endpoint u32`, `flags u32`, 4 B đệm, tail |
//! | `0x02` | `DETACH` | 24 | `domain u32`, `endpoint u32`, 8 B đệm, tail |
//! | `0x03` | `MAP` | 40 | `domain u32`, `virt_start u64`, `virt_end u64`, `phys_start u64`, `flags u32`, tail |
//! | `0x04` | `UNMAP` | 32 | `domain u32`, `virt_start u64`, `virt_end u64`, 4 B đệm, tail |
//! | `0x09` | `REPORT_FAULT` | 24 | `endpoint u32`, `flags u32`, `address u64`, tail |
//!
//! # Hình virtqueue split (Virtio 1.0 §2.6)
//!
//! Descriptor 16 B (`addr u64`, `len u32`, `flags u16`, `next u16`); avail = `flags u16` +
//! `idx u16` + `ring[u16; size]`; used = `flags u16` + `idx u16` + `ring[{id u32, len u32}; size]`.
//! Mọi helper nhận `&mut [u8]` **an toàn** và trả `false` thay vì panic khi hình sai — glue
//! `plat-*/src/iommu.rs` chỉ còn phần MMIO.

/// Vendor PCI của mọi thiết bị virtio (`0x1af4`) — dùng cho probe ECAM.
pub const VIRTIO_PCI_VENDOR: u16 = 0x1af4;
/// Device id PCI của **virtio-iommu** hiện đại (type 23 ⇒ `0x1040 + 23`).
pub const VIRTIO_IOMMU_PCI_DEVICE: u16 = 0x1057;
/// `VIRTIO_F_ACCESS_PLATFORM` (bit **33**) — thiết bị **sau** IOMMU phải đàm phán bit này
/// (`VIRTIO_IOMMU_F_...` không liên quan; đây là feature transport, trang 1 bit 1).
pub const VIRTIO_F_ACCESS_PLATFORM: u32 = 33;

/// Request type `ATTACH` (`D2-274` Q3: 1 `IOSpace` ↔ 1 BDF).
pub const T_ATTACH: u8 = 0x01;
/// Request type `DETACH`.
pub const T_DETACH: u8 = 0x02;
/// Request type `MAP`.
pub const T_MAP: u8 = 0x03;
/// Request type `UNMAP`.
pub const T_UNMAP: u8 = 0x04;
/// **Event** `REPORT_FAULT` — hợp đồng nội bộ `KT-419d` (spec gọi là *fault event*, không phải
/// request): dùng làm opcode khi log/đối chiếu, **không bao giờ** gửi vào request virtqueue.
pub const T_REPORT_FAULT: u8 = 0x09;

/// Tail status `OK`.
pub const S_OK: u8 = 0x00;
/// Tail status `IOERR`.
pub const S_IOERR: u8 = 0x01;
/// Tail status `UNSUPP`.
pub const S_UNSUPP: u8 = 0x02;
/// Tail status `DEVERR`.
pub const S_DEVERR: u8 = 0x03;
/// Tail status `INVAL`.
pub const S_INVAL: u8 = 0x04;
/// Tail status `RANGE`.
pub const S_RANGE: u8 = 0x05;
/// Tail status `NOENT`.
pub const S_NOENT: u8 = 0x06;
/// Tail status `FAULT`.
pub const S_FAULT: u8 = 0x07;
/// Tail status `NOMEM`.
pub const S_NOMEM: u8 = 0x08;

/// `MAP` flags: đọc.
pub const MAP_F_READ: u32 = 1 << 0;
/// `MAP` flags: ghi.
pub const MAP_F_WRITE: u32 = 1 << 1;
/// `MAP` flags: MMIO (không cache).
pub const MAP_F_MMIO: u32 = 1 << 2;

/// Fault reason `UNKNOWN` (endpoint không tồn tại).
pub const FAULT_R_UNKNOWN: u8 = 0;
/// Fault reason `DOMAIN` (endpoint chưa `ATTACH`).
pub const FAULT_R_DOMAIN: u8 = 1;
/// Fault reason `MAPPING` (không có mapping / sai quyền) — hiển thị nội bộ `UNMAPPED`.
pub const FAULT_R_MAPPING: u8 = 2;
/// Fault flag `READ`.
pub const FAULT_F_READ: u32 = 1 << 0;
/// Fault flag `WRITE`.
pub const FAULT_F_WRITE: u32 = 1 << 1;
/// Fault flag `EXEC`.
pub const FAULT_F_EXEC: u32 = 1 << 2;
/// Fault flag `ADDRESS` (trường `address` hợp lệ).
pub const FAULT_F_ADDRESS: u32 = 1 << 8;

/// Mã ABI `NotMapped` (11) — fault của thiết bị chiếu về đây (TAP `abi=NotMapped(11)`).
pub const ABI_NOT_MAPPED: u64 = 11;
/// Mã ABI `NotSupported` (18) — fail-closed khi không có IOMMU/không dịch được reason.
pub const ABI_NOT_SUPPORTED: u64 = 18;
/// Mã ABI `AlreadyMapped` (10) — `MAP` chồng dải (thiết bị trả `INVAL`).
pub const ABI_ALREADY_MAPPED: u64 = 10;

/// Cỡ head request (4 B).
pub const HEAD_BYTES: usize = 4;
/// Cỡ tail request/response (4 B).
pub const TAIL_BYTES: usize = 4;
/// Request lớn nhất (`MAP` 40 B) — trần buffer encode.
pub const MAX_REQ_BYTES: usize = 40;
/// Fault event `struct virtio_iommu_fault` = 24 B.
pub const FAULT_EVENT_BYTES: usize = 24;

/// Lỗi codec — **luôn đóng** (không đoán): decode thất bại ⇒ không có request nào được gửi.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WireError {
    /// Buffer ngắn hơn hình tối thiểu.
    Truncated,
    /// `len` trong head khác độ dài buffer/độ dài chuẩn của type.
    BadLength,
    /// `reserved` khác 0 hoặc byte đệm khác 0.
    BadReserved,
    /// Type lạ (chưa có trong codec).
    UnknownType,
    /// Tail status ngoài `0..=8`.
    BadStatus,
    /// Buffer dài hơn request (dữ liệu thừa) — không im lặng cắt.
    Trailing,
}

/// Head request đã giải mã.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReqHead {
    /// Loại request.
    pub ty: u8,
    /// Byte reserved (phải 0).
    pub reserved: u8,
    /// Tổng độ dài cả request **gồm tail** (hợp đồng `KT-419d`, xem đầu tệp).
    pub len: u16,
}

impl ReqHead {
    /// Giải mã head từ ít nhất [`HEAD_BYTES`] byte.
    pub fn parse(buf: &[u8]) -> Result<Self, WireError> {
        if buf.len() < HEAD_BYTES {
            return Err(WireError::Truncated);
        }
        Ok(Self {
            ty: buf[0],
            reserved: buf[1],
            len: u16::from_le_bytes([buf[2], buf[3]]),
        })
    }

    /// Ghi head vào `out[0..4]`.
    pub fn write(self, out: &mut [u8]) -> Result<(), WireError> {
        if out.len() < HEAD_BYTES {
            return Err(WireError::Truncated);
        }
        out[0] = self.ty;
        out[1] = self.reserved;
        let bytes = self.len.to_le_bytes();
        out[2] = bytes[0];
        out[3] = bytes[1];
        Ok(())
    }
}

/// Một request virtio-iommu (encode phía driver, decode phía test/đối chiếu).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Req {
    /// `ATTACH(domain, endpoint)` — endpoint là BDF nén `(bus<<8)|(dev<<3)|func`.
    Attach {
        /// Domain ID (glue cấp).
        domain: u32,
        /// BDF nén `u16` mở rộng `u32`.
        endpoint: u32,
        /// `VIRTIO_IOMMU_ATTACH_F_BYPASS` (luôn 0 với `KT-419d`).
        flags: u32,
    },
    /// `DETACH(domain, endpoint)`.
    Detach {
        /// Domain ID.
        domain: u32,
        /// BDF nén.
        endpoint: u32,
    },
    /// `MAP(domain, [virt_start, virt_end], phys_start, flags)` — `virt_end` **bao gồm**.
    Map {
        /// Domain ID.
        domain: u32,
        /// IOVA đầu (căn `1 << size_bits`).
        virt_start: u64,
        /// IOVA cuối, **bao gồm** (`virt_start + len - 1`).
        virt_end: u64,
        /// PA đầu.
        phys_start: u64,
        /// `MAP_F_*`.
        flags: u32,
    },
    /// `UNMAP(domain, [virt_start, virt_end])`.
    Unmap {
        /// Domain ID.
        domain: u32,
        /// IOVA đầu.
        virt_start: u64,
        /// IOVA cuối, **bao gồm**.
        virt_end: u64,
    },
    /// **Event** fault (không gửi) — chỉ để đối chiếu một chiều.
    ReportFault {
        /// BDF nén.
        endpoint: u32,
        /// `FAULT_F_*`.
        flags: u32,
        /// Địa chỉ gây lỗi.
        address: u64,
    },
}

impl Req {
    /// Tổng độ dài request (gồm head + tail).
    pub(crate) const fn wire_len(self) -> usize {
        match self {
            Req::Attach { .. } | Req::Detach { .. } | Req::ReportFault { .. } => 24,
            Req::Map { .. } => 40,
            Req::Unmap { .. } => 32,
        }
    }

    /// Loại request.
    pub const fn ty(self) -> u8 {
        match self {
            Req::Attach { .. } => T_ATTACH,
            Req::Detach { .. } => T_DETACH,
            Req::Map { .. } => T_MAP,
            Req::Unmap { .. } => T_UNMAP,
            Req::ReportFault { .. } => T_REPORT_FAULT,
        }
    }

    /// Mã hoá vào `out` (phải đủ [`Self::wire_len`]); trả số byte đã ghi.
    ///
    /// Ghi **cả tail** với `status = 0`: vùng device-writable của tail do thiết bị ghi đè, còn
    /// phần đầu request là device-readable nên byte tail bị bỏ qua — ghi 0 cho đệm tất định.
    pub fn encode(self, out: &mut [u8]) -> Result<usize, WireError> {
        let len = self.wire_len();
        if out.len() < len {
            return Err(WireError::Truncated);
        }
        for byte in out[..len].iter_mut() {
            *byte = 0;
        }
        ReqHead {
            ty: self.ty(),
            reserved: 0,
            len: len as u16,
        }
        .write(out)?;
        match self {
            Req::Attach {
                domain,
                endpoint,
                flags,
            } => {
                out[4..8].copy_from_slice(&domain.to_le_bytes());
                out[8..12].copy_from_slice(&endpoint.to_le_bytes());
                out[12..16].copy_from_slice(&flags.to_le_bytes());
                // 16..20 đệm 0 (đã zero), tail 20..24.
            }
            Req::Detach { domain, endpoint } => {
                out[4..8].copy_from_slice(&domain.to_le_bytes());
                out[8..12].copy_from_slice(&endpoint.to_le_bytes());
                // 12..20 đệm 0 (đã zero), tail 20..24.
            }
            Req::Map {
                domain,
                virt_start,
                virt_end,
                phys_start,
                flags,
            } => {
                out[4..8].copy_from_slice(&domain.to_le_bytes());
                out[8..16].copy_from_slice(&virt_start.to_le_bytes());
                out[16..24].copy_from_slice(&virt_end.to_le_bytes());
                out[24..32].copy_from_slice(&phys_start.to_le_bytes());
                out[32..36].copy_from_slice(&flags.to_le_bytes());
                // tail 36..40.
            }
            Req::Unmap {
                domain,
                virt_start,
                virt_end,
            } => {
                out[4..8].copy_from_slice(&domain.to_le_bytes());
                out[8..16].copy_from_slice(&virt_start.to_le_bytes());
                out[16..24].copy_from_slice(&virt_end.to_le_bytes());
                // 24..28 đệm 0, tail 28..32.
            }
            Req::ReportFault {
                endpoint,
                flags,
                address,
            } => {
                out[4..8].copy_from_slice(&endpoint.to_le_bytes());
                out[8..12].copy_from_slice(&flags.to_le_bytes());
                out[12..20].copy_from_slice(&address.to_le_bytes());
                // tail 20..24.
            }
        }
        Ok(len)
    }

    /// Giải mã **đúng** một request từ buffer; đòi `len` khớp, reserved/đệm bằng 0, tail tồn tại
    /// và `status == 0` (tail của request gửi đi luôn 0).
    pub fn decode(buf: &[u8]) -> Result<Self, WireError> {
        let head = ReqHead::parse(buf)?;
        let want = match head.ty {
            T_ATTACH | T_DETACH | T_REPORT_FAULT => 24usize,
            T_MAP => 40,
            T_UNMAP => 32,
            _ => return Err(WireError::UnknownType),
        };
        if buf.len() < want {
            return Err(WireError::Truncated);
        }
        if buf.len() > want {
            return Err(WireError::Trailing);
        }
        if usize::from(head.len) != want {
            return Err(WireError::BadLength);
        }
        if head.reserved != 0 {
            return Err(WireError::BadReserved);
        }
        let tail = &buf[want - TAIL_BYTES..];
        if tail[0] != 0 || tail[1] != 0 || tail[2] != 0 || tail[3] != 0 {
            return Err(WireError::BadReserved);
        }
        let req = match head.ty {
            T_ATTACH => {
                let domain = u32::from_le_bytes(read4(buf, 4));
                let endpoint = u32::from_le_bytes(read4(buf, 8));
                let flags = u32::from_le_bytes(read4(buf, 12));
                if read4(buf, 16) != [0; 4] {
                    return Err(WireError::BadReserved);
                }
                Req::Attach {
                    domain,
                    endpoint,
                    flags,
                }
            }
            T_DETACH => {
                let domain = u32::from_le_bytes(read4(buf, 4));
                let endpoint = u32::from_le_bytes(read4(buf, 8));
                if read8(buf, 12) != [0; 8] {
                    return Err(WireError::BadReserved);
                }
                Req::Detach { domain, endpoint }
            }
            T_MAP => Req::Map {
                domain: u32::from_le_bytes(read4(buf, 4)),
                virt_start: u64::from_le_bytes(read8(buf, 8)),
                virt_end: u64::from_le_bytes(read8(buf, 16)),
                phys_start: u64::from_le_bytes(read8(buf, 24)),
                flags: u32::from_le_bytes(read4(buf, 32)),
            },
            T_UNMAP => {
                if read4(buf, 24) != [0; 4] {
                    return Err(WireError::BadReserved);
                }
                Req::Unmap {
                    domain: u32::from_le_bytes(read4(buf, 4)),
                    virt_start: u64::from_le_bytes(read8(buf, 8)),
                    virt_end: u64::from_le_bytes(read8(buf, 16)),
                }
            }
            T_REPORT_FAULT => Req::ReportFault {
                endpoint: u32::from_le_bytes(read4(buf, 4)),
                flags: u32::from_le_bytes(read4(buf, 8)),
                address: u64::from_le_bytes(read8(buf, 12)),
            },
            _ => return Err(WireError::UnknownType),
        };
        Ok(req)
    }
}

fn read4(buf: &[u8], at: usize) -> [u8; 4] {
    let mut out = [0u8; 4];
    out.copy_from_slice(&buf[at..at + 4]);
    out
}

fn read8(buf: &[u8], at: usize) -> [u8; 8] {
    let mut out = [0u8; 8];
    out.copy_from_slice(&buf[at..at + 8]);
    out
}

/// Tail status của **một completion** (4 B cuối vùng device-writable do glue đọc).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReqTail(pub u8);

impl ReqTail {
    /// Đọc tail từ 4 byte (`status` + 3 đệm). Đệm **không** được kiểm để chịu thiết bị chỉ ghi
    /// status (QEMU ghi cả 4 byte).
    pub fn parse(buf: &[u8]) -> Result<Self, WireError> {
        if buf.len() < TAIL_BYTES {
            return Err(WireError::Truncated);
        }
        if buf[0] > S_NOMEM {
            return Err(WireError::BadStatus);
        }
        Ok(Self(buf[0]))
    }

    /// `true` ⇔ `OK`.
    pub const fn ok(self) -> bool {
        self.0 == S_OK
    }

    /// Mã ABI **có trong** `errors` của 4 chữ ký (`KT-419b`): `MAP`/`UNMAP` lỗi thiết bị chiếu về
    /// `AlreadyMapped` (chồng dải) hoặc `NotMapped`; còn lại `NotSupported` (fail-closed, không rò
    /// mã lạ ra ABI).
    pub const fn abi_code(self) -> u64 {
        match self.0 {
            S_OK => 0,
            S_INVAL => ABI_ALREADY_MAPPED,
            S_NOENT | S_RANGE | S_FAULT => ABI_NOT_MAPPED,
            _ => ABI_NOT_SUPPORTED,
        }
    }
}

/// Fault reason đã chuẩn hoá (tên hiển thị khớp TAP `reason=UNMAPPED`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FaultReason {
    /// Endpoint không tồn tại.
    Unknown,
    /// Endpoint chưa `ATTACH` (domain chưa tồn tại).
    Domain,
    /// Không có mapping / sai quyền — tên nội bộ `UNMAPPED`.
    Mapping,
}

impl FaultReason {
    /// Phân loại reason thô; reason lạ ⇒ `None` (fail-closed, không đoán).
    pub const fn from_u8(raw: u8) -> Option<Self> {
        match raw {
            FAULT_R_UNKNOWN => Some(Self::Unknown),
            FAULT_R_DOMAIN => Some(Self::Domain),
            FAULT_R_MAPPING => Some(Self::Mapping),
            _ => None,
        }
    }

    /// Tên hiển thị cho evidence (`# iommu: fault reason=…`).
    pub const fn name(self) -> &'static str {
        match self {
            FaultReason::Unknown => "UNKNOWN",
            FaultReason::Domain => "DOMAIN",
            FaultReason::Mapping => "UNMAPPED",
        }
    }

    /// Mã ABI chiếu về: mọi reason **đều** là "không dịch được địa chỉ" ⇒ `NotMapped` (11); reason
    /// lạ do caller quyết `NotSupported` 18 (xem [`FaultEvent::abi_code`]).
    pub const fn abi_code(self) -> u64 {
        ABI_NOT_MAPPED
    }
}

/// Một event fault (`struct virtio_iommu_fault`, 24 B) đọc từ **event virtqueue**.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FaultEvent {
    /// Reason thô (0/1/2).
    pub reason: u8,
    /// `FAULT_F_*`.
    pub flags: u32,
    /// BDF nén của endpoint gây lỗi.
    pub endpoint: u32,
    /// Địa chỉ gây lỗi (hợp lệ khi `flags & FAULT_F_ADDRESS != 0`).
    pub address: u64,
}

impl FaultEvent {
    /// Giải mã **đúng 24 B**; reason lạ vẫn đọc được (caller tự quyết fail-closed).
    pub fn decode(buf: &[u8]) -> Result<Self, WireError> {
        if buf.len() < FAULT_EVENT_BYTES {
            return Err(WireError::Truncated);
        }
        if buf.len() > FAULT_EVENT_BYTES {
            return Err(WireError::Trailing);
        }
        let reason = buf[0];
        if buf[1] != 0 || buf[2] != 0 || buf[3] != 0 {
            return Err(WireError::BadReserved);
        }
        let flags = u32::from_le_bytes(read4(buf, 4));
        let endpoint = u32::from_le_bytes(read4(buf, 8));
        let address = u64::from_le_bytes(read8(buf, 16));
        Ok(Self {
            reason,
            flags,
            endpoint,
            address,
        })
    }

    /// Reason đã chuẩn hoá (`None` = lạ ⇒ fail-closed `NotSupported` 18).
    pub(crate) const fn canonical_reason(self) -> Option<FaultReason> {
        FaultReason::from_u8(self.reason)
    }

    /// Mã ABI để log/chiếu (`abi=NotMapped(11)` cho mọi reason chuẩn hoá được).
    pub const fn abi_code(self) -> u64 {
        match self.canonical_reason() {
            Some(reason) => reason.abi_code(),
            None => ABI_NOT_SUPPORTED,
        }
    }

    /// Tên reason (`UNKNOWN`/`DOMAIN`/`UNMAPPED`; lạ ⇒ `?`).
    pub const fn reason_name(self) -> &'static str {
        match self.canonical_reason() {
            Some(reason) => reason.name(),
            None => "?",
        }
    }

    /// `true` ⇔ địa chỉ trong event hợp lệ (`FAULT_F_ADDRESS`).
    pub const fn address_valid(self) -> bool {
        self.flags & FAULT_F_ADDRESS != 0
    }
}

// ---------------------------------------------------------------------------------------------
// Hình virtqueue split — helper an toàn cho glue (glue chỉ còn MMIO + PCI).
// ---------------------------------------------------------------------------------------------

/// Cỡ một descriptor (`addr u64`, `len u32`, `flags u16`, `next u16`).
pub const DESC_BYTES: usize = 16;
/// Cỡ header avail (`flags u16`, `idx u16`).
pub const AVAIL_HEADER_BYTES: usize = 4;
/// Cỡ header used (`flags u16`, `idx u16`) — **4 B**: `struct vring_used` chỉ có 2+2 rồi tới
/// `ring[]` (Virtio 1.0 §2.6.7); đệm 2 B của avail **không** lặp lại ở used.
pub const USED_HEADER_BYTES: usize = 4;
/// Cỡ một phần tử used (`id u32`, `len u32`).
pub const USED_ELEM_BYTES: usize = 8;
/// Cờ descriptor `NEXT`.
pub const DESC_F_NEXT: u16 = 1 << 0;
/// Cờ descriptor `WRITE` (thiết bị ghi vào bộ nhớ).
pub const DESC_F_WRITE: u16 = 1 << 1;

/// Hình một split virtqueue nằm gọn trong **một** vùng đệm (desc | avail | used, căn lề spec).
///
/// Dùng `VqLayout::new(size)` với `size` luỹ thừa 2 trong `2..=256`; `None` ⇔ cỡ sai (fail-closed,
/// không panic).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VqLayout {
    /// Số descriptor.
    pub size: u16,
    /// Offset bảng descriptor.
    pub desc_off: usize,
    /// Offset avail ring.
    pub avail_off: usize,
    /// Offset used ring (căn 4).
    pub used_off: usize,
    /// Tổng số byte cần.
    pub total: usize,
}

impl VqLayout {
    /// Bố cục cho `size` descriptor.
    pub const fn new(size: u16) -> Option<Self> {
        if size < 2 || size > 256 || !size.is_power_of_two() {
            return None;
        }
        let desc_off = 0usize;
        let avail_off = DESC_BYTES * size as usize;
        let used_off = align4(avail_off + AVAIL_HEADER_BYTES + 2 * size as usize);
        let total = used_off + USED_HEADER_BYTES + USED_ELEM_BYTES * size as usize;
        Some(Self {
            size,
            desc_off,
            avail_off,
            used_off,
            total,
        })
    }

    /// Offset `used->idx` (u16).
    pub const fn used_idx_off(&self) -> usize {
        self.used_off + 2
    }

    /// Offset phần tử used thứ `slot`.
    pub const fn used_elem_off(&self, slot: u16) -> usize {
        self.used_off
            + USED_HEADER_BYTES
            + USED_ELEM_BYTES * (slot as usize & (self.size as usize - 1))
    }

    /// `true` ⇔ `ring` đủ chỗ cho hình này.
    pub const fn fits(&self, ring_len: usize) -> bool {
        ring_len >= self.total
    }
}

const fn align4(value: usize) -> usize {
    (value + 3) & !3
}

/// Ghi một descriptor; `false` ⇔ ring/hình sai (không panic).
pub fn write_desc(
    ring: &mut [u8],
    layout: &VqLayout,
    index: u16,
    addr: u64,
    len: u32,
    flags: u16,
    next: u16,
) -> bool {
    if index >= layout.size || !layout.fits(ring.len()) {
        return false;
    }
    let at = layout.desc_off + DESC_BYTES * index as usize;
    ring[at..at + 8].copy_from_slice(&addr.to_le_bytes());
    ring[at + 8..at + 12].copy_from_slice(&len.to_le_bytes());
    ring[at + 12..at + 14].copy_from_slice(&flags.to_le_bytes());
    ring[at + 14..at + 16].copy_from_slice(&next.to_le_bytes());
    true
}

/// Đăng descriptor head vào avail ring và tăng `avail->idx`; `false` ⇔ ring/hình sai.
///
/// Caller **phải** gọi fence (MMIO barrier) sau lượt này và trước khi notify thiết bị.
pub fn push_avail(ring: &mut [u8], layout: &VqLayout, head: u16) -> bool {
    if !layout.fits(ring.len()) {
        return false;
    }
    let idx_at = layout.avail_off + 2;
    let idx = u16::from_le_bytes([ring[idx_at], ring[idx_at + 1]]);
    let slot = (idx as usize) & (layout.size as usize - 1);
    let at = layout.avail_off + AVAIL_HEADER_BYTES + 2 * slot;
    ring[at..at + 2].copy_from_slice(&head.to_le_bytes());
    ring[idx_at..idx_at + 2].copy_from_slice(&(idx.wrapping_add(1)).to_le_bytes());
    true
}

/// `avail->idx` hiện tại (`0` nếu hình không hợp lệ).
pub fn avail_idx(ring: &[u8], layout: &VqLayout) -> u16 {
    if !layout.fits(ring.len()) {
        return 0;
    }
    let at = layout.avail_off + 2;
    u16::from_le_bytes([ring[at], ring[at + 1]])
}

/// `used->idx` hiện tại (`0` nếu hình không hợp lệ).
pub fn used_idx(ring: &[u8], layout: &VqLayout) -> u16 {
    if !layout.fits(ring.len()) {
        return 0;
    }
    let at = layout.used_idx_off();
    u16::from_le_bytes([ring[at], ring[at + 1]])
}

/// Phần tử used `(id, len)` tại ô tương ứng `used_index` (`None` ⇔ hình sai).
pub fn used_elem(ring: &[u8], layout: &VqLayout, used_index: u16) -> Option<(u32, u32)> {
    if !layout.fits(ring.len()) {
        return None;
    }
    let at = layout.used_elem_off(used_index);
    let id = u32::from_le_bytes([ring[at], ring[at + 1], ring[at + 2], ring[at + 3]]);
    let len = u32::from_le_bytes([ring[at + 4], ring[at + 5], ring[at + 6], ring[at + 7]]);
    Some((id, len))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn enc(req: Req) -> ([u8; MAX_REQ_BYTES], usize) {
        let mut out = [0u8; MAX_REQ_BYTES];
        let n = req.encode(&mut out).expect("encode");
        (out, n)
    }

    #[test]
    fn attach_round_trip() {
        let req = Req::Attach {
            domain: 3,
            endpoint: 0x00a8,
            flags: 0,
        };
        let (buf, n) = enc(req);
        assert_eq!(n, 24);
        assert_eq!(ReqHead::parse(&buf[..n]).unwrap().ty, T_ATTACH);
        assert_eq!(ReqHead::parse(&buf[..n]).unwrap().len, 24);
        assert_eq!(Req::decode(&buf[..n]).unwrap(), req);
    }

    #[test]
    fn detach_round_trip() {
        let req = Req::Detach {
            domain: 0,
            endpoint: 0x1ff,
        };
        let (buf, n) = enc(req);
        assert_eq!(n, 24);
        assert_eq!(Req::decode(&buf[..n]).unwrap(), req);
    }

    #[test]
    fn map_round_trip() {
        let req = Req::Map {
            domain: 1,
            virt_start: 0x1000_0000,
            virt_end: 0x1000_0fff,
            phys_start: 0x8200_0000,
            flags: MAP_F_READ | MAP_F_WRITE,
        };
        let (buf, n) = enc(req);
        assert_eq!(n, 40);
        assert_eq!(Req::decode(&buf[..n]).unwrap(), req);
        // Byte thô: head ghi `len = 40` little-endian ở byte 2..4.
        assert_eq!(&buf[0..4], &[T_MAP, 0, 40, 0]);
    }

    #[test]
    fn unmap_round_trip() {
        let req = Req::Unmap {
            domain: 2,
            virt_start: 0x1000_0000,
            virt_end: 0x1000_0fff,
        };
        let (buf, n) = enc(req);
        assert_eq!(n, 32);
        assert_eq!(Req::decode(&buf[..n]).unwrap(), req);
    }

    #[test]
    fn report_fault_round_trip() {
        let req = Req::ReportFault {
            endpoint: 0x00a8,
            flags: FAULT_F_ADDRESS | FAULT_F_WRITE,
            address: 0x1000_2000,
        };
        let (buf, n) = enc(req);
        assert_eq!(n, 24);
        assert_eq!(Req::decode(&buf[..n]).unwrap(), req);
    }

    #[test]
    fn decode_rejects_unknown_type() {
        let mut buf = [0u8; 24];
        Req::Attach {
            domain: 0,
            endpoint: 0,
            flags: 0,
        }
        .encode(&mut buf)
        .unwrap();
        buf[0] = 0x7f;
        assert_eq!(Req::decode(&buf), Err(WireError::UnknownType));
    }

    #[test]
    fn decode_rejects_short_and_trailing() {
        let (inner, n) = enc(Req::Map {
            domain: 0,
            virt_start: 0,
            virt_end: 0xfff,
            phys_start: 0,
            flags: MAP_F_READ,
        });
        let mut buf = [0u8; MAX_REQ_BYTES + 1];
        buf[..n].copy_from_slice(&inner[..n]);
        assert_eq!(Req::decode(&buf[..n - 1]), Err(WireError::Truncated));
        assert_eq!(Req::decode(&buf[..n + 1]), Err(WireError::Trailing));
        assert_eq!(Req::decode(&[]), Err(WireError::Truncated));
    }

    #[test]
    fn decode_rejects_bad_length_and_reserved() {
        let (mut buf, n) = enc(Req::Attach {
            domain: 1,
            endpoint: 2,
            flags: 0,
        });
        buf[2] = 23; // len sai
        assert_eq!(Req::decode(&buf[..n]), Err(WireError::BadLength));
        let (mut buf, n) = enc(Req::Attach {
            domain: 1,
            endpoint: 2,
            flags: 0,
        });
        buf[1] = 1; // reserved head khác 0
        assert_eq!(Req::decode(&buf[..n]), Err(WireError::BadReserved));
        let (mut buf, n) = enc(Req::Detach {
            domain: 1,
            endpoint: 2,
        });
        buf[20] = 1; // đệm tail khác 0
        assert_eq!(Req::decode(&buf[..n]), Err(WireError::BadReserved));
    }

    #[test]
    fn encode_rejects_short_buffer() {
        let mut out = [0u8; 8];
        assert_eq!(
            Req::Map {
                domain: 0,
                virt_start: 0,
                virt_end: 0xfff,
                phys_start: 0,
                flags: 0
            }
            .encode(&mut out),
            Err(WireError::Truncated)
        );
    }

    #[test]
    fn tail_statuses() {
        assert!(ReqTail::parse(&[S_OK, 0, 0, 0]).unwrap().ok());
        assert_eq!(
            ReqTail::parse(&[S_INVAL, 0, 0, 0]).unwrap().abi_code(),
            ABI_ALREADY_MAPPED
        );
        assert_eq!(
            ReqTail::parse(&[S_NOENT, 0, 0, 0]).unwrap().abi_code(),
            ABI_NOT_MAPPED
        );
        assert_eq!(
            ReqTail::parse(&[S_RANGE, 0, 0, 0]).unwrap().abi_code(),
            ABI_NOT_MAPPED
        );
        assert_eq!(
            ReqTail::parse(&[S_IOERR, 0, 0, 0]).unwrap().abi_code(),
            ABI_NOT_SUPPORTED
        );
        assert_eq!(ReqTail::parse(&[9, 0, 0, 0]), Err(WireError::BadStatus));
        assert_eq!(ReqTail::parse(&[0, 0]), Err(WireError::Truncated));
    }

    #[test]
    fn fault_event_decode() {
        let mut buf = [0u8; FAULT_EVENT_BYTES];
        buf[0] = FAULT_R_MAPPING;
        buf[4..8].copy_from_slice(&(FAULT_F_ADDRESS | FAULT_F_WRITE).to_le_bytes());
        buf[8..12].copy_from_slice(&0x00a8u32.to_le_bytes());
        buf[16..24].copy_from_slice(&0x1000_2000u64.to_le_bytes());
        let event = FaultEvent::decode(&buf).unwrap();
        assert_eq!(event.reason_name(), "UNMAPPED");
        assert_eq!(event.abi_code(), ABI_NOT_MAPPED);
        assert!(event.address_valid());
        assert_eq!(event.endpoint, 0x00a8);
        assert_eq!(event.address, 0x1000_2000);
        assert_eq!(FaultEvent::decode(&buf[..23]), Err(WireError::Truncated));
        let mut extra = [0u8; 25];
        extra[..24].copy_from_slice(&buf);
        assert_eq!(FaultEvent::decode(&extra), Err(WireError::Trailing));
    }

    #[test]
    fn fault_reason_closed() {
        assert_eq!(FaultReason::from_u8(0), Some(FaultReason::Unknown));
        assert_eq!(FaultReason::from_u8(1), Some(FaultReason::Domain));
        assert_eq!(FaultReason::from_u8(2), Some(FaultReason::Mapping));
        assert_eq!(FaultReason::from_u8(3), None);
        let mut buf = [0u8; FAULT_EVENT_BYTES];
        buf[0] = 3;
        let event = FaultEvent::decode(&buf).unwrap();
        assert_eq!(event.reason_name(), "?");
        assert_eq!(event.abi_code(), ABI_NOT_SUPPORTED);
    }

    #[test]
    fn layout_and_rings() {
        let layout = VqLayout::new(8).unwrap();
        assert_eq!(layout.desc_off, 0);
        assert_eq!(layout.avail_off, 128);
        assert_eq!(layout.used_off, align4(128 + 4 + 16)); // 148 -> 148
        assert_eq!(layout.used_off, 148);
        assert_eq!(layout.total, 148 + 4 + 64);
        assert!(VqLayout::new(1).is_none());
        assert!(VqLayout::new(3).is_none());
        assert!(VqLayout::new(512).is_none());

        let mut ring = [0u8; 4096];
        assert!(write_desc(
            &mut ring,
            &layout,
            0,
            0x8200_0000,
            40,
            DESC_F_NEXT | DESC_F_WRITE,
            1
        ));
        assert!(!write_desc(&mut ring, &layout, 8, 0, 0, 0, 0));
        assert!(push_avail(&mut ring, &layout, 0));
        assert_eq!(avail_idx(&ring, &layout), 1);
        assert_eq!(used_idx(&ring, &layout), 0);
        // Thiết bị "hoàn tất" hai request: used->idx = 2, phần tử 0 = (id 0, len 4).
        ring[layout.used_idx_off()..layout.used_idx_off() + 2].copy_from_slice(&2u16.to_le_bytes());
        let at = layout.used_elem_off(0);
        ring[at..at + 4].copy_from_slice(&0u32.to_le_bytes());
        ring[at + 4..at + 8].copy_from_slice(&4u32.to_le_bytes());
        assert_eq!(used_idx(&ring, &layout), 2);
        assert_eq!(used_elem(&ring, &layout, 0), Some((0, 4)));
        assert_eq!(used_elem(&ring, &layout, 9), Some((0, 0))); // mask về ô 1
        assert!(!layout.fits(16));
        assert_eq!(used_idx(&ring, &VqLayout::new(8).unwrap()), 2);
    }

    #[test]
    fn layout_fits_within_page() {
        // Queue 8 của IOMMU (request/event) phải gọn trong một trang 4 KiB DMA.
        let layout = VqLayout::new(8).unwrap();
        assert!(layout.total <= 4096);
        let layout = VqLayout::new(64).unwrap();
        assert!(layout.total <= 4096);
    }

    #[test]
    fn constants_match_linux_uapi() {
        assert_eq!(VIRTIO_PCI_VENDOR, 0x1af4);
        assert_eq!(VIRTIO_IOMMU_PCI_DEVICE, 0x1057);
        assert_eq!(VIRTIO_F_ACCESS_PLATFORM, 33);
        assert_eq!((T_ATTACH, T_DETACH, T_MAP, T_UNMAP), (1, 2, 3, 4));
        assert_eq!(T_REPORT_FAULT, 0x09);
        assert_eq!(FAULT_R_MAPPING, 2);
        assert_eq!(FAULT_F_ADDRESS, 256);
        assert_eq!(HEAD_BYTES + TAIL_BYTES, 8);
    }
}
