# 08. Lịch sử kế hoạch U1 → U3 và bài học chắt lọc

> Trang này chắt phần còn giá trị từ kế hoạch `D2-373` và nhật ký cũ trước khi lưu trữ.
> Toàn văn kế hoạch ở tag **`docs-archive-2026-12-18`**:
> `git show docs-archive-2026-12-18:docs/KE-HOACH-OS-CO-BAN-GIAO-DIEN.md`.
> Hiện trạng từng tầng: [`00`](00-kien-truc-va-crate.md) → [`07`](07-lich-su-v1-v2.md).

## 1. Kế hoạch `D2-373` (đã DONE)

Mục tiêu: từ microkernel + gateway hosted đi tới **hệ điều hành cơ bản dùng được qua giao diện**,
theo 3 chặng. Mọi mở rộng kernel chỉ áp dụng cho **`profile-general`**; Mission `StaticStore`
giữ **0 đổi byte**; thay đổi `spec/` phải có `APPROVED` riêng của Agent 0.

| Chặng | Kết quả |
|---|---|
| **U1** — Web Desktop trên đĩa bền (`./bin/vifast ui os --disk os.img`) | `KT-820..KT-824`: launcher đĩa bền, workspace guest sạch, File Manager `cd`/`..`/tạo/mở/lưu/đổi tên/xoá, bảng `System` (`uname`/`uptime`/`date`/`free`/`df`) + `Sync`/`Reboot`/`Shutdown`, `Apps`/`kill`; e2e 2 boot cùng đĩa 18/18; 0 dòng `kernel/`, 0 dòng `spec/`. |
| **U2** — OS đa tiến trình & dịch vụ guest thật | `KT-740` M2/M3 (`termsrv` + shell `term.vidl`), `KT-825` (`DM-02`: `MAX_PROCS` 6→12 trên `profile-general`), `KT-826` (`DM-13`: pool spawn 4 ô, thu hồi VSpace/TCB/SC, `ps`/`kill` con), `KT-827` (`DM-14`: watchdog theo tiến bộ hoạt động, giữ `600 s`), `KT-741` (Files thật qua `fs.vidl`), `KT-742` (audit bền qua reboot trên `fssrv`). |
| **U3** — Desktop native tương tác (`product-desktop`, `./bin/vifast ui desktop`) | `KT-828` (`KeyEvent` 16 biến thể), `KT-829` (Terminal 80×24 tiếng Việt 8×16), `KT-830` (renderer đa panel/focus/Confirm/dirty-rect), `KT-831` (`user/uigw` hợp nhất Native + Web + Agent), `KT-835` (Files thật), `KT-847` (audit hash-chain SHA-256). |

Tiếp theo `D2-376`/`D2-379` mở rộng thành **U4** (chuột/cảm ứng `virtio-tablet`, Ctrl-C, Editor 512 B
+ clipboard, generation counter `fssrv`, resize terminal) và **U5** (TCP passive-open, `socket.vidl`
`listen`/`accept`, WS codec + WS trực tiếp trong guest, heartbeat/lease timeout). Trạng thái
hiện tại ở [`../../agent/STATE.md`](../../agent/STATE.md); Demand Ticket ở [`../../agent/DEMAND.md`](../../agent/DEMAND.md).

## 2. Tiêu chí nghiệm thu gốc (chắt từ kế hoạch)

- **Xong U1**: mở `./bin/vifast ui os --disk <path>`, tự có quyền ghi `Local`, tạo/sửa tệp trên đĩa
  thật, chạy `/hello.elf` hoặc `/vishell.elf`, `Reboot` và dữ liệu còn nguyên; Terminal không còn
  tệp demo giả hay khung hex rác.
- **Xong U2**: `profile-general` boot đồng thời ≥ 7 tiến trình U-mode; `spawn` lặp ≥ 2 lần không rò
  object; `ps`/`kill` tác động thật; phiên có hoạt động vượt 600 s không PANIC giả (vẫn PANIC
  fail-closed khi treo thật); audit bền qua reboot.
- **Xong U3**: một lệnh `./bin/vifast ui desktop --disk <path>` tương tác trên màn hình QEMU
  (`virtio-gpu` + `virtio-keyboard`) và đồng bộ cùng Web UI/Agent qua `vifast-ui-proto`; `desktop.sh`
  xanh trong T2.

## 3. Bài học vận hành còn hiệu lực

- **Chia làn T2 theo tài nguyên, không chia đều**: wall giảm mạnh khi `product-smp` (nhạy tải) về làn
  riêng `sau`; số đo lịch sử ở `agent/JOURNAL/ke-hoach-toi-uu-cong.md` (nguyên văn ở tag).
- **Lặp một bước khi sửa**: `./bin/vifast gate --fast --no-cache --only <id>` in `PARTIAL`, không
  bao giờ `PASS` và không dùng làm bằng chứng (`DM-10`).
- **Log QEMU có thể chứa byte `0x00`**: dùng `grep -a`, nếu không `grep` coi file là binary
  (`agent/JOURNAL/t2-50-binary-console-bai-hoc.md`).
- **Ngân sách tĩnh là hàng rào**: không nới heap 64 KiB, `MAX_INIT_PAGES`, `MAX_PROCS`; khi đổi font
  bảng glyph 16×16 phải tách Latin/CJK và tắt CJK trong ảnh guest.
- **Hợp đồng `spec/` là append-only và phải duyệt**: mỗi method thêm vào `.vidl` cần test
  đỏ-trước + `APPROVED` riêng + `vifast-idl gen`/`--check`.
- **Nợ đã biết còn mở**: `KT-732` BLOCKED (chờ Demand Ticket); `DM-17` preemption kernel
  (workaround 120 ms/action); busy-poll/CPU idle khi gateway chờ; K6 còn `N1`/`N3` MỘT PHẦN
  (`agent/BLOCKED.md`).
- **Race ảnh `kernel/target` giữa làn T2** là flake hạ tầng (`T-INFRA`): giữ log, không retry lấy
  xanh (`D2-07`).
