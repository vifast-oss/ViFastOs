<!-- conversation_id: 7cb1b5b0-fdf0-4650-89b9-131d71f903a1 | duration: 130.759376s | usage: {"input_tokens": 17211, "output_tokens": 25397, "thinking_tokens": 18065, "cache_read_tokens": 0, "total_tokens": 42608} -->

Dưới đây là phân tích kỹ thuật và kế hoạch triển khai chi tiết cho **KT-835** (thay panel Files fixture bằng Files thật trên `fs_qemu`/`fs.vidl` trong `product-desktop`), dựa trên toàn bộ ngữ cảnh đã cung cấp.

> **Lưu ý kiểm chứng đầu phiên thực thi**: Do đang ở chế độ chỉ lập kế hoạch (không đọc thêm tệp), một số chi tiết nội bộ chưa có trong bản tóm tắt — gồm: cách `FilesService::read_file` xử lý kích thước tối đa, thứ tự gọi `Policy::record_audit` so với `backend.handle` trong `Gateway::dispatch`, cách renderer native duyệt `files_win`, nguồn đĩa của `desktop.sh`/`desktop-sync.sh`, cấu trúc `WATCH` trong `build_desktop.rs`, và số ID trống tiếp theo của T2 — được đánh dấu rõ là **`[Kiểm tra đầu B1/B2]`** để xác minh trước khi sửa.

---

## 1. Kiến trúc nối Files thật (`DesktopBackend` ↔ `FilesService<GuestFs>`)

### 1.1. Tách lớp phụ thuộc (giữ `user/uigw` thuần `no_std + alloc`, giữ nguyên host test)

`user/uigw` hiện chỉ phụ thuộc `vifast-ui-proto` và `vifast-gateway-core` (không kéo `vifast-idl`/`vifast-rt`). Bản thân `vifast-gateway-core::fs` đã định nghĩa `trait FsVidl` và `FilesService<B: FsVidl>`.

- **Thiết kế đề xuất**: tạo module mới `user/uigw/src/files_fs.rs`:
  1. **Trait `DesktopFs`** (trong `user/uigw/src/files_fs.rs`): chỉ chứa 3–4 thao tác tối thiểu mà UI cần (không lộ kiểu của `vifast-idl` hay `vifast-rt`):
     - `fn list_root(&mut self, out: &mut Vec<RootFileEntry>) -> Result<(), FsError>`
     - `fn read_preview(&mut self, name: &str, out: &mut Vec<u8>, max_bytes: usize) -> Result<(), FsError>`
     - `fn remove_file(&mut self, name: &str) -> Result<(), FsError>`
     - *(tuỳ chọn)* `fn sync_all(&mut self) -> Result<(), FsError>` (hoặc gọi `sync` ngay bên trong `remove_file`).
  2. **Kiểu triển khai `ServiceDesktopFs<F: FsVidl>`** (trong `user/uigw/src/files_fs.rs`): bọc `FilesService<F>` (hoặc `F` trực tiếp đối với `read_preview` nếu `FilesService::read_file` đọc hết file không giới hạn — xem mục 5 về heap `64 KiB`).
  3. **Kiểu `DesktopBackend`** (trong `user/uigw/src/lib.rs`):
     - Thêm trường `files: Option<Box<dyn DesktopFs>>` và `preview_node: Option<NodeId>` (hoặc cập nhật node hiển thị preview tùy layout renderer).
     - Khi `files.is_none()` (mặc định trong `DesktopBackend::new()`): `init()` tạo fixture `hello.txt`/`notes.txt` y như cũ ⇒ **100% host unit tests hiện tại chạy không đổi**.
     - Khi `GuestDesktop::attach_files(&mut self, fs: Box<dyn DesktopFs>) -> Result<(), FsError>` được gọi (chỉ trên `product-desktop` lúc boot): gắn `backend.files = Some(fs)` và chạy đồng bộ cây ban đầu `sync_files_from_fs` trực tiếp trên `TreeStore` (thay thế các node fixture).

