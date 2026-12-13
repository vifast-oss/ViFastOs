#!/usr/bin/env bash
# SPDX-License-Identifier: MIT OR Apache-2.0
# **KT-342** — runner ảnh **SẢN PHẨM** riscv64 hợp nhất: **một** boot làm **đồng thời**
# FS đọc/ghi (`ls`/`cat`/`write`), **driver `virtio-net` chạy hoàn toàn ở U-mode** (`netsrv`:
# DHCP/ifconfig/ping/`socket.vidl` ICMP+TCP/vòng phục vụ IPC — `KT-421c`) và `exec`
# (`run /hello.elf`) — **không** cần `ktest` (D2-08, D2-233, D2-243, D2-250).
#
# # Vì sao có runner riêng (không nhét vào `run.sh`)
#
# `run.sh`/`soak.sh` đo **ảnh sản phẩm tối thiểu** (boot + `# k3 halt`, TAP `1..1`) — đó là phép
# đo soak 1.000 boot. Ảnh **hợp nhất** (`--features product-all`) là đầu vào khác (FS + mạng +
# exec, cần `-drive` + `-netdev`, thời gian boot dài hơn), nên tách runner để **không** đổi một
# dòng nào của `run.sh`/`soak.sh`/`ktest.sh` (D2-109/D2-111: mỗi ảnh một ngưỡng, không nới trần).
#
# # Việc runner làm (theo thứ tự, fail-closed)
#
#   1. **Cổng đồ thị feature** (đột biến (i) của KT-342): build `--features product-all` và đòi
#      **không** crate nào trong đồ thị bật feature `ktest` (harness). Bật lại `net = ["ktest"]`
#      kiểu cũ ⇒ đỏ **trước khi boot tới marker**.
#   2. **Budget**: `budget.sh <ảnh> product` (trần I7 262.144 B, D2-72 Q5).
#   3. **D2-348 (G6, hai lớp)** — `tools/check-product-image.py <ảnh> <log boot>`:
#      **lớp CẤM** = 0 trong `strings -a` của ảnh (`# harness`, `not ok`, `# TAP `, `# ktest` +
#      kế hoạch TAP của suite `1..71`/`1..29`/`1..11`/`1..10`/`1..2`); **lớp BẮT BUỘC** = log boot
#      có **đúng một** `TAP version 13`, **đúng một** `ok 1 - k3 boot`, **đúng một**
#      `# k3 image=product`. Trace vận hành `# <subsystem>:` **không** bị cấm (D2-09) — đây là
#      định nghĩa **chặt hơn** phép đếm 4-marker cũ, không phải nới ngưỡng.
#   4. Boot **một** lần: `-drive` virtio-blk (FS bền) + `-netdev user`/virtio-net (netsrv), bơm
#      kịch bản qua UART **từ ngoài** (FIFO), chờ **evidence của khách** giữa các lệnh (không
#      `sleep` mù). Mọi dòng evidence phải xuất hiện **đúng** mẫu; thiếu bất kỳ dòng nào ⇒ đỏ.
#   5. **Ca âm** (chạy mặc định, không cờ):
#      - `--negative feature-graph`: bật `ktest` **thật** trên crate arch qua feature **tồn tại**
#        `vifast-plat-riscv64/ktest` (dòng `--features`) ⇒ cổng đồ thị **phải đỏ** và **nêu crate/
#        feature** (đột biến (i)). **`KT-679b`**: `cargo tree` lỗi (vd. feature không tồn tại) ⇒
#        **đỏ là LỖI CẤU HÌNH KIỂM**, **không** được tính là "bắt được ktest" — trước đây ca âm
#        dùng `mut-ktest-driver` (feature đã bị bỏ theo `KT-403` r2) nên xanh **nhờ lý do sai**.
#      - `--negative no-netsrv`: build `product-all,mut-no-netsrv` ⇒ boot lên nhưng `netsrv`
#        U-mode **không được chạy** ⇒ thiếu toàn bộ evidence `# net:` (đột biến (ii)).
#      - `--negative no-net`: **cùng** ảnh, KHÔNG có `-netdev` ⇒ đường mạng báo **có tên**
#        (`# product net: no device`), **không** PANIC, netsrv không nạp (`device=0`) — `KT-342a`
#        (`D2-249`); **`KT-439`** (`D2-304`): ảnh **không** NIC vẫn phải **có FS** — dòng
#        `# product fs: arena shared=probe untypeds=N max=6` (hoặc dòng **có tên**
#        `# product fs: no arena (reason=… untypeds=N max=6)` khi thật sự không cấp được), FS
#        chạy thật (`ls` + `run /hello.elf` từ FS) và boot **kết thúc sớm**, không watchdog 600 s.
#
# # **KT-679** — nguồn `vifast-fsutil` **không** hardcode `target/release`
#
# Runner dùng **cùng biến thư mục đích** như `product-general.sh`/`bench-fs.sh`/`nvme.sh`/
# `persist-umode.sh`: `TD="${CARGO_TARGET_DIR:-$V2_ROOT/kernel/target}"`, `FSUTIL_BIN="$TD/release/
# vifast-fsutil"`. Mọi bản dựng ở đây ghi `CARGO_TARGET_DIR="$TD"` ⇒ **đường kiểm == đường dựng**,
# không có chuyện dựng ngầm ở thư mục khác rồi kiểm ở `target/release`. Trước đây hardcode
# `<repo>/target/release` nên chạy với `CARGO_TARGET_DIR` khác sẽ `rc=2 "không thấy …
# /vifast-fsutil"` (đã gặp ở `KT-475b`/`KT-476c`). Thiếu tệp ⇒ `die` nêu **đường dẫn tuyệt đối**
# (fail-closed, fail-to-name); `--no-build` tắt mọi bản dựng để ca âm tái lập được.
#
# Dùng:
#   bash test/boot/product-riscv64.sh [--image <ảnh>] [--features <danh-sách>]
#                                        [--negative feature-graph|no-netsrv|no-net]
#                                        [--smp N] [--no-build] [--print-logdir] [--help]
#
# Exit: 0 = mọi phép kiểm/đúng ca âm; 1 = có phép kiểm đỏ; 2 = lỗi cấu hình/môi trường;
#       3 = TỪ CHỐI ĐO (máy đo đang giữ khoá — G1; hoặc KT-86/D2-125.3: log/ảnh không chứng minh
#           nguồn gốc).
set -u

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# shellcheck source=../../bin/lib/os-root.sh
. "$HERE/../../bin/lib/os-root.sh"
os_root_init "$HERE"
V2_ROOT="$OS_SRC"
REPO_ROOT="$OS_ROOT"
# shellcheck source=/dev/null
. "$HERE/lib/env.sh"
MANIFEST="$V2_ROOT/kernel/Cargo.toml"
BUDGET="$HERE/budget.sh"
# **KT-347** — seed ELF vào đĩa FS **trước** khi boot (exec đọc ELF từ FS, không nhúng).
# **KT-679** — thư mục đích **dùng chung** với mọi runner khác (một biến `$TD`, cùng nguồn
# `CARGO_TARGET_DIR`): không hardcode `target/release` nữa. Đường dẫn `FSUTIL_BIN` suy **từ** `$TD`
# và mọi bản dựng ghi `CARGO_TARGET_DIR="$TD"` ⇒ kiểm/dựng không thể lệch nhau.
TD="${CARGO_TARGET_DIR:-$V2_ROOT/kernel/target}"
FSUTIL_BIN="$TD/release/vifast-fsutil"
# KT-86 (D2-125.3): cổng danh tính bản dựng — một nguồn sự thật cho rev/dirty.
# shellcheck source=/dev/null
. "$HERE/build-rev.sh"
# **KT-408f (G1)** — bộ kiểm log thuần dùng chung (đường chạy thật **và** `--red-selftest`).
# shellcheck source=/dev/null
. "$HERE/lib/log-check.sh"
TARGET="riscv64gc-unknown-none-elf"
# **KT-679** — ảnh + ELF cũng suy từ **cùng** `$TD` (trước đây đã đúng nhưng viết lại biểu thức
# riêng ⇒ một nguồn duy nhất cho "thư mục đích", không thể lệch `FSUTIL_BIN`).
IMG_DIR="$TD/$TARGET/release"
# **KT-347** — ELF do `build.rs` xuất ra đường dẫn xác định để seed vào đĩa FS.
USER_ELFS="$IMG_DIR/user-elfs"
IMAGE=""
FEATURES="product-all"
SMP=1
NEG=""
# **KT-679** — `--no-build`: không dựng ảnh/`vifast-fsutil` (ca âm "thiếu tệp" tái lập được).
BUILD=1
# **KT-406** — `--scenario common`: kịch bản chung 3 arch (help/echo KT406/ps/exit) thay kịch bản
# FS/net/exec đầy đủ. Mặc định `full` = hành vi cũ (không đổi bất kỳ phép kiểm nào).
SCENARIO="full"
RED_SELFTEST=""
TIMEOUT_DS=400 # 40 s/boot (FS + DHCP/ARP + ping + exec; soak giữ 20 s cho ảnh tối thiểu)
READY_DS=200   # 20 s tới dấu `shell>` đầu tiên
LOGDIR="$(v2_env_logdir kt342-product KT342_LOGDIR)"

die() {
    echo "product-riscv64.sh: $*" >&2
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

# **KT-679b** — phân loại **thuần** (không chạy cargo) cho ca `feature-graph`: đặt **trước** cả
# `red_selftest()` và đường chạy thật để hai bên dùng **một** định nghĩa (trước đây ca âm xanh
# nhờ lý do sai vì mọi mã thoát != 0 đều bị tính là "bắt được ktest"). Chỉ "caught" khi rc=1
# **và** lý do nêu đúng crate/feature; mọi trường hợp khác (cargo lỗi, lý do lạ) là "config-error".
fg_case_verdict() { # $1 = rc của guard, $2 = FG_REASON ⇒ in caught | clean | config-error
    case "${1:-}" in
        0) printf 'clean\n' ;;
        1)
            case "${2:-}" in
                *'vifast-plat-riscv64 feature "ktest"'*) printf 'caught\n' ;;
                *) printf 'config-error\n' ;;
            esac
            ;;
        *) printf 'config-error\n' ;;
    esac
}
# **KT-679b** — dòng kết luận **thuần**: $1 = positive|negative, $2 = rc, $3 = lý do.
# In "ok <thông điệp>" | "bad <thông điệp>" — nơi gọi chỉ đếm good/bad.
fg_case_line() {
    local dir="${1:-}" rc="${2:-}" reason="${3:-}"
    case "$(fg_case_verdict "$rc" "$reason")" in
        clean)
            case "$dir" in
                negative) printf 'bad ca âm feature-graph: cargo tree SẠCH dù đã bật ktest thật (đột biến không có răng)\n' ;;
                *) printf "ok feature-graph: không crate nào bật 'ktest' (driver KHÔNG còn là điều kiện harness)\n" ;;
            esac
            ;;
        caught)
            case "$dir" in
                negative) printf 'ok feature-graph: ktest bị bắt — %s\n' "$reason" ;;
                *) printf 'bad feature-graph: đồ thị ảnh sản phẩm bật ktest — %s\n' "$reason" ;;
            esac
            ;;
        *)
            case "$dir" in
                negative) printf 'bad ca âm feature-graph: LỖI CẤU HÌNH KIỂM (cargo tree rc=%s: %s) — KHÔNG tính là bắt ktest\n' "$rc" "$reason" ;;
                *) printf 'bad feature-graph: LỖI CẤU HÌNH KIỂM (cargo tree rc=%s: %s)\n' "$rc" "$reason" ;;
            esac
            ;;
    esac
}

