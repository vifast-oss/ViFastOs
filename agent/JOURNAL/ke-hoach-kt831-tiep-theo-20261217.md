# Kế hoạch kỹ thuật tiếp theo — Hoàn tất KT-831 (U3), KT-742 (U2) & Lộ trình sau U3

> **Nguồn**: `antigravity-planner` (Agent 0 — chế độ chỉ suy nghĩ, không gọi tool), model `gemini-4-neon-high`, conversation `5d121a3c-6f1c-4971-bd68-0f8de6b52d21`, 602,7 s, ngày 2026-12-17. Bản tinh chỉnh sau khi Lead đối chiếu mã nguồn tại `c279b3c0` (`dirty=0`): sửa `150` (là `lease_ttl`, không phải `EventLog`; `MAX_EVENT_LOG=256`), xác nhận `ConfirmAccepted` đã nối, `Action::Session(Confirm).is_write() == false`, `MAX_INIT_PAGES=96`, bổ sung quyết định về "Files thật" (`KT-835`).
>
> **Phạm vi phê chuẩn**: đây là kế hoạch do Agent 0 tư vấn; các mục cần `APPROVED`, ghi `QUEUE.md`/`DECISIONS.md`, mở `spec/` hoặc thêm task mới vẫn theo `AGENTS.md` §3 (`D2-04`, `D2-22`, `D2-371`).

> **Bản tinh chỉnh (Agent 0 — thuần suy nghĩ, đã đối chiếu mã nguồn Lead kiểm chứng)**  
> Mốc nền: `main` tại `c279b3c0` (`dirty=0`, 4 commit chưa push so với `origin/main = 89350957`).  
> Tuân thủ: `AGENTS.md`, `D2-04`, `D2-05`, `D2-07`, `D2-17`, `D2-22`, `D2-241`, `D2-256`, `D2-371`, `D2-373`.

---

## 1. Đánh giá hiện trạng & Thứ tự ưu tiên

