# KT-834 — chẩn đoán & vá gốc rễ flake `pmemsave-ring` (soak bước 7)

> **Cập nhật Lead 2026-12-17 (UTC):** đã review + commit riêng **`8aa24a4a`** (`[KT-834] test: pmemsave-ring dùng breakpoint gdbstub, hết race marker serial (20/20)`), push `origin/main`; `KT-834` **chưa có dòng trong `QUEUE.md`** (Agent 0 thêm khi duyệt). Báo cáo dưới đây giữ nguyên nội dung chẩn đoán gốc của subagent.

- Ngày: 2026-12-17 (UTC) · người làm: subagent `pmemsave` (đề xuất `KT-834`, **chưa** có trong `QUEUE.md`).
- Worktree: `/Users/mps/dvchd/wt-pmemsave-diag`, nhánh `task/kt834-pmemsave`, nền `780530d5`.
- **Chưa commit** (Lead review diff + commit). Không sửa `spec/`, `kernel/`, `agent/STATE|NOW|QUEUE|K6-EVIDENCE`.
- Tệp đã sửa: `test/boot/pmemsave-ring.sh`, `test/boot/pmemsave_ring.py`. `test/boot/lib/pmemsave-check.py` **không đổi** (assert `counts[1:] == 0`, `HEADS[0]` tăng, `COUNTS[0] = min(head, 32)` giữ nguyên).

## 1. Gốc rễ (2 lớp, đã chứng minh bằng code + log)

**Lớp 1 — nguồn gốc `counts[1..] != 0` (8 bản ghi/hart 1..3):** bài test-only **TAP 67
`smp 4 hart preemptive`** trong `kernel/vifast-ktest/src/smp_suite.rs` (chạy sau `ok 59`):

- `smp_suite.rs:62` `SMP_HARTS = 4`, `:66` `TICKS = 8`;
- `smp_suite.rs:254` `bridge.set_harts(m, SMP_HARTS)` — đặt model `Machine` **4 hart** dù QEMU
  `-smp 1` (chỉ có 1 vCPU);
- `smp_suite.rs:308-312` `for _ in 0..TICKS { for h in 0..SMP_HARTS { let _ = m.dispatch(h); } }`
  ⇒ 8 tick × 4 hart;
- `kernel/vifast-core/src/core_sched.rs:274-284` `Machine::dispatch` gọi
  `trace_push_on(hart, Sched, …)` → `machine.rs:347-357` → `trace.rs:96-98` →
  `lib/vifast-sync/src/kernel_ring.rs` `push(hart, …)`: ghi **thẳng** vào `RING`/`HEADS`/`COUNTS`
  của `.corespace`, kể cả `hart = 1..3`.
- ⇒ mỗi hart 1..3 đúng **8 bản ghi**, hart 0 nhận thêm 8 ⇒ `[28,8,8,8,0,0,0,0]`; thêm 2 bản ghi
  hart 0 của pha sau (`ktest_irq.rs` gọi `invoke::dispatch` → `invoke.rs:472-473` `trace_push`
  Syscall trên hart 0) ⇒ `[30,8,8,8,0,0,0,0]`. Đây **không** phải lỗi sản phẩm: sản phẩm không có
  đường nào ghi hart 1..3 trên `-smp 1`; đó là mô phỏng 4 hart của bộ ca KT-412.

**Lớp 2 — vì sao ảnh chụp rơi vào TAP 67 / vì sao `HEADS[0]` không tăng:** `pmemsave_ring.py`
cũ **chờ marker serial rồi mới `stop`** — marker serial không phải điểm đồng bộ.

- Thứ tự TAP (`kernel/vifast-kbin-riscv64/src/ktest_base.rs:951-985`):
  `fault_phase` (`ok 42` in tại `ktest_fault.rs:254`) → `core_phase` (`ok 59` in tại
  `ktest_core64.rs:205`) → `mem_phase` (60..64) → `lock_phase` (65) → `smp_phase` (**66..68**,
  TAP 67 chính là bài ghi hart 1..3) → `irq_phase` (69..70) → `ok 71`.
- Dưới `-icount shift=6` khách chạy 20 TAP pha core chỉ ~85 ms host (đo ở thí nghiệm dưới). Thí nghiệm gắn log tạm
  (1 lượt, ảnh `inputs=ce2aa03205e6af0d`, log `/tmp/kt834-diag1.out`):
  - lúc Python thấy `^ok 42 `: tệp serial đã 259 dòng, dòng ok cuối = `ok 45 - core tcb retype`;
  - lúc thấy `^ok 59 `: 292 dòng, dòng cuối = `# mem: revoke used0=…`, `ok 61` sắp in;
  - hai lần phát hiện cách nhau **85 ms** (t=1797514934.051 → .136).
