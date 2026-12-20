# NOW — điểm vào nhanh cho phiên AI Agent

> Tệp tầng 1 (đọc cùng `AGENTS.md` và `agent/STATE.md`). Chi tiết trạng thái/bằng chứng ở
> `agent/STATE.md`; lộ trình ở `docs/ROADMAP.md`; nhu cầu kernel ở `agent/DEMAND.md`.
> Bản đầy đủ trước đợt dọn 2026-12-18 lưu ở tag **`docs-archive-2026-12-18`**
> (`git show docs-archive-2026-12-18:agent/NOW.md`).

## Trạng thái (2026-12-20 16:05 JST)

- **M1 ĐẠT** — T2 Đợt 0 118/118 `@94808892` + nightly core 3/3 `@38b54684` + soak 7/7 `@ad1de18e`
  cùng inputs `1da7be5802df77dc`. 8 task M1 (`KT-858/866/871/879/881/882/884/885`) **DONE**.
- **Kế hoạch v0.1.3** (`D2-395`, `agent/JOURNAL/v0.1-ke-hoach-20261219.md`): **41 task** v0.1
  (`KT-855..KT-892`, gồm `865b/866b/880b`): **31 DONE, 3 READY (`KT-867`/`KT-870`/`KT-889`), 0 REVIEW,
  7 BLOCKED** (`KT-872`/`KT-873`/`KT-874`/`KT-875`/`KT-876`/`KT-880`/`KT-880b`); toàn sổ **134 hàng —
  123 DONE, 3 READY, 0 REVIEW, 8 BLOCKED** (`KT-732` + 7 v0.1). Luôn đọc `QUEUE.md`.
- **KT-883 DONE — native renderer generic (v0.1-32)**: code `152c2903`, journal `kt883-native-renderer-20261220.md`.
  `gpusrv/src/render.rs` generic N cửa sổ (`MAX_WINDOWS=16`, `FieldView`, `window_rect`, style theo `Role`,
  TextField node dùng chung alloc/static, `hit_test`/`on_key` generic); bỏ hết `PANEL_*`/3 panel cứng;
  `uigw` thêm cửa sổ 4 `Text` + TextField `note`; fixture chung Web/Native `test/fixtures/kt883-tree.tsv`;
  host gpusrv 30/30, uigw 38/38, web_app 2/2, node `webapp-ok A..N`; QEMU desktop 21/21, mouse 15/15,
  sync 16/16, editor 15/15, delete-persist 18/18, term-resize 9/9, kt865-auth 15/15; check PASS 401261 ms;
  ELF +1 trang **102/160** (311.816 B; sha `0291cb10…`, ảnh cuối `833903c4…`).
- **KT-865b DONE — WS auth transport strict (v0.1-29)**: code `b3633922`, journal `kt865b-ws-auth-20261220.md`.
  `/ws` chỉ không query (mọi `?role=`/`?id=`/`?token=`/`?` ⇒ 403 trước 101); token chỉ
  `Authorization: Bearer` hoặc `Sec-WebSocket-Protocol: vifast-ui, vifast-token.<token>` (echo `vifast-ui`);
  actor/scope chỉ từ `connect_token`, xoá `parse_ws_actor`; Web ô token chỉ bộ nhớ tab + subprotocol;
  static `--ws-url` không query; harness `ws_token.sh` mint token thật qua Local pairing (`alt-p`/`alt-o`/
  `alt-t`); sửa `after_ws_feed` đồng bộ guest-direct; `Alt+O` Remote read-only; host net ws 16/16, guest
  `kt865b_ws_auth` 4/4, `kt865_ws_auth` 7/7; QEMU actor-roles 6/6, guest-ws-direct 12/12, guest-direct-web
  8/8, term-resize 9/9, lease-timeout 5/5, sync 16/16, kt855-baseline rc=0; check PASS 283914 ms; 0 byte ELF;
  nợ đường dev hosted/relay còn `?role=` (dev-only), docs token/Alt+O → KT-874.
