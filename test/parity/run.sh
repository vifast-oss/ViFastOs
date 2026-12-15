#!/usr/bin/env bash
# SPDX-License-Identifier: MIT OR Apache-2.0
# KT-77a — chạy kịch bản serial của `spec/v1-parity.toml` trên QEMU riscv64, ghi TAP.
#
# Hai chế độ (đo được, không retry để xanh):
#   --mode transcript  (mặc định) boot ảnh **một** lần, đối chiếu đầu ra shell với `expect` của
#                      từng lệnh `active`. Nguồn byte vào shell là **script nội bộ của kernel**
#                      (`proc_demo::build_script`, `kernel/vifast-kbin-riscv64/src/proc_demo.rs:270`),
#                      nên chế độ này đo "shell có lệnh + in đúng dạng", KHÔNG đo đường serial ngoài.
#   --mode serial      mỗi lệnh `active` một lần boot; byte của kịch bản được bơm vào **stdin QEMU**
#                      qua `stdin_wrap.sh` (FIFO + trễ 50 ms). Attribution theo `serial_min_count`:
#                      `help`/`ps` phải xuất hiện ≥2 lần (kernel cũng tự chạy một lần), `echo`/`kill`
#                      dùng chuỗi đặc trưng (K77A / pid 999). Đây là chế độ sẽ dùng cho ảnh sản phẩm
#                      ở KT-77b.
#
# Ca âm (D2-108B):
#   --negative wrong-expect  gửi `zzz` (lệnh sai) với expect không thể khớp ⇒ shell in `# shell: ?`
#                            ⇒ `not ok`, exit 3, có hạn thời gian (không treo).
#   --negative no-send       KHÔNG gửi byte nào ⇒ expect của kịch bản không xuất hiện đủ số lần
#                            ⇒ `timeout`, exit 4.
#   --negative no-shell      **KT-706** — ảnh dựng **không** feature `product-shell`/`product-pager`
#                            (mặc định, in `# k3 halt`): không có `# shell: up` ⇒ mọi mục `not ok`
#                            + `khong_co_shell`, kết luận đỏ `khong_co_shell` (exit 5). Cờ này
#                            **chỉ đánh dấu đường đo** (dòng `# run.sh:` ghi `negative=no-shell`,
#                            baseline/checker so được) + kiểm **tiền đề**: nếu log lại có
#                            `# shell: up` thì ca âm sai tiền đề ⇒ `ca_am_no_shell_khong_dung`
#                            (exit 2, phép đo không hợp lệ), **không** được đọc là "parity xanh".
#                            Không đổi `expect`/`serial_min_count`/`timeout_ms` của spec.
#   --image product          ảnh sản phẩm; **từ KT-77b ảnh này có shell** (dòng `# shell: up`).
#                            Ca âm "tắt shell" từ KT-706 dùng ảnh dựng **không** feature shell
#                            (`--image <path>`) + `--negative no-shell` ở trên.
#
# **KT-702** — `--disk <img>` (đĩa seed cho nhóm lệnh FS):
#   QEMU nhận thêm `-drive file=<bản-sao>,if=none,id=d0,format=raw` + `-device virtio-blk-pci`
#   (đúng driver virtio-blk của ảnh sản phẩm, xem `test/boot/product-riscv64.sh`). **Mặc định
#   mỗi boot dùng một bản sao** của ảnh seed (lệnh ghi của spec — `write`/`mkdir`/`rm`/`mv`/`ln`/
#   `truncate` — không được phá seed); `--snapshot` thay bản sao bằng `-snapshot` của QEMU (đĩa gốc
#   vẫn read-only với khách). Cuối lượt runner in sha256 đĩa gốc **trước/sau** và
#   `unchanged=1`; nếu đĩa gốc bị ghi ⇒ kết luận `disk_seed_bi_ghi` (exit 2, phép đo không hợp lệ).
#   `--disk-blocks N` (tuỳ chọn) chỉ để **ghi vào log + khẳng định** số block suy từ cỡ tệp; `df`
#   của spec ghim 6/66 nên seed chuẩn của KT-702 là **96 block** với `used=6` (xem
#   `tools/kt702-parity-seed.sh`, kỳ vọng `total = blocks − 30`).
#
# Exit: 0 = mọi mục active OK; 2 = lỗi cấu hình/dùng (kể cả đĩa seed bị ghi, hoặc ca âm
#       `no-shell` thấy shell trong log — tiền đề sai);
#       3 = có mục không khớp (`not ok`);
#       4 = timeout (không thấy đầu ra của kịch bản trong hạn); 5 = không thấy shell trong log.
#
# D2-116/OD-K6-6: mọi boot đi qua `test/boot/qemu_guard.sh` **không sửa** (process group riêng,
# timeout cứng, dọn khi cha chết) + `qg_infra` trước/sau + đếm QEMU còn sót cuối script.
set -u

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# shellcheck source=../../bin/lib/os-root.sh
. "$HERE/../../bin/lib/os-root.sh"
os_root_init "$HERE"
V2_ROOT="$OS_SRC"
ROOT="$(cd "$V2_ROOT" && pwd)"
TOML="$ROOT/spec/v1-parity.toml"
BOOT_DIR="$V2_ROOT/test/boot"
GUARD="$BOOT_DIR/qemu_guard.sh"
WRAP="$HERE/stdin_wrap.sh"
TARGET="riscv64gc-unknown-none-elf"
IMG_DIR="$V2_ROOT/kernel/target/$TARGET/release"
LOGDIR="${KT77_LOGDIR:-${V2_RUN_TMP:-${TMPDIR:-/tmp}}/kt77a-parity}"
MODE=transcript
IMAGE_ARG=ktest-proc
SMP=1
TIMEOUT_DS=200 # 20 s/boot (cùng ngưỡng harness D2-72 Q10)
SEND_DELAY_MS=50
SUFFIX=""
NEG=""
EXTRA=""
EXTRA_ONLY=0
DISK=""
DISK_BLOCKS_ARG=""
DISK_SNAPSHOT=0
DISK_ID=none
DISK_SHA=""
DISK_SIZE=0
DISK_BLOCKS=0
DISK_USE=""
DRIVE=()

