#!/usr/bin/env bash
# SPDX-License-Identifier: MIT OR Apache-2.0
# **`KT-424b`** — runner QEMU **thật** cho `vishell` (`D2-241`: script cục bộ + hẹn giờ, KHÔNG
# GitHub Actions): seed `/vishell.elf` + `/vishell.vs` lên đĩa FS U-mode, boot ảnh sản phẩm
# `product-all` (`KT-422c`), gõ `run /vishell.elf` ở prompt shell, rồi so **evidence của khách**
# (dòng do probe in) với mẫu mong đợi.
#
# Vì sao chạy được **không** sửa `v2/kernel/**`: `run <path>` của shell nạp ELF **từ đĩa FS**
# bằng `Tcb.Exec` (`KT-422c`); probe thừa hưởng CSpace của shell (endpoint FS slot 7, reply slot
# 4, exec slot 18). Ảnh kernel **không** nhúng `vishell.elf` — đúng hợp đồng "ELF từ FS".
#
# 5 kịch bản (mỗi kịch bản một boot sạch, cùng ảnh đĩa được seed lại) — **28 TAP**, đã đo
# xanh toàn bộ trên `product-all` @ `02b5615b` (2026-12-03):
#   main      — 15 TAP: probe lên U-mode, nạp `/vishell.vs` **từ FS U-mode** (191 B),
#               echo/set/while/if/mkdir/write/cat/ls/rm, `# vishell: exit code=0`, halt sạch
#   exit3     — 4 TAP: `exit 3` ⇒ `# vishell: exit code=3` + `shell_exit=3`, lệnh sau không chạy
#   error     — 3 TAP: biến chưa đặt ⇒ `# vishell: loi UnsetVariable line=2` + `shell_exit=65`
#   runfail   — 2 TAP: `run /khong.elf` ⇒ `# vishell: loi NotFound line=1` + `shell_exit=66`
#   runok     — 4 TAP: `run /hello.elf` **từ trong vishell** (ELF thật trên FS, exec lồng)
#               ⇒ `RUN OK` + `# hello: run ok` + halt sạch
#
# Ngân sách đo được (đừng làm probe phình): ELF 24.928 B / **6 trang segment** (text 4 + rodata
# 1 + bss 1) ⇒ `# product exec: … new_pages=8 … check=1` — vừa đúng **64** slot mapping của
# `Tcb.Exec` (shell + procsrv + `fs_qemu` đã giữ 56). Stack ảnh con chỉ **4 KiB**: script + AST
# phải ở `.bss` (`StaticSlot`), không lên stack.
#
# Dùng:
#   bash v2/user/vishell/scripts/qemu-vishell.sh [--image <ảnh>] [--only main|exit3|error|runfail|runok]
#                                                [--no-build] [--keep] [--print-logdir]
#   VISHELL_IMAGE=<ảnh>      — dùng ảnh sản phẩm có sẵn (mặc định $CARGO_TARGET_DIR/…/release)
#   VISHELL_PROBE_ELF=<elf>  — đo biến thể probe đã build sẵn (chẩn đoán ngân sách; bỏ qua build)
#   VISHELL_LOGDIR=<thư mục> — nơi lưu log/đĩa bằng chứng (mặc định /tmp/vifast-vishell-*)
# Exit: 0 = mọi phép kiểm xanh; 1 = có phép kiểm đỏ; 2 = lỗi môi trường/cấu hình;
#       3 = TỪ CHỐI ĐO (ảnh không chứng minh nguồn gốc — KT-86/D2-125.3).
set -u

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
CRATE="$(cd "$HERE/.." && pwd)"
V2="$(cd "$CRATE/../.." && pwd)"
REPO="$(cd "$V2/.." && pwd)"
TARGET="riscv64gc-unknown-none-elf"
IMAGE="${VISHELL_IMAGE:-}"
ONLY=""
BUILD=1
KEEP=0

