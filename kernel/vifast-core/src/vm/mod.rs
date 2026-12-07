// SPDX-License-Identifier: MIT OR Apache-2.0
//! **Động cơ VM** của core trên **một** cây Cap/MDB — kiểu dữ liệu, hằng số và cửa arch.
//!
//! **`KT-417l`** (`D2-269` mục 3) — tệp này từng là *object layer* K3 (KT-52) với `Machine<A>` +
//! bảng cap/object riêng. Động cơ **thứ hai** ấy đã **xoá** cùng `vm/{check,vspace}.rs`,
//! module bridge object "đại diện" và `static` của nó ở `plat-riscv64/src/obj.rs`; nay chỉ còn:
//!
//! | Hạng mục | Ở đâu |
//! |---|---|
//! | bảng rời (`VmTables`/`VmObjMeta`/`VmView`/`VmTableOps`) | `objects` |
//! | arena byte + cửa sổ PA của Untyped | `arena` |
//! | động cơ trên `Machine<S, O>` (`retype_vm`, `vm_map`, `vm_walk`, `revoke_with_vm`…) | `single`, `single_revoke` |
//! | API tương thích (`retype_vm_cap`, `protect`, thống kê/truy vấn) | `compat` |
//! | object **boot** (`add_boot_frame`/`add_boot_vspace`) | `boot` |
//!
//! `vifast-core` giữ `#![forbid(unsafe_code)]`, 100 % truy cập bộ nhớ qua trait [`PhysMem`];
//! hai phụ thuộc **thuần acyclic** `vifast-pte` + `vifast-alloc` (0 crate ngoài, D2-21).
//! Phép đổi **một nguồn sự thật** (`Q2(c)` của `D2-262`) khép ở đây: bảng VM là **kiểu liên kết**
//! `S::Vm` của `KernelStore` (`KT-417f/g/h`), **không** còn bảng thứ hai.
//!
//! # Mô hình byte (bất biến KT-52, giữ nguyên)
//!
//! Mỗi Untyped có **hai** không gian tách biệt, đúng D2-66:
//!
//! 1. **Arena byte** — vùng RAM thật do Untyped sở hữu; object *tiêu byte* ở đây:
//!    `PageTable` = 4 KiB (một bảng PTE 512 × 8 B), `VSpace` = root PageTable 4 KiB; metadata
//!    object/cap nằm trong bảng tĩnh (có biên, không cấp phát động).
//! 2. **Cửa sổ PA** — `UNTYPED_PA_WINDOW = 1 GiB` `[TK]` (D2-66): `Frame` **không** tiêu byte
//!    arena; `pa = pa_base + offset` là **nhãn PA** trong cửa sổ này (4 KiB / 2 MiB / 1 GiB),
//!    cấp theo watermark + free-list, không chồng lấn **toàn cục** giữa mọi Frame sống.
//!
//! Bất biến `Machine::<S, O>::check_objmem` (tương đương `check_vm` của K2, chạy cả `no_std`):
//!
//! - `Σ byte object sống + Σ hole == watermark ≤ capacity` (mọi byte trong watermark là object
//!   sống hoặc hole tự do — **không** có byte "gap" tự khai);
//! - Frame: `pa` căn đúng cỡ, nằm trong cửa sổ, **không chồng** Frame sống khác, `pa_used`
//!   khớp `Σ cỡ Frame + Σ PA hole`;
//! - **không frame mồ côi**: mọi object sống phải có cap sống (Frame/PageTable/VSpace) hoặc là
//!   bảng nội bộ của một VSpace sống;
//! - **W^X toàn cục** (D2-67): `mapped_w == 0` hoặc `mapped_x == 0` cho mọi Frame; `Device +
//!   EXEC` bị từ chối ngay từ lúc map/protect;
//! - **walk khớp**: mỗi mapping đi lại bằng PTE thật ra đúng `phys` + cấp lá ứng với `size_bits`
//!   (`walk_shape` của `vifast-pte`), nên hình 3 cấp không thể lệch khỏi dữ liệu mapping.
//!
//! # Vì sao Frame không tiêu byte arena
//!
//! D2-66 chốt `Frame.pa` là **nhãn PA** trong cửa sổ 1 GiB, không phải vùng nhớ cấp phát; trên
//! QEMU `virt -m 128M` (D2-72 Q2) một Frame 1 GiB **không thể** có backing thật trong 128 MiB
//! RAM, nên nếu bắt Frame tiêu byte thì cỡ 1 GiB bất khả thi. KT-52 giữ đúng D2-66: Frame tiêu
//! **0 byte arena**, nhưng 4 KiB/2 MiB vẫn được **ghi/đọc thật** qua `physmap` trong TAP (địa
//! chỉ `pa` là RAM thật); 1 GiB chỉ kiểm nhãn/căn lề/cửa sổ — ghi rõ trong
//! `v2/docs/k3-riscv64.md` §15.

