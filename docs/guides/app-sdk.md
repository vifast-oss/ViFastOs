# App SDK — `vifast-ui-elm`, app ngoài process riêng, Files/Processes/Editor/Notes

**Phạm vi:** SDK Rust Elm-style (`lib/vifast-ui-elm`), gateway subtree (`KT-870`), app ngoài mẫu
(`KT-872`), app in-tree `Files/Processes/Editor/Notes` trên SDK (`KT-873`). Số đo lấy từ journal/log
trong repo. Mã tham chiếu: `main` sau merge `KT-880b` + `KT-873` và sửa cycle5 `028cc157e`/
`83a08e1f9` (`WS_TX_CAP=1024`, compat `app-rig-kt872`, Processes nhãn tên state sau `KT-895`, IME Editor hoãn
metadata). Số cổng cuối: T2 **118/118**, nightly --core **3/3**, soak **7/7**, `check` PASS, ELF
merge **124/160**, ảnh `app-rig-kt872` merge **119/160**; nguồn/log trong
[`../releases/v0.1.0.md`](../releases/v0.1.0.md) §8. Nền:
[`../hien-trang/05-ui-gateway.md`](../hien-trang/05-ui-gateway.md) §1.1,
[`security-model.md`](security-model.md), [`limits.md`](limits.md).

## 1. `vifast-ui-elm` — API và bất biến

`no_std + alloc`, `#![forbid(unsafe_code)]`, 0 phụ thuộc ngoài `vifast-ui-proto`. Tệp:
[`lib/vifast-ui-elm/src/lib.rs`](../../lib/vifast-ui-elm/src/lib.rs) (tổng quan),
[`key.rs`](../../lib/vifast-ui-elm/src/key.rs) (`Key`, `Elem`),
[`diff.rs`](../../lib/vifast-ui-elm/src/diff.rs) (`Renderer`, `Op`, `DiffError`, `IdBlock`),
[`elm.rs`](../../lib/vifast-ui-elm/src/elm.rs) (`App`, `Runtime`).

```rust
use vifast_ui_elm::{App, Elem, IdBlock, Renderer, Role, Runtime};

impl App for MyApp {
    type State = MyState;
    type Msg = MyMsg;
    fn update(&mut self, state: &mut MyState, msg: MyMsg) { /* luật state */ }
    fn view(&self, state: &MyState) -> Elem {
        Elem::new("win", Role::Window)
            .child(Elem::new("count", Role::Label).label(format!("count={}", state.count)))
    }
}

let mut rt = Runtime::new(MyApp, MyState::default(),
    Renderer::with_host_root(IdBlock::new(base, max_nodes)));
let ops = rt.render()?;      // frame đầu: chỉ con (host-root); Renderer::new phát cả root
let ops = rt.dispatch(Msg::Inc)?;   // update → view → keyed diff: chỉ node đổi
for batch in vifast_ui_elm::chunk_ops(&ops, vifast_ui_elm::APP_MAX_OPS_PER_PATCH) {
    /* Patch.ops = batch (≤ APP_MAX_OPS_PER_PATCH) */
}
rt.on_patched(&versions);    // mirror version từ Patched.versions / TreeUpsert
```

Bất biến (nguồn: `KT-871` journal [`kt871-ui-elm-sdk-20261219.md`](../../agent/JOURNAL/kt871-ui-elm-sdk-20261219.md)):

- **Danh tính**: `NodeId` ổn định theo key ngữ nghĩa `(NodeId cha, Key)`, cấp đơn điệu trong
  `IdBlock [base, base + count)`, **không tái sử dụng** (key xoá rồi thêm lại nhận id mới).
- **Diff keyed**: chỉ `Op::Upsert` cho node mới/đổi (so role/label/value/actions/state/parent/children)
  và `Op::Remove`; frame không đổi trả rỗng; **không** có đường phát `Snapshot` toàn cây. Thứ tự con
  đổi ⇒ chỉ `Upsert` cha; key đổi/chuyển cha ⇒ `Remove` cũ + `Upsert` mới; xoá cây con ⇒ `Remove`
  postorder + `Upsert` cha.
