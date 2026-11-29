# `KT-408f` — đóng nợ Audit Test `G1`/`G10` + 7 mục doc/test `KT-417c` (2026-11-29)

- Nhánh `task/kt408f-audit` trên worktree `/private/tmp/vifast-wt/2`, base `124b84cd`, commit cuối
  do Lead tạo. Task **không** chạy QEMU/T1/T2 (Lead chạy sau commit).
- Phạm vi đúng QUEUE: 0 chạm `spec/`, `v2/kernel/vifast-core/**`, `v2/bin/**`,
  `v2/test/abi/check_abi.py`, `run-{aarch64,x86_64,riscv64}.sh`, `QUEUE.md`, `DECISIONS.md`,
  `STATE.md`; không sửa `check-selftest-wiring.py`.

## (1) `G1` — 4 runner sản phẩm: uỷ quyền khoá máy đo + `--red-selftest` 0-QEMU

### Uỷ quyền khoá (`V2_MEASURE_LOCK_DELEGATED_BY`)

- `v2/tools/measure-lock.sh` — thêm **hàm chỉ đọc** `measure_lock_delegation_ok` (0 ⇔ biến khớp
  PID chủ khoá **thật** trong `owner`; rỗng/sai/rác/không khoá/owner hỏng ⇒ 1) + **4 ca** selftest
  (14–17) và ca 18 (không khoá ⇒ không uỷ quyền). `--selftest` 13 → **18/18**.
- 4 runner đổi khối từ chối thành `measure_lock_is_held && ! measure_lock_delegation_ok`;
  `product-riscv64.sh` đổi mã thoát 2 → **3** cho TỪ CHỐI ĐO (thống nhất 4 runner, đúng đặc tả),
  `pmemsave-ring.sh` **thêm** lớp khoá (trước đây chưa có ⇒ vẫn có thể chồng phép đo).
- Bằng chứng: dựng khoá giả (owner = PID shell sống):
  - env rỗng ⇒ **rc=3** + `TỪ CHỐI ĐO` — đủ 4 runner;
  - env sai PID (`999999`) ⇒ **rc=3** + `TỪ CHỐI ĐO` — đủ 4 runner;
  - env **đúng** PID ⇒ in `dùng khoá của chủ pid=… (uỷ quyền qua …)` rồi đi tiếp (aarch64/x86_64
    dừng ở build bằng `cargo` giả exit 1 — chứng minh đã **qua** cổng khoá, không đoán).

### `--red-selftest` (validator 0 QEMU, khuôn `hardening-max.sh`)

- Thư viện dùng chung `v2/test/boot/lib/log-check.sh` (`pv_*`: `pv_need`/`pv_absent`/`pv_count_eq`/
  `pv_item`/`pv_external`; `PV_ON_OK`/`PV_ON_BAD` = `good`/`bad` ở đường chạy thật, rỗng ở fixture ⇒
  giữ nguyên dòng `ok N - …` như trước, chỉ tích `PV_REASON` cho ca âm).
- Tách validator khỏi phần QEMU/build trong 4 runner (validator **thuần đọc log**), phần mở QEMU
  giữ ở `boot_*`/`check_*` của đường chạy thật.
- `pmemsave-ring.sh`: tách heredoc Python thành `v2/test/boot/lib/pmemsave-check.py` (dùng lại cho
  fixture).
- Số ca mỗi runner (dương + âm, mỗi âm đòi **đúng lý do**):

| runner | ca | ghi chú |
|---|---:|---|
| `product-riscv64.sh` | **21/21** | 13 ca âm cho `check_log` + `check_exec_alias` + `check_rt` + `check_negative_groups` |
| `product-aarch64.sh` | **9/9** | marker/halt/core/harness/build/scenario/UART |
| `product-x86_64.sh` | **10/10** | như trên + `# conf image:` (`D2-80`) lệch/thiếu |
| `pmemsave-ring.sh` | **8/8** | head không tăng, COUNTS lệch, ring sai cỡ, kind ngoài 1..7, `t_ns` lùi, hart khác, thiếu tệp |

- **Nối cổng**: `v2/test/rules/validator-fixtures.sh` (mới) gọi thật 4 lệnh `--red-selftest`, và
  `v2/test/rules/run.sh` gọi nó **trước** TAP (in `# …` nên TAP-safe). Vì sao không phải
  `v2/bin/**`: task bị cấm chạm `v2/bin/**` (Lead nối **lượt QEMU** ở bước 88/nightly), còn
  `check-selftest-wiring.py` đòi **lời gọi thật** kèm cờ trong `v2/bin/**` hoặc `v2/test/rules/**`
  — nên phần fixture 0-QEMU đi qua `v2/test/rules/**` (đúng vị trí thứ ba mà checker quy định).
- Bằng chứng: `check-selftest-wiring.py --standalone-red` **PASS** (51 script: 49 có cổng, 2 ngoại
  lệ, **0 mồ côi**); `v2 check` PASS **185,5 s**.

### Nợ còn lại (có tên)

