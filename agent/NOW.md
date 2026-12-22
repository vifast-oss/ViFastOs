# NOW — điểm vào nhanh cho phiên AI Agent

> Tệp tầng 1 (đọc cùng `AGENTS.md` và `agent/STATE.md`). Chi tiết trạng thái/bằng chứng ở
> `agent/STATE.md`; lộ trình ở `docs/ROADMAP.md`; nhu cầu kernel ở `agent/DEMAND.md`.
> Bản đầy đủ trước đợt dọn 2026-12-18 lưu ở tag **`docs-archive-2026-12-18`**
> (`git show docs-archive-2026-12-18:agent/NOW.md`).

## Trạng thái (2026-12-22 09:20 JST — v0.1.0 ĐÃ PHÁT HÀNH + hậu v0.1.0 `KT-893`..`KT-906` DONE; T2 118/118 @c461d8f01; nightly core 3/3 @0e5e617bf + soak 7/7 @983fb4336)

- **M0–M4 ĐẠT; tag annotated `v0.1.0`**; **M5 báo cáo `KT-876` DONE** — ViScript **host-only Go /
  guest No-Go** (0 code sản phẩm; `agent/JOURNAL/kt876-viscript-go-nogo-20261221.md`). **41 task v0.1**
  (`KT-855..KT-892`, gồm `865b/866b/880b`): **41 DONE, 0 READY, 0 REVIEW, 0 BLOCKED**; toàn sổ
  **148 hàng — 147 DONE, 1 BLOCKED** (`KT-732`, ngoài v0.1; thêm `KT-893`/`KT-894`/`KT-895`/`KT-896`/`KT-897`/`KT-898`/`KT-899`/`KT-900`/`KT-901`/`KT-902`/`KT-903`/`KT-904`/`KT-905`/`KT-906` hậu v0.1.0 DONE). Luôn
  đọc `QUEUE.md`.
- **Cycle5 DONE**: `KT-873` Files/Processes/Editor/Notes trên SDK; `KT-880b` TextField native +
  Web boundary; sửa hồi quy `b9b7d5d9b`/`3c0d20989`/`028cc157e`/`83a08e1f9` (Files ListItem con trực
  tiếp Window; `WS_TX_CAP=1024`; compat `app-rig-kt872` direct tree root=10; Processes nhãn mã;
  IME Editor quiet); `KT-874` guides + workflow demo; `KT-875` đóng gói/checksum/tag; `KT-876`
  báo cáo. Journal: [`kt880b-873-merge-20261221.md`](JOURNAL/kt880b-873-merge-20261221.md) + log
  trong [`JOURNAL/kt880b-873-merge-20261221/`](JOURNAL/kt880b-873-merge-20261221/).
- **Cổng cuối (cùng inputs `bc6049c82e72db3b`, dirty=0, cây sạch)**: T2 `gate --fast` **118/118**
  `@83a08e1f9488` (wall 1.708.445 ms; pass2 đỏ 2 flake T-INFRA `product-smp -smp 8` và `spawn caps`
  rồi pass3 xanh; log giữ); nightly --core **3/3** `@81b293585` (L1 565 s, Miri 786 s, đột biến
  2.965 s, 41 mục); nightly --soak **7/7** `@d1639fbda` (162/370/504/505/9/7/9 s); `check` PASS;
  evidence nightly 23 lượt pass trong repo.
- **Hậu v0.1.0 — `KT-893` DONE (2026-12-21)**: chẩn đoán flake `spawn caps` 203/202 = cap `Frame`
  cửa sổ nhận `termsrv` (`slot=213:13`, ngoài phạm vi spawn) + lỗi harness khớp dòng cũ khi pid
  tái dùng (`wait` sớm/reap 6/7). Sửa `spawn_scope_caps` (`spawn_caps=` thêm vào pool/reap),
  harness so `spawn_caps` thay `caps` toàn cục, đồng bộ `wait`/reap (`wait_count_gt` +
  `echo wait-sync-kt893`), giữ TAP 93/không nới ngưỡng. T2 pass2 **118/118** `@874a7c054`
  (inputs `4235c221b9f9021d`, wall 1.708.714 ms; pass1 chỉ đỏ flake `product-smp` TLB đã biết);
  nightly --core **3/3** `@874a7c054` (L1 573 s, Miri 940 s, đột biến 3135 s); `check` PASS;
  evidence nightly **24 lượt** pass trong repo. Journal:
  [`kt893-spawn-caps-20261221.md`](JOURNAL/kt893-spawn-caps-20261221.md) + log
  [`JOURNAL/kt893-spawn-caps-20261221/`](JOURNAL/kt893-spawn-caps-20261221/).
