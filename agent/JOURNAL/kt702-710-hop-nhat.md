# Nhật ký wave 2/3 đêm — KT-702, KT-705, KT-706, KT-708, KT-710

- `KT-702` (`4acce78f`): `--disk/--disk-blocks/--snapshot`, seed 96 block tất định (sha `287ea1a4…`),
  mỗi boot bản sao, master `unchanged=1`; đo **28/28 ok**, ca âm `wrong-expect` exit 3; checker 28 ca.
- `KT-706` (`194419c8`): ảnh **không shell** (sha `ca2e9c0a…`) ⇒ `ok=0`, `not_ok=28`, `khong_co_shell=28`,
  **exit 5**; runner `--negative no-shell`, checker 35 ca.
- `KT-705` (`06a6cd43`): N2 `t26.sh` seed + `-snapshot`, marker hiện hành, **50/50 boot PASS**, seed sha
  không đổi, `inputs=b749dd93 dirty=0`.
- `KT-708` (`3724df97`): N1 mô hình 4 ca + 2 đột biến đỏ (revert sạch), giữ MỘT PHẦN (x86 K5′);
  N7 ĐẠT (strict 0 lỗi, selftest 461 ca, kt151/154/155/159 xanh).
- `KT-710` (`8a11de33`): T2 run14 đỏ `product-smp` do AP chèn tiền tố ` code=` làm hỏng neo `^` của dòng
  tlb (không phải thiếu shootdown) ⇒ `T-INFRA`; sửa riêng `tlb_line` + `--check-log`, ca âm split/unarmed,
  live **34/34**, 0/70 tái lập.
- T2 run15 đỏ `git-guard R5` vì máy còn **3 worktree** (đếm 3→4) ⇒ `T-INFRA`; đã release hết trước T2 #16.
- K6: **18 ĐẠT / 2 MỘT PHẦN / 1 KHÔNG / 1 N/A**; còn `C6`, `N1`, `N3` (K7). K6 vẫn KHÔNG ĐẠT.
