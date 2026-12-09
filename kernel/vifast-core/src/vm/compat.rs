// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-417i`** (`D2-267` mục 2 — gộp **nguyên** `spike/kt417i-a` @`35f296d9`) — các phép **còn
//! thiếu** mà `KT-417i` cần, tương đương **ngữ nghĩa**
//! engine cũ (`vm/mod.rs` + `vm/check.rs` + `vm/vspace.rs`) nhưng chạy trên **một** cây
//! Cap/MDB của [`Machine<S, O>`] (`S::Vm` + `Meta` + `Cap`) và nhận `arch: &mut impl ArchVmOps`
//! khi phải chạm PTE/PA.
//!
//! # Vì sao **chỉ thêm**, 0 đụng call-site
//!
//! `KT-417i` (`D2-267` mục 2) chỉ **thêm** API + test host: **0** sửa call-site, **0** đổi hành
//! vi engine đang chạy — engine cũ [`super::Machine`] (`vm::Machine<A>`) vẫn nguyên vẹn tới
//! `KT-417k` xoá nó. Nhờ vậy khi `KT-417j` mở (migrate đường sản phẩm) chỉ còn **đổi tên gọi**,
//! không phải viết lại động cơ.
//!
//! # Bảng phép ↔ engine cũ
//!
//! | Phép (tệp này) | Engine cũ | Ghi chú |
//! |---|---|---|
//! | [`Machine::retype_vm_cap`] | `Machine::retype` (nguồn `CapId`) | nguồn là **cap**, không phải `SlotRef`; gọi chung thân `retype_vm_from_cap` (nội bộ) với `retype_vm` (`KT-417h`) |
//! | [`Machine::revoke_cap_with_vm`] | `Machine::revoke` | **không** gọi/không sửa `Machine::revoke`; teardown VM trên `S::Vm` |
//! | [`Machine::protect`] | `vspace.rs::protect` | W^X **toàn cục** trên phần còn lại của Frame |
//! | [`Machine::obj_stats`] / [`Machine::check_objmem_stats`] | `check.rs::check_objmem` (trả `ObjStats`) | `check_objmem` của `KT-417h` **giữ nguyên** `Result<(), KError>`; stats đi cửa riêng |
//! | [`Machine::counts`] | `check.rs::counts` | dùng lại [`ObjCounts`] của engine cũ (cùng nghĩa) |
//! | `cap_kind`/`cap_key`/`frame_*`/`vspace_*`/`untyped_stats`/`frame_budget` | `check.rs` §truy vấn | xem “khác biệt” dưới |
//! | [`Machine::read_phys_u64`] / [`Machine::write_phys_u64`] | `check.rs` cùng tên | qua `ArchVmOps`/`PhysMem`, **0** `unsafe` |
//! | [`Machine::flush_pending`] / [`Machine::drain_flushes`] / [`Machine::pending_flushes`] | `Machine::flush_pending`/`drain_flushes` | arch **kéo** hàng flush của `S::Vm` |
//!
//! # Khác biệt **có chủ đích** so với engine cũ (và vì sao)
//!
//! 1. **Kiểu tên**: engine mới dùng [`ObjType`] (16 loại ABI) thay `ObjKind` (4 loại) ⇒
//!    [`Machine::cap_kind`] trả `ObjType`; so sánh với `ObjType::Frame` thay `ObjKind::Frame`.
//! 2. **`cap_key`**: engine cũ cấp một `id: u32` riêng cho object (`take_id`) và cap sao lại ⇒
//!    “key tối thiểu”. Engine mới **không** có bảng id thứ hai: danh tính object là `ObjId`
//!    (`u32`, 1-based, **không tái dùng** — cùng bất biến của sim) ⇒ [`Machine::cap_key`] trả
//!    **`ObjId`** của object sau cap. Cùng mục đích (định danh ổn định, không tái dùng), **0**
//!    trường mới ⇒ 0 byte tăng (`Meta` 48 B / `Cap` 32 B / `Machine` 179.824 B giữ nguyên).
//! 3. **`revoke_cap_with_vm`** chỉ nhận **bốn** loại VM (`Untyped`/`VSpace`/`Frame`/`PageTable`);
//!    loại khác ⇒ [`KError::WrongObjectType`] **trước** mọi thay đổi. Engine cũ không có loại
//!    khác trong bảng cap nên không phải quyết; engine mới có 16 loại nên fail-closed thay vì
//!    giết cap của TCB một cách im lặng.
//! 4. **`arch` là tham số**: engine cũ giữ `arch` **trong** `Machine<A>`; engine mới **không**
//!    sở hữu cửa phần cứng (nó là tham số của `KT-417h`) ⇒ mọi phép chạm PTE/PA/flush nhận
//!    `arch` tường minh. Đây chính là hệ quả của `B1` (`SyscallEnv`) mà `KT-417i` đang chờ quyết.
//! 5. **Mã lỗi**: engine cũ có `ObjError::{Corrupt, NoSlots}` (**không** phải mã ABI). Lượt này
//!    **không** thêm mã `KError` nào (giữ 19 mã ABI): trạng thái cấu trúc hỏng ⇒
//!    [`KError::IllegalOperation`]/[`KError::RangeError`] **đúng như `check_objmem` của
//!    `KT-417h`** đang dùng; hết slot ⇒ [`KError::NotEnoughMemory`]. Một nguồn mã lỗi, không
//!    bảng thứ hai.
//! 6. **`protect` không panic**: engine cũ trừ trực tiếp `mapped_w - old.write`; lượt này dùng
//!    `saturating_sub`/`saturating_add` ⇒ **cùng kết quả** trên trạng thái hợp lệ, nhưng một
//!    `VmObjMeta` hỏng không làm panic (core `forbid(unsafe_code)` + 0 panic mới).
//! 7. **`untyped_stats`/`frame_budget` vẫn đòi `RIGHT_WRITE`** như engine cũ: cả hai dùng chung
//!    [`Machine::vm_untyped_cap`] (một cửa kiểm quyền, không hai luật). Đây là **parity**, không
//!    phải lựa chọn mới.
//! 8. **`drain_flushes` nhận `impl FnMut`** (như engine cũ) nhưng **không** đọc bảng flush trực
//!    tiếp: bảng nằm trong `S::Vm`, nên đi qua
//!    [`VmTableOps::vm_drain_flushes`] (một cửa hẹp, `dyn FnMut` — không cấp phát).
//!
//! Mọi hàm `no_std`, **0 `unsafe`**, **0** cấp phát động, **0** global `static`, **0** `unwrap`
//! mới; mọi lỗi **nguyên tử** (kiểm trước khi ghi) như `KT-417h`.

