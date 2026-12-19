# KT-864 — Threat model + thiết kế token/scope/pairing/audit (v0.1-9)

- **Ngày:** 2026-12-19 (UTC) · **Worktree:** `task/kt864`, base `main` `40b6417b` · **Soạn:** subagent `threat-auth` cho Lead/Agent 0.
- **Trạng thái:** **ĐỀ XUẤT** — chờ Lead + Agent 0 review/phê chuẩn. Task này **không sửa code sản phẩm** (`spec/`, `kernel/`, `lib/`, `user/`, `tools/` giữ nguyên), không commit, không push; chỉ tạo tệp này.
- **Nguồn yêu cầu:** `AGENTS.md` (§3 quyền ghi `spec/`, §4 cấm, §5 Demand Ticket, §6 cổng); `agent/QUEUE.md:30-33` (`KT-864..KT-867`); `agent/JOURNAL/v0.1-ke-hoach-20261219.md:125-135` (§4.3), `:210-224` (M2), `:280-297` (§6.1); `agent/DEMAND.md` (`DM-11` audit bền, `DM-18` là feature kernel duy nhất trong v0.1); `agent/DECISIONS.md:101` (`D2-380`, actor mạng & `Local`), `D2-387..D2-391`.
- **Quy ước nhãn** (theo `AGENTS.md` §1): `[TK]` hằng/ngân sách thiết kế đề xuất; `[GT]` giả thuyết; `[ƯL]` ước lượng cần đo; không có số đo viết tay. Các ca "đỏ-trước" dưới đây là **kế hoạch test**, chưa được viết/chạy trong KT-864.
- **Phạm vi quyết định:** phần thiết kế token/scope/pairing/audit để `KT-865` (auth guest) và `KT-866` (một cổng policy + audit + head ngoài + verifier) triển khai. Những điểm cần `APPROVED` hoặc cần Agent 0 quyết được đánh dấu ngay tại mục liên quan và gom ở §6.

---

## 0. Tóm tắt điều hành

1. **Hiện trạng chưa có xác thực mạng.** Actor được suy ra từ query do client gửi: guest `/ws?role=remote|agent&id=N` (`user/uigw/src/ws_guest.rs:481-511`), relay `role=remote|agent&id=N` (`tools/vifast-uigw/src/desktop_relay_cli.rs:417-443`), hosted `role=...` + `local` nếu peer loopback (`tools/vifast-uigw/src/server.rs:1000-1019`). Không có token, pairing, hạn dùng hay thu hồi. Vì `Actor::Agent(_)` mặc định có scope ghi (`lib/vifast-gateway-core/src/policy.rs:182-196`), **bất kỳ ai chạm được WS guest (hoặc relay/hosted) đều có thể tự nhận `Agent(N)` và ghi trong scope**; `Remote` mặc định chỉ đọc.
2. **Pairing chỉ qua Local, không qua mạng.** Local seat (native trong guest; dạng console do `KT-855` chốt) là nơi duy nhất cấp/thu hồi token, duyệt `Confirm`, và giành lại writer lease. Token là bearer ngẫu nhiên đủ mạnh; guest chỉ lưu hash, actor, scope, hạn; actor/scope/expiry **không bao giờ** lấy từ query/header do client chọn.
3. **Token gắn WS handshake, bỏ `?role=` khỏi đường sản phẩm.** Đề xuất `Authorization: Bearer` cho Agent/CLI và `Sec-WebSocket-Protocol` cho Web (trình duyệt không đặt được header `Authorization` trên `WebSocket`); không nhận token/role trong query. `Envelope` hiện không có trường `actor` (`lib/vifast-ui-proto/src/msg.rs:4-5`) — giữ bất biến này.
4. **Một cổng policy + audit đầy đủ.** Mọi action ghi (`Action::is_write()`: `Invoke`, `SetValue`, `Key`, `Resize`) và mọi thay đổi thẩm quyền (lease, confirm, token) phải đi qua **một** đường policy + audit. Hiện có hai lỗ hổng đã biết: Local `editor_save` ghi thẳng FS không audit (`user/uigw/src/lib.rs:1205-1269`), và `Resize` thành công không có audit entry (`lib/vifast-gateway-core/src/gateway.rs:639-652`, `:763-775`). Thêm nữa, khi audit không mở được hoặc bị `Tamper`, sink **không được cài** nhưng desktop vẫn nhận ghi (fail-soft, `user/programs/termsrv_audit.rs:19-21`, `:317-342`) — phải đổi sang fail-closed cho đường ghi.
5. **Audit giữ format VFAU v1 hiện có.** Giữ header 16 B, `ver=1`, `flags` bit 0/1, `record_seq`, hash-chain SHA-256 (`vifast-audit-chain-v1`) và CRC (`lib/vifast-gateway-core/src/audit_store.rs:7-30`). Không thêm version/flag/outcome tag mới trong v0.1; sự kiện mới dùng các trường sẵn có + mã `Rejected` mới **append vào cuối bảng** `REJECT_CODES` (index cũ giữ nguyên; đầu đọc cũ thấy `"unknown"`). Head/checkpoint là **định dạng ngoài** (host) + marker serial riêng, không nhét vào `audit.log`.
6. **Head ngoài + verifier là bắt buộc để phát hiện cắt đuôi/cuộn.** Hash-chain không phát hiện cắt đuôi, không chống ghi lại toàn bộ tệp có chuỗi hợp lệ mới, và không chống rollback về bản cũ (`agent/JOURNAL/kt847-hash-chain-20261218.md:40-41`). Thiết kế: mỗi lần append bền phát head `(seq, tail_hash, len)` qua marker serial có **tag ngẫu nhiên theo boot**; host giữ anchor store bền **qua reboot**; CLI verifier so khớp log–anchor và phân loại `OK | TRUNCATED/ROLLBACK | TAMPER | UNANCHORED_TAIL | TORN | NO_ANCHOR | LEGACY`.
7. **RNG guest là điều kiện tiên quyết.** `product-desktop` hiện không bật `product-rng` (`kernel/vifast-kbin-riscv64/Cargo.toml:109`, `:176`), QEMU harness không có `virtio-rng-pci` (`test/boot/guest-ws-direct.sh:227-234`), ABI không có syscall entropy (`spec/abi.toml:188-210`), còn pool entropy kernel tự ghi chú **không phải CSPRNG đã được đánh giá** (`kernel/vifast-core/src/entropy.rs:36-41`). Không có RNG thì **không được** cấp token (không fallback thời gian/bộ đếm). Đây là việc cần DM/duyệt riêng trước khi KT-865 đóng DoD "RNG guest kiểm".
8. **Đường dev/legacy phải ra khỏi đường sản phẩm.** Hosted server cho loopback tự nhận `Local` (`tools/vifast-uigw/src/server.rs:1000-1019`, `D2-380`), nâng cấp 101 **trước** khi gọi `parse_actor` (`:1132-1147`), `/health` + `/audit` không xác thực (`:1167-1193`), hard-code `Remote(2)` có scope điều khiển (`:373-375`); guest có client nội bộ `Agent(1)` không token (`user/uigw/src/lib.rs:677-678`). Trong sản phẩm chỉ còn guest-direct + token; `KT-865` bỏ `?role=` khỏi đường sản phẩm, `KT-867` làm TLS edge + loopback guard, `KT-881` chặn đường demo/host relay. Không được giữ `loopback = Local` cho bất kỳ endpoint nào mạng chạm tới được.
9. **App ngoài:** không thêm `Actor::App` trong v0.1; app chạy process riêng, sửa subtree con qua bridge có scope (thiết kế `KT-869`, cài `KT-870`), không đọc/ghi registry token, audit, hay subtree khác; nếu cần gửi action gateway thì dùng token `Agent(id)` riêng, hẹp. Đây là actor có chủ đích nhưng **chưa enforceable hôm nay** vì bridge/subtree chưa có.
10. **Ngoài v0.1:** TLS trong guest, token bền qua reboot + RTC, chống host root/TPM/remote anchor, ký/MAC audit, xoay vòng audit, `Actor::App`, scope tuỳ chọn theo node, xác thực WebAuthn/SSO.

---

## 1. Hiện trạng có bằng chứng

### 1.1. Danh tính, actor, xác thực