usage() {
    cat <<'EOF'
Dùng: bash test/parity/run.sh [--mode transcript|serial] [--image ktest-proc|product|<path>]
                                 [--negative wrong-expect|no-send|no-shell] [--smp N]
                                 [--send-delay-ms N] [--timeout-ds N] [--logdir DIR] [--log-suffix S]
                                 [--extra TEP-TOML] [--extra-only]  # KT-343: bổ sung/lọc mục active (tuỳ chọn)
                                 [--disk IMG] [--disk-blocks N] [--snapshot]  # KT-702: đĩa seed (nhóm FS)
EOF
}

die() {
    echo "run.sh: $*" >&2
    exit 2
}

# `sha256_of <tệp>` — in sha256 hex; trả 1 nếu không có công cụ băm hoặc không đọc được tệp.
# Thứ tự: `shasum` (macOS) → `sha256sum` (Linux) → `python3` hashlib.
sha256_of() {
    local out=""
    if command -v shasum >/dev/null 2>&1; then
        out="$(shasum -a 256 "$1" 2>/dev/null | awk '{print $1}')"
    elif command -v sha256sum >/dev/null 2>&1; then
        out="$(sha256sum "$1" 2>/dev/null | awk '{print $1}')"
    elif command -v python3 >/dev/null 2>&1; then
        out="$(python3 -c 'import hashlib,sys; print(hashlib.sha256(open(sys.argv[1],"rb").read()).hexdigest())' "$1" 2>/dev/null)"
    fi
    [ -n "$out" ] || return 1
    printf '%s\n' "$out"
}

