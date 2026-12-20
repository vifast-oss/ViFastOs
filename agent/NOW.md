# NOW — điểm vào nhanh cho phiên AI Agent

> Tệp tầng 1 (đọc cùng `AGENTS.md` và `agent/STATE.md`). Chi tiết trạng thái/bằng chứng ở
> `agent/STATE.md`; lộ trình ở `docs/ROADMAP.md`; nhu cầu kernel ở `agent/DEMAND.md`.
> Bản đầy đủ trước đợt dọn 2026-12-18 lưu ở tag **`docs-archive-2026-12-18`**
> (`git show docs-archive-2026-12-18:agent/NOW.md`).

## Trạng thái (2026-12-20 19:55 JST)

- **M1 ĐẠT** — T2 Đợt 0 118/118 `@94808892` + nightly core 3/3 `@38b54684` + soak 7/7 `@ad1de18e`
  cùng inputs `1da7be5802df77dc`. 8 task M1 (`KT-858/866/871/879/881/882/884/885`) **DONE**.
- **Kế hoạch v0.1.3** (`D2-395`, `agent/JOURNAL/v0.1-ke-hoach-20261219.md`): **41 task** v0.1
  (`KT-855..KT-892`, gồm `865b/866b/880b`): **34 DONE, 2 READY (`KT-880`/`KT-872`), 0 REVIEW, 5 BLOCKED**
  (`KT-873`/`KT-874`/`KT-875`/`KT-876`/`KT-880b`); toàn sổ **134 hàng — 126 DONE, 2 READY, 0 REVIEW,
  6 BLOCKED** (`KT-732` + 5 v0.1). Luôn đọc `QUEUE.md`.
- **KT-867 DONE — TLS edge host + loopback guard (v0.1-12)**: code `ce9fb088`, journal `kt867-tls-edge-20261220.md`.
  `net_guard.rs` chặn non-loopback trước bind (static/serve/hub/relay dev); `tools/uigw-edge.py` (Python3
  stdlib TLS1.2+, HTTPS/WSS dev preview, forward byte, không sửa/log token, không quyết actor/scope/
  Confirm/audit, không ghi anchor, chỉ bind non-loopback khi có cert); guide `docs/guides/edge-tls-dev.md`
  + trust model `05` §2.7/§4; bind guard 6/6, unit 3/3, edge 26/26, QEMU `kt867-tls-edge.sh` 16/16;
  regression guest-direct-web 8/8, actor-roles 6/6, kt865-auth 15/15; check PASS 285158 ms; 0 byte
  user/kernel/lib/Cargo (TLS ngoài ELF); 0 unsafe/dep mới; nợ edge dev-only, hosted dev còn role=local
  loopback (ngoài sản phẩm).
- **KT-889 DONE — vendor/pin ViFastKey (v0.1-37)**: code `08b9c651`, journal `kt889-vifastkey-vendor-20261220.md`.
  Upstream push nhánh `kt885-no-std-slim` @ `71e1a687` + tag annotated `v0.1.3-kt885-no-std-slim` (object
  `7efa2ed7`, ls-remote xác nhận); vendor `lib/vifastkey/{vfk-core,vi-syllable}` + `vendor/arrayvec` 0.7.8
  path-dep (byte-identical crates.io, MIT/Apache; lý do `check-wake-depinfo`/R5; 0 registry dep,
  Cargo.lock root path, THIRD-PARTY 27 gói nội bộ, deny/.cargo config giữ nguyên); conformance
  **10404/10404** (telex 5252, vni 5152; transform+composer); feature `vfk-probe`: ELF **108/160**
  (336.392 B, sha `3fada7a2…`, base 102 +6 trang), desktop.sh 21/21, marker `vfk: probe pin=71e1a68
  vectors=6/6 composer=1 heap=0/65536 delta=0`; ảnh mặc định trùng byte base; rules PASS, check PASS
  182314 ms; nợ engine chưa nối UI (KT-880), `arrayvec` vendor ngoài SCAN_DIRS chứa unsafe upstream
  (dependency bên thứ ba, lead chấp nhận), chưa đo aarch64/x86_64.
