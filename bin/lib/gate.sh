#!/usr/bin/env bash
# SPDX-License-Identifier: MIT OR Apache-2.0
# KT-333d (D2-245/D2-248) — `do_gate_dev` (T1) + `do_gate_fast` (T2).
#
# **Khoá 2 lớp (D2-248 mục 1)**: T2 giữ `measure-lock` EXCLUSIVE + pre-flight `< 1 s` (cây bẩn
# hoặc `df < 5 GiB` ⇒ TỪ CHỐI trước khi chạy bước nào). T1 **không** giành khoá: chỉ kiểm
# `measure_lock_is_held` và **nhường ngay** nếu T2/nightly/soak đang giữ (T1 không phải phép đo).
# **KT-242** — T1: kiểm tích hợp nhanh. Chạy `do_gate_fast` với `V2_TIER=t1` (bỏ các bước
# harness nặng) + một smoke QEMU thật, rồi in bảng tổng có nhãn **T1** rõ ràng.
do_gate_dev() {
    # **KT-333d (D2-248 mục 1b, khoá 2 lớp)** — T1 **KHÔNG** giữ khoá độc quyền nữa: T1 là kiểm
    # tích hợp nhanh (không phải phép đo thời gian), nên nếu giữ khoá toàn thời gian thì 4 slot
    # sub-agent không thể chạy `gate --dev` song song (sự cố 2026-11-22). Lớp 2 chỉ **kiểm**:
    # đang có T2/nightly/soak giữ khoá ⇒ **nhường ngay** (không chạy chồng lên phép đo).
    # `do_gate_fast` bên dưới thấy `V2_TIER=t1` nên cũng không giành khoá.
    v2_lock_t1_guard || return 1
    V2_TIER=t1
    export V2_TIER
    do_gate_fast || return 1
    # Smoke QEMU: 7 ảnh test × 1 boot, smp=1. Đây là bằng chứng "ảnh vẫn boot được", **không**
    # thay ma trận QEMU của T2. QEMU ⇒ làn `sau` (đuôi; trong T1 các làn đuôi khác đã bỏ qua).
    # **KT-250** — id **70** (không phải 58): xem lịch sử — trùng id thì `lane_done` coi bước này
    # đã chạy và **bỏ qua im lặng** QEMU smoke. **KT-333a** kiểm trùng id + số bước tự động.
    lane_step sau 70 "QEMU smoke (T1: 7 ảnh × 1 boot)" step_qemu_smoke
    # **KT-333a** — T1 đăng ký toàn bộ bước của T2 + bước 70 (QEMU smoke); đúng 26 bước bị bỏ
    # theo `V2_T2_ONLY_STEPS` (in rõ `BỎ QUA` + `# gate-steps … skipped=26`, không bỏ âm thầm).
    if [ "$(lane_count)" -ne $((CHECK_STEPS_EXPECTED + GATE_FAST_EXTRA_EXPECTED + 1)) ]; then
        echo "--- LỖI: gate --dev đăng ký $(lane_count) bước, kỳ vọng $((CHECK_STEPS_EXPECTED + GATE_FAST_EXTRA_EXPECTED + 1))" >&2
        return 1
    fi
    lane_run || return 1
    # **KT-00 (2026-11-27)** — audit test: T1 "bỏ đúng 18 bước" chưa có máy kiểm (hằng
    # `T2_ONLY_STEPS_EXPECTED` khai mà không dùng). Đếm tệp `.skip` thật ⇒ lệch là ĐỎ.
    nskip_t1="$(find "$LANE_DIR" -maxdepth 1 -name '*.skip' 2>/dev/null | wc -l | tr -d ' ')"
    if [ "$nskip_t1" -ne "$T2_ONLY_STEPS_EXPECTED" ]; then
        echo "--- LỖI: T1 bỏ $nskip_t1 bước, kỳ vọng $T2_ONLY_STEPS_EXPECTED (D2-256 fail-closed)" >&2
        return 1
    fi
    # Trần id **98** = bước cuối của `gate --fast` (KT-698) + bước 72 của `check` (KT-331).
    # Bản cũ ghi 70 nên **bỏ sót** bước 71 khi đếm — nay đếm đủ, không nới ngưỡng nào.
    [ "$(lane_fails 999)" -eq 0 ] || return 1
    return 0
}

