# STATE — ViFastOs v2

Người ghi: **Agent 2** dòng OS. Cập nhật **sau mỗi bước** (để nén ngữ cảnh bất cứ lúc nào).
Khởi tạo: 2026-11-12 bởi người điều phối (vòng vá sau review). Cập nhật lần đầu: 2026-11-12 bởi Agent 2.
**Lịch sử KT-01..KT-329** (vòng 1 → vòng 25) đã tách sang [`archive/STATE-chu-ky-1.md`](archive/STATE-chu-ky-1.md) — **đọc-only**, giữ nguyên văn.

Khối dưới là **nguồn trạng thái hiện tại duy nhất**: lead và sub-agent đọc/ghi **trong** khối.
Cập nhật bằng cách thay nội dung giữa hai dòng mốc; **không** đổi định dạng hai dòng mốc.

```
=== KHỐI TRẠNG THÁI HIỆN TẠI (duy nhất) — cập nhật 2026-12-08 09:42 JST / 2026-12-08 00:42 UTC (Agent 0 D2-322: phê chuẩn GĐ 4 [8/8 DONE] + GĐ 4.5 [6/7 DONE, v2/ = 0], đồng bộ KT-455/457/459 DONE, tách Mức D-Core [--core] + mở KT-476 song song hoá mutants & vá selfbreak, chốt lịch Thứ 3 cho GĐ 5 Core Kernel Môi Trường Thật) ===
> **Quy ước giờ (Lead, 2026-12-01)**: mọi mốc trong `STATE.md`/`BLOCKED.md`/`JOURNAL/**` của Lead dùng **JST (UTC+9)**.
> `QUEUE.md`/`DECISIONS.md` của Agent 0 vẫn ghi **UTC** (chủ sở hữu Agent 0) — đối chiếu **JST = UTC + 9**.
> Log máy (`.log`, `meta.txt`) và tên thư mục `nightly-YYYYMMDD-HHMMSS` giữ **UTC** nguyên bản (bằng chứng máy, không đổi).
> Khung `D2-256`: Cao điểm 1 **10:00–13:00**, khe thấp điểm trưa **13:00–15:00**, Cao điểm 2 **15:00–19:00**,
> thấp điểm chính **19:00–10:00 (+1)**, biên an toàn **09:50** & **14:50** JST.
HEAD          : **`a17d31b`** (bố cục gốc phẳng hoàn tất sau `KT-467`; `git ls-files v2/` = **0**; `./bin/vifast` + wrapper `./bin/v2`).
PUSH          : đồng bộ `origin/main` (tag `archive/journal-pre-kt425` đã push).
KẾ HOẠCH      : **CHẶNG ĐƯỜNG HIỆN TẠI (`D2-321`/`D2-322`, 100 % PRE-APPROVED, 0 GitHub Actions, 0 nới ngưỡng)**:
                - **🎉 ĐÃ KHÉP 100 %**: Đại tu Chặng 0–3 (`80/80 DONE`), Hậu-Đại-tu (`21/21 DONE`), **Giai đoạn 4 (`8/8 DONE` — `KT-449`/`KT-451` Mức D đầy đủ `@68067e63`)**, cùng **3 task Đợt 1 cũ (`KT-455` fastpath, `KT-457` a64 bitmap+R1, `KT-459` x64 mốc 2b `sched2b.rs`) ĐÃ `DONE` (`D2-322`)**!
                - **1️⃣ Khép nốt Giai đoạn 4.5 (`6/7 DONE`, còn `KT-468` `READY` — Cao điểm 1 Thứ 3 `10:00–13:00 JST`)**: `KT-462..467` đã `DONE` (Miri **4,06×** `7.375→1.802 s`, `v2/` = 0, `spec/` 62 dòng path-only `0 non-path diff`, T2 `87/87 PASS @ea43a1ff`); Lead chạy Mức D đầy đủ (`./bin/vifast nightly --all` + T2) trên `VBREV_ALGO kt134-v6` + cập nhật `README.md` → **tự chốt `KT-468 = DONE`**.
                - **2️⃣ Giai đoạn 5 — CORE KERNEL MÔI TRƯỜNG THẬT (`KT-469..KT-476` + `KT-454`/`456`, 10 task còn lại — mở ngay `13:00 JST`)**:
                  · **Đợt 1 (`13:00 JST`, 3 slot `0 %` chồng tệp → 1 lượt Mức D-Core ở Cao điểm 2 `15:00–19:00 JST`)**: **`KT-469`** (tái chế slot `objects[]`/`caps[]`, 10k vòng 0 cạn!) ∥ **`KT-470`** (xoá quét `O(N)` `set_now`/`unlink_tcb_queues` + nối 3 dòng `ipc_fastpath_stats()` vào `bench-fs.sh`) ∥ **`KT-476`** (cô lập `V2_RUN_TMP`/`CARGO_TARGET_DIR` mở lại `mutants --jobs` **41/41 ~18–22m** + thêm `./bin/vifast nightly --core` + vá bẫy `selfbreak`/`STATUS.md`).
                  · **Đợt 2 (`19:00 JST+`, 3 slot `0 %` chồng tệp)**: **`KT-471`** (Timer Preemption thật cho U-mode, chống `loop {}` treo OS!) ∥ **`KT-472`** (cách ly lỗi U-mode + demand paging `inject_fault` → `fault_ep`, 0 PANIC kernel!) ∥ **`KT-454`** (`S3` p2 IPI nóng không BKL).
                  · **Đợt 3a (3 slot `0 %` chồng tệp)**: **`KT-473`** (xoá `proc_rt::turn()` demo, SMP U-mode thật 2–4 hart + TLB shootdown IPI!) ∥ **`KT-474`** (driver/UART chạy theo ngắt thật `IrqHandler → Notification::Wait`, cắt > 90 % busy-poll!) ∥ **`KT-456`** (`Retype(IOSpace)` + DMA `virtio-iommu` thật trên `product-general`).
                  · **Đợt 3b Chốt Core**: **`KT-475`** (`BootInfo`/DTB động + `General` cấp phát động theo RAM `-m 128M/256M/512M`) → **Mức D đầy đủ (`nightly --all` + T2)** chốt Core Production Ready!
                - **3️⃣ Giai đoạn 6 — ĐA KIẾN TRÚC & PHẦN CỨNG (CHỈ CÒN 3 TASK, nối sau `KT-475`)**: **`KT-458`** (`a64` `namesrv` EL0) ∥ **`KT-461`** (UEFI 64-bit Long Mode `e_entry` OVMF) → **`KT-460`** (`x64` 2c `ipc2c.rs` + Mức D đầy đủ).
CỔNG          : **T2 `87/87 PASS @ea43a1ff`** (980 s, bố cục gốc phẳng); độc lập tại `a17d31b`: `B1.1 0/0/2/stale=0`, `check-boot-abi 0 EP_* / 516 tệp`, `R5 0 vi phạm / 85 tệp`, `mutants --lint 41/60/60/0`, `check-no-v2-prefix files=968 hits=0`, `verify-numbers ok=5 fail=0`, `git ls-files v2/ == 0`. Bằng chứng ảnh/soak cũ mất hiệu lực do `VBREV_ALGO kt134-v6` → chạy mới ở `KT-468`.
KIẾN TRÚC     : (1) **5 tầng + Lõi Kép + Bố cục gốc phẳng**: `StaticStore` `181.424 B` (Mission) + `UntypedStore` `635.088 B` (General), `v2/` = 0 tệp, **0 GitHub Actions**;
                (2) **Đích `D2-321`/`D2-322`**: Mức D-Core nhanh (`~65–75 phút` sau `KT-476`) + **Lõi kernel chạy thật 100 %** (tái chế slot 0 cạn, `O(1)`, fastpath đã có, preemptive SMP đa nhân, cách ly lỗi không PANIC, driver IRQ thật, DMA IOMMU thật, RAM/DTB động) → hoàn thiện nốt 3 task đa kiến trúc `a64`/`x64`/UEFI.
TASK          : **478 task** — **DONE (464 task)** / **1 READY (`KT-468`)** / **13 BLOCKED thuần DAG** (**0 `REVIEW`**, **0 lỗi `agentctl lint --strict-state`**).
ĐANG CHẠY    : `KT-468` — đã xong kiểm toán gốc (`JOURNAL/kt468-kiem-toan-goc.md`) + báo cáo A/B (`reports/KT-468-do-luong-cong.md`); chờ chạy **Mức D đầy đủ (`./bin/vifast nightly --all` + T2)** trong **Cao điểm 1 Thứ 3 (`10:00–13:00 JST`)** trên `VBREV_ALGO kt134-v6` + cập nhật `README.md` → chốt `DONE`.
MÁY (sim)     : `size_of::<Machine<StaticStore, TestObserver>>()` = **181.424 B** (`PARTS=32`, `scalars=311`, `padding=1`, dư **3.408 B** dưới trần KT-312 `184.832 B` / pin D2-84 `196.608 B`); `Machine<UntypedStore, NoopObserver>` = **635.088 B** ≤ `655.360 B` (`GENERAL_MAX_MAPPINGS=256`, `GENERAL_MAX_UNTYPEDS=16`, `HartSched` `1025` ô).
CHẠY NẶNG     : **Mức D đầy đủ** (có Soak 4 profile N đầy) hẹn **10:00 JST (`01:00 UTC`)** cho `KT-468` (lập nền `VBREV_ALGO kt134-v6`); từ Đợt 1 Core (`15:00 JST`) dùng **Mức D-Core** (`--core`, bỏ 42m soak theo `D2-314`; chỉ chạy lại Soak 4 profile ở mốc `KT-475` và `KT-460`).
=== HẾT KHỐI HIỆN TẠI — mọi mục dưới đây là LỊCH SỬ ===
```