- **Hậu v0.1.0 — `KT-894` DONE (2026-12-21)**: đóng flake `product-smp` TLB `timeouts=1` (mất
  1 ack ở một hart phụ): timer S-mode chen giữa lúc drain IPI đã tiêu kind `TlbFlush` và lúc
  `handle_kinds` công bố `ACKED`, trap vào `with_machine` chờ BKL mà shooter đang giữ. Sửa
  `IrqGuard` giữ `SIE = 0` suốt `drain_hart_current` (không chờ BKL trong drain); hook ktest
  đỏ-trước TAP 65 (`# drain: hits=… irq_enabled=… restored=… ok=…`), giữ TAP 71. T2 pass1
  **118/118** `@f8f2c9792` (product-smp 56/56 `timeouts=0`, spawn 93/93; inputs
  `6031af112109cc4a`, wall 1.687.175 ms); nightly --core **3/3** (L1 591 s, Miri 809 s, đột biến
  2983 s); `check` PASS. Journal:
  [`kt894-tlb-drain-20261221.md`](JOURNAL/kt894-tlb-drain-20261221.md) + log
  [`JOURNAL/kt894-tlb-drain-20261221/`](JOURNAL/kt894-tlb-drain-20261221/).
  Nightly `--soak` hậu KT-894: **7/7** `@44e5f76c6` (164/372/501/503/9/6/10 s; inputs
  `6031af112109cc4a`), evidence `JOURNAL/nightly/nightly-20261221-084555-44e5f76c6/`.
- **Hậu v0.1.0 — `KT-895` DONE (2026-12-21)**: trả `DEBT-1` — nhãn Processes dùng tên state đọc
  được (`Ready`, `BlockedOnReply`, `Inactive`, …) thay mã `0..=10`; host đỏ-trước 3 fail → xanh
  lib 43 + integration 34; `kt884` 15/15, `kt872` normal 35/35 + fault 31/31; ELF vẫn 124/160
  (không tăng trang); 0 đổi ABI/`spec`/kernel. `kt861` process checks xanh nhưng check12
  `static-host-off-ws-alive` đỏ — tái hiện trên base main `157dc9112` (không chứa KT-895) nên
  không do KT-895, ghi `DEBT-16` và đã trả ở `KT-896`. Journal:
  [`kt895-process-states-20261221.md`](JOURNAL/kt895-process-states-20261221.md) + log
  [`JOURNAL/kt895-process-states-20261221/`](JOURNAL/kt895-process-states-20261221/).
- **Hậu v0.1.0 — `KT-896` DONE (2026-12-21)**: đóng `DEBT-16` — `Invoke open` lặp lại tệp đã mở
  vẫn phát `Upsert` (`DesktopElm::notify_file_open` chạm node + mirror SDK; `open_node` so
  version trước/sau), **không sửa harness/kỳ vọng**; host test đỏ-trước `seq 18 -> 18` → xanh
  **44 lib + 34 integration**; `kt861` **17/17** (check12 xanh, heap 36088/65536, ELF 124/160),
  `kt884` **15/15**, `kt872` **35/35 + 31/31**; 0 đổi ABI/`spec`/kernel. Journal:
  [`kt896-open-upsert-20261221.md`](JOURNAL/kt896-open-upsert-20261221.md) + log
  [`JOURNAL/kt896-open-upsert-20261221/`](JOURNAL/kt896-open-upsert-20261221/).
