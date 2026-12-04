# `KT-431` — dọn tài liệu theo `KT-426`

**Trạng thái**: DONE (một tệp **cố ý giữ nguyên**, xem cuối).

## Đã sửa

Mười lăm chỗ trong bốn tài liệu, ghi rõ "nay `pub(crate)` — `KT-426`" hoặc "đã xoá ở `KT-426`":
`k3-riscv64.md`, `k3b-core.md`, `k4-aarch64-boot.md`, `k6-exec.md`.

```text scope=kt431-2026-12-04/docs.log
$ git diff --stat (truoc khi giu k6-console)
 v2/docs/k3-riscv64.md      | 12 ++++++------
 v2/docs/k3b-core.md        |  2 +-
 v2/docs/k4-aarch64-boot.md | 12 ++++++++----
 v2/docs/k6-exec.md         |  2 +-
```

## Không sửa (có lý do)

- `k6-console.md`: tệp có **ngoại lệ `[[legacy]]` + sha256** trong `v2/test/rules/numbers-policy.toml`
  (chủ `KT-73`, lý do "viết trước OD-K6-5"); sửa nội dung buộc phải cập nhật ngoại lệ có tên + ngày ⇒
  **giữ nguyên**, chuyển việc dọn sang đợt rà tài liệu sau (không chặn).
- `k1c-ipc-semantics.md` §10 (`RIGHT_GRANT`): hành vi đang đổi ở `KT-430` — không sửa trùng.
- Các hit còn lại là **tên lệnh asm**, **tên symbol ABI**, **khoá log trong khối `scope=`** (trích nguyên
  văn theo `D2-112`), hoặc từ tiếng Anh thường — không phải API `plat-*`.

## Kiểm

`./v2/bin/v2 check` EXIT=0; chỉ `v2/docs/**` bị chạm.
