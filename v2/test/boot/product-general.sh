#!/usr/bin/env bash
# SPDX-License-Identifier: MIT OR Apache-2.0
# **`KT-449`** (`D2-314`) — runner QEMU cho ảnh **`product-general`**
# (`Machine<UntypedStore, NoopObserver>` trong NOLOAD `.corespace`) trên riscv64.
#
# # Vì sao có runner riêng
#
# Ảnh `product-all` (Mission, `StaticStore` `181.424 B`) **không thể** giữ `netsrv` sống cùng
# `fs_qemu` + ảnh `exec`: bảng VM Mission chỉ có **64** ô mapping (`D2-304`), nên `netsrv` buộc
# phải `unregister`/`Exit` trước `fs_qemu` (`KT-436b`). `product-general` dùng **cùng** thân động
# cơ `Machine<S, O>` (`KT-410`/`KT-448`) với bảng `UntypedStore` (`GENERAL_MAX_MAPPINGS = 256`,
# `GENERAL_MAX_UNTYPEDS = 16`) và **giữ** `netsrv` sống tới halt. Runner này chấm đúng **bằng
# chứng** đó trên QEMU thật:
#
#   1. `# net: daemon=1 keepalive=1 unregister=0` + `# product halt net: u-mode_exit=-1` — `netsrv`
#      **không** thoát trước `fs_qemu` (điều Mission cấm);
#   2. `# fs: mount ok` — FS U-mode (`fs_qemu`) đã mount;
#   3. `# vishell: script path=…` + `# bigfile: write=4096 read=4096 match=1 … ok=1` — ảnh `exec`
#      chạy thật (`vishell` rồi `vishell run /bigfile.elf`, tệp 4 KiB qua `fs.vidl`);
#   4. **sau** cả ba: `# ns: lookup name=net ok=1` (client `ns.vidl` trong `bigfile` xác nhận
#      `status=OK` + reply cap) — tức `namesrv` vẫn giữ tên `net` của `netsrv` **đang sống**;
#   5. `# general: model=machine_untyped bytes=<size> mappings_peak=<n> untypeds=<u> ok=1` với
#      `n > vifast_core::vm::MAX_MAPPINGS = 64` (đỉnh mapping vượt trần Mission).
#
# # Ca âm (mặc định chạy, không cờ)
#
#   * `--negative no-net`: **cùng** ảnh, KHÔNG `-netdev` ⇒ `netsrv` in `# net: no device` rồi
#     `Exit` (không tên `net`), `bigfile` tra tên thất bại **có tên** và boot **kết thúc** với
#     `# general: … ok=0` — không treo, không `PANIC`.
#   * `--negative order-selftest`: **0 QEMU** — dời dòng `# ns: lookup name=net ok=1` lên **trước**
#     `# fs: mount ok` rồi đòi checker ĐỎ đúng lý do thứ tự (chứng minh phép kiểm thứ tự **có
#     răng**, không phải grep suông).
#
# Dùng:
#   bash v2/test/boot/product-general.sh [--no-build] [--image <ELF>]
#                                        [--negative no-net|order-selftest] [--print-logdir] [--help]
#
# Exit: 0 = mọi phép kiểm xanh; 1 = có phép kiểm đỏ; 2 = lỗi môi trường/cấu hình.
set -u

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# shellcheck source=../../bin/lib/os-root.sh
. "$HERE/../../bin/lib/os-root.sh"
os_root_init "$HERE"
V2_ROOT="$OS_SRC"
REPO_ROOT="$OS_ROOT"
# shellcheck source=/dev/null
. "$HERE/lib/env.sh"
export PATH="$HOME/.cargo/bin:/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin:$PATH"
TARGET="riscv64gc-unknown-none-elf"
TD="${CARGO_TARGET_DIR:-$V2_ROOT/kernel/target}"
IMG_DIR="$TD/$TARGET/release"
ELFS="$IMG_DIR/user-elfs"
IMAGE="${KT449_IMAGE:-$IMG_DIR/vifast-kbin-riscv64}"
BUILD=1
NEG=""
LOGDIR="${KT449_LOGDIR:-$(v2_env_logdir kt449-product-general KT449_LOGDIR)}"
FSUTIL="${KT449_FSUTIL:-$TD/release/vifast-fsutil}"
# Thư mục target **riêng** cho bigfile của ảnh General (bản Mission do `vishell.sh` dựng
# **không** bật feature ⇒ hai artefact không giẫm nhau giữa các cổng chạy song song).
BIG_TD="${KT449_BIG_TD:-$TD/kt449-bigfile}"
BIG_ELF="$LOGDIR/bigfile.elf"
QEMU=""
SBI=""
TIMEOUT_DS=1200 # 120 s: DHCP + FS mount + vishell + bigfile + lookup (đo ~30 s)
READY_DS=300
CHECKS=0
FAILS=0

