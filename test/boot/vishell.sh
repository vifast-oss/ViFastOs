#!/usr/bin/env bash
# SPDX-License-Identifier: MIT OR Apache-2.0
# **`KT-424`** (`D2-274` R4 / `D2-275` Q5, W10c — "chốt đại tu") — runner QEMU **thật** cho **hai
# ứng dụng U-mode của ảnh sản phẩm**: `vishell.elf` (`KT-424b`: shell + trình thông dịch ViScript
# gọn) và `u1b-demo.elf` (`KT-424c`: PAL `sys::pal::vifast` — stdout/clock/alloc/fs/thread).
#
# # Vì sao là runner của **ảnh**, không phải của từng crate
#
# Hai ứng dụng là **ảnh con `exec`** của ảnh `product-all`: chúng nằm **trên đĩa FS** do
# `vifast-fsutil` seed (0 `include_bytes!`), kernel nạp bằng `Tcb.Exec` (`run /vishell.elf`), và
# **thừa hưởng CSpace của `shell`** — nên **không** cần cap boot mới, **không** đốt khe `Untyped`
# (ảnh đã dùng **6/6**), **không** tốn khe `MAX_PROCS`. Runner này kiểm **cả hai phía**:
#
#   * **tăng** — dòng evidence do **chính chương trình** in (`# vishell:` / `# u1b:`), kèm dòng
#     của kernel `# product exec: path=… src=fs bytes=<n> … check=1` (nạp từ đĩa, nguyên tử);
#   * **giảm** — ca âm: `run /khong.elf` (thiếu tệp) và `run /vishell.elf` khi **thiếu**
#     `/vishell.vs` ⇒ chương trình fail-closed có tên (`# vishell: loi NotFound line=1`,
#     `shell_exit=66`), **không** có `# vishell: exit code=0`, không `PANIC`.
#
# **`KT-428`** (`D2-283`) — boot 2 gõ thêm `uptime` **trước** `run /u1b-demo.elf` để đối chiếu
# `clock::now` (syscall 11) với `# shell: uptime ms=` trong **cùng** boot, và kiểm bằng chứng mới
# của PAL: `thread::spawn` trên TCB/SC **do rig `proc_exec` cấp** (`# product exec bundle: … ok=1`),
# kế toán Frame cấp/trả (`alloc ledger`), clock hai mốc.
#
# **`KT-429`** (`D2-286`) — boot 2 kiểm client `fs.vidl` nói với **server thật** (`fs_qemu`):
# `open`/`write`/`read` khớp byte + ba ca âm **có tên** (server vắng ⇒ `InvalidCapability`,
# buffer cap sai ⇒ `InvalidCapability`, fd quá bảng ⇒ `Busy`) và bundle cap đã **tổng quát** cho
# mọi ảnh `exec` (boot 1 `/vishell.elf` cũng có dòng `# product exec bundle:`).
#
# **`KT-434`** — boot 2 kiểm `thread::spawn` **và `join`** chạy thật: kernel cấp một lượt ngắn
# cho TCB dự phòng của bundle (`# product thread: … stop=exit code=42`), `join` trả đúng exit
# code của luồng con (`# u1b: thread join ok tasks=1 value=42`) và ca âm **join hai lần** trả
# `BadState` **có tên** (không treo).
#
# **`KT-442`** — boot 2 kiểm `u1b-std` đọc/ghi tệp **lớn hơn** `MAX_IO = 512` **liền mạch**:
# `File::write`/`read` nhận buffer 4 KiB rồi client tự chia **8 lô** 512 B theo `off` (không đổi
# `fs.vidl`/ABI); dòng evidence `# u1b: file big write=4096 read=4096 match=1 chunks=8` lấy
# `chunks` từ số request **đo được** (`IpcStats`), byte đọc về khớp từng byte. Kèm hai ca âm:
# đọc **quá** EOF ⇒ `0` byte không lỗi, và **ghi** khi FS không phục vụ buffer ⇒
# `InvalidCapability` **có tên** (không giả vờ thành công).
#
# **`KT-444`** (`D2-313`) — **ứng dụng mẫu `bigfile`** (chương trình riêng của ảnh, dựng bằng cargo
# với đúng bộ cờ LTO/`opt-level=z`) ghi `/big.txt` **4 KiB** từ U-mode bằng client `fs.vidl` của
# `u1b-std`, đọc lại **so từng byte** và in
# `# bigfile: write=4096 read=4096 match=1 chunks=8 sha=<hex> ok=1`. Runner lấy tệp **từ đĩa** bằng
# `vifast-fsutil` và tự kiểm `shasum -a 256` ⇒ digest của khách được đối chiếu **độc lập**. Sau đó
# **`cat /big.txt`** trong `vishell.elf` đọc lại > 512 B (từng lô 24 B của giao thức FS) và in
# `# vishell: cat ok bytes=4096`; runner trích đúng 4096 B trong log UART rồi `cmp` với tệp trên
# đĩa. Ca âm: `cat /khong.txt` ⇒ `# vishell: loi NotFound line=1` + `shell_exit=66`.
#
# # Bằng chứng TAP
#
# `1..N` + `ok n - <nhãn>`; exit 0 = xanh, 1 = đỏ, 2 = lỗi môi trường/thiếu công cụ.
#
# Dùng:
#   bash test/boot/vishell.sh                # build ảnh + ELF (kèm bigfile), 7 lần boot QEMU
#   bash test/boot/vishell.sh --no-build     # dùng ảnh/ELF đã build
#   KT424_IMAGE=<ảnh> KT424_LOGDIR=/tmp/kt424 bash test/boot/vishell.sh
set -u

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# shellcheck source=../../bin/lib/os-root.sh
. "$HERE/../../bin/lib/os-root.sh"
os_root_init "$HERE"
V2_ROOT="$OS_SRC"
REPO="$(cd "$V2_ROOT" && pwd)"
TARGET="riscv64gc-unknown-none-elf"
BUILD=1
IMAGE="${KT424_IMAGE:-}"
LOGDIR="${KT424_LOGDIR:-/tmp/vifast-kt424-vishell-$(date +%Y%m%d-%H%M%S)-$$}"
CHECKS=0
FAILS=0
READY_DS=250
TIMEOUT_DS=400
QEMU=""
SBI=""
FSUTIL=""
BIGFILE_ELF=""
BIG_TXT=""

