# KT-880b — IME native TextField + Web boundary (D2-393, v0.1-34) — 2026-12-20

- **Worktree**: `/Users/mps/dvchd/wt-kt880b`, nhánh `task/kt880b`, base `cd9eb4980`.
- **Vai trò**: sub-agent `kt880b-text` (báo lead; **không** commit/push/merge, **không** chạy T2/nightly).
- **Thời gian**: bắt đầu 23:36 JST, kết thúc 00:14 JST (≈38 phút). QEMU: **1 con một lúc**, mọi lần qua
  `qemu_guard.sh`; không `pkill` toàn cục.
- **Bằng chứng**: `agent/JOURNAL/kt880b-textfield-web-20261220/` (log check, host, Node, QEMU, regression, ELF).
- **Ngoài T2**: **không** thêm bước vào `test/boot/expected.txt` (T2 vẫn 118); không chạy T2/nightly.

## 1. Kết quả chốt (nguồn sự thật: log trong thư mục bằng chứng)

- **Native TextField** (cửa sổ `Text`, node TextField "note"): gõ dấu bằng `sendkey` thật qua QEMU
  — Telex `tiếng`/`Việt`, sửa từ trong preedit (`tieengss`+Backspace), mode Off ASCII+Backspace,
  VNI `tie61ng`, toggle `Alt+I` Off→Telex→VNI→Off, Tab khi đang preedit ⇒ huỷ (không commit).
  Preedit hiển thị native (`FieldView`) và **không** vào cây/`seq`/audit (mọi marker `ime: preedit len>0`
  có `dseq=0 daudit=0`); commit/ASCII/Backspace ghi giá trị node qua gateway `SetValue`
  (`GuestDesktop::set_text_field_value`, lease/policy/audit/Upsert); giá trị cuối kiểm **từng byte**
  bằng giải khung COBS serial (codec `web/proto.js`): `OK upserts=11 len=40 expected_len=40`.
- **Web boundary**: TextField trong cây semantic render `<input readOnly inputmode=none data-ime=guest>`;
  `keydown` thô → `Action::Input(RawKey)` + `preventDefault`; `composition*`/`beforeinput` bị chặn;
  `Preedit/PreeditClear/Commit/Replace/PassThrough` từ guest gateway hiển thị (span preedit) và ghi node
  qua `SetValue`; `Alt+I` → `ToggleIme`; blur → `InputAction::Blur`; **không double-compose** (browser
  không chèn ký tự; mỗi Commit một SetValue; test Node case O + host test). Chrome ngoài cây (`#token`)
  **không** bị đổi (không readOnly/không data-ime, không handler composition).
- **Host tests**: `user/uigw/tests/text_field.rs` **5/5** (gateway + `ViFastKeyEngine` + node TextField:
  raw key → preedit → commit một lần, replay idempotent, Password/Url/Number không compose, Replace theo
  surrounding, `GuestDesktop::set_text_field_value`, `ImeService` FieldKind::Text); `user/uigw/tests/ime.rs`
  **11/11**; `tools/vifast-uigw/tests/web_app.rs` **2/2** (Node harness `webapp-ok A..O`); gateway-core
  `input_ime` **11/11**.
- **QEMU harness mới** `test/boot/kt880b-textfield.sh`: **14/14 TAP** (ngoài T2).
- **Hồi quy**: `desktop.sh` **21/21**, `kt880-ime.sh` **21/21**, `editor.sh` **15/15**,
  `kt870-app-subtree.sh` **18/18**, `desktop-sync.sh` **16/16**, `guest-direct-web.sh` **8/8**,
  `kt865-auth.sh` **15/15**, `kt866b-audit-head.sh` **34/34**, `desktop-actor-roles.sh` **6/6**.
- **ELF**: **130/160** (PT_LOAD=122 + 7 stack + 1 IPC), size **426,504 B**; final sau `cargo fmt`:
  sha256 **`dfe3107219230cc74ca570acacf9e9194d5cf08026c28695aad77f1d286483c9`** (plain
  `product-desktop`); sha trước fmt (đã chạy QEMU/hồi quy): `b67db78e557028f4d657992c51bc3b5dc936266dde1ac4f21b8b42f80d7e238f`
  (plain và `product-desktop,app-rig` giống hệt nhau). Tăng **+1 trang** so với base default 129/160
  (ngân sách dự kiến ≤4–5 trang; M3 ≤140).
