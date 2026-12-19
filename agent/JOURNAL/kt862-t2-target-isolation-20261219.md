# KT-862 — T2: cô lập target `product-all` khỏi `kernel/target` dùng chung (2026-12-19)

## Bằng chứng lỗi (T2 lượt 2, cùng mã `ddc34c8d`, cây sạch)
- `QEMU product-all riscv64 (KT-408f/G1)`: `u1a` exec lỗi
  `# product exec: err=9 name=NotEnoughMemory mappings=189 frames=190 objects=285 caps=285 vspaces=6`.
- Cùng một mã, T2 lượt 1 `product-all` PASS; tại exec `u1a` log ghi
  `frames=62->55 objects=135->127 ...` (xem `kt862-t2-flake-20261219.log`).
- Bước 88 (`product_riscv64`) trước đây dựng `vifast-kbin-riscv64` vào `$V2_ROOT/kernel/target` và nằm
  làn `sau2`, trong khi nhóm `sau6` (product-general/desktop…) cũng dựng cùng triple riscv64 vào
  `kernel/target` ⇒ ảnh có thể bị ghi đè giữa build/boot. Các bước KT-840/842/835b đã có target riêng
  vì cùng loại race; bước 88 chưa có.

## Sửa
- `bin/lib/steps_gate.sh`: `step_product_riscv64` đặt
  `CARGO_TARGET_DIR="$V2_ROOT/target-task/kt408f"` (target riêng, vẫn cùng làn `sau2` với bước 87
  hardening-max để giữ cổng TCP 45678).
- `bin/lib/gate.sh`: ghi chú luật tài nguyên + ngoại lệ target riêng cho bước 88.
- Không đổi tập bước/ID/ngưỡng; `GATE_FAST_EXTRA_EXPECTED` giữ nguyên.

## Kiểm chứng trực tiếp
- Prewarm target riêng: `CARGO_TARGET_DIR="$PWD/target-task/kt408f" cargo build … --features product-all`
  và `cargo build --release -p vifast-fsutil`: PASS; build ảnh ~32,7 s (lần đầu).
- Chạy đúng script bước 88 với target riêng:
  `CARGO_TARGET_DIR="$PWD/target-task/kt408f" bash test/boot/product-riscv64.sh`
  ⇒ `# product-riscv64: checks=80 fails=0`, `rev-gate ACCEPT inputs=774a1aface41ebd9`,
  `PRODUCT_TEST_RC=0`. Đây là kiểm chứng cô lập target, **không phải** T2 đầy đủ.
- `./bin/vifast check` sau sửa: PASS (TỔNG check 198010 ms).

## Còn mở
- T2 đầy đủ chưa chạy lại sau sửa; cần cây sạch và không có subagent/QEMU khác.
  `product-smp` vẫn có T-INFRA TLB timeout (DM-09) trong hai lượt trước; chưa quy kết và chưa nới ngưỡng.
- KT-862 giữ **REVIEW** cho tới khi T2 sạch; không tự nhận DONE.