use vifast_pte::{walk_shape, PTE_LEVELS, PTE_PPN_SHIFT, PTE_VALID};

use super::{
    ArchVmOps, FlushRequest, FrameBudget, MapFlags, ObjCounts, UntypedStats, VmMapping, VmTableOps,
    OBJ_NONE, PAGE_TABLE_BYTES, VS_NONE,
};
use crate::error::{cap_new, CapId, KError, ObjId, ObjType};
use crate::machine::Machine;
use crate::observer::CoreObserver;
use crate::store::KernelStore;

/// Ảnh chụp **thống kê bộ nhớ/đối tượng** của động cơ VM trên `Machine<S, O>` — tương đương
/// `vm::ObjStats` (engine cũ) nhưng cho engine mới.
///
/// Tên khác `ObjStats` vì engine cũ **còn sống** tới `KT-417k`: hai kiểu cùng tên trong cùng
/// module `vm` sẽ đụng nhau, và `KT-417k` chỉ phải xoá **một** trong hai.
///
/// Khác `ObjStats` ở hai trường: `flushes` (số yêu cầu xả TLB **đang chờ** — engine cũ không đếm
/// trong stats) thay cho `walked`/`orphans` (hai phép **đi PTE**/soát cấu trúc, cần `arch` hoặc
/// là phần của `check_objmem` — không làm trong một hàm **thuần đếm**).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ObjMemStats {
    /// Bộ đếm object/cap/mapping (cùng kiểu [`ObjCounts`] của engine cũ).
    pub counts: ObjCounts,
    /// Số yêu cầu xả TLB **đang chờ** trong hàng của `S::Vm` (arch chưa kéo).
    pub flushes: usize,
    /// `Σ capacity` arena của mọi Untyped của bảng VM.
    pub bytes_cap: usize,
    /// `Σ len` object sống **tiêu byte arena** (Frame **không** tiêu — nhãn PA `D2-66`).
    pub bytes_used: usize,
    /// `bytes_cap − bytes_used` (gồm hole + đuôi chưa chạm).
    pub bytes_free: usize,
}

impl<S: KernelStore, O: CoreObserver> Machine<S, O> {
    // ================================================================== Retype (nguồn là cap)

    /// Cấp **một** object VM (`Frame`/`PageTable`/`VSpace`) từ **cap** nguồn `Untyped` — cùng
    /// thân với [`Machine::retype_vm`] (đường `SlotRef` của `KT-417h`), nên **cùng** ngữ nghĩa,
    /// cùng mã lỗi và cùng tính nguyên tử; chỉ khác **cửa vào**.
    ///
    /// Dùng khi caller đã có `CapId` trong tay (đường `invoke`/`SyscallEnv` của `KT-417j`)
    /// nhưng không có `SlotRef` (cap gốc của kernel, cap vừa `mint` chưa đặt vào slot…).
    ///
    /// Fail-closed **như `KT-417h`** — mọi phép kiểm nằm ở `retype_vm_from_cap` (nội bộ, dùng chung với `retype_vm`):
    /// cap chết/ngoài dải ⇒ [`KError::InvalidCapability`]; cap không phải `Untyped` ⇒
    /// [`KError::WrongObjectType`]; thiếu `RIGHT_WRITE` ⇒ [`KError::InsufficientRights`];
    /// `size_bits` sai ⇒ [`KError::InvalidArgument`]; loại không phải VM ⇒
    /// [`KError::NotSupported`]; hết slot/byte ⇒ [`KError::NotEnoughMemory`]/[`KError::RangeError`].
    /// Lỗi ⇒ **không** đổi object/byte/cap nào.
    pub fn retype_vm_cap(
        &mut self,
        arch: &mut impl ArchVmOps,
        src: CapId,
        ty: ObjType,
        size_bits: u32,
    ) -> Result<CapId, KError> {
        self.retype_vm_from_cap(arch, src, ty, size_bits)
    }

