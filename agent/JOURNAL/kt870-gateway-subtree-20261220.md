# KT-870 — App bridge user-space: subtree/quota/lifecycle/timeout/revoke/audit

- **Task**: KT-870 (theo thiết kế KT-869 / `D2-393`) — app bridge **user-space** trong
  `vifast-ui-proto` + `vifast-gateway-core` + guest `termsrv_desktop.elf`: subtree riêng theo
  block `NodeId`, patch nguyên khối/quota/rate, vòng đời Register/Patch/Heartbeat/Close/
  Revoke/timeout 50 tick, tự gỡ subtree + input/Confirm/pending, audit `Actor::App`, codec
  `appbr`, **0 sửa ABI/syscall/kernel runtime**.
- **Worktree**: `/Users/mps/dvchd/wt-kt870`, nhánh `task/kt870`, base `eac98dcc`.
- **Ngày**: 2026-12-20 (giờ máy JST).
- **Bằng chứng**: `agent/JOURNAL/kt870-gateway-subtree-20261220/` (log đỏ-trước, xanh host,
  QEMU, ratchet/ELF, `check.log`). Tệp này + bằng chứng nằm trong commit `[KT-870]` trên
  `task/kt870`.

## 1. Thiết kế đã làm

### 1.1 Wire/protocol (`lib/vifast-ui-proto`)

- `src/appbr.rs` (**mới**, 1126 dòng): codec app bridge `APP_BRIDGE_VERSION=1`, header
  `MAGIC=[0xa7,0x50]` + u16 LE version; hạn mức wire: frame ≤4096, manifest ≤512, node ≤16,
  node bytes ≤4096, ops/patch ≤16, versions ≤32, rate ≤30, cửa sổ 120 tick, heartbeat 50 tick,
  pending ≤8, dedupe ≤16, roles ≤8/actions ≤8/fields ≤4 (chỉ `Text` — `D2-393`), action/node
  ≤8, label ≤64, text ≤256, action name ≤16, app_id ≤24, title ≤32, entry ≤24, surrounding
  ≤64, base node 24 B.
  - Kiểu: `AppRejectCode` (20 mã, `code/name/slug`, `VersionMismatch{current}`),
    `AppRevokeReason` (`local|quota|policy`), `AppManifest`, `AppNode` (children/version do
    gateway quản lý, không trên wire), `AppOp::{Upsert,Remove}`, `AppRequest::{Register,Patch,
    ActionDone,Heartbeat,Close,Surrounding}`, `AppResponse::{Registered,Patched,Ok,Rejected}`,
    `AppEvent::{TreeUpsert,TreeRemove,Focus,Blur,Commit,Replace,Invoke,Revoked}`,
    `is_app_role` (Label/List/ListItem/Button/TextField/Group), `validate_manifest`,
    `node_bytes`, `encode/decode_app_request|response|event`.
  - Validate strict: manifest version/app_id/title/entry/roles không trùng/actions thuộc
    role/field chỉ Text; quota vượt trần ⇒ `QuotaTooHigh`; role/parent/field-kind bất biến;
    mọi độ dài bounded trước khi cấp phát.
- `src/msg.rs`: `Actor::App(u32)` **tag 3 append-only** trong `w_actor`/`r_actor`.
- `src/codec.rs`: thêm `Writer::extend`, `Reader::str_bounded/vec_len_bounded/take` (dùng chung
  cho appbr, không đổi hành vi cũ).
- `golden/v1.txt`: thêm 3 vector cuối tệp `ev-app-hello 0100050309`,
  `ev-app-confirm 0107020303046e6f7465`, `ev-app-lease 01040401060307` (16 vector cũ giữ
  nguyên byte); `tests/wire.rs` thêm 3 ca; `tools/vifast-uigw/web/proto.js` `wActor/rActor`
  tag 3; `tools/vifast-uigw/tests/e2e.rs` cập nhật kỳ vọng số vector 16→19 (bổ sung, không
  nới check: mọi vector vẫn roundtrip byte-for-byte qua `node`).
