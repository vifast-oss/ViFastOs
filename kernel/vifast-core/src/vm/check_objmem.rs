// SPDX-License-Identifier: Apache-2.0 OR MIT
//! **`KT-448`** (`D2-314`, mục xả R1) — `Machine::check_objmem` tách khỏi `vm/single_revoke.rs`
//! để giữ luật cấu trúc **R1** (≤ 1.500 dòng/tệp) khi `single_revoke.rs` **đã** ở 1.496/1.500
//! dòng (đo ở `D2-314` mục 1) và lượt này còn phải thêm mã fail-closed `u8`.
//!
//! **0 đổi hành vi**: cùng một thân hàm, cùng thứ tự kiểm, cùng mã lỗi — chỉ **dời** vị trí
//! khai báo. Cả hai tệp cùng một `impl<S: KernelStore, O: CoreObserver> Machine<S, O>` nên
//! không có kiểu/trạng thái thứ hai; các hàm `pub(crate)`/`pub(super)` được gọi y nguyên
//! (chúng nhìn thấy nhau trong crate).
//!
//! Header đầy đủ của động cơ VM (ba bẫy `D2-266` mục 3, hợp đồng `check_objmem`) ở
//! `vm/single_revoke.rs`.

use crate::error::{KError, ObjType};
use crate::machine::Machine;
use crate::observer::CoreObserver;
use crate::store::KernelStore;
use crate::vm::single::frame_level;
use crate::vm::{VmTableOps, CAP_NONE, OBJ_NONE, PAGE_TABLE_BYTES, UNTYPED_PA_WINDOW, VS_NONE};

