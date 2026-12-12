<!-- SPDX-License-Identifier: MIT OR Apache-2.0 -->
# Q-7 — mở phủ SMP lên 8 hart (`product-smp -smp 8`, test-only)

Trạng thái: **đã `git add`, KHÔNG commit**. Nhánh `task/q7-smp8`, worktree
`/private/tmp/vifast-wt/1`, base/HEAD `fef6c80e` (`[KT-726] sổ Q-6b …`). Chỉ sửa
`test/boot/product-smp.sh` + ghi `agent/JOURNAL/q7/`, `agent/JOURNAL/q7-smp8.md`,
`agent/reports/Q-7-smp8.md`; **không** chạm `kernel/`, `lib/`, `user/`, `spec/`,
`agent/{QUEUE,DECISIONS,STATE,BLOCKED}.md`; không chạy T2.

Mọi log nằm ở [`agent/JOURNAL/q7/`](q7/): `run-green.log` (TAP lượt xanh), `smp1..smp8.log`,
`neg-single-hart.log` (log boot), `smp8-measure-prec.log` (lượt đo **trước khi sửa** script),
`run1-flake-stdout.log` + `run1-flake-smp4.log` (lượt đỏ vì interleave), `smp8-tap.txt`,
`mutations/summary.txt` + tám log đột biến.

## 0. Kết luận trước

1. **Trần S-mode 8 hart: ĐẠT.** `-smp 8` cho `# smp: … harts=8 present=0xff online=0xff
   absent=0x0 timeout=0`; `started` = đúng 7 hart còn lại (boot hart đã `STARTED`), đo được
   `0xf7`/`0xfe`/`0xdf` ứng với boot hart 3/0/5 ở ba lượt.
2. **`u_harts = 2`, KHÔNG phải 8.** Đây là **giới hạn thiết kế** của `KT-473c`: chỉ **một** hart
   phụ (`procsrv_ap_hart()` = hart online thấp nhất khác boot hart, `proc_rt.rs:73-91`) vào
   `run_hart`; mọi tác vụ khác giữ home = hart boot (`proc_rt.rs:250-263`). Boot hart + một AP
   xuống U-mode ⇒ trần U-mode hiện tại là 2 với mọi `-smp >= 2`.
3. Vì vậy kỳ vọng của ca `-smp 8` là **`u_harts >= 2`** (đo 2), **không** `>= 8`; nới lên 8 là
   bịa. Giữ thêm **ca chặn giả định** `u_harts < 8` (xanh ⇔ giới hạn còn đúng): kernel đạt 8 hart
   U-mode thì cổng tự ĐỎ để buộc đo lại + nâng ngưỡng có bằng chứng.
4. **8 hart tham gia thật, không "online nhưng câm":** `# tlb: shootdowns=45 targets=315
   tlb_shootdown_acks=315 timeouts=0` — mỗi lần shootdown fan-out đủ 7 hart còn lại
   (315 = 45 × 7) và `targets == acks`. Runner đòi cả hai.
5. **PASS**: `bash test/boot/product-smp.sh` (đủ ca âm) → `# product-smp: checks=56 fails=0`,
   exit 0 (`run-green.log`). 56 = 36 cũ + 20 của ca `-smp 8` mới (12 chỉ tiêu chung + 5 capacity
   + 1 chặn giả định + 2 fan-out TLB).
6. Lượt chạy thứ nhất **ĐỎ** vì một flake đo đã biết lớp `KT-710` (hart khác chèn tiền tố vào
   dòng `# smp: u_harts=` ở `-smp 4`); đã sửa **cùng cách** KT-710 (đọc bằng chứng không neo,
   **ngưỡng giữ nguyên**) rồi chấm lại log cũ: smp1/2/4/8 lần lượt 10/12/12/20 TAP, 0 đỏ. Lượt
   chạy lại (sau khi sửa) xanh. Chi tiết §4.

## 1. Môi trường và phạm vi

- Worktree `/private/tmp/vifast-wt/1`, nhánh `task/q7-smp8`, base `fef6c80e`, HEAD = base.
- QEMU `qemu-system-riscv64` 11.1.3, OpenSBI `opensbi-riscv64-generic-fw_dynamic.bin`
  (Homebrew), `-machine virt,aia=none,aclint=on -cpu rv64 -m 128M`.
