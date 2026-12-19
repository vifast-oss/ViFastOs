#!/usr/bin/env bash
# SPDX-License-Identifier: MIT OR Apache-2.0
# KT-333d (D2-245) — **hàm bước của `gate --fast`/`gate --dev`** (L0 song song, L0 kernel, L1,
# selftest runner/QEMU/persist/git-guard, QEMU smoke T1) + `l0_test_parallel` (KT-242 P1).
# Thân hàm **nguyên văn** bản cũ trong `bin/vifast`.
# --- `gate --fast` ---
step_l0() { l0_test_parallel; }
step_l0_kernel() {
    # D2-253/D2-262: `Cargo.toml` đặt `exclude = ["kernel"]` nên `-p vifast-core` và
    # `-p vifast-ktest` từng bị L0 kernel bỏ sót — thêm vào đây để L0 phủ hai crate đó.
    # **Không** chép số test viết tay (bản cũ ghi số đã stale): bằng chứng là dòng `# L0: … N test`
    # do cổng in (sàn `L0_TESTS_MIN` trong `consts.sh`) và log T2 gần nhất trong `agent/JOURNAL/`.
    # 0 bước cổng mới: cùng lệnh `cargo test`.
    # **KT-00 (2026-11-29, W8c)** — `vifast-core` có ca khẳng định **delta** trên bộ đếm toàn cục
    # (`invoke::stats()`) mà `STATS_LOCK` chỉ phủ ca tự giữ khoá; chạy đa luồng làm ca khác lệch
    # (`capalloc_tests::cnode_ca_am_ma_loi` đỏ 5≠3 trên T1 KT-408f dù 0 đổi mã core). Đây **cùng
    # lớp** đã vá ở `l0_test_parallel` (`V2_TEST_ONE=vifast_core`, `4f6acb02`) nhưng bước này lọt.
    # Một test-thread cho cả lượt kernel workspace: các ca nhỏ, chi phí không đáng kể; **không** nới
    # khẳng định nào.
    "$CARGO" test --manifest-path "$V2_ROOT/kernel/Cargo.toml" \
        -p vifast-plat-common -p vifast-plat-aarch64 -p vifast-plat-x86_64 \
        -p vifast-plat-riscv64-logic -p vifast-core -p vifast-ktest -- --test-threads=1
}
step_l1() {
    local t0 t1 out
    t0="$(now_ms)"
    if out="$("$CARGO" test --manifest-path "$MANIFEST" -p vifast-sim l1_ -- --nocapture 2>&1)"; then
        # **KT-00 (2026-11-27, audit hạ tầng)** — bản cũ `grep … || true` nuốt đúng dòng bằng
        # chứng duy nhất: test bị `#[ignore]`/đổi tên ⇒ cargo exit 0, cổng vẫn in "L1: OK" với
        # **0 seed**. Nay bắt buộc có đúng dòng "# L1 OK: 1000 seed, <n> trace" (L1-smoke, D2-256).
        if ! printf '%s\n' "$out" | grep -qE '^# L1 OK: 1000 seed, [0-9]+ trace'; then
            printf '%s\n' "$out"
            echo "--- L1: FAIL — không thấy dòng '# L1 OK: 1000 seed, <n> trace' (0 ca/seed?)" >&2
            return 1
        fi
        printf '%s\n' "$out" | grep -E "^# L1 OK"
        t1="$(now_ms)"
        echo "--- L1: OK ($((t1 - t0)) ms, đo bởi cổng)"
        return 0
    fi
    printf '%s\n' "$out"
    echo "--- L1: FAIL"
    return 1
}
step_selftest_ktest() { bash "$V2_ROOT/test/boot/selftest.sh"; }
step_guard() { bash "$V2_ROOT/test/boot/guard_selftest.sh"; }
step_pre_measure() { bash "$V2_ROOT/tools/pre-measure.sh" --selftest; }
step_pin_artifact() { bash "$V2_ROOT/tools/pin-artifact.sh" --selftest; }
step_algo_strict() { bash "$V2_ROOT/test/boot/algo-strict.sh"; }
step_persist_red() { bash "$V2_ROOT/test/boot/persist-umode.sh" --red-selftest; }
# **`KT-423j`** — validator của runner `rng.sh` (entropy U-mode) có răng: 1 ca dương + 15 ca âm,
# **0 QEMU** (~1,4 s) ⇒ chạy ở **cả T1 và T2**; cần cổng gọi để `check-selftest-wiring` không báo mồ côi.
step_rng_red() { bash "$V2_ROOT/test/boot/rng.sh" --red-selftest; }
# **`KT-424`** — `vishell` + `u1b-demo` trong ảnh `product-all` (4 boot thật, TAP 23/23, ~2 phút).
step_vishell_run() { bash "$V2_ROOT/test/boot/vishell.sh"; }
# **KT-245** (D2-196): tự kiểm validator của runner virtio-net — chứng minh bộ kiểm **không
# rỗng** (5 đột biến log tốt + ca âm "PASS giả" đều phải bị từ chối). Không QEMU, không sửa cây.
# **KT-250** (D2-195): runner QEMU aarch64 — build ảnh `vifast-kbin-aarch64`, boot, TAP 5 ca,
# 5 ca âm (marker sai/thiếu ok/not ok/plan sai/log rỗng). ~10 s; chạy ở **cả T1 và T2**.
step_aarch64() { bash "$V2_ROOT/test/boot/run-aarch64.sh"; }
# **KT-246** (D2-196): runner virtio-net **đầy đủ** — ca dương (DHCP+ARP+ping) + 2 ca âm, 3 boot
# QEMU (~40 s) ⇒ chỉ T2 (thêm vào `V2_T2_ONLY_STEPS`).
# **KT-257** (D2-201): runner QEMU x86_64 — build ảnh `vifast-kbin-x86_64`, boot long mode, marker,
# 5 ca âm. ~10 s; chạy ở **cả T1 và T2**.
step_x86_64() { bash "$V2_ROOT/test/boot/run-x86_64.sh"; }
# **KT-255** (D2-200): runner virtio-input — QEMU + monitor `sendkey`, 5 TAP + ca âm (~4 s) ⇒ T2.
step_input_run() { bash "$V2_ROOT/test/boot/input.sh"; }
# **KT-256** (D2-200): kiểm máy "ảnh sản phẩm **không** có `--cfg test`" — build thật (~40 s) ⇒ T2.
step_no_cfg_test() { python3 "$V2_ROOT/tools/check-no-cfg-test.py"; }
# Tự kiểm **validator** (không build, không QEMU) — KT-134 đòi mọi script có cờ tự kiểm phải có
# cổng gọi; hai bước dưới đây là bản rẻ của KT-255/KT-256, chạy ở **cả T1 và T2**.
step_input_red() { bash "$V2_ROOT/test/boot/input.sh" --red-selftest; }
step_no_cfg_test_red() { python3 "$V2_ROOT/tools/check-no-cfg-test.py" --selftest; }
# **G2 (audit test 2026-11-28)** — hai leg QEMU `-cpu max` (`x86_64` SMEP/SMAP + 2 ca âm thật,
# `aarch64` PAN + data abort thật). Trước bước này, nơi **duy nhất** pin `cs=0x23/ss=0x1b` và kiểm
# hardening thật là script **mồ côi**; nay là bước 87 của T2 (làn `sau6`, T1 bỏ).
step_hardening_max() { bash "$V2_ROOT/test/boot/hardening-max.sh"; }
# **G1 (KT-408f/D2-264)** — ảnh sản phẩm hợp nhất riscv64 (`product-all`: FS + netsrv U-mode + exec)
# boot thật + 3 ca âm. Runner đọc uỷ quyền khoá máy đo do `do_gate_fast` export.
# **T2 2026-12-19** — bước 88 dựng `vifast-kbin-riscv64` vào `kernel/target` dùng chung; chạy song song với
# nhóm `sau6` (product-general/desktop...) cũng dựng triple đó ⇒ ảnh có thể bị ghi đè giữa build/boot
# (T2 thấy `product-all` exec u1a `NotEnoughMemory` với frames=190 thay vì ~62). Cô lập target riêng
# như các bước KT-840/KT-842; vẫn giữ cổng TCP 45678 cùng làn `sau2` với hardening-max.
step_product_riscv64() {
    CARGO_TARGET_DIR="$V2_ROOT/target-task/kt408f" \
        bash "$V2_ROOT/test/boot/product-riscv64.sh"
}
# **KT-449 / `D2-318` + `D2-319`** — ảnh `product-general` (`Machine<UntypedStore>`) chạy
# đồng thời `namesrv` + `netsrv` + `fs_qemu` + `vishell` + `bigfile` trên QEMU riscv64 (~40 s),
# kèm hai ca âm (không NIC, sai thứ tự) chạy trong cùng runner. Khoá chống hồi quy vĩnh viễn.
step_product_general() { bash "$V2_ROOT/test/boot/product-general.sh"; }
# **`KT-829`** (DM-02/U3) — ảnh `product-desktop`: `termsrv` (ô 6) vẽ terminal đồ hoạ sống
# (phím `virtio-keyboard` → `term.get` → `shell`; output phản chiếu lên `virtio-gpu`),
# bằng chứng PPM cấu trúc + ca âm vắng thiết bị chạy serial-only (2 lần boot QEMU).
step_desktop() { bash "$V2_ROOT/test/boot/desktop.sh"; }
# **`KT-840`** — bằng chứng **chuột/tablet** (`virtio-tablet-pci` + QMP `input-send-event`):
# click mục Files/panel Terminal/dialog Confirm + 2 ảnh PPM `desktop_ppm.py` + ca âm vắng tablet.
# **KT-840** — target dir riêng cho bước chuột: tránh đua ghi ảnh `vifast-kbin-riscv64` dùng
# chung `kernel/target` giữa các làn của T2 (đã gặp thật: `desktop sync` boot ra ảnh
# `product-general` — xem `agent/JOURNAL/kt840-chuot-tablet-20261218.md` §5).
step_desktop_mouse() {
    CARGO_TARGET_DIR="$V2_ROOT/target-task/kt840-mouse" \
        bash "$V2_ROOT/test/boot/desktop-mouse.sh"
}
# **`KT-835b`** — harness 2-boot **xoá bền** Files thật trên `product-desktop` (18 TAP): boot 1
# `delete` qua Confirm → `unlink`+`sync`, đối chiếu `vifast-fsutil` + `/audit.log`; boot 2 cùng đĩa.
# Target dir riêng (như `step_desktop_mouse`) để không ghi đè ảnh `kernel/target` dùng chung.
step_desktop_delete_persist() {
    CARGO_TARGET_DIR="$V2_ROOT/target-task/kt835b" \
        bash "$V2_ROOT/test/boot/desktop-delete-persist.sh"
}
# **`KT-841a`** — Ctrl-C (`0x03`) qua bàn phím đồ hoạ: huỷ dòng, prompt lại, `foo\x03echo ok`
# chỉ chạy `echo ok`; `--selftest` kiểm parser log đỏ/xanh (không QEMU).
step_shell_ctrlc() { bash "$V2_ROOT/test/boot/shell-ctrlc.sh"; }
# **`KT-842`** — Editor buffer cố định 512 B + clipboard 256 B (`Alt+E` mở, `Alt+C` copy,
# `Alt+V` paste, `Ctrl+S` lưu, `Esc` đóng) + Agent `save` qua `pending_confirm`; target dir
# riêng để không ghi đè ảnh `kernel/target` dùng chung giữa các làn T2.
step_editor() {
    CARGO_TARGET_DIR="$V2_ROOT/target-task/kt842" \
        bash "$V2_ROOT/test/boot/editor.sh"
}
# **`KT-843`** (`DM-06`) — shell ghi đè cùng kích thước + tạo tệp mới ⇒ panel Files tự refresh
# (`files refresh gen=…`), `fsutil` đối chiếu, audit không kích vòng reload; harness tự dùng
# `target-task/kt843` riêng.
step_files_watch() { bash "$V2_ROOT/test/boot/fs-watch.sh"; }
# **`KT-845`** (`DM-05`) — heartbeat & tự nhả writer lease khi mất mạng/ngắt đột ngột: 2 WS
# client qua relay, A giữ lease rồi im lặng ⇒ `Lease None` sau ~15 s (B heartbeat không kéo dài),
# kill WS ⇒ nhả ngay; harness tự dùng `target-task/kt845` riêng.
step_desktop_lease_timeout() { bash "$V2_ROOT/test/boot/desktop-lease-timeout.sh"; }
# **`KT-846a`** — relay chỉ nhận `role=remote|agent&id=N` (403 `role=local`/role lạ trước
# upgrade), 2 WS client đồng thời, Local native cướp lease; SKIP tách actor thật trong guest
# (thuộc `KT-846b`). Tự dùng `target-task/kt846a` riêng.
step_desktop_actor_roles() { bash "$V2_ROOT/test/boot/desktop-actor-roles.sh"; }
# **`KT-844b`** (`DM-07`) — `socket.vidl` `listen`/`accept` + shell `listen <port>`: 5 lượt tuần
# tự accept/echo/close + listen lại cùng cổng + 2 kết nối đồng thời (backlog slirp). Tự dùng
# `target-task/kt844b` riêng; ảnh `product-general`.
step_net_listen() { bash "$V2_ROOT/test/boot/net-listen.sh"; }
# **`KT-846b`** (`DM-07`) - WS /ws truc tiep trong guest (3 slot, role gate, da client)
# qua socket.vidl; anh product-desktop + hostfwd 8080; tu dung target-task/kt846b rieng.
step_guest_ws_direct() { bash "$V2_ROOT/test/boot/guest-ws-direct.sh"; }
# **`KT-841b`** (`DM-04`) - Resize terminal (term.vidl resize/get_size) qua Web UI/Agent:
# 9 TAP, driver 120 ms/action (workaround DM-17), heap 0 tang; tu dung target-task/kt841b rieng.
step_term_resize() { bash "$V2_ROOT/test/boot/term-resize.sh"; }
step_shell_ctrlc_red() { bash "$V2_ROOT/test/boot/shell-ctrlc.sh" --selftest; }
# **`KT-831` A4** — e2e đồng bộ 2 chiều Native ↔ Web/Agent (15 checks): boot `product-desktop`
# qua serial TCP + relay hub + WS Node; kiểm Policy/Confirm/Audit/Lease, delta reconnect, heap 64K.
step_desktop_sync() { bash "$V2_ROOT/test/boot/desktop-sync.sh"; }
# **`KT-742` B4** — audit bền trên `fssrv`: 2 boot `product-desktop` cùng đĩa, audit seq bền
# qua reboot + marker `audit-durable`; 10 TAP check.
step_audit_persist() { bash "$V2_ROOT/test/boot/audit-persist.sh"; }
# **KT-451 / `D2-318`** — hook IOMMU (bốn syscall `IOSpace.*`/`Frame.*Io`) do **U-mode thật** gọi
# trên QEMU `-device virtio-iommu-pci` (~25 s) + ca âm DMA `canary_intact=1`.
step_iommu_user() { bash "$V2_ROOT/test/boot/iommu-user.sh"; }
# **`KT-473c`** (`D2-324` Đợt 3c Slot 2b) — ảnh **`product-smp`**: bộ lập lịch SMP thật
# (`-smp 1/2/4/8`, per-hart `.perhart` của `KT-473b` + hart phụ vào `run_hart`). Chỉ tiêu:
# `-smp 2/4` có `u_harts>=2`, `switch>=1`, `refuse=0`, `# tlb: acks>0 timeouts=0`, halt sạch,
# 0 PANIC; `-smp 1` giữ `u_harts=1`; ca âm `--negative single-hart` **phải ĐỎ** ở `u_harts>=2`.
# 3 boot dương + 1 boot ca âm (tuần tự, 1 QEMU/lúc) ⇒ T2.
step_product_smp() { bash "$V2_ROOT/test/boot/product-smp.sh" --negative single-hart; }
# **KT-263/760**: runner virtio-gpu — QEMU **5 lần boot** + `screendump` PPM + 3 bộ chấm điểm ảnh
# (bốn vùng màu, terminal 8×8, phím→pixel, cây UI 16×16) ⇒ T2; thời gian lấy từ `# step-time` lần T2 kế.
step_gpu_run() { bash "$V2_ROOT/test/boot/gpu.sh"; }
# **KT-333c (D2-243 mục 3b)** — `gpu-x86_64.sh` vào T2 **kèm ca âm "không GPU"**: ảnh build
# không feature `gpu` nhưng QEMU vẫn có `-device virtio-gpu-pci` ⇒ bộ kiểm phải ĐỎ (không PASS giả).
# Đo được **21 s** cho ca dương (fresh worktree, 2026-11-22) + ~10 s ca âm ⇒ dưới trần 60 s.
step_gpu_x86_64() { KT337_NEGATIVE=1 bash "$V2_ROOT/test/boot/gpu-x86_64.sh"; }
step_gpu_red() { bash "$V2_ROOT/test/boot/gpu.sh" --red-selftest; }
# **KT-265**: tự kiểm bộ đo aarch64 (không build, không QEMU) — soak 1.000 và budget chỉ chạy
# `--selftest` ở cổng; soak thật là bước bàn giao riêng (`soak-aarch64.sh 1000 3`).
step_a64_soak_selfcheck() { bash "$V2_ROOT/test/boot/soak-aarch64.sh" --selftest; }
step_a64_budget() { bash "$V2_ROOT/test/boot/budget-aarch64.sh" --selftest; }
# **KT-340a** (D2-236): tự kiểm bộ đo ngân sách **x86_64** (e_machine=62, `.smp_stacks` riêng,
# ca âm 300 KiB `.bss` + ca âm arch) — thuần bash, không build, không QEMU.
step_x64_budget() { bash "$V2_ROOT/test/boot/budget-x86_64.sh" --selftest; }
# **KT-267 (c)**: lớp dep-info thấy mã chỉ tồn tại dưới feature của ảnh sản phẩm (`product-fs`).
# Tốn thêm ~20 s ấm ⇒ chỉ T2.
step_wake_depinfo_product_fs() { python3 "$V2_ROOT/tools/check-wake-depinfo.py" --product-fs; }
# **KT-293/296**: selftest của `soak-x86_64.sh` (thuần bash, ~0,3 s) — nối vào cổng để **xoá**
# miễn trừ tạm thời trong `check-selftest-wiring.py`.
step_x64_soak_selfcheck() { bash "$V2_ROOT/test/boot/soak-x86_64.sh" --selftest; }
step_persist_crash() { bash "$V2_ROOT/test/boot/persist-umode.sh" --crash; }
# **`KT-698`** — persist **bảy pha** (`K6R-04`, tiêu chí `C8`; runner thêm ở KT-696): tám boot
# QEMU thật trên **một** ảnh đĩa, mỗi pha ghi/sửa ở boot này rồi đọc lại ở boot sau, kèm
# `vifast-fsutil get` từng byte + `fsck` **phía host** sau mỗi boot (độc lập kernel). Chạy thật
# mỗi `gate --fast`; T1 bỏ theo tên trong `V2_T2_ONLY_STEPS`. Không retry: runner trả 2 khi thiếu
# môi trường (QEMU/cargo) và 1 khi có pha đỏ — cổng giữ nguyên mã thoát đó.
step_persist_phases() { bash "$V2_ROOT/test/boot/persist-umode.sh" --phases 7; }
step_selfbreak() { bash "$V2_ROOT/test/rules/selfbreak.sh"; }
step_neg1() { bash "$V2_ROOT/tools/git-guard/neg-test.sh"; }
step_neg2() { bash "$V2_ROOT/tools/git-guard/neg-test.sh" --selftest-parallel; }
step_neg3() { bash "$V2_ROOT/tools/git-guard/neg-test-kt85b.sh"; }
step_qemu_smoke() { bash "$V2_ROOT/test/boot/ktest.sh" 1 1; }

