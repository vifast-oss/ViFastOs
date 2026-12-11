#!/usr/bin/env bash
# SPDX-License-Identifier: MIT OR Apache-2.0
# KT-710 — harness tái lập flake `product-smp`: boot -smp 2 + `run /u1b-demo.elf`,
# lặp N lượt, phân loại dòng `# tlb: remote=` (đúng đầu dòng / có tiền tố chen ngang /
# bị cắt / mất hẳn). Chỉ dùng ảnh + ELF + fsutil của cây chính (cùng commit/base, cùng
# dòng `# build: inputs=b749dd93...`); KHÔNG build lại, KHÔNG sửa nguồn.
#
# Dùng: bash agent/JOURNAL/kt710-smp-tlb/repro-smp2.sh [N]
# Env: IMAGE ELF FSUTIL QEMU SBI OUT (mặc định trỏ cây chính).
set -u

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
MAIN="${MAIN_REPO:-/Users/mps/dvchd/ViFastOs}"
TD="${TD:-$MAIN/kernel/target}"
IMAGE="${IMAGE:-$TD/riscv64gc-unknown-none-elf/release/vifast-kbin-riscv64}"
ELF="${ELF:-$TD/riscv64gc-unknown-none-elf/release/user-elfs/u1b-demo.elf}"
FSUTIL="${FSUTIL:-$TD/release/vifast-fsutil}"
QEMU="${QEMU:-$(command -v qemu-system-riscv64 || true)}"
SBI="${SBI:-/opt/homebrew/share/qemu/opensbi-riscv64-generic-fw_dynamic.bin}"
OUT="${OUT:-$HERE/runs}"
N="${1:-20}"
READY_DS=300   # 30 s tới prompt
TIMEOUT_DS=1200 # 120 s tới halt (như product-smp.sh)

[ -n "$QEMU" ] || { echo "repro: không có qemu-system-riscv64" >&2; exit 2; }
[ -f "$SBI" ] || { echo "repro: không thấy OpenSBI $SBI" >&2; exit 2; }
[ -x "$IMAGE" ] || { echo "repro: không thấy ảnh $IMAGE" >&2; exit 2; }
[ -f "$ELF" ] || { echo "repro: không thấy ELF $ELF" >&2; exit 2; }
[ -x "$FSUTIL" ] || { echo "repro: không thấy fsutil $FSUTIL" >&2; exit 2; }
mkdir -p "$OUT" || exit 2

now_ms() { perl -MTime::HiRes=time -e 'printf "%.0f\n", time*1000'; }

field() { # field <dòng> <khoá> — y hệt product-smp.sh
    printf '%s\n' "$1" | LC_ALL=C sed -n "s/.*[[:space:]]$2=\([0-9][0-9]*\).*/\1/p" | head -1
}

seed_disk() { # <đĩa>
    local disk="$1"
    rm -f "$disk"
    dd if=/dev/zero of="$disk" bs=1024 count=4096 >/dev/null 2>&1 || return 1
    "$FSUTIL" mkfs "$disk" >/dev/null || return 1
    "$FSUTIL" put-file "$disk" "/u1b-demo.elf" "$ELF" || return 1
    "$FSUTIL" get "$disk" "/u1b-demo.elf" >"$disk.get" || return 1
    cmp -s "$disk.get" "$ELF" || return 1
    rm -f "$disk.get"
}

boot_one() { # <số> <log>
    local i="$1" log="$2" disk="$OUT/disk-$1.img" fifo="$OUT/fifo-$1.$$"
    local pid waited
    seed_disk "$disk" || { echo "# kt710 run=$i seed FAIL" >&2; return 2; }
    mkfifo "$fifo" || return 2
    : >"$log"
    ( exec "$QEMU" -machine virt,aia=none,aclint=on -bios "$SBI" -kernel "$IMAGE" -nographic \
        -cpu rv64 -m 128M -smp 2 -no-reboot \
        -drive "file=$disk,if=none,id=d0,format=raw" -device "virtio-blk-pci,drive=d0" \
        -netdev user,id=n0 -device "virtio-net-pci,netdev=n0" \
        <"$fifo" >"$log" 2>&1 ) &
    pid=$!
    printf '%s\n' "$pid" >"$OUT/pid-$i"
    exec 9<>"$fifo"
    waited=0
    while [ "$waited" -lt "$READY_DS" ] && ! LC_ALL=C grep -aq '^shell>$' "$log"; do
        kill -0 "$pid" 2>/dev/null || break
        sleep 0.1
        waited=$((waited + 1))
    done
    if LC_ALL=C grep -aq '^shell>$' "$log"; then
        printf '%s\n' 'run /u1b-demo.elf' >&9
    fi
    waited=0
    while [ "$waited" -lt "$TIMEOUT_DS" ]; do
        LC_ALL=C grep -aq '^# product halt:' "$log" && break
        LC_ALL=C grep -aq '^PANIC' "$log" && break
        kill -0 "$pid" 2>/dev/null || break
        sleep 0.1
        waited=$((waited + 1))
    done
    sleep 0.2
    kill "$pid" 2>/dev/null || true
    wait "$pid" 2>/dev/null || true
    exec 9>&-
    rm -f "$fifo" "$disk" "$OUT/pid-$i"
    return 0
}

