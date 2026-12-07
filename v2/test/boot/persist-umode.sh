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
# # Ba chế độ (chuyển từ `persist.sh` cũ — **không bỏ phép kiểm** khi xoá đường cũ, `D2-269`)
#
#   (mặc định)       đường chính: 2 boot QEMU thật + kiểm host, 9 TAP. Không đổi so với bản
#                    `KT-422c` đã xanh (`checks=9 fails=0`).
#   `--red-selftest` **0 QEMU, 0 build**: dựng một *bộ bằng chứng tốt* (log boot A, `get`/`fsck`
#                    host, log boot B, transcript TAP) trong `$TMPDIR` rồi **đột biến** từng phần;
#                    validator `verify_evidence`/`verify_tap` phải **từ chối** mọi đột biến và
#                    **chấp nhận** bản tốt. Chứng minh bộ kiểm **không rỗng** (D2-269: xoá runner
#                    cũ không được xoá "răng").
#   `--crash`        **QEMU thật + cắt điện giữa lúc ghi**: boot A gửi `write /crash.txt …`, runner
#                    theo dõi **journal commit record** trên ảnh đĩa (LBA 29, magic `VC01`) và
#                    `SIGKILL` **cả process group QEMU** ngay khi commit vừa xuất hiện — tức là
#                    đang ở giữa `write`/`sync`, trước khi shell kịp in dòng hoàn tất. Boot B trên
#                    **cùng đĩa** phải: `# fs: mount ok` (replay journal) + `# shell: fsck ok` +
#                    không PANIC; host `vifast-fsutil fsck` trên **bản sao** ảnh sau cắt và trên ảnh
#                    gốc sau boot B đều sạch; `/crash.txt` (nếu có) là **tiền tố** payload — không
#                    byte rác. Không xoá tay gì, không "giả lập" cắt điện.
#
# Bằng chứng TAP: `1..N` + `ok n - <nhãn>`; exit 0 = xanh, 1 = đỏ, 2 = lỗi môi trường/thiếu công
# cụ (fail-closed: không chứng minh được thì **không** trả 0).
#
# Dùng:
#   bash v2/test/boot/persist-umode.sh
#   bash v2/test/boot/persist-umode.sh --red-selftest   # tự kiểm validator (không QEMU/build)
#   bash v2/test/boot/persist-umode.sh --crash          # cắt điện giữa lúc ghi + phục hồi
#   KT422C_PERSIST_LOGDIR=/tmp/kt422c-persist bash v2/test/boot/persist-umode.sh
#   KT422C_CRASH_LOG=/tmp/persist-port/crash.log bash v2/test/boot/persist-umode.sh --crash
set -u

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# shellcheck source=../../bin/lib/os-root.sh
. "$HERE/../../bin/lib/os-root.sh"
os_root_init "$HERE"
V2_ROOT="$OS_SRC"
# shellcheck source=/dev/null
. "$HERE/lib/env.sh"
# **`KT-408f` (G1)** — bộ kiểm log thuần dùng chung (đường chạy thật **và** `--red-selftest`):
# `pv_need`/`pv_absent`/`pv_count_eq`/`pv_item` + bộ đếm `PV_*`. Cùng khuôn `product-riscv64.sh`.
# shellcheck source=/dev/null
. "$HERE/lib/log-check.sh"

TARGET="riscv64gc-unknown-none-elf"
# **`KT-407`** — tôn trọng `CARGO_TARGET_DIR` (cùng quy ước cargo): khi cổng chạy trong slot
# riêng, ảnh/fsutil nằm dưới `$CARGO_TARGET_DIR`; không đặt thì giữ đường mặc định cũ.
FSUTIL_BIN="${KT422C_FSUTIL:-${CARGO_TARGET_DIR:-$V2_ROOT/target}/release/vifast-fsutil}"
IMAGE="${KT422C_PERSIST_IMAGE:-${CARGO_TARGET_DIR:-$V2_ROOT/kernel/target}/$TARGET/release/vifast-kbin-riscv64}"
LOGDIR="$(v2_env_logdir kt422c-persist KT422C_PERSIST_LOGDIR nopid)"
SMP=1
READY_DS=200   # 20 s tới `shell>`
TIMEOUT_DS=400 # 40 s/boot
# Điểm cắt điện: journal header ở LBA 12 (`JOURNAL_START`), commit record ở LBA 29
# (`JOURNAL_COMMIT_LBA`) — hằng của `vifast-fs` v4 (`v2/lib/vifast-fs/src/consts.rs`).
CRASH_HDR_LBA=12
CRASH_COMMIT_LBA=29
# Payload 40 B cho ca cắt điện: đủ nhiều block để `write` có nhiều giao dịch journal, vừa
# `MAX_LINE=64` của shell sản phẩm (`write /crash.txt ` = 16 B ⇒ payload ≤ 48 B).
CRASH_PAYLOAD="0123456789abcdefghijklmnopqrstuvwxyzABCD"
CRASH_READY_DS=200
CRASH_TIMEOUT_DS=400
CHECKS=0
FAILS=0
TAP_LOG=""
QEMU=""
SBI=""

die() { echo "persist-umode: $*" >&2; exit 2; }
good() {
    CHECKS=$((CHECKS + 1))
    echo "ok $CHECKS - $1"
    [ -z "$TAP_LOG" ] || printf 'ok %d - %s\n' "$CHECKS" "$1" >>"$TAP_LOG"
}
bad() {
    CHECKS=$((CHECKS + 1))
    FAILS=$((FAILS + 1))
    echo "not ok $CHECKS - $1"
    [ -z "$TAP_LOG" ] || printf 'not ok %d - %s\n' "$CHECKS" "$1" >>"$TAP_LOG"
}
has() { LC_ALL=C grep -a -q -E "$2" "$1" 2>/dev/null; }

usage() {
    # In **khối chú thích đầu tệp** (đến dòng mã đầu tiên) — không phụ thuộc số dòng.
    awk 'NR == 1 { next } /^#/ { sub(/^# ?/, ""); print; next } { exit }' "${BASH_SOURCE[0]}"
}

# --- công cụ chung ---------------------------------------------------------------------------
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