- `tests/appbr.rs` (mới, 11 test): roundtrip + reject/limit + golden `Actor::App`; fuzz 8000
  biến thể decode request/response/event không panic và `Ok` phải re-encode roundtrip.

### 1.2 Authority (`lib/vifast-gateway-core`)

- `src/store.rs`: `next_id`, `reserve_id_block(count)->base` (cấp block, `next_id=base+count`),
  `add_node_with_id`, `remove_leaf`.
- `src/audit_store.rs`: `ACTOR_APP=3` encode/decode; `REJECT_CODES` `[&str; 38]` — **nối 23 mã
  app** sau index 14 (`app_removed`,`app_timeout`,`app_rejected`,`app_action_timeout`), chỉ số
  cũ không đổi (tương thích ngược).
- `src/policy.rs`: `ActorScope::app_none()`; `Actor::App` bị `evaluate` deny tuyệt đối
  (không phải client/không lease/không Confirm), `scope_for`/`action_limit`/`can_resize` trả
  rỗng/0.
- `src/auth.rs`, `tools/vifast-uigw/src/server.rs`, `user/uigw/src/guest.rs`,
  `user/programs/termsrv_qemu/{desktop,desktop_ws,desktop_pair}.rs`: nhánh `Actor::App`
  exhaustive (`app:{id}`/`app`/lease `app`); server không parse `app` từ query (app không phải
  client).
- `src/app.rs` (**mới**, 1490 dòng): authority app bridge trong `Gateway`:
  - Registry: `live` (mặc định `APP_MAX_INSTANCES=1`, `set_app_max_instances` cho test),
    `channels` (`Live`/`Closed` tombstone có dedupe/events/reason), `closed_order` bounded 32,
    hàng đợi `AppEvent` bounded 64 (`APP_EVENT_QUEUE_MAX`, patch/pending kiểm trước khi nhận,
    không drop im lặng).
  - **Quyết định KT-870 (lệch T-869-S1, ghi rõ)**: block `NodeId` cấp `id_count = 2×max_nodes`
    (root + dư), không phải đúng `max_nodes`. Lý do: id **không tái dùng** và block kín
    `[base, base+id_count)`; nếu `id_count == max_nodes` thì `QuotaNodes` không bao giờ chạm
    được (mọi node mới đều ngoài block trước khi vượt trần) và xoá node không thể tạo lại
    (mâu thuẫn T-869-Q1/Q2). `max_nodes` vẫn là trần quota node gateway áp; `AppRegistered`
    báo `id_count` đúng kích thước block thực.
  - `app_register`: kênh đã dùng ⇒ `AlreadyRegistered` (live) / `Revoked`/`NotRegistered`
    (closed); validate manifest (BadVersion/BadManifest/QuotaTooHigh) → capacity `Busy` →
    trùng `app_id` sống `BadManifest`; cấp block + root `Role::Window` label `manifest.title`;
    quota node pre-check trước khi chạm block; audit Allowed trước khi giữ; sink lỗi ⇒ fail-closed
    không sống app/không node.
  - `app_patch`: shape (`BadMessage` rỗng/`TooLarge` >16) → rate (cửa sổ 120 tick, trần
    `max_patch_rate`; patch bị `RateLimited` không chiếm op; patch lỗi hình thức không chiếm) →
    validate **toàn bộ** trên bản nháp: block thuộc instance, root chỉ đổi label/value/state,
    non-root role/parent bất biến, `field_kind` TextField⇔Some(Text), node mới `id > high_water`
    và `parent` trong subtree (kể cả parent mới khai trước trong cùng patch), `Remove` chỉ lá +
    `expected_version`, `QuotaNodes`/`QuotaBytes` tính sau patch; một op lỗi ⇒ 0 thay đổi
    cây/seq; audit Allowed rồi mới áp; `msg_id` dedupe 16 gần nhất theo instance (trả cache
    `Patched`/`Heartbeat`/`Closed`); thành công bump version root/touched + push echo
    `TreeUpsert/TreeRemove` + `reconcile_input` nếu cần.
  - Vòng đời: `app_heartbeat` cập nhật `last_seen` + dedupe; `tick` gọi `expire_apps` (quá 50
    tick ⇒ teardown timeout); `app_close`/`app_revoke(reason)`/timeout dùng chung teardown:
    gỡ subtree bằng `Remove` postorder + `Upsert` root hệ thống cho client, huỷ pending Confirm
    (`confirm_cancelled`), pending Invoke (`Rejected(App("app_removed"))`, audit
    `app_action_timeout` nếu hết hạn 50 tick), reconcile focus/preedit/input, audit cuối
    `app_close`/`app_revoke reason=…`/`app_timeout` (Allowed, actor App(instance)), tombstone
    giữ instance/reason/events/dedupe; request sau ⇒ `NotRegistered`/`Revoked` và audit reject.
  - Tương tác node app: `app_surrounding` (chỉ node app + session/field hợp lệ), `intercept_app_invoke`
    khi clientInvoke node app (đi qua policy/lease/Confirm như bình thường; app **không** nhận
    Confirm, không tự tạo action; pending Invoke chuyển `AppEvent::Invoke` với `action_id` nội
    bộ bắt đầu 1; `app_action_done` khớp action_id pending, `UnknownPending` nếu sai).
  - `src/gateway.rs`: thêm `apps: AppRegistry` + khởi tạo; `tick` gọi `expire_apps`; chặn
    `Actor::App` trong `handle_envelope_inner` (`app_forbidden` trước session/lease) và
    `handle_resize`; `execute_backend` gọi `intercept_app_invoke` cho `Action::Invoke`.
  - `src/input.rs`: route `Focus/Blur/Commit/Replace` tới app sở hữu node (4 dòng) + reconcile
    input xoá focus/preedit khi teardown.
  - `src/lib.rs`: `pub mod app`, export `AppPatched`, `AppRegistered`, `APP_EVENT_QUEUE_MAX`,
    `AppRejectCode`.
