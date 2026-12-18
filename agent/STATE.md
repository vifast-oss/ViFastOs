# STATE — ViFastOs v2

Người ghi: **Agent 2 / Lead**. Cập nhật sau mỗi bước.
Lịch sử trước đợt dọn lưu tại tag **`docs-archive-2026-12`**.

```
=== KHỐI TRẠNG THÁI HIỆN TẠI (duy nhất) — cập nhật 2026-12-18 (KT-835 đóng U2/U3; KT-742 DONE) ===
HEAD          : `f2acdbf1` — **KT-835 chốt**: Files thật trên `product-desktop` qua `fs.vidl` (list/open/delete; `desktop-sync.sh` 16/16, `audit-persist.sh` 10/10, `desktop.sh` 15/15), gate **107 bước**; **T2 PASS 107/107 `@b75278b7`** (1067539 ms, `build-inputs=227d95cfec55e72c`, `kernel-inputs=20cf1d3b034a0f85`, `dirty=0`), **nightly --core PASS 3/3 `@1c962e8b`** (`nightly-20261217-200921-1c962e8b`, dirty=0), **soak 7/7 PASS `@df623ac2`** (`nightly-20261217-212517-df623ac2`, cùng inputs). Chi tiết: `CỔNG GẦN NHẤT` + `agent/JOURNAL/kt835-files-that-20261218.md`; KT-742: `agent/JOURNAL/kt742-audit-ben-20261218.md`.
WIP KT-847    : **hash-chain audit SHA-256** trên nhánh `wip/kt-847` @`84570138` (base `fd7b305d`), **chưa merge main, chưa có dòng QUEUE**: T2 107/107 `@56d0b5ae` (1152508 ms, inputs `c2eb7d59d6dfabc5`), nightly core 3/3 `@fa56a329` (L1 583 s, Miri 804 s, đột biến 2943 s), soak 7/7 `@65198e6e` (169/347/495/499 + 9/6/8 s), `check` 171978 ms; e2e tamper `# [UIGW] audit-fs ok=0 err=tamper`; sổ `agent/JOURNAL/kt847-hash-chain-20261218.md` (trên nhánh WIP); main/K6 chưa neo bằng chứng KT-847.
KẾ HOẠCH      : G0 DONE; **G1–G6 ĐẠT**; **G5 ĐẠT mức QEMU** (host SVG/PNG + renderer **trong guest** font 16×16); K6 `19 ĐẠT / 2 MỘT PHẦN (N1,N3) / 0 KHÔNG / 1 N/A`.
                **`D2-373` (`KT-819..KT-831`)**: **U1** (`KT-820..KT-824`) DONE; **U2** (`KT-825`, `KT-740` M2/M3, `KT-826`, `KT-827`, `KT-828`, `KT-741`, **`KT-742`**) DONE; **U3** (`KT-829`, `KT-830`, `KT-831`) DONE; **KT-834** (`pmemsave-ring` gdbstub) DONE (`8aa24a4a`); **KT-835** (Files thật trên `fssrv`) **DONE**, merged main `b75278b7`, chưa ghi QUEUE.
                Kế hoạch tinh chỉnh tiếp theo (Agent 0 / antigravity-planner 2026-12-17, conversation `5d121a3c-6f1c-4971-bd68-0f8de6b52d21`): `agent/JOURNAL/ke-hoach-kt831-tiep-theo-20261217.md` — đóng KT-831 (A2→A3→A4 + T2/nightly/soak) → `KT-742` + `KT-835` (Files thật) → U4/U5/U6.
ĐIỂM VÀO      : `docs/KE-HOACH-OS-CO-BAN-GIAO-DIEN.md` (`D2-373`) · `./bin/vifast ui os --disk os.img` (U1) · `bash test/boot/uigw-os-e2e.sh` (e2e U1) ·
                `./bin/vifast ui` (demo) · `./bin/vifast ui live --fs --render /tmp/ui.svg` (QEMU thật) · `./bin/vifast ui desktop --disk os.img` (U3) · `agent/NOW.md` · `agent/JOURNAL/ke-hoach-kt831-tiep-theo-20261217.md`
