# BLOCKED — các mục đang chặn & nợ K6 còn mở

> Các mục đã đóng trước đợt dọn lưu tại tag `docs-archive-2026-12` và `docs-archive-2026-12-18`.

## 1. Task đang `BLOCKED`

| Mã | Trạng thái | Lý do / điều kiện mở lại |
|---|---|---|
| **KT-732** *(Q-11A hotplug PCIe)* | BLOCKED | QEMU 11.1.3 không lộ ECAM cho `device_add` và `pci_wire.rs` vượt trần R1 1.500 dòng; đã revert sạch khỏi `main` (`D2-370`), giữ nhánh `task/q11-hotplug` |

`KT-848` giữ ở U6, **chưa có trong `QUEUE`** cho tới khi có phần cứng/log máy x86 K5′ (không bịa
số đo). Trong backlog **v0.1** (`D2-387`..`D2-395`, bản **v0.1.3**), **41 task** (`KT-855..KT-892`,
gồm `865b/866b/880b`): **34 DONE, 0 REVIEW, 5 BLOCKED** (`KT-873`/`KT-874`/`KT-875`/`KT-876`/`KT-880b`),
**2 READY** (`KT-880`/`KT-872`) (chi tiết trong `QUEUE.md`); toàn sổ **134 hàng — 126 DONE, 2 READY,
0 REVIEW, 6 BLOCKED (gồm `KT-732`)**. `KT-732` là task BLOCKED tồn đọng duy nhất ngoài backlog v0.1.
**M1 ĐẠT**: 8 task `KT-858/866/871/879/881/882/884/885` **DONE**; `KT-892` (A2), `KT-888` (DM-21,
cap 160/96 + ratchet), `KT-865` (auth core), `KT-883` (renderer generic), `KT-865b` (WS strict),
`KT-866b` (audit head ngoài + anchor + verifier), `KT-886` (DM-20 rig app CNode riêng); `KT-861`/
`KT-863`/`KT-890`/`KT-887` DONE; `KT-867` DONE (TLS edge host dev preview + loopback guard trước bind;
TLS ngoài ELF); `KT-889` DONE (vendor/pin ViFastKey `71e1a68` + tag `v0.1.3-kt885-no-std-slim`,
`arrayvec` 0.7.8 path-dep, conformance 10404/10404, probe ELF 108/160; ảnh mặc định 0 delta);
`KT-870` DONE (app subtree/quota/lifecycle/timeout 50 tick; ELF **119/160** +17 trang; nợ IPC
app-process→gateway ở KT-872); **T2 118/118 + nightly core 3/3** (`@8a0d0d4dd` T2 + `@7437dfcb0`
nightly, cùng inputs `2a8782ca788ff6ac`; nightly lượt 1 FAIL `mut-no-netsrv` do `tools/mutants.py`
thiếu `vendor/` trong bản sao — đã sửa `7437dfcb0` + chạy lại PASS; xem journal đợt §4).
**Nút thắt stack boot/trần trang**: `termsrv_desktop.elf` **119/160 trang** (KT-870 +17; còn 41;
M3 ≤140 còn 21, M4 ≤148; M2 ≤115 ĐẠT trước đó); **`KT-887` DONE — NO-GO `DM-21` nguyên trạng**
(stack boot 64 KiB; A2→A1 chọn A2, `KT-891`/`KT-892` DONE; `MAX_INIT_PAGES` profile-gated 160/96 +
ratchet `KT-888` DONE). **READY**: `KT-880` (IME Telex/VNI Terminal/Editor native; KT-889 DONE),
`KT-872` (app ngoài mẫu process riêng + IPC + crash isolation; KT-870/871/883/886 DONE); `KT-873` chờ
`KT-872/880/884`; `KT-880b` chờ `KT-880/883/859`; `KT-874` chờ `KT-865b/866b/873/880b`; `KT-875` chờ
`KT-858/861/863/867/868/872/874/881/880b`; `KT-876` chờ `KT-875`. U5.2 (`KT-850`/`851`/`852`) và
U5.3 (`KT-853`/`KT-854`) DONE; `DM-17`/`DM-18`/`DM-19`/`DM-20`/`DM-21b`/`DM-21` đóng. 2 check trần
trang cũ 96/96 ngoài T2 đã cập nhật cap 160 (log `kt888-cap160-20261220/`).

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