while [ $# -gt 0 ]; do
    case "$1" in
        --mode) MODE="${2:-}"; shift 2 ;;
        --image) IMAGE_ARG="${2:-}"; shift 2 ;;
        --negative) NEG="${2:-}"; shift 2 ;;
        --smp) SMP="${2:-}"; shift 2 ;;
        --send-delay-ms) SEND_DELAY_MS="${2:-}"; shift 2 ;;
        --timeout-ds) TIMEOUT_DS="${2:-}"; shift 2 ;;
        --logdir) LOGDIR="${2:-}"; shift 2 ;;
        --log-suffix) SUFFIX="${2:-}"; shift 2 ;;
        --extra) EXTRA="${2:-}"; shift 2 ;;
        --extra-only) EXTRA_ONLY=1; shift ;;
        --disk) DISK="${2:-}"; shift 2 ;;
        --disk-blocks) DISK_BLOCKS_ARG="${2:-}"; shift 2 ;;
        --snapshot) DISK_SNAPSHOT=1; shift ;;
        -h | --help) usage; exit 0 ;;
        *) die "tham số lạ: $1" ;;
    esac
done
case "$MODE" in transcript | serial) ;; *) die "--mode phải là transcript|serial" ;; esac
case "$NEG" in '' | wrong-expect | no-send | no-shell) ;; *) die "--negative phải là wrong-expect|no-send|no-shell" ;; esac
# **KT-706** — ca âm "tắt shell" đo trên đường **serial** (mỗi lệnh một boot, đếm `khong_co_shell`
# theo từng boot); `transcript` chỉ boot một lần nên không dùng làm ca âm này được.
if [ "$NEG" = no-shell ] && [ "$MODE" != serial ]; then
    die "--negative no-shell cần --mode serial (ca âm do từng boot)"
fi
[ -f "$TOML" ] || die "không thấy $TOML"
if [ -n "$EXTRA" ]; then
    [ -f "$EXTRA" ] || die "không thấy tệp --extra $EXTRA"
fi
[ -f "$GUARD" ] || die "không thấy $GUARD (KT-78)"
[ -x "$WRAP" ] || die "không thấy $WRAP (helper của KT-77a)"
case "$SMP" in '' | *[!0-9]*) die "--smp phải là số" ;; esac
case "$SEND_DELAY_MS" in '' | *[!0-9]*) die "--send-delay-ms phải là số (ms)" ;; esac
case "$TIMEOUT_DS" in '' | *[!0-9]*) die "--timeout-ds phải là số (deciseconds)" ;; esac

# **KT-702** — đĩa seed: hình học suy từ **cỡ tệp** (raw 512 B/sector), không đoán; sha256 của
# ảnh gốc là **danh tính phép đo** in ở dòng `# run.sh:` để máy kiểm so với baseline.
if [ -n "$DISK" ]; then
    [ -f "$DISK" ] || die "không thấy ảnh đĩa seed $DISK (tạo bằng: bash tools/kt702-parity-seed.sh --out …)"
    DISK_SIZE="$(wc -c <"$DISK" | tr -d ' ')"
    case "$DISK_SIZE" in '' | *[!0-9]*) die "không đọc được cỡ đĩa seed $DISK" ;; esac
    [ $((DISK_SIZE % 512)) -eq 0 ] || die "--disk phải có cỡ là bội 512 B (raw sector), nhận $DISK_SIZE B"
    DISK_BLOCKS=$((DISK_SIZE / 512))
    [ "$DISK_BLOCKS" -ge 32 ] || die "đĩa seed quá nhỏ ($DISK_BLOCKS block; superblock cần ≥ 32)"
    if [ -n "$DISK_BLOCKS_ARG" ]; then
        case "$DISK_BLOCKS_ARG" in '' | *[!0-9]*) die "--disk-blocks phải là số block" ;; esac
        [ "$DISK_BLOCKS_ARG" -eq "$DISK_BLOCKS" ] ||
            die "--disk-blocks $DISK_BLOCKS_ARG ≠ $DISK_BLOCKS block của $DISK"
    fi
    DISK_SHA="$(sha256_of "$DISK")" || DISK_SHA=""
    [ -n "$DISK_SHA" ] || die "không tính được sha256 của $DISK"
    DISK_ID="$DISK_SHA"
