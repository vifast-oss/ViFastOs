#!/usr/bin/env bash
# SPDX-License-Identifier: MIT OR Apache-2.0
# **DEV/LEGACY (ADR-877-04, KT-859)**: `ui os` dùng host `vifast-uigw hub` + console/serial —
# KHÔNG phải đường sản phẩm. Đường sản phẩm guest-direct là `tools/uigw-desktop.sh`.
# **`KT-820`** (`D2-373` Chặng 1 U1) — launcher tương tác ViFastOs trên **đĩa bền**:
# QEMU (ảnh `product-all` | `product-general`) + `vifast-uigw hub` (HTTP/WebSocket).
#
# Dùng:
#   ./bin/vifast ui os [--disk <path>] [--image product-all|product-general]
#                      [--bind 127.0.0.1:8787] [--serial-port <p>]
#                      [--build] [--no-seed] [--smoke] [--self-check]
#   ./bin/vifast ui start [...]        # bí danh của `ui os`
#
#   --disk <path>     đĩa raw bền (mặc định ./os.img; `--smoke` không có `--disk` ⇒ đĩa tạm)
#   --image <tên>     ảnh kernel: product-all (mặc định) | product-general
#   --bind <h:p>      địa chỉ Web UI của hub (mặc định 127.0.0.1:8787; `--smoke` mặc định 127.0.0.1:0)
#   --serial-port <p> cổng TCP serial của QEMU (mặc định tự chọn cổng trống)
#   --build           build ảnh kernel + `vifast-uigw` + `vifast-fsutil` trước khi chạy
#   --no-seed         đĩa mới chỉ mkfs, không seed ELF thăm dò (`/hello.elf`, `/u1a.elf`, `/vishell.elf`)
#   --smoke           phiên thật ngắn trên đĩa tạm: `GET /health` + `GET /` + shell lên `shell>`
#   --self-check      ca kiểm đỏ-trước: đĩa mới seed `/hello.elf`; chạy lại trên đĩa đã có
#                     `/note.txt` giữ nguyên dữ liệu; thiếu ảnh/tham số lạ fail-closed
#
# **Đĩa đã tồn tại**: tuyệt đối **không** format lại, **không** seed lại — giữ nguyên dữ liệu
# người dùng (chỉ tạo ảnh 8 MiB `[TK]` + mkfs + seed khi tệp chưa có). `vifast-fsutil mkfs`
# định dạng vùng FS 4 MiB (`TOTAL_BLOCKS=8192 × BLOCK_SIZE=512`); ảnh raw được nối thêm 4 MiB 0
# sau vùng FS để đúng cỡ 8 MiB `[TK]` (`mount` chấp nhận `total ≤ capacity`).
#
# **Điện nguồn**: QEMU **không** dùng `-no-reboot` ⇒ `reboot` của guest khởi động lại thật còn
# `shutdown` làm QEMU thoát mã 0 (launcher dọn hub rồi thoát 0). Ctrl+C (`SIGINT`) / `SIGTERM`
# ⇒ trap EXIT chỉ `kill` đúng `$QEMU_PID` và `$HUB_PID` do script tạo (cấm `pkill -f qemu-system`).
#
# Biến môi trường (mặc định tự dò; dùng cho ca kiểm/CI cục bộ):
#   VIFAST_OS_TARGET_DIR       mặc định ${CARGO_TARGET_DIR:-$ROOT/kernel/target}
#   VIFAST_OS_HOST_TARGET_DIR  mặc định $ROOT/target
#   VIFAST_OS_KBIN_IMG         mặc định $VIFAST_OS_TARGET_DIR/<triple>/release/vifast-kbin-riscv64
#   VIFAST_OS_ELF_DIR          mặc định $VIFAST_OS_TARGET_DIR/<triple>/release/user-elfs
#   VIFAST_OS_FSUTIL           mặc định $VIFAST_OS_TARGET_DIR/release/vifast-fsutil
#   VIFAST_OS_UIGW_BIN         mặc định $VIFAST_OS_HOST_TARGET_DIR/debug/vifast-uigw
#   VIFAST_OS_DISK             đĩa mặc định (thay ./os.img)
#   VIFAST_OS_LOG_DIR          nếu đặt: giữ `qemu.log`/`hub.out`/`hub.err`/`console.log` ở đó
#   OPENSBI                    đường dẫn OpenSBI fw_dynamic (không đặt ⇒ tự dò Linux/macOS)
set -u

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
TRIPLE="riscv64gc-unknown-none-elf"
TD="${VIFAST_OS_TARGET_DIR:-${CARGO_TARGET_DIR:-$ROOT/kernel/target}}"
HOST_TD="${VIFAST_OS_HOST_TARGET_DIR:-$ROOT/target}"
KBIN="${VIFAST_OS_KBIN_IMG:-$TD/$TRIPLE/release/vifast-kbin-riscv64}"
ELF_DIR="${VIFAST_OS_ELF_DIR:-$TD/$TRIPLE/release/user-elfs}"
FSUTIL="${VIFAST_OS_FSUTIL:-$TD/release/vifast-fsutil}"
UIGW_BIN="${VIFAST_OS_UIGW_BIN:-$HOST_TD/debug/vifast-uigw}"

