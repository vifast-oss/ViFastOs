#!/usr/bin/env bash
# SPDX-License-Identifier: MIT OR Apache-2.0
# **`KT-423g`** (W9b-2, `D2-271`/`D2-274`/`D2-275` R2/Q5) — runner QEMU **thật** cho `nvmesrv`
# trên ảnh sản phẩm `product-all`: **`-device nvme`** (ổ dữ liệu riêng) + đĩa FS `virtio-blk`,
# seed `nvmesrv.elf` lên **đĩa FS** bằng `vifast-fsutil`, rồi gõ `run /nvmesrv.elf` ở prompt shell
# để kernel nạp ELF **từ đĩa** (`exec(path)` = `Tcb.Exec`, `KT-422c`) — **0 dòng `v2/kernel/`**.
#
# # Vì sao runner này **đo** thay vì chỉ khẳng định
#
# `KT-423g` phải trả lời **hai** câu bằng máy, không bằng lời:
#
# 1. **Cơ chế nạp** đúng: `nvmesrv.elf` nằm **trên đĩa** (không `include_bytes!`) và kernel nạp nó
#    bằng `run`/`exec(path)` — neo `^# product exec: path=/nvmesrv\.elf src=fs bytes=<size> …`.
# 2. **CSpace của ảnh `exec(path)` có cap PCI/DMA hay không** — chính chương trình in ra mã trả
#    của **năm** invocation thật (`# nvme: caps self_vspace=… ram_untyped=… irq_ctrl=… pci_ecam=…
#    pci_mmio=… missing=…`, `1` = `InvalidCapability`). Song song, kernel in ca âm "app thường"
#    của `D2-274` §2 (`shell_slots_empty=4 shell_fail_closed=1`) và probe PCI **có** cap in
#    `# pci: found=1 … class=0x10802` ⇒ thiết bị NVMe **có thật** trên bus.
#
# Đó là hai phép đo **độc lập**: `run <path>` thừa hưởng CSpace của **shell** (`BootCapLayout`
# ô `35..39` = `0xFFFF`), nên đường đó fail-closed có tên (`# nvme: no cap pci_or_dma … exit=94`);
# còn ảnh `exec(path)` của **riêng** `/nvmesrv.elf` được rig `proc_nvme` (`D2-278`) **copy** cap
# hạ tầng sang (`missing=0`) — không nới `MAX_MAPPINGS`/`MAX_UNTYPED_SLOTS` nào.
#
# **`KT-423g-b`** — đóng nợ cuối: sau khi sửa `DW3` (dây = nội bộ, NVMe Figure 93) và `NSID = 0`
# cho `Identify Namespace List`, `Nvme::new` **thành công** trên QEMU thật và driver chạy
# `write → flush → read → verify` **từng byte**; runner neo **5** dòng evidence (`init ok` + 4
# dòng I/O) và kiểm **độc lập trên host** rằng 4096 B đầu của `nvme.img` đúng mẫu.
#
# # Bằng chứng TAP
#
# `1..N` + `ok n - <nhãn>`; exit 0 = xanh, 1 = đỏ, 2 = lỗi môi trường/thiếu công cụ.
#
# Hai nhánh (KT-423h):
#   (a) **`--probe`** (mặc định): đĩa NVMe **chưa format** ⇒ `nvme-probe.elf` chạy
#       write→flush→read→verify (bằng chứng I/O thật của `KT-423g`).
#   (b) **`--fs`**: đĩa NVMe **đã format + seed** bằng `vifast-fsutil` ⇒ `run /nvmesrv.elf`
#       (dịch vụ khối) đăng ký `blk` với `namesrv`, `fs_qemu` mount volume NVMe **qua
#       `blk.vidl`**, đọc tệp seed + ghi tệp mới (kiểm persistence **trên host** sau khi QEMU tắt).
#
# Dùng:
#   bash v2/test/boot/nvme.sh                 # nhánh (a) probe
#   bash v2/test/boot/nvme.sh --fs            # nhánh (b) fssrv trên NVMe
#   bash v2/test/boot/nvme.sh --no-build      # dùng ảnh/ELF đã build
#   KT423G_NVME_IMAGE=<ảnh> KT423G_LOGDIR=/tmp/kt423g bash v2/test/boot/nvme.sh
set -u

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# shellcheck source=../../bin/lib/os-root.sh
. "$HERE/../../bin/lib/os-root.sh"
os_root_init "$HERE"
V2_ROOT="$OS_SRC"
REPO="$(cd "$V2_ROOT/.." && pwd)"
TARGET="riscv64gc-unknown-none-elf"
BUILD=1
IMAGE="${KT423G_NVME_IMAGE:-}"
LOGDIR="${KT423G_LOGDIR:-/tmp/vifast-kt423g-nvme-$(date +%Y%m%d-%H%M%S)-$$}"
CHECKS=0
FAILS=0
SMP=1
MODE=probe
READY_DS=250  # 25 s tới `shell>`
TIMEOUT_DS=600
QEMU=""
SBI=""
FSUTIL=""

