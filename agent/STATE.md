# STATE — ViFastOs v2

Người ghi: **Agent 2** dòng OS. Cập nhật **sau mỗi bước** (để nén ngữ cảnh bất cứ lúc nào).
Khởi tạo: 2026-11-12 bởi người điều phối (vòng vá sau review). Cập nhật lần đầu: 2026-11-12 bởi Agent 2.
**Lịch sử KT-01..KT-329** (vòng 1 → vòng 25) đã tách sang [`archive/STATE-chu-ky-1.md`](archive/STATE-chu-ky-1.md) — **đọc-only**, giữ nguyên văn.

Khối dưới là **nguồn trạng thái hiện tại duy nhất**: lead và sub-agent đọc/ghi **trong** khối.
Cập nhật bằng cách thay nội dung giữa hai dòng mốc; **không** đổi định dạng hai dòng mốc.

```
=== KHỐI TRẠNG THÁI HIỆN TẠI (duy nhất) — cập nhật 2026-12-11 04:25 JST / 19:25 UTC (Agent 0 D2-346: batch 4 PASS — KT-688/689/698; T2 94/94 @06643bd2; persist bảy pha thành bước T2; chuẩn bị nightly --all + bàn giao) ===
> **Quy ước giờ (Lead, 2026-12-01)**: mọi mốc trong `STATE.md`/`BLOCKED.md`/`JOURNAL/**` của Lead dùng **JST (UTC+9)**.
> `QUEUE.md`/`DECISIONS.md` của Agent 0 vẫn ghi **UTC**; đối chiếu **JST = UTC + 9**. Log máy giữ **UTC**.
HEAD          : **`06643bd2`** — **T2 PASS 94/94 bước, wall 1364,2 s, RC=0** (`@06643bd2`, log `/tmp/t2-run10.log`); QUEUE **508** (506 DONE, 1 BLOCKED `KT-695`, 1 READY `KT-697`).
PUSH          : `origin/main` đồng bộ sau commit sổ này; push cuối sau bằng chứng nightly.
KẾ HOẠCH      : Batch 4 xong: **`KT-688`** (baseline parity có máy kiểm, bước 98), **`KT-689`** (danh tính `# build:`/P20, bước 99,
                `nightly-report` phát `# build:`), **`KT-698`** (persist bảy pha thành bước T2 id 100, T2 94 bước, +49 s).
                **Còn**: một lượt **`nightly --all`** trên `@06643bd2` (L1-full + Miri + mutants + soak 4 profile + ảnh sản phẩm),
                ghi log vào repo, cập nhật `STATE`/K6, push, **bàn giao trước 09:50 JST**. `KT-697` (G6) và `KT-695` (BLOCKED)
                để sau bàn giao; `G2` parity 4/28 vẫn là nợ có máy kiểm.
CỔNG          : **T2 PASS 94/94 `@06643bd2`** (check 57 + T2 extra 37; gồm persist bảy pha 63/63 TAP). **Mức D-Core PASS 3/3 `@b1d23b55`**
                (L1-full 1419 s + Miri 1794 s + mutants 3417 s) — **chưa phủ** mã `KT-685/691`, lượt `nightly --all` trên cây chốt sẽ thay.
                `ktest 9/9`, `product-riscv64` 76/76, `ktest-iommu` 4/4, `run-aarch64` 40/40, `run-x86_64` 47/47.
KIẾN TRÚC     : (1) **5 tầng + Lõi Kép + bố cục phẳng**; `StaticStore` **181.424 B** (dư **3.408 B**), `UntypedStore` **703.944 B**,
                headroom **126.976 B = 124 KiB**; `v2/` = 0 tệp, 0 GitHub Actions. (2) `D2-342` ma trận kiểm theo phạm vi (máy-đọc
                `bin/lib/scope-matrix.sh`, bước 97). (3) `D2-343` đính chính 3 điểm. (4) `D2-344` batch 2. (5) `D2-345` batch 3
                (G6 KHÔNG vì ảnh chứa harness thật; K6R-05 BLOCKED). (6) `D2-346` batch 4: parity/P20 có máy kiểm, C8 thành bước T2;
                phân loại `T-INFRA-1` cho selfbreak run9 (retry một lần theo D2-07, run10 xanh).
TASK          : **508 task** — **DONE (506 task)** / **1 BLOCKED** / **1 READY** / **0 REVIEW**.
ĐANG CHẠY    : chuẩn bị `nightly --all`; máy đo nhả khoá sau T2, không slot dev.
MÁY (sim)     : `Machine<StaticStore, TestObserver>` **181.424 B**; `Machine<UntypedStore>` **703.944 B** ≤ **768 KiB**; `vifast-core` **310 test** PASS.
CHẠY NẶNG     : **`nightly --all`** (10 bước) trên `@06643bd2` là bằng chứng cuối; sau đó không chạy lại cùng fingerprint.
=== HẾT KHỐI HIỆN TẠI — mọi mục dưới đây là LỊCH SỬ ===
```
