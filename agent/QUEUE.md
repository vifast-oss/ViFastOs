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
| KT-739 | **P1** **GW-04/05 (G1)**: Adapter OS `user/uigw` (`forbid(unsafe_code)`) + khung COBS serial + `tools/vifast-uigw bridge` (browser thấy danh sách tiến trình thật QEMU) | KT-738 | 3 h | DONE | **DONE 2026-12-15** (`KT-739..KT-739h`): bridge COBS + shell U-mode phát `Event::Snapshot`; **không cần `user/uigw`**, không mở `DM-02`; ROADMAP G1 ĐẠT. |
| KT-740 | **P1** **GW-06 (G2)**: `user/termsrv` semantic bọc shell thật qua `spawn` (`KT-731`), từ browser gõ `ls`/`echo`/`ps` | KT-739, KT-731 | 3 h | READY | Chờ **test đỏ-trước** từ tầng trên; `DM-04` (`term.vidl` ⇒ A0 duyệt) và `DM-02` (`MAX_PROCS`) chỉ mở khi test đỏ đụng spec/trần. G2 đường host đã chạy (`KT-739c`/`KT-739j`). |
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

## Đợt đêm 2026-12-14→15 — vá lỗi, tối ưu cổng, nợ và bằng chứng (`KT-743..KT-805`)

Đợt này do Lead thực hiện theo quyền Agent 0 được cấp ngày 2026-12-14/15; các task dưới đây đã xong và có bằng chứng trong `agent/STATE.md` + `agent/JOURNAL/`.