- **Lý do chọn `trait DesktopFs` + `Box<dyn DesktopFs>` thay vì generic `DesktopBackend<F>`**:
  - Không làm vỡ kiểu `pub gw: Gateway<DesktopBackend>` mà `termsrv_qemu.rs` và toàn bộ host tests đang dùng.
  - Dễ viết `MockDesktopFs` / `MockFs` trong unit tests của `user/uigw` mà không phải mock đủ 10 method `fs.vidl` nếu test UI.
  - Chỉ tốn 1 `Box` duy nhất lúc khởi tạo.

### 1.2. Chia sẻ `GuestFs` giữa `FssrvAuditStore` (KT-742) và Files (`DesktopBackend`)

`termsrv` chỉ có **1 FS endpoint cap (ô 31)**, **1 Frame 4 KiB (ô 32)** map cố định tại VA `0x6070_0000`, và chạy đơn luồng trong vòng lặp sự kiện.

- **Thiết kế đề xuất — `SharedFs<F>` bọc `Rc<RefCell<F>>`**:
  - Tạo wrapper nhỏ trong `user/uigw/src/files_fs.rs` (hoặc `audit_fs.rs`/`termsrv_audit.rs`, dùng `alloc::rc::Rc` và `core::cell::RefCell`, tuân thủ `no_std + alloc` và `#![forbid(unsafe_code)]`):
    ```rust
    pub struct SharedFs<F>(pub Rc<RefCell<F>>);
    ```
  - Triển khai `FsVidl` cho `SharedFs<F>` (với `F: FsVidl`): mỗi method dùng **`self.0.try_borrow_mut()`** (trả lỗi `FsError::Io` / mã bận thay vì `borrow_mut()` để **tuyệt đối không bao giờ panic** nếu có bất kỳ đường gọi tái nhập nào).
  - Trong `user/programs/termsrv_audit.rs`:
    1. Map Frame ô 32 vào `0x6070_0000` **đúng 1 lần duy nhất** khi khởi tạo `GuestFs`.
    2. Bọc vào `let shared_fs = SharedFs(Rc::new(RefCell::new(guest_fs)));`.
    3. Truyền `shared_fs.clone()` vào `FssrvAuditStore::open(...)` (audit sink) và truyền `Box::new(ServiceDesktopFs::new(shared_fs))` vào `desktop.attach_files(...)`.
  - **Chi phí heap & an toàn**:
    - Đúng **1 lần cấp phát `RcBox`** lúc boot (~24–32 byte), **0 heap allocation/record** trong suốt quá trình chạy.
    - Mỗi lệnh `FsVidl` (`open`, `read`, `readdir`, `unlink`, `close`, `sync`) nhả `RefMut` ngay khi `Call(31)` trả về.
    - **`[Kiểm tra đầu B1/B2]`**: kiểm tra xem `FssrvAuditStore` giữ 1 FD `/audit.log` mở xuyên suốt hay đóng mở theo từng lần ghi, và giới hạn số FD đồng thời của `fs_qemu`; đảm bảo mọi nhánh lỗi trong `read_preview` / `list_root` luôn gọi `close(fd)` để không rò rỉ FD làm kẹt `FssrvAuditStore`.

### 1.3. Chu kỳ gọi `list_dir`, cập nhật `NodeId` ổn định & `selected_file`

1. **Thời điểm gọi `list_dir("/")`**:
   - **Lần đầu lúc boot**: ngay trong `GuestDesktop::attach_files(...)` (sau khi `termsrv_audit::attach` cài audit sink xong).
   - **Sau khi `delete` thành công**: thực hiện `unlink` + `sync` thật trên FS trước; thành công mới cập nhật `TreeStore` (xóa node khỏi cây, hoặc gọi `sync_files_from_fs` để phản ánh trạng thái đĩa thật).
   - **Tuỳ chọn `Invoke { node: files_win, name: "refresh" }`**: cho phép Agent/Web hoặc phím nóng làm mới danh sách nếu có thay đổi từ phía ngoài.
   - **Không** poll `list_dir` trong `tick()` để tránh nghẽn IPC `Call(31)` mỗi khung hình.

