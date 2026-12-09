// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-475b`** (`D2-329`) — **M3'**: biên bảng của mô hình **General** suy từ **RAM khả dụng
//! thật** lúc boot, thay cho biên hằng chọn tay của **M3** (`KT-417f`).
//!
//! # Vì sao có tệp này
//!
//! `Machine<S, O>` giữ **mảng tĩnh** (`Table<T, N>`/`VmTables<…>`): cỡ bảng là hằng **biên dịch**
//! nên không thể "lớn theo `-m`". `KT-475b` giữ nguyên **trần vật lý** (bảng phải vừa cửa sổ
//! NOLOAD 2 MiB — xem `const` **M3'** ở `store.rs`) nhưng tách **biên đang dùng thật** ra khỏi
//! trần: hai kiểu ở tệp này mang thêm **độ dài cửa sổ runtime** (`usize`), `Deref` chỉ trả
//! `[0, len)` nên **mọi** điểm truy cập slice cũ (`self.endpoints[i]`, `vm_mappings()`, …) chạy
//! **nguyên văn** mà không ai đọc/ghi được ô ngoài biên suy từ RAM.
//!
//! # Bất biến
//!
//! 1. **0 `unsafe`**, **0 cấp phát động**, `Copy + Debug` (cùng khuôn `Table<T, N>`), `no_std`.
//! 2. `len == 0` ⇔ **toàn bảng** — đúng trạng thái `.bss`/`MaybeUninit` đã zero (`KT-475` zero
//!    vùng `Machine` trước `init_zeroed`), nên "quên đặt biên" **không** bao giờ làm bảng co về 0
//!    (fail-open về **trần** đã đo, không phải fail-closed về 0).
//! 3. Trần `N`/`MAP` **không đổi tại runtime**: `set_len`/`set_slots` chỉ **thu** hoặc giữ
//!    `N`; mọi giá trị `>= N` được biểu diễn bằng `0` (= toàn bảng). Không có đường phình bảng.
//! 4. `Machine<StaticStore>` **không** dùng hai kiểu này (`StaticStore` vẫn `Table`/`VmTables` với
//!    trần hằng của Mission) ⇒ `size_of::<Machine<StaticStore>>()` **181.424 B** không đổi.

use core::fmt::Debug;
use core::ops::{Deref, DerefMut};

use crate::vm::{ArchVmOps, FlushRequest, FrameBudget, VmMapping, VmObjMeta, VmTableOps, VmTables};

/// Bảng `[T; N]` có **độ dài cửa sổ runtime** — bảng Endpoint/free-list của mô hình General.
///
/// `Deref`/`DerefMut` trả đúng `[0, cap())`; `cap()` là **biên đang dùng thật** (suy từ RAM lúc
/// boot bởi [`crate::store::general_caps_for_ram`]), `N` là **trần vật lý** (M3' ở `store.rs`).
#[derive(Debug, Clone, Copy)]
pub struct CappedTable<T, const N: usize> {
    /// Toàn bảng — phần tử ngoài `len` là bộ nhớ chết (không ai truy cập qua `Deref`).
    inner: [T; N],
    /// Độ dài cửa sổ: `0` ⇔ toàn bảng (trạng thái zero của `.bss`, xem đầu tệp).
    len: usize,
}

impl<T, const N: usize> CappedTable<T, N> {
    /// Bảng **đầy đủ** (cửa sổ = `N`) — dựng được trong `const` (`UntypedStore::*_EMPTY`).
    pub const fn full(inner: [T; N]) -> Self {
        Self { inner, len: 0 }
    }

    /// Trần vật lý `N` (không đổi tại runtime).
    pub const fn capacity(&self) -> usize {
        N
    }

    /// Đặt độ dài cửa sổ: `0`/`>= N` ⇒ toàn bảng; ngược lại đúng `n` ô.
    ///
    /// Không panic, không cấp phát: giá trị ngoài `[0, N]` bị **kẹp về trần**, không cắt im lặng
    /// xuống một cửa sổ nhỏ hơn yêu cầu.
    pub fn set_len(&mut self, n: usize) {
        self.len = if n == 0 || n >= N { 0 } else { n };
    }

