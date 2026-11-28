# STATE — ViFastOs v2

Người ghi: **Agent 2** dòng OS. Cập nhật **sau mỗi bước** (để nén ngữ cảnh bất cứ lúc nào).
Khởi tạo: 2026-11-12 bởi người điều phối (vòng vá sau review). Cập nhật lần đầu: 2026-11-12 bởi Agent 2.
**Lịch sử KT-01..KT-329** (vòng 1 → vòng 25) đã tách sang [`archive/STATE-chu-ky-1.md`](archive/STATE-chu-ky-1.md) — **đọc-only**, giữ nguyên văn.

Khối dưới là **nguồn trạng thái hiện tại duy nhất**: lead và sub-agent đọc/ghi **trong** khối.
Cập nhật bằng cách thay nội dung giữa hai dòng mốc; **không** đổi định dạng hai dòng mốc.

```
=== KHỐI TRẠNG THÁI HIỆN TẠI (duy nhất) — cập nhật 2026-11-29 08:25 JST / 2026-11-28 23:25 UTC (Agent 0 D2-264: chốt W7b/W8a/W8b DONE, trả lời 5 câu chặn + tối ưu đường găng; mở Đợt W8c 3 slot) ===
HEAD          : `0aca2e6` (cây đo của T2 cuối: `09e69e4a`, giữ nguyên sau revert sạch thử nối bước 88 G1 `a8ea4caf` + `JOURNAL/g1-product-gate.md`) + commit `D2-264` của Agent 0. **T2 PASS 83/83**
                (`# gate-steps registered=83 ran=83 skipped=0 failed=0`, `# gate-wall 771850 ms`;
                22:27:40–22:40:35 UTC; log `JOURNAL/t2-20261128/t2-gate-fast-g2-09e69e4a.log`).
                Hai bước mới của **G2**: 86 `v2 check` = `hardening-max.sh --selftest` (25 ca, 0 QEMU,
                XANH 2450 ms) + 87 T2 = hai leg QEMU `-cpu max` (XANH 95188 ms).
                `# measure-key: commit=09e69e4a build-inputs=b15fc2f60a7d436b dirty=0 untracked=0
                toolchain=1.100.0 seeds=1000` — **trùng** `build-inputs` với `cc405ead`/`f5f39f6d`.
PUSH          : `origin/main` = đồng bộ ngay sau commit `D2-264`.
KẾ HOẠCH      : **DUY NHẤT [`KE-HOACH-KIEN-TRUC.md`](../../KE-HOACH-KIEN-TRUC.md)** (`D2-259`..`D2-264`,
                **53 task ≤ 3 h** trong dải `KT-400..KT-424`, 4 Chặng — **0 chờ duyệt**).
                Agent 0 đã **CHỐT DỨT ĐIỂM** trọn 5 câu gói duyệt + 4 tối ưu: (1) tách `KT-417d` p2/2 →
                `KT-417e/f/g/h` (11 h `[ƯL]`, 0 chạm `spec/`, thứ tự e→f→g→h); (2) **A3** `VmObjMeta` bảng riêng
                20 B × `MAX_OBJECTS` (cấm 96, giữ `Meta == 48 B`) + tái neo 2 pin byte ở `KT-417f` (`footprint.rs:335`
                → `≤ 184_832` kèm `VmTables ≤ 12_288`, giữ cứng trần `184.832`/`196.608`); (3) `BootCapLayout` v2
                (`boot_abi = 2`, 3 trường, 6 B, 1 profile) + PA (a) Ratchet Sunset `EP_NAMES ≤ 17` + tách `KT-420b`
                (`READY` ngay W8c Slot 3) / `KT-420c` (`Tcb.Exec` + `PageSource` thật + `MmioRegion`/`DmaBuf` an toàn);
                (4) sửa cặp nguyên tử `KT-419` (`Irq*` + MMIO `Frame.Map` `device` + Q5) → `KT-419b` (`IOSpace` +
                `Frame.{MapIo,UnmapIo}` đúng §4.12); (5) DoD W9 đo được PA B (`driver_files` 23→15→10→2→0 +
                `kernel_service_files = 2`, `stale=0` sau merge, `forbid(unsafe_code)` mọi driver U-mode,
                `EntropyPool` giữ seed HAL); (6) mở `KT-408f` (`READY` W8c Slot 2) đóng `G1`/`G10` + 7 mục `KT-417c`.
