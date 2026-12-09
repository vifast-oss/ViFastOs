// SPDX-License-Identifier: Apache-2.0 OR MIT
//! `machine/lifecycle.rs` — **vòng đời object/cap** của [`Machine`] (KT-58): `retype`,
//! CSpace (`copy`/`mint`/`move_cap`/`delete`/`revoke`/`revoke_children`), `push_meta`/`push_cap`
//! và các bộ cấp/phát body TCB/SchedContext/Endpoint/Reply/Notification; port từ oracle.

use super::*;
use crate::objstate::{EndpointData, NotificationData, ReplyData};
use crate::store::{KernelStore, SlotWindow, GENERAL_MAX_CAPS, GENERAL_MAX_OBJECTS};
use crate::vm::VmTableOps;

impl<S: KernelStore, O: CoreObserver> Machine<S, O> {
    // ------------------------------------------------------------- Retype

    /// Cấp object từ Untyped theo `type/size_bits/flags` (spec `Untyped.Retype`).
    ///
    /// Trả `CapId` cho harness (ABI `returns = []`); cap là con của cap nguồn, **kế thừa**
    /// quyền cap nguồn. Mọi lỗi **nguyên tử**: không đốt byte/cap/object.
    pub fn retype(
        &mut self,
        src: SlotRef,
        ty: ObjType,
        size_bits: u32,
        flags: u32,
    ) -> Result<CapId, KError> {
        let src_cap = self.cap_at(src.cnode, src.slot)?;
        let (u_idx, u_region, u_size, src_rights) = {
            let c = self.cap(src_cap)?;
            if !c.alive() {
                return Err(KError::InvalidCapability);
            }
            if c.ty != ObjType::Untyped {
                return Err(KError::WrongObjectType);
            }
            let idx = self.object_index(c.obj)?;
            let m = &self.objects[idx];
            if m.ty != ObjType::Untyped {
                return Err(KError::WrongObjectType);
            }
            let region = m.region.map(usize::from).ok_or(KError::WrongObjectType)?;
            (idx, region, self.regions[region].capacity, c.rights)
        };
        if src_rights & RIGHT_WRITE == 0 {
            return Err(KError::InsufficientRights);
        }
        if flags & FLAG_GUEST != 0 {
            return Err(if ty == ObjType::VSpace {
                KError::NotSupported
            } else {
                KError::InvalidArgument
            });
        }
        // **D2-242 nhóm 9 (9B)** — ba object VM đã `stability = core`/`frozen` (nhãn ABI) nhưng
        // đường `Retype` của **mô hình** chưa cài (chỉ object layer của sim/plat cài Frame/
        // PageTable); giữ đúng mã ABI cũ `NotSupported` cho tới khi mở chữ ký mới.
        // **`KT-419` (`D2-269` Q1/Q2)** — `IrqControl` **chỉ** dựng qua
        // `Machine::add_kernel_object` (kernel giữ cap gốc; chống leo thang đặc quyền chiếm line
        // UART/timer) và `IrqHandler` **chỉ** sinh từ `IrqControl.GetLine`; `Retype` cho cả hai
        // giữ `NotSupported` — cùng nhánh bảo toàn Bẫy A của `KT-417k` (VSpace/PageTable/Frame).
        // **`KT-419b`** — `IOSpace` lên `core` nhưng vẫn **không** đi đường `Retype` của mô
        // hình (chỉ `retype_vm_from_cap` của động cơ VM cấp) ⇒ giữ `NotSupported` (Bẫy A).
        if matches!(
            ty,
            ObjType::VSpace
                | ObjType::PageTable
                | ObjType::Frame
                | ObjType::IrqControl
                | ObjType::IrqHandler
                | ObjType::IOSpace
        ) {
            return Err(KError::NotSupported);
        }
        if !ty.is_core() {
            return Err(KError::NotSupported);
        }

        let (len, align, child_slots) = match ty {
            ObjType::Untyped => {
                if !(12..=30).contains(&size_bits) {
                    return Err(KError::InvalidArgument);
                }
                let len = 1usize << size_bits;
                if len > u_size {
                    return Err(KError::NotEnoughMemory);
                }
                // KT-17: arena của sim chỉ bảo đảm căn `ARENA_ALIGN` (4096 B).
                if len > ARENA_ALIGN {
                    return Err(KError::Alignment);
                }
                (len, len, 0)
            }
            ObjType::CNode => {
                if !(4..=20).contains(&size_bits) {
                    return Err(KError::InvalidArgument);
                }
                let slots = 1usize << size_bits;
                (ObjType::cnode_bytes(slots), CNODE_BASE_BYTES, slots)
            }
            _ => {
                let fixed = ty.fixed_size().ok_or(KError::InvalidArgument)?;
                if size_bits != 0 {
                    if size_bits > 30 {
                        return Err(KError::InvalidArgument);
                    }
                    let requested = 1usize << size_bits;
                    if requested < fixed {
                        return Err(KError::Alignment);
                    }
                    if requested > fixed {
                        return Err(KError::InvalidArgument);
                    }
                }
                (fixed, DEFAULT_ALIGN_BYTES, 0)
            }
        };

        // **`KT-448`** — `Meta.untyped` là `Option<u8>` (giữ `Meta == 48 B`, KT-312): mô hình
        // General có bảng object **1.024** nên **chỉ số object của Untyped nguồn** (`u_idx`) có
        // thể vượt 255. Kiểm **trước** mọi thay đổi ⇒ `NotEnoughMemory` **nguyên tử** (0 object/
        // 0 cap/0 byte bị đốt, không panic). `push_meta` giữ **cùng** điều kiện làm lớp chặn
        // cuối cho mọi caller khác.
        if u_idx > u8::MAX as usize {
            return Err(KError::NotEnoughMemory);
        }
        // Hạn mức bảng tĩnh (khác sim chỉ có hạn arena): kiểm **trước** mọi thay đổi để
        // `NotEnoughMemory` nguyên tử.
        let need_region = ty == ObjType::Untyped;
        // **`KT-469`** — "còn cấp được" thay vì "watermark còn chỗ": bảng **đầy** nhưng còn ô
        // chết tái chế được thì vẫn cấp được (nếu không, tái chế vô nghĩa trên đường nóng nhất).
        if !self.object_slot_available()
            || !self.cap_slot_available()
            || (need_region && self.n_regions >= self.regions.len())
            || (ty == ObjType::Tcb && !self.tcb_body_available())
            || (ty == ObjType::SchedContext && !self.sc_body_available())
            || (ty == ObjType::Endpoint && !self.endpoint_body_available())
            || (ty == ObjType::Reply && !self.reply_body_available())
            || (ty == ObjType::Notification && !self.notification_body_available())
        {
            return Err(KError::NotEnoughMemory);
        }
        // **`KT-417k`** — **một sổ byte** cho mọi object: Untyped liên kết bảng VM
        // (`add_vm_untyped`) cấp offset từ allocator của `S::Vm`, Untyped core thuần
        // (`add_untyped`) cấp từ `Region`; cửa duy nhất là [`Machine::alloc_untyped_block`], nên
        // object core (TCB/CNode/SC/…) nằm **trong** watermark của cả hai sổ ⇒ `check_objmem`
        // (sổ bảng VM) và `check_bytes` (sổ `Region`) cùng xanh, **0 byte lệch**.
        let cursor_before = self.regions[u_region].cursor;
        let offset = self
            .alloc_untyped_block(u_idx, u_region, len, align)
            .ok_or(KError::NotEnoughMemory)?;
        // **KT-64** — cửa sổ byte slot phải nằm trong dải word của Region (vùng A). Trước bản vá
        // phép kiểm chạy **trước** khi cấp bằng `Region::probe`; nay offset do allocator quyết
        // (có thể đến từ hole), nên kiểm **sau** khi cấp rồi **trả lại đúng block** ⇒ lỗi vẫn
        // nguyên tử, không đốt byte.
        let slot_win = if ty == ObjType::CNode {
            match arena_slot_base(u_region, offset, child_slots) {
                Some(base) => Some(base),
                None => {
                    self.free_untyped_block(u_idx, u_region, offset, len, cursor_before);
                    return Err(KError::NotEnoughMemory);
                }
            }
        } else {
            None
        };
        let region = if ty == ObjType::Untyped {
            let base = self.regions[u_region]
                .base
                .checked_add(offset as u64)
                .ok_or(KError::InvalidArgument)?;
            let idx = self.n_regions;
            self.regions[idx] = Region::new(base, len);
            self.n_regions += 1;
            Some(idx)
        } else {
            None
        };
        let (slot_base, slot_len) = match slot_win {
            Some(base) => {
                // Cửa sổ mới (hoặc tái dùng sau `Revoke`) phải **trắng** — như CNode mới của sim.
                self.slots.fill_zero(base, child_slots);
                (base, child_slots)
            }
            None => (0, 0),
        };
        // Đã kiểm sức chứa body ở trên ⇒ chỉ có thể thành công; lỗi nội bộ là bất biến vỡ.
        let body = match ty {
            ObjType::Tcb => self.alloc_tcb_body().ok_or(KError::NotEnoughMemory)?,
            ObjType::SchedContext => self.alloc_sc_body().ok_or(KError::NotEnoughMemory)?,
            ObjType::Endpoint => self.alloc_endpoint_body().ok_or(KError::NotEnoughMemory)?,
            ObjType::Reply => self.alloc_reply_body().ok_or(KError::NotEnoughMemory)?,
            ObjType::Notification => self
                .alloc_notification_body()
                .ok_or(KError::NotEnoughMemory)?,
            _ => BodyRef::NONE,
        };
        let obj = self.push_meta(
            ty,
            Some(u_idx),
            offset,
            len,
            region,
            if ty == ObjType::CNode {
                Some(child_slots)
            } else {
                None
            },
            slot_base,
            slot_len,
            body,
        )?;
        Ok(self.push_cap(obj, ty, Some(src_cap), src_rights, None))
    }

