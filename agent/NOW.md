# NOW — điểm vào nhanh cho phiên AI Agent

> Tệp tầng 1 (đọc cùng `AGENTS.md` và `agent/STATE.md`). Chi tiết dài xem `docs/ROADMAP.md` và `agent/DEMAND.md`.

## Trọng tâm hiện tại

- **Tái cấu trúc `D2-372` (2026-12-15, `KT-787..KT-793`)**:
   - **Bỏ `docs/v1/` + `docs/v2/`** (chưa phát hành ⇒ không giữ hai thế hệ tài liệu); chắt vào
     `docs/hien-trang/07-lich-su-v1-v2.md`. Bỏ các tệp `docs/guides/k6-*.md` cũ; giữ nhóm tệp vận hành
     + hai toml ABI + `k1b-tcb-transition.md` (test Rust đọc). **`spec/v1-parity.toml` giữ** (danh sách
     lệnh shell là tiêu chí K6 đang chạy).
   - **Cổng**: nút cổ chai là **các lượt clippy bare-metal**, chiếm phần lớn `check`. Đã tối ưu: bước
     clippy kernel có target dir riêng + làn nền A, rồi chia **ba nhóm song song** cho vòng kbin
     (`KT-798`) ⇒ `check` nhanh hơn khoảng bốn phần mười, T2 #85 `914.2 s` (số đo ở
     `agent/JOURNAL/g1-cong.log`; kế hoạch/đo ở `agent/JOURNAL/ke-hoach-toi-uu-cong.md`).
   - **Thêm độ phủ thật**: `vifast-rt` lần đầu vào cổng; `--cfg rt_alloc` cho `u1b-std`/`urt`; ba chỗ
     **fail-open python3** → fail-closed; `t0 --selftest` từ FAIL lên PASS.
   - Nightly #18 (`@8cb690d3`, `inputs=fac03fc3d3831d53`) PASS 3/3, cây sạch.

0. **Quy trình mượt hơn (`KT-740..KT-742`, `agent/JOURNAL/quy-trinh-phat-trien.md`)**:
   - Đo được: T2 #47 wall **1715347 ms** nhưng làn `sau6` gánh **1192 s**/1888 s thời gian bước ⇒ cổng chậm vì
     **mất cân làn**, không vì thiếu CPU. Sau khi chia làn theo **tài nguyên** (không chia đều): T2 #49 wall
     **1134172 ms**, xanh, 0 flake.
   - `product-smp` (nhạy tải) về làn `sau` độc quyền; `./bin/vifast scope` in `closure-diff` để biết có được
     **tái dùng** bằng chứng `nightly` cũ (§6.3) thay vì chạy lại ~2 h; phiếu `DM-08`/`DM-09` cho phần
     còn lại (định danh 2 hash, gốc kernel `tlb timeouts`).
   - **Lặp một bước (`KT-744`/`DM-10`, đã cài)**: `./bin/vifast gate --fast --no-cache --only 41` chạy đúng
     bước đã nêu, in `PARTIAL` (không bao giờ `PASS`, không phải bằng chứng) — sửa bước nào biết ngay bước đó,
     không chờ trọn 103 bước. Chi tiết §7c trong `agent/JOURNAL/quy-trinh-phat-trien.md`.

