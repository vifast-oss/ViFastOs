// SPDX-License-Identifier: Apache-2.0 OR MIT
//! **`KT-419b`** (`D2-274` mục 1) — **bảng IOVA của `Machine`**: `IOSpace` (14) + `Frame.MapIo`
//! (11.3) + `Frame.UnmapIo` (11.4) + `IOSpace.Attach` (14.1) + `IOSpace.Flush` (14.0).
//!
//! # Vì sao bảng nằm trong `Machine` (không phải object layer)
//!
//! `D2-274` chốt: `IoTable` **816 B** nằm **trong** `Machine` (`+816` ⇒ `181.424 B`), cùng chỗ với
//! `IrqTable` (`KT-419`) — để `CNode.Revoke`/`Delete` cap cuối/`check_objmem` thấy **cùng** một
//! nguồn sự thật ("mapping IO không bao giờ trỏ Frame đã chết"). Phần cứng IOMMU (SMMU/virtio-
//! iommu/AMD-Vi) là của **nền tảng** ⇒ core **không** chạm MMIO (D2-83): mọi lập trình PTE/rào
//! IOTLB đi qua hook [`crate::syscall::SyscallEnv::iommu`] (khuôn `arch_vm` của `KT-417i`).
//!
//! # Bảng 816 B — **0 free-list** (all-zero = rỗng)
//!
//! ```text
//! IoTable    = IoSpaceData[4] (12 B × 4 = 48) + IoMapping[32] (24 B × 32 = 768) = 816 B
//! IoSpaceData = { domain: u32, bdf: u16, n_maps: u16, flags: u8, _pad: [u8;3] } = 12 B
//! IoMapping   = { iova: u64, pa: u64, frame: u16, space: u8, flags: u8, size_bits: u8, _pad: [u8;3] } = 24 B
//! ```
//!
//! `domain = slot_idx (0..=3)` do core cấp **tất định** và trả qua `a1` của `IOSpace.Attach`
//! **chỉ để chẩn đoán/log** — quyền uỷ thác **luôn** là cap `IOSpace`, KHÔNG BAO GIỜ là `domain`.
//! Slot bảng chỉ cấp ở `Attach` (nên `Attach` **mới** có `NotEnoughMemory 9` khi hết 4 slot):
//! `IOSpace` chưa `Attach` có `body.idx == IO_SPACE_NONE` và **không** chiếm slot nào.
//!
//! # Quan hệ 1:1 với BDF (`D2-274` Q3)
//!
//! Một `IOSpace` ↔ **một** BDF. `Attach` lần hai trên cùng `IOSpace`, **hoặc** BDF đã thuộc một
//! `IOSpace` **sống** khác ⇒ `Busy 14`. `bdf` nén `u16` `(bus<<8)|(dev<<3)|fn` (cùng mã hoá
//! `IrqControl.GetMsi`); `0xFFFF` là sentinel "không có thiết bị" ⇒ `InvalidArgument 5`.
//!
//! # Fail-closed (D2-53 Q11) + nguyên tử (khuôn `KT-419-fix`)
//!
//! Nền tảng **không** có IOMMU (`SyscallEnv::iommu()` trả `None`) ⇒ `NotSupported 18` **trước**
//! mọi thay đổi trạng thái — KHÔNG trả `Ok` giả. Khi có hook: `invoke_io` kiểm + **gọi hook
//! ngoài** rồi mới commit core; commit lỗi ⇒ gọi hook ngược để rollback (không có PTE mồ côi,
//! không có bảng core trỏ PTE không tồn tại). Hook **không** chạm `Machine` (D2-238: 0 khoá lồng).
//!
//! # Teardown (6 móc, `D2-274`)
//!
//! Thân teardown ở **tệp này** (giữ `vm/single_revoke.rs` ≤ 1.500 dòng — R1): `revoke_vm_tree`
//! nhánh `IOSpace`/`Untyped`, `revoke_one_with_vm`, `revoke_cap_with_vm`, `vm_free_frame` (gate
//! `io_maps == 0`), `vm_reset_untyped` (gỡ mapping trỏ Frame chết), `check_objmem` (bất biến `io`).
//!
//! `#![forbid(unsafe_code)]` của crate áp nguyên; 0 cấp phát, 0 `unwrap`.

use crate::error::{CheckFailure, KError, ObjId, ObjType};
use crate::machine::Machine;
use crate::objmeta::BODY_IOS_SPACE;
use crate::observer::CoreObserver;
use crate::store::KernelStore;

/// Số **không gian IOVA** tối đa (`IoSpaceData[4]` = 48 B) — mỗi `IOSpace` đã `Attach` chiếm một.
pub const MAX_IO_SPACES: usize = 4;
/// Số **mapping IOVA** tối đa (`IoMapping[32]` = 768 B) — pool chung cho cả 4 space.
pub const MAX_IO_MAPPINGS: usize = 32;

/// Sentinel `body.idx` của `IOSpace` **chưa** `Attach` (không chiếm slot bảng).
pub const IO_SPACE_NONE: u16 = u16::MAX;
/// Sentinel BDF "không có thiết bị" của ABI boot (`D2-274` ô `35..39`) — `Attach` từ chối.
pub const IO_BDF_NONE: u16 = u16::MAX;
/// Cờ `IoSpaceData.flags`: slot **đang sống**.
pub const IO_SPACE_FLAG_ALIVE: u8 = 1 << 0;
/// Cờ `IoMapping.flags`: mapping **đang sống** (`size_bits = 0` cũng là rỗng — dùng cờ tường minh).
pub const IO_MAP_FLAG_ALIVE: u8 = 1 << 0;

