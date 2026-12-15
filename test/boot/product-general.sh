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
# cơ `Machine<S, O>` (`KT-410`/`KT-448`) với bảng `UntypedStore` (`GENERAL_MAX_MAPPINGS`,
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
# # **`KT-456`** (`D2-321` Đợt 3a) — bảo vệ DMA bằng `virtio-iommu` **thật**
#
# Ca riêng `--negative iommu-dma` chạy cấu hình đó (ảnh `product-general` bật feature `iommu`):
# boot gọi `iommu::init()` (in `# product iommu: … ok=1`) rồi driver `fs_qemu` U-mode **tự**
# `Retype(IOSpace)` → `IOSpace.Attach(bdf virtio-blk)` → `Frame.MapIo(arena DMA, iova ≠ pa)`; mọi
# địa chỉ thiết bị thấy là **IOVA** của bảng IOVA (`virtio-blk` đứng sau `virtio-iommu`:
# `iommu_platform=on,disable-legacy=on`), nên `bigfile`/FS chạy **thật** qua dịch địa chỉ. Runner
# chấm thêm **hai** dòng bằng chứng:
#
#   * `# blk: … iova=0x… pa=0x… distinct=1` — IOVA **khác** PA;
#   * `# iommu: retype=0 attach=1 domain=… iova=0x… pa=0x… distinct=1 blocked=… canary_intact=1
#     positive=1 ok=1` — ca âm **canary** (`Frame.UnmapIo` ⇒ thiết bị **không** ghi được đệm dữ
#     liệu) + đối chứng dương (map lại ⇒ cùng request đọc **thành công**).
#
# # Ca âm (mặc định chạy, không cờ)
#
#   * `--negative no-net`: **cùng** ảnh, KHÔNG `-netdev` ⇒ `netsrv` in `# net: no device` rồi
#     `Exit` (không tên `net`), `bigfile` tra tên thất bại **có tên** và boot **kết thúc** với
#     `# general: … ok=0` — không treo, không `PANIC`.
# Dùng:
#   bash test/boot/product-general.sh [--no-build] [--image <ELF>]
#                                        [--negative no-net|iommu-dma|order-selftest|pager|blk-no-irq|net-no-irq]
#                                        [--print-logdir] [--help]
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
case "$NEG" in
    '' | no-net | iommu-dma | order-selftest | pager | blk-no-irq | net-no-irq) ;;
    *) die "--negative phải là no-net|iommu-dma|order-selftest|pager|blk-no-irq|net-no-irq" ;;
esac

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

# **`KT-474b`** (`D2-323` Đợt 3b) — ảnh ca âm **`blk-no-irq`**: cùng ảnh `product-general` **cộng**
# feature `blk-no-irq` ⇒ rig `proc_fs_srv` **không** cấp cap `Notification` ô 48. Driver khối
# `IrqHandler.SetNotification` trả `SlotEmpty 8` ⇒ **fail-closed**: KHÔNG bật line, KHÔNG nuốt
# ngắt, vẫn đọc được bằng poll có trần (`SPIN_LIMIT`), 0 PANIC.
#
# Ghi chú vận hành: bước này dựng lại `target/<triple>/release/vifast-kbin-riscv64` bằng **bộ
# feature khác** ⇒ lần chạy ca dương kế tiếp phải **bỏ** `--no-build` (nếu không sẽ dùng nhầm ảnh
# ca âm). Bản sao của ảnh ca âm để trong `$LOGDIR/`.
build_image_blk_no_irq() {
    local image="$LOGDIR/vifast-kbin-riscv64-blk-no-irq"
    if [ "$BUILD" = 0 ] && [ -f "$image" ]; then
        printf '%s\n' "$image"
        return 0
    fi
    ( cd "$V2_ROOT/kernel" &&
        CARGO_TARGET_DIR="$TD" cargo build -p vifast-kbin-riscv64 --target "$TARGET" --release \
            --features product-general,blk-no-irq ) >"$LOGDIR/image-build-blk-no-irq.log" 2>&1 ||
        die "build ảnh product-general,blk-no-irq FAIL (xem $LOGDIR/image-build-blk-no-irq.log)"
    cp -f "$TD/$TARGET/release/vifast-kbin-riscv64" "$image" || die "không copy được ảnh blk-no-irq"
    printf '%s\n' "$image"
}

