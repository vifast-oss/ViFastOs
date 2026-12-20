# NOW — điểm vào nhanh cho phiên AI Agent

> Tệp tầng 1 (đọc cùng `AGENTS.md` và `agent/STATE.md`). Chi tiết trạng thái/bằng chứng ở
> `agent/STATE.md`; lộ trình ở `docs/ROADMAP.md`; nhu cầu kernel ở `agent/DEMAND.md`.
> Bản đầy đủ trước đợt dọn 2026-12-18 lưu ở tag **`docs-archive-2026-12-18`**
> (`git show docs-archive-2026-12-18:agent/NOW.md`).

## Trạng thái (2026-12-20 12:45 JST)

- **M1 ĐẠT** — T2 Đợt 0 118/118 `@94808892` + nightly core 3/3 `@38b54684` + soak 7/7 `@ad1de18e`
  cùng inputs `1da7be5802df77dc`. 8 task M1 (`KT-858/866/871/879/881/882/884/885`) **DONE**.
- **Kế hoạch v0.1.3** (`D2-395`, `agent/JOURNAL/v0.1-ke-hoach-20261219.md`): **41 task** v0.1
  (`KT-855..KT-892`, gồm `865b/866b/880b`): **28 DONE, 5 READY (`KT-865b`/`KT-866b`/`KT-870`/`KT-883`/`KT-889`),
  0 REVIEW, 8 BLOCKED** (`KT-867`/`KT-872`/`KT-873`/`KT-874`/`KT-875`/`KT-876`/`KT-880`/`KT-880b`);
  toàn sổ **134 hàng — 120 DONE, 5 READY, 0 REVIEW, 9 BLOCKED** (`KT-732` + 8 v0.1). Luôn đọc `QUEUE.md`.
- **KT-865 DONE — auth core (v0.1-10)**: code `2df67b20` (base `accaa893`), journal `kt865-auth-core-20261220.md`.
  `auth.rs`/`crypto.rs` mới; pairing **chỉ Local** (`Alt+P` Agent, `Alt+T` Remote-ro 10 s, `Alt+R` revoke-all;
  RNG guest KT-882, vắng ⇒ fail-closed + `pair_denied`); token `vf1_` + 32 B entropy, registry chỉ lưu
  `SHA-256("vifast-token-v1" || token)` + actor/profile/TTL/scope; actor từ token; hết hạn/revoke đóng WS,
  nhả lease, huỷ Confirm; audit mint/revoke/expire; guest WS nhận Bearer (query rỗng khi có token; legacy
  `?role=` còn → KT-865b); check 59/59 PASS; host `kt865_auth` 9/9, `kt865_ws_auth` 7/7; QEMU
  `kt865-auth.sh` 15/15 (dương + âm no-RNG; audit sạch; 0 PANIC); `termsrv_desktop.elf` **101/160**
  (+5 trang; ELF 307.720 B, sha256 `768312c2…`); SHA-256/HMAC API cho KT-866b.
- **KT-886 DONE — DM-20 (v0.1-31)**: code `1d65993f` (+`bec32394`/`47a5d218`), merge `b2424d22`;
  journal `kt886-rig-cnode-20261220.md`. Rig app U-mode CNode riêng (slot 11, self + bridge + Frame + bộ nhớ
  + `fault_ep`; **0** cap FS/net/GPU/input/console/Local/procsrv), không `spawn` chung; feature `app-rig`/
  `app-rig-fault` (0 byte ảnh khác); đỏ-trước `app-rig.sh` 9 đỏ + `desktop.sh` 6/21 + legacy-spawn lộ cap
  7 FS/45 net/5 PS; xanh `app-rig.sh` 18/18 (lặp 9/9), `--fault` 19/19, `desktop.sh` 21/21, `spawn.sh` 93/93,
  `product-smp` 56/56, `product-riscv64` 80/80; check PASS 256.629 ms; budget app-rig 167.648/262.144 B,
  stack 26.648/49.152 B; 0 byte termsrv; T2 + nightly `@b2424d22` ⇒ DONE; `DM-20` ĐÓNG.
