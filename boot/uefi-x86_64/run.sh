#!/usr/bin/env bash
# SPDX-License-Identifier: MIT OR Apache-2.0
# KT-414 + **KT-461** — build + chạy lặp lại được boot stub UEFI x86_64 dưới OVMF (QEMU).
#
# **KT-461** nối bước nhảy kernel thật: ca xanh nạp `\EFI\VIFAST\KERNEL.ELF` (`EM_X86_64`,
# liên kết `0x0040_0000`), đặt `UefiHandoffV1` trên trang **reserved**, `ExitBootServices`, rồi
# nhảy **sysv64** vào `e_entry` (`rdi = handoff_pa`). Kernel in
# `# uefi kernel: source=uefi n_ram=… rsdp=0x… ok=1` rồi thoát QEMU. Ca âm mới
# (`--corrupt-handoff`) lật 1 bit checksum **sau** verify của stub ⇒ kernel phải fail-closed
# `bad-checksum`.
#
# Cách dùng:
#   bash run.sh --all-cases       # TẤT CẢ ca: 2 xanh (kernel + corrupt) + 8 ca âm bảng nhớ +
#                                 # chứng minh đỏ-trước (naive)
#   bash run.sh --positive        # ca xanh: nạp kernel + nhảy e_entry thật
#   bash run.sh --product         # **Q-9**: nạp ảnh sản phẩm-shell → hạ protected mode 32-bit →
#                                 #         shell> → help/echo/ps/exit; đòi halt sạch (rc 0)
#   bash run.sh --corrupt-handoff # ca âm checksum: kernel fail-closed bad-checksum
#   bash run.sh --fault <tên>     # một ca âm bảng nhớ (desc-size|desc-version|map-size|
#                                 #              map-empty|bad-type|bad-page|bad-attr|no-usable)
#   bash run.sh --naive-fault <tên>  # bản "trước khi vá" + tiêm lỗi ⇒ phải VẪN xanh (đỏ-trước)
#
# Đầu ra: `logs/<tag>/{serial.log,debug.log,qemu.out,rc,vars.fd}` + rc của script.
# Log serial chứa cả ANSI của UEFI Shell; các dòng bằng chứng bắt đầu bằng `# uefi:` / `# bootinfo:`
# (bằng chứng của **kernel** sau khi nhảy nằm trên COM1 nên cũng vào `serial.log`).
#
# Mã thoát QEMU (`-device isa-debug-exit`, iobase mặc định 0x501): rc = (val<<1)|1
#   33 = 0x10 xanh đường cũ (chỉ ExitBootServices) · 65 = 0x20 fail-closed bảng nhớ ·
#   67 = 0x21 EBS lỗi · **35 = 0x11 kernel UEFI xanh** · **69 = 0x22 kernel fail-closed** ·
#   **71 = 0x23 lỗi nạp kernel** · **73 = 0x24 lỗi hạ protected mode** (ca `--product`).
#   rc=124 = watchdog của script (KHÔNG phải kết quả đo hợp lệ).
#
# Yêu cầu môi trường: có `qemu-system-x86_64` + OVMF của Homebrew; KHÔNG cần mạng.
# Toolchain: **ghim `1.100.0`** (D2-260 mục 4 — KT-414b bỏ fallback `stable` của KT-414; target
# `x86_64-unknown-uefi` đã cài cho toolchain ghim trên máy đo). Script **không** cài gì từ mạng và
# **fail-closed** nếu thiếu rust-std cho target.
set -uo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
QEMU="${QEMU:-qemu-system-x86_64}"
TRIPLE="x86_64-unknown-uefi"
CARGO_BIN="${CARGO_BIN:-cargo}"
TOOLCHAIN="${VIFAST_UEFI_TOOLCHAIN:-1.100.0}"
TIMEOUT="${VIFAST_UEFI_TIMEOUT:-180}"
# **`KT-819`** — firmware: biến môi trường `VIFAST_UEFI_CODE_FD`/`VIFAST_UEFI_VARS_FD` ưu tiên tuyệt đối;
# không đặt thì dò **cặp** code+vars có thật trên macOS (Homebrew) lẫn Linux (OVMF/edk2 ở `/usr/share`).
# Cặp phải **cùng nơi** (code/vars lệch bản ⇒ fail ở QEMU). Lý do: trước đây chỉ có một đường dẫn
# Homebrew ⇒ T2 bước 107 đỏ trên host Linux dù OVMF đã cài ở `/usr/share/OVMF`.
CODE_FD="${VIFAST_UEFI_CODE_FD:-}"
VARS_FD="${VIFAST_UEFI_VARS_FD:-}"
FW_TRIED=""
if [ -z "$CODE_FD" ] || [ -z "$VARS_FD" ]; then
    for pair in \
        "/opt/homebrew/share/qemu/edk2-x86_64-code.fd:/opt/homebrew/share/qemu/edk2-i386-vars.fd" \
        "/usr/local/share/qemu/edk2-x86_64-code.fd:/usr/local/share/qemu/edk2-i386-vars.fd" \
        "/usr/share/OVMF/OVMF_CODE.fd:/usr/share/OVMF/OVMF_VARS.fd" \
        "/usr/share/OVMF/OVMF_CODE_4M.fd:/usr/share/OVMF/OVMF_VARS_4M.fd" \
        "/usr/share/qemu/edk2-x86_64-code.fd:/usr/share/qemu/edk2-i386-vars.fd"; do
        _c="${pair%%:*}"; _v="${pair#*:}"
        FW_TRIED="$FW_TRIED $_c"
        if [ -r "$_c" ] && [ -r "$_v" ]; then
            CODE_FD="${CODE_FD:-$_c}"
            VARS_FD="${VARS_FD:-$_v}"
            break
        fi
    done
