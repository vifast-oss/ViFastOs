<!-- SPDX-License-Identifier: MIT OR Apache-2.0 -->
# KT-687 — phong bì RAM của mô hình General: `GENERAL_ENVELOPE_BYTES` = 913.408 B, headroom 124 KiB

> Trạng thái: **HOST-ONLY** (0 QEMU, 0 `./bin/vifast` gate/nightly — Lead chạy T2/QEMU sau).
> Worktree `/private/tmp/vifast-wt/2`, nhánh `task/kt687-envelope`, base `d739709c`.
> Không commit; đã `git add -A` staged chờ Lead. Số liệu dưới đây là **hằng thiết kế** (`[TK]`)
> suy từ bố cục linker + kết quả `cargo test` host, **không** phải số đo cổng/nightly.

## 1. Việc đã làm

1. `kernel/vifast-core/src/store.rs:1354` — thêm
   `pub const GENERAL_ENVELOPE_BYTES: usize = 913_408;` (`0xDF000`) kèm **công thức suy ra đầy
   đủ** và **nguồn từng hạng tử** (tên hằng + tệp).
2. `store.rs:1355-1362` — comment của `GENERAL_MODEL_BUDGET` viết lại để dùng
   `GENERAL_ENVELOPE_BYTES` thay các số rời rạc; **giá trị không đổi** (`store.rs:1363`,
   `768 * 1024` = 786.432 B).
3. `store.rs:1397-1404` — `const _: () = assert!(GENERAL_MODEL_BUDGET + 126_976 ==
   GENERAL_ENVELOPE_BYTES, …)`: khoá headroom **tại biên dịch**, nên áp cả khi build ảnh
   `profile-general`, không chỉ `cargo test`.
4. `kernel/vifast-core/src/kt448_tests.rs:310-390` — test
   `kt687_phong_bi_general_va_headroom` (thêm dòng 5 vào bảng đầu tệp + import
   `GENERAL_ENVELOPE_BYTES`): pin `0xDF000`, dựng lại công thức bằng `checked_sub`, pin
   headroom 126.976 B = 124 KiB, đơn điệu `GENERAL_MODEL_BUDGET < GENERAL_ENVELOPE_BYTES`,
   headroom > 0 và phép cộng không tràn `usize`; thêm vế "mô hình đo trên host vẫn ≤ ngân sách".

## 2. Công thức phong bì

Cửa sổ NOLOAD 2 MiB ngay sau ảnh, trừ **đúng** các vùng cố định mà
`general_machine_range()` cộng vào trước `Machine`:

```text
  2 MiB            = 2.097.152 B
− 0xE8000          =   950.272 B   (HART_AREA_BYTES)
− 64 KiB           =    65.536 B   (ARENA_BYTES)
− 96 KiB           =    98.304 B   (OBJ_ARENA_BYTES)
− 4 KiB            =     4.096 B   (OBJ_ARENA_GAP)
− 64 KiB           =    65.536 B   (CORE_ARENA_BYTES)
─────────────────────────────────
= 913.408 B = 0xDF000             cho Machine<UntypedStore>
```

Headroom: `913.408 − 786.432 (GENERAL_MODEL_BUDGET) = 126.976 B = 124 KiB` (chia hết cho 1024).

### Nguồn từng hạng tử (`tệp:dòng`, base `d739709c`; hai tệp `store.rs`/`kt448_tests.rs` đã
### dịch dòng bởi KT-687, các tệp nền tảng không đổi)

| Hạng tử | Byte | Nguồn |
|---|---:|---|
| 2 MiB (cửa sổ NOLOAD kế image) | 2.097.152 | `kernel/vifast-plat-riscv64/src/mmu.rs:108` `LARGE_2M = 1 << 21`; `mmu.rs:302` kiểm `guard_start == KERNEL_PHYS_BASE + LARGE_2M` (ảnh `mmu.rs:436-439`); `mmu.rs:898` chặn `end > guard_start + LARGE_2M` |
| `HART_AREA_BYTES` = 0xE8000 | 950.272 | `kernel/vifast-plat-common/src/smp.rs:52` (= `HART_STRIDE` 0x1D000 × `MAX_HARTS` 8; `HART_STRIDE` ở `smp.rs:49`) — guard 4 KiB + stack 64 KiB + trap stack 16 KiB + syscall stack 32 KiB mỗi hart |
| `ARENA_BYTES` = 64 KiB | 65.536 | `kernel/vifast-plat-riscv64/src/mmu.rs:86` — arena bảng trang sau `__kernel_end` (`Layout::detect`, `mmu.rs:181-208`, `arena_end = align_up(__kernel_end) + ARENA_BYTES`) |
| `OBJ_ARENA_BYTES` = 96 KiB | 98.304 | `kernel/vifast-plat-riscv64/src/obj.rs:45` — arena object layer (`U0`); đáy = `obj::arena_base()` (`obj.rs:116`, `align_up(arena_end, 4 KiB)`); `U0` cấp ở `obj.rs:186` |
| `OBJ_ARENA_GAP` = 4 KiB | 4.096 | `kernel/vifast-plat-riscv64/src/core_bridge.rs:152` — khe giữa object layer và core arena; `U1` 4 KiB nằm đúng trong khe (`obj.rs:189`, `add_vm_untyped(base + OBJ_ARENA_BYTES, 4096, …)`), nên khe không bị tính hai lần |
| `CORE_ARENA_BYTES` = 64 KiB | 65.536 | `kernel/vifast-plat-riscv64/src/core_bridge.rs:132` — arena nhãn Untyped boot của core; `core_bridge::arena_base()` = `obj::arena_base() + OBJ_ARENA_BYTES + OBJ_ARENA_GAP` (`core_bridge.rs:146-148`) |
| Trần cho `Machine<UntypedStore>` | **913.408** = 0xDF000 | tổng đại số trên; `general_machine_range()` (`mmu.rs:887-902`) trả `(base, base + CORE_STATIC_BYTES)` với `CORE_STATIC_BYTES = size_of::<KernelMachine>()` (`core_bridge.rs:155`) |

