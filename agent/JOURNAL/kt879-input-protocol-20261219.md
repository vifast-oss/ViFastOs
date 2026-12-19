# KT-879 — v0.1-24: input protocol + raw key + IME service (2026-12-19)

**Trạng thái**: code + test host xanh; **0 `spec/`, 0 kernel, 0 `termsrv_qemu.rs`; chưa nối Terminal/Editor/TextField/Web**; chưa thêm dependency/`unsafe`; không `#[ignore]`/không nới ngưỡng.
**Ngày**: 2026-12-19 · **Nhánh**: `task/kt879` · **Worktree**: `wt-kt879` · **Base**: `2baeebeb` (T2 118/118 PASS `@fd8d4014`)
**Nguồn**: [`QUEUE.md`](../QUEUE.md) (`KT-879`, `APPROVED 2026-12-19 Agent 0`, `D2-393`); [kế hoạch v0.1](./v0.1-ke-hoach-20261219.md) §4.4/§4.6; [KT-869](./kt869-app-bridge-design-20261219.md) §6/§7.2/§8; [KT-877](./kt877-kien-truc-nen-input-20261219.md) §3; [KT-878](./kt878-vifastkey-spike-20261219.md) §5.2/§7.

## 0. TL;DR

1. **User-space protocol** trong `lib/vifast-ui-proto` (module mới `input.rs`) + `lib/vifast-gateway-core` (module mới `ime.rs`, `input.rs`). Thêm **thẻ append-only**, giữ `PROTOCOL_VERSION = 1` và `golden/v1.txt` nguyên byte; thêm `golden/input_v1.txt` + sidecar license.
2. Raw key có kiểu: `KeyCode` (Linux input code, **không** phải chuỗi như `Action::Key` legacy), `Modifiers` bitfield, `KeyPhase::{Press,Repeat,Release}`, `InputSessionId`, `node`. `FieldKind` do **gateway** quyết (metadata gateway + mặc định theo `Role`), client chỉ đọc trong `InputEvent`.
3. `Action::Key` cũ giữ **legacy** (đường sản phẩm dùng `Action::Input(RawKey)`). `Action::Focus` (thẻ 2) được nâng từ ack rỗng thành **text focus có state**: xác thực node → cấp session + field kind → `InputEvent::Focus` + `Ack` (vẫn phi ghi, không audit, không đổi `seq`).
4. Hợp đồng preedit/commit/replace + surrounding/cursor đủ để host-test: `InputEvent::{Focus,Blur,Preedit,PreeditClear,Commit,Replace,PassThrough}`; `InputAction::{RawKey,Surrounding,ToggleIme,Blur}`.
5. **Preedit không vào cây/`seq`/audit** (event `log_seq() == None`, không gọi `emit_log`, không audit); focus đổi/node bị xoá/blur/tắt IME/disconnect ⇒ **huỷ preedit**, không commit phần dở; **key không mất** (hàng đợi có biên `MAX_PENDING_KEYS = 64`, tràn ⇒ `InputOverflow` + đếm; burst 200 pass-through + 40 phím compose tự chốt đủ ký tự).
6. `Password`/`Url`/`Number`/`None` **không compose**: không gọi engine, không preedit/commit/replace, không audit nội dung; surrounding trên nhóm này ⇒ `Unsupported`.
7. IME service là state machine host-testable ở gateway-core; **port engine** `ImeEngine`/`ImeSession` (`EngineContext`, `EngineUpdate`) để KT-880/885 cắm ViFastKey; mặc định `NoEngine` (không có bảng tiếng Việt nào trong crate). Test cắm engine giả trung lập (`MarkerEngine`, `ReplaceEngine`) — không kéo dependency ViFastKey.
8. Không sửa `spec/`, `term.vidl` giữ byte, không kernel/`termsrv_qemu.rs`. Sửa duy nhất ngoài proto/gateway-core: 2 arm match cho biên dịch ở `user/uigw/src/{backend,guest}.rs`, 1 arm in loại event (không nội dung) ở `tools/vifast-uigw/src/main.rs` (không nối input), và 1 ca test cũ `tests/resize.rs` đổi thẻ lạ `6 → 7` vì thẻ 6 đã cấp append-only cho `Action::Input` (không nới phép kiểm).