2. **Đồng bộ `TreeStore` giữ `NodeId` ổn định (Diff theo tên tệp)**:
   - Duyệt kết quả `list_root`, **sắp xếp xác định (deterministic)** theo tên ASCII tăng dần (`sort_unstable_by`), giữ `file_index` ổn định qua các lần mở/reboot.
   - Thay vì xóa hết con của `files_win` rồi tạo lại mỗi lần sync:
     - Ghi nhận `prev_selected_name` của `selected_file` (nếu có).
     - Các node con hiện có không còn trong danh sách đĩa ⇒ `tree.remove_subtree(node)`.
     - Các mục đã có tên khớp ⇒ **giữ nguyên `NodeId`** (không tạo lại, tránh làm stale `NodeId` mà Agent/Web vừa đọc).
     - Các mục mới ⇒ thêm `ListItem` mới với actions `["open", "delete"]` (nếu là thư mục có thể giữ nhãn phân biệt như `<dir>` hoặc chỉ `["open"]` nếu chưa hỗ trợ `rmdir`).
     - Phục hồi `selected_file`: nếu `prev_selected_name` vẫn còn ⇒ giữ nguyên `NodeId` đó; nếu vừa bị xóa ⇒ chọn mục đầu tiên còn lại (hoặc `None` nếu thư mục trống — **cấm** crash hay sinh lại fixture giả khi `file_count() == 0`).

3. **Cập nhật Preview khi `open` / `select`**:
   - **`[Kiểm tra đầu B1]`**: kiểm tra xem `GuestDesktop::file_count()` / `find_file_index()` / `file_index()` và renderer native duyệt toàn bộ con của `files_win` hay lọc theo loại node (`ListItem` vs `Text`).
   - Nguyên tắc bắt buộc: đặt `preview_node` sao cho **không làm sai `file_count()`** (nếu `file_count()` đếm mọi con của `files_win`, phải đặt `preview_node` bên ngoài `files_win` — ví dụ node con riêng của `root` hoặc sửa helper `file_items()` chỉ đếm các node `ListItem` có action `"open"`).
   - Khi `Invoke { node, name: "open" | "select" }`:
     - Đặt `selected_file = Some(node)`.
     - Đọc tối đa `PREVIEW_MAX` byte (ví dụ `256` B — đủ hiển thị preview trên GUI và nhỏ gọn cho heap `64 KiB`), làm sạch ký tự điều khiển không in được (thay bằng `.` hoặc khoảng trắng, giữ UTF-8 lossy) và ghi vào `preview_node`.
     - Nếu file rỗng ⇒ ghi `"<empty>"`; nếu là thư mục ⇒ `"<dir>"`; nếu lỗi đọc ⇒ ghi thông báo lỗi ngắn và giữ cây ổn định.

### 1.4. Xử lý `/audit.log`

- **Khuyến nghị: Ẩn khỏi panel Files + Chặn xóa bảo vệ 2 lớp** (lọc ở `DesktopBackend` / `files_fs.rs`, **không** lọc trong `fs_qemu` hay `FilesService`, **không** nới `MAX_PATH_BYTES`):
  1. **Lớp lọc hiển thị**: trong `list_root`, bỏ qua các entry có tên `"."`, `".."`, và `"audit.log"` (so sánh byte slice `name.as_bytes() == b"audit.log"`). Lý do: `FssrvAuditStore` đang ghi mở `/audit.log`; nếu hiện lên panel Files, các script test cũ/mới (hoặc thao tác chọn file đầu để xóa) sẽ thấy danh sách nhiễm file hệ thống và có nguy cơ đụng file log.
  2. **Lớp bảo vệ thao tác**: trong `remove_file` / `DesktopBackend::handle(delete)`, từ chối ngay nếu tên mục là `"audit.log"` (hoặc `"/"`, `"."`, `".."`) với `Err(...)` rõ ràng.
  3. **Ràng buộc `MAX_PATH_BYTES = 24`**: dựng path `"/<name>"` trên mảng stack `[u8; 24]`. Tên tệp > 23 byte ở `/` khi hiển thị có thể bỏ qua hoặc từ chối mở/xóa với `FsError::NameTooLong` (không cắt cụt âm thầm gây mở nhầm tệp).

