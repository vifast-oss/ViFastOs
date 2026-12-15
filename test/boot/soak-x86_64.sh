#!/usr/bin/env bash
# SPDX-License-Identifier: MIT OR Apache-2.0
# KT-293 — soak boot ảnh **x86_64** K5' (tiêu chí "**như K3**" của K5': soak **600** boot, D2-149).
#
# Khuôn: `soak-aarch64.sh` (KT-265) + `soak.sh` (riscv64, KT-57). **Cùng bất biến, không nới một
# ngưỡng nào**:
#   - D2-24 + QD §5.3: máy `ps`, **3 luồng song song**, `n ≥ 3/p`; 0 lỗi/N; 0/N chỉ là **trần**,
#     không phải bảo đảm.
#   - **K5' chốt N = 600** (D2-149: "N1 đóng khi K5' có 600 boot thật"). Với N = 600, bất biến
#     `n ≥ 3/p` (D2-24) đòi **p = 0,5 %** (3/600) ⇒ `P_NUM=5`, `P_DEN=1000`, `NEED = 600`. Đây
#     **không** phải nới ngưỡng: N do chính K5' quy định; K3/K4' dùng p = 0,3 % ⇒ N = 1.000, còn
#     K5' dùng p = 0,5 % ⇒ N = 600. Script **từ chối** N < 600 ở chế độ cổng (exit 2).
#   - D2-72 Q10: timeout **20 s/boot**, chỉ `kill` PID do chính script tạo (AGENTS §9),
#     BUILD_ID = git sha + sha256 ảnh, ghi qemu version + cấu hình; **không retry** (D2-07).
#   - D2-74 điều kiện (c): soak **KHÔNG** `-icount`.
#   - D2-80: mỗi log boot phải có **hash ảnh do kernel tự in** (`# conf image: build=<16 hex>
#     text=<len>`, FNV-1a 64 trên `.text` đã nạp); script băm lại **cùng** section từ ELF
#     (`test/conformance/image_digest.py`) và **từ chối** log không có/lệch hash.
#   - D2-08: ảnh sản phẩm KHÔNG chứa chuỗi `ktest` (kiểm trước khi soak, như `run.sh`).
#
# Bất biến của MỖI boot (fail-closed, không nới):
#   1. đúng 1 `TAP version 13`; đúng 1 `1..47`; đúng **47** dòng `ok N - `, đủ số 1..47,
#      **không** dòng `not ok` nào (KT-261 7 ca exception + KT-266 4 ca APIC/timer + KT-270 3 ca
#      U-mode + KT-274 3 ca PCI/net + KT-278 4 ca SMP + KT-286 2 ca preemption + KT-304 1 ca tác
#      vụ ring 3 + KT-310 1 ca **nhiều hart** + KT-288 2 ca virtio-blk + KT-316 1 ca khoá COM1 +
#      KT-318 2 ca scheduler (priority tĩnh + sleep/wake) + **KT-326 1 ca DHCP** +
#      **KT-328 2 ca mạng (ICMP + DNS)** + **KT-336a 1 ca khoá MCS bọc IRQ** = 34;
#      **KT-421c** (`D2-271`) xoá **5** TAP mạng (`16/17`, `31..33`) ⇒ `1..50` → **45**: dải
#      `18..30` dời **−2** (`16..28`), dải `34..50` dời **−5** (`29..45`)); **KT-432b**
#      (`D2-296`) thêm TAP **44** ELF probe CPL3 ⇒ **44**; **KT-452** (`D2-314`) thêm TAP **45**
#      `umode: ramdisk run` (bảng **hai** chương trình + `run <tên>`) ⇒ **45**; **KT-459**
#      (`D2-318`) thêm TAP **46** `umode: run2b tcb + shell resume` (TCB/CSpace riêng + shell CPL3
#      sống lại, `pages_reloaded=0`); **KT-460** (`D2-318`, mốc 2c) thêm TAP **47**
#      `umode: ipc2c 2 procs cr3 + call/recv/reply` (hai tiến trình CPL3 trên hai `CR3`, cùng VA
#      `0x7010_0000` khác PA, IPC `Call`/`Recv`/`Reply` + cap `Endpoint` thật, ca âm `#PF` đọc chéo
#      fail-closed, **0** frame arena thêm) ⇒ **47**);
#   2. đúng 1 `# viFastOs x86_64: boot ok` (marker **nguyên văn**, in sau khi mọi TAP xanh);
#   3. đúng 1 `# conf image: build=<16 hex> text=<len>`, build/text **khớp ELF** (D2-80);
#   4. **KT-261** — đúng **6** dòng `# exc: vec=… err=… rip=… cs=0x8 rflags=…`: `#BP` 3/err 0,
#      `#UD` 6/err 0, `#PF` 14/err 0 + `# exc: cr2=0x700000000000`, `#GP` 13/err 0x38,
#      isr_unknown 254/err 0, và **`#PF` của ca W^X** 14/err **0x3** (`# exc: cr2=<địa chỉ .text>`),
#      `isr_unknown` 254/err 0. Ảnh không chạy handler exception ⇒ ĐỎ dù TAP 1..7 xanh;
#   5. **KT-266** — `# apic: id=… version=0x… svr=0x…` + `# apic: ioapic id=… ver=0x… entries=…`
#      + `# timer: hz=… ticks=…` (ticks > 0) + `# timer: eoi=… ticks=…` (ticks > 0);
#   6. **KT-274** — `# pci: ecam base=0x… buses=… functions=<n>` (ECAM thật, không legacy).
#      **ĐÃ GỠ ở `KT-421c`** (`D2-271`): năm TAP mạng (`16/17` = `net: device`/`arp`, `31..33` =
#      `dhcp`/`icmp`/`dns`) bị xoá cùng driver `virtio-net` khỏi kernel ⇒ bộ đọc log **không** còn
#      đòi dòng `# net:` nào. Xem mục 1 về đánh số lại TAP;
#   7. **KT-270** — đúng **một** dòng `# umode: ring3 ran nr=12 ret=<len>` với `ret > 0`: ring 3
#      **thật sự** chạy và `int 0x80` được xử lý. Ảnh chỉ chạy CPL0 **không** có dòng này ⇒ ĐỎ;
#   8. **KT-288** — `# blk: device … vendor=0x1af4 … bar_distinct=1 capacity=8 … status=0x0f` +
#      `# blk: sector0 hex=<32 hex> … magic=1 … errors=0 timeouts=0`; hex phải khớp **16 byte đầu
#      của đĩa tạm** (script băm lại từ tệp bằng `od`) ⇒ "đọc được sector 0" không thể là đọc ra
#      số 0 rồi tự khen;
#   9. **KT-278** — `# smp: hart=1|2|3 online` (ba hart phụ vào long mode), `# smp: hart=0|1|2|3
#      alive`, `# smp: tss bases=[…] … distinct=Ok(()) … tr=0x28 type=0x8b ok=1` (TSS per-hart),
#      `# smp: ipi recv=1 intid=0x30` (IPI tới hart 1), `# smp: online mask=0xf alive=0xf expect=0xf
#      harts=4` (bốn hart cùng online **và** cùng báo alive);
#  10. **KT-413c** (D2-261) — "ai chạy tiếp" do `Machine::dispatch(hart)` của `vifast-core` trên
#      **TCB thật**: đúng **8** dòng `# sched: tcb=t<ObjId> hart=0 prio=<p> state=Running n=<k>`
#      (lượt đầu `prio=3`), dòng tổng kết `# sched: ticks=8 tcbs=4 preempts=<n> wakes=4 viol=0
#      sleep_viol=0`, `# sched: block … state=BlockedOnNotification`, `# sched: wake … state=Ready`,
#      `# sched: progress picks=8 distinct=4 delta=8` và `# sched: hart=0 picked=t<ObjId> n=<k>`;
#  10b. **KT-413c** — bộ đếm `progress` **đơn điệu** (`delta >= 0`) và phủ **đủ bốn** TCB
#      (`distinct=4`); thiếu/lệch ⇒ ĐỎ;
#  10c. **KT-413c** (D2-261 mục #8) — pha **bốn hart** dùng **lại** dòng `# core smp:` của
#      `smp_suite::run_x64` (KT-413b): `harts=4 picks=[…] … double=0 … invariants_ok=1`, mọi
#      hart chọn ≥ 1, `distinct >= 2`. Soak **không** đòi bản `# sched: multi-hart` thứ hai;
#  10d. **KT-316** — đúng **một** dòng `# com: lock ok=1 contended=<n>`: khoá COM1 **đã được
#      dùng** (`ok=1` đòi `acquired > 0` **và** `overlap = 0`). Dòng bị **xen ký tự** (không
#      khoá) không khớp mẫu ⇒ ĐỎ;
#  10e. **KT-413c** — priority **tĩnh** + sleep/wake đo trên TCB thật: đúng **một** dòng
#      `# sched: prio first=t<ObjId> viol=0 ticks=8 preempts=3 picks=[1, 3, 3, 1]` (lượt chọn
#      **đầu** là TCB priority cao nhất) **và** đúng **một** dòng `# sched: sleep wakes=4 viol=0
#      ticks=8` (**cả bốn** TCB đã chặn rồi thức). Kịch bản là **hàm thuần** của 8 lượt dispatch
#      (không timer, không phụ thuộc thời điểm host) nên các giá trị là **hằng**;
#  11. `lma=1` (long mode **thật**, đọc lại `IA32_EFER.LMA`) + đúng 1 `# viFastOs x86_64: halt`
#      (thoát sạch, không triple-fault);
#  12. **không** dòng `PANIC` nào (tính cả dòng thụt đầu dòng — fail-closed);
#  13. quá **20 s** ⇒ `kill` đúng PID, boot đó **đỏ** (không retry).
#
# **Vì sao ảnh x86_64 phải in `# conf image:` (KT-293)**: D2-80 áp cho **mọi** ảnh, nhưng
# KT-257..KT-288 chỉ in dòng ấy trên riscv64/aarch64. KT-293 thêm `vifast_plat_x86_64::image`
# (FNV-1a 64 trên `[__text_start, __text_end)`, khuôn `vifast_plat_aarch64::image` của KT-265) và
# in ngay sau plan TAP. Không có dòng ấy thì bất biến "hash ảnh khớp ELF mỗi boot" **không đo
# được** ⇒ script sẽ TỪ CHỐI ĐO (exit 3) thay vì đo ảnh không rõ nguồn.
#
# Dùng:
#   bash test/boot/soak-x86_64.sh [NBOOT] [LANES]     # mặc định 600 3 (đúng cổng K5')
#   bash test/boot/soak-x86_64.sh --smoke N [LANES]   # N < 600: chỉ để đỏ trước/kiểm marker;
#                                                         # LUÔN exit 1 (không phải bằng chứng cổng)
#   bash test/boot/soak-x86_64.sh --selftest          # kiểm bộ đọc log trên log tổng hợp:
#                                                         # 3 ca dương + 62 ca âm + 11 ca tap-parity,
#                                                         # KHÔNG mở QEMU
#   bash test/boot/soak-x86_64.sh --help
#
# Biến môi trường: `SOAK_X86_64_LOGDIR`/`KT_LOGDIR` (mặc định `$V2_RUN_TMP` hoặc
#   `$TMPDIR/k5-x86_64-soak.<pid>`);
#   `V2_X64_CPU` — model CPU của QEMU cho **mọi** boot (mặc định `qemu64` = model QEMU chọn cho
#   `-M q35`, giữ nguyên để số đo cũ **tái lập được**; `max` = tập tính năng rộng nhất, **KT-323**).
#   Model đã dùng in ở dòng `# cấu hình:` và `# infra:`.
#
# Exit: 0 = 0 lỗi/N (chỉ ở chế độ cổng, N ≥ 600); 1 = có boot đỏ / ảnh đổi giữa soak;
#       2 = lỗi cấu hình (thiếu tool, N < 600, LANES ngoài [1,3], build hỏng);
#       3 = TỪ CHỐI ĐO (ảnh không in `# conf image:` khớp ELF) — 0 boot được đếm.
set -u

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# shellcheck source=../../bin/lib/os-root.sh
. "$HERE/../../bin/lib/os-root.sh"
os_root_init "$HERE"
V2_ROOT="$OS_SRC"
# **KT-333d (D2-248 mục 2b)** — LOGDIR (và SOCK ngắn) dùng chung `test/boot/lib/env.sh`
# (KT-333c đã làm logdir theo phiên inline ở 6 runner; nay gom một chỗ, không lặp code).
. "$HERE/lib/env.sh"
# **KT-347b** — vòng soak/tổng hợp/BUILD_ID/kết luận + quét marker D2-08 ở **một** nguồn
# (`lib/soak-common.sh`, kéo theo `lib/harness-scan.sh`); runner giữ `check_boot_log`/QEMU/guard.
# shellcheck source=/dev/null
. "$HERE/lib/soak-common.sh"
# **KT-407** — helper dùng chung: `rc=126` + `log_inventory` + **một** `trap EXIT` (nợ KT-348b).
# shellcheck source=/dev/null
. "$HERE/lib/run-common.sh"
# **KT-408e** (D2-263) — **SSOT số ca TAP**: `tap_parity_check` khẳng định
# `soak.TAP_TESTS == run.EXPECT_TESTS == kbin.TAP_TESTS` cho **cả** `aarch64` lẫn `x86_64` bằng
# cách đọc **mã thật**; gọi trong `--selftest` (chạy mọi T2, 0 bước cổng mới) kèm ca âm lệch ±1
# ⇒ lệch TAP bị bắt trong ~0,3 s thay vì đốt 600 boot như Peak 2 (`becc1756`).
# shellcheck source=/dev/null
. "$HERE/lib/tap-parity.sh"
REPO_ROOT="$OS_ROOT"
MANIFEST="$V2_ROOT/kernel/Cargo.toml"
DIGEST="$V2_ROOT/test/conformance/image_digest.py"
TARGET="x86_64-unknown-none"
# **KT-407** — tôn trọng `CARGO_TARGET_DIR` (cùng quy ước cargo; xem `run-aarch64.sh`).
IMG_DIR="${CARGO_TARGET_DIR:-$V2_ROOT/kernel/target}/$TARGET/release"
IMAGE="$IMG_DIR/vifast-kbin-x86_64"
# **KT-340a** (D2-08) — soak chạy **ảnh ktest** (hợp đồng TAP 29 của soak là hợp đồng của ảnh
# kiểm); ảnh **sản phẩm** được build **không** feature `ktest` và kiểm riêng (0 harness marker +
# ngân sách) ở đầu soak. Hai bản sao trong `$LOGDIR` để không đè nhau trong `target/`.
# **KT-333c** (D2-243 mục 3b) — logdir **riêng theo phiên**: `$V2_RUN_TMP` hoặc
# `$TMPDIR/k5-x86_64-soak.<pid>`; ép bằng `KT_LOGDIR`/`SOAK_X86_64_LOGDIR`.
LOGDIR="$(v2_env_logdir k5-x86_64-soak SOAK_X86_64_LOGDIR)"
if [ "${1:-}" = "--print-logdir" ]; then
    echo "$LOGDIR"
    exit 0
fi
# **KT-340a** (D2-08) — đường dẫn **hai** ảnh (sau khi có `$LOGDIR`): sản phẩm (không feature) và
# ktest (`--features ktest`). Hai bản sao để build không đè nhau trong `target/`.
PRODUCT_IMAGE="$LOGDIR/vifast-kbin-x86_64-product"
KTEST_IMAGE="$LOGDIR/vifast-kbin-ktest-x86_64"
# **KT-347b** — 23 tiền tố harness (một nguồn `lib/harness-scan.sh`; trước đây tệp này giữ 14
# marker riêng). Bộ 23 là bộ `budget-x86_64.sh` đã áp cho **cùng** ảnh `product-shell` ngay dưới,
# nên đây là **siết cho khớp**, không nới: ảnh sản phẩm phải 0, ảnh ktest phải > 0 (ca âm).
PRODUCT_HARNESS_MARKERS=("${HARNESS_SCAN_MARKERS[@]}")
QEMU_MIN_MAJOR=9 # cùng sàn với riscv64/aarch64 (D2-72 Q2): QEMU >= 9.2
QEMU_MIN_MINOR=2
TIMEOUT_DS=200 # 20 s/boot (D2-72 Q10), đơn vị 0,1 s
P_NUM=5        # p = 0,5 % = 5/1000 — K5' chốt N = 600 (D2-149) ⇒ n ≥ 3/p = 600 (D2-24)
P_DEN=1000
TAP_TESTS=47   # **KT-452** (`D2-314`, mốc 2a parity x86_64) — 44 + 1: TAP **45**
               # `umode: ramdisk run` (bảng tĩnh **hai** chương trình `{tên, bytes}` trong ảnh +
               # lệnh `run <tên>` chạy CPL3 rồi **quay lại** chuỗi kiểm sau `Exit`; ca âm tên lạ
               # `err=NoSuchProgram`). **KT-459** (`D2-318`) thêm TAP **46** (`umode: run2b tcb +
               # shell resume`, mốc 2b). **KT-460** (`D2-318`, mốc 2c) thêm TAP **47** (`umode:
               # ipc2c 2 procs cr3 + call/recv/reply`) ⇒ 47.
               # (`vifast-kbin-x86_64/src/main.rs::TAP_TESTS` = `47` với
               # soak **không** bật `gpu`) và `EXPECT_TESTS` của `run-x86_64.sh`; số này bị
               # `lib/tap-parity.sh` khoá chéo `soak==run==kbin` nên **không** phải nguồn thứ hai.
               # Lịch sử: KT-341b dừng ở 47 (2 ca procsrv 46/47) suốt Peak 2 nên soak ĐỎ vì lệch
               # 47 ↔ 50 (`D2-263`). **KT-413** thêm 48/49 → **43/44** sau `KT-421c`
               # (`core smp 4 hart`, `core smp sleep migrate` — `smp_suite::run_x64`); **KT-418**
               # thêm 50 → **45** (`smep/smap: bat va ca am`, `sec_probe.rs`) + hai dòng bằng chứng
               # `# smep/smap:` (kmain + sec_probe). **KT-432b** (`D2-296`) thêm **1** ca ELF probe
               # CPL3 (TAP **44**) ⇒ **44**; `lib/tap-parity.sh` khoá chéo cùng `run.EXPECT_TESTS`
               # và `main.rs::TAP_TESTS`.