---

## 1. Định dạng dây (append-only, `PROTOCOL_VERSION = 1`)

| Thẻ | Nội dung | Layout |
|---|---|---|
| `Action` 6 | `Action::Input(InputAction)` | sub-tag `u8`: `0` RawKey, `1` Surrounding, `2` ToggleIme, `3` Blur |
| `Event` 8 | `Event::Input(InputEvent)` | sub-tag `u8`: `0` Focus, `1` Blur, `2` Preedit, `3` PreeditClear, `4` Commit, `5` Replace, `6` PassThrough |
| `RejectReason` 10..13 | `NotFocused`, `Unsupported`, `InputOverflow`, `Input(String)` | string chỉ là **mã lỗi ổn định** (`surrounding_too_long`, `surrounding_bad_cursor`), không nội dung phím/text |

- `RawKey`: `uv(node) uv(session) uv(key u16) u8(modifiers) u8(phase)`. `KeyPhase`: 0 Press, 1 Repeat, 2 Release. `Modifiers` bits: Shift 1, Ctrl 2, Alt 4, Meta 8, AltGr 16 (bit lạ ⇒ `BadTag(bits)`, không mask).
- `Surrounding`: `uv(node) uv(session) uv(cursor) str(text)`; `cursor`/`start`/`end` tính bằng **`char`** (Unicode scalar — khớp `vfk-core::diff`, KT-878); `text` ≤ 64 B `[TK]`.
- `InputEvent::Preedit`: `session, node, text, cursor(char), mode`; `Commit`: `session, node, text`; `Replace`: `session, node, start, end, text` — `[start,end)` tương đối với `Surrounding.text` đã gửi; `PassThrough`: `session, node, key, modifiers, phase, text` (text ASCII/escape **đã chuyển ở đầu ra**; Release luôn rỗng).
- `ImeMode`: Off 0 / Telex 1 / Vni 2. `FieldKind`: None 0, Terminal 1, Editor 2, Text 3, Password 4, Url 5, Number 6.
- Hằng `[TK]` trong `vifast-ui-proto::input`: `MAX_SURROUNDING_BYTES=64`, `MAX_PREEDIT_BYTES=128`, `MAX_INPUT_TEXT_BYTES=512`; gateway-core: `MAX_PENDING_KEYS=64`, `MAX_PREEDIT_CHARS=24` (khớp `MAX_RAW=24` ViFastKey).
- Vector vàng mới: [`lib/vifast-ui-proto/golden/input_v1.txt`](../../lib/vifast-ui-proto/golden/input_v1.txt) + `.license` (16 vector; test `golden_vectors_input_v1`). `golden/v1.txt` không đổi (test `wire.rs` xanh).

## 2. Luồng dữ liệu & state machine

```text
Client/native/Web --Action::Input(RawKey)--> Gateway
  lease (RawKey là write; Local cũng cần lease) + rate
  -> InputHub.push_key (hàng đợi có biên, đếm) -> process_queued FIFO
     |- phase Release                -> PassThrough(text="") + key_releases
     |- modifier press/repeat        -> cập nhật Modifiers, PassThrough(text="")
     |- Ctrl/Alt/Meta, Escape        -> huỷ preedit (không commit) + PassThrough control/ESC
     |- Enter/Tab/nav/Delete/Insert  -> finalize preedit (nếu có) + PassThrough escape/ASCII
     |- Backspace                    -> có preedit: engine.backspace; không: PassThrough 0x08
     |- chữ/số (field compose + IME bật + engine)
     |    -> tự chốt nếu chạm biên (24 phím/24 char) -> engine.push -> Preedit/Commit/Replace/Ignore
     |- field không compose / IME tắt / NoEngine -> PassThrough ký tự
     |- dấu cách/punctuation          -> finalize preedit (nếu có) + PassThrough ký tự
     `- keycode lạ                    -> giữ nguyên, PassThrough(text=""), unknown_keys++
