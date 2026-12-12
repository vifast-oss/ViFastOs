<!-- SPDX-License-Identifier: MIT OR Apache-2.0 -->
# Q-11 recon — hotplug `virtio-blk`/`virtio-net` trên QEMU (`virt`, riscv64)

Chỉ **đọc**: nhánh `task/recon-hotplug`, base `0d26ba09` (`[KT-730]`); **không** commit, **không** sửa mã, **không** chạy cargo/QEMU. Mọi kết luận là `[GT]` **trước khi đo** trên máy đo; nguồn QEMU là mã nguồn + `docs/pcie.txt`, không phải số đo.

## 0. Kết luận trước

1. Đường **dùng được**: **PCIe native hotplug** qua **một** `pcie-root-port` cold-plug. **Không** SHPC, **không** ACPI (ACPI chỉ có trên q35, kernel không có AML). Root bus `pcie.0` **không** hotplug; root port/downstream port thì có.
2. Kernel hôm nay quét ECAM **một lần, chỉ bus 0**; **không** có khái niệm cầu/bus number/cửa sổ cầu; **không** đọc PCIe capability/slot; **không** có chỗ nhận thiết bị sau boot (cspace + Untyped + TCB/SC cấp theo feature lúc boot).
3. Thiết kế tối thiểu hai nấc: **(A)** hiện diện + liệt kê + chứng minh MMIO xuyên cầu (không driver); **(B)** attach driver, chỉ mở được nếu hot-add xảy ra **trước** `proc_fs_srv::open()`.
4. Test: runner mới `test/boot/hotplug.sh` (root port + HMP `drive_add`/`device_add` sau marker); ĐẠT = đọc được magic virtio qua BAR sau cầu; có bốn ca ĐỎ (bỏ `device_add`, sai bus, bỏ lập trình cửa sổ cầu, validator `--red-selftest`).
5. Rủi ro lớn nhất: **toàn bộ** mã cầu/bus-number là mới; INTx của thiết bị **sau** cầu không tin được (không có MSI vì `aia=none`) ⇒ driver phải poll; ECAM chỉ map hai MiB ⇒ **đúng một** cầu.

## 1. Đường dẫn lệch so với đề bài (đã kiểm)

- `kernel/vifast-plat-common/src/pci.rs` **không tồn tại**: quét/đo BAR/cap ở `pci_wire.rs` (crate thuần, host-test được), parse `ranges` DTB ở `pci_ranges.rs`; adapter nền tảng ở `kernel/vifast-plat-*/src/pci.rs`.
- `kernel/vifast-kbin-riscv64/src/proc_pci*.rs` là **một** tệp `proc_pci.rs`: rig **cấp cap** cho tiến trình probe — không phải enumeration.
- Repo **không** có tài liệu QEMU/shpc/pciehp; `agent/JOURNAL/` **không** có `K7-plan*` (chỉ `kt156-k7-do-lai.md`). Sàn QEMU ≥ 9.2 theo `docs/guides/k3-riscv64.md`; máy đo dùng bản mới hơn.

## 2. Cơ chế QEMU

- `virt` dựng host **gpex**: root bus tên `pcie.0` kiểu **PCIe**, bốn chân INTx → PLIC 32..35 (khớp `intx_line` của `user/inputsrv/src/dev.rs` và `user/netsrv/src/dev.rs`), ECAM 256 MiB, MMIO32 1 GiB, MMIO64 trên 4 GiB.
- `pcie-root-port` bật `HPC/HPS` + slot cap; cặp `chassis`/`slot` **bắt buộc** và duy nhất; compat `hide_native_hotplug_cap` tắt HPC ở machine type cũ ⇒ máy đo phải để machine type mặc định (mới nhất).
- `device_add virtio-blk-pci,bus=rp1` → QEMU đặt `SLTSTA.PDS`, `LNKSTA.DLLLA`, bắn sự kiện `PDC|ABP`; báo ngắt bằng MSI/MSI-X **nếu bật**, ngược lại bằng **INTx của chính root port** (`pci_set_irq`) ⇒ trên `aia=none` chỉ còn **INTx root port → PLIC 32..35** hoặc **poll `SLTSTA`**.
- Khách phải tự bật `SLTCTL.HPIE|PDCE|ABPE` (QEMU chỉ báo khi `hpev_notified` đổi); đọc `SLTSTA.PDS`/`LNKSTA.DLLLA`; ghi 1 để xoá `PDC/ABP`.
- PCIe cap id `0x10`; slot cap/control/status ở `+0x14/+0x18/+0x1a` tính từ đầu cap.
- QEMU có test chức năng hotplug PCI trên `virt` (`tests/functional/aarch64/test_hotplug_pci.py`: `pcie-root-port` + `device_add bus=pcie.1`) — cùng mô hình gpex nên riscv64 dùng được, nhưng **phải đo lại** trên máy đo.

## 3. Kernel hiện có / thiếu