die() {
    echo "vishell: $*" >&2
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
    --image)
        [ "$#" -ge 2 ] || die "--image cần tham số"
        IMAGE="$2"
        shift 2
        ;;
    --print-logdir)
        echo "$LOGDIR"
        exit 0
        ;;
    --help | -h)
        sed -n '2,30p' "$0"
        exit 0
        ;;
    *) die "tham số lạ: $1" ;;
    esac
done

export PATH="$HOME/.cargo/bin:/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin:$PATH"
mkdir -p "$LOGDIR" || die "không tạo được $LOGDIR"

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

ELFS="${CARGO_TARGET_DIR:-$V2_ROOT/kernel/target}/$TARGET/release/user-elfs"
# **Q-2c** — target **riêng** cho vishell: tránh bước khác trong T2 rebuild cùng đường dẫn với
# feature khác (đo được: ảnh `# k3 halt` thay vì `shell>` khi dùng chung CARGO_TARGET_DIR).
VISHELL_TARGET="${KT424_TARGET:-$V2_ROOT/target-task/kt424}"
IMAGE="${IMAGE:-$VISHELL_TARGET/$TARGET/release/vifast-kbin-riscv64}"

# Ảnh sản phẩm `product-all` **đã gồm** `product-apps` (`KT-424`): hook `build.rs` dựng
# `vishell.elf` + `u1b-demo.elf` và xuất `user-elfs/` — **một** đường build, không script phụ.
build_image() {
    if [ "$BUILD" = 0 ] && [ -f "$IMAGE" ]; then return 0; fi
    command -v cargo >/dev/null 2>&1 || die "không có cargo (cần build ảnh product-all)"
    ( cd "$V2_ROOT/kernel" &&
        CARGO_TARGET_DIR="$VISHELL_TARGET" \
            cargo build --release -p vifast-kbin-riscv64 --target "$TARGET" --features product-all ) \
        >"$LOGDIR/image-build.log" 2>&1 || die "build ảnh product-all FAIL (xem $LOGDIR/image-build.log)"
    [ -f "$IMAGE" ] || die "không thấy ảnh $IMAGE sau build"
}

build_fsutil() {
    FSUTIL="${KT424_FSUTIL:-$VISHELL_TARGET/release/vifast-fsutil}"
    if [ -x "$FSUTIL" ]; then return 0; fi
    ( cd "$V2_ROOT" && CARGO_TARGET_DIR="$VISHELL_TARGET" cargo build --release -p vifast-fsutil ) >"$LOGDIR/fsutil-build.log" 2>&1 ||
        die "build vifast-fsutil FAIL (xem $LOGDIR/fsutil-build.log)"
    [ -x "$FSUTIL" ] || die "không thấy $FSUTIL"
}

