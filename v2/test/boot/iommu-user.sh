#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0 OR MIT
# **`KT-451`** (`D2-314` Đợt 3, đóng nợ **`F4` PA (a)** của `D2-275` §2) — runner **bằng chứng
# QEMU** cho tổ hợp `user + iommu`: **tiến trình U-mode thật** gọi bốn syscall IOMMU
# (`IOSpace.Attach` → `Frame.MapIo` → `IOSpace.Flush` → `Frame.UnmapIo`) trên
# `-device virtio-iommu-pci`, qua **năm pha** `prepare → unlock → hook → lock → commit`
# (`v2/kernel/vifast-plat-riscv64/src/iommu_user.rs`).
#
# # Vì sao runner riêng
#
# Ảnh `ktest-iommu-user` là **ảnh duy nhất** bật đồng thời `user` + `iommu` (trước `KT-451` tổ
# hợp đó bị `compile_error!` chặn ở `plat-riscv64/src/lib.rs`). `ktest.sh` giữ **9 ảnh cũ** với
# `expected.txt` / `-smp` matrix / TAP đếm riêng của chúng — thêm ảnh thứ mười vào đó sẽ đổi
# `expected.txt`, thời gian T2 và bảng TAP của cả bộ. Runner này boot **đúng một** ảnh, kiểm
# **dòng bằng chứng** + TAP của chính nó, và chạy cổng ngân sách ảnh (`budget.sh`).
#
# # Phép kiểm (tất cả **bắt buộc**)
#
#   * `ok 1 - iommu u syscalls` — U-mode in `attach err=0 domain=0`, `map err=0
#     iova=0x10001000`, `flush err=0`, `unmap err=0` (giá trị `a0` **thật** của syscall) và kernel
#     kiểm độc lập `IoTable`: `attached=1 domain=0 bdf=0x10 n_maps=0`, `ios=1 objmem=1 caps=1`;
#   * `ok 2 - iommu u hooks` — hook **phần cứng** chạy ngoài `with_machine`: `maps≥1 unmaps≥1
#     flushes≥1 requests≥3 errors=0`, ca âm `unmap2 err=11`;
#   * `ok 3 - iommu u ca am dma` — ca âm DMA: `reason=UNMAPPED abi=11 canary_intact=1` (thiết bị
#     **không** ghi được vào `Frame` của U-mode khi IOVA đã bị `Frame.UnmapIo`), cộng **đối chứng
#     dương** `mapped=1 len=16 wrote=1` (map lại **cùng** IOVA ⇒ cùng request đó ghi được thật).
#     (QEMU vẫn đẩy `used` cho descriptor dù DMA bị IOMMU chặn ⇒ `fill` có thể là `ok`; phép kiểm
#     là **fault UNMAPPED + canary nguyên vẹn**, không phải `timeout`.)
#   * `ok 4 - iommu u revoke hooks` — **sáu móc revoke**: `# iommu u revoke: mapping=1 revoke=1
#     teardown_unmaps≥1 detach=1 errors=0 ios=1 objmem=1 caps=1` — `revoke` `IOSpace` trong cửa sổ
#     teardown (`with_teardown_window`): hook `unmap` + `detach` chỉ **ghi nhận** trong khoá rồi
#     chạy thật ở `drain` **ngoài** BKL (bộ đếm `unmap` của driver tăng đúng một; `rng_init` sau
#     đó trả `NoDevice` ⇒ `DETACH` đã tới thiết bị).
#
# Dùng:
#   bash v2/test/boot/iommu-user.sh               # build + boot + chấm TAP/evidence/budget
#   KT451_SKIP_BUILD=1 bash v2/test/boot/iommu-user.sh    # dùng ảnh đã build
#   bash v2/test/boot/iommu-user.sh --check-log <log>     # chấm lại một log (không QEMU)
#   bash v2/test/boot/iommu-user.sh --smp 2               # boot với -smp 2 (ảnh không bắt buộc)
set -u

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# shellcheck source=../../bin/lib/os-root.sh
. "$HERE/../../bin/lib/os-root.sh"
os_root_init "$HERE"
V2_ROOT="$OS_SRC"
TARGET=riscv64gc-unknown-none-elf
FEATURES="ktest,suite-iommu-user"
BUDGET="$HERE/budget.sh"
# Bộ thiết bị: virtio-iommu **trước**, thiết bị DMA **sau** nó (`iommu_platform=on` +
# `disable-legacy=on`: QEMU từ chối legacy/transitional khi `VIRTIO_F_ACCESS_PLATFORM` được hỗ
# trợ) — cùng chuỗi `ktest.sh` dùng cho ảnh `ktest-iommu` (`KT-419d`).
QEMU_DEVS=(-device virtio-iommu-pci,granule=4k -device virtio-rng-pci,iommu_platform=on,disable-legacy=on)
LOGDIR="${KT451_LOGDIR:-${V2_RUN_TMP:-${TMPDIR:-/tmp}}/kt451-iommu-user}"
TARGET_DIR="${CARGO_TARGET_DIR:-$V2_ROOT/kernel/target}"
IMAGE="$TARGET_DIR/$TARGET/release/vifast-kbin-ktest-iommu-user"
SMP="${KT451_SMP:-1}"
TIMEOUT_DS="${KT451_TIMEOUT_DS:-300}"
SBI="${OPENSBI:-}"
export PATH="$HOME/.cargo/bin:/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin:$PATH"