# **KT-242 (P1)** — chạy **song song** các binary test của L0 thay vì để cargo chạy lần lượt.
#
# Vì sao: `cargo test --workspace` chạy **từng binary một**; đo trên cây hiện tại (20/11):
# 111 binary, tổng thời gian test **256,5 s**, cộng ~33 s khởi chạy ⇒ ~290 s trên **1 nhân**
# trong khi máy có 12 nhân. Chạy 92 binary với `-P 8` (đo dưới tải) còn **103 s**.
#
# Ngữ nghĩa **không đổi**: cùng binary, cùng test, cùng assert, cùng seed, cùng mã thoát.
# Chỉ đổi *thứ tự/đồng thời*. Ba điều kiện an toàn:
#   1. **Doc-test** không nằm trong binary ⇒ chạy riêng `cargo test --workspace --doc`
#      (nếu bỏ bước này là **mất phủ** 19 suite doc-test).
#   2. **Binary nhạy thời gian** (`kt30_stress` biên 3 s, `spsc` hạn 10 s) chạy **một mình**,
#      không song song — dưới tải chúng đỏ oan (D2-116/D2-141). Danh sách: `V2_TEST_SERIAL`.
#   3. Mỗi binary ghi log + mã thoát **riêng**; gộp sau khi chạy xong ⇒ không đua tệp.
#
# Tinh chỉnh: `V2_TEST_JOBS` (mặc định 6), `V2_TEST_THREADS` (mặc định rỗng = để libtest tự
# chọn `num_cpus`), `V2_TEST_SERIAL` (mặc định "kt30_stress spsc").
l0_test_parallel() {
    local jobs="${V2_TEST_JOBS:-6}" threads="${V2_TEST_THREADS:-}"
    local serial_pat="${V2_TEST_SERIAL:-kt30_stress spsc}"
    # **KT-00 (2026-11-27)** — binary test có ca khẳng định **delta** trên bộ đếm toàn cục
    # (`invoke::stats()`) mà `STATS_LOCK` chỉ phủ được các ca *tự* giữ khoá: ca mới (hoặc ca
    # quên khoá) chạy song song vẫn làm lệch `== base + n` của ca khác. Đo được 2 lần T2 đỏ:
    # `ptmap_tests::pt_map_chuyen_du_ba_khoa_va_tra_value` @60aba561 và
    # `capalloc_tests::cnode_ca_am_ma_loi` @075b0639. Chạy **1 test-thread** cho binary này là
    # cách duy nhất phủ **toàn bộ** lớp race mà **không** nới khẳng định nào.
    local one_pat="${V2_TEST_ONE:-vifast_core}"
    local serial_all="${V2_TEST_SERIAL_ALL:-0}"
    local ncpu tmpd rc=0 t0 t1 nrun=0 nfail=0 ntest=0 b pkg n r
    local PY
    PY="$(find_python)" || {
        echo "L0: cần python ≥ 3.11 có tomllib để đọc --message-format=json" >&2
        return 1
    }
    ncpu="$(sysctl -n hw.ncpu 2>/dev/null || nproc 2>/dev/null || echo 4)"
    # **A0 duyệt (2026-11-20)**: giới hạn **tổng** mức song song, không chỉ số process.
    # `jobs` binary × `threads` test-thread mỗi binary ≤ ncpu. Mặc định chia đều; đặt
    # `V2_TEST_THREADS` để ép một giá trị (dùng cho phép đo D).
    if [ -z "$threads" ]; then
        threads=$((ncpu / jobs))
        [ "$threads" -lt 1 ] && threads=1
    fi
    tmpd="$(mktemp -d "${TMPDIR:-/tmp}/v2l0.XXXXXX")" || return 1
    t0="$(now_ms)"

    # 1) Biên dịch toàn bộ test target (cargo tự song song theo crate).
    if ! "$CARGO" test --manifest-path "$MANIFEST" --workspace --no-run \
            --message-format=json >"$tmpd/build.json" 2>"$tmpd/build.err"; then
        cat "$tmpd/build.err" >&2
        rm -rf "$tmpd"
        return 1
    fi
    t1="$(now_ms)"
    echo "# L0: biên dịch xong sau $((t1 - t0)) ms"

    # 2) Danh sách binary test + **thư mục gói** (cwd mà cargo dùng khi chạy test).
    #    - Chỉ lấy artifact của **lần build hiện tại** (`--message-format=json` của chính
    #      lệnh vừa chạy), không quét binary cũ trong target dir.
    #    - Ghi **NUL-separated** để đường dẫn có dấu cách vẫn đúng.
    #    - Vì sao cần cwd: một số test đọc đường dẫn **tương đối** (`../../agent/QUEUE.md`);
    #      cargo chạy binary với cwd = thư mục gói, nên runner phải làm y hệt — nếu không,
    #      test đỏ oan (đo được: `so_that_v2_doc_duoc_va_viscript_da_tach`).
    "$PY" - "$tmpd/build.json" >"$tmpd/bins" <<'PYEOF'
import json, os, sys
seen = set()
out = sys.stdout
for line in open(sys.argv[1], encoding="utf-8", errors="replace"):
    try:
        m = json.loads(line)
    except Exception:
        continue
    if m.get("reason") != "compiler-artifact":
        continue
    if not m.get("profile", {}).get("test"):
        continue
    e = m.get("executable")
    if not e or e in seen:
        continue
    seen.add(e)
    pkg = os.path.dirname(m.get("manifest_path") or "")
    out.write("%s\0%s\0" % (e, pkg))
PYEOF
    if [ ! -s "$tmpd/bins" ]; then
        echo "L0: không lấy được binary test nào từ cargo (build.json rỗng?)" >&2
        rm -rf "$tmpd"
        return 1
    fi

    # 3) Tách binary nhạy thời gian ra khỏi lô song song (hoặc tất cả nếu ép tuần tự).
    : >"$tmpd/serial"
    : >"$tmpd/one"
    : >"$tmpd/par"
    while IFS= read -r -d '' b && IFS= read -r -d '' pkg; do
        n="$(basename "$b")"
        if [ "$serial_all" = "1" ]; then
            printf '%s\0%s\0' "$b" "$pkg" >>"$tmpd/serial"
            continue
        fi
        case " $one_pat " in
            *" ${n%%-*} "*) printf '%s\0%s\0' "$b" "$pkg" >>"$tmpd/one"; continue ;;
        esac
        case " $serial_pat " in
            *" ${n%%-*} "*) printf '%s\0%s\0' "$b" "$pkg" >>"$tmpd/serial" ;;
            *) printf '%s\0%s\0' "$b" "$pkg" >>"$tmpd/par" ;;
        esac
    done <"$tmpd/bins"

    # 4) Runner một binary: cwd = thư mục gói (như cargo), log riêng, mã thoát riêng.
    #    Mã thoát được ghi ra tệp `.rc` để **không** bị pipeline/xargs che mất.
    cat >"$tmpd/run-one.sh" <<'SHEOF'
