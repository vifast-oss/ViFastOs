# STATE — ViFastOs v2

Người ghi: **Agent 2** dòng OS. Cập nhật **sau mỗi bước** (để nén ngữ cảnh bất cứ lúc nào).
Khởi tạo: 2026-11-12 bởi người điều phối (vòng vá sau review). Cập nhật lần đầu: 2026-11-12 bởi Agent 2.
**Lịch sử KT-01..KT-329** (vòng 1 → vòng 25) đã tách sang [`archive/STATE-chu-ky-1.md`](archive/STATE-chu-ky-1.md) — **đọc-only**, giữ nguyên văn.

Khối dưới là **nguồn trạng thái hiện tại duy nhất**: lead và sub-agent đọc/ghi **trong** khối.
Cập nhật bằng cách thay nội dung giữa hai dòng mốc; **không** đổi định dạng hai dòng mốc.

```
=== KHỐI TRẠNG THÁI HIỆN TẠI (duy nhất) — cập nhật 2026-12-07 19:35 JST / 10:35 UTC (Agent 0 D2-321: tái định hướng Giai đoạn 5 sang "CORE KERNEL MÔI TRƯỜNG THẬT TRƯỚC" KT-469..KT-475 + KT-454/455/456 [10 task xoá 7 đường tắt demo: tái chế slot 10k vòng, O(1) core, ipc_fastpath, Timer Preemption thật, Fault Isolation + Demand Paging, SMP U-mode 2–4 hart + TLB shootdown, Driver IRQ thật, DMA IOMMU thật, BootInfo/RAM động], dời parity a64/x64/UEFI sang Giai đoạn 6; giữ Giai đoạn 4.5 KT-462..468 chạy trước!) ===
> **Quy ước giờ (Lead, 2026-12-01)**: mọi mốc trong `STATE.md`/`BLOCKED.md`/`JOURNAL/**` của Lead dùng **JST (UTC+9)**.
> `QUEUE.md`/`DECISIONS.md` của Agent 0 vẫn ghi **UTC** (chủ sở hữu Agent 0) — đối chiếu **JST = UTC + 9**.
> Log máy (`.log`, `meta.txt`) và tên thư mục `nightly-YYYYMMDD-HHMMSS` giữ **UTC** nguyên bản (bằng chứng máy, không đổi).
> Khung `D2-256`: Cao điểm 1 **10:00–13:00**, khe thấp điểm trưa **13:00–15:00**, Cao điểm 2 **15:00–19:00**,
> thấp điểm chính **19:00–10:00 (+1)**, biên an toàn **09:50** & **14:50** JST.
HEAD          : **`5f46af3c`** (main local: D2-320+D2-321 + KT-462 Miri song song + KT-463 mutants song song + KT-464 tăng tốc cổng (một phần) + KT-465 dọn repo + KT-466 OS_ROOT; sắp T2 rồi A/B Mức D).
PUSH          : Lead push ngay sau commit chốt `KT-449`/`KT-451` (đồng bộ `origin/main`).
KẾ HOẠCH      : **3 TẦNG CHIẾN LƯỢC (`D2-320`/`D2-321`, 100 % PRE-APPROVED, 0 GitHub Actions, 0 nới ngưỡng)**:
                - **🎉 Đại tu (`80/80`), Hậu-Đại-tu (`21/21`), Giai đoạn 4 (`6/8 DONE` + `2 đã xong T2 86/86 @b704ddc0` chờ Mức D chốt trong Cao điểm 2)**: Lead vá 29 lỗi Luật 1 ở `KT-449-nghiem-thu.md` + dán Mức D → tự chốt `DONE` `KT-449`/`KT-451`.
                - **1️⃣ Giai đoạn 4.5 (`KT-462..KT-468`, CHẠY TRƯỚC — Đợt A mở `READY` ngay `19:00 JST` 4 slot `0 %` chồng)**: **`KT-462`** (Miri 5×) ∥ **`KT-463`** (`mutants` 5×) ∥ **`KT-464`** (T2/T1 3× + §6.3 cache + `v2 report-check`) ∥ **`KT-465`** (dọn 15 `.md` gốc + nén `agent/` `53 MB → < 5 MB`) → Đợt B **`KT-466` → `KT-467` (`git mv v2/* .` + `./bin/vifast`) → `KT-468`** (kiểm toán + Mức D A/B).
                - **2️⃣ Giai đoạn 5 MỚI — CORE KERNEL MÔI TRƯỜNG THẬT (`KT-469..KT-475` + `KT-454`/`455`/`456`, 10 task xoá 7 bức tường demo!)**:
                  · **Đợt 1 Core (gom 1 lượt Mức D tốc độ mới)**: **`KT-469`** (tái chế slot `objects[]`/`caps[]`, 10k vòng 0 cạn!) ∥ **`KT-455`** (`F1` `ipc_fastpath` `AtomicU32` 0 B) ∥ **`KT-470`** (xoá quét `O(N)` `set_now`/`unlink_tcb_queues`).
                  · **Đợt 2 Core (Runtime thật)**: **`KT-471`** (Timer Preemption thật cho U-mode, chống `loop {}` treo OS!) ∥ **`KT-472`** (cách ly lỗi U-mode + demand paging `inject_fault` → `fault_ep`, 0 PANIC kernel!) ∥ **`KT-454`** (`S3` p2 IPI nóng không BKL).
                  · **Đợt 3a Core**: **`KT-473`** (xoá `proc_rt::turn()` demo, SMP U-mode thật 2–4 hart + TLB shootdown IPI!) ∥ **`KT-474`** (driver/UART chạy theo ngắt thật `IrqHandler → Notification::Wait`, cắt > 90 % busy-poll!) ∥ **`KT-456`** (`Retype(IOSpace)` + DMA `virtio-iommu` thật trên `product-general`).
                  · **Đợt 3b Chốt Core**: **`KT-475`** (`BootInfo`/DTB động + `General` cấp phát động từ RAM `-m 128M/256M/512M`) → Mức D chốt Core Production Ready!
                - **3️⃣ Giai đoạn 6 — ĐA KIẾN TRÚC & PHẦN CỨNG (`KT-457..KT-461`, nối sau `KT-475`)**: `KT-457` (`a64` bitmap+R1) ∥ `KT-459` (`x64` 2b `sched2b.rs`) → `KT-458` (`a64` `namesrv` EL0) ∥ `KT-461` (UEFI 64-bit `e_entry` OVMF) → `KT-460` (`x64` 2c `ipc2c.rs`).
CỔNG          : **T2 `86/86 PASS` `@4d694480`** (22 bước làn sau6 gồm `product-general` + `iommu-user`); **Mức D `KT-449`/`KT-451` ĐỦ**: `nightly --all` trên `68067e63` (L1-full PASS 561 s, Miri PASS 7375 s, đột biến PASS 3526 s, `dirty=0`) + soak bốn profile + ảnh sản phẩm ba bước PASS trên `371992eb` (`JOURNAL/nightly/*/summary.log`).
                **⚠️ Lưu ý tại `162440d`**: `verify-numbers.py` báo **29 lỗi Luật 1** trong `v2/agent/reports/KT-449-nghiem-thu.md` — Lead sửa cùng lúc chốt Mức D `KT-449`/`KT-451`.
KIẾN TRÚC     : (1) **5 tầng + Lõi Kép**: `StaticStore` `181.424 B` (Mission) + `UntypedStore` `635.088 B` (General);
                (2) **Đích `D2-320`/`D2-321`**: Cổng nhanh 4× + repo phẳng gốc (`v2/` = 0, **0 GitHub Actions**) → **Lõi kernel chạy thật 100 %** (tái chế slot 0 cạn, `O(1)`, fastpath, preemptive SMP đa nhân, cách ly lỗi không PANIC, driver IRQ thật, DMA IOMMU thật, RAM/DTB động) → đa kiến trúc `a64`/`x64`/UEFI.
TASK          : **477 task** — **DONE (455 task)** / **4 READY** / **18 BLOCKED** (**0 `REVIEW`, 0 chờ duyệt**); `KT-449`/`KT-451` vừa chốt `DONE` (Giai đoạn 4 = **8/8**).
                **`READY` đúng DAG (6 task)**: **`KT-449`**, **`KT-451`** (chốt Mức D GĐ 4) + **4 task Đợt A Giai đoạn 4.5**: **`KT-462`** (Miri 5×), **`KT-463`** (`mutants` 5×), **`KT-464`** (T2/T1 3× + `report-check`), **`KT-465`** (dọn gốc + nén `agent/`).
                **`BLOCKED` thuần DAG (18 task — 100 % PRE-APPROVED)**: GĐ 4.5B `KT-466..468` → GĐ 5 Core thật `KT-469/455/470/471/472/454/473/474/456/475` → GĐ 6 Đa kiến trúc & HW `KT-457..461`.
ĐANG CHẠY    : **Thấp điểm chính (`19:00 JST`+)**: mở 4 slot Đợt A Giai đoạn 4.5 — `KT-462` (Miri song song) ∥ `KT-463` (`mutants` lọc copy + `--jobs`) ∥ `KT-464` (T2 nhanh: truyền log cho `selftest.sh`, cân làn QEMU, cache selftest, sửa lỗi vòng `while read` ăn stdin của `nightly_run`) ∥ `KT-465` (dọn gốc + nén `agent/`). **KT-465 xong phần việc: 15 tệp gốc + `review/` đã vào `docs/archive/history/`, `JOURNAL/` 50 MB → 6,8 MB, tag `archive/journal-pre-kt425`; toàn bộ thay đổi đã stage, chờ Lead commit + cập nhật `STATE`.**
MÁY (sim)     : `size_of::<Machine<StaticStore, TestObserver>>()` = **181.424 B** (`PARTS=32`, `scalars=311`, `padding=1`, dư **3.408 B** dưới trần KT-312 `184.832 B` / pin D2-84 `196.608 B`); `Machine<UntypedStore, NoopObserver>` = **635.088 B** ≤ `655.360 B` (`GENERAL_MAX_MAPPINGS=256`, `GENERAL_MAX_UNTYPEDS=16`, `HartSched` `1025` ô).
CHẠY NẶNG     : Đã chứng nhận `KT-449`/`KT-451` tại `68067e63`/`371992eb` (`D2-318`/`D2-321`); **lượt nặng kế tiếp** = Mức D `--no-cache` A/B sau khi `KT-462..465` xong (đo tốc độ cổng mới), rồi Mức D gộp Đợt 1 Core `KT-469`/`KT-455`/`KT-470`.
=== HẾT KHỐI HIỆN TẠI — mọi mục dưới đây là LỊCH SỬ ===
```