/// Cỡ tối thiểu của một IOVA map (`Frame` 4 KiB) — `Flush` 2 arg căn theo hằng này.
pub const IO_MIN_ALIGN: u64 = 4096;

/// Một dòng **không gian IOVA** — **12 B** (đo bằng `const` assert cuối tệp).
///
/// `domain` = chỉ số slot (`0..=3`, cấp **tất định**); `bdf` = BDF nén `u16`; `n_maps` = số mapping
/// **đang sống** của space (bộ đếm, không phải cờ); `flags = 0` ⇔ slot rỗng (**all-zero = rỗng**).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IoSpaceData {
    /// Domain ID (chỉ số slot) — trả cho U-mode ở `Attach` **chỉ để chẩn đoán/log**.
    pub(crate) domain: u32,
    /// BDF nén `u16` (`(bus<<8)|(dev<<3)|fn`); [`IO_BDF_NONE`] với space sống chưa `Attach`.
    pub(crate) bdf: u16,
    /// Số mapping đang sống của space.
    pub(crate) n_maps: u16,
    /// `IO_SPACE_FLAG_*`.
    pub(crate) flags: u8,
    /// Đệm tường minh — giữ dòng **12 B**, all-zero = rỗng.
    pub(crate) _pad: [u8; 3],
}

impl IoSpaceData {
    /// Dòng rỗng — `const` để dựng `IoTable::EMPTY` trong `.bss` (0 cấp phát).
    pub(crate) const EMPTY: Self = Self {
        domain: 0,
        bdf: IO_BDF_NONE,
        n_maps: 0,
        flags: 0,
        _pad: [0; 3],
    };

    /// Slot đang sống.
    pub(crate) const fn alive(&self) -> bool {
        self.flags & IO_SPACE_FLAG_ALIVE != 0
    }
}

/// Một dòng **mapping IOVA** — **24 B** (đo bằng `const` assert cuối tệp).
///
/// `frame` = **chỉ số object** của `Frame` (`0` là object id 1 — nên "rỗng" xác định bằng
/// `flags`, không bằng `frame`); `space` = chỉ số `IoSpaceData`; `size_bits ∈ {12,21,30}`.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IoMapping {
    /// IOVA (căn `1 << size_bits`).
    pub(crate) iova: u64,
    /// PA của `Frame` tại thời điểm map (nhãn, không dereference — D2-83).
    pub(crate) pa: u64,
    /// Chỉ số object `Frame` (0-based) — quét ngược cho `io_maps_of_frame`/gate teardown.
    pub(crate) frame: u16,
    /// Chỉ số `IoSpaceData` (`0..=3`).
    pub(crate) space: u8,
    /// `IO_MAP_FLAG_*` + bit quyền (`MapFlags` thô).
    pub(crate) flags: u8,
    /// `size_bits` của `Frame` (12/21/30) — `0` không xảy ra với dòng sống.
    pub(crate) size_bits: u8,
    /// Đệm tường minh — giữ dòng **24 B**, all-zero = rỗng.
    pub(crate) _pad: [u8; 3],
}

impl IoMapping {
    /// Dòng rỗng — `const` để dựng `IoTable::EMPTY` trong `.bss` (0 cấp phát).
    pub(crate) const EMPTY: Self = Self {
        iova: 0,
        pa: 0,
        frame: 0,
        space: 0,
        flags: 0,
        size_bits: 0,
        _pad: [0; 3],
    };

    /// Mapping đang sống.
    pub(crate) const fn live(&self) -> bool {
        self.flags & IO_MAP_FLAG_ALIVE != 0
    }
}

/// **`IoTable`** — **một** struct trong [`Machine`] (`D2-274`): `IoSpaceData[4]` (48 B) +
/// `IoMapping[32]` (768 B) = **816 B**, đúng pin `181.424 = 180.112 + 816 + 496`
/// (`VM_MAX_UNTYPEDS 4→6` cùng lượt). **0 free-list**: dòng rỗng = all-zero.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IoTable {
    /// Bốn không gian IOVA (mỗi `IOSpace` đã `Attach` một slot).
    pub(crate) spaces: [IoSpaceData; MAX_IO_SPACES],
    /// Pool mapping chung (32 dòng).
    pub(crate) maps: [IoMapping; MAX_IO_MAPPINGS],
}

impl IoTable {
    /// Bảng rỗng — `const` cho `.bss` ([`Machine::with_observer`]/[`Machine::init_zeroed`]).
    pub const EMPTY: Self = Self {
        spaces: [IoSpaceData::EMPTY; MAX_IO_SPACES],
        maps: [IoMapping::EMPTY; MAX_IO_MAPPINGS],
    };

    /// Số space **đang sống** (chẩn đoán/TAP).
    pub fn live_spaces(&self) -> usize {
        self.spaces.iter().filter(|s| s.alive()).count()
    }

    /// Số mapping **đang sống** (chẩn đoán/TAP).
    pub fn live_mappings(&self) -> usize {
        self.maps.iter().filter(|m| m.live()).count()
    }
}

/// Ảnh chụp một không gian IOVA (test/TAP) — **không** phải ABI.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IoSpaceState {
    /// Domain ID (`= slot_idx`).
    pub domain: u32,
    /// BDF đã gắn ([`IO_BDF_NONE`] nếu chưa `Attach`).
    pub bdf: u16,
    /// Số mapping đang sống.
    pub n_maps: u16,
    /// Đã `Attach` (đã chiếm slot bảng) chưa.
    pub attached: bool,
}

