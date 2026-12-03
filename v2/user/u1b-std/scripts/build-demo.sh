#!/usr/bin/env bash
# SPDX-License-Identifier: MIT OR Apache-2.0
# **`KT-424c`** — dựng `u1b-demo.elf` cho U-mode riscv64 bằng **chính** crate này (cargo), rồi
# kiểm bằng disassembly 0 lệnh đặc quyền (`objdump-no-privileged.sh`).
#
# Vì sao không dựa `build.rs` của kernel: `KT-424c` bị **cấm** sửa `v2/kernel/**` và `v2/test/**`
# (Lead nối ảnh ở `KT-424`). Script này chỉ dùng đường **công khai**:
#
#   * linker script `v2/kernel/vifast-kbin-riscv64/init/init.ld` (đọc-only — cùng layout VA user
#     `0x4000_0000` mà kernel loader chấp nhận);
#   * `--cfg rt_alloc` để `vifast-urt`/`vifast-rt` biên dịch `alloc`/`PageSource`/`DmaBuf`;
#   * `--features demo` để bật `[[bin]] u1b-demo` (feature-gated nên `cargo test` host không kéo
#     `#[panic_handler]` của `vifast-rt` vào harness).
#
# Dùng:
#   bash v2/user/u1b-std/scripts/build-demo.sh          # build + objdump
#   U1B_SKIP_OBJDUMP=1 bash …/build-demo.sh             # chỉ build
set -u

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
CRATE="$(cd "$HERE/.." && pwd)"
REPO="$(cd "$CRATE/../../.." && pwd)"
TARGET="riscv64gc-unknown-none-elf"
LDS="$REPO/v2/kernel/vifast-kbin-riscv64/init/init.ld"

export PATH="$HOME/.cargo/bin:/opt/homebrew/bin:/usr/local/bin:$PATH"
CARGO="${CARGO:-cargo}"

[ -f "$LDS" ] || { echo "# u1b-build: thieu linker script $LDS" >&2; exit 2; }
TARGET_DIR="${CARGO_TARGET_DIR:-$CRATE/target}"
export CARGO_TARGET_DIR="$TARGET_DIR"
# `-C link-arg` chỉ có tác dụng ở lượt biên dịch bin; rlib bỏ qua (an toàn khi áp cho mọi crate).
export RUSTFLAGS="--cfg rt_alloc --check-cfg=cfg(rt_alloc) -C link-arg=-T$LDS ${RUSTFLAGS:-}"

# Profile ảnh PoC: crate là **member** của workspace `v2/user` ⇒ `[profile.release]` trong
# `u1b-std/Cargo.toml` bị cargo bỏ qua ("profiles for the non root package will be ignored").
# Cấu hình phải nằm ở workspace root — hoặc ở đây, bằng `--config` (không sửa `v2/user/Cargo.toml`
# theo phạm vi task). Giữ đúng giá trị đã đo khi crate còn `[workspace]` rỗng: `opt-level="z"`
# + LTO + 1 codegen unit ⇒ ảnh ≤ 6 trang mapping (`MAX_MAPPINGS = 64`, shell+fs U-mode giữ 56).
PROFILE_FLAGS=(
    --config 'profile.release.panic="abort"'
    --config 'profile.release.opt-level="z"'
    --config 'profile.release.lto=true'
    --config 'profile.release.codegen-units=1'
    --config 'profile.release.debug=0'
)

echo "# u1b-build: crate=$CRATE target=$TARGET lds=$LDS"
"$CARGO" build \
    --manifest-path "$CRATE/Cargo.toml" \
    --target "$TARGET" \
    --release \
    --features demo \
    --bin u1b-demo \
    "${PROFILE_FLAGS[@]}" || exit 1

ELF="$TARGET_DIR/$TARGET/release/u1b-demo"
[ -f "$ELF" ] || { echo "# u1b-build: khong thay $ELF" >&2; exit 1; }
if [ "${U1B_SKIP_OBJDUMP:-0}" != "1" ]; then
    bash "$CRATE/scripts/objdump-no-privileged.sh" "$ELF" || exit 1
fi

# **Giới hạn thật của ảnh**: `shell::MAX_RUN_BYTES = 40 KiB` (`v2/user/programs/shell.rs:132`) —
# `run /u1b-demo.elf` đọc cả tệp vào **một** Frame. ELF debug có `.symtab`/`.strtab` (~130 KiB)
# nên phải `--strip-all` (không đổi byte mã); giữ bản `.unstripped` cạnh đó để đối chiếu.
STRIP=""
if command -v llvm-strip >/dev/null 2>&1; then
    STRIP="$(command -v llvm-strip)"
elif [ -x "$HOME/.rustup/toolchains/stable-aarch64-apple-darwin/lib/rustlib/aarch64-apple-darwin/bin/llvm-strip" ]; then
    STRIP="$HOME/.rustup/toolchains/stable-aarch64-apple-darwin/lib/rustlib/aarch64-apple-darwin/bin/llvm-strip"
fi
[ -n "$STRIP" ] || { echo "# u1b-build: khong thay llvm-strip" >&2; exit 1; }
cp -f "$ELF" "$ELF.unstripped" || exit 1
"$STRIP" --strip-all "$ELF" || exit 1
BYTES=$(wc -c <"$ELF" | tr -d ' ')
LIMIT=$((40 * 1024))
echo "# u1b-build: elf=$ELF bytes=$BYTES stripped=1 limit=$LIMIT"
if [ "$BYTES" -gt "$LIMIT" ]; then
    echo "# u1b-build: ELF > MAX_RUN_BYTES ($BYTES > $LIMIT) — shell 'run' se tu choi" >&2
    exit 1
fi
# Bản stripped phải vẫn 0 lệnh đặc quyền (kiểm lại trên **đúng** tệp sẽ chạy).
bash "$CRATE/scripts/objdump-no-privileged.sh" "$ELF" || exit 1