- **T2 + nightly `@b2424d22`** (cây sạch): T2 118/118 PASS (`kt865-886-t2-pass3-20261220.log`; wall
  1573835 ms; inputs `9a54042303286e98`, kernel-inputs `6303d32d32074272`, dirty=0) + nightly --core 3/3 PASS
  (`kt865-886-core-20261220.log`; L1 557 s, Miri 778 s, mutants 2875 s; cùng inputs). 2 lượt T2 đỏ trước
  (git-guard neg-test song song; spawn reap/wait) là race harness/procsrv đã phân loại
  `kt865-886-tich-hop-20261220.md` §3.1; `termsrv_desktop.elf` **101/160** (còn 59; M2 ≤115, M3 ≤140, M4 ≤148).
- **Đã xong khác**: `KT-888` DONE (DM-21; T2 + core `@ca53c497`, inputs `9f86e4fc655b12ef`), `KT-892` DONE
  (A2; T2 `@d60e0e3c` + core `@c0ebaaa0`), `KT-887`/`KT-891`/`KT-885`/`KT-879`/`KT-881`/`KT-882`/`KT-884`/
  `KT-871`/`KT-866`/`KT-858` DONE; `KT-855/856/857/859/860/862/864/868/869/877/878/890/861/863` DONE.
- **Chờ/khóa**: READY `KT-865b`, `KT-866b`, `KT-870`, `KT-883`, `KT-889`; `KT-867` chờ `KT-865b`;
  `KT-872` chờ `KT-870/871/883/886`; `KT-873` chờ `KT-872/880/884`; `KT-880` chờ `KT-889`; `KT-880b` chờ
  `KT-880/883/859`; `KT-874` chờ `KT-865b/866b/873/880b`; `KT-875` chờ `KT-858/861/863/867/868/872/874/881/880b`;
  `KT-876` chờ `KT-875`; `KT-732` BLOCKED; `KT-848` chờ K5′; `DM-17`/`DM-18`/`DM-19`/`DM-20`/`DM-21b`/`DM-21`
  đóng; `DM-08` chờ A0; K6 còn `N1`/`N3` MỘT PHẦN.
- **Bước kế tiếp**: giao `KT-866b` (audit head/anchor/verifier) + `KT-865b` (WS transport, bỏ `?role=`) +
  `KT-883` (native renderer generic) → merge + T2/nightly → `KT-867`/`KT-870`/`KT-889`/`KT-880`/`KT-872` →
  `KT-880b`/`KT-873` → `KT-874`/`KT-875`/`KT-876`.
- **Bằng chứng neo**: T2 118/118 `@b2424d22` + core 3/3 `@b2424d22` (KT-865+KT-886, inputs
  `9a54042303286e98`); `kt865-886-t2-pass3-20261220.log`, `kt865-886-core-20261220.log`,
  `kt865-886-tich-hop-20261220.md`, `kt865-auth-core-20261220.md`, `kt886-rig-cnode-20261220.md`;
  KT-888 `@ca53c497` (T2+core, inputs `9f86e4fc655b12ef`); KT-892 `@d60e0e3c`/`@c0ebaaa0`; M1
  `@94808892`/`@38b54684`/`@ad1de18e`; `nightly/nightly-20261220-022630-b2424d22/`.

## Điểm vào & lệnh hay dùng

- `./bin/vifast ui os --disk os.img --build` (Web Desktop đĩa bền) · `./bin/vifast ui desktop --disk os.img`
- `./bin/vifast ui live --all --seconds 10` · `bash test/boot/desktop-sync.sh` ·
  `bash test/boot/guest-ws-direct.sh` · `bash test/boot/term-resize.sh` (unpaced) ·
  `bash test/boot/dm17-preempt.sh` (alias) · `bash test/boot/net-listen.sh` · `bash test/boot/editor.sh`
- `./bin/vifast nightly --core` · `./bin/vifast nightly --soak` · `./bin/vifast check` ·
  `./bin/vifast gate --fast`
- Kế hoạch gần nhất: **`agent/JOURNAL/v0.1-ke-hoach-20261219.md`**, `agent/JOURNAL/kt892-a2-20261220.md`,
  `agent/JOURNAL/kt891-brief-a2-a1-20261219.md`, `agent/JOURNAL/kt887-tran-trang-20261219.md`,
  `agent/JOURNAL/dm18-ke-hoach-20261219.md`; nhật ký mới `kt861-web-parity-20261219.md`,
  `kt863-allocator-leak-20261219.md`, `kt890-*`; cũ `u5.3-chot-so-20261219.md`,
  `kt850-dm17-preemption-20261218.md`, `kt849-t2-hardening-20261218.md`.