- Hệ quả (đúng hai kiểu FAIL đã gặp):
  1. host trễ tới sau `ok 59` + TAP 67 ⇒ ảnh chụp `b` có `counts[1..] = 8,8,8`
     (nightly `082159`: `[28, 8, 8, 8, 0, 0, 0, 0]`; `085303`: `[30, 8, 8, 8, 0, 0, 0, 0]`;
     hoặc dở dang `[23, 3, 3, 2, 0, 0, 0, 0]` ở `/tmp/pmemsave-parent-multi-7.log` = TAP 67
     đang chạy, giữa tick thứ 3);
  2. serial xả gộp: cả `ok 42` lẫn `ok 59` đã có trong tệp trước lần chụp đầu ⇒ ảnh chụp `a` rơi
     vào cuối pha core (head 20), ảnh chụp `b` chụp ngay sau đó cùng trạng thái ⇒
     `HEADS[0] không tăng (a=20, b=20)` (`/tmp/pmemsave-multi-7.log`).
- Bằng chứng phụ trên 10+10 lượt log cũ (`/tmp/pmemsave-multi-*.log`,
  `/tmp/pmemsave-parent-multi-*.log`): dù "chụp tại `ok 42`", `HEADS[0]` ảnh chụp `a` nhảy giữa
  `{0, 2, 3, 9, 10, 16, 17}` còn `b` là 18–20 — ảnh chụp **trôi** theo độ trễ host, không cố định.
  Sau khi vá, `a` luôn `0`, `b` luôn `18` (điểm dừng cuối pha core, trước khi `mem_phase` ghi
  thêm 2 bản ghi vào hart 0; 20 ở log cũ là do ảnh chụp rơi vào giữa `mem_phase`).
- **Đã loại trừ**: tái dùng tệp dump (mỗi lượt `mktemp -d` mới trong `SCRATCH`; `test/trace` chỉ
  nhận bản sao sau khi PASS); đọc không nguyên tử (`pmemsave` một lệnh cho blob liền nhau, VM bị
  `stop`/gdbstub dừng); lỗi kernel (không có caller sản phẩm nào ghi hart 1..3).

## 2. Vá (chỉ harness; giữ nguyên mọi assert/ngưỡng)

Cốt lõi: **đổi điểm chụp từ "thấy marker serial" sang "breakpoint gdbstub"** — host mở QEMU với
`-S`, đặt breakpoint trước khi khách chạy; khách bị **dừng xác định** tại PC, không còn đua.

1. `test/boot/pmemsave-ring.sh`
   - QEMU thêm `-S` + `-gdb unix:$SCRATCH/gdb.sock,server=on,wait=off` (vẫn qua `qg_boot`); thêm
     `GDB="$SCRATCH/gdb.sock"`.
   - `llvm-nm` lấy hai ký hiệu làm điểm dừng (fail-closed nếu thiếu):
     - `BP_A = ktest_bridge11link_report` — `ktest_bridge::link_report()` gọi ngay đầu
       `core_phase` (sau `ok 42`, sau `core_bridge::init` đã `reset_all()` ring) ⇒ `head = 0`;
     - `BP_B = ktest_mem9mem_phase` — `ktest_mem::mem_phase()` gọi ngay sau `ok 59`, **trước**
       `mem_phase`/`smp_phase` ⇒ `counts[1:] = 0`.
   - Truyền `--gdb`, `--checkpoint a:0x… --checkpoint b:0x…`,
     `--expect-present 'a=^ok 42 ' --expect-absent 'a=^ok 43 '`,
     `--expect-present 'b=^ok 59 ' --expect-absent 'b=^ok 60 '`; nhãn ca tự-test giữ
     `kt833-monitor-muon` (+ `kt834-gdbstub-dung-diem`) để không lệch miễn trừ
     `tools/check-selftest-wiring.py`.