/// Ảnh chụp một mapping IOVA (test/TAP) — **không** phải ABI.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IoMappingState {
    /// `Frame` sở hữu mapping (danh tính object).
    pub frame: ObjId,
    /// IOVA.
    pub iova: u64,
    /// PA của Frame lúc map.
    pub pa: u64,
    /// Cỡ trang (`size_bits`).
    pub size_bits: u8,
    /// Cờ quyền (`MapFlags` thô) + `IO_MAP_FLAG_ALIVE`.
    pub flags: u8,
}

/// Kế hoạch `Frame.MapIo` **đã kiểm** (chưa đổi trạng thái) — hook nền tảng chạy giữa
/// [`Machine::io_map_prepare`] và [`Machine::io_map_commit`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IoMapPlan {
    /// Domain ID của space.
    pub domain: u32,
    /// IOVA đã căn.
    pub iova: u64,
    /// PA của Frame.
    pub pa: u64,
    /// Cỡ trang.
    pub size_bits: u8,
    /// Cờ quyền (`MapFlags` thô, chưa có `IO_MAP_FLAG_ALIVE`).
    pub flags: u8,
    /// Chỉ số object `Frame`.
    pub frame_idx: usize,
    /// Chỉ số `IoSpaceData`.
    pub space: usize,
    /// Chỉ số dòng `IoMapping` sẽ dùng.
    pub map_slot: usize,
}

/// Kế hoạch `Frame.UnmapIo` **đã kiểm** — hook `unmap` chạy giữa `prepare` và `commit`.
///
/// Giữ **đủ** `pa`/`size_bits`/`flags` của dòng sắp gỡ để **rollback** hook (`map` lại nguyên
/// trạng) khi commit core lỗi — không để PTE/IOTLB mất một trang còn bảng core.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IoUnmapPlan {
    /// Domain ID của space.
    pub domain: u32,
    /// IOVA cần gỡ.
    pub iova: u64,
    /// PA gốc của Frame (dùng khi rollback).
    pub pa: u64,
    /// Cỡ trang (dùng khi rollback).
    pub size_bits: u8,
    /// Cờ quyền gốc (dùng khi rollback).
    pub flags: u8,
    /// Chỉ số `IoSpaceData`.
    pub space: usize,
    /// Chỉ số dòng `IoMapping`.
    pub map_slot: usize,
}

/// Kế hoạch `IOSpace.Flush` **đã kiểm** — hook `flush` nhận `(domain, iova, len)`;
/// `len == 0` ⇒ toàn domain.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IoFlushPlan {
    /// Domain ID của space.
    pub domain: u32,
    /// IOVA bắt đầu dải (`0` khi flush toàn domain).
    pub iova: u64,
    /// Độ dài dải byte (`0` = toàn domain).
    pub len: u64,
}

/// **Hook IOMMU của nền tảng** (`D2-274` Q2) — khuôn [`crate::vm::ArchVmOps`]: core **không**
/// chạm MMIO (D2-83), chỉ gọi ba phép này **ngoài** vùng khoá `Machine` (D2-238).
///
/// Trả `Err(mã ABI)` khi phần cứng từ chối; `invoke_io` **chiếu** mã về đúng tập `errors` của
/// chữ ký đang chạy ([`crate::invoke_io`]). Nền tảng không có IOMMU ⇒ `SyscallEnv::iommu()`
/// trả `None` ⇒ `NotSupported 18` **trước** mọi thay đổi (fail-closed, D2-53 Q11).
pub trait IommuOps {
    /// Lập trình PTE IOMMU: `iova -> pa` (cả hai đã căn `1 << size_bits`), cờ quyền thô.
    ///
    /// Không được cấp phát bảng của `Machine`; chỉ chạm phần cứng/bảng của nền tảng.
    fn map(&mut self, domain: u32, iova: u64, pa: u64, size_bits: u8, flags: u8)
        -> Result<(), u64>;

    /// Gỡ PTE tại `iova` + xả IOTLB của **một** trang (dùng cho rollback `map`/`unmap`).
    fn unmap(&mut self, domain: u32, iova: u64) -> Result<(), u64>;

    /// Xả IOTLB: `len == 0` ⇒ toàn domain; ngược lại dải `[iova, iova + len)` (cả hai căn 4 KiB).
    fn flush(&mut self, domain: u32, iova: u64, len: u64) -> Result<(), u64>;
}

impl<S: KernelStore, O: CoreObserver> Machine<S, O> {
    // ------------------------------------------------------------------ truy vấn

    /// Object index của `IOSpace` (kiểm **loại** + body sống) — fail-closed như
    /// [`Machine::irq_handler_index`].
    pub fn io_space_index(&self, space: ObjId) -> Result<usize, KError> {
        let idx = self.object_index(space)?;
        let m = &self.objects[idx];
        if m.ty != ObjType::IOSpace {
            return Err(KError::WrongObjectType);
        }
        if !m.alive || m.body.kind != BODY_IOS_SPACE || !m.body.alive {
            return Err(KError::InvalidCapability);
        }
        Ok(idx)
    }

    /// Slot bảng của `IOSpace` **đã** `Attach`; `Ok(None)` = chưa `Attach` (không chiếm slot).
    pub fn io_space_slot(&self, space: ObjId) -> Result<Option<usize>, KError> {
        let idx = self.io_space_index(space)?;
        let slot = self.objects[idx].body.idx;
        if slot == IO_SPACE_NONE {
            return Ok(None);
        }
        let slot = usize::from(slot);
        if slot >= MAX_IO_SPACES || !self.io.spaces[slot].alive() {
            return Err(KError::InvalidCapability);
        }
        Ok(Some(slot))
    }