else
    [ -z "$DISK_BLOCKS_ARG" ] || die "--disk-blocks cần --disk"
    [ "$DISK_SNAPSHOT" = 0 ] || die "--snapshot cần --disk"
fi

case "$IMAGE_ARG" in
    ktest-proc) IMAGE="$IMG_DIR/vifast-kbin-ktest-proc"; IMAGE_KIND=ktest-proc ;;
    product) IMAGE="$IMG_DIR/vifast-kbin-riscv64"; IMAGE_KIND=product ;;
    *) IMAGE="$IMAGE_ARG"; IMAGE_KIND=custom ;;
esac
[ -x "$IMAGE" ] || die "không thấy ảnh $IMAGE (build bằng: bash test/boot/ktest.sh 1 1)"

export PATH="$HOME/.cargo/bin:/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin:$PATH"
QEMU="$(command -v qemu-system-riscv64 || true)"
[ -n "$QEMU" ] || die "không có qemu-system-riscv64"
SBI="${OPENSBI:-}"
if [ -z "$SBI" ]; then
    for c in /opt/homebrew/share/qemu/opensbi-riscv64-generic-fw_dynamic.bin \
        /usr/share/qemu/opensbi-riscv64-generic-fw_dynamic.bin \
        /usr/local/share/qemu/opensbi-riscv64-generic-fw_dynamic.bin; do
        [ -f "$c" ] && {
            SBI="$c"
            break
        }
    done
fi
[ -f "${SBI:-/nonexistent}" ] || die "không thấy OpenSBI fw_dynamic (đặt OPENSBI=...)"

mkdir -p "$LOGDIR" 2>/dev/null || die "không tạo được logdir $LOGDIR"
TAG="$(printf '%s-%s-smp%s' "$MODE" "$IMAGE_KIND" "$SMP")"
[ -n "$NEG" ] && TAG="$TAG-neg-$NEG"
TAG="$TAG$SUFFIX"
LOG="$LOGDIR/kt77a-$TAG.log"
QMULOG="$LOGDIR/kt77a-qemu-$TAG.log"
INFRA_LOG="$LOGDIR/kt77a-infra.log"
: >"$LOG" 2>/dev/null || die "không ghi được $LOG"

# D2-116: boot đi qua guard của KT-78, **không sửa** tệp đó.
. "$GUARD"
QG_DIR="${TMPDIR:-/tmp}"
QG_LOG="$LOGDIR/kt77a-guard-$TAG.log"
rm -f "$QG_LOG" 2>/dev/null
qg_init || die "qemu_guard: không khởi tạo được (OD-K6-6)"

note() { printf '%s\n' "$*" | tee -a "$LOG"; }

note "# run.sh: task=KT-77a mode=$MODE image=$IMAGE_KIND smp=$SMP negative=${NEG:-none} disk=${DISK_ID} disk_blocks=$DISK_BLOCKS"
note "# run.sh: toml=$TOML"
note "# run.sh: image=$IMAGE qemu=$QEMU opensbi=$SBI"
note "# run.sh: guard=$GUARD (khong sua) boot_timeout=$((TIMEOUT_DS / 10))s send_delay_ms=$SEND_DELAY_MS"
if [ -n "$DISK" ]; then
    note "# parity: disk=$DISK disk_sha256=$DISK_SHA disk_bytes=$DISK_SIZE disk_blocks=$DISK_BLOCKS seed_copy_per_boot=$((1 - DISK_SNAPSHOT)) snapshot=$DISK_SNAPSHOT"
fi
IMG_SHA="$(sha256_of "$IMAGE" 2>/dev/null || true)"
IMG_BYTES="$(wc -c <"$IMAGE" 2>/dev/null | tr -d ' ')"
IMG_FROZEN=0
if [ -f "$ROOT/artifacts/$IMG_SHA.bin" ]; then IMG_FROZEN=1; fi
note "# parity: image_path=$IMAGE image_sha256=$IMG_SHA image_bytes=$IMG_BYTES"
note "# parity: artifacts_bin=artifacts/$IMG_SHA.bin co=$IMG_FROZEN (dong bang artifacts/<sha>.bin thuoc KT-84)"