Có: `pci::init_for(kind)` = `pci_wire::discover`: quét bus 0 (`SCAN_BUSES = 1`), dev 0..31, func 0; đo BAR, đọc cap virtio, tự gán BAR vào **leaf theo loại thiết bị**, kiểm chồng lấn (BAR khác / `RESERVED_RANGES` / leaf page table), ghi BAR + bật `MEMORY|BUS_MASTER`, đọc lại. Có `init_for_at_bars` (PA chỉ định), `bar_base` (PA đã gán), ECAM map **hai MiB = bus 0..1** (`mmu::map_mmio`), bảng line PLIC + `IrqControl.GetLine`/`IrqHandler` (16 handler).
Thiếu, **0 dòng hôm nay**: (1) quét bus > 0 (`ScanRange` không có bus bắt đầu); (2) hiểu **cầu** (header type 1: primary/secondary/subordinate + cửa sổ memory base/limit — không lập trình thì BAR sau cầu **không truy cập được**, ECAM vẫn đọc được); (3) PCIe/Express/Slot cap; (4) chỗ nhận thiết bị sau boot (`MAX_UNTYPEDS = 6` đã kín ở ảnh `product-all`; cspace/arena/TCB dựng lúc boot); (5) cửa sổ chờ **có trần** (`proc_fs_srv::open()` trả `NoDevice` ngay); (6) leaf BAR dự phòng (hiện map đúng số leaf của thiết bị boot).

## 4. Thiết kế tối thiểu

**Nấc A — liệt kê + chứng minh truy cập (không driver, rủi ro thấp).**
1. Runner cold-plug **một** root port: `-device pcie-root-port,id=rp1,bus=pcie.0,chassis=1,slot=1`; boot ảnh **không** đĩa.
2. Kernel (`plat-riscv64/src/pci.rs` + hàm thuần mới ở `pci_wire.rs`): đọc PCIe cap của rp1, bật `HPIE|PDCE`; chờ `SLTSTA.PDS` **có trần** theo ticks; ghi secondary/subordinate = 1 + cửa sổ memory phủ **leaf 0**; `discover` **bus 1** với policy PA leaf 0 (cửa sổ 32-bit); đọc bốn byte tại `BAR + common.offset` so magic virtio (`0x74726976`) — chứng minh cầu + BAR + MMU thật.
3. In `# hotplug: rp pds bus dev bar magic ok=1` (không ghi số đo viết tay vào tài liệu).

**Nấc B — attach driver.** Chỉ trong cửa sổ **trước** `proc_fs_srv::open()`: hot-add xong thì đường boot cũ chạy y nguyên (rig, arena, leaf 0) và driver giữ đường **poll** ring `used` như `product-all`. Hot-add **lúc shell đang chạy** cần cấp cap động (cspace/Untyped/TCB sau boot) ⇒ **ngoài** phạm vi, ghi thành nợ.

## 5. Test QEMU tối thiểu + ĐẠT/ĐỎ

- `test/boot/hotplug.sh` mới (không đụng runner sản phẩm/soak): `-machine virt,aia=none,aclint=on` + root port + `-monitor unix:SOCK,server=on,wait=off`; helper python (khuôn `lib/monitor-sendkey.py`) chờ marker `# hotplug: wait` trong serial rồi gửi HMP `drive_add … if=none,id=h0` + `device_add virtio-blk-pci,drive=h0,bus=rp1`; kernel chờ có trần rồi in evidence; TAP.
- **ĐẠT**: `pds=1` **và** magic virtio **và** BAR đọc lại = PA đã ghi. **ĐỎ**: (a) không `device_add` ⇒ `pds=0 found=0` ⇒ runner ĐỎ; (b) `device_add` sai bus ⇒ HMP lỗi ⇒ ĐỎ; (c) đột biến bỏ lập trình cửa sổ cầu ⇒ magic sai ⇒ ĐỎ (chứng minh phép kiểm có răng); (d) `--red-selftest` kiểu các runner khác (log giả thiếu magic ⇒ validator ĐỎ).

## 6. Tệp chạm (ước lượng) và rủi ro

- Nấc A ~**sáu tệp**: `pci_wire.rs` (bus bắt đầu + slot/PCIe cap + test host), `plat-riscv64/src/pci.rs` (chính sách + lập trình cầu + chờ), `proc_fs_srv.rs` (gọi chờ + in), `test/boot/hotplug.sh`, `test/boot/lib/hmp-cmd.py`, `bin/lib/steps_gate.sh` (bước T2). Không chạm `vifast-core`, `spec/`, runner sản phẩm.
- Nấc B: thêm `proc_boot.rs` (thứ tự), có thể `proc_rt.rs`/footprint ⇒ chạm `vifast-core` ⇒ **bắt buộc T2**.
- Rủi ro: mã cầu/bus-number mới hoàn toàn (dễ sai bit, phải có test host); `SLTSTA`/compat khác nhau giữa các bản QEMU ⇒ đo trên máy đo; không MSI (`aia=none`) ⇒ chỉ poll; ECAM map hai MiB ⇒ đúng **một** cầu, không switch/2 root port; trần `.data+.bss` 256 KiB ⇒ trạng thái hotplug phải nhỏ; `MAX_UNTYPEDS = 6` kín ⇒ nấc B phải **tái dùng** leaf 0/arena của fs; root port chiếm bus 1 ⇒ không đổi BDF của thiết bị boot; guard `dr_kernel_refs` cấm kernel tham chiếu driver.