die() {
    echo "nvme: $*" >&2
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
    --fs) MODE=fs; shift ;;
    --probe) MODE=probe; shift ;;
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
        sed -n '2,33p' "$0"
        exit 0
        ;;
    *) die "tham số lạ: $1" ;;
    esac
done

export PATH="$HOME/.cargo/bin:/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin:$PATH"
mkdir -p "$LOGDIR" || die "không tạo được $LOGDIR"

# ---------------------------------------------------------------- 0) công cụ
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

# Ảnh **sản phẩm** (`product-all`): có shell + `fs_qemu` (FS U-mode) + `run`/`exec` + probe PCI.
# Runner tự build đúng bộ feature (bài học `KT-422c`: ảnh `ktest` còn sót trong `kernel/target`
# làm boot không tới `shell>`).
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
    FSUTIL="${KT423G_FSUTIL:-${CARGO_TARGET_DIR:-$REPO/target}/release/vifast-fsutil}"
    if [ -x "$FSUTIL" ]; then return 0; fi
    # Workspace duy nhất của dòng OS là **`v2/Cargo.toml`** (gốc repo chỉ có workspace rỗng,
    # `KT-400`) ⇒ `-p vifast-fsutil` phải chạy từ `$V2_ROOT`, không phải `$REPO` (đo `run1`:
    # `error: package ID specification 'vifast-fsutil' did not match any packages`).
    ( cd "$V2_ROOT" && cargo build --release -p vifast-fsutil ) >"$LOGDIR/fsutil-build.log" 2>&1 ||
        die "build vifast-fsutil FAIL (xem $LOGDIR/fsutil-build.log)"
    [ -x "$FSUTIL" ] || die "không thấy $FSUTIL"
}

# Hai ELF U-mode **tách file** theo chế độ (`KT-423h` — giữ ngân sách text 16 KiB từng ảnh):
# `nvmesrv.elf` (dịch vụ khối) và `nvme-probe.elf` (bằng chứng I/O `KT-423g`). Dựng bằng
# **rustc trực tiếp** (`scripts/build-probe.sh`) — cùng bộ cờ mà 3 `build.rs` của `vifast-kbin-*`
# dùng. **Không** đụng `v2/kernel/**`.
ELF_DIR="${CARGO_TARGET_DIR:-$REPO/target}/nvmesrv-probe"
if [ "$MODE" = fs ]; then
    ELF="${KT423H_NVME_ELF:-$ELF_DIR/nvmesrv.elf}"
else
    ELF="${KT423G_NVME_ELF:-$ELF_DIR/nvme-probe.elf}"
fi
RUN_PATH="/$(basename "$ELF")"
RUN_PATH_ESC="$(printf '%s' "$RUN_PATH" | sed 's/\./\\./g')"
build_elf() {
    if [ "$BUILD" = 0 ] && [ -f "$ELF" ]; then return 0; fi
    bash "$V2_ROOT/user/nvmesrv/scripts/build-probe.sh" >"$LOGDIR/elf-build.log" 2>&1 ||
        die "build nvmesrv ELF FAIL (xem $LOGDIR/elf-build.log)"
    [ -f "$ELF" ] || die "không thấy $ELF sau build"
    [ -f "$ELF_DIR/nvme-probe.elf" ] || die "thiếu $ELF_DIR/nvme-probe.elf"
}