qg_infra before "$INFRA_LOG" | tee -a "$LOG"

# ---------------------------------------------------------------- đọc spec (awk: TOML một tầng)
# Tệp do KT-77a viết theo dạng cố định: khoá = giá trị **một dòng**, chuỗi literal '...'.
# Máy này python3 3.9 không có `tomllib` nên không dùng parser TOML ngoài.
PARSED="$LOGDIR/.parsed.$$"
awk '
function flush() { if (tx == "") tx = expect; if (name != "") printf "%s\t%s\t%s\t%s\t%s\t%s\t%s\n", name, send, expect, tms, mc, status, tx }
/^\[\[command\]\]$/ { flush(); name=""; send=""; expect=""; tms="2000"; mc="1"; status=""; tx=""; next }
/^[a-z_]+ *= / {
    k=$0; sub(/ *= .*$/, "", k);
    v=$0; sub(/^[a-z_]+ *= /, "", v);
    if (v ~ /^\047.*\047$/) v=substr(v,2,length(v)-2);
    if (k=="name") name=v; else if (k=="send") send=v; else if (k=="expect") expect=v;
    else if (k=="timeout_ms") tms=v; else if (k=="serial_min_count") mc=v;
    else if (k=="status") status=v; else if (k=="transcript_expect") tx=v;
}
END { flush() }
' "$TOML" >"$PARSED" || die "không đọc được $TOML"
SPEC_TOTAL="$(wc -l <"$PARSED" | tr -d ' ')"
[ "$SPEC_TOTAL" -gt 0 ] || die "spec không có mục nào"
ACTIVE="$(awk -F'\t' '$6=="active"' "$PARSED" | wc -l | tr -d ' ')"
DEFERRED="$(awk -F'\t' '$6=="deferred-K7"' "$PARSED" | wc -l | tr -d ' ')"
[ $((ACTIVE + DEFERRED)) -eq "$SPEC_TOTAL" ] || die "spec có status lạ (tổng=$SPEC_TOTAL active=$ACTIVE deferred=$DEFERRED)"
# **KT-343** — `--extra`: tệp TOML **cùng schema** để bổ sung mục active (dùng khi cần đo riêng
# một nhóm mà không sửa `spec/`); `--extra-only` chỉ chạy nhóm đó. Mọi mục extra mặc định `active`.
EXTRA_TOTAL=0
if [ -n "$EXTRA" ]; then
    PARSED_EXTRA="$LOGDIR/.parsed-extra.$$"
    awk '
    function flush() { if (tx == "") tx = expect; if (name != "") printf "%s\t%s\t%s\t%s\t%s\t%s\t%s\n", name, send, expect, tms, mc, (status == "" ? "active" : status), tx }
    /^\[\[command\]\]$/ { flush(); name=""; send=""; expect=""; tms="2000"; mc="1"; status=""; tx=""; next }
    /^[a-z_]+ *= / {
        k=$0; sub(/ *= .*$/, "", k);
        v=$0; sub(/^[a-z_]+ *= /, "", v);
        if (v ~ /^\047.*\047$/) v=substr(v,2,length(v)-2);
        if (k=="name") name=v; else if (k=="send") send=v; else if (k=="expect") expect=v;
        else if (k=="timeout_ms") tms=v; else if (k=="serial_min_count") mc=v;
        else if (k=="status") status=v; else if (k=="transcript_expect") tx=v;
    }
    END { flush() }
    ' "$EXTRA" >"$PARSED_EXTRA" || die "không đọc được $EXTRA"
    EXTRA_TOTAL="$(wc -l <"$PARSED_EXTRA" | tr -d ' ')"
    [ "$EXTRA_TOTAL" -gt 0 ] || die "--extra không có mục nào"
    cat "$PARSED_EXTRA" >>"$PARSED"
fi
if [ "$EXTRA_ONLY" = 1 ]; then
    [ -n "$EXTRA" ] || die "--extra-only cần --extra TEP-TOML"
    cp "$PARSED_EXTRA" "$PARSED" || die "không chép được parsed-extra"
    SPEC_TOTAL=0
    ACTIVE=0
    DEFERRED=0
