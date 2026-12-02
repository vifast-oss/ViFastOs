#!/usr/bin/env bash
# SPDX-License-Identifier: MIT OR Apache-2.0
# **KT-420d** (D2-269 Q1 rào chắn (iii), D2-101) — kiểm bằng **disassembly** rằng ELF U-mode liên
# kết `vifast-rt` **không chứa lệnh đặc quyền**.
#
# Vì sao phải disassemble chứ không chỉ `grep` nguồn: `D2-101` chốt ranh giới an ninh là **mức đặc
# quyền**, không phải cú pháp `unsafe`. Một `unsafe` mới có thể lén sinh `csrrw satp`/`sret`/
# `wfi`/`sfence.vma` (qua macro, `asm!`, hoặc thư viện) — chỉ objdump mới thấy. Đây là rào chắn
# (iii) của `DmaBuf`; script chạy ở T0 và có thể được Lead nối vào `steps_check.sh` khi merge
# (sub-agent **không** sửa `v2/bin/**`).
#
# Dùng:
#   v2/user/rt/tests/objdump-no-privileged.sh <elf> [<elf> …]
#   v2/user/rt/tests/objdump-no-privileged.sh --selftest     # kiểm chính bộ dò (có răng)
#
# Exit: 0 = mọi ELF 0 lệnh đặc quyền; 1 = có lệnh cấm / không đọc được ELF / selftest đỏ.
set -u
# `rustc`/`llvm-objdump` của toolchain Rust nằm ở đây trên máy đo; PATH của hook có thể không có
# (`kt347-u1a.sh` cũng export đúng dòng này).
export PATH="$HOME/.cargo/bin:/opt/homebrew/bin:/usr/local/bin:$PATH"

# Mnemonic đặc quyền (hoặc chỉ có nghĩa ở S/M-mode) **cấm** trong ELF U-mode. So khớp theo **từ**
# để `csrrw` không khớp nhầm `fence`/`ecall`; `ecall`/`ebreak`/`fence`/`fence.i` **được phép**
# (U-mode, D2-101 chỉ cấm lệnh đặc quyền + CSR + truy cập vật lý).
FORBIDDEN='(^|[[:space:]])(csrrw|csrrs|csrrc|csrrwi|csrrsi|csrrci|csrr|csrw|csrs|csrc|sret|mret|dret|wfi|sfence|hfence|hinval|hlv|hsv)(\.[a-z]+)?([[:space:]]|$)'

find_objdump() {
    local c sysroot host
    # **Ưu tiên `llvm-objdump` của toolchain Rust**: bản trong PATH (Xcode trên macOS) là
    # objdump của Mach-O, **không** đọc được ELF RISC-V — thử nó trước sẽ FAIL oan.
    if command -v rustc >/dev/null 2>&1; then
        sysroot="$(rustc --print sysroot 2>/dev/null || true)"
        host="$(rustc -vV 2>/dev/null | sed -n 's/^host: //p')"
        if [ -n "$sysroot" ] && [ -n "$host" ] &&
            [ -x "$sysroot/lib/rustlib/$host/bin/llvm-objdump" ]; then
            echo "$sysroot/lib/rustlib/$host/bin/llvm-objdump"
            return 0
        fi
    fi
    for c in llvm-objdump rust-objdump; do
        if command -v "$c" >/dev/null 2>&1; then command -v "$c"; return 0; fi
    done
    if command -v xcrun >/dev/null 2>&1; then
        c="$(xcrun --find llvm-objdump 2>/dev/null || true)"
        if [ -n "$c" ] && [ -x "$c" ]; then echo "$c"; return 0; fi
    fi
    if command -v objdump >/dev/null 2>&1; then command -v objdump; return 0; fi
    return 1
}

# Đếm số dòng lệnh (`<địa chỉ>:` ở đầu dòng) và số lệnh cấm trong một bản disassembly.
scan() { # <tệp disassembly>
    local text="$1" insns bad
    # **KT-422** (2026-12-02): `llvm-objdump` của Rust 1.100 (LLVM 23.1.5) thụt lề 4 dấu cách trước
    # địa chỉ lệnh ⇒ mẫu `^[0-9a-f]+:` bỏ sót **mọi** dòng (`insns=0` ⇒ "không có lệnh" ⇒ báo sạch oan).
    # Phải cho phép khoảng trắng đầu dòng; selftest thêm mẫu có thụt lề (ca 3) để không tái diễn.
    insns="$(grep -cE '^[[:space:]]*[0-9a-f]+:' "$text" 2>/dev/null || true)"
    bad="$(grep -cE "$FORBIDDEN" "$text" 2>/dev/null || true)"
    printf '%s %s\n' "${insns:-0}" "${bad:-0}"
}