# Seed ELF lên **đĩa FS** rồi đọc lại so byte (không tin bước ghi). Seed **cả hai** ELF để nhánh
# nào cũng `run` được từ đĩa (0 `include_bytes!`).
seed_disk() { # <đĩa> <elf> <path>
    dd if=/dev/zero of="$1" bs=1024 count=4096 >/dev/null 2>&1 || return 1
    "$FSUTIL" mkfs "$1" >/dev/null || return 1
    "$FSUTIL" put-file "$1" "/nvmesrv.elf" "$ELF_DIR/nvmesrv.elf" || return 1
    "$FSUTIL" put-file "$1" "/nvme-probe.elf" "$ELF_DIR/nvme-probe.elf" || return 1
    "$FSUTIL" get "$1" "$3" >"$LOGDIR/seed-$(basename "$3").out" || return 1
    cmp -s "$LOGDIR/seed-$(basename "$3").out" "$2"
}

# **Nhánh (b)** — seed ổ NVMe bằng đúng `vifast-fsutil` (mkfs + put-file) và kiểm trên host rằng
# tệp đọc lại **từ ảnh** khớp từng byte trước khi QEMU boot.
seed_nvme() {
    dd if=/dev/zero of="$NVMEDISK" bs=1024 count=16384 >/dev/null 2>&1 || return 1
    "$FSUTIL" mkfs "$NVMEDISK" >/dev/null || return 1
    printf 'vifast-nvme-ok\n' >"$LOGDIR/nvme.txt"
    "$FSUTIL" put-file "$NVMEDISK" "/nvme.txt" "$LOGDIR/nvme.txt" || return 1
    "$FSUTIL" get "$NVMEDISK" "/nvme.txt" >"$LOGDIR/seed-nvme.out" || return 1
    cmp -s "$LOGDIR/seed-nvme.out" "$LOGDIR/nvme.txt"
}

# ---------------------------------------------------------------- 1) dựng đầu vào
find_qemu
if [ -z "$IMAGE" ]; then
    IMG_DIR="${CARGO_TARGET_DIR:-$V2_ROOT/kernel/target}/$TARGET/release"
    IMAGE="$IMG_DIR/vifast-kbin-riscv64"
fi
build_image
build_fsutil
build_elf
ELF_BYTES="$(wc -c <"$ELF" | tr -d ' ')"
DISK="$LOGDIR/fs.img"
NVMEDISK="$LOGDIR/nvme.img"
seed_disk "$DISK" "$ELF" "$RUN_PATH" || die "seed đĩa FS ($RUN_PATH) bằng vifast-fsutil FAIL"
if [ "$MODE" = fs ]; then
    seed_nvme || die "seed ổ NVMe (mkfs + put-file /nvme.txt) FAIL"
    echo "# nvme: mode=fs elf=$RUN_PATH bytes=$ELF_BYTES"
else
    dd if=/dev/zero of="$NVMEDISK" bs=1024 count=16384 >/dev/null 2>&1 || die "không tạo được ổ NVMe 16 MiB"
    echo "# nvme: mode=probe elf=$RUN_PATH bytes=$ELF_BYTES"
fi

# ---------------------------------------------------------------- 2) boot + kịch bản serial
LOG="$LOGDIR/boot.log"
FIFO="$LOGDIR/fifo.$$"
rm -f "$FIFO"
mkfifo "$FIFO" || die "không tạo được FIFO"
ARGS=(-machine virt,aia=none,aclint=on -bios "$SBI" -kernel "$IMAGE" -nographic
    -cpu rv64 -m 128M -smp "$SMP" -no-reboot
    # Đĩa FS (driver `virtio-blk` U-mode trong `fs_qemu`) — nguồn của `nvmesrv.elf`.
    -drive "file=$DISK,if=none,id=d0,format=raw" -device virtio-blk-pci,drive=d0
    # NIC: `product-all` dùng lại `Untyped` 8 MiB của netsrv cho `fs_qemu`; **`KT-439`** —
    # không NIC thì arena FS chia sẻ với probe PCI qua cnode trung gian (vẫn 6/6 khe `Untyped`),
    # nên ca này **có** NIC chỉ để giữ nguyên đường `netsrv` đã đo của `KT-421c`.
    -netdev user,id=n0 -device virtio-net-pci,netdev=n0
    # **`-device nvme`** — thiết bị **thật** của `KT-423g` (PCI class 01:08:02, BAR0 firmware-less).
    -drive "file=$NVMEDISK,if=none,id=nv0,format=raw" -device nvme,serial=vifast0,drive=nv0)