- Đường **dương** của uỷ quyền mới kiểm ở tầng hàm + probe "qua cổng rồi dừng ở build"; lượt QEMU
  thật (bước 88 `product-riscv64.sh`, `nightly` cho 3 runner còn lại) do **Lead** nối lúc merge —
  đúng `D2-253`/`D2-264`.
- `product-riscv64.sh --scenario common` vẫn dùng `report_check` trực tiếp (không qua `check_log`)
  ⇒ chưa nằm trong fixture; không đổi hành vi, ghi để lần sau gộp.

## (2) `G10` — đủ **5/5** bất biến của `syscall_fast` (trước: 3/5)

| # | Bất biến | Test (đường dẫn:dòng) | Ca âm đỏ-trước |
|---|---|---|---|
| 1 | Cặp `swapgs` đúng 1 vào / 1 ra, **thứ tự** quanh `gs:[…]` | `tests/syscall_fast.rs:262` `fast_stub_swapgs_pair_brackets_gs_access` (bộ kiểm `:220`) | `:275` `fast_stub_swapgs_pair_mutations_are_caught` — 4 đột biến **văn bản mã thật**: bỏ swapgs vào, dời swapgs vào xuống sau `gs:`, bỏ swapgs ra, thêm swapgs thứ ba; mỗi ca đòi **đúng chuỗi lý do** |
| 2 | `STAR`/`SYSRET` selector | `:43`, `:61`, `:74` (đã có) | `sysret_formula_matches_user_selectors` có `assert_ne!(sysret_cs(), 0x1B)` (nghịch đảo GDT cũ) |
| 3 | `FMASK` xoá `AC` (+IF/TF/DF/NT) | `:93` (đã có) | `!fmask_ok(mask & !AC)` / `!fmask_ok(0)` |
| 4 | `EFER` đọc-sửa-ghi giữ `LME`/`NXE` | `:111` (đã có) | `!efer_ok(after & !NXE)` / `!efer_ok(after & !SCE)` |
| 5 | MSR **per-hart** (`init` mỗi hart) + `LSTAR` canonical | `:314` `msr_plan_is_per_hart_and_keeps_lstar_canonical`; `:376` `every_hart_must_be_initialised` | (a) `init` chỉ hart 0 ⇒ `hart_ready(1) == false`; (b) ghi plan hart 0 cho mọi hart ⇒ AP đỏ; (c) `is_canonical` từ chối 3 dạng không canonical |

- Mã hỗ trợ: `src/syscall_fast.rs:280` `MsrPlan`, `:299` `msr_plan(hart, rsp0, lstar)` (**nguồn
  duy nhất** của `init`), `:263` `is_canonical`; `lib.rs` re-export.
- Chống revert ở tầng `kbin`: test đọc `umode.rs` (BSP `syscall_fast::init(0`) và `smp.rs`
  (AP `syscall_fast::init(hart`).
- Ghi chú trung thực: `init`/`readback` vẫn `unimplemented!()` trên host (không có MSR của khách);
  bất biến 5 kiểm **quyết định giá trị** + **đủ hart được init**, không kiểm lệnh `wrmsr` thật —
  lệnh đó chỉ chứng minh được bằng log ảnh (`# syscall: msr`), ngoài phạm vi 0-QEMU.

## (3) Trọn 7 mục `KT-417c` (`JOURNAL/kt417c-dong-review.md`)

| Mục | Đóng ở | Nội dung |
|---|---|---|
| `MINOR-6` | `src/umode.rs:190` `rip_in_loaded_user_code` (+ `:152`/`:154` cửa sổ ELF) và `tests/syscall_frame_gs.rs:511` | Đổi tên/ý niệm: **"RIP trong vùng mã user đã nạp"**, không phải "đã vào từ CPL3"; doc nói rõ **độc lập SMEP** (và giới hạn chiều ngược khi `SMEP=0`); thêm **cửa sổ thứ ba** `0x7000_0000..0x7800_0000` (shell/procsrv — trước bị `user=0`); biên trang `rip == code_end` nay **hợp lệ** (đỏ-trước: test cũ đòi `!`); `userload::USER_WINDOW_*` kế thừa hằng + `const _: () = assert!` chống lệch |
| `MINOR-8` | `tests/syscall_frame_gs.rs:64` `stub_push_sequence`, `:96` `EXPECTED_PUSHES[17]`, `:118` `push_sequence_reason`, test `:220` | So **từng dòng** `push` theo bảng offset frame (không chỉ đếm 17) + đối chiếu `SYSCALL_FRAME_*`; ca âm: đảo `push rax`↔`push rcx` (đúng kịch bản review) và bỏ một `push` ⇒ đỏ kèm chỉ số |
| `MINOR-10` | `tests/syscall_frame_gs.rs:391` | Đổi tên `gs_pair_survives_every_way_out` → `gs_pair_model_for_syscall_return_exit_and_int80` (nói rõ là **mô hình**, ràng buộc mã nằm ở `enter_user_must_restore_gs_before_iretq`); thêm **nhánh `int 0x80`** (không `swapgs`, `needs_swap_before_user(0)==false`) + ca âm "swap vô điều kiện ⇒ VA 8" |
| `NIT-11` | `kbin/umode.rs:12`, `kbin/umode.rs:576`, `kbin/shellpath.rs:144`, `kbin/shellpath.rs:199`, `kbin/main.rs:24`, `kbin/trap.rs:362` | Đủ **6 comment** hết ngược nghĩa: user **code** = `USER_CS` = `0x23`, user **data** = `0x1B` |
| `NIT-12` | `src/syscall_fast.rs:355-366` (doc `readback`) | Bỏ tên ô 4-tuple cũ (`lstarcs`); nói đúng tuple **5** ô `(efer, star, fmask, kernel_gs_base, gs_base)` và `star` là giá trị **đọc lại** |
| `NIT-13` | `src/asm.rs:517` `pub mod halt_code` + `:531` doc `halt` | Bảng mã **một mã một nghĩa** (0..9): `6` = cặp GS ở cửa vào, `5` = cặp GS trước `iretq`, `8` = frame ngoài `[rsp0−136, rsp0)`, `9` = UART RX chưa sẵn sàng (chỗ **trùng `halt(6)`** cũ). Chỗ dùng lấy hằng: `kbin/umode.rs:564,783,790,798`, `kbin/shellpath.rs:798`, `asm/trap.rs:626`; test chống hồi quy `tests/syscall_fast.rs:441` |
| `NIT-14` | `src/asm/trap.rs:603` | Ghi chú chi phí **2 `rdmsr`** của `enter_user` trên mọi lần vào user (~vài trăm chu kỳ/lần, chưa đo), chỗ có thể bỏ (đọc lại `GS.base`) và phần **phải giữ** (`KERNEL_GS_BASE` = bằng chứng X2 vòng 2) |

