# STATE — ViFastOs v2

Người ghi: **Agent 2** dòng OS. Cập nhật **sau mỗi bước** (để nén ngữ cảnh bất cứ lúc nào).
Khởi tạo: 2026-11-12 bởi người điều phối (vòng vá sau review). Cập nhật lần đầu: 2026-11-12 bởi Agent 2.
**Lịch sử KT-01..KT-329** (vòng 1 → vòng 25) đã tách sang [`archive/STATE-chu-ky-1.md`](archive/STATE-chu-ky-1.md) — **đọc-only**, giữ nguyên văn.

Khối dưới là **nguồn trạng thái hiện tại duy nhất**: lead và sub-agent đọc/ghi **trong** khối.
Cập nhật bằng cách thay nội dung giữa hai dòng mốc; **không** đổi định dạng hai dòng mốc.

```
=== KHỐI TRẠNG THÁI HIỆN TẠI (duy nhất) — cập nhật 2026-12-07 09:55 JST / 00:55 UTC (Agent 0 D2-319: blueprint tiền-trinh-sát Giai đoạn 5 KT-454..KT-461 gỡ trước 6 bẫy mã nguồn tại d6eb849 + hiệu chỉnh lịch Thứ 2 D2-256: Cao điểm 1 10:00–13:00 JST chốt Mức D KT-449/451 khép 8/8 Giai đoạn 4 → Khe trưa 13:00–15:00 JST chạy Đợt 1 KT-455 ∥ KT-457 ∥ KT-459 → Cao điểm 2 15:00–19:00 JST chạy Mức D Đợt 1) ===
> **Quy ước giờ (Lead, 2026-12-01)**: mọi mốc trong `STATE.md`/`BLOCKED.md`/`JOURNAL/**` của Lead dùng **JST (UTC+9)**.
> `QUEUE.md`/`DECISIONS.md` của Agent 0 vẫn ghi **UTC** (chủ sở hữu Agent 0) — đối chiếu **JST = UTC + 9**.
> Log máy (`.log`, `meta.txt`) và tên thư mục `nightly-YYYYMMDD-HHMMSS` giữ **UTC** nguyên bản (bằng chứng máy, không đổi).
> Khung `D2-256`: Cao điểm 1 **10:00–13:00**, khe thấp điểm trưa **13:00–15:00**, Cao điểm 2 **15:00–19:00**,
> thấp điểm chính **19:00–10:00 (+1)**, biên an toàn **09:50** & **14:50** JST.
HEAD          : **`d6eb849`** (`origin/main` + `D2-319`; mã nguồn cuối cùng từ Lead ở `a504db0` [`KT-451` `663edc6` + `KT-449` `88987db`/`a504db0`]; ứng viên bàn giao Mức D gần nhất `39b88b00`).
PUSH          : `origin/main` đồng bộ ngay sau commit `D2-319`.
KẾ HOẠCH      : **GIAI ĐOẠN 5 (`D2-318` + blueprint chi tiết `D2-319`, `KT-454..KT-461`, 8 task ≤ 2,5 h, 100 % PRE-APPROVED, 0 chạm `spec/`, 0 nới `StaticStore`)**:
                - **🎉 Đại tu (`80/80`), Hậu-Đại-tu (`21/21`), Giai đoạn 4 (`6/8 DONE` + `2 đã merge a504db0` chốt trong Cao điểm 1 Thứ 2!)**: `KT-446..448`, `KT-450`, `KT-452`, `KT-453` DONE; `KT-449` (`product-general` `UntypedStore` `635.088 B`, đỉnh `83 > 64` mapping) & `KT-451` (5 pha `user+iommu` ngoài BKL `canary_intact=1`) chờ Bước 0 + Mức D Cao điểm 1 → Lead tự chốt `DONE` khép 8/8 Giai đoạn 4!
                - **Lịch Thứ 2 (`D2-319`, `09:55 JST` → biên Cao điểm 1 `10:00 JST`)**:
                  · **Cao điểm 1 (`10:00–13:00 JST`, 0 token LLM)**: Bước 0 (dựng `reports/KT-449-nghiem-thu.md` + nối `iommu-user.sh`/`product-general.sh` vào `steps_gate.sh`) + chạy **Mức D trên `a504db0` (`KT-449 + KT-451`)** → chốt `DONE` 100 % Giai đoạn 4 (8/8).
                  · **Khe thấp điểm trưa (`13:00–15:00 JST`, 0,5×, 2 h) — Đợt 1 (3 slot 0 % chồng tệp)**: **`KT-455`** (`core_ipc/fastpath.rs`, `AtomicU32` 0 B trong `Machine`, điều kiện chặt 100 % tương đương sim) ∥ **`KT-457`** (`aarch64` bitmap `[AtomicU64; 2]` 96 frame + `SplitMmu.high: Option` + tách `ipc2c.rs` `1.495→<900`) ∥ **`KT-459`** (`x86_64` mốc 2b — **tạo mới `sched2b.rs`**, giữ `shellpath.rs < 1.400`).
                  · **Cao điểm 2 (`15:00–19:00 JST`, 4 h, 0 token LLM)**: chạy **1 bộ Mức D cho Đợt 1 (`KT-455 + KT-457 + KT-459`)** → Lead tự chốt `DONE` Đợt 1!
                  · **Thấp điểm tối Thứ 2 (`19:00 JST+`, 15 h liên tục, 0,5×)**: Đợt 2 (**`KT-454`** nối `drain_tier2` vào `ipi::on_ipi_interrupt` không BKL ∥ **`KT-458`** biên dịch 100 % nguyên bản `namesrv_qemu.rs`+`vifast_namesrv` qua `vifast_user_abi` `aarch64` `svc #0` ∥ **`KT-461`** UEFI 64-bit Long Mode `linker-uefi.ld` `0x0040_0000` + `uefi_entry.rs`, cấm nhảy `_start` 32-bit!) → Đợt 3 (**`KT-456`** mở 2 dòng `retype_target("IOSpace")` ở `invoke.rs:190` + dời `IOMMU_BAR_BASE` tránh trùng `Blk` ∥ **`KT-460`** `x86_64` mốc 2c tạo mới `ipc2c.rs`).
CỔNG          : **Ứng viên bàn giao Mức D gần nhất: `39b88b00` (`D2-317`)**: T2 **84/84**, `mutants` **41/41 KILLED**, `L1-full 400k` PASS, `Miri` PASS `7.558 s`, soak 3 arch (`1000/600/1000`) 0 lỗi, `bench-bkl` PASS (`992.378 → 0 ppm`), `bench-fs` **32/32**.
                **`d6eb849` (code `a504db0`)**: 0 commit mới từ Lead kể từ `2026-12-06T12:48:55Z`; mọi bất biến cây sạch XANH (`B1.1 0/0/2/stale=0`, `check-boot-abi 0 EP_* / 511 tệp`, `R5 0 vi phạm / 85 tệp`, `mutants --lint 41/60/60/0`, `verify-numbers ok=5 fail=0`, `build-inputs dirty: 0`).
KIẾN TRÚC     : (1) **Kiến trúc 5 tầng + Lõi Kép chạy thật trên QEMU**: `StaticStore` `181.424 B` (Mission) + `UntypedStore` `635.088 B` (General `product-general` sống đồng thời mọi dịch vụ);
                (2) **Blueprint `D2-319` đã gỡ sạch 6 bẫy Giai đoạn 5**: `AtomicU32` 0 B (`KT-455`), `[AtomicU64; 2]` 96 frame (`KT-457`), R1 `shellpath.rs`→`sched2b.rs`/`ipc2c.rs` (`KT-459`/`460`), `vifast_user_abi` `aarch64` 0 dòng sửa `namesrv_qemu.rs` (`KT-458`), 2 dòng `invoke.rs:190` + tách `IOMMU_BAR_BASE` (`KT-456`), 64-bit `linker-uefi.ld` (`KT-461`).
TASK          : **463 task** — **DONE (453 task)** / **5 READY** / **5 BLOCKED** (**0 `REVIEW`, 0 chờ duyệt**).
                **`READY` đúng DAG (5 task)**:
                · **`KT-449` / `KT-451`** *(đã merge `a504db0` — chốt Mức D ngay Cao điểm 1 Thứ 2 `10:00–13:00 JST` → Lead tự chốt `DONE` khép 8/8 Giai đoạn 4)*: `product-general` (`UntypedStore` `635.088 B`, đỉnh `83 > 64`) & 5 pha `user+iommu` ngoài BKL (`canary_intact=1`).
                · **`KT-455`** *(P0, 2,5 h, `vifast-core` — Đợt 1 Slot 1, `13:00 JST`)*: `F1` `ipc_fastpath` `core_ipc/fastpath.rs` (`AtomicU32` 0 B trong `Machine`, `fastpath_hits > 0` trên `bench-fs`).
                · **`KT-457`** *(P0, 2 h, `plat-a64`/`kbin-a64` — Đợt 1 Slot 2, `13:00 JST`)*: bitmap `[AtomicU64; 2]` `free_frame` + `VSpace::create_low_only` + tách `ipc2c.rs` (`1.495 → < 900`).
                · **`KT-459`** *(P1, 2,5 h, `kbin-x86_64` — Đợt 1 Slot 3, `13:00 JST`)*: parity `x86_64` mốc 2b trong tệp mới `sched2b.rs` (giữ `shellpath.rs < 1.400`, TAP `45 → 46`, SMEP+SMAP thật).
                **`BLOCKED` thuần theo DAG (5 task — 100 % PRE-APPROVED `D2-318`/`D2-319`)**: `KT-454` (`← 450, 455`), `KT-458` (`← 457, 459`), `KT-461` (`← 459`), `KT-456` (`← 449, 451, 454`), `KT-460` (`← 459, 458`).
ĐANG CHẠY    : **Thứ 2 `10:00–13:00 JST` (Cao điểm 1, 0 token LLM)**: Lead chạy Bước 0 (`reports/KT-449-nghiem-thu.md` + nối `iommu-user.sh`/`product-general.sh` vào `steps_gate.sh`) + **Mức D trên `a504db0` (`KT-449 + KT-451`)** → chốt `DONE` 8/8 Giai đoạn 4; **`13:00–15:00 JST` (Khe trưa 0,5×)**: mở 3 slot Đợt 1 (`KT-455` ∥ `KT-457` ∥ `KT-459`); **`15:00–19:00 JST` (Cao điểm 2)**: Mức D Đợt 1; **`19:00 JST+`**: Đợt 2 → Đợt 3.
MÁY (sim)     : `size_of::<Machine<StaticStore, TestObserver>>()` = **181.424 B** (`PARTS=32`, `scalars=311`, `padding=1`, dư **3.408 B** dưới trần KT-312 `184.832 B` / pin D2-84 `196.608 B`); `Machine<UntypedStore, NoopObserver>` = **635.088 B** ≤ `655.360 B` (`GENERAL_MAX_MAPPINGS=256`, `GENERAL_MAX_UNTYPEDS=16`, `HartSched` `1025` ô).
CHẠY NẶNG     : **Đã chứng nhận tại `39b88b00` (`D2-317`)**: T2 `84/84`, `mutants 41/41`, `L1-full 400k`, `Miri 7.558 s`, soak 3 arch (`1000/600/1000`), `bench-bkl`, `bench-fs 32/32`. **Lượt nặng kế tiếp**: Cao điểm 1 Thứ 2 (`10:00–13:00 JST`) chốt Mức D `KT-449 + KT-451`; Cao điểm 2 Thứ 2 (`15:00–19:00 JST`) chốt Mức D Đợt 1 (`KT-455 + KT-457 + KT-459`).
=== HẾT KHỐI HIỆN TẠI — mọi mục dưới đây là LỊCH SỬ ===
```