1. **G1 ĐẠT (`KT-739..KT-739i`) — tầng trên, 0 dòng kernel/spec**:
   - `tools/vifast-uigw bridge`/`hub`: tách text console vs khung COBS, nuôi `Gateway`, `--ps-cmd` dựng
     `Snapshot` từ bảng `ps` **thật**; terminal **hai chiều**; `--ps-every-ms`; `agent --follow`.
   - Shell U-mode phát **khung `Snapshot`** dạng **hex text** (`# shell: ps-frame … hex=…`) ngay trên
     console — dữ liệu có cấu trúc từ ảnh thật, **không** mở tiến trình mới (`DM-02` chưa cần).
   - Bằng chứng thật: `bridge --serial file:<log QEMU> --frames 1` → `frames_ok=1 events=1`;
     `tools/uigw-demo.sh --from-log <log>` dựng cây có `Processes` `pid=45/47/49 state=Ready`.
   - **G2-hosted**: cửa sổ `Files (guest)` từ `ls` thật (`hub --ls-every-ms`, entry đứng trước dòng tổng kết);
     log QEMU thật cho `f hello.elf`, `f u1a.elf`.
   - **G4-hosted**: `GET /audit` (JSONL) + `hub --audit-log` ghi nối ra tệp; `GET /health` chẩn đoán sống
     (một dòng JSON: `seq`/`nodes`/`audit`/`dedupe_keys`/`clients`, không cần WS); demo in bản ghi thật
     `{"actor":"agent:1",…,"outcome":"allowed"}`.
   - **G3-hosted**: 2 tab thấy cùng cập nhật; nối lại `last_seq` ⇒ delta liền mạch, rơi khỏi `MAX_EVENT_LOG`
     ⇒ tự Snapshot (`KT-739l`).
   - **Web**: bảng *Cây ngữ nghĩa* (mọi cửa sổ, kể cả do guest đẩy lên) + *Kiểm toán* poll `/audit` (`KT-739m`).
   - **Chạy sống một lệnh**: `bash tools/uigw-live.sh --build` — QEMU thật + `hub` + `agent --tree`, in
     `# live: OK — shell thật trả về danh sách tiến trình…` (`KT-739n`); thêm `--two-tabs` để kiểm G3
     (hai tab cùng thấy lệnh vừa gõ trên guest + `GET /audit` ghi `allowed`); `--fs` để guest mount đĩa
     thật và `ls` trả `f hello.elf` ⇒ cửa sổ `Files (guest)`; mục tệp có `open`/`delete` ⇒ `cat`/`rm`
     trên shell thật (đã chứng minh `rm path=/hello.elf ok`, sau đó `ls n=0`).
   - **G4 sống**: `--g4` ⇒ agent gửi dồn bị chặn `# spam: sent=35 ok=30 rejected=5 first_reason=RateLimited`
     và audit ghi `rejected`.
   - **G3 sống**: `--g3` ⇒ tab mất mạng nối lại bằng `last_seq` nhận **delta** (`nodes=5 snapshot=0
     text_ok=1`), không nhận Snapshot.
   - **Toàn bộ bằng chứng một lần boot**: `./bin/vifast ui live --all --seconds 10` (transcript mẫu
     `agent/JOURNAL/g1-live-all.log`) — fs, hai tab, resume delta, phá huỷ, scope, overflow, hạn mức, render.
   - **G3 Snapshot**: `--g3b` ⇒ tab vắng 300 sự kiện (log 256) ⇒ nối lại nhận **Snapshot**
     (`snapshot_seen=1 overflow=300 text_ok=1`), không phải delta.
   - **G4 scope**: `--g4c` ⇒ `remote lease=rejected:Forbidden outcome=no-lease`, `local lease=ok outcome=ok`
     (đã xoá `notes.txt`); hai probe trả lease ngay nên chạy chuỗi `--g4b --g4c` được.
   - **G4 phá huỷ**: `--g4b` ⇒ agent xin vé (`ticket=1 reason=needs-confirmation`), `local` duyệt ⇒
     `README.txt` bị xoá, audit `confirmed=1`.
   - **Một lệnh**: `./bin/vifast ui` (demo host) · `./bin/vifast ui live [--fs --render F]` (QEMU thật) ·
     `./bin/vifast ui build`; web có panel `Tiến trình trên guest` + `Tệp trên guest` (nút Mở/Xoá chạy thật).
   - **G5 lát đầu**: `vifast-uigw render --out ui.svg` + `tools/uigw-live.sh --render /tmp/g5-ui.svg`
     — cùng cây Semantic UI nhưng vẽ SVG (3 cột Terminal/Files/Processes), không cần browser.
   - **G5 raster**: `... --render /tmp/g5-ui.png` vẽ **PNG** bằng font 16×16 (`glyph16`)
     (tự đóng gói PNG, không crate ảnh; 10/10 test render); `--from-log <log>` phát lại log KHÔNG cần
     QEMU, `--scale 2` cho ảnh 1920×1280.
   - Bài học T2 #50 (byte `0x00` làm `grep` coi log là binary): `agent/JOURNAL/t2-50-binary-console-bai-hoc.md`.

