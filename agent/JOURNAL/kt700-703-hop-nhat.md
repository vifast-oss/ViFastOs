# Nhật ký batch tối 1 — KT-700 (G2/G3), KT-703 (C5), vá P1 checker G6

- `KT-700` (`ed18a5bf`): dựng `product-all`, đo `--mode serial --image product --send-delay-ms 3000
  --timeout-ds 400` ⇒ **16/28 ok**, 12 đỏ đều nhóm FS vì runner **chưa có `--disk`** (không `-drive`),
  không phải thiếu lệnh; ca âm `wrong-expect` **exit 3** (`not_ok=28`). Baseline/README đính chính
  ảnh (trước đo `ktest-proc`/transcript); docs một nguồn số; checker 24 ca.
- `KT-703` (`f8ca3ee1`): host đọc inode thô ⇒ single+double khác 0, root double trỏ 4 bảng L2,
  truncate sạch; QEMU `product-all` **8/8 TAP** đọc tệp **307200 B**, fsck sạch; chạy lại cây sạch
  `dirty=0` (`a7d0f97a`). Ngưỡng double thật là **70656 B** (recon ghi ~261 KiB là sai).
- Audit độc lập: P1 thiếu needle `ktest`/`TAP_TESTS`, thiếu plan suite, so khớp hoa/thường ⇒ vá
  `D2-351`, selftest **23 ca**; `product-riscv64` chạy lại ảnh thật **76/76**, `forbidden=0`.
- T2 run13: lần đầu bị **pre-flight chặn** vì rerun C5 làm bẩn 2 tệp tracked; commit bằng chứng rồi
  chạy lại ⇒ **PASS 94/94**, wall **1423,9 s**, `@a7d0f97a`.
- K6: **14 ĐẠT / 6 MỘT PHẦN / 1 KHÔNG / 1 N/A**; chưa ĐẠT: G2, G3, C6, N1, N2, N3, N7.
- Tiếp: nightly #2, `KT-702` runner `--disk`, `KT-705` N2, `KT-708` N1/N7, `KT-709` bảng + bàn giao.
