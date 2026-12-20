# BLOCKED — các mục đang chặn & nợ K6 còn mở

> Các mục đã đóng trước đợt dọn lưu tại tag `docs-archive-2026-12` và `docs-archive-2026-12-18`.

## 1. Task đang `BLOCKED`

| Mã | Trạng thái | Lý do / điều kiện mở lại |
|---|---|---|
| **KT-732** *(Q-11A hotplug PCIe)* | BLOCKED | QEMU 11.1.3 không lộ ECAM cho `device_add` và `pci_wire.rs` vượt trần R1 1.500 dòng; đã revert sạch khỏi `main` (`D2-370`), giữ nhánh `task/q11-hotplug` |

`KT-848` giữ ở U6, **chưa có trong `QUEUE`** cho tới khi có phần cứng/log máy x86 K5′ (không bịa
số đo). Trong backlog **v0.1** (`D2-387`..`D2-395`, bản **v0.1.3**), **41 task** (`KT-855..KT-892`,
gồm `865b/866b/880b`): **28 DONE, 5 READY (`KT-865b`/`KT-866b`/`KT-870`/`KT-883`/`KT-889`),
0 REVIEW, 8 BLOCKED** (chi tiết trong `QUEUE.md`);
toàn sổ **134 hàng — 120 DONE, 5 READY, 0 REVIEW, 9 BLOCKED (gồm `KT-732`)**. `KT-732` là task
BLOCKED tồn đọng duy nhất ngoài backlog v0.1. **M1 ĐẠT**: 8 task `KT-858/866/871/879/881/882/884/885`
đã **DONE** (T2 @94808892 + core @38b54684 + soak @ad1de18e; inputs `1da7be5802df77dc`); **`KT-892`
DONE** (A2; T2 118/118 `@d60e0e3c` + core 3/3 `@c0ebaaa0`, inputs `58372a0efb54c6d3`; stack @160
28.312 B ≤49.152); `KT-861`/`KT-863`/`KT-890` DONE; `KT-887` DONE; **`KT-888` DONE** (DM-21: profile-gated
`MAX_INIT_PAGES=160/96`, ratchet `<used>/<cap>`, ELF 96/160; T2 118/118 `@ca53c497` + core 3/3
`@ca53c497`, inputs `9f86e4fc655b12ef`); **`KT-865` DONE** (auth core; code `2df67b20`; ELF **101/160**;
T2 + core `@b2424d22`, inputs `9a54042303286e98`); **`KT-886` DONE** (DM-20 rig app CNode riêng slot 11
+ `fault_ep`; code `1d65993f`; T2 + core `@b2424d22`; `DM-20` đóng).
**Nút thắt stack boot/trần trang**: `termsrv_desktop.elf` **101/160 trang** (KT-865 +5; còn 59; M2 ≤115,
M3 ≤140, M4 ≤148); **`KT-887` DONE — NO-GO `DM-21` nguyên trạng** vì stack boot 64 KiB (55.696/65.536 B;
+13×768 = 9.984 B > 9.840 B dư). **`D2-395` chọn `A2→A1`**: `KT-891` DONE → **`KT-892` DONE** (A2,
`DM-21b`) → **`KT-888` DONE** (`DM-21`, cap 160/96 profile-gated). **`KT-863` DONE** (leak-slope 0 B;
0 byte delta); `KT-890` DONE (split termsrv; ELF size/ABI giữ, sha do thứ tự module); `KT-861` DONE
(Web parity harness; nợ Terminal run/modal → KT-888 đã DONE); **READY**: `KT-865b`, `KT-866b`, `KT-870`,
`KT-883`, `KT-889`; `KT-880` chờ `KT-889`; `KT-867` chờ `KT-865b`; `KT-872` chờ `KT-870/871/883/886`;
`KT-873` chờ `KT-872/880/884`; `KT-880b` chờ `KT-880/883/859`; `KT-874` chờ `KT-865b/866b/873/880b`;
`KT-875` chờ `KT-858/861/863/867/868/872/874/881/880b`; `KT-876` chờ `KT-875`. U5.2 (`KT-850`/`851`/`852`)
và U5.3 (`KT-853`/`KT-854`) DONE; `DM-17`/`DM-18`/`DM-19`/`DM-20`/`DM-21b`/`DM-21` đóng; `KT-867` TLS
ngoài ELF.