| ID | Task | Phụ thuộc | Ngân sách | Trạng thái | Tiêu chí xong (DoD) |
|---|---|---|---|---|---|
| KT-743 | **P1** Luật chia làn T2 theo tài nguyên (triple/target/cổng) | — | 1,5 h | DONE | `gate.sh` `sau2`/`sau5`/`sau6`; T2 #53 không còn đỏ vì bind `45678` trùng. |
| KT-744 | **P1** `gate --only <ids>` (`DM-10`) | — | 2 h | DONE | Nhãn `PARTIAL`/`PARTIAL-FAIL`, không bao giờ `PASS`, không dùng làm bằng chứng. |
| KT-747 | **P1** `GET /health` + `hub --audit-log` | — | 1 h | DONE | policy + `GET /audit` JSONL + `GET /health` (`KT-739k`, `KT-747`). |
| KT-752 | **P2** `DM-08` lát song song: hash con `kernel-inputs=` | — | 1 h | DONE | `build-identity.sh` in `kernel-inputs=`; chờ A0 duyệt thay hẳn `inputs=`. |
| KT-753 | **P2** `DM-11` lát host: audit sink đồng bộ + `sync_all()` trước Ack | — | 1,5 h | DONE | test `audit_log_survives_hub_kill9_after_ack`; lát `fssrv` chờ trigger. |
| KT-754 | **P1** Renderer trong guest MVP (`gpusrv::render`) | — | 2 h | DONE | cây Semantic UI vẽ trong guest, xanh trong cổng (`gpu.sh` ca UI). |
| KT-757 | **P1** Font 16×16 tiếng Việt + CJK | KT-754 | 2 h | DONE | `glyph16`; host PNG đủ CJK; guest tắt CJK vì trần 32 trang. |
| KT-760 | **P1** Ca QEMU UI trong guest (`gpu.sh` thứ năm) | KT-757 | 1,5 h | DONE | PPM riêng `ui.ppm`, `ui_ppm.py` chấm mực; T2 #76 xanh. |
| KT-769 | **P0** Sửa `ack_publish=fetch_max` (đóng gốc #2 `DM-09`) | — | 1 h | DONE | ba ca đỏ-trước; `product-smp` 4/4 `timeouts=0`; T2 #78/#79 xanh. |
| KT-780 | **P1** Terminal 80×24 ô 8×16 tiếng Việt đủ dấu (đóng `DM-12`) | — | 2 h | DONE | `FONT8X16` + `term.rs` UTF-8; elf 21 trang; `gpu.sh` 4 TAP xanh T2 #81. |
| KT-798 | **P1** Tối ưu clippy kernel 3 nhóm song song | — | 1,5 h | DONE | `check` 305 → 179,7 s (sau 163,9 s), T2 914,2 s; N=4 không lợi hơn N=3. |
| KT-799 | **P2** Sửa comment lỗi thời trong `bin/` | — | 30 ph | DONE | T2 #86 PASS 103/103 `@1fb364b2`. |
| KT-800 | **P0** Áp 2 patch nợ: `check-test-teeth.py` + `selftest.sh` TAP SKIP | — | 1 h | DONE | checker 40/40 selftest, `errors=0`; `check` PASS 166,7 s. |
| KT-801 | **P0** `run-x86_64.sh`: `total` cộng `SELFTEST_CASES` đếm thật | — | 45 ph | DONE | `# 53/53 kiểm sạch`; 53 dòng `ok` khớp tổng. |
| KT-802 | **P0** `check_log` khai `local n` (hết trùng số TAP) | KT-801 | 20 ph | DONE | ca âm đánh số `9..52` + ca dương `53`; T2 #88 xanh. |
| KT-803 | **P0** fmt kernel: gộp `assert_eq!` | KT-800 | 15 ph | DONE | T2 #88 PASS 103/103 `@2a543cba`; `kernel-inputs=6262bff5111014f7`. |
| KT-804 | **P0** Bằng chứng nightly #19 | — | 80 ph | DONE | PASS 3/3 `@2a543cba` (L1 569 s, Miri 1141 s, đột biến 3029 s); `inputs=4d0947502268e37a`. |
| KT-805 | **P0** Bằng chứng soak 7/7 | — | 30 ph | DONE | PASS 7/7 `@7b9735d7`: riscv64 1000/1000, aarch64 1000/1000, x86_64 600/600, x86_64-max 600/600 + 3 ảnh sản phẩm ⇒ **`G4` K6 ĐẠT**. |

## Đợt 2026-12-15 (đêm → 10:00 16/12) — nợ #5/#6, gateway host, M1 termsrv (`KT-807..KT-817`)

| ID | Task | Phụ thuộc | Ngân sách | Trạng thái | Tiêu chí xong (DoD) |
|---|---|---|---|---|---|
| KT-807 | **P0** Policy chặn lệnh ghép phá huỷ + dọn rò map `guest_files` | — | 1 h | DONE | `SHELL_CONTROL_CHARS` + verb phá huỷ bất kỳ ⇒ `NeedsConfirmation`; test `agent_composed_shell_commands_require_confirmation`; `guest_files_reingest_does_not_leak_registry`. |
| KT-808 | **P1** Web gateway: Files đúng cây, tự nối lại, `run` bỏ `expected_version`, hàng đợi xác nhận + a11y, harness node `app.js` | — | 2 h | DONE | `tests/web_app.rs` (A–D) đỏ→xanh; harness `web_app_harness.js` 0 dep; `cargo test -p vifast-uigw` 0 fail. |
| KT-809 | **P1** Renderer: chặn underflow `col_w` nhiều Window + `wrap` biên; script `uigw-live.sh --id`; tài liệu lệch | — | 1 h | DONE | test biên `wrap`/layout (26/27/59/60/200 window) đỏ→xanh; `--role agent --id 8`; `g1a-bridge` §5 sửa. |
| KT-810 | **P0** Nợ #5: dời logic + 5 test IOMMU sang `vifast-plat-riscv64-logic` | — | 1,5 h | DONE | `cargo test -p vifast-plat-riscv64-logic` 5 ca xanh (tổng 92); `iommu.rs` 1494→1317 dòng; API giữ qua `pub use`. |
| KT-811 | **P0** Nợ #6: bước check 110 `UEFI host tests` (66 ca, `boot/uefi-*`) | — | 45 ph | DONE | `check` PASS 167,8 s; 27+24+15 ca; `CHECK_STEPS_EXPECTED` 58→59; `inputs=` không đổi (`boot/` ngoài hash). |
| KT-812 | **P0** Sổ: chép đủ log bước nightly #19 + soak vào repo | — | 15 ph | DONE | `check-nightly-evidence` runs=15 pass=15. |
| KT-813 | **P0** Gateway host: WS hết nuốt frame đầu; hub prompt-gate trần 1,5 s; `/audit?since` + poll delta; test `parse_actor` | — | 1,5 h | DONE | 4 test đỏ→xanh; `cargo test -p vifast-uigw` 0 fail; sửa `E_LET_UNDERSCORE` (`hub_serial.rs`). |
| KT-814 | **P1** `KT-740`/M1: crate `user/termsrv` lõi theo `term.vidl` + 8 test host, nối `step_user_workspace` | — | 1,5 h | DONE | 8 ca xanh; clippy 3 target xanh; check PASS; chưa chạm spec/kernel. |
| KT-815 | **P2** README UEFI x86_64: 39 test (24 + 15 `tests/elf.rs`) | KT-811 | 10 ph | DONE | bảng tệp cập nhật + hàng `tests/elf.rs`. |
| KT-816 | **P0** Bằng chứng nightly #20 | KT-810 | 80 ph | DONE | PASS 3/3 `@47e64d1f`: L1 563 s, Miri 779 s, đột biến 2928 s; `inputs=ae6aae5f8b590458`. |
| KT-817 | **P0** Bằng chứng soak 7/7 (kernel mới) | KT-816 | 27 ph | DONE | PASS 7/7 `@8be1286b`: 1000/1000, 1000/1000, 600/600, 600/600 + 3 ảnh sản phẩm; `G4` K6 ĐẠT trên kernel mới. |