- Ảnh: `--features product-smp` build tại chỗ (`kernel/target/.../vifast-kbin-riscv64`),
  kịch bản `run /u1b-demo.elf` như cũ; `vifast-fsutil` host dựng từ `target/release`.
- Tệp được phép sửa duy nhất: `test/boot/product-smp.sh`.

## 2. Số đo `-smp 8` (ba lượt, ba boot hart khác nhau)

Lượt đo trước khi sửa script (`smp8-measure-prec.log`), nguyên văn:

```text scope=agent/JOURNAL/q7/smp8-measure-prec.log
# smp: boot=3 harts=8 present=0xff online=0xff started=0xf7 absent=0x0 timeout=0 dtb=0x87e00000 dtb_magic=1 base=0x80400000 stride=0x1d000
# smp: u_harts=2 switch=1 u_timer=3090 preempt=36 ret=35 refuse=0 next=# pro118
c: # tlb: remote=recv exit pid=1 shootdowns=45 targets=315 tlb_shootdown_acks=315 timeouts=0 busy=0
# product halt: shell_exit=0 fault_seen=0 events=1 ps_replies=0 ps_n=0 kill_suspend=0 proc_up=1 rx_windows=5912 rx_irqs=1 rx_bytes=18 rx_late=0 ring_used=0 ring_head=1 ring_tail=1 ring_ok=1
```

Hai lượt script (`smp8.log` run1/run2):

```text scope=agent/JOURNAL/q7/smp8.log
# smp: boot=5 harts=8 present=0xff online=0xff started=0xdf absent=0x0 timeout=0 dtb=0x87e00000 dtb_magic=1 base=0x80400000 stride=0x1d000
# smp: u_harts=2 switch=1 u_timer=3058 preempt=37 ret=36 refuse=0 next=118
# tlb: remote=1 shootdowns=45 targets=315 tlb_shootdown_acks=315 timeouts=0 busy=0
```

Bảng (mọi trường đọc từ log, không suy diễn):

| nguồn | boot hart | harts | present | online | started | u_harts | switch | refuse | shootdowns | targets | acks | timeouts |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| đo trước (boot 18:23) | 3 | 8 | 0xff | 0xff | 0xf7 | 2 | 1 | 0 | 45 | 315 | 315 | 0 |
| script run1 (boot 18:31) | 0 | 8 | 0xff | 0xff | 0xfe | 2 | 1 | 0 | 45 | 315 | 315 | 0 |
| script run2 (boot 18:37) | 5 | 8 | 0xff | 0xff | 0xdf | 2 | 1 | 0 | 45 | 315 | 315 | 0 |

Đọc chéo ba lượt: `started` luôn = `present & ~(1 << boot)` (7 hart) — **không hardcode** boot
hart, vì OpenSBI chọn boot hart khác nhau theo `-smp` (đo được 3/0/5 cho `-smp 8`; 0 cho
`-smp 1/2`; 2 cho `-smp 4`). Runner suy `started` kỳ vọng từ chính dòng `# smp:`, nên không
flaky khi boot hart đổi.

Các cấu hình còn lại (run2, `smp1..smp4.log`) — giữ nguyên chỉ tiêu cũ:

```text scope=agent/JOURNAL/q7/matrix-lines.log
# smp: boot=0 harts=1 present=0x1 online=0x1 started=0x0 absent=0xfe timeout=0 dtb=0x87e00000 dtb_magic=1 base=0x80400000 stride=0x1d000
# smp: boot=0 harts=2 present=0x3 online=0x3 started=0x2 absent=0xfc timeout=0 dtb=0x87e00000 dtb_magic=1 base=0x80400000 stride=0x1d000
# smp: boot=2 harts=4 present=0xf online=0xf started=0xb absent=0xf0 timeout=0 dtb=0x87e00000 dtb_magic=1 base=0x80400000 stride=0x1d000
```

## 3. Thay đổi trong `test/boot/product-smp.sh`

1. **Ma trận dương** `1 2 4` → `1 2 4 8`; `--check-log` nhận thêm `8`; usage/header cập nhật.
2. **`check_capacity8()`** — 5 TAP mới cho `-smp 8`, toàn bộ đọc từ `# smp: boot=…`:
   `harts=8`; `present=0xff online=0xff`; `absent=0x0 timeout=0`; `started = present & ~(1<<boot)`
   (7 hart HSM); `# product shell: harts=8` (rig nhận đủ 8 hart).
