# KT-883 — Native renderer generic (Window / List / ListItem / Button / Group / TextField) — 2026-12-20

- Worktree: `/Users/mps/dvchd/wt-kt883` — nhánh `task/kt883`, base `6b471238` (main sau KT-865 + KT-886).
- Vai trò: subagent `kt883` (báo cáo cho lead; không merge/push; không chạy T2 `gate --fast`/`nightly`).
- Thư mục bằng chứng: `agent/JOURNAL/kt883-native-renderer-20261220/`.
- Trạng thái: **XONG phần triển khai + kiểm host/QEMU trên ảnh cuối**; còn commit (xem mục 8).

## 1. Mục tiêu và kết quả chốt

Generic hoá renderer Native để vẽ **N cửa sổ theo cây** thay vì 3 panel hard-code
(Terminal/Files/Processes), thêm style theo `Role` (`Button`, `Group`, `TextField`, `List`/
`ListItem`, `Label`, `Unknown`), đưa `TextField` thành node cây (cửa sổ thứ 4 `Text`) với
`Value::Text` cập nhật qua `SetValue` có biên, và dùng **một fixture cây chung Web/Native**
(`test/fixtures/kt883-tree.tsv`).

Kết quả cuối (nguồn sự thật: log trong thư mục bằng chứng):

- `./bin/vifast check` → `v2 check: PASS (L1 chạy trong gate --fast)` (exit 0; `TỔNG check 401261 ms`).
- Host tests: `render` **30 passed**; `vifast-uigw-guest --lib` **38 passed**; `vifast-uigw --test web_app` **2 passed**
  (gồm Node harness in `webapp-ok A B C D E F G H I J K L M N`).
- ELF cuối: **102/160 trang**, size **311,816 B**, sha256 **`0291cb1094d5d8d60b6173be0e9559d0244b134a7875e6fe1d589b1d6fcc29d7`**,
  ratchet `102/160`; tăng **+1 trang** so với base **101/160** (ngân sách ≤ +5, phép đo PT_LOAD: 94 + 7 stack + 1 IPC = 102).
- QEMU trên ảnh cuối: xem bảng mục 5 (`desktop`, `desktop-mouse`, `desktop-sync`, `editor`,
  `desktop-delete-persist`, `term-resize`, `kt865-auth` xanh; `kt861` 16/17 chỉ đỏ trần trang cũ).

## 2. Tệp đã sửa (11 tracked + 2 mới: fixture + journal)

| Tệp | Vai trò thay đổi |
|---|---|
| `user/gpusrv/src/render.rs` | Generic hoá `render_desktop*`/`render_desktop_static*` + `hit_test`/`DesktopState`; bỏ `PANEL_*`, `panel_name`, `panel_rects`, `window_panels`, `panel_item_ids`, `static_panel_item`, `next_y`, `static_draw_confirm`; thêm `MAX_WINDOWS=16`, `FIELD_ADVANCE=24`, `FieldView`, `window_rect`, `window_label`, `window_count`, `window_item_count/id`, `fill_window_counts`, `editor_target_window`, `focus_change_rects`, `draw_text_field` dùng chung alloc/static; style theo `Role`; `on_key` nhận `&[usize]`; `selected: [usize; MAX_WINDOWS]`. |
| `user/gpusrv/tests/render.rs` | Cập nhật test cũ sang API generic; thêm **11 test KT-883** (4 Window, N cửa sổ, style Button/Group/TextField, advance 24, FieldView focus/preedit/selection/password, static == reference, editor target theo `actions`, 0 tên panel cứng, fixture chung Web/Native). Tổng 30 test xanh. |
| `user/uigw/src/backend.rs` | Thêm cửa sổ thứ 4 `Window "Text"` + con `Role::TextField` label `"note"`, value `"ViFastOs"`, actions `["set_value"]`; `Action::SetValue` cho TextField cập nhật node, biên `MAX_INPUT_TEXT_BYTES` (`too_long`), từ chối node không phải Text bằng `InvalidArgument`. |
| `user/uigw/src/tests/desktop.rs` | Thêm 2 test KT-883: cây có 4 Window + TextField; `SetValue` cập nhật node + biên `too_long`. |
| `user/programs/termsrv_qemu/main.rs` | Import API render generic mới (bỏ `panel_name`/`PANEL_*`). |
| `user/programs/termsrv_qemu/desktop.rs` | `window_counts`, `files_panel`, `panel_label` đọc từ cây; thay `panel_counts`, `panel_index_for_node` và các chỗ dùng `PANEL_*`; truy cập `selected` an toàn; `sync_confirm_from_gateway` dùng `files_panel`. |
| `user/programs/termsrv_qemu/desktop_ui.rs` | `handle_ui_key` theo `counts: &[usize]`; focus Files theo `files_window_id`; confirm fallback dùng `files_panel`; log marker dùng `panel_label`; mọi chỗ dùng `PANEL_*` → generic (`window_counts`, `files_panel`, `selected.get`). |
| `test/boot/lib/desktop_ws.js` | Nới regex marker focus `desktop: focus panel=(.+?) index=0` (không hard-code tên 3 panel). |
| `test/boot/lib/kt861_web_parity.js` | Nới regex `focus panel=(.+?) index=\d+`; vòng Tab `i < 6` đủ 4 cửa sổ. |
| `test/fixtures/kt883-tree.tsv` (mới) | Fixture cây chung Web/Native: 4 Window (Terminal/Files/Processes/Ghi chú), đủ Role Terminal/List/ListItem/Label/TextField/Button/Group/Unknown(900), actions + children; comment SPDX. |
| `tools/vifast-uigw/tests/web_app_harness.js` | Thêm `parseTreeFixture()` đọc fixture chung; case `N` dựng 4 cửa sổ Web (Terminal chính vào `#term-out`, Files/Processes/Ghi chú trong `#windows`), thao tác TextField node 32 bằng `SetValue`, Button node 27 trong Group `Invoke`; in `webapp-ok A..N`. |
| `tools/vifast-uigw/tests/web_app.rs` | Cập nhật doc/assert stdout đòi `... K L M N` + message A..N. |
| `agent/JOURNAL/kt883-native-renderer-20261220.md` + thư mục cùng tên (mới) | Journal + bằng chứng (log check/host/QEMU/PPM/ELF). |