- **`./bin/vifast check`**: **PASS** (`v2 check: PASS (L1 chạy trong gate --fast)`, `CHECK_RC=0`,
  `TỔNG check 190886 ms`; xem mục 2.1).

## 2. Bằng chứng máy

### 2.1 `./bin/vifast check`
```
$ PATH="$HOME/.cargo/bin:$PATH" ./bin/vifast check
v2 check: PASS (L1 chạy trong gate --fast)
--- fmt: OK
--- clippy: OK
--- workspace user: clippy 3 arch + host test (KT-404): OK
rules: PASS (/Users/mps/dvchd/wt-kt880b)
E1 tên tệp NTFS: PASS (3197 tên tracked)
# step-time-total   190886 ms  TỔNG check
CHECK_RC=0
```
Lưu: `vifast-check.log`. Lượt đầu `vifast-check-fmtfail.log` đỏ **duy nhất** `--- fmt: FAIL` (vì
file vừa sửa chưa `cargo fmt`; sau đó `cargo fmt --all` + `cargo fmt --manifest-path user/Cargo.toml
--all`, mọi bước khác đã OK) — chạy lại sau fmt ⇒ PASS toàn bộ, không nới bước nào.

### 2.2 Host tests
```
$ CARGO_TARGET_DIR=target-task/kt880b-host cargo test --manifest-path user/Cargo.toml -p vifast-uigw-guest --test ime --test text_field
test result: ok. 11 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out
test result: ok. 5 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out
$ CARGO_TARGET_DIR=target-task/kt880b-host cargo test -p vifast-uigw --test web_app
test result: ok. 2 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out
$ CARGO_TARGET_DIR=target-task/kt880b-host cargo test -p vifast-gateway-core --test input_ime
test result: ok. 11 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out
```
Lưu: `host-ime-textfield.log`, `host-web-app.log`, `host-gateway-input.log`.
Node harness trực tiếp: `webapp-ok A B C D E F G H I J K L M N O` (thêm case **O**: Web boundary
TextField/IME — focus/Focus event, 7 RawKey + preventDefault, preedit hiển thị không vào node,
Commit+PassThrough ⇒ đúng 2 SetValue, Upsert giữ focus, Backspace PassThrough 0x08, Alt+I
ToggleIme Telex→VNI→Off, Blur; `#token` ngoài cây không readOnly/không handler compose).
Case K cập nhật thẻ lạ `6`→`7` vì thẻ action `6` giờ là `Action::Input` (KT-879).

**Đỏ-trước** (log `red-before.log`, chạy codec/app/guest bản base `cd9eb4980`):
```
RED encodeEnvelope Input: BadAction
RED decodeEvent Input thẻ 8: BadTag:8
app.js base readOnly=0 onkeydown=0 data-ime=0
RED guest.rs base thiếu set_text_field_value (test text_field.rs không biên dịch)
RED desktop_ime.rs base thiếu focused_text_field (TextField field kind Text chưa nối)
```
(Ghi trung thực: test host `text_field.rs` mới không biên dịch trên base vì thiếu API; chưa lưu log
`cargo test` đỏ-trước cho Rust — chỉ xác nhận bằng grep/`git show` như trên; Node red-before dùng
`proto.js` base thật.)