EXPECT_EXC=6   # KT-261: #BP, #UD, #PF, #GP, isr_unknown + #PF (P|W) của ca W^X
EXPECT_PF_ADDR=0x700000000000
MARKER="# viFastOs x86_64: boot ok"
HALT_LINE="# viFastOs x86_64: halt"
# **KT-288** — hex 16 byte đầu của sector 0. Giá trị dưới đây là của chữ ký
# `VIFASTOS-KT288-S0` (dùng cho `--selftest`, không có đĩa thật); đường chạy thật **ghi đè**
# bằng `od` trên đĩa tạm.
SMOKE=0
SELFTEST=0

export PATH="$HOME/.cargo/bin:/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin:$PATH"

die() {
    echo "soak-x86_64.sh: $*" >&2
    exit 2
}

# `sha256_stdin` — sha256 của luồng stdin (dùng cho `git diff … | sha256_stdin`; `shasum` trên
# macOS, `sha256sum` hoặc `python3` hashlib trên Linux).
sha256_stdin() {
    if command -v shasum >/dev/null 2>&1; then
        shasum -a 256 | awk '{print $1}'
    elif command -v sha256sum >/dev/null 2>&1; then
        sha256sum | awk '{print $1}'
    elif command -v python3 >/dev/null 2>&1; then
        python3 -c 'import hashlib,sys; print(hashlib.sha256(sys.stdin.buffer.read()).hexdigest())'
    else
        die "không có shasum/sha256sum/python3 để băm patch kernel"
    fi
}

usage() {
    sed -n 's/^# \{0,1\}//; 2,80p' "${BASH_SOURCE[0]}" 2>/dev/null | sed -n '1,80p'
    echo "soak-x86_64.sh: dùng: soak-x86_64.sh [NBOOT] [LANES] | soak-x86_64.sh --smoke N [LANES] | soak-x86_64.sh --selftest | soak-x86_64.sh --help"
}

