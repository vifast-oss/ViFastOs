# STATE — ViFastOs v2

Người ghi: **Agent 2 / Lead**. Cập nhật sau mỗi bước.
Lịch sử trước đợt dọn lưu tại tag **`docs-archive-2026-12`**.

```
=== KHỐI TRẠNG THÁI HIỆN TẠI (duy nhất) — cập nhật 2026-12-14 (G1 ĐẠT + G5 đạt mức QEMU + G2/G3/G4 một phần) ===
HEAD          : `b31bb5d5` (test web `KT-775`) — **T2 #80 PASS 103/103 `@1235eee6`** + **nightly #15 PASS 3/3 `@05b7f766`** (`inputs=1ca6807a36c9babb`); `check` PASS; ca QEMU UI xanh; **gốc #2 của `DM-09` đã vá** (`KT-769`, ack đơn điệu); **LTO fat** cho ảnh `gpu_qemu` (`KT-771`, elf nhỏ 2 trang); **test phủ đủ 74 chữ tiếng Việt** (`KT-773`); **web responsive có test** (`KT-775`).
KẾ HOẠCH      : G0 DONE; **G1 ĐẠT**; **G2 một phần** (terminal hai chiều + `Files (guest)` từ `ls` thật);
                **G3 một phần** (2 tab đồng bộ + nối lại `last_seq` ⇒ **delta** nếu còn cửa sổ, **Snapshot** nếu đã trượt
                256 sự kiện — live `--g3`, `--g3b`);
                **G4 một phần** (rate limit 30/cửa sổ, phá huỷ hai pha `NeedsConfirmation → Local Confirm`, scope:
                remote bị `Forbidden` ở lease còn local ghi được — live `--g4`, `--g4b`, `--g4c`);
                **G5 ĐẠT mức QEMU** (SVG + PNG host bằng font 16×16; renderer **trong guest** xanh ở T2 #76 qua `gpu.sh` ca UI).
ĐIỂM VÀO      : `./bin/vifast ui` (demo) · `./bin/vifast ui live --fs --render /tmp/ui.svg` (QEMU thật) ·
                `agent/reports/BRIEFING-Agent0-G1G5.md` (một trang bàn giao) · `agent/NOW.md` ·
                `agent/JOURNAL/g1a-bridge.md` (§3a–§3r) · `agent/JOURNAL/t2-50-binary-console-bai-hoc.md` (bài học `0x00` làm `grep` coi log là binary)
CỔNG GẦN NHẤT : **T2 #79 PASS 103/103 `@b79338c0`** (wall 1062058 ms, `kernel-inputs=9f59972ec938cb32`; LTO + `product-smp` `timeouts=0`); trước đó **T2 #78 PASS 103/103 `@411d6d59`** — `# step-time-total 1064731 ms`, `kernel-inputs=279d315fa8a09a05`; ca QEMU UI trong guest xanh trong cổng
                (`ok 4 - gpu.sh`, elf 86368 B). T2 #74 cùng HEAD đỏ 1 bước do flake `T-INFRA` (bước 90 vishell/netsrv), đã phân loại một lần.
                **nightly #15 PASS 3/3 `@05b7f766` cây SẠCH** (`dirty=0`, `inputs=1ca6807a36c9babb`):
                L1-full 560 s + Miri 1255 s + đột biến 3086 s; `check-nightly-evidence` 10/10 run,
                `build-identity` PASS — bắt buộc sau test chữ tiếng Việt (`KT-773`). Lượt #11 trước đó xanh nhưng `dirty=1` nên **bị từ chối** 
                (`E_BUILD_DIRTY`) — đã xoá, giữ dấu vết; bài học: **không sửa tệp khi cổng/nightly đang chạy**.
                T2 #53 đỏ 1/103 vì 87/88 cùng bind cổng `45678` (sửa bằng luật làn theo tài nguyên, `KT-743`).
G5            : ĐẠT mức **host + guest** — `render --out ui.svg|ui.png`: SVG (3 cột, clipPath) + **PNG** bằng font 16×16
                (`glyph16`: tiếng Việt đủ dấu + CJK; ASCII phóng 2× nên nét 8×8 cũ giữ nguyên); renderer **trong guest**
                (`gpusrv::render`) vẽ cùng cây và xanh trong cổng (PPM riêng `ui.ppm`, `ui_ppm.py`); `--from-log` phát lại log không cần QEMU.
KIẾN TRÚC     : 5 tầng + Lõi Kép (`StaticStore` + `UntypedStore`), 0 driver trong kernel, 3 arch + UEFI, `spawn` 0-ABI (`KT-731`),
K6            : 18 ĐẠT / 3 MỘT PHẦN (`G4`, `N1`, `N3`) / 0 KHÔNG / 1 N/A — bảng `agent/JOURNAL/K6-EVIDENCE-CURRENT.md`.
TASK          : `KT-739…KT-739x` DONE (G1→G5 mức host); `KT-740..744` quy trình (`KT-744`: `gate --only`); `KT-745..764` (`KT-747` health, `KT-751` web, `KT-752` DM-08, `KT-753` DM-11 host, `KT-754` renderer guest MVP, `KT-757` font 16×16 tiếng Việt+CJK, `KT-760` ca QEMU UI + trần trang, `KT-762/763` tách bảng); `KT-732` BLOCKED; `DM-08` (thay hẳn) chờ A0, `DM-09/11` mở.
ĐANG CHẠY    : UI + guest + virtio host đều xanh sau `KT-757/758`; sống trên QEMU thật: ps hex, `Files (guest)` open/rm, 2 tab, delta + Snapshot, rate limit,
                phá huỷ hai pha, scope remote/local. Tiếp tục tới 10:00 hôm sau (2026-12-15); tài nguyên free nên việc nhẹ chạy song song bằng nhiều
                sub-agent khi cần, việc nặng (cổng/nightly/QEMU) vẫn tuần tự để không chồng tài nguyên; `DM-08`/`DM-11`,
                renderer **thường trú** hai chiều (`DM-02`/`DM-04`) là lát kế tiếp (bản one-shot đã xong).
=== HẾT KHỐI HIỆN TẠI — mọi mục dưới đây là LỊCH SỬ ===
```
