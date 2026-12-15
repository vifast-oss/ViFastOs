# STATE — ViFastOs v2

Người ghi: **Agent 2 / Lead**. Cập nhật sau mỗi bước.
Lịch sử trước đợt dọn lưu tại tag **`docs-archive-2026-12`**.

```
=== KHỐI TRẠNG THÁI HIỆN TẠI (duy nhất) — cập nhật 2026-12-14 (G1 ĐẠT + G5 đạt mức QEMU + G2/G3/G4 một phần) ===
HEAD          : `98068609` (sổ soak `KT-817`) — **T2 #89 PASS 103/103 `@47e64d1f`** (wall 918138 ms, `build-inputs=ae6aae5f8b590458`, `kernel-inputs=aa3c2dae5412fa8f`) + **nightly #20 PASS 3/3 `@47e64d1f`** (L1 563 s, Miri 779 s, đột biến 2928 s; `dirty=0`, `inputs=ae6aae5f8b590458`) + **soak 7/7 `@8be1286b`** (riscv64 1000/1000, aarch64 1000/1000, x86_64 600/600, x86_64-max 600/600 + 3 ảnh sản phẩm; `inputs=ae6aae5f8b590458`) — `G4` ĐẠT trên kernel mới; `check` PASS (167,8 s); **nợ #5 (IOMMU 5 ca) + #6 (UEFI 66 ca) đã đóng** (`KT-810`/`KT-811`); **M1 termsrv** (`user/termsrv` 8 ca host, `KT-814`); gateway host: policy chặn lệnh ghép phá huỷ + rò `guest_files` (`KT-807`), web Files/reconnect/run-version/confirm-queue + harness node (`KT-808`), WS header no read-ahead + hub prompt-gate trần 1,5 s + `/audit?since` (`KT-813`), renderer underflow + wrap biên (`KT-809`).
KẾ HOẠCH      : G0 DONE; **G1 ĐẠT**; **G2 một phần** (terminal hai chiều + `Files (guest)` từ `ls` thật);
                **G3 một phần** (2 tab đồng bộ + nối lại `last_seq` ⇒ **delta** nếu còn cửa sổ, **Snapshot** nếu đã trượt
                256 sự kiện — live `--g3`, `--g3b`);
                **G4 một phần** (rate limit 30/cửa sổ, phá huỷ hai pha `NeedsConfirmation → Local Confirm`, scope:
                remote bị `Forbidden` ở lease còn local ghi được — live `--g4`, `--g4b`, `--g4c`);
                **G5 ĐẠT mức QEMU** (SVG + PNG host bằng font 16×16; renderer **trong guest** xanh ở T2 #76 qua `gpu.sh` ca UI).
ĐIỂM VÀO      : `./bin/vifast ui` (demo) · `./bin/vifast ui live --fs --render /tmp/ui.svg` (QEMU thật) ·
                `agent/reports/BRIEFING-Agent0-G1G5.md` (một trang bàn giao) · `agent/NOW.md` ·
                `agent/JOURNAL/g1a-bridge.md` (§3a–§3r) · `agent/JOURNAL/t2-50-binary-console-bai-hoc.md` (bài học `0x00` làm `grep` coi log là binary)
CỔNG GẦN NHẤT : **T2 #89 PASS 103/103 `@47e64d1f`** (wall 918138 ms, `build-inputs=ae6aae5f8b590458`, `kernel-inputs=aa3c2dae5412fa8f`, `dirty=0`).
                **nightly #20 PASS 3/3 `@47e64d1f` cây SẠCH** (`dirty=0`, `inputs=ae6aae5f8b590458`): L1-full 563 s + Miri 779 s + đột biến 2928 s.
                **soak 7/7 `@8be1286b` cây SẠCH** (`inputs=ae6aae5f8b590458`): riscv64 1000/1000 169 s, aarch64 1000/1000 368 s,
                x86_64 600/600 499 s, x86_64-max 600/600 546 s, 3 ảnh sản phẩm 12/11/15 s — `G4` K6 ĐẠT trên kernel mới.
                Lượt #11 từng xanh nhưng `dirty=1` bị từ chối (`E_BUILD_DIRTY`) — bài học: **không sửa tệp khi cổng/nightly đang chạy**.
                T2 #53 đỏ 1/103 vì 87/88 cùng bind cổng `45678` (sửa bằng luật làn theo tài nguyên, `KT-743`).
G5            : ĐẠT mức **host + guest** — `render --out ui.svg|ui.png`: SVG (3 cột, clipPath) + **PNG** bằng font 16×16
                (`glyph16`: tiếng Việt đủ dấu + CJK; ASCII phóng 2× nên nét 8×8 cũ giữ nguyên); renderer **trong guest**
                (`gpusrv::render`) vẽ cùng cây và xanh trong cổng (PPM riêng `ui.ppm`, `ui_ppm.py`); `--from-log` phát lại log không cần QEMU.
KIẾN TRÚC     : 5 tầng + Lõi Kép (`StaticStore` + `UntypedStore`), 0 driver trong kernel, 3 arch + UEFI, `spawn` 0-ABI (`KT-731`),
K6            : 19 ĐẠT / 2 MỘT PHẦN (`N1`, `N3`) / 0 KHÔNG / 1 N/A — bảng `agent/JOURNAL/K6-EVIDENCE-CURRENT.md`.
TASK          : **54 DONE trong QUEUE** (54 task); `KT-739…KT-739x` DONE (G1→G5 mức host); `KT-740..744` quy trình (`KT-744`: `gate --only`); `KT-745..764` (`KT-747` health, `KT-751` web, `KT-752` DM-08, `KT-753` DM-11 host, `KT-754` renderer guest MVP, `KT-757` font 16×16 tiếng Việt+CJK, `KT-760` ca QEMU UI + trần trang, `KT-762/763` tách bảng); `KT-769..799` (đêm 14→15: vá lỗi thật, `DM-09`/`DM-12` đóng, `D2-372`, tối ưu cổng); `KT-800..805` (nợ 1–3 đóng + bằng chứng T2 #88/nightly #19/soak); `KT-807..817` (nợ #5/#6 đóng, gateway host, M1 termsrv, T2 #89/nightly #20/soak mới); `KT-740` READY (M2/M3 chờ DM-02), `KT-741/742` BLOCKED, `KT-732` BLOCKED; `DM-08` (thay hẳn) chờ A0.
ĐANG CHẠY    : UI + guest + virtio host đều xanh; sống trên QEMU thật: ps hex, `Files (guest)` open/rm, 2 tab, delta + Snapshot, rate limit,
                phá huỷ hai pha (và chặn lệnh ghép), scope remote/local. Đêm 2026-12-15→16 (tới 10:00 JST 16/12): đợt 1 xong — nợ #5/#6 đóng,
                gateway host vá, M1 `user/termsrv` (8 ca). Đợt 2 (thấp điểm): M2/M3 `KT-740` (DM-02), term-frame host, docs; việc nặng (cổng/nightly/QEMU) chạy tuần tự;
                `DM-08`/`DM-11` mở; renderer **thường trú** (`DM-02`/`DM-04`) là lát kế tiếp.
=== HẾT KHỐI HIỆN TẠI — mọi mục dưới đây là LỊCH SỬ ===
```
