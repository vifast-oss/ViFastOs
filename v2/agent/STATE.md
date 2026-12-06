# STATE — ViFastOs v2

Người ghi: **Agent 2** dòng OS. Cập nhật **sau mỗi bước** (để nén ngữ cảnh bất cứ lúc nào).
Khởi tạo: 2026-11-12 bởi người điều phối (vòng vá sau review). Cập nhật lần đầu: 2026-11-12 bởi Agent 2.
**Lịch sử KT-01..KT-329** (vòng 1 → vòng 25) đã tách sang [`archive/STATE-chu-ky-1.md`](archive/STATE-chu-ky-1.md) — **đọc-only**, giữ nguyên văn.

Khối dưới là **nguồn trạng thái hiện tại duy nhất**: lead và sub-agent đọc/ghi **trong** khối.
Cập nhật bằng cách thay nội dung giữa hai dòng mốc; **không** đổi định dạng hai dòng mốc.

```
=== KHỐI TRẠNG THÁI HIỆN TẠI (duy nhất) — cập nhật 2026-12-06 21:43 JST / 12:43 UTC (Agent 0 D2-318: phê chuẩn D2-315..D2-317 [6/8 Giai đoạn 4 DONE + Mức D 39b88b00]; giữ KT-449/451 READY chờ báo cáo 449 + Mức D hợp nhất [uỷ quyền Lead chốt thẳng DONE khép 8/8 Giai đoạn 4!]; nối cổng product-general.sh + iommu-user.sh; mở Giai đoạn 5 KT-454..KT-461 [8 task ≤ 2,5 h, 0 spec/, 0 nới StaticStore, mở ngay 3 slot READY 0 % chồng tệp: KT-455 ∥ KT-457 ∥ KT-459]) ===
> **Quy ước giờ (Lead, 2026-12-01)**: mọi mốc trong `STATE.md`/`BLOCKED.md`/`JOURNAL/**` của Lead dùng **JST (UTC+9)**.
> `QUEUE.md`/`DECISIONS.md` của Agent 0 vẫn ghi **UTC** (chủ sở hữu Agent 0) — đối chiếu **JST = UTC + 9**.
> Log máy (`.log`, `meta.txt`) và tên thư mục `nightly-YYYYMMDD-HHMMSS` giữ **UTC** nguyên bản (bằng chứng máy, không đổi).
> Khung `D2-256`: Cao điểm 1 **10:00–13:00**, khe thấp điểm trưa **13:00–15:00**, Cao điểm 2 **15:00–19:00**,
> thấp điểm chính **19:00–10:00 (+1)**, biên an toàn **09:50** & **14:50** JST; Cuối tuần = **0,5× toàn bộ** tới Thứ 2 **10:00 JST**.
HEAD          : **`a504db0`** (`origin/main` + `D2-318`; đã merge `KT-451` `663edc6` + báo cáo `9859d1f` và `KT-449` `88987db`/`a504db0`; ứng viên bàn giao Mức D gần nhất `39b88b00`).
PUSH          : `origin/main` đồng bộ ngay sau commit `D2-318`.
KẾ HOẠCH      : **GIAI ĐOẠN 5 (`D2-318`, 2026-12-06 — Hiệu năng thật, Bảo vệ DMA sản phẩm, Đa kiến trúc ngang hàng & Sẵn sàng phần cứng, `KT-454..KT-461`, 8 task ≤ 2,5 h, 100 % PRE-APPROVED, 0 chạm `spec/`, 0 nới `StaticStore`)**:
                - **🎉 Đại tu Kiến trúc (`80/80`), Hậu-Đại-tu (`KT-425..445`: `21/21`), Giai đoạn 4 (`6/8 DONE` + `2 đã merge a504db0` chờ Mức D hợp nhất)**: `KT-446` R1 `proc_rt`, `KT-448` `HartSched<N>` General `635.088 B`, `KT-452` x64 mốc 2a, `KT-447` `fs.vidl` `Call` chặn (`turns 132→0`, −23,7 % thời gian, +30 % thông lượng), `KT-450` `PerHartLock` (`992.378 → 0 ppm`), `KT-453` a64 mốc 2c (2 EL0 IPC TAP 38), `KT-451` 5 pha `user+iommu` ngoài BKL (`canary_intact=1`), `KT-449` `product-general` (đỉnh `83 > 64` mapping, `namesrv`+`netsrv`+`fs_qemu`+`vishell`+`bigfile` sống đồng thời!).
                - **Giai đoạn 5 (`0/8 DONE` + `3 READY` + `5 BLOCKED` thuần DAG)**:
                  · **Đợt 1 (MỞ NGAY — 3 slot 0 % chồng tệp)**: **`KT-455`** (`F1` `ipc_fastpath` trong `vifast-core`, 0 B tăng `Mission`) ∥ **`KT-457`** (`aarch64` `bootmem::free_frame` thật + `create_low_only` + xả R1 `ipc2c.rs` `1.495→<900`) ∥ **`KT-459`** (`x86_64` mốc 2b TCB riêng + resume `shellpath` CPL3 TAP 46).
                  · **Cao điểm Thứ 2 (`10:00–13:00` & `15:00–19:00 JST`)**: **1 bộ nặng Mức D duy nhất** phủ gộp `KT-449 + KT-451 + KT-455` → Lead tự chốt `DONE` cả Giai đoạn 4 (`8/8`) & Đợt 1 Giai đoạn 5!
                  · **Đợt 2 (3 slot 0 % chồng tệp)**: **`KT-454`** (`S3` p2 nối `PerHartLock`+`Tier2` vào đường IPI nóng `rv`) ∥ **`KT-458`** (`aarch64` mốc 3: `v2/user/namesrv` chạy EL0 thật trả cap `RIGHT_GRANT`, TAP 39) ∥ **`KT-461`** (`HW1` p1 nhảy `e_entry` UEFI thật trên OVMF `x86_64`).
                  · **Đợt 3 (2 slot 0 % chồng tệp)**: **`KT-456`** (`product-general` + `virtio-iommu` DMA thật `iova != pa` + `Retype(IOSpace)`) ∥ **`KT-460`** (`x86_64` mốc 2c: 2 tiến trình CPL3 đổi `CR3` thật + IPC, TAP 47) → Mức D chốt Giai đoạn 5.
CỔNG          : **Ứng viên bàn giao Mức D gần nhất: `39b88b00` (`D2-317`)**: T2 **84/84**, `mutants` **41/41 KILLED**, `L1-full 400k` PASS, `Miri` PASS `7.558 s`, soak 3 arch (`1000/600/1000`) 0 lỗi, `bench-bkl` PASS (`992.378 → 0 ppm`), `bench-fs` **32/32**.
                **`a504db0` (`KT-451` + `KT-449`)**: `KT-449` chạm 6 tệp `vifast-core` ⇒ bắt buộc Mức D (gộp 1 lần cùng `KT-455` ở Cao điểm Thứ 2; Lead chạy ngay `reports/KT-449-nghiem-thu.md` + T2 + `product-general.sh` + `iommu-user.sh` + `mutants` và nối 2 runner vào `steps_gate.sh`!).
                Kiểm máy độc lập tại `a504db0` (`D2-318`): `B1.1 ratchet` `0/0/2/stale=0`, `check-boot-abi` `0 EP_*` / 511 tệp, `check-user-raw-bypass` `0 vi phạm` / 85 tệp, `mutants --lint` `41/60/60/0`, `verify-numbers` `ok=5 fail=0`, `vifast-agentctl lint --strict-state` **0 lỗi**.
KIẾN TRÚC     : (1) **Kiến trúc 5 tầng + Lõi Kép chạy thật trên QEMU**: `StaticStore` `181.424 B` (Mission) + `UntypedStore` `635.088 B` (General `product-general` sống đồng thời mọi dịch vụ);
                (2) **Bảo vệ DMA & Đa nhân**: 5 pha `user+iommu` ngoài BKL (`KT-451`), `PerHartLock` 0 ppm (`KT-450`), tiến tới nối IPI nóng (`KT-454`) + `ipc_fastpath` (`KT-455`) + DMA IOMMU thật trên `product-general` (`KT-456`).
TASK          : **463 task** — **DONE (453 task)** / **5 READY** / **5 BLOCKED** (**0 `REVIEW`, 0 chờ duyệt**).
                **`READY` đúng DAG (5 task)**:
                · **`KT-449` / `KT-451`** *(đã merge `a504db0` — chờ báo cáo `KT-449` + Mức D hợp nhất Cao điểm T2 → Lead tự chốt `DONE` khép 8/8 Giai đoạn 4)*: `product-general` (`UntypedStore` `635.088 B`, đỉnh `83 > 64`) & 5 pha `user+iommu` ngoài BKL (`canary_intact=1`).
                · **`KT-455`** *(P0, 2,5 h, `vifast-core` — Đợt 1 Slot 1)*: `F1` `ipc_fastpath` `Call`/`ReplyRecv` (0 B tăng `Mission`, `fastpath_hits > 0` trên `bench-fs`).
                · **`KT-457`** *(P0, 2 h, `plat-a64`/`kbin-a64` — Đợt 1 Slot 2)*: `bootmem::free_frame` thật + `VSpace::create_low_only` + xả R1 `ipc2c.rs` (`1.495 → < 900`).
                · **`KT-459`** *(P1, 2,5 h, `kbin-x86_64` — Đợt 1 Slot 3)*: parity `x86_64` mốc 2b (TCB/CSpace riêng + resume `shellpath` CPL3, TAP `45 → 46`, SMEP+SMAP thật).
                **`BLOCKED` thuần theo DAG (5 task — 100 % PRE-APPROVED `D2-318`)**: `KT-454` (`← 450, 455`), `KT-458` (`← 457, 459`), `KT-461` (`← 459`), `KT-456` (`← 449, 451, 454`), `KT-460` (`← 459, 458`).
ĐANG CHẠY    : **Bước 0**: Lead dựng `reports/KT-449-nghiem-thu.md` + chạy T2/`product-general.sh`/`iommu-user.sh`/`mutants` trên `a504db0` + nối 2 runner vào `steps_gate.sh`; **đồng thời mở ngay 3 slot Đợt 1 Giai đoạn 5 (`KT-455` ∥ `KT-457` ∥ `KT-459`)** trong ~12 h Cuối tuần 0,5× → Cao điểm Thứ 2 chạy 1 bộ Mức D hợp nhất (`KT-449 + KT-451 + KT-455`) → Đợt 2 (`KT-454` ∥ `KT-458` ∥ `KT-461`) → Đợt 3 (`KT-456` ∥ `KT-460`).
MÁY (sim)     : `size_of::<Machine<StaticStore, TestObserver>>()` = **181.424 B** (`PARTS=32`, `scalars=311`, `padding=1`, dư **3.408 B** dưới trần KT-312 `184.832 B` / pin D2-84 `196.608 B`); `Machine<UntypedStore, NoopObserver>` = **635.088 B** ≤ `655.360 B` (`GENERAL_MAX_MAPPINGS=256`, `GENERAL_MAX_UNTYPEDS=16`, `HartSched` `1025` ô).
CHẠY NẶNG     : **Đã chứng nhận tại `39b88b00` (`D2-317`)**: T2 `84/84`, `mutants 41/41`, `L1-full 400k`, `Miri 7.558 s`, soak 3 arch (`1000/600/1000`), `bench-bkl`, `bench-fs 32/32`. **Lượt nặng kế tiếp**: Cao điểm Thứ 2 (`10:00–13:00` & `15:00–19:00 JST`) — **1 bộ Mức D hợp nhất** phủ `KT-449 + KT-451 + KT-455`.
=== HẾT KHỐI HIỆN TẠI — mọi mục dưới đây là LỊCH SỬ ===
```
