# STATE — ViFastOs v2

Người ghi: **Agent 2** dòng OS. Cập nhật **sau mỗi bước** (để nén ngữ cảnh bất cứ lúc nào).
Khởi tạo: 2026-11-12 bởi người điều phối (vòng vá sau review). Cập nhật lần đầu: 2026-11-12 bởi Agent 2.
**Lịch sử KT-01..KT-329** (vòng 1 → vòng 25) đã tách sang [`archive/STATE-chu-ky-1.md`](archive/STATE-chu-ky-1.md) — **đọc-only**, giữ nguyên văn.

Khối dưới là **nguồn trạng thái hiện tại duy nhất**: lead và sub-agent đọc/ghi **trong** khối.
Cập nhật bằng cách thay nội dung giữa hai dòng mốc; **không** đổi định dạng hai dòng mốc.

```
=== KHỐI TRẠNG THÁI HIỆN TẠI (duy nhất) — cập nhật 2026-12-01 08:15 JST / 2026-11-30 23:15 UTC (Agent 0 D2-267: chốt W8f DONE 47/58 = 81,0 %, đóng trọn 5 nút chặn B1/B4/B2-B3/B6/B7 & tách chuẩn KT-417i [READY] → KT-417j → KT-417k) ===
HEAD          : `8cb9b88` (`origin/main` — cây mã đo T2 & đủ bộ heavy là `ec10c46d`) + commit `D2-267` của Agent 0.
                **T2 PASS 84/84 failed=0 trên `main` @`ec10c46d`**: `# gate-steps registered=84 ran=84 skipped=0 failed=0`,
                `# step-time-total 774876 ms` (gồm hardening **`x86_64 -cpu max` 50/50 TAP + marker + halt** dưới
                SMEP+SMAP thật với `HARDENING_REQUIRE_FULL=1`). Đợt W8f chốt **`DONE`** 2/2: `KT-417h` + `KT-418d`.