## Bằng chứng T0 (chạy trên worktree này)

```text
# cargo test --manifest-path v2/kernel/Cargo.toml -p vifast-plat-x86_64 \
#   --test syscall_fast --test syscall_frame_gs
test result: ok. 13 passed; 0 failed  (syscall_fast)
test result: ok. 10 passed; 0 failed  (syscall_frame_gs)

# bash v2/test/boot/product-riscv64.sh --red-selftest
# product-riscv64.sh --red-selftest: 21/21 ca đúng như phải          (rc=0)
# bash v2/test/boot/product-aarch64.sh --red-selftest  → 9/9         (rc=0)
# bash v2/test/boot/product-x86_64.sh --red-selftest   → 10/10       (rc=0)
# bash v2/test/boot/pmemsave-ring.sh --red-selftest    → 8/8         (rc=0)

# bash v2/test/rules/run.sh
# validator-fixtures: 4/4 validator 0-QEMU đạt
# 6/6 case đúng kỳ vọng

# python3 v2/tools/check-selftest-wiring.py --standalone-red
check-selftest-wiring: PASS (51 script tự kiểm: 49 có cổng, 2 ngoại lệ, 0 mồ côi)

# bash v2/tools/measure-lock.sh --selftest
measure-lock --selftest: PASS (18/18 ca)

# cargo fmt --manifest-path v2/kernel/Cargo.toml --check   → sạch
# cargo fmt --manifest-path v2/Cargo.toml --check          → sạch
# cargo clippy --target {x86_64,aarch64,riscv64}-none -p vifast-plat-x86_64 --lib -- -D warnings → sạch
# cargo check -p vifast-kbin-x86_64 --target x86_64-unknown-none → OK

# ./v2/bin/v2 t0 vifast-plat-x86_64
v2 t0: PASS (1 crate)   (34,6 s)

# ./v2/bin/v2 check
# step-time-total   185492 ms  TỔNG check   (rc=0)
```

### Đỏ-trước đo được (đột biến **mã thật** rồi chạy lại test, sau đó `git checkout` phục hồi)

| Đột biến trên mã thật | Test ĐỎ |
|---|---|
| thêm `"swapgs"` thứ ba ngay trước `sysretq` (`asm/syscall.rs`) | `fast_stub_swapgs_pair_brackets_gs_access`, `fast_stub_swapgs_pair_mutations_are_caught` (FAILED 2/13) |
| `msr_plan` dùng `gs_scratch(0)` cho mọi hart | `msr_plan_is_per_hart_and_keeps_lstar_canonical`, `every_hart_must_be_initialised` (FAILED 2/13) |
| đảo `push rax` ↔ `push rcx` trong stub | `fast_stub_push_sequence_matches_frame_offsets` — `Err((3, "thứ tự `push` khác bảng frame"))`, chuỗi in ra có `"push rax", "push rax"` |
| đổi `rip <= code_end` về `<` (bỏ MINOR-6 điểm 3) | `fast_gate_has_no_cs_so_user_must_come_from_rip` (FAILED 1/10) |

Sau mỗi lần: `git checkout -- <tệp>` (khôi phục bản đã stage) và test xanh lại (13/13 + 10/10).

Không chạy QEMU, không T1/T2. Tệp bằng chứng `v2/test/trace/pmemsave-riscv64.log` **không** bị
sửa (một probe tay ghi vào đã được `git checkout` hoàn nguyên trước khi stage).
