# KT-682 — map & dùng cửa sổ MMIO64 runtime từ DTB

**Trạng thái**: DONE (Lead/Agent 0 chốt cùng `D2-343`, sau T2 trên cây hợp nhất).
**Commit**: `a75e5727` (nhánh), merge `50ad4911`; vá hồi quy `54d1917e`, `b99e6fb1`.

## 1. Thay đổi

1. **Cửa sổ 64-bit runtime**: `platcfg::pci_mmio64_window_ok()` (DTB `ranges` + `validate_mmio64_window`:
   tràn / cỡ 0 / căn 2 MiB / chồng RAM / chồng MMIO32) và `pci::pci_mmio64_window_base()/bytes()`
   (0 ⇔ không dùng được).
2. **Map page table**: `mmu::map_mmio` map **cửa sổ MMIO64 runtime** (không phải hằng
   `0x4_0000_0000`) khi `pci_mmio64_from_dtb()`; kiểm `checked_add`, leaf nằm trọn trong cửa sổ;
   `PteFlags::device_rw()` = RW/NX (đúng quy ước device, không W^X).
3. **Gán BAR**: `pci_wire::select_window` chọn MMIO32/MMIO64 theo `BarKind` đã đo; BAR64 đi qua
   cửa sổ runtime, thiếu cửa sổ ⇒ fail-closed **có tên** `assign64-nowindow` (không gán im lặng).
4. **Rig**: `proc_netsrv/fs_srv/rng/input/gpu` đọc PA nhãn qua `pci::runtime_bar_base()` thay hằng
   `BAR_ASSIGN_BASE*`; glue `virtio-iommu`/`virtio-rng` dùng `iommu_bar::*_rt` (hàm thuần + test).
5. **Test host**: `kernel/vifast-plat-common/tests/pci_mmio64_window.rs` (14 `#[test]`: chọn cửa sổ
   theo BAR, tràn, chồng lấn, `assign64-nowindow`, `assign-outside`, `bar_fits_window`).

## 2. Hai hồi quy hợp nhất đã vá

1. **`ktest-iommu` 0/4 (`# iommu pci: init err=bar`)** — gốc: ảnh `ktest` **không** gọi
   `bootinfo::detect`, `PCI_FB` giữ mặc định `0b11` ⇒ `pci_mmio64_window_ok()=false` ⇒ BAR64 của
   `virtio-iommu` fail-closed. Vá: entry `ktest.rs` gọi `bootinfo::detect(SMP_DTB)` trước mọi suite
   (không in gì; DTB hỏng ⇒ giữ fallback + suite fail-closed có tên). Bằng chứng:
   `# iommu pci: … bar=0x400210000` + `# iommu done: taps=4 fails=0 ok=1`, `ktest.sh 1 1` **9/9**.
2. **`product-riscv64` đỏ check 33** — runner còn đòi `dev_pa=0x40400000`, mã đã in
   `dev_pa=0x400400000` (MMIO64 + 2 leaf). Vá `test/boot/product-riscv64.sh`: kỳ vọng runtime +
   thêm kiểm **chéo** dòng kernel `# pci: mmio64=… bar=0x400400000 kind=mem64 status=assigned`;
   fixture cập nhật. Bằng chứng: `checks=76 fails=0`, `--red-selftest` 30/30.

## 3. Bằng chứng QEMU (máy kiểm)

- `ktest-iommu`: 4/4 PASS, `bar=0x400210000` (MMIO64), `dma_len=16`, `fails=0`.
- `product-general` / `product-riscv64` / `product-all`: PASS trên T2 (xem `D2-343`).
- Dòng boot thật: `# bootinfo: pci_mmio32=0x40000000 pci_mmio64=0x400000000 source=dtb size32=… size64=…`
  và `# pci: mmio64=0x400000000 source=dtb size=0x400000000 bar=0x400400000 kind=mem64 status=assigned`.

## 4. Nợ chuyển batch sau (ghi rõ, không giấu)

- `validate_mmio64_window` chưa kiểm `size % 2 MiB == 0` và `size >= leaves*2 MiB`; nhánh DTB lạ
  hiện `panic!` lúc boot thay vì "không map + lý do có tên" (chưa kích hoạt trên QEMU virt).
- `runtime_bar_base()` giả định `Memory64`; `init_for_at` bỏ qua `BarKind` ⇒ thiết bị BAR32 có thể
  `assign-outside` (không kích hoạt trên QEMU virt hiện tại).
- aarch64: `plat-aarch64` vẫn gán BAR64 vào cửa sổ 32-bit (chưa có MMIO64 thật) — nợ riêng.
- Đề xuất gộp vào **KT-691** (siết validate + `init_for_at` nhận `BarKind` + host test BAR32).
