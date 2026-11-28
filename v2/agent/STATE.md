# STATE — ViFastOs v2

Người ghi: **Agent 2** dòng OS. Cập nhật **sau mỗi bước** (để nén ngữ cảnh bất cứ lúc nào).
Khởi tạo: 2026-11-12 bởi người điều phối (vòng vá sau review). Cập nhật lần đầu: 2026-11-12 bởi Agent 2.
**Lịch sử KT-01..KT-329** (vòng 1 → vòng 25) đã tách sang [`archive/STATE-chu-ky-1.md`](archive/STATE-chu-ky-1.md) — **đọc-only**, giữ nguyên văn.

Khối dưới là **nguồn trạng thái hiện tại duy nhất**: lead và sub-agent đọc/ghi **trong** khối.
Cập nhật bằng cách thay nội dung giữa hai dòng mốc; **không** đổi định dạng hai dòng mốc.

```
=== KHỐI TRẠNG THÁI HIỆN TẠI (duy nhất) — cập nhật 2026-11-29 07:45 JST / 2026-11-28 22:45 UTC (Lead: T2 PASS 83/83 @`09e69e4a`; G2 xong) ===
HEAD          : `09e69e4a` (cây đo của T2 cuối) + commit bằng chứng này. **T2 PASS 83/83**
                (`# gate-steps registered=83 ran=83 skipped=0 failed=0`, `# gate-wall 771850 ms`;
                22:27:40–22:40:35 UTC; log `JOURNAL/t2-20261128/t2-gate-fast-g2-09e69e4a.log`).
                Hai bước mới của **G2**: 86 `v2 check` = `hardening-max.sh --selftest` (25 ca, 0 QEMU,
                XANH 2450 ms) + 87 T2 = hai leg QEMU `-cpu max` (XANH 95188 ms).
                `# measure-key: commit=09e69e4a build-inputs=b15fc2f60a7d436b dirty=0 untracked=0
                toolchain=1.100.0 seeds=1000` — **trùng** `build-inputs` với `cc405ead`/`f5f39f6d`.
PUSH          : `origin/main` = commit bằng chứng này (push ngay sau T2 xanh).
KẾ HOẠCH      : [`KE-HOACH-KIEN-TRUC.md`](../../KE-HOACH-KIEN-TRUC.md) (`D2-259`..`D2-264`). **Chờ Agent 0**
                (gói trong repo: `reports/GOI-DUYET-AGENT0-2026-11-28/README.md`): (1) tách `KT-417d` p2/2 →
                `KT-417e/f/g/h` (11 h `[ƯL]`, 0 chạm `spec/`, thứ tự e→f→g→h); (2) **tái neo 2 pin byte**
                (bảng VM tối thiểu +2.284 B vượt pin `172.544`; trần `184.832`/pin `196.608` **không nới**) —
                nếu không, `KT-417f` bất khả thi; (3) `VmObjMeta` bảng riêng 20 B×256 (A3); (4) `BootCapLayout`
                v2 3 trường + 17 `EP_*` (a); (5) DoD W9 đo được. `KT-419`/`KT-419b` chờ `KT-417d` DONE.
CỔNG          : **T2 PASS 83/83 @`09e69e4a`** (mới nhất, 771,9 s). Trước: `f5f39f6d` PASS 81/81 (679,4 s);
                `cc405ead` PASS 81/81 (674,9 s); `5f48f92a` PASS 81/81 (662,6 s); `82502f7d` PASS 81/81.
                Lượt T2 cho G2 có **2 lần không đo được** (ghi trong `JOURNAL/g2-hardening-gate.md`):
                pre-flight từ chối vì cây bẩn tracked; và luật số KT-80 bắt báo cáo tài liệu vi phạm
                (`E1_NUMBER_OUTSIDE`) — đã xoá báo cáo, lượt đo thật PASS. Không phải retry lấy xanh:
                mỗi lượt cây/tài liệu đã đổi và lỗi được ghi lại.
KIẾN TRÚC     : (1) 1 Cây Capability/MDB: `KT-417`+`KT-417b`+`KT-417d` p1/2 + F1/F2/F3; (2) Lõi Kép DONE;
                (3) User Space `KT-420` DONE, `KT-420b` chưa; (4) `KT-417c` **đóng tầng mã + bằng chứng chạy**
                (X1/X2/X3 v1+v2, `KT-424 #0` `Switched` từ `syscall` + syscall sau `Exit`); (5) W9 DoD phải
                viết lại: `driver_files` 23 mục; `Frame.{MapIo,UnmapIo}`/`Irq*`/`IOSpace` còn `unsupported`;
                (6) `vifast-ktest` 3 arch DONE. **Audit**: `test` G2 (**mới đóng**), G7/G8/G9 đã vá; còn
                G1 (4 runner sản phẩm mồ côi), G5 (F3 pin tay), G10 (3/5 bất biến syscall_fast); `harness`
                F7/F8/F12 đã vá; `docs` QUEUE lệch 6 task + DoD W9 + `DECISIONS.md:28` — Agent 0.
TASK          : **389** — DONE 381 / PARTIAL 1 (`KT-417d`, 3/5 → 1/2) / READY 0 / BLOCKED 7. Lead **không**
                sửa QUEUE (AGENTS §3).
ĐANG CHẠY    : (không). **Đã đóng trong phiên**: 5 nhánh (hotfix v2, hạ tầng F7/F8/F12, test-gap G7/G8/G9,
                `KT-424 #0`, khoá build ktest, G2) + `mutants --all` **36/36 KILLED** + **Miri PASS 7524 s** +
                chạy nặng đầy đủ (soak-x86_64 600/600, L1-full 400k, hardening-max, product 3 arch).
                **Kế tiếp**: (a) **dừng mở việc mới trước `00:50 UTC` Thứ 2** (D2-256) — chỉ theo dõi;
                (b) Agent 0 trả lời 5 câu; (c) nợ MINOR-6/8/10 + 4 NIT + G1/G5/G10 để lượt sau.
MÁY (sim)     : `size_of::<Machine<…>>()` = **172.424** B [V1:ĐO @`b97c33c1`] / trần **184.832** / pin
                **196.608**. Chưa đo lại trên HEAD cuối (thay đổi chỉ harness/docs/x86_64 ring-3 test).
CHẠY NẶNG     : 28/11 15:33–16:14 UTC trên `2d9135f3` + 16:40–16:58 UTC trên `cc405ead`: hardening-max PASS,
                product 3 arch PASS (11/10/11), soak-aarch64 smoke 2/2 (rc=1 hợp đồng SMOKE), soak-x86_64
                **600/600 lỗi=0**, `l1-tier full` **400k PASS** (1395 s) — `JOURNAL/heavy-20261128/`.
                `build-inputs` của `09e69e4a` **trùng** `cc405ead` (b15fc2f6) ⇒ bằng chứng nặng **áp dụng được**
                (§6.3). Bằng chứng 27/11 trên `44e60e67` hết hiệu lực.
=== HẾT KHỐI HIỆN TẠI — mọi mục dưới đây là LỊCH SỬ ===
```