2. **Dọn tài liệu 4 tầng ngữ cảnh (`KT-733..KT-735`)**:
   - Đã tạo tag lưu trữ **`docs-archive-2026-12`** trên `5accaa45`, xoá 1.477 tệp lịch sử/log dư, giữ đủ tập ghim cổng (`verify-numbers`, `k6-evidence`, `nightly-evidence`, `scope-table`, `parity-baseline`, `build-identity`, `check_report`).
   - Thay bộ `docs/` v1 lỗi thời bằng [`docs/README.md`](../docs/README.md), [`docs/ROADMAP.md`](../docs/ROADMAP.md) và `docs/hien-trang/00..06`.
   - Thêm checker `tools/check-doc-links.py` (chặn link gãy + giữ ngân sách dòng Tầng 1) nối vào `vifast check`.
2. **Headless UI Gateway — pha G0 chạy thật trên host (`KT-736..KT-738`)**:
   - `lib/vifast-ui-proto` (`no_std + alloc`, `forbid(unsafe_code)`, 0 dep): schema Semantic UI v1, codec LEB128, khung COBS, vector vàng `golden/v1.txt`.
   - `lib/vifast-gateway-core` (`no_std + alloc`, `forbid(unsafe_code)`, 0 dep): State Store, Event Log có `seq`, snapshot/delta reconnect, Writer Lease + timeout, idempotency `action_id`, optimistic `expected_version`, Policy + Confirmation + Audit, sim đa client tất định.
   - `tools/vifast-uigw` (thuần `std`, `forbid(unsafe_code)`, 0 dep): server HTTP + WebSocket RFC 6455, app terminal + file manager mẫu, Web UI DOM thuần, Agent CLI.

## Kế hoạch thực thi tiếp theo — OS cơ bản có giao diện (`D2-373`)

Đặc tả chi tiết, thiết kế từng task, test đỏ-trước và DAG phụ thuộc xem tại [`../docs/KE-HOACH-OS-CO-BAN-GIAO-DIEN.md`](../docs/KE-HOACH-OS-CO-BAN-GIAO-DIEN.md).