usage() {
    cat <<'EOF'
Dùng: bash test/boot/product-riscv64.sh [--image <ảnh>] [--features <ds>]
                                           [--negative feature-graph|no-netsrv|no-net]
                                           [--scenario full|common]
                                           [--smp N] [--no-build] [--red-selftest]
                                           [--print-logdir] [--help]

  --no-build      không dựng ảnh/`vifast-fsutil`; thiếu tệp ở `$TD` ⇒ **từ chối** (exit 2, nêu
                  đường dẫn tuyệt đối) — dùng để tái lập ca âm "thiếu tệp".
  --red-selftest  0 QEMU/0 build: validator chạy trên fixture log TỐT (phải xanh) và log HỎNG
                  (phải đỏ **đúng lý do**) — khuôn `hardening-max.sh`. Gồm ca âm **máy kiểm ảnh
                  G6** (D2-348) trên ảnh giả: `# harness`/kế hoạch suite ⇒ ĐỎ đúng mã.
EOF
}

while [ $# -gt 0 ]; do
    case "$1" in
        --image) IMAGE="${2:-}"; shift 2 ;;
        --features) FEATURES="${2:-}"; shift 2 ;;
        --negative) NEG="${2:-}"; shift 2 ;;
        --smp) SMP="${2:-}"; shift 2 ;;
        --scenario) SCENARIO="${2:-}"; shift 2 ;;
        --no-build) BUILD=0; shift ;;
        --red-selftest) RED_SELFTEST=1; shift ;;
        --print-logdir) echo "$LOGDIR"; exit 0 ;;
        -h | --help) usage; exit 0 ;;
        *) die "tham số lạ: $1" ;;
    esac
done
case "$SMP" in '' | *[!0-9]*) die "--smp phải là số" ;; esac
case "$NEG" in '' | feature-graph | no-netsrv | no-net) ;; *) die "--negative phải là feature-graph|no-netsrv|no-net" ;; esac
case "$SCENARIO" in full | common) ;; *) die "--scenario phải là full|common" ;; esac
# Đột biến (ii) là một **feature đột biến** của cùng crate: runner tự bật nó khi build, để ca âm
# tái lập được bằng **một** lệnh (không sửa tay Cargo.toml).
if [ "$NEG" = "no-netsrv" ]; then
    case ",$FEATURES," in
        *,mut-no-netsrv,*) ;;
        *) FEATURES="$FEATURES,mut-no-netsrv" ;;
    esac
fi
# **KT-697 (`D2-348`)** — máy kiểm **ảnh sản phẩm** theo định nghĩa G6 **hai lớp** (thay phép đếm
# 4-marker cũ). Tệp Python là **một nguồn** của định nghĩa; runner chỉ gọi, không chép danh sách.
# Bộ **23 tiền tố** D2-08 vẫn nguyên ở `test/boot/lib/harness-scan.sh` — D2-348 mục 3 **không**
# sửa bộ đó; nó chỉ **chia lớp** các chuỗi mà bộ đó từng đếm chung.
PY="$(command -v python3.12 || command -v python3.11 || command -v python3 || true)"
G6_CHECK="$V2_ROOT/tools/check-product-image.py"
# `g6_verdict <ảnh> <log boot>` — **thuần** kết luận, dùng chung cho đường chạy thật và ca âm:
# in `ok …` | `bad …` và trả rc 0/1 (không đếm CHECKS/FAILS để `--red-selftest` dùng được).
g6_verdict() {
    local img="${1:-}" blog="${2:-}" out rc
    if [ -z "${PY:-}" ]; then
        printf 'bad G6 (D2-348): không có python3 để chạy tools/check-product-image.py\n'
        return 1
    fi
    out="$("$PY" "$G6_CHECK" "$img" "$blog" 2>&1)"
    rc=$?
    if [ "$rc" -eq 0 ]; then
        printf 'ok G6 (D2-348): lớp CẤM = 0 + báo cáo boot đúng một — %s\n' \
            "$(printf '%s\n' "$out" | sed -n 's/^# check-product-image: //p' | head -1)"
        return 0
    fi
    printf 'bad G6 (D2-348): %s\n' "$(printf '%s' "$out" | tr '\n' ';' | sed 's/;$//')"
    return 1
}
# `g6_gate <ảnh> <log boot>` — một phép kiểm của runner (đếm CHECKS/FAILS, fail-closed).
g6_gate() {
    local line
    line="$(g6_verdict "$1" "$2")"
    case "$line" in
        ok\ *) good "${line#ok }" ;;
        bad\ *) bad "${line#bad }" ;;
        *) die "G6: kết luận lạ: $line" ;;
    esac
}
# **KT-406** — kịch bản **chung 3 arch** (một nguồn duy nhất, xem `lib/product-scenario.sh`).
. "$HERE/lib/product-scenario.sh"
# ---------------------------------------------------------------- **KT-408f (G1)** validator
# **Thuần** (không QEMU/không build): đường chạy thật đặt `PV_ON_OK=good`/`PV_ON_BAD=bad` để giữ
# nguyên từng dòng `ok N - …`; `--red-selftest` để trống ⇒ im lặng và tích `PV_REASON` cho ca âm.
check_log() { # $1 = log, $2 = nhóm (product|no-netsrv)
    local log="$1" group="${2:-product}"
    pv_reset
    pv_need "$log" "boot: image=product (kernel thật)" '^# k3 image=product '
    pv_need "$log" "boot: shell U-mode lên (cmds=…/ping/run)" '^# shell: up cmds=help(/[a-z]+)+$'
    # **`KT-420e`** (`D2-274` §2 Q3) — **một** `pv_need` cho probe PCI của ảnh sản phẩm:
    # U-mode tự map ECAM từ cap boot 2 MiB (ô 38) + `Frame.GetAddress` trả PA **thật** + quét
    # config space. QEMU `product` **không** có NVMe ⇒ `found=0` là kết quả hợp lệ; nhánh
    # `found=1` (máy có NVMe) kiểm thêm `bdf/vendor/class/bar0/ioas` của `pcidrv`.
    pv_need "$log" "pci: ECAM map + GetAddress PA thật + quét NVMe (cap boot 38/39)" \
        '^# pci: found=[01] (ecam=0x[0-9a-f]+ map=ok|bdf=0x[0-9a-f]+ vendor=0x[0-9a-f]+ class=0x[0-9a-f]+ bar0=0x[0-9a-f]+ ioas=[0-9]+ ecam=0x[0-9a-f]+ map=ok)$'
    pv_need "$log" "fs: volume virtio-blk thật (server U-mode)" '^# fs: medium=virtio-blk '
    pv_need "$log" "fs: ls đọc thư mục gốc" '^# shell: ls n=[0-9]+ path=/$'
    pv_need "$log" "fs: write + fsync" '^# shell: write /note\.txt bytes=5 sync=ok$'
    pv_need "$log" "fs: cat đọc lại đúng byte" '^# shell: cat ok bytes=5 first=hello$'
    # **KT-343** — 11 lệnh `deferred-K7` (D2-239): 5 FS + 3 meta; `run` ở đây, `runfs`/`exec`
    # kiểm ở boot riêng. Mỗi dòng evidence là một mục trong bảng 25/28.
    pv_need "$log" "fs: mkdir + xoá (thao tác lặp trả Exists 6)" '^# shell: mkdir path=/parity loi code=6$'
    pv_need "$log" "fs: mv đổi tên tệp" '^# shell: mv /parity/a\.txt -> /parity/b\.txt ok$'
    pv_need "$log" "fs: ln liên kết cứng" '^# shell: ln /parity/b\.txt -> /parity/c\.txt ok$'
    pv_need "$log" "fs: stat qua liên kết cứng (size=2)" '^# shell: stat path=/parity/c\.txt kind=1 size=2 ino=[0-9]+$'
    pv_need "$log" "fs: rm tệp + thư mục rỗng" '^# shell: rm path=/parity ok$'
    pv_need "$log" "fs: rm mục không có ⇒ NotFound 5" '^# shell: rm path=/parity loi code=5$'
    pv_need "$log" "fs: ln nguồn thiếu ⇒ NotFound 5" '^# shell: ln /khong -> /parity/x loi code=5$'
    pv_need "$log" "fs: mv nguồn thiếu ⇒ NotFound 5" '^# shell: mv /khong -> /parity/y loi code=5$'
    pv_need "$log" "fs: fsck sạch sau chuỗi thao tác" '^# shell: fsck ok$'
    pv_need "$log" "meta: uname ViFastOs riscv64 bootinfo-v3" '^# shell: uname ViFastOs riscv64 bootinfo-v3$'
    pv_need "$log" "meta: history in lệnh trước" '^# shell: history last=echo K343$'
    pv_need "$log" "meta: !! chạy lại lệnh trước" '^# shell: !! echo K343$'
    local n_echo
    n_echo="$(LC_ALL=C grep -a -c '^# shell: echo K343$' "$log" 2>/dev/null || true)"
    pv_item "meta: !! chạy lại thật (echo K343 ≥ 2 lần)" "$([ "${n_echo:-0}" -ge 2 ] && echo 0 || echo 1)"
    # **KT-345b** — ba lệnh cuối bảng 28: `free` (MemSvc), `df` (OP_STATFS), `loop` (LoopSvc).
    pv_need "$log" "mem: free in <free>/<total> KiB (số đo thật)" '^# shell: free [0-9]+/[0-9]+ KiB$'
    pv_need "$log" "fs: df khớp vùng dữ liệu (6/8162 trên đĩa 4 MiB)" '^# shell: df [0-9]+/[0-9]+ block$'
    if LC_ALL=C grep -aqE '^# fs: medium=.* used=([0-9]+) total=([0-9]+)' "$log"; then
        local fs_used fs_total
        fs_used="$(sed -n 's/^# fs: .* used=\([0-9]*\) total=\([0-9]*\).*/\1/p' "$log" | head -1)"
        fs_total="$(sed -n 's/^# fs: .* used=\([0-9]*\) total=\([0-9]*\).*/\2/p' "$log" | head -1)"
        pv_need "$log" "fs: df ${fs_used}/${fs_total} khớp dòng evidence của kernel (cùng nguồn số)" \
            "^# shell: df ${fs_used}/${fs_total} block\$"
    else
        pv_fail "fs: thiếu dòng '# fs: medium=… used= total='"
    fi
    pv_need "$log" "life: loop 6 LOOP OK (spawn/destroy TCB thật)" '^# shell: loop n=6 LOOP OK used=[0-9]+/[0-9]+$'
    local loop_used loop_before loop_after
    loop_used="$(LC_ALL=C grep -a -oE '^# shell: loop n=6 LOOP OK used=[0-9]+/[0-9]+$' "$log" 2>/dev/null | head -1 | sed 's/.*used=//')"
    loop_before="${loop_used%%/*}"
    loop_after="${loop_used##*/}"
    pv_item "life: loop không rò rỉ (used trước = sau = ${loop_before:-none})" \
        "$([ -n "$loop_used" ] && [ "$loop_before" = "$loop_after" ] && echo 0 || echo 1)"
    pv_need "$log" "exec: shell in run trước khi thay ảnh" '^# shell: run path=/hello\.elf$'
    # **KT-347** — ELF nạp **từ FS**: kernel in `src=fs bytes=<n>` (n > 0) thay `include_bytes!`.
    # **`KT-441`** (`D2-310`): trần tệp của `run` là kernel `MAX_ELF_BYTES = 63 KiB` (buffer
    # `.bss`) + shell `MAX_RUN_BYTES = 64 KiB`; `/hello.elf` ở đây là ảnh nhỏ cố định, còn **đo
    # ảnh > 40 KiB** (56 KiB thật chạy + 64 KiB bị `TooLarge` có tên) nằm ở `exec-budget.sh`
    # (cùng ảnh sản phẩm — không nhân đôi boot ở runner này).
    pv_need "$log" "exec: ELF đọc từ FS (src=fs bytes>0)" '^# product exec: path=/hello\.elf src=fs bytes=[1-9][0-9]* '
    if [ "$group" = "product" ]; then
        # **`KT-421c`** (`D2-271` mục 3) — toàn bộ đường mạng nay là **driver + ngăn xếp +
        # `socket.vidl` ở U-mode** (`netsrv_qemu.elf`, `vifast-netsrv`). Kernel chỉ còn **gán
        # BAR** (`pci::init_for`, firmware-less `rv`) + **cấp 5 cap boot** (`proc_net.rs`). Mỗi
        # dòng dưới đây do chính U-mode in (`D2-08`: ảnh sản phẩm **không** có TAP/harness).
        # **`KT-682`** — `dev_pa` của rig là PA nhãn **runtime** của BAR: với virtio-net
        # hiện đại (BAR `Memory64`, QEMU virt) = `pci_mmio64` từ DTB + 2 leaf 2 MiB =
        # `0x4_0040_0000`; hằng 32-bit cũ `0x4040_0000` không còn đúng. Dòng ngay dưới
        # kiểm **chéo** với dòng `# pci:` do kernel in (BAR thật đã gán), không chỉ so hằng.
        pv_need "$log" "net: kernel cấp rig U-mode (5 cap + vspace)" \
            '^# product net: u-mode rig ram_untyped=8MiB dev_pa=0x400400000 ecam=0x30000000 tcb=[0-9]+$'
        pv_need "$log" "net: BAR runtime khớp PA nhãn rig (KT-682)" \
            '^# pci: mmio64=0x400000000 source=dtb size=0x400000000 bar=0x400400000 kind=mem64 status=assigned$'
        pv_need "$log" "net: U-mode tìm thấy virtio-net + MAC thật" \
            '^# net: device mac=([0-9a-f]{2}:){5}[0-9a-f]{2} ioas=(18|[0-9]+) tx_good=[0-9]+$'
        pv_need "$log" "net: DHCP slirp thật (ip/gw/mask/dns/lease)" \
            '^# net: dhcp ip=10\.0\.2\.15 gw=10\.0\.2\.2 mask=255\.255\.255\.0 dns=10\.0\.2\.3 server=10\.0\.2\.2 prefix=24 lease_s=[0-9]+ attempts=[0-9]+$'
        pv_need "$log" "net: ifconfig state=up" \
            '^# net: ifconfig ip=10\.0\.2\.15 gw=10\.0\.2\.2 mask=255\.255\.255\.0 prefix=24 state=up$'
        pv_need "$log" "net: ICMP ping gateway thật (echo của slirp)" \
            '^# net: ping 10\.0\.2\.2 ok n=[1-9][0-9]* sent=[1-9][0-9]* rtt_ms=[0-9]+$'
        pv_need "$log" "net: socket.vidl ICMP qua handle (5 method OK)" \
            '^# net: socket icmp open=0 connect=0 send=0 recv=0 close=0$'
        pv_need "$log" "net: TCP bắt tay thật tới host:45678 + hai chiều" \
            '^# net: tcp connect 10\.0\.2\.2:45678 state=established recv=[1-9][0-9]* send=[1-9][0-9]* close=0$'
        pv_need "$log" "net: vòng phục vụ IPC Recv→handle→Send (served≥1)" \
            '^# net: serve turns=[0-9]+ served=[1-9][0-9]* send_err=0 recv_err=14 sessions=[1-9][0-9]* daemon=1$'
        pv_need "$log" "net: tổng kết driver U-mode" \
            '^# net: done mac_ok=1 dhcp_ok=1 ping_ok=1 socket_ok=1$'
        pv_need "$log" "net: netsrv U-mode thoát sạch (Exit 0)" \
            '^# product halt net: u-mode_exit=0 device=1 ran=1$'
    fi
    pv_need "$log" "exec: bảng ảnh + exec nguyên tử" '^# product exec: path=/hello\.elf .*check=1$'
    pv_need "$log" "exec: ảnh đích chạy thật (RUN OK)" '^RUN OK$'
    pv_need "$log" "exec: dấu evidence của ảnh đích" '^# hello: run ok$'
    # **`Q-4`** — argv/argc qua vùng IPC buffer (0 đổi ABI): shell in số đối số **nó gửi**,
    # ảnh đích in số đối số **nó đọc được** từ khối argv ⇒ hai đầu khớp mới xanh.
    pv_need "$log" "exec: shell gửi 2 đối số (EXEC_ARGS)" '^# shell: run args n=2$'
    pv_need "$log" "exec: ảnh đích đọc đúng argv (n=2 a=a b=b)" '^# hello: argv n=2 a=a b=b$'
    pv_need "$log" "halt: shell_exit=0 (thoát sạch)" '^# product halt: shell_exit=0 '
    if [ "$group" = "product" ]; then
        pv_need "$log" "halt: execs=1" '^# product halt exec: execs=1$'
    fi
    # Bất biến âm: không PANIC, không `not ok`, đúng một smoke `ok 1 - k3 boot`.
    pv_absent "$log" "log: không PANIC" '^PANIC'
    pv_absent "$log" "log: không 'not ok'" '^not ok'
    pv_count_eq "$log" "log: đúng một 'ok 1 - k3 boot'" '^ok 1 - k3 boot$' 1
    pv_result
}