- **Hậu v0.1.0 — `KT-897` DONE (2026-12-21)**: `kt861` stress 5 lượt lộ **4 đỏ** `alloc fail
  size=1560` ngay sau `confirm=pending` (heap 64 KiB phân mảnh vì mỗi nhịp process refresh dựng
  view/render toàn cây ~10 KiB). Sửa fast-path `DesktopElm::set_processes_in_place` +
  `refresh_processes` cập nhật nhãn tại chỗ khi số mục không đổi (thêm/gỡ vẫn qua Elm);
  **không nới heap/ngưỡng, không sửa `freelist`/harness**; host **44+34**; **14/14 lượt**
  `kt861` 17/17 (clean heap 36032/65536, ELF 124/160, 406.024 B, sha `8822bb18ec489426`),
  `kt884` 15/15, `kt872` 35/35 + 31/31; 0 đổi ABI/`spec`/kernel. Journal:
  [`kt897-heap-oom-20261221.md`](JOURNAL/kt897-heap-oom-20261221.md) + log
  [`JOURNAL/kt897-heap-oom-20261221/`](JOURNAL/kt897-heap-oom-20261221/). `DEBT-11` vẫn mở.
  Trên main sau merge: `check` PASS `189.425 ms`; T1 pass1 đỏ 1 bước `L0 test`
  `agent_follow` (T-INFRA timing; chạy riêng PASS), pass2 **PASS** `registered=119 ran=79
  skipped=40 failed=0` wall `633.288 ms` — log trong evidence KT-897.
- **Hậu v0.1.0 — `KT-898` DONE (2026-12-21)**: xử lý gốc T-INFRA `agent_follow` (T1 pass1):
  thay `sleep(500 ms)` bằng chờ `Gateway::attached_clients`/`HostedServer::attached_clients`
  (poll 10 ms, tối đa 5 s) rồi mới ingest Snapshot; giữ nguyên mọi assertion. Dọn lint test cũ
  `uigw/tests/kt866b_audit_head.rs:195` (`assert!(…)`); T0 **PASS** `3 crate`; tools tests xanh
  (`agent_follow` 1/1, 5.39 s); stress 18 lượt song song `fails=0`; 0 đổi hành vi/harness/ABI/
  `spec`/kernel. Journal: [`kt898-host-tests-20261221.md`](JOURNAL/kt898-host-tests-20261221.md) +
  log [`JOURNAL/kt898-host-tests-20261221/`](JOURNAL/kt898-host-tests-20261221/). Trên main sau
  merge: `check` PASS `202.088 ms`; T1 **PASS** `registered=119 ran=79 skipped=40 failed=0`
  wall `641.942 ms` (không còn `agent_follow` đỏ); T0 PASS `3 crate`; **T2 `gate --fast` PASS
  118/118** `@569319acf` (wall `1.744.601 ms`; `build-inputs=091bbc89493f871e`,
  `kernel-inputs=096650bb570d662d`, dirty=0) — log
  [`JOURNAL/kt898-host-tests-20261221/t2-pass-main.log`](JOURNAL/kt898-host-tests-20261221/t2-pass-main.log)
  (gom `KT-895`..`KT-898`; nightly không chạy lại vì kernel inputs không đổi).
- **Hậu v0.1.0 — `KT-899` DONE (2026-12-22 JST)**: Web Terminal **`run`** (phần một `DEBT-12`):
  Terminal thêm action `run`; `DesktopBackend` hàng đợi cố định 160 B (`cmd + '\n'`), từ chối
  `too_long`/`InvalidArgument`; `GuestDesktop::pending/consume_terminal_run`; `termsrv_qemu`
  bơm chunk 32 B vào `TermSrv::push_input` (partial giữ lại). Policy/lease/audit nguyên vẹn.
  Đỏ-trước host `Rejected UnknownAction` + ảnh cũ `kt861` check6 timeout; xanh host **46 lib +
  11/7/4/2/5/5**, `kt861` **17/17** (check6 A `Invoke run echo web-run-ok` ⇒ Ack + shell echo
  thật + Upsert cả A/B; heap `36376/65536`, ELF **124/160**), `tools` tests xanh, `check` PASS
  `260.714 ms`; T2 pass1 flake `desktop-sync` h05 (T-INFRA, phân loại riêng 1 đỏ/1 xanh + ảnh
  cũ 16/16) → **T2 pass2 118/118** @`9709e3981` (`build-inputs=d76bfbe007169544`,
  `kernel-inputs=096650bb570d662d`, dirty=0, wall `1.770.565 ms`) — log
  [`t2-pass2-pass.log`](JOURNAL/kt899-web-terminal-run-20261221/t2-pass2-pass.log). Journal:
  [`kt899-web-terminal-run-20261221.md`](JOURNAL/kt899-web-terminal-run-20261221.md).