classify_one() { # <số> <log> <ms> — in một dòng TSV
    local i="$1" log="$2" ms="$3"
    local tlb_any tlb_bol mode="" remote="" shoot="" acks="" timeouts="" targets=""
    local smp_any smp_tail_ok=0 halt=0 panic=0 proc_own=0
    tlb_bol="$(LC_ALL=C grep -aE '^# tlb: remote=' "$log" 2>/dev/null | tail -1 || true)"
    tlb_any="$(LC_ALL=C grep -aE '# tlb: remote=' "$log" 2>/dev/null | tail -1 || true)"
    if [ -n "$tlb_bol" ]; then
        mode="intact"
    elif [ -n "$tlb_any" ]; then
        mode="prefixed"
    elif LC_ALL=C grep -aq '# tlb' "$log" 2>/dev/null &&
        LC_ALL=C grep -aq 'remote=' "$log" 2>/dev/null; then
        mode="split"
    else
        mode="absent"
    fi
    if [ -n "$tlb_any" ]; then
        remote="$(field "$tlb_any" remote)"
        shoot="$(field "$tlb_any" shootdowns)"
        targets="$(field "$tlb_any" targets)"
        acks="$(field "$tlb_any" tlb_shootdown_acks)"
        timeouts="$(field "$tlb_any" timeouts)"
    fi
    smp_any="$(LC_ALL=C grep -aE '^# smp: u_harts=' "$log" 2>/dev/null | tail -1 || true)"
    printf '%s\n' "$smp_any" | LC_ALL=C grep -aqE 'next=[0-9-]+$' && smp_tail_ok=1
    LC_ALL=C grep -aq '^# product halt:' "$log" 2>/dev/null && halt=1
    LC_ALL=C grep -aq '^PANIC' "$log" 2>/dev/null && panic=1
    LC_ALL=C grep -aq '^# proc: recv exit' "$log" 2>/dev/null && proc_own=1
    printf '%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\n' \
        "$i" "$ms" "$mode" "${remote:--}" "${shoot:--}" "${targets:--}" "${acks:--}" \
        "${timeouts:--}" "$smp_tail_ok" "$halt" "$panic" "$proc_own"
}

{
    printf '# kt710-repro: image=%s\n' "$IMAGE"
    printf '# kt710-repro: elf=%s\n' "$ELF"
    printf '# kt710-repro: qemu=%s\n' "$QEMU"
    printf '# kt710-repro: smp=2 cmd=run /u1b-demo.elf n=%s\n' "$N"
    printf 'run\tms\tmode\tremote\tshootdowns\ttargets\tacks\ttimeouts\tsmp_tail_ok\thalt\tpanic\tproc_own\n'
} >"$OUT/runs.tsv"

i=1
while [ "$i" -le "$N" ]; do
    log="$OUT/run-$(printf '%02d' "$i").log"
    t0="$(now_ms)"
    if ! boot_one "$i" "$log"; then
        printf '%s\t-\tseed-fail\t-\t-\t-\t-\t-\t0\t0\t0\t0\n' "$i" >>"$OUT/runs.tsv"
        echo "repro: run $i seed FAIL" >&2
        i=$((i + 1))
        continue
    fi
    t1="$(now_ms)"
    classify_one "$i" "$log" "$((t1 - t0))" >>"$OUT/runs.tsv"
    printf 'repro: run %s/%s xong (%s ms)\n' "$i" "$N" "$((t1 - t0))" >&2
    i=$((i + 1))
done

echo "# kt710-repro: xong $N lượt — $OUT/runs.tsv" >&2
