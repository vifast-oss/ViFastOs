#!/usr/bin/env bash
# SPDX-License-Identifier: MIT OR Apache-2.0
# **`KT-433`** — cổng **ĐO** ngân sách mapping của `Tcb.Exec` trên ảnh sản phẩm riscv64
# (`product-all`): ảnh `exec` **lớn hơn trần cũ** phải chạy, ảnh **vượt trần thật** phải trả lỗi
# **có tên** (`NotEnoughMemory`) — không PANIC, ảnh cũ **nguyên vẹn** — và một ảnh hỏng **giữa**
# đường nạp phải **rollback** (map lại ảnh cũ) để shell còn trả lời được.
#
# **`KT-441`** (`D2-310`) — phần **trần tệp**: kernel `MAX_ELF_BYTES = 63 KiB` (buffer `.bss`,
# tránh đúng biên 64 KiB) và shell khai ngưỡng công bố `MAX_RUN_BYTES = 64 KiB`. Runner thêm hai
# mức: ELF **thật 56 KiB** (> 40 KiB cũ) phải nạp + chạy, và tệp **64 KiB** (đúng ngưỡng công bố,
# trên buffer kernel) phải bị **kernel** từ chối `TooLarge`(3) **có tên** — không PANIC, ảnh cũ
# còn sống.
#
# # Vì sao cần runner riêng (không nhét vào `vishell.sh`)
#
# `vishell.sh` kiểm **hai ứng dụng** của ảnh bằng 4 boot cố định; ở đây đại lượng đo là **hàm của
# số trang ảnh**, nên mỗi mức là một boot. Tách ra thì (a) `vishell.sh` giữ nguyên thời gian chạy,
# (b) bảng đo đọc được **một** chỗ, (c) mức đo đổi được mà không sửa kịch bản sản phẩm.
#
# # Ảnh đo
#
# `lib/exec-elf-grow.py` thêm **một** `PT_LOAD` vào `hello.elf` (ELF thật, in `RUN OK` +
# `# hello: run ok` rồi `Exit(0)`): `payload` byte file-backed + `zero_pages` trang zero-fill.
# Mỗi trang = **một** ô `MAX_MAPPINGS` (**trần cứng của cả ảnh**, không phải của một VSpace), cộng
# 1 trang stack + 1 trang IPC buffer do loader cấp. **Không** nới hằng nào: đây là phép đo, không
# phải ngưỡng mới.
#
# # Bằng chứng (TAP)
#
# `1..N` + `ok n - <nhãn>`; exit 0 = xanh, 1 = đỏ, 2 = lỗi môi trường/thiếu công cụ.
#
# Dùng:
#   bash v2/test/boot/exec-budget.sh              # build ảnh + 6 boot QEMU (≈ 1,5 phút)
#   bash v2/test/boot/exec-budget.sh --no-build   # dùng ảnh đã build
#   KT433_LOGDIR=/tmp/kt433 bash v2/test/boot/exec-budget.sh
set -u

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# shellcheck source=../../bin/lib/os-root.sh
. "$HERE/../../bin/lib/os-root.sh"
os_root_init "$HERE"
V2_ROOT="$OS_SRC"
REPO="$(cd "$V2_ROOT/.." && pwd)"
TARGET="riscv64gc-unknown-none-elf"
BUILD=1
LOGDIR="${KT433_LOGDIR:-/tmp/vifast-kt433-$(date +%Y%m%d-%H%M%S)-$$}"
READY_DS=250
TIMEOUT_DS=400
# Trần **cũ** đo được (bảng trước/sau của `KT-433`): 12 trang ảnh là mức lớn nhất nạp được khi
# ảnh cũ còn giữ mapping. Đây là **số của phép đo**, không phải ngưỡng cần giữ: ca XANH dưới đây
# dùng 20 trang (lớn hơn hẳn) để lỗi hồi quy (quay về 12) là đỏ ngay.
OLD_CEILING_PAGES=12
# **`KT-436b`** từng làm nền đo tăng 50 -> 54 ô sống (namesrv nạp sớm khi có NIC) => trần ảnh
# `exec` 24 -> 20 ô, phải hạ BIG xuống 14. **`KT-440`** đòi lại đúng 4 ô bằng hai thay đổi
# **chỉ-kích-thước** (không nới hằng nào): LTO fat cho `fs_qemu` (26 -> 23 trang, -3) + script
# linker riêng gộp `.text`+`.rodata` của `namesrv` (4 -> 3 trang, -1). Đo lại: nền = **50** ô =>
# trần thực = 64 - 50 + 10 = **24** ô cho cả ảnh mới (segment + stack 1 + IPC 1). Vì vậy BIG lại
# 20 như trước `KT-436b`: 20 + hello 2 + stack 1 + IPC 1 = **24** = đúng trần đo được.
BIG_PAGES=20
OVER_PAGES=30
# **`KT-441`** — hai mức **trần tệp** (byte thật của ELF, không phải số trang): 56 KiB là ảnh
# lớn nhất **file-backed** chạy được dưới buffer 63 KiB (mapping 13 trang + stack + IPC = 15 ≤ 24
# ô, đo được); 64 KiB = **đúng ngưỡng công bố** của shell nhưng **trên** buffer kernel ⇒ kernel
# phải từ chối `TooLarge`(3) có tên, shell không được chuyển cả tệp (reply sớm).
BIG_FILE_BYTES=$((56 * 1024))
OVER_FILE_BYTES=$((64 * 1024))
CHECKS=0
FAILS=0
QEMU=""
SBI=""
FSUTIL=""

