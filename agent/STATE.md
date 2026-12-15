# STATE — ViFastOs v2

Người ghi: **Agent 2 / Lead**. Cập nhật sau mỗi bước.
Lịch sử trước đợt dọn lưu tại tag **`docs-archive-2026-12`**.

```
=== KHỐI TRẠNG THÁI HIỆN TẠI (duy nhất) — cập nhật 2026-12-15 (D2-373: kế hoạch OS cơ bản có giao diện U1→U3) ===
HEAD          : `0f6389f6` (`KT-822`+`KT-823` xong: File Manager guest + System/policy/launcher; `KT-824` e2e 18/18 chờ cổng): LiveGuestWorkspace + lọc Terminal + web tự RequestWrite; `KT-820` launcher; `KT-822`/`KT-823`/`port-fix` đang ở worktree) — **T2 #89 PASS 103/103 `@47e64d1f`** (wall 918138 ms, `build-inputs=ae6aae5f8b590458`, `kernel-inputs=aa3c2dae5412fa8f`) + **nightly #20 PASS 3/3 `@47e64d1f`** (L1 563 s, Miri 779 s, đột biến 2928 s; `dirty=0`, `inputs=ae6aae5f8b590458`) + **soak 7/7 `@8be1286b`** (riscv64 1000/1000, aarch64 1000/1000, x86_64 600/600, x86_64-max 600/600 + 3 ảnh sản phẩm; `inputs=ae6aae5f8b590458`) — `G4` ĐẠT trên kernel mới; `check` PASS (167,8 s); **nợ #5 (IOMMU 5 ca) + #6 (UEFI 66 ca) đã đóng** (`KT-810`/`KT-811`); **M1 termsrv** (`user/termsrv` 8 ca host, `KT-814`); gateway host: policy chặn lệnh ghép phá huỷ + rò `guest_files` (`KT-807`), web Files/reconnect/run-version/confirm-queue + harness node (`KT-808`), WS header no read-ahead + hub prompt-gate trần 1,5 s + `/audit?since` (`KT-813`), renderer underflow + wrap biên (`KT-809`).
KẾ HOẠCH      : G0 DONE; **G1 ĐẠT**; **G2–G4 một phần**; **G5 ĐẠT mức QEMU** (host SVG/PNG + renderer **trong guest** font 16×16).
                **Đợt kế tiếp (`D2-373`, `KT-820..KT-831`)**: 3 chặng đưa lên OS cơ bản có giao diện (`docs/KE-HOACH-OS-CO-BAN-GIAO-DIEN.md`):
                **U1** (Web Desktop đĩa bền `./bin/vifast ui os`, 0 kernel/spec) → **U2** (`profile-general`: `termsrv`, `DM-02`/`13`/`14`, `fssrv`) → **U3** (`product-desktop` native QEMU + `user/uigw`).
ĐIỂM VÀO      : `docs/KE-HOACH-OS-CO-BAN-GIAO-DIEN.md` (`D2-373`) · `./bin/vifast agentctl next --project v2` (`KT-820`) ·
                `./bin/vifast ui` (demo) · `./bin/vifast ui live --fs --render /tmp/ui.svg` (QEMU thật) ·
                `agent/reports/BRIEFING-Agent0-G1G5.md` · `agent/NOW.md` · `agent/JOURNAL/g1a-bridge.md` (§3a–§3r)
CỔNG GẦN NHẤT : **T2 #89 PASS 103/103 `@47e64d1f`** (wall 918138 ms, `build-inputs=ae6aae5f8b590458`, `kernel-inputs=aa3c2dae5412fa8f`, `dirty=0`).
                **nightly #20 PASS 3/3 `@47e64d1f` cây SẠCH** (`dirty=0`, `inputs=ae6aae5f8b590458`): L1-full 563 s + Miri 779 s + đột biến 2928 s.
                **soak 7/7 `@8be1286b` cây SẠCH** (`inputs=ae6aae5f8b590458`): riscv64 1000/1000 169 s, aarch64 1000/1000 368 s,
                x86_64 600/600 499 s, x86_64-max 600/600 546 s, 3 ảnh sản phẩm 12/11/15 s — `G4` K6 ĐẠT trên kernel mới.
                Lượt #11 từng xanh nhưng `dirty=1` bị từ chối (`E_BUILD_DIRTY`) — bài học: **không sửa tệp khi cổng/nightly đang chạy**.
G5            : ĐẠT mức **host + guest** — `render --out ui.svg|ui.png`: SVG (3 cột, clipPath) + **PNG** bằng font 16×16
                (`glyph16`: tiếng Việt đủ dấu + CJK; ASCII phóng 2× nên nét 8×8 cũ giữ nguyên); renderer **trong guest**
                (`gpusrv::render`) vẽ cùng cây và xanh trong cổng (PPM riêng `ui.ppm`, `ui_ppm.py`); `--from-log` phát lại log không cần QEMU.
KIẾN TRÚC     : 5 tầng + Lõi Kép (`StaticStore` + `UntypedStore`), 0 driver trong kernel, 3 arch + UEFI, `spawn` 0-ABI (`KT-731`),
K6            : 19 ĐẠT / 2 MỘT PHẦN (`N1`, `N3`) / 0 KHÔNG / 1 N/A — bảng `agent/JOURNAL/K6-EVIDENCE-CURRENT.md`.
TASK          : **59 DONE trong QUEUE** (59 task); `KT-733–KT-739` DONE; `KT-743–KT-817` DONE; `KT-819` DONE (`D2-373`);
                **READY**: `KT-820`, `KT-821`, `KT-740` (M2/M3 `termsrv`);
                **BLOCKED**: `KT-822–KT-831` (chuỗi phụ thuộc U1→U3), `KT-741/742`, `KT-732`; `DM-08` chờ A0.
ĐANG CHẠY    : Đợt **`D2-373`** (`KT-820..KT-831`) bắt đầu ngay với **Chặng 1 U1** (`KT-820` launcher `./bin/vifast ui os` + `KT-821` `LiveGuestWorkspace` sạch, chạy song song được ở 2 worktree, 0 kernel/spec, lặp T0/T1 và gom T2 ở `KT-824`).
=== HẾT KHỐI HIỆN TẠI — mọi mục dưới đây là LỊCH SỬ ===
```