    // ------------------------------------------------------------- CSpace

    /// `CNode.Copy`: tạo cap con ở đích; đích phải rỗng. Giữ quyền + badge nguồn.
    pub fn copy(&mut self, src: SlotRef, dst: SlotRef) -> Result<CapId, KError> {
        self.copy_rights(src, dst, None)
    }

    /// `CNode.Copy` với `rights?`: `None` = giữ quyền nguồn; `Some(r)` phải là tập con.
    pub fn copy_rights(
        &mut self,
        src: SlotRef,
        dst: SlotRef,
        rights: Option<u8>,
    ) -> Result<CapId, KError> {
        let src_cap = self.cap_at(src.cnode, src.slot)?;
        let (obj, ty, src_rights, badge) = {
            let c = self.cap(src_cap)?;
            (c.obj, c.ty, c.rights, c.badge())
        };
        let rights = match rights {
            Some(r) => {
                if r & !src_rights != 0 {
                    return Err(KError::InsufficientRights);
                }
                r
            }
            None => src_rights,
        };
        self.derive(src_cap, obj, ty, dst, rights, badge)
    }

    /// `CNode.Mint`: như Copy nhưng thu hẹp quyền và đặt badge (chỉ Endpoint/Notification).
    pub fn mint(
        &mut self,
        src: SlotRef,
        dst: SlotRef,
        rights: u8,
        badge: Option<u64>,
    ) -> Result<CapId, KError> {
        let src_cap = self.cap_at(src.cnode, src.slot)?;
        let (obj, ty, src_rights, src_badge) = {
            let c = self.cap(src_cap)?;
            (c.obj, c.ty, c.rights, c.badge())
        };
        if rights & !src_rights != 0 {
            return Err(KError::InsufficientRights);
        }
        let badge = match badge {
            None => src_badge,
            Some(0) => None,
            Some(b) => {
                if !matches!(ty, ObjType::Endpoint | ObjType::Notification) {
                    return Err(KError::InvalidArgument);
                }
                Some(b)
            }
        };
        self.derive(src_cap, obj, ty, dst, rights, badge)
    }

    /// **KT-417 / D2-261 nhóm 6** — `CNode.Mutate`: biến đổi **tại chỗ** cap trong `slot`.
    ///
    /// `rights = None` ⇒ giữ quyền hiện có; `Some(r)` phải là **tập con** quyền hiện có **và**
    /// nằm trong [`RIGHTS_ALL`] (bit ngoài trần ⇒ `InvalidArgument`). `badge = None` ⇒ giữ badge;
    /// `Some(0)` ⇒ **xoá** badge; `Some(b)` chỉ hợp lệ với `Endpoint`/`Notification` (cùng quy ước
    /// `CNode.Mint`). Không đổi cha/con MDB, không đổi slot, không finalise object.
    pub fn mutate(
        &mut self,
        slot: SlotRef,
        rights: Option<u8>,
        badge: Option<u64>,
    ) -> Result<(), KError> {
        let cap = self.cap_at(slot.cnode, slot.slot)?;
        let (ty, cur_rights, cur_badge) = {
            let c = self.cap(cap)?;
            (c.ty, c.rights, c.badge())
        };
        let rights = match rights {
            Some(r) => {
                if r & !crate::spec::RIGHTS_ALL != 0 {
                    return Err(KError::InvalidArgument);
                }
                if r & !cur_rights != 0 {
                    return Err(KError::InsufficientRights);
                }
                r
            }
            None => cur_rights,
        };
        let badge = match badge {
            None => cur_badge,
            Some(0) => None,
            Some(b) => {
                if !matches!(ty, ObjType::Endpoint | ObjType::Notification) {
                    return Err(KError::InvalidArgument);
                }
                Some(b)
            }
        };
        let c = self
            .caps
            .get_mut(cap_idx(cap).saturating_sub(1))
            .ok_or(KError::InvalidCapability)?;
        c.rights = rights;
        c.set_badge(badge);
        Ok(())
    }