**Tệp chung/dùng chung đã chạm** (báo lead để tránh trùng việc với KT-865b/866b):
`test/boot/lib/desktop_ws.js`, `test/boot/lib/kt861_web_parity.js`,
`test/fixtures/kt883-tree.tsv`, `tools/vifast-uigw/tests/web_app_harness.js`,
`tools/vifast-uigw/tests/web_app.rs`.
Không sửa `tools/vifast-uigw/src/**`; không chạm `user/uigw/src/ws_guest.rs`,
`guest.rs`, `user/uigw/src/tests/auth*`, `user/programs/termsrv_qemu/termsrv_audit.rs`,
`termsrv_audit*`, `user/programs/termsrv_qemu/desktop_pair.rs` (vùng KT-865b/866b).
Không chạm `spec/`, `kernel/`, `lib/`, syscall/ABI; 0 dependency mới; 0 `unsafe` mới;
0 `#[ignore]`/`#[should_panic]`; không nới accept/ngưỡng/snapshot; không `--no-verify`;
không thêm bước T2 (giữ 118).

## 3. Hành vi generic mới (chi tiết theo code)

- `window_count = số node Role::Window` (mặc định `NodeView::window_count`); layout `window_rect(n, i, w, h)`:
  - `n=1`: một cửa sổ toàn vùng nội dung;
  - `n=2`: 2 cột 60/40;
  - `n>=3`: 2 cột 60/40 ở 60% trên + `n-2` cửa sổ chia đều phần dưới (n=3 trùng đúng rect cũ
    `(8,32,369,249)`, `(385,32,247,249)`, `(8,289,624,159)`; n=4 thêm `(324,289,308,159)`);
    các rect rời nhau và nằm trong vùng nội dung.
- Style theo `Role`: `Label`/`Unknown` giữ kiểu cũ; `Button` `[label]` nền `EDGE`; `Group`
  `{label}` + đệ quy con thụt glyph; `List` `[] label` + đệ quy; `TextField` dùng chung
  `draw_text_field` (nền `WIN`/`EDGE`, viền `EDGE`/`FOCUS` 2 px, nhãn `FG_MID`, value
  `FG_TOP`, preedit `FG_TERM`, selection nền `EDGE`, con trỏ `FOCUS`, Password che `*` không
  preedit/selection, advance `FIELD_ADVANCE = 24`); `-` `ListItem` (chọn: `FG_TOP`/`EDGE`,
  không chọn: `FG_ITEM`/`WIN`). Hỗ trợ `state` FOCUSED/SELECTED của node.
- `render_desktop_view`/`render_desktop_static_view(..., field: Option<&FieldView<'_>>)`;
  wrapper cũ `render_desktop`/`render_desktop_static` giữ signature + `field=None`.