---

## 2. Phạm vi tối thiểu đủ giá trị & Kế hoạch từng bước (≤ 3 giờ)

### Phạm vi chốt cho KT-835
- **Làm**: liệt kê `/` lúc boot (ẩn `audit.log`), `open`/`select` đọc nội dung thật vào preview (giới hạn byte), `delete` qua Policy → Confirm → `unlink` + `sync` thật → cập nhật cây UI, bền qua reboot trên cùng đĩa.
- **Không làm trong KT-835**: `create` / `write` / `rename` / `mkdir` UI mới (đòi hỏi text input modal mới và tăng rủi ro vượt 3h + tràn heap/init pages; dữ liệu kiểm thử được seed từ host bằng `fsutil`).

### Chia gói công việc B1 → B4

#### **B1 — Abstraction & Logic Files trong `user/uigw` + Host Unit Tests (~45 phút)**
- **Kiểm tra trước khi sửa (`[Kiểm tra đầu B1]`)**:
  - Xem `lib/vifast-gateway-core/src/fs.rs` (`FilesService::read_file` đọc hết file hay giới hạn kích thước? `remove` có tự gọi `sync` chưa?), `user/uigw/src/lib.rs` (`DesktopBackend`, `GuestDesktop::file_count`, `select_file_node`, `delete_file_node`), `lib/vifast-gateway-core/src/gateway.rs` (thứ tự `Policy` + `record_audit` + `backend.handle`).
- **Tạo `user/uigw/src/files_fs.rs` `[NEW]`**:
  - Header `SPDX-License-Identifier`, giữ `< 1500` dòng (R1).
  - `SharedFs<F>` (bọc `Rc<RefCell<F>>`, dùng `try_borrow_mut()`).
  - `trait DesktopFs` + `ServiceDesktopFs<F: FsVidl>`:
    - `list_root`: `readdir("/")`, lọc `.` / `..` / `audit.log`, sort theo tên.
    - `read_preview`: dựng path `"/<name>"` (≤ 24 B), `open(O_RDONLY)` → `read` **đúng 1 lần tối đa `PREVIEW_MAX` (256 B)** → luôn `close(fd)` bất kể thành công hay lỗi. *(Dùng `open/read/close` qua `FsVidl` thay vì `FilesService::read_file` nếu `read_file` đọc toàn bộ file vào `Vec` không giới hạn, tránh OOM heap 64 KiB khi gặp file > vài KB).*
    - `remove_file`: chặn `"audit.log"`, gọi `FilesService::remove` (hoặc `unlink`), sau đó gọi `fs.sync(0)` để đảm bảo `fs_qemu` flush block xuống đĩa.
  - Viết host unit tests trong `files_fs.rs` dùng `MockFs`: list lọc `audit.log`, `open` đọc preview thật (kể cả cắt ngắn 256 B), `delete` xóa thật, chặn xóa `audit.log`, `FsError` không làm mất node khỏi tree, đóng FD khi `read` lỗi, `try_borrow_mut` trả lỗi sạch không panic.
- **Sửa `user/uigw/src/lib.rs` `[MODIFY]`**:
  - Khai báo `mod files_fs;` (chuẩn Rust, không dùng `#[path]`).
  - Bổ sung `files: Option<Box<dyn DesktopFs>>`, `preview_node: Option<NodeId>` vào `DesktopBackend`.
  - Bổ sung `GuestDesktop::attach_files(&mut self, fs: Box<dyn DesktopFs>) -> Result<(), FsError>` (cập nhật `TreeStore` trực tiếp bằng `sync_files_into_tree`, đặt `selected_file` về mục đầu nếu có).
  - Cập nhật `DesktopBackend::handle`: `open|select` đọc preview khi `files.is_some()`; `delete|remove` gọi `files.remove_file` **trước**, chỉ xóa node và cập nhật `selected_file`/preview khi FS trả `Ok` (nếu trả `NotFound` thì sync lại tree).