# ------------------------------------------------------------------ bộ đọc log (một boot)
# `check_boot_log <log> <want_build> <want_text>`: 0 ⇔ log đạt **mọi** bất biến ở đầu tệp.
# In lý do đỏ ra stdout (dòng `#`). Dùng **cùng** hàm cho soak thật và cho `--selftest` ⇒ không có
# đường thứ hai lệch nhau về kỳ vọng.
check_boot_log() {
    local log="$1" want_build="$2" want_text="$3" bad=0 n n_all n_hard got_build got_text i line

    [ -f "$log" ] || {
        echo "# không có log $log"
        return 1
    }

    # (1) khung TAP — đúng **một** dòng mỗi mẫu, đủ số 1..$TAP_TESTS, không `not ok`.
    n="$(grep -c -x -F 'TAP version 13' "$log" || true)"
    [ "${n:-0}" -eq 1 ] || {
        echo "# 'TAP version 13' xuất hiện ${n:-0} lần, cần đúng 1"
        bad=1
    }
    n="$(grep -c -x -F "1..$TAP_TESTS" "$log" || true)"
    [ "${n:-0}" -eq 1 ] || {
        echo "# plan '1..$TAP_TESTS' xuất hiện ${n:-0} lần, cần đúng 1"
        bad=1
    }
    n="$(grep -c '^ok [0-9][0-9]* - ' "$log" || true)"
    [ "${n:-0}" -eq "$TAP_TESTS" ] || {
        echo "# có ${n:-0} dòng 'ok', cần $TAP_TESTS"
        bad=1
    }
    n="$(grep -c '^not ok ' "$log" || true)"
    [ "${n:-0}" -eq 0 ] || {
        echo "# có ${n:-0} dòng 'not ok'"
        bad=1
    }
    # **KT-464** — một lượt `awk` thay cho **46 lượt `grep`** (46 tiến trình/bản ghi): cùng bất
    # biến "đủ `ok 1..N`, mỗi số đúng một dòng mẫu", cùng thông điệp; chỉ khác là không spawn 46
    # lần cho mỗi ca. Đây là hàm dùng **cả** cho soak thật lẫn `--selftest` (một bộ đọc duy nhất).
    i="$(awk -v n="$TAP_TESTS" '
        index($0, "ok ") == 1 {
            l = $0; sub(/^ok /, "", l); sub(/ - .*$/, "", l)
            if (l ~ /^[0-9]+$/) seen[l + 0] = 1
        }
        END { for (k = 1; k <= n; k++) if (!(k in seen)) { print k; exit } }' "$log")"
    if [ -n "$i" ]; then
        echo "# thiếu 'ok $i - ...'"
        bad=1
    fi

    # (2) marker **nguyên văn**, đúng **một** lần (0 = ảnh không báo boot; 2 = in lặp).
    n="$(grep -Fxc "$MARKER" "$log" || true)"
    [ "${n:-0}" -eq 1 ] || {
        echo "# marker '$MARKER' xuất hiện ${n:-0} lần, cần đúng 1"
        bad=1
    }

    # (3) D2-80 — hash ảnh do kernel tự in, khớp ELF đang chạy.
    n="$(grep -cE '^# conf image: build=[0-9a-f]{16} text=[0-9]+$' "$log" || true)"
    [ "${n:-0}" -eq 1 ] || {
        echo "# dòng '# conf image:' xuất hiện ${n:-0} lần, cần đúng 1"
        bad=1
    }
    got_build="$(sed -n 's/^# conf image: build=\([0-9a-f]*\) text=.*/\1/p' "$log" | head -1)"
    got_text="$(sed -n 's/^# conf image: build=.* text=\([0-9]*\)$/\1/p' "$log" | head -1)"
    [ "$got_build" = "$want_build" ] || {
        echo "# image-build=${got_build:-none} lệch ELF ($want_build)"
        bad=1
    }
    [ "$got_text" = "$want_text" ] || {
        echo "# image-text=${got_text:-none} lệch ELF ($want_text)"
        bad=1
    }

    # (4) **KT-261** — đúng 5 exception, đúng vector + mã lỗi + `cs=0x8`, `#PF` có `cr2` đúng.
    #
    # **KT-418d** — `-cpu max` (SMEP+SMAP bật **thật**): `sec_probe::run` **cố ý** gây thêm **2**
    # `#PF` để chứng minh hai ca âm phần cứng (`err=0x1` = SMAP đọc trang user khi `AC=0`;
    # `err=0x11` = SMEP nhảy vào trang user) ⇒ log sạch có **6 + 2 = 8** dòng `# exc: vec=`, không
    # phải 6. Đây **không** phải nới ngưỡng: chỉ cộng khi dòng `# smep/smap:` của `sec_probe` đo
    # **thật cả hai** (`smap_err=0x1`/`smap_ok=1`/`smep_err=0x11`/`smep_ok=1`/`hardened=1`), và
    # **bắt buộc** có đúng một dòng `err=0x1` + đúng một dòng `err=0x11`; CPU không có SMEP/SMAP
    # (`qemu64` — model mặc định của runner) ⇒ vẫn đúng **6**. Mọi dòng `# exc:` khác vẫn ĐỎ.
    expect_exc="$EXPECT_EXC"
    sec_neg=0
    if grep -qE '^# smep/smap: va=0x[0-9a-f]+ .*smap_err=0x1 smap_cr2=0x[0-9a-f]+ smap_ok=1 smep_err=0x11 smep_cr2=0x[0-9a-f]+ smep_ok=1 hardened=1$' "$log"; then
        sec_neg=2
        expect_exc=$((EXPECT_EXC + sec_neg))
        n="$(grep -cE '^# exc: vec=14 err=0x1 rip=0x[0-9a-f]+ cs=0x8 rflags=0x[0-9a-f]+$' "$log" || true)"
        [ "${n:-0}" -eq 1 ] || {
            echo "# ca âm SMAP của sec_probe: dòng '# exc: vec=14 err=0x1 …' xuất hiện ${n:-0} lần, cần đúng 1"
            bad=1
        }
        n="$(grep -cE '^# exc: vec=14 err=0x11 rip=0x[0-9a-f]+ cs=0x8 rflags=0x[0-9a-f]+$' "$log" || true)"
        [ "${n:-0}" -eq 1 ] || {
            echo "# ca âm SMEP của sec_probe: dòng '# exc: vec=14 err=0x11 …' xuất hiện ${n:-0} lần, cần đúng 1"
            bad=1
        }
    fi
    n="$(grep -c '^# exc: vec=' "$log" || true)"
    [ "${n:-0}" -eq "$expect_exc" ] || {
        echo "# có ${n:-0} dòng '# exc: vec=', cần $expect_exc (6 cố định + $sec_neg ca âm SMEP/SMAP của sec_probe trên -cpu max)"
        bad=1
    }
    grep -qE '^# exc: vec=3 err=0x0 rip=0x[0-9a-f]+ cs=0x8 rflags=0x[0-9a-f]+$' "$log" || {
        echo "# thiếu '# exc: vec=3 err=0x0 … cs=0x8' (int3)"
        bad=1
    }
    grep -qE '^# exc: vec=6 err=0x0 rip=0x[0-9a-f]+ cs=0x8 rflags=0x[0-9a-f]+$' "$log" || {
        echo "# thiếu '# exc: vec=6 err=0x0 … cs=0x8' (ud2)"
        bad=1
    }
    grep -qE '^# exc: vec=14 err=0x0 rip=0x[0-9a-f]+ cs=0x8 rflags=0x[0-9a-f]+$' "$log" || {
        echo "# thiếu '# exc: vec=14 err=0x0 … cs=0x8' (page fault)"
        bad=1
    }
    grep -qxF "# exc: cr2=$EXPECT_PF_ADDR" "$log" || {
        echo "# thiếu '# exc: cr2=$EXPECT_PF_ADDR' (CR2 của #PF)"
        bad=1
    }
    grep -qE '^# exc: vec=13 err=0x38 rip=0x[0-9a-f]+ cs=0x8 rflags=0x[0-9a-f]+$' "$log" || {
        echo "# thiếu '# exc: vec=13 err=0x38 … cs=0x8' (gp)"
        bad=1
    }
    grep -qE '^# exc: vec=254 err=0x0 rip=0x[0-9a-f]+ cs=0x8 rflags=0x[0-9a-f]+$' "$log" || {
        echo "# thiếu '# exc: vec=254 err=0x0 … cs=0x8' (isr_unknown)"
        bad=1
    }

    # (5) **KT-266** — APIC + timer: bốn dòng bằng chứng, mỗi dòng một lớp lỗi khác nhau.
    n="$(grep -cE '^# apic: id=[0-9]+ version=0x[0-9a-f]+ svr=0x[0-9a-f]+$' "$log" || true)"
    [ "${n:-0}" -eq 1 ] || {
        echo "# dòng '# apic: id=… version=0x… svr=0x…' xuất hiện ${n:-0} lần, cần đúng 1"
        bad=1
    }
    n="$(grep -cE '^# apic: ioapic id=[0-9]+ ver=0x[0-9a-f]+ entries=[0-9]+$' "$log" || true)"
    [ "${n:-0}" -eq 1 ] || {
        echo "# dòng '# apic: ioapic id=… ver=0x… entries=…' xuất hiện ${n:-0} lần, cần đúng 1"
        bad=1
    }
    n="$(grep -cE '^# timer: hz=[0-9]+ ticks=[0-9]+' "$log" || true)"
    [ "${n:-0}" -eq 1 ] || {
        echo "# dòng '# timer: hz=… ticks=…' xuất hiện ${n:-0} lần, cần đúng 1"
        bad=1
    }
    grep -E '^# timer: hz=' "$log" | grep -qE 'ticks=0( |$)' && {
        echo "# timer ticks=0 (timer không chạy)"
        bad=1
    }
    n="$(grep -cE '^# timer: eoi=[0-9]+ ticks=[0-9]+' "$log" || true)"
    [ "${n:-0}" -eq 1 ] || {
        echo "# dòng '# timer: eoi=… ticks=…' xuất hiện ${n:-0} lần, cần đúng 1"
        bad=1
    }
    grep -E '^# timer: eoi=' "$log" | grep -qE 'ticks=0( |$)' && {
        echo "# timer eoi ticks=0 (handler không đếm tick)"
        bad=1
    }
    # **KT-348a (D2-257)** — **bất biến thứ tự** của hai cửa sổ ngắt (nguồn: mã kernel, đọc lại
    # thanh ghi, không tin hằng số). Bản **cũ** không in dòng này ⇒ soak ĐỎ ⇒ ca kiểm **có răng**
    # với đúng lỗi D2-257: (a) `LVT_TIMER` arm **không mask** trong cửa sổ probe, (b) mở mask
    # redirection IRQ0 **trước** khi đặt `Destination` (đích cũ/rác).
    n="$(grep -cE '^# timer: lapic-window lvt_masked=[01] masked_before_unmask=[01] dest_bsp=[01] order=dest_first$' "$log" || true)"
    [ "${n:-0}" -eq 1 ] || {
        echo "# dòng '# timer: lapic-window lvt_masked=… masked_before_unmask=… dest_bsp=… order=dest_first' xuất hiện ${n:-0} lần, cần đúng 1"
        bad=1
    }
    for f in lvt_masked masked_before_unmask dest_bsp; do
        grep -E '^# timer: lapic-window ' "$log" | grep -qE " $f=1( |$)" || {
            echo "# timer lapic-window: $f phải = 1 (thứ tự mask/destination sai — D2-257)"
            bad=1
        }
    done
    # **KT-413** (nợ `N-3`) — **watchdog LAPIC** (vector `0x32`): arm được, **phát ngắt thật**
    # (`wakes > 0`), mask lại sau cửa sổ, PIT còn sống. Đây là bất biến "`hlt` không ngủ vô hạn":
    # thiếu nó, mất IRQ0 ⇒ boot treo im lặng (đúng lớp `KT-348a` đo được).
    n="$(grep -cE '^# timer: watchdog vector=0x32 armed=1 wakes=[1-9][0-9]* masked_after=1 pit_dead=0 ok=1$' "$log" || true)"
    [ "${n:-0}" -eq 1 ] || {
        echo "# dòng '# timer: watchdog vector=0x32 armed=1 wakes=<n> masked_after=1 pit_dead=0 ok=1' xuất hiện ${n:-0} lần, cần đúng 1 (nợ N-3)"
        bad=1
    }

    # (6) **KT-274** — PCI ECAM: một dòng bằng chứng (phần mạng đã gỡ ở `KT-421c`).
    n="$(grep -cE '^# pci: ecam base=0x[0-9a-f]+ buses=[0-9]+\.\.[0-9]+ functions=[1-9][0-9]*$' "$log" || true)"
    [ "${n:-0}" -eq 1 ] || {
        echo "# dòng '# pci: ecam base=0x… buses=… functions=…' xuất hiện ${n:-0} lần, cần đúng 1"
        bad=1
    }
    # (7) **KT-270** — bằng chứng U-mode: đúng **một** dòng `# umode: ring3 ran nr=12 ret=<len>`
    #     với `ret > 0`. Dòng này chỉ in khi ring 3 **thật sự** chạy và handler `int 0x80` đọc
    #     được số hiệu từ `rax` của ring 3; ảnh chỉ chạy CPL0 **không** có ⇒ ĐỎ.
    n="$(grep -cE '^# umode: ring3 ran nr=[0-9]+ ret=[0-9]+$' "$log" || true)"
    [ "${n:-0}" -eq 1 ] || {
        echo "# dòng '# umode: ring3 ran nr=<n> ret=<v>' xuất hiện ${n:-0} lần, cần đúng 1"
        bad=1
    }
    grep -qE '^# umode: ring3 ran nr=12 ret=[1-9][0-9]*$' "$log" || {
        echo "# dòng '# umode: ring3 ran nr=12 ret=<len>' không đúng (nr phải 12, ret > 0)"
        bad=1
    }

    # (9) **KT-278** — SMP 4 hart + IPI + TSS per-hart.
    for h in 1 2 3; do
        n="$(grep -Fxc "# smp: hart=$h online" "$log" || true)"
        [ "${n:-0}" -eq 1 ] || {
            echo "# dòng '# smp: hart=$h online' xuất hiện ${n:-0} lần, cần đúng 1"
            bad=1
        }
    done
    for h in 0 1 2 3; do
        n="$(grep -Fxc "# smp: hart=$h alive" "$log" || true)"
        [ "${n:-0}" -eq 1 ] || {
            echo "# dòng '# smp: hart=$h alive' xuất hiện ${n:-0} lần, cần đúng 1"
            bad=1
        }
    done
    n="$(grep -cE '^# smp: tss bases=\[0x[0-9a-f]+, 0x[0-9a-f]+, 0x[0-9a-f]+, 0x[0-9a-f]+\] ist1=\[0x[0-9a-f]+, 0x[0-9a-f]+, 0x[0-9a-f]+, 0x[0-9a-f]+\] distinct=Ok\(\(\)\) ist1_distinct=Ok\(\(\)\) tr=0x28 type=0x8b ok=1$' "$log" || true)"
    [ "${n:-0}" -eq 1 ] || {
        echo "# dòng '# smp: tss bases=[…] … distinct=Ok(()) … tr=0x28 type=0x8b ok=1' xuất hiện ${n:-0} lần, cần đúng 1"
        bad=1
    }
    n="$(grep -Fxc '# smp: ipi recv=1 intid=0x30' "$log" || true)"
    [ "${n:-0}" -eq 1 ] || {
        echo "# dòng '# smp: ipi recv=1 intid=0x30' xuất hiện ${n:-0} lần, cần đúng 1"
        bad=1
    }
    n="$(grep -cE '^# smp: online mask=0xf alive=0xf expect=0xf harts=4 ' "$log" || true)"
    [ "${n:-0}" -eq 1 ] || {
        echo "# dòng '# smp: online mask=0xf alive=0xf expect=0xf harts=4 …' xuất hiện ${n:-0} lần, cần đúng 1"
        bad=1
    }

    # (10) **KT-413c** (D2-261) — scheduler core trên TCB thật: 8 lượt dispatch + tổng kết.
    n="$(grep -cE '^# sched: tcb=t[0-9]+ hart=0 prio=[0-9]+ state=Running n=[0-9]+$' "$log" || true)"
    [ "${n:-0}" -eq 8 ] || {
        echo "# dòng '# sched: tcb=… hart=0 prio=<p> state=Running n=<k>' xuất hiện ${n:-0} lần, cần đúng 8"
        bad=1
    }
    n="$(grep -cE '^# sched: ticks=8 tcbs=4 preempts=[1-9][0-9]* wakes=4 viol=0 sleep_viol=0$' "$log" || true)"
    [ "${n:-0}" -eq 1 ] || {
        echo "# dòng '# sched: ticks=8 tcbs=4 … wakes=4 viol=0 sleep_viol=0' xuất hiện ${n:-0} lần, cần đúng 1"
        bad=1
    }
    n="$(grep -cE '^# sched: tcb=t[0-9]+ hart=0 prio=3 state=Running n=1$' "$log" || true)"
    [ "${n:-0}" -eq 1 ] || {
        echo "# dòng '# sched: tcb=… prio=3 … n=1' xuất hiện ${n:-0} lần, cần đúng 1 (dispatch đầu không chọn priority cao nhất)"
        bad=1
    }
    # Chặn/đánh thức **trên TCB thật** + bộ đếm **đơn điệu** và phủ đủ bốn TCB.
    n="$(grep -cE '^# sched: block tcb=t[0-9]+ hart=0 state=BlockedOnNotification$' "$log" || true)"
    [ "${n:-0}" -eq 1 ] || {
        echo "# dòng '# sched: block … state=BlockedOnNotification' xuất hiện ${n:-0} lần, cần đúng 1"
        bad=1
    }
    n="$(grep -cE '^# sched: wake tcb=t[0-9]+ hart=0 state=Ready$' "$log" || true)"
    [ "${n:-0}" -eq 1 ] || {
        echo "# dòng '# sched: wake … state=Ready' xuất hiện ${n:-0} lần, cần đúng 1"
        bad=1
    }
    u_prog="$(grep -E '^# sched: progress picks=[0-9]+ distinct=[0-9]+ delta=-?[0-9]+$' "$log" || true)"
    if [ -z "$u_prog" ]; then
        echo "# thiếu '# sched: progress picks=… distinct=… delta=…'"
        bad=1
    else
        u_delta="$(printf '%s\n' "$u_prog" | sed -n 's/.*delta=\(-\{0,1\}[0-9]*\)$/\1/p')"
        u_distinct="$(printf '%s\n' "$u_prog" | sed -n 's/.*distinct=\([0-9]*\).*/\1/p')"
        [ "${u_delta:-0}" -ge 0 ] || {
            echo "# sched progress delta=${u_delta:-0} < 0 (bộ đếm giảm)"
            bad=1
        }
        [ "${u_distinct:-0}" -eq 4 ] || {
            echo "# sched progress distinct=${u_distinct:-0}, cần 4 (không phải cả bốn TCB đã chạy)"
            bad=1
        }
    fi
    n="$(grep -cE '^# sched: hart=0 picked=t[0-9]+ n=[1-9][0-9]*$' "$log" || true)"
    [ "${n:-0}" -eq 1 ] || {
        echo "# dòng '# sched: hart=0 picked=t<ObjId> n=<k>' xuất hiện ${n:-0} lần, cần đúng 1"
        bad=1
    }

    # (10c) **KT-413c** (D2-261 mục #8) — **bốn hart**: bằng chứng duy nhất là dòng `# core smp:`
    # của `smp_suite::run_x64` (KT-413b) — không viết bản `# sched:` thứ hai.
    n="$(grep -cE '^# core smp: init .* harts=4 .* healthy=1$' "$log" || true)"
    [ "${n:-0}" -eq 1 ] || {
        echo "# dòng '# core smp: init … harts=4 … healthy=1' xuất hiện ${n:-0} lần, cần đúng 1"
        bad=1
    }
    mh_sum="$(grep -E '^# core smp: harts=4 picks=\[[0-9]+, [0-9]+, [0-9]+, [0-9]+\] first=\[[t0-9?]+, [t0-9?]+, [t0-9?]+, [t0-9?]+\] distinct=[0-9]+ double=0 prio_ok=1 sleep_ok=1 migrate=[0-9]+ invariants_ok=1$' "$log" || true)"
    if [ -z "$mh_sum" ]; then
        echo "# thiếu '# core smp: harts=4 … double=0 … invariants_ok=1' (không có bằng chứng bốn hart)"
        bad=1
    else
        mh_p0="$(printf '%s\n' "$mh_sum" | sed -n 's/.*picks=\[\([0-9]*\), [0-9]*, [0-9]*, [0-9]*\].*/\1/p')"
        mh_p1="$(printf '%s\n' "$mh_sum" | sed -n 's/.*picks=\[[0-9]*, \([0-9]*\), [0-9]*, [0-9]*\].*/\1/p')"
        mh_p2="$(printf '%s\n' "$mh_sum" | sed -n 's/.*picks=\[[0-9]*, [0-9]*, \([0-9]*\), [0-9]*\].*/\1/p')"
        mh_p3="$(printf '%s\n' "$mh_sum" | sed -n 's/.*picks=\[[0-9]*, [0-9]*, [0-9]*, \([0-9]*\)\].*/\1/p')"
        for pair in "0:$mh_p0" "1:$mh_p1" "2:$mh_p2" "3:$mh_p3"; do
            [ "${pair#*:}" -ge 1 ] || {
                echo "# core smp picks[${pair%%:*}]=${pair#*:} — hart ${pair%%:*} chưa dispatch TCB nào"
                bad=1
            }
        done
        mh_dist="$(printf '%s\n' "$mh_sum" | sed -n 's/.*distinct=\([0-9]*\) double=.*/\1/p')"
        [ "${mh_dist:-0}" -ge 2 ] || {
            echo "# core smp distinct=${mh_dist:-0} — chưa có hai TCB khác nhau cùng chạy"
            bad=1
        }
    fi

    # (10e) **KT-413c** — priority **tĩnh** + sleep/wake đo trên TCB thật; kịch bản là **hàm
    # thuần** của 8 lượt dispatch nên các giá trị là **hằng**, không phải "một cửa sổ đo được".
    n="$(grep -cE '^# sched: prio first=t[0-9]+ viol=0 ticks=8 preempts=3 picks=\[1, 3, 3, 1\]$' "$log" || true)"
    [ "${n:-0}" -eq 1 ] || {
        echo "# dòng '# sched: prio first=t… viol=0 ticks=8 preempts=3 picks=[1, 3, 3, 1]' xuất hiện ${n:-0} lần, cần đúng 1"
        bad=1
    }
    # `first=` phải **đúng** TCB của dòng dispatch đầu (`prio=3`) — priority thật, không phải
    # một id bất kỳ được in ra.
    prio_first="$(sed -n 's/^# sched: prio first=t\([0-9]*\) .*/\1/p' "$log" | head -1)"
    disp_first="$(sed -n 's/^# sched: tcb=t\([0-9]*\) hart=0 prio=3 state=Running n=1$/\1/p' "$log" | head -1)"
    [ -n "$prio_first" ] && [ "$prio_first" = "$disp_first" ] || {
        echo "# sched prio first=t${prio_first:-none} khác TCB prio=3 của lượt dispatch đầu (t${disp_first:-none})"
        bad=1
    }
    n="$(grep -cE '^# sched: sleep wakes=4 viol=0 ticks=8$' "$log" || true)"
    [ "${n:-0}" -eq 1 ] || {
        echo "# dòng '# sched: sleep wakes=4 viol=0 ticks=8' xuất hiện ${n:-0} lần, cần đúng 1"
        bad=1
    }

    # (10f) **KT-336a** — khoá MCS bọc lưu/tắt ngắt: **loại trừ hai ngữ cảnh** (`denied=1`,
    # `overlap=0`, `in_cs=0`) + **ngắt bị hoãn** (`during == before`, `delivered=1`, `after >
    # before`, `if_inside=0`). Hai dòng đo hai bất biến độc lập; thiếu một dòng ⇒ ĐỎ.
    n="$(grep -cE '^# lock: mcs acquired=[1-9][0-9]* contended=[0-9]+ denied=1 overlap=0 in_cs=0 ok=1$' "$log" || true)"
    [ "${n:-0}" -eq 1 ] || {
        echo "# dòng '# lock: mcs acquired=… denied=1 overlap=0 in_cs=0 ok=1' xuất hiện ${n:-0} lần, cần đúng 1"
        bad=1
    }
    n="$(grep -cE '^# lock: irq deferred=1 delivered=1 before=[0-9]+ during=[0-9]+ after=[0-9]+ if_before=1 if_inside=0 ok=1$' "$log" || true)"
    [ "${n:-0}" -eq 1 ] || {
        echo "# dòng '# lock: irq deferred=1 delivered=1 … if_inside=0 ok=1' xuất hiện ${n:-0} lần, cần đúng 1"
        bad=1
    }
    n="$(grep -cE '^ok 27 - lock: mcs irq guard$' "$log" || true)"
    [ "${n:-0}" -eq 1 ] || {
        echo "# dòng 'ok 27 - lock: mcs irq guard' xuất hiện ${n:-0} lần, cần đúng 1"
        bad=1
    }
    # **KT-340a** — W^X kernel: bằng chứng + hai TAP (30/31).
    n="$(grep -cE '^# wx: cr0_wp=1 text_end=0x[0-9a-f]+ .* wx_pages=[0-9]+ pt=0x[0-9a-f]+$' "$log" || true)"
    [ "${n:-0}" -eq 1 ] || {
        echo "# dòng '# wx: cr0_wp=1 … wx_pages=… pt=0x…' xuất hiện ${n:-0} lần, cần đúng 1"
        bad=1
    }
    n="$(grep -cE '^# wx: text write addr=0x[0-9a-f]+ err=0x3 cr2=0x[0-9a-f]+ unchanged=1$' "$log" || true)"
    [ "${n:-0}" -eq 1 ] || {
        echo "# dòng '# wx: text write … err=0x3 … unchanged=1' xuất hiện ${n:-0} lần, cần đúng 1"
        bad=1
    }
    n="$(grep -cE '^ok 28 - wx: kernel sections$' "$log" || true)"
    [ "${n:-0}" -eq 1 ] || {
        echo "# dòng 'ok 28 - wx: kernel sections' xuất hiện ${n:-0} lần, cần đúng 1"
        bad=1
    }
    n="$(grep -cE '^ok 29 - wx: text write faults$' "$log" || true)"
    [ "${n:-0}" -eq 1 ] || {
        echo "# dòng 'ok 29 - wx: text write faults' xuất hiện ${n:-0} lần, cần đúng 1"
        bad=1
    }

    # **KT-340d** — TLB shootdown đa hart + `IpiMailbox` 3/3 port (TAP 32): hart 1 đọc lại VA sau
    # `TlbFlush` phải thấy mapping **mới** (`remap_obs` = frame B), và BSP phải phục vụ `TlbFlush`
    # của hart 1 **trong lúc chờ ACK** (`own_wait=acked`) — đúng lỗi v1 **N5**. Ba dòng, mỗi dòng
    # **đúng một** lần: "đã gửi" và "đã ACK" là hai số khác nhau nên không thể xanh nhờ một dòng.
    n="$(grep -cE '^# tlb: shootdown ' "$log" || true)"
    [ "${n:-0}" -eq 1 ] || {
        echo "# dòng '# tlb: shootdown ' xuất hiện ${n:-0} lần, cần đúng 1"
        bad=1
    }
    n="$(grep -cE '^# tlb: shootdown .*stale=0xa1a1111122223333 remap_obs=0xb2b2444455556666 .*chain_read=0xd4d4aaaabbbbcccc .*peer_wait=acked own_wait=acked remap_ok=1 chain_ok=1 restored=1 ok=1$' "$log" || true)"
    [ "${n:-0}" -eq 1 ] || {
        echo "# dòng '# tlb: shootdown … remap_obs=<mới> … own_wait=acked … ok=1' xuất hiện ${n:-0} lần, cần đúng 1"
        bad=1
    }
    n="$(grep -cE '^ok 30 - tlb: shootdown ap->bsp$' "$log" || true)"
    [ "${n:-0}" -eq 1 ] || {
        echo "# dòng 'ok 30 - tlb: shootdown ap->bsp' xuất hiện ${n:-0} lần, cần đúng 1"
        bad=1
    }
    n="$(grep -cE '^# ipi: mailbox posted=[1-9][0-9]* coalesced=[0-9]+ sent=[1-9][0-9]* drained=[1-9][0-9]* empty=[0-9]+ acked=[1-9][0-9]* invalid=0 local=[0-9]+ timeouts=0 busy=[0-9]+ vector=0x30 target=1 online=0x[0-9a-f]+ ok=1$' "$log" || true)"
    [ "${n:-0}" -eq 1 ] || {
        echo "# dòng '# ipi: mailbox posted=… sent=… acked=… invalid=0 timeouts=0 vector=0x30 ok=1' xuất hiện ${n:-0} lần, cần đúng 1"
        bad=1
    }
    n="$(grep -cE '^# ipi: pcid supported=[01] pge_supported=[01] cr4_pcid=0 cr4_pge=0 full_flush=1 reason=no-pcid-per-va-invlpg$' "$log" || true)"
    [ "${n:-0}" -eq 1 ] || {
        echo "# dòng '# ipi: pcid … cr4_pcid=0 cr4_pge=0 full_flush=1' xuất hiện ${n:-0} lần, cần đúng 1"
        bad=1
    }

    # **KT-340c** — `vifast-core` trong ảnh + `7C-r13` + sáu TAP core (33..38). Ba dòng bằng chứng
    # dưới đây là ba bất biến **độc lập**: (i) `Machine` nằm trong `.bss` ảnh và qua pin D2-84;
    # (ii) `MessageInfo` trả về ở `r13` (kernel đối chiếu vùng nhận + mã thoát ring 3); (iii)
    # `RFLAGS.IF` tắt trong vùng găng và **khôi phục** sau khi nhả khoá.
    n="$(grep -cE '^# core: addr=0x[0-9a-f]+ size=[0-9]+ pin=196608 in_image=1 harts=[1-8] objects=[0-9]+ caps=[0-9]+ healthy=1$' "$log" || true)"
    [ "${n:-0}" -eq 1 ] || {
        echo "# dòng '# core: … pin=196608 in_image=1 … healthy=1' xuất hiện ${n:-0} lần, cần đúng 1"
        bad=1
    }
    n="$(grep -cE '^# core 7c-r13: recv_err=0 exit=0x4 info_seen_expected=0x80000341 mr3_expected=0x34100003 area_info=0x80000341 area_mr3=0x34100003$' "$log" || true)"
    [ "${n:-0}" -eq 1 ] || {
        echo "# dòng '# core 7c-r13: … area_info=0x80000341 area_mr3=0x34100003' xuất hiện ${n:-0} lần, cần đúng 1"
        bad=1
    }
    n="$(grep -cE '^# core lock: irq_before=1 irq_inside=0 irq_after=1 acquired=[1-9][0-9]* overlap=0 in_cs=0 ok=1$' "$log" || true)"
    [ "${n:-0}" -eq 1 ] || {
        echo "# dòng '# core lock: irq_before=1 irq_inside=0 irq_after=1 … ok=1' xuất hiện ${n:-0} lần, cần đúng 1"
        bad=1
    }
    for want in \
        "ok 31 - core: Machine linked in image, pin + invariants" \
        "ok 32 - core: Tcb.Configure priority + vspace rollback" \
        "ok 33 - ipc: ring3 send 8 MR -> endpoint recv (MR4..MR7 buffer)" \
        "ok 34 - core: 7c-r13 MessageInfo from r13 (r12 keeps MR3)" \
        "ok 35 - core: Tcb.Suspend(Defer) safe point + Resume entry" \
        "ok 36 - lock: RFLAGS.IF masked in critical section, restored after"; do
        n="$(grep -Fxc "$want" "$log" || true)"
        [ "${n:-0}" -eq 1 ] || {
            echo "# dòng '$want' xuất hiện ${n:-0} lần, cần đúng 1"
            bad=1
        }
    done

    # **KT-341** — shell sản phẩm dùng chung: dòng tổng hợp do **kernel** in (không phải lời
    # shell) phải có đủ bằng chứng prompt/help/echo/exit + `user_cs=1` (thật sự từ CPL3). Bốn TAP
    # 37..40 ở trên đã đòi đủ số dòng `ok`; dòng này chốt **nội dung** của phép đo.
    n="$(grep -cE '^# shell: exit code=0 state=0 puts=[1-9][0-9]* bytes=[1-9][0-9]* hash=0x[0-9a-f]{16} prompt=1 help=1 echo=1 exit_line=1 .*user_cs=1 ' "$log" || true)"
    [ "${n:-0}" -eq 1 ] || {
        echo "# dòng '# shell: exit code=0 … prompt=1 help=1 echo=1 exit_line=1 … user_cs=1' xuất hiện ${n:-0} lần, cần đúng 1"
        bad=1
    }

    # **KT-341b** — `ps` (kernel trả lời từ `TcbState`) + `wait`/`kill` (procsrv U-mode) +
    # `Tcb.Suspend(victim)` do kernel thi hành. Cùng bộ kiểm với `run-x86_64.sh` (một nguồn).
    for want in '# shell: ps n=3' '# proc: up proto=wait/kill'; do
        n="$(grep -Fxc "$want" "$log" || true)"
        [ "${n:-0}" -eq 1 ] || {
            echo "# dòng '$want' xuất hiện ${n:-0} lần, cần đúng 1"
            bad=1
        }
    done
    n="$(grep -cE '^# shell: wait pid=[0-9]+ code=65535$' "$log" || true)"
    [ "${n:-0}" -eq 1 ] || {
        echo "# dòng '# shell: wait pid=<n> code=65535' xuất hiện ${n:-0} lần, cần đúng 1"
        bad=1
    }
    n="$(grep -cE '^# shell: kill pid=[0-9]+ code=0$' "$log" || true)"
    [ "${n:-0}" -eq 1 ] || {
        echo "# dòng '# shell: kill pid=<n> code=0' xuất hiện ${n:-0} lần, cần đúng 1"
        bad=1
    }
    n="$(grep -cE '^# proc: victim pid=[0-9]+ suspend=1 ' "$log" || true)"
    [ "${n:-0}" -eq 1 ] || {
        echo "# dòng '# proc: victim pid=<n> suspend=1' xuất hiện ${n:-0} lần, cần đúng 1"
        bad=1
    }
    n="$(grep -cE '^# shell: exit .* ps=1 wait=1 kill=1 .*victim_suspended=1 kill_ok=1 ' "$log" || true)"
    [ "${n:-0}" -eq 1 ] || {
        echo "# dòng exit có ps=1 wait=1 kill=1 victim_suspended=1 kill_ok=1 xuất hiện ${n:-0} lần, cần đúng 1"
        bad=1
    }

    # (11) long mode **thật** + halt sạch.
    grep -q 'lma=1' "$log" || {
        echo "# thiếu 'lma=1' (long mode chưa bật thật)"
        bad=1
    }
    n="$(grep -Fxc "$HALT_LINE" "$log" || true)"
    [ "${n:-0}" -eq 1 ] || {
        echo "# dòng halt '$HALT_LINE' xuất hiện ${n:-0} lần, cần đúng 1"
        bad=1
    }

    # (11b) **KT-408e** (D2-263) — TAP 43..46 + bằng chứng **SMEP/SMAP** (`KT-413`/`KT-418`):
    # kiểm **đích danh** nhãn từng ca, không chỉ dựa phép đếm `ok` ở (1) — ảnh in lặp ca cũ vẫn
    # đủ 46 dòng `ok` nhưng rơi mất pha bốn hart / SMEP-SMAP / mốc 2b thì phải ĐỎ. Tên ca lấy **nguyên văn**
    # từ `run-x86_64.sh::check_core_smp` và `sec_probe.rs` (một hợp đồng, không hai bản).
    for line in \
        'ok 41 - core smp 4 hart' \
        'ok 42 - core smp sleep migrate' \
        'ok 43 - smep/smap: bat va ca am' \
        'ok 44 - umode: elf exec (DebugPutStr+Clock+Exit)' \
        'ok 45 - umode: ramdisk run' \
        'ok 46 - umode: run2b tcb + shell resume' \
        'ok 47 - umode: ipc2c 2 procs cr3 + call/recv/reply'; do
        n="$(grep -Fxc "$line" "$log" || true)"
        [ "${n:-0}" -eq 1 ] || {
            echo "# dòng '$line' xuất hiện ${n:-0} lần, cần đúng 1"
            bad=1
        }
    done
    # Hai dòng `# smep/smap:` — một ở `kmain` (bật `CR4` khi `CPUID.07H` cho phép) + một ở TAP 45
    # (`sec_probe` đo ca âm thật). Cả hai phải kết luận `hardened=1`; theo `fpu.rs::hardened()`
    # nghĩa là "CPU có thì **đã bật**" nên đúng trên cả `qemu64` (không có SMEP/SMAP) lẫn
    # `-cpu max` (có và bật), còn `hardened=0` = có mà chưa bật ⇒ ĐỎ.
    n_all="$(grep -cE '^# smep/smap: ' "$log" || true)"
    n_hard="$(grep -cE '^# smep/smap: .*hardened=1$' "$log" || true)"
    if [ "${n_all:-0}" -ne 2 ] || [ "${n_hard:-0}" -ne 2 ]; then
        echo "# dòng '# smep/smap: … hardened=1' đúng ${n_hard:-0}/${n_all:-0} dòng, cần 2/2 (kmain + sec_probe)"
        bad=1
    fi

    # (11c) **KT-452** (`D2-314`, mốc 2a parity x86_64) — pha **ramdisk** + lệnh `run <tên>`:
    # bảng `{tên, bytes}` **hai** chương trình trong ảnh (`# umode: ramdisk table entries=2 …`),
    # lệnh của đường shell đi qua đúng vòng lệnh (`shellpath> run …`), ca âm **có tên**
    # (`# umode: ramdisk run name=nosuch ok=0 err=NoSuchProgram` — **không** PANIC), và chương
    # trình **thứ hai** chạy ở CPL3 (`# umode: ramdisk run name=hi … exit=0 … ok=1`). Ảnh mất pha
    # này mà vẫn in đủ 46 dòng `ok` (in lặp ca cũ) ⇒ soak ĐỎ.
    n="$(grep -cE '^# umode: ramdisk load name=hi entry=0x70800000 ' "$log" || true)"
    [ "${n:-0}" -eq 1 ] || {
        echo "# dòng '# umode: ramdisk load name=hi entry=0x70800000 …' xuất hiện ${n:-0} lần, cần đúng 1 (KT-452)"
        bad=1
    }
    n="$(grep -cE '^# umode: ramdisk table ' "$log" || true)"
    [ "${n:-0}" -eq 1 ] || {
        echo "# dòng '# umode: ramdisk table …' xuất hiện ${n:-0} lần, cần đúng 1 (KT-452)"
        bad=1
    }
    for want in "entries=2" "names=hello,hi" "ok=1"; do
        grep -E '^# umode: ramdisk table ' "$log" | grep -Fq "$want" || {
            echo "# dòng '# umode: ramdisk table' không có '$want' (bảng phải có hai chương trình)"
            bad=1
        }
    done
    for want in 'hello_bytes=[1-9][0-9]*' 'hi_bytes=[1-9][0-9]*' \
        'hello_pages=[1-9][0-9]*' 'hi_pages=[1-9][0-9]*'; do
        grep -E '^# umode: ramdisk table ' "$log" | grep -qE " $want( |$)" || {
            echo "# dòng '# umode: ramdisk table' thiếu '$want' (chương trình chưa nạp / bytes = 0)"
            bad=1
        }
    done
    for want in 'shellpath> run hello' 'shellpath> run nosuch' 'shellpath> run hi'; do
        n="$(grep -Fxc "$want" "$log" || true)"
        [ "${n:-0}" -eq 1 ] || {
            echo "# dòng '$want' xuất hiện ${n:-0} lần, cần đúng 1 (lệnh run của đường shell)"
            bad=1
        }
    done
    n="$(grep -cE '^# umode: ramdisk run name=nosuch ok=0 err=NoSuchProgram$' "$log" || true)"
    [ "${n:-0}" -eq 1 ] || {
        echo "# dòng '# umode: ramdisk run name=nosuch ok=0 err=NoSuchProgram' xuất hiện ${n:-0} lần, cần đúng 1 (ca âm có tên)"
        bad=1
    }
    n="$(grep -cE '^# umode: ramdisk run name=hi bytes=[1-9][0-9]* pages=[1-9][0-9]* ' "$log" || true)"
    [ "${n:-0}" -eq 1 ] || {
        echo "# dòng '# umode: ramdisk run name=hi bytes=… pages=…' xuất hiện ${n:-0} lần, cần đúng 1"
        bad=1
    }
    for want in "exit=0" "state=Inactive" "ok=1"; do
        grep -E '^# umode: ramdisk run name=hi ' "$log" | grep -Fq "$want" || {
            echo "# dòng '# umode: ramdisk run name=hi' không có '$want'"
            bad=1
        }
    done
    hi_line="$(grep -E '^# umode: ramdisk run name=hi ' "$log" || true)"
    hi_puts="$(printf '%s\n' "$hi_line" | sed -n 's/.* puts=\([0-9][0-9]*\) .*/\1/p')"
    [ -n "$hi_puts" ] && [ "$hi_puts" -ge 2 ] || {
        echo "# dòng '# umode: ramdisk run name=hi' có puts='${hi_puts:-none}', cần ≥ 2 (DebugPutStr từ CPL3)"
        bad=1
    }
    n="$(grep -cE '^# umode: ramdisk summary ' "$log" || true)"
    [ "${n:-0}" -eq 1 ] || {
        echo "# dòng '# umode: ramdisk summary …' xuất hiện ${n:-0} lần, cần đúng 1"
        bad=1
    }
    grep -E '^# umode: ramdisk summary ' "$log" | grep -qE ' runs=[2-9][0-9]* ' || {
        echo "# dòng '# umode: ramdisk summary' không có 'runs=<số>' (chưa chạy đủ hai chương trình)"
        bad=1
    }
    grep -E '^# umode: ramdisk summary ' "$log" | grep -qE ' neg=[1-9][0-9]* ' || {
        echo "# dòng '# umode: ramdisk summary' không có 'neg=<số>' (ca âm có tên chưa chạy)"
        bad=1
    }

    # (12) không PANIC nào (in cả dòng thụt đầu dòng — fail-closed).
    n="$(grep -cE '^[[:space:]]*PANIC' "$log" || true)"
    [ "${n:-0}" -eq 0 ] || {
        echo "# có ${n:-0} dòng PANIC"
        bad=1
    }
    return "$bad"
}

