# DEMAND — Sổ Demand Ticket (kéo thay đổi kernel từ nhu cầu thật)

**Luật (`D2-371`)**: trừ sửa lỗi đúng đắn/an ninh, **không** mở task thêm tính năng vào `kernel/` hay `spec/` nếu chưa có một phiếu `DM-xx` ở đây được kích hoạt bởi **test đỏ-trước** từ tầng trên (Headless UI Gateway / dịch vụ `user/`).

---

## Danh mục hiện tại

| Mã | Pha | Nhu cầu thực tế | Trạng thái | Chạm `spec/`? | Ghi chú / bằng chứng |
|---|---|---|---|---|---|
| **DM-01** | G2 | Gateway/termsrv cần **spawn** tiến trình shell/app thật và lấy `pid` để `wait`/`kill` | **DONE (`KT-731`)** | Không (0-ABI) | Đã cài `proc_spawn.rs` (`SPAWN_BEGIN`/`SPAWN_REPLY`), `spawn.sh` trong T2 |
| **DM-02** | G1/U2 | Ảnh sản phẩm cần chạy đồng thời `procsrv` + `shell` + `netsrv` + `fssrv` + `namesrv` + `termsrv` + `uigw`/`gpusrv` | **ĐANG KÍCH HOẠT (`KT-825`, 2026-12-15)** | Không | `KT-739f` đã cho G1 không cần tiến trình mới; sang **U2 (`KT-825`)** kích hoạt nâng `MAX_PROCS` 6→12 `[TK]` **chỉ trên `profile-general`** (giữ Mission `StaticStore` 0 đổi byte) bằng test đỏ-trước khi chạy cùng lúc `termsrv`/`uigw` |
| **DM-03** | G2–G3 | Event stream tần suất cao (scrollback terminal, cập nhật cây) không tốn round-trip IPC mỗi event | **THEO DÕI `[GT]`** | Không | Thử ring `vifast-ring` trên `Frame` chia sẻ + `Notification` hoàn toàn ở user-space trước; chỉ đổi kernel nếu đo thấy nghẽn |
| **DM-04** | G2 | `termsrv` cần stream không chặn + đổi kích thước (resize) + tín hiệu ngắt | **THEO DÕI `[GT]`** | **Có** (`term.vidl` ⇒ A0) | `spec/protocols/term.vidl` hiện chỉ có `put`/`get` đồng bộ |
| **DM-05** | G3 | Gateway cần kiểm tra heartbeat/timeout writer lease không busy-poll | **THEO DÕI `[GT]`** | Không | Đã có `ClockRead` + timer; kiểm tra xem `Recv`/wake hiện tại có đủ mà không sửa kernel |
| **DM-06** | G3 | Files service đẩy thông báo khi tệp đổi (watcher) | **THEO DÕI `[GT]`** | Có thể (`fs.vidl`) | Ưu tiên giải ở `fssrv` user-space trước |
| **DM-07** | G4+ | TCP `listen`/`accept` trực tiếp trong OS (bỏ bridge host) | **HOÃN `[GT]`** | **Có** (`socket.vidl` ⇒ A0) | G1–G3 dùng kênh COBS qua serial tới bridge host (an toàn hơn — không expose trực tiếp ra mạng) |
| **DM-08** | Định danh | `inputs=` đổi mỗi khi crate UI đổi dù bao đóng kernel không đổi ⇒ tưởng hết hiệu lực nightly | **LÁT SONG SONG DONE (`KT-752`)** | Không | Thêm hash con `kernel-inputs=` (tập con kernel của đúng danh sách `inputs=`, tiền tố `kt-kernel-sub-v1`) ở `build-identity.sh`, in ở `# measure-key:` và `# scope:`; **không** sửa `build-rev.sh`, không tăng algo, `inputs=` giữ nguyên giá trị ⇒ nightly #10 không vỡ. Để A0 duyệt khi thay hẳn `inputs=` bằng `kernel=/image=` trên dòng `# build:` (tăng algo + viết lại câu chữ §6.3) |
| **DM-09** | Kernel (đúng đắn) | `product-smp` đỏ oan vì timeout ack TLB khi host tải cao (T2 #42/#44/#46/#47) | **DONE (`KT-769`, đóng 2026-12-15)** | Không | `KT-740` cách ly bước sang làn `sau` độc quyền (không nới ngưỡng). Gốc #1 (AP chờ không ack IPI) vá ở `KT-473c`. Gốc #2 (`KT-769`): hai đường **tự-ack** của hart gọi dùng `ACKED[me].store(seq)` ⇒ hạ ack khi hart đã ack `seq` cao hơn từ yêu cầu hart khác ⇒ người chờ `TimedOut` oan; nay mọi đường ghi qua `vifast_sync::ack_publish` (`fetch_max`) với **ba ca đỏ-trước** (đỏ trên bản `store`: 3 ca fail; xanh sau sửa: 7 ca ok) và `product-smp` 4/4 lượt `timeouts=0` trên ảnh dựng lại, rồi xanh trong T2 #78/#79. Gốc còn lại (nếu có) cần điều tra tiếp khi flake tái diễn |
| **DM-10** | Quy trình | Sửa một bước vẫn phải chạy đủ 103 bước T2 (17–29 phút) chỉ để biết bước đó xanh | **DONE (`KT-744`)** | Không | Đã cài `gate --fast --only <ids>`: đăng ký vẫn đủ bước, bước ngoài danh sách ghi `.skip`, nhãn in là `PARTIAL`/`PARTIAL-FAIL`, **không** bao giờ in `PASS`, không dùng làm bằng chứng (`D2-07`). Id lạ ⇒ đỏ ngay sau đăng ký. Đo: `--only 9999` đỏ đúng id; `--only 41` xanh một bước, `ran=1 skipped=102 failed=0` |
| **DM-12** | UI (đã đóng) | Terminal 80×24 vẽ bằng glyph **8×8** nên **không** hiện được tiếng Việt có dấu | **DONE (`KT-780`)** | Không | Đo thật: nút cổ chai là **chiều cao**, không phải bề rộng ⇒ chọn ô **8×16** (giữ 80 cột, 24 dòng × 16 = 384 px vẫn vừa 480). Bảng `FONT8X16` song song (ASCII + **68** ký tự Việt), bảng 8×8 **giữ nguyên** cho `gpu_console`; `term.rs` giải UTF-8 → mã ô `0x80..`, vẫn 1 byte/ô (đổi `u16`/ô sẽ tràn stack U-mode). Bộ chấm `term_ppm.py` đổi `CELL_H` và đọc font 8×16; `gpu.sh` 4 TAP xanh trong T2 #81; nightly #16 xanh; elf 82.272 B = 21 trang (ngân sách 23) |
| **DM-11** | Audit bền | Audit chỉ ở RAM + poll 300 ms ra tệp: hub chết giữa chừng mất entry cuối | **LÁT HOST DONE (`KT-753`)** | Không | Sink đồng bộ ở gateway-core: hub ghi JSONL + `sync_all()` **trước Ack** (bỏ poll thread); test `audit_log_survives_hub_kill9_after_ack` (WS→Ack→SIGKILL⇒ còn trên đĩa). Lát `fssrv` trong guest thực hiện tại `KT-742` (audit sống qua reboot ảnh/host mất điện); IPC `open/stat/seek/write/sync` đã đủ, không cần sửa spec |
| **DM-13** | U2 (`KT-826`) | Multi-`spawn` lặp lại có thu hồi `VSpace`/`Tcb`/`SchedContext`/slot khi con thoát, `ps`/`ps-frame` liệt kê con sống, `kill <pid>` dừng đúng con | **MỞ (U2 — chờ test đỏ-trước)** | Không (0-ABI) | `kernel/vifast-kbin-riscv64/src/proc_spawn.rs:34-40` hiện giới hạn 1 con/boot (`SLOT_SPAWN = 3`, lần 2 trả `ERR_BUSY = 14`), `ps` không liệt kê con và `kill` chỉ treo `T_VICTIM`; giải trên `profile-general`, kiểm `test/boot/spawn.sh` + T2 + `nightly` |
| **DM-14** | U2 (`KT-827`) | Watchdog theo **tiến bộ hoạt động** cho phiên tương tác dài hạn (không PANIC sau 600 s khi người dùng vẫn đang gõ/tương tác) | **MỞ (U2 — chờ test đỏ-trước)** | Không | `kernel/vifast-kbin-riscv64/src/proc_rt.rs:119,875,1496` so thời gian tuyệt đối từ lúc boot (`WATCHDOG_SECS = 600` không đặt lại khi có UART RX/input/IPC); đổi sang đo thời gian bất động, **không** nới ngưỡng `600 s`, giữ nguyên fail-closed khi treo thật |
| **DM-15** | U3 (`KT-831`) | Con trỏ chuột/cảm ứng tuyệt đối (`virtio-tablet`, `EV_ABS` + `BTN_LEFT`) trong `inputsrv` để click trực tiếp trên `product-desktop` | **THEO DÕI `[GT]`** | Không | Hoàn thiện điều hướng bàn phím (`KT-828..KT-830`) trước; chỉ mở khi có test đỏ-trước cần click chuột trên màn hình QEMU |
---

## Mẫu mở phiếu mới

```markdown
### DM-XX — <tên ngắn>
- **Lát bị chặn**: G1/G2/… — <kịch bản người dùng>
- **Test đỏ-trước**: `<đường dẫn test>` (chạy lệnh gì, đỏ ra sao)
- **Thay đổi tối thiểu**: <tệp/module, có chạm `spec/` không>
- **Tầng kiểm bắt buộc**: T1 / T2 (theo `AGENTS.md` §6.1)
```