DISK="${VIFAST_OS_DISK:-}"
IMAGE="product-all"
BIND="127.0.0.1:8787"
BIND_EXPLICIT=0
SERIAL_PORT=""
SERIAL_EXPLICIT=0
BUILD=0
NO_SEED=0
SMOKE=0
SELF_CHECK=0
MOTD='Chao mung den ViFastOs! Go: ls | cat /motd.txt | help'

# Mã thoát: 0 = xong; 1 = phiên/ca kiểm thất bại; 2 = tham số/môi trường sai.
warn() { printf 'uigw-os: %s\n' "$*" >&2; }
die() {
    printf 'uigw-os: %s\n' "$*" >&2
    exit 2
}
fatal() {
    printf 'uigw-os: %s\n' "$*" >&2
    exit 1
}

usage() {
    cat <<'EOF'
uigw-os — KT-820 (D2-373 U1): launcher tương tác ViFastOs trên đĩa bền (QEMU + vifast-uigw hub).

Dùng:
  ./bin/vifast ui os [--disk <path>] [--image product-all|product-general]
                     [--bind 127.0.0.1:8787] [--serial-port <p>]
                     [--build] [--no-seed] [--smoke] [--self-check]
  ./bin/vifast ui start [...]        # bí danh của `ui os`

  --disk <path>     đĩa raw bền (mặc định ./os.img; --smoke không có --disk ⇒ đĩa tạm)
  --image <tên>     ảnh kernel: product-all (mặc định) | product-general
  --bind <h:p>      địa chỉ Web UI của hub (mặc định 127.0.0.1:8787; --smoke mặc định 127.0.0.1:0)
  --serial-port <p> cổng TCP serial của QEMU (mặc định tự chọn cổng trống)
  --build           build ảnh kernel + vifast-uigw + vifast-fsutil trước khi chạy
  --no-seed         đĩa mới chỉ mkfs, không seed ELF (/hello.elf, /u1a.elf, /vishell.elf)
  --smoke           phiên thật ngắn: GET /health + GET / + shell lên prompt rồi thoát 0
  --self-check      ca kiểm đỏ-trước (đĩa mới seed /hello.elf; đĩa cũ giữ /note.txt;
                    thiếu ảnh/tham số lạ fail-closed)
  -h, --help        in trợ giúp này

Đĩa đã tồn tại ⇒ KHÔNG format/seed lại. Ctrl+C để dừng; `shutdown` trong guest làm QEMU thoát sạch.
EOF
}

# ---------------------------------------------------------------- công cụ nhỏ
port_open() {
    (exec 3<>"/dev/tcp/127.0.0.1/$1") 2>/dev/null
}

find_free_port() {
    local p=47811
    while [ "$p" -le 47843 ]; do
        if ! port_open "$p"; then
            printf '%s\n' "$p"
            return 0
        fi
        p=$((p + 1))
    done
    return 1
}

# Tiến trình còn sống thật (không tính zombie chờ `wait`).
proc_alive() {
    local pid="$1" st
    [ -n "$pid" ] || return 1
    kill -0 "$pid" 2>/dev/null || return 1
    st="$(ps -o stat= -p "$pid" 2>/dev/null | tr -d '[:space:]')"
    case "$st" in
        '' | Z*) return 1 ;;
    esac
    return 0
}

# Dừng **đúng** PID do script tạo: TERM, chờ ngắn, tối đa là KILL đúng PID đó.
stop_pid() {
    local pid="$1" i=0 st
    [ -n "$pid" ] || return 0
    if ! kill -0 "$pid" 2>/dev/null; then
        wait "$pid" 2>/dev/null || true
        return 0
    fi
    kill "$pid" 2>/dev/null || true
    while [ "$i" -lt 50 ]; do
        st="$(ps -o stat= -p "$pid" 2>/dev/null | tr -d '[:space:]')"
        case "$st" in
            '' | Z*) break ;;
        esac
        sleep 0.1
        i=$((i + 1))
    done
    if [ "$i" -ge 50 ]; then
        kill -9 "$pid" 2>/dev/null || true
    fi
    wait "$pid" 2>/dev/null || true
}

