# STATE — ViFastOs v2

Người ghi: **Agent 2** dòng OS. Cập nhật **sau mỗi bước** (để nén ngữ cảnh bất cứ lúc nào).
Khởi tạo: 2026-11-12 bởi người điều phối (vòng vá sau review). Cập nhật lần đầu: 2026-11-12 bởi Agent 2.
**Lịch sử KT-01..KT-329** (vòng 1 → vòng 25) đã tách sang [`archive/STATE-chu-ky-1.md`](archive/STATE-chu-ky-1.md) — **đọc-only**, giữ nguyên văn.

Khối dưới là **nguồn trạng thái hiện tại duy nhất**: lead và sub-agent đọc/ghi **trong** khối.
Cập nhật bằng cách thay nội dung giữa hai dòng mốc; **không** đổi định dạng hai dòng mốc.

```
=== KHỐI TRẠNG THÁI HIỆN TẠI (duy nhất) — cập nhật 2026-12-02 05:45 JST / 2026-12-01 20:45 UTC (Agent 0 D2-274: đóng dứt điểm 100 % 3 RECON `419b` + `420e` + `W9/424` [0 chờ duyệt tới hết KT-424!]; mở 5 task con hợp lệ `KT-419f`/`420f`/`423i`/`424b`/`424c`; gộp `VM_MAX_UNTYPEDS 4→6` vào `KT-419b` giải P0 `420e`!) ===
> **Quy ước giờ (Lead, 2026-12-01)**: mọi mốc trong `STATE.md`/`BLOCKED.md`/`JOURNAL/**` của Lead dùng **JST (UTC+9)**.
> `QUEUE.md`/`DECISIONS.md` của Agent 0 vẫn ghi **UTC** (chủ sở hữu Agent 0) — đối chiếu **JST = UTC + 9**.
> Log máy (`.log`, `meta.txt`) và tên thư mục `nightly-YYYYMMDD-HHMMSS` giữ **UTC** nguyên bản (bằng chứng máy, không đổi).
> Khung `D2-256`: Cao điểm 1 **10:00–13:00**, khe thấp điểm trưa **13:00–15:00**, Cao điểm 2 **15:00–19:00**,
> thấp điểm chính **19:00–10:00 (+1)**, biên an toàn **09:50** & **14:50** JST.
HEAD          : **`e720c2e`** (`origin/main` + **`D2-274`**; **`KT-417l` heavy PASS** [`c54a7fb`: L1-medium 40k `165 s`, `mutants 36/36 KILLED`, Miri `7530 s dirty=0`];
                **W8h-1 CHỐT T2 PASS `84/84 failed=0` `@cf6c24ed` (`816 s`)**: **`KT-420d`** & **`KT-419`** đã **CHỐT VÔ ĐIỀU KIỆN `DONE`**;
                3 RECON `419b` + `420e` + `W9/424` đã được Agent 0 thẩm định mã nguồn & chốt dứt điểm 100 % tại **`D2-274`**!).
PUSH          : `origin/main` = đồng bộ ngay sau commit `D2-274`.
KẾ HOẠCH      : **DUY NHẤT [`KE-HOACH-KIEN-TRUC.md`](../../KE-HOACH-KIEN-TRUC.md)** (`D2-259`..`D2-274`,
                **78 task ≤ 3 h** trong dải `KT-400..KT-424`, 4 Chặng — **0 chờ duyệt tới tận cuối chương trình!**).
                - **🎉 CHẶNG 0 (`9/9`), CHẶNG 1 (`12/12`), CHẶNG 2 (`28/28`) ĐÓNG 100 %**!
                - **CHẶNG 3 (`4/29 DONE` + `3 READY` + `22 BLOCKED`)**: W8h-1 DONE; **`KT-420c`** đang thi công (slot 2) → kế tiếp **`(419c ∥ 419e)`** → **`419b`** (gộp `VM_MAX_UNTYPEDS 4→6`, 1 lần tái neo `181.424 B`!) → **`(419d ∥ 419f)`** → **`420e`** (`rv` + `pcidrv`, mở khoá W9!) → **`(420f ∥ W9 Đợt A)`** → `421c → 422c → (423i ∥ 424b ∥ 424c) → 423f → 423g → 423h → 424`.
                - **Lịch thực tế chấp nhận (`D2-274`)**: chốt toàn bộ Đại tu khoảng **T6–T7 (2026-12-05/06)** (tối đa hoá song song 2–3 slot Thấp điểm, 1 làn QEMU cutover, Cao điểm 0 token).
CỔNG          : **T2 PASS `84/84 failed=0` `@cf6c24ed` trên `main` (`816 s`, `04:33:15–04:46:50 JST`, `7de2fd3`)** — mới nhất sau 5 vá `review-w8h1`!
                Kiểm độc lập `@cf6c24e`/`7de2fd3`: `vifast-core` **209/209 PASS**, `footprint` **6/6 PASS** (`180.112 B`),
                `vifast-urt` **43/43 PASS**, `objdump --selftest` PASS, `check_abi` **31/31**, `check_reserved` **5/5**, `B1.1 ratchet` `3/23/stale=0`.
KIẾN TRÚC     : (1) **1 Cây Cap/MDB (`KT-417..417l`): DONE 100 %** (7/7 B7 = 0, L1-medium 40k + mutants 36/36 + Miri 7530 s PASS);
                (2) **Lõi Kép (`StaticStore` 180.112 B + `UntypedStore` 621.696 B): DONE 100 %**;
                (3) **Hardening & Audit cổng (`KT-418..418d`, `KT-408c..g`): DONE 100 %**;
                (4) **Chặng 3 (`B1.2`)**: `420`/`420b`/`420d`/`419` **DONE** → **`420c` (đang chạy)** → `(419c ∥ 419e)` → `419b` → `(419d ∥ 419f)` → `420e` → `(420f ∥ W9)` → `(424b ∥ 424c)` → `424`.
TASK          : **420 task** — **DONE (395 task)** / **3 READY** / **22 BLOCKED** (Đại tu: **53/78 = 67,9 % DONE**, Chặng 3: `4/29 DONE`, **0 chờ duyệt**).
                **`READY` đúng DAG (3 task — giữ khoá loại trừ `spec/abi.toml` & `kbin-riscv64`!)**:
                · **`KT-420c`** *(ĐANG CHẠY — slot 2, `task/kt420c` từ `cf6c24ed`)*: 2,5 h, chủ `spec/abi.toml` `Tcb.Exec` + `invoke_exec.rs` + `rv` thật + `rt::exec_at` (**KHÔNG** mở `KT-419c`/`KT-419e` song song trong lúc `KT-420c` chạy!).
                · **`KT-419c`** *(mở song song `KT-419e` sau `KT-420c`)*: 2,5 h, chủ `spec/abi.toml` chỉ gỡ `GetMsi` + `a64` GIC SPI + `x64` IOAPIC `comirq→apic` + `a64` MAIR-device + TAP `a64`/`x64`.
                · **`KT-419e`** *(mở song song `KT-419c` — **0 % chồng tệp!**)*: 1,5 h, **0 `spec/`**, **0 `vifast-core`**, **0 `v2/user/Cargo.{toml,lock}`** — `suite-irq`/`ktest-irq` `rv` + `v2/user/programs/irq_mmio.rs` `#![forbid(unsafe_code)]`: Device Untyped `UART0_BASE` → `Frame.Map device=true` → `MmioRegion::read_u8(5)` `LSR` + ca âm `DEVICE+EXEC ⇒ WxViolation` + `objdump`.
                **`BLOCKED` thuần theo DAG (22 — 100 % PRE-APPROVED `D2-271`/`D2-274`)**: `KT-419b` (W8i-1, phụ thuộc `419c, 419e`),
                `KT-419d` ∥ `KT-419f` (W8i-2, 0 % chồng tệp!), `KT-420e` (W8j-3, rv + pcidrv) → `KT-420f` (a64/x64, ∥ W9 Đợt A),
                `KT-421`/`421b`/`421c`, `KT-422`/`422b`/`422c`, `KT-423`/`423c`/`423d`/`423i`/`423f`, `KT-423b`/`423g`/`423h`, `KT-424b`/`424c`/`424`.
ĐANG CHẠY    : **`KT-420c` (W8j-1) — luồng duy nhất** (slot 2, `task/kt420c` từ `cf6c24ed`; theo `D2-273` KHÔNG mở
                `KT-419c`/`KT-419e` song song vì trùng `spec/abi.toml` + `kbin-riscv64`): `Tcb.Exec` (16) → core,
                `invoke_exec.rs`, riscv64 cài thật (ELF từ PA `elf_frame` dưới `with_kernel_root`, W^X/guard/stack,
                trả `a1=entry`), a64/x64 `NotSupported 18`, `ktest_exec` TAP, `vifast_rt::exec::exec_at`.
                **LỆNH KẾ TIẾP CHO LEAD (`D2-274` — 0 CÂU HỎI CÒN MỞ TỚI HẾT `KT-424`!)**:
                1. **Giữ trọn `KT-420c`** → T1 → merge → **T2 `main` trước `09:50 JST`** (cấm tạo/xoá worktree khi T2 chạy!).
                2. **Cao điểm 1 (`10:00–13:00 JST`)**: **`L1-full 400k`** phủ gộp `417l` + W8h-1 + `420c` (§6.3).
                3. **Thấp điểm (`13:00–15:00` / `19:00+ JST`)**: `git pull --ff-only` nhận `D2-274` → mở **`KT-419c` ∥ `KT-419e`** (0 % chồng tệp) → T2 → **`KT-419b`** (2,5 h: `IoTable` 816 B + **`VM_MAX_UNTYPEDS 4→6`** +496 B ⇒ 1 lần tái neo 8 pin lên `181.424 B`, dư `3.408 B` dưới `184.832 B`!) → **`KT-419d` ∥ `KT-419f`** (0 % chồng tệp!) → **`KT-420e`** (2,5 h, `rv` slots `35..39` + `Frame.GetAddress` + `pcidrv` 6 host test) → **`KT-420f` ∥ W9 Đợt A (`421`/`422`/`423`)** (R2: crate U-mode 0 chạm `v2/kernel/`/`v2/test/boot/`, QEMU nối ở 3 cutover tuần tự `421c → 422c → 423i → 423f`, `nvmesrv` nạp qua `exec(path)` = **0 dòng `v2/kernel/` thật**) → **`KT-424b` ∥ `KT-424c`** → **`KT-424`**.
                4. **Cao điểm 2 (`15:00–19:00 JST`)**: **`v2 mutants --all`** (37 mục) + T2 gộp lô.
MÁY (sim)     : `size_of::<Machine<StaticStore, TestObserver>>()` = **180.112** B trên `main` `cf6c24e`/`7de2fd3` (đo trực tiếp 2026-12-01: `vifast-core` **209/209 PASS**, `footprint` **6/6 PASS**, `vifast-urt` **43/43 PASS**)
                (`parts=31`, `Cap=32`, `caps[512]=16384`, `Meta=48`, `vm=7400` [`mappings=1024`, `flushes=256`,
                `untypeds=992`, `obj_meta=5128`], **`irqs[16]+free[16]=288`**, `scalars=311`, `padding=1`, `MachineNoop=166848`, `TestObserver=13264`)
                / trần KT-312 **184.832** (dư **4.720**; dự kiến sau `KT-419b` `+816 IoTable +496 VM_MAX_UNTYPEDS 4→6` = **181.424 B**, dư **3.408 B**!) / pin D2-84 **196.608** / General `VmTables`
                **29.064** ≤ **32.768**, `UntypedStore` **621.696** ≤ **655.360**.
CHẠY NẶNG     : **Trên `KT-417l` (`3a6dbb88`)**: **PASS 100 %** (`c54a7fb`: T2 `84/84` 780 s, `L1-medium` 40k `165 s`, `mutants --all` **36/36 KILLED**, `Miri` `7530 s dirty=0`). **Trên W8h-1 (`cf6c24ed`/`7de2fd3`)**: **T2 PASS `84/84` (`816 s`)** + `mut-irq-no-ack` KILLED (`14,6 s`); `L1-full 400k` hẹn Cao điểm 1 `10:00–13:00 JST`, `mutants --all` (37 mục) hẹn Cao điểm 2 `15:00–19:00 JST`.
=== HẾT KHỐI HIỆN TẠI — mọi mục dưới đây là LỊCH SỬ ===
```
