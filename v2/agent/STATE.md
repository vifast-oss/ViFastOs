# STATE — ViFastOs v2

Người ghi: **Agent 2** dòng OS. Cập nhật **sau mỗi bước** (để nén ngữ cảnh bất cứ lúc nào).
Khởi tạo: 2026-11-12 bởi người điều phối (vòng vá sau review). Cập nhật lần đầu: 2026-11-12 bởi Agent 2.
**Lịch sử KT-01..KT-329** (vòng 1 → vòng 25) đã tách sang [`archive/STATE-chu-ky-1.md`](archive/STATE-chu-ky-1.md) — **đọc-only**, giữ nguyên văn.

Khối dưới là **nguồn trạng thái hiện tại duy nhất**: lead và sub-agent đọc/ghi **trong** khối.
Cập nhật bằng cách thay nội dung giữa hai dòng mốc; **không** đổi định dạng hai dòng mốc.

```
=== KHỐI TRẠNG THÁI HIỆN TẠI (duy nhất) — cập nhật 2026-12-06 10:17 JST / 01:17 UTC (Agent 0 D2-314: phê chuẩn có hiệu đính chuỗi thay quyền D2-276..D2-313 trên 6d7c70e; giữ KT-443..445 READY chờ 1 lượt T2 gộp §6.1 [uỷ quyền Lead tự chốt DONE]; đóng KT-436c bằng quyết định; mở Giai đoạn 4 KT-446..KT-453 [8 task ≤ 2,5 h, 0 spec/, 0 nới StaticStore, mở ngay 3 slot READY 0 % chồng tệp: KT-446 ∥ KT-448 ∥ KT-452]) ===
> **Quy ước giờ (Lead, 2026-12-01)**: mọi mốc trong `STATE.md`/`BLOCKED.md`/`JOURNAL/**` của Lead dùng **JST (UTC+9)**.
> `QUEUE.md`/`DECISIONS.md` của Agent 0 vẫn ghi **UTC** (chủ sở hữu Agent 0) — đối chiếu **JST = UTC + 9**.
> Log máy (`.log`, `meta.txt`) và tên thư mục `nightly-YYYYMMDD-HHMMSS` giữ **UTC** nguyên bản (bằng chứng máy, không đổi).
> Khung `D2-256`: Cao điểm 1 **10:00–13:00**, khe thấp điểm trưa **13:00–15:00**, Cao điểm 2 **15:00–19:00**,
> thấp điểm chính **19:00–10:00 (+1)**, biên an toàn **09:50** & **14:50** JST; Cuối tuần = **0,5× toàn bộ** tới Thứ 2 **10:00 JST**.
HEAD          : **`5d369cf9`** (`origin/main` + `D2-314`; đã merge `KT-443` `82892f6` + `KT-444` `06d3a1c` + `KT-445` `3ba351c` + báo cáo `6d7c70e`; ứng viên T2/soak gần nhất `dd8c5e80`/`13d5ce94`).
PUSH          : `origin/main` đồng bộ ngay sau commit `D2-314`.
KẾ HOẠCH      : **GIAI ĐOẠN 4 (`D2-314`, 2026-12-06 — Hệ điều hành chạy thật, Đa nhân & Đa kiến trúc, `KT-446..KT-453`, 8 task ≤ 2,5 h, 100 % PRE-APPROVED, 0 chạm `spec/`, 0 nới `StaticStore`)**:
                - **🎉 Đại tu Kiến trúc Chặng 0–3 (`KT-400..KT-424`): 80/80 DONE = 100 %** (`B1.1` `dep_edges=0 driver_files=0 kernel_service_files=2 stale=0`; `0 EP_*`; `R5 0 vi phạm`; `mutants 41/41`).
                - **🎉 Chuỗi hậu-Đại-tu (`KT-425..KT-442`): 18/18 DONE** (`KT-436c` đóng bằng quyết định tại `D2-314`); **`KT-443..KT-445` đã merge `6d7c70e`**, chờ 1 lượt `T2 84/84` + `l1-tier medium` (Lead được uỷ quyền chốt thẳng `DONE`).
                - **Giai đoạn 4 (`0/8 DONE` + `3 READY` + `5 BLOCKED` thuần DAG)**:
                  · **Đợt 1 (MỞ NGAY — 3 slot 0 % chồng tệp)**: **`KT-446`** (R1 `proc_rt.rs` `1.489→<900`) ∥ **`KT-448`** (Core `HartSched<N>` General + fail-closed `ObjId<255` + R1 `single_revoke.rs`) ∥ **`KT-452`** (`x86_64` mốc 2a ramdisk + `run <tên>` CPL3).
                  · **Đợt 2 (sau Đợt 1 — 3 slot 0 % chồng tệp)**: **`KT-447`** (`Reply` cap + bật `Call` chặn `fs.vidl` + A/B `bench-fs`) ∥ **`KT-450`** (`S3` p1 tách khoá `PerHartLock` < 5 % tranh chấp 4 hart) ∥ **`KT-453`** (`aarch64` mốc 2c: 2 TCB/VSpace EL0 + IPC thật). → Cao điểm Thứ 2: **1 bộ nặng Mức D** phủ gộp `KT-448 + KT-450`.
                  · **Đợt 3 (sau Đợt 2 — 2 slot 0 % chồng tệp)**: **`KT-449`** (`product-general` `UntypedStore` chạy đồng thời `namesrv`+`netsrv`+`fs_qemu`+`vishell`+`bigfile`) ∥ **`KT-451`** (`F4` PA (a) tách pha `user.rs` + gỡ `compile_error!` `user+iommu`).
CỔNG          : **Chứng nhận nền trên `dd8c5e80`/`13d5ce94` (`D2-312`)**: T2 **84/84**, soak **riscv 1000 / x86_64 600 / aarch64 1000** PASS, `l1-tier medium` PASS, `exec-budget` **26/26**, `v2 check` PASS. `mutants 41/41` + `L1-full 400k` + `Miri 7568 s` **tái dùng hợp lệ từ `11c14dae`** (xác minh `git diff 11c14dae..6d7c70e -- v2/kernel/vifast-core spec/` = 0 dòng).
                **Cần chạy ngay trên `6d7c70e`**: 1 lượt `T2 84/84` + `l1-tier medium` để chốt `DONE` cả `KT-443`, `KT-444`, `KT-445` (§6.1).
                Kiểm máy độc lập tại `6d7c70e` (`D2-314`): `B1.1 ratchet` `0/0/2/stale=0`, `check-boot-abi` `0 EP_*` / 498 tệp, `check-user-raw-bypass` `0 vi phạm` / 85 tệp, `mutants --lint` `41/60/60/0`, `verify-numbers` `ok=5 fail=0`, `vifast-agentctl lint --strict-state` **0 lỗi**.
KIẾN TRÚC     : (1) **Kiến trúc 5 tầng & Lõi Kép**: DONE 100 % (`StaticStore` 181.424 B Mission; `UntypedStore` 621.696 B General sẵn sàng mở khoá lập lịch + ảnh sản phẩm ở `KT-448`/`KT-449`);
                (2) **Chính sách cổng 4 mức (`D2-295`/`D2-314`)**: A (docs/agent), B (U-mode + T2 gộp lô), C (kernel ngoài core: T2 + L1-medium, không chạy thừa soak 3 arch), D (core/spec: gom lô 1 lần `T2 + mutants + L1-full + Miri` vào Cao điểm).
TASK          : **455 task** — **DONE (450 task)** / **3 READY (Đợt 2)** / **2 BLOCKED (Đợt 3)** (**0 `REVIEW`, 0 chờ duyệt**).
                **`READY` đúng DAG (3 task — Đợt 1)**:
                · **`KT-443`/`KT-444`/`KT-445` đã CHỐT `DONE` (`D2-315`)** sau T2 `84/84` + `l1-tier medium` + soak ba kiến trúc PASS, mutants `41/41`; mốc nền A/B `fs bench` cho `KT-447` đã ghi.
                · **`KT-446`** *(P0, 1,5 h, `kbin-riscv64` — Đợt 1 Slot 1)*: xả R1 `proc_rt.rs` (`1.489 → < 900`), 0 đổi hành vi, 0 core.
                · **`KT-448`** *(P0, 2,5 h, `vifast-core` — Đợt 1 Slot 2)*: `HartSched<N>` General (`StaticStore` 0 B tăng = `181.424 B`) + fail-closed `ObjId<255` + test TCB `ObjId > 256` + xả R1 `single_revoke.rs` (`1.496 → < 1.150`).
                · **`KT-452`** *(P1, 2,5 h, `kbin-x86_64` — Đợt 1 Slot 3)*: parity `x86_64` mốc 2a — `ramdisk.rs` (2 ELF `hello`/`hi`) + `run <tên>` trên `shellpath` CPL3, TAP `44 → 45`, giữ SMEP+SMAP.
                **`BLOCKED` thuần theo DAG (5 task — 100 % PRE-APPROVED `D2-314`)**: `KT-447` (`← 446, 438, 445`), `KT-450` (`← 448`), `KT-453` (`← 443, 452`), `KT-449` (`← 446, 447, 448, 450`), `KT-451` (`← 450`).
ĐANG CHẠY    : **GIAI ĐOẠN 4 — ĐỢT 1 XONG (`KT-446`/`KT-448`/`KT-452` DONE, `D2-316`); ĐỢT 2 CHỜ MỞ**
                - `KT-446` xả R1: `proc_rt.rs` 868 + `proc_boot.rs` 774 (cả hai < 900), 0 đổi hành vi.
                - `KT-448` core: `HartSched<N>` theo store, fail-closed mọi trường `u8`, `single_revoke` 1.075;
                  `Machine<StaticStore>` giữ **181.424 B**, `Machine<UntypedStore>` **635.088 B** ≤ 655.360.
                - `KT-452` x86_64: ramdisk hai chương trình + `run <tên>` CPL3, TAP **45**, SMEP+SMAP thật.
                - Cổng trên cây hợp nhất: T2 **84/84**, `l1-tier medium` PASS, `product` **75/75**,
                  `run-x86_64` TAP 45, `run-aarch64` TAP 37, `exec-budget` **26/26**, `bench-fs` **29/29**.
                - Kho: **455 = 450 DONE + 0 READY + 5 BLOCKED** (DAG thuần).
                **Tiếp**: mở Đợt 2 (`KT-447` `Reply` cap cho `fs` + `Call` chặn, `KT-450` `PerHartLock`,
                `KT-453` aarch64 IPC hai tiến trình); Cao điểm Thứ 2 chạy **một lần** bộ nặng Mức D
                (`mutants` + `L1-full 400k` + Miri) phủ gộp `KT-448` + `KT-450`.

MÁY (sim)     : `size_of::<Machine<StaticStore, TestObserver>>()` = **181.424 B** (`PARTS=32`, `vm_untypeds[6]=1488`, `irqs=288`, `io=816`, `scalars=311`, `padding=1`, dư **3.408 B** dưới trần KT-312 `184.832 B` / pin D2-84 `196.608 B`); `UntypedStore` **621.696 B** ≤ `655.360 B` (`KT-448` dự kiến ~634 KiB ≤ 640 KiB, `StaticStore` giữ nguyên **0 B tăng**).
CHẠY NẶNG     : **Đã chứng nhận tại `dd8c5e80`/`13d5ce94` (`D2-312`)**: T2 `84/84`, soak 3 arch (`1000/600/1000`), `L1-medium`, `exec-budget 26/26`; `mutants 41/41` + `L1-full 400k` + `Miri 7568 s` tái dùng hợp lệ từ `11c14dae`. **Lượt nặng kế tiếp**: (i) T2 + `L1-medium` chốt `KT-443..445`; (ii) Cao điểm Thứ 2 (`10:00–13:00` & `15:00–19:00 JST`) — **1 bộ Mức D duy nhất** sau khi merge `KT-448` + `KT-450`.
=== HẾT KHỐI HIỆN TẠI — mọi mục dưới đây là LỊCH SỬ ===
```
