# KT-877 — ADR kiến trúc nền & input (v0.1): service/app/process, ranh giới Web↔Native, hợp đồng IME

**Trạng thái**: ADR + inventory + test plan **đề xuất, chờ Agent 0 duyệt**; **0 code, 0 `spec/`, 0 kernel**.
**Ngày**: 2026-12-19 · **Nhánh**: `task/kt877` · **Base**: `main` `40b6417b` · **Chỉ sửa tệp này**.
**Phạm vi**: v0.1 (mốc M0–M4 theo [`v0.1-ke-hoach-20261219.md`](./v0.1-ke-hoach-20261219.md)); phần ngoài v0.1 ghi ở §2.8.
**Nguồn**: `AGENTS.md`; [`QUEUE.md`](../QUEUE.md); [kế hoạch v0.1](./v0.1-ke-hoach-20261219.md); [`DECISIONS.md`](../DECISIONS.md) (`D2-380`..`D2-391`); [`STATE.md`](../STATE.md)/[`NOW.md`](../NOW.md); nhật ký `KT-860`/`KT-862`; mã nguồn dẫn theo từng kết luận. Kế hoạch bộ nhớ tạm `/tmp/vifast-kt862-tmp/plan.md` (bản tư vấn, **ghi rõ chưa xác minh lại trên repo**) chỉ dùng làm định hướng; **không** trích số đo từ đó.

> **Quy ước dẫn chứng**: mọi liên kết dạng `...rs#Lx-Ly` trỏ tới dòng trong cây hiện tại. Trạng thái sổ task chỉ đọc từ `QUEUE.md`/`STATE.md`; bài này **không** cập nhật sổ, không đổi `spec/`, không đổi mã sản phẩm.

---

## 0. Kết luận ngắn (TL;DR)

1. **Một thẩm quyền duy nhất trong guest**: cây UI, `seq`, writer lease, policy/Confirm/audit, IME và input state đều thuộc guest; Web, Native và Agent chỉ là client/renderer. Host không giữ trạng thái nghiệp vụ ở đường sản phẩm.
2. **Service/app/process**: v0.1 giữ gateway + UI hệ thống + IME như **module/service logic trong process thẩm quyền hiện có** (`termsrv_desktop.elf`/`GuestDesktop`, không thêm process hay syscall); **app ngoài = process riêng** với subtree scoped, manifest/lifecycle/quota. `AppBackend` in-process chỉ cho hệ thống; app ngoài không được chạy trong gateway.
3. **Web↔Native**: `product-desktop` là ảnh tham chiếu duy nhất (KT-855 chốt lần cuối); Web nối **WS của guest trực tiếp qua hostfwd**, host launcher **chỉ phục vụ file tĩnh** (không `/ws`, không relay, không serial/console, không workspace). `ui os` + hub/serial và `ui desktop` + `hub --desktop-relay` chỉ còn **dev/legacy**, phải bị cấm khỏi đường sản phẩm (KT-881).
4. **Local seat**: chỉ native/console cục bộ mới sinh `Actor::Local` và duyệt pairing/Confirm; Web/Remote/Agent **không bao giờ** được Local. `parse_actor` của hosted server nhận `role=local` từ loopback là đường dev, bị cấm ở sản phẩm.
5. **App scope**: một app ngoài chỉ được patch trong subtree do gateway cấp; không gửi Snapshot, không gửi Session/Confirm/Lease, không sửa System/Confirm/app khác; app chết ⇒ gateway gỡ subtree; quota fail-closed. Bridge ưu tiên **user-space** (UI protocol); `.vidl` mới phải trình `APPROVED` (KT-869).
6. **Input**: `Action::Key { key: String }` không đủ; v0.1 thay bằng **raw key có kiểu** (keycode + modifier + repeat/phase + focus/session + field kind do gateway quyết) đi trước mọi chuyển ASCII; guest sở hữu IME; hợp đồng **preedit / commit / replace** + surrounding/cursor; không ghi phím/mật khẩu vào log.
7. **Ranh giới compose Web/Native**: mọi ô trong cây semantic (Terminal/Editor/TextField của guest và app) do **IME guest** compose, kể cả khi hiển thị trên Web (tắt compose của trình duyệt trên các ô này); chỉ chrome trình duyệt ngoài cây mới do trình duyệt compose; Password/URL/Number không compose.
8. **ViFastKey**: chốt đường `vfk-core` + `vi-syllable` bản `no_std` cho Telex/VNI tối thiểu (**D2-390**, kế hoạch §4.4); không kéo `vfk-engine` std, `vfk-ffi`, serde/charset/emoji/macro/candidate/IME mobile vào v0.1. `KT-878` kiểm nguồn/giấy phép/khả năng build trước khi thêm dependency.
9. **Trạng thái hiện tại phải ghi đúng**: `KT-860` **DONE** (Web renderer generic theo Role/action); `KT-862` **REVIEW** (free-list đã merge, host/desktop test xanh nhưng T2 toàn cục còn T-INFRA, chưa DONE; `KT-863` vẫn BLOCKED) — xem §1.7.
10. **Cần Agent 0 quyết** (không tự chốt trong task này): duyệt ADR; Local seat cuối cùng (KT-855); bridge user-space hay `.vidl` mới (KT-869); có đưa checker KT-881 vào `check` (khóa số bước `D2-235`/`D2-245`) và xử lý mâu thuẫn cổng M0 "danh sách cấm phải có test đi kèm" với phụ thuộc `KT-881 ← KT-859`; nguồn dữ liệu thật cho `Processes`; xử lý khoảng trống native renderer 3 panel khi app ngoài cần hiển thị Native; phạm vi bộ nhớ động B1/B2 cho app ngoài.

---

## 1. Bản đồ "thật/nháp" hiện tại (inventory)

### 1.1. Web

