# STATE — ViFastOs v2

Người ghi: **Agent 2 / Lead**. Cập nhật sau mỗi bước.
Lịch sử trước đợt dọn lưu tại tag **`docs-archive-2026-12`**.

```
=== KHỐI TRẠNG THÁI HIỆN TẠI (duy nhất) — cập nhật 2026-12-13 (G1 ĐẠT + G2/G3/G4 một phần, 0 dòng kernel) ===
HEAD          : `7dbcc82f` — `check` PASS 58/58 `@7dbcc82f`; T2 #52 PASS 103/103 `@35ce75f7`; từ đó là tầng trên (G1/G2 sống + file manager hai chiều) ⇒ **T2 gộp kế tiếp** theo D2-371 `@35ce75f7` — `# gate-steps registered=103 ran=103 skipped=0 failed=0`, pha1=301926 ms pha2=795214 ms, `# step-time-total 1098483 ms`, `build-inputs=6ac3b8ff28662839 dirty=0`
KẾ HOẠCH      : G0 DONE; **G1 ĐẠT**; **G2 một phần** (terminal hai chiều + `Files (guest)` từ `ls` thật);
                **G3 một phần** (2 tab đồng bộ + nối lại `last_seq` ⇒ delta, rơi khỏi log ⇒ Snapshot);
                **G4 một phần** (audit JSONL `/audit` + `--audit-log`); tất cả **0 dòng `kernel/`, 0 dòng `spec/`**.
                `DM-02` **CHƯA CẦN** (không mở tiến trình mới); `DM-11` mở cho audit bền trên `fssrv`.
ĐIỂM VÀO      : `agent/NOW.md` · `agent/JOURNAL/g1a-bridge.md` (§3a–§3f: bridge/hub, khung hex, tệp, đa client, UI)
                · `agent/JOURNAL/t2-50-binary-console-bai-hoc.md` (bài học `0x00` làm `grep` coi log là binary)
CỔNG GẦN NHẤT : T2 #51 PASS 103/103 `@836507e9` — `# step-time-total 1080161 ms`, `build-inputs=6ac3b8ff28662839`;
                `nightly --core` #9 PASS 3/3 trên `35ce75f7` (`inputs=6ac3b8ff28662839`): L1-full 1397 s, Miri 1779 s,
                đột biến 3159 s (không soak). `check` PASS 58/58.
KIẾN TRÚC     : 5 tầng + Lõi Kép (`StaticStore` + `UntypedStore`), 0 driver trong kernel, 3 arch + UEFI, `spawn` 0-ABI (`KT-731`),
                Headless UI Gateway: lõi host (`vifast-ui-proto`/`vifast-gateway-core`/`vifast-uigw` bridge+hub) + shell U-mode
                phát khung `Snapshot` **hex text** trên console (encoder viết tay, test byte-for-byte với encoder chuẩn).
K6            : 18 ĐẠT / 3 MỘT PHẦN (`G4`, `N1`, `N3`) / 0 KHÔNG / 1 N/A — bảng `agent/JOURNAL/K6-EVIDENCE-CURRENT.md`.
TASK          : `KT-739..KT-739m` DONE (G1→G4 mức host); `KT-740..742` quy trình; `KT-732` BLOCKED; `DM-08/09/10/11` mở.
ĐANG CHẠY    : G1/G2 **chạy sống** (ps + ls + 2 tab + audit + `rm` trên QEMU thật); kế tiếp: T2 gộp cho đợt tầng trên, rồi G4 live (agent ngoài scope bị chặn) (`tools/uigw-live.sh`: QEMU thật → hub → cây có pid thật); kế tiếp trục G3 (2 tab trên QEMU thật) và `user/termsrv` chỉ khi cần stream/resize.
=== HẾT KHỐI HIỆN TẠI — mọi mục dưới đây là LỊCH SỬ ===
```
