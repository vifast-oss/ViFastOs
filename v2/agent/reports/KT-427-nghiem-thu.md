# `KT-427` — tái neo 2 đột biến U-mode (`df`, `net-one-caller`)

**Trạng thái**: DONE. Merge `4d2fa5de`.

## Đã làm

| Hạng mục | Kết quả |
|---|---|
| `mut-df-round-up` neo lại vào `fssrv::statfs` (làm tròn **lên** tổng block) | `KILLED` |
| `mut-net-one-caller` neo lại vào `netsrv::SocketServer::open` (giả định một caller) | `KILLED` |
| 2 suite host mới (`user-fssrv-host`, `user-netsrv-host`) | chấm đúng test crate |
| 2 test bắt được (chỉ thêm test, không đổi logic) | `total == 8162`; hai badge mở song song |

## Bằng chứng

```text scope=kt427-2026-12-04/mutants.log
# mutants: chạy=41 killed=41 survived=0 wrong-reason=0 stale=0 chưa-nối=0
```

## Vì sao đúng chỗ

- `df` nay chạy U-mode: shell → `OP_STATFS` → `fssrv::statfs` (trước ở `proc_fs` đã xoá). Đột biến làm
  `total` lệch; test host pin giá trị đúng ⇒ đỏ.
- `net-one-caller`: `netsrv` giữ bảng phiên `[Option<Session>; 4]` + `open` theo badge; đột biến từ chối
  badge thứ hai ⇒ ca hai badge song song đỏ (test cũ chỉ dùng một badge nên không phủ).