# **`KT-474c`** (`D2-327`) — ảnh ca âm **`net-no-irq`**: cùng ảnh `product-general` **cộng**
# feature `net-no-irq` ⇒ rig `proc_netsrv` **không** cấp cap `Notification` ô 43. Driver mạng
# `IrqHandler.SetNotification` trả `SlotEmpty 8` ⇒ **fail-closed**: KHÔNG bật line, KHÔNG nuốt
# ngắt, DHCP/ping/socket vẫn chạy bằng poll có trần (`TX/RX_TIMEOUT_NS`), 0 PANIC.
#
# Ghi chú vận hành (cùng `blk-no-irq`): bước này dựng lại ảnh bằng **bộ feature khác** ⇒ lần chạy
# ca dương kế tiếp phải **bỏ** `--no-build`; bản sao ảnh ca âm nằm trong `$LOGDIR/`.
build_image_net_no_irq() {
    local image="$LOGDIR/vifast-kbin-riscv64-net-no-irq"
    if [ "$BUILD" = 0 ] && [ -f "$image" ]; then
        printf '%s\n' "$image"
        return 0
    fi
    ( cd "$V2_ROOT/kernel" &&
        CARGO_TARGET_DIR="$TD" cargo build -p vifast-kbin-riscv64 --target "$TARGET" --release \
            --features product-general,net-no-irq ) >"$LOGDIR/image-build-net-no-irq.log" 2>&1 ||
        die "build ảnh product-general,net-no-irq FAIL (xem $LOGDIR/image-build-net-no-irq.log)"
    cp -f "$TD/$TARGET/release/vifast-kbin-riscv64" "$image" || die "không copy được ảnh net-no-irq"
    printf '%s\n' "$image"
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
    # **`KT-474b`** — ca `--negative pager`: kịch bản **tối thiểu** kết thúc bằng `run
    # /pager_kill.elf`. Không dùng chung kịch bản ca dương vì `exec` **thay** ảnh shell ⇒ mọi
    # dòng sau `run` không bao giờ chạy (đo được: `execs=2`, dòng cuối bị bỏ).
    if [ -n "${VS_PAGER_ONLY:-}" ]; then
        cat >"$LOGDIR/vishell.vs" <<'VS'
echo xin chao
run /pager_kill.elf
VS
        return 0
    fi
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
    # **`KT-474b`** (`D2-323` Đợt 3b) — ca `--negative pager`: thêm **một** dòng cuối để ứng dụng
    # `pager_kill.elf` (đọc `NULL`) chạy **sau** bigfile — `exec` **thay** ảnh nên đây là đường
    # duy nhất chạy được cả hai trong một boot. 0 đổi byte kịch bản của ca dương/ca âm khác.
    if [ -n "${VS_EXTRA:-}" ]; then
        printf '%s\n' "$VS_EXTRA" >>"$LOGDIR/vishell.vs"
    fi
}

