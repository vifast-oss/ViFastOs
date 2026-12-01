# STATE — ViFastOs v2

Người ghi: **Agent 2** dòng OS. Cập nhật **sau mỗi bước** (để nén ngữ cảnh bất cứ lúc nào).
Khởi tạo: 2026-11-12 bởi người điều phối (vòng vá sau review). Cập nhật lần đầu: 2026-11-12 bởi Agent 2.
**Lịch sử KT-01..KT-329** (vòng 1 → vòng 25) đã tách sang [`archive/STATE-chu-ky-1.md`](archive/STATE-chu-ky-1.md) — **đọc-only**, giữ nguyên văn.

Khối dưới là **nguồn trạng thái hiện tại duy nhất**: lead và sub-agent đọc/ghi **trong** khối.
Cập nhật bằng cách thay nội dung giữa hai dòng mốc; **không** đổi định dạng hai dòng mốc.

```
=== KHỐI TRẠNG THÁI HIỆN TẠI (duy nhất) — cập nhật 2026-12-01 15:15 JST / 06:15 UTC (Agent 0 D2-269: chốt KT-417i & KT-417j DONE, duyệt KT-417k 87→0, đóng 15/15 câu hỏi RECON & tách W8h–W8j ≤ 3 h) ===
> **Quy ước giờ (Lead, 2026-12-01)**: mọi mốc trong `STATE.md`/`BLOCKED.md`/`JOURNAL/**` của Lead dùng **JST (UTC+9)**.
> `QUEUE.md`/`DECISIONS.md` của Agent 0 vẫn ghi **UTC** (chủ sở hữu Agent 0) — đối chiếu **JST = UTC + 9**.
> Log máy (`.log`, `meta.txt`) và tên thư mục `nightly-YYYYMMDD-HHMMSS` giữ **UTC** nguyên bản (bằng chứng máy, không đổi).
> Khung `D2-256`: Cao điểm 1 **10:00–13:00**, khe thấp điểm trưa **13:00–15:00**, Cao điểm 2 **15:00–19:00**,
> thấp điểm chính **19:00–10:00 (+1)**, biên an toàn **09:50** & **14:50** JST.
HEAD          : **`a6727a49`** (`origin/main`; cây mã đo vẫn là `KT-417j` = `64fa4286`, T2 PASS 84/84 782 s; `KT-417k` **chưa commit** trên nhánh, đang chờ quyết định bảng object).
                **`KT-417i`** (`37c1e40e`, T2 PASS `84/84` 764,3 s + L1-medium 10k 165 s + Miri 7514 s `dirty=0`)
                & **`KT-417j`** (`64fa4286`, T2 PASS `84/84` 782 s, `vifast-core` **182/182 PASS**, `a64`/`x64` 0 `add_foreign_object`)
                đều đã **CHỐT `DONE`**.
PUSH          : `origin/main` = đồng bộ ngay sau commit `D2-269`.
KẾ HOẠCH      : **DUY NHẤT [`KE-HOACH-KIEN-TRUC.md`](../../KE-HOACH-KIEN-TRUC.md)** (`D2-259`..`D2-269`,
                **62 task ≤ 3 h** trong dải `KT-400..KT-424`, 4 Chặng — **0 chờ duyệt**).
                Agent 0 `D2-269` đã: (1) chốt **`KT-417i`** & **`KT-417j`** `DONE` (**49/62 = 79,0 %**, Chặng 2 **26/28 DONE**);
                (2) duyệt chuyển 5 tệp ktest `rv` → **`KT-417k`** (`READY`, đang chạy `87→0`, ngoại lệ 3,5–4 h 1 lần) +
                **2 luật T0-review bắt buộc** (giữ `Machine::retype` trả `NotSupported` cho VM & giữ nguyên `Machine::revoke`) +
                chỉ đạo **§6.3 tiết kiệm ~2,5 h** (chỉ T2 trên `KT-417k`, dồn `mutants`/`L1`/`Miri` sang **`KT-417l`**!);
                (3) đóng **15/15 câu hỏi RECON** và tách chuẩn ≤ 3 h: **`KT-419` → `KT-419c`** (W8h),
                **`KT-419b` → `KT-419d`** (W8i), **`KT-420c` & `KT-420d`** (W8j; `KT-420d` 0 % chồng tệp chạy song song W8h!).
CỔNG          : **T2 PASS 84/84 @`64fa4286` trên `main`** (mới nhất, 782 s — `KT-417j`, kiểm độc lập `vifast-core` 182/182 PASS).
                Trước: `37c1e40e` 84/84 (764,3 s, `KT-417i`), `ec10c46d` 84/84 (W8f, `x86_64 -cpu max` 50/50 SMEP+SMAP),
                `f55cbef4` 84/84 (W8d/e), `d04f3c9f` 84/84 (W8c).
KIẾN TRÚC     : (1) 1 Cây Cap/MDB: `KT-417..417j` **DONE** → **`KT-417k` (`READY` đang chạy `87→0`)** → `KT-417l` (B7 = 0, khép 100 % Chặng 2!);
                (2) Lõi Kép DONE (`StaticStore` 179.824 B + `UntypedStore` 621.696 B); (3) User Space `KT-420/420b` DONE → `KT-420c`/`420d`;
                (4) Hardening & Audit cổng (`KT-418..418d`, `KT-408f/408g`): **ĐÓNG 100 %** (`soak-x86_64 -cpu max 600/600`!).
TASK          : **404 task** — **DONE (391 task)** / **1 READY** / **12 BLOCKED** (Đại tu: **49/62 = 79,0 % DONE**, Chặng 2: **26/28 DONE**, **0 chờ duyệt**).
                **`READY` (đang chạy 1 luồng duy nhất)**:
                · **`KT-417k`** (W8g-3 — cắt đổi nguyên tử U-mode `rv` + 12 ktest `rv` + B6, `aobj::machine()` `87→0`)
                **`BLOCKED` thuần theo DAG (12)**: `KT-417l` (W8g-4), `KT-419` (W8h-1), `KT-419c` (W8h-2),
                `KT-419b` (W8i-1), `KT-419d` (W8i-2), `KT-420c` (W8j-1), `KT-420d` (W8j-2, song song W8h!),
                `KT-421`, `KT-422`, `KT-423`, `KT-423b`, `KT-424`.
ĐANG CHẠY    : **`KT-417k` (W8g-3, cắt đổi nguyên tử `87→0` `aobj::machine()`)** — sub-agent `kt417k-impl` trên `task/kt417k`
                (slot 2, từ **14:39 JST** trước biên `14:50 JST`, ngoại lệ ngân sách 3,5–4 h đã duyệt ở `D2-269`; **cấm mở sub-agent mới**
                trong Cao điểm 2 `15:00–19:00 JST`).
                **LỆNH KẾ TIẾP CHO LEAD (`D2-269`)**:
                1. Khi `kt417k-impl` xong: `git pull --ff-only` lấy `D2-269` → **T0-review kiểm cứng 2 luật** (`Machine::retype`
                   `lifecycle.rs:54` vẫn trả `NotSupported` cho VM; `Machine::revoke` nguyên vẹn) → T1 → merge `--no-ff` `main` →
                   chạy **T2 `gate --fast` trên `main`** (**KHÔNG chạy lặp `mutants --all`/`L1-full` ở bước này** theo §6.3!).
                2. Đúng/sau **`19:00 JST`** (`10:00 UTC`, Thấp điểm chính `0,5×`): mở **`KT-417l`** (2 h, xoá `vm::Machine<A>`/`VmObjHead`/
                   `obj.rs:94` + `git rm core_foreign.rs` + 7/7 đích B7 = 0 — **KHÉP 100 % CHẶNG 2!**) → T1 → merge → chạy **1 đợt heavy
                   hợp nhất** trên `KT-417l` (`T2` + `L1-medium` 40k + `mutants --all` + `Miri`, `L1-full` 400k để Cao điểm 1 mai).
                3. Sau `KT-417l`: mở song song **0 % chồng tệp** **`KT-419` (W8h-1) ∥ `KT-420d` (W8j-2)** → **`KT-419c` (W8h-2)** →
                   **`KT-419b` (W8i-1)** → **`KT-419d` (W8i-2)** → **`KT-420c` (W8j-1)** → **`W9` (`KT-421` ∥ `422` ∥ `423`)**.
MÁY (sim)     : `size_of::<Machine<StaticStore, TestObserver>>()` = **179.824** B trên `main` `08e3ee6`/`64fa4286`
                (`parts=30`, `Cap=32`, `caps[512]=16384`, `Meta=48`, `vm=7400` [`mappings=1024`, `flushes=256`,
                `untypeds=992`, `obj_meta=5128`], `scalars=311`, `padding=1`, `MachineNoop=166560`, `TestObserver=13264`,
                đo trực tiếp 2026-12-01 trên `08e3ee6`: `vifast-core` **182/182 PASS**)
                / trần KT-312 **184.832** (dư **5.008**) / pin D2-84 **196.608** (dư **16.784**) / General `VmTables`
                **29.064** ≤ **32.768**, `UntypedStore` **621.696** ≤ **655.360**.
CHẠY NẶNG     : **Trên `KT-417j` (`64fa4286`)**: T2 `main` PASS **84/84** (782 s). **Trên `KT-417i` (`37c1e40e`)**: T2 **84/84**
                (764,3 s), `L1-medium` 10k PASS (165 s), **Miri PASS 7514 s** (`dirty=0`). **Trên `W8f` (`ec10c46d`)**:
                L1-full 400k PASS, `mutants --all` **36/36 KILLED**, `soak-aarch64 1000/1000`, `soak-x86_64 600/600`,
                **`soak-x86_64 -cpu max 600/600`**. Đợt heavy hợp nhất kế tiếp: sau **`KT-417l`** (§6.3).
=== HẾT KHỐI HIỆN TẠI — mọi mục dưới đây là LỊCH SỬ ===
```