#### **B2 — Nối `termsrv` trên `product-desktop` & kiểm tra tương thích script cũ (~45 phút)**
- **Kiểm tra trước khi sửa (`[Kiểm tra đầu B2]`)**:
  - Xem `user/programs/termsrv_audit.rs`, `user/programs/termsrv_qemu.rs`, renderer native (nơi vẽ cửa sổ Files), `build_desktop.rs` (xem `WATCH` có cần thêm `user/uigw/src/files_fs.rs` không), và xem `test/boot/desktop.sh`, `test/boot/desktop-sync.sh` lấy đĩa từ đâu.
- **Sửa `user/programs/termsrv_audit.rs` `[MODIFY]`**:
  - Tách bước map frame ô 32 vào `0x6070_0000` chạy đúng 1 lần; tạo `SharedFs(Rc::new(RefCell::new(guest_fs)))`.
  - Giữ nguyên logic fail-soft của KT-742: nếu thiếu cap 31/32 hoặc lỗi map ⇒ không gắn audit lẫn files (giữ fail-soft sạch).
  - Gắn đồng thời `FssrvAuditStore` vào `desktop.gw` và `ServiceDesktopFs` vào `desktop.attach_files(...)`.
- **Sửa `user/programs/termsrv_qemu.rs` `[MODIFY]`**:
  - Cập nhật lời gọi `termsrv_audit::attach(&mut desktop)` (truyền `GuestDesktop` thay vì chỉ `&mut desktop.gw`, hoặc tách `attach_files` gọn ngay cạnh `attach`).
  - Kiểm tra/bổ sung hiển thị dòng preview ngắn từ `preview_node` (hoặc `selected_file` value) trên renderer native mà **không** cấp phát `Vec`/`String` mỗi frame vẽ.
- **Sửa `build_desktop.rs` `[MODIFY]` (nếu `WATCH` liệt kê từng tệp)**:
  - Thêm `user/uigw/src/files_fs.rs` vào danh sách `WATCH` của `build_desktop.rs` (tránh đẩy `build.rs` vượt 1500 dòng R1).
- **Kiểm tra ngay**: build `product-desktop`, chạy `audit-persist.sh`, `desktop.sh`, `desktop-sync.sh` để bắt sớm mọi vấn đề về `Call(31)`, heap `64 KiB`, `MAX_INIT_PAGES=96`, hoặc rỗng đĩa fixture cũ.
  - *Lưu ý về `desktop.sh`/`desktop-sync.sh`*: Nếu 2 script này hiện boot với ảnh đĩa trắng (không có tệp nào trên `/`) và bài test cũ giả định có sẵn file trong panel Files fixture để bấm Confirm Delete, thì cần **seed tệp thật lên đĩa của script** (ví dụ `hello.txt`, `notes.txt` bằng `fsutil`) chứ **không** giữ fixture giả trong RAM trên guest và **không** hạ assertions/accept().

#### **B3 — Vế đỏ-trước (K7) & Harness `test/boot/files-fs.sh` (~45 phút)**
- **Kiểm chứng vế đỏ-trước (K7)**:
  - Trên ảnh build từ commit xanh KT-742 (`9d40191e`), chạy kịch bản `files-fs` (seed `/alpha.txt` & `/beta.txt` lên đĩa, boot QEMU, thực hiện delete trên UI): xác nhận code cũ chỉ hiển thị fixture `hello.txt`/`notes.txt`, không thấy nội dung thật của `alpha.txt`, và `fsutil` trên host sau tắt máy thấy `/beta.txt` vẫn nguyên vẹn trên đĩa.