CỔNG          : **T2 PASS 83/83 @ `09e69e4a`** (mới nhất, 771,9 s). Trước: `f5f39f6d` PASS 81/81 (679,4 s);
                `cc405ead` PASS 81/81 (674,9 s); `5f48f92a` PASS 81/81 (662,6 s); `82502f7d` PASS 81/81.
KIẾN TRÚC     : (1) 1 Cây Capability/MDB: `KT-417`+`KT-417b`+`KT-417d` p1/2 DONE → `KT-417e` (`READY`) → `f/g/h`;
                (2) Lõi Kép DONE; (3) User Space `KT-420` DONE → `KT-420b` (`READY`) → `KT-420c`; (4) `KT-417c`
                **DONE ĐẦY ĐỦ** (0 BLOCKER, 3/3 MAJOR đóng thật tại `5f48f92a`+`cc405ead`, 7 mục doc/test sang `KT-408f`);
                (5) W9 DoD đã viết lại đo được (PA B: `driver_files=0`, `kernel_service_files=2`, `forbid(unsafe_code)`);
                (6) `vifast-ktest` 3 arch DONE. **Audit**: G2/G7/G8/G9 & F7/F8/F12 đã đóng; còn G1/G10 → `KT-408f`,
                G5 → `KT-420b`.
TASK          : **395 task** — **DONE (381 task)** / **3 READY** / **11 BLOCKED** (Đại tu: **39/53 DONE**, **0 chờ duyệt**).
                **`READY` ngay — Đợt `W8c` (3 slot song song, 0 % chồng tệp, 1 chủ `spec/abi.toml`, `D2-264`)**:
                `KT-417e` (P0 ĐƯỜNG GĂNG: `VmTables<MAP,FLUSH,UNT,NT>` A3 + `VmView` + `ArchVmOps` + vá M2, 0 chạm `spec/`),
                `KT-408f` (P1: đóng `G1` + `G10` + 7 mục doc/test `KT-417c` MINOR/NIT, 0 chạm `spec/`),
                `KT-420b` (P0: `BootCapLayout` v2 `boot_abi=2` 3 trường 6 B + PA (a) Ratchet Sunset `EP_*` + `G5` + `# build:` a64/x64).
                **`BLOCKED` thuần theo DAG (11)**: `KT-417f`, `KT-417g`, `KT-417h`, `KT-419`, `KT-419b`, `KT-420c`,
                `KT-421`, `KT-422`, `KT-423`, `KT-423b`, `KT-424`.
ĐANG CHẠY    : (không — Lead `git pull --ff-only` rồi mở ngay 3 slot Đợt `W8c` trong phần còn lại cuối tuần `0,5×`;
                **dừng mở task/sub-agent mới trước `00:50 UTC` Thứ 2** theo `D2-256`).
                Chuỗi kế tiếp: `W8c` (`KT-417e` ∥ `KT-408f` ∥ `KT-420b`) → `W8d` (`KT-417f`) → `W8e` (`KT-417g`)
                → `W8f` (`KT-417h`) → `W8g` (`KT-419`) → `W8h` (`KT-419b`) → `W8i` (`KT-420c`)
                → `W9` (`KT-421` ∥ `KT-422` ∥ `KT-423`) → `W9b` (`KT-423b`) → `W10` (`KT-424`).
MÁY (sim)     : `size_of::<Machine<StaticStore, TestObserver>>()` = **172.424** B (`Cap=32`, `caps[512]=16384`,
                `Meta=48`, `padding=1`, `MachineNoop=159160`, đo trực tiếp trên `4fc8c3c` bằng
                `cargo test --manifest-path v2/kernel/Cargo.toml -p vifast-core footprint -- --nocapture`) /
                trần KT-312 **184.832** / pin D2-84 **196.608** (giữ cứng).
CHẠY NẶNG     : 28/11 trên `2d9135f3`/`cc405ead`/`f5f39f6d`/`5d916bde`: hardening-max PASS, product 3 arch PASS
                (11/10/11), soak-aarch64 smoke 2/2 (rc=1 hợp đồng SMOKE), soak-x86_64 **600/600 lỗi=0**,
                `l1-tier full` **400k PASS** (1395 s), `mutants --all` **36/36 KILLED** (5073 s), **Miri PASS** (7524 s).
                `build-inputs` của `09e69e4a` **trùng** `cc405ead` (`b15fc2f60a7d436b`) ⇒ bằng chứng nặng **áp dụng được** (§6.3).
=== HẾT KHỐI HIỆN TẠI — mọi mục dưới đây là LỊCH SỬ ===
```