    /// **`KT-420c` (`D2-269` Q2)** — cấp object VM từ `Untyped` **đứng sau một object VM** (không
    /// cần cap `Untyped` trong CSpace): nguồn là `Meta.untyped` của chính `owner` — đúng nguồn mà
    /// động cơ dùng để cấp bảng trang cho VSpace ([`Self::vm_vspace_untyped`], `D2-266` Bẫy B).
    ///
    /// Dùng cho `Tcb.Exec`: Frame/trang của ảnh mới cấp từ `Untyped` **của VSpace đích** (thay vì
    /// đòi tham số `Untyped` thứ tư — `D2-99(f)` cấm `Untyped+offset` trong chữ ký ABI).
    ///
    /// Fail-closed: `owner` sống và thuộc `{VSpace, PageTable, Frame}`; object **boot**
    /// (`Meta.untyped == None`) ⇒ [`KError::IllegalOperation`]; Untyped chưa đăng ký bảng VM ⇒
    /// cùng mã. Hết byte/slot ⇒ [`KError::NotEnoughMemory`]. Lỗi ⇒ **không** đổi object/byte/cap.
    pub fn retype_vm_beside(
        &mut self,
        arch: &mut impl ArchVmOps,
        owner: ObjId,
        ty: ObjType,
        size_bits: u32,
    ) -> Result<CapId, KError> {
        let cap = self.untyped_cap_of_object(owner)?;
        let created = self.retype_vm_from_cap(arch, cap, ty, size_bits)?;
        // **`KT-420c`** — đánh dấu **sở hữu** cho `Frame` do cửa này cấp: `A3.owner = <slot
        // VSpace>` (trường đã có, `VmObjMeta` **không** đổi kích thước). Nhờ đó teardown của
        // VSpace biết chính xác Frame nào **do nó** cấp để trả PA (`F4`), không đoán qua cap
        // slot (cap nội bộ có thể bị tái dùng id). `PageTable` giữ nguyên nghĩa `owner` cũ.
        if ty == ObjType::Frame {
            if let (Ok(idx), Ok(f_obj)) = (self.object_index(owner), self.cap_obj(created)) {
                if let (Ok((vs_idx, _, _)), Ok(f_idx)) =
                    (self.vm_vspace_of_index(idx), self.object_index(f_obj))
                {
                    let mut a3 = self.vm_a3(f_idx);
                    a3.owner = vs_idx;
                    self.vm.vm_set_meta(f_idx, a3);
                }
            }
        }
        Ok(created)
    }

    /// Cap `Untyped` **sống** (có `RIGHT_WRITE`) của Untyped đứng sau object `owner` — cửa hẹp để
    /// [`Self::retype_vm_beside`] dùng **đúng** thân `retype_vm_from_cap` (một nguồn ngữ nghĩa).
    ///
    /// `owner` phải là object VM **cấp từ Untyped** (không phải object boot/harness — chúng không
    /// có nguồn byte để cấp thêm). Không tìm được cap sống (mọi cap của Untyped đã bị xoá) ⇒
    /// [`KError::IllegalOperation`] — không tự dựng cap mới (`root_cap` có thể panic khi bảng đầy,
    /// không dùng trong đường invocation).
    pub fn untyped_cap_of_object(&self, owner: ObjId) -> Result<CapId, KError> {
        if owner == 0 {
            return Err(KError::WrongObjectType);
        }
        let idx = self.object_index(owner)?;
        if !self.vmo_alive(idx) {
            return Err(KError::InvalidCapability);
        }
        let meta = self.objects[idx];
        if !matches!(
            meta.ty,
            ObjType::VSpace | ObjType::PageTable | ObjType::Frame
        ) {
            return Err(KError::WrongObjectType);
        }
        let u_obj = meta.untyped.ok_or(KError::IllegalOperation)?;
        let u_idx = usize::from(u_obj);
        if !self.vmo_alive(u_idx) || self.objects[u_idx].ty != ObjType::Untyped {
            return Err(KError::IllegalOperation);
        }
        // `ObjId` là chỉ số **1-based** (`push_meta`: `idx = obj - 1`).
        let obj: ObjId = (u_idx + 1) as ObjId;
        let mut index = 1usize;
        while index <= self.n_caps {
            // **`KT-469b`** — danh tính đầy đủ = (chỉ số ô, thế hệ ô): quét thẳng bảng, không
            // dựng `CapId` chỉ có chỉ số (sẽ bị `cap()` từ chối ở ô đã tái chế).
            let c = &self.caps[index - 1];
            if c.alive()
                && c.obj == obj
                && c.ty == ObjType::Untyped
                && c.rights & crate::spec::RIGHT_WRITE != 0
            {
                return Ok(cap_new(index, c.gen));
            }
            index += 1;
        }
        Err(KError::IllegalOperation)
    }

    /// `(maps, mapped_w, mapped_x)` của **Frame** có danh tính object `obj` (`KT-417k`: cửa hẹp
    /// cho `mem_bridge::release`, nơi cap đã bị xoá sau khi chuyển cho client nên không còn
    /// `CapId` sống để hỏi).
    pub fn frame_counts_by_obj(&self, obj: ObjId) -> Result<(u16, u16, u16), KError> {
        let idx = self.vm_frame_index_by_obj(obj)?;
        let a3 = self.vm_a3(idx);
        Ok((a3.maps, a3.mapped_w, a3.mapped_x))
    }

    /// Thu hồi **Frame** theo danh tính object (`KT-417k`): trả byte PA + đánh dấu object chết,
    /// **không** cần cap sống. Từ chối khi Frame còn mapping (`HasChildren`) hoặc còn cap
    /// (`IllegalOperation`) — cùng điều kiện tiên quyết của `revoke_cap_with_vm`, nhưng dùng được
    /// sau khi cap đã bị `delete`/chuyển hết.
    pub fn drop_frame_obj(&mut self, obj: ObjId) -> Result<(), KError> {
        let idx = self.vm_frame_index_by_obj(obj)?;
        if self.vm_a3(idx).maps != 0 {
            return Err(KError::HasChildren);
        }
        if self.live_caps_of(obj) != 0 {
            return Err(KError::IllegalOperation);
        }
        self.vm_free_frame(idx)
    }

    /// Object slot của **Frame** có danh tính `obj` (fail-closed như `frame_by_obj`).
    pub(crate) fn vm_frame_index_by_obj(&self, obj: ObjId) -> Result<usize, KError> {
        if obj == 0 {
            return Err(KError::WrongObjectType);
        }
        let idx = usize::try_from(obj - 1).map_err(|_| KError::WrongObjectType)?;
        if !self.vmo_alive(idx) || self.objects[idx].ty != ObjType::Frame {
            return Err(KError::WrongObjectType);
        }
        Ok(idx)
    }

