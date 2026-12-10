# K6R-04 / KT-696 — bằng chứng `test-persist` bảy pha

Đây là log **nguyên văn** của một lượt chạy thật trên nhánh `task/k6r04-persist7`:

```text
bash test/boot/persist-umode.sh --phases 7
```

- TAP đầy đủ: `../k6r04-persist7.log` (63 dòng `ok`, kết thúc `1..63`, exit 0).
- Tám log khách `b1.log` … `b8.log`: mỗi boot một tiến trình QEMU mới; các dòng `# fs: mount ok`,
  `# shell: write|cat|truncate|mv|rm|sync|fsck`/`fs loi code=5` là bằng chứng trong khách.
- Tám log host `b1.host` … `b8.host`: `vifast-fsutil get` so **từng byte** + `fsck` trên chính ảnh
  đĩa, độc lập kernel (`match=1`, `clean=1`).
- `summary.txt`: tám PID QEMU khác nhau (`pids=8 pids_distinct=8`).
- `kt696-persist7.tap`: transcript TAP do runner ghi.

Log được chép từ thư mục log của lượt chạy
`/var/folders/jp/05hgrzxj65bgh355l2zs2zz80000gn/T/kt422c-persist/phases` (thư mục tạm trên máy đo);
chỉ chuẩn hoá CRLF→LF cho sạch diff, **không** đổi ký tự nào khác. Ảnh đĩa `disk.persist7.img`
**không** chép vào repo (bằng chứng byte nằm ở `b*.host` + log khách).
