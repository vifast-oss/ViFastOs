# BLOCKED — các mục đang chặn & nợ K6 còn mở

> Các mục đã đóng trước đợt dọn lưu tại tag `docs-archive-2026-12` và `docs-archive-2026-12-18`.

## 1. Task đang `BLOCKED`

| Mã | Trạng thái | Lý do / điều kiện mở lại |
|---|---|---|
| **KT-732** *(Q-11A hotplug PCIe)* | BLOCKED | QEMU 11.1.3 không lộ ECAM cho `device_add` và `pci_wire.rs` vượt trần R1 1.500 dòng; đã revert sạch khỏi `main` (`D2-370`), giữ nhánh `task/q11-hotplug` |

`KT-848` giữ ở U6, **chưa có trong `QUEUE`** cho tới khi có phần cứng/log máy x86 K5′ (không bịa
số đo). Trong backlog **v0.1** (`D2-387`..`D2-394`, bản **v0.1.2**), **40 task** (`KT-855..KT-891`,
gồm `865b/866b/880b`): **12 DONE, 3 READY, 8 REVIEW, 17 BLOCKED** (chi tiết trong `QUEUE.md`);
toàn sổ **133 hàng — 104 DONE, 3 READY, 8 REVIEW, 18 BLOCKED (gồm `KT-732`)**. `KT-732` là task
BLOCKED tồn đọng duy nhất ngoài backlog v0.1. **REVIEW** (code đã merge, **T2 Đợt 0 PASS
`@94808892`, chờ nightly core+soak**): `KT-858`, `KT-866`, `KT-871`, `KT-879`, `KT-881`, `KT-882`,
`KT-884`, `KT-885` — phải DONE hoặc revert trước khi mở phụ thuộc.
**Nút thắt mới**: `termsrv_desktop.elf` **96/96 trang** (0 dư); **`KT-887` DONE — NO-GO `DM-21`
nguyên trạng** vì stack boot 64 KiB tràn (xem `JOURNAL/kt887-tran-trang-20261219.md`); **`KT-888`
BLOCKED**, cần Agent 0 quyết `DM-21b` (nâng stack/chuyển struct) hay phương án B (tách `gpusrv`+
`imesrv`). `KT-865`, `KT-866b`, `KT-870`, `KT-883`, `KT-886` chờ `KT-888`; `KT-880` chờ `KT-889`;
`KT-863`/`KT-890`/`KT-891` READY; `KT-861` chờ `KT-884` DONE; `KT-872` chờ `KT-870/871/883/886`; `KT-873` chờ
`KT-872/880/884`; `KT-880b` chờ `KT-880/883/859`. U5.2 (`KT-850`/`851`/`852`) và U5.3 (`KT-853`/
`KT-854`) DONE; `DM-17` đóng; `DM-18`/`DM-19`/`DM-20` đang mở (đã duyệt hướng); **`DM-21` kiểm toán
xong — NO-GO nguyên trạng**, chờ quyết `DM-21b`/B.

## 2. Nợ K6 còn `MỘT PHẦN` (xem [`JOURNAL/K6-EVIDENCE-CURRENT.md`](JOURNAL/K6-EVIDENCE-CURRENT.md))

| Mã | Trạng thái | Việc tối thiểu để khép |
|---|---|---|
| **N1** | MỘT PHẦN | Treo x86 sau `shell>` đã chứng minh ở mức mô hình; xác nhận phần cứng vật lý thuộc **K5′**. |
| **N3** | MỘT PHẦN | Ledger giao đúng một lần đã ĐẠT trên `product-pager` (`KT-713`), nhưng vế đỏ-cũ trên ảnh v1 không tái hiện (`KT-720`). |

**Đã đóng**: **G4** — soak 7/7 `@8be1286b` (`KT-817`); neo U4 soak 7/7 `@03b4b7f6`; neo U5 soak 7/7 `@f794143f`.
`K6` còn **2** dòng `MỘT PHẦN` (`N1`, `N3`).

## 3. Nợ kỹ thuật v0.1.2 (`DEBT`)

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
| `DEBT-9` | `KT-887` + T2 `attempt4` | Stack boot kernel chỉ 64 KiB (dư 9.840 B trước `DM-21`; 160 trang cần thêm 9.984 B); spawn harness flaky `caps` 203/202 | Agent 0 quyết `DM-21b`/B; spawn cần định vị transient cap |
