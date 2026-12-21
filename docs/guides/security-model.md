# Security model — ViFastOs v0.1 (guest-direct, Local-seat, token, audit, app)

**Phạm vi:** mô hình tin cậy của bản **v0.1.0 đã phát hành** (tag annotated `v0.1.0`; mã tham
chiếu `83a08e1f9488` + sửa cycle5; docs dựa trên KT-874/875). Nguồn sự thật là code + harness;
tài liệu này mô tả đúng hiện trạng và **nợ đã biết**. Số cổng cuối (T2 118/118, nightly core 3/3,
soak 7/7, check PASS, ELF merge 124/160) và log trong
[`../releases/v0.1.0.md`](../releases/v0.1.0.md) §8. Kiến trúc:
[`../hien-trang/05-ui-gateway.md`](../hien-trang/05-ui-gateway.md) §2, §4; hướng dẫn dùng:
[`quickstart.md`](quickstart.md), [`workflow-agent.md`](workflow-agent.md), [`limits.md`](limits.md),
TLS dev preview: [`edge-tls-dev.md`](edge-tls-dev.md).

> **Tuyên bố phòng thủ (không quá mức):** v0.1 là bản một người dùng trên QEMU, **không phải**
> production hardening. Không tuyên bố chống host root/TPM/remote anchor, không có TLS trong guest,
> chưa tamper-proof trước kẻ đọc được đĩa + anchor. Chạy `tools/check-product-path.py` trong `check`
> để chặn đường demo quay lại sản phẩm.

## 1. Ranh giới tin cậy

| Thành phần | Vị trí | Quyền / mức tin cậy | Không được làm |
|---|---|---|---|
| **Local seat** (native) | Trong guest (`termsrv`); bàn phím/màn hình native | **Gốc tin cậy v0.1**: duyệt Confirm, cấp/thu hồi token (`Alt+P/O/T/R`), preempt writer lease | Không bao giờ có đường mạng; không nhận token từ mạng |
| **Guest WS `/ws`** (`user/uigw/src/ws_guest.rs`) | Trong guest (TCB), `termsrv` | **Authority duy nhất**: kiểm token (hash/TTL/revoke/boot), gán actor/scope, policy/lease/Confirm/audit | Không query (`?role=`/`?token=`/`?` rỗng ⇒ 403 trước 101); token chỉ `Authorization: Bearer` hoặc `Sec-WebSocket-Protocol: vifast-ui, vifast-token.<token>`; không nhận `Actor::Local` từ mạng |
| **Host tĩnh** `vifast-uigw static` | Host, loopback | Chỉ `/`, `/app.js`, `/proto.js`, `/config.js`; cấu hình endpoint qua `--ws-url` (loopback `/ws`, không query/fragment/userinfo) | Không `/ws`, không giữ cây/lease/snapshot/state, không phải Local, không quyết actor/audit; bind non-loopback bị từ chối **trước khi bind** |
| **Web** | Trình duyệt (client không tin cậy) | Nhập token vào **bộ nhớ tab**, mở WS với subprotocol; hiển thị bằng `textContent` | Không `?role=`/`?token=`, không localStorage/cookie/URL/history/log; xoá token khi unload; không auto-connect/auto-lease; không tự nhận Local/Confirm |
| **TLS edge** (`tools/uigw-edge.py`) | Host, **dev preview**, ngoài ảnh | Terminate TLS 1.2+ (self-signed ephemeral), chuyển tiếp **nguyên văn** byte; trần header/body/frame/timeout/max-conns | **Không phải nguồn thẩm quyền**: không thêm/sửa `Authorization`/`Sec-WebSocket-Protocol`/`role`/`id`/`token`; không mint/revoke token; không log header/query/token; không quyết actor/scope/Confirm/audit; không ghi anchor/`audit.log`; **không phải TLS sản phẩm** |
| **Serial log** (`$LOGDIR/serial.desktop.log`, KT-875) | Host, tệp log cục bộ do QEMU ghi (`-serial file:…`; vẫn `-monitor none`; quyền 0600, thư mục mới 0700 — KT-902) | Bản ghi serial guest: token Local in một lần + marker `audit-head`; **người dùng đọc thủ công** rồi dán token vào Web | Launcher **không** parse/relay serial/token vào Web/host tĩnh/relay; không nối Web/host; không commit/chia sẻ tệp (plaintext); tệp mới mỗi lần chạy |
| **Anchor store + verifier** (`audit-verify`) | Host, thư mục/CLI riêng của launcher | So `audit.log` + head (tag boot) theo đĩa/seat, bền qua reboot | Không nằm trên đĩa guest; không do edge ghi; head phát qua serial (`$LOGDIR/serial.desktop.log`), **không** qua edge |
| **Host operator/root** | Host | Ngoài mô hình phòng thủ: đọc/sửa được đĩa/bộ nhớ guest, **tệp serial log**; root/TLS termination thấy traffic/token | v0.1 chấp nhận (token ephemeral, TTL/revoke); không tuyên bố chống host root/TPM/remote anchor |
| **App process** (ngoài) | Process riêng trong guest, CNode riêng | `Actor::App(id)` qua app bridge; chỉ ghi subtree của mình | Không Confirm/System, không cross-subtree; quota/lifecycle ở §5 |
| **App in-tree** (Files/Editor/Processes/Text) | Trong `termsrv` (SDK Elm) | Cùng gateway/policy/audit/lease, không bypass | Không tự ghi cây ngoài gateway (`send_local_write`/SetValue) |

