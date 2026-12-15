# STATE — ViFastOs v2

Người ghi: **Agent 2 / Lead**. Cập nhật sau mỗi bước.
Lịch sử trước đợt dọn lưu tại tag **`docs-archive-2026-12`**.

```
=== KHỐI TRẠNG THÁI HIỆN TẠI (duy nhất) — cập nhật 2026-12-15 (D2-373: kế hoạch OS cơ bản có giao diện U1→U3) ===
HEAD          : `67cc16fc` — **U2**: `KT-825`, `KT-740` M2/M3, `KT-827` (watchdog tiến bộ), `KT-828` (`KeyEvent` 16 biến thể) DONE; `KT-741` phần host+2-client DONE (còn nối guest); `KT-826` multi-spawn đang làm. Cổng chưa chạy lại sau `KT-827`/`KT-828`/`KT-741` — gom 1 lượt sau `KT-826`.
KẾ HOẠCH      : G0 DONE; **G1 ĐẠT**; **G2–G4 một phần**; **G5 ĐẠT mức QEMU** (host SVG/PNG + renderer **trong guest** font 16×16).
                **Đợt `D2-373` (`KT-820..KT-831`)**: **U1 xong 2026-12-15** (Web Desktop đĩa bền `./bin/vifast ui os`, 0 kernel/spec) → **U2** (`profile-general`: `KT-825` `DM-02` MAX_PROCS 6→12, `KT-740` M2/M3 `termsrv`, `KT-826` multi-spawn, `KT-827` watchdog, `KT-741`/`KT-742` `fssrv`) → **U3** (`product-desktop` native + `user/uigw`).
                Kế tiếp: **`KT-825`** (READY, `DM-02`) và **`KT-740` M2/M3** (READY, `termsrv.elf` + shell client `term.vidl`).
ĐIỂM VÀO      : `docs/KE-HOACH-OS-CO-BAN-GIAO-DIEN.md` (`D2-373`) · `./bin/vifast ui os --disk os.img` (U1) · `bash test/boot/uigw-os-e2e.sh` (e2e U1) ·
                `./bin/vifast ui` (demo) · `./bin/vifast ui live --fs --render /tmp/ui.svg` (QEMU thật) · `agent/NOW.md` · `agent/JOURNAL/g1a-bridge.md`
CỔNG GẦN NHẤT : **T2 #92 PASS 103/103 `@a4c483c2`** (wall 929111 ms, `build-inputs=63a84f237374a771`, `kernel-inputs=59fabb6c3df88fde`, `dirty=0`).
                **nightly #22 PASS 3/3 `@a4c483c2` cây SẠCH** (`inputs=63a84f237374a771`): L1-full 562 s + Miri 1111 s + đột biến 2982 s.
                **soak 7/7 `@117132fd` cây SẠCH** (`inputs=63a84f237374a771`): riscv64 1000/1000 166 s, aarch64 1000/1000 364 s,
                x86_64 600/600 499 s, x86_64-max 600/600 519 s, 3 ảnh sản phẩm 13/11/13 s — `G4` K6 ĐẠT.
                Trước đó: `check` PASS 171,5 s (`@a4c483c2`); U1 ĐÓNG `@aada5e10` (T2 #90, nightly #21, soak 7/7 `@25daa10a`); flake UART
                product-x86_64 đã ghi `agent/JOURNAL/flake-product-x86_64-20261215.log` (D2-07).
G5            : ĐẠT mức **host + guest** — `render --out ui.svg|ui.png`: SVG (3 cột, clipPath) + **PNG** bằng font 16×16
                (`glyph16`: tiếng Việt đủ dấu + CJK; ASCII phóng 2× nên nét 8×8 cũ giữ nguyên); renderer **trong guest**
                (`gpusrv::render`) vẽ cùng cây và xanh trong cổng (PPM riêng `ui.ppm`, `ui_ppm.py`); `--from-log` phát lại log không cần QEMU.
KIẾN TRÚC     : 5 tầng + Lõi Kép (`StaticStore` + `UntypedStore`), 0 driver trong kernel, 3 arch + UEFI, `spawn` 0-ABI (`KT-731`),
K6            : 19 ĐẠT / 2 MỘT PHẦN (`N1`, `N3`) / 0 KHÔNG / 1 N/A — bảng `agent/JOURNAL/K6-EVIDENCE-CURRENT.md`.
TASK          : **64 DONE trong QUEUE** (64 task); U1 `KT-820…KT-824` DONE; **U2: `KT-825`, `KT-740`, `KT-827`, `KT-828` DONE**; `KT-741` READY (host+2-client xong); `KT-826` READY (đang làm);
                **READY**: `KT-826`, `KT-741`;
                **BLOCKED**: `KT-829` (chờ `KT-826`), `KT-742` (chờ `KT-741`), `KT-830..KT-831`, `KT-732`; `DM-08` chờ A0.
ĐANG CHẠY    : **U2** — `KT-825` DONE (`DM-02`: `MAX_PROCS` 6→12 chỉ `profile-general`, `slot_index` fail-closed, rig `proc_termsrv` ô 6);
                `KT-740` M2/M3 DONE (`termsrv.elf` server `term.vidl` thật + `shell` client `cfg(shell_termsrv)`; termsrv giữ ring UART;
                `product-general.sh` 34 checks, ca âm w/o net 5/5; `term-slot.sh` 14/14); T2 + nightly + soak xanh trên `@a4c483c2`/`@117132fd`.
                `KT-827` DONE (`DM-14`: watchdog tiến bộ, `Watchdog` host-test 5 ca; `proc_rt` 1477); `KT-828` DONE (`KeyEvent` 16 biến thể, 38 test input + 15 inputsrv);
                `KT-741` phần host DONE (`FilesService` trên `fs.vidl`, `uigw-live --fs-sync` 2 client + reconnect `last_seq`; 161+41 test). Kế tiếp: `KT-826` (`DM-13` multi-spawn) rồi gom T2 + nightly + soak; sau `KT-741` phần guest + `KT-742` + U3.
=== HẾT KHỐI HIỆN TẠI — mọi mục dưới đây là LỊCH SỬ ===
```