    /// Độ dài cửa sổ **đang dùng thật** (`N` khi `len == 0`).
    pub fn cap(&self) -> usize {
        if self.len == 0 || self.len > N {
            N
        } else {
            self.len
        }
    }
}

impl<T, const N: usize> Deref for CappedTable<T, N> {
    type Target = [T];

    fn deref(&self) -> &[T] {
        &self.inner[..self.cap()]
    }
}

impl<T, const N: usize> DerefMut for CappedTable<T, N> {
    fn deref_mut(&mut self) -> &mut [T] {
        let n = self.cap();
        &mut self.inner[..n]
    }
}

/// Bảng VM của mô hình General với **số ô mapping runtime** — `VmTables` + biên suy từ RAM.
///
/// Kế thừa **nguyên văn** toàn bộ [`VmTableOps`] của [`VmTables`] (uỷ quyền từng hàm), chỉ đổi
/// **ba** cửa liên quan biên: [`VmTableOps::vm_mappings`] trả `slots` đang dùng,
/// [`VmTableOps::vm_mapping`]/[`VmTableOps::vm_set_mapping`] fail-closed ngoài `slots`.
/// Nhờ vậy `vm/single*.rs` (`vm_free_mapping`, `vm_va_conflict`, scan revoke) **không đổi một
/// dòng** mà tự tôn trọng biên runtime.
#[derive(Debug, Clone, Copy)]
pub struct CappedVm<const MAP: usize, const FLUSH: usize, const UNT: usize, const NT: usize> {
    inner: VmTables<MAP, FLUSH, UNT, NT>,
    /// Số ô mapping đang dùng: `0` ⇔ `MAP` (trạng thái zero của `.bss`).
    slots: usize,
}

impl<const MAP: usize, const FLUSH: usize, const UNT: usize, const NT: usize>
    CappedVm<MAP, FLUSH, UNT, NT>
{
    /// Bảng rỗng `const` (`UntypedStore::VM_EMPTY`): zero `.bss` = biên đầy đủ.
    pub const EMPTY: Self = Self {
        inner: VmTables::EMPTY,
        slots: 0,
    };

    /// Đặt biên mapping đang dùng (kẹp `[1, MAP]`; `0`/`>= MAP` = toàn bảng).
    pub fn set_slots(&mut self, n: usize) {
        self.slots = if n == 0 || n >= MAP { 0 } else { n };
    }

    /// Biên mapping đang dùng thật.
    pub fn slots(&self) -> usize {
        if self.slots == 0 || self.slots > MAP {
            MAP
        } else {
            self.slots
        }
    }
}