- **`expected_version`**: node mới `None`; node đổi `Some(v)` theo mirror; node phát ra mang
  `version = v + 1` (gateway là trọng tài — đồng bộ lại bằng `on_patched`/`on_tree_upsert`).
- **Hai chế độ**: `Renderer::new` (SDK sở hữu root, frame đầu `Upsert` root) hoặc
  `Renderer::with_host_root` / `with_host_root_from` (gateway đã tạo root tại `base`; SDK chỉ phát
  op cho con; `KT-873` thêm `with_host_root_from` cho host-root đã có node host).
- **Compat id (`KT-873` cycle5)**: `Renderer::next_id()` + `skip_ids_to(next)` (chỉ dùng cho
  compat `app-rig-kt872`) cho phép nhảy id SDK trong block mà không cấp node; ảnh sản phẩm/app-rig
  không dùng.
- **Lỗi fail-closed** (`DiffError`): `DuplicateKey`, `RootKeyChanged`, `IdBlockExhausted`, `BadBlock`,
  `VersionOverflow`; `render` lỗi thì cây/mirror/cấp phát id **không đổi**.
- **Hằng `[TK]`**: `APP_MAX_NODES = 16`, `APP_MAX_OPS_PER_PATCH = 16`; `chunk_ops` cắt patch.
- **Test host** (`cargo test -p vifast-ui-elm --offline`): `diff_identity` 15, `elm_runtime` 3
  (KT-873: `15 passed` + `3 passed`, log `agent/JOURNAL/kt873-sdk-files-editor-20261220/logs/host-ui-elm-tests.log`).

Chưa nằm trong SDK (nợ): adapter `Op` mang `Node` đầy đủ (`children`/`version`) ↔ `AppNode` của
gateway (bỏ `children`/`version` khi đóng gói, chốt cách biểu diễn **thứ tự con**), `field_kind`/Input
(`Focus`/`Commit`/`Replace`) chưa có trong API SDK (KT-871); app TextField chưa test QEMU (§4).

## 2. App in-tree dùng SDK — `KT-873` (Files/Processes/Editor/Notes)

Nguồn: [`user/uigw/src/elm_desktop.rs`](../../user/uigw/src/elm_desktop.rs) (547 dòng theo `main`,
`DesktopApp` + `DesktopElm` + `Msg`), [`file_prompt.rs`](../../user/uigw/src/file_prompt.rs),
journal [`kt873-sdk-files-editor-20261220.md`](../../agent/JOURNAL/kt873-sdk-files-editor-20261220.md).

- **Terminal giữ ngoài SDK**: 3 node `Window "Terminal"`/`Terminal`/`Label "size"` do
  `DesktopBackend::init` tạo trực tiếp (đường nóng `apply_backend_text_single_target`/`finish_resize`);
  phần còn lại do `DesktopApp` (Elm) sở hữu: `win-files` (`Window "Files"` (action
  `create`/`mkdir`/`up`) → các `ListItem` là **con trực tiếp** + `Label "prompt"` khi nhập +
  `Label "editor"`), `win-procs` (`Window "Processes"` → các `ListItem` `p<idx>`), `win-text`
  (`Window "Text"` → `TextField "note"`), `desktop` root. **Không còn `List "files"` trung gian**
  (cycle5 `b9b7d5d9b`, để khớp `kt831` parent/`kt840` click index).
- **IdBlock**: `ELM_BLOCK_IDS = 1024` id dự trữ cho SDK; ảnh sản phẩm/app-rig dùng
  `with_host_root_from(IdBlock::new(root, extra + 1024), first_child = 5)` và
  `tree.reserve_id_block(1024)`: node SDK cấp từ id thấp trong block (tới 1028), còn **node do
  host/gateway cấp thêm sau boot bắt đầu ở id ≥ 1029** (ví dụ app root — không còn là 10). Riêng
  ảnh compat `app-rig-kt872` (`#[cfg(app_rig_kt872)] set_legacy_ids(true)`) dựng **cây trực tiếp 9
  node**, **không** reserve block, giữ app root = 10 + heap termsrv 64 KiB đủ relaunch; harness
  hard-code id phải biết khác biệt này.
