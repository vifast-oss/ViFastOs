// SPDX-License-Identifier: Apache-2.0 OR MIT
//! **`KT-419`** (`D2-269` Q1/Q2/Q3/Q5) — **bảng IRQ của `Machine`**: `IrqControl` (12) cấp
//! `IrqHandler` (13) theo **line**, driver U-mode nhận ngắt qua `Notification`.
//!
//! # Vì sao bảng nằm trong `Machine` (không phải object layer)
//!
//! `spec/abi.toml` nâng `IrqControl`/`IrqHandler` lên `core` ở `KT-419`; ngữ nghĩa "một line ↔
//! một handler sống" và "một `Notification` ↔ một TCB **hoặc** một handler" là **bất biến của
//! mô hình**, không phải của MMIO. Bảng đặt trong `Machine` để `check_notifications`/
//! `finalise_notification_body`/`CNode.Revoke` thấy **cùng** một nguồn sự thật; phần cứng
//! (PLIC/GIC/IOAPIC) chỉ đi qua hook [`crate::syscall::SyscallEnv::irq_line_set`] — core **không**
//! chạm MMIO (D2-83).
//!
//! # Nguồn `IrqControl` — cấm `Untyped.Retype` (chống leo thang đặc quyền)
//!
//! **`D2-269` Q1**: `IrqControl` **chỉ** dựng qua [`crate::Machine::add_kernel_object`] (kernel
//! giữ cap gốc rồi cấp có kiểm soát). Nếu mở `Untyped.Retype(IrqControl)` thì tiến trình U-mode
//! thường chiếm được line UART/timer. [`crate::Machine::retype`] trả `NotSupported` cho
//! `IrqControl`/`IrqHandler`; **`D2-269` Q2**: `IrqHandler` **chỉ** sinh từ
//! [`crate::Machine::irq_get_line`] (trùng line ⇒ `Busy` 14), **không** là đích `Retype`.
//!
//! # Ngữ nghĩa mask/Ack (ca âm bắt buộc #1)
//!
//! Kernel **mask line** khi giao ngắt ([`crate::Machine::irq_deliver`] xoá cờ `ENABLED`), driver
//! phải gọi `IrqHandler.Ack` để **unmask** ([`crate::Machine::irq_handler_ack`]) — bỏ `Ack` thì
//! line ở nguyên trạng thái masked và ngắt **không** tái phát. Đây là lý do đột biến
//! `mut-irq-no-ack` phải KILLED (xem `v2/test/mutants.toml`): nếu `Ack` không có tác dụng (hoặc
//! kernel tự unmask lúc `complete`) thì ca âm #1 vẫn xanh giả.
//!
//! # `KT-419c` — MSI (`GetMsi`)
//!
//! `IrqHandler` cũng sinh từ [`crate::Machine::irq_get_msi`] cho **MSI vector** (`IRQ_FLAG_MSI`),
//! nhưng **routing** `(bdf, vector)` + lập trình PCI MSI/MSI-X nằm ở **bảng của nền tảng**
//! (`D2-269`): `Machine` phải giữ `180112 B` / `PARTS = 31` / `scalars = 311`, nên **không** thêm
//! cột nào vào [`IrqTable`]. Bất biến core giữ là **một vector ↔ một handler sống** (trùng ⇒
//! `Busy` 14) và hook-before-commit nguyên tử như `KT-419-fix`.
//!
//! `#![forbid(unsafe_code)]` của crate áp nguyên; 0 cấp phát, 0 `unwrap`.

use crate::error::{CheckFailure, KError, ObjId, ObjType};
use crate::machine::{Machine, MAX_IRQ_HANDLERS};
use crate::objmeta::{BodyRef, BODY_IRQ_HANDLER};
use crate::observer::CoreObserver;
use crate::store::KernelStore;

/// Chỉ số **không** có handler (sentinel của free-list) — `u16::MAX` không phải chỉ số bảng.
pub const IRQ_HANDLER_NONE: u16 = u16::MAX;

/// Cờ một dòng `IrqHandlerData`: slot **đang sống**.
pub const IRQ_FLAG_ALIVE: u8 = 1 << 0;
/// Cờ: line đang **bật** trên nền tảng (kernel bật khi bind `Notification`, xoá khi giao ngắt).
pub const IRQ_FLAG_ENABLED: u8 = 1 << 1;
/// Cờ: handler nhận ngắt theo **MSI** (dành cho `KT-419c`; `KT-419` chỉ cấp `line`).
pub const IRQ_FLAG_MSI: u8 = 1 << 2;