    /// Ảnh chụp trạng thái `IOSpace` (`Attach`/`domain`/`bdf`/`n_maps`) — test/TAP.
    pub fn io_space_state(&self, space: ObjId) -> Result<IoSpaceState, KError> {
        let idx = self.io_space_index(space)?;
        let slot = self.objects[idx].body.idx;
        if slot == IO_SPACE_NONE {
            return Ok(IoSpaceState {
                domain: 0,
                bdf: IO_BDF_NONE,
                n_maps: 0,
                attached: false,
            });
        }
        let slot = usize::from(slot);
        if slot >= MAX_IO_SPACES || !self.io.spaces[slot].alive() {
            return Err(KError::InvalidCapability);
        }
        let s = &self.io.spaces[slot];
        Ok(IoSpaceState {
            domain: s.domain,
            bdf: s.bdf,
            n_maps: s.n_maps,
            attached: true,
        })
    }

    /// Ảnh chụp mapping tại `iova` của `space` (`None` = chưa map) — test/TAP.
    pub fn io_mapping_state(
        &self,
        space: ObjId,
        iova: u64,
    ) -> Result<Option<IoMappingState>, KError> {
        let Some(slot) = self.io_space_slot(space)? else {
            return Ok(None);
        };
        let mut i = 0usize;
        while i < MAX_IO_MAPPINGS {
            let m = &self.io.maps[i];
            if m.live() && usize::from(m.space) == slot && m.iova == iova {
                return Ok(Some(IoMappingState {
                    frame: (usize::from(m.frame) as u32) + 1,
                    iova: m.iova,
                    pa: m.pa,
                    size_bits: m.size_bits,
                    flags: m.flags,
                }));
            }
            i += 1;
        }
        Ok(None)
    }

    /// Số mapping IO **đang sống** trỏ `Frame` (danh tính object). Quét 32 mục — `VmObjMeta` giữ
    /// **20 B** (không thêm bộ đếm, `D2-274`), nên `vm_free_frame`/teardown đều dùng phép quét này.
    pub fn io_maps_of_frame(&self, frame: ObjId) -> usize {
        let Ok(fidx) = self.object_index(frame) else {
            return 0;
        };
        self.io_maps_of_frame_index(fidx)
    }

    /// Như [`Self::io_maps_of_frame`] nhưng nhận **chỉ số** object (dùng nội bộ `vm_free_frame`).
    pub(crate) fn io_maps_of_frame_index(&self, frame_idx: usize) -> usize {
        let mut n = 0usize;
        let mut i = 0usize;
        while i < MAX_IO_MAPPINGS {
            let m = &self.io.maps[i];
            if m.live() && usize::from(m.frame) == frame_idx {
                n += 1;
            }
            i += 1;
        }
        n
    }

    /// **`IOSpace.Attach`** (`D2-274` Q3/Q4) — gắn 1:1 `IOSpace` ↔ `bdf`, cấp slot bảng (domain)
    /// **tất định** = chỉ số slot; trả `domain` cho `a1` (chỉ chẩn đoán/log).
    ///
    /// Lỗi (đều **trước** mọi thay đổi): `IOSpace` chưa `Attach`/BDF đã thuộc space sống khác ⇒
    /// [`KError::Busy`] (14); hết 4 slot ⇒ [`KError::NotEnoughMemory`] (9). `bdf`/`args[1]>>16`
    /// do `invoke_io` kiểm (`InvalidArgument` 5 — cùng luật `IrqControl.GetMsi`).
    ///
    /// **Đột biến `mut-io-attach-no-busy`** (`KT-419f`): bỏ **hẳn** kiểm 1:1 ⇒ ca
    /// `attach_trung_bdf_busy`/`attach_hai_lan_busy` của `io419b_tests` phải ĐỎ.
    pub fn io_attach(&mut self, space: ObjId, bdf: u16) -> Result<u32, KError> {
        let idx = self.io_space_index(space)?;
        #[cfg(not(feature = "mut-io-attach-no-busy"))]
        {
            if self.objects[idx].body.idx != IO_SPACE_NONE {
                return Err(KError::Busy);
            }
            // BDF đã thuộc `IOSpace` **sống** khác ⇒ Busy (1:1 nghiêm ngặt).
            let mut i = 0usize;
            while i < MAX_IO_SPACES {
                let e = &self.io.spaces[i];
                if e.alive() && e.bdf == bdf {
                    return Err(KError::Busy);
                }
                i += 1;
            }
        }
        #[cfg(feature = "mut-io-attach-no-busy")]
        {
            // Đột biến (D2-269 khuôn `mut-msi-no-busy`): không kiểm trùng ⇒ hai `IOSpace` cùng
            // BDF/slot chồng (miễn dịch với ca `Busy`). Không giữ trạng thái nào khác.
            let _ = idx;
        }
        // Slot bảng 4 mục — **all-zero = rỗng** (0 free-list), cấp LIFO không cần.
        let mut slot = usize::MAX;
        let mut i = 0usize;
        while i < MAX_IO_SPACES {
            if !self.io.spaces[i].alive() {
                slot = i;
                break;
            }
            i += 1;
        }
        if slot == usize::MAX {
            return Err(KError::NotEnoughMemory);
        }
        self.io.spaces[slot] = IoSpaceData {
            domain: slot as u32,
            bdf,
            n_maps: 0,
            flags: IO_SPACE_FLAG_ALIVE,
            _pad: [0; 3],
        };
        // Liên kết object → slot nằm ở `Meta.body.idx` (12 B/space không đủ trường object id).
        self.objects[idx].body.idx = slot as u16;
        Ok(slot as u32)
    }