# **`KT-422c`** — ảnh phải là `product-all` (có `fs_qemu` U-mode + `# shell:`), không phải ảnh
# `ktest` mà các làn khác vừa build vào cùng target. Runner **tự build** đúng bộ feature (trừ khi
# `KT422C_PERSIST_IMAGE` chỉ định ảnh ngoài), rồi mới boot — trước đây `gate --fast` dùng ảnh
# `ktest` còn sót trong `kernel/target` nên boot A không tới `shell>` (đo được ở T2 03/12).
build_image() {
    if [ -n "${KT422C_PERSIST_IMAGE:-}" ]; then
        [ -f "$IMAGE" ] || die "không thấy ảnh KT422C_PERSIST_IMAGE=$IMAGE"
        return 0
    fi
    command -v cargo >/dev/null 2>&1 || die "không có cargo (cần build ảnh product-all)"
    ( cd "$V2_ROOT/kernel" && \
        CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$V2_ROOT/kernel/target}" \
        cargo build --release -p vifast-kbin-riscv64 --target "$TARGET" --features product-all \
    ) >"$LOGDIR/kt422c-image-build.log" 2>&1 || die "build ảnh product-all FAIL (xem $LOGDIR/kt422c-image-build.log)"
    [ -f "$IMAGE" ] || die "không thấy ảnh $IMAGE sau build"
}

# Host `vifast-fsutil` — cùng crate `vifast-fs` với dịch vụ U-mode.
build_fsutil() {
    command -v cargo >/dev/null 2>&1 || die "không có cargo (cần build vifast-fsutil)"
    (cd "$V2_ROOT" && cargo build --release -p vifast-fsutil) >"$LOGDIR/kt422c-fsutil-build.log" 2>&1 ||
        die "build vifast-fsutil FAIL (xem $LOGDIR/kt422c-fsutil-build.log)"
    [ -f "$FSUTIL_BIN" ] || die "không thấy $FSUTIL_BIN"
}

# 4 MiB = 8192 sector 512 B = đúng `vifast_fs::TOTAL_BLOCKS`; mkfs host-side (một nguồn định dạng).
fresh_disk() { # <đường-dẫn>
    local disk="$1"
    dd if=/dev/zero of="$disk" bs=1024 count=4096 >/dev/null 2>&1 ||
        die "không tạo được ảnh đĩa 4 MiB $disk"
    "$FSUTIL_BIN" mkfs "$disk" >/dev/null || die "mkfs FAIL trên $disk"
}

sha_of() {
    if command -v shasum >/dev/null 2>&1; then
        shasum -a 256 "$1" | cut -d' ' -f1
    elif command -v sha256sum >/dev/null 2>&1; then
        sha256sum "$1" | cut -d' ' -f1
    else
        python3 -c 'import hashlib,sys;print(hashlib.sha256(open(sys.argv[1],"rb").read()).hexdigest())' "$1"
    fi
}

# `journal_seq <ảnh>` — `seq` (u32 LE) của journal header ở `JOURNAL_START` (LBA 12, offset 4).
journal_seq() {
    python3 -c 'import sys
f = open(sys.argv[1], "rb"); f.seek(int(sys.argv[2]) * 512 + 4)
print(int.from_bytes(f.read(4), "little"))' "$1" "$CRASH_HDR_LBA" 2>/dev/null || echo 0
}

# `journal_head_hex <ảnh>` — 8 byte đầu của journal header (magic `VJ01` + seq) dạng hex.
# So **trước** và **sau** lệnh `write`: header phải đổi (transaction của khách đã vào journal),
# chứ không phải header còn lại từ lần seed `vifast-fsutil put`. `seq` của khách **bắt đầu lại
# từ 1** sau mỗi mount nên không so được bằng số lớn/nhỏ — so **byte** là đúng.
journal_head_hex() {
    dd if="$1" bs=512 skip="$CRASH_HDR_LBA" count=1 2>/dev/null | head -c 8 | od -An -tx1 | tr -d ' \n'
}

# --- một boot QEMU (đường chính) -------------------------------------------------------------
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

# --- validator dùng chung cho đường chính VÀ `--red-selftest` ---------------------------------
# `verify_evidence <a.log> <a.get> <a.fsck> <a.host> <b.log>` — 0 ⇔ đủ **9** bằng chứng.
# Ghi kết quả qua `pv_*`: đường chính đặt `PV_ON_OK=good PV_ON_BAD=bad` (in TAP); self-test để
# rỗng (im lặng, chỉ tích `PV_REASON` để ca âm khẳng định **đúng lý do** bị từ chối).
verify_evidence() {
    local a="$1" getf="$2" fsckf="$3" hostf="$4" b="$5"
    local get_ok=1 fsck_ok=1 fsck_bytes=-1
    pv_reset
    # (1) boot A mount được FS U-mode.
    pv_need "$a" "boot A: FS U-mode mount ok (# fs: mount ok)" '^# fs: mount ok '
    # (2) boot A ghi + sync thật qua FS U-mode.
    pv_need "$a" "boot A: write /persist.txt sync=ok qua FS U-mode" \
        '^# shell: write /persist\.txt bytes=5 sync=ok$'
    # (3) boot A không PANIC.
    pv_absent "$a" "boot A: không PANIC" '^PANIC'
    # (4) `df` (đường đọc metadata thật, không chỉ write).
    pv_need "$a" "boot A: df qua FS U-mode (# shell: df …)" \
        '^# shell: df [0-9]+/[0-9]+ block$'
    # (5) host đọc **thẳng ảnh đĩa** (không tin kernel): dòng evidence + nguyên văn 5 byte.
    if [ -f "$getf" ] && [ "$(wc -c <"$getf" | tr -d ' ')" = "5" ] &&
        [ "$(cat "$getf" 2>/dev/null)" = "hello" ] &&
        LC_ALL=C grep -a -q -E '^# host: get path=/persist\.txt bytes=5 value=hello$' "$hostf" 2>/dev/null; then
        get_ok=0
    fi
    pv_item "host: /persist.txt trên đĩa = 'hello' (vifast-fsutil, độc lập kernel)" "$get_ok"
    # (6) host `fsck` sạch: dòng evidence rc=0/clean=1 **và** output rỗng (fsck sạch không in gì).
    if [ -f "$fsckf" ]; then
        fsck_bytes="$(wc -c <"$fsckf" | tr -d ' ')"
    fi
    if [ "$fsck_bytes" = "0" ] &&
        LC_ALL=C grep -a -q -E '^# host: fsck path=/persist\.txt rc=0 clean=1$' "$hostf" 2>/dev/null; then
        fsck_ok=0
    fi
    pv_item "host: fsck sạch sau boot A" "$fsck_ok"
    # (7) boot B (tiến trình QEMU **mới**) đọc lại đúng 5 byte.
    pv_need "$b" "boot B: cat /persist.txt đúng 'hello' sau reboot QEMU thật" \
        '^# shell: cat ok bytes=5 first=hello$'
    # (8) boot B mount lại đĩa — đúng **một** dòng mount (không lẫn log boot A vào đây).
    pv_count_eq "$b" "boot B: FS U-mode mount lại đĩa (replay journal)" '^# fs: mount ok ' 1
    # (9) boot B không PANIC.
    pv_absent "$b" "boot B: không PANIC" '^PANIC'
    pv_result
}

