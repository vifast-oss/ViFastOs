# KT-699 — đóng: race helper monitor (soak aarch64) + nightly --all 10/10

- Triệu chứng: `nightly --all` @44900a2d và `--soak` @b7e6d0f9 đều cắt ở soak aarch64; probe `rc=126`,
  log boot đầy đủ 39/39 TAP + `# conf image:` + halt; `qemu-guard.log` ghi `rc=126 ext_sig=0 killer=none
  secs=0.0`; `kbd-0.txt` ghi `i=0 fail reason=connect-2`.
- Gốc: `boot_keys()` khởi động helper `monitor-sendkey.py` **sau** `qg_start`; QEMU boot nhanh, thoát và
  xoá socket monitor trước khi helper connect (ENOENT) ⇒ `rc=126` dù boot sạch.
- Sửa (`7684e93a`): helper chạy trước `qg_start` (retry connect 2 s; chỉ nối khi QEMU tạo socket);
  không đổi ngưỡng (2 s connect, 5 s ready, timeout qg giữ nguyên).
- Kiểm chứng: `soak-aarch64.sh` **1000/1000 PASS**, wall **612 s**, `BUILD_ID=749f7e75…`;
  `nightly --all` @7684e93a **PASS 10/10** — L1 1421 s, Miri 1787 s, mutants 3406 s (41/41),
  soak 164/395/817/816 s, product 16/14/16 s; log 10 bước + manifest + summary (`# build:`) trong
  `agent/JOURNAL/nightly/nightly-20261211-013905-7684e93a/`.
- K6: `G4` nâng ĐẠT; `G2` vẫn 4/28; `G6` KHÔNG; `C8` MỘT PHẦN; K6 vẫn KHÔNG ĐẠT trên HEAD.