// **KT-409** — bit PTE Sv39 nay ở `vifast-pte` (định dạng — crate thuần, không `unsafe`).
// **KT-417b** — module ở trong `vifast-core` nên **không** được phụ thuộc `vifast-plat-riscv64`
// (giữ chiều phụ thuộc D2-83: plat → core, không ngược lại).
use vifast_pte::{PTE_ACCESSED, PTE_DIRTY, PTE_EXEC, PTE_READ, PTE_USER, PTE_VALID, PTE_WRITE};

mod arena;

pub(crate) use arena::Untyped;
/// **`KT-417i`** (`D2-267` mục 3, nút chặn `B4`) — neo object **boot** (`add_boot_frame`/
/// `add_boot_vspace`) trên **một** cây cap/MDB: Frame/VSpace có PA **thật** ngoài mọi Untyped,
/// **0** khe Untyped thêm.
mod boot;
/// **`KT-417k-c`** — hai luật **Untyped** của `check_objmem` (gốc/con + arena), tách để
/// `single_revoke.rs` giữ trần R1 ≤ 1.500 dòng.
mod check_untyped;
// **`KT-448`** — `Machine::check_objmem` tách khỏi `vm/single_revoke.rs` (xả R1, 0 đổi hành vi).
mod check_objmem;
/// **`KT-417i`** (`D2-267` mục 2) — API **tương thích engine cũ** còn thiếu (`retype_vm_cap`,
/// `revoke_cap_with_vm`, `protect`, thống kê/truy vấn, đọc-ghi PA, hàng flush) trên **một** cây
/// Cap/MDB. Gộp từ `spike/kt417i-a`; chỉ **thêm**, engine cũ bên dưới vẫn nguyên tới `KT-417k`.
mod compat;
// **`KT-448`** — nhóm bảng lá (`vm_missing_tables`/`vm_leaf_table_pa`/`vm_install_leaf_table`/
// `vm_rollback_leaf_table`) tách khỏi `vm/single_revoke.rs` (xả R1, 0 đổi hành vi).
mod leaf;
// **`KT-448`** — `Machine::revoke_vm_tree` tách khỏi `vm/single_revoke.rs` (xả R1, 0 đổi hành vi).
/// **KT-417e** — định nghĩa **bảng rời** (`VmTables`/`VmObjMeta` A3) + view `VmView`.
mod objects;
mod revoke_tree;
/// **KT-417h** — động cơ VM chạy trực tiếp trên **một** cây Cap/MDB của `Machine<S, O>`.
mod single;
mod single_revoke;

pub use compat::ObjMemStats;
pub use objects::{VmMapping, VmObjMeta, VmTableOps, VmTables, VmView};

/// Cửa sổ PA của một Untyped: **1 GiB** `[TK]` (D2-66) — `Frame.pa = pa_base + offset`.
///
/// KT-67: giá trị **không** còn là hằng thứ hai — lấy từ [`vifast_alloc::WINDOW_BYTES`], nơi
/// allocator Frame duy nhất định nghĩa cửa sổ.
pub const UNTYPED_PA_WINDOW: u64 = vifast_alloc::WINDOW_BYTES as u64;

/// Byte dữ liệu của một PageTable/VSpace-root: **4096** (512 PTE × 8 B).
pub const PAGE_TABLE_BYTES: u32 = 4096;

/// Số object tối đa (bảng tĩnh trong `.bss`, không cấp phát động).
pub const MAX_OBJECTS: usize = 96;
/// Số cap tối đa.
pub const MAX_CAPS: usize = 160;
/// Số Untyped boot tối đa của **bảng VM** — **`KT-419b`** (`D2-274` Q5): 4 → **6** (+496 B =
/// `2 × Untyped 248 B`) để W9 `KT-420e` có đủ khe (`pci_mmio` = 5, `ram_untyped` = 6) mà
/// **không** đổi `Machine` thêm lần nữa; pin `181.424 B` (trần `184.832`/`196.608` không nới).
pub const MAX_UNTYPEDS: usize = 6;
/// Số mapping VSpace cùng lúc.
pub const MAX_MAPPINGS: usize = 64;
/// Số hole mỗi không gian (arena/PA) của một Untyped — **cùng** hằng với allocator Frame
/// (KT-67: một nguồn, không khai lại).
pub use vifast_alloc::MAX_HOLES;
/// Số yêu cầu flush (`sfence.vma`) đang chờ.
pub const MAX_FLUSHES: usize = 16;

