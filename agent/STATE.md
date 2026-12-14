# STATE — ViFastOs v2

Người ghi: **Agent 2 / Lead**. Cập nhật sau mỗi bước.
Lịch sử trước đợt dọn lưu tại tag **`docs-archive-2026-12`**.

```
=== KHỐI TRẠNG THÁI HIỆN TẠI (duy nhất) — cập nhật 2026-12-13 (G1 ĐẠT + G2/G3/G4 một phần, 0 dòng kernel) ===
HEAD          : `7fe725b8` + rút-đầu-nối KT-754 (chưa commit) — `check` PASS 58/58; **T2 #71 FAIL 101/103 `@7fe725b8`** (`virtio-gpu` lỗi thật KT-754 đã sửa; `product-smp` # tlb timeouts=1 = `T-INFRA`, phân loại 1 lần `checks=56 fails=0`) ⇒ T2 #72 chốt.
KẾ HOẠCH      : G0 DONE; **G1 ĐẠT**; **G2 một phần** (terminal hai chiều + `Files (guest)` từ `ls` thật);
                **G3 một phần** (2 tab đồng bộ + nối lại `last_seq` ⇒ **delta** nếu còn cửa sổ, **Snapshot** nếu đã trượt
                256 sự kiện — live `--g3`, `--g3b`);
                **G4 một phần** (rate limit 30/cửa sổ, phá huỷ hai pha `NeedsConfirmation → Local Confirm`, scope:
                remote bị `Forbidden` ở lease còn local ghi được — live `--g4`, `--g4b`, `--g4c`);
                **G5 một phần** (SVG + PNG raster bằng font `gpu_console`).
ĐIỂM VÀO      : `./bin/vifast ui` (demo) · `./bin/vifast ui live --fs --render /tmp/ui.svg` (QEMU thật) ·
                `agent/reports/BRIEFING-Agent0-G1G5.md` (một trang bàn giao) · `agent/NOW.md` ·
                `agent/JOURNAL/g1a-bridge.md` (§3a–§3r) · `agent/JOURNAL/t2-50-binary-console-bai-hoc.md` (bài học `0x00` làm `grep` coi log là binary)
CỔNG GẦN NHẤT : **T2 #71 FAIL 101/103 `@7fe725b8`** — `# step-time-total 1075269 ms`, `kernel-inputs=fd53705354ba82cd`; đỏ 2 bước: `virtio-gpu` (KT-754 ghi đè PPM terminal — lỗi thật, đã rút đầu nối trong đợt này) + `product-smp` (# tlb timeouts=1, `T-INFRA`/`DM-09`, phân loại 1 lần `checks=56 fails=0`); lượt xanh đầy đủ gần nhất vẫn là **T2 #70 PASS 103/103 `@24a0a908`**.
                **nightly #10 PASS 3/3 `@5bfcf928`** — `# build: algo=kt134-v6 inputs=7251d0e509fc14cf dirty=0` (L1 1346 s,
                Miri 1777 s, mutants 3153 s, không soak); tái dùng hợp lệ theo `scope --since 5bfcf928`
                (`closure-diff files=0`, D2-342) dù `inputs=` đổi do crate UI (`DM-08`).
                T2 #53 đỏ 1/103 vì 87/88 cùng bind cổng `45678` (sửa bằng luật làn theo tài nguyên, `KT-743`).
G5            : ĐẠT mức host (2 encoder) — `render --out ui.svg|ui.png`: SVG (3 cột, clipPath) + **PNG 960×640** bằng đúng font
                `vifast-virtio::gpu::FONT_8X8`; `--from-log` phát lại log không cần QEMU, `--scale 2` ⇒ 1920×1280.
KIẾN TRÚC     : 5 tầng + Lõi Kép (`StaticStore` + `UntypedStore`), 0 driver trong kernel, 3 arch + UEFI, `spawn` 0-ABI (`KT-731`),
K6            : 18 ĐẠT / 3 MỘT PHẦN (`G4`, `N1`, `N3`) / 0 KHÔNG / 1 N/A — bảng `agent/JOURNAL/K6-EVIDENCE-CURRENT.md`.
TASK          : `KT-739…KT-739x` DONE (G1→G5 mức host); `KT-740..744` quy trình (`KT-744`: `gate --only`); `KT-745..754` (`KT-747` health, `KT-751` web, `KT-752` DM-08, `KT-753` DM-11 host, `KT-754` renderer guest MVP); `KT-732` BLOCKED; `DM-08` (thay hẳn) chờ A0, `DM-09/11` mở.
ĐANG CHẠY    : 85 test UI PASS; sống trên QEMU thật: ps hex, `Files (guest)` open/rm, 2 tab, delta + Snapshot, rate limit,
                phá huỷ hai pha, scope remote/local. Tiếp tục tới 10:00 hôm sau (2026-12-15); tài nguyên free nên việc nhẹ chạy song song bằng nhiều
                sub-agent khi cần, việc nặng (cổng/nightly/QEMU) vẫn tuần tự để không chồng tài nguyên; `DM-08`/`DM-11`,
                renderer trong guest (`gpusrv`) là các lát kế tiếp theo thứ tự giá trị.
=== HẾT KHỐI HIỆN TẠI — mọi mục dưới đây là LỊCH SỬ ===
```
