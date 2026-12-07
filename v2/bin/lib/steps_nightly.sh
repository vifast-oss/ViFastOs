#!/usr/bin/env bash
# SPDX-License-Identifier: MIT OR Apache-2.0
# KT-333d (D2-245) — **bước Miri và driver L1 của `v2 nightly`** (KT-13/KT-17/KT-29/KT-333b):
# `do_miri`, `run_nightly_l1_driver`, `run_nightly_miri`. Nguyên văn bản cũ.
# **KT-462 (D2-320)** — bước Miri: `miri_selection_plan` (bảng chọn nguyên văn) + `miri_prepare`
# (dựng một lần `--no-run`) + `miri_pool` (song song `ncpu - 1`) + `miri_report` (log + fail-closed).
# ---------------------------------------------------------------- Miri (KT-13/KT-17, D2-47)

# In đúng câu lệnh bootstrap khi thiếu toolchain — không bao giờ im lặng bỏ qua.
miri_bootstrap_hint() {
    echo "v2 miri: bootstrap Miri bằng:" >&2
    echo "    rustup toolchain install nightly" >&2
    echo "    rustup component add miri rust-src --toolchain nightly" >&2
}

# Kiểm toolchain Miri đủ (nightly + miri + rust-src + `cargo miri` chạy được).
# Thiếu ⇒ in câu lệnh bootstrap và exit (127 nếu thiếu rustup, 2 nếu thiếu component).
# Dùng chung cho `v2 miri` (KT-13) và `v2 nightly --only-miri` (KT-17) để hai lệnh không
# bao giờ lệch nhau về điều kiện "đủ toolchain" (fail rõ, không im lặng).
require_miri_toolchain() {
    local ten="${1:-v2 miri}" rustup_bin installed missing
    rustup_bin="$(find_rustup)" || {
        echo "$ten: không tìm thấy rustup (đã thử PATH, ~/.cargo/bin, /usr/local/cargo/bin, /opt/homebrew/bin)" >&2
        miri_bootstrap_hint
        return 127
    }
    if ! "$rustup_bin" toolchain list 2>/dev/null | grep -q '^nightly'; then
        echo "$ten: thiếu toolchain nightly của rustup" >&2
        miri_bootstrap_hint
        return 2
    fi
    installed="$("$rustup_bin" component list --installed --toolchain nightly 2>/dev/null || true)"
    missing=""
    printf '%s\n' "$installed" | grep -qE '^miri(-|$)' || missing="miri"
    printf '%s\n' "$installed" | grep -qE '^rust-src$' || missing="${missing:+$missing }rust-src"
    if [ -n "$missing" ]; then
        echo "$ten: toolchain nightly thiếu component: $missing" >&2
        miri_bootstrap_hint
        return 2
    fi
    # `component list` có thể lệch với thực tế — xác nhận cargo-miri chạy được.
    if ! "$CARGO" +nightly miri --version >/dev/null 2>&1; then
        echo "$ten: 'cargo +nightly miri --version' thất bại dù component đã cài" >&2
        miri_bootstrap_hint
        return 2
    fi
}

do_miri() {
    local sub
    require_miri_toolchain "v2 miri" || exit $?
    # Mặc định `test` (DoD KT-13: `v2 miri -p vifast-sim --lib`); chuyển tiếp nguyên tham số.
    sub="test"
    case "${1:-}" in
        run | r | test | t | nextest | setup | clean)
            sub="$1"
            shift
            ;;
    esac
    case "$sub" in
        setup | clean) exec "$CARGO" +nightly miri "$sub" "$@" ;;
        *) exec "$CARGO" +nightly miri "$sub" --manifest-path "$MANIFEST" "$@" ;;
    esac
}