- **Khởi tạo 2 pha** (sửa lỗi tràn stack 7 trang khi render Elm trong `Desktop::init`):
  `DesktopBackend::init` chỉ tạo 3 node Terminal; `ensure_elm` dựng Elm + render đầu; `rt_main` gọi
  `d.boot_elm()` **sau khi** `Desktop::init` trả về (`user/programs/termsrv_qemu/main.rs`).
- **`apply_ops`**: `Remove` ⇒ `remove_subtree`; `Upsert` ⇒ `add_node_with_id` (mới) /
  `update_node` (chỉ khi field/children khác — refresh cùng dữ liệu = 0 `seq`); pass 3
  `on_tree_upsert` cho mirror version; lỗi render ⇒ fail-closed.
- **Files**: `DesktopFs` (`list_dir_into`/`create_file`/`mkdir_path`/`rename_path`) +
  `ServiceDesktopFs` trên `FilesService` (stat/write/mkdir/rename/sync_all). `path_of` hỗ trợ đường
  dẫn tương đối lồng nhau (≥2 đoạn; chặn `.`/`..`/`audit.log`; tên ≤ `NAME_MAX`). Thư mục hiện tại
  bắt đầu `/`; node `ListItem` có action `open/select/delete/save/rename`, **`Window "Files"`** có
  `create/mkdir/up` (`files_list_id()` trả Window Files). `select` chỉ đánh dấu chọn; `open` trên
  thư mục điều hướng; `open` tệp đọc preview thật, và `Invoke open` lặp lại tệp đã mở vẫn phát
  `Upsert` (chạm version/seq — `KT-896` trả `DEBT-16`); `rename`/`create`/`mkdir` đi gateway Local (`send_local_write`: lease →
  policy → backend → audit). Prompt nhập tên (Elm state `Prompt`, Label `prompt` động): `Alt+N` tạo
  tệp, `Alt+M` tạo thư mục, `Alt+W` đổi tên, `Alt+U` lên thư mục cha; ASCII/Backspace/Enter/Esc;
  Enter gửi action Local, fail-closed, audit.
- **Editor**: `EDITOR_MAX` 512 → **4096** (hằng `[TK]`, `user/uigw/src/editor.rs`), buffer tái dùng,
  mở theo đường dẫn tương đối lồng nhau; metadata `EditorMeta{open,path,status}` phản chiếu vào
  `Label "editor"` (`closed` / `<path>: <status>`); mọi op mở/lưu/đóng đi `Msg::Editor` qua SDK;
  lưu là `Action::Invoke.save` qua gateway/audit (không bypass). `KT-873` sửa heap dao động bằng
  cập nhật **tại chỗ** Label (`set_editor_meta`: `TreeStore::update_node(id)` + `on_tree_upsert`,
  fallback dispatch) + `editor_meta_matches` để gõ chữ cùng status không dispatch ⇒ `editor.sh`
  **15/15**, 10 chu kỳ mở/sửa/lưu `heap 36104/65536 -> 36104/65536` (log
  `logs/kt873-editor-final2.out`), `ok 2 ready heap=20192/65536`. **IME Editor (cycle5
  `028cc157e`)**: preedit/commit dùng `editor_backspace_quiet`/`editor_insert_bytes_quiet`, metadata
  Label đồng bộ **sau** marker `ime:` (`sync_editor_meta_now`) ⇒ marker preedit/commit giữ
  `dseq=0`/`daudit=0`.
- **Processes**: `refresh_processes` chuyển sang Elm (`Msg::Processes`); nhãn thực tế
  `pid=<pid> state=<tên>` (`format_proc_label`; `KT-895` trả `DEBT-1`), cùng bảng tên với shell
  `ps`; `format_proc_label_named` là bí danh tương thích. Bảng tên state 0..10: xem
  [`kt884-processes-that-20261219.md`](../../agent/JOURNAL/kt884-processes-that-20261219.md) §3.
