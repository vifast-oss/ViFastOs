# STATE — ViFastOs v2

Người ghi: **Agent 2 / Lead**. Cập nhật sau mỗi bước.
Lịch sử trước đợt dọn lưu tại tag **`docs-archive-2026-12`**.

```
=== KHỐI TRẠNG THÁI HIỆN TẠI (duy nhất) — cập nhật 2026-12-14 (G1 ĐẠT + G5 đạt mức QEMU + G2/G3/G4 một phần) ===
HEAD          : `3e767809` (sổ soak `KT-805`) — **T2 #88 PASS 103/103 `@2a543cba`** (wall 919507 ms, `kernel-inputs=6262bff5111014f7`) + **nightly #19 PASS 3/3 `@2a543cba`** (L1 569 s, Miri 1141 s, đột biến 3029 s; `dirty=0`, `inputs=4d0947502268e37a`) + **soak 7/7 `@7b9735d7`** (riscv64 1000/1000, aarch64 1000/1000, x86_64 600/600, x86_64-max 600/600 + 3 ảnh sản phẩm; `inputs=4d0947502268e37a`); `check` PASS; **K6 19/22 ĐẠT** (`G4` ĐẠT nhờ soak mới), còn 2 MỘT PHẦN (`N1`, `N3`); **nợ 1–3 đã đóng** (`KT-800..KT-803`: patch sẵn, TAP `53/53`, fmt kernel).
KẾ HOẠCH      : G0 DONE; **G1 ĐẠT**; **G2 một phần** (terminal hai chiều + `Files (guest)` từ `ls` thật);
                **G3 một phần** (2 tab đồng bộ + nối lại `last_seq` ⇒ **delta** nếu còn cửa sổ, **Snapshot** nếu đã trượt
                256 sự kiện — live `--g3`, `--g3b`);
                **G4 một phần** (rate limit 30/cửa sổ, phá huỷ hai pha `NeedsConfirmation → Local Confirm`, scope:
                remote bị `Forbidden` ở lease còn local ghi được — live `--g4`, `--g4b`, `--g4c`);
                **G5 ĐẠT mức QEMU** (SVG + PNG host bằng font 16×16; renderer **trong guest** xanh ở T2 #76 qua `gpu.sh` ca UI).
ĐIỂM VÀO      : `./bin/vifast ui` (demo) · `./bin/vifast ui live --fs --render /tmp/ui.svg` (QEMU thật) ·
                `agent/reports/BRIEFING-Agent0-G1G5.md` (một trang bàn giao) · `agent/NOW.md` ·
                `agent/JOURNAL/g1a-bridge.md` (§3a–§3r) · `agent/JOURNAL/t2-50-binary-console-bai-hoc.md` (bài học `0x00` làm `grep` coi log là binary)
CỔNG GẦN NHẤT : **T2 #88 PASS 103/103 `@2a543cba`** (wall 919507 ms, `build-inputs=4d0947502268e37a`, `kernel-inputs=6262bff5111014f7`, `dirty=0`);
                `x86_64` runner: `# 53/53 kiểm sạch (boot=1, tests=47, exc=6)`, ca âm đánh số 9..52 + ca dương 53 (hết trùng số `ok 1`).
                **nightly #19 PASS 3/3 `@2a543cba` cây SẠCH** (`dirty=0`, `inputs=4d0947502268e37a`): L1-full 569 s + Miri 1141 s + đột biến 3029 s.
                **soak 7/7 `@7b9735d7` cây SẠCH** (`inputs=4d0947502268e37a`): riscv64 1000/1000 165 s, aarch64 1000/1000 364 s,
                x86_64 600/600 498 s, x86_64-max 600/600 611 s, 3 ảnh sản phẩm 14/10/16 s — `G4` K6 ĐẠT.
                Lượt #11 từng xanh nhưng `dirty=1` bị từ chối (`E_BUILD_DIRTY`) — bài học: **không sửa tệp khi cổng/nightly đang chạy**.
                T2 #53 đỏ 1/103 vì 87/88 cùng bind cổng `45678` (sửa bằng luật làn theo tài nguyên, `KT-743`).
G5            : ĐẠT mức **host + guest** — `render --out ui.svg|ui.png`: SVG (3 cột, clipPath) + **PNG** bằng font 16×16
                (`glyph16`: tiếng Việt đủ dấu + CJK; ASCII phóng 2× nên nét 8×8 cũ giữ nguyên); renderer **trong guest**
                (`gpusrv::render`) vẽ cùng cây và xanh trong cổng (PPM riêng `ui.ppm`, `ui_ppm.py`); `--from-log` phát lại log không cần QEMU.
KIẾN TRÚC     : 5 tầng + Lõi Kép (`StaticStore` + `UntypedStore`), 0 driver trong kernel, 3 arch + UEFI, `spawn` 0-ABI (`KT-731`),
K6            : 19 ĐẠT / 2 MỘT PHẦN (`N1`, `N3`) / 0 KHÔNG / 1 N/A — bảng `agent/JOURNAL/K6-EVIDENCE-CURRENT.md`.
TASK          : **43 DONE trong QUEUE** (43 task); `KT-739…KT-739x` DONE (G1→G5 mức host); `KT-740..744` quy trình (`KT-744`: `gate --only`); `KT-745..764` (`KT-747` health, `KT-751` web, `KT-752` DM-08, `KT-753` DM-11 host, `KT-754` renderer guest MVP, `KT-757` font 16×16 tiếng Việt+CJK, `KT-760` ca QEMU UI + trần trang, `KT-762/763` tách bảng); `KT-769..799` (đêm 14→15: vá lỗi thật, `DM-09`/`DM-12` đóng, `D2-372`, tối ưu cổng); `KT-800..805` (nợ 1–3 đóng + bằng chứng T2 #88/nightly #19/soak 7/7); `KT-732` BLOCKED; `DM-08` (thay hẳn) chờ A0.
ĐANG CHẠY    : UI + guest + virtio host đều xanh; sống trên QEMU thật: ps hex, `Files (guest)` open/rm, 2 tab, delta + Snapshot, rate limit,
                phá huỷ hai pha, scope remote/local. Đêm 2026-12-15→16 (tới 10:00 JST 16/12): nhiều sub-agent khảo sát nợ còn lại
                (test UEFI 66, test IOMMU 5, K6R-05 quét 23 marker, khoảng trống gateway host, thiết kế `KT-740`) khi thấp điểm;
                việc nặng (cổng/nightly/QEMU) chạy tuần tự; `DM-08`/`DM-11`, renderer **thường trú** (`DM-02`/`DM-04`) là lát kế tiếp.
=== HẾT KHỐI HIỆN TẠI — mọi mục dưới đây là LỊCH SỬ ===
```
