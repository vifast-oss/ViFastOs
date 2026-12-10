# STATE — ViFastOs v2

Người ghi: **Agent 2** dòng OS. Cập nhật **sau mỗi bước** (để nén ngữ cảnh bất cứ lúc nào).
Khởi tạo: 2026-11-12 bởi người điều phối (vòng vá sau review). Cập nhật lần đầu: 2026-11-12 bởi Agent 2.
**Lịch sử KT-01..KT-329** (vòng 1 → vòng 25) đã tách sang [`archive/STATE-chu-ky-1.md`](archive/STATE-chu-ky-1.md) — **đọc-only**, giữ nguyên văn.

Khối dưới là **nguồn trạng thái hiện tại duy nhất**: lead và sub-agent đọc/ghi **trong** khối.
Cập nhật bằng cách thay nội dung giữa hai dòng mốc; **không** đổi định dạng hai dòng mốc.

```
=== KHỐI TRẠNG THÁI HIỆN TẠI (duy nhất) — cập nhật 2026-12-11 01:35 JST / 16:35 UTC (Agent 0 D2-344: batch 2 PASS — KT-685/691/693; T2 90/90 @97a4eb86; mở batch KT-690/K6R-05/KT-689) ===
> **Quy ước giờ (Lead, 2026-12-01)**: mọi mốc trong `STATE.md`/`BLOCKED.md`/`JOURNAL/**` của Lead dùng **JST (UTC+9)**.
> `QUEUE.md`/`DECISIONS.md` của Agent 0 vẫn ghi **UTC**; đối chiếu **JST = UTC + 9**. Log máy giữ **UTC**.
HEAD          : **`97a4eb86`** — **T2 PASS 90/90 bước, wall 1437,7 s, RC=0** (`@97a4eb86`, log `/tmp/t2-run5.log`); QUEUE **501/501 `DONE`**.
PUSH          : `origin/main` đồng bộ sau commit sổ này.
KẾ HOẠCH      : Batch 2 xong: **`KT-685`** (35 tổ hợp kbin + 13 plat, vá 55 warning), **`KT-691`** (siết MMIO64, hết panic),
                **`KT-693`**=K6R-03 (bảng bằng chứng K6 22 mã + checker, bước 96). Kế: **`KT-690`** (ma trận kiểm máy-đọc),
                **`K6R-05`** (23 marker riscv64), **`KT-689`** (artifact pin) → hợp nhất + T2; rồi **`K6R-04`** (persist bảy pha);
                `KT-694` (BarKind) để sau. Bàn giao trước **09:50 JST 2026-12-11**.
CỔNG          : **T2 PASS 90/90 `@97a4eb86`**; **Mức D-Core PASS 3/3 `@b1d23b55`** (L1-full 1419 s + Miri 1794 s +
                mutants 3417 s, 41/41 KILLED). `ktest 9/9` boot sạch, `product-riscv64` 76/76, `ktest-iommu` 4/4,
                `run-aarch64` 40/40, `run-x86_64` 47/47, K6 rules `ok=5 fail=0`.
KIẾN TRÚC     : (1) **5 tầng + Lõi Kép + Bố cục gốc phẳng**: `StaticStore` **181.424 B** (Mission) + `UntypedStore`;
                `v2/` = 0 tệp, **0 GitHub Actions**. (2) **`D2-342`** ma trận kiểm theo phạm vi. (3) **`D2-343`** đính chính
                phong bì General **913.408 B/124 KiB**, dep thừa thật `vifast-abi`, `-A` vô hiệu với lint Cargo.
                (4) **`D2-344`** batch 2: clippy phủ đủ, MMIO64 fail-closed có tên (hết panic), K6 **KHÔNG ĐẠT trên HEAD**
                có máy kiểm; bảng chi tiết ở `agent/JOURNAL/K6-EVIDENCE-CURRENT.md`.
TASK          : **501 task** — **DONE (501 task)** / **0 READY** / **0 BLOCKED** / **0 REVIEW**.
ĐANG CHẠY    : không slot dev nào (batch kế mở sau commit sổ); máy đo **nhả khoá** sau T2.
MÁY (sim)     : `Machine<StaticStore, TestObserver>` **181.424 B** (dư **3.408 B** dưới trần `KT-312`); `Machine<UntypedStore>`
                **703.944 B**, trần **768 KiB**, headroom **126.976 B = 124 KiB**; `vifast-core` **310 test** PASS.
CHẠY NẶNG     : đã chạy **Mức D-Core** trên `@b1d23b55`; lượt soak mới bị dừng theo yêu cầu người dùng (không tính bằng chứng).
                Trong thấp điểm còn lại: T2 các batch + (nếu kịp) **Mức D-Core** trên cây chốt trước 09:50 JST; không soak lại cùng fingerprint.
=== HẾT KHỐI HIỆN TẠI — mọi mục dưới đây là LỊCH SỬ ===
```