### 2.3 QEMU harness KT-880b (`test/boot/kt880b-textfield.sh`)
Ảnh `product-desktop` (plain, engine ViFastKey thật, không phải `app-rig-kt872` stub); 1 QEMU HMP
`sendkey`; log `qemu/serial.log`; TAP `kt880b-textfield.tap`. Sau `cargo fmt` đã rebuild ảnh cuối
(`image-product-desktop-final`) và chạy lại **14/14** (`kt880b-textfield-final.tap`, `qemu-final/`,
ELF `dfe31072…`, 130/160) — cùng kết quả từng dòng như dưới:
```
ok 1 boot product-desktop desktop=1; ready heap=12768/65536 < 57344/65536
ok 2 focus cửa sổ Text (TextField node) + Alt+I bật Telex
ok 3 preedit Telex 'tiếng' hiển thị (len=7) mà KHÔNG ghi node/SetValue nào (ime-tf=0 trước khi chốt)
ok 4 TextField Telex: chốt 'tiếng' (total=15) + 'Việt' (total=22), mỗi lần một SetValue (ok=1)
ok 5 TextField sửa từ: 'tieengss' + Backspace + Enter ⇒ chốt 'tiếng' (total=29)
ok 6 tắt IME: ASCII ' abc' + Backspace ghi node (total 33→32), không qua engine
ok 7 TextField VNI: 'tie61ng' + Space chốt 'tiếng' (total=39) rồi space (40)
ok 8 heap bounded: 5 chu kỳ compose+Backspace; ổn định sau warm-up (đầu=22608/65536 cuối=22640/65536, 4 lần cuối giống nhau)
ok 9 Tab khi đang preedit ('tie') ⇒ huỷ preedit (len=0), không commit/không đổi giá trị node
ok 10 node TextField đúng byte: 'ViFastOstiếng Việttiếng abtiếng ' (OK upserts=11 len=40 expected_len=40 frames=25 ignored=16)
ok 11 marker chỉ số (không nội dung); preedit dseq=0 daudit=0; raw key 'tieengs'/'tie61ng'/'Vieejt' vắng serial (OK ime_lines=114 tf_lines=11 groups=10 preedit_dseq0=1)
ok 12 audit.log không chứa raw key/preedit/nội dung ('tieengs'/'tie61ng'/'tiếng'/'Việt' vắng)
ok 13 0 PANIC + 0 u-mode fault trên log (panic=0 fault=0)
ok 14 KT-880b ratchet M3: termsrv_desktop.elf = 130/160 (PT_LOAD=122 + 7 stack + 1 IPC ≤ 140)
# kt880b-textfield.sh: checks=14 fails=0
```
- Marker `ime-tf:` chỉ số (`commit len=… total=… ok=1 dseq=… daudit=… heap=…` / `edit …`); log
  `ime: preedit len>0` luôn `dseq=0 daudit=0`; `commit` qua SetValue có `dseq=1 daudit=1` (mutation
  hợp lệ của node, không nội dung). Heap: warm-up một lần +32 B (String capacity của preedit/engine)
  rồi **ổn định** 22640/65536 qua các chu kỳ; ready 12768/65536; không PANIC/fault.
- Giá trị node kiểm từng byte bằng `test/boot/lib/kt880b_decode.js` (COBS → `proto.js` → Upsert
  TextField, chỉ in số, không in nội dung).

### 2.4 Hồi quy (tuần tự, 1 QEMU/lần; log `regression/`)
| Harness | Kết quả | Ghi chú |
|---|---|---|
| `test/boot/desktop.sh` | **21/21** | `desktop.tap` |
| `test/boot/kt880-ime.sh` | **21/21** | `kt880-ime2.tap` (lượt 1 `kt880-ime.tap` 20/21 chỉ đỏ check 21 ELF do thiếu `CARGO_TARGET_DIR` trong env — chạy lại đúng env, không đổi test) |
| `test/boot/editor.sh` | **15/15** | `editor.tap` |
| `test/boot/kt870-app-subtree.sh` | **18/18** | `kt870b.tap` (lượt 1 17/18 chỉ đỏ check 18 ELF do cùng lý do env) |
| `test/boot/desktop-sync.sh` | **16/16** | `desktop-sync.tap` |
| `test/boot/guest-direct-web.sh` | **8/8** | `guest-direct-web.tap` |
| `test/boot/kt865-auth.sh` | **15/15** | `kt865-auth.tap` |
| `test/boot/kt866b-audit-head.sh` | **34/34** | `kt866b.tap` |
| `test/boot/desktop-actor-roles.sh` | **6/6** | `actor-roles.tap` |
| `test/boot/kt872-sample-app.sh` | **không chạy** | không chạm app field; đã build feature `product-desktop,app-rig-kt872` ⇒ `RC=0` (`image-kt872-build.log`, stub IME biên dịch được; xem mục 4) |

Ảnh: `target-task/kt880b-img/images/image-product-desktop` (plain), `image-app-rig`
(`product-desktop,app-rig`); fsutil cùng TD; `vifast-uigw` debug cùng TD.

### 2.5 ELF
| Ảnh | Byte | sha256 | Dùng/160 |
|---|---|---|---|
| `product-desktop` (final, sau fmt) | 426,504 | `dfe3107219230cc74ca570acacf9e9194d5cf08026c28695aad77f1d286483c9` | **130/160** |
| `product-desktop` (trước fmt — chạy QEMU/hồi quy) | 426,504 | `b67db78e557028f4d657992c51bc3b5dc936266dde1ac4f21b8b42f80d7e238f` | **130/160** |
| `product-desktop,app-rig` (trước fmt — hồi quy) | 426,504 | `b67db78e557028f4d657992c51bc3b5dc936266dde1ac4f21b8b42f80d7e238f` | **130/160** |