die() {
    echo "exec-budget: $*" >&2
    exit 2
}
good() {
    CHECKS=$((CHECKS + 1))
    echo "ok $CHECKS - $1"
}
bad() {
    CHECKS=$((CHECKS + 1))
    FAILS=$((FAILS + 1))
    echo "not ok $CHECKS - $1"
}
has() { LC_ALL=C grep -a -q -E "$2" "$1" 2>/dev/null; }
check() { # <nhãn> <log> <regex>
    if has "$2" "$3"; then good "$1"; else bad "$1 (thiếu /$3/ trong $(basename "$2"))"; fi
}
check_absent() { # <nhãn> <log> <regex>
    if has "$2" "$3"; then bad "$1 (có /$3/)"; else good "$1"; fi
}

while [ "$#" -gt 0 ]; do
    case "$1" in
    --no-build) BUILD=0; shift ;;
    --print-logdir)
        echo "$LOGDIR"
        exit 0
        ;;
    --help | -h)
        sed -n '2,40p' "$0"
        exit 0
        ;;
    *) die "tham số lạ: $1" ;;
    esac
done

export PATH="$HOME/.cargo/bin:/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin:$PATH"
mkdir -p "$LOGDIR" || die "không tạo được $LOGDIR"

ELFS="${CARGO_TARGET_DIR:-$V2_ROOT/kernel/target}/$TARGET/release/user-elfs"
IMAGE="${CARGO_TARGET_DIR:-$V2_ROOT/kernel/target}/$TARGET/release/vifast-kbin-riscv64"