```

Bất biến & kiểm soát:
- **Raw key trước ASCII**: `handle_raw_key` phân nhánh trước; `base_ascii()`/`output_text()` chỉ chạy ở nhánh pass-through hoặc cấp ký tự cho engine sau khi đã quyết định compose. Không dùng `Action::Key { key: String }`.
- **Focus/session**: `InputHub::set_focus` cấp `InputSessionId` tăng đơn điệu (bỏ 0), đổi focus ⇒ `PreeditClear` + `Blur` cũ + `Focus` mới, reset modifiers/surrounding/engine. RawKey/Surrounding lệch `node`/`session` ⇒ `NotFocused` + `stale_sessions++`.
- **FieldKind**: `InputHub::field_kind_for`: metadata `set_field_kind(node, kind)` (chỉ gateway gọi; `false` nếu node không tồn tại) hoặc mặc định `FieldKind::from_role` (`Terminal`→Terminal, `TextField`→Text, còn lại None). Không thêm trường vào `Node` ⇒ không đổi wire node/`golden/v1.txt`.
- **Preedit**: chỉ nằm ở `ClientInput.preedit` + `InputEvent::Preedit`; `Event::Input` có `log_seq() == None`; gateway đẩy `Delivery` trực tiếp, không qua `emit_log`, không đụng `TreeStore`/`value`/`version`; không audit.
- **Engine**: `ImeEngine::spawn(mode) -> Box<dyn ImeSession>`; session `push(ch, &EngineContext)`, `backspace`, `finish`, `cancel`; trả `EngineUpdate::{Preedit{text}, Commit{text}, Replace{start,end,text}, Ignore}`. `EngineContext` mang `surrounding/cursor/field_kind/mode`. Mỗi client một session/engine riêng (`Box<dyn ImeSession>` per client); `set_engine` reset/spawn lại. `NoEngine` trả `Ignore` ⇒ pass-through (gõ được kể cả khi chưa cắm engine).
- **Biên & lỗi engine**: preedit vượt `MAX_PREEDIT_CHARS`/`MAX_PREEDIT_BYTES`, commit/replace vượt `MAX_INPUT_TEXT_BYTES`, `Replace` không có surrounding hoặc `end > char_count` ⇒ `engine_errors++`, huỷ preedit, **fallback PassThrough phím gốc** (key không mất), không phát Commit/Replace. Tự chốt preedit trước khi nạp phím khi chạm `MAX_PREEDIT_CHARS` (24) hoặc `preedit_keys >= 24`.
- **Surrounding**: chỉ chấp nhận cho field compose đang focus đúng node/session; lỗi biên ⇒ `Input("surrounding_too_long")`/`Input("surrounding_bad_cursor")`, sai focus ⇒ `NotFocused`, field không compose ⇒ `Unsupported`; không audit khi chấp nhận.
- **Reconciler**: `Gateway::handle_envelope` bọc inner rồi gọi `reconcile_input`; cũng gọi ở `ingest`, `with_tree`, `with_backend_and_tree`, `tick`, `disconnect`. Node focus không còn trong cây ⇒ `PreeditClear` + `Blur` (không commit), dọn metadata field kind node mất.
- **Idempotency**: `action_id` của Input dùng `dedupe` hiện có, cache `Ack` (replay không commit lần hai; test retransmit Space). Commit/Replace: **đúng một lần** mỗi lời gọi engine; audit 1 entry loại `input_commit`/`input_replace` (summary cố định, không text/preedit/keys).
- **Lease/quyền**: `Action::Input(RawKey).is_write() == true` (Local cũng phải giữ lease — A2; Agent/Remote cần `RequestWrite` + rate); `Focus/Blur/ToggleIme/Surrounding` phi ghi, không cần lease; Focus không audit; Toggle không audit; Surrounding không audit.
- **Password no echo**: không preedit/commit/audit; engine không gọi. `PassThrough` mang ký tự tới **chính client đang focus** (cùng nguồn gửi); renderer phải che Password (KT-880/880b) — xem §5 nợ.

## 3. API công khai (proto + gateway-core)

`vifast-ui-proto` (re-export qua `lib.rs`):
- `KeyCode(pub u16)` + const `ESC/BACKSPACE/TAB/ENTER/SPACE/LEFTCTRL/.../A..Z/DIGIT_0..9/LEFT/RIGHT/UP/DOWN/HOME/END/PAGEUP/PAGEDOWN/DELETE/INSERT/...`; `is_modifier()`, `modifier_bit()`, `is_known()`.
- `Modifiers` (`NONE/SHIFT/CTRL/ALT/META/ALTGR/ALL`, `bits/from_bits/contains/union/without/is_empty`).
- `KeyPhase::{Press,Repeat,Release}` (`code/from_code/is_release`).
- `FieldKind::{None,Terminal,Editor,Text,Password,Url,Number}` (`from_role/code/from_code/compose/accepts_text/is_secret`).
- `ImeMode::{Off,Telex,Vni}` (`code/from_code/enabled`), `InputSessionId(pub u32)`.
- `RawKey`, `Surrounding`, `InputAction`, `InputEvent`; hằng `MAX_*`.
- `Action::Input(InputAction)` (thẻ 6), `Event::Input(InputEvent)` (thẻ 8), `RejectReason::{NotFocused,Unsupported,InputOverflow,Input(String)}` (thẻ 10..13); `Action::Key`/`Focus` cũ giữ nguyên thẻ/nghĩa dây.

`vifast-gateway-core`:
- `ime`: `ImeEngine: Send`, `ImeSession: Send`, `EngineContext`, `EngineUpdate`, `NoEngine`, `NoSession`.
- `input`: `InputHub::{new,set_engine,counters,field_kind_for,set_field_kind,focus,mode,preedit,queued_len,note_rejected_key,set_focus,blur,toggle,set_surrounding,push_key,process_queued,reconcile,disconnect}`, `InputCounters`, `InputFocus`, `InputReject`, `MAX_PENDING_KEYS`, `MAX_PREEDIT_CHARS`.
- `Gateway`: thêm `set_ime_engine(Box<dyn ImeEngine>)`, `set_field_kind(node, kind) -> bool`, `field_kind(node)`, `input_counters()`, `input_focus(client)`, `ime_mode(client)`, `ime_preedit(client)`; field `input: InputHub` (riêng tư); `Action::Input`/`Focus` được gateway xử lý trước khi tới `AppBackend`.
- `input.rs` còn giữ glue `impl<B: AppBackend> Gateway<B>` (`handle_focus/handle_input/...`) để `gateway.rs` 1.350 dòng (< 1.500 R1).

## 4. Test đỏ-trước → xanh

Tệp mới: `lib/vifast-ui-proto/tests/input_protocol.rs` (6 test), `lib/vifast-gateway-core/tests/input_ime.rs` (11 test). Không `#[ignore]`, không `#[should_panic]`, không nới ngưỡng.