Base merger default 129/160 ⇒ KT-880b **+1 trang** (dự kiến ≤4–5; M3 ≤140; trần 160 giữ nguyên).

## 3. Tệp đã sửa/thêm + hunks dùng chung (cho lead merge)

| Tệp | Nội dung |
|---|---|
| `user/uigw/src/guest.rs` (**dùng chung với KT-873** — 2 hunk tối thiểu) | (1) `with_backend`: `gw.set_ime_engine(Box::new(crate::ime::ViFastKeyEngine))` ngay sau `gw.set_event_log_cap(8)`; (2) thêm `pub fn set_text_field_value(&mut self, node: NodeId, value: &str) -> bool` ngay trước `sync_terminal_text` — chỉ node `Role::TextField`, local write `SetValue` qua đúng cổng gateway (lease/policy/audit/Upsert). Không đổi hàm khác. |
| `user/programs/termsrv_qemu/desktop_ime.rs` | Đầu tệp: import `NodeId, Value`; doc `KT-880b`. Thêm `find_text_field` (đệ quy cây cửa sổ focus, không hard-code nhãn); `ime_field_kind`: focus≠0 + có TextField ⇒ `FieldKind::Text`; thêm `focused_text_field`, `text_field_value`, `ime_text_field_store`, `ime_text_field_commit`, `ime_text_field_bytes`; nhánh commit `field == FieldKind::Text` gọi `ime_text_field_commit`; stub `app_rig_kt872` thêm `focused_text_field`/`ime_text_field_bytes`. **Không** đổi nhánh Terminal/Editor hiện có. |
| `user/programs/termsrv_qemu/desktop.rs` (**dùng chung với KT-873** — 1 hunk) | `render_desktop_full`: dựng `FieldView` cho TextField đang focus (node/cursor từ cây, preedit từ `ime.service`) và truyền `field_view.as_ref()` thay `None` vào `render_desktop_static_with_ime`. |
| `user/programs/termsrv_qemu/desktop_ui.rs` (**dùng chung với KT-873** — 1 hunk) | `poll_keyboard`: sau `handle_pair_key`, nhánh `if ime_field_kind()==FieldKind::Text { Tab/Esc qua handle_ui_key; còn lại ime_text_field_bytes(&buf[..n]); continue; }` (không xuống shell). |
| `user/programs/termsrv_qemu/main.rs` (**dùng chung với KT-873** — 1 hunk import) | Thêm `FieldView` vào `use vifast_gpusrv::render::{…}`. |
| `user/uigw/tests/text_field.rs` (mới, 5 test) | Host test TextField/IME/Web boundary (xem 2.2). |
| `tools/vifast-uigw/web/proto.js` | Thẻ append-only: `Action::Input` (6; sub-tag 0..3), `Event::Input` (8; sub-tag 0..6), `RejectReason` 10..13; encode+decode. |
| `tools/vifast-uigw/web/app.js` | TextField trong cây: `readOnly` + `inputmode=none` + `data-ime=guest` + chặn `composition*`/`beforeinput`; `onfocus`→`Action::Focus`, `onblur`→`InputAction::Blur`, `onkeydown/onkeyup`→`Action::Input(RawKey)` (keycode Linux từ `event.code`, modifiers, phase) + `preventDefault`; `Alt+I`→`ToggleIme`; xử lý `Event::Input` (Focus/Blur/Preedit/PreeditClear/Commit/Replace/PassThrough) — preedit vào span `#ui-preedit-<id>` (không vào node), Commit/PassThrough ghi node qua `SetValue` (`expected_version: null`, draft lạc quan + Upsert xác nhận), focus restored sau re-render; `onchange` cũ giữ tương thích harness KT-883 (ô readOnly không sinh change thật). Chrome ngoài cây không đổi. |
| `tools/vifast-uigw/tests/web_app_harness.js` | FakeElement thêm `id` registry/`focus()`/`blur()`; case **O**; case K thẻ lạ 6→7; in `A..O`. |
| `tools/vifast-uigw/tests/web_app.rs` | Đòi `webapp-ok … O`; khoá tĩnh Web boundary (`input.readOnly = true`, `inputmode=none`, `data-ime=guest`, `oncompositionstart`, `onbeforeinput`, `onkeydown`, `kind: 'Input'`, `RawKey/ToggleIme/Blur`, `handleInputEvent`; `#token` không readOnly). |
| `test/boot/kt880b-textfield.sh` (mới, 14 TAP, ngoài T2) | Harness QEMU native TextField (xem 2.3). Env: `KT880B_IMAGE`, `KT880B_FSUTIL`, `KT880B_LOGDIR`, `KT880B_SKIP_BUILD`, `CARGO_TARGET_DIR` (cho check ELF). |
| `test/boot/lib/kt880b_decode.js` (mới) | Giải COBS serial → `proto.js` → Upsert TextField; chỉ in số. |
| Journal này + thư mục cùng tên | Bằng chứng. |