/// `CapId` không có (slot trống/handle nội bộ).
pub const CAP_NONE: u16 = u16::MAX;
/// Object nội bộ (không có cap) hay chưa gán.
pub const OBJ_NONE: u16 = u16::MAX;
/// VSpace owner của PageTable chưa gán (bảng rời có cap).
pub(crate) const VS_NONE: u8 = u8::MAX;

/// Quyền tối thiểu của cap (chưa có IPC — KT-58..61).
pub const RIGHT_READ: u8 = 1 << 0;
/// Quyền ghi: `Retype` trên Untyped cần quyền này (giống K2 KT-10 F3).
pub const RIGHT_WRITE: u8 = 1 << 1;
/// Quyền thực thi (chưa dùng ở KT-52; giữ đủ bộ ba để K3b mở rộng).
pub const RIGHT_EXEC: u8 = 1 << 2;
/// Đủ ba quyền.
pub const RIGHTS_ALL: u8 = RIGHT_READ | RIGHT_WRITE | RIGHT_EXEC;

/// Loại object của object layer K3 (không phải bảng `[object]` của `spec/`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ObjKind {
    /// Vùng nhớ nguồn (boot Untyped) — object gốc, có `capacity` byte arena + cửa sổ PA.
    Untyped,
    /// Khung vật lý 4 KiB / 2 MiB / 1 GiB (nhãn PA trong cửa sổ, D2-66).
    Frame,
    /// Bảng trang 3 cấp Sv39 — 4 KiB PTE thật trong arena.
    PageTable,
    /// Không gian địa chỉ: root PageTable + ASID nhãn + bảng mapping.
    VSpace,
}

impl ObjKind {
    /// Tên ổn định cho log/TAP.
    pub const fn name(self) -> &'static str {
        match self {
            ObjKind::Untyped => "Untyped",
            ObjKind::Frame => "Frame",
            ObjKind::PageTable => "PageTable",
            ObjKind::VSpace => "VSpace",
        }
    }
}

/// Lỗi **nội bộ** của object layer. Tên lấy đúng `name` các mã `[error]` của `spec/abi.toml`
/// khi trùng nghĩa (log không sinh tên thứ hai), nhưng **không** phải mã ABI và không đổi
/// `spec/`. `NoSlots`/`Corrupt`/`NotSupported` là lỗi cục bộ.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ObjError {
    /// Handle không trỏ cap sống.
    InvalidCapability,
    /// Cap/object sai loại cho thao tác.
    WrongObjectType,
    /// Cap thiếu quyền (`Retype` cần `RIGHT_WRITE`).
    InsufficientRights,
    /// Tham số sai (`size_bits` lạ, cờ không hợp lệ).
    InvalidArgument,
    /// Untyped hết chỗ (arena hoặc cửa sổ PA).
    NotEnoughMemory,
    /// `pa`/`va` không căn đúng cỡ.
    Alignment,
    /// VA đã có mapping (hoặc Frame PA chồng Frame sống khác).
    AlreadyMapped,
    /// VA chưa có mapping.
    NotMapped,
    /// Object còn con (Frame còn mapping, PageTable gắn VSpace) ⇒ `Revoke` từ chối.
    HasChildren,
    /// W^X: map/giữ `W` khi Frame đã từng map `X` (hoặc ngược lại), hoặc `Device + EXEC`.
    WxViolation,
    /// Chỉ số ngoài biên (VA/cap/object).
    RangeError,
    /// Bảng tĩnh hết slot (object/cap/mapping/flush) — lỗi cục bộ, không phải ABI.
    NoSlots,
    /// Dữ liệu PTE/arena hỏng (đọc bộ nhớ thất bại, hole chồng lấn…).
    Corrupt,
    /// Loại object/thao tác chưa hỗ trợ (vd. `Retype(Untyped)` — K3b KT-58).
    NotSupported,
    /// **KT-417d** — thiếu bảng trang ở mức cần thiết (mã ABI 12 `MissingPageTable`):
    /// `PageTable.Unmap` trên bảng chưa cài đúng mức lá của `va`.
    MissingPageTable,
    /// **KT-417d** — bảng/đối tượng đã thuộc chủ khác (mã ABI 14 `Busy`): `PageTable.Map` với
    /// bảng đã cài trong VSpace khác.
    Busy,
}