## 2. Xác thực & ghép nối (token/pairing)

- **Chỉ Local mint**: phím native `Alt+P` (Agent, TTL 36_000 tick = 1 giờ), `Alt+O` (Remote read-only
  TTL mặc định 1 giờ), `Alt+T` (Remote read-only 100 tick = 10 s), `Alt+R` thu hồi mọi token sống
  (`desktop_pair.rs`, `auth.rs`). Token = 32 B từ RNG guest (`virtio-rng-pci`); thiếu/hỏng RNG ⇒
  fail-closed (`pair fail … reason=no-entropy`, audit `Rejected(pair_denied)`), không fallback yếu.
- Token `vf1_<64hex>` chỉ in **một lần** ra dòng Local (`# [LOCAL] pair mint …`), **không** vào
  audit/WS/cây/log `<UIGW>`. Lưu dạng hash trong registry; hết TTL/thu hồi/reboot ⇒ chết; WS đang mở
  bị đóng, lease nhả. Artifact/log trong repo phải redact token (harness ghi độ dài, không in token).
- **Actor/scope chỉ từ token** (`connect_token`): `Agent(2)`/`Remote(3)`; `parse_ws_actor` đã xoá
  (KT-865b). `Agent(1)` được reserve. Mọi query/header trùng/xung đột/scheme sai/token giả-hết hạn-thu
  hồi/path lạ ⇒ 403 **trước** 101, không tạo client/Hello. Subprotocol hợp lệ echo `vifast-ui`;
  Bearer không echo subprotocol. Tối đa 3 WS client, thứ 4 ⇒ `503` (không 101/Hello).
- **Lấy token trên launcher (KT-875 — nợ UX cũ đã đóng):** dòng token đi qua `DebugPutStr`/serial;
  launcher ghi serial guest ra **tệp log** `$LOGDIR/serial.desktop.log` (`-serial file:…`, vẫn
  `-monitor none`) để người dùng đọc dòng `# [LOCAL] pair mint … token=vf1_…` sau khi bấm
  `Alt+P/O/T` trên ghế native rồi tự dán token vào Web. Launcher **không** parse/relay token/serial
  vào Web/host tĩnh/relay (không có đường demo/relay bù trừ). Hệ quả mô hình tin cậy: tệp serial là
  **host file** chứa token plaintext một lần + head marker — thuộc trust boundary host operator
  (đọc được), người dùng phải bảo vệ/xoá, không commit; `--display none` không có ghế Local để
  mint token (dùng `gtk`/`cocoa`/`vnc`).

## 3. Chính sách, lease, Confirm, audit

- **Một người ghi**: writer lease; `Invoke`/`SetValue`/`Key`/`Input` ghi phải giữ lease. Remote
  mặc định read-only (`RequestWrite` ⇒ `Forbidden`); Agent phải xin lease; Local preempt được lease.
  `expected_version` lệch ⇒ `VersionMismatch`; `action_id` idempotent (gửi lại trả kết quả đã lưu,
  không chạy backend lần hai). Heartbeat + timeout (KT-845; lease timeout 5/5 QEMU).