die() {
    echo "iommu-user.sh: $*" >&2
    exit 2
}

find_tools() {
    QEMU="$(command -v qemu-system-riscv64 || true)"
    [ -n "$QEMU" ] || die "không có qemu-system-riscv64"
    QEMU_VERSION="$("$QEMU" --version 2>/dev/null | sed -n '1s/.*version \([0-9][0-9]*\.[0-9][0-9]*\).*/\1/p')"
    [ -n "$QEMU_VERSION" ] || die "không đọc được phiên bản QEMU"
    if [ -z "$SBI" ]; then
        for c in /opt/homebrew/share/qemu/opensbi-riscv64-generic-fw_dynamic.bin \
            /usr/share/qemu/opensbi-riscv64-generic-fw_dynamic.bin \
            /usr/local/share/qemu/opensbi-riscv64-generic-fw_dynamic.bin; do
            if [ -f "$c" ]; then
                SBI="$c"
                break
            fi
        done
    fi
    [ -f "${SBI:-/nonexistent}" ] || die "không tìm thấy OpenSBI fw_dynamic (đặt OPENSBI=...)"
    echo "# qemu $QEMU_VERSION ($QEMU)"
    echo "# opensbi $SBI"
}

build_image() {
    command -v cargo >/dev/null 2>&1 || die "không có cargo"
    if [ "${KT451_SKIP_BUILD:-0}" = "1" ]; then
        return 0
    fi
    echo "# build ảnh test riscv64 (--features $FEATURES)" >&2
    if ! (cd "$V2_ROOT/kernel" && cargo build -p vifast-kbin-riscv64 --bin vifast-kbin-ktest \
        --target "$TARGET" --release --features "$FEATURES" --offline >"$LOGDIR/build.log" 2>&1); then
        tail -25 "$LOGDIR/build.log" >&2
        die "build ảnh $FEATURES FAIL"
    fi
    mkdir -p "$(dirname "$IMAGE")"
    cp "$TARGET_DIR/$TARGET/release/vifast-kbin-ktest" "$IMAGE"
}

qemu_boot() {
    local out="$1"
    local -a args=(
        -machine virt,aia=none,aclint=on -bios "$SBI"
        -kernel "$IMAGE" -nographic -cpu rv64 -m 128M -smp "$SMP" -no-reboot
    )
    # shellcheck source=/dev/null
    . "$HERE/qemu_guard.sh"
    qg_init || die "qemu_guard: không khởi tạo được"
    qg_boot "$out" "$TIMEOUT_DS" "$QEMU" "${args[@]}" ${QEMU_DEVS[@]+"${QEMU_DEVS[@]}"} || {
        echo "# QEMU không thoát sạch (rc=$QG_LAST_RC) — log $out" >&2
    }
    return 0
}

