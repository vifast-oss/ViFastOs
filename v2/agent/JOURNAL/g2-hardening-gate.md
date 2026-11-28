# G2 — nối `hardening-max.sh` vào cổng (2026-11-28)

- **Audit test 2026-11-28, G2 (CAO)**: `v2/test/boot/hardening-max.sh` (KT-418c) là **nơi duy nhất**
  pin `cs=0x23`/`ss=0x1b` và kiểm SMEP/SMAP/PAN thật, nhưng không cổng nào gọi — chỉ có miễn trừ tạm
  thời trong `check-selftest-wiring.py`; T2 xanh kể cả khi `-cpu max` hỏng.
- **Nhánh**: `task/g2-hardening-gate` @`9541e866`, merge `95d9a089`, HEAD bằng chứng `09e69e4a`.
- **Thay đổi**:
  - Bước **86** `v2 check` (làn F, 0 QEMU): `hardening-max.sh --selftest` — 25 ca dương/âm; được cộng
    vào kết luận `check` qua `lane_failed 86`.
  - Bước **87** `gate --fast` (làn `sau6`): chạy hai leg QEMU `-cpu max`; thêm vào `V2_T2_ONLY_STEPS`
    ⇒ T1 bỏ đúng 15 bước.
  - `CHECK_STEPS_EXPECTED` 50→51; `GATE_FAST_EXTRA_EXPECTED` 31→32; `T2_ONLY_STEPS_EXPECTED` 14→15.
  - Xoá miễn trừ trong `check-selftest-wiring.py`.

## Bằng chứng

| Phép kiểm | Kết quả |
|---|---|
| T0 `v2 check` @`9541e866` | **PASS**, TỔNG check 114664 ms; bước 86 `25/25 ca` (2576 ms) |
| T1 `gate --dev` @`9541e866` | **PASS** `84/69/15/0`, 704 s (21:59:57–22:11:41 UTC); bước 87 bỏ đúng (skip 15) |
| T2 `gate --fast` @`09e69e4a` (cây `95d9a089` + docs) | **PASS** `83/83`, 771,9 s (22:27:40–22:40:35 UTC); bước 87 `QEMU hardening -cpu max` **95188 ms** XANH; bước 86 `2450 ms` XANH |

## Hai lượt T2 không đo được (trung thực)

1. **22:11:50** — pre-flight **từ chối** vì cây bẩn tracked (`STATE.md`, `STATUS.md` chưa commit):
   không chạy bước nào, không phải đỏ cổng.
2. **22:19:06** — chạy 101 s rồi **FAIL luật máy K6** (`E1_NUMBER_OUTSIDE`, 99 lỗi) do báo cáo
   `reports/TONG-KET-2026-11-28.md` mới vi phạm luật số KT-80 (số đo ngoài khối `scope=`). Đây là
   lỗi **tài liệu**, không phải mã; đã xoá báo cáo (nội dung nằm ở STATE/journal) rồi chạy lại.
3. **22:27:40** — lượt đo thật: PASS như bảng trên.