impl ObjError {
    /// Mã lỗi ABI (`spec/abi.toml` `[error]`) tương ứng — `None` cho lỗi **nội bộ** không có mã
    /// ABI (`NoSlots`/`Corrupt`). KT-56 dùng để chứng minh `WxViolation` đi đúng mã **4** qua
    /// đường công khai (không phải chuỗi tự khai).
    pub const fn abi_code(self) -> Option<u16> {
        match self {
            ObjError::InvalidCapability => Some(1),
            ObjError::WrongObjectType => Some(2),
            ObjError::InsufficientRights => Some(3),
            ObjError::WxViolation => Some(4),
            ObjError::InvalidArgument => Some(5),
            ObjError::Alignment => Some(6),
            ObjError::NotEnoughMemory => Some(9),
            ObjError::AlreadyMapped => Some(10),
            ObjError::NotMapped => Some(11),
            ObjError::MissingPageTable => Some(12),
            ObjError::HasChildren => Some(13),
            ObjError::Busy => Some(14),
            ObjError::NotSupported => Some(18),
            ObjError::RangeError => Some(19),
            ObjError::NoSlots | ObjError::Corrupt => None,
        }
    }

    /// **F1 (review W8a)** — mã ABI **toàn phần** mà cầu `SyscallEnv::invoke` phải trả U-mode
    /// (`vifast-plat-riscv64/src/user/mem.rs`), dùng thay cho
    /// `abi_code().unwrap_or(InvalidArgument.id())`.
    ///
    /// `abi_code()` cố ý trả `None` cho hai lỗi **nội bộ** (không có mã trong `spec/abi.toml`
    /// `[error]`), nhưng qua cầu invoke, `None` từng bị `unwrap_or(5)` biến thành
    /// `InvalidArgument` — "tham số sai" cho lỗi **hết tài nguyên** / **dữ liệu hỏng** — và mã 5
    /// lại nằm trong `errors` của `PageTable.Map` nên máy kiểm ABI coi là hợp lệ. Ánh xạ tường
    /// minh, chọn theo **nghĩa của mã có tên** trong 19 mã `[error]`:
    ///
    /// - `NoSlots` (*bảng tĩnh hết slot* object/mapping/flush) ⇒ `NotEnoughMemory` **9** — ABI
    ///   không có mã riêng cho "hết slot bảng tĩnh"; đây đúng là **hết tài nguyên**, cùng mã mà
    ///   `Frame.Map` dùng khi Untyped hết chỗ.
    /// - `Corrupt` (*PTE/arena hỏng*) ⇒ `NotSupported` **18** — không phải lỗi tham số, cũng
    ///   không phải lỗi chỉ số ngoài dải (`RangeError` 19), nên 18 là mã có tên gần nghĩa nhất.
    ///
    /// Mọi biến thể còn lại **giữ nguyên** `abi_code()`; lỗi nội bộ còn lại (`Corrupt`, và bất kỳ
    /// biến thể `None` thêm sau này) ⇒ `NotSupported` 18 — **không có** nhánh dự phòng nào trả
    /// **5**, nên lỗi nội bộ **không thể** tái diễn F1 dưới mã `InvalidArgument`.
    pub const fn to_abi_code_for_invoke(self) -> u16 {
        match self {
            // Hết slot bảng tĩnh (object/mapping/flush) = hết tài nguyên ⇒ 9.
            ObjError::NoSlots => crate::KError::NotEnoughMemory.id(),
            // Có mã ABI ⇒ giữ nguyên; `None` = lỗi nội bộ (PTE/arena hỏng…) ⇒ 18, **không** 5.
            other => match other.abi_code() {
                Some(code) => code,
                None => crate::KError::NotSupported.id(),
            },
        }
    }

    /// Tên ổn định cho log/kiểm thử (trùng `spec/abi.toml` khi có).
    pub const fn code_name(self) -> &'static str {
        match self {
            ObjError::InvalidCapability => "InvalidCapability",
            ObjError::WrongObjectType => "WrongObjectType",
            ObjError::InsufficientRights => "InsufficientRights",
            ObjError::InvalidArgument => "InvalidArgument",
            ObjError::NotEnoughMemory => "NotEnoughMemory",
            ObjError::Alignment => "Alignment",
            ObjError::AlreadyMapped => "AlreadyMapped",
            ObjError::NotMapped => "NotMapped",
            ObjError::MissingPageTable => "MissingPageTable",
            ObjError::HasChildren => "HasChildren",
            ObjError::Busy => "Busy",
            ObjError::WxViolation => "WxViolation",
            ObjError::RangeError => "RangeError",
            ObjError::NoSlots => "NoSlots",
            ObjError::Corrupt => "Corrupt",
            ObjError::NotSupported => "NotSupported",
        }
    }
}