# ---------------------------------------------------------------- Miri: bảng chọn + pool (KT-462)
#
# **KT-462 (D2-320)** — bước Miri nhanh ~5×: trước đây `run_nightly_miri` chạy **tuần tự** 27 lệnh
# `cargo +nightly miri test` (~126 phút trên 1 nhân — `D2-320` mục 1.1); nay **dựng một lần**
# (`--no-run`) rồi chạy **pool song song `ncpu - 1`**. Bất biến giữ nguyên 100 %:
#   * **0 bỏ test, 0 đổi tập chọn** — đúng 27 mục KT-17/KT-23..KT-43 (`D2-47(a)`) + mục
#     `vifast-core io419b` (KT-419b, manifest kernel riêng); mỗi mục giữ nguyên `-p`/`--test`/`--lib`;
#   * **fail-closed** — bất kỳ lệnh nào đỏ ⇒ bước đỏ + in log đỏ; **không** `|| true`, không retry
#     (`D2-07`);
#   * **0 dependency mới, 0 flag GNU-only** — `timeout` KHÔNG có trên macOS; bash 3.2 không có
#     `wait -n` nên throttle bằng `jobs -pr` (cùng mẫu `v2/tools/l1-tier.sh`);
#   * in `# miri-step-time <giây>` từng mục + `# miri-total` để `KT-468` đo A/B trước/sau.
#
# KT-17 (D2-47(a)): CHỈ Miri trên tập chọn; KHÔNG L1 100k/mutation/soak.
#
# Tập chọn: toàn bộ `vifast-objmem` (lib + alias + fuzz 200 chuỗi + contract) và các test
# sim đi qua object store: `--lib`, kt16_objmem, kt09_untyped, kt09_revoke (plan §4 KT-17),
# kt10_cnode, kt17_align. Không chạy `l1` (tránh L1 1.000 seed dưới Miri).
# **KT-23** (K1B-PLAN §5 KT-23 DoD 4): thêm các test K1b đi qua TCB/scheduler/budget/donation/
# hộp thư — kt18_tcb, kt19_sched, kt20_budget, kt21_donation, kt22_mailbox (mỗi tệp tự giảm
# seed/bước bằng `cfg(miri)`); **không** thêm `kt23_k1b` (1.000 seed × 64 bước — keo dài, và
# không có I/O cần Miri kiểm; bất biến của nó chạy trong L0). KHÔNG thêm test I/O.
# **KT-24** (K1C-PLAN §5 KT-24 DoD 9): thêm `kt24_ipc` (MessageInfo/64 MR/ipc::transfer/no_reply;
# fuzz tự giảm seed/bước bằng `cfg(miri)`). KHÔNG thêm `kt24_scn` (đọc tệp — test I/O).
# **KT-26** (K1C-PLAN §5 KT-26 DoD 8): thêm `kt26_fault` (FaultKind 4 biến thể model-only, fault
# Call+Reply, `tcb_resume_with_regs`, Exit D2-25, mô hình procsrv; fuzz 1.000 seed tự giảm còn
# 3 seed × 8 op bằng `cfg(miri)`). KHÔNG thêm `kt26_scn` (đọc tệp — test I/O).
# **KT-27** (K1C-PLAN §5 KT-27 DoD 8): thêm `kt27_notification` (word 64 + badge, Signal OR, một
# waiter, Wait/Poll, bind 1:1, TCB chết; fuzz 1.000 seed tự giảm còn 3 seed × 8 op bằng
# `cfg(miri)`). KHÔNG thêm `kt27_scn` (đọc tệp — test I/O).
# **KT-28** (K1C-PLAN §5 KT-28 DoD 8): thêm `kt28_waitaddr` (bảng băm `(frame, offset)` 64 bucket,
# WaitAddr đọc giá trị + xếp hàng một lần, `WakeAddr(n)`, không timeout; fuzz 1.000 seed tự giảm
# còn 3 seed × 8 op bằng `cfg(miri)`). KHÔNG có tệp `.scn` mới nên không có test I/O để bỏ.
# **KT-33** (D2-61/K1C-DOD §4): thêm `kt25_ipc2` — KT-31 đã ghi nợ "Miri all thiếu kt25_ipc2";
# tệp tự giảm fuzz còn 3 seed × 8 op bằng `cfg(miri)` như các tệp K1c khác. KHÔNG thêm
# `kt25_scn` (đọc tệp — test I/O) và không chạy `l1_k1c`.
# **KT-29** (K1C-PLAN §5 KT-29 DoD 9): thêm `kt29_smp` (SMP 1/2/4/8 + push migration; fuzz
# tự giảm còn 3 seed × 8 op bằng `cfg(miri)`, stable vẫn 1.000 × 64 × 4). KHÔNG thêm
# `l1_k1c` (1.000 seed — chạy ở gate/nightly --l1, không dưới Miri).
# **KT-43** (K2-PLAN §4.2 D8 — Miri **toàn bộ** tập ảnh hưởng K2): thêm 4 tệp còn thiếu của
# K2 (`kt36_frame`, `kt37_pagetable`, `kt38_vspace`, `kt39_wx`) + crate `vifast-pte` (KT-35).
# Các tệp tự giảm seed/property bằng `cfg(miri)` như KT-36..42 (D2-47(a)); **không** thêm
# `kt42_scn`/`kt43_scn` (đọc tệp) và **không** chạy `l1_k1c` 1.000 seed dưới Miri (lần chạy
# mẫu KT-43 có env riêng, log `JOURNAL/kt43-miri-l1.log`).
# **KT-40** (K2-PLAN §3 KT-40): thêm `kt40_tlb` (TLB 16 entry/hart + shootdown/ack + deadlock;
# property tự giảm còn 2 hart × 150 vòng và ca cạn 256 ASID tự bỏ bằng `cfg(miri)`).
# **KT-41** (K2-PLAN §3 KT-41; D2-65 Q6): thêm `kt41_vmfault` (FaultKind::Vm model-only, 3
# reason NotMapped/Permission/Wx, fault_ep/K1c, resume, C2; property tự giảm còn 150 vòng
# bằng `cfg(miri)`).
# **KT-42** (K2-PLAN §3 KT-42): thêm `kt42_vmcheck` — một cửa `check_vm` ở cổng trên trạng
# thái VM đầy đủ (Frame 3 cỡ, 2 VSpace shared read-only, TLB, shootdown). KHÔNG thêm
# `kt42_scn` (đọc tệp — test I/O); unit test `check_vm` nằm trong `--lib` đã có ở trên.
# **KT-30** (K1C-PLAN §5 KT-30 DoD 8): thêm `-p vifast-sync` (MCS lock + Mailbox MPSC; test
# `kt30_stress` 4 luồng tự gạt bằng `#![cfg(not(miri))]` nên Miri chỉ chạy phần single-thread).
# **KT-419b** (`D2-275` duyệt): `core_io`/`invoke_io` nằm dưới `#![forbid(unsafe_code)]`, 0 raw
# pointer/alloc/IO, 20 ca host tất định ⇒ đủ điều kiện Miri; nhưng `MANIFEST` là workspace `v2/`
# (không chứa `vifast-core`) nên chạy riêng với manifest kernel. Trước `KT-419g` bảng IOVA chưa
# từng qua Miri (review W8i F3/F5).