# ------------------------------------------------------------------ --selftest (không QEMU)
# Log **tổng hợp** đúng khuôn ảnh in ra (chỉ các dòng bộ đọc dùng tới). Ca dương phải XANH; mỗi ca
# âm phải ĐỎ. Nếu một ca âm lại XANH thì bộ đọc là "dấu cao su" và soak đang PASS giả.
# **KT-464** — mili-giây (macOS **không** có `date +%N`); perl là phụ thuộc sẵn có của `qemu_guard`.
_selftest_now_ms() { perl -MTime::HiRes=time -e 'printf "%d", time * 1000' 2>/dev/null || echo 0; }

selftest() {
    local tmp fails=0 cases=0 pos=1 good tp_from=0 _t0
    _t0="$(_selftest_now_ms)"
    local _t_mut _t_drain
    _t_mut="$(_selftest_now_ms)"
    tmp="$(mktemp -d "${TMPDIR:-/tmp}/soak-x64-selftest.XXXXXX")" || die "không tạo được thư mục tạm"
    good="$tmp/good.log"
    cat >"$good" <<'EOF'
TAP version 13
1..47
# conf image: build=0123456789abcdef text=135168
# viFastOs x86_64: long mode cr0=0x0000000080000011 cr4=0x0000000000000020 cr3=0x0000000000116000 efer=0x0000000000000d00 lma=1
# viFastOs x86_64: boot eax=0x00000000 ebx=0x00001580 pvh_magic=0x336ec578 pvh_ok=1
# viFastOs x86_64: serial com1=0x3f8 divisor=1 lcr=0x03
# viFastOs x86_64: identity map 0x0..0x40000000 pages=512 pml4=0x116000
# viFastOs x86_64: mmio map 0x80000000..0x100000000 pages=1024 pcd=1
# viFastOs x86_64: gdt base=0x113268 limit=55 tr=0x28 tss=0x1370a4 ist1=0x11c000
# viFastOs x86_64: idt base=0x136098 limit=4095 entries=256 df_ist=1
ok 1 - gdt: loaded
ok 2 - idt: loaded
# exc: vec=3 err=0x0 rip=0x100431 cs=0x8 rflags=0x6
ok 3 - exc: int3
# exc: vec=6 err=0x0 rip=0x100440 cs=0x8 rflags=0x10006
ok 4 - exc: ud2
# exc: vec=14 err=0x0 rip=0x100450 cs=0x8 rflags=0x10006
# exc: cr2=0x700000000000
ok 5 - exc: page fault
# exc: vec=13 err=0x38 rip=0x100464 cs=0x8 rflags=0x10006
ok 6 - exc: gp
# exc: vec=254 err=0x0 rip=0x100472 cs=0x8 rflags=0x6
ok 7 - exc: unknown
# apic: id=0 version=0x14 svr=0x1ff
ok 8 - apic: lapic
# apic: ioapic id=0 ver=0x20 entries=24
ok 9 - apic: ioapic
# timer: hz=84 ticks=3 window_pit=28299
ok 10 - timer: ticks
# timer: lapic-window lvt_masked=1 masked_before_unmask=1 dest_bsp=1 order=dest_first
# timer: watchdog vector=0x32 armed=1 wakes=26 masked_after=1 pit_dead=0 ok=1
# timer: eoi=3 ticks=3 spurious=0
ok 11 - timer: eoi
# umode: iretq entry=0x4000000000 sp=0x4000002000 rflags=0x202 cs=0x23 ss=0x1b code_va=0x4000000000 code_pa=0x114000 code_bytes=516 stack_va=0x4000001000 stack_pa=0x121000 syscall_stack=0x12a000
# umode: int80 nr=12 cs=0x23 rip=0x4000000025 user=1
# umode: ring3 ran nr=12 ret=14
ok 12 - umode: ring3
# syscall: msr efer=0xd01 sce=1 nxe=1 star=0x0010000800000000 fmask=0x44700 ac_mask=1 retcs=0x23 retss=0x1b gs_scratch=0x15f1a0 kstack=0x13a000
# syscall: ran nr=12 ret=14 err=0 cs=0x23 ac=0 user=1
# umode: int80 ret error=0 value=14 printed=14 ptr=0x4000000039 len=14
ok 13 - umode: ret
# umode: exit code=0 nr=14
ok 14 - umode: exit
# pci: ecam base=0xb0000000 buses=0..255 functions=7
ok 15 - pci: ecam
# pci: dev 00:02.0 vendor=0x1af4 device=0x1000 class=0x0200 network hdr=0x00
# smp: hart=1 online
# smp: hart=2 online
# smp: hart=3 online
ok 16 - smp: online
# smp: tss bases=[0x1370a4, 0x13710c, 0x137174, 0x1371dc] ist1=[0x11c000, 0x11d000, 0x11e000, 0x11f000] distinct=Ok(()) ist1_distinct=Ok(()) tr=0x28 type=0x8b ok=1
ok 17 - smp: tss
# smp: ipi recv=1 intid=0x30
ok 18 - smp: ipi
# smp: hart=1 alive
# smp: hart=2 alive
# smp: hart=3 alive
# smp: hart=0 alive
# smp: online mask=0xf alive=0xf expect=0xf harts=4 ap_ticks=10 waited_online_us=10563 waited_alive_us=159968
ok 19 - smp: alive
# sched: tcb=t2 hart=0 prio=3 state=Running n=1
# sched: tcb=t2 hart=0 prio=3 state=Running n=2
# sched: tcb=t3 hart=0 prio=2 state=Running n=3
# sched: tcb=t3 hart=0 prio=2 state=Running n=4
# sched: tcb=t2 hart=0 prio=3 state=Running n=5
# sched: tcb=t3 hart=0 prio=2 state=Running n=6
# sched: tcb=t1 hart=0 prio=1 state=Running n=7
# sched: tcb=t4 hart=0 prio=0 state=Running n=8
# sched: block tcb=t2 hart=0 state=BlockedOnNotification
# sched: wake tcb=t2 hart=0 state=Ready
# sched: ticks=8 tcbs=4 preempts=3 wakes=4 viol=0 sleep_viol=0
# sched: progress picks=8 distinct=4 delta=8
# sched: hart=0 picked=t2 n=3
ok 20 - sched: two tasks ran
ok 21 - sched: preempted
ok 22 - sched: block wake
# core smp: online mask=0xf harts=4 expect=4
# core smp: init addr=0x22f000 size=184712 pin=196608 harts=4 untyped=1 base=0x212000 bytes=16384 healthy=1
# core smp: harts=4 picks=[2, 2, 2, 2] first=[t4, t1, t2, t3] distinct=4 double=0 prio_ok=1 sleep_ok=1 migrate=0 invariants_ok=1
ok 23 - sched: multi-hart
# com: lock ok=1 contended=3
ok 24 - com: lock
# sched: prio first=t2 viol=0 ticks=8 preempts=3 picks=[1, 3, 3, 1]
# sched: sleep wakes=4 viol=0 ticks=8
ok 25 - sched: priority
ok 26 - sched: sleep wake
# lock: mcs acquired=2 contended=1 denied=1 overlap=0 in_cs=0 ok=1
# lock: irq deferred=1 delivered=1 before=2 during=2 after=3 if_before=1 if_inside=0 ok=1
ok 27 - lock: mcs irq guard
# exc: vec=14 err=0x3 rip=0x1002b0 cs=0x8 rflags=0x10002
# exc: cr2=0x100040
# wx: cr0_wp=1 text_end=0x123000 rodata_end=0x124000 data_end=0x151000 text=0x0000000000100063 rodata=0x0000000000121063 data=0x8000000000124063 low=0x8000000000008063 wx_pages=1 pt=0x116000
# wx: text write addr=0x100040 err=0x3 cr2=0x100040 unchanged=1
# wx: data write addr=0x124100 written=1 restored=1
ok 28 - wx: kernel sections
ok 29 - wx: text write faults
# core: addr=0x1570c0 size=184792 pin=196608 in_image=1 harts=1 objects=10 caps=10 healthy=1
# core buffer: va=0x1000005000 mr_offset=80 extra_offset=560 configure_offset=608 harts=1
# core configure: priority_old=4 priority_now=9 err_cfg=0 err_vspace=14 err_entry=0 vspace=0 configure=2
# core ipc: send_err=0 len=8 mr0=0x340c0000 mr3=0x340c0003 mr4=0x340c0004 mr7=0x340c0007 server=Ready
# core 7c-r13: recv_err=0 exit=0x4 info_seen_expected=0x80000341 mr3_expected=0x34100003 area_info=0x80000341 area_mr3=0x34100003
# core suspend: switched=1 state=Inactive resume_entry=0x10000001c6 resume_ok=1 exit=0x4 deferred=1 resume_stat=1
# core lock: irq_before=1 irq_inside=0 irq_after=1 acquired=14 overlap=0 in_cs=0 ok=1
ok 31 - core: Machine linked in image, pin + invariants
ok 32 - core: Tcb.Configure priority + vspace rollback
ok 33 - ipc: ring3 send 8 MR -> endpoint recv (MR4..MR7 buffer)
ok 34 - core: 7c-r13 MessageInfo from r13 (r12 keeps MR3)
ok 35 - core: Tcb.Suspend(Defer) safe point + Resume entry
ok 36 - lock: RFLAGS.IF masked in critical section, restored after
# shell: load entry=0x700000d0 base=0x70000000+3p segs=2 stack_top=0x70010000 buf_va=0x70009000 ring_va=0x43000000 script=27B root=0x1ed000
# shell: enter cpl=3 entry=0x700000d0 rsp=0x70010000 cr3=0x1ed000 tcb=18 untyped=11 fresh=0
# shell: up cmds=help/echo/ps/wait/kill/exit
# shell: input=ring va=0x43000000
shell>
# shell: help cmds=6
  help | echo <text> | ps | wait <pid> | kill <pid> | exit
shell>
# shell: echo same-source
shell>
# shell: exit code=0
# shell: exit code=0 state=0 puts=57 bytes=474 hash=0x48d61cf996bfc7ff prompt=1 help=1 echo=1 exit_line=1 ps=1 wait=1 kill=1 syscalls=88 yields=8 user_cs=1 switches=8 ps_replies=1 victim_suspended=1 kill_ok=1 objects=27 caps=35
# core: ps entries=3 replies=1 (kernel đọc TcbState từ Machine)
# shell: ps n=3
  pid=27 state=Ready
  pid=18 state=Running
  pid=8 state=Ready
shell>
# proc: up proto=wait/kill
# proc: wait pid=8 code=65535
# shell: wait pid=8 code=65535
shell>
# proc: kill pid=8 code=0
# proc: victim pid=8 suspend=1 (kernel thi hành Tcb.Suspend sau EV_KILL)
# shell: kill pid=8 code=0
shell>
ok 37 - shell: prompt + clean Exit from CPL3 through core int 0x80
ok 38 - shell: help + echo builtin (16 core syscalls, no ktest code in ELF)
ok 39 - shell: ps served by kernel EP_PS from Machine TcbState (n=3)
ok 40 - shell: wait + kill via procsrv EP_PROC, victim suspended by kernel
# tlb: shootdown va=0x1000006000 stale=0xa1a1111122223333 remap_obs=0xb2b2444455556666 expect=(0xa1a1111122223333,0xb2b2444455556666) adopt_ack=1 remap_ack=2 remap_seq=2 chain_va=0x1000007000 chain_obs=0xd4d4aaaabbbbcccc chain_ack=3 chain_seq=3 chain_read=0xd4d4aaaabbbbcccc expect_chain=(0xc3c3777788889999,0xd4d4aaaabbbbcccc) peer_wait=acked own_wait=acked remap_ok=1 chain_ok=1 restored=1 ok=1
# ipi: mailbox posted=6 coalesced=0 sent=6 drained=6 empty=2 acked=6 invalid=0 local=0 timeouts=0 busy=0 vector=0x30 target=1 online=0xf ok=1
# ipi: pcid supported=0 pge_supported=1 cr4_pcid=0 cr4_pge=0 full_flush=1 reason=no-pcid-per-va-invlpg
ok 30 - tlb: shootdown ap->bsp
# KT-413 — TAP 43/44 của `vifast-ktest::smp_suite::run_x64` (bốn hart + sleep/migrate).
ok 41 - core smp 4 hart
ok 42 - core smp sleep migrate
# KT-418 — SMEP/SMAP: `kmain` bật `CR4.SMEP/SMAP` khi `CPUID.07H` cho phép (mặc định `qemu64`
# không có ⇒ 0/0, `hardened()` vẫn 1 vì "không có gì để bật"); `sec_probe` (TAP 45) in dòng đo.
# smep/smap: cpuid_smep=0 cpuid_smap=0 smep=0 smap=0 cr4=0x0000000000000020 hardened=1
# smep/smap: va=0x1000000000 cpuid_smep=0 cpuid_smap=0 smep=0 smap=0 smap_deferred=0 cr4=0x0000000000000020 smap_err=0x0 smap_cr2=0x0 smap_ok=1 smep_err=0x0 smep_cr2=0x0 smep_ok=1 hardened=1
ok 43 - smep/smap: bat va ca am
# KT-432b — TAP 44: ELF probe CPL3 (một ELF người dùng + ba syscall); dòng bằng chứng như ảnh in.
# umode: elf load src=image entry=0x70400000 bytes=8528 base=0x70400000 end=0x70402000 segs=2 pages=2 stack=0x705ff000+4096 cr3=0x214000 frames=55/80 neg_magic=2 neg_machine=20 neg_empty=1 ok=1
# umode: exec iretq entry=0x70400000 sp=0x70600000 cs=0x23 ss=0x1b rflags=0x202 cr3=0x214000 tcb=25
# umode: exec exit code=0 nr=14
# umode: exec entry=0x70400000 bytes=8528 segs=2 clock=26011000 ok=1
# umode: exec probe cr3=0x214000 pages=2 stack_top=0x70600000 stack=0x705ff000+4096 syscalls=5 puts=2 clock1=25811000 clock2=26011000 exit=0 exit_seen=1 bad_entry=0 user_cs=1 tcb=25 state=Inactive neg_magic=2 neg_machine=20 neg_empty=1
ok 44 - umode: elf exec (DebugPutStr+Clock+Exit)
# KT-452 — TAP 45: ramdisk hai chương trình + lệnh `run <tên>` (quay lại chuỗi kiểm sau `Exit`).
# umode: ramdisk load name=hi entry=0x70800000 bytes=8520 base=0x70800000 end=0x70802000 segs=2 elf_pages=2 stack_pages=1 stack_top=0x70810000 stack=0x7080f000+4096 frames_before=55 frames_added=4 frames_used=59 frames_total=80 frames_left=21 ok=1
# umode: ramdisk table entries=2 names=hello,hi hello_bytes=8528 hi_bytes=8520 hello_pages=3 hi_pages=3 frames_used=59 frames_total=80 frames_left=21 ranges_max=8 ok=1
shellpath> run hello
# umode: ramdisk cmd=run name=hello entry=0x70400000 bytes=8528 pages=3 stack_top=0x70600000 frames_left=21 ok=1
# umode: ramdisk exec name=hello entry=0x70400000 sp=0x70600000 cs=0x23 ss=0x1b rflags=0x202 cr3=0x216000 tcb=25
# elfprobe: EL0 up
# elfprobe: clock ok
# umode: ramdisk exit name=hello code=0 nr=14
# umode: ramdisk run name=hello bytes=8528 pages=3 entry=0x70400000 exit=0 puts=2 clock1=45552000 clock2=45609000 tcb=25 state=Inactive frames_left=21 ok=1
shellpath> run nosuch
# umode: ramdisk run name=nosuch ok=0 err=NoSuchProgram
shellpath> run hi
# umode: ramdisk cmd=run name=hi entry=0x70800000 bytes=8520 pages=3 stack_top=0x70810000 frames_left=21 ok=1
# umode: ramdisk exec name=hi entry=0x70800000 sp=0x70810000 cs=0x23 ss=0x1b rflags=0x202 cr3=0x216000 tcb=25
# hi: EL0 up
# hi: clock ok
# umode: ramdisk exit name=hi code=0 nr=14
# umode: ramdisk run name=hi bytes=8520 pages=3 entry=0x70800000 exit=0 puts=2 clock1=51449000 clock2=51474000 tcb=25 state=Inactive frames_left=21 ok=1
# umode: ramdisk summary runs=2 neg=1 table=1 chain=1 frames_left=21
ok 45 - umode: ramdisk run
# KT-459 — TAP 46: TCB/CSpace riêng cho `run <tên>` + shell CPL3 sống lại (không nạp lại trang).
# run2b: setup tasks=2 run_tcb=63 core_tcb=25 distinct=1 cs_slots=8 tcb=5 sc=5 frames_before=59 frames_after=61 frames_added=2 frames_total=80 cr3=0x1a2000 map_calls=0 ok=1
# run2b: neg tcb arena=256 need=512 err=NotEnoughMemory code=9 named=1 panic=0
# sched: pick task=run tcb=63 state=Pending frames_left=19
# sched: pick task=shell tcb=25 state=Pending frames_left=19
# run2b: shell enter tcb=25 entry=0x700000d0 stack_top=0x70010000 ring_pa=0x1f0000 script=32B enters=1 pages_reloaded=0 cr3=0x1ed000 ok=1
# shell: resume after run ok=1 exit=0 puts=6 bytes=210 hash=0x0123456789abcdef prompt=1 exit_line=1 state=Inactive enters=1 tcb=25 shell_pages_reused=5 pages_reloaded=0 frames_used=61 run_tcb=63 core_tcb=25
# sched: done tasks=2 run=Done shell=Done chain=1 tap45=1 tap46_ready=1 distinct=1 enters=1 pages_reloaded=0 ok=1
# run2b: done tasks=2 run_tcb=63 core_tcb=25 distinct=1 shell_tcb=25 enters=1 pages_reloaded=0 frames_used=61 frames_total=80 ok=1
ok 46 - umode: run2b tcb + shell resume
ok 47 - umode: ipc2c 2 procs cr3 + call/recv/reply
# viFastOs x86_64: boot ok
# viFastOs x86_64: halt
EOF
    local wb=0123456789abcdef wt=135168

    # Ca dương: log đúng khuôn **phải** XANH (nếu không, bộ đọc từ chối cả log tốt).
    cases=$((cases + 1))
    if check_boot_log "$good" "$wb" "$wt" >"$tmp/p.out" 2>&1; then
        echo "ok $cases - ca dương: log đúng khuôn ⇒ XANH"
    else
        echo "not ok $cases - ca dương: log đúng khuôn mà bộ đọc ĐỎ ($(head -1 "$tmp/p.out"))"
        fails=$((fails + 1))
    fi

    # **KT-418d** — biến thể `-cpu max`: đúng 8 dòng `# exc: vec=` (6 cố định + 2 ca âm SMEP/SMAP)
    # và hai dòng `# smep/smap:` đo thật. Ca dương mới: log `-cpu max` đúng khuôn phải XANH;
    # nếu không, soak `-cpu max` sẽ ĐỎ oan (đúng lỗi đã chặn `soak-x86_64-max`).
    maxgood="$tmp/good-max.log"
    awk '{print}
         /^# smep\/smap: va=/ {
             print "# exc: vec=14 err=0x1 rip=0x100410 cs=0x8 rflags=0x10002"
             print "# exc: cr2=0x1000000000"
             print "# exc: vec=14 err=0x11 rip=0x1000000000 cs=0x8 rflags=0x10002"
             print "# exc: cr2=0x1000000000"
         }' "$good" \
        | sed -e 's/^# smep\/smap: cpuid_smep=0 cpuid_smap=0 smep=0 smap=0 cr4=0x0000000000000020 hardened=1$/# smep\/smap: cpuid_smep=1 cpuid_smap=1 smep=1 smap=1 cr4=0x0000000000300020 hardened=1/' \
            -e 's/^# smep\/smap: va=0x1000000000 cpuid_smep=0 cpuid_smap=0 smep=0 smap=0 smap_deferred=0 cr4=0x0000000000000020 smap_err=0x0 smap_cr2=0x0 smap_ok=1 smep_err=0x0 smep_cr2=0x0 smep_ok=1 hardened=1$/# smep\/smap: va=0x1000000000 cpuid_smep=1 cpuid_smap=1 smep=1 smap=1 smap_deferred=0 cr4=0x0000000000300020 smap_err=0x1 smap_cr2=0x1000000000 smap_ok=1 smep_err=0x11 smep_cr2=0x1000000000 smep_ok=1 hardened=1/' \
        >"$maxgood"
    cases=$((cases + 1))
    if check_boot_log "$maxgood" "$wb" "$wt" >"$tmp/pm.out" 2>&1; then
        echo "ok $cases - ca dương (-cpu max: 8 dòng '# exc: vec=' + 2 ca âm SMEP/SMAP của sec_probe) ⇒ XANH"
    else
        echo "not ok $cases - ca dương (-cpu max: 8 dòng '# exc: vec=') mà bộ đọc ĐỎ ($(head -1 "$tmp/pm.out"))"
        fails=$((fails + 1))
    fi

    # Mỗi ca âm: biến đổi log tốt rồi đòi bộ đọc **ĐỎ**.
    #
    # **KT-464 (D2-320 mục 4)** — **drain song song**. Vì sao: mỗi ca âm gọi `check_boot_log` =
    # gần 200 lệnh `grep`/`sed` (47 dòng `ok`, mọi bất biến, mọi dòng `# exc:`…); 78 ca × ~200
    # tiến trình ⇒ đo được **90 s** wall nhưng chỉ ~28 s CPU, phần lớn là **fork/exec** trên 1
    # nhân. Cả 78 ca là **độc lập** (mỗi ca một bản sao log riêng, `check_boot_log` chỉ đọc) nên
    # chạy song song `V2_SOAK_SELFTEST_JOBS` (mặc định 8) là **cùng 78 ca, cùng bất biến, cùng
    # thông điệp**, chỉ đổi thứ tự thực thi. Kết quả in **theo đúng số ca** như cũ.
    NEG_DIR="$tmp/neg"
    NEG_LIST="$NEG_DIR/list"
    mkdir -p "$NEG_DIR" || die "không tạo được $NEG_DIR"
    : >"$NEG_LIST"
    neg() { # $1 = tên ca, $2 = tệp log đã biến đổi — **đăng ký** ca, chạy sau (drain_neg)
        local i
        i=$((cases + 1))
        cases=$i
        # Chép log ngay: cùng một `$tmp/xx.log` có thể bị ca sau **ghi đè** (vòng `for mut`), nên
        # ca đã đăng ký phải có **bản riêng** — nếu không, thứ tự chạy song song sẽ đổi nghĩa ca.
        cp "$2" "$NEG_DIR/$i.log" 2>/dev/null || : >"$NEG_DIR/$i.log"
        printf '%s\n' "$1" >"$NEG_DIR/$i.name"
        printf '%s\n' "$i" >>"$NEG_LIST"
    }
    # `drain_neg` — chạy các ca đã đăng ký song song, in kết quả **theo số ca** (không theo thứ tự
    # hoàn thành). Mỗi tiến trình con là `bash soak-x86_64.sh --selftest-one <log> …` ⇒ **cùng**
    # `check_boot_log` của tệp này (không có bộ đọc thứ hai để lệch).
    drain_neg() {
        local jobs="${V2_SOAK_SELFTEST_JOBS:-8}" i rc name
        [ -s "$NEG_LIST" ] || return 0
        cat >"$NEG_DIR/run.sh" <<'SH'
#!/bin/sh
# $1 = thư mục ca, $2 = self (script), $3 = số ca, $4 = want_build, $5 = want_text
# (xargs nối ba trường `<số ca> <wb> <wt>` vào **sau** hai tham số cố định này.)
d="$1"
self="$2"
i="$3"
rc=0
bash "$self" --selftest-one "$d/$i.log" "$4" "$5" >"$d/$i.out" 2>&1 || rc=$?
printf '%s\n' "$rc" >"$d/$i.rc"
SH
        SOAK_SELF="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)/soak-x86_64.sh"
        while IFS= read -r i; do
            printf '%s\t%s\t%s\n' "$i" "$wb" "$wt"
        done <"$NEG_LIST" |
            xargs -P "$jobs" -n 3 sh "$NEG_DIR/run.sh" "$NEG_DIR" "$SOAK_SELF" 2>/dev/null ||
            echo "# soak-x86_64 --selftest: cảnh báo — xargs trả mã khác 0 (kiểm từng .rc bên dưới)" >&2
        for i in $(LC_ALL=C sort -n "$NEG_LIST"); do
            name="$(cat "$NEG_DIR/$i.name" 2>/dev/null || echo '?')"
            rc="$(cat "$NEG_DIR/$i.rc" 2>/dev/null || echo 99)"
            case "$rc" in '' | *[!0-9]*) rc=99 ;; esac
            if [ "$rc" -eq 0 ]; then
                echo "not ok $i - ca âm ($name): bộ đọc vẫn XANH"
                fails=$((fails + 1))
            elif [ "$rc" -eq 99 ]; then
                echo "not ok $i - ca âm ($name): KHÔNG chạy được (thiếu .rc — tiến trình con chết)"
                fails=$((fails + 1))
            else
                echo "ok $i - ca âm ($name) ⇒ ĐỎ ($(head -1 "$NEG_DIR/$i.out" 2>/dev/null))"
            fi
        done
    }

    grep -v -x -F 'TAP version 13' "$good" >"$tmp/a.log" || true
    neg "thiếu 'TAP version 13'" "$tmp/a.log"

    sed "s/^1\.\.$TAP_TESTS\$/1..$((TAP_TESTS - 1))/" "$good" >"$tmp/b.log" || true
    neg "plan sai (1..$((TAP_TESTS - 1)))" "$tmp/b.log"

    grep -v '^ok 7 - ' "$good" >"$tmp/c.log" || true
    neg "thiếu 'ok 7'" "$tmp/c.log"

    sed 's/^ok 9 - /not ok 9 - /' "$good" >"$tmp/d.log" || true
    neg "có 'not ok'" "$tmp/d.log"

    grep -v -F "$MARKER" "$good" >"$tmp/e.log" || true
    neg "thiếu marker" "$tmp/e.log"

    awk '{print} /^# viFastOs x86_64: boot ok$/{print}' "$good" >"$tmp/f.log" || true
    neg "marker in hai lần" "$tmp/f.log"

    sed 's/^# viFastOs x86_64: boot ok$/# viFastOs x86_64: boot ok\nPANIC: giả lập/' \
        "$good" >"$tmp/g.log" || true
    neg "có PANIC" "$tmp/g.log"

    grep -v -F '# conf image: ' "$good" >"$tmp/h.log" || true
    neg "thiếu '# conf image:'" "$tmp/h.log"

    sed 's/^# conf image: build=[0-9a-f]*/# conf image: build=ffffffffffffffff/' \
        "$good" >"$tmp/i.log" || true
    neg "build lệch ELF" "$tmp/i.log"

    sed 's/ text=135168$/ text=99999/' "$good" >"$tmp/j.log" || true
    neg "text lệch ELF" "$tmp/j.log"

    grep -v '^# exc: ' "$good" >"$tmp/k.log" || true
    neg "thiếu dòng '# exc:'" "$tmp/k.log"

    # --- **KT-418d** — ba ca âm canh **đúng** nhánh `-cpu max` vừa mở (không được thành cửa sau).
    sed '/^# exc: vec=14 err=0x11 /d' "$maxgood" >"$tmp/x1.log" || true
    neg "-cpu max: thiếu '# exc: vec=14 err=0x11' (ca âm SMEP)" "$tmp/x1.log"

    sed '/^# smep\/smap: va=/s/smap_err=0x1 smap_cr2=0x1000000000/smap_err=0x0 smap_cr2=0x0/' \
        "$maxgood" >"$tmp/x2.log" || true
    neg "-cpu max: smap_err=0x0 ⇒ 2 dòng '# exc:' thêm là dư (cần 6)" "$tmp/x2.log"

    awk '{print} /^# exc: vec=14 err=0x11 /{print "# exc: vec=14 err=0x11 rip=0x1000000001 cs=0x8 rflags=0x10002"}' \
        "$maxgood" >"$tmp/x3.log" || true
    neg "-cpu max: dòng '# exc:' thứ 9 (dư) ⇒ ĐỎ" "$tmp/x3.log"

    sed 's/^# exc: vec=3 /# exc: vec=4 /' "$good" >"$tmp/l.log" || true
    neg "sai vector (#BP in thành vec=4)" "$tmp/l.log"

    grep -v -F '# exc: cr2=' "$good" >"$tmp/m.log" || true
    neg "thiếu '# exc: cr2='" "$tmp/m.log"

    grep -v '^# apic: ' "$good" >"$tmp/n.log" || true
    neg "thiếu dòng '# apic:'" "$tmp/n.log"

    grep -v '^# timer: ' "$good" >"$tmp/o.log" || true
    neg "thiếu dòng '# timer:'" "$tmp/o.log"

    sed 's/^# timer: hz=84 ticks=3 /# timer: hz=84 ticks=0 /' "$good" >"$tmp/p2.log" || true
    neg "timer ticks=0" "$tmp/p2.log"

    grep -v -F '# pci: ecam ' "$good" >"$tmp/q.log" || true
    neg "thiếu dòng '# pci: ecam '" "$tmp/q.log"

    # **KT-421c** — hai ca mạng của **KT-274** **chuyển hoá** thành ca không-mạng (xoá driver
    # `virtio-net` khỏi kernel ⇒ ảnh không còn dòng `# net:`; vẫn giữ **đủ số ca**, D2-269/§4.3):
    #   • "thiếu `# net: mac`" (mất bằng chứng nhận dạng thiết bị) ⇒ `# blk: device` mất
    #     `bar_distinct=1` (không còn chứng minh BAR blk **khác** BAR thiết bị khác);
    #   • "thiếu `# net: arp`" (mất dòng bằng chứng của một bước) ⇒ thiếu dòng
    #     `# timer: watchdog` (không còn chứng minh watchdog LAPIC phát ngắt thật — nợ N-3).
    grep -v '^# timer: watchdog ' "$good" >"$tmp/s.log" || true
    neg "thiếu dòng '# timer: watchdog ' (watchdog LAPIC không phát ngắt — nợ N-3)" "$tmp/s.log"

    grep -v -F '# umode: ring3 ran ' "$good" >"$tmp/t.log" || true
    neg "thiếu dòng '# umode: ring3 ran …' (ảnh không xuống ring 3)" "$tmp/t.log"

    sed 's/^# umode: ring3 ran nr=12 ret=14$/# umode: ring3 ran nr=13 ret=14/' \
        "$good" >"$tmp/u.log" || true
    neg "nr sai (13 thay vì 12)" "$tmp/u.log"

    grep -v -F '# wx: ' "$good" >"$tmp/v.log" || true
    neg "thiếu dòng '# wx: ' (không có bằng chứng W^X)" "$tmp/v.log"

    sed 's/ err=0x3 cr2=0x[0-9a-f]* unchanged=1$/ err=0x3 cr2=0x0 unchanged=0/' \
        "$good" >"$tmp/w.log" || true
    neg "unchanged=0 (ghi vào .text ĐỔI được nội dung)" "$tmp/w.log"

    grep -v -F '# smp: tss bases=' "$good" >"$tmp/x.log" || true
    neg "thiếu dòng '# smp: tss bases='" "$tmp/x.log"

    grep -v -F '# smp: ipi recv=' "$good" >"$tmp/y.log" || true
    neg "thiếu dòng '# smp: ipi recv='" "$tmp/y.log"

    sed 's/^# smp: online mask=0xf alive=0xf /# smp: online mask=0x7 alive=0x7 /' \
        "$good" >"$tmp/z.log" || true
    neg "chỉ 3 hart alive (mask=0x7)" "$tmp/z.log"

    grep -v -E '^# sched: tcb=t[0-9]+ hart=0 prio=3 state=Running n=1$' "$good" >"$tmp/aa.log" || true
    neg "thiếu dòng dispatch đầu (prio=3)" "$tmp/aa.log"

    grep -v -E '^# sched: ticks=' "$good" >"$tmp/ab.log" || true
    neg "thiếu dòng tổng kết '# sched: ticks='" "$tmp/ab.log"

    grep -v -F '# sched: progress ' "$good" >"$tmp/ac.log" || true
    neg "thiếu '# sched: progress'" "$tmp/ac.log"

    grep -v -F '# sched: wake ' "$good" >"$tmp/af.log" || true
    neg "thiếu '# sched: wake …' (TCB không thức lại)" "$tmp/af.log"

    sed 's/^\(# sched: block .*\)state=BlockedOnNotification$/\1state=Ready/' \
        "$good" >"$tmp/ag.log" || true
    neg "TCB chưa chặn (state=Ready)" "$tmp/ag.log"

    sed 's/^# core smp: harts=4 picks=\[[0-9]*, [0-9]*, [0-9]*, [0-9]*\]/# core smp: harts=4 picks=[1, 0, 0, 0]/' \
        "$good" >"$tmp/ah.log" || true
    neg "chỉ BSP dispatch (picks=[1, 0, 0, 0])" "$tmp/ah.log"

    sed 's/^# core smp: harts=4 picks=\[[0-9]*, [0-9]*, [0-9]*, [0-9]*\]/# core smp: harts=4 picks=[1, 1, 1, 0]/' \
        "$good" >"$tmp/ak.log" || true
    neg "chỉ 3 hart dispatch (picks=[1, 1, 1, 0])" "$tmp/ak.log"

    sed 's/^# core smp: harts=4 picks=\[[0-9]*, [0-9]*, [0-9]*, [0-9]*\]/# core smp: harts=4 picks=[3, 3, 0, 0]/' \
        "$good" >"$tmp/ai.log" || true
    neg "chỉ 2 hart dispatch (picks=[3, 3, 0, 0])" "$tmp/ai.log"

    # **KT-313** — `diff=0`: hart phụ **có** chọn nhưng **chưa bao giờ** chọn tác vụ **khác** tác
    # vụ BSP đang chạy. Ca âm của **bất biến mới** thay `first[0] != first[i]`; nếu bộ đọc vẫn
    # XANH thì bản sửa KT-313 đã **bỏ mất** phép kiểm thay vì thay nó.
    sed 's/^\(# core smp: .*\) distinct=[0-9][0-9]* / distinct=1 /' \
        "$good" >"$tmp/aj.log" || true
    neg "chỉ một TCB chạy (distinct=1)" "$tmp/aj.log"

    # **KT-313** — `double=1`: có double-pick (hai hart cùng một tác vụ). Phải ĐỎ **dù** `diff`
    # khác 0 — chứng minh điều kiện `double == 0` vẫn còn răng sau khi thay điều kiện.
    sed 's/^\(# core smp: .*\) double=0 /\1 double=1 /' \
        "$good" >"$tmp/al.log" || true
    neg "có double-pick (double=1)" "$tmp/al.log"

    sed 's/ lma=1$/ lma=0/' "$good" >"$tmp/ad.log" || true
    neg "lma=0 (long mode chưa bật)" "$tmp/ad.log"

    grep -v -F "$HALT_LINE" "$good" >"$tmp/ae.log" || true
    neg "thiếu dòng halt" "$tmp/ae.log"

    # **KT-316** — dòng `# com: lock` bị **xen ký tự** (không khoá): ghép với dòng khác ⇒ mẫu
    # `^# com: lock ok=1 contended=<n>$` không còn khớp ⇒ ĐỎ.
    sed 's/^\(# sched: progress picks=8 distinct=4 delta=8\)$/\1# sched: ticks=10 tcbs=3/' \
        "$good" >"$tmp/ak.log" || true
    neg "dòng '# sched: progress' bị xen ký tự (không khoá)" "$tmp/ak.log"

    # **KT-318** — **bỏ priority**: `first=b` → `first=a` — đúng log của ảnh `--features no-prio`
    # (chọn FIFO, đầu hàng đợi là `a`) ⇒ ĐỎ. Nếu bộ đọc vẫn XANH thì "priority tĩnh" chỉ là bảng in.
    sed 's/^\(# sched: prio first=\)t[0-9]*/\1t0/' "$good" >"$tmp/am.log" || true
    neg "priority sai (first=t0)" "$tmp/am.log"

    # **KT-318** — **`sleep(0)` không thức**: `wakes=4` → `wakes=3` + `u` chỉ 1 lượt + pha chạm
    # trần cứng — đúng log của ảnh `--features no-wake` ⇒ ĐỎ.
    sed 's/^# sched: sleep .*$/# sched: sleep wakes=3 viol=0 ticks=8/' \
        "$good" >"$tmp/an.log" || true
    neg "sai số TCB thức (wakes=3)" "$tmp/an.log"

    # **KT-318** — pha bị **trần cứng** cắt: `ticks=8 hard=0` → `ticks=48 hard=1` (bằng chứng
    # **chưa** đủ nhưng pha đã hết) ⇒ ĐỎ.
    sed 's/^\(# sched: prio .*\)ticks=8 /\1ticks=48 /' \
        "$good" >"$tmp/ao.log" || true
    neg "ticks sai (48 thay vì 8)" "$tmp/ao.log"

    # **KT-421c** — ba ca mạng của **KT-326**/**KT-328** **chuyển hoá** thành ca không-mạng, giữ
    # đủ số ca và cùng lớp bất biến:
    #   • "thiếu `# net: dhcp`" (mất bằng chứng một bước, không thể xanh nhờ TAP) ⇒ thiếu dòng
    #     `# shell: ps n=3` (kernel không còn trả lời `ps` từ `TcbState` — mất bằng chứng một bước);
    #   • "thiếu `# net: icmp`" (ca tự khẳng định đã phá) ⇒ thiếu dòng `# sched: hart=0 picked=`
    #     (bộ đọc đòi đúng 1 dòng; ca giữ nguyên khuôn `grep -c` trước/sau);
    #   • "thiếu `# net: dns`" (ca tự khẳng định đã phá) ⇒ thiếu dòng `# core smp: init`
    #     (không còn bằng chứng bốn hart dựng `Machine`; ca giữ nguyên khuôn `grep -c` trước/sau).
    grep -v -F '# shell: ps n=3' "$good" >"$tmp/ap.log" || true
    neg "thiếu dòng '# shell: ps n=3' (kernel không trả lời ps từ TcbState)" "$tmp/ap.log"

    picked_before="$(grep -c -F '# sched: hart=0 picked=' "$good" || true)"
    grep -v -F '# sched: hart=0 picked=' "$good" >"$tmp/aq.log" || true
    picked_after="$(grep -c -F '# sched: hart=0 picked=' "$tmp/aq.log" || true)"
    if [ "${picked_before:-0}" -lt 1 ] || [ "${picked_after:-0}" -ne 0 ]; then
        cases=$((cases + 1))
        fails=$((fails + 1))
        echo "not ok $cases - ca âm (KT-421c): KHÔNG đột biến được dòng '# sched: hart=0 picked=' (trước=${picked_before:-0} sau=${picked_after:-0})"
    else
        neg "thiếu dòng '# sched: hart=0 picked='" "$tmp/aq.log"
    fi

    coresmp_before="$(grep -c -F '# core smp: init ' "$good" || true)"
    grep -v -F '# core smp: init ' "$good" >"$tmp/ar.log" || true
    coresmp_after="$(grep -c -F '# core smp: init ' "$tmp/ar.log" || true)"
    if [ "${coresmp_before:-0}" -lt 1 ] || [ "${coresmp_after:-0}" -ne 0 ]; then
        cases=$((cases + 1))
        fails=$((fails + 1))
        echo "not ok $cases - ca âm (KT-421c): KHÔNG đột biến được dòng '# core smp: init ' (trước=${coresmp_before:-0} sau=${coresmp_after:-0})"
    else
        neg "thiếu dòng '# core smp: init ' (không có bằng chứng bốn hart dựng Machine)" "$tmp/ar.log"
    fi

    # **KT-336a** — mất dòng `# lock: irq` (ngắt không được đo): phải ĐỎ. Ca âm **tự khẳng
    # định đã phá** (`grep -c` trước/sau) theo luật 2 của `k6-test-invariants.md`.
    lockirq_before="$(grep -c -F '# lock: irq ' "$good" || true)"
    grep -v -F '# lock: irq ' "$good" >"$tmp/as.log" || true
    lockirq_after="$(grep -c -F '# lock: irq ' "$tmp/as.log" || true)"
    if [ "${lockirq_before:-0}" -lt 1 ] || [ "${lockirq_after:-0}" -ne 0 ]; then
        cases=$((cases + 1))
        fails=$((fails + 1))
        echo "not ok $cases - ca âm (KT-336a): KHÔNG đột biến được dòng '# lock: irq' (trước=${lockirq_before:-0} sau=${lockirq_after:-0})"
    else
        neg "thiếu dòng '# lock: irq '" "$tmp/as.log"
    fi

    # **KT-336a** — ngắt **không** bị hoãn (`deferred=1` → `deferred=0`) — đúng ca đột biến
    # `mut-no-irq` (bỏ `cli`). Phải ĐỎ, nếu không thì phép đo ngắt chỉ là chữ in.
    sed 's/^\(# lock: irq \)deferred=1 /\1deferred=0 /' "$good" >"$tmp/at.log" || true
    if [ "$(grep -cE '^# lock: irq deferred=0 ' "$tmp/at.log" || true)" -ne 1 ]; then
        cases=$((cases + 1))
        fails=$((fails + 1))
        echo "not ok $cases - ca âm (KT-336a): KHÔNG đột biến được 'deferred=1' → 'deferred=0'"
    else
        neg "ngắt không bị hoãn (deferred=0)" "$tmp/at.log"
    fi

    # **KT-340d** — ba ca âm của bộ đọc mới: mất dòng `# tlb:` (không có phép đo shootdown),
    # `remap_obs` **quay về dữ liệu cũ** (đúng khuôn đột biến `mut-no-shootdown` /
    # `mut-no-ipi-invlpg`), và `own_wait=timeout` (đúng khuôn đột biến `mut-no-wait-drain`, lỗi v1
    # N5). Mỗi ca **phải ĐỎ** — nếu không thì TAP 32 chỉ là chữ in.
    grep -v '^# tlb: shootdown ' "$good" >"$tmp/au.log" || true
    neg "thiếu dòng '# tlb: shootdown '" "$tmp/au.log"

    sed 's/remap_obs=0xb2b2444455556666/remap_obs=0xa1a1111122223333/' "$good" >"$tmp/av.log" || true
    if [ "$(grep -c 'remap_obs=0xa1a1111122223333' "$tmp/av.log" || true)" -ne 1 ]; then
        cases=$((cases + 1))
        fails=$((fails + 1))
        echo "not ok $cases - ca âm (KT-340d): KHÔNG đột biến được 'remap_obs' về dữ liệu cũ"
    else
        neg "hart nhận vẫn thấy dữ liệu cũ (remap_obs)" "$tmp/av.log"
    fi

    sed 's/own_wait=acked/own_wait=timeout/' "$good" >"$tmp/aw.log" || true
    if [ "$(grep -c 'own_wait=timeout' "$tmp/aw.log" || true)" -ne 1 ]; then
        cases=$((cases + 1))
        fails=$((fails + 1))
        echo "not ok $cases - ca âm (KT-340d): KHÔNG đột biến được 'own_wait='"
    else
        neg "BSP không phục vụ TlbFlush khi chờ ACK (N5)" "$tmp/aw.log"
    fi

    grep -v '^# ipi: mailbox ' "$good" >"$tmp/ax.log" || true
    neg "thiếu dòng '# ipi: mailbox '" "$tmp/ax.log"

    # **KT-341** — bỏ bằng chứng shell (prompt/help/echo/exit) ⇒ soak **ĐỎ**: TAP 39/40 không thể
    # xanh nếu kernel không có dòng tổng hợp; đây là ca âm của phép đo mới.
    grep -v -E '^# shell: (exit code=0 state=0 puts=|load |enter )' "$good" >"$tmp/ay.log" || true
    neg "thiếu bằng chứng shell (prompt/help/echo/exit)" "$tmp/ay.log"

    # **KT-348a (D2-257)** — ca âm cho **bất biến thứ tự** hai cửa sổ ngắt: đột biến từng trường
    # của dòng `# timer: lapic-window …` ⇒ soak **ĐỎ**. Đây là ca phá của chính phép kiểm vừa thêm
    # (OD-K6-5 luật 1: bộ đếm "0 lỗi" chỉ có nghĩa khi có ca làm nó khác 0).
    for mut in "lvt_masked=1:lvt_masked=0" "masked_before_unmask=1:masked_before_unmask=0" \
        "dest_bsp=1:dest_bsp=0"; do
        from="${mut%%:*}"
        to="${mut#*:}"
        sed "s/ $from/ $to/" "$good" >"$tmp/az.log" || true
        if grep -q " $to" "$tmp/az.log"; then
            neg "lapic-window: $to (đột biến '$(printf '%s' "$from" | cut -d= -f1)' — D2-257)" "$tmp/az.log"
        else
            cases=$((cases + 1))
            fails=$((fails + 1))
            echo "not ok $cases - ca âm (KT-348a): KHÔNG đột biến được '$from'"
        fi
    done
    grep -v '^# timer: lapic-window ' "$good" >"$tmp/ba.log" || true
    neg "thiếu dòng '# timer: lapic-window ' (D2-257)" "$tmp/ba.log"

    # **KT-408e** (D2-263) — ba ca âm cho TAP 43..45 + SMEP/SMAP (`KT-413`/`KT-418`). Chỉ đếm số
    # dòng `ok` là **không đủ**: ảnh in lặp ca cũ vẫn đủ 47 dòng. Mất bằng chứng SMEP/SMAP, hoặc
    # `hardened=0` ("CPU có mà chưa bật"), hoặc sai nhãn TAP 44 ⇒ soak phải ĐỎ.
    grep -v -F '# smep/smap: ' "$good" >"$tmp/bb.log" || true
    neg "thiếu dòng '# smep/smap: ' (không có bằng chứng SMEP/SMAP)" "$tmp/bb.log"

    sed 's/hardened=1$/hardened=0/' "$good" >"$tmp/bc.log" || true
    neg "hardened=0 (CPU có SMEP/SMAP mà chưa bật)" "$tmp/bc.log"

    sed 's/^ok 42 - core smp sleep migrate$/ok 44 - core smp nhan-khac/' \
        "$good" >"$tmp/bd.log" || true
    neg "TAP 44 sai nhãn (không phải 'core smp sleep migrate')" "$tmp/bd.log"

    # **KT-452** (`D2-314`, mốc 2a) — hai ca âm của pha **ramdisk**: (i) mất ca âm **có tên**
    # (`err=NoSuchProgram`) — bộ đọc không còn chứng minh "tên lạ bị từ chối có mã, không PANIC";
    # (ii) TAP 45 sai nhãn — số `ok` vẫn đủ 46 nhưng **nội dung** ca không còn là hợp đồng. Cả hai
    # phải ĐỎ. **KT-459** thêm nhánh (iii): TAP 46 sai nhãn — mốc 2b vắng mặt mà số `ok` vẫn đủ.
    grep -v -F '# umode: ramdisk run name=nosuch ok=0 err=NoSuchProgram' "$good" >"$tmp/be.log" || true
    neg "thiếu ca âm có tên của ramdisk ('err=NoSuchProgram')" "$tmp/be.log"

    sed 's/^ok 45 - umode: ramdisk run$/ok 45 - umode: ramdisk nhan-khac/' "$good" >"$tmp/bf.log" || true
    neg "TAP 45 sai nhãn (không phải 'umode: ramdisk run')" "$tmp/bf.log"

    sed 's/^ok 46 - umode: run2b tcb + shell resume$/ok 46 - umode: run2b nhan-khac/' \
        "$good" >"$tmp/bg.log" || true
    neg "TAP 46 sai nhãn (không phải 'umode: run2b tcb + shell resume')" "$tmp/bg.log"

    sed 's/^ok 47 - umode: ipc2c 2 procs cr3 + call\/recv\/reply$/ok 47 - umode: ipc2c nhan-khac/' \
        "$good" >"$tmp/bh.log" || true
    neg "TAP 47 sai nhãn (không phải 'umode: ipc2c 2 procs cr3 + call/recv/reply')" "$tmp/bh.log"

    # mốc **trước** drain: đã đo xong phần biến đổi log (tuần tự).
    _t_mut="$(( $(_selftest_now_ms) - _t_mut ))"
    # **KT-464** — chạy **hết** các ca âm đã đăng ký (song song) **trước** khi in ca dương bên
    # dưới, để thứ tự dòng `ok/not ok` vẫn tăng đúng như bản tuần tự.
    drain_neg
    _t_drain="$(( $(_selftest_now_ms) - _t0 - _t_mut ))"

    # **KT-413c** — ca **dương** hồi quy cho schema nhiều hart **mới**: đổi `picks`/`first` (vẫn
    # đúng schema + bất biến `double=0`, mọi hart ≥ 1, `distinct >= 2`) **phải XANH**. Nếu ĐỎ thì
    # bộ đọc đang bám **giá trị cụ thể** thay vì bất biến — đúng lớp lỗi KT-313 đã sửa. Đếm riêng
    # (`pos`) để không trộn với số ca âm.
    cases=$((cases + 1))
    pos=$((pos + 1))
    sed 's/^# core smp: harts=4 picks=\[[0-9]*, [0-9]*, [0-9]*, [0-9]*\] first=\[[t0-9?, ]*\]/# core smp: harts=4 picks=[2, 4, 1, 1] first=[t4, t4, t1, t3]/' \
        "$good" >"$tmp/pos.log" || true
    if check_boot_log "$tmp/pos.log" "$wb" "$wt" >"$tmp/pos.out" 2>&1; then
        echo "ok $cases - ca dương (KT-413c): picks=[2, 4, 1, 1] first=[t4, t4, t1, t3] ⇒ XANH"
    else
        echo "not ok $cases - ca dương (KT-413c): schema nhiều hart hợp lệ mà bộ đọc ĐỎ ($(head -1 "$tmp/pos.out"))"
        fails=$((fails + 1))
    fi

    # ---------------------------------------------------------------- KT-408e — SSOT soak==run==kbin
    # (D2-263) Khẳng định `soak.TAP_TESTS == run.EXPECT_TESTS == kbin.TAP_TESTS` cho **cả**
    # aarch64 lẫn x86_64 trên **mã thật** (`lib/tap-parity.sh`), kèm 11 ca (1 dương + 10 âm) trên
    # bản sao tạm: lệch ±1 ở từng nguồn, thiếu tệp, parse hỏng, khai báo trùng, mất call-site.
    # Chạy mọi T2 (0 bước cổng mới) ⇒ lệch TAP bị bắt trong ~0,3 s thay vì đốt 600 boot như Peak 2.
    tp_from=$((cases + 1))
    tap_parity_cases "$tp_from"
    cases=$((cases + TAP_PARITY_CASES))
    fails=$((fails + TAP_PARITY_FAILS))

    rm -rf "$tmp" 2>/dev/null || true
    echo "# soak-x86_64 --selftest: $((cases - fails))/$cases ca đúng như phải"
    # **KT-464** — tự báo thời gian từng chặng (đơn vị 0,1 ms khi có `%N`): đủ để biết chặng nào
    # còn đắt mà không cần profiler riêng (bài học: 90 s cũ nằm ở **fork/exec** của ca âm).
    echo "# soak-x86_64 --selftest: thời gian — biến đổi log ${_t_mut} ms, ca âm (drain song song) ${_t_drain} ms, tổng $(( $(_selftest_now_ms) - _t0 )) ms"
    [ "$fails" -eq 0 ] || return 1
    echo "# soak-x86_64 --selftest: PASS"
    return 0
}

