# KT-873 — Files/Processes/Editor/Notes trên SDK Elm (sub-agent `kt873-sdk`)

- Cây: `/Users/mps/dvchd/wt-kt873`, nhánh `task/kt873`, base `cd9eb4980`; **chưa commit/push/merge** (`git add -A` cuối phiên; lead commit).
- Thời gian: bắt đầu 23:36 JST 2026-12-20, kết thúc ~01:05 JST 2026-12-21 (~89 phút; vượt target 75, trong hard 90).
- QEMU: chỉ 1 QEMU/lần cho task này; không `pkill` toàn cục.

## Thiết kế đã làm

- Terminal giữ ngoài SDK (nguyên đường nóng `apply_backend_text_single_target`/`finish_resize`), chỉ thêm nó vào SDK root như node con host-root?
  **Không**: Terminal (3 node: Window "Terminal"/Terminal/Label "size") do `DesktopBackend::init` tạo trực tiếp như cũ; phần còn lại
  (Files/Processes/Text + Editor meta) do app Elm mới `user/uigw/src/elm_desktop.rs` sở hữu.
- `elm_desktop.rs`: `DesktopApp` (impl `vifast_ui_elm::{App, State}`) + `DesktopElm` (Runtime + Renderer + IdBlock reserved 1024 id,
  `with_host_root_from(IdBlock::new(root, extra+1024), first_child=5)`); view: root `desktop` → `win-files` (Window "Files" → List `files` +
  Label `editor`), `win-procs` (Window "Processes" → `ListItem` `p<idx>`), `win-text` (Window "Text" → TextField `note` "ViFastOs").
- `apply_ops`: Remove → `remove_subtree`; Upsert → `add_node_with_id` (mới) / `update_node` (chỉ khi field/children khác — nhờ vậy
  refresh cùng dữ liệu = 0 `seq`), pass 3 `on_tree_upsert` cho mirror version; lỗi render ⇒ fail-closed.
- Files: `DesktopFs` có default `list_dir_into`/`create_file`/`mkdir_path`/`rename_path`; `ServiceDesktopFs` cài trên `FilesService`
  (stat/write/mkdir/rename/sync_all). `path_of` hỗ trợ đường dẫn tương đối lồng nhau (≥ 2 đoạn, chặn `.`/`..`/`audit.log`, ≤ 24 B).
  Thư mục hiện `/` (FileItem.name kết thúc `/` do list mới thêm). Node ListItem có action `open/select/delete/save/rename`; List có
  `create/mkdir/up`; `select` chỉ đánh dấu chọn (không điều hướng/đọc preview), `open` trên thư mục điều hướng. `rename`/`create`/`mkdir` đi
  gateway Local (`send_local_write`: lease → policy → backend → audit), Agent đã có quyền sẵn (`rename` cần confirm/lease).
- Prompt nhập tên (Alt+N/Alt+M/Alt+W/Alt+U ở panel Files): state `Prompt` trên Elm, Label `prompt` động trong cây; ASCII/Backspace/Enter/Esc +
  tổ hợp Alt khác bị bỏ qua; Enter gửi action Local (`create`/`mkdir` trên List, `rename` trên mục chọn) — fail-closed, audit.
- Editor: `EDITOR_MAX` 512 → **4096**; buffer `buf` tái dùng; mở theo đường dẫn tương đối lồng nhau; metadata `EditorMeta{open,path,status}`
  phản chiếu vào Label `editor` (chuỗi `closed` khi chưa mở / `<path>: <status>`, đóng giữ `<path>: closed`); mọi op mở/lưu/đóng đi
  `Msg::Editor` qua SDK. Lưu vẫn là `Action::Invoke.save` qua gateway/audit (không bypass).
- Processes: `refresh_processes` chuyển sang Elm (`Msg::Processes`), nhãn `pid=<pid> state=<tên state>` (`format_proc_label_named`,
  DEBT-1) — `format_proc_label` mã số giữ nguyên cho test cũ.