: >"$LOG"
(exec "$QEMU" "${ARGS[@]}" <"$FIFO" >"$LOG" 2>&1) &
QPID=$!
exec 9<>"$FIFO"
waited=0
while [ "$waited" -lt "$READY_DS" ] && ! has "$LOG" '^shell>$'; do
    kill -0 "$QPID" 2>/dev/null || break
    sleep 0.1
    waited=$((waited + 1))
done
RC=0
if ! has "$LOG" '^shell>$'; then
    bad "boot: lên được prompt shell> (U-mode)"
    RC=1
else
    good "boot: lên được prompt shell> (U-mode)"
    # `run /nvmesrv.elf`: shell đọc tệp từ FS U-mode rồi chuyển từng khối cho kernel (`exec(path)`).
    printf 'run %s\n' "$RUN_PATH" >&9
    if [ "$MODE" = fs ]; then
        WANT='^# nvme: blk read/write ok=1 reads=[0-9]+ writes=[0-9]+ flushes=[0-9]+$'
    else
        WANT='^# nvme: verify lba=0 bytes=4096 match=1 at=-1 ok=1$'
    fi
    n=0
    while [ "$n" -lt 4000 ]; do
        has "$LOG" "$WANT" && break
        kill -0 "$QPID" 2>/dev/null || break
        sleep 0.05
        n=$((n + 1))
    done
fi
printf 'exit\n' >&9
waited=0
while [ "$waited" -lt "$TIMEOUT_DS" ]; do
    kill -0 "$QPID" 2>/dev/null || break
    sleep 0.1
    waited=$((waited + 1))
done
kill "$QPID" 2>/dev/null || true
wait "$QPID" 2>/dev/null || true
exec 9>&-
rm -f "$FIFO"

# ---------------------------------------------------------------- 3) TAP
check "boot: FS U-mode mount ok (# fs: mount ok)" "$LOG" '^# fs: mount ok '
check "boot: đĩa FS là virtio-blk U-mode (# blk: bdf=…)" "$LOG" '^# blk: bdf=0:[0-9]+\.[0-9] '
check "QEMU -device nvme: PCI class 01:08:02 có trên bus (probe có cap thấy)" \
    "$LOG" '^# pci: found=1 .*class=0x10802 '
check "QEMU -device nvme: BAR0 firmware-less = 0x0 (driver phải tự gán)" \
    "$LOG" '^# pci: found=1 .*bar0=0x0 '
check "exec(path): kernel nạp ${RUN_PATH} **từ đĩa FS** (bytes = $ELF_BYTES)" \
    "$LOG" "^# product exec: path=${RUN_PATH_ESC} src=fs bytes=${ELF_BYTES} "
check "exec(path) nguyên tử: check=1 (frames/objects/caps đều khớp)" \
    "$LOG" "^# product exec: path=${RUN_PATH_ESC} .*check=1$"
check "ca âm D2-275 Q5 #2: Attach/MapIo ⇒ NotSupported 18" \
    "$LOG" '^# nvme: attach err=18 map_io err=18 not_supported=18$'