- **Tạo `test/boot/files-fs.sh` `[NEW]`**: chi tiết ở Mục 4 bên dưới.

#### **B4 — Nối T2, Kiểm định toàn phần & Chốt bằng chứng (~45 phút)**
- Tìm ID trống trong gate runner (`[Kiểm tra đầu B4]`: quét các ID hiện có trong `bin/vifast` / `tools/`), gắn `test/boot/files-fs.sh` vào T2 (`--fast`).
- Chạy đầy đủ:
  - `cargo test` cho `user/uigw` và `lib/vifast-gateway-core`
  - `./bin/vifast check` (fmt + clippy 3 workspace + R1..R5 + SPDX + `check-wake-paths`)
  - `test/boot/files-fs.sh`, `test/boot/audit-persist.sh`, `test/boot/desktop.sh`, `test/boot/desktop-sync.sh`
  - `./bin/vifast gate --fast` (bắt buộc vì chạm tích hợp user/gateway/termsrv của `product-desktop`).
- Kiểm tra heap cuối trong log và kích thước init pages (`≤ 96`).

---

## 3. Hành vi Confirm / Policy / Audit (bảo toàn `audit-persist.sh` & `desktop-sync.sh`)

Để không làm vỡ chuỗi `seq = 1, 2 → reboot → 3` của `audit-persist.sh` và kịch bản Confirm của `desktop-sync.sh`:

1. **Giữ nguyên tên Action**:
   - Chọn/mở tệp: `"open"` / `"select"`.
   - Xóa tệp: `"delete"` / `"remove"`.
   - Không đổi sang tên action mới ở `Policy` để Web, Agent, Native GUI và `Policy` khớp nhau 100%.

2. **Khởi tạo & Đồng bộ cây (`attach_files` / `sync_files`) không đi qua `Gateway::dispatch`**:
   - Quét `/` lúc boot chạy qua thao tác trực tiếp trên `DesktopBackend` & `TreeStore` (tương đương `AppBackend::init`).
   - **Tuyệt đối không** gọi `Policy::record_audit` khi liệt kê `/` hay khi đọc preview lúc boot ⇒ Boot 1 và Boot 2 không phát sinh thêm bất kỳ bản ghi audit nào!

3. **Không tự gọi audit từ `DesktopBackend`**:
   - Toàn bộ việc ghi audit vẫn do `Policy` của `Gateway` điều phối.
   - `Actor::Remote` / Agent gửi `delete` ⇒ `Gateway`/`Policy` chặn và trả `NeedsConfirmation`, ghi audit theo đúng cơ chế hiện có, **chưa gọi `DesktopBackend::handle`** (nên tệp thật trên đĩa vẫn còn nguyên).
   - Chỉ khi `Actor::Local` duyệt Confirm (hoặc `Actor::Local` gửi trực tiếp), `Gateway` mới cho chạy `DesktopBackend::handle` để `unlink` + `sync` tệp thật.
   - Khi `open`/`select` chỉ đọc preview: không thêm event audit mới vào `Policy`, giữ y nguyên hành vi `Tab` / `open` ở boot 2 ⇒ `seq` trong `audit-persist.sh` giữ nguyên `1, 2 → 3`.

4. **Trường hợp `delete` lỗi ở tầng FS**:
   - Nếu `Gateway::dispatch` gọi `Policy::record_audit` **sau** `backend.handle` (khi trả `Ok`), việc `remove_file` trả `Err` (ví dụ chặn xóa `audit.log`) sẽ không ghi nhầm audit "đã xóa thành công". *(Nếu `Gateway` hiện ghi audit trước `backend.handle`, cần lưu ý điều này khi đọc `gateway.rs` ở B1 nhưng không làm thay đổi thứ tự `seq` của ca thành công).*

---

## 4. Thiết kế Harness `test/boot/files-fs.sh` & Tích hợp T2

### 4.1. Luồng chạy 2 boot cùng đĩa (14 điểm kiểm TAP, 0 `PANIC`, host ground-truth `fsutil`)