- **Hậu v0.1.0 — `KT-900` DONE (2026-12-22 JST)**: đóng nốt **`DEBT-12`** (modal Confirm native):
  `after_ws_feed` gọi `sync_confirm_from_gateway`, nếu `ui.confirm` chuyển `None → Some` thì
  `render_now()` + marker `desktop: confirm=open panel=<tên> index=…`; `kt861` check7 **bỏ
  workaround `echo kt861-render-1`**, chờ marker render ngay sau Web `Invoke delete`. Đỏ-trước
  ảnh KT-899 check7 timeout (7/17 đỏ do cascade) → xanh **17/17** (check7 modal ngay; heap
  `36320/65536`, ELF **124/160**), host **46 lib + 11/7/4/2/5/5**, `check` PASS `263.455 ms`;
  T2 pass1 flake `product-smp` smp8 `timeouts=1` (T-INFRA/DEBT-15 tái diễn; pass2/pass3 xanh),
  pass2 flake `desktop-sync` h05 (chạy riêng 16/16), **pass3 118/118** @`5cbb511f3`
  (`build-inputs=d83f3bda84fed44d`, `kernel-inputs=096650bb570d662d`, dirty=0, wall
  `1.725.705 ms`) — log
  [`t2-pass3-pass.log`](JOURNAL/kt900-confirm-modal-render-20261222/t2-pass3-pass.log). Journal:
  [`kt900-confirm-modal-render-20261222.md`](JOURNAL/kt900-confirm-modal-render-20261222.md).
- **Hậu v0.1.0 — `KT-901` DONE (2026-12-22 JST)**: Web TextField chỉ bỏ draft lạc quan khi
  `Rejected` đúng `action_id` SetValue của ô đó (`fieldSetAid` theo node; `Rejected` action khác
  giữ draft; đúng action mới bỏ draft + hiển thị lại node). Harness Node thêm case **P**
  (đỏ-trước `webapp-case-P FAIL` → xanh `A..P`); host `web_app` 2 passed, tools tests xanh, T0
  **PASS** `1 crate`, `check` PASS `252.876 ms`; T1 trên main **PASS** `registered=119 ran=79
  skipped=40 failed=0`, wall `655.118 ms` — log
  [`t1-pass.log`](JOURNAL/kt901-web-rejected-action-id-20261222/t1-pass.log). Không cần T2 theo
  `D2-371` (chỉ Web client trong `tools/vifast-uigw`; 0 đổi guest/kernel/ABI). Journal:
  [`kt901-web-rejected-action-id-20261222.md`](JOURNAL/kt901-web-rejected-action-id-20261222.md).
- **Hậu v0.1.0 — `KT-902` DONE (2026-12-22 JST)**: bảo vệ log launcher chứa token Local:
  `tools/uigw-desktop.sh` đặt `umask 077`, thư mục log mới **0700**, `serial/qemu/static` log
  **0600** và `chmod 600` cả tệp cũ trước khi ghi token; test riêng
  `tools/test-uigw-desktop-log-perms.sh` (đỏ-trước `LOGDIR 755` → xanh). `check` PASS
  `268.957 ms`; T1 **PASS** `119/79/40/0` (wall `711.398 ms`); **T2 pass1 118/118**
  @`07c10cbbb` (`build-inputs=d83f3bda84fed44d`, `kernel-inputs=096650bb570d662d`, dirty=0,
  wall `1.716.994 ms`, 0 flake) — log
  [`t2-pass.log`](JOURNAL/kt902-launcher-log-perms-20261222/t2-pass.log). Journal:
  [`kt902-launcher-log-perms-20261222.md`](JOURNAL/kt902-launcher-log-perms-20261222.md).
- **Hậu v0.1.0 — `KT-903` DONE (2026-12-22 JST)**: Web TextField chèn/xoá tại con trỏ giữa chuỗi
  (click đọc `selectionStart`; Arrow/Home/End đổi caret cục bộ vẫn gửi `RawKey`; Commit/PassThrough
  chèn tại caret; Backspace xoá code point trước caret; `syncFieldDisplay` giữ selection). Harness
  Node thêm case **Q** (đỏ-trước `thiếu onclick` → xanh `A..Q`); `web_app` 2 passed; `check` PASS
  `254.825 ms`; T1 **PASS** `119/79/40/0` (wall `644.742 ms`) — log
  [`t1-pass.log`](JOURNAL/kt903-web-cursor-20261222/t1-pass.log). Vẫn chưa gửi `Surrounding`,
  chưa vùng chọn; không cần T2 mới theo `D2-371` (T2 gần nhất @`07c10cbbb`). Journal:
  [`kt903-web-cursor-20261222.md`](JOURNAL/kt903-web-cursor-20261222.md).
