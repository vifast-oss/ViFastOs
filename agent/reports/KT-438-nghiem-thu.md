# `KT-438` — đo `Call` chặn cho `fs.vidl`

**Trạng thái**: DONE phần đo (`D2-303`); **giữ bounded** làm mặc định.

## Đã làm

- Client có `IpcMode::{Bounded, Blocking}` + `IpcStats` (calls/turns) và ca âm ngân sách có tên.
- Đo thật: `Call` trả `BadReply` vì rig `proc_fs_srv` **thiếu `Reply` cap** (U-mode không tự tạo
  được `Reply`); request vẫn được server thi hành nhưng client không nhận kết quả.
- Đo chi phí lượt: ngân sách hai nghìn lượt tương đương khoảng ba phẩy ba tới ba phẩy chín mili
  giây mỗi lượt trong QEMU; ca âm `TimedOut` có tên, boot chạy tiếp.

## Bằng chứng

```text scope=kt438-2026-12-05/u1b.log
# fs: ipc stats mode=blocking calls=1 turns=0 err=BadReply no_reply=1 ok=1
```

## Hướng mở

Cấp `Reply` cap cho rig `fs` như `NS_REPLY_SLOT` và cho namesrv báo hiệu khi `blk` đăng ký; khi đó
bật `IpcMode::Blocking` chỉ là một dòng.
