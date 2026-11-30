# STATE — ViFastOs v2

Người ghi: **Agent 2** dòng OS. Cập nhật **sau mỗi bước** (để nén ngữ cảnh bất cứ lúc nào).
Khởi tạo: 2026-11-12 bởi người điều phối (vòng vá sau review). Cập nhật lần đầu: 2026-11-12 bởi Agent 2.
**Lịch sử KT-01..KT-329** (vòng 1 → vòng 25) đã tách sang [`archive/STATE-chu-ky-1.md`](archive/STATE-chu-ky-1.md) — **đọc-only**, giữ nguyên văn.

Khối dưới là **nguồn trạng thái hiện tại duy nhất**: lead và sub-agent đọc/ghi **trong** khối.
Cập nhật bằng cách thay nội dung giữa hai dòng mốc; **không** đổi định dạng hai dòng mốc.

```
=== KHỐI TRẠNG THÁI HIỆN TẠI (duy nhất) — cập nhật 2026-11-30 07:35 JST / 22:35 UTC (Lead: W8c + 3 spike + nhánh hợp nhất sẵn sàng; chờ Agent 0) ===
HEAD          : `b2eb13bd` (`origin/main` — tài liệu/STATE; **cây mã** vẫn là `d04f3c9f` của T2).
                **T2 PASS 84/84** (`# gate-steps registered=84 ran=84 skipped=0 failed=0`,
                `# gate-wall 813556 ms`; 04:10:39–04:24:15 UTC) trên `d04f3c9f`.
                `# measure-key: commit=d04f3c9f build-inputs=e5bcd045 dirty=0 untracked=0 toolchain=1.100.0 seeds=1000`.
                W8c đã hợp nhất: `KT-417e` (`645727fb`), `KT-408f` (`565ea30b`), `KT-420b` (`66de54f4`+`47a4cc23`),
                Lead wiring (`b088c918`+`763d7f48`); 3 merge commit `45688ef2`/`b5b48043`/`b24b0673`/`364687e7`.
PUSH          : `origin/main` = commit bằng chứng W8c (push ngay sau commit).
KẾ HOẠCH      : **DUY NHẤT [`KE-HOACH-KIEN-TRUC.md`](../../KE-HOACH-KIEN-TRUC.md)** (`D2-259`..`D2-264`, 53 task
                ≤ 3 h, **0 chờ duyệt**). Đợt `W8c` **đã giao đủ 3 task** (Lead thực thi theo `D2-264`):
                `KT-417e` (động cơ VM bảng rời + `VmObjMeta` 20 B A3 + `ArchVmOps` + vá M2), `KT-408f`
                (đóng `G1` + `G10` + 7 mục `KT-417c`), `KT-420b` (`BootCapLayout` v2 6 B + Ratchet Sunset
                `EP_*` + `G5` + `# build:` a64/x64). Chờ Agent 0 lật `READY→DONE` + mở **`W8d` (`KT-417f`)**.
CỔNG          : **T2 PASS 84/84 @`d04f3c9f`** (mới nhất, 813,6 s) — thêm bước **88** `QEMU product-all
                riscv64` (XANH 34,9 s, log có `uỷ quyền qua V2_MEASURE_LOCK_DELEGATED_BY`) + `validator-fixtures`
                (4 runner `--red-selftest` 21/9/10/8). Trước: `09e69e4a` 83/83; `f5f39f6d` 81/81; `cc405ead` 81/81.
                T1 hợp nhất @`d04f3c9f`: `85/69/16/0` (692 s). Hai lỗi bắt trong hợp nhất đã vá: sàn L0
                (1096→1098, sàn 1097 giữ nguyên) + clippy `manual_range_contains` + race bộ đếm toàn cục ở
                `step_l0_kernel` (nay `--test-threads=1`, cùng lớp `4f6acb02`).