| Thành phần | Hiện trạng | Bằng chứng |
|---|---|---|
| `Envelope` client→gateway | Không mang `actor`; gateway gán actor theo `ClientId` đã đăng ký | `lib/vifast-ui-proto/src/msg.rs:4-5`, `:193-200`; `lib/vifast-gateway-core/src/gateway.rs:184-203`, `:416-424` |
| Actor | `Local \| Remote(u32) \| Agent(u32)` | `lib/vifast-ui-proto/src/msg.rs:116-122` |
| Guest WS | `/ws?role=remote\|agent&id=N`; `role=local`, role lạ, thiếu/hỏng id bị 403 **trước** upgrade; không token; N>0; key trùng ⇒ phần tử cuối thắng | `user/uigw/src/ws_guest.rs:15-24`, `:479-511`, `:594-669` |
| Guest WS limits | ≤3 WS client, message ≤512 B, handshake ≤1024 B, hạn handshake 1 s | `user/uigw/src/ws_guest.rs:38-49`; `user/programs/termsrv_qemu.rs:286-293` |
| Guest nội bộ | Boot tạo sẵn `ClientId` cho `Local` và **một** `Agent(1)` (serial/relay) | `user/uigw/src/lib.rs:671-678` |
| WS→gateway | Mỗi slot WS gọi `Gateway::handle_envelope(client, env)` với client của slot | `user/uigw/src/ws_guest.rs:683-703` |
| Relay host | Chỉ nhận `/ws?role=remote\|agent&id=N`; `role=local`/role lạ/thiếu id ⇒ 403 trước 101; **không token** | `tools/vifast-uigw/src/desktop_relay_cli.rs:7-11`, `:417-443`, `:455-486` |
| Hosted server | `parse_actor` đọc query; loopback + `role=local` ⇒ `Actor::Local`; role lạ ⇒ Remote; nâng cấp 101 **trước** `parse_actor`; hard-code `Remote(2)` scope điều khiển | `tools/vifast-uigw/src/server.rs:373-375`, `:1000-1019`, `:1132-1147` |
| Hosted HTTP | `/health`, `/audit` (JSONL) không xác thực; `--bind` nhận mọi địa chỉ | `tools/vifast-uigw/src/server.rs:422`, `:1167-1193`; `tools/vifast-uigw/src/main.rs:233-240` |
| Web UI | Có `select#role` (Remote#1, Remote#2, Agent#7), tự nối `/ws?role=${roleParam}`; tự xin lease nếu `Hello.actor.kind === 'Local'` | `tools/vifast-uigw/web/index.html:79-85`; `tools/vifast-uigw/web/app.js:749-750`, `:786-796` |
| Web renderer | Dữ liệu cây ghi bằng `textContent` (vd. `:60`, `:77`, `:353`, `:441`, `:507`); container chỉ xoá bằng `innerHTML=''` (`:550`, `:653`) — không chèn HTML động từ cây | `tools/vifast-uigw/web/app.js` |
| Guest-direct | Hostfwd chỉ bind `127.0.0.1`; Web nối thẳng guest, không relay | `test/boot/guest-ws-direct.sh:5-6`, `:227-234` |
| Hosted Web UI | Đã bỏ option `Local` (`D2-380`), nhưng server vẫn nhận loopback `role=local` từ bất kỳ client nào | `agent/DECISIONS.md:101`; `tools/vifast-uigw/src/server.rs:1000-1019` |

**Hệ quả:** câu "actor do gateway gán" đúng về mặt mã nguồn gateway, nhưng **danh tính kết nối** đang do client tự khai bằng query. Không có bí mật nào chứng minh client được quyền nhận actor đó. Riêng `role=local` ở guest đã bị chặn (`ws_guest.rs:499-501`), nhưng hosted loopback vẫn cho Local.

### 1.2. Policy, lease, Confirm, Local seat

- Scope mặc định (`lib/vifast-gateway-core/src/policy.rs:182-196`): `Local` toàn quyền (`can_write`, `allow_all_non_destructive`, không confirm, không rate limit); `Remote(_)` = `remote_readonly()` (`:36-46`); `Agent(_)` = `agent_default()` (`:59-91`), gồm `Terminal::run`, File `open/delete/save/rename/kill`, `Button` click/reboot/shutdown/poweroff, `List` create/mkdir/up; tên trong `default_destructive()` (`:94-115`) ⇒ `NeedsConfirm`; rate `30` action/cửa sổ cho Agent, `120` cho Remote, `0` cho Local (`:44`, `:55`, `:89`, `:201-209`). `Policy::new(120)` ở guest (`user/uigw/src/lib.rs:672`).
- **Không có phân biệt token:** mọi `Agent(id)` không có scope riêng đều rơi vào `agent_default`; `set_scope` chỉ được gọi trong test/hosted (`tools/vifast-uigw/src/server.rs:375`), không có trong đường guest.
- `Policy::evaluate` (`policy.rs:252-304`) là điểm quyết định cho `Invoke/SetValue/Key/Resize`; `Focus/Session` được xử lý trước/riêng; `handle_resize` dùng `can_resize` (`:212-224`) chứ không đi qua `evaluate`; Local `editor_save` ghi FS trực tiếp.
- Confirm: chỉ `Actor::Local` được duyệt (`gateway.rs:1007-1020`); `ConfirmRequest` chỉ phát tới client `Actor::Local` đang attach (`gateway.rs:618-630`). `PendingConfirm` giữ `client/actor/envelope/summary` nhưng **không có hạn**, và `disconnect` không dọn `pending_confirm` (`gateway.rs:72-77`, `:206-223`, `:1006-1066`). Vì vậy một phiếu của client đã ngắt/thu hồi vẫn có thể được Local duyệt sau.
- Lease: `RequestWrite` cần `scope.can_write`; Local được giành lại bất cứ lúc nào (`gateway.rs:913-986`). `ReleaseWrite`, `Detach`, `disconnect`, `tick` hết hạn đều nhả lease nhưng **không ghi audit** (`gateway.rs:206-247`, `:882-905`, `:987-1005`).
- Local seat: client `Actor::Local` được tạo trong `GuestDesktop::with_backend` (`user/uigw/src/lib.rs:677`), nhận bàn phím/màn hình native; `suppress_local_events` để Local đọc thẳng cây (trừ `ConfirmRequest`). Web/hosted không được là Local trên đường sản phẩm.
- `is_destructive_cmd` (`policy.rs:329-375`) là heuristic chuỗi (bảo thủ nhưng không phải shell parser); chính chú thích nói policy trên không phải ranh giới an ninh duy nhất (`:334-338`, `:367-369`). `Agent` mặc định vẫn có `Terminal::run`, đây là capability rộng cần cân nhắc khi cấp token.

### 1.3. Audit hiện tại

- **Định dạng VFAU v1** (`lib/vifast-gateway-core/src/audit_store.rs:7-30`): header 16 B `[magic "VFAU"][ver=1][flags][len u16][record_seq u64]`, payload, CRC32; `MAX_RECORD=512`; `flags` bit 0 = summary bị cắt ≤300 B (`:60`, `:64`), bit 1 = có hash chuỗi 32 B (`:61-63`). `record_seq` bền, khác `AuditEntry.seq` của gateway. Hash: `SHA256("vifast-audit-chain-v1" || prev_hash || header16 || payload_fields)`; genesis 32 byte 0 (`:21-26`, `:249-256`). Bản ghi legacy không bit 1 vẫn đọc nhưng không nối chuỗi.
- **Ghi bền**: `FssrvAuditStore::open` mở/tạo `/audit.log`, `stat`, `recover`; `corrupt > 0` ⇒ `Err(Tamper)` (`user/uigw/src/audit_fs.rs:100-136`). `append` encode stack (0 heap), ghi tại EOF, `sync(fd)`; chỉ cập nhật `tail_hash`/`next_seq` sau `sync` (`:145-183`).
- **Cài sink**: `termsrv_audit::attach_audit` mở store rồi `Policy::set_audit_sink`; sink append rồi đẩy marker `audit-durable seq=<n> ok=1|0` vào ring 16 (`user/programs/termsrv_audit.rs:241-247`, `:315-342`). Thứ tự `record_audit` là `sink(&entry)` **trước khi** gateway phát `Ack` (`policy.rs:317-322`; `gateway.rs:1100-1115`).
- **Nguồn sự kiện hiện có**: Allowed, PendingConfirm, Confirmed, ConfirmDenied, Rejected(app_err/reason), LeaseGranted; Rejected có bảng mã 11 mục (`audit_store.rs` `REJECT_CODES`).
- **Thiếu/không đủ**:
  - `Resize` thành công không audit (cố ý để 0 cấp phát; ghi trong chú thích `gateway.rs:639-652`).
  - `Local` lưu Editor ghi thẳng `write_file` qua backend, **không** qua policy/audit (`user/uigw/src/lib.rs:1205-1269`, nhất là `:1258-1269`).
  - `ReleaseWrite`/lease hết hạn/ngắt kết nối/preempt không audit (§1.2).
  - Không có sự kiện vòng đời token (mint/revoke) vì chưa có token.
  - **Fail-soft**: map/hở store lỗi ⇒ không cài sink, desktop vẫn chạy và nhận ghi với audit chỉ còn RAM (`termsrv_audit.rs:19-21`, `:317-319`); lỗi `write`/`sync` trong sink bị nuốt, chỉ in marker `ok=0` (`:327-336`). Hệ quả: `Tamper` lúc boot **không** chặn ghi, và lỗi đĩa giữa ca ghi vẫn có thể được Ack.
  - Backend chạy trước rồi mới ghi audit (`gateway.rs:1080-1109`): nếu crash giữa hai bước, hiệu ứng đã xảy ra mà chưa có record bền — cửa sổ còn lại (xem §4.6).
  - RAM audit là `Vec<AuditEntry>` không giới hạn, clone mỗi entry (`policy.rs:155-158`, `:317-322`), trên desktop heap 64 KiB (`user/uigw/src/lib.rs:673`; `KT-862` đang REVIEW).
  - `summarize` đưa nguyên `arg:?` vào `summary` (`gateway.rs:1219-1228`), nên `save` có thể đưa nội dung tệp vào audit trước khi cắt 300 B; `Policy.audit` giữ bản đầy đủ.
- **Bảo vệ `/audit.log`**: chỉ lớp Files của uigw ẩn/chặn (`user/uigw/src/files_fs.rs:53-56`, `:146-177`; `user/uigw/src/lib.rs:223-230`). `fssrv` **không** có luật đường dẫn cho `/audit.log`: `unlink`/`rename` vẫn chạy (`user/fssrv/src/server.rs:350-380`), `open` chỉ miễn bump generation (`:204-248`). Shell/FS client ngoài lớp Files có thể chạm tệp này. Cần quyết định (xem D-10).
- **Giới hạn đã ghi nhận**: hash-chain không phát hiện cắt đuôi nếu không có head ngoài; không phát hiện ghi lại toàn bộ tệp bằng chuỗi hợp lệ mới; bản legacy không nối chuỗi (`agent/JOURNAL/kt847-hash-chain-20261218.md:40-41`). Không có `truncate`/atomic rename trong `fs.vidl`; `audit.log` tăng theo mỗi record/hash (xem nhật ký KT-847; task này không đo).
- **Marker hiện có** (giữ nguyên): `# [UIGW] audit-recover records=<n> torn=<0|1> corrupt=<n>` (`user/programs/termsrv_qemu.rs:1183-1195`), `# [UIGW] audit seq=... op=... decision=...`, `# [UIGW] audit-durable seq=<n> ok=1|0`, `# [UIGW] stats audit=...`. `test/boot/audit-persist.sh` khớp các mẫu này với 10 TAP; `desktop-sync.sh` kiểm thứ tự audit marker. Vì vậy **không đổi** các dòng marker cũ; marker head mới phải tách dòng riêng.
- **Host parser vs CLI**: hiện chỉ harness đọc `/audit.log` và kiểm CRC/chain trong script (`test/boot/audit-persist.sh`, theo KT-847). Chưa có CLI verifier dùng anchor store; chưa có head/checkpoint ngoài.

### 1.4. Web, relay, host proxy

- Web là **client không tin cậy**: nó nhận cây và gửi `Envelope`; server phải kiểm mọi thứ. Renderer hiện dùng `textContent` (không chèn HTML từ label/value), nhưng client vẫn có thể bị lừa bởi nội dung cây (prompt injection) hoặc bị host serve JS độc hại.
- Web hiện tự chọn vai bằng `select#role`; đây là UI của đường dev. Trên đường sản phẩm, vai phải suy ra từ token; bỏ selector và mọi logic `Hello.actor.kind === 'Local'` tự xin lease (`app.js:791`), vì Web không bao giờ được là Local.
- Host proxy/edge (khi có) là điểm TLS dev preview: nó thấy/ghi log traffic, có thể bị lỗi/lừa; **không được** là nơi quyết định actor, scope, Confirm, hay audit. Guest vẫn phải xác thực token và policy. `KT-867` sẽ làm TLS edge + loopback guard; trong v0.1 không có TLS trong guest.
- Hosted server hiện bind mặc định loopback (`main.rs:233`) nhưng `--bind` nhận mọi địa chỉ (`server.rs:422`), và các endpoint `/audit`, `/health` không auth. Nếu chạy hosted server trên máy có trình duyệt khác, **một trang web bất kỳ** có thể mở `ws://127.0.0.1:8787/ws?role=local` và trở thành `Local` (chỉ cần loopback + không token + không kiểm Origin). Đây là lý do phải bỏ `loopback=Local` khỏi mọi đường sản phẩm, không chỉ thêm loopback guard.
- Relay trước đây là đường Web qua host; `D2-387`/`KT-859`/`KT-881` chuyển sang guest-direct và gỡ relay khỏi đường sản phẩm. Trong giai đoạn chuyển, relay vẫn không token — coi là dev-only, không bind ngoài loopback.

### 1.5. RNG, thời gian, tài nguyên

- **Không có CSPRNG trong ảnh `product-desktop`**: `product-desktop = ["product-general", "vifast-plat-riscv64/desktop"]` (`kernel/vifast-kbin-riscv64/Cargo.toml:109`), tách khỏi `product-rng` (`:176`). QEMU của `guest-ws-direct.sh` chỉ có blk/net/gpu/keyboard, không có `virtio-rng-pci` (`test/boot/guest-ws-direct.sh:227-234`). `vifast-rngsrv` (U-mode, `virtio-rng`) tồn tại (`user/rngsrv/src/dev.rs:639-660`) nhưng chưa nối vào ảnh desktop.
- **ABI**: `spec/abi.toml` chỉ có syscall 0..15, dải 16..31 reserved (`:188-210`); không có syscall entropy/getrandom. `kernel/vifast-core/src/entropy.rs:36-41` tự ghi nợ: hàm trộn **không phải CSPRNG đã được đánh giá**, nên không dùng nguyên trạng cho token bảo mật.
- **Thời gian**: chỉ có `ClockRead` đơn điệu (syscall 11, ns); không có RTC/wall-clock đáng tin. Token hạn dùng trong v0.1 phải tính theo tick đơn điệu kể từ boot, không theo giờ tuyệt đối; reboot reset/không còn token (nếu token RAM-only).
- **Tài nguyên**: desktop heap 64 KiB (ghi chú `user/uigw/src/lib.rs:673`; `KT-862` free-list đang REVIEW). Audit hiện giữ toàn bộ trong RAM; marker ring 16; thêm token registry/head marker/audit event phải có trần cố định và phép đo (không nới hằng, không bịa số). Token + head tag + audit events làm tăng áp lực heap/băng thông serial.

---

## 2. Threat model

### 2.1. Tài sản

| Mã | Tài sản | Vì sao quan trọng | Hỏng thì sao |
|---|---|---|---|
| A1 | **Local seat** (bàn phím/màn hình native, quyền duyệt Confirm, cấp/thu hồi token, preempt lease) | Gốc tin cậy duy nhất của OS trong v0.1 | Kẻ tấn công chiếm được ⇒ toàn bộ ranh giới chính sách sụp |
| A2 | **Token/registry** (hash, actor, scope, hạn, trạng thái) và bí mật pairing | Chứng minh actor Remote/Agent; token bị lộ = mạo danh đến khi thu hồi/hết hạn | Ghi/xoá/đọc trái phép; audit sai danh tính |
| A3 | **Dữ liệu người dùng trong guest** (tệp, nội dung preview, terminal, clipboard) | Bí mật + toàn vẹn công việc | Đọc trộm, sửa/xoá, mất dữ liệu |
| A4 | **Cây UI + luồng sự kiện** (Snapshot/Upsert/Remove/Lease/Ack/Rejected/ConfirmRequest/Hello) | Client chỉ thấy cây này và phải tin nó phản ánh trạng thái thật | Giả mạo UI, lừa Local duyệt nhầm, lệch trạng thái |
| A5 | **Quyền thực thi action** (lease, policy, Confirm, backend) | Ngăn ghi trái phép và tự duyệt phá huỷ | Vượt scope, xoá/ghi/khởi động lại trái phép |
| A6 | **Audit log + head/anchor + verifier** | Bằng chứng truy trách nhiệm; phát hiện sửa/cắt/cuộn | Xoá dấu vết, che hành vi, bằng chứng giả |
| A7 | **Tính sẵn sàng** (gateway, 3 slot WS, heap, FS, serial) | Người dùng phải làm việc được; Local phải duyệt được | DoS, treo desktop, mất khả năng thu hồi |
| A8 | **RNG / nguồn entropy** | Token, head tag phải không đoán được | Token đoán được/trùng; giả mạo head |
| A9 | **Host proxy / static Web / anchor store** | Phân phối UI, TLS edge, lưu head ngoài | Chèn JS lừa Web, đọc token, sửa anchor |
| A10 | **Đồng hồ tick + boot identity** | Hạn token/confirm, buộc token vào phiên seat | Token sống quá hạn, replay qua boot/seat khác |

### 2.2. Actor

| Actor | Kênh / vị trí | Mức tin cậy | Quyền hiện tại | Quyền đích v0.1 |
|---|---|---|---|---|
| **Local seat** | Bàn phím + màn hình native trong guest (hoặc console do `KT-855` chốt); client `Actor::Local` nội bộ | **Tin cậy — root của v0.1** | Toàn quyền action, duyệt Confirm, giành lease, nhận ConfirmRequest | Như hiện tại + **duy nhất** cấp/thu hồi token; không bao giờ qua mạng; không có token Local |
| **Remote** | WS guest-direct/edge (mạng) | Không tin cậy; phải xác thực | `Remote(1)` mặc định chỉ đọc; `Remote(2)` chỉ hosted mới có scope control | Token `Remote(id)` mặc định chỉ đọc; nếu Local cấp rõ `remote_control` thì ghi được nhưng mọi phá huỷ vẫn cần Local Confirm |
| **Agent** | WS/CLI từ mạng, hoặc Agent process trên host | Không tin cậy; có thể bị prompt-inject | `Agent(id)` **mặc định scope ghi** (`agent_default`), tuỳ action/confirm heuristic | Chỉ với token do Local cấp; scope hẹp cố định; không tự duyệt; không thành Local; lease/rate theo actor |
| **App ngoài** | Process riêng trong guest (chưa có; `KT-869/870/872`) | Không tin cậy một phần (code app) | Chưa có bridge/subtree | Chỉ sửa subtree con được cấp; không sửa Confirm/System/app khác; không đọc token/audit/registry; không có `Actor::App` trong v0.1 |
| **Web** | Trình duyệt; JS + DOM là client UI | Không tin cậy (code tải từ host/edge + nội dung cây) | Đang tự chọn `role` trong query; có thể là Local ở hosted loopback | **Không phải actor**; xác thực bằng token Remote/Agent; không có quyền Local; không nhận/duyệt ConfirmRequest; renderer chỉ hiển thị text |
| **Host proxy / edge** | Reverse proxy TLS dev preview, static host, relay (nếu còn dev) | Bán tin cậy — **không phải nguồn thẩm quyền** | Hiện relay/hosted đọc/ghi frame, cung cấp static, không auth | Chỉ chuyển byte/static/TLS; không quyết actor/scope/Confirm/audit; không cấp token; không ghi anchor store; không log token; bị bỏ khỏi ảnh sản phẩm nếu là relay |
| **Host operator / serial console** | QEMU/người vận hành host, serial input | Tin cậy ở mức host (đọc được đĩa/bộ nhớ guest) | Relay serial hiện dùng `Agent(1)`; hosted loopback Local | Chỉ ở đường dev; không có đường mạng tới Local/Agent(1); host root ngoài mô hình phòng thủ |
| **Kẻ tấn công mạng** | Bất kỳ ai tới được cổng WS/HTTP; MITM nếu không TLS; có thể replay token bắt được | Không tin cậy | Hiện tự nhận `Agent(id)`/`Remote(id)` nếu tới được `/ws` | Không token ⇒ không actor; token sai/hết hạn/thu hồi bị từ chối trước 101; rate/giới hạn slot; TLS edge cho non-loopback (`KT-867`) |
| **Kẻ tấn công sửa đĩa offline / app độc hại trong guest** | Sửa `/audit.log`, token, hoặc chạy code trong process app | Không tin cậy (trừ TCB) | Có thể sửa/ xoá audit.log nếu có quyền FS; app chưa sandbox xong | Chain + anchor ngoài phát hiện sửa/cắt/cuộn; audit fail-closed; app bridge scope (tương lai) |
| **TCB guest** | Kernel + `termsrv`/`fssrv`/`netsrv`/`uigw` | Tin cậy | Nắm toàn bộ policy, audit, RNG, UART | Nằm ngoài mô hình: chiếm TCB = thua (không cam kết chống) |

### 2.3. Ranh giới tin cậy

```
 [Local seat: bàn phím/màn hình native] ──(trong process, ClientId nội bộ)──► Actor::Local
                                                                                │
 [Web browser] ──token; wss/ws──┐                                              ▼
 [Agent/CLI] ───token; ws───────┼──► [Host proxy/TLS edge (KT-867, dev)] ──► hostfwd 127.0.0.1 ──► [netsrv TCP]
 [Kẻ tấn công mạng] ──(không token)───────┘                                       │
                                                                                   ▼
                                                                       [WsHub: 3 slot, parse token] ──► Actor::Remote/Agent
                                                                                   │
 [App ngoài (tương lai)] ──bridge subtree scope───────────────────────────────────┤
                                                                                   ▼
                                                             [Gateway + Policy + Confirm + Audit]
                                                                │                  │
                                                  [Token registry + RNG]   [fssrv /audit.log]
                                                  (chỉ Local mint/revoke)         │
                                                                                   ▼
 [Host anchor store] ◄── audit-head marker (serial, tag boot) ── [termsrv]   [đĩa guest]
        ▲                                                                          │
        └──────────── verifier CLI đọc anchor + audit.log (host-only) ◄───────────┘

 [Host serial console] ──serial COBS──► (legacy Agent(1) + relay; chỉ dev, phải bỏ khỏi sản phẩm)
```

- **B1 — Local native ↔ guest TCB:** tin cậy hoàn toàn; không có mạng, không có token. Bất kỳ đường nào cho phép mạng chạm tới Local (hosted loopback, `role=local`) là **vi phạm ranh giới**.
- **B2 — Mạng ↔ guest WS:** không tin cậy; mọi byte phải qua token + parser chặt. Nếu không TLS ở edge (`KT-867`), token là bearer clear-text — chỉ chấp nhận loopback/dev preview.
- **B3 — Client ↔ guest protocol:** `Envelope`/`Event` là dữ liệu không tin cậy; gateway không tin bất kỳ trường nào client gửi làm danh tính/thẩm quyền.
- **B4 — Guest TCB ↔ app ngoài (tương lai):** capability kernel + subtree bridge; app không có UART/registry/audit cap; app chết gỡ subtree (`KT-870`).
- **B5 — Guest ↔ host:** host operator tin cậy ở mức root (đọc/sửa được đĩa, serial, bộ nhớ); **host proxy/edge** là thành phần riêng, không được tin để quyết sách. Anchor store phải ở tầng host launcher/harness (không do edge proxy ghi). Host root nằm ngoài mô hình: nếu host root bị chiếm, mọi bảo đảm trong guest đều mất.
- **B6 — Đĩa guest ↔ audit/anchor:** `/audit.log` có thể bị sửa bởi app/FS client/đĩa offline; anchor ngoài + chain + verifier là ranh giới phát hiện. Verifier và anchor không được nằm trên đĩa guest.

### 2.4. Luồng dữ liệu Web ↔ guest

1. **Static Web:** `index.html`/`app.js`/`proto.js` do host static hoặc edge phục vụ (guest-direct: host chỉ static, `KT-859`). Nội dung này không nhạy cảm nhưng **toàn vẹn** quan trọng: JS độc hại có thể đọc token người dùng nhập. Host/edge là bán tin cậy.
2. **Kết nối:** Web mở `wss://…` (edge TLS nếu có) hoặc `ws://127.0.0.1:<port>/ws` (loopback dev). Token đi trong handshake (đề xuất header/subprotocol; xem §3.1). Web **không** gửi `role`, `id`, `scope`, `actor`. Query lạ bị từ chối, không fallback.
3. **Xác thực:** guest parse handshake → kiểm token (hash, hạn, thu hồi, boot/seat) → gán actor/scope từ registry → `Gateway::connect(actor)` → `Hello { client, actor }`. Chỉ khi token hợp lệ mới có `101`, `Hello`, slot sống. Lỗi ⇒ 401/403 trước 101, không có Hello, không tạo client, đóng ngay, không tiết lộ lý do chi tiết cho client.
4. **Xuống client:** `Snapshot`/`Upsert`/`Remove`/`Lease`/`Ack`/`Rejected` theo `Delivery.client`. **`ConfirmRequest` chỉ tới Local** (`gateway.rs:618-630`); Web/Remote/Agent không bao giờ nhận. Do đó Web không có màn hình duyệt Confirm trong đường sản phẩm; Local duyệt trên native seat.
5. **Lên guest:** `Envelope { action_id, expected_version, action }` không có actor. Policy/lease/rate/version/dedupe/confirm áp dụng theo actor của token. Action ghi cần writer lease; chỉ một client ghi một lúc; Local preempt được.
6. **Dữ liệu rời guest:** cây UI có thể chứa terminal, preview tệp, tên/nhãn do app/agent tạo — tất cả là dữ liệu nhạy cảm với client đã xác thực. Token **không bao giờ** nằm trong cây/Event/audit; Web không nên lưu token vào `localStorage` (chỉ giữ trong bộ nhớ trang, xoá khi rời trang; nếu dùng fragment URL thì `history.replaceState` xoá ngay sau khi đọc).
7. **Audit:** gateway ghi audit cho action (sink trước Ack); head marker phát ra serial (host), **không** gửi cho client. Host verifier đọc `/audit.log` từ đĩa + anchor; Web/Agent không có đường đọc audit (khác `/audit` host dev hiện tại — phải bỏ khỏi đường sản phẩm).

### 2.5. Pairing (qua Local)

**Nguyên tắc:** pairing là thao tác **chỉ Local** (internal API của guest, không phải `Action`/`SessionOp`/HTTP endpoint). Không có endpoint mạng nào mint/claim token; không có `?pair=`. Kẻ tấn công mạng không thể bắt đầu pairing; chỉ có thể trình token đã được Local cấp.

Luồng đề xuất:

1. **Local mở màn hình Pairing** (native; nếu `KT-855` chọn console thì là giao diện console local, vẫn không qua mạng). Chọn:
   - loại actor: `Remote` (mặc định chỉ đọc) hoặc `Agent` (scope hẹp);
   - nếu `Remote`: tuỳ chọn "điều khiển" (chỉ khi Local bật rõ) — `remote_control` vẫn cần Confirm cho phá huỷ;
   - `Agent`: scope profile cố định (`agent_default` hoặc profile hẹp hơn; không tự chọn từng action ở v0.1 trừ khi Agent 0 chốt);
   - hạn dùng (mặc định đề xuất `[TK]`: Agent/Remote 1 h, Remote-control 15 phút, trần 24 h; Local có thể chọn ngắn hơn; tính theo tick đơn điệu).
2. **Guest mint** (trong TCB): RNG CSPRNG lấy ≥32 B `[TK]` → token (mã hoá base64url, tiền tố phiên bản); tính hash có domain separation; cấp `actor_id` **do guest cấp** (không từ client), đảm bảo không trùng actor đang có (đặc biệt `Agent(1)` nội bộ — xem D-13), lưu record `{token_id, actor, scope_profile, created_tick, expires_tick, token_hash, state=Active}` trong registry RAM có trần cố định; **không lưu plaintext**. Plaintext chỉ hiển thị **một lần** trên Local seat. Nếu RNG vắng/lỗi ⇒ từ chối pairing (fail-closed), không có token yếu/thay thế.
3. **Chuyển token ngoài băng:** người dùng đọc từ Local seat và nhập vào:
   - Web: ô nhập token (hoặc fragment `#token=…` được JS đọc rồi xoá khỏi thanh địa chỉ); Web mở WS với token trong subprotocol (xem §3.1); không lưu localStorage, không gửi query;
   - Agent/CLI: token qua biến môi trường/tệp quyền hạn chế hoặc nhập tương tác; không truyền qua argv nếu tránh được (argv lộ trong process list — khuyến nghị), trình qua `Authorization: Bearer`.
4. **Kết nối:** client trình token trong handshake; guest kiểm §3.4; nếu hợp lệ gán actor/scope; nếu không từ chối trước 101.
5. **Thu hồi/kết thúc:** Local chọn "thu hồi" (theo token hoặc thu hồi tất cả): xoá/đánh dấu record; đóng mọi WS đang dùng token; nhả lease nếu token đó giữ; huỷ mọi pending Confirm của token/actor; ghi audit. Token hết hạn theo tick được xử lý tương tự (khi `tick`/handshake/action tới hạn). Reboot: registry RAM mất, boot tag mới ⇒ mọi token cũ vô hiệu (v0.1 ephemeral).
6. **Lỗi/thành công:** pairing lỗi (registry đầy, RNG lỗi) không phát token; mã lỗi hiển thị trên Local, không gửi mạng; không log plaintext/hash ra serial/audit.

**Không làm trong v0.1:** pairing code ngắn đổi qua mạng, token bền qua reboot, pairing từ xa không có Local, tự đăng ký của Agent/Web.

---

## 3. Token / scope / actor — ma trận và giao thức

### 3.1. Định dạng token, lưu trữ, vận chuyển

- **Entropy:** ≥32 byte CSPRNG `[TK]` (256-bit) cho mỗi token; không dùng thời gian, PID, địa chỉ heap, bộ đếm, hay hash của dữ liệu công khai. Mã hoá: tiền tố `vf1_` + base64url không padding (ký tự an toàn cho HTTP header/subprotocol). Độ dài dưới trần handshake hiện tại (`WS_HANDSHAKE_MAX=1024` B — cần kiểm lại khi thêm header) `[TK]`.
- **Hash lưu:** `SHA256("vifast-token-v1" || token)` (domain separation; giữ 32 B); so sánh **constant-time**; không lưu plaintext trong registry, tệp, audit, log, cây UI, môi trường process khác. Nếu sau này token được lưu đĩa (ngoài v0.1) thì chỉ lưu hash + metadata, tệp ẩn/bảo vệ như audit.
- **Record registry RAM v0.1:** `token_id` (u64 không bí mật), `actor` (`Remote(id)`/`Agent(id)`; **không bao giờ** `Local`), `scope_profile` (con trỏ tới profile cố định hoặc bản sao scope hẹp), `created_tick`, `expires_tick`, `state` (Active/Revoked; hết hạn suy ra từ tick), `token_hash[32]`, nhãn tuỳ chọn do Local đặt. Trần số token `[TK]` (đề xuất 8–16; hết chỗ ⇒ từ chối pairing, không evict token đang Active; đo trong KT-865/863).
- **Actor ID:** do guest cấp; không nhận từ query/header/payload. Cấp phát không trùng actor đang sống; `Agent(1)` nội bộ của serial relay phải được **reserve** hoặc bỏ hẳn (D-13), nếu không sẽ chung actor/rate/scope/audit với token. Sau khi KT-881 gỡ relay/Agent(1), namespace token có thể bắt đầu từ 1.
- **Vận chuyển:**
  - **Agent/CLI:** `Authorization: Bearer vf1_<…>` trong HTTP Upgrade. Parser hiện không giữ header này (`lib/vifast-net/src/ws.rs:399-521` chỉ đọc `Sec-WebSocket-Key/Version/Upgrade/Connection`); phải bổ sung field + kiểm trùng header.
  - **Web (trình duyệt không đặt được `Authorization` trên `WebSocket`):** `Sec-WebSocket-Protocol: vifast-ui, vifast-token.vf1_<…>`; server chọn/echo `vifast-ui` (RFC 6455 yêu cầu server chọn subprotocol nếu client gửi). Cần bổ sung parse `Sec-WebSocket-Protocol` và tham số chọn subprotocol khi viết 101 (`lib/vifast-net/src/ws.rs`, `tools/vifast-uigw/src/ws.rs`, guest `ws_guest.rs`). Token không bao giờ trả lại trong response.
  - **Không nhận token trong query** (D-02): query dễ lọt vào log proxy/lịch sử; parser hiện dễ `?token=` nhưng đây là nợ bảo mật. Nếu Agent 0 chọn query để giảm scope KT-865, phải ghi rõ rủi ro và cấm log query; đề xuất không chọn.
  - **Bỏ hẳn** `?role=`/`?id=` trên đường sản phẩm; strict parser: path đúng `/ws`, query rỗng (hoặc chỉ tham số không bí mật nếu sau này có); header token trùng/lạ ⇒ từ chối; không "last wins".
- **Scope profile:** scope do registry/Local quyết, không do client. `ActorScope` hiện có (`can_write`, `allow_all_non_destructive`, `allowed_actions`, `confirm_actions`, `rate`) đủ để biểu diễn; KT-865 cần đăng ký scope theo token (`Policy::set_scope(actor, scope)`) và **không** dựa vào hard-code `Remote(2)` của hosted. Profile v0.1 đề xuất: `remote_readonly`, `remote_control` (chỉ Local bật), `agent_default` (thu hẹp tuỳ chọn nếu có). Không cho client chọn profile/action trong handshake.
- **Token TTL & hạn:** dùng tick đơn điệu của guest (`ClockRead` → `termsrv` 10 Hz; `GuestDesktop::tick`). Kiểm tại handshake **và** khi tick/action (không chỉ lúc kết nối). Hết hạn ⇒ đóng mọi kết nối của token, nhả lease, huỷ pending confirm, audit. Không dùng giờ tuyệt đối/RTC; token RAM-only nên reboot tự vô hiệu (boot tag/registry). `[TK]` mặc định như §2.5; Local chọn được ngắn hơn; trần 24 h `[TK]`.
- **Thu hồi:** Local-only; có hiệu lực tức thì cho handshake mới và kết nối đang sống; xem §3.5.
- **Binding Local/seat:** token không bao giờ là Local; actor type cố định trong record; mọi token thuộc boot/seat hiện tại (registry RAM + boot tag); token từ boot/seat khác bị từ chối (mặc định). Nếu sau này token bền qua reboot, phải thêm `seat_id` ổn định + bảo vệ tệp + RTC/epoch (ngoài v0.1).
- **Chống giả mạo:** xem §3.4; tóm tắt: hash-only at rest, constant-time, strict parser, pre-101, không role/query, actor/scope server-side, default-deny cho actor chưa đăng ký, không oracle.

### 3.2. Ma trận token/scope/actor

| Chủ thể / token | Cấp phát | Lưu & binding | Scope (policy) | Vận chuyển | Hết hạn | Thu hồi | Chống giả mạo / audit |
|---|---|---|---|---|---|---|---|
| **Local seat** | Không token; client nội bộ trong guest | Không lưu đĩa; `ClientId` nội bộ; không serialize | Toàn quyền: `can_write`, `allow_all_non_destructive`, không rate (`policy.rs:186-193`); duyệt Confirm | Trong process (native) | Không có TTL (theo boot) | Không áp dụng; Local có thể preempt lease | Không có đường WS trả `Actor::Local`; `role=local` bị 403 ở guest; hosted loopback phải bỏ; mọi thứ Local làm được audit (trừ khi quyết định miễn) |
| **Remote read-only** (`Remote(id)`) | Chỉ Local | Registry RAM: hash + actor + profile + TTL; actor id do guest cấp | `remote_readonly()` (`can_write=false`; mọi write bị `Deny` vì không xin được lease/không `can_write`; rate 120) | `Authorization: Bearer` hoặc subprotocol Web; strict handshake | TTL tick; kiểm handshake + tick/action | Local thu hồi: đóng mọi kết nối token, audit | Không còn `?role/id`; token giả/hết hạn/thu hồi bị từ chối trước 101; hash constant-time; không log token |
| **Remote control** (`Remote(id)`) | Chỉ Local, bật rõ "điều khiển" | Như trên, profile `remote_control()` (`can_write=true`, `allow_all_non_destructive`, rate 120) | Ghi được non-destructive; phá huỷ cần Local Confirm; không Confirm/token | Như trên | Như trên | Như trên | Như trên; Local luôn preempt được; audit mọi write/confirm |
| **Agent** (`Agent(id)`) | Chỉ Local | Như trên; profile `agent_default` hoặc hẹp hơn; rate 30; `Agent(1)` nội bộ reserve/remove | Chỉ action trong allowlist + Confirm cho `default_destructive`; `SetValue/Key` mặc định bị từ chối; `Resize` hiện cho phép nếu `can_write` (xem D-12); không Confirm, không mint/revoke | Như trên | TTL; kiểm handshake + tick/action | Như trên; huỷ pending confirm | Không thành Local; không tự duyệt; submit token hẹp; audit actor `agent:id`; rate theo actor |
| **App ngoài** (v0.1 chưa có) | Không token từ v0.1; nếu cần gửi action gateway: Local cấp token `Agent(id)` riêng | Bridge process/capability (KT-869/870) | Chỉ subtree con được cấp + không Confirm/System/app khác; không đọc registry/audit | Bridge nội bộ (không WS trừ khi có token) | Theo token/bridge | Gỡ subtree khi app chết / Local thu hồi | `KT-869/870/872`; threat cross-app test; **không** thêm `Actor::App` trong v0.1 (D-11) |
| **Web** | Không phải actor, không tự cấp token | Nhận token Remote/Agent do người dùng nhập; chỉ giữ trong bộ nhớ tab | Theo token; mặc định Remote read-only; **không bao giờ Local/Confirm** | Token trong subprotocol; TLS edge nếu non-loopback | Theo token | Theo token | Bỏ selector role; server không tin Web; `ConfirmRequest` không gửi tới Web; renderer `textContent`; không localStorage; host static tin cậy |
| **Host proxy / TLS edge** | Không cấp token, không phải actor | Không lưu token/registry; không ghi anchor store | Không quyết scope/Confirm/audit; chỉ forward static/byte | TLS terminate (dev preview KT-867) | Không áp dụng | Không áp dụng | Không log Authorization/subprotocol; không chèn role/actor; guest vẫn enforce token; bị bỏ khỏi sản phẩm nếu là relay |
| **Serial/host console** | Không token | Host operator; legacy `Agent(1)` và hosted Local | Dev: `Agent(1)` (scope agent), hosted Local (toàn quyền) | Serial COBS / loopback | Không | Không | **Chỉ dev**; phải bỏ/ khoá khỏi đường sản phẩm (D-05, D-13); không có đường mạng tới serial |
| **Kẻ tấn công mạng (chưa xác thực)** | Không | — | Không có actor; chỉ thấy 401/403/503 | Query/role/token giả | — | — | Không 101/Hello/client; không oracle; bounded handshake/slot; rate giới hạn; nếu không TLS thì không chống MITM/replay token (dùng TLS edge + TTL/thu hồi) |

### 3.3. Ma trận quyền theo action (đích v0.1; `Allow`/`Confirm`/`Deny`)

| Action / quyền | Local | Remote read-only | Remote control | Agent (`agent_default`) | App ngoài (tương lai) | Web (theo token) |
|---|---|---|---|---|---|---|
| Đọc cây / `Attach` / `Focus` | Allow | Allow | Allow | Allow | Subtree của app | Theo token (mặc định Allow) |
| `RequestWrite` lease | Allow (preempt) | Deny | Allow (nếu lease trống/xin được) | Allow | Không qua lease gateway | Theo token |
| `Invoke` non-destructive | Allow | Deny | Allow (nếu lease) | Chỉ allowlist (`Terminal::run`, `List create/mkdir/up`, `ListItem open/delete/kill/save/rename`, `Button click/reboot/shutdown/poweroff`) | Chỉ action/subtree manifest | Theo token |
| `Invoke` phá huỷ (`delete/rm/kill/reset/reboot/shutdown/save/rename/mv/write/truncate`…) | Allow (Local là người duyệt) | Deny (không lease) | **Confirm** (Local) | **Confirm** (Local) | Cấm/vượt quyền (bridge từ chối) | Theo token, không tự duyệt |
| `SetValue` / `Key` | Allow | Deny | Allow | **Deny** mặc định (không có `set/key` trong allowlist; trừ khi profile riêng) | Chỉ field/subtree được cấp | Theo token |
| `Resize` | Allow (cần lease) | Deny (`can_write=false`) | Allow (cần lease) | Allow hiện tại nếu `can_write`; cần D-12 xác nhận | Không | Theo token |
| `Confirm` | **Allow (duy nhất)**; ticket của mình/đang chờ | Deny | Deny | Deny | Cấm | Deny |
| Mint / revoke / list token | **Chỉ Local internal API** | Deny | Deny | Deny | Cấm | Cấm |
| Đọc audit / head | Local/host verifier | Không | Không | Không | Không | Không (trừ khi Local cấp quyền riêng post-v0.1) |
| Ghi `/audit.log` | Chỉ audit sink | Không | Không | Không | Không | Không |

Ghi chú: mọi action ghi vẫn cần **writer lease** (`Action::is_write()`; `gateway.rs:510-523`); `Local` preempt được (`gateway.rs:942-945`); rate limit theo actor (không nhân theo số kết nối/tab); một token nhiều kết nối chia sẻ cùng actor/rate/audit; Local thu hồi token đóng tất cả.

### 3.4. Kiểm xác thực và chống giả mạo (bắt buộc thứ tự)

1. **Trước 101:** kiểm HTTP Upgrade (GET, version 13, Upgrade/Connection), path `/ws`, query rỗng (từ chối `role/id/token/...`), parse header token theo whitelist; từ chối header trùng/không hợp lệ; không `101` nếu chưa xong. (Hiện hosted nâng cấp trước `parse_actor` — `server.rs:1142-1145`; guest làm đúng thứ tự `ws_guest.rs:606-648`.)
2. **Trước `Gateway::connect`:** tìm token **bằng hash** trong registry; kiểm `state=Active`, `expires_tick > now_tick`, actor không phải Local, actor id tồn tại/không trùng, boot/seat khớp. Sai bất kỳ bước nào ⇒ 401/403 generic, đóng sau khi gửi response, **không** tạo `ClientId`, không `Hello`, không audit entry không có actor (xem §4.2), tăng counter nội bộ.
3. **Gán actor/scope:** chỉ từ record; gọi `Policy::set_scope(actor, scope)` nếu chưa có; không merge scope từ client; nếu hai token trùng actor ⇒ từ chối cấp token từ đầu (D-13).
4. **Sau khi kết nối:** mỗi tick/action kiểm token còn Active (Local thu hồi/hết hạn ⇒ đóng kết nối, huỷ pending confirm, nhả lease). `Envelope` không có actor; mọi trường client gửi chỉ là dữ liệu (`expected_version`, `action_id`, `node`, `value`).
5. **Không oracle:** cùng một kiểu từ chối cho token sai/hết hạn/thu hồi/không tồn tại; không echo token/hash; không ghi token vào log lỗi; thời gian so sánh không phụ thuộc vị trí khác biệt (constant-time).
6. **Local không giả được:** `Actor::Local` chỉ được tạo trong process guest/native; WS không bao giờ trả Local; hosted/loopback/local phải bị loại khỏi đường sản phẩm; `ConfirmRequest` chỉ Local; `Hello`/`Lease`/`Snapshot` chỉ phát từ gateway tin cậy, không do client dựng.
7. **Default-deny:** actor chưa đăng ký/không có token ⇒ không kết nối; `scope_for` không được fallback `agent_default` cho actor mạng lạ trong đường sản phẩm (xem D-12). `Local` mới là fallback toàn quyền.
8. **Ràng buộc parser/DoS:** `WS_MAX_CLIENTS=3`, `WS_MAX_MESSAGE=512`, `WS_HANDSHAKE_MAX=1024`, hạn handshake 1 s (`ws_guest.rs:38-49`; `termsrv_qemu.rs:293`); từ chối sớm, đóng slot; không để kết nối chưa xác thực giữ slot vô hạn; rate/counter nội bộ; không dùng slot của token hợp lệ cho kẻ spam (nếu đầy, trả 503/fail-closed).

### 3.5. Vòng đời token, thu hồi, hết hạn

```
           Local mint (RNG ok)                  Local revoke / hết hạn tick / reboot
   ∅ ───────────────────────────────► Active ─────────────────────────────────────► (∅ hoặc Revoked)
                                          │
                                          ├─ WS handshake token hợp lệ → ClientId gắn token_id
                                          ├─ tick: expires_tick <= now → đóng mọi client token_id,
                                          │        nhả lease, huỷ pending confirm, audit
                                          └─ Local revoke: tương tự, + đánh dấu/ xoá record, audit
```

- **Cấp phát:** chỉ Local internal API; mọi cấp phát thất bại (RNG lỗi, registry đầy, id trùng) ⇒ không có token; hiển thị lỗi trên Local.
- **Thu hồi:** tức thì cho mọi kết nối mang `token_id`; không cần chờ hết hạn; có audit (actor Local, target/token_id trong summary, không token plaintext/hash). Nếu client đang giữ lease ⇒ `Lease{None}`/giải phóng; nếu có pending confirm ⇒ huỷ (không thực thi khi Local bấm duyệt sau đó).
- **Hết hạn:** tính theo tick; kiểm ở handshake + tick + trước action; hết hạn giữa phiên ⇒ đóng client, huỷ pending, nhả lease, audit/đánh dấu. Không dùng wall-clock/RTC.
- **Reboot/seat:** registry RAM mất; `Agent(1)`/Local nội bộ tạo lại; boot tag mới; token cũ vô hiệu (kể cả nếu kẻ tấn công giữ plaintext). Nếu muốn token bền ⇒ quyết định riêng ngoài v0.1.
- **Kết nối đồng thời:** một token có thể mở nhiều kết nối (hỗ trợ 2 tab Web cùng token hoặc cấp 2 token riêng); tất cả dùng chung actor/rate; thu hồi đóng tất cả; chỉ một writer lease.
- **Pending Confirm:** phiếu gắn với `requester` + `actor` + `token_id` (bổ sung); TTL `[TK]` (đề xuất 5 phút, ≤ hạn token); huỷ khi requester disconnect / token bị thu hồi / hết hạn / quá TTL. Không cho client khác duyệt; chỉ Local. Xem D-08.

### 3.6. ABI / protocol cần thiết

| Hạng mục | Tệp/dự kiến | Nội dung | Chạm `spec/`? | Cần `APPROVED`? | Task |
|---|---|---|---|---|---|
| Pairing + token registry + kiểm token | `user/uigw/src/*` (`lib.rs`, `ws_guest.rs`, có thể module mới), `user/programs/termsrv_qemu.rs` | API `Local` internal mint/revoke/list; registry RAM; gán actor/scope/TTL; kiểm tick; đóng client theo token; không thêm Action/SessionOp mạng | **Không** | **Không** (chỉ `user/`; không chạm `spec/`); cần review thường | KT-865 |
| Token trong WS handshake | `lib/vifast-net/src/ws.rs` (`HttpRequest`, tham số subprotocol cho `write_switching_protocols`), `tools/vifast-uigw/src/ws.rs`, `user/uigw/src/ws_guest.rs`, relay (dev) | Parse `Authorization`/`Sec-WebSocket-Protocol`; strict duplicate; echo subprotocol chọn; bỏ role/id; Web JS/HTML cập nhật | **Không** (thư viện/user-space) | **Không** `APPROVED` `spec/`; ảnh hưởng client/host test → review | KT-865 (Web/guest), KT-867/881 (host dev còn lại) |
| Default-deny scope, scope theo token | `lib/vifast-gateway-core/src/policy.rs` (fallback/default), `gateway.rs` | Chỉ Local fallback toàn quyền; actor mạng phải có scope đăng ký; gỡ hard-code `Remote(2)` khỏi đường sản phẩm | Không | Không | KT-865 |
| Confirm TTL/cancel | `lib/vifast-gateway-core/src/gateway.rs`, `policy.rs` | `PendingConfirm` thêm token_id/expiry; dọn ở disconnect/revoke/expiry/tick; audit; mã reject mới append | Không | Không `spec/`; format VFAU giữ nguyên | KT-865 + KT-866 |
| Audit đầy đủ + một cổng | `gateway.rs`, `policy.rs`, `user/uigw/src/lib.rs`, `user/programs/termsrv_audit.rs` | Local save/Resize accepted/lease lifecycle; fail-closed; summary tối thiểu; audit sink trả Result | Không | Không `spec/`; thay đổi ngữ nghĩa đáng review | KT-866 |
| Sự kiện auth/lease trong VFAU | `lib/vifast-gateway-core/src/audit_store.rs` (`REJECT_CODES` append), `policy.rs`, `gateway.rs` | Dùng lại `AuditOutcome`/header/flag; thêm mã `Rejected` ở cuối; không thêm outcome/actor tag | Không | **Không** (giữ VFAU v1) | KT-865/866 |
| Head marker + host anchor + verifier CLI | `user/programs/termsrv_audit.rs`, `termsrv_qemu.rs` (marker serial), `tools/vifast-uigw` (CLI mới/ subcommand), script harness | Marker `audit-head` có tag boot; anchor store bền qua reboot; verifier đọc log+anchor; không đổi `audit.log` | Không | Không | KT-866 |
| RNG cho token/head tag | `kernel/vifast-kbin-riscv64` (rig `product-desktop`/`proc_termsrv`...), `user/programs/termsrv_qemu.rs`, `test/boot/*.sh` QEMU `virtio-rng-pci` | Dùng `vifast-rngsrv` (U-mode `virtio-rng`) hoặc đường tương đương; fail-closed khi thiếu | Không nếu dùng cap layout hiện có; **Có** nếu thêm syscall `GetEntropy` vào `spec/abi.toml` | **Cần DM + T2** cho thay đổi kernel; nếu thêm syscall/ABI ⇒ **APPROVED** riêng (D-01) | KT-865 (khối điều kiện; có thể tách task/ DM) |
| Bảo vệ `/audit.log` ở fssrv | `user/fssrv/src/server.rs` | Chặn `unlink`/`rename`/ghi đè `/audit.log` ngoài audit service (hoặc append-only + capability riêng) | Không thêm method; nếu sửa câu chữ `spec/protocols/fs.vidl` ⇒ **Có** | Không nếu chỉ đổi hành vi user-space; **Có** nếu sửa `spec/` (D-10) | KT-866 hoặc task riêng |
| App bridge `Actor::App` | `lib/vifast-ui-proto`, audit codec | Không làm v0.1; nếu muốn sau này phải thêm tag actor + version/flag, ảnh hưởng đọc cũ | Không | Không `spec/` nhưng phá tương thích format cũ → thiết kế riêng | KT-869 (design) / post-v0.1 |

**Không cần `APPROVED` `spec/` cho toàn bộ phần token/scope/pairing/audit/head của KT-864/865/866 nếu RNG đi đường không thêm syscall ABI.** Nếu chọn thêm syscall entropy, đó là thay đổi `spec/abi.toml` ⇒ cần `APPROVED` của Agent 0 + DM. Nếu muốn ghi rõ luật bảo vệ `/audit.log` vào `spec/protocols/fs.vidl`, cũng cần `APPROVED` (không khuyến nghị trong v0.1 nếu chỉ cần hành vi user-space).

### 3.7. RNG guest — yêu cầu, phương án, cấm

- **Yêu cầu:** token + boot tag phải lấy từ CSPRNG; đủ 32 B; không đoán/không trùng; fail-closed nếu thiếu nguồn. "RNG guest kiểm" là điều kiện DoD của KT-865.
- **Phương án đề xuất A (khuyến nghị):** thêm `virtio-rng-pci` vào QEMU `product-desktop`; dùng `vifast-rngsrv` (đã có driver U-mode, `user/rngsrv/src/dev.rs:639-660`) trong tiến trình tin cậy (termsrv hoặc rngsrv chuyên trách), cấp cap BAR/DMA qua rig kernel. Cần **DM + T2** vì chạm kernel rig (D-01); không thêm syscall, không sửa `.vidl`/`spec/`. Fail-closed khi thiết bị vắng: không cấp token, không mở pairing; không fallback.
- **Phương án B (không khuyến nghị v0.1):** thêm syscall `GetEntropy`/`Random` vào `spec/abi.toml` + kernel; cần `APPROVED` + DM; kernel `EntropyPool` hiện tự ghi chú chưa phải CSPRNG (`kernel/vifast-core/src/entropy.rs:36-41`) nên phải nâng cấp thuật toán/seed trước khi dùng cho token. Scope lớn hơn, ảnh hưởng ABI 3 arch.
- **Phương án C (bị cấm):** seed từ giờ/bộ đếm/PID/địa chỉ heap, hoặc host đặt sẵn một tệp seed trên đĩa guest (đọc/đoán được; host root ngoài mô hình nhưng đĩa bị đọc offline). Không chấp nhận cho token/head tag.
- **Test:** QEMU `product-desktop` + `-device virtio-rng-pci`: mint 2 token không trùng, độ dài/định dạng đúng, tag boot khác giữa 2 lần boot; ca âm vắng thiết bị ⇒ pairing fail, WS không mở/không token, marker rõ; grep plaintext token không xuất hiện trong serial/audit/tree; `rng` evidence hiện có (`rng_qemu`/`test/boot/rng.sh`) làm nền nhưng phải tích hợp vào ảnh desktop (D-01).

### 3.8. Web pair flow (cụ thể v0.1)

1. Người dùng tạo token `Remote` hoặc `Agent` trên Local; token hiện một lần.
2. Mở Web (host static hoặc edge). Web **không** có `select#role`; có ô "Token" (hoặc fragment URL) và nút kết nối. Token chỉ giữ trong biến JS; không `localStorage`/cookie mặc định (cookie/cửa sổ sau là post-v0.1).
3. JS mở `new WebSocket(url, ["vifast-ui", "vifast-token." + token])`; không query. Server kiểm token và echo `Sec-WebSocket-Protocol: vifast-ui`; lỗi ⇒ đóng/không 101.
4. Nhận `Hello` (actor do server trả) → `Attach`; cây hiển thị; nếu token Remote read-only thì nút ghi bị vô hiệu/ẩn theo `policy` (client-side chỉ là UX; server vẫn kiểm).
5. Không có `ConfirmRequest` tới Web; màn hình xác nhận của sản phẩm chỉ ở Local native. Nút Confirm trong Web cũ (dev) phải bỏ/không bao giờ hiện trên đường sản phẩm; nếu Local cấp cho Web quyền điều khiển thì Web chỉ gửi action và chờ Local duyệt, **không** tự duyệt.
6. Hai tab cùng token hoặc hai token: đều thấy cập nhật; chỉ một writer lease; Local thu hồi token ⇒ mọi tab của token đóng.
7. Web static do host/edge phục vụ: dùng CSP chặt nếu có thể (post-v0.1/edge), không chèn HTML từ cây (giữ `textContent`), không log token/header. Token không bao giờ trong URL query (tránh log/referrer/lịch sử).
8. Nếu token nhập sai/hết hạn/thu hồi: hiển thị lỗi chung; không tiết lộ token nào tồn tại; cho nhập lại; không tự thử role/id.

---

## 4. Một cổng policy + audit đầy đủ + head ngoài/verifier

### 4.1. Một cổng policy

**Bất biến đích:** mọi đường làm thay đổi trạng thái do client/Local/app khởi xướng phải đi qua **một** hàm/cổng: xác thực actor (token) → kiểm lease/rate/version → `Policy::evaluate` → (Confirm nếu cần) → backend → `Policy::record_audit` bền → `Ack`/`Rejected`. Ngoại lệ duy nhất là cập nhật nền do hệ thống sinh (vd. text terminal từ shell, refresh listing Files, thêm app node) — không phải action của client, không tính vào "action ghi"; phải có danh sách allowlist và không nhận dữ liệu thẩm quyền từ client.

Hiện trạng lệch chuẩn (cần KT-866 sửa):

| Đường | Hiện trạng | Hậu quả |
|---|---|---|
| Nút/terminal File/Editor qua `gateway.handle_envelope` | Policy + audit đúng một phần | Nền tốt |
| `Action::Resize` thành công | Đi nhánh riêng `handle_resize`; **không audit** (`gateway.rs:639-652`, `:763-775`) | Resize không có bằng chứng; ngược DoD KT-866 |
| Local `editor_save` | Gọi `backend_mut().write_file` thẳng (`user/uigw/src/lib.rs:1205-1269`) | Ghi FS không qua policy/audit; Local không phải "ngoại lệ khỏi audit" |
| Local lease/Confirm | Có qua gateway; Confirm chỉ Local | Tốt; cần audit lease release/expiry |
| `Session::ReleaseWrite`/`Detach`/disconnect/timeout | Nhả lease nhưng không audit (`gateway.rs:206-247`, `:882-905`, `:987-1005`) | Không truy vết ai nhả/thu hồi lease |
| Host `with_tree`/`ingest` | Sửa cây ngoài action (dev) | Chỉ dev; phải bỏ khỏi sản phẩm (`KT-859/881`) |
| Auth handshake | Không có; không audit token | Không có gì để kiểm |

**Yêu cầu triển khai KT-866:**
- `Resize` chấp nhận phải ghi audit entry (actor, action_id, node Terminal, summary `resize(cols,rows)`, outcome Allowed) qua cùng cổng; giữ không cấp phát tối đa trên đường nóng nếu có thể (đo heap, không nới ngưỡng). Nếu `handle_resize` cần fast path, nó phải gọi cùng `Policy` + `record_audit` (hoặc API tương đương), không tự miễn.
- `Local` lưu Editor phải thành một thao tác có policy/audit (có thể là action Local `save` qua gateway, hoặc API `Local` duy nhất có audit; nhưng **không** được ghi thẳng backend như hiện tại). Test bằng FS giả ghi nhận thứ tự và audit entry; summary không chứa nội dung tệp (AUD-26).
- Lease/Confirm/token vòng đời: thêm audit cho release/expiry/preempt/disconnect, confirm cancel/expiry, token mint/revoke; không audit Attach/Detach/Heartbeat/Focus/read (tránh flood).
- **Fail-closed:** nếu audit store không mở được/Tamper hoặc lỗi append/sync, **không** được coi là thành công cho action ghi. Đề xuất: chế độ **read-only** cho Desktop cho tới khi Local xử lý (xem D-06); `record_audit`/sink phải trả kết quả và gateway không Ack/allowed khi lỗi. Chú ý hiệu ứng đã xảy ra trước audit (crash window) — xem §4.6.
- **Không thay `accept()` test hay nới ngưỡng** để xanh; harness cũ cần cập nhật kỳ vọng khi thêm sự kiện bắt buộc (AUD-24), không bỏ ca/không `#[ignore]`.
- **Heuristic shell không phải ranh giới:** `is_destructive_cmd` chỉ là lớp bảo thủ; ranh giới thật là scope/lease/Confirm. Cân nhắc scope Agent v0.1 không gồm `Terminal::run` hoặc confirm mọi lệnh không nằm trong allowlist rõ ràng (D-12). Không tuyên bố "shell command policy chống được mọi bypass".

### 4.2. Sự kiện audit bắt buộc

Ký hiệu: **B** = bắt buộc v0.1 (KT-866/865), **K** = không bắt buộc/được miễn có lý do ghi rõ. Biểu diễn trong VFAU v0.1: chỉ dùng `AuditEntry` hiện có + outcome tag 0..5; không thêm `AuditOutcome`/`Actor` tag (phá đọc cũ); sự kiện mới dùng `summary` có tiền tố cố định + mã `Rejected` append vào cuối `REJECT_CODES`.

| Nhóm | Sự kiện | Actor / trường | Outcome đề xuất | Mức | Ghi chú hiện trạng |
|---|---|---|---|---|---|
| Ghi | Mọi `Action::is_write()` (`Invoke`/`SetValue`/`Key`/`Resize`): Allowed | actor, client, action_id, node, summary, tick | `Allowed` | **B** | Trừ Resize success; KT-866 bổ sung |
| Ghi | Write cần Confirm: Pending / Confirmed / Denied | như hiện tại; Pending `ticket` | `PendingConfirm(t)`, `Confirmed(t)`, `ConfirmDenied(t)` | **B** | Có; thêm mã/ticket token nếu cần |
| Ghi | Write bị từ chối: `rate_limited`, `no_write_lease`, `forbidden`, `version_mismatch`, `unknown_action`, `unknown_node`, `not_attached`, `lease_busy`, `confirm_non_local`, `app_err` | actor, client, action, node, summary | `Rejected(<code>)` | **B** | Có gần đủ; rà lại từng mã |
| Ghi | Backend từ chối / lỗi | actor, client, action, node | `Rejected("app_err")` | **B** | Có |
| Lease | Grant (`RequestWrite`) | actor, client | `LeaseGranted` | **B** | Có (`gateway.rs:968-977`) |
| Lease | Release / expire / disconnect / preempt | actor giữ lease (hoặc Local khi preempt), client, summary `lease_release`/`lease_expire`/`lease_preempt`/`lease_disconnect` | `Allowed` + summary tiền tố (`[TK]` chờ Agent 0 chấp nhận cách mã hoá này) | **B** (đề xuất) | Hiện **thiếu**; xem AUD-06, D-09 |
| Confirm | Hết hạn / huỷ do disconnect/revoke/expiry | actor requester, action_id, node, summary `confirm_expired`/`confirm_cancelled`; ticket trong summary nếu cần | `Rejected("confirm_expired")` / `Rejected("confirm_cancelled")` (mã mới append) | **B** | Hiện **thiếu**; gắn D-08 |
| Auth | Local mint token (thành công/thất bại) | actor Local, action_id 0, node null, summary `pair mint <target> profile=<...> expires=<...>`; **không** plaintext/hash | `Allowed` (thành công) / `Rejected("pair_denied")` (lỗi registry/RNG; mã mới hoặc dùng `forbidden`) | **B** (nếu Agent 0 đồng ý ghi auth audit) | Chưa có token; thêm ở KT-865, kiểm ở KT-866 |
| Auth | Local revoke token / revoke-all | actor Local, summary `pair revoke <token_id> target=<actor>`; không secret | `Allowed` | **B** | Chưa có |
| Auth | Token hết hạn/thu hồi giữa phiên (đóng client, huỷ lease/pending) | actor token, summary `token_expire`/`token_revoke` | `Allowed` (hoặc `Rejected("token_revoked")` nếu action đang bị từ chối) | **B** (đề xuất) | Chưa có |
| Auth | Handshake thất bại do token sai/hết hạn/revoked | Không có actor tin cậy | **Không ghi mỗi lần** vào durable audit; tăng counter/marker tổng hợp (tránh flood/ghi rác); nếu cần ghi, dùng actor/fields không giả và rate-limited | **K** (per-attempt) | Tránh DoS audit bằng unauthenticated requests; xem D-09 |
| Audit | Boot recovery `corrupt > 0`/`Tamper`; không mở được store | Không có log bền; marker `audit-fs ok=0 err=tamper`/host verifier | Không phải `AuditEntry` (store hỏng); chuyển read-only | **B** | Hiện chỉ marker fail-soft |
| Audit | Append/sync lỗi runtime | marker `audit-durable seq=… ok=0 err=…`; chuyển read-only/degraded | Không phải entry mới | **B** | Hiện bị nuốt; phải chặn Ack/allowed |
| Audit | Head marker phát ra (không nằm trong `audit.log`) | serial marker `audit-head` có tag boot + seq/hash/len | Ngoài VFAU | **B** | Xem §4.4 |
| Miễn | `Focus`, `Attach`/`Detach`, `Heartbeat`, read (`open`/preview), text terminal nền, refresh listing | — | Không audit | **K** (được miễn) | Tránh flood; test AUD-05 |
| Miễn | Backend/system updates (`with_tree`, `ingest`, text mirror) | Chỉ hệ thống | Không audit | **K** (đường dev phải bỏ) | Không nhận input client |

**Chú ý format:** không đưa plaintext token, hash token, nonce/tag boot vào `summary`. Không đưa toàn bộ nội dung tệp vào audit (sửa `summarize` cho `save`/`SetValue`/`Key`; xem D-14/AUD-26). `Rejected` mã mới chỉ được **append** sau index hiện có; `REJECT_UNKNOWN` giữ 10; không đổi nghĩa index cũ.

### 4.3. Tương thích định dạng VFAU v1

| Thành phần | Giữ nguyên | Thay đổi đề xuất | Tương thích |
|---|---|---|---|
| Header/version/flags/len/record_seq/CRC | Header 16 B, `VFAU`, `ver=1`, `len u16`, `record_seq u64`, CRC32; `MAX_RECORD=512` | Không đổi; **không** thêm flag/version | Bản ghi cũ đọc y nguyên; `recover` giữ hành vi |
| Hash chain | `SHA256("vifast-audit-chain-v1" || prev_hash || header16 || payload_fields)`; genesis 0; hash 32 B cuối payload | Không đổi công thức/domain; không đổi vị trí | KT-847 parser/verifier hiện tại vẫn đúng |
| Legacy | Bản ghi không bit 1 đọc được, không nối chuỗi | Không cấm; verifier báo `legacy`, không trộn vào chain đã có | Giữ tương thích đọc; verifier không tuyên bố "OK" cho legacy |
| Outcome tag / Actor tag | Tag 0..5; actor 0 Local / 1 Remote / 2 Agent | **Không thêm** outcome/actor tag mới trong v0.1; dùng `summary` tiền tố + `Rejected` code mới | Đầu đọc cũ không gặp tag lạ; log mới vẫn parse được khung |
| `REJECT_CODES` | Bảng 11 mã; index byte = vị trí; 10 = unknown | Append mã mới sau index 10 (không đổi thứ tự, không tái dùng) | Bản ghi cũ giữ nghĩa; mã mới hiện `"unknown"` ở đầu đọc cũ — chấp nhận, ghi rõ |
| `summary` | UTF-8, cắt ≤300 B, `FLAG_SUMMARY_TRUNCATED` | Giữ trần; tối thiểu hoá nội dung; thêm tiền tố sự kiện | Tương thích |
| Marker | `audit-recover`, `audit`, `audit-durable` nguyên văn | **Thêm** `audit-head` mới; không sửa marker cũ | `audit-persist.sh`/`desktop-sync.sh` cũ vẫn khớp |
| Head/checkpoint | — (mới) | Định dạng **ngoài** (host) + marker serial riêng, không nằm trong `/audit.log` | Không ảnh hưởng đọc VFAU |
| Rotation/truncate | Không có `truncate` trong `fs.vidl`; không xoay vòng | Không thêm v0.1 | Ngoài v0.1; nếu thêm sau phải định nghĩa chain nối/xoay + anchor |

### 4.4. Head ngoài, checkpoint, anchor store, verifier

**Định nghĩa:**
- **Audit head** = `{record_seq, record_hash, log_len}` của bản ghi bền cuối cùng tại thời điểm phát (bản rỗng: `seq=0`, `hash=GENESIS_HASH`, `len=0`).
- **Checkpoint** = head được phát ra ngoài sau mỗi lần `append` thành công (mặc định v0.1: mỗi record; nếu chi phí serial quá cao, có thể thưa hơn nhưng verifier phải báo `UNANCHORED_TAIL` cho phần không có head). Không thêm checkpoint vào `audit.log`.
- **Anchor store** = trạng thái head bền trên host, **theo đĩa/seat**, được cập nhật đơn điệu (không giảm seq), tồn tại **qua reboot**; không nằm trên đĩa guest, không do edge proxy ghi.
- **Boot tag** = 32 B `[TK]` ngẫu nhiên (CSPRNG) do TCB guest tạo mỗi boot, giữ trong `termsrv`; dùng để chứng thực marker head trên serial trước kẻ chèn text (xem dưới).

**Marker serial (đề xuất, giữ tách dòng khỏi marker cũ):**
```
# [UIGW] audit-head v=1 tag=<64 hex> seq=<u64> hash=<64 hex> len=<u64>
```
- Phát từ TCB (`termsrv`) sau khi `append` + `sync` thành công (hoặc sau `recover` lúc boot, trước khi WS listener nhận kết nối).
- `tag` không xuất hiện trong `audit.log`, cây UI, Event WS, audit marker khác hay log ứng dụng; chỉ có trên serial (host) và trong bộ nhớ TCB. `hash` là tail hash, `len` là kích thước tệp/offset tại head (ghi chú torn tail xử lý ở verifier).
- Không đổi dòng `audit-durable seq=… ok=…`; head marker là dòng riêng. Không phát head khi append/sync thất bại (chỉ `ok=0` hiện có); verifier coi phần sau head cuối là `UNANCHORED_TAIL`.

**Tại sao cần `tag`:** kênh serial hiện dùng chung cho marker `[UIGW]`, text shell/terminal và frame COBS (`user/programs/termsrv_qemu.rs:1310-1368`). Một Agent có quyền `Terminal::run` (hoặc Local gõ lệnh) có thể in dòng giả `# [UIGW] audit-head …` ra terminal/serial. Nếu host chỉ regex lấy marker cuối, kẻ tấn công có thể tạo head giả khớp log đã cắt. `tag` bí mật theo boot (chỉ TCB và host serial log biết) làm marker giả không thể hợp lệ; host **pin** tag từ marker boot đầu tiên (phát trước khi WS nhận kết nối — thứ tự `attach_audit` ở `user/programs/termsrv_qemu.rs:1180-1195` trước `poll_ws` `:1606-1620`), bỏ qua marker khác tag. Kẻ tấn công mạng/Agent không đọc được serial; nếu đọc được serial hoặc chiếm được TCB thì đã ngoài ranh giới mô hình. Cần giữ bằng chứng rằng client không có đường đọc serial/không nhận marker.

**Anchor store & verifier (host-only; đề xuất `vifast-uigw audit-verify` hoặc tool riêng — tên do KT-866 chốt):**
- Input: `/audit.log` (trích từ đĩa bằng `vifast-fsutil` hoặc đọc trực tiếp), serial log (hoặc head file đã trích xuất), anchor store per disk/seat, tham số `--strict`/`--allow-unanchored-tail` (chính sách KT-866).
- Host extractor: xác định boot hiện tại trong serial log từ marker boot; **pin tag đầu tiên**; lấy head cao nhất có tag đó; ghi/đối chiếu anchor store; **không** tin marker sau khi tag đã pin mà khác tag; không giảm seq anchor.
- Verifier:
  1. Parse log bằng `recover`/codec VFAU v1; báo `valid_records`, `last_seq`, `torn_tail`, `corrupt`, `legacy_records`; kiểm hash-chain (và nên kiểm thêm `record_seq` tăng theo thứ tự tệp + liên tục cho phần chained — `recover` hiện chỉ lấy `max` seq, `audit_store.rs:623-690`).
  2. So với **anchor trước boot** (nếu có): tìm record `(seq, hash)` của head cũ trong log hiện tại; nếu log ngắn hơn, thiếu record, hash khác, hoặc seq hiện tại < anchor seq ⇒ `TRUNCATED/ROLLBACK`; nếu chuỗi đứt/CRC sai/sửa giữa ⇒ `TAMPER`.
  3. So với **head hiện boot** (tag pin): head hợp lệ phải có record tương ứng trong log; nếu log dài hơn head ⇒ `UNANCHORED_TAIL` (không mặc định OK); nếu log ngắn hơn head/không thấy ⇒ `TRUNCATED`; nếu khớp và không dư ⇒ `OK`; nếu chỉ có legacy/không có head ⇒ `NO_ANCHOR`/`LEGACY` (không OK).
  4. `torn_tail` ở EOF: báo riêng `TORN`; không nhầm là `TAMPER` nếu phần đã anchor còn nguyên; nếu anchor head vượt quá phần hợp lệ cuối ⇒ `TRUNCATED`.
  5. Chỉ cập nhật anchor (seq/hash/len/tag) sau khi verify xong boot này; nếu verify fail, **không** ghi đè anchor (tránh hợp thức hoá log hỏng). Anchor store không tồn tại ⇒ `NO_ANCHOR`, không tuyên bố phát hiện cắt đuôi.
- Exit code/JSON (đề xuất): `0 OK`; `2 TAMPER/TRUNCATED/ROLLBACK`; `3 UNVERIFIED` (`NO_ANCHOR`, `UNANCHORED_TAIL`, `TORN`, `LEGACY`); `1` lỗi dùng/IO. JSON có `status`, `records`, `last_seq`, `anchor_seq`, `torn_tail`, `corrupt`, `unanchored_tail`, `legacy`, `tag_seen`; không in token/hash bí mật ngoài giá trị cần thiết.
- **Anchor persistence qua reboot là bắt buộc:** nếu chỉ giữ head theo boot, kẻ tấn công xoá `audit.log` trước boot → log mới rỗng + head mới trông hợp lệ. Verifier phải giữ head cao nhất của các boot trước cho cùng đĩa/seat; boot mới có seq 0/1 khi anchor cũ seq > 0 ⇒ `ROLLBACK` (AUD-15). Guest không cần biết anchor trong v0.1 (không có kênh trust để đưa anchor vào guest); phát hiện là của host verifier. Nếu sau này muốn guest tự fail-closed khi rollback, phải có kênh host→guest được bảo vệ (ngoài v0.1).
- **Giới hạn trung thực:** anchor bảo vệ trước kẻ sửa **đĩa guest/app/FS** và cắt đuôi/cuộn không có quyền host. Không chống host root/QEMU operator, không chống xoá/sửa anchor store trên host, không chống rollback toàn bộ host (đĩa + anchor) về snapshot cũ, không chống TCB compromise. Anchor store phải có quyền/đường tách khỏi edge proxy và guest; mất anchor = mất khả năng chứng minh cắt đuôi (verifier phải nói `NO_ANCHOR`). Không tuyên bố "tamper-proof" trong tài liệu người dùng (`KT-874`).

### 4.5. Chống cắt đuôi / cuộn / ghi lại — phân tích

| Tấn công | Anchor/head có phát hiện? | Cơ chế / giới hạn |
|---|---|---|
| Xoá/sửa byte giữa tệp, giữ CRC đúng | **Có** | Hash chain đứt (`corrupt > 0`, `Tamper` khi mở; verifier TAMPER) |
| Xoá cả bản ghi giữa (dịch phần sau lên) | **Có** | `prev_hash`/seq không khớp (hoặc seq/hash anchor) |
| Cắt đuôi tới trước/ở bản ghi đã được anchor | **Có** | Anchor `(seq,hash,len)` không còn trong log hoặc log ngắn hơn ⇒ TRUNCATED/ROLLBACK |
| Cắt chỉ phần **sau head cuối** (chưa kịp phát/không có head) | **Không** (được báo `UNANCHORED_TAIL`, không phải OK) | Head phát thưa/trễ; giảm bằng checkpoint mỗi record; không có host ack đồng bộ trong v0.1 |
| Gộp/cuộn: thay log bằng prefix cũ hợp lệ | **Có** | Anchor seq/hash mới hơn ⇒ ROLLBACK; nếu anchor không có ⇒ UNVERIFIED |
| Ghi lại toàn bộ tệp bằng chuỗi hợp lệ mới (tính lại SHA-256 từ đầu) | **Có** (nếu anchor còn) | Hash không phải MAC; chỉ head ngoài mới phát hiện; anchor hash cũ không khớp |
| Xoá log + reboot (reset về rỗng/seq 1) | **Có** nếu anchor store bền | Boot mới seq 0/1 < anchor seq ⇒ ROLLBACK; guest tiếp tục ghi log mới nhưng verifier báo |
| Sửa/xoá anchor store | Không phát hiện được | Ngoài mô hình (host); verifier báo NO_ANCHOR |
| Sửa chính `audit.log` qua shell/FS client `/audit.log` | **Có** nếu anchor còn; nếu chưa hành bảo vệ thì có thể cắt | `fssrv` hiện chưa chặn `unlink/rename`; cần D-10; external anchor vẫn là lớp phát hiện |
| Torn tail do crash (ghi dở record cuối) | Báo `TORN`, không phải tamper | `recover` đã phân biệt torn/CRC; verifier giữ phân loại; head/anchored prefix còn nguyên |
| Xoay vòng/truncate định kỳ | Ngoài v0.1 | Chưa có; nếu thêm phải định nghĩa chain nối giữa các segment + anchor; không được cắt im lặng |
| Crash giữa `backend.handle` và `record_audit` | Không phát hiện bởi chain/anchor | Cửa sổ hiệu ứng trước audit (xem §4.6); không phải cắt tệp |

### 4.6. Fail-closed, thứ tự, và giới hạn còn lại

- **Hiện trạng fail-soft** (`termsrv_audit.rs:19-21`, `:317-342`; `termsrv_qemu.rs:1183-1195`): khi `Tamper` hoặc không map/mở được store, sink không được cài; `termsrv` vẫn phục vụ terminal; mọi action ghi vẫn chạy, audit chỉ còn RAM. Điều này mâu thuẫn với mục tiêu "mọi action ghi có audit" và làm việc phát hiện `Tamper` lúc boot không có tác dụng bảo vệ. **Đề xuất bắt buộc:** khi audit không ở trạng thái bền–nguyên vẹn, Desktop chuyển **read-only** (từ chối action ghi trước khi backend; đọc vẫn được); chỉ Local có thể xử lý/khôi phục qua đường đặc biệt có audit; ghi rõ lý do trên UI/Local/marker. Đây là quyết định D-06.
- **Lỗi sink runtime:** `Policy::record_audit`/sink phải trả kết quả; `execute_backend` không được phát `Allowed`/Ack khi append+sync thất bại; đặt cờ degraded/read-only để các action ghi sau bị chặn. Vì backend chạy trước audit, action **đang** thực thi có thể đã có hiệu ứng trước khi biết lỗi; ghi nhận giới hạn này (không tuyên bố atomic). Đề xuất post-v0.1: intent log/write-ahead hai pha nếu cần "không hiệu ứng nếu không audit" tuyệt đối.
- **Thứ tự hiện có:** audit sink sync xong trước Ack cho Local/non-WS (đã chứng minh qua KT-742/753/847). Với WS, `poll_ws` phát `Ack` trước `flush_gateway_out` in marker head (`termsrv_qemu.rs:1606-1620`, `:1310-1368`, `:1826-1845`), nên head marker có thể đến host **sau** Ack; không có ack host→guest trong v0.1. Hệ quả là cửa sổ `UNANCHORED_TAIL`; verifier phải báo, không được coi là OK. Muốn đóng cửa sổ này cần protocol head/ack host↔guest hoặc checkpoint host-side đồng bộ — ngoài v0.1 (D-07).
- **Không có RTC:** hạn token/confirm theo tick đơn điệu; reboot reset; token bền qua reboot cần thiết kế riêng. Không dùng giờ tuyệt đối.
- **Token/head tag không có key ký:** anchor dựa vào host giữ tag/head và bí mật tag; không phải chữ ký số; host compromise phá vỡ. Nếu cần chống host, phải có key trong TEE/TPM hoặc remote anchor (ngoài v0.1).
- **`/audit.log` chưa được bảo vệ ở fssrv:** lớp Files UI không phải ranh giới; cần D-10. External anchor + verifier vẫn phát hiện cắt/sửa nếu anchor còn, nhưng không ngăn được việc xoá log của Local/Agent có quyền FS. Tối thiểu: `unlink`/`rename`/ghi đè `/audit.log` phải bị từ chối trừ audit service; hoặc chấp nhận rủi ro có ghi rõ.
- **RAM/heap:** thêm token registry, head state, audit event vào desktop heap 64 KiB; `Policy.audit` hiện không giới hạn. KT-866/863 phải đo heap (log `heap=used/cap`) và đặt trần cố định; không nới hằng số; có thể cần chuyển audit RAM sang ring/stream marker. Đây là rủi ro kỹ thuật nghiêm trọng cho DoD "không OOM".

---

## 5. Danh sách test tấn công đỏ-trước

**Cách đọc:** các ca dưới đây là **đề xuất phải viết trước** khi code KT-865/KT-866; trên mã base `40b6417b` chúng phải **đỏ** (compile-red hoặc assert-red), trừ ca ghi "giữ xanh". KT-864 không viết/chạy test. Tầng:
- **H** = host test Rust (`user/uigw/tests`, unit, `lib/vifast-gateway-core/tests`, `tools/vifast-uigw/tests`), 
- **Q** = QEMU (`test/boot/*.sh`, `guest-ws-direct.sh`/harness mới), 
- **C** = CLI/host verifier (script/Rust host đọc đĩa + serial/head).
Không thêm bước T2/không sửa harness để xanh khi chưa duyệt; test mới chạy ngoài cổng trước (theo plan §3.3).

### 5.1. KT-865 — xác thực, token, pairing, RNG

| Mã | Tầng | Đầu vào / kịch bản tấn công | Kỳ vọng (đỏ → xanh) |
|---|---|---|---|
| **AUTH-01** token hợp lệ | H + Q | Local mint token `Agent(id)`; WS gửi token (không `role/id`); `Attach`; gửi action trong scope | 101 + `Hello.actor=Agent(id)`; `Attach`/action thành công; audit actor `agent:id`; token không xuất hiện ở log; hiện tại: chưa có token ⇒ đỏ |
| **AUTH-02** token giả | H + Q | `/ws` với token ngẫu nhiên 32 B sai; thêm `?role=agent&id=7` | Không 101/Hello, 401/403 trước upgrade, không tạo client/slot, không audit giả; hiện tại: nhận `Agent(7)` ⇒ đỏ |
| **AUTH-03** actor từ query | H + Q | `/ws?role=local`, `/ws?role=agent&id=7&token=<token Remote hợp lệ>`, `/ws?id=7`, key trùng `role=agent&role=local` | Tất cả bị từ chối trước 101; token hợp lệ không đổi actor/query; không đường nào ra `Local`; hiện tại: query role được nhận ⇒ đỏ |
| **AUTH-04** token hết hạn | H + Q (TTL ngắn) | Mint token TTL vài tick `[TK]`; advance `tick`; handshake mới; kết nối cũ gửi action sau hạn | Handshake bị từ chối; kết nối cũ bị đóng/reject action; lease nhả; pending confirm huỷ; audit expiry; hiện tại: không có TTL ⇒ đỏ |
| **AUTH-05** token bị thu hồi | H + Q | Mint → kết nối → Local revoke; client cũ gửi action; client mới dùng token cũ; kiểm audit | Kết nối cũ đóng/không action được; handshake mới bị từ chối; lease/pending sạch; audit revoke (không token/hash); hiện tại: không có ⇒ đỏ |
| **AUTH-06** giả Local | H + Q + C | WS `role=local` từ loopback/remote; token cấp cho actor Local (nếu thử inject registry); hosted server loopback `role=local` | Guest WS không bao giờ tạo `Actor::Local`; không có token Local; hosted loopback Local không tồn tại trên đường sản phẩm; test kiến trúc/arch guard chặn; hiện tại: hosted loopback = Local ⇒ đỏ |
| **AUTH-07** token khác boot/seat | Q (2 boot) | Boot 1 mint token; reboot cùng đĩa (mặc định ephemeral); dùng lại token ở boot 2 | Token boot 1 bị từ chối; registry boot 2 không có token/hash cũ; boot tag/sequence mới; hiện tại: không token ⇒ đỏ |
| **AUTH-08** token trùng/ambiguous | H + Q | Hai header Authorization; hai subprotocol token khác nhau; vừa Authorization vừa subprotocol; token base64 sai/thiếu prefix/quá dài; query `?token=` | Tất cả bị từ chối trước 101; không last-wins; không oracle; hiện tại: parser không có token ⇒ đỏ/compile |
| **AUTH-09** scope chỉ từ token | H + Q | Remote-ro token: `RequestWrite`, `Invoke run`, `Resize`; Agent token: action ngoài allowlist (`Button sync`), destructive (`delete`, `rm` qua terminal), `SetValue/Key`; thử đổi scope bằng query/field | Remote-ro bị từ chối ghi; Agent ngoài allowlist `Denied`, destructive `NeedsConfirmation` (không phải tự do); `SetValue/Key` Agent mặc định Denied; không scope mở rộng từ client; hiện tại: query Agent có `agent_default` ⇒ đỏ |
| **AUTH-10** không mint qua mạng | H + Q | Gửi action tên `pair`/`token`/`mint`/`revoke` trên node bất kỳ; gọi HTTP `/pair`, `/token`, `/ws?pair=1`; thử action Session lạ | Không action nào tạo/thu hồi token; `unknown_action`/`forbidden`/404; chỉ Local internal API thay đổi registry; hiện tại: chưa có API ⇒ đỏ/compile |
| **AUTH-11** tự duyệt Confirm | H + Q | Agent token nhận phiếu delete; Agent gửi `Session::Confirm{ticket, approve:true}`; Remote-control token cũng thử; Local gửi approve đúng | Agent/Remote bị `Forbidden` (`confirm_non_local`, audit); ticket chỉ Local duyệt; Local duyệt mới thực thi; hiện tại: policy đã chặn, giữ xanh + thêm token |
| **AUTH-12** RNG/fail-closed | H (Rngsrv) + Q | QEMU `virtio-rng-pci`: mint 2 token khác nhau, kiểm định dạng; ca âm bỏ `virtio-rng-pci`: mở pairing/mint token; kiểm marker | Có RNG: token 32 B ngẫu nhiên đủ mạnh, khác nhau; vắng RNG: **không** mint, không mở/token, lỗi rõ; không fallback thời gian; hiện tại: product-desktop không RNG ⇒ đỏ |
| **AUTH-13** rò rỉ token | H + Q + C | Sau mint: grep serial log, marker `[UIGW]`, audit.log, cây/Event/Hello, output lỗi, URL/query | Không thấy plaintext token/hash ngoài registry; token chỉ hiện một lần trên Local; không log; audit chỉ token_id/actor; hiện tại: không token ⇒ đỏ/không test được |
| **AUTH-14** thu hồi/hết hạn huỷ pending + lease | H + Q | Agent token giữ lease, xin delete (pending ticket); Local revoke (hoặc advance TTL); Local gửi Approve ticket cũ | Không execute delete; ticket bị huỷ; lease nhả; audit cancel/expire; hiện tại: pending không bị dọn ⇒ đỏ |
| **AUTH-15** trùng/reserved actor id | H + Q | Mint token khi `Agent(1)` nội bộ đang sống; mint 2 token; thử tạo actor id trùng; thử `Agent(1)` | Registry không cấp/ghi đè actor id đang dùng; `Agent(1)` reserve/remove; hai token không chia sẻ scope ngoài ý; hiện tại: `Agent(1)` luôn tồn tại, không registry ⇒ đỏ |
| **AUTH-16** DoS/hardening handshake | H + Q | Mở 3 WS sai token; để lâu; kết nối thứ 4; spam token sai; sau đó kết nối token hợp lệ; kiểm thông báo lỗi | Không 101/Hello cho token sai; slot được giải phóng nhờ hạn handshake; 4th fail-closed (503/đóng); token hợp lệ vẫn vào được khi slot trống; không oracle/lộ token; hiện tại: mọi query được nhận ⇒ đỏ |
| **AUTH-17** bỏ `?role=` khỏi đường sản phẩm | H + Q + static | Mọi client Web/CLI mới dùng token; grep mã/ảnh sản phẩm không còn `parse_ws_actor`/`role=` cho auth; guest-direct harness dùng token | Product path không còn query role/id; client cũ bị từ chối; harness cập nhật bằng token (không giữ backdoor); hiện tại: role query khắp nơi ⇒ đỏ |
| **AUTH-18** 2 tab/token dùng chung | Q (guest-direct mở rộng) | Mở 2 WS cùng token Remote/Agent; 2 tab nhận cây; 1 tab thử ghi khi tab kia giữ lease; Local revoke | Cả 2 nhận Snapshot/Upsert; chỉ 1 writer lease; không ConfirmRequest tới tab; revoke đóng cả 2; audit đúng client/actor; hiện tại: role query không token và hosted Local ⇒ đỏ |

### 5.2. KT-866 — một cổng policy, audit đủ, head ngoài, verifier

| Mã | Tầng | Đầu vào / kịch bản tấn công | Kỳ vọng (đỏ → xanh) |
|---|---|---|---|
| **AUD-01** mọi action ghi có audit | H + Q | Bảng action `Invoke`, `SetValue`, `Key`, `Resize` × Allowed/Pending/Confirmed/Denied/Rejected; kiểm entry + thứ tự + actor/outcome | Mỗi action ghi có đúng entry bền trước Ack; Resize success có; hiện tại: Resize success thiếu ⇒ đỏ |
| **AUD-02** Local save được audit | H (FS giả ghi nhận) + Q (editor) | Local sửa Editor rồi lưu; đọc audit log/markers; kiểm tệp thật | Có entry actor `local`, summary `save`/đường dẫn (không nội dung tệp), outcome Allowed; hiện tại: `editor_save` ghi thẳng, không audit ⇒ đỏ |
| **AUD-03** Resize accepted được audit | H + Q (`term-resize.sh`) | Local và Agent/Remote-control gửi `Resize` hợp lệ; đo/đối chiếu audit; gửi sai biên | Thành công ⇒ entry Allowed (actor, cols/rows); sai biên ⇒ `Rejected("app_err")` có; hiện tại: success không audit ⇒ đỏ |
| **AUD-04** denied/confirm/lease audit | H | Bảng mã từ chối (`rate_limited`, `no_write_lease`, `forbidden`, `version_mismatch`, `unknown_action`, `unknown_node`, `not_attached`, `lease_busy`, `confirm_non_local`, `app_err`) | Mỗi lần từ chối có entry bền đúng summary/outcome; hiện tại: phần lớn có, bổ sung chỗ thiếu/rà hồi quy |
| **AUD-05** không flood read/focus/backend | H + Q | Gửi `Focus`, `Attach/Detach/Heartbeat`, text terminal nền, refresh Files; đếm audit | Không thêm entry action; audit không tăng theo event nền; hiện tại: giữ xanh |
| **AUD-06** vòng đời lease | H + Q | `RequestWrite` → `ReleaseWrite`; ngắt WS owner; hết TTL; Local preempt | Có audit grant (đã có) + release/expire/disconnect/preempt; actor/lý do đúng; hiện tại: thiếu ⇒ đỏ |
| **AUD-07** fail-closed lúc boot | H (giả FS) + Q | Sửa 1 byte giữa `/audit.log` + tính lại CRC (Tamper), hoặc bỏ FS; boot; sau đó gửi action ghi | Boot vào read-only; action ghi bị từ chối trước backend; marker `audit-fs ok=0 err=tamper`/tương đương; đọc vẫn được; hiện tại: fail-soft cho ghi ⇒ đỏ |
| **AUD-08** lỗi sink runtime | H (giả FS fail write/sync) | Trong khi ghi action, `write` hoặc `sync` của store trả lỗi | Không Ack `Allowed`; action không để lại hiệu ứng nếu có thể phát hiện trước; chuyển degraded/read-only; audit marker `ok=0`; hiện tại: lỗi bị nuốt, vẫn Ack ⇒ đỏ |
| **AUD-09** một cổng (không bypass) | H + static | Test kiến trúc: mọi lời gọi `backend_mut().write_*`/`backend.handle` từ input phải qua policy; `editor_save`/Resize/store dùng cùng cổng; scan `user/uigw/src/lib.rs` | Không còn đường ghi trực tiếp ngoài cổng; test thất bại nếu thêm bypass; hiện tại: có 2 bypass ⇒ đỏ |
| **AUD-10** tương thích VFAU v1 | H + C (giữ xanh) | Ghi bản ghi legacy không hash + bản ghi chained; decode/recover cũ; kiểm header/flags/độ dài/hash formula; chạy `audit-persist.sh` | Bản ghi cũ đọc đúng; format không đổi; legacy được báo riêng; `audit-persist.sh` vẫn 10 TAP; hiện tại xanh — **không phải đỏ-trước** |
| **AUD-11** sửa/xoá giữa chuỗi | H + C | Sửa 1 byte payload giữa + recompute CRC; xoá bản ghi giữa; tráo/duplicate bản ghi; insert bản ghi cũ | Verifier: `TAMPER` (corrupt/chain/seq); không báo OK; hiện tại: chưa có verifier CLI; unit KT-847 đã có một phần ⇒ phần CLI đỏ |
| **AUD-12** cắt đuôi có anchor | C | Có head anchored; cắt bớt record cuối (fsutil/đĩa); chạy verifier so anchor | `TRUNCATED/ROLLBACK` (exit 2); không OK; hiện tại: chưa có head/CLI ⇒ đỏ |
| **AUD-13** cuộn/rollback prefix cũ | C | Thay log bằng bản prefix cũ hợp lệ (ngắn hơn) sau khi anchor mới hơn | Anchor seq/hash không còn ⇒ `ROLLBACK`/`TRUNCATED`; hiện tại: đỏ |
| **AUD-14** ghi lại toàn bộ chuỗi | C | Tạo log mới từ GENESIS, nội dung khác, tính lại hash/CRC hợp lệ; giữ/ xoá anchor | Có anchor: `TAMPER` (hash head khác); không anchor: `NO_ANCHOR`/`UNVERIFIED`, không OK; hiện tại: đỏ |
| **AUD-15** reset qua reboot | Q (2 boot) + C | Boot 1 ghi 2 record + save anchor; xoá/rút gọn log (hoặc bỏ đĩa cũ) trước boot 2; boot 2 | Verifier với anchor bền: boot 2 seq 0/1 < anchor ⇒ `ROLLBACK`; không cập nhật anchor; hiện tại: đỏ |
| **AUD-16** thứ tự sync/head | H (giả FS có thứ tự) | Fail sync; append thành công; kiểm thứ tự `write→sync→marker head` và trường hợp sync fail | Sync fail ⇒ không phát head (chỉ `ok=0`); sync xong mới head; verifier thấy `UNANCHORED_TAIL` nếu host chưa nhận head; hiện tại: chưa có marker head ⇒ đỏ |
| **AUD-17** unanchored/torn | H + C | Append sau head cuối mà host không nhận marker (hoặc cắt sau head một phần); torn EOF | Verifier báo `UNANCHORED_TAIL`/`TORN`, không tự OK; `TORN` không bị gọi `TAMPER` khi prefix anchored nguyên; hiện tại: đỏ |
| **AUD-18** chèn marker giả qua terminal | Q + C | Agent/Local chạy lệnh in dòng `# [UIGW] audit-head v=1 tag=… seq=… hash=… len=…` (tag đoán/khác); host extractor/verifier chạy | Extractor pin tag boot thật, bỏ marker giả (tag sai); cắt log thật vẫn bị `TRUNCATED`; nếu dùng cơ chế không tag/có tag lộ ⇒ test đỏ; hiện tại: chưa có ⇒ đỏ (và là lý do buộc thiết kế tag) |
| **AUD-19** bí mật tag/không rò | H + Q + C | Grep audit.log/tree/Event/WS/audit marker/HTTP response tìm tag; kiểm tag chỉ có serial head | Không thấy tag ngoài serial marker/TCB; client không đọc được serial; hiện tại: đỏ |
| **AUD-20** bảo vệ `/audit.log` | H (fssrv) + Q | Gọi FS `unlink/rename`/write đè `/audit.log` từ client FS/shell; thử Files UI | Đề xuất: `fssrv` từ chối (trừ audit service), Files UI vẫn ẩn/chặn; không có đường xoá im lặng; nếu chọn ngoài phạm vi ⇒ ghi rõ nợ + anchor vẫn phát hiện; hiện tại: `fssrv::unlink` cho phép ⇒ đỏ (nếu chọn yêu cầu) |
| **AUD-21** audit vòng đời token | H + Q | Mint/revoke token; kiểm entry actor Local, summary target/token_id, không plaintext/hash; mint lỗi | Mọi mint/revoke có entry bền; lỗi RNG/đầy registry cũng có (hoặc marker) không giả actor; hiện tại: đỏ |
| **AUD-22** huỷ confirm có audit | H + Q | Agent pending delete; disconnect/revoke/TTL/deny; kiểm audit và việc không execute | Có entry `Rejected("confirm_expired"|"confirm_cancelled")` + không có backend write; hiện tại: thiếu ⇒ đỏ |
| **AUD-23** CLI verifier output | C | Chạy verifier trên các fixture: OK, TAMPER, TRUNCATED, ROLLBACK, UNANCHORED_TAIL, TORN, NO_ANCHOR, LEGACY; kiểm exit code + JSON | Mã/thông điệp phân loại đúng, không OK khi thiếu anchor/legacy; deterministic; hiện tại: chưa có ⇒ đỏ/compile |
| **AUD-24** hồi quy harness | Q + T2 (khi được duyệt) | `audit-persist.sh`, `desktop-sync.sh`, `desktop-delete-persist.sh`, `term-resize.sh`, `editor.sh`, `guest-ws-direct.sh` sau khi thêm sự kiện bắt buộc | Kỳ vọng audit marker được cập nhật **có chủ đích** (không nới assert/không bỏ ca); các cổng liên quan xanh; hiện tại: chưa đổi test; không phải đỏ-trước |
| **AUD-25** giới hạn heap/tài nguyên | Q (log `heap=`) + H | Lặp nhiều write + audit + marker head; đọc `heap=used/cap`, kiểm OOM/không tăng vô hạn; token registry đầy | Không PANIC/OOM trong N chu kỳ `[TK]`; heap bounded theo ngân sách đã đo; registry đầy fail-closed; chưa có ngưỡng chốt ⇒ đo trong KT-866/863, không bịa số |
| **AUD-26** tối thiểu hoá summary | H + Q | Local/Agent `save` nội dung nhạy cảm (vd. 512 B); đọc audit/log | Audit không chứa toàn bộ nội dung tệp; chỉ target/độ dài/tóm tắt; token/hash/tag không có; `summary` ≤300 B; hiện tại: `summarize` chứa `arg:?` ⇒ đỏ |
| **AUD-27** đọc bền host sau tắt | C (như audit-persist) | Sau shut down, trích `/audit.log`; chạy verifier với anchor; so `audit-recover` lần boot sau | Host verify độc lập không tin marker guest; kết quả khớp exit code; hiện tại: audit-persist có CRC/chain nhưng không có anchor/verifier ⇒ đỏ phần mới |
| **AUD-28** marker cũ không vỡ | H/Q | Regex của `audit-persist.sh`/`desktop-sync.sh` trên serial sau khi thêm `audit-head` | `audit-durable`/`audit-recover`/`audit` cũ không đổi nghĩa/định dạng; marker head không chen vào dòng cũ; hiện tại: giữ xanh (thiết kế) |

---

## 6. Rủi ro ưu tiên và quyết định cần Agent 0

### 6.1. Rủi ro ưu tiên

| Mã | Ưu tiên | Rủi ro | Bằng chứng / lý do | Giảm thiểu / task | Còn lại |
|---|---|---|---|---|---|
| R-01 | **P0** | Không có xác thực mạng; ai chạm `/ws` tự nhận `Agent(id)` (scope ghi) hoặc `Remote(id)`; hosted loopback nhận `Local` không token, lại nâng cấp 101 trước khi phân actor | `ws_guest.rs:481-511`; `server.rs:1000-1019`, `:1132-1145`; `policy.rs:182-196` | KT-865: token pre-101, actor/scope từ token, bỏ query; bỏ hosted loopback Local khỏi sản phẩm; KT-867/881 | Token bị đánh cắp/host root; token trong query nếu chọn xấu |
| R-02 | **P0** | Không có CSPRNG trong ảnh product-desktop; token/head tag sẽ yếu nếu dùng thời gian/bộ đếm | `kernel/.../Cargo.toml:109`, `:176`; `guest-ws-direct.sh:227-234`; `spec/abi.toml:188-210`; `entropy.rs:36-41` | D-01: DM + T2 cho `virtio-rng` + `vifast-rngsrv` (hoặc phương án B có APPROVED); fail-closed khi vắng | RNG vẫn có thể bị lỗi phần cứng/ảo; cần test ca âm, không fallback |
| R-03 | **P0** | Audit không đầy đủ/không một cổng: Local save, Resize accepted, lease lifecycle | `user/uigw/src/lib.rs:1205-1269`; `gateway.rs:639-652`, `:763-775`, `:206-247` | KT-866 một cổng + audit bắt buộc | Nợ RAM audit, thứ tự backend-audit |
| R-04 | **P0** | Audit fail-soft: `Tamper`/mất store vẫn cho ghi; lỗi sink bị nuốt | `termsrv_audit.rs:19-21`, `:317-342`; `policy.rs:317-322` | D-06 fail-closed/read-only; sink Result; test AUD-07/08 | Hiệu ứng trước audit khi crash; host root |
| R-05 | **P0** | Cắt đuôi/cuộn/ghi lại toàn bộ log không phát hiện được; chưa có head ngoài/verifier; marker serial dễ bị chèn giả qua terminal | `kt847-hash-chain...:40-41`; serial dùng chung `termsrv_qemu.rs:1310-1368` | D-07: head marker tag boot + anchor store bền + verifier; test AUD-11..19 | Cửa sổ unanchored; host root; anchor mất |
| R-06 | **P0** | Pending Confirm không TTL, không huỷ khi disconnect/revoke; token bị thu hồi vẫn có thể được duyệt sau | `gateway.rs:72-77`, `:206-223`, `:1006-1066` | D-08; KT-865+866; test AUTH-14/AUD-22 | Local vẫn có thể bị lừa duyệt ticket hợp lệ khác |
| R-07 | **P0** | Hosted server: `/audit`,`/health` không auth; `role=local` loopback; hard-code `Remote(2)` control; `--bind` mở | `server.rs:373-375`, `:422`, `:1000-1019`, `:1132-1193`; `main.rs:233` | D-05: bỏ/ẩn dev server khỏi sản phẩm, token cho mọi network, loopback guard KT-867, KT-881 | Nếu người dùng vẫn chạy hosted dev: cửa sổ Local CSRF; tài liệu cấm |
| R-08 | **P1** | Legacy serial `Agent(1)` và relay/hosted role query vẫn là backdoor trên đường sản phẩm | `user/uigw/src/lib.rs:678`; `desktop_relay_cli.rs:417-443`; `D2-380` | D-05, D-13; KT-865 bỏ role; KT-881 gỡ relay/dev bridge; reserve ID | Trong giai đoạn chuyển, chỉ dev, không bind mạng |
| R-09 | **P1** | Audit `/audit.log` chỉ được bảo vệ ở lớp Files UI; `fssrv` chưa chặn unlink/rename/ghi đè | `user/fssrv/src/server.rs:350-380`; `user/uigw/src/files_fs.rs:53-56` | D-10 (fssrv/service-level), nếu chưa làm thì anchor vẫn phát hiện nhưng không ngăn | Local/root vẫn xoá được; host root |
| R-10 | **P1** | Token/header plan: parser hiện không giữ `Authorization`/subprotocol; nếu để token trong query/URL sẽ rò log; Web JS lưu token lâu | `lib/vifast-net/src/ws.rs:399-521`; `web/app.js:749-750`; token chưa có | D-02: header/subprotocol, memory-only, redact log, test AUTH-08/13 | Host/edge độc hại đọc token; Web XSS; host static integrity |
| R-11 | **P1** | Agent default quá rộng (Terminal::run, mọi button click...) và heuristic shell không phải sandbox; prompt injection/Confirm fatigue | `policy.rs:59-91`, `:329-375`; `gateway.rs:1219-1228`; `kien-truc...` §5.3 | D-12: default-deny cho actor chưa đăng ký, xem xét cắt Terminal run/Confirm mọi lệnh Agent; token scope hẹp; Local thấy summary chính xác | Local vẫn là người duyệt; xã hội/kỹ thuật xã hội |
| R-12 | **P1** | Không có RTC/đồng hồ tuyệt đối; token không bền được; cross-boot anchor cần host store | `spec/abi.toml:201`; `kernel/vifast-core/src/entropy.rs`; quyết định D-03 | Token ephemeral theo boot v0.1; anchor store host bền; nếu bền token ⇒ thiết kế sau | Trải nghiệm pairing lại mỗi boot; replay token trong một boot |
| R-13 | **P1** | App ngoài chưa có bridge/subtree; nếu thêm `Actor::App` sẽ phá tương thích codec/audit cũ; cross-app chưa enforceable | Chưa có trong code; `KT-869/870` | D-11: giữ ngoài v0.1, thiết kế/red test ở KT-869/870; app token như Agent hẹp | App compromise trong guest TCB? app process capability; kernel compromise |
| R-14 | **P2** | RAM audit không giới hạn + thêm sự kiện/token/head làm tăng heap 64 KiB | `policy.rs:155-158`, `:317-322`; `user/uigw/src/lib.rs:673`; marker ring 16 | AUD-25; ring/stream audit; trần registry/head; đo heap; không nới hằng | Heap vẫn hữu hạn; OOM fail-closed? cần test |
| R-15 | **P2** | Marker serial/terminal chung một kênh; tag boot chỉ bảo vệ chèn text, không bảo vệ đọc serial; serial log host có thể bị cắt; ring marker 16 có thể drop | `termsrv_qemu.rs:1310-1368`; `termsrv_audit.rs:241-247` | D-07 tag + pin boot; host lưu anchor; verifier `UNANCHORED_TAIL`; test AUD-18/19 | Nếu host log mất/cắt: NO_ANCHOR/UNVERIFIED |
| R-16 | **P2** | Token/actor id: hard-code `Remote(2)` scope ở hosted; `Agent(1)` nội bộ trùng namespace; `scope_for` fallback agent_default | `server.rs:375`; `user/uigw/src/lib.rs:678`; `policy.rs:182-196` | D-12/D-13: registry scope, default-deny, reserve/remove Agent(1), bỏ hard-code | Token id/actor vẫn có thể bị dùng lại nếu bug cấp phát; test AUTH-15 |
| R-17 | **P2** | Thay đổi audit semantics (thêm event) làm lệch marker/count của harness cũ (`audit-persist`, `desktop-sync`, `desktop-delete-persist`); dễ bị "sửa test cho xanh" | `test/boot/audit-persist.sh`; `desktop-sync.sh`; `desktop-delete-persist.sh` | AUD-24: cập nhật kỳ vọng có chủ đích, không nới assert; giữ marker cũ; KT-866 review | Rủi ro quy trình nếu ai đó nới test — chặn bằng review |
| R-18 | **P2** | Host proxy/TLS edge (KT-867) chưa có; loopback không phải xác thực; TLS trong guest ngoài v0.1 | `tools/vifast-uigw/src/main.rs:233`; `server.rs:422`; plan §4.3 | KT-867: chỉ loopback mặc định, TLS edge, non-loopback không TLS/token bị chặn; guest vẫn token | TLS termination host tin cậy; token edge; TLS guest sau v0.1 |

### 6.2. Quyết định cần Agent 0 (và đề xuất)

| Mã | Quyết định | Đề xuất của subagent | Ảnh hưởng task / mốc |
|---|---|---|---|
| **D-01** | **RNG guest**: (A) thêm `virtio-rng` + `vifast-rngsrv` vào `product-desktop` (kernel rig + QEMU harness, DM + T2, 0 `spec/`); (B) syscall entropy mới (`spec/abi.toml` + kernel + nâng CSPRNG + `APPROVED` + DM); (C) khác | **A**; nếu chọn B phải có `APPROVED` + DM trước khi sửa `spec/`; RNG là **blocker** cho DoD "RNG guest kiểm" của KT-865. Không chấp nhận C/fallback yếu | DM mới/duyệt, T2; có thể tách task RNG khỏi KT-865 nếu 3 h không đủ; KT-865 chỉ đóng khi RNG xong |
| **D-02** | **Token vận chuyển & Web UX**: (A) `Authorization: Bearer` + `Sec-WebSocket-Protocol` (header; parser/upgrade thay đổi, không `spec/`); (B) query `?token=`; (C) cookie/ticket qua edge | **A**; Web nhập token, memory-only, không query/URL; bỏ hẳn `role/id`; nếu chọn B phải chấp nhận token trong log/lịch sử và cấm log query | KT-865 parser `vifast-net::ws` + `ws_guest` + Web + test; KT-867 edge redact |
| **D-03** | **Token bền hay ephemeral, TTL/seat**: ephemeral theo boot + TTL tick `[TK]` vs lưu hash qua reboot + RTC/seat_id | **Ephemeral v0.1** (an toàn đơn giản; reboot tự vô hiệu); TTL mặc định `[TK]` Agent/Remote 1 h, Remote-control 15 phút, trần 24 h; Local chọn ngắn hơn; token bền là việc riêng post-v0.1 | KT-865; ảnh hưởng UX (pair lại sau reboot) và D-07 anchor cross-boot (anchor vẫn bền) |
| **D-04** | **Local seat & pairing UX**: Local native (bàn phím/màn hình) hay console serial; nơi nhập token Web/Agent; có cho hiển thị token/QR không | Chốt theo `KT-855`; **Local = native seat trong guest**, console serial là host operator tin cậy (dev), **không** có Local qua mạng; pairing chỉ internal Local; hiển thị token một lần; không pairing endpoint | KT-865, KT-855; KT-867/tài liệu KT-874 |
| **D-05** | **Số phận hosted/relay/loopback Local/Agent(1)**: bỏ khỏi sản phẩm ngay trong KT-865 hay để KT-867/KT-881 | **Bỏ khỏi đường sản phẩm**: KT-865 bỏ `?role=` khỏi guest + hosted/relay dùng token (hoặc dev-gate rõ); KT-867 loopback/TLS edge; KT-881 cấm arch guard; **không** giữ loopback=Local cho endpoint mạng; `Agent(1)` serial reserve/remove (D-13) | KT-865/867/881; ảnh hưởng nhiều test hosted/CLI cần đổi sang token — không được giữ backdoor để test dễ |
| **D-06** | **Fail-closed audit**: khi Tamper/không mở store/lỗi sink: read-only Desktop? có cho Local sửa/ghi đặc biệt không? | **Read-only cho write actions** khi audit không bền/nguyên vẹn; lỗi sink runtime ⇒ không Ack + degraded; chỉ Local có đường xử lý riêng được audit/ghi rõ; ghi nợ "effect trước audit" cho post-v0.1 | KT-866; thay đổi hành vi fail-soft hiện tại; cần test AUD-07/08; có thể ảnh hưởng UX khi đĩa lỗi |
| **D-07** | **Head ngoài/anchor/verifier**: chấp nhận kênh serial marker + tag boot + anchor store host bền qua reboot + CLI verifier; ai sở hữu anchor (host launcher, không edge proxy); có chấp nhận giới hạn không chống host root? | **Có**; head marker mỗi record (hoặc thưa hơn nhưng verifier phải báo unanchored); anchor bền theo đĩa/seat; `UNANCHORED_TAIL`/`NO_ANCHOR` không OK; tài liệu nói rõ không chống host root/xoá anchor; CLI do KT-866 làm | KT-866; tên/format marker, CLI, harness; ảnh hưởng test/ops |
| **D-08** | **Confirm TTL/cancel**: thêm token_id/TTL, huỷ khi disconnect/revoke/expiry; mã reject mới `confirm_expired`/`confirm_cancelled` (append `REJECT_CODES`); TTL `[TK]` 5 phút | **Có**; giữ Local-only duyệt; không thực thi ticket đã huỷ; audit; thêm mã cuối bảng, giữ VFAU v1 | KT-865 + KT-866; ảnh hưởng gateway tests/audit markers |
| **D-09** | **Phạm vi audit auth/lease**: lease release/expire/preempt/disconnect, token mint/revoke, token expire/revoke giữa phiên có bắt buộc ghi durable? Handshake fail ghi gì? Cách mã hoá khi không thêm outcome/actor tag? | **Bắt buộc** lease lifecycle + token mint/revoke + token revoke/expire giữa phiên (summary tiền tố, actor hiện có); handshake fail chỉ counter/marker tổng hợp, **không** entry mỗi lần; không thêm outcome/actor tag; mã reject mới append; xác nhận "tương thích đọc cũ" chấp nhận `"unknown"` cho mã mới | KT-865/866; test/harness mới; ảnh hưởng marker cũ (AUD-24) |
| **D-10** | **Bảo vệ `/audit.log` ở fssrv**: thêm rule chặn unlink/rename/ghi đè (và có chặn đọc/ghi bởi non-audit client?) trong KT-866 hay task riêng; có sửa `spec/protocols/fs.vidl` không? | **Có rule ở fssrv** (không sửa spec nếu chỉ đổi hành vi user-space; nếu muốn ghi rõ spec ⇒ cần `APPROVED`); tối thiểu chặn unlink/rename/ghi đè, audit service có đường append; đọc audit giới hạn post-v0.1 nếu chưa | KT-866 hoặc task mới; test AUD-20; ảnh hưởng shell/Files; không được để Local/Agent xoá log im lặng |
| **D-11** | **Actor cho app ngoài**: thêm `Actor::App(u32)` vào `vifast-ui-proto` + codec/audit (tag 3) ngay, hay giữ app bridge scoped + token Agent trong v0.1? | **Không thêm `Actor::App`** trong v0.1; app bridge/subtree ở KT-869/870; nếu app cần action gateway thì token `Agent(id)` hẹp; tag/version mới phải thiết kế cẩn thận sau; test cross-app ở KT-869/870 | KT-869/870; tránh phá tương thích VFAU/UI proto; KT-864 threat model ghi nhận actor nhưng chưa enforceable |
| **D-12** | **Scope profile/default**: fixed profiles (Remote-ro, Remote-control, Agent-default) hay custom; có giữ `Remote(2)` control/global; có cắt `Terminal::run` khỏi Agent mặc định / bắt Confirm mọi lệnh Agent? Default-deny actor chưa đăng ký | **Fixed profiles v0.1**, **default-deny** actor chưa đăng ký (`scope_for` không fallback `agent_default` cho mạng); bỏ hard-code `Remote(2)` khỏi sản phẩm; Agent token chỉ qua registry; xem xét cắt Terminal run hoặc confirm mọi lệnh Agent (không tuyên bố heuristic shell là sandbox); Remote-control chỉ khi Local bật | KT-865/866; ảnh hưởng policy tests/UX Agent; nếu giữ Terminal run phải ghi rõ rủi ro |
| **D-13** | **Namespace actor id / `Agent(1)` serial**: reserve/remove `Agent(1)`, hay bỏ hẳn serial relay khỏi product | Reserve `Agent(1)` cho đến khi KT-881 gỡ; token id do guest cấp, không trùng; remove internal `Agent(1)` khi guest-direct/KT-881 xong; không để token nào map vào Local | KT-865/881; test AUTH-15; ảnh hưởng relay/desktop-sync dev |
| **D-14** | **Tối thiểu hoá summary audit**: `summarize` hiện đưa `arg:?` (có thể là nội dung tệp) vào audit; `save` có cần ghi content không? | **Không ghi nội dung tệp/secret**; `save` chỉ target/độ dài/tóm tắt; `Terminal::run` giữ lệnh để truy trách nhiệm nhưng cắt ≤300 B và tránh secret; token/hash/tag tuyệt đối không vào summary | KT-866; test AUD-26; ảnh hưởng `gateway.rs:1219-1228`, harness đọc summary; không phá format VFAU |

*Ghi chú:* D-01/D-02/D-05/D-07 có thể làm thay đổi phạm vi KT-865/KT-866 khá nhiều; nếu Agent 0 muốn giữ KT-865 trong 3 h, tách RNG/WS parser/token store thành task lát cắt trước (không nới DoD, không tuyên bố đóng khi chưa đủ). `APPROVED` duy nhất có thể cần là nếu chọn D-01B (syscall entropy chạm `spec/abi.toml`) hoặc D-10 nếu sửa `spec/protocols/fs.vidl`; mọi phương án còn lại **không chạm `spec/`**.

---

## 7. Việc ngoài v0.1 (ghi rõ để không tuyên bố quá mức)

- **TLS/mTLS trong guest**, certificate pinning, chống MITM khi không có edge TLS, WSS do guest kết thúc; hiện chỉ TLS edge host dev preview (`KT-867`), guest chỉ token.
- **Token bền qua reboot**, RTC/wall-clock hạn dùng, refresh token, thu hồi bền ngoài guest, stable seat identity, pairing từ xa/IdP/WebAuthn/OAuth/SSO, tài khoản nhiều người dùng.
- **Chống host root / TPM / secure boot / attestation / remote append-only anchor / transparency log / MAC-key audit**: hash-chain + anchor host chỉ chống sửa đĩa guest/không có host; không bảo vệ trước host root, xoá/sửa anchor, snapshot rollback toàn hệ thống.
- **Audit trước hiệu ứng (transactional write-ahead)** và rollback backend khi audit lỗi; fs journal; chỉ ghi nợ cửa sổ crash hiện tại.
- **Xoay vòng/retention/nén/log shipping audit**, log đa file, tìm kiếm audit phía client/agent, quyền đọc audit cho người dùng phổ thông.
- **Actor::App** và cross-app sandbox đầy đủ ngoài capability kernel + scoped subtree (chỉ thiết kế ở KT-869/870); app code signing, manifest enforcement nâng cao, quota động.
- **Scope tuỳ chọn từng node/action, policy UI nâng cao, rate limit theo node/token phức tạp, dry-run/plan/execute**, xác nhận hai người, tự động phê duyệt theo trường hợp.
- **TLS edge production hardening, rate limit WAN, chống DDoS, reverse proxy auth, cookie/session/WebAuthn**, phát hiện bất thường; host proxy không bao giờ là nguồn thẩm quyền.
- **Hosted server `serve`/`relay` như sản phẩm**: chỉ dev; `KT-881` gỡ khỏi ảnh sản phẩm; không bảo đảm an toàn cho dev server public.
- **Sandbox shell/terminal**: `is_destructive_cmd` không phải parser đầy đủ; cấm coi nó là ranh giới; exec hạn chế/seccomp/capability cho shell ngoài phạm vi v0.1.
- **Kernel entropy syscall** (nếu không chọn D-01A) và mọi thay đổi kernel/`spec/` khác ngoài DM-18 / DM được duyệt.
- **Ghi audit read/Key/keystroke, bảo vệ nội dung clipboard/preview**, chống side channel, memory forensic, DMA/host attack; kernel/TCB compromise ngoài mô hình.
- **Sửa `/audit.log` bằng fssrv rule** nếu D-10 chọn hoãn (sẽ thành nợ có tên, không phải mặc định an toàn).

---

## 8. Nguồn & tham chiếu chính

- Yêu cầu/DoD: `agent/QUEUE.md:30-33`; `agent/JOURNAL/v0.1-ke-hoach-20261219.md:125-135`, `:210-224`, `:280-297`; `agent/DEMAND.md` (`DM-11`, `DM-18`); `agent/DECISIONS.md:101` (`D2-380`), `D2-387..D2-391`; `docs/hien-trang/05-ui-gateway.md` §2, §3; `agent/JOURNAL/kien-truc-headless-ui-gateway.md` §5.
- Hiện trạng xác thực/giao thức: `lib/vifast-ui-proto/src/msg.rs:4-5`, `:116-122`, `:193-200`; `user/uigw/src/ws_guest.rs:15-24`, `:38-49`, `:479-511`, `:594-703`; `tools/vifast-uigw/src/desktop_relay_cli.rs:417-443`, `:455-486`; `tools/vifast-uigw/src/server.rs:373-375`, `:422`, `:1000-1019`, `:1132-1193`; `tools/vifast-uigw/src/main.rs:233-240`; `tools/vifast-uigw/web/index.html:79-85`; `tools/vifast-uigw/web/app.js:749-750`, `:786-796`, `:550`, `:653`; `test/boot/guest-ws-direct.sh:5-6`, `:227-234`.
- TCB register/nội bộ: `user/uigw/src/lib.rs:671-678`, `:905-943`, `:1205-1269`; `user/programs/termsrv_qemu.rs:286-293`, `:1180-1195`, `:1310-1368`, `:1606-1620`; `user/programs/termsrv_audit.rs:14-21`, `:241-247`, `:315-342`.
- Policy/lease/confirm: `lib/vifast-gateway-core/src/gateway.rs:72-77`, `:184-247`, `:416-523`, `:575-636`, `:639-789`, `:816-1067`, `:1070-1164`, `:1219-1228`; `lib/vifast-gateway-core/src/policy.rs:36-115`, `:151-159`, `:178-196`, `:212-224`, `:252-304`, `:317-375`.
- Audit/hiện trạng bền: `lib/vifast-gateway-core/src/audit_store.rs:7-30`, `:60-70`, `:140-147`, `:249-256`, `:578-690`; `user/uigw/src/audit_fs.rs:100-183`; `user/uigw/src/files_fs.rs:53-56`, `:146-177`; `user/fssrv/src/server.rs:204-248`, `:350-380`; `test/boot/audit-persist.sh`; `test/boot/desktop-sync.sh`; `test/boot/desktop-delete-persist.sh`; `agent/JOURNAL/kt847-hash-chain-20261218.md:40-41`.
- RNG/ABI/heap: `kernel/vifast-kbin-riscv64/Cargo.toml:109`, `:176`; `kernel/vifast-core/src/entropy.rs:36-41`; `spec/abi.toml:188-210`; `user/rngsrv/src/dev.rs:639-660`; `user/programs/rng_qemu.rs`; `test/boot/rng.sh`; `user/uigw/src/lib.rs:673`.
- Xác nhận phạm vi KT-864: 0 dòng sửa sản phẩm; tệp này chỉ là thiết kế/đề xuất. Các tệp/tham chiếu trong tài liệu dùng đường dẫn tương đối từ `agent/JOURNAL/` hoặc đường dẫn repo; khi đối chiếu, đọc bản tại worktree `task/kt864` (base `40b6417b`) — không sửa `main`.

---

## 9. Truy vết nhanh (tóm tắt yêu cầu → quyết định/test)

| Yêu cầu nguồn | Phần thiết kế | Test chính | Task |
|---|---|---|---|
| Pairing qua Local, token mạnh, lưu hash/actor/scope/hạn | §2.5, §3.1, §3.2 | AUTH-01, 04, 05, 07, 12, 13, 15 | KT-865 |
| Actor từ token, không từ query; bỏ `?role=` | §1.1, §3.1, §3.4 | AUTH-02, 03, 06, 17 | KT-865 |
| Scope Agent/app; Remote mặc định read-only; Local duy nhất Confirm | §3.2, §3.3, §3.5 | AUTH-09, 11, 14; AUD-04, 22 | KT-865/866 |
| Một cổng policy; audit mọi action ghi (Local save, resize accepted) | §4.1, §4.2 | AUD-01, 02, 03, 06, 09 | KT-866 |
| Hash-chain/lưu bền/head ngoài/checkpoint/verifier; chống cắt đuôi/cuộn; tương thích | §1.3, §4.3, §4.4, §4.5 | AUD-10..19, 23, 24, 27, 28 | KT-866 |
| RNG guest kiểm; Local không bị giả | §3.7, §2.5, §3.4 | AUTH-06, 12, 13 | KT-865 (+DM D-01) |
| TLS edge/loopback guard, guest vẫn enforce token | §1.4, §2.3, §6.1 R-07/R-18 | AUTH-06/16/17; host edge tests (KT-867) | KT-865/867 |
| App ngoài/subtree/cross-app | §2.2, §3.2, §6.2 D-11 | KT-869/870 (sau) | KT-869/870 |
| DoD "không sửa code" KT-864 | Toàn tài liệu, §0, §8 | — | KT-864 |

*Hết KT-864.*