# `verify_tap <transcript> <n>` — transcript TAP **đầy đủ**: `TAP version 13`, đúng một dòng
# `ok i -` cho mỗi i ∈ 1..n, không `not ok`, và **dòng cuối** là kế hoạch `1..n` (chính là "TAP
# cuối" — thiếu nó là runner bỏ phép kiểm, ca `--red-selftest` phải bắt).
verify_tap() {
    local f="$1" n="$2" i count last
    [ -f "$f" ] || {
        echo "không có transcript TAP $f"
        return 1
    }
    if ! LC_ALL=C grep -qxF 'TAP version 13' "$f"; then
        echo "thiếu dòng 'TAP version 13'"
        return 1
    fi
    if LC_ALL=C grep -qE '^not ok' "$f"; then
        echo "transcript có dòng 'not ok'"
        return 1
    fi
    count="$(LC_ALL=C grep -acE '^ok [0-9]+ - ' "$f" 2>/dev/null || true)"
    count="${count:-0}"
    if [ "$count" -ne "$n" ]; then
        echo "có $count dòng 'ok N -', đòi $n"
        return 1
    fi
    i=1
    while [ "$i" -le "$n" ]; do
        if ! LC_ALL=C grep -qE "^ok $i - " "$f"; then
            echo "thiếu 'ok $i - …'"
            return 1
        fi
        i=$((i + 1))
    done
    last="$(LC_ALL=C grep -av '^$' "$f" | tail -1)"
    if [ "$last" != "1..$n" ]; then
        echo "dòng cuối là '$last', đòi '1..$n' (thiếu TAP cuối)"
        return 1
    fi
    return 0
}

# --- đường chính -----------------------------------------------------------------------------
run_main() {
    [ -f "$IMAGE" ] || die "không thấy ảnh $IMAGE (build: cargo build -p vifast-kbin-riscv64 --release --features product-all)"
    mkdir -p "$LOGDIR" || die "không tạo được $LOGDIR"
    build_image
    find_qemu
    build_fsutil
    DISK="$LOGDIR/disk.persist.img"
    rm -f "$DISK"
    fresh_disk "$DISK"

    TAP_LOG="$LOGDIR/kt422c-persist.tap"
    printf 'TAP version 13\n' >"$TAP_LOG"
    echo "TAP version 13"

    # --- boot A: ghi `/persist.txt` (FS U-mode, `sync` = flush thật xuống virtio-blk).
    local loga="$LOGDIR/kt422c-persist-a.log"
    boot "$loga" a 'write /persist.txt hello|^# shell: write /persist\.txt bytes=5 sync=ok$' \
        'df|^# shell: df [0-9]+/[0-9]+ block$' || true

    # --- host: đọc thẳng ảnh đĩa sau boot A (không tin kernel).
    local geta="$LOGDIR/kt422c-persist-a.get" fscka="$LOGDIR/kt422c-persist-a.fsck"
    local hostev="$LOGDIR/kt422c-persist-a.host"
    local get_rc=1 fsck_rc=1 get_bytes=0 get_value="" fsck_clean=0
    if "$FSUTIL_BIN" get "$DISK" /persist.txt >"$geta" 2>"$LOGDIR/kt422c-persist-a.get.err"; then
        get_rc=0
    fi
    get_bytes="$(wc -c <"$geta" 2>/dev/null | tr -d ' ')"
    get_bytes="${get_bytes:-0}"
    get_value="$(cat "$geta" 2>/dev/null || true)"
    if "$FSUTIL_BIN" fsck "$DISK" >"$fscka" 2>&1; then
        fsck_rc=0
        fsck_clean=1
    fi
    {
        printf '# host: get path=/persist.txt bytes=%s value=%s\n' "$get_bytes" "$get_value"
        printf '# host: fsck path=/persist.txt rc=%s clean=%s\n' "$fsck_rc" "$fsck_clean"
    } >"$hostev"
    if [ "$get_rc" -ne 0 ]; then
        echo "# host: vifast-fsutil get FAIL (xem $LOGDIR/kt422c-persist-a.get.err)" >&2
    fi
    if [ "$fsck_rc" -ne 0 ]; then
        echo "# host: vifast-fsutil fsck FAIL (xem $fscka)" >&2
    fi

    # --- boot B (tiến trình QEMU **mới**, cùng đĩa): đọc lại đúng byte.
    local logb="$LOGDIR/kt422c-persist-b.log"
    boot "$logb" b 'cat /persist.txt|^# shell: cat ok bytes=5 first=hello$' || true

    # --- kiểm **cùng một** validator với `--red-selftest` (chứng minh bộ kiểm không rỗng).
    PV_ON_OK=good
    PV_ON_BAD=bad
    verify_evidence "$loga" "$geta" "$fscka" "$hostev" "$logb" || true
    PV_ON_OK=""
    PV_ON_BAD=""

    printf '1..%d\n' "$CHECKS" >>"$TAP_LOG"
    echo "1..$CHECKS"
    local tap_msg=""
    if ! tap_msg="$(verify_tap "$TAP_LOG" "$CHECKS")"; then
        echo "# TAP: $tap_msg" >&2
        FAILS=$((FAILS + 1))
    fi

    echo
    echo "# persist-umode: checks=$CHECKS fails=$FAILS logdir=$LOGDIR"
    [ "$FAILS" -eq 0 ] || exit 1
    exit 0
}