fi
# Tôn trọng `CARGO_TARGET_DIR` của môi trường (máy đo dùng thư mục target dùng chung của slot);
# mặc định `target/` của crate (đã gitignore).
TDIR_ROOT="${CARGO_TARGET_DIR:-$HERE/target}"
ESP="$TDIR_ROOT/esp"
LOGS="$HERE/logs"
# **KT-461** — ảnh kernel UEFI (`linker-uefi.ld`, base 0x0040_0000) + đường dẫn trên ESP.
KERNEL_MANIFEST="$HERE/../../kernel/Cargo.toml"
KERNEL_TARGET="x86_64-unknown-none"
KERNEL_ELF="$TDIR_ROOT/kernel/$KERNEL_TARGET/release/vifast-kbin-x86_64-uefi"
KERNEL_BUILT=0
KERNEL_ESP_PATH="EFI/VIFAST/KERNEL.ELF"
# **Q-9** — chế độ **ảnh sản phẩm** (`--features product-shell`): cùng `KERNEL_ESP_PATH`, nhưng
# ảnh liên kết ở `0x0010_0000` với entry `_start` **32-bit**; stub hạ Long Mode rồi nhảy.
KERNEL_FEATURES_PRODUCT="product-shell"

# Tên lỗi tiêm → mã lỗi **có tên** mà app phải in (khớp `src/memmap.rs`).
# (bash 3.2 của macOS không có mảng kết hợp, nên dùng hàm `case`.)
fault_err() {
    case "$1" in
        desc-size) printf 'map-desc-size' ;;
        desc-version) printf 'map-desc-version' ;;
        map-size) printf 'map-size' ;;
        map-empty) printf 'map-empty' ;;
        bad-type) printf 'map-bad-type' ;;
        bad-page) printf 'map-bad-region' ;;
        bad-attr) printf 'map-bad-attribute' ;;
        # **D2-260** — bảng nhớ **hợp lệ theo UEFI** nhưng không còn vùng RAM usable nào:
        # `memmap::validate` xanh, `BootInfo::validate` (nguồn `Uefi`) fail-closed `missing-memory`.
        no-usable) printf 'missing-memory' ;;
        *) printf '' ;;
    esac
}