# **`KT-444`** — dựng `bigfile.elf` bằng **cargo** (member `vifast-programs`), đúng bộ cờ kích
# thước mà `build-demo.sh`/`build-probe.sh` dùng cho ảnh `exec`: linker script `init.ld` của
# riscv64 (VA user `0x4000_0000`), `--cfg rt_alloc` cho shim/DMA, `opt-level=z` + LTO + `strip`.
# Vì sao không dựa `build.rs` của kernel: danh sách ứng dụng nhúng nằm ở `kernel/**` — ngoài
# phạm vi `KT-444`; đây đúng đường **ELF từ FS** mà runner seed bằng `vifast-fsutil`.
build_bigfile() {
    BIGFILE_ELF="${KT444_BIGFILE_ELF:-$ELFS/bigfile.elf}"
    if [ "$BUILD" = 0 ] && [ -f "$BIGFILE_ELF" ]; then return 0; fi
    command -v cargo >/dev/null 2>&1 || die "không có cargo (cần build bigfile.elf)"
    local lds="$V2_ROOT/kernel/vifast-kbin-riscv64/init/init.ld"
    [ -f "$lds" ] || die "không thấy linker script $lds"
    local td="$VISHELL_TARGET"
    (
        cd "$REPO" &&
            CARGO_TARGET_DIR="$td" \
                RUSTFLAGS="--cfg rt_alloc --check-cfg=cfg(rt_alloc) --check-cfg=cfg(test) -C link-arg=-T$lds -C strip=symbols ${RUSTFLAGS:-}" \
                cargo build --manifest-path "$V2_ROOT/user/Cargo.toml" -p vifast-programs \
                --bin bigfile --target "$TARGET" --release \
                --config 'profile.release.panic="abort"' \
                --config 'profile.release.opt-level="z"' \
                --config 'profile.release.lto=true' \
                --config 'profile.release.codegen-units=1' \
                --config 'profile.release.debug=0'
    ) >"$LOGDIR/bigfile-build.log" 2>&1 ||
        die "build bigfile.elf FAIL (xem $LOGDIR/bigfile-build.log)"
    mkdir -p "$(dirname "$BIGFILE_ELF")" || die "không tạo được thư mục cho $BIGFILE_ELF"
    cp -f "$td/$TARGET/release/bigfile" "$BIGFILE_ELF" || die "không copy được bigfile.elf"
    [ -f "$BIGFILE_ELF" ] || die "không thấy $BIGFILE_ELF sau build"
}

# Kịch bản ViScript của ca dương — đúng bộ lệnh đã đo ở `KT-424b` (echo/set/while/if/mkdir/
# write/cat/ls/rm); chạy **một** lần để seed `/vishell.vs`.
script_main() {
    cat <<'VS'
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
VS
}

# **`KT-444`** — kịch bản `cat /big.txt`: tệp 4 KiB **do bigfile.elf ghi từ U-mode**, runner lấy
# từ đĩa rồi seed lại vào ca này (chuỗi chứng cứ: khách ghi → host lấy → khách khác đọc).
script_cat() {
    cat <<'VS'
cat /big.txt
VS
}

# **`KT-444`** — ca âm: `cat` tệp **không tồn tại** ⇒ lỗi có tên, không in `cat ok bytes=`.
script_cat_missing() {
    cat <<'VS'
cat /khong.txt
VS
}

