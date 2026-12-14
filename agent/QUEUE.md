# QUEUE — Sổ task hoạt động (ViFastOs v2)

> **Lưu trữ lịch sử**: toàn bộ 540 task `KT-01..KT-732` đã `DONE` lưu tại tag **`docs-archive-2026-12`**
> (`git show docs-archive-2026-12:agent/QUEUE.md`). Tệp này chỉ giữ đợt gần nhất + backlog hiện hành
> (máy đọc bởi `vifast-agentctl`, chuẩn 6 cột, 4 trạng thái `READY | BLOCKED | REVIEW | DONE`).

## Đợt hiện tại — Dọn tài liệu 4 tầng & Headless UI Gateway (`D2-371`)

| ID | Task | Phụ thuộc | Ngân sách | Trạng thái | Tiêu chí xong (DoD) |
|---|---|---|---|---|---|
| KT-733 | **P0** **DOC-0**: `tools/doc-inventory.py` kiểm kê bao đóng ghim cổng + tạo tag `docs-archive-2026-12` | — | 1 h | DONE | Tag `docs-archive-2026-12` trên `5accaa45`; `doc-inventory.py` liệt kê đủ tệp ghim `numbers-policy`/`criteria`/`counters`/`K6-EVIDENCE-CURRENT`/`scope=`. |
| KT-734 | **P0** **DOC-1..4**: Dọn tài liệu lịch sử, viết bộ `docs/hien-trang/00..06`, `docs/ROADMAP.md`, tinh gọn `AGENTS.md`/`agent/*`, tạo `NOW.md`/`DEMAND.md` | KT-733 | 2 h | DONE | Xoá 1.477 tệp lịch sử không ghim; tất cả 7 checker bằng chứng/số liệu/báo cáo PASS; `vifast-agentctl lint` 0 lỗi, 0 cảnh báo. |
| KT-735 | **P0** **DOC-5**: Checker `tools/check-doc-links.py` (link gãy + ngân sách dòng Tầng 1) + `--selftest`, nối `vifast check` | KT-734 | 1 h | DONE | `--selftest` 6/6 PASS; quét cây thật 0 link gãy, Tầng 1 ≤ 400 dòng; nối `bin/lib/check.sh` id 109 + `CHECK_STEPS_EXPECTED=58`. |
| KT-736 | **P0** **GW-01 (G0)**: Crate `lib/vifast-ui-proto` (`no_std + alloc`, `forbid(unsafe_code)`, 0 dep) — schema v1, codec LEB128, khung COBS, vector vàng `golden/v1.txt` | — | 2 h | DONE | 13/13 test PASS (round-trip, truncation, 10k fuzz, COBS, 16 vector vàng v1), `clippy -D warnings` và R1..R5 xanh. |
| KT-737 | **P0** **GW-02 (G0)**: Crate `lib/vifast-gateway-core` (`no_std + alloc`, `forbid(unsafe_code)`, 0 dep) — store, event log `seq`, delta/snapshot, writer lease, idempotency, policy/confirm/audit + sim đa client | KT-736 | 2,5 h | DONE | 5/5 test PASS (2 client sync, lease+TTL, optimistic version, idempotency, confirm/anti-self-approve, delta/snapshot, sim 500 bước 4 client). |
| KT-738 | **P0** **GW-03 (G0)**: `tools/vifast-uigw` (thuần `std`, `forbid(unsafe_code)`, 0 dep) — HTTP + WebSocket RFC 6455, app terminal/files mẫu, Web UI DOM thuần (khớp vector vàng JS), Agent CLI + e2e | KT-737 | 2,5 h | DONE | 6/6 test PASS (HTTP assets, 2 client WS sync + reconnect delta, Agent+Local confirm, `node` khớp 16/16 vector vàng `web/proto.js`). |
| KT-739 | **P1** **GW-04/05 (G1)**: Adapter OS `user/uigw` (`forbid(unsafe_code)`) + khung COBS serial + `tools/vifast-uigw bridge` (browser thấy danh sách tiến trình thật QEMU) | KT-738 | 3 h | READY | Chạy trên QEMU `product-riscv64`; mở `DM-02` trong `agent/DEMAND.md` nếu chạm trần `MAX_PROCS=6`. |
| KT-740 | **P1** **GW-06 (G2)**: `user/termsrv` semantic bọc shell thật qua `spawn` (`KT-731`), từ browser gõ `ls`/`echo`/`ps` | KT-739, KT-731 | 3 h | BLOCKED | E2E qua agent client xác nhận output shell thật; mở `DM-04` nếu cần mở rộng `term.vidl`. |
| KT-741 | **P2** **GW-07/08 (G3)**: Files semantic trên `fssrv` + reconnect `last_seq` & test 2 client trên QEMU | KT-740 | 3 h | BLOCKED | 2 client đồng bộ file list + khôi phục không mất state sau ngắt kết nối trên QEMU. |
| KT-742 | **P2** **GW-09/10 (G4)**: Policy/audit bền trên `fssrv` + chạy song song 3–5 ca `product-*.sh` bằng assert semantic | KT-741 | 3 h | BLOCKED | Audit bền qua reboot; ca semantic chạy song song ca cũ (không xoá ca cũ). |