FAULTS="desc-size desc-version map-size map-empty bad-type bad-page bad-attr no-usable"

die() {
    echo "FAIL: $*" >&2
    exit 1
}

need_env() {
    command -v "$QEMU" >/dev/null 2>&1 || die "thiếu $QEMU"
    command -v "$CARGO_BIN" >/dev/null 2>&1 || die "thiếu $CARGO_BIN"
    [ -r "$CODE_FD" ] || die "thiếu firmware OVMF code: ${CODE_FD:-<chưa đặt>} (đã dò:$FW_TRIED) — đặt VIFAST_UEFI_CODE_FD + VIFAST_UEFI_VARS_FD — TỪ CHỐI ĐO (không PASS)"
    [ -r "$VARS_FD" ] || die "thiếu firmware OVMF vars: ${VARS_FD:-<chưa đặt>} (đã dò:$FW_TRIED) — đặt VIFAST_UEFI_CODE_FD + VIFAST_UEFI_VARS_FD — TỪ CHỐI ĐO (không PASS)"
    [ -n "$(fault_err "${1:-}")" ] || [ -z "${1:-}" ] || die "fault lạ: $1"
    need_target
    need_kernel_target
}

# **KT-461** — fail-closed nếu toolchain ghim không có rust-std cho `x86_64-unknown-none`
# (ảnh kernel UEFI). Không build từ mạng.
need_kernel_target() {
    local sysroot
    sysroot="$(rustc +"$TOOLCHAIN" --print sysroot 2>/dev/null)" ||
        die "không có toolchain '$TOOLCHAIN' — TỪ CHỐI ĐO (không PASS)"
    [ -d "$sysroot/lib/rustlib/$KERNEL_TARGET/lib" ] ||
        die "toolchain $TOOLCHAIN thiếu rust-std cho $KERNEL_TARGET — TỪ CHỐI ĐO"
}

# Fail-closed nếu toolchain ghim **không** có rust-std cho target UEFI x86_64: build lỗi mạng hay
# rc=124 (watchdog) đều là kết quả **không hợp lệ**, nên từ chối đo ngay.
need_target() {
    local sysroot
    sysroot="$(rustc +"$TOOLCHAIN" --print sysroot 2>/dev/null)" ||
        die "không có toolchain '$TOOLCHAIN' — TỪ CHỐI ĐO (không PASS)"
    [ -d "$sysroot/lib/rustlib/$TRIPLE/lib" ] ||
        die "toolchain $TOOLCHAIN thiếu rust-std cho $TRIPLE — chạy 'rustup target add $TRIPLE --toolchain $TOOLCHAIN' trên máy đo (KHÔNG cài mạng trong task); TỪ CHỐI ĐO"
}

# **KT-461** — build ảnh kernel UEFI **một lần** (ảnh dùng chung cho mọi ca; ca âm bảng nhớ
# không nạp kernel nên không cần). Đường `-kernel`/`linker.ld` không bị chạm.
build_kernel() {
    [ "$KERNEL_BUILT" = 1 ] && return 0
    local log="$TDIR_ROOT/build-kernel.log"
    mkdir -p "$TDIR_ROOT"
    echo "--- build kernel UEFI ($KERNEL_TARGET, linker-uefi.ld)"
    RUSTUP_TOOLCHAIN="$TOOLCHAIN" CARGO_TARGET_DIR="$TDIR_ROOT/kernel" \
        "$CARGO_BIN" build --release --target "$KERNEL_TARGET" \
        --manifest-path "$KERNEL_MANIFEST" -p vifast-kbin-x86_64 \
        --bin vifast-kbin-x86_64-uefi --features uefi-entry >"$log" 2>&1 ||
        { tail -20 "$log" >&2; die "build kernel UEFI"; }
    [ -f "$KERNEL_ELF" ] || die "build kernel: không thấy $KERNEL_ELF"
    KERNEL_BUILT=1
}