3. **Ca chặn giả định** `u_harts < 8` — xanh khi giới hạn U-mode còn (đo 2); ĐỎ nếu kernel đạt 8,
   buộc nâng ngưỡng có bằng chứng. Kỳ vọng dương vẫn `u_harts >= 2`.
4. **Fan-out TLB cho `-smp 8`** (2 TAP): `acks == 7 * shootdowns` và `targets == acks`, cạnh
   `timeouts=0` sẵn có. Đây là bằng chứng đủ 8 hart ack IPI, không chỉ online.
5. **Bỏ neo `^` khi đọc `# smp: u_harts=`** (và `# smp: boot=`), cùng lớp sửa `KT-710` cho dòng
   tlb — **không đổi ngưỡng**. Lý do: §4.
6. `# product-smp: checks=…` là bộ đếm động, không hardcode; header ghi rõ 56 TAP của lượt xanh.
Script **không** có `--selftest` (đã kiểm), nên ca âm dùng đúng hai đường sẵn có: `--negative
single-hart` (QEMU, ảnh ép một hart U-mode) và `--check-log 8` + log đột biến (§5).

Không đổi: ca âm `single-hart`, `u_harts`/`switch`/`refuse` của 1/2/4, `timeouts=0`, các marker
`# u1b:`, `# product halt:`.

## 4. Lượt chạy 1 ĐỎ — flake đo lớp `KT-710` ở `-smp 4` (T-INFRA), và cách chữa

`run1-flake-stdout.log`:

```text scope=agent/JOURNAL/q7/run1-flake-smp4.log
# proc: recv exit pid=# smp: u_harts=2 switch=1 u_timer=2903 preempt=32 ret=31 refuse=0 next=47 cod118e=
# tlb: remote=1 shootdowns=45 targets=135 tlb_shootdown_acks=135 timeouts=0 busy=0
```

Dòng `# smp: u_harts=` có thật, đủ trường, nhưng procsrv trên AP chèn **tiền tố**
(`# proc: recv exit pid=`) vào đầu dòng trước khi BSP in tiếp ⇒ neo `^# smp: u_harts=` trượt,
runner báo `not ok 30 - smp4: thiếu dòng '# smp: u_harts='`. Đây đúng gốc `KT-710` đã mô tả
(`debug_put_str` ghi từng byte, khối in cuối sản phẩm không dùng `debug_lock_do`).

Chữa **tối thiểu, không nới ngưỡng**: đọc dòng bằng chứng **không neo** (như `KT-710` đã làm cho
`# tlb:`), áp cho cả `# smp: u_harts=` và `# smp: boot=`; mọi chỉ tiêu `u_harts`/`switch`/`refuse`
giữ nguyên, dòng vắng hẳn vẫn đỏ (đột biến `no-u_harts.log` → ĐỎ). Chấm lại log của lượt đỏ bằng
`--check-log`:

```text scope=agent/JOURNAL/q7/regrade-run1.log
# smp1 rc=0 ok=10 not_ok=0
# smp2 rc=0 ok=12 not_ok=0
# smp4 rc=0 ok=12 not_ok=0
# smp8 rc=0 ok=20 not_ok=0
# chấm lại đúng log từng đỏ của lượt chạy 1 (dòng # smp: u_harts= bị chèn tiền tố):
# run1-flake-smp4 rc=0 ok=12 not_ok=0
```

Vì đây là sửa **mã kiểm** (không phải retry lấy xanh), lượt chạy lại là kiểm chứng bản sửa; tổng
chỉ **một** lượt chạy lại (§4.5: tối đa một lần). Lượt chạy lại: `checks=56 fails=0`, exit 0.

## 5. Ca âm/đột biến chứng minh phép kiểm có răng (không QEMU)

Chạy `--check-log 8` trên bản sao `smp8.log` (run2) đã đột biến (`mutations/summary.txt`):