- Test gateway (mới): `tests/app_scope.rs` 9 ca (manifest/busy/dup app_id, cross-subtree,
  field-kind/role/version, atomic, quota node/bytes, rate window+reset, actor policy deny, hai
  app), `tests/app_lifecycle.rs` 6 ca (đăng ký/patch/close/restart + seq liên tục, close/revoke
  dọn focus/preedit/Confirm/pending, heartbeat+timeout 50 tick toàn subtree, audit
  actor/hash/reject codes), `tests/app_threat.rs` 5 ca (app không tạo Confirm/gọi action hệ
  thống, sink lỗi fail-closed, focus/commit/surrounding chỉ tới app sở hữu, Confirm chỉ Local
  duyệt + huỷ khi app chết, pending/dedupe/giới hạn). `tests/support/mod.rs` thêm helper
  block/manifest/gw.

### 1.3 Guest integration (`termsrv_desktop.elf`, `user/programs/termsrv_qemu`)

- `app_selftest.rs` (**mới**, 377 dòng): self-test app bridge chạy trong `termsrv_desktop.elf`
  khi cnode `termsrv` có cap bridge (`app-rig` copy ô 49/50/51). Dò bằng `NBRecv(50)` (endpoint
  rỗng ⇒ 14) + `Call(51, GetAddress=2)` (Frame ⇒ 0 + PA) — **không** dò ô 49 để khỏi tiêu thụ
  request `NBSend` mà `app_probe` có thể đã gửi. `#[inline(never)]`; gọi từ `rt_main` **sau khi
  `Desktop::init` trả về** (không gọi trong khung init: gọi trong init làm tràn stack 28 KiB —
  xem §4 debug). 10 bước: Register (appbr roundtrip, `AppRegistered` response roundtrip),
  Patch 2 node (TextField+Button, request roundtrip), echo + `AppEvent` roundtrip, OutOfScope
  (parent hệ thống, cây/seq không đổi), QuotaBytes (2 node vượt trần byte, nguyên khối),
  timeout `tick(100)` (last_seen=0 ⇒ teardown, live=0, audit `app_timeout` Allowed actor
  `app:1`), patch muộn `NotRegistered`, kênh 2 register block mới + patch + Close sạch +
  audit `app_close` + invariant cây; in marker `# [UIGW] app selftest …` và
  `app selftest done ok=1 checks=10`.
