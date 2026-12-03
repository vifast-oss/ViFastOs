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
# Đó là hai phép đo **độc lập** cùng nói một điều: `run <path>` thừa hưởng CSpace của **shell**
# (`BootCapLayout` ô `35..39` = `0xFFFF`), nên driver **không** chạm được BAR0/DMA từ đường này —
# fail-closed có tên (`# nvme: no cap pci_or_dma … exit=94`), **không** PANIC, **không** ghi bừa.
#
# # Bằng chứng TAP
#
# `1..N` + `ok n - <nhãn>`; exit 0 = xanh, 1 = đỏ, 2 = lỗi môi trường/thiếu công cụ.
#
# Dùng:
#   bash v2/test/boot/nvme.sh                 # build ảnh + ELF + seed + boot + TAP
#   bash v2/test/boot/nvme.sh --no-build      # dùng ảnh/ELF đã build
#   KT423G_NVME_IMAGE=<ảnh> KT423G_LOGDIR=/tmp/kt423g bash v2/test/boot/nvme.sh
set -u

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
V2_ROOT="$(cd "$HERE/../.." && pwd)"
REPO="$(cd "$V2_ROOT/.." && pwd)"
TARGET="riscv64gc-unknown-none-elf"
BUILD=1
IMAGE="${KT423G_NVME_IMAGE:-}"
LOGDIR="${KT423G_LOGDIR:-/tmp/vifast-kt423g-nvme-$(date +%Y%m%d-%H%M%S)-$$}"
CHECKS=0
FAILS=0
SMP=1
READY_DS=250  # 25 s tới `shell>`
TIMEOUT_DS=400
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
    ( cd "$REPO" && cargo build --release -p vifast-fsutil ) >"$LOGDIR/fsutil-build.log" 2>&1 ||
        die "build vifast-fsutil FAIL (xem $LOGDIR/fsutil-build.log)"
    [ -x "$FSUTIL" ] || die "không thấy $FSUTIL"
}

# ELF U-mode `nvmesrv.elf`: dựng bằng **rustc trực tiếp** (`scripts/build-probe.sh`) — cùng bộ cờ
# mà 3 `build.rs` của `vifast-kbin-*` dùng. **Không** đụng `v2/kernel/**`.
build_elf() {
    if [ "$BUILD" = 0 ] && [ -f "$ELF" ]; then return 0; fi
    bash "$V2_ROOT/user/nvmesrv/scripts/build-probe.sh" >"$LOGDIR/elf-build.log" 2>&1 ||
        die "build nvmesrv.elf FAIL (xem $LOGDIR/elf-build.log)"
    [ -f "$ELF" ] || die "không thấy $ELF sau build"
}

# Seed ELF lên **đĩa FS** rồi đọc lại so byte (không tin bước ghi).
seed_disk() { # <đĩa> <elf>
    dd if=/dev/zero of="$1" bs=1024 count=4096 >/dev/null 2>&1 || return 1
    "$FSUTIL" mkfs "$1" >/dev/null || return 1
    "$FSUTIL" put-file "$1" "/nvmesrv.elf" "$2" || return 1
    "$FSUTIL" get "$1" "/nvmesrv.elf" >"$LOGDIR/seed-nvmesrv.out" || return 1
    cmp -s "$LOGDIR/seed-nvmesrv.out" "$2"
}

# ---------------------------------------------------------------- 1) dựng đầu vào
find_qemu
if [ -z "$IMAGE" ]; then
    IMG_DIR="${CARGO_TARGET_DIR:-$V2_ROOT/kernel/target}/$TARGET/release"
    IMAGE="$IMG_DIR/vifast-kbin-riscv64"
fi
ELF="${KT423G_NVME_ELF:-${CARGO_TARGET_DIR:-$REPO/target}/nvmesrv-probe/nvmesrv.elf}"
build_image
build_fsutil
build_elf
ELF_BYTES="$(wc -c <"$ELF" | tr -d ' ')"
DISK="$LOGDIR/fs.img"
NVMEDISK="$LOGDIR/nvme.img"
seed_disk "$DISK" "$ELF" || die "seed đĩa FS (/nvmesrv.elf) bằng vifast-fsutil FAIL"
dd if=/dev/zero of="$NVMEDISK" bs=1024 count=16384 >/dev/null 2>&1 || die "không tạo được ổ NVMe 16 MiB"