/// Trạng thái một handler cho test/TAP (`# irq:` evidence) — **không** phải ABI.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IrqHandlerState {
    /// Line nền tảng.
    pub line: u16,
    /// Số ngắt kernel **đã giao** cho handler.
    pub delivered: u32,
    /// Số lần driver đã `Ack`.
    pub acked: u32,
    /// Line đang bật trên nền tảng (`false` ⇒ masked — chưa `Ack`).
    pub enabled: bool,
    /// `Notification` đang gắn (`0` = chưa).
    pub notification: ObjId,
    /// Hart nhận ngắt (`KT-419` ghim BSP `0`).
    pub hart: u8,
    /// **`KT-419c`** — handler cấp cho **MSI** (`GetMsi`) thay vì line cứng (`GetLine`).
    pub msi: bool,
}

impl IrqHandlerState {
    /// **`KT-419`** — số ngắt **chưa** được `Ack` (`delivered - acked`); `> 0` ⇒ line đang masked
    /// và driver **phải** gọi `IrqHandler.Ack` để nhận ngắt kế.
    pub const fn pending_ack(&self) -> u32 {
        self.delivered.saturating_sub(self.acked)
    }
}

/// Một dòng bảng `IrqTable` — **16 B** (đo bằng test `irq_table_dung_288_byte`).
///
/// `notification = 0` ⇔ chưa gắn (`ObjId` 1-based nên `0` là sentinel an toàn); `acked` là **bộ
/// đếm** (không phải cờ) để `Ack` idempotent theo từng ngắt: `acked == delivered` ⇒ không còn
/// ngắt chờ ack.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IrqHandlerData {
    /// `Notification` đang gắn (`0` = chưa).
    pub(crate) notification: ObjId,
    /// Số ngắt đã giao.
    pub(crate) delivered: u32,
    /// Số lần `Ack`.
    pub(crate) acked: u32,
    /// Line nền tảng.
    pub(crate) line: u16,
    /// `IRQ_FLAG_*`.
    pub(crate) flags: u8,
    /// Hart nhận (`KT-419`: BSP `0`).
    pub(crate) hart: u8,
}

impl IrqHandlerData {
    /// Dòng rỗng — `const` để dựng `IrqTable::EMPTY` trong `.bss` (0 cấp phát).
    pub(crate) const EMPTY: Self = Self {
        notification: 0,
        delivered: 0,
        acked: 0,
        line: 0,
        flags: 0,
        hart: 0,
    };

    /// Slot đang sống.
    pub(crate) const fn alive(&self) -> bool {
        self.flags & IRQ_FLAG_ALIVE != 0
    }

    /// Line đang bật trên nền tảng.
    pub(crate) const fn enabled(&self) -> bool {
        self.flags & IRQ_FLAG_ENABLED != 0
    }
}

/// **`IrqTable`** — **một** struct trong [`Machine`] (`D2-269`): `[IrqHandlerData; 16]` (256 B) +
/// free-list chỉ số (32 B) = **288 B**, đúng pin `179824 + 288 = 180112` (trần `184832` không nới).
///
/// Free-list dùng **sentinel** `IRQ_HANDLER_NONE` thay bộ đếm rời: số phần tử tự do = vị trí
/// `NONE` đầu tiên (`n_free` quét ≤ 16 u16 — rẻ hơn 8 B đệm căn lề của một `usize` đếm, và giữ
/// đúng 288 B để phép đo dấu chân là **pin thật**).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IrqTable {
    /// Body của từng handler (chỉ số = `BodyRef.idx` của object `IrqHandler`).
    pub(crate) entries: [IrqHandlerData; MAX_IRQ_HANDLERS],
    /// Free-list chỉ số; phần đuôi = [`IRQ_HANDLER_NONE`].
    pub(crate) free: [u16; MAX_IRQ_HANDLERS],
}

impl IrqTable {
    /// Bảng rỗng — `const` cho `.bss` ([`Machine::with_observer`]/[`Machine::init_zeroed`]).
    /// Free-list **đầy** 16 chỉ số (đuôi `IRQ_HANDLER_NONE` chỉ xuất hiện sau khi cấp handler).
    pub const EMPTY: Self = Self {
        entries: [IrqHandlerData::EMPTY; MAX_IRQ_HANDLERS],
        free: [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15],
    };