/// Cờ của một mapping (không phải bit PTE; `device` là **chính sách** vì Sv39 không có bit
/// Device — MMIO chỉ khác leaf thường ở chỗ cấm `X`; K3 dùng `A|D` cho mọi leaf để trap không
/// phải xử lý fault phụ).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MapFlags {
    /// Có quyền đọc (`R`) — bắt buộc với mọi leaf Sv39.
    pub read: bool,
    /// Có quyền ghi (`W`).
    pub write: bool,
    /// Có quyền thực thi (`X`).
    pub exec: bool,
    /// Leaf dành cho U-mode (`U`) — KT-53 mới chạy thật; KT-52 kiểm bit + tự thử qua SUM.
    pub user: bool,
    /// MMIO/Device: cấm `X` (D2-67).
    pub device: bool,
}

impl MapFlags {
    /// `R` + `W`, **NX** (dữ liệu thường).
    pub const RW_NX: Self = Self {
        read: true,
        write: true,
        exec: false,
        user: false,
        device: false,
    };
    /// `R` + `X` (mã kernel).
    pub const RX: Self = Self {
        read: true,
        write: false,
        exec: true,
        user: false,
        device: false,
    };
    /// `R` + `W` + `U`, **NX** (leaf user đầu tiên).
    pub const RW_NX_USER: Self = Self {
        read: true,
        write: true,
        exec: false,
        user: true,
        device: false,
    };
    /// `R` + `X` + `U` (mã user; KT-53 dùng).
    pub const RX_USER: Self = Self {
        read: true,
        write: false,
        exec: true,
        user: true,
        device: false,
    };
    /// `R` + `W` **Device**, NX.
    pub const DEVICE_RW: Self = Self {
        read: true,
        write: true,
        exec: false,
        user: false,
        device: true,
    };
    /// `R` + `X` + **Device** — ca `Device+EXEC` phải bị `WxViolation` (D2-67).
    pub const DEVICE_RX: Self = Self {
        read: true,
        write: false,
        exec: true,
        user: false,
        device: true,
    };

    /// Leaf hợp lệ: ít nhất một quyền và `W ⇒ R` (Sv39 dành `W=1,R=0`).
    pub const fn is_valid(self) -> bool {
        (self.read || self.write || self.exec) && !(self.write && !self.read)
    }

    /// Bit PTE (không có bit Device — chính sách ở [`MapFlags::device`]).
    pub const fn bits(self) -> u64 {
        let mut bits = PTE_VALID | PTE_ACCESSED | PTE_DIRTY;
        if self.read {
            bits |= PTE_READ;
        }
        if self.write {
            bits |= PTE_WRITE;
        }
        if self.exec {
            bits |= PTE_EXEC;
        }
        if self.user {
            bits |= PTE_USER;
        }
        bits
    }

    /// Cờ khớp đúng `R|W|X|U` của PTE thô.
    pub fn matches_pte(self, raw: u64) -> bool {
        let mask = PTE_READ | PTE_WRITE | PTE_EXEC | PTE_USER;
        (self.bits() & mask) == (raw & mask)
    }
}

/// Một yêu cầu xả TLB do object layer sinh ra; arch (hoặc test host) thực thi bằng `sfence.vma`
/// theo `(asid, va)`/`(asid)`/`(*)` — KT-51 §14.2. Không tự gọi asm ở crate platform-common.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FlushRequest {
    /// `sfence.vma va, asid` — một VA (map/unmap/protect).
    Page {
        /// ASID nhãn của VSpace.
        asid: u16,
        /// VA vừa đổi PTE.
        va: u64,
    },
    /// `sfence.vma zero, asid` — teardown VSpace.
    Asid {
        /// ASID cần xả toàn bộ.
        asid: u16,
    },
    /// `sfence.vma` — mọi ASID.
    All,
}