- `window_item_count`/`window_item_id`/`fill_window_counts` đệ quy `List`/`Group` (Button,
  ListItem); `hit_test`/`hit_panel`/`hit_walk` tương ứng; `editor_target_window` chọn cửa sổ
  đầu có mục `actions` không rỗng (không dò tên), fallback cửa sổ đầu có mục chọn.
- `status_line` lấy nhãn cửa sổ từ cây; `DesktopState.selected` 16 slot, `on_key(&mut self,
  key, counts: &[usize])` vòng `0..N` an toàn khi `counts` ngắn/0.
- `Text` window mặc định `SetValue` cập nhật node; `TextField` chưa nối input/IME (xem nợ KT-880b).

## 4. Bằng chứng đỏ-trước → xanh (host)

- Đỏ-trước trên base `6b471238` (log giữ nguyên):
  - `red-render-before.log`: 3 test mới đỏ (`kt883_fourth_window_is_drawn_generic`: `left: 3 / right: 4`;
    `kt883_single_window_has_no_placeholder_panels`: `left: 3 / right: 1`;
    `kt883_text_field_button_group_render_by_role`: thiếu node/assert).
  - `red-uigw-before.log`: `kt883_product_tree_has_fourth_window_with_text_field_node` đỏ
    (`left: 3 / right: 4`, 36 filtered out).
- Xanh trên cây làm việc (log đầy đủ):
  - `host-render-green.log`: `test result: ok. 30 passed; 0 failed; 0 ignored; ...`
    (lệnh: `CARGO_TARGET_DIR=target-task/kt883 RUSTFLAGS="--cfg rt_alloc" cargo test --manifest-path user/Cargo.toml -p vifast-gpusrv --test render`).
  - `host-uigw-green.log`: `test result: ok. 38 passed; 0 failed; 0 ignored; ...`
    (lệnh: `... -p vifast-uigw-guest --lib`).
  - `web-app-harness.log`: `2 passed; 0 failed` (lệnh: `CARGO_TARGET_DIR=target-task/kt883-host cargo test -p vifast-uigw --test web_app`);
    test Node in stdout `webapp-ok A B C D E F G H I J K L M N`, gồm case `N` đọc fixture chung
    4 cửa sổ + SetValue node 32 + Invoke Button node 27.
- `./bin/vifast check` (log `check.log`, exit 0):
  - `v2 check: PASS (L1 chạy trong gate --fast)`
  - `--- fmt: OK`; `--- clippy: OK`; `--- workspace user: clippy 3 arch + host test (KT-404): OK`
  - `rules: PASS (/Users/mps/dvchd/wt-kt883)`; `E1 tên tệp NTFS: PASS (2638 tên tracked)`
  - `abi-check: PASS`, `gen-check: PASS (code + docs khớp spec/abi.toml)`, `scn-check: PASS (27 tệp, 0 blocked, 16 nhóm)`
  - Lần chạy check đầu tiên sau khi sửa code bị 2 bước FAIL (`fmt`; `workspace user` clippy
    báo 2 lỗi: needless lifetime ở `window_label`, if-same-then-else ở `on_key`); đã sửa,
    `cargo fmt`, chạy lại `./bin/vifast check` → xanh toàn bộ (log hiện tại).

## 5. Bằng chứng QEMU (ảnh cuối sau rebuild sạch; 0 lỗi sản phẩm)

Ảnh cuối:
- plain `product-desktop`: `target-task/kt883/riscv64gc-unknown-none-elf/release/vifast-kbin-riscv64`
  sha256 `833903c4cfdc963666db740f751401276cad4cf097de619f066bbdf59bb74e88`;
- `product-desktop,app-rig`: sha256 `2dbfbd0c69f2eb67536fcf931d9e8003308fee7b9a5ee2e2ab5b5438d54cd9e9` (chỉ dùng cho `desktop.sh`);
- `termsrv_desktop.elf` cuối: 311,816 B, sha256 `0291cb1094d5d8d60b6173be0e9559d0244b134a7875e6fe1d589b1d6fcc29d7`,
  `PT_LOAD pages=94; +7 stack +1 IPC = 102/160`, ratchet `102/160` (xem `elf.txt`, `qemu/final-image.txt`).
- Ghi chú rebuild: sau khi `cargo fmt` + sửa clippy (chỉ đổi signature/điều kiện tương
  đương + format), đã `cargo clean -p vifast-kbin-riscv64 --target riscv64gc-unknown-none-elf --release`
  và build lại cả ảnh plain + app-rig; ELF cùng kích thước/trang, sha đổi do debug/line
  info sau fmt. Mọi kết quả QEMU dưới đây chạy trên ảnh cuối này.

