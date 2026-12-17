# STATE — ViFastOs v2

Người ghi: **Agent 2 / Lead**. Cập nhật sau mỗi bước.
Lịch sử trước đợt dọn lưu tại tag **`docs-archive-2026-12`**.

```
=== KHỐI TRẠNG THÁI HIỆN TẠI (duy nhất) — cập nhật 2026-12-18 (KT-831 đóng U3; KT-742 thiết kế sẵn sàng; KT-834 DONE) ===
HEAD          : `a2e49324` — **KT-831 chốt (U3)**: gỡ lease bypass `Local`/`tree_mut`, terminal delta + fast path heap 64 KiB, `desktop-sync.sh` 15/15, gate 106 bước; **T2 PASS 106/106 `@ab224842`** (1056609 ms, `build-inputs=fba7ad11d9b78abf`, `kernel-inputs=31711eee20cd49ed`, `dirty=0`), **nightly --core PASS 3/3 `@cabcf540`**, **soak 7/7 PASS `@a2e49324`** (cùng inputs); `check` PASS (204833 ms). Chi tiết: `CỔNG GẦN NHẤT` + `agent/JOURNAL/kt831-desktop-dong-bo-20261217.md`.
KẾ HOẠCH      : G0 DONE; **G1–G6 ĐẠT**; **G5 ĐẠT mức QEMU** (host SVG/PNG + renderer **trong guest** font 16×16); K6 `19 ĐẠT / 2 MỘT PHẦN (N1,N3) / 0 KHÔNG / 1 N/A`.
                **`D2-373` (`KT-819..KT-831`)**: **U1** (`KT-820..KT-824`) DONE; **U2** (`KT-825`, `KT-740` M2/M3, `KT-826`, `KT-827`, `KT-828`, `KT-741`) DONE — còn **`KT-742` READY** (audit bền trên `fssrv`, `DM-11`); **U3** (`KT-829`, `KT-830`, `KT-831`) DONE; **KT-834** (`pmemsave-ring` gdbstub) DONE (`8aa24a4a`); **KT-835** (Files thật trên `fssrv`) đề xuất, chưa ghi QUEUE.
                Kế hoạch tinh chỉnh tiếp theo (Agent 0 / antigravity-planner 2026-12-17, conversation `5d121a3c-6f1c-4971-bd68-0f8de6b52d21`): `agent/JOURNAL/ke-hoach-kt831-tiep-theo-20261217.md` — đóng KT-831 (A2→A3→A4 + T2/nightly/soak) → `KT-742` + `KT-835` (Files thật) → U4/U5/U6.
ĐIỂM VÀO      : `docs/KE-HOACH-OS-CO-BAN-GIAO-DIEN.md` (`D2-373`) · `./bin/vifast ui os --disk os.img` (U1) · `bash test/boot/uigw-os-e2e.sh` (e2e U1) ·
                `./bin/vifast ui` (demo) · `./bin/vifast ui live --fs --render /tmp/ui.svg` (QEMU thật) · `./bin/vifast ui desktop --disk os.img` (U3) · `agent/NOW.md` · `agent/JOURNAL/ke-hoach-kt831-tiep-theo-20261217.md`
CỔNG GẦN NHẤT : **T2 `gate --fast` PASS 106/106 `@ab224842`** (wall 1056609 ms, `build-inputs=fba7ad11d9b78abf`, `kernel-inputs=31711eee20cd49ed`, `dirty=0`; `QEMU desktop sync (KT-831)` OK 85058 ms; `desktop.sh` 15/15; `check` PASS 204833 ms).
                **nightly --core PASS 3/3 `@cabcf540`** (`nightly-20261217-145250-cabcf540`, dirty=0, L1 567 s, Miri 775 s, đột biến 2832 s; inputs `fba7ad11d9b78abf`).
                **nightly --soak PASS 7/7 `@a2e49324`** (`nightly-20261217-160247-a2e49324`, dirty=0, 171/355/505/500 s + 8/6/8 s; inputs `fba7ad11d9b78abf`; bước 7 `pmemsave-ring` PASS).
                Bằng chứng KT-831: `agent/JOURNAL/kt831-evidence-20261217/` + `agent/JOURNAL/kt831-desktop-dong-bo-20261217.md`; `KT-834` `pmemsave` standalone PASS (`head 0→18`).
G5            : ĐẠT mức **host + guest** — `render --out ui.svg|ui.png`: SVG (3 cột, clipPath) + **PNG** bằng font 16×16
                (`glyph16`: tiếng Việt đủ dấu + CJK; ASCII phóng 2× nên nét 8×8 cũ giữ nguyên); renderer **trong guest**
                (`gpusrv::render`) vẽ cùng cây và xanh trong cổng (PPM riêng `ui.ppm`, `ui_ppm.py`); `--from-log` phát lại log không cần QEMU.
KIẾN TRÚC     : 5 tầng + Lõi Kép (`StaticStore` + `UntypedStore`), 0 driver trong kernel, 3 arch + UEFI, `spawn` 0-ABI (`KT-731`),
K6            : 19 ĐẠT / 2 MỘT PHẦN (`N1`, `N3`) / 0 KHÔNG / 1 N/A — bảng `agent/JOURNAL/K6-EVIDENCE-CURRENT.md` (G4 neo soak `@a2e49324`, inputs `fba7ad11d9b78abf`).
TASK          : **70 DONE trong QUEUE** (70 task); QUEUE chưa ghi KT-831/KT-834/KT-835 — Agent 0 cập nhật; **U1** `KT-820…KT-824` DONE; **U2** `KT-825`, `KT-740`, `KT-826`, `KT-827`, `KT-828`, `KT-741`, `KT-833` DONE; **U3** `KT-829`, `KT-830`, `KT-831` DONE; `KT-832` ĐÃ MERGE (`1339bd45`); **KT-834** DONE (`8aa24a4a`, chưa có dòng QUEUE);
                **READY**: `KT-742`; **BLOCKED**: `KT-732`; `DM-08` chờ A0; `KT-835` (Files thật) đề xuất; kế hoạch xem `agent/JOURNAL/ke-hoach-kt831-tiep-theo-20261217.md` (chưa ghi QUEUE).
ĐANG CHẠY    : **không có job nền/QEMU nào đang chạy**; KT-742 đã có báo cáo thiết kế chỉ-đọc (`kt742-design`), chưa sửa mã; bước kế tiếp B1 codec trong worktree sạch.
                **Files trong `product-desktop` hiện là node fixture (`hello.txt`/`notes.txt`)**, chưa nối `fssrv` — tách `KT-835`.
                **Còn nợ**: `KT-742` (audit bền trên `fssrv`; cần kernel rig + T2/nightly mới); `KT-835`; cập nhật QUEUE (Agent 0); dọn worktree `wt-kt831-red`, `wt-pmemsave-diag`, `wt-desktop-sync` (giữ `wt-parent`, `wt-x86-uart`).
=== HẾT KHỐI HIỆN TẠI — mọi mục dưới đây là LỊCH SỬ ===
```