    /// **`KT-417k`** — dọn **sạch** một Untyped VM về đúng trạng thái ngay sau
    /// [`Machine::add_vm_untyped`]: byte arena = 0, PA window = 0, **không** object/cap/mapping
    /// nào của nó còn sống. Cap gốc **sống lại** (như `Revoke` Untyped §4.2).
    ///
    /// Vì sao cần thêm cửa này (không dùng `revoke_cap_with_vm`): `obj::init()` của ảnh kiểm gọi
    /// lại nhiều lần trong **cùng** một boot và các suite ktest cũ dựa vào `Machine::reset()` của
    /// động cơ cũ (xoá **toàn bộ** bảng). `revoke_cap_with_vm` cố ý **từ chối** Frame còn mapping
    /// (giữ bất biến "không thu hồi Frame đang dùng") — đúng cho đường sản phẩm, nhưng để lại
    /// object sống trong khi watermark reset ⇒ lần cấp sau **chồng byte**.
    ///
    /// Cửa này gỡ **mọi** mapping tham chiếu object của Untyped trước, rồi thu hồi bảng/Frame,
    /// rồi đánh dấu chết mọi object của Untyped + giết cap mồ côi. **Chỉ** dùng cho reset của
    /// ảnh kiểm (`obj::init` lặp); đường sản phẩm vẫn đi `revoke_cap_with_vm`.
    pub fn vm_reset_untyped(
        &mut self,
        arch: &mut impl ArchVmOps,
        cap: CapId,
    ) -> Result<(), KError> {
        let (u_obj, u, region, _capacity, _rights) = self.vm_untyped_cap(cap)?;
        // 1) Gỡ **mọi** mapping có Frame hoặc VSpace thuộc Untyped này (không cần PTE: cả hai
        //    phía đều sắp chết; chỉ cần bảng mapping không còn trỏ object chết).
        let mut k = 0usize;
        while k < self.vm.vm_mappings() {
            let Some(mut map) = self.vm.vm_mapping(k) else {
                break;
            };
            if map.live {
                let frame_u = self.objects[usize::from(map.frame)].untyped;
                let vs_u = self.objects[usize::from(map.vspace)].untyped;
                if frame_u.map(usize::from) == Some(u_obj) || vs_u.map(usize::from) == Some(u_obj) {
                    map.live = false;
                    self.vm.vm_set_mapping(k, map);
                }
            }
            k += 1;
        }
        // 1b) **`KT-419b`** — gỡ mapping IO trỏ Frame của Untyped + giải phóng `IOSpace` của nó
        // (slot bảng IOVA) **trước** khi object bị đánh dấu chết.
        self.io_teardown_untyped(arch, u_obj)?;
        // 2) Đánh dấu chết **mọi** object của Untyped (bảng + Frame), xoá A3.
        let mut i = 0usize;
        while i < self.n_objects {
            if self.vmo_alive(i) && self.objects[i].untyped.map(usize::from) == Some(u_obj) {
                self.vm_drop_object(i);
            }
            i += 1;
        }
        // 3) Cap trỏ object vừa chết ⇒ chết theo (không cap nào trỏ object chết), rồi reset sổ.
        self.vm_kill_orphan_caps();
        self.vm.vm_untyped_reset(usize::from(u));
        self.regions[region].reset();
        self.vm_sync_region(usize::from(u));
        Ok(())
    }

    // ============================================================ Revoke (cap + teardown VM)

