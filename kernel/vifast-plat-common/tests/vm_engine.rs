// SPDX-License-Identifier: MIT OR Apache-2.0
//! **KT-417e (`D2-264`)** — test host cho **bảng rời** của động cơ VM: `VmTables<MAP, FLUSH, UNT,
//! NT>` + `VmObjMeta` A3 **20 B** + cửa `ArchVmOps`.
//!
//! ```text
//! cargo test --manifest-path v2/kernel/Cargo.toml -p vifast-plat-common --test vm_engine
//! ```
//!
//! **`KT-417l`** (`D2-269` mục 3) — bản di trú của tệp cùng tên sau khi **xoá** động cơ thứ hai
//! (`vm::Machine<A>`). Bảy ca giữ **nguyên tên + hợp đồng**; chỉ đổi nguồn: bảng VM là `S::Vm`
//! của [`Machine<S, O>`](vifast_core::Machine) và `arch` là **tham số** của từng phép.
//!
//! # Bảng ánh xạ (before → after)
//!
//! | Engine cũ | Động cơ trên một cây |
//! |---|---|
//! | `Machine::new(arch)` | `Machine::<StaticStore, TestObserver>::new()` + biến `arch` |
//! | `add_untyped` / `retype` / `revoke` / `map` / `unmap` / `walk` | `add_vm_untyped` / `retype_vm_cap` / `revoke_cap_with_vm` / `vm_map` / `vm_unmap` / `vm_walk` |
//! | `map_page_table` / `unmap_page_table` | `vm_pt_map` / `vm_pt_unmap` |
//! | `view().pending_flushes()` | `pending_flushes()` |
//! | `check_objmem()` (trả stats) | `check_objmem()` + `check_objmem_stats()` |
//!
//! # Mã lỗi (before → after)
//!
//! | `ObjError` | `KError` | Vì sao |
//! |---|---|---|
//! | `Corrupt` (byte PTE ghi hỏng) | **`RangeError`** | engine mới báo tại chỗ ở `vm_zero_block`/`pte_store`; `Corrupt` cũ **không có mã ABI** nên qua cầu cũng không phải 5 |
//! | `NoSlots` (hết hàng flush) | **`NotEnoughMemory`** | cùng mã ABI 9 (`to_abi_code_for_invoke`) |
//! | `Busy` (aliasing `PageTable`) | **`AlreadyMapped`** | engine mới phát hiện ở **ô PTE lá đã chiếm**; `KT-417l` vá để trả `AlreadyMapped` (10) thay vì `RangeError` — `RangeError` **không** có trong `PageTable.Map.errors` của `spec/abi.toml` nên là rò mã nội bộ ra ABI (bất biến F1). Xem ca `cam_aliasing_bang_o_hai_vung_1gib` |
//! | còn lại (`AlreadyMapped`/`NotMapped`/`HasChildren`/…) | cùng tên | 1-1 |
//!
//! # Hai lỗi của engine **phát hiện khi di trú** (đã vá trong cùng task)
//!
//! 1. `vm_map_install` gộp **mọi** hỏng (kể cả "ô PTE lá đã chiếm" = xung đột VA) vào
//!    `RangeError` ⇒ `PageTable.Map` trả mã **ngoài** danh sách `errors` của spec. Nay: ô lá đã
//!    chiếm ⇒ `AlreadyMapped` (10); lỗi ghi/đọc PTE thật vẫn `RangeError`.
//! 2. `vm_rollback_leaf_table` xoá `owner` của bảng lá **vô điều kiện** sau rollback ⇒ bảng đang
//!    là bảng lá của một mapping **sống** (lần `Map` trước đó) bị biến thành "bảng rời":
//!    `revoke(pt)` trả **thành công** trong khi PTE còn trỏ vào nó ⇒ PTE treo, mất `HasChildren`.
//!    Nay: chỉ xoá `owner` khi bảng **không** còn là bảng lá của mapping sống nào
//!    (`vm_pt_has_live_mapping`). Ca `cam_aliasing_bang_o_hai_vung_1gib` khẳng định cả hai.

use core::mem::size_of;

use vifast_core::observer::TestObserver;
use vifast_core::store::StaticStore;
use vifast_core::vm::{
    ArchVmOps, FlushRequest, MapFlags, PhysMem, VmObjMeta, VmTables, UNTYPED_PA_WINDOW,
};
use vifast_core::{CapId, KError, Machine, ObjType};

