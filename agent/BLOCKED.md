# BLOCKED — các mục đang chặn & nợ K6 còn mở

> Các mục đã đóng trước đợt dọn lưu tại tag `docs-archive-2026-12` (`agent/BLOCKED.md` và `agent/BLOCKED-CHO-A0.md`).

## 1. Task trong `QUEUE.md` đang `BLOCKED`

| Mã | Lý do chặn | Điều kiện mở lại |
|---|---|---|
| **KT-732** *(Q-11A hotplug PCIe)* | QEMU 11.1.3 không lộ ECAM cho `device_add` (cắm lạnh đọc được nhưng hot-add chặn nấc B) và `pci_wire.rs` vượt trần R1 1.500 dòng; đã revert sạch khỏi `main` (`D2-370`), giữ nhánh `task/q11-hotplug`. | Tạm dừng theo `D2-371` — chỉ mở lại khi có Demand Ticket trong [`DEMAND.md`](DEMAND.md) + tách `pci_hotplug_wire` + QEMU ≥ 11.2 / ACPI hotplug. |
| **KT-842** *(Editor + clipboard)* | Chờ `KT-840` (chuột + T2 đo heap desktop < 56 KiB) và `KT-841a`; cần buffer cố định để không phá bump heap 64 KiB. | Khi `KT-840` + `KT-841a` DONE và T2 của `KT-840` xác nhận heap < 56 KiB / `MAX_INIT_PAGES < 96`. |
| **KT-843** *(watcher generation counter)* | Chờ `KT-842` + `KT-840`; cần test đỏ-trước `DM-06` và dòng `APPROVED <ngày> Agent 0` riêng cho append 1 method chỉ đọc vào cuối `spec/protocols/fs.vidl`. | Xong `KT-842`; `gen_idl.py` chấp nhận trả `u64`; có test đỏ-trước (ghi đè cùng kích thước/tạo tệp từ shell ⇒ panel im lặng) + A0 `APPROVED`. |
| **KT-841b** *(`Resize` terminal)* | Hoãn theo `D2-376`: lưới `Term` 80×24 cố định (`Term` 12.800 B trên stack), giá trị QEMU native thấp; `term.vidl` chưa được duyệt. | Có test đỏ-trước từ Web UI/maximize panel + dòng `APPROVED <ngày> Agent 0` cho `spec/protocols/term.vidl`. |

**Đã đóng 2026-12-18**: `KT-831`, `KT-742`, `KT-834`, `KT-835`, `KT-847` DONE (U1–U3 và U6-1 xong; U4 mở theo `D2-376`). `KT-741`/`KT-742`/`KT-822..KT-831` không còn BLOCKED.

## 2. Nợ K6 còn `MỘT PHẦN` (xem [`JOURNAL/K6-EVIDENCE-CURRENT.md`](JOURNAL/K6-EVIDENCE-CURRENT.md))

| Mã | Trạng thái | Việc tối thiểu để khép |
|---|---|---|
| **N1** | MỘT PHẦN | Treo x86 sau `shell>` đã chứng minh ở mức mô hình; xác nhận phần cứng vật lý thuộc **K5′**. |
| **N3** | MỘT PHẦN | Ledger giao đúng một lần đã ĐẠT trên `product-pager` (`KT-713`), nhưng vế đỏ-cũ trên ảnh v1 không tái hiện (`KT-720`). |

**Đã đóng 2026-12-15**: **G4** — soak 7/7 `@8be1286b` (riscv64 1000/1000, aarch64 1000/1000, x86_64 600/600, x86_64-max 600/600 + 3 ảnh sản phẩm) trên kernel mới (`KT-817`); **2026-12-18** neo mới: soak 7/7 `@65198e6e` (cùng `inputs=c2eb7d59d6dfabc5`) sau `KT-847`. `K6` còn **2** dòng `MỘT PHẦN` (`N1`, `N3`).