- Kiến trúc gateway: `agent/JOURNAL/kien-truc-headless-ui-gateway.md`; quy trình phát triển:
  `agent/JOURNAL/quy-trinh-phat-trien.md`.

## Giới hạn & nợ đã biết

- **Files** (desktop): chỉ tệp thường gốc `/`, tên ≤ 23 B, Preview ≤ 256 B; chưa create/rename ở panel
  Files; ẩn + chặn `/audit.log`; audit hash-chain **không** phát hiện cắt đuôi khi không có head ngoài.
- **Desktop**: Processes thật DONE (`KT-884`; nợ tên state → `KT-873`); **native renderer cứng 3
  panel** (`KT-883`, READY); tablet chỉ QEMU `virt`/`product-desktop`; chưa chuột phải/cuộn/kéo;
  Editor chỉ append + backspace, tệp > 512 B từ chối mở, Local save không audit; không kill con
  foreground (`KT-841a`); legacy `OP_*` bump ở `fs_qemu` (`KT-843`); Web Terminal chưa có action
  `run`, modal Confirm cần render mark (mở sau KT-883).
- **Mạng/WS**: netsrv tối đa **2 listener**, accept queue 2, RTO mới có SYN+ACK/FIN (`KT-868` DONE),
  **thiếu TX-data RTO/linger**; 4th WS conn nhận HTTP 503 (0 heap thêm; race accept/503 đã đóng
  `KT-853`); reply net dùng chung với shell, handshake ≤ 1 s/slot, không TLS; idle đo 4.00 % median
  (`KT-858` DONE); nợ `aarch64`/`x86_64` và Mission `product-all` chưa `wfi` (`DM-18` đóng).
- **Kernel**: `DM-17` đóng; workaround `D2-381` đã gỡ; build script kernel không rerun mỗi lượt
  (`KT-854`); `proc_rt.rs` 1.391 dòng (r`proc_rt/runtime.rs` tách ở KT-892); nợ `run_device_srv`/
  `proc_spawn_pool`/`proc_pager`/`proc_irq` còn `Task::new`/by-value (follow-up out-param, không chặn
  DM-21; `proc_spawn_pool` inline làm frame `run` 10.080→12.416 B @160); entry REG cũ nếu TCB ObjId
  tái dùng trước `register`; `product-net` thuần lỗi build `ns_up` có sẵn từ trước.
- **Tin cậy**: RNG fail-closed (`KT-882` DONE); policy/audit (`KT-866` DONE); token/pairing/core
  (`KT-865` DONE); **chưa head/verifier ngoài (`KT-866b` READY)**; actor còn nhận legacy `?role=` khi
  không có Authorization (`KT-865b` READY); `spawn` con dùng chung root CNode (`KT-886` DONE — rig app
  CNode riêng slot 11 + `fault_ep`, DM-20).
- **ViFastKey**: spike `KT-878` — stock +≈47 trang, heap ≥112 KiB, **không lắp**; hướng A `KT-885`
  đạt **trong harness** (+9,4 trang, heap 0 B, 10.404/10.404; commit `71e1a68` cục bộ); chưa vendor/pin
  (`KT-889` READY), chưa nối UI, chưa thêm dependency sản phẩm.
- **Web**: renderer đã generic theo Role/action (`KT-860` DONE); checker `KT-881` DONE; panel Files
  semantic qua `hub --desktop-relay` trống; host relay/console-parse còn; relay đồng bộ terminal;
  hosted Web UI không còn option Local (`D2-380`).
- **Bộ nhớ/trang**: heap desktop free-list 64 KiB (`KT-862` DONE); **`termsrv_desktop` 101/160 trang**
  (KT-865 +5; KT-888 DONE: cap profile-gated 160/96, ratchet `<used>/<cap>`; còn 59 trang; ratchet M2 ≤115,
  M3 ≤140, M4 ≤148); KT-890 tách `termsrv_qemu/` dùng `--remap-path-prefix` giữ path bytes (nợ: gỡ
  remap sau KT-888); chưa dynamic PageSource/broker/quota; CNode 64 ô/`RAM_UNTYPED` dùng chung.