# **KT-29** (K1C-PLAN §5 KT-29 DoD 8) — L1 theo `smp`: driver `tests/l1_k1c.rs` đọc
# `VIFAST_SMP`/`VIFAST_SEEDS`; mặc định 10.000 seed × smp 1,2,4,8. `gate --fast` KHÔNG gọi
# lệnh này (vẫn 1.000 seed/smp 1 qua env mặc định của test `l1_k1c`). 100.000 seed là cổng
# cuối phase §7.1, chạy bằng `--seeds 100000` khi tới cổng — không nhét vào `--fast`.
run_nightly_l1_driver() { # <seeds> <smp> — driver L1 theo smp (KT-29/D2-53 Q13)
    local seeds="$1" smp="$2" t0 t1
    echo "== L1 (KT-29): seeds=$seeds smp=$smp; driver tests/l1_k1c.rs =="
    t0="$(date +%s)"
    if ! VIFAST_SEEDS="$seeds" VIFAST_SMP="$smp" "$CARGO" test --manifest-path "$MANIFEST" \
        -p vifast-sim driver_smp -- --nocapture; then
        echo "L1: FAIL (seeds=$seeds smp=$smp)" >&2
        return 1
    fi
    t1="$(date +%s)"
    echo "L1: PASS ($((t1 - t0)) s; seeds=$seeds smp=$smp)"
}