# OpenSBI đa nền tảng: $OPENSBI (nếu đặt ⇒ chỉ dùng đúng tệp đó), rồi các vị trí Linux/macOS.
find_opensbi() {
    local c qb prefix
    if [ -n "${OPENSBI:-}" ]; then
        [ -f "$OPENSBI" ] && {
            printf '%s\n' "$OPENSBI"
            return 0
        }
        return 1
    fi
    for c in \
        /opt/homebrew/share/qemu/opensbi-riscv64-generic-fw_dynamic.bin \
        /usr/local/share/qemu/opensbi-riscv64-generic-fw_dynamic.bin \
        /usr/share/qemu/opensbi-riscv64-generic-fw_dynamic.bin \
        /usr/share/qemu/opensbi-riscv64-virt-fw_dynamic.bin \
        /opt/local/share/qemu/opensbi-riscv64-generic-fw_dynamic.bin \
        /usr/lib/riscv64-linux-gnu/opensbi/generic/fw_dynamic.bin \
        /usr/lib/opensbi/generic/fw_dynamic.bin \
        /usr/share/opensbi/generic/firmware/fw_dynamic.bin; do
        [ -f "$c" ] && {
            printf '%s\n' "$c"
            return 0
        }
    done
    qb="$(command -v qemu-system-riscv64 2>/dev/null || true)"
    if [ -n "$qb" ]; then
        prefix="$(cd "$(dirname "$qb")/.." 2>/dev/null && pwd)"
        for c in \
            "$prefix/share/qemu/opensbi-riscv64-generic-fw_dynamic.bin" \
            "$prefix/share/qemu/opensbi-riscv64-virt-fw_dynamic.bin"; do
            [ -f "$c" ] && {
                printf '%s\n' "$c"
                return 0
            }
        done
    fi
    return 1
}

# ---------------------------------------------------------------- ca kiểm đỏ-trước
SC_N=0
SC_FAILS=0
sc_pass() {
    SC_N=$((SC_N + 1))
    printf 'ok %s - %s\n' "$SC_N" "$*"
}
sc_fail() {
    SC_N=$((SC_N + 1))
    SC_FAILS=$((SC_FAILS + 1))
    printf 'not ok %s - %s\n' "$SC_N" "$*"
}

# Chạy qua đúng cửa công khai `./bin/vifast ui os` (biến VIFAST_OS_* kế thừa cho tiến trình con).
run_ui_os() {
    ( cd "$ROOT" && bash "$ROOT/bin/vifast" ui os "$@" )
}

