<!-- SPDX-License-Identifier: MIT OR Apache-2.0 -->
# KT-684 — optional hoá dependency + bỏ `-A unused_crate_dependencies`

**Trạng thái**: DONE (Lead/Agent 0, `D2-343`). **Commit**: `4d7328fb`, merge `7c2ff87b`.
**Chi tiết + bảng lệnh/exit code**: [`agent/JOURNAL/kt-684-dep-optional.md`](../JOURNAL/kt-684-dep-optional.md).

- `vifast-scenario` → optional, bật bằng `dep:` trong `suite-base`; `vifast-idl` → optional,
  bật trong `suite-user`; xoá `vifast-abi` (không tham chiếu) khỏi manifest + đúng một dòng lock.
- Bỏ cờ `-A unused_crate_dependencies` ở hai lượt clippy kbin: cờ đó là **rustc**, không tắt
  cảnh báo manifest của Cargo; cách đúng là optional/dep-removal (đính chính report KT-680 §4 +
  cơ chế trong comment `steps_check.sh`).
- Không xoá `vifast-ring` (đang dùng thật ở cả hai crate) và không xoá `input-no-irq`
  (được dùng trong `cfg(not(...))`) — đính chính đề xuất cũ.
- Bằng chứng: `cargo metadata --locked --offline` xanh; `cargo check` các biến thể
  `suite-base`/`suite-user`/`product-shell`/`product-general`/`product-gpu-input` xanh;
  clippy mẫu không còn cảnh báo `unused dependency`; lock đổi đúng một dòng.
- Cảnh báo: sửa manifest đổi `# build: … inputs=`, nên **không** tái dùng sha ảnh cũ.
