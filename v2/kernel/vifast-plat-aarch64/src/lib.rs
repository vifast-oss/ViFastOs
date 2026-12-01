// SPDX-License-Identifier: MIT OR Apache-2.0
//! `vifast-plat-aarch64` — platform AArch64 phần **host-testable** (KT-160 / KT-167).
//!
//! K4' là milestone lớn; đêm 2026-11-19 mở **hai bước** có tiêu chí đo được:
//!
//! - **Bước 1** (KT-160 / D2-147):
//!   - [`format`]: định dạng **AArch64 VMSA 4 KiB granule, 4 mức, 39-bit VA canonical, 48-bit
//!     PA** — descriptor 64-bit với `V`, `AP[2:1]`, `AF`, `UXN/PXN`, `SH[1:0]`, `AttrIndx`
//!     (MAIR), `nG`; `impl PageTableFormat for Aarch64` (trait **dùng chung** ở `vifast-pte`
//!     từ KT-164);
//!   - [`mmu`]: `Mmu` **thuần dữ liệu** ([`PageTable`]) — map/unmap/translate/walk/destroy
//!     trên nguồn frame trừu tượng ([`TableMemory`]), **không** asm, **không** `unsafe`.
//! - **Bước 2** (KT-167):
//!   - [`sysreg`]: encoding **thuần dữ liệu** của `TCR_EL1`, `MAIR_EL1`, `SCTLR_EL1`,
//!     `TTBR0_EL1`/`TTBR1_EL1`, `VBAR_EL1`, `ESR_EL1`, `FAR_EL1`, `ELR_EL1`, `SPSR_EL1`,
//!     `DAIF` + builder const (`Tcr`, `Mair`, `Sctlr`, `Ttbr`, `Vbar`, `Esr`, `Spsr`, `Daif`);
//!   - [`tlb`]: mã thao tác `TLBI` (`vmalle1`, `vae1`, `aside1`, `vmalle1is`, `vae1is`,
//!     `aside1is`) dạng hằng encoding host-testable + hàm asm;
//!   - [`barrier`]: `dsb ish`, `dmb ish`, `isb` (asm) + encoding host-testable;
//!   - [`asm`]: `msr`/`mrs` thanh ghi hệ thống + `TLBI`/barrier thật — **mô-đun duy nhất** có
//!     `unsafe` (D2-17), có **stub host panic** để `cargo test` trên host vẫn chạy.
//!
//! # Crate này **không** làm gì (bước 3 của K4')
//!
//! Không boot aarch64, không linker script, không QEMU, không dựng `VSpace` thật, không tuyên bố
//! K4' đạt — D2-147. Bước 2 chỉ chốt **encoding + asm nguyên thủy**; việc nối `TTBR*`/`TCR`/`MAIR`
//! vào một đường boot là bước 3.
//!
//! # Vì sao `no_std` + `deny(unsafe_code)` (không còn `forbid`)
//!
//! Phần **dữ liệu** ([`format`], [`mmu`], [`sysreg`], [`tlb`], [`barrier`]) vẫn **không** có
//! `unsafe` nào. `asm` là ngoại lệ duy nhất: `asm!` buộc phải nằm trong `unsafe`, và D2-17 cho
//! phép `unsafe` trong `kernel/vifast-plat-*`. Vì `forbid` **không thể** bị `allow` ở module con,
//! gốc crate đổi sang `deny` và **chỉ** [`asm`] `#![allow(unsafe_code)]` — mọi module khác vẫn
//! bị `deny` chặn. Đây là điều kiện của KT-167, không phải nới luật: `unsafe` vẫn nằm trong danh
//! sách đóng D2-17.
//!
//! ```text
//! cargo test --manifest-path v2/kernel/Cargo.toml -p vifast-plat-aarch64
//! cargo build --manifest-path v2/kernel/Cargo.toml -p vifast-plat-aarch64 --target aarch64-unknown-none
//! ```