self_check() {
    local chk d1 d2 d3 note rc setup_rc name
    chk="$(mktemp -d "${TMPDIR:-/tmp}/uigw-os-check.XXXXXX")" || {
        warn "self-check: không tạo được thư mục tạm"
        return 2
    }
    CHECK_TMP="$chk"
    trap 'if [ -n "${CHECK_TMP:-}" ]; then rm -rf "$CHECK_TMP"; fi' EXIT INT TERM
    printf '# uigw-os self-check: thư mục tạm %s\n' "$chk"

    if [ ! -x "$FSUTIL" ]; then
        warn "self-check: không thấy vifast-fsutil ($FSUTIL) — build bằng 'cargo build --release -p vifast-fsutil' hoặc thêm --build"
        return 2
    fi
    if [ ! -f "$ELF_DIR/hello.elf" ]; then
        warn "self-check: không thấy $ELF_DIR/hello.elf — build ảnh product-all trước (--build)"
        return 2
    fi
    [ -f "$KBIN" ] || warn "self-check: thiếu ảnh kernel ($KBIN) — ca smoke sẽ ĐỎ"
    [ -x "$UIGW_BIN" ] || warn "self-check: thiếu $UIGW_BIN — ca smoke sẽ ĐỎ"

    # (1) Đĩa chưa có ⇒ smoke thật phải tạo + seed HELLO.ELF (và /motd.txt).
    d1="$chk/fresh.img"
    run_ui_os --smoke --disk "$d1" >"$chk/case1.out" 2>&1
    rc=$?
    if [ "$rc" -eq 0 ]; then
        setup_rc=0
        "$FSUTIL" stat "$d1" /hello.elf >/dev/null 2>&1 || setup_rc=1
        "$FSUTIL" get "$d1" /hello.elf >"$chk/hello.get" 2>/dev/null || setup_rc=1
        cmp -s "$chk/hello.get" "$ELF_DIR/hello.elf" || setup_rc=1
        "$FSUTIL" stat "$d1" /motd.txt >/dev/null 2>&1 || setup_rc=1
        for name in u1a.elf vishell.elf; do
            if [ -f "$ELF_DIR/$name" ]; then
                "$FSUTIL" get "$d1" "/$name" >"$chk/$name.get" 2>/dev/null || setup_rc=1
                cmp -s "$chk/$name.get" "$ELF_DIR/$name" || setup_rc=1
            fi
        done
        if [ "$setup_rc" -eq 0 ]; then
            sc_pass "đĩa mới: --smoke xanh + seed /hello.elf (đúng byte) + /motd.txt"
        else
            sc_fail "đĩa mới: smoke xanh nhưng thiếu seed /hello.elf|/motd.txt (hoặc sai byte)"
        fi
    else
        sc_fail "đĩa mới: --smoke thất bại (mã $rc)"
        tail -n 10 "$chk/case1.out" 2>/dev/null | sed 's/^/    /'
    fi

    # (2) Đĩa đã có /note.txt ⇒ chạy lại KHÔNG được format/ghi đè.
    d2="$chk/persist.img"
    note='KT-820 note: du lieu nguoi dung phai con nguyen'
    setup_rc=0
    dd if=/dev/zero of="$d2" bs=1024 count=8192 >/dev/null 2>&1 || setup_rc=1
    if [ "$setup_rc" -eq 0 ]; then
        "$FSUTIL" mkfs "$d2" >/dev/null 2>&1 || setup_rc=1
    fi
    if [ "$setup_rc" -eq 0 ]; then
        "$FSUTIL" put "$d2" /note.txt "$note" >/dev/null 2>&1 || setup_rc=1
    fi
    if [ "$setup_rc" -eq 0 ]; then
        "$FSUTIL" put-file "$d2" /hello.elf "$ELF_DIR/hello.elf" >/dev/null 2>&1 || setup_rc=1
    fi
    if [ "$setup_rc" -eq 0 ]; then
        "$FSUTIL" get "$d2" /note.txt >"$chk/note.before" 2>/dev/null || setup_rc=1
    fi
    if [ "$setup_rc" -ne 0 ]; then
        sc_fail "không dựng được đĩa có /note.txt bằng vifast-fsutil (mã $setup_rc)"
    else
        run_ui_os --smoke --disk "$d2" >"$chk/case2.out" 2>&1
        rc=$?
        if [ "$rc" -ne 0 ]; then
            sc_fail "đĩa cũ: --smoke lần 2 thất bại (mã $rc)"
            tail -n 10 "$chk/case2.out" 2>/dev/null | sed 's/^/    /'
        elif "$FSUTIL" get "$d2" /note.txt >"$chk/note.after" 2>/dev/null &&
            cmp -s "$chk/note.before" "$chk/note.after" &&
            "$FSUTIL" stat "$d2" /hello.elf >/dev/null 2>&1; then
            sc_pass "đĩa cũ: chạy lại giữ nguyên /note.txt (từng byte) + /hello.elf"
        else
            sc_fail "đĩa cũ: chạy lại LÀM MẤT/ĐỔI /note.txt (format/ghi đè đĩa người dùng?)"
        fi
    fi

    # (3) Thiếu ảnh kernel ⇒ fail-closed (exit ≠ 0), không được tạo đĩa.
    d3="$chk/missing-kernel.img"
    (
        export VIFAST_OS_KBIN_IMG="$chk/khong-co-kernel.bin"
        run_ui_os --smoke --disk "$d3"
    ) >"$chk/case3.out" 2>&1
    rc=$?
    if [ "$rc" -ne 0 ] && [ ! -e "$d3" ]; then
        sc_pass "thiếu ảnh kernel: fail-closed (mã $rc), không tạo đĩa"
    else
        sc_fail "thiếu ảnh kernel: phải fail-closed và không tạo đĩa (mã $rc)"
        tail -n 6 "$chk/case3.out" 2>/dev/null | sed 's/^/    /'
    fi

    # (4) Tham số --image lạ ⇒ fail-closed.
    run_ui_os --smoke --image khong-hop-le >"$chk/case4.out" 2>&1
    rc=$?
    if [ "$rc" -ne 0 ]; then
        sc_pass "--image lạ: bị từ chối (mã $rc)"
    else
        sc_fail "--image lạ: phải bị từ chối (mã 0)"
    fi

    if [ "$SC_FAILS" -eq 0 ]; then
        printf '# uigw-os self-check: PASS %s/%s\n' "$SC_N" "$SC_N"
        return 0
    fi
    printf '# uigw-os self-check: FAIL %s/%s phép kiểm đỏ\n' "$SC_FAILS" "$SC_N" >&2
    return 1
}