    /// **KT-417 / D2-261 nhóm 6 (`[TK]`)** — `CNode.Rotate`: hoán vị (swap) nội dung **hai** slot
    /// của **cùng** một CNode.
    ///
    /// Không tạo/xoá cap và **không** đổi cha/con MDB — chỉ đổi ô chứa + cập nhật `Cap.slot`.
    /// Một slot rỗng ⇒ cap còn lại chuyển sang slot kia; **hai** slot rỗng ⇒ `SlotEmpty` (8).
    /// `a == b` ⇒ không đổi gì. Khác CNode ⇒ `InvalidArgument` (5).
    pub fn rotate(&mut self, a: SlotRef, b: SlotRef) -> Result<(), KError> {
        if a.cnode != b.cnode {
            return Err(KError::InvalidArgument);
        }
        if a == b {
            return Ok(());
        }
        self.check_cnode_slot(a.cnode, a.slot)?;
        self.check_cnode_slot(b.cnode, b.slot)?;
        let ca = self.cnode_slot(a.cnode, a.slot)?;
        let cb = self.cnode_slot(b.cnode, b.slot)?;
        if ca.is_none() && cb.is_none() {
            return Err(KError::SlotEmpty);
        }
        self.cnode_set_slot(a.cnode, a.slot, cb)?;
        self.cnode_set_slot(b.cnode, b.slot, ca)?;
        if let Some(cap) = ca {
            if let Some(c) = self.caps.get_mut(cap_idx(cap).saturating_sub(1)) {
                c.set_slot(Some(b));
            }
        }
        if let Some(cap) = cb {
            if let Some(c) = self.caps.get_mut(cap_idx(cap).saturating_sub(1)) {
                c.set_slot(Some(a));
            }
        }
        Ok(())
    }

    /// Tạo cap con của `src_cap` rồi gắn vào `dst` — đã kiểm nguồn/quyền trước khi cấp.
    fn derive(
        &mut self,
        src_cap: CapId,
        obj: ObjId,
        ty: ObjType,
        dst: SlotRef,
        rights: u8,
        badge: Option<u64>,
    ) -> Result<CapId, KError> {
        self.check_cnode_slot(dst.cnode, dst.slot)?;
        if self.cnode_slot(dst.cnode, dst.slot)?.is_some() {
            return Err(KError::SlotOccupied);
        }
        let new_cap = self.push_cap(obj, ty, Some(src_cap), rights, badge);
        self.cnode_set_slot(dst.cnode, dst.slot, Some(new_cap))?;
        self.caps[cap_idx(new_cap) - 1].set_slot(Some(dst));
        Ok(new_cap)
    }

    /// `CNode.Move` (KT-68): chuyển cap nguồn sang `dst`, **xoá nguồn**.
    ///
    /// Ngữ nghĩa **D2-44**: `dst` đã có cap thì cap đích bị `delete` trước (con của cap đích
    /// được reparent lên ông — MDB kiểu seL4), rồi cap nguồn rời slot cũ sang `dst`; **không**
    /// tạo cap mới (cùng `CapId`, giữ nguyên cha MDB, quyền, badge). `src == dst` ⇒
    /// `IllegalOperation` (không có việc gì để làm, không được tự xoá).
    pub fn move_cap(&mut self, src: SlotRef, dst: SlotRef) -> Result<(), KError> {
        let cap = self.cap_at(src.cnode, src.slot)?;
        self.check_cnode_slot(dst.cnode, dst.slot)?;
        if src == dst {
            return Err(KError::IllegalOperation);
        }
        if self.cnode_slot(dst.cnode, dst.slot)?.is_some() {
            self.delete(dst)?;
        }
        self.clear_slot_of(cap);
        self.cnode_set_slot(dst.cnode, dst.slot, Some(cap))?;
        if let Some(c) = self.caps.get_mut(cap_idx(cap).saturating_sub(1)) {
            c.set_slot(Some(dst));
        }
        Ok(())
    }

    /// `CNode.Delete`: xoá cap trong slot (object không bị finalise — chỉ Revoke mới).
    ///
    /// **Ngoại lệ `KT-419-fix`**: `IrqHandler` do `IrqControl.GetLine` cấp là **object kernel**
    /// (không thuộc cây `Untyped`), nên khi mất **cap cuối** nó phải được finalise ngay (gỡ
    /// binding + trả slot line); nếu không, line bị chiếm tới hết boot. Xem
    /// [`crate::Machine::finalise_irq_handler`].
    ///
    /// Con của cap bị xoá thuộc về **ông** (tổ tiên sống gần nhất) — MDB kiểu seL4.
    pub fn delete(&mut self, slot: SlotRef) -> Result<(), KError> {
        let cap = self.cap_at(slot.cnode, slot.slot)?;
        let (cap_ty, cap_obj) = {
            let c = self.cap(cap)?;
            (c.ty, c.obj)
        };
        let new_parent = self.nearest_live_ancestor(self.cap(cap)?.parent());
        for c in &mut self.caps[..self.n_caps] {
            if c.alive() && c.parent() == Some(cap) {
                c.set_parent(new_parent);
            }
        }
        self.clear_slot_of(cap);
        if let Some(c) = self.caps.get_mut(cap_idx(cap).saturating_sub(1)) {
            c.set_alive(false);
            c.set_parent(None);
        }
        // **`KT-417k`** — cap chết thì A3 của object VM không được trỏ nó nữa (`check_objmem`
        // đỏ `IllegalOperation` nếu A3 trỏ cap đã chết). Trước bản vá, `delete` chỉ xoá cap +
        // slot, còn `VmObjMeta.cap` giữ id cũ — lộ ra khi object layer dùng chung cây core.
        if matches!(
            cap_ty,
            ObjType::Frame | ObjType::PageTable | ObjType::VSpace
        ) {
            self.vm_clear_primary_cap(cap_obj, cap);
        }
        // **KT-63** — cap Reply bị xoá ⇒ caller đang `BlockedOnReply` được đánh thức
        // `Cancelled` + `Ready` (D2-53 Q8, như `Machine::delete` của sim); waiter Recv còn giữ
        // cap Reply **đã chết** được coi như "không cấp Reply" (Q7b) thay vì lỗi cứng.
        if cap_ty == ObjType::Reply && self.object_alive(cap_obj) {
            self.cancel_reply_object(cap_obj);
        }
        if cap_ty == ObjType::Reply {
            self.clear_dead_reply_in_waiters();
        }
        // **KT-64** — cap Notification bị xoá ⇒ gỡ binding `SchedContext.bound` đang trỏ **cap
        // này** (không để `bound` trỏ cap chết, `bound_sc` mồ côi) — như sim `delete`.
        if cap_ty == ObjType::Notification && self.object_alive(cap_obj) {
            self.drop_sched_binding_to_cap(cap, cap_obj);
        }
        // **`KT-420c` (D2-269 Q2)** — cap `Tcb` **cuối cùng** chết ⇒ **finalise VSpace** mà TCB
        // sở hữu (`TcbData.vspace`, đặt bởi `Tcb.Configure`/`Tcb.Exec`): unmap → trả bảng → trả
        // PA rồi `vspace = 0`. Thiếu bước này, Frame do `Tcb.Exec` cấp sống mãi sau khi tác vụ
        // chết (đo được ở `ktest-exec`: `# exec final … releases_clean=0`).
        if cap_ty == ObjType::Tcb && self.object_alive(cap_obj) {
            let mut live = 0usize;
            for c in &self.caps[..self.n_caps] {
                if c.alive() && c.ty == ObjType::Tcb && c.obj == cap_obj {
                    live += 1;
                }
            }
            if live == 0 {
                self.tcb_finalise_vspace(cap_obj);
            }
        }
        // **`KT-419-fix`** — `IrqHandler` mất cap cuối ⇒ finalise ngay (gỡ binding + trả line).
        if cap_ty == ObjType::IrqHandler && self.object_alive(cap_obj) {
            let _ = self.finalise_irq_handler(cap_obj);
        }
        Ok(())
    }