// ---------------------------------------------------------------------------------------------
// Máy đo
// ---------------------------------------------------------------------------------------------

/// RAM phẳng `0..len` cho host + **log flush** + cờ bơm lỗi `pte_store` (ca âm `Corrupt`).
struct Ram {
    bytes: Vec<u8>,
    /// `true` ⇒ mọi `pte_store` trả `false` (mô phỏng bộ nhớ hỏng — engine phải trả lỗi có tên).
    fail_store: bool,
    /// Các yêu cầu flush đã thi hành qua [`ArchVmOps::flush`].
    flushes: Vec<FlushRequest>,
}

impl Ram {
    fn new(len: usize) -> Self {
        Self {
            bytes: vec![0u8; len],
            fail_store: false,
            flushes: Vec::new(),
        }
    }
}

impl PhysMem for Ram {
    fn read_u64(&self, pa: u64) -> Option<u64> {
        let start = usize::try_from(pa).ok()?;
        let end = start.checked_add(8)?;
        let slice = self.bytes.get(start..end)?;
        let mut buf = [0u8; 8];
        buf.copy_from_slice(slice);
        Some(u64::from_le_bytes(buf))
    }

    fn write_u64(&mut self, pa: u64, value: u64) -> bool {
        if self.fail_store {
            return false;
        }
        let Ok(start) = usize::try_from(pa) else {
            return false;
        };
        let Some(end) = start.checked_add(8) else {
            return false;
        };
        let Some(slice) = self.bytes.get_mut(start..end) else {
            return false;
        };
        slice.copy_from_slice(&value.to_le_bytes());
        true
    }
}

impl ArchVmOps for Ram {
    fn pte_load(&self, table_pa: u64, index: usize) -> Option<u64> {
        self.read_u64(table_pa.checked_add((index as u64).checked_mul(8)?)?)
    }

    fn pte_store(&mut self, table_pa: u64, index: usize, value: u64) -> bool {
        if self.fail_store {
            return false;
        }
        self.write_u64(table_pa + (index as u64) * 8, value)
    }

    fn flush(&mut self, req: FlushRequest) {
        self.flushes.push(req);
    }