impl<const MAP: usize, const FLUSH: usize, const UNT: usize, const NT: usize> VmTableOps
    for CappedVm<MAP, FLUSH, UNT, NT>
{
    fn vm_untyped_count(&self) -> usize {
        self.inner.vm_untyped_count()
    }

    fn vm_untyped_init(
        &mut self,
        u: usize,
        arena_base: u64,
        capacity: u32,
        pa_base: u64,
        object: u16,
    ) -> bool {
        self.inner
            .vm_untyped_init(u, arena_base, capacity, pa_base, object)
    }

    fn vm_untyped_arena_base(&self, u: usize) -> Option<u64> {
        self.inner.vm_untyped_arena_base(u)
    }

    fn vm_untyped_object(&self, u: usize) -> u16 {
        self.inner.vm_untyped_object(u)
    }

    fn vm_untyped_bump(&self, u: usize) -> u32 {
        self.inner.vm_untyped_bump(u)
    }

    fn vm_untyped_capacity(&self, u: usize) -> u32 {
        self.inner.vm_untyped_capacity(u)
    }

    fn vm_untyped_alloc(&mut self, u: usize, len: u32, align: u32) -> Option<u32> {
        self.inner.vm_untyped_alloc(u, len, align)
    }

    fn vm_untyped_alloc_top(&mut self, u: usize, len: u32, align: u32) -> Option<u32> {
        self.inner.vm_untyped_alloc_top(u, len, align)
    }

    fn vm_untyped_free(&mut self, u: usize, off: u32, len: u32) -> bool {
        self.inner.vm_untyped_free(u, off, len)
    }

    fn vm_untyped_pa_base(&self, u: usize) -> Option<u64> {
        self.inner.vm_untyped_pa_base(u)
    }

    fn vm_untyped_pa_alloc(&mut self, u: usize, size: u64) -> Option<u32> {
        self.inner.vm_untyped_pa_alloc(u, size)
    }

    fn vm_untyped_pa_free(&mut self, u: usize, off: u32, size: u64) -> bool {
        self.inner.vm_untyped_pa_free(u, off, size)
    }

    fn vm_untyped_pa_check(&self, u: usize, live: &[(u32, u32)]) -> bool {
        self.inner.vm_untyped_pa_check(u, live)
    }

    fn vm_untyped_reset(&mut self, u: usize) {
        self.inner.vm_untyped_reset(u);
    }

    fn vm_slots(&self) -> usize {
        self.inner.vm_slots()
    }

    fn vm_meta(&self, i: usize) -> Option<VmObjMeta> {
        self.inner.vm_meta(i)
    }

    fn vm_set_meta(&mut self, i: usize, m: VmObjMeta) {
        self.inner.vm_set_meta(i, m);
    }

    fn vm_take_id(&mut self) -> u32 {
        self.inner.vm_take_id()
    }

    fn vm_take_asid(&mut self) -> u16 {
        self.inner.vm_take_asid()
    }

    fn vm_mappings(&self) -> usize {
        self.slots()
    }

    fn vm_mapping(&self, i: usize) -> Option<VmMapping> {
        if i >= self.slots() {
            return None;
        }
        self.inner.vm_mapping(i)
    }

    fn vm_set_mapping(&mut self, i: usize, m: VmMapping) {
        if i < self.slots() {
            self.inner.vm_set_mapping(i, m);
        }
    }

    fn vm_flushes(&self) -> usize {
        self.inner.vm_flushes()
    }

    fn vm_flush_capacity(&self) -> usize {
        self.inner.vm_flush_capacity()
    }

    fn vm_push_flush_page(&mut self, asid: u16, va: u64) -> bool {
        self.inner.vm_push_flush_page(asid, va)
    }

    fn vm_push_flush_asid(&mut self, asid: u16) -> bool {
        self.inner.vm_push_flush_asid(asid)
    }

    fn vm_flush_pending<A: ArchVmOps>(&mut self, arch: &mut A) -> usize {
        self.inner.vm_flush_pending(arch)
    }

    fn vm_untyped_holes(&self, u: usize) -> usize {
        self.inner.vm_untyped_holes(u)
    }

    fn vm_pa_budget(&self, u: usize) -> Option<FrameBudget> {
        self.inner.vm_pa_budget(u)
    }

    fn vm_drain_flushes(&mut self, f: &mut dyn FnMut(FlushRequest)) -> usize {
        self.inner.vm_drain_flushes(f)
    }

    fn vm_set_mapping_cap(&mut self, slots: usize) {
        self.set_slots(slots);
    }
}

