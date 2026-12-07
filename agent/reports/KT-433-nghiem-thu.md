# `KT-433` — ngân sách mapping cho ảnh `exec` (đo được, không nới hằng)

**Trạng thái**: DONE (ứng viên `08419e8b`).

## Đã làm

- `exec` đổi thứ tự: parse + đếm trang (không cấp) → kiểm ngân sách → **gỡ mapping ảnh cũ, giữ
  Frame + VSpace** → nạp ảnh mới → lỗi thì **map lại** ảnh cũ nguyên vẹn.
- Ca âm có tên: `NotEnoughMemory` (mã chín) thay cho lỗi không tên trước đây; thêm `exec-budget.sh`
  và `lib/exec-elf-grow.py` (ELF thật lớn dần).
- Không nới `MAX_MAPPINGS`; `ktest`/gate cũ không hồi quy.

## Bằng chứng

```text scope=kt433-2026-12-05/exec-budget.log
ok 5 - vượt trần: lỗi CÓ TÊN (err=9 name=NotEnoughMemory)
```

```text scope=kt433-2026-12-05/exec-budget.log
ok 17 - exec-budget.sh: ảnh exec lớn hơn trần cũ chạy, vượt trần báo NotEnoughMemory, rollback giữ ảnh cũ
```

## Ghi chú tương tác

`KT-436b` (namesrv nạp sớm) làm nền đo tăng từ năm mươi lên năm mươi tư ô, nên trần thực của ảnh
mới là hai mươi ô (ảnh shell cũ mười ô). Đã hạ kích thước ảnh đo cho khớp và mở `KT-440` để đòi
lại bốn ô.