    /// **KT-67a (reviewer L2)** — bỏ một cap **chưa nằm trong slot** (rollback nội bộ khi cài
    /// cap đại diện thất bại): đánh dấu cap chết + reparent con về ông gần nhất, **không** đụng
    /// CNode. Từ chối cap đang ở slot (dùng `delete`) hoặc cap đã chết.
    pub fn drop_root_cap(&mut self, cap: CapId) -> Result<(), KError> {
        let c = self.cap(cap)?;
        if !c.alive() || c.slot().is_some() {
            return Err(KError::IllegalOperation);
        }
        let new_parent = self.nearest_live_ancestor(c.parent());
        for other in &mut self.caps[..self.n_caps] {
            if other.alive() && other.parent() == Some(cap) {
                other.set_parent(new_parent);
            }
        }
        if let Some(entry) = self.caps.get_mut(cap_idx(cap).saturating_sub(1)) {
            entry.set_alive(false);
            entry.set_parent(None);
        }
        Ok(())
    }

    /// `CNode.Revoke`: xoá con/cháu của cap trong `slot` (hoặc mọi cap của CNode khi
    /// `slot = None`). Revoke cap Untyped finalise mọi object trong cây Untyped và đặt
    /// watermark về 0. Trả số cap bị xoá.
    pub fn revoke(&mut self, cnode: ObjId, slot: Option<usize>) -> Result<usize, KError> {
        // D2-83/KT-58: sim đọc **body** CNode trước (`cnode_slots_of`), nên CNode đã finalise
        // trả `InvalidCapability` (body `Dead`), không đọc metadata. `cnode_slot_count` thì
        // vẫn trả số slot của metadata (API truy vấn) — `Revoke` phải đi cửa body như sim.
        let n = {
            let m = self.meta(cnode)?;
            if !m.alive {
                return Err(KError::InvalidCapability);
            }
            if m.ty != ObjType::CNode {
                return Err(KError::WrongObjectType);
            }
            m.slot_len
        };
        let mut deleted = 0;
        match slot {
            Some(s) => {
                if s >= n {
                    return Err(KError::RangeError);
                }
                match self.cnode_slot(cnode, s)? {
                    None => Err(KError::SlotEmpty),
                    Some(cap) => {
                        if self.cap(cap)?.alive() {
                            deleted += self.revoke_children(cap, &mut crate::core_io::NoArch)?;
                        }
                        Ok(deleted)
                    }
                }
            }
            None => {
                for s in 0..n {
                    if let Some(cap) = self.cnode_slot(cnode, s)? {
                        if self.cap(cap)?.alive() {
                            deleted += self.revoke_children(cap, &mut crate::core_io::NoArch)?;
                        }
                    }
                }
                Ok(deleted)
            }
        }
    }