fi
TOTAL=$((SPEC_TOTAL + EXTRA_TOTAL))
ACTIVE=$((ACTIVE + EXTRA_TOTAL))
[ "$TOTAL" -gt 0 ] || die "không có mục nào"
note "# parity: spec_total=$SPEC_TOTAL spec_active=$((ACTIVE - EXTRA_TOTAL)) deferred=$DEFERRED extra=$EXTRA_TOTAL total=$TOTAL (nguon: $TOML${EXTRA:+, extra=$EXTRA})"

QARGS=(-machine virt,aia=none,aclint=on -bios "$SBI" -kernel "$IMAGE" -nographic \
    -cpu rv64 -m 128M -smp "$SMP" -no-reboot)
if [ "$DISK_SNAPSHOT" = 1 ]; then
    QARGS=("${QARGS[@]}" -snapshot)
fi

# ---------------------------------------------------------------- đĩa seed (KT-702)
# Mỗi boot dùng **bản sao** của ảnh gốc (mặc định) hoặc `-snapshot` của QEMU: byte khách ghi
# không bao giờ chạm ảnh seed. `DISK_USE` = đĩa của boot hiện tại ("" = không có đĩa).
disk_copy_for() { # $1 = nhãn không dấu cách
    DISK_USE=""
    [ -n "$DISK" ] || return 0
    if [ "$DISK_SNAPSHOT" = 1 ]; then
        DISK_USE="$DISK"
        return 0
    fi
    local copy="$LOGDIR/kt77a-disk-$1.img"
    cp -f "$DISK" "$copy" || die "không chép được đĩa seed $DISK → $copy"
    DISK_USE="$copy"
}

drive_args() {
    DRIVE=()
    [ -n "$DISK_USE" ] || return 0
    DRIVE=(-drive "file=$DISK_USE,if=none,id=d0,format=raw" -device virtio-blk-pci,drive=d0)
}

disk_copy_sha() {
    [ -n "$DISK_USE" ] || {
        printf 'none'
        return 0
    }
    sha256_of "$DISK_USE" || true
}

disk_copy_name() {
    if [ -n "$DISK_USE" ]; then basename "$DISK_USE"; else printf 'none'; fi
}

# ---------------------------------------------------------------- một boot (transcript)
boot_once() { # $1=log đích
    disk_copy_for transcript
    drive_args
    qg_boot "$1" "$TIMEOUT_DS" "$QEMU" "${QARGS[@]}" ${DRIVE[@]+"${DRIVE[@]}"}
}

# ---------------------------------------------------------------- một boot + bơm byte (serial)
# Guard khởi động `stdin_wrap.sh` (tệp thực thi) trong process group riêng; wrapper `exec` QEMU
# với stdin = FIFO và bơm payload sau `SEND_DELAY_MS`. Guard không bị sửa.
RC=0
boot_send() { # $1=log đích, $2=nội dung payload, $3=nhãn bản sao đĩa (tuỳ chọn)
    PAY="$LOGDIR/.payload.$$"
    printf '%s' "$2" >"$PAY" || die "không ghi được payload $PAY"
    disk_copy_for "${3:-boot}"
    drive_args
    KT77_SEND_DELAY="$(awk -v ms="$SEND_DELAY_MS" 'BEGIN { printf "%.3f", ms / 1000 }')" \
        qg_boot "$1" "$TIMEOUT_DS" "$WRAP" "$PAY" "$QEMU" "${QARGS[@]}" ${DRIVE[@]+"${DRIVE[@]}"}
    RC=$?
    rm -f "$PAY" 2>/dev/null
}

shell_up() { grep -q '^# shell: up ' "$1"; }
count_re() { grep -Ec "$1" "$2" 2>/dev/null || true; }

# ---------------------------------------------------------------- chạy
fails=0
timeouts=0
noshell=0
shell_seen=0 # **KT-706** — số boot CÓ `# shell: up` (ca âm no-shell đòi = 0)
n_ok=0
n_active_seen=0
id=0