    /// `Revoke` **một** cap trên động cơ VM: teardown mọi `VSpace`/`Frame`/`PageTable` trong cây
    /// MDB của cap rồi trả byte/PA về Untyped — tương đương nhánh `Machine::revoke` của engine
    /// cũ nhưng **có `arch`** và chạy trên bảng của `S::Vm`.
    ///
    /// **Không** gọi và **không** sửa `Machine::revoke` (Bẫy A của `D2-266` mục 3): đây là cửa
    /// thứ hai cho đường VM, đúng khuôn [`Machine::revoke_with_vm`] của `KT-417h` nhưng nhận
    /// **cap** thay vì `(cnode, slot)`.
    ///
    /// Kiểm **trước** mọi thay đổi (nguyên tử, như `Machine::revoke` cũ):
    ///
    /// - `Frame` còn mapping ⇒ [`KError::HasChildren`];
    /// - `PageTable` đang thuộc một `VSpace` (`owner != VS_NONE`) ⇒ [`KError::HasChildren`];
    /// - hàng flush không đủ chỗ cho số `VSpace` sẽ teardown ⇒ [`KError::NotEnoughMemory`];
    /// - loại **không** phải bốn loại VM ⇒ [`KError::WrongObjectType`] (khác biệt #3 ở đầu tệp).
    ///
    /// Trả **số cap con** bị xoá (như [`Machine::revoke_with_vm`]); cap gốc của `Untyped` **vẫn
    /// sống** và dùng lại được (thiết kế §4.2), cap gốc của `VSpace`/`Frame`/`PageTable` chết
    /// theo object — sau đó mọi cap còn sống trỏ object đã chết đều bị giết
    /// (`vm_kill_orphan_caps`) để bất biến “cap không bao giờ trỏ object chết” của `check_caps`
    /// giữ nguyên.
    pub fn revoke_cap_with_vm(
        &mut self,
        arch: &mut impl ArchVmOps,
        cap: CapId,
    ) -> Result<usize, KError> {
        let c = self.cap(cap)?;
        if !c.alive() {
            return Err(KError::InvalidCapability);
        }
        let ty = c.ty;
        let idx = self.object_index(c.obj)?;
        if !self.vmo_alive(idx) {
            return Err(KError::InvalidCapability);
        }
        match ty {
            ObjType::Frame => {
                if self.vm_a3(idx).maps != 0 {
                    return Err(KError::HasChildren);
                }
            }
            ObjType::PageTable => {
                if self.vm_a3(idx).owner != VS_NONE {
                    return Err(KError::HasChildren);
                }
            }
            ObjType::VSpace => {
                if self.vm.vm_flushes() + 1 > self.vm.vm_flush_capacity() {
                    return Err(KError::NotEnoughMemory);
                }
            }
            // **`KT-419b`** — `IOSpace`: không cần hàng flush/arch; teardown ở
            // `revoke_vm_tree` (nhánh `IOSpace`) rồi giết cap gốc như VSpace/PageTable.
            ObjType::IOSpace => {}
            ObjType::Untyped => {
                // Nguyên tử: đếm `VSpace` của **đúng** Untyped này (mỗi teardown một `sfence`).
                let mut n_vs = 0usize;
                let mut i = 0usize;
                while i < self.n_objects {
                    if self.objects[i].alive
                        && self.objects[i].ty == ObjType::VSpace
                        && self.objects[i].untyped.map(usize::from) == Some(idx)
                    {
                        n_vs += 1;
                    }
                    i += 1;
                }
                if self.vm.vm_flushes() + n_vs > self.vm.vm_flush_capacity() {
                    return Err(KError::NotEnoughMemory);
                }
            }
            _ => return Err(KError::WrongObjectType),
        }
        // **`KT-417k`** — cửa **nền tảng** (`revoke_cap_with_vm`) thu hồi **cả object** của cap
        // Frame/PageTable/VSpace (đúng `revoke` của engine cũ), nên tự teardown + giết cap gốc;
        // còn `CNode.Revoke` (`revoke_one_with_vm`) **giữ** cap gốc của ba loại đó. Untyped giữ
        // nguyên đường `revoke_one_with_vm` (teardown cả cây, **giữ** cap gốc — `§4.2`).
        let deleted = if ty == ObjType::Untyped {
            self.revoke_one_with_vm(arch, cap)?
        } else {
            let d = self.revoke_children(cap, &mut *arch)?;
            self.revoke_vm_tree(arch, cap)?;
            self.vm_kill_cap(cap);
            d
        };
        // Bất biến `check_caps`: không cap nào trỏ object **đã chết**. Cap khác (nếu có) trỏ cùng
        // object phải chết theo.
        self.vm_kill_orphan_caps();
        Ok(deleted)
    }

    // ==================================================================== Protect (quyền)

    /// Đổi **cờ quyền** của một mapping đã có — port `vspace.rs:563` của engine cũ sang bảng của
    /// `S::Vm` (cùng thứ tự kiểm, cùng mã lỗi).
    ///
    /// Kiểm **trước** mọi thay đổi (nguyên tử):
    ///
    /// - cờ hợp lệ (`is_valid`: có ít nhất một quyền và `W ⇒ R`) ⇒ [`KError::InvalidArgument`];
    /// - `W|X` trên **một** mapping, `Device+EXEC`, và **W^X toàn cục** trên **phần còn lại**
    ///   của Frame (D2-67) ⇒ [`KError::WxViolation`] — đây là lý do phải trừ phần đóng góp của
    ///   **mapping cũ** trước khi soát;
    /// - `va` chưa map trong `vspace` ⇒ [`KError::NotMapped`];
    /// - hàng flush không đủ một slot ⇒ [`KError::NotEnoughMemory`].
    ///
    /// Ghi PTE lá **giữ nguyên PA** (`frame_pa` lấy từ chính PTE đang có, như engine cũ), cập
    /// nhật `Frame.{mapped_w,mapped_x,mapped_device}`, cập nhật bảng mapping và đẩy **một**
    /// yêu cầu `sfence.vma va, asid` (`FlushRequest::Page`) cho arch kéo sau.
    pub fn protect(
        &mut self,
        arch: &mut impl ArchVmOps,
        vspace: CapId,
        va: u64,
        flags: MapFlags,
    ) -> Result<(), KError> {
        let (vs_idx, root_pa, asid) = self.vm_vspace_of_cap(vspace)?;
        if !flags.is_valid() {
            return Err(KError::InvalidArgument);
        }
        if flags.device && flags.exec {
            return Err(KError::WxViolation);
        }
        // KT-55: `protect` sang `W|X` trên **một** mapping cũng phá W^X.
        if flags.write && flags.exec {
            return Err(KError::WxViolation);
        }
        let slot = self.vm_find_mapping(vs_idx, va).ok_or(KError::NotMapped)?;
        if self.vm.vm_flushes() + 1 > self.vm.vm_flush_capacity() {
            return Err(KError::NotEnoughMemory);
        }
        let map = self.vm.vm_mapping(slot).ok_or(KError::RangeError)?;
        let fr_idx = usize::from(map.frame);
        if !self.vmo_alive(fr_idx) || self.objects[fr_idx].ty != ObjType::Frame {
            return Err(KError::IllegalOperation);
        }
        let a3 = self.vm_a3(fr_idx);
        let old = map.flags;
        let rest_w = a3.mapped_w.saturating_sub(u16::from(old.write));
        let rest_x = a3.mapped_x.saturating_sub(u16::from(old.exec));
        if flags.write && rest_x > 0 {
            return Err(KError::WxViolation);
        }
        if flags.exec && rest_w > 0 {
            return Err(KError::WxViolation);
        }
        // KT-56: bất biến **Device toàn cục** cũng phải giữ khi `protect`.
        let rest_dev = a3.mapped_device.saturating_sub(u16::from(old.device));
        if flags.exec && rest_dev > 0 {
            return Err(KError::WxViolation);
        }
        if flags.device && rest_x > 0 {
            return Err(KError::WxViolation);
        }
        let level = map.level;
        let indices = walk_shape(va).indices();
        let mut table = root_pa;
        for lvl in (level + 1..PTE_LEVELS as u8).rev() {
            let index = indices[PTE_LEVELS - 1 - lvl as usize] as usize;
            let raw = arch.pte_load(table, index).ok_or(KError::RangeError)?;
            if raw & PTE_VALID == 0 {
                return Err(KError::NotMapped);
            }
            table = (raw >> PTE_PPN_SHIFT) << 12;
        }
        let leaf_index = indices[PTE_LEVELS - 1 - level as usize] as usize;
        let raw = arch.pte_load(table, leaf_index).ok_or(KError::RangeError)?;
        if raw & PTE_VALID == 0 {
            return Err(KError::NotMapped);
        }
        let frame_pa = (raw >> PTE_PPN_SHIFT) << 12;
        let pte = ((frame_pa >> 12) << PTE_PPN_SHIFT) | flags.bits();
        if !arch.pte_store(table, leaf_index, pte) {
            return Err(KError::RangeError);
        }
        let mut f = a3;
        f.mapped_w = f
            .mapped_w
            .saturating_sub(u16::from(old.write))
            .saturating_add(u16::from(flags.write));
        f.mapped_x = f
            .mapped_x
            .saturating_sub(u16::from(old.exec))
            .saturating_add(u16::from(flags.exec));
        f.mapped_device = f
            .mapped_device
            .saturating_sub(u16::from(old.device))
            .saturating_add(u16::from(flags.device));
        self.vm.vm_set_meta(fr_idx, f);
        self.vm.vm_set_mapping(
            slot,
            VmMapping {
                live: true,
                vspace: vs_idx,
                frame: map.frame,
                va,
                level,
                flags,
            },
        );
        if !self.vm.vm_push_flush_page(asid, va) {
            // Đã kiểm sức chứa **trước** khi ghi ⇒ không thể tới đây; trả lỗi thay vì im lặng.
            return Err(KError::NotEnoughMemory);
        }
        Ok(())
    }

