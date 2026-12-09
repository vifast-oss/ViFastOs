// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-417i`** (`D2-267` mục 2 — gộp **nguyên** lõi `B4` từ `spike/kt417i-b-proto`, nút chặn
//! `B4`) — neo object **boot** vào **một** cây cap/MDB của
//! [`Machine<S, O>`](crate::machine::Machine): [`Machine::add_boot_frame`] (Frame có PA **thật**
//! ngoài mọi Untyped) và [`Machine::add_boot_vspace`] (VSpace có root PageTable **thật** do
//! boot/arch dựng).
//!
//! # Vì sao cần (B4 của `KT-417i`)
//!
//! Động cơ VM của `KT-417h` chỉ cấp Frame/PageTable/VSpace **từ một Untyped** (`retype_vm`):
//! PA của Frame là `pa_base + offset` trong cửa sổ 1 GiB của Untyped, byte bảng trang lấy từ
//! arena của Untyped. Nhưng **boot** có sẵn object **không** thuộc Untyped nào:
//!
//! - trang kernel tĩnh/`.bss` cấp cho user (IPC buffer, stack khởi động),
//! - vùng **MMIO** (UART/PLIC/virtio) — PA do DTB, **không** do allocator cấp,
//! - root page table do loader/arch dựng **trước** khi core có Untyped,
//! - "VSpace giả" của aarch64/x86_64 (`kbin-aarch64/src/coretest.rs:323`) — ngày nay neo bằng
//!   [`Machine::add_boot_vspace`].
//!
//! Đường cũ (D2-83) giải quyết ca này bằng **nhãn** `key` trong `Meta.offset` của một object "đại
//! diện", nhưng object đại diện **không** có `VmObjMeta` thật ⇒ không map/gỡ/walk được bằng động
//! cơ mới và `check_objmem` **từ chối** (Frame không có `Meta.untyped`). Đường ấy đã bị **xoá**
//! ở `KT-417l` (`D2-269` mục 3); hai hàm dưới đây là bản **additive** thay thế cho đúng ca đó:
//! object **thật** trong bảng VM, chỉ khác `retype_vm` ở chỗ **không** có Untyped nguồn.
//!
//! # Biểu diễn (0 byte thêm, 0 khe Untyped thêm)
//!
//! | Object | `Meta.untyped` | `Meta.offset` | `Meta.len` | `VmObjMeta` |
//! |---|---|---|---|---|
//! | boot `Frame` | `None` | **PA thật** | cỡ Frame | `size_bits`, `cap`, `owner = VS_NONE` |
//! | boot root `PageTable` | `None` | **PA root thật** | 4 KiB | `owner = <slot VSpace>` |
//! | boot `VSpace` | `None` | 0 | 0 | `root`, `asid`, `cap` |
//!
//! - **Không** thêm trường: `Meta` (48 B) đã có `offset: usize` (64-bit) và `len`; `VmObjMeta`
//!   (20 B) đã có `size_bits`/`root`/`asid`/`cap`/`owner`. Vì vậy `Machine` giữ **179.824 B**,
//!   `parts = 30`, `vm = 7.400` như pin `D2-84`/`D2-266`.
//! - **Không** thêm khe Untyped: `VmTables` của `StaticStore` chỉ có **4** khe
//!   (`VmTables<64, 16, 4, 256>`); boot object **không** trỏ khe nào (`untyped = None`) nên 4 khe
//!   vẫn dành trọn cho `add_vm_untyped` — **không** phải nới `UNT`, **không** phải xin Agent 0
//!   thêm khe (đây là phương án trả lời trực tiếp cho câu hỏi mở của `B4`).
//! - Khe **object/cap** vẫn là tài nguyên có biên: hết ⇒ [`KError::NotEnoughMemory`] **trước**
//!   mọi thay đổi (nguyên tử, không panic).
//!
//! # Khác biệt có chủ đích (ghi để reviewer soi)
//!
//! 1. **Không** tham số `perms`/`device`. Trong động cơ này `Frame` **không** mang quyền: quyền
//!    là của **mapping** ([`MapFlags`](super::MapFlags)) và W^X/Device được quyết ở
//!    `vm_map`/`vm_protect` (đúng như `KT-52..KT-56`). Thêm trường `device` vào `Frame` sẽ phải
//!    nới `VmObjMeta`/`Meta` (đang **pin**) và tạo **hai** nguồn sự thật cho cùng một chính sách
//!    ⇒ boot Frame dùng **chung** đường `vm_map(..., MapFlags::DEVICE_RW)` của Frame thường.
//! 2. `asid` của boot VSpace do **caller** cấp (arch/loader đã ghi `satp`/`TTBR0` với ASID ấy) —
//!    `add_boot_vspace` **kiểm** duy nhất + khác 0 chứ **không** tự cấp (`vm_take_asid`), để
//!    danh tính VSpace của core khớp danh tính **đã có** trên phần cứng.
//! 3. PA boot **không** bị kế toán vào cửa sổ PA của Untyped (không `vm_untyped_pa_alloc`) và
//!    **không** tiêu byte arena ⇒ `check_bytes`/`untyped_stats` giữ nguyên nghĩa "byte do
//!    Untyped sở hữu". Bù lại `check_objmem` kiểm **căn lề + chồng lấn PA toàn cục** cho cả
//!    Frame boot (xem `single_revoke.rs`), nên không thể cấp trùng PA giữa hai nguồn.
//!
//! # Còn nợ (thuộc `KT-417j` — `D2-267` mục 2)
//!
//! `vm_map`/`vm_pt_map`/`vm_walk`/`vm_protect` mới đọc được Frame boot ở mức **truy vấn PA**;
//! nhánh **map** một Frame boot cần sửa `vm_frame_of_cap`/`vm_map_install`/rollback (5 điểm, liệt
//! kê trong báo cáo spike) — cố ý **không** làm ở đây để giữ 0 đổi ngữ nghĩa `vm_map` hiện có.