| Harness | Kết quả cuối | Log | Ghi chú |
|---|---|---|---|
| `desktop.sh` | **21/21 xanh**; PPM `desktop_ppm.py`: **22 kiểm, 0 đỏ** | `qemu/desktop.log`, `qemu/desktop/desktop-ppm.log` | ảnh app-rig; 4 cửa sổ (Terminal/Files/Processes/Text) vẽ live; PPM `desktop.ppm` |
| `desktop-mouse.sh` | **15/15 xanh**; PPM mouse + mouse-confirm xanh | `qemu/desktop-mouse.log`, `qemu/desktop-mouse/mouse-ppm.log`, `mouse-confirm-ppm.log` | click/Confirm/pointer + vắng tablet |
| `desktop-sync.sh` | **16/16 xanh** | `qemu/desktop-sync.log`, `qemu/desktop-sync/driver.out`, `serial.log`, `hub.out` | WS relay + Local preempt + reconnect; chạy đơn lúc hệ nhàn |
| `editor.sh` | **15/15 xanh** | `qemu/editor.log`, `qemu/editor/serial.log` | mở/sửa/lưu Editor + clipboard |
| `desktop-delete-persist.sh` | **18/18 xanh** | `qemu/desktop-delete-persist.log`, `qemu/desktop-delete-persist/serial-boot{1,2}.log` | 2 boot cùng đĩa; xoá `/notes.txt` bền + audit |
| `term-resize.sh` | **9/9 xanh** | `qemu/term-resize.log`, `qemu/term-resize/serial.log` | Resize + layout generic |
| `kt865-auth.sh` | **15/15 xanh** | `qemu/kt865-auth.log`, `qemu/kt865-auth/{positive,negative}.log` | RNG `bytes=2048 ok=1`; pair mint/revoke/expire; vế âm no-rng fail-closed |
| `kt861-web-parity.sh` | **16/17**, chỉ đỏ `elf-frozen-pages: PT_LOAD=94 (cần ≤88+8=96)` | `qemu/kt861-web-parity.log`, `qemu/kt861-web-parity/driver.out` | **trần trang cũ stale**; 16 kiểm chức năng Web/Native parity xanh (gồm regex focus mới) |
| `kt884-processes.sh` | **14/15 xanh**, chỉ đỏ `elf-frozen-pages: PT_LOAD=94 (cần ≤88+7+1=96)` | `qemu/kt884-processes-final.log`, `qemu/kt884-processes-final/desktop-ppm.log` | Web 3 ListItem thật + refresh 4 PROCCHANGE + Native PPM `--processes` xanh (`panel Processes 2100 px`); đỏ duy nhất trần trang cũ. Hai lượt trước (trước rebuild/ảnh bận) giữ ở `qemu/kt884-processes*` để đối chiếu flake mục 7. |

PPM bằng chứng: `qemu/desktop/desktop.ppm`, `qemu/desktop-mouse/mouse.ppm`,
`qemu/desktop-mouse/mouse-confirm.ppm`, `qemu/kt884-processes-final/processes.ppm`.

## 6. Fixture chung Web/Native

- Tệp: `test/fixtures/kt883-tree.tsv` (18 dòng dữ liệu, 10 cột: id/parent/role/label/value
  kind/value/version/state/actions/children; comment SPDX).
- Native: `user/gpusrv/tests/render.rs` đọc bằng `include_str!`; test
  `kt883_shared_web_native_fixture_renders_generic_tree` kiểm 4 Window nhãn
  Terminal/Files/Processes/Ghi chú, `counts=[0,2,2,0]`, item id 12/13/22/27 (List + ListItem
  + Button trong Group), render và 0 tên panel cứng.
- Web: `tools/vifast-uigw/tests/web_app_harness.js` `parseTreeFixture()` đọc cùng tệp; case
  `N` dựng 4 cửa sổ, nhập SetValue node 32 (`note`), Invoke node 27 trong Group; stdout
  `webapp-ok ... M N`.
- Đã kiểm cả `web_app.rs` (Rust host) và chạy Node trực tiếp (cùng stdout).

## 7. Flake T-INFRA (ghi trung thực, không nới ngưỡng)

- **`desktop-sync.sh` lượt đầu** (chạy song song `cargo check` + 2 QEMU khác, ảnh trước
  rebuild): 3/16 đỏ (`local-preempts-agent-lease`, `native-key-to-web-delta`,
  `ws-reconnect-delta-resume`) do timeout 1200 ms của driver khi máy bận; serial vẫn có
  `lease holder=local seq=16`, `focus Files`. Log giữ: `qemu/desktop-sync-loadfail.log`,
  `qemu/desktop-sync-loadfail/`. Chạy lại **một lần** lúc nhàn: 16/16 xanh; chạy lại trên
  ảnh cuối: 16/16 xanh (`qemu/desktop-sync.log`).
