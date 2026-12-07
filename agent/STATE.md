# STATE — ViFastOs v2

Người ghi: **Agent 2** dòng OS. Cập nhật **sau mỗi bước** (để nén ngữ cảnh bất cứ lúc nào).
Khởi tạo: 2026-11-12 bởi người điều phối (vòng vá sau review). Cập nhật lần đầu: 2026-11-12 bởi Agent 2.
**Lịch sử KT-01..KT-329** (vòng 1 → vòng 25) đã tách sang [`archive/STATE-chu-ky-1.md`](archive/STATE-chu-ky-1.md) — **đọc-only**, giữ nguyên văn.

Khối dưới là **nguồn trạng thái hiện tại duy nhất**: lead và sub-agent đọc/ghi **trong** khối.
Cập nhật bằng cách thay nội dung giữa hai dòng mốc; **không** đổi định dạng hai dòng mốc.

```
=== KHỐI TRẠNG THÁI HIỆN TẠI (duy nhất) — cập nhật 2026-12-08 05:43 JST / 2026-12-07 20:43 UTC (Agent 0 D2-321: tái định hướng Giai đoạn 5 sang "CORE KERNEL MÔI TRƯỜNG THẬT TRƯỚC" KT-469..KT-475 + KT-454/455/456 [10 task xoá 7 đường tắt demo: tái chế slot 10k vòng, O(1) core, ipc_fastpath, Timer Preemption thật, Fault Isolation + Demand Paging, SMP U-mode 2–4 hart + TLB shootdown, Driver IRQ thật, DMA IOMMU thật, BootInfo/RAM động], dời parity a64/x64/UEFI sang Giai đoạn 6; giữ Giai đoạn 4.5 KT-462..468 chạy trước!) ===
> **Quy ước giờ (Lead, 2026-12-01)**: mọi mốc trong `STATE.md`/`BLOCKED.md`/`JOURNAL/**` của Lead dùng **JST (UTC+9)**.
> `QUEUE.md`/`DECISIONS.md` của Agent 0 vẫn ghi **UTC** (chủ sở hữu Agent 0) — đối chiếu **JST = UTC + 9**.
> Log máy (`.log`, `meta.txt`) và tên thư mục `nightly-YYYYMMDD-HHMMSS` giữ **UTC** nguyên bản (bằng chứng máy, không đổi).
> Khung `D2-256`: Cao điểm 1 **10:00–13:00**, khe thấp điểm trưa **13:00–15:00**, Cao điểm 2 **15:00–19:00**,
> thấp điểm chính **19:00–10:00 (+1)**, biên an toàn **09:50** & **14:50** JST.
HEAD          : **`ea43a1ff`** (bố cục gốc phẳng sau `KT-467`; `v2/` = 0 tệp).
                `task/kt467-move` — đã `git mv v2/* .` + sửa path-only, **chờ lead commit**).
PUSH          : Lead push ngay sau commit chốt `KT-467` (T2 xanh).
KẾ HOẠCH      : **3 TẦNG CHIẾN LƯỢC (`D2-320`/`D2-321`, 100 % PRE-APPROVED, 0 GitHub Actions, 0 nới ngưỡng)**:
                - **🎉 Đại tu (`80/80`), Hậu-Đại-tu (`21/21`), Giai đoạn 4 (`6/8 DONE` + `2 đã xong T2 86/86 @b704ddc0` chờ Mức D chốt trong Cao điểm 2)**: Lead vá 29 lỗi Luật 1 ở `KT-449-nghiem-thu.md` + dán Mức D → tự chốt `DONE` `KT-449`/`KT-451`.
                - **1️⃣ Giai đoạn 4.5 (`KT-462..KT-468`, CHẠY TRƯỚC — Đợt A mở `READY` ngay `19:00 JST` 4 slot `0 %` chồng)**: **`KT-462`** (Miri 5×) ∥ **`KT-463`** (`mutants` 5×) ∥ **`KT-464`** (T2/T1 3× + §6.3 cache + `v2 report-check`) ∥ **`KT-465`** (dọn 15 `.md` gốc + nén `agent/` `53 MB → < 5 MB`) → Đợt B **`KT-466` → `KT-467` (`git mv v2/* .` + `./bin/vifast`) → `KT-468`** (kiểm toán + Mức D A/B).
                - **2️⃣ Giai đoạn 5 MỚI — CORE KERNEL MÔI TRƯỜNG THẬT (`KT-469..KT-475` + `KT-454`/`455`/`456`, 10 task xoá 7 bức tường demo!)**:
                  · **Đợt 1 Core (gom 1 lượt Mức D tốc độ mới)**: **`KT-469`** (tái chế slot `objects[]`/`caps[]`, 10k vòng 0 cạn!) ∥ **`KT-455`** (`F1` `ipc_fastpath` `AtomicU32` 0 B) ∥ **`KT-470`** (xoá quét `O(N)` `set_now`/`unlink_tcb_queues`).
                  · **Đợt 2 Core (Runtime thật)**: **`KT-471`** (Timer Preemption thật cho U-mode, chống `loop {}` treo OS!) ∥ **`KT-472`** (cách ly lỗi U-mode + demand paging `inject_fault` → `fault_ep`, 0 PANIC kernel!) ∥ **`KT-454`** (`S3` p2 IPI nóng không BKL).
                  · **Đợt 3a Core**: **`KT-473`** (xoá `proc_rt::turn()` demo, SMP U-mode thật 2–4 hart + TLB shootdown IPI!) ∥ **`KT-474`** (driver/UART chạy theo ngắt thật `IrqHandler → Notification::Wait`, cắt > 90 % busy-poll!) ∥ **`KT-456`** (`Retype(IOSpace)` + DMA `virtio-iommu` thật trên `product-general`).
                  · **Đợt 3b Chốt Core**: **`KT-475`** (`BootInfo`/DTB động + `General` cấp phát động từ RAM `-m 128M/256M/512M`) → Mức D chốt Core Production Ready!
                - **3️⃣ Giai đoạn 6 — ĐA KIẾN TRÚC & PHẦN CỨNG (`KT-457..KT-461`, nối sau `KT-475`)**: `KT-457` (`a64` bitmap+R1) ∥ `KT-459` (`x64` 2b `sched2b.rs`) → `KT-458` (`a64` `namesrv` EL0) ∥ `KT-461` (UEFI 64-bit `e_entry` OVMF) → `KT-460` (`x64` 2c `ipc2c.rs`).
CỔNG          : **T2 87/87 PASS `@ea43a1ff`** (bố cục phẳng, 980 s); `check` 52/52; `verify-numbers ok=5`; `algo-strict 15/15`; ktest thật 9 suite PASS. **Bằng chứng ảnh/soak cũ mất hiệu lực** do `VBREV_ALGO` kt134-v6.
                **⚠️ Lưu ý tại `162440d`**: `verify-numbers.py` báo **29 lỗi Luật 1** trong `v2/agent/reports/KT-449-nghiem-thu.md` — Lead sửa cùng lúc chốt Mức D `KT-449`/`KT-451`.
KIẾN TRÚC     : (1) **5 tầng + Lõi Kép**: `StaticStore` `181.424 B` (Mission) + `UntypedStore` `635.088 B` (General);
                (2) **Đích `D2-320`/`D2-321`**: Cổng nhanh 4× + repo phẳng gốc (`v2/` = 0, **0 GitHub Actions**) → **Lõi kernel chạy thật 100 %** (tái chế slot 0 cạn, `O(1)`, fastpath, preemptive SMP đa nhân, cách ly lỗi không PANIC, driver IRQ thật, DMA IOMMU thật, RAM/DTB động) → đa kiến trúc `a64`/`x64`/UEFI.
TASK          : **477 task** — **DONE (461 task)** / **1 READY (`KT-468`)** / **15 BLOCKED** (**0 `REVIEW`**); Giai đoạn 4.5 Đợt A+B xong.
                **`READY` đúng DAG (6 task)**: **`KT-449`**, **`KT-451`** (chốt Mức D GĐ 4) + **4 task Đợt A Giai đoạn 4.5**: **`KT-462`** (Miri 5×), **`KT-463`** (`mutants` 5×), **`KT-464`** (T2/T1 3× + `report-check`), **`KT-465`** (dọn gốc + nén `agent/`).
                **`BLOCKED` thuần DAG (18 task — 100 % PRE-APPROVED)**: GĐ 4.5B `KT-466..468` → GĐ 5 Core thật `KT-469/455/470/471/472/454/473/474/456/475` → GĐ 6 Đa kiến trúc & HW `KT-457..461`.
ĐANG CHẠY    : `KT-468` — kiểm toán bố cục gốc + chốt A/B trên dấu vân tay mới; lượt Mức D nặng hẹn khung Cao điểm 10:00–13:00 JST.
                `task/kt467-move` (`v2/` = 0 tệp, checker `--strict-paths` `hits=0/paths=0`, allowlist rỗng);
                **chờ lead commit** (hook `vifast-guard` đòi `VIFAST_ROLE=lead`) rồi `KT-468` kiểm toán + chốt A/B.
MÁY (sim)     : `size_of::<Machine<StaticStore, TestObserver>>()` = **181.424 B** (`PARTS=32`, `scalars=311`, `padding=1`, dư **3.408 B** dưới trần KT-312 `184.832 B` / pin D2-84 `196.608 B`); `Machine<UntypedStore, NoopObserver>` = **635.088 B** ≤ `655.360 B` (`GENERAL_MAX_MAPPINGS=256`, `GENERAL_MAX_UNTYPEDS=16`, `HartSched` `1025` ô).
CHẠY NẶNG     : T2 phẳng hoá 980 s PASS. Lượt Mức D (L1-full + Miri + mutants + soak) **phải chạy lại** vì `VBREV_ALGO` đổi — hẹn 10:00 JST (01:00 UTC).
=== HẾT KHỐI HIỆN TẠI — mọi mục dưới đây là LỊCH SỬ ===
```