# **Q-9** — build ảnh **sản phẩm-shell** `x86_64` một lần cho ca `--product`.
KERNEL_PRODUCT_ELF="$TDIR_ROOT/kernel-product/$KERNEL_TARGET/release/vifast-kbin-x86_64"
build_kernel_product() {
    [ -f "$KERNEL_PRODUCT_ELF" ] && return 0
    local log="$TDIR_ROOT/build-kernel-product.log"
    mkdir -p "$TDIR_ROOT"
    echo "--- build kernel sản phẩm ($KERNEL_TARGET, --features $KERNEL_FEATURES_PRODUCT)"
    RUSTUP_TOOLCHAIN="$TOOLCHAIN" CARGO_TARGET_DIR="$TDIR_ROOT/kernel-product" \
        "$CARGO_BIN" build --release --target "$KERNEL_TARGET" \
        --manifest-path "$KERNEL_MANIFEST" -p vifast-kbin-x86_64 \
        --features "$KERNEL_FEATURES_PRODUCT" >"$log" 2>&1 ||
        { tail -20 "$log" >&2; die "build kernel sản phẩm"; }
    [ -f "$KERNEL_PRODUCT_ELF" ] || die "build kernel: không thấy $KERNEL_PRODUCT_ELF"
}

# build <tag> <fault> <naive 0|1> <corrupt 0|1> — dựng ảnh .efi + ESP (VVFAT) cho lần chạy kế.
build() {
    local tag="$1" fault="$2" naive="$3" corrupt="$4" tdir="$TDIR_ROOT/selftest/$tag"
    local log="$TDIR_ROOT/build-$tag.log"
    mkdir -p "$TDIR_ROOT" "$ESP/EFI/BOOT" "$ESP/EFI/VIFAST"
    echo "--- build $tag (fault='$fault' naive=$naive corrupt=$corrupt)"
    VIFAST_UEFI_FAULT="$fault" VIFAST_UEFI_NAIVE="$naive" VIFAST_UEFI_CORRUPT_HANDOFF="$corrupt" \
        RUSTUP_TOOLCHAIN="$TOOLCHAIN" CARGO_TARGET_DIR="$tdir" \
        "$CARGO_BIN" build --release --target "$TRIPLE" --features uefi-image \
        --manifest-path "$HERE/Cargo.toml" >"$log" 2>&1 ||
        { tail -20 "$log" >&2; die "build $tag"; }
    local efi="$tdir/$TRIPLE/release/vifast-boot-x86_64.efi"
    [ -f "$efi" ] || die "build $tag: không thấy $efi"
    cp -f "$efi" "$ESP/EFI/BOOT/BOOTX64.EFI"
    # **KT-461** — chỉ ca có nạp kernel mới cần tệp này; ca âm bảng nhớ thoát **trước** bước nạp.
    if [ -f "$KERNEL_ELF" ]; then
        cp -f "$KERNEL_ELF" "$ESP/$KERNEL_ESP_PATH"
    fi
    # OVMF (edk2-x86_64-code.fd của QEMU 11) KHÔNG tự boot removable media ở đây: BDS vào
    # `EFI Internal Shell`. Shell tự chạy `startup.nsh` ở FS0 (VVFAT của ta) ⇒ chạy app.
    printf '\\EFI\\BOOT\\BOOTX64.EFI\r\n' >"$ESP/startup.nsh"
}

