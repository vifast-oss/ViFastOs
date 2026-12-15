# STATE — ViFastOs v2

Người ghi: **Agent 2 / Lead**. Cập nhật sau mỗi bước.
Lịch sử trước đợt dọn lưu tại tag **`docs-archive-2026-12`**.

```
=== KHỐI TRẠNG THÁI HIỆN TẠI (duy nhất) — cập nhật 2026-12-15 (D2-373: kế hoạch OS cơ bản có giao diện U1→U3) ===
HEAD          : `55ba0925` — **U2 mở màn (`KT-825` `DM-02` DONE)**: `MAX_PROCS` 6→12 chỉ `profile-general` + rig `proc_termsrv`/`termsrv_qemu.elf` ô 6 + `slot_index` fail-closed; **T2 #91 PASS `@55ba0925`** (926512 ms, `build-inputs=48349f2c427f12bd`, `kernel-inputs=be62ccd5be6ba54d`) + `check` PASS 168,6 s; **nightly hoãn tới sau cụm kernel U2**; U1 ĐÓNG: `KT-820..KT-824` DONE; **T2 #90 PASS `@aada5e10`** (941468 ms, `build-inputs=25f67a98e6b956b4`, `kernel-inputs=aa3c2dae5412fa8f`, 103 bước) + **nightly #21 PASS 3/3 `@aada5e10`** (L1 566 s, Miri 876 s, đột biến 2982 s) + **soak 7/7 `@25daa10a`** (176/560/792/798 s + 13/13/14 s, `G4` ĐẠT) + `check` PASS 171,9 s; e2e 18/18; 1 flake T-INFRA UART x86 đã ghi log.
KẾ HOẠCH      : G0 DONE; **G1 ĐẠT**; **G2–G4 một phần**; **G5 ĐẠT mức QEMU** (host SVG/PNG + renderer **trong guest** font 16×16).
                **Đợt `D2-373` (`KT-820..KT-831`)**: **U1 xong 2026-12-15** (Web Desktop đĩa bền `./bin/vifast ui os`, 0 kernel/spec) → **U2** (`profile-general`: `KT-825` `DM-02` MAX_PROCS 6→12, `KT-740` M2/M3 `termsrv`, `KT-826` multi-spawn, `KT-827` watchdog, `KT-741`/`KT-742` `fssrv`) → **U3** (`product-desktop` native + `user/uigw`).
                Kế tiếp: **`KT-825`** (READY, `DM-02`) và **`KT-740` M2/M3** (READY, `termsrv.elf` + shell client `term.vidl`).
ĐIỂM VÀO      : `docs/KE-HOACH-OS-CO-BAN-GIAO-DIEN.md` (`D2-373`) · `./bin/vifast ui os --disk os.img` (U1) · `bash test/boot/uigw-os-e2e.sh` (e2e U1) ·
                `./bin/vifast ui` (demo) · `./bin/vifast ui live --fs --render /tmp/ui.svg` (QEMU thật) · `agent/NOW.md` · `agent/JOURNAL/g1a-bridge.md`
CỔNG GẦN NHẤT : **T2 #90 PASS 103/103 `@aada5e10`** (wall 941468 ms, `build-inputs=25f67a98e6b956b4`, `kernel-inputs=aa3c2dae5412fa8f`, `dirty=0`).
                **nightly #21 PASS 3/3 `@aada5e10` cây SẠCH** (`inputs=25f67a98e6b956b4`): L1-full 566 s + Miri 876 s + đột biến 2982 s.
                **soak 7/7 `@25daa10a` cây SẠCH** (`inputs=25f67a98e6b956b4`): riscv64 1000/1000 176 s, aarch64 1000/1000 560 s,
                x86_64 600/600 792 s, x86_64-max 600/600 798 s, 3 ảnh sản phẩm 13/13/14 s — `G4` K6 ĐẠT.
                Lượt soak đầu (bước 6 product-x86_64) FAIL do flake UART `exit` không tới shell (`yield budget`), đã ghi
                `agent/JOURNAL/flake-product-x86_64-20261215.log` + chạy lại phân loại 11/11 PASS cùng inputs (D2-07).
G5            : ĐẠT mức **host + guest** — `render --out ui.svg|ui.png`: SVG (3 cột, clipPath) + **PNG** bằng font 16×16
                (`glyph16`: tiếng Việt đủ dấu + CJK; ASCII phóng 2× nên nét 8×8 cũ giữ nguyên); renderer **trong guest**
                (`gpusrv::render`) vẽ cùng cây và xanh trong cổng (PPM riêng `ui.ppm`, `ui_ppm.py`); `--from-log` phát lại log không cần QEMU.
KIẾN TRÚC     : 5 tầng + Lõi Kép (`StaticStore` + `UntypedStore`), 0 driver trong kernel, 3 arch + UEFI, `spawn` 0-ABI (`KT-731`),
K6            : 19 ĐẠT / 2 MỘT PHẦN (`N1`, `N3`) / 0 KHÔNG / 1 N/A — bảng `agent/JOURNAL/K6-EVIDENCE-CURRENT.md`.
TASK          : **61 DONE trong QUEUE** (61 task); U1 `KT-820…KT-824` DONE; `KT-819` DONE (`D2-373`); `KT-733–KT-739`, `KT-743–KT-817` DONE;
                **READY**: `KT-740` (M2/M3 `termsrv`, đang làm), `KT-826`, `KT-827`, `KT-828`;
                **BLOCKED**: `KT-829..KT-831`, `KT-741/742`, `KT-732`; `DM-08` chờ A0.
ĐANG CHẠY    : **U1 ĐÓNG** (2026-12-15): `./bin/vifast ui os --disk os.img` dùng được từ trình duyệt — Terminal sạch, Files guest
                (cwd/up/mkdir/create/open→Preview/save/rename/delete), System (uname/uptime/date/free/df + nút nguồn), Processes kill,
                Ứng dụng spawn, Local tự lease, Agent/Remote vẫn Confirm cho rm/mv/write/kill/reboot/shutdown; e2e 2 boot cùng đĩa 18/18.
                **U2 đang mở**: `KT-825` DONE (`DM-02`; rig `proc_termsrv` + `termsrv_qemu.elf` ô 6, `term-srv` chỉ `product-general`); kế tiếp `KT-740` M2/M3 (`termsrv.elf` server thật + shell client `term.vidl`), rồi `KT-826`/`KT-827`; gom 1 `nightly --core` sau cụm kernel U2.
=== HẾT KHỐI HIỆN TẠI — mọi mục dưới đây là LỊCH SỬ ===
```
