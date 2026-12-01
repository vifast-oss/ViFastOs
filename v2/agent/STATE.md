# STATE — ViFastOs v2

Người ghi: **Agent 2** dòng OS. Cập nhật **sau mỗi bước** (để nén ngữ cảnh bất cứ lúc nào).
Khởi tạo: 2026-11-12 bởi người điều phối (vòng vá sau review). Cập nhật lần đầu: 2026-11-12 bởi Agent 2.
**Lịch sử KT-01..KT-329** (vòng 1 → vòng 25) đã tách sang [`archive/STATE-chu-ky-1.md`](archive/STATE-chu-ky-1.md) — **đọc-only**, giữ nguyên văn.

Khối dưới là **nguồn trạng thái hiện tại duy nhất**: lead và sub-agent đọc/ghi **trong** khối.
Cập nhật bằng cách thay nội dung giữa hai dòng mốc; **không** đổi định dạng hai dòng mốc.

```
=== KHỐI TRẠNG THÁI HIỆN TẠI (duy nhất) — cập nhật 2026-12-01 18:05 JST / 09:05 UTC (Agent 0 D2-270 + D2-271: MỞ KHOÁ KT-417k Lối 4 & ĐÓNG TRỌN 5/5 CÂU HỎI W9 — mở KT-420e boot_abi=3 + tách 13 task W9 ≤ 2,5 h) ===
> **Quy ước giờ (Lead, 2026-12-01)**: mọi mốc trong `STATE.md`/`BLOCKED.md`/`JOURNAL/**` của Lead dùng **JST (UTC+9)**.
> `QUEUE.md`/`DECISIONS.md` của Agent 0 vẫn ghi **UTC** (chủ sở hữu Agent 0) — đối chiếu **JST = UTC + 9**.
> Log máy (`.log`, `meta.txt`) và tên thư mục `nightly-YYYYMMDD-HHMMSS` giữ **UTC** nguyên bản (bằng chứng máy, không đổi).
> Khung `D2-256`: Cao điểm 1 **10:00–13:00**, khe thấp điểm trưa **13:00–15:00**, Cao điểm 2 **15:00–19:00**,
> thấp điểm chính **19:00–10:00 (+1)**, biên an toàn **09:50** & **14:50** JST.
HEAD          : **`fb26592`** + **`D2-271`** (`origin/main`; cây mã đo vẫn là `KT-417j` = `64fa4286`, T2 PASS 84/84 782 s;
                `KT-417k` trên nhánh `task/kt417k` đã xanh `ktest` 74/74, `ktest-proc` 10/10, `ktest-exec` 6/6,
                `ktest-user` 29/38 + 191 core test, **ĐÃ MỞ KHOÁ** theo **`D2-270`** Lối 4 để hoàn tất lúc **19:00 JST**).
                **`KT-417i`** (`37c1e40e`, T2 PASS `84/84` 764,3 s + L1-medium 10k 165 s + Miri 7514 s `dirty=0`)
                & **`KT-417j`** (`64fa4286`, T2 PASS `84/84` 782 s, `vifast-core` **182/182 PASS**, `a64`/`x64` 0 `add_foreign_object`)
                đều đã **CHỐT `DONE`**.
PUSH          : `origin/main` = đồng bộ ngay sau commit `D2-271`.
KẾ HOẠCH      : **DUY NHẤT [`KE-HOACH-KIEN-TRUC.md`](../../KE-HOACH-KIEN-TRUC.md)** (`D2-259`..`D2-271`,
                **72 task ≤ 3 h** trong dải `KT-400..KT-424`, 4 Chặng — **0 chờ duyệt**).
                - **`D2-270`**: **MỞ KHOÁ `KT-417k`** bằng **Lối (4)** (`suite-pager` / `ktest-pager` 9 TAP `1..9` + `ktest-user` 29 TAP `1..29` = **38 TAP**, 2 `[[bin]]`, giữ cứng `MAX_OBJECTS=256`/pin `179.824 B`/`id_reuse`), bác bỏ Lối 1/2/3, duyệt vá `revoke_with_vm` theo loại.
                - **`D2-271`**: **ĐÓNG 5/5 CÂU HỎI RECON W9** (`a6727a4`): (1) PA (a) mở **`KT-420e`** (`2,5 h`, trước W9: `boot_abi 2→3` 8×`u16`=16 B + `Frame.GetAddress` + `v2/user/pcidrv/`, giữ cứng 0 dòng kernel cho `KT-423b/g/h`); (2) tách 4 task W9 → **13 task ≤ 2,5 h** (song song 2–3 slot các crate `v2/user/<srv>/`, tuần tự nghiêm ngặt 3 bước cutover `KT-421c` [`stale=11`] → `KT-422c` [`stale=5`] → `KT-423f` [`stale=8`, Lead thêm trước khoá `kernel_service_files=[]`]); (3) chốt sớm `KT-419d` đặt codec `virtio-iommu` tại `vifast-plat-common/src/iommu_wire.rs` để `KT-423f` sạch 0 dep `vifast-virtio` trong kernel.
CỔNG          : **T2 PASS 84/84 @`64fa4286` trên `main`** (mới nhất, 782 s — `KT-417j`, kiểm độc lập `vifast-core` 182/182 PASS).
                Trước: `37c1e40e` 84/84 (764,3 s, `KT-417i`), `ec10c46d` 84/84 (W8f, `x86_64 -cpu max` 50/50 SMEP+SMAP),
                `f55cbef4` 84/84 (W8d/e), `d04f3c9f` 84/84 (W8c).
KIẾN TRÚC     : (1) 1 Cây Cap/MDB: `KT-417..417j` **DONE** → **`KT-417k` (`READY` mở khoá `D2-270` Lối 4)** → `KT-417l` (B7 = 0, khép 100 % Chặng 2!);
                (2) Lõi Kép DONE (`StaticStore` 179.824 B + `UntypedStore` 621.696 B); (3) User Space `KT-420/420b` DONE → `KT-420c`/`420d`/`420e`;
                (4) Hardening & Audit cổng (`KT-418..418d`, `KT-408f/408g`): **ĐÓNG 100 %** (`soak-x86_64 -cpu max 600/600`!).
TASK          : **414 task** — **DONE (391 task)** / **1 READY** / **22 BLOCKED** (Đại tu: **49/72 = 68,1 % DONE**, Chặng 2: **26/28 DONE**, **0 chờ duyệt**).
                **`READY` (đang thực thi 1 luồng duy nhất — đã mở khoá `D2-270`)**:
                · **`KT-417k`** (W8g-3 — cắt đổi nguyên tử U-mode `rv` + 12 ktest `rv` + B6 `87→0` + tách `ktest-pager` 9 TAP `D2-270`)
                **`BLOCKED` thuần theo DAG (22)**: `KT-417l` (W8g-4), `KT-419` (W8h-1), `KT-419c` (W8h-2),
                `KT-419b` (W8i-1), `KT-419d` (W8i-2), `KT-420c` (W8j-1), `KT-420d` (W8j-2, song song W8h!), `KT-420e` (W8j-3, trước W9!),
                `KT-421`/`421b`/`421c`, `KT-422`/`422b`/`422c`, `KT-423`/`423c`/`423d`/`423f`, `KT-423b`/`423g`/`423h`, `KT-424`.
ĐANG CHẠY    : Trong Cao điểm 2 (`15:00–19:00 JST`): `review-kt417k` (chỉ đọc, 1 luồng) trên `task/kt417k`.
                **LỆNH KẾ TIẾP CHO LEAD (đúng `19:00 JST` / `10:00 UTC`, Thấp điểm chính `0,5×`, `D2-270`+`D2-271`)**:
                1. `git pull --ff-only` nhận **`D2-270` + `D2-271`** → áp **Lối (4)** trên nhánh `task/kt417k` (`suite-pager = ["ktest", "user"]`,
                   giữ 2 `[[bin]]`, tách `ktest_pager.rs` 9 TAP `1..9` khỏi `ktest_user.rs` 29 TAP `1..29`, cập nhật `expected.txt` +
                   8 mốc `ktest.sh` giữ cứng dòng `608`, `selftest.sh` xanh) → chốt `review-kt417k` (2 luật `D2-269` + vá `revoke_with_vm`/F4).
                2. **T1 (`gate --dev`)** → merge `--no-ff` `main` → **chỉ chạy T2 (`gate --fast`) trên `main`** (tiết kiệm ~2,5 h §6.3!).
                3. Mở ngay **`KT-417l`** (2 h, xoá `vm::Machine<A>`/`VmObjHead`/`obj.rs:94` + `git rm core_foreign.rs` + 7/7 đích B7 = 0 —
                   **KHÉP 100 % CHẶNG 2!**) → T1 → merge → **1 đợt heavy hợp nhất** (`T2` + `L1-medium` 40k + `mutants --all` + `Miri`).
                4. Đường băng Chặng 3 (mọi task ≤ 3 h, 0 chờ duyệt): **`KT-419 ∥ KT-420d`** → `KT-419c` → `KT-419b` → `KT-419d` (`iommu_wire.rs`) →
                   `KT-420c` → **`KT-420e`** (`boot_abi=3` + `Frame.GetAddress` + `pcidrv`) → W9 (song song crate `v2/user/<srv>/`, tuần tự 3 cutover `KT-421c` → `KT-422c` → [Lead prep `kernel_service_files=[]`] → `KT-423f` → `KT-423h`) → `KT-424`.
MÁY (sim)     : `size_of::<Machine<StaticStore, TestObserver>>()` = **179.824** B trên `main` `08e3ee6`/`64fa4286` (bất biến qua `D2-270`/`D2-271`!)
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