    // ================================================================== Thống kê bộ nhớ

    /// **Bộ đếm nhanh** (không kiểm bất biến) — tương đương `counts()` của engine cũ, dùng lại
    /// [`ObjCounts`] (cùng tên/nghĩa: `page_tables` gồm root + bảng nội bộ của `VSpace`).
    pub fn counts(&self) -> ObjCounts {
        let mut out = ObjCounts {
            untypeds: self.vm.vm_untyped_count(),
            ..ObjCounts::default()
        };
        let mut i = 0usize;
        while i < self.n_objects {
            if self.objects[i].alive {
                out.objects += 1;
                match self.objects[i].ty {
                    ObjType::PageTable => out.page_tables += 1,
                    ObjType::Frame => out.frames += 1,
                    ObjType::VSpace => out.vspaces += 1,
                    _ => {}
                }
            }
            i += 1;
        }
        let mut c = 0usize;
        while c < self.n_caps {
            if self.caps[c].alive() {
                out.caps += 1;
            }
            c += 1;
        }
        let mut k = 0usize;
        while k < self.vm.vm_mappings() {
            if self.vm.vm_mapping(k).map(|m| m.live) == Some(true) {
                out.mappings += 1;
            }
            k += 1;
        }
        out
    }

    /// Ảnh chụp thống kê **thuần đếm** (không kiểm bất biến, không cần `arch`): object/cap/
    /// mapping/flush/byte của bảng `S::Vm`.
    ///
    /// Byte kế toán giống engine cũ: `capacity` = `Σ` cỡ arena của mọi Untyped; `used` = `Σ len`
    /// object sống **tiêu byte arena** (Frame **không** tiêu — nhãn PA `D2-66`); `free` =
    /// `capacity − used` (gồm hole + đuôi). Muốn **kiểm** bất biến thì dùng
    /// [`Machine::check_objmem`] (giữ nguyên `Result<(), KError>`) hoặc
    /// [`Machine::check_objmem_stats`].
    pub fn obj_stats(&self) -> ObjMemStats {
        let counts = self.counts();
        let mut bytes_cap = 0usize;
        let mut bytes_used = 0usize;
        let mut u = 0usize;
        while u < self.vm.vm_untyped_count() {
            bytes_cap += self.vm.vm_untyped_capacity(u) as usize;
            let u_obj = usize::from(self.vm.vm_untyped_object(u));
            let mut i = 0usize;
            while i < self.n_objects {
                if self.objects[i].alive
                    && self.objects[i].ty != ObjType::Untyped
                    && self.objects[i].ty != ObjType::Frame
                    && self.objects[i].untyped.map(usize::from) == Some(u_obj)
                {
                    bytes_used += self.objects[i].len;
                }
                i += 1;
            }
            u += 1;
        }
        ObjMemStats {
            counts,
            flushes: self.vm.vm_flushes(),
            bytes_cap,
            bytes_used,
            bytes_free: bytes_cap.saturating_sub(bytes_used),
        }
    }

    /// Soát bất biến rồi trả thống kê: [`Machine::check_objmem`] (giữ nguyên chữ ký
    /// `Result<(), KError>`) **+** [`Machine::obj_stats`]. Lỗi của `check_objmem` đi nguyên mã
    /// (`RangeError`/`IllegalOperation`/`WxViolation`/`AlreadyMapped`/`InvalidCapability`/…).
    pub fn check_objmem_stats(&self) -> Result<ObjMemStats, KError> {
        self.check_objmem()?;
        Ok(self.obj_stats())
    }

    // ============================================================== Truy vấn thuần (đọc)