# **KT-333d (D2-248 mục 1a)** — pre-flight **< 1 s** của T2, chạy **trước** bước nào: cây bẩn
# (`dirty != 0`) hoặc đĩa trống `< 5 GiB` ⇒ TỪ CHỐI ngay. Lý do: sự cố 2026-11-22 — `REV-GATE`
# vẫn chạy tiếp vài phút trên cây bẩn rồi mới đỏ, và một đợt tràn ổ đĩa 12 GiB. Không nới ngưỡng:
# cả hai điều kiện là điều kiện **đo được**, không phải "để cổng xanh".
# Chỉ áp cho T2 (T1 được phép chạy trên cây đang sửa — đó là mục đích của T1).
V2_PREFLIGHT_MIN_FREE_GIB="${V2_PREFLIGHT_MIN_FREE_GIB:-5}"
v2_preflight_t2() {
    local dirty df_kb min_kb
    [ "${V2_TIER:-t2}" = "t1" ] && return 0
    # **KT-333e (2026-11-23)** — "bẩn" = có **thay đổi theo dõi** (sửa/đã stage) ⇒ ứng viên đo
    # **không** khớp commit.
    # **F12 (audit hạ tầng 2026-11-28)** — tệp **chưa theo dõi** (`??`) **cũng** làm cây đo khác
    # commit: chúng không vào `commit=`/`dirty=`/`build-inputs` (build-rev băm `git ls-tree HEAD`)
    # nhưng **có** tham gia phép kiểm. Bản cũ chỉ `CẢNH BÁO` ⇒ T2 có thể xanh trên cây khác
    # commit. Nay: `??` ngoài đường build vẫn chỉ cảnh báo (harness ghi log trong lúc đo —
    # `agent`, `docs`, gốc repo), còn `??` **trong đường build**
    # (`{bin,test,tools,kernel,sim,user}`) ⇒ **TỪ CHỐI** (nguồn sự thật: `measure-key.sh --check`).
    dirty="$(git -C "$REPO_ROOT" status --porcelain --untracked-files=no 2>/dev/null || true)"
    if [ -n "$dirty" ]; then
        echo "--- T2 pre-flight: TỪ CHỐI — cây làm việc **bẩn** (dirty != 0). Commit/stash rồi chạy lại (D2-248)." >&2
        printf '%s\n' "$dirty" | sed -n '1,10p' | sed 's/^/    /' >&2
        return 1
    fi
    local untracked
    untracked="$(git -C "$REPO_ROOT" status --porcelain --untracked-files=normal 2>/dev/null | grep -c '^??' || true)"
    if [ "${untracked:-0}" -gt 0 ]; then
        echo "--- T2 pre-flight: CẢNH BÁO — $untracked tệp **chưa theo dõi** (xem \`git status --porcelain | grep '^??'\`)" >&2
    fi
    bash "$V2_ROOT/tools/measure-key.sh" --check "$REPO_ROOT" || return 1
    min_kb=$((V2_PREFLIGHT_MIN_FREE_GIB * 1024 * 1024))
    df_kb="$(df -Pk "$REPO_ROOT" 2>/dev/null | awk 'NR==2 { print $4 }')"
    case "${df_kb:-}" in
        '' | *[!0-9]*) echo "--- T2 pre-flight: không đọc được dung lượng trống (df) — bỏ qua kiểm đĩa (không phải nới ngưỡng đo)" >&2 ;;
        *)
            if [ "$df_kb" -lt "$min_kb" ]; then
                echo "--- T2 pre-flight: TỪ CHỐI — đĩa trống $((df_kb / 1024 / 1024)) GiB < ${V2_PREFLIGHT_MIN_FREE_GIB} GiB (D2-248)." >&2
                echo "    dọn: bash tools/wt.sh prune   (hoặc xoá target-task của task đã merge)" >&2
                return 1
            fi
            ;;
    esac
    return 0
}

