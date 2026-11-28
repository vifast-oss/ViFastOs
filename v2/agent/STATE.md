# STATE — ViFastOs v2

Người ghi: **Agent 2** dòng OS. Cập nhật **sau mỗi bước** (để nén ngữ cảnh bất cứ lúc nào).
Khởi tạo: 2026-11-12 bởi người điều phối (vòng vá sau review). Cập nhật lần đầu: 2026-11-12 bởi Agent 2.
**Lịch sử KT-01..KT-329** (vòng 1 → vòng 25) đã tách sang [`archive/STATE-chu-ky-1.md`](archive/STATE-chu-ky-1.md) — **đọc-only**, giữ nguyên văn.

Khối dưới là **nguồn trạng thái hiện tại duy nhất**: lead và sub-agent đọc/ghi **trong** khối.
Cập nhật bằng cách thay nội dung giữa hai dòng mốc; **không** đổi định dạng hai dòng mốc.

```
=== KHỐI TRẠNG THÁI HIỆN TẠI (duy nhất) — cập nhật 2026-11-29 08:15 JST / 2026-11-28 23:15 UTC (Lead: giữ cây xanh sau khi thử G1; dừng mở việc mới 00:50 UTC Thứ 2) ===
HEAD          : `a8ea4caf` (revert thử nghiệm G1) + commit bằng chứng này. **Cây mã trùng `09e69e4a`** —
                nơi **T2 PASS 83/83** (`# gate-steps registered=83 ran=83 skipped=0 failed=0`, 22:27:40–
                22:40:35 UTC, `# gate-wall 771850 ms`, `JOURNAL/t2-20261128/t2-gate-fast-g2-09e69e4a.log`);
                `measure-key` của lượt đó: `build-inputs=b15fc2f60a7d436b dirty=0`, trùng mọi thay đổi
                sau đó (chỉ docs + revert). Hai bước G2: 86 `check` selftest hardening (XANH), 87 T2
                `QEMU hardening -cpu max` (XANH 95188 ms).
PUSH          : `origin/main` = commit bằng chứng này (push ngay sau commit).
KẾ HOẠCH      : [`KE-HOACH-KIEN-TRUC.md`](../../KE-HOACH-KIEN-TRUC.md) (`D2-259`..`D2-264`). **Chờ Agent 0**
                (gói trong repo: `reports/GOI-DUYET-AGENT0-2026-11-28/README.md`): (1) tách `KT-417d` p2/2 →
                `KT-417e/f/g/h` (0 chạm `spec/`); (2) **tái neo 2 pin byte** (trần/pin không nới) — nếu không
                `KT-417f` bất khả thi; (3) `VmObjMeta`; (4) `BootCapLayout` + 17 `EP_*`; (5) DoD W9 + QUEUE.
CỔNG          : **T2 PASS 83/83 @`09e69e4a`** (mới nhất; cây mã hiện tại trùng). Trước: `f5f39f6d` 81/81;
                `cc405ead` 81/81; `5f48f92a` 81/81; `82502f7d` 81/81. Thử **G1** (bước 88 boot ảnh
                `product-all`) **bị revert**: `product-riscv64.sh` **TỪ CHỐI ĐO** khi cổng đang giữ khoá
                máy đo (runner không đọc `V2_MEASURE_LOCK_DELEGATED_BY` như soak) — lỗi nối cổng, không phải
                đỏ sản phẩm; cách đóng ghi trong `JOURNAL/g1-product-gate.md`. **Không** có T2 đỏ nào bị bỏ qua.
KIẾN TRÚC     : (1) 1 Cây Capability/MDB: `KT-417`+`KT-417b`+`KT-417d` p1/2 + F1/F2/F3; (2) Lõi Kép DONE;
                (3) User Space `KT-420` DONE, `KT-420b` chưa; (4) `KT-417c` **đóng tầng mã + bằng chứng chạy**
                (X1/X2/X3 v1+v2, `KT-424 #0` `Switched` từ `syscall` + syscall sau `Exit`); (5) W9 DoD phải
                viết lại; (6) `vifast-ktest` 3 arch DONE. **Audit**: `test` G2 **đã đóng**; G7/G8/G9 đã vá;
                G1 **đã thử, revert có lý do** (cần delegation khoá + `--selftest` validator); còn G5 (F3 pin
                tay), G10 (3/5 bất biến `syscall_fast`); `harness` F7/F8/F12 đã vá; `docs` QUEUE lệch 6 task +
                DoD W9 + `DECISIONS.md:28` — Agent 0.
TASK          : **389** — DONE 381 / PARTIAL 1 (`KT-417d`) / READY 0 / BLOCKED 7. Lead **không** sửa QUEUE.
ĐANG CHẠY    : (không). **Đã đóng trong phiên**: hotfix v2, hạ tầng F7/F8/F12, test-gap G7/G8/G9, `KT-424 #0`,
                khoá build ktest, G2; `mutants --all` **36/36 KILLED**; **Miri PASS 7524 s**; nặng đầy đủ
                (soak 600/600, L1-full 400k, hardening, product 3 arch). **G1**: đã thử nối, phát hiện chặn
                khoá máy đo ⇒ **revert** để giữ cây xanh, để lại nợ có cách đóng rõ.
                **Từ giờ tới `00:50 UTC` Thứ 2**: chỉ theo dõi, **không mở việc mới** (D2-256).
MÁY (sim)     : `size_of::<Machine<…>>()` = **172.424** B [V1:ĐO @`b97c33c1`] / trần **184.832** / pin
                **196.608**; chưa đo lại trên HEAD cuối (thay đổi chỉ harness/docs/test x86_64).
CHẠY NẶNG     : 28/11 trên `2d9135f3` + `cc405ead`: hardening-max PASS, product 3 arch PASS, soak-aarch64
                smoke 2/2 (rc=1 hợp đồng SMOKE), soak-x86_64 **600/600 lỗi=0**, `l1-tier full` **400k PASS** —
                `JOURNAL/heavy-20261128/`. `build-inputs` HEAD hiện tại = `b15fc2f60a7d436b` ⇒ **áp dụng được**
                (§6.3). Bằng chứng 27/11 trên `44e60e67` hết hiệu lực.
=== HẾT KHỐI HIỆN TẠI — mọi mục dưới đây là LỊCH SỬ ===
```