- **Bắt đầu ngay**: `./bin/vifast agentctl next --project v2` → **`KT-740`** M2–M3 (`termsrv.elf` server thật + shell client `term.vidl`), kế đó `KT-826`/`KT-827`/`KT-828`.
- **Chặng 2 — U2, đang mở**:
  - **`KT-825` DONE (`DM-02`)**: `MAX_PROCS` 6→12 chỉ `profile-general`; `slot_index`/`set_load_slot` fail-closed (`LoadError::SlotRange`); rig `proc_termsrv` (feature `term-srv` chỉ `product-general`) nạp `termsrv_qemu.elf` ô 6 + cap Endpoint shell ô 53; `proc_rt.rs` 1428 (tách `proc_halt.rs`); `term-slot.sh` 14/14.
  - **`KT-740` M2/M3 DONE**: `termsrv_qemu.elf` = server `term.vidl` thật (`Recv` ep 9/Reply 29, `Frame.Map/Unmap` + `CNode.Delete(window 13)`, `TermSrv::handle`, luôn reply, `put`→`DebugPutStr`, `get`→buffer client); `termsrv` giữ ring UART (`uart_console::attach`); `shell` client `cfg(shell_termsrv)` (`put`/`get` cap 51, `TEXT_MAX=384`, `END`→Notification), fallback khi termsrv vắng; `product-general.sh` 34 checks + ca âm no-net 5/5. Mission `product-all` không kéo `term-srv`. Chi tiết: [`JOURNAL/ke-hoach-kt740-m2m3.md`](JOURNAL/ke-hoach-kt740-m2m3.md).
  - **Bằng chứng chốt U2 tới giờ** (`@a4c483c2`, `inputs=63a84f237374a771`): `check` PASS 171,5 s; **T2 #92** PASS 103/103 (929111 ms); **nightly #22** PASS 3/3 (L1 562 s, Miri 1111 s, đột biến 2982 s); **soak 7/7 `@117132fd`** (166/364/499/519 s + 13/11/13 s).
  - **`KT-827` DONE (`DM-14`)**: `Watchdog` thuần (`vifast-plat-riscv64-logic`, 5 test host) + `proc_rt.rs` đo `last_activity` từ `uart rx_epoch`/syscalls/`u_timer`/svc/dev_irq, `WATCHDOG_SECS=600` giữ nguyên; `proc_rt` 1477/1500; `product-general` 34/34, `spawn.sh` 20/20.
  - **`KT-828` DONE**: `vifast-virtio::input` `KeyEvent` 16 biến thể + `feed_event`/`ctrl/alt/caps_lock`/`term_bytes`; 38 test input (8 mới) + 15 inputsrv; `input.sh` + `gpu.sh` 4/4.
  - **`KT-741` phần host DONE**: `FilesService` trên `fs.vidl` 10 method + `FsSink`/`FsRequest` (demo/live/server; không sink ⇒ giữ đường shell KT-822), `uigw-live --fs-sync` 2 client + reconnect `last_seq` (`snapshot=0`); 161 + 41 test, e2e 18/18. Còn nối guest (`FsSink` trong ảnh QEMU — đề xuất `KT-831`/task riêng).
  - **Đang làm**: `KT-826` (`DM-13` multi-spawn/thu hồi/`ps`/`kill`, subagent `u2-826`); sau khi merge: **1 lượt check + T2 + nightly + soak** cho cụm kernel `KT-827`/`KT-828`/`KT-741`/`KT-826`.
  - **Kế tiếp**: `KT-742` (chờ `KT-741`), `KT-829..KT-831` (U3 `product-desktop`, chờ `KT-826`).