CỔNG GẦN NHẤT : **T2 `gate --fast` PASS 107/107 `@b75278b7`** (wall 1067539 ms, `build-inputs=227d95cfec55e72c`, `kernel-inputs=20cf1d3b034a0f85`, `dirty=0`; `audit-persist.sh` 10/10; `desktop.sh` 15/15; `desktop-sync.sh` 16/16).
                `check` PASS 169600 ms (KT-835, sau khi đổi trait `delete_root` + fmt user; T2 cũng chạy check ở bước đầu).
                **nightly --core PASS 3/3 `@1c962e8b`** (`nightly-20261217-200921-1c962e8b`, dirty=0, L1 560 s, Miri 758 s, đột biến 2847 s; inputs `227d95cfec55e72c`).
                **nightly --soak PASS 7/7 `@df623ac2`** (`nightly-20261217-212517-df623ac2`, dirty=0, 165/357/498/507 s + 8/6/8 s; inputs `227d95cfec55e72c`; bước 7 `pmemsave-ring` PASS). Không có T-INFRA ở lượt này (probe aarch64 sạch; loadavg 1.96 trước khi chạy).
                Bằng chứng KT-835: `agent/JOURNAL/kt835-evidence-20261218/` + `agent/JOURNAL/kt835-files-that-20261218.md`; KT-742: `agent/JOURNAL/kt742-evidence-20261218/` + `agent/JOURNAL/kt742-audit-ben-20261218.md`; KT-831: `agent/JOURNAL/kt831-desktop-dong-bo-20261217.md`; `KT-834` `pmemsave` standalone PASS (`head 0→18`).
G5            : ĐẠT mức **host + guest** — `render --out ui.svg|ui.png`: SVG (3 cột, clipPath) + **PNG** bằng font 16×16
                (`glyph16`: tiếng Việt đủ dấu + CJK; ASCII phóng 2× nên nét 8×8 cũ giữ nguyên); renderer **trong guest**
                (`gpusrv::render`) vẽ cùng cây và xanh trong cổng (PPM riêng `ui.ppm`, `ui_ppm.py`); `--from-log` phát lại log không cần QEMU.
KIẾN TRÚC     : 5 tầng + Lõi Kép (`StaticStore` + `UntypedStore`), 0 driver trong kernel, 3 arch + UEFI, `spawn` 0-ABI (`KT-731`),
K6            : 19 ĐẠT / 2 MỘT PHẦN (`N1`, `N3`) / 0 KHÔNG / 1 N/A — bảng `agent/JOURNAL/K6-EVIDENCE-CURRENT.md` (G4 neo soak `nightly-20261217-212517-df623ac2` `@df623ac2`, inputs `227d95cfec55e72c`).
TASK          : **70 DONE trong QUEUE** (70 task); QUEUE chưa ghi KT-831/KT-834/KT-742/KT-835 — Agent 0 cập nhật; **U1** `KT-820…KT-824` DONE; **U2** `KT-825`, `KT-740`, `KT-826`, `KT-827`, `KT-828`, `KT-741`, `KT-742` DONE; **U3** `KT-829`, `KT-830`, `KT-831` DONE; **KT-835** DONE (merged `b75278b7`; chưa có dòng QUEUE); **KT-847 WIP** nhánh `wip/kt-847` (chưa merge, chưa QUEUE); `KT-832` ĐÃ MERGE (`1339bd45`); **KT-834** DONE (`8aa24a4a`, chưa có dòng QUEUE);
                **READY**: không còn task trong tầng hiện tại; **BLOCKED**: `KT-732`; `DM-08` chờ A0; **U4** (`KT-840`, `KT-841`, `KT-842`, `KT-843`) chưa có dòng QUEUE — Agent 0 phải thêm + duyệt `spec/` cho `KT-840`/`KT-841`; kế hoạch xem `agent/JOURNAL/ke-hoach-kt831-tiep-theo-20261217.md` + `agent/JOURNAL/kt835-ke-hoach-agent0-20261218.md`.
ĐANG CHẠY    : **không có job nền/QEMU nào đang chạy**; KT-742 chốt; KT-835 merge main + chốt (T2/nightly/soak). **KT-847 WIP** (`wip/kt-847` @`84570138`) đã xong T2 + nightly core + soak + e2e tamper nhưng **chưa merge main, chưa có dòng QUEUE** — chờ Agent 0; chưa mở U4 (chờ Agent 0 ghi QUEUE/duyệt spec).
                **Files trong `product-desktop` trên main đã đọc/ghi/xoá đĩa thật qua `fs.vidl`** (KT-835; giới hạn: tệp thường gốc `/`, tên ≤23 B, Preview ≤256 B, ẩn `audit.log`, chưa create/rename).
                **Còn nợ**: cập nhật QUEUE cho KT-831/KT-834/KT-742/KT-835 và quyết định KT-847 WIP (Agent 0); U4 `KT-840..843` (Agent 0 + `APPROVED` cho `KT-840`/`KT-841`); harness 2-boot riêng có thao tác xoá cho Files; dọn worktree tạm; K6 N1/N3; ghi nhận T-INFRA soak aarch64 lần đầu (KT-742) và các lần tương tự của KT-835 nếu có.
=== HẾT KHỐI HIỆN TẠI — mọi mục dưới đây là LỊCH SỬ ===
```
