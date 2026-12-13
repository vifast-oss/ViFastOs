# NOW — điểm vào nhanh cho phiên AI Agent

> Tệp tầng 1 (đọc cùng `AGENTS.md` và `agent/STATE.md`). Chi tiết dài xem `docs/ROADMAP.md` và `agent/DEMAND.md`.

## Trọng tâm hiện tại

0. **Quy trình mượt hơn (`KT-740..KT-742`, `agent/JOURNAL/quy-trinh-phat-trien.md`)**:
   - Đo được: T2 #47 wall **1715347 ms** nhưng làn `sau6` gánh **1192 s**/1888 s thời gian bước ⇒ cổng chậm vì
     **mất cân làn**, không vì thiếu CPU. Sau khi chia làn theo **tài nguyên** (không chia đều): T2 #49 wall
     **1134172 ms**, xanh, 0 flake.
   - `product-smp` (nhạy tải) về làn `sau` độc quyền; `./bin/vifast scope` in `closure-diff` để biết có được
     **tái dùng** bằng chứng `nightly` cũ (§6.3) thay vì chạy lại ~2 h; phiếu `DM-08`/`DM-09`/`DM-10` cho phần
     còn lại (định danh 2 hash, gốc kernel `tlb timeouts`, chế độ `--only` để lặp).

1. **Dọn tài liệu 4 tầng ngữ cảnh (`KT-733..KT-735`)**:
   - Đã tạo tag lưu trữ **`docs-archive-2026-12`** trên `5accaa45`, xoá 1.477 tệp lịch sử/log dư, giữ đủ tập ghim cổng (`verify-numbers`, `k6-evidence`, `nightly-evidence`, `scope-table`, `parity-baseline`, `build-identity`, `check_report`).
   - Thay bộ `docs/` v1 lỗi thời bằng [`docs/README.md`](../docs/README.md), [`docs/ROADMAP.md`](../docs/ROADMAP.md) và `docs/hien-trang/00..06`.
   - Thêm checker `tools/check-doc-links.py` (chặn link gãy + giữ ngân sách dòng Tầng 1) nối vào `vifast check`.
2. **Headless UI Gateway — pha G0 chạy thật trên host (`KT-736..KT-738`)**:
   - `lib/vifast-ui-proto` (`no_std + alloc`, `forbid(unsafe_code)`, 0 dep): schema Semantic UI v1, codec LEB128, khung COBS, vector vàng `golden/v1.txt`.
   - `lib/vifast-gateway-core` (`no_std + alloc`, `forbid(unsafe_code)`, 0 dep): State Store, Event Log có `seq`, snapshot/delta reconnect, Writer Lease + timeout, idempotency `action_id`, optimistic `expected_version`, Policy + Confirmation + Audit, sim đa client tất định.
   - `tools/vifast-uigw` (thuần `std`, `forbid(unsafe_code)`, 0 dep): server HTTP + WebSocket RFC 6455, app terminal + file manager mẫu, Web UI DOM thuần, Agent CLI.

## Bước kế tiếp (pha G1 → G2)

- **`KT-739` (G1-a, đang làm)**: `tools/vifast-uigw bridge` — tách text console khỏi khung COBS, nuôi `Gateway`
  **ở host**, `--ps-cmd` dựng `Snapshot` từ bảng `ps` thật; 0 dòng `kernel/`, 0 dòng `spec/`. G1-b (kernel
  `MAX_PROCS` + `user/uigw`) mở `DM-02` sau khi có test đỏ-trước.
- **`KT-740` (G2)**: `user/termsrv` bọc shell thật qua `spawn` (`KT-731`) — mở Demand Ticket `DM-02` / `DM-04` trong [`agent/DEMAND.md`](DEMAND.md) ngay khi test đỏ đụng giới hạn `MAX_PROCS=6` hoặc `term.vidl`.

## 8 việc gần nhất đã chốt

- `KT-731` — Q-12 `spawn(path, argv)` 0-ABI (`T2 #43 PASS 102/102`, `nightly --core #6 PASS 3/3`).
- `KT-730` — Q-10 shell sản phẩm aarch64 không chết khi idle.
- `KT-729` — Q-9 UEFI boot tới shell thật (aarch64 AAVMF + x86_64 OVMF).
- `KT-728` — Q-8 sửa UEFI boot stub thiếu `pci_ranges`, nối T2.
- `KT-727` — Q-7 SMP trần 8 hart S-mode.
- `KT-726` — Q-6b `PowerControl` SBI SRST + `shutdown`/`reboot`.
- `KT-725` — Q-3b mạng TCP `nc` cho shell qua `netsrv`.
- `KT-723` — Q-5 RTC + lệnh `date`.

## Mục đang tạm dừng / nợ mở

- `KT-732` (Q-11A hotplug PCIe): **BLOCKED/tạm dừng** — không đẩy tiếp khi chưa có Demand Ticket.
- K6 còn 3 mã `MỘT PHẦN`: `G4` (soak 1000), `N1` (phần cứng x86 K5′), `N3` (vế ảnh v1). Xem [`BLOCKED.md`](BLOCKED.md).