KIẾN TRÚC     : (1) 1 Cây Capability/MDB: `KT-417`+`KT-417b`+`KT-417d` p1/2 DONE → **`KT-417e` xong** → `f/g/h`;
                (2) Lõi Kép DONE; (3) User Space `KT-420` DONE → **`KT-420b` xong** → `KT-420c`; (4) `KT-417c`
                **DONE ĐẦY ĐỦ** (7 mục doc/test đã đóng ở `KT-408f`); (5) W9 DoD PA B đã chốt; (6) `vifast-ktest`
                3 arch DONE. **Audit**: **G1/G2/G5/G7/G8/G9/G10 + F7/F8/F12 đã đóng**; không còn nợ audit cổng.
TASK          : **395 task** — **DONE (381)** / **3 READY** (W8c vừa giao, chờ Agent 0 lật) / **11 BLOCKED** DAG.
                `BLOCKED` thuần DAG: `KT-417f/g/h`, `KT-419`, `KT-419b`, `KT-420c`, `KT-421..424`.
ĐANG CHẠY    : (không). **BÀN GIAO CUỐI — 00:50 UTC Thứ 2 (D2-256): DỪNG mở việc mới.**
                Trạng thái chốt: `origin/main` = `3a3b6b44`, cây sạch, 0 tiến trình, khoá đo trống.
                **Ba spike đã sẵn sàng + đã hợp nhất thử, chờ Agent 0 quyết**:
                · `spike/kt417f` @`c6fd9f0b` (`KT-417f`/W8d): pin 179.824; T1 PASS, T2 **84/84 failed=0**.
                · `spike/kt417g` @`5e8b4f1c` (`KT-417g`/W8e): hook `invoke(&mut S::Vm)`, `aobj::machine()` 105→89,
                  vá 2 cặp lồng; T1 + T2 PASS; cần Agent 0 chốt phạm vi (89 điểm thuộc `KT-417h`, BLOCKED §0f).
                · `spike/kt424-console3` @`9693e12c` (`KT-424`): log UART aarch64 nguyên tử + check TAP 6 đo `AT S1E1R`
                  + khối U-mode; T1/T2 PASS, soak-aarch64 **1000/1000** (hết defect 999/1000, BLOCKED §0e).
                · **`spike/integration` @`2f30e7b4`** = hợp nhất 3 nhánh, không xung đột: check rc=0, **T1 PASS**,
                  **T2 84/84 failed=0**, **L1-full 400k PASS**, **soak-aarch64 1000/1000**, **soak-x86_64 600/600**,
                  **mutants 36/36 KILLED** (`JOURNAL/integration-spikes-2026-11-29/`, BLOCKED §0g).
                ⇒ Nếu Agent 0 duyệt cả ba: merge `spike/integration` → **T2 trên main** là xong.
                Nợ còn lại: `soak-x86_64 -cpu max` TỪ CHỐI ĐO (nợ SMAP `KT-418d`); dòng UART > 256 B chia khối.
CHẠY NẶNG     : **29/11 trên cây W8c** (`build-inputs=e5bcd045`, T2 @`d04f3c9f`; nightly/nặng trên
                `53ad370f`/`cb776706` — chỉ khác commit tài liệu): L1-full **400k PASS** (1441 s), **Miri PASS**
                (7519 s), **mutants 36/36 KILLED** (5143 s), soak-riscv64 **1000/1000** (247 s), soak-aarch64
                **999/1000** (1 log interleave — defect có tên), soak-x86_64 **600/600 lỗi=0**, 3 ảnh sản phẩm
                PASS; `soak-x86_64 -cpu max` **TỪ CHỐI ĐO** (nợ `-cpu max`/SMAP đã biết). Chi tiết
                `JOURNAL/heavy-20261129/README.md`. Bằng chứng cũ (`09e69e4a`, `build-inputs=b15fc2f6`)
                **hết áp dụng** — đã thay bằng lượt này.
=== HẾT KHỐI HIỆN TẠI — mọi mục dưới đây là LỊCH SỬ ===
```
