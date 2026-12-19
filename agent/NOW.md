# NOW — điểm vào nhanh cho phiên AI Agent

> Tệp tầng 1 (đọc cùng `AGENTS.md` và `agent/STATE.md`). Chi tiết trạng thái/bằng chứng ở
> `agent/STATE.md`; lộ trình ở `docs/ROADMAP.md`; nhu cầu kernel ở `agent/DEMAND.md`.
> Bản đầy đủ trước đợt dọn 2026-12-18 lưu ở tag **`docs-archive-2026-12-18`**
> (`git show docs-archive-2026-12-18:agent/NOW.md`).

## Trạng thái (2026-12-20 08:15 JST)

- **M1 ĐẠT** — T2 Đợt 0 118/118 `@94808892` + nightly core 3/3 `@38b54684` + soak 7/7 `@ad1de18e`
  cùng inputs `1da7be5802df77dc`. 8 task M1 (`KT-858/866/871/879/881/882/884/885`) **DONE**.
- **Kế hoạch v0.1.3** (`D2-395`, `agent/JOURNAL/v0.1-ke-hoach-20261219.md`): **41 task** v0.1
  (`KT-855..KT-892`, gồm `865b/866b/880b`): **26 DONE, 6 READY (`KT-865`/`KT-866b`/`KT-870`/`KT-883`/`KT-886`/`KT-889`), 0 REVIEW, 9 BLOCKED**;
  toàn sổ **134 hàng — 118 DONE, 6 READY, 0 REVIEW, 10 BLOCKED** (`KT-732` + 9 v0.1). Luôn đọc `QUEUE.md`.
- **KT-892 DONE — A2 (DM-21b)**: `3085c2b1` (gốc `aca8b2dd`), journal `kt892-a2-20261220.md`.
  Stack boot đỉnh @160 tạm **28.312 B ≤ 49.152** (biên tới guard 37.224 B; @96 24.264 B);
  0 đổi `smp.rs`/asm/linker; 0 unsafe mới; 0 byte `termsrv_desktop.elf`; `product-all` 80/80,
  `product-smp` 56/56, `desktop` 15/15; watermark/guard ngoài T2 5/5, 9/5, 2/2.
  **T2 118/118 PASS `@d60e0e3c`** (`kt892-t2-pass4-20261220.log`; wall 1492984 ms; inputs
  `58372a0efb54c6d3`) + **nightly --core PASS 3/3 `@c0ebaaa0`** (`kt892-core-20261220.md`; L1 557 s,
  Miri 750 s, mutants 2846 s). Ba lượt T2 đỏ trước (spawn caps 203/202; net-nc `recv` Timeout;
  actor-roles treo sau `ifconfig`) là flake tải đã phân loại `kt892-flake-20261220.md`.
- **KT-888 DONE — DM-21**: `MAX_INIT_PAGES` profile-gated **160** (`profile-general`: product-general/
  smp/desktop) / **96** (`product-all`); ratchet `<used>/<cap>` host-side trong `build_desktop.rs`
  (cargo:warning + `$OUT_DIR/termsrv_desktop.ratchet`, panic nếu vượt). `termsrv_desktop.elf`
  **96/160** (0 byte delta); đỏ-trước 97/96 `kind=Image` → 97/160 PASS, 161 reject sạch, ratchet đỏ
  161/160; `product-all` 80/80, `product-smp` 56/56, `product-general` 34/34, `desktop.sh` 15/15;
  T2 118/118 `@ca53c497` + nightly core 3/3 `@ca53c497` (inputs `9f86e4fc655b12ef`).
  **READY**: `KT-865`, `KT-866b`, `KT-870`, `KT-883`, `KT-886`, `KT-889`.
- **`termsrv_desktop.elf` 96/160** (88 + 7 stack + 1 IPC): còn 64 trang (ratchet M2 ≤115, M3 ≤140,
  M4 ≤148); `KT-890` DONE (tách `termsrv_qemu/`, ELF cùng size/ABI/trang, sha đổi do thứ tự
  module/line); `KT-861` DONE (Web parity harness 17/17, ELF delta=0; nợ Web Terminal `run` +
  modal Confirm render → KT-888 mở); `KT-863` DONE (leak-slope 0 B, headroom 51.744 B, 0 byte ELF).
- **Đã xong khác**: `KT-887` DONE (NO-GO DM-21 nguyên trạng), `KT-891` DONE (brief A2/A1 — A1 phá
  `GENERAL_ENVELOPE_BYTES`), `KT-885`, `KT-879`, `KT-881`, `KT-882`, `KT-884`, `KT-871`, `KT-866`,
  `KT-858` DONE; `KT-855/856/857/859/860/862/864/868/869/877/878` DONE.
