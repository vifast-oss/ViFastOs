<!-- SPDX-License-Identifier: MIT OR Apache-2.0 -->
# Q-7 — phủ SMP tới trần hart trên `product-smp` (test-only)

**Trạng thái**: xong, đã commit (`12ff10a6`). Chỉ sửa `test/boot/product-smp.sh` + `agent/`.
Số đo và log đầy đủ: [`agent/JOURNAL/q7-smp8.md`](../JOURNAL/q7-smp8.md), [`agent/JOURNAL/q7/`](../JOURNAL/q7/).

## Kết luận

- **Trần S-mode đạt**: mọi hart DTB có mặt đều online; mask `started` phủ hết hart phụ; ba lượt
  boot chọn boot hart khác nhau nên runner suy kỳ vọng `started` từ `present` và boot hart.
- **Trần U-mode giữ nguyên**: `u_harts` bằng trần thiết kế cũ (một hart phụ vào `run_hart`), không
  tăng theo số hart S-mode. Kỳ vọng cho ca mới đặt đúng số đo, không đặt bằng mong muốn.
- **Ca mới**: ma trận `-smp` thêm mốc trần; TAP kiểm `harts`, `present`/`online`, `absent`,
  `timeout`, `started`, dòng shell, ca chặn giả định `u_harts` vượt trần, và fan-out TLB
  (`acks` bằng `targets`, bằng số hart phụ nhân `shootdowns`).
- **PASS**: runner đầy đủ (gồm ca âm) xanh; log trong journal.

```text scope=agent/JOURNAL/q7/smp8.log
# smp: boot=5 harts=8 present=0xff online=0xff started=0xdf absent=0x0 timeout=0 dtb=0x87e00000 dtb_magic=1 base=0x80400000 stride=0x1d000
# smp: u_harts=2 switch=1 u_timer=3058 preempt=37 ret=36 refuse=0 next=118
# tlb: remote=1 shootdowns=45 targets=315 tlb_shootdown_acks=315 timeouts=0 busy=0
```

```text scope=agent/JOURNAL/q7/run-green.log
# product-smp: checks=56 fails=0
```

## Flake lượt chạy đầu (T-INFRA)

Lượt đầu đỏ vì procsrv trên hart phụ chèn tiền tố vào dòng `# smp:` (lớp `KT-710`), không phải
thiếu hart. Sửa đúng cách cũ: đọc dòng bằng chứng **không neo** đầu dòng; ngưỡng giữ nguyên;
chấm lại log cũ xanh, lượt chạy lại xanh.

## Chứng minh phép kiểm có răng (không QEMU)

`--check-log` trên log đột biến: thêm tiền tố trước dòng `u_harts` → xanh (đúng ca đã chữa);
`u_harts` vượt trần → ĐỎ; `harts`/`online`/`started`/`acks` sai → ĐỎ; xoá dòng `u_harts` → ĐỎ;
xuống dòng giữa `u_harts` và `switch` → ĐỎ (fail-closed). Chi tiết trong journal.

## Giới hạn / nợ

- Trần U-mode là thiết kế hiện tại; nâng lên cần sửa phân bổ home/`run_hart` trong kernel — ngoài
  phạm vi task test-only, không tự nới ngưỡng.
- Byte chèn **giữa** dòng bằng chứng vẫn làm đỏ (gốc ở kernel chưa bọc cả dòng in cuối); nợ đã ghi
  ở `KT-710`.
- T2 dài thêm một boot trần; gate đếm **bước**, không đếm TAP.