PUSH          : `origin/main` = đồng bộ ngay sau commit `D2-267`.
KẾ HOẠCH      : **DUY NHẤT [`KE-HOACH-KIEN-TRUC.md`](../../KE-HOACH-KIEN-TRUC.md)** (`D2-259`..`D2-267`,
                **58 task ≤ 3 h** trong dải `KT-400..KT-424`, 4 Chặng — **0 chờ duyệt**).
                Agent 0 `D2-267` đã: (1) chốt **`KT-417h`** & **`KT-418d`** = **`DONE`** (**47/58 = 81,0 %** Đại tu,
                Chặng 2 **24/27 DONE**, **nút thắt #11 hoàn tất 100 %**); (2) đóng sạch 5 nút chặn `KT-417i`:
                **B1** chọn `SyscallEnv::arch_vm() -> Option<&mut dyn ArchVmOps>` (default `None`, 0 sửa `dispatch`/19 impl),
                **B4** duyệt `add_boot_{frame,vspace}` dùng `Meta{untyped: None}` + `VmObjMeta` thật (**0 khe Untyped thêm**,
                `root_pa`/`pa` căn trang fail-closed), **B2/B3** dùng 1 danh tính `ObjId`/`CapId` core bỏ `foreign_key`,
                **B6** duyệt cập nhật có bảng before/after dòng `ktest.sh:616/626/681` (giữ cứng `608`), **B7** chốt phạm vi
                `v2/kernel/` (`static mut MACHINE` chỉ xoá `obj.rs:94`); (3) tách chuẩn regex `^KT-[0-9]+[a-z]?$` thành
                **`KT-417i` (`READY` NGAY)** → **`KT-417j`** → **`KT-417k`** (phụ thuộc `KT-419`/`KT-420c` → `KT-417k`).
CỔNG          : **T2 PASS 84/84 @`ec10c46d` trên `main`** (mới nhất, 774,9 s — gồm `x86_64 -cpu max` 50/50 SMEP+SMAP).
                Trước: `f55cbef4` 84/84 (W8d/e), `d04f3c9f` 84/84 (W8c), `09e69e4a` 83/83; `f5f39f6d` 81/81.
KIẾN TRÚC     : (1) 1 Cây Cap/MDB: `KT-417..417h` **DONE** → **`KT-417i` (`READY`)** → `KT-417j` → `KT-417k` (3 bước cắt đổi);
                (2) Lõi Kép DONE (`StaticStore` 179.824 B + `UntypedStore` 621.696 B); (3) User Space `KT-420/420b` DONE
                (`boot_abi=2` 3 trường 6 B + Ratchet Sunset `EP_NAMES ≤ 17`) → `KT-420c`; (4) Hardening & Audit cổng
                (`KT-418..418d`, `KT-408f/408g`): **ĐÓNG 100 %** (`HARDENING_REQUIRE_FULL=1`, `soak-x86_64 -cpu max 600/600`!).
TASK          : **400 task** — **DONE (389 task)** / **1 READY** / **10 BLOCKED** (Đại tu: **47/58 = 81,0 % DONE**, **0 chờ duyệt**).
                **`READY` ngay — Đợt `W8g-1` (P0 ĐƯỜNG GĂNG, 0 chạm `spec/`, 0 đụng 89 call-site)**:
                · **Slot 1**: **`KT-417i`** (2 h — gộp trọn `spike/kt417i-a` @`35f296d9` + B1 `SyscallEnv::arch_vm` + B4
                  `add_boot_{frame,vspace}` từ `spike/kt417i-b-proto` @`2a136fd4` + helper `vspace_root_and_asid_by_obj`;
                  pin `179.824 B` không đổi)
                **`BLOCKED` thuần theo DAG (10)**: `KT-417j` (W8g-2, PRE-APPROVED), `KT-417k` (W8g-3, PRE-APPROVED, khép 100 % Chặng 2!),
                `KT-419` (W8h), `KT-419b` (W8i), `KT-420c` (W8j), `KT-421`, `KT-422`, `KT-423`, `KT-423b`, `KT-424`.
ĐANG CHẠY    : (không — **LỆNH HÀNH ĐỘNG NGAY cho Lead theo lịch `D2-256`**):
                1. **Thấp điểm chính (còn tới biên `00:50 UTC` Thứ 3, giá `0,5×`)**: `git pull --ff-only`, gộp 2 spike đã
                   T1 PASS (`spike/kt417i-a` + B1/B4 lõi từ `spike/kt417i-b-proto`) thành **`KT-417i`** (dùng `arch_vm()`)
                   → T1 PASS → merge `--no-ff` vào `main`, dọn nhánh `spike/kt417i-*`.
                2. **Cao điểm 1 (`01:00–04:00 UTC` Thứ 3, giá `2×`, 0 token LLM)**: chạy **T2 `gate --fast` trên `main`**
                   chứng nhận `KT-417i` = `DONE` (**48/58 = 82,8 %**; không chạy lại soak/L1-full/Miri ở bước additive này,
                   dồn chạy nặng sau `KT-417k` theo §6.3).
                3. **Khe thấp điểm trưa (`04:00–06:00 UTC`) & Thấp điểm chính (`10:00–01:00 UTC +1`)**: chạy liền mạch
                   **`KT-417j`** (W8g-2: đường sản phẩm + `invoke_vm.rs` + `user_run` + 5 nhánh `vm_map` + 100 % `a64`/`x64`
                   `add_boot_*` + 23 điểm `aobj::machine()` runtime `rv`) → Cao điểm 2 T2 `main` → **`KT-417k`** (W8g-3:
                   11 tệp ktest 66 điểm + xoá `vm::Machine<A>`/`VmObjHead`/`obj.rs:94`/`core_foreign.rs` + B6 + B7 = 0,
                   khép **100 % Chặng 2**!) → **`W8h` (`KT-419`)** → **`W8i` (`KT-419b`)** → **`W8j` (`KT-420c`)**.
MÁY (sim)     : `size_of::<Machine<StaticStore, TestObserver>>()` = **179.824** B trên `main` `8cb9b88`/`ec10c46d`
                (`parts=30`, `Cap=32`, `caps[512]=16384`, `Meta=48`, `vm=7400` [`mappings=1024`, `flushes=256`,
                `untypeds=992`, `obj_meta=5128`], `scalars=311`, `padding=1`, `MachineNoop=166560`, `TestObserver=13264`,
                đo trực tiếp 2026-11-30 trên `8cb9b88`: `footprint` 6/6, `kt417h_tests` 4/4 PASS)
                / trần KT-312 **184.832** (dư **5.008**) / pin D2-84 **196.608** (dư **16.784**) / General `VmTables`
                **29.064** ≤ **32.768**, `UntypedStore` **621.696** ≤ **655.360**.
CHẠY NẶNG     : **Trên cây mã `ec10c46d` — ĐỦ bộ §6.3**: T2 `main` PASS **84/84** (774,9 s, gồm `x86_64 -cpu max`
                50/50 SMEP+SMAP); L1-medium 10k PASS (164 s); L1-full 400k PASS (1399 s); `mutants --all` **36/36 KILLED**
                (110 phút); **Miri PASS 7493 s** @`5573b8bd` (`dirty=0`); **soak-aarch64 1000/1000**; **soak-x86_64 600/600**;
                **soak-x86_64 `-cpu max` 600/600** (lần đầu đo được dưới SMEP+SMAP!).
                Ảnh: `# build: algo=kt134-v5 inputs=31b2abc6f08fcbae dirty=0`; log trong `JOURNAL/w8f-2026-11-30/`.
=== HẾT KHỐI HIỆN TẠI — mọi mục dưới đây là LỊCH SỬ ===
```