die() {
    echo "product-general.sh: $*" >&2
    exit 2
}
bad() {
    FAILS=$((FAILS + 1))
    echo "not ok $((CHECKS + 1)) - $*"
}
good() {
    CHECKS=$((CHECKS + 1))
    echo "ok $CHECKS - $*"
}
usage() {
    sed -n '32,44p' "${BASH_SOURCE[0]}" | sed 's/^# \{0,1\}//'
}

while [ $# -gt 0 ]; do
    case "$1" in
        --no-build) BUILD=0; shift ;;
        --image) IMAGE="${2:-}"; shift 2 ;;
        --negative) NEG="${2:-}"; shift 2 ;;
        --print-logdir) echo "$LOGDIR"; exit 0 ;;
        -h | --help) usage; exit 0 ;;
        *) die "tham số lạ: $1" ;;
    esac
done
case "$NEG" in '' | no-net | order-selftest) ;; *) die "--negative phải là no-net|order-selftest" ;; esac

mkdir -p "$LOGDIR" || die "không tạo được $LOGDIR"

find_tools() {
    QEMU="$(command -v qemu-system-riscv64 || true)"
    [ -n "$QEMU" ] || die "không có qemu-system-riscv64"
    SBI="${OPENSBI:-}"
    if [ -z "$SBI" ]; then
        for c in /opt/homebrew/share/qemu/opensbi-riscv64-generic-fw_dynamic.bin \
            /usr/share/qemu/opensbi-riscv64-generic-fw_dynamic.bin \
            /usr/local/share/qemu/opensbi-riscv64-generic-fw_dynamic.bin; do
            [ -f "$c" ] && SBI="$c" && break
        done
    fi
    [ -f "${SBI:-/nonexistent}" ] || die "không thấy OpenSBI fw_dynamic (đặt OPENSBI=...)"
}

# Build ảnh `--features product-general` (kernel + toàn bộ ELF U-mode nhúng).
build_image() {
    if [ "$BUILD" = 0 ] && [ -f "$IMAGE" ]; then return 0; fi
    ( cd "$V2_ROOT/kernel" &&
        cargo build -p vifast-kbin-riscv64 --target "$TARGET" --release \
            --features product-general ) >"$LOGDIR/image-build.log" 2>&1 ||
        die "build ảnh product-general FAIL (xem $LOGDIR/image-build.log)"
}

# `bigfile.elf` **bản General**: feature `general-lookup` (client `ns.vidl` sau dòng 4 KiB).
# Ảnh Mission dựng cùng tệp **không** feature (vishell.sh) ⇒ 0 đổi byte.
build_bigfile() {
    if [ "$BUILD" = 0 ] && [ -f "$BIG_ELF" ]; then return 0; fi
    local lds="$V2_ROOT/kernel/vifast-kbin-riscv64/init/init.ld"
    [ -f "$lds" ] || die "không thấy linker script $lds"
    (
        cd "$REPO_ROOT" &&
            CARGO_TARGET_DIR="$BIG_TD" \
                RUSTFLAGS="--cfg rt_alloc --check-cfg=cfg(rt_alloc) --check-cfg=cfg(test) -C link-arg=-T$lds -C strip=symbols" \
                cargo build --manifest-path "$V2_ROOT/user/Cargo.toml" -p vifast-programs \
                --bin bigfile --target "$TARGET" --release --features general-lookup \
                --config 'profile.release.panic="abort"' \
                --config 'profile.release.opt-level="z"' \
                --config 'profile.release.lto=true' \
                --config 'profile.release.codegen-units=1' \
                --config 'profile.release.debug=0'
    ) >"$LOGDIR/bigfile-build.log" 2>&1 ||
        die "build bigfile.elf (general-lookup) FAIL (xem $LOGDIR/bigfile-build.log)"
    cp -f "$BIG_TD/$TARGET/release/bigfile" "$BIG_ELF" || die "không copy được bigfile.elf"
}