# Số core thật của máy (macOS `sysctl`, Linux `nproc` — không dùng flag GNU-only).
miri_ncpu() {
    local n
    n="$( (sysctl -n hw.ncpu 2>/dev/null || nproc 2>/dev/null || echo 1) | head -1)"
    case "$n" in
        '' | *[!0-9]*) n=1 ;;
    esac
    echo "$n"
}

# Số job của pool: `V2_MIRI_JOBS` (để `KT-468` đo A/B) hoặc mặc định **`ncpu - 1`** — `AGENTS.md`
# §9: sim dùng tối đa `số core − 1`. Giá trị lạ ⇒ fail-closed (không âm thầm chạy 1 job).
miri_jobs() {
    local c j="${V2_MIRI_JOBS:-}"
    c="$(miri_ncpu)"
    if [ -n "$j" ]; then
        case "$j" in
            0 | *[!0-9]*)
                echo "v2 miri: V2_MIRI_JOBS='$j' không phải số dương" >&2
                return 1
                ;;
        esac
        echo "$j"
        return 0
    fi
    if [ "$c" -le 1 ]; then
        echo 1
    else
        echo $((c - 1))
    fi
}

# Bảng chọn — **một nguồn duy nhất** cho cả lượt dựng trước lẫn pool. Mỗi dòng:
# `<nhãn>|<mã manifest>|<tham số cargo test>` (`|` không xuất hiện trong nhãn/tham số).
# Nhãn + tham số giữ **nguyên văn** 27 lệnh tuần tự cũ (KT-17/KT-23..KT-43) + mục `vifast-core
# io419b`; **thứ tự cũng giữ nguyên** để log hai lần chạy vẫn so sánh được.
miri_selection_plan() {
    printf '%s|%s|%s\n' \
        'vifast-objmem (lib + alias + fuzz 200 + contract)' ws '-p vifast-objmem' \
        'vifast-sim --lib' ws '-p vifast-sim --lib' \
        'vifast-sim kt16_objmem' ws '-p vifast-sim --test kt16_objmem' \
        'vifast-sim kt09_untyped' ws '-p vifast-sim --test kt09_untyped' \
        'vifast-sim kt09_revoke' ws '-p vifast-sim --test kt09_revoke' \
        'vifast-sim kt10_cnode' ws '-p vifast-sim --test kt10_cnode' \
        'vifast-sim kt17_align' ws '-p vifast-sim --test kt17_align' \
        'vifast-sim kt18_tcb' ws '-p vifast-sim --test kt18_tcb' \
        'vifast-sim kt19_sched' ws '-p vifast-sim --test kt19_sched' \
        'vifast-sim kt20_budget' ws '-p vifast-sim --test kt20_budget' \
        'vifast-sim kt21_donation' ws '-p vifast-sim --test kt21_donation' \
        'vifast-sim kt22_mailbox' ws '-p vifast-sim --test kt22_mailbox' \
        'vifast-sim kt24_ipc' ws '-p vifast-sim --test kt24_ipc' \
        'vifast-sim kt25_ipc2' ws '-p vifast-sim --test kt25_ipc2' \
        'vifast-sim kt26_fault' ws '-p vifast-sim --test kt26_fault' \
        'vifast-sim kt27_notification' ws '-p vifast-sim --test kt27_notification' \
        'vifast-sim kt28_waitaddr' ws '-p vifast-sim --test kt28_waitaddr' \
        'vifast-sim kt29_smp' ws '-p vifast-sim --test kt29_smp' \
        'vifast-sim kt36_frame' ws '-p vifast-sim --test kt36_frame' \
        'vifast-sim kt37_pagetable' ws '-p vifast-sim --test kt37_pagetable' \
        'vifast-sim kt38_vspace' ws '-p vifast-sim --test kt38_vspace' \
        'vifast-sim kt39_wx' ws '-p vifast-sim --test kt39_wx' \
        'vifast-pte (unit + doctest)' ws '-p vifast-pte' \
        'vifast-sim kt40_tlb' ws '-p vifast-sim --test kt40_tlb' \
        'vifast-sim kt41_vmfault' ws '-p vifast-sim --test kt41_vmfault' \
        'vifast-sim kt42_vmcheck' ws '-p vifast-sim --test kt42_vmcheck' \
        'vifast-sync (lib + kt30_sync)' ws '-p vifast-sync' \
        'vifast-core io419b' kernel '-p vifast-core --lib io419b'
}

