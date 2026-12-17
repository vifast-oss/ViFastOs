# STATE — ViFastOs v2

Người ghi: **Agent 2 / Lead**. Cập nhật sau mỗi bước.
Lịch sử trước đợt dọn lưu tại tag **`docs-archive-2026-12`**.

```
=== KHỐI TRẠNG THÁI HIỆN TẠI (duy nhất) — cập nhật 2026-12-18 (KT-742 đóng U2/G4; KT-835 WIP nhánh) ===
HEAD          : `11bbbc43` — **KT-742 chốt**: audit bền trên `fssrv` (endpoint 31, Frame 32, `audit-persist.sh` 10/10 2 boot), `desktop-sync.sh` 15/15, gate **107 bước**; **T2 PASS 107/107 `@9d40191e`** (1069007 ms, `build-inputs=1fb10ff08cbbb0e6`, `kernel-inputs=cc35b99e423f3b59`, `dirty=0`), **nightly --core PASS 3/3 `@9d40191e`** (`nightly-20261217-175219-9d40191e`, dirty=0), **soak 7/7 PASS `@dc86d133`** (`nightly-20261217-190800-dc86d133`, cùng inputs; lần đầu `nightly-20261217-190232-dc86d133` đỏ T-INFRA probe aarch64 `connect-2`, chạy lại 1 lần sau khi tải hạ theo D2-07, giữ log lần đầu). Chi tiết: `CỔNG GẦN NHẤT` + `agent/JOURNAL/kt742-audit-ben-20261218.md`.
KẾ HOẠCH      : G0 DONE; **G1–G6 ĐẠT**; **G5 ĐẠT mức QEMU** (host SVG/PNG + renderer **trong guest** font 16×16); K6 `19 ĐẠT / 2 MỘT PHẦN (N1,N3) / 0 KHÔNG / 1 N/A`.
                **`D2-373` (`KT-819..KT-831`)**: **U1** (`KT-820..KT-824`) DONE; **U2** (`KT-825`, `KT-740` M2/M3, `KT-826`, `KT-827`, `KT-828`, `KT-741`, **`KT-742`**) DONE; **U3** (`KT-829`, `KT-830`, `KT-831`) DONE; **KT-834** (`pmemsave-ring` gdbstub) DONE (`8aa24a4a`); **KT-835** (Files thật trên `fssrv`) **WIP nhánh `task/kt835`** (chưa merge main), chưa ghi QUEUE.
                Kế hoạch tinh chỉnh tiếp theo (Agent 0 / antigravity-planner 2026-12-17, conversation `5d121a3c-6f1c-4971-bd68-0f8de6b52d21`): `agent/JOURNAL/ke-hoach-kt831-tiep-theo-20261217.md` — đóng KT-831 (A2→A3→A4 + T2/nightly/soak) → `KT-742` + `KT-835` (Files thật) → U4/U5/U6.
ĐIỂM VÀO      : `docs/KE-HOACH-OS-CO-BAN-GIAO-DIEN.md` (`D2-373`) · `./bin/vifast ui os --disk os.img` (U1) · `bash test/boot/uigw-os-e2e.sh` (e2e U1) ·
                `./bin/vifast ui` (demo) · `./bin/vifast ui live --fs --render /tmp/ui.svg` (QEMU thật) · `./bin/vifast ui desktop --disk os.img` (U3) · `agent/NOW.md` · `agent/JOURNAL/ke-hoach-kt831-tiep-theo-20261217.md`
CỔNG GẦN NHẤT : **T2 `gate --fast` PASS 107/107 `@9d40191e`** (wall 1069007 ms, `build-inputs=1fb10ff08cbbb0e6`, `kernel-inputs=cc35b99e423f3b59`, `dirty=0`; `audit-persist.sh` 10/10; `desktop.sh` 15/15; `desktop-sync.sh` 15/15).
                `check` PASS 165629 ms (sau cập nhật tài liệu KT-742; `./bin/vifast check`, 2026-12-18).
                **nightly --core PASS 3/3 `@9d40191e`** (`nightly-20261217-175219-9d40191e`, dirty=0, L1 560 s, Miri 772 s, đột biến 2861 s; inputs `1fb10ff08cbbb0e6`).
                **nightly --soak PASS 7/7 `@dc86d133`** (`nightly-20261217-190800-dc86d133`, dirty=0, 165/356/497/503 s + 8/7/7 s; inputs `1fb10ff08cbbb0e6`; bước 7 `pmemsave-ring` PASS). Lần đầu `nightly-20261217-190232-dc86d133` đỏ T-INFRA ở probe aarch64 (`connect-2`, loadavg 5.71; probe log sạch/halt) — chạy lại 1 lần sau khi tải hạ (D2-07); log lần đầu trong `agent/JOURNAL/kt742-evidence-20261218/soak-TINFRA-first-attempt.log`.
                Bằng chứng KT-742: `agent/JOURNAL/kt742-evidence-20261218/` + `agent/JOURNAL/kt742-audit-ben-20261218.md`; KT-831: `agent/JOURNAL/kt831-desktop-dong-bo-20261217.md`; `KT-834` `pmemsave` standalone PASS (`head 0→18`).
G5            : ĐẠT mức **host + guest** — `render --out ui.svg|ui.png`: SVG (3 cột, clipPath) + **PNG** bằng font 16×16
                (`glyph16`: tiếng Việt đủ dấu + CJK; ASCII phóng 2× nên nét 8×8 cũ giữ nguyên); renderer **trong guest**
                (`gpusrv::render`) vẽ cùng cây và xanh trong cổng (PPM riêng `ui.ppm`, `ui_ppm.py`); `--from-log` phát lại log không cần QEMU.
KIẾN TRÚC     : 5 tầng + Lõi Kép (`StaticStore` + `UntypedStore`), 0 driver trong kernel, 3 arch + UEFI, `spawn` 0-ABI (`KT-731`),
K6            : 19 ĐẠT / 2 MỘT PHẦN (`N1`, `N3`) / 0 KHÔNG / 1 N/A — bảng `agent/JOURNAL/K6-EVIDENCE-CURRENT.md` (G4 neo soak `nightly-20261217-190800-dc86d133` `@dc86d133`, inputs `1fb10ff08cbbb0e6`).
TASK          : **70 DONE trong QUEUE** (70 task); QUEUE chưa ghi KT-831/KT-834/KT-742/KT-835 — Agent 0 cập nhật; **U1** `KT-820…KT-824` DONE; **U2** `KT-825`, `KT-740`, `KT-826`, `KT-827`, `KT-828`, `KT-741`, `KT-742` DONE; **U3** `KT-829`, `KT-830`, `KT-831` DONE; `KT-832` ĐÃ MERGE (`1339bd45`); **KT-834** DONE (`8aa24a4a`, chưa có dòng QUEUE);
                **READY**: không còn task trong tầng hiện tại; **BLOCKED**: `KT-732`; `DM-08` chờ A0; **KT-835** WIP nhánh (`task/kt835`); kế hoạch xem `agent/JOURNAL/ke-hoach-kt831-tiep-theo-20261217.md` + `agent/JOURNAL/kt835-ke-hoach-agent0-20261218.md` (chưa ghi QUEUE).
ĐANG CHẠY    : **không có job nền/QEMU nào đang chạy**; KT-742 đã chốt (T2/nightly/soak); KT-835 WIP trong worktree `/Users/mps/dvchd/wt-kt835` (nhánh `task/kt835`), đã xanh standalone (sync 16/16, audit 10/10, desktop 15/15), chưa merge main/T2/nightly mới.
                **Files trong `product-desktop` trên main hiện vẫn là node fixture (`hello.txt`/`notes.txt`)**; KT-835 chưa merge — chỉ xanh trên nhánh/worktree.
                **Còn nợ**: `KT-835` (Files thật) merge + T2/nightly/soak mới; cập nhật QUEUE (Agent 0); dọn worktree tạm; ghi nhận T-INFRA soak aarch64 lần đầu; K6 G4 neo lại sau KT-835.
=== HẾT KHỐI HIỆN TẠI — mọi mục dưới đây là LỊCH SỬ ===
```