- **Notes**: nằm trong cây `Text`/`TextField "note"` trên SDK (KT-873); giá trị commit qua gateway.

Bằng chứng host KT-873: `uigw-guest` lib **43 passed** + integration (11, 7, 4, 2, 5); SDK 15+3
(log `logs/host-uigw-tests.log`, `logs/host-ui-elm-tests.log`). QEMU nhánh KT-873: `editor.sh`
**15/15**, `desktop.sh` **21/21** (ảnh `product-desktop,app-rig`, LTO). Merge cycle5 (lead đo,
commit `028cc157e`): `kt872-sample-app.sh` **35/35** + `--fault` **31/31**, `kt880-ime.sh`
**21/21**, `kt845` **5/5**, `kt846a` **6/6**, `kt840` **15/15**; T2 pass3 **118/118** (gồm
`editor.sh` 15/15, `desktop.sh` 21/21, `desktop-sync` 16/16), nightly --core **3/3**, soak **7/7**,
ELF merge **124/160** (`PT_LOAD=116`). **Chưa viết harness QEMU `kt873-*`** (E2E Files qua phím/WS,
Editor ≥4 KiB + IME Editor, Processes, audit-head); số cổng cuối + log trong
[`../releases/v0.1.0.md`](../releases/v0.1.0.md) §8.

## 3. App ngoài process riêng — `KT-872`

Nguồn: [`user/programs/kt872_app.rs`](../../user/programs/kt872_app.rs) (839 dòng theo `main`),
[`user/programs/termsrv_qemu/app_bridge.rs`](../../user/programs/termsrv_qemu/app_bridge.rs) (485 dòng),
[`kernel/vifast-kbin-riscv64/build_kt872.rs`](../../kernel/vifast-kbin-riscv64/build_kt872.rs),
journal [`kt872-sample-app-20261220.md`](../../agent/JOURNAL/kt872-sample-app-20261220.md),
[`kt870-gateway-subtree-20261220.md`](../../agent/JOURNAL/kt870-gateway-subtree-20261220.md).

- **Feature ảnh**: `app-rig-kt872 = ["app-rig"]`, `app-rig-kt872-fault = ["app-rig-kt872"]`. Ảnh
  thường không đổi byte. Ảnh `app-rig-kt872*` (`#[cfg(app_rig_kt872)]`) dùng **cây trực tiếp
  compat** (9 node, root app=10, không Elm, không reserve 1024 id) + stub IME ZST + bỏ self-test
  KT-870 để heap termsrv 64 KiB đủ relaunch; ảnh thường/app-rig giữ cây Elm + IME thật.
- **App mẫu**: SDK Elm, manifest `kt872-sample` title `Sample`, 4 node con, `TextField`, action
  `go`/`sleep`, heartbeat 500 ms; `go` ⇒ `Msg::Inc` ⇒ `ActionDone` + `Patch` (Upsert `Count: 1`,
  TextField `ViFastOs 1`); `sleep` ⇒ ngừng heartbeat ⇒ gateway timeout 50 tick gỡ subtree
  (`app_timeout`) ⇒ app `Register` lại kênh mới (instance 2, root 30 ≠ 10).
- **Bridge (`app_bridge.rs`)**: 3 cap bridge slot **49/50/51**; `Frame` **4 KiB**:
  `[0,3072)` request/response, `[3072,4096)` event; op `Register/Patch/Heartbeat/ActionDone/Close`;
  phát 1 event/lượt; teardown 50 tick; `poll_app_bridge()` sau `poll_processes`.
- **Gateway subtree (`KT-870`, `app.rs`)**: `Actor::App(u32)` (tag 3, append-only);
  scope **subtree** 16 node – 4096 B – 30 patch/12 s – pending 8 – dedupe 16; **1 app sống**;
  heartbeat + timeout 50 tick; tự gỡ subtree/focus/preedit/session/pending; cross-subtree và
  Confirm/System bị chặn; audit fail-closed (`REJECT_CODES` +23 mã → 38), không panic;
  `id_count = 2 × max_nodes`.