    /// Loại object của một cap (**khác biệt #1**: trả [`ObjType`] thay `ObjKind`).
    ///
    /// Cap chết/ngoài dải ⇒ [`KError::InvalidCapability`]; cap sống nhưng object đã chết ⇒
    /// [`KError::InvalidCapability`] (hai lớp, như `vm_cap_obj` của `KT-417h`).
    pub fn cap_kind(&self, cap: CapId) -> Result<ObjType, KError> {
        let c = self.cap(cap)?;
        if !c.alive() {
            return Err(KError::InvalidCapability);
        }
        Ok(c.ty)
    }

    /// **Key** của cap — danh tính object 1-based **không tái dùng** (**khác biệt #2**).
    ///
    /// Engine cũ trả `id` của object (`take_id`) mà cap sao lại; engine mới **không** có bảng id
    /// thứ hai (0 byte tăng), nên danh tính ổn định chính là `ObjId` của object sau cap.
    pub fn cap_key(&self, cap: CapId) -> Result<u32, KError> {
        let c = self.cap(cap)?;
        if !c.alive() {
            return Err(KError::InvalidCapability);
        }
        // Cap sống phải trỏ object sống — cùng bất biến `check_caps`; giữ fail-closed.
        let idx = self.object_index(c.obj)?;
        if !self.vmo_alive(idx) {
            return Err(KError::InvalidCapability);
        }
        Ok(c.obj)
    }

    /// PA **thật** của `Frame` — **một** nguồn cho cả hai loại Frame:
    ///
    /// - Frame của Untyped: `pa_base(Untyped) + pa_off` (nhãn `D2-66`, **không** phải byte arena);
    /// - Frame **boot** (`add_boot_frame`): `Meta.offset` (PA thật ngoài mọi Untyped — B4 của
    ///   `KT-417i`/`KT-417j`).
    ///
    /// Không phải `Frame` ⇒ [`KError::WrongObjectType`]; cap chết ⇒
    /// [`KError::InvalidCapability`]; bản ghi PA hỏng ⇒ [`KError::RangeError`].
    pub fn frame_pa(&self, cap: CapId) -> Result<u64, KError> {
        let (idx, _bits, _u, _off) = self.vm_frame_of_cap(cap)?;
        self.vm_frame_pa(usize::from(idx)).ok_or(KError::RangeError)
    }

    /// `size_bits` của `Frame` (`12`/`21`/`30`) — engine cũ `frame_size_bits`.
    pub fn frame_size_bits(&self, cap: CapId) -> Result<u8, KError> {
        Ok(self.vm_frame_of_cap(cap)?.1)
    }

    /// PA của **root PageTable** (object nội bộ, không cap) của `VSpace` = `arena_base + off`
    /// của bảng 4 KiB.
    ///
    /// Root ngoài dải/không đủ 4 KiB ⇒ [`KError::RangeError`]; root đã chết hoặc không phải
    /// `PageTable` ⇒ [`KError::IllegalOperation`] — **đúng mã** mà `check_objmem` của `KT-417h`
    /// dùng cho cùng loại hỏng cấu trúc (không có `Corrupt` trong 19 mã ABI).
    pub fn vspace_root_pa(&self, cap: CapId) -> Result<u64, KError> {
        let idx = self.vm_cap_obj(cap, ObjType::VSpace)?;
        let a3 = self.vm_a3(idx);
        if a3.root == OBJ_NONE || usize::from(a3.root) >= self.n_objects {
            return Err(KError::RangeError);
        }
        let root = usize::from(a3.root);
        if !self.vmo_alive(root) || self.objects[root].ty != ObjType::PageTable {
            return Err(KError::IllegalOperation);
        }
        if self.objects[root].len != PAGE_TABLE_BYTES as usize {
            return Err(KError::RangeError);
        }
        Ok(self.vm_obj_pa(root))
    }

    /// ASID **nhãn** của `VSpace` (arch dùng khi thật sự ghi `satp`); `0` là ASID không hợp lệ
    /// ⇒ [`KError::RangeError`] (như `check_objmem`).
    pub fn vspace_asid(&self, cap: CapId) -> Result<u16, KError> {
        let idx = self.vm_cap_obj(cap, ObjType::VSpace)?;
        let asid = self.vm_a3(idx).asid;
        if asid == 0 {
            return Err(KError::RangeError);
        }
        Ok(asid)
    }

    /// `(maps, mapped_w, mapped_x)` của `Frame` — TAP đọc để chứng minh W^X **nguyên tử**
    /// (engine cũ `frame_counts`).
    pub fn frame_counts(&self, cap: CapId) -> Result<(u16, u16, u16), KError> {
        let (idx, _bits, _u, _off) = self.vm_frame_of_cap(cap)?;
        let a3 = self.vm_a3(usize::from(idx));
        Ok((a3.maps, a3.mapped_w, a3.mapped_x))
    }

    /// Số mapping **Device** đang sống trên `Frame` (KT-56 — bất biến toàn cục `D2-67`).
    pub fn frame_device(&self, cap: CapId) -> Result<u16, KError> {
        let (idx, _bits, _u, _off) = self.vm_frame_of_cap(cap)?;
        Ok(self.vm_a3(usize::from(idx)).mapped_device)
    }

