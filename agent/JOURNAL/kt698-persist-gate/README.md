# KT-698 — bằng chứng `persist bảy pha` trong bước T2

Đây là log của **một lượt chạy thật** trên worktree `/private/tmp/vifast-wt/2`, base `ea406c64`:

```text
bash test/boot/persist-umode.sh --phases 7
```

Lượt chạy này dùng đúng lệnh mà bước **id 98** (`step_persist_phases`, làn `sau`) gọi trong
`gate --fast`; chạy trực tiếp để đo thời gian bước (task chỉ chạy T1).

- TAP đầy đủ: [`../kt698-persist-gate.log`](../kt698-persist-gate.log) — 63 dòng `ok`, dòng cuối
  `1..63`, `checks=63 fails=0 boots=8 pids=8 distinct=8`, exit 0, `real 49.22`.
- Tám log khách `phases/b1.log` … `phases/b8.log`: mỗi boot một tiến trình QEMU mới; các dòng
  `# fs: mount ok`, `# shell: write|cat|truncate|mv|rm|sync|fsck` / `# shell: fs loi code=5` là
  bằng chứng trong khách.
- Tám log host `phases/b1.host` … `phases/b8.host`: `vifast-fsutil get` so **từng byte** + `fsck`
  trên chính ảnh đĩa, độc lập kernel (`match=1`, `clean=1`, `err=NotFound` cho tên phải vắng).
- `phases/summary.txt`: tám PID QEMU khác nhau.
- `phases/kt696-persist7.tap`: transcript TAP do runner ghi.
- `kt422c-image-build.log` / `kt422c-fsutil-build.log`: build bên trong runner (log của chính
  lượt chạy này; runner **rebuild** ảnh `product-all` dù đã pre-warm — xem journal §3.3).

Ảnh đĩa `phases/disk.persist7.img` (4 MiB) **không** chép vào repo; bằng chứng byte nằm ở
`phases/b*.host` + log khách, giống cách lưu của KT-696. Log chép vào repo đã chuẩn hoá
CRLF→LF và bỏ khoảng trắng cuối dòng; không đổi ký tự nào khác.
