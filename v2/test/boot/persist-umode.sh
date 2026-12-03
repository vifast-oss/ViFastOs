#!/usr/bin/env bash
# SPDX-License-Identifier: MIT OR Apache-2.0
# **`KT-422c`** — `test-persist` trên **FS U-mode** (`fs_qemu`: driver `virtio-blk` + `vifast-fs`
# chạy ở U-mode), thay `persist.sh` cũ (7 pha trên `vifast-kbin-ktest-persist` — ảnh đó đã bị xoá
# cùng `proc_fs`/`suite-persist` khi cutover).
#
# Hợp đồng tối thiểu của DoD `KT-422c` mục 2 (bền qua **reboot QEMU thật**):
#   boot A (tiến trình QEMU 1): `write /persist.txt hello` → `sync` → `exit`  (ghi xuống đĩa thật)
#   boot B (tiến trình QEMU 2, **cùng** ảnh đĩa): `cat /persist.txt` → `# shell: cat ok … hello`
#   kiểm **độc lập phía host** sau mỗi boot (không tin kernel): `vifast-fsutil get` so **từng byte**
#   + `vifast-fsutil fsck` sạch.
#
# Bằng chứng TAP: `1..N` + `ok n - <nhãn>`; exit 0 = xanh, 1 = đỏ, 2 = lỗi môi trường,
# 3 = TỪ CHỐI ĐO (ảnh không chứng minh nguồn gốc — KT-86/D2-125.3).
#
# Dùng:
#   bash v2/test/boot/persist-umode.sh
#   KT422C_PERSIST_LOGDIR=/tmp/kt422c-persist bash v2/test/boot/persist-umode.sh
set -u

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
V2_ROOT="$(cd "$HERE/../.." && pwd)"
REPO_ROOT="$(cd "$V2_ROOT/.." && pwd)"
# shellcheck source=/dev/null
. "$HERE/lib/env.sh"
TARGET="riscv64gc-unknown-none-elf"
MANIFEST="$V2_ROOT/kernel/Cargo.toml"
FSUTIL_BIN="$V2_ROOT/target/release/vifast-fsutil"
IMAGE="${CARGO_TARGET_DIR:-$V2_ROOT/kernel/target}/$TARGET/release/vifast-kbin-riscv64"
LOGDIR="$(v2_env_logdir kt422c-persist KT422C_PERSIST_LOGDIR nopid)"
SMP=1
READY_DS=200   # 20 s tới `shell>`
TIMEOUT_DS=400 # 40 s/boot
CHECKS=0
FAILS=0

die() { echo "persist-umode: $*" >&2; exit 2; }
good() { CHECKS=$((CHECKS + 1)); echo "ok $CHECKS - $1"; }
bad() { CHECKS=$((CHECKS + 1)); FAILS=$((FAILS + 1)); echo "not ok $CHECKS - $1"; }
has() { LC_ALL=C grep -a -q -E "$2" "$1" 2>/dev/null; }

mkdir -p "$LOGDIR" || die "không tạo được $LOGDIR"

# --- 0) ảnh: chỉ dùng ảnh đã build (runner T2 build trước); thiếu ⇒ lỗi môi trường.
[ -f "$IMAGE" ] || die "không thấy ảnh $IMAGE (build: cargo build -p vifast-kbin-riscv64 --release --features product-all)"
# **KT-86/D2-125.3** — log/ảnh phải chứng minh nguồn gốc: cần dòng `# build:` trong image? Ảnh này
# in dòng build lúc boot (KT-89) nên kiểm ở log boot A thay vì đọc ELF.

QEMU="$(command -v qemu-system-riscv64 || true)"
[ -n "$QEMU" ] || die "không có qemu-system-riscv64"
SBI="${OPENSBI:-}"
if [ -z "$SBI" ]; then
    for c in /opt/homebrew/share/qemu/opensbi-riscv64-generic-fw_dynamic.bin \
        /usr/share/qemu/opensbi-riscv64-generic-fw_dynamic.bin; do
        [ -f "$c" ] && SBI="$c" && break
    done
fi
[ -f "${SBI:-/nonexistent}" ] || die "không thấy OpenSBI fw_dynamic (đặt OPENSBI=...)"

# --- 1) fsutil (host) để seed/kiểm đĩa — cùng crate `vifast-fs` với dịch vụ U-mode.
build_fsutil() {
    ( cd "$V2_ROOT" && cargo build --release -p vifast-fsutil ) >"$LOGDIR/kt422c-fsutil-build.log" 2>&1 ||
        die "build vifast-fsutil FAIL (xem $LOGDIR/kt422c-fsutil-build.log)"
    # `product-riscv64.sh` dùng `$V2_ROOT/target/release/...`; giữ cùng đường.
    [ -f "$FSUTIL_BIN" ] || die "không thấy $FSUTIL_BIN"
}
build_fsutil

DISK="$LOGDIR/disk.persist.img"
rm -f "$DISK"
dd if=/dev/zero of="$DISK" bs=1024 count=4096 >/dev/null 2>&1 || die "không tạo được đĩa"
"$FSUTIL_BIN" mkfs "$DISK" >/dev/null || die "mkfs FAIL"