**APPROVED 2026-12-13 Agent 0 (`D2-371`)**: phê chuẩn gói `KT-733..KT-742` (dọn tài liệu 4 tầng + Headless UI Gateway G0→G4 + Demand-Driven kernel).

---

## Đợt vừa hoàn tất (`KT-714..KT-732`)

| ID | Task | Phụ thuộc | Ngân sách | Trạng thái | Tiêu chí xong (DoD) |
|---|---|---|---|---|---|
| KT-732 | **P2** **Q-11A hotplug PCIe nấc A** (tạm dừng — chờ Demand Ticket) | — | 3 h | BLOCKED | Revert khỏi `main` (`D2-370`: QEMU 11.1.3 ECAM + trần `pci_wire`); giữ nhánh `task/q11-hotplug`. |
| KT-731 | **P1** **Q-12 `spawn(path, argv)` 0-ABI** (`DM-01`) | — | 3 h | DONE | `D2-369`, `T2 #43 PASS 102/102 @c769e67e`, `nightly --core #6 PASS 3/3 inputs=7d66033f`. |
| KT-730 | **P1** **Q-10 shell sản phẩm aarch64 không chết khi idle** | — | 1 h | DONE | `D2-368`, `T2 #41 PASS 101/101 @0d26ba09`, `nightly #5 PASS 3/3`. |
| KT-729 | **P1** **Q-9 UEFI boot tới shell thật** (aarch64 AAVMF + x86_64 OVMF) | — | 3 h | DONE | `D2-367`, `T2 #35 PASS 101/101`, sửa FIFO rò rỉ (`84cb000b`). |
| KT-728 | **P1** **Q-8 UEFI firmware** (sửa stub `pci_ranges`, nối T2 id 106/107) | — | 2 h | DONE | `D2-366`, `T2 #34 PASS 101/101 @b62975ce`. |
| KT-727 | **P2** **Q-7 SMP trần 8 hart S-mode** | — | 2 h | DONE | `D2-365`, `T2 #33 PASS 99/99 @11a68ae8`. |
| KT-726 | **P1** **Q-6b `PowerControl` SBI SRST** (`shutdown`/`reboot`) | — | 3 h | DONE | `D2-364`, `T2 #31 PASS 99/99`, `nightly #3 PASS 3/3`. |
| KT-725 | **P0** **Q-3b mở khoá mạng TCP `nc` cho shell** | — | 3 h | DONE | `D2-361`, `T2 #28 PASS 98/98`, nối T2 id 104. |
| KT-724 | **P1** **Q-3 shell `nc` TCP + test host** | — | 3 h | DONE | `D2-361`, đóng cùng `KT-725`. |
| KT-723 | **P1** **Q-5 RTC + lệnh `date`** | — | 2 h | DONE | `D2-360`, 0 syscall mới, ca âm `err=18`. |
| KT-722 | **P1** **Q-4 `argv`/`argc` qua `entry_arg`** (0-ABI) | — | 2 h | DONE | `D2-360`, `run`/`runfs`/`exec` truyền args. |
| KT-721 | **P0** **Q-2 nối `product-fault` + `c5-double` vào T2** | — | 1,5 h | DONE | `D2-360`, `T2 #24 PASS 96/96`. |
| KT-720 | **P2** **Điều tra vế (i) N3 mức ảnh v1** | — | 3 h | DONE | `D2-359`, hai ảnh cũ xanh ⇒ giữ N3 MỘT PHẦN. |
| KT-719 | **P3** **Marker `shell-edge.sh` + `soak.sh --selftest`** | — | 1,5 h | DONE | `D2-359`, wiring PASS. |
| KT-718 | **P3** **Đo lại C5 trên kernel cuối** | — | 1 h | DONE | `D2-358`, 8/8 TAP byte-exact. |
| KT-717 | **P2** **Đo lại G2/G3 trên kernel cuối** | — | 2 h | DONE | `D2-358`, parity 28/28, ca âm exit 3/5. |
| KT-716 | **P2** **Seed đĩa cho `soak.sh --disk`** | — | 1,5 h | DONE | `D2-356`, soak 20/20 PASS. |
| KT-715 | **P2** **Caller BAR64 → `init_for_at_bars`** | — | 2 h | DONE | `D2-355`, QEMU product PASS. |
| KT-714 | **P2** **Sửa marker chết `soak.sh`** | — | 1 h | DONE | `D2-355`, 20 boot fail-closed. |
