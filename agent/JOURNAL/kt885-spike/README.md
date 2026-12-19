# KT-885 — harness `no_std` gọn cho ViFastKey (không phải mã sản phẩm)

Thư mục này tái lập số đo trong [`../kt885-vifastkey-engine-20261219.md`](../kt885-vifastkey-engine-20261219.md).
Đây là bản sao harness KT-878 (cùng phương pháp đo), đổi nguồn sang worktree upstream
`/Users/mps/dvchd/wt-vfk-kt885`, nhánh `kt885-no-std-slim` (base `35d03246…`, pin `71e1a68…`).
Thư mục **không** là thành viên workspace sản phẩm, **không** thêm dependency vào `Cargo.toml` gốc
ViFastOs và **không** sửa working tree chính của ViFastKey. Không commit `target/`.

## Nguồn và điều kiện

- Engine: `../../../../wt-vfk-kt885/rust/crates/{vfk-core,vi-syllable}` (đường dẫn tương đối).
  Pin: ViFastKey `71e1a68771bbead9c97e7c5111813085b9347b2a` (nhánh `kt885-no-std-slim`, commit cục
  bộ chưa push, nền `35d03246d99a794ac5272fd56f690675bac784e5`); license `MIT OR Apache-2.0`.
  Bản `no_std` không còn kéo `unicode-normalization`, `spin`, `tinyvec`; graph engine chỉ còn
  `vfk-core` + `arrayvec` + `vi-syllable` (`default-features = false`).
- Toolchain: Rust `1.100.0`; target `aarch64-apple-darwin` (host harness),
  `riscv64gc-unknown-none-elf`, `aarch64-unknown-none`, `x86_64-unknown-none` (guest).
- Cargo cache offline cần `arrayvec 0.7.8` và (chỉ harness host) `serde_json 1.0.154` + deps.
- Không chạy QEMU/T2. Heap "guest allocator" là mô phỏng trên host bằng allocator free-list thật
  của ViFastOs (`user/runtime/freelist.rs`); code size là chênh lệch section ELF `kt885-guest`
  so với `kt885-baseline` cùng harness.

## Lệnh

```bash
cd agent/JOURNAL/kt885-spike
export PATH="$HOME/.cargo/bin:$PATH"
T=/tmp/kt885-spike-target

# 1) Host: heap/conformance/stack (engine no_std)
CARGO_TARGET_DIR=$T cargo +1.100.0 build --release --offline \
    --target aarch64-apple-darwin -p kt885-host
$T/aarch64-apple-darwin/release/kt885-host ../../../../wt-vfk-kt885/rust/conformance/core.jsonl
$T/aarch64-apple-darwin/release/kt885-host --tables-only
$T/aarch64-apple-darwin/release/kt885-host --no-spell
$T/aarch64-apple-darwin/release/kt885-host --stack

# 2) Code size 3 target (rlib opt-level=z, ELF cuối opt-level=1, panic=abort, không LTO)
for t in riscv64gc-unknown-none-elf aarch64-unknown-none x86_64-unknown-none; do
  CARGO_TARGET_DIR=$T cargo +1.100.0 build --release --offline --target $t \
      -p kt885-guest -p kt885-baseline
done
LLVM="$HOME/.rustup/toolchains/1.100.0-aarch64-apple-darwin/lib/rustlib/aarch64-apple-darwin/bin"
"$LLVM/llvm-size" -A $T/riscv64gc-unknown-none-elf/release/kt885-guest
"$LLVM/llvm-size" -A $T/riscv64gc-unknown-none-elf/release/kt885-baseline

# 3) Allocator free-list thật của desktop (64 KiB mặc định; sweep/sims như KT-878)
RUSTFLAGS="--cfg rt_freelist" CARGO_TARGET_DIR=/tmp/kt885-spike-target-alloc \
    cargo +1.100.0 build --release --offline -p kt885-allocsim
KT885_HEAP_CAP=65536 /tmp/kt885-spike-target-alloc/release/kt885-allocsim
KT885_HEAP_CAP=65536 /tmp/kt885-spike-target-alloc/release/kt885-allocsim --sim 46718

# 4) Stack tĩnh riscv64
RUSTC_BOOTSTRAP=1 RUSTFLAGS="-Z emit-stack-sizes" CARGO_TARGET_DIR=/tmp/kt885-stack-target \
    cargo +1.100.0 build --release --offline --target riscv64gc-unknown-none-elf -p kt885-guest
"$LLVM/llvm-readobj" --stack-sizes /tmp/kt885-stack-target/riscv64gc-unknown-none-elf/release/kt885-guest
```

## Evidence

`evidence/` giữ log của lần đo cuối: `environment.txt`, `host-run.log`, `host-extra.log`,
`size.txt`, `allocsim-64k-full.log`, `allocsim-sweep.log`, `allocsim-sims.log`,
`stack-sizes-engine.txt`, `warnings-check.log`, `upstream-tests.log`.

Ghi chú: `kt885-host`, `kt885-guest`, `kt885-baseline`, `kt885-allocsim` chỉ là harness; không
phải dependency sản phẩm ViFastOs.