/// **`KT-420c` (`D2-269` Q2)** — bố cục **ảnh user** của một arch, đủ để core nạp ELF cho
/// `Tcb.Exec` **mà không phải biết arch nào** (AGENTS §4.8: cấm `cfg` theo arch) và **không** chép
/// hằng của arch vào core.
///
/// Vì sao core cần: `Tcb.Exec` chạy **trong** `Machine` (một cây Cap/MDB, `D2-268`) nên phần
/// *cấp Frame + map* thuộc core; nhưng `vifast_elf::parse_metadata` đòi `e_machine` + cửa sổ
/// user, còn stack/IPC buffer là bố cục **của arch**. Arch khai **một** giá trị (hằng `const`
/// trong `arch_vm.rs`), core đọc qua [`ArchVmOps::user_image`] — một nguồn sự thật, không lệch.
///
/// `None` ⇔ arch chưa có bố cục user (aarch64/x86_64 hôm nay, host test) ⇒ `Tcb.Exec` trả
/// `NotSupported` **18** (fail-closed, cùng tiền lệ `tcb_vspace`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UserImageLayout {
    /// `e_machine` hợp lệ của ELF (`vifast_elf::parse*`) — riscv64: `243` (`EM_RISCV`).
    pub elf_machine: u16,
    /// Đáy cửa sổ user (VA) — `vifast_elf` từ chối segment ngoài `[user_base, user_top)`.
    pub user_base: u64,
    /// Đỉnh cửa sổ user (VA, không thuộc cửa sổ).
    pub user_top: u64,
    /// Đỉnh stack user (SP khởi tạo của ảnh).
    pub stack_top: u64,
    /// Số byte stack user (bội số 4096; trang ngay dưới là **guard** không map).
    pub stack_bytes: u64,
    /// VA trang **IPC buffer** (cùng `[ipc_buffer]` của `spec/abi.toml`) — map `R|W|U|NX`, zero.
    pub ipc_buffer_va: u64,
}

/// Truy cập bộ nhớ vật lý — phần `unsafe`/MMIO nằm ở arch (D2-17). Trả `None`/`false` thay vì
/// panic để lỗi PTE trở thành [`ObjError::Corrupt`] (không bao giờ đọc rác).
pub trait PhysMem {
    /// Đọc 8 B tại `pa`; `None` nếu `pa` không truy cập được.
    fn read_u64(&self, pa: u64) -> Option<u64>;
    /// Ghi 8 B tại `pa`; `false` nếu không ghi được.
    fn write_u64(&mut self, pa: u64, value: u64) -> bool;
}

/// **KT-417e (`D2-264`)** — **toàn bộ** phần "chạm phần cứng" mà động cơ VM cần, gói thành
/// **một** cửa cho arch: PTE (đọc/ghi), xả TLB và physmap. Core **không** biết asm/physmap —
/// nhờ vậy giữ `#![forbid(unsafe_code)]` (D2-17).
///
/// - Arch cài: `impl ArchVmOps for PhysmapMem` ở `plat-riscv64/src/arch_vm.rs` (`sfence.vma` +
///   `physmap_alias`); host test cài `Ram` (đếm flush, `pte_store` bơm lỗi được).
/// - [`PhysMem`] là **supertrait**: `impl PhysMem for PhysmapMem` của `obj.rs` (KT-52) **không**
///   phải sửa — `arch_vm.rs` chỉ bổ sung phần thi hành (`flush`/`physmap`/PTE).
///
/// `Machine` chỉ giữ **một** trường `arch: A`; mọi truy cập PTE/PA đi qua đây (0 `unsafe` ở core).
pub trait ArchVmOps: PhysMem {
    /// Đọc PTE thứ `index` của bảng tại `table_pa`; `None` nếu ngoài biên hoặc không đọc được.
    fn pte_load(&self, table_pa: u64, index: usize) -> Option<u64>;
    /// Ghi PTE thứ `index`; `false` nếu ngoài biên hoặc không ghi được (caller trả `Corrupt`).
    fn pte_store(&mut self, table_pa: u64, index: usize, value: u64) -> bool;
    /// Thi hành **một** yêu cầu xả TLB (arch: `sfence.vma`; host: ghi log).
    fn flush(&mut self, req: FlushRequest);
    /// Alias truy cập được cho PA `pa` (`None` = ngoài cửa sổ physmap của arch; host: chính PA).
    fn physmap(&self, pa: u64) -> Option<u64>;

    /// **`KT-420c` (`D2-269` Q2)** — bố cục ảnh user của arch (xem [`UserImageLayout`]).
    ///
    /// Mặc định `None` = arch **chưa** có bố cục user ⇒ `Tcb.Exec` trả `NotSupported` **18**,
    /// fail-closed; mọi `impl ArchVmOps` cũ (host test, `vifast-sim`, a64/x64) **không phải
    /// sửa** và giữ nguyên hành vi. riscv64 override bằng hằng `const` của chính nó
    /// (`plat-riscv64/src/arch_vm.rs`) — core không chép hằng arch.
    fn user_image(&self) -> Option<UserImageLayout> {
        None
    }