# ------------------------------------------------------------------ đối số
if [ "${1:-}" = "--help" ] || [ "${1:-}" = "-h" ]; then
    usage
    exit 0
fi
# **KT-464 (D2-320 mục 4)** — chế độ **con** của `--selftest` (drain song song): chạy **đúng một**
# ca âm trên log đã chuẩn bị sẵn. Không QEMU/không build; gọi **cùng** `check_boot_log` của tệp
# này ⇒ không có bộ đọc thứ hai. Exit 0 = XANH (ca âm hỏng); khác 0 = ĐỎ (đúng như ca âm đòi).
if [ "${1:-}" = "--selftest-one" ]; then
    [ $# -ge 4 ] || {
        echo "soak-x86_64.sh --selftest-one: cần <log> <want_build> <want_text>" >&2
        exit 2
    }
    check_boot_log "$2" "$3" "$4"
    exit $?
fi
if [ "${1:-}" = "--selftest" ]; then
    SELFTEST=1
    shift
fi
if [ "${1:-}" = "--smoke" ]; then
    SMOKE=1
    shift
    [ $# -ge 1 ] || die "--smoke cần N (ví dụ: --smoke 3 3)"
fi
N="${1:-600}"
LANES="${2:-3}"
case "$N" in '' | *[!0-9]*) die "N phải là số dương (nhận '$N')" ;; esac
case "$LANES" in '' | *[!0-9]*) die "LANES phải là số dương (nhận '$LANES')" ;; esac
[ "$N" -gt 0 ] || die "N phải > 0"
# AGENTS §9: tối đa 3 QEMU song song; D2-24 đúng 3 luồng cho cổng soak.
[ "$LANES" -ge 1 ] && [ "$LANES" -le 3 ] || die "LANES=$LANES ngoài [1,3] (AGENTS §9: tối đa 3 QEMU)"