    /// Số slot còn trống = vị trí `IRQ_HANDLER_NONE` đầu tiên.
    pub fn n_free(&self) -> usize {
        let mut i = 0usize;
        while i < MAX_IRQ_HANDLERS && self.free[i] != IRQ_HANDLER_NONE {
            i += 1;
        }
        i
    }

    /// Cấp một slot (LIFO); `None` ⇔ bảng đầy.
    fn pop_free(&mut self) -> Option<u16> {
        let n = self.n_free();
        if n == 0 {
            return None;
        }
        let idx = self.free[n - 1];
        self.free[n - 1] = IRQ_HANDLER_NONE;
        Some(idx)
    }

    /// Trả một slot về free-list (bỏ qua nếu đã có/ngoài biên — idempotent).
    fn push_free(&mut self, idx: u16) {
        if idx as usize >= MAX_IRQ_HANDLERS {
            return;
        }
        let n = self.n_free();
        if n < MAX_IRQ_HANDLERS {
            self.free[n] = idx;
        }
    }
}

impl<S: KernelStore, O: CoreObserver> Machine<S, O> {
    // ------------------------------------------------------------------ truy vấn

    /// Chỉ số bảng của object `IrqHandler` (kiểm **loại** + body sống).
    pub fn irq_handler_index(&self, handler: ObjId) -> Result<usize, KError> {
        let m = self.meta(handler)?;
        if m.ty != ObjType::IrqHandler {
            return Err(KError::WrongObjectType);
        }
        if !m.alive || m.body.kind != BODY_IRQ_HANDLER || !m.body.alive {
            return Err(KError::InvalidCapability);
        }
        let idx = usize::from(m.body.idx);
        if idx >= MAX_IRQ_HANDLERS || !self.irqs.entries[idx].alive() {
            return Err(KError::InvalidCapability);
        }
        Ok(idx)
    }

    /// Object của slot `idx` (quét bảng — 16 handler nên O(n) rẻ; **một** nguồn dữ liệu).
    pub fn irq_handler_object(&self, idx: usize) -> Option<ObjId> {
        let mut i = 0usize;
        while i < self.n_objects {
            let m = &self.objects[i];
            if m.alive
                && m.ty == ObjType::IrqHandler
                && m.body.kind == BODY_IRQ_HANDLER
                && m.body.alive
                && usize::from(m.body.idx) == idx
            {
                return Some((i as u32) + 1);
            }
            i += 1;
        }
        None
    }

    /// **`KT-419`** — object `IrqHandler` đang sống của `line` (`None` ⇔ chưa cấp).
    pub fn irq_line_handler(&self, line: u16) -> Option<ObjId> {
        let mut i = 0usize;
        while i < MAX_IRQ_HANDLERS {
            let e = &self.irqs.entries[i];
            if e.alive() && e.line == line {
                return self.irq_handler_object(i);
            }
            i += 1;
        }
        None
    }

    /// Số handler **đang sống** (chẩn đoán/TAP; ≤ [`MAX_IRQ_HANDLERS`]).
    pub fn irq_live_handlers(&self) -> usize {
        self.irqs.entries.iter().filter(|e| e.alive()).count()
    }

    /// Line của handler (`InvalidCapability` nếu object không còn/đã chết).
    pub fn irq_handler_line(&self, handler: ObjId) -> Result<u16, KError> {
        let idx = self.irq_handler_index(handler)?;
        Ok(self.irqs.entries[idx].line)
    }

    /// `Notification` đang gắn với handler (`None` = chưa) — **API test/TAP** của Q5.
    pub fn irq_handler_notification(&self, handler: ObjId) -> Result<Option<ObjId>, KError> {
        let idx = self.irq_handler_index(handler)?;
        let n = self.irqs.entries[idx].notification;
        Ok(if n == 0 { None } else { Some(n) })
    }

