# STATE — ViFastOs v2

Người ghi: **Agent 2** dòng OS. Cập nhật **sau mỗi bước** (để nén ngữ cảnh bất cứ lúc nào).
Khởi tạo: 2026-11-12 bởi người điều phối (vòng vá sau review). Cập nhật lần đầu: 2026-11-12 bởi Agent 2.
**Lịch sử KT-01..KT-329** (vòng 1 → vòng 25) đã tách sang [`archive/STATE-chu-ky-1.md`](archive/STATE-chu-ky-1.md) — **đọc-only**, giữ nguyên văn.

Khối dưới là **nguồn trạng thái hiện tại duy nhất**: lead và sub-agent đọc/ghi **trong** khối.
Cập nhật bằng cách thay nội dung giữa hai dòng mốc; **không** đổi định dạng hai dòng mốc.

```
=== KHỐI TRẠNG THÁI HIỆN TẠI (duy nhất) — cập nhật 2026-12-11 02:25 JST / 17:25 UTC (Agent 0 D2-345: batch 3 PASS — KT-690/696; KT-695 BLOCKED vì G6 đỏ thật; T2 91/91 @3bd25f44; mở batch 4 KT-688/KT-689) ===
> **Quy ước giờ (Lead, 2026-12-01)**: mọi mốc trong `STATE.md`/`BLOCKED.md`/`JOURNAL/**` của Lead dùng **JST (UTC+9)**.
> `QUEUE.md`/`DECISIONS.md` của Agent 0 vẫn ghi **UTC**; đối chiếu **JST = UTC + 9**. Log máy giữ **UTC**.
HEAD          : **`3bd25f44`** — **T2 PASS 91/91 bước, wall 1433,1 s, RC=0** (`@3bd25f44`, log `/tmp/t2-run7.log`); QUEUE **505** (503 DONE, 1 BLOCKED `KT-695`, 1 READY `KT-697`).
PUSH          : `origin/main` đồng bộ sau commit sổ này.
KẾ HOẠCH      : Batch 3 xong: **`KT-690`** (scope-matrix máy-đọc, bước 97), **`KT-696`**=K6R-04 (persist bảy pha, chưa nối T2).
                **`KT-695`**=K6R-05 **BLOCKED**: quét thật 23 marker trên ảnh riscv64 **ĐỎ 9/23** (ELF U-mode nhúng + chẩn đoán kernel),
                **không** nới định nghĩa; **`KT-697`** (APPROVED) mở để tách mã kiểm thử/ELF chẩn đoán khỏi ảnh.
                Batch 4: **`KT-688`** (baseline parity có máy kiểm), **`KT-689`** (máy kiểm danh tính `# build:`/P20) → T2.
                Sau đó: **Mức D-Core** trên cây chốt + **soak 4 profile** (nếu kịp), rồi bàn giao trước **09:50 JST**.
CỔNG          : **T2 PASS 91/91 `@3bd25f44`**; **Mức D-Core PASS 3/3 `@b1d23b55`** (L1-full 1419 s + Miri 1794 s + mutants 3417 s,
                41/41 KILLED) — **chưa phủ** mã `KT-685/691` (fingerprint đổi), sẽ chạy lại trên cây chốt.
                `ktest 9/9` boot sạch, `product-riscv64` 76/76, `ktest-iommu` 4/4, `run-aarch64` 40/40, `run-x86_64` 47/47.
KIẾN TRÚC     : (1) **5 tầng + Lõi Kép + bố cục phẳng**; `StaticStore` **181.424 B** (dư **3.408 B**), `UntypedStore` **703.944 B**,
                headroom **126.976 B = 124 KiB**; `v2/` = 0 tệp, 0 GitHub Actions. (2) `D2-342` ma trận kiểm theo phạm vi.
                (3) `D2-343` đính chính phong bì/dep/`-A`. (4) `D2-344` batch 2 (clippy đủ, MMIO64 hết panic, K6 bảng bằng chứng).
                (5) `D2-345` batch 3: scope-matrix máy-đọc, persist bảy pha, **G6 KHÔNG** vì ảnh chứa harness thật.
TASK          : **505 task** — **DONE (503 task)** / **1 BLOCKED** / **1 READY** / **0 REVIEW**.
ĐANG CHẠY    : không slot dev (batch 4 mở sau commit sổ); máy đo nhả khoá sau T2.
MÁY (sim)     : `Machine<StaticStore, TestObserver>` **181.424 B**; `Machine<UntypedStore>` **703.944 B** ≤ **768 KiB**;
                `vifast-core` **310 test** PASS.
CHẠY NẶNG     : đã có Mức D-Core `@b1d23b55`; **cần chạy lại** trên cây chốt (mã kernel đổi từ KT-691), rồi **soak 4 profile**
                cho ảnh mới; không chạy lại cùng fingerprint chỉ để tăng số lần PASS.
=== HẾT KHỐI HIỆN TẠI — mọi mục dưới đây là LỊCH SỬ ===
```