- `main.rs`: `mod app_selftest;` + block gọi sau `Desktop::init` trong `rt_main` (chỉ khi
  `bridge_present()`, chỉ ảnh có bridge).
- `termsrv_rng.rs`: **dời slot cấp phát động của RNG** `49/50/51 → 54/55/56` (BAR/DMA/IOSpace).
  Lý do tích hợp KT-886 × KT-882: `app-rig` copy 3 cap bridge vào cnode `termsrv` ô 49/50/51,
  trùng slot RNG ⇒ `Rngsrv::new` hỏng, `# [UIGW] audit-head-absent err=no-rng`. Slot 54..56
  trống trong bố cục cnode 64; sau khi dời: `# rng: bytes=2048 … ok=1`, `audit-head` seq=0/1..
  (log `kt870-boot-before-rng-slot-fix.log` giữ chứng cớ trước khi dời).
- `kernel/vifast-kbin-riscv64/build_desktop.rs`: chỉ thêm đường dẫn vào `KT742_WATCH`
  (`app_selftest.rs`, `appbr.rs`, `app.rs`, `termsrv_rng.rs`) — **không** sửa kernel runtime.
- `test/boot/kt870-app-subtree.sh` (**mới**, 287 dòng, **không** thêm vào T2 `expected.txt`):
  build `product-desktop,app-rig`, boot QEMU qua `qemu_guard` (blk+net+gpu+rng+kbd), chờ marker
  self-test + `audit-durable seq=10`, dừng riêng group QEMU của script (`qg_kill_group`), đọc
  `/audit.log` bằng `fsutil get` rồi `lib/kt865_audit_check.py --require …`, đo ELF PT_LOAD.
  18 TAP: boot desktop=1, copy 3 cap bridge, `app_probe` vẫn cô lập `present=0`, audit-recover
  records=0 + head seq=0 (RNG sống), register/patch/events/scope/quota/timeout/audit/late/
  restart+close/done, audit marker actor=app allow/deny, ≥10 audit-durable, head seq=10,
  0 PANIC/0 u-mode fault, audit log CRC/hash-chain + đủ 9 summary app_* (`records=10 seqs=1..10
  chain_bad=0 crc_bad=0 torn=0`), ratchet 119/160.
- `termsrv_qemu` file cũ (`desktop.rs`, `desktop_ws.rs`, `desktop_pair.rs`, `guest.rs`,
  `server.rs`): chỉ thêm nhánh `Actor::App` exhaustive.

## 2. Ràng buộc đã giữ

- **0** sửa `spec/`, ABI/syscall, kernel runtime (`kernel/` chỉ `build_desktop.rs` watch-list +
  harness dưới `test/`); **0** `unsafe` mới; **0** dependency mới; **0** sửa
  `Cargo.toml/lock`, `static_host_cli.rs`, `ws_guest.rs`, `audit_head.rs`, `termsrv_audit.rs`,
  renderer (`gpusrv/src/render.rs`), `vendor/`, `tools/uigw-edge*`.
- **0** `#[ignore]`/`#[should_panic]`; **0** nới ngưỡng/accept/snapshot; test mới viết
  đỏ-trước (log compile error `red-before-*`) rồi mới xanh; e2e golden chỉ tăng 16→19 vector
  append-only.
- R1 (sau `cargo fmt --all`): `app.rs` 1490, `gateway.rs` 1370, `appbr.rs` 1126,
  `build_desktop.rs` 411 (đều ≤1500); `app_selftest.rs` 377, `kt870-app-subtree.sh` 287
  (user/harness ngoài R1).
- QEMU chỉ dùng `qemu_guard` / kill group của chính script; tối đa 2 QEMU song song trong đợt
  chạy này; không `pkill`.

## 3. Kiểm tra & số đo

### 3.1 Đỏ-trước (log trong evidence)

- `red-before-appbr.log`: `cargo test -p vifast-ui-proto` trên base `eac98dcc` — thiếu
  `vifast_ui_proto::appbr`, `Actor::App` ⇒ compile error 5 lỗi (rc=101).