- **Kernel/hạ tầng**: `proc_app.rs` chọn ELF app, `STACK_PAGES=6` (24 KiB; tràn stack đo tại
  `0x400f_eef8`); `proc_ev.rs` thêm TCB app (pid thật) vào `PS_REPLY` **chỉ** dưới feature
  `app-rig-kt872`; `policy.rs` Agent default thêm `(Button,"go")`, `(Button,"sleep")`; heap app
  `rt_heap_96k` (bump **96 KiB**, `opt-level=z`, LTO).
- **Crash isolation**: app fault ⇒ `fault_ep` báo `code=139`, gateway gỡ subtree, **gateway không
  panic**, shell/WS sống, Processes thấy pid app chuyển state, audit sạch, 0 PANIC.

Bằng chứng đo (nguồn journal KT-872 §2):

| Phép đo | Kết quả | Nguồn (log trong repo) |
|---|---|---|
| Harness thường `kt872-sample-app.sh` | **35/35** | `agent/JOURNAL/kt872-sample-app-20261220/normal.out`, `qemu-normal.log` |
| Harness `--fault` | **31/31** | `.../fault.out`, `qemu-fault.log` |
| `app-rig.sh` (+ `--fault`) | **18/18**, **19/19** | `.../app-rig-exit.out`, `.../app-rig-fault.out` |
| App ELF | `kt872_app.elf`/`kt872_fault.elf` 45.408 B | journal §2 |
| Heap app | bump 96 KiB; đỉnh phiên 2 **17.856/98.304 B**; 64 KiB không đủ 2 phiên; 128 KiB ⇒ termsrv boot `Obj(NotEnoughMemory)` | journal §1, §3 |
| Merge cycle5 (`028cc157e`) | `kt872-sample-app.sh` **35/35** + `--fault` **31/31**; `kt845` **5/5**, `kt846a` **6/6**, `kt840` **15/15**; T2 pass3: `desktop-sync` **16/16** | commit `028cc157e` (lead đo); log T2 cuối xác nhận |
| ELF ảnh `product-desktop,app-rig-kt872` | nhánh KT-872 (trước LTO): **118/160** (377.352 B, sha `7637e7d5…`); **merge cuối: 119/160** (385.544 B, sha `3025c661…`, PT_LOAD=111) | journal §2; [`../releases/v0.1.0.md`](../releases/v0.1.0.md) §8 |

Nợ/lưu ý: app dùng bump 96 KiB (freelist KT-862 phiên 2 chưa điều tra); ảnh `app-rig-kt872*` phải
bỏ self-test KT-870 + dùng stub IME ZST + compat direct tree vì heap termsrv 64 KiB (ảnh gộp
IME+app chưa vừa; compat giữ root=10 và đủ relaunch); app TextField chưa test QEMU (stub IME ⇒
không compose); chưa có red-before trên ảnh base cũ.

## 4. Chạy & kiểm

```bash
cargo test -p vifast-ui-elm --offline
# test app mẫu (QEMU; ảnh feature riêng, ngoài T2):
bash test/boot/kt872-sample-app.sh            # relaunch/timeout — 35/35 (merge cycle5 đo lại 35/35; ngoài T2)
bash test/boot/kt872-sample-app.sh --fault    # crash isolation — 31/31 (merge cycle5: đo lại 31/31)
# app in-tree Files/Editor/Processes/Text:
bash test/boot/editor.sh                       # 15/15 (nhánh KT-873)
bash test/boot/desktop.sh                      # 21/21 (nhánh KT-873; ảnh product-desktop,app-rig, LTO)
bash test/boot/kt880-ime.sh                    # 21/21 (merge cycle5 theo commit 028cc157e)
bash test/boot/kt880b-textfield.sh             # 14/14 (nhánh KT-880b; ngoài T2)
```

Giới hạn chung (heap termsrv 64 KiB, ELF, kernel 2 MiB headroom, freelist, chưa harness KT-873,
`desktop-sync` flake đã lưu log + T2 pass3 16/16): xem [`limits.md`](limits.md). **Không** dùng
`DemoWorkspace`/fixture/host relay cho app sản phẩm.