    /// Ảnh chụp trạng thái handler (delivered/acked/enabled/notification/hart).
    pub fn irq_handler_state(&self, handler: ObjId) -> Result<IrqHandlerState, KError> {
        let idx = self.irq_handler_index(handler)?;
        let e = &self.irqs.entries[idx];
        Ok(IrqHandlerState {
            line: e.line,
            delivered: e.delivered,
            acked: e.acked,
            enabled: e.enabled(),
            notification: e.notification,
            hart: e.hart,
            msi: e.flags & IRQ_FLAG_MSI != 0,
        })
    }

    // -------------------------------------------------------------- cấp handler

    /// **`IrqControl.GetLine`** (`D2-269` Q1/Q2) — cấp `IrqHandler` cho `line` và **cài cap** vào
    /// slot trống đầu tiên của CSpace `cspace`; trả `(slot, handler)`.
    ///
    /// # Biên line (`KT-419-fix` — lỗi review W8h-1)
    ///
    /// PLIC cổ điển chỉ có line **1..=1023** (`line 0` = "không có nguồn"). `min_line`/`max_line`
    /// là dải line **hợp lệ** của nền tảng ([`crate::syscall::SyscallEnv::irq_line_min`]/
    /// [`crate::syscall::SyscallEnv::irq_line_count`]) ⇒ `line < min_line` **và**
    /// `line > max_line` đều là `RangeError` 19. `KT-419c`: aarch64 khai `min_line = 32` (INTID
    /// SGI/PPI `0..31` **không** phải SPI ⇒ một handler ở đó không bao giờ nhận ngắt — đúng lỗi
    /// `KT-419-fix` nhưng ở biên dưới). Trước bản vá core chỉ so `line > max_line` nên
    /// `GetLine(0)`/`GetLine(1024)` trả `Ok`, tạo handler không bao giờ nhận ngắt (và
    /// `SetNotification` sau đó `IllegalOperation`) — line/handler kẹt.
    pub fn irq_get_line(
        &mut self,
        cspace: ObjId,
        line: u16,
        min_line: u16,
        max_line: u16,
    ) -> Result<(usize, ObjId), KError> {
        if line < min_line || line > max_line {
            return Err(KError::RangeError);
        }
        if self.irq_line_handler(line).is_some() {
            return Err(KError::Busy);
        }
        let n_slots = self.cnode_slot_count(cspace)?;
        let mut slot = usize::MAX;
        let mut s = 0usize;
        while s < n_slots {
            if self.cnode_slot(cspace, s)?.is_none() {
                slot = s;
                break;
            }
            s += 1;
        }
        if slot == usize::MAX {
            return Err(KError::Busy);
        }
        let idx = self.irqs.pop_free().ok_or(KError::Busy)?;
        // **`KT-469`** — ô chết tái chế được vẫn cấp được (free-list ngầm trong ô chết).
        if !self.object_slot_available() || !self.cap_slot_available() {
            self.irqs.push_free(idx);
            return Err(KError::Busy);
        }
        let handler = self.push_meta(
            ObjType::IrqHandler,
            None,
            0,
            0,
            None,
            None,
            0,
            0,
            BodyRef {
                kind: BODY_IRQ_HANDLER,
                idx,
                alive: true,
            },
        )?;
        self.irqs.entries[usize::from(idx)] = IrqHandlerData {
            notification: 0,
            delivered: 0,
            acked: 0,
            line,
            flags: IRQ_FLAG_ALIVE,
            hart: 0,
        };
        let cap = self.push_cap(
            handler,
            ObjType::IrqHandler,
            None,
            crate::spec::RIGHTS_ALL,
            None,
        );
        match self.put_cap(cspace, slot, cap) {
            Ok(()) => Ok((slot, handler)),
            Err(e) => {
                // Nguyên tử: slot đã kiểm rỗng nên nhánh này là bất biến nội bộ; dọn để không để
                // lại handler mồ côi (không có cap nào trỏ tới).
                self.free_irq_handler_body(idx);
                Err(e)
            }
        }
    }

