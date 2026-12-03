# STATE — ViFastOs v2

Người ghi: **Agent 2** dòng OS. Cập nhật **sau mỗi bước** (để nén ngữ cảnh bất cứ lúc nào).
Khởi tạo: 2026-11-12 bởi người điều phối (vòng vá sau review). Cập nhật lần đầu: 2026-11-12 bởi Agent 2.
**Lịch sử KT-01..KT-329** (vòng 1 → vòng 25) đã tách sang [`archive/STATE-chu-ky-1.md`](archive/STATE-chu-ky-1.md) — **đọc-only**, giữ nguyên văn.

Khối dưới là **nguồn trạng thái hiện tại duy nhất**: lead và sub-agent đọc/ghi **trong** khối.
Cập nhật bằng cách thay nội dung giữa hai dòng mốc; **không** đổi định dạng hai dòng mốc.

```
=== KHỐI TRẠNG THÁI HIỆN TẠI (duy nhất) — cập nhật 2026-12-02 14:30 JST / 05:30 UTC (Agent 0 D2-275: chốt vô điều kiện DONE 4 task `420c`/`419e`/`419c`/`419b` [T2 `84/84` + `L1-full 400k` + `mutants 38/38` + `Machine 181.424 B`!]; giữ `419f`/`419d` READY chờ T2 gộp `15:00 JST` §6.1; đóng 100 % `review-w8i` [`a0f4e18` F1..F5 → `KT-419g`] & `recon-w9-drivers` [`8e3d25b` Q1..Q5 + soundness `DmaRegion` → `KT-420g`] — 0 chờ duyệt tới hết KT-424!) ===
> **Quy ước giờ (Lead, 2026-12-01)**: mọi mốc trong `STATE.md`/`BLOCKED.md`/`JOURNAL/**` của Lead dùng **JST (UTC+9)**.
> `QUEUE.md`/`DECISIONS.md` của Agent 0 vẫn ghi **UTC** (chủ sở hữu Agent 0) — đối chiếu **JST = UTC + 9**.
> Log máy (`.log`, `meta.txt`) và tên thư mục `nightly-YYYYMMDD-HHMMSS` giữ **UTC** nguyên bản (bằng chứng máy, không đổi).
> Khung `D2-256`: Cao điểm 1 **10:00–13:00**, khe thấp điểm trưa **13:00–15:00**, Cao điểm 2 **15:00–19:00**,
> thấp điểm chính **19:00–10:00 (+1)**, biên an toàn **09:50** & **14:50** JST.
HEAD          : **`8a298ba1`** (`origin/main` + **`D2-275`**; **4 task W8i/W8j DONE**: `KT-420c` T2 `@7c959b45` `793 s`, `KT-419e`+`KT-419c` T2 `@12096dbb` `788 s`, `KT-419b` T2 `@ea55e8e8` `739 s` + **`L1-full 400k` `1234 s`** + **`mutants 38/38 KILLED`** + **`Machine = 181.424 B`**!; `KT-419f` & `KT-419d` đã T1 trên `main`, giữ `READY` chờ T2 gộp `15:00 JST` + vá F3 + `JOURNAL/kt419d-*`; `review-w8i` [`a0f4e18`] & `recon-w9-drivers` [`8e3d25b`] đã được Agent 0 đóng 100 % tại **`D2-275`**!).
PUSH          : `origin/main` = đồng bộ ngay sau commit `D2-275`.
KẾ HOẠCH      : **DUY NHẤT [`KE-HOACH-KIEN-TRUC.md`](../../KE-HOACH-KIEN-TRUC.md)** (`D2-259`..`D2-275`,
                **80 task ≤ 3 h** trong dải `KT-400..KT-424`, 4 Chặng — **0 chờ duyệt tới tận cuối chương trình!**).
                - **🎉 CHẶNG 0 (`9/9`), CHẶNG 1 (`12/12`), CHẶNG 2 (`28/28`) ĐÓNG 100 %**!
                - **CHẶNG 3 (`8/31 DONE` + `2 READY` + `21 BLOCKED`)**: `420`/`420b`/`420d`/`419`/`420c`/`419e`/`419c`/`419b` **DONE**; `419f` & `419d` T1 trên `main` chờ T2 gộp `15:00 JST` cùng `KT-420e` (+ vá F3 + `JOURNAL/kt419d-*`); `19:00 JST` **2 slot `0 %` chồng**: **`KT-419g` ∥ `KT-420g`** (sau Lead prep commit đăng ký `virtio-u,netsrv,blksrv,gpusrv` + `Cargo.lock`) → **4 slot `0 %` chồng W9 Đợt A**: **`KT-420f` ∥ `KT-421` ∥ `KT-422` ∥ `KT-423`** → Đợt B (`421b ∥ 422b ∥ 423c`) → Đợt C (`423b ∥ 423d`) → `421c → 422c → (423i ∥ 424b ∥ 424c) → 423f → 423g → 423h → 424`.
                - **Lịch thực tế (`D2-274`/`D2-275`)**: chốt toàn bộ Đại tu khoảng **T6–T7 (2026-12-05/06)**.
CỔNG          : **T2 gần nhất đã chứng nhận: PASS `84/84 failed=0` `@ea55e8e8` (`739 s`, `KT-419b`) + `L1-full 400k PASS` (`1234 s`) + `mutants --all 38/38 KILLED`**!
                `main @a0f4e18` (`419f` T1 `897 s` + `419d` T1 `782 s`): **đang chờ T2 gộp `15:00–19:00 JST`** cùng `KT-420e` + vá F3 (`fail_closed` đo thật) + `JOURNAL/kt419d-*` (§6.1).
                Kiểm độc lập `@d4038de`/`a0f4e18`: `vifast-core` **252/252 PASS**, `footprint` **6/6 PASS** (`181.424 B`), `plat-common` **104/104 PASS**, `vifast-{urt,rt,namesrv}` **55/55 PASS**, `check_abi` **37/37**, `check_reserved` **5/5**, `mutants --lint` `40/59/0`, `B1.1 ratchet` `3/23/stale=0`, `check-boot-abi` `17/17`.
KIẾN TRÚC     : (1) **1 Cây Cap/MDB (`KT-417..417l`): DONE 100 %**;
                (2) **Lõi Kép (`StaticStore` 181.424 B [`VM_MAX_UNTYPEDS=6`, `IoTable=816`, `IrqTable=288`] + `UntypedStore` 621.696 B): DONE 100 %**;
                (3) **Hardening & Audit cổng (`KT-418..418d`, `KT-408c..g`): DONE 100 %**;
                (4) **Chặng 3 (`B1.2`)**: `420`/`420b`/`420d`/`419`/`420c`/`419e`/`419c`/`419b` **DONE** → `419f`/`419d`/`420e` (T2 gộp `15:00 JST`, khoá `spec/` 100 %!) → `(419g ∥ 420g)` → `(420f ∥ W9 Đợt A)` → `421c..424`.
TASK          : **422 task** — **DONE (399 task)** / **2 READY** / **21 BLOCKED** (Đại tu: **57/80 = 71,3 % DONE**, Chặng 3: `8/31 DONE`, **0 chờ duyệt**).
                **`READY` đúng DAG (2 task — ĐÃ T1 trên `main`, CHỜ T2 gộp `15:00 JST` §6.1)**:
                · **`KT-419f`** *(T1 PASS `897 s` `@3ad8e9a`)*: G5 4 chữ ký IO (`check_abi 37/37`) + 2 mutant `mut-io-*` KILLED (`declarations 59`) + Miri `io419b` (được `D2-275` duyệt nối `steps_nightly.sh`). Bổ sung log F5 + T2 gộp → `DONE`.
                · **`KT-419d`** *(T1 PASS `782 s` `@d4038de`)*: `iommu_wire.rs` (`946`, +15 ca `plat-common`) + `plat-rv/iommu.rs` (`1.328`) + `ktest-iommu 4/4`. Vá F3 (`fail_closed` đo thật) + dựng `JOURNAL/kt419d-*` + T2 gộp → `DONE` (F1/F2/F4 + `mut-iommu-no-fault` đã tách chuẩn sang `KT-419g`, glue `a64`/`x64` gộp `KT-420f`!).
                **`BLOCKED` thuần theo DAG (21 — 100 % PRE-APPROVED `D2-271`..`D2-275`)**: **`KT-420e`** *(đang chạy slot dev, cửa sổ `spec/` CUỐI CÙNG — giữ gọn `2,5 h`, KHÔNG nhồi `420g`!)*, **`KT-419g`** ∥ **`KT-420g`** *(mở `19:00 JST`, `0 %` chồng tệp!)*, **`KT-420f`** *(∥ W9 Đợt A)*, `KT-421`/`421b`/`421c`, `KT-422`/`422b`/`422c`, `KT-423`/`423c`/`423d`/`423i`/`423f`, `KT-423b`/`423g`/`423h`, `KT-424b`/`424c`/`424`.
ĐANG CHẠY    : **`KT-422c` CUTOVER #2 + `KT-424b`/`KT-424c` ĐÃ MERGE — T2 PASS `82/82` @`main`** (14 m 19 s,
                15:29:54 JST 03/12):
                - FS U-mode thật (rv product-all): `# fs: mount ok replay=0 flush=1 used=53/8162`; shell `ls/cat/
                  write/mkdir/stat/rm/mv/ln/df/fsck` **qua** fssrv+blksrv U-mode; `# fs: recv ok 0x612`/`reply ok 0x613`.
                - `exec(path)`: `# product exec: path=/hello.elf src=fs bytes=8496 check=1 RUN OK` + `/u1a.elf` `rt up`;
                  `# product halt exec: execs=1`. `test-persist`: boot A write + host fsutil get/fsck + boot B cat đúng
                  `hello` (9/9); `--crash` 15/15 (cắt giữa commit journal, replay 24 B tiền tố).
                - Kernel rv sạch blk: **`EP_NAMES 11→10`**, `driver_files=14 (đóng băng 14) stale=0`, `check-boot-abi`
                  10/10 + 22/22; `ktest` 71 TAP, `ktest-pager` 1 TAP (FPU), `persist.sh` cũ xoá.
                - `KT-424b` ViShell (38 host ca, QEMU 28/28) + `KT-424c` PAL std U1b (42 host ca, `u1b-demo` QEMU);
                  `v2 check` 51 bước PASS, T1 PASS 793 s.
                - Nợ: DoD #3 `driver_files=10/stale=5` không đạt (14/0) ⇒ đề xuất `KT-422d` (blk a64/x64); soak thật
                  a64 còn TCP/DNS cũ (KT-300) ⇒ dọn ở `KT-424`; `fs.vidl` server cho u1b/vishell chờ `KT-424`.
                **Tiếp (giờ thấp điểm 19:00 JST)**: `KT-423f` (cutover #3 rng+fs .vidl) → `KT-423h` → `KT-424`; song song
                `KT-423i`/`KT-423g`.
MÁY (sim)     : `size_of::<Machine<StaticStore, TestObserver>>()` = **181.424** B trên `main` `ea55e8e`/`a0f4e18` (đo trực tiếp 2026-12-02: `vifast-core` **252/252 PASS**, `footprint` **6/6 PASS**, `plat-common` **104/104 PASS**, `vifast-{urt,rt,namesrv}` **55/55 PASS**)
                (`parts=32`, `Cap=32`, `caps[512]=16384`, `Meta=48`, `vm=7896` [`mappings=1024`, `flushes=256`,
                **`untypeds[6]=1488`**, `obj_meta=5128`], **`irqs[16]+free[16]=288`**, **`io[4]+maps[32]=816`**, `scalars=311`, `padding=1`, `MachineNoop=168160`, `TestObserver=13264`)
                / trần KT-312 **184.832** (**dư 3.408 B!**) / pin D2-84 **196.608** / General `VmTables`
                **29.064** ≤ **32.768**, `UntypedStore` **621.696** ≤ **655.360**.
CHẠY NẶNG     : **Trên `KT-419b` (`ea55e8e8`)**: **PASS 100 %** (T2 `84/84` `739 s`, **`L1-full 400k` `1234 s`**, **`mutants --all` 38/38 KILLED**). **Cao điểm 2 hôm nay (`15:00–19:00 JST`)**: T2 gộp `419f + 419d + F3 + 420e` + Miri (`io419b` + `v2 nightly --only-miri`) + `mutants --all` (40/40).
=== HẾT KHỐI HIỆN TẠI — mọi mục dưới đây là LỊCH SỬ ===
```