- `red-before-gateway.log`: `cargo test -p vifast-gateway-core` trên base — thiếu
  `AppRegistered`/`AppRejectCode`/`app_patch/app_register/app_close/...` và `Actor::App` ⇒
  compile error ở `app_scope`/`app_lifecycle`/`app_threat`/support (rc=101).
- Lỗi trung gian đã bắt khi tích hợp QEMU (log `debug-stack-overflow-inline-init.log`): gọi
  self-test trong `Desktop::init` làm khung init phình ⇒ tràn stack 28 KiB
  (`u-mode fault … va=0x400f8ff8 sepc=0x400320a0`); sửa bằng cách gọi từ `rt_main` sau init +
  `#[inline(never)]`.

### 3.2 Host tests (log trong evidence)

| Lệnh | Kết quả đo |
|---|---|
| `cargo test -p vifast-ui-proto` | **37 passed**, 0 failed, 7 binary (`green-ui-proto.log`; gồm `appbr` 11) |
| `cargo test -p vifast-gateway-core` | **108 passed**, 0 failed, 14 binary (`green-gateway-core.log`; gồm app_scope 9, app_lifecycle 6, app_threat 5) |
| `cargo test -p vifast-uigw` | **149 passed**, 0 failed, 18 binary (`green-uigw-tools.log`) |
| `cargo test --manifest-path user/Cargo.toml -p vifast-uigw-guest` | **56 passed**, 0 failed, 6 binary (`green-uigw-guest.log`) |
| `python3 tools/check-test-teeth.py` | `errors=0 warnings=0` (`check-test-teeth.log`) |

### 3.3 QEMU (log trong evidence)

| Harness | Ảnh | Kết quả |
|---|---|---|
| `kt870-app-subtree.sh` (mới, final ELF 3779…) | `product-desktop,app-rig` | **18/18** (`qemu-kt870-app-subtree.log`, `kt870-boot.log`, `kt870-audit.log`, `kt870-audit-check.log`) |
| `desktop.sh` (final ELF 3779…) | `product-desktop,app-rig` | **21/21** (`qemu-desktop-final.log`, `desktop-final-positive.log`; có self-test app + audit-head + RNG) |
| `desktop.sh` (trước fmt, ELF cf49…) | `product-desktop,app-rig` | 21/21 (`qemu-desktop.log`) |
| `app-rig.sh --no-build` | `product-desktop,app-rig` | 18 fails=0 (`qemu-app-rig.log`) |
| `kt866b-audit-head.sh` | `product-desktop` | **34/34** (`qemu-kt866b-audit-head.log`) |
| `desktop-rng.sh` | `product-desktop` | **18/18** (`qemu-desktop-rng.log`) |
| `desktop-sync.sh` | `product-desktop` | **16/16** (`qemu-desktop-sync.log`) |
| `guest-direct-web.sh` | `product-desktop` | **8/8** (`qemu-guest-direct-web.log`) |
| `desktop-actor-roles.sh` | `product-desktop` | **6/6** (`qemu-desktop-actor-roles.log`) |
| `kt865-auth.sh` lần 1 | `product-desktop` | **9/15 — T-INFRA** (`qemu-kt865-auth-run1-flake-rng-timeout.log`): boot `# rng: bytes=128 dist=60 ok=0` (dừng sau 2 mẫu do `FILL_TIMEOUT_NS=10ms` khi máy bận), `audit-head-absent err=no-rng`; driver không mint; **không phải lỗi logic** (cùng ảnh RNG xanh ở rng/desktop/kt866b; chạy lại 1 lần theo D2-07) |
| `kt865-auth.sh` lần 2 (`--no-build`) | `product-desktop` | **15/15** (`qemu-kt865-auth-run2.log`, `# rng: bytes=2048 dist=56 ok=1`) |

Ghi chú: các harness ngoài `desktop.sh`/`kt870-app-subtree.sh` chạy trên ảnh build trước bước
`cargo fmt`/sửa clippy tương đương ngữ nghĩa (ELF `cf49…`), cùng nguồn logic; `desktop.sh` +
`kt870-app-subtree.sh` chạy lại trên ảnh cuối `3779…`.

