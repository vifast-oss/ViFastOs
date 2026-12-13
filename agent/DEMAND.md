# DEMAND — Sổ Demand Ticket (kéo thay đổi kernel từ nhu cầu thật)

**Luật (`D2-371`)**: trừ sửa lỗi đúng đắn/an ninh, **không** mở task thêm tính năng vào `kernel/` hay `spec/` nếu chưa có một phiếu `DM-xx` ở đây được kích hoạt bởi **test đỏ-trước** từ tầng trên (Headless UI Gateway / dịch vụ `user/`).

---

## Danh mục hiện tại

| Mã | Pha | Nhu cầu thực tế | Trạng thái | Chạm `spec/`? | Ghi chú / bằng chứng |
|---|---|---|---|---|---|
| **DM-01** | G2 | Gateway/termsrv cần **spawn** tiến trình shell/app thật và lấy `pid` để `wait`/`kill` | **DONE (`KT-731`)** | Không (0-ABI) | Đã cài `proc_spawn.rs` (`SPAWN_BEGIN`/`SPAWN_REPLY`), `spawn.sh` trong T2 |
| **DM-02** | G1 | Ảnh sản phẩm cần chạy đồng thời `procsrv` + `shell` + `netsrv` + `fssrv` + `namesrv` + `uigw` (+ `termsrv`/app) | **CHƯA CẦN** | Không | `KT-739f` đã cho G1 **dữ liệu có cấu trúc** từ ảnh thật **mà không** mở tiến trình: shell (người đọc console duy nhất) phát khung `Snapshot` sau bảng `ps`. Chỉ kích hoạt `MAX_PROCS 6→7` khi cần tiến trình U-mode **thường trú** (stream liên tục/resize) |
| **DM-03** | G2–G3 | Event stream tần suất cao (scrollback terminal, cập nhật cây) không tốn round-trip IPC mỗi event | **THEO DÕI `[GT]`** | Không | Thử ring `vifast-ring` trên `Frame` chia sẻ + `Notification` hoàn toàn ở user-space trước; chỉ đổi kernel nếu đo thấy nghẽn |
| **DM-04** | G2 | `termsrv` cần stream không chặn + đổi kích thước (resize) + tín hiệu ngắt | **THEO DÕI `[GT]`** | **Có** (`term.vidl` ⇒ A0) | `spec/protocols/term.vidl` hiện chỉ có `put`/`get` đồng bộ |
| **DM-05** | G3 | Gateway cần kiểm tra heartbeat/timeout writer lease không busy-poll | **THEO DÕI `[GT]`** | Không | Đã có `ClockRead` + timer; kiểm tra xem `Recv`/wake hiện tại có đủ mà không sửa kernel |
| **DM-06** | G3 | Files service đẩy thông báo khi tệp đổi (watcher) | **THEO DÕI `[GT]`** | Có thể (`fs.vidl`) | Ưu tiên giải ở `fssrv` user-space trước |
| **DM-07** | G4+ | TCP `listen`/`accept` trực tiếp trong OS (bỏ bridge host) | **HOÃN `[GT]`** | **Có** (`socket.vidl` ⇒ A0) | G1–G3 dùng kênh COBS qua serial tới bridge host (an toàn hơn — không expose trực tiếp ra mạng) |
| **DM-08** | Quy trình | Commit chỉ chạm tầng trên (UI/docs) vẫn làm `inputs=` đổi ⇒ `nightly` (~2 h) bị coi là hết hiệu lực, agent chạy lại vô ích | **THEO DÕI `[GT]`** | Không | `KT-741` đã đo được `closure-diff=0` bằng `./bin/vifast scope`; đề xuất tách `# build: … inputs=` thành **2 hash** (`kernel=`, `image=`) để máy quyết định thay vì người phán. **Cần Agent 0 duyệt câu chữ §6.3** trước khi đổi định danh |
| **DM-09** | Kernel (đúng đắn) | `product-smp` đỏ oan `# tlb timeouts=1` (smp4) khi host tải cao: T2 #42/#44/#46/#47 — mỗi lần tốn ~29 phút | **ĐỎ-RỒI `[V1:ĐO]`** | Không | `KT-740` đã **cách ly** bước sang làn `sau` độc quyền (hết flake, không nới ngưỡng). Gốc: kernel chờ ack shootdown bằng vòng spin có hạn ⇒ cần test đỏ-trước ở `sim/` (trì hoãn ack) rồi mới sửa kernel |
| **DM-10** | Quy trình | Sửa một bước vẫn phải chạy đủ 103 bước T2 (17–29 phút) chỉ để biết bước đó xanh | **DONE (`KT-744`)** | Không | Đã cài `gate --fast --only <ids>`: đăng ký vẫn đủ bước, bước ngoài danh sách ghi `.skip`, nhãn in là `PARTIAL`/`PARTIAL-FAIL`, **không** bao giờ in `PASS`, không dùng làm bằng chứng (`D2-07`). Id lạ ⇒ đỏ ngay sau đăng ký. Đo: `--only 9999` đỏ đúng id; `--only 41` xanh một bước, `ran=1 skipped=102 failed=0` |

| **DM-11** | G4 | Audit phải **bền** qua reboot/ngắt điện; hiện gateway giữ audit trong bộ nhớ, hub ghi nối ra tệp **host** | **THEO DÕI `[GT]`** | Không | `KT-739k` đã có `GET /audit` (JSONL) + `--audit-log`. Bền thật cần `fssrv` ghi append-only + `fsync`; mở khi có ca người dùng đòi audit sống sót sau reboot ảnh |
---

## Mẫu mở phiếu mới

```markdown
### DM-XX — <tên ngắn>
- **Lát bị chặn**: G1/G2/… — <kịch bản người dùng>
- **Test đỏ-trước**: `<đường dẫn test>` (chạy lệnh gì, đỏ ra sao)
- **Thay đổi tối thiểu**: <tệp/module, có chạm `spec/` không>
- **Tầng kiểm bắt buộc**: T1 / T2 (theo `AGENTS.md` §6.1)
```
