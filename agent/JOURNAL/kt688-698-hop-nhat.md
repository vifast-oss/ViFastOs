# Nhật ký hợp nhất batch 4 — KT-688, KT-689, KT-698

- Base `ea406c64`; 2 nhánh (KT-688/689 cùng nhánh; KT-698 riêng).
- `KT-688`+`KT-689` (`3573a0f5`): baseline parity `known-gap` 4/28 + checker 17 ca (bước 98);
  build-identity checker 16 ca (bước 99) + `nightly-report.py` phát `# build:`; CHECK 57.
- `KT-698` (`1b862e7a`+`06643bd2`): persist bảy pha thành bước T2 id 100, làn `sau`; EXTRA 37;
  T2 94 bước; +49 s. Trùng id 98 với bước check KT-688 đã bị T2 run8 bắt (D2-235(5)) → đổi 100.
- T2 run9: đỏ **đúng một** bước `selfbreak` luật 2 (đối chứng dương báo `E2_LOG_NOT_COMMITTED`
  hàng loạt trên bản copy). Chạy độc lập `bash test/rules/selfbreak.sh` ⇒ 5/5 PASS ⇒ phân loại
  **T-INFRA-1**; retry **một lần** (D2-07) ⇒ T2 run10 **PASS 94/94**, wall 1364,2 s.
- K6: `C8` MỘT PHẦN (bảy pha có cổng, double-indirect ở C5); `G2` KHÔNG; `G6` KHÔNG; K6 vẫn KHÔNG ĐẠT.
- Kế: `nightly --all` trên cây chốt + bằng chứng + bàn giao trước 09:50 JST.

## 5. Nightly cuối (bằng chứng thật, kể cả ĐỎ)

- `nightly --all` @44900a2d: L1-full 1416 s PASS, Miri 1789 s PASS, mutants 3394 s PASS (41/41),
  soak riscv64 166 s PASS, **soak aarch64 FAIL** (rc=3, probe rc=126, 13 s) ⇒ cắt 5/10; log 5 bước
  + manifest + summary đã commit.
- `nightly --soak` @b7e6d0f9: riscv64 163 s PASS, **aarch64 FAIL cùng chữ ký** (14 s) ⇒ tái hiện;
  mở `KT-699`, **không** tuyên bố nightly đạt, không nới ngưỡng.
- Ứng viên nghiệm thu vẫn là **T2 94/94 @06643bd2**; bàn giao trong `agent/JOURNAL/ban-giao-20261211.md`.