# --- `--red-selftest`: 0 QEMU, 0 build --------------------------------------------------------
# Bộ bằng chứng "tốt" dựng tay (không phải log QEMU thật — chỉ để kiểm validator, không dùng làm
# bằng chứng `KT-422c`). Đúng khuôn `input.sh`/`gpu.sh`/`product-riscv64.sh --red-selftest`.
selftest_good_fixture() { # <thư-mục>
    local d="$1"
    mkdir -p "$d" || return 1
    cat >"$d/a.log" <<'EOF'
# fs: probe block1_magic=56463034 formatted=1
# fs: mount begin
# fs: medium=virtio-blk sectors=8192 formatted=1 used=6 total=8162
# fs: mount ok replay=0 migrated=0 flush=1
# shell: up cmds=help/echo/ps/wait/kill/ls/cd/pwd/cat/write/time/uptime/sync/stat/truncate/jobs/mkdir/rm/mv/ln/fsck/uname/free/df/loop/run/runfs/exec/exit
shell>
# shell: write /persist.txt bytes=5 sync=ok
# shell: df 7/8162 block
shell>
# shell: exit code=0
EOF
    cat >"$d/b.log" <<'EOF'
# fs: medium=virtio-blk sectors=8192 formatted=1 used=7 total=8162
# fs: mount ok replay=1 migrated=0 flush=1
shell>
# shell: cat ok bytes=5 first=hello
shell>
# shell: exit code=0
EOF
    printf 'hello' >"$d/a.get"
    : >"$d/a.fsck"
    cat >"$d/a.host" <<'EOF'
# host: get path=/persist.txt bytes=5 value=hello
# host: fsck path=/persist.txt rc=0 clean=1
EOF
    cat >"$d/tap.log" <<'EOF'
TAP version 13
ok 1 - boot A: FS U-mode mount ok (# fs: mount ok)
ok 2 - boot A: write /persist.txt sync=ok qua FS U-mode
ok 3 - boot A: không PANIC
ok 4 - boot A: df qua FS U-mode (# shell: df …)
ok 5 - host: /persist.txt trên đĩa = 'hello' (vifast-fsutil, độc lập kernel)
ok 6 - host: fsck sạch sau boot A
ok 7 - boot B: cat /persist.txt đúng 'hello' sau reboot QEMU thật
ok 8 - boot B: FS U-mode mount lại đĩa (replay journal)
ok 9 - boot B: không PANIC
1..9
EOF
    return 0
}

red_selftest() {
    local base d work
    base="$(mktemp -d "${TMPDIR:-/tmp}/persist-umode-selftest.XXXXXX")" ||
        die "không tạo được thư mục tự kiểm trong ${TMPDIR:-/tmp}"
    d="$base/good"
    work="$base/mut"
    selftest_good_fixture "$d" || die "không dựng được fixture 'tốt'"

    # Không in TAP/không đụng bộ đếm của đường chính khi chạy validator trong ca âm/dương.
    PV_ON_OK=""
    PV_ON_BAD=""

    # (0) ca dương: bộ bằng chứng tốt **phải được chấp nhận** (validator không đỏ oan).
    if verify_evidence "$d/a.log" "$d/a.get" "$d/a.fsck" "$d/a.host" "$d/b.log" >/dev/null 2>&1; then
        good "selftest: bộ bằng chứng 'tốt' dựng tay ⇒ XANH"
    else
        bad "selftest: bộ bằng chứng 'tốt' bị TỪ CHỐI (${PV_REASON:-?}) — validator quá chặt/sai"
    fi
    if tap_msg="$(verify_tap "$d/tap.log" 9)"; then
        good "selftest: transcript TAP 'tốt' ⇒ XANH"
    else
        bad "selftest: transcript TAP 'tốt' bị TỪ CHỐI — $tap_msg"
    fi

    # Mỗi ca âm: copy bộ tốt, đột biến **một** chỗ, đòi validator từ chối **đúng lý do**.
    mut_evidence() { # <tên> <từ-khoá-lý-do> <lệnh-đột-biến...>
        local name="$1" want="$2"
        shift 2
        rm -rf "$work"
        cp -R "$d" "$work" || die "không copy được fixture"
        (cd "$work" && "$@") || die "đột biến '$name' không áp được"
        PV_ON_OK=""
        PV_ON_BAD=""
        if verify_evidence "$work/a.log" "$work/a.get" "$work/a.fsck" "$work/a.host" "$work/b.log" \
            >/dev/null 2>&1; then
            bad "selftest: đột biến '$name' KHÔNG bị từ chối (bộ kiểm rỗng)"
        elif printf '%s' "$PV_REASON" | LC_ALL=C grep -qF -- "$want"; then
            good "selftest: đột biến '$name' bị từ chối đúng lý do"
        else
            bad "selftest: đột biến '$name' bị từ chối nhưng lý do SAI: ${PV_REASON:-?}"
        fi
    }

    mut_evidence "xoa_mount_a" "boot A: FS U-mode mount ok" \
        sed -i.bak '/^# fs: mount ok /d' a.log
    mut_evidence "cat_bytes_sai" "boot B: cat /persist.txt" \
        sed -i.bak 's/^# shell: cat ok bytes=5 first=hello$/# shell: cat ok bytes=6 first=hello/' b.log
    mut_evidence "cat_first_hellx" "boot B: cat /persist.txt" \
        sed -i.bak 's/^# shell: cat ok bytes=5 first=hello$/# shell: cat ok bytes=5 first=hellx/' b.log
    mut_evidence "xoa_host_get" "host: /persist.txt" \
        sed -i.bak '/^# host: get /d' a.host
    mut_evidence "xoa_host_fsck" "host: fsck sạch" \
        sed -i.bak '/^# host: fsck /d' a.host
    mut_evidence "payload_hellx" "host: /persist.txt" \
        sh -c 'printf "hellx" >a.get && sed -i.bak "s/^# host: get path=\/persist.txt bytes=5 value=hello$/# host: get path=\/persist.txt bytes=5 value=hellx/" a.host'
    mut_evidence "sync_loi" "boot A: write /persist.txt" \
        sed -i.bak 's/^# shell: write \/persist.txt bytes=5 sync=ok$/# shell: write \/persist.txt bytes=5 sync=loi/' a.log
    mut_evidence "panic_b" "boot B: không PANIC" \
        sh -c 'printf "PANIC: gia\n" >>b.log'
    mut_evidence "xoa_cat_b" "boot B: cat /persist.txt" \
        sed -i.bak '/^# shell: cat ok /d' b.log
    mut_evidence "xoa_mount_b" "boot B: FS U-mode mount lại" \
        sed -i.bak '/^# fs: mount ok /d' b.log
    mut_evidence "fsck_ban" "host: fsck sạch" \
        sed -i.bak 's/^# host: fsck path=\/persist.txt rc=0 clean=1$/# host: fsck path=\/persist.txt rc=1 clean=0/' a.host

    # Ca âm của transcript TAP: thiếu "TAP cuối" / mất một dòng ok / có `not ok`.
    mut_tap() { # <tên> <mô-tả-kỳ-vọng> <lệnh-đột-biến...>
        local name="$1" want="$2"
        shift 2
        rm -rf "$work"
        cp -R "$d" "$work" || die "không copy được fixture"
        (cd "$work" && "$@") || die "đột biến TAP '$name' không áp được"
        if tap_msg="$(verify_tap "$work/tap.log" 9)"; then
            bad "selftest: đột biến TAP '$name' KHÔNG bị từ chối"
        elif printf '%s' "$tap_msg" | LC_ALL=C grep -qF -- "$want"; then
            good "selftest: đột biến TAP '$name' bị từ chối đúng lý do"
        else
            bad "selftest: đột biến TAP '$name' bị từ chối nhưng lý do SAI: $tap_msg"
        fi
    }
    mut_tap "thieu_tap_cuoi" "thiếu TAP cuối" sed -i.bak '/^1\.\.9$/d' tap.log
    mut_tap "xoa_ok_9" "đòi 9" sed -i.bak '/^ok 9 - /d' tap.log
    mut_tap "them_not_ok" "not ok" sed -i.bak 's/^ok 4 - /not ok 4 - /' tap.log

    rm -rf "$base"
    echo
    echo "# persist-umode --red-selftest: $CHECKS kiểm, $FAILS lỗi"
    [ "$FAILS" -eq 0 ] || exit 1
    exit 0
}

# --- `--crash`: cắt điện giữa lúc ghi + reboot kiểm nhất quán ---------------------------------
# Vì sao không poll log: shell chỉ in `# shell: write …` **sau** khi `OP_SYNC` trả về, nên "thấy
# dòng write" = đã ghi xong. Vì sao không `sleep N` mù: thời điểm ghi phụ thuộc tải máy (đúng
# vấn đề `KT-408d/Q7` của runner cũ). Ở đây bám vào **trạng thái journal trên đĩa**: commit
# record `VC01` ở LBA `JOURNAL_COMMIT_LBA` chỉ tồn tại trong khoảng giữa `commit()` và lần ghi 0
# kế tiếp; thấy nó ⇒ chắc chắn đang ở giữa giao dịch `write`, chưa có dòng hoàn tất. Poller
# Python (vòng bận ~µs) đọc đúng LBA đó trên **file ảnh** (không qua kernel khách) rồi `SIGKILL`
# **cả process group** của QEMU — group do `qg_start` (`qemu_guard.sh`) tạo, `PGID == PID`.
crash_cut() { # <thư-mục> <log>  → 0 = đã cắt; 1 = không tới shell; 2 = lỗi môi trường
    local dir="$1" log="$2"
    local fifo="$dir/fifo.a.$$" pid pgid waited pid_poll
    rm -f "$fifo"
    mkfifo "$fifo" || return 2
    exec 9<>"$fifo" || {
        rm -f "$fifo"
        return 2
    }
    # **Vì sao có wrapper**: `qg_start` chạy QEMU bằng một *async list*; theo POSIX, khi job
    # control tắt (script không tương tác), stdin của async list bị gán `/dev/null` **trước** mọi
    # redirection kế thừa — nên `<"$fifo"` đặt ở lời gọi hàm KHÔNG tới được QEMU (đo được:
    # `lsof` FD 0 = /dev/null ⇒ shell không bao giờ nhận lệnh `write`). Wrapper mở lại stdin của
    # QEMU từ FIFO **bên trong** tiến trình đã `exec`, sau khi qg_start đã tạo process group.
    # `cache=writethrough`: mỗi sector tới đĩa ngay ⇒ journal commit nằm trên đĩa lâu hơn (đo
    # được 0,7–3,5 ms) và phép cắt không phụ thuộc cache ghi của host. Vẫn là thiết bị thật.
    local wrap="$dir/qemu-crash-a.sh"
    {
        printf '#!/usr/bin/env bash\n'
        printf 'exec %q' "$QEMU"
        printf ' %q' -machine virt,aia=none,aclint=on -bios "$SBI" -kernel "$IMAGE" -nographic \
            -cpu rv64 -m 128M -smp "$SMP" -no-reboot \
            -drive "file=$DISK,if=none,id=d0,format=raw,cache=writethrough" \
            -device virtio-blk-pci,drive=d0 \
            -netdev user,id=n0 -device virtio-net-pci,netdev=n0
        printf ' <%q\n' "$fifo"
    } >"$wrap" || {
        exec 9>&-
        rm -f "$fifo"
        return 2
    }
    chmod +x "$wrap" 2>/dev/null || true
    if ! qg_start "$log" "$CRASH_TIMEOUT_DS" "$wrap"; then
        exec 9>&-
        rm -f "$fifo"
        return 2
    fi
    pid="$QG_LAST_PID"
    pgid="${QG_LAST_PGID:-$pid}"
    # **An toàn khi cắt**: chỉ `SIGKILL` group khi guard **đo được** `PGID == PID` (QEMU là leader
    # group riêng). Không đo được/lệch ⇒ từ chối đo (exit 2), tuyệt đối không `killpg` một group
    # lạ (có thể là group của chính runner).
    if [ "$pgid" != "$pid" ]; then
        qg_kill_group "$pid" 2>/dev/null || true
        kill "$pid" 2>/dev/null || true # chỉ PID do task tạo (AGENTS §9)
        wait "$pid" 2>/dev/null || true
        exec 9>&-
        rm -f "$fifo"
        return 2
    fi
    # **Bash in `Killed: 9` khi QEMU bị chính poller giết** — đó là thông báo job của shell, không
    # phải lỗi sản phẩm; bằng chứng cắt nằm ở `poll.out` + log QEMU + `crash.log`. Giữ stderr sạch
    # trong đúng cửa sổ cắt (không nuốt lỗi nào khác: mọi lỗi thật đi qua poll.out hoặc log).
    exec 6>&2
    exec 2>/dev/null
    waited=0
    while [ "$waited" -lt "$CRASH_READY_DS" ] && ! has "$log" '^shell>$'; do
        kill -0 "$pid" 2>/dev/null || break
        sleep 0.1
        waited=$((waited + 1))
    done
    if ! has "$log" '^shell>$'; then
        qg_kill_group "$pid" 2>/dev/null || true
        wait "$pid" 2>/dev/null || true
        exec 2>&6
        exec 6>&-
        exec 9>&-
        rm -f "$fifo"
        return 1
    fi
    # Mốc journal **trước** lệnh ghi (header còn của lần `put` seed) — xem `journal_head_hex`.
    CRASH_HDR_BEFORE="$(journal_head_hex "$DISK")"
    CRASH_SEQ0="$(journal_seq "$DISK")"
    : >"$dir/poll.out"
    python3 -u - "$DISK" "$pid" "$pgid" "$CRASH_COMMIT_LBA" >"$dir/poll.out" 2>&1 <<'PY' &
import os, signal, sys, time

disk, qpid, qpgid, commit_lba = sys.argv[1], int(sys.argv[2]), int(sys.argv[3]), int(sys.argv[4])
commit_off = commit_lba * 512
fd = os.open(disk, os.O_RDONLY)


def read4(off):
    os.lseek(fd, off, os.SEEK_SET)
    return os.read(fd, 4)


if read4(commit_off) == b"VC01":
    print("poll=stale_commit")
    sys.exit(4)
# Báo **sẵn sàng** trước khi runner gửi lệnh `write`: thiếu handshake này, tiến trình Python
# (khởi động chậm hơn `printf` của shell) có thể bỏ lỡ toàn bộ cửa sổ commit — đã gặp thật.
print("poll=ready", flush=True)
# **Không `time.sleep`**: trên Python 3.9/macOS `sleep(0.00005)` thực tế mất ~3,2 ms (đo được),
# trong khi cửa sổ commit chỉ ~0,7–3,5 ms ⇒ poll thưa bỏ lỡ toàn bộ commit (đã gặp thật: 2 lần
# timeout liên tiếp dù `write` chạy xong). Busy-loop ~250.000 lượt đọc/s: bắt commit trong vài µs.
deadline = time.time() + 5.0
n = 0
last = b"\x00\x00\x00\x00"
while time.time() < deadline:
    b = read4(commit_off)
    if b != last:
        print("poll=changed t=%.1f bytes=%s" % ((time.time() - (deadline - 5.0)) * 1000.0, b.hex()))
        last = b
    if b == b"VC01":
        try:
            os.killpg(qpgid, signal.SIGKILL)
        except OSError:
            os.kill(qpid, signal.SIGKILL)
        print("poll=commit_killed pid=%d pgid=%d" % (qpid, qpgid))
        sys.exit(0)
    try:
        os.kill(qpid, 0)
    except OSError:
        print("poll=qemu_exited_before_commit")
        sys.exit(3)
    n += 1
print("poll=timeout_no_commit n=%d last=%s off=%d" % (n, last.hex(), commit_off))
sys.exit(2)
PY
    pid_poll=$!
    # Chờ poller **vào vòng đọc** rồi mới gửi lệnh: `printf` ngay sau `&` có thể tới QEMU trước
    # khi Python kịp khởi động, và mọi commit (cửa sổ ~ms) sẽ trôi qua trước lần đọc đầu tiên.
    waited=0
    while [ "$waited" -lt 500 ] && ! LC_ALL=C grep -q '^poll=ready$' "$dir/poll.out" 2>/dev/null; do
        sleep 0.01
        waited=$((waited + 1))
    done
    if ! LC_ALL=C grep -q '^poll=ready$' "$dir/poll.out" 2>/dev/null; then
        kill "$pid_poll" 2>/dev/null || true
        wait "$pid_poll" 2>/dev/null || true
        qg_kill_group "$pid" 2>/dev/null || true
        wait "$pid" 2>/dev/null || true
        exec 2>&6
        exec 6>&-
        exec 9>&-
        rm -f "$fifo"
        return 2
    fi
    printf 'write /crash.txt %s\n' "$CRASH_PAYLOAD" >&9
    waited=0
    while kill -0 "$pid_poll" 2>/dev/null && [ "$waited" -lt 1000 ]; do
        sleep 0.01
        waited=$((waited + 1))
    done
    if kill -0 "$pid_poll" 2>/dev/null; then
        kill "$pid_poll" 2>/dev/null || true
    fi
    wait "$pid_poll" 2>/dev/null
    if kill -0 "$pid" 2>/dev/null; then
        qg_kill_group "$pid" 2>/dev/null || true
    fi
    wait "$pid" 2>/dev/null || true
    exec 2>&6
    exec 6>&-
    exec 9>&-
    rm -f "$fifo"
    return 0
}

# Đọc 4 byte magic ở một LBA của ảnh (dùng `dd`+`head -c`, không cần python).
disk_magic() { # <ảnh> <lba>
    dd if="$1" bs=512 skip="$2" count=1 2>/dev/null | head -c 4
}

crash_log_dump() { # <tệp> — gom bằng chứng chính (dùng cả khi đỏ).
    local out="$1"
    {
        printf '# persist-umode --crash: date_utc=%s image=%s\n' \
            "$(date -u '+%Y-%m-%dT%H:%M:%SZ')" "$IMAGE"
        printf '# payload=%s\n' "$CRASH_PAYLOAD"
        printf '# cut_poll=%s\n' "$(cat "$CRASH_DIR/poll.out" 2>/dev/null || echo '(none)')"
        printf '# journal_after_cut: header_lba12=%s commit_lba29=%s seq=%s->%s head=%s->%s\n' \
            "$CRASH_HDR_MAGIC" "$CRASH_CMT_MAGIC" "$CRASH_SEQ0" "$CRASH_SEQ1" \
            "${CRASH_HDR_BEFORE:-?}" "${CRASH_HDR_AFTER:-?}"
        printf '# replay_boot_b=%s host_get_rc=%s host_get_bytes=%s check_fails=%s\n' \
            "${CRASH_REPLAY:-?}" "${CRASH_GET_RC:-?}" "${CRASH_GET_BYTES:-?}" "$FAILS"
        printf '\n=== crash-a.log ===\n'
        cat "$CRASH_DIR/crash-a.log" 2>/dev/null || true
        printf '\n=== host ===\n'
        cat "$CRASH_DIR/crash-a.host" 2>/dev/null || true
        cat "$CRASH_DIR/crash-host-fsck.log" 2>/dev/null || true
        printf '\n=== crash-b.log ===\n'
        cat "$CRASH_DIR/crash-b.log" 2>/dev/null || true
        printf '\n=== final-fsck.log ===\n'
        cat "$CRASH_DIR/final-fsck.log" 2>/dev/null || true
    } >"$out" 2>/dev/null || true
}

run_crash() {
    # Mặc định đúng đường nghiệm thu (`/tmp/persist-port/crash.log`); nếu người chạy đặt
    # `KT422C_PERSIST_LOGDIR` thì để log cạnh các log chi tiết; `KT422C_CRASH_LOG` thắng tất cả.
    CRASH_LOG="${KT422C_CRASH_LOG:-${KT422C_PERSIST_LOGDIR:-/tmp/persist-port}/crash.log}"
    mkdir -p "$(dirname "$CRASH_LOG")" || die "không tạo được thư mục $CRASH_LOG"
    mkdir -p "$LOGDIR" || die "không tạo được $LOGDIR"
    build_image
    find_qemu
    command -v python3 >/dev/null 2>&1 || die "ca --crash cần python3 (poller journal)"
    build_fsutil
    CRASH_DIR="$LOGDIR/crash"
    mkdir -p "$CRASH_DIR" || die "không tạo được $CRASH_DIR"
    # `boot()` dùng `$LOGDIR` cho FIFO/log — chuyển sang thư mục ca crash.
    LOGDIR="$CRASH_DIR"
    DISK="$CRASH_DIR/kt422c-crash.img"
    rm -f "$DISK"
    fresh_disk "$DISK"
    # Seed `/crash.txt` **từ host** (đĩa sạch, không QEMU): nhờ vậy giao dịch **đầu tiên** của lệnh
    # `write` là ghi **dữ liệu** vào tệp có sẵn (không phải create) ⇒ nếu cắt đúng lúc commit,
    # replay phải khôi phục một **tiền tố nội dung mới** (không rỗng, chưa đủ 40 B) — mạnh hơn
    # nhiều so với tệp rỗng của giao dịch create.
    "$FSUTIL_BIN" put "$DISK" /crash.txt OLD >/dev/null || die "không seed được /crash.txt (vifast-fsutil put)"

    # **KT-78/OD-K6-6** — mọi QEMU của ca này đi qua `qemu_guard.sh` (process group riêng, trap
    # dọn sạch khi cha chết, watchdog). `qg_start` + `SIGKILL` từ poller là đường cắt duy nhất.
    # shellcheck source=/dev/null
    . "$HERE/qemu_guard.sh"
    QG_DIR="${TMPDIR:-/tmp}"
    QG_LOG="$CRASH_DIR/qemu-guard.log"
    rm -f "$QG_LOG" 2>/dev/null
    qg_init || die "qemu_guard: không khởi tạo được (thiếu perl?)"

    local loga="$CRASH_DIR/crash-a.log" logb="$CRASH_DIR/crash-b.log"
    CRASH_HDR_MAGIC=""
    CRASH_CMT_MAGIC=""
    CRASH_SEQ0=""
    CRASH_SEQ1=""
    CRASH_HDR_BEFORE=""
    CRASH_HDR_AFTER=""
    CRASH_REPLAY=""
    CRASH_GET_RC=""
    CRASH_GET_BYTES=""

    echo "TAP version 13"
    echo "# crash: ảnh=$IMAGE đĩa=$DISK payload=${#CRASH_PAYLOAD}B"

    # (A) boot A + cắt điện giữa lúc ghi.
    : >"$loga"
    crash_cut "$CRASH_DIR" "$loga"
    local cut_rc=$?
    if [ "$cut_rc" -eq 2 ]; then
        crash_log_dump "$CRASH_LOG"
        die "không mở được QEMU/FIFO cho ca --crash (log $CRASH_LOG)"
    fi
    [ "$cut_rc" -eq 0 ] || bad "crash: QEMU boot A không tới 'shell>' trong 20 s (log $loga)"

    # Bằng chứng cắt: **không** có dòng hoàn tất `write`; mount ok; không PANIC.
    if has "$loga" '^# shell: write /crash\.txt '; then
        bad "crash: có dòng '# shell: write /crash.txt' — cắt QUÁ MUỘN (đã sync xong)"
    else
        good "crash: không có dòng hoàn tất '# shell: write /crash.txt' (cắt trước khi sync trả về)"
    fi
    if has "$loga" '^# fs: mount ok '; then
        good "crash: boot A mount ok trước khi ghi"
    else
        bad "crash: boot A thiếu '# fs: mount ok'"
    fi
    if has "$loga" '^PANIC'; then bad "crash: boot A PANIC"; else good "crash: boot A không PANIC"; fi

    local poll_out
    poll_out="$(cat "$CRASH_DIR/poll.out" 2>/dev/null || true)"
    if printf '%s' "$poll_out" | LC_ALL=C grep -q '^poll=commit_killed '; then
        good "crash: poller thấy journal commit (VC01) và SIGKILL cả group QEMU giữa lúc ghi"
    else
        bad "crash: poller KHÔNG cắt được tại commit (poll='$poll_out')"
    fi

    # (B) ảnh sau cắt: sao lưu **trước** mọi lệnh fsutil (fsutil mount sẽ replay + xoá commit).
    local crashimg="$CRASH_DIR/crash.img"
    cp "$DISK" "$crashimg" 2>/dev/null || die "không sao chép được ảnh đĩa $DISK"
    if [ "$(sha_of "$DISK")" = "$(sha_of "$crashimg")" ]; then
        good "crash: bản sao ảnh sau cắt byte-identical (sha256 khớp)"
    else
        bad "crash: bản sao ảnh sau cắt LỆCH sha256"
    fi
    CRASH_HDR_MAGIC="$(disk_magic "$crashimg" "$CRASH_HDR_LBA")"
    CRASH_CMT_MAGIC="$(disk_magic "$crashimg" "$CRASH_COMMIT_LBA")"
    CRASH_SEQ1="$(journal_seq "$crashimg")"
    CRASH_HDR_AFTER="$(journal_head_hex "$crashimg")"
    # Command substitution bỏ byte NUL ⇒ magic vắng cho ra chuỗi rỗng; ghi rõ "absent" để log đọc được.
    [ -n "$CRASH_HDR_MAGIC" ] || CRASH_HDR_MAGIC=absent
    [ -n "$CRASH_CMT_MAGIC" ] || CRASH_CMT_MAGIC=absent
    # Header `VJ01` một mình **không** chứng minh gì (còn từ lần seed `put`); header phải **đổi**
    # so với mốc trước lệnh ghi.
    if [ "$CRASH_HDR_MAGIC" = "VJ01" ] && [ -n "$CRASH_HDR_AFTER" ] &&
        [ "$CRASH_HDR_AFTER" != "$CRASH_HDR_BEFORE" ]; then
        good "crash: journal header ĐỔI sau lệnh write (${CRASH_HDR_BEFORE:-?}→${CRASH_HDR_AFTER}) — transaction của khách đã vào journal"
    else
        bad "crash: journal header KHÔNG đổi (header='$CRASH_HDR_MAGIC' trước='$CRASH_HDR_BEFORE' sau='$CRASH_HDR_AFTER') — cắt chưa vào đường ghi"
    fi
    if [ "$CRASH_CMT_MAGIC" = "VC01" ]; then
        good "crash: commit record 'VC01' còn trên đĩa (cắt đúng lúc commit chưa bị xoá)"
    else
        bad "crash: commit record KHÔNG còn ('$CRASH_CMT_MAGIC') — cắt sau khi transaction xong; không chứng minh replay"
    fi

    # Host `fsck` trên **bản sao** (mount + replay trên bản sao, không đụng ảnh gốc để boot B).
    local host_fsck="$CRASH_DIR/crash-host-fsck.log" host_fsck_rc=1
    if "$FSUTIL_BIN" fsck "$crashimg" >"$host_fsck" 2>&1; then
        host_fsck_rc=0
        good "crash: host fsck bản sao sau cắt sạch (replay được)"
    else
        bad "crash: host fsck bản sao sau cắt ĐỎ (xem $host_fsck)"
    fi

    # Host đọc `/crash.txt` trên bản sao (mount ⇒ replay): vì seed sẵn `OLD` và cắt đúng lúc
    # commit của **chunk dữ liệu đầu**, replay phải cho **tiền tố nội dung mới**, khác `OLD`,
    # khác rỗng và **ngắn hơn** 40 B (giao dịch sau chưa chạy) — mọi byte khác là rác (torn), đỏ.
    local getf="$CRASH_DIR/crash.get" geterr="$CRASH_DIR/crash.get.err"
    local content="" payload_prefix=1
    CRASH_GET_RC=1
    CRASH_GET_BYTES=0
    : >"$getf"
    if "$FSUTIL_BIN" get "$crashimg" /crash.txt >"$getf" 2>"$geterr"; then
        CRASH_GET_RC=0
        CRASH_GET_BYTES="$(wc -c <"$getf" | tr -d ' ')"
        content="$(cat "$getf" 2>/dev/null || true)"
        case "$CRASH_PAYLOAD" in
            "$content"*) payload_prefix=0 ;;
        esac
        if [ "$CRASH_GET_BYTES" -gt 0 ] && [ "$CRASH_GET_BYTES" -lt "${#CRASH_PAYLOAD}" ] &&
            [ "$payload_prefix" -eq 0 ] && [ "$content" != "OLD" ]; then
            good "crash: /crash.txt = tiền tố MỚI ${CRASH_GET_BYTES}/${#CRASH_PAYLOAD} B (replay đã áp dữ liệu, không rác)"
        else
            bad "crash: /crash.txt sau cắt KHÔNG phải tiền tố mới (${CRASH_GET_BYTES} B, '$content')"
        fi
    else
        bad "crash: host get /crash.txt FAIL (tệp seed sẵn nên không thể NotFound; xem $geterr)"
    fi
    {
        printf '# host: crash=get path=/crash.txt rc=%s bytes=%s commit=%s header=%s\n' \
            "$CRASH_GET_RC" "$CRASH_GET_BYTES" "$CRASH_CMT_MAGIC" "$CRASH_HDR_MAGIC"
        printf '# host: fsck-crash rc=%s\n' "$host_fsck_rc"
    } >"$CRASH_DIR/crash-a.host"

    # (C) boot B trên **ảnh gốc**: mount/replay journal + fsck trong khách + đọc `/crash.txt`.
    boot "$logb" b 'fsck|^# shell: fsck ok$' \
        'cat /crash.txt|^# shell: (cat ok bytes=[0-9]+ first=.*|fs loi code=5)$' || true
    if has "$logb" '^# fs: mount ok '; then
        good "crash: boot B mount ok sau cắt điện"
    else
        bad "crash: boot B thiếu '# fs: mount ok' (mất superblock?)"
    fi
    CRASH_REPLAY="$(sed -n 's/^# fs: mount ok replay=\([0-9][0-9]*\) .*/\1/p' "$logb" 2>/dev/null | head -1)"
    if [ -z "$CRASH_REPLAY" ]; then
        bad "crash: boot B không in 'replay=<n>' trong '# fs: mount ok'"
    elif [ "$CRASH_REPLAY" -eq 2 ]; then
        # `replay=2` = commit record còn nhưng thân journal hỏng (CRC lệch) — FS vẫn nhất quán
        # nhưng **mất transaction đã commit**; đúng bất biến KT-71 nên phải đỏ.
        bad "crash: replay=2 (journal hỏng bị bỏ — commit record còn mà thân log không hợp lệ)"
    elif [ "$CRASH_CMT_MAGIC" = "VC01" ] && [ "$CRASH_REPLAY" -ge 1 ]; then
        good "crash: boot B journal replay=${CRASH_REPLAY} (transaction đã commit được phát lại)"
    elif [ "$CRASH_CMT_MAGIC" != "VC01" ] && [ "$CRASH_REPLAY" -eq 0 ]; then
        good "crash: boot B replay=0 (không có commit nào cần phát lại)"
    else
        bad "crash: replay bất thường: commit='$CRASH_CMT_MAGIC' replay='$CRASH_REPLAY'"
    fi
    if has "$logb" '^# shell: fsck ok$'; then
        good "crash: boot B '# shell: fsck ok' (fsck trong khách sạch)"
    else
        bad "crash: boot B thiếu '# shell: fsck ok'"
    fi
    if has "$logb" '^PANIC'; then bad "crash: boot B PANIC"; else good "crash: boot B không PANIC"; fi

    # Log khách đọc lại phải khớp host (bytes/first) — hai đường độc lập cùng một sự thật.
    local catline guest_bytes guest_first host_first=""
    catline="$(LC_ALL=C grep -a '^# shell: cat ok bytes=' "$logb" 2>/dev/null | head -1)"
    if [ "$CRASH_GET_RC" -eq 0 ]; then
        guest_bytes="$(printf '%s' "$catline" | sed -n 's/^# shell: cat ok bytes=\([0-9][0-9]*\) .*/\1/p')"
        guest_first="$(printf '%s' "$catline" | sed -n 's/^# shell: cat ok bytes=[0-9][0-9]* first=\(.*\)$/\1/p')"
        host_first="$(printf '%s' "$(cat "$getf" 2>/dev/null || true)" | cut -c1-8)"
        if [ "$guest_bytes" = "$CRASH_GET_BYTES" ] && [ "$guest_first" = "$host_first" ]; then
            good "crash: boot B đọc /crash.txt khớp host (bytes=$guest_bytes first='$guest_first')"
        else
            bad "crash: boot B đọc /crash.txt LỆCH host (khách bytes='$guest_bytes' first='$guest_first' ≠ host bytes='$CRASH_GET_BYTES' first='$host_first')"
        fi
    elif has "$logb" '^# shell: fs loi code=5$'; then
        good "crash: boot B cũng thấy /crash.txt vắng (khớp host NotFound)"
    else
        bad "crash: host NotFound nhưng boot B không báo 'fs loi code=5'"
    fi

    # (D) fsck lần cuối trên ảnh gốc sau boot B.
    if "$FSUTIL_BIN" fsck "$DISK" >"$CRASH_DIR/final-fsck.log" 2>&1; then
        good "crash: fsck lần cuối trên ảnh gốc sạch"
    else
        bad "crash: fsck lần cuối trên ảnh gốc ĐỎ (xem $CRASH_DIR/final-fsck.log)"
    fi

    crash_log_dump "$CRASH_LOG"
    echo "# crash: log=$CRASH_LOG"
    echo "# crash: checks=$CHECKS fails=$FAILS logdir=$CRASH_DIR"
    [ "$FAILS" -eq 0 ] || exit 1
    exit 0
}

# --- dispatch --------------------------------------------------------------------------------
MODE="${1:-run}"
case "$MODE" in
    "" | --run | run) MODE=run ;;
    --red-selftest) MODE=selftest ;;
    --crash) MODE=crash ;;
    -h | --help)
        usage
        exit 0
        ;;
    *) die "tham số '$MODE' không hiểu (dùng: --red-selftest | --crash)" ;;
esac

case "$MODE" in
    selftest) red_selftest ;;
    run) run_main ;;
    crash) run_crash ;;
esac