use crate::error::{cap_idx, CapId, KError, ObjId, ObjType};
use crate::machine::{BodyRef, Machine};
use crate::observer::CoreObserver;
use crate::spec::RIGHTS_ALL;
use crate::store::KernelStore;
use crate::vm::{VmObjMeta, VmTableOps, OBJ_NONE, PAGE_TABLE_BYTES, VS_NONE};

use super::single::frame_level;

impl<S: KernelStore, O: CoreObserver> Machine<S, O> {
    // ===================================================================== neo object boot (B4)

    /// Neo **một Frame thật** đã tồn tại **ngoài** mọi Untyped (trang kernel tĩnh, MMIO, trang do
    /// loader cấp) vào cây cap/MDB của động cơ.
    ///
    /// Trả cap gốc (chưa nằm trong slot CNode — caller dùng [`Machine::put_cap`]). Object có
    /// `Meta.untyped = None`, `Meta.offset = pa`, `VmObjMeta.size_bits = size_bits`
    /// (xem bảng biểu diễn ở đầu tệp).
    ///
    /// # Lỗi (nguyên tử — không đổi object/cap/byte nào)
    ///
    /// - `size_bits` không thuộc `{12, 21, 30}` ⇒ [`KError::InvalidArgument`];
    /// - `pa` không căn đúng `1 << size_bits`, hoặc `pa + size` tràn `u64`/`usize` ⇒
    ///   [`KError::Alignment`] / [`KError::RangeError`];
    /// - `pa` chồng Frame **sống** khác (bất kể Frame ấy từ Untyped hay từ boot) ⇒
    ///   [`KError::AlreadyMapped`] — **một** luật chồng lấn PA toàn cục;
    /// - hết khe object/cap của store ⇒ [`KError::NotEnoughMemory`].
    pub fn add_boot_frame(&mut self, pa: u64, size_bits: u8) -> Result<CapId, KError> {
        if size_bits > 30 || frame_level(size_bits).is_none() {
            return Err(KError::InvalidArgument);
        }
        let size = 1u64 << size_bits;
        if pa & (size - 1) != 0 {
            return Err(KError::Alignment);
        }
        // `Meta.offset` là `usize` — trên nền 32-bit PA > `u32::MAX` **không** biểu diễn được;
        // fail-closed thay vì cắt im lặng (nền sản phẩm đều 64-bit).
        let offset = usize::try_from(pa).map_err(|_| KError::RangeError)?;
        if pa.checked_add(size).is_none() {
            return Err(KError::RangeError);
        }
        if self.n_objects >= self.objects.len() || self.n_caps >= self.caps.len() {
            return Err(KError::NotEnoughMemory);
        }
        // **Neo lặp cùng một trang boot** (`KT-417j`, phát hiện qua T1 aarch64): nhiều cây cap
        // (`coretest::prepare` + K5 rig `k5user::build_rig` + shellpath) cùng neo **một** trang
        // kernel đã cấp — trả **cap mới cho cùng object** thay vì `AlreadyMapped`. Chồng lấn
        // *khác* PA/cỡ vẫn bị chặn bởi `vm_frame_overlap` bên dưới.
        if let Some(obj) = self.boot_frame_by_pa(pa, size as usize) {
            if self.n_caps >= self.caps.len() {
                return Err(KError::NotEnoughMemory);
            }
            return Ok(self.push_cap(obj, ObjType::Frame, None, RIGHTS_ALL, None));
        }
        if self.vm_frame_overlap(pa, size, OBJ_NONE) {
            return Err(KError::AlreadyMapped);
        }
        let obj = self.push_meta(
            ObjType::Frame,
            None,
            offset,
            size as usize,
            None,
            None,
            0,
            0,
            BodyRef::NONE,
        )?;
        let idx = (obj - 1) as usize;
        let cap = self.push_cap(obj, ObjType::Frame, None, RIGHTS_ALL, None);
        let mut a3 = VmObjMeta::EMPTY;
        a3.size_bits = size_bits;
        a3.cap = cap_idx(cap) as u16;
        a3.owner = VS_NONE;
        self.vm.vm_set_meta(idx, a3);
        Ok(cap)
    }