    /// Xoá cap con/cháu của `root`; nếu `root` là cap Untyped thì finalise object + reset
    /// arena của cả cây Untyped (watermark về 0, thiết kế §4.2).
    pub(crate) fn revoke_children<A: crate::vm::ArchVmOps>(
        &mut self,
        root: CapId,
        arch: &mut A,
    ) -> Result<usize, KError> {
        if !self.cap(root)?.alive() {
            return Err(KError::InvalidCapability);
        }
        let mut doomed = [0u32; GENERAL_MAX_CAPS];
        let mut nd = 0usize;
        for idx in 1..=self.n_caps {
            let cap = cap_new(idx, self.caps[idx - 1].gen);
            if !self.caps[idx - 1].alive() || cap == root {
                continue;
            }
            let mut parent = self.caps[idx - 1].parent();
            let mut steps = 0usize;
            while let Some(p) = parent {
                if p == root {
                    push_id(&mut doomed, &mut nd, cap);
                    break;
                }
                let pidx = cap_idx(p);
                if pidx == 0 || pidx > self.n_caps {
                    break;
                }
                parent = self.caps[pidx - 1].parent();
                steps += 1;
                if steps > self.n_caps {
                    break;
                }
            }
        }

        let root_ty = self.cap(root)?.ty;
        let root_obj = self.cap(root)?.obj;
        if root_ty == ObjType::Untyped {
            let u_idx = self.object_index(root_obj)?;
            let mut dead = [0u32; GENERAL_MAX_OBJECTS];
            let mut ndead = 0usize;
            self.collect_untyped_tree(u_idx, &mut dead, &mut ndead);
            // **`KT-419b`** (`D2-274`) — **móc teardown** của đường **mô hình** `CNode.Revoke`
            // (Bẫy A: `Machine::revoke` giữ nguyên hành vi): gỡ mapping IO trỏ Frame của mọi
            // Untyped trong cây + giải phóng `IOSpace` của chúng **trước** khi object chết.
            // Không có bước này, dòng `IoTable` sẽ trỏ Frame/`IOSpace` đã chết (`check_ios` đỏ).
            self.io_teardown_untyped(arch, u_idx)?;
            let mut ti = 0usize;
            while ti < ndead {
                let oi = dead[ti] as usize - 1;
                if self.objects[oi].ty == ObjType::Untyped {
                    self.io_teardown_untyped(arch, oi)?;
                }
                ti += 1;
            }
            // Finalise CNode (seL4 `finaliseCNode`): cap nằm trong slot của CNode chết phải
            // chết theo **cả cây con của nó**, kể cả khi object đích còn sống.
            for &id in &dead[..ndead] {
                if self.objects[id as usize - 1].ty != ObjType::CNode {
                    continue;
                }
                let len = self.objects[id as usize - 1].slot_len;
                for s in 0..len {
                    if let Some(cap) = self.cnode_slot(id, s)? {
                        if self.cap(cap)?.alive() {
                            self.collect_subtree(cap, &mut doomed, &mut nd);
                        }
                    }
                }
            }
            // Slot của CNode chết không giữ cap nào.
            for &id in &dead[..ndead] {
                if self.objects[id as usize - 1].ty == ObjType::CNode {
                    let (base, len) = {
                        let m = &self.objects[id as usize - 1];
                        (m.slot_base, m.slot_len)
                    };
                    self.slots.fill_zero(base, len);
                }
            }
            // KT-18/KT-59: finalise TCB **trước** khi object chết (gỡ ready queue, `Dead`,
            // trả `sched_context` qua hook, ghi log) — như sim `revoke_children`.
            for &id in &dead[..ndead] {
                if self.objects[id as usize - 1].ty == ObjType::Tcb {
                    let _ = self.finalise_tcb(id);
                }
            }
            // **KT-63** — finalise IPC của object chết **trước** khi body về free-list:
            // Reply huỷ caller (`Cancelled + Ready`), Endpoint đánh thức Recv waiter + đếm
            // message bị huỷ (`ipc_dropped`), Notification đánh thức waiter (chống treo).
            for &id in &dead[..ndead] {
                match self.objects[id as usize - 1].ty {
                    ObjType::Reply => {
                        self.cancel_reply_object(id);
                    }
                    ObjType::Endpoint => self.finalise_endpoint_body(id),
                    ObjType::Notification => {
                        // **KT-64** — gỡ `SchedContext.bound` trỏ notification sắp chết.
                        self.drop_sched_binding_to_obj(id);
                        self.finalise_notification_body(id);
                    }
                    _ => {}
                }
            }
            // Đánh dấu chết + trả word slot pool + trả body TCB/SchedContext về free-list.
            for &id in &dead[..ndead] {
                let idx = id as usize - 1;
                let body = self.objects[idx].body;
                {
                    let m = &mut self.objects[idx];
                    m.alive = false;
                    m.body.alive = false;
                }
                match body.kind {
                    BODY_TCB => self.free_tcb_body(body.idx),
                    BODY_SC => self.free_sc_body(body.idx),
                    BODY_ENDPOINT => self.free_endpoint_body(body.idx),
                    BODY_REPLY => self.free_reply_body(body.idx),
                    BODY_NOTIFICATION => self.free_notification_body(body.idx),
                    BODY_IRQ_HANDLER => self.free_irq_handler_body(body.idx),
                    _ => {}
                }
                let (base, len) = (self.objects[idx].slot_base, self.objects[idx].slot_len);
                if len > 0 {
                    // Không còn free-list: byte slot trả lại **cùng** byte arena (`Region::reset`
                    // ngay dưới); chỉ xoá cửa sổ để không ai đọc rác.
                    self.slots.fill_zero(base, len);
                }
            }
            // Reset arena của **mọi** Untyped trong cây + Untyped gốc.
            //
            // **`KT-417k`** — Untyped **liên kết bảng VM** (`add_vm_untyped`) có **hai** sổ byte
            // (`Region.cursor` cho `check_bytes`, `vm.untypeds[u].bump` cho `check_objmem`); reset
            // một sổ mà bỏ sổ kia là trạng thái nửa vời mà `check_objmem` bắt được. Nên reset
            // **cả hai** rồi soi gương watermark (một nguồn: bảng VM).
            for &id in &dead[..ndead] {
                if let Some(r) = self.objects[id as usize - 1].region {
                    self.regions[r as usize].reset();
                }
                if let Some(u) = self.vm_untyped_index(id as usize - 1) {
                    self.vm.vm_untyped_reset(usize::from(u));
                    self.vm_sync_region(usize::from(u));
                }
            }
            if let Some(r) = self.objects[u_idx].region {
                self.regions[r as usize].reset();
            }
            if let Some(u) = self.vm_untyped_index(u_idx) {
                self.vm.vm_untyped_reset(usize::from(u));
                self.vm_sync_region(usize::from(u));
            }
            // Cap còn sống trỏ object vừa chết cũng phải chết (không cap nào trỏ object chết).
            for idx in 1..=self.n_caps {
                if self.caps[idx - 1].alive() && dead[..ndead].contains(&self.caps[idx - 1].obj) {
                    push_id(&mut doomed, &mut nd, cap_new(idx, self.caps[idx - 1].gen));
                }
            }
        }

        sort_dedup(&mut doomed, &mut nd);
        // **KT-63** — Reply mất cap cuối qua `Revoke` cũng phải huỷ đường reply (Q8): ghi lại
        // object Reply của các cap sắp chết để huỷ **sau** khi xoá (như `revoke_children` sim).
        let mut reply_objs = [0u32; GENERAL_MAX_CAPS];
        let mut n_reply = 0usize;
        // **`KT-419-fix`** — ghi lại object `IrqHandler` sắp mất cap (finalise **sau** khi xoá,
        // khi `live_caps_of` đã thấy 0) — cùng khuôn `reply_objs`.
        let mut irq_objs = [0u32; crate::machine::MAX_IRQ_HANDLERS];
        let mut n_irq = 0usize;
        for &cap in &doomed[..nd] {
            let c = self.caps[cap_idx(cap) - 1];
            if c.alive() && c.ty == ObjType::Reply && !reply_objs[..n_reply].contains(&c.obj) {
                reply_objs[n_reply] = c.obj;
                n_reply += 1;
            }
            if c.alive()
                && c.ty == ObjType::IrqHandler
                && n_irq < irq_objs.len()
                && !irq_objs[..n_irq].contains(&c.obj)
            {
                irq_objs[n_irq] = c.obj;
                n_irq += 1;
            }
        }
        let mut deleted = 0;
        for &cap in &doomed[..nd] {
            if self.caps[cap_idx(cap) - 1].alive() {
                self.clear_slot_of(cap);
                self.caps[cap_idx(cap) - 1].set_alive(false);
                deleted += 1;
            }
        }
        for &obj in &reply_objs[..n_reply] {
            self.cancel_reply_object(obj);
        }
        for &obj in &irq_objs[..n_irq] {
            let _ = self.finalise_irq_handler(obj);
        }
        self.clear_dead_reply_in_waiters();
        Ok(deleted)
    }

