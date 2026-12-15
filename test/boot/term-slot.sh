#!/usr/bin/env bash
# SPDX-License-Identifier: MIT OR Apache-2.0
# **`KT-825`** (`DM-02`, Chặng U2) — runner QEMU **đỏ-trước → xanh** cho trần `MAX_PROCS`
# (`user::MAX_PROCS`) trên riscv64: **một** rig `proc_termsrv`, **một** ELF (`termsrv_qemu.elf`),
# **hai** ảnh chỉ khác feature:
#
#   * **ĐỎ** — `--features product-all,term-slot-red` (KHÔNG `profile-general` ⇒ `MAX_PROCS = 6`,
#     bảng 6 ô). Rig cố nạp tiến trình U-mode **thứ 7** (ô `6`) ⇒ phải **bị từ chối có tên**:
#     `# product term: load that bai kind=SlotRange slot=6 max=6 failclos=1` — KHÔNG có dòng
#     `# product term: u-mode rig`, KHÔNG có `# term: up ok=1`, KHÔNG `PANIC` (fail-closed, boot
#     vẫn chạy tới vòng shell).
#   * **XANH** — `--features product-general` (`profile-general` ⇒ `MAX_PROCS = 12`, bảng 12 ô).
#     Cùng rig/ELF nạp thành công ô `6`: kernel in `# product term: u-mode rig ep=9 tcb=<n>
#     slot=6 max=12 mappings=<m> termsrv=1 shell_ep=53`, U-mode in `# term: up ok=1`,
#     `# term: core put=1 get_end=1 out=2 ok=1` (lõi `vifast-termsrv` chạy trong U-mode),
#     `# term: register name=term ep=9 ok=1 cap=ok` (`ns.vidl` — tên `term`), và halt in
#     `# product halt term: u-mode_exit=-1 ran=1 slot=6 max=12` (sống tới halt). Cùng boot có
#     **7 ô tác vụ U-mode** đã nạp: `procsrv` 0, `shell` 1, `netsrv` 2, probe PCI 3, `fs_qemu` 4,
#     `namesrv` 5, `termsrv` 6 — runner kiểm cả sáu dấu vết còn lại của log.
#
# Không đổi `spec/`/`tools/`: rig dùng cspace riêng (ô `9` = `Endpoint` dịch vụ, `28` = `NS_EP`
# copy, `29` = `Reply`, `30` = SC, `35` = VSpace, `45` = IPC buffer; cnode gốc ô `53` = copy
# `Endpoint` dịch vụ cho shell — khuôn A1) — **0 hàng `ep` mới**
# (`ns_layout::ROWS`/`check-boot-abi.py` giữ nguyên).
#
# Dùng:
#   bash test/boot/term-slot.sh [--no-build] [--print-logdir] [--help]
#
# Exit: 0 = cả ca đỏ lẫn ca xanh đúng; 1 = có phép kiểm đỏ; 2 = lỗi môi trường/cấu hình.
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
FSUTIL="${KT825_FSUTIL:-$TD/release/vifast-fsutil}"
LOGDIR="${KT825_LOGDIR:-$(v2_env_logdir kt825-term-slot KT825_LOGDIR)}"
BUILD=1
QEMU=""
SBI=""
TIMEOUT_DS=1200 # 120 s: boot đầy đủ general (DHCP + FS mount + vishell)
READY_DS=300
CHECKS=0
FAILS=0

die() {
    echo "term-slot.sh: $*" >&2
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
    sed -n '1,32p' "${BASH_SOURCE[0]}" | sed 's/^# \{0,1\}//'
}

while [ $# -gt 0 ]; do
    case "$1" in
        --no-build) BUILD=0; shift ;;
        --print-logdir) echo "$LOGDIR"; exit 0 ;;
        -h | --help) usage; exit 0 ;;
        *) die "tham số lạ: $1" ;;
    esac
done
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