    /// **`IrqControl.GetMsi`** (`KT-419c`, `D2-269` Q3/Q4) — cấp `IrqHandler` cho **MSI vector**
    /// và cài cap vào slot trống đầu tiên của CSpace `cspace`; trả `(slot, handler)`.
    ///
    /// # Vì sao **không** có bảng routing trong `Machine`
    ///
    /// `D2-269` chốt `Machine = 180112 B` (`PARTS = 31`, `scalars = 311`) — thêm cột `bdf` vào
    /// `IrqTable` là tăng `size_of::<Machine>()`. Routing `(bdf, vector)` vì thế nằm ở **bảng của
    /// nền tảng** (ngoài `Machine`) sau hook [`crate::syscall::SyscallEnv::irq_msi_route`]; core chỉ
    /// giữ **một** bất biến của mô hình: **một vector ↔ một handler sống** (cùng luật `GetLine`).
    /// Trùng BDF do nền tảng trả `Busy` 14 (hợp đồng hook); trùng vector bị chặn **ngay ở core**.
    ///
    /// # Biên vector
    ///
    /// `vector == 0` hoặc `vector > max_vector` ⇒ [`KError::InvalidArgument`] — **không** phải
    /// `RangeError` 19: chữ ký `IrqControl.GetMsi` (`D2-269`) **không** khai `RangeError`, nên mã ấy
    /// rò ra U-mode là vi phạm ABI (G5). Nền tảng khai dải vector của mình qua
    /// [`crate::syscall::SyscallEnv::irq_msi_vector`].
    ///
    /// # Nguyên tử (cùng khuôn `KT-419-fix`)
    ///
    /// Caller ([`crate::invoke_irq`]) gọi hook nền tảng **trước** (routing phần cứng) rồi mới commit
    /// qua hàm này; commit lỗi (bảng/cap đầy) ⇒ caller gọi `irq_msi_unroute` để rollback. Hàm này
    /// **không** chạm MMIO (D2-83).
    pub fn irq_get_msi(
        &mut self,
        cspace: ObjId,
        vector: u16,
        max_vector: u16,
    ) -> Result<(usize, ObjId), KError> {
        if vector == 0 || vector > max_vector {
            return Err(KError::InvalidArgument);
        }
        // Một vector ↔ một handler sống (kể cả handler line cứng trùng số hiệu).
        // **Đột biến `mut-msi-no-busy`** (`KT-419c`): bỏ kiểm trùng ⇒ handler thứ hai cùng vector
        // ⇒ ca `get_msi_trung_vector_busy` ĐỎ (mutants.toml KILLED).
        #[cfg(not(feature = "mut-msi-no-busy"))]
        if self.irq_line_handler(vector).is_some() {
            return Err(KError::Busy);
        }
        let n_slots = self.cnode_slot_count(cspace)?;
        let mut slot = usize::MAX;
        let mut s = 0usize;
        while s < n_slots {
            if self.cnode_slot(cspace, s)?.is_none() {
                slot = s;
                break;
            }
            s += 1;
        }
        if slot == usize::MAX {
            return Err(KError::Busy);
        }
        let idx = self.irqs.pop_free().ok_or(KError::Busy)?;
        // **`KT-469`** — ô chết tái chế được vẫn cấp được (free-list ngầm trong ô chết).
        if !self.object_slot_available() || !self.cap_slot_available() {
            self.irqs.push_free(idx);
            return Err(KError::Busy);
        }
        let handler = self.push_meta(
            ObjType::IrqHandler,
            None,
            0,
            0,
            None,
            None,
            0,
            0,
            BodyRef {
                kind: BODY_IRQ_HANDLER,
                idx,
                alive: true,
            },
        )?;
        self.irqs.entries[usize::from(idx)] = IrqHandlerData {
            notification: 0,
            delivered: 0,
            acked: 0,
            line: vector,
            flags: IRQ_FLAG_ALIVE | IRQ_FLAG_MSI,
            hart: 0,
        };
        let cap = self.push_cap(
            handler,
            ObjType::IrqHandler,
            None,
            crate::spec::RIGHTS_ALL,
            None,
        );
        match self.put_cap(cspace, slot, cap) {
            Ok(()) => Ok((slot, handler)),
            Err(e) => {
                self.free_irq_handler_body(idx);
                Err(e)
            }
        }
    }

    /// **`KT-419c`** — handler `handler` có phải cấp cho **MSI** không (TAP/ảnh kiểm).
    pub fn irq_handler_is_msi(&self, handler: ObjId) -> Result<bool, KError> {
        let idx = self.irq_handler_index(handler)?;
        Ok(self.irqs.entries[idx].flags & IRQ_FLAG_MSI != 0)
    }