**Đỏ-trước (trên base `2baeebeb`, compile-red hợp lệ — API chưa có):**

```text
$ cargo test -p vifast-ui-proto --test input_protocol
exit=101
error[E0425]: cannot find type `InputSessionId` in this scope
error[E0425]: cannot find type `KeyCode` in this scope
error[E0425]: cannot find type `Modifiers` in this scope

$ cargo test -p vifast-gateway-core --test input_ime
exit=101
error[E0432]: unresolved imports `vifast_gateway_core::EngineContext`, ... `InputHub`, `InputReject`, ...
error[E0432]: unresolved imports `vifast_ui_proto::FieldKind`, `ImeMode`, `InputAction`, `InputEvent`, ...
```

**Xanh (sau cài đặt):**

```text
$ cargo test -p vifast-ui-proto --test input_protocol
running 6 tests
test result: ok. 6 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out

$ cargo test -p vifast-gateway-core --test input_ime
running 11 tests
test result: ok. 11 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out

$ cargo test -p vifast-ui-proto -p vifast-gateway-core
# 17 dòng "test result: ok" (gồm test cũ: wire/golden v1/resize/sim/lease/audit/live…), 0 failed, 0 ignored

$ cargo test --workspace
# toàn bộ workspace gốc: các bộ test đều "ok ... 0 failed" (không có FAILED/error)

$ cargo test --manifest-path user/Cargo.toml -p vifast-uigw-guest
# 27 + 5 passed, 0 failed

$ cargo clippy --workspace --all-targets -- -D warnings
# Finished `dev` profile ... (0 warning/error)

$ ./bin/vifast rules
E1 tên tệp NTFS: PASS (2253 tên tracked)
rules: PASS (/Users/mps/dvchd/wt-kt879)

$ ./bin/vifast t0 vifast-ui-proto vifast-gateway-core
v2 t0: PASS (2 crate; **T0** — KHÔNG phải cổng; cổng = gate --dev (T1) / gate --fast (T2))
```

