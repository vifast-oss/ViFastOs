# STATE — ViFastOs v2

Người ghi: **Agent 2** dòng OS. Cập nhật **sau mỗi bước** (để nén ngữ cảnh bất cứ lúc nào).
Khởi tạo: 2026-11-12 bởi người điều phối (vòng vá sau review). Cập nhật lần đầu: 2026-11-12 bởi Agent 2.
**Lịch sử KT-01..KT-329** (vòng 1 → vòng 25) đã tách sang [`archive/STATE-chu-ky-1.md`](archive/STATE-chu-ky-1.md) — **đọc-only**, giữ nguyên văn.

Khối dưới là **nguồn trạng thái hiện tại duy nhất**: lead và sub-agent đọc/ghi **trong** khối.
Cập nhật bằng cách thay nội dung giữa hai dòng mốc; **không** đổi định dạng hai dòng mốc.

```
=== KHỐI TRẠNG THÁI HIỆN TẠI (duy nhất) — cập nhật 2026-12-11 13:15 JST / 04:15 UTC (Agent 0 D2-349: KT-699 ĐÓNG — nightly --all PASS 10/10 @7684e93a; mở KT-697/KT-694 khe trưa) ===
> **Quy ước giờ (Lead, 2026-12-01)**: mọi mốc trong `STATE.md`/`BLOCKED.md`/`JOURNAL/**` của Lead dùng **JST (UTC+9)**.
> `QUEUE.md`/`DECISIONS.md` của Agent 0 vẫn ghi **UTC**; đối chiếu **JST = UTC + 9**. Log máy giữ **UTC**.
HEAD          : **`7684e93a`** + commit bằng chứng — **`nightly --all` PASS 10/10** (log repo) và **T2 PASS 94/94 `@06643bd2`**; QUEUE **509** (507 DONE, 1 BLOCKED `KT-695`, 1 READY `KT-697`).
PUSH          : `origin/main` đồng bộ sau commit sổ này.
KẾ HOẠCH      : **`KT-699` ĐÓNG** (race helper monitor: chạy helper trước `qg_start`; soak aarch64 1000/1000 + nightly 10/10).
                Khe trưa 13:00–15:00: **`KT-697`** (định nghĩa G6 theo ý định D2-08 + `tools/check-product-image.py` lớp harness,
                thay quét 4-marker ở `product-riscv64.sh`; không nới ngưỡng) + **`KT-694`** (`BarKind` cho `init_for_at`).
                Cao điểm 2 15:00–19:00: hợp nhất 2 nhánh + **T2**. Tối 19:00→10:00: nợ K6 còn lại (`KT-695` sau KT-697, `G2` parity,
                `N1/N2/N3/N7` nếu đủ thời gian) + T2 cuối; bàn giao trước **09:50 JST 2026-12-12**.
CỔNG          : **`nightly --all` PASS 10/10 `@7684e93a`**: L1-full 1421 s, Miri 1787 s, mutants 3406 s (41/41), soak
                riscv64 164 s + aarch64 395 s + x86_64 817 s + x86_64-max 816 s, ba ảnh sản phẩm 16/14/16 s; log 10 bước +
                manifest + summary có `# build:` đã commit. **T2 PASS 94/94 `@06643bd2`** (wall 1364,2 s).
KIẾN TRÚC     : (1) **5 tầng + Lõi Kép + bố cục phẳng**; `StaticStore` **181.424 B** (dư **3.408 B**), `UntypedStore` **703.944 B**,
                headroom **126.976 B = 124 KiB**; `v2/` = 0 tệp, 0 GitHub Actions. (2) `D2-342` ma trận kiểm theo phạm vi (máy-đọc).
                (3) `D2-343` đính chính 3 điểm. (4) `D2-344` batch 2. (5) `D2-345` batch 3 (G6 KHÔNG).
                (6) `D2-346` batch 4 (parity/P20 có máy kiểm, C8 thành bước T2). (7) `D2-347` bàn giao cũ.
                (8) **`D2-349`** đóng KT-699 (race monitor) + nightly 10/10; `G4` nâng ĐẠT; K6 **vẫn KHÔNG ĐẠT** (`G2` 4/28, `G6` KHÔNG, `C8` MỘT PHẦN).
TASK          : **509 task** — **DONE (507 task)** / **1 BLOCKED** / **1 READY** / **0 REVIEW**.
ĐANG CHẠY    : khe trưa — mở `KT-697` + `KT-694` (host-only) sau commit sổ; máy đo nhả khoá, không QEMU.
MÁY (sim)     : `Machine<StaticStore, TestObserver>` **181.424 B**; `Machine<UntypedStore>` **703.944 B** ≤ **768 KiB**; `vifast-core` **310 test** PASS.
CHẠY NẶNG     : nightly --all 10/10 đã có trên fingerprint kernel hiện tại (`inputs=8e8542e8…`); sau `KT-694` (mã kernel) phải T2 + cân nhắc
                Mức D-Core mới; **không** chạy lại cùng fingerprint chỉ để tăng số lần PASS.
=== HẾT KHỐI HIỆN TẠI — mọi mục dưới đây là LỊCH SỬ ===
```