- **Cổng**: flake tải đã gặp — spawn `caps` 203/202 (T2 M1 attempt4 + KT-892 pass1), net-nc `recv`
  Timeout, actor-roles treo sau `ifconfig`; log ở `kt892-flake-20261220/`; trước A2 cũng đỏ dưới tải.
  RTC harness flaky; marker `native sel` có thể dính cuối dòng shell; T2 KT-865+KT-886 đỏ 2 lượt trước
  do race harness/procsrv (git-guard `--selftest-parallel` đếm worktree 11→10; `spawn.sh` check reap/wait
  trước khi procsrv tiêu thụ `FAULT_EXIT` — `wait` 65535/137, `recv exit` sau `wait`) đã phân loại
  (`kt865-886-tich-hop-20261220.md` §3.1; log cùng thư mục); pass3 118/118 cùng cây; K6 còn `N1`/`N3`
  MỘT PHẦN (`agent/BLOCKED.md`).
- **Lịch sử & bài học** chắt từ kế hoạch/nhật ký cũ: `docs/hien-trang/08-lich-su-u1-u3.md`; toàn văn
  cũ ở tag `docs-archive-2026-12-18`.

## Việc gần nhất đã chốt

- **KT-892 DONE** — A2 (DM-21b): bỏ 13 bản sao by-value + `Detached` khỏi stack boot (static
  `Boot`/`BOOT_LOAD`, loader out-param, `Detached`/`FRESH` scratch, `Task` tại chỗ); tách
  `proc_rt/runtime.rs`; `product-all` 80/80, `product-smp` 56/56, `desktop` 15/15; stack @160
  28.312 B; T2 118/118 `@d60e0e3c`; nightly core 3/3 `@c0ebaaa0`.
- **KT-863 DONE** — leak-slope 0 B/40 chu kỳ, headroom 51.744 B, Editor 15/15, desktop-sync 16/16;
  0 byte delta ELF (harness `kt863-heap-leak.sh`).
- **KT-861 DONE** — Web parity E2E guest-direct `kt861-web-parity.sh` 17/17 (Files/Processes/Terminal/
  Confirm, 2 client, reconnect delta, no relay; ELF delta=0); nợ Terminal `run`/modal → KT-888.
- **KT-890 DONE** — tách `user/programs/termsrv_qemu.rs` → crate thư mục `termsrv_qemu/` (6 tệp),
  giữ 96/96 trang, `.text/.rodata/.data/.bss` cùng kích thước, `.data` byte-identical; sha ELF đổi do
  thứ tự module/line (đã chấp nhận, T2 sau xác nhận); check PASS; `kt884` 15/15, desktop-sync 16/16.
- **KT-891 DONE** — brief A2/A1 (`kt891-brief-a2-a1-20261219.md`): 13 bản sao = 10 `Task` + 2
  `LoadedInit` + 1 `InitPages`; đường sâu ≥56.176 B @96; A2 khả thi (biên ≥38 KiB @160); A1 phá
  `GENERAL_ENVELOPE_BYTES` (0xDF000→0x5F000 < Machine 703.944 B).
- **KT-887 DONE** — NO-GO `DM-21` nguyên trạng: stack boot 64 KiB là blocker; CNode/object/mapping/
  ELF/gate không chặn; `.rodata` 89 B.
- **Đợt merge 8 task M1 (DONE)**: `KT-858` idle (~95→4%, poll 340→7.1/s), `KT-866` policy/audit
  fail-closed, `KT-871` SDK Elm (17/17), `KT-879` input protocol, `KT-881` checker kiến trúc,
  `KT-882` RNG, `KT-884` Processes thật, `KT-885` ViFastKey hướng A.
- Các task nền đã DONE: `KT-855` baseline/`product-desktop`, `KT-856` ABI `RecvTimeout`, `KT-857`
  deadline/wfi, `KT-859` Web guest-direct, `KT-860` Web renderer generic, `KT-862` free-list heap,
  `KT-864` threat model, `KT-868` RTO SYN+ACK/FIN, `KT-869` app bridge user-space, `KT-877` ADR,
  `KT-878` spike ViFastKey.