- **Hậu v0.1.0 — `KT-904` DONE (2026-12-22 JST)**: Web TextField hỗ trợ vùng chọn
  (Shift+Arrow/kéo chuột, Shift+End; Commit thay vùng chọn; Backspace xoá vùng chọn; Arrow không
  Shift thu gọn). Harness Node thêm case **R** (đỏ-trước `đầu vùng chọn phải giữ tại 2` → xanh
  `A..R`); `web_app` 2 passed; `check` PASS `267.906 ms`; T1 **PASS** `119/79/40/0` (wall
  `633.019 ms`); T2 @`f31a3a561`: lần đầu pre-flight thiếu đĩa (<5 GiB, đã dọn 6 worktree đã
  merge), pass1 flake T-INFRA `QEMU spawn` TAP 26/27 (chạy riêng **93/93**), **pass2 118/118**
  (wall `1.735.861 ms`, dirty=0, 118/118) — log
  [`t2-pass2-pass.log`](JOURNAL/kt904-web-selection-20261222/t2-pass2-pass.log). Vẫn chưa gửi
  `Surrounding`/chuyển focus; journal:
  [`kt904-web-selection-20261222.md`](JOURNAL/kt904-web-selection-20261222.md).

- **Hậu v0.1.0 — `KT-905` DONE (2026-12-22 JST)**: Web TextField Tab/Shift+Tab chuyển focus giữa
  các ô TextField đang render (`focusAdjacentTextField`; Tab không gửi `RawKey` khi có ô đích;
  một ô giữ đường cũ). Harness Node thêm case **S** (đỏ-trước `Tab phải focus ô TextField kế`
  → xanh `A..S`); `web_app` 2 passed; `check` PASS `268.649 ms`; T1 **PASS** `119/79/40/0` (wall
  `655.624 ms`); chưa chuyển focus cửa sổ/panel; T2 gần nhất 118/118 @`f31a3a561` (KT-904).
  Journal: [`kt905-web-focus-20261222.md`](JOURNAL/kt905-web-focus-20261222.md).

- **Hậu v0.1.0 — `KT-906` DONE (2026-12-22 JST)**: `test/boot/spawn.sh` đồng bộ `spawn #1`: chờ
  `# proc: recv exit` + `# product spawn reap ... check=1` trước khi kiểm reap/gửi `wait` (bằng
  chứng đỏ KT-904 T2 pass1 TAP 26/27 thiếu marker, check 87 reap=7 sau đó xanh). 2 lượt riêng
  **93/93**, `check` PASS `264.453 ms`; T2 @`c461d8f01`: pass1 flake T-INFRA `product-smp` smp8
  boot-hang (timeout ~499 s, không PANIC, timer missed=27), chạy riêng `product-smp.sh --negative
  none` **54/54** (smp1/2/4/8 `timeouts=0`, smp8 `acks=315`), **pass2 118/118** (wall
  `1.745.703 ms`, dirty=0). 0 đổi sản phẩm/`spec`/ABI/kernel; 0 thêm bước T2. Journal:
  [`kt906-spawn-sync-20261222.md`](JOURNAL/kt906-spawn-sync-20261222.md).

- **Nightly --core (2026-12-22 JST)**: **PASS 3/3** @`0e5e617bf` — L1-full 579 s, Miri 818 s, đột
  biến 2979 s; `inputs=d83f3bda84fed44d`, `dirty=0`; evidence
  [`nightly-20261221-220932-0e5e617bf/`](JOURNAL/nightly/nightly-20261221-220932-0e5e617bf/).
- **Nightly --soak (2026-12-22 JST)**: **PASS 7/7** @`983fb4336` (172/414/566/528/9/7/10 s;
  `inputs=d83f3bda84fed44d`, dirty=0) — evidence
  [`nightly-20261221-234103-983fb4336/`](JOURNAL/nightly/nightly-20261221-234103-983fb4336/);
  pmemsave trace cập nhật theo soak.
