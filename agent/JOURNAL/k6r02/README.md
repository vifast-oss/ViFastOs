# K6R-02 — đo parity trên HEAD (2026-12-10 16:56 JST)

- Lệnh: `bash test/parity/run.sh` (mode transcript) trên HEAD `dfef2757`, `dirty=0`.
- Kết quả máy: `total=28 ok=4 deferred=0 active=28`, `not_ok=24`, exit 3.
- Phân tích: ảnh `product-shell` hiện chỉ chạy 7 lệnh `help/echo/ps/wait/kill/exit` trong
  `proc_demo` (`# shell: up cmds=help/echo/ps/wait/kill/exit`); 4 lệnh khớp spec, 24 lệnh còn lại
  (cd/pwd/time/ls/cat/mkdir/rm/mv/ln/stat/sync/truncate/fsck/free/df/uptime/uname/run/runfs/…)
  **không có trong đường demo của ảnh này**. Đây là **khoảng trống năng lực**, không phải lỗi
  runner — nhưng cũng có nghĩa **tuyên bố parity 28/28 không có bằng chứng** trên HEAD.
- Bằng chứng nguyên văn: `parity-run-20261210.log` (stdout/TAP) + `boot-kt77a-20261210.log`
  (log boot QEMU, 7 dòng `# shell: …`).
- Việc phải làm (K6R-02/KT-688): hoặc thu hẹp `spec/v1-parity.toml`/claim theo năng lực thật
  (**không** sửa `spec/` khi chưa được duyệt — cần Agent 0), hoặc bổ sung lệnh vào shell U-mode
  theo từng task nhỏ; thêm bước cổng fail-closed để không tái diễn "28/28 trong commit message".