- **KT-866b DONE — audit head ngoài + anchor + verifier (v0.1-30)**: code `1df6fdab`, journal
  `kt866b-audit-head-20261220.md`. Boot tag 32 B CSPRNG fail-closed; marker
  `# [UIGW] audit-head v=1 tag=<64hex> seq=<u64> hash=<64hex> len=<u64>` sau append+sync Ok, boot head sau
  recover trước ready; không đổi VFAU/marker cũ; anchor store host theo đĩa/seat đơn điệu; CLI
  `vifast-uigw audit-verify` exit 0 OK / 2 TAMPER-TRUNCATED-ROLLBACK / 3 UNVERIFIED / 1 lỗi + JSON; dùng chung
  `crypto::Sha256`; host 9/9 + 12/12 + clippy sạch; QEMU `kt866b-audit-head.sh` 34/34; regression audit-persist
  10/10, desktop-sync 16/16, delete-persist 18/18; check PASS; 0 byte ELF; nợ TOFU `--init-anchor`, chưa lock
  anchor đa tiến trình, `--allow-unanchored-tail`.
- **T2 + nightly `@8b765fb6`** (cây sạch, merge KT-883+KT-865b+KT-866b): check PASS 193643 ms; T2
  **118/118 PASS** một lượt (`kt883-865b-866b-t2-pass-20261220.log`; wall 1641053 ms; inputs
  `d7238b2c3849d7dc`, kernel-inputs `269debbefaab5451`, dirty=0; count=734) + nightly --core **3/3 PASS**
  (`kt883-865b-866b-core-20261220.log`; L1 571 s, Miri 901 s, đột biến 3057 s; cùng inputs);
  `termsrv_desktop.elf` **102/160** (311.816 B, sha `c940ad6f…`; còn 58; M2 ≤115 ĐẠT, M3 ≤140, M4 ≤148).
- **Đã xong khác**: KT-865/KT-886/KT-888/KT-892/KT-887/KT-891/KT-861/KT-863/KT-890 + 8 task M1 DONE.
- **Chờ/khóa**: READY `KT-867` (TLS edge host + loopback guard + tài liệu tin cậy), `KT-870` (gateway
  subtree/lifecycle app), `KT-889` (vendor/pin ViFastKey + conformance + ELF thật); `KT-872` chờ
  `KT-870/871/883/886`; `KT-873` chờ `KT-872/880/884`; `KT-880` chờ `KT-889`; `KT-880b` chờ `KT-880/883/859`;
  `KT-874` chờ `KT-865b/866b/873/880b`; `KT-875` chờ `KT-858/861/863/867/868/872/874/881/880b`; `KT-876` chờ
  `KT-875`; `KT-732` BLOCKED; `KT-848` chờ K5′; `DM-17`/`DM-18`/`DM-19`/`DM-20`/`DM-21b`/`DM-21` đóng; `DM-08`
  chờ A0; K6 còn `N1`/`N3` MỘT PHẦN.
- **Bước kế tiếp**: giao `KT-867` + `KT-870` + `KT-889` → merge + T2/nightly → `KT-880`/`KT-872` →
  `KT-880b`/`KT-873` → `KT-874`/`KT-875`/`KT-876`; cập nhật 2 check trần trang cũ 96 ngoài T2.
