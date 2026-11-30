# STATE — ViFastOs v2

Người ghi: **Agent 2** dòng OS. Cập nhật **sau mỗi bước** (để nén ngữ cảnh bất cứ lúc nào).
Khởi tạo: 2026-11-12 bởi người điều phối (vòng vá sau review). Cập nhật lần đầu: 2026-11-12 bởi Agent 2.
**Lịch sử KT-01..KT-329** (vòng 1 → vòng 25) đã tách sang [`archive/STATE-chu-ky-1.md`](archive/STATE-chu-ky-1.md) — **đọc-only**, giữ nguyên văn.

Khối dưới là **nguồn trạng thái hiện tại duy nhất**: lead và sub-agent đọc/ghi **trong** khối.
Cập nhật bằng cách thay nội dung giữa hai dòng mốc; **không** đổi định dạng hai dòng mốc.

```
=== KHỐI TRẠNG THÁI HIỆN TẠI (duy nhất) — cập nhật 2026-11-30 20:25 JST / 11:25 UTC (Lead: ĐỢT W8f XONG — `KT-417h`+`KT-418d` merge @ec10c46d, **T2 PASS 84/84** gồm 50/50 SMEP+SMAP; mở `W8g`=`KT-417i`) ===
HEAD          : **`ec10c46d`** (`origin/main`) — merge `--no-ff` `fix/kt418d` (`4d03bd87`) + `feat/kt417h` (`ec10c46d`)
                vào `main` (base `ba2cce17`), 0 xung đột. **T2 PASS `84/84 failed=0` trên `main` @`ec10c46d`**:
                `# gate-steps registered=84 ran=84 skipped=0 failed=0`, `# step-time-total 774876 ms`
                (11:05:24–11:18:22 UTC), gồm bước hardening **`x86_64 -cpu max` 50/50 TAP + marker + halt**
                dưới SMEP+SMAP thật (nợ `KT-418c`/`KT-418d` đã đóng, không còn `# known-blocker:`).
PUSH          : `origin/main` = **`ec10c46d`** (đã push ngay sau T2 PASS); cây sạch, máy rảnh sau T2.
KẾ HOẠCH      : **DUY NHẤT [`KE-HOACH-KIEN-TRUC.md`](../../KE-HOACH-KIEN-TRUC.md)** (`D2-259`..`D2-266`,
                **56 task ≤ 3 h** trong dải `KT-400..KT-424`, 4 Chặng — **0 chờ duyệt**).
                Agent 0 `D2-266` đã: (1) chốt **`KT-417f`**, **`KT-417g`**, **`KT-408g`** = **`DONE`** (**45/56 = 80,4 %**
                Đại tu, Chặng 2 đạt **22/25 DONE**); (2) mở **`READY`** Đợt **`W8f`** (2 slot song song, 0 % chồng tệp,
                0 chạm `spec/`): **`KT-417h`** ∥ **`KT-418d`**; (3) **rà mã nguồn tiền thi công** gỡ trước 3 bẫy của
                `KT-417h` (giữ nguyên `Machine::retype` bảo toàn parity L1, ghép 1 `Untyped` qua `regions`+`vm.untypeds`
                0 byte tăng, kiểm biên `VmObjMeta.owner < 255`) và chỉ đích danh **đủ 4 điểm SMAP `US=1`** của `KT-418d`
                (`syscall_env.rs:339` giữ `COM1.lock()` không `UserAccess` + `tlbshoot.rs:182/183/282` + `ipi.rs:819`).
CỔNG          : **T2 PASS 84/84 @`ec10c46d` trên `main`** (mới nhất, 774,9 s — W8f: VM engine + SMAP; gồm
                hardening `x86_64 -cpu max` **50/50** dưới SMEP+SMAP). Trước: `f55cbef4` 84/84 (W8d/e), `d04f3c9f` 84/84 (W8c),
                `09e69e4a` 83/83; `f5f39f6d` 81/81.