# --- 2) một boot: gửi danh sách lệnh (mỗi dòng `lệnh<TAB>regex evidence`) rồi `exit`, chờ halt.
# $1 = log, $2 = tên boot, $3.. = "cmd|regex" pairs.
boot() {
    local log="$1" name="$2"
    shift 2
    local fifo="$LOGDIR/fifo.$name.$$" pid waited rc=0
    rm -f "$fifo"
    mkfifo "$fifo" || die "không tạo được FIFO"
    local args=(-machine virt,aia=none,aclint=on -bios "$SBI" -kernel "$IMAGE" -nographic
        -cpu rv64 -m 128M -smp "$SMP" -no-reboot
        -drive "file=$DISK,if=none,id=d0,format=raw" -device "virtio-blk-pci,drive=d0"
        # **`KT-422c`** — kèm NIC như ảnh sản phẩm thật: `fs_qemu` dùng lại `Untyped` 8 MiB của
        # netsrv (đường **không** NIC dùng `proc_fs_srv::arena` và là nợ riêng của hồ sơ soak).
        -netdev user,id=n0 -device virtio-net-pci,netdev=n0)
    : >"$log"
    (exec "$QEMU" "${args[@]}" <"$fifo" >"$log" 2>&1) &
    pid=$!
    exec 9<>"$fifo"
    waited=0
    while [ "$waited" -lt "$READY_DS" ] && ! has "$log" '^shell>$'; do
        kill -0 "$pid" 2>/dev/null || break
        sleep 0.1
        waited=$((waited + 1))
    done
    if ! has "$log" '^shell>$'; then
        kill "$pid" 2>/dev/null || true
        wait "$pid" 2>/dev/null || true
        exec 9>&-
        rm -f "$fifo"
        return 1
    fi
    local pair cmd re n
    for pair in "$@"; do
        cmd="${pair%%|*}"
        re="${pair#*|}"
        printf '%s\n' "$cmd" >&9
        n=0
        while [ "$n" -lt 200 ]; do
            has "$log" "$re" && break
            kill -0 "$pid" 2>/dev/null || break
            sleep 0.05
            n=$((n + 1))
        done
        if ! has "$log" "$re"; then
            rc=1
        fi
    done
    printf 'exit\n' >&9
    waited=0
    while [ "$waited" -lt "$TIMEOUT_DS" ]; do
        kill -0 "$pid" 2>/dev/null || break
        sleep 0.1
        waited=$((waited + 1))
    done
    kill "$pid" 2>/dev/null || true
    wait "$pid" 2>/dev/null && rc=$?
    exec 9>&-
    rm -f "$fifo"
    return "$rc"
}

echo "TAP version 13"

# --- 3) boot A: ghi `/persist.txt` (FS U-mode, có `sync` = flush thật xuống virtio-blk).
LOGA="$LOGDIR/kt422c-persist-a.log"
boot "$LOGA" a 'write /persist.txt hello|^# shell: write /persist\.txt bytes=5 sync=ok$' \
    'df|^# shell: df [0-9]+/[0-9]+ block$' || true
if has "$LOGA" '^# fs: mount ok '; then
    good "boot A: FS U-mode mount ok (# fs: mount ok)"
else
    bad "boot A: thiếu '# fs: mount ok'"
fi
if has "$LOGA" '^# shell: write /persist\.txt bytes=5 sync=ok$'; then
    good "boot A: write /persist.txt sync=ok qua FS U-mode"
else
    bad "boot A: thiếu '# shell: write /persist.txt bytes=5 sync=ok'"
fi
if has "$LOGA" '^PANIC'; then bad "boot A: PANIC"; else good "boot A: không PANIC"; fi
if has "$LOGA" '^# shell: df [0-9]+/[0-9]+ block$'; then
    good "boot A: df qua FS U-mode (# shell: df …)"
else
    bad "boot A: thiếu '# shell: df …'"
fi

# --- 4) kiểm **host** sau boot A: đọc thẳng ảnh đĩa (không tin kernel).
GETA="$LOGDIR/kt422c-persist-a.get"
if "$FSUTIL_BIN" get "$DISK" /persist.txt >"$GETA" 2>"$LOGDIR/kt422c-persist-a.get.err"; then
    if [ "$(cat "$GETA")" = "hello" ]; then
        good "host: /persist.txt trên đĩa = 'hello' (vifast-fsutil, độc lập kernel)"
    else
        bad "host: /persist.txt sai nội dung ('$(cat "$GETA")')"
    fi
else
    bad "host: vifast-fsutil get /persist.txt FAIL"
fi
if "$FSUTIL_BIN" fsck "$DISK" >"$LOGDIR/kt422c-persist-a.fsck" 2>&1; then
    good "host: fsck sạch sau boot A"
else
    bad "host: fsck KHÔNG sạch sau boot A"
fi

# --- 5) boot B (tiến trình QEMU **mới**, cùng đĩa): đọc lại đúng byte.
LOGB="$LOGDIR/kt422c-persist-b.log"
boot "$LOGB" b 'cat /persist.txt|^# shell: cat ok bytes=5 first=hello$' || true
if has "$LOGB" '^# shell: cat ok bytes=5 first=hello$'; then
    good "boot B: cat /persist.txt đúng 'hello' sau reboot QEMU thật"
else
    bad "boot B: thiếu '# shell: cat ok bytes=5 first=hello' (mất dữ liệu qua reboot)"
fi
if has "$LOGB" '^# fs: mount ok '; then
    good "boot B: FS U-mode mount lại đĩa (replay journal)"
else
    bad "boot B: thiếu '# fs: mount ok' ở boot B"
fi
if has "$LOGB" '^PANIC'; then bad "boot B: PANIC"; else good "boot B: không PANIC"; fi

echo
echo "# persist-umode: checks=$CHECKS fails=$FAILS logdir=$LOGDIR"
[ "$FAILS" -eq 0 ] || exit 1
exit 0
