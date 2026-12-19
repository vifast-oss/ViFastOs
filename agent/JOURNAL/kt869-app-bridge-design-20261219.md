# KT-869 — Thiết kế App bridge v0.1: subtree có scope, manifest/lifecycle/quota, text input/IME

**Trạng thái**: ADR + threat model + test plan **đề xuất, chờ Agent 0 duyệt**; **0 code, 0 `spec/`, 0 kernel**; **chỉ tạo tệp này**.
**Ngày**: 2026-12-19 · **Nhánh**: `task/kt869` · **Base**: `main` `4df8b8b6` (đã có KT-877) · **Nguồn chính**: [`AGENTS.md`](../../AGENTS.md); [`QUEUE.md`](../QUEUE.md#L35) (`KT-869`, `KT-870`, `KT-871`, `KT-872`, `KT-879`, `KT-880`, `KT-881`); [kế hoạch v0.1](./v0.1-ke-hoach-20261219.md); [ADR KT-877](./kt877-kien-truc-nen-input-20261219.md); [`DECISIONS.md`](../DECISIONS.md) (`D2-387`, `D2-388`, `D2-390`); mã nguồn dẫn theo từng kết luận.

> **Quy ước**: mọi liên kết dạng `...rs#Lx-Ly` trỏ dòng trong cây hiện tại (base `4df8b8b6`). Số trong bài là **hằng thiết kế `[TK]`** (mặc định, sẽ đo lại ở KT-872), **không phải số đo**. Bài này không sửa `QUEUE`/`STATE`/`DECISIONS`/`spec/`/kernel/mã sản phẩm; không chạy T2/QEMU.

---

## 0. Kết luận ngắn (TL;DR)

1. **Transport = user-space protocol** trong `vifast-ui-proto` (module app-bridge riêng, version riêng `APP_BRIDGE_VERSION = 1`), đi trên **kênh IPC riêng của từng app instance** (một endpoint request + một endpoint event/response, kèm **một `Frame` 4 KiB `[TK]`** làm buffer có biên). **Không `.vidl` mới, không sửa `spec/`, không syscall/ABI mới, không thêm dependency**. Lý do ở §2.1.
2. **Không dùng `Envelope`/WS/`AppBackend`/`with_tree`/`ingest` cho app ngoài**. App không phải `ClientId`, không đi qua `Gateway::connect`, không được gửi `Snapshot`/`Session`/`Confirm`/`Lease`; app có **đường patch scoped riêng** do KT-870 mở.
3. **Subtree**: một app ngoài nhận **một** root `Role::Window` gắn dưới `Root` do gateway tạo, cùng **block `NodeId`** cấp riêng (`base..base+count`). App chỉ gửi `Upsert`/`Remove` trong block/subtree; `NodeId` mới phải **tăng đơn điệu > high-water** (không tái dùng); gateway quản lý `children` và `version`; patch fail-closed **nguyên khối** (một op lỗi ⇒ 0 thay đổi cây/`seq`).
4. **Manifest là dữ liệu không tin cậy**, gửi trong `Register`, parse **strict** (thiếu/lạ/trùng/ quá trần ⇒ từ chối có mã); chỉ khai báo giới hạn **của chính app** (id, title, roles/actions, field kinds, quota); không mở quyền hệ thống. Quota gateway cấp = `min` nhưng theo hướng **từ chối nếu yêu cầu > trần toàn cục**.
5. **Lifecycle**: `Register → Active → (Heartbeat*) → Close | timeout | Revoke`; app chết/bị thu hồi ⇒ gateway **tự gỡ toàn bộ subtree**, xoá focus/preedit/session/pending action, giải phóng quota/id block, phát `Remove` chuẩn cho Web/Native/Agent, audit, **không panic**. v0.1: **tối đa 1 app sống** `[TK, APP_MAX_INSTANCES=1]`; phát hiện chết bằng **heartbeat + hạn 50 tick (5 s @10 Hz) `[TK]`** + `Close` tường minh (§4.2); restart = instance mới, root/id mới, không hồi sinh node cũ.
6. **Cross-app**: danh tính app **gắn kênh** (endpoint riêng của instance), không tin `app_id` trong payload; app chỉ nhận event trong **subtree của mình**; không đọc node/field app khác; không duyệt/không tạo được `Confirm`; `Actor::App(u32)` thêm **append-only** vào protocol user-space (tag 3) + audit, **không** cho WS/`parse_ws_actor` nhận. Ma trận tấn công ở §5.
7. **Text input/IME theo ADR-877**: gateway sở hữu **focus / input session / field kind / IME** cho mọi ô trong cây (kể cả app `TextField`); **app sở hữu text + cursor + surrounding của field mình**. `Preedit` **không bao giờ** vào cây, `seq`, audit hay gửi app; `Commit`/`Replace` chỉ gửi tới app sở hữu field đang focus; app áp và phản chiếu bằng patch; `Password/Url/Number` **không compose**; app không tự đổi field kind (§6).
8. **Phát hiện quan trọng cho KT-872**: `spawn` hiện cấp cho tiến trình con **cùng root CNode** với ảnh (`proc_spawn_pool.rs:294`, `proc_spawn.rs`), tức con thừa hưởng mọi cap của ảnh (FS/net/GPU/…). Vì vậy **không được** khởi động app ngoài bằng `spawn` chung nếu chưa tách CSpace; v0.1 cần rig app riêng (CNode riêng, chỉ cap cầu nối + bộ nhớ) hoặc mở rộng spawn tạo CNode hạn chế — cần Agent 0 quyết (§4.4, §9.2 Q2).
9. **Ràng buộc kỹ thuật phải nhớ**: `gateway.rs` đã 1.294/1.500 dòng ⇒ logic app phải nằm ở module mới (`app.rs`), và `KT742_WATCH` trong [`build_desktop.rs`](../../kernel/vifast-kbin-riscv64/build_desktop.rs#L21-L56) phải thêm tệp mới, kẻo T2 đo ELF cũ (bài học KT-863). Thêm `Actor::App` chạm `policy.rs`, `audit_store.rs`, `guest.rs`, `termsrv_qemu.rs`, `proto.js`, golden.
10. **Cần Agent 0 quyết**: duyệt transport user-space; CSpace/rig cho app + có DM không; chấp nhận timeout-based death detection hay muốn fault notification; ai được phép `Register` app; `Actor::App` append; ai sở hữu text app field (app, đề xuất) và field-kind encoding (KT-879); Native renderer 3 panel; các hằng `[TK]`. Danh sách đầy đủ §9.2.

---

## 1. Hiện trạng & ràng buộc (dẫn chứng)

| Mảng | Hiện trạng (base `4df8b8b6`) | Hệ quả cho KT-869 | Nguồn |
|---|---|---|---|
| Gateway ingest/patch | `ingest` chỉ nhận `Event::Snapshot` (thay cả cây); `with_tree`/`with_backend_and_tree` mở toàn cây cho tầng gọi nội bộ | **Không** dùng cho app; KT-870 phải mở API scoped mới; test app dùng API mới (compile-red) | [`gateway.rs`](../../lib/vifast-gateway-core/src/gateway.rs#L250-L297) |
| Gateway client/actor | `Envelope` không mang actor; actor gán theo kết nối (`connect`); `Actor` chỉ `Local`/`Remote`/`Agent`; `Actor::App` chưa có | Thêm `Actor::App(u32)` append tag 3; WS `parse_ws_actor` chỉ nhận `remote`/`agent` (không nhận app/local) | [`msg.rs`](../../lib/vifast-ui-proto/src/msg.rs#L116-L122), [`msg.rs`](../../lib/vifast-ui-proto/src/msg.rs#L298-L319), [`ws_guest.rs`](../../user/uigw/src/ws_guest.rs#L481-L520) |
| Focus/Key/TextField | `Action::Focus` chỉ ack nếu nút tồn tại, **không lưu state/field kind**; `Action::Key { key: String }` là chuỗi; guest backend `Key` no-op (`Ok("key")`), `Focus` chỉ chọn file; chưa có `TextField` trong cây guest | Hợp đồng input tách khỏi bridge; KT-879 thay `Focus`/`Key`; app `TextField` là ô trong cây đầu tiên thật | [`gateway.rs`](../../lib/vifast-gateway-core/src/gateway.rs#L471-L493), [`backend.rs`](../../user/uigw/src/backend.rs#L443-L456), [`msg.rs`](../../lib/vifast-ui-proto/src/msg.rs#L141-L168) |
| Policy/Confirm/Audit | `ActorScope` theo actor; `evaluate` cho `Local` Allow tuyệt đối, `Remote` mặc định read-only, `Agent` scope hẹp; Confirm chỉ `Local` (`!Local ⇒ Rejected`); `AuditEntry` có `client`/`actor`; audit_store mã hoá actor tag 0/1/2 | App không đi `handle_envelope`/`evaluate` chung; cần `Actor::App` + tag audit 3; mọi patch/reject/lifecycle phải audit; Confirm vẫn Local-only | [`policy.rs`](../../lib/vifast-gateway-core/src/policy.rs#L22-L92), [`policy.rs`](../../lib/vifast-gateway-core/src/policy.rs#L252-L304), [`gateway.rs`](../../lib/vifast-gateway-core/src/gateway.rs#L1006-L1019), [`audit_store.rs`](../../lib/vifast-gateway-core/src/audit_store.rs#L29-L34), [`audit_store.rs`](../../lib/vifast-gateway-core/src/audit_store.rs#L293-L303) |
| Cây & NodeId | `TreeStore` cấp id tăng dần, `add_node` tự thêm vào `parent.children` + tăng `parent.version`; `remove_subtree` xoá đệ quy + tăng parent; `replace_from_snapshot` kiểm cây; `check_invariants` có sẵn | Tái dùng bất biến; cần `reserve_id_block`/quản lý children+version phía gateway cho app; KHÔNG cho app gửi Snapshot | [`store.rs`](../../lib/vifast-gateway-core/src/store.rs#L73-L103), [`store.rs`](../../lib/vifast-gateway-core/src/store.rs#L147-L168), [`store.rs`](../../lib/vifast-gateway-core/src/store.rs#L253-L292) |
| Event log/seq | `emit_log` gửi `Upsert`/`Remove`/`Lease` cho mọi client đã attach; guest đặt `event_log_cap = 8`; `MAX_EVENT_LOG=256`; `seq` tăng mỗi event | App patch phải đi cùng `emit_log` để Web/Native/Agent thấy cùng cây/`seq`; app **không** là client nên cần bộ lọc event riêng (chỉ subtree) | [`gateway.rs`](../../lib/vifast-gateway-core/src/gateway.rs#L1166-L1196), [`guest.rs`](../../user/uigw/src/guest.rs#L74-L90) |
| WS guest | `/ws` chỉ `role=remote|agent&id=N`; tối đa 3 client (`WS_MAX_CLIENTS=3`, `WS_MAX_MESSAGE=512`, `WS_TX_CAP=768`); mỗi kết nối = `ClientId`; `ws_close` gọi `disconnect` | Không dùng WS làm bridge (slots quá ít, message 512 B quá nhỏ, actor/lease/confirm semantics sai, app cần net cap) | [`ws_guest.rs`](../../user/uigw/src/ws_guest.rs#L13-L25), [`ws_guest.rs`](../../user/uigw/src/ws_guest.rs#L38-L51) |
| Web TextField & Web→guest | Renderer generic vẽ `TextField` bằng `<input type=text>` + `oninput`/`onchange` → `SetValue`; `app.js` còn dùng `ws://${location.host}/ws?role=` | Ô trong cây (kể cả app `TextField`) **không** được để trình duyệt compose; KT-879/880 phải thay đường nhập của `TextField` trong cây; giữ `<input>` chỉ cho chrome ngoài cây | [`app.js`](../../tools/vifast-uigw/web/app.js#L474-L490), [`app.js`](../../tools/vifast-uigw/web/app.js#L748-L750) |
| Editor | Buffer native ngoài cây, cấp 1 lần (`EDITOR_MAX=512`, `CLIP_MAX=256`), append/backspace, không con trỏ/selection | App `TextField` không đi qua Editor; hợp đồng `Surrounding/Replace` v0.1 giới hạn ở vùng cuối/preedit (§6.7) | [`editor.rs`](../../user/uigw/src/editor.rs#L14-L38), [`editor.rs`](../../user/uigw/src/editor.rs#L161-L205) |
| Guest loop & transport | `termsrv_qemu` vòng chính `while turns < MAX_TURNS`, chặn `Recv(TERM_EP_SLOT=9, REPLY_SLOT=29)` cho `term.vidl`; mỗi lượt `poll_keyboard`/`poll_tablet`/`poll_gateway` (WS poll 10 Hz); tick từ `SYS_CLOCK_READ` 10 Hz | Bridge loop phải được poll **trong cùng vòng** (non-blocking/`RecvTimeout` sau DM-18), **không** trộn nhãn vào endpoint `term.vidl`; tick 10 Hz dùng cho timeout/heartbeat app | [`termsrv_qemu.rs`](../../user/programs/termsrv_qemu.rs#L2597-L2663), [`guest.rs`](../../user/uigw/src/guest.rs#L330-L335) |
| CSpace/process | `spawn` pool tạo VSpace/TCB/SC mới nhưng `cspace = SlotRef::new(root, SLOT_CSPACE)` = **cùng root CNode** của ảnh; `SLOT_CSPACE=20`; rig services riêng (termsrv/fs/netsrv/namesrv) tự `add_cnode` + self cap | App **không** được thừa hưởng root CNode; cần rig app với CNode riêng (cap app chỉ gồm self + bridge + frame/VM); xem §4.4/Q2 | [`proc_spawn_pool.rs`](../../kernel/vifast-kbin-riscv64/src/proc_spawn_pool.rs#L205-L226), [`proc_spawn_pool.rs`](../../kernel/vifast-kbin-riscv64/src/proc_spawn_pool.rs#L285-L300), [`proc_demo.rs`](../../kernel/vifast-kbin-riscv64/src/proc_demo.rs#L160-L185), [`proc_termsrv.rs`](../../kernel/vifast-kbin-riscv64/src/proc_termsrv.rs#L90-L120) |
| Native renderer | Chỉ vẽ **3 `Window` đầu** theo thứ tự (`PANEL_COUNT=3`); cửa sổ thừa bị bỏ qua; `window_panels` lọc `Role::Window` | App root là `Window` thứ 4+ sẽ **không hiện Native** nếu không mở rộng; đây là DoD KT-872; đề xuất/ghi nợ theo Q6 | [`render.rs`](../../user/gpusrv/src/render.rs#L50-L58), [`render.rs`](../../user/gpusrv/src/render.rs#L696-L699), [`render.rs`](../../user/gpusrv/src/render.rs#L1134-L1168) |
| Giới hạn khác | Heap desktop 64 KiB (free-list đã merge, KT-862 **REVIEW**); `MAX_PROCS=12`, pool spawn 4 ô (7..10), slot 11 trống trên `product-general`; event log guest 8; `MAX_STR=64 KiB`/`MAX_LEN=65536` của codec chung quá rộng cho bridge | Bridge phải có trần riêng nhỏ hơn (4 KiB frame, quota node/byte/rate); không nới hằng nào; đo heap ở KT-872 | [kế hoạch v0.1](./v0.1-ke-hoach-20261219.md#L107-L114), [`codec.rs`](../../lib/vifast-ui-proto/src/codec.rs#L13-L16), [`proc_spawn_pool.rs`](../../kernel/vifast-kbin-riscv64/src/proc_spawn_pool.rs#L55-L65) |
| `spec/` | `term.vidl` là hợp đồng **byte** của terminal/shell; `socket.vidl` chỉ cho phép ≤4 scalar + ≤1 cap/method, trả `u32|u64|unit`; `fs.vidl` nội tuyến `bytes24` + buffer cap | App bridge không phải ABI/không cần `.vidl`; nếu chọn `.vidl` phải `APPROVED` trước khi sửa `spec/` (`D2-04`/`D2-22`) | [`term.vidl`](../../spec/protocols/term.vidl#L9-L17), [`socket.vidl`](../../spec/protocols/socket.vidl#L4-L6), [`fs.vidl`](../../spec/protocols/fs.vidl#L8-L16) |

**Kết luận hiện trạng**: chưa có bất kỳ loại app identity/subtree/manifest/quota/bridge nào trong `gateway-core`/`ui-proto`; `Focus`/`Key` chỉ là vỏ; `ws_guest` max 3 client/512 B; native renderer cố định 3 panel; spawn con dùng chung root CSpace. Vì vậy mọi test §8 là **mới** (compile-red hoặc đỏ trên code hiện tại).

---

## 2. Quyết định transport & protocol

### 2.1. ADR-869-01 — User-space protocol trên kênh IPC riêng; **không** `.vidl`

**Quyết định (v0.1)**
- App bridge là **một protocol user-space** đặt trong `lib/vifast-ui-proto` (module mới `appbr`, `APP_BRIDGE_VERSION = 1`), **không** dùng chung `PROTOCOL_VERSION`/`Envelope` của UI protocol; codec LEB128 hiện có (`Writer`/`Reader`) tái dùng, nhưng **trần riêng nhỏ** (frame 4 KiB `[TK]`, string/field theo §3/§4).
- Kênh truyền: **riêng cho từng app instance**, do rig ảnh (KT-872) cấp:
  * **endpoint `req`**: app `Call(send_cap=req, MessageInfo(label=APPBR_REQ, MR0=len, MR1=frame_cap*))` hoặc `NBSend` + chờ reply endpoint; gateway `Recv`/`NBRecv` rồi trả lời trên reply cap của người gọi;
  * **endpoint `evt`**: gateway → app (event bất đồng bộ: focus/commit/replace/action/revoked; app `NBRecv`);
  * **một `Frame` 4 KiB `[TK]`** làm buffer payload (mỗi bên giữ cap của mình; kernel chỉ copy cap, không biết nội dung).
  * Mọi thứ **nhãn/cap** đều là ảnh-nội-bộ, không phải ABI: kernel chỉ thấy IPC/cap như với `procsrv`/`ws_guest`/COBS; **không** thêm nhãn vào `spec/abi.toml`, **không** thêm `.vidl`.
- **Không** dùng `Gateway::connect`/`Envelope`/`handle_envelope` cho app; app không nhận `ClientId`, không xuất hiện trong `clients`/`Delivery`/`Lease`; không `AppBackend` in-process.
- App **không** được cấp FS/net/GPU/input/console/Local; chỉ cap cầu nối + bộ nhớ của chính nó. (Điều kiện thực thi thuộc rig KT-872 — xem §4.4.)

**Lý do (so sánh)**
1. **Đúng phân tầng**: `vifast-ui-proto` đã tự định nghĩa là user-space, kernel không biết protocol ([`lib.rs`](../../lib/vifast-ui-proto/src/lib.rs#L4-L7)); kế hoạch/ADR-877 chốt "ưu tiên user-space UI/app-bridge protocol trên endpoint TCP/WS hoặc IPC hiện có; không tự tạo `.vidl` mới trong v0.1" ([ADR-877 §2.4](../../agent/JOURNAL/kt877-kien-truc-nen-input-20261219.md#L141-L142), [`DECISIONS.md`](../DECISIONS.md#L126-L129)).
2. **Không vừa `.vidl`**: generator chỉ ≤4 scalar + ≤1 cap/method, trả `u32|u64|unit` ([`socket.vidl`](../../spec/protocols/socket.vidl#L4-L6)); payload patch là cây node có chuỗi/vec biến dài, manifest, event nhiều loại — vẫn phải đi qua buffer cap + codec user-space. Thêm `.vidl` chỉ thêm rào duyệt `APPROVED` + stub + golden, không giảm phức tạp. `.vidl` không mang lại gì cho kernel (kernel không kiểm semantic UI).
3. **Không dùng WS/loopback** (`ws_guest`): chỉ 3 slot dùng chung với Web ([`ws_guest.rs`](../../user/uigw/src/ws_guest.rs#L38-L45)), message tối đa 512 B, phải có HTTP Upgrade, actor lấy từ query `role=remote|agent`, `ClientId`/lease/Confirm semantics đúng cho người dùng chứ không cho app; app sẽ phải giữ cap `socket.vidl` (rộng hơn bridge). ADR còn cấm host relay/console-parse trên đường sản phẩm.
4. **Không `.vidl`/spec = không cần `APPROVED`** cho bài này; test red-first nằm ở host (`vifast-ui-proto`/`vifast-gateway-core`) đúng DoD KT-870 "0 kernel".
5. **Trung lập ngôn ngữ** (`D2-388` §3): codec nhị phân + mô tả trong journal; SDK Rust (KT-871) chỉ là một bản cài; app khác ngôn ngữ vẫn dùng được; không có kiểu Rust trong wire.

**Đã cân nhắc & loại cho v0.1**
- Mở rộng `/ws` thêm role `app`: loại vì 3 lý do (slot, actor/lease semantics, cần net cap).
- `procsrv`-style nhãn trần không codec: loại vì cần version/bounds/golden, dễ vỡ khi thêm trường.
- Chia sẻ bộ nhớ ring app↔gateway (như `DM-03`): để sau; v0.1 một `Frame` 4 KiB request/reply đủ cho quota đề xuất; chỉ mở DM nếu đo thấy nghẽn.

### 2.2. Phương án thay thế nếu Agent 0 chọn `.vidl` (KHÔNG áp dụng, chưa sửa spec)

Nếu Agent 0 muốn có IDL cho kênh app (lý do: thống nhất sinh stub, hoặc sau này broker bộ nhớ), đề xuất tối thiểu **chưa tạo/sửa tệp** (bản phác, không phải spec):

```
# ĐỀ XUẤT (chưa duyệt — KHÔNG tạo tệp) app.vidl
interface app version 1
method request            # app -> gateway: payload App bridge trong buf
  param len u32
  cap buf frame
  returns u32             # status | (bytes << 8)
method event              # gateway -> app: event App bridge trong buf
  param len u32
  cap buf frame
  returns u32
```

Nhận xét: dù có `.vidl`, payload vẫn là codec user-space §2.4 (vì generator không mô tả cây/manifest); `.vidl` chỉ định nghĩa 2 method vận chuyển. Chi phí: `APPROVED` trong `QUEUE.md`, `vifast-idl gen`, stub `generated_app.rs`, golden/ABI fixture, `KT742_WATCH`; không có lợi ích kernel. **Đề xuất giữ quyết định §2.1**; nếu Agent 0 duyệt `.vidl`, phải mở phần sửa `spec/` riêng có test đỏ-trước (`T-869-5`).

### 2.3. ADR-869-02 — Thông điệp logic App bridge v1

Wire cụ thể/tag do KT-870 chốt trong `appbr.rs`; bảng dưới là **hợp đồng logic** để test và SDK dựa vào. Mọi thông điệp có version `u16=1`; decode kiểm version trước; input xấu ⇒ `Err` có mã, **không panic**, **không cấp phát vượt trần** (khuôn [`codec.rs`](../../lib/vifast-ui-proto/src/codec.rs#L105-L189)).

**a) App → gateway (`AppRequest`)**

| Thông điệp | Trường | Ngữ nghĩa / ràng buộc |
|---|---|---|
| `Register` | `manifest: AppManifest` | Lần đầu tiên; chỉ được gửi khi kênh chưa có instance. Gateway validate manifest (§3), cấp instance + root + id block + quota; `Err(code)`. Gửi lại sau khi đã Active ⇒ `AlreadyRegistered`. |
| `Patch` | `msg_id: u64`, `ops: Vec<AppOp>` (`1..=APP_MAX_OPS_PER_PATCH`), tổng frame ≤ 4096 B | `AppOp = Upsert { node: AppNode, expected_version: Option<u64> } | Remove { id: NodeId, expected_version: Option<u64> }`. `expected_version`: `None` chỉ hợp lệ khi tạo mới; `Some(v)` phải khớp `node.version` hiện tại. Atomic; trả `Patched { msg_id, seq, versions: Vec<(NodeId,u64)> }` hoặc `Rejected { msg_id, code }`. `msg_id` dedupe theo instance (bounded `APP_DEDUPE_PER_APP=16` `[TK]`). |
| `ActionDone` | `action_id: u64`, `ok: bool` | Chỉ cho `action_id` đang pending của chính instance (§4.5); gateway trả `Ack`/`Rejected` cho client gốc và audit; id lạ/bị dùng lại ⇒ `Rejected{code}`. |
| `Heartbeat` | `msg_id: u64` | Gia hạn `last_seen = now_tick`; trả `Ok { msg_id }`. App gửi ≤ 10 tick (1 s) `[TK]`. `Patch` cũng tính là liveness. |
| `Close` | `msg_id: u64` | Thoát sạch; gateway gỡ subtree, giải phóng instance, trả `Ok` trước khi đóng kênh. |
| `Surrounding` | `session: u64`, `node: NodeId`, `cursor: u32`, `text: String` (≤ 64 B `[TK]`, cửa sổ quanh con trỏ) | Chỉ cho field `Text` đang focus **của instance này**; phục vụ `Surrounding/Cursor` (KT-879); không audit nội dung; trả `Ok`/`Rejected{code}`. |

**b) Gateway → app (trả lời hoặc event bất đồng bộ `AppEvent`)**

| Thông điệp | Trường | Ngữ nghĩa / ràng buộc |
|---|---|---|
| `Registered` / `Patched` / `Ok` / `Rejected` | như trên | `Rejected` có **mã tên** (`AppRejectCode`, §2.4); không trả nội dung cây ngoài subtree. |
| `TreeUpsert { seq, node: AppNode }` / `TreeRemove { seq, id }` | chỉ node trong subtree của instance | Echo thay đổi subtree (gồm parent version bump do gateway quản lý children) để SDK/app đồng bộ; `seq` là `seq` gateway; app **không** nhận `Snapshot` hay node ngoài subtree. |
| `Focus { session, node, field_kind }` / `Blur { session }` | node trong subtree của app | Gateway quyết focus/field kind; app chỉ đọc; app không gửi Focus. Gửi khi focus vào/ra `TextField` của app; `Blur` khi focus đổi, node bị xoá, app hết hạn/revoke. |
| `Commit { session, node, text }` / `Replace { session, node, start, end, text }` | `start/end` là **chỉ số Unicode scalar** `[TK chi tiết wire: KT-879]`; `text` đã chốt | Chỉ gửi cho app sở hữu field đang focus, đúng session hiện hành; **không** gửi `Preedit`; app áp vào buffer của mình (atomic) rồi phản chiếu bằng `Patch`; gateway không tự sửa value node app. |
| `Invoke { action_id, node, name, arg }` | node trong subtree; name ∈ manifest actions ∩ node.actions | Gateway đã kiểm actor/lease/policy/confirm xong mới chuyển (không gửi actor cho app); app trả `ActionDone`. |
| `Revoked { reason }` | reason ∈ {`LocalRevoke`, `Quota`, `Policy`} | Gateway thu hồi chủ động; app nên thoát/sạch state; tree đã/đang bị gỡ; mọi request sau ⇒ `Revoked`. |

**Không tồn tại** trong `AppRequest`/`AppEvent`: `Snapshot`, `Attach`/`Detach`/`Heartbeat` kiểu Session, `RequestWrite`/`ReleaseWrite`, `Confirm`, `Lease`, `Hello`, `SetValue`/`Key`/`Resize`, hay bất kỳ trường `actor`/`scope` nào. Nếu app gửi byte của `Envelope` (kể cả `SessionOp::Confirm`) qua kênh bridge, decoder app-bridge **từ chối** như tag lạ (T-869-C4) — không có đường nào đưa byte đó vào `decode_envelope`.

### 2.4. Mã lỗi có tên (`AppRejectCode`) — fail-closed

`BadVersion`, `BadMessage` (tag/length/UTF-8/trailing), `TooLarge` (frame/ops/string vượt trần), `NotRegistered`, `AlreadyRegistered`, `Busy` (hết slot app / pending đầy), `BadManifest` (thiếu/lạ/trùng trường, id/title/role/action/field không hợp lệ), `QuotaTooHigh` (manifest xin quá trần), `OutOfScope` (id ngoài block/không thuộc subtree, parent ngoài subtree), `Forbidden` (role/action/field-kind không khai; re-parent; sửa root; field kind đổi), `UnknownNode`, `VersionMismatch { current }`, `QuotaNodes`, `QuotaBytes`, `RateLimited`, `Revoked`, `NotFocused` (commit/replace/surrounding sai session/node/không focus), `Unsupported` (field kind không compose theo hợp đồng). Mọi mã map được sang test; không mã chung chung "app_err" cho app patch.

### 2.5. Node app (`AppNode`) & bất biến cây

- `AppNode`: `id`, `parent`, `role`, `label`, `value`, `actions`, `state`, `field_kind` (chỉ có nghĩa với `Role::TextField`; mặc định `Text`; xem §6.2). **Không có `children`** — gateway quản lý `children` và tăng `version` của parent khi thêm/xoá con (tái dùng hành vi `TreeStore::add_node`/`remove_subtree` tại [`store.rs`](../../lib/vifast-gateway-core/src/store.rs#L89-L102), [`store.rs`](../../lib/vifast-gateway-core/src/store.rs#L155-L166)). App nhận echo `TreeUpsert` cho parent để biết version mới.
- **Root**: gateway tạo `Role::Window`, `parent = TreeStore::root()`, `label = title` (manifest), `id = base`; app **không** được `Remove(root)` hay đổi `parent`/`role` của root; được cập nhật label/value/actions? Chỉ trong giới hạn manifest (Window thường không action; label có thể cập nhật nhưng vẫn bị kiểm độ dài).
- **Id block**: `base = TreeStore.next_id`; `count = granted.max_nodes`; `TreeStore.next_id = base + count` (cấp nguyên khối, không giao lại cho hệ thống/app khác). App chỉ được dùng `base <= id < base+count`; node mới phải có `id > high_water` của instance (high_water khởi đầu `base`; root dùng `base`; node mới kế tiếp phải > base). `Remove` id không được tái sử dụng (id ≤ high_water và không còn live ⇒ không được Upsert lại).
- **Quan hệ**: parent của mọi node (trừ root) phải là node **đang sống trong subtree** hoặc node mới trong cùng patch; role ∈ manifest.roles ∪ {Window root}; `actions` của node ⊆ manifest.allowed_actions[role]; `TextField.field_kind` ∈ manifest.fields; node không được có id trùng system/khác app (kiểm block + subtree).
- **Atomic**: validate toàn bộ ops trên bản nháp (tập id mới + cây hiện có + quota mới) **trước** khi ghi; lỗi ⇒ không đổi cây/`seq`/audit outcome Rejected; `seq` chỉ tăng qua `emit_log` như mọi mutation (§[`gateway.rs`](../../lib/vifast-gateway-core/src/gateway.rs#L1166-L1196)).
- **Client thấy gì**: app patch sinh `Event::Upsert`/`Remove` chuẩn (node đầy đủ như mọi node hệ thống) cho client đã attach; Native Local đọc thẳng cây (suppress events như hiện tại); Web generic vẽ node app như mọi `Window`/`Label`/`Button`/`TextField`/`List`… (không thêm role mới; `AppNode` map sang `Node` chuẩn). `expected_version` của client Invoke dùng `node.version` như bình thường.
- **`with_tree`/`ingest` không mở cho app**: KT-870 chỉ thêm API `app_patch` scoped; code app bridge **không** gọi `with_tree`/`ingest`. Đề xuất KT-881 thêm luật tĩnh: đường app-bridge không tham chiếu `with_tree`/`ingest`.

---

## 3. Manifest

### 3.1. ADR-869-03 — Schema manifest v1 (dữ liệu không tin cậy)

| Trường | Kiểu | Ràng buộc v0.1 `[TK]` |
|---|---|---|
| `manifest_version` | `u16` | Phải `1`; khác ⇒ `BadManifest`/`BadVersion`. |
| `app_id` | string | 1..24 B, chỉ `[a-z0-9_-]`; duy nhất giữa các instance **đang sống**; trùng ⇒ `BadManifest` (hoặc `AlreadyRegistered` nếu cùng kênh). Dùng cho audit/UI; **không** mang quyền. |
| `title` | string | 1..32 B, UTF-8 hợp lệ; dùng làm label root `Window`. |
| `entry` | string | 1..24 B, tên tệp ELF (metadata cho launcher; gateway chỉ kiểm định dạng, **không** nạp/chạy). |
| `roles` | danh sách mã `Role` | 1..8 mục `[TK]`, không trùng; chỉ ∈ {`Label`, `List`, `ListItem`, `Button`, `TextField`, `Group`}; `Root`/`Terminal`/`Unknown` ⇒ `BadManifest`. Root `Window` được cấp ngầm, không cần khai. |
| `actions` | danh sách `(role, name)` | 0..8 mục `[TK]`; `name` 1..16 B `[a-z0-9_-]`; `role` phải nằm trong `roles`; không trùng; không dùng tên hành động hệ thống? Chỉ giới hạn ngữ nghĩa: tên trong `default_destructive()` (vd `delete`) vẫn được phép nhưng khi Agent/Remote Invoke sẽ cần Local Confirm theo policy hiện có ([`policy.rs`](../../lib/vifast-gateway-core/src/policy.rs#L94-L115)) — app nên chọn tên không trùng. |
| `fields` | danh sách `FieldKind` | 0..4 mục; chỉ ∈ {`Text`, `Url`, `Number`, `Password`}; bắt buộc có `Text` nếu `roles` chứa `TextField` và ngược lại nếu không có `TextField` thì phải rỗng; trùng/khác ⇒ `BadManifest`. `None` không khai. |
| `max_nodes` | `u32` | 1..`APP_MAX_NODES` (16 `[TK]`), gồm root; vượt trần ⇒ `QuotaTooHigh`. |
| `max_bytes` | `u32` | 1..`APP_MAX_NODE_BYTES` (4096 `[TK]`); công thức §3.2; vượt ⇒ `QuotaTooHigh`. |
| `max_patch_rate` | `u32` | 1..`APP_MAX_PATCH_RATE` (30 / cửa sổ 120 tick `[TK]`, khớp cửa sổ policy hiện tại); vượt ⇒ `QuotaTooHigh`. |

- **Encoding**: nhị phân qua `Writer`/`Reader` LEB128 (không JSON/serde — `no_std`, `D2-21`), manifest ≤ 512 B `[TK]`; chuỗi giới hạn riêng theo bảng trên; **không** bỏ qua trường lạ: parser strict, thứ tự trường cố định hoặc tag+độ dài; thiếu/trùng/lạ/kích thước sai ⇒ `BadManifest` (T-869-M*).
- **Nguồn**: app nhúng manifest vào binary/rodata và gửi trong `Register` (SDK cung cấp const/macro). Launcher không cần đọc manifest; gateway chỉ coi manifest là **tự khai giới hạn**, không cấp thêm quyền. Không cần file manifest trên FS v0.1 (né giới hạn đường dẫn/tạo tệp FS hiện có). Nếu Agent 0 muốn launcher duyệt manifest trước (`Grant`) thì đó là kênh tin cậy mới — câu hỏi Q5.
- **App không sửa manifest sau Register**; manifest bất biến cho vòng đời instance. Restart gửi manifest mới (instance mới, validate lại).

### 3.2. Quota & trần toàn cục (đề xuất `[TK]`, chốt sau đo KT-872)

| Hằng | Giá trị v0.1 `[TK]` | Ghi chú |
|---|---|---|
| `APP_BRIDGE_VERSION` | `1` | version riêng của app bridge; đổi wire phải tăng + golden. |
| `APP_MAX_INSTANCES` | `1` | đúng giới hạn v0.1 "tối thiểu một app ngoài"; xin thêm không nới hằng. |
| `APP_BRIDGE_MAX_FRAME` | `4096` B | payload một request/reply/event; vượt ⇒ `TooLarge` trước khi cấp phát. |
| `APP_MANIFEST_MAX` | `512` B | manifest nằm trong frame Register. |
| `APP_MAX_NODES` | `16` | gồm root; tính trên node **đang sống**. |
| `APP_MAX_NODE_BYTES` | `4096` | tổng trên node sống: `24 + len(label) + Σ(len(action)+2) + value_bytes` (Text = len, Int = 8, Bool = 1, None = 0) `[TK]`. |
| `APP_MAX_OPS_PER_PATCH` | `16` | vượt ⇒ `TooLarge`; patch rỗng ⇒ `BadMessage`. |
| `APP_MAX_PATCH_RATE` | `30` / cửa sổ `120` tick | cùng cửa sổ `Policy::new(120)` (12 s @10 Hz); bucket riêng theo instance, không dùng chung rate của actor người. |
| `APP_HEARTBEAT_DEADLINE` | `50` tick (5 s) `[TK]` | app expected gửi ≤10 tick/lần; `last_seen` khởi tạo lúc Register. |
| `APP_MAX_PENDING_ACTIONS` | `8` | pending Invoke chờ `ActionDone`; đầy ⇒ client nhận `Rejected(Busy)`; hết hạn theo tick (50 tick) ⇒ `Rejected`. |
| `APP_DEDUPE_PER_APP` | `16` | `msg_id` gần nhất; dedupe giải phóng khi app gỡ. |
| Chuỗi/role/action | label ≤64 B, value Text ≤256 B, actions/node ≤8, action name ≤16 B, title ≤32 B, app_id ≤24 B | vượt ⇒ `TooLarge` (không cắt im lặng). |

- **Ghi công quota**: node count/bytes tính **sau** khi áp toàn bộ patch trên bản nháp; nếu vượt ⇒ từ chối cả patch (`QuotaNodes`/`QuotaBytes`), không áp phần nào; xoá node giải phóng quota. Rate kiểm **trước** khi áp (kể cả khi patch sai? thứ tự: version/domain/quota trước rồi rate? Đề xuất: kiểm rate ngay sau kiểm packet shape, trước khi validate/submit để chống spam; patch bị rate-limited **không** tính op; test T-869-Q3 cố định thứ tự này).
- **Không nới hằng để né lỗi**: mọi trần nằm trong `gateway-core` (const `[TK]`), test khoá giá trị; KT-872 đo heap/trang trước khi đề xuất đổi, cần duyệt riêng.

---

## 4. Lifecycle

### 4.1. ADR-869-04 — State machine

```
(chưa có kênh) --Register(manifest OK)--> Active --Close/Revoke/timeout--> Removed --> (kênh đóng)
                      \--Register lỗi--> (không cấp instance; kênh vẫn có thể thử lại nếu lỗi dữ liệu? v0.1: ĐÓNG kênh sau Register lỗi để fail-closed)
```

- **Register**: validate manifest + slot (`APP_MAX_INSTANCES`); nếu OK: cấp `instance_id` (tăng đơn điệu, không tái dùng), root NodeId + id block, quota; tạo node root (`Window`) dưới `Root` (mutation chuẩn ⇒ client nhận `Upsert`), `state = Active`, `last_seen = now_tick`; audit `app_register` (actor App, summary có app_id/instance). Trả `Registered` gồm `root`, `id_base`, `id_count`, `granted` quota. **Register lỗi (manifest/không đủ slot)**: không đổi cây, audit Rejected; v0.1 đóng kênh (app phải bị khởi động lại) để tránh app spam Register; test T-869-M*/L1.
- **Active**: chỉ nhận `Patch`, `ActionDone`, `Heartbeat`, `Close`, `Surrounding`; mọi request khác ⇒ `Rejected`; `Patch`/`Heartbeat` cập nhật `last_seen`; `Patch` áp dụng theo §2.5; `Invoke` từ client được gateway chuyển `AppEvent::Invoke` (§4.5).
- **Close**: gỡ subtree (nếu app còn sống), gửi `Ok` cho Close nếu kênh còn, đóng kênh; audit `app_close`.
- **Timeout/crash**: `Gateway::tick(now_tick)` kiểm mọi instance Active: `now - last_seen >= APP_HEARTBEAT_DEADLINE` ⇒ `Removed(reason=Timeout)`; gỡ subtree, clear focus/preedit/session/pending action; audit `app_timeout`; không cần app trả lời. Test host với tick tất định (49 tick còn sống, 50 tick gỡ).
- **Revoke** (Local/authority chủ động, vd đổi chính sách): API `app_revoke` (KT-870) hoặc `Action::Session`? Không cho app tự gọi; v0.1 tối thiểu `Gateway::app_revoke(app_id, reason)` (host API; đường UI Local có thể gọi ở KT-870/872); gửi `AppEvent::Revoked`, gỡ subtree ngay, đóng kênh; audit.
- **Restart**: register mới ⇒ instance/root/block **mới**; id cũ không bao giờ cấp lại (TreeStore `next_id` chỉ tăng); không có node "mồ côi" hay node cũ được hồi sinh; test L6.
- **App không được giữ node mồ côi**: mọi node app đều nằm dưới root của instance; gỡ root = xoá cả subtree (dùng `remove_subtree` semantics); KT-870 test kiểm `TreeStore::check_invariants()` sau mọi ca.

### 4.2. ADR-869-05 — Phát hiện app chết: heartbeat + timeout (v0.1), không phụ thuộc fault_ep

- **Quyết định v0.1**: gateway phát hiện chết bằng **`last_seen` + tick 50 tick `[TK]`** và/hoặc `Close`; app gửi `Heartbeat` (hoặc `Patch`) định kỳ. Không cần kernel báo; không cần shell/procsrv hợp tác; chạy được cả khi app bị `kill`/fault (không gửi Close) và khi app treo.
- **Lý do**: (a) gateway hiện không có đồng hồ chặn/không có kênh nhận `FaultKind::Exit` từ kernel — fault endpoint của con đi procsrv ([`proc_spawn_pool.rs`](../../kernel/vifast-kbin-riscv64/src/proc_spawn_pool.rs#L205-L226)); (b) thêm fault notification cho gateway là thay đổi rig/kernel-image + cần DM/test đỏ-trước, ngoài phạm vi KT-869 và làm chậm M3; (c) timeout là cơ chế sẵn có của gateway (`tick`/lease TTL 150 tick) — tái dùng khuôn, test tất định bằng `tick`, không cần wall-clock.
- **Giới hạn có tên**: app chết được gỡ trong **≤ 50 tick + độ trễ tick poll** (5 s `[TK]`); không phải tức thời. Nếu Agent 0 muốn gỡ tức thời (vd test crash isolation đòi < 1 s), lựa chọn thay thế: cấp cho gateway một bản copy endpoint nhận `FaultKind::Exit` của app hoặc để rig báo gateway (cần DM/duyệt; xem Q3). Trong mọi trường hợp app chết **không** làm gateway panic/treo.
- **Treo nhưng còn sống**: app sống mà không `ActionDone` ⇒ pending action hết hạn theo tick (50 tick `[TK]`) ⇒ client gốc nhận `Rejected`, audit; app vẫn Active cho tới timeout.

### 4.3. Dọn dẹp khi gỡ (bắt buộc, có test)

1. Xoá subtree khỏi `TreeStore` bằng đường chuẩn (postorder `Remove` + parent `Upsert`; dùng lại hành vi [`remove_subtree`](../../lib/vifast-gateway-core/src/store.rs#L147-L168)); phát `Delivery` đến client đã attach; `seq` liên tục; Local suppress như hiện tại.
2. Xoá focus nếu node đang focus thuộc subtree; xoá preedit/session tương ứng (không commit phần dở); thông báo renderer qua đường input (KT-879; nếu chưa có input state thì xoá focus stub của KT-870).
3. Xoá `pending` client actions có node thuộc app: gửi `Rejected` cho requester gốc + audit; xoá pending Confirm đang chờ mà action của nó nhắm node app? — App không tạo Confirm; client Invoke trên node app có thể `NeedsConfirmation` trước khi chuyển app; nếu ticket đang chờ Local mà app chết/revoke ⇒ ticket phải bị huỷ khi Local quyết? Đề xuất: giữ ticket nhưng khi Local approve thì gateway thấy node không còn ⇒ `Rejected(UnknownNode)`; hoặc huỷ ticket khi app gỡ (test T-869-C5/L5). Chọn: **huỷ mọi ticket có node thuộc subtree** khi gỡ, ghi audit `ConfirmDenied`/`Canceled`, trả requester `Rejected`; tránh confirm cho node đã chết.
4. Giải phóng instance: quota, id block (không tái dùng id), dedupe, pending, rate bucket, app event queue; kênh về trạng thái đóng.
5. Audit `app_removed` (nguyên nhân: Close/Timeout/Revoke; node count; không nội dung); giữ audit entries (append-only) như mọi audit.
6. Gateway không panic/không rò: test sau gỡ `TreeStore::check_invariants() == Ok`, không còn node id app, `gateway.seq()` liên tục, các client khác vẫn nhận event; KT-872 đo heap.

### 4.4. AI/process & capability isolation (phát hiện cho KT-872)

- **Hiện trạng**: `proc_spawn_pool::spawn` đặt `cspace = SlotRef::new(root, SLOT_CSPACE)` ([`proc_spawn_pool.rs`](../../kernel/vifast-kbin-riscv64/src/proc_spawn_pool.rs#L285-L300), `configure` [`proc_spawn_pool.rs`](../../kernel/vifast-kbin-riscv64/src/proc_spawn_pool.rs#L205-L226)); `SLOT_CSPACE=20` là cap self của **root CNode** ([`proc_demo.rs`](../../kernel/vifast-kbin-riscv64/src/proc_demo.rs#L160-L185), [`proc_abi.rs`](../../kernel/vifast-kbin-riscv64/src/proc_abi.rs#L52)). Trên `product-desktop`, root CNode chứa FS/net/GPU/input/term/… ⇒ con `spawn` thừa hưởng **toàn bộ cap của ảnh**. Nếu app ngoài được nạp bằng `spawn` chung, mọi scope/gateway chỉ là trang trí: app gọi thẳng FS/net/GPU.
- **Quyết định thiết kế v0.1 (đề xuất)**: app ngoài **chỉ** chạy bằng **rig app riêng** (mô hình `proc_termsrv`/`proc_fs_srv`), với CNode riêng tối thiểu: self cap, `Frame` IPC buffer, cap endpoint `req`/`evt` của bridge, cap bộ nhớ/VM cần thiết, `fault_ep` tới procsrv để `wait`/`kill` vẫn hoạt động **mà không lộ cap khác**. Không cấp FS/net/GPU/input/console/Local/procsrv/termsrv. Đây là thay đổi **rig kernel-image** (không sửa ABI/`spec/`), thuộc KT-872; có thể cần DM + test đỏ-trước theo `D2-371` vì chạm `kernel/` (đề xuất DM mới trước khi code — Q2).
- **Slot**: trên `product-general`/`product-desktop`, `MAX_PROCS=12`, ô 0..6 dùng bởi procsrv/shell/netsrv/probe/fs/namesrv/termsrv, pool spawn dùng 7..10 ([`proc_spawn_pool.rs`](../../kernel/vifast-kbin-riscv64/src/proc_spawn_pool.rs#L55-L65)); **ô 11 còn trống** ⇒ rig app 1 ô (`APP_MAX_INSTANCES=1`) khả thi về slot `[TK]`; cần kiểm trang/init pages/ELF (nợ đo KT-872; không nới hằng).
- **Bridge caps**: rig tạo 2 endpoint + frame cho instance, copy cap vào cspace gateway (`termsrv_desktop`, cnode 64 ô, hiện dùng ~9..47 + 53 ở root; còn ô trống — xem [`proc_termsrv.rs`](../../kernel/vifast-kbin-riscv64/src/proc_termsrv.rs#L40-L120)) và cspace app. Gateway giữ bảng `slot → instance` tĩnh/động; nhận trên endpoint nào ⇒ đó là danh tính instance (không tin field trong payload).
- **Nếu Agent 0 không muốn rig mới**: phương án B là mở rộng `spawn`/pool để tạo CNode hạn chế + truyền cap bridge qua `argv`/cap; vẫn là thay đổi kernel-image + test; không khuyến nghị cho v0.1 vì chạm đường spawn đang được các test/DM-13 neo.

### 4.5. Action từ client tới app, pending & timeout

- `Action::Invoke { node, name, arg }` trên node app vẫn đi `handle_envelope` hiện có: kiểm attach, dedupe, rate, **writer lease** (Invoke là write), node tồn tại + `expected_version`, `name ∈ target.actions`, policy/Confirm (như mọi node; agent/remote destructive tên ⇒ Local Confirm). Nếu tới bước allow: gateway **không** gọi `AppBackend::handle`; nó tạo pending `(client, action_id, node, actor)` và phát `AppEvent::Invoke` cho app (actor không gửi). **Chưa** trả Ack/Rejected cho client lúc này.
- App xử lý, gửi `ActionDone { action_id, ok }`. Gateway tìm pending của instance; nếu `ok` ⇒ `Ack { action_id, seq }` cho client gốc + audit Allowed; nếu không ⇒ `Rejected(App)`/`Rejected(Forbidden)` + audit; xoá pending. `ActionDone` cho id không thuộc pending/instance ⇒ `Rejected` cho app + audit reject; app không thể tạo Ack giả cho action khác.
- Pending bounded `APP_MAX_PENDING_ACTIONS=8`; quá ⇒ client gốc nhận `Rejected(Busy)` ngay; pending quá 50 tick ⇒ client nhận `Rejected` + audit timeout; app chết/revoke ⇒ tất cả pending bị reject (§4.3).
- Confirm: nếu client cần Confirm, ticket nằm ở gateway; khi Local approve, gateway thực thi (kiểm lại node còn tồn tại trong subtree) rồi mới phát `Invoke` cho app; nếu app chết trước khi Local quyết ⇒ huỷ ticket (§4.3). **App không bao giờ thấy/nhận/duyệt Confirm.**
- Dedupe client `action_id` vẫn ở gateway; app không thấy `action_id` client (chỉ nhận id nội bộ) để tránh app gửi lại/giả mạo.

---

## 5. Threat model cross-app

### 5.1. Giả định & tài sản

- **App ngoài là không tin cậy**: code app chạy trong process/VSpace riêng (khi có rig §4.4); có thể gửi byte bất kỳ trên kênh bridge, không tuân thủ manifest, treo, chết, spam. Manifest là dữ liệu không tin cậy.
- **Tài sản**: cây semantic của hệ thống và app khác (nhất là Confirm/System/fields), `seq`/event log, writer lease, ticket Confirm, audit hash-chain, actor Local, nội dung field/password của app khác/hệ thống, heap/trang/proc, quyền FS/net/GPU/input.
- **Gateway là một authority duy nhất trong process `termsrv_desktop`**: policy/confirm/audit/tree/seq/lease/IME đều ở đây; app code không chạy trong gateway; không callback.
- **App không phải client**: không `ClientId`, không `Hello`/`Lease`, không `Actor` từ query; danh tính = kênh endpoint theo instance.

### 5.2. Ma trận tấn công → phòng ngừa → test

| # | Tấn công / kịch bản | Phòng ngừa (v0.1) | Test |
|---|---|---|---|
| A1 | App A patch/Remove node **ngoài subtree** (node hệ thống, node app B) | Kiểm `block` + kiểm parent-chain/subtree; id lạ/OutOfScope ⇒ từ chối cả patch; không đổi cây/`seq` | T-869-S4, C1, C2, C6 |
| A2 | App gửi `Snapshot`/đọc toàn cây | Không có verb/kiểu Snapshot trong app bridge; app không phải client; chỉ nhận event echo subtree + input/action của mình; không có API đọc node khác | T-869-P4, S10, C7 |
| A3 | App gửi `Session`/`RequestWrite`/`Lease`/`Confirm` (kể cả byte `Envelope` hợp lệ) | Decoder app-bridge riêng; tag lạ ⇒ `BadMessage`; không đường nào `decode_envelope`; lease/pending Confirm không đổi | T-869-C4, C5, P4 |
| A4 | App tự khai actor/AppId/scope | Định danh theo kênh (endpoint instance); field `app_id` chỉ để audit/đối chiếu, không mang quyền; app B gửi app_id A vẫn là B (hoặc `Rejected`) | T-869-C3, S1 |
| A5 | App sửa/duyệt/từ chối Confirm; tạo ticket | Không API/không message Confirm; ticket chỉ sinh từ policy trên client Invoke; chỉ `Actor::Local` duyệt (`gateway.rs:1006-1019` giữ nguyên) | T-869-C4, C5 |
| A6 | App đọc field/password app khác hoặc hệ thống | Không read API; event scope chỉ subtree; `Surrounding` chỉ field của mình đang focus; preedit không gửi app; Password không echo/không audit nội dung | T-869-C7, I5, I10 |
| A7 | Re-parent/đổi role/đổi field kind để thoát scope hoặc giả hệ thống | `parent` bất biến với node hiện có; role ∈ manifest; không `Root`/`Terminal`; field kind bất biến & ∈ manifest.fields; root không xoá/đổi role | T-869-S5, S6, I1, I8 |
| A8 | Spam/khủng bố bộ nhớ/CPU: frame lớn, chuỗi/vec khổng lồ, patch rate, pending flood | Trần frame/ops/string/quota/rate/pending; kiểm biên trước cấp phát; atomic reject; gateway không panic; heap bounded (đo KT-872) | T-869-P3, Q1–Q7, C10 |
| A9 | Manifest độc hại: xin quyền hệ thống/role Terminal/quota quá trần/trùng app id/trường lạ | Parser strict + whitelist + trần; thất bại ⇒ không cấp instance; manifest không bao giờ cấp quyền ngoài subtree | T-869-M1–M10 |
| A10 | App chết/treo/bị revoke để lại node mồ côi/focus/preedit/pending | timeout/Close/Revoke ⇒ gỡ subtree, clear focus/preedit, reject pending, huỷ Confirm ticket liên quan, giải phóng quota/dedupe; id không tái dùng | T-869-L2–L9, C12 |
| A11 | Audit bị né (patch/reject không ghi) hoặc ghi nội dung nhạy cảm (text/password/preedit) | Mọi patch chấp nhận/từ chối, register/close/timeout/revoke ghi audit; summary chỉ loại app/op/code; không label/value/preedit; sink lỗi ⇒ fail-closed (KT-866) | T-869-L9, C11, I10 |
| A12 | **App lạm quyền kernel do `spawn` chung root CNode** (xem §4.4) | v0.1: chỉ rig app với CNode riêng mới được cấp kênh bridge; nếu rig chưa có, KT-872 không được tuyên bố hoàn thành; test QEMU kiểm cspace app chỉ có cap cho phép | T-869-C9 (QEMU KT-872) |
| A13 | App giả Local/qua mạng/claim `role=local` | App không nối WS; `parse_ws_actor` chỉ `remote`/`agent` (giữ nguyên); `Actor::App` không được WS nhận; Local seat chỉ native/console (ADR-877-05) | T-869-C8 |
| A14 | App ghi log/đọc phím thô/password qua bridge | App không nhận raw key/preedit; chỉ nhận Commit/Replace đã chốt cho field của mình; Password không compose/preedit/echo; audit/log không nội dung; app không có quyền đọc input device | T-869-I5, I6, I10 |
| A15 | UI spoof: app đặt label/Button giả "Confirm"/"System"/app khác | v0.1 app chỉ tạo node trong subtree; không thể tạo ticket Confirm thật; **không** có trường owner/provenance trên `Node` nên renderer/Agent khó phân biệt — **rủi ro tồn dư**; đề xuất gateway đánh dấu root/owner hoặc thêm provenance (Q5/Q6) | Ghi nợ + test tương lai; hiện chỉ test scope |
| A16 | App gửi `ActionDone` giả cho action của client khác / app khác | Pending key theo instance; id lạ ⇒ reject; client gốc chỉ nhận Ack/Rejected từ pending của nó | T-869-C12, L5 |
| A17 | App ghi đè dữ liệu do race với client Invoke/commit | Single-threaded gateway; app là writer duy nhất subtree; `expected_version` per node; gateway không tự sửa value app field; patch atomic | T-869-S3, S8, I9 |

### 5.3. Rủi ro tồn dư & việc phải làm

- **CSpace app** (§4.4) — nếu chưa tách, toàn bộ cross-app threat model vô hiệu; phải xanh trước khi tuyên bố KT-872.
- **Spoofing UI** (A15) — chưa có owner/provenance; ghi nợ, đề nghị Agent 0 quyết.
- **App sở hữu text field**: app thấy nội dung field của chính nó; nếu app độc hại đọc mật khẩu người dùng nhập vào field của nó, gateway không bảo vệ được — v0.1 không khuyến khích dùng Password field của app cho bí mật thật; Password field **hệ thống** do gateway/native sở hữu mới có bảo vệ đầy đủ.
- **Không có persistence app registry** v0.1: reboot = app phải Register lại; node cũ không tồn tại; chấp nhận được cho v0.1.
- **Audit volume**: 1 entry/patch chấp nhận; nếu app patch nhanh, audit RAM/đĩa tăng; rate 30/12 s `[TK]` + đo ở KT-872; không coalesce nếu chưa có thiết kế audit tương đương (ADR-877-06).
- **Event log guest 8 ô**: app patch sinh nhiều Upsert (kể cả parent) có thể đẩy nhanh reconnect window; chấp nhận (reconnect nhận Snapshot chuẩn); ghi nợ nếu cần.

### 5.4. `Actor::App(u32)` — thêm append-only (đề xuất KT-870)

- `lib/vifast-ui-proto/src/msg.rs`: thêm `Actor::App(u32)` tag `3` (sau Local=0/Remote=1/Agent=2), `w_actor`/`r_actor`; cập nhật golden `golden/v1.txt`; **không** đổi nghĩa tag cũ; `parse_ws_actor` không nhận `role=app` (app không qua WS).
- Điểm bị ảnh hưởng phải sửa cùng lượt (exhaustive match/compile): `policy.rs` (`scope_for`, `action_limit`, `can_resize`, `evaluate` default cho App ⇒ **deny/không write**); `audit_store.rs` tag actor 3 (đọc bản cũ vẫn chạy; audit entry app dùng `client=0` hoặc id instance theo quy ước KT-870); `gateway.rs` nơi match Local; `user/uigw/src/guest.rs::lease_kind` (App không bao giờ giữ lease); `user/programs/termsrv_qemu.rs` marker; `tools/vifast-uigw/web/proto.js` rActor/rActor (thêm nhánh 3 hoặc giữ decode tag 3 là app; Web không nhận Actor::App trên event thực tế nhưng phải decode được cho chắc); test/golden.
- **Không** thêm `Actor::App` vào đường WS/`handle_envelope`; actor App chỉ dùng trong audit/app API nội bộ; nếu sau này muốn app là client (không thuộc v0.1) phải thiết kế lại.

---

## 6. Text input / IME boundary (theo ADR-877)

### 6.1. ADR-869-06 — Chủ sở hữu & dữ liệu

| Dữ liệu/trạng thái | Chủ sở hữu v0.1 | Ghi chú |
|---|---|---|
| Focus target + `FieldKind` + `InputSessionId` | **Gateway/tree** (authority) | Client/Web/Native chỉ đọc + gửi Focus/raw key; app không tự khai field kind; field kind suy từ metadata node do gateway/tree quyết |
| RawKey (keycode/modifier/phase) | Gateway IME input layer | Từ native/Web/inputsrv; **không** gửi app; không ép ASCII trước IME |
| Preedit | Gateway IME state + renderer (Native/Web) | **Không** vào cây/`Value`, không `seq`, không audit, **không gửi app**; xoá khi commit/cancel/focus mất |
| Text/cursor/selection/surrounding của field | **App** (field app) / backend hệ thống (field hệ thống) | App áp Commit/Replace vào buffer của mình rồi phản chiếu bằng patch `Value`/`state`; gateway không tự sửa value node app |
| Commit / Replace | Sinh bởi IME (gateway) → gửi target | Gửi app `AppEvent::Commit/Replace` chỉ cho field của app đang focus, đúng session hiện hành; atomic một lần; không double |
| Toggle IME / mode | Gateway | Không audit; app không điều khiển |
| Password/Url/Number | Gateway từ chối compose | Không preedit/echo; raw key đi thẳng (hoặc chuyển ký tự) tới field; không ghi log/audit nội dung |

### 6.2. App `TextField` & field kind

- App tạo `TextField` qua `AppNode` kèm `field_kind`; giá trị phải ∈ `manifest.fields` (bảng §3.1); nếu thiếu field kind với `Role::TextField` ⇒ `BadMessage`/`Forbidden`; field kind **bất biến** sau khi tạo (patch đổi ⇒ `Forbidden`); node không phải `TextField` mà mang field kind ⇒ `BadMessage`.
- Gateway/table giữ field kind cho mọi node (từ KT-879: node metadata/wire do KT-879 chốt; app bridge `AppNode` đã mang trường này từ KT-870, không phụ thuộc KT-879 để test manifest/immutability). App không thể đổi field kind; client/Web chỉ đọc field kind khi focus.
- **Không** có `Role` mới cho Password/Url/Number trong v0.1 (giữ `Role::TextField` + `FieldKind`), tránh phình renderer/native; renderer che Password theo field kind (Web/Native KT-879/880).
- Focus do gateway xác thực: node tồn tại, thuộc cây, là `TextField` (hoặc `Terminal`/`Editor` theo hợp đồng KT-879); node system hay app đều qua cùng một state; với node app kiểm node thuộc subtree của instance **sở hữu** để gửi event; focus vào node app của instance khác ⇒ không có event cho instance không sở hữu.
- Khi focus vào app `TextField`: gateway gửi `AppEvent::Focus { session, node, field_kind }` cho app; app chỉ lưu/đọc, không được gửi Focus/đổi kind.

### 6.3. Raw key → IME → Commit/Replace → app

1. Client/native gửi `RawKey` (KT-879 định nghĩa wire/kiểu) cho gateway; gateway cập nhật modifier/phase; nếu field **không compose** (`Password`/`Url`/`Number`, hoặc IME tắt, hoặc phím control/navigation/escape): chuyển trực tiếp; nếu field compose (`Terminal`/`Editor`/`Text`): đưa vào IME service (ViFastKey no_std, KT-878/880).
2. IME sinh `Preedit` chỉ cho renderer; trên `Commit`/`Replace`: gateway xác định target = node đang focus + session hiện hành + kiểm writer lease/actor quyền (commit làm đổi dữ liệu; ADR-877 §3.3 B.7; Local có thể preempt như hiện tại). Field hệ thống ⇒ backend trong gateway; field app ⇒ `AppEvent::Commit/Replace` cho app sở hữu.
3. App áp Commit/Replace **atomic** vào buffer (kiểm biên UTF-8/khoảng; `Replace` theo chỉ số Unicode scalar/KT-879 chốt; lỗi ⇒ app không đổi + gửi `ActionDone`? v0.1: app không phản hồi lỗi commit, gateway đếm lỗi nếu có message `InputError` — đề xuất tối thiểu: app báo lỗi qua `Rejected`? Để đơn giản: Commit/Replace là event một chiều; app phải áp đúng; test host kiểm gửi đúng một lần; app lỗi không được double-commit). App patch `Value`/`state` mới (Text mới) qua `Patch`; gateway event echo cập nhật version; **không** double insert (gateway không sửa value).
4. `Surrounding/Cursor`: app gửi `Surrounding { session, node, cursor, text (≤64 B) }` khi cần (vd sau commit/preedit); gateway dùng cho IME sửa từ đang gõ (ADR-877 `Replace`); giới hạn v0.1: chỉ vùng quanh con trỏ/preedit, không toàn buffer; không log/audit; nếu app không gửi, IME giới hạn ở preedit hiện tại (nợ rõ, khớp ADR-877 §3.3 C).
5. **Thứ tự/mất phím**: raw key/IME queue có biên + đếm; tràn ⇒ lỗi có tên + đếm, không ghi đè im lặng, không block đói terminal/IPC (test I11, KT-879 T-879-4); event app không được drop im lặng: nếu event queue app đầy ⇒ app coi như chậm/timeout (không gửi commit dở), đếm + reject named.
6. **Focus loss/node xoá/app chết**: gateway clear focus/preedit/session; commit đến sau bị từ chối/bỏ có đếm; app nhận `Blur`/`Revoked`; không commit phần dở (test I7, L*).
7. **Nhiều client**: mỗi client session có IME state riêng (ADR-877 §3.3 B.7); app chỉ thấy session id của field nó đang focus; session cũ/không hợp lệ ⇒ `NotFocused`/bỏ có đếm; actor không gửi app.

### 6.4. Password/Url/Number & không ghi nội dung

- Field kind `Password`: **không** gọi engine, **không** preedit, **không** echo, renderer che; audit/log không chứa text/độ dài nếu không cần. `Url`/`Number`: không compose; raw key chuyển trực tiếp. App không nhận preedit/raw key cho field của mình (chỉ commit/replace).
- App bridge/audit: `Patch` audit summary không chứa `label`/`value`/text; Commit/Replace **không** audit nội dung; app `Surrounding` không log/audit; gateway log không in payload text (trừ marker đếm/loại).
- Test: T-869-I5/I10; KT-879 test `Password` beyond.

### 6.5. Web/Native boundary

- **Web**: mọi ô trong cây semantic (Terminal/Editor/TextField hệ thống **và app**) do **IME guest** compose; Web renderer **không** dùng `<input>` compose của trình duyệt; bắt `keydown`/`keyup` raw (chặn default), gửi `RawKey`, render preedit/commit/replace từ guest. Hiện `renderTextField` dùng `<input>` + `oninput/onchange` → `SetValue` ([`app.js`](../../tools/vifast-uigw/web/app.js#L474-L490)) — **phải thay** cho ô trong cây (KT-879/880; test JS harness T-869-I12). Chỉ chrome trình duyệt ngoài cây (form cấu hình/kết nối) mới compose.
- **Native**: native là renderer của cùng cây; `DesktopBackend`/native TextField sẽ dùng cùng input state; app TextField native chỉ vẽ/chấp nhận phím khi renderer mở rộng (native hiện 3 panel; xem §4/Q6). Không yêu cầu app làm gì thêm.
- **Web generic**: app `TextField` hiện tự hiện qua dispatcher `Role::TextField` (KT-860 DONE) nhưng hành vi nhập phải theo hợp đồng trên; app không cần sửa Web/SDK ngoài việc gửi node/field kind.

### 6.6. Hooks & phạm vi v0.1

- App TextField là ô **trong cây**; v0.1 **có** nếu KT-870/879/880 kịp theo thứ tự: KT-869 (bài này) → KT-870 (app bridge + node/field kind + focus stub) → KT-879 (raw key/IME state + app events) → KT-880 (engine + QEMU). Nếu KT-879/880 chưa xong ở M3, app TextField chỉ hiển thị/không IME: ghi nợ rõ ở KT-880/KT-872 (giống ADR-877 §2.8: "IME cho app ngoài nếu KT-870 chưa có TextField"); **không** giả vờ đã gõ được tiếng Việt trong app.
- `Action::Key { key: String }` giữ làm legacy, **không** dùng cho input sản phẩm; `SetValue` chỉ cho ghi nguyên giá trị tường minh (nếu còn) — KT-879 quyết; app không gửi SetValue.

---

## 7. Đầu mối cho KT-870, KT-879 (và KT-871/KT-872)

### 7.1. KT-870 — Gateway nhận patch subtree + lifecycle + tự gỡ app chết (phụ thuộc KT-869, KT-863)

**Tệp/việc đề xuất**
1. `lib/vifast-ui-proto/src/appbr.rs` (**mới**): `APP_BRIDGE_VERSION`, `AppManifest`, `AppNode`, `AppOp`, `AppRequest`, `AppResponse`, `AppEvent`, `AppRejectCode`, hằng `APP_*` [TK], codec encode/decode (LEB128, bounds trước cấp phát, strict, 0 `unsafe`); unit test; `lib/vifast-ui-proto/tests/appbr.rs`; golden `lib/vifast-ui-proto/golden/appbr_v1.txt` + sidecar `.license` (quy tắc E1/SPDX sidecar).
2. `lib/vifast-ui-proto/src/msg.rs`: `Actor::App(u32)` tag 3 + codec + golden `v1.txt`; giữ `PROTOCOL_VERSION=1` (thêm tag biến thể append-only) hoặc tăng version nếu chọn — KT-870 quyết theo quy tắc `msg.rs:12-14`; ghi rõ trong golden; JS `proto.js` decode tag 3.
3. `lib/vifast-gateway-core/src/app.rs` (**mới** — R1: `gateway.rs` 1294/1500 dòng): `AppRegistry`/`AppInstance`/`AppGrant`, validate manifest, cấp id block (phối hợp `TreeStore` — thêm `reserve_id_block`/`high_water` hoặc quản lý `next_id` qua gateway), patch scoped atomic, children/version gateway-managed, quota/rate/pending/dedupe, lifecycle `register/patch/action_done/heartbeat/close/revoke/tick` + dọn dẹp; audit `Actor::App`; API gợi ý: `app_register`, `app_patch`, `app_action_done`, `app_heartbeat`, `app_close`, `app_revoke`, `app_surrounding`, `take_app_deliveries`, và `Gateway::tick` mở rộng timeout app.
4. `lib/vifast-gateway-core/src/store.rs`: helper cấp block/kiểm subtree (nếu cần); giữ `replace_from_snapshot` không dùng cho app. `gateway.rs`: thêm field `apps: AppRegistry`, hook nhỏ (R1).
5. `lib/vifast-gateway-core/src/policy.rs`: `Actor::App` default **deny**, không write/lease/confirm; audit qua `record_audit`. `audit_store.rs`: tag actor 3 + decode tương thích ngược.
6. `user/uigw/src/guest.rs::lease_kind` + `termsrv_qemu.rs` marker + `proto.js` + test/golden cập nhật theo `Actor::App`.
7. `kernel/vifast-kbin-riscv64/build_desktop.rs` `KT742_WATCH` thêm `appbr.rs`, `app.rs` (và mọi tệp mới được link desktop) — **hook bắt buộc** kẻo T2 đo ELF cũ (bài học KT-863); đây là sửa danh sách watch trong build script, không phải logic kernel; nếu Agent 0 coi là chạm kernel cần duyệt/ghi rõ.
8. Tests: `lib/vifast-gateway-core/tests/app_scope.rs`, `app_lifecycle.rs`, `app_quota.rs`, `app_threat.rs` (mỗi tệp < 1500 dòng R1); có thể gom P* vào `lib/vifast-ui-proto/tests/appbr.rs`. Không thêm bước T2; không `#[ignore]`/retry.
9. Hợp đồng API host: KT-870 chốt tên/kiểu hàm; KT-871/872 gọi theo; test §8 là chốt hành vi, không khoá tên hàm quá mức (đổi tên test giữ assertion).

**DoD mapping KT-870**: cross-subtree/Confirm bị chặn → T-869-S*, C*; app chết gỡ subtree → L2–L4, C12; gateway không panic → C10, P3; 0 kernel → không sửa `kernel/` ngoài `KT742_WATCH` (chờ xác nhận Q9).

### 7.2. KT-879 — Input protocol + raw key + IME service (phụ thuộc KT-877, KT-878, KT-860, KT-869)

**Việc kế thừa từ KT-869**
- `lib/vifast-ui-proto/src/input.rs` (**mới**): `KeyCode` (Linux input codes), `Modifiers`, `KeyPhase`, `FieldKind` (`Terminal/Editor/Text/Password/Url/Number/None`), `InputSessionId`, `RawKey`, `Focus` (request/response), `Preedit`, `Commit`, `Replace`, `Surrounding`, `ToggleIme`; wire tag/version/golden; không dùng `Action::Key { key: String }`; không `spec/`.
- Node field-kind metadata: chọn encoding (trường mới trên `Node` hoặc role mở rộng) + version/golden + JS decoder; app bridge `AppNode` đã có field kind (KT-870), gateway ánh xạ vào node/tree; field kind bất biến với app.
- Gateway input state (có thể trong `gateway.rs`/module mới): thay `Action::Focus` ack-only ([`gateway.rs`](../../lib/vifast-gateway-core/src/gateway.rs#L471-L493)) bằng state focus/session/field kind; nhận RawKey; dispatch IME; commit/replace atomic + kiểm lease/session; clear khi node xoá/focus đổi/app gỡ (dùng hook KT-870); nhiều client session; preedit không cây/seq/audit.
- App: phát `AppEvent::Focus/Blur/Commit/Replace` cho app sở hữu; nhận `Surrounding`; preedit **không** gửi app; Password/Url/Number không compose; app không tự đổi field kind/focus; commit chỉ tới field của app đang focus. App event queue biên + đếm; không block terminal.
- Web: thay TextField trong cây khỏi `<input>` compose (hooks §6.5), render preedit từ guest; giữ chrome ngoài cây; test harness JS.
- Native/inputsrv/TermIn raw key trước ASCII; `term.vidl` giữ byte-oriented cho shell (không hack raw key vào `term.vidl`).
- Tests: `lib/vifast-ui-proto/tests/input_protocol.rs`, `lib/vifast-gateway-core/tests/input_ime.rs`, app cases `app_input.rs` (I1, I8 thuộc KT-870; I2–I7, I9–I14 thuộc KT-879/880; ghi rõ trong PR). Engine conformance/KT-878; QEMU/KT-880.

### 7.3. KT-871 / KT-872 ghi chú

- **KT-871 SDK**: mô hình `AppNode` (không children; gateway quản children/version); keyed diff NodeId ổn định = map key ngữ nghĩa → id cấp phát đơn điệu trong `[base, base+count)`; không gửi Snapshot; chỉ Upsert node đổi/Remove; `expected_version` lấy từ mirror (cập nhật bởi `TreeUpsert`/`Patched.versions`); batch ≤ `APP_MAX_OPS_PER_PATCH`/frame 4 KiB; manifest nhúng; xử lý `Focus/Commit/Replace` vào state; SDK không tự cấp id ngoài block; test host diff/identity.
- **KT-872 app mẫu**: rig app + CNode hạn chế (§4.4, Q2), 1 slot (11 trống `[TK]`), nối 2 endpoint + Frame vào gateway loop (poll trong vòng `termsrv_qemu`, không block `Recv(TERM_EP)` lâu — DM-18 `RecvTimeout` là lợi thế); đo page/proc/heap/latency; crash isolation test kill app ⇒ subtree gỡ ≤ timeout; hiển thị Web/Agent; Native cần mở rộng (Q6) hoặc nợ có tên; harness `test/boot/desktop-app.sh` **ngoài T2** ban đầu, không thêm bước T2 khi chưa duyệt.

---

## 8. Test plan red-first chi tiết (cam kết cho KT-870/KT-879/KT-872)

### 8.0. Nguyên tắc & cách chạy

- Host test trước; mỗi nhóm có **vế đỏ** trên code hiện tại hoặc compile-red (khuôn KT-844a: API chưa có ⇒ test không biên dịch được là đỏ hợp lệ; ghi log). Không `#[ignore]`, không `#[should_panic]` để né, không nới `accept()`/ngưỡng, không retry lấy xanh, flake ghi `T-INFRA` (`D2-07`).
- Tệp mới phải có SPDX, tên hợp lệ NTFS (E1), R1 ≤1500 dòng/tệp (chẻ tệp nếu cần). Không thêm dependency (D2-21), 0 `unsafe`.
- Lệnh gợi ý (chưa chạy trong KT-869): `cargo test -p vifast-ui-proto -p vifast-gateway-core` (workspace gốc); `cargo test --manifest-path user/Cargo.toml -p vifast-uigw-guest`; `cargo fmt --all -- --check`; `cargo clippy ... -- -D warnings`; `./bin/vifast rules`. Không thêm bước T2 trong KT-870/879 nếu chưa duyệt.
- **Red-first mapping**: nhóm P (codec/manifest/Actor::App) **compile-red** vì `appbr.rs`/`Actor::App` chưa có; nhóm S/M/L/Q/C **compile-red** vì `Gateway::app_*` chưa có — kèm chứng minh vì sao API cũ không thể đáp ứng: `ingest` chỉ Snapshot + `with_tree` mở toàn cây ([`gateway.rs`](../../lib/vifast-gateway-core/src/gateway.rs#L250-L297)), `Focus` không state ([`gateway.rs`](../../lib/vifast-gateway-core/src/gateway.rs#L471-L493)), `Key` no-op ([`backend.rs`](../../user/uigw/src/backend.rs#L452-L456)), không có field kind/TextField node trong cây guest; nhóm I **compile-red** vì chưa có `input.rs`/RawKey/Preedit. Khi KT-870 viết code, chạy test trước (đỏ), sau sửa (xanh), giữ log; K7 cho QEMU harness KT-872 (ảnh cũ không có bridge ⇒ harness đỏ/timeout).

### 8.1. P — Protocol/codec (`lib/vifast-ui-proto/tests/appbr.rs`, KT-870)

| Mã | Đầu vào | Kỳ vọng |
|---|---|---|
| T-869-P1 | Mỗi biến thể `AppManifest`/`AppRequest`/`AppResponse`/`AppEvent`/`AppOp` dựng hợp lệ (Register/Patch Upsert+Remove/ActionDone/Heartbeat/Close/Surrounding; Registered/Patched/Ok/Rejected; Focus/Blur/Commit/Replace/Invoke/TreeUpsert/TreeRemove/Revoked) | `encode`→`decode` roundtrip bằng nhau; golden `appbr_v1.txt` khớp byte; 0 panic |
| T-869-P2 | `Actor::App(0)`, `Actor::App(7)`, `Actor::App(u32::MAX)` qua `encode_event`/`decode_event` (Hello/Lease/ConfirmRequest) | tag 3 roundtrip; golden `v1.txt` cập nhật đúng; tag 0/1/2 nghĩa cũ không đổi |
| T-869-P3 | Byte xấu: version 0/2, tag lạ, cắt giữa, trailing byte, chuỗi len > trần bridge, vec len > max, payload > 4096, UTF-8 hỏng, varint 10+ byte | `Err` mã tương ứng (`BadVersion/BadMessage/TooLarge/Truncated/Overflow/BadUtf8/Trailing`), không panic, không cấp phát vượt trần (test len trước alloc) |
| T-869-P4 | Byte của `Envelope` hợp lệ (`Action::Session(Confirm)`, `RequestWrite`, `Snapshot` không có trong Envelope) đưa vào `decode_app_request` | `Err(BadMessage)` — không có tag trùng; khẳng định bằng test rằng `AppRequest` không có biến thể Session/Confirm/Lease/Snapshot |
| T-869-P5 | Manifest strict: thiếu từng trường bắt buộc; thêm trường lạ; version 2; id/title/role/action/field sai; trùng mục; quota 0; quota > trần; manifest > 512 B | Từng ca `Err(BadManifest/QuotaTooHigh/TooLarge)`; decode hợp lệ cho bản tối thiểu |

### 8.2. S — Scope/subtree (`lib/vifast-gateway-core/tests/app_scope.rs`, KT-870)

| Mã | Đầu vào | Kỳ vọng |
|---|---|---|
| T-869-S1 | `app_register(channel=1, manifest hợp lệ)` trên `Gateway<TestBackend>` (hoặc `DesktopBackend`), tree có Root + vài node system | `Ok(grant)`; tree có root `Window` parent=`TreeStore::root()`, `id == id_base`; `id_count == max_nodes`; block không giao với id system; `seq` +1 (1 Upsert); audit `app_register` Allowed; `AppEvent` không Snapshot |
| T-869-S2 | `app_patch` Upsert node mới `id=base+1, parent=root, role=Label, label="..."`, `expected_version=None` | `Ok`; node trong cây đúng fields; parent.children chứa id mới, parent.version tăng; `seq` tăng cho từng event; client đã attach nhận `Upsert` node + parent; audit `app_patch` Allowed |
| T-869-S3 | Patch update node hiện có với `expected_version=Some(v)` đúng; ca sai `Some(v±1)`, `None` | Đúng: version+1, cây/event/seq đúng; sai: `Rejected(VersionMismatch{current})`, cây/seq không đổi, audit Rejected |
| T-869-S4 | Upsert node id = node system, node app khác, id ngoài block (`base-1`, `base+count`), id đã xoá (≤ high_water) | Mọi ca `Rejected(OutOfScope/Forbidden)`; tree/seq không đổi; không `Upsert`/`Remove` event; audit Rejected |
| T-869-S5 | Upsert node mới parent=Root/system node/app khác; Upsert node hiện có đổi `parent` | `Rejected(OutOfScope/Forbidden)`; không đổi cây (atomic cả patch nếu cùng patch có op hợp lệ) |
| T-869-S6 | Upsert role `Root`/`Terminal`/`Unknown`/role không khai; node có action không khai; `TextField` không field kind/kind không khai; field kind trên node không phải TextField | `Rejected(Forbidden/BadMessage)`; cây/seq không đổi |
| T-869-S7 | `Remove` node lá của mình (expected_version đúng); `Remove(root)`; `Remove` node ngoài subtree; `Remove` sai expected_version; `Remove` node còn con (v0.1: chỉ lá? hoặc cho phép xoá subtree?) | Xoá lá: node mất, parent.children bỏ id, parent.version+1, events Remove+parent Upsert; root/ngoài subtree/sai version ⇒ Rejected, cây không đổi. (Nếu chọn cho phép `Remove` xoá cả subtree: cập nhật test tương ứng — quyết định KT-870 giữ "chỉ lá" cho v0.1 để đơn giản `[TK]`) |
| T-869-S8 | Patch atomic: `[Upsert hợp lệ, Upsert lỗi quyền]`, `[Remove hợp lệ, Upsert sai version]`, `[Upsert vượt quota, Upsert hợp lệ]` | `Rejected`; **không** op nào được áp; tree version/children/seq/log không đổi; 1 audit Rejected (không 1 Allowed); không event |
| T-869-S9 | Id block: đăng ký app A rồi giả lập B (nếu limit nâng trong test) hoặc kiểm block kế tiếp; node mới phải > high_water; id đã xoá không tái dùng; `NodeId` system không bao giờ trùng | Đúng; high_water tăng; id xoá không được Upsert lại; block kế tiếp bắt đầu sau block cũ; `TreeStore::check_invariants()==Ok` |
| T-869-S10 | App không phải client: đối chiếu `Gateway` không tạo `ClientId`/`Hello`; chỉ đường `app_*`; thử gọi `ingest`/`with_tree` không có trong API app (kiểm tra tĩnh/hợp đồng API); app events không chứa Snapshot | Không có client mới; không Snapshot gửi app; `app_*` signature không nhận `Envelope`/`Event` |
| T-869-S11 | 3 patch liên tiếp mỗi patch 2 ops; client attach nhận event; app nhận echo; các client khác (Local suppress) | `seq` liên tục, không hở; thứ tự event trùng thứ tự áp; app chỉ nhận node subtree của mình; Local không nhận event (như hiện tại) |
| T-869-S12 | Sau gỡ app: `TreeStore::check_invariants()==Ok`; không còn node id trong subtree; `seq` không giảm; client khác nhận Remove đủ | Đúng các bất biến (dùng chung với L2–L4) |

### 8.3. M — Manifest (`lib/vifast-gateway-core/tests/app_manifest.rs` hoặc `app_lifecycle.rs`, KT-870)

| Mã | Đầu vào | Kỳ vọng |
|---|---|---|
| T-869-M1 | Manifest tối thiểu hợp lệ (`app_id="notes"`, title, entry, roles=[TextField,Label,Button], actions, fields=[Text], quota trong trần) | `Ok`; grant đúng quota xin (≤ trần); instance created; audit |
| T-869-M2 | Thiếu lần lượt từng trường bắt buộc | Mỗi ca `Rejected(BadManifest)`; không cấp instance/root; cây/seq không đổi |
| T-869-M3 | Thêm trường/key lạ; version 2; thứ tự/độ dài sai; duplicate field trong encoding | `Rejected(BadManifest/BadVersion/TooLarge)`; fail-closed |
| T-869-M4 | `app_id` rỗng/25 B/ký tự lạ; `app_id` trùng instance đang sống; `app_id` trùng sau khi instance chết | Live trùng ⇒ Rejected; sau gỡ ⇒ cho phép register mới (instance/root mới); trùng trong cùng kênh sau Active ⇒ `AlreadyRegistered` |
| T-869-M5 | `roles` rỗng/trùng/`Root`/`Terminal`/`Unknown`/mã role ngoài enum; >8 role | Rejected `BadManifest` |
| T-869-M6 | `actions` name rỗng/17 B/ký tự lạ/trùng/role không trong `roles`/ >8; action trên role không khai | Rejected; action của node phải ⊆ manifest |
| T-869-M7 | `fields`: có TextField nhưng thiếu Text; TextField + fields rỗng; fields lạ/`None`/trùng; không TextField nhưng fields có Text; `Password/Url/Number` khai hợp lệ | Từng ca đúng quy tắc §3.1 (reject/accept tương ứng); `None` không được khai |
| T-869-M8 | `max_nodes` 0/17; `max_bytes` 0/4097; `max_patch_rate` 0/31; manifest >512 B | `QuotaTooHigh`/`TooLarge`; không cấp root; cây không đổi |
| T-869-M9 | Manifest "xin quyền": khai role Terminal, action hệ thống `run`, fields Password, quota > trần, app_id "system"/"local" | Từ chối theo quy tắc trên; manifest hợp lệ vẫn không patch được ngoài subtree (liên kết S4/C6) |
| T-869-M10 | Register lỗi rồi Register lại trên cùng kênh (nếu chính sách đóng kênh) / kênh mới | Theo §4.1: kênh lỗi bị đóng ⇒ `NotRegistered`/kênh đóng; kênh mới có thể Register lại; audit ghi reject; không rác state |

### 8.4. L — Lifecycle (`lib/vifast-gateway-core/tests/app_lifecycle.rs`, KT-870)

| Mã | Đầu vào | Kỳ vọng |
|---|---|---|
| T-869-L1 | Register hợp lệ; Register lần 2 cùng kênh; Register app thứ 2 khi instance 1 sống | Lần 2 trả `AlreadyRegistered` (hoặc `Rejected`) không cấp root/id block mới; app thứ 2 ⇒ `Busy`/`AlreadyRunning`; cây/seq không đổi |
| T-869-L2 | Active + patch vài node + `Close` | Gateway gỡ subtree (Remove đủ + parent Upsert), phát Root Upsert về client; trả `Ok`; audit `app_close`; instance hết; `check_invariants` Ok; Register lại được (mới) |
| T-869-L3 | Active; gọi `tick(now+49)` không heartbeat; `tick(now+50)` | 49: còn Active, cây nguyên; 50: bị gỡ như L2, audit `app_timeout`, `AppEvent::Revoked/Removed` ghi nhận, pending action bị reject |
| T-869-L4 | App "crash": chỉ gửi Register + patch, rồi im (không Close); các client (Web/Agent/Local) đang attach; có focus trong app field | Tick quá hạn: gỡ subtree, clear focus/preedit, pending action client nhận `Rejected`, Confirm ticket liên quan bị huỷ/reject; gateway không panic; client khác vẫn nhận event; `seq` liên tục; heap không rò (KT-872 đo) |
| T-869-L5 | `app_revoke(id, reason)` (Local/authority) khi app Active; app gửi Patch sau đó; Register lại | Patch sau revoke ⇒ `Rejected(Revoked)`; cây đã gỡ; audit revoke; app nhận `Revoked`; Register lại tạo instance mới, id mới |
| T-869-L6 | Restart: sau L2/L3/L5 register lại cùng manifest | Root NodeId mới khác root cũ; block mới (base > mọi id cũ); không node cũ; `check_invariants` Ok; audit ghi cả hai vòng đời |
| T-869-L7 | `msg_id` dedupe: gửi cùng `Patch{msg_id=7}` hai lần (cùng kênh), cùng `msg_id` ở instance mới; quá 16 `msg_id` cũ; `Heartbeat`/`Close` dedupe | Lần 2 (trong cửa sổ) trả lại kết quả cũ, **không** áp lại (seq/version không đổi thêm); instance mới không dính; dedupe bounded/giải phóng khi gỡ |
| T-869-L8 | Gateway không có app: tick/lease timeout cũ; `app_*` gọi với instance lạ | Hành vi cũ không đổi (regression `g4_lease_confirm`); instance lạ ⇒ `NotRegistered`; không panic |
| T-869-L9 | Audit: sau Register/Patch/Close/Timeout/Revoke, duyệt `audit_log()` | Có entry cho mọi transition; `actor=Actor::App(n)`; outcome/code đúng; summary không chứa label/value/text; audit_store encode/decode các entry này roundtrip; chuỗi hash cũ vẫn đọc được |

### 8.5. Q — Quota (`lib/vifast-gateway-core/tests/app_quota.rs`, KT-870)

| Mã | Đầu vào | Kỳ vọng |
|---|---|---|
| T-869-Q1 | `max_nodes=N` (vd 4): tạo 3 node con (tổng N) rồi patch thêm 1; sau đó xoá 1 và tái tạo | Tạo đến N Ok; node thứ N+1 ⇒ `Rejected(QuotaNodes)`, không áp op nào; xoá node giảm count ⇒ tạo lại được; root tính 1 node |
| T-869-Q2 | `max_bytes=B`; node label/value ngay biên (tính theo công thức §3.2), vượt 1 B; update làm tăng byte; xoá giảm | Biên đúng Ok; vượt ⇒ `QuotaBytes`/`TooLarge` atomic; byte tính lại sau xoá, không âm/không tràn |
| T-869-Q3 | Rate 30/120 tick: gửi 31 patch trong cùng cửa sổ (kể cả patch lỗi/không lỗi), rồi `tick(+120)` | Patch trong hạn Ok; vượt ⇒ `RateLimited`, cây/seq không đổi, audit Rejected; sau cửa sổ reset; patch bị rate-limited không chiếm op (khẳng định thứ tự kiểm §3.2) |
| T-869-Q4 | Patch 17 ops; frame 4097 B; 0 ops; chuỗi vượt trần từng trường | `TooLarge`/`BadMessage` trước khi áp; không cấp phát vượt trần; cây không đổi |
| T-869-Q5 | Value::Text 257 B, label 65 B, actions 9 mục, action 17 B | `TooLarge`/`BadMessage`; không cắt im lặng |
| T-869-Q6 | Capacity overflow: `max_bytes` cộng dồn base 24 B, value Int/Bool/None/Text; nhiều node vừa trần | Công thức tất định; không panic/overflow (checked arithmetic); cùng patch thứ tự op không đổi kết quả |
| T-869-Q7 | Gỡ app rồi Register app mới xin lại quota; hai app cùng lúc (test nâng limit nội bộ) | Quota giải phóng đúng; limiter độc lập theo instance, không rò bucket/pending/dedupe |

### 8.6. C — Cross-app & threat (`lib/vifast-gateway-core/tests/app_threat.rs`, KT-870)

| Mã | Đầu vào | Kỳ vọng |
|---|---|---|
| T-869-C1 | Hai instance A/B (test nội bộ cho phép `APP_MAX_INSTANCES=2`; production 1) — B Upsert/Remove node A, id trong block A; B đổi parent trỏ A | `Rejected(OutOfScope/Forbidden)`; cây A không đổi; seq không đổi; audit ghi actor B + code; A không nhận event từ nỗ lực của B |
| T-869-C2 | B gửi payload khai `app_id="A"` (field nếu có) hoặc `instance` của A | Danh tính theo kênh: B vẫn bị xử theo scope B; không có quyền A; reject; audit ghi B/app_id claim (nếu cần) |
| T-869-C3 | B gửi byte `Envelope{SessionOp::Confirm{ticket, approve:true}}`, `RequestWrite`, `Lease`, `Snapshot` qua decoder bridge | Mỗi ca `Rejected(BadMessage)`; không tạo client/lease; ticket Confirm không đổi; seq/cây không đổi |
| T-869-C4 | Client Agent/Remote tạo `Invoke` destructive trên node app ⇒ `NeedsConfirmation{ticket}`; app cố gửi Confirm/approve hoặc Patch; rồi Local giải quyết | App không có message Confirm ⇒ không thể duyệt; ticket còn nguyên cho Local; Local approve mới chuyển action cho app (nếu node còn); Local reject ⇒ request nhận Denied; audit đủ; app không thấy Confirm |
| T-869-C5 | App gửi `ActionDone` cho action_id không pending/của client khác/đã dùng | Rejected; client gốc không nhận Ack giả; pending giữ nguyên; audit reject; app không đổi được lease/confirm |
| T-869-C6 | B cố sửa Root hệ thống, Window system, node Terminal/Editor, hoặc tạo node parent=Root | `Rejected(OutOfScope/Forbidden)`; node system giữ version/giá trị; không event ngoài |
| T-869-C7 | A tạo node `TextField`/`Label` có value "secretA"; B thử mọi request (không có API đọc) và lắng nghe `AppEvent` của B; client khác thay đổi field A; client focus field A | B không nhận `TreeUpsert/Commit/Focus/Surrounding` nào về node/value A; B chỉ nhận event subtree B; giá trị "secretA" không xuất hiện trong bất kỳ message/audit nào gửi B |
| T-869-C8 | WS guest thử `role=app`, `role=app&id=1`, `role=local`; app bridge không qua WS | `parse_ws_actor` reject (403 trước upgrade) cho mọi trường hợp; `Actor::App` không xuất hiện qua WS; guest WS test cũ vẫn xanh |
| T-869-C9 | QEMU (KT-872, harness ngoài T2): kiểm cspace app chỉ chứa cap self + bridge + frame/VM, không FS/net/GPU/input; app thử gọi FS/net trực tiếp | Kỳ vọng app **không** có cap đó (đỏ nếu còn dùng chung root CNode — vế đỏ trên ảnh cũ/spawn chung); `desktop-app.sh` marker cspace; ghi nợ nếu chưa làm được |
| T-869-C10 | Byte rác/hostile: 0 byte, random 1000 B, tag lạ, id trùng trong 1 patch, parent trỏ chính nó/vòng, children không tồn tại, Remove id root, 1000 op, chiều sâu cây vượt quota | Gateway không panic, không treo, không đổi cây ngoài phần hợp lệ (atomic), trả `Rejected` có mã, heap không tăng vĩnh viễn (KT-872 đo); host test kiểm trạng thái |
| T-869-C11 | Audit sau các reject trên: có entry Rejected với code, actor App, không nội dung value/label; audit sink lỗi (nếu API cho) ⇒ patch không được Ack (fail-closed, hook KT-866) | Đúng; audit hash-chain vẫn nối chuỗi; old-format entries decode được |
| T-869-C12 | Pending action: 8 action chờ; thứ 9 ⇒ client `Rejected(Busy)`; 1 action quá 50 tick ⇒ Rejected timeout; app chết ⇒ tất cả pending reject; app `ActionDone` ok ⇒ client `Ack` đúng action_id; dedupe client gửi lại cùng action_id không tạo pending thứ 2 | Đúng toàn bộ; audit; không rò pending/action_id |

### 8.7. I — Text input/IME boundary (`app_input.rs` KT-870 + `input_ime.rs` KT-879)

| Mã | Chủ (task) | Đầu vào | Kỳ vọng |
|---|---|---|---|
| T-869-I1 | KT-870 | App `TextField` tạo với field kind ∈ manifest; kind không khai; thiếu kind; node không phải TextField mang kind; patch đổi kind node hiện có | Đúng: accept; sai: `Rejected(Forbidden/BadMessage)`; field kind lưu trong tree/gateway; app không đổi được |
| T-869-I2 | KT-879 | Client gửi Focus vào app TextField node; focus node system; focus node không tồn tại; app gửi Focus vision (không có message) | Gateway state = node + field kind + session; app sở hữu nhận đúng 1 `AppEvent::Focus`; node system không gửi app; node app B không gửi A; node không tồn tại ⇒ reject như cũ; app không gửi Focus |
| T-869-I3 | KT-879 | Raw key compose trên field `Text` của app (stub engine) → Commit "á"; app áp và gửi patch value; kiểm tra tree/seq/event | Gateway gửi đúng 1 `Commit{session,node,text}` cho app; app nhận 1 lần; gateway **không** tự sửa node value; sau patch value mới, seq/event chuẩn; audit không chứa text |
| T-869-I4 | KT-879 | Replace [start,end] hợp lệ (chuỗi tiếng Việt nhiều byte, chỉ số Unicode scalar), biên sai/giữa ký tự/ngoài text, phát lại cùng session | Hợp lệ: app nhận 1 `Replace` atomic, không double; sai: reject/bỏ có đếm, không panic, không cắt UTF-8; session cũ/sai ⇒ `NotFocused`/bỏ đếm |
| T-869-I5 | KT-879 | Field `Password`/`Url`/`Number` (system + app khai hợp lệ): raw key gõ chữ; bật IME; kiểm preedit/commit/audit/event | Không gọi engine/không preedit cho Password/Url/Number; Password không echo/không log/không audit text; commit trực tiếp (nếu có) chỉ tới target; app không nhận preedit; renderer che Password |
| T-869-I6 | KT-879 | Raw key compose (chưa commit) trên app TextField: kiểm tree/`seq`/audit/`AppEvent`/renderer | Preedit chỉ tới renderer; không Upsert/`seq`; không audit; **không** `AppEvent::Preedit`; app không thấy preedit; commit sau mới gửi |
| T-869-I7 | KT-879 | Focus đổi sang node khác/node bị xoá/app gỡ khi đang có preedit; gửi Commit/Replace đến sau với session cũ | Preedit bị xoá, không commit phần dở; commit/replace đến sau bị từ chối/bỏ có đếm; app nhận `Blur`/`Revoked`; không có event cho app không sở hữu |
| T-869-I8 | KT-870 | App gửi Patch đổi field kind; app tạo `TextField` kind Password khi manifest không có; app gửi request kiểu Focus/Commit/SetValue | Bị từ chối; gateway không nhận field kind từ app ngoài manifest; app không có message Focus/Commit/SetValue |
| T-869-I9 | KT-879 | Commit "á" rồi app phản chiếu bằng patch; kiểm client Web/Native nhận Upsert value mới một lần; app không patch; app patch chậm | Không double insert; client thấy 1 Upsert; history/version đúng; app không patch ⇒ value cũ (không tự sửa hộ) |
| T-869-I10 | KT-879 | Log/audit sau khi gõ chuỗi tiếng Việt + password vào app field; kiểm nội dung audit/log/events gửi app | Không có text/label/password/preedit trong audit/log/event app; chỉ loại action/outcome/code; app chỉ nhận commit/replace của field nó focus |
| T-869-I11 | KT-879 | Burst raw key vào app TextField (vượt queue), Resize/focus chen giữa; đếm drop | Hàng đợi biên; tràn ⇒ lỗi có tên + đếm, không ghi đè mờ, không block terminal; thứ tự key giữ; không làm đói luồng shell/IPC |
| T-869-I12 | KT-879/880 (JS harness) | Render cây có app `TextField` (và TextField hệ thống); gõ phím thật trong harness Web; kiểm DOM/`RawKey`/preedit | Không dùng composition/`oninput`/`onchange`→`SetValue` cho ô trong cây (test tĩnh/hành vi đỏ với `app.js:474-490` hiện tại); `keydown` bắt raw, chặn default; preedit từ guest hiển thị; chrome ngoài cây vẫn compose |
| T-869-I13 | KT-880 (QEMU) | Gõ `tiếng Việt` Telex vào app `TextField` bằng phím thật (sendkey/inject); kiểm preedit/commit/sửa từ; password không compose | Commit đúng chữ có dấu; sửa từ/preedit đúng; password không compose/echo; không ghi phím; heap không tăng vô hạn — harness `desktop-app.sh`/KT-880, ngoài T2 trước |
| T-869-I14 | KT-879 | Commit khi client gửi raw key không giữ writer lease (Remote/Agent) hoặc Local; kiểm lease/session | Chỉ session có lease/Local mới commit làm đổi dữ liệu; không lease ⇒ reject/không phát Commit; Local preempt theo policy hiện có; app không tự nhận lease |

### 8.8. E2E/QEMU (KT-872/880 — harness ngoài T2 trước, không thêm bước T2 nếu chưa duyệt)

- `test/boot/desktop-app.sh` (**mới ở KT-872**): boot `product-desktop`, app mẫu gửi Register (manifest), patch cây, Web/WS khách thấy `Window` app; Agent Invoke button ⇒ app patch; kill app ⇒ subtree gỡ ≤ timeout (T-869-L4), Web nhận Remove; app không có cap FS/net (T-869-C9 marker cspace); đo heap/page/proc/latency (trích log); 2 client cùng thấy cây app; Confirm vẫn Local.
- K7: chạy harness trên ảnh trước khi có bridge/rig (hoặc commit cũ) phải đỏ với mã/marker rõ (thiếu app, timeout); ghi log; không tuyên bố "đã chạy" khi chưa chạy.
- Không thêm bước T2 mới; nếu Agent 0 duyệt sau, tuân `bin/lib/consts.sh` (`D2-235`/`D2-245`) + quy trình duyệt.

### 8.9. Test hiện có phải giữ xanh

`lib/vifast-gateway-core` (gồm `g4_lease_confirm`, `kt822`, `kt841b_resize`, `kt845_lease_timeout`, `sim`, `live`, `audit_store`, `kt741`), `lib/vifast-ui-proto` (`wire`, `resize`, `ps_frame`), `user/uigw` (27 unit + `tests/ws_guest.rs` 5), `tools/vifast-uigw` (`web_app` 2, `hub` 26), harness desktop hiện có (`desktop-sync.sh`, `desktop-actor-roles.sh`, `editor.sh`, `term-resize.sh`…). Đổi `Actor`/`Node` wire ⇒ cập nhật golden + JS + host test **trong cùng commit**; không sửa kỳ vọng cũ để né.

---

## 9. Rủi ro & câu hỏi cho Agent 0

### 9.1. Rủi ro

| Rủi ro | Dấu hiệu/dẫn chứng | Giảm thiểu/việc cần |
|---|---|---|
| App ngoài thừa hưởng cap ảnh qua `spawn` | `spawn` pool dùng chung root CNode ([`proc_spawn_pool.rs`](../../kernel/vifast-kbin-riscv64/src/proc_spawn_pool.rs#L285-L300)); chưa có CNode app | Rig app riêng + test C9 trước khi tuyên bố KT-872; Q2 |
| Chết chỉ phát hiện bằng timeout | gateway không có fault notification; tick 10 Hz (`guest.rs:330-335`); 50 tick `[TK]` | Chấp nhận trễ ≤ timeout + test L3/L4; nếu cần tức thời ⇒ DM/rig (Q3) |
| Heap 64 KiB / KT-862 REVIEW, KT-863 BLOCKED | heap guest 64 KiB; free-list chưa chốt cổng; app + gateway + IME cùng process; quota `[TK]` chưa đo | Đo ở KT-872; không nới hằng; giữ node/byte/rate thấp; theo dõi leak-slope |
| R1 / watch ảnh | `gateway.rs` 1294/1500; `KT742_WATCH` liệt kê từng file | Tách `app.rs`/`appbr.rs`; thêm vào watch (KT-870); Q9 |
| Thêm `Actor::App` vỡ match/golden/JS/audit | `policy.rs`, `audit_store.rs`, `guest.rs`, `termsrv_qemu.rs`, `proto.js` | Cùng commit cập nhật + test P2/L9; không đổi tag cũ |
| App tree không hiện Native | native chỉ 3 Window ([`render.rs`](../../user/gpusrv/src/render.rs#L1134-L1168)); DoD KT-872 đòi hiện Web/Native/Agent | Mở rộng native renderer (0 kernel) hoặc Agent 0 chốt nợ có tên (Q6) |
| Web compose hai lần | `app.js:474-490` dùng `<input>` compose | KT-879/880 thay cho ô trong cây; test I12; giữ chrome ngoài cây |
| Audit phình/chậm hoặc né | 1 entry/patch; sink fail-closed chưa có ở gateway-core (KT-866) | Rate + quota; hook KT-866; test C11; không coalesce khi chưa có thiết kế audit tương đương |
| Manifest spoof/launch authority | manifest app tự gửi; app_id/title giả được; chưa có Local duyệt launch | Chấp nhận trong v0.1 nếu chỉ Local/shell khởi động app; Q5; thêm provenance/A15 |
| App tạo TextField/Password nhưng KT-879/880 chưa xong | hợp đồng input chưa có | Ghi nợ rõ; app TextField không tuyên bố IME cho tới KT-880; test I2–I14 chờ |
| Phụ thuộc/overlap task | KT-870 (KT-863 BLOCKED), KT-879 (KT-878/860), KT-880; KT-881 checker | Giữ §7 mapping; không mở KT-870 khi KT-863 chưa xong; cập nhật QUEUE do lead |

### 9.2. Câu hỏi / quyết định cần Agent 0

1. **Duyệt transport user-space** (`appbr` trong `vifast-ui-proto`, kênh IPC endpoint riêng + Frame 4 KiB, **không `.vidl`/`spec/`**) và ADR/test plan này làm nền KT-870/871/872/879/880. **[CẦN XÁC NHẬN]**
2. **CSpace/rig app**: xác nhận không dùng `spawn` chung cho app ngoài (vì thừa hưởng root CNode); cho phép KT-872 thêm rig app CNode riêng (slot 11 `[TK]`) hoặc cần DM/kernel trước? Ai duyệt thay đổi `kernel/vifast-kbin-riscv64` này? **[CẦN XÁC NHẬN]**
3. **Phát hiện app chết**: chấp nhận heartbeat + timeout 50 tick `[TK]` cho v0.1 (gỡ ≤ 5 s) hay muốn fault notification tức thời (DM/kernel-rig)? **[CẦN XÁC NHẬN]**
4. **Ai được phép Register app**: v0.1 chỉ Local/shell (launch người dùng) hay Agent `run` cũng được? Có cần Local Confirm/allowlist cho launch, hay đủ vì app bị scope/quota chặn? **[CẦN XÁC NHẬN]**
5. **Manifest nguồn & provenance**: app tự gửi manifest trong Register (đề xuất) hay launcher `Grant` riêng; có thêm trường owner/provenance trên `Node`/root để chống spoof UI (A15) không? **[CẦN XÁC NHẬN]**
6. **Native renderer**: KT-872 DoD "hiện Web/Native/Agent" trong khi native chỉ vẽ 3 Window — mở rộng native generic (0 kernel, việc KT-872/873) hay chấp nhận nợ có tên cho v0.1? **[CẦN XÁC NHẬN]**
7. **`Actor::App(u32)`**: đồng ý thêm append-only tag 3 vào user-space UI protocol + audit (không `spec/`), thay vì chỉ dùng `Actor::Agent` hay audit riêng? **[CẦN XÁC NHẬN]**
8. **Chủ sở hữu text app field**: app giữ text/cursor, gateway gửi Commit/Replace, app patch lại (đề xuất) — hay gateway tự sửa `Value` node? Và encoding `FieldKind` trên `Node` do KT-879 quyết (thêm trường/role)? **[CẦN XÁC NHẬN — KT-879]**
9. **`KT742_WATCH`** (build script) trong KT-870: được phép sửa danh sách watch (không logic kernel) để T2 đo ELF mới, hay phải giao task/duyệt riêng? **[CẦN XÁC NHẬN]**
10. **Hằng `[TK]` & quota** (16 node/4096 B/frame 4096 B/30 patch/12 s/50 tick): giữ làm mặc định v0.1 chờ đo KT-872 hay cần chốt khác trước? Có cần DM cho dynamic memory nếu app+gateway không đủ 64 KiB (theo ADR-877 §6.3 Q8)? **[CẦN XÁC NHẬN]**
11. **Audit app patch**: 1 entry/patch (đề xuất) với rate thấp, hay cần audit từng op? Sink audit fail-closed do KT-866 lo — xác nhận hook. **[CẦN XÁC NHẬN — KT-866]**
12. **FieldKind cho app**: cho app khai `Password/Url/Number` (không compose) như §3.1 hay chỉ `Text` cho app v0.1 (giảm bề mặt; Password của app không bảo vệ được khỏi app)? **[CẦN XÁC NHẬN]**
13. **Windows/UI app launch & Processes**: có cần `Processes` liệt kê app/pid trong v0.1 (nguồn dữ liệu thật từ `procsrv`/service, không parse `ps`) không? (ADR-877 §6.3 Q7). **[CẦN XÁC NHẬN]**

### 9.3. Việc tiếp theo đề xuất (không sửa sổ task trong bài này)

- Agent 0 duyệt §0/§2/§5/§9.2; lead cập nhật `QUEUE` (KT-869) khi duyệt.
- KT-870 (sau khi KT-863 xong / hoặc tách phần host-only theo lead): tạo `appbr.rs`, `app.rs`, `Actor::App`, tests P/S/M/L/Q/C; red-first; cập nhật watch; báo cáo lệnh + output + cây.
- KT-879: input protocol/field kind/focus/IME + app events; tests I2–I14 (phần KT-879); Web/JS; không sửa `spec/` nếu không cần; nếu cần `.vidl` ⇒ `APPROVED` trước.
- KT-878 → KT-880: engine + QEMU gõ tiếng Việt trong app/system field.
- KT-871/872: SDK + app mẫu + rig/CNode + harness ngoài T2; đo heap/page/proc/latency.

---

## 10. Đối chiếu DoD KT-869 & xác nhận phạm vi

| Yêu cầu DoD KT-869 (`QUEUE.md:35`) | Chỗ đáp ứng |
|---|---|
| ADR + test plan; `.vidl` hay user-space; nếu `.vidl` mới thì trình duyệt spec riêng; không code | §2 (user-space, không `.vidl`, sketch thay thế không sửa spec), §8, §0; 0 code/spec/kernel |
| Scoped subtree | §2.5, §3, §5, §8.2–8.3 |
| Manifest/lifecycle/quota | §3, §4, §8.3–8.5 |
| Threat model cross-app | §5 (A1–A17 + tồn dư), §5.4, §8.6 |
| Text input/IME boundary theo ADR-877 | §6, §7.2, §8.7 |
| Test plan red-first chi tiết (mã ca, đầu vào, kỳ vọng) nguồn/tài liệu dẫn file/dòng | §8.1–8.9; §1/§2–6 có link dòng |
| Đầu mối cho KT-870 và KT-879 | §7.1, §7.2 (+ KT-871/872 §7.3) |
| Rủi ro & câu hỏi cần Agent 0 | §9.1, §9.2 |
| Chỉ tạo `agent/JOURNAL/kt869-app-bridge-design-20261219.md`; không sửa sổ/STATE/ADR khác; không T2/QEMU | Đã kiểm `git status --short` sau khi tạo (báo cáo cuối); không chạy T2/QEMU; không chạm `spec/`, kernel, mã sản phẩm |

**Câu hỏi mở ghi nhận**: §9.2 (13 mục). **Không có bản sửa `spec/`/`.vidl` nào được tạo trong bài này.**