# ---------------------------------------------------------------- điều khiển boot (đường chạy thật)
# Validator **chỉ đọc log** (để `--red-selftest` chạy 0 QEMU); phần mở QEMU nằm ở đây.
boot_alias() { # <verb>
    ALIAS_LOG="$LOGDIR/kt343-alias-$1.log"
    boot_and_feed "$ALIAS_LOG" 1 "$1" 0 || true
}
boot_rt() {
    RT_LOG="$LOGDIR/kt347-u1a.log"
    boot_and_feed "$RT_LOG" 1 "run" 0 "/u1a.elf" || true
}
boot_negative_groups() {
    NEG_LOG="$LOGDIR/kt343-negative-groups.log"
    boot_and_feed "$NEG_LOG" 1 run neg || true
}

# ---------------------------------------------------------------- **KT-343** runfs/exec
# Mỗi lệnh `exec` **thay ảnh** shell nên không thể chạy chung một boot; hai boot ngắn kiểm hai bí
# danh còn lại (`run` đã chạy ở boot chính). Bằng chứng: dòng `# shell: <verb> path=/hello.elf`
# (shell in **trước** khi kernel thay ảnh) + `# product exec: … check=1` + `# hello: run ok`.
check_exec_alias() { # $1 = verb (runfs|exec)
    local verb="$1"
    pv_reset
    pv_need "$ALIAS_LOG" "alias($verb): shell nhận lệnh" "^# shell: $verb path=/hello\\.elf\$"
    pv_need "$ALIAS_LOG" "alias($verb): kernel exec nguyên tử" '^# product exec: path=/hello\.elf .*check=1$'
    pv_need "$ALIAS_LOG" "alias($verb): ảnh đích chạy thật (RUN OK)" '^RUN OK$'
    pv_need "$ALIAS_LOG" "alias($verb): halt sạch" '^# product halt: shell_exit=0 '
    pv_result
}

# ---------------------------------------------------------------- **KT-347 (U1a)** `run /u1a.elf`
# Một boot riêng: `exec` **thay ảnh** shell nên không chạy chung được. Bằng chứng: kernel nạp
# `u1a.elf` **từ FS** (`src=fs bytes=n`) rồi chương trình `vifast-rt` chạy U-mode, in số đo alloc
# thật (`Vec`/`String` qua arena 8 KiB) và `Exit(0)` ⇒ halt sạch. Không TAP (D2-08).
check_rt() {
    local rlog="$RT_LOG"
    pv_reset
    pv_need "$rlog" "u1a: exec nạp u1a.elf từ FS (src=fs bytes>0)" '^# product exec: path=/u1a\.elf src=fs bytes=[1-9][0-9]* '
    pv_need "$rlog" "u1a: vifast-rt U-mode chạy, in arena" '^# u1a: rt up heap_bytes=8192$'
    pv_need "$rlog" "u1a: Vec cấp phát qua arena" '^# u1a: vec n=16 sum=376$'
    pv_need "$rlog" "u1a: String + format qua alloc" '^# u1a: alloc-string:376$'
    pv_need "$rlog" "u1a: heap used>0 (alloc thật, không hằng)" '^# u1a: heap used=[1-9][0-9]*/8192$'
    # **`KT-420d`** — nguồn heap phải là **Frame thật** (2 khung 4 KiB), không phải mảng tĩnh, và
    # `heap_bytes` giữ đúng 8192 (PA (a) `D2-269`). Đây là dòng `announce_source()` in từ `entry()`.
    pv_need "$rlog" "u1a: heap src=frame frames=2" '^# u1a: heap src=frame frames=2$'
    pv_need "$rlog" "u1a: halt sạch sau rt (shell_exit=0)" '^# product halt: shell_exit=0 '
    pv_absent "$rlog" "u1a: không alloc fail" '^# u1a: alloc fail'
    pv_absent "$rlog" "u1a: không panic trong rt" '^# u1a: panic'
    # **`KT-420d` (D2-101)** — quét **ELF thật** đã seed vào FS: 0 lệnh đặc quyền. Trước đây cổng chỉ
    # chạy `objdump-no-privileged.sh --selftest` nên hồi quy "lọt csrr/sret vào U-mode" không bị bắt.
    # Ở `--red-selftest` không có ELF thật (0 build) ⇒ bỏ qua phép quét này để fixture thuần log vẫn xanh;
    # đường chạy thật (T1/T2) **luôn** có `user-elfs/u1a.elf` do `build.rs` xuất.
    if [ "$RED_SELFTEST" != "1" ]; then
        local u1a_elf="$USER_ELFS/u1a.elf"
        if [ -f "$u1a_elf" ] && bash "$V2_ROOT/user/rt/tests/objdump-no-privileged.sh" "$u1a_elf" >/dev/null 2>&1; then
            pv_pass "u1a: ELF thật 0 lệnh đặc quyền (D2-101)"
        else
            pv_fail "u1a: ELF thật có lệnh đặc quyền hoặc thiếu tệp ($u1a_elf)"
        fi
    fi
    pv_result
}