# **Q-9** — dựng ảnh `.efi` **chế độ sản phẩm** (`VIFAST_UEFI_PRODUCT=1`) + ESP có
# `\EFI\VIFAST\KERNEL.ELF` = ảnh sản phẩm-shell.
build_product() {
    local tdir="$TDIR_ROOT/selftest/product" log="$TDIR_ROOT/build-product.log"
    build_kernel_product
    mkdir -p "$TDIR_ROOT" "$ESP/EFI/BOOT" "$ESP/EFI/VIFAST"
    echo "--- build product (VIFAST_UEFI_PRODUCT=1)"
    VIFAST_UEFI_PRODUCT=1 \
        RUSTUP_TOOLCHAIN="$TOOLCHAIN" CARGO_TARGET_DIR="$tdir" \
        "$CARGO_BIN" build --release --target "$TRIPLE" --features uefi-image \
        --manifest-path "$HERE/Cargo.toml" >"$log" 2>&1 ||
        { tail -20 "$log" >&2; die "build product"; }
    local efi="$tdir/$TRIPLE/release/vifast-boot-x86_64.efi"
    [ -f "$efi" ] || die "build product: không thấy $efi"
    cp -f "$efi" "$ESP/EFI/BOOT/BOOTX64.EFI"
    cp -f "$KERNEL_PRODUCT_ELF" "$ESP/$KERNEL_ESP_PATH"
    printf '\\EFI\\BOOT\\BOOTX64.EFI\r\n' >"$ESP/startup.nsh"
}

# run_case <tag> — chạy QEMU, ghi log, in rc (124 = watchdog: KHÔNG hợp lệ).
run_case() {
    local tag="$1" dir="$LOGS/$tag" pid w rc
    rm -rf "$dir"
    mkdir -p "$dir"
    cp -f "$VARS_FD" "$dir/vars.fd" # vars phải ghi được ⇒ bản sao mỗi lần chạy
    "$QEMU" \
        -machine q35 -m 256 -smp 1 \
        -display none -monitor none \
        -serial file:"$dir/serial.log" \
        -debugcon file:"$dir/debug.log" \
        -device isa-debug-exit \
        -drive if=pflash,format=raw,readonly=on,file="$CODE_FD" \
        -drive if=pflash,format=raw,file="$dir/vars.fd" \
        -drive file=fat:rw:"$ESP",media=disk \
        -net none -no-reboot >"$dir/qemu.out" 2>&1 &
    pid=$!
    w=0
    while kill -0 "$pid" 2>/dev/null && [ "$w" -lt "$TIMEOUT" ]; do
        sleep 1
        w=$((w + 1))
    done
    if kill -0 "$pid" 2>/dev/null; then
        kill "$pid" 2>/dev/null
        wait "$pid" 2>/dev/null
        rc=124
    else
        wait "$pid"
        rc=$?
    fi
    printf '%s' "$rc" >"$dir/rc"
    printf '%s' "$rc"
}

# grep trên log serial (có ANSI của UEFI Shell, nên dùng -a; không neo đầu dòng).
has() { grep -aqE -e "$2" "$LOGS/$1/serial.log" 2>/dev/null; }
has_not() { ! has "$1" "$2"; }
dbg_has() { grep -aqE -e "$2" "$LOGS/$1/debug.log" 2>/dev/null; }

# expect <tag> <rc> <pattern...> — kiểm rc + các dòng bằng chứng bắt buộc; cộng điều kiện riêng.
expect() {
    local tag="$1" want="$2" pat rc ok=1
    shift 2
    rc="$(cat "$LOGS/$tag/rc" 2>/dev/null)"
    if [ "$rc" != "$want" ]; then
        echo "FAIL $tag: rc=$rc, muốn $want (xem logs/$tag/)" >&2
        ok=0
    fi
    for pat in "$@"; do
        if ! has "$tag" "$pat"; then
            echo "FAIL $tag: log thiếu /$pat/" >&2
            ok=0
        fi
    done
    [ "$ok" = 1 ]
}

# ---------------------------------------------------------------- ca

