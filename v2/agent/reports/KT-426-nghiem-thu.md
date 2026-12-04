# `KT-426` — dọn hàm `pub` không caller trong `plat-*`

**Trạng thái**: DONE.

## Kết quả

Chia ba nhóm, mỗi nhóm có lý do: **xoá** (di sản driver virtio đã xoá, TAP/đếm chẩn đoán, di sản
ktest-console), **hạ `pub` thành `pub(crate)`** (caller chỉ trong crate), **giữ `pub`** (re-export
`pub use`, asm primitive cfg đôi, hàm sinh `dead_code` dưới cfg khác, hàm test dùng).
Không thêm `#[allow(dead_code)]` nào.

## Bằng chứng

```text scope=kt426-2026-12-04/inventory.log
0 caller ngoài crate (N)             = 509  (a=106, b=219, c=184)
nhom a (xoa)                         = 105  (104 def + 3 cascade ngoai N)
nhom b (ha pub -> pub(crate))        = 101  (93 ten; 8 cap cfg host/bare-metal)
nhom c (giu pub, co ly do)           = 303
cargo check 3 kbin                   = EXIT=0 (12 cau hinh, 0 canh bao moi)
cargo test 4 crate plat host         = 612 passed / 0 failed
v2 check                             = EXIT=0
```

## Ghi chú trung thực

Audit cũ báo một con số nhỏ nhưng script gốc không còn trong repo; số đo lại theo định nghĩa
"không caller ngoài crate" khác hẳn — đã xử lý từng nhóm có lý do, không xoá mù.