### 1.1. Hiện trạng đã xác minh tại `c279b3c0`
- **Đã đạt**:
  - T2 `./bin/vifast gate --fast` PASS `105/105` (`1001425 ms`, `build-inputs=ce2aa03205e6af0d`, `kernel-inputs=31711eee20cd49ed`, `dirty=0`).
  - Đã vá regression `ktest-ipc` (`3527414a`) và hạ heap ảnh desktop còn 16 trang = 64 KiB (`rt_heap_64k`, `ae0e9bbb`).
  - Đường Confirm native đã nối sẵn trong [termsrv_qemu.rs](../../user/programs/termsrv_qemu.rs#L770-L782) (`sync_confirm_from_gateway`) và [termsrv_qemu.rs](../../user/programs/termsrv_qemu.rs#L860-L920) (`poll_keyboard` gọi `confirm_approve` ở `:891`, `confirm_reject` ở `:910`).
  - `Action::Session(SessionOp::Confirm { .. }).is_write()` đã là `false` ([msg.rs](../../lib/vifast-ui-proto/src/msg.rs#L164-L169): chỉ `Invoke`/`SetValue`/`Key` trả `true`).
  - `tree_mut()` chỉ có duy nhất 1 caller tại [user/uigw/src/lib.rs](../../user/uigw/src/lib.rs#L412) (xóa sạch được).
- **Các khoảng trống chặn đóng KT-831**:
  1. **Lỗ hổng G4 (A2)**: [gateway.rs](../../lib/vifast-gateway-core/src/gateway.rs#L341-L357) còn miễn trừ lease `!matches!(actor, Actor::Local)`; `sync_terminal_text()` dùng `tree_mut()` bỏ qua `seq`/`EventLog`/`Delta`; chưa có 4 test đỏ-trước G4/Delta.
  2. **Đồng hồ TTL, bộ nhớ bump 64 KiB & đồng bộ (A3)**: `Gateway::tick(now_tick)` ([gateway.rs](../../lib/vifast-gateway-core/src/gateway.rs#L179)) chưa bao giờ được gọi trong guest ⇒ `lease_ttl=150` không trôi; `user/runtime` dùng **bump allocator không free** (`64 KiB`, [user/runtime/lib.rs](../../user/runtime/lib.rs#L1010-L1014)) trong khi `sync_terminal_text` gọi trực tiếp sau mỗi `append_term_text` ([termsrv_qemu.rs](../../user/programs/termsrv_qemu.rs#L852-L854)); chưa tách log marker `[UIGW]` với luồng COBS trên serial.
  3. **Khoảng trống kiến trúc "Files thật"**: `DesktopBackend::init` ([user/uigw/src/lib.rs](../../user/uigw/src/lib.rs#L158-L194)) đang dùng 2 node demo trong RAM (`hello.txt`/`notes.txt`), chưa đọc/ghi `fssrv` (`fs.vidl`). Cần chốt phạm vi trung thực (xem mục 2).
  4. **Thiếu e2e 2 mặt (A4)**: chưa có `test/boot/desktop-sync.sh` kiểm chứng Native ↔ Web/Agent ↔ Confirm ↔ Audit ↔ Reconnect ↔ Bump-heap stability.
  5. **Bằng chứng máy ở `inputs` mới chưa xanh**: `nightly --core` fail tại `ae0e9bbb` (`mutation rc=143`, `Terminated: 15`, tổng `558 + 758 + 2295 = 3611 s` — khớp ngưỡng timeout 1 giờ từ ngoài); `nightly --soak` fail **2/2** ở bước 7 `pmemsave-ring` (`[28,8,8,8,...]` và `[30,8,8,8,...]`).
  6. **Sổ sách & git lệch**: 4 commit chưa push; `agentctl lint --strict-state` FAIL 2 lỗi (`E_STATE_COUNT` 69 vs 70, `E_STATE_HEAD_DRIFT` `9dbb15c1` vs `c279b3c0`).

### 1.2. Thứ tự ưu tiên: **ĐÓNG TRỌN KT-831 TRƯỚC, KHÔNG LÀM KT-742 SONG SONG**
- **Lý do**:
  1. KT-742 (audit bền trên `fssrv`, `DM-11` lát guest) phụ thuộc trực tiếp vào hợp đồng `Gateway` → `Policy` → `Confirm` → `Audit` của A2. Làm song song trên mã đang có lease bypass và `tree_mut()` sẽ gây sai chuỗi audit và xung đột tệp trực tiếp (`gateway.rs`, `user/uigw/src/lib.rs`, `tools/vifast-uigw/`, `STATE.md`, `K6-EVIDENCE-CURRENT.md`).
  2. Gom 1 lần chạy nặng T2 + `nightly --core` (~2 h) + `nightly --soak` (~35 p) sau khi hoàn tất A2+A3+A4 + vá `pmemsave-ring`, tránh tốn nhiều lượt cổng.

### 1.3. Điều kiện chốt **KT-831 DONE** (DoD trung thực)
1. **A2 xong**: xóa `!matches!(actor, Actor::Local)` khỏi `gateway.rs:342`; xóa `pub fn tree_mut()`; có ≥ 4 test đỏ-trước (3 test G4 + 1 test Delta/seq) kèm bằng chứng vế đỏ trước vá và xanh sau vá.
2. **A3 xong**: nối `Gateway::tick(now_tick)` bằng đồng hồ thật/nhịp thực trong guest; chuyển `sync_terminal_text` sang `apply_backend_text` có coalescing theo vòng poll + kiểm soát cấp phát an toàn trên bump allocator 64 KiB; xác nhận `flush_gateway_out()` sau `confirm_approve`/`confirm_reject`; giữ init snapshot cho relay cache + hỗ trợ re-`Attach` (`last_seq`); thêm marker `[UIGW]` và `--serial-log` trên relay.
3. **Phạm vi Files trung thực**: ghi rõ trong DoD, `desktop-sync.sh`, `STATE.md`, và `docs/hien-trang/05-ui-gateway.md` rằng KT-831 chốt **hạ tầng đồng bộ 2 mặt Native↔Web/Agent + Lease + Confirm + Audit + Terminal thật**, còn panel Files trong `DesktopBackend` dùng node fixture trong RAM (`hello.txt`/`notes.txt`); nối Files thật qua `fssrv`/`fs.vidl` tách thành task riêng **`KT-835`** ngay sau/cùng cụm `KT-742`.
4. **A4 xong**: `test/boot/desktop-sync.sh` đạt `15/15`, đã nối vào `gate --fast` (`106/106`), có bằng chứng vế đỏ chạy trên ảnh build từ `c279b3c0`.
5. **Cổng xanh 100% trên cây sạch (`dirty=0`) cùng 1 cặp `build-inputs`/`kernel-inputs`**:
   - `./bin/vifast check` PASS;
   - `./bin/vifast agentctl lint --strict-state` PASS;
   - `./bin/vifast gate --fast` (T2) PASS `106/106` (`skipped=0 failed=0`);
   - `./bin/vifast nightly --core` PASS `3/3` (L1 400k + Miri + mutation `41/41`);
   - `./bin/vifast nightly --soak` PASS `7/7` (đã vá gốc rễ `pmemsave-ring`, không retry lấy xanh).
6. Đã cập nhật `K6-EVIDENCE-CURRENT.md`, `STATE.md`, `NOW.md`, `QUEUE.md` (`KT-831 → DONE` do Agent 0 ghi) và đã `git push`.

---

## 2. Quyết định kiến trúc cho khoảng trống "Files thật" (`DesktopBackend` vs `fssrv`)

### 2.1. Phân tích đánh đổi hai phương án
- **Phương án (a) — Nối Files thật vào `Gateway` ngay trong KT-831**:
  - Đòi hỏi: cấp endpoint/cap tới `fs_qemu` cho `termsrv` trong `kernel/vifast-kbin-riscv64/proc_termsrv.rs` (đổi `kernel-inputs`), thêm client `fs.vidl` vào `termsrv_qemu.rs` (tăng kích thước binary đối diện `MAX_INIT_PAGES=96` và tăng áp lực bump heap 64 KiB), thêm cơ chế outbox side-effect (`PendingFsOp`) giữa `DesktopBackend` thuần và `termsrv`, upsert danh sách file động + e2e kiểm xóa file thật qua 2 lần boot.
  - Rủi ro: vượt trần ≤ 3 giờ/task (`AGENTS.md` §7), trộn thêm thay đổi kernel/cap trước khi đo được biên bump heap 64 KiB của A2/A3, và trùng lặp công việc cấp cap `fssrv` với **KT-742** ngay kế sau.
- **Phương án (b) — CHỐT CHỌN: Đóng KT-831 trung thực ở tầng hạ tầng đồng bộ + Terminal thật + node Files fixture; tách "Files thật trên `product-desktop`" thành task chuyên biệt `KT-835` (≤ 3 h) nối liền với `KT-742`**.
  - **Lý do chọn (b)**:
    1. Giữ KT-831 gọn, đúng hạn ≤ 3 h, tập trung đóng dứt điểm lỗ hổng G4 (lease/tree_mut), Confirm/Audit, bump-heap 64 KiB, e2e `desktop-sync.sh`, và chốt lại T2/nightly/soak.
    2. **Không ngầm giả định**: mọi tài liệu, comment trong `desktop-sync.sh`, `STATE.md` và `05-ui-gateway.md` đều ghi tường minh: *"panel Terminal nối shell thật; panel Files trên `product-desktop` đang dùng fixture in-memory (`hello.txt`/`notes.txt`) để kiểm chứng đường Confirm/Policy/Audit đa mặt; kết nối `fssrv` thật là `KT-835`"*.
    3. **Kiến trúc đúng cho `KT-835` + `KT-742`**: trong `product-desktop`, Gateway đã chạy **trong guest**, nên **KHÔNG** thêm rig `fsbridge` (vốn là cầu text qua serial dành cho host-side gateway U1/U2 và sẽ tốn thêm slot `MAX_PROCS=12` + init pages). Thay vào đó, ở cụm `KT-742`/`KT-835`, cấp **1 kết nối IPC `fs.vidl` trực tiếp từ `termsrv` (hoặc service `uigw`) sang `fs_qemu`** để phục vụ đồng thời cả 2 mục tiêu: (1) ghi Audit bền (`KT-742`) và (2) đồng bộ cây Files thật + thực thi `open`/`delete` thật (`KT-835`) mà **0 tốn thêm tiến trình/slot mới**.

### 2.2. Kiểm tra nền cần làm sớm cho `KT-742` / `KT-835` (đọc trước, chưa sửa trong KT-831)
- Đọc [kernel/vifast-kbin-riscv64/build_desktop.rs](../../kernel/vifast-kbin-riscv64/build_desktop.rs) và [kernel/vifast-kbin-riscv64/src/proc_termsrv.rs](../../kernel/vifast-kbin-riscv64/src/proc_termsrv.rs) để ghi nhận vào journal:
  1. Bảng phân bổ slot trong `MAX_PROCS = 12` của ảnh `product-desktop` (xác nhận `fs_qemu` ở slot nào, còn bao nhiêu slot rảnh).
  2. Tổng số trang ảnh khởi tạo hiện tại so với `MAX_INIT_PAGES = 96` ([init_pages.rs](../../kernel/vifast-plat-riscv64/src/init_pages.rs#L71)) và biên VA dưới `USER_IPC_BUFFER_VA = 0x400E_0000`.
  3. Nếu sau này ghép `fs.vidl` client vào `termsrv` làm tăng kích thước sát `MAX_INIT_PAGES = 96` hoặc ép bump heap 64 KiB, phương án dự phòng đã có sẵn: tách client `fs.vidl` nhẹ (chỉ `readdir`/`read`/`unlink`/`append`) hoặc tách tiến trình con trong slot rảnh của `MAX_PROCS = 12`, tuyệt đối không nới ngưỡng `MAX_PROCS`/`MAX_OBJECTS`.

---

## 3. Thiết kế chi tiết A2 — G4 Lease, `tree_mut()` và 4 test đỏ-trước

### 3.1. Sửa [lib/vifast-gateway-core/src/gateway.rs](../../lib/vifast-gateway-core/src/gateway.rs)
1. **Gỡ miễn trừ lease ở bước 6 (`:341-357`)**:
   ```rust
   if env.action.is_write() && self.lease.map(|(c, _)| c) != Some(client) {
       self.reject(
           client, actor, env.action_id, env.action.node(), ...,
           RejectReason::NoWriteLease, "no_write_lease", &mut out,
       );
       return out;
   }
   ```
   - Không cần sửa `is_write()` (`Action::Session(SessionOp::Confirm { .. }).is_write()` đã là `false` tại [msg.rs](../../lib/vifast-ui-proto/src/msg.rs#L164-L169)), nhờ đó `Actor::Local` vẫn duyệt được `Confirm` ngay cả khi `Actor::Agent(1)` đang nắm write lease.
2. **Xóa `pub fn tree_mut(&mut self)`** (chỉ có 1 caller tại `user/uigw/src/lib.rs:412`).
3. **Thêm API backend có kiểm soát + getter read-only**:
   - `pub fn lease_holder(&self) -> Option<ClientId>` và `pub fn current_seq(&self) -> Seq` (nếu chưa public).
   - `pub fn apply_backend_text(&mut self, node: NodeId, text: &str) -> Vec<Delivery>`:
     - Nếu `node` tồn tại và `Value::Text(cur) == text` → trả `Vec::new()` (no-op, không tăng `seq`, không cấp phát, không phát delta rác).
     - Nếu khác: cập nhật `n.value` (tái sử dụng `String::clear(); s.push_str(text)` nếu đã là `Value::Text` để tiết kiệm bump heap), tăng `version` và `seq`, đẩy `Event::Delta` vào `self.log` (cắt theo trần ring), và tạo `Delivery` cho mọi client đã `Attach`.
     - **Không** đòi write lease (stdout của shell là sự kiện hệ thống) và **không** đổ vào `AuditLog` mỗi dòng stdout.
4. **Kiểm tra re-`Attach` trên client đã attach**:
   - Xác minh trong `gateway.rs` xem khi `remote_client` (đã `Attach` sẵn lúc init) nhận lại `SessionOp::Attach { last_seq }` từ WS client mới/reconnect thì trả về gì:
     - `last_seq: None` hoặc quá cũ ngoài `self.log` ⇒ phải trả `Event::Snapshot` mới nhất.
     - `last_seq: Some(s)` còn trong `self.log` ⇒ phải trả đủ các `Event::Delta` có `seq > s`.
   - Nếu nhánh `Attach` hiện đang từ chối hoặc bỏ qua client đã attach, bổ sung hỗ trợ idempotent re-`Attach` + unit test.

### 3.2. Sửa [user/uigw/src/lib.rs](../../user/uigw/src/lib.rs)
1. **Không xin lease cho `Local` trong `GuestDesktop::new()`**: để lúc rảnh sau boot, `Agent(1)` qua WS có thể xin lease bình thường mà không bị kẹt bởi lease Local.
2. **Thêm `ensure_local_lease(&mut self)`**:
   - Trước mỗi write action từ bàn phím vật lý (`send_local_action` khi `action.is_write()`): nếu `self.gw.lease_holder() != Some(self.local_client)`, gọi `Action::Session(SessionOp::RequestWrite { .. })` từ `self.local_client` (tận dụng quyền preempt hợp lệ ở `gateway.rs:586-589`, phát sự kiện `LeaseChanged` ra serial và ghi audit chuyển quyền), rồi mới gửi write action.
   - `confirm_approve()` và `confirm_reject()` **không** gọi `ensure_local_lease()`.
3. **Biểu diễn Actor (Zero-Trust Host Relay — không sửa `spec/` hay `vifast-ui-proto` v1)**:
   - Bàn phím native trong guest = `Actor::Local` duy nhất (có quyền preempt lease & duyệt `Confirm`).
   - Kênh serial relay (`hub --desktop-relay`) = `Actor::Agent(1)` (bắt buộc xin lease, đi qua `Policy`, thao tác rủi ro phải `RequireConfirm` trên native). Không bao giờ cho phép frame từ host giả danh `Actor::Local`.
4. **Đổi `sync_terminal_text(&mut self, text: &str)`**: gọi `self.gw.apply_backend_text(terminal, text)` rồi đẩy `Delivery` vào hàng đợi out (bỏ `tree_mut()`).

### 3.3. 4 test đỏ-trước (chạy xác nhận ĐỎ trên `c279b3c0` trước khi vá)
Đặt 3 test G4 tại [lib/vifast-gateway-core/tests/g4_lease_confirm.rs](../../lib/vifast-gateway-core/tests/g4_lease_confirm.rs) và 1 test trong `#[cfg(test)]` của [user/uigw/src/lib.rs](../../user/uigw/src/lib.rs):

1. **`local_and_remote_without_lease_cannot_mutate_directly`** (gồm cả `remote_without_lease_cannot_mutate_directly` + vế `Local`):
   - *Kịch bản*: `Local` gọi `connect` + `Attach` (không `RequestWrite`), gửi 1 write action (`SetValue`/`Invoke`); tương tự cho `Agent(1)` khi chưa giữ lease.
   - *Vì sao ĐỎ trên `c279b3c0`*: vế `Local` lọt qua do `!matches!(actor, Actor::Local)` ở `gateway.rs:342`.
   - *Kỳ vọng sau vá*: cả hai bị `Reject(NoWriteLease)`, `version` không đổi, audit ghi `no_write_lease`; sau `RequestWrite` thì ghi được; khi `Local` preempt lease của `Agent(1)`, write kế tiếp của `Agent(1)` bị `NoWriteLease`.
2. **`agent_cannot_self_approve_confirm`**:
   - *Kịch bản*: `Agent(1)` xin lease, gửi action `delete` trên node kích hoạt `RequireConfirm` → nhận `ticket`. `Agent(1)` và `Remote(2)` gửi `SessionOp::Confirm { ticket, approve: true }`. Bổ sung unit test trên `GuestDesktop::feed_serial()` bơm COBS `Confirm(approve=true)` từ serial.
   - *Kỳ vọng*: bị từ chối quyền duyệt, ticket còn nguyên, backend không thực thi, audit ghi nỗ lực tự duyệt bị chặn.
3. **`agent_propose_local_approve_audits_chain`**:
   - *Kịch bản*: `Agent(1)` xin lease, đề xuất `delete` (`RequireConfirm`) → nhận `ticket`. Trong khi `Agent(1)` **vẫn đang giữ lease**, `Local` gửi `Confirm { ticket, approve: true }` (nhánh 1) và `approve: false` + replay ticket lần 2 (nhánh 2). Kèm assert hồi quy `Action::Session(Confirm{..}).is_write() == false`.
   - *Kỳ vọng*: `Local` duyệt thành công không cần cướp lease; action chạy đúng 1 lần; `AuditLog` đủ chuỗi `RequestWrite(Agent)` → `ConfirmRequired(Agent, ticket)` → `Confirm(Local, approve, ticket)`; replay bị từ chối.
4. **`terminal_sync_updates_seq_and_delivers_delta`** (`user/uigw/src/lib.rs`):
   - *Kịch bản*: gọi `sync_terminal_text("hello\n")` 2 lần liên tiếp với cùng nội dung.
   - *Vì sao ĐỎ trên `c279b3c0`*: `tree_mut()` không tăng `seq` và không phát khung `Delta` vào `drain_out()`.
   - *Kỳ vọng sau vá*: lần 1 tăng `seq` +1 và sinh 1 `Delta` chứa `"hello\n"`; lần 2 no-op (`seq` giữ nguyên, 0 frame).

---

## 4. Thiết kế chi tiết A3 — Tick TTL, Bump-heap 64 KiB, Relay cache & Marker

### 4.1. Nối `Gateway::tick(now_tick)` trong guest (không thêm ABI kernel)
- **Cấm tuyệt đối** tăng `now_tick += 1` mỗi vòng poll không ngủ (vòng lặp bận chạy 150 vòng trong < 1 ms sẽ làm hết hạn `lease_ttl=150` tức thì!).
- **Nguồn thời gian (kiểm tra theo thứ tự ưu tiên trong `vifast_user_abi` / `termsrv_qemu.rs`)**:
  1. *Ưu tiên 1*: Nếu `vifast_user_abi` đã có hàm đọc đồng hồ đơn điệu (ví dụ `clock_ns`/`uptime_ms`/syscall sẵn có trong `spec/abi.toml`), quy đổi `now_tick = elapsed_ms / 100` (nhịp 10 Hz ⇒ `lease_ttl = 150` tương ứng **15 giây**, `Policy::new(120)` tương ứng **12 giây** — vừa đủ cho người dùng thật, vừa ngắn gọn nếu cần kiểm TTL).
  2. *Ưu tiên 2 (nếu `termsrv` chỉ có chu kỳ ngủ/timer cố định hoặc `yield` theo tick)*: chỉ cộng `now_tick` khi đã tích lũy đủ khoảng ngủ thực (ví dụ mỗi 100 ms ngủ), không bao giờ cộng trên spin-wait rỗng.
- Gọi `self.gw.tick(now_tick)` đầu mỗi chu kỳ poll của `termsrv_qemu.rs`, nếu có `Delivery` hết hạn lease (`LeaseChanged`) thì đẩy vào `flush_gateway_out()`.

### 4.2. Coalescing terminal & Chiến lược quản lý **Bump Allocator 64 KiB (không free)**
- **Thực tế đã kiểm chứng**:
  - `Gateway::new(..., 150, Policy::new(120))` dùng `lease_ttl = 150`, `rate_window_ticks = 120`, và `MAX_EVENT_LOG = 256` ([gateway.rs](../../lib/vifast-gateway-core/src/gateway.rs#L19), cắt tại `:804`).
  - `user/runtime` là **bump allocator không thu hồi bộ nhớ** với trần `rt_heap_64k = 64 KiB` ([user/runtime/lib.rs](../../user/runtime/lib.rs#L1010-L1014)). Vì không có `free()`, mọi `String`/`Vec` tạo mới rồi drop đều **tiêu hao vĩnh viễn** 64 KiB!
- **Bắt buộc đo trước khi đổi hằng số lõi**:
  - In `# [UIGW] ready heap=<used>/<cap>` lúc boot và sau 20 chu kỳ `append_term_text` + `Delta` + `Attach`.
- **Coalescing trong [termsrv_qemu.rs](../../user/programs/termsrv_qemu.rs#L830-L855)**:
  - Thêm cờ `term_dirty: bool` vào struct `Desktop`.
  - Trong `append_term_text()` (`:830-855`): bỏ gọi `self.gw.sync_terminal_text(...)` trực tiếp tại `:852-854`; chỉ gán `self.term_dirty = true;`.
  - Thêm hàm `flush_terminal_to_gateway(&mut self)` gọi **đúng 1 lần mỗi chu kỳ poll** (sau khi gom hết output shell + input phím, ngay trước `flush_gateway_out()`):
    - Nếu `!self.term_dirty`, thoát ngay.
    - Cắt phần đuôi cửa sổ terminal theo ranh giới dòng/UTF-8 tối đa `MAX_GW_TERM_BYTES = 1024` (hoặc `512` tùy kết quả đo heap) rồi gọi `self.gw.sync_terminal_text(tail)` và đặt `self.term_dirty = false`.
- **3 phương án xử lý `EventLog` + cấp phát bộ nhớ (kèm đánh đổi)**:
  - **Phương án M1 (Khuyên dùng làm bước 1 — 0 ảnh hưởng `KT-739l`)**:
    - Giữ nguyên `MAX_EVENT_LOG = 256` mặc định (không phá bất kỳ test reconnect `KT-739l` nào).
    - Trong `GuestDesktop`: cấp phát sẵn 1 cặp buffer dùng lại (`enc_scratch: Vec<u8>`, `cobs_scratch: Vec<u8>`, chỉ `clear()` không drop/alloc mới); gom `term_dirty` theo vòng poll; cắt `MAX_GW_TERM_BYTES ≤ 1024`.
    - *Đánh đổi*: Nếu 20 chu kỳ delta vẫn vượt 64 KiB do `VecDeque` trong `Gateway` cấp phát lại hoặc lưu 20 bản sao `String` 1 KiB + `Vec` delivery, chuyển ngay sang kết hợp M2.
  - **Phương án M2 (nếu đo thấy M1 sát biên > 52 KiB / 64 KiB)**:
    - Thêm constructor `Gateway::with_event_log_cap(..., event_log_cap: usize)` (mặc định `Gateway::new` vẫn giữ `MAX_EVENT_LOG = 256`), truyền `event_log_cap = 32` cho `GuestDesktop` (tránh `VecDeque` phình quá lớn, vẫn dư sức cho reconnect ngắn; kiểm thử đầy đủ cả 2 nhánh `last_seq` hit và fallback `Snapshot`).
  - **Phương án M3 (chỉ dùng nếu M1+M2 vẫn cạn bump heap trong Check 15)**:
    - Bổ sung free-list allocator gọn trong `user/runtime/` (đã nằm trong 5 vùng `unsafe` đóng `D2-17`) cho feature `rt_heap_64k`, có unit test riêng. *Không làm trước khi có số đo thực tế từ M1.*

### 4.3. Giữ Init Snapshot cho Relay Cache + Hỗ trợ On-demand / Reconnect
- **Phân tích đã xác minh**: `GuestDesktop::new()` gọi `push_snapshot_to_remote()` (`user/uigw/src/lib.rs:308`), và [desktop_relay_cli.rs](../../tools/vifast-uigw/src/desktop_relay_cli.rs#L138-L148) cache `last_hello`/`last_snapshot` (`:310-311`) để replay ngay cho WS client mới (như `app.js`).
- **Phương án ít rủi ro nhất**:
  1. **GIỮ** `push_snapshot_to_remote()` lúc `GuestDesktop::new()` để relay luôn có `last_hello`/`last_snapshot` sẵn sàng ngay khi OS vừa boot (tương thích 100% với Web `app.js`).
  2. **KHÔNG** gọi `push_snapshot_to_remote()` sau mỗi `confirm_approve()`/`confirm_reject()` nữa (thay bằng đẩy đúng các `Delivery` `Ack`/`Delta` từ `Gateway`, và gọi `flush_gateway_out()` ngay sau nhánh `confirm_approve` `:891` / `confirm_reject` `:910` trong `termsrv_qemu.rs`!).
  3. **Chuyển tiếp `Attach` qua relay**: đảm bảo `desktop_relay_cli.rs` chuyển nguyên envelope `Attach { last_seq }` từ WS client xuống serial vào `GuestDesktop::feed_serial()`.
     - WS client gửi `Attach { last_seq: None }` → guest trả `Snapshot` mới nhất (đồng thời cập nhật lại `last_snapshot` cache của relay ở `:310-311`, giải quyết triệt để lỗi cache cũ!).
     - WS client reconnect gửi `Attach { last_seq: Some(S) }` → guest trả chuỗi `Delta` nối tiếp có `seq > S`.

### 4.4. Tách COBS vs Log + Marker `[UIGW]` + nguồn đọc Audit cho Check 11
- **Trong [termsrv_qemu.rs](../../user/programs/termsrv_qemu.rs)**:
  - `flush_gateway_out()`: luôn bọc `0x00` ở **cả đầu lẫn cuối** mỗi frame COBS khi gửi qua `put()` để byte text `# ...` không bao giờ dính vào đầu payload COBS.
  - Phát 4 loại marker ngắn (định dạng trên stack, **0 heap allocation**):
    - `# [UIGW] ready heap=<used>/<cap>`
    - `# [UIGW] lease holder=<local|agent|none> seq=<n>`
    - `# [UIGW] confirm=pending|approved|rejected ticket=<t>`
    - `# [UIGW] audit seq=<n> actor=<local|agent> op=<req_write|action|confirm> decision=<allow|deny|pending|approved|rejected> reason=<tag> ticket=<t|->` (phát mỗi khi `gw.audit_len()` tăng sau `handle_envelope`, đọc trực tiếp bản ghi cuối trong `AuditLog` của guest — 100% từ Authority trong guest!).
    - `# [UIGW] stats audit=<count> seq=<s> heap=<used>/<cap>` (sau mỗi lệnh hoặc định kỳ).
- **Trong [desktop_relay_cli.rs](../../tools/vifast-uigw/src/desktop_relay_cli.rs)**:
  - Thêm cờ tùy chọn `--serial-log <path>`: tách các dòng text bắt đầu bằng `# ` (từ luồng serial thô, ngoài khung COBS) ghi thẳng + flush vào `<path>` để harness đọc song song trong khi relay giữ kết nối TCP duy nhất tới QEMU `-serial`.

---

## 5. Thiết kế `test/boot/desktop-sync.sh` (15 checks — A4) & Nối cổng

### 5.1. Kiến trúc harness chống flake
- 1 phiên QEMU `product-desktop` (`-monitor unix:$MON_SOCK,server=on,wait=off`, `-serial tcp:127.0.0.1:$SERIAL_PORT,server=on,wait=off`) + 1 `vifast-uigw hub --desktop-relay --serial tcp:127.0.0.1:$SERIAL_PORT --listen 127.0.0.1:$HTTP_PORT --serial-log "$SERIAL_LOG"`.
- Cổng TCP cấp phát động; `trap EXIT` kill đúng `$HUB_PID` và `$QEMU_PID` (cấm `pkill -f qemu-system`).
- Poll `wait_for_marker "$SERIAL_LOG" "<regex>" <timeout_s>` (100 ms/lần) và đọc khung WS có timeout tường minh (không `sleep` mù).
- *Ghi chú phạm vi*: Các check Files (5–10) kiểm chứng đường **Gateway Policy + Confirm + Audit đa mặt trên node fixture `hello.txt`/`notes.txt` của `DesktopBackend`**; check Terminal (13–14) kiểm chứng **shell thật trên `termsrv`**.

### 5.2. Danh sách 15 checks
1. `boot-desktop-ready`: chờ `# product term: desktop gpu=open input=open` và `# [UIGW] ready heap=`.
2. `snapshot-and-on-demand-attach`: nối WS sau boot → nhận snapshot cache từ relay, gửi tiếp `Attach { last_seq: None }` → nhận `Snapshot` mới nhất từ guest có panel Terminal + Files (`hello.txt`/`notes.txt`).
3. `remote-no-lease-rejected`: WS chưa xin lease gửi write action (`Invoke`/`SetValue`) → nhận `Reject(NoWriteLease)`, `version` không đổi.
4. `agent-request-lease`: WS gửi `RequestWrite` (Local chưa bấm phím nên chưa giữ lease) → nhận `Ack`/lease, serial log có `# [UIGW] lease holder=agent`.
5. `agent-write-reflected-native`: WS (đang giữ lease) chọn/thao tác an toàn trên node fixture panel Files → nhận `Ack` + `Delta`, native cập nhật tương ứng.
6. `agent-sensitive-requires-confirm`: WS gửi `delete` trên node fixture `hello.txt` (kích hoạt `Policy → RequireConfirm`) → WS nhận `ConfirmRequired { ticket: t1 }`, serial log có `# [UIGW] confirm=pending ticket=<t1>`, node `hello.txt` chưa bị xóa.
7. `agent-cannot-self-approve`: WS gửi `SessionOp::Confirm { ticket: t1, approve: true }` → nhận `Reject`, không có `confirm=approved`, `t1` vẫn đang mở.
8. `native-reject-confirm`: bơm `sendkey esc` qua QEMU monitor (`termsrv_qemu.rs:910` gọi `confirm_reject()` + flush) → serial log có `# [UIGW] confirm=rejected ticket=<t1>`, WS nhận kết quả từ chối, `hello.txt` vẫn còn.
9. `agent-propose-second-confirm`: WS gửi lại `delete` trên `hello.txt` → nhận `ticket: t2 != t1`, serial log có `# [UIGW] confirm=pending ticket=<t2>`.
10. `native-approve-confirm`: bơm `sendkey ret` qua QEMU monitor (trong khi **Agent vẫn giữ lease**, `termsrv_qemu.rs:891` gọi `confirm_approve()` + flush) → serial log có `# [UIGW] confirm=approved ticket=<t2>`, WS nhận `Ack`/`Delta` xóa node thành công.
11. `audit-chain-verified`: đọc trực tiếp các dòng `# [UIGW] audit ...` trong `$SERIAL_LOG` (do `GuestDesktop` Authority phát ra) và kiểm đủ **5 sự kiện đúng thứ tự**:
    1. `actor=agent ... decision=deny reason=no_write_lease` (Check 3)
    2. `actor=agent op=req_write decision=allow` (Check 4)
    3. `actor=agent op=confirm decision=deny` (Check 7)
    4. `actor=local op=confirm decision=rejected ticket=<t1>` (Check 8)
    5. `actor=local op=confirm decision=approved ticket=<t2>` (Check 10)
12. `local-preempts-agent-lease`: bơm phím vật lý trên QEMU (`sendkey tab`) trong khi Agent đang giữ lease → `GuestDesktop::ensure_local_lease()` preempt thành công, serial log có `# [UIGW] lease holder=local`, WS nhận `LeaseChanged`; WS gửi write ngay sau đó bị `Reject(NoWriteLease)`.
13. `native-key-to-web-delta`: bơm `sendkey` gõ `echo sync-ok` + `ret` trên shell thật → WS nhận `Event::Delta` (không phải full `Snapshot`) chứa chuỗi `sync-ok`.
14. `ws-reconnect-delta-resume`: đóng WS (lưu `last_seq = S`), bơm `sendkey` gõ `echo reconn-ok` + `ret` trên QEMU, mở lại WS gửi `Attach { last_seq: Some(S) }` → nhận chuỗi `Delta` có `seq > S` chứa `reconn-ok`.
15. `heap-stability-64k`: lặp 20 chu kỳ tương tác/output terminal nhẹ rồi đọc `# [UIGW] stats audit=... seq=... heap=<used>/<cap>` ⇒ `cap == 65536`, `used < 60000` (ổn định không OOM trên bump allocator), guest không panic, thoát sạch.

### 5.3. Nối vào cổng & Bằng chứng vế đỏ-trước (luật báo cáo #4)
- **Đăng ký bước cổng**:
  - Cập nhật [bin/lib/consts.sh](../../bin/lib/consts.sh#L22-L24):
    - `CHECK_STEPS_EXPECTED=59` (giữ nguyên)
    - `GATE_FAST_EXTRA_EXPECTED`: `46 → 47` (tổng bước `gate --fast`: `105 → 106`)
    - `T2_ONLY_STEPS_EXPECTED`: `27 → 28`
  - Đăng ký bước `desktop-sync.sh` (T2-only, ngay sau `desktop.sh` id 55) — *cần kiểm tra vị trí đăng ký và ID chính xác trong `bin/lib/gate.sh` và `bin/lib/steps_check.sh` khi triển khai*.
- **Kỳ vọng vế đỏ-trước trên ảnh build từ `c279b3c0` (trước A2/A3, tuyệt đối không sửa harness để lấy xanh)**:
  - `g4_lease_confirm.rs` + test `user/uigw`: ĐỎ ở `local_and_remote_without_lease_cannot_mutate_directly` (Local bypass lease) và `terminal_sync_updates_seq_and_delivers_delta` (`tree_mut()` không tăng `seq` và trả 0 delta).
  - `test/boot/desktop-sync.sh` chạy trên ảnh `c279b3c0`:
    - Check 1 (`boot-desktop-ready`): timeout chờ `# [UIGW] ready heap=` (chưa có marker `[UIGW]`).
    - Các lỗi hành vi lõi (có thể ghi nhận rõ khi đối chiếu từng chặng): Check 11 thiếu toàn bộ `# [UIGW] audit ...`; Check 12 FAIL vì `Local` không gọi `RequestWrite` preempt nên `Agent(1)` không bị `NoWriteLease`; Check 13–14 FAIL vì `tree_mut()` không phát `Delta` và không tăng `seq` nên WS không nhận `sync-ok`/`reconn-ok`.

---

## 6. Chiến lược bằng chứng, `nightly --core` & Điều tra `pmemsave-ring` (`D2-07`)

### 6.1. `nightly --core` (L1 400k + Miri + mutation `41/41`)
- Lỗi cũ (`ae0e9bbb`, `mutation rc=143`, `Terminated: 15`, tổng `558+758+2295 = 3611 s`) là tín hiệu bị giết đúng mốc **3600 s** bởi timeout ngoài.
- **Kế hoạch**:
  1. Kiểm tra `bin/vifast` nhánh `nightly` xem có `timeout 3600` nội bộ không (không nới ngưỡng của bài test/đột biến, chỉ bỏ timeout bọc 1 giờ của phiên chạy lệnh).
  2. Chạy **1 lượt trọn vẹn** `./bin/vifast nightly --core` trên cây sạch `dirty=0` **sau khi hoàn tất A2+A3+A4 + vá `pmemsave-ring`**, trong khung giờ cao điểm `D2-256` (tiến trình nền độc lập có biên ≥ 3 giờ, không chạy song song cổng nào khác).
  3. Mọi đột biến `SURVIVED`/`TIMEOUT` (nếu có) là lỗi thật → viết test diệt đột biến; tuyệt đối không tái dùng bằng chứng `inputs=54c3b66f88113bda`.

### 6.2. Điều tra & Vá gốc rễ `pmemsave-ring` (FAIL 2/2 trong soak, 9/10 standalone cả HEAD & parent `6c2f80f6`)
- **Chẩn đoán từ dữ liệu**: vector `[28, 8, 8, 8, 0, 0, 0, 0]` và `[30, 8, 8, 8, 0, 0, 0, 0]` lặp y hệt `8, 8, 8` trên `hart 1..3` khi QEMU chỉ chạy `-smp 1` (1 vCPU vật lý). Hai nguyên nhân khả dĩ cao nhất:
  1. Một bài `ktest` chạy sau `ok 59` ghi giả lập vào ring toàn cục `.corespace` cho `cpu_id = 1, 2, 3` (8 bản ghi/hart), và dưới tải `soak`, HMP `pmemsave` thực thi trễ hơn marker serial `ok 59` (khi guest không bị dừng). Tương tự, `HEADS[0] không tăng (a=20, b=20)` xảy ra khi 2 lệnh `pmemsave` rơi sát nhau do đệm serial xả gộp.
  2. File dump `test/trace/pmemsave-riscv64-*.bin` chưa được xóa sạch giữa các lượt (nhiễm từ ca `smp=4` trước đó).
- **Quy trình xử lý (không retry lấy xanh, không nới assert `counts[1:] == 0` trong `pmemsave-check.py`)**:
  1. Đọc [test/boot/pmemsave-ring.sh](../../test/boot/pmemsave-ring.sh) và grep mọi nơi ghi `.corespace`/trace ring với `cpu_id`/`hart_id` trong `kernel/`.
  2. Chạy 1 lượt gắn log tạm in dòng `ok <N>` cuối cùng của serial ngay lúc xong `pmemsave` để chỉ đích danh bài test / file gây bẩn.
  3. **Vá đúng gốc rễ** (commit riêng `[KT-834]`): cô lập bài ktest ghi giả dùng `TraceRing` cục bộ thay vì `.corespace` toàn cục, hoặc xóa/tách file dump theo PID, hoặc đồng bộ chụp HMP không bị trượt cửa sổ marker.
  4. **Xác minh**: chạy 20 lượt liên tiếp dưới tải CPU nhẹ ⇒ **20/20 PASS** (0 lần dính `[*,8,8,8]` và 0 lần `HEADS[0]` không tăng). Không gắn `T-INFRA`.
  5. Chạy đúng **1 lượt `./bin/vifast nightly --soak` sạch (`dirty=0`)** để lấy `7/7 PASS`.

### 6.3. T2 và Cập nhật K6 / G4
- **T2 (`gate --fast`) bắt buộc chạy lại** sau A2+A3+A4 vì đổi `build-inputs` (`user/uigw`, `termsrv_qemu.rs`) và đổi phạm vi cổng (`105 → 106` bước, luật báo cáo #2).
- Cập nhật [K6-EVIDENCE-CURRENT.md](../../agent/JOURNAL/K6-EVIDENCE-CURRENT.md): thay toàn bộ neo cũ `inputs=54c3b66f88113bda` bằng bộ bằng chứng đồng nhất tại commit đóng KT-831 (T2 `106/106` + `nightly --core` `3/3` + `nightly --soak` `7/7` + `desktop-sync.sh` `15/15` + 4 test A2). Giữ tổng K6 trung thực `19 ĐẠT / 2 MỘT PHẦN (N1, N3) / 0 KHÔNG / 1 N/A`.

---

## 7. Đồng bộ sổ sách (`STATE.md`, `NOW.md`, `QUEUE.md`)

- **Phân quyền (`AGENTS.md` §3)**: Lead ghi `STATE.md`, `NOW.md`, `agent/JOURNAL/`; Agent 0 ghi `QUEUE.md`, `DECISIONS.md`.
- **Trạng thái `KT-831` trong [QUEUE.md](../../agent/QUEUE.md)**: giữ nguyên **`READY`** (chưa chuyển `REVIEW`/`DONE` khi chưa xong A2–A4 và bằng chứng). Không cần sửa `QUEUE.md` ở commit mở đầu.
- **Sửa [STATE.md](../../agent/STATE.md) & [NOW.md](../../agent/NOW.md) NGAY trong Commit 0 (cùng tệp kế hoạch này)**:
  - Sửa `DONE 69 → 70` và cập nhật HEAD để `./bin/vifast agentctl lint --strict-state` PASS (0 lỗi).
  - Ghi trung thực trạng thái bằng chứng hiện tại (T2 `105/105` PASS tại `c279b3c0`; `nightly --core` FAIL ở `ae0e9bbb` `rc=143`; `nightly --soak` FAIL 2/2 ở `d0d51568` `pmemsave-ring`).
  - Push ngay lên `origin/main` (đẩy luôn 4 commit `ae0e9bbb..c279b3c0` + Commit 0).

---

## 8. Thứ tự & Lịch thực thi theo khung giờ `D2-256`

Mốc hiện tại: `2026-12-17 ~13:18 UTC` (Thứ Năm — **thấp điểm `10:00–01:00 UTC`**). Mốc cao điểm kế tiếp: **`01:00–04:00 UTC` Thứ Sáu** (cắt mở task mới lúc `00:50 UTC`).

1. **Thấp điểm ngay bây giờ (`13:18 → 00:50 UTC`) — Code, T0/T1, tối đa 2 worktree không chồng tệp**:
   - **Commit 0 (trên `main`)**: `[KT-831] lưu kế hoạch tinh chỉnh U3 và đồng bộ STATE/NOW` → chạy `agentctl lint --strict-state` (PASS) → `git push`.
   - **Bước đo nhanh trước khi sửa code (15 phút)**:
     - Kiểm `bin/vifast` nhánh `nightly` (timeout 3600s); grep `0x4002_0000|40020000` toàn repo; kiểm nguồn clock/tick trong `vifast_user_abi`/`termsrv_qemu.rs`; đọc `build_desktop.rs`/`proc_termsrv.rs` ghi nhận `MAX_INIT_PAGES=96` & `MAX_PROCS=12` cho `KT-742`/`KT-835`; kiểm `bin/lib/gate.sh` & `steps_check.sh` cho ID bước 106.
   - **Slot 1 (`main` hoặc `wt-kt831-complete`)** — độc quyền `lib/vifast-gateway-core/`, `user/uigw/`, `user/programs/termsrv_qemu.rs`, `tools/vifast-uigw/`, `test/boot/desktop-sync.sh`, `bin/lib/`:
     - *Commit 1*: `[KT-831] A2: gỡ lease bypass Local và tree_mut, thêm 4 test đỏ-trước G4` (chạy vế đỏ trước → vá → `cargo test -p vifast-gateway-core` + `t0`).
     - *Commit 2*: `[KT-831] A3: nối Gateway::tick, coalescing 64K bump-heap, re-Attach và marker UIGW` (đo thực tế `heap used/cap` qua 20 chu kỳ; quyết định M1 hay M1+M2; chạy `t0` + `desktop.sh`).
     - *Commit 3*: `[KT-831] A4: thêm test/boot/desktop-sync.sh 15 checks và nối gate (106 bước)` (ghi log vế đỏ trên ảnh `c279b3c0` → chạy xanh `desktop-sync.sh` `15/15` + `./bin/vifast check` + `./bin/vifast gate --dev`).
   - **Slot 2 (`wt-pmemsave-diag` từ `c279b3c0`)** — độc quyền `test/boot/pmemsave-ring.sh`, `test/boot/lib/pmemsave-check.py` (và file ktest trace nếu lỗi ở ktest):
     - *Commit 4*: `[KT-834] vá gốc rễ race pmemsave-ring trên smp=1` (xác minh 20/20 PASS dưới tải nhẹ).
   - **Gộp & dọn trước `00:50 UTC`**: merge Commit 4 sau Commit 1–3 trên `main`; dọn `/private/tmp/wt-parent`, `/Users/mps/dvchd/wt-x86-uart`, `wt-pmemsave-diag`; chạy `./bin/vifast check` sạch (`dirty=0`). *Tuyệt đối không sửa `STATE.md`/`QUEUE.md`/`K6-EVIDENCE-CURRENT.md` trong worktree phụ.*
2. **Cao điểm Thứ Sáu (`01:00–04:00 UTC`) — Chạy nặng cục bộ tuần tự (không song song)**:
   1. `./bin/vifast gate --fast` (T2 `106/106`, ~18 p).
   2. `./bin/vifast nightly --core` (~2 h, L1 400k + Miri + mutation `41/41`, không bị wrapper timeout 3600 s).
   3. `./bin/vifast nightly --soak` (~35 p, `7/7 PASS` gồm `pmemsave-ring`).
3. **Thấp điểm tiếp theo (`04:00–06:00` hoặc sau `10:00 UTC`)**:
   - *Commit 5*: `[KT-831] chốt bằng chứng T2/nightly/soak và đóng U3` — cập nhật `K6-EVIDENCE-CURRENT.md`, `STATE.md`, `NOW.md`, `docs/hien-trang/05-ui-gateway.md` (ghi rõ Files là fixture, trỏ `KT-835`), Agent 0 chuyển `KT-831 → DONE` và thêm `KT-835` vào `QUEUE.md`; chạy `check` + `agentctl lint --strict-state` → `git push`.
   - Bắt đầu cụm **`KT-742` (audit bền trên `fssrv`) + `KT-835` (Files thật trên `product-desktop` qua `fs.vidl`)**.

---

## 9. Lộ trình sau U3 (sau khi khép `KT-831`, `KT-742` và `KT-835`)

Sau khi khép `D2-373` (kèm `KT-835` nối Files thật vào `product-desktop`), chấm điểm 4 hướng đi theo `D2-371` (kéo nhu cầu từ tầng trên):
- **P1 — Desktop tương tác (32/35 — CHỌN LÀM ĐỢT 1 / U4)**: giá trị người dùng cao nhất, bám chặt `D2-371`, ít rủi ro chặn.
- **P2 — Mạng OS tự chủ & đa client tách biệt (27/35 — ĐỢT 2 / U5)**.
- **P3 — Hardening & Khép K6 (23/35 — ĐỢT 3 / U6)**.
- **P4 — Multi-user/Installer/Audio (16/35 — HOÃN)**: quá sớm khi chưa có chuột, `Ctrl-C`, mạng listen.

### Danh sách task dự kiến (mỗi task ≤ 3 giờ; Agent 0 ghi `QUEUE.md` & duyệt `APPROVED` trước khi mở `spec/`)
- **Cầu nối ngay sau KT-831 (khép trọn "1 nguồn sự thật" trên đĩa thật)**:
  - **`KT-742`** (READY sẵn): Audit bền trên `fssrv` (`DM-11` lát guest) + chạy song song 3–5 ca `product-*.sh` semantic. Tầng kiểm: **T2**.
  - **`KT-835`** *(mới, ≤ 3 h, không sửa `spec/`)*: Nối panel Files thật trên `product-desktop` với `fs_qemu` qua IPC `fs.vidl` trực tiếp từ `termsrv` (0 thêm rig `fsbridge`), upsert danh sách tệp thật, `open`/`delete` tác động đĩa thật qua Confirm/Audit; e2e 2 lần boot kiểm xóa bền. Tầng kiểm: **T2 + nightly/soak** chốt cụm U2–U3.
- **Đợt 1 — U4 (Desktop dùng được bằng chuột & phím)**:
  - **`KT-840`** (`DM-15`, **CẦN `APPROVED Agent 0`** nếu thêm `PointerEvent` vào `spec/protocols/input.vidl`): chuột `virtio-tablet`, con trỏ + click panel/file/nút Confirm. Tầng kiểm: T1 → **T2**.
  - **`KT-841`** (`DM-04`, **CẦN `APPROVED Agent 0`** nếu sửa `spec/protocols/term.vidl`): `Ctrl-C` ngắt lệnh shell + `Resize` terminal. Tầng kiểm: **T2** bắt buộc.
  - **`KT-842`** (thuần userland/UI): panel Editor đọc/ghi `fssrv` (Agent ghi đè qua Confirm) + Clipboard nội bộ. Tầng kiểm: T1 → **T2** gộp.
  - **`KT-843`** (`DM-06`, generation counter ở `fssrv`, không sửa kernel): file watcher nhẹ tự cập nhật panel Files cả Native & Web. Tầng kiểm: **T2 + nightly --core + nightly --soak**.
- **Đợt 2 — U5 (Mạng OS tự chủ)**:
  - **`KT-844`** (`DM-07`, **CẦN `APPROVED Agent 0`** cho `net.vidl`): TCP `listen`/`accept` trong `netsrv`. Tầng kiểm: **T2**.
  - **`KT-845`** (`DM-05`): heartbeat & tự nhả lease khi mất mạng. Tầng kiểm: T1/T2.
  - **`KT-846`**: WS trực tiếp trong guest OS + tách rõ `Remote(id)` (Web) và `Agent(id)` (CLI/AI), vẫn giữ `Local` độc quyền phần cứng guest. Tầng kiểm: **T2 + nightly --core + nightly --soak**.
- **Đợt 3 — U6 (Hardening & K6)**:
  - **`KT-847`**: hash-chain tamper-evident cho audit log bền trên `fssrv`. Tầng kiểm: **T2**.
  - **`KT-848`**: chốt `N1` (nếu có máy x86 K5′) và quyết định D2 chính thức cho `N3`.

---

## 10. Danh mục 7 giả định còn lại bắt buộc kiểm chứng đầu tiên

1. **Tốc độ tiêu hao bump allocator 64 KiB (`user/runtime/lib.rs:1010-1014`, không free)**: đo `heap used/cap` lúc boot và sau 20 chu kỳ `apply_backend_text` + `Attach` để quyết định dừng ở M1 hay bổ sung M2 (`with_event_log_cap`) / M3 (free-list).
2. **Hành vi re-`Attach` trên client đã attach trong `gateway.rs`**: đọc nhánh `SessionOp::Attach` để chắc chắn gửi lại `Attach { last_seq: None | Some(s) }` trên `remote_client` trả đúng `Snapshot` hoặc `Delta` thiếu.
3. **Nguồn thời gian cho `Gateway::tick(now_tick)` trong guest**: kiểm `vifast_user_abi` xem đã có đồng hồ đơn điệu chưa để chuẩn hóa nhịp 10 Hz (`lease_ttl = 150` ≈ 15 s) mà không cần mở `spec/abi.toml`.
4. **Gọi `flush_gateway_out()` sau Confirm trong `termsrv_qemu.rs:891, :910`** và tách COBS (`0x00...0x00`) với log `# ...` trên cùng UART (đảm bảo không rớt frame và không echo loop trên `desktop_relay_cli.rs`).
5. **Grep sót VA cũ `0x4002_0000`**: xác nhận không còn hằng hardcode nào sau khi dời `USER_IPC_BUFFER_VA` sang `0x400E_0000`.
6. **Gốc rễ `pmemsave-ring` (`[*, 8, 8, 8]` & `HEADS[0]` không tăng)**: đọc `pmemsave-ring.sh` + grep nơi ghi `.corespace` theo `cpu_id`/`hart_id` trong `kernel/`.
7. **Timeout 3600 s ở `nightly --core`**: kiểm `bin/vifast` nhánh `nightly` trước khi chạy lượt cao điểm `01:00 UTC`.