**Ánh xạ T-879 (KT-877 §5/KT-869 §8):**
- **T-879-1**: `rawkey_roundtrip_va_wire_khong_dung_chuoi` (byte cố định `01 07 00 06 00 0c 01 1e 01 00`, KeyCode lạ/`u16::MAX`, không chuỗi tên phím), `input_event_roundtrip_log_seq_none_va_byte_xau` (cắt/ thẻ lạ/field kind lạ/modifier bit lạ/phase lạ/overflow/trailing), `golden_vectors_input_v1`, `focus_va_cac_bien_the_input_roundtrip`, `field_kind_va_ime_mode_truth_table`, `reject_reason_moi_va_legacy_khong_doi`.
- **T-879-2**: `focus_tao_session_va_field_kind_tu_gateway` (session/field kind từ gateway, metadata override, None→Unsupported, node mất→UnknownNode, Focus không seq/audit), `password_url_number_khong_compose`, `raw_key_can_lease_va_state_rieng_tung_client` (lease + per-client state + stale session).
- **T-879-3**: `preedit_commit_mot_lan_khong_vao_cay_seq_audit` (preedit không cây/seq/audit; commit 1 lần; replay idempotent; backspace), `focus_mat_va_node_xoa_huy_preedit_khong_commit` (đổi focus/node xoá/blur/disconnect), `blur_va_toggle_off_huy_preedit`, `surrounding_va_replace_hop_dong` (bit + surrounding + Replace hợp lệ/ngoài biên/không surrounding; audit không nội dung), `khong_co_engine_van_go_duoc_va_ime_tat_khong_goi_engine`.
- **T-879-4 (key không mất)**: `burst_200_pass_through_khong_mat_va_keycode_la` (200 phím đủ/thứ tự; keycode lạ đếm; modifier press/release đi qua; release không text; Shift áp), `hang_doi_co_bien_va_loi_co_ten_co_dem` (đầy `MAX_PENDING_KEYS` ⇒ `QueueFull` + đếm, không ghi đè), `preedit_tu_dong_chot_o_bien_va_khong_mat_phim` (40 phím compose, preedit ≤ biên, ghép commit+preedit = đủ 40 `a`).

## 5. Tệp đã sửa/thêm & nợ cần lead/Agent 0 quyết

**Thêm**: `lib/vifast-ui-proto/src/input.rs` (651 dòng), `lib/vifast-ui-proto/tests/input_protocol.rs` (516), `lib/vifast-ui-proto/golden/input_v1.txt` + `.license`; `lib/vifast-gateway-core/src/ime.rs` (86), `lib/vifast-gateway-core/src/input.rs` (1.221), `lib/vifast-gateway-core/tests/input_ime.rs` (1.228), journal này.
**Sửa**: `lib/vifast-ui-proto/src/{lib,msg}.rs` (thẻ mới + module + re-export), `lib/vifast-gateway-core/src/{gateway,lib,policy}.rs` (field/API/glue/reconcile; policy arm không mở quyền), `lib/vifast-ui-proto/tests/resize.rs` (thẻ lạ 6→7, thêm chú thích lý do), `tools/vifast-uigw/src/main.rs` (in loại `Event::Input`, **không** nội dung), `user/uigw/src/{backend,guest}.rs` (2 arm match cho biên dịch; **không** nối input/termsrv). Không sửa `spec/`, `kernel/`, `termsrv_qemu.rs`, `golden/v1.txt`, `Queue.md`/`STATE`/`DECISIONS`.