    /// **`IrqHandler.SetNotification`** — gắn 1:1 `Notification` vào handler.
    ///
    /// Cùng luật `Tcb.BindNotification` (`D2-261` nhóm 2): `Notification` đã gắn TCB **hoặc**
    /// handler khác ⇒ `Busy` 14; handler đã gắn `Notification` **khác** ⇒ `IllegalOperation` 17;
    /// gắn lại **chính nó** ⇒ idempotent.
    /// **Kiểm trước, chưa sửa** — trả line nếu `ntfn` bind được; `invoke_irq` dùng hàm này để
    /// gọi **hook nền tảng trước** (nguyên tử: hook lỗi thì core không đổi, `KT-419-fix`).
    pub fn irq_handler_bindable(&self, handler: ObjId, ntfn: ObjId) -> Result<u16, KError> {
        let idx = self.irq_handler_index(handler)?;
        if !self.object_alive(ntfn) || self.object_type(ntfn) != Some(ObjType::Notification) {
            return Err(KError::InvalidCapability);
        }
        let cur = self.irqs.entries[idx].notification;
        if cur != 0 && cur != ntfn {
            return Err(KError::IllegalOperation);
        }
        if cur != ntfn {
            // Một Notification ↔ **một** chủ: TCB hoặc IrqHandler.
            for i in 0..self.n_objects {
                let (alive, ty) = {
                    let m = &self.objects[i];
                    (m.alive, m.ty)
                };
                if !alive || ty != ObjType::Tcb {
                    continue;
                }
                if self.tcb_data((i as u32) + 1)?.bound_notification == Some(ntfn) {
                    return Err(KError::Busy);
                }
            }
            if self.irq_notification_owner(ntfn).is_some() {
                return Err(KError::Busy);
            }
        }
        Ok(self.irqs.entries[idx].line)
    }

    /// **`IrqHandler.SetNotification`** — commit sau khi hook nền tảng đã bật line thành công
    /// (`invoke_irq` kiểm bằng [`Self::irq_handler_bindable`] trước). Trả line.
    pub fn irq_handler_set_notification(
        &mut self,
        handler: ObjId,
        ntfn: ObjId,
    ) -> Result<u16, KError> {
        let line = self.irq_handler_bindable(handler, ntfn)?;
        let idx = self.irq_handler_index(handler)?;
        self.irqs.entries[idx].notification = ntfn;
        // Trạng thái "line bật" đặt **sau** hook ⇒ core/HW không lệch nhau.
        self.irqs.entries[idx].flags |= IRQ_FLAG_ENABLED;
        Ok(line)
    }

    /// Handler (khác `except`) đang gắn `ntfn` — bất biến 1:1.
    pub fn irq_notification_owner(&self, ntfn: ObjId) -> Option<ObjId> {
        let mut i = 0usize;
        while i < MAX_IRQ_HANDLERS {
            let e = &self.irqs.entries[i];
            if e.alive() && e.notification == ntfn {
                return self.irq_handler_object(i);
            }
            i += 1;
        }
        None
    }

    /// **`IrqHandler.Ack`** — driver xác nhận đã xử lý ngắt ⇒ kernel **unmask** line.
    ///
    /// Trả line để caller gọi hook nền tảng ([`crate::syscall::SyscallEnv::irq_line_set`]).
    /// Không còn ngắt chờ ack (`acked >= delivered`) ⇒ `IllegalOperation` 17 — ca âm #1 dựa đúng
    /// vào điều này: bỏ `Ack` thì `ENABLED` **không** được đặt lại.
    /// **Kiểm trước, chưa sửa** — trả line nếu `Ack` hợp lệ (`acked < delivered`), ngược lại
    /// `IllegalOperation` 17. Hook nền tảng chạy **trước** commit (`KT-419-fix`: hook lỗi ⇒
    /// `Ack` retry được, không mất trạng thái).
    pub fn irq_handler_ack_line(&self, handler: ObjId) -> Result<u16, KError> {
        let idx = self.irq_handler_index(handler)?;
        let e = &self.irqs.entries[idx];
        if e.acked >= e.delivered {
            return Err(KError::IllegalOperation);
        }
        Ok(e.line)
    }

    /// Commit `Ack` sau khi hook đã bật lại line; trả line.
    pub fn irq_handler_ack(&mut self, handler: ObjId) -> Result<u16, KError> {
        let line = self.irq_handler_ack_line(handler)?;
        let idx = self.irq_handler_index(handler)?;
        let e = &mut self.irqs.entries[idx];
        e.acked = e.delivered;
        e.flags |= IRQ_FLAG_ENABLED;
        Ok(line)
    }