// ---------------------------------------------------------------------------------------------
// **M3'** — kiểm chứng máy cho cửa sổ runtime (chạy cả trong `cargo test` lẫn bare-metal build
// nhờ `const` assert; phần `#[test]` kiểm ngữ nghĩa `Deref`/`set_len`).
// ---------------------------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    extern crate std;

    use super::{CappedTable, CappedVm};
    use crate::store::{
        general_caps_for_ram, GENERAL_MAX_ENDPOINTS, GENERAL_MAX_MAPPINGS, GENERAL_MIN_MAPPINGS,
    };
    use crate::vm::MAX_MAPPINGS;
    use crate::vm::{MapFlags, VmMapping, VmTableOps, VmTables};
    use crate::MAX_ENDPOINTS;

    /// **M3'** — cửa sổ `CappedTable`: zero = toàn bảng; `set_len` chỉ **thu**, kẹp ở trần;
    /// `Deref` **thật sự** chặn ngoài cửa sổ (truy cập `[cap]` panic, không trả ô chết).
    #[test]
    fn kt475b_capped_table_cua_so_runtime() {
        let mut t = CappedTable::<u16, 8>::full([0; 8]);
        assert_eq!(t.capacity(), 8);
        assert_eq!(t.len(), 8, "zero = toàn bảng (trạng thái .bss)");
        t.set_len(3);
        assert_eq!(t.len(), 3);
        assert_eq!(&t[..], &[0, 0, 0]);
        t.set_len(5);
        assert_eq!(t.len(), 5);
        t.set_len(100);
        assert_eq!(t.len(), 8, "vượt trần ⇒ kẹp về trần, không phình");
        t.set_len(0);
        assert_eq!(t.len(), 8, "0 = toàn bảng");
        let mut small = CappedTable::<u16, 4>::full([7; 4]);
        small.set_len(2);
        small[0] = 9;
        assert_eq!(small[0], 9);
        assert_eq!(small[1], 7);
    }

    /// **M3'** — cửa sổ `CappedVm`: `vm_mappings()` = `slots`; `vm_mapping`/`vm_set_mapping`
    /// ngoài `slots` fail-closed (không đọc/ghi ô chết); `set_slots` kẹp ở `MAP`.
    #[test]
    fn kt475b_capped_vm_bien_mapping_runtime() {
        let mut v = CappedVm::<8, 4, 2, 16>::EMPTY;
        assert_eq!(v.vm_mappings(), 8, "zero = toàn bảng");
        v.set_slots(3);
        assert_eq!(v.vm_mappings(), 3);
        assert!(v.vm_mapping(2).is_some());
        assert!(v.vm_mapping(3).is_none(), "ngoài cửa sổ ⇒ None");
        let m = VmMapping {
            live: true,
            vspace: 0,
            frame: 0,
            va: 0,
            level: 0,
            flags: MapFlags::RW_NX,
        };
        v.vm_set_mapping(3, m);
        assert!(v.vm_mapping(3).is_none(), "ghi ngoài cửa sổ bị bỏ");
        v.set_slots(8);
        assert_eq!(v.vm_mappings(), 8);
        v.set_slots(99);
        assert_eq!(v.vm_mappings(), 8, "vượt MAP ⇒ kẹp trần");
        // `VmTables` gốc giữ nguyên hành vi cũ (M3 của Mission không đổi).
        let fixed = VmTables::<8, 4, 2, 16>::EMPTY;
        assert_eq!(fixed.vm_mappings(), 8);
    }

    /// **M3'** — biên suy từ RAM: 3 cấu hình DoD (`-m 128/256/512M`) đều **vượt** biên M3 cũ
    /// (`16 endpoints`/`256 mappings`) và **tăng theo RAM**; mọi giá trị nằm trong trần vật lý.
    #[test]
    fn kt475b_bien_suy_tu_ram_tang_theo_ram() {
        let (e128, m128) = general_caps_for_ram(128 << 20);
        let (e256, m256) = general_caps_for_ram(256 << 20);
        let (e512, m512) = general_caps_for_ram(512 << 20);
        std::println!(
            "# kt475b caps: -m 128M={e128}/{m128} -m 256M={e256}/{m256} -m 512M={e512}/{m512} \
             mission={MAX_ENDPOINTS}/{MAX_MAPPINGS} general={GENERAL_MAX_ENDPOINTS}/\
             {GENERAL_MAX_MAPPINGS}"
        );
        assert!(e128 > MAX_ENDPOINTS && m128 > GENERAL_MIN_MAPPINGS);
        assert!(e256 > e128 && m256 > m128);
        assert!(e512 > e256 && m512 > m256);
        assert!(e512 <= GENERAL_MAX_ENDPOINTS && m512 <= GENERAL_MAX_MAPPINGS);
        assert_eq!(
            (e512, m512),
            (GENERAL_MAX_ENDPOINTS, GENERAL_MAX_MAPPINGS),
            "-m 512M phải chạm đúng trần vật lý M3'"
        );
        // RAM nhỏ hơn 128M vẫn fail-open về **sàn** M3 cũ (không co xuống 0).
        let (emin, mmin) = general_caps_for_ram(1 << 20);
        assert_eq!((emin, mmin), (MAX_ENDPOINTS, GENERAL_MIN_MAPPINGS));
    }
}