- **Khởi tạo 2 pha (sửa lỗi tràn stack)**: `DesktopBackend::init` chỉ tạo 3 node Terminal (như cũ); `ensure_elm` dựng Elm + render đầu.
  `GuestDesktop::{new,new_with_files}` (tests/API) gọi `boot_elm` ngay; `GuestDesktop::{new_lazy,new_with_files_lazy}` dùng ở
  `desktop.rs`; `rt_main` gọi `d.boot_elm()` **sau khi `Desktop::init` trả về** (khung init đã giải phóng) trước `flush_full`.
  Lý do: render Elm trong `Desktop::init` làm tràn stack 7 trang (fault Write `0x400f8ff8`; bản LTO `0x400f8f38`).
- `build_desktop.rs`: thêm watch + rlib `vifast_ui_elm` (index 13, sau gpusrv 12; dịch các index sau +1) và externs cho uigw;
  **hiện KHÔNG bật LTO** (xem mục ELF).

## Tệp thay đổi

- Mới: `user/uigw/src/elm_desktop.rs` (471 dòng), `user/uigw/src/file_prompt.rs` (142), `user/uigw/src/tests/elm_desktop.rs` (4 test).
- Sửa: `lib/vifast-ui-elm/src/diff.rs` (`Renderer::with_host_root_from` + host test mới trong `tests/diff_identity.rs`),
  `user/uigw/src/{backend.rs,editor.rs,file_panel.rs,files_fs.rs,guest.rs,lib.rs,proc_panel.rs,tests.rs,tests/backend.rs,tests/proc_panel.rs}`,
  `user/uigw/Cargo.toml`, `user/Cargo.lock` (chỉ thêm path dep nội bộ `vifast-ui-elm`),
  `kernel/vifast-kbin-riscv64/build_desktop.rs`,
  `user/programs/termsrv_qemu/{main.rs,desktop.rs,desktop_ui.rs}`.

## Test host (nguyên văn)

- `cargo test --manifest-path user/Cargo.toml -p vifast-uigw-guest --offline`:
  `test result: ok. 43 passed` (lib, gồm 4 test mới `kt873_*`) + integration: `11 passed`, `7 passed`, `4 passed`, `2 passed`, `5 passed`, `0 passed`.
- `cargo test -p vifast-ui-elm --offline`: `15 passed` (diff_identity, gồm test mới `kt873_host_root_from_bat_dau_sau_node_host`), `3 passed` (elm_runtime).
- Log: `logs/host-uigw-tests.log`, `logs/host-ui-elm-tests.log`.
- Đỏ-trước (log): `logs/kt873-red-sdk.log` (E0599 `with_host_root_from` thiếu), `logs/kt873-red-uigw.log` (28 lỗi biên dịch khi thiếu
  API/`elm_desktop` — chạy lại test mới trên mã cũ).

## QEMU — `editor.sh` (ảnh `product-desktop`, 1 QEMU)

```
# editor.sh: 14/15 — 1 ca đỏ
ok 2 ready heap=28416/65536 < 57344/65536
ok 3..10 (mở/gõ/lưu/copy/paste/đóng/mở lại dán/lưu)
not ok 11 10 lần mở/sửa/lưu: heap 36120/65536 -> 36160/65536 phải bằng nhau, 0 B tăng và < 57344/65536
ok 12 heap cuối 36160/65536 < 57344/65536
ok 13 đĩa /hello.txt sau tắt QEMU = nội dung mới (got=22 B, S1S1+hello.txt)
ok 14 /notes.txt không bị đụng
ok 15 không PANIC trong serial
```
Nguyên nhân ca 11: mỗi thay đổi metadata Editor sinh `Event::Upsert` (Label `editor`) → `event_log` cap 8 lưu bản clone Node;
tổng cỡ chuỗi trong ring phụ thuộc pha (opened/saved/closed) nên `heap used` lúc marker `editor op=close` dao động 36104–36224
(đo được blocks sống = 147 không đổi). Đã thử: (a) flush `out` trước khi đo, (b) đo trước `editor_close`, (c) cho `closed` giữ
`<path>: closed` cùng khuôn cấp phát — vẫn lệch 8–56 B. Chưa xử lý dứt điểm. Log: `logs/kt873-editor.out`, `editor/` (serial/disk/fixtures).