case_positive() {
    local tag=positive rc
    build_kernel
    build "$tag" "" 0 0
    rc="$(run_case "$tag")"
    # rc 35 = 0x11: **kernel** in bằng chứng rồi thoát QEMU (stub đã nhảy `e_entry` thật).
    expect "$tag" 35 \
        '# uefi: elf path=\\EFI\\VIFAST\\KERNEL.ELF machine=x86_64 entry=0x400000 segments=[0-9]+ load_pa=0x400000 span=0x[0-9a-f]+' \
        '# uefi: handoff page pa=0x[0-9a-f]+ pages=1 type=reserved' \
        '# bootinfo: v=1 arch=x86_64 source=uefi n_harts=1 boot_hart=0' \
        '# uefi: handoff reserved pa=0x[0-9a-f]+ bytes=352 pages=1 invariant=kernel-must-reserve-or-copy' \
        '# uefi: exitbootservices=attempt try=0 previous_key=0x[0-9a-f]+' \
        '# uefi kernel: entry=sysv64 handoff_pa=0x[0-9a-f]+ .* pg=1 lme=1 long=1' \
        '# uefi kernel: source=uefi n_ram=[0-9]+ rsdp=0x[0-9a-f]+ ok=1' \
        '# uefi kernel: bootinfo arch=x86_64 source=uefi n_harts=1 boot_hart=0' \
        || return 1
    # Sau `ExitBootServices`: bằng chứng trên **cổng debug QEMU** (ConOut đã chết).
    dbg_has "$tag" '# uefi: after-ebs=ok' || { echo "FAIL $tag: debugcon thiếu after-ebs=ok" >&2; return 1; }
    dbg_has "$tag" '# uefi: jump entry=0x400000 handoff_pa=0x[0-9a-f]+ abi=sysv64 mode=long64' ||
        { echo "FAIL $tag: debugcon thiếu dòng jump sysv64" >&2; return 1; }
    # Không được quay lại nhánh cũ (chỉ EBS rồi thoát 0x10) — rc đã là 35, nhưng kiểm thêm log.
    has_not "$tag" '# uefi kernel: fail-closed' ||
        { echo "FAIL $tag: kernel fail-closed trên ca xanh" >&2; return 1; }
    echo "PASS $tag (rc=$rc): nạp KERNEL.ELF (EM_X86_64), handoff trang reserved, EBS, nhảy sysv64 e_entry, kernel Long Mode ok=1"
}

# **KT-461 ca âm** — stub lật 1 bit checksum **sau** verify rồi vẫn nhảy; kernel phải fail-closed
# `bad-checksum` (không được chạy tiếp với bản ghi hỏng).
case_corrupt() {
    local tag=neg-corrupt-checksum rc
    build_kernel
    build "$tag" "" 0 1
    rc="$(run_case "$tag")"
    # rc 69 = 0x22: kernel từ chối bản ghi.
    expect "$tag" 69 \
        '# uefi: handoff verify=ok checksum=ok' \
        '# uefi: handoff corrupt=1 \(ca am: lat 1 bit checksum sau verify\)' \
        '# uefi kernel: fail-closed err=bad-checksum ok=0' \
        || return 1
    has_not "$tag" '# uefi kernel: source=uefi .* ok=1' ||
        { echo "FAIL $tag: kernel vẫn nhận bản ghi checksum hỏng" >&2; return 1; }
    dbg_has "$tag" '# uefi: jump entry=0x400000 handoff_pa=0x[0-9a-f]+ abi=sysv64 mode=long64' ||
        { echo "FAIL $tag: stub không nhảy (ca âm phải kiểm kernel, không phải stub)" >&2; return 1; }
    echo "PASS $tag (rc=$rc): kernel fail-closed bad-checksum ok=0 (không chạy với bản ghi hỏng)"
}