- **Chặng 1 — U1 (`KT-820..KT-824`, 0 dòng `kernel/`, 0 dòng `spec/`) — ĐÓNG 2026-12-15 (T2 #90 + nightly #21 + soak 7/7)**:
  - `KT-820` **DONE**: `tools/uigw-os.sh` + `./bin/vifast ui os|start` (OpenSBI đa nền tảng, đĩa cũ **không** format lại, `--smoke`, `--self-check` 4/4 PASS).
  - `KT-821` **DONE**: `LiveGuestWorkspace` (hub `--serial` mặc định Live; `--demo-workspace` giữ demo), lọc `ps-frame`/poll khỏi Terminal (giữ `--log` nguyên văn), web `Local` tự `RequestWrite`.
  - `KT-822` **DONE**: File Manager guest (`cwd`/`Lên (..)`/`mkdir`/`create`/`open`→`cat` Preview/`save`→`write`+`sync`/`rename`→`mv`/`delete`→`rm`; lệnh vượt `MAX_LINE` bị từ chối fail-closed, không cắt).
  - `KT-823` **DONE**: cửa sổ `System` (`uname`/`uptime`/`date`/`free`/`df` + nút nguồn), policy thêm `reboot`/`shutdown`/`poweroff`/`mv`/`write`/`truncate` + `save`/`rename`/`create` (Agent/Remote ⇒ NeedsConfirm), `kill`/`spawn` (Ứng dụng), poll 8 s nhường lệnh người dùng.
  - `KT-824` **DONE**: `test/boot/uigw-os-e2e.sh` PASS 18/18 (2 boot cùng đĩa), `tools/uigw-live.sh --all --seconds 10` exit 0, docs `ui os`; `check` PASS 171,9 s; **T2 #90 PASS `@aada5e10`** (941468 ms, `build-inputs=25f67a98e6b956b4`, `kernel-inputs=aa3c2dae5412fa8f`); **nightly #21 PASS 3/3 `@aada5e10`** (L1 566 s, Miri 876 s, đột biến 2982 s); **soak 7/7 `@25daa10a`** (176/560/792/798 s + 13/13/14 s; `inputs=25f67a98e6b956b4`) — `G4` ĐẠT. Ghi T-INFRA: lượt soak đầu FAIL bước 6 do flake UART (`agent/JOURNAL/flake-product-x86_64-20261215.log`; chạy lại phân loại 11/11 PASS cùng inputs).
- **Vá ngoài U1 trong đêm**: `wfi` gói `cfg(target_arch="aarch64")` (`KT-811`; check 110 chạy được trên host x86_64), `boot/uefi-*/run.sh` dò cặp firmware Homebrew/AAVMF/OVMF, và `KT-819` tương thích đa nền tảng (fallback `python3`, `sha256`, `llvm-strip` theo sysroot, `lsof`→`/proc`, docs "Yêu cầu môi trường").
- **Chặng 2 — U2 (`KT-740` M2/M3, `KT-825..KT-827`, `KT-741`, `KT-742`)**:
  - **Chỉ mở rộng trên `profile-general`** (giữ Mission `StaticStore` **0 đổi byte**): `KT-825` (`DM-02`: `MAX_PROCS` 6→12 `[TK]` + rig `termsrv`), `KT-740` M2/M3 (`termsrv.elf` + shell `term.vidl`), `KT-826` (`DM-13`: multi-`spawn` + thu hồi VSpace/TCB + `ps`/`kill` con), `KT-827` (`DM-14`: watchdog theo tiến bộ `last_activity`, không nới `600 s`).
  - Gom **1 lượt T2 `--no-cache` + 1 lượt `nightly --core`** sau khi hợp nhất cụm kernel U2; nối tiếp `KT-741` (`fssrv` Files) → `KT-742` (`DM-11` audit bền trên `fssrv`).
- **Chặng 3 — U3 (`KT-828..KT-831`)**:
  - `KT-828` (`KeyEvent` đầy đủ trong `vifast-virtio`) → `KT-829` (ảnh `product-desktop`: Terminal 80×24 tiếng Việt 8×16 sống + `test/boot/desktop.sh`) → `KT-830` (renderer `gpusrv` đa panel/focus/Confirm/dirty-rect) → `KT-831` (`user/uigw` hợp nhất Native + Web + Agent + `./bin/vifast ui desktop`).
- **Bằng chứng chốt hiện tại (`@a4c483c2`, `inputs=63a84f237374a771`)**: T2 #92 (929111 ms) + nightly #22 (L1 562 s, Miri 1111 s, đột biến 2982 s) + soak 7/7 `@117132fd` (166/364/499/519 s + 13/11/13 s) — `G4` ĐẠT. U1 (`@aada5e10`, `inputs=25f67a98e6b956b4`) ĐÓNG 2026-12-15. Flake UART product-x86_64 đã ghi log (D2-07).

## 8 việc gần nhất đã chốt

- `KT-828` — `KeyEvent` 16 biến thể (`vifast-virtio::input`), 38+15 test xanh.
- `KT-827` — watchdog theo tiến bộ (`Watchdog` host-test + `last_activity` 5 nguồn đếm), `proc_rt` 1477.
- `KT-741` (phần host) — `FilesService` trên `fs.vidl` + 2 client sync/reconnect `last_seq` (`uigw-live --fs-sync`).
- `KT-740` — **M2/M3 DONE**: `termsrv.elf` server `term.vidl` thật + `shell` client (`shell_termsrv`), termsrv giữ ring UART; `product-general.sh` 34 checks; T2 #92 + nightly #22 + soak 7/7 `@117132fd`.
- `KT-825` — **U2 mở màn (`DM-02`)**: `MAX_PROCS` 6→12 chỉ `profile-general`, `slot_index` fail-closed, rig `proc_termsrv` + `termsrv_qemu.elf` ô 6, `term-slot.sh` 14/14, `product-general.sh` 28/28; T2 #91 PASS `@55ba0925`.
- `KT-824` — **e2e U1**: `test/boot/uigw-os-e2e.sh` PASS 18/18 (2 boot cùng đĩa: mkdir/write/sync/spawn hello/System/Agent delete⇒ticket+audit/boot 2 còn nguyên) + docs `ui os`.
- `KT-823` — System + policy (`reboot`/`shutdown`/`poweroff`/`mv`/`write`/`truncate`/`save`/`rename`/`create` Confirm) + kill/spawn + poll 8 s (tests 136→153 xanh).
- `KT-822` — File Manager guest: cwd/up/mkdir/create/open→cat Preview/save/rename/delete, chặn `MAX_LINE` fail-closed.
- `KT-821` — `LiveGuestWorkspace` sạch + lọc Terminal (`--log` nguyên văn) + web Local tự `RequestWrite` (117 test xanh, `uigw-live --all` exit 0).
- `KT-820` — launcher `tools/uigw-os.sh` + `ui os|start` (đĩa bền, `--smoke`, `--self-check` 4/4; sửa `shift` kép nhánh `ui`).
- `KT-819` — tương thích đa nền tảng (python3/sha256 fallback, llvm-strip sysroot, lsof→/proc, docs môi trường) + kế hoạch 3 chặng `U1→U3` (`D2-373`).
- `KT-811` — sửa `wfi` (`boot/uefi-aarch64`) để check 110 chạy trên host x86_64 + firmware đa nền tảng ở `boot/uefi-*/run.sh`.
- `KT-817` — bằng chứng **soak 7/7 `@8be1286b`** trên kernel mới (riscv64 1000/1000, aarch64 1000/1000, x86_64 600/600, x86_64-max 600/600) ⇒ `G4` ĐẠT.
- `KT-816` — bằng chứng **nightly #20 PASS 3/3 `@47e64d1f`** (L1 563 s, Miri 779 s, đột biến 2928 s).
- `KT-814` — **M1 termsrv**: crate `user/termsrv` lõi `term.vidl` + 8 test host, nối `step_user_workspace`.
- `KT-813` — gateway host: WS hết nuốt frame đầu, hub prompt-gate trần 1,5 s, `/audit?since` + poll delta, test `parse_actor`.
- `KT-811` — nợ #6: bước check 110 `UEFI host tests` (66 ca `boot/uefi-*`), check PASS 167,8 s.
- `KT-810` — nợ #5: dời logic + 5 test IOMMU sang `vifast-plat-riscv64-logic` (chạy trong `step_l0_kernel`).
- `KT-808` — web gateway: Files đúng cây, tự nối lại, `run` bỏ `expected_version`, hàng đợi xác nhận + a11y, harness node `app.js`.

## Mục đang tạm dừng / nợ mở

- `KT-732` (Q-11A hotplug PCIe): **BLOCKED/tạm dừng** — không đẩy tiếp khi chưa có Demand Ticket.
- K6 còn **2 mã `MỘT PHẦN`**: `N1` (phần cứng x86 K5′), `N3` (vế ảnh v1) — `G4` đã ĐẠT 2026-12-15. Xem [`BLOCKED.md`](BLOCKED.md).
- Nợ test ngoài workspace: **đã đóng hết** — #4 (`KT-790`/`KT-804`: 2 ca `#[cfg(rt_alloc)]` của `dma.rs` chạy trong `vifast-urt --lib`, 60 ca; 2 ca `page.rs` trong `vifast-u1b-std`, 67 ca), #5 `KT-810`, #6 `KT-811`.
- Nợ host `x86_64` (bước check 110 `UEFI host tests`): **ĐÃ VÁ 2026-12-15** (`0a1ba42d`) — `boot/uefi-aarch64/src/semihost.rs:102` gói `wfi` bằng `#[cfg(target_arch = "aarch64")]` + nhánh host `core::hint::spin_loop()`; `cargo test --manifest-path boot/uefi-aarch64/Cargo.toml` **27 ca xanh** trên host arm64, host `x86_64` hết lỗi assemble. Đổi `boot/` ⇒ `scope` đòi T2 + nightly: gom vào lượt cổng U1 (`KT-824`).