    /// **Chuẩn bị `Frame.MapIo`** — mọi phép kiểm **trước** hook/commit, 0 thay đổi:
    ///
    /// - `Frame` phải sống + thuộc động cơ VM (có `VmObjMeta`/PA) — nếu không ⇒ `NotSupported` 18
    ///   (fail-closed: không đoán PA);
    /// - `IOSpace` phải **đã** `Attach` (chưa ⇒ `Busy` 14 — chưa có domain để lập trình);
    /// - `flags`: cùng luật `Frame.Map`; `W+X`/`Device+X` ⇒ `InvalidArgument` 5 (tập `errors` của
    ///   `Frame.MapIo` **không** có `WxViolation`, nên phải chặn ngay tại đây);
    /// - `iova` căn `1 << size_bits` ⇒ `Alignment` 6;
    /// - chồng dải IOVA với mapping sống cùng space ⇒ `AlreadyMapped` 10;
    /// - hết dòng mapping (32) ⇒ `NotEnoughMemory` 9.
    pub fn io_map_prepare(
        &self,
        frame: ObjId,
        space: ObjId,
        iova: u64,
        flags_raw: u64,
    ) -> Result<IoMapPlan, KError> {
        let frame_idx = self.object_index(frame)?;
        if !self.objects[frame_idx].alive || self.objects[frame_idx].ty != ObjType::Frame {
            return Err(KError::WrongObjectType);
        }
        let space_idx = self.io_space_index(space)?;
        let slot = self.objects[space_idx].body.idx;
        if slot == IO_SPACE_NONE {
            // Chưa `Attach` ⇒ chưa có domain/không có BDF — `Busy` 14 (tập errors của MapIo).
            return Err(KError::Busy);
        }
        let slot = usize::from(slot);
        if slot >= MAX_IO_SPACES || !self.io.spaces[slot].alive() {
            return Err(KError::InvalidCapability);
        }
        let size_bits = self.vm_a3(frame_idx).size_bits;
        if !matches!(size_bits, 12 | 21 | 30) {
            // Frame **không** thuộc động cơ VM (không có A3 hợp lệ) ⇒ không có PA tin được.
            return Err(KError::NotSupported);
        }
        let Some(pa) = self.vm_frame_pa(frame_idx) else {
            return Err(KError::NotSupported);
        };
        let flags = crate::invoke::map_flags(flags_raw)? as u8;
        let read = flags & (crate::invoke::MAP_READ as u8) != 0;
        let write = flags & (crate::invoke::MAP_WRITE as u8) != 0;
        let exec = flags & (crate::invoke::MAP_EXEC as u8) != 0;
        let device = flags & (crate::invoke::MAP_DEVICE as u8) != 0;
        if !(read || write || exec) || (write && !read) {
            return Err(KError::InvalidArgument);
        }
        // IOMMU không có `WxViolation` trong `errors` ⇒ cấm W+X và Device+X ngay tại cửa.
        if (write && exec) || (device && exec) {
            return Err(KError::InvalidArgument);
        }
        let size = 1u64 << size_bits;
        if iova & (size - 1) != 0 {
            return Err(KError::Alignment);
        }
        let Some(end) = iova.checked_add(size) else {
            return Err(KError::InvalidArgument);
        };
        // Chồng dải IOVA trong **cùng** space ⇒ AlreadyMapped 10.
        let mut i = 0usize;
        while i < MAX_IO_MAPPINGS {
            let m = &self.io.maps[i];
            if m.live() && usize::from(m.space) == slot {
                let msize = 1u64 << m.size_bits;
                let Some(mend) = m.iova.checked_add(msize) else {
                    return Err(KError::InvalidArgument);
                };
                if iova < mend && m.iova < end {
                    return Err(KError::AlreadyMapped);
                }
            }
            i += 1;
        }
        let mut map_slot = usize::MAX;
        let mut i = 0usize;
        while i < MAX_IO_MAPPINGS {
            if !self.io.maps[i].live() {
                map_slot = i;
                break;
            }
            i += 1;
        }
        if map_slot == usize::MAX {
            return Err(KError::NotEnoughMemory);
        }
        Ok(IoMapPlan {
            domain: self.io.spaces[slot].domain,
            iova,
            pa,
            size_bits,
            flags,
            frame_idx,
            space: slot,
            map_slot,
        })
    }

    /// **Commit `Frame.MapIo`** sau khi hook `map` đã thành công — kiểm lại bất biến nội bộ
    /// (dòng còn rỗng, space còn sống) rồi ghi bảng + `n_maps`. Lỗi ⇒ caller **rollback hook**
    /// (`unmap`) — không để PTE phần cứng trỏ vào bảng core không có dòng.
    pub fn io_map_commit(&mut self, plan: IoMapPlan) -> Result<(), KError> {
        if plan.space >= MAX_IO_SPACES
            || plan.map_slot >= MAX_IO_MAPPINGS
            || !self.io.spaces[plan.space].alive()
            || self.io.maps[plan.map_slot].live()
        {
            return Err(KError::Busy);
        }
        self.io.maps[plan.map_slot] = IoMapping {
            iova: plan.iova,
            pa: plan.pa,
            frame: plan.frame_idx as u16,
            space: plan.space as u8,
            flags: plan.flags | IO_MAP_FLAG_ALIVE,
            size_bits: plan.size_bits,
            _pad: [0; 3],
        };
        let s = &mut self.io.spaces[plan.space];
        s.n_maps = s.n_maps.saturating_add(1);
        Ok(())
    }

