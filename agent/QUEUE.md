# QUEUE — Sổ task hoạt động (ViFastOs v2)

> **Lưu trữ lịch sử**: toàn bộ 540 task `KT-01..KT-732` đã `DONE` lưu tại tag **`docs-archive-2026-12`**
> (`git show docs-archive-2026-12:agent/QUEUE.md`). Tệp này chỉ giữ đợt gần nhất + backlog hiện hành
> (máy đọc bởi `vifast-agentctl`, chuẩn 6 cột, 4 trạng thái `READY | BLOCKED | REVIEW | DONE`).

## Đợt hiện hành — Hệ điều hành cơ bản có giao diện (`D2-373`: `KT-819..KT-831`)

Đặc tả kỹ thuật, ràng buộc & test đỏ-trước từng task xem [`../docs/KE-HOACH-OS-CO-BAN-GIAO-DIEN.md`](../docs/KE-HOACH-OS-CO-BAN-GIAO-DIEN.md).

| ID | Task | Phụ thuộc | Ngân sách | Trạng thái | Tiêu chí xong (DoD) |
|---|---|---|---|---|---|
| KT-819 | **P0** **PLAN (`D2-373`)**: Lập kế hoạch thực thi 3 chặng `U1→U3` (OS cơ bản có giao diện), cập nhật ROADMAP/DEMAND/DECISIONS/QUEUE/STATE | — | 1 h | DONE | Tài liệu `docs/KE-HOACH-OS-CO-BAN-GIAO-DIEN.md` + đồng bộ sổ `agent/*`; `check-doc-links`, `verify-numbers`, `check_report` + fixtures, `agentctl lint --strict-state`, `scope=docs` (`closure-diff=0`) PASS; `vifast check` xanh `58/59` bước trên host `x86_64` (bước 110 `UEFI host tests` lỗi sẵn `wfi` ở `boot/uefi-aarch64/src/semihost.rs:102` trên `x86_64`). |
| KT-820 | **P0** **U1-1**: Launcher tương tác đĩa bền `tools/uigw-os.sh` + `./bin/vifast ui os` (tìm OpenSBI đa nền tảng, không ghi đè đĩa cũ, `--smoke`) | — | 2 h | DONE | `bash tools/uigw-os.sh --build --smoke` PASS `product-all` (GET `/health` + `/` + `shell>`; QEMU/hub dọn sạch); `./bin/vifast ui os --self-check` PASS 4/4 (đĩa mới seed `/hello.elf` + `/motd.txt`; đĩa cũ giữ `/note.txt` từng byte — mutant `rm -f` làm ca 2 ĐỎ; thiếu ảnh/lạ `--image` fail-closed); `--image product-general` SMOKE PASS; reboot/shutdown thật + SIGTERM 143/SIGINT 130 sạch; sửa `shift` kép nhánh `ui` + `help.sh` (`ui os`/`ui start`). DoD còn lại: `check`/T2 gom ở `KT-824`. |
| KT-821 | **P0** **U1-2**: Chế độ `LiveGuestWorkspace` sạch (bỏ `README.txt`/`notes.txt` giả khi nối QEMU), lọc hex frame/poll khỏi Terminal (giữ nguyên `--log`), web tự xin `RequestWrite` khi vai `Local` | — | 2,5 h | DONE | `cargo test -p vifast-ui-proto -p vifast-gateway-core -p vifast-uigw` → 117 passed / 0 failed; harness `webapp-ok A B C D E F`; `uigw-live.sh --all --seconds 10` exit=0 (mốc G2–G5 xanh, `ps-frame`/`hex=`/`# shell: ps n=` = 0 trong Terminal mẫu, `--log` vẫn nguyên văn); `LiveGuestWorkspace` (`live.rs`) + `--demo-workspace` giữ Demo; web `Local` tự `RequestWrite` 1 lần/kết nối. Còn lại: T2 gom ở `KT-824`. |
| KT-822 | **P1** **U1-3**: Nâng cấp File Manager guest (`cd`/`..`/breadcrumb, phân biệt `d`/`f`, `Mở` đổ `cat` vào xem-sửa, `mkdir`/`write`+`sync`/`mv`/`rm`, chặn tràn `MAX_LINE=64` fail-closed) | KT-821 | 3 h | DONE | `cargo test` 3 crate xanh; `kt822_fs` 13/13 (G4 Agent `delete`/`save`/`rename`/`create` ⇒ `NeedsConfirmation` xanh sau merge policy KT-823), `gateway-core/tests/kt822.rs` 13, harness Node A–J; live thật trên đĩa: mkdir→d→open→cwd /app→create→open→Preview=`xin chao`→save 80 B bị `Rejected::App` (vượt 64 byte, không cắt)→save 10 B→rename→delete→`KT822-LIVE-PASS`; boot lại cùng đĩa `cat /app/keep.txt → giu-nguyen`; `e2e` 18/18; 0 dòng `policy.rs`/kernel. |
| KT-823 | **P1** **U1-4**: Cửa sổ `System` (`uname`/`uptime`/`date`/`free`/`df`) + nút nguồn (`sync`/`reboot`/`shutdown`, thêm `reboot`/`shutdown` vào `default_destructive`) + `kill`/App launcher `*.elf` | KT-821 | 2,5 h | DONE | `tests/system.rs` 10/10 + policy unit 9/9 + harness A–J (`webapp-ok …`); live: `uname=ViFastOs riscv64 bootinfo-v3`, `uptime=201 ms`, `date=epoch=…`, `RAM=8822/8876 KiB`, `Disk=104/8162 block`, 4 `Button` refresh/sync/reboot/shutdown, `Processes` actions=`kill`, `spawn /hello.elf` → `# product spawn: path=/hello.elf pid=137`, `# hello: run ok`; `grep -c '^# shell: uname '` = 1; clippy `-D warnings` xanh. |
| KT-824 | **P0** **U1-5**: Kiểm e2e U1 bền qua 2 lần boot trên cùng đĩa + cập nhật `docs/hien-trang/05-ui-gateway.md`/`06-nhap-mon.md` + chốt T2 gộp cho Chặng 1 | KT-820, KT-822, KT-823 | 2,5 h | DONE | `bash test/boot/uigw-os-e2e.sh` PASS 18/18; `uigw-live.sh --all --seconds 10` exit 0; docs 05/06 (`ui os`); `check` PASS 171,9 s; **T2 #90 PASS `@aada5e10`** (941468 ms, `inputs=25f67a98e6b956b4`, `kernel-inputs=aa3c2dae5412fa8f`); **nightly #21 PASS 3/3** (L1 566 s, Miri 876 s, đột biến 2982 s) + **soak 7/7 `@25daa10a`** (176/560/792/798 s + 13/13/14 s) — cùng `inputs=25f67a98e6b956b4`; 1 flake T-INFRA UART product-x86_64 đã ghi log, phân loại 11/11 PASS (D2-07). U1 ĐÓNG. |
| KT-825 | **P1** **U2-1 (`DM-02`)**: Nâng `MAX_PROCS` 6→12 `[TK]` **chỉ trên `profile-general`** (giữ Mission `StaticStore` 0 đổi byte) + rig `proc_termsrv` chạy đồng thời ≥ 7 tiến trình | KT-824 | 3 h | DONE | `KT-825` xong `DM-02`: `MAX_PROCS` 6→12 chỉ `profile-general` (`user.rs`); `slot_index`/`set_load_slot` fail-closed (`LoadError::SlotRange`); `proc_termsrv` rig (feature `term-srv`/`product-general`) nạp `termsrv_qemu.elf` ô 6 + cap Endpoint shell ô 53; `termsrv_qemu.rs` in `# term: up`, self-test lõi `TermSrv`, `ns.register(name=term)`; tách `proc_halt.rs` (R1 `proc_rt.rs` 1428); `term-slot.sh` 14/14 (đỏ `product-all,term-slot-red` `SlotRange`), `product-general.sh` 28/28 (5 neo term); Mission `.data/.bss/.corespace/.perhart` y hệt; `check` PASS 168,6 s; **T2 #91 PASS `@55ba0925`** (926512 ms, `build-inputs=48349f2c427f12bd`, `kernel-inputs=be62ccd5be6ba54d`); **nightly hoãn tới khi xong cụm kernel U2** (kế hoạch `D2-373`). M2/M3 thật = `KT-740` (đang làm).|
| KT-826 | **P1** **U2-2 (`DM-13`)**: Multi-`spawn` trên `profile-general` (pool ≥ 4 ô con, thu hồi VSpace/TCB/SC khi thoát, `ps`/`ps-frame` liệt kê con sống, `kill <pid>` dừng đúng con) | KT-825 | 3 h | DONE | Pool 4 ô `profile-general` (`proc_spawn_pool.rs`: VA `7..10`, TCB `15/16/17/19`, SC `26/27/29/40`, arena `54..57`; `prime_object_slots` General-only xử lý trần VSpace<255), multi-spawn/`ps`/`ps-frame`/`kill`/`wait`/`reap` sạch (`spawns=7`, 7 reap `inactive=1 check=1`, objects/caps/mappings/vspaces/frames/core_used về đường cơ sở); `Svc/service` dời sang `proc_ev.rs` (`proc_rt` 1419, `proc_ev` 262); `spawn.sh` **93 checks** (20 Mission + 73 General), `product-general.sh` 34/34, `product-smp.sh` 56/56, clippy kbin 26/26 + user 3/3; Mission `.data/.bss/.corespace/.perhart` y hệt; đỏ-trước: spawn lần 2 `err=14` → xanh. `DM-13` DONE. |
| KT-827 | **P0** **U2-3 (`DM-14`)**: Watchdog theo tiến bộ hoạt động (`last_activity` trên `proc_rt.rs`, **không** nới `WATCHDOG_SECS=600`) + chốt cụm kernel U2 qua T2 + `nightly --core` | KT-825 | 2 h | DONE | `Watchdog` thuần trong `vifast-plat-riscv64-logic` (+5 test host; 97 cả crate) + `proc_rt.rs` đo tiến bộ (`last_activity` từ `uart rx_epoch`/syscalls/`u_timer`/svc events/`dev_irq.wakes`, cập nhật 1 điểm đầu vòng), `WATCHDOG_SECS=600` giữ nguyên, dòng `# watchdog: expired …`; `proc_rt.rs` 1477/1500; `product-general.sh` 34/34; `spawn.sh` 20/20; Mission `.data/.bss/.corespace/.perhart` y hệt; test đỏ-trước `tests/watchdog.rs` (đỏ biên dịch `unresolved import`) → xanh 5/5; clippy 6 feature xanh. |
| KT-828 | **P2** **U3-1**: Mở rộng `lib/vifast-virtio/src/input.rs` với `KeyEvent` đầy đủ (Enter, Backspace, Tab, Esc, mũi tên, Home/End, Ctrl/Alt/CapsLock) giữ nguyên API cũ | KT-825 | 2 h | DONE | `lib/vifast-virtio/src/input.rs` thêm `KeyEvent` 16 biến thể (`Char/Enter/Backspace/Tab/Esc/Up/Down/Left/Right/Home/End/PgUp/PgDn/Delete/Ctrl/Alt`), `KeyState::feed_event`, `ctrl/alt/caps_lock`, `term_bytes` (0-5 byte no_std), hằng Linux mới; giữ nguyên `key_to_ascii`/`feed`. Test: `cargo test -p vifast-virtio --test input` 38 passed (8 ca mới; đỏ-trước `E0432`/`E0599`), `vifast-inputsrv` 15 passed; `input.sh` exit 0, `gpu.sh` 4/4; clippy/fmt xanh; `input.rs` 890 dòng (R1 OK). |
| KT-829 | **P1** **U3-2**: Ảnh `product-desktop` (`profile-general`): Terminal 80×24 tiếng Việt 8×16 sống (`inputsrv` IRQ → `termsrv` → `gpusrv` dirty-row flush + `shell` + `fs_qemu`) + `test/boot/desktop.sh` | KT-740, KT-826, KT-827, KT-828 | 3 h | READY | `bash test/boot/desktop.sh` (`sendkey` `ls` + Enter → chụp PPM thấy chữ thật trên đĩa) + ca âm PASS; `gpu.sh` giữ 4 TAP xanh; T2 `--no-cache` PASS. |
| KT-830 | **P1** **U3-3**: Nâng `user/gpusrv/src/render.rs` thành renderer Semantic UI thường trú đa panel (status bar, Terminal/Files/Processes, focus, Confirm dialog nổi, dirty-rect, phím→Action) | KT-829 | 3 h | BLOCKED | Host tests `user/gpusrv/tests/render.rs` (đa panel không đè/tràn, dirty-rect hẹp, Confirm) đỏ→xanh + `desktop.sh` kiểm phím đổi panel/chọn mục PASS. |
| KT-831 | **P1** **U3-4**: Đưa `user/uigw` vào `product-desktop` hợp nhất 1 nguồn sự thật (Native QEMU + Web + Agent đồng bộ COBS/serial) + `./bin/vifast ui desktop` + chốt T2/`nightly`/soak | KT-830, KT-741 | 3 h | BLOCKED | E2E đồng bộ 2 chiều Native ↔ Web ↔ Agent (Confirm trên QEMU cho hành động Agent) PASS; `check` + `gate --fast --no-cache` + `nightly --core` PASS cây sạch. |

