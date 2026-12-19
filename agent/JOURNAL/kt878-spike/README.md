# KT-878 — mã spike ViFastKey `no_std` (không phải mã sản phẩm)

Thư mục này tái lập các số đo trong [`../kt878-vifastkey-spike-20261219.md`](../kt878-vifastkey-spike-20261219.md).
Nó **không** là thành viên workspace sản phẩm, **không** thêm dependency vào `Cargo.toml` gốc,
và **không** sửa upstream ViFastKey. Không commit `target/`.

## Nguồn và điều kiện

- Source engine: checkout ViFastKey cục bộ, sibling của ViFastOs/worktree:
  `../../../../ViFastKey/rust/crates/{vfk-core,vi-syllable}` (đường dẫn tương đối từ thư mục này).
  Pin đã đo: ViFastKey `35d03246d99a794ac5272fd56f690675bac784e5` (`v0.1.3`, `MIT OR Apache-2.0`).
- Toolchain: Rust `1.100.0` (cùng toolchain guest; `rust-toolchain.toml` trong thư mục này).
  Target cần: `aarch64-apple-darwin` (host harness), `riscv64gc-unknown-none-elf` (guest size),
  `aarch64-unknown-none`, `x86_64-unknown-none`.
- Cargo cache offline cần: `arrayvec 0.7.8`, `unicode-normalization 0.1.26`, `tinyvec 1.13.3`,
  `spin 0.12.3`; riêng `host` còn dùng `serde_json` (chỉ harness đọc `conformance/core.jsonl`).
- Không chạy QEMU/T2. Mọi số đo là host (aarch64 macOS) hoặc build static cho guest target;
  heap "guest allocator" là mô phỏng allocator free-list thật của ViFastOs trên host.

Chạy tại chỗ nhưng đặt `CARGO_TARGET_DIR` ra `/tmp` để không sinh `target/` trong worktree:

```bash
cd agent/JOURNAL/kt878-spike
export PATH="$HOME/.cargo/bin:$PATH"
```

## 1) Heap + conformance + stack (host, engine cấu hình `no_std`, không std)

```bash
CARGO_TARGET_DIR=/tmp/kt878-spike-target cargo +1.100.0 build --release --offline \
    --target aarch64-apple-darwin -p kt878-host
/tmp/kt878-spike-target/aarch64-apple-darwin/release/kt878-host \
    ../../../../ViFastKey/rust/conformance/core.jsonl        # mặc định cũng trỏ file này
/tmp/kt878-spike-target/aarch64-apple-darwin/release/kt878-host --tables-only
/tmp/kt878-spike-target/aarch64-apple-darwin/release/kt878-host --no-spell
/tmp/kt878-spike-target/aarch64-apple-darwin/release/kt878-host --stack
```

`host/src/main.rs` dùng `Counting` global allocator (System) để đếm byte yêu cầu/đỉnh/live
và chạy 10.404 vector Telex+VNI của `conformance/core.jsonl` qua cả `transform_str` và
`Composer`. `--stack` là stack painting xấp xỉ trên thread 512 KiB (cộng 512 B biên).

## 2) Code size cho guest target (rlib `opt-level=z`, ELF cuối `opt-level=1`, `panic=abort`)

```bash
CARGO_TARGET_DIR=/tmp/kt878-spike-target cargo +1.100.0 build --release --offline \
    --target riscv64gc-unknown-none-elf -p kt878-guest -p kt878-baseline
LLVM="$HOME/.rustup/toolchains/1.100.0-aarch64-apple-darwin/lib/rustlib/aarch64-apple-darwin/bin"
"$LLVM/llvm-size" -A /tmp/kt878-spike-target/riscv64gc-unknown-none-elf/release/kt878-guest
"$LLVM/llvm-size" -A /tmp/kt878-spike-target/riscv64gc-unknown-none-elf/release/kt878-baseline
```

`kt878-guest` gọi `Composer::new/push/result/raw/pop`, `transform_str`, `diff` với `TELEX`/`VNI`
và một bump allocator 64 KiB (giống arena trong `.bss` của guest). `kt878-baseline` cùng harness
nhưng không gọi engine — chênh lệch ELF là chi phí engine + dependency. Đo từng rlib:
các `libvfk_core-*.rlib`, `libvi_syllable-*.rlib`, `libunicode_normalization-*.rlib`,
`libarrayvec-*.rlib`, `libspin-*.rlib`, `libtinyvec-*.rlib` nằm dưới
`target/riscv64gc-unknown-none-elf/release/build/<crate>/<hash>/out/`; `llvm-size -A` trên rlib
in từng section (bỏ member `.rmeta`).

Stack tĩnh (`.stack_sizes`) của guest target:

```bash
RUSTC_BOOTSTRAP=1 RUSTFLAGS="-Z emit-stack-sizes" CARGO_TARGET_DIR=/tmp/kt878-stack-target \
    cargo +1.100.0 build --release --offline --target riscv64gc-unknown-none-elf -p kt878-guest
"$LLVM/llvm-readobj" --stack-sizes /tmp/kt878-stack-target/riscv64gc-unknown-none-elf/release/kt878-guest
```

## 3) Chạy engine trên allocator free-list thật của guest (64 KiB desktop)

```bash
RUSTFLAGS="--cfg rt_freelist" CARGO_TARGET_DIR=/tmp/kt878-spike-target-alloc \
    cargo +1.100.0 build --release --offline -p kt878-allocsim
KT878_HEAP_CAP=65536 /tmp/kt878-spike-target-alloc/release/kt878-allocsim
KT878_HEAP_CAP=114688 /tmp/kt878-spike-target-alloc/release/kt878-allocsim
KT878_HEAP_CAP=65536 /tmp/kt878-spike-target-alloc/release/kt878-allocsim --sim 15184
```

`allocsim` include trực tiếp `../../../../../user/runtime/freelist.rs` của worktree (cần chạy
trong cây này; không copy thư mục sang chỗ khác). `KT878_HEAP_CAP` đặt dung lượng arena (mặc
định 65536 B; tối đa 262144 B). Khi hết 64 KiB, harness ghi đếm `FAILS`/`spill_*` và dùng
`System` để tiếp tục đo; trong guest thật, `heap::alloc` fail-closed in dòng `alloc fail` rồi
`Exit(95)` chứ không spill.

## Ghi chú

- `host` phụ thuộc `serde_json` chỉ để so khớp `core.jsonl`; engine (`vfk-core`/`vi-syllable`)
  luôn được build `default-features = false` (không std/serde/charset/emoji).
- Không có thay đổi nào ở `Cargo.toml` sản phẩm hay upstream ViFastKey.