# D2-24: n ≥ 3/p. p = 5/1000 ⇒ n ≥ ceil(3 · 1000 / 5) = 600 (K5' chốt N = 600, D2-149).
# Số nguyên, không dấu phẩy động.
NEED=$(((3 * P_DEN + P_NUM - 1) / P_NUM))
if [ "$N" -lt "$NEED" ]; then
    if [ "$SMOKE" -ne 1 ]; then
        echo "soak-x86_64.sh: N=$N < n ≥ 3/p = $NEED (p=$P_NUM/$P_DEN = 0,5 %; D2-24, K5'/D2-149)" >&2
        echo "soak-x86_64.sh: giảm N là NỚI NGƯỠNG — không chạy. Dùng --smoke chỉ để đỏ trước/kiểm marker." >&2
        exit 2
    fi
    echo "# soak: SMOKE N=$N < $NEED — KHÔNG phải bằng chứng cổng K5' (D2-24), luôn exit 1"
fi

# ------------------------------------------------------------------ --selftest (không cần tool/QEMU)
if [ "$SELFTEST" -eq 1 ]; then
    selftest
    exit $?
fi

# ------------------------------------------------------------------ công cụ
command -v cargo >/dev/null 2>&1 || die "không có cargo"
PY_DIGEST="$(command -v python3.12 || command -v python3.11 || command -v python3 || true)"
[ -n "$PY_DIGEST" ] || die "không có python3 (cần cho image_digest.py)"
[ -f "$DIGEST" ] || die "không thấy $DIGEST"
QEMU="$(command -v qemu-system-x86_64 || true)"
[ -n "$QEMU" ] || die "không có qemu-system-x86_64"