if [ "$MODE" = transcript ]; then
    note "# parity: mode=transcript input=kernel-script const:proc_demo.rs:270 (khong do duong serial ngoai)"
    boot_once "$QMULOG"
    RC=$?
    note "# parity: qemu_rc=$RC log=$QMULOG"
    cat "$QMULOG" >>"$LOG"
    exec 3<"$PARSED" || die "không mở được $PARSED"
    shell_hien=0
    shell_up "$QMULOG" && shell_hien=1
    [ "$shell_hien" = 1 ] && shell_seen=$((shell_seen + 1))
    if [ "$shell_hien" = 1 ] && [ "$RC" -eq 0 ]; then
        while IFS=$'\t' read -r name send expect tms mc status tx <&3; do
            [ "$status" = active ] || continue
            [ -n "$tx" ] || tx="$expect"
            id=$((id + 1))
            n_active_seen=$((n_active_seen + 1))
            if grep -Eq "$tx" "$QMULOG"; then
                note "ok $id - $name"
                n_ok=$((n_ok + 1))
            else
                note "not ok $id - $name: expect khong khop (${tx})"
                fails=$((fails + 1))
            fi
        done
    else
        noshell=$((noshell + 1))
        while IFS=$'\t' read -r name send expect tms mc status tx <&3; do
            [ "$status" = active ] || continue
            id=$((id + 1))
            n_active_seen=$((n_active_seen + 1))
            note "not ok $id - $name: khong thay shell trong log (qemu_rc=$RC)"
            fails=$((fails + 1))
        done
    fi
    exec 3<&-
else
    exec 3<"$PARSED" || die "không mở được $PARSED"
    while IFS=$'\t' read -r name send expect tms mc status tx <&3; do
        [ "$status" = active ] || continue
        id=$((id + 1))
        n_active_seen=$((n_active_seen + 1))
        send_dec="${send//\\n/$'\n'}"
        if [ "$NEG" = no-send ] || [ "$NEG" = no-shell ]; then
            payload=""
        elif [ "$NEG" = wrong-expect ]; then
            # Dòng hợp lệ ngắn (chứng minh byte đã vào shell) + dòng sai ⇒ shell in "# shell: ?".
            payload="echo K77A"$'\n'"zzz"$'\n'
        else
            payload="$send_dec"
        fi
        if [ "$NEG" = wrong-expect ]; then
            expect_chk='^# shell: echo KHONG-BAO-GIO$' # không thể khớp
        else
            expect_chk="$expect"
        fi
        slog="$LOGDIR/kt77a-serial-$id-$name-$TAG.log"
        boot_send "$slog" "$payload" "$id"
        rc="$RC"
        cat "$slog" >>"$LOG"
        note "# parity: serial name=$name payload_bytes=$(printf '%s' "$payload" | wc -c | tr -d ' ') min_count=$mc qemu_rc=$rc disk_copy=$(disk_copy_name) disk_copy_sha256=$(disk_copy_sha) log=$slog"
        if ! shell_up "$slog"; then
            note "not ok $id - $name: khong thay shell trong log (qemu_rc=$rc)"
            fails=$((fails + 1))
            noshell=$((noshell + 1))
            continue
        fi
        shell_seen=$((shell_seen + 1))
        ok=0
        got=0
        waited=0
        while :; do
            got="$(count_re "$expect_chk" "$slog")"
            case "$got" in '' | *[!0-9]*) got=0 ;; esac
            if [ "$got" -ge "$mc" ]; then
                ok=1
                break
            fi
            [ "$waited" -ge "$tms" ] && break
            sleep 0.05
            waited=$((waited + 50))
        done
        if [ "$ok" = 1 ]; then
            note "ok $id - $name (khop=$got >= $mc, waited_ms=$waited)"
            n_ok=$((n_ok + 1))
            continue
        fi
        # Phân loại ca âm/không đạt: có dấu hiệu byte của ta vào shell chưa?
        # (a) shell in "# shell: ?" cho dòng sai, hoặc (b) dòng hợp lệ đi kèm đã chạy.
        reject="$(count_re '^# shell: \?$' "$slog")"
        case "$reject" in '' | *[!0-9]*) reject=0 ;; esac
        if grep -q '^# shell: echo K77A$' "$slog"; then
            reject=$((reject + 1))
        fi
        if [ "$reject" -gt 0 ]; then
            note "not ok $id - $name: byte da vao shell (co ${reject} dong 'shell: ?') nhung expect khong khop sau ${tms} ms (${expect_chk})"
            fails=$((fails + 1))
        else
            note "not ok $id - $name: timeout sau ${tms} ms — expect khong xuat hien du ${mc} lan (${expect_chk})"
            timeouts=$((timeouts + 1))
            fails=$((fails + 1))
        fi
    done
    exec 3<&-