    /// Neo **một VSpace** có root PageTable **thật** tại `root_pa` (do boot/arch dựng, ví dụ
    /// `satp`/`TTBR0`/`CR3` hiện hành của ảnh kernel) + ASID `asid` vào cây cap/MDB.
    ///
    /// Cấp **hai** object slot (root `PageTable` **nội bộ**, không cap — cùng khuôn `retype_vm`
    /// của VSpace) + **một** cap `VSpace`. Trả cap `VSpace`.
    ///
    /// # Lỗi (nguyên tử)
    ///
    /// - `root_pa` không căn 4 KiB, hoặc `root_pa + 4 KiB` tràn ⇒ [`KError::Alignment`] /
    ///   [`KError::RangeError`];
    /// - `asid == 0` (chưa gán — `check_objmem` từ chối) hoặc `asid` ≥ `VS_NONE - 1` (dải
    ///   ASID của mô hình) ⇒ [`KError::InvalidArgument`];
    /// - `asid` đã thuộc VSpace **sống** khác ⇒ [`KError::Busy`] (mã ABI 14) — không tạo hai
    ///   VSpace cùng ASID (đúng bất biến của `check_objmem`);
    /// - khe object/cap hết, hoặc `vs_slot` chạm sentinel `VS_NONE` (Bẫy C của `D2-266` mục 3) ⇒
    ///   [`KError::NotEnoughMemory`].
    pub fn add_boot_vspace(&mut self, root_pa: u64, asid: u16) -> Result<CapId, KError> {
        if root_pa & (u64::from(PAGE_TABLE_BYTES) - 1) != 0 {
            return Err(KError::Alignment);
        }
        let offset = usize::try_from(root_pa).map_err(|_| KError::RangeError)?;
        if root_pa.checked_add(u64::from(PAGE_TABLE_BYTES)).is_none() {
            return Err(KError::RangeError);
        }
        // `asid = 0` = chưa gán (KS_ASID_NONE); `255` (VS_NONE) là sentinel của `owner: u8`.
        if asid == 0 || asid >= u16::from(VS_NONE) {
            return Err(KError::InvalidArgument);
        }
        // **Bẫy C** — `VmObjMeta.owner: u8` dùng `VS_NONE = 255`; khe 255 không bao giờ là VSpace.
        let vs_slot = self.n_objects + 1;
        if self.n_objects + 2 > self.objects.len()
            || self.n_caps >= self.caps.len()
            || vs_slot >= usize::from(VS_NONE)
        {
            return Err(KError::NotEnoughMemory);
        }
        // **Neo lặp cùng VSpace boot** (`KT-417j`): `coretest` + `shellpath` cùng dựng một
        // VSpace đại diện của ảnh — cùng (root_pa, asid) ⇒ trả cap mới cho cùng object; cùng
        // `asid` nhưng **root khác** vẫn `Busy` (bất biến của `check_objmem`).
        if let Some(vs) = self.boot_vspace_by_root_asid(root_pa, asid) {
            if self.n_caps >= self.caps.len() {
                return Err(KError::NotEnoughMemory);
            }
            return Ok(self.push_cap(vs, ObjType::VSpace, None, RIGHTS_ALL, None));
        }
        if self.vm_asid_live(asid) {
            return Err(KError::Busy);
        }
        let root = self.push_meta(
            ObjType::PageTable,
            None,
            offset,
            PAGE_TABLE_BYTES as usize,
            None,
            None,
            0,
            0,
            BodyRef::NONE,
        )?;
        let root_idx = (root - 1) as usize;
        let vs = self.push_meta(ObjType::VSpace, None, 0, 0, None, None, 0, 0, BodyRef::NONE)?;
        let vs_idx = (vs - 1) as usize;
        let cap = self.push_cap(vs, ObjType::VSpace, None, RIGHTS_ALL, None);
        let mut root_a3 = VmObjMeta::EMPTY;
        // **`KT-448`** — **không** `as u8`: pre-check `vs_slot >= VS_NONE` ở trên đã bảo đảm miền,
        // và `try_from` biến bất biến đó thành **kiểm máy** (bỏ pre-check ⇒ lỗi có tên, không cắt
        // bit). `owner` là trường `u8` của bảng VM (sentinel `VS_NONE = 255`).
        root_a3.owner = u8::try_from(vs_idx).map_err(|_| KError::NotEnoughMemory)?;
        self.vm.vm_set_meta(root_idx, root_a3);
        let mut vs_a3 = VmObjMeta::EMPTY;
        vs_a3.root = root_idx as u16;
        vs_a3.asid = asid;
        vs_a3.cap = cap_idx(cap) as u16;
        vs_a3.owner = VS_NONE;
        self.vm.vm_set_meta(vs_idx, vs_a3);
        Ok(cap)
    }

