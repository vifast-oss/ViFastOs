# STATE — ViFastOs v2

Người ghi: **Agent 2 / Lead**. Cập nhật sau mỗi bước.
Lịch sử trước đợt dọn lưu tại tag **`docs-archive-2026-12`**.

```
=== KHỐI TRẠNG THÁI HIỆN TẠI (duy nhất) — cập nhật 2026-12-15 (D2-373: kế hoạch OS cơ bản có giao diện U1→U3) ===
HEAD          : `9dbb15c1` — **cụm kernel U2 DONE**: `KT-825`, `KT-740` M2/M3, `KT-826` (`DM-13` pool spawn 4 ô), `KT-827` (`DM-14` watchdog tiến bộ), `KT-828` (`KeyEvent`) DONE; `KT-741` phần host+2-client DONE (còn nối guest); **T2 #93 PASS `@d5320a7f`** (965076 ms, `inputs=1bf4b44feadb5e9d`, `kernel-inputs=4d08799d36c70605`) + **nightly #23 PASS 3/3** (L1 560 s, Miri 930 s, đột biến 2991 s) + `check` PASS 187,6 s; `KT-832` ĐÃ MERGE (`1339bd45`, T2 #94 + nightly #24 PASS cùng inputs); soak `@9dbb15c1` **7/7 PASS** (168/370/527/800 s + 10/11/15 s, cùng `inputs=54c3b66f88113bda`) — `KT-833` vá race nối monitor bước 7 ⇒ G4 neo `@9dbb15c1`.
KẾ HOẠCH      : G0 DONE; **G1 ĐẠT**; **G2–G4 một phần**; **G5 ĐẠT mức QEMU** (host SVG/PNG + renderer **trong guest** font 16×16).
                **Đợt `D2-373` (`KT-820..KT-831`)**: **U1 xong 2026-12-15** (Web Desktop đĩa bền `./bin/vifast ui os`, 0 kernel/spec) → **U2** (`profile-general`: `KT-825` `DM-02` MAX_PROCS 6→12, `KT-740` M2/M3 `termsrv`, `KT-826` multi-spawn, `KT-827` watchdog, `KT-741`/`KT-742` `fssrv`) → **U3** (`product-desktop` native + `user/uigw`).
                Kế tiếp: **`KT-825`** (READY, `DM-02`) và **`KT-740` M2/M3** (READY, `termsrv.elf` + shell client `term.vidl`).
ĐIỂM VÀO      : `docs/KE-HOACH-OS-CO-BAN-GIAO-DIEN.md` (`D2-373`) · `./bin/vifast ui os --disk os.img` (U1) · `bash test/boot/uigw-os-e2e.sh` (e2e U1) ·
                `./bin/vifast ui` (demo) · `./bin/vifast ui live --fs --render /tmp/ui.svg` (QEMU thật) · `agent/NOW.md` · `agent/JOURNAL/g1a-bridge.md`
CỔNG GẦN NHẤT : **T2 #93 PASS 103/103 `@d5320a7f`** (wall 965076 ms, `build-inputs=1bf4b44feadb5e9d`, `kernel-inputs=4d08799d36c70605`, `dirty=0`).
                **nightly #23 PASS 3/3 `@d5320a7f` cây SẠCH** (`inputs=1bf4b44feadb5e9d`): L1-full 560 s + Miri 930 s + đột biến 2991 s.
                `check` PASS 187,6 s (`@d5320a7f`). **soak `@9dbb15c1` (`inputs=54c3b66f88113bda`) 7/7 PASS**: 168/370/527/800 s + 10/11/15 s;
                (`agent/JOURNAL/flake-pmemsave-ring-20261216.log` mục KT-833 — race nối monitor bước 7 đã vá ở `9dbb15c1`;
                `KT-832` ĐÃ MERGE (`1339bd45`): T2 #94 + nightly #24 PASS cùng inputs).
                **soak 7/7 gần nhất**: `@9dbb15c1` (`inputs=54c3b66f88113bda`): 168/370/527/800 s + 10/11/15 s — `G4` K6 neo tại đây (trước đó `@117132fd`).
G5            : ĐẠT mức **host + guest** — `render --out ui.svg|ui.png`: SVG (3 cột, clipPath) + **PNG** bằng font 16×16
                (`glyph16`: tiếng Việt đủ dấu + CJK; ASCII phóng 2× nên nét 8×8 cũ giữ nguyên); renderer **trong guest**
                (`gpusrv::render`) vẽ cùng cây và xanh trong cổng (PPM riêng `ui.ppm`, `ui_ppm.py`); `--from-log` phát lại log không cần QEMU.
KIẾN TRÚC     : 5 tầng + Lõi Kép (`StaticStore` + `UntypedStore`), 0 driver trong kernel, 3 arch + UEFI, `spawn` 0-ABI (`KT-731`),
K6            : 19 ĐẠT / 2 MỘT PHẦN (`N1`, `N3`) / 0 KHÔNG / 1 N/A — bảng `agent/JOURNAL/K6-EVIDENCE-CURRENT.md`.
TASK          : **69 DONE trong QUEUE** (69 task); U1 `KT-820…KT-824` DONE; **U2: `KT-825`, `KT-740`, `KT-826`, `KT-827`, `KT-828` DONE**; `KT-741` DONE (host+guest, `DM-16`);
                **READY**: `KT-742` (dep `KT-741` xong), `KT-831` (dep `KT-830`+`KT-741` xong); `KT-830` DONE (renderer desktop đa panel, `desktop.sh` 15/15); `KT-829` DONE (U3 `product-desktop`, `desktop.sh` 11/11); `KT-833` DONE (soak 7/7 `@9dbb15c1`);
                **BLOCKED**: `KT-732`; `DM-08` chờ A0.
ĐANG CHẠY    : **U2 cụm kernel ĐÓNG**: `KT-825` (`DM-02`), `KT-740` M2/M3 (`termsrv` server + shell client), `KT-826` (`DM-13`: pool spawn 4 ô `7..10`,
                thu hồi/`ps`/`kill`/`wait`/`reap` sạch, `prime_object_slots` General-only xử lý trần VSpace<255; `spawn.sh` 93 checks, `product-general` 34/34,
                `product-smp` 56/56), `KT-827` (`DM-14`), `KT-828` (`KeyEvent`); `KT-741` host (`FilesService` trên `fs.vidl`, `--fs-sync` 2 client + `last_seq`).
                **Còn nợ**: `KT-832` ĐÃ MERGE (T2 #94 + nightly #24 PASS); soak inputs mới **7/7 PASS `@9dbb15c1`** sau vá `KT-833` (race nối monitor bước 7);
                `KT-741` guest DONE (`DM-16`: `fsbridge` ô 11 + shell forwarder + hub `--fs-bridge`, ảnh riêng `product-general,fs-bridge`, `uigw-os-e2e.sh --fs-bridge` 27/27); **U3**: `KT-829` DONE (`product-desktop` desktop 80×24 sống, gate id 55).
=== HẾT KHỐI HIỆN TẠI — mọi mục dưới đây là LỊCH SỬ ===
```