fi

note "# parity: total=$TOTAL ok=$n_ok deferred=$DEFERRED active=$ACTIVE spec_total=$SPEC_TOTAL extra=$EXTRA_TOTAL (active_da_chay=$n_active_seen)"
note "# parity: not_ok=$fails timeout=$timeouts khong_co_shell=$noshell qemu_rc=$RC"

qg_infra after "$INFRA_LOG" | tee -a "$LOG"
# D2-116(a): đếm QEMU còn sống sau khi script dọn (chỉ của ta; không `pkill`).
live="$(ps -ax -o pid,ppid,command 2>/dev/null | grep -c '[q]emu-system' || true)"
own="$(qg_own)"
note "# parity: qemu_con_sot_total=${live:-0} qemu_cua_script=${own:-0}"
rm -f "$PARSED" 2>/dev/null

# **KT-702** — bằng chứng cuối: đĩa seed **không đổi** sau cả lượt (mỗi boot dùng bản sao hoặc
# `-snapshot`). Nếu đĩa gốc bị ghi thì phép đo không hợp lệ (seed của các boot sau đã khác nhau)
# ⇒ kết luận riêng, exit 2 — không được đọc như "parity đỏ" hay "parity xanh".
if [ -n "$DISK" ]; then
    DISK_SHA_AFTER="$(sha256_of "$DISK" 2>/dev/null || true)"
    if [ "$DISK_SHA_AFTER" = "$DISK_SHA" ]; then DISK_UNCHANGED=1; else DISK_UNCHANGED=0; fi
    DISK_MODE=copy
    [ "$DISK_SNAPSHOT" = 1 ] && DISK_MODE=snapshot
    note "# parity: disk_master_sha256_before=$DISK_SHA disk_master_sha256_after=$DISK_SHA_AFTER unchanged=$DISK_UNCHANGED boots=$n_active_seen mode=$DISK_MODE"
    if [ "$DISK_UNCHANGED" != 1 ]; then
        note "# parity: KET_LUAN=disk_seed_bi_ghi (exit 2)"
        exit 2
    fi
fi

# **KT-706** — ca âm "tắt shell": tiền đề là ảnh **không** in `# shell: up` ở **bất kỳ** boot nào.
# Nếu có, lượt đo không phải ca âm ⇒ kết luận riêng (exit 2); không được đọc là parity xanh/đỏ.
if [ "$NEG" = no-shell ] && [ "$shell_seen" -gt 0 ]; then
    note "# parity: ca_am_no_shell_shell_seen=$shell_seen (phai 0)"
    note "# parity: KET_LUAN=ca_am_no_shell_khong_dung (exit 2)"
    exit 2
fi

if [ "$noshell" -gt 0 ]; then
    note "# parity: KET_LUAN=khong_co_shell (exit 5)"
    exit 5
fi
if [ "$timeouts" -gt 0 ]; then
    note "# parity: KET_LUAN=timeout (exit 4)"
    exit 4
fi
if [ "$fails" -gt 0 ]; then
    note "# parity: KET_LUAN=not_ok (exit 3)"
    exit 3
fi
note "# parity: KET_LUAN=ok (exit 0)"
exit 0
