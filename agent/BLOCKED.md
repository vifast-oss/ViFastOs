# BLOCKED — các mục đang chặn & nợ K6 còn mở

> Các mục đã đóng trước đợt dọn lưu tại tag `docs-archive-2026-12` (`agent/BLOCKED.md` và `agent/BLOCKED-CHO-A0.md`).

## 1. Task trong `QUEUE.md` đang `BLOCKED`

| Mã | Lý do chặn | Điều kiện mở lại |
|---|---|---|
| **KT-732** *(Q-11A hotplug PCIe)* | QEMU 11.1.3 không lộ ECAM cho `device_add` (cắm lạnh đọc được nhưng hot-add chặn nấc B) và `pci_wire.rs` vượt trần R1 1.500 dòng; đã revert sạch khỏi `main` (`D2-370`), giữ nhánh `task/q11-hotplug`. | Tạm dừng theo `D2-371` — chỉ mở lại khi có Demand Ticket trong [`DEMAND.md`](DEMAND.md) + tách `pci_hotplug_wire` + QEMU ≥ 11.2 / ACPI hotplug. |

## 2. Nợ K6 còn `MỘT PHẦN` (xem [`JOURNAL/K6-EVIDENCE-CURRENT.md`](JOURNAL/K6-EVIDENCE-CURRENT.md))

| Mã | Trạng thái | Việc tối thiểu để khép |
|---|---|---|
| **G4** | MỘT PHẦN | Chạy lại soak 1.000 boot (`nightly --soak`) trên kernel cuối khi tới mốc chốt lớn (đang hạn chế soak dài). |
| **N1** | MỘT PHẦN | Treo x86 sau `shell>` đã chứng minh ở mức mô hình; xác nhận phần cứng vật lý thuộc **K5′**. |
| **N3** | MỘT PHẦN | Ledger giao đúng một lần đã ĐẠT trên `product-pager` (`KT-713`), nhưng vế đỏ-cũ trên ảnh v1 không tái hiện (`KT-720`). |
