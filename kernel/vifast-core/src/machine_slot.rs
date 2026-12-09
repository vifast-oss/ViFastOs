// SPDX-License-Identifier: MIT OR Apache-2.0
//! Truy cập **slot CNode** của [`Machine`] — KT-64: slot đọc/ghi trực tiếp trong **cửa sổ byte
//! slot của arena** ([`crate::slotmem`]), không còn pool riêng. Tách khỏi `machine.rs` để giữ
//! luật R1 (≤ 1.500 dòng/tệp); cùng `impl Machine` nên API không đổi.

use crate::error::{cap_gen_of, cap_idx, cap_slot0, CapId, KError, ObjId, ObjType, SlotRef};
use crate::machine::{Cap, Machine, Meta};
use crate::observer::CoreObserver;
use crate::spec::{CNODE_BASE_BYTES, SLOT_BYTES};
use crate::store::{KernelStore, SlotWindow};

impl<S: KernelStore, O: CoreObserver> Machine<S, O> {
    /// Số slot của CNode (đọc được cả sau khi CNode chết — như `Meta::slots` của sim).
    pub fn cnode_slot_count(&self, cnode: ObjId) -> Result<usize, KError> {
        let m = self.meta(cnode)?;
        if !m.alive {
            return m.slots_meta.map(usize::from).ok_or(KError::WrongObjectType);
        }
        if m.ty != ObjType::CNode {
            return Err(KError::WrongObjectType);
        }
        Ok(m.slot_len)
    }

    /// **KT-64** — cửa sổ **byte slot trong arena** của CNode: `(PA probe, số byte slot)`.
    ///
    /// - CNode **Retype từ Untyped** ⇒ `Some((region.base + offset + cnode_base, slots*48))`:
    ///   đây là **đúng** byte slot nằm trong vùng Untyped (D2-83: `base` là **nhãn PA**; core
    ///   không dereference — TAP chỉ so nhãn/khoảng).
    /// - CNode **harness** (`add_cnode`/`add_kernel_object`) ⇒ `None`: như `add_cnode` của sim,
    ///   CNode do kernel cấp **không** tiêu byte arena (byte slot của nó ở vùng B của
    ///   [`SlotMem`], không thuộc Untyped nào).
    /// - CNode đã chết / sai kiểu ⇒ `Ok(None)`/lỗi như [`Machine::cnode_slot_count`].
    pub fn cnode_slot_span(&self, cnode: ObjId) -> Result<Option<(u64, usize)>, KError> {
        let m = self.meta(cnode)?;
        if m.ty != ObjType::CNode {
            return Err(KError::WrongObjectType);
        }
        if !m.alive {
            return Ok(None);
        }
        let n = m
            .slots_meta
            .map(usize::from)
            .ok_or(KError::WrongObjectType)?;
        let Some(u_idx) = m.untyped.map(usize::from) else {
            // CNode harness: không tiêu byte arena (như `add_cnode` của sim).
            return Ok(None);
        };
        let region = self
            .objects
            .get(u_idx)
            .and_then(|u| u.region.map(usize::from))
            .ok_or(KError::WrongObjectType)?;
        let pa = self.regions[region]
            .base
            .saturating_add(m.offset as u64)
            .saturating_add(CNODE_BASE_BYTES as u64);
        Ok(Some((pa, n.saturating_mul(SLOT_BYTES))))
    }

    pub(crate) fn meta(&self, obj: ObjId) -> Result<&Meta, KError> {
        Ok(&self.objects[self.object_index(obj)?])
    }

    /// Cap theo `CapId`. **`KT-469`** — thêm **kiểm thế hệ object**; **`KT-469b`** — thêm **kiểm
    /// thế hệ ô cap** (chặn ABA **theo ô cap**, không chỉ theo object).
    ///
    /// # Hai thế hệ được kiểm
    ///
    /// 1. **`Cap.obj_gen`** (`KT-469`): cap **sống** phải mang `obj_gen` **đúng** thế hệ hiện tại
    ///    của ô object. Ô object bị `Delete`/`Revoke`/`finalise` rồi **tái chế** ⇒ thế hệ đổi ⇒
    ///    cap cũ (nếu vì lỗi còn cờ `alive`) bị từ chối `InvalidCapability` thay vì **âm thầm**
    ///    đọc object mới **cùng kiểu**.
    /// 2. **`Cap.gen`** (`KT-469b`): `CapId` mang theo **thế hệ ô cap** ([`cap_gen_of`]) và giá
    ///    trị đó phải **đúng** `caps[ô].gen`. Ô cap bị `delete`/`revoke`/`finalise` trả free-list
    ///    rồi **cấp lại** cho cap **khác** ⇒ thế hệ ô +1 ⇒ **mọi** `CapId` cũ của ô đó (đã trao
    ///    cho nền tảng/hàng đợi/IPC) bị từ chối **fail-closed** thay vì trúng cap mới (ABA).
    ///
    /// Hai phép kiểm **độc lập**: (1) chặn `CapId` cũ trỏ object **khác** sau tái chế **ô
    /// object**; (2) chặn `CapId` cũ trỏ cap **khác** sau tái chế **ô cap**. Chỉ có (3) — kiểm cả
    /// hai — cho bất biến "một `CapId` chỉ định danh **một** cap suốt vòng đời".
    ///
    /// Không đổi ngữ nghĩa cũ: cap sống trỏ object **còn sống** luôn có `obj_gen == Meta.gen`
    /// (thế hệ chỉ tăng khi ô được cấp lại, tức object cũ đã chết), và `CapId` mà
    /// [`Self::push_cap`] trả về luôn mang đúng `Cap.gen` hiện tại của ô.
    pub(crate) fn cap(&self, cap: CapId) -> Result<&Cap, KError> {
        let idx = cap_idx(cap);
        if idx == 0 || idx > self.n_caps {
            return Err(KError::InvalidCapability);
        }
        let c = &self.caps[idx - 1];
        // **`KT-469b`** — thế hệ ô cap: `CapId` phải mang đúng thế hệ **hiện tại** của ô. `CapId`
        // chỉ có chỉ số (`cap_gen_of == 0`) vẫn qua được khi ô **chưa** tái chế (`Cap.gen == 0`),
        // nên giá trị 1-based cũ giữ nguyên ngữ nghĩa ở mọi kịch bản chưa cạn bảng cap.
        if cap_gen_of(cap) != c.gen {
            return Err(KError::InvalidCapability);
        }
        if c.alive() {
            let obj = c.obj;
            if obj == 0 || obj as usize > self.n_objects {
                return Err(KError::InvalidCapability);
            }
            if self.objects[obj as usize - 1].gen != c.obj_gen {
                return Err(KError::InvalidCapability);
            }
        }
        Ok(c)
    }

