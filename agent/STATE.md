# STATE — ViFastOs v2

Người ghi: **Agent 2 / Lead**. Cập nhật sau mỗi bước.
Lịch sử trước đợt dọn lưu tại tag **`docs-archive-2026-12`**.

```
=== KHỐI TRẠNG THÁI HIỆN TẠI (duy nhất) — cập nhật 2026-12-13 (quy trình: cân làn T2 + `vifast scope`) ===
HEAD          : `2713aaa1` — T2 #49 **PASS 103/103**; `check` PASS trong pha1 của #49 (58 bước)
KẾ HOẠCH      : `docs/ROADMAP.md` (Headless UI Gateway G0→G5) + `agent/DEMAND.md` (kernel theo nhu cầu, thêm DM-08/09/10)
ĐIỂM VÀO      : `agent/NOW.md` · `agent/JOURNAL/quy-trinh-phat-trien.md` (đo chỗ nghẽn quy trình + cách sửa)
CỔNG GẦN NHẤT : T2 #49 PASS `# gate-steps registered=103 ran=103 skipped=0 failed=0` @`2713aaa1`,
                `# step-time-total 1134172 ms` (pha1=303486, pha2=829345), `# measure-key: commit=2713aaa1… build-inputs=9c23804e77ffb0de dirty=0 untracked=0 toolchain=1.100.0 seeds=1000`.
                Lỗi đã xử lý trong ngày: #47 FAIL 1/103 (`product-smp: # tlb timeouts=1`, T-INFRA dưới tải — DM-09);
                #48 FAIL 1/103 (`product-general: .corespace=189744 < 703944`, do KT-740 tách làn làm hai làn cùng
                dựng `vifast-kbin-riscv64` riscv64 dùng chung) ⇒ sửa gốc bằng luật làn theo tài nguyên ở KT-742.
                `nightly --core` gần nhất #6 PASS 3/3 (`inputs=7d66033f`); bao đóng kernel đã đổi từ đó (`KT-731`
                `proc_spawn.rs`) ⇒ lượt nightly của đợt này chạy trên `2713aaa1`.
KIẾN TRÚC     : 5 tầng + Lõi Kép (`StaticStore` + `UntypedStore`), 0 driver trong kernel, 3 arch + UEFI, `spawn` 0-ABI (`KT-731`), Headless UI Gateway G0 (`vifast-ui-proto` + `vifast-gateway-core` + `vifast-uigw`).
K6            : 18 ĐẠT / 3 MỘT PHẦN (`G4`, `N1`, `N3`) / 0 KHÔNG / 1 N/A — bảng `agent/JOURNAL/K6-EVIDENCE-CURRENT.md`.
TASK          : 3 task DONE trong ngày (`KT-740` cân làn + cách ly `product-smp`, `KT-741` `./bin/vifast scope`, `KT-742` luật làn theo tài nguyên) / 1 READY (`KT-739` G1-a bridge host) / 1 BLOCKED (`KT-732`). (Lịch sử tại tag `docs-archive-2026-12`.)
ĐANG CHẠY    : G1-a (`tools/vifast-uigw bridge`, host-only, 0 dòng kernel) — recon `agent/JOURNAL/recon-g1.md`.
=== HẾT KHỐI HIỆN TẠI — mọi mục dưới đây là LỊCH SỬ ===
