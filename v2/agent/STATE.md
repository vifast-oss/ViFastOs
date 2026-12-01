# STATE — ViFastOs v2

Người ghi: **Agent 2** dòng OS. Cập nhật **sau mỗi bước** (để nén ngữ cảnh bất cứ lúc nào).
Khởi tạo: 2026-11-12 bởi người điều phối (vòng vá sau review). Cập nhật lần đầu: 2026-11-12 bởi Agent 2.
**Lịch sử KT-01..KT-329** (vòng 1 → vòng 25) đã tách sang [`archive/STATE-chu-ky-1.md`](archive/STATE-chu-ky-1.md) — **đọc-only**, giữ nguyên văn.

Khối dưới là **nguồn trạng thái hiện tại duy nhất**: lead và sub-agent đọc/ghi **trong** khối.
Cập nhật bằng cách thay nội dung giữa hai dòng mốc; **không** đổi định dạng hai dòng mốc.

```
=== KHỐI TRẠNG THÁI HIỆN TẠI (duy nhất) — cập nhật 2026-12-01 09:42 JST / 2026-12-01 00:42 UTC (Agent 0 D2-268: thẩm định KT-417i @fb9ba7a0 [T1 PASS chờ T2 01:00 UTC] & tinh chỉnh 0 split-brain KT-417j → KT-417k → KT-417l) ===
HEAD          : `37c1e40` (`origin/main` — cây mã `KT-417i` là `fb9ba7a0`, **đã kiểm T1 PASS `85/69/16/0`, chờ T2 Cao điểm 1 `01:00 UTC`**; cây mã T2 gần nhất là `ec10c46d` `84/84`) + commit `D2-268` của Agent 0.
                **`KT-417i` đạt thẩm định mã nguồn**: `vifast-core` **170/170 PASS** (+14 ca mới), mọi tệp `< 1.500` LOC,
                pin `179.824 B` không đổi, 0 đụng call-site; giữ `READY` chờ T2 `main` theo `AGENTS.md` §6.1.
PUSH          : `origin/main` = đồng bộ ngay sau commit `D2-268`.
KẾ HOẠCH      : **DUY NHẤT [`KE-HOACH-KIEN-TRUC.md`](../../KE-HOACH-KIEN-TRUC.md)** (`D2-259`..`D2-268`,
                **59 task ≤ 3 h** trong dải `KT-400..KT-424`, 4 Chặng — **0 chờ duyệt**).
                Agent 0 `D2-268` đã: (1) thẩm định `KT-417i` (`fb9ba7a0`: T1 PASS `85/69/16/0`, 170/170 core tests,
                chờ T2 Cao điểm 1 `01:00 UTC` để chốt `DONE` ⇒ **48/59 = 81,4 %**); (2) **gỡ trước 4 bẫy chết người**
                cho chuỗi cắt đổi cuối: chống split-brain `user/load` ↔ 7 ktest U-mode, cài `KernelRootArchVm` chống
                fault `satp`/physmap, chuyển `resolve_addr`/`classify_u_fault` walk trực tiếp từ CSR `satp` (chống
                self-deadlock `IrqMcsLock`), và nối đủ `CNode.Revoke` (`invoke.rs:1005` → `revoke_with_vm`);
                (3) tinh chỉnh ranh giới 0 split-brain thành 3 bước ≤ 3 h: **`KT-417j`** (lõi + `a64`/`x64` 100 % +
                `KernelRootArchVm` + `resolve_addr`/`trap` + 5 ktest độc lập) → **`KT-417k`** (cắt đổi nguyên tử toàn bộ
                U-mode `rv` + 7 ktest U-mode + B6, `aobj::machine()` `78→0`) → **`KT-417l`** (phá dỡ động cơ cũ +
                `git rm core_foreign.rs` + B7 = 0, khép **100 % Chặng 2**!). Phụ thuộc `KT-419`/`KT-420c` → `KT-417l`.
CỔNG          : **T1 PASS 85/69/16/0 @`fb9ba7a0` (`KT-417i`, chờ T2 `01:00 UTC`)**; **T2 PASS 84/84 @`ec10c46d`**
                (774,9 s — gồm `x86_64 -cpu max` 50/50 SMEP+SMAP). Trước: `f55cbef4` 84/84, `d04f3c9f` 84/84, `09e69e4a` 83/83.
KIẾN TRÚC     : (1) 1 Cây Cap/MDB: `KT-417..417h` **DONE** → **`KT-417i` (`READY`, T1 PASS chờ T2)** → `KT-417j` → `KT-417k` → `KT-417l`;
                (2) Lõi Kép DONE (`StaticStore` 179.824 B + `UntypedStore` 621.696 B); (3) User Space `KT-420/420b` DONE
                (`boot_abi=2` 3 trường 6 B + Ratchet Sunset `EP_NAMES ≤ 17`) → `KT-420c`; (4) Hardening & Audit cổng
                (`KT-418..418d`, `KT-408f/408g`): **ĐÓNG 100 %** (`HARDENING_REQUIRE_FULL=1`, `soak-x86_64 -cpu max 600/600`!).
TASK          : **401 task** — **DONE (389 task)** / **1 READY** / **11 BLOCKED** (Đại tu: **47/59 DONE**, **48/59 = 81,4 %** sau T2 `01:00 UTC`, **0 chờ duyệt**).
                **`READY` (đã merge `fb9ba7a0` + T1 PASS, CHỜ T2 Cao điểm 1 `01:00 UTC`)**:
                · **`KT-417i`** (W8g-1 — API `vm/compat.rs` + `SyscallEnv::arch_vm` + `vm/boot.rs` `add_boot_{frame,vspace}` + `vspace_root_and_asid_by_obj`)
                **`BLOCKED` thuần theo DAG (11)**: `KT-417j` (W8g-2, PRE-APPROVED), `KT-417k` (W8g-3, PRE-APPROVED),
                `KT-417l` (W8g-4, PRE-APPROVED, khép 100 % Chặng 2!), `KT-419` (W8h), `KT-419b` (W8i), `KT-420c` (W8j),
                `KT-421`, `KT-422`, `KT-423`, `KT-423b`, `KT-424`.
ĐANG CHẠY    : (không — **LỆNH HÀNH ĐỘNG NGAY cho Lead theo lịch `D2-256`, đang sát biên `00:50 UTC` Thứ 3**):
                1. **Cao điểm 1 (`01:00–04:00 UTC` Thứ 3, giá `2×`, 0 token LLM — SẮP BẮT ĐẦU)**: `git pull --ff-only`,
                   chạy **T2 `gate --fast` trên `main`** (`fb9ba7a0` / post-`D2-268`) chứng nhận `KT-417i` = `DONE`
                   (**48/59 = 81,4 %**; không chạy lại soak/L1-full/Miri ở bước additive này, dồn sau `KT-417l` §6.3).
                   **Cấm mở sub-agent trong `01:00–04:00 UTC`.**
                2. **Khe thấp điểm trưa (`04:00–06:00 UTC`, 2 h giá `0,5×`, dừng mở mới `05:50 UTC`)**: mở ngay **`KT-417j`**
                   (W8g-2, 0 split-brain: `invoke_vm.rs` 6 phép gồm `CNode.Revoke` + `&mut dyn ArchVmOps` + 5 nhánh `vm_map`
                   Frame boot + 100 % `a64`/`x64` `add_boot_*` + `KernelRootArchVm` + `resolve_addr`/`trap` qua `satp` +
                   5 ktest độc lập `rv`) → T1 PASS → **Cao điểm 2 (`06:00–10:00 UTC`)** merge + T2 `main`.
                3. **Thấp điểm chính (`10:00–01:00 UTC +1`, 15 h giá `0,5×`)**: chạy liền mạch **`KT-417k`** (cắt đổi
                   nguyên tử U-mode `rv` + 7 ktest U-mode + B6, `aobj::machine()` `78→0`) → T2 → **`KT-417l`** (xoá động
                   cơ cũ + `git rm core_foreign.rs` + B7 = 0, khép **100 % Chặng 2**! T2 + `L1-medium` 40k + Miri) →
                   **`W8h` (`KT-419`)** → **`W8i` (`KT-419b`)** → **`W8j` (`KT-420c`)**.
MÁY (sim)     : `size_of::<Machine<StaticStore, TestObserver>>()` = **179.824** B trên `main` `37c1e40`/`fb9ba7a0`
                (`parts=30`, `Cap=32`, `caps[512]=16384`, `Meta=48`, `vm=7400` [`mappings=1024`, `flushes=256`,
                `untypeds=992`, `obj_meta=5128`], `scalars=311`, `padding=1`, `MachineNoop=166560`, `TestObserver=13264`,
                đo trực tiếp 2026-12-01 trên `37c1e40`: `vifast-core` 170/170 PASS)
                / trần KT-312 **184.832** (dư **5.008**) / pin D2-84 **196.608** (dư **16.784**) / General `VmTables`
                **29.064** ≤ **32.768**, `UntypedStore` **621.696** ≤ **655.360**.
CHẠY NẶNG     : **Trên cây mã `ec10c46d` (trước additive `KT-417i`) — ĐỦ bộ §6.3**: T2 `main` PASS **84/84** (774,9 s,
                gồm `x86_64 -cpu max` 50/50 SMEP+SMAP); L1-medium 10k PASS; L1-full 400k PASS; `mutants --all` **36/36
                KILLED**; **Miri PASS 7493 s** (`dirty=0`); **soak-aarch64 1000/1000**; **soak-x86_64 600/600**;
                **soak-x86_64 `-cpu max` 600/600**. Trên `fb9ba7a0` (`KT-417i`): T1 PASS `85/69/16/0`, T2 xếp `01:00 UTC`.
=== HẾT KHỐI HIỆN TẠI — mọi mục dưới đây là LỊCH SỬ ===
```
