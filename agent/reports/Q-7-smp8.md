<!-- SPDX-License-Identifier: MIT OR Apache-2.0 -->
# Q-7 — phủ SMP tới 8 hart trên `product-smp` (test-only)

**Trạng thái**: xong phần test, đã `git add`, **chưa** commit. Nhánh `task/q7-smp8`, worktree
`/private/tmp/vifast-wt/1`, base `fef6c80e`. Chỉ sửa `test/boot/product-smp.sh` + ghi
`agent/JOURNAL/q7-smp8.md`, `agent/JOURNAL/q7/`, `agent/reports/Q-7-smp8.md`; không sửa
`kernel/`, `lib/`, `user/`, `spec/`, `agent/{QUEUE,DECISIONS,STATE,BLOCKED}.md`; không chạy T2.
Số đo và log đầy đủ: [`agent/JOURNAL/q7-smp8.md`](../JOURNAL/q7-smp8.md) và
[`agent/JOURNAL/q7/`](../JOURNAL/q7/).

## Kết luận

- **Trần S-mode 8 hart ĐẠT**: `present`/`online` đủ `0xff`, `absent=0`, `timeout=0`; `started` là
  7 hart `hart_start` còn lại (boot hart đã `STARTED`, ngoài mask). Ba lượt boot `-smp 8` cho ba
  boot hart khác nhau (3 / 0 / 5) nên runner **suy** `started` kỳ vọng từ `present & ~(1<<boot)`
  thay vì hardcode.
- **`u_harts` = 2, không phải 8** — giới hạn **thiết kế** của `KT-473c`: chỉ **một** hart phụ
  (`procsrv_ap_hart()`, `proc_rt.rs:73-91`) vào `run_hart`; boot hart + một AP xuống U-mode là
  trần hiện tại với mọi `-smp >= 2` (`proc_rt.rs:250-263` pin home cho phần còn lại về boot hart).
- **Kỳ vọng đặt cho `-smp 8`**: `u_harts >= 2` như `-smp 2/4` (không `>= 8`), `switch >= 1`,
  `refuse = 0`; cộng 8 TAP mới: `harts=8`, `present=online=0xff`, `absent=0 timeout=0`,
  `started` = 7 hart, `# product shell: harts=8`, ca chặn giả định `u_harts < 8`, và fan-out TLB
  `acks == 7 * shootdowns`, `targets == acks`. Đây là bằng chứng 8 hart **tham gia thật**.
- **PASS**: `bash test/boot/product-smp.sh` → `# product-smp: checks=56 fails=0`, exit 0. Tổng
  56 = 36 chỉ tiêu cũ + 20 của ca `-smp 8`; header/usage/`--check-log` đã cập nhật.
- Lượt chạy đầu **ĐỎ** vì flake đo đã biết (lớp `KT-710`) ở `-smp 4`, không phải do ca 8 hart;
  đã chữa **không nới ngưỡng** (xem dưới), chấm lại log cũ xanh, lượt chạy lại xanh.

## Số đo `-smp 8`

Đo **trước** khi sửa script (log `agent/JOURNAL/q7/smp8-measure-prec.log`, nguyên văn — lưu ý dòng
tlb bị hart khác chèn tiền tố `c: `, đúng lớp `KT-710`):

```text scope=agent/JOURNAL/q7/smp8-measure-prec.log
# smp: boot=3 harts=8 present=0xff online=0xff started=0xf7 absent=0x0 timeout=0 dtb=0x87e00000 dtb_magic=1 base=0x80400000 stride=0x1d000
# smp: u_harts=2 switch=1 u_timer=3090 preempt=36 ret=35 refuse=0 next=# pro118
c: # tlb: remote=recv exit pid=1 shootdowns=45 targets=315 tlb_shootdown_acks=315 timeouts=0 busy=0
```

Lượt xanh của script (log `agent/JOURNAL/q7/smp8.log`):

```text scope=agent/JOURNAL/q7/smp8.log
# smp: boot=5 harts=8 present=0xff online=0xff started=0xdf absent=0x0 timeout=0 dtb=0x87e00000 dtb_magic=1 base=0x80400000 stride=0x1d000
# smp: u_harts=2 switch=1 u_timer=3058 preempt=37 ret=36 refuse=0 next=118
# tlb: remote=1 shootdowns=45 targets=315 tlb_shootdown_acks=315 timeouts=0 busy=0
# product halt: shell_exit=0 fault_seen=0 events=1 ps_replies=0 ps_n=0 kill_suspend=0 proc_up=1 rx_windows=5886 rx_irqs=1 rx_bytes=18 rx_late=0 ring_used=0 ring_head=1 ring_tail=1 ring_ok=1
# product-smp: checks=56 fails=0
```

Tóm tắt (giá trị đọc từ các log trên, không thêm bớt; × = phép nhân để kiểm fan-out):

| trường | giá trị | ý nghĩa |
|---|---|---|
| `harts` / `present` / `online` | 8 / 0xff / 0xff | đủ 8 hart online ở S-mode |
| `started` | 7 hart (0xf7, 0xfe, 0xdf theo boot 3, 0, 5) | 7 `hart_start` OK; boot hart đã STARTED |
| `u_harts` | 2 | trần U-mode do `KT-473c` (một hart phụ) |
| `switch` / `refuse` | 1 / 0 | preempt đổi trapframe thật, không fail-closed |
| `shootdowns` / `targets` / `acks` | 45 / 315 / 315 | 315 = 45 × 7: đủ 7 hart ack mỗi lần flush |
| `timeouts` | 0 | không trượt deadline ack |