- **Hành động phá huỷ** (Agent/Remote; `delete`/`mv`/`write`/`truncate`/`kill`/`reboot`/`shutdown`,
  `rename` theo policy): `NeedsConfirmation { ticket }` + `ConfirmRequest` tới Local; chỉ thực thi
  khi Local gửi `Confirm{ticket, approve:true}`; Agent tự Confirm ⇒ `Forbidden`; Confirm có TTL/cancel;
  Local từ chối ⇒ `Denied`. Policy `agent_default()` fail-closed, allowlist (thêm `go`/`sleep` cho
  app mẫu KT-872); action lạ ⇒ `Forbidden`.
- **Policy fail-closed**: audit Tamper hoặc lỗi sink ⇒ từ chối ghi **trước backend** (KT-866). Mọi
  action (kể cả bị từ chối/chờ duyệt) ghi audit.
- **Audit bền + hash-chain**: `/audit.log` (VFAU, CRC + SHA-256 chain `FLAG_HASH_CHAIN`) ghi qua
  `fs.vidl` + sync trước khi phát head; `/audit.log` bị ẩn/chặn ở fssrv; summary tối thiểu, không
  chứa token/plaintext/preedit/nội dung gõ. Local save (KT-866/873) và resize accepted được audit.
- **Head ngoài + anchor (KT-866b)**: boot sinh tag 32 B CSPRNG (fail-closed nếu thiếu RNG); marker
  `# [UIGW] audit-head v=1 tag=<64hex> seq=<u64> hash=<64hex> len=<u64>` phát sau append+sync Ok và
  lúc boot sau recover, **qua serial**, không qua edge/Web/đĩa; tag không xuất hiện trong
  `/audit.log`/serial khác. Host extractor pin tag đầu tiên; anchor store host theo đĩa/seat, ghi
  atomic, đơn điệu, chỉ sau verify OK. CLI `vifast-uigw audit-verify` (exit 0 OK; 2
  TAMPER/TRUNCATED/ROLLBACK; 3 UNVERIFIED {UNANCHORED_TAIL,TORN,LEGACY,NO_ANCHOR}; 1 lỗi; JSON đủ
  trường; `--strict`, `--allow-unanchored-tail`, `--init-anchor`, `--no-update-anchor`).
  - Giới hạn: không phát hiện cắt đuôi khi **không** có anchor/head ngoài; bản ghi legacy không nối
    chuỗi; TOFU (`--init-anchor`); chưa lock anchor đa tiến trình; dùng SHA-256 chain, **không HMAC**.
  - Bằng chứng: host `kt866b_audit_head` 9/9 + `kt866b_audit_verify` 12/12; QEMU
    `kt866b-audit-head.sh` **34/34** (tag không trong audit/serial thô; tamper/cắt/torn/boot2
    rollback/no-RNG; 0 PANIC) — [`kt866b-audit-head-20261220.md`](../../agent/JOURNAL/kt866b-audit-head-20261220.md).

## 4. Mạng, loopback, TLS

- **Loopback guard trước bind** (`tools/vifast-uigw/src/net_guard.rs`, KT-867): mọi `TcpListener::bind`
  của `vifast-uigw` (`static`, `serve`, `hub`, `hub --desktop-relay`) chỉ nhận `127.0.0.0/8`,
  `[::1]`, `localhost` (chuẩn hoá `127.0.0.1`); từ chối rỗng/sai cổng/IPv6 không `[]`/hostname lạ/
  non-loopback, exit khác 0, **không có listener nào**. Mặc định bind `127.0.0.1:8787`.
- **Đường sản phẩm**: launcher `tools/uigw-desktop.sh` chỉ gọi `vifast-uigw static` loopback +
  QEMU hostfwd `127.0.0.1:<port> → guest:8080`; không monitor/hub/relay trong luồng dữ liệu; serial
  chỉ ghi **tệp log cục bộ** để người đọc token (không nối vào Web/host tĩnh). Guest `/ws` là
  authority; host tĩnh không có `/ws`; `GET /` trên cổng WS ⇒ 403 (guest không phục vụ web). Host
  tĩnh tắt giữa phiên ⇒ WS vẫn sống (host không nằm trên luồng dữ liệu).
