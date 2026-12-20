# Edge TLS dev preview + loopback guard (KT-867)

**Ngày:** 2026-12-20 · **Task:** `KT-867` · **Phạm vi:** host-only, **dev preview**; **0 dòng TLS trong
guest/`termsrv_desktop.elf`** (TLS ngoài ELF), 0 dependency Rust mới. Mô hình tin cậy đầy đủ ở
[`../hien-trang/05-ui-gateway.md`](../hien-trang/05-ui-gateway.md) §4; nhật ký bằng chứng ở
[`../../agent/JOURNAL/kt867-tls-edge-20261220.md`](../../agent/JOURNAL/kt867-tls-edge-20261220.md).

## 1. Cảnh báo trước khi dùng

* **Dev preview, không phải sản phẩm phòng thủ.** Edge là thành phần **bán tin cậy**, **không phải
  nguồn thẩm quyền**: nó chỉ terminate TLS rồi chuyển tiếp nguyên văn byte. Nó **không** quyết
  actor/scope/Confirm/audit, **không** mint/thu hồi token, **không** ghi `audit.log`/anchor store,
  **không** log header/query/token, **không** thêm/sửa `Authorization`/`Sec-WebSocket-Protocol`/
  `role`/`id`/`token`. Guest `/ws` vẫn xác thực token + policy + lease + audit như cũ.
* **Chứng chỉ self-signed** sinh ephemeral bằng `openssl` trong thư mục tạm; **không commit khoá
  riêng tư**. Trình duyệt sẽ cảnh báo; chỉ bỏ qua cảnh báo trên máy dev.
* **Host root/TLS termination thấy traffic và token** (v0.1 chấp nhận): token ephemeral theo
  `TTL`/`revoke` của Local trong guest; reboot guest làm mất registry (token chết).
* **v0.1 không có TLS trong guest.** `termsrv_desktop.elf` không link TLS stack; edge nằm ngoài ảnh
  và ngoài launcher sản phẩm (`tools/uigw-desktop.sh` vẫn chỉ gọi `vifast-uigw static` loopback).
* **Token chỉ ở bộ nhớ tab Web** (nhập trong Web, gửi qua subprotocol/Bearer); **không** query
  `?role=`/`?token=`, không localStorage. Edge không thay đổi điều đó.
* **Không tuyên bố tamper-proof:** host root/edge bị chiếm thì thấy/sửa được traffic của phiên đó;
  anchor store/verifier (`audit-verify`) do launcher/CLI host quản riêng, **không** do edge ghi; head
  audit (tag boot) phát qua serial, **không** đi qua edge.

## 2. Chạy thử

```bash
# 1) Self-signed ephemeral trong thư mục tạm (KHÔNG commit key)
mkdir -p /tmp/vf-edge-cert
python3 tools/uigw-edge.py --gen-cert /tmp/vf-edge-cert

# 2) Host tĩnh loopback: config.js trỏ Web tới wss:// qua edge (không query)
./target/debug/vifast-uigw static --bind 127.0.0.1:8787 \
    --ws-url wss://127.0.0.1:9443/ws &

# 3) Edge TLS trước static host + guest WS (QEMU hostfwd 127.0.0.1:18080 → guest:8080)
python3 tools/uigw-edge.py --bind 127.0.0.1:9443 \
    --static 127.0.0.1:8787 --ws 127.0.0.1:18080 \
    --cert /tmp/vf-edge-cert/edge-cert.pem --key /tmp/vf-edge-cert/edge-key.pem

# 4) Mở https://127.0.0.1:9443/ (bỏ cảnh báo self-signed trên máy dev), nhập token Agent/Remote
#    do Local cấp trong guest (Alt+P Agent / Alt+O Remote / Alt+T Remote ngắn / Alt+R thu hồi).
#    Web mở wss://127.0.0.1:9443/ws với Sec-WebSocket-Protocol: vifast-ui, vifast-token.<token>.
```

Dev loopback không TLS (chỉ loopback; non-loopback bị từ chối **trước khi bind**):

```bash
python3 tools/uigw-edge.py --bind 127.0.0.1:9443 \
    --static 127.0.0.1:8787 --ws 127.0.0.1:18080 --no-tls
```

CLI/Agent có thể dùng `Authorization: Bearer vf1_…` qua edge (edge forward nguyên văn).

## 3. Loopback guard (host)

* `vifast-uigw static` (đường sản phẩm) và dev `serve`/`hub`/`hub --desktop-relay`: **chỉ** bind
  loopback (`127.0.0.1`, `[::1]`, `localhost` ⇒ `127.0.0.1`); `0.0.0.0`, `::`, `192.0.2.1`, hostname
  lạ ⇒ **từ chối trước `TcpListener::bind`**, exit khác 0, không có listener nào. Mặc định mọi chế
  độ là loopback.
* Edge: HTTP/WS trần (`--no-tls`) **chỉ loopback**; non-loopback cần `--cert/--key` (TLS).
* `Actor::Local` **không bao giờ** tới từ mạng: Web/WS không có `?role=local` (guest từ chối 403);
  đường sản phẩm chỉ có guest WS token + host static; hosted `role=local` chỉ còn trong dev test
  ngoài đường sản phẩm (chặn bởi `tools/check-product-path.py`).

## 4. Trần an toàn của edge

| Cờ | Mặc định | Vượt trần |
|---|---|---|
| `--max-header` | 16384 B | 431/đóng, không tới upstream |
| `--max-body` | 65536 B | 413, không tới upstream |
| `--max-frame` | 65536 B | đóng hai đầu, không forward frame |
| `--max-response` | 1 MiB | dừng copy, đóng |
| `--io-timeout` / `--handshake-timeout` | 300 s / 6 s | đóng kết nối (đọc mỗi hướng; im lặng một hướng quá hạn ⇒ đóng) |
| `--max-conns` | 64 | 503 |

Test host (`tools/test-uigw-edge.py`, 0 QEMU) và QEMU (`test/boot/kt867-tls-edge.sh`) cùng bằng
chứng trong [`agent/JOURNAL/kt867-tls-edge-20261220/`](../../agent/JOURNAL/kt867-tls-edge-20261220/).