1. **Chuẩn bị đĩa (Host)**:
   - Tạo ảnh đĩa làm việc riêng trong thư mục tạm của bài test (không đụng đĩa test khác).
   - Dùng `fsutil` nạp sẵn 2 tệp thật:
     - `/alpha.txt` ← `"real-alpha-content-42"`
     - `/beta.txt` ← `"real-beta-delete-99"`
   - Xác minh bằng `fsutil` trước khi boot 1 rằng cả 2 tệp đã nằm trên đĩa.

2. **Boot 1 (`product-desktop` với relay Web/Agent, lưu PID riêng để cleanup, tuyệt đối không `pkill -f qemu-system`)**:
   - **TAP 1**: Boot hoàn tất, 0 `PANIC`, relay kết nối ổn định.
   - **TAP 2**: Snapshot cây UI từ Agent/Web chứa `alpha.txt` và `beta.txt`; xác nhận **không** có fixture `hello.txt`/`notes.txt` và **không** lộ `audit.log`.
   - **TAP 3**: Gửi `Invoke open` lên `alpha.txt` (hoặc phím chọn trên native) → snapshot/preview chứa chuỗi thật `"real-alpha-content-42"`.
   - **TAP 4**: Agent/Remote gửi `Invoke delete` lên `beta.txt` → nhận `NeedsConfirmation`; danh sách Files vẫn còn `beta.txt`.
   - **TAP 5**: Gửi phím Confirm từ Local trên QEMU console → xác nhận `delete` hoàn tất, `beta.txt` biến mất khỏi cây UI trên cả native lẫn snapshot gửi lại Web/Agent.
   - **TAP 6**: Kiểm tra heap cuối Boot 1 không vượt `65536` và không có lỗi FS/Borrow.
   - Tắt QEMU Boot 1 sạch sẽ.

3. **Kiểm tra Host Ground-Truth giữa 2 boot (bằng `fsutil`, không tin marker guest)**:
   - **TAP 7**: `fsutil get /beta.txt` thất bại / không còn trong `fsutil ls /` ⇒ xác nhận `beta.txt` đã bị xóa thật trên đĩa.
   - **TAP 8**: `fsutil get /alpha.txt` khớp nguyên văn `"real-alpha-content-42"`.
   - **TAP 9**: `fsutil get /audit.log` tồn tại và có kích thước > 0 (ghi nhận audit bền từ Boot 1).

4. **Boot 2 (cùng ảnh đĩa, KHÔNG nạp lại tệp)**:
   - **TAP 10**: Boot lại thành công, 0 `PANIC`.
   - **TAP 11**: Snapshot cây UI Files sau Boot 2 chỉ còn `alpha.txt`, **không** còn `beta.txt` (bền qua reboot), không lộ `audit.log`.
   - **TAP 12**: `open` lại `alpha.txt` trên Boot 2 → preview vẫn đọc được `"real-alpha-content-42"`.
   - **TAP 13**: Kiểm tra bảo vệ cạnh — thử yêu cầu `delete` đường dẫn không tồn tại / thử tiếp tục 1 thao tác Local trên Boot 2 để chắc `GuestFs` chia sẻ không kẹt `RefCell` và `audit.log` tiếp tục ghi nối không lỗi.
   - **TAP 14**: Tắt QEMU Boot 2 sạch sẽ, tổng kết 0 `PANIC` trên toàn bộ log hai boot.

### 4.2. Gắn vào T2
- **`[Kiểm tra đầu B4]`**: kiểm tra bảng đăng ký test trong `bin/vifast` / `tools/` để lấy ID T2 trống tiếp theo (tránh đè ID đã gán cho `audit-persist.sh` hoặc các bài boot khác), sau đó thêm `test/boot/files-fs.sh` vào danh sách chạy của `./bin/vifast gate --fast`.

---

## 5. Rủi ro, Giới hạn & Tiêu chí dừng