build_fsutil() {
    [ -x "$FSUTIL" ] && return 0
    ( cd "$V2_ROOT" && CARGO_TARGET_DIR="$TD" cargo build --release -p vifast-fsutil ) >"$LOGDIR/fsutil-build.log" 2>&1 ||
        die "build vifast-fsutil FAIL (xem $LOGDIR/fsutil-build.log)"
}

# Kịch bản `/vishell.vs`: đúng bộ lệnh của `vishell.sh` (KT-424b) + **`run /bigfile.elf`** ở cuối —
# nhờ vậy **một** boot chạy được `vishell` rồi ảnh `exec` `bigfile` (exec **thay** ảnh, nên đây là
# đường duy nhất để cả hai chạy trong cùng boot).
write_script() {
    cat >"$LOGDIR/vishell.vs" <<'VS'
echo xin chao
set n 0
while $n -lt 3
echo vong $n
set n $n + 1
done
if $n -eq 3
echo dem dung
fi
mkdir /vsdir
write /vsdir/a.txt xin chao
cat /vsdir/a.txt
ls /vsdir
rm /vsdir/a.txt
ls /vsdir
run /bigfile.elf
VS
}

seed_disk() {
    local disk="$1"
    rm -f "$disk"
    dd if=/dev/zero of="$disk" bs=1024 count=4096 >/dev/null 2>&1 || return 1
    "$FSUTIL" mkfs "$disk" >/dev/null || return 1
    "$FSUTIL" put-file "$disk" /vishell.elf "$ELFS/vishell.elf" || return 1
    "$FSUTIL" put-file "$disk" /vishell.vs "$LOGDIR/vishell.vs" || return 1
    "$FSUTIL" put-file "$disk" /bigfile.elf "$BIG_ELF" || return 1
    # Đọc lại **từng byte** trên host trước khi boot (không tin bước ghi).
    "$FSUTIL" get "$disk" /bigfile.elf >"$LOGDIR/bigfile.elf.get" || return 1
    cmp -s "$LOGDIR/bigfile.elf.get" "$BIG_ELF" || return 1
}

has() {
    LC_ALL=C grep -aq -- "$2" "$1" 2>/dev/null
}

# Số dòng đầu tiên khớp mẫu (rỗng nếu không có) — nguồn duy nhất cho phép kiểm **thứ tự**.
line_of() {
    LC_ALL=C grep -an -m1 -- "$2" "$1" 2>/dev/null | cut -d: -f1
}

# Một boot sạch: chờ `shell>`, gõ **một** dòng `run /vishell.elf`, chờ `# general:`/halt.
boot() { # <tên> <có netdev 0|1>
    local name="$1" netdev="$2"
    local disk="$LOGDIR/disk.$name.img"
    local log="$LOGDIR/$name.log"
    local fifo="$LOGDIR/fifo.$name.$$"
    local pid waited net=""
    seed_disk "$disk" || die "seed đĩa ($name) bằng vifast-fsutil FAIL"
    if [ "$netdev" = 1 ]; then
        net="-netdev user,id=n0 -device virtio-net-pci,netdev=n0"
    fi
    mkfifo "$fifo" || die "không tạo được FIFO"
    : >"$log"
    # shellcheck disable=SC2086
    (exec "$QEMU" -machine virt,aia=none,aclint=on -bios "$SBI" -kernel "$IMAGE" -nographic \
        -cpu rv64 -m 128M -smp 1 -no-reboot \
        -drive "file=$disk,if=none,id=d0,format=raw" -device virtio-blk-pci,drive=d0 \
        $net <"$fifo" >"$log" 2>&1) &
    pid=$!
    exec 9<>"$fifo"
    waited=0
    while [ "$waited" -lt "$READY_DS" ] && ! has "$log" '^shell>$'; do
        kill -0 "$pid" 2>/dev/null || break
        sleep 0.1
        waited=$((waited + 1))
    done
    if ! has "$log" '^shell>$'; then
        echo "# product-general: $name KHÔNG lên prompt shell> (xem $log)" >&2
    else
        printf 'run /vishell.elf\n' >&9
        waited=0
        while [ "$waited" -lt "$TIMEOUT_DS" ]; do
            has "$log" '^# general:' && break
            has "$log" '^# product halt:' && break
            kill -0 "$pid" 2>/dev/null || break
            sleep 0.1
            waited=$((waited + 1))
        done
        # Cho nốt các dòng halt/general (thứ tự in tuỳ vòng) mà không treo ảnh chết.
        waited=0
        while [ "$waited" -lt 100 ] && ! has "$log" '^# general:'; do
            kill -0 "$pid" 2>/dev/null || break
            sleep 0.1
            waited=$((waited + 1))
        done
    fi
    kill "$pid" 2>/dev/null || true
    wait "$pid" 2>/dev/null || true
    exec 9>&-
    rm -f "$fifo"
    echo "$log"
}