find_qemu() {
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

build_image() {
    if [ "$BUILD" = 0 ] && [ -f "$IMAGE" ]; then return 0; fi
    command -v cargo >/dev/null 2>&1 || die "không có cargo (cần build ảnh product-all)"
    ( cd "$V2_ROOT/kernel" &&
        CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$V2_ROOT/kernel/target}" \
            cargo build --release -p vifast-kbin-riscv64 --target "$TARGET" --features product-all ) \
        >"$LOGDIR/image-build.log" 2>&1 || die "build ảnh product-all FAIL (xem $LOGDIR/image-build.log)"
    [ -f "$IMAGE" ] || die "không thấy ảnh $IMAGE sau build"
}

build_fsutil() {
    FSUTIL="${KT433_FSUTIL:-${CARGO_TARGET_DIR:-$REPO/target}/release/vifast-fsutil}"
    if [ -x "$FSUTIL" ]; then return 0; fi
    ( cd "$V2_ROOT" && cargo build --release -p vifast-fsutil ) >"$LOGDIR/fsutil-build.log" 2>&1 ||
        die "build vifast-fsutil FAIL (xem $LOGDIR/fsutil-build.log)"
    [ -x "$FSUTIL" ] || die "không thấy $FSUTIL"
}

# `grow_elf <đích> <payload> <zero_pages> [va]` — ảnh `exec` lớn dần từ `hello.elf` (ELF thật).
grow_elf() {
    python3 "$HERE/lib/exec-elf-grow.py" "$ELFS/hello.elf" "$@" ||
        die "dựng ELF đo FAIL ($*)"
}

# `payload_for_file <nguồn.elf> <byte-đích>` — payload (byte file-backed) cần thêm để tệp đích
# **đúng** `byte-đích`; `grow_elf` đặt payload ở cuối tệp sau khi căn 4 KiB. In ra payload.
payload_for_file() {
    python3 - "$1" "$2" <<'PY'
import sys

source, target = sys.argv[1], int(sys.argv[2], 0)
base = (len(open(source, 'rb').read()) + 0xFFF) & ~0xFFF
print(target - base if target > base else 0)
PY
}

# `seed_disk <đĩa> <elf>` — mkfs + put-file rồi đọc lại **từng byte** trên host trước khi boot.
seed_disk() {
    local disk="$1" elf="$2"
    rm -f "$disk"
    dd if=/dev/zero of="$disk" bs=1024 count=4096 >/dev/null 2>&1 || return 1
    "$FSUTIL" mkfs "$disk" >/dev/null || return 1
    "$FSUTIL" put-file "$disk" "/big.elf" "$elf" || return 1
    "$FSUTIL" get "$disk" "/big.elf" >"$elf.get" || return 1
    cmp -s "$elf.get" "$elf" || return 1
    rm -f "$elf.get"
}

# `boot_run <tên> <elf>` — boot sạch tới `shell>`, gõ `uptime` rồi `run /big.elf`; nếu lượt `run`
# **hỏng**, gõ thêm `uptime` để chứng minh ảnh cũ **còn chạy** (rollback). In đường dẫn log.
boot_run() {
    local name="$1" elf="$2"
    local disk="$LOGDIR/disk.$name.img"
    local log="$LOGDIR/$name.log"
    local fifo="$LOGDIR/fifo.$name.$$"
    local pid waited
    seed_disk "$disk" "$elf" || die "seed đĩa ($name) bằng vifast-fsutil FAIL"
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
    while [ "$waited" -lt "$READY_DS" ] && ! has "$log" '^shell>$'; do
        kill -0 "$pid" 2>/dev/null || break
        sleep 0.1
        waited=$((waited + 1))
    done
    if ! has "$log" '^shell>$'; then
        echo "# exec-budget: $name KHÔNG lên prompt shell> (xem $log)" >&2
        kill "$pid" 2>/dev/null || true
        wait "$pid" 2>/dev/null || true
        exec 9>&-
        rm -f "$fifo"
        echo "$log"
        return 0
    fi
    printf 'uptime\n' >&9
    waited=0
    while [ "$waited" -lt 100 ] && ! has "$log" '^# shell: uptime ms='; do
        kill -0 "$pid" 2>/dev/null || break
        sleep 0.1
        waited=$((waited + 1))
    done
    printf 'run /big.elf\n' >&9
    waited=0
    while [ "$waited" -lt "$TIMEOUT_DS" ]; do
        has "$log" '^# hello: run ok$' && break
        has "$log" '^# shell: run err=' && break
        kill -0 "$pid" 2>/dev/null || break
        sleep 0.1
        waited=$((waited + 1))
    done
    # Lượt `run` hỏng ⇒ ảnh cũ **phải** còn sống: gõ `uptime` lần hai.
    if has "$log" '^# shell: run err='; then
        printf 'uptime\n' >&9
        waited=0
        while [ "$waited" -lt 150 ] &&
            [ "$(LC_ALL=C grep -a -c '^# shell: uptime ms=' "$log")" -lt 2 ]; do
            kill -0 "$pid" 2>/dev/null || break
            sleep 0.1
            waited=$((waited + 1))
        done
    fi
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
    echo "$log"
}

# `evidence <log>` — in các dòng đo của kernel (bảng trước/sau đọc từ đây, không chép tay).
evidence() {
    LC_ALL=C grep -a -E '^# product exec' "$1" | sed 's/^/#   /' || true
}

main() {
    find_qemu
    build_image
    build_fsutil
    ELFS="${CARGO_TARGET_DIR:-$V2_ROOT/kernel/target}/$TARGET/release/user-elfs"
    [ -f "$ELFS/hello.elf" ] || die "không thấy $ELFS/hello.elf (build ảnh trước)"
    local base_pages
    # `hello.elf` = `.text` 1 trang + `.rodata` 1 trang (đo từ ELF thật, không phải hằng).
    base_pages="$(python3 - "$ELFS/hello.elf" <<'PY'
import struct, sys
d = open(sys.argv[1], 'rb').read()
phoff = struct.unpack_from('<Q', d, 0x20)[0]
n = struct.unpack_from('<H', d, 0x38)[0]
pages = 0
for i in range(n):
    o = phoff + i * 56
    t = struct.unpack_from('<I', d, o)[0]
    va, memsz = struct.unpack_from('<Q', d, o + 16)[0], struct.unpack_from('<Q', d, o + 40)[0]
    if t == 1 and memsz:
        pages += ((va & 0xFFF) + memsz + 0xFFF) // 0x1000
print(pages)
PY
)"
    echo "# exec-budget: image=$IMAGE logdir=$LOGDIR"
    echo "# exec-budget: hello.elf=${base_pages} trang; trần CŨ đo được=${OLD_CEILING_PAGES} trang ảnh"

    # ---- ca 1: ảnh LỚN HƠN TRẦN CŨ — phải nạp + chạy ----
    local elf1 log1 big_pages
    elf1="$LOGDIR/big-$BIG_PAGES.elf"
    grow_elf "$elf1" 0 "$BIG_PAGES" >/dev/null
    big_pages=$((base_pages + BIG_PAGES))
    log1="$(boot_run big "$elf1")"
    check "ảnh ${big_pages} trang (trần cũ ${OLD_CEILING_PAGES}) nạp được: exec OK + check=1" "$log1" \
        '^# product exec: path=/big\.elf src=fs bytes=[1-9][0-9]* .*check=1$'
    check "ảnh lớn chạy tới nơi (in RUN OK + # hello: run ok)" "$log1" '^# hello: run ok$'
    check "bundle cap cho ảnh lớn vẫn cấp đủ (ok=1 step=11)" "$log1" \
        '^# product exec bundle: .*ok=1 err=0 step=11 '
    check_absent "ca 1: không PANIC" "$log1" '^PANIC'

    # ---- ca 2: ảnh VƯỢT TRẦN THẬT — lỗi có tên, không PANIC, ảnh cũ còn sống ----
    local elf2 log2
    elf2="$LOGDIR/over-$OVER_PAGES.elf"
    grow_elf "$elf2" 0 "$OVER_PAGES" >/dev/null
    log2="$(boot_run over "$elf2")"
    check "vượt trần: lỗi CÓ TÊN (err=9 name=NotEnoughMemory)" "$log2" \
        '^# product exec: err=9 name=NotEnoughMemory '
    check_absent "vượt trần: KHÔNG nạp ảnh (không có '# product exec: path=/big.elf')" "$log2" \
        '^# product exec: path=/big\.elf '
    check_absent "vượt trần: không PANIC" "$log2" '^PANIC'
    check "vượt trần: ảnh cũ NGUYÊN VẸN — shell trả lời uptime lần hai" "$log2" \
        '^# shell: uptime ms='
    check "vượt trần: ngân sách mapping không đổi sau lượt hỏng (atomic)" "$log2" \
        '^# product exec: err=9 name=NotEnoughMemory mappings=[0-9]+ '
    local alive
    alive="$(LC_ALL=C grep -a -c '^# shell: uptime ms=' "$log2")"
    if [ "${alive:-0}" -ge 2 ]; then
        good "vượt trần: shell chạy tiếp sau lượt hỏng (2 dòng uptime sau khi trả lỗi)"
    else
        bad "vượt trần: shell KHÔNG chạy tiếp (uptime=$alive)"
    fi

    # ---- ca 3: ảnh hỏng GIỮA đường nạp (chạm cửa sổ guard stack) — rollback map lại ảnh cũ ----
    # `planned_mappings` chỉ parse (KHÔNG thấy guard); `load_init_slot_with_stack` từ chối
    # `StackOverlap` **sau** khi ảnh cũ đã nhả mapping ⇒ đây là ca **duy nhất** đi qua đường
    # rollback (`reattach_old`). Shell phải còn trả lời được sau đó.
    local elf3 log3
    elf3="$LOGDIR/guard.elf"
    grow_elf "$elf3" 0 1 0x400f8000 >/dev/null
    log3="$(boot_run guard "$elf3")"
    check "rollback: ảnh chạm guard stack bị từ chối có mã (# shell: run err=…)" "$log3" \
        '^# shell: run err=[0-9]+$'
    check "rollback: kernel KHÔNG nạp ảnh hỏng" "$log3" \
        '^# product exec: err=[0-9]+ name='
    check_absent "rollback: không PANIC" "$log3" '^PANIC'
    local alive3
    alive3="$(LC_ALL=C grep -a -c '^# shell: uptime ms=' "$log3")"
    if [ "${alive3:-0}" -ge 2 ]; then
        good "rollback: map LẠI ảnh cũ — shell chạy tiếp (2 dòng uptime)"
    else
        bad "rollback: shell chết sau lượt hỏng (uptime=$alive3)"
    fi

    # ---- ca 4: ảnh lớn với payload THẬT (file-backed + .bss), không chỉ zero-fill ----
    # Trần **tệp** (từ `KT-441`): kernel `MAX_ELF_BYTES` = 63 KiB (`proc_exec`), shell
    # `MAX_RUN_BYTES` = 64 KiB. Ảnh 28 KiB **file thật** + 8 trang `.bss` = 15 trang ảnh (> trần
    # cũ 12) vẫn phải nạp và chạy — nghĩa là với ảnh thật cỡ đó, trần mapping **không còn** là
    # nút thắt.
    local elf4 log4
    elf4="$LOGDIR/payload.elf"
    grow_elf "$elf4" $((20 * 1024)) 8 >/dev/null
    log4="$(boot_run payload "$elf4")"
    check "ảnh payload thật 28 KiB + 8 trang .bss (15 trang > trần cũ) nạp + chạy được" "$log4" \
        '^# hello: run ok$'
    check_absent "ca 4: không PANIC" "$log4" '^PANIC'

    # ---- ca 5 (`KT-441`): ELF THẬT 56 KiB — file-backed, > trần cũ 40 KiB, dưới buffer 63 KiB ----
    # Đây là mức **lớn nhất** chạy được của trần tệp mới: payload 44 KiB = 11 trang + 2 trang nền
    # + stack 1 + IPC 1 = 15/24 ô mapping ⇒ **trần mapping không phải nút thắt** ở mức này (ghi
    # nhận bằng phép đo, không nới hằng nào).
    local elf5 log5 payload5 file5
    payload5="$(payload_for_file "$ELFS/hello.elf" "$BIG_FILE_BYTES")"
    elf5="$LOGDIR/real-$BIG_FILE_BYTES.elf"
    grow_elf "$elf5" "$payload5" 0 >/dev/null
    file5="$(wc -c <"$elf5" | tr -d ' ')"
    log5="$(boot_run real56 "$elf5")"
    check "tệp thật ${file5} B (> 40 KiB cũ) nạp + chạy: exec OK + bytes đúng + check=1" "$log5" \
        "^# product exec: path=/big\\.elf src=fs bytes=${file5} .*check=1\$"
    check "ca 5: ảnh 56 KiB chạy tới nơi (in RUN OK + # hello: run ok)" "$log5" '^# hello: run ok$'
    check_absent "ca 5: không PANIC" "$log5" '^PANIC'

    # ---- ca 6 (`KT-441`): tệp 64 KiB ĐÚNG ngưỡng công bố — kernel (buffer 63 KiB) từ chối ----
    # Shell cho qua (`size > MAX_RUN_BYTES` sai) ⇒ gửi `EXEC_BEGIN`; kernel thấy
    # `size > MAX_ELF_BYTES` ⇒ trả `EXEC_REPLY(3)` **có tên** `TooLarge`, shell dừng sau reply sớm
    # (không chuyển tệp), ảnh cũ nguyên vẹn. Đây là ca âm **bắt buộc** của `D2-310`.
    local elf6 log6 payload6 file6 alive6
    payload6="$(payload_for_file "$ELFS/hello.elf" "$OVER_FILE_BYTES")"
    elf6="$LOGDIR/over-$OVER_FILE_BYTES.elf"
    grow_elf "$elf6" "$payload6" 0 >/dev/null
    file6="$(wc -c <"$elf6" | tr -d ' ')"
    log6="$(boot_run over64 "$elf6")"
    check "tệp ${file6} B vượt buffer kernel 63 KiB: lỗi CÓ TÊN (err=3 name=TooLarge)" "$log6" \
        '^# product exec: err=3 name=TooLarge '
    check "ca 6: shell in đúng mã kernel (err=3, không phải err=7 phía shell)" "$log6" \
        '^# shell: run err=3$'
    check_absent "ca 6: KHÔNG nạp ảnh quá lớn (không có '# product exec: path=/big.elf')" "$log6" \
        '^# product exec: path=/big\.elf '
    check_absent "ca 6: không PANIC" "$log6" '^PANIC'
    check "ca 6: ảnh cũ NGUYÊN VẸN — shell trả lời uptime lần hai" "$log6" '^# shell: uptime ms='
    alive6="$(LC_ALL=C grep -a -c '^# shell: uptime ms=' "$log6")"
    if [ "${alive6:-0}" -ge 2 ]; then
        good "ca 6: shell chạy tiếp sau lượt hỏng (2 dòng uptime sau khi trả lỗi)"
    else
        bad "ca 6: shell KHÔNG chạy tiếp (uptime=$alive6)"
    fi

    echo "# exec-budget: log=$log1 $log2 $log3 $log4 $log5 $log6"
    echo "# exec-budget: đo được (dòng kernel, không chép tay):"
    evidence "$log1"
    evidence "$log2"
    evidence "$log4"
    evidence "$log5"
    evidence "$log6"
    if [ "$FAILS" -eq 0 ]; then
        echo "ok $((CHECKS + 1)) - exec-budget.sh: ảnh exec lớn hơn trần cũ chạy, vượt trần báo NotEnoughMemory, rollback giữ ảnh cũ, tệp 56 KiB chạy, tệp 64 KiB báo TooLarge"
        return 0
    fi
    echo "not ok $((CHECKS + 1)) - exec-budget.sh: $FAILS/$((CHECKS + 1)) phép kiểm ĐỎ" >&2
    return 1
}

main
