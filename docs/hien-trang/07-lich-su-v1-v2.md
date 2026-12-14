# Lịch sử v1 → v2 (đã bỏ khỏi cây, `D2-372`)

Từ **2026-12-15** repo **không còn** hai thế hệ `docs/v1/` và `docs/v2/`: chưa phát hành bản nào nên
không cần giữ hai kho tài liệu song song (`D2-372`). Trang này **chắt lọc** phần còn giá trị của hai
kho đó; toàn văn vẫn đọc được ở tag `v1-archive` / `docs-archive-2026-12` nếu cần tra cứu lịch sử.

## 1. Bảy lỗi v1 đã mang sang (trạng thái lúc bỏ kho)

| # | Lỗi v1 | Trạng thái lúc bỏ |
|---|---|---|
| 2 | **T26** — FS vi phạm read-your-own-write | mang sang v2 → theo dõi ở `agent/DEMAND.md` (`DM-02`/`DM-04` nhóm FS) |
| 3 | **T31** — PAGER2 nhận message lặp | mang sang v2 → `DM-02` |
| 4 | **T-IPC** — lỗi cổng đo | đã đóng ở v1; bài học thành **luật harness** |
| 5 | **x86 AP→BSP + PCID** — TLB cũ | mang sang v2, mở ở mốc x86_64 → `DM-04` |
| 6 | **Audit P1-5** — `Ready` mà không trong runqueue | mang sang v2 dưới dạng invariant + kịch bản |
| 7 | **Audit Q1-A** — kênh wake lệch 3 port | mang sang v2 (thiết kế lại hộp thư theo hart) |

Mục 1 (**T33a** — treo x86_64 sau `shell>`) được chắt vào phần x86 của trang hiện trạng HAL.

## 2. Lộ trình mốc K (v2) — đã hoàn thành

Các mốc **K0 → K6**, **K4′**, **K5′**, **UEFI** đều đã đóng; bảng đầy đủ cùng tiêu chí đo nằm ở
`docs/ROADMAP.md` §1 và `agent/STATE.md`. Lộ trình **mới** thay thế là **G0 → G5** (Headless UI
Gateway), xem `docs/ROADMAP.md`.

## 3. Vì sao bỏ được

1. **Chưa phát hành**: không cam kết nào bám vào hai kho này.
2. **Nội dung còn sống đã ở nơi khác**: hiện trạng ở `docs/hien-trạng/`, tiêu chí K6 ở
   `agent/JOURNAL/K6-EVIDENCE-CURRENT.md`, quyết định ở `agent/DECISIONS.md`, lộ trình ở
   `docs/ROADMAP.md`.
3. **Luật và tiêu chí trỏ vào chúng** (`criteria.toml`, `selfbreak.sh`, `verify-numbers.py`,
   `doc-inventory.py`, `mutants.py`) đã được sửa để không còn phụ thuộc `docs/v1|v2`.

## 4. `spec/v1-parity.toml` — **không** bị bỏ

Đó là **danh sách 28 lệnh shell** dùng làm tiêu chí "tương đương v1 ở mức người dùng" và đang được
`test/parity/run.sh` chạy. Tên tệp giữ nguyên; chỉ phần dẫn nguồn trỏ `docs/v1/...` không còn tồn tại
được bỏ — nguồn thay thế là chính `spec/` + log parity.