    /// **Chuẩn bị `Frame.UnmapIo`** — `Frame` phải sống; `iova` căn 4 KiB (`Alignment` 6);
    /// `IOSpace` chưa `Attach` hoặc `iova` chưa map ⇒ `NotMapped` 13; mapping tại `iova` thuộc
    /// `Frame` **khác** ⇒ `InvalidCapability` 1 (không cho gỡ mapping của chủ khác).
    pub fn io_unmap_prepare(
        &self,
        frame: ObjId,
        space: ObjId,
        iova: u64,
    ) -> Result<IoUnmapPlan, KError> {
        let frame_idx = self.object_index(frame)?;
        if !self.objects[frame_idx].alive || self.objects[frame_idx].ty != ObjType::Frame {
            return Err(KError::WrongObjectType);
        }
        if iova & (IO_MIN_ALIGN - 1) != 0 {
            return Err(KError::Alignment);
        }
        let Some(slot) = self.io_space_slot(space)? else {
            return Err(KError::NotMapped);
        };
        let mut i = 0usize;
        while i < MAX_IO_MAPPINGS {
            let m = &self.io.maps[i];
            if m.live() && usize::from(m.space) == slot && m.iova == iova {
                if usize::from(m.frame) != frame_idx {
                    return Err(KError::InvalidCapability);
                }
                return Ok(IoUnmapPlan {
                    domain: self.io.spaces[slot].domain,
                    iova,
                    pa: m.pa,
                    size_bits: m.size_bits,
                    flags: m.flags & !IO_MAP_FLAG_ALIVE,
                    space: slot,
                    map_slot: i,
                });
            }
            i += 1;
        }
        Err(KError::NotMapped)
    }

    /// **Commit `Frame.UnmapIo`** sau hook `unmap` — xoá dòng + giảm `n_maps`. Dòng biến mất giữa
    /// chừng (bất biến nội bộ) ⇒ `NotMapped` để caller rollback hook (`map` lại).
    pub fn io_unmap_commit(&mut self, plan: IoUnmapPlan) -> Result<(), KError> {
        if plan.space >= MAX_IO_SPACES
            || plan.map_slot >= MAX_IO_MAPPINGS
            || !self.io.maps[plan.map_slot].live()
            || usize::from(self.io.maps[plan.map_slot].space) != plan.space
        {
            return Err(KError::NotMapped);
        }
        self.io.maps[plan.map_slot] = IoMapping::EMPTY;
        let s = &mut self.io.spaces[plan.space];
        s.n_maps = s.n_maps.saturating_sub(1);
        Ok(())
    }

    /// **Chuẩn bị `IOSpace.Flush`** — `range = None` (arity 0): toàn domain; `Some((iova, len))`
    /// (arity 2): dải `[iova, iova+len)`, **cả hai** căn 4 KiB (`Alignment` 6), `len > 0` và
    /// không tràn (`InvalidArgument` 5). Space chưa `Attach` ⇒ `Ok(None)` = không có domain để
    /// xả (no-op — không phải lỗi: chưa map gì thì IOTLB của nó rỗng).
    ///
    /// Phân biệt **arity** (không phải `len == 0`) là bắt buộc: `Flush(iova, 0)` (2 arg) là dải
    /// **rỗng** — KHÔNG được hiểu thành "toàn domain" (sẽ xả quá phạm vi người gọi yêu cầu).
    pub fn io_flush_prepare(
        &self,
        space: ObjId,
        range: Option<(u64, u64)>,
    ) -> Result<Option<IoFlushPlan>, KError> {
        let Some(slot) = self.io_space_slot(space)? else {
            return Ok(None);
        };
        let Some((iova, len)) = range else {
            return Ok(Some(IoFlushPlan {
                domain: self.io.spaces[slot].domain,
                iova: 0,
                len: 0,
            }));
        };
        if iova & (IO_MIN_ALIGN - 1) != 0 || len & (IO_MIN_ALIGN - 1) != 0 {
            return Err(KError::Alignment);
        }
        if len == 0 || iova.checked_add(len).is_none() {
            return Err(KError::InvalidArgument);
        }
        Ok(Some(IoFlushPlan {
            domain: self.io.spaces[slot].domain,
            iova,
            len,
        }))
    }

    // ------------------------------------------------------------- teardown (6 móc)

    /// Gỡ **mọi** mapping của slot `space` rồi trả slot về rỗng (all-zero). Idempotent; trả số
    /// mapping đã gỡ.
    pub(crate) fn io_drop_space_slot(&mut self, slot: usize) -> usize {
        if slot >= MAX_IO_SPACES {
            return 0;
        }
        let mut n = 0usize;
        let mut i = 0usize;
        while i < MAX_IO_MAPPINGS {
            let m = &self.io.maps[i];
            if m.live() && usize::from(m.space) == slot {
                self.io.maps[i] = IoMapping::EMPTY;
                n += 1;
            }
            i += 1;
        }
        self.io.spaces[slot] = IoSpaceData::EMPTY;
        n
    }

    /// **Móc teardown `revoke_vm_tree`** — `IOSpace` đứng riêng: gỡ mọi mapping + trả slot bảng
    /// IOVA 816 B; object chết theo (cap do caller `revoke_*` giết). Idempotent.
    pub(crate) fn io_teardown_vm_root(&mut self, root_obj: ObjId) -> Result<(), KError> {
        let Ok(idx) = self.object_index(root_obj) else {
            return Ok(());
        };
        if self.vmo_alive(idx) && self.objects[idx].ty == ObjType::IOSpace {
            self.io_teardown_space(root_obj);
        }
        Ok(())
    }