# ---- bộ chấm log: **một** nguồn cho ca dương và ca âm thứ tự ----
# `check_positive <log>`: đỏ nếu thiếu bất kỳ bằng chứng nào; kiểm **thứ tự** bằng số dòng.
check_positive() {
    local log="$1"
    local l_mount l_vis l_big l_ns l_gen
    if has "$log" '^ok 1 - k3 boot$'; then good "boot: 'ok 1 - k3 boot'"; else bad "boot: thiếu 'ok 1 - k3 boot'"; fi
    if has "$log" '^PANIC'; then bad "boot: có PANIC"; else good "boot: không PANIC"; fi
    l_mount="$(line_of "$log" '^# fs: mount ok ')"
    l_vis="$(line_of "$log" '^# vishell: script path=')"
    l_big="$(line_of "$log" '^# bigfile: write=4096 read=4096 match=1')"
    l_ns="$(line_of "$log" '^# ns: lookup name=net ok=1$')"
    l_gen="$(line_of "$log" '^# general: ')"
    if [ -n "$l_mount" ]; then good "fs: mount ok (dòng $l_mount)"; else bad "fs: thiếu '# fs: mount ok'"; fi
    if [ -n "$l_vis" ]; then good "vishell: chạy kịch bản (dòng $l_vis)"; else bad "vishell: thiếu '# vishell: script path='"; fi
    if [ -n "$l_big" ]; then good "bigfile: 4 KiB ok=1 (dòng $l_big)"; else bad "bigfile: thiếu dòng 4 KiB ok=1"; fi
    if [ -n "$l_ns" ]; then good "ns: lookup name=net ok=1 (dòng $l_ns)"; else bad "ns: thiếu '# ns: lookup name=net ok=1' (client)"; fi
    if [ -n "$l_ns" ] && [ -n "$l_mount" ] && [ "$l_ns" -le "$l_mount" ]; then
        bad "ns: lookup phải SAU fs mount (ns=$l_ns mount=$l_mount)"
    fi
    if [ -n "$l_ns" ] && [ -n "$l_vis" ] && [ "$l_ns" -le "$l_vis" ]; then
        bad "ns: lookup phải SAU vishell (ns=$l_ns vishell=$l_vis)"
    fi
    if [ -n "$l_ns" ] && [ -n "$l_big" ] && [ "$l_ns" -le "$l_big" ]; then
        bad "ns: lookup phải SAU bigfile (ns=$l_ns bigfile=$l_big)"
    fi
    [ -n "$l_gen" ] || bad "general: thiếu dòng '# general:'"
    # Đỉnh mapping **phải > 64** (trần Mission) — đọc số thật từ dòng evidence.
    local peak
    peak="$(LC_ALL=C sed -n 's/^# general: .*mappings_peak=\([0-9][0-9]*\).*$/\1/p' "$log" | head -1)"
    if [ -z "$peak" ]; then
        bad "general: không đọc được mappings_peak"
    elif [ "$peak" -le 64 ]; then
        bad "general: mappings_peak=$peak KHÔNG vượt trần Mission 64"
    else
        good "general: mappings_peak=$peak > 64 (trần Mission)"
    fi
    if has "$log" '^# general: model=machine_untyped bytes=635088 '; then good "general: bytes=635088"; else bad "general: bytes phải là 635088 (size_of Machine<UntypedStore>)"; fi
    if has "$log" '^# general: .* ok=1$'; then good "general: ok=1"; else bad "general: thiếu ok=1"; fi
    if has "$log" '^# product halt net: u-mode_exit=-1 '; then good "netsrv: không thoát (u-mode_exit=-1)"; else bad "netsrv: phải KHÔNG thoát (u-mode_exit=-1)"; fi
    if has "$log" '^# net: daemon=1 keepalive=1 unregister=0 '; then good "netsrv: daemon, không unregister"; else bad "netsrv: thiếu dòng daemon (không unregister)"; fi
}