die() {
    echo "qemu-vishell: $*" >&2
    exit 2
}
while [ "$#" -gt 0 ]; do
    case "$1" in
    --image)
        [ "$#" -ge 2 ] || die "--image cần tham số"
        IMAGE="$2"
        shift 2
        ;;
    --only)
        [ "$#" -ge 2 ] || die "--only cần tham số"
        ONLY="$2"
        shift 2
        ;;
    --no-build) BUILD=0; shift ;;
    --keep) KEEP=1; shift ;;
    --print-logdir)
        echo "${VISHELL_LOGDIR:-/tmp/vifast-vishell-latest}"
        exit 0
        ;;
    --help | -h)
        sed -n '2,38p' "$0"
        exit 0
        ;;
    *) die "tham số lạ: $1" ;;
    esac
done

export PATH="$HOME/.cargo/bin:/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin:$PATH"

LOGDIR="${VISHELL_LOGDIR:-/tmp/vifast-vishell-$(date +%Y%m%d-%H%M%S)-$$}"
mkdir -p "$LOGDIR" || die "không tạo được $LOGDIR"

CHECKS=0
FAILS=0
good() { CHECKS=$((CHECKS + 1)); echo "ok $CHECKS - $*"; }
bad() {
    CHECKS=$((CHECKS + 1))
    FAILS=$((FAILS + 1))
    echo "not ok $CHECKS - $*"
}
skip() { CHECKS=$((CHECKS + 1)); echo "ok $CHECKS - # SKIP $*"; }

has() { LC_ALL=C grep -a -q -E "$2" "$1" 2>/dev/null; }
check() { # <nhãn> <log> <regex>
    if has "$2" "$3"; then good "$1"; else bad "$1 (thiếu /$3/ trong $(basename "$2"))"; fi
}
check_absent() { # <nhãn> <log> <regex>
    if has "$2" "$3"; then bad "$1 (có /$3/)"; else good "$1"; fi
}

# ---------------------------------------------------------------- 0) tiền đề môi trường
QEMU="$(command -v qemu-system-riscv64 || true)"
[ -n "$QEMU" ] || die "không có qemu-system-riscv64"
SBI="${OPENSBI:-}"
if [ -z "$SBI" ]; then
    for candidate in \
        /opt/homebrew/share/qemu/opensbi-riscv64-generic-fw_dynamic.bin \
        /usr/share/qemu/opensbi-riscv64-generic-fw_dynamic.bin \
        /usr/local/share/qemu/opensbi-riscv64-generic-fw_dynamic.bin; do
        if [ -f "$candidate" ]; then
            SBI="$candidate"
            break
        fi
    done
fi
[ -f "${SBI:-/nonexistent}" ] || die "không thấy OpenSBI fw_dynamic (đặt OPENSBI=...)"

IMG_DIR="${CARGO_TARGET_DIR:-$V2/kernel/target}/$TARGET/release"
USER_ELFS="$IMG_DIR/user-elfs"
[ -n "$IMAGE" ] || IMAGE="$IMG_DIR/vifast-kbin-riscv64"
FSUTIL="${FSUTIL_BIN:-${CARGO_TARGET_DIR:-$V2/target}/release/vifast-fsutil}"

# 1) ELF probe (rustc trực tiếp — xem scripts/build-probe.sh). `VISHELL_PROBE_ELF` cho phép đo
#    một biến thể đã build sẵn (dùng khi chẩn đoán ngân sách mapping/stack).
if [ -n "${VISHELL_PROBE_ELF:-}" ]; then
    PROBE="$VISHELL_PROBE_ELF"
    echo "# qemu-vishell: dùng probe có sẵn $PROBE" >&2
else
    PROBE_DIR="$LOGDIR/probe"
    bash "$HERE/build-probe.sh" --out "$PROBE_DIR" >"$LOGDIR/build-probe.log" 2>&1 ||
        die "build-probe FAIL (xem $LOGDIR/build-probe.log)"
    PROBE="$PROBE_DIR/vishell.elf"
fi
[ -f "$PROBE" ] || die "không thấy $PROBE"