# Đường manifest theo mã: `ws` = workspace host `v2/Cargo.toml`; `kernel` = workspace bare-metal
# `v2/kernel/Cargo.toml` (mục `vifast-core io419b` chạy manifest riêng từ KT-419b).
miri_manifest() {
    case "$1" in
        ws) printf '%s' "$MANIFEST" ;;
        kernel) printf '%s' "$V2_ROOT/kernel/Cargo.toml" ;;
        *) return 1 ;;
    esac
}

# Chạy **một** mục của bảng chọn, ghi toàn bộ đầu ra vào `$log` (đọc lại theo thứ tự sau pool).
# Trả mã thoát của `cargo miri test` — nơi gọi **không** được nuốt (fail-closed).
miri_run_one() { # <nhãn> <mã manifest> <log> <tham số cargo...>
    local label="$1" tag="$2" log="$3" mf
    shift 3
    if ! mf="$(miri_manifest "$tag")"; then
        echo "v2 miri: mã manifest lạ '$tag' ở mục '$label'" >&2
        return 2
    fi
    echo "--- Miri $label" >"$log"
    "$CARGO" +nightly miri test --manifest-path "$mf" "$@" >>"$log" 2>&1 </dev/null
}

# Dựng **một lần** cho cả tập chọn (KT-462/D2-320): `--no-run` biên dịch shim/phụ thuộc mà **không
# chạy test nào** ⇒ 0 đổi tập chọn, 0 bỏ test, 0 đổi bộ lọc. Kernel là workspace riêng nên dựng
# riêng. Đỏ ở đây ⇒ bước đỏ ngay (không vào pool).
miri_prepare() {
    local t0 t1
    echo "--- Miri prep: cargo +nightly miri test --no-run (workspace v2/)"
    t0="$(now_ms)"
    if ! "$CARGO" +nightly miri test --manifest-path "$MANIFEST" --workspace --no-run -q </dev/null; then
        echo "v2 miri: dựng trước workspace đỏ ('--no-run', workspace v2/)" >&2
        return 1
    fi
    echo "--- Miri prep: cargo +nightly miri test --no-run -p vifast-core --lib (kernel/)"
    if ! "$CARGO" +nightly miri test --manifest-path "$V2_ROOT/kernel/Cargo.toml" \
        -p vifast-core --lib --no-run -q </dev/null; then
        echo "v2 miri: dựng trước 'vifast-core' đỏ ('--no-run', kernel/)" >&2
        return 1
    fi
    t1="$(now_ms)"
    echo "# miri-prep $(((t1 - t0) / 1000))s (2 lượt --no-run: v2/ + kernel/)"
}