# QEMU >= 9.2 (cùng sàn riscv64/aarch64, D2-72 Q2) — thiếu/dưới sàn ⇒ đỏ, không tự hạ.
QEMU_VERSION="$("$QEMU" --version 2>/dev/null | sed -n '1s/.*version \([0-9][^ ]*\).*/\1/p')"
[ -n "$QEMU_VERSION" ] || die "không đọc được phiên bản QEMU"
case "$QEMU_VERSION" in *.*) ;; *) die "phiên bản QEMU '$QEMU_VERSION' không có dạng major.minor" ;; esac
QEMU_MAJOR="${QEMU_VERSION%%.*}"
QEMU_REST="${QEMU_VERSION#*.}"
QEMU_MINOR="${QEMU_REST%%.*}"
case "$QEMU_MAJOR" in '' | *[!0-9]*) die "không đọc được major của QEMU '$QEMU_VERSION'" ;; esac
case "$QEMU_MINOR" in '' | *[!0-9]*) die "không đọc được minor của QEMU '$QEMU_VERSION'" ;; esac
if [ "$QEMU_MAJOR" -lt "$QEMU_MIN_MAJOR" ] ||
    { [ "$QEMU_MAJOR" -eq "$QEMU_MIN_MAJOR" ] && [ "$QEMU_MINOR" -lt "$QEMU_MIN_MINOR" ]; }; then
    die "QEMU $QEMU_VERSION < sàn $QEMU_MIN_MAJOR.$QEMU_MIN_MINOR (D2-72 Q2) — không tự hạ"
fi

# Cấu hình QEMU **đúng** đường boot của ảnh (k5-x86_64-boot.md + run-x86_64.sh):
# `-M q35` (ECAM qua MCFG), `-smp 4` (KT-278), `virtio-net-pci` trên slirp (KT-274),
# `virtio-blk-pci` trên đĩa tạm (KT-288). KHÔNG `-icount` (D2-74 điều kiện c).
# `snapshot=on` **bắt buộc**: 3 luồng soak dùng **cùng** tệp đĩa, thiếu nó QEMU báo
# `Failed to get "write" lock` và 2/3 boot đỏ (bài học KT-273 bên aarch64).
# **KT-323** — `-cpu "$X64_CPU"`: mặc định `qemu64` (model QEMU chọn cho `-M q35`; cùng model với
# mọi số đo cũ ⇒ tái lập được — AGENTS §6.3); `V2_X64_CPU=max` để đo trên tập tính năng rộng nhất.
# **Cùng** biến, **cùng** ngữ nghĩa với `run-x86_64.sh` — nếu hai script lệch model thì bằng chứng
# runner và soak không còn so sánh được. Probe **và** mọi boot dùng chung `QEMU_ARGS`.
X64_CPU="${V2_X64_CPU:-qemu64}"
QEMU_ARGS=(-M q35 -cpu "$X64_CPU" -m 128M -nographic -no-reboot -smp 4 \
    -kernel "$IMAGE" \
    -netdev user,id=n0 -device virtio-net-pci,netdev=n0)

# ------------------------------------------------------------------ build + neo ảnh
echo "# soak-x86_64 KT-293 — $(date -u '+%Y-%m-%dT%H:%M:%SZ')"
echo "# qemu $QEMU_VERSION (sàn $QEMU_MIN_MAJOR.$QEMU_MIN_MINOR, D2-72 Q2)"
echo "# cấu hình: -M q35 -cpu $X64_CPU -m 128M -nographic -no-reboot -smp 4; KHÔNG icount (D2-74 c)"
echo "# N=$N lanes=$LANES timeout=$((TIMEOUT_DS / 10))s/boot; p=$P_NUM/$P_DEN (0,5 %) ⇒ n ≥ 3/p = $NEED (D2-24, K5'/D2-149)"
if command -v git >/dev/null 2>&1; then
    GIT_HEAD="$(git -C "$REPO_ROOT" rev-parse HEAD 2>/dev/null || echo unknown)"
    GIT_DIRTY="$(git -C "$REPO_ROOT" status --porcelain -- kernel 2>/dev/null | wc -l | tr -d ' ')"
    echo "# git HEAD=$GIT_HEAD dirty-kernel-paths=$GIT_DIRTY"
else
    GIT_HEAD=unknown
    GIT_DIRTY=unknown
fi

mkdir -p "$LOGDIR" 2>/dev/null || true