- **Chờ/khóa**: READY `KT-865`, `KT-866b`, `KT-870`, `KT-883`, `KT-886`, `KT-889`; `KT-865b` chờ
  `KT-865`; `KT-867` chờ `KT-865b`; `KT-872` chờ `KT-870/871/883/886`; `KT-873` chờ `KT-872/880/884`;
  `KT-880` chờ `KT-889`; `KT-880b` chờ `KT-880/883/859`; `KT-874` chờ `KT-865b/866b/873/880b`;
  `KT-875` chờ `KT-858/861/863/867/868/872/874/881/880b`; `KT-876` chờ `KT-875`; `KT-732` BLOCKED;
  `KT-848` chờ K5′; `DM-17`/`DM-18`/`DM-19`/`DM-21b`/`DM-21` đóng; `DM-20` mở (KT-886); `DM-08`
  chờ A0; K6 còn `N1`/`N3` MỘT PHẦN.
- **Bước kế tiếp**: giao `KT-865` (auth core) + `KT-886` (rig app CNode riêng, DM-20) → merge +
  T2/nightly → `KT-866b`/`KT-865b`/`KT-867` (đóng M2) → `KT-883`/`KT-870`/`KT-889` → `KT-880`/
  `KT-872`/`KT-880b` → `KT-873`/`KT-874`/`KT-875`.
- **Bằng chứng neo**: T2 118/118 `@ca53c497` + core 3/3 `@ca53c497` (KT-888, inputs
  `9f86e4fc655b12ef`); KT-892 T2 `@d60e0e3c` + core `@c0ebaaa0` (inputs `58372a0efb54c6d3`);
  M1 `@94808892`/`@38b54684`/`@ad1de18e` (inputs `1da7be5802df77dc`);
  `kt888-t2-pass1-20261220.log`, `kt888-core-20261220.md`, `kt888-tran-trang-20261220.md`,
  `kt892-t2-pass4-20261220.log`, `kt892-core-20261220.md`, `kt862-t2-pass2-20261219.md`,
  `kt862-soak-20261219.md`, `kt862-core-20261219.md`; `nightly/nightly-20261219-220410-ca53c497/`.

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
- **Tin cậy**: RNG fail-closed (`KT-882` DONE); policy/audit (`KT-866` DONE); chưa
  token/pairing (`KT-865` READY), chưa head/verifier (`KT-866b` READY); actor còn lấy từ query role (`KT-865b`);
  `spawn` con dùng chung root CNode (`KT-886`/DM-20, READY).
- **ViFastKey**: spike `KT-878` — stock +≈47 trang, heap ≥112 KiB, **không lắp**; hướng A `KT-885`
  đạt **trong harness** (+9,4 trang, heap 0 B, 10.404/10.404; commit `71e1a68` cục bộ); chưa vendor/pin
  (`KT-889` READY), chưa nối UI, chưa thêm dependency sản phẩm.
- **Web**: renderer đã generic theo Role/action (`KT-860` DONE); checker `KT-881` DONE; panel Files
  semantic qua `hub --desktop-relay` trống; host relay/console-parse còn; relay đồng bộ terminal;
  hosted Web UI không còn option Local (`D2-380`).
- **Bộ nhớ/trang**: heap desktop free-list 64 KiB (`KT-862` DONE); **`termsrv_desktop` 96/160 trang**
  (KT-888 DONE: cap profile-gated 160/96, ratchet `<used>/<cap>`; còn 64 trang; ratchet M2 ≤115,
  M3 ≤140, M4 ≤148); KT-890 tách `termsrv_qemu/` dùng `--remap-path-prefix` giữ path bytes (nợ: gỡ
  remap sau KT-888); chưa dynamic PageSource/broker/quota; CNode 64 ô/`RAM_UNTYPED` dùng chung.
- **Cổng**: flake tải đã gặp — spawn `caps` 203/202 (T2 M1 attempt4 + KT-892 pass1), net-nc `recv`
  Timeout, actor-roles treo sau `ifconfig`; log ở `kt892-flake-20261220/`; trước A2 cũng đỏ dưới tải.
  RTC harness flaky; marker `native sel` có thể dính cuối dòng shell; K6 còn `N1`/`N3` MỘT PHẦN
  (`agent/BLOCKED.md`).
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