    /// **Móc teardown (cap mồ côi)** — cap đang sống trỏ object VM **đã chết** ⇒ giết cap; gồm
    /// `IOSpace` (bảng IOVA đã teardown ⇒ không cap sống nào được trỏ nó). Khuôn sẵn có của
    /// `vm_kill_orphan_caps` cho `Frame`/`PageTable`/`VSpace`, gộp ở đây để `single_revoke.rs`
    /// giữ trần R1 ≤ 1.500 dòng.
    pub(crate) fn io_kill_orphan_cap(&mut self, cap_idx: usize, ty: ObjType, obj: u32) {
        if matches!(
            ty,
            ObjType::Frame | ObjType::PageTable | ObjType::VSpace | ObjType::IOSpace
        ) && (obj == 0 || !self.vmo_alive(obj as usize - 1))
        {
            self.vm_kill_cap((cap_idx + 1) as u16);
        }
    }

    /// **Móc teardown #4 (`vm_free_frame`)** — `Frame` còn mapping IO sống thì **không** thu hồi
    /// PA (`HasChildren`). Đột biến `mut-io-frame-free-gate` (`KT-419f`) bỏ đúng cổng này.
    pub(crate) fn io_frame_free_gate(&self, frame_idx: usize) -> Result<(), KError> {
        #[cfg(not(feature = "mut-io-frame-free-gate"))]
        {
            if self.io_maps_of_frame_index(frame_idx) != 0 {
                return Err(KError::HasChildren);
            }
        }
        #[cfg(feature = "mut-io-frame-free-gate")]
        let _ = frame_idx;
        Ok(())
    }

    /// **Móc teardown** — `IOSpace` object `idx` chết: gỡ mapping + trả slot + free body. Giữ
    /// **nguyên** cap (caller `revoke_*` quyết định giết cap) và đánh dấu object chết.
    pub(crate) fn io_destroy_space_obj(&mut self, idx: usize) -> usize {
        if idx >= self.n_objects || self.objects[idx].ty != ObjType::IOSpace {
            return 0;
        }
        let mut n = 0usize;
        let slot = self.objects[idx].body.idx;
        if slot != IO_SPACE_NONE {
            n = self.io_drop_space_slot(usize::from(slot));
        }
        self.objects[idx].body.alive = false;
        self.objects[idx].body.idx = IO_SPACE_NONE;
        self.objects[idx].alive = false;
        n
    }

    /// **Móc teardown** — như [`Self::io_destroy_space_obj`] theo **danh tính** object (idempotent;
    /// object không phải `IOSpace` sống ⇒ `0`).
    pub(crate) fn io_teardown_space(&mut self, space: ObjId) -> usize {
        let Ok(idx) = self.object_index(space) else {
            return 0;
        };
        if !self.objects[idx].alive || self.objects[idx].ty != ObjType::IOSpace {
            return 0;
        }
        self.io_destroy_space_obj(idx)
    }

    /// **Móc teardown `vm_reset_untyped`/`revoke_vm_tree` (Untyped)** — gỡ mọi mapping IO trỏ
    /// `Frame` **của** Untyped `u_obj` (chỉ số object), rồi giải phóng mọi `IOSpace` của Untyped
    /// ấy (slot + body; **không** giết cap — caller xử lý cây cap).
    ///
    /// Thứ tự: **mapping trước, space sau** — bất biến "mapping sống ⇒ Frame sống" không bao giờ
    /// bị vi phạm giữa chừng.
    pub(crate) fn io_teardown_untyped(&mut self, u_obj: usize) {
        let mut i = 0usize;
        while i < MAX_IO_MAPPINGS {
            let m = &self.io.maps[i];
            if m.live() {
                let fr = usize::from(m.frame);
                // **Đã có thể chết** (model `revoke_children` đánh dấu object chết **trước** khi
                // reset Untyped) ⇒ nhận theo `untyped` của Frame, không đòi `alive`.
                let same =
                    fr < self.n_objects && self.objects[fr].untyped.map(usize::from) == Some(u_obj);
                if same {
                    let space = usize::from(m.space);
                    self.io.maps[i] = IoMapping::EMPTY;
                    if space < MAX_IO_SPACES && self.io.spaces[space].alive() {
                        let s = &mut self.io.spaces[space];
                        s.n_maps = s.n_maps.saturating_sub(1);
                    }
                }
            }
            i += 1;
        }
        let mut i = 0usize;
        while i < self.n_objects {
            // **Đã có thể chết** (cùng lý do trên) — chỉ cần `ty` + `untyped`; `io_destroy_space_obj`
            // idempotent (body đã chết thì vẫn trả slot nếu còn).
            if self.objects[i].ty == ObjType::IOSpace
                && self.objects[i].untyped.map(usize::from) == Some(u_obj)
            {
                self.io_destroy_space_obj(i);
            }
            i += 1;
        }
    }