- **ELF & release**: `termsrv_desktop.elf` merge **124/160** (406.024 B, sha `259db6bc…`,
  PT_LOAD=116; M4 ≤148); ảnh `app-rig-kt872` compat **119/160** (385.544 B, sha `3025c661…`);
  bundle `artifacts/release-v0.1.0/` 8 tệp checksum 8/8 OK (ảnh 1.615.024 B sha `cfec66e0…`; đĩa
  mẫu sha `7099d906…`), manifest [`docs/releases/v0.1.0.sha256`](../docs/releases/v0.1.0.sha256);
  release note [`docs/releases/v0.1.0.md`](../docs/releases/v0.1.0.md). Launcher headless: host tĩnh
  HTTP 200, serial log có `# [UIGW] ready`/`ws listen port=8080`; `--display none` không mint token
  (cần ghế Local Alt+P/O/T/R).
- **Workflow demo đầy đủ 1 lượt**: 5/6 chặng xanh (token 15/15, ws-auth 12/12, app-demo 35/35,
  textfield-ime 14/14, audit 34/34); `roles` T-INFRA boot-hang (serial dừng `net: ifconfig`), chạy
  riêng chẩn đoán `desktop-actor-roles.sh` **6/6** (không sửa harness/ngưỡng, không chạy lại demo).
- **Nợ công khai**: `procsrv wait` trả mã cũ khi pid tái dùng (KT-893 chỉ đồng bộ harness, chưa sửa sản phẩm;
  `DEBT-14`); `product-smp` smp8 TLB `timeouts=1` tái diễn ở T2 pass1 KT-900 (T2 pass2/pass3 xanh;
  `DEBT-15`); `desktop-sync` từng flake serial mất phím (T2 pass3 16/16); freelist KT-862; ảnh gộp IME + app
  chưa vừa heap 64 KiB (KT-897 bỏ một đỉnh heap tái hiện được, `DEBT-11` vẫn mở); chưa có harness QEMU `kt873-*`; Password/URL/Number chưa có ô native; Web
  chưa `Surrounding` (đã chèn/xoá tại con trỏ — `KT-903`; vùng chọn — `KT-904`; Tab focus giữa ô — `KT-905`; chưa chuyển focus cửa sổ); `product-smp` flake tải host (`DEBT-15`) còn mở (smp8 boot-hang KT-906 pass1; chạy riêng 54/54); serial log token Local đã chặn quyền 0700/0600 (`KT-902`; vẫn nên xoá log sau khi dùng).
- **Bước kế tiếp (hậu phát hành)**: cân nhắc `DEBT-14` (`procsrv wait` mã cũ khi pid tái dùng)
  hoặc `DEBT-15` (flaky TLB `product-smp`/các nền);
  chưa soi đường drain IPI các nền khác; nếu mở guest ViScript phải có Demand Ticket riêng +
  no_std/WASI + số heap/trang + allowlist (xem báo cáo KT-876).

## Điểm vào & lệnh hay dùng

- `./bin/vifast ui desktop --disk os.img` (một lệnh + token từ `$VIFAST_OS_LOG_DIR/serial.desktop.log`,
  xem [`docs/guides/quickstart.md`](../docs/guides/quickstart.md)) · `bash tools/release-v0.1.0.sh --build`
- `./bin/vifast ui os --disk os.img --build` (Web Desktop đĩa bền — dev)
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
  foreground (`KT-841a`); legacy `OP_*` bump ở `fs_qemu` (`KT-843`); Web Terminal đã có action
  `run` (`KT-899`); modal Confirm vẽ ngay (`KT-900`).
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
- **Cổng**: flake tải đã gặp — spawn `caps` 203/202 (**đã sửa `KT-893`**: `spawn_caps` phạm vi +
  đồng bộ wait/reap; giữ log), net-nc `recv`
  Timeout, actor-roles treo sau `ifconfig`; log ở `kt892-flake-20261220/`; trước A2 cũng đỏ dưới tải.
  RTC harness flaky; marker `native sel` có thể dính cuối dòng shell; T2 KT-865+KT-886 đỏ 2 lượt trước
  do race harness/procsrv (git-guard `--selftest-parallel` đếm worktree 11→10; `spawn.sh` check reap/wait
  trước khi procsrv tiêu thụ `FAULT_EXIT` — `wait` 65535/137, `recv exit` sau `wait`) đã phân loại
  (reap/wait `spawn #8` đã đồng bộ ở `KT-893`; `procsrv` vẫn nợ trả mã cũ khi pid tái dùng)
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