do_gate_fast() {
    local fails
    # **F7 (audit hạ tầng 2026-11-28)** — cổng có thể chạy tới **3 QEMU song song** ở các làn đuôi
    # (`sau5` + `sau6`, AGENTS §7), nên guard của làn này thấy QEMU của làn kia là "lạ". Cho phép
    # tối đa 3 (mặc định ngoài cổng là 1, tức đo độc quyền) — **không** tha QEMU mồ côi `ppid=1`,
    # không tha `total > 3`, không tha load 1 phút > ncpu.
    export V2_INFRA_FOREIGN_ALLOW="${V2_INFRA_FOREIGN_ALLOW:-2}"
    # KT-333c (D2-243 mục 3a) — **fail-closed** ngay đầu T2: hai `gate --fast` song song làm
    # git-guard tranh `.git`, QEMU chồng tải, số đo không dùng được. Khoá theo PID + 6 h stale.
    # **KT-333d (D2-248)** — khoá 2 lớp: chỉ T2 giữ khoá + pre-flight; T1 (V2_TIER=t1) bỏ cả hai
    # (T1 đã kiểm `measure_lock_is_held` và nhường ngay ở `do_gate_dev`).
    if [ "${V2_TIER:-t2}" = "t1" ]; then
        :
    else
        # **F12 (audit hạ tầng 2026-11-28)** — pre-flight nay **từ chối** tệp `??` trong đường
        # build (`{bin,test,tools,kernel,sim,user}`), không chỉ cảnh báo: chúng đổi phép đo mà
        # **không** vào `commit`/`dirty=`/`build-inputs` ⇒ T2 xanh trên cây khác commit.
        v2_preflight_t2 || return 1
        measure_lock_enter "gate --fast (T2)" || return 1
        # **KT-408f / D2-264** — cổng là **chủ khoá** máy đo; uỷ quyền cho tiến trình con chạy
        # sản phẩm/đo (product-*.sh, pmemsave-ring.sh) qua đúng cơ chế `V2_MEASURE_LOCK_DELEGATED_BY`
        # của `measure-lock.sh` (chỉ con của chính cổng này qua được; env rỗng/sai PID vẫn TỪ CHỐI).
        export V2_MEASURE_LOCK_DELEGATED_BY="$$"
        # **F12/F13/F11** — **khoá đo** của lượt T2, in **một** dòng ngay đầu cổng (trước bước nào):
        # `commit=<full> build-inputs=<hex|unknown> dirty=<0|1> untracked=<n> toolchain=<…>
        # seeds=1000`, kèm `# measure-key-override:` nếu có biến đổi điều kiện đo. Dữ liệu
        # `build-inputs`/`dirty` lấy từ `test/boot/build-rev.sh` (nguồn sự thật duy nhất).
        bash "$V2_ROOT/tools/measure-key.sh" --print "$REPO_ROOT" || return 1
    fi
    [ -n "$LANE_DIR" ] || lane_reset || return 1
    do_check || return 1
    # **KT-333a (P1)** — tài nguyên từng làn đuôi (chạy **song song với nhau**, mỗi làn tuần tự):
    #
    #   main  — bước ghi `target/` (L0, L0 kernel, L1) hoặc bước **đo** (pre-measure/pin-artifact/
    #           algo-strict/`--cfg test`): tuần tự, KHÔNG đặt cạnh bước khác (D2-116/D2-141: L0 có
    #           binary nhạy thời gian; bước đo bị nhiễu dưới tải).
    #   sau   — **tuần tự, chạy một mình** (shell chính, trước các làn song song):
    #           `49 selftest persist đỏ-trước` → `50 cắt điện giữa lúc ghi` → `98 persist bảy
    #           pha`. 50 là bước **nhạy tải** (D2-151): dòng `verify pha 6` vừa in thì phải
    #           `kill` group **ngay**, host chậm ⇒ kill rơi sau pha 7 ⇒ `records=13` đỏ oan.
    #           98 mở **tám** QEMU nối tiếp và tự build ảnh `product-all` vào `kernel/target`
    #           dùng chung với các làn đuôi khác ⇒ cũng phải độc quyền (KT-698). Vì vậy 49/50/98
    #           **không** chạy cạnh QEMU nào khác; 49 trước 50 vì cùng `$V2_RUN_TMP/kt75-persist`.
    #   sau2  — `44 selftest runner ktest` + `45 selftest qemu guard`: **cùng một ảnh sản phẩm**
    #           `vifast-kbin-riscv64` do 44 dựng ở rev-gate, nên 45 phải **sau** 44 ⇒ cùng làn.
    #           44 sửa `test/boot/expected.txt` (~1 s, trả lại + sha256) — không bước nào ở
    #           làn đuôi khác đọc tệp đó (đã `grep` mọi runner QEMU: chỉ `ktest.sh`/`selftest.sh`).
    #   sau3  — `51 selfbreak`: **chỉ đọc**: băm `bin/vifast`, `tools/verify-numbers.py`,
    #           `docs/guides/k6-machine-rules.md`, `test/rules/**` trước/sau + dựng bản copy bằng
    #           `git ls-files`/`git show` (đọc index/HEAD worktree chính). Không bước nào ở làn
    #           đuôi khác ghi bốn đường đó hay index chính (git-guard chỉ `git add` trong
    #           **worktree tạm** — `neg-test.sh:25`) ⇒ chạy song song an toàn.
    #   sau4  — ba ca âm git-guard (52,53,54): chỉ dùng `git worktree add` + nhánh tạm + bare repo
    #           trong `mktemp`; cùng làn để không hai tiến trình cùng sửa worktree/branch của repo.
    #   **KT-740** — làn `sau6` một mình gánh **1.192 s / 1.888 s** tổng thời gian bước (đo ở T2 #47)
    #   nên **làn sau6 là critical path** và mọi làn khác ngồi không: tách đều sang `sau2`/`sau5`
    #   (vẫn đúng trần **3 QEMU đồng thời** của AGENTS §7). `product-smp` (94) nhạy tải — dưới tải
    #   làn đuôi từng đỏ oan `# tlb timeouts=1` (T2 #42/#44/#46/#47) — nên về **làn `sau` độc quyền**
    #   cùng nhóm persist; root cause phía kernel ghi `DM-09`.
    #   sau5  — QEMU aarch64 (56) + virtio-net (57): **cùng bind `127.0.0.1:45678`** (server TCP
    #           của runner) ⇒ bắt buộc tuần tự trong **một** làn; 56 trước 57 như cũ.
    #   sau6  — QEMU x86_64 (59) + virtio-input (60) + virtio-gpu (63): mỗi bước ghi
    #           `$V2_RUN_TMP`/`kernel/target` riêng, không bind cổng host; cargo tự khoá
    #           `kernel/target` nên build xen kẽ **không** đua tệp.
    #
    #   **KT-742 — luật chia làn theo *tài nguyên*, không chia đều**: mọi bước dựng **cùng triple**
    #   riscv64 vào `kernel/target` **dùng chung** phải nằm **cùng một làn** (tuần tự). Lý do đo được:
    #   T2 #48 đỏ `product-general` (`budget: .corespace=189744 < 703944 B`) vì `virtio-gpu` (63) ở
    #   `sau5` dựng đè `target/riscv64gc-unknown-none-elf/release/vifast-kbin-riscv64` bằng bộ feature
    #   khác **trong lúc** `product-general` (91) đang đọc ELF đó. Bước có `*_TARGET` **riêng**
    #   (`kt424`, `kt703`, `kt723`, `kt726`, `kt731`, `q3b-nc`) hoặc triple khác (aarch64/x86_64) thì
    #   **được** chạy ở làn khác. Vì thế (KT-742): `sau6` = nhóm riscv64 dùng chung (59, 63, 88, 91, 92,
    #   101); `sau5` = nhóm target riêng/triple khác (56, 87, 90, 102, 103, 104, 106, 107);
    #   `sau2` = QEMU triple khác + nhóm riêng nhẹ (59, 105, 108); `sau` = độc quyền (49, 50, 100, 94).
    #   `product-all` (88) dùng `target-task/kt408f` riêng (step_product_riscv64) ⇒ không đua
    #   `kernel/target` với `sau6`; cổng TCP 45678 vẫn cùng làn `sau2` với hardening-max (87).
    #   `44/45` (selftest ktest dựng ảnh `product` **dùng chung**) về `sau6` để **một** làn duy nhất
    #   sở hữu `target/riscv64gc-unknown-none-elf/release/vifast-kbin-riscv64`.
    # **KT-743** — luật tài nguyên thứ **ba**: **cổng TCP trên host**. `product-riscv64` (88) và
    # `hardening-max` (87) đều bind `127.0.0.1:45678` cho ca bắt tay TCP thật; T2 #53 xếp 87 ở
    # `sau5` và 88 ở `sau6` ⇒ chạy **song song**, một bên `bind` hỏng ⇒ đỏ `net: tcp connect …`
    # (1/103, `# step-time-total 1076878 ms`). Vì thế 87 và 88 phải **cùng làn**.
    # Gộp luôn hai luật trước: mọi bước dựng **aarch64** (56, 87) hoặc **x86_64** (59, 79, 87) vào
    # `sau2`, và mọi bước dùng cổng 45678 (87, 88) cũng vào `sau2` ⇒ `sau2` = {56, 59, 79, 87, 88,
    # 105, 108}. `sau5` còn {90, 102, 103, 104, 106, 107}; `sau6` giữ nhóm riscv64 dùng chung.
    # QEMU đồng thời tối đa = 3 (sau2, sau5, sau6) — đúng trần AGENTS §7; selfbreak/git-guard
    # không chạy QEMU.
    lane_step main 41 "L0 test" step_l0
    lane_step main 42 "L0 kernel workspace (KT-148)" step_l0_kernel
    lane_step main 43 "L1 (sim 1.000 seed)" step_l1
    lane_step sau6 44 "selftest runner ktest (KT-54)" step_selftest_ktest
    lane_step sau6 45 "selftest qemu guard (KT-78)" step_guard
    lane_step main 46 "selftest pre-measure (KT-95)" step_pre_measure
    lane_step main 47 "selftest pin-artifact (KT-84)" step_pin_artifact
    lane_step main 48 "algo= nghiêm ngặt ở đường đo (KT-145)" step_algo_strict
    lane_step sau 49 "selftest persist đỏ-trước (KT-75)" step_persist_red
    lane_step sau 50 "cắt điện giữa lúc ghi (KT-136)" step_persist_crash
    # **KT-698** — persist **bảy pha** (`K6R-04`, tiêu chí `C8`, runner của KT-696) thành **bước
    # T2 thường trực**: tám boot QEMU trên một ảnh đĩa + kiểm host độc lập (`vifast-fsutil get`
    # từng byte + fsck) — trước đây chỉ là bằng chứng rời. Làn `sau` (tuần tự, một mình) vì
    # runner tự build ảnh `product-all` vào `kernel/target` dùng chung và mở QEMU. T1 **bỏ** (tên
    # trong `V2_T2_ONLY_STEPS` ⇒ `T2_ONLY_STEPS_EXPECTED` 17→18); runner đã có mã thoát riêng
    # (thiếu QEMU/cargo ⇒ mã 2) — **không** retry, **không** bỏ qua khi thiếu QEMU.
    lane_step sau 100 "persist bảy pha (K6R-04, C8)" step_persist_phases
    lane_step sau 94 "QEMU product-smp (KT-473c)" step_product_smp
    # **`KT-845`** (`DM-05`) — lease tự nhả khi client im lặng/kill qua relay: 2 WS, watchdog
    # 15 s; làn sau (đang nhẹ hơn sau6) để không kéo dài đường găng T2. Id 116.
    lane_step sau 116 "QEMU desktop lease timeout (KT-845)" step_desktop_lease_timeout
    # **`KT-846a`** — role gate relay + actor 2 WS + Local preempt (1 TAP SKIP tách actor guest
    # chờ KT-846b); làn sau, id 117.
    lane_step sau 117 "QEMU desktop actor roles (KT-846a)" step_desktop_actor_roles
    # **`KT-844b`** — QEMU net listen/accept (`socket.vidl` id 6/7): 5 lượt + đồng thời/backlog;
    # làn sau, id 118.
    lane_step sau 118 "QEMU net listen (KT-844b)" step_net_listen
    # **`KT-846b`** - QEMU guest WS direct (khong relay): 12 TAP, hostfwd 8080; lan sau, id 119.
    lane_step sau 119 "QEMU guest WS direct (KT-846b)" step_guest_ws_direct
    # **`KT-841b`** - QEMU term resize (term.vidl resize/get_size): 9 TAP; lan sau, id 120.
    lane_step sau 120 "QEMU term resize (KT-841b)" step_term_resize
    lane_step sau6 101 "QEMU product-fault (KT-711/C6)" step_product_fault
    lane_step sau5 102 "QEMU C5 double (KT-703)" step_c5_double
    lane_step sau5 103 "QEMU RTC + date (KT-723)" step_rtc_run
    lane_step sau5 104 "QEMU net nc TCP (Q-3b)" step_net_nc
    lane_step sau2 105 "QEMU power off/reboot (Q-6b)" step_power_run
    lane_step sau5 106 "UEFI aarch64 firmware (Q-8)" step_uefi_a64
    lane_step sau5 107 "UEFI x86_64 firmware (Q-8)" step_uefi_x64
    lane_step sau2 108 "QEMU spawn(path,argv) (Q-12)" step_spawn_run
    lane_step B 89 "selftest validator rng (KT-423j)" step_rng_red
    # **`KT-841a`** — selftest harness `shell-ctrlc.sh --selftest` (log giả: hành vi cũ đỏ, mới
    # xanh; 0 QEMU). Cần cổng gọi thật để `check-selftest-wiring` không báo mồ côi; id 113.
    lane_step B 113 "selftest validator shell-ctrlc (KT-841a)" step_shell_ctrlc_red
    lane_step sau5 90 "QEMU vishell + u1b-demo (KT-424)" step_vishell_run
    lane_step sau3 51 "selfbreak 5 luật K6 (KT-80)" step_selfbreak
    lane_step sau3 52 "ca âm git-guard (KT-85)" step_neg1
    lane_step sau 53 "ca âm git-guard song song (R5)" step_neg2
    lane_step sau3 54 "ca âm git-guard b (KT-85b)" step_neg3
    lane_step sau2 56 "QEMU aarch64 (K4' bước 3)" step_aarch64
    lane_step main 58 "kiểm máy --cfg test (KT-256)" step_no_cfg_test
    lane_step sau2 59 "QEMU x86_64 (K5' bước 1)" step_x86_64
    lane_step sau6 60 "QEMU virtio-input (KT-255)" step_input_run
    lane_step B 61 "selftest validator input (KT-255)" step_input_red
    lane_step B 62 "selftest validator cfg-test (KT-256)" step_no_cfg_test_red
    lane_step sau6 63 "QEMU virtio-gpu (KT-263)" step_gpu_run
    # **KT-333c** — id **79**, làn **sau6** (xem chú thích làn: bước **mở QEMU + ghi
    # `kernel/target`** không được nằm ở làn nền chỉ-đọc; đo được 21 s nên vào T2, và T1 bỏ qua).
    lane_step sau2 79 "QEMU virtio-gpu x86_64 + ca âm không GPU (KT-337/KT-333c)" step_gpu_x86_64
    # **G2 (audit test)** — hardening `-cpu max` thật (x86_64 SMEP/SMAP + aarch64 PAN), ~60 s.
    lane_step sau2 87 "QEMU hardening -cpu max (KT-418c/G2)" step_hardening_max
    # **G1 (KT-408f/D2-264)** — boot ảnh sản phẩm hợp nhất riscv64 (`product-all` + 3 ca âm) trong
    # T2; 3 runner còn lại (aarch64/x86_64/pmemsave) vào `nightly --soak` (bước phase `product`).
    lane_step sau2 88 "QEMU product-all riscv64 (KT-408f/G1)" step_product_riscv64
    # **KT-449/KT-451 (`D2-318`, `D2-319`)** — khoá chống hồi quy hai ảnh mới: `product-general`
    # (nhiều dịch vụ sống đồng thời) và `iommu-user` (hook IOMMU do U-mode gọi thật). Cùng làn
    # `sau6` vì đều mở QEMU; tuần tự sau `product-all` để không vượt trần 3 QEMU (AGENTS §7).
    lane_step sau6 91 "QEMU product-general nhiều dịch vụ (KT-449)" step_product_general
    lane_step sau6 92 "QEMU IOMMU U-mode thật (KT-451)" step_iommu_user
    # **`KT-829`** — khoá chống hồi quy desktop: cùng làn `sau6` (mở QEMU) ngay sau
    # product-general/iommu-user; dựng vào `kernel/target` dùng chung như các bước sau6 khác.
    # Id **55** (trống ở cả không gian gate lẫn check — 93 đã thuộc check-no-v2-prefix,
    # trùng id ⇒ `LANE_DUP` khoá pha 2, đo ở T2 lượt đầu KT-829).
    lane_step sau6 55 "QEMU desktop termsrv (KT-829)" step_desktop
    # **`KT-831`** — e2e Native ↔ Web/Agent cho cùng ảnh `product-desktop`: 1 QEMU + relay
    # `vifast-uigw hub --desktop-relay` + WS Node (`test/boot/desktop-sync.sh`, 15 checks).
    # Cùng làn `sau6`, chạy ngay sau desktop id 55 (tuần tự trong làn); id 57 trống.
    lane_step sau6 57 "QEMU desktop sync (KT-831)" step_desktop_sync
    # **`KT-742` B4** — audit bền trên `fssrv`: 2 boot `product-desktop` cùng đĩa (10 TAP)
    # + marker `audit-durable`; cùng làn `sau6`, sau desktop-sync; id 65 trống.
    lane_step sau6 65 "QEMU audit persist (KT-742)" step_audit_persist
    # **`KT-840`** — chuột/tablet trên cùng ảnh `product-desktop`: `virtio-tablet-pci` + QMP
    # `input-send-event` (click chọn mục/panel/Confirm) + PPM `desktop_ppm.py` + ca âm vắng
    # tablet. Cùng làn `sau6` (mở QEMU, tuần tự sau audit persist); id **68** trống (95 thuộc
    # check — K6R-01; trùng id làm T2 đỏ ở `trùng id lane_step`, đo lượt đầu 176258 ms).
    lane_step sau6 68 "QEMU desktop mouse (KT-840)" step_desktop_mouse
    # **`KT-835b`** — harness 2-boot xoá bền (Files thật): boot 1 xoá `notes.txt` qua Confirm,
    # boot 2 cùng đĩa không thấy trở lại + `fsutil`/audit đối chiếu. Cùng làn `sau6`; id 111.
    lane_step sau6 111 "QEMU desktop delete persist (KT-835b)" step_desktop_delete_persist
    # **`KT-841a`** — Ctrl-C (`0x03`) trên `shell_termsrv` qua bàn phím đồ hoạ (QEMU `sendkey
    # ctrl-c`): huỷ dòng, prompt lại, byte sau `0x03` là dòng mới. Cùng làn `sau6`; id 112.
    lane_step sau6 112 "QEMU shell Ctrl-C (KT-841a)" step_shell_ctrlc
    # **`KT-842`** — Editor + clipboard trong panel Files (15 TAP): mở/sửa/lưu-tắt-QEMU kiểm
    # đĩa `fsutil`, copy/paste, 10 chu kỳ 0 B heap. Cùng làn `sau6`; id 114.
    lane_step sau6 114 "QEMU editor buffer + clipboard (KT-842)" step_editor
    # **`KT-843`** (`DM-06`) — generation counter `fssrv` + `fs.vidl` method 10: shell ghi đè
    # cùng độ dài/tạo tệp ⇒ panel Files tự refresh; `/audit.log` không kích reload. Id 115.
    lane_step sau6 115 "QEMU files generation watch (KT-843)" step_files_watch
    # **`KT-473c`** (`D2-324`) — khoá chống hồi quy bộ lập lịch **SMP thật**: `-smp 1/2/4` trên
    # ảnh `product-smp` (`u_harts>=2`, `switch>=1`, `refuse=0`, `# tlb: acks>0 timeouts=0`) +
    # ca âm `single-hart` phải đỏ ở `u_harts>=2`. Cùng làn `sau6` (mở QEMU), đăng ký **cuối**
    # để nếu runner kết thúc bằng ảnh ca âm thì không bước nào sau còn dùng ảnh đó.
    lane_step C 64 "selftest validator gpu (KT-263)" step_gpu_red
    lane_step B 66 "selftest soak aarch64 (KT-265)" step_a64_soak_selfcheck
    lane_step D 67 "selftest budget aarch64 (KT-265)" step_a64_budget
    lane_step D 76 "selftest budget x86_64 (KT-340a)" step_x64_budget
    lane_step D 77 "spec/kernel.toml ↔ mã (D2-242 nhóm 1)" step_kernel
    lane_step C 69 "wake dep-info --product-fs (KT-267)" step_wake_depinfo_product_fs
    lane_step D 71 "selftest soak x86_64 (KT-293)" step_x64_soak_selfcheck
    # **KT-333a / KT-345a / KT-333c / KT-407 / KT-409 / KT-404d / KT-698** — chốt tổng số bước
    # T2 = `CHECK_STEPS_EXPECTED` (`check`: 55 bước) + `GATE_FAST_EXTRA_EXPECTED` (`gate --fast`
    # thêm 37) = **92**. Bỏ một dòng `lane_step` (hoặc trùng id) ⇒ ĐỎ ngay trước khi chạy bước nào.
    if [ "$(lane_count)" -ne $((CHECK_STEPS_EXPECTED + GATE_FAST_EXTRA_EXPECTED)) ]; then
        echo "--- LỖI: gate --fast đăng ký $(lane_count) bước, kỳ vọng $((CHECK_STEPS_EXPECTED + GATE_FAST_EXTRA_EXPECTED)) — cập nhật GATE_FAST_EXTRA_EXPECTED nếu thêm/bớt bước có chủ ý" >&2
        return 1
    fi
    # **`KT-744` (`DM-10`) — kiểm id `--only` fail-closed ngay sau đăng ký (chạy bước nào là bước đó).
    if [ "${V2_ONLY:-}" = "ids" ]; then
        local _oid _bad=""
        for _oid in $V2_ONLY_IDS; do
            case " $LANE_IDS " in
                *" $_oid "*) ;;
                *) _bad="${_bad:+$_bad }$_oid" ;;
            esac
        done
        if [ -n "$_bad" ]; then
            echo "--- LỖI: --only nêu id không có trong danh sách bước T2: $_bad (id hợp lệ: 1..40 của check, 41..120 của gate --fast)" >&2
            return 1
        fi
        echo "# gate --only $V2_ONLY_IDS — CHỈ LẶP (DM-10): các bước còn lại bị bỏ qua; kết quả ở lượt này **không** phải bằng chứng cổng."
    fi
    lane_run || return 1
    fails="$(lane_fails 999)"
    [ "$fails" -eq 0 ] || return 1
    return 0
}