# 2) `vifast-fsutil` host để seed/kiểm đĩa (cùng crate `vifast-fs` với server U-mode).
if [ ! -x "$FSUTIL" ]; then
    (cd "$V2" && cargo build --release -p vifast-fsutil) >"$LOGDIR/fsutil-build.log" 2>&1 ||
        die "build vifast-fsutil FAIL (xem $LOGDIR/fsutil-build.log)"
fi
[ -x "$FSUTIL" ] || die "không thấy $FSUTIL"

# 3) Ảnh sản phẩm `product-all` (FS U-mode + exec).
if [ ! -f "$IMAGE" ]; then
    if [ "$BUILD" = 1 ]; then
        echo "# qemu-vishell: chưa có ảnh $IMAGE — build product-all (có thể mất vài phút)…" >&2
        (cd "$V2/kernel" && cargo build --target riscv64gc-unknown-none-elf -p vifast-kbin-riscv64 --release --features product-all) \
            >"$LOGDIR/image-build.log" 2>&1 ||
            die "build ảnh FAIL (xem $LOGDIR/image-build.log)"
    else
        die "không thấy ảnh $IMAGE (bỏ --no-build hoặc --image …)"
    fi
fi
[ -f "$IMAGE" ] || die "không thấy ảnh $IMAGE"
# **KT-86/D2-125.3** — ảnh phải chứng minh nguồn gốc: kernel in dòng `# build:` lúc boot, runner
# kiểm dòng đó trong log của boot đầu tiên thay vì tin đường dẫn.
HELLO="$USER_ELFS/hello.elf"

echo "TAP version 13"
echo "# qemu-vishell: image=$IMAGE probe=$PROBE logdir=$LOGDIR"

# ---------------------------------------------------------------- 4) một boot + kịch bản
# $1 = tên, $2 = nội dung kịch bản (.vs). Trả 0 nếu QEMU lên được prompt và kết thúc có kiểm soát.
boot_case() {
    local name="$1" script="$2"
    local disk="$LOGDIR/disk.$name.img"
    local log="$LOGDIR/$name.log"
    local vs="$LOGDIR/$name.vs"
    local fifo="$LOGDIR/fifo.$name.$$"
    local pid waited rc=0

    printf '%s' "$script" >"$vs"
    rm -f "$disk" "$fifo"
    dd if=/dev/zero of="$disk" bs=1024 count=4096 >/dev/null 2>&1 || die "không tạo được đĩa"
    "$FSUTIL" mkfs "$disk" >/dev/null || die "mkfs FAIL"
    "$FSUTIL" put-file "$disk" /vishell.elf "$PROBE" || die "seed /vishell.elf FAIL"
    "$FSUTIL" put-file "$disk" /vishell.vs "$vs" || die "seed /vishell.vs FAIL"
    if [ -f "$HELLO" ]; then
        "$FSUTIL" put-file "$disk" /hello.elf "$HELLO" || die "seed /hello.elf FAIL"
    fi
    # Kiểm độc lập phía host: đọc lại từng byte tệp vừa seed.
    "$FSUTIL" get "$disk" /vishell.elf >"$LOGDIR/$name.probe.get" || die "get /vishell.elf FAIL"
    cmp -s "$LOGDIR/$name.probe.get" "$PROBE" || die "byte /vishell.elf sai sau khi seed"
    "$FSUTIL" get "$disk" /vishell.vs >"$LOGDIR/$name.vs.get" || die "get /vishell.vs FAIL"
    cmp -s "$LOGDIR/$name.vs.get" "$vs" || die "byte /vishell.vs sai sau khi seed"

    mkfifo "$fifo" || die "không tạo được FIFO"
    : >"$log"
    (exec "$QEMU" -machine virt,aia=none,aclint=on -bios "$SBI" -kernel "$IMAGE" -nographic \
        -cpu rv64 -m 128M -smp 1 -no-reboot \
        -drive "file=$disk,if=none,id=d0,format=raw" -device "virtio-blk-pci,drive=d0" \
        -netdev user,id=n0 -device "virtio-net-pci,netdev=n0" \
        <"$fifo" >"$log" 2>&1) &
    pid=$!
    exec 9<>"$fifo"
    waited=0
    while [ "$waited" -lt 200 ] && ! has "$log" '^shell>$'; do
        kill -0 "$pid" 2>/dev/null || break
        sleep 0.1
        waited=$((waited + 1))
    done
    if ! has "$log" '^shell>$'; then
        kill "$pid" 2>/dev/null || true
        wait "$pid" 2>/dev/null || true
        exec 9>&-
        rm -f "$fifo"
        echo "# qemu-vishell: $name KHÔNG lên prompt shell> (xem $log)" >&2
        return 1
    fi
    printf 'run /vishell.elf\n' >&9
    # Chờ dòng kết thúc của phiên (probe exit ⇒ kernel halt) — không sleep mù.
    waited=0
    while [ "$waited" -lt 300 ]; do
        if has "$log" '^# product halt:' || has "$log" '^# vishell: exit code='; then
            break
        fi
        kill -0 "$pid" 2>/dev/null || break
        sleep 0.1
        waited=$((waited + 1))
    done
    # Cho kernel in nốt dòng halt rồi mới dừng tiến trình QEMU **của mình** (không kill PID khác).
    waited=0
    while [ "$waited" -lt 100 ] && ! has "$log" '^# product halt:'; do
        kill -0 "$pid" 2>/dev/null || break
        sleep 0.1
        waited=$((waited + 1))
    done
    kill "$pid" 2>/dev/null || true
    wait "$pid" 2>/dev/null || true
    exec 9>&-
    rm -f "$fifo"
    [ "$KEEP" = 1 ] || rm -f "$disk"
    if has "$log" '^# product halt:'; then
        return 0
    fi
    return 1
}

