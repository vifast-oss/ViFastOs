# Kế hoạch thực thi: Hệ điều hành cơ bản có giao diện (`D2-373`)

Cập nhật: 2026-12-16 (`D2-373` (trạng thái thực thi §0), gói task `KT-819..KT-831` + nối tiếp `KT-740`/`KT-741`/`KT-742`).
Tài liệu này là **đặc tả thực thi chính thức** cho các agent nhận task qua `./bin/vifast agentctl next --project v2`. Mọi con số kiến trúc/ngân sách dưới đây là `[TK]` (thiết kế), giả thuyết là `[GT]`, ước lượng là `[ƯL]`; tuyệt đối không đưa số đo viết tay không có nguồn máy (`AGENTS.md` §1, §4.9).

## 0. Trạng thái thực thi (cập nhật liên tục)

- **2026-12-15 — U1 ĐÓNG**: `KT-820..KT-824` DONE (Web Desktop đĩa bền `./bin/vifast ui os --disk os.img`, e2e 2 boot cùng đĩa 18/18; `check` PASS; **T2 #90 PASS `@aada5e10`**, **nightly #21 PASS 3/3**, **soak 7/7 `@25daa10a`**). Chi tiết `agent/STATE.md`.
- **2026-12-16 — U2 (một phần)**: **`KT-825` DONE** (`DM-02`: `MAX_PROCS` 6→12 chỉ `profile-general`; `slot_index`/`set_load_slot` fail-closed `LoadError::SlotRange`; rig `proc_termsrv` feature `term-srv` chỉ `product-general` nạp `termsrv_qemu.elf` ô 6 + copy Endpoint shell ô 53; `term-slot.sh` 14/14). **`KT-740` M2/M3 DONE** (`termsrv_qemu.elf` = server `term.vidl` thật — `Recv` ep 9/Reply 29, `Frame.Map/Unmap` + `CNode.Delete(window 13)` mỗi request, `TermSrv::handle` + `Reply::encode`, luôn reply; `shell` client `cfg(shell_termsrv)` `put`/`get` cap 51 `TEXT_MAX=384`; termsrv giữ ring UART `uart_console::attach`; `product-general.sh` 34 checks + ca âm no-net 5/5). Cổng: `check` PASS 171,5 s; **T2 #92 PASS `@a4c483c2`** (929111 ms, `build-inputs=63a84f237374a771`, `kernel-inputs=59fabb6c3df88fde`); **nightly #22 PASS 3/3** (L1 562 s, Miri 1111 s, đột biến 2982 s); **soak 7/7 `@117132fd`** (166/364/499/519 s + 13/11/13 s) — `inputs=63a84f237374a771`; `G4` K6 ĐẠT. Thiết kế + quyết định Lead: `agent/JOURNAL/ke-hoach-kt740-m2m3.md`.
- **Còn lại của U2**: `KT-826` (`DM-13` multi-spawn, `READY`), `KT-827` (`DM-14` watchdog tiến bộ, `READY`), `KT-828` (`KeyEvent`, `READY`), `KT-741` (`fssrv` Files, `READY`), `KT-742` (`BLOCKED` chờ `KT-741`); U3: `KT-829..KT-831` (`BLOCKED`).

---

## 1. Mục tiêu & Định nghĩa xong ("dùng được hệ điều hành cơ bản với giao diện")

Tại `HEAD = 6fceca3`, ViFastOs đã có microkernel 5 tầng thuần, Lõi Kép (`StaticStore` Mission + `UntypedStore` General), 0 driver trong kernel (`fs_qemu`, `netsrv`, `gpusrv` 8×16/16×16 tiếng Việt, `inputsrv`, `namesrv`, `procsrv`, `shell`, `vishell`), Headless UI Gateway (G0/G1/G5), và bằng chứng cổng `T2 #89 PASS 103/103 @47e64d1f`, `nightly #20 PASS 3/3 @47e64d1f`, `soak 7/7 @8be1286b`.

Kế hoạch `D2-373` đóng khoảng trống từ "demo/harness kiểm thử rời rạc" sang **hệ điều hành cơ bản dùng được hằng ngày qua giao diện** theo **3 chặng (`U1 → U2 → U3`)**:

| Chặng | Mục tiêu trải nghiệm người dùng | Phạm vi kỹ thuật chính |
|---|---|---|
| **U1 — Web Desktop tương tác trên đĩa bền** (`KT-820..KT-824`) | Chạy `./bin/vifast ui os --disk os.img`, mở trình duyệt `http://127.0.0.1:8787`, dùng ngay OS thật: gõ shell sạch, duyệt/tạo/sửa/lưu/xoá tệp trên đĩa bền qua reboot, xem thông tin hệ thống (`uname`/`uptime`/`date`/`free`/`df`), chạy/dừng ứng dụng (`spawn`/`run`/`kill`), `Sync`/`Reboot`/`Shutdown`, đồng bộ 2 tab + Audit/Confirm | **0 dòng `kernel/`, 0 dòng `spec/`**; lặp T0/T1, gom 1 T2 ở `KT-824` (`NIGHTLY=reuse-ok`) |
| **U2 — OS đa tiến trình & dịch vụ guest thật** (`KT-740` M2/M3, `KT-825..KT-827`, `KT-741`, `KT-742`) | Nền tảng OS thật cho phiên chạy dài: `termsrv` tách shell khỏi UART thô; chạy > 6 tiến trình đồng thời trên `profile-general` (`DM-02`); `spawn` nhiều lần có thu hồi VSpace/TCB + `ps`/`kill` thật (`DM-13`); watchdog không PANIC khi người dùng vẫn đang thao tác (`DM-14`); Files & Audit bền qua `fssrv` (`DM-11`) | **Chỉ mở rộng trên `profile-general`**; Mission `StaticStore` **0 đổi byte**; gom 1 T2 `--no-cache` + 1 `nightly --core` sau cụm kernel |
| **U3 — Giao diện đồ hoạ native tương tác trong QEMU** (`KT-828..KT-831`) | Chạy `./bin/vifast ui desktop --disk os.img` mở thẳng cửa sổ đồ hoạ QEMU (`virtio-gpu` + `virtio-keyboard`) dùng chung 1 cây Semantic UI đồng bộ với Web UI & AI Agent: thanh trạng thái, Terminal 80×24 tiếng Việt 8×16 tương tác thật, File/Process manager điều khiển bằng phím, Confirm dialog nổi | Ảnh mới **`product-desktop`** trên `profile-general` (0 đổi byte Mission); runner `test/boot/desktop.sh`; T2 `--no-cache` + `nightly --core` tại chốt U3 |

### Tiêu chí nghiệm thu tổng quát của từng mốc

- **Xong U1**: Một người dùng mở trình duyệt kết nối tới `./bin/vifast ui os --disk <path>`, tự có quyền ghi `Local`, tạo và sửa một tệp cấu hình/ghi chú trên đĩa thật, chạy `/hello.elf` hoặc `/vishell.elf`, bấm `Reboot` và thấy dữ liệu vẫn còn nguyên sau khi OS khởi động lại; không thấy tệp demo giả hay khung hex rác trong Terminal.
- **Xong U2**: OS trên `profile-general` boot cùng lúc ≥ 7 tiến trình U-mode (`procsrv`, `shell`, `fs_qemu`, `namesrv`, `netsrv`, `termsrv`, …), chạy `spawn` lặp lại ≥ 2 lần không cạn/rò object (`check_objmem` sạch), `ps` và `kill <pid>` tác động thật lên tiến trình con, phiên tương tác vượt thời lượng watchdog mà có hoạt động không bị PANIC giả (vẫn PANIC fail-closed khi treo thật), và audit bền sống qua reboot trên `fssrv`.
- **Xong U3**: Một lệnh `./bin/vifast ui desktop --disk <path>` chạy được tương tác trực tiếp trên màn hình QEMU (`virtio-gpu` + `virtio-keyboard`) lẫn đồng thời trên trình duyệt Web/Agent qua cùng `vifast-ui-proto` với `test/boot/desktop.sh` xanh trong T2.

---

## 2. Kiểm kê khoảng trống kỹ thuật từ mã nguồn hiện tại

| Thành phần hiện tại | Hiện trạng đã xác minh | Khoảng trống cần đóng |
|---|---|---|
| `tools/uigw-live.sh` | Script test tự tắt sau `$SECONDS_RUN`, tạo đĩa tạm trong `/tmp`, chạy `product-shell`/`product-fs`, hardcode OpenSBI `/opt/homebrew/...` | Thiếu launcher tương tác dài hạn trên `product-all`/`product-general`, giữ đĩa bền giữa các lần boot, tìm OpenSBI đa nền tảng (`KT-820`) |
| `lib/vifast-gateway-core/src/demo.rs`, `tools/vifast-uigw/src/server.rs`, `hub_cli.rs`, `web/app.js` | `HostedServer` luôn nạp `DemoWorkspace::new()` (`README.txt`/`notes.txt` giả); `hub_cli.rs` đẩy cả dòng `# shell: ps-frame ... hex=...` vào nút `Terminal`; `Local` phải tự bấm "Xin quyền ghi" | Tách `LiveGuestWorkspace` sạch cho chế độ nối QEMU thật; lọc khung nội bộ khỏi màn hình Terminal (vẫn ghi 100 % ra `--log` cho harness); tự xin `RequestWrite` cho `Local` (`KT-821`) |
| `tools/vifast-uigw/src/bridge.rs`, `web/index.html`, `web/app.js` | `Files (guest)` chỉ liệt kê phẳng `/`, bấm `Mở` chỉ ghi chú "xem ở Terminal", thiếu `cd`/`..`/`mkdir`/`write`/`mv`/đọc-sửa nội dung | Theo dõi `cwd`, phân biệt `d`/`f`, bắt đầu ra `cat <path>` vào vùng xem/sửa, hỗ trợ `mkdir`/`write`/`mv`/`rm`/`sync` với ràng buộc `MAX_LINE = 64` `[TK]` của `shell.rs` (`KT-822`) |
| `user/programs/shell.rs`, `shell_cmds.rs`, `lib/vifast-gateway-core/src/policy.rs` | Guest đã có `uname`/`uptime`/`date`/`free`/`df`/`sync`/`reboot`/`shutdown`/`spawn`/`kill`, nhưng Gateway/Web chưa có cửa sổ `System`, nút nguồn hay danh sách `Apps` + nút `kill` | Bổ sung cửa sổ `System` + Power (`sync`/`reboot`/`shutdown`), đưa `reboot`/`shutdown` vào `default_destructive()`, thêm hành động `kill` + `Apps`/launcher (`KT-823`) |
| `kernel/vifast-plat-riscv64/src/user.rs:118`, `user/termsrv/src/lib.rs` | `user::MAX_PROCS = 6` `[TK]`; `product-all` đã dùng kín 6/6 ô (`procsrv`, `shell`, `netsrv`, `probe/spawn`, `fs_qemu`, `namesrv`); `user/termsrv` mới xong M1 host (`KT-814`) | Mở `DM-02` nâng `MAX_PROCS` 6→12 `[TK]` trên `profile-general`, nối `KT-740` M2/M3 (`termsrv.elf` + shell client `term.vidl`), giữ Mission `StaticStore` ở 6 (`KT-825`) |
| `kernel/vifast-kbin-riscv64/src/proc_spawn.rs:34-40` | `SLOT_SPAWN = 3` chỉ cấp 1 con/boot (lần 2 trả `ERR_BUSY = 14`), không thu hồi `VSpace`/`Tcb`/`SchedContext`; `ps` không liệt kê con; `kill` chỉ treo `T_VICTIM` | Mở `DM-13` trên `profile-general`: pool ≥ 4 ô con động, thu hồi sạch khi `Exit`/`Fault`, `PS_REPLY` liệt kê con sống, `KILL_REQ` dừng đúng con (`KT-826`) |
| `kernel/vifast-kbin-riscv64/src/proc_rt.rs:119,875,1496` | `WATCHDOG_SECS = 600` `[TK]` đo từ lúc boot, không đặt lại `start` khi có byte UART/IPC/input | Mở `DM-14`: giữ nguyên ngưỡng `600 s`, chuyển sang đo thời gian **không có tiến bộ** (`last_activity`) để phiên tương tác dài không PANIC oan (`KT-827`) |
| `lib/vifast-virtio/src/input.rs`, `user/gpusrv/src/render.rs`, `user/gpusrv/src/term.rs` | `KeyState` mới trả ASCII đơn giản (chưa có phím điều hướng/sửa dòng/tổ hợp); `gpusrv::render` mới vẽ 1 cửa sổ cố định one-shot; `product-gpu`/`product-gpu-input` là probe thoát ngay | Mở rộng `KeyEvent` (`KT-828`), dựng ảnh thường trú `product-desktop` (`KT-829`), nâng cấp `gpusrv::render` đa panel/focus/dirty-rect (`KT-830`), nối `user/uigw` hợp nhất Native+Web+Agent (`KT-831`) |

---

## 3. Đặc tả từng chặng & từng task

### Chặng 1 (U1) — Web Desktop tương tác trên đĩa bền (0 dòng `kernel/`, 0 dòng `spec/`)

#### `KT-820` — Launcher tương tác OS trên đĩa bền (`tools/uigw-os.sh` + `./bin/vifast ui os`)
- **Phụ thuộc**: — | **Ngân sách**: `2 h` | **Trạng thái khởi đầu**: `READY`
- **Tệp chạm**: `tools/uigw-os.sh` (mới, nhớ header `SPDX-License-Identifier: MIT OR Apache-2.0`), `bin/vifast` (nhánh `ui os` và `ui start`), `tools/uigw-live.sh` (nếu tách helper tìm OpenSBI dùng chung).
- **Thiết kế & ràng buộc**:
  - Tham số chuẩn: `./bin/vifast ui os [--disk <path>] [--image product-all|product-general] [--bind 127.0.0.1:8787] [--serial-port <p>] [--build] [--no-seed] [--smoke]`.
  - Tìm OpenSBI tự động trên Linux/macOS (`$OPENSBI`, `/usr/share/qemu/...`, `/usr/local/share/qemu/...`, `/opt/homebrew/share/qemu/...`).
  - Nếu `--disk` chưa tồn tại: tạo ảnh raw (mặc định `8 MiB` `[TK]`), chạy `vifast-fsutil mkfs`, tự seed các ELF sẵn có trong `target/<triple>/release/user-elfs/` (`/hello.elf`, `/u1a.elf`, `/vishell.elf`) + tạo tệp chào mừng (`/motd.txt`). Nếu `--disk` đã tồn tại: **tuyệt đối không format lại**, mount nguyên trạng để giữ bền dữ liệu người dùng.
  - Chạy QEMU nền + `vifast-uigw hub` liên tục tới khi người dùng nhấn `Ctrl+C` (`SIGINT`/`SIGTERM`) hoặc guest thực hiện `shutdown` làm QEMU thoát (riêng `reboot` với QEMU không dùng `-no-reboot` hoặc được launcher xử lý tuỳ chọn; kiểm kỹ để `reboot` khởi động lại được và `shutdown` thoát sạch).
  - Cờ `--smoke`: khởi động phiên thật trên đĩa tạm trong thời gian ngắn, kiểm `GET /health` + `GET /` + shell lên prompt rồi thoát 0; khi chạy sai tham số hoặc thiếu ảnh phải fail-closed (exit khác 0).
  - Luật QEMU (`AGENTS.md` §7): chỉ `kill` đúng `$QEMU_PID` và `$HUB_PID` do chính script tạo; không `pkill -f qemu-system`.
- **Test đỏ-trước**: Ca kiểm shell (`--smoke` hoặc selftest nhỏ): chạy với đĩa chưa có phải tự seed `/hello.elf`; chạy lại lần 2 trên chính tệp đĩa có sẵn tệp `/note.txt` phải giữ nguyên `/note.txt` (bản cũ ghi đè hoặc tự thoát ngay sẽ ĐỎ).
- **DoD**: `./bin/vifast ui os --build --smoke` PASS; chạy lại trên cùng đĩa không làm mất dữ liệu; `bash -n` + `./bin/vifast check` xanh.
- **Tầng kiểm**: T0/T1 lúc lặp; thuộc bao đóng `gate-harness` ⇒ gom vào T2 gộp ở `KT-824` (`NIGHTLY=reuse-ok`).

#### `KT-821` — Chế độ Live Guest Workspace sạch & tự cấp lease `Local`
- **Phụ thuộc**: — | **Ngân sách**: `2,5 h` | **Trạng thái khởi đầu**: `READY`
- **Tệp chạm**: `lib/vifast-gateway-core/src/demo.rs` (hoặc thêm `live.rs` trong `vifast-gateway-core` và re-export tại `lib.rs`), `tools/vifast-uigw/src/server.rs`, `tools/vifast-uigw/src/hub_cli.rs`, `tools/vifast-uigw/web/app.js`, các test trong `tools/vifast-uigw/tests/`.
- **Thiết kế & ràng buộc**:
  - Phân tách rõ 2 chế độ backend của `HostedServer`:
    - `serve` (demo không QEMU) và cờ `--demo-workspace` (giữ tương thích cho `tools/uigw-live.sh --all` khi cần kiểm G4b/G4c trên `README.txt`/`notes.txt`): dùng `DemoWorkspace::new()`.
    - `hub --serial ...` mặc định (chế độ OS thật): khởi tạo **`LiveGuestWorkspace`** (không có `README.txt`/`notes.txt` giả, nút `Terminal` nối thẳng `CommandSink`, mọi thao tác tạo/xem/xoá tệp đi về guest thật, không rơi vào map demo trong RAM).
  - Trong `hub_cli.rs`: tách luồng **log thô** (`--log`, giữ 100 % nguyên văn để harness `grep -a` vẫn hoạt động) khỏi luồng **hiển thị Terminal UI** (`srv.append_console`): lọc các dòng khung `# shell: ps-frame ... hex=...` và nhịp poll nền tự động (`ps`/`ls` do timer nội bộ của hub gửi, không phải lệnh người dùng gõ) khỏi màn hình Terminal; riêng dòng lệnh và kết quả người dùng gõ vẫn hiện đầy đủ, sạch sẽ.
  - Trong `tools/vifast-uigw/web/app.js`: khi `Hello` báo `actor.kind === 'Local'` và `lease === null`, tự động gửi `RequestWrite` (cập nhật harness Node `web_app_harness.js` tương ứng); nếu `Remote` hoặc đang có client khác giữ lease thì không tự cướp.
- **Test đỏ-trước**:
  1. Test Rust (`vifast-uigw`): ở chế độ live workspace, cây khởi tạo không chứa `README.txt`/`notes.txt`, và `append_console` sau lọc bỏ qua dòng `# shell: ps-frame ... hex=...`.
  2. Test `node` (`web_app_harness.js`): kết nối vai `Local` khi `lease=null` tự phát `RequestWrite` (trước sửa không gửi ⇒ ĐỎ).
- **DoD**: `cargo test -p vifast-ui-proto -p vifast-gateway-core -p vifast-uigw` 100 % PASS; `bash tools/uigw-live.sh --all --seconds 10` không hồi quy (truyền cờ giữ tương thích nếu script live demo cần `README.txt`/`notes.txt`).
- **Tầng kiểm**: T0 (`cargo test`, `check` cuối đợt); gom T2 ở `KT-824`.

#### `KT-822` — Nâng cấp File Manager guest (`cd`/`..`/xem/sửa/tạo/đổi tên/xoá bền)
- **Phụ thuộc**: `KT-821` | **Ngân sách**: `3 h` | **Trạng thái khởi đầu**: `BLOCKED` (chờ `KT-821`)
- **Tệp chạm**: `tools/vifast-uigw/src/bridge.rs`, `tools/vifast-uigw/src/hub_cli.rs`, `tools/vifast-uigw/src/server.rs`, `lib/vifast-gateway-core/src/demo.rs` (hoặc `live.rs`), `tools/vifast-uigw/web/index.html`, `tools/vifast-uigw/web/app.js`, test Rust + JS.
- **Thiết kế & ràng buộc**:
  - **Thư mục hiện tại (`cwd`) & điều hướng**: parser trong `bridge.rs` theo dõi `# shell: cd <path>`, `# shell: pwd <path>` và `path=<p>` của `# shell: ls n=<n> path=<p>`. Khi tạo item trong `Files (guest)`: mục loại `d` mang hành động `["open"]` (chuyển sang `cd <full_path>` + `ls`), mục loại `f` mang hành động `["open", "delete"]` (và hỗ trợ hành động `save`/`rename` theo schema `vifast-ui-proto` v1 hiện có — **không** đổi format dây phá vector vàng `golden/v1.txt`).
  - **Xem & sửa nội dung tệp thật**: khi người dùng bấm `Mở` trên tệp `f`, `hub_cli.rs` gửi `cat <path>` và bắt nội dung phản hồi giữa lệnh đó và `# shell: cat ok bytes=<n> ...` (loại trừ dòng echo/prompt) để cập nhật vào nút `Preview`/`Editor` trên cây ngữ nghĩa (`Value::Text`). Web UI hiện đường dẫn `cwd`, nút `Lên (..)`, danh sách thư mục/tệp, form tạo thư mục (`mkdir`), form tạo/lưu tệp (`write <path> <text>` + `sync`), đổi tên (`mv <old> <new>`), xoá (`rm <path>`).
  - **Ràng buộc an toàn dữ liệu của `shell.rs`**: vì `shell.rs:192` giới hạn `MAX_LINE = 64` byte cho một dòng lệnh (`write <path> <text>`), Gateway **bắt buộc từ chối có thông báo rõ** (`Rejected::App`) nếu tổng chiều dài lệnh `write <path> <text>` vượt giới hạn dòng cho phép (hoặc chứa `\n`/`\r`), **tuyệt đối không cắt xén dữ liệu âm thầm** (nguyên tắc K7).
  - **Bảo mật (`G4`)**: `rm`/`mv`/ghi đè từ `Agent`/`Remote` vẫn phải đi qua `NeedsConfirmation` (`Policy::evaluate`).
- **Test đỏ-trước**:
  1. Test parser + capture nội dung `cat` đa chunk + theo dõi `cwd`/`d`/`f` trong `bridge.rs` / `hub_cli.rs`.
  2. Test từ chối dòng `write` vượt `MAX_LINE` (`fail-closed`, không gửi lệnh bị cắt xuống console).
  3. Test JS trong `tests/web_app.rs` / `web_app_harness.js`: bấm `Mở` mục `d` gửi `open` (kết quả `cd`), bấm lưu sửa tệp, bấm tạo thư mục/tệp đi đúng về node `Files (guest)` thay vì `DemoWorkspace`.
- **DoD**: Toàn bộ test Rust + Node PASS; thao tác tạo/xem/sửa/đổi tên/xoá thư mục & tệp hoạt động trên đĩa thật.
- **Tầng kiểm**: T0/T1; gom T2 ở `KT-824`.

#### `KT-823` — System Dashboard, Process/App Launcher & điều khiển nguồn (`Sync`/`Reboot`/`Shutdown`)
- **Phụ thuộc**: `KT-821` | **Ngân sách**: `2,5 h` | **Trạng thái khởi đầu**: `BLOCKED` (chờ `KT-821`)
- **Tệp chạm**: `lib/vifast-gateway-core/src/policy.rs`, `tools/vifast-uigw/src/bridge.rs`, `tools/vifast-uigw/src/hub_cli.rs`, `tools/vifast-uigw/src/server.rs`, `tools/vifast-uigw/web/index.html`, `tools/vifast-uigw/web/app.js`, test Rust + JS.
- **Thiết kế & ràng buộc**:
  - **Cửa sổ `System` (`Role::Window`)**:
    - Các `Role::Label`: `uname` (`# shell: uname ...`), `uptime` (`# shell: uptime ...`), `date` (`# shell: date ...`), `RAM` (`# shell: free ...`), `Disk` (`# shell: df ...`).
    - Các `Role::Button`: `Làm mới` (`refresh`), `Đồng bộ đĩa` (`sync`), `Khởi động lại` (`reboot`), `Tắt máy` (`shutdown`).
  - **Policy an toàn**: bổ sung `reboot`, `shutdown`, `poweroff` vào `default_destructive()` và `is_destructive_cmd()` trong `lib/vifast-gateway-core/src/policy.rs` để `Agent`/`Remote` muốn tắt/khởi động lại máy bắt buộc phải qua `NeedsConfirmation` do `Local` duyệt.
  - **Process & App Launcher**:
    - Mục trong `Processes` mang thêm hành động `kill` (đã nằm trong `default_destructive()` ⇒ `Agent`/`Remote` cần Confirm, `Local` gọi `kill <pid>`).
    - Panel/nhóm `Ứng dụng`: liệt kê các tệp `*.elf` phát hiện được từ `Files (guest)` (kèm nút `Chạy (spawn)` → `spawn <path>` hoặc `run <path>`) và ô nhập tuỳ chọn `spawn <path> [args]`.
  - **Điều tiết poll trên serial**: `uname` chỉ hỏi 1 lần sau khi `shell>` xuất hiện lần đầu; `free`/`df`/`uptime`/`date` mặc định theo chu kỳ thưa hơn (ví dụ 5–10 s `[TK]`) hoặc khi bấm `Làm mới`, luôn nhường hàng đợi lệnh người dùng (`queued_cmds`) để không làm nghẽn tương tác.
- **Test đỏ-trước**:
  1. `policy.rs`: `Agent` gửi `reboot`/`shutdown` (cả qua nút `Button` lẫn qua `Terminal::run("reboot")`) phải trả `Decision::NeedsConfirm` (trước sửa trả `Allow` ⇒ ĐỎ).
  2. `bridge.rs`: parse đủ `uname`, `uptime`, `date`, `free`, `df` từ log QEMU thật.
  3. Web/server test: cửa sổ `System` hiển thị đúng trên cây ngữ nghĩa và nút `sync`/`reboot`/`shutdown` kích hoạt đúng lệnh.
- **DoD**: Toàn bộ test gateway-core, uigw, JS harness PASS.
- **Tầng kiểm**: T0/T1; gom T2 ở `KT-824`.

#### `KT-824` — Kiểm e2e U1 bền qua reboot + tài liệu người dùng + T2 gộp
- **Phụ thuộc**: `KT-820`, `KT-822`, `KT-823` | **Ngân sách**: `2,5 h` | **Trạng thái khởi đầu**: `BLOCKED` (chờ U1-1..U1-4)
- **Tệp chạm**: `test/boot/uigw-os-e2e.sh` (hoặc mở rộng cờ kiểm e2e trong `tools/uigw-os.sh` + nối bước hoặc giữ script tự kiểm chuẩn TAP/marker), `docs/hien-trang/05-ui-gateway.md`, `docs/hien-trang/06-nhap-mon.md`, `agent/STATE.md`, `agent/NOW.md`.
- **Thiết kế & ràng buộc**:
  - Kịch bản e2e tự động qua 2 lần boot trên **cùng một tệp đĩa**:
    - Boot 1 (`product-all`): kiểm `Local` tự lấy được lease, tạo thư mục `/app` (`mkdir`), tạo tệp `/app/cfg.txt` (`write`), sửa nội dung và `sync`, chạy `/hello.elf` (kiểm exit), đọc bảng `System` (`uname`/`free`/`df`), xác nhận `Agent` xoá tệp bị `NeedsConfirmation` + `Local` duyệt và ghi nhận `/audit`, rồi `shutdown`.
    - Boot 2 (cùng đĩa): xác minh `/app/cfg.txt` với đúng nội dung đã sửa **vẫn tồn tại** sau reboot.
  - Chạy kiểm tra cả luồng demo/test cũ (`bash tools/uigw-live.sh --all --seconds 10`).
  - Cập nhật hướng dẫn sử dụng 1 lệnh `./bin/vifast ui os` trong `docs/hien-trang/05-ui-gateway.md` và `06-nhap-mon.md`.
- **DoD**: E2E 2 lần boot trên cùng đĩa PASS; `./bin/vifast check` PASS; `./bin/vifast gate --fast --no-cache` PASS 103/103 (chốt toàn bộ Chặng U1; `./bin/vifast scope` in `NIGHTLY=reuse-ok` ⇒ tái dùng `nightly #20` nếu bao đóng kernel không đổi).
- **Tầng kiểm**: **T2 đầy đủ (`./bin/vifast gate --fast --no-cache`)** trước khi sang Chặng 2.

---

### Chặng 2 (U2) — Dịch vụ guest thật & OS đa tiến trình trên `profile-general`

> **Nguyên tắc sống còn của Chặng 2**:
> 1. **Tuyệt đối không đổi byte / không nới hằng nào của profile Mission (`StaticStore`)** (`MAX_OBJECTS=256`, `MAX_TCBS=64`, `MAX_MAPPINGS=64`, `MAX_UNTYPED_SLOTS=6`, `MAX_PROCS=6`). Mọi mở rộng slot/pool tiến trình chỉ bật trong **`profile-general`** (`UntypedStore`).
> 2. **Gom cổng kernel (`AGENTS.md` §6.1, `D2-256`)**: không chạy `nightly --core` lẻ cho từng task nhỏ ở U2; chỉ chạy T2 `--no-cache` khi chạm `kernel/`/`user/` theo yêu cầu và chạy **1 lượt `nightly --core` đầy đủ** sau khi hoàn tất cụm kernel `KT-740` + `KT-825..KT-827`. Nên chạy cụm nặng này vào khung giờ cao điểm DeepSeek (`01:00–04:00` hoặc `06:00–10:00 UTC`).

#### `KT-825` — Kích hoạt `DM-02`: `MAX_PROCS` 6→12 `[TK]` trên `profile-general` & rig `termsrv`
- **Phụ thuộc**: `KT-824` (có thể phối hợp trực tiếp với `KT-740` M2/M3) | **Ngân sách**: `3 h` | **Trạng thái khởi đầu**: `BLOCKED`
- **Tệp chạm**: `kernel/vifast-plat-riscv64/src/user.rs`, `user_run.rs`, `mem_bridge.rs`, `user/preempt.rs`, `kernel/vifast-kbin-riscv64/src/proc_boot.rs`, `proc_rt.rs`, `kernel/vifast-kbin-riscv64/build.rs`, `test/boot/product-general` (hoặc runner tương ứng).
- **Thiết kế & ràng buộc**:
  - Tách cấu hình `MAX_PROCS`: giữ `pub const MAX_PROCS: usize = 6;` khi **không** bật `profile-general`, nâng lên `12` `[TK]` khi bật `profile-general` (hoặc cấu trúc tương đương bảo đảm `.bss` và byte của ảnh Mission không đổi một bit).
  - Kiểm tra bảng `RANGE_SLOTS`, `CAP_LEN`, `CAP_BUF`, `VSPACE_SLOTS = MAX_PROCS + 2`, `SLOTS = MAX_PROCS + 2` đều co giãn nhất quán theo `MAX_PROCS` và nằm gọn trong ngân sách `.corespace`/RAM của `profile-general`.
  - Dựng rig `proc_termsrv` (chỉ `#[cfg(feature = "profile-general")]`) để nạp thêm `termsrv.elf` (tiến trình thứ 7 trên `product-general`) giao tiếp với `shell` qua `term.vidl` (`put`/`get`), chuẩn bị nền cho `KT-740` M2/M3 và `KT-829`.
- **Test đỏ-trước**: Test host/QEMU cố nạp tiến trình U-mode thứ 7 (`slot = 6`) trên bảng 6 ô ⇒ bị từ chối/lỗi; sau nâng cấp trên `profile-general`, nạp đủ 7+ slot và vẫn pass `check_objmem` + `product-general` > 64 mappings.
- **DoD**: Mission `product-all` không hồi quy; `product-general` chạy đồng thời ≥ 7 tác vụ U-mode xanh; cập nhật `agent/DEMAND.md` mục `DM-02`.
- **Tầng kiểm**: T2 bắt buộc (`plat-mmu-pci-sched`/chạm VSpace-slot); gom `nightly --core` sau khi hợp nhất `KT-826` & `KT-827`.

#### `KT-740` (M2/M3 — nối tiếp M1 `KT-814`) — `termsrv.elf` thật & `shell` làm client `term.vidl`
- **Phụ thuộc**: `KT-739`, `KT-731` (đang `READY`; phối hợp trực tiếp với `KT-825`) | **Ngân sách**: `3 h`
- **Tệp chạm**: `user/termsrv/` (thêm bin/entry U-mode bọc `TermSrv` của M1 + đăng ký `namesrv` tên `"term"` qua `ns.vidl`), `user/programs/shell.rs` (tùy chọn `cfg(shell_termsrv)` hoặc client `term.vidl` trên `profile-general` gọi `put`/`get`), `test/boot/`.
- **Thiết kế & ràng buộc**:
  - Tận dụng 100 % lõi `vifast-termsrv` (`#![forbid(unsafe_code)]`, 8 test host) đã xong ở `KT-814`.
  - Đi theo đường **0-ABI** trên `spec/protocols/term.vidl` v1 (`put`/`get`); không sửa `spec/protocols/term.vidl` khi chưa mở phiếu `DM-04` có test đỏ đòi resize/signal và được Agent 0 duyệt riêng (`D2-04`, `D2-22`).
- **DoD**: `termsrv.elf` chạy thật trong ảnh `profile-general`, `shell` đọc input/xuất output qua `term.vidl`, `put`/`get` có runner kiểm chứng trên QEMU.

#### `KT-826` — Kích hoạt `DM-13`: Multi-`spawn`, thu hồi tài nguyên, `ps` & `kill` tiến trình con
- **Phụ thuộc**: `KT-825` | **Ngân sách**: `3 h` | **Trạng thái khởi đầu**: `BLOCKED`
- **Tệp chạm**: `kernel/vifast-kbin-riscv64/src/proc_spawn.rs`, `kernel/vifast-kbin-riscv64/src/proc_rt.rs`, `kernel/vifast-kbin-riscv64/src/proc_abi.rs` (chỉ nếu cần hằng nội bộ ảnh, không đụng `spec/`), `user/programs/procsrv.rs`, `test/boot/spawn.sh`.
- **Thiết kế & ràng buộc**:
  - Giữ đường Mission `product-all` bảo toàn tương thích với `spawn.sh` hiện tại (hoặc tách nhánh `profile-general` nếu cần giữ 0 đổi byte Mission).
  - Trên `profile-general` (đã có `MAX_PROCS = 12` từ `KT-825`):
    - Cấp pool ≥ 4 slot VA con + cặp TCB/SC trong cnode gốc cho tiến trình con `spawn`.
    - Khi con kết thúc (`Stop::Exit` hoặc `Stop::Fault`), gọi `loaded.release()` trả sạch VSpace/PageTable/Frame, thu hồi/đặt lại TCB/SC về `Inactive` và trả slot về pool để lần `spawn` tiếp theo dùng lại được **không** rò object hay cạn mapping (`mappings_peak` ổn định).
    - Mở rộng `PS_REPLY` (hoặc cấu trúc `ps` nội bộ ảnh của `proc_rt`) để `ps` và khung `ps-frame` của shell liệt kê cả các tiến trình con đang sống (pid thật, state thật).
    - Nối `KILL_REQ` trong `proc_rt.rs`/`procsrv.rs`: `kill <pid>` tìm đúng con có `tcb_obj == pid` để `tcb_suspend`/kết liễu đúng quy trình và báo `FaultKind::Exit`/`Stopped` về `procsrv` (từ chối có tên khi `pid` là dịch vụ lõi hoặc không tồn tại).
- **Test đỏ-trước**: Mở rộng `test/boot/spawn.sh`: gọi `spawn /hello.elf` lần 1 → `wait`, gọi `spawn /u1a.elf` lần 2 (trên mã cũ trả `err=14 Busy` ⇒ ĐỎ), gọi `spawn /loop_app.elf` (hoặc app chạy lâu) → kiểm `ps` thấy pid con → gọi `kill <pid>` → `wait <pid>`.
- **DoD**: `spawn.sh` toàn bộ ca cũ + ca multi-spawn/`ps`/`kill` mới PASS; 0 rò object/mapping; cập nhật `DM-13` thành DONE.
- **Tầng kiểm**: T2 bắt buộc (`plat-mmu-pci-sched`/vòng đời TCB+VSpace).

#### `KT-827` — Kích hoạt `DM-14`: Watchdog theo tiến bộ hoạt động cho phiên tương tác
- **Phụ thuộc**: `KT-825` | **Ngân sách**: `2 h` | **Trạng thái khởi đầu**: `BLOCKED`
- **Tệp chạm**: `kernel/vifast-kbin-riscv64/src/proc_rt.rs` (và module logic thuần test được ở host, ví dụ tách helper `Watchdog` nhỏ để host test trực tiếp không cần QEMU).
- **Thiết kế & ràng buộc**:
  - **Cấm nới ngưỡng `WATCHDOG_SECS = 600`** (`AGENTS.md` §4.4).
  - Đổi ngữ nghĩa từ "thời gian tuyệt đối kể từ lúc boot" sang **"thời gian bất động liên tiếp không có tiến bộ"**: lưu `last_activity_tick = start`; cập nhật `last_activity_tick = now` mỗi khi có tiến bộ thật: byte UART RX mới (`rx_bytes` tăng), sự kiện `inputsrv`/desktop mới, lệnh shell/IPC thực thi xong, hoặc tiến trình con vừa khởi chạy/thoát.
  - Nếu tổng thời gian bất động `now.wrapping_sub(last_activity_tick) > WATCHDOG_SECS * hz` ⇒ vẫn `fail(platform, "watchdog: ...")` (giữ nguyên tính fail-closed khi hệ thống treo thật!).
  - Nếu có cờ/chế độ chạy test cũ cần watchdog tuyệt đối ngắn thì kiểm tra toàn bộ `test/boot/*.sh` để bảo đảm không ca âm nào bị ảnh hưởng.
- **Test đỏ-trước**: Host unit test cho logic `Watchdog`: kịch bản "giả lập đồng hồ vượt 600 s nhưng có tick hoạt động ở giây 300 và giây 550" — bản logic cũ trả `Expired` (ĐỎ), bản sửa trả `Active`; kịch bản "im lặng vượt 600 s không hoạt động" vẫn trả `Expired` (fail-closed).
- **DoD**: Host test + toàn bộ `test/boot/*.sh` PASS; chạy **1 lượt T2 `--no-cache` + 1 lượt `nightly --core`** cho toàn bộ cụm kernel U2 (`KT-825`, `KT-740`, `KT-826`, `KT-827`), cập nhật `DM-14` thành DONE.
- **Tầng kiểm**: T2 đầy đủ + `nightly --core`.

#### `KT-741` (G3) & `KT-742` (G4) — Khép toàn bộ Files & Audit bền trên `fssrv`
- **Phụ thuộc**: `KT-740` (và chạy mượt nhất sau `KT-825..KT-827`) | **Trạng thái**: Hiện `BLOCKED` trong `QUEUE.md` (sẽ tự mở thành `READY` khi `KT-740` chuyển `DONE`).
- **Phạm vi**:
  - `KT-741`: Chuyển đường `Files (guest)` sang giao tiếp có cấu trúc qua `fssrv`/`fs.vidl` + kiểm tra 2 client đồng bộ & reconnect `last_seq` trên QEMU thật (`DM-05`/`DM-06` chỉ mở nếu thật sự có test đỏ đụng `fs.vidl`).
  - `KT-742`: Khép phần còn lại của `DM-11` — ghi audit log bền xuống `fssrv` (tệp trên đĩa thật sống qua reboot, đọc lại được khi khởi động) và chạy song song 3–5 kịch bản `product-*.sh` bằng assert semantic UI song song với bộ assert log cũ (không xoá ca cũ).

---

### Chặng 3 (U3) — Giao diện đồ hoạ native tương tác trong QEMU (`product-desktop`)

#### `KT-828` — Mở rộng bảng phím `KeyEvent` đầy đủ cho `vifast-virtio::input`
- **Phụ thuộc**: `KT-825` | **Ngân sách**: `2 h` | **Trạng thái khởi đầu**: `BLOCKED`
- **Tệp chạm**: `lib/vifast-virtio/src/input.rs` (và `user/inputsrv/src/` nếu cần helper nối).
- **Thiết kế & ràng buộc**:
  - Giữ nguyên chữ ký và hành vi API cũ (`key_to_ascii`, `KeyState::feed`) để `input.sh` và `gpu.sh` TAP 3 (`sendkey a`) không thay đổi một byte.
  - Bổ sung kiểu dữ liệu thuần `#[derive(Clone, Copy, Debug, PartialEq, Eq)] pub enum KeyEvent`: `Char(char)`, `Enter`, `Backspace`, `Tab`, `Esc`, `Up`, `Down`, `Left`, `Right`, `Home`, `End`, `PgUp`, `PgDn`, `Delete`, `Ctrl(char)`, `Alt(char)`.
  - Theo dõi trạng thái modifier trong `KeyState`: `Left/Right Shift`, `Left/Right Ctrl`, `Left/Right Alt`, `CapsLock` (toggle trên key-down), và các mã phím điều hướng Linux (`KEY_UP=103`, `KEY_LEFT=105`, `KEY_RIGHT=106`, `KEY_DOWN=108`, `KEY_HOME=102`, `KEY_END=107`, `KEY_PAGEUP=104`, `KEY_PAGEDOWN=109`, `KEY_DELETE=111`).
  - Cho phép chuyển `KeyEvent` sang chuỗi escape/ký tự điều khiển cho terminal (`\n`, `\x08`, `\t`, `\x1b[A..D`, `\x03` cho `Ctrl+C`, …).
- **Test đỏ-trước**: Host unit test trong `lib/vifast-virtio`: chuỗi sự kiện `Shift`/`CapsLock`/`Ctrl+C`/`Alt+1`/`Backspace`/`Enter`/4 phím mũi tên cho ra đúng `KeyEvent` (trước sửa trả `None` ⇒ ĐỎ).
- **DoD**: `cargo test -p vifast-virtio -p vifast-inputsrv` PASS; `input.sh` + `gpu.sh` không hồi quy; chuẩn bị chạy cùng T2 của `KT-829`.

#### `KT-829` — Ảnh tương tác `product-desktop`: Terminal đồ hoạ 80×24 tiếng Việt 8×16 sống (`inputsrv` + `termsrv` + `gpusrv` + `shell`)
- **Phụ thuộc**: `KT-740`, `KT-826`, `KT-827`, `KT-828` | **Ngân sách**: `3 h` | **Trạng thái khởi đầu**: `BLOCKED`
- **Tệp chạm**: `kernel/vifast-kbin-riscv64/Cargo.toml` (thêm feature `product-desktop`), `kernel/vifast-kbin-riscv64/build.rs`, `proc_boot.rs`, `proc_rt.rs`, `user/gpusrv/src/term.rs` (dirty-row tracking / partial flush), `user/programs/gpu_desktop.rs` (hoặc service `gpusrv`/`inputsrv` thường trú), `test/boot/desktop.sh`.
- **Thiết kế & ràng buộc**:
  - Feature `product-desktop = ["product-all", "profile-general"]` + bật rig `virtio-gpu` + `virtio-keyboard` (cùng leaf BAR rời nhau như `proc_gpu::build_gpu_input` của `KT-435b`, cộng thêm `fs_qemu` + `namesrv` + `termsrv` + `shell` trên `MAX_PROCS = 12` của `profile-general`).
  - Luồng dữ liệu thật không thoát sau 1 phím:
    1. `inputsrv` nhận ngắt IRQ bàn phím (hoặc bounded poll kết hợp IRQ theo `KT-474`) → giải mã `KeyEvent` → đẩy vào `termsrv` (`TermSrv::push_input` / `term.vidl`).
    2. `shell` đọc từ `termsrv`, thực thi trên `fs_qemu`/`procsrv`, xuất UTF-8 qua `termsrv::put` ra **cả** console serial lẫn `gpusrv::Term` (80×24, ô 8×16 tiếng Việt đủ dấu).
    3. `gpusrv::Term` theo dõi dòng/ô bẩn (`dirty_rows`) để chỉ gọi `TRANSFER_TO_HOST_2D` + `RESOURCE_FLUSH` đúng vùng hình chữ nhật thay đổi (`Rect`), tránh flush toàn khung `640×480` mỗi ký tự.
  - Nếu ghép driver + bảng font vượt `MAX_INIT_PAGES = 32` (`init_pages.rs:69`), ưu tiên LTO fat (`KT-771`) và tách rành mạch `gpusrv` (renderer + font 8×16/16×16) thành tiến trình/service riêng thay vì nhồi hết vào một ELF; không nới hằng Mission.
- **Test đỏ-trước**: `test/boot/desktop.sh`: khởi động `product-desktop` kèm `-device virtio-gpu-pci -device virtio-keyboard-pci -drive ...disk.img`, gửi chuỗi phím `ls` + `Enter` qua QEMU monitor (`sendkey`), chờ dòng xác nhận `# term: desktop` + `ls` thật trên `disk.img`, chụp PPM và kiểm pixel chữ kết quả `ls` xuất hiện trên màn hình đồ hoạ (mã cũ chỉ probe 1 phím rồi `Exit` ⇒ ĐỎ).
- **DoD**: `bash test/boot/desktop.sh` PASS (cả ca dương có thiết bị và ca âm thiếu thiết bị/hỏng); `gpu.sh` cũ giữ nguyên 4 TAP xanh.
- **Tầng kiểm**: T2 (`--no-cache`) vì chạm `kernel/vifast-kbin-*` + `test/boot/`.

#### `KT-830` — Renderer Semantic UI native đa cửa sổ, focus & điều khiển bàn phím trong guest
- **Phụ thuộc**: `KT-829` | **Ngân sách**: `3 h` | **Trạng thái khởi đầu**: `BLOCKED`
- **Tệp chạm**: `user/gpusrv/src/render.rs`, `user/gpusrv/tests/render.rs`, `user/programs/` (desktop renderer client), `test/boot/desktop.sh`.
- **Thiết kế & ràng buộc**:
  - Nâng cấp `user/gpusrv/src/render.rs` (vẫn `#![forbid(unsafe_code)]`, tô thẳng DMA slice không cấp canvas 1,8 MB) hỗ trợ trạng thái tương tác UI:
    - **Thanh trạng thái (top bar, 16–24 px `[TK]`)**: tên hệ thống, tên cửa sổ đang focus, trạng thái `WriterLease`, trạng thái `RAM`/`Disk`.
    - **Bố cục đa panel lát gạch trong `640×480` `[TK]`**: Panel chính `Terminal` (trái/trên) + cột phải chia `Files (guest)` (`cwd`, danh sách mục có thanh chọn `selected`) và `Processes` (`pid`, `state`).
    - **Focus & chọn mục**: viền đổi màu cho `Window` đang focus; tô sáng dòng đang chọn (`state::SELECTED`) trong `Role::List`.
    - **Confirm dialog nổi**: khi có `Event::ConfirmRequest { ticket, actor, summary }`, vẽ hộp thoại trung tâm kèm `[Enter: Duyệt] / [Esc: Từ chối]`.
    - **Dirty-rect partial flush**: trả danh sách hoặc bao đóng `Rect` bị thay đổi giữa 2 frame để `gpu.flush(...)` chỉ đẩy vùng cần vẽ lại.
    - **Bàn phím → Semantic `Action`**: `Alt+1/2/3` hoặc `Tab` chuyển focus cửa sổ; mũi tên `Up`/`Down` chọn item; `Enter` phát `Action::Invoke` (`open` thư mục/tệp, hoặc thực thi dòng lệnh khi focus ở `Terminal`); `Delete` phát `delete` (đi qua Confirm); `Ctrl+R` làm mới.
- **Test đỏ-trước**: Host tests trong `user/gpusrv/tests/render.rs`:
  1. Cây gồm 3 cửa sổ (`Terminal`, `Files (guest)`, `Processes`) vẽ cả 3 cửa sổ không chồng lấn/tràn biên (`windows == 3`, pixel màu chữ cả 3 vùng nằm đúng khung hình học).
  2. Thay đổi chỉ `selected` của 1 `ListItem` sinh `dirty_rect` hẹp hơn toàn màn hình `640×480`.
  3. Confirm dialog nổi vẽ đúng nội dung và nằm trong biên khung.
- **DoD**: `cargo test -p vifast-gpusrv` PASS; `test/boot/desktop.sh` bổ sung ca chụp UI đa panel + điều hướng phím đổi panel/chọn tệp trên QEMU thật PASS.
- **Tầng kiểm**: T1 lúc lặp; nối T2 ở `KT-831`.

#### `KT-831` — Hợp nhất `user/uigw` (Native + Web + Agent dùng chung 1 nguồn sự thật) & `./bin/vifast ui desktop`
- **Phụ thuộc**: `KT-830`, `KT-741` | **Ngân sách**: `3 h` | **Trạng thái khởi đầu**: `BLOCKED`
- **Tệp chạm**: `user/uigw/` (crate mới hoặc mở rộng workspace `user/`, `#![forbid(unsafe_code)]`, dùng lại `lib/vifast-ui-proto` + `lib/vifast-gateway-core`), `kernel/vifast-kbin-riscv64/src/proc_boot.rs`/`proc_rt.rs` (nếu chạy trong ảnh `product-desktop`), `tools/vifast-uigw/src/hub_cli.rs` (chuyển tiếp khung COBS hai chiều khi guest chạy `user/uigw`), `tools/uigw-desktop.sh`, `bin/vifast`, `docs/hien-trang/05-ui-gateway.md`.
- **Thiết kế & ràng buộc**:
  - `user/uigw` giữ một `Gateway` chính thức (`State Store`, `WriterLease`, `Policy`, `Audit`) trên `profile-general`:
    - Native renderer (`gpusrv`) nhận `Snapshot`/`Upsert`/`Remove`/`ConfirmRequest` từ `user/uigw` và gửi `Action` từ `inputsrv` (`Actor::Local`).
    - Kênh COBS qua serial nối với `tools/vifast-uigw hub` ở host để trình duyệt Web (`Remote`/`Local`) và AI Agent CLI đồng thời nhìn thấy **chính xác cùng trạng thái cây** với màn hình QEMU và cùng đi qua một điểm kiểm soát `Policy` + `Audit` (tích hợp `fssrv` từ `KT-741`/`KT-742`).
  - Lệnh người dùng cuối: `./bin/vifast ui desktop [--disk <path>] [--display gtk|sdl|vnc|none] [--web-port 8787]` — mở cả cửa sổ QEMU lẫn Web UI đồng bộ trên cùng đĩa bền.
  - Mở rộng tuỳ chọn sau khi luồng bàn phím xanh 100 %: phiếu `DM-15` (`virtio-tablet` `EV_ABS` + `BTN_LEFT`) để click chuột trực tiếp trên cửa sổ đồ hoạ QEMU.
- **Test đỏ-trước**:
  1. Test e2e 2 mặt: gõ lệnh hoặc chọn tệp trên màn hình QEMU (`sendkey`) ⇒ trình duyệt/Agent qua `hub` nhận đúng cập nhật cây qua `Upsert`/`Snapshot`; ngược lại, Agent gửi hành động phá huỷ ⇒ hộp thoại Confirm bật lên **ngay trên màn hình đồ hoạ QEMU** và duyệt bằng phím `Enter` trên QEMU làm hành động thực thi + ghi Audit.
- **DoD**: `test/boot/desktop.sh` + e2e đồng bộ Native ↔ Web ↔ Agent PASS; `./bin/vifast check` + `./bin/vifast gate --fast --no-cache` + `./bin/vifast nightly --core` PASS ở cây sạch; cập nhật đầy đủ `docs/hien-trang/` và `agent/STATE.md`.
- **Tầng kiểm**: **T2 đầy đủ + `nightly --core` + `soak`** (mốc hoàn tất Chặng U3).

---

## 4. Sơ đồ phụ thuộc & Chiến lược song song / gom cổng cho Agent thực thi

```
[Đợt 1: Chặng U1 — 0 kernel, 0 nightly]
  KT-820 (Launcher ./bin/vifast ui os) ─────────────────────┐
  KT-821 (LiveGuestWorkspace + lọc Terminal + auto-lease) ──┼──► KT-824 (E2E U1 qua reboot + docs + 1 T2 gộp)
     ├──► KT-822 (File Manager cd/cat/edit/write/mkdir/mv) ─┤
     └──► KT-823 (System Dashboard + Power + kill/Apps) ────┘

[Đợt 2: Chặng U2 — Cụm kernel profile-general (1 T2 + 1 nightly)]
  KT-824 ──► KT-825 (DM-02: MAX_PROCS 6→12 General + rig) ──┬──► KT-826 (DM-13: Multi-spawn/ps/kill) ──┐
  KT-740 (M2/M3: termsrv.elf + shell term.vidl) ──────────┘  ├──► KT-827 (DM-14: Watchdog tiến bộ) ─────┼──► [KT-829..]
                                                             └──► KT-828 (KeyEvent mở rộng) ────────────┘
  KT-740 ──► KT-741 (G3 Files trên fssrv) ──► KT-742 (G4 DM-11 audit bền trên fssrv + semantic song song)

[Đợt 3: Chặng U3 — Native Graphical Desktop]
  KT-740 + KT-826 + KT-827 + KT-828 ──► KT-829 (product-desktop: terminal 80x24 sống)
                                            └──► KT-830 (Renderer đa panel + focus + dirty-rect)
                                                     └──► KT-831 (+ KT-741: user/uigw + ui desktop)
```

### Quy tắc thực thi theo worktree & khung giờ (`D2-256`)

1. **Bắt đầu ngay**: chạy `./bin/vifast agentctl next --project v2` (sẽ chọn `KT-820`). Trong giờ thấp điểm hoặc cuối tuần (`D2-256`), có thể mở **2 worktree song song**: một cho `KT-820` (`tools/uigw-os.sh`, `bin/vifast`) và một cho `KT-821` (`lib/vifast-gateway-core`, `tools/vifast-uigw`); sau khi merge `KT-821`, tiếp tục chạy song song `KT-822` và `KT-823` (ưu tiên tránh đụng chéo file hoặc rebase gọn trước khi chạy `KT-824`).
2. **Gom cổng theo tầng (`AGENTS.md` §6.1, `./bin/vifast scope`)**:
   - Đợt U1 chỉ chạm `ui-gateway` và `tools/` ⇒ lặp nhanh bằng `cargo test -p vifast-ui-proto -p vifast-gateway-core -p vifast-uigw` + `bash -n`, cuối đợt chạy 1 lượt `./bin/vifast check` + `./bin/vifast gate --fast --no-cache` ở `KT-824` (`NIGHTLY=reuse-ok`).
   - Đợt U2 (`KT-825`, `KT-826`, `KT-827`) chạm `kernel/` ⇒ chạy hẹp bằng `cargo test` / `bash test/boot/spawn.sh` / `--only <id>` khi đang phát triển từng bước, sau đó **hợp nhất cụm U2** rồi chạy **1 lượt** `./bin/vifast gate --fast --no-cache` + `./bin/vifast nightly --core` (ưu tiên giờ cao điểm DeepSeek `01:00–04:00` hoặc `06:00–10:00 UTC`).
3. **Không bao giờ sửa tệp khi cổng/nightly đang chạy** (tránh `dirty=1` làm hỏng bằng chứng `E_BUILD_DIRTY`).

---

## 5. Ràng buộc bất biến (Check-list trước khi mở PR/commit)

1. **Không sửa `spec/`** (`abi.toml`, `kernel.toml`, `protocols/*.vidl`) nếu chưa có phiếu `DM-xx` kèm test đỏ-trước và dòng `APPROVED` của Agent 0 (`AGENTS.md` §4.1, `D2-04`, `D2-22`).
2. **Không nới ngưỡng** (`AGENTS.md` §4.4): không tăng `WATCHDOG_SECS = 600`, không tăng `MAX_OBJECTS`/`MAX_TCBS`/`MAX_MAPPINGS` của Mission, không tắt/bỏ ca test nào.
3. **0 `unsafe` mới ngoài 5 vùng đóng** (`boot/`, `kernel/vifast-plat-*`, `user/runtime/`, `lib/vifast-sync/`, `lib/vifast-objmem/` — `D2-17`); mọi crate mới trong `user/` hoặc `lib/` phải gắn `#![forbid(unsafe_code)]`.
4. **0 phụ thuộc ngoài mới** ngoài [`../deny.toml`](../deny.toml) (`D2-21`); kiểm `./bin/vifast licenses --check`.
5. **5 luật cấu trúc (`./bin/vifast rules`)**: R1 ≤ 1.500 dòng/tệp; R2 0 `cfg(target_arch)` ở `vifast-core`/`lib/`; R3 header `SPDX-License-Identifier` ở 5 dòng đầu; R4 0 phụ thuộc v1; R5 R5/NTFS filename hợp lệ.
6. **Kỷ luật lỗi & commit**: mọi lỗi logic có test đỏ-trước (`D2-05`); hồi quy ⇒ revert trước (`D2-03`); commit theo chuẩn `[KT-###] <tóm tắt>`; cập nhật `agent/STATE.md`, `agent/NOW.md`, `agent/QUEUE.md` và push ngay khi xanh.