## ELF (mặc định, `--features product-desktop`, không LTO)

- `PT_LOAD=128`, `used=136/160` (base `cd9eb4980` = `129/160`; **+7 trang**, vượt ngân sách dự kiến ≤+4–5), `size=451080`,
  `sha256=7d8b38211bb0a799685ebcbad6678ecc1bbf4999b86bea7a286514647c56dd5b`.
- Section so với base: `.text +29462`, `.rodata +1600`, `.data/.bss 0`.
- Thử nghiệm (không giữ trong cây): thêm `-C lto=fat` vào args chương trình `termsrv_qemu/main.rs` ⇒ `PT_LOAD=115`, `used=123/160`,
  `size=401928`, sha `8a9bf6b61b9e3f3c53c62e41eff650d78c1392eed6fdc102b751380427ddd363` — nhỏ hơn base 6 trang. Tuy nhiên đo **trước** khi sửa
  lỗi tràn stack & chưa chạy lại QEMU sau khi defer Elm; chưa dám bật trong bản giao. Lead cân nhắc bật + chạy lại T1/T2.

## Nợ / việc chưa làm (trung thực)

- **Chưa viết harness QEMU `test/boot/kt873-*.sh`** (E2E Files qua phím/WS: tạo tệp/thư mục, thư mục con, rename, up; Editor ≥ 4 KiB + IME
  native; Notes SetValue; Processes snapshot; audit-head). Mới có host test cho các luồng này + `editor.sh` QEMU.
- **Chưa chạy** các hồi quy bắt buộc khác (`desktop.sh`, `kt880-ime.sh`, `kt870-app-subtree.sh`, `kt872-sample-app.sh`,
  `desktop-sync.sh`, `guest-direct-web.sh`, `kt866b-audit-head`, `kt865-auth.sh`, `desktop-actor-roles.sh`, `./bin/vifast check`).
  ⇒ chưa xác nhận: ảnh `app-rig-kt872` (heap 64 KiB + Editor buffer 8 KiB: boot editor.sh dùng 36.1 KiB; nguy cơ relaunch), prefix `NodeId`
  dịch ≥ 1029 do block 1024 (ảnh hưởng harness hardcode id), IME native trên Editor, WS files/processes snapshot (kt884).
- `editor.sh` ca 11 đỏ (heap dao động do event log).
- Các quyết định cần lead: (1) bật LTO cho `termsrv_desktop.elf` (giảm trang mạnh, cần T2); (2) giữ/hay thu nhỏ `ELM_BLOCK_IDS=1024`;
  (3) DEBT-1 nhãn Processes tên state đã bật (update `tests/proc_panel.rs` expectation; chưa chạy kt884/kt872).

---

## Cập nhật sau review lead (00:40–01:00 JST)

### Phát hiện chặn: kernel 2 MiB cho ảnh `app-rig`
- Build `--features product-desktop,app-rig` với bản no-LTO 136/160: boot **PANIC** `vifast-plat-riscv64/src/mmu.rs:303` —
  `PANIC: mmu: guard khong o 0x8040_0000` (positive + negative). Nguyên nhân: kernel nhúng `termsrv_desktop.elf` vào
  `.rodata`; ELF tăng +28.672 B (451.080 vs base 422.408) đẩy `.perhart` kết thúc `0x80402C00 > 0x80400000`
  (vượt miền kernel 2 MiB 11.264 B). Baseline chỉ còn ~17,4 KB headroom ⇒ ảnh app-rig chỉ chịu được ELF ≤ ~+4 trang.
  Log: `logs/kt873-desktop.out` (15/21 — 6 đỏ KT-886 do thiếu feature app-rig, không phải lỗi mới),
  `logs/kt873-desktop2.out` (app-rig no-LTO: 20/21 đỏ, PANIC mmu), `logs/kt873-build-apprig.log`.