# Dựng một ảnh theo bộ feature, bản sao riêng trong `$LOGDIR` (hai ảnh khác feature không giẫm
# nhau trong `target/release`).
build_image() { # <tên-bản-sao> <features>
    local out="$LOGDIR/$1" features="$2"
    if [ "$BUILD" = 0 ] && [ -f "$out" ]; then return 0; fi
    ( cd "$V2_ROOT/kernel" &&
        cargo build -p vifast-kbin-riscv64 --target "$TARGET" --release \
            --features "$features" ) >"$LOGDIR/build-$1.log" 2>&1 ||
        die "build ảnh ($features) FAIL (xem $LOGDIR/build-$1.log)"
    cp -f "$IMG_DIR/vifast-kbin-riscv64" "$out" || die "không copy được ảnh $1"
}

build_fsutil() {
    [ -x "$FSUTIL" ] && return 0
    ( cd "$V2_ROOT" && CARGO_TARGET_DIR="$TD" cargo build --release -p vifast-fsutil ) \
        >"$LOGDIR/fsutil-build.log" 2>&1 || die "build vifast-fsutil FAIL"
}

# Kịch bản tối thiểu: một lệnh `echo` — vishell chạy xong thì thoát ⇒ `shell_exit` + `# product halt:`.
write_script() {
    cat >"$LOGDIR/vishell.vs" <<'VS'
echo xin chao
VS
}

seed_disk() { # <disk> <with-script 0|1>
    local disk="$1" script="$2"
    rm -f "$disk"
    dd if=/dev/zero of="$disk" bs=1024 count=4096 >/dev/null 2>&1 || return 1
    "$FSUTIL" mkfs "$disk" >/dev/null || return 1
    [ -f "$ELFS/vishell.elf" ] || return 1
    "$FSUTIL" put-file "$disk" /vishell.elf "$ELFS/vishell.elf" || return 1
    if [ "$script" = 1 ]; then
        "$FSUTIL" put-file "$disk" /vishell.vs "$LOGDIR/vishell.vs" || return 1
    fi
    "$FSUTIL" get "$disk" /vishell.elf >"$LOGDIR/vishell.elf.get" || return 1
    cmp -s "$LOGDIR/vishell.elf.get" "$ELFS/vishell.elf" || return 1
}

has() {
    LC_ALL=C grep -aq -- "$2" "$1" 2>/dev/null
}