impl<S: KernelStore, O: CoreObserver> Machine<S, O> {
    /// `check_objmem` trên **một** cây: byte arena/PA của từng Untyped, W^X toàn cục, mapping
    /// khớp bảng, cap mồ côi, `VmObjMeta` của VSpace/root, và **Bẫy C** (`owner < VS_NONE`).
    ///
    /// Bộ nhớ phụ: **hằng** (0 mảng lớn trên stack — chạy được cả trên stack kernel 20 KiB).
    pub fn check_objmem(&self) -> Result<(), KError> {
        let mut i = 0usize;
        while i < self.n_objects {
            if !self.objects[i].alive {
                i += 1;
                continue;
            }
            let a3 = self.vm_a3(i);
            match self.objects[i].ty {
                ObjType::Frame => {
                    if frame_level(a3.size_bits).is_none() {
                        return Err(KError::RangeError);
                    }
                    let size = 1u64 << a3.size_bits;
                    // **`KT-417i` (B4)** — Frame **boot** (`add_boot_frame`) không thuộc Untyped
                    // nào: PA thật nằm ở `Meta.offset`, **không** kiểm cửa sổ 1 GiB (PA do
                    // boot/arch sở hữu có thể nằm ngoài mọi cửa sổ Untyped).
                    if let Some(u) = self.objects[i].untyped {
                        if u64::from(a3.pa_off) + size > UNTYPED_PA_WINDOW {
                            return Err(KError::Alignment);
                        }
                        if self.vm_untyped_index(u as usize).is_none() {
                            return Err(KError::IllegalOperation);
                        }
                    }
                    let Some(pa) = self.vm_frame_pa(i) else {
                        return Err(KError::RangeError);
                    };
                    if pa & (size - 1) != 0 {
                        return Err(KError::Alignment);
                    }
                    // Không chồng Frame sống khác (toàn cục, **cả** Frame boot) — O(n²), 0 mảng phụ.
                    let mut j = i + 1;
                    while j < self.n_objects {
                        if self.objects[j].alive && self.objects[j].ty == ObjType::Frame {
                            let Some(opa) = self.vm_frame_pa(j) else {
                                return Err(KError::RangeError);
                            };
                            let osize = 1u64 << self.vm_a3(j).size_bits;
                            if pa < opa + osize && opa < pa + size {
                                return Err(KError::AlreadyMapped);
                            }
                        }
                        j += 1;
                    }
                }
                ObjType::PageTable => {
                    // **Bẫy C** — `owner: u8` không bao giờ trùng sentinel `VS_NONE`.
                    if a3.owner != VS_NONE
                        && (!self.vmo_alive(usize::from(a3.owner))
                            || self.objects[usize::from(a3.owner)].ty != ObjType::VSpace)
                    {
                        return Err(KError::IllegalOperation);
                    }
                    // **`KT-417i` (B4)** — root PageTable **boot** (`add_boot_vspace`): không có
                    // Untyped (PA thật ở `Meta.offset`), nhưng **phải** thuộc một VSpace sống
                    // (`owner != VS_NONE`, đã kiểm ở trên) — bảng rời **không** được là boot.
                    let boot_root = self.objects[i].untyped.is_none();
                    if self.objects[i].len != PAGE_TABLE_BYTES as usize
                        || (boot_root && a3.owner == VS_NONE)
                    {
                        return Err(KError::RangeError);
                    }
                }
                ObjType::VSpace => {
                    if a3.root == OBJ_NONE || usize::from(a3.root) >= self.n_objects {
                        return Err(KError::RangeError);
                    }
                    let root = usize::from(a3.root);
                    if !self.vmo_alive(root) || self.objects[root].ty != ObjType::PageTable {
                        return Err(KError::IllegalOperation);
                    }
                    // **`KT-448`** — so **mở rộng** (`usize::from(owner) != i`) thay `i as u8`:
                    // ở mô hình General `i` có thể ≥ 256, cắt bit sẽ so **nhầm** slot (256 → 0
                    // khớp owner 0) ⇒ checker bỏ qua lỗi. Mở rộng là fail-closed: root ở slot
                    // không biểu diễn được trong `owner` **không** khớp ⇒ `IllegalOperation`.
                    if usize::from(self.vm_a3(root).owner) != i {
                        return Err(KError::IllegalOperation);
                    }
                    if a3.asid == 0 {
                        return Err(KError::RangeError);
                    }
                    let mut j = i + 1;
                    while j < self.n_objects {
                        if self.objects[j].alive
                            && self.objects[j].ty == ObjType::VSpace
                            && self.vm_a3(j).asid == a3.asid
                        {
                            return Err(KError::IllegalOperation);
                        }
                        j += 1;
                    }
                }
                ObjType::Untyped => self.check_untyped_object(i)?,
                _ => {}
            }
            // Cap trong A3 không bao giờ trỏ cap đã chết.
            if a3.cap != CAP_NONE {
                // **`KT-469b`** — `A3.cap` là **chỉ số ô**: phải nằm trong dải, đang sống, và
                // (khi dựng lại `CapId`) trỏ đúng object đang soát.
                let obj_id = (i as u32) + 1;
                if self.a3_cap(obj_id, a3.cap).is_none() {
                    return Err(KError::InvalidCapability);
                }
            }
            i += 1;
        }
        self.check_untyped_arenas()?;
        // Mọi mapping sống: VSpace/Frame sống, cờ hợp lệ, W^X; đếm của Frame khớp mapping.
        let mut k = 0usize;
        while k < self.vm.vm_mappings() {
            let Some(map) = self.vm.vm_mapping(k) else {
                break;
            };
            if map.live {
                let vs = usize::from(map.vspace);
                if !self.vmo_alive(vs) || self.objects[vs].ty != ObjType::VSpace {
                    return Err(KError::IllegalOperation);
                }
                if !map.flags.is_valid() || (map.flags.write && map.flags.exec) {
                    return Err(KError::WxViolation);
                }
                let fr = map.frame as usize;
                if !self.vmo_alive(fr) || self.objects[fr].ty != ObjType::Frame {
                    return Err(KError::IllegalOperation);
                }
            }
            k += 1;
        }
        let mut i = 0usize;
        while i < self.n_objects {
            if self.objects[i].alive && self.objects[i].ty == ObjType::Frame {
                let a3 = self.vm_a3(i);
                let mut maps = 0u16;
                let mut w = 0u16;
                let mut x = 0u16;
                let mut d = 0u16;
                let mut k = 0usize;
                while k < self.vm.vm_mappings() {
                    let Some(map) = self.vm.vm_mapping(k) else {
                        break;
                    };
                    if map.live && map.frame as usize == i {
                        maps = maps.saturating_add(1);
                        if map.flags.write {
                            w = w.saturating_add(1);
                        }
                        if map.flags.exec {
                            x = x.saturating_add(1);
                        }
                        if map.flags.device {
                            d = d.saturating_add(1);
                        }
                    }
                    k += 1;
                }
                if a3.maps != maps || a3.mapped_w != w || a3.mapped_x != x || a3.mapped_device != d
                {
                    return Err(KError::IllegalOperation);
                }
                if a3.mapped_w > 0 && a3.mapped_x > 0 {
                    return Err(KError::WxViolation);
                }
            }
            i += 1;
        }
        // Byte arena: mọi object trong Untyped có `[offset, offset+len)` trong watermark.
        let mut u = 0usize;
        while u < self.vm.vm_untyped_count() {
            let bump = self.vm.vm_untyped_bump(u);
            if bump > self.vm.vm_untyped_capacity(u) || self.vm.vm_untyped_arena_base(u).is_none() {
                return Err(KError::RangeError);
            }
            let uobj = usize::from(self.vm.vm_untyped_object(u));
            if uobj >= self.n_objects || !self.objects[uobj].alive {
                return Err(KError::IllegalOperation);
            }
            // **`KT-417k`** — **một sổ byte**: `Region.cursor` (sổ `check_bytes`) phải **bằng**
            // watermark của bảng VM (sổ của chính hàm này) và cỡ arena phải trùng. Lệch nhau =
            // trạng thái nửa vời (object được cấp mà sổ kia không tiến) ⇒ `RangeError` như mọi
            // hỏng cấu trúc của hàm này. `add_vm_untyped` dựng hai sổ cùng cỡ; mọi cấp phát đi
            // qua **một** allocator (`alloc_untyped_block`) nên đẳng thức này là bất biến thật.
            let Some(region) = self.objects[uobj].region else {
                return Err(KError::IllegalOperation);
            };
            if self.regions[usize::from(region)].capacity != self.vm.vm_untyped_capacity(u) as usize
                || self.regions[usize::from(region)].cursor != bump as usize
            {
                return Err(KError::RangeError);
            }
            let mut i = 0usize;
            while i < self.n_objects {
                if self.vmo_alive(i) && self.objects[i].untyped.map(usize::from) == Some(uobj) {
                    let end = self.objects[i]
                        .offset
                        .checked_add(self.objects[i].len)
                        .ok_or(KError::RangeError)?;
                    if end > bump as usize {
                        return Err(KError::RangeError);
                    }
                }
                i += 1;
            }
            u += 1;
        }
        // **`KT-419b`** — móc teardown #6: bất biến bảng IOVA đi cùng `check_objmem`.
        self.check_ios().map_err(|_| KError::IllegalOperation)
    }
}
