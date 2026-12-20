# Workflow Agent — token, kết nối WS guest-direct, lease/Confirm/audit

**Phạm vi:** cách một **Agent** (hoặc Remote) làm việc với ViFastOs v0.1 trên đường **sản phẩm**
guest-direct, và bộ ví dụ chạy được. Nền tảng: [`quickstart.md`](quickstart.md),
[`security-model.md`](security-model.md), [`app-sdk.md`](app-sdk.md), [`limits.md`](limits.md).
Trạng thái: tài liệu viết cho **v0.1.0 đã phát hành** (tag annotated `v0.1.0`; mã tham chiếu
`83a08e1f9488` + sửa cycle5; docs dựa trên KT-874/875). Mọi kết quả bên dưới là bằng chứng đã có
trong repo/commit, trích dẫn kèm nguồn. Chạy đầy đủ `tools/workflow-agent-demo.sh` một lượt
(05:27–05:37): **5/6 chặng xanh**; chặng `roles` boot-hang T-INFRA rồi chạy riêng chẩn đoán
`desktop-actor-roles.sh` **6/6**; log trong
[`../../agent/JOURNAL/kt880b-873-merge-20261221/workflow-demo/`](../../agent/JOURNAL/kt880b-873-merge-20261221/workflow-demo/).
Số cổng cuối T2 **118/118**, nightly --core **3/3**, soak **7/7**, check PASS, ELF merge **124/160**
trong [`../releases/v0.1.0.md`](../releases/v0.1.0.md) §8.

## 1. Đường sản phẩm (không demo/relay)

```
Local native (QEMU) --Alt+P/O/T--> token (serial một lần -> $LOGDIR/serial.desktop.log, người đọc)
Agent/Web --WSS/WS /ws (token qua subprotocol hoặc Bearer)--> guest ws_guest
        -> Gateway (Actor từ token, scope, lease, policy, Confirm, audit VFAU/hash-chain)
        -> cây ngữ nghĩa + backend thật (shell/fs/Editor/Processes/app bridge)
```

- **Không** dùng `vifast-uigw serve`/`hub`/`--desktop-relay`, `?role=`, `?token=`, console-parse,
  `DemoWorkspace`/fixture cho sản phẩm (KT-877/881; `tools/check-product-path.py` chặn).
- Launcher `ui desktop` ghi serial guest ra `$LOGDIR/serial.desktop.log` (`-monitor none`) để
  người dùng đọc token Local rồi dán vào Web; **không** parse/relay serial/token vào Web/host
  tĩnh/relay (chỉ tệp log cục bộ + người đọc; xem [`quickstart.md`](quickstart.md) §2).
- `vifast-uigw agent --addr …` là CLI **hosted dev** (nối hub/serve, có `--role`), **không** nối WS
  guest có token — không dùng làm bằng chứng đường sản phẩm.
- Web token: ô `#token` (bộ nhớ tab) + `Sec-WebSocket-Protocol: vifast-ui, vifast-token.<token>`;
  client khác có thể gửi `Authorization: Bearer vf1_…` trên `/ws` không query.
- `/ws` strict: mọi query (kể cả `?` rỗng) ⇒ 403 trước 101; thiếu/sai/hết hạn/thu hồi token, header
  trùng/xung đột, scheme sai ⇒ 403; hợp lệ ⇒ 101 + Hello `Agent(2)`/`Remote(3)` theo token; tối đa
  3 WS client, client thứ 4 ⇒ 503. `GET /` trên cổng WS ⇒ 403 (guest không phục vụ web tĩnh).

## 2. Workflow chuẩn (một phiên Agent)

1. **Local cấp token** (native, `Alt+P` Agent / `Alt+O` Remote dài hạn / `Alt+T` Remote 10 s).
   Token `vf1_<64hex>` chỉ in một lần qua `DebugPutStr`/serial; không vào audit/WS/cây/log `<UIGW>`.
   Launcher `ui desktop` ghi serial ra `$LOGDIR/serial.desktop.log` (mặc định
   `${TMPDIR:-/tmp}/vifast-uigw-desktop`; `VIFAST_OS_LOG_DIR` để đổi) — người dùng đọc dòng
   `# [LOCAL] pair mint … token=vf1_…` rồi dán token vào Web. Launcher **không** parse/relay token;
   tệp log cục bộ có plaintext một lần nên phải bảo vệ/xoá, không commit. `--display none` không
   có ghế Local để bấm phím; pairing dùng `gtk`/`cocoa`/`vnc`. Harness tự động vẫn đọc serial +
   monitor riêng của nó (`ws_mint_token`).
2. **Agent nối** `ws://127.0.0.1:<hostfwd>/ws` (không query) với token qua subprotocol/Bearer.
   Gateway gán `Actor::Agent(id)`/`Remote(id)`; client **không** tự khai actor.
3. **Attach** (không `last_seq` ⇒ Snapshot; có `last_seq` ⇒ delta nếu còn trong event log, không thì
   Snapshot). Agent đọc cây qua Snapshot/Upsert/Remove.