- **KT-870 DONE — app subtree/lifecycle (v0.1-15)**: code `491fea2c`, journal `kt870-gateway-subtree-20261220.md`.
  `appbr` user-space + `Actor::App(u32)` tag 3 append-only (golden +3 vector `ev-app-*`; e2e 16→19);
  `app.rs`: subtree scope, quota 16 node/4096 B/30 patch/12 s/pending 8/dedupe 16, 1 app sống, heartbeat
  + timeout 50 tick, gỡ subtree/focus/preedit/session/pending, cross-subtree & Confirm/System chặn,
  audit fail-closed (REJECT_CODES +23 mã → 38), không panic; `app_selftest.rs` in-process + RNG slot
  49/50/51→54/55/56; +9 dòng watch-list `build_desktop.rs` (0 kernel runtime); host proto 37, gateway-core
  108, uigw 149, guest 56; QEMU kt870-app-subtree **18/18**, desktop 21/21, app-rig 18, kt866b 34/34,
  rng 18/18, sync 16/16, guest-direct-web 8/8, actor-roles 6/6, kt865-auth 15/15 (T-INFRA retry); check
  PASS 173784 ms; ELF **119/160** (+17 trang; 381.448 B; merge sha `5a2ada90…`); lead chấp nhận
  `id_count=2×max_nodes`; nợ chưa nối IPC app-process→gateway (KT-872), 1 app, phụ thuộc bố cục slot.
- **T2 + nightly**: check PASS 211204 ms; T2 **118/118 PASS** một lượt `@8a0d0d4dd` (`kt867-870-889-t2-pass-20261220.log`;
  wall 1685187 ms; inputs `2a8782ca788ff6ac`, kernel-inputs `e1412c4c630137f2`, dirty=0; count 755);
  nightly --core lần 1 FAIL `mut-no-netsrv` do `tools/mutants.py` không chép `vendor/` (path-dep
  `arrayvec` KT-889) — sửa `7437dfcb0` (thêm `vendor` vào `COPY_ENTRIES`, không đổi build-inputs), chạy
  lại **PASS 3/3** `@7437dfcb0` (`kt867-870-889-core-20261220.log`; L1 569 s, Miri 772 s, đột biến 2927 s;
  41/41 KILLED; `nightly-20261220-094031-7437dfcb0`); bằng chứng fail giữ trong
  `kt867-870-889-tich-hop-20261220/nightly-fail-…`. T2 evidence neo `@8a0d0d4dd` cùng inputs.
- **ELF**: `termsrv_desktop.elf` **119/160** (381.448 B; sha `5a2ada90…`; còn 41 trang; M3 ≤140 còn 21;
  M4 ≤148; M2 ≤115 đã đạt trước KT-870); probe `vfk-probe` 108/160 (base KT-889).
- **Chờ/khóa**: READY `KT-880` (IME Telex/VNI Terminal/Editor native), `KT-872` (app ngoài mẫu process
  riêng + IPC + crash isolation); `KT-873` chờ `KT-872/880/884`; `KT-874` chờ `KT-865b/866b/873/880b`;
  `KT-875` chờ `KT-858/861/863/867/868/872/874/881/880b`; `KT-876` chờ `KT-875`; `KT-880b` chờ
  `KT-880/883/859`; `KT-732` BLOCKED; `KT-848` chờ K5′; `DM-17`/`DM-18`/`DM-19`/`DM-20`/`DM-21b`/`DM-21`
  đóng; `DM-08` chờ A0; K6 còn `N1`/`N3` MỘT PHẦN.
- **Bước kế tiếp**: giao `KT-880` + `KT-872` song song → merge + T2/nightly → `KT-880b` + `KT-873` →
  `KT-874` (docs/workflow) → `KT-875` (release v0.1.0) → `KT-876` (ViScript Go/No-Go).