check_absent "boot: không PANIC" "$LOG" '^PANIC'
check_absent "boot: không có fault u-mode (# product fault)" "$LOG" '^# product fault'
if [ "$MODE" = probe ]; then
    # -----------------------------------------------------------------------------------------
    # **Nhánh (a)** — `nvme-probe.elf` trên đĩa NVMe **chưa format**: bằng chứng I/O thật
    # `KT-423g` (init → write → flush → read → verify) + kiểm **độc lập trên host** 4096 B đầu.
    # -----------------------------------------------------------------------------------------
    check "ca âm D2-274 §2: CSpace app thường KHÔNG có cap PCI (shell_slots_empty=4)" \
        "$LOG" '^# product pci: .*shell_slots_empty=4 shell_fail_closed=1$'
    check "rig kernel (D2-278) cấp đủ 5 cap hạ tầng cho ảnh exec(path): missing=0" \
        "$LOG" '^# nvme: caps self_vspace=(0|18) ram_untyped=(0|18) irq_ctrl=(0|18) pci_ecam=0 pci_mmio=0 missing=0$'
    check "driver tự gán BAR0 (firmware-less): mask=0xffffc000 assign=1" \
        "$LOG" '^# nvme: bar bdf=0x[0-9a-f]+ pa=0x[0-9a-f]+ off=0x10000 mask=0xffffc000 base=0x[0-9a-f]+10000 assign=1 '
    check "đọc thanh ghi THẬT của controller NVMe qua U-mode MMIO (CAP/VS = 0x10400)" \
        "$LOG" '^# nvme: found=1 bdf=0x[0-9a-f]+ vendor=0x1b36 device=0x0010 class=0x010802 bar0=0x0 cap=0x4008200f0107ff vs=0x10400 ecam=0x[0-9a-f]+ map=ok$'
    check "driver khởi tạo **thật** controller: init ok ver=1.x nsid=1 nsze=32768 lba=512 ioq=1" \
        "$LOG" '^# nvme: init ok ver=1\.[0-9]+ nsid=1 nsze=32768 lba=512 ioq=1 mdts=[0-9]+ page=4096 dma_pa=0x83400000$'
    check "I/O thật: write ok=1 (8 block × 512 B = 4096 B qua PRP1)" \
        "$LOG" '^# nvme: write lba=0 blocks=8 bytes=4096 digest=0x[0-9a-f]{16} ok=1$'
    check "I/O thật: flush ok=1 (VWC = 1)" "$LOG" '^# nvme: flush ok=1$'
    check "I/O thật: read ok=1 (đọc lại 4096 B qua PRP1)" \
        "$LOG" '^# nvme: read lba=0 blocks=8 bytes=4096 sha=0x[0-9a-f]{16} ok=1$'
    check "I/O thật: verify khớp **từng byte** (match=1 at=-1 ok=1)" \
        "$LOG" '^# nvme: verify lba=0 bytes=4096 match=1 at=-1 ok=1$'
    WRITE_DIGEST="$(sed -n 's/^# nvme: write lba=0 blocks=8 bytes=4096 digest=0x\([0-9a-f]\{16\}\) ok=1$/\1/p' "$LOG" | head -n 1)"
    READ_SHA="$(sed -n 's/^# nvme: read lba=0 blocks=8 bytes=4096 sha=0x\([0-9a-f]\{16\}\) ok=1$/\1/p' "$LOG" | head -n 1)"
    if [ -n "$WRITE_DIGEST" ] && [ "$WRITE_DIGEST" = "$READ_SHA" ]; then
        good "digest(mẫu đã ghi) == sha(dữ liệu đọc về) = 0x$WRITE_DIGEST"
    else
        bad "digest(mẫu ghi)=${WRITE_DIGEST:-?} ≠ sha(đọc về)=${READ_SHA:-?}"
    fi
    if command -v python3 >/dev/null 2>&1; then
        HOST_CHECK="$(python3 - "$NVMEDISK" "$WRITE_DIGEST" <<'PYHOST'
import sys

path, want = sys.argv[1], sys.argv[2]
first = open(path, "rb").read()[:4096]
ok = all(byte == ((i * 31 + 7) & 0xFF) for i, byte in enumerate(first))
hash = 0xCBF29CE484222325
for byte in first:
    hash ^= byte
    hash = (hash * 0x100000001B3) & 0xFFFFFFFFFFFFFFFF
