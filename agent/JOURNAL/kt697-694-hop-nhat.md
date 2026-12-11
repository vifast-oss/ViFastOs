# Nhật ký hợp nhất batch trưa — KT-697, KT-694

- Base `86f51395`; 2 nhánh song song (slot 1, 2), 0 chồng tệp.
- `KT-697` (`dfaa0ab8`): `tools/check-product-image.py` theo `D2-348` — lớp CẤM (`# harness`, `not ok`,
  `# TAP `, `# ktest`, kế hoạch `1..*`) = 0; bắt buộc đúng một `TAP version 13` + `ok 1 - k3 boot` +
  `# k3 image=product`; trace vận hành được phép; selftest 18/18, red 33/33; tích hợp
  `product-riscv64.sh`; chạy QEMU **76/76 PASS**, `forbidden=0 plans=0 boot_*=1`.
- `KT-694` (`01be48f1`): `AssignAt`/`select_assign_at`/`relocate_to_window64` + `bar_assign_base_kind`/
  `init_for_at_bars`/`assign_at_base`; BAR64 dùng cửa sổ 64 runtime, vắng ⇒ fail-closed; BAR32 giữ cũ;
  5 ca mới (27/27), plat-common 151/151; QEMU product/input/gpu/rng PASS.
- T2 run11: đỏ **đúng** 1 bước luật số (report KT-694) → chuyển số sang JOURNAL, không nới luật;
  **T2 run12 PASS 94/94**, wall **1435,3 s**, `@3c576de8`.
- `KT-695` đóng **qua** KT-697/D2-348 (runner 23-marker không hợp nhất; phát hiện giữ trong `k6r05-*`).
- K6: `G6` và `G4` ĐẠT; `G2` vẫn 4/28; `C5/C8` MỘT PHẦN; K6 vẫn KHÔNG ĐẠT.
- Kế hoạch đêm: `/tmp/plan-to-morning.md`; mốc bàn giao **09:50 JST 12/12**.