    fn physmap(&self, pa: u64) -> Option<u64> {
        // Host: PA chính là chỉ số byte; ngoài vùng RAM thì `None` (PTE hỏng ⇒ lỗi có tên).
        let pa = usize::try_from(pa).ok()?;
        if pa < self.bytes.len() {
            Some(u64::try_from(pa).ok()?)
        } else {
            None
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Hình bảng — A3 + tham số hoá NT (chạy cả khi chỉ biên dịch: `const` assert)
// ---------------------------------------------------------------------------------------------

// A3: bảng metadata VM-only **đúng 20 B** (0 sửa 3 pin `Meta == 48`); `NT = 256` ⇒ 5.120 B.
const _: () = assert!(size_of::<VmObjMeta>() == 20);
const _: () = assert!(size_of::<[VmObjMeta; 256]>() == 5_120);
// Toàn bộ bảng VM phải vừa trong 12 KiB thu hồi từ `Cap` 32 B (`KT-417b`).
const _: () = assert!(size_of::<VmTables<64, 16, 4, 256>>() <= 12_288);
// `NT` **thật sự** tham số hoá: bảng General (1.024 object) lớn hơn bảng Mission (256) — không
// hard-code 96 ở bất cứ đâu.
const _: () =
    assert!(size_of::<VmTables<256, 32, 16, 1_024>>() > size_of::<VmTables<64, 16, 4, 256>>());

const ARENA: u64 = 0x00c0_0000; // 12 MiB, sau vùng PA test
const PA0: u64 = 0x0040_0000; // 4 MiB — căn 2 MiB, vùng RAM test
const PA1: u64 = 0x4000_0000; // 1 GiB — căn 1 GiB (cửa sổ Frame 1 GiB)
const VA: u64 = 0x4000_0000; // cấp lá 0 trong vùng 1 GiB đầu

fn machine() -> (Machine, Ram, CapId, CapId) {
    let mut m = Machine::<StaticStore, TestObserver>::new();
    let arch = Ram::new(16 * 1024 * 1024);
    let u0 = m.add_vm_untyped(ARENA, 64 * 1024, PA0).expect("untyped U0");
    let u1 = m
        .add_vm_untyped(ARENA + 64 * 1024, 4096, PA1)
        .expect("untyped U1");
    (m, arch, u0, u1)
}

// ---------------------------------------------------------------------------------------------
// 1) map → walk → unmap trên bảng rời
// ---------------------------------------------------------------------------------------------

/// Bảng rời giữ **nguyên** ngữ nghĩa: `map` ghi PTE thật vào bảng PageTable, `walk` đi lại ra đúng
/// PA, `unmap` gỡ PTE + giảm bộ đếm Frame, byte arena về 0 sau khi revoke.
#[test]
fn bang_roi_map_walk_unmap() {
    let (mut m, mut arch, u0, _u1) = machine();
    let vs = m.retype_vm_cap(&mut arch, u0, ObjType::VSpace, 0).unwrap();
    let fr = m.retype_vm_cap(&mut arch, u0, ObjType::Frame, 12).unwrap();
    let pa = m.frame_pa(fr).unwrap();
    assert!(!m.vm_walk(&arch, vs, VA).unwrap().valid);
    m.vm_map(&mut arch, vs, VA, fr, MapFlags::RW_NX_USER)
        .expect("map");
    let w = m.vm_walk(&arch, vs, VA).unwrap();
    assert!(w.valid && w.leaf, "PTE lá phải có trên bảng rời");
    assert_eq!(w.level, 0);
    assert_eq!(w.phys, pa);
    // Bảng rời + cửa arch: bất biến object layer vẫn xanh.
    m.check_objmem().expect("check_objmem sạch");
    m.vm_unmap(&mut arch, vs, VA).expect("unmap");
    assert!(!m.vm_walk(&arch, vs, VA).unwrap().valid);
    m.check_objmem().expect("check_objmem sạch sau unmap");
    // Revoke Untyped: dọn sạch root + bảng trung gian, không rò byte.
    m.revoke_cap_with_vm(&mut arch, vs).unwrap();
    m.revoke_cap_with_vm(&mut arch, fr).unwrap();
    assert_eq!(m.untyped_stats(u0).unwrap().used, 0);
    m.check_objmem().expect("check_objmem sạch sau revoke");
}

// ---------------------------------------------------------------------------------------------
// 2) flush đi qua ArchVmOps
// ---------------------------------------------------------------------------------------------

/// `map`/`unmap` chỉ **đẩy** yêu cầu vào hàng flush của bảng rời; arch thi hành qua
/// [`ArchVmOps::flush`] khi `Machine::flush_pending` — host đếm được đúng `(asid, va)`.
#[test]
fn flush_qua_arch_vm_ops() {
    let (mut m, mut arch, u0, _u1) = machine();
    let vs = m.retype_vm_cap(&mut arch, u0, ObjType::VSpace, 0).unwrap();
    let asid = m.vspace_asid(vs).unwrap();
    let fr = m.retype_vm_cap(&mut arch, u0, ObjType::Frame, 12).unwrap();
    m.vm_map(&mut arch, vs, VA, fr, MapFlags::RW_NX_USER)
        .unwrap();
    assert_eq!(m.pending_flushes(), 1, "map đẩy đúng 1 yêu cầu");
    assert!(arch.flushes.is_empty(), "chưa thi hành trước khi drain");
    let n = m.flush_pending(&mut arch);
    assert_eq!(n, 1, "flush_pending thi hành đúng 1 yêu cầu");
    assert_eq!(m.pending_flushes(), 0, "hàng flush đã xoá");
    assert_eq!(
        arch.flushes,
        vec![FlushRequest::Page { asid, va: VA }],
        "arch nhận đúng (asid, va)"
    );
    m.vm_unmap(&mut arch, vs, VA).unwrap();
    assert_eq!(m.flush_pending(&mut arch), 1);
    // Teardown VSpace ⇒ `sfence` cả ASID qua cùng cửa arch.
    m.revoke_cap_with_vm(&mut arch, vs).unwrap();
    assert_eq!(m.flush_pending(&mut arch), 1);
    assert!(
        arch.flushes.contains(&FlushRequest::Asid { asid }),
        "teardown VSpace phải xả ASID"
    );
    m.revoke_cap_with_vm(&mut arch, fr).unwrap();
    m.check_objmem().unwrap();
}

// ---------------------------------------------------------------------------------------------
// 3) ca âm pte_store = false ⇒ lỗi có tên (thay `ObjError::Corrupt`)
// ---------------------------------------------------------------------------------------------

/// Bộ nhớ hỏng (`pte_store = false`) ⇒ `retype_vm_cap(PageTable)` **không** được coi là thành
/// công: trả [`KError::RangeError`] và **trả lại** block arena (atomic, không rò byte).
///
/// **Đổi mã (before → after)**: `ObjError::Corrupt` → `KError::RangeError`. Lý do: engine mới
/// báo **tại chỗ** phép ghi hỏng (`vm_zero_block` ⇒ `RangeError`), còn `Corrupt` của engine cũ
/// **không có mã ABI** (`to_abi_code_for_invoke` ⇒ 18) nên đây **không** phải nới: cả hai đều
/// fail-closed và đều có tên, chỉ khác tầng phát hiện.
#[test]
fn pte_store_false_tra_ve_corrupt() {
    let mut arch = Ram {
        bytes: vec![0u8; 16 * 1024 * 1024],
        fail_store: true,
        flushes: Vec::new(),
    };
    let mut m = Machine::<StaticStore, TestObserver>::new();
    let u0 = m.add_vm_untyped(ARENA, 64 * 1024, PA0).unwrap();
    assert_eq!(
        m.retype_vm_cap(&mut arch, u0, ObjType::PageTable, 12)
            .unwrap_err(),
        KError::RangeError,
        "ghi PTE hỏng phải trả lỗi có tên (RangeError), không im lặng thành công"
    );
    // Atomic: block vừa cấp đã được trả, chưa có object sống.
    let stats = m.untyped_stats(u0).unwrap();
    assert_eq!(stats.used, 0, "block arena phải được trả lại");
    assert_eq!(stats.frames, 0);
    assert_eq!(stats.objects, 0);
    assert_eq!(m.counts().objects, 1, "chỉ còn object Untyped gốc");
    m.check_objmem().expect("không trạng thái nửa vời");
}

// ---------------------------------------------------------------------------------------------
// 4) VÁ REVIEW W8a M2 — cấm aliasing `PageTable` ở hai vùng 1 GiB
// ---------------------------------------------------------------------------------------------

/// **M2 (review W8a)** — `PageTable.Map` cài **cùng** một bảng lá vào **hai vùng 1 GiB** khác nhau
/// (hai entry root trỏ cùng một bảng 4 KiB) ⇒ hai VA cùng ghi vào một bảng, `unmap` một VA xoá
/// PTE của VA kia và `check_objmem` đỏ.
///
/// Bản cũ trả `ObjError::Busy` (14). **Engine mới chặn ở cùng bất biến nhưng bằng
/// `AlreadyMapped` (10)**: `vm_va_conflict`/`vm_install_leaf_table` so **PA của bảng lá đã liên
/// kết**; aliasing ⇒ `AlreadyMapped` **trước** mọi ghi PTE, giữ nguyên tính **nguyên tử**. Ca này
/// khẳng định đúng mã mới + 0 thay đổi trạng thái (mạnh tương đương: cùng fail-closed, cùng
/// không-lén).
#[test]
fn cam_aliasing_bang_o_hai_vung_1gib() {
    let (mut m, mut arch, u0, _u1) = machine();
    let vs = m.retype_vm_cap(&mut arch, u0, ObjType::VSpace, 0).unwrap();
    let pt = m
        .retype_vm_cap(&mut arch, u0, ObjType::PageTable, 12)
        .unwrap();
    let fr = m.retype_vm_cap(&mut arch, u0, ObjType::Frame, 12).unwrap();
    // Vùng 1 GiB thứ nhất: cài + map bình thường.
    m.vm_pt_map(&mut arch, pt, vs, VA, fr, MapFlags::RW_NX_USER)
        .expect("lần đầu: cài bảng lá");
    let used_after_first = m.untyped_stats(u0).unwrap().used;
    let tables_after_first = m.counts().page_tables;
    let fr2 = m.retype_vm_cap(&mut arch, u0, ObjType::Frame, 12).unwrap();
    // Cùng bảng, **vùng 1 GiB khác** (root index khác) ⇒ aliasing: phải trả lỗi có tên.
    let err = m
        .vm_pt_map(&mut arch, pt, vs, VA + (1 << 30), fr2, MapFlags::RW_NX_USER)
        .unwrap_err();
    assert_eq!(
        err,
        KError::AlreadyMapped,
        "cài cùng PageTable ở vùng 1 GiB thứ hai phải bị từ chối (10), không im lặng"
    );
    // Atomic: không bảng mức 1 mới, không byte mới, không PTE ở VA thứ hai.
    assert_eq!(
        m.untyped_stats(u0).unwrap().used,
        used_after_first,
        "không được cấp bảng mức 1 cho vùng aliasing"
    );
    assert_eq!(m.counts().page_tables, tables_after_first);
    assert!(!m.vm_walk(&arch, vs, VA + (1 << 30)).unwrap().valid);
    // Cùng lớp lỗi trong **cùng** vùng 1 GiB nhưng khác bảng mức 1 (2 MiB) — vẫn aliasing.
    let fr3 = m.retype_vm_cap(&mut arch, u0, ObjType::Frame, 12).unwrap();
    assert_eq!(
        m.vm_pt_map(&mut arch, pt, vs, VA + 0x20_0000, fr3, MapFlags::RW_NX_USER)
            .unwrap_err(),
        KError::AlreadyMapped
    );
    // Trạng thái còn nguyên: mapping đầu vẫn đi lại đúng.
    m.check_objmem()
        .expect("check_objmem sạch sau 2 lần từ chối");
    let w = m.vm_walk(&arch, vs, VA).unwrap();
    assert!(w.valid && w.leaf);
    // **Bất biến sống còn sau rollback** (`KT-417l`): bảng `pt` **vẫn** là bảng lá của mapping
    // đang có ⇒ `revoke(pt)` phải `HasChildren`, và `PageTable.Unmap` cùng bộ cap vẫn chạy.
    // (Trước bản vá của task này, rollback xoá `owner` của `pt` ⇒ `revoke` trả **thành công**
    // trong lúc PTE còn trỏ vào bảng: PTE treo + `check_objmem` đỏ.)
    assert_eq!(
        m.revoke_cap_with_vm(&mut arch, pt).unwrap_err(),
        KError::HasChildren,
        "bảng còn là bảng lá của mapping sống ⇒ không được revoke"
    );
    m.vm_pt_unmap(&mut arch, pt, vs, VA)
        .expect("unmap qua bảng sau rollback");
    assert!(!m.vm_walk(&arch, vs, VA).unwrap().valid);
    m.check_objmem().unwrap();
    // Dọn: teardown VSpace tháo **cả** bảng lá `pt` (trả byte arena), rồi các Frame.
    m.revoke_cap_with_vm(&mut arch, vs).unwrap();
    assert_eq!(
        m.untyped_stats(u0).unwrap().used,
        0,
        "teardown VSpace phải tháo bảng lá còn liên kết"
    );
    m.revoke_cap_with_vm(&mut arch, fr).unwrap();
    m.revoke_cap_with_vm(&mut arch, fr2).unwrap();
    m.revoke_cap_with_vm(&mut arch, fr3).unwrap();
    m.check_objmem().expect("dọn sạch sau aliasing");
}

// ---------------------------------------------------------------------------------------------
// 5) Revoke Untyped trên bảng rời — byte/PA/bộ đếm
// ---------------------------------------------------------------------------------------------

/// `Revoke` Untyped dọn **tất cả** object cấp từ nó (VSpace → PageTable/Frame) trên bảng rời:
/// byte arena về 0, cửa sổ PA về 0, hàng flush có `Asid`, `check_objmem` xanh.
#[test]
fn revoke_untyped_tra_sach_bang_roi() {
    let (mut m, mut arch, u0, _u1) = machine();
    let vs = m.retype_vm_cap(&mut arch, u0, ObjType::VSpace, 0).unwrap();
    let pt = m
        .retype_vm_cap(&mut arch, u0, ObjType::PageTable, 12)
        .unwrap();
    let fr = m.retype_vm_cap(&mut arch, u0, ObjType::Frame, 12).unwrap();
    m.vm_pt_map(&mut arch, pt, vs, VA, fr, MapFlags::RW_NX_USER)
        .expect("map qua bảng");
    let before = m.untyped_stats(u0).unwrap();
    assert!(before.used > 0 && before.frames == 1);
    m.flush_pending(&mut arch);
    m.revoke_cap_with_vm(&mut arch, u0).expect("Revoke Untyped");
    let after = m.untyped_stats(u0).unwrap();
    assert_eq!(after.used, 0, "không rò byte arena");
    assert_eq!(after.frames, 0, "không rò Frame");
    assert_eq!(after.watermark, 0, "watermark về 0");
    assert_eq!(m.counts().mappings, 0, "mapping sạch");
    assert_eq!(m.counts().page_tables, 0, "bảng trang sạch");
    assert_eq!(
        m.counts().caps,
        2,
        "chỉ còn 2 cap Untyped gốc (U0 + U1); mọi cap VM đã bị thu hồi"
    );
    m.check_objmem().expect("check_objmem sạch sau Revoke");
    let n = m.flush_pending(&mut arch);
    assert!(n >= 1, "teardown VSpace phải đẩy flush ASID");
}

// ---------------------------------------------------------------------------------------------
// 6) FLUSH là bảng thật, có biên — hết hàng flush ⇒ lỗi (không rơi flush im lặng)
// ---------------------------------------------------------------------------------------------

/// Hàng flush của bảng rời có **biên cứng** (`FLUSH = 16` cho `Machine`): map không xả thì yêu cầu
/// thứ 17 bị từ chối **trước** mọi thay đổi; xả rồi map lại được.
///
/// **Đổi mã**: `ObjError::NoSlots` → `KError::NotEnoughMemory` (cùng mã ABI 9 qua cầu).
#[test]
fn hang_flush_co_bien_va_khong_ro() {
    let (mut m, mut arch, u0, _u1) = machine();
    let vs = m.retype_vm_cap(&mut arch, u0, ObjType::VSpace, 0).unwrap();
    for i in 0..16u64 {
        let fr = m.retype_vm_cap(&mut arch, u0, ObjType::Frame, 12).unwrap();
        m.vm_map(&mut arch, vs, VA + i * 0x1000, fr, MapFlags::RW_NX_USER)
            .expect("map trong biên flush");
    }
    assert_eq!(m.pending_flushes(), 16, "đầy hàng flush");
    let fr = m.retype_vm_cap(&mut arch, u0, ObjType::Frame, 12).unwrap();
    assert_eq!(
        m.vm_map(&mut arch, vs, VA + 16 * 0x1000, fr, MapFlags::RW_NX_USER)
            .unwrap_err(),
        KError::NotEnoughMemory,
        "hết hàng flush phải trả lỗi, không rơi yêu cầu"
    );
    assert_eq!(m.pending_flushes(), 16);
    assert_eq!(m.flush_pending(&mut arch), 16);
    m.vm_map(&mut arch, vs, VA + 16 * 0x1000, fr, MapFlags::RW_NX_USER)
        .expect("xả xong thì map lại được");
    m.check_objmem().expect("check_objmem sạch");
}

// ---------------------------------------------------------------------------------------------
// 7) Bảng rời tham số hoá — số đo in ra để Lead đối chiếu (`[V1:ĐO]`)
// ---------------------------------------------------------------------------------------------

/// In số đo thật của bảng rời (không phải `[ƯL]`) — bằng chứng `KT-417f` dùng để neo pin byte.
#[test]
fn so_do_bang_roi() {
    let vm = size_of::<VmTables<64, 16, 4, 256>>();
    let general = size_of::<VmTables<256, 32, 16, 1_024>>();
    println!(
        "vm_engine: VmObjMeta={} [VmObjMeta;256]={} VmTables<64,16,4,256>={} VmTables<256,32,16,1024>={} (trần {})",
        size_of::<VmObjMeta>(),
        size_of::<[VmObjMeta; 256]>(),
        vm,
        general,
        12_288
    );
    assert!(vm > 0 && general > vm);
    // Bảng rời phải `Copy` (D2-84: `Machine` giữ 100 % `Copy`) — `EMPTY` dùng được trong `const`
    // và sao chép **hai** lần (nếu không `Copy` thì biên dịch đỏ `E0382`).
    let t = VmTables::<64, 16, 4, 256>::EMPTY;
    let copy = t;
    let second = t;
    let _ = (copy, second);
    let _ = UNTYPED_PA_WINDOW;
}
