# KT-842 — Editor buffer cố định + Clipboard nội bộ trong panel Files (2026-12-18)

Trạng thái: merge `afbf0315` (nhánh `task/kt-842`, commit gốc `fdc0f4de`); **T2 `113/113` `@1fb96a5f`** (bước mới id **114** `QEMU editor buffer + clipboard (KT-842)` 65582 ms).
Task QUEUE: `KT-842` (U4-3, phụ thuộc `KT-840`, `KT-841a`); 0 chạm `kernel/`, 0 chạm `spec/`.

## 1. Thay đổi (10 tệp, +2103/−83)

- `lib/vifast-gateway-core/src/fs.rs`: `DesktopFs` (thực chất trait ở `user/uigw`) — `read_file_into`
  trong gateway-core **0 cấp phát** (buf caller cấp; tệp > buf ⇒ `TooLarge`); `write_file(...,true)`
  (create/truncate+write+sync). `open_existing` chuyển sang slice (bỏ `String::from("/")` — chỗ
  rò **+1 B/lần mở** phát hiện bằng QEMU).
- `user/uigw/src/files_fs.rs`: `DesktopFs::{read_file, write_text}`; `ServiceDesktopFs` gọi
  `FilesService::{read_file_into, write_file, sync_all}`; chặn cứng `audit.log`/`/audit.log` ở
  `list_root` (ẩn), `read_preview`, `delete_root`, `read_file`, `write_text` + lớp ở
  `DesktopBackend::{write_file, handle("save"/"delete")}`.
- `user/uigw/src/lib.rs`: `Editor` (`String::with_capacity(EDITOR_MAX=512)` cấp 1 lần; path
  `[u8;24]`; `Clip` `[u8;CLIP_MAX=256]`); API `editor_open_node/close/insert_bytes/backspace/
  save/copy/paste`, `copy_selected_file`; `DesktopBackend` thêm action `"save"` vào mọi ListItem
  (`&["open","delete","save"]`); action `"save"` của Agent đã nằm sẵn trong
  `Policy::default_destructive()` + `ActorScope::agent_default()` ⇒ `NeedsConfirm`;
  `DesktopBackend::handle("save")` mới ghi FS sau `confirm_approve` (**không sửa Policy**).
- `user/gpusrv/src/render.rs`: `EditorPane<'a>`, `render_desktop`/`render_desktop_static` nhận
  `Option<&EditorPane>` (vẽ Editor trong panel Files: tiêu đề `Edit`, text cuộn tới dòng cuối,
  status `edit <path><* nếu dirty> <trạng thái>`); `hit_test` thêm `editor` (Files chỉ trả
  `UiHit::Panel` khi Editor mở); `UiKey::{Copy,Paste,Save,Edit}`; `ui_key_from_bytes` map
  `[0x13]`→Save, `ESC c/v/e/s`→Copy/Paste/Edit/Save. Test `kt842_*` trong `tests/render.rs`.
- `user/inputsrv/src/term.rs`: `TermIn` thêm trạng thái `alt`; `Alt+chữ` ⇒ `ESC+chữ` (chuẩn
  xterm) cho mọi đường; `Ctrl+S` đã ra `0x13`; `ui_key_from_bytes(b"\x03") == None` ⇒ Ctrl-C
  không bị đổi nghĩa.
- `user/programs/termsrv_qemu.rs`: `Alt+E` mở tệp đang chọn vào Editor (`Enter` vẫn là
  delete-confirm mà harness cũ kiểm); Editor mode nuốt phím (không lọt shell/không Ctrl-C);
  `Esc` đóng; marker `# [UIGW] editor op=… heap=…`; modal Confirm vẫn ưu tiên.
- `test/boot/editor.sh` (mới, 391 dòng, 15 TAP, biến `KT842_*`, `qemu_guard.sh`).

## 2. Đỏ-trước (D2-05)

- Host: `cargo test --manifest-path user/Cargo.toml -p vifast-uigw-guest --offline
  kt842_agent_save_requires_confirm_then_writes` trên mã chưa sửa ⇒
  `test tests::kt842_agent_save_requires_confirm_then_writes ... FAILED`,
  `panicked at uigw/src/lib.rs:885:9: Agent save phải mở pending_confirm, chưa được ghi FS`,
  `test result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; 14 filtered out`.
  (b)/(c)/(d) `audit.log` mọi đường, chặn 512 B/UTF-8, 10 chu kỳ mở/lưu đỏ-bằng-compile trên mã
  cũ (trait/API mới chưa có), sau đó xanh.
- QEMU trên ảnh build từ commit nền `e4dc7e6b`: **10/15 đỏ** (`not ok 3 Alt+E mở hello.txt vào
  Editor`, `not ok 4 gõ ký tự + Ctrl+S lưu…`, `not ok 11 10 lần mở/sửa/lưu: heap ? -> ?`,
  `not ok 13 đĩa /hello.txt sau tắt QEMU phải = nội dung mới (got=14 B)`;
  `# editor.sh: 10/15 ca đỏ — log: /tmp/kt842-editor/red`).

