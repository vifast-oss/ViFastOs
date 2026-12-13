# STATE — ViFastOs v2

Người ghi: **Agent 2 / Lead**. Cập nhật sau mỗi bước.
Lịch sử trước đợt dọn lưu tại tag **`docs-archive-2026-12`**.

```
=== KHỐI TRẠNG THÁI HIỆN TẠI (duy nhất) — cập nhật 2026-12-13 (G1 ĐẠT + G2/G3/G4 một phần, 0 dòng kernel) ===
HEAD          : `b4751a1f` — `check` PASS 58/58 `@6ceb9f1f`; **T2 #60 PASS 103/103 `@b4751a1f`** — `# gate-steps registered=103 ran=103 skipped=0 failed=0`, pha1=302612 pha2=744907, `# step-time-total 1048844 ms` — `# gate-steps registered=103 ran=103 skipped=0 failed=0`, pha1=304226 pha2=749155, `# step-time-total 1054669 ms` — `# gate-steps registered=103 ran=103 skipped=0 failed=0`, pha1=302146 pha2=750166, `# step-time-total 1054326 ms` — `# gate-steps registered=103 ran=103 skipped=0 failed=0`, pha1=302723 pha2=748911, `# step-time-total 1053221 ms` — `# step-time-total 1049093 ms`, pha1=303962 ms pha2=743548 ms; sau đó chỉ STATE (docs) — `# gate-steps registered=103 ran=103 skipped=0 failed=0`, pha1=301991 ms pha2=752327 ms, `# step-time-total 1055599 ms`, `build-inputs=67f9f15f3cfb71d3 dirty=0` `@35ce75f7` — `# gate-steps registered=103 ran=103 skipped=0 failed=0`, pha1=301926 ms pha2=795214 ms, `# step-time-total 1098483 ms`, `build-inputs=6ac3b8ff28662839 dirty=0`
KẾ HOẠCH      : G0 DONE; **G1 ĐẠT**; **G2 một phần** (terminal hai chiều + `Files (guest)` từ `ls` thật);
                **G3 một phần** (2 tab đồng bộ + nối lại `last_seq` ⇒ **delta** nếu còn cửa sổ, **Snapshot** nếu
                đã trượt 256 sự kiện — live `--g3`, `--g3b`; 78 test UI);
                **G4 một phần** (audit JSONL `/audit` + `--audit-log`); tất cả **0 dòng `kernel/`, 0 dòng `spec/`**.
                `DM-02` **CHƯA CẦN** (không mở tiến trình mới); `DM-11` mở cho audit bền trên `fssrv`.
ĐIỂM VÀO      : `./bin/vifast ui` (demo) · `./bin/vifast ui live --fs --render /tmp/ui.svg` (QEMU thật) · `agent/NOW.md` · `agent/JOURNAL/g1a-bridge.md` (§3a–§3f: bridge/hub, khung hex, tệp, đa client, UI)
                · `agent/JOURNAL/t2-50-binary-console-bai-hoc.md` (bài học `0x00` làm `grep` coi log là binary)
CỔNG GẦN NHẤT : **T2 #60 PASS 103/103 `@b4751a1f`** — `# step-time-total 1048844 ms` (nhanh nhất; gồm G3 overflow⇒Snapshot); **nightly #10 PASS 3/3 `@5bfcf928`** — `# build: algo=kt134-v6 inputs=7251d0e509fc14cf dirty=0`, L1 1346 s, Miri 1777 s, mutants 3153 s (không soak); T2 #53 đỏ 1/103 vì 87/88 cùng bind cổng `45678` (đã sửa bằng luật làn theo tài nguyên, KT-743);
                `nightly --core` #9 PASS 3/3 trên `35ce75f7` (`inputs=6ac3b8ff28662839`): L1-full 1397 s, Miri 1779 s,
                đột biến 3159 s (không soak). `check` PASS 58/58.
G5            : ĐẠT mức host (2 encoder) — `vifast-uigw render --out ui.svg|ui.png`: SVG (3 cột, clipPath) và **PNG 960×640**
                bằng đúng font `FONT_8X8` của `vifast-virtio::gpu`; chạy sống từ QEMU: `nodes=13 fmt=png bytes=1844048`.
KIẾN TRÚC     : 5 tầng + Lõi Kép (`StaticStore` + `UntypedStore`), 0 driver trong kernel, 3 arch + UEFI, `spawn` 0-ABI (`KT-731`),
                Headless UI Gateway: lõi host (`vifast-ui-proto`/`vifast-gateway-core`/`vifast-uigw` bridge+hub) + shell U-mode
                phát khung `Snapshot` **hex text** trên console (encoder viết tay, test byte-for-byte với encoder chuẩn).
K6            : 18 ĐẠT / 3 MỘT PHẦN (`G4`, `N1`, `N3`) / 0 KHÔNG / 1 N/A — bảng `agent/JOURNAL/K6-EVIDENCE-CURRENT.md`.
TASK          : `KT-739..KT-739m` DONE (G1→G4 mức host); `KT-740..742` quy trình; `KT-732` BLOCKED; `DM-08/09/10/11` mở.
ĐANG CHẠY    : G1/G2/G3/G4 **chạy sống** trên QEMU thật (ps, ls, 2 tab, audit, rm, hạn mức chặn agent, nối lại `last_seq` delta/Snapshot đủ hai nhánh, phá huỷ cần Local duyệt); kế tiếp: trang hiện trạng gateway + G5 chuẩn bị (`tools/uigw-live.sh`: QEMU thật → hub → cây có pid thật); kế tiếp trục G3 (2 tab trên QEMU thật) và `user/termsrv` chỉ khi cần stream/resize.
=== HẾT KHỐI HIỆN TẠI — mọi mục dưới đây là LỊCH SỬ ===
```