## 2. Nợ K6 còn `MỘT PHẦN` (xem [`JOURNAL/K6-EVIDENCE-CURRENT.md`](JOURNAL/K6-EVIDENCE-CURRENT.md))

| Mã | Trạng thái | Việc tối thiểu để khép |
|---|---|---|
| **N1** | MỘT PHẦN | Treo x86 sau `shell>` đã chứng minh ở mức mô hình; xác nhận phần cứng vật lý thuộc **K5′**. |
| **N3** | MỘT PHẦN | Ledger giao đúng một lần đã ĐẠT trên `product-pager` (`KT-713`), nhưng vế đỏ-cũ trên ảnh v1 không tái hiện (`KT-720`). |

**Đã đóng**: **G4** — soak 7/7 `@8be1286b` (`KT-817`); neo U4 soak 7/7 `@03b4b7f6`; neo U5 soak 7/7 `@f794143f`.
`K6` còn **2** dòng `MỘT PHẦN` (`N1`, `N3`).

## 3. Nợ kỹ thuật v0.1.3 (`DEBT`)

| Mã | Nguồn | Nội dung | Mốc trả / trạng thái |
|---|---|---|---|
| `DEBT-1` | `KT-884` | Processes dùng mã state `0..10` thay vì tên đọc được (để giữ 96/96) | Trả ở **`KT-873`** (sau `KT-888`) |
| `DEBT-2` | `KT-882` | Evidence RNG (χ²/histogram) tách sang `product-rng` | Cố định ở `product-rng` (ranh giới v0.1) |
| `DEBT-3` | `KT-858` | `aarch64`/`x86_64` chưa chuyển idle/wfi mới | **M5 / v0.2** (theo luật N7) |
| `DEBT-4` | `KT-858` | Mission `product-all` (`StaticStore`) chưa `wfi` | **M5** (hoặc khi có DM Mission) |
| `DEBT-5` | `KT-868` | Thiếu `TX-data` RTO / TCP `linger` (mới SYN+ACK/FIN) | **M5 / v0.2** (trừ khi KT-861/867 lộ lỗi) |
| `DEBT-6` | `KT-885` | ViFastKey chỉ đạt ngân sách `riscv64` (`aarch64` +13,6 trang) | **M5 / v0.2** (v0.1 riscv64) |
| `DEBT-7` | `KT-882/884` | `termsrv_qemu.rs` ~2.870 dòng monolith (ngoài R1) | Nội bộ qua `KT-890` / tách ELF ở **v0.2** |
| `DEBT-8` | `KT-867` | TLS edge ngoài `termsrv_desktop.elf` (caveat local dev nếu host proxy) | Ghi rõ threat model v0.1 / **v0.2** |
| `DEBT-9` | `KT-887` + T2 `attempt4` | Stack boot kernel chỉ 64 KiB (dư 9.840 B trước `DM-21`; 160 trang cần thêm 9.984 B); spawn harness flaky `caps` 203/202 | **`D2-395` chọn `A2→A1`**, `KT-891`/`KT-892`; spawn cần định vị transient cap (log giữ) |
| `DEBT-10` | `KT-887` | `exec_bytes_with_stack` kiểm mapping bằng `GENERAL_MAX_MAPPINGS=4096` thay vì `mappings_cap()` runtime (1024) | `KT-888`/follow-up; hiện 204/1024, chưa chạm |
| `DEBT-11` | `KT-887`/planner | Heap termsrv 64 KiB (16 trang) nằm trong `.bss` (`rt_heap_64k`); hướng C không chọn (cần DM map + vẫn 104..122/96 nếu cap 96) | **v0.2** (chỉ nếu cần thêm trang; DM riêng) |
| `DEBT-12` | `KT-861` | Web Terminal thiếu action `run` (chỉ `set_value`); modal Confirm cần render mark mới hiện | **KT-888** (guest đang đóng băng `.rodata` 89 B); harness 17/17 vẫn chứng minh phần thật đang có |
| `DEBT-13` | `KT-890` | Tách `termsrv_qemu/` dùng `--remap-path-prefix` tới path ảo (`tq/*`, `termsrv_qemu.rs`) để giữ `.rodata` 89 B; thêm panic site mới có thể tràn trang; sha ELF đổi do thứ tự module/line (size/ABI giữ) | Gỡ remap khi `KT-888` mở 160 trang; T2 sau KT-892 xác nhận; không thêm file có panic site vào termsrv trước đó |
