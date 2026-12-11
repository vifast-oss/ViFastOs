# STATE — ViFastOs v2

Người ghi: **Agent 2** dòng OS. Cập nhật **sau mỗi bước** (để nén ngữ cảnh bất cứ lúc nào).
Khởi tạo: 2026-11-12 bởi người điều phối (vòng vá sau review). Cập nhật lần đầu: 2026-11-12 bởi Agent 2.
**Lịch sử KT-01..KT-329** (vòng 1 → vòng 25) đã tách sang [`archive/STATE-chu-ky-1.md`](archive/STATE-chu-ky-1.md) — **đọc-only**, giữ nguyên văn.

Khối dưới là **nguồn trạng thái hiện tại duy nhất**: lead và sub-agent đọc/ghi **trong** khối.
Cập nhật bằng cách thay nội dung giữa hai dòng mốc; **không** đổi định dạng hai dòng mốc.

```
=== KHỐI TRẠNG THÁI HIỆN TẠI (duy nhất) — cập nhật 2026-12-11 22:45 JST / 13:45 UTC (Agent 0 D2-353: wave 2/3 xong — G2 28/28, G3 no-shell, N2/N7 ĐẠT; K6 18 ĐẠT/2 MP/1 KHÔNG/1 N/A; T2 #16 chạy lại trên cây 0 worktree) ===
> **Quy ước giờ (Lead, 2026-12-01)**: mọi mốc trong `STATE.md`/`BLOCKED.md`/`JOURNAL/**` của Lead dùng **JST (UTC+9)**.
> `QUEUE.md`/`DECISIONS.md` của Agent 0 vẫn ghi **UTC**; đối chiếu **JST = UTC + 9**. Log máy giữ **UTC**.
HEAD          : **`ff32c562`** + commit sổ — **T2 #16 PASS 94/94** (wall **1381,5 s**, log `/tmp/t2-run16.log`), cây **0 worktree**; QUEUE **517/517 DONE**.
PUSH          : `origin/main` đồng bộ sau commit sổ này.
KẾ HOẠCH      : Wave 2/3 đêm xong: **`KT-702`** (parity **28/28** có đĩa seed 96 block) · **`KT-706`** (ca âm **no-shell** exit 5) ·
                **`KT-705`** (N2 **50/50** boot) · **`KT-708`** (N1 mô hình 4 ca + 2 đột biến; **N7 ĐẠT**) · **`KT-710`**
                (`T-INFRA` smp2: AP chèn tiền tố làm hỏng neo `^`; sửa `tlb_line` + `--check-log`, live 34/34).
                **T2 #16** trên cây sạch 0 worktree (run14 đỏ smp2 do neo — đã sửa; run15 đỏ git-guard R5 vì 3 worktree
                — `T-INFRA`, đã release). Sau T2: `KT-709` bảng cuối + bàn giao **09:50 JST 12/12**; `N3` để K7.
CỔNG          : **T2 #16 PASS 94/94 `@ff32c562`** (wall **1381,5 s**; cây sạch 0 worktree) — cổng chốt của batch wave 2/3.
                **`nightly --all` #2 PASS 10/10 `@0c7d2e0c`** (`inputs=b749dd93 dirty=0`; L1 1414 s, Miri 1790 s, mutants 3342 s,
                soak 163/386/804/814 s, product 16/13/17 s) — mã kernel **không đổi** từ đó. Run14 đỏ `product-smp` (neo — `KT-710`),
                run15 đỏ `git-guard R5` (`T-INFRA` do 3 worktree) — cả hai đã phân loại + sửa/loại trừ; run16 xanh.
KIẾN TRÚC     : (1) **5 tầng + Lõi Kép + bố cục phẳng**; `StaticStore` **181.424 B** (dư **3.408 B**), `UntypedStore` **703.944 B**,
                headroom **126.976 B = 124 KiB**; `v2/` = 0 tệp, 0 GitHub Actions. (2) `D2-342` ma trận kiểm. (3) `D2-343` đính chính.
                (4) `D2-344` batch 2. (5) `D2-345` batch 3. (6) `D2-346` batch 4. (7) `D2-347` bàn giao cũ.
                (8) `D2-348` định nghĩa G6. (9) `D2-349` đóng KT-699 + nightly 10/10. (10) `D2-350` batch trưa.
                (11) `D2-351` vá P1/P2 checker G6. (12) `D2-352` batch tối 1. (13) `D2-353` wave 2/3.
K6            : **KHÔNG ĐẠT trên HEAD** — **18 ĐẠT / 2 MỘT PHẦN / 1 KHÔNG / 1 N/A**; chưa ĐẠT: `C6` (MỘT PHẦN), `N1` (MỘT PHẦN,
                phần cứng x86 thuộc K5′), `N3` (KHÔNG, K7 — checker "giao đúng một lần" bị bỏ cùng suite pager).
TASK          : **517 task** — **DONE (517 task)** / 0 BLOCKED / 0 READY / 0 REVIEW.
ĐANG CHẠY    : mở 2 agent thấp điểm (`KT-711` C6 re-evidence, `KT-712` N3 khả thi) sau commit sổ; 0 worktree hiện tại.
MÁY (sim)     : `Machine<StaticStore, TestObserver>` **181.424 B**; `Machine<UntypedStore>` **703.944 B** ≤ **768 KiB**; `vifast-core` **310 test** PASS.
CHẠY NẶNG     : nightly #2 `@0c7d2e0c` đã phủ kernel hiện tại (`inputs=b749dd93`); các wave sau chỉ đổi `test/`/`tools/`/`agent/`.
                Không chạy lại nightly cùng fingerprint; T2 #16 là cổng chốt trên cây sạch.
=== HẾT KHỐI HIỆN TẠI — mọi mục dưới đây là LỊCH SỬ ===
```
