// SPDX-License-Identifier: MIT OR Apache-2.0
//! **KT-417e (`D2-264`)** — định nghĩa **bảng rời** của động cơ VM, tách khỏi `vm/mod.rs` (1.316
//! dòng) **trước** khi thêm dòng để giữ luật **R1** (< 1.500 dòng/tệp):
//!
//! - [`VmTables<MAP, FLUSH, UNT, NT>`] — bốn bảng (`mappings`, `flushes`, `untypeds`, `VmObjMeta`)
//!   **+** bốn bộ đếm (`n_untypeds`/`n_flushes`/`next_id`/`next_asid`). `NT` **tham số hoá ngay từ
//!   đầu** (`CẤM` hard-code 96): `KT-417f` dựng `VmTables<64, 16, 4, 256>` cho `StaticStore` và
//!   `VmTables<256, 32, 16, 1_024>` cho `UntypedStore`, không phải sửa kiểu.
//! - [`VmObjMeta`] — **A3**: bảng riêng **hẹp 20 B** (chỉ trường VM-only + `cap: u16`), **không**
//!   nhân bản 6 trường đã có trong `Meta` (`live`/`kind`/`id`/`untyped`/`off`/`len`). Vì vậy
//!   `Meta == 48 B` **không đổi** (0 sửa 3 pin) và mỗi object VM chỉ thêm đúng 20 B khi hợp nhất.
//! - [`VmObjHead`] — 6 trường ấy, **bảng tạm** thay `Meta` của `KernelStore` cho tới `KT-417f/g`;
//!   `KT-417h` xoá bảng thứ hai ⇒ `VmObjHead` biến mất, [`VmObjMeta`] ở lại.
//! - [`VmView`] — view mượn `&mut VmTables` + `&mut A: ArchVmOps` (hình `KT-417g` dùng để
//!   `KernelStore` gọi động cơ mà **không** cần `Machine` thứ hai).
//!
//! Mọi thứ ở đây `Copy`, `no_std`, **0 `unsafe`**, không cấp phát động (D2-17/D2-84). Tên/log
//! của object vẫn do `vm/mod.rs` giữ; tệp này chỉ **dữ liệu**.

use core::fmt::Debug;

use super::{ArchVmOps, FlushRequest, FrameBudget, MapFlags, ObjKind, Untyped};

// ---------------------------------------------------------------------------------------------
// Hằng số nội bộ của bảng flush
// ---------------------------------------------------------------------------------------------

/// `Flush.kind`: xả **một VA** (`sfence.vma va, asid`).
pub(crate) const FLUSH_PAGE: u8 = 0;
/// `Flush.kind`: xả **cả ASID** (teardown VSpace) — `sfence.vma zero, asid`.
pub(crate) const FLUSH_ASID: u8 = 1;

// ---------------------------------------------------------------------------------------------
// A3 — bảng metadata VM riêng, hẹp 20 B
// ---------------------------------------------------------------------------------------------

/// **A3 (`D2-264` mục 3)** — metadata **VM-only** của một object: đúng **20 B**.
///
/// Chỉ chứa các trường riêng của `Frame`/`PageTable`/`VSpace` + `cap: u16` (handle cap tối thiểu
/// của động cơ). Sáu trường còn lại của một object (`live`/`kind`/`id`/`untyped`/`off`/`len`) đã
/// có chủ khác: `KT-417f/g` lấy từ `Meta` **48 B** của `KernelStore` (lượt này: bảng tạm
/// [`VmObjHead`]) ⇒ **không** nhân bản, 0 sửa 3 pin `Meta == 48`.
///
/// Bố cục `#[repr(Rust)]` không được phép phình: `u32` + bảy `u16` + hai `u8` = 20 B, canh 4.
#[derive(Clone, Copy)]
pub struct VmObjMeta {
    /// `Frame`: offset PA nhãn trong cửa sổ của Untyped; `PageTable`: offset arena của bảng 4 KiB.
    pub(crate) pa_off: u32,
    /// `VSpace`: slot object của **root** PageTable (object nội bộ, không cap).
    pub(crate) root: u16,
    /// Handle cap trỏ object này (`CAP_NONE` với object nội bộ: root/bảng trung gian).
    pub(crate) cap: u16,
    /// `Frame`: số mapping sống đang trỏ Frame (mọi VSpace).
    pub(crate) maps: u16,
    /// `Frame`: số mapping sống có quyền **W** (W^X toàn cục, D2-67).
    pub(crate) mapped_w: u16,
    /// `Frame`: số mapping sống có quyền **X** (W^X toàn cục, D2-67).
    pub(crate) mapped_x: u16,
    /// `Frame`: số mapping **Device** sống (D2-67 — Device không được X, KT-56).
    pub(crate) mapped_device: u16,
    /// `VSpace`: nhãn ASID (arch ghi `satp`).
    pub(crate) asid: u16,
    /// `Frame`: `size_bits` (12/21/30) — `PageTable`/`VSpace`: `0`.
    pub(crate) size_bits: u8,
    /// `PageTable` gắn VSpace: slot **VSpace** sở hữu (`VS_NONE` = bảng rời có cap).
    pub(crate) owner: u8,
}

