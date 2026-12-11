# STATE — ViFastOs v2

Người ghi: **Agent 2** dòng OS. Cập nhật **sau mỗi bước** (để nén ngữ cảnh bất cứ lúc nào).
Khởi tạo: 2026-11-12 bởi người điều phối (vòng vá sau review). Cập nhật lần đầu: 2026-11-12 bởi Agent 2.
**Lịch sử KT-01..KT-329** (vòng 1 → vòng 25) đã tách sang [`archive/STATE-chu-ky-1.md`](archive/STATE-chu-ky-1.md) — **đọc-only**, giữ nguyên văn.

Khối dưới là **nguồn trạng thái hiện tại duy nhất**: lead và sub-agent đọc/ghi **trong** khối.
Cập nhật bằng cách thay nội dung giữa hai dòng mốc; **không** đổi định dạng hai dòng mốc.

```
=== KHỐI TRẠNG THÁI HIỆN TẠI (duy nhất) — cập nhật 2026-12-11 14:05 JST / 05:05 UTC (Agent 0 D2-350: batch trưa KT-697/694 PASS T2 94/94; G6+G4 ĐẠT; 510/510 DONE; vào kế hoạch đêm tới 09:50) ===
> **Quy ước giờ (Lead, 2026-12-01)**: mọi mốc trong `STATE.md`/`BLOCKED.md`/`JOURNAL/**` của Lead dùng **JST (UTC+9)**.
> `QUEUE.md`/`DECISIONS.md` của Agent 0 vẫn ghi **UTC**; đối chiếu **JST = UTC + 9**. Log máy giữ **UTC**.
HEAD          : **`3c576de8`** + commit sổ — **T2 PASS 94/94** (wall **1435,3 s**, log `/tmp/t2-run12.log`); QUEUE **510/510 DONE**, 0 READY/BLOCKED.
PUSH          : `origin/main` đồng bộ sau commit sổ này.
KẾ HOẠCH      : Batch trưa xong: **`KT-697`** (G6 theo `D2-348`: lớp CẤM=0 + báo cáo boot đúng một; product-riscv64 76/76,
                selftest 18/18, red 33/33) + **`KT-694`** (BarKind: `AssignAt`/`relocate_to_window64`, BAR64 cửa sổ runtime,
                fail-closed `assign64-nowindow`; test 27/27, plat-common 151/151). **`KT-695` đóng qua KT-697**.
                Đêm theo `/tmp/plan-to-morning.md`: 15:10–15:35 T2 #13 cho task trưa; **15:35–18:03 `nightly --all`** trên
                fingerprint mới sau KT-694; 19:00–21:55 wave 1 (`KT-702` G2+G3 parity ảnh sản phẩm, `KT-703` C5/C8,
                `KT-704` C4 truncate); 22:00 T2 #2; 22:25–01:20 wave 2; 01:25 T2 #3; 01:50–04:18 nightly #2 nếu inputs đổi;
                04:20–04:43 T2 #4 bàn giao; 06:20 sổ/lint/verify; 08:20 checklist; **09:50 chốt**.
CỔNG          : **T2 PASS 94/94 `@3c576de8`** (gồm G6 mới trong product-riscv64 + persist bảy pha); **`nightly --all` PASS 10/10
                `@7684e93a`** (L1 1421 s, Miri 1787 s, mutants 3406 s, soak 164/395/817/816 s, product 16/14/16 s; log repo).
                Kernel đổi bởi KT-694 (`inputs` mới) ⇒ **nightly #2 bắt buộc** trên fingerprint mới trước bàn giao.
KIẾN TRÚC     : (1) **5 tầng + Lõi Kép + bố cục phẳng**; `StaticStore` **181.424 B** (dư **3.408 B**), `UntypedStore` **703.944 B**,
                headroom **126.976 B = 124 KiB**; `v2/` = 0 tệp, 0 GitHub Actions. (2) `D2-342` ma trận kiểm theo phạm vi.
                (3) `D2-343` đính chính. (4) `D2-344` batch 2. (5) `D2-345` batch 3. (6) `D2-346` batch 4.
                (7) `D2-347` bàn giao cũ. (8) `D2-348` định nghĩa G6 (lớp ktest cấm + báo cáo boot sản phẩm).
                (9) `D2-349` đóng KT-699 + nightly 10/10. (10) `D2-350` batch trưa + kế hoạch đêm.
K6            : **KHÔNG ĐẠT trên HEAD** — `G1,G4,G5,G6,S1` ĐẠT; `G2` **KHÔNG** (parity 4/28); `G3` MỘT PHẦN; `C1..C7` đa số MỘT PHẦN;
                `C8` MỘT PHẦN; `N1/N2/N3/N7` mở (K7). Bảng: `agent/JOURNAL/K6-EVIDENCE-CURRENT.md` (checker bước 96).
TASK          : **510 task** — **DONE (510 task)** / 0 BLOCKED / 0 READY / 0 REVIEW.
ĐANG CHẠY    : 3 agent recon/audit/plan (chỉ đọc) đã xong plan; T2 nhả khoá; sẽ mở slot trưa sau commit sổ.
MÁY (sim)     : `Machine<StaticStore, TestObserver>` **181.424 B**; `Machine<UntypedStore>` **703.944 B** ≤ **768 KiB**; `vifast-core` **310 test** PASS.
CHẠY NẶNG     : nightly 10/10 `@7684e93a` **không còn hiệu lực đầy đủ** sau KT-694 (kernel đổi); chạy `nightly --all` mới trong
                Cao điểm 2 (15:35–18:03) trên fingerprint mới; không chạy lại cùng fingerprint chỉ để tăng số lần PASS.
=== HẾT KHỐI HIỆN TẠI — mọi mục dưới đây là LỊCH SỬ ===
```