2. `test/boot/pmemsave_ring.py`
   - Thêm `GdbStub` (gdb remote serial protocol tối giản): nối sớm **có retry** (giữ tinh thần
     KT-833), bắt tay `qSupported` + `?`, đặt `Z0,<addr>,4` cho cả hai điểm, rồi `c`; mỗi lần
     dừng: đọc `p20` (RISC-V reg 32 = pc) **phải đúng địa chỉ**, kiểm **cửa sổ serial**
     (mốc trước có, mốc sau chưa), gửi HMP `pmemsave` khi VM đang bị gdbstub dừng, tách
     ring/heads/counts + `meta-*.json`; sau đó `z0` (gỡ bp) + `s` (single-step qua điểm dừng —
     nếu không, `c` dính lại đúng bp) + `c`.
   - Bỏ hẳn `wait_marker`/`--marker`/`--tag` (chỉ runner cũ gọi; đã grep toàn cây).
   - `--selftest` viết lại: gdbstub + monitor giả lập trong thread, socket xuất hiện muộn 0,6 s,
     kiểm 1 gdb + 1 monitor, 2 `Z0`, 2 `z0`, 2 `s`, 3 `c`, 2 `pmemsave`; thêm ca âm
     `window-ngoai` (serial đã có `ok 43` tại điểm dừng ⇒ phải ĐỎ đúng lý do).
3. `test/boot/lib/pmemsave-check.py`: **không sửa**.
4. Không chạm `kernel/`, `spec/`, không thêm `unsafe`, không `#[ignore]`/retry lấy xanh.

## 3. Xác minh (nguyên văn lệnh + số đếm; log ở `/tmp/kt834-*`, không commit)

### 3.1. 20 lượt liên tiếp — **20/20 PASS**

Lệnh (mỗi lượt `OUT` sạch riêng trong `/tmp`, không ghi `test/trace`):

```bash
cd /Users/mps/dvchd/wt-pmemsave-diag
for i in $(seq -w 1 20); do
  bash test/boot/pmemsave-ring.sh /tmp/kt834-run-$i > /tmp/kt834-verify-$i.out 2>&1 || echo FAIL
done
```

Kết quả (`/tmp/kt834-summary.txt`):

```text
run=01 rc=0 sec=15 pass=1 tag=a heads=[0 0 0 0 0 0 0 0] | tag=b heads=[18 0 0 0 0 0 0 0]
...
run=20 rc=0 sec=7 pass=1 tag=a heads=[0 0 0 0 0 0 0 0] | tag=b heads=[18 0 0 0 0 0 0 0]
TOTAL PASS=20 FAIL=0
```

- `grep -l "pmemsave-ring: PASS" /tmp/kt834-verify-*.out | wc -l` → **20**.
- `grep -l "8 8 8\|không tăng" /tmp/kt834-verify-*.out /tmp/kt834-load-verify-*.out | wc -l` → **0**.
- Mỗi lượt: `tag=a heads/counts = [0…]`; `tag=b heads/counts = [18,0,0,0,0,0,0,0]`
  (`dump-a: head=0 count=0`; `dump-b: head=18 count=18`; `records: n=18 hart=0 kinds=[2, 3]`;
  `liveness: head 0 → 18 (+18 bản ghi giữa hai mốc)`).

Thêm 5 lượt **dưới tải nhẹ** (3 tiến trình `yes >/dev/null` trên máy 12 nhân), cùng lệnh, OUT
`/tmp/kt834-load-run-N` → **5/5 PASS**, cùng số đo `[0]` → `[18]`
(`/tmp/kt834-load-summary.txt`).

### 3.2. `--red-selftest` (0 QEMU/0 build) — **9/9**

```bash
bash test/boot/pmemsave-ring.sh --red-selftest
# ...
ok 7 - âm (hart-khac): ĐỎ đúng lý do — AssertionError: smp=1 mà hart khác có bản ghi: [7, 1, 0, 0, 0, 0, 0, 0]
ok 9 - build (kt833-monitor-muon + kt834-gdbstub-dung-diem): # pmemsave_ring.py --selftest: PASS (socket muộn 0,6 s ⇒ nối-sớm+retry; 1 gdb + 1 monitor; 2 breakpoint, 2 pmemsave khi VM dừng, gỡ+step+chạy; ca âm cửa sổ serial ĐỎ đúng lý do)
# pmemsave-ring.sh --red-selftest: 9/9 ca đúng như phải
```

`python3 tools/check-selftest-wiring.py` → PASS (64 script tự kiểm: 60 có cổng, 4 ngoại lệ,
0 mồ côi; 8 cảnh báo).

### 3.3. Bằng chứng cửa sổ tại điểm dừng (1 lượt tiêu biểu, `/tmp/kt834-verify-01.out`)

