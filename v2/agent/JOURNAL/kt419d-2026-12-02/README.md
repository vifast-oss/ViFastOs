# `KT-419d` (W8i-2) — IOMMU riscv64: codec `iommu_wire` + glue + ảnh `ktest-iommu` — 2026-12-02

Nhánh `task/kt419d` (slot 1) từ `35eb648d`; commit `06d8891e`; T1 lần 1 **FAIL** `E_LET_UNDERSCORE` (lỗi tiềm ẩn
ở `v2/lib/vifast-idl/src/lib.rs:269/280/284` lộ ra khi thêm 15 test làm bản đồ "hàm có răng" đổi) → vá
`assert!(decode(...).is_some())` → **T1 PASS 782 s** (13:37:33–13:50:36 JST); merge **`d4038ded`**.

## Nội dung
- **`v2/kernel/vifast-plat-common/src/iommu_wire.rs`** (946 dòng gồm test host, `#![forbid(unsafe_code)]`, **0 dep
  `vifast-virtio`**): header `{type,reserved,len}`; `ATTACH 0x01` 24 B / `DETACH 0x02` 24 B / `MAP 0x03` 40 B /
  `UNMAP 0x04` 32 B / `REPORT_FAULT 0x09` 24 B (đúng UAPI Linux); `MAP_F_*`, `FAULT_R_*`, `FAULT_F_*`,
  `VIRTIO_F_ACCESS_PLATFORM=33`, `0x1af4:0x1057`; `Req::{encode,decode}` lỗi **đóng**; `ReqTail::parse` +
  `abi_code` (INVAL 10, NOENT/RANGE/FAULT 11, còn lại 18); `FaultEvent::decode` + `reason_name` (`MAPPING`⇒`UNMAPPED`);
  layout virtqueue + `write_desc/push_avail/used_idx/used_elem`; **15 unit test host PASS**.
- **`plat-riscv64/src/iommu.rs`** (1.328 < 1.500): probe ECAM/BAR/cap sẵn có; BAR IOMMU `0x4001_0000`, rng `0x4002_0000`;
  requestq/eventq 8 desc trong trang `.bss` căn 4 KiB; `DRIVER_OK`; `page_size_mask`; `map/unmap` request + poll bounded
  `rdtime` 200 ms (hết hạn ⇒ lỗi); `flush` no-op có đếm (virtio-iommu không có request xả IOTLB riêng); `poll_faults`;
  **0 `with_machine`** trong driver/ngắt; F4 `iommu.unmap` **trước** → commit core **sau**; `SyscallEnv::iommu()=Some`
  **chỉ** feature `iommu` (ảnh khác `None` ⇒ fail-closed `18`); `virtio-rng` đàm phán `ACCESS_PLATFORM`, ring/đệm IOVA,
  DMA 16 B thật; móc `cfg(mut-iommu-no-fault)` (chưa khai `mutants.toml` — thuộc `KT-419g`).
- **Ảnh `ktest-iommu`** (`suite-iommu = ["ktest","vifast-plat-riscv64/iommu"]`, giữ 2 `[[bin]]`): TAP 1 probe
  (`device=0x1057 nq=2 reqq=8 evtq=8 status=0xf`, fail-closed trước init), TAP 2 attach+map+DMA 16 B (`domain=0 len=16 wrote=1`),
  TAP 3 fault âm (`UNMAPPED/NotMapped 11 canary_intact=1 faults=4`), TAP 4 core (`attach=1 maps=3 unmaps=2 flushes=1
  overlap=10 fail_closed=18 errors=0`); `expected.txt` `ktest-iommu 4 4`; `qextra`
  `-device virtio-iommu-pci,granule=4k -device virtio-rng-pci,iommu_platform=on,disable-legacy=on` (QEMU macOS cần `granule=4k`).

## Vá `F3` (review W8i) — `e54cf602`/`d7e6b618`
`fail_closed=18` trước đây là **chuỗi literal** in cố định (pin `ktest.sh:893` không thể đỏ). Vá:
`fail_closed_code_before_init() -> Option<u64>` đo **cả ba** hook (`map/unmap/flush`) và in giá trị **đo được**;
TAP 1 vẫn khẳng định `== 18`; T1 lại **PASS 796 s** (14:34:50–14:48:06), merge `a7401802`.

## Nợ trung thực (theo review W8i, thuộc `KT-419g`)
- **F1**: `IommuOps::unmap` thiếu `size_bits` ⇒ Frame 2 MiB/1 GiB chỉ unmap 4 KiB phần cứng (hazard thu hồi PA).
- **F2**: revoke không `detach` phần cứng ⇒ PTE cũ/domain tái dùng.
- **F4**: `dispatch` chạy trong `with_machine` (`user.rs:578`) ⇒ hook trong khoá; chưa có `compile_error!` cấm `user`+`iommu`.
- **F5**: T2 trên cây cuối (gộp `419d+420e`) chạy trong Cao điểm 2 — log `t2-main-*.log` bổ sung sau.
