# BLOCKED — các mục đang chặn & nợ K6 còn mở

> Các mục đã đóng trước đợt dọn lưu tại tag `docs-archive-2026-12` (`agent/BLOCKED.md` và `agent/BLOCKED-CHO-A0.md`).

## 1. Task trong `QUEUE.md` đang `BLOCKED`

| Mã | Lý do chặn | Điều kiện mở lại |
|---|---|---|
| **KT-732** *(Q-11A hotplug PCIe)* | QEMU 11.1.3 không lộ ECAM cho `device_add` (cắm lạnh đọc được nhưng hot-add chặn nấc B) và `pci_wire.rs` vượt trần R1 1.500 dòng; đã revert sạch khỏi `main` (`D2-370`), giữ nhánh `task/q11-hotplug`. | Tạm dừng theo `D2-371` — chỉ mở lại khi có Demand Ticket trong [`DEMAND.md`](DEMAND.md) + tách `pci_hotplug_wire` + QEMU ≥ 11.2 / ACPI hotplug. |
| **KT-741** *(G3 Files semantic trên `fssrv` + reconnect QEMU)* | Chờ `KT-740` (termsrv) — G3 **đường host** đã chạy (`KT-739j/o`); bản trong ảnh cần `DM-05`/`DM-06`. | Test đỏ-trước từ tầng trên + mở `DM-05`/`DM-06` khi cần chạm `fs.vidl`/kernel. |
| **KT-742** *(G4 audit bền + semantic song song)* | Chờ `KT-741`; `DM-11` lát `fssrv` hoàn thiện audit sống qua reboot ảnh/host mất điện. | `KT-741` DONE + phiếu `DM-11` trong [`DEMAND.md`](DEMAND.md). |
| **KT-822..KT-831** *(chuỗi `D2-373` U1→U3)* | Chỉ chặn theo **chuỗi phụ thuộc nội bộ** giữa các bước (`KT-822/823` chờ `KT-821`; `KT-824` chờ U1; `KT-825..828` chờ `KT-824`; `KT-829..831` chờ cụm kernel U2 + `KT-740`/`KT-741`); **không** chờ người dùng duyệt thêm để triển khai 0-ABI. | Tự động mở `READY` lần lượt khi task phụ thuộc trước chuyển `DONE` theo [`../docs/KE-HOACH-OS-CO-BAN-GIAO-DIEN.md`](../docs/KE-HOACH-OS-CO-BAN-GIAO-DIEN.md) (chỉ hỏi lại/xin duyệt A0 nếu phát sinh sửa `spec/`). |

## 2. Nợ K6 còn `MỘT PHẦN` (xem [`JOURNAL/K6-EVIDENCE-CURRENT.md`](JOURNAL/K6-EVIDENCE-CURRENT.md))

| Mã | Trạng thái | Việc tối thiểu để khép |
|---|---|---|
| **N1** | MỘT PHẦN | Treo x86 sau `shell>` đã chứng minh ở mức mô hình; xác nhận phần cứng vật lý thuộc **K5′**. |
| **N3** | MỘT PHẦN | Ledger giao đúng một lần đã ĐẠT trên `product-pager` (`KT-713`), nhưng vế đỏ-cũ trên ảnh v1 không tái hiện (`KT-720`). |

**Đã đóng 2026-12-15**: **G4** — soak 7/7 `@8be1286b` (riscv64 1000/1000, aarch64 1000/1000, x86_64 600/600, x86_64-max 600/600 + 3 ảnh sản phẩm) trên kernel mới (`KT-817`); `K6` còn **2** dòng `MỘT PHẦN` (`N1`, `N3`).