- Lead duyệt bật `-C lto=fat` (chỉ chương trình `termsrv_qemu/main.rs` của desktop) trong `build_desktop.rs`:
  ELF **PT_LOAD=115, used=123/160, size=401928, sha256=a2213dd6350359f2a6a43db386110baafd95e9f805a417816abbe2af64086bf**
  (no-LTO trước đó: PT_LOAD=128, 136/160, size=451080, sha256=7d8b38211bb0a799685ebcbad6678ecc1bbf4999b86bea7a286514647c56dd5b).
- `desktop.sh` (ảnh `product-desktop,app-rig`, LTO, sau khi cấp trễ buffer Editor) = **21/21 xanh** (gồm PPM 3 panel,
  KT-886, Files Tab/Down/Ret/Confirm). Log: `logs/kt873-desktop-apprig-lto2.out`, `desktop/`.
  Trước đó 1 lần app-rig LTO còn 3 đỏ (8/9 Confirm do `u1a: alloc fail size=1464 align=8 used=50744/65536`;
  15 PPM hệ quả) → cấp trễ `Editor::{text,buf}` (`ensure_buffers` lần mở đầu) giảm ready heap 28416 → 20192 và hết lỗi.

### `editor.sh` ca 11 — nguyên nhân + phương án (CHƯA sửa được)
- Trạng thái mới nhất (LTO + lazy buffer + metadata đệm cố định `STATUS_WIDTH=12`): **14/15**, ready heap=20192/65536,
  ca 11: `heap 36160/65536 -> 36112/65536`; các ca 1–10, 12–15 xanh (`logs/kt873-editor-final.out`).
- Đã đo: `heap_stats_detailed()` lúc `editor op=close`: **`blocks` sống = 147 không đổi** (trước khi lazy), `used` dao động
  36088–36224 (bội 8); `stats` sau flush cũng dao động 36088–36208 với cùng `audit=6`.
- Nguyên nhân theo mã nguồn allocator (`user/runtime/freelist.rs`): `used += alloc_size` với `alloc_size` gồm cả **đuôi dư bị
  hấp thụ** khi khối rảnh không đủ tách (`tail < MIN_FREE_BLOCK`) ⇒ cùng tập 147 khối sống nhưng tổng `used` phụ thuộc lịch sử
  cấp/free. Chu kỳ cũ (trước KT-873) mở/lưu/đóng Editor **0 cấp phát**; nay mỗi open/save/close dispatch `Msg::Editor` → `Renderer::render`
  (BTreeMap/Elem/String churn) nên lịch sử free-list (và slack) khác nhau theo cách gộp phím/vẽ thưa của QMP.
- Đã thử (đều không ổn định được): (a) flush `out` trước khi đo trong nhánh Esc; (b) đo heap trước `editor_close`;
  (c) bỏ `sync_editor_meta` khi đóng; (d) đệm `status` cố định 12 ký tự (mọi Event::Upsert Label `editor` cùng cỡ;
  `event_log` chỉ lưu `LogEntry::Node(id)` — không phải nguồn); (e) cấp trễ buffer Editor. Không nới/sửa test.
- Phương án đề xuất: (1) chấp nhận nợ KT-873 với ca 11 (ghi rõ; test cũ không bị nới) — rủi ro T2 đỏ;
  (2) cập nhật Editor metadata **không qua render toàn cây** mỗi phím (chỉ phát đúng UPsert Label bằng `TreeStore::update_node`
  + `pending`/`on_tree_upsert` trong SDK) — vẫn SDK nhưng giảm churn; (3) thêm cơ chế freelist ổn định (ngoài phạm vi KT-873).
  Lead quyết.

### Hồi quy đã/chưa chạy
- Đã: host uigw 43 + integration (11,7,4,2,5), SDK 15+3; `desktop.sh` 21/21 (app-rig, LTO); `editor.sh` 14/15.
- **Chưa chạy** (hết giờ): `kt880-ime.sh`, `kt872-sample-app.sh`, `kt870-app-subtree.sh`, `kt884`, `desktop-sync.sh`,
  `guest-direct-web.sh`, `kt866b-audit-head.sh`, `kt865-auth.sh`, `desktop-actor-roles.sh`; `./bin/vifast check` (đang chạy — xem `logs/check.log`).
- **Chưa viết** harness QEMU `test/boot/kt873-*.sh` (không thêm bước T2).