- **Edge TLS dev preview**: `tools/uigw-edge.py` (Python3 stdlib, self-signed ephemeral,
  `--gen-cert`); HTTPS/WSS chuyển tiếp nguyên văn tới static host + guest WS; trần mặc định
  max-header 16 KiB, max-body 64 KiB, max-frame 64 KiB, max-response 1 MiB, io-timeout 300 s,
  handshake-timeout 6 s, max-conns 64. Non-loopback **chỉ** khi có `--cert/--key` (TLS); HTTP/WS trần
  (`--no-tls`) chỉ loopback. Edge **không** phải TLS sản phẩm; guest không có TLS stack.
- **Không có đường Local từ mạng**: `?role=local` bị guest 403; host dev `serve`/`hub` còn
  `role=local` loopback **chỉ trong dev/test** (ngoài đường sản phẩm, bị `check-product-path.py`
  chặn quay lại). Xem [`edge-tls-dev.md`](edge-tls-dev.md) và
  [`kt867-tls-edge-20261220.md`](../../agent/JOURNAL/kt867-tls-edge-20261220.md).

## 5. Ranh giới capability của app & cô lập lỗi

- **App ngoài** chạy process riêng, CNode rig riêng (KT-886 `DM-20`): 3 cap bridge slot 49/50/51,
  Frame 4 KiB; giao thức `vifast-ui-proto::appbr` user-space (không phải ABI kernel). Gateway chỉ
  nhận `Patch`/`ActionDone`/`Register`/`Heartbeat` từ `Actor::App(id)` và chỉ trong subtree của app
  đó; cross-subtree & Confirm/System bị chặn; quota subtree 16 node/4096 B/30 patch mỗi 12 s/pending
  8/dedupe 16; 1 app sống; heartbeat timeout 50 tick ⇒ teardown subtree/focus/preedit/session/pending;
  audit fail-closed (`REJECT_CODES` 38 mã). Audit `app_register/app_patch/app_timeout`.
- **Cô lập lỗi**: app fault ⇒ `fault_ep` mã 139, gateway gỡ subtree, gateway/shell/WS sống, 0 PANIC
  (`kt872-sample-app.sh --fault` **31/31**; đo lại trên merge cycle5 theo commit `028cc157e`). App
  mẫu chạy bump heap 96 KiB; 64 KiB không đủ phiên 2 (nợ freelist KT-862); 128 KiB làm termsrv
  boot `Obj(NotEnoughMemory)`. Ảnh `app-rig-kt872*` dùng **compat direct tree** (root app=10,
  không Elm/block 1024 id) + stub IME ZST + bỏ self-test để vừa heap termsrv 64 KiB; ảnh sản
  phẩm/app-rig dùng Elm (node host/gateway cấp sau boot ≥ 1029) + IME thật.
- **App in-tree (Files/Editor/Processes/Text)** không tách process (KT-873): cùng gateway, mọi ghi
  qua lease/policy/audit; Editor 4096 B; sees only gateway tree.
- **Nợ/giới hạn**: app TextField chưa test QEMU (ảnh `app-rig-kt872` dùng stub IME ZST vì heap
  termsrv 64 KiB); ảnh gộp IME+app chưa vừa heap termsrv; chưa harness QEMU KT-873; `--fault`
  harness là công cụ test ngoài T2; chưa có red-before ảnh base cũ cho KT-872; app heap bump.

## 6. Bằng chứng bảo mật đo được (tái dùng)