# ---------------------------------------------------------------- **KT-343** ca âm từng nhóm
check_negative_groups() {
    local nlog="$NEG_LOG"
    pv_reset
    pv_need "$nlog" "âm meta: history chưa có lệnh ⇒ last rỗng" '^# shell: history last=$'
    pv_need "$nlog" "âm meta: !! chưa có lệnh ⇒ none" '^# shell: !! none$'
    pv_need "$nlog" "âm exec: run đường dẫn lạ ⇒ err có mã" '^# shell: run err=[0-9]+$'
    pv_need "$nlog" "âm exec: runfs đường dẫn lạ ⇒ err có mã" '^# shell: runfs err=[0-9]+$'
    pv_need "$nlog" "âm exec: exec đường dẫn lạ ⇒ err có mã" '^# shell: exec err=[0-9]+$'
    pv_need "$nlog" "âm exec: shell còn sống, chạy ảnh tốt + halt" '^# product halt: shell_exit=0 '
    # **`Q-4`** — `run /hello.elf` **không** đối số ⇒ khối argv có `argc = 0`.
    pv_need "$nlog" "exec: không đối số ⇒ ảnh đích đọc argc=0" '^# hello: argv n=0$'
    pv_absent "$nlog" "âm nhóm: không PANIC" '^PANIC'
    pv_result
}

# ---------------------------------------------------------------- fixture cho `--red-selftest`
# Log **tốt** viết tay (không sinh từ validator) cho nhóm `product`: đủ mọi mẫu `check_log` đòi.
riscv64_good_log() { # <tệp>
    cat >"$1" <<'LOG'
TAP version 13
1..1
ok 1 - k3 boot
# k3 image=product kernel=1
# shell: up cmds=help/echo/ps/exit/run
# fs: medium=virtio-blk used=6 total=8162
# shell: ls n=5 path=/
# shell: write /note.txt bytes=5 sync=ok
# shell: cat ok bytes=5 first=hello
# shell: mkdir path=/parity ok
# shell: mkdir path=/parity loi code=6
# shell: write /parity/a.txt bytes=2 sync=ok
# shell: mv /parity/a.txt -> /parity/b.txt ok
# shell: ln /parity/b.txt -> /parity/c.txt ok
# shell: stat path=/parity/c.txt kind=1 size=2 ino=42
# shell: rm path=/parity/c.txt ok
# shell: rm path=/parity/b.txt ok
# shell: rm path=/parity ok
# shell: rm path=/parity loi code=5
# shell: ln /khong -> /parity/x loi code=5
# shell: mv /khong -> /parity/y loi code=5
# shell: fsck ok
# shell: uname ViFastOs riscv64 bootinfo-v3
# shell: echo K343
# shell: echo K343
# shell: history last=echo K343
# shell: !! echo K343
# shell: free 6000/8192 KiB
# shell: df 6/8162 block
# shell: loop n=6 LOOP OK used=3/3
# shell: run path=/hello.elf
# shell: run args n=2
# product exec: path=/hello.elf src=fs bytes=516 check=1
RUN OK
# hello: run ok
# hello: argv n=2 a=a b=b
# pci: found=0 ecam=0x30000000 map=ok
# pci: mmio64=0x400000000 source=dtb size=0x400000000 bar=0x400400000 kind=mem64 status=assigned
# product net: u-mode rig ram_untyped=8MiB dev_pa=0x400400000 ecam=0x30000000 tcb=102
# net: device mac=52:54:00:12:34:56 ioas=18 tx_good=0
# net: device ecam_pa=0x30000000 mac_ok=1 tx_frames=0 rx_frames=0 errors=0
# net: dhcp ip=10.0.2.15 gw=10.0.2.2 mask=255.255.255.0 dns=10.0.2.3 server=10.0.2.2 prefix=24 lease_s=86400 attempts=2
# net: ifconfig ip=10.0.2.15 gw=10.0.2.2 mask=255.255.255.0 prefix=24 state=up
# net: ping 10.0.2.2 ok n=1 sent=1 rtt_ms=226
# net: socket icmp open=0 connect=0 send=0 recv=0 close=0
# net: tcp connect 10.0.2.2:45678 state=established recv=13 send=15 close=0
# net: serve turns=8 served=1 send_err=0 recv_err=14 sessions=1 daemon=1
# net: done mac_ok=1 dhcp_ok=1 ping_ok=1 socket_ok=1
# product halt exec: execs=1
LOG
    # Dòng `# product halt …` trong log thật còn field sau dấu cách cuối ⇒ in bằng `printf` để
    # **giữ** dấu cách đó (heredoc của một số công cụ soạn thảo cắt trailing space).
    printf '# product halt net: u-mode_exit=0 device=1 ran=1\n# product halt: shell_exit=0 \n' >>"$1"
}