    // ------------------------------------------------------------- nội bộ

    /// Thêm **một** dòng [`Meta`] vào sổ cái — **fail-closed** cho mọi trường kiểu hẹp.
    ///
    /// **`KT-448`** (`D2-314`) — hết bảng object hoặc chỉ số vượt miền trường `u8`/`u16` đều trả
    /// **lỗi có tên** ([`KError::NotEnoughMemory`]/[`KError::RangeError`]) thay vì `assert!`
    /// (panic) hoặc `as u8` (cắt im lặng = trỏ **sai** Untyped/arena).
    ///
    /// | Trường | Miền | Vượt miền ⇒ |
    /// |---|---|---|
    /// | `Meta.untyped` (`Option<u8>`) | chỉ số object `≤ 255` | `NotEnoughMemory` |
    /// | `Meta.region` (`Option<u8>`) | `< MAX_UNTYPEDS` | `RangeError` |
    /// | `Meta.slots_meta` (`Option<u16>`) | `≤ MAX_SLOT_WORDS` | `RangeError` |
    ///
    /// Đường **harness** ([`Self::add_untyped`]/[`Self::add_cnode`]/[`Self::add_kernel_object`])
    /// giữ nguyên ngữ nghĩa cũ (lỗi init ⇒ panic) qua [`Self::push_meta_harness`].
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn push_meta(
        &mut self,
        ty: ObjType,
        untyped: Option<usize>,
        offset: usize,
        len: usize,
        region: Option<usize>,
        slots_meta: Option<usize>,
        slot_base: usize,
        slot_len: usize,
        body: BodyRef,
    ) -> Result<ObjId, KError> {
        // **`KT-469`** — kiểm **miền giá trị** (thuần, không đụng bảng) **trước** khi cấp ô:
        // nhờ vậy lỗi vẫn **nguyên tử** (0 object/0 cap/0 byte) như trước, kể cả khi ô được
        // tái chế (cấp ô đã tăng `generation`).
        // **KT-312/KT-410** — thu hẹp kiểu **có kiểm**: mỗi trường chỉ nhận giá trị trong miền
        // của bảng tương ứng. Trước KT-448 `untyped` là `assert!` (panic) còn `region`/
        // `slots_meta` là `as` không kiểm ở release — nay cả ba **fail-closed** bằng mã lỗi có
        // tên (`NotEnoughMemory` cho `untyped`: hết chỗ biểu diễn chỉ số trong `u8`).
        let untyped = match untyped {
            None => None,
            Some(u) => match u8::try_from(u) {
                Ok(v) => Some(v),
                Err(_) => return Err(KError::NotEnoughMemory),
            },
        };
        let region = match region {
            None => None,
            Some(r) => match u8::try_from(r) {
                Ok(v) if usize::from(v) < MAX_UNTYPEDS => Some(v),
                _ => return Err(KError::RangeError),
            },
        };
        let slots_meta = match slots_meta {
            None => None,
            Some(n) => match u16::try_from(n) {
                Ok(v) if usize::from(v) <= MAX_SLOT_WORDS => Some(v),
                _ => return Err(KError::RangeError),
            },
        };
        // **`KT-469`** — cấp **ô** (watermark hoặc ô chết thấp nhất trong free-list ngầm) rồi ghi
        // đè `Meta`; `generation` của ô đã được `alloc_object_slot` tăng nếu là ô tái chế.
        let idx = self.alloc_object_slot()?;
        let gen = self.objects[idx].gen;
        self.objects[idx] = Meta {
            ty,
            alive: true,
            untyped,
            offset,
            len,
            region,
            slots_meta,
            slot_len,
            slot_base,
            body,
            gen,
        };
        Ok((idx as ObjId) + 1)
    }

    /// **`KT-469`** (`D2-321` Tường #1) — **cấp một ô** của bảng `objects[]`.
    ///
    /// Chính sách **tái chế nhu cầu** (xem [`crate::kt469_tests`]): watermark còn chỗ ⇒ dùng ô
    /// mới (`generation = 0`); bảng **đầy** ⇒ lấy ô **chết** thấp nhất từ **free-list ngầm**
    /// (`alive == false` là mắt xích, **không** cần mảng/counters riêng ⇒ `Machine` **0 B** thêm)
    /// và **tăng `generation`**. Hết ô chết (hoặc mọi ô chết đã chạm `u16::MAX` — **chốt** để
    /// thế hệ không bao giờ tràn) ⇒ `NotEnoughMemory` như trước.
    fn alloc_object_slot(&mut self) -> Result<usize, KError> {
        if self.n_objects < self.objects.len() {
            let idx = self.n_objects;
            self.n_objects += 1;
            return Ok(idx);
        }
        let Some(idx) = self.object_slot_chet() else {
            return Err(KError::NotEnoughMemory);
        };
        // Ô chết: thế hệ +1 **ngay tại đây** — mọi cap cũ trỏ ô này mang `obj_gen` cũ nên
        // [`Self::cap`] từ chối (0 ABA), kể cả khi object mới **cùng kiểu**.
        self.objects[idx].gen = self.objects[idx].gen.saturating_add(1);
        self.objects[idx].alive = false;
        // **`KT-469`** — **xoá A3** của ô trước khi cấp lại: bảng VM (`VmObjMeta`) là sổ **song
        // song** theo chỉ số ô; `revoke_children` (đường `CNode.Revoke` của lõi) **không** ghi đè
        // A3 của object VM đã chết (chỉ đường `revoke_with_vm` làm), nên nếu ô được tái chế cho
        // một object lõi thì A3 cũ sẽ dính sang object **mới** ⇒ `check_objmem` đỏ. Xoá ở **một**
        // cửa cấp ô là bất biến "A3 chỉ thuộc object đang ở ô".
        self.vm.vm_set_meta(idx, crate::vm::VmObjMeta::EMPTY);
        Ok(idx)
    }

    /// Ô object **chết** thấp nhất còn tái chế được — mắt xích free-list ngầm.
    ///
    /// Ô có `gen == u16::MAX` **không** được cấp lại (chốt cấu trúc: thế hệ không bao giờ tràn,
    /// nên một `ObjId` cũ **không thể** trùng thế hệ với object mới ⇒ 0 ABA **theo cấu trúc**).
    fn object_slot_chet(&self) -> Option<usize> {
        (0..self.n_objects).find(|&i| !self.objects[i].alive && self.objects[i].gen < u16::MAX)
    }