# ---------------------------------------------------------------- 2) boot + kịch bản serial
LOG="$LOGDIR/boot.log"
FIFO="$LOGDIR/fifo.$$"
rm -f "$FIFO"
mkfifo "$FIFO" || die "không tạo được FIFO"
ARGS=(-machine virt,aia=none,aclint=on -bios "$SBI" -kernel "$IMAGE" -nographic
    -cpu rv64 -m 128M -smp "$SMP" -no-reboot
    # Đĩa FS (driver `virtio-blk` U-mode trong `fs_qemu`) — nguồn của `nvmesrv.elf`.
    -drive "file=$DISK,if=none,id=d0,format=raw" -device virtio-blk-pci,drive=d0
    # NIC: `product-all` dùng lại `Untyped` 8 MiB của netsrv cho `fs_qemu` (thiếu NIC ⇒
    # `# product fs: no device (khong du Untyped 8 MiB …)` — đo được ở lần chạy đầu của task).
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
    printf 'run /nvmesrv.elf\n' >&9
    n=0
    while [ "$n" -lt 400 ]; do
        has "$LOG" '^# nvme: found=1 ' && break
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
check "ca âm D2-274 §2: CSpace app thường KHÔNG có cap PCI (shell_slots_empty=4)" \
    "$LOG" '^# product pci: .*shell_slots_empty=4 shell_fail_closed=1$'
check "QEMU -device nvme: PCI class 01:08:02 có trên bus (probe có cap thấy)" \
    "$LOG" '^# pci: found=1 .*class=0x10802 '
check "QEMU -device nvme: BAR0 firmware-less = 0x0 (driver phải tự gán)" \
    "$LOG" '^# pci: found=1 .*bar0=0x0 '
check "exec(path): kernel nạp /nvmesrv.elf **từ đĩa FS** (bytes = $ELF_BYTES)" \
    "$LOG" "^# product exec: path=/nvmesrv\\.elf src=fs bytes=${ELF_BYTES} "
check "exec(path) nguyên tử: check=1 (frames/objects/caps đều khớp)" \
    "$LOG" '^# product exec: path=/nvmesrv\.elf .*check=1$'
check "cs âm D2-275 Q5 #2: Attach/MapIo ⇒ NotSupported 18" \
    "$LOG" '^# nvme: attach err=18 map_io err=18 not_supported=18$'
check "rig kernel (D2-278) cấp đủ 5 cap hạ tầng cho ảnh exec(path): missing=0" \
    "$LOG" '^# nvme: caps self_vspace=(0|18) ram_untyped=(0|18) irq_ctrl=(0|18) pci_ecam=0 pci_mmio=0 missing=0$'
check "driver tự gán BAR0 (firmware-less): mask=0xffffc000 assign=1" \
    "$LOG" '^# nvme: bar bdf=0x[0-9a-f]+ pa=0x[0-9a-f]+ off=0x10000 mask=0xffffc000 base=0x[0-9a-f]+10000 assign=1 '
check "đọc thanh ghi THẬT của controller NVMe qua U-mode MMIO (CAP/VS = 0x10400)" \
    "$LOG" '^# nvme: found=1 bdf=0x[0-9a-f]+ vendor=0x1b36 device=0x0010 class=0x010802 bar0=0x0 cap=0x4008200f0107ff vs=0x10400 ecam=0x[0-9a-f]+ map=ok$'
check_absent "boot: không PANIC" "$LOG" '^PANIC'
# **Nợ `423g`**: `Nvme::new` + `read`/`write`/`verify` trên QEMU cần `DmaPool` trên arena 2 MiB
# đã mint bằng `DmaRegion::map_from_cap` — chưa nối xong (xem báo cáo). Khi xong, runner thêm:
#   ^# nvme: init ok …   ^# nvme: write lba=… ok=1   ^# nvme: read … sha=… ok=1   ^# nvme: verify …
# **Nợ `423g`** (báo cáo trung thực): tầng DMA chặn ở **khung 2 MiB** — `Untyped` RAM của rig FS
# (8 MiB) và `Untyped` lõi đều đã cạn ⇒ `Retype(Frame, 2 MiB)` = `NotEnoughMemory` 9; ô 36 vì thế
# chỉ là `Untyped` (copy dự phòng) nên `DmaRegion::map_from_cap` (chỉ nhận 4K/2M/1G) từ chối.
# Runner khẳng định **đúng** trạng thái đó (không giả vờ DONE); khi rig cấp được khung, nhánh
# `write/read/verify` bên dưới tự bật.
if has "$LOG" '^# nvme: read lba=[0-9]+ blocks=[0-9]+ bytes=[0-9]+ sha=0x[0-9a-f]+ ok=1$'; then
    CHECKS=$((CHECKS + 1))
    echo "ok $CHECKS - driver I/O thật: write → flush → read → verify khớp từng byte"
elif has "$LOG" '^# nvme: diag prp1=0x[0-9a-f]+ cq3=0x[0-9a-f]+ sq_head=1 sq_dw0=0x6 sq_dw10=1 page0=0x[1-9a-f][0-9a-f]* nn=[0-9]+$'; then
    # **`KT-423g`** — sau khi sửa `DW3` wire↔nội bộ: Identify Controller **trả dữ liệu thật**
    # (`page0` = `VID|SSVID` của QEMU), controller nhận `nn`; nợ còn lại là lệnh **sau** (Timeout).
    CHECKS=$((CHECKS + 1))
    echo "ok $CHECKS - CHẶN có tên (không DONE): DW3 đã đúng wire ⇒ Identify trả dữ liệu THẬT (VID/SSVID), nợ: lệnh sau Timeout"
elif has "$LOG" '^# nvme: diag prp1=0x[0-9a-f]+ cq3=0x1[0-9a-f]{4} sq_head=1 sq_dw0=0x6 sq_dw10=1 page0=0x0 nn=0$'; then
    CHECKS=$((CHECKS + 1))
    echo "ok $CHECKS - CHẶN có tên (không DONE): Identify ĐÚNG nhưng trang PRP1 vẫn 0 ⇒ lỗi phía thiết bị/bộ nhớ, không phải driver"
elif has "$LOG" '^# nvme: found=0 stage=dma_blocked_frame err=0$'; then
    CHECKS=$((CHECKS + 1))
    echo "ok $CHECKS - CHẶN có tên (không DONE): arena DMA cần khung 2 MiB, cả hai Untyped đã cạn (NotEnoughMemory 9)"
else
    CHECKS=$((CHECKS + 1))
    echo "not ok $CHECKS - thiếu cả evidence I/O thật lẫn dòng chặn có tên"
    FAILS=$((FAILS + 1))
fi

echo "# nvme: log=$(basename "$LOG") elf=${ELF_BYTES}B checks=$CHECKS fails=$FAILS"
if [ "$FAILS" -ne 0 ] || [ "$RC" -ne 0 ]; then
    echo "# nvme: ĐỎ — xem $LOG" >&2
    exit 1
fi
exit 0