red_selftest() {
    local tmp ca=0 fails=0
    tmp="$(mktemp -d "${TMPDIR:-/tmp}/product-rv-selftest.XXXXXX")" || return 2
    _ok() { ca=$((ca + 1)); echo "ok $ca - $1"; }
    _bad() { ca=$((ca + 1)); fails=$((fails + 1)); echo "not ok $ca - $1"; }
    PV_ON_OK=""
    PV_ON_BAD=""
    riscv64_good_log "$tmp/good.log"
    if check_log "$tmp/good.log" product; then
        _ok "dương: log tốt nhóm product ⇒ XANH (validator không đỏ oan)"
    else
        _bad "dương: log tốt bị ĐỎ oan — $PV_REASON"
    fi
    mk() { # <tên> <biểu thức sed> <lý-do-kỳ-vọng>
        local log="$tmp/$1.log"
        sed "$2" "$tmp/good.log" >"$log" 2>/dev/null
        if check_log "$log" product; then
            _bad "âm ($1): log hỏng mà validator vẫn XANH"
        elif printf '%s' "$PV_REASON" | grep -qF -- "$3"; then
            _ok "âm ($1): ĐỎ đúng lý do — $PV_REASON"
        else
            _bad "âm ($1): ĐỎ nhưng lý do SAI: $PV_REASON"
        fi
    }
    mk 'thieu-k3' '/^# k3 image=product /d' 'boot: image=product'
    mk 'fs-medium-sai' 's/medium=virtio-blk /medium=none /' 'fs: volume virtio-blk'
    mk 'mkdir-code' 's/^# shell: mkdir path=\/parity loi code=6$/# shell: mkdir path=\/parity loi code=5/' 'fs: mkdir'
    mk 'stat-size' 's/size=2 ino=42/size=3 ino=42/' 'fs: stat qua liên kết cứng'
    mk 'df-lech-kernel' 's/^# shell: df 6\/8162 block$/# shell: df 7\/8162 block/' 'fs: df 6/8162'
    mk 'loop-ro-ri' 's/^# shell: loop n=6 LOOP OK used=3\/3$/# shell: loop n=6 LOOP OK used=3\/4/' 'life: loop không rò rỉ'
    mk 'exec-src-kernel' 's/src=fs bytes=516/src=kernel bytes=516/' 'exec: ELF đọc từ FS'
    mk 'thieu-dhcp' '/^# net: dhcp /d' 'net: DHCP'
    mk 'tcp-khong-bat-tay' 's/state=established recv=13 send=15/state=closed recv=0 send=0/' 'net: TCP bắt tay'
    mk 'ipc-served-0' 's/served=1 send_err=0/served=0 send_err=5/' 'net: vòng phục vụ IPC'
    mk 'thieu-ok1' '/^ok 1 - k3 boot$/d' "log: đúng một 'ok 1 - k3 boot'"
    mk 'co-not-ok' 's/^# product halt exec: execs=1$/not ok 9 - gia\n# product halt exec: execs=1/' "log: không 'not ok'"
    mk 'co-panic' 's/^# product halt exec: execs=1$/PANIC: gia\n# product halt exec: execs=1/' 'log: không PANIC'
    mk 'thieu-execs' '/^# product halt exec: execs=1$/d' 'halt: execs=1'

    # Nhóm `no-netsrv`: cùng log nhưng **không** có đường mạng — validator nhóm đó vẫn phải xanh.
    sed '/^# net: /d; /^# product net: u-mode rig /d; /^# product halt net:/d' \
        "$tmp/good.log" >"$tmp/no-netsrv.log"
    if check_log "$tmp/no-netsrv.log" no-netsrv; then
        _ok "dương: nhóm no-netsrv (không dòng mạng) ⇒ XANH"
    else
        _bad "dương: nhóm no-netsrv bị ĐỎ oan — $PV_REASON"
    fi

    # `check_exec_alias`: log tối thiểu + ca âm bỏ dòng evidence.
    cat >"$tmp/alias.log" <<'LOG'
# shell: runfs path=/hello.elf
# product exec: path=/hello.elf src=fs bytes=516 check=1
RUN OK
LOG
    printf '# product halt: shell_exit=0 \n' >>"$tmp/alias.log"
    ALIAS_LOG="$tmp/alias.log"
    if check_exec_alias runfs; then
        _ok "dương: alias(runfs) log tốt ⇒ XANH"
    else
        _bad "dương: alias(runfs) bị ĐỎ oan — $PV_REASON"
    fi
    sed '/^# shell: runfs path=/d' "$tmp/alias.log" >"$tmp/alias-bad.log"
    ALIAS_LOG="$tmp/alias-bad.log"
    if check_exec_alias runfs; then
        _bad "âm (alias-thieu-lenh): bỏ dòng shell mà vẫn XANH"
    elif printf '%s' "$PV_REASON" | grep -qF 'alias(runfs): shell nhận lệnh'; then
        _ok "âm (alias-thieu-lenh): ĐỎ đúng lý do — $PV_REASON"
    else
        _bad "âm (alias-thieu-lenh): ĐỎ nhưng lý do SAI: $PV_REASON"
    fi

    # `check_rt`.
    cat >"$tmp/rt.log" <<'LOG'
# u1a: heap src=frame frames=2
# u1a: rt up heap_bytes=8192
# u1a: vec n=16 sum=376
# u1a: alloc-string:376
# u1a: heap used=1234/8192
# u1a: rt done
LOG
    # `src=fs bytes=777 ` cần dấu cách cuối; `# product halt: shell_exit=0 ` cũng vậy.
    printf '# product exec: path=/u1a.elf src=fs bytes=777 \n' >>"$tmp/rt.log"
    printf '# product halt: shell_exit=0 \n' >>"$tmp/rt.log"
    RT_LOG="$tmp/rt.log"
    if check_rt; then
        _ok "dương: rt log tốt ⇒ XANH"
    else
        _bad "dương: rt log tốt bị ĐỎ oan — $PV_REASON"
    fi
    sed 's/^# u1a: rt done$/# u1a: rt done\n# u1a: panic/' "$tmp/rt.log" >"$tmp/rt-bad.log"
    RT_LOG="$tmp/rt-bad.log"
    if check_rt; then
        _bad "âm (rt-panic): có panic mà vẫn XANH"
    elif printf '%s' "$PV_REASON" | grep -qF 'u1a: không panic'; then
        _ok "âm (rt-panic): ĐỎ đúng lý do — $PV_REASON"
    else
        _bad "âm (rt-panic): ĐỎ nhưng lý do SAI: $PV_REASON"
    fi

    # `check_negative_groups`.
    cat >"$tmp/neg.log" <<'LOG'
# shell: history last=
# shell: !! none
# shell: run err=2
# shell: runfs err=2
# shell: exec err=2
# hello: argv n=0
LOG
    printf '# product halt: shell_exit=0 \n' >>"$tmp/neg.log"
    NEG_LOG="$tmp/neg.log"
    if check_negative_groups; then
        _ok "dương: ca âm nhóm log tốt ⇒ XANH"
    else
        _bad "dương: ca âm nhóm log tốt bị ĐỎ oan — $PV_REASON"
    fi
    sed 's/^# shell: !! none$/# shell: !! echo K343/' "$tmp/neg.log" >"$tmp/neg-bad.log"
    NEG_LOG="$tmp/neg-bad.log"
    if check_negative_groups; then
        _bad "âm (neg-none): !! chạy lại mà vẫn XANH"
    elif printf '%s' "$PV_REASON" | grep -qF 'âm meta: !! chưa có lệnh'; then
        _ok "âm (neg-none): ĐỎ đúng lý do — $PV_REASON"
    else
        _bad "âm (neg-none): ĐỎ nhưng lý do SAI: $PV_REASON"
    fi

    # **KT-679b** — ca feature-graph **có răng**, chứng minh **cả hai chiều** bằng cùng hàm phân
    # loại mà đường chạy thật dùng: (i) cargo tree lỗi (feature không tồn tại) ⇒ **ĐỎ "LỖI CẤU
    # HÌNH KIỂM"**, tuyệt đối **không** được tính là "bắt được ktest" (đây là lỗi cũ: xanh-sai);
    # (ii) chỉ khi đồ thị **thật sự** có `vifast-plat-riscv64 feature "ktest"` mới là "bắt được"
    # (ĐỎ đúng, thông điệp **nêu crate/feature**). Đường chạy thật chứng minh lại end-to-end ở
    # `--negative feature-graph` (cargo thật) và `FG_MUT_FEATURES=…` cho nhánh lỗi cấu hình.
    local fg_v fg_l
    fg_v="$(fg_case_verdict 101 "error: the package 'vifast-kbin-riscv64' does not contain this feature: mut-ktest-driver")"
    if [ "$fg_v" = "config-error" ]; then
        _ok "feature-graph: cargo tree lỗi (feature không tồn tại) ⇒ 'config-error' (ĐỎ, KHÔNG tính bắt ktest)"
    else
        _bad "feature-graph: cargo tree lỗi phải 'config-error', được '$fg_v'"
    fi
    fg_v="$(fg_case_verdict 1 '├── vifast-plat-riscv64 feature "ktest" (command-line)')"
    if [ "$fg_v" = "caught" ]; then
        _ok "feature-graph: rc=1 + lý do nêu crate/feature ⇒ 'caught' (đột biến có răng)"
    else
        _bad "feature-graph: rc=1 + lý do đúng phải 'caught', được '$fg_v'"
    fi
    fg_v="$(fg_case_verdict 1 'boom')"
    if [ "$fg_v" = "config-error" ]; then
        _ok "feature-graph: rc=1 nhưng lý do KHÔNG nêu crate/feature ⇒ 'config-error' (không nhận nhầm)"
    else
        _bad "feature-graph: rc=1 lý do lạ phải 'config-error', được '$fg_v'"
    fi
    fg_v="$(fg_case_verdict 0 '')"
    if [ "$fg_v" = "clean" ]; then
        _ok "feature-graph: rc=0 ⇒ 'clean'"
    else
        _bad "feature-graph: rc=0 phải 'clean', được '$fg_v'"
    fi
    fg_l="$(fg_case_line negative 101 "error: the package 'vifast-kbin-riscv64' does not contain this feature: mut-ktest-driver")"
    case "$fg_l" in
        bad*'LỖI CẤU HÌNH KIỂM'*'does not contain this feature'*)
            _ok "ca âm feature-graph (trước là xanh-sai): cargo lỗi ⇒ ĐỎ đúng 'LỖI CẤU HÌNH KIỂM'" ;;
        *) _bad "ca âm feature-graph: cargo lỗi phải ĐỎ 'LỖI CẤU HÌNH KIỂM', được [$fg_l]" ;;
    esac
    fg_l="$(fg_case_line negative 1 'vifast-plat-riscv64 feature "ktest" (command-line)')"
    case "$fg_l" in
        ok*'vifast-plat-riscv64 feature "ktest"'*)
            _ok "ca âm feature-graph: đồ thị bật ktest thật ⇒ XANH kèm tên crate/feature (bắt đúng)" ;;
        *) _bad "ca âm feature-graph: ktest thật phải XANH kèm crate/feature, được [$fg_l]" ;;
    esac
    fg_l="$(fg_case_line positive 0 '')"
    case "$fg_l" in
        ok*) _ok "dương feature-graph: đồ thị sạch ⇒ XANH" ;;
        *) _bad "dương feature-graph: đồ thị sạch phải XANH, được [$fg_l]" ;;
    esac
    fg_l="$(fg_case_line positive 1 'vifast-plat-riscv64 feature "ktest" (command-line)')"
    case "$fg_l" in
        bad*'bật ktest'*) _ok "dương feature-graph: ảnh sản phẩm bật ktest ⇒ ĐỎ" ;;
        *) _bad "dương feature-graph: ảnh sản phẩm bật ktest phải ĐỎ, được [$fg_l]" ;;
    esac
    # **KT-697 (`D2-348`)** — máy kiểm ảnh G6 trên **ảnh giả** (0 build/0 QEMU): ca dương chứng
    # minh trace `# <subsystem>:` KHÔNG bị cấm; ca âm `# harness` và ca âm kế hoạch TAP của suite
    # chứng minh lớp CẤM có răng **và báo đúng mã lỗi có tên** (không xanh hình thức).
    printf '# viFastOs riscv64: boot ok (khong marker)\n' >"$tmp/g6-clean.img"
    printf '# viFastOs riscv64: boot ok\n# harness: khong duoc co\n' >"$tmp/g6-harness.img"
    printf '# viFastOs riscv64: boot ok\n1..71\n' >"$tmp/g6-plan.img"
    local g6_line
    g6_line="$(g6_verdict "$tmp/g6-clean.img" "$tmp/good.log")"
    case "$g6_line" in
        ok*) _ok "G6 dương: ảnh giả sạch + log boot tốt ⇒ XANH (trace '# …:' không bị cấm)" ;;
        *) _bad "G6 dương: ảnh giả sạch bị ĐỎ oan — $g6_line" ;;
    esac
    g6_line="$(g6_verdict "$tmp/g6-harness.img" "$tmp/good.log")"
    case "$g6_line" in
        bad*E_FORBIDDEN_HARNESS*) _ok "G6 âm: ảnh giả có '# harness' ⇒ ĐỎ đúng mã E_FORBIDDEN_HARNESS" ;;
        *) _bad "G6 âm: ảnh giả có '# harness' phải ĐỎ E_FORBIDDEN_HARNESS, được [$g6_line]" ;;
    esac
    g6_line="$(g6_verdict "$tmp/g6-plan.img" "$tmp/good.log")"
    case "$g6_line" in
        bad*E_FORBIDDEN_SUITE_PLAN*) _ok "G6 âm: ảnh giả có kế hoạch '1..71' ⇒ ĐỎ đúng mã E_FORBIDDEN_SUITE_PLAN" ;;
        *) _bad "G6 âm: ảnh giả có '1..71' phải ĐỎ E_FORBIDDEN_SUITE_PLAN, được [$g6_line]" ;;
    esac
    ALIAS_LOG=""
    RT_LOG=""
    NEG_LOG=""
    echo
    echo "# product-riscv64.sh --red-selftest: $((ca - fails))/$ca ca đúng như phải"
    rm -rf "$tmp" 2>/dev/null || true
    [ "$fails" -eq 0 ]
}

if [ "$RED_SELFTEST" = "1" ]; then
    red_selftest
    exit $?
fi
[ -f "$MANIFEST" ] || die "không thấy $MANIFEST"
[ -f "$BUDGET" ] || die "không thấy $BUDGET"

export PATH="$HOME/.cargo/bin:/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin:$PATH"
mkdir -p "$LOGDIR" || die "không tạo được logdir $LOGDIR"
CHECKS=0
FAILS=0

# ---------------------------------------------------------------- 1) build + cổng đồ thị feature
# **KT-679b** — cổng đồ thị feature **có răng**, ba trạng thái **tách bạch**:
#   0 = đồ thị sạch (không crate nào bật `ktest`); 1 = **thật sự thấy** `vifast-plat-riscv64
#   feature "ktest"` trong đồ thị; 2 = **lỗi cấu hình kiểm** (cargo tree lỗi — vd. feature không
#   tồn tại). Trước KT-679b mọi mã thoát != 0 đều rơi vào nhánh "bị bắt" ⇒ ca âm `feature-graph`
#   dùng `mut-ktest-driver` (feature **đã bị bỏ** theo KT-403 r2) **xanh nhờ lý do sai**: cargo báo
#   "does not contain this feature" mà cổng vẫn khoe "bắt được ktest". Nay (2) là **ĐỎ** với thông
#   điệp "LỖI CẤU HÌNH KIỂM", và (1) **chỉ** được nhận khi lý do nêu đúng crate/feature.
FG_REASON=""
feature_graph_guard() { # $1 = danh sách feature; 0 = sạch, 1 = bật ktest, 2 = lỗi cấu hình kiểm
    local out rc
    # **Vì sao `-i vifast-plat-riscv64`**: `cargo tree -e features` (chiều xuôi) chỉ in cạnh
    # feature khi nó **dẫn tới** một phụ thuộc; feature `ktest = []` của crate arch không dẫn tới
    # đâu nên **vắng** ở chiều xuôi (đo được: cùng lệnh, cùng manifest). Chiều **ngược** in đúng
    # `vifast-plat-riscv64 feature "ktest"` khi ảnh sản phẩm (hoặc bin test) bật nó.
    out="$(cargo tree --manifest-path "$MANIFEST" -p vifast-kbin-riscv64 --target "$TARGET" \
        --features "$1" -e features -i vifast-plat-riscv64 2>&1)"
    rc=$?
    FG_REASON=""
    if [ "$rc" -ne 0 ]; then
        FG_REASON="$(printf '%s\n' "$out" | grep -m1 -E '^error' || true)"
        [ -n "$FG_REASON" ] || FG_REASON="cargo tree rc=$rc"
        printf '%s\n' "$out" >&2
        return 2
    fi
    if printf '%s\n' "$out" | grep -q 'vifast-plat-riscv64 feature "ktest"'; then
        FG_REASON="$(printf '%s\n' "$out" | grep -m1 -o 'vifast-plat-riscv64 feature "ktest".*')"
        return 1
    fi
    return 0
}

if [ "$NEG" = "feature-graph" ]; then
    # **Đột biến (i)** — **KT-679b**: bật `ktest` **thật** bằng feature **tồn tại** của crate arch
    # (`vifast-plat-riscv64/ktest`, cú pháp `package/feature` của workspace). `FG_MUT_FEATURES` là
    # **chốt kiểm** (mặc định đúng ca âm): đặt nó thành feature **không tồn tại** để tái lập
    # end-to-end nhánh "lỗi cấu hình kiểm" (trước KT-679b nhánh đó bị tính nhầm là "bắt được").
    fg_mut="${FG_MUT_FEATURES:-$FEATURES,vifast-plat-riscv64/ktest}"
    feature_graph_guard "$fg_mut"
    fg_rc=$?
    fg_line="$(fg_case_line negative "$fg_rc" "$FG_REASON")"
    case "$fg_line" in
        ok\ *) good "${fg_line#ok }" ;;
        bad\ *) bad "${fg_line#bad }" ;;
        *) die "feature-graph: kết luận lạ: $fg_line" ;;
    esac
    echo
    echo "# product-riscv64: negative=feature-graph checks=$CHECKS fails=$FAILS mut=$fg_mut"
    [ "$FAILS" -eq 0 ] || exit 1
    exit 0
