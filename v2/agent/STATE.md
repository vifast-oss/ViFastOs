# STATE — ViFastOs v2

Người ghi: **Agent 2** dòng OS. Cập nhật **sau mỗi bước** (để nén ngữ cảnh bất cứ lúc nào).
Khởi tạo: 2026-11-12 bởi người điều phối (vòng vá sau review). Cập nhật lần đầu: 2026-11-12 bởi Agent 2.
**Lịch sử KT-01..KT-329** (vòng 1 → vòng 25) đã tách sang [`archive/STATE-chu-ky-1.md`](archive/STATE-chu-ky-1.md) — **đọc-only**, giữ nguyên văn.

Khối dưới là **nguồn trạng thái hiện tại duy nhất**: lead và sub-agent đọc/ghi **trong** khối.
Cập nhật bằng cách thay nội dung giữa hai dòng mốc; **không** đổi định dạng hai dòng mốc.

```
=== KHỐI TRẠNG THÁI HIỆN TẠI (duy nhất) — cập nhật 2026-11-30 19:30 JST / 10:30 UTC (Lead: `D2-266` — W8d/e DONE 3/3, Miri PASS 7508 s @b96f720f; ĐỢT W8f ĐANG CHẠY 2 slot `KT-417h` ∥ `KT-418d`) ===
HEAD          : **`eb6b4b02`** (`origin/main` lúc ghi; **cây mã đo T2 là `f55cbef4`**).
                **T2 PASS 84/84 failed=0 trên `main` @`f55cbef4`**: `# gate-steps registered=84 ran=84 skipped=0 failed=0`,
                `# gate-wall 811413 ms` (01:18:05–01:31:39 UTC 30/11; log `JOURNAL/merge-d2-265-2026-11-30/`).
                W8d/e đã chốt **`DONE`** 3/3: `KT-417f` + `KT-417g` + `KT-408g` (merge `f55cbef4`; nhánh `spike/*` dọn sạch).
                `eb6b4b02` chỉ thêm bằng chứng Miri (`KT-00`, không đổi cây mã sản phẩm).
PUSH          : `origin/main` = đồng bộ ngay sau commit `D2-266`.
KẾ HOẠCH      : **DUY NHẤT [`KE-HOACH-KIEN-TRUC.md`](../../KE-HOACH-KIEN-TRUC.md)** (`D2-259`..`D2-266`,
                **56 task ≤ 3 h** trong dải `KT-400..KT-424`, 4 Chặng — **0 chờ duyệt**).
                Agent 0 `D2-266` đã: (1) chốt **`KT-417f`**, **`KT-417g`**, **`KT-408g`** = **`DONE`** (**45/56 = 80,4 %**
                Đại tu, Chặng 2 đạt **22/25 DONE**); (2) mở **`READY`** Đợt **`W8f`** (2 slot song song, 0 % chồng tệp,
                0 chạm `spec/`): **`KT-417h`** ∥ **`KT-418d`**; (3) **rà mã nguồn tiền thi công** gỡ trước 3 bẫy của
                `KT-417h` (giữ nguyên `Machine::retype` bảo toàn parity L1, ghép 1 `Untyped` qua `regions`+`vm.untypeds`
                0 byte tăng, kiểm biên `VmObjMeta.owner < 255`) và chỉ đích danh **đủ 4 điểm SMAP `US=1`** của `KT-418d`
                (`syscall_env.rs:339` giữ `COM1.lock()` không `UserAccess` + `tlbshoot.rs:182/183/282` + `ipi.rs:819`).
CỔNG          : **T2 PASS 84/84 @`f55cbef4` trên `main`** (mới nhất, 811,4 s). Trước: `d04f3c9f` 84/84 (W8c),
                `09e69e4a` 83/83; `f5f39f6d` 81/81.
KIẾN TRÚC     : (1) 1 Cây Cap/MDB: `KT-417..417g` **DONE** → **`KT-417h` (`READY`)** → `KT-417i` (còn đúng 2 bước);
                (2) Lõi Kép DONE (`StaticStore` 179.824 B + `UntypedStore` 621.696 B); (3) User Space `KT-420/420b` DONE
                (`boot_abi=2` 3 trường 6 B + Ratchet Sunset `EP_NAMES ≤ 17`) → `KT-420c`; (4) Hardening: `KT-418/418b/418c`
                DONE → **`KT-418d` (`READY`)** (đóng deadlock SMAP `-cpu max` & bật `HARDENING_REQUIRE_FULL=1`);
                (5) Audit cổng & console aarch64 (`KT-408f/408g`): **ĐÓNG 100 %**.