# Một boot QEMU: `netdev` 0|1, `cmd` = dòng gõ vào shell (`-` = không gõ), `wait_pat` =
# regex chờ trước khi giết ảnh. Trả đường dẫn log.
boot() { # <tên> <ảnh> <có script 0|1> <netdev 0|1> <lệnh|-> <regex chờ>
    local name="$1" image="$2" script="$3" netdev="$4" cmd="$5" wait_pat="$6"
    local disk="$LOGDIR/disk.$name.img"
    local log="$LOGDIR/$name.log"
    local fifo="$LOGDIR/fifo.$name.$$"
    local pid waited net="" sent=0
    seed_disk "$disk" "$script" || die "seed đĩa ($name) bằng vifast-fsutil FAIL"
    if [ "$netdev" = 1 ]; then
        net="-netdev user,id=n0 -device virtio-net-pci,netdev=n0"
    fi
    mkfifo "$fifo" || die "không tạo được FIFO"
    : >"$log"
    # shellcheck disable=SC2086
    (exec "$QEMU" -machine virt,aia=none,aclint=on -bios "$SBI" -kernel "$image" -nographic \
        -cpu rv64 -m 128M -smp 1 -no-reboot \
        -drive "file=$disk,if=none,id=d0,format=raw" -device "virtio-blk-pci,drive=d0" \
        $net <"$fifo" >"$log" 2>&1) &
    pid=$!
    exec 9<>"$fifo"
    if [ "$cmd" != "-" ]; then
        # Ảnh general: chờ prompt shell> rồi gõ đúng một dòng.
        waited=0
        while [ "$waited" -lt "$READY_DS" ] && ! has "$log" '^shell>$'; do
            kill -0 "$pid" 2>/dev/null || break
            sleep 0.1
            waited=$((waited + 1))
        done
        if has "$log" '^shell>$'; then
            printf '%s\n' "$cmd" >&9
            sent=1
        else
            echo "# term-slot: $name KHÔNG lên prompt shell> (xem $log)" >&2
        fi
    fi
    # Chờ dấu hiệu đích (hoặc halt nếu ảnh tự kết thúc).
    waited=0
    while [ "$waited" -lt "$TIMEOUT_DS" ]; do
        has "$log" "$wait_pat" && break
        has "$log" '^# product halt:' && break
        kill -0 "$pid" 2>/dev/null || break
        sleep 0.1
        waited=$((waited + 1))
    done
    if [ "$sent" = 1 ]; then
        # Cho nốt dòng halt/general mà không treo ảnh chết.
        waited=0
        while [ "$waited" -lt 100 ]; do
            has "$log" '^# product halt:' && break
            has "$log" '^# general:' && break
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

# ---- ca ĐỎ: bảng 6 ô, cố nạp ô 6 ⇒ rig từ chối có tên ----
check_red() {
    local log="$1"
    if has "$log" '^# product term: load that bai kind=SlotRange slot=6 max=6 failclos=1'; then
        good "đỏ-trước: ô 6 bị từ chối trên bảng 6 ô (# product term: load that bai kind=SlotRange slot=6 max=6 failclos=1)"
    else
        bad "đỏ-trước: thiếu '# product term: load that bai kind=SlotRange slot=6 max=6 failclos=1'"
    fi
    if has "$log" '^# product term: u-mode rig '; then
        bad "đỏ-trước: KHÔNG được có '# product term: u-mode rig' (6 ô không chứa được 7 tác vụ)"
    else
        good "đỏ-trước: không có dòng rig u-mode của termsrv (ô 6 bị từ chối)"
    fi
    if has "$log" '^# term: up ok=1$'; then
        bad "đỏ-trước: KHÔNG được có '# term: up ok=1' (U-mode thứ 7 không được nạp)"
    else
        good "đỏ-trước: không có '# term: up ok=1' (tác vụ thứ 7 không chạy)"
    fi
    if has "$log" '^# product load: procsrv=' && has "$log" '^# product halt: '; then
        good "đỏ-trước: boot vẫn lên và kết thúc sạch (procsrv/shell + '# product halt:')"
    elif has "$log" '^# product load: procsrv=' && has "$log" '^shell>$'; then
        good "đỏ-trước: boot vẫn lên tới prompt shell> (fail-closed ở rig termsrv)"
    else
        bad "đỏ-trước: ảnh không boot tới shell/procsrv (rig từ chối không làm chết boot)"
    fi
    if has "$log" '^PANIC'; then bad "đỏ-trước: có PANIC"; else good "đỏ-trước: không PANIC"; fi
}

# ---- ca XANH: profile-general, bảng 12 ô, đủ 7 ô tác vụ U-mode ----
check_green() {
    local log="$1"
    local mappings
    if LC_ALL=C grep -aqE '^# product term: u-mode rig ep=9 tcb=[0-9]+ slot=6 max=12 mappings=[0-9]+ termsrv=1 shell_ep=53$' "$log"; then
        mappings="$(LC_ALL=C sed -n 's/^# product term: u-mode rig .* mappings=\([0-9][0-9]*\) termsrv=1 shell_ep=53$/\1/p' "$log" | head -1)"
        good "xanh: '# product term: u-mode rig … slot=6 max=12 … termsrv=1 shell_ep=53' (mappings=$mappings)"
    else
        bad "xanh: thiếu '# product term: u-mode rig ep=9 tcb=… slot=6 max=12 mappings=… termsrv=1 shell_ep=53'"
    fi
    if has "$log" '^# term: up ok=1$'; then
        good "xanh: U-mode thứ 7 in '# term: up ok=1'"
    else
        bad "xanh: thiếu '# term: up ok=1' (termsrv_qemu.elf không chạy)"
    fi
    if has "$log" '^# term: core put=1 get_end=1 out=2 ok=1$'; then
        good "xanh: lõi vifast-termsrv chạy trong U-mode ('# term: core put=1 get_end=1 out=2 ok=1')"
    else
        bad "xanh: thiếu '# term: core put=1 get_end=1 out=2 ok=1'"
    fi
    if has "$log" '^# term: register name=term ep=9 ok=1 cap=ok$'; then
        good "xanh: ns.register(name='term') thành công qua NS_EP ô 28"
    else
        bad "xanh: thiếu '# term: register name=term ep=9 ok=1 cap=ok'"
    fi
    if has "$log" '^# product halt term: u-mode_exit=-1 ran=1 slot=6 max=12$'; then
        good "xanh: termsrv sống tới halt ('# product halt term: u-mode_exit=-1 ran=1 slot=6 max=12')"
    else
        bad "xanh: thiếu '# product halt term: u-mode_exit=-1 ran=1 slot=6 max=12'"
    fi
    # Sáu ô còn lại đã dùng trong **cùng** boot: 0 procsrv + 1 shell, 2 netsrv, 3 probe, 4 fs,
    # 5 namesrv — chứng minh đủ 7 ô tác vụ U-mode được nạp (không chỉ riêng termsrv).
    if has "$log" '^# product load: procsrv=' && has "$log" '^# product ns: u-mode rig ' \
        && has "$log" 'namesrv=1' && has "$log" '^# product halt fs: ' \
        && has "$log" '^# product halt net: '; then
        good "xanh: đủ 7 ô U-mode trong một boot (0 procsrv, 1 shell, 2 netsrv, 3 probe PCI, 4 fs_qemu, 5 namesrv, 6 termsrv)"
    else
        bad "xanh: thiếu dấu vết một trong sáu ô cũ (procsrv/shell/netsrv/probe/fs/namesrv)"
    fi
    if has "$log" '^# product halt: '; then
        good "xanh: phiên kết thúc sạch ('# product halt:')"
    else
        bad "xanh: thiếu '# product halt:' (treo?)"
    fi
    if has "$log" '^# general: .* ok=1$'; then
        good "xanh: '# general: … ok=1' (mappings_peak > 64, bytes = Machine<UntypedStore>)"
    else
        bad "xanh: thiếu '# general: … ok=1'"
    fi
    if has "$log" '^PANIC'; then bad "xanh: có PANIC"; else good "xanh: không PANIC"; fi
}

main() {
    find_tools
    if [ "$BUILD" = 1 ]; then
        # Xanh trước (dựng `user-elfs/vishell.elf` cho đĩa), rồi đỏ.
        build_image vifast-kbin-riscv64-general product-general
        build_image vifast-kbin-riscv64-term-slot-red product-all,term-slot-red
    fi
    local green="$LOGDIR/vifast-kbin-riscv64-general"
    local red="$LOGDIR/vifast-kbin-riscv64-term-slot-red"
    [ -f "$green" ] || die "không thấy ảnh xanh $green (bỏ --no-build)"
    [ -f "$red" ] || die "không thấy ảnh đỏ $red (bỏ --no-build)"
    build_fsutil
    write_script

    # ĐỎ: không NIC (bảng 6 ô; boot tới prompt shell), chờ dòng từ chối của rig rồi dừng.
    local log_red log_green
    log_red="$(boot red "$red" 0 0 - '^# product term: load that bai kind=SlotRange ')"
    cp -f "$log_red" "$LOGDIR/red.log" 2>/dev/null || true
    check_red "$log_red"

    # XANH: general đầy đủ (NIC + virtio-blk), gõ `run /vishell.elf` (kịch bản tối thiểu).
    log_green="$(boot green "$green" 1 1 'run /vishell.elf' '^# general:')"
    cp -f "$log_green" "$LOGDIR/green.log" 2>/dev/null || true
    check_green "$log_green"

    echo "# term-slot: checks=$CHECKS fails=$FAILS logdir=$LOGDIR"
    [ "$FAILS" -eq 0 ]
}

main