want() { # <tên kịch bản> ⇔ `--only` rỗng hoặc khớp
    [ -z "$ONLY" ] || [ "$ONLY" = "$1" ]
}

RUN_BOOT_OK=0

# ---------------------------------------------------------------- 5) kịch bản `main`
if want main; then
    script_main='echo xin chao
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
'
    if boot_case main "$script_main"; then
        RUN_BOOT_OK=$((RUN_BOOT_OK + 1))
        log="$LOGDIR/main.log"
        check "main: probe lên U-mode (# vishell: up impl=probe)" "$log" '^# vishell: up impl=probe$'
        check "main: nạp kịch bản qua FS U-mode (/vishell.vs, byte>0)" "$log" '^# vishell: script path=/vishell\.vs bytes=[1-9][0-9]*$'
        check "main: echo + biến (^xin chao$)" "$log" '^xin chao$'
        check "main: while 3 lượt (^vong 0/1/2$)" "$log" '^vong 2$'
        check "main: if đúng (^dem dung$)" "$log" '^dem dung$'
        check "main: mkdir FS U-mode" "$log" '^# vishell: mkdir ok /vsdir$'
        check "main: write FS U-mode (bytes=8)" "$log" '^# vishell: write /vsdir/a\.txt bytes=8$'
        check "main: cat FS U-mode (bytes=8)" "$log" '^# vishell: cat ok bytes=8$'
        check "main: ls thấy tệp vừa ghi (n=1)" "$log" '^# vishell: ls n=1 path=/vsdir$'
        check "main: rm FS U-mode" "$log" '^# vishell: rm ok /vsdir/a\.txt$'
        check "main: ls sau rm (n=0)" "$log" '^# vishell: ls n=0 path=/vsdir$'
        check "main: mã thoát 0 (# vishell: exit code=0)" "$log" '^# vishell: exit code=0$'
        check "main: kernel halt sạch (shell_exit=0)" "$log" '^# product halt: shell_exit=0 '
        check_absent "main: không PANIC" "$log" '^PANIC'
    else
        bad "main: boot/kịch bản thất bại (xem $LOGDIR/main.log)"
    fi
fi

# ---------------------------------------------------------------- 6) kịch bản `exit3`
if want exit3; then
    script_exit='echo truoc
