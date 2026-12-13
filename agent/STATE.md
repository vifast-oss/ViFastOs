# STATE — ViFastOs v2

Người ghi: **Agent 2 / Lead**. Cập nhật sau mỗi bước.
Lịch sử trước đợt dọn lưu tại tag **`docs-archive-2026-12`**.

```
=== KHỐI TRẠNG THÁI HIỆN TẠI (duy nhất) — cập nhật 2026-12-13 (D2-371: dọn tài liệu 4 tầng + Headless UI Gateway G0) ===
HEAD          : `fb0c89f8` + commit sổ — `./bin/vifast check` **58/58 PASS**; 24/24 test Headless UI Gateway G0 PASS
KẾ HOẠCH      : `docs/ROADMAP.md` (Headless UI Gateway G0→G5) + `agent/DEMAND.md` (kernel tiến hoá theo nhu cầu)
ĐIỂM VÀO      : `agent/NOW.md` (ưu tiên & 8 việc gần nhất) · `docs/README.md` (bản đồ 4 tầng)
CỔNG GẦN NHẤT : `vifast check` 58/58 PASS `@fb0c89f8` (thêm bước 109 `check-doc-links`); T2 #43 PASS 102/102 `@c769e67e`; `nightly --core` #6 PASS 3/3 (`inputs=7d66033f dirty=0`, không soak).
                Sau commit: `build-inputs` đổi `7d66033f` → `9c23804e77ffb0de` do thêm crate host/UI vào `Cargo.toml`/`Cargo.lock` và nối bước 109 trong `bin/lib/` (`kernel/` và `spec/`: 0 dòng đổi); chạy lại T2/`nightly --core` ở đợt tích hợp tiếp theo theo §6.3.
KIẾN TRÚC     : 5 tầng + Lõi Kép (`StaticStore` + `UntypedStore`), 0 driver trong kernel, 3 arch + UEFI, `spawn` 0-ABI (`KT-731`), Headless UI Gateway G0 (`vifast-ui-proto` + `vifast-gateway-core` + `vifast-uigw`).
K6            : 18 ĐẠT / 3 MỘT PHẦN (`G4`, `N1`, `N3`) / 0 KHÔNG / 1 N/A — bảng `agent/JOURNAL/K6-EVIDENCE-CURRENT.md`.
TASK          : 29 task hoạt động — DONE (24 task) / 1 READY (`KT-739` G1 adapter OS) / 4 BLOCKED (`KT-732`, `KT-740..KT-742`) / 0 REVIEW. (519 task lịch sử lưu tại tag `docs-archive-2026-12`.)
ĐANG CHẠY    : không (`KT-733..KT-738` DONE, kế tiếp `KT-739` G1 `user/uigw` + bridge COBS); 0 worktree.
=== HẾT KHỐI HIỆN TẠI — mọi mục dưới đây là LỊCH SỬ ===
```