fi

# D2-245/D2-248: sub-agent không được chồng phép đo. Runner này **chỉ đọc** khoá (không giữ);
# Lead đang T2/soak ⇒ TỪ CHỐI ĐO (exit 2). Ca `feature-graph` ở trên không mở QEMU nên không cần.
# shellcheck source=/dev/null
. "$V2_ROOT/tools/measure-lock.sh"
# **KT-408f (G1)** — uỷ quyền khoá: cổng đang giữ khoá export
# `V2_MEASURE_LOCK_DELEGATED_BY=<pid chủ>`; chỉ cho qua khi PID đó **khớp** PID chủ khoá thật đọc
# từ `owner`. Env rỗng/sai PID ⇒ vẫn TỪ CHỐI ĐO (exit 3 — cùng mã với ba runner còn lại).
if measure_lock_is_held && ! measure_lock_delegation_ok; then
    echo "# product-riscv64.sh: TỪ CHỐI ĐO — máy đo đang giữ khoá (T2/soak của Lead)" >&2
    exit 3
fi
if measure_lock_is_held; then
    echo "# product-riscv64.sh: dùng khoá của chủ pid=${V2_MEASURE_LOCK_DELEGATED_BY} (uỷ quyền qua V2_MEASURE_LOCK_DELEGATED_BY)" >&2
fi

if [ -z "$IMAGE" ]; then
    if [ "$BUILD" = 1 ]; then
        echo "# build ảnh sản phẩm hợp nhất ($TARGET, release, features=$FEATURES, CARGO_TARGET_DIR=$TD)"
        if ! cargo build --manifest-path "$MANIFEST" -p vifast-kbin-riscv64 --bin vifast-kbin-riscv64 \
            --target "$TARGET" --release --features "$FEATURES" >"$LOGDIR/kt342-build.log" 2>&1; then
            tail -20 "$LOGDIR/kt342-build.log" >&2
            die "build ảnh sản phẩm FAIL (xem $LOGDIR/kt342-build.log)"
        fi
    fi
    IMAGE="$IMG_DIR/vifast-kbin-riscv64"
fi
# **KT-679** — nêu **đường dẫn tuyệt đối** khi thiếu ảnh (fail-closed có tên), không dựng ngầm.
[ -x "$IMAGE" ] ||
    die "không thấy ảnh $IMAGE (TD=$TD; bỏ --no-build nếu ảnh đã có)"

# **KT-679b** — dùng chung kết luận thuần với ca âm: cargo lỗi ⇒ ĐỎ "LỖI CẤU HÌNH KIỂM"
# (không bao giờ xanh oan khi cargo không trả được đồ thị).
feature_graph_guard "$FEATURES"
fg_rc=$?
fg_line="$(fg_case_line positive "$fg_rc" "$FG_REASON")"
case "$fg_line" in
    ok\ *) good "${fg_line#ok }" ;;
    bad\ *) bad "${fg_line#bad }" ;;
    *) die "feature-graph: kết luận lạ: $fg_line" ;;
esac

# ---------------------------------------------------------------- 2) budget + D2-08
if bash "$BUDGET" "$IMAGE" product >"$LOGDIR/kt342-budget.log" 2>&1; then
    good "budget: $(sed -n 's/^# image=product //p' "$LOGDIR/kt342-budget.log" | head -1)"
else
    bad "budget: ảnh sản phẩm VƯỢT trần (xem $LOGDIR/kt342-budget.log)"
    sed -n '1,3p' "$LOGDIR/kt342-budget.log" >&2
fi

# **KT-697** — phép kiểm **D2-08 cũ** (đếm 4 marker trên ảnh, trước boot) đã được thay bằng
# `g6_gate "$IMAGE" <log boot>` **sau** boot: định nghĩa G6 hai lớp của D2-348 cần **cả** ảnh
# (lớp CẤM) **lẫn** log boot (báo cáo boot đúng một), nên không thể kết luận trước khi boot.

# **KT-347** — ELF U-mode **không còn nhúng** trong ảnh: ba chuỗi chỉ tồn tại trong `hello.elf`/
# `u1a.elf` (nay nằm trên đĩa FS). Còn chuỗi trong ảnh ⇒ vẫn `include_bytes!` ⇒ tiêu chí
# "exec đọc ELF từ FS" **không** đạt (đỏ đúng lý do, không phải xanh hình thức).
EMBED_HITS=0
for needle in 'RUN OK' '# hello: run ok' '# u1a: rt up'; do
    n="$(LC_ALL=C grep -a -o -F "$needle" "$IMAGE" 2>/dev/null | wc -l | tr -d ' ')"
    EMBED_HITS=$((EMBED_HITS + n))
done
if [ "$EMBED_HITS" -eq 0 ]; then
    good "exec: ELF U-mode KHÔNG nhúng trong ảnh (0 chuỗi của hello/rt)"
else
    bad "exec: còn $EMBED_HITS chuỗi ELF nhúng trong ảnh (include_bytes! chưa gỡ)"
fi

# **KT-347** — dựng `vifast-fsutil` (host) một lần; runner seed đĩa bằng chính crate `vifast-fs`
# mà kernel mount (cùng định dạng ⇒ không có hai nguồn sự thật).
build_fsutil() {
    if [ -x "$FSUTIL_BIN" ]; then return 0; fi
    # **KT-679** — thiếu tệp ⇒ **từ chối có tên** (không dựng ngầm ở `--no-build`), và mọi bản
    # dựng ghi **đúng** `CARGO_TARGET_DIR="$TD"` (cùng thư mục với `$FSUTIL_BIN`).
    if [ "$BUILD" = 0 ]; then
        die "không thấy vifast-fsutil tại $FSUTIL_BIN (--no-build: không tự build; TD=$TD)"
    fi
    echo "# build vifast-fsutil (host, CARGO_TARGET_DIR=$TD)"
    ( cd "$V2_ROOT" && CARGO_TARGET_DIR="$TD" cargo build --release -p vifast-fsutil ) \
        >"$LOGDIR/kt347-fsutil-build.log" 2>&1 ||
        die "build vifast-fsutil FAIL (TD=$TD; xem $LOGDIR/kt347-fsutil-build.log)"
    [ -x "$FSUTIL_BIN" ] ||
        die "không thấy vifast-fsutil tại $FSUTIL_BIN sau build (TD=$TD)"
}

# **KT-347** — format đĩa + seed `/hello.elf` + `/u1a.elf`, rồi **đọc lại** và so byte.
# Trước KT-347 đĩa chỉ là `dd if=/dev/zero` ⇒ `/hello.elf` không tồn tại trên FS.
seed_disk() { # $1 = tệp đĩa
    local disk="$1" elf
    "$FSUTIL_BIN" mkfs "$disk" >/dev/null || return 1
    for elf in hello.elf u1a.elf; do
        [ -f "$USER_ELFS/$elf" ] || return 1
        "$FSUTIL_BIN" put-file "$disk" "/$elf" "$USER_ELFS/$elf" || return 1
        "$FSUTIL_BIN" get "$disk" "/$elf" >"$LOGDIR/seed-$elf.out" || return 1
        cmp -s "$LOGDIR/seed-$elf.out" "$USER_ELFS/$elf" || return 1
    done
}

# ---------------------------------------------------------------- 3) boot + kịch bản serial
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
# **KT-347**: runner cần `vifast-fsutil` (host) để seed đĩa FS trước mỗi boot. Hai hàm
# `build_fsutil`/`seed_disk` nay định nghĩa **trước** điểm gọi (KT-406 sửa lỗi thứ tự: gọi trước
# định nghĩa ⇒ `command not found` trên mọi lần chạy, kể cả đường `--image`).
build_fsutil

# `grep -a` khớp dòng `$2` trong log `$1` (không dùng `sleep` mù: chờ evidence của khách).
has() { LC_ALL=C grep -a -q -E "$2" "$1" 2>/dev/null; }

report_check() { # <nhãn> <log> <regex>
    if has "$2" "$3"; then good "$1"; else bad "$1 (thiếu /$3/)"; fi
}