    /// **`IrqHandler.Clear`** — xoá trạng thái đã nhận (`delivered`/`acked` = 0) và **mask** lại
    /// line; idempotent. Trả line cho hook nền tảng (tắt line).
    /// **Kiểm trước, chưa sửa** — trả line nếu handler còn sống (hook tắt line chạy trước commit).
    pub fn irq_handler_clear_line(&self, handler: ObjId) -> Result<u16, KError> {
        self.irq_handler_line(handler)
    }

    /// Commit `Clear` sau khi hook đã tắt line; trả line. Idempotent.
    pub fn irq_handler_clear(&mut self, handler: ObjId) -> Result<u16, KError> {
        let line = self.irq_handler_clear_line(handler)?;
        let idx = self.irq_handler_index(handler)?;
        let e = &mut self.irqs.entries[idx];
        e.delivered = 0;
        e.acked = 0;
        e.flags &= !IRQ_FLAG_ENABLED;
        Ok(line)
    }

    /// **`IrqHandler.SetAffinity`** — ghim hart nhận ngắt. `KT-419` ghim **BSP `hart = 0`**
    /// (`D2-269`/recon risk 3); hart khác ⇒ `RangeError` 19 (đa hart ⇒ `KT-419c`).
    pub fn irq_handler_set_affinity(&mut self, handler: ObjId, hart: u8) -> Result<(), KError> {
        let idx = self.irq_handler_index(handler)?;
        if hart != 0 || usize::from(hart) >= self.n_harts {
            return Err(KError::RangeError);
        }
        self.irqs.entries[idx].hart = hart;
        Ok(())
    }

    // ------------------------------------------------------------- giao ngắt

    /// **Kernel-side** — một line vừa được nền tảng claim: mask line, tăng `delivered`, và
    /// `notification_signal` (`badge = 1 << (line & 63)`) nếu handler đã bind `Notification`.
    ///
    /// Trả handler đã nhận (`None` ⇔ line không có handler sống — caller vẫn `complete` được).
    /// **Gọi từ ngoài vùng khoá `with_machine`** (drain ở điểm an toàn của trap) — xem
    /// `plat-riscv64/src/irq.rs`.
    pub fn irq_deliver(&mut self, line: u16) -> Option<ObjId> {
        let mut i = 0usize;
        while i < MAX_IRQ_HANDLERS {
            let e = &mut self.irqs.entries[i];
            if !e.alive() || e.line != line {
                i += 1;
                continue;
            }
            e.delivered = e.delivered.saturating_add(1);
            // Kernel **mask** line: driver phải `Ack` mới nhận ngắt kế (ca âm #1).
            e.flags &= !IRQ_FLAG_ENABLED;
            let ntfn = e.notification;
            let handler = self.irq_handler_object(i);
            if ntfn != 0 && self.object_alive(ntfn) {
                let badge = 1u64 << (line & 63);
                let _ = self.notification_signal(ntfn, badge);
            }
            return handler;
        }
        None
    }

    /// `true` ⇔ line có handler sống **và** handler đang bật line (dùng cho test/kiểm nội bộ).
    pub fn irq_line_enabled(&self, line: u16) -> bool {
        let mut i = 0usize;
        while i < MAX_IRQ_HANDLERS {
            let e = &self.irqs.entries[i];
            if e.alive() && e.line == line {
                return e.enabled();
            }
            i += 1;
        }
        false
    }

    // ------------------------------------------------------------- dọn dẹp

    /// Trả body handler về free-list (object `IrqHandler` chết). Idempotent.
    pub(crate) fn free_irq_handler_body(&mut self, idx: u16) {
        if idx as usize >= MAX_IRQ_HANDLERS {
            return;
        }
        let i = usize::from(idx);
        let was_alive = self.irqs.entries[i].alive();
        self.irqs.entries[i] = IrqHandlerData::EMPTY;
        if was_alive {
            self.irqs.push_free(idx);
        }
    }