case_fault() { # <fault> [naive]
    local fault="$1" naive="${2:-0}" tag rc err
    if [ "$naive" = 1 ]; then tag="naive-$fault"; else tag="neg-$fault"; fi
    err="$(fault_err "$fault")"
    [ -n "$err" ] || die "fault lạ: $fault"
    build "$tag" "$fault" "$naive" 0
    rc="$(run_case "$tag")"
    if [ "$naive" = 1 ]; then
        # ĐỎ-TRƯỚC: bản chưa vá (bỏ kiểm) **vẫn xanh** dù bảng nhớ hỏng ⇒ phép kiểm ca âm có
        # giá trị. Đây là bằng chứng đỏ của "trước khi có fix".
        expect "$tag" 33 '# uefi: memmap=ok count=[0-9]+ naive=1' '# uefi: exitbootservices=attempt' ||
            { echo "FAIL $tag: bản naive KHÔNG xanh ⇒ ca âm không chứng minh được gì" >&2; return 1; }
        has_not "$tag" 'fail-closed' || { echo "FAIL $tag: bản naive lại fail-closed" >&2; return 1; }
        dbg_has "$tag" '# uefi: after-ebs=ok' || { echo "FAIL $tag: naive thiếu after-ebs=ok" >&2; return 1; }
        echo "RED-PROOF $tag: bảng nhớ hỏng + bản CHƯA VÁ vẫn ExitBootServices (rc=$rc) ⇒ ca âm bắt được lỗi thật"
    else
        expect "$tag" 65 \
            "# uefi: fail-closed err=$err " \
            "# uefi: memmap=FAIL err=$err exitbootservices=not-called" \
            || return 1
        has_not "$tag" '# uefi: handoff verify=ok' || { echo "FAIL $tag: vẫn bàn giao khi bảng nhớ hỏng" >&2; return 1; }
        has_not "$tag" '# uefi: exitbootservices=attempt' || { echo "FAIL $tag: vẫn gọi ExitBootServices" >&2; return 1; }
        dbg_has "$tag" '# uefi: fail-closed' || { echo "FAIL $tag: debugcon thiếu fail-closed" >&2; return 1; }
        echo "PASS $tag (rc=$rc): fail-closed err=$err, KHÔNG ExitBootServices"
    fi
}