boot_and_feed() { # $1 = log, $2 = 1 nếu bật netdev, $3 = lệnh exec cuối, $4 = 1 nếu chạy đủ kịch bản, $5 = đường dẫn đích, $6 = đối số của lệnh exec (Q-4)
    local log="$1" with_net="$2" exec_verb="${3:-run}" full="${4:-1}" target="${5:-/hello.elf}" fifo pid waited rc=0
    # **`Q-4`** — đối số của lần `exec` cuối (`""` = không đối số ⇒ ảnh đích in `# hello: argv n=0`).
    local exec_args="${6:-}" exec_cmd
    local target_re
    target_re="$(printf '%s' "$target" | sed 's/\./\\./g')"
    fifo="$LOGDIR/fifo.$$"
    rm -f "$fifo"
    mkfifo "$fifo" || die "không tạo được FIFO"
    local disk="$LOGDIR/disk.$$.img"
    dd if=/dev/zero of="$disk" bs=1024 count=4096 >/dev/null 2>&1 || die "không tạo được đĩa"
    # **KT-347**: seed ELF vào đĩa bằng `vifast-fsutil` (format + put-file + đọc lại so byte).
    seed_disk "$disk" || die "seed FS bằng vifast-fsutil FAIL"
    local args=(-machine virt,aia=none,aclint=on -bios "$SBI" -kernel "$IMAGE" -nographic
        -cpu rv64 -m 128M -smp "$SMP" -no-reboot
        -drive "file=$disk,if=none,id=d0,format=raw" -device "virtio-blk-pci,drive=d0")
    if [ "$with_net" = 1 ]; then
        args+=(-netdev user,id=n0 -device virtio-net-pci,netdev=n0)
    fi
    : >"$log"
    (exec "$QEMU" "${args[@]}" <"$fifo" >"$log" 2>&1) &
    pid=$!
    exec 9<>"$fifo"
    # 1) chờ `shell>` đầu tiên (U-mode đã lên).
    waited=0
    while [ "$waited" -lt "$READY_DS" ] && ! has "$log" '^shell>$'; do
        if ! kill -0 "$pid" 2>/dev/null; then break; fi
        sleep 0.1
        waited=$((waited + 1))
    done
    if ! has "$log" '^shell>$'; then
        kill "$pid" 2>/dev/null || true
        wait "$pid" 2>/dev/null || true
        exec 9>&-
        rm -f "$fifo" "$disk"
        return 1
    fi
    # 2) gửi từng lệnh, chờ **evidence của khách** rồi mới gửi lệnh kế (không `sleep` mù).
    send_wait() { # <lệnh> <regex evidence>
        printf '%s\n' "$1" >&9
        local n=0
        while [ "$n" -lt 200 ]; do
            has "$log" "$2" && return 0
            kill -0 "$pid" 2>/dev/null || return 1
            sleep 0.05
            n=$((n + 1))
        done
        return 1
    }
    if [ "$full" = "neg" ]; then
        # **KT-343** — ca âm **từng nhóm** trên boot sạch: meta (chưa có lệnh trước) + exec
        # (đường dẫn không tồn tại) phải trả lời có kiểm soát, **không PANIC**, rồi vẫn halt sạch.
        send_wait 'history' '^# shell: history last=$' || rc=1
        send_wait '!!' '^# shell: !! none$' || rc=1
        send_wait 'run /khong.elf' '^# shell: run err=[0-9]+$' || rc=1
        send_wait 'runfs /khong.elf' '^# shell: runfs err=[0-9]+$' || rc=1
        send_wait 'exec /khong.elf' '^# shell: exec err=[0-9]+$' || rc=1
    elif [ "$full" = "common" ]; then
        # **KT-406** — kịch bản **chung 3 arch**: cùng danh sách lệnh/regex với aarch64/x86_64.
        local c_cmd c_re
        while IFS=$'\t' read -r c_cmd c_re; do
            if ! send_wait "$c_cmd" "$c_re"; then
                echo "# thiếu evidence cho '$c_cmd' (/$c_re/) — log $log" >&2
                rc=1
                break
            fi
        done < <(product_scenario_lines)
    elif [ "$full" = 1 ]; then
        # **KT-345b** — ba lệnh cuối bảng 28 chạy **trước** khi kịch bản sửa FS, để `df` so được
        # với dòng evidence `# fs: medium=… used= total=` lúc mở (cùng nguồn số, chưa bị ghi thêm).
        send_wait 'free' '^# shell: free [0-9]+/[0-9]+ KiB$' || rc=1
        # **`KT-739f`** (`D2-371` G1) — shell phát **khung `Snapshot`** của `ps` ngay sau bảng text
        # trên **cùng** dòng console (0 dòng kernel). Dòng bằng chứng dưới đây chứng minh guest có
        # phát khung; khuôn byte do `cargo test -p vifast-ui-proto --test ps_frame` ghim theo encoder chuẩn.
        # Khung **hex-hoá** trên một dòng text (không byte `0x00`) để mọi `grep` của harness vẫn là
        # text — bài học T2 #50: `0x00` làm `grep` coi log là binary và vỡ `grep -c`.
        # Người đọc lại khung từ log: `vifast-uigw bridge --serial file:<log> --frames 1`.
        send_wait 'ps' '^# shell: ps n=[1-9][0-9]*$' || rc=1
        if has "$log" '^# shell: ps-frame n=[1-9][0-9]* bytes=[0-9]+ hex=[0-9a-f]+$'; then
            good 'G1: shell phát khung Snapshot cho ps (ps-frame n=… bytes=…)'
        else
            bad 'G1: thiếu # shell: ps-frame n=… bytes=… (shell không phát khung Snapshot)'
            rc=1
        fi
        send_wait 'df' '^# shell: df [0-9]+/[0-9]+ block$' || rc=1
        send_wait 'loop 6' '^# shell: loop n=6 LOOP OK used=[0-9]+/[0-9]+$' || rc=1
        send_wait 'ls' '^# shell: ls n=[0-9]+ path=/' || rc=1
        send_wait 'write /note.txt hello' '^# shell: write /note.txt bytes=5 sync=ok$' || rc=1
        send_wait 'cat /note.txt' '^# shell: cat ok bytes=5 first=hello$' || rc=1
        # **KT-343** — 11 lệnh `deferred-K7`: 5 thao tác FS + uname/history/!! (một boot), rồi
        # `run`/`runfs`/`exec` ở ba boot riêng (exec thay ảnh nên mỗi boot chỉ một lệnh cuối).
        send_wait 'mkdir /parity' '^# shell: mkdir path=/parity ok$' || rc=1
        send_wait 'mkdir /parity' '^# shell: mkdir path=/parity loi code=6$' || rc=1
        send_wait 'write /parity/a.txt hi' '^# shell: write /parity/a.txt bytes=2 sync=ok$' || rc=1
        send_wait 'mv /parity/a.txt /parity/b.txt' '^# shell: mv /parity/a\.txt -> /parity/b\.txt ok$' || rc=1
        send_wait 'ln /parity/b.txt /parity/c.txt' '^# shell: ln /parity/b\.txt -> /parity/c\.txt ok$' || rc=1
        send_wait 'stat /parity/c.txt' '^# shell: stat path=/parity/c\.txt kind=1 size=2 ino=[0-9]+$' || rc=1
        send_wait 'rm /parity/c.txt' '^# shell: rm path=/parity/c\.txt ok$' || rc=1
        send_wait 'rm /parity/b.txt' '^# shell: rm path=/parity/b\.txt ok$' || rc=1
        send_wait 'rm /parity' '^# shell: rm path=/parity ok$' || rc=1
        send_wait 'rm /parity' '^# shell: rm path=/parity loi code=5$' || rc=1
        send_wait 'ln /khong /parity/x' '^# shell: ln /khong -> /parity/x loi code=5$' || rc=1
        send_wait 'mv /khong /parity/y' '^# shell: mv /khong -> /parity/y loi code=5$' || rc=1
        send_wait 'fsck' '^# shell: fsck ok$' || rc=1
        send_wait 'uname' '^# shell: uname ViFastOs riscv64 bootinfo-v3$' || rc=1
        send_wait 'echo K343' '^# shell: echo K343$' || rc=1
        send_wait 'history' '^# shell: history last=echo K343$' || rc=1
        send_wait '!!' '^# shell: !! echo K343$' || rc=1
    fi
    if [ "$full" = "common" ]; then
        # **KT-406** — `exit` cuối kịch bản chung đã kết thúc shell; chỉ còn chờ halt (bước 3).
        :
    elif [ "$full" = "neg" ]; then
        # Sau ba ca âm, chạy ảnh tốt để chứng minh shell **còn sống** và halt sạch.
        send_wait 'run /hello.elf' '^# product exec: path=/hello\.elf ' || rc=1
    else
        # **`KT-421c`** — `netsrv` chạy **tự động** trong vòng kernel sau khi rig xong (không cần
        # lệnh shell): bằng chứng `# net:` do chính U-mode in. Shell chỉ cần lệnh exec cuối.
        exec_cmd="$exec_verb $target"
        [ -z "$exec_args" ] || exec_cmd="$exec_cmd $exec_args"
        send_wait "$exec_cmd" "^# product exec: path=${target_re} " || rc=1
    fi
    # 3) chờ ảnh tự halt (hello `Exit(0)` ⇒ `# product halt:` + QEMU rc=0), hạn cứng.
    waited=0
    while [ "$waited" -lt "$TIMEOUT_DS" ]; do
        if ! kill -0 "$pid" 2>/dev/null; then break; fi
        sleep 0.1
        waited=$((waited + 1))
    done
    kill "$pid" 2>/dev/null || true
    wait "$pid" 2>/dev/null && rc=$?
    exec 9>&-
    rm -f "$fifo" "$disk"
    return "$rc"
}

# ---------------------------------------------------------------- ca âm: no-net (fail-closed)
# **`KT-439`** (`D2-304`) — hợp đồng **mới**, thay hợp đồng `KT-342a` (`D2-249`):
#
#   Ảnh `product-all` **không** có NIC **vẫn phải có FS**. `proc_rt` cấp **một** arena RAM 8 MiB
#   ngay trước probe PCI rồi chia sẻ qua một cnode trung gian (ô 36 = arena, ô 39 = `Untyped`
#   Device của probe): probe và `fs_qemu` đều `copy` cap từ đó như đường có NIC copy từ netsrv ⇒
#   vẫn đúng **6/6** khe `Untyped`, `MAX_UNTYPEDS` **không** nới.
#
# Bốn nhóm kỳ vọng, **tất cả có tên** (không có "timeout", không có watchdog 600 s):
#   1. `# product net: no device` — không PANIC, netsrv không nạp (`u-mode_exit=-1 device=0`),
#      không `# net: device`, không DHCP (`D2-249`);
#   2. `# product fs: arena shared=probe untypeds=N max=6` — **bằng chứng có tên** của arena FS
#      không NIC, kèm số khe `Untyped` đang dùng. Khi **thật sự** không cấp được, kernel in dòng
#      **có tên** `# product fs: no arena (reason=… untypeds=N max=6)` và boot **tiếp** (shell vẫn
#      lên, lệnh FS báo lỗi có tên) — dòng cũ `# product fs: no device (khong du Untyped 8 MiB
#      khi anh khong NIC)` nay **cấm** vì nó chỉ là triệu chứng (không nói khe nào/bắt đầu từ đâu);
#   3. FS **chạy thật** không cần NIC: `ls`/`run` phản hồi có mã lỗi, `run /hello.elf` nạp
#      `src=fs bytes>0`, `RUN OK`, `# fs: medium=virtio-blk`, halt sạch `shell_exit=0`;
#   4. **kết thúc sớm**: một boot **ngắn** (không chạy cả kịch bản 28 lệnh) — in `elapsed_s` và
#      đỏ nếu ≥ 120 s (watchdog của kernel là 600 s; ca này không bao giờ được chạm tới).
if [ "$NEG" = "no-net" ]; then
    log="$LOGDIR/kt342-no-net.log"
    no_net_t0="$(date +%s)"
    # `full=neg` (không `1`): 5 lệnh âm ngắn + `run /hello.elf` ⇒ chứng minh FS **sống** (trả mã
    # lỗi có tên) mà không phải chạy cả kịch bản dài; `with_net=0` ⇒ KHÔNG `-netdev`.
    boot_and_feed "$log" 0 run neg || true
    no_net_elapsed=$(( $(date +%s) - no_net_t0 ))
    g6_gate "$IMAGE" "$log"
    # --- (0) dòng cũ (triệu chứng) phải **biến mất** — nếu còn thì ca này đỏ vì lý do ĐÚNG TÊN.
    if has "$log" 'khong du Untyped 8 MiB'; then
        bad "no-net: còn dòng cũ 'khong du Untyped 8 MiB' (triệu chứng — phải thay bằng dòng có tên)"
    else
        good "no-net: đã bỏ dòng cũ 'khong du Untyped 8 MiB' (thay bằng dòng arena có tên)"
    fi
    # --- (1) đường mạng: có tên, không PANIC, netsrv không nạp.
    if has "$log" '^# product net: no device'; then
        good "no-net: báo 'no device' rõ ràng (chạy tiếp, không PANIC)"
    else
        bad "no-net: thiếu '# product net: no device'"
    fi
    if has "$log" '^PANIC'; then bad "no-net: vẫn PANIC (phải chỉ báo no device)"; else good "no-net: không PANIC"; fi
    if has "$log" '^# net: device'; then bad "no-net: vẫn có '# net: device' (ca âm không có răng)"; else good "no-net: không có '# net: device' (đúng: không NIC)"; fi
    if has "$log" '^# net: dhcp '; then bad "no-net: vẫn DHCP khi không có NIC"; else good "no-net: không DHCP (đúng: không NIC)"; fi
    # --- (2) arena FS **có tên** (`KT-439`).
    if has "$log" '^# product fs: arena shared=probe untypeds=[0-9]+ max=6$'; then
        good "no-net: arena FS chia sẻ với probe, untypeds có tên (KT-439)"
    else
        if has "$log" '^# product fs: no arena \(reason=.+ untypeds=[0-9]+ max=6\)$'; then
            bad "no-net: không cấp được arena FS — lý do có tên (reason=…) nhưng FS phải chạy được trên ảnh không NIC"
        else
            bad "no-net: thiếu dòng arena FS có tên ('# product fs: arena shared=probe untypeds=N max=6' hoặc '# product fs: no arena (reason=… untypeds=N max=6)')"
        fi
    fi
    if has "$log" 'watchdog: shell khong thoat'; then
        bad "no-net: vẫn watchdog 600 s (phải kết thúc sớm — không treo)"
    else
        good "no-net: không watchdog (boot tự kết thúc)"
    fi
    # --- (3) FS chạy **thật** không cần NIC (dòng `# fs:` do U-mode in + exec đọc ELF từ FS).
    if has "$log" '^# fs: medium=virtio-blk '; then
        good "no-net: volume virtio-blk thật (fs_qemu U-mode sống không NIC)"
    else
        bad "no-net: thiếu '# fs: medium=virtio-blk' (FS không lên khi không NIC)"
    fi
    if has "$log" '^# shell: run err=[0-9]+$'; then
        good "no-net: FS phản hồi lệnh sai bằng mã có tên (run err=N)"
    else
        bad "no-net: FS không phản hồi 'run' bằng mã lỗi (thiếu '# shell: run err=N')"
    fi
    if has "$log" '^# product exec: path=/hello\.elf src=fs bytes=[1-9][0-9]* '; then
        good "no-net: exec đọc ELF từ FS (src=fs bytes>0)"
    else
        bad "no-net: exec không đọc được ELF từ FS khi không NIC"
    fi
    if has "$log" '^RUN OK$'; then good "no-net: ảnh đích chạy thật (RUN OK)"; else bad "no-net: thiếu 'RUN OK'"; fi
    if has "$log" '^# product halt: shell_exit=0 '; then
        good "no-net: halt sạch (ảnh tự Exit 0)"
    else
        bad "no-net: không tới '# product halt: shell_exit=0' (boot không kết thúc sạch)"
    fi
    if has "$log" '^# product halt net: u-mode_exit=-1 device=0'; then
        good "no-net: netsrv không nạp (device=0)"
    else
        bad "no-net: halt net phải u-mode_exit=-1 device=0"
    fi
    # --- (4) kết thúc **sớm**: watchdog kernel là 600 s, ca này phải xong dưới 120 s.
    if [ "$no_net_elapsed" -lt 120 ]; then
        good "no-net: kết thúc sớm (${no_net_elapsed}s < 120s, watchdog 600s không chạm)"
    else
        bad "no-net: quá chậm (${no_net_elapsed}s ≥ 120s — gần/qua watchdog 600s)"
    fi
    echo
    echo "# product-riscv64: negative=no-net checks=$CHECKS fails=$FAILS elapsed_s=$no_net_elapsed log=$log"
    [ "$FAILS" -eq 0 ] || exit 1
    exit 0
