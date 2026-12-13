# STATE — ViFastOs v2

Người ghi: **Agent 2 / Lead**. Cập nhật sau mỗi bước.
Lịch sử trước đợt dọn lưu tại tag **`docs-archive-2026-12`**.

```
=== KHỐI TRẠNG THÁI HIỆN TẠI (duy nhất) — cập nhật 2026-12-13 (G1 ĐẠT + làn T2 theo tài nguyên + `vifast scope`) ===
HEAD          : `0ea5f083` — `check` PASS 58/58 (sau G2-hosted Files + G4-hosted audit); T2 #52 gộp ở cuối ngày
KẾ HOẠCH      : G0 DONE; **G1 ĐẠT**; **G2 ĐẠT một phần** (terminal hai chiều + cửa sổ `Files (guest)` từ `ls` thật); **G4 một phần** (audit JSONL `/audit` + `--audit-log`); tất cả **0 dòng `kernel/`, 0 dòng `spec/`**; `DM-02` **CHƯA CẦN**
ĐIỂM VÀO      : `agent/NOW.md` · `agent/JOURNAL/g1a-bridge.md` (G1) · `agent/JOURNAL/quy-trinh-phat-trien.md` (đo nghẽn cổng)
CỔNG GẦN NHẤT : T2 #51 PASS 103/103 `@836507e9` (sau khi sửa gốc byte `0x00`); T2 #50 (số ở dưới để đối chiếu) PASS 103/103 `@836507e9` — `# gate-steps registered=103 ran=103 skipped=0 failed=0`, `# step-time-total 1080161 ms`, `# measure-key: commit=836507e9… build-inputs=6ac3b8ff28662839 dirty=0 untracked=0` ; `check` PASS 58/58 trên `836507e9`.
                `nightly --core` #8 PASS 3/3, **đo trên** `de9f6216` (`# build: algo=kt134-v6 inputs=9c23804e77ffb0de dirty=0`):
                L1-full 1281 s · Miri 1778 s · đột biến 3160 s (không soak). Lưu bằng chứng + `agent/reports/STATUS.md` ở `02fda2fb`.
                Sau đó merge G1 (thêm `user/programs/shell.rs`, `lib/vifast-ui-proto/tests/ps_frame.rs`, `tools/vifast-uigw`) ⇒ ảnh đổi
                danh tính ảnh; phạm vi `nightly` (kernel/`lib/` lõi) **không đổi** — `./bin/vifast scope` in `closure-diff files=0` nên tái dùng
                bằng chứng theo §6.3 được, và lượt đo lại đầy đủ vẫn nằm trong đợt tích hợp này (T2 #50).
LỖI ĐÃ SỬA    : T2 #50 FAIL 5/103 (ktest/aarch64/x86_64/hardening/product-all) vì shell in **byte `0x00`** ra console
                ⇒ `grep` coi log là binary (`Binary file … matches`) và `grep -c` vỡ; sửa gốc bằng cách in khung **hex text**
                (`# shell: ps-frame … hex=…`) + `HexFrameScanner` ở host — T2 #51 xanh lại, xem `agent/JOURNAL/t2-50-binary-console-bai-hoc.md`.
KIẾN TRÚC     : 5 tầng + Lõi Kép (`StaticStore` + `UntypedStore`), 0 driver trong kernel, 3 arch + UEFI, `spawn` 0-ABI (`KT-731`),
                Headless UI Gateway: lõi host `vifast-ui-proto`/`vifast-gateway-core`/`vifast-uigw` (bridge/hub) + shell U-mode phát khung `Snapshot`.
K6            : 18 ĐẠT / 3 MỘT PHẦN (`G4`, `N1`, `N3`) / 0 KHÔNG / 1 N/A — bảng `agent/JOURNAL/K6-EVIDENCE-CURRENT.md`.
TASK          : `KT-739..KT-739i` DONE (G1); `KT-740..742` quy trình (làn/`scope`/sổ); `KT-732` BLOCKED; `DM-08/09/10` chờ duyệt/đo.
ĐANG CHẠY    : đo lại đợt tích hợp (T2 #50); kế tiếp trục G2-hosted (Files từ `ls` guest) nếu còn giờ, không đụng kernel.
=== HẾT KHỐI HIỆN TẠI — mọi mục dưới đây là LỊCH SỬ ===
```
