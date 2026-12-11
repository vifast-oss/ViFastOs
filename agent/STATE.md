# STATE — ViFastOs v2

Người ghi: **Agent 2** dòng OS. Cập nhật **sau mỗi bước** (để nén ngữ cảnh bất cứ lúc nào).
Khởi tạo: 2026-11-12 bởi người điều phối (vòng vá sau review). Cập nhật lần đầu: 2026-11-12 bởi Agent 2.
**Lịch sử KT-01..KT-329** (vòng 1 → vòng 25) đã tách sang [`archive/STATE-chu-ky-1.md`](archive/STATE-chu-ky-1.md) — **đọc-only**, giữ nguyên văn.

Khối dưới là **nguồn trạng thái hiện tại duy nhất**: lead và sub-agent đọc/ghi **trong** khối.
Cập nhật bằng cách thay nội dung giữa hai dòng mốc; **không** đổi định dạng hai dòng mốc.

```
=== KHỐI TRẠNG THÁI HIỆN TẠI (duy nhất) — cập nhật 2026-12-11 23:40 JST / 14:40 UTC (Agent 0 D2-354: BÀN GIAO — T2 #16 PASS 94/94 @ff32c562, nightly #2 PASS 10/10 @0c7d2e0c; K6 18 ĐẠT/2 MP/1 KHÔNG/1 N/A; 519/519 DONE) ===
> **Quy ước giờ (Lead, 2026-12-01)**: mọi mốc trong `STATE.md`/`BLOCKED.md`/`JOURNAL/**` của Lead dùng **JST (UTC+9)**.
> `QUEUE.md`/`DECISIONS.md` của Agent 0 vẫn ghi **UTC**; đối chiếu **JST = UTC + 9**. Log máy giữ **UTC**.
HEAD          : **`9a49f501`** + commit sổ — **T2 #21 PASS 94/94** (wall **1376,6 s**, `/tmp/t2-run21.log`); QUEUE **528/528 DONE**.
PUSH          : `origin/main` đồng bộ sau commit sổ cuối.
BÀN GIAO      : `agent/JOURNAL/ban-giao-20261212.md` (bản 12/12) — sẽ thay bằng bản `ban-giao-20261214.md` trước 09:50 thứ Hai.
CHỈ ĐẠO MỚI  : **ưu tiên hoàn thiện QEMU** (đầy đủ cơ chế/thành phần, dùng được như thật) **trước khi** mở track driver máy thật
                (`D2-359` mục 5) — chương trình **Q-1..Q-6**; vẫn **hạn chế soak dài**.
KẾ HOẠCH KẾ   : **K7** — `KT-716` (seed đĩa cho `soak.sh --disk`), `KT-711b` (C6 pager nhiều client), `KT-713` (N3 ledger ảnh
                `product-pager`), `N1` phần cứng x86 (K5′); cuối cùng `nightly --core` (không soak) + T2 + bàn giao 09:50 thứ Hai.
CỔNG          : **T2 #16 PASS 94/94 `@ff32c562`** (wall **1381,5 s**; cây sạch 0 worktree) — cổng chốt.
                **`nightly --all` #2 PASS 10/10 `@0c7d2e0c`** (`inputs=b749dd93 dirty=0`; L1 1414 s, Miri 1790 s, mutants 3342 s,
                soak 163/386/804/814 s, product 16/13/17 s). `vifast check` PASS (342,2 s) sau `KT-711`.
                Kernel không đổi từ nightly #2; các wave sau chỉ sửa `test/`/`tools/`/`agent/`.
KIẾN TRÚC     : (1) **5 tầng + Lõi Kép + bố cục phẳng**; `StaticStore` **181.424 B** (dư **3.408 B**), `UntypedStore` **703.944 B**,
                headroom **126.976 B = 124 KiB**; `v2/` = 0 tệp, 0 GitHub Actions. (2) `D2-342` ma trận kiểm. (3) `D2-343` đính chính.
                (4) `D2-344` batch 2. (5) `D2-345` batch 3. (6) `D2-346` batch 4. (7) `D2-347` bàn giao cũ.
                (8) `D2-348` định nghĩa G6. (9) `D2-349` đóng KT-699 + nightly 10/10. (10) `D2-350` batch trưa.
                (11) `D2-351` vá P1/P2 checker G6. (12) `D2-352` batch tối 1. (13) `D2-353` wave 2/3. (14) `D2-354` chốt phiên.
K6            : **KHÔNG ĐẠT trên HEAD** — **18 ĐẠT / 2 MỘT PHẦN / 1 KHÔNG / 1 N/A**; còn `C6` (MỘT PHẦN — thiếu pager nhiều client,
                `KT-711b`), `N1` (MỘT PHẦN — phần cứng x86 K5′), `N3` (KHÔNG — `KT-713`/K7).
TASK          : **528 task** — **DONE (528 task)** / 0 BLOCKED / 0 READY / 0 REVIEW.
ĐANG CHẠY    : Q-1 kiểm kê cơ chế/thành phần QEMU (agent chỉ đọc) sau commit sổ; 0 worktree.
MÁY (sim)     : `Machine<StaticStore, TestObserver>` **181.424 B**; `Machine<UntypedStore>` **703.944 B** ≤ **768 KiB**; `vifast-core` **310 test** PASS.
CHẠY NẶNG     : nightly #2 `@0c7d2e0c` phủ kernel hiện tại (`inputs=b749dd93`); T2 #16 là cổng chốt. Không chạy lại cùng fingerprint.
=== HẾT KHỐI HIỆN TẠI — mọi mục dưới đây là LỊCH SỬ ===
```
