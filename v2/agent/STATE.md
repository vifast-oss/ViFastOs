# STATE — ViFastOs v2

Người ghi: **Agent 2** dòng OS. Cập nhật **sau mỗi bước** (để nén ngữ cảnh bất cứ lúc nào).
Khởi tạo: 2026-11-12 bởi người điều phối (vòng vá sau review). Cập nhật lần đầu: 2026-11-12 bởi Agent 2.
**Lịch sử KT-01..KT-329** (vòng 1 → vòng 25) đã tách sang [`archive/STATE-chu-ky-1.md`](archive/STATE-chu-ky-1.md) — **đọc-only**, giữ nguyên văn.

Khối dưới là **nguồn trạng thái hiện tại duy nhất**: lead và sub-agent đọc/ghi **trong** khối.
Cập nhật bằng cách thay nội dung giữa hai dòng mốc; **không** đổi định dạng hai dòng mốc.

```
=== KHỐI TRẠNG THÁI HIỆN TẠI (duy nhất) — cập nhật 2026-12-02 04:55 JST / 2026-12-01 19:55 UTC (Agent 0 D2-273: chốt vô điều kiện W8h-1 KT-420d & KT-419 DONE [T2 PASS 84/84 @cf6c24ed 816 s], duyệt PA (a) tách KT-419e, KT-420c đang chạy, mở cặp KT-419c ∥ KT-419e!) ===
> **Quy ước giờ (Lead, 2026-12-01)**: mọi mốc trong `STATE.md`/`BLOCKED.md`/`JOURNAL/**` của Lead dùng **JST (UTC+9)**.
> `QUEUE.md`/`DECISIONS.md` của Agent 0 vẫn ghi **UTC** (chủ sở hữu Agent 0) — đối chiếu **JST = UTC + 9**.
> Log máy (`.log`, `meta.txt`) và tên thư mục `nightly-YYYYMMDD-HHMMSS` giữ **UTC** nguyên bản (bằng chứng máy, không đổi).
> Khung `D2-256`: Cao điểm 1 **10:00–13:00**, khe thấp điểm trưa **13:00–15:00**, Cao điểm 2 **15:00–19:00**,
> thấp điểm chính **19:00–10:00 (+1)**, biên an toàn **09:50** & **14:50** JST.
HEAD          : **`7de2fd3`** (`origin/main` + **`D2-273`**; **`KT-417l` heavy PASS** [`c54a7fb`: L1-medium 40k `165 s`, `mutants 36/36 KILLED`, Miri `7530 s dirty=0`];
                **W8h-1 CHỐT T2 PASS `84/84 failed=0` `@cf6c24ed` (`816 s`)**: **`KT-420d`** [vá F1 `DmaRegion` + F3 cổng, `vifast-urt` **43/43 PASS**, T1 `792 s`] &
                **`KT-419`** [vá 4 lỗi review, `vifast-core` **209/209 PASS**, `Machine 180.112 B` `PARTS=31`, `mut-irq-no-ack` KILLED `14,6 s`, T1 `685 s`,
                gạch 4b MMIO `UART0` U-mode tách sang **`KT-419e`**] đều đã **CHỐT VÔ ĐIỀU KIỆN `DONE`**!).
PUSH          : `origin/main` = đồng bộ ngay sau commit `D2-273`.
KẾ HOẠCH      : **DUY NHẤT [`KE-HOACH-KIEN-TRUC.md`](../../KE-HOACH-KIEN-TRUC.md)** (`D2-259`..`D2-273`,
                **73 task ≤ 3 h** trong dải `KT-400..KT-424`, 4 Chặng — **0 chờ duyệt**).
                - **🎉 CHẶNG 0 (`9/9`), CHẶNG 1 (`12/12`), CHẶNG 2 (`28/28`) ĐÓNG 100 %**!
                - **CHẶNG 3 (`4/24 DONE` + `3 READY` + `17 BLOCKED`)**: W8h-1 (`KT-419`, `KT-420d`) DONE; **`KT-420c`** đang thi công (slot 2) → kế tiếp mở đồng thời **`KT-419c` ∥ `KT-419e`** (0 % chồng tệp, triệt tiêu 100 % 1,5 h phát sinh của `KT-419e`!).
CỔNG          : **T2 PASS `84/84 failed=0` `@cf6c24ed` trên `main` (`816 s`, `04:33:15–04:46:50 JST`, `7de2fd3`)** — mới nhất sau 5 vá `review-w8h1`!
                Kiểm độc lập `@cf6c24e`/`7de2fd3`: `vifast-core` **209/209 PASS**, `footprint` **6/6 PASS** (`180.112 B`),
                `vifast-urt` **43/43 PASS**, `objdump --selftest` PASS, `check_abi` **31/31**, `check_reserved` **5/5**, `B1.1 ratchet` `3/23/stale=0`.
KIẾN TRÚC     : (1) **1 Cây Cap/MDB (`KT-417..417l`): DONE 100 %** (7/7 B7 = 0, L1-medium 40k + mutants 36/36 + Miri 7530 s PASS);
                (2) **Lõi Kép (`StaticStore` 180.112 B + `UntypedStore` 621.696 B): DONE 100 %**;
                (3) **Hardening & Audit cổng (`KT-418..418d`, `KT-408c..g`): DONE 100 %**;
                (4) **Chặng 3 (`B1.2`)**: `420`/`420b`/`420d`/`419` **DONE** → **`420c` (đang chạy)** → **`(419c ∥ 419e)` [0 % chồng tệp!]** → `419b` → `419d` → `420e` → W9 → `424`.
TASK          : **415 task** — **DONE (395 task)** / **3 READY** / **17 BLOCKED** (Đại tu: **53/73 = 72,6 % DONE**, Chặng 3: `4/24 DONE`, **0 chờ duyệt**).
                **`READY` đúng DAG (3 task — giữ khoá loại trừ `spec/abi.toml` & `kbin-riscv64`!)**:
                · **`KT-420c`** *(ĐANG CHẠY — slot 2, `task/kt420c` từ `cf6c24ed`)*: 2,5 h, chủ `spec/abi.toml` `Tcb.Exec` + `invoke_exec.rs` + `rv` thật + `rt::exec_at` (**KHÔNG** mở `KT-419c`/`KT-419e` song song trong lúc `KT-420c` chạy!).
                · **`KT-419c`** *(mở song song `KT-419e` sau `KT-420c`)*: 2,5 h, chủ `spec/abi.toml` chỉ gỡ `GetMsi` + `a64` GIC SPI + `x64` IOAPIC `comirq→apic` + `a64` MAIR-device + TAP `a64`/`x64`.
                · **`KT-419e`** *(mở song song `KT-419c` — **0 % chồng tệp!**)*: 1,5 h, **0 `spec/`**, **0 `vifast-core`**, **0 `v2/user/Cargo.{toml,lock}`** — `suite-irq`/`ktest-irq` `rv` + `v2/user/programs/irq_mmio.rs` `#![forbid(unsafe_code)]`: Device Untyped `UART0_BASE` → `Frame.Map device=true` → `MmioRegion::read_u8(5)` `LSR` + ca âm `DEVICE+EXEC ⇒ WxViolation` + `objdump`.
                **`BLOCKED` thuần theo DAG (17)**: `KT-419b` (W8i-1), `KT-419d` (W8i-2),
                `KT-420e` (W8j-3, phụ thuộc `419d, 419e, 420c, 420d`), `KT-421`/`421b`/`421c`, `KT-422`/`422b`/`422c`,
                `KT-423`/`423c`/`423d`/`423f`, `KT-423b`/`423g`/`423h`, `KT-424`.
ĐANG CHẠY    : **`KT-420c` (slot 2, nhánh `task/kt420c` từ `cf6c24ed`)** — `Tcb.Exec` + `invoke_exec.rs` + `rv` thật + `ktest_exec` + `rt::exec_at`.
                **LỆNH KẾ TIẾP CHO LEAD (`D2-273`, còn ~5 h Thấp điểm `0,5×` tới biên `09:50 JST`)**:
                1. **Giữ chạy trọn `KT-420c`** (không huỷ ngang; **KHÔNG** mở `KT-419c` hay `KT-419e` song song trong lúc `KT-420c` chạy) → T1 → merge → **T2 `main` trước biên `09:50 JST`** (cấm tạo/xoá worktree trong lúc T2 chạy theo bài học `t-infra-t2-wiring.txt`!).
                2. **Cao điểm 1 (`10:00–13:00 JST` / `01:00–04:00 UTC`, 0 token LLM)**: chạy **`L1-full 400k`** trên `main` mới nhất (phủ gộp **`KT-417l` + `KT-419` + `KT-420d` + `KT-420c`** trong 1 lần theo §6.3!).
                3. **Khe thấp điểm trưa (`13:00–15:00 JST`) / Thấp điểm tối (`19:00 JST`)**: `git pull --ff-only` nhận `D2-273` → mở ngay **2 slot song song `KT-419c` (2,5 h) ∥ `KT-419e` (1,5 h)** (**0 % chồng tệp**, triệt tiêu 100 % 1,5 h phát sinh!) → T1 → merge → T2 → tiếp `KT-419b` → `KT-419d` → `KT-420e` → W9!
                4. **Cao điểm 2 (`15:00–19:00 JST`)**: chạy **`v2 mutants --all`** (37 mục gồm `mut-irq-no-ack`) + T2 gộp lô.
MÁY (sim)     : `size_of::<Machine<StaticStore, TestObserver>>()` = **180.112** B trên `main` `cf6c24e`/`7de2fd3` (đo trực tiếp 2026-12-01: `vifast-core` **209/209 PASS**, `footprint` **6/6 PASS**, `vifast-urt` **43/43 PASS**)
                (`parts=31`, `Cap=32`, `caps[512]=16384`, `Meta=48`, `vm=7400` [`mappings=1024`, `flushes=256`,
                `untypeds=992`, `obj_meta=5128`], **`irqs[16]+free[16]=288`**, `scalars=311`, `padding=1`, `MachineNoop=166848`, `TestObserver=13264`)
                / trần KT-312 **184.832** (dư **4.720** cho `IoTable` ~816 B) / pin D2-84 **196.608** (dư **16.496**) / General `VmTables`
                **29.064** ≤ **32.768**, `UntypedStore` **621.696** ≤ **655.360**.
CHẠY NẶNG     : **Trên `KT-417l` (`3a6dbb88`)**: **PASS 100 %** (`c54a7fb`: T2 `84/84` 780 s, `L1-medium` 40k `165 s`, `mutants --all` **36/36 KILLED**, `Miri` `7530 s dirty=0`). **Trên W8h-1 (`cf6c24ed`/`7de2fd3`)**: **T2 PASS `84/84` (`816 s`)** + `mut-irq-no-ack` KILLED (`14,6 s`); `L1-full 400k` hẹn Cao điểm 1 `10:00–13:00 JST`, `mutants --all` (37 mục) hẹn Cao điểm 2 `15:00–19:00 JST`.
=== HẾT KHỐI HIỆN TẠI — mọi mục dưới đây là LỊCH SỬ ===
```