    /// **`KT-419g` F2** — **hook IOMMU của nền tảng** cho **teardown** (`revoke`/`delete`/
    /// `vm_reset_untyped`): cùng nguồn [`crate::syscall::SyscallEnv::iommu`] (một backend
    /// `'static` của nền tảng), mở thêm cho đường teardown vì teardown **không** có `env` trong
    /// tay (chỉ có `arch`).
    ///
    /// `None` (mặc định) ⇔ không có IOMMU/đường mô hình ⇒ core chỉ dọn bảng (hành vi cũ, 0
    /// thay đổi với mọi `impl ArchVmOps` cũ). Có hook ⇒ [`crate::core_io::io_teardown_hw`] gọi
    /// `unmap(size_bits)` → `detach` **trước** khi xoá bảng/trả PA (`D2-275` §2).
    ///
    /// Bất biến mượn: hook chỉ được lấy trong **một** nhánh (teardown **hoặc** invocation), không
    /// cùng lúc với `SyscallEnv::iommu()` (cùng `&'static mut` của nền tảng).
    fn iommu(&mut self) -> Option<&mut dyn crate::core_io::IommuOps> {
        None
    }
}

// ---------------------------------------------------------------------------------------------
// `KT-417j` — uỷ nhiệm cho `&mut dyn ArchVmOps` (Bẫy #4 của `D2-268` mục 2)
// ---------------------------------------------------------------------------------------------

/// **`KT-417j`** — [`PhysMem`] cho **tham chiếu động** [`ArchVmOps`].
///
/// [`SyscallEnv::arch_vm`](crate::syscall::SyscallEnv::arch_vm) trả
/// `Option<&mut dyn ArchVmOps>` (một method của trait, xem `D2-267` mục 3). Động cơ VM lại nhận
/// `arch: &mut impl ArchVmOps` (`A: Sized` ngầm định), nên **không** truyền thẳng `&mut dyn` vào
/// được. Cặp impl uỷ nhiệm dưới đây làm `&mut dyn ArchVmOps` trở thành **một** `A` hợp lệ:
///
/// ```text
/// let arch: &mut dyn ArchVmOps = env.arch_vm().ok_or(..)?;
/// m.vm_map(&mut arch, vspace, va, frame, flags)?;   // A = &mut dyn ArchVmOps
/// ```
///
/// Không thêm trạng thái, không cấp phát, **0 `unsafe`**: mọi method chỉ gọi lại đúng method của
/// trait trên giá trị bên trong (`(**self)`), nên `dyn` vẫn đi qua vtable của arch **thật**
/// (`PhysmapMem` ở riscv64, `Ram` ở test host) — không có đệ quy, không có bảng thứ hai.
impl PhysMem for &mut dyn ArchVmOps {
    fn read_u64(&self, pa: u64) -> Option<u64> {
        (**self).read_u64(pa)
    }

    fn write_u64(&mut self, pa: u64, value: u64) -> bool {
        (**self).write_u64(pa, value)
    }
}

/// **`KT-417j`** — [`ArchVmOps`] cho **tham chiếu động** (uỷ nhiệm đủ **bốn** method còn lại;
/// lý do y hệt [`PhysMem for &mut dyn ArchVmOps`]).
impl ArchVmOps for &mut dyn ArchVmOps {
    fn pte_load(&self, table_pa: u64, index: usize) -> Option<u64> {
        (**self).pte_load(table_pa, index)
    }

    fn pte_store(&mut self, table_pa: u64, index: usize, value: u64) -> bool {
        (**self).pte_store(table_pa, index, value)
    }

    fn flush(&mut self, req: FlushRequest) {
        (**self).flush(req);
    }

    fn physmap(&self, pa: u64) -> Option<u64> {
        (**self).physmap(pa)
    }

    /// **`KT-420c`** — uỷ nhiệm **nguyên vẹn** (method **thứ năm**): thiếu dòng này, mọi lời gọi
    /// qua `&mut dyn ArchVmOps` (đường `SyscallEnv::arch_vm`) thấy `None` **giả** ⇒ `Tcb.Exec`
    /// trả `NotSupported` 18 sai dù arch thật có bố cục ảnh user (bẫy đã bắt được ở test host
    /// `invoke_exec_tests::exec_nap_anh_va_tra_entry`).
    fn user_image(&self) -> Option<UserImageLayout> {
        (**self).user_image()
    }