### 3.4 Cổng `./bin/vifast check` (log `check.log`)

- Lần 1 (rc=1): clippy `partialeq_to_none` tại `app.rs:460` + 16 lỗi `E_LET_UNDERSCORE` trong
  test mới (`let _ = g.tick(...)`, `let _ = decode_*`) — đã sửa (`is_some()`, `_ticks`,
  roundtrip Ok). Lần 2: **`check rc=0`** (`TỔNG check 178320 ms`); lần cuối trên cây đủ
  journal+bằng chứng: **`check rc=0`**, `TỔNG check 173784 ms` (`check.log`).
- `cargo fmt --all` + `cargo fmt --manifest-path user/Cargo.toml --all` sạch.

### 3.5 Ratchet/ELF (`termsrv_desktop.elf`)

- Baseline (đo tệp `target-task/kt846b/.../termsrv_desktop.elf`): **102/160**, 311816 B, sha256
  `c940ad6f6c6331e9eb07d73f6bd4c1a6b1c54bca287cd99462c7f3309d6b32fd`.
- Cuối (build sạch lại từ nguồn chốt; `product-desktop` và `product-desktop,app-rig` cho cùng
  byte): **`KT-888 ratchet termsrv_desktop.elf: 119/160`** (`PT_LOAD=111 stack=7 ipc=1`,
  +17 trang), 381448 B, sha256
  `37794c74a99792cf24f45c3806e27797551400e75d847de09a189886705c717f`
  (`image-build-pd.log`, `image-build-apprig.log`, `elf-pd-sha256.txt`,
  `elf-apprig-sha256.txt`; còn 41 trang dư dưới trần 160).

## 4. Nợ/giới hạn đã chứng minh

- **Chưa nối IPC app-process ↔ gateway** qua 3 ô bridge 49/50/51 (KT-872): KT-870 chỉ dựng
  authority + codec + lifecycle + audit + self-test **in-process** gọi API thật trong guest;
  vòng chính `termsrv` chưa poll req/evt. Hệ quả: request `NBSend` 0-MR của `app_probe` còn
  nằm trong endpoint 49 (vì vậy self-test dò ô 50/51, không dò 49); chưa có đường client
  ngoài thật gửi `AppRequest` tới gateway. Đã chứng minh: cap bridge + cô lập app (KT-886
  giữ 18/18 / desktop 21/21), codec + authority + audit bền trong ELF thật.
- `id_count = 2×max_nodes` là quyết định KT-870 nêu trên (khác T-869-S1) để quota/remove tái
  tạo có nghĩa; cần lead chốt nếu muốn đổi ABI `AppRegistered`/hợp đồng wire.
- Trần/tham số cố định: 1 app mặc định; event queue 64; pending 8; dedupe 16; tombstone kênh
  32; field chỉ `Text`; role app giới hạn 6 role không gồm Root/Window/Terminal/Unknown.
- Audit: mã reject app **append-only** sau index 14 (`REJECT_CODES` 38); `seq` audit là
  `Gateway.seq` hiện tại (nhiều reject cùng seq), record seq thật do store VFAU cấp.
- RNG: slot động `49/50/51` đã dời sang `54/55/56` trong `termsrv_rng.rs`; đây là phụ thuộc
  bố cục cnode `termsrv` khi `app-rig` bật — nếu kernel đổi nơi copy bridge phải cập nhật.
- `termsrv` stack 7 trang (28 KiB): self-test chạy ngoài `Desktop::init` + `inline(never)`;
  nối transport app sau này phải giữ stack (thêm code vào init/selftest dễ tràn).
- QEMU harness `kt870-app-subtree.sh` **không** vào T2 (`expected.txt` giữ nguyên); chạy thủ
  công để có bằng chứng app subtree trên ảnh thật.
- Flake T-INFRA lần 1 của `kt865-auth.sh` đã ghi log, không che; chạy lại 1 lần xanh 15/15.