# Ca âm **thứ tự** (0 QEMU): dời dòng ns **lên trước** fs mount ⇒ checker phải ĐỎ đúng lý do.
negative_order_selftest() {
    local src="$LOGDIR/positive.log" tmp="$LOGDIR/order-broken.log"
    [ -f "$src" ] || die "--negative order-selftest cần chạy ca dương trước (thiếu $src)"
    # Dời dòng `# ns: lookup name=net ok=1` xuống **ngay sau** `# fs: mount ok` (tức trước
    # `vishell`/`bigfile`) — thứ tự hỏng đúng một chỗ, mọi bằng chứng khác giữ nguyên.
    grep -av -F '# ns: lookup name=net ok=1' "$src" |
        awk -v ins='# ns: lookup name=net ok=1' '
            { print; if (!done && $0 ~ /^# fs: mount ok /) { print ins; done = 1 } }' >"$tmp"
    [ -s "$tmp" ] || die "không tạo được log đảo thứ tự"
    local out
    out="$(FAILS=0; CHECKS=0; check_positive "$tmp")"
    if printf '%s' "$out" | grep -qF 'phải SAU vishell'; then
        good "âm thứ tự: dời ns lên trước vishell/bigfile ⇒ ĐỎ đúng lý do thứ tự"
        return 0
    fi
    printf '%s\n' "$out" >&2
    bad "âm thứ tự: đảo thứ tự mà checker KHÔNG đỏ đúng lý do"
    return 1
}

# Ca âm **không NIC**: cùng ảnh, 0 `-netdev` ⇒ netsrv thoát, không tên `net`, boot phải KẾT THÚC
# (không treo) với `# general: … ok=0` và **không** có dòng lookup thành công.
negative_no_net() {
    local log
    FAILS=0
    CHECKS=0
    log="$(boot none 0)"
    has "$log" '^# product net: no device' || bad "âm không NIC: thiếu '# product net: no device'"
    has "$log" '^# general: .* ok=0$' || bad "âm không NIC: phải có '# general: … ok=0'"
    if has "$log" '^# ns: lookup name=net ok=1$'; then
        bad "âm không NIC: KHÔNG được có lookup name=net ok=1 (không ai đăng ký)"
    else
        good "âm không NIC: không có '# ns: lookup name=net ok=1' (không đăng ký)"
    fi
    has "$log" '^PANIC' && bad "âm không NIC: có PANIC (phải thoát sạch)"
    has "$log" '^# fs: mount ok ' || bad "âm không NIC: FS vẫn phải mount"
    [ "$FAILS" -eq 0 ] || return 1
    good "âm không NIC: boot kết thúc sạch, ok=0, không treo"
}

main() {
    find_tools
    if [ "$NEG" = "order-selftest" ]; then
        negative_order_selftest
    elif [ "$NEG" = "no-net" ]; then
        [ "$BUILD" = 1 ] && build_image
        find_tools
        [ -f "$IMAGE" ] || die "không thấy ảnh $IMAGE (bỏ --no-build)"
        build_bigfile
        build_fsutil
        write_script
        negative_no_net
    else
        build_image
        [ -f "$IMAGE" ] || die "không thấy ảnh $IMAGE"
        [ -f "$ELFS/vishell.elf" ] || die "không thấy $ELFS/vishell.elf (bật product-apps)"
        build_bigfile
        build_fsutil
        write_script
        log="$(boot positive 1)"
        cp -f "$log" "$LOGDIR/positive.log" 2>/dev/null || true
        FAILS=0
        CHECKS=0
        check_positive "$log"
        # Trần `.corespace` phải chứa **đủ** model General (635.088 B) — đo trên ELF thật.
        if bash "$HERE/budget.sh" "$IMAGE" product-general >"$LOGDIR/budget.log" 2>&1; then
            local cs
            cs="$(sed -n 's/^# image=.* corespace=\([0-9][0-9]*\).*/\1/p' "$LOGDIR/budget.log" | head -1)"
            if [ -n "$cs" ] && [ "$cs" -ge 635088 ]; then
                good "budget: .corespace=$cs ≥ 635088 B (Machine<UntypedStore> NOLOAD)"
            else
                bad "budget: .corespace=${cs:-?} < 635088 B"
            fi
        else
            bad "budget: budget.sh ĐỎ trên ảnh product-general"
        fi
    fi
    echo "# product-general: checks=$CHECKS fails=$FAILS logdir=$LOGDIR"
    [ "$FAILS" -eq 0 ]
}

main