# `seed_disk <đĩa> <script: main|cat|catmiss|-> <bigfile: 0|1> <bigtxt: 0|1>` — seed ELF (và
# kịch bản/tệp mẫu) lên đĩa FS rồi đọc lại **từng byte** trên host trước khi boot (không tin bước
# ghi). `-` = không seed `/vishell.vs` (ca âm thiếu kịch bản); `bigtxt` = `/big.txt` do chính
# `bigfile.elf` ghi ra ở boot trước, runner lấy từ đĩa rồi seed lại cho ca `cat`.
seed_disk() {
    local disk="$1" script="$2" with_bigfile="$3" with_bigtxt="$4"
    rm -f "$disk"
    dd if=/dev/zero of="$disk" bs=1024 count=4096 >/dev/null 2>&1 || return 1
    "$FSUTIL" mkfs "$disk" >/dev/null || return 1
    "$FSUTIL" put-file "$disk" "/vishell.elf" "$ELFS/vishell.elf" || return 1
    "$FSUTIL" put-file "$disk" "/u1b-demo.elf" "$ELFS/u1b-demo.elf" || return 1
    if [ "$with_bigfile" = 1 ]; then
        [ -f "$BIGFILE_ELF" ] || return 1
        "$FSUTIL" put-file "$disk" "/bigfile.elf" "$BIGFILE_ELF" || return 1
        "$FSUTIL" get "$disk" "/bigfile.elf" >"$LOGDIR/bigfile.elf.get" || return 1
        cmp -s "$LOGDIR/bigfile.elf.get" "$BIGFILE_ELF" || return 1
    fi
    case "$script" in
    main) script_main >"$LOGDIR/vishell.vs" ;;
    cat) script_cat >"$LOGDIR/vishell.vs" ;;
    catmiss) script_cat_missing >"$LOGDIR/vishell.vs" ;;
    -) : ;;
    *) return 1 ;;
    esac
    if [ "$script" != "-" ]; then
        "$FSUTIL" put-file "$disk" "/vishell.vs" "$LOGDIR/vishell.vs" || return 1
        "$FSUTIL" get "$disk" "/vishell.vs" >"$LOGDIR/vishell.vs.get" || return 1
        cmp -s "$LOGDIR/vishell.vs.get" "$LOGDIR/vishell.vs" || return 1
    fi
    if [ "$with_bigtxt" = 1 ]; then
        [ -f "$BIG_TXT" ] || return 1
        "$FSUTIL" put-file "$disk" "/big.txt" "$BIG_TXT" || return 1
        "$FSUTIL" get "$disk" "/big.txt" >"$LOGDIR/big.txt.seed.get" || return 1
        cmp -s "$LOGDIR/big.txt.seed.get" "$BIG_TXT" || return 1
    fi
    "$FSUTIL" get "$disk" "/vishell.elf" >"$LOGDIR/vishell.elf.get" || return 1
    cmp -s "$LOGDIR/vishell.elf.get" "$ELFS/vishell.elf" || return 1
    "$FSUTIL" get "$disk" "/u1b-demo.elf" >"$LOGDIR/u1b.elf.get" || return 1
    cmp -s "$LOGDIR/u1b.elf.get" "$ELFS/u1b-demo.elf" || return 1
}