4. **Xin writer lease**: `Action::Session(RequestWrite)`; Remote-read-only ⇒ `Forbidden`; nếu Local
   đang giữ ⇒ `NoWriteLease`. Lease là một người ghi tại một thời điểm; Local preempt bất cứ lúc
   nào (Agent mất quyền ghi ngay).
5. **Hành động**:
   - `Invoke`/`SetValue`/`Key`/`Input`… đi qua policy + audit; gửi kèm `expected_version` và
     `action_id` (idempotent: gửi lại cùng `action_id` ⇒ trả lại Ack/Rejected đã lưu, **không** chạy
     backend lần hai).
   - Hành động phá huỷ của Agent/Remote (`delete`, `mv`, `write`, `truncate`, `kill`, `reboot`,
     `shutdown`, `rename`…) ⇒ `Rejected(NeedsConfirmation { ticket })` + `ConfirmRequest` tới Local;
     chỉ thực thi khi Local gửi `Confirm { ticket, approve: true }`. Agent gửi Confirm ⇒ `Forbidden`.
     Confirm có TTL/cancel; Local từ chối ⇒ `Denied`, không đổi đĩa.
   - Policy fail-closed: audit Tamper/lỗi sink ⇒ từ chối ghi trước backend; mọi action (kể cả bị
     từ chối) đều ghi audit.
6. **Audit**: mọi hành động ghi `(seq, tick, client, actor, action_id, node, summary, outcome)` vào
   `/audit.log` (VFAU CRC + hash-chain SHA-256, ghi bền qua `fs.vidl` trước khi phát head). Agent/web
   không nhận nội dung token/preedit/nội dung gõ. Host verify: `vifast-uigw audit-verify` (xem
   [`quickstart.md`](quickstart.md) §7).
7. **Kết thúc**: `ReleaseWrite` hoặc đóng WS ⇒ lease nhả; token hết TTL hoặc `Alt+R` ⇒ WS bị đóng,
   token cũ 403, audit `token_expire`/`token_revoke`.

## 3. Ví dụ một lệnh (tái dùng harness đã xanh)

```bash
bash tools/workflow-agent-demo.sh                 # chạy lần lượt các harness dưới đây
bash tools/workflow-agent-demo.sh --list          # xem danh sách
bash tools/workflow-agent-demo.sh --only app-demo # chỉ một chặng
```

Script chỉ là **bộ điều phối** các harness QEMU đã có (không viết lại, không sửa harness, không
dùng relay/console-parse làm sản phẩm; mỗi harness tự dọn QEMU của nó). Trạng thái KT-875:
đã chạy đầy đủ **một lượt** (05:27–05:37 2026-12-21): **5/6 chặng xanh**; `roles` dính T-INFRA
boot-hang (serial dừng `net: ifconfig`), chẩn đoán lại riêng `desktop-actor-roles.sh` **6/6**;
log trong `agent/JOURNAL/kt880b-873-merge-20261221/workflow-demo/` (không sửa harness/ngưỡng;
không chạy lại demo để lấy xanh). Các chặng lẻ cũng có log riêng (bảng dưới):

| Chặng (`--only`) | Harness | Lệnh | Kết quả đã có | Nguồn |
|---|---|---|---|---|
| `token` | `test/boot/kt865-auth.sh` | `bash test/boot/kt865-auth.sh` | 15/15 | [`kt865-auth-core-20261220.md`](../../agent/JOURNAL/kt865-auth-core-20261220.md), `kt865b` journal §4 |
| `ws-auth` | `test/boot/guest-ws-direct.sh` | `bash test/boot/guest-ws-direct.sh` | 12/12 | [`kt865b-ws-auth-20261220.md`](../../agent/JOURNAL/kt865b-ws-auth-20261220.md) §4 |
| `roles` | `test/boot/desktop-actor-roles.sh` | `bash test/boot/desktop-actor-roles.sh` | 6/6 | cùng journal, `actor-roles.log` |
| `app-demo` | `test/boot/kt872-sample-app.sh` | `bash test/boot/kt872-sample-app.sh` (thêm `--fault` cho crash isolation) | 35/35; `--fault` 31/31 (nhánh KT-872; đo lại trên merge cycle5 theo commit `028cc157e`) | [`kt872-sample-app-20261220.md`](../../agent/JOURNAL/kt872-sample-app-20261220.md) §2 |
| `textfield-ime` | `test/boot/kt880b-textfield.sh` | `bash test/boot/kt880b-textfield.sh` | 14/14 | [`kt880b-textfield-web-20261220.md`](../../agent/JOURNAL/kt880b-textfield-web-20261220.md) §2.3 |
| `audit` | `test/boot/kt866b-audit-head.sh` | `bash test/boot/kt866b-audit-head.sh` | 34/34 | [`kt866b-audit-head-20261220.md`](../../agent/JOURNAL/kt866b-audit-head-20261220.md) §2 |