selftest() {
    local tmp fails=0 dirty clean scans
    tmp="$(mktemp -d "${TMPDIR:-/tmp}/kt420d-objdump.XXXXXX")" || return 1
    trap 'rm -rf "$tmp"' RETURN
    # 1) Bẩn: đúng các mnemonic cấm phải bị bắt (cả `csrrw` lẫn `sret`/`wfi`).
    cat >"$tmp/dirty.dis" <<'DIS'
40000000: 30001073      csrrw   zero, mstatus, zero
40000004: 10200073      sret
40000008: 10500073      wfi
4000000c: 12000073      sfence.vma       zero, zero
DIS
    # 2) Sạch: `ecall`/`ebreak`/`fence`/`fence.i`/`ret` là U-mode hợp lệ — **không** được bắt.
    cat >"$tmp/clean.dis" <<'DIS'
40000000: 00000073      ecall
40000004: 00100073      ebreak
40000008: 0ff0000f      fence   iorw, iorw
4000000c: 0000100f      fence.i
40000010: 8082          ret
DIS
    # 3) **Thụt lề** — đúng định dạng `llvm-objdump` 23.x: phải đếm được lệnh, không được "0 insns".
    cat >"$tmp/indented.dis" <<'DIS'
    40000000: 00000073      ecall
    40000004: 00000013      nop
DIS
    read -r _ dirty <<<"$(scan "$tmp/dirty.dis")"
    read -r _ clean <<<"$(scan "$tmp/clean.dis")"
    read -r indented _ <<<"$(scan "$tmp/indented.dis")"
    if [ "${dirty:-0}" -ne 4 ]; then
        echo "not ok - selftest: bẩn phải bắt 4 lệnh, bắt ${dirty:-0}" >&2
        fails=$((fails + 1))
    fi
    if [ "${clean:-1}" -ne 0 ]; then
        echo "not ok - selftest: sạch phải 0 lệnh bị bắt, bắt ${clean:-1}" >&2
        fails=$((fails + 1))
    fi
    if [ "${indented:-0}" -ne 2 ]; then
        echo "not ok - selftest: dòng thụt lề phải đếm 2 lệnh, đếm ${indented:-0}" >&2
        fails=$((fails + 1))
    fi
    if [ "$fails" -eq 0 ]; then
        echo "# objdump selftest: dirty=${dirty} clean=${clean} indented=${indented} ok=1"
        return 0
    fi
    return 1
}

if [ "$#" -eq 0 ]; then
    echo "usage: $0 <elf> [<elf> …] | --selftest" >&2
    exit 2
fi
if [ "$1" = "--selftest" ]; then
    selftest
    exit $?
fi

OBJDUMP="$(find_objdump)" || {
    echo "not ok - không tìm thấy llvm-objdump/objdump" >&2
    exit 1
}

TMPD="$(mktemp -d "${TMPDIR:-/tmp}/kt420d-objdump.XXXXXX")" || exit 1
trap 'rm -rf "$TMPD"' EXIT

fails=0
for elf in "$@"; do
    if [ ! -f "$elf" ]; then
        echo "not ok - $elf: không phải tệp" >&2
        fails=$((fails + 1))
        continue
    fi
    # Bản disassembly ghi **ra thư mục tạm** — không đụng cạnh ELF (OUT_DIR/user-elfs).
    dis="$TMPD/$(basename "$elf").dis"
    if ! "$OBJDUMP" -d "$elf" >"$dis" 2>/dev/null; then
        echo "not ok - $elf: objdump -d FAIL ($OBJDUMP)" >&2
        fails=$((fails + 1))
        continue
    fi
    read -r insns bad <<<"$(scan "$dis")"
    if [ "${bad:-1}" -eq 0 ] && [ "${insns:-0}" -gt 0 ]; then
        echo "# objdump: elf=$elf insns=${insns} privileged=0 objdump=$OBJDUMP"
    else
        echo "not ok - $elf: insns=${insns:-0} privileged=${bad:-?} (cấm $FORBIDDEN)" >&2
        grep -nE "$FORBIDDEN" "$dis" >&2 || true
        fails=$((fails + 1))
    fi
done
[ "$fails" -eq 0 ] || exit 1