# ---------------------------------------------------------------- tham số
while [ $# -gt 0 ]; do
    case "$1" in
        --disk)
            [ $# -ge 2 ] || die "--disk cần <path>"
            DISK="$2"
            shift 2
            ;;
        --image)
            [ $# -ge 2 ] || die "--image cần product-all|product-general"
            IMAGE="$2"
            shift 2
            ;;
        --bind)
            [ $# -ge 2 ] || die "--bind cần <host:port>"
            BIND="$2"
            BIND_EXPLICIT=1
            shift 2
            ;;
        --serial-port)
            [ $# -ge 2 ] || die "--serial-port cần <p>"
            SERIAL_PORT="$2"
            SERIAL_EXPLICIT=1
            shift 2
            ;;
        --build) BUILD=1; shift ;;
        # **`KT-741`** (`DM-16`) — đường Files có cấu trúc tới `fsbridge` trong guest:
        # ảnh `product-general,fs-bridge` + hub `--fs-bridge` (chỉ `product-general`).
        --fs-bridge) FS_BRIDGE=1; shift ;;
        --no-seed) NO_SEED=1; shift ;;
        --smoke) SMOKE=1; shift ;;
        --self-check) SELF_CHECK=1; shift ;;
        -h | --help)
            usage
            exit 0
            ;;
        *)
            warn "tham số lạ: $1"
            usage >&2
            exit 2
            ;;
    esac
done

if [ "$SELF_CHECK" = 1 ]; then
    if [ "$SMOKE" = 1 ] || [ "$BUILD" = 1 ] || [ "$NO_SEED" = 1 ] || [ -n "$DISK" ] ||
        [ "$BIND_EXPLICIT" = 1 ] || [ "$SERIAL_EXPLICIT" = 1 ]; then
        die "--self-check không kết hợp với cờ khác"
    fi
    self_check
    exit $?
fi

# ---------------------------------------------------------------- kiểm tham số chéo
case "$IMAGE" in
    product-all | product-general) ;;
    *) die "--image phải là product-all|product-general (nhận: '$IMAGE')" ;;
esac
# **`KT-741`** — `fsbridge` là tiến trình ô 11 (chỉ bảng 12 ô của `profile-general`).
FEATURES="$IMAGE"
FS_BRIDGE_ARG=""
if [ "${FS_BRIDGE:-0}" = 1 ]; then
    [ "$IMAGE" = product-general ] || die "--fs-bridge chỉ dùng với --image product-general"
    FEATURES="$IMAGE,fs-bridge"
    FS_BRIDGE_ARG="--fs-bridge"
fi
if [ -n "$SERIAL_PORT" ]; then
    case "$SERIAL_PORT" in
        '' | *[!0-9]*) die "--serial-port phải là số 1..65535 (nhận: '$SERIAL_PORT')" ;;
    esac
    if [ "$SERIAL_PORT" -lt 1 ] || [ "$SERIAL_PORT" -gt 65535 ]; then
        die "--serial-port phải là số 1..65535 (nhận: '$SERIAL_PORT')"
    fi
    if port_open "$SERIAL_PORT"; then
        die "cổng serial $SERIAL_PORT đang bận — chọn --serial-port khác"
    fi
fi
# `--smoke` không nêu `--bind` ⇒ cổng web tạm (127.0.0.1:0) để nhiều smoke song song không đụng nhau.
if [ "$SMOKE" = 1 ] && [ "$BIND_EXPLICIT" = 0 ]; then
    BIND="127.0.0.1:0"
fi
# Đĩa mặc định (tương tác) là ./os.img; `--smoke` không có `--disk` dùng đĩa tạm bên dưới.
if [ -z "$DISK" ] && [ "$SMOKE" = 0 ]; then
    DISK="$PWD/os.img"
fi

if ! command -v cargo >/dev/null 2>&1 && [ -d "${HOME:-}/.cargo/bin" ]; then
    PATH="$HOME/.cargo/bin:$PATH"
    export PATH
fi

# ---------------------------------------------------------------- công cụ build/đĩa/tiến trình
# Cùng lệnh build với `tools/uigw-live.sh` (kernel/Cargo.toml + feature ảnh), thêm 2 binary host mà
# launcher cần: `vifast-fsutil` (release, cùng $TD) và `vifast-uigw` (debug, $HOST_TD).
build_all() {
    command -v cargo >/dev/null 2>&1 || die "--build cần cargo trong PATH (đã thử \$HOME/.cargo/bin)"
    printf '# uigw-os: build ảnh %s (kernel/Cargo.toml, target %s) …\n' "$IMAGE" "$TRIPLE"
    (
        cd "$ROOT/kernel" &&
            CARGO_TARGET_DIR="$TD" cargo build --release -p vifast-kbin-riscv64 \
                --target "$TRIPLE" --features "$FEATURES"
    ) || fatal "build ảnh $IMAGE FAIL"
    printf '# uigw-os: build vifast-fsutil (host, release) …\n'
    (
        cd "$ROOT" && CARGO_TARGET_DIR="$TD" cargo build --release -p vifast-fsutil
    ) || fatal "build vifast-fsutil FAIL"
    printf '# uigw-os: build vifast-uigw (host, debug) …\n'
    (
        cd "$ROOT" && CARGO_TARGET_DIR="$HOST_TD" cargo build -p vifast-uigw
    ) || fatal "build vifast-uigw FAIL"
}