fi

# ---------------------------------------------------------------- **KT-406** kịch bản chung 3 arch
# `--scenario common` lái **đúng** danh sách lệnh của `lib/product-scenario.sh` (cùng
# aarch64/x86_64) qua UART thật (KT-73: PLIC line 10 → `uart_console` → ring → shell). Không đổi
# bất kỳ phép kiểm `full` nào ở dưới.
if [ "$SCENARIO" = "common" ]; then
    c_log="$LOGDIR/kt406-common.log"
    boot_and_feed "$c_log" 1 "" common || true
    g6_gate "$IMAGE" "$c_log"
    c_out="$(product_scenario_check "$c_log")"
    if [ -z "$c_out" ]; then
        good "kịch bản chung 3 arch: help/echo/ps/exit đủ evidence"
    else
        bad "kịch bản chung: $(printf '%s' "$c_out" | tr '\n' ' ')"
    fi
    report_check "uart: RX IRQ thật trên riscv64 (rx_irqs>0)" "$c_log" '^# product halt: shell_exit=0 .*rx_irqs=[1-9][0-9]* '
    report_check "uart: ring header hợp lệ sau kịch bản" "$c_log" 'ring_ok=1'
    report_check "halt: shell_exit=0 (thoát sạch)" "$c_log" '^# product halt: shell_exit=0 '
    if has "$c_log" '^PANIC'; then bad "log: có PANIC"; else good "log: không PANIC"; fi
    echo
    echo "# product-riscv64: scenario=common checks=$CHECKS fails=$FAILS log=$c_log"
    [ "$FAILS" -eq 0 ] || exit 1
    exit 0
fi

# ---------------------------------------------------------------- TCP server trên host
# **`KT-421c`** — phiên TCP của `netsrv` là **bắt tay ba bước thật** với server trên host; slirp
# ánh xạ `10.0.2.2` → loopback. Server ghi mốc `listen`/`accept`/`sent`/`recv` để bằng chứng
# **hai chiều** (không chỉ tin log của khách). Cùng khuôn `net.sh` của KT-268 (đã xoá cùng
# `ktest-net`), giữ ở đây vì `KT-421c` chuyển bằng chứng mạng sang ảnh sản phẩm.
TCP_PORT=45678
TCP_TOKEN="vifast-tcp-ok"
TCP_SEND_LEN=15
TCP_SERVER_PID=""
write_tcp_server() {
    cat >"$LOGDIR/kt421c-tcp-server.py" <<'PY'
import socket, sys

port = int(sys.argv[1])
token = sys.argv[2].encode()
log = sys.argv[3]


def note(line):
    with open(log, "a") as handle:
        handle.write(line + "\n")


srv = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
srv.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
try:
    srv.bind(("127.0.0.1", port))
except OSError as error:
    note("bind_err=%s" % error)
    sys.exit(2)
srv.listen(1)
note("listen port=%d" % port)
srv.settimeout(90.0)
try:
    conn, addr = srv.accept()
except socket.timeout:
    note("accept_timeout")
    sys.exit(3)
note("accept peer=%s:%d" % addr)
conn.sendall(token)
note("sent=%d" % len(token))
conn.settimeout(10.0)
total = 0
try:
    while total < 15:
        data = conn.recv(4096)
        if not data:
            break
        total += len(data)
except socket.timeout:
    note("recv_timeout")
note("recv=%d" % total)
conn.close()
srv.close()
PY
}
start_tcp_server() {
    local srv_log="$LOGDIR/kt421c-tcp-server.log" i
    command -v python3 >/dev/null 2>&1 || {
        echo "# product-riscv64: không có python3 để dựng TCP server" >&2
        return 1
    }
    write_tcp_server
    rm -f "$srv_log"
    python3 "$LOGDIR/kt421c-tcp-server.py" "$TCP_PORT" "$TCP_TOKEN" "$srv_log" &
    TCP_SERVER_PID=$!
    for i in $(seq 1 50); do
        if grep -q '^listen ' "$srv_log" 2>/dev/null; then
            return 0
        fi
        if grep -q '^bind_err=' "$srv_log" 2>/dev/null; then
            echo "# product-riscv64: TCP server không bind được 127.0.0.1:$TCP_PORT" >&2
            cat "$srv_log" >&2
            return 1
        fi
        sleep 0.1
    done
    echo "# product-riscv64: TCP server không lắng nghe sau 5 s" >&2
    return 1
}
wait_tcp_server() {
    local srv_log="$LOGDIR/kt421c-tcp-server.log" i
    for i in $(seq 1 300); do
        if grep -qE '^(recv=|accept_timeout|bind_err)' "$srv_log" 2>/dev/null; then
            break
        fi
        sleep 0.1
    done
    if [ -n "$TCP_SERVER_PID" ]; then
        kill "$TCP_SERVER_PID" 2>/dev/null || true
        wait "$TCP_SERVER_PID" 2>/dev/null || true
        TCP_SERVER_PID=""
    fi
    if grep -q '^accept ' "$srv_log" && grep -qx 'sent=13' "$srv_log" \
        && grep -qx "recv=$TCP_SEND_LEN" "$srv_log"; then
        good "net: server host xác nhận accept + sent=13 + recv=$TCP_SEND_LEN"
    else
        bad "net: server host thiếu bằng chứng hai chiều (accept/sent=13/recv=$TCP_SEND_LEN)"
    fi
}

# ---------------------------------------------------------------- dương tính
log="$LOGDIR/kt343-product.log"
if start_tcp_server; then :; else bad "net: TCP server host không sẵn sàng"; fi
# **`Q-4`** — lệnh `exec` cuối của boot chính có **hai** đối số (`a b`) ⇒ bằng chứng
# `# hello: argv n=2 a=a b=b`; ca `run` **không** đối số kiểm ở nhóm âm (`n=0`).
boot_and_feed "$log" 1 run 1 /hello.elf 'a b' || true
wait_tcp_server
# **KT-697 (`D2-348`)** — G6 trên **ảnh thật + log boot thật**: lớp CẤM = 0 ở `strings -a` của
# ảnh, lớp BẮT BUỘC = đúng một báo cáo boot. Chạy trước nhánh `no-netsrv` để ca âm đó cũng được
# kiểm trên cùng ảnh/log (không bỏ sót đường nào như phép quét trước boot cũ).
g6_gate "$IMAGE" "$log"

if [ "$NEG" = "no-netsrv" ]; then
    # **Đột biến (ii)**: boot phải lên tới `# product halt:` nhưng **thiếu** đường netsrv.
    if has "$log" '^# product halt:'; then good "no-netsrv: boot vẫn lên (chỉ mất đường netsrv)"; else bad "no-netsrv: boot không tới halt (đỏ vì lý do SAI)"; fi
    if has "$log" '^# net: '; then bad "no-netsrv: vẫn có '# net:' (đột biến không có răng)"; else good "no-netsrv: thiếu toàn bộ '# net:'"; fi
    if has "$log" '^# product halt net: u-mode_exit=-1 device=1 ran=1'; then good "no-netsrv: netsrv nạp nhưng không chạy (u-mode_exit=-1)"; else bad "no-netsrv: halt net phải u-mode_exit=-1 ran=1"; fi
    # Các nhánh còn lại (FS + exec) vẫn phải xanh ⇒ chứng minh đột biến chỉ cắt đúng đường netsrv.
    PV_ON_OK=good
    PV_ON_BAD=bad
    check_log "$log" no-netsrv
    PV_ON_OK=""
    PV_ON_BAD=""
    echo
    echo "# product-riscv64: negative=no-netsrv checks=$CHECKS fails=$FAILS log=$log"
    [ "$FAILS" -eq 0 ] || exit 1
    exit 0
fi

PV_ON_OK=good
PV_ON_BAD=bad
check_log "$log" product
boot_alias runfs
check_exec_alias runfs
boot_alias exec
check_exec_alias exec
boot_rt
check_rt
boot_negative_groups
check_negative_groups
PV_ON_OK=""
PV_ON_BAD=""
echo
echo "# product-riscv64: checks=$CHECKS fails=$FAILS image=$IMAGE log=$log"
[ "$FAILS" -eq 0 ] || exit 1

# **KT-86/D2-125.3** — cổng danh tính bản dựng: log phải có `# build:` khớp HEAD + dirty=0 và ảnh
# phải chứa đúng chuỗi danh tính. Chạy **sau** các phép kiểm để log chẩn đoán vẫn in, nhưng
# exit = 3 (TỪ CHỐI ĐO) ⇒ **không** lần chạy nào trên cây bẩn được tính là bằng chứng.
if vbrev_gate "$log" "$(v2_path kernel/vifast-kbin-riscv64)" "$IMAGE"; then
    echo "# product-riscv64: rev-gate ACCEPT (D2-125.3)"
else
    echo "# product-riscv64: TỪ CHỐI ĐO (KT-86/D2-125.3) — log/ảnh không chứng minh nguồn gốc" >&2
    exit 3
fi
exit 0