| Mảng | Thật (chạy được, có test/bằng chứng) | Nháp / giàn giáo | Nguồn |
|---|---|---|---|
| Renderer Web | Renderer semantic generic theo `Role` (`Root/Window/Terminal/List/ListItem/Button/TextField/Label/Group` + `Unknown`), mọi `Window` vào `#windows`; action lạ vẫn phát `Invoke` đúng `node.id` + `expected_version`; toolbar chuyên dụng dò theo capability, không theo nhãn panel; test host `web_app`/`hub` passed (journal KT-860 ghi). **KT-860 DONE** | Toolbar còn heuristic capability; nhiều Terminal chỉ Terminal đầu có panel run; action có tham số cấu trúc (`create`/`mkdir`/`save`/`run`/`rename`) còn do form/toolbar riêng; `findPreviewLabel` suy preview từ Label/ListItem; `#role` select và form terminal dạng dòng lệnh vẫn là chrome của hub/relay cũ | [`app.js`](../../tools/vifast-uigw/web/app.js#L1-L13), [`index.html`](../../tools/vifast-uigw/web/index.html#L78-L86), [journal KT-860](./kt860-web-generic-20261219.md#L1-L33) |
| Web → guest authority | Guest có gateway thật (`GuestDesktop` + `Gateway<DesktopBackend>`) và `ws_guest` — WS `/ws` **ngay trong guest** qua `socket.vidl`, mỗi kết nối một `ClientId`, `Gateway::connect(actor)`; `role=local` bị 403; 3 WS client + kết nối thứ 4 bị 503; harness `guest-ws-direct.sh` kiểm 12 điểm | Web UI **chưa** nối trực tiếp WS guest: `app.js` mở `ws://${location.host}/ws?role=...` (cùng origin với server đang phục vụ trang); hub `--desktop-relay` đứng giữa WS↔serial COBS, giữ state relay (cache Hello/Snapshot, lease owner, pending writes, action id tổng hợp) | [`ws_guest.rs`](../../user/uigw/src/ws_guest.rs#L13-L26), [`ws_guest.rs`](../../user/uigw/src/ws_guest.rs#L479-L511), [`ws_guest.rs`](../../user/uigw/src/ws_guest.rs#L591-L655), [`app.js`](../../tools/vifast-uigw/web/app.js#L737-L755), [`desktop_relay_cli.rs`](../../tools/vifast-uigw/src/desktop_relay_cli.rs#L1-L11), [`desktop_relay_cli.rs`](../../tools/vifast-uigw/src/desktop_relay_cli.rs#L42-L57), [`guest-ws-direct.sh`](../../test/boot/guest-ws-direct.sh#L1-L33) |
| `ui os`/`hub` (U1) | Boot ảnh `product-all`/`product-general` + host `hub` + serial thật; Files thật qua `fs.vidl`; Local xin lease; e2e `uigw-os-e2e.sh` | **Host giữ gateway/cây UI**: `LiveGuestWorkspace` dựng cây từ chữ console guest (`# shell: ps n=`, `ls`, `cd/pwd`, `cat`, …) qua `ConsoleFilter` và các `ingest_guest_*`; actor lấy từ query (`parse_actor`), loopback + `role=local` ⇒ `Actor::Local`; đúng là giàn giáo G0/bring-up, **không** phải đường sản phẩm theo `D2-387`/`D2-390` | [`server.rs`](../../tools/vifast-uigw/src/server.rs#L68-L77), [`server.rs`](../../tools/vifast-uigw/src/server.rs#L271-L361), [`server.rs`](../../tools/vifast-uigw/src/server.rs#L470-L478), [`server.rs`](../../tools/vifast-uigw/src/server.rs#L680-L684), [`server.rs`](../../tools/vifast-uigw/src/server.rs#L1000-L1018), [`hub_cli.rs`](../../tools/vifast-uigw/src/hub_cli.rs#L221-L228), [`uigw-os.sh`](../../tools/uigw-os.sh#L1-L8) |
| `ui desktop` (U3) | Ảnh `product-desktop` + `GuestDesktop` thật; terminal shell thật; Files đọc `/` thật qua `fs.vidl`; Local native preempt lease; `desktop-sync.sh` 16 check | Launcher mặc định vẫn gọi `hub --desktop-relay` (WS↔serial COBS), host phục vụ HTML/JS tĩnh + route `/ws`; theo `D2-387`, host chỉ được static ở đường sản phẩm ⇒ KT-859 phải thay đường này | [`uigw-desktop.sh`](../../tools/uigw-desktop.sh#L1-L8), [`uigw-desktop.sh`](../../tools/uigw-desktop.sh#L176-L183), [`desktop_relay_cli.rs`](../../tools/vifast-uigw/src/desktop_relay_cli.rs#L450-L505), [`desktop-sync.sh`](../../test/boot/desktop-sync.sh#L1-L10) |
| Demo host | `DemoWorkspace` + fixture README/notes; `serve`/`render`/`bridge`; agent CLI hosted kiểm policy/confirm/audit | Là app mẫu/file manager giả; chỉ được ở test/dev, không được là đường sản phẩm (`D2-390` §2) | [`demo.rs`](../../lib/vifast-gateway-core/src/demo.rs#L20-L30), [`demo.rs`](../../lib/vifast-gateway-core/src/demo.rs#L444-L455), [`server.rs`](../../tools/vifast-uigw/src/server.rs#L410-L412), [`main.rs`](../../tools/vifast-uigw/src/main.rs#L45-L52) |

**Kết luận Web**: renderer đã generic thật (KT-860 DONE), guest WS authority đã có thật (KT-846b), nhưng **đường Web mặc định vẫn là host relay/console-parse**; đây là điểm KT-859/KT-861/KT-881 phải đóng.

### 1.2. Native

| Mảng | Thật | Nháp / giới hạn | Nguồn |
|---|---|---|---|
| Desktop native | `termsrv_desktop.elf` dựng desktop 3 panel, vẽ bằng `gpusrv::render::render_desktop_static` (0 cấp phát/khung), terminal shell sống, Files `/` thật, Editor buffer + clipboard, Confirm native, audit bền | Renderer **cứng 3 panel theo thứ tự** `Window` 0/1/2; cửa sổ thứ 4 không được vẽ; tên panel `Terminal/Files/Processes` nằm trong layout; `Processes` để rỗng; Editor là buffer native **không phải node**, chỉ append + backspace, trần 512 B, không con trỏ/selection; focus UI (`DesktopState.focus`) tách khỏi gateway | [`render.rs`](../../user/gpusrv/src/render.rs#L50-L58), [`render.rs`](../../user/gpusrv/src/render.rs#L696-L699), [`render.rs`](../../user/gpusrv/src/render.rs#L1134-L1168), [`uigw/src/lib.rs`](../../user/uigw/src/lib.rs#L385-L441), [`uigw/src/lib.rs`](../../user/uigw/src/lib.rs#L45-L52), [`uigw/src/lib.rs`](../../user/uigw/src/lib.rs#L1085-L1145), [`uigw/src/lib.rs`](../../user/uigw/src/lib.rs#L1161-L1269) |
| Local seat native | `GuestDesktop` tạo `gw.connect(Actor::Local)` in-process; native đọc thẳng cây; phím vật lý (QEMU `sendkey`) và Confirm/lease Local; `Local` không qua mạng | Native UI điều khiển trực tiếp backend (Editor save ghi đè FS, terminal bytes đẩy thẳng shell) **không qua cổng policy/audit của gateway**; đây là nợ KT-866 (§2.7) | [`uigw/src/lib.rs`](../../user/uigw/src/lib.rs#L671-L718), [`policy.rs`](../../lib/vifast-gateway-core/src/policy.rs#L252-L255), [`termsrv_qemu.rs`](../../user/programs/termsrv_qemu.rs#L2299-L2345) |
| Native input | Driver virtio-input U-mode thật (`inputsrv`), `TermIn` dịch phím/chuột; `ui_key_from_bytes` cho phím UI; `edit`/Copy/Paste/Save/Resize | Dịch **sang ASCII byte sớm** (`key_to_ascii`), phím UI suy từ chuỗi escape byte (`\t`, `\x1b[A`, …), không raw key/không preedit/không field kind; `Action::Key` từ Web/thay thế chỉ là chuỗi và guest backend bỏ qua (`Ok("key")`) | [`inputsrv/src/term.rs`](../../user/inputsrv/src/term.rs#L1-L17), [`inputsrv/src/term.rs`](../../user/inputsrv/src/term.rs#L300-L383), [`render.rs`](../../user/gpusrv/src/render.rs#L730-L773), [`uigw/src/lib.rs`](../../user/uigw/src/lib.rs#L580-L592) |

### 1.3. Agent

| Mảng | Thật | Nháp / giới hạn | Nguồn |
|---|---|---|---|
| Kết nối Agent/Remote | WS guest nhận `role=remote|agent&id=N>0`, đúng 2 khóa; mỗi kết nối một `ClientId`, actor gán ở gateway; Remote mặc định read-only; Agent scope hẹp (rate limit, destructive → `NeedsConfirmation` → chỉ `Actor::Local` duyệt); audit trong guest | Actor vẫn lấy từ **query** `role`/`id`; chưa có pairing/bearer token/revoke/RNG kiểm (thuộc KT-864/865/866); `Agent(1)` serial path cũ vẫn tồn tại cho các harness; `parse_actor` hosted loopback nhận `role=local` là đường dev phải cấm ở sản phẩm | [`ws_guest.rs`](../../user/uigw/src/ws_guest.rs#L479-L511), [`policy.rs`](../../lib/vifast-gateway-core/src/policy.rs#L38-L114), [`gateway.rs`](../../lib/vifast-gateway-core/src/gateway.rs#L1006-L1019), [`server.rs`](../../tools/vifast-uigw/src/server.rs#L1000-L1018), [`D2-387`](../DECISIONS.md#L130-L132) |

### 1.4. Process / app / bộ nhớ

| Mảng | Thật | Nháp / giới hạn | Nguồn |
|---|---|---|---|
| Process/service | Kernel process/TCB, scheduler, IPC, `procsrv` thật (`WAIT`/`KILL`/fault Exit); các service `termsrv`/`fssrv`/`netsrv`…; `termsrv_desktop.elf` chạy gateway + UI + terminal + FS client trong một process | `procsrv` **không có giao thức liệt kê process**; `Processes` trong cây rỗng (bị bỏ để tiết kiệm heap); chưa có dữ liệu process thật cho panel | [`procsrv.rs`](../../user/programs/procsrv.rs#L1-L17), [`uigw/src/lib.rs`](../../user/uigw/src/lib.rs#L402-L409), [`STATE.md`](../STATE.md#L17-L18) |
| App platform | `AppBackend` (in-process) đang phục vụ UI hệ thống: `DesktopBackend` trong guest; `Gateway::ingest` / `with_tree` dùng bởi host/backend | **Chưa có** app ngoài process riêng, manifest, subtree scoped, lifecycle, quota hay patch scoped; `Gateway::ingest` chỉ nhận `Event::Snapshot` (Upsert/Remove/Lease ⇒ lỗi); `with_tree` mở toàn cây cho tầng gọi; app vẫn in-process | [`gateway.rs`](../../lib/vifast-gateway-core/src/gateway.rs#L49-L57), [`gateway.rs`](../../lib/vifast-gateway-core/src/gateway.rs#L250-L297), [`D2-387`](../DECISIONS.md#L126-L129) |
| Bộ nhớ | Heap desktop 64 KiB dùng free-list thu hồi/tái dùng (`rt_freelist`, đã merge `8c0aae6f`/tinh chỉnh `ddc34c8d`), host test xanh; bump giữ cho ảnh khác; `heap_stats_detailed()` | **KT-862 đang REVIEW**: T2 toàn cục chưa xanh, nghi T-INFRA (`product-smp`/`product-all`), chưa DONE, không retry thêm theo `D2-07`; chưa có `PageSource` động/CNode quota/broker `mem.vidl`; `MAX_INIT_PAGES` chỉ là trần ảnh; CNode/`RAM_UNTYPED`/object table là nút thắt kế hoạch tạm cần kiểm chứng | [`QUEUE.md`](../QUEUE.md#L28), [`STATE.md`](../STATE.md#L17-L18), [journal KT-862](./kt862-allocator-freelist-20261219.md#L18-L58), [log T-INFRA](./kt862-t2-flake-20261219.log) |
| Kế hoạch bộ nhớ | Hướng `D2-391`: **A' free-list trước → B1 `PageSource` động qua `VSpace`/`Untyped.Retype`/`Frame.Map` cho `termsrv` → B2 broker `mem.vidl` cho app ngoài**; giữ `StaticPageSource` cho Mission; tiêu chí dừng 56 KiB thay bằng leak-slope + quota + object-table gate | Kế hoạch tạm `/tmp/vifast-kt862-tmp/plan.md` **tự ghi rõ chưa xác minh trên repo** (`plan.md:3`); các rủi ro CNode 64 ô, `RAM_UNTYPED` dùng chung, object slot, mâu thuẫn 79/84/96 trang (`plan.md:11-20`) phải được kiểm chứng/số đo ở KT-862/863 trước khi thiết kế B1/B2 (`plan.md:39-41`, `plan.md:124-136`) | [`D2-391`](../DECISIONS.md#L180-L199), [journal KT-862](./kt862-allocator-freelist-20261219.md#L8-L16), `/tmp/vifast-kt862-tmp/plan.md` (không đưa vào repo) |

### 1.5. Input/IME

| Mảng | Thật | Nháp / giới hạn | Nguồn |
|---|---|---|---|
| Native input | Driver virtio-input/keyboard/tablet thật trong guest; `TermIn` giữ Shift/Ctrl/Alt, sinh byte ASCII/escape, chuột SGR; UI key riêng | **ASCII-only**: `key_to_ascii` là bước bắt buộc; không có raw key event, keycode/modifier tách rời, focus/field kind; preedit/commit/replace chưa có | [`inputsrv/src/term.rs`](../../user/inputsrv/src/term.rs#L13-L17), [`inputsrv/src/term.rs`](../../user/inputsrv/src/term.rs#L318-L383), [`v0.1 plan`](./v0.1-ke-hoach-20261219.md#L58-L59) |
| Protocol UI | `Role::TextField` có sẵn trong enum; `Action::Focus`, `Action::Key { node, key: String }`, `SetValue`; `Envelope` không mang actor | `Action::Key` là **chuỗi**, không có keycode/modifier/phase; guest `DesktopBackend` trả `Ok("key")` (no-op); `Focus` được gateway ack cục bộ, không lưu state/không field kind, backend chỉ chọn file; không có event preedit/commit/replace; chưa có node `TextField` thật trong cây guest | [`msg.rs`](../../lib/vifast-ui-proto/src/msg.rs#L21-L35), [`msg.rs`](../../lib/vifast-ui-proto/src/msg.rs#L141-L168), [`gateway.rs`](../../lib/vifast-gateway-core/src/gateway.rs#L470-L493), [`uigw/src/lib.rs`](../../user/uigw/src/lib.rs#L579-L592) |
| Editor / TextField | Editor buffer native có `editor_insert_bytes`/backspace/save; Web renderer vẽ `Role::TextField` và gửi `SetValue` | Editor **không phải node/field** nên Web/Agent không thấy; chỉ append/backspace cuối buffer, không surrounding/cursor/selection; `TextField` trong cây generic chưa có nghĩa nghiệp vụ; chưa có IME | [`uigw/src/lib.rs`](../../user/uigw/src/lib.rs#L1085-L1193), [`app.js`](../../tools/vifast-uigw/web/app.js#L474-L480), [journal KT-860](./kt860-web-generic-20261219.md#L26-L33) |
| Web input | Form Web gửi lệnh dạng dòng qua `Invoke { name: "run", arg: Value::Text }`; renderer generic dispatch đúng node/version | Không phải raw key; **gui guest `DesktopBackend` không có handler `run`** (rơi `unknown action`) ⇒ Terminal Web qua guest-direct chưa chạy được lệnh; browser IME tự do trên `<input>` DOM không có hợp đồng với guest | [`app.js`](../../tools/vifast-uigw/web/app.js#L884-L900), [`uigw/src/lib.rs`](../../user/uigw/src/lib.rs#L474-L577), [`app.js`](../../tools/vifast-uigw/web/app.js#L850-L900) |
| Terminal input queue | `term.vidl` `put`/`get` là hợp đồng byte thật, `TermSrv` ring tĩnh; shell đọc byte; resize authority `termsrv` | Byte-level terminal vẫn cần giữ cho tương thích shell; raw key + IME **không được** nhét vào `term.vidl` bằng hack byte/escape; `inputsrv` hiện chuyển ASCII trước khi tới `TermIn`/UI, nên chưa có đường raw key tới IME | [`termsrv/src/lib.rs`](../../user/termsrv/src/lib.rs#L1-L39), [`v0.1 plan`](./v0.1-ke-hoach-20261219.md#L145-L161) |

### 1.6. Tin cậy / audit

| Mảng | Thật | Nháp / hở | Nguồn |
|---|---|---|---|
| Actor/scope/Confirm | Gateway là policy point: `Actor` do kết nối gán; `Remote` mặc định read-only; `Agent` scope hẹp + rate limit; destructive → `NeedsConfirmation`; **chỉ `Actor::Local`** duyệt Confirm (mã kiểm `!matches!(actor, Local) ⇒ Reject Forbidden`) | Actor lấy từ query `role/id` ở WS guest/relay; chưa bearer token/pairing/revoke; chưa RNG guest kiểm; hosted loopback có Local (dev) | [`policy.rs`](../../lib/vifast-gateway-core/src/policy.rs#L24-L114), [`gateway.rs`](../../lib/vifast-gateway-core/src/gateway.rs#L1006-L1019), [`ws_guest.rs`](../../user/uigw/src/ws_guest.rs#L479-L511) |
| Audit | Audit trong guest, bền qua `/audit.log` hash-chain SHA-256; rejections được audit; `FsSrvAuditStore` phát hiện tamper giữa chuỗi; audit không mở cho Files/Agent | Thiếu audit cho **Local save** (Editor ghi trực tiếp FS rồi trả về) và **resize accepted** (chủ ý bỏ audit để 0 cấp phát); chưa có head/checkpoint ngoài chống cắt đuôi; native terminal bytes/shell command không qua policy/audit; `Action::Focus` không audit (phi ghi) | [`uigw/src/lib.rs`](../../user/uigw/src/lib.rs#L1205-L1271), [`gateway.rs`](../../lib/vifast-gateway-core/src/gateway.rs#L639-L642), [`D2-375`](../DECISIONS.md#L75), [`D2-391`](../DECISIONS.md#L196-L199) |
| Pairing/token | Chưa có | `KT-864` (READY) thiết kế threat model; `KT-865` triển khai pairing Local + token/scope/revoke, bỏ `?role=`; `KT-866` một cổng policy + audit đầy đủ + head/verifier; `KT-867` TLS edge host + loopback guard | [`D2-387`](../DECISIONS.md#L130-L132), [`QUEUE.md`](../QUEUE.md#L30-L33) |

### 1.7. Trạng thái KT-860 / KT-862 (ghi đúng, không làm tròn)

- **KT-860 — DONE**: Web renderer semantic generic theo `Role`/action, bỏ hard-code tên panel; host tests `web_app`/`hub` passed (journal ghi); golden tree; giới hạn toolbar heuristic/`findPreviewLabel`/native renderer cũ còn ghi nợ. Nguồn: [`QUEUE.md`](../QUEUE.md#L26), [`D2-391`](../DECISIONS.md#L196-L199), [journal KT-860](./kt860-web-generic-20261219.md#L1-L33).
- **KT-862 — REVIEW (không phải DONE)**: free-list đã có code và đã merge (`8c0aae6f`, tinh chỉnh `ddc34c8d`); host test và các bước desktop QEMU liên quan xanh; nhưng **T2 toàn cục chưa xanh** ở hai lượt do `product-smp`/`product-all`, ghi `T-INFRA` kèm log, đã dùng lượt chạy lại để phân loại và **không retry thêm** theo `D2-07`; vì chưa T2 xanh nên giữ REVIEW, không tuyên bố DONE; `KT-863` vẫn BLOCKED; chưa có dynamic PageSource/CNode quota/broker; chưa đo leak-slope guest. Nguồn: [`QUEUE.md`](../QUEUE.md#L28), [`STATE.md`](../STATE.md#L16-L18), [journal KT-862](./kt862-allocator-freelist-20261219.md#L31-L58), [log T-INFRA](./kt862-t2-flake-20261219.log).
- **Hệ quả cho ADR này**: mọi kết luận về app nền/heap phải coi free-list là nền tạm đã merge nhưng **chưa chốt cổng**; không được xây tiếp `PageSource` động/broker như đã xong, và không được nới hằng số để né T2.

---

## 2. ADR — Kiến trúc nền v0.1

### 2.1. Mô hình & thuật ngữ (chuẩn hoá)

| Thuật ngữ | Nghĩa trong v0.1 | Ghi chú |
|---|---|---|
| **Seat (Local seat)** | Chỗ ngồi vật lý của một người: native UI + console cục bộ của guest (QEMU host) | Nơi duy nhất duyệt pairing và Confirm; chi tiết thành phần do KT-855 chốt lần cuối |
| **Service** | Đơn vị logic cung cấp endpoint/chức năng (vd. `termsrv`, `fssrv`, `netsrv`, gateway logic, IME logic) | Có thể nằm trong một process; "service" không đồng nghĩa "process mới" |
| **Process** | Đơn vị cô lập của kernel (TCB/VSpace); chạy code U-mode | App ngoài = process riêng; system code có thể in-process |
| **System app** | UI/chức năng hệ thống chạy trong process thẩm quyền tin cậy (hiện `DesktopBackend`), `AppBackend` in-process | Chỉ code hệ thống; không nhận app code ngoài |
| **App ngoài (external app)** | Ưng dụng chạy process riêng, sở hữu subtree con cấp bởi gateway; giao tiếp qua app bridge | Mục tiêu M3; tối thiểu một app ngoài; không chạy callback trong gateway |
| **Authority** | Guest owner của cây semantic/`seq`/lease/policy/Confirm/audit/input state | Web/Native/Agent là client; host không phải authority ở đường sản phẩm |
| **Field kind** | Loại ô nhập gắn với một focus target: `Terminal`, `Text`, `Password`, `Url`, `Number`, `Editor`, `None` | Do gateway/tree quyết, client không tự khai; Password/Url/Number không compose |

### 2.2. ADR-877-01 — Một authority duy nhất trong guest; renderer là client

**Luồng v0.1 (tóm tắt)**

- **Host**: launcher phục vụ file tĩnh + cấu hình endpoint (WS URL guest, sau này token); **không** gateway state, **không** route `/ws`, **không** serial/console; TLS edge (KT-867) vẫn chỉ là proxy, không quyết policy.
- **Guest authority** (`termsrv_desktop.elf`): `GuestDesktop` + `Gateway/Policy/Confirm/Audit` + IME/input + `DesktopBackend` + native renderer; terminal authority trong process, FS/audit qua `fssrv`/`fs.vidl`, mạng qua `socket.vidl`/`netsrv`.
- **Client**: Web/Remote/Agent → WS `/ws` của guest qua hostfwd (loopback); Native → Local in-process, đọc thẳng cây và gửi action Local.
- **App ngoài** (KT-872): process riêng → app bridge gửi patch scoped vào gateway (tối thiểu một app; hiển thị Native của app là hạng mục phải mở rộng renderer — xem §2.4 mục 8).

**Quyết định (v0.1)**
- Guest giữ **một** cây semantic (`TreeStore`) + `seq` + event log + writer lease + policy/Confirm/audit + input/IME state cho mọi client: Native Local, Web Remote/Agent, Agent CLI/WS.
- Native renderer **đọc thẳng** cây và là `Actor::Local` (trong process) khi ở Local seat; Web và Agent chỉ nối WS tới guest, nhận Snapshot/Delta, gửi `Envelope` không mang actor; actor do guest gán theo kết nối/token.
- Web/Native **không** giữ state nghiệp vụ. Web chỉ giữ state trình bày tạm thời (DOM, bản nháp `TextField` cho tới khi gửi action); Native chỉ giữ focus/selection/Confirm hiển thị; mọi state nghiệp vụ về app/FS/gateway.
- Mọi thay đổi ghi phải qua một cổng policy/audit trong guest; host không được làm policy point.

**Căn cứ**: `D2-387` §3 ("gateway gọn… state nghiệp vụ thuộc app; gateway giữ TreeStore, seq, lease, policy, confirm, audit") [`DECISIONS.md`](../DECISIONS.md#L126-L129); kế hoạch §4.2 (`State nghiệp vụ thuộc app; gateway giữ …`) [`v0.1 plan`](./v0.1-ke-hoach-20261219.md#L118-L123); kiến trúc gateway (§1–§3) [`kien-truc-headless-ui-gateway.md`](./kien-truc-headless-ui-gateway.md#L14-L17); policy actor Local/gateway hiện có [`policy.rs`](../../lib/vifast-gateway-core/src/policy.rs#L252-L304), [`gateway.rs`](../../lib/vifast-gateway-core/src/gateway.rs#L1006-L1019).

### 2.3. ADR-877-02 — Service/app/process: cái gì in-process, cái gì process riêng

**Quyết định (v0.1)**
- **Giữ nguyên process thẩm quyền hiện có** cho hệ thống: gateway logic (`vifast-gateway-core` + `user/uigw`), hệ thống UI (`DesktopBackend`), terminal authority (`termsrv`), input/IME logic chạy như **module/service logic** trong process `termsrv_desktop.elf` (không thêm process mới, không thêm syscall; kernel chỉ mở `DM-18`). Không tách `imesrv`/`gatewaysrv` riêng trong v0.1 nếu chưa có nhu cầu đo được + quyết định; việc tách module `user/uigw` thuộc `KT-863`.
- **App ngoài (M3) chạy process riêng**: một app ngoài = một process U-mode (do `procsrv`/shell khởi động theo cơ chế hiện có), giao tiếp với gateway qua bridge; **không** chạy code app ngoài trong process gateway và không cấp cho nó callback/`AppBackend` in-process.
- **System app** vẫn được dùng `AppBackend` in-process vì là code hệ thống tin cậy; khi một leaf được chuyển sang SDK/app ngoài (KT-873), nó phải theo cùng hợp đồng scope/quota/lifecycle như app ngoài.
- **Không đưa app/IME/UI protocol vào kernel**: giữ nguyên nguyên tắc kernel chỉ thấy IPC; không thêm syscall/ABI cho app/input v0.1 ngoài `DM-18` đã duyệt (`RecvTimeout`/`WaitTimeout`).
- **Giới hạn tài nguyên**: tối thiểu một app ngoài trong v0.1; nếu page/proc/heap không đủ thì ghi nợ/giới hạn rõ (1 app ngoài) và **không nới hằng** (`MAX_PROCS`, `MAX_INIT_PAGES`, heap, object store) khi chưa có số đo; xem kế hoạch §4.1 [`v0.1 plan`](./v0.1-ke-hoach-20261219.md#L107-L114).

**Hệ quả / việc kế**: KT-869 phải mô tả manifest/lifecycle/quota/bridge; KT-872 chứng minh app chết không kéo gateway; KT-863 lo bộ nhớ cho use dài; không mở dịch vụ mới nếu không có số đo + DM/duyệt.

### 2.4. ADR-877-03 — Phạm vi (scope) của app

**Quyết định (v0.1)**
1. **Subtree sở hữu**: mỗi app ngoài được gateway cấp **một** subtree gốc (một node thuộc `Role::Window` hoặc root do manifest khai) gắn vào cây; `NodeId` do gateway cấp, không tái dùng; app chỉ được gửi `Upsert`/`Remove` (patch) bên trong subtree của mình, kèm `expected_version`/quota.
2. **Cấm ngoài scope**: app không được: gửi `Snapshot`; sửa root/System/Confirm/dialog/audit/app khác; đổi parent/re-parent ra ngoài; gửi `Session`/`RequestWrite`/`Confirm`/`ReleaseWrite`; tự khai `Actor`/scope; tự cấp quyền; đọc field/password của app khác.
3. **Manifest**: app khai báo định danh, entry, role/action được phép, field/input capability, quota (số node, byte, tần suất); launcher/gateway kiểm trước khi mount subtree; manifest là dữ liệu không tin cậy, không mở rộng scope hệ thống. Chi tiết schema thuộc KT-869.
4. **Lifecycle**: `launch → register/mount → patch* → exit/crash/timeout`; khi app chết hoặc bị thu hồi: gateway **tự gỡ subtree** và giải phóng node/lease/focus/preedit liên quan, **không** treo/panic và không kéo client khác; app không thể giữ node "mồ côi"; restart tạo subtree mới, không hồi sinh node cũ.
5. **Quota fail-closed**: vượt quota (node/byte/patch rate) ⇒ từ chối có mã tên, **không** áp một phần thay đổi; gateway/authority vẫn sống; app có thể bị supervisor dừng. Không dùng `with_tree()` hay API nội bộ cho app ngoài; chỉ API patch có scope (sẽ mở ở KT-870).
6. **Quyền hệ thống của app**: app chỉ nhận capability cần thiết cho bridge/gateway (và bộ nhớ của chính nó); **không** nhận input device/FS/GPU/console/Local; thao tác FS/việc nhạy cảm phải qua action/policy/audit của gateway (threat model cross-app ở KT-869). Không cấp `Frame.GetAddress`/quyền DMA cho app UI.
7. **Vận chuyển**: ưu tiên **user-space UI/app-bridge protocol** (mở rộng `vifast-ui-proto`/codec trong user-space) trên endpoint TCP/WS hoặc IPC hiện có; **không** tự tạo `.vidl` mới trong v0.1. Nếu KT-869 thấy cần `.vidl` mới (vd. broker `mem.vidl`), phải trình `APPROVED` trong `QUEUE.md` trước khi sửa `spec/` (`D2-04`/`D2-22`, `AGENTS.md` §4.1).
8. **Hiển thị**: app subtree phải hiện được trên **Web, Native, Agent** (cùng cây). Web đã generic (KT-860); **Native hiện chỉ vẽ 3 `Window` đầu** ⇒ trước khi KT-872 tuyên bố "hiện Native", phải có thiết kế/mở rộng native renderer (hoặc Agent 0 quyết phạm vi Native là nợ có tên). Xem rủi ro §6.2.

**Căn cứ**: `D2-387` §3 và §4.1; `KT-869`/`KT-870`/`KT-872` DoD trong [`QUEUE.md`](../QUEUE.md#L35-L38); `Gateway::ingest` hiện chỉ Snapshot [`gateway.rs`](../../lib/vifast-gateway-core/src/gateway.rs#L250-L279); native 3 panel [`render.rs`](../../user/gpusrv/src/render.rs#L50-L58), [`render.rs`](../../user/gpusrv/src/render.rs#L1134-L1168).

### 2.5. ADR-877-04 — Ranh giới Web↔Native & đường sản phẩm guest-direct

**Quyết định (v0.1)**
1. **Ảnh tham chiếu duy nhất**: `product-desktop` (Local native + Web guest-direct + Agent); KT-855 chốt lần cuối; **không duy trì hai đường sản phẩm** (`D2-387` §2). `ui os` + host hub/serial và `ui desktop` + `hub --desktop-relay` chỉ là **dev/legacy**.
2. **Web trực tiếp tới guest**: trình duyệt nối `ws://127.0.0.1:<hostfwd>/ws...` (guest `ws_guest`, cổng guest 8080 qua SLIRP hostfwd trong harness hiện tại); guest là authority; host launcher **chỉ phục vụ file tĩnh** (HTML/JS/proto) và cấu hình endpoint; host **không** mở `/ws`, không giữ cây/lease/snapshot, không nối serial/console, không parse `# shell:`, không chạy `hub`/relay/workspace.
3. **Cấu hình endpoint**: vì host tĩnh khác origin/cổng với guest WS, `app.js` **không** được giả định `location.host` là guest (hiện nó dùng `ws://${location.host}/ws?role=...` [`app.js`](../../tools/vifast-uigw/web/app.js#L737-L755)); launcher phải truyền WS URL guest (và sau này token) cho trang qua cấu hình do người dùng/launcher đặt, vẫn loopback. Việc tải token/pairing thuộc KT-865.
4. **Native**: native UI là renderer của cùng cây, giữ quyền Local; nhận cập nhật cây trực tiếp (0 clone) và gửi action Local; không nhận state từ host. Confirm chỉ Local native/console.
5. **Web không Local**: Web/Remote/Agent không bao giờ được actor Local; `ws_guest` từ chối `role=local` (đã có), `server.rs::parse_actor` hosted loopback Local là dev-only và phải bị cấm ở sản phẩm.
6. **Một cây cho ba mặt**: Web/Native/Agent thấy cùng cây/`seq`; khác biệt chỉ là actor/policy/quyền và cách render; style/pixel không vào protocol. Web generic đã có; Native phải theo kịp cho app subtree (xem ADR-877-03 mục 8).
7. **Loopback mặc định**: Web/WS chỉ bind/forward loopback; không mở non-loopback khi chưa có TLS edge + token (KT-867); TLS trong guest ngoài v0.1. Host static không phải ranh giới an ninh; guest thực thi token/policy.
8. **Dev bridge chỉ ở dev/test**: `hub`, `hub --desktop-relay`, `hub --serial`, `serve`, `bridge`, `render` của `vifast-uigw` và script `ui os`/`ui desktop`/`ui live` chỉ là công cụ phát triển, không nằm trong đường sản phẩm/đóng gói; KT-881 kiểm.

**Căn cứ**: [`D2-387`](../DECISIONS.md#L122-L125); `D2-390` §2 [`DECISIONS.md`](../DECISIONS.md#L163-L165); kế hoạch §3.8, §4.3, §5 M1 [`v0.1 plan`](./v0.1-ke-hoach-20261219.md#L97-L98), [`v0.1 plan`](./v0.1-ke-hoach-20261219.md#L133-L134), [`v0.1 plan`](./v0.1-ke-hoach-20261219.md#L191-L208); `D2-380` (hosted loopback = Local chỉ dev) [`DECISIONS.md`](../DECISIONS.md#L101); guest WS [`ws_guest.rs`](../../user/uigw/src/ws_guest.rs#L13-L26); host static/nháp hiện tại [`desktop_relay_cli.rs`](../../tools/vifast-uigw/src/desktop_relay_cli.rs#L28-L30), [`desktop_relay_cli.rs`](../../tools/vifast-uigw/src/desktop_relay_cli.rs#L450-L505).

### 2.6. ADR-877-05 — Local seat

**Quyết định (v0.1)**
- **Định nghĩa**: Local seat là chỗ ngồi cục bộ của người vận hành trên máy guest (native UI qua bàn phím/màn hình; console cục bộ của guest khi có) — **không** phải bất kỳ kết nối mạng nào. Chỉ Local seat mới: (a) được sinh `Actor::Local`; (b) duyệt pairing/token; (c) duyệt/từ chối `Confirm` của hành động phá huỷ; (d) có quyền tạo/thu hồi scope. Chi tiết thành phần Local seat (native-only hay gồm serial console) do **KT-855** chốt; ADR này ràng buộc bất biến "không Local qua mạng".
- **Hiện trạng**: native Local in-process `gw.connect(Actor::Local)`; Confirm chỉ Local (`gateway.rs:1006-1019`); guest WS từ chối `role=local`; hosted `parse_actor` loopback nhận Local là dev mocking (D2-380) — **cấm** trên đường sản phẩm; `ui os`/hub dùng đường này.
- **Local vẫn phải qua policy/audit**: Local được Allow policy nhưng **không** miễn audit cho hành động ghi semantic; Local save/resize accepted phải audit (KT-866); hiển thị/Local session không được giả mạo từ Web.
- **Khi vắng Local seat**: không có pairing/Confirm thay thế từ xa; Remote/Agent không được tự duyệt (policy hiện đã cấm); Confirm chờ/timeout fail-closed.

**Căn cứ**: [`D2-387`](../DECISIONS.md#L124-L132); [`policy.rs`](../../lib/vifast-gateway-core/src/policy.rs#L252-L255); [`gateway.rs`](../../lib/vifast-gateway-core/src/gateway.rs#L1006-L1019); [`server.rs`](../../tools/vifast-uigw/src/server.rs#L1000-L1018); [`ws_guest.rs`](../../user/uigw/src/ws_guest.rs#L479-L511); [`D2-380`](../DECISIONS.md#L101); [`QUEUE.md`](../QUEUE.md#L21) (KT-855 chốt Local seat).

### 2.7. ADR-877-06 — Quyền/scope/audit (một cổng policy, actor từ token)

**Quyết định (v0.1)**
1. **Actor từ danh tính kết nối/token**: Bearer token do Local seat cấp qua pairing; guest lưu hash/token/actor/scope/hạn/thu hồi; WS handshake kiểm token. **Bỏ `?role=`/`id=` khỏi đường sản phẩm** (KT-865); không nhận actor từ query/Envelope/URL. Token giả/hết hạn/thu hồi bị từ chối; RNG guest phải được kiểm. (KT-864/865)
2. **Ma trận quyền mặc định** (giữ tinh thần policy hiện có, sẽ chi tiết ở KT-864):
   - `Local`: toàn bộ hành động semantic + Confirm + pairing; vẫn audit hành động ghi.
   - `Remote(id)`: read-only mặc định; chỉ ghi khi scope được cấp; không Confirm; rate limit.
   - `Agent(id)`: scope hẹp (terminal run, List create/mkdir/up, ListItem open/delete…, destructive cần Local xác nhận), rate limit.
   - `App(id)`: chỉ patch subtree + field/input trong scope manifest; không Session/Confirm/lease; không phải actor Local.
3. **Một cổng policy cho mọi hành động ghi semantic**: `Invoke` (kể cả terminal `run`), `SetValue`, `Key`/raw-key commit làm đổi text, `Resize`, Editor save, app patch, Local actions. Mọi quyết định (Allow/Deny/NeedsConfirm/Pending/Confirmed/Rejected) phải có audit. Hiện có các **lỗ hổng phải đóng ở KT-866**:
   - Local Editor save ghi thẳng FS, trả `saved` mà không audit (mã `editor_save` [`uigw/src/lib.rs`](../../user/uigw/src/lib.rs#L1205-L1271));
   - `Resize` accepted chủ ý không audit (chỉ từ chối được audit) [`gateway.rs`](../../lib/vifast-gateway-core/src/gateway.rs#L639-L642); `D2-387` yêu cầu audit cả accepted ⇒ KT-866 phải thiết kế lại đường nóng 0-cấp-phát mà vẫn audit;
   - Terminal native nhận raw bytes rồi `srv.push_input` thẳng shell [`termsrv_qemu.rs`](../../user/programs/termsrv_qemu.rs#L2299-L2345), không qua policy/audit; Web `run` đi gateway nhưng guest backend **không có** nhánh `run` ([`uigw/src/lib.rs`](../../user/uigw/src/lib.rs#L474-L577) ⇒ `unknown action`); cần định nghĩa ở KT-864/866: đâu là action ghi semantic của Terminal (command execution) và cách audit không ghi phím thô.
   - Local native Confirm/lease đã có audit cho Lease/Confirm; kiểm lại cùng cổng.
4. **Audit bất biến + chống cắt đuôi**: giữ hash-chain SHA-256 và tương thích hiện có; thêm head/checkpoint ngoài + verifier phát hiện truncate tail (KT-866); audit không mở cho Files/Agent/app; lỗi ghi audit ⇒ action không được coi là thành công (hoặc fail-closed theo thiết kế KT-866).
5. **Không ghi nội dung nhạy cảm vào audit/log**: không ghi chuỗi phím thô, preedit, nội dung commit/password. Audit chỉ ghi loại action, actor, node/field kind (nếu cần), outcome, ticket; password không echo/preedit/commit log; IME toggle không audit nếu không đổi dữ liệu.
6. **TLS/loopback**: TLS chỉ ở edge proxy host cho dev preview (KT-867); guest vẫn enforce token/policy; không bind non-loopback khi chưa TLS+token; TLS trong guest ngoài v0.1.
7. **Host là dữ liệu không tin cậy**: host static/TLS edge không được quyết policy; mọi quyền/audit do guest.

**Căn cứ**: kế hoạch §4.3 [`v0.1 plan`](./v0.1-ke-hoach-20261219.md#L125-L136), §4.2 [`v0.1 plan`](./v0.1-ke-hoach-20261219.md#L123); `D2-387` §4 [`DECISIONS.md`](../DECISIONS.md#L130-L132); policy [`policy.rs`](../../lib/vifast-gateway-core/src/policy.rs#L24-L114); hiện trạng audit/editor [`uigw/src/lib.rs`](../../user/uigw/src/lib.rs#L1205-L1271); `Resize` [`gateway.rs`](../../lib/vifast-gateway-core/src/gateway.rs#L639-L642); [`QUEUE.md`](../QUEUE.md#L30-L33).

### 2.8. ADR-877-10 — Phạm vi v0.1 và phần ngoài (chốt biên)

| Thuộc v0.1 | Ngoài v0.1 (không làm/không kéo vào) |
|---|---|
| `product-desktop` là ảnh tham chiếu; guest authority; Web guest-direct; host chỉ static | Hai đường sản phẩm song song; host hub/relay/console-parse làm đường chính; `ui os` thay thế `product-desktop` |
| Một app ngoài tối thiểu (process riêng, SDK Rust Elm-style, subtree scoped, manifest/lifecycle/quota); `KT-872` | Nhiều app ngoài khi chưa đo được trang/proc/heap; app ngoài không qua SDK; `AppBackend` in-process cho app ngoài |
| `Gateway::ingest`/patch scoped cho app (KT-870); bridge user-space hoặc `.vidl` có `APPROVED` | Broker `mem.vidl`/B2 khi chưa đo/duyệt; bất kỳ `.vidl` mới nào chưa `APPROVED`; syscall/ABI mới ngoài `DM-18` |
| Pairing Local + bearer token + actor từ token + scope/thu hồi (KT-865); bỏ `?role=` | Multiuser/installer/OTA; mobile native; TLS trong guest; publishing Web công khai khi chưa TLS edge |
| Một cổng policy + audit đầy đủ (kể cả Local save/resize accepted, app patch) + head/checkpoint ngoài + verifier (KT-866) | Audit dựa vào host; bỏ audit để tối ưu heap mà không có thiết kế tương đương; log nội dung password/keystrokes |
| Input raw key + field kind/focus + IME guest cho Telex/VNI tối thiểu (bật/tắt, preedit/commit, sửa từ trong engine, Password/URL/Number không compose; Terminal/Editor/native TextField; Web boundary) | Full engine std/`vfk-ffi`, macro/gợi ý/bảng mã legacy/candidate window/IME mobile/charset/emoji/serde trong guest; fork lệch ViFastKey; IME trong kernel |
| `KT-877` ADR + `KT-878` spike `vfk-core`+`vi-syllable` `no_std` + conformance/license; `KT-879` protocol host-test; `KT-880` tích hợp/QEMU | Sửa upstream ViFastKey không đồng bộ; thêm dependency sản phẩm trước KT-878; IME cho app ngoài nếu KT-870 chưa có TextField (khi đó ghi nợ rõ theo kế hoạch §4.4) |
| Cổng kiến trúc `KT-881`: cấm demo/fixture/host relay/console-parse trên đường sản phẩm; test/checker; báo cáo ngoại lệ | Dọn hết nợ UI/chức năng ngoài phạm vi kiến trúc (style/pixel, candidate, nhiều cửa sổ ngoài app mẫu) |
| Kernel chỉ `DM-18`; `KT-855` baseline/ảnh/Local seat; `KT-856`..`KT-858` timeout/idle | Thay đổi kernel khác khi chưa có Demand Ticket + test đỏ-trước + duyệt riêng; nới `MAX_INIT_PAGES`/`MAX_PROCS`/heap để né giới hạn |
| Rust-first; ViScript ngoài v0.1 (`D2-388`); SDK Elm-style trong Rust | ViScript runtime trong guest; compiler/VM mới; ViScript Go/No-Go (`KT-876`) chưa đến |

**Căn cứ**: [`D2-387` §2](../DECISIONS.md#L122-L125), [`D2-388`](../DECISIONS.md#L140-L147), [`D2-390`](../DECISIONS.md#L160-L178); kế hoạch §0, §3, §4.1–§4.5, §5, §6.3 [`v0.1 plan`](./v0.1-ke-hoach-20261219.md#L20-L35), [`v0.1 plan`](./v0.1-ke-hoach-20261219.md#L86-L100), [`v0.1 plan`](./v0.1-ke-hoach-20261219.md#L138-L175), [`v0.1 plan`](./v0.1-ke-hoach-20261219.md#L310-L316).

---

## 3. ADR + hợp đồng input / IME

### 3.1. Nút thắt hiện tại (tóm tắt có dẫn chứng)

- Bàn phím native bị ép sang **byte ASCII** ngay trong `TermIn` (`key_to_ascii`), trước mọi tầng UI/IME; phím UI suy từ chuỗi escape byte (`\t`, `\x1b[A`, `\x1b c`, …) [`inputsrv/src/term.rs`](../../user/inputsrv/src/term.rs#L13-L17), [`inputsrv/src/term.rs`](../../user/inputsrv/src/term.rs#L318-L383), [`render.rs`](../../user/gpusrv/src/render.rs#L730-L773).
- Protocol UI chỉ có `Action::Key { node, key: String }` (chuỗi), `Action::Focus` không lưu state; guest backend bỏ qua `Key` và chỉ select file cho `Focus` [`msg.rs`](../../lib/vifast-ui-proto/src/msg.rs#L141-L168), [`gateway.rs`](../../lib/vifast-gateway-core/src/gateway.rs#L470-L493), [`uigw/src/lib.rs`](../../user/uigw/src/lib.rs#L579-L592). Không có keycode/modifier/phase, preedit/commit/replace, surrounding/cursor, field kind.
- Web terminal gửi lệnh theo dòng (`run`) qua form; guest `DesktopBackend` **không có** `run` handler; Web không gửi phím thô; browser dùng `<input>` DOM nên IME trình duyệt sẽ compose nếu làm theo đường DOM thông thường [`app.js`](../../tools/vifast-uigw/web/app.js#L884-L900), [`uigw/src/lib.rs`](../../user/uigw/src/lib.rs#L474-L577).
- Editor là buffer native ngoài cây, chỉ append/backspace cuối, 512 B, không con trỏ/selection [`uigw/src/lib.rs`](../../user/uigw/src/lib.rs#L45-L52), [`uigw/src/lib.rs`](../../user/uigw/src/lib.rs#L1085-L1193); chưa thể cung cấp surrounding/cursor/replace tổng quát.
- Chưa có ViFastKey tích hợp; kế hoạch chốt đường no_std tối thiểu (`D2-390`) [`v0.1 plan`](./v0.1-ke-hoach-20261219.md#L138-L163).

### 3.2. ADR-877-07 — Nguyên tắc input & chủ sở hữu composition

**Quyết định**
1. **Raw key trước, text sau**: mọi nguồn phím (native virtio-input, Web, app) tạo sự kiện `RawKey` có cấu trúc; **không** chuyển ASCII trước khi quyết định có IME hay không. Chuyển byte ASCII/escape chỉ còn là **đầu ra** của nhánh không-compose hoặc của engine sau commit.
2. **Guest sở hữu IME**: IME state (Telex/VNI, bật/tắt, preedit, sửa từ trong vùng engine) nằm trong guest, dùng chung cho Native, Terminal, Editor, native TextField, app TextField (nếu KT-870 có) và Web khi render các ô trong cây.
3. **Web không compose trên ô trong cây**: với mọi focus target là node của cây (`Terminal`, `Editor`, `TextField`…), Web renderer **không dùng `<input>` compose của trình duyệt**; nó bắt `keydown`/`keyup` thô (chặn hành vi mặc định), gửi `RawKey` tới guest và hiển thị preedit/commit/replace do guest phát. Chỉ **chrome trình duyệt ngoài cây** (vd. form cấu hình/kết nối do browser tự vẽ, không phải node semantic) mới để trình duyệt compose; giá trị chrome không tự động vào cây trừ khi người dùng gửi một action/commit tường minh.
4. **Một chủ sở hữu compose cho mỗi ô**: quyết bởi **field kind** + surface:
   - `Terminal`, `Editor`, `Text` (kể cả native TextField/app TextField trong cây): **guest IME** sở hữu compose trên cả Native và Web.
   - `Password`, `Url`, `Number`: **không compose** (IME bỏ qua); raw key đi thẳng (hoặc chuyển ký tự theo layout) tới field; Web cũng không compose cho các field kind này.
   - Chrome ngoài cây: browser sở hữu compose; không trộn với IME guest.
5. **Không ghi phím/mật khẩu**: raw key/preedit/commit/password không được ghi log/audit/trace nội dung; chỉ ghi thống kê/loại sự kiện nếu cần điều tra (không ghi ký tự). Password không hiển thị preedit, không echo, không audit nội dung.
6. **Không làm đói terminal**: hàng đợi raw key/IME có biên, backpressure/count rõ; không block vô hạn luồng terminal/IPC; key không bị mất im lặng (tràn ⇒ đếm + lỗi có tên; test bắt buộc). Đây là ca cụ thể của "queued input không làm đói terminal" (kế hoạch §4.4).
7. **Đã cân nhắc phương án browser-owned composition** (trình duyệt compose rồi gửi commit cuối qua action/cây, như ghi chú kế hoạch §4.4): v0.1 **không chọn** cho ô trong cây vì IME Native/Web sẽ lệch nhau, dễ compose hai lần (browser + guest), text dở nằm ngoài guest authority, khó bảo đảm Password/không-ghi-phím. Browser chỉ compose chrome ngoài cây; **[CẦN XÁC NHẬN]** cùng ADR nếu Agent 0 muốn khác.

**Căn cứ**: kế hoạch §4.4 [`v0.1 plan`](./v0.1-ke-hoach-20261219.md#L149-L157), đặc biệt yêu cầu chốt chủ sở hữu composition Web/Native [`v0.1 plan`](./v0.1-ke-hoach-20261219.md#L151-L153); `D2-390` §3 [`DECISIONS.md`](../DECISIONS.md#L166-L170); hiện trạng ASCII [`inputsrv/src/term.rs`](../../user/inputsrv/src/term.rs#L13-L17).

### 3.3. ADR-877-08 — Hợp đồng logic (đủ để KT-879 thiết kế wire/host test)

**A. Kiểu dữ liệu logic (v0.1; chi tiết wire ở KT-879)**

| Kiểu/trường | Ngữ nghĩa | Ràng buộc |
|---|---|---|
| `KeyCode` | Mã phím ổn định theo bảng mã Linux input event codes (cùng nguồn với virtio-input/`vifast-virtio::input`); Web map `KeyboardEvent.code` → cùng mã; mã lạ giữ đúng hoặc bị từ chối có đếm, **không đoán** | Không dùng chuỗi như `Action::Key.key`; không dùng vị trí layout làm định danh |
| `Modifiers` | Bit Shift/Ctrl/Alt/Meta (AltGr nếu cần) | Trạng thái do sự kiện press/release cập nhật, không do client tự xưng cho actor |
| `KeyPhase` | `Press`, `Repeat`, `Release` (hoặc press + repeat + release tối thiểu) | Thứ tự trong một input session; release không sinh text; modifier release phải đi qua |
| `focus` / `InputSessionId` | Mục tiêu nhập + phiên nhập của client; tập trung vào field đang có text focus | Gateway xác định node; node bị xoá/không tồn tại ⇒ xoá focus/preedit; UI control focus (Tab/panel) có thể cục bộ ở client |
| `FieldKind` | `Terminal`, `Editor`, `Text`, `Password`, `Url`, `Number`, `None` | **Gateway/tree quyết** từ metadata node; client chỉ đọc; `Password/Url/Number` không compose; `None` không nhận text |
| `RawKey` (client → guest) | `key_code`, `modifiers`, `phase`, `repeat`, `focus/session` (nếu có) | Không có trường `actor`; actor gán ở kết nối/token; không bị ép ASCII trước IME |
| `Focus` (client → guest / guest xác nhận) | Đặt/vô hiệu text focus theo node; trả `FieldKind` + `input_session` | Không được đổi quyền/actor; Focus là phi ghi (không audit), nhưng đổi field kind ảnh hưởng IME |
| `Preedit` (guest → renderer) | `{ session, text, cursor/selection, mode }`; chỉ hiển thị tạm | Không ghi vào cây/`Value`, không audit, không lưu bền; xoá khi commit/cancel/mất focus |
| `Commit` (IME/guest → target) | Chèn text đã chốt tại con trỏ của field; đơn trị, atomic; xoá preedit | Chỉ field compose nhận; Password không nhận preedit/không echo; audit chỉ loại action, không nội dung |
| `Replace` (IME/guest → target) | Thay một khoảng xác định trong field bằng text mới (sửa từ đang gõ) | Khoảng do target/IME session xác định; kiểm biên, không underflow/sai UTF-8; atomic; không double-commit |
| `Surrounding/Cursor` (target → IME) | Cửa sổ ký tự quanh con trỏ + vị trí con trỏ/selection giới hạn | Chỉ field compose; Password/Url/Number trả rỗng; dữ liệu tạm, không lưu log; Editor v0.1 có thể giới hạn ở cuối buffer (nợ) |
| `ToggleIme` | Bật/tắt Telex/VNI theo field/phiên | Không đổi dữ liệu, không audit; trạng thái thuộc guest; nếu tắt, RawKey đi nhánh không-compose |

**B. Thứ tự & bất biến**
1. `RawKey` → (modifier/navigation/control?) → nếu field compose: IME engine → `Preedit`/`Commit`/`Replace`; nếu không compose: chuyển ký tự/byte trực tiếp; **mọi phím đi qua đúng một lần**, không mất, không nhân đôi.
2. Nhánh Control/Alt/Meta/navigation/escape (`Ctrl-C`, mũi tên, Tab, Esc, Alt+…) **không đi qua compose**; giữ nguyên để shell/UI/native xử lý như hiện tại (Ctrl-C=0x03, …), tránh làm hỏng terminal.
3. Focus đổi/node bị xoá/app chết ⇒ **huỷ preedit** và không được commit phần dở; commit đến sau khi focus mất bị từ chối hoặc bỏ có đếm.
4. `Preedit` không bao giờ làm tăng `seq` của cây/không phát `Upsert`; `Commit`/`Replace` chỉ phát đúng một mutation nguyên tử (hoặc đường fast-path tương đương) và audit theo loại action.
5. `expected_version`/idempotency của action mang commit vẫn do gateway áp; gửi lại cùng action id không được chèn hai lần.
6. Password: field kind `Password` ⇒ không gọi engine, không preedit, không echo; renderer che; audit/log không chứa text/độ dài nếu không cần.
7. Một input session không được nhận key của session khác; nhiều client (Native Local + Web Remote/Agent) có IME state riêng; writer lease vẫn áp cho commit làm đổi dữ liệu (Native Local có thể preempt theo policy hiện có).
8. Key không mất: hàng đợi có biên + đếm; khi tràn không ghi đè mờ; test burst/ordering/overflow.

**C. Phạm vi v0.1**
- Terminal + Editor + native TextField; app TextField nếu KT-870/869 có (nếu không: ghi nợ rõ trong KT-869/KT-880 theo kế hoạch §4.4); Telex/VNI tối thiểu, bật/tắt, preedit/commit, sửa từ trong phạm vi engine.
- Không candidate window/macro/gợi ý/charset/emoji/IME mobile.
- Editor v0.1 chỉ cuối buffer/không selection tổng quát ⇒ hợp đồng `Surrounding/Replace` hỗ trợ tối thiểu vùng cuối + sửa từ đang gõ; ghi rõ giới hạn; KT-873 mở rộng Editor ≥4 KiB.

**D. Hình thức protocol (đề xuất cho KT-879)**
- Đặt kiểu raw-key/IME trong **user-space** (`lib/vifast-ui-proto` + `lib/vifast-gateway-core`, hoặc module input user-space dùng chung), tăng version/golden khi đổi wire; **không** tái dùng `Action::Key { key: String }` cho raw key; giữ `Action::Key` cũ (nếu còn) như legacy/không dùng trên đường sản phẩm; thêm action/event mới có kiểu, không nhồi JSON/chuỗi escape.
- **Không sửa `spec/` trong KT-877**; nếu KT-879 chọn đưa protocol qua `.vidl` (vd. service input/term mới) hoặc sửa `term.vidl`, phải có test đỏ-trước + dòng `APPROVED` trong `QUEUE.md` trước khi sửa (`D2-04`/`D2-22`, `AGENTS.md` §4.1). Đề xuất của ADR: giữ `term.vidl` là hợp đồng byte của terminal/shell và đặt raw-key/IME ở user-space UI protocol; **không** hack raw key vào `term.vidl`. **[CẦN XÁC NHẬN]** Agent 0/KT-879 chốt cách này.
- Nếu wire đổi: cập nhật golden vector, test decode/roundtrip, codec kiểm biên trước cấp phát như UI protocol hiện có; không đổi `spec/abi.toml`.

**Căn cứ**: [`D2-390` §3](../DECISIONS.md#L160-L178); kế hoạch §4.4 [`v0.1 plan`](./v0.1-ke-hoach-20261219.md#L138-L163); `D2-04`/`D2-22` [`AGENTS.md`](../../AGENTS.md#L32-L34), [`DECISIONS.md`](../DECISIONS.md#L25); hiện trạng protocol [`msg.rs`](../../lib/vifast-ui-proto/src/msg.rs#L141-L168), [`D2-387` §3](../DECISIONS.md#L126-L129).

### 3.4. ADR-877-09 — Đường ViFastKey `no_std` (chốt theo `D2-390`)

**Quyết định**
- **Chỉ dùng** `vfk-core` + `vi-syllable` bản `no_std + alloc` (hoặc bản trích tương đương đã được duyệt) cho Telex/VNI tối thiểu trong guest. `KT-878` kiểm build thực tế, conformance, license/nguồn, kích thước/heap; **chưa thêm dependency sản phẩm** cho đến khi KT-878 báo cáo và có quyết định.
- **Không kéo vào v0.1**: `vfk-engine` bản std, `vfk-ffi`, serde, charset/emoji, macro, bảng mã legacy, candidate/suggestion window, adapter mobile/desktop, hoặc bất kỳ crate ngoài allowlist [`deny.toml`](../../deny.toml); git dependency bị cấm (`D2-390`); phải qua Cargo.lock/THIRD-PARTY/check-licenses.
- **Không fork lệch engine**: ViFastKey vẫn là repo nguồn; bản dùng trong ViFastOs phải pin phiên bản, có test conformance; cần sửa engine thì sửa upstream rồi đồng bộ (kế hoạch §4.4).
- **Không hack trực tiếp `vfk-core` vào `termsrv` "cho có dấu"**: engine phải sau hợp đồng input/IME và chạy như service/module guest có test; tích hợp UI ở KT-880 sau KT-879/KT-878/KT-860/KT-869.
- **Phương án dự phòng**: nếu KT-878 không đạt (license, no_std, build/toolchain, kích thước), M0 phải trình bày phương án rõ ràng cho Agent 0 (không tự đổi sang full engine/std hoặc bỏ IME vì IME là DoD v0.1); ghi rõ hệ quả version/scope.
- **Conformance**: vector Telex/VNI (`tiếng Việt`, sửa từ đang gõ, bật/tắt, password không compose) dùng chung oracle/test engine; không phụ thuộc UI.

**Căn cứ**: [`D2-390` §3](../DECISIONS.md#L166-L170); kế hoạch §4.4 [`v0.1 plan`](./v0.1-ke-hoach-20261219.md#L138-L163); [`QUEUE.md`](../QUEUE.md#L44) (`KT-878` spike).

### 3.5. Test & cổng cho input (chuyển cho KT-879/880)

- Protocol host-test trước khi nối UI (KT-879 DoD: "chưa nối Terminal/Editor"); test phải đỏ-trước với code hiện tại (tại sao: không có kiểu raw key/field kind/preedit; `Action::Key` là chuỗi; `Focus` no-op; `TermIn` ASCII). Danh sách test chi tiết ở §5.
- Engine conformance/đo code/heap ở KT-878; tích hợp UI + QEMU sendkey ở KT-880; không thêm bước T2 mới nếu chưa duyệt riêng.
- Không đổi accept/ngưỡng/`#[ignore]`/retry; flake ghi `T-INFRA` theo `D2-07`.

---

## 4. Danh sách đường demo/fixture/host-relay/console-parse phải cấm trong sản phẩm (phục vụ KT-881)

### 4.1. Phạm vi quét đề xuất (để checker không bắt oan)

1. **Bao đóng nguồn sản phẩm guest** cho `termsrv_desktop.elf` (`product-desktop`): các nguồn mà `build_desktop.rs`/`KT742_WATCH` gắn vào build (`user/uigw/src/*`, `lib/vifast-ui-proto/*`, `lib/vifast-gateway-core/*`, `user/termsrv`, `user/inputsrv`, `user/gpusrv` dùng trong desktop, `user/runtime` …), kèm rlib/rules liên quan; không quét toàn bộ `test/`, `tools/vifast-uigw/tests/`.
2. **Launcher/đóng gói sản phẩm**: các script/lệnh được coi là đường sản phẩm (`bin/vifast`, `tools/uigw-*.sh` theo quyết định KT-859; `test/boot/lib/product-scenario.sh` cho ảnh sản phẩm); phải không gọi `hub`, `--desktop-relay`, `--serial`, `DemoWorkspace`/`LiveGuestWorkspace`, `--demo-workspace`.
3. **Ảnh sản phẩm** (kernel/ELF/đĩa mẫu): string/symbol rõ ràng của demo/host relay/console parse; **không** quét chuỗi chung chung như "demo" trong comment/tài liệu; danh sách marker do KT-881 chốt và phải có ca âm/kiểm chứng. Lưu ý `guest-ws-direct.sh` đã có check 12: ảnh không nhúng web tĩnh (`VifastProto|Headless UI Gateway|<!DOCTYPE html>`) [`guest-ws-direct.sh`](../../test/boot/guest-ws-direct.sh#L29-L30), [`guest-ws-direct.sh`](../../test/boot/guest-ws-direct.sh#L348-L355).
4. **Ngoại lệ test/dev**: `#[cfg(test)]`/`tests/`/`test/boot/*`/`tools/vifast-uigw/tests/*`/harness/`--demo` dev tool được phép; mọi ngoại lệ sản phẩm phải nằm trong danh sách cho phép có lý do, chủ, ngày hết hạn/cam kết và được in ra khi chạy checker; không miễn trừ im lặng (khuôn `tools/build-identity-allow.txt`, `no-v2-prefix-allow.txt`).

### 4.2. Bảng định danh cấm (danh sách khởi đầu cho KT-881)

| # | Định danh/đường | Vị trí hiện tại (dẫn chứng) | Vì sao cấm trên đường sản phẩm | Xử lý KT-881 (đề xuất) |
|---|---|---|---|---|
| A1 | `DemoWorkspace`, `new_live`, `CommandSink`, `SHELL_MAX_LINE_BYTES` | [`demo.rs`](../../lib/vifast-gateway-core/src/demo.rs#L20-L30), re-export [`lib.rs`](../../lib/vifast-gateway-core/src/lib.rs#L28); `termsrv_desktop.elf` link `vifast-gateway-core` theo [`build_desktop.rs`](../../kernel/vifast-kbin-riscv64/build_desktop.rs#L17-L19) | App mẫu/file manager giả + fixture; `D2-390` §2 liệt kê là giàn giáo; gateway-core dùng chung host/guest nên phải tách khỏi bao đóng guest (feature/crate host-only) | Cấm từ nguồn sản phẩm guest/launcher; test host vẫn được dùng qua feature; xác nhận bằng quét ảnh (LTO có thể loại code không dùng — phải kiểm, không tuyên bố trước) |
| A2 | `LiveGuestWorkspace` | [`live.rs`](../../lib/vifast-gateway-core/src/live.rs#L1-L20); re-export [`lib.rs`](../../lib/vifast-gateway-core/src/lib.rs#L31); dùng ở [`server.rs`](../../tools/vifast-uigw/src/server.rs#L372-L380) | Workspace host đọc console guest; không phải authority guest; ngoài đường sản phẩm | Không được link vào guest authority; host dev-only; checker chặn trong bao đóng guest |
| A3 | Fixture `README.txt` / `notes.txt` / `hello.txt` seed, chuỗi `(hosted-demo)` | [`demo.rs`](../../lib/vifast-gateway-core/src/demo.rs#L444-L455), [`demo.rs`](../../lib/vifast-gateway-core/src/demo.rs#L248); fallback guest [`uigw/src/lib.rs`](../../user/uigw/src/lib.rs#L422-L441) | Dữ liệu giả trong sản phẩm; guest fallback khi thiếu FS tạo tệp giả thay vì fail-closed | Bỏ fallback khỏi đường sản phẩm (chỉ test/demo); quét `hello.txt`/`notes.txt` fixture đúng ngữ cảnh, không quét tên tệp hợp lệ trên đĩa thật; ảnh/đĩa mẫu phải không có fixture ngoài dữ liệu mẫu công bố |
| B1 | `ConsoleFilter`, `PS_FRAME_PREFIX`, `ConsoleFilter` prefixes `# shell: ps n=`, `# shell: ls n=`, `# shell: uname/uptime/date/free/df`, `# shell: cd/pwd/ls … path=`, `# shell: cat ok` | [`server.rs`](../../tools/vifast-uigw/src/server.rs#L271-L361), [`server.rs`](../../tools/vifast-uigw/src/server.rs#L470-L478), [`server.rs`](../../tools/vifast-uigw/src/server.rs#L551-L556), [`server.rs`](../../tools/vifast-uigw/src/server.rs#L680-L684), [`server.rs`](../../tools/vifast-uigw/src/server.rs#L709-L712); parser ở [`hub_cli.rs`](../../tools/vifast-uigw/src/hub_cli.rs#L323-L345), [`hub_cli.rs`](../../tools/vifast-uigw/src/hub_cli.rs#L570-L600) | Dựng cây UI bằng parse chữ console (`# shell:`) thay vì dữ liệu có cấu trúc; `D2-390` §2 cấm | Cấm trên đường sản phẩm/launcher; host dev-only; test phải chứng minh đường sản phẩm không dùng parse này |
| B2 | `WorkspaceMode::{Demo,Live}`, `Hub`/host workspace, `install_system_window` dựng System từ console, `hub` subcommand | [`server.rs`](../../tools/vifast-uigw/src/server.rs#L68-L77), [`server.rs`](../../tools/vifast-uigw/src/server.rs#L372-L381), [`server.rs`](../../tools/vifast-uigw/src/server.rs#L410-L412), [`hub_cli.rs`](../../tools/vifast-uigw/src/hub_cli.rs#L74-L81), [`hub_cli.rs`](../../tools/vifast-uigw/src/hub_cli.rs#L221-L228), [`main.rs`](../../tools/vifast-uigw/src/main.rs#L45-L52) | Host giữ gateway/cây/lease thay vì guest authority; `ui os` chỉ dev/legacy theo `D2-387` | Không là đường sản phẩm; ẩn/dời khỏi launcher sản phẩm/help chính; KT-881 báo cáo chỗ còn tham chiếu |
| C1 | `desktop_relay_cli` (`hub --desktop-relay`), `RelayState` (cache Hello/Snapshot, `last_seen`, `lease_owner`, `pending_writes`, `SYNTHETIC_ACTION_BASE`), static embed + route `/ws` | [`desktop_relay_cli.rs`](../../tools/vifast-uigw/src/desktop_relay_cli.rs#L1-L11), [`desktop_relay_cli.rs`](../../tools/vifast-uigw/src/desktop_relay_cli.rs#L28-L30), [`desktop_relay_cli.rs`](../../tools/vifast-uigw/src/desktop_relay_cli.rs#L42-L57), [`desktop_relay_cli.rs`](../../tools/vifast-uigw/src/desktop_relay_cli.rs#L450-L505); launcher [`uigw-desktop.sh`](../../tools/uigw-desktop.sh#L176-L183), [`bin/vifast`](../../bin/vifast#L235-L239) | Host relay giữ state/relay nối serial COBS; trái `D2-387` "host chỉ static, Web guest-direct"; proc state relay/watchdog là giàn giáo | Cấm khỏi đường sản phẩm/đóng gói; giữ làm dev tool có nhãn rõ và test dev; KT-859 phải khẳng định launcher sản phẩm không gọi relay |
| C2 | `bridge`, `serve`, `render` host + `DemoWorkspace`/`Live` mặc định | [`server.rs`](../../tools/vifast-uigw/src/server.rs#L410-L412), [`hub_cli.rs`](../../tools/vifast-uigw/src/hub_cli.rs#L311), [`render_cli.rs`](../../tools/vifast-uigw/src/render_cli.rs#L115-L130), [`bridge_cli.rs`](../../tools/vifast-uigw/src/bridge_cli.rs#L225), [`main.rs`](../../tools/vifast-uigw/src/main.rs#L45-L52) | App mẫu/console bridge; không phải đường sản phẩm | Dev/test only; checker chặn nếu nằm trong launcher/bao đóng sản phẩm |
| C3 | `parse_actor` host nhận `role=local` khi loopback; `?role=`/`id=` actor query | [`server.rs`](../../tools/vifast-uigw/src/server.rs#L1000-L1018); client CLI [`client.rs`](../../tools/vifast-uigw/src/client.rs#L27-L30), [`main.rs`](../../tools/vifast-uigw/src/main.rs#L51) | Web/loopback không được sinh `Actor::Local` trên đường sản phẩm (`D2-380` chỉ dev; `D2-387`/`D2-390` bỏ query role); Actor phải từ token | Cấm `role=local`/query role trên đường sản phẩm; guest WS đã từ chối local; KT-865 thay bằng token; checker/test kiểm không còn query actor trong product path |
| C4 | Web UI cũ: `#role` select, `ws?role=`, lệnh dạng dòng `Invoke run` làm input terminal, static do relay phục vụ (`/`, `/proto.js`, `/app.js` cùng `/ws`) | [`index.html`](../../tools/vifast-uigw/web/index.html#L78-L86), [`app.js`](../../tools/vifast-uigw/web/app.js#L737-L755), [`app.js`](../../tools/vifast-uigw/web/app.js#L884-L900), [`desktop_relay_cli.rs`](../../tools/vifast-uigw/src/desktop_relay_cli.rs#L486-L505) | Nhãn vai/query-based actor + terminal không raw key + cùng origin với relay; phải thay bằng guest-direct endpoint/token + input contract | KT-859/865/879 thay; KT-881 chặn `role=local`/query trên sản phẩm, không chặn static asset lành mạnh; test host hiện có [`web_app.rs`](../../tools/vifast-uigw/tests/web_app.rs#L60-L120) giữ khoá renderer generic |
| D1 | `Action::Key { node, key: String }` như input sản phẩm; guest `Ok("key")`; `Focus` ack cục bộ không state; ASCII/escape mapping sớm | [`msg.rs`](../../lib/vifast-ui-proto/src/msg.rs#L152-L158), [`uigw/src/lib.rs`](../../user/uigw/src/lib.rs#L588-L592), [`gateway.rs`](../../lib/vifast-gateway-core/src/gateway.rs#L470-L493), [`inputsrv/src/term.rs`](../../user/inputsrv/src/term.rs#L318-L383) | Không thể gõ tiếng Việt/raw key/preedit theo hợp đồng; nếu KT-881 quét "nháp input" thì ghi nợ tới KT-879/880 | Không phải demo/fixture nhưng là **giàn giáo input** phải thay trong M3; KT-881 có thể thêm luật cấm dùng `Action::Key`/ASCII cho IME trên đường sản phẩm sau KT-879/880 |
| D2 | Native renderer chỉ 3 `Window`; `Processes` rỗng; Editor ngoài cây; panel names hard-code; guest `DesktopBackend` hard-code | [`render.rs`](../../user/gpusrv/src/render.rs#L50-L58), [`render.rs`](../../user/gpusrv/src/render.rs#L1134-L1168), [`uigw/src/lib.rs`](../../user/uigw/src/lib.rs#L385-L409), [`uigw/src/lib.rs`](../../user/uigw/src/lib.rs#L1085-L1145) | Giàn giáo/hạn chế kiến trúc làm app ngoài không hiện Native, Processes không thật, TextField/IME không có node | Không xoá bằng checker; ghi nợ và xử lý ở KT-869/870/872/873/880 (xem §6.2); KT-881 báo cáo nếu còn trên đường sản phẩm |
| E1 | Test/dev được phép: `tools/vifast-uigw/tests/*` (DemoWorkspace ở bridge/hub/render/live), `tools/uigw-demo.sh`, `tools/uigw-live.sh`, `test/boot/desktop-sync.sh` / `desktop_ws.js`, `#[cfg(test)]` | [`bridge.rs` tests](../../tools/vifast-uigw/tests/bridge.rs#L1-L20), [`hub.rs` tests](../../tools/vifast-uigw/tests/hub.rs#L1-L20), [`live_workspace.rs` tests](../../tools/vifast-uigw/tests/live_workspace.rs#L160-L170), [`desktop-sync.sh`](../../test/boot/desktop-sync.sh#L1-L10) | Fixture/host relay là công cụ test hợp lệ, không phải sản phẩm | Cho phép trong test/dev; checker chỉ quét bao đóng sản phẩm + launcher/artifact; mọi ngoại lệ khai báo rõ |

**Ghi chú triển khai cho KT-881 (đề xuất)**
- Tách **hai lớp** kiểm: (1) **nguồn/launcher**: scanner Python/bash đọc danh sách file trong bao đóng sản phẩm + launcher/help sản phẩm, tìm định danh bảng trên, fail-closed khi thiếu file/không đọc được, có `--selftest` và mã lỗi có tên (khuôn [`tools/check-product-image.py`](../../tools/check-product-image.py#L58-L80), [`tools/check-user-raw-bypass.py`](../../tools/check-user-raw-bypass.py#L1-L30)); (2) **ảnh/đĩa**: quét string/marker sản phẩm sau build (cẩn thận LTO; không quét mẫu chung).
- **Không** cấm `DemoWorkspace` trong test host; chỉ cấm nó trong bao đóng guest/launcher sản phẩm; cần feature/crate tách ở code (KT-881/kt khác) chứ ADR không tự sửa code.
- Ngoại lệ có bảng riêng (lý do, chủ, phạm vi, ngày/commit rà lại) và in ra trong bằng chứng; thêm ngoại lệ mới phải qua duyệt; không `#[allow]`/bỏ qua im lặng.
- Cổng: đề xuất nối checker vào `check` **sau khi** cây sạch hoặc có allowlist được duyệt; vì số bước `check`/`gate --fast` chốt cứng ở [`bin/lib/consts.sh`](../../bin/lib/consts.sh#L22-L24) (`D2-235`/`D2-245`), việc thêm bước phải có chủ ý, cập nhật hằng số và nếu thêm bước T2 phải được duyệt riêng (`v0.1 plan` §3.3). Không thêm bước T2 mới trong KT-881 nếu chưa được duyệt; ưu tiên checker chạy trong `check` hoặc harness ngoài cổng trước.
- **Red-first K7**: chạy checker trên commit/ảnh trước sửa (hoặc fixture tiêm lỗi) phải đỏ với đúng mã lỗi; kiểm lại sau sửa xanh; báo cáo lỗi ở ảnh/commit cũ (luật báo cáo Agent 0 §7).

---

## 5. Test plan kiến trúc & đỏ-trước cho `KT-859`, `KT-869`, `KT-879`, `KT-881`

Nguyên tắc chung: host test trước khi nối QEMU; mỗi kiểm phải có vế đỏ trên mã/ảnh cũ hoặc fixture tiêm; không sửa `accept()`/kỳ vọng để xanh; không `#[ignore]`; không retry lấy xanh; thêm harness mới chạy ngoài cổng T2 trước, chỉ nối T2 khi được duyệt riêng; giữ `check`/T2 xanh và không nới ngưỡng.

### 5.1. KT-859 — guest-direct product (Web static host + WS guest trực tiếp)

| ID | Tầng / file đề xuất | Phép kiểm | Đỏ-trước chứng minh |
|---|---|---|---|
| T-859-1 | Host/harness (vd. `test/boot/guest-direct-web.sh` mới hoặc check mới trong `guest-ws-direct.sh`, không thêm T2 nếu chưa duyệt) | Launcher sản phẩm mở host static server **chỉ** phục vụ `/`, `/app.js`, `/proto.js` (và cấu hình endpoint nếu cần); **không** route `/ws`, **không** tham số `--serial`, **không** tiến trình `hub --desktop-relay`/`hub --serial`/workspace; `GET /ws` không 101/host không giữ state | Chạy trên launcher hiện tại: `uigw-desktop.sh` gọi `hub --desktop-relay`; host relay có `/ws`; `uigw-os.sh` gọi `hub` Live; sẽ đỏ ở T-859-1/2 |
| T-859-2 | Guest e2e + Node WS (tái dùng `desktop_ws.js`/`web_app_harness.js`; thêm ca) | Client mở thẳng `ws://127.0.0.1:<hostfwd>/ws?...` tới guest (hostfwd), nhận Hello/Snapshot/Upsert; host static không nằm trên luồng dữ liệu; tắt host static sau khi tải trang vẫn không ảnh hưởng phiên WS đã nối | `app.js` hiện dùng `location.host`/host `/ws`; launcher hiện tại cần relay để nối serial; đỏ-trước trên đường cũ |
| T-859-3 | E2E 2 tab + reconnect | 2 WS client (2 tab) cùng nhận cập nhật cùng `seq`; 1 client đóng rồi mở lại với `Attach{last_seq}` nhận delta; không host relay; Confirm vẫn chỉ Local | Các ca 2 client/reconnect hiện có trong `desktop-sync.sh` chạy qua relay + serial (không đạt "không host relay"); ca guest-WS-direct hiện chưa có Web/2-tab/reconnect đầy đủ; KT-861 mở rộng parity |
| T-859-4 | Loopback/guard | Launcher chỉ bind hostfwd/static trên `127.0.0.1`; guest WS vẫn từ chối `role=local`; không mở non-loopback khi chưa TLS+token | Đạt một phần hiện tại (guest WS đã chặn local; host relay đã chặn local); ca mới kiểm host static không mở public |
| T-859-5 | Kiến trúc (chuẩn bị KT-881) | Quét launcher sản phẩm không chứa `hub`, `--desktop-relay`, `--serial`, `LiveGuestWorkspace`; host static không embed workspace | Liên kết với checker KT-881; chạy trên code cũ phải đỏ |

Ghi chú: `KT-859` phụ thuộc `KT-855` (ảnh tham chiếu/Local seat) + `KT-877` (ADR này) [`QUEUE.md`](../QUEUE.md#L25); DoD yêu cầu "host không giữ state/relay; test 2 tab + reconnect; loopback". Sau KT-859, `KT-861` mở E2E parity Files/Processes/Terminal/Confirm qua guest-direct [`QUEUE.md`](../QUEUE.md#L27).

### 5.2. KT-869 — App bridge design (scoped subtree, manifest/lifecycle/quota, text input/IME)

`KT-869` là **thiết kế 0 code**: kết quả là ADR + test plan + threat model cross-app; nếu `.vidl` mới thì trình duyệt spec riêng. Các test dưới đây là cam kết cho `KT-870`/`KT-871`/`KT-872` (và phần text input cho `KT-879`), **không** viết code trong KT-869.

| ID | Tầng / file đề xuất | Phép kiểm | Đỏ-trước / trạng thái hiện tại |
|---|---|---|---|
| T-869-1 | Host `lib/vifast-gateway-core/tests/app_bridge.rs` (mới) | App A gửi patch `Upsert`/`Remove` ra ngoài subtree bị từ chối có mã; cây/`seq` không đổi; app không gửi được `Snapshot`; không dùng `with_tree`/`ingest` Snapshot cho app | Hiện `Gateway::ingest` chỉ nhận Snapshot [`gateway.rs`](../../lib/vifast-gateway-core/src/gateway.rs#L250-L279), `with_tree` mở toàn cây [`gateway.rs`](../../lib/vifast-gateway-core/src/gateway.rs#L281-L297); chưa có API scoped ⇒ test compile-red/đỏ theo API mới (khuôn compile-red KT-844a) |
| T-869-2 | Host | Manifest thiếu/lạ/trùng app id bị từ chối; node/byte/rate quota vượt ⇒ fail-closed, không áp một phần, gateway không panic; app chết/timeout ⇒ gỡ subtree, nhả lease, xoá focus/preedit, Confirm treo của app bị huỷ; restart không để node cũ | Chưa có manifest/subtree/lifecycle/quota trong `gateway.rs`/`store.rs`; test đỏ khi chạy trên code hiện tại |
| T-869-3 | Host/threat-model test | App không thể sửa Confirm/System/app khác; không tự khai `Actor`; không gọi `Session`/`Confirm`/`RequestWrite`; không đọc password/field app khác; app gửi patch rác không làm gateway treo/rò heap | Policy/Confirm hiện chỉ Local [`gateway.rs`](../../lib/vifast-gateway-core/src/gateway.rs#L1006-L1019) nhưng chưa có app identity/scope; các ca tấn công là mới |
| T-869-4 | Host (protocol input nếu KT-879 chưa xong dùng stub) | App `TextField` nhận `Commit`/`Replace` chỉ trong field của mình; `Password/Url/Number` không compose; app chết/focus đổi xoá preedit; app không tự đổi field kind | Chưa có TextField/field kind trong cây guest; phụ thuộc hợp đồng §3; ghi rõ dependency |
| T-869-5 | Spec gate | Nếu thiết kế chọn `.vidl` mới: test đỏ-trước cho protocol + dòng `APPROVED <ngày> Agent 0` trong `QUEUE.md` trước khi sửa `spec/`; nếu user-space: golden/codec test không chạm `spec/` | `D2-04`/`D2-22`; quyết định bridge thuộc KT-869 (ADR đề xuất user-space trước) |

### 5.3. KT-879 — Input protocol + raw key + IME service (host test, chưa nối UI)

| ID | Tầng / file đề xuất | Phép kiểm | Đỏ-trước / trạng thái hiện tại |
|---|---|---|---|
| T-879-1 | Host protocol (`lib/vifast-ui-proto/tests/input_protocol.rs` + codec/golden) | RawKey roundtrip/ordering: keycode/modifiers/phase/repeat; modifiers press/release; unknown keycode bị giữ/từ chối có đếm; burst phím không mất; wire không dùng chuỗi `Action::Key.key`; version/golden cập nhật | Hiện không có kiểu RawKey/FieldKind; `Action::Key` là chuỗi [`msg.rs`](../../lib/vifast-ui-proto/src/msg.rs#L152-L158); test mới đỏ (compile-red/chưa có API) |
| T-879-2 | Host gateway/input (`lib/vifast-gateway-core/tests/input_ime.rs`) | Focus do gateway xác thực node; field kind lấy từ tree, client không ghi đè; node xoá/mất focus ⇒ clear preedit; `Password/Url/Number` không gọi IME; `Focus` cũ không còn là ack rỗng | `Focus` hiện ack cục bộ không state [`gateway.rs`](../../lib/vifast-gateway-core/src/gateway.rs#L470-L493); guest backend `Key` no-op [`uigw/src/lib.rs`](../../user/uigw/src/lib.rs#L592) ⇒ đỏ |
| T-879-3 | Host IME contract | Preedit không vào cây/không audit/không seq; Commit atomic một lần, clear preedit, không double; Replace đúng khoảng, kiểm biên UTF-8; surrounding/cursor giới hạn; password không preedit/echo/log; focus loss huỷ preedit | Hiện không có preedit/commit/replace; engine/test mới đỏ |
| T-879-4 | Host queue/backpressure | Raw key/IME queue biên; overflow đếm + lỗi có tên; không block đói terminal/IPC; thứ tự key giữ; kiểm burst/resize/focus đan xen | `TermIn` queue byte hiện tại có `dropped` nhưng input chưa qua raw-key/IME; test mới |
| T-879-5 | Spec gate | Không sửa `spec/` nếu không cần; nếu có `.vidl`/sửa `term.vidl`/ABI input: đỏ-trước + `APPROVED` trước khi sửa; 0 kernel | `AGENTS.md` §4.1; `QUEUE.md` KT-879 DoD [`QUEUE.md`](../QUEUE.md#L45) |
| T-879-6 | Phạm vi DoD | Chưa nối Terminal/Editor UI ở KT-879; test host protocol/engine stub; engine thật/conformance là KT-878; QEMU sendkey là KT-880 | [`QUEUE.md`](../QUEUE.md#L45-L46) |

### 5.4. KT-881 — Cổng kiến trúc: cấm demo/fixture/host relay/console-parse, gỡ dev bridge

| ID | Tầng / file đề xuất | Phép kiểm | Đỏ-trước / ghi chú |
|---|---|---|---|
| T-881-1 | Checker mới (đề xuất `tools/check-product-path.py` hoặc mở rộng `tools/check-product-image.py` + selftest; gọi từ `test/rules/validator-fixtures.sh` nếu giữ khuôn) | Quét nguồn/launcher trong bao đóng sản phẩm theo bảng §4.2 (A1–C4); mã lỗi có tên; fail-closed khi thiếu file/không đọc được; allowlist ngoại lệ in ra; `--selftest` có ca dương/âm (test được phép ở test/ không bị bắt; fixture tiêm bị bắt) | Chạy trên code hiện tại phải đỏ ở ít nhất A1/A2 (gateway-core dùng chung guest link DemoWorkspace/LiveGuestWorkspace) và C1/C2/C3/C4 (launcher/host); ghi nhận đúng phần nào đỏ trước khi sửa; không tuyên bố ảnh đã chứa demo nếu chưa quét ảnh |
| T-881-2 | E2E ảnh `product-desktop` / launcher | Ảnh sản phẩm chạy đường guest-direct: Files chỉ từ FS thật (không fixture fallback); không có host relay/console parse trong tiến trình sản phẩm; ảnh không nhúng web tĩnh (giữ check 12 hiện có); không có `hosted-demo`/dấu hiệu demo rõ ràng | `guest-ws-direct.sh` check 12 đã xanh từ KT-846b [`guest-ws-direct.sh`](../../test/boot/guest-ws-direct.sh#L348-L355); KT-881 thêm ca nội dung/launcher; vế đỏ trên ảnh/commit trước sửa (K7) |
| T-881-3 | Kiến trúc tĩnh/host | Khoá renderer generic tiếp tục xanh (`tests/web_app.rs`: cấm `findWindowByLabel`/`renderGuestWindow`/panel ID cũ; [`web_app.rs`](../../tools/vifast-uigw/tests/web_app.rs#L60-L120)); thêm luật cấm `role=local`/query actor trong product path; kiểm `ui os`/hub không còn được quảng bá là đường sản phẩm (`help`/launcher) | Các khoá KT-860 xanh; luật mới đỏ với code hiện tại (`server.rs::parse_actor`, help `ui os`); cần Agent 0 duyệt phạm vi nếu đưa vào `check` |
| T-881-4 | Báo cáo ngoại lệ | Mọi ngoại lệ (test/dev/feature flag) khai báo, in khi chạy; báo cáo kèm bằng chứng lệnh + output + loại cây (AGENTS §7); không nới cổng/không sửa accept | Khuôn báo cáo Agent 0; KT-881 DoD "báo cáo ngoại lệ" |
| T-881-5 | Cổng | Ưu tiên checker trong `check` (cập nhật `CHECK_STEPS_EXPECTED` nếu thêm bước; chỉnh `bin/lib/consts.sh` có chủ ý) hoặc harness ngoài T2 trước; không thêm bước T2 nếu chưa duyệt riêng; không retry/không ignore | [`bin/lib/consts.sh`](../../bin/lib/consts.sh#L17-L24), [`AGENTS.md`](../../AGENTS.md#L54-L63), `v0.1 plan` §3.3 [`v0.1 plan`](./v0.1-ke-hoach-20261219.md#L86-L100) |

**Test hiện có cần giữ/khai thác**:
- `tools/vifast-uigw/tests/web_app.rs` + `web_app_harness.js`: khoá renderer generic Web + a11y; `tests/hub.rs` kiểm policy/audit/relay host (dev).
- `user/uigw/tests/ws_guest.rs`: router actor/lease/close/Local preempt cho WS direct; nền cho KT-859/861.
- `test/boot/guest-ws-direct.sh`: WS guest trực tiếp; `test/boot/desktop-sync.sh`: Native↔Web/Agent qua relay (dev); `test/boot/desktop.sh`, `editor.sh`, `term-resize.sh`…: hồi quy native/Editor/Resize.
- `tools/check-product-image.py` (G6/D2-348): chỉ quét marker harness; KT-881 cần lớp kiến trúc riêng, không thay thế/làm yếu G6.
- `tools/check-test-teeth.py` / `check-selftest-wiring.py`: đảm bảo test mới có răng và selftest được gọi thật.

---

## 6. Ưu tiên/tuần tự còn lại của v0.1, rủi ro, quyết định cần Agent 0

### 6.1. Tuần tự theo mốc (không dùng lịch/tuần/ngày)

Trạng thái hiện tại đọc từ [`QUEUE.md`](../QUEUE.md#L10-L47) và [`STATE.md`](../STATE.md#L14-L18): `KT-860` DONE; `KT-862` REVIEW; `KT-863` BLOCKED; READY: `KT-855`, `KT-856`, `KT-864`, `KT-868`, `KT-877`, `KT-878`; còn lại BLOCKED theo phụ thuộc. Các bước dưới đây là thứ tự **kỹ thuật**, không phải lịch.

- **M0 (ngay)**: `KT-855` (baseline + ảnh tham chiếu + Local seat), `KT-877` (bài này, chờ duyệt), `KT-878` (spike ViFastKey no_std). Song song `KT-856` (ABI DM-18, READY), `KT-864` (threat model, READY), `KT-868` (mạng, READY) vì không chặn M0. Cổng M0 cần: baseline + ảnh/Local seat; ADR kiến trúc/input được duyệt; spike ViFastKey đạt (hoặc phương án dự phòng rõ); danh sách đường demo phải cấm có test đi kèm. **[CẦN XÁC NHẬN]** mâu thuẫn: kế hoạch đòi "danh sách cấm có test đi kèm" ở M0, nhưng `KT-881` (test/checker thực) phụ thuộc `KT-859` và nằm ở M3 [`v0.1 plan`](./v0.1-ke-hoach-20261219.md#L187-L189), [`QUEUE.md`](../QUEUE.md#L47) — Agent 0 cần chốt: tính test plan §5 là đủ cho M0, hay tách phần checker tĩnh của KT-881 lên M0, hay nới điều kiện M0.
- **M1**: sau M0, `KT-859` (guest-direct, phụ thuộc KT-855+KT-877) mở; `KT-861` sau KT-859+KT-860 (KT-860 đã DONE). Song song nhánh DM-18: `KT-856` READY → `KT-857` → `KT-858` (kernel idle; T2/nightly/soak theo phạm vi). `KT-862` cần T2 sạch + leak-slope trước khi chốt DONE; sau đó `KT-863` (tách module uigw/allocator app lâu dài) mới mở. Không mở `KT-863` khi KT-862 còn REVIEW.
- **M2 (song song khi phụ thuộc cho phép)**: `KT-864` (READY) → `KT-865` (bỏ `?role=`, token/pairing) + `KT-866` (một cổng policy/audit + head/verifier) → `KT-867` (TLS edge + loopback guard). `KT-868` READY độc lập. Thứ tự thực dụng: `KT-864` trước để chốt ma trận scope/pairing/audit; `KT-865` cần cho Web guest-direct có auth; `KT-866` cần cho audit Local save/resize và app patch; `KT-867` sau KT-865. `KT-859` chỉ loopback và không tuyên bố sản phẩm hoàn chỉnh khi chưa auth.
- **M3 (app & input)**: `KT-869` (sau KT-877; thiết kế app bridge + text input) **nên chạy ngay sau khi ADR được duyệt** vì mở khóa KT-870/871/879. `KT-870` sau KT-869+KT-863 (gateway patch/lifecycle). `KT-871` sau KT-869 (SDK keyed diff). `KT-872` sau KT-870+KT-871 (app ngoài mẫu; **cần quyết native renderer 3 panel**). `KT-878` (READY) → `KT-879` (cần KT-877+KT-878+KT-860+KT-869) → `KT-880` (cần KT-879+KT-863+KT-860+KT-869; tích hợp IME/QEMU). `KT-881` sau KT-877+KT-859. `KT-873` sau KT-872+KT-880 (Files/Processes/Editor/Notes trên SDK, IME trong Editor). Thứ tự phụ thuộc gợi ý: `KT-869` → (`KT-870`,`KT-871`) → `KT-872`; `KT-879` sau KT-869+KT-878; `KT-880` sau KT-879+KT-863; `KT-873` cuối nhánh app/IME.
- **M4**: `KT-874` (docs/workflow, sau KT-865+KT-866+KT-873) → `KT-875` (đóng gói/tag, sau tất cả gồm KT-881). Chỉ tag `v0.1.0` khi M0–M4 xanh, gồm IME tối thiểu và cổng kiến trúc; nếu chưa thì không tag, ghi "developer preview" hoặc lùi mốc.
- **M5 hậu phát hành**: `KT-876` ViScript Go/No-Go sau KT-875; không chặn v0.1; không sửa OS trước quyết định.

**Đường găng (critical path) ngắn**: M0 (`KT-855`+`KT-877`+`KT-878`+duyệt) → `KT-859` (guest-direct) → `KT-861` (parity) ; song song M2 `KT-864→865/866` ; M3 `KT-869→870→872` và `KT-878→879→880` → `KT-873` → M4 `KT-874→875`. `KT-862` (T2/leak-slope) là điều kiện mở `KT-863`, nên `KT-870`/`KT-880` còn phụ thuộc gián tiếp chất lượng T2 của KT-862.

### 6.2. Rủi ro & phòng ngừa

| Rủi ro | Dấu hiệu/dẫn chứng | Giảm thiểu/việc cần |
|---|---|---|
| Kế hoạch vẫn là "demo đẹp hơn" | Còn host relay/console parse/fixture/`Processes` rỗng; KT-860 DONE nhưng Web mặc định vẫn relay | ADR §2; KT-859 guest-direct; KT-881 checker; không tag nếu còn; ghi đúng nợ |
| KT-862 REVIEW kéo dài, T2 flake | `product-smp`/`product-all` T-INFRA; chưa DONE; `KT-863` BLOCKED | Điều tra/đo T2 sạch khi tải thấp; không retry vô hạn; không nới cổng; trước khi mở KT-863 phải có T2 sạch + leak-slope (theo journal KT-862) |
| Bộ nhớ app ngoài không đủ (64 KiB, CNode 64, `RAM_UNTYPED` chung, object slot) | Kế hoạch tạm ghi 3 nút thắt cần xác minh; `KT-862` chưa dynamic; KT-863 blocked | KT-863 đo headroom/leak-slope; KT-869/KT-872 chốt giới hạn 1 app; nếu bắt buộc B1/B2 (`mem.vidl`) thì trình `APPROVED` + DM/đo; không nới hằng |
| App ngoài không hiện Native | Native renderer chỉ vẽ 3 `Window` đầu, focus 3 panel; KT-872 DoD "Web/Native/Agent thấy app" | KT-869/KT-872 phải thiết kế/mở rộng native renderer generic (không cần kernel); hoặc Agent 0 quyết phạm vi Native là nợ có tên; không tuyên bố DoD khi chưa có |
| `Processes` không có dữ liệu thật | `procsrv` chỉ WAIT/KILL, panel rỗng | KT-869/KT-873 chốt nguồn dữ liệu thật (đề xuất service/API user-space có cấu trúc, không parse `ps`; nếu `.vidl` mới trình duyệt); không điền demo |
| IME phình phạm vi / license / nguồn | Kế hoạch cảnh báo; chưa có dependency; `KT-878` chưa chạy | Chỉ `vfk-core`+`vi-syllable` no_std; KT-878 kiểm license/nguồn/build/size; deny.toml/Cargo.lock/THIRD-PARTY; git dep cấm; sửa upstream nếu cần; fallback trình Agent 0 |
| Web compose hai lần | Browser DOM `<input>` + IME guest nếu không chặn | Hợp đồng §3.2/§3.3: guest sở hữu compose cho ô trong cây; tắt composition browser; test password/không compose; Web chỉ hiển thị preedit từ guest |
| Input mất phím/đói terminal | `TermIn` queue byte, lịch sử KT-849 mất phím dưới tải; raw-key queue mới | Test burst/ordering/overflow; queue biên + đếm; không block; giữ nhịp poll/vẽ như KT-849; host test trước |
| Auth/token "security theatre" | Actor query, chưa token; Local loopback hosted | KT-864 threat model + test tấn công; KT-865 token/RNG/thu hồi; KT-866 audit head; Local-only Confirm; cấm `role=local`/query trên sản phẩm |
| Audit không đầy đủ/Local bypass | Local editor save direct; resize accepted no audit; native terminal raw bytes; Web guest `run` thiếu | KT-866 một cổng policy + audit cho Local save/resize accepted/terminal semantic; thiết kế 0-cấp-phát tương đương; test Local save/resize/Agent reject; không log nội dung password/phím |
| TLS/edge hoặc non-loopback mở bừa | `ui os` hub bind loopback nhưng có Web; KT-867 chưa | KT-859 giữ loopback; KT-867 TLS edge + loopback guard; không non-loopback khi chưa TLS+token; guest vẫn enforce; TLS guest ngoài v0.1 |
| Host legacy `ui os` còn được quảng bá/đóng gói | `bin/lib/help.sh` liệt kê `ui os`; `ui desktop` vẫn relay; docs U1/U3 mô tả hub/relay | KT-859/KT-881 cập nhật launcher/help/docs sản phẩm; giữ dev/legacy có nhãn; kiểm bằng checker; không xoá lịch sử/tài liệu đúng |
| Native UI nhiều cửa sổ/app UI | 3 panel cứng; Editor native ngoài tree; app TextField chưa có | KT-869/870/872/873/880 mở rộng dần; ghi nợ rõ nếu v0.1 chưa đủ; không giả vờ đã có |
| Kiểm thử/cổng phình, flake | T2 T-INFRA; thêm checker/harness nếu không duyệt; check count khóa | Ưu tiên host test; checker trong `check` có chủ ý/duyệt; không thêm T2 nếu chưa duyệt; không retry; gom T2; log đầy đủ |
| Test mất "răng" | Sửa accept/ignore/không có vế đỏ | Mỗi test có ca đỏ trên mã/ảnh cũ (K7) hoặc fixture tiêm; `check-test-teeth`; không nới ngưỡng; báo cáo lệnh+output+cây |
| Phụ thuộc mơ hồ giữa các task | KT-859/KT-869/KT-879/KT-880/KT-881 chồng nhau; KT-862 REVIEW chặn KT-863; KT-881 chặn KT-875 | Cập nhật `QUEUE` khi ADR duyệt (lead); chốt thứ tự §6.1; không mở task bị block; đưa câu hỏi §6.3 lên Agent 0 |

### 6.3. Quyết định/câu hỏi cần Agent 0 (hoặc KT-855/KT-869/878/879 khi được giao)

1. **Duyệt ADR này** (mục 2–4) làm nền cho KT-859/KT-869/KT-879/KT-881; nếu cần sửa, ghi rõ điểm nào để lead cập nhật `QUEUE`/docs. **[CẦN XÁC NHẬN]**
2. **Local seat cuối cùng**: KT-855 chốt gồm native-only hay native + serial console; ADR này ràng buộc Local không bao giờ qua mạng/Web. **[CẦN XÁC NHẬN — KT-855]**
3. **App bridge transport**: xác nhận hướng user-space UI protocol (không `.vidl` mới) cho v0.1; nếu KT-869 thấy cần `.vidl` (vd. `mem.vidl` broker) thì đó là quyết định riêng + `APPROVED` trước khi sửa `spec/`. **[CẦN XÁC NHẬN]**
4. **Input protocol và `spec/`**: xác nhận raw-key/IME đặt ở user-space (`vifast-ui-proto`/gateway-core) và `term.vidl` giữ byte-oriented; nếu KT-879 buộc sửa `spec/` phải có `APPROVED` trước. **[CẦN XÁC NHẬN]**
5. **Tách DemoWorkspace/LiveGuestWorkspace khỏi bao đóng sản phẩm**: chọn feature/crate host-only hay cơ chế khác (code change ở KT-881/khác); cần để checker nguồn sản phẩm xanh; test host vẫn dùng. **[CẦN XÁC NHẬN — KT-881]**
6. **`ui os`/hub/serial/relay**: giữ làm dev/legacy trong repo (không sản phẩm) hay loại bỏ dần; cập nhật help/docs/launcher; tránh hai đường sản phẩm. **[CẦN XÁC NHẬN — KT-859/KT-881]**
7. **Nguồn dữ liệu thật cho `Processes`** (ưu tiên service/API user-space có cấu trúc; nếu `.vidl` mới thì duyệt); và **native renderer app subtree** (mở rộng generic 0-kernel hay chấp nhận nợ có tên cho v0.1). **[CẦN XÁC NHẬN — KT-869/KT-872/KT-873]**
8. **Phạm vi bộ nhớ động B1/B2**: có đưa vào v0.1 khi app ngoài vượt 64 KiB/CNode/`RAM_UNTYPED` hay chỉ ghi nợ + giới hạn 1 app? D2-391 nói A'→B1→B2; KT-862 REVIEW; cần quyết định sau số đo KT-863, không đoán. **[CẦN XÁC NHẬN]**
9. **Cổng kiến trúc KT-881**: duyệt checker trong `check` (sửa `bin/lib/consts.sh` do D2-235/245) và cho phép/không cho phép thêm bước T2; đồng thời chốt mâu thuẫn M0 "danh sách cấm phải có test đi kèm" vs `KT-881 ← KT-859` (tính test plan §5 là đủ cho M0, tách checker tĩnh lên M0, hay nới M0). **[CẦN XÁC NHẬN]**
10. **Audit/terminal command boundary**: chốt Terminal command execution (native raw bytes → shell; Web `run`) thuộc một cổng policy/audit nào; không ghi phím thô; Local save/resize accepted audit như thế nào (KT-866). **[CẦN XÁC NHẬN — KT-864/KT-866]**
11. **Chuyển tiếp role query**: `KT-859` guest-direct chạy khi `KT-865` chưa xong ⇒ tạm thời vẫn dùng `role=remote|agent&id=` trên WS guest cho loopback và bị cấm non-loopback; cần xác nhận đây là ngoại lệ tạm thời có thời hạn/KT-865 thay thế, không đưa vào release. **[CẦN XÁC NHẬN]**

### 6.4. Việc tiếp theo ngay (đề xuất, không sửa sổ task trong bài này)

- Agent 0 duyệt ADR/QUESTION §6.3; lead cập nhật `QUEUE` (nếu duyệt) và mở `KT-859`/`KT-869` theo phụ thuộc.
- KT-855 baseline/ảnh/Local seat; KT-878 spike ViFastKey; KT-856/864/868 song song.
- KT-869 sau duyệt: chốt app bridge + text input; nếu cần `.vidl`, trình duyệt trước khi sửa.
- KT-859 sau KT-855+ADR: thay đường Web guest-direct, host static-only; giữ loopback; test 2 tab/reconnect.
- KT-881 sau KT-859: checker + báo cáo ngoại lệ; không thêm bước T2 chưa duyệt.
- Không việc nào trong bài này sửa `spec/`, `kernel/`, mã sản phẩm, `QUEUE`, `STATE`, `DECISIONS`.

---

## 7. Đối chiếu DoD KT-877 & xác nhận phạm vi

| Yêu cầu KT-877 (`QUEUE.md:43`) | Chỗ đáp ứng |
|---|---|
| Bản đồ thật/nháp của Web/Native/Agent/process/input; ghi đúng KT-860 DONE, KT-862 REVIEW vì T2 flake | §1.1–§1.7 |
| ADR service/app/process; scope của app; ranh giới Web↔Native; Local seat; đường sản phẩm guest-direct; quyền/audit; rõ cái nào thuộc/nằm ngoài v0.1 | §2.1–§2.8 |
| Hợp đồng input: raw key, IME preedit/commit/replace, field kind, focus, ranh giới Web↔Native; chốt đường ViFastKey no_std (`vfk-core` + `vi-syllable` theo D2-390), không kéo std/FFI/macro/charset/candidate vào v0.1 | §3.1–§3.5, §2.8 |
| Danh sách đường demo/fixture/host-relay/console-parse phải cấm (dẫn file/định danh cụ thể; phục vụ KT-881) | §4.1–§4.2 |
| Test kiến trúc/red-first cho KT-859/869/879/881 | §5.1–§5.4 |
| Ưu tiên/tuần tự còn lại của v0.1, rủi ro, quyết định cần Agent 0; không bịa số đo | §6.1–§6.3; không trích số đo mới, mọi trạng thái dẫn nguồn sổ |
| 0 code, 0 spec; chỉ tạo file này | Đã kiểm `git status --short` sau khi tạo: chỉ `agent/JOURNAL/kt877-kien-truc-nen-input-20261219.md` (xem báo cáo cuối) |

**Câu hỏi mở ghi nhận trong bài** (cần trả lời trước/trong khi mở KT kế tiếp): các mục §6.3 nêu trên; đặc biệt Local seat (KT-855), bridge transport (KT-869), `.vidl` input (KT-879), phạm vi checker/cổng và mâu thuẫn M0 (KT-881), native renderer app subtree, nguồn `Processes`, phạm vi bộ nhớ động, audit terminal/Local, chuyển tiếp role query.