# Đĩa chưa có: ảnh raw 8 MiB [TK] → mkfs → nối lại 8 MiB → seed ELF có sẵn + /motd.txt.
# Đĩa đã có: KHÔNG format, KHÔNG seed, KHÔNG đổi kích thước — giữ nguyên dữ liệu người dùng.
prepare_disk() {
    local size dir seeded name
    if [ -e "$DISK" ]; then
        [ -f "$DISK" ] || die "--disk $DISK tồn tại nhưng không phải tệp thường — từ chối format"
        size="$(wc -c <"$DISK" 2>/dev/null | tr -d ' ')"
        if [ -z "$size" ] || [ "$size" -le 0 ]; then
            die "--disk $DISK tồn tại nhưng rỗng — từ chối format lại; xoá tệp nếu muốn tạo đĩa mới"
        fi
        printf '# uigw-os: đĩa CÓ SẴN %s (%s byte) — KHÔNG format, KHÔNG seed (giữ dữ liệu người dùng)\n' \
            "$DISK" "$size"
        return 0
    fi
    dir="$(dirname "$DISK")"
    if [ ! -d "$dir" ]; then
        mkdir -p "$dir" || die "không tạo được thư mục cho đĩa: $dir"
    fi
    dd if=/dev/zero of="$DISK" bs=1024 count=8192 >/dev/null 2>&1 ||
        die "không tạo được ảnh raw 8 MiB: $DISK"
    "$FSUTIL" mkfs "$DISK" >/dev/null ||
        die "vifast-fsutil mkfs FAIL: $DISK"
    # `vifast-fsutil mkfs` tạo/đặt dài vùng FS 4 MiB (TOTAL_BLOCKS=8192 × BLOCK_SIZE=512) và
    # truncate tệp; nối thêm 4 MiB 0 để ảnh raw đúng 8 MiB [TK] (mount chấp nhận total ≤ capacity).
    dd if=/dev/zero of="$DISK" bs=512 seek=8192 count=8192 conv=notrunc >/dev/null 2>&1 ||
        die "không mở rộng được đĩa lên 8 MiB: $DISK"
    if [ "$NO_SEED" = 1 ]; then
        printf '# uigw-os: đĩa MỚI %s (8 MiB) — chỉ mkfs (--no-seed)\n' "$DISK"
        return 0
    fi
    seeded=0
    for name in hello.elf u1a.elf vishell.elf; do
        if [ -f "$ELF_DIR/$name" ]; then
            "$FSUTIL" put-file "$DISK" "/$name" "$ELF_DIR/$name" >/dev/null ||
                die "seed /$name FAIL (nguồn $ELF_DIR/$name)"
            seeded=$((seeded + 1))
            printf '# uigw-os: seed /%s\n' "$name"
        else
            printf '# uigw-os: bỏ qua /%s (không có %s)\n' "$name" "$ELF_DIR/$name"
        fi
    done
    "$FSUTIL" put "$DISK" /motd.txt "$MOTD" >/dev/null || die "seed /motd.txt FAIL"
    printf '# uigw-os: đĩa MỚI %s (8 MiB) — mkfs + seed %s ELF + /motd.txt\n' "$DISK" "$seeded"
}

dump_log() {
    local label="$1" file="$2"
    [ -s "$file" ] || return 0
    printf -- '--- %s (%s) ---\n' "$label" "$file" >&2
    tail -n 12 "$file" 2>/dev/null | sed 's/^/    /' >&2
}
dump_logs() {
    dump_log "qemu.log" "$STATE/qemu.log"
    dump_log "hub.err" "$STATE/hub.err"
    dump_log "console.log" "$STATE/console.log"
}

# Chờ shell U-mode in `shell>` trong log console; 0 = có, 1 = hết hạn, 2 = QEMU chết, 3 = hub chết.
wait_prompt() {
    local limit="$1" tries=0
    while [ "$tries" -lt "$limit" ]; do
        proc_alive "$QEMU_PID" || return 2
        proc_alive "$HUB_PID" || return 3
        if grep -aq 'shell>' "$STATE/console.log" 2>/dev/null; then
            return 0
        fi
        sleep 0.1
        tries=$((tries + 1))
    done
    return 1
}

STATE=""
STATE_OWNS=0
SMOKE_TMP=""
QEMU_PID=""
HUB_PID=""
cleanup() {
    # Chỉ kill đúng PID do script này tạo (AGENTS.md §7: cấm pkill toàn cục).
    if [ -n "${HUB_PID:-}" ]; then
        stop_pid "$HUB_PID"
        HUB_PID=""
    fi
    if [ -n "${QEMU_PID:-}" ]; then
        stop_pid "$QEMU_PID"
        QEMU_PID=""
    fi
    if [ "${STATE_OWNS:-0}" = 1 ] && [ -n "${STATE:-}" ] && [ -d "$STATE" ]; then
        rm -rf "$STATE"
    fi
    if [ -n "${SMOKE_TMP:-}" ] && [ -d "$SMOKE_TMP" ]; then
        rm -rf "$SMOKE_TMP"
    fi
}

