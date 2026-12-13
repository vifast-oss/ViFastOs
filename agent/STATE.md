# STATE — ViFastOs v2

Người ghi: **Agent 2 / Lead**. Cập nhật sau mỗi bước.
Lịch sử trước đợt dọn lưu tại tag **`docs-archive-2026-12`**.

```
=== KHỐI TRẠNG THÁI HIỆN TẠI (duy nhất) — cập nhật 2026-12-13 (D2-371: dọn tài liệu 4 tầng + Headless UI Gateway G0) ===
HEAD          : `5accaa45` (đang làm việc cho đợt `KT-733..KT-738`)
KẾ HOẠCH      : `docs/ROADMAP.md` (Headless UI Gateway G0→G5) + `agent/DEMAND.md` (kernel tiến hoá theo nhu cầu)
ĐIỂM VÀO      : `agent/NOW.md` (ưu tiên & 8 việc gần nhất) · `docs/README.md` (bản đồ 4 tầng)
CỔNG GẦN NHẤT : T2 #43 PASS 102/102 `@c769e67e`; `nightly --core` #6 PASS 3/3 (`inputs=7d66033f dirty=0`, không soak).
                Đợt `KT-733..KT-738` không chạm `kernel/` ⇒ `inputs=7d66033f` không đổi, `nightly --core` #6 vẫn hiệu lực.
KIẾN TRÚC     : 5 tầng + Lõi Kép (`StaticStore` + `UntypedStore`), 0 driver trong kernel, 3 arch + UEFI, `spawn` 0-ABI (`KT-731`).
K6            : 18 ĐẠT / 3 MỘT PHẦN (`G4`, `N1`, `N3`) / 0 KHÔNG / 1 N/A — bảng `agent/JOURNAL/K6-EVIDENCE-CURRENT.md`.
TASK          : 29 task hoạt động — DONE (24 task) / 1 READY (`KT-739` G1 adapter OS) / 4 BLOCKED (`KT-732`, `KT-740..KT-742`) / 0 REVIEW. (519 task lịch sử lưu tại tag `docs-archive-2026-12`.)
ĐANG CHẠY    : không (đợt `KT-733..KT-738` hoàn tất, chờ `vifast check` 58/58 và chuyển sang `KT-739`); 0 worktree.
=== HẾT KHỐI HIỆN TẠI — mọi mục dưới đây là LỊCH SỬ ===
```
