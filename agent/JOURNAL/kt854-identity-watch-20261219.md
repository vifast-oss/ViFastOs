# KT-854 — sửa watch path build identity (`kernel/vifast-kbin-<arch>`) (U5.3, `D2-385`; 2026-12-19)

Trạng thái: **REVIEW** (merge `a24876d2`; chờ T2/nightly/soak cuối U5.3).
Nhánh `task/kt-854-identity-watch`: commit `328d0c7b` (1 tệp, +65/−10). Worktree sạch; 0 chạm
`agent/`, `spec/`, caller; `generated_socket.rs` watch của KT-852 giữ nguyên.

## Vì sao

`kernel/vifast-kbuild/src/identity.rs`: `identity_watch_paths(root, arch_crate)` watch
`root.join(arch_crate)` với `arch_crate = "vifast-kbin-<arch>"` (thiếu tiền tố `kernel/`) ⇒ đường
`<repo>/vifast-kbin-<arch>` không tồn tại ⇒ cargo `rerun-if-changed` đường không có ⇒ build script
chạy lại **mỗi lượt** (nợ ghi ở KT-852).

## Sửa

- Thêm `watch_rel_paths(arch_crate)` trả đường tương đối, crate ảnh là `kernel/<arch_crate>`;
  `identity_watch_paths` dùng nó, ghép `root`. Giữ chữ ký `build_identity(manifest_dir, arch_crate)`;
  3 caller `vifast-kbin-{riscv64,x86_64,aarch64}` không đổi.
- Test host mới `identity::tests::watch_paths_cover_arch_crate_under_kernel`: cả 3 arch có đường
  `kernel/vifast-kbin-<arch>` tồn tại thật, `identity_watch_paths` chứa đường tuyệt đối đó, không
  còn đường bogus. `cargo test --manifest-path kernel/vifast-kbuild/Cargo.toml`: 1 passed; 0 failed.

## Bằng chứng build (cùng lệnh, `CARGO_TARGET_DIR=…/target-task/kt854`, cwd = gốc worktree)

`cargo build --manifest-path kernel/Cargo.toml -p vifast-kbin-riscv64 --bin vifast-kbin-riscv64
--target riscv64gc-unknown-none-elf --release --features product-desktop`

- **Trước sửa (base `6ea0028a`)**: before-1 `Compiling vifast-kbin-riscv64` (33.73 s); before-2
  không chạm gì vẫn `Compiling vifast-kbin-riscv64` (29.82 s) — đỏ đúng lớp lỗi; stdout build
  script `cargo:rerun-if-changed=<root>/vifast-kbin-riscv64` (bogus, thư mục không tồn tại).
- **Sau sửa (`328d0c7b`)**: after-1 `Compiling vifast-kbuild`, `Compiling vifast-kbin-riscv64`
  (34.93 s, đổi identity.rs nên phải build 1 lần); after-2 (không lệnh git/chạm file giữa 2 lượt)
  **0 dòng `Compiling`**, `Finished ... in 0.03s`; stdout build script
  `cargo:rerun-if-changed=<root>/kernel/vifast-kbin-riscv64`, không còn đường bogus.
- **Không mất độ tươi**: `touch kernel/vifast-kbin-riscv64/src/main.rs` ⇒ after-3
  `Compiling vifast-kbin-riscv64` (32.35 s); image mtime cập nhật; `dirty=0`.
- `inputs` đổi `c34cd7bb474f8477` (base) → **`280531f8753fef87`** (`328d0c7b`, dirty=0) ⇒ lead chạy
  lại `check`/T2/nightly/soak.

## Kiểm khác

`cargo fmt --check` 3 manifest rc=0; `./bin/vifast rules` PASS. Clippy: `vifast-kbuild` là workspace
riêng (không nằm trong matrix clippy kernel của cổng); chạy tay `--all-targets -D warnings` đỏ do
lỗi có sẵn `clippy::too_many_arguments` tại `compile.rs:136` (ngoài phạm vi KT-854); với
`-A clippy::too_many_arguments` thì xanh, 0 warning từ `identity.rs`.

## Giới hạn / nợ

- Chỉ build lại ảnh **riscv64**; x86_64/aarch64 dùng chung hàm + test host xác nhận path 3 arch.
- Lỗi clippy có sẵn của `vifast-kbuild` (`compile.rs:136`) ngoài phạm vi; chưa sửa.
- Không chạy `gate --fast`/`nightly`/full `check` trong nhánh (lead chạy sau merge).
