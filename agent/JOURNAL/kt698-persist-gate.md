# KT-698 — persist bảy pha thành bước T2 thường trực (K6R-04, C8)

Trạng thái: **DONE phần mã + T1 + đo runner**, đã `git add -A`, **không** commit. Nhánh
`task/kt698-persist-gate`, worktree `/private/tmp/vifast-wt/2`, base `ea406c64`.
Chờ Lead commit + chạy T2 đầy đủ trên ứng viên.

## 1. Thay đổi

| Tệp | Nội dung |
|---|---|
| `bin/lib/steps_gate.sh` | thêm `step_persist_phases()` — gọi `bash test/boot/persist-umode.sh --phases 7` |
| `bin/lib/gate.sh` | `lane_step sau 98 "persist bảy pha (K6R-04, C8)"`; cập nhật chú thích làn `sau`, trần id, tổng bước |
| `bin/lib/consts.sh` | `GATE_FAST_EXTRA_EXPECTED` 36→**37**; thêm tên bước vào `V2_T2_ONLY_STEPS`; `T2_ONLY_STEPS_EXPECTED` 17→**18**; chú thích T2 81→**92** |
| `bin/lib/lane.sh` | chú thích làn `sau`/số bước T1 bỏ (không đổi mã) |

Không sửa `test/boot/persist-umode.sh` (runner của KT-696 đã merge), `CHECK_STEPS_EXPECTED` (giữ
**55**), `spec/`, `kernel/`, `lib/`, `user/`, `agent/QUEUE|DECISIONS|STATE`.
0 nới ngưỡng, 0 allowlist bỏ qua mới, 0 retry.

## 2. Bước mới

- **id `98`**, làn **`sau`** — làn đuôi **tuần tự, chạy một mình**, đúng cơ chế độc quyền sẵn có:
  T2 vẫn giữ `measure-lock` từ `do_gate_fast`; làn `sau` chạy sau mọi làn nền và **trước**
  `sau2..sau6`, nên bước này không chạy cạnh QEMU nào khác.
- nhãn: `persist bảy pha (K6R-04, C8)`; hàm `step_persist_phases`.
- lệnh: `bash test/boot/persist-umode.sh --phases 7` — runner tự build ảnh `product-all` +
  `vifast-fsutil`, rồi **8 boot QEMU** trên **một** ảnh đĩa; sau mỗi boot kiểm host độc lập
  (`vifast-fsutil get` so từng byte + `fsck`).
- **chỉ `gate --fast`**: tên nằm trong `V2_T2_ONLY_STEPS` ⇒ T1 in `BỎ QUA` + tệp `.skip`;
  `check` không đổi (`CHECK_STEPS_EXPECTED=55`, không thêm bước nào vào `check`).
- **không retry / không bỏ qua**: `lane_exec` ghi nguyên mã thoát của runner (2 = thiếu
  QEMU/cargo, 1 = có pha đỏ) ⇒ cổng đỏ; không có đường bỏ qua khi thiếu QEMU.

Số bước: `check` 55 + `gate --fast` 37 = **92** (trước 91). T1: đăng ký **93** (92 + smoke id 70),
chạy **75**, bỏ **18** (trước 17).

**Vì sao làn `sau`**: runner mở QEMU **và** build ảnh `product-all` vào `kernel/target` dùng chung
với các làn đuôi khác; đặt cạnh làn đuôi khác sẽ tranh `kernel/target`/chồng tải. Làn `sau` là
cơ chế độc quyền **có sẵn** (KT-333a), không thêm khoá mới.

## 3. Kiểm

### 3.1 `bash -n`

`bin/lib/consts.sh`, `bin/lib/gate.sh`, `bin/lib/lane.sh`, `bin/lib/steps_gate.sh` — PASS.

### 3.2 `./bin/vifast gate --dev` (T1)

- **PASS**, exit 0; wall **1708,7 s** (`# gate-wall 1708745 ms`).
- `# gate-steps registered=93 ran=75 skipped=18 failed=0` — đúng kỳ vọng mới.
- bước mới bị bỏ đúng thiết kế:
  `--- persist bảy pha (K6R-04, C8): BỎ QUA (T1 — chỉ chạy ở T2)`.
- Log đầy đủ: [`agent/JOURNAL/kt698-gate-dev.log`](kt698-gate-dev.log) (370 KiB).
- **Ghi chú thời gian**: worktree mới **không có cache `target/`**, nên T1 lâu hơn ngưỡng
  "10–15 phút" của task: bước nặng nhất `workspace kernel: clippy host-testable (KT-409)`
  **1133,7 s**; ngoài ra worktree khác `/private/tmp/vifast-wt/1` đang chạy clippy song song.
  Không phải đỏ, không sửa gì ngoài phạm vi.

### 3.2b `./bin/vifast check` sau khi stage (gồm report + journal)

- **PASS**, exit 0: `# gate-steps registered=55 ran=55 skipped=0 failed=0`, wall **349,7 s**
  (cache ấm; chạy sau khi đã `git add -A`, để chắc report/journal mới không làm đỏ bước nào).