#![no_std]
#![deny(unsafe_code)]

pub mod asm;
pub mod barrier;
pub mod boot_mmu;
pub mod bootinfo;
pub mod bootmem;
/// **KT-277** (K4' bước 3): cache maintenance trước/sau DMA — `dc civac`/`dc ivac` + barrier,
/// encoding host-testable, cỡ dòng lấy từ `CTR_EL0`.
pub mod cache;
/// **KT-338b** — cầu nối `vifast-core::Machine` vào ảnh aarch64 (D2-233/D2-244): `static` trong
/// `.bss`, bọc [`irq_lock::IrqMcsLock`] (tắt `DAIF.I` khi giữ khoá). Chỉ ảnh **kiểm** bật feature
/// `core` (trần `.data+.bss` sản phẩm aarch64 là 65.536 B < `size_of::<Machine>()`).
#[cfg(feature = "core")]
pub mod core_bridge;
pub mod fault;
pub mod format;
pub mod gic;
pub mod image;
/// **KT-338c** (D2-244 tầng 1) — hộp thư IPI bitmask dùng chung: `SGI` là chuông, `IpiMailbox` là kind.
pub mod ipi;
/// **`KT-419c`** — cầu GICv3 SPI ⇄ core `IrqTable`: bật/mask SPI thật, pending per-hart, drain
/// ngoài handler (0 `with_machine` trong ngắt — D2-238).
pub mod irq;
/// **KT-338b** — khoá MCS bọc lưu/tắt `DAIF.I` (D2-245): tài nguyên đụng ngắt (ở đây:
/// `core_bridge::LOCKED`) **bắt buộc** tắt ngắt trong vùng găng, nếu không handler IRQ sẽ tự
/// deadlock trên khoá của chính hart (bẫy D2-238).
pub mod irq_lock;
/// **KT-339** — transcript kernel-side của pha shell (chỉ ảnh `ktest`; xem [`k5cap`]).
#[cfg(feature = "ktest")]
pub mod k5cap;
pub mod mmu;
/// **KT-273** (K4' bước 3): PCIe **ECAM** trên QEMU `virt` aarch64 — quét bus/device/function,
/// đọc vendor/device/class/revision + BAR + capability list, **gán BAR** trong cửa sổ MMIO.
pub mod pci;
pub mod pl011;
pub mod resources;
pub mod shootdown;
pub mod smp;
pub mod split_mmu;
/// **KT-338b** — `SyscallEnv` của aarch64 (D2-83): `DebugPutStr` đọc ba trang user đã đăng ký,
/// IPC buffer header/MR4..MR63, `Tcb.Resume`, `Tcb.Configure(vspace?)` → `VspaceOutcome`.
#[cfg(feature = "core")]
pub mod syscall_env;
pub mod sysreg;
/// **KT-289** (K4' bước 3, N1 phần 2 trên aarch64): **TCP client** — máy trạng thái ở
/// `vifast_net::tcp` (không viết lại), tệp này chỉ còn chính sách dựng/gửi/chờ segment + retransmit
/// có hạn (3 s/bước, ≤ 3 lần).
pub mod tcp;
pub mod tlb;
/// **KT-406** — UART RX **IRQ thật**: `PL011 → GIC SPI 33 → ring KT-69 → shell`. `unsafe` của
/// đường MMIO/ring nằm ở [`asm`]/[`pl011`] (D2-17); tệp này là logic + bộ đếm + adapter `Mem`.
pub mod uart_rx;
pub mod umode;
/// **KT-339** — nạp ELF U-mode (procsrv/shell) vào `VSpace` thật + đăng ký dải user cho hook
/// đọc bộ nhớ user (`syscall_env`). `unsafe` của đường nạp chỉ nằm ở [`asm`] (D2-17).
pub mod userload;
pub mod vector;
/// **KT-273**: driver **virtio-blk** (virtio-pci modern) — virtqueue trong một trang DMA, request
/// `IN`/`OUT`/`FLUSH`, poll `used` có trần `CNTPCT_EL0`.
pub mod virtio_blk;
/// **KT-279** (K4' bước 3, D1 phần 4 trên aarch64): driver **virtio-gpu 2D** (virtio-pci
/// modern) — một queue `controlq`, `RESOURCE_CREATE_2D`/`ATTACH_BACKING`/`SET_SCANOUT`/
/// `TRANSFER_TO_HOST_2D`/`RESOURCE_FLUSH`, framebuffer **300 trang ngoài ảnh** (không vào
/// `.data+.bss`), cache maintenance trước/sau DMA.
pub mod virtio_gpu;
/// **KT-283** (K4' bước 3, D1 phần 3 trên aarch64): driver **virtio-input** (bàn phím,
/// virtio-pci modern) — hai queue `event`/`status`, `virtio_input_event` 8 byte, poll `used` có
/// trần `CNTPCT_EL0`, cache maintenance trước/sau DMA; bảng chuyển mã là của
/// `vifast_virtio::input` (**không** viết lại).
pub mod virtio_input;
/// **KT-275** (K4' bước 3, D1 trên aarch64): driver **virtio-net** (virtio-pci modern) — hai
/// queue `rx`/`tx`, MAC thật từ `virtio_net_config`, DHCP client + ARP + ICMP echo trên
/// `vifast-net` (codec thuần, không viết lại).
pub mod virtio_net;
pub mod vspace;
/// **KT-277** (K4' bước 3): **W^X toàn ảnh** — tách `.text` RX / `.data` RW theo symbol linker,
/// trang guard của stack per-hart **không map**, một định nghĩa cho cả bảng boot lẫn `VSpace`.
pub mod wx;