#!/bin/sh
d="$1"; b="$2"; pkg="$3"; n="$(basename "$b")"
if [ ! -x "$b" ]; then
    echo "L0: binary không chạy được: $b" >"$d/$n.log" 2>&1
    echo 126 >"$d/$n.rc"
    exit 0
fi
if [ -n "$pkg" ]; then
    cd "$pkg" || { echo "L0: không vào được thư mục gói: $pkg" >"$d/$n.log" 2>&1; echo 97 >"$d/$n.rc"; exit 0; }
fi
if [ -n "${V2_TEST_THREADS:-}" ]; then
    "$b" --test-threads="$V2_TEST_THREADS" >"$d/$n.log" 2>&1
else
    "$b" >"$d/$n.log" 2>&1
fi
echo $? >"$d/$n.rc"
SHEOF
    chmod +x "$tmpd/run-one.sh"

    # 5) Chạy: lô song song trước, rồi các binary nhạy thời gian chạy một mình.
    if [ -s "$tmpd/par" ]; then
        V2_TEST_THREADS="$threads" xargs -0 -P "$jobs" -n 2 sh "$tmpd/run-one.sh" "$tmpd" \
            <"$tmpd/par" || echo "# L0: cảnh báo — xargs trả mã khác 0 (kiểm từng .rc bên dưới)" >&2
    fi
    while IFS= read -r -d '' b && IFS= read -r -d '' pkg; do
        V2_TEST_THREADS="$threads" sh "$tmpd/run-one.sh" "$tmpd" "$b" "$pkg"
    done <"$tmpd/serial"
    while IFS= read -r -d '' b && IFS= read -r -d '' pkg; do
        V2_TEST_THREADS=1 sh "$tmpd/run-one.sh" "$tmpd" "$b" "$pkg"
    done <"$tmpd/one"

    # 6) Gộp kết quả: đỏ / không chạy được / bị signal ở **bất kỳ** binary nào ⇒ L0 đỏ.
    while IFS= read -r -d '' b && IFS= read -r -d '' pkg; do
        n="$(basename "$b")"
        nrun=$((nrun + 1))
        if [ ! -f "$tmpd/$n.rc" ]; then
            nfail=$((nfail + 1))
            echo "--- L0: ĐỎ $n (không có mã thoát — binary chưa chạy?)" >&2
            continue
        fi
        r="$(cat "$tmpd/$n.rc")"
        if [ "$r" -ne 0 ]; then
            nfail=$((nfail + 1))
            if [ "$r" -gt 128 ]; then
                echo "--- L0: ĐỎ $n (bị signal $((r - 128)))" >&2
            else
                echo "--- L0: ĐỎ $n (rc=$r)" >&2
            fi
            sed -n '1,200p' "$tmpd/$n.log" >&2
        fi
        # Đếm test **thực thi** (không chỉ đếm binary) để đối chiếu trước/sau.
        if [ -f "$tmpd/$n.log" ]; then
            ntest=$((ntest + $(grep -oE '[0-9]+ passed' "$tmpd/$n.log" 2>/dev/null | awk '{s+=$1} END {print s+0}')))
        fi
    done <"$tmpd/bins"
    t1="$(now_ms)"
    echo "# L0: $nrun binary, $ntest test đã chạy, $nfail đỏ, $((t1 - t0)) ms (jobs=$jobs, threads=$threads, serial_all=$serial_all)"
    # **KT-00 (2026-11-27)** — sàn test (audit test: xoá/bỏ test vẫn xanh). `L0_TESTS_MIN` là
    # ratchet **chỉ tăng**; thêm test không cần sửa, bớt test có chủ ý thì sửa hằng + ghi lý do.
    if [ "$ntest" -lt "${L0_TESTS_MIN:-0}" ]; then
        echo "--- L0: ĐỎ — chỉ $ntest test chạy, dưới sàn $L0_TESTS_MIN (test bị bỏ/xoá âm thầm?)" >&2
        rc=1
    fi
    [ "$nfail" -eq 0 ] || rc=1

    # 7) Doc-test: KHÔNG nằm trong binary test ⇒ phải chạy riêng, nếu không là mất phủ.
    if ! "$CARGO" test --manifest-path "$MANIFEST" --workspace --doc; then
        rc=1
    fi

    rm -rf "$tmpd"
    return "$rc"
}

