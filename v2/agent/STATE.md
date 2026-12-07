# STATE — ViFastOs v2

Người ghi: **Agent 2** dòng OS. Cập nhật **sau mỗi bước** (để nén ngữ cảnh bất cứ lúc nào).
Khởi tạo: 2026-11-12 bởi người điều phối (vòng vá sau review). Cập nhật lần đầu: 2026-11-12 bởi Agent 2.
**Lịch sử KT-01..KT-329** (vòng 1 → vòng 25) đã tách sang [`archive/STATE-chu-ky-1.md`](archive/STATE-chu-ky-1.md) — **đọc-only**, giữ nguyên văn.

Khối dưới là **nguồn trạng thái hiện tại duy nhất**: lead và sub-agent đọc/ghi **trong** khối.
Cập nhật bằng cách thay nội dung giữa hai dòng mốc; **không** đổi định dạng hai dòng mốc.

```
=== KHỐI TRẠNG THÁI HIỆN TẠI (duy nhất) — cập nhật 2026-12-07 15:20 JST / 06:20 UTC (Agent 0 D2-320: mở Giai đoạn 4.5 "Tăng tốc Cổng 4× & Tái cấu trúc Repo Gọn Sạch v2/ → gốc" KT-462..KT-468 [7 task ≤ 2,5 h, 100 % PRE-APPROVED, 0 GitHub Actions, 0 nới ngưỡng]; Đợt A mở ngay 4 slot 0 % chồng tệp: KT-462 Miri 5× ∥ KT-463 mutants 5× ∥ KT-464 T2/T1 3× ∥ KT-465 dọn gốc & nén agent/ 53 MB → < 5 MB; Đợt B KT-466..468 đẩy v2/ ra gốc; rồi chạy Giai đoạn 5 KT-454..461 trên cây sạch & cổng nhanh 4×!) ===
> **Quy ước giờ (Lead, 2026-12-01)**: mọi mốc trong `STATE.md`/`BLOCKED.md`/`JOURNAL/**` của Lead dùng **JST (UTC+9)**.
> `QUEUE.md`/`DECISIONS.md` của Agent 0 vẫn ghi **UTC** (chủ sở hữu Agent 0) — đối chiếu **JST = UTC + 9**.
> Log máy (`.log`, `meta.txt`) và tên thư mục `nightly-YYYYMMDD-HHMMSS` giữ **UTC** nguyên bản (bằng chứng máy, không đổi).
> Khung `D2-256`: Cao điểm 1 **10:00–13:00**, khe thấp điểm trưa **13:00–15:00**, Cao điểm 2 **15:00–19:00**,
> thấp điểm chính **19:00–10:00 (+1)**, biên an toàn **09:50** & **14:50** JST.
HEAD          : **`162440d`** (`origin/main` + `D2-320`; Lead đã xong Bước 0: `198124a` sửa 2 hồi quy + `b704ddc` nối bước 91/92 vào T2 `86/86` + `162440d` báo cáo `KT-449` [lưu ý còn 29 lỗi Luật 1 `verify-numbers` ở `KT-449-nghiem-thu.md` cần sửa khi chốt Mức D]; ứng viên Mức D gần nhất `39b88b00`).
PUSH          : `origin/main` đồng bộ ngay sau commit `D2-320`.
KẾ HOẠCH      : **GIAI ĐOẠN 4.5 (`D2-320`, 2026-12-07 — Tăng tốc Cổng 4× & Đẩy toàn bộ `v2/` ra gốc repo, `KT-462..KT-468`, 7 task ≤ 2,5 h, 100 % PRE-APPROVED, 0 GitHub Actions, 0 nới ngưỡng) → GIAI ĐOẠN 5 (`KT-454..KT-461`)**:
                - **🎉 Đại tu (`80/80`), Hậu-Đại-tu (`21/21`), Giai đoạn 4 (`6/8 DONE` + `2 đã xong T2 86/86 @b704ddc0` chờ Mức D chốt trong Cao điểm 2)**: Lead vá 29 lỗi Luật 1 trong `KT-449-nghiem-thu.md` + dán số đo Mức D → tự chốt `DONE` `KT-449`/`KT-451` (khép 8/8 Giai đoạn 4).
                - **Giai đoạn 4.5 — Đợt A (MỞ `READY` NGAY `19:00 JST` — 4 slot song song 0 % chồng tệp, 0 đổi đường dẫn `v2/`)**:
                  · **`KT-462`** (`2 h`, `steps_nightly.sh`): Miri pre-compile + pool `ncpu - 1` (`126 phút → ~20–25 phút` `[ƯL]`, 27/27 target).
                  · **`KT-463`** (`2,5 h`, `mutants.py`): cắt `JOURNAL` 50 MB khỏi `_copy_tree` + `--jobs` 2 xô (`65 phút → ~10–15 phút` `[ƯL]`, 41/41 KILLED).
                  · **`KT-464`** (`2,5 h`, `gate`/`selftest`/`soak`/`wake-depinfo`): gỡ `selftest.sh` `353 s`, tách target 3 arch, tăng tốc `soak --selftest`, cache băm §6.3 + `--no-cache`, thêm `v2 report-check <file>` (`T2 17 → ~5 phút` `[ƯL]`).
                  · **`KT-465`** (`2 h`, gốc repo + `v2/agent/` + `vifast-agentctl`): dọn 15 tệp `.md` gốc + `review/` → `docs/archive/history/`, tag `archive/journal-pre-kt425` & nén `agent/` (`53 MB → < 5 MB` `[ƯL]`), tách `DECISIONS`/`QUEUE` cũ (0 cảnh báo legacy).
                - **Giai đoạn 4.5 — Đợt B (tuần tự khi 0 nhánh tính năng mở)**: **`KT-466`** (`OS_ROOT` + `check-no-v2-prefix.py`) → **`KT-467`** (`git mv v2/* .` + root `Cargo.toml` + `./bin/vifast` + `spec/` path-only + 19 `[[legacy]]` path 0 đổi SHA + xoá `v2/`) → **`KT-468`** (kiểm toán sạch + đo A/B Mức D `--no-cache` + cập nhật tài liệu).
                - **Giai đoạn 5 (`KT-454..KT-461`, mở tự động sau `KT-468`)**: Đợt 1 (`KT-455` ∥ `KT-457` ∥ `KT-459`) → Đợt 2 (`KT-454` ∥ `KT-458` ∥ `KT-461`) → Đợt 3 (`KT-456` ∥ `KT-460`) theo blueprint `D2-318`/`D2-319`.
CỔNG          : **T2 gần nhất: `86/86 PASS` `@b704ddc0`** (đã nối bước 91 `product-general` 12/12 + bước 92 `iommu-user` 4/4 TAP!); **Mức D gần nhất: `39b88b00` (`D2-317`)**.
                **⚠️ Lưu ý tại `162440d`**: `verify-numbers.py` báo **29 lỗi Luật 1** trong `v2/agent/reports/KT-449-nghiem-thu.md` — Lead sửa cùng lúc chốt Mức D `KT-449`/`KT-451`.
KIẾN TRÚC     : (1) **Kiến trúc 5 tầng + Lõi Kép chạy thật trên QEMU**: `StaticStore` `181.424 B` (Mission) + `UntypedStore` `635.088 B` (General `product-general`, đỉnh `83 > 64` mapping);
                (2) **Đích `D2-320`**: Mức D giảm `264 phút → ~60 phút` `[ƯL]` (4×), T2 `17 → ~5 phút` `[ƯL]`, repo phẳng tại gốc (`kernel/`, `user/`, `lib/`, `sim/`, `boot/`, `bin/vifast`, `agent/`, `test/`, `tools/`, `spec/`, `docs/`), `git ls-files v2/ == 0`, **0 GitHub Actions**.
TASK          : **470 task** — **DONE (453 task)** / **6 READY** / **11 BLOCKED** (**0 `REVIEW`, 0 chờ duyệt**).
                **`READY` đúng DAG (6 task)**:
                · **`KT-449` / `KT-451`** *(đã xong T2 `86/86` `@b704ddc0` — Lead vá 29 lỗi `verify-numbers` ở `KT-449-nghiem-thu.md` + dán Mức D → tự chốt `DONE` khép 8/8 Giai đoạn 4)*.
                · **`KT-462`** *(P0, 2 h, Đợt A Slot 1)*: Miri pre-compile + pool `ncpu - 1` (`126 phút → ~20–25 phút` `[ƯL]`).
                · **`KT-463`** *(P0, 2,5 h, Đợt A Slot 2)*: `mutants.py` cắt `JOURNAL` 50 MB + `--jobs` 2 xô (`65 phút → ~10–15 phút` `[ƯL]`).
                · **`KT-464`** *(P0, 2,5 h, Đợt A Slot 3)*: T2/T1 3× (`selftest.sh` log reuse, 3-arch target dirs, fast soak selftest, §6.3 hash cache + `--no-cache`, `v2 report-check`).
                · **`KT-465`** *(P0, 2 h, Đợt A Slot 4)*: dọn 15 tệp `.md` gốc + `review/` → `docs/archive/history/`, tag `archive/journal-pre-kt425` & nén `agent/` (`53 MB → < 5 MB` `[ƯL]`).
                **`BLOCKED` thuần DAG (11 task — 100 % PRE-APPROVED `D2-318`/`D2-319`/`D2-320`)**: Đợt B `KT-466` (`← 464, 465`), `KT-467` (`← 466`), `KT-468` (`← 467`) → Giai đoạn 5 `KT-455`, `KT-457`, `KT-459`, `KT-454`, `KT-458`, `KT-461`, `KT-456`, `KT-460`.
ĐANG CHẠY    : **Cao điểm 2 Thứ 2 (`15:00–19:00 JST`)**: Lead chốt nốt Mức D `KT-449`/`KT-451` (+ vá 29 lỗi Luật 1 `KT-449-nghiem-thu.md`); **`19:00 JST+` (Thấp điểm 0,5×)**: mở ngay **4 slot Đợt A Giai đoạn 4.5 (`KT-462` ∥ `KT-463` ∥ `KT-464` ∥ `KT-465`)** → Đợt B (`KT-466` → `KT-467` → `KT-468`) → Giai đoạn 5 (`KT-454..KT-461`) với tốc độ cổng 4×!
MÁY (sim)     : `size_of::<Machine<StaticStore, TestObserver>>()` = **181.424 B** (`PARTS=32`, `scalars=311`, `padding=1`, dư **3.408 B** dưới trần KT-312 `184.832 B` / pin D2-84 `196.608 B`); `Machine<UntypedStore, NoopObserver>` = **635.088 B** ≤ `655.360 B` (`GENERAL_MAX_MAPPINGS=256`, `GENERAL_MAX_UNTYPEDS=16`, `HartSched` `1025` ô).
CHẠY NẶNG     : **Đã chứng nhận tại `39b88b00` (`D2-317`)** + **T2 `86/86 PASS` `@b704ddc0`**. **Lượt nặng kế tiếp**: Mức D khép `KT-449`/`KT-451` (Cao điểm 2 Thứ 2), sau đó Mức D `--no-cache` đo A/B tốc độ mới tại `KT-468`.
=== HẾT KHỐI HIỆN TẠI — mọi mục dưới đây là LỊCH SỬ ===
```