    /// **`KT-469b`** — cap **còn sống** và **đúng danh tính** `CapId` (chỉ số **và** thế hệ ô).
    ///
    /// Dùng ở nơi chỉ có `CapId` trong tay nhưng **không** muốn dựng lỗi: snapshot cap của IPC
    /// ([`crate::core_capxfer`]), Recv waiter ([`crate::core_finalise`]), `A3.cap` của bảng VM.
    /// Trả `None` khi: ô ngoài dải, cap **đã chết**, hoặc **thế hệ lệch** (ô đã bị tái chế cho
    /// cap khác — đúng ca ABA mà `KT-469b` đóng).
    ///
    /// Khác [`Self::cap`]: hàm này **không** trả cap đã chết và **không** phân biệt mã lỗi (nơi
    /// gọi đã có ngữ nghĩa riêng: "coi như không cấp cap" / `InvalidCapability`).
    pub(crate) fn live_cap(&self, cap: CapId) -> Option<&Cap> {
        let idx = cap_idx(cap);
        if idx == 0 || idx > self.n_caps {
            return None;
        }
        let c = &self.caps[idx - 1];
        if !c.alive() || cap_gen_of(cap) != c.gen {
            return None;
        }
        Some(c)
    }

    pub(crate) fn cnode_slot(&self, cnode: ObjId, slot: usize) -> Result<Option<CapId>, KError> {
        let m = self.meta(cnode)?;
        if !m.alive {
            let n = m
                .slots_meta
                .map(usize::from)
                .ok_or(KError::WrongObjectType)?;
            return if slot < n {
                Ok(None)
            } else {
                Err(KError::RangeError)
            };
        }
        if m.ty != ObjType::CNode {
            return Err(KError::WrongObjectType);
        }
        if slot >= m.slot_len {
            return Err(KError::RangeError);
        }
        let word = self.slots.get(m.slot_base, slot);
        Ok(if word == 0 { None } else { Some(word) })
    }

    pub(crate) fn cnode_set_slot(
        &mut self,
        cnode: ObjId,
        slot: usize,
        cap: Option<CapId>,
    ) -> Result<(), KError> {
        let (base, len) = {
            let m = self.meta(cnode)?;
            // Như sim `cnode_set_slot` → `body_mut`: object đã finalise ⇒ `Dead` ⇒
            // `InvalidCapability`; object sống sai kiểu ⇒ `WrongObjectType`.
            if !m.alive {
                return Err(KError::InvalidCapability);
            }
            if m.ty != ObjType::CNode {
                return Err(KError::WrongObjectType);
            }
            (m.slot_base, m.slot_len)
        };
        if slot >= len {
            return Err(KError::RangeError);
        }
        self.slots.set(base, slot, cap.unwrap_or(0));
        Ok(())
    }

    pub(crate) fn check_cnode_slot(&self, cnode: ObjId, slot: usize) -> Result<(), KError> {
        let n = self.cnode_slot_count(cnode)?;
        if slot >= n {
            return Err(KError::RangeError);
        }
        Ok(())
    }

    pub(crate) fn clear_slot_of(&mut self, cap: CapId) {
        // **`KT-469b`** — `CapId == 0` (sentinel) **không** phải ô 0: fail-closed, không chạm ô.
        let Some(i) = cap_slot0(cap) else {
            return;
        };
        let slot = self.caps.get_mut(i).and_then(|c| {
            let s = c.slot();
            c.set_slot(None);
            s
        });
        if let Some(SlotRef { cnode, slot: s }) = slot {
            if let Ok(Some(cur)) = self.cnode_slot(cnode, s) {
                if cur == cap {
                    let _ = self.cnode_set_slot(cnode, s, None);
                }
            }
        }
    }
}