| Phép kiểm | Kết quả | Nguồn (log trong repo) |
|---|---|---|
| WS strict `/ws`: query/legacy/thiếu token/trùng/xung đột/scheme sai ⇒ 403; Bearer/subprotocol ⇒ 101; 4th client 503 | 12/12 QEMU (`guest-ws-direct`); host `ws` 16/16, guest `kt865_ws_auth` 7/7, `kt865b_ws_auth` 4/4 | [`kt865b-ws-auth-20261220.md`](../../agent/JOURNAL/kt865b-ws-auth-20261220.md) §4; host `green-host-all.log` |
| Token mint/revoke/expire + audit chain + no-RNG fail-closed | 15/15 QEMU | `agent/JOURNAL/kt865-auth-core-20261220/`; `kt865-auth.sh` |
| Actor/scope: Remote read-only `Forbidden`; Agent lease; Local preempt; serial hello/reject | 6/6 QEMU | `agent/JOURNAL/kt865b-ws-auth-20261220/actor-roles.log` |
| Loopback guard (binary thật: static/serve/hub/relay non-loopback trước bind) | đỏ-trước 0/6 → xanh **6/6** host | `agent/JOURNAL/kt867-tls-edge-20261220/red-host-bind-guard.log`, `green-host-bind-guard.log` |
| TLS edge dev preview (TLS, static, WSS frame, 403, trần, log sạch) | **26/26** host; QEMU `kt867-tls-edge.sh` **16/16** | `green-host-edge.log`, `qemu-kt867-tls-edge.log` |
| Audit head/anchor/verifier | host 9/9 + 12/12; QEMU **34/34** (2 boot, tamper, cắt, torn, rollback, no-RNG) | `agent/JOURNAL/kt866b-audit-head-20261220/`; `kt866b-audit-head.sh` |
| Cổng kiến trúc chống demo | `check-product-path.py --selftest` 22/22; closure=129, hits=0 | `agent/JOURNAL/kt865b-ws-auth-20261220/`; `kt867-tls-edge-20261220/check-product-path.log` |
| MD-21 trần trang profile-gated | cap 160/96 + ratchet; 161/160 reject `kind=Image`, 160 boot OK | [`kt888-tran-trang-20261220.md`](../../agent/JOURNAL/kt888-tran-trang-20261220.md) |
| Merge cycle5 (`028cc157e`) — hồi quy sau KT-873 | KT-872 **35/35** + `--fault` **31/31**; `kt880-ime.sh` **21/21**; `kt845` **5/5**; `kt846a` **6/6**; `kt840` **15/15**; T2 pass3 **118/118** (`desktop-sync` 16/16) | commit `028cc157e` (lead đo); log T2 pass3 trong [`../../agent/JOURNAL/kt880b-873-merge-20261221/t2-pass3-20261221.log`](../../agent/JOURNAL/kt880b-873-merge-20261221/t2-pass3-20261221.log) |

## 7. Nợ bảo mật / giới hạn công khai

- Không TLS trong guest; TLS chỉ ở edge dev preview (self-signed, host root thấy traffic/token).
- Token ephemeral; host root/operator đọc được đĩa/bộ nhớ/deserialize; không chống rollback nếu mất
  anchor/head; anchor store chưa khóa đa tiến trình; verifier SHA-256 chain (không HMAC), TOFU.
- Web: chưa gửi `Surrounding`; chèn/xoá tại con trỏ (KT-903), vùng chọn (KT-904) và Tab/Shift+Tab giữa các ô TextField (KT-905) đã hỗ trợ; draft lạc quan chỉ bị bỏ khi `Rejected` đúng
  `action_id` SetValue của ô (KT-901); không có `TextField` native cho Password/URL/Number (chỉ service+host test);
  chưa có QEMU WS driver bấm phím TextField; app field chưa test QEMU.
- Serial log của launcher (`$LOGDIR/serial.desktop.log`) chứa token Local plaintext một lần + head
  marker; người dùng đọc thủ công, launcher không relay/parse; launcher tạo thư mục log mới 0700
  và tệp log 0600 (KT-902: `umask 077` + `chmod 600` cả tệp cũ trước khi ghi) — vẫn phải xoá tệp
  log sau khi dùng, không commit; `--display none` không có ghế Local. Agent CLI hosted (`--role`)
  còn dev-only.
- Ảnh `app-rig`/`app-rig-kt872` phải bỏ self-test + stub IME do heap termsrv 64 KiB; `STACK_PAGES=6`
  đổi hành vi ảnh app-rig (chưa đo lại đủ trên merge); **ELF merge cuối 124/160** (406.024 B, sha
  `259db6bc…`) và ảnh `app-rig-kt872` merge cuối **119/160** (385.544 B, sha `3025c661…`) — không
  dùng 123/130/118 làm số merge; kernel chỉ còn ~17,4 KB headroom trên ảnh app-rig (no-LTO
  136/160 PANIC mmu guard — buộc LTO fat).
- `desktop-sync` từng có flake serial mất phím khi chạy riêng; T2 pass3 **16/16** (log lưu),
  không che. `docs/hien-trang/05-ui-gateway.md` / `agent/STATE.md` đã cập nhật theo release;
  ưu tiên code + log; số cổng cuối lấy từ log T2/nightly/soak trong repo.