    /// **`KT-419-fix`** — `IrqHandler` mất **cap cuối** (`CNode.Delete`/`CNode.Revoke`) ⇒ finalise:
    /// gỡ binding `Notification`, mask cờ line, trả slot bảng IRQ + đánh dấu object/body chết.
    ///
    /// Vì sao cần: `IrqHandler` do `GetLine` cấp là **object kernel** (không thuộc cây `Untyped`),
    /// nên nếu chỉ xoá cap thì object + slot line **sống mãi** tới hết boot (TAP 75 phải né line
    /// 10 vì thế). Finalise theo **cap cuối** là quy ước P1a (ghi trong `docs` journal); trả
    /// `true` ⇔ vừa finalise (idempotent, `false` nếu còn cap khác/không phải handler).
    pub fn finalise_irq_handler(&mut self, handler: ObjId) -> bool {
        if handler == 0 || handler as usize > self.n_objects {
            return false;
        }
        let i = handler as usize - 1;
        if !self.objects[i].alive || self.objects[i].ty != ObjType::IrqHandler {
            return false;
        }
        // Còn cap khác trỏ object ⇒ chưa được giải phóng.
        if self.live_caps_of(handler) != 0 {
            return false;
        }
        let idx = self.objects[i].body.idx;
        self.free_irq_handler_body(idx);
        self.objects[i].body.alive = false;
        self.objects[i].alive = false;
        true
    }

    /// **Q5 TAP** — `Notification` chết ⇒ gỡ liên kết khỏi **mọi** handler và **mask** line (ghi
    /// vào `Notification` đã chết là vô nghĩa). Trả số handler đã gỡ.
    pub(crate) fn unbind_notification_from_handlers(&mut self, ntfn: ObjId) -> usize {
        let mut n = 0usize;
        let mut i = 0usize;
        while i < MAX_IRQ_HANDLERS {
            let e = &mut self.irqs.entries[i];
            if e.alive() && e.notification == ntfn {
                e.notification = 0;
                e.flags &= !IRQ_FLAG_ENABLED;
                n += 1;
            }
            i += 1;
        }
        n
    }

    // ------------------------------------------------------------- bất biến

    /// Bất biến bảng IRQ: body ↔ object `IrqHandler`, line **không trùng**, `Notification` còn
    /// sống + không gắn TCB/handler khác (một Notification ↔ một chủ).
    pub fn check_irqs(&self) -> Result<(), CheckFailure> {
        let mut lines = [0u32; MAX_IRQ_HANDLERS];
        let mut n_lines = 0usize;
        let mut i = 0usize;
        while i < MAX_IRQ_HANDLERS {
            let e = &self.irqs.entries[i];
            if !e.alive() {
                i += 1;
                continue;
            }
            let Some(obj) = self.irq_handler_object(i) else {
                return Err(CheckFailure::one(
                    "IrqHandler body khong co object",
                    i as u32,
                ));
            };
            if n_lines >= lines.len() || lines[..n_lines].contains(&(e.line as u32)) {
                return Err(CheckFailure::two(
                    "hai IrqHandler cung line",
                    obj,
                    e.line as u32,
                ));
            }
            lines[n_lines] = e.line as u32;
            n_lines += 1;
            if e.hart as usize >= self.n_harts {
                return Err(CheckFailure::two(
                    "IrqHandler hart ngoai dai",
                    obj,
                    e.hart as u32,
                ));
            }
            if e.notification == 0 {
                i += 1;
                continue;
            }
            if !self.object_alive(e.notification)
                || self.object_type(e.notification) != Some(ObjType::Notification)
            {
                return Err(CheckFailure::two(
                    "IrqHandler.notification chet/sai kieu",
                    obj,
                    e.notification,
                ));
            }
            if self.irq_notification_owner(e.notification) != Some(obj) {
                return Err(CheckFailure::two(
                    "IrqHandler.notification da doi chu",
                    obj,
                    e.notification,
                ));
            }
            let mut t = 0usize;
            while t < self.n_objects {
                let (alive, ty) = {
                    let m = &self.objects[t];
                    (m.alive, m.ty)
                };
                if alive && ty == ObjType::Tcb {
                    let tcb = (t as u32) + 1;
                    if let Ok(d) = self.tcb_data(tcb) {
                        if d.bound_notification == Some(e.notification) {
                            return Err(CheckFailure::two(
                                "Notification vua gan TCB vua gan IrqHandler",
                                tcb,
                                e.notification,
                            ));
                        }
                    }
                }
                t += 1;
            }
            i += 1;
        }
        Ok(())
    }
}
