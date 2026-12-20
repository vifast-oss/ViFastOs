# NOW — điểm vào nhanh cho phiên AI Agent

> Tệp tầng 1 (đọc cùng `AGENTS.md` và `agent/STATE.md`). Chi tiết trạng thái/bằng chứng ở
> `agent/STATE.md`; lộ trình ở `docs/ROADMAP.md`; nhu cầu kernel ở `agent/DEMAND.md`.
> Bản đầy đủ trước đợt dọn 2026-12-18 lưu ở tag **`docs-archive-2026-12-18`**
> (`git show docs-archive-2026-12-18:agent/NOW.md`).

## Trạng thái (2026-12-20 23:38 JST)

- **M1 ĐẠT**. **Kế hoạch v0.1.3** (`D2-395`): **41 task v0.1**: **36 DONE, 2 READY (`KT-873`/`KT-880b`),
  0 REVIEW, 3 BLOCKED** (`KT-874`/`KT-875`/`KT-876`); toàn sổ **134 hàng — 128 DONE, 2 READY,
  0 REVIEW, 4 BLOCKED** (`KT-732` + 3 v0.1). Luôn đọc `QUEUE.md`.
- **KT-880 DONE — IME Telex/VNI native Terminal/Editor (v0.1-25)**: code `246a28e51`, merge
  `592745f45`, sửa merge `3585c9cd3`/`db22f0849`; journal `kt880-ime-terminal-editor-20261220.md`.
  `user/uigw/src/ime.rs` (`ImeService` + `ViFastKeyEngine` vendored; `Alt+I` vòng Off→Telex→VNI→Off;
  preedit ≤128 B/≤24 phím; gating `FieldKind::compose`), `tests/ime.rs` 11, `desktop_ime.rs` nối
  Terminal/Editor; log chỉ len/dseq/heap; host 11/11, gpusrv 30+26; QEMU `kt880-ime.sh` **21/21**
  (Telex+VNI `tiếng Việt`, shell thật, sửa từ, toggle Off ASCII, heap 25320/65536 ổn định, audit
  không nội dung, 0 panic; probe marker giữ); regression desktop 21/21, editor 15/15, kt870 18/18,
  app-rig 18/18, kt865-auth 15/15, guest-direct-web 8/8; `desktop-sync` 15/16 do marker `idle tick`
  chen echo UART ⇒ sửa chẩn đoán chỉ in khi `input_bytes` không đổi (base 16/16, sau sửa 16/16);
  check PASS 289969 ms; ELF nhánh 126/160 (410120 B sha `36096b2a…`), probe 127/160; nợ
  Password/URL/Number chỉ service+host; Replace chỉ fake engine; không lưu log đỏ-trước.
- **KT-872 DONE — app ngoài mẫu process riêng (v0.1-17)**: code `33291df0a`, merge `badf8738f`,
  sửa merge `db22f0849`; journal `kt872-sample-app-20261220.md`. Feature `app-rig-kt872`/`-fault`;
  app SDK Elm `kt872_app.rs` (manifest `kt872-sample`, 4 node, TextField, `go`/`sleep`, heartbeat
  500 ms); `app_bridge.rs` 3 cap bridge 49/50/51 + Frame 4 KiB; `proc_app.rs` STACK_PAGES=6;
  `proc_ev.rs` TCB app vào `PS_REPLY` chỉ feature; `policy.rs` Agent +`go`/`sleep`; app heap 96 KiB.
  QEMU normal **35/35** (Web/Native/Agent cùng cây, Processes pid thật, go ⇒ Upsert Count:1 +
  TextField, sleep ⇒ timeout 50 tick teardown, relaunch instance=2 root=30 id≠10, audit records=12
  sạch), `--fault` **31/31** (fault_ep code 139, gateway không panic, shell/WS sống, audit 4 sạch);
  app-rig 18/18 + fault 19/19; check 191183 ms (nhánh) / 183718 ms (merge); ELF feature 118/160
  (377352 B sha `7637e7d5…`), app ELF 45408 B; nợ freelist KT-862 phiên 2, ảnh gộp IME+app chưa
  vừa heap termsrv 64 KiB (stub IME ZST + tắt self-test ở ảnh kt872).
- **Merge cycle4**: 2 xung đột nội dung `desktop.rs`/`main.rs` (giữ cả `ime` + `app_bridge`);
  clippy `idle_input_bytes` cfg(desktop_gpu); relaunch fail trên merge do `ImeState` inline ~160 B
  làm free-list termsrv 64 KiB phân mảnh (`alloc fail 2304 used=43088/65536`) ⇒ stub ZST cho ảnh
  `app-rig-kt872` (`db22f0849`), ảnh thường/app-rig giữ IME thật; KT-872 normal/fault và KT-880
  harness trên merge: 35/35, 31/31, 21/21.
- **Cổng**: check PASS 183718 ms; **T2 118/118 PASS** lần 2 `@db22f0849` (`kt880-872-t2-pass-20261220.log`;
  wall 1674154 ms; inputs `adc3f46fba33a29b`, kernel-inputs `8d1e70a23d5e50a6`, dirty=0; count=760);
  lần 1 đỏ oan L0 host `static_host` (`Connection reset by peer`; chạy riêng PASS 3/3 0,46 s) ⇒
  T-INFRA flake, giữ log. **Nightly --core/soak đợt 4 hoãn về đợt release KT-875**.
- **ELF**: `termsrv_desktop.elf` merge default **129/160** (422.408 B; sha
  `d99675cfcc1bce85e70e2dae5dec275336aaf8afc2c5678a038542b764ba4719`; KT-880 +7, KT-872 +3; còn 11
  trang tới M3 ≤140; M4 ≤148; probe `vfk-probe` 127/160).
- **Chờ/khóa**: READY `KT-873` (Files/Processes/Editor/Notes trên SDK; IME Editor), `KT-880b` (native
  TextField + Web boundary); `KT-874` chờ `KT-865b/866b/873/880b`; `KT-875` chờ
  `KT-858/861/863/867/868/872/874/881/880b`; `KT-876` chờ `KT-875`; `KT-732` BLOCKED; `KT-848` chờ K5′.
- **Bước kế tiếp**: đợt 5 `KT-880b` + `KT-873` song song (giữ ELF tổng ≤140 nếu được; trần 160) →
  merge/check/T2 → `KT-874` (docs/workflow) → `KT-875` (release: T2 + nightly core + soak 7/7,
  tag `v0.1.0`) → `KT-876` (ViScript Go/No-Go).
- **Bằng chứng neo**: `kt880-872-t2-pass-20261220.log`, `kt880-872-check-20261220.log`,
  `kt880-872-tich-hop-20261220.md` + thư mục; `kt880-ime-terminal-editor-20261220.md`,
  `kt872-sample-app-20261220.md`; trước đó `kt867-870-889-*` @8a0d0d4dd/7437dfcb0; `nightly-20261220-094031-7437dfcb0/`.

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