- **Bằng chứng neo**: T2 + core `@8b765fb6` (inputs `d7238b2c3849d7dc`); `kt883-865b-866b-t2-pass-20261220.log`,
  `kt883-865b-866b-core-20261220.log`, `kt883-865b-866b-tich-hop-20261220.md`, `kt883-native-renderer-20261220.md`,
  `kt865b-ws-auth-20261220.md`, `kt866b-audit-head-20261220.md`; KT-865+886 `@b2424d22` (inputs
  `9a54042303286e98`); KT-888 `@ca53c497`; KT-892 `@d60e0e3c`/`@c0ebaaa0`; M1 `@94808892`/`@38b54684`/`@ad1de18e`;
  `nightly/nightly-20261220-051313-8b765fb6/`.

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
- **Desktop**: Processes thật DONE (`KT-884`; nợ tên state → `KT-873`); **native renderer generic theo
  Role/Action** (`KT-883` DONE: N cửa sổ, TextField node, fixture chung Web/Native; nợ Focus/Input/raw-key/
  IME vào TextField + cửa sổ `Text` gõ phím native → `KT-880b`; `desktop_ppm.py` vẫn hình học 3 panel);
  tablet chỉ QEMU `virt`/`product-desktop`; chưa chuột phải/cuộn/kéo;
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
- **Tin cậy**: RNG fail-closed (`KT-882` DONE); policy/audit (`KT-866` DONE); token/pairing/core (`KT-865`
  DONE); WS strict `/ws` không query, Bearer + subprotocol (`KT-865b` DONE); head/anchor/verifier host-only
  (`KT-866b` DONE: tag boot 32 B, anchor store host đơn điệu, CLI `audit-verify`; nợ TOFU `--init-anchor`,
  anchor chưa lock đa tiến trình, `--allow-unanchored-tail`); đường dev hosted/relay còn `?role=` (dev-only,
  checker sản phẩm 0 hit; KT-867/874); `spawn` con dùng chung root CNode (`KT-886` DONE — rig app CNode
  riêng slot 11 + `fault_ep`, DM-20).
- **ViFastKey**: spike `KT-878` — stock +≈47 trang, heap ≥112 KiB, **không lắp**; hướng A `KT-885`
  đạt **trong harness** (+9,4 trang, heap 0 B, 10.404/10.404; commit `71e1a68` cục bộ); chưa vendor/pin
  (`KT-889` READY), chưa nối UI, chưa thêm dependency sản phẩm.
- **Web**: renderer đã generic theo Role/action (`KT-860` DONE); checker `KT-881` DONE; Web nhập token
  trong bộ nhớ tab + subprotocol (`KT-865b` DONE); panel Files semantic qua `hub --desktop-relay` trống;
  host relay/console-parse còn (dev-only); relay đồng bộ terminal; hosted Web UI không còn option Local
  (`D2-380`), hosted/relay dev vẫn `?role=`; TLS edge/loopback guard → `KT-867` READY.
- **Bộ nhớ/trang**: heap desktop free-list 64 KiB (`KT-862` DONE); **`termsrv_desktop` 102/160 trang**
  (KT-883 +1; KT-865 +5; KT-888 DONE: cap profile-gated 160/96, ratchet `<used>/<cap>`; còn 58 trang; M2 ≤115
  ĐẠT, M3 ≤140, M4 ≤148); KT-890 tách `termsrv_qemu/` dùng `--remap-path-prefix` giữ path bytes (nợ: gỡ
  remap sau KT-888); chưa dynamic PageSource/broker/quota; CNode 64 ô/`RAM_UNTYPED` dùng chung.
- **Cổng**: flake tải đã gặp — spawn `caps` 203/202 (T2 M1 attempt4 + KT-892 pass1), net-nc `recv`
  Timeout, actor-roles treo sau `ifconfig`; log ở `kt892-flake-20261220/`; trước A2 cũng đỏ dưới tải.
  RTC harness flaky; marker `native sel` có thể dính cuối dòng shell; T2 KT-865+KT-886 đỏ 2 lượt trước
  do race harness/procsrv (git-guard `--selftest-parallel` đếm worktree 11→10; `spawn.sh` check reap/wait
  trước khi procsrv tiêu thụ `FAULT_EXIT` — `wait` 65535/137, `recv exit` sau `wait`) đã phân loại
  (`kt865-886-tich-hop-20261220.md` §3.1; log cùng thư mục); pass3 118/118 cùng cây; đợt KT-883/865b/866b:
  T2 1 lượt + nightly sạch; agent chạy song song gặp `guest-ws-direct` treo boot `ns: register name=net`
  (1 lần), `actor-roles` retry nội bộ hub=1, timeout do tải — log trong thư mục bằng chứng task; **2 check
  trần trang cũ 96/96** ngoài T2 (`kt861-web-parity` 16/17, `kt884-processes` 14/15) cần cập nhật cap 160
  đã duyệt (giữ stack 7 + IPC 1); K6 còn `N1`/`N3` MỘT PHẦN (`agent/BLOCKED.md`).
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