# `check_log <log>` — chấm TAP + mọi dòng bằng chứng **bắt buộc**; trả 0 ⇔ xanh.
check_log() {
    local log="$1" bad=0
    [ -f "$log" ] || {
        echo "không thấy log $log" >&2
        return 1
    }
    grep -qE '^TAP version 13$' "$log" || {
        echo "thiếu 'TAP version 13'" >&2
        bad=1
    }
    grep -qE '^1\.\.4$' "$log" || {
        echo "thiếu kế hoạch '1..4'" >&2
        bad=1
    }
    if grep -qE '^not ok ' "$log"; then
        echo "có dòng 'not ok' (TAP đỏ)" >&2
        grep -E '^not ok ' "$log" >&2
        bad=1
    fi
    local n
    n="$(grep -cE '^ok [0-9]+ - ' "$log" || true)"
    [ "${n:-0}" -eq 4 ] || {
        echo "số TAP ok=$n khác 4" >&2
        bad=1
    }
    grep -qE '^ok 1 - iommu u syscalls$' "$log" || {
        echo "thiếu 'ok 1 - iommu u syscalls'" >&2
        bad=1
    }
    grep -qE '^ok 2 - iommu u hooks$' "$log" || {
        echo "thiếu 'ok 2 - iommu u hooks'" >&2
        bad=1
    }
    grep -qE '^ok 3 - iommu u ca am dma$' "$log" || {
        echo "thiếu 'ok 3 - iommu u ca am dma'" >&2
        bad=1
    }
    grep -qE '^ok 4 - iommu u revoke hooks$' "$log" || {
        echo "thiếu 'ok 4 - iommu u revoke hooks'" >&2
        bad=1
    }
    # Bốn syscall trả `Ok (0)` — in từ `a0` thật của syscall, không hardcode.
    grep -qE '^# iommu u: attach err=0 domain=[0-9]+$' "$log" || {
        echo "thiếu '# iommu u: attach err=0 domain=…'" >&2
        bad=1
    }
    grep -qE '^# iommu u: map err=0 iova=0x10001000$' "$log" || {
        echo "thiếu '# iommu u: map err=0 iova=0x10001000'" >&2
        bad=1
    }
    grep -qE '^# iommu u: flush err=0$' "$log" || {
        echo "thiếu '# iommu u: flush err=0'" >&2
        bad=1
    }
    grep -qE '^# iommu u: unmap err=0$' "$log" || {
        echo "thiếu '# iommu u: unmap err=0'" >&2
        bad=1
    }
    # Ca âm tầng ABI + bảng core độc lập của kernel.
    grep -qE '^# iommu u: unmap2 err=11 expect=11$' "$log" || {
        echo "thiếu ca âm '# iommu u: unmap2 err=11'" >&2
        bad=1
    }
    grep -qE '^# iommu u core: entered=1 exit=0 attached=1 domain=[0-9]+ bdf=0x[0-9a-f]+ n_maps=0 mapping_alive=0 .*ios=1 objmem=1 caps=1$' "$log" || {
        echo "thiếu '# iommu u core: … attached=1 … n_maps=0 … ios=1 objmem=1 caps=1'" >&2
        bad=1
    }
    grep -qE '^# iommu u hooks: maps=[1-9][0-9]* unmaps=[1-9][0-9]* flushes=[1-9][0-9]* requests=[3-9][0-9]* errors=0$' "$log" || {
        echo "thiếu '# iommu u hooks: maps≥1 unmaps≥1 flushes≥1 requests≥3 errors=0'" >&2
        bad=1
    }
    # Ca âm DMA + đối chứng dương.
    grep -qE '^# iommu u dma: ring=1 init=1 fill=[a-z]+ faults=[1-9][0-9]* reason=UNMAPPED abi=11 canary_intact=1 ' "$log" || {
        echo "thiếu '# iommu u dma: … reason=UNMAPPED abi=11 canary_intact=1'" >&2
        bad=1
    }
    grep -qE '^# iommu u dma duong: mapped=1 len=16 wrote=1$' "$log" || {
        echo "thiếu đối chứng dương '# iommu u dma duong: mapped=1 len=16 wrote=1'" >&2
        bad=1
    }
    # **Sáu móc revoke**: teardown chạy hook phần cứng **ngoài** BKL (sink hoãn → drain).
    grep -qE '^# iommu u revoke: mapping=1 revoke=1 teardown_unmaps=[1-9][0-9]* detach=1 errors=0 ios=1 objmem=1 caps=1$' "$log" || {
        echo "thiếu '# iommu u revoke: mapping=1 revoke=1 teardown_unmaps≥1 detach=1 errors=0 ios=1 objmem=1 caps=1'" >&2
        bad=1
    }
    grep -qE '^# iommu u done: taps=4 fails=0 ok=1 canary_intact=1 ' "$log" || {
        echo "thiếu '# iommu u done: taps=4 fails=0 ok=1 canary_intact=1'" >&2
        bad=1
    }
    grep -qE '^PANIC: KT-451 iommu U-mode attach/map/flush/unmap xong \(4 TAP, 0 fail\)$' "$log" || {
        echo "thiếu dòng kết 'PANIC: KT-451 … (4 TAP, 0 fail)'" >&2
        bad=1
    }
    return "$bad"
}

main() {
    mkdir -p "$LOGDIR" 2>/dev/null || true
    find_tools
    build_image
    [ -f "$IMAGE" ] || die "không thấy ảnh $IMAGE (bật build hoặc đặt KT451_SKIP_BUILD=0)"
    # Ngân sách ảnh: `.data+.sdata+.bss+.sbss` ≤ 262.144 B (D2-72 Q5) — ảnh kiểm cũng chịu.
    bash "$BUDGET" "$IMAGE" ktest-iommu-user || die "budget ảnh ktest-iommu-user VƯỢT trần"
    local log="$LOGDIR/kt451-iommu-user-smp$SMP.log"
    qemu_boot "$log"
    if check_log "$log"; then
        echo "ok 1 - iommu-user.sh: U-mode that goi IOSpace.Attach + Frame.MapIo + IOSpace.Flush + Frame.UnmapIo (Ok 0) + ca am DMA (canary_intact=1) + doi chung duong"
        echo "# log: $log"
        return 0
    fi
    echo "not ok 1 - iommu-user.sh: bang chung U-mode/IOMMU DO (log $log)" >&2
    return 1
}

case "${1:-}" in
--check-log)
    [ -n "${2:-}" ] || die "--check-log cần đường dẫn log"
    if check_log "$2"; then
        echo "ok - --check-log: log đạt mọi phép kiểm"
        exit 0
    fi
    echo "not ok - --check-log: log ĐỎ" >&2
    exit 1
    ;;
--help | -h)
    sed -n 's/^# \{0,1\}//p' "$0" | sed -n '1,40p'
    exit 0
    ;;
"")
    main
    ;;
*)
    die "tham số lạ: $1"
    ;;
esac