# **Q-9** — boot ảnh **sản phẩm-shell** qua OVMF rồi **lái shell** bằng COM1 thật (FIFO làm
# stdin QEMU): chờ `shell>`, gõ `help` → `echo KT406` → `ps` → `exit`, chờ kernel halt sạch
# (ACPI shutdown ⇒ rc 0).
run_product_case() {
    local tag=product
    local dir="$LOGS/$tag" log="$LOGS/$tag/serial.log" fifo="$LOGS/$tag/stdin.fifo"
    local pid w rc=0 missing=0 re
    rm -rf "$dir"
    mkdir -p "$dir"
    cp -f "$VARS_FD" "$dir/vars.fd"
    rm -f "$fifo"
    mkfifo "$fifo" || die "không tạo được FIFO $fifo"
    : >"$log"
    "$QEMU" \
        -machine q35 -m 256 -smp 1 \
        -display none -monitor none \
        -serial stdio \
        -debugcon file:"$dir/debug.log" \
        -drive if=pflash,format=raw,readonly=on,file="$CODE_FD" \
        -drive if=pflash,format=raw,file="$dir/vars.fd" \
        -drive file=fat:rw:"$ESP",media=disk \
        -net none -no-reboot \
        <"$fifo" >"$log" 2>&1 &
    pid=$!
    exec 8>"$fifo"
    trap 'rm -f "${fifo:-}"' RETURN
    # 1) Chờ prompt của **khách** — poll 50 ms (shell có ngân sách `yield` hữu hạn khi ring rỗng).
    w=0
    while [ "$w" -lt $((TIMEOUT * 20)) ] && ! grep -aqE '^shell>' "$log"; do
        kill -0 "$pid" 2>/dev/null || break
        sleep 0.05
        w=$((w + 1))
    done
    if ! grep -aqE '^shell>' "$log"; then
        kill "$pid" 2>/dev/null
        wait "$pid" 2>/dev/null
        exec 8>&-
        rm -f "$fifo"
        echo "FAIL $tag: không thấy prompt 'shell>' (log $log)" >&2
        printf '124' >"$dir/rc"
        return 1
    fi
    # 2) Gõ ngay cả kịch bản rồi chờ **đúng** từng dòng bằng chứng của shell.
    printf 'help\necho KT406\nps\nexit\n' >&8
    wait_for() { # <regex> <giây>
        local re="$1" n=0 lim=$(($2 * 20))
        while [ "$n" -lt "$lim" ]; do
            grep -aqE "$re" "$log" && return 0
            kill -0 "$pid" 2>/dev/null || return 1
            sleep 0.05
            n=$((n + 1))
        done
        return 1
    }
    for re in '^# shell: help cmds=' '^# shell: echo KT406' '^# shell: ps n=' '^# shell: exit code=0'; do
        wait_for "$re" "$TIMEOUT" || {
            echo "FAIL $tag: thiếu bằng chứng /$re/ — log $log" >&2
            missing=1
        }
    done
    [ "$missing" = 0 ] || {
        kill "$pid" 2>/dev/null
        wait "$pid" 2>/dev/null
        exec 8>&-
        rm -f "$fifo"
        printf '1' >"$dir/rc"
        return 1
    }
    # 3) Chờ ảnh tự halt (Exit của shell → ACPI shutdown), hạn cứng.
    w=0
    while [ "$w" -lt "$TIMEOUT" ] && kill -0 "$pid" 2>/dev/null; do
        sleep 1
        w=$((w + 1))
    done
    if kill -0 "$pid" 2>/dev/null; then
        kill "$pid" 2>/dev/null
        wait "$pid" 2>/dev/null
        rc=124
    else
        wait "$pid"
        rc=$?
    fi
    exec 8>&-
    rm -f "$fifo"
    printf '%s' "$rc" >"$dir/rc"
    if [ "$rc" != 0 ]; then
        echo "FAIL $tag: rc=$rc (0 = kernel halt sạch; 124 = watchdog) — log $log" >&2
        return 1
    fi
    echo "PASS $tag (rc=$rc): OVMF nạp ảnh sản phẩm, ExitBootServices, hạ protected mode 32-bit → _start → shell> → help/echo/ps/exit → halt"
}

run_all_cases() {
    local fail=0 f
    case_positive || fail=1
    case_corrupt || fail=1
    for f in $FAULTS; do
        case_fault "$f" 0 || fail=1
    done
    # Chỉ cần MỘT ca đỏ-trước là đủ chứng minh bộ ca âm không rỗng; chạy 3 ca đại diện
    # (thêm `no-usable` — ca âm của `BootInfo::validate` theo nguồn `Uefi`, D2-260).
    case_fault desc-size 1 || fail=1
    case_fault bad-attr 1 || fail=1
    case_fault no-usable 1 || fail=1
    if [ "$fail" -ne 0 ]; then
        echo "SELFTEST: ĐỎ" >&2
        return 1
    fi
    echo "SELFTEST: XANH (1 xanh kernel + 1 âm checksum kernel + 8 âm bảng nhớ + 3 đỏ-trước)"
    return 0
}

main() {
    case "${1:-}" in
        -h | --help)
            sed -n '2,20p' "$0"
            return 0
            ;;
    esac
    need_env ""
    mkdir -p "$LOGS"
    case "${1:---all-cases}" in
        --all-cases)
            run_all_cases
            ;;
        --positive)
            case_positive
            ;;
        --product)
            build_product
            run_product_case
            ;;
        --corrupt-handoff)
            case_corrupt
            ;;
        --fault)
            [ $# -eq 2 ] || die "--fault cần đúng một tên: $FAULTS"
            need_env "$2"
            case_fault "$2" 0
            ;;
        --naive-fault)
            [ $# -eq 2 ] || die "--naive-fault cần đúng một tên: $FAULTS"
            need_env "$2"
            case_fault "$2" 1
            ;;
        *)
            die "tham số lạ: $1 (xem --help)"
            ;;
    esac
}

main "$@"