impl VmObjMeta {
    /// Bản ghi rỗng — `PageTable`/`Frame`/`VSpace` chưa cấp.
    pub(crate) const EMPTY: Self = Self {
        pa_off: 0,
        root: super::OBJ_NONE,
        cap: super::CAP_NONE,
        maps: 0,
        mapped_w: 0,
        mapped_x: 0,
        mapped_device: 0,
        asid: 0,
        size_bits: 0,
        owner: super::VS_NONE,
    };
}

// **A3** — bằng chứng máy: chốt 20 B và 5.120 B cho `NT = 256`; chạy **cả** khi build ảnh
// bare-metal (không chỉ `cargo test`), nên không thể "trôi" mà không đỏ cổng biên dịch.
const _: () = assert!(core::mem::size_of::<VmObjMeta>() == 20);
const _: () = assert!(core::mem::size_of::<[VmObjMeta; 256]>() == 5_120);

/// **KT-417e** — sáu trường "đầu" của một object, tạm thay `Meta` của `KernelStore` cho tới khi
/// hợp nhất (`KT-417f/g`). `KT-417h` xoá bảng thứ hai ⇒ bảng này biến mất, không phải sửa
/// [`VmObjMeta`].
#[derive(Clone, Copy)]
pub(crate) struct VmObjHead {
    /// Object còn sống (họ slot `objects`).
    pub(crate) live: bool,
    /// Loại object ([`ObjKind`]).
    pub(crate) kind: ObjKind,
    /// Key duy nhất của object (cap sao `id` — "key tối thiểu" KT-52).
    pub(crate) id: u32,
    /// Chỉ số Untyped chứa object (`U_NONE` với object chưa gán).
    pub(crate) untyped: u8,
    /// Offset arena (PageTable/root VSpace); `0` với Frame/VSpace nhãn.
    pub(crate) off: u32,
    /// Cỡ block arena (`PAGE_TABLE_BYTES` cho PageTable, `0` cho VSpace/Untyped).
    pub(crate) len: u32,
}

impl VmObjHead {
    /// Bản ghi rỗng — slot object chưa cấp.
    pub(crate) const EMPTY: Self = Self {
        live: false,
        kind: ObjKind::Untyped,
        id: 0,
        untyped: super::U_NONE,
        off: 0,
        len: 0,
    };
}

// ---------------------------------------------------------------------------------------------
// Bản làm việc của một object (projection của hai bảng trên)
// ---------------------------------------------------------------------------------------------

/// Bản **làm việc** của một object: ghép [`VmObjHead`] (bảng đầu) + [`VmObjMeta`] (A3) thành một
/// giá trị `Copy` để logic `map/unmap/revoke/check` đọc-ghi như trước.
///
/// Không phải bảng: không lưu ở đâu cả, chỉ là ảnh chụp dựng bằng [`super::Machine::obj_at`] và
/// ghi lại bằng [`super::Machine::put_obj`]. Khi `KT-417h` xoá bảng thứ hai, "đầu" đọc thẳng từ
/// `Meta` của `KernelStore` — thân 2.400 LOC của động cơ không phải đổi lần nữa.
#[derive(Clone, Copy)]
pub(crate) struct Object {
    pub(crate) live: bool,
    pub(crate) kind: ObjKind,
    pub(crate) id: u32,
    pub(crate) untyped: u8,
    pub(crate) cap: u16,
    pub(crate) off: u32,
    pub(crate) len: u32,
    pub(crate) pa_off: u32,
    pub(crate) size_bits: u8,
    pub(crate) root: u16,
    pub(crate) owner: u8,
    pub(crate) maps: u16,
    pub(crate) mapped_w: u16,
    pub(crate) mapped_x: u16,
    pub(crate) mapped_device: u16,
    pub(crate) asid: u16,
}