# **Q-2** (D2-360) — hai runner thật trước đây không nằm trong cổng: fault/pager C6 (KT-711) và
# C5 double-indirect (KT-703). Chạy ở T2 (QEMU độc quyền làn sau6), không đổi ngưỡng runner.
step_product_fault() { bash "$V2_ROOT/test/boot/product-fault.sh"; }
step_uefi_a64() { bash "$V2_ROOT/test/boot/run-aarch64.sh" --firmware uefi; }
step_uefi_x64() { bash "$V2_ROOT/test/boot/run-x86_64.sh" --firmware uefi; }
step_spawn_run() {
    local d rc
    d="$(mktemp -d "${TMPDIR:-/tmp}/spawn-gate.XXXXXX")" || return 125
    Q12_LOGDIR="$d" bash "$V2_ROOT/test/boot/spawn.sh"
    rc=$?
    rm -rf "$d"
    return $rc
}
step_power_run() {
    local d rc
    d="$(mktemp -d "${TMPDIR:-/tmp}/power-gate.XXXXXX")" || return 125
    KT726_LOGDIR="$d" bash "$V2_ROOT/test/boot/power.sh"
    rc=$?
    rm -rf "$d"
    return $rc
}
step_net_nc() {
    local d rc
    d="$(mktemp -d "${TMPDIR:-/tmp}/netnc-gate.XXXXXX")" || return 125
    Q3B_LOGDIR="$d" bash "$V2_ROOT/test/boot/net-nc.sh"
    rc=$?
    rm -rf "$d"
    return $rc
}
step_rtc_run() {
    local d rc
    d="$(mktemp -d "${TMPDIR:-/tmp}/rtc-gate.XXXXXX")" || return 125
    Q5_LOGDIR="$d" bash "$V2_ROOT/test/boot/rtc.sh"
    rc=$?
    rm -rf "$d"
    return $rc
}
step_c5_double() {
    # Không ghi log vào `agent/JOURNAL` (đã commit) khi chạy cổng; target riêng do script tự chọn.
    local d rc
    d="$(mktemp -d "${TMPDIR:-/tmp}/c5-gate.XXXXXX")" || return 125
    KT703_LOGDIR="$d" bash "$V2_ROOT/test/boot/c5-double.sh"
    rc=$?
    rm -rf "$d"
    return $rc
}
