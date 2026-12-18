# BLOCKED — các mục đang chặn & nợ K6 còn mở

> Các mục đã đóng trước đợt dọn lưu tại tag `docs-archive-2026-12` và `docs-archive-2026-12-18`.

## 1. Task đang `BLOCKED` / `REVIEW`

| Mã | Trạng thái | Lý do / điều kiện mở lại |
|---|---|---|
| **KT-732** *(Q-11A hotplug PCIe)* | BLOCKED | QEMU 11.1.3 không lộ ECAM cho `device_add` và `pci_wire.rs` vượt trần R1 1.500 dòng; đã revert sạch khỏi `main` (`D2-370`), giữ nhánh `task/q11-hotplug`. Chỉ mở lại khi có Demand Ticket trong [`DEMAND.md`](DEMAND.md) + tách `pci_hotplug_wire` + QEMU ≥ 11.2 / ACPI hotplug. |
| **KT-841b** *(Resize terminal)* | REVIEW | Đã merge `9194e681` (`term.vidl` `resize`/`get_size`, harness `term-resize.sh` 9/9, `guest-ws-direct.sh` 12/12, `desktop-sync.sh` 16/16, `editor.sh` 15/15); chờ T2 cuối đợt. Nợ: resize chấp nhận không audit, `get_size` chỉ authority gọi, queue 16, `DM-17`. |
| **KT-845** *(heartbeat/lease)* | REVIEW | Đã merge `02b7039c` (`desktop-lease-timeout.sh` 5/5); chờ T2 cuối. Nợ: busy-poll ~350 poll/s + QEMU idle ~100% do kernel không có timeout `Recv`/`Wait` (cần ticket riêng). |
| **KT-846b** *(WS trong guest)* | REVIEW | Đã merge `865829e3` (`guest-ws-direct.sh` 12/12; kernel cap net 2 copy `DM-07`); chờ T2 + nightly + soak vì kernel đã đổi. Nợ: kết nối 4 không accept, reply net dùng chung với shell, handshake ≤ 1 s/slot, không TLS. |

`KT-848` giữ ở U6, **chưa có trong `QUEUE`** cho tới khi có phần cứng/log máy x86 K5′ (không bịa
số đo). `KT-732` là task duy nhất đang `BLOCKED` trong `QUEUE.md`.

## 2. Nợ K6 còn `MỘT PHẦN` (xem [`JOURNAL/K6-EVIDENCE-CURRENT.md`](JOURNAL/K6-EVIDENCE-CURRENT.md))

| Mã | Trạng thái | Việc tối thiểu để khép |
|---|---|---|
| **N1** | MỘT PHẦN | Treo x86 sau `shell>` đã chứng minh ở mức mô hình; xác nhận phần cứng vật lý thuộc **K5′**. |
| **N3** | MỘT PHẦN | Ledger giao đúng một lần đã ĐẠT trên `product-pager` (`KT-713`), nhưng vế đỏ-cũ trên ảnh v1 không tái hiện (`KT-720`). |

**Đã đóng**: **G4** — soak 7/7 `@8be1286b` (`KT-817`); neo mới soak 7/7 `@65198e6e` sau `KT-847`.
`K6` còn **2** dòng `MỘT PHẦN` (`N1`, `N3`).