TASK          : **398 task** — **DONE (387 task)** / **2 READY** / **9 BLOCKED** (Đại tu: **45/56 = 80,4 % DONE**, **0 chờ duyệt**).
                **`READY` ngay — Đợt `W8f` (2 slot song song, 0 % chồng tệp, 0 chạm `spec/`, mở tại `10:00 UTC`)**:
                · **Slot 1 (P0 ĐƯỜNG GĂNG)**: **`KT-417h`** (3 h — động cơ VM trên `Machine<S,O>` qua `ArchVmOps` +
                  `retype_vm` + `revoke_with_vm` 4 loại + đóng F4; giữ `Machine::retype` & `179.824 B`)
                · **Slot 2 (P1 Hardening)**: **`KT-418d`** (2 h — vá 4 điểm SMAP `US=1` ở `syscall_env.rs:339` /
                  `tlbshoot.rs:182,183,282` / `ipi.rs:819` + bật `HARDENING_REQUIRE_FULL=1` + `soak-x86_64-max`)
                **`BLOCKED` thuần theo DAG (9)**: `KT-417i` (W8g, PRE-APPROVED), `KT-419` (W8h), `KT-419b` (W8i),
                `KT-420c` (W8j), `KT-421`, `KT-422`, `KT-423`, `KT-423b`, `KT-424`.
ĐANG CHẠY    : **ĐỢT `W8f` — 2 slot song song (Thấp điểm chính 10:00–01:00 UTC, `D2-266` mục 3+4+5)**:
                · **Slot 1 `KT-417h`** (nhánh `feat/kt417h`, worktree `/private/tmp/vifast-wt/1`): động cơ VM trên
                  `Machine<S,O>` + `add_vm_untyped`/`retype_vm`/`vm_*`/`revoke_with_vm`; giữ nguyên `retype`/`revoke`
                  (bẫy A), 0 byte tăng (bẫy B), chặn `VS_NONE` (bẫy C).
                · **Slot 2 `KT-418d`** (nhánh `fix/kt418d`, worktree `/private/tmp/vifast-wt/2`): vá 4 điểm SMAP
                  (`syscall_env.rs:337-342`, `tlbshoot.rs:182/183/282`, `ipi.rs:819`) + `HARDENING_REQUIRE_FULL=1`
                  + soak-x86_64 `-cpu max` smoke.
                Sub-agent chạy **T0**; **Lead chạy T1 tuần tự** từng nhánh (tránh quá 3 QEMU) → merge + **T2 `main`**
                (đòi đủ **50/50 SMEP+SMAP**). Kế: `W8g` (`KT-417i`) → `W8h` (`KT-419`) → `W8i` (`KT-419b`) → `W8j` (`KT-420c`).
MÁY (sim)     : `size_of::<Machine<StaticStore, TestObserver>>()` = **179.824** B trên `main` `ba6160b`/`f55cbef4`
                (`parts=30`, `Cap=32`, `caps[512]=16384`, `Meta=48`, `vm=7400` [`mappings=1024`, `flushes=256`,
                `untypeds=992`, `obj_meta=5128`], `scalars=311`, `padding=1`, `MachineNoop=166560`, `TestObserver=13264`,
                đo trực tiếp 2026-11-30 bằng `cargo test --manifest-path v2/kernel/Cargo.toml -p vifast-core -- --test-threads=1 footprint --nocapture`)
                / trần KT-312 **184.832** (dư **5.008**) / pin D2-84 **196.608** (dư **16.784**) / General `VmTables`
                **29.064** ≤ **32.768**, `UntypedStore` **621.696** ≤ **655.360**.
CHẠY NẶNG     : **30/11 Cao điểm 2**: `nightly --only-miri` trên `main` @`b96f720f` **PASS 7508 s**
                (08:08:47–10:13:55 UTC, `dirty=0`, lock giữ/giải đúng; bằng chứng
                `target-task/nightly/nightly-20261130-080847-b96f720f/` + `JOURNAL/nightly/…`). Cùng cây mã
                `2f30e7b4`: L1-full 400k PASS (1401 s), mutants 36/36 KILLED (4803 s), soak-aarch64 1000/1000
                (903 s), soak-x86_64 600/600 — **tái dùng hợp lệ §6.3**.
                (1401 s), **soak-aarch64 1000/1000 lỗi=0** (903 s, `KT-408g`), **soak-x86_64 600/600 lỗi=0**,
                **mutants 36/36 KILLED** (4803 s); **Miri** xếp chạy trong Cao điểm 2 (`06:00–10:00 UTC`).
=== HẾT KHỐI HIỆN TẠI — mọi mục dưới đây là LỊCH SỬ ===
```