- **Bằng chứng neo**: `kt867-870-889-t2-pass-20261220.log`, `kt867-870-889-core-20261220.log`,
  `kt867-870-889-check-20261220.log`, `kt867-870-889-tich-hop-20261220.md`, `kt867-tls-edge-20261220.md`,
  `kt889-vifastkey-vendor-20261220.md`, `kt870-gateway-subtree-20261220.md`, `kt888-cap160-20261220/`;
  T2 @8a0d0d4dd + core @7437dfcb0 (inputs `2a8782ca788ff6ac`); trước đó KT-883/865b/866b @8b765fb6
  (inputs `d7238b2c3849d7dc`); KT-865/886 @b2424d22; KT-888 @ca53c497; KT-892 @d60e0e3c/@c0ebaaa0;
  M1 @94808892/@38b54684/@ad1de18e; `nightly/nightly-20261220-094031-7437dfcb0/`.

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
  (`KT-866b` DONE); TLS edge host dev preview + loopback guard trước bind (`KT-867` DONE; TLS ngoài ELF;
  nợ edge dev-only, host root thấy token, hosted dev `role=local` loopback ngoài sản phẩm); app bridge +
  subtree/quota/lifecycle/timeout (`KT-870` DONE; nợ IPC app-process→gateway ở KT-872, 1 app, phụ thuộc
  bố cục slot RNG 54–56/bridge 49–51); `spawn` con dùng chung root CNode (`KT-886` DONE — rig app CNode
  riêng slot 11 + `fault_ep`, DM-20).
- **ViFastKey**: `KT-889` DONE — pin `71e1a68` + tag `v0.1.3-kt885-no-std-slim` đã push upstream;
  vendor `lib/vifastkey/{vfk-core,vi-syllable}` + `vendor/arrayvec` 0.7.8 path-dep (ngoài SCAN_DIRS,
  unsafe upstream byte-identical, license MIT/Apache; lead chấp nhận); conformance 10404/10404; probe
  ELF 108/160 (+6 trang, heap 0, 6 vector trong guest); **chưa nối UI/IME** (KT-880), chưa đo
  aarch64/x86_64.
- **Web**: renderer đã generic theo Role/action (`KT-860` DONE); checker `KT-881` DONE; Web nhập token
  trong bộ nhớ tab + subprotocol (`KT-865b` DONE); panel Files semantic qua `hub --desktop-relay` trống;
  host relay/console-parse còn (dev-only); relay đồng bộ terminal; hosted Web UI không còn option Local
  (`D2-380`), hosted/relay dev vẫn `?role=`; TLS edge/loopback guard → `KT-867` READY.
- **Bộ nhớ/trang**: heap desktop free-list 64 KiB (`KT-862` DONE); **`termsrv_desktop` 119/160 trang**
  (KT-870 +17; KT-883 +1; KT-865 +5; KT-888 DONE: cap profile-gated 160/96, ratchet `<used>/<cap>`; còn 41
  trang; M3 ≤140 còn 21; M4 ≤148); KT-890 tách `termsrv_qemu/` dùng `--remap-path-prefix` giữ path bytes (nợ: gỡ
  remap sau KT-888); chưa dynamic PageSource/broker/quota; CNode 64 ô/`RAM_UNTYPED` dùng chung.
- **Cổng**: flake tải đã gặp — spawn `caps` 203/202 (T2 M1 attempt4 + KT-892 pass1), net-nc `recv`
  Timeout, actor-roles treo sau `ifconfig`; log ở `kt892-flake-20261220/`; trước A2 cũng đỏ dưới tải.
  RTC harness flaky; marker `native sel` có thể dính cuối dòng shell; T2 KT-865+KT-886 đỏ 2 lượt trước
  do race harness/procsrv (git-guard `--selftest-parallel` đếm worktree 11→10; `spawn.sh` check reap/wait
  trước khi procsrv tiêu thụ `FAULT_EXIT` — `wait` 65535/137, `recv exit` sau `wait`) đã phân loại
  (`kt865-886-tich-hop-20261220.md` §3.1; log cùng thư mục); pass3 118/118 cùng cây; đợt KT-883/865b/866b:
  T2 1 lượt + nightly sạch; agent chạy song song gặp `guest-ws-direct` treo boot `ns: register name=net`
  (1 lần), `actor-roles` retry nội bộ hub=1, timeout do tải — log trong thư mục bằng chứng task; **2 check
  trần trang cũ 96/96** đã cập nhật cap 160 (`kt861-web-parity` 17/17, `kt884-processes` 15/15; log
  `kt888-cap160-20261220/`). Đợt KT-867/870/889: nightly đầu FAIL `mut-no-netsrv` vì `tools/mutants.py`
  thiếu `vendor/` trong bản sao (path-dep `arrayvec` KT-889) — đã sửa và chạy lại PASS; K6 còn `N1`/`N3`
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