- `python3.12 tools/verify-numbers.py` đủ 5 luật: PASS (`ok=5 fail=0`); `check_report.py --all`:
  PASS; `check-selftest-wiring.py`: PASS (57 script, 0 mồ côi); `bin/lib/lane.sh --selftest`: 8/8.

### 3.3 Chạy trực tiếp runner bảy pha (QEMU, 1 lượt)

```text
$ bash test/boot/persist-umode.sh --phases 7
...
# persist-umode --phases 7: checks=63 fails=0 boots=8 pids=8 distinct=8
exit=0 (wall 49,22 s)
```

- TAP `1..63`; 8 PID QEMU khác nhau (`phases/summary.txt`).
- Host sau boot 8: `/p1.txt`, `/p2.txt`, `/p3-renamed.txt` `match=1`; `/p3.txt`, `/p4-never.txt`
  `NotFound`; `fsck clean=1` (`phases/b8.host`).
- Console: [`agent/JOURNAL/kt698-persist-gate.log`](kt698-persist-gate.log); log thô 8 boot + host +
  TAP + summary: [`agent/JOURNAL/kt698-persist-gate/`](kt698-persist-gate/README.md).
- Không chép ảnh đĩa `disk.persist7.img` (4 MiB) vào repo — như KT-696; bằng chứng byte nằm ở
  `b*.host` + log khách.

**Phân rã thời gian bước (để Lead biết T2 tăng bao nhiêu):**

- Trước khi chạy, đã **pre-warm** đúng hai lệnh build mà runner gọi:
  `cargo build --release -p vifast-fsutil` **1,38 s**;
  `cargo build --release -p vifast-kbin-riscv64 --target riscv64gc-unknown-none-elf --features product-all` **23,54 s**.
- Nhưng runner **vẫn rebuild** ảnh `product-all`: build log của chính runner ghi
  `Finished release ... in 30.76s`; chạy lại cùng lệnh build lần nữa (không QEMU) vẫn **43,46 s**
  ⇒ cargo **không cache** bước link/bin này giữa hai lần gọi. Vì vậy bước 98 **luôn** trả tiền
  build, không "ăn" bản ấm của bước 50 (`--crash`) trước nó.
- Kết quả: **T2 tăng thêm ≈ 49 s** (build ảnh ~31 s + 8 boot ~15 s + fsutil/host ~1 s + overhead),
  đo trực tiếp trên máy này; dưới tải có thể tới ~60–65 s.
- T2 gần nhất (91 bước) wall 1433,1 s ⇒ kỳ vọng T2 mới ≈ **1482 s**; **chưa** chạy T2 đầy đủ
  trong task này (phân công chỉ T1 + runner trực tiếp).

## 4. Bằng chứng (dòng cụ thể)

- `agent/JOURNAL/kt698-gate-dev.log:5599` — `# gate-steps registered=93 ran=75 skipped=18 failed=0`.
- `agent/JOURNAL/kt698-gate-dev.log:5598` — dòng `BỎ QUA` của bước `persist bảy pha (K6R-04, C8)`.
- `agent/JOURNAL/kt698-gate-dev.log:5684` — `# step-time-total 1708745 ms  TỔNG gate --dev (T1)`.
- `agent/JOURNAL/kt698-check.log:3225` — `# gate-steps registered=55 ran=55 skipped=0 failed=0`;
  `:3227` — `# gate-wall 349689 ms (349.7 s)`.
- `agent/JOURNAL/kt698-persist-gate.log` — console `--phases 7` đã chép: dòng cuối
  `checks=63 fails=0 boots=8 pids=8 distinct=8`, `real 49.22`.
- `agent/JOURNAL/kt698-persist-gate/phases/summary.txt` —
  `# persist-phases: phases=7 boots=8 pids=8 pids_distinct=8`.
- `agent/JOURNAL/kt698-persist-gate/phases/b6.host` — `p3-renamed.txt` `match=1`, `p3.txt` vắng.
- `agent/JOURNAL/kt698-persist-gate/phases/b8.host` — 3 tệp `match=1`, 2 tên vắng, `fsck clean=1`.
- Log chép vào repo đã **chuẩn hoá CRLF→LF và bỏ khoảng trắng cuối dòng** (như KT-696); không đổi
  ký tự nào khác.

## 5. Nợ / giới hạn

- Bước 98 thêm **≈ 49 s** vào mỗi T2; build ảnh không cache giữa hai lần gọi (quan sát ở §3.3),
  nên **không** tái dùng được bản ấm của bước 50. Không sửa build (ngoài phạm vi).
- T1 cold-cache rất lâu (28,5 phút); máy đo có cache ấm như log cũ ~10–15 phút. Không nới ngưỡng.
- Runner `persist-umode.sh` không tự gọi `measure_lock_delegation_ok`; nó dựa vào việc chỉ được
  gọi từ làn `sau` của cổng đang giữ khoá. Không sửa runner (thuộc KT-696 đã merge).
- Chưa chạy `gate --fast` đầy đủ; Lead cần chạy T2 trên ứng viên (92 bước) trước khi chốt.
- Không commit; mọi thay đổi đã stage.