## Vì sao không đặt `u_harts >= 8`

Kỳ vọng phải bằng số đo được, không bằng mong muốn. `MAX_HARTS = 8` là **trần S-mode** của
`plat-common`; đường U-mode hiện chỉ có boot hart + **một** hart phụ, nên trần U-mode là 2. Đổi
ngưỡng lên 8 mà không sửa kernel là đặt kỳ vọng sai và làm đỏ oan. Ngược lại, runner giữ **ca
chặn giả định** `u_harts < 8`: nếu kernel đạt 8 hart U-mode thì ca này ĐỎ, buộc người sửa đo lại
và nâng ngưỡng **có bằng chứng** thay vì âm thầm đổi. Ca âm `single-hart` cũ vẫn giữ: ảnh ép
`procsrv` về boot hart cho `u_harts=1` ⇒ phép kiểm dương phải ĐỎ (đúng ca âm).

## Flake lượt chạy 1 (T-INFRA) và cách chữa

```text scope=agent/JOURNAL/q7/run1-flake-smp4.log
# proc: recv exit pid=# smp: u_harts=2 switch=1 u_timer=2903 preempt=32 ret=31 refuse=0 next=47 cod118e=
# tlb: remote=1 shootdowns=45 targets=135 tlb_shootdown_acks=135 timeouts=0 busy=0
```

Dòng `# smp: u_harts=` **có thật** nhưng bị procsrv trên AP chèn tiền tố trước khi BSP in tiếp ⇒
neo `^` trượt. Đây là **flake đo**, không phải thiếu hart: log cùng lượt vẫn có `# tlb:` với
`shootdowns` và `acks` dương, `timeouts=0`. Sửa tối thiểu (đúng cách `KT-710` đã làm cho `# tlb:`):
đọc `# smp: u_harts=` và `# smp: boot=` **không neo**; mọi ngưỡng giữ nguyên, dòng vắng hẳn vẫn
đỏ. Chấm lại log của lượt đỏ: smp1/2/4/8 lần lượt 10/12/12/20 TAP, 0 đỏ; lượt chạy lại:
`checks=56 fails=0`.

## Chứng minh phép kiểm có răng (không QEMU)

`--check-log 8` trên bản sao `smp8.log` đã đột biến (`agent/JOURNAL/q7/mutations/summary.txt`):
chèn tiền tố trước `# smp: u_harts=` → **xanh** (đúng ca đã chữa); `u_harts=8` → ĐỎ (chặn giả
định); `harts=7` → ĐỎ; `online=0x7f` → ĐỎ; `started` sai → ĐỎ; `acks` thiếu → ĐỎ (cả
`7 * shootdowns` lẫn `targets == acks`); xoá dòng `# smp: u_harts=` → ĐỎ (fail-closed); chèn
xuống dòng giữa `u_harts` và `switch` → ĐỎ (fail-closed).

## Tệp và lệnh

- Sửa: `test/boot/product-smp.sh` — ma trận `1/2/4/8`, `check_capacity8()` (5 TAP), ca chặn
  `u_harts < 8`, fan-out TLB (2 TAP), `--check-log 8`, bỏ neo dòng bằng chứng `# smp:`, header +
  usage + bảng DoD.
- Script **không** có `--selftest`; ca âm dùng `--negative single-hart` (QEMU) + `--check-log 8`
  trên log đột biến.
- Kiểm: `bash -n` OK; `bash test/boot/product-smp.sh` (đủ ca âm) → 56/56, exit 0;
  `--check-log 1|2|4|8` trên bốn log → 10/12/12/20, exit 0; tám ca đột biến đúng như bảng trên.

## Giới hạn / nợ

- `u_harts` tối đa 2 là giới hạn **thiết kế** hiện tại (`KT-473c`); muốn 8 hart U-mode phải sửa
  phân bổ home/`run_hart` trong kernel — **ngoài** phạm vi Q-7 (test-only) và không được tự nới
  ngưỡng.
- Byte chèn **trong** dòng bằng chứng vẫn làm đỏ (đã chứng minh bằng ca `split-line`); gốc là
  kernel chưa bọc cả dòng in cuối trong `debug_lock_do` — nợ đã ghi ở `KT-710`.
- `bin/lib/steps_gate.sh:90` (comment bước 93) còn ghi `-smp 1/2/4`, ngoài phạm vi tệp được sửa
  của Q-7 — đề nghị lead cập nhật nhãn (không đổi mã; gate đếm **bước** theo
  `GATE_FAST_EXTRA_EXPECTED`, không đếm TAP).
- Bước T2 dài thêm một boot `-smp 8` (khoảng mười lăm giây tới halt trên máy này). Lượt xanh trọn
  script khoảng ba phút rưỡi khi phải build `fsutil` và ảnh ca âm.
- Không chạy `./bin/vifast gate --fast`; lead chạy cổng trên ứng viên tích hợp.
- QEMU: một phiên tại một thời điểm, ba lượt boot `-smp 8`; đã `kill` đúng PID (kể cả một QEMU dò
  OpenSBI lỡ để lại, PID 70760), `pgrep -fl qemu-system` rỗng sau mỗi lượt.