    /// Thống kê byte/PA của **một** Untyped sau cap — tương đương `UntypedStats` của engine cũ.
    ///
    /// `pa_used` = **Σ cỡ Frame đang sống** suy từ bảng object (đường **độc lập** với watermark
    /// của allocator, nên TAP so được hai nguồn — không tautology); `watermark`/`holes` đọc từ
    /// allocator của `S::Vm`; `used` chỉ tính object **tiêu byte arena** (không tính Frame).
    ///
    /// Như engine cũ (**khác biệt #7**), cap phải có `RIGHT_WRITE` ⇒ thiếu quyền trả
    /// [`KError::InsufficientRights`].
    pub fn untyped_stats(&self, cap: CapId) -> Result<UntypedStats, KError> {
        let (u_obj, u, _region, capacity, _rights) = self.vm_untyped_cap(cap)?;
        let mut used = 0usize;
        let mut frames = 0usize;
        let mut objects = 0usize;
        let mut pa_live = 0u64;
        let mut i = 0usize;
        while i < self.n_objects {
            if self.vmo_alive(i)
                && self.objects[i].ty != ObjType::Untyped
                && self.objects[i].untyped.map(usize::from) == Some(u_obj)
            {
                if self.objects[i].ty == ObjType::Frame {
                    frames += 1;
                    // `size_bits` hỏng (>= 64) ⇒ 0 thay vì panic — bất biến thật do
                    // `check_objmem` bắt, không phải hàm thuần đếm.
                    pa_live += 1u64
                        .checked_shl(u32::from(self.vm_a3(i).size_bits))
                        .unwrap_or(0);
                } else {
                    used += self.objects[i].len;
                    objects += 1;
                }
            }
            i += 1;
        }
        Ok(UntypedStats {
            capacity,
            used,
            free: capacity.saturating_sub(used),
            holes: self.vm.vm_untyped_holes(usize::from(u)),
            watermark: self.vm.vm_untyped_bump(usize::from(u)) as usize,
            pa_used: pa_live,
            frames,
            objects,
        })
    }

    /// **Ảnh chụp cửa sổ PA** của Untyped sau cap — [`FrameBudget`] của engine cũ, đọc **thẳng**
    /// từ allocator Frame **duy nhất** (`KT-67`) mà bảng VM giữ.
    ///
    /// Cùng điều kiện quyền với [`Machine::untyped_stats`] (`RIGHT_WRITE`, khác biệt #7); Untyped
    /// chưa dựng ⇒ [`KError::IllegalOperation`] (không đọc rác).
    pub fn frame_budget(&self, cap: CapId) -> Result<FrameBudget, KError> {
        let (_u_obj, u, _region, _capacity, _rights) = self.vm_untyped_cap(cap)?;
        self.vm
            .vm_pa_budget(usize::from(u))
            .ok_or(KError::IllegalOperation)
    }

    // ============================================================ Đọc/ghi 8 B vật lý

    /// Đọc 8 B tại `pa` qua **cửa arch** ([`crate::vm::PhysMem`]) — chẩn đoán/TAP (vd. chứng minh Frame
    /// 4 KiB là RAM thật bằng cách ghi/đọc tại `pa`).
    ///
    /// Kiểm [`ArchVmOps::physmap`] **trước** như engine cũ: PA ngoài cửa sổ arch trả `None`,
    /// không đọc rác, **0** `unsafe` ở core (D2-17).
    pub fn read_phys_u64(&self, arch: &impl ArchVmOps, pa: u64) -> Option<u64> {
        let _alias = arch.physmap(pa)?;
        arch.read_u64(pa)
    }

    /// Ghi 8 B tại `pa` qua **cửa arch** — xem [`Machine::read_phys_u64`]; `false` khi PA ngoài
    /// cửa sổ physmap hoặc arch không ghi được (không panic).
    pub fn write_phys_u64(&mut self, arch: &mut impl ArchVmOps, pa: u64, value: u64) -> bool {
        if arch.physmap(pa).is_none() {
            return false;
        }
        arch.write_u64(pa, value)
    }

    // ================================================================== Hàng flush của TLB

    /// Số yêu cầu xả TLB **đang chờ** arch kéo (không thi hành gì).
    pub fn pending_flushes(&self) -> usize {
        self.vm.vm_flushes()
    }

    /// Thi hành **mọi** yêu cầu flush đang chờ qua [`ArchVmOps::flush`] rồi xoá hàng; trả số đã
    /// thi hành (ngữ nghĩa `Machine::flush_pending` của engine cũ, nay `arch` là tham số).
    pub fn flush_pending(&mut self, arch: &mut impl ArchVmOps) -> usize {
        self.vm.vm_flush_pending(arch)
    }

    /// Rút **toàn bộ** hàng flush vào `out` (không gọi callback) rồi xoá hàng; trả số đã rút.
    ///
    /// **`KT-417k`** — cửa này để nền tảng gọi callback **ngoài** vùng găng `with_machine`:
    /// callback của ảnh kiểm (`Machine::tlb_flush`) lại vào `with_machine`, nên nếu core gọi nó
    /// **trong** khoá thì tự deadlock (`IrqMcsLock` không re-entrant, D2-238). Hàng đợi tối đa
    /// `MAX_FLUSHES` (16) nên `out` luôn đủ.
    pub fn take_flushes(&mut self, out: &mut [FlushRequest]) -> usize {
        let cap = out.len();
        let mut n = 0usize;
        let total = self.vm.vm_drain_flushes(&mut |r| {
            if n < cap {
                out[n] = r;
            }
            n += 1;
        });
        if n > cap {
            n = cap;
        }
        let _ = total;
        n
    }

    /// Rút **toàn bộ** hàng flush qua callback (theo thứ tự) rồi xoá hàng; trả số đã rút —
    /// ngữ nghĩa `drain_flushes` của engine cũ (một nguồn giải mã `Flush::request`, không hai
    /// bảng mã). Dùng khi arch muốn **nhìn** yêu cầu trước khi thi hành (vd. gộp `sfence`).
    pub fn drain_flushes(&mut self, mut f: impl FnMut(FlushRequest)) -> usize {
        self.vm.vm_drain_flushes(&mut f)
    }
}