    /// Ô cap **chết** thấp nhất còn tái chế được. Ô chết **còn giữ slot CNode** là trạng thái
    /// bất biến vỡ (`check_caps` báo "cap chet con giu slot") ⇒ **không** tái chế (fail-closed:
    /// rò chậm còn hơn alias âm thầm).
    fn cap_slot_chet(&self) -> Option<usize> {
        (0..self.n_caps).find(|&i| {
            !self.caps[i].alive() && self.caps[i].slot().is_none() && self.caps[i].gen < u16::MAX
        })
    }

    /// **`KT-469`** — cấp được **ít nhất một** ô object ngay bây giờ? (kiểm trước **rẻ**: chỉ
    /// quét ô chết khi bảng đã đầy).
    pub(crate) fn object_slot_available(&self) -> bool {
        self.n_objects < self.objects.len() || self.object_slot_chet().is_some()
    }

    /// **`KT-469`** — cấp được **ít nhất một** ô cap ngay bây giờ?
    pub(crate) fn cap_slot_available(&self) -> bool {
        self.n_caps < self.caps.len() || self.cap_slot_chet().is_some()
    }

    /// **`KT-469`** — còn cấp được `need` ô object (watermark + ô chết tái chế được)?
    pub(crate) fn object_slots_available(&self, need: usize) -> bool {
        let con_lai = self.objects.len().saturating_sub(self.n_objects);
        if con_lai >= need {
            return true;
        }
        let thieu = need - con_lai;
        let chet = (0..self.n_objects)
            .filter(|&i| !self.objects[i].alive && self.objects[i].gen < u16::MAX)
            .take(thieu)
            .count();
        chet == thieu
    }

    /// **`KT-469`** — còn cấp được `need` ô cap?
    pub(crate) fn cap_slots_available(&self, need: usize) -> bool {
        let con_lai = self.caps.len().saturating_sub(self.n_caps);
        if con_lai >= need {
            return true;
        }
        let thieu = need - con_lai;
        let chet = (0..self.n_caps)
            .filter(|&i| {
                !self.caps[i].alive()
                    && self.caps[i].slot().is_none()
                    && self.caps[i].gen < u16::MAX
            })
            .take(thieu)
            .count();
        chet == thieu
    }

    /// **`KT-469`** — ô thứ `k` (0-based) mà [`Self::alloc_object_slot`] **sẽ** cấp (dùng cho
    /// đường cần **dự đoán ô** trước khi cấp: VSpace phải biết `owner: u8` của mình trước).
    pub(crate) fn object_slot_thu_k(&self, k: usize) -> Option<usize> {
        let con_lai = self.objects.len().saturating_sub(self.n_objects);
        if k < con_lai {
            return Some(self.n_objects + k);
        }
        let mut can = k - con_lai;
        for i in 0..self.n_objects {
            if !self.objects[i].alive && self.objects[i].gen < u16::MAX {
                if can == 0 {
                    return Some(i);
                }
                can -= 1;
            }
        }
        None
    }

