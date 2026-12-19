# BLOCKED — các mục đang chặn & nợ K6 còn mở

> Các mục đã đóng trước đợt dọn lưu tại tag `docs-archive-2026-12` và `docs-archive-2026-12-18`.

## 1. Task đang `BLOCKED`

| Mã | Trạng thái | Lý do / điều kiện mở lại |
|---|---|---|
| **KT-732** *(Q-11A hotplug PCIe)* | BLOCKED | QEMU 11.1.3 không lộ ECAM cho `device_add` và `pci_wire.rs` vượt trần R1 1.500 dòng; đã revert sạch khỏi `main` (`D2-370`), giữ nhánh `task/q11-hotplug` |

`KT-848` giữ ở U6, **chưa có trong `QUEUE`** cho tới khi có phần cứng/log máy x86 K5′ (không bịa
số đo). Trong backlog **v0.1** (`D2-387`/`D2-390`), 19 task đang `BLOCKED` theo phụ thuộc kỹ thuật
(chi tiết trong `QUEUE.md`); **6 task READY**; **`KT-862` REVIEW** (T2 toàn cục chưa xanh — T-INFRA
`product-smp`/`product-all`; `KT-863` vẫn BLOCKED chờ `KT-862`); 93 DONE. `KT-732` là task BLOCKED
tồn đọng duy nhất ngoài backlog v0.1. `KT-869` chuyển BLOCKED chờ `KT-877`; `KT-879..KT-881` chờ
kiến trúc/input. U5.2
(`KT-850`/`851`/`852`) và U5.3 (`KT-853`/`KT-854`) DONE; `DM-17` đóng; `DM-18` đã duyệt hướng
(`D2-389`) — `KT-856` READY, chưa sửa `spec/`/kernel; `KT-857`/`KT-858` chờ phụ thuộc.

## 2. Nợ K6 còn `MỘT PHẦN` (xem [`JOURNAL/K6-EVIDENCE-CURRENT.md`](JOURNAL/K6-EVIDENCE-CURRENT.md))

| Mã | Trạng thái | Việc tối thiểu để khép |
|---|---|---|
| **N1** | MỘT PHẦN | Treo x86 sau `shell>` đã chứng minh ở mức mô hình; xác nhận phần cứng vật lý thuộc **K5′**. |
| **N3** | MỘT PHẦN | Ledger giao đúng một lần đã ĐẠT trên `product-pager` (`KT-713`), nhưng vế đỏ-cũ trên ảnh v1 không tái hiện (`KT-720`). |

**Đã đóng**: **G4** — soak 7/7 `@8be1286b` (`KT-817`); neo U4 soak 7/7 `@03b4b7f6`; neo U5 soak 7/7 `@f794143f`.
`K6` còn **2** dòng `MỘT PHẦN` (`N1`, `N3`).