# ---------------------------------------------------------------- preflight (fail-closed, chưa tạo đĩa)
QEMU_BIN="$(command -v qemu-system-riscv64 2>/dev/null || true)"
[ -n "$QEMU_BIN" ] || die "thiếu qemu-system-riscv64 trong PATH"
SBI="$(find_opensbi)" || die "không thấy OpenSBI fw_dynamic — đặt OPENSBI=… hoặc cài qemu-system-riscv64"

if [ "$BUILD" = 1 ]; then
    build_all
fi

[ -f "$KBIN" ] ||
    die "không thấy ảnh kernel $KBIN — chạy './bin/vifast ui os --build' (hoặc đặt VIFAST_OS_KBIN_IMG)"
[ -x "$UIGW_BIN" ] ||
    die "không thấy $UIGW_BIN — chạy 'cargo build -p vifast-uigw' (hoặc thêm --build)"
[ -x "$FSUTIL" ] ||
    die "không thấy $FSUTIL — chạy 'cargo build --release -p vifast-fsutil' (hoặc thêm --build)"
if [ "$SMOKE" = 1 ]; then
    command -v curl >/dev/null 2>&1 || die "thiếu curl (cần cho --smoke)"
fi

# ---------------------------------------------------------------- thư mục trạng thái + trap
if [ -n "${VIFAST_OS_LOG_DIR:-}" ]; then
    STATE="$VIFAST_OS_LOG_DIR"
    mkdir -p "$STATE" || die "không tạo được VIFAST_OS_LOG_DIR=$STATE"
    STATE_OWNS=0
else
    STATE="$(mktemp -d "${TMPDIR:-/tmp}/uigw-os.XXXXXX")" || die "không tạo được thư mục tạm"
    STATE_OWNS=1
fi

if [ "$SMOKE" = 1 ] && [ -z "$DISK" ]; then
    SMOKE_TMP="$(mktemp -d "${TMPDIR:-/tmp}/uigw-os-smoke.XXXXXX")" ||
        die "không tạo được thư mục đĩa tạm cho --smoke"
    DISK="$SMOKE_TMP/os-smoke.img"
fi
[ -n "$DISK" ] || die "không xác định được đường dẫn đĩa"

trap cleanup EXIT
trap 'exit 130' INT
trap 'exit 143' TERM

# ---------------------------------------------------------------- đĩa
prepare_disk

# ---------------------------------------------------------------- chọn cổng serial
if [ -z "$SERIAL_PORT" ]; then
    SERIAL_PORT="$(find_free_port)" ||
        die "không tìm được cổng TCP trống 47811..47843 — chọn --serial-port thủ công"
fi

# ---------------------------------------------------------------- QEMU nền (KHÔNG -no-reboot)
: >"$STATE/qemu.log"
"$QEMU_BIN" -machine virt,aia=none,aclint=on -bios "$SBI" -kernel "$KBIN" -display none \
    -serial "tcp:127.0.0.1:${SERIAL_PORT},server=on,wait=off" -cpu rv64 -m 128M -smp 1 \
    -drive "file=$DISK,if=none,id=d0,format=raw" -device virtio-blk-pci,drive=d0 \
    </dev/null >"$STATE/qemu.log" 2>&1 &
QEMU_PID=$!
printf '# uigw-os: qemu pid=%s ảnh=%s (%s) serial=tcp:127.0.0.1:%s\n' \
    "$QEMU_PID" "$(basename "$KBIN")" "$IMAGE" "$SERIAL_PORT"

tries=0
while [ "$tries" -lt 150 ]; do
    if ! proc_alive "$QEMU_PID"; then
        warn "QEMU thoát ngay sau khi khởi động"
        dump_logs
        exit 1
    fi
    if port_open "$SERIAL_PORT"; then
        break
    fi
    sleep 0.1
    tries=$((tries + 1))
done
if [ "$tries" -ge 150 ]; then
    warn "QEMU không mở cổng serial 127.0.0.1:$SERIAL_PORT sau 15s"
    dump_logs
    exit 1
fi

# ---------------------------------------------------------------- hub nền (HTTP/WebSocket + console)
: >"$STATE/hub.out"
: >"$STATE/hub.err"
"$UIGW_BIN" hub --bind "$BIND" --serial "tcp:127.0.0.1:${SERIAL_PORT}" \
    --ps-cmd 'ps\n' --ps-every-ms 1500 --ls-every-ms 2500 \
    --log "$STATE/console.log" --root 'ViFastOs OS' \
    $FS_BRIDGE_ARG \
    </dev/null >"$STATE/hub.out" 2>"$STATE/hub.err" &