| Rủi ro / Giới hạn | Mức độ | Phân tích & Biện pháp phòng ngừa |
|---|---|---|
| **Heap `64 KiB`** (đã dùng `46718/65536` trước KT-742 + vài KB của KT-742) | **Cao** | Giới hạn `PREVIEW_MAX = 256` byte (buffer stack); **không** dùng `FilesService::read_file` nếu hàm này đọc toàn file vào `Vec` không chặn trần (viết đường `open` + `read` 1 chunk + `close` qua `FsVidl`); chỉ giữ preview của **1 tệp đang chọn**; lọc `audit.log` trước khi push `Vec`; dùng đúng 1 `Rc<RefCell<GuestFs>>`. |
| **`MAX_INIT_PAGES = 96`** | **Trung bình** | Không thêm tiến trình/slot (`MAX_PROCS=12`). `GuestFs` & `vifast-idl::fs` đã link sẵn từ KT-742. Nếu monomorphize thêm `FilesService` làm tăng size quá 96 trang: bỏ wrapper `FilesService`, chỉ gọi trực tiếp các method `FsVidl` cần thiết (`open`, `read`, `readdir`, `unlink`, `close`, `sync`) trên `SharedFs<GuestFs>`. |
| **Stack `termsrv` & VA `0x6070_0000`** | **Trung bình** | Không cấp phát mảng `[u8; 4096]` trên stack (tối đa `[u8; 256]` cho preview, `[u8; 24]` cho path). Map ô 32 vào `0x6070_0000` đúng 1 lần; mọi truy cập `GuestFs` đi qua `try_borrow_mut()` để tránh trùng buffer hoặc panic. |
| **Synchronous `Call(31)` lồng trong `poll_keyboard` / Rò rỉ FD** | **Trung bình–Cao** | `fs_qemu` chạy trước `termsrv` nên không deadlock vòng khởi động (đã chứng minh qua audit write+sync ở KT-742). Đảm bảo **mọi nhánh lỗi** trong `read_preview` và `list_root` luôn gọi `close(fd)` để không chiếm mất slot FD của `FssrvAuditStore`. |
| **`MAX_PATH_BYTES = 24` & Flush đĩa** | **Thấp–Trung bình** | Tên file ở `/` tối đa 23 B (`1 + len <= 24`); tên dài hơn bỏ qua/báo `NameTooLong` chứ không cắt cụt. Gọi `sync()` sau `unlink` để chắc dữ liệu xuống đĩa trước khi QEMU tắt. |
| **R1 (≤ 1500 dòng), `WATCH`, `check-wake-paths`** | **Thấp** | Tách logic sang `user/uigw/src/files_fs.rs`; dùng `mod files_fs;` (cấm `#[path]`); thêm vào `build_desktop.rs` nếu `WATCH` liệt kê file rời. |

### Tiêu chí dừng (Stop Criteria)
1. **Dừng và báo `BLOCKED` nếu chạm giới hạn cứng không tự vượt**:
   - Đã tối giản dùng trực tiếp 6 method `FsVidl` (không dùng `FilesService`) mà `termsrv` vẫn vượt `MAX_INIT_PAGES = 96`, hoặc sau khi hạ `PREVIEW_MAX = 128` byte mà heap vẫn vượt `65536` khi chạy `desktop-sync.sh`/`files-fs.sh` *(tuyệt đối không nới ngưỡng)*.
   - `Call(31)` đọc/xóa trong `poll_keyboard` gây deadlock hoặc phá `audit-persist.sh` (hỏng `seq`) mà không cô lập được trong vòng ~45 phút.
2. **Giảm tải tính năng phụ nếu sát ngưỡng thời gian 3 giờ**:
   - Giữ tối thiểu bắt buộc: liệt kê `/` lúc boot + `open` cập nhật `preview_node` + `delete` qua Confirm + bền qua reboot (`files-fs.sh` xanh). Bỏ qua action `refresh` phụ hoặc trình bày preview nhiều dòng phức tạp trên renderer nếu không cần thiết cho bài test giá trị cốt lõi.