# Pool song song `jobs` lệnh (bash 3.2: **không** có `wait -n`; throttle bằng `jobs -pr` — cùng mẫu
# `v2/tools/l1-tier.sh`). Mỗi job ghi `<n>.log` + `<n>.rc` + `<n>.secs`; **không** job nào bị bỏ.
# `$args` cố ý tách từ để giữ nguyên bộ lọc của từng mục (không thêm/bớt tham số nào).
miri_pool() { # <plan> <thư mục log> <jobs>
    local plan="$1" dir="$2" jobs="$3"
    local n=0 label tag args t0 t1 rc
    while IFS='|' read -r label tag args; do
        [ -n "$label" ] || continue
        n=$((n + 1))
        while [ "$(jobs -pr | wc -l | tr -d ' ')" -ge "$jobs" ]; do
            sleep 0.2
        done
        (
            t0="$(now_ms)"
            # shellcheck disable=SC2086
            miri_run_one "$label" "$tag" "$dir/$n.log" $args
            rc=$?
            t1="$(now_ms)"
            printf '%s\n' "$rc" >"$dir/$n.rc"
            printf '%s\n' "$(((t1 - t0) / 1000))" >"$dir/$n.secs"
        ) </dev/null &
    done <"$plan"
    wait
}

# Đọc kết quả pool, in log từng mục theo **đúng thứ tự** bảng chọn (log hai lần chạy vẫn so được),
# in `# miri-step-time <giây>` cho từng mục. Fail-closed: thiếu `.rc` (job chết) hoặc rc != 0 ⇒ in
# log đỏ + trả 1; **không** bỏ qua, không retry (`D2-07`).
miri_report() { # <plan> <thư mục log>
    local plan="$1" dir="$2"
    local n=0 label tag args rc secs bad=0
    while IFS='|' read -r label tag args; do
        [ -n "$label" ] || continue
        n=$((n + 1))
        rc="$(cat "$dir/$n.rc" 2>/dev/null || true)"
        secs="$(cat "$dir/$n.secs" 2>/dev/null || true)"
        case "$rc" in
            '' | *[!0-9]*) rc=1 ;;
        esac
        case "$secs" in
            '' | *[!0-9]*) secs=0 ;;
        esac
        [ -f "$dir/$n.log" ] && cat "$dir/$n.log"
        if [ "$rc" -eq 0 ]; then
            echo "--- Miri $label: OK"
        else
            echo "--- Miri $label: FAIL (rc=$rc)" >&2
            bad=$((bad + 1))
        fi
        echo "# miri-step-time $secs $label"
    done <"$plan"
    [ "$bad" -eq 0 ]
}

run_nightly_miri() {
    local tmpd jobs total t0 t1 nplan
    require_miri_toolchain "v2 nightly --only-miri" || return $?
    echo "== Miri (D2-47(a)): tập chọn KT-17/KT-23..KT-43; KHÔNG L1 100k/mutation/soak =="
    echo "== KT-462 (D2-320): dựng một lần + pool song song (ncpu - 1); 0 bỏ test, 0 đổi bộ lọc =="
    jobs="$(miri_jobs)" || return 1
    tmpd="$(mktemp -d "${TMPDIR:-/tmp}/v2miri.XXXXXX")" || return 1
    if ! miri_selection_plan >"$tmpd/plan.tsv"; then
        rm -rf "$tmpd"
        echo "v2 miri: không dựng được bảng chọn" >&2
        return 1
    fi
    nplan="$(wc -l <"$tmpd/plan.tsv" | tr -d ' ')"
    echo "# miri-jobs $jobs (ncpu=$(miri_ncpu)); $nplan lệnh trong tập chọn"
    t0="$(now_ms)"
    if ! miri_prepare; then
        rm -rf "$tmpd"
        return 1
    fi
    if ! miri_pool "$tmpd/plan.tsv" "$tmpd" "$jobs"; then
        rm -rf "$tmpd"
        return 1
    fi
    t1="$(now_ms)"
    total=$(((t1 - t0) / 1000))
    if ! miri_report "$tmpd/plan.tsv" "$tmpd"; then
        echo "# miri-logdir $tmpd (giữ để điều tra; KHÔNG retry — D2-07)" >&2
        echo "Miri: FAIL (${total}s; $nplan lệnh, jobs=$jobs)" >&2
        return 1
    fi
    echo "# miri-total ${total}s (jobs=$jobs; $nplan/$nplan lệnh OK)"
    rm -rf "$tmpd"
    echo "Miri: PASS (${total}s; không mutation/soak/L1 100k)"
}