impl Object {
    /// Object rỗng (slot chưa cấp / vừa trả về Untyped).
    pub(crate) const EMPTY: Self = Self {
        live: false,
        kind: ObjKind::Untyped,
        id: 0,
        untyped: super::U_NONE,
        cap: super::CAP_NONE,
        off: 0,
        len: 0,
        pa_off: 0,
        size_bits: 0,
        root: super::OBJ_NONE,
        owner: super::VS_NONE,
        maps: 0,
        mapped_w: 0,
        mapped_x: 0,
        mapped_device: 0,
        asid: 0,
    };

    /// Tách phần "đầu" (6 trường sẽ do `Meta` cấp ở `KT-417f/g`).
    pub(crate) const fn head(self) -> VmObjHead {
        VmObjHead {
            live: self.live,
            kind: self.kind,
            id: self.id,
            untyped: self.untyped,
            off: self.off,
            len: self.len,
        }
    }

    /// Tách phần VM-only + cap (bảng A3 20 B).
    pub(crate) const fn meta(self) -> VmObjMeta {
        VmObjMeta {
            pa_off: self.pa_off,
            root: self.root,
            cap: self.cap,
            maps: self.maps,
            mapped_w: self.mapped_w,
            mapped_x: self.mapped_x,
            mapped_device: self.mapped_device,
            asid: self.asid,
            size_bits: self.size_bits,
            owner: self.owner,
        }
    }