print("1" if ok and ("%016x" % hash) == want else "0 0x%016x" % hash)
PYHOST
)"
        if [ "$HOST_CHECK" = "1" ]; then
            good "host: 4096 B đầu ổ NVMe khớp **từng byte** mẫu + FNV-1a = 0x$WRITE_DIGEST"
        else
            bad "host: ổ NVMe không khớp mẫu (fnv1a=${HOST_CHECK:-?})"
        fi
    else
        CHECKS=$((CHECKS + 1))
        echo "ok $CHECKS - host: kiểm ổ NVMe # SKIP (thiếu python3)"
    fi
else
    # -----------------------------------------------------------------------------------------
    # **Nhánh (b)** — `fssrv` trên đĩa **NVMe** qua `blk.vidl` của `nvmesrv`:
    # ns.register → fssrv tra bảng ra endpoint → mount volume NVMe → đọc tệp seed → ghi + fsync.
    # -----------------------------------------------------------------------------------------
    check "ns.vidl: nvmesrv đăng ký tên blk (kèm cap Endpoint) ok=1" \
        "$LOG" '^# nvme: ns register name=blk ep=46 ok=1$'
    check "namesrv (fssrv): tra bảng ra endpoint blk trước khi mount" \
        "$LOG" '^# fs: ns lookup name=blk ep=[0-9]+ ok=1$'
    # -----------------------------------------------------------------------------------------
    # **`KT-425`** (`D2-280`) — `namesrv` là **tiến trình U-mode độc lập** (ô 5): chứng minh nó
    # lên thật (`# product ns: … namesrv=1`), phục vụ `ns.vidl`, và **bốn ca âm có tên** (bảng
    # nháp lúc khởi động — không đụng bảng thật).
    # -----------------------------------------------------------------------------------------
    # **`KT-436b`** — `NS_EP`+`Reply` dựng **lúc dựng rig ảnh** (`proc_namesrv::rig`) và ELF
    # namesrv nạp **sớm** (trước `netsrv`) trên ảnh có NIC ⇒ `early=1` (đường không NIC giữ
    # `early=0`, nạp trễ sau `exec`). Cùng dòng evidence, khác cờ.
    check "KT-425/KT-436b: namesrv là tiến trình U-mode độc lập (rig + nạp sớm trước netsrv)" \
        "$LOG" '^# product ns: u-mode rig ep=28 tcb=[0-9]+ mappings=[0-9]+ namesrv=1 early=1$'
    check "KT-425: namesrv lên + bố cục cap (ep=28, reply=29, window 13..16, cap_base=48)" \
        "$LOG" '^# ns: up ep=28 reply=29 window=13,14,15,16 cap_base=48 entries=8$'
    check "KT-425 ca âm: tra tên chưa đăng ký ⇒ SlotEmpty(8) có tên" \
        "$LOG" '^# ns: neg lookup name=absent err=SlotEmpty\(8\) got=8 failclosed=1$'
    check "KT-425 ca âm: đăng ký trùng ⇒ SlotOccupied(7) có tên" \
        "$LOG" '^# ns: neg register name=dup err=SlotOccupied\(7\) got=7 first=0 failclosed=1$'
    check "KT-425 ca âm: tên sai ⇒ InvalidArgument(5) có tên" \
        "$LOG" '^# ns: neg register name=BAD! err=InvalidArgument\(5\) got=5 failclosed=1$'
    check "KT-425 ca âm: bảng đầy ⇒ Busy(14) có tên" \
        "$LOG" '^# ns: neg register name=k8 err=Busy\(14\) got=14 entries=8 failclosed=1$'
    check "KT-425: fssrv tra blk **trước** khi có ai đăng ký ⇒ namesrv trả SlotEmpty có tên" \
        "$LOG" '^# fs: ns lookup name=blk err=SlotEmpty failclosed=1$'
    # **`KT-436b`** — rig `proc_netsrv` **cấp** `NS_EP` (ô 28) và `namesrv` nạp **trước** netsrv
    # ⇒ `ns.register(name="net")` đi qua `Call` thật và trả **cap thật** (`ok=1 cap=ok`).
    # Hai dòng độc lập: (a) namesrv ghi nhận tên + giữ cap (`ep=48` = `CAP_BASE` của bảng),
    # (b) netsrv nhận `u32 status = 0` của `register`.
    check "KT-436b: namesrv nhận register(net) + giữ cap Endpoint (ep=48 = cap_base)" \
        "$LOG" '^# ns: register name=net ep=48 ok=1 cap=ok$'
    check "KT-436b: netsrv gọi ns.register(net) — có NS_EP ô 28 ⇒ ok=1 cap=ok" \
        "$LOG" '^# ns: register name=net ep=9 ok=1 cap=ok$'
    check "KT-436b: netsrv rút tên khi thoát — namesrv xoá cap đã giữ (CNode.Delete)" \
        "$LOG" '^# ns: unregister name=net ok=1$'
    check_absent "KT-436 ca âm: gpu/input/rng không chạy trong ảnh product-all ⇒ không có dòng ns.register" \
        "$LOG" '^# ns: register name=(gpu|input|rng)'
    check "fssrv mount ok trên đĩa **NVMe** (# fs: mount ok medium=nvme)" \
        "$LOG" '^# fs: mount ok medium=nvme sectors=8192 formatted=1 used=[0-9]+ total=[0-9]+$'
    check "fssrv đọc tệp runner seed từ NVMe khớp **từng byte**" \
        "$LOG" '^# fs: nvme read path=/nvme\.txt bytes=15 match=1$'
    check "fssrv ghi tệp mới trên NVMe + barrier (fsync) ok" \
        "$LOG" '^# fs: nvme write path=/nvme-out\.txt bytes=18 flush=1$'
    check "blk.vidl: nvmesrv phục vụ **cả** đọc lẫn ghi cho fssrv (ok=1)" \
        "$LOG" '^# nvme: blk read/write ok=1 reads=[1-9][0-9]* writes=[1-9][0-9]*$'
    check "nvmesrv in tổng kết + Exit sau BLK_DONE" \
        "$LOG" '^# nvme: blk read/write ok=1 reads=[1-9][0-9]* writes=[1-9][0-9]* flushes=[0-9]+$'
    check_absent "fssrv không lỗi kết nối/đọc-ghi trên blk.vidl" \
        "$LOG" '^# fs: nvme (connect err|write err|shared_map|unformatted|err=)'
    # **Persistence trên host** — đọc lại **chính ảnh** `nvme.img` sau QEMU: tệp do `fssrv` ghi
    # phải có thật (không phải "ghi vào RAM của driver").
    printf 'vifast nvme write\n' >"$LOGDIR/expect-out.txt"
    if "$FSUTIL" get "$NVMEDISK" "/nvme-out.txt" >"$LOGDIR/nvme-out.out" 2>"$LOGDIR/nvme-out.err" &&
        cmp -s "$LOGDIR/nvme-out.out" "$LOGDIR/expect-out.txt"; then
        good "host: /nvme-out.txt trên ảnh NVMe bền **sau khi tắt máy** (18 B khớp)"
    else
        bad "host: /nvme-out.txt không bền/không khớp ($(head -n 1 "$LOGDIR/nvme-out.err" 2>/dev/null))"
    fi
    if "$FSUTIL" get "$NVMEDISK" "/nvme.txt" >"$LOGDIR/nvme-in.out" 2>/dev/null &&
        cmp -s "$LOGDIR/nvme-in.out" "$LOGDIR/nvme.txt"; then
        good "host: tệp seed /nvme.txt vẫn nguyên trên ảnh NVMe (0 hỏng FS)"
    else
        bad "host: tệp seed /nvme.txt hỏng/không đọc lại được"
    fi
fi
# Không đạt: in **trạng thái chặn có tên** (số đo) để chẩn đoán — không giả vờ DONE.
if has "$LOG" '^# nvme: init fail'; then
    grep -a -m1 -E '^# nvme: init fail' "$LOG" >&2 || true
    grep -a -E '^# nvme: diag' "$LOG" >&2 || true
fi

echo "# nvme: log=$(basename "$LOG") elf=${ELF_BYTES}B checks=$CHECKS fails=$FAILS"
if [ "$FAILS" -ne 0 ] || [ "$RC" -ne 0 ]; then
    echo "# nvme: ĐỎ — xem $LOG" >&2
    exit 1
fi
exit 0