    /// Object `Frame` **boot** sống đúng `(pa, size)` — nguồn cho tính idempotent của
    /// [`Self::add_boot_frame`] (`KT-417j`).
    fn boot_frame_by_pa(&self, pa: u64, size: usize) -> Option<ObjId> {
        let mut i = 0usize;
        while i < self.n_objects {
            let m = &self.objects[i];
            if self.vmo_alive(i)
                && m.ty == ObjType::Frame
                && m.untyped.is_none()
                && m.offset == pa as usize
                && m.len == size
            {
                return Some((i + 1) as ObjId);
            }
            i += 1;
        }
        None
    }

    /// `VSpace` **boot** sống có `(root_pa, asid)` — nguồn cho tính idempotent của
    /// [`Self::add_boot_vspace`] (`KT-417j`).
    fn boot_vspace_by_root_asid(&self, root_pa: u64, asid: u16) -> Option<ObjId> {
        let mut i = 0usize;
        while i < self.n_objects {
            if self.vmo_alive(i) && self.objects[i].ty == ObjType::VSpace {
                let a3 = self.vm_a3(i);
                if a3.asid == asid && self.objects[usize::from(a3.root)].offset == root_pa as usize
                {
                    return Some((i + 1) as ObjId);
                }
            }
            i += 1;
        }
        None
    }

    /// `true` ⇔ `asid` đã thuộc **VSpace sống** nào đó (cùng luật với `check_objmem`).
    pub fn vm_asid_live(&self, asid: u16) -> bool {
        if asid == 0 {
            return false;
        }
        let mut i = 0usize;
        while i < self.n_objects {
            if self.vmo_alive(i)
                && self.objects[i].ty == ObjType::VSpace
                && self.vm_a3(i).asid == asid
            {
                return true;
            }
            i += 1;
        }
        false
    }
}
