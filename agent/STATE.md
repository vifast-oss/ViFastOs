# STATE — ViFastOs v2

Người ghi: **Agent 2** dòng OS. Cập nhật **sau mỗi bước** (để nén ngữ cảnh bất cứ lúc nào).
Khởi tạo: 2026-11-12 bởi người điều phối (vòng vá sau review). Cập nhật lần đầu: 2026-11-12 bởi Agent 2.
**Lịch sử KT-01..KT-329** (vòng 1 → vòng 25) đã tách sang [`archive/STATE-chu-ky-1.md`](archive/STATE-chu-ky-1.md) — **đọc-only**, giữ nguyên văn.

Khối dưới là **nguồn trạng thái hiện tại duy nhất**: lead và sub-agent đọc/ghi **trong** khối.
Cập nhật bằng cách thay nội dung giữa hai dòng mốc; **không** đổi định dạng hai dòng mốc.

```
=== KHỐI TRẠNG THÁI HIỆN TẠI (duy nhất) — cập nhật 2026-12-11 16:15 JST / 07:15 UTC (Agent 0 D2-352: KT-700/703 DONE, 512/512; K6 14 ĐẠT/6 MP/1 KHÔNG/1 N/A; T2 94/94 @a7d0f97a; nightly #2 đang chạy) ===
> **Quy ước giờ (Lead, 2026-12-01)**: mọi mốc trong `STATE.md`/`BLOCKED.md`/`JOURNAL/**` của Lead dùng **JST (UTC+9)**.
> `QUEUE.md`/`DECISIONS.md` của Agent 0 vẫn ghi **UTC**; đối chiếu **JST = UTC + 9**. Log máy giữ **UTC**.
HEAD          : **`234c0e78`** + commit sổ — **T2 PASS 94/94** (wall **1423,9 s**, log `/tmp/t2-run13.log`); QUEUE **512/512 DONE**.
PUSH          : `origin/main` đồng bộ sau commit sổ này.
KẾ HOẠCH      : **`KT-700`** (G2 đo đúng ảnh: 16/28 serial, 12 đỏ do runner thiếu `--disk`; G3 ca âm exit 3;
                baseline/checker 24 ca) + **`KT-703`** (C5: inode thô host + QEMU đọc 307200 B, fsck sạch ⇒ **ĐẠT**).
                **Đang chạy `nightly --all` #2** (16:15–18:45) trên fingerprint hiện tại. Sau đó (thấp điểm 19:00→):
                `KT-702` runner `--disk` + seed (kỳ vọng 28/28) · `KT-705` N2 sửa `t26.sh` · `KT-708` N1/N7 re-evidence ·
                `KT-709` bảng cuối + bàn giao **09:50 JST 12/12**.
CỔNG          : **T2 PASS 94/94 `@a7d0f97a`** (run13; lần đầu bị pre-flight chặn vì bằng chứng C5 làm bẩn cây — đã commit
                bằng chứng rồi chạy lại). **`nightly --all` #2 PASS 10/10 `@0c7d2e0c`** (`inputs=b749dd93 dirty=0`; L1 1414 s,
                Miri 1790 s, mutants 3342 s, soak 163/386/804/814 s, 3 ảnh sản phẩm 16/13/17 s; log 10 bước trong repo).
KIẾN TRÚC     : (1) **5 tầng + Lõi Kép + bố cục phẳng**; `StaticStore` **181.424 B** (dư **3.408 B**), `UntypedStore` **703.944 B**,
                headroom **126.976 B = 124 KiB**; `v2/` = 0 tệp, 0 GitHub Actions. (2) `D2-342` ma trận kiểm theo phạm vi.
                (3) `D2-343` đính chính. (4) `D2-344` batch 2. (5) `D2-345` batch 3. (6) `D2-346` batch 4.
                (7) `D2-347` bàn giao cũ. (8) `D2-348` định nghĩa G6. (9) `D2-349` đóng KT-699 + nightly 10/10.
                (10) `D2-350` batch trưa. (11) `D2-351` vá P1/P2 checker G6. (12) `D2-352` batch tối 1.
K6            : **KHÔNG ĐẠT trên HEAD** — **14 ĐẠT / 6 MỘT PHẦN / 1 KHÔNG / 1 N/A**; chưa ĐẠT: `G2` (16/28, thiếu `--disk`),
                `G3` (thiếu ca âm tắt shell/`no-fs`), `C6`, `N1`, `N2`, `N3` (KHÔNG), `N7`. Bảng: `agent/JOURNAL/K6-EVIDENCE-CURRENT.md`.
TASK          : **512 task** — **DONE (512 task)** / 0 BLOCKED / 0 READY / 0 REVIEW.
ĐANG CHẠY    : 0 sub-agent; máy đo nhả khoá; chuẩn bị mở 3 slot thấp điểm 19:00 (`KT-702`, `KT-705`, `KT-708`).
MÁY (sim)     : `Machine<StaticStore, TestObserver>` **181.424 B**; `Machine<UntypedStore>` **703.944 B** ≤ **768 KiB**; `vifast-core` **310 test** PASS.
CHẠY NẶNG     : nightly #2 **PASS 10/10** trên fingerprint `inputs=b749dd93` (kernel có `KT-694`); T2 run13 xanh cùng cây.
                Sau nightly #2: không chạy lại cùng fingerprint; các batch sau chỉ đổi `test/`/`tools/`/`agent/` nên không cần nightly mới.
=== HẾT KHỐI HIỆN TẠI — mọi mục dưới đây là LỊCH SỬ ===
```