    /// **`KT-448`** — như [`Self::push_meta`] nhưng cho **đường harness** (`add_*`): lỗi cấp
    /// object là **lỗi init** (sim panic khi arena kernel đầy) nên giữ nguyên `panic` với thông
    /// điệp cũ. Ba lời gọi harness đều `untyped = None`, nên chỉ nhánh "hết bảng" là khả thi
    /// trên thực tế.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn push_meta_harness(
        &mut self,
        ty: ObjType,
        untyped: Option<usize>,
        offset: usize,
        len: usize,
        region: Option<usize>,
        slots_meta: Option<usize>,
        slot_base: usize,
        slot_len: usize,
        body: BodyRef,
    ) -> ObjId {
        match self.push_meta(
            ty, untyped, offset, len, region, slots_meta, slot_base, slot_len, body,
        ) {
            Ok(obj) => obj,
            Err(_) => panic!("vifast-core: hết bảng object ({})", self.objects.len()),
        }
    }

    pub(crate) fn push_cap(
        &mut self,
        obj: ObjId,
        ty: ObjType,
        parent: Option<CapId>,
        rights: u8,
        badge: Option<u64>,
    ) -> CapId {
        // **`KT-469`** — cấp ô cap: watermark, hoặc ô chết thấp nhất khi bảng đầy (free-list
        // ngầm; `generation` +1 khi tái chế). Hết ô ⇒ panic như trước (lỗi init/lập trình, mọi
        // caller đã kiểm sức chứa trước).
        let idx = if self.n_caps < self.caps.len() {
            let i = self.n_caps;
            self.n_caps += 1;
            i
        } else {
            let Some(i) = self.cap_slot_chet() else {
                panic!("vifast-core: hết bảng cap ({})", self.caps.len());
            };
            self.caps[i].gen = self.caps[i].gen.saturating_add(1);
            i
        };
        // **KT-417b** — `Cap` 32 B: dựng từ `EMPTY` rồi ghi qua API ngữ nghĩa (một nguồn sự thật
        // cho `Some`/`None` của MDB/slot/badge).
        let mut c = Cap::EMPTY;
        c.obj = obj;
        c.ty = ty;
        c.rights = rights;
        c.set_parent(parent);
        c.set_badge(badge);
        c.set_alive(true);
        // **`KT-469`** — thế hệ ô cap + **ảnh chụp** thế hệ object để `cap()`/`check_caps`
        // chặn ABA (cap cũ **không** trỏ nhầm object mới **cùng kiểu** ở ô đã tái chế).
        c.gen = self.caps[idx].gen;
        c.obj_gen = self
            .objects
            .get(obj as usize - 1)
            .map(|m| m.gen)
            .unwrap_or(0);
        self.caps[idx] = c;
        // **`KT-469b`** — `CapId` mang **thế hệ ô cap** (bit 16..) + chỉ số 1-based (11 bit thấp);
        // ô chưa tái chế (`gen == 0`) ⇒ giá trị **đúng** bằng chỉ số 1-based cũ.
        cap_new(idx + 1, self.caps[idx].gen)
    }

    /// **`KT-469b`** — **tổ tiên sống gần nhất** của cap cha `parent` (MDB kiểu seL4): trả `Some`
    /// khi cap đó **còn sống**; đi lên cạnh cha khi nó đã chết; `None` khi hết chuỗi hoặc gặp
    /// `CapId` ngoài dải (fail-closed — không đoán).
    ///
    /// Tách khỏi `delete`/`drop_root_cap` (cùng một vòng `while` trước đây) để **một** chỗ duy
    /// nhất biết cách đọc `CapId` (chỉ số ô + thế hệ) khi đi cây MDB.
    fn nearest_live_ancestor(&self, mut parent: Option<CapId>) -> Option<CapId> {
        while let Some(p) = parent {
            let pidx = cap_idx(p);
            if pidx == 0 || pidx > self.n_caps {
                return None;
            }
            let c = &self.caps[pidx - 1];
            if c.alive() {
                return Some(p);
            }
            parent = c.parent();
        }
        None
    }

    fn tcb_body_available(&self) -> bool {
        self.n_tcb_free > 0 || self.n_tcbs < self.tcbs.len()
    }

    fn sc_body_available(&self) -> bool {
        self.n_sc_free > 0 || self.n_scs < self.scs.len()
    }

    pub(super) fn alloc_tcb_body(&mut self) -> Option<BodyRef> {
        let idx = if self.n_tcb_free > 0 {
            self.n_tcb_free -= 1;
            self.tcb_free[self.n_tcb_free] as usize
        } else if self.n_tcbs < self.tcbs.len() {
            let i = self.n_tcbs;
            self.n_tcbs += 1;
            i
        } else {
            return None;
        };
        self.tcbs[idx] = TcbData::EMPTY;
        Some(BodyRef {
            kind: BODY_TCB,
            idx: idx as u16,
            alive: true,
        })
    }

    pub(super) fn alloc_sc_body(&mut self) -> Option<BodyRef> {
        let idx = if self.n_sc_free > 0 {
            self.n_sc_free -= 1;
            self.sc_free[self.n_sc_free] as usize
        } else if self.n_scs < self.scs.len() {
            let i = self.n_scs;
            self.n_scs += 1;
            i
        } else {
            return None;
        };
        self.scs[idx] = ScData::EMPTY;
        Some(BodyRef {
            kind: BODY_SC,
            idx: idx as u16,
            alive: true,
        })
    }

    fn free_tcb_body(&mut self, idx: u16) {
        if self.n_tcb_free < self.tcb_free.len() {
            self.tcb_free[self.n_tcb_free] = idx;
            self.n_tcb_free += 1;
        }
    }

    fn free_sc_body(&mut self, idx: u16) {
        if self.n_sc_free < self.sc_free.len() {
            self.sc_free[self.n_sc_free] = idx;
            self.n_sc_free += 1;
        }
    }

    pub(crate) fn endpoint_body_available(&self) -> bool {
        self.n_endpoint_free > 0 || self.n_endpoints < self.endpoints.len()
    }

    pub(crate) fn reply_body_available(&self) -> bool {
        self.n_reply_free > 0 || self.n_replies < self.replies.len()
    }

    pub(crate) fn notification_body_available(&self) -> bool {
        self.n_notification_free > 0 || self.n_notifications < self.notifications.len()
    }

    pub(super) fn alloc_endpoint_body(&mut self) -> Option<BodyRef> {
        let idx = if self.n_endpoint_free > 0 {
            self.n_endpoint_free -= 1;
            self.endpoint_free[self.n_endpoint_free] as usize
        } else if self.n_endpoints < self.endpoints.len() {
            let i = self.n_endpoints;
            self.n_endpoints += 1;
            i
        } else {
            return None;
        };
        self.endpoints[idx] = EndpointData::EMPTY;
        Some(BodyRef {
            kind: BODY_ENDPOINT,
            idx: idx as u16,
            alive: true,
        })
    }

    pub(super) fn alloc_reply_body(&mut self) -> Option<BodyRef> {
        let idx = if self.n_reply_free > 0 {
            self.n_reply_free -= 1;
            self.reply_free[self.n_reply_free] as usize
        } else if self.n_replies < self.replies.len() {
            let i = self.n_replies;
            self.n_replies += 1;
            i
        } else {
            return None;
        };
        self.replies[idx] = ReplyData::EMPTY;
        Some(BodyRef {
            kind: BODY_REPLY,
            idx: idx as u16,
            alive: true,
        })
    }

    pub(super) fn alloc_notification_body(&mut self) -> Option<BodyRef> {
        let idx = if self.n_notification_free > 0 {
            self.n_notification_free -= 1;
            self.notification_free[self.n_notification_free] as usize
        } else if self.n_notifications < self.notifications.len() {
            let i = self.n_notifications;
            self.n_notifications += 1;
            i
        } else {
            return None;
        };
        self.notifications[idx] = NotificationData::default();
        Some(BodyRef {
            kind: BODY_NOTIFICATION,
            idx: idx as u16,
            alive: true,
        })
    }

    fn free_endpoint_body(&mut self, idx: u16) {
        // Message đang chờ trong hàng của Endpoint bị finalise phải trả về pool (không rò
        // chỉ số pool sau revoke) — tương đương sim huỷ `Box` khi body chết.
        let mut q = self.endpoints[idx as usize].send;
        while let Some(m) = q.pop_front(&self.ipc_msgs) {
            self.free_ipc_msg(m);
        }
        self.endpoints[idx as usize] = EndpointData::EMPTY;
        if self.n_endpoint_free < self.endpoint_free.len() {
            self.endpoint_free[self.n_endpoint_free] = idx;
            self.n_endpoint_free += 1;
        }
    }

    fn free_reply_body(&mut self, idx: u16) {
        self.replies[idx as usize] = ReplyData::EMPTY;
        if self.n_reply_free < self.reply_free.len() {
            self.reply_free[self.n_reply_free] = idx;
            self.n_reply_free += 1;
        }
    }

    fn free_notification_body(&mut self, idx: u16) {
        self.notifications[idx as usize] = NotificationData::default();
        if self.n_notification_free < self.notification_free.len() {
            self.notification_free[self.n_notification_free] = idx;
            self.n_notification_free += 1;
        }
    }

    /// **`KT-469`** — **hook test-only**: hồi sinh một cap đã chết (mô phỏng **đúng** lỗi mà
    /// `generation` sinh ra để chặn: một cap lẽ ra phải chết nhưng còn cờ `alive`).
    ///
    /// Dùng ở [`crate::kt469_tests::kt469_generation_chan_aba`] để chứng minh `Cap::obj_gen`
    /// **thật sự** chặn ABA — không chỉ dựa vào việc "cap đã chết thì `alive == false`".
    #[cfg(test)]
    pub(crate) fn kt469_gia_lap_cap_song(&mut self, cap: CapId) {
        let Some(i) = crate::error::cap_slot0(cap) else {
            return;
        };
        if let Some(c) = self.caps.get_mut(i) {
            c.set_alive(true);
        }
    }

    pub(crate) fn object_index(&self, obj: ObjId) -> Result<usize, KError> {
        if obj == 0 || obj as usize > self.n_objects {
            return Err(KError::InvalidCapability);
        }
        Ok(obj as usize - 1)
    }
}