KIẾN TRÚC     : (1) 1 Cây Cap/MDB: `KT-417..417g` **DONE** → **`KT-417h` (`READY`)** → `KT-417i` (còn đúng 2 bước);
                (2) Lõi Kép DONE (`StaticStore` 179.824 B + `UntypedStore` 621.696 B); (3) User Space `KT-420/420b` DONE
                (`boot_abi=2` 3 trường 6 B + Ratchet Sunset `EP_NAMES ≤ 17`) → `KT-420c`; (4) Hardening: `KT-418/418b/418c`
                DONE → **`KT-418d` (`READY`)** (đóng deadlock SMAP `-cpu max` & bật `HARDENING_REQUIRE_FULL=1`);
                (5) Audit cổng & console aarch64 (`KT-408f/408g`): **ĐÓNG 100 %**.
TASK          : **398 task** — **DONE (387 task)** / **2 READY** [`KT-418d`, `KT-417h` — **đã xong kỹ thuật +
                T1 + T2 `main``**, chờ Agent 0 lật `QUEUE`] / **9 BLOCKED** thuần DAG (Đại tu: **45/56 = 80,4 %**,
                Chặng 2: 22/25; sau khi lật 2 task ⇒ **47/56 = 83,9 %**, Chặng 2 = **24/25**, chỉ còn `KT-417i`).
ĐANG CHẠY    : **ĐỢT `W8f` XONG — mở `W8g` = `KT-417i`** (PRE-APPROVED `D2-265`/`D2-266`, 3 h, 0 chạm `spec/`):
                chuyển 89 điểm `aobj::machine()` + `add_foreign_object` 3 arch sang `Machine::add_boot_frame`/
                `add_boot_vspace`, xoá `vm::Machine<A>`/`VmObjHead`/`static mut MACHINE`, `git rm core_foreign.rs`;
                đích máy `grep` = 0/0/0; khép 100 % Chặng 2. Sau đó **`W8h` (`KT-419`)** → **`W8i` (`KT-419b`)** →
                **`W8j` (`KT-420c`)**; dừng mở mới trước `00:50 UTC` Thứ 3.
MÁY (sim)     : `size_of::<Machine<StaticStore, TestObserver>>()` = **179.824** B trên `main` `ec10c46d`
                (`parts=30`, `Cap=32`, `caps[512]=16384`, `Meta=48`, `vm=7400` [`mappings=1024`, `flushes=256`,
                `untypeds=992`, `obj_meta=5128`], `scalars=311`, `padding=1`, `MachineNoop=166560`, `TestObserver=13264`,
                đo trực tiếp 2026-11-30 bằng `cargo test --manifest-path v2/kernel/Cargo.toml -p vifast-core -- --test-threads=1 footprint --nocapture`)
                / trần KT-312 **184.832** (dư **5.008**) / pin D2-84 **196.608** (dư **16.784**) / General `VmTables`
                **29.064** ≤ **32.768**, `UntypedStore` **621.696** ≤ **655.360**.
CHẠY NẶNG     : **30/11 W8f (`main` @`ec10c46d`)**: T2 `gate --fast` **PASS 84/84** (774,9 s) gồm
                `x86_64 -cpu max` **50/50 SMEP+SMAP** + marker + halt; `KT-418d` hardening 3/3 leg +
                soak `-cpu max --smoke 10` `ok=10 fail=0`; `KT-417h` 156 core + 53 sim suite.
                **Cao điểm 2**: `nightly --only-miri` trên `main` @`b96f720f` **PASS 7508 s**
                (08:08:47–10:13:55 UTC, `dirty=0`, lock giữ/giải đúng; bằng chứng
                `target-task/nightly/nightly-20261130-080847-b96f720f/` + `JOURNAL/nightly/…`). Cùng cây mã
                `2f30e7b4`: L1-full 400k PASS (1401 s), mutants 36/36 KILLED (4803 s), soak-aarch64 1000/1000
                (903 s), soak-x86_64 600/600 — **tái dùng hợp lệ §6.3**.
                (1401 s), **soak-aarch64 1000/1000 lỗi=0** (903 s, `KT-408g`), **soak-x86_64 600/600 lỗi=0**,
                **mutants 36/36 KILLED** (4803 s); **Miri** xếp chạy trong Cao điểm 2 (`06:00–10:00 UTC`).
=== HẾT KHỐI HIỆN TẠI — mọi mục dưới đây là LỊCH SỬ ===
```
