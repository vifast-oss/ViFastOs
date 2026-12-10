# STATE — ViFastOs v2

Người ghi: **Agent 2** dòng OS. Cập nhật **sau mỗi bước** (để nén ngữ cảnh bất cứ lúc nào).
Khởi tạo: 2026-11-12 bởi người điều phối (vòng vá sau review). Cập nhật lần đầu: 2026-11-12 bởi Agent 2.
**Lịch sử KT-01..KT-329** (vòng 1 → vòng 25) đã tách sang [`archive/STATE-chu-ky-1.md`](archive/STATE-chu-ky-1.md) — **đọc-only**, giữ nguyên văn.

Khối dưới là **nguồn trạng thái hiện tại duy nhất**: lead và sub-agent đọc/ghi **trong** khối.
Cập nhật bằng cách thay nội dung giữa hai dòng mốc; **không** đổi định dạng hai dòng mốc.

```
=== KHỐI TRẠNG THÁI HIỆN TẠI (duy nhất) — cập nhật 2026-12-11 06:30 JST / 21:30 UTC (Agent 0 D2-347: BÀN GIAO; T2 PASS 94/94 @06643bd2; nightly --all/--soak ĐỎ soak aarch64 tái hiện ⇒ KT-699; sổ 509) ===
> **Quy ước giờ (Lead, 2026-12-01)**: mọi mốc trong `STATE.md`/`BLOCKED.md`/`JOURNAL/**` của Lead dùng **JST (UTC+9)**.
> `QUEUE.md`/`DECISIONS.md` của Agent 0 vẫn ghi **UTC**; đối chiếu **JST = UTC + 9**. Log máy giữ **UTC**.
HEAD          : **`b7e6d0f9`** + commit sổ cuối — **ứng viên nghiệm thu: T2 PASS 94/94 `@06643bd2`**, wall **1364,2 s**, RC=0
                (log `/tmp/t2-run10.log`); QUEUE **509** (506 DONE, 1 BLOCKED `KT-695`, 2 READY `KT-697`/`KT-699`).
PUSH          : `origin/main` đồng bộ sau commit sổ này (bàn giao).
KẾ HOẠCH      : **BÀN GIAO** — đọc `agent/JOURNAL/ban-giao-20261211.md`. Đã xong 4 batch: `KT-680..683` (2 vá hồi quy),
                `KT-684/687/692`, `KT-685/691/693`, `KT-690/696/695(BLOCKED)`, `KT-688/689/698`.
                **Nợ mở**: `KT-699` (soak aarch64 probe `rc=126`, READY/APPROVED), `KT-697` (G6, READY/APPROVED),
                `KT-695` (BLOCKED chờ KT-697), `KT-694` (BarKind), `G2` parity 4/28, `N1/N2/N3/N7` (K7).
CỔNG          : **T2 PASS 94/94 `@06643bd2`** (check 57 + extra 37; persist bảy pha 63/63 TAP).
                **Nightly CHƯA ĐẠT**: `--all` @44900a2d cắt 5/10 (L1 1416 s PASS, Miri 1789 s PASS, mutants 3394 s PASS,
                soak riscv64 166 s PASS; **soak aarch64 FAIL rc=3 probe rc=126**); `--soak` @b7e6d0f9 cắt 2/7,
                aarch64 **tái hiện** cùng chữ ký ⇒ **KT-699**, không tuyên bố nightly đạt.
                Mức D-Core cũ `@b1d23b55` 3/3 PASS (L1-full 1419 s + Miri 1794 s + mutants 3417 s) — **không phủ** mã sau đó.
KIẾN TRÚC     : (1) **5 tầng + Lõi Kép + bố cục phẳng**; `StaticStore` **181.424 B** (dư **3.408 B**), `UntypedStore` **703.944 B**,
                headroom **126.976 B = 124 KiB**; `v2/` = 0 tệp, 0 GitHub Actions. (2) `D2-342` ma trận kiểm theo phạm vi (máy-đọc).
                (3) `D2-343` đính chính 3 điểm. (4) `D2-344` batch 2. (5) `D2-345` batch 3 (G6 KHÔNG).
                (6) `D2-346` batch 4 (parity/P20 có máy kiểm, C8 thành bước T2; T-INFRA-1 selfbreak run9).
                (7) `D2-347` bàn giao (nightly đỏ soak aarch64 tái hiện ⇒ KT-699).
TASK          : **509 task** — **DONE (506 task)** / **1 BLOCKED** / **2 READY** / **0 REVIEW**.
ĐANG CHẠY    : **không** — máy đo nhả khoá, không QEMU/cargo nền, cây sạch sau commit sổ.
MÁY (sim)     : `Machine<StaticStore, TestObserver>` **181.424 B**; `Machine<UntypedStore>` **703.944 B** ≤ **768 KiB**; `vifast-core` **310 test** PASS.
CHẠY NẶNG     : đã chạy T2 4 lượt + nightly --all/--soak trên cây chốt; **không** chạy lại cùng fingerprint chỉ để xanh.
=== HẾT KHỐI HIỆN TẠI — mọi mục dưới đây là LỊCH SỬ ===
```