## 3. Xanh

- Host: `vifast-uigw-guest` 21/21; `vifast-inputsrv` 16/16 (`--cfg rt_alloc`);
  `vifast-gpusrv` render 19/19 + term 26/26 + gpu 17/17; `vifast-gateway-core` 47 ca qua 8
  binary (10+14+5+3+4+3+8); `cargo fmt --check` sạch; clippy `-D warnings`: gateway-core,
  uigw, inputsrv xanh; gpusrv all-targets còn 1 cảnh báo `byte_char_slices` **có sẵn** ở
  `tests/term.rs:119` (không do KT-842; `--test render` sạch).
- QEMU: `KT842_SKIP_BUILD=1 bash test/boot/editor.sh` ⇒ **15/15 xanh**:
  `Alt+E` mở `hello.txt`; gõ + `Ctrl+S` (len=22, `status=saved`); `Alt+C` copy buffer (len=22);
  `Alt+V` pasted (len=44); `Ctrl+S` (len=44); `Esc` đóng; `Alt+C` khi Browse copy tên tệp
  (`hello.txt`, len=9); mở lại + dán tên + lưu (len=53); 10 chu kỳ mở/sửa/lưu:
  `heap 19784/65536 -> 19784/65536` (**+0 B**); đĩa `/hello.txt` sau tắt QEMU = `S1S1+hello.txt`;
  `/notes.txt` không bị đụng; không PANIC.
- Hồi quy trên worktree: `desktop.sh` 15/15, `desktop-mouse.sh` 15/15, `desktop-sync.sh` 16/16
  (check 15 heap `50814/65536`, ready `16512/65536`), `shell-ctrlc.sh` 6/6,
  `desktop-delete-persist.sh` 18/18.
- Lead trên main sau merge: `./bin/vifast check` rc=0 (`180406 ms`); `editor.sh` bước T2 mới id
  **114** (`target-task/kt842` riêng); **T2 `113/113` `@1fb96a5f`** (bước mới id **114** `QEMU editor buffer + clipboard (KT-842)` 65582 ms).

## 4. Heap (QEMU, số nguyên văn)

| Kịch bản | ready | steady/cuối |
|---|---|---|
| `editor.sh` (1 tệp, sau sửa + warm-up lease) | `15552/65536` | `19784/65536`; 10 chu kỳ mở/lưu `19784 → 19784` (**+0 B**) |
| `desktop-sync.sh` (3 tệp, 20 chu kỳ) | `16512/65536` | `50814/65536` (seq=32) |
| `desktop.sh`/`delete-persist` boot1 | `15552/65536` | — |

- Không thêm node cây (vẫn 8 nút); ready `desktop-sync` tăng `15776→16512` (+736 B: buffer
  Editor/Clipboard + action `save`), steady **giữ 50814** như KT-840, đều < `57344/65536`.
- `MAX_INIT_PAGES`: 0 sửa kernel ⇒ không đổi **96**; serial không log số trang init ⇒ không đo.
- Đã sửa rò **+1 B mỗi lần mở** từ `open_existing` (`parent_of` cấp `String("/")`) ⇒ 10 chu kỳ
  đúng 0 B.

## 5. Phím tắt

`Alt+E` mở Editor · `Alt+C` copy (Editor: toàn buffer cắt biên UTF-8 ≤256 B; Browse: tên tệp đang
chọn) · `Alt+V` dán · `Ctrl+S`/`Alt+S` lưu · `Esc` đóng. Không dùng nút chuột mới; `Ctrl+C`
(0x03) không map thành UiKey, khi Editor mở bị nuốt (không tới shell).

## 6. Giới hạn / nợ

- Editor **append ở cuối buffer** + backspace; chưa di chuyển con trỏ/selection dải; copy ở
  Editor là toàn buffer, ở Browse là **tên tệp**.
- Tệp > 512 B bị từ chối mở (`status=too large`) thay vì cắt ngầm; UTF-8 hỏng bị từ chối.
- **Local lưu trực tiếp vào FS khi giữ lease** (0 cấp phát) nên **không tạo audit entry** gateway;
  Agent `save` vẫn qua Policy → `pending_confirm` → Local duyệt → audit. Preview node trong cây
  không được refresh sau Local save (panel Browse có thể hiện preview cũ tới lần mở kế tiếp) —
  `KT-843` (DM-06) sẽ bù refresh.
- `Alt+chữ` giờ sinh `ESC+chữ` cho mọi đường `TermIn`; không harness cũ nào dùng Alt.
- Bước QEMU `editor.sh` vào T2 id 114; `target-task/kt842` riêng để không đua ảnh.
- **Ngoài lề (phát hiện khi làm demo web)**: `vifast-uigw hub --desktop-relay` chỉ khớp đúng `/ws`
  nên Web UI (`/ws?role=local`) bị đóng `1006`; đã vá `path_only` + unit test `ws_bo_qua_query_role`
  ở `a3238a03` (đưa vào T2 sau merge, cùng main `1fb96a5f`).