Không sửa: `spec/`, `kernel/` (chỉ build ảnh; không đổi watch list vì không thêm tệp termsrv), `lib/`,
`user/uigw/src/ws_guest.rs`, `desktop_pair.rs`, `termsrv_audit*`, Files/Editor/Notes/Processes SDK
(vùng KT-873), `test/boot/expected.txt`. 0 phụ thuộc mới, 0 `unsafe`, 0 `#[ignore]`/`#[should_panic]`,
không nới accept/ngưỡng/snapshot/test cũ.

## 4. Nợ / giới hạn (ghi rõ)

1. **Web QEMU WS e2e chưa chạy** riêng cho TextField: Web boundary chứng minh bằng Node harness case O
   (app.js + proto.js: raw key → preedit/commit/SetValue, không double-compose, `#token` ngoài cây) +
   host test Rust (gateway + `ViFastKeyEngine` + TextField node + `set_text_field_value`) + hồi quy
   `guest-direct-web.sh` 8/8 (Web guest-direct vẫn chạy). Chưa có driver WS thật bấm phím TextField trên
   QEMU (cần token Agent + lease; ngoài thời gian task). Không thêm harness T2.
2. **App TextField**: helper native duy nhất (`focused_text_field`) tìm TextField dưới **bất kỳ** cửa sổ
   đang focus, nên về lý thuyết app field dùng chung đường — nhưng ảnh `app-rig-kt872` dùng **stub IME
   ZST** (KT-872/DB22f0849) nên không compose trong ảnh đó; chưa chạy `kt872-sample-app.sh`/chưa kiểm
   app field trên ảnh thật. Ghi nợ "app field chưa test QEMU" (không chạm SDK/app).
3. **Web navigation**: `Tab`/`Shift+Tab`/mũi tên trong ô Web chỉ gửi raw key + gateway PassThrough; chưa
   chuyển focus cửa sổ/ô trên Web, chưa có `Surrounding` từ Web (engine ViFastKey chỉ Preedit/Commit nên
   Replace trên Web là fallback theo giá trị node). Web chưa xử lý selection/con trỏ giữa chuỗi (chèn ở
   cuối giá trị).
4. **Rejected SetValue**: app.js bỏ draft lạc quan của ô đang focus khi có `Rejected` bất kỳ (thô, chưa
   đối chiếu action_id); đủ cho đường lease/audit hiện tại nhưng có thể revert draft khi action khác bị
   từ chối.
5. **Heap**: warm-up một lần +32 B khi preedit/engine cấp capacity (đầu 22608 → 22640, sau đó ổn định);
   không nới trần 57344/65536.
6. **Đỏ-trước Rust** không có log `cargo test` riêng (chỉ `git show`/grep + Node red-before thật).
7. `kt872-sample-app.sh` chưa chạy; feature `product-desktop,app-rig-kt872` **đã build RC=0**
   (`image-kt872-build.log`, ảnh stub IME), chưa chạy harness trên ảnh đó.
8. Hồi quy chạy trên ảnh **trước `cargo fmt`** (khác biệt chỉ định dạng); harness KT-880b chạy lại
   **14/14** trên ảnh final sau fmt. ELF final plain sha `dfe31072…`; ảnh app-rig chưa rebuild lại sau fmt
   (cùng logic/130 trang).

## 5. Trạng thái git
Chỉ `git add -A` (KHÔNG commit/push; hook pre-commit chặn thiếu `VIFAST_ROLE=lead` — lead commit).
Danh sách: 9 tệp sửa (trên) + 4 tệp mới (`user/uigw/tests/text_field.rs`, `test/boot/kt880b-textfield.sh`,
`test/boot/lib/kt880b_decode.js`, journal + thư mục bằng chứng).