    /// **`KT-419g` F2** — uỷ nhiệm **nguyên vẹn** hook IOMMU teardown: đường syscall truyền
    /// `&mut dyn ArchVmOps` (qua `SyscallEnv::arch_vm`) xuống `revoke_*`; thiếu dòng này thì hook
    /// của nền tảng **mất** sau một lớp `dyn` ⇒ `detach` không bao giờ chạy (F2 tái sinh âm thầm).
    fn iommu(&mut self) -> Option<&mut dyn crate::core_io::IommuOps> {
        (**self).iommu()
    }
}

/// Ảnh chụp thống kê của object layer (in TAP; không cấp phát).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ObjCounts {
    /// Object sống (mọi loại).
    pub objects: usize,
    /// Cap sống.
    pub caps: usize,
    /// Untyped (boot).
    pub untypeds: usize,
    /// PageTable sống (kể cả root/bảng nội bộ của VSpace).
    pub page_tables: usize,
    /// Frame sống.
    pub frames: usize,
    /// VSpace sống.
    pub vspaces: usize,
    /// Mapping sống.
    pub mappings: usize,
}

/// Thống kê byte/PA của **một** Untyped — nguồn cho TAP "untyped byte invariant".
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct UntypedStats {
    /// Cỡ arena (byte).
    pub capacity: usize,
    /// Tổng `len` object sống tiêu byte arena (không gồm Frame).
    pub used: usize,
    /// `capacity - used` — byte còn tự do (gồm hole + đuôi).
    pub free: usize,
    /// Số hole arena (byte đệm căn lề cũng là hole).
    pub holes: usize,
    /// Watermark arena (byte đã bump).
    pub watermark: usize,
    /// Frame PA đã dùng trong cửa sổ (byte).
    pub pa_used: u64,
    /// Số Frame sống của Untyped này.
    pub frames: usize,
    /// Số object sống khác Frame.
    pub objects: usize,
}

/// Ảnh chụp **cửa sổ PA** của một Untyped (KT-67) — view của allocator Frame dùng chung
/// ([`vifast_alloc::FrameArena`]) cho cầu nối D2-83 và memsrv.
///
/// Không phải allocator thứ hai: mọi trường đọc thẳng từ trạng thái mà `check_objmem` soát.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FrameBudget {
    /// Đáy cửa sổ PA (nhãn).
    pub base: u64,
    /// Cỡ cửa sổ (byte).
    pub capacity: u64,
    /// Watermark (byte đã chạm).
    pub used: u64,
    /// Tổng byte hole.
    pub hole_bytes: u64,
    /// Byte cấp lại được (`capacity - Σ Frame sống`).
    pub free_bytes: u64,
    /// Số hole.
    pub holes: u8,
    /// Frame 4 KiB đang sống.
    pub live_4k: u16,
    /// Frame 2 MiB đang sống.
    pub live_2m: u16,
    /// Frame 1 GiB đang sống.
    pub live_1g: u16,
    /// Số lần cấp thành công.
    pub allocs: u32,
    /// Số lần trả thành công.
    pub frees: u32,
}

/// Kết quả đi PTE phần mềm trên root của một VSpace.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct WalkInfo {
    /// Entry hợp lệ.
    pub valid: bool,
    /// Entry là leaf (có `R|W|X`).
    pub leaf: bool,
    /// Cấp dừng (0/1/2; invalid ở cấp này).
    pub level: u8,
    /// PA đáy leaf (0 nếu invalid/non-leaf).
    pub phys: u64,
    /// Bit thô của entry dừng.
    pub raw: u64,
}

/// Ảnh chụp của [`Machine::check_objmem`]: mọi checker ĐẠT (nếu lỗi thì trả `Err` trước đó).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ObjStats {
    /// Số object/cap/... (xem [`ObjCounts`]).
    pub counts: ObjCounts,
    /// `Σ capacity` arena của mọi Untyped.
    pub bytes_cap: usize,
    /// `Σ used` của mọi Untyped.
    pub bytes_used: usize,
    /// `Σ free` của mọi Untyped.
    pub bytes_free: usize,
    /// Số mapping đã đi lại + đối chiếu PTE.
    pub walked: usize,
    /// Object sống không có cap/cụm nội bộ hợp lệ (phải 0).
    pub orphans: usize,
}

/// Căn `value` lên bội số `align` (u32, luỹ thừa 2); `None` nếu tràn.
fn align_up_u32(value: u32, align: u32) -> Option<u32> {
    if align == 0 || !align.is_power_of_two() {
        return None;
    }
    value.checked_add(align - 1).map(|v| v & !(align - 1))
}