**APPROVED 2026-12-15 Agent 0 (`D2-373`)**: phê chuẩn gói kế hoạch thực thi OS cơ bản có giao diện `KT-819..KT-831` (đặc tả tại [`../docs/KE-HOACH-OS-CO-BAN-GIAO-DIEN.md`](../docs/KE-HOACH-OS-CO-BAN-GIAO-DIEN.md); 0 sửa `spec/` — mọi thay đổi `spec/` nếu phát sinh vẫn cần duyệt riêng theo `D2-04`/`D2-22`).

---

## Đợt nền tảng — Dọn tài liệu 4 tầng & Headless UI Gateway (`D2-371`)

| ID | Task | Phụ thuộc | Ngân sách | Trạng thái | Tiêu chí xong (DoD) |
|---|---|---|---|---|---|
| KT-733 | **P0** **DOC-0**: `tools/doc-inventory.py` kiểm kê bao đóng ghim cổng + tạo tag `docs-archive-2026-12` | — | 1 h | DONE | Tag `docs-archive-2026-12` trên `5accaa45`; `doc-inventory.py` liệt kê đủ tệp ghim `numbers-policy`/`criteria`/`counters`/`K6-EVIDENCE-CURRENT`/`scope=`. |
| KT-734 | **P0** **DOC-1..4**: Dọn tài liệu lịch sử, viết bộ `docs/hien-trang/00..06`, `docs/ROADMAP.md`, tinh gọn `AGENTS.md`/`agent/*`, tạo `NOW.md`/`DEMAND.md` | KT-733 | 2 h | DONE | Xoá 1.477 tệp lịch sử không ghim; tất cả 7 checker bằng chứng/số liệu/báo cáo PASS; `vifast-agentctl lint` 0 lỗi, 0 cảnh báo. |
| KT-735 | **P0** **DOC-5**: Checker `tools/check-doc-links.py` (link gãy + ngân sách dòng Tầng 1) + `--selftest`, nối `vifast check` | KT-734 | 1 h | DONE | `--selftest` 6/6 PASS; quét cây thật 0 link gãy, Tầng 1 ≤ 400 dòng; nối `bin/lib/check.sh` id 109 + `CHECK_STEPS_EXPECTED=58`. |
| KT-736 | **P0** **GW-01 (G0)**: Crate `lib/vifast-ui-proto` (`no_std + alloc`, `forbid(unsafe_code)`, 0 dep) — schema v1, codec LEB128, khung COBS, vector vàng `golden/v1.txt` | — | 2 h | DONE | 13/13 test PASS (round-trip, truncation, 10k fuzz, COBS, 16 vector vàng v1), `clippy -D warnings` và R1..R5 xanh. |
| KT-737 | **P0** **GW-02 (G0)**: Crate `lib/vifast-gateway-core` (`no_std + alloc`, `forbid(unsafe_code)`, 0 dep) — store, event log `seq`, delta/snapshot, writer lease, idempotency, policy/confirm/audit + sim đa client | KT-736 | 2,5 h | DONE | 5/5 test PASS (2 client sync, lease+TTL, optimistic version, idempotency, confirm/anti-self-approve, delta/snapshot, sim 500 bước 4 client). |
| KT-738 | **P0** **GW-03 (G0)**: `tools/vifast-uigw` (thuần `std`, `forbid(unsafe_code)`, 0 dep) — HTTP + WebSocket RFC 6455, app terminal/files mẫu, Web UI DOM thuần (khớp vector vàng JS), Agent CLI + e2e | KT-737 | 2,5 h | DONE | 6/6 test PASS (HTTP assets, 2 client WS sync + reconnect delta, Agent+Local confirm, `node` khớp 16/16 vector vàng `web/proto.js`). |
| KT-739 | **P1** **GW-04/05 (G1)**: Adapter OS `user/uigw` (`forbid(unsafe_code)`) + khung COBS serial + `tools/vifast-uigw bridge` (browser thấy danh sách tiến trình thật QEMU) | KT-738 | 3 h | DONE | **DONE 2026-12-15** (`KT-739..KT-739h`): bridge COBS + shell U-mode phát `Event::Snapshot`; **không cần `user/uigw`**, không mở `DM-02`; ROADMAP G1 ĐẠT. |
| KT-740 | **P1** **GW-06 (G2)**: `user/termsrv` semantic bọc shell thật qua `spawn` (`KT-731`), từ browser gõ `ls`/`echo`/`ps` | KT-739, KT-731 | 3 h | DONE | Đã xong **M1** (`KT-814`); **M2/M3 DONE**: `termsrv_qemu.rs` = server `term.vidl` thật (`Recv` ep 9/Reply 29, `Frame.Map/Unmap` + `CNode.Delete(window 13)` mỗi request, `TermSrv::handle`+`Reply::encode`, **luôn reply** kể cả lỗi, `put`→`DebugPutStr`, `get`→buffer client); `termsrv` giữ ring UART (`uart_console::attach`); `shell` client `cfg(shell_termsrv)` (`put`/`get` cap 51 `TEXT_MAX=384`, `END`→Notification), fallback khi vắng; `product-general.sh` 34 checks + ca âm no-net 5/5; `term-slot.sh` 14/14; Mission `product-all` 0 chuỗi `term-srv`; `check` PASS 171,5 s; **T2 #92 PASS `@a4c483c2`** (929111 ms, `build-inputs=63a84f237374a771`, `kernel-inputs=59fabb6c3df88fde`); **nightly #22 PASS 3/3** (L1 562 s, Miri 1111 s, đột biến 2982 s) + **soak 7/7 `@117132fd`** (166/364/499/519 s + 13/11/13 s), `inputs=63a84f237374a771`; `DM-04` không mở. |
| KT-741 | **P2** **GW-07/08 (G3)**: Files semantic trên `fssrv` + reconnect `last_seq` & test 2 client trên QEMU | KT-740 | 3 h | READY | **Phần host + 2-client DONE** (`@67cc16fc`): `lib/vifast-gateway-core/src/fs.rs` `FilesService` trên `fs.vidl` 10 method (list/read/write đè = unlink+open+write+sync, mkdir/remove/rename/sync, fail-closed path>24 byte), `FsSink`/`FsRequest` trong demo/live/server (có sink ⇒ structured; không sink giữ đường shell KT-822 nguyên văn), hub `ingest_guest_fs_listing/content`; `uigw-live.sh --fs-sync` (2 client đồng bộ + reconnect `last_seq` delta `snapshot=0`) xanh trên QEMU; `cargo test` gateway-core/uigw **161 passed**, fssrv **41 passed**; `uigw-os-e2e.sh` 18/18. **Còn**: nối `FsSink` vào hub cho ảnh QEMU (cần tiến trình guest gọi `fs.vidl` qua `FS_EP` — đề xuất `KT-831`/task riêng); DM-05/06 không mở (đủ 10 method). |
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
| KT-832 | **P3** Flake x86_64 serial: FCR FIFO ngưỡng 14→1 byte (`0xC7`→`0x07`) để RDI phát ngay byte đầu, không chờ timeout ký tự 16550 | — | 1 h | READY | **Nhánh `task/kt832-x86-uart`** (worktree `wt-x86-uart`, chưa merge): `serial.rs` + `comirq.rs` doc + test host `boot.rs`; tái hiện harness 5/250 ≈ 2% đỏ → **63/63 PASS** sau sửa; `--red-selftest` 10/10; chưa chạy runner thật×10/clippy x86 (hết giờ đêm) ⇒ cần T2 (gồm `product-x86_64.sh`×10/selftests) + **nightly/soak** phiên sau (chạm `kernel/`). |
