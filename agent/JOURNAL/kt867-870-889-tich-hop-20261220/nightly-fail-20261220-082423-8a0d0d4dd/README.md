# Nightly `--core` FAIL 2026-12-20 08:24 UTC (`8a0d0d4dd`, inputs `2a8782ca788ff6ac`)

- L1 PASS (560 s), Miri PASS (768 s); bước 3 (mutants) **FAIL** vì
  `mut-no-netsrv: E_WRONG-REASON (24.1 s) rc=2 marker=KHONG`.
- Nguyên nhân: `tools/mutants.py::_copy_tree` không chép `vendor/` ⇒ bản sao đột biến thiếu
  `vendor/arrayvec` (path-dep của `lib/vifastkey/vfk-core` từ KT-889) ⇒ `product-riscv64.sh`
  dừng ở bước build `vifast-fsutil` với `error: no matching package named 'arrayvec' found`.
  `mut-no-netsrv` không liên quan logic thay đổi.
- Sửa: thêm `vendor` vào `COPY_ENTRIES` của `tools/mutants.py`; `python3.12 tools/mutants.py
  mut-no-netsrv` ⇒ `killed=1 wall=35.1 s` (`mut-nonetsrv-after-fix.out`). Không nới/không bỏ
  đột biến nào; chạy lại toàn bộ nightly --core sau commit.