    /// Ghép hai bảng rời thành bản làm việc.
    pub(crate) const fn join(head: VmObjHead, meta: VmObjMeta) -> Self {
        Self {
            live: head.live,
            kind: head.kind,
            id: head.id,
            untyped: head.untyped,
            cap: meta.cap,
            off: head.off,
            len: head.len,
            pa_off: meta.pa_off,
            size_bits: meta.size_bits,
            root: meta.root,
            owner: meta.owner,
            maps: meta.maps,
            mapped_w: meta.mapped_w,
            mapped_x: meta.mapped_x,
            mapped_device: meta.mapped_device,
            asid: meta.asid,
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Cap / Mapping / Flush (giữ nguyên ngữ nghĩa KT-52, chuyển từ `mod.rs`)
// ---------------------------------------------------------------------------------------------

/// Cap tối thiểu: object + quan hệ cha (MDB) + quyền + key.
#[derive(Clone, Copy)]
pub(crate) struct Cap {
    pub(crate) live: bool,
    pub(crate) obj: u16,
    pub(crate) kind: ObjKind,
    pub(crate) rights: u8,
    pub(crate) parent: u16,
    pub(crate) id: u32,
}

impl Cap {
    pub(crate) const EMPTY: Self = Self {
        live: false,
        obj: super::OBJ_NONE,
        kind: ObjKind::Untyped,
        rights: 0,
        parent: super::CAP_NONE,
        id: 0,
    };
}

/// Một mapping VSpace→Frame đang sống.
#[derive(Clone, Copy)]
pub(crate) struct Mapping {
    pub(crate) live: bool,
    pub(crate) vspace: u8,
    pub(crate) frame: u16,
    pub(crate) va: u64,
    pub(crate) level: u8,
    pub(crate) flags: u8,
}

impl Mapping {
    pub(crate) const EMPTY: Self = Self {
        live: false,
        vspace: 0,
        frame: super::OBJ_NONE,
        va: 0,
        level: 0,
        flags: 0,
    };

    pub(crate) fn new(vspace: u8, frame: u16, va: u64, level: u8, flags: MapFlags) -> Self {
        Self {
            live: true,
            vspace,
            frame,
            va,
            level,
            flags: encode_flags(flags),
        }
    }

    pub(crate) fn flags(&self) -> MapFlags {
        decode_flags(self.flags)
    }
}

pub(crate) fn encode_flags(flags: MapFlags) -> u8 {
    let mut bits = 0u8;
    if flags.read {
        bits |= 1;
    }
    if flags.write {
        bits |= 2;
    }
    if flags.exec {
        bits |= 4;
    }
    if flags.user {
        bits |= 8;
    }
    if flags.device {
        bits |= 16;
    }
    bits
}

pub(crate) fn decode_flags(bits: u8) -> MapFlags {
    MapFlags {
        read: bits & 1 != 0,
        write: bits & 2 != 0,
        exec: bits & 4 != 0,
        user: bits & 8 != 0,
        device: bits & 16 != 0,
    }
}

/// Yêu cầu xả TLB đang chờ trong hàng (arch thi hành qua [`ArchVmOps::flush`]).
#[derive(Clone, Copy)]
pub(crate) struct Flush {
    pub(crate) kind: u8,
    pub(crate) asid: u16,
    pub(crate) va: u64,
}

impl Flush {
    pub(crate) const EMPTY: Self = Self {
        kind: 0,
        asid: 0,
        va: 0,
    };

    /// Giải mã về [`FlushRequest`] công khai (một nguồn, không hai bảng mã).
    pub(crate) fn request(self) -> FlushRequest {
        match self.kind {
            FLUSH_PAGE => FlushRequest::Page {
                asid: self.asid,
                va: self.va,
            },
            FLUSH_ASID => FlushRequest::Asid { asid: self.asid },
            _ => FlushRequest::All,
        }
    }
}

// ---------------------------------------------------------------------------------------------
// VmTables — bốn bảng rời + bốn bộ đếm
// ---------------------------------------------------------------------------------------------

/// **KT-417e** — toàn bộ **bảng** của động cơ VM, tách khỏi `Machine` để `KT-417f` đưa vào làm
/// kiểu liên kết hạng nhất của `KernelStore` (`S::Vm`) mà **không** global `static`.
///
/// Tham số cỡ bảng **ngay từ đầu** (không hard-code):
/// `VmTables<64, 16, 4, 256>` (`StaticStore`) / `<256, 32, 16, 1_024>` (`UntypedStore`).
/// `NT` là số **object** — **cấm** dùng 96 (`[limits.plat]` đã xoá; 96 làm gãy `Revoke` trên
/// 256/1.024 object).
///
/// Bảng **đầu** của object (`live`/`kind`/`id`/`untyped`/`off`/`len`) **không** ở đây: đó là 6
/// trường `Meta` của `KernelStore` sẽ cấp ở `KT-417f/g` (lượt này: [`VmObjHead`] tạm trong
/// `Machine`). Nhờ vậy `size_of::<VmTables<64, 16, 4, 256>>()` ≈ 7,4 KiB ≤ 12 KiBi thu hồi từ
/// `Cap` 32 B (`KT-417f` kiểm bằng `assert!`).
#[derive(Clone, Copy)]
pub struct VmTables<const MAP: usize, const FLUSH: usize, const UNT: usize, const NT: usize> {
    /// Untyped boot (`arena` byte + cửa sổ PA) — `Untyped` của [`super::arena`].
    pub(crate) untypeds: [Untyped; UNT],
    /// Số Untyped đang dùng.
    pub(crate) n_untypeds: u8,
    /// **A3** — metadata VM-only 20 B cho **từng** object.
    pub(crate) metas: [VmObjMeta; NT],
    /// Mapping VSpace→Frame đang sống.
    pub(crate) mappings: [Mapping; MAP],
    /// Hàng yêu cầu xả TLB đang chờ arch.
    pub(crate) flushes: [Flush; FLUSH],
    /// Số yêu cầu flush đang chờ.
    pub(crate) n_flushes: u8,
    /// Bộ đếm key object (`take_id`).
    pub(crate) next_id: u32,
    /// Bộ đếm ASID nhãn VSpace (`free_asid`).
    pub(crate) next_asid: u16,
}

impl<const MAP: usize, const FLUSH: usize, const UNT: usize, const NT: usize>
    VmTables<MAP, FLUSH, UNT, NT>
{
    /// Bảng rỗng `const` — dựng được trong `static`/`const` (`KT-417f` `VM_EMPTY`), không `unsafe`.
    pub const EMPTY: Self = Self {
        untypeds: [Untyped::EMPTY; UNT],
        n_untypeds: 0,
        metas: [VmObjMeta::EMPTY; NT],
        mappings: [Mapping::EMPTY; MAP],
        flushes: [Flush::EMPTY; FLUSH],
        n_flushes: 0,
        next_id: 1,
        next_asid: 1,
    };

    /// Xoá hàng flush đã thi hành (giữ nguyên bảng/cỡ — không cấp phát).
    pub(crate) fn clear_flushes(&mut self) {
        self.flushes = [Flush::EMPTY; FLUSH];
        self.n_flushes = 0;
    }
}

// ---------------------------------------------------------------------------------------------
// VmView — view mượn bảng rời + cửa arch
// ---------------------------------------------------------------------------------------------

/// **KT-417e** — view mượn **bảng rời** + cửa [`ArchVmOps`]: hình mà `KT-417g` dùng để
/// `KernelStore` (sở hữu `S::Vm`) gọi động cơ VM trên **một** cây Cap/MDB, không cần `Machine`
/// thứ hai và không global `static`.
///
/// Lượt này `Machine` là chủ sở hữu (chưa vào store) nhưng đã đi qua đúng view này cho đường
/// xả TLB — nên `KT-417g` chỉ đổi nguồn mượn, không đổi thân động cơ.
pub struct VmView<
    'a,
    A: ArchVmOps,
    const MAP: usize,
    const FLUSH: usize,
    const UNT: usize,
    const NT: usize,
> {
    /// Cửa phần cứng (arch: physmap/`sfence.vma`; host test: đếm flush).
    pub(crate) arch: &'a mut A,
    /// Bảng rời của động cơ.
    pub(crate) t: &'a mut VmTables<MAP, FLUSH, UNT, NT>,
}

impl<A: ArchVmOps, const MAP: usize, const FLUSH: usize, const UNT: usize, const NT: usize>
    VmView<'_, A, MAP, FLUSH, UNT, NT>
{
    /// Số yêu cầu xả TLB đang chờ.
    pub fn pending_flushes(&self) -> usize {
        self.t.n_flushes as usize
    }

    /// Bảng rời (chẩn đoán/TAP — chỉ đọc).
    pub fn tables(&self) -> &VmTables<MAP, FLUSH, UNT, NT> {
        self.t
    }

    /// Thi hành **mọi** yêu cầu flush đang chờ qua [`ArchVmOps::flush`] rồi xoá hàng.
    ///
    /// Trả số yêu cầu đã thi hành. Đây là đường **duy nhất** để arch xả TLB từ object layer:
    /// `sfence.vma` thật ở `plat-riscv64::arch_vm`; host test ghi lại danh sách yêu cầu.
    pub fn flush_pending(&mut self) -> usize {
        let mut n = 0usize;
        while n < self.t.n_flushes as usize {
            self.arch.flush(self.t.flushes[n].request());
            n += 1;
        }
        self.t.clear_flushes();
        n
    }
}

// ---------------------------------------------------------------------------------------------
// **KT-417h (`D2-266` mục 3)** — cửa **hẹp** để động cơ VM chạy trên `Machine<S, O>`
// ---------------------------------------------------------------------------------------------

/// Hình **đọc/ghi** một [`Mapping`] qua [`VmTableOps`] — để tầng động cơ ở `Machine<S, O>`
/// (nơi kiểu bảng chỉ biết qua `S::Vm`) đọc/ghi mapping mà **không** phải công khai bảng nội bộ.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VmMapping {
    /// Mapping còn sống.
    pub live: bool,
    /// Chỉ số **slot** VSpace (0-based, `< 255`).
    pub vspace: u8,
    /// Chỉ số **slot** object Frame (0-based).
    pub frame: u16,
    /// VA được map.
    pub va: u64,
    /// Mức lá (0 = 4 KiB, 1 = 2 MiB, 2 = 1 GiB).
    pub level: u8,
    /// Cờ quyền của mapping.
    pub flags: MapFlags,
}

/// **`KT-417h`** — hợp đồng **tối thiểu** để động cơ VM trong [`crate::vm::single`] chạm bảng rời
/// [`VmTables`] **qua `S::Vm`** (kiểu liên kết của `KernelStore`) mà không cần biết `MAP`/`FLUSH`/
/// `UNT`/`NT`: mọi truy cập đi qua đây, nên `Machine<StaticStore>` và `Machine<UntypedStore>`
/// dùng **cùng một** thân động cơ.
///
/// Bố cục 20 B của [`VmObjMeta`] và 48 B của `Meta` **không** phụ thuộc trait này — nó chỉ mở
/// cửa, không thêm trường.
pub trait VmTableOps: Copy + Debug + Sized + 'static {
    // ---------------------------------------------------------------- Untyped (arena + PA)

    /// Số Untyped đang dùng.
    fn vm_untyped_count(&self) -> usize;
    /// Dựng Untyped thứ `u` (arena `[arena_base, +capacity)` + cửa sổ PA `pa_base`) trỏ object
    /// slot `object`; `false` nếu hết khe hoặc tham số không hợp lệ.
    fn vm_untyped_init(
        &mut self,
        u: usize,
        arena_base: u64,
        capacity: u32,
        pa_base: u64,
        object: u16,
    ) -> bool;
    /// Đáy arena của Untyped `u` (byte logic → PA bảng trang).
    fn vm_untyped_arena_base(&self, u: usize) -> Option<u64>;
    /// Object slot của Untyped `u` (`OBJ_NONE` nếu chưa dựng).
    fn vm_untyped_object(&self, u: usize) -> u16;
    /// Watermark arena.
    fn vm_untyped_bump(&self, u: usize) -> u32;
    /// Cỡ arena.
    fn vm_untyped_capacity(&self, u: usize) -> u32;
    /// Cấp `len` byte căn `align` trong arena; trả offset.
    fn vm_untyped_alloc(&mut self, u: usize, len: u32, align: u32) -> Option<u32>;
    /// Như [`VmTableOps::vm_untyped_alloc`] nhưng **chỉ ở watermark** (không tái dùng hole) —
    /// ngữ nghĩa `Region::alloc` cũ, dùng cho mọi object của `Machine` (`KT-417k`).
    fn vm_untyped_alloc_top(&mut self, u: usize, len: u32, align: u32) -> Option<u32>;
    /// Trả block về arena.
    fn vm_untyped_free(&mut self, u: usize, off: u32, len: u32) -> bool;
    /// Đáy cửa sổ PA (nhãn) của Untyped `u`.
    fn vm_untyped_pa_base(&self, u: usize) -> Option<u64>;
    /// Cấp PA nhãn `size` byte trong cửa sổ; trả offset.
    fn vm_untyped_pa_alloc(&mut self, u: usize, size: u64) -> Option<u32>;
    /// Trả PA nhãn.
    fn vm_untyped_pa_free(&mut self, u: usize, off: u32, size: u64) -> bool;
    /// Bất biến kế toán cửa sổ PA trên danh sách Frame sống `(off, size)` của caller.
    fn vm_untyped_pa_check(&self, u: usize, live: &[(u32, u32)]) -> bool;
    /// Revoke Untyped: watermark arena về 0, xoá hole, cửa sổ PA về rỗng.
    fn vm_untyped_reset(&mut self, u: usize);

    // ---------------------------------------------------------------- A3 + bộ đếm

    /// Số slot của bảng A3 (`NT`) — chặn trên của chỉ số object trong bảng VM.
    fn vm_slots(&self) -> usize;
    /// Bản ghi A3 của slot `i` (`None` ngoài biên).
    fn vm_meta(&self, i: usize) -> Option<VmObjMeta>;
    /// Ghi bản ghi A3 của slot `i`.
    fn vm_set_meta(&mut self, i: usize, m: VmObjMeta);
    /// Key object kế tiếp (bộ đếm trong bảng, không tái dùng).
    fn vm_take_id(&mut self) -> u32;
    /// ASID kế tiếp (quay vòng `1..=254`); caller kiểm duy nhất trên VSpace sống.
    fn vm_take_asid(&mut self) -> u16;

    // ---------------------------------------------------------------- mapping + flush

    /// Số slot mapping.
    fn vm_mappings(&self) -> usize;
    /// Mapping thứ `i` (`None` ngoài biên).
    fn vm_mapping(&self, i: usize) -> Option<VmMapping>;
    /// Ghi mapping thứ `i`.
    fn vm_set_mapping(&mut self, i: usize, m: VmMapping);
    /// Số yêu cầu flush đang chờ.
    fn vm_flushes(&self) -> usize;
    /// Sức chứa hàng flush.
    fn vm_flush_capacity(&self) -> usize;
    /// Đẩy yêu cầu xả **một VA**; `false` khi hàng đầy (caller phải xử lý, không im lặng).
    fn vm_push_flush_page(&mut self, asid: u16, va: u64) -> bool;
    /// Đẩy yêu cầu xả **cả ASID** (teardown VSpace).
    fn vm_push_flush_asid(&mut self, asid: u16) -> bool;
    /// Thi hành **mọi** yêu cầu flush đang chờ qua `arch` rồi xoá hàng; trả số đã thi hành.
    fn vm_flush_pending<A: ArchVmOps>(&mut self, arch: &mut A) -> usize;

    // ---------------------------------------------------------------- truy vấn cho `vm/compat.rs`

    /// Số **hole arena** của Untyped `u` (byte đệm căn lề cũng là hole — bất biến
    /// `Σ live + Σ hole == bump` của `check_objmem`). `0` khi `u` ngoài biên.
    ///
    /// **`KT-417i`** — chỉ để `Machine::untyped_stats` (tương đương engine cũ) đọc
    /// `UntypedStats.holes`; trait trước đó chỉ mở `bump`/`capacity`.
    fn vm_untyped_holes(&self, u: usize) -> usize;
    /// Ảnh chụp **cửa sổ PA** (allocator Frame duy nhất, `KT-67`) của Untyped `u`; `None` khi
    /// `u` ngoài biên/chưa dựng.
    ///
    /// **`KT-417i`** — nguồn của `Machine::frame_budget` (tương đương engine cũ): mọi
    /// trường đọc **thẳng** từ [`vifast_alloc::FrameArena`] mà bảng VM giữ, không allocator thứ
    /// hai, nên số của compat layer không thể lệch `check_objmem`.
    fn vm_pa_budget(&self, u: usize) -> Option<FrameBudget>;
    /// Rút **toàn bộ** hàng flush qua callback rồi xoá hàng; trả số yêu cầu đã rút.
    ///
    /// **`KT-417i`** — ngữ nghĩa `drain_flushes` của engine cũ: bảng flush nằm trong
    /// `S::Vm` nên chỉ impl này được đọc từng entry; `dyn FnMut` để không cấp phát động.
    fn vm_drain_flushes(&mut self, f: &mut dyn FnMut(FlushRequest)) -> usize;
}

impl<const MAP: usize, const FLUSH: usize, const UNT: usize, const NT: usize> VmTableOps
    for VmTables<MAP, FLUSH, UNT, NT>
{
    fn vm_untyped_count(&self) -> usize {
        self.n_untypeds as usize
    }

    fn vm_untyped_init(
        &mut self,
        u: usize,
        arena_base: u64,
        capacity: u32,
        pa_base: u64,
        object: u16,
    ) -> bool {
        if u >= UNT || capacity == 0 || u != self.n_untypeds as usize {
            return false;
        }
        if arena_base & (super::PAGE_TABLE_BYTES as u64 - 1) != 0 {
            return false;
        }
        if pa_base.checked_add(super::UNTYPED_PA_WINDOW).is_none() {
            return false;
        }
        self.untypeds[u] = Untyped {
            live: true,
            object,
            arena_base,
            capacity,
            bump: 0,
            holes: [super::arena::Hole { off: 0, len: 0 }; super::MAX_HOLES],
            n_holes: 0,
            pa: vifast_alloc::FrameArena::new(pa_base, super::UNTYPED_PA_WINDOW as u32),
        };
        self.n_untypeds += 1;
        true
    }

    fn vm_untyped_arena_base(&self, u: usize) -> Option<u64> {
        self.untypeds
            .get(u)
            .filter(|x| x.live)
            .map(|x| x.arena_base)
    }

    fn vm_untyped_object(&self, u: usize) -> u16 {
        self.untypeds.get(u).map_or(super::OBJ_NONE, |x| x.object)
    }

    fn vm_untyped_bump(&self, u: usize) -> u32 {
        self.untypeds.get(u).map_or(0, |x| x.bump)
    }

    fn vm_untyped_capacity(&self, u: usize) -> u32 {
        self.untypeds.get(u).map_or(0, |x| x.capacity)
    }

    fn vm_untyped_alloc(&mut self, u: usize, len: u32, align: u32) -> Option<u32> {
        self.untypeds.get_mut(u).and_then(|x| x.alloc(len, align))
    }

    fn vm_untyped_alloc_top(&mut self, u: usize, len: u32, align: u32) -> Option<u32> {
        self.untypeds
            .get_mut(u)
            .and_then(|x| x.alloc_top(len, align))
    }

    fn vm_untyped_free(&mut self, u: usize, off: u32, len: u32) -> bool {
        self.untypeds.get_mut(u).is_some_and(|x| x.free(off, len))
    }

    fn vm_untyped_pa_base(&self, u: usize) -> Option<u64> {
        self.untypeds.get(u).filter(|x| x.live).map(|x| x.pa_base())
    }

    fn vm_untyped_pa_alloc(&mut self, u: usize, size: u64) -> Option<u32> {
        self.untypeds.get_mut(u).and_then(|x| x.pa_alloc(size).ok())
    }

    fn vm_untyped_pa_free(&mut self, u: usize, off: u32, size: u64) -> bool {
        self.untypeds
            .get_mut(u)
            .is_some_and(|x| x.pa_free(off, size))
    }

    fn vm_untyped_pa_check(&self, u: usize, live: &[(u32, u32)]) -> bool {
        self.untypeds.get(u).is_some_and(|x| x.pa_check(live))
    }

    fn vm_untyped_reset(&mut self, u: usize) {
        if let Some(x) = self.untypeds.get_mut(u) {
            x.bump = 0;
            x.n_holes = 0;
            x.holes = [super::arena::Hole { off: 0, len: 0 }; super::MAX_HOLES];
            x.reset_pa();
        }
    }

    fn vm_slots(&self) -> usize {
        NT
    }

    fn vm_meta(&self, i: usize) -> Option<VmObjMeta> {
        self.metas.get(i).copied()
    }

    fn vm_set_meta(&mut self, i: usize, m: VmObjMeta) {
        if let Some(slot) = self.metas.get_mut(i) {
            *slot = m;
        }
    }

    fn vm_take_id(&mut self) -> u32 {
        let id = self.next_id;
        self.next_id = self.next_id.wrapping_add(1).max(1);
        id
    }

    fn vm_take_asid(&mut self) -> u16 {
        let asid = self.next_asid;
        self.next_asid = if self.next_asid >= 254 {
            1
        } else {
            self.next_asid + 1
        };
        asid
    }

    fn vm_mappings(&self) -> usize {
        MAP
    }

    fn vm_mapping(&self, i: usize) -> Option<VmMapping> {
        self.mappings.get(i).map(|m| VmMapping {
            live: m.live,
            vspace: m.vspace,
            frame: m.frame,
            va: m.va,
            level: m.level,
            flags: m.flags(),
        })
    }

    fn vm_set_mapping(&mut self, i: usize, m: VmMapping) {
        if let Some(slot) = self.mappings.get_mut(i) {
            *slot = Mapping {
                live: m.live,
                vspace: m.vspace,
                frame: m.frame,
                va: m.va,
                level: m.level,
                flags: encode_flags(m.flags),
            };
        }
    }

    fn vm_flushes(&self) -> usize {
        self.n_flushes as usize
    }

    fn vm_flush_capacity(&self) -> usize {
        FLUSH
    }

    fn vm_push_flush_page(&mut self, asid: u16, va: u64) -> bool {
        if (self.n_flushes as usize) >= FLUSH {
            return false;
        }
        self.flushes[self.n_flushes as usize] = Flush {
            kind: FLUSH_PAGE,
            asid,
            va,
        };
        self.n_flushes += 1;
        true
    }

    fn vm_push_flush_asid(&mut self, asid: u16) -> bool {
        if (self.n_flushes as usize) >= FLUSH {
            return false;
        }
        self.flushes[self.n_flushes as usize] = Flush {
            kind: FLUSH_ASID,
            asid,
            va: 0,
        };
        self.n_flushes += 1;
        true
    }

    fn vm_flush_pending<A: ArchVmOps>(&mut self, arch: &mut A) -> usize {
        let mut n = 0usize;
        while n < self.n_flushes as usize {
            arch.flush(self.flushes[n].request());
            n += 1;
        }
        self.clear_flushes();
        n
    }

    fn vm_untyped_holes(&self, u: usize) -> usize {
        // Untyped chưa dựng (`live == false`) không có hole nào — `0`, không đọc rác.
        self.untypeds
            .get(u)
            .filter(|x| x.live)
            .map_or(0, |x| x.n_holes as usize)
    }

    fn vm_pa_budget(&self, u: usize) -> Option<FrameBudget> {
        let x = self.untypeds.get(u).filter(|x| x.live)?;
        let arena = &x.pa;
        Some(FrameBudget {
            base: arena.base(),
            capacity: u64::from(arena.capacity()),
            used: u64::from(arena.used_bytes()),
            hole_bytes: u64::from(arena.hole_bytes()),
            free_bytes: u64::from(arena.free_bytes()),
            holes: arena.hole_count(),
            live_4k: arena.live_frames(12),
            live_2m: arena.live_frames(21),
            live_1g: arena.live_frames(30),
            allocs: arena.alloc_count(),
            frees: arena.free_count(),
        })
    }

    fn vm_drain_flushes(&mut self, f: &mut dyn FnMut(FlushRequest)) -> usize {
        let n = self.n_flushes as usize;
        let mut i = 0usize;
        while i < n {
            // Một nguồn giải mã (`Flush::request`) — như `Machine::drain_flushes` engine cũ.
            f(self.flushes[i].request());
            i += 1;
        }
        self.clear_flushes();
        n
    }
}
