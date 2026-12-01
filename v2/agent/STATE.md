# STATE — ViFastOs v2

Người ghi: **Agent 2** dòng OS. Cập nhật **sau mỗi bước** (để nén ngữ cảnh bất cứ lúc nào).
Khởi tạo: 2026-11-12 bởi người điều phối (vòng vá sau review). Cập nhật lần đầu: 2026-11-12 bởi Agent 2.
**Lịch sử KT-01..KT-329** (vòng 1 → vòng 25) đã tách sang [`archive/STATE-chu-ky-1.md`](archive/STATE-chu-ky-1.md) — **đọc-only**, giữ nguyên văn.

Khối dưới là **nguồn trạng thái hiện tại duy nhất**: lead và sub-agent đọc/ghi **trong** khối.
Cập nhật bằng cách thay nội dung giữa hai dòng mốc; **không** đổi định dạng hai dòng mốc.

```
=== KHỐI TRẠNG THÁI HIỆN TẠI (duy nhất) — cập nhật 2026-12-01 13:00 JST (Lead: **KT-417i + heavy L1-medium/Miri PASS**; **đang chạy `KT-417j` từ 12:58 JST**) ===
> **Quy ước giờ (Lead, 2026-12-01)**: mọi mốc trong `STATE.md`/`BLOCKED.md`/`JOURNAL/**` của Lead dùng **JST (UTC+9)**.
> `QUEUE.md`/`DECISIONS.md` của Agent 0 vẫn ghi **UTC** (chủ sở hữu Agent 0) — đối chiếu **JST = UTC + 9**.
> Log máy (`.log`, `meta.txt`) và tên thư mục `nightly-YYYYMMDD-HHMMSS` giữ **UTC** nguyên bản (bằng chứng máy, không đổi).
> Khung `D2-256`: Cao điểm 1 **10:00–13:00**, khe thấp điểm trưa **13:00–15:00**, Cao điểm 2 **15:00–19:00**,
> thấp điểm chính **19:00–10:00 (+1)**, biên an toàn **09:50** & **14:50** JST.
HEAD          : **`1ac60381`** (`origin/main`; **cây mã `KT-417i` = `fb9ba7a0`**; commit sau chỉ tài liệu/bằng chứng).
                **T2 PASS `84/84 failed=0` trên `main` @`37c1e40e`** (764,3 s, 09:54:45–10:07:43 JST) ⇒ `KT-417i`
                **đạt DONE** (48/59 = 81,4 %; Agent 0 lật `QUEUE`). Trước: `ec10c46d` 84/84 (W8f), `f55cbef4` 84/84.

PUSH          : `origin/main` = đồng bộ ngay sau commit `D2-268`.
KẾ HOẠCH      : **DUY NHẤT [`KE-HOACH-KIEN-TRUC.md`](../../KE-HOACH-KIEN-TRUC.md)** (`D2-259`..`D2-268`,
                **59 task ≤ 3 h** trong dải `KT-400..KT-424`, 4 Chặng — **0 chờ duyệt**).
                Agent 0 `D2-268` đã: (1) thẩm định `KT-417i` (`fb9ba7a0`: T1 PASS `85/69/16/0`, 170/170 core tests,
                chờ T2 Cao điểm 1 `10:00 JST` để chốt `DONE` ⇒ **48/59 = 81,4 %**); (2) **gỡ trước 4 bẫy chết người**
                cho chuỗi cắt đổi cuối: chống split-brain `user/load` ↔ 7 ktest U-mode, cài `KernelRootArchVm` chống
                fault `satp`/physmap, chuyển `resolve_addr`/`classify_u_fault` walk trực tiếp từ CSR `satp` (chống
                self-deadlock `IrqMcsLock`), và nối đủ `CNode.Revoke` (`invoke.rs:1005` → `revoke_with_vm`);
                (3) tinh chỉnh ranh giới 0 split-brain thành 3 bước ≤ 3 h: **`KT-417j`** (lõi + `a64`/`x64` 100 % +
                `KernelRootArchVm` + `resolve_addr`/`trap` + 5 ktest độc lập) → **`KT-417k`** (cắt đổi nguyên tử toàn bộ
                U-mode `rv` + 7 ktest U-mode + B6, `aobj::machine()` `78→0`) → **`KT-417l`** (phá dỡ động cơ cũ +
                `git rm core_foreign.rs` + B7 = 0, khép **100 % Chặng 2**!). Phụ thuộc `KT-419`/`KT-420c` → `KT-417l`.
CỔNG          : **T2 PASS 84/84 @`37c1e40e` trên `main`** (mới nhất, 764,3 s — `KT-417i`; Agent 0 thẩm định
                độc lập 170/170 test); **T1 PASS 85/69/16/0 @`fb9ba7a0`**. Trước: `ec10c46d` 84/84 (W8f, gồm
                `x86_64 -cpu max` 50/50 SMEP+SMAP), `f55cbef4` 84/84 (W8d/e), `d04f3c9f` 84/84 (W8c).

KIẾN TRÚC     : (1) 1 Cây Cap/MDB: `KT-417..417h` **DONE** → **`KT-417i` (`READY`, T1 PASS chờ T2)** → `KT-417j` → `KT-417k` → `KT-417l`;
                (2) Lõi Kép DONE (`StaticStore` 179.824 B + `UntypedStore` 621.696 B); (3) User Space `KT-420/420b` DONE
                (`boot_abi=2` 3 trường 6 B + Ratchet Sunset `EP_NAMES ≤ 17`) → `KT-420c`; (4) Hardening & Audit cổng
                (`KT-418..418d`, `KT-408f/408g`): **ĐÓNG 100 %** (`HARDENING_REQUIRE_FULL=1`, `soak-x86_64 -cpu max 600/600`!).
TASK          : **401 task** — **DONE (389 task)** / **1 READY** [`KT-417i` — **đã T2 PASS @`37c1e40e`**, chờ Agent 0
                lật] / **11 BLOCKED** (Đại tu: **48/59 = 81,4 %** sau T2, Chặng 2: 25/28, 0 chờ duyệt).

ĐANG CHẠY    : **`KT-417j` (W8g-2, 2,5 h)** — sub-agent `kt417j-impl` trên nhánh `task/kt417j` từ **12:58 JST**
                (dự kiến xong ~15:30 JST): `invoke_vm.rs` 6 phép + `KernelRootArchVm` + walk `satp` + boot a64/x64
                + migrate 5 tệp ktest (đích `aobj::machine()` 89→78). Heavy cây `KT-417i` đã xong trước đó: **L1-medium PASS** (165 s)
                và **Miri PASS 7514 s** (`dirty=0`, 10:52–12:57 JST). Ghi chú cũ: **Cao điểm 1 (10:00–13:00 JST, 0 token LLM)**: không chạy lại soak/L1-full/Miri cho bước
                additive (`D2-268` mục 4), dồn nặng sau `KT-417l`. **Khe thấp điểm trưa (13:00–15:00 JST)**: mở
                **`KT-417j`** (2,5 h, PRE-APPROVED) — `invoke_vm.rs` đủ 6 phép + `impl ArchVmOps for &mut dyn` +
                5 nhánh `vm_map` cho Frame boot + boot 3 arch (`a64` 4 chỗ, `x64` 4 chỗ) + `KernelRootArchVm` +
                `resolve_addr`/`classify_u_fault` walk từ CSR `satp` + migrate 5 tệp ktest độc lập (⇒ `89→78`);
                **Cao điểm 2 (06:00–10:00)**: merge + T2 `main`; **Thấp điểm chính (10:00–01:00)**: `KT-417k`
                (cắt đổi nguyên tử `78→0`) → T2 → `KT-417l` (phá dỡ + `git rm core_foreign.rs` + B7=0) → `W8h..W8j`.

MÁY (sim)     : `size_of::<Machine<StaticStore, TestObserver>>()` = **179.824** B trên `main` `37c1e40`/`fb9ba7a0`
                (`parts=30`, `Cap=32`, `caps[512]=16384`, `Meta=48`, `vm=7400` [`mappings=1024`, `flushes=256`,
                `untypeds=992`, `obj_meta=5128`], `scalars=311`, `padding=1`, `MachineNoop=166560`, `TestObserver=13264`,
                đo trực tiếp 2026-12-01 trên `37c1e40`: `vifast-core` 170/170 PASS)
                / trần KT-312 **184.832** (dư **5.008**) / pin D2-84 **196.608** (dư **16.784**) / General `VmTables`
                **29.064** ≤ **32.768**, `UntypedStore` **621.696** ≤ **655.360**.
CHẠY NẶNG     : **Trên cây mã `ec10c46d` (trước additive `KT-417i`) — ĐỦ bộ §6.3**: T2 `main` PASS **84/84** (774,9 s,
                gồm `x86_64 -cpu max` 50/50 SMEP+SMAP); L1-medium 10k PASS; L1-full 400k PASS; `mutants --all` **36/36
                KILLED**; **Miri PASS 7493 s** (`dirty=0`); **soak-aarch64 1000/1000**; **soak-x86_64 600/600**;
                **soak-x86_64 `-cpu max` 600/600**. Trên `fb9ba7a0` (`KT-417i`): T1 PASS `85/69/16/0`, T2 xếp `10:00 JST`.
=== HẾT KHỐI HIỆN TẠI — mọi mục dưới đây là LỊCH SỬ ===
```