HUB_PID=$!

ADDR=""
tries=0
while [ "$tries" -lt 150 ]; do
    if ! proc_alive "$HUB_PID"; then
        warn "vifast-uigw hub thoát khi khởi động (bind '$BIND' đang bận?)"
        dump_logs
        exit 1
    fi
    ADDR="$(sed -n 's/^vifast-uigw hub listening on http:\/\///p' "$STATE/hub.out" 2>/dev/null | head -1)"
    [ -n "$ADDR" ] && break
    sleep 0.1
    tries=$((tries + 1))
done
if [ -z "$ADDR" ]; then
    warn "hub không in địa chỉ listening (bind=$BIND)"
    dump_logs
    exit 1
fi
URL="http://$ADDR"
printf '# uigw-os: hub pid=%s — Web UI: %s\n' "$HUB_PID" "$URL"

# ---------------------------------------------------------------- --smoke
if [ "$SMOKE" = 1 ]; then
    health=""
    tries=0
    while [ "$tries" -lt 100 ]; do
        if health="$(curl -fsS --max-time 2 "$URL/health" 2>/dev/null)" &&
            printf '%s' "$health" | grep -q '"seq"'; then
            break
        fi
        health=""
        sleep 0.1
        tries=$((tries + 1))
    done
    if [ -z "$health" ]; then
        warn "smoke: GET $URL/health thất bại"
        dump_logs
        exit 1
    fi
    printf '# uigw-os: smoke: GET /health OK — %s\n' "$health"

    html=""
    tries=0
    while [ "$tries" -lt 50 ]; do
        if html="$(curl -fsS --max-time 2 "$URL/" 2>/dev/null)" &&
            printf '%s' "$html" | grep -qi '<html'; then
            break
        fi
        html=""
        sleep 0.1
        tries=$((tries + 1))
    done
    if [ -z "$html" ]; then
        warn "smoke: GET $URL/ thất bại (cần HTTP 200 + HTML)"
        dump_logs
        exit 1
    fi
    printf '# uigw-os: smoke: GET / OK (HTTP 200, HTML)\n'

    wait_prompt 300
    st=$?
    case "$st" in
        0) printf '# uigw-os: smoke: shell lên prompt shell> OK\n' ;;
        2)
            warn "smoke: QEMU thoát trước khi shell lên prompt"
            dump_logs
            exit 1
            ;;
        3)
            warn "smoke: hub thoát trước khi shell lên prompt"
            dump_logs
            exit 1
            ;;
        *)
            warn "smoke: shell không lên prompt 'shell>' trong 30s"
            dump_logs
            exit 1
            ;;
    esac
    printf '# uigw-os: SMOKE PASS (đĩa=%s ảnh=%s)\n' "$DISK" "$IMAGE"
    exit 0
fi

# ---------------------------------------------------------------- phiên tương tác
printf '# uigw-os: mở trình duyệt %s\n' "$URL"
printf '# uigw-os: đĩa bền: %s (giữ nguyên qua reboot; Ctrl+C để dừng)\n' "$DISK"
printf '# uigw-os: ảnh: %s — serial=tcp:127.0.0.1:%s; guest `shutdown` sẽ thoát sạch\n' \
    "$IMAGE" "$SERIAL_PORT"
if [ "$STATE_OWNS" = 0 ]; then
    printf '# uigw-os: log: %s/{qemu.log,hub.out,hub.err,console.log}\n' "$STATE"
fi
printf '# uigw-os: kiểm nhanh: ./bin/vifast ui os --smoke\n'

wait_prompt 300
st=$?
if [ "$st" -eq 0 ]; then
    printf '# uigw-os: shell đã lên prompt shell>\n'
elif [ "$st" -eq 1 ]; then
    printf '# uigw-os: chưa thấy shell> trong 30s — vẫn tiếp tục (browser vẫn phục vụ)\n'
elif [ "$st" -eq 2 ]; then
    warn "QEMU thoát trước khi shell lên prompt"
    dump_logs
    exit 1
else
    warn "hub thoát trước khi shell lên prompt"
    dump_logs
    exit 1
fi

while :; do
    if ! proc_alive "$QEMU_PID"; then
        break
    fi
    if ! proc_alive "$HUB_PID"; then
        warn "vifast-uigw hub thoát bất ngờ — dọn và thoát"
        dump_logs
        exit 1
    fi
    sleep 0.2
done
wait "$QEMU_PID"
qrc=$?
QEMU_PID=""
if [ "$qrc" -eq 0 ]; then
    printf '# uigw-os: guest shutdown ⇒ QEMU thoát mã 0 — dọn hub và thoát sạch\n'
    exit 0
fi
warn "QEMU thoát bất thường (mã $qrc)"
dump_logs
exit 1
