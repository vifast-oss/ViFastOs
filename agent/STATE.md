# STATE — ViFastOs v2

Người ghi: **Agent 2 / Lead**. Cập nhật sau mỗi bước.
Lịch sử trước đợt dọn lưu tại tag **`docs-archive-2026-12`**.

```
=== KHỐI TRẠNG THÁI HIỆN TẠI (duy nhất) — cập nhật 2026-12-17 (KT-831 đang hoàn tất U3; kế hoạch tinh chỉnh ở agent/JOURNAL/ke-hoach-kt831-tiep-theo-20261217.md) ===
HEAD          : `c279b3c0` — **KT-831 WIP (U3-4)**: `user/uigw` (`GuestDesktop`) + `termsrv` desktop dùng `GuestDesktop` + `hub --desktop-relay` + `./bin/vifast ui desktop`; **T2 `gate --fast` PASS 105/105 `@c279b3c0`** (1001425 ms, `build-inputs=ce2aa03205e6af0d`, `kernel-inputs=31711eee20cd49ed`, `dirty=0`); `desktop.sh` 15/15; còn nợ A2 (gỡ lease bypass `Local` + `tree_mut`, 4 test đỏ-trước), A3 (tick TTL, coalescing 64 KiB, marker `[UIGW]`), A4 (`test/boot/desktop-sync.sh` 15 checks) và bằng chứng nightly/soak — xem `CỔNG GẦN NHẤT`.
KẾ HOẠCH      : G0 DONE; **G1 ĐẠT**; G2–G4 một phần; **G5 ĐẠT mức QEMU** (host SVG/PNG + renderer **trong guest** font 16×16).
                **`D2-373` (`KT-819..KT-831`)**: **U1** (`KT-820..KT-824`) DONE; **U2** (`KT-825`, `KT-740` M2/M3, `KT-826`, `KT-827`, `KT-828`, `KT-741`) DONE — còn **`KT-742` READY** (audit bền trên `fssrv`, `DM-11`); **U3** (`KT-829`, `KT-830`) DONE — **`KT-831` đang hoàn tất**.
                Kế hoạch tinh chỉnh tiếp theo (Agent 0 / antigravity-planner 2026-12-17, conversation `5d121a3c-6f1c-4971-bd68-0f8de6b52d21`): `agent/JOURNAL/ke-hoach-kt831-tiep-theo-20261217.md` — đóng KT-831 (A2→A3→A4 + T2/nightly/soak) → `KT-742` + `KT-835` (Files thật) → U4/U5/U6.
ĐIỂM VÀO      : `docs/KE-HOACH-OS-CO-BAN-GIAO-DIEN.md` (`D2-373`) · `./bin/vifast ui os --disk os.img` (U1) · `bash test/boot/uigw-os-e2e.sh` (e2e U1) ·
                `./bin/vifast ui` (demo) · `./bin/vifast ui live --fs --render /tmp/ui.svg` (QEMU thật) · `./bin/vifast ui desktop --disk os.img` (U3) · `agent/NOW.md` · `agent/JOURNAL/ke-hoach-kt831-tiep-theo-20261217.md`
CỔNG GẦN NHẤT : **T2 `gate --fast` PASS 105/105 `@c279b3c0`** (wall 1001425 ms, `build-inputs=ce2aa03205e6af0d`, `kernel-inputs=31711eee20cd49ed`, `dirty=0`; `v2 check: PASS`; `desktop.sh` 15/15).
                **nightly/soak chưa xanh trên inputs mới**: `nightly --core` gần nhất FAIL `@ae0e9bbb` (`inputs=0057e0ae481fc837` cũ): L1 558 s + Miri 758 s PASS, mutation rc=143 ở 2295 s (`Terminated: 15` — nghi timeout ngoài 3600 s; mới 22/41 mục); `nightly --soak` FAIL 2/2 `@d0d51568` (cùng `build-inputs=ce2aa03205e6af0d` hiện tại; dirty=0/1): bước 1–4 soak + 5–6 product PASS, bước 7 `pmemsave-ring` FAIL (`AssertionError: smp=1 mà hart khác có bản ghi: [28,8,8,8,0,0,0,0]` / `[30,8,8,8,0,0,0,0]`); standalone 10 lần 9/10 PASS (parent `6c2f80f6` cũng 9/10) — flake tiền tồn tại, chưa phân loại T-INFRA, cần điều tra gốc rễ.
                Bằng chứng cũ (inputs `54c3b66f88113bda`): T2 #93/#94, nightly #23/#24, soak 7/7 `@9dbb15c1` — xem `agent/JOURNAL/nightly/`.
G5            : ĐẠT mức **host + guest** — `render --out ui.svg|ui.png`: SVG (3 cột, clipPath) + **PNG** bằng font 16×16
                (`glyph16`: tiếng Việt đủ dấu + CJK; ASCII phóng 2× nên nét 8×8 cũ giữ nguyên); renderer **trong guest**
                (`gpusrv::render`) vẽ cùng cây và xanh trong cổng (PPM riêng `ui.ppm`, `ui_ppm.py`); `--from-log` phát lại log không cần QEMU.
KIẾN TRÚC     : 5 tầng + Lõi Kép (`StaticStore` + `UntypedStore`), 0 driver trong kernel, 3 arch + UEFI, `spawn` 0-ABI (`KT-731`),
K6            : 19 ĐẠT / 2 MỘT PHẦN (`N1`, `N3`) / 0 KHÔNG / 1 N/A — bảng `agent/JOURNAL/K6-EVIDENCE-CURRENT.md` (G4 còn neo soak `@9dbb15c1`, inputs cũ; neo lại sau KT-831).
TASK          : **70 DONE trong QUEUE** (70 task); **U1** `KT-820…KT-824` DONE; **U2** `KT-825`, `KT-740`, `KT-826`, `KT-827`, `KT-828`, `KT-741`, `KT-833` DONE; **U3** `KT-829`, `KT-830` DONE; `KT-832` ĐÃ MERGE (`1339bd45`);
                **READY**: `KT-831` (đang hoàn tất A2/A4/evidence), `KT-742`; **BLOCKED**: `KT-732`; `DM-08` chờ A0; kế hoạch đề xuất task mới xem `agent/JOURNAL/ke-hoach-kt831-tiep-theo-20261217.md` (chưa ghi QUEUE).
ĐANG CHẠY    : **không có job nền/QEMU nào đang chạy**; 8 vòng lặp `while pgrep -f "vifast gate"` bị treo do `pgrep -f` khớp chính lệnh của nó đã được kill (không có gate nào thực sự chạy).
                **KT-831 đang hoàn tất**: T2 PASS `@c279b3c0`; nợ A2 (gỡ lease bypass `Local` + `tree_mut`, 4 test đỏ-trước), A3 (tick TTL, coalescing 64 KiB, marker `[UIGW]`), A4 (`desktop-sync.sh`), điều tra `pmemsave-ring` (đề xuất `KT-834`), rồi chạy lại `nightly --core`/`--soak`; **Files trong `product-desktop` hiện là node fixture (`hello.txt`/`notes.txt`)**, chưa nối `fssrv` — tách `KT-835`.
                **Còn nợ**: `KT-742` (audit bền trên `fssrv`); `KT-732` BLOCKED; cập nhật K6/STATE/QUEUE sau khi KT-831 đóng; dọn worktree `wt-parent`, `wt-x86-uart`.
=== HẾT KHỐI HIỆN TẠI — mọi mục dưới đây là LỊCH SỬ ===
```