| ca | đột biến | rc | token ĐỎ |
|---|---|---|---|
| `prefix-u_harts` | chèn `# proc: recv exit pid=` trước `# smp: u_harts=` | 0 | — (20/20 xanh: đúng ca interleave đã chữa) |
| `u_harts8` | `u_harts=2` → `8` | 1 | `u_harts=8 >= 8 — giới hạn đã hết …` |
| `harts7` | `harts=8` → `7` | 1 | `'# smp: harts=7' ≠ 8` |
| `online7f` | `online=0xff` → `0x7f` | 1 | `present=0xff online=0x7f (mong 0xff/0xff)` |
| `started-ff` | `started=0xdf` → `0xff` | 1 | `started=0xff ≠ 0xdf (mong đủ 7 hart hart_start)` |
| `acks180` | `tlb_shootdown_acks=315` → `180` | 1 | `acks=180 ≠ 7 * shootdowns=45 (=315)` + `targets=315 ≠ acks=180` |
| `no-u_harts` | xoá cả dòng `# smp: u_harts=` | 1 | `thiếu dòng '# smp: u_harts='` (fail-closed) |
| `split-line` | chèn xuống dòng giữa `u_harts` và `switch` | 1 | `switch=0 < 1` (fail-closed) |

`prefix-u_harts` xanh là chủ ý: byte chèn **trước** marker không làm mất bằng chứng. Byte chèn
**giữa** các trường vẫn làm đỏ (`split-line`) — giới hạn còn lại, đúng như `KT-710` ghi nợ.

## 6. Giới hạn và nợ

- **U-mode tối đa 2 hart** trên ảnh này là giới hạn **thiết kế** (`KT-473c`, một hart phụ); muốn
  `u_harts >= 8` phải thiết kế lại phân bổ home/`run_hart` cho N AP — **ngoài** phạm vi Q-7
  (test-only) và không được tự nới ngưỡng.
- Byte chèn **trong** dòng bằng chứng (`# smp:`, `# product halt:`, các marker `# u1b:` vẫn neo
  `^`) vẫn làm đỏ; gốc là khoá in của kernel chưa bọc cả dòng (nợ `KT-710`), không sửa được ở
  runner.
- `bin/lib/steps_gate.sh:90` (comment bước 93) còn ghi `-smp 1/2/4`; tệp này **ngoài** phạm vi
  được phép sửa của Q-7 — đề nghị lead cập nhật nhãn bước (không đổi mã chạy, gate đếm bước theo
  `GATE_FAST_EXTRA_EXPECTED`, không đếm TAP).
- Thời gian bước T2 dài thêm một boot `-smp 8` (đo khoảng mười lăm giây tới halt); lượt chạy xanh
  trọn script khoảng ba phút rưỡi khi `fsutil` chưa build + phải build ảnh ca âm.
- Không chạy `./bin/vifast gate --fast`: Q-7 chỉ stage, lead chạy cổng trên ứng viên tích hợp.

## 7. QEMU và PID

- Một QEMU tại một thời điểm; tổng **ba** lượt boot `-smp 8` (một đo trước + hai lượt script),
  không quá ba phiên 8-hart; các cấu hình 1/2/4 chạy tuần tự trong cùng runner.
- Script tự `kill` đúng PID QEMU của từng `boot_case`; đã kiểm `pgrep -fl qemu-system` = rỗng sau
  mỗi lượt. Lệnh dò OpenSBI ban đầu lỡ để lại một QEMU `-S -daemonize` (PID 70760, của chính
  task này) — đã `kill 70760` và xác nhận không còn tiến trình QEMU nào.

## 8. Lệnh tái lập

```bash
cd /private/tmp/vifast-wt/1
bash -n test/boot/product-smp.sh
KT473C_LOGDIR=/tmp/q7-run2 bash test/boot/product-smp.sh        # 56 TAP, exit 0
bash test/boot/product-smp.sh --check-log 8 agent/JOURNAL/q7/smp8.log   # 20 TAP, exit 0
bash test/boot/product-smp.sh --check-log 8 agent/JOURNAL/q7/mutations/u_harts8.log  # exit 1
```

Chấm lại log cũ bằng `--check-log` không dựng QEMU.

## 9. Ghi chú sau lượt xanh

Sau lượt xanh chỉ sửa **chú thích** trong script (dời/gộp ghi chú interleave); mọi dòng thực thi
giữ nguyên. Đã kiểm lại `bash -n` OK và `--check-log 1|2|4|8` trên bốn log vẫn 10/12/12/20, 0 đỏ.

## 10. Trạng thái staging

`git add test/boot/product-smp.sh agent/JOURNAL/q7-smp8.md agent/JOURNAL/q7/ agent/reports/Q-7-smp8.md`
(stage, **không** commit). Không tệp nào khác bị sửa.
