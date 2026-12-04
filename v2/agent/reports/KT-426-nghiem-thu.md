# `KT-426` — dọn hàm `pub` 0-caller trong `plat-*`

**Trạng thái**: DONE. Merge `0c7f8d7d`.

## Kết quả

| Nhóm | Số lượng |
|---|---|
| Đo được (0 caller ngoài crate) | 509 |
| Xoá | 105 (104 def + cascade) |
| Hạ `pub` → `pub(crate)` | 101 |
| Giữ `pub` có lý do | 303 |

Lý do nhóm giữ: re-export `pub use` (hạ sẽ vỡ), 40 asm primitive cfg đôi, 18 hàm sinh `dead_code`
dưới cfg khác, 184 hàm test dùng. **Không** thêm `#[allow(dead_code)]` nào; **0** cảnh báo mới.

## Bằng chứng

```text scope=kt426-2026-12-04-clean.log
55 files changed, 114 insertions(+), 904 deletions(-)
```

`cargo check` 3 kbin EXIT=0 (ma trận 12 cấu hình), host test **612 passed**, `v2 check` PASS.

**Ghi chú trung thực**: audit `KT-423f` báo "51 hàm" nhưng script gốc không còn trong repo; con số đo lại
theo định nghĩa "0 caller ngoài crate" là **509** — đã xử lý từng nhóm có lý do, không xoá mù.