Ghi chú: các harness tự build ảnh (`terminate`/feature tương ứng) và cần QEMU + OpenSBI + Node ≥ 22;
`kt872-sample-app.sh` build ảnh `product-desktop,app-rig-kt872` (ngoài T2). Không chạy song song
nhiều QEMU ngoài giới hạn 3; không tự chạy khi T2 đang giữ khoá. `desktop-sync` (không nằm trong
script) từng có flake serial mất phím khi chạy riêng, **16/16** trong T2 pass3 (log lưu);
`kt880-ime.sh` **21/21**, `kt845` **5/5**, `kt846a` **6/6**, `kt840` **15/15** đo lại trên merge
cycle5 (commit `028cc157e`, lead đo; T2 pass3 xác nhận).

### 3.1. Recipe tối thiểu cho client tự viết

- Token: **người dùng** chạy `./bin/vifast ui desktop` (display native), bấm `Alt+P`/`Alt+O`/`Alt+T`
  rồi đọc `$LOGDIR/serial.desktop.log` (không parse/relay). **Harness tự động** chạy ảnh
  `product-desktop` có serial log + monitor riêng, gửi `sendkey alt-p`, đọc
  `# [LOCAL] pair mint … token=(vf1_[0-9a-f]{64})` (helper `test/boot/lib/ws_token.sh`,
  `ws_mint_token <sock> <serial> agent|remote|short [ms]`).
- WS: Node ≥ 22 `new WebSocket("ws://127.0.0.1:<port>/ws", ["vifast-ui", "vifast-token."+token])`;
  driver thật mẫu: [`kt872_app_ws.js`](../../test/boot/lib/kt872_app_ws.js) (codec
  `tools/vifast-uigw/web/proto.js` — không tự viết lại LEB128/COBS).
- Ví dụ driver này Invoke `go` trên app mẫu ⇒ Ack + Upsert `Count: 1`; Invoke `sleep` ⇒ timeout 50
  tick, gỡ subtree, app Register lại kênh mới; `--fault` ⇒ app fault `code=139`, gateway sống,
  audit sạch, 0 PANIC (KT-872, 35/35 + 31/31).
- Audit verify: `vifast-uigw audit-verify --log audit.log --serial serial.log --anchor anchor.txt`
  (exit 0/2/3; `--init-anchor` lần đầu theo TOFU).

## 4. Policy Agent mặc định (v0.1)

- Vai `RemoteReadOnly` (`Alt+O`/`Alt+T`): mọi write ⇒ `Forbidden` (kể cả `RequestWrite`).
- Vai Agent: cần lease; các action đọc/điều hướng/`open`/`select` và action app mẫu `go`/`sleep`
  được phép theo `agent_default()`; hành động phá huỷ cần Confirm của Local; `rename` (KT-873) cần
  lease/Confirm như policy hiện hành; action ngoài allowlist ⇒ `Forbidden`.
- Local (native): tự giữ lease, là người duy nhất duyệt Confirm, cấp/thu hồi token, preempt lease.
- App ngoài (`Actor::App(u32)`) chỉ ghi trong subtree của mình; không Confirm/System; quota và
  teardown xem [`app-sdk.md`](app-sdk.md) §4. Ảnh sản phẩm/app-rig dùng cây Elm (SDK cấp id trong
  block 1024; node host/gateway cấp thêm sau boot bắt đầu ≥ 1029); riêng compat `app-rig-kt872`
  giữ cây trực tiếp root=10 + heap 64 KiB đủ relaunch.
- Resource/giới hạn: 1 listener WS, tối đa 3 WS client (thứ 4 ⇒ 503), `MAX_SESSIONS=4`, netsrv tối
  đa 2 listener/accept queue 2, `WS_TX_CAP=1024` B mỗi slot, chưa có TX-data RTO/linger — xem
  [`limits.md`](limits.md).

## 5. Việc chưa làm / nợ (công khai)

- Chưa có harness QEMU riêng `kt873-*` cho E2E Files/Editor/Notes/Processes trên SDK mới (mới có
  host test + `editor.sh`/`desktop.sh`); chưa có driver WS thật bấm phím TextField trên QEMU
  (boundary Web chứng minh bằng Node harness case O + host test); IME Editor đã sửa hoãn metadata
  sau marker `ime:` (cycle5 `028cc157e`; `kt880-ime.sh` 21/21 trên merge cycle5).
- Serial log của launcher chứa token Local plaintext một lần; không relay/parse; phải bảo vệ/xoá
  tệp log; `--display none` không có ghế Local để mint token.
- agent CLI hosted (`--role`) vẫn là dev-only; không có CLI Agent nối token vào guest.
- `audit-verify`: TOFU (`--init-anchor`), chưa lock anchor đa tiến trình, chưa HMAC (dùng
  SHA-256 chain), legacy không nối chuỗi; cắt đuôi chỉ phát hiện khi có anchor/head ngoài.
- `desktop-sync` từng có flake serial mất phím khi chạy riêng, **16/16** trong T2 pass3 (log
  lưu; không che). Workflow demo đầy đủ 5/6 chặng một lượt, `roles` T-INFRA boot-hang rồi chẩn
  đoán riêng **6/6**. Mọi con số trên thuộc bằng chứng nhánh/merge cycle5; **T2 118/118,
  nightly --core 3/3, soak 7/7, check PASS, ELF merge 124/160** trong
  [`../releases/v0.1.0.md`](../releases/v0.1.0.md) §8.