```text
# sym checkpoint (gdbstub): A(link_report)=0x000000008023c2bc B(mem_phase)=0x0000000080221620
# pmemsave: tag=a checkpoint=0x8023c2bc pc=0x8023c2bc dump_ms=4.1 ...
# pmemsave: tag=a serial_lines=253 last_ok='ok 42 - device exec' (VM dừng tại breakpoint gdbstub)
# pmemsave: tag=a heads=[0 0 0 0 0 0 0 0] counts=[0 0 0 0 0 0 0 0]
# pmemsave: tag=b checkpoint=0x80221620 pc=0x80221620 dump_ms=4.2 ...
# pmemsave: tag=b serial_lines=288 last_ok='ok 59 - core tlb flush' (VM dừng tại breakpoint gdbstub)
# pmemsave: tag=b heads=[18 0 0 0 0 0 0 0] counts=[18 0 0 0 0 0 0 0]
# dump-a: head=0 count=0 kept=0 B · bản ghi cuối @-
# dump-b: head=18 count=18 kept=576 B · bản ghi cuối @544 B
# liveness: head 0 → 18 (+18 bản ghi giữa hai mốc)
# records: n=18 hart=0 kinds=[2, 3] t_ns=[12439059000..12574549700]
```

`pmemsave` chạy đúng khi VM đang bị gdbstub dừng; `vifast-trace.py` giải mã đủ 18 dòng.

## 4. Rủi ro còn lại & lưu ý

- **Phụ thuộc ký hiệu breakpoint**: `ktest_bridge::link_report` và `ktest_mem::mem_phase` phải
  còn là hàm không bị LTO nội tuyến. Nếu đổi tên/biến mất ⇒ runner chết `thiếu ký hiệu …` (đỏ,
  không đoán); nếu vị trí gọi đổi làm rơi ngoài cửa sổ serial ⇒ Python chết
  `NGOÀI cửa sổ`/`chưa khớp` (đỏ). Cả hai fail-closed.
- **Trộn gdbstub + HMP**: đã kiểm trên QEMU 11.1.3 (Darwin arm64): `pmemsave` qua HMP trong lúc
  gdbstub giữ VM dừng hoạt động; `p20` = pc reg 32 chuẩn RISC-V gdb; `Z0/z0/s/c` chuẩn gdb RSP.
  QEMU chuẩn có gdbstub (RSP `Z0`/`p20`) nên dùng được trên máy khác; task này **chưa thử trên
  Linux**. Nếu QEMU đổi protocol, `--red-selftest` (fake) vẫn xanh nhưng QEMU thật sẽ đỏ
  fail-closed.
- **`-S`**: nếu Python chết trước khi `c`, QEMU đứng yên tới hết ngân sách 20 s rồi bị `qg_boot`
  kill ⇒ đỏ chậm nhưng an toàn (không bao giờ PASS giả).
- **TAP 67 vẫn ghi hart 1..3 vào ring toàn cục** trên `-smp 1` — đó là thiết kế test-only của bộ
  ca KT-412 (mô phỏng 4 hart). Bằng chứng `pmemsave-ring` nay chỉ chụp trong cửa sổ trước
  `mem_phase`; không sửa `kernel/` nên **không phát sinh T2 từ thay đổi kernel/ABI**, nhưng vì
  sửa runner gate/soak nên Lead cần chạy lại **T2 (`gate --fast`) + `nightly --core` +
  `nightly --soak`** trên cây sáp nhập. Không tái dùng bằng chứng `inputs=54c3b66f88113bda`.
- **CLI `pmemsave_ring.py` đổi** (`--marker/--tag` → `--gdb/--checkpoint/--expect-*`); chỉ runner
  `pmemsave-ring.sh` gọi (đã grep: không caller nào khác).
- **Worktree chưa commit**; main worktree `/Users/mps/dvchd/ViFastOs` không bị đụng.

## 5. Đề xuất `KT-834` (để Agent 0 thêm vào `QUEUE.md` khi duyệt)

- Tiêu đề: `[KT-834] Vá gốc rễ flake pmemsave-ring: điểm dừng gdbstub thay marker serial (soak bước 7)`.
- Phạm vi: `test/boot/pmemsave-ring.sh`, `test/boot/pmemsave_ring.py` (KT-834 này); không đổi
  `pmemsave-check.py`, không đổi `kernel/`/`spec/`.
- Bằng chứng: mục 1–3 trên; 20/20 + 5/5 dưới tải nhẹ; `--red-selftest` 9/9.
- Sau sáp nhập: chạy T2 + `nightly --core` + `nightly --soak` (7/7 PASS) trên cây sạch, cập nhật
  `K6-EVIDENCE-CURRENT.md` theo luật Lead.