---

## Chốt cuối (01:00 JST) — editor.sh 15/15 + check PASS

- **Sửa ca 11 (hướng lead duyệt (b))**: `EditorMeta` đổi ⇒ cập nhật **tại chỗ** Label `editor`:
  `DesktopElm::set_editor_meta` (`user/uigw/src/elm_desktop.rs`) đổi `state.editor`, `TreeStore::update_node(id)` (1 `Mutation`),
  `rt.on_tree_upsert(node)` đồng bộ version mirror — **không** `Renderer::render` toàn cây; fallback `dispatch` nếu thiếu node.
  `DesktopBackend::editor_meta_matches` + `GuestDesktop::sync_editor_meta` (`file_prompt.rs`) trả về ngay khi
  (open, path, status) không đổi (gõ chữ trong cùng status "editing": 0 cấp phát/0 dispatch).
  Nhờ vậy chu kỳ mở/lưu/đóng sau warm-up 0 cấp phát mới ⇒ free-list/slack ổn định: các marker close đều `heap=36104/65536`.
- `editor.sh` (LTO, `product-desktop`, `KT842_SKIP_BUILD=1`): **15/15 xanh**; `ok 2 ready heap=20192/65536`;
  `ok 11 10 lần mở/sửa/lưu: heap 36104/65536 -> 36104/65536 (0 B tăng; < 57344/65536)`.
  Log: `logs/kt873-editor-final2.out`, `logs/editor-final-serial.log`.
- Host tests sau sửa: uigw **43 passed** + integration 11/7/4/2/5; SDK 15+3 (log `logs/host-uigw-tests.log`).
- `./bin/vifast check`: lần 1 FAIL (`clippy::collapsible_match` trong `prompt_feed`; đã sửa match guard); lần 2 **PASS**
  (log `logs/check.log` — bản lần 2); lần 3 (sau sửa ca 11) đang chạy khi ghi dòng này — xem `logs/check3.log`/xác nhận cuối trong báo lead.

## Số cuối cùng (sau mọi sửa đổi)

- `./bin/vifast check`: **PASS** (`v2 check: PASS (L1 chạy trong gate --fast)`, `CHECK_RC=0`; log `logs/check3.log`).
- ELF `termsrv_desktop.elf` (LTO, `--features product-desktop`): `PT_LOAD=115`, **`used=123/160`**, `size=401928`,
  `sha256=92f39f8ba05acbc303352dd18cf9b8ba85ea103e95d348867a1d433d1a904542`.
- `editor.sh` 15/15 trên ảnh LTO build từ đúng nguồn cuối (trước bước chỉ sửa test/clippy guard tương đương);
  `desktop.sh` 21/21 trên ảnh `product-desktop,app-rig` LTO build trước bước sửa ca 11 (không đụng đường không-Editor;
  cần chạy lại ở T2 merge).
- Tệp sửa thêm so với bản journal đầu: `user/uigw/src/elm_desktop.rs` (STATUS_WIDTH, `set_editor_meta` tại chỗ, đệm cũ bỏ),
  `user/uigw/src/backend.rs` (`editor_meta_matches`, `set_editor_meta` không render, fix clippy match guard),
  `user/uigw/src/guest.rs` (`new_lazy`/`new_with_files_lazy`), `user/uigw/src/editor.rs` (buffer cấp trễ),
  `user/uigw/src/file_prompt.rs` (skip khi metadata khớp), `user/programs/termsrv_qemu/desktop.rs` (`boot_elm`),
  `user/programs/termsrv_qemu/main.rs` (gọi `boot_elm` sau `Desktop::init`), `user/programs/termsrv_qemu/desktop_ui.rs`
  (prompt Files + flush COBS trước marker close), `kernel/vifast-kbin-riscv64/build_desktop.rs` (LTO + rlib ui_elm),
  `user/uigw/src/tests/{backend,proc_panel,elm_desktop}.rs`, `user/uigw/src/tests.rs`.
- Kết thúc: ~00:56 JST 2026-12-21 (≈80 phút). `git add -A` — **chưa commit/push/merge**.
