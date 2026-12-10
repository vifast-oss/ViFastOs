# STATE — ViFastOs v2

Người ghi: **Agent 2** dòng OS. Cập nhật **sau mỗi bước** (để nén ngữ cảnh bất cứ lúc nào).
Khởi tạo: 2026-11-12 bởi người điều phối (vòng vá sau review). Cập nhật lần đầu: 2026-11-12 bởi Agent 2.
**Lịch sử KT-01..KT-329** (vòng 1 → vòng 25) đã tách sang [`archive/STATE-chu-ky-1.md`](archive/STATE-chu-ky-1.md) — **đọc-only**, giữ nguyên văn.

Khối dưới là **nguồn trạng thái hiện tại duy nhất**: lead và sub-agent đọc/ghi **trong** khối.
Cập nhật bằng cách thay nội dung giữa hai dòng mốc; **không** đổi định dạng hai dòng mốc.

```
=== KHỐI TRẠNG THÁI HIỆN TẠI (duy nhất) — cập nhật 2026-12-10 15:10 JST / 06:10 UTC (Agent 0 D2-343: ĐÓNG SỔ `KT-680..KT-683` sau hợp nhất + 2 vá hồi quy thật; batch nợ `KT-684/687/692` xong; T2 PASS 89/89 trên cây `5eb4a84d`; mở nối tiếp `KT-685/688/689/690/691` + `K6R-02..05`) ===
> **Quy ước giờ (Lead, 2026-12-01)**: mọi mốc trong `STATE.md`/`BLOCKED.md`/`JOURNAL/**` của Lead dùng **JST (UTC+9)**.
> `QUEUE.md`/`DECISIONS.md` của Agent 0 vẫn ghi **UTC** (chủ sở hữu Agent 0) — đối chiếu **JST = UTC + 9**.
> Log máy (`.log`, `meta.txt`) và tên thư mục `nightly-YYYYMMDD-HHMMSS` giữ **UTC** nguyên bản (bằng chứng máy, không đổi).
> Khung `D2-256`: Cao điểm 1 **10:00–13:00**, khe thấp điểm trưa **13:00–15:00**, Cao điểm 2 **15:00–19:00**,
> thấp điểm chính **19:00–10:00 (+1)**, biên an toàn **09:50** & **14:50** JST.
HEAD          : **`b1d23b55`** — **T2 PASS 89/89 bước** (`@5eb4a84d`, wall 1271,8 s, log `/tmp/t2-run3.log`) + **Mức D-Core PASS 3/3** (`@b1d23b55`); QUEUE **498/498 `DONE`**.
PUSH          : đồng bộ `origin/main` sau commit sổ kế tiếp (xem `git log`/`git status`).
KẾ HOẠCH      : **ĐÃ ĐÓNG SỔ `KT-680..KT-683`** (4 nhánh `D2-340` + 2 vá hồi quy `54d1917e`/`b99e6fb1` + evidence `d739709c`).
                **Batch nợ đã xong**: `KT-684` (optional dep + lock 1 dòng + bỏ `-A`), `KT-687` (`GENERAL_ENVELOPE_BYTES` + test),
                `KT-692` = K6R-01 (log nightly vào repo + checker fail-closed + nối bước 95 `CHECK_STEPS_EXPECTED 53`).
                **Nối tiếp**: `KT-685` (ma trận clippy đủ 15 kbin + plat feature, sửa dead-code `iommu`) ·
                `KT-688` (cổng K6 parity 28/28 — hiện chỉ trong commit message, 0 cổng) · `KT-689` (artifact pin checker) ·
                `KT-690` (`D2-342` máy-đọc + `scope-matrix.sh`) · `KT-691` (siết `validate_mmio64_window` + `BarKind`) ·
                `K6R-02..05` (đo lại parity/persist/marker, `K6-EVIDENCE-CURRENT.md`).
CỔNG          : **T2 PASS 89/89 `@5eb4a84d`**; **Mức D-Core PASS 3/3 `@b1d23b55`** (L1-full 1419 s + Miri 1794 s + mutants 3417 s, 41/41 KILLED, `dirty=0`, log `target-task/nightly/…060519-b1d23b55/`);
                (check 53 bước + QEMU 3 arch + product-* + soak-gate);
                `ktest 1 1` **9/9** boot sạch; `product-riscv64` **76/76**; `ktest-iommu` **4/4**;
                `run-aarch64` **40/40**; `run-x86_64` **47/47**; K6 rules `ok=5 fail=0`.
KIẾN TRÚC     : (1) **5 tầng + Lõi Kép + Bố cục gốc phẳng**: `StaticStore` `181.424 B` (Mission) + `UntypedStore` (General),
                `v2/` = 0 tệp, **0 GitHub Actions**;
                (2) **`D2-342`** ban hành ma trận kiểm theo phạm vi (T0/T1/T2/Mức D-Core/đầy đủ) — ma trận **không** thay T2;
                (3) **`D2-343`** đính chính 3 điểm số: phong bì General **913.408 B/124 KiB** (không phải 978.944/126 KiB/188 KiB),
                danh sách dep thừa của KT-680 sai (thật: `vifast-abi`), `-A unused_crate_dependencies` là cờ rustc vô hiệu với lint Cargo.
TASK          : **498 task** — **DONE (498 task)** / **0 READY** / **0 BLOCKED**; **0 REVIEW**.
ĐANG CHẠY    : không còn slot dev; máy đo **nhả khoá** sau T2. Nếu mở batch kế tiếp: tối đa 4 worktree `tools/wt.sh` (slot 1..4),
                sub-agent chỉ T0/T1, Lead chạy T2.
MÁY (sim)     : `size_of::<Machine<StaticStore, TestObserver>>()` = **181.424 B** (`PARTS=32`, `scalars=311`, `padding=1`, dư **3.408 B** dưới trần KT-312 `184.832 B` / pin D2-84 `196.608 B`); `Machine<UntypedStore, NoopObserver>` = **703.944 B** (host, `KT-687`), trần mô hình **768 KiB**, headroom **126.976 B = 124 KiB**; `vifast-core` **310 test** PASS.
CHẠY NẶNG     : trong Cao điểm 2 hôm nay (`15:00–19:00 JST`, 2× giá): 1 lượt **Mức D-Core** (`./bin/vifast nightly --core` + T2
                `--no-cache`) trên cây `@5eb4a84d` để chứng nhận ứng viên kế tiếp (L1-full 400k + Miri + mutants); **không** chạy
                `--all`/soak lại cho cùng fingerprint (`AGENTS.md` §6.3). Sau `19:00 JST`: phát triển batch `KT-685/688/690/691`.
=== HẾT KHỐI HIỆN TẠI — mọi mục dưới đây là LỊCH SỬ ===
```
