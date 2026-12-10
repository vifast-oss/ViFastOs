<!-- SPDX-License-Identifier: MIT OR Apache-2.0 -->
# KT-685 — clippy kernel: phủ đủ ma trận tổ hợp runner thật build

## Phạm vi

`step_clippy_kernel` (`bin/lib/steps_check.sh`) trước task chỉ lint crate arch ở feature **mặc
định** và một phần tổ hợp của ba crate ảnh `vifast-kbin-*`. `KT-685` đối chiếu lại **bằng grep**
mọi `cargo build` trong `test/boot/*` + `tools/bench-bkl.sh` (bảng đầy đủ ở journal) rồi phủ **đủ**:

- ba crate arch: thêm một lượt `--lib` cho **từng nhãn** feature — riscv64 `ktest`, `user`, `fs`,
  `net`, `exec`, `iommu`, `profile-general`; aarch64 `core`, `ktest`; x86_64 `core`;
- ba crate ảnh: thêm chín suite `suite-*` còn lại, bốn ảnh sản phẩm một-thiết-bị (`product-rng`,
  `product-input`, `product-gpu`, `product-gpu-input`), `bench-bkl`, và biến thể ca âm
  `product-smp,smp-single-hart`.

`ktest` **không** ghép `profile-general` (có `compile_error!` ở `plat-riscv64/src/lib.rs:106`);
không `-A`; không `--release`; vẫn **một** bước cổng nên `CHECK_STEPS_EXPECTED` **không đổi**.

## Kết luận

- `step_clippy_kernel` xanh toàn bộ ma trận trên target thật; `./bin/vifast check` PASS trên cây
  cuối (log nguyên văn ở `agent/JOURNAL/kt685-logs/step-clippy-kernel.log`).
- Mọi `-D warnings` do tổ hợp mới lộ ra đã vá bằng `#[cfg(test)]`/`#[cfg(feature)]` **đúng chỗ**
  hoặc xoá khi thật thừa: hằng BAR chỉ test dùng; `PteFacts`, `ranges_*`, `snapshot_into`;
  `enter_loaded`, `USER_KERNEL_CTX`, `CoreVm` (không còn nơi dùng); `k5cap` (gate `all(ktest,core)`);
  `declare_interior_mutable_const` (đổi sang `const fn`); import/unused-mut/doc của suite; gate
  `product-*` cho `run_device_srv` và helper `proc_irq`. **Không** thêm `#[allow]`, **không** đổi
  hành vi ảnh, **không** thêm dependency, **không** nới ngưỡng.

## Số đo

```text scope=agent/JOURNAL/kt685-logs/counts.log
# kt685: luot_clippy=49 combos_kbin_riscv64=26 combos_plat_feature=13
# kt685: step exit=0 error_lines=0
# kt685: sum_all_s=484.92 step_wall_s=493.86
# kt685: check step_kernel_s=376.73 check_total_s=422.33
```

## Nhật ký

`agent/JOURNAL/kt685-matrix.md` — recon từng runner, bảng trước/sau, danh sách vá theo tệp, thời
gian từng nhóm, nợ; log kèm ở `agent/JOURNAL/kt685-logs/`.

## Nợ còn lại

- Không lint profile `--release` (runner build release; tập lint không phụ thuộc profile — nợ ghi
  ở comment bước cổng + journal).
- `product-fs`/`product-net` **đơn lẻ** của riscv64 không phải build nào của runner nên không có
  lượt riêng; chúng vào cổng qua `product-all`/`product-general`.
- `mut-*` vẫn do `test/mutants.toml` phủ, không thuộc ma trận clippy.
- Bước này là phần lớn thời gian `check`; muốn giảm phải chia target dir chạy song song (nợ, chưa làm).