**Nợ/điểm cần quyết:**
1. **FieldKind metadata**: KT-879 chọn **bảng metadata gateway** (`Gateway::set_field_kind`) + default theo `Role`, **không** thêm trường vào `Node` (tránh đổi wire/golden v1/JS). KT-870 cần ánh xạ `AppNode.field_kind` vào bảng này; KT-880/880b cần set `Terminal/Editor/Password/Url/Number` cho node hệ thống. Nếu Agent 0 muốn field kind trên chính `Node` (wire) ⇒ việc sau, cần duyệt đổi protocol.
2. **`Action::Focus` nâng cấp**: giờ phát thêm `Event::Input(InputEvent::Focus)` trước `Ack`, vẫn không cần lease/không audit. Client ngoài cây (JS) chưa biết thẻ `Event 8` ⇒ KT-880b phải cập nhật `web/proto.js` (Action 6 / Event 8 / RejectReason 10..13) trước khi Web gửi Focus/Input. Trong cây hiện **không** có sender nào gửi `Action::Focus`; CLI Rust đã in loại event.
3. **RawKey cần writer lease** (kể cả Local) và rate của actor. ADR chỉ nói lease áp cho commit; KT-879 chọn lease ở RawKey vì raw key có thể dẫn tới commit đổi dữ liệu (và khớp `Action::Key` cũ). Cần Agent 0 xác nhận (nếu muốn navigation/control không cần lease thì tách ở KT-880).
4. **PassThrough tới client**: hiện `Event::Input(PassThrough/Commit/Replace)` được gửi cho client đang focus để host-test quan sát; **chưa** nối backend Terminal/Editor. KT-880 cần định tuyến PassThrough tới shell/term/editor (hoặc thêm port output) và tránh echo Password trên renderer (Password không preedit/không audit nhưng `PassThrough` có `text` gửi chính sender; renderer phải che). Nếu Agent 0 muốn Password không mang `text` trong event, cần đổi nhỏ ở KT-880.
5. **Commit/Replace chưa đổi cây/`seq`** (chưa nối target); audit chỉ ghi loại `input_commit`/`input_replace` không nội dung. KT-880 phải áp atomic vào buffer/target, cập nhật node/`Upsert` (một mutation), giữ đúng một lần commit.
6. **Heap guest**: mỗi `RawKey` hiện đi qua `dedupe` (cache `Ack`, giới hạn 128/khoá `(actor,client)`) và `push_key` cấp phát `Vec`/`VecDeque`; trên bump heap 64 KiB, KT-880 cần fast-path/0-cấp-phát hoặc dedupe gọn cho phím. Ghi nợ rõ; **không** nới heap.
7. **Hằng `[TK]`** mới: `MAX_PENDING_KEYS=64`, `MAX_PREEDIT_CHARS=24`, `MAX_PREEDIT_BYTES=128`, `MAX_INPUT_TEXT_BYTES=512`, `MAX_SURROUNDING_BYTES=64` (giữ 64 B theo KT-869). Đổi hằng phải có duyệt/đo.
8. **Engine adapter (KT-880/885)**: `ImeSession` nhận `char` + `EngineContext`; adapter ViFastKey cần map `push/pop/finish` sang `Composer::push/pop/result(false/true)/diff`; tự giới hạn raw ≤ `MAX_RAW=24` hoặc trả commit; `Replace` dùng chỉ số `char` tương đối với `Surrounding.text`; chưa kéo `vfk-core` vào crate nào. `NoEngine` mặc định = không compose; KT-880 cần quyết mode mặc định khi cắm engine (hiện `ToggleIme` mặc định `Off`).
9. **Không kiểm QEMU/T2** theo phân công; không sửa `termsrv_qemu.rs`. `KT-881` có thể cần cấm dùng `Action::Key` legacy trên đường sản phẩm (hiện giữ nguyên legacy + comment; chưa thêm checker).