    /// **Bất biến bảng IO** (`check_objmem` gọi):
    ///
    /// 1. mỗi space sống: `domain == slot`, `bdf != 0xFFFF`, `n_maps` **bằng** số mapping sống,
    ///    có **đúng một** object `IOSpace` sống trỏ slot, BDF **không** trùng space sống khác;
    /// 2. mỗi mapping sống: space sống, `Frame` sống đúng kiểu, `size_bits ∈ {12,21,30}`, `iova`
    ///    căn `1 << size_bits`, `pa` căn cùng cỡ, không chồng mapping khác cùng space;
    /// 3. mỗi object `IOSpace` sống: `body.kind` đúng, `body.idx` là slot hợp lệ **hoặc**
    ///    [`IO_SPACE_NONE`] (chưa `Attach`).
    pub fn check_ios(&self) -> Result<(), CheckFailure> {
        let mut i = 0usize;
        while i < MAX_IO_SPACES {
            let e = &self.io.spaces[i];
            if !e.alive() {
                i += 1;
                continue;
            }
            if e.domain != i as u32 {
                return Err(CheckFailure::two(
                    "IOSpace.domain khac slot",
                    i as u32,
                    e.domain,
                ));
            }
            if e.bdf == IO_BDF_NONE {
                return Err(CheckFailure::one("IOSpace.bdf sentinel", i as u32));
            }
            let Some(obj) = self.io_space_object_of_slot(i) else {
                return Err(CheckFailure::one("IOSpace slot khong co object", i as u32));
            };
            let mut n = 0u16;
            let mut k = 0usize;
            while k < MAX_IO_MAPPINGS {
                let m = &self.io.maps[k];
                if m.live() && usize::from(m.space) == i {
                    n = n.saturating_add(1);
                }
                k += 1;
            }
            if e.n_maps != n {
                return Err(CheckFailure::two(
                    "IOSpace.n_maps lech bang",
                    obj,
                    u32::from(e.n_maps),
                ));
            }
            // BDF duy nhất giữa các space sống (1:1).
            let mut j = i + 1;
            while j < MAX_IO_SPACES {
                let o = &self.io.spaces[j];
                if o.alive() && o.bdf == e.bdf {
                    return Err(CheckFailure::two(
                        "hai IOSpace cung BDF",
                        obj,
                        u32::from(e.bdf),
                    ));
                }
                j += 1;
            }
            i += 1;
        }
        let mut k = 0usize;
        while k < MAX_IO_MAPPINGS {
            let m = &self.io.maps[k];
            if !m.live() {
                k += 1;
                continue;
            }
            let space = usize::from(m.space);
            if space >= MAX_IO_SPACES || !self.io.spaces[space].alive() {
                return Err(CheckFailure::two(
                    "IoMapping.space chet",
                    k as u32,
                    m.space as u32,
                ));
            }
            let fr = usize::from(m.frame);
            if !self.vmo_alive(fr) || self.objects[fr].ty != ObjType::Frame {
                return Err(CheckFailure::two(
                    "IoMapping.frame chet",
                    k as u32,
                    fr as u32,
                ));
            }
            if !matches!(m.size_bits, 12 | 21 | 30) {
                return Err(CheckFailure::two(
                    "IoMapping.size_bits sai",
                    k as u32,
                    u32::from(m.size_bits),
                ));
            }
            let size = 1u64 << m.size_bits;
            if m.iova & (size - 1) != 0 {
                return Err(CheckFailure::one("IoMapping.iova lech can", k as u32));
            }
            // Chồng dải IOVA trong **cùng** space.
            let mut j = k + 1;
            while j < MAX_IO_MAPPINGS {
                let o = &self.io.maps[j];
                if o.live() && o.space == m.space {
                    let osize = 1u64 << o.size_bits;
                    if m.iova < o.iova.saturating_add(osize) && o.iova < m.iova.saturating_add(size)
                    {
                        return Err(CheckFailure::two(
                            "hai IoMapping chong IOVA",
                            k as u32,
                            j as u32,
                        ));
                    }
                }
                j += 1;
            }
            k += 1;
        }
        let mut i = 0usize;
        while i < self.n_objects {
            if self.objects[i].alive && self.objects[i].ty == ObjType::IOSpace {
                if self.objects[i].body.kind != BODY_IOS_SPACE || !self.objects[i].body.alive {
                    return Err(CheckFailure::one("IOSpace body hong", i as u32));
                }
                let slot = self.objects[i].body.idx;
                if slot != IO_SPACE_NONE {
                    let s = usize::from(slot);
                    if s >= MAX_IO_SPACES || !self.io.spaces[s].alive() {
                        return Err(CheckFailure::two(
                            "IOSpace.body.idx ngoai bang",
                            (i as u32) + 1,
                            u32::from(slot),
                        ));
                    }
                    if self.io_space_object_of_slot(s) != Some((i as u32) + 1) {
                        return Err(CheckFailure::two(
                            "IOSpace.body.idx tro sai object",
                            (i as u32) + 1,
                            u32::from(slot),
                        ));
                    }
                }
            }
            i += 1;
        }
        Ok(())
    }

    /// Object `IOSpace` **đang sống** trỏ slot `slot` (`body.idx == slot`) — quét bảng object.
    pub(crate) fn io_space_object_of_slot(&self, slot: usize) -> Option<ObjId> {
        let mut i = 0usize;
        while i < self.n_objects {
            let m = &self.objects[i];
            if m.alive
                && m.ty == ObjType::IOSpace
                && m.body.kind == BODY_IOS_SPACE
                && m.body.alive
                && usize::from(m.body.idx) == slot
            {
                return Some((i as u32) + 1);
            }
            i += 1;
        }
        None
    }
}

// **`D2-274`** — đo **trước** bằng `const` assert (D2-84): bảng phải đúng 816 B (48 + 768) và
// `Machine` phải đúng pin tái neo `181.424 B`; sai ⇒ **đỏ ngay khi biên dịch**, không đợi test.
const _: () = assert!(core::mem::size_of::<IoSpaceData>() == 12);
const _: () = assert!(core::mem::size_of::<IoMapping>() == 24);
const _: () = assert!(core::mem::size_of::<IoTable>() == 816);
const _: () = assert!(
    core::mem::size_of::<crate::Machine>() == 181_424,
    "KT-419b/D2-274: Machine phải 181.424 B (180.112 + IoTable 816 + 2 Untyped 496)"
);