# `boot_case <tên> <script: main|cat|catmiss|-> <bigfile: 0|1> <bigtxt: 0|1> <dòng lệnh shell>` —
# một boot sạch tới prompt `shell>`, gõ đúng **một** dòng lệnh, chờ dòng kết thúc của phiên hoặc
# kernel halt (hết hạn thì thôi), rồi `kill` **PID của mình**.
boot_case() {
    local name="$1" script="$2" with_bigfile="$3" with_bigtxt="$4" cmd="$5"
    local disk="$LOGDIR/disk.$name.img"
    local log="$LOGDIR/$name.log"
    local fifo="$LOGDIR/fifo.$name.$$"
    local pid waited
    seed_disk "$disk" "$script" "$with_bigfile" "$with_bigtxt" ||
        die "seed đĩa ($name) bằng vifast-fsutil FAIL"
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
        echo "# vishell: $name KHÔNG lên prompt shell> (xem $log)" >&2
    else
        printf '%s\n' "$cmd" >&9
        # Chờ dòng kết thúc của phiên (`exit code=`/`shell_exit=`) hoặc kernel halt.
        waited=0
        while [ "$waited" -lt "$TIMEOUT_DS" ]; do
            has "$log" '^# vishell: exit code=' && break
            has "$log" '^# vishell: loi ' && break
            has "$log" '^# u1b: done$' && break
            has "$log" '^# bigfile: ' && break
            has "$log" '^# shell: run ' && break
            kill -0 "$pid" 2>/dev/null || break
            sleep 0.1
            waited=$((waited + 1))
        done
        waited=0
        while [ "$waited" -lt 100 ] && ! has "$log" '^# product halt:'; do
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

# SHA-256 của một tệp trên host — nguồn kiểm **độc lập** cho digest mà `bigfile.elf` in ra.
sha256_file() {
    if command -v shasum >/dev/null 2>&1; then
        shasum -a 256 "$1" | awk '{print $1}'
    elif command -v sha256sum >/dev/null 2>&1; then
        sha256sum "$1" | awk '{print $1}'
    else
        return 1
    fi
}

main() {
    find_qemu
    build_image
    build_fsutil
    build_bigfile
    [ -f "$ELFS/vishell.elf" ] || die "không thấy $ELFS/vishell.elf (bật feature product-apps rồi build release)"
    [ -f "$ELFS/u1b-demo.elf" ] || die "không thấy $ELFS/u1b-demo.elf"
    local vs_bytes u1b_bytes bf_bytes
    # Tệp `/big.txt` **do bigfile.elf ghi** được runner lấy lại từ đĩa vào đây (boot 3) rồi seed
    # vào đĩa của ca `cat` (boot 4) — chuỗi bằng chứng khép kín: khách ghi → host lấy → khách đọc.
    BIG_TXT="$LOGDIR/big.txt.get"
    vs_bytes="$(wc -c <"$ELFS/vishell.elf" | tr -d ' ')"
    u1b_bytes="$(wc -c <"$ELFS/u1b-demo.elf" | tr -d ' ')"
    bf_bytes="$(wc -c <"$BIGFILE_ELF" | tr -d ' ')"
    echo "# vishell: image=$IMAGE vishell.elf=$vs_bytes B u1b-demo.elf=$u1b_bytes B bigfile.elf=$bf_bytes B"
    # Trần **40 KiB** của `run` (`shell::MAX_RUN_BYTES`) + ngân sách `Tcb.Exec` (ít slot mapping
    # còn lại, stack 1 trang): ELF lớn hơn 40 KiB bị shell từ chối **trước** khi boot.
    local limit=$((40 * 1024))
    if [ "$vs_bytes" -le "$limit" ] && [ "$u1b_bytes" -le "$limit" ] && [ "$bf_bytes" -le "$limit" ]; then
        good "kích thước ELF trong trần run (vishell=$vs_bytes, u1b=$u1b_bytes, bigfile=$bf_bytes ≤ $limit)"
    else
        bad "ELF vượt trần run ($vs_bytes/$u1b_bytes/$bf_bytes > $limit)"
    fi

    # ---- boot 1: ca dương `vishell.elf` (đọc /vishell.vs qua FS U-mode) ----
    local log1
    log1="$(boot_case main main 0 0 'run /vishell.elf')"
    check "vishell: lên U-mode (# vishell: up impl=probe)" "$log1" '^# vishell: up impl=probe$'
    check "vishell: nạp /vishell.vs qua FS U-mode (bytes>0)" "$log1" \
        '^# vishell: script path=/vishell\.vs bytes=[1-9][0-9]*$'
    check "vishell: chạy hết kịch bản (exit code=0)" "$log1" '^# vishell: exit code=0$'
    check "kernel: nạp /vishell.elf TỪ ĐĨA FS (src=fs bytes=$vs_bytes)" "$log1" \
        "^# product exec: path=/vishell\\.elf src=fs bytes=${vs_bytes} "
    check "kernel: exec nguyên tử (check=1)" "$log1" \
        '^# product exec: path=/vishell\.elf .*check=1$'
    # **`KT-436b`** — `netsrv` (dịch vụ `net`) gọi `ns.register` **một lần** khi driver lên; boot
    # này có `-netdev` nên dòng evidence **phải** có mặt **với cap thật**: rig `proc_netsrv` cấp
    # `NS_EP` (ô 28) và `namesrv` nạp **trước** netsrv ⇒ `Call` qua tầng IPC thật trả `ok=1`.
    check "KT-436b: netsrv gọi ns.register(net) — có NS_EP ô 28 ⇒ ok=1 cap=ok" \
        "$log1" '^# ns: register name=net ep=9 ok=1 cap=ok$'
    check "KT-436b: netsrv rút tên khi thoát (không để lại cap chết trong bảng)" \
        "$log1" '^# ns: unregister name=net ok=1$'
    check_absent "KT-436 ca âm: gpu/input/rng không chạy trong ảnh product-all ⇒ không có dòng ns.register" \
        "$log1" '^# ns: register name=(gpu|input|rng)'
    check "boot 1: halt sạch (kernel thoát có kiểm soát)" "$log1" '^# product halt:'
    check_absent "boot 1: không PANIC" "$log1" '^PANIC'
    check_absent "boot 1: không fault U-mode" "$log1" '^# product fault'

    # ---- boot 2: ca dương `u1b-demo.elf` (PAL stdout/clock/alloc/fs/thread) ----
    # **`KT-428`** — gõ `uptime` **trước** `run` để đối chiếu `clock::now` (syscall 11) với
    # `# shell: uptime ms=` của shell trong **cùng** một boot (hai dòng, cùng nguồn `ClockRead`).
    local log2
    log2="$(boot_case u1b - 0 0 'uptime
run /u1b-demo.elf')"
    check "u1b: PAL lên (boot_abi=3, arch=riscv64)" "$log2" '^# u1b: pal up boot_abi=3 arch=riscv64$'
    check "u1b: đọc đúng 8 ô BootCapLayout v3" "$log2" \
        '^# u1b: caps tcb=10 cspace=20 ns=28 vspace=35 ram_untyped=36 irq_ctrl=37 ecam=38 mmio=39$'
    check "u1b: stdout/alloc/clock/thread đều chạy" "$log2" '^# u1b: thread coop tasks=2 '
    # **`KT-428`** — bằng chứng mới: client `fs.vidl` (loopback fssrv cùng stub dây) + thread
    # spawn thật (TCB do rig `proc_exec` cấp) + clock hai mốc + allocator.
    # **`KT-429`** (`D2-286`) — client `fs.vidl` nói với **server thật** (`fs_qemu`), không loopback:
    # `open`/`write`/`close` + `open`/`read`/`close` trên đĩa thật, byte khớp; ba ca âm có tên.
    check "u1b: fs.vidl qua server thật mở/ghi/đọc khớp byte" "$log2" \
        '^# u1b: fs ipc open=ok fd=[0-9]+ ep=7 write=12 read=12 match=1$'
    # **`KT-442`** — tệp 4 KiB: client chia **8 lô** 512 B theo `off` (số lô **đo** từ `IpcStats`),
    # đọc lại khớp từng byte; hai ca âm có tên (EOF trả 0, ghi khi buffer/FS không phục vụ).
    check "u1b: tệp 4 KiB ghi/đọc liền mạch (8 lô × 512 B, byte khớp)" "$log2" \
        '^# u1b: file big write=4096 read=4096 match=1 chunks=8$'
    check "u1b: ca âm — đọc quá EOF ⇒ 0 byte, không lỗi" "$log2" \
        '^# u1b: file big eof read=0 ok=1$'
    check "u1b: ca âm — ghi khi buffer/FS không phục vụ ⇒ InvalidCapability có tên" "$log2" \
        '^# u1b: file big badcap write err=InvalidCapability ok=1$'
    check "u1b: ca âm — server vắng ⇒ InvalidCapability (không treo)" "$log2" \
        '^# u1b: fs ipc absent slot=[0-9]+ err=InvalidCapability ok=1$'
    check "u1b: ca âm — buffer cap sai ⇒ InvalidCapability" "$log2" \
        '^# u1b: fs ipc badcap cap=[0-9]+ err=InvalidCapability ok=1$'
    check "u1b: ca âm — fd quá bảng ⇒ Busy (16 fd)" "$log2" \
        '^# u1b: fs ipc fds open=16 err=Busy ok=1$'
    check "u1b: thread spawn TCB thật (Configure+Resume)" "$log2" \
        '^# u1b: thread spawn ok tasks=1 slot=[0-9]+ running=1$'
    # **`KT-434`** — `join` **thật**: kernel cấp lượt cho TCB dự phòng của bundle (dòng
    # `# product thread:`), luồng con `Exit` với `THREAD_CODE=42`, `join` thu hồi slot và trả
    # đúng exit code; ca âm join hai lần ⇒ `BadState` có tên (không treo, không trả giá trị cũ).
    check "u1b: TCB con có lượt chạy thật (proc_rt, dừng ở Exit code=42)" "$log2" \
        '^# product thread: tcb=[0-9]+ sp=0x[0-9a-f]+ parent_sp=0x[0-9a-f]+ stop=exit code=42$'
    check "u1b: thread join thu hồi TCB con + trả exit code" "$log2" \
        '^# u1b: thread join ok tasks=1 value=42$'
    check "u1b: ca âm — join hai lần ⇒ BadState có tên (không treo)" "$log2" \
        '^# u1b: thread join twice err=BadState ok=1$'
    check "u1b: allocator thật (Vec/String/Heap)" "$log2" \
        '^# u1b: alloc vec n=16 sum=376 string=11 heap used=[0-9]+/[0-9]+$'
    check "u1b: alloc không rò — kế toán Frame trước/sau (cấp 3, trả 3)" "$log2" \
        '^# u1b: alloc ledger pages=3 live=3 after=0 free=[0-9]+->[0-9]+ accounting=1$'
    check "kernel: bundle cap cho ảnh exec (VSpace/IPC/buffer/TCB/SC) + ngân sách mappings" "$log2" \
        '^# product exec bundle: path=/u1b-demo\.elf vspace=35 ipc=50 buf=49 tcb=42 sc=44 .*ok=1 err=0 step=11 mappings=[0-9]+ objects=[0-9]+ frames=[0-9]+ caps=[0-9]+$'
    # Đối chiếu `clock::now` ↔ `# shell: uptime ms=` (cùng boot, cùng nguồn syscall 11):
    # `uptime_ms` của demo phải ≥ shell và lệch không quá 3 s (thời gian exec + chạy demo).
    local shell_ms u1b_ms
    shell_ms="$(LC_ALL=C grep -a -oE '^# shell: uptime ms=[0-9]+' "$log2" | head -1 | grep -oE '[0-9]+$')"
    u1b_ms="$(LC_ALL=C grep -a -oE '^# u1b: clock ns=[0-9]+ ns2=[0-9]+ delta=[0-9]+ uptime_ms=[0-9]+ mono=1' "$log2" | head -1 | sed -E 's/.*uptime_ms=([0-9]+).*/\1/')"
    if [ -n "$shell_ms" ] && [ -n "$u1b_ms" ] && [ "$u1b_ms" -ge "$shell_ms" ] && \
        [ "$((u1b_ms - shell_ms))" -le 30000 ]; then
        good "u1b: clock::now khớp # shell: uptime ms= (shell=$shell_ms demo=$u1b_ms)"
    else
        bad "u1b: clock::now lệch # shell: uptime ms= (shell=${shell_ms:-?} demo=${u1b_ms:-?})"
    fi
    check "u1b: hết chương trình (# u1b: done)" "$log2" '^# u1b: done$'
    check "kernel: nạp /u1b-demo.elf TỪ ĐĨA FS (bytes=$u1b_bytes)" "$log2" \
        "^# product exec: path=/u1b-demo\\.elf src=fs bytes=${u1b_bytes} "
    check_absent "boot 2: không PANIC" "$log2" '^PANIC'

    # ---- boot 3: `KT-444` — ứng dụng mẫu `bigfile.elf`: `/big.txt` 4 KiB qua `fs.vidl` ----
    local log3
    log3="$(boot_case bigfile - 1 0 'run /bigfile.elf')"
    check "bigfile: ghi 4 KiB (8 lô × 512 B) rồi đọc lại khớp từng byte" "$log3" \
        '^# bigfile: write=4096 read=4096 match=1 chunks=8 sha=[0-9a-f]{64} ok=1$'
    check "kernel: nạp /bigfile.elf TỪ ĐĨA FS (src=fs bytes=$bf_bytes)" "$log3" \
        "^# product exec: path=/bigfile\\.elf src=fs bytes=${bf_bytes} "
    check "kernel: exec /bigfile.elf nguyên tử (check=1)" "$log3" \
        '^# product exec: path=/bigfile\.elf .*check=1$'
    check "bigfile: kernel halt sạch sau Exit" "$log3" '^# product halt:'
    check_absent "boot 3: không PANIC" "$log3" '^PANIC'
    # Tệp **do khách ghi** được lấy lại từ đĩa bằng `vifast-fsutil`; `sha256_file` (host) kiểm
    # **độc lập** digest mà `bigfile.elf` in ra — không tin số tự khai.
    local bf_sha host_sha bf_size
    bf_sha="$(LC_ALL=C grep -a -oE '^# bigfile: write=4096 read=4096 match=1 chunks=8 sha=[0-9a-f]{64} ok=1$' "$log3" |
        head -1 | sed -E 's/.*sha=([0-9a-f]{64}).*/\1/')"
    "$FSUTIL" get "$LOGDIR/disk.bigfile.img" "/big.txt" >"$BIG_TXT" ||
        die "get /big.txt từ đĩa bigfile FAIL"
    bf_size="$(wc -c <"$BIG_TXT" | tr -d ' ')"
    host_sha="$(sha256_file "$BIG_TXT" || true)"
    if [ "$bf_size" = 4096 ] && [ -n "$bf_sha" ] && [ "$bf_sha" = "$host_sha" ]; then
        good "bigfile: /big.txt trên đĩa 4096 B, SHA-256 khớp dòng evidence (host kiểm độc lập)"
    else
        bad "bigfile: /big.txt trên đĩa lệch (bytes=${bf_size:-?} guest_sha=${bf_sha:-?} host_sha=${host_sha:-?})"
    fi

    # ---- boot 4: `KT-444` — `vishell` `cat /big.txt` > 512 B, đọc chính tệp bigfile đã ghi ----
    local log4
    log4="$(boot_case catbig cat 0 1 'run /vishell.elf')"
    check "vishell cat: đọc tệp 4 KiB > 512 B (cat ok bytes=4096)" "$log4" \
        '^# vishell: cat ok bytes=4096$'
    check "vishell cat: phiên kết thúc sạch (exit code=0)" "$log4" '^# vishell: exit code=0$'
    check "kernel: nạp /vishell.elf TỪ ĐĨA FS ở ca cat (bytes=$vs_bytes)" "$log4" \
        "^# product exec: path=/vishell\\.elf src=fs bytes=${vs_bytes} "
    check_absent "boot 4: không PANIC" "$log4" '^PANIC'
    # Trích **đúng 4096 B** ngay trước dòng `# vishell: cat ok bytes=4096` trong log UART rồi so
    # **từng byte** với `/big.txt` mà bigfile đã ghi (tệp host lấy từ đĩa ở boot 3).
    local cat_off cat_start cat_bytes ok_cat
    cat_off="$(LC_ALL=C grep -a -bo '# vishell: cat ok bytes=4096' "$log4" | head -1 | cut -d: -f1)"
    ok_cat=0
    cat_bytes=""
    if [ -n "$cat_off" ] && [ "$cat_off" -ge 4097 ]; then
        cat_start=$((cat_off - 4097))
        tail -c "+$((cat_start + 1))" "$log4" | head -c 4096 >"$LOGDIR/cat.big.get" || true
        cat_bytes="$(wc -c <"$LOGDIR/cat.big.get" | tr -d ' ')"
        if [ "$cat_bytes" = 4096 ] && cmp -s "$LOGDIR/cat.big.get" "$BIG_TXT"; then
            ok_cat=1
        fi
    fi
    if [ "$ok_cat" = 1 ]; then
        good "vishell cat: 4096 B in ra khớp TỪNG BYTE với /big.txt lấy từ đĩa"
    else
        bad "vishell cat: nội dung in ra lệch /big.txt (offset=${cat_off:-?} bytes=${cat_bytes:-?})"
    fi

    # ---- boot 5: `KT-444` ca âm — `cat` tệp KHÔNG tồn tại: lỗi có tên, không in `cat ok` ----
    local log5
    log5="$(boot_case catmiss catmiss 0 0 'run /vishell.elf')"
    check "ca âm: vishell cat tệp thiếu ⇒ loi NotFound có tên (line=1)" "$log5" \
        '^# vishell: loi NotFound line=1$'
    check "ca âm: mã thoát fail-closed của phiên (shell_exit=66)" "$log5" 'shell_exit=66'
    check_absent "ca âm: KHÔNG in 'cat ok bytes=' khi cat lỗi" "$log5" '^# vishell: cat ok bytes='
    check_absent "ca âm: không PANIC" "$log5" '^PANIC'

    # ---- boot 6: ca âm — `run` tệp KHÔNG có trên đĩa (fail-closed ở tầng shell) ----
    local log6
    log6="$(boot_case missing - 0 0 'run /khong.elf')"
    check "ca âm: run tệp thiếu ⇒ shell báo lỗi có tên (# shell: run …)" "$log6" '^# shell: run '
    check_absent "ca âm: KHÔNG nạp được ảnh (không có '# product exec: path=/khong.elf')" "$log6" \
        '^# product exec: path=/khong\.elf '
    check_absent "ca âm: không PANIC" "$log6" '^PANIC'

    # ---- boot 7: ca âm — `vishell.elf` chạy khi THIẾU /vishell.vs (lỗi của chính chương trình) ----
    local log7
    log7="$(boot_case nous - 0 0 'run /vishell.elf')"
    check "ca âm: vishell fail-closed khi thiếu kịch bản (# vishell: loi NotFound line=0)" "$log7" \
        '^# vishell: loi NotFound line=[0-9]+$'
    check "ca âm: mã thoát fail-closed của phiên (shell_exit=66)" "$log7" 'shell_exit=66'
    check_absent "ca âm: KHÔNG có exit code=0 khi thiếu kịch bản" "$log7" '^# vishell: exit code=0$'
    check_absent "ca âm: không PANIC" "$log7" '^PANIC'

    echo "# vishell: log=$log1 $log2 $log3 $log4 $log5 $log6 $log7"
    if [ "$FAILS" -eq 0 ]; then
        echo "ok $((CHECKS + 1)) - vishell.sh: vishell + u1b-demo + bigfile chạy thật trên ảnh product-all (7 boot, ca âm)"
        return 0
    fi
    echo "not ok $((CHECKS + 1)) - vishell.sh: $FAILS/$((CHECKS + 1)) phép kiểm ĐỎ" >&2
    return 1
}

main
