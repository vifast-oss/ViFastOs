<!-- SPDX-License-Identifier: MIT OR Apache-2.0 -->
# KT-682 — map & dùng cửa sổ MMIO64 runtime từ DTB

**Trạng thái**: DONE (Lead/Agent 0, `D2-343`). **Commit**: `a75e5727`, merge `50ad4911`;
vá hồi quy hợp nhất `54d1917e`, `b99e6fb1`.
**Chi tiết + số đo đầy đủ**: [`agent/JOURNAL/kt-682-mmio64.md`](../JOURNAL/kt-682-mmio64.md).

- Cửa sổ 64-bit lấy từ `ranges` của DTB, qua `validate_mmio64_window`; không dùng hằng dự phòng
  im lặng. BAR64 gán qua cửa sổ runtime, thiếu cửa sổ ⇒ fail-closed **có tên**
  (`assign64-nowindow`); page table map leaf bằng `PteFlags::device_rw()` (RW/NX).
- Vá hồi quy do hợp nhất: entry ảnh `ktest` nay nạp DTB trước mọi suite (trước đó `PCI_FB` giữ
  mặc định khiến `virtio-iommu` fail-closed `Bar`), và runner `product-riscv64` cập nhật
  `dev_pa` runtime + kiểm chéo dòng `# pci: … bar=… kind=mem64`.
- Bằng chứng QEMU: `ktest-iommu` xanh toàn bộ TAP; `product-riscv64` xanh hết kiểm;
  `product-general`/`product-all` xanh trên T2 (log trong `agent/JOURNAL/…` + `/tmp` của phiên).
- Nợ chuyển batch sau (không giấu): siết `validate_mmio64_window` (cỡ ≥ số leaf) và cho
  `init_for_at` nhận `BarKind` ⇒ ghi trong `agent/JOURNAL/kt-682-mmio64.md` §4, mở `KT-691`.