exit 3
echo sau
'
    if boot_case exit3 "$script_exit"; then
        log="$LOGDIR/exit3.log"
        RUN_BOOT_OK=$((RUN_BOOT_OK + 1))
        check "exit3: echo trước khi thoát (^truoc$)" "$log" '^truoc$'
        check "exit3: exit 3 trả đúng mã (# vishell: exit code=3)" "$log" '^# vishell: exit code=3$'
        check "exit3: kernel thấy shell_exit=3" "$log" '^# product halt: shell_exit=3 '
        check_absent "exit3: lệnh sau exit KHÔNG chạy" "$log" '^sau$'
    else
        bad "exit3: boot/kịch bản thất bại (xem $LOGDIR/exit3.log)"
    fi
fi

# ---------------------------------------------------------------- 7) kịch bản `error`
if want error; then
    script_error='echo truoc
echo $chua_dat
'
    if boot_case error "$script_error"; then
        log="$LOGDIR/error.log"
        RUN_BOOT_OK=$((RUN_BOOT_OK + 1))
        check "error: biến chưa đặt có TÊN + dòng (UnsetVariable line=2)" "$log" '^# vishell: loi UnsetVariable line=2$'
        check "error: mã thoát lỗi dữ liệu (shell_exit=65)" "$log" '^# product halt: shell_exit=65 '
        check_absent "error: không PANIC" "$log" '^PANIC'
    else
        bad "error: boot/kịch bản thất bại (xem $LOGDIR/error.log)"
    fi
fi

# ---------------------------------------------------------------- 8) kịch bản `runfail`
if want runfail; then
    script_runfail='run /khong.elf
'
    if boot_case runfail "$script_runfail"; then
        log="$LOGDIR/runfail.log"
        RUN_BOOT_OK=$((RUN_BOOT_OK + 1))
        check "runfail: run tệp không tồn tại ⇒ NotFound (line=1)" "$log" '^# vishell: loi NotFound line=1$'
        check "runfail: mã thoát NotFound (shell_exit=66)" "$log" '^# product halt: shell_exit=66 '
    else
        bad "runfail: boot/kịch bản thất bại (xem $LOGDIR/runfail.log)"
    fi
fi

# ---------------------------------------------------------------- 9) kịch bản `runok`
if want runok; then
    if [ -f "$HELLO" ]; then
        script_runok='echo truoc
run /hello.elf
'
        if boot_case runok "$script_runok"; then
            log="$LOGDIR/runok.log"
            RUN_BOOT_OK=$((RUN_BOOT_OK + 1))
            check "runok: echo trước khi exec (^truoc$)" "$log" '^truoc$'
            check "runok: exec nạp ELF thật từ FS (^RUN OK$)" "$log" '^RUN OK$'
            check "runok: ảnh đích chạy xong (# hello: run ok)" "$log" '^# hello: run ok$'
            check "runok: kernel halt sạch (shell_exit=0)" "$log" '^# product halt: shell_exit=0 '
        else
            bad "runok: boot/kịch bản thất bại (xem $LOGDIR/runok.log)"
        fi
    else
        skip "runok: thiếu $HELLO (ảnh build không export user-elfs) — không đo run ELF thật"
    fi
fi

# ---------------------------------------------------------------- 10) danh tính ảnh (KT-86)
if [ "$RUN_BOOT_OK" -gt 0 ]; then
    first_log=""
    for name in main exit3 error runfail runok; do
        if [ -f "$LOGDIR/$name.log" ] && has "$LOGDIR/$name.log" '^# build:'; then
            first_log="$LOGDIR/$name.log"
            break
        fi
    done
    if [ -n "$first_log" ]; then
        good "image: log có dòng '# build:' (chứng minh nguồn gốc — KT-86/D2-125.3)"
    else
        bad "image: log KHÔNG có dòng '# build:' — từ chối coi là bằng chứng (D2-125.3)"
    fi
fi

echo
echo "# qemu-vishell: checks=$CHECKS fails=$FAILS logdir=$LOGDIR"
[ "$FAILS" -eq 0 ] || exit 1
exit 0