# KT-78/OD-K6-6: boot đi qua `qemu_guard.sh` — process group riêng, timeout kill **cả group**,
# trap dọn sạch, watchdog dọn khi cha chết (kể cả SIGKILL). 3 luồng = 3 subshell cùng script.
# shellcheck source=/dev/null
. "$HERE/qemu_guard.sh"
QG_DIR="${TMPDIR:-/tmp}"
QG_LOG="$LOGDIR/qemu-guard.log"
rm -f "$QG_LOG" 2>/dev/null # log guard **mới** mỗi lần chạy (tổng hợp theo run)
qg_init || die "qemu_guard: không khởi tạo được (thiếu perl?) — OD-K6-6"
INFRA_INVALID=0
INFRA_LOG="$LOGDIR/kt293-infra.log"
qg_infra before "$INFRA_LOG" || INFRA_INVALID=$((INFRA_INVALID + 1))
# **KT-333c** (D2-243 mục 3a) — khoá **độc quyền cấp máy đo**, giữ từ trước build tới hết soak;
# nhả chỉ ở shell chính (làn soak là subshell, `$$` vẫn là PID cha).
# shellcheck source=/dev/null
. "$V2_ROOT/tools/measure-lock.sh"
measure_lock_acquire "soak x86_64 N=$N lanes=$LANES" || exit 2
# **KT-407** — **một** bộ trap duy nhất (bản cũ đặt lại y hệt ở chỗ probe ⇒ trap sau ghi đè
# trap trước — đúng lỗi KT-348b, dù hai bản trùng nội dung nên chưa gây rò rỉ).
_soak_x64_cleanup() {
    qg_cleanup 2>/dev/null || true
    measure_lock_release_if_top 2>/dev/null || true
}
run_common_trap _soak_x64_cleanup

# **KT-347b** — quét harness dùng **một** nguồn (`harness_scan_count_strings`).
harness_hits() { harness_scan_count_strings "${1:-}" "${PRODUCT_HARNESS_MARKERS[@]}"; }

echo "# build ảnh SẢN PHẨM x86_64 ($TARGET, release, --features product-shell)"
if ! cargo build --manifest-path "$MANIFEST" -p vifast-kbin-x86_64 --target "$TARGET" --release \
    --features product-shell >"$LOGDIR/kt293-soak-build.log" 2>&1; then
    tail -20 "$LOGDIR/kt293-soak-build.log" >&2
    die "build ảnh sản phẩm x86_64 FAIL (xem $LOGDIR/kt293-soak-build.log)"
fi
[ -f "$IMAGE" ] || die "không thấy ảnh sản phẩm $IMAGE"
cp "$IMAGE" "$PRODUCT_IMAGE" || die "không copy được ảnh sản phẩm"
echo "# build ảnh KTEST x86_64 ($TARGET, release, --features ktest)"
if ! cargo build --manifest-path "$MANIFEST" -p vifast-kbin-x86_64 --target "$TARGET" --release \
    --features ktest >"$LOGDIR/kt340a-soak-build-ktest.log" 2>&1; then
    tail -20 "$LOGDIR/kt340a-soak-build-ktest.log" >&2
    die "build ảnh ktest x86_64 FAIL (xem $LOGDIR/kt340a-soak-build-ktest.log)"
fi
[ -f "$IMAGE" ] || die "không thấy ảnh ktest $IMAGE"
cp "$IMAGE" "$KTEST_IMAGE" || die "không copy được ảnh ktest"

# **KT-340a** (D2-08): ảnh **sản phẩm** 0 harness marker, kèm **ca âm** (ảnh ktest phải > 0 —
# OD-K6-5 luật 3: bộ đếm 0 mà không có ca âm là dấu cao su).
PROD_HITS="$(harness_hits "$PRODUCT_IMAGE")"
KTEST_HITS="$(harness_hits "$KTEST_IMAGE")"
[ "${PROD_HITS:-1}" -eq 0 ] || die "ảnh sản phẩm chứa ${PROD_HITS} chuỗi harness (D2-08)"
[ "${KTEST_HITS:-0}" -gt 0 ] || die "ca âm HỎNG: ảnh ktest cũng 0 harness marker (${KTEST_HITS}) — bộ quét không có răng"
echo "# image=product harness-strings=0 (ktest=$KTEST_HITS ⇒ bộ quét có răng)"
# Ngân sách `.data+.bss` của **cả hai** ảnh (D2-72 Q5/D2-236, e_machine=62) — không nới.
# **KT-341b / D2-250** — ảnh build `--features product-shell` mang nhãn `x86_64-product-shell`
# (trần 262.144 B + D2-08 0 marker); ảnh tối giản `< 65.536 B` thuộc runner `run-x86_64.sh`.
for pair in "x86_64-product-shell:$PRODUCT_IMAGE" "x86_64-ktest:$KTEST_IMAGE"; do
    label="${pair%%:*}"
    img="${pair#*:}"
    if ! bash "$HERE/budget-x86_64.sh" "$img" "$label" >"$LOGDIR/budget-$label.log" 2>&1; then
        cat "$LOGDIR/budget-$label.log"
        die "ngân sách ảnh $label vượt trần (xem $LOGDIR/budget-$label.log)"
    fi
    grep -E '^# image=' "$LOGDIR/budget-$label.log" || true
done

# Soak đo **ảnh kiểm** (TAP 29 là hợp đồng của soak).
IMAGE="$KTEST_IMAGE"

# D2-80: BUILD_ID (FNV-1a 64 trên `.text`, kernel tự in) + sha256 (toàn ảnh) + kích thước.
DIGEST_OUT="$("$PY_DIGEST" "$DIGEST" "$IMAGE" 2>/dev/null)" || die "image_digest.py lỗi trên $IMAGE"
WANT_BUILD="$(printf '%s\n' "$DIGEST_OUT" | sed -n 's/^build=\([0-9a-f]*\).*/\1/p')"
WANT_TEXT="$(printf '%s\n' "$DIGEST_OUT" | sed -n 's/.* text=\([0-9]*\)$/\1/p')"
[ -n "$WANT_BUILD" ] && [ -n "$WANT_TEXT" ] || die "không đọc được BUILD_ID từ $DIGEST_OUT"
if command -v shasum >/dev/null 2>&1; then
    IMG_SHA="$(shasum -a 256 "$IMAGE" | awk '{print $1}')"
else
    IMG_SHA="$(sha256sum "$IMAGE" | awk '{print $1}')"
fi
[ -n "$IMG_SHA" ] || die "không tính được sha256 ảnh"
IMG_BYTES="$(wc -c <"$IMAGE" | tr -d ' ')"
echo "# image=product bytes=$IMG_BYTES sha256=$IMG_SHA"
echo "# BUILD_ID (D2-80) = build=$WANT_BUILD text=$WANT_TEXT"
if [ "$GIT_DIRTY" != "0" ] && [ "$GIT_DIRTY" != "unknown" ]; then
    PATCH_SHA="$(
        git -C "$REPO_ROOT" diff -- "$(v2_path kernel)" 2>/dev/null | sha256_stdin
    )"
    echo "# git dirty: kernel có $GIT_DIRTY tệp khác HEAD; sha256 patch=$PATCH_SHA"
fi

# --------------------------------------------------- cổng danh tính ảnh (D2-80)
# Một boot dò: log phải có **đúng một** `# conf image:` khớp ELF **và** đạt mọi bất biến của một
# boot sạch. Không có/lệch ⇒ TỪ CHỐI ĐO (exit 3), **không** đếm một boot soak nào — thà không đo
# còn hơn đo ảnh không rõ nguồn.
PROBE_LOG="$LOGDIR/kt293-probe.log"
# **KT-407** — trap đã cài **một lần** ở trên (`run_common_trap`); không đặt lại ở đây.
echo "# probe (D2-80): boot MỘT lần để đọc dòng '# conf image:' của ảnh"
if ! qg_boot "$PROBE_LOG" "$TIMEOUT_DS" "$QEMU" "${QEMU_ARGS[@]}"; then
    echo "# soak-x86_64.sh: TỪ CHỐI ĐO — probe boot không thoát (rc=$QG_LAST_RC, pid=$QG_LAST_PID, log=$PROBE_LOG)" >&2
    exit 3
fi
PROBE_BUILD="$(sed -n 's/^# conf image: build=\([0-9a-f]*\) text=.*/\1/p' "$PROBE_LOG" | head -1)"
PROBE_TEXT="$(sed -n 's/^# conf image: build=.* text=\([0-9]*\)$/\1/p' "$PROBE_LOG" | head -1)"
# **KT-323** — chẩn đoán khi model CPU sai: QEMU thoát ngay (`unable to find CPU model '<tên>'`) và
# log **không** có TAP/`# conf image:`; nếu không in lý do thì thông điệp "ảnh không khai hash" ở
# dưới gây lạc hướng. Chỉ **đọc** log, không mở thêm QEMU nào.
if [ -z "$PROBE_BUILD" ] && grep -qiE 'unable to find cpu model|invalid cpu model' "$PROBE_LOG" 2>/dev/null; then
    echo "# soak-x86_64.sh: QEMU TỪ CHỐI model CPU (V2_X64_CPU='$X64_CPU') — xem $PROBE_LOG" >&2
fi
if [ "$PROBE_BUILD" != "$WANT_BUILD" ] || [ "$PROBE_TEXT" != "$WANT_TEXT" ]; then
    echo "# soak-x86_64.sh: TỪ CHỐI ĐO — ảnh in '# conf image: build=${PROBE_BUILD:-none} text=${PROBE_TEXT:-none}', ELF là build=$WANT_BUILD text=$WANT_TEXT (D2-80)" >&2
    echo "# soak-x86_64.sh: ảnh KHÔNG tự khai hash khớp ELF ⇒ không có neo, không đo" >&2
    exit 3
fi
echo "# probe: '# conf image:' khớp ELF (build=$WANT_BUILD text=$WANT_TEXT)"
if ! PROBE_WHY="$(check_boot_log "$PROBE_LOG" "$WANT_BUILD" "$WANT_TEXT" 2>&1)"; then
    echo "# soak-x86_64.sh: TỪ CHỐI ĐO — probe boot không đạt bất biến của một boot sạch:" >&2
    printf '%s\n' "$PROBE_WHY" | sed 's/^/#   /' >&2
    exit 3
fi
echo "# probe: log đạt mọi bất biến của một boot sạch (TAP $TAP_TESTS/$TAP_TESTS + marker + halt)"

# ------------------------------------------------------------------ log
RUNDIR="$LOGDIR/run-$(date +%Y%m%d-%H%M%S)-$$"
mkdir -p "$RUNDIR" || die "không tạo được $RUNDIR"
RESULTS="$RUNDIR/results.txt"
: >"$RESULTS" || die "không ghi được $RESULTS"
# **KT-348a** — dấu "phép đo KHÔNG HỢP LỆ": QEMU bị tín hiệu từ **tiến trình ngoài** giết
# (`qg_boot` trả 126). Tạo tệp ⇒ mọi làn dừng ngay (không đốt thêm boot), và
# `soak_common_finish` nhận `SOAK_REFUSE_CHECK` ⇒ **TỪ CHỐI ĐO** (exit 3, D2-116), **không** chấm
# một boot nào là "kernel đỏ". Trước KT-348a sự cố KT-348 (1/600) bị tính là boot đỏ của kernel.
INVALID_MARK="$RUNDIR/.invalid"
INVALID_REASON="$RUNDIR/invalid-reason.txt"
: >"$INVALID_REASON" 2>/dev/null || true
rm -f "$INVALID_MARK" 2>/dev/null || true
echo "# log: $RUNDIR/boot-<i>.log (mỗi boot một tệp; kết quả: $RESULTS)"

# ------------------------------------------------------------------ một boot
# boot_one <i>: chạy 1 boot, kiểm **mọi** bất biến, ghi `ok i` hoặc `fail i <lý do>`. Trả 0/1.
boot_one() {
    local i="$1" out="$RUNDIR/boot-$i.log" why="" rc=0

    # **KT-348a** — làn khác đã phát hiện phép đo không hợp lệ ⇒ dừng đốt máy (không retry, D2-07).
    if [ -f "$INVALID_MARK" ]; then
        return 1
    fi

    # KT-78: QEMU trong process group riêng + timeout kill cả group (124 = quá 20 s).
    qg_boot "$out" "$TIMEOUT_DS" "$QEMU" "${QEMU_ARGS[@]}"
    rc=$?
    # **KT-348a** — 126 = QEMU bị **tín hiệu ngoài** (không phải guard, xem `qemu_guard.sh`):
    # phép đo bị nhiễu ⇒ TỪ CHỐI ĐO, **không** ghi `fail` (không được chấm kernel từ một boot mà
    # tiến trình ngoài đã giết — D2-116). Ghi đủ số hiệu tín hiệu + pid người gửi làm bằng chứng.
    if [ "$rc" -eq 126 ]; then
        printf '# đánh dấu: boot %s bị tín hiệu ngoài giết (sig=%s pid=%s) — phép đo KHÔNG HỢP LỆ\n' \
            "$i" "${QG_LAST_SIG:-?}" "${QG_LAST_KILLER:-unknown}" >>"$INVALID_REASON"
        : >"$INVALID_MARK"
        printf 'invalid %s ext-signal sig=%s killer=%s\n' "$i" "${QG_LAST_SIG:-?}" \
            "${QG_LAST_KILLER:-unknown}" >>"$RESULTS"
        echo "# boot $i/$N: TỪ CHỐI ĐO — QEMU bị SIG${QG_LAST_SIG:-?} từ pid ${QG_LAST_KILLER:-unknown} (ngoài harness, D2-116) log=$out" >&2
        return 1
    fi
    if [ "$rc" -ne 0 ]; then
        printf 'fail %s timeout-%ss\n' "$i" "$((TIMEOUT_DS / 10))" >>"$RESULTS"
        echo "boot $i/$N FAIL: quá $((TIMEOUT_DS / 10)) s (treo) pid=$QG_LAST_PID log=$out" >&2
        return 1
    fi

    why="$(check_boot_log "$out" "$WANT_BUILD" "$WANT_TEXT" 2>&1)" || {
        printf 'fail %s %s\n' "$i" "$(printf '%s' "$why" | tr '\n' ';' | tr ' ' ',')" >>"$RESULTS"
        echo "boot $i/$N FAIL: $why log=$out" >&2
        tail -5 "$out" | sed 's/^/    /' >&2
        return 1
    }
    printf 'ok %s\n' "$i" >>"$RESULTS"
    echo "boot $i/$N ok"
    return 0
}

# ------------------------------------------------------------------ luồng
# **KT-347b** — vòng luồng ở **một** nguồn `lib/soak-common.sh` (chờ **đúng PID** từng luồng).
soak_common_run_lanes "$N" "$LANES" boot_one
WALL="$SOAK_WALL"

# ------------------------------------------------------------------ tổng
# **KT-347b** — đếm/neo ảnh/BUILD_ID/kết luận ở **một** nguồn `lib/soak-common.sh`; phép kiểm riêng
# của x86_64 (`qemu_own`) đi qua `SOAK_EXTRA_CHECK` (giữ fail-closed, không retry).
SOAK_QEMU_OWN="$(qg_own)"
RC126="$(grep -c '^# boot_end .* rc=126 ' "$QG_LOG" 2>/dev/null || true)"
echo "# guard: boot_end=$(grep -c '^# boot_end' "$QG_LOG" 2>/dev/null || true) rc_124=${RC124:-0} rc_126=${RC126:-0} qemu_own=$SOAK_QEMU_OWN"
# **KT-348a** — phép đo bị nhiễu bởi tín hiệu từ **tiến trình ngoài** (`qg_boot` = 126) ⇒
# **TỪ CHỐI ĐO** (exit 3 như cổng danh tính ảnh D2-80), không chấm boot nào là "kernel đỏ".
# Chạy **trước** mọi tổng hợp khác trong `soak_common_finish` ⇒ không thể vô tình PASS.
soak_x64_refuse_check() {
    if [ -f "$INVALID_MARK" ]; then
        echo "# soak: TỪ CHỐI ĐO — QEMU bị tín hiệu từ tiến trình NGOÀI harness giết (D2-116):"
        sed 's/^/#   /' "$INVALID_REASON" 2>/dev/null || true
        echo "# soak: $RC126 boot bị kết thúc từ ngoài ⇒ số 'ok/fail' KHÔNG dùng để kết luận kernel;"
        echo "# soak: chạy lại khi máy đo rảnh (không retry trong cùng lượt — D2-07)"
        return 1
    fi
    return 0
}
soak_x64_extra_check() {
    if [ "${SOAK_QEMU_OWN:-0}" != "0" ]; then
        echo "# soak: FAIL — còn $SOAK_QEMU_OWN QEMU của chính script sống sau soak (AGENTS §9)"
        return 1
    fi
    return 0
}
# ------------------------------------------------------------------ hạ tầng **sau** phép đo (F7)
# **F7 (audit hạ tầng 2026-11-28)** — bản trước chỉ có `qg_infra before`: soak 2 arch "đo N boot"
# **không kiểm** trạng thái hạ tầng sau khi đo. Nay: đo `after`, in dòng `# infra:`, và nếu
# `INFRA_INVALID > 0` thì kết thúc **mã 4** (T-INFRA, D2-116/OD-K6-6) — **không** in PASS.
qg_infra after "$INFRA_LOG" || INFRA_INVALID=$((INFRA_INVALID + 1))
echo "# infra: invalid=$INFRA_INVALID isolation_bad=$QG_ISO_BAD guard_log=$QG_LOG"
qg_infra_verdict "$INFRA_INVALID" soak-x86_64.sh || exit 4
SOAK_N="$N"
SOAK_NEED="$NEED"
SOAK_SMOKE="$SMOKE"
SOAK_TAG="soak-x86_64.sh"
SOAK_SMOKE_MSG="K5'"
SOAK_GIT_HEAD="$GIT_HEAD"
SOAK_IMG_SHA="$IMG_SHA"
SOAK_BUILD_ID="$WANT_BUILD"
SOAK_IMAGE="$IMAGE"
SOAK_RESULTS="$RESULTS"
SOAK_WALL="$WALL"
SOAK_EXTRA_CHECK=soak_x64_extra_check
SOAK_REFUSE_CHECK=soak_x64_refuse_check
soak_common_finish
exit $?