/// Dừng máy **sạch** (KT-247): `PSCI SYSTEM_OFF` qua `hvc #0`, dự phòng `wfi` vô hạn.
///
/// QEMU `virt` với `-kernel` đặt PSCI conduit = HVC (khách ở EL1) ⇒ `SYSTEM_OFF` làm QEMU
/// thoát mã 0. Nếu lệnh không tắt được (môi trường không có PSCI), hàm **không** im lặng: nó
/// chuyển sang [`asm::wfi_forever`] — runner phân biệt bằng marker đã in trước đó.
///
/// `code` chỉ để phân loại trong log (giống riscv64: PSCI không mang mã thoát).
pub fn debug_halt(_code: usize) -> ! {
    asm::psci_system_off();
    asm::wfi_forever()
}

/// `Walk` chẩn đoán phải ghi được mọi mức của format AArch64 — kiểm lúc biên dịch.
const _: () = assert!(mmu::MAX_LEVELS >= format::AARCH64_LEVELS);

pub use boot_mmu::{
    apply_step, enable_mmu, level1_base, map_identity, mmu_is_on, sctlr_for_mmu_on, start_level,
    ttbr0_base, ttbr1_base, MmuStep, MMU_ENABLE_SEQUENCE,
};
pub use bootmem::{
    alloc_boot_frame, arena_base, boot_ram_bytes, publish_arena, shared_boot_memory,
    shared_boot_memory_at, BootMemory, SharedBootMemory, BOOT_ARENA_FRAMES, BOOT_ARENA_WORDS,
    BOOT_DMA_FRAMES, BOOT_RAM_BYTES,
};
pub use cache::{
    apply_complete, apply_handoff, cache_line_bytes, clean_invalidate_lines, current_line_bytes,
    dc_encoding, for_each_line, invalidate_line, invalidate_lines, line_count, CompleteStep,
    HandoffStep, COMPLETE_SEQUENCE, CTR_DMINLINE_MASK, CTR_DMINLINE_SHIFT, DC_CIVAC, DC_CVAC,
    DC_CVAU, DC_IVAC, DC_SYS_BASE_OP1_0, DC_SYS_BASE_OP1_3, DEFAULT_CACHE_LINE, HANDOFF_SEQUENCE,
    IC_IVAU,
};
pub use fault::{
    classify_esr, Abort, Access, EC_DATA_ABORT_LOWER_EL, EC_DATA_ABORT_SAME_EL,
    EC_INSTRUCTION_ABORT_LOWER_EL, EC_INSTRUCTION_ABORT_SAME_EL, ISS_WNR,
};
pub use format::{
    is_canonical_bits, mair_byte, mair_index, Aarch64, Descriptor, MemAttr, PageTableFormat, Perms,
    Shareability, AARCH64_ENTRIES, AARCH64_INDEX_BITS, AARCH64_LEVELS, AARCH64_MAX_VA_BITS,
    AARCH64_PAGE_BITS, AARCH64_PAGE_BYTES, AARCH64_PA_BITS, AARCH64_VA_BITS, DESC_ADDR_MASK,
    DESC_ADDR_SHIFT, DESC_AF, DESC_AP_RO, DESC_AP_USER, DESC_ATTR_SHIFT, DESC_NG, DESC_NS,
    DESC_PXN, DESC_SH_SHIFT, DESC_TABLE_OR_PAGE, DESC_UXN, DESC_VALID, MAIR_DEVICE_NGNRNE,
    MAIR_EL1, MAIR_NORMAL_WB_RW_ALLOC,
};
pub use image::{
    fnv1a64, fnv1a64_update, image_digest, report_image_digest, FNV_OFFSET, FNV_PRIME,
};
pub use mmu::{
    MapError, Mmu, PageTable, TableMemory, Translation, Walk, WalkOutcome, WalkStep, MAX_LEVELS,
};
pub use pci::{
    bar_assign_base, bar_kind_name, ecam_pa, ecam_va, Ecam, EcamProbe, PciFail, PciReport,
    BAR_ASSIGN_BASE, BAR_ASSIGN_BYTES, ECAM_BASE, ECAM_MAP_BYTES, PCI_MMIO_WINDOW_BASE,
    PCI_MMIO_WINDOW_BYTES, RESERVED_RANGES, SCAN_BUSES, SCAN_DEVICES, SCAN_FUNCTIONS,
};
pub use shootdown::{
    collect_acks, AckCounter, Shootdown, Step, Targets, ACK_WAIT_LIMIT, LOCAL_SEQUENCE,
    REMOTE_SEQUENCE,
};
pub use split_mmu::{
    half_of, high_alias_va, map_high_alias, map_high_alias_from, map_physmap, physmap_va, Half,
    SplitMmu, HIGH_HALF_BASE, KERNEL_HIGH_BASE, PHYSMAP_BASE,
};
pub use sysreg::{
    Daif, ElrEl1, Esr, ExceptionClass, FarEl1, Granule, Ips, Mair, Sctlr, Spsr, SpsrMode, Tcr,
    TcrCache, Ttbr, Vbar, MAIR_ATTR_DEVICE_NGNRE, MAIR_ATTR_DEVICE_NGNRNE, MAIR_ATTR_NORMAL_NC,
    MAIR_ATTR_NORMAL_WB, MAIR_ATTR_NORMAL_WT, MAIR_EL1_KERNEL, MAIR_SLOTS, MAIR_SLOT_MASK,
    MAIR_SLOT_SHIFT, SCTLR_A, SCTLR_ATA, SCTLR_BT0, SCTLR_BT1, SCTLR_C, SCTLR_CP15BEN, SCTLR_DSSBS,
    SCTLR_DZE, SCTLR_E0E, SCTLR_EE, SCTLR_EIS, SCTLR_ENALS, SCTLR_ENAS0, SCTLR_ENASR, SCTLR_ENDA,
    SCTLR_ENDB, SCTLR_ENIA, SCTLR_ENIB, SCTLR_ENTP2, SCTLR_EOS, SCTLR_EPAN, SCTLR_I, SCTLR_IESB,
    SCTLR_ITD, SCTLR_ITFSB, SCTLR_LSMAOE, SCTLR_M, SCTLR_NTLSMD, SCTLR_NTWE, SCTLR_NTWI, SCTLR_SA,
    SCTLR_SA0, SCTLR_SED, SCTLR_SPAN, SCTLR_TSCXT, SCTLR_UCI, SCTLR_UCT, SCTLR_UMA, SCTLR_WXN,
    SPSR_C, SPSR_M_MASK, SPSR_M_SHIFT, SPSR_N, SPSR_V, SPSR_Z, TCR_A1, TCR_A1_SHIFT, TCR_AS,
    TCR_AS_SHIFT, TCR_EL1_KERNEL, TCR_EPD0, TCR_EPD0_SHIFT, TCR_EPD1, TCR_EPD1_SHIFT, TCR_IPS_MASK,
    TCR_IPS_SHIFT, TCR_IRGN0_MASK, TCR_IRGN0_SHIFT, TCR_IRGN1_MASK, TCR_IRGN1_SHIFT,
    TCR_ORGN0_MASK, TCR_ORGN0_SHIFT, TCR_ORGN1_MASK, TCR_ORGN1_SHIFT, TCR_SH0_MASK, TCR_SH0_SHIFT,
    TCR_SH1_MASK, TCR_SH1_SHIFT, TCR_T0SZ_MASK, TCR_T0SZ_SHIFT, TCR_T1SZ_MASK, TCR_T1SZ_SHIFT,
    TCR_TBI0, TCR_TBI0_SHIFT, TCR_TBI1, TCR_TBI1_SHIFT, TCR_TG0_MASK, TCR_TG0_SHIFT, TCR_TG1_MASK,
    TCR_TG1_SHIFT, TTBR_ASID_MASK, TTBR_ASID_SHIFT, TTBR_BADDR_MASK, TTBR_BADDR_SHIFT, TTBR_CNP,
    VBAR_BASE_MASK, VBAR_BASE_SHIFT,
};
pub use tlb::{
    tlbi_encoding, tlbi_va_arg, TLBI_ASIDE1, TLBI_ASIDE1IS, TLBI_SYS_BASE, TLBI_VAE1, TLBI_VAE1IS,
    TLBI_VMALLE1, TLBI_VMALLE1IS,
};
pub use umode::{
    is_el0, is_el1h, mode_name, spsr_el0, spsr_el1h, svc_imm, EL0_CODE_VA, EL0_STACK_BYTES,
    EL0_STACK_TOP, EL0_STACK_VA, FRAME_SLOTS, FRAME_X0, FRAME_X1, FRAME_X8, SVC_IMM_MASK,
};
pub use vector::{
    is_aligned, vector_offset, VectorKind, VECTOR_ALIGN, VECTOR_COUNT, VECTOR_STRIDE,
};
pub use virtio_blk::{
    ascii16, has_magic, hex16, high_to_pa, sector0_evidence, BlkReport, CacheStats, Sector0,
    SECTOR0_MAGIC,
};
pub use virtio_net::{
    arp_build_request, arp_parse_reply, dhcp_acquire, dhcp_frame, dhcp_frame_parse, dns_query,
    icmp_echo_frame, ping, udp_echo, udp_recv, udp_send, DnsAnswer, NetConfig4, NetReport,
    PingStats, Stats as NetStats, UdpEcho, DNS_PORT, DNS_SERVER_IP, UDP_CLIENT_PORT,
    UDP_ECHO_PAYLOAD, UDP_ECHO_PORT, UDP_MAX_PAYLOAD,
};
pub use vspace::{Frame, VSpace, VSpaceId};
pub use wx::{
    map_high, map_low, map_phys, map_vspace_high, map_vspace_low, map_vspace_phys, ImageLayout,
    Range, MAX_RW_RANGES,
};