seed_disk() {
    local disk="$1"
    rm -f "$disk"
    dd if=/dev/zero of="$disk" bs=1024 count=4096 >/dev/null 2>&1 || return 1
    "$FSUTIL" mkfs "$disk" >/dev/null || return 1
    "$FSUTIL" put-file "$disk" /vishell.elf "$ELFS/vishell.elf" || return 1
    "$FSUTIL" put-file "$disk" /vishell.vs "$LOGDIR/vishell.vs" || return 1
    "$FSUTIL" put-file "$disk" /bigfile.elf "$BIG_ELF" || return 1
    # **`KT-474b`** — ứng dụng ca pager (`KT-472`): chỉ seed khi build đã xuất ra `user-elfs/`
    # (ảnh `profile-general`); các ảnh khác không có tệp này ⇒ 0 đổi đĩa của ca cũ.
    if [ -f "$ELFS/pager_kill.elf" ]; then
        "$FSUTIL" put-file "$disk" /pager_kill.elf "$ELFS/pager_kill.elf" || return 1
    fi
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
# `iommu` = 1 (mặc định) ⇒ `virtio-iommu-pci` **trước** `virtio-blk-pci,iommu_platform=on,
# disable-legacy=on` (QEMU từ chối legacy/transitional khi `VIRTIO_F_ACCESS_PLATFORM` được hỗ
# trợ — cùng chuỗi `test/boot/iommu-user.sh` dùng cho `virtio-rng`); 0 ⇒ đường cũ `IOVA = PA`.
boot() { # <tên> <có netdev 0|1> [iommu 0|1]
    local name="$1" netdev="$2" iommu="${3:-1}"
    local disk="$LOGDIR/disk.$name.img"
    local log="$LOGDIR/$name.log"
    local fifo="$LOGDIR/fifo.$name.$$"
    local pid waited net="" iodev="" blkdev="virtio-blk-pci,drive=d0"
    seed_disk "$disk" || die "seed đĩa ($name) bằng vifast-fsutil FAIL"
    if [ "$netdev" = 1 ]; then
        net="-netdev user,id=n0 -device virtio-net-pci,netdev=n0"
    fi
    if [ "$iommu" = 1 ]; then
        iodev="-device virtio-iommu-pci,granule=4k"
        blkdev="virtio-blk-pci,drive=d0,iommu_platform=on,disable-legacy=on"
    fi
    mkfifo "$fifo" || die "không tạo được FIFO"
    : >"$log"
    # shellcheck disable=SC2086
    (exec "$QEMU" -machine virt,aia=none,aclint=on -bios "$SBI" -kernel "$IMAGE" -nographic \
        -cpu rv64 -m 128M -smp 1 -no-reboot \
        -drive "file=$disk,if=none,id=d0,format=raw" $iodev -device "$blkdev" \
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
        # **`KT-740` M3** — gõ `echo term-ok` **trước** `run /vishell.elf` (`exec` thay ảnh
        # shell): đường `UART → ring → termsrv → term.get → shell → term.put → termsrv → UART`
        # phải chạy trọn **trước** khi shell bị thay. Chờ đúng dòng `# shell: echo term-ok`
        # (có trần thời gian — ảnh hỏng không treo runner).
        printf 'echo term-ok\n' >&9
        waited=0
        while [ "$waited" -lt "$READY_DS" ]; do
            has "$log" '^# shell: echo term-ok$' && break
            has "$log" '^# product halt:' && break
            kill -0 "$pid" 2>/dev/null || break
            sleep 0.1
            waited=$((waited + 1))
        done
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
    local l_term_up l_term_put l_term_get l_echo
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
    if has "$log" '^# general: model=machine_untyped bytes=703944 '; then good "general: bytes=703944"; else bad "general: bytes phải là 703944 (size_of Machine<UntypedStore>)"; fi
    # **`KT-475b`** (`D2-329`, M3') — biên bảng **suy từ RAM khả dụng thật**: `-m 128M` (DTB
    # `size=0x8000000`) ⇒ `32 endpoints / 1.024 mappings` (`RAM/4 MiB`, `RAM/128 KiB`), in kèm
    # `source=ram`. Trần tĩnh cũ 16/256 **không** còn là biên đang chạy (số đo 3 cấu hình
    # `-m 128/256/512M`: 32/1024, 64/2048, 128/4096 — log T0 bàn giao `KT-475b`).
    if has "$log" '^# general: .*endpoints_cap=32 mappings_cap=1024 source=ram .*ok=1$'; then
        good "general: endpoints_cap=32 mappings_cap=1024 (M3', RAM 128 MiB)"
    else
        bad "general: thiếu endpoints_cap=32 mappings_cap=1024 source=ram (M3')"
    fi
    if has "$log" '^# general: .* ok=1$'; then good "general: ok=1"; else bad "general: thiếu ok=1"; fi
    # **`KT-825`** (`DM-02`) — tiến trình U-mode **thứ 7** (ô 6, `MAX_PROCS = 12` trên
    # `profile-general`) + `termsrv` phục vụ `term.vidl` v1 (`KT-814`) + đăng ký `namesrv` tên
    # `term` + ô 53 cho shell (khuôn A1). Cùng boot này đã có 6 ô cũ (procsrv/shell/netsrv/probe/
    # fs/namesrv) ⇒ chứng minh ≥ 7 tác vụ U-mode đồng thời.
    if LC_ALL=C grep -aqE '^# product term: u-mode rig ep=9 tcb=[0-9]+ slot=6 max=12 mappings=[0-9]+ termsrv=1 shell_ep=53$' "$log"; then
        good "term: '# product term: u-mode rig … slot=6 max=12 … termsrv=1 shell_ep=53' (7 ô U-mode)"
    else
        bad "term: thiếu '# product term: u-mode rig … slot=6 max=12 … termsrv=1 shell_ep=53'"
    fi
    has "$log" '^# term: up ok=1$' && good "term: U-mode thứ 7 in '# term: up ok=1'" || bad "term: thiếu '# term: up ok=1'"
    has "$log" '^# term: core put=1 get_end=1 out=2 ok=1$' && good "term: lõi vifast-termsrv chạy trong U-mode" || bad "term: thiếu '# term: core put=1 get_end=1 out=2 ok=1'"
    has "$log" '^# term: register name=term ep=9 ok=1 cap=ok$' && good "term: ns.register(name=term) ok=1 (ns.vidl)" || bad "term: thiếu '# term: register name=term ep=9 ok=1 cap=ok'"
    has "$log" '^# product halt term: u-mode_exit=-1 ran=1 slot=6 max=12$' && good "term: sống tới halt ('# product halt term: … ran=1 slot=6 max=12')" || bad "term: thiếu '# product halt term: u-mode_exit=-1 ran=1 slot=6 max=12'"
    # **`KT-740` M2/M3** — `termsrv_qemu.elf` là **server thật** của `term.vidl` (`Recv` trên
    # `Endpoint` ô 9 → `Frame.Map` buffer cap client → `TermSrv::handle` → reply) và `shell` là
    # **client**: dòng `echo term-ok` gõ qua serial đi `UART → ring → termsrv → term.get → shell`
    # rồi `term.put → termsrv → DebugPutStr`. Neo **bằng chứng do chính termsrv/shell in**:
    #   * `# ns: register name=term … ok=1` — `ns.vidl` nhận tên `term` (từ termsrv);
    #   * `# term: put n=<len> …` — request `put` thật từ shell (trước `KT-740` chưa từng có);
    #   * `# term: get status=0 n=<n> …` — request `get` trả byte input thật;
    #   * `# shell: echo term-ok` — shell nhận dòng qua `term.get` rồi in lại qua `term.put`;
    #   * thứ tự: `# term: up` < `# term: put` < `# shell: echo term-ok`.
    has "$log" '^# ns: register name=term .* ok=1' && good "term: namesrv nhận đăng ký name=term (ns.vidl)" || bad "term: thiếu '# ns: register name=term … ok=1'"
    l_term_up="$(line_of "$log" '^# term: up ok=1$')"
    l_term_put="$(line_of "$log" '^# term: put n=[0-9][0-9]* ')"
    l_term_get="$(line_of "$log" '^# term: get status=0 n=[0-9][0-9]* ')"
    l_echo="$(line_of "$log" '^# shell: echo term-ok$')"
    if [ -n "$l_term_put" ]; then good "term: server nhận request put từ shell (dòng $l_term_put)"; else bad "term: thiếu '# term: put n=…' (shell chưa là client term.vidl?)"; fi
    if [ -n "$l_term_get" ]; then good "term: server trả byte input qua get (dòng $l_term_get)"; else bad "term: thiếu '# term: get status=0 n=…' (shell chưa get qua term.vidl?)"; fi
    if [ -n "$l_echo" ]; then good "shell: echo term-ok đi qua term.put (dòng $l_echo)"; else bad "shell: thiếu '# shell: echo term-ok'"; fi
    if [ -n "$l_term_up" ] && [ -n "$l_term_put" ] && [ "$l_term_up" -lt "$l_term_put" ]; then
        good "term: thứ tự # term: up < # term: put (up=$l_term_up put=$l_term_put)"
    else
        bad "term: thứ tự phải # term: up < # term: put (up=${l_term_up:-?} put=${l_term_put:-?})"
    fi
    if [ -n "$l_term_put" ] && [ -n "$l_echo" ] && [ "$l_term_put" -lt "$l_echo" ]; then
        good "term: thứ tự # term: put < # shell: echo term-ok (put=$l_term_put echo=$l_echo)"
    else
        bad "term: thứ tự phải # term: put < # shell: echo term-ok (put=${l_term_put:-?} echo=${l_echo:-?})"
    fi
    # **`KT-474c`** — bằng chứng **đo** của đường ngắt: netsrv bind `GetLine → SetNotification` và
    # `Notification.Wait` thức bởi INTx thật (`net_irq_wakes > 0`); UART RX đánh thức shell qua
    # `Notification` (`uart_notify_wakes > 0`).
    if has "$log" '^# net: irq line=[0-9][0-9]* pin=[1-4] handler=[0-9][0-9]* bound=1 mode=notification$'; then
        good "netsrv: bind ngắt thật (GetLine → SetNotification)"
    else
        bad "netsrv: thiếu '# net: irq line=… pin=… bound=1 mode=notification'"
    fi
    local net_wakes
    net_wakes="$(LC_ALL=C sed -n 's/^# net: irq_stats .*irq_wakes=\([0-9][0-9]*\).*$/\1/p' "$log" | head -1)"
    if [ -z "$net_wakes" ]; then
        bad "netsrv: không đọc được net_irq_wakes"
    elif [ "$net_wakes" -le 0 ]; then
        bad "netsrv: net_irq_wakes=$net_wakes phải > 0 (ngắt thật)"
    else
        good "netsrv: net_irq_wakes=$net_wakes > 0"
    fi
    has "$log" '^# net: irq_stats .*ack_err=0 ' && good "netsrv: 0 lỗi Ack" || bad "netsrv: ack_err phải 0"
    # **`KT-474d`** (`D2-335`) — **pre-check `used->idx` trước khi arm cửa sổ ngắt**: request đã
    # hoàn tất (TX của virtio-net xong đồng bộ trong lần ghi notify; RX đã nằm trong `used` với
    # `ISR` đã bị lần `Ack` trước xoá) **không** được chặn trên `Notification`; pha nạp vì thế
    # **0** lần thức bằng `deadline_signal`. Số đo A/B nguyên văn (cùng runner, cùng máy):
    # trước vá `waits=12 irq_timeouts=6 precheck=0`, `# product net irq: windows=12 got=6
    # deadlines=6`; sau vá `waits=5 irq_timeouts=0 precheck=7`, `windows=5 got=5 deadlines=0`
    # (log: `agent/JOURNAL/kt474d-impl.md`).
    local net_pre
    net_pre="$(LC_ALL=C sed -n 's/^# net: irq_stats .*precheck=\([0-9][0-9]*\).*$/\1/p' "$log" | head -1)"
    if [ -z "$net_pre" ]; then
        bad "netsrv: không đọc được precheck (KT-474d)"
    elif [ "$net_pre" -le 0 ]; then
        bad "netsrv: precheck=$net_pre phải > 0 (used->idx pre-check trước khi arm)"
    else
        good "netsrv: precheck=$net_pre > 0 (request hoàn tất trước khi arm — KT-474d)"
    fi
    if has "$log" '^# product net irq: windows=[0-9][0-9]* got=[0-9][0-9]* deadlines=0 '; then
        good "netsrv: 0 lần thức bằng deadline ở pha nạp (KT-474d)"
    else
        bad "netsrv: pha nạp phải 0 deadline (KT-474d — pre-check used->idx)"
    fi
    # **`KT-474d`** — bỏ arm **không** được đổi đường dữ liệu: DHCP/ping/TCP của `netsrv` vẫn
    # in đúng bằng chứng byte như trước vá (A/B trong `agent/JOURNAL/kt474d-impl.md`).
    has "$log" '^# net: dhcp ip=10\.0\.2\.15 ' && good "netsrv: DHCP vẫn cấp lease 10.0.2.15" || bad "netsrv: DHCP phải in ip=10.0.2.15"
    has "$log" '^# net: ping 10\.0\.2\.2 ok n=1 sent=1 ' && good "netsrv: ping slirp vẫn đúng (n=1 sent=1)" || bad "netsrv: ping phải ok n=1 sent=1"
    has "$log" '^# net: tcp connect 10\.0\.2\.2:45678 state=closed .* send=15 ' && good "netsrv: TCP vẫn gửi đủ 15 byte" || bad "netsrv: TCP phải gửi 15 byte"
    local uart_wakes
    uart_wakes="$(LC_ALL=C sed -n 's/^# uart: .*notify_wakes=\([0-9][0-9]*\).*$/\1/p' "$log" | head -1)"
    if [ -z "$uart_wakes" ]; then
        bad "uart: không đọc được uart_notify_wakes"
    elif [ "$uart_wakes" -le 0 ]; then
        bad "uart: uart_notify_wakes=$uart_wakes phải > 0 (Notification đánh thức shell)"
    else
        good "uart: uart_notify_wakes=$uart_wakes > 0"
    fi
    has "$log" '^# uart: .*notify_err=0$' && good "uart: 0 lỗi notification_signal" || bad "uart: notify_err phải 0"
    # Ca dương `KT-456` chạy **không NIC** (xem `main`): netsrv in `# product net: no device` rồi
    # `Exit`, nên hai phép kiểm netsrv-sống chỉ áp khi log **có** thiết bị mạng (ca `no-iommu`).
    if has "$log" '^# product net: no device'; then
        good "net: không NIC (đường 'no device' — ca dương IOMMU của KT-456)"
    else
        if has "$log" '^# product halt net: u-mode_exit=-1 '; then good "netsrv: không thoát (u-mode_exit=-1)"; else bad "netsrv: phải KHÔNG thoát (u-mode_exit=-1)"; fi
        if has "$log" '^# net: daemon=1 keepalive=1 unregister=0 '; then good "netsrv: daemon, không unregister"; else bad "netsrv: thiếu dòng daemon (không unregister)"; fi
    fi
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

# **`KT-456`** — ca **bảo vệ DMA IOMMU thật**: cùng ảnh, `-device virtio-iommu-pci` +
# `virtio-blk,iommu_platform=on,disable-legacy=on`, **không** `-netdev`. Chấm **đúng** bằng chứng
# của `KT-456` (`iova != pa`, I/O thật `bigfile match=1`, ca âm `canary_intact=1`, 0 PANIC);
# **không** chấm hợp đồng netsrv/mapping-peak (ca dương giữ việc đó).
negative_iommu_dma() {
    local log
    FAILS=0
    CHECKS=0
    log="$(boot iommu_dma 0 1)"
    cp -f "$log" "$LOGDIR/iommu-dma.log" 2>/dev/null || true
    if LC_ALL=C grep -aqE '^# product iommu: bdf=0x[0-9a-f]+ bar=0x[0-9a-f]+ device=0x1057 .* ok=1$' "$log"; then
        good "iommu-dma: kernel in '# product iommu: … ok=1'"
    else
        bad "iommu-dma: kernel phải in '# product iommu: … ok=1'"
    fi
    if LC_ALL=C grep -aqE '^# blk: bar=[0-9]+ base=0x[0-9a-f]+ size=[0-9]+ va=0x[0-9a-f]+ iova=0x[0-9a-f]+ pa=0x[0-9a-f]+ distinct=1$' "$log"; then good "iommu-dma: '# blk:' IOVA khác PA (distinct=1)"; else bad "iommu-dma: thiếu '# blk: … distinct=1'"; fi
    if LC_ALL=C grep -aqE '^# iommu: retype=0 attach=1 domain=[0-9]+ iova=0x[0-9a-f]+ pa=0x[0-9a-f]+ distinct=1 blocked=[01] canary_intact=1 positive=1 ok=1$' "$log"; then good "iommu-dma: ca âm canary_intact=1 + đối chứng dương positive=1"; else bad "iommu-dma: thiếu '# iommu: … canary_intact=1 positive=1 ok=1'"; fi
    has "$log" '^# fs: mount ok' || bad "iommu-dma: FS phải mount qua bảng IOVA"
    has "$log" '^# bigfile: write=4096 read=4096 match=1' || bad "iommu-dma: bigfile phải match=1 (I/O thật qua IOMMU)"
    has "$log" '^PANIC' && bad "iommu-dma: có PANIC"
    [ "$FAILS" -eq 0 ] || return 1
    good "iommu-dma: iova != pa + I/O thật match=1 + canary_intact=1, 0 PANIC"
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
    # **`KT-740` M2/M3** — không NIC ⇒ `namesrv` nạp trễ sau `exec`: `termsrv` vẫn nạp và phục
    # vụ `term.vidl` (ô 53), chỉ **không** đăng ký được tên (ô 28 rỗng ⇒ `# term: ns=absent …`);
    # `shell` (cfg `shell_termsrv`) đi đường `term.put`/`term.get` thật — chứng minh term không
    # phụ thuộc namesrv/NIC.
    has "$log" '^# term: ns=absent (khong dang ky)' && good "âm không NIC: termsrv vẫn nạp khi thiếu NS_EP ('# term: ns=absent (khong dang ky)')" || bad "âm không NIC: thiếu '# term: ns=absent (khong dang ky)' (termsrv vẫn nạp, thiếu NS_EP)"
    has "$log" '^# term: put n=' && good "âm không NIC: termsrv phục vụ term.vidl ('# term: put n=…')" || bad "âm không NIC: termsrv phải phục vụ term.vidl (thiếu '# term: put n=')"
    has "$log" '^# shell: echo term-ok$' && good "âm không NIC: shell nhận lệnh qua term.get ('# shell: echo term-ok')" || bad "âm không NIC: shell phải nhận lệnh qua term.get (thiếu '# shell: echo term-ok')"
    [ "$FAILS" -eq 0 ] || return 1
    good "âm không NIC: boot kết thúc sạch, ok=0, không treo"
}

# **`KT-474b`** (`D2-323` Đợt 3b) — ca **pager**: ứng dụng U-mode **lỗi thật** (đọc `NULL`) phải bị
# **kết liễu đúng TCB** (`fault_killed=1`) và kernel + dịch vụ **sống tiếp** (`kernel_alive=1`),
# phiên kết thúc **sạch** (`# product halt:`), **0 PANIC** — đúng tiêu chí `KT-472` áp cho ảnh
# `product-general` (`KT-474b` DoD #3).
negative_pager() {
    local log
    FAILS=0
    CHECKS=0
    [ -f "$ELFS/pager_kill.elf" ] || die "không thấy $ELFS/pager_kill.elf (cần ảnh profile-general)"
    VS_PAGER_ONLY=1 write_script
    log="$(boot pager 1 0)"
    if has "$log" '^# pager: fault_killed=1 kernel_alive=1 '; then
        good "pager: fault_killed=1 kernel_alive=1"
    else
        bad "pager: thiếu '# pager: fault_killed=1 kernel_alive=1'"
    fi
    if has "$log" '^PANIC'; then bad "pager: có PANIC (kernel phải sống)"; else good "pager: không PANIC"; fi
    if has "$log" '^# product halt: '; then good "pager: phiên kết thúc sạch (# product halt)"; else bad "pager: thiếu '# product halt:' (treo?)"; fi
    has "$log" '^# product halt: shell_exit=139 ' || bad "pager: shell_exit phải là 139 (PAGER_FAULT_EXIT)"
    has "$log" '^# product halt net: u-mode_exit=-1 ' && good "pager: netsrv vẫn sống sau ca kill" || bad "pager: netsrv phải còn sống (u-mode_exit=-1)"
    has "$log" '^# fs: mount ok ' || bad "pager: FS phải đã mount trước ca lỗi"
    has "$log" '^# general: ' || bad "pager: thiếu dòng '# general:'"
    [ "$FAILS" -eq 0 ] || return 1
    good "pager: app U-mode lỗi bị kết liễu, kernel sống, 0 PANIC"
}

# **`KT-474b`** — ca âm **`blk-no-irq`** (đường "không bind được ⇒ không bật line"): ảnh **cùng**
# cây, **cùng** driver, chỉ thiếu cap `Notification`. Đây là **nhánh A** của phép đo A/B của DoD
# (nhánh B = ca dương, có `# blk: irq line=33 … irq_wakes=13`); số đo của cả hai in nguyên văn
# trong `$LOGDIR`.
negative_blk_no_irq() {
    local log image saved
    FAILS=0
    CHECKS=0
    image="$(build_image_blk_no_irq)"
    [ -f "$image" ] || die "không thấy ảnh ca âm $image"
    VS_PAGER_ONLY= saved="$IMAGE" IMAGE="$image"
    log="$(IMAGE="$image" boot blknoirq 1 0)"
    IMAGE="$saved"
    if has "$log" '^# blk: irq none stage=set_notification code=8 mode=poll$'; then
        good "blk-no-irq: fail-closed '# blk: irq none stage=set_notification code=8 mode=poll'"
    else
        bad "blk-no-irq: thiếu dòng fail-closed của driver khối"
    fi
    if has "$log" '^# irq drivers: windows=0 irq_wakes=0 .*delivered=0 acked=0 enabled=0$'; then
        good "blk-no-irq: 0 cửa sổ ngắt, 0 ngắt bị 'nuốt' (delivered=0 acked=0 enabled=0)"
    else
        bad "blk-no-irq: kernel phải in windows=0 … delivered=0 acked=0 enabled=0"
    fi
    has "$log" '^# fs: mount ok ' && good "blk-no-irq: FS vẫn mount (poll dự phòng đọc được)" || bad "blk-no-irq: FS phải mount bằng poll"
    has "$log" '^# bigfile: write=4096 read=4096 match=1 .* ok=1$' && good "blk-no-irq: I/O thật qua poll vẫn đúng từng byte" || bad "blk-no-irq: thiếu bằng chứng I/O 4 KiB"
    has "$log" '^PANIC' && bad "blk-no-irq: có PANIC" || good "blk-no-irq: không PANIC"
    has "$log" '^# general: ' || bad "blk-no-irq: thiếu dòng '# general:'"
    [ "$FAILS" -eq 0 ] || return 1
    good "blk-no-irq: ca âm fail-closed xanh (0 ngắt, 0 nuốt, poll dự phòng vẫn đọc được)"
}

# **`KT-474c`** — ca âm **`net-no-irq`** (đường "không bind được ⇒ không bật line"): ảnh **cùng**
# cây, **cùng** driver mạng, chỉ thiếu cap `Notification` ô 43. Driver phải in fail-closed **có
# tên**, kernel 0 cửa sổ ngắt cho nó, DHCP/ping/socket **vẫn chạy bằng poll** (đọc đúng byte),
# 0 PANIC.
negative_net_no_irq() {
    local log image saved
    FAILS=0
    CHECKS=0
    image="$(build_image_net_no_irq)"
    [ -f "$image" ] || die "không thấy ảnh ca âm $image"
    VS_PAGER_ONLY= saved="$IMAGE" IMAGE="$image"
    log="$(IMAGE="$image" boot netnoirq 1 0)"
    IMAGE="$saved"
    if has "$log" '^# net: irq none stage=set_notification code=8 mode=poll bound=0$'; then
        good "net-no-irq: fail-closed '# net: irq none stage=set_notification code=8 mode=poll'"
    else
        bad "net-no-irq: thiếu dòng fail-closed của driver mạng"
    fi
    has "$log" '^# net: irq_stats bound=0 irq_wakes=0 irq_timeouts=0 acks=0 isr_hits=0 ack_err=0 ' \
        && good "net-no-irq: 0 ngắt, 0 Ack (line chưa enable — không nuốt ngắt)" \
        || bad "net-no-irq: phải in irq_stats bound=0 … irq_wakes=0 acks=0"
    has "$log" '^# net: dhcp ip=10\.0\.2\.15 ' && good "net-no-irq: DHCP vẫn lên bằng poll" \
        || bad "net-no-irq: DHCP phải chạy được bằng poll"
    has "$log" '^# net: ping 10\.0\.2\.2 ok ' && good "net-no-irq: ping vẫn đúng bằng poll" \
        || bad "net-no-irq: ping phải chạy được bằng poll"
    has "$log" '^# net: tcp connect 10\.0\.2\.2:45678 state=closed ' && good "net-no-irq: TCP vẫn chạy bằng poll" \
        || bad "net-no-irq: TCP session phải chạy được bằng poll"
    has "$log" '^PANIC' && bad "net-no-irq: có PANIC" || good "net-no-irq: không PANIC"
    has "$log" '^# general: ' || bad "net-no-irq: thiếu dòng '# general:'"
    has "$log" '^# fs: mount ok ' && good "net-no-irq: FS vẫn mount" || bad "net-no-irq: FS phải mount"
    [ "$FAILS" -eq 0 ] || return 1
    good "net-no-irq: ca âm fail-closed xanh (0 ngắt, 0 nuốt, poll dự phòng vẫn đúng byte)"
}

main() {
    find_tools
    if [ "$NEG" = "order-selftest" ]; then
        negative_order_selftest
    elif [ "$NEG" = "iommu-dma" ]; then
        [ "$BUILD" = 1 ] && build_image
        find_tools
        [ -f "$IMAGE" ] || die "không thấy ảnh $IMAGE (bỏ --no-build)"
        build_bigfile
        build_fsutil
        write_script
        negative_iommu_dma
    elif [ "$NEG" = "blk-no-irq" ]; then
        [ "$BUILD" = 1 ] && write_script
        find_tools
        build_bigfile
        build_fsutil
        write_script
        negative_blk_no_irq
    elif [ "$NEG" = "net-no-irq" ]; then
        [ "$BUILD" = 1 ] && write_script
        find_tools
        build_bigfile
        build_fsutil
        write_script
        negative_net_no_irq
    elif [ "$NEG" = "pager" ]; then
        [ "$BUILD" = 1 ] && build_image
        find_tools
        [ -f "$IMAGE" ] || die "không thấy ảnh $IMAGE (bỏ --no-build)"
        build_bigfile
        build_fsutil
        write_script
        negative_pager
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
        # Ca dương giữ **nguyên** hợp đồng `product-general` (netsrv **sống** tới halt ⇒
        # `mappings_peak > 64`, `# general: … ok=1`): **có** `-netdev`, **không** gắn thiết bị
        # `virtio-iommu` ⇒ đường cũ `IOVA = PA` (0 đổi byte/hành vi).
        #
        # **`KT-456`** — bằng chứng **bảo vệ DMA thật** là ca riêng `--negative iommu-dma` (cùng
        # ảnh, `virtio-iommu-pci` + `virtio-blk,iommu_platform=on`, **không** `-netdev`).
        # Lý do tách (đo được, nợ ghi trong báo cáo `KT-456`): khi có **thêm** `virtio-net` trên
        # cùng bus, `IOSpace.Attach(bdf blk)` trả `NotSupported` ⇒ driver không nhận
        # `VIRTIO_F_ACCESS_PLATFORM` ⇒ QEMU từ chối `FEATURES_OK` của `virtio-blk`; đường
        # netsrv+IOMMU cùng boot cần vòng sửa tiếp (không đủ ngân sách `KT-456`).
        log="$(boot positive 1 0)"
        cp -f "$log" "$LOGDIR/positive.log" 2>/dev/null || true
        FAILS=0
        CHECKS=0
        check_positive "$log"
        # Trần `.corespace` phải chứa **đủ** model General (703.944 B = M3' 128/4096) — đo trên ELF thật.
        if bash "$HERE/budget.sh" "$IMAGE" product-general >"$LOGDIR/budget.log" 2>&1; then
            local cs
            cs="$(sed -n 's/^# image=.* corespace=\([0-9][0-9]*\).*/\1/p' "$LOGDIR/budget.log" | head -1)"
            if [ -n "$cs" ] && [ "$cs" -ge 703944 ]; then
                good "budget: .corespace=$cs ≥ 703944 B (Machine<UntypedStore> NOLOAD)"
            else
                bad "budget: .corespace=${cs:-?} < 703944 B"
            fi
        else
            bad "budget: budget.sh ĐỎ trên ảnh product-general"
        fi
    fi
    echo "# product-general: checks=$CHECKS fails=$FAILS logdir=$LOGDIR"
    [ "$FAILS" -eq 0 ]
}

main