## 3. Bố cục PA suy ra (đối chiếu code — không phải số đo runtime)

Từ `KERNEL_PHYS_BASE = 0x8020_0000` (`mmu.rs:73`), `guard_start = 0x8040_0000`,
`__kernel_end = hart_area_base + HART_AREA_BYTES` (kiểm ở `mmu.rs:309-323`):

| Vùng | PA | Byte |
|---|---|---:|
| Cửa sổ NOLOAD kế image | `[0x8040_0000, 0x8060_0000)` | 2.097.152 |
| `HART_AREA_BYTES` | `[0x8040_0000, 0x804e_8000)` | 950.272 |
| `ARENA_BYTES` (bảng trang) | `[0x804e_8000, 0x804f_8000)` | 65.536 |
| `OBJ_ARENA_BYTES` (`U0`) | `[0x804f_8000, 0x8051_0000)` | 98.304 |
| `OBJ_ARENA_GAP` (`U1`) | `[0x8051_0000, 0x8051_1000)` | 4.096 |
| `CORE_ARENA_BYTES` | `[0x8051_1000, 0x8052_1000)` | 65.536 |
| `Machine<UntypedStore>` (tối đa) | `[0x8052_1000, 0x8060_0000)` | **913.408** = 0xDF000 |

Đáy `0x8052_1000` đã căn 4 KiB nên `align_of::<Machine<…>>()` không thêm đệm; nếu linker đổi
bố cục, `mmu::init` panic tại `mmu.rs:302` / `mmu.rs:305` / `mmu.rs:309-323` (fail-closed).

## 4. Kết quả kiểm (host)

```text
$ cd kernel && CARGO_TARGET_DIR=/Users/mps/dvchd/ViFastOs/target-task/slot-2 cargo test -p vifast-core
test result: ok. 310 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 2.84s
  # trong đó: test store::kt448_tests::kt687_phong_bi_general_va_headroom ... ok

$ cargo test -p vifast-core kt448
running 5 tests
  kt448_do_hai_mo_hinh_va_bang_chung_kich_thuoc ... ok
  kt687_phong_bi_general_va_headroom ... ok
  kt448_hartsched_1025_lap_lich_objid_lon ... ok
  kt448_lap_lich_tcb_objid_lon_hon_256_general ... ok
  kt448_fail_closed_untyped_vuot_u8_tra_not_enough_memory ... ok
test result: ok. 5 passed; 0 failed; 0 ignored; 0 measured; 305 filtered out

$ cargo clippy -p vifast-core --all-targets -- -D warnings
    Finished `dev` profile [unoptimized + debuginfo] target(s) in 2.04s

$ cargo fmt -p vifast-core   # không còn khác biệt
```

In ra của test mới (`--nocapture`):

```text
# kt687 headroom: envelope=913408 budget=786432 headroom=126976 model=703944
```

(`model=703944` là `size_of::<Machine<UntypedStore, NoopObserver>>()` **trên host** — chỉ để
đối chiếu nội bộ test, **không** phải số đo runtime của ảnh.)

## 5. Giới hạn — không overclaim

- Test `kt687_phong_bi_general_va_headroom` **chỉ pin số học** trong `vifast-core`: hằng 913.408,
  công thức trừ, headroom 126.976 = 124 KiB, quan hệ thứ tự và không tràn `usize`. Nó **không**
  đọc linker symbol và **không** chạy trên ảnh.
- `general_machine_range()` là **runtime** (đọc `__stack_guard_start`, `__kernel_end`,
  `__hart_area_base`, … qua `Layout::detect`) và chỉ tồn tại khi build `profile-general`; nó
  **không host-test được**, và `vifast-core` **không** phụ thuộc `vifast-plat-riscv64` (hướng phụ
  thuộc crate), nên các hằng nền tảng được pin lại bằng số + comment nguồn trong `store.rs`.
  Vì vậy test xanh **không chứng minh** phong bì runtime của ảnh — nó chỉ khoá đại số mà ảnh
  biên dịch cùng.
- Bằng chứng runtime thật nằm ở (a) các panic fail-closed của `mmu::init` (`mmu.rs:302/305/309`),
  và (b) TAP `# general: model=machine_untyped bytes=… ok=1` trong
  `test/boot/product-general.sh:22`. Lượt KT-687 **không chạy QEMU** nên hai vế đó **không được
  đo lại** ở đây; cần Lead chạy T2/QEMU để nghiệm thu.
- Không nới ngưỡng, không đổi `GENERAL_MODEL_BUDGET` (vẫn 786.432 B), không sửa `spec/`,
  `docs/v1/`, `agent/QUEUE.md`, `agent/DECISIONS.md`, không tạo/xoá worktree.

## 6. Tệp thay đổi

| Tệp | Thay đổi |
|---|---|
| `kernel/vifast-core/src/store.rs` | `GENERAL_ENVELOPE_BYTES` + công thức/nguồn; comment budget dùng hằng; `const _` headroom (dòng 1354, 1355-1363, 1397-1404) |
| `kernel/vifast-core/src/kt448_tests.rs` | bảng đầu tệp dòng 5; import; test `kt687_phong_bi_general_va_headroom` (dòng 310-390) |
| `agent/reports/KT-687-headroom-envelope.md` | báo cáo này |
