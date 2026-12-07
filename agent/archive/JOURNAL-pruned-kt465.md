# `JOURNAL/` đã nén — `KT-465` (2026-12-07)

Tag bất biến giữ **toàn bộ** 1.374 tệp `JOURNAL/` trước khi dọn:

```bash
git tag -l archive/journal-pre-kt425       # d04e3e12
git checkout archive/journal-pre-kt425 -- v2/agent/JOURNAL/<đường-dẫn>
```

## 1. Trước / sau

| Mục | Trước | Sau |
|---|---:|---:|
| `v2/agent/JOURNAL` (`du -sk`) | 50.036 KB (1.374 tệp) | 6.920 KB (366 tệp, gồm `.gitkeep`) |
| `du -sh v2/agent` | 52 MB | 9,7 MB |

Đã xoá **1.008 tệp / 43.116 KB** (`du`) khỏi cây làm việc (1.009 lượt xoá gồm `.gitkeep`,
đã giữ lại); tất cả khôi phục được từ tag trên.

## 2. Quy tắc giữ (đúng `D2-320` mục 2(iii) + yêu cầu `KT-465`)

Giữ mọi tệp còn **được tham chiếu**:

1. **Khối `scope=`/`scope-red=`/`scope-pending=`** của 80 tài liệu đích của
   `v2/tools/verify-numbers.py` (57 báo cáo/tài liệu đang kiểm + 19 tệp `[[legacy]]` + 1 `[[excluded]]`):
   201 tệp;
2. `v2/test/rules/counters.toml` (`negative_log`), `criteria.toml` (`source`), `numbers-policy.toml`: 2 tệp;
3. **Liên kết/nhắc `JOURNAL/…` trong `v2/agent/reports/*.md`**: 127 tệp;
4. Liên kết `JOURNAL/…` trong `v2/docs/k6-*.md`: 47 tệp;
5. Liên kết `JOURNAL/…` trong `QUEUE.md`/`DECISIONS.md`/`STATE.md`/`BLOCKED*.md`/`archive/README.md`: 31 tệp.

Kiểm chứng: `python3.12 v2/tools/verify-numbers.py` → `ok=5 fail=0`; mọi tệp bị xoá đều không có
mặt trong tập trên (grep chéo trước khi xoá). `JOURNAL/` giữ ít nhất 1 khối `scope=`/tệp registry.

## 3. Vì sao `du -sh v2/agent` dừng ở 9,7 MB chứ không < 5 MB

Mục tiêu `< 5 MB` của `D2-320` là `[ƯL]`; đo thực tế cho thấy **sàn bằng chứng** đã vượt 5 MB:

- Tệp `JOURNAL/` còn được `verify-numbers.py` yêu cầu: **~4,1 MB** (riêng 6 log `t2.log`/`t2-final*.log`
  của `KT-423f`..`KT-430` là ~2,1 MB và KHÔNG được sửa/xoá vì luật 2 đòi commit log cũ là tổ tiên);
- `v2/agent/reports/*.md` (không được xoá theo yêu cầu): **1,07 MB**;
- `v2/agent/archive/` (lịch sử `KT-333e`, `KT-333f` — ngoài phạm vi xoá của task): **0,9 MB**.

⇒ `4,1 + 1,07 = 5,17 MB` đã > 5 MB trước khi tính `DECISIONS.md`/`QUEUE.md`/`STATE.md`. Muốn < 5 MB
phải xoá/sửa bằng chứng mà `verify-numbers.py` đang trích — trái yêu cầu "0 mất bằng chứng".