- **`kt865-auth.sh` lượt đầu** (cùng bối cảnh bận): `# rng: bytes=64 dist=58 ok=0`
  (RNG lấy dở 64 B do timeout fill) ⇒ pair fail `no-entropy`, 9/15 đỏ. Log giữ:
  `qemu/kt865-auth-loadfail.log`, `qemu/kt865-auth-loadfail/`. Chạy lại lúc nhàn: 15/15 xanh;
  chạy lại trên ảnh cuối: 15/15 xanh (`qemu/kt865-auth.log`).
- **`kt884-processes.sh` lượt 2 (trước rebuild ảnh cuối)**: PPM chụp khung boot cũ
  (`Processes` rỗng) vì chạy song song `./bin/vifast check` (host cargo/clippy) và harness
  chỉ chờ `sleep 3.5` (30 tick 3 s theo nhịp guest; log `qemu/kt884-processesb.log` +
  `desktop-ppm.log`). Lượt 1 lúc nhàn hơn: PPM `--processes` xanh (`panel Processes: có mực
  chữ hàng mục (2100 px)` tại `qemu/kt884-processes/desktop-ppm.log`). Lượt cuối trên ảnh
  cuối, chạy đơn: PPM `--processes` xanh trở lại (chỉ còn trần trang cũ đỏ). Không sửa
  harness/không nới timeout trong task này.
- Các lượt green cuối được chạy **tuần tự/lúc không compile nặng**; không có retry nào khác.

## 8. Commit / trạng thái bàn giao

- Đã `git add` toàn bộ 11 tệp sửa + `test/fixtures/kt883-tree.tsv` + journal và thư mục bằng
  chứng, rồi thử `git commit` trên nhánh `task/kt883`. Hook **`vifast-guard` (pre-commit) TỪ
  CHỐI**: `chưa đặt VIFAST_ROLE ... fail-closed` (`RESULT=DENY hook=pre-commit role=(chưa đặt)`).
  Không tự đặt `VIFAST_ROLE`, không dùng `--no-verify` — **nhờ lead (Agent 1) commit giúp**
  từ worktree `/Users/mps/dvchd/wt-kt883` (index đã staged sẵn).
- Vì vậy **chưa có commit sha** trong task này; lead lấy `git rev-parse HEAD` sau khi commit.
- Không chạy T2 `gate --fast`/`nightly` (lead lo), không merge/push, không sửa `agent/QUEUE.md`/
  `STATE.md`/`NOW.md`.

## 9. Nợ / điểm chưa làm (không nới phạm vi)

1. **KT-880b** — `FieldView` + `TextField` render/state đã có, nhưng đường nối raw-key/IME
   của gateway vào `TextField` node (focus/preedit/cursor/selection qua `Input`/`Focus`) chưa
   nối; `Text` window chưa gõ phím native; hiện chỉ `SetValue` (host + gateway action) cập
   nhật value node, biên `MAX_INPUT_TEXT_BYTES`.
2. **Trần trang cũ** ở `test/boot/kt861-web-parity.sh` (88+8=96) và
   `test/boot/kt884-processes.sh` (88+7+1=96) sẽ đỏ với ELF 102/160 của KT-883 (ngân sách
   task cho phép ≤106). Không nới trong task này; cần lead cập nhật phép kiểm trần trang
   (hoặc chốt nợ) nếu chạy 2 harness đó.
3. `test/boot/desktop_ppm.py` vẫn mô tả hình học 3 panel cũ (top 60% + bottom full-width);
   với 4 cửa sổ nó vẫn xanh vì vùng bottom chứa Processes (bottom-left) + Text ở phần còn
   lại, nên chưa kiểm riêng cửa sổ thứ 4; các test host (`render.rs`) kiểm layout 4 cửa sổ.
   Không sửa `desktop_ppm.py` để giữ kỳ vọng harness cũ.
4. Không chạy `desktop-lease-timeout.sh`/`desktop-actor-roles.sh`; đã chọn lọc 9 harness trên
   ảnh cuối (7 xanh trọn; kt861/kt884 chỉ đỏ trần trang cũ).
5. File `.tsv` nằm trong `test/fixtures/` (ngoài R3); có comment SPDX trong tệp, không cần
   sidecar. Không có dependency/unsafe/ABI/kernel mới.
