#!/usr/bin/env bash
# SPDX-License-Identifier: MIT OR Apache-2.0
# KT-257 (K5' bước 1) + **KT-261** (K5' bước 2: GDT/TSS/IDT + handler exception) + **KT-266**
# (K5' bước 3: APIC + timer) + **KT-270** (K5' bước 4: U-mode ring 3 + `int 0x80`) + **KT-274**
# (K5' bước 5: PCI ECAM + virtio-net + ARP) + **KT-276** (K5' bước 6: SMP 2 hart) + **KT-278**
# (K5' bước 7: SMP **4 hart** + **IPI** + **TSS per-hart**) + **KT-286** (K5' bước 8:
# **preemption** — hai tác vụ kernel + timer chuyển ngữ cảnh) + **KT-288** (K5' bước 9:
# **virtio-blk** — BAR leaf riêng + virtqueue + đọc **sector 0** của đĩa QEMU thật) + **KT-304**
# (**tác vụ ring 3 trong scheduler** — `schedule()` chọn nó, tick preempt nó, nó chạy lại ở
# ring 3) + **KT-308** (sửa **giả định sai** của phép kiểm KT-304: `last > first` không được
# bảo đảm dưới tải — xem dòng `# sched: umode progress`) + **KT-310** (**nhiều hart schedule**:
# hàng đợi chạy **toàn cục** + khoá, BSP **và** hart 1 cùng `schedule()`) + **KT-315** (**bốn**
# hart schedule: tác vụ thứ tư `C`, cổng khởi động + cổng giữ của BSP, `harts=` là **số đo**) +
# **KT-316** (**khoá COM1** — một dòng log không bị hart khác xen ký tự; `# com: lock ok=1
# contended=<n>` + TAP 28) + **KT-318** (**priority tĩnh + sleep/wake** — pha thứ ba trên BSP:
# chọn tác vụ ưu tiên cao nhất (hoà ⇒ FIFO), tác vụ đang ngủ **không** được chọn; `# sched: prio
# …` + `# sched: sleep …` + TAP 29/30) — runner boot **x86_64**. Khuôn:
# `run-aarch64.sh` (KT-250) + `qemu_guard.sh` (KT-78: process group + timeout + dọn con).
#
# **KT-274** đổi **máy**: `-M q35` (có ECAM qua bảng ACPI `MCFG` @ `0xB000_0000`) + một thiết bị
# `virtio-net-pci` trên `-netdev user` (slirp). `-M pc` (i440fx) **không** có ECAM ⇒ ảnh rơi xuống
# legacy `0xCF8`/`0xCFC` và TAP `pci: ecam` ĐỎ — đó là hợp đồng của runner này, không phải lỗi.
#
# Việc runner làm, theo thứ tự:
#   1. **build** ảnh `vifast-kbin-x86_64` cho `x86_64-unknown-none` (release);
#   2. **kiểm ELF** (T-objdump của thiết kế): entry == symbol `_start`; `.text` nạp đúng
#      `0x0010_0000`; **multiboot2 header** 24 byte ở đầu `.text` đúng magic/arch/len/checksum/end
#      tag; **PVH note** (`.note.Xen`, type 18) trỏ đúng `_start` — đây là đường QEMU 11.1.3
#      thật sự dùng cho `-kernel` (xem đầu `linker.ld`);
#   3. **boot** QEMU `-M q35 -m 128M -nographic -kernel <ELF> -no-reboot -smp 4` +
#      `virtio-net-pci` trên `-netdev user` + **`virtio-blk-pci` trên đĩa tạm** (KT-288) qua
#      `qemu_guard.sh`, kiểm
#      **TAP** (`TAP version 13`, `1..N`, đủ N dòng `ok`, 0 dòng `not ok`), marker **đúng một
#      lần**, `lma=1` (long mode thật), dòng `halt`, không `PANIC`, **và** các dòng `# exc:` của
#      KT-261: đúng **5** exception, đúng vector + mã lỗi + `cs`, `#PF` có `cr2` đúng;
#      KT-266: `# apic: id=… version=… svr=…`, `# apic: ioapic id=… ver=… entries=…`,
#      `# timer: hz=… ticks=…` (ticks > 0), `# timer: eoi=… ticks=…`;
#      KT-270: đúng **một** dòng `# umode: ring3 ran nr=12 ret=<len>` (ring 3 thật sự chạy và
#      `int 0x80` được xử lý);
#      KT-274: `# pci: ecam base=… buses=… functions=…` (ECAM thật, không phải legacy),
#      `# net: mac=aa:bb:…` (MAC đọc từ `virtio_net_config`), `# net: arp gw=… mac=… sent=… recv=…`
#      (ARP reply **thật** của slirp);
#      KT-276: `# smp: hart=1 online`, `# smp: hart=0 alive`, `# smp: hart=1 alive` (hart phụ vào
#      long mode qua trampoline real mode + LAPIC riêng, cả hai hart báo alive);
#      **KT-278**: `# smp: hart=1|2|3 online` (ba hart phụ), `# smp: hart=0|1|2|3 alive`,
#      `# smp: tss bases=[…] … distinct=Ok(()) … tr=0x28 type=0x8b ok=1` (TSS **per-hart**, bốn
#      địa chỉ rời nhau), `# smp: ipi recv=1 intid=0x30` (IPI fixed-delivery hart 0 → hart 1),
#      `# smp: online mask=0xf alive=0xf … harts=4` (bốn hart cùng online **và** cùng báo alive);
#      **KT-413c** (D2-261): scheduler core — `# sched: tcb=t<ObjId> hart=0 prio=<p>
#      state=Running n=<k>` (đúng 8 lượt `Machine::dispatch(0)` trên TCB thật),
#      `# sched: block … state=BlockedOnNotification`, `# sched: wake … state=Ready`,
#      `# sched: ticks=8 tcbs=4 preempts=<n> wakes=4 viol=0 sleep_viol=0`,
#      `# sched: progress picks=8 distinct=4 delta=8`, `# sched: hart=0 picked=t<ObjId> n=<k>`,
#      `# sched: prio first=t<ObjId> viol=0 ticks=8 preempts=3 picks=[1, 3, 3, 1]`,
#      `# sched: sleep wakes=4 viol=0 ticks=8`; pha **bốn hart** dùng lại dòng `# core smp:`
#      của `smp_suite::run_x64` (KT-413b) — **không** viết bản `# sched: multi-hart` thứ hai;
#   4. **ca âm** (chạy MẶC ĐỊNH): (a) `EXPECT_MARKER` sai trên log tốt; (b) **ảnh thật** in marker
#      sai (build `--features wrong-marker`) boot ra log sai; (c) log mất marker; (d) log rỗng;
#      (e) marker in **hai** lần; (f) **mất dòng `# exc:`** (KT-261); (g) **sai vector** (KT-261);
#      (h) **mất dòng `# timer:`** (KT-266); (i) **mất dòng `# apic:`** (KT-266);
#      (j) **mất dòng `# umode:`** (KT-270); (k) **không có mạng** — boot **thật** không có
#      `-device virtio-net-pci` ⇒ ảnh in `# net: no device` và TAP 16 ĐỎ (KT-274);
#      (l) **mất dòng `# smp:`** (KT-276) — ảnh không đánh thức được hart phụ;
#      (m) **mất dòng `# smp: ipi recv=`** (KT-278) — IPI không tới hart đích;
#      (n) **mất dòng `# sched:`** (KT-286) — timer không chuyển ngữ cảnh;
#      (o) **không có đĩa** (KT-288) — boot **thật** không có `-drive`/`-device virtio-blk-pci`
#          ⇒ ảnh in `# blk: no device` và TAP 25 ĐỎ;
#      (p) **mất bằng chứng wake** — log tốt bị xoá dòng `# sched: wake …` (TCB không thức lại)
#          ⇒ phải ĐỎ;
#      (q) **TCB chưa chặn** — dòng `# sched: block …` bị sửa `state=BlockedOnNotification` →
#          `state=Ready` ⇒ phải ĐỎ;
#      (r) **bộ đếm giảm** — `# sched: progress` bị sửa `delta=-8` ⇒ phải ĐỎ;
#      (s) **hart chưa dispatch** — `# sched: hart=0 picked=… n=<k>` bị sửa `n=0` ⇒ phải ĐỎ;
#      (t) **chỉ BSP dispatch** — dòng `# core smp:` bị sửa `picks=[1, 0, 0, 0]` ⇒ phải ĐỎ;
#      (u) **chỉ 2 hart dispatch** — dòng `# core smp:` bị sửa `picks=[3, 3, 0, 0]` ⇒ phải ĐỎ;
#      (v) **double-pick** — dòng `# core smp:` bị sửa `double=1` ⇒ phải ĐỎ;
#      (w) **không khoá ⇒ xen ký tự** (KT-316) — log tốt bị ghép dòng `# com: lock …` với dòng
#          `# sched: ticks=10 tcbs=3` ⇒ phải ĐỎ;
#      (x) **priority sai** — `# sched: prio first=t<ObjId>` bị sửa `first=t0` ⇒ phải ĐỎ;
#      (y) **sai số TCB thức** — `# sched: sleep wakes=4` → `wakes=3` ⇒ phải ĐỎ;
#      (z) **ticks sai** — `# sched: prio … ticks=8` → `ticks=48` ⇒ phải ĐỎ;
#      (aa) **mất dòng `# net: dhcp`** (KT-326) — log tốt bị xoá dòng lease DHCP ⇒ phải ĐỎ (DHCP
#           không thể "xanh nhờ TAP 31" khi không có bằng chứng lease thật);
#      (bb) **mất dòng `# net: icmp`** (KT-328) — log tốt bị xoá dòng echo ⇒ phải ĐỎ;
#      (cc) **mất dòng `# net: dns`** (KT-328) — log tốt bị xoá dòng truy vấn DNS ⇒ phải ĐỎ.
#      **Hai ca (bb)/(cc) tự khẳng định đã phá được** (`grep -c` trước/sau): nếu mẫu không khớp
#      thì ca **ĐỎ** ("không đột biến được"), không được im lặng xanh — luật 2 của
#      `docs/guides/k6-test-invariants.md`.
#      **Hotfix KT-417c (X3)** thêm sáu ca **câm** (gg)..(ll): `cs` tự khai ở cửa nhanh, `rip`
#      ngoài dải mã user (cửa nhanh **và** `int 0x80`), `retcs` sai (pin `0x23`), `cs` của
#      `int 0x80` sai (`0x1b`), `ug` (GS sau `Exit`) khác `0x0`.
#      **KT-432b** (`D2-296`) thêm **hai** ca (nn)/(oo): mất dòng `# umode: exec` của ELF probe
#      (probe không chạy xong) và ELF **sai `e_machine`** bị nhận (`neg_machine=20` → `0`).
#      **KT-452** (`D2-314`, mốc 2a parity x86_64) thêm **ba** ca (pp)/(qq)/(rr): mất ca âm **có
#      tên** của ramdisk (`err=NoSuchProgram`), sai nhãn TAP **45**, và mất dòng chạy chương trình
#      **thứ hai** (`ramdisk run name=hi`) — ba nhóm bằng chứng khác nhau của mốc 2a.
#      Cả **bốn mươi hai** phải **ĐỎ** — nếu một ca xanh thì bộ kiểm là dấu cao su.
#      **KT-313** thêm **một ca dương** hồi quy: đúng khuôn soak `picks=[2, 4, 1, 1]
#      first=[a, a, u, c] diff=1 double=0` **phải XANH** (trước KT-313 nó ĐỎ vì
#      `first[0] != first[i]`).
#
# Dùng: bash test/boot/run-x86_64.sh [NBOOT]
#
# Biến môi trường (dùng cho ca âm và cho đo lại):
#   EXPECT_MARKER   dòng marker phải xuất hiện đúng 1 lần (mặc định `# viFastOs x86_64: boot ok`)
#   EXPECT_TESTS    số ca TAP (mặc định **47** — KT-261: 7 ca exception; KT-266: 4 ca APIC/timer;
#                   KT-270: 3 ca U-mode; KT-274: 3 ca PCI/net; KT-278: 4 ca SMP; KT-286: 2 ca
#                   preemption; KT-304: 1 ca tác vụ ring 3; KT-310/KT-315: 1 ca nhiều hart;
#                   KT-288: 2 ca virtio-blk; KT-316: 1 ca khoá COM1; KT-318: 2 ca scheduler
#                   (priority tĩnh + sleep/wake); **KT-326: 1 ca DHCP** (TAP 31);
#                   **KT-328: 2 ca mạng** (TAP 32 ICMP + TAP 33 DNS);
#                   **KT-336a: 1 ca khoá MCS bọc IRQ** (TAP 34); **KT-340d: 1 ca TLB shootdown
#                   đa hart + `IpiMailbox`** — TAP **37**, phát **sớm** ngay sau TAP 21 vì hart phụ
#                   phải còn ở kernel context để nạp `CR3` của `VSpace` dùng chung (xem
#                   `vifast-kbin-x86_64::tlbshoot`); số hiệu 37 (không phải 22) để TAP 22..36
#                   **không đổi** — TAP 13 cho phép số hiệu không theo thứ tự)
#                   **KT-432b** (`D2-296`): thêm **1** ca — `umode: elf exec
#                   (DebugPutStr+Clock+Exit)` = TAP **44** (nạp một ELF người dùng bằng
#                   `userload`, chạy CPL3, ba syscall; xem `check_elfprobe`), **43 + 1 = 44**.
#                   **KT-452** (`D2-314`, mốc 2a parity x86_64): thêm **1** ca — `umode: ramdisk
#                   run` = TAP **45** (bảng tĩnh **hai** chương trình `{tên, bytes}` trong ảnh +
#                   lệnh `run <tên>` chạy CPL3 rồi **quay lại** chuỗi kiểm sau `Exit`; ca âm tên
#                   lạ `err=NoSuchProgram`; xem `check_ramdisk`), **44 + 1 = 45**.
#                   **KT-459** (`D2-318`, mốc 2b parity x86_64): thêm **1** ca — `umode: run2b tcb +
#                   shell resume` = TAP **46** (TCB + CSpace **riêng** cho `run <tên>`,
#                   `run_tcb != core_tcb`; shell **CPL3** sống lại sau `Exit` với
#                   `pages_reloaded=0`; ca âm hết bộ nhớ `NotEnoughMemory` có tên; xem
#                   `check_run2b`), **45 + 1 = 46**.
#                   **KT-460** (`D2-318`, mốc 2c parity x86_64): thêm **1** ca — `umode: ipc2c 2
#                   procs cr3 + call/recv/reply` = TAP **47** (hai tiến trình CPL3 trên **hai**
#                   `VSpace`/`CR3`, **cùng VA nhưng PA khác**, `CR3` đổi thật **≥ 3** lần, IPC
#                   `Call`/`Recv`/`Reply` + cap `Endpoint` thật truyền qua IPC; ca âm đọc chéo
#                   VA **chưa map** ⇒ `#PF` fail-closed; xem `check_ipc2c`), **46 + 1 = 47**.
#                   Số TAP **chỉ tăng**, không đổi số của TAP cũ.
#   EXPECT_EXC      số dòng `# exc: vec=` (mặc định 6 — 5 exception có chủ đích + `#PF` của ca W^X)
#   EXPECT_PF_ADDR  `cr2` của ca `#PF` (mặc định 0x700000000000)
#   EXPECT_TEXT_VMA VMA của `.text` (mặc định 0x100000)
#   KT_LOGDIR       thư mục log (mọi runner); KT257_LOGDIR riêng tệp này.
#                   Mặc định: $V2_RUN_TMP (nếu có) hoặc $TMPDIR/k5-x86_64.<pid>
#   V2_X64_CPU      model CPU của QEMU cho **mọi** lần boot (mặc định `qemu64` — model QEMU chọn
#                   cho `-M q35`; `max` = tập tính năng rộng nhất, **KT-323**). Model đã dùng in ở
#                   dòng `# infra:` của lần chạy.
#
# **Không** tuyên bố K5' đạt: K5' = "như K3" (TAP đầy đủ smp 1|2|4 + soak 600 boot, D2-149) —
# runner này là **bước 1..9** (một ảnh, GDT/TSS/IDT + 5 exception, LAPIC + IOAPIC + timer, U-mode
# ring 3 + `int 0x80`, PCI/virtio-net/ARP, **4 hart + IPI + TSS per-hart**, preemption hai tác vụ,
# **virtio-blk đọc sector 0**, marker + halt sạch, **`syscall`/`sysret` từ ring 3** — KT-417c).
# **Không** IPC từ ring 3, **không** virtio-gpu trên x86_64, **không** MSI-X, **không** hotplug,
# **không** soak 600 boot. **KT-323**: `-cpu max` **đo được** qua `V2_X64_CPU=max` — **không** phải mặc định
# (mặc định vẫn `qemu64` để số đo cũ tái lập được) và **không** phải bằng chứng K5'.
set -u

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# shellcheck source=../../bin/lib/os-root.sh
. "$HERE/../../bin/lib/os-root.sh"
os_root_init "$HERE"
V2_ROOT="$OS_SRC"
# **KT-333d (D2-248 mục 2b)** — LOGDIR (và SOCK ngắn) dùng chung `test/boot/lib/env.sh`
# (KT-333c đã làm logdir theo phiên inline ở 6 runner; nay gom một chỗ, không lặp code).
. "$HERE/lib/env.sh"
MANIFEST="$V2_ROOT/kernel/Cargo.toml"
TARGET="x86_64-unknown-none"
# **KT-407** — tôn trọng `CARGO_TARGET_DIR` (cùng quy ước cargo; xem `run-aarch64.sh`).
IMG_DIR="${CARGO_TARGET_DIR:-$V2_ROOT/kernel/target}/$TARGET/release"
IMAGE="$IMG_DIR/vifast-kbin-x86_64"
N_BOOT=1
TIMEOUT_DS=200 # 20 s/boot (cùng ngân sách `run-aarch64.sh`)
# **KT-333c** (D2-243 mục 3b) — logdir **riêng theo phiên**: mặc định `$V2_RUN_TMP` (cổng tạo
# thư mục riêng mỗi lượt) hoặc `$TMPDIR/k5-x86_64.<pid>`; **không** còn đường cố định dùng chung
# `$TMPDIR/k5-x86_64` — hai lần chạy song song từng ghi đè log của nhau. Ép được bằng
# `KT_LOGDIR` (mọi runner) hoặc `KT257_LOGDIR` (riêng tệp này).
LOGDIR="$(v2_env_logdir k5-x86_64 KT257_LOGDIR)"
# In logdir đã giải rồi thoát — dùng cho ca âm "hai lần chạy song song không ghi cùng tệp".
if [ "${1:-}" = "--print-logdir" ]; then
    echo "$LOGDIR"
    exit 0
fi
# **KT-340a** (D2-08) — **hai** ảnh từ **một** crate, khác feature:
#   - ảnh **sản phẩm** `$PRODUCT_IMAGE`: build **không** feature `ktest` ⇒ 0 harness marker;
#   - ảnh **kiểm** `$KTEST_IMAGE`: build `--features ktest` ⇒ TAP 34 (giữ nguyên hợp đồng cũ).
# Runner build **cả hai**, giữ bản sao trong `$LOGDIR` để ảnh kiểm không đè ảnh sản phẩm; mọi
# phép kiểm TAP bên dưới chạy trên ảnh kiểm (đúng nghĩa "ảnh test không nằm trong ảnh sản phẩm").
# **KT-341b / D2-250** — **hai** ảnh sản phẩm, **hai nhãn ngân sách**:
#   - `$PRODUCT_IMAGE` — ảnh **tối giản** (build **không** feature) ⇒ nhãn `x86_64-product`,
#     trần **< 65.536 B** (D2-243) + 0 harness marker;
#   - `$PRODUCT_SHELL_IMAGE` — ảnh **`--features product-shell`** (`Machine` + `procsrv` + `shell`,
#     0 marker D2-08) ⇒ nhãn `x86_64-product-shell`, trần **≤ 262.144 B** (D2-250).
PRODUCT_IMAGE="$LOGDIR/vifast-kbin-x86_64-product"
PRODUCT_SHELL_IMAGE="$LOGDIR/vifast-kbin-x86_64-product-shell"
KTEST_IMAGE="$LOGDIR/vifast-kbin-ktest-x86_64"
# Marker **harness** (do mã kiểm phát ra) — ảnh sản phẩm phải **0**; ảnh ktest phải **> 0**
# (ca âm của chính bộ quét, OD-K6-5 luật 3). Không đưa `# conf image`/`# exc:` vào đây: chúng là
# bằng chứng **sản phẩm** (D2-80) và chẩn đoán kernel, không phải harness.
PRODUCT_HARNESS_MARKERS=(
    'TAP version 13' 'not ok' '# TAP ' 'ok 1 - ' 'ktest'
    '# smp:' '# net:' '# umode:' '# sched:' '# lock:' '# apic:' '# timer:' '# wx:'
    '# tlb:' '# ipi:'
)
EXPECT_MARKER="${EXPECT_MARKER:-# viFastOs x86_64: boot ok}"
EXPECT_TEXT_VMA="${EXPECT_TEXT_VMA:-0x100000}"
# KT-261: TAP + dòng `# exc:` là **hợp đồng** giữa ảnh và runner.
# **KT-452** (`D2-314`, mốc 2a parity x86_64) — 44 → **45**: TAP cuối `umode: ramdisk run` (bảng
# **hai** chương trình trong ảnh + lệnh `run <tên>` chạy CPL3, quay lại chuỗi kiểm sau `Exit`; ca
# âm tên lạ `err=NoSuchProgram`).
# **KT-459** (`D2-318`, mốc 2b parity x86_64) — 45 → **46**: TAP `umode: run2b tcb + shell resume`
# (TCB + CSpace **riêng** cho `run <tên>`, `run_tcb != core_tcb`; shell **CPL3** sống lại sau
# `Exit` với `pages_reloaded=0`; ca âm hết bộ nhớ `NotEnoughMemory` có tên). Khớp
# `kbin-x86_64/src/main.rs::TAP_TESTS` và `soak-x86_64.sh::TAP_TESTS` — `lib/tap-parity.sh` khoá
# chéo `soak == run == kbin`.
# **KT-460** (`D2-318`, mốc 2c parity x86_64) — 46 → **47**: TAP `umode: ipc2c 2 procs cr3 +
# call/recv/reply` (hai tiến trình CPL3 trên **hai** `VSpace`/`CR3`, cùng VA `0x7010_0000` nhưng
# PA khác; `CR3` đổi thật ≥ 3 lần có đọc lại thanh ghi; `Call`/`Recv`/`Reply` + cap `Endpoint`
# thật truyền qua IPC buffer; ca âm đọc chéo `0x701F_D000` — VA chỉ map ở `VSpace` A ⇒ `#PF` thật
# fail-closed). Khớp `kbin-x86_64/src/main.rs::TAP_TESTS` và `soak-x86_64.sh::TAP_TESTS`.
EXPECT_TESTS="${EXPECT_TESTS:-47}"
EXPECT_EXC="${EXPECT_EXC:-6}"
EXPECT_PF_ADDR="${EXPECT_PF_ADDR:-0x700000000000}"
HALT_LINE="# viFastOs x86_64: halt"
# **KT-274**: `-M q35` (ECAM qua `MCFG`) + một `virtio-net-pci` trên slirp. Một chỗ quyết định:
# mọi lần boot của runner dùng **cùng** máy + **cùng** thiết bị, trừ ca âm (k) cố ý bỏ thiết bị.
# **KT-278**: `-smp 4` — BSP (hart 0) + **ba** hart phụ (hart 1..3). Ảnh đánh thức từng hart phụ
# bằng `INIT`+`SIPI` **tuần tự**; runner không có ca âm "1 hart" vì ảnh **đòi** mask `0xf` online
# (TAP 18) — thiếu `-smp 4` thì QEMU chỉ có hart 0 và TAP 18 ĐỎ (đó là hành vi đúng, không phải
# ca âm riêng).
# **KT-323** — **một chỗ quyết định** cho model CPU: biến `V2_X64_CPU`, mặc định `qemu64` (model
# QEMU chọn cho `-M q35` khi không có `-cpu`; giữ nguyên để mọi số đo cũ **tái lập được** —
# AGENTS §6.3). `V2_X64_CPU=max` là **tuỳ chọn**: tập tính năng rộng nhất (AVX, x2APIC, nhiều
# MSR…) mà kernel **chưa từng** boot trên đó. Mọi lần boot của runner — boot thường **và** ba ca
# âm (b)(k)(o) — dùng **cùng** model; nếu ca âm chạy model khác thì nó không còn là "cùng ảnh,
# cùng máy". Model đã dùng in ở dòng `# infra:`.
X64_CPU="${V2_X64_CPU:-qemu64}"
QEMU_MACHINE=(-M q35 -cpu "$X64_CPU" -m 128M -nographic -no-reboot -smp 4)
QEMU_NET=(-netdev user,id=n0 -device virtio-net-pci,netdev=n0)

# Ngân sách riêng cho boot **không mạng**: ảnh dừng ở TAP 16 đỏ (`cli; hlt`) nên QEMU **không**
# tự thoát; 10 s là dư cho phần in (đo được ~2 s) mà không phí 20 s như boot thường.
NONET_TIMEOUT_DS=100
# Ngân sách cho boot **không đĩa**: ảnh chạy hết net + SMP + preemption + tác vụ ring 3 rồi
# mới tới TAP 25 đỏ (`cli; hlt`) — đo được ~4 s, 15 s là dư mà không phí 20 s như boot thường.
NODISK_TIMEOUT_DS=150
# 24 byte multiboot2 header (magic, arch=0, len=24, checksum, end tag {0,0,8}) — hex little-endian.
MB2_HEX="d65052e8000000001800000012afad170000000008000000"
# 16 byte đầu của PVH note: namesz=4, descsz=4, type=18, "Xen\0".
PVH_NOTE_HEX="04000000040000001200000058656e00"

case "${1:-}" in
'' | *[!0-9]*) ;;
*) N_BOOT="$1" ;;
esac

export PATH="$HOME/.cargo/bin:/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin:$PATH"

die() {
    echo "run-x86_64.sh: $*" >&2
    exit 1
}

mkdir -p "$LOGDIR" 2>/dev/null || true

# =============================================================================================
# **KT-414** + **KT-461** — đường boot **thứ ba**: firmware **UEFI** (OVMF) + boot stub
# `boot/uefi-x86_64`.
#
# `--firmware uefi` **KHÔNG** đổi đường `-kernel` (mặc định giữ nguyên từng byte): nó chạy bộ ca
# của boot stub UEFI (1 ca xanh kernel + 1 ca âm checksum + 8 ca âm bảng nhớ + 3 đỏ-trước) rồi
# kiểm thêm trên log **thật** của QEMU:
#   - **KT-461**: stub nạp `\EFI\VIFAST\KERNEL.ELF` (`EM_X86_64`, entry `0x400000`), đặt
#     `UefiHandoffV1` trên trang **reserved**, `ExitBootServices`, rồi nhảy **sysv64** `e_entry`
#     (`rdi = handoff_pa`); kernel in `# uefi kernel: … pg=1 lme=1 long=1` +
#     `# uefi kernel: source=uefi n_ram=… rsdp=0x… ok=1` và thoát QEMU rc 35;
#   - ca âm checksum hỏng **sau** verify của stub ⇒ kernel fail-closed `bad-checksum` (rc 69);
#   - `# bootinfo: v=1 arch=x86_64 source=uefi …` — `BootSource::Uefi` của kernel (D2-260), in
#     **nguyên văn** bằng `BootInfo::write_log` (không phải chuỗi chép ở boot stub);
#   - `rsdp_pa`/`dtb_pa` trong bản ghi bàn giao + **bất biến reserved/copy** trang bàn giao;
#   - ca âm **bảng nhớ hỏng** (`no-usable`: bảng nhớ hợp lệ theo UEFI nhưng không còn RAM usable)
#     phải fail-closed `missing-memory` và **không** gọi `ExitBootServices`.
# Lead nối cờ này vào `bin/**` (D2-253/254 — sub-agent không sửa `bin/`).
# =============================================================================================
run_firmware_uefi() {
    local uefi="$V2_ROOT/boot/uefi-x86_64/run.sh"
    local ulog="$V2_ROOT/boot/uefi-x86_64/logs"
    local log="$LOGDIR/uefi-selftest.log" rc=0 bad=0 pos neg
    [ -f "$uefi" ] || die "không thấy boot stub UEFI: $uefi"
    echo "# firmware=uefi (OVMF) — boot stub boot/uefi-x86_64; đường -kernel KHÔNG đổi"
    if ! bash "$uefi" --all-cases >"$log" 2>&1; then
        rc=1
    fi
    tail -n 14 "$log"
    if [ "$rc" -ne 0 ]; then
        echo "not ok 1 - firmware uefi: selftest ĐỎ (xem $log)"
        return 1
    fi
    echo "ok 1 - firmware uefi: 1 xanh kernel + 1 âm checksum kernel + 8 âm bảng nhớ + 3 đỏ-trước (log $log)"
    # Bằng chứng `BootSource::Uefi` (D2-260) trên log **thật** của ca xanh.
    pos="$ulog/positive/serial.log"
    if [ ! -f "$pos" ]; then
        echo "not ok 2 - firmware uefi: không có log ca xanh ($pos)"
        return 1
    fi
    # **KT-461** — ca xanh phải **nạp kernel thật** rồi nhảy `e_entry` `sysv64`, không chỉ EBS.
    grep -qE '^# uefi: elf path=\\EFI\\VIFAST\\KERNEL.ELF machine=x86_64 entry=0x400000 segments=[0-9]+ load_pa=0x400000' "$pos" || {
        echo "not ok 2 - firmware uefi: thiếu bằng chứng nạp KERNEL.ELF (EM_X86_64, entry 0x400000)"
        bad=1
    }
    grep -qE '^# uefi: handoff page pa=0x[0-9a-f]+ pages=1 type=reserved' "$pos" || {
        echo "not ok 2 - firmware uefi: thiếu trang reserved cho handoff"
        bad=1
    }
    grep -qE '^# uefi kernel: entry=sysv64 handoff_pa=0x[0-9a-f]+ .* pg=1 lme=1 long=1' "$pos" || {
        echo "not ok 2 - firmware uefi: kernel không chứng minh Long Mode + entry sysv64"
        bad=1
    }
    grep -qE '^# uefi kernel: source=uefi n_ram=[0-9]+ rsdp=0x[0-9a-f]+ ok=1' "$pos" || {
        echo "not ok 2 - firmware uefi: kernel thiếu dòng '# uefi kernel: source=uefi … ok=1'"
        bad=1
    }
    if ! grep -qaE '^# uefi: jump entry=0x400000 handoff_pa=0x[0-9a-f]+ abi=sysv64 mode=long64' "$ulog/positive/debug.log" 2>/dev/null; then
        echo "not ok 2 - firmware uefi: debugcon thiếu dòng jump sysv64 vào e_entry"
        bad=1
    fi
    # **KT-461 ca âm** — checksum hỏng **sau** verify của stub ⇒ kernel fail-closed, không ok=1.
    cor="$ulog/neg-corrupt-checksum/serial.log"
    if [ ! -f "$cor" ]; then
        echo "not ok 3 - firmware uefi: không có log ca âm checksum ($cor)"
        bad=1
    else
        grep -qE '^# uefi kernel: fail-closed err=bad-checksum ok=0' "$cor" || {
            echo "not ok 3 - firmware uefi: kernel vẫn nhận bản ghi checksum hỏng"
            bad=1
        }
        if grep -qE '^# uefi kernel: source=uefi .* ok=1' "$cor"; then
            echo "not ok 3 - firmware uefi: ca âm checksum lại in ok=1"
            bad=1
        fi
    fi
    # Log serial QEMU kết thúc dòng bằng CRLF ⇒ **không** neo `$` (sẽ trượt vì `\r`).
    grep -qE '^# bootinfo: v=1 arch=x86_64 source=uefi n_harts=1 boot_hart=0' "$pos" || {
        echo "not ok 2 - firmware uefi: thiếu '# bootinfo: v=1 arch=x86_64 source=uefi …'"
        bad=1
    }
    grep -qE '^# uefi: handoff .* rsdp_pa=0x[0-9a-f]+ dtb_pa=0x[0-9a-f]+ ' "$pos" || {
        echo "not ok 2 - firmware uefi: thiếu 'rsdp_pa'/'dtb_pa' trong dòng handoff"
        bad=1
    }
    grep -qE '^# uefi: handoff reserved pa=0x[0-9a-f]+ bytes=352 pages=[0-9]+ invariant=kernel-must-reserve-or-copy' "$pos" || {
        echo "not ok 2 - firmware uefi: thiếu bất biến reserved/copy trang bàn giao"
        bad=1
    }
    # Ca âm **bảng nhớ hỏng** phải fail-closed và **không** gọi `ExitBootServices`.
    neg="$ulog/neg-no-usable/serial.log"
    if [ ! -f "$neg" ]; then
        echo "not ok 2 - firmware uefi: không có log ca âm no-usable ($neg)"
        bad=1
    else
        grep -qE '^# uefi: fail-closed err=missing-memory ' "$neg" || {
            echo "not ok 2 - firmware uefi: ca âm no-usable không fail-closed missing-memory"
            bad=1
        }
        if grep -q '# uefi: exitbootservices=attempt' "$neg"; then
            echo "not ok 2 - firmware uefi: ca âm vẫn gọi ExitBootServices"
            bad=1
        fi
    fi
    [ "$bad" -eq 0 ] || return 1
    echo "ok 2 - firmware uefi: KT-461 nạp kernel + jump sysv64 + Long Mode ok=1 + ca âm bad-checksum; '# bootinfo: … source=uefi' + reserved/copy + ca âm bảng nhớ fail-closed"
    # ---------------------------------------------------------------- **Q-9**: boot tới shell
    # Ca thứ ba: OVMF nạp **ảnh sản phẩm-shell** (`product-shell`), `ExitBootServices`, **hạ**
    # Long Mode → protected mode 32-bit (`CR0.PG=0`, `EFER.LME=0`) rồi `_start` thật → `shell>`
    # + kịch bản `help/echo/ps/exit` của **khách** → halt sạch (rc 0). Mức "sản phẩm", không
    # phải selftest stub.
    local plog="$LOGDIR/uefi-product.log" prc=0
    if ! bash "$uefi" --product >"$plog" 2>&1; then prc=1; fi
    tail -n 3 "$plog"
    if [ "$prc" -ne 0 ]; then
        echo "not ok 3 - firmware uefi: ca product ĐỎ (xem $plog)"
        return 1
    fi
    local ps="$ulog/product/serial.log" prcfile
    if [ ! -f "$ps" ]; then
        echo "not ok 3 - firmware uefi: không có log ca product ($ps)"
        return 1
    fi
    bad=0
    prcfile="$(cat "$ulog/product/rc" 2>/dev/null)"
    [ "$prcfile" = 0 ] || {
        echo "not ok 3 - firmware uefi: rc ca product = ${prcfile:-?} (0 = halt sạch)"
        bad=1
    }
    grep -qE '^# uefi: elf path=\\EFI\\VIFAST\\KERNEL\.ELF machine=x86_64 entry=0x[0-9a-f]+' "$ps" || {
        echo "not ok 3 - firmware uefi: stub không nạp KERNEL.ELF (x86_64)"
        bad=1
    }
    if ! grep -qaE '^# uefi: jump entry=0x[0-9a-f]+ handoff_pa=0x[0-9a-f]+ abi=multiboot2-32 mode=protected32 cr0_pg=0' "$ulog/product/debug.log" 2>/dev/null; then
        echo "not ok 3 - firmware uefi: debugcon thiếu dòng hạ protected mode 32-bit"
        bad=1
    fi
    grep -qE '^# bootinfo: v=1 arch=x86_64 source=uefi n_harts=1 boot_hart=0' "$ps" || {
        echo "not ok 3 - firmware uefi: kernel không in '# bootinfo: … source=uefi'"
        bad=1
    }
    grep -qE '^# core: addr=0x[0-9a-f]+ size=[0-9]+ pin=[0-9]+ in_image=1' "$ps" || {
        echo "not ok 3 - firmware uefi: thiếu '# core:' của đường sản phẩm"
        bad=1
    }
    grep -qE '^# shell: up cmds=' "$ps" || {
        echo "not ok 3 - firmware uefi: shell không lên ('# shell: up cmds=')"
        bad=1
    }
    grep -qE '^shell>' "$ps" || {
        echo "not ok 3 - firmware uefi: thiếu prompt 'shell>'"
        bad=1
    }
    grep -qE '^# shell: help cmds=[0-9]+' "$ps" || {
        echo "not ok 3 - firmware uefi: shell không xử lý 'help'"
        bad=1
    }
    grep -qE '^# shell: echo KT406' "$ps" || {
        echo "not ok 3 - firmware uefi: shell không xử lý 'echo KT406'"
        bad=1
    }
    grep -qE '^# shell: ps n=[0-9]+' "$ps" || {
        echo "not ok 3 - firmware uefi: shell không xử lý 'ps'"
        bad=1
    }
    grep -qE '^# shell: exit code=0' "$ps" || {
        echo "not ok 3 - firmware uefi: shell không thoát sạch ('# shell: exit code=0')"
        bad=1
    }
    if grep -qE '^# shell fail:' "$ps"; then
        echo "not ok 3 - firmware uefi: log có '# shell fail:' (đường shell hỏng)"
        bad=1
    fi
    [ "$(grep -cE '^# viFastOs x86_64: halt' "$ps")" = 1 ] || {
        echo "not ok 3 - firmware uefi: thiếu/không đúng một dòng halt"
        bad=1
    }
    [ "$bad" -eq 0 ] || return 1
    echo "ok 3 - firmware uefi: **boot tới shell** qua OVMF (ảnh sản phẩm): elf x86_64 → handoff reserved → EBS → protected mode 32-bit → _start → '# bootinfo: … source=uefi' → '# shell: up' → help/echo/ps/exit → halt rc 0"
    return 0
}

case "${1:-}" in
--firmware)
    [ "${2:-}" = "uefi" ] || die "--firmware chỉ nhận 'uefi' (nhận '${2:-}')"
    run_firmware_uefi
    exit $?
    ;;
esac

# ---------------------------------------------------------------- objdump (nhiều nguồn)
# macOS không có `llvm-objdump` trong PATH mặc định; `llvm-tools` của rustup thì có. Thử lần lượt
# và **fail-closed** nếu không có cái nào (không bỏ qua kiểm ELF).
find_objdump() {
    local c
    for c in llvm-objdump rust-objdump; do
        if command -v "$c" >/dev/null 2>&1; then
            command -v "$c"
            return 0
        fi
    done
    local sysroot host
    sysroot="$(rustc --print sysroot 2>/dev/null || true)"
    host="$(rustc -vV 2>/dev/null | sed -n 's/^host: //p')"
    if [ -n "$sysroot" ] && [ -n "$host" ] && [ -x "$sysroot/lib/rustlib/$host/bin/llvm-objdump" ]; then
        echo "$sysroot/lib/rustlib/$host/bin/llvm-objdump"
        return 0
    fi
    if command -v xcrun >/dev/null 2>&1; then
        c="$(xcrun --find llvm-objdump 2>/dev/null || true)"
        if [ -n "$c" ] && [ -x "$c" ]; then
            echo "$c"
            return 0
        fi
    fi
    if command -v objdump >/dev/null 2>&1; then
        command -v objdump
        return 0
    fi
    return 1
}

# `section_hex <img> <section> <nbytes>` — in hex (không dấu cách) của `nbytes` đầu section.
#
# Dùng `objdump -s` (không cần file offset). Định dạng thật của llvm-objdump:
#
#     <blank>
#     <path>:\tfile format elf64-x86-64
#     Contents of section .text:
#      100000 d65052e8 00000000 18000000 12afad17  .PR.............
#
# nên **chỉ** lấy dòng có cột 1 là địa chỉ hex, và **chỉ** lấy cột 2..5 khớp đúng 8 chữ số hex —
# cột ASCII cuối dòng (`.PR....`) không được lọt vào. Dòng cuối section có thể chỉ 1–3 word.
section_hex() {
    local img="$1" sec="$2" nbytes="$3" want words
    want=$((nbytes * 2))
    words="$("$OBJDUMP" -s -j "$sec" "$img" 2>/dev/null |
        awk '$1 ~ /^[0-9a-f]+$/ {
                 for (i = 2; i <= 5 && i <= NF; i++)
                     if ($i ~ /^[0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f]$/)
                         printf "%s", $i
             }')"
    printf '%s' "$words" | cut -c1-"$want"
}

# ---------------------------------------------------------------- kiểm ELF (T-objdump)
# `check_elf <image>`: 0 ⇔ mọi kiểm ELF xanh. In lý do đỏ ra stdout (dòng `#`).
check_elf() {
    local img="$1" bad=0
    local hdr text_vma text_type start sym_start mb pvh note_type tramp_start tramp_end

    hdr="$("$OBJDUMP" -h "$img" 2>/dev/null)" || {
        echo "# không đọc được header ELF bằng $OBJDUMP"
        return 1
    }
    text_vma="$(printf '%s\n' "$hdr" | awk '$2==".text"{print $4}')"
    text_type="$(printf '%s\n' "$hdr" | awk '$2==".text"{print $5}')"

    if [ -z "$text_vma" ]; then
        echo "# không thấy section .text"
        bad=1
    elif [ "$((0x$text_vma))" != "$((EXPECT_TEXT_VMA))" ]; then
        echo "# .text VMA=$text_vma, cần $EXPECT_TEXT_VMA"
        bad=1
    elif [ "$text_type" != "TEXT" ]; then
        echo "# .text type=$text_type, cần TEXT"
        bad=1
    fi

    # Entry: `objdump -f` phải bằng **địa chỉ symbol `_start`** (linker script đặt `ENTRY(_start)`).
    start="$("$OBJDUMP" -f "$img" 2>/dev/null | sed -n 's/^start address: 0x0*\([0-9a-fA-F]*\)$/\1/p')"
    sym_start="$("$OBJDUMP" -t "$img" 2>/dev/null | awk '$NF=="_start"{print $1}')"
    if [ -z "$start" ]; then
        echo "# không đọc được start address"
        bad=1
    elif [ -z "$sym_start" ]; then
        echo "# không thấy symbol _start"
        bad=1
    elif [ "$((0x$start))" != "$((0x$sym_start))" ]; then
        echo "# entry=0x$start, _start=0x$sym_start — entry phải trỏ đúng _start"
        bad=1
    fi

    # Multiboot2 header: 24 byte đầu `.text` (linker đặt `.multiboot` trước `.text.entry`).
    mb="$(section_hex "$img" .text 24)"
    if [ "$mb" != "$MB2_HEX" ]; then
        echo "# multiboot2 header sai: '$mb', cần '$MB2_HEX'"
        bad=1
    fi

    # PVH note: section riêng + desc (4 byte) == `_start` (32-bit).
    note_type="$(printf '%s\n' "$hdr" | awk '$2==".note.Xen"{print $5}')"
    if [ -z "$note_type" ]; then
        echo "# không thấy section .note.Xen (đường boot PVH của QEMU)"
        bad=1
    else
        pvh="$(section_hex "$img" .note.Xen 20)"
        if [ "${pvh%????????}" != "$PVH_NOTE_HEX" ]; then
            echo "# PVH note header sai: '${pvh%????????}', cần '$PVH_NOTE_HEX'"
            bad=1
        fi
        local desc want_le
        desc="${pvh#????????????????????????????????}" # 16 byte đầu = 32 hex
        # Desc là **little-endian** (4 byte) ⇒ so chuỗi hex với bản LE của `_start`, không đổi
        # sang số (đổi sang số sẽ đọc ngược byte và báo đỏ giả).
        want_le="$(printf '%08x' "$((0x$sym_start))" | sed 's/\(..\)\(..\)\(..\)\(..\)/\4\3\2\1/')"
        if [ "${#pvh}" -ne 40 ]; then
            echo "# PVH note chỉ đọc được ${#pvh} hex (cần 40) — section hỏng?"
            bad=1
        elif [ "$desc" != "$want_le" ]; then
            echo "# PVH note entry(LE)=$desc, _start(LE)=$want_le — note phải trỏ đúng _start"
            bad=1
        fi
    fi
    # QEMU chỉ đọc note trong **PT_NOTE**; section có mà không có segment là im lặng không boot.
    if ! "$OBJDUMP" -p "$img" 2>/dev/null | grep -q '^ *NOTE '; then
        echo "# không có PT_NOTE segment (QEMU không thấy PVH note)"
        bad=1
    fi

    # **KT-276** — trang trampoline SMP: `__trampoline_start` phải **64 KiB-aligned** (điều kiện
    # để `offset label` 16-bit trong đoạn real mode bằng đúng offset trong trang) và trang phải
    # đúng **4 KiB** (một trang SIPI). Sai một trong hai ⇒ hart phụ chạy vào rác.
    tramp_start="$("$OBJDUMP" -t "$img" 2>/dev/null | awk '$NF=="__trampoline_start"{print $1; exit}')"
    tramp_end="$("$OBJDUMP" -t "$img" 2>/dev/null | awk '$NF=="__trampoline_end"{print $1; exit}')"
    if [ -z "$tramp_start" ] || [ -z "$tramp_end" ]; then
        echo "# không thấy __trampoline_start/__trampoline_end (trang trampoline SMP)"
        bad=1
    elif [ "$((0x$tramp_start % 0x10000))" -ne 0 ]; then
        echo "# __trampoline_start=0x$tramp_start không 64 KiB-aligned (offset 16-bit real mode sẽ sai)"
        bad=1
    elif [ "$((0x$tramp_end - 0x$tramp_start))" -ne 4096 ]; then
        echo "# trang trampoline $((0x$tramp_end - 0x$tramp_start)) byte, cần 4096"
        bad=1
    fi
    return "$bad"
}

# ---------------------------------------------------------------- kiểm dòng `# umode:` (KT-270)
# **Bằng chứng U-mode**: đúng **một** dòng `# umode: ring3 ran nr=<n> ret=<v>` — nó chỉ được in
# khi handler `int 0x80` **thật sự** đọc được số hiệu syscall từ `rax` của ring 3 và trả kết quả
# qua `rdx` (quy ước `[calling.x86_64]`). Ảnh chỉ chạy CPL0 (không `iretq` xuống ring 3) sẽ
# **không** có dòng này ⇒ ĐỎ, dù TAP 1..11 vẫn xanh.
check_umode() {
    local log="$1" bad=0 n
    n="$(grep -cE '^# umode: ring3 ran nr=[0-9]+ ret=[0-9]+$' "$log" || true)"
    if [ "${n:-0}" -ne 1 ]; then
        echo "# dòng '# umode: ring3 ran nr=<n> ret=<v>' xuất hiện ${n:-0} lần, cần đúng 1"
        bad=1
    fi
    # `DebugPutStr` = syscall 12; `ret` phải > 0 (số byte chuỗi user đã in).
    grep -Eq '^# umode: ring3 ran nr=12 ret=[1-9][0-9]*$' "$log" || {
        echo "# dòng '# umode: ring3 ran nr=12 ret=<len>' không đúng (nr phải 12, ret > 0)"
        bad=1
    }
    return "$bad"
}

# ------------------------------------------------- kiểm ELF probe CPL3 (KT-432b, D2-296)
# **Mốc 1 parity x86_64**: **một** ELF người dùng (nhúng trong ảnh kiểm) được `userload` nạp vào
# `VSpace` **riêng** — 2 trang ảnh + **một** trang stack — rồi `iretq` xuống CPL3 với **ba**
# syscall (`DebugPutStr`, `ClockRead`, `Exit`). Bằng chứng **kernel-side** (không tin lời CPL3):
#
#   - `# umode: elf load src=image entry=0x70400000 … neg_magic=2 neg_machine=20 neg_empty=1 ok=1`
#     — **ba ca âm ELF** (magic hỏng / sai `e_machine` / rỗng) bị **cùng** loader từ chối với mã
#     `ElfError` **có tên**: `BadMagic` 2, `WrongMachine` 20, `TooSmall` 1;
#   - `# umode: exec entry=0x70400000 bytes=… segs=… clock=… ok=1` — entry **đúng** VA liên kết
#     (`Program::at` trong `build.rs`) và các số là **đo** được;
#   - `# umode: exec probe … syscalls>=4 puts>=2 clock1>0 clock2>=clock1 exit=0 exit_seen=1
#     bad_entry=0 user_cs=1 state=Inactive` — `puts` do kernel đếm `DebugPutStr` trả `value ==
#     len`; `clock1/clock2` do kernel giữ (`SyscallEnv::now_ns` — PIT kênh 2); `state` đọc từ
#     `Machine` sau `Exit`; `user_cs=1` ⇔ **mọi** `int 0x80` có `cs` = `USER_CS` (0x23) **đo từ
#     frame CPU** + `rip` trong cửa sổ mã probe;
#   - nhãn TAP **44** **nguyên văn**.
#
# Xoá/sửa **một** trong các dòng ấy ⇒ ĐỎ dù số `ok` vẫn đủ (cùng khuôn `check_umode`/`check_core`).
check_elfprobe() {
    local log="$1" bad=0 n line puts clock1 clock2 syscalls
    # (1) Dòng nạp — đúng **một**, entry = VA liên kết, ba mã ca âm đúng.
    n="$(grep -cE '^# umode: elf load src=image entry=0x70400000 bytes=[1-9][0-9]* ' "$log" || true)"
    if [ "${n:-0}" -ne 1 ]; then
        echo "# dòng '# umode: elf load src=image entry=0x70400000 …' xuất hiện ${n:-0} lần, cần đúng 1"
        bad=1
    fi
    line="$(grep -E '^# umode: elf load src=image entry=0x70400000 ' "$log" || true)"
    for want in "neg_magic=2" "neg_machine=20" "neg_empty=1" "ok=1"; do
        case "$line" in
            *"$want"*) ;;
            *)
                echo "# dòng '# umode: elf load' không có '$want' (KT-432b: ca âm ELF phải bị từ chối đúng mã)"
                bad=1
                ;;
        esac
    done
    printf '%s\n' "$line" | grep -qE ' segs=[1-9][0-9]* pages=[1-9][0-9]* stack=0x[0-9a-f]+\+4096 ' || {
        echo "# dòng '# umode: elf load' thiếu 'segs>=1 pages>=1 stack=0x…+4096' ($line)"
        bad=1
    }
    # (2) Cửa vào CPL3 — `cs`/`ss` **của ảnh** (đo ở `iretq`), không tự khai trong chương trình.
    n="$(grep -cE '^# umode: exec iretq entry=0x70400000 sp=0x[0-9a-f]+ cs=0x23 ss=0x1b ' "$log" || true)"
    if [ "${n:-0}" -ne 1 ]; then
        echo "# dòng '# umode: exec iretq entry=0x70400000 … cs=0x23 ss=0x1b …' xuất hiện ${n:-0} lần, cần đúng 1"
        bad=1
    fi
    # (3) Bằng chứng sau `Exit`: entry/bytes/segs/clock + `ok=1`.
    n="$(grep -cE '^# umode: exec entry=0x70400000 bytes=[1-9][0-9]* segs=[1-9][0-9]* clock=[1-9][0-9]* ok=1$' "$log" || true)"
    if [ "${n:-0}" -ne 1 ]; then
        echo "# dòng '# umode: exec entry=0x70400000 bytes=… segs=… clock=… ok=1' xuất hiện ${n:-0} lần, cần đúng 1"
        bad=1
    fi
    # (4) Số đo từng syscall — `puts`/`clock`/`exit`/`state` do **kernel** giữ.
    line="$(grep -E '^# umode: exec probe ' "$log" || true)"
    n="$(grep -cE '^# umode: exec probe ' "$log" || true)"
    if [ "${n:-0}" -ne 1 ]; then
        echo "# dòng '# umode: exec probe …' xuất hiện ${n:-0} lần, cần đúng 1"
        bad=1
    fi
    puts="$(printf '%s\n' "$line" | sed -n 's/.* puts=\([0-9][0-9]*\) .*/\1/p')"
    clock1="$(printf '%s\n' "$line" | sed -n 's/.* clock1=\([0-9][0-9]*\) .*/\1/p')"
    clock2="$(printf '%s\n' "$line" | sed -n 's/.* clock2=\([0-9][0-9]*\) .*/\1/p')"
    syscalls="$(printf '%s\n' "$line" | sed -n 's/.* syscalls=\([0-9][0-9]*\) .*/\1/p')"
    if [ -z "$puts" ] || [ "$puts" -lt 2 ]; then
        echo "# dòng '# umode: exec probe' có puts='${puts:-none}', cần ≥ 2 (DebugPutStr từ CPL3)"
        bad=1
    fi
    if [ -z "$clock1" ] || [ "$clock1" -eq 0 ]; then
        echo "# dòng '# umode: exec probe' có clock1='${clock1:-none}', cần > 0 (ClockRead)"
        bad=1
    fi
    if [ -z "$clock2" ] || [ -z "$clock1" ] || [ "$clock2" -lt "$clock1" ]; then
        echo "# dòng '# umode: exec probe' có clock2='${clock2:-none}' < clock1='${clock1:-none}' (đồng hồ lùi)"
        bad=1
    fi
    if [ -z "$syscalls" ] || [ "$syscalls" -lt 4 ]; then
        echo "# dòng '# umode: exec probe' có syscalls='${syscalls:-none}', cần ≥ 4 (2 puts + 2 clock + exit)"
        bad=1
    fi
    for want in "exit=0" "exit_seen=1" "bad_entry=0" "user_cs=1" "state=Inactive" \
        "neg_magic=2" "neg_machine=20" "neg_empty=1"; do
        case "$line" in
            *"$want"*) ;;
            *)
                echo "# dòng '# umode: exec probe' không có '$want'"
                bad=1
                ;;
        esac
    done
    # (5) Nhãn TAP cuối phải **đích danh** (một `ok 44` cùng số nhưng nhãn khác ⇒ ĐỎ).
    n="$(grep -Fxc 'ok 44 - umode: elf exec (DebugPutStr+Clock+Exit)' "$log" || true)"
    if [ "${n:-0}" -ne 1 ]; then
        echo "# dòng 'ok 44 - umode: elf exec (DebugPutStr+Clock+Exit)' xuất hiện ${n:-0} lần, cần đúng 1"
        bad=1
    fi
    return "$bad"
}

# ------------------------------------------------------- kiểm pha ramdisk (KT-452, mốc 2a)
# **Bằng chứng kernel-side** của mốc 2a parity x86_64 (`D2-314`): "ramdisk" = bảng tĩnh
# `{tên, bytes}` với **hai** chương trình trong ảnh (`vifast-kbin-x86_64/src/ramdisk.rs`), và
# đường shell có lệnh `run <tên>` chọn chương trình. Bằng chứng gồm năm nhóm, mọi số đọc từ log
# (không hard-code số đo):
#
#   `# umode: ramdisk load name=hi entry=0x70800000 bytes=… base=… end=… segs=… elf_pages=…
#    stack_pages=1 stack_top=0x70810000 stack=0x7080f000+4096 … ok=1`
#       chương trình **thứ hai** được nạp **thật** bằng `userload` (cùng loader với K5/probe):
#       entry đúng VA liên kết, `elf_pages`/`stack_pages` > 0.
#   `# umode: ramdisk table entries=2 names=hello,hi hello_bytes=… hi_bytes=… hello_pages=…
#    hi_pages=… … ok=1`
#       bảng có **đúng hai** mục và **cả hai** đã nạp thật (`bytes` > 0, `pages` > 0). Một
#       chương trình thì "chọn theo tên" chỉ là đường duy nhất đổi nhãn — đúng thứ `KT-452` đóng.
#   `shellpath> run hello` / `shellpath> run hi`
#       lệnh `run` **đi qua vòng lệnh của đường shell** (echo trước khi thực thi): nếu ảnh tự chạy
#       ELF mà không có vòng lệnh thì hai dòng này không tồn tại.
#   `# umode: ramdisk run name=nosuch ok=0 err=NoSuchProgram`
#       ca âm **có tên**: tên không có trong bảng ⇒ lỗi **có mã**, **không** PANIC (dòng `PANIC`
#       bị `check_log` chặn toàn cục). Đây là khác biệt giữa "từ chối có tên" và "halt".
#   `# umode: ramdisk run name=hi bytes=… pages=… entry=0x70800000 exit=0 puts=… clock1=…
#    clock2=… tcb=… state=Inactive frames_left=… ok=1`
#       chương trình **thứ hai** chạy thật ở CPL3: `exit=0`, `puts` ≥ 2 (kernel đếm từ kết quả
#       `dispatch`, không tin lời CPL3), `clock1` > 0 và `clock2` ≥ `clock1`, `state=Inactive`
#       (kernel đọc `Machine`) — tức đã **quay lại** chuỗi kiểm sau `Exit`, không halt cả máy.
#
# TAP 45 vẫn có thể `ok` nếu ảnh tự khai — năm nhóm dòng này (kernel đọc `dispatch`/`Machine`) là
# thứ không được thiếu.
check_ramdisk() {
    local log="$1" bad=0 n line puts clock1 clock2
    n="$(grep -cE '^# umode: ramdisk load name=hi entry=0x70800000 ' "$log" || true)"
    if [ "${n:-0}" -ne 1 ]; then
        echo "# dòng '# umode: ramdisk load name=hi entry=0x70800000 …' xuất hiện ${n:-0} lần, cần đúng 1 (KT-452)"
        bad=1
    fi
    line="$(grep -E '^# umode: ramdisk load name=hi ' "$log" || true)"
    for want in "stack_pages=1" "stack_top=0x70810000" "ok=1"; do
        case "$line" in
            *"$want"*) ;;
            *)
                echo "# dòng '# umode: ramdisk load name=hi' không có '$want'"
                bad=1
                ;;
        esac
    done
    printf '%s\n' "$line" | grep -qE ' segs=[1-9][0-9]* elf_pages=[1-9][0-9]* ' || {
        echo "# dòng '# umode: ramdisk load name=hi' thiếu 'segs>=1 elf_pages>=1' ($line)"
        bad=1
    }
    # Bảng **hai** chương trình đã nạp — một chương trình thì "chọn theo tên" vô nghĩa.
    n="$(grep -cE '^# umode: ramdisk table ' "$log" || true)"
    if [ "${n:-0}" -ne 1 ]; then
        echo "# dòng '# umode: ramdisk table …' xuất hiện ${n:-0} lần, cần đúng 1 (KT-452)"
        bad=1
    fi
    line="$(grep -E '^# umode: ramdisk table ' "$log" || true)"
    for want in "entries=2" "names=hello,hi" "ok=1"; do
        case "$line" in
            *"$want"*) ;;
            *)
                echo "# dòng '# umode: ramdisk table' không có '$want' (bảng phải có hai chương trình đã nạp)"
                bad=1
                ;;
        esac
    done
    for want in 'hello_bytes=[1-9][0-9]*' 'hi_bytes=[1-9][0-9]*' \
        'hello_pages=[1-9][0-9]*' 'hi_pages=[1-9][0-9]*'; do
        printf '%s\n' "$line" | grep -qE " $want( |$)" || {
            echo "# dòng '# umode: ramdisk table' thiếu '$want' (chương trình chưa nạp / bytes = 0)"
            bad=1
        }
    done
    # Lệnh `run` phải đi qua vòng lệnh của đường shell: đúng một lần mỗi dòng echo.
    for want in 'shellpath> run hello' 'shellpath> run nosuch' 'shellpath> run hi'; do
        n="$(grep -Fxc "$want" "$log" || true)"
        if [ "${n:-0}" -ne 1 ]; then
            echo "# dòng '$want' xuất hiện ${n:-0} lần, cần đúng 1 (lệnh run của đường shell)"
            bad=1
        fi
    done
    # Ca âm **có tên** — không PANIC, có mã lỗi.
    n="$(grep -cE '^# umode: ramdisk run name=nosuch ok=0 err=NoSuchProgram$' "$log" || true)"
    if [ "${n:-0}" -ne 1 ]; then
        echo "# dòng '# umode: ramdisk run name=nosuch ok=0 err=NoSuchProgram' xuất hiện ${n:-0} lần, cần đúng 1 (ca âm có tên)"
        bad=1
    fi
    # Chương trình **thứ hai** (`hi`) chạy sạch ở CPL3 — số đo kernel-side.
    n="$(grep -cE '^# umode: ramdisk run name=hi bytes=[1-9][0-9]* pages=[1-9][0-9]* ' "$log" || true)"
    if [ "${n:-0}" -ne 1 ]; then
        echo "# dòng '# umode: ramdisk run name=hi bytes=… pages=…' xuất hiện ${n:-0} lần, cần đúng 1"
        bad=1
    fi
    line="$(grep -E '^# umode: ramdisk run name=hi ' "$log" || true)"
    for want in "exit=0" "state=Inactive" "ok=1"; do
        case "$line" in
            *"$want"*) ;;
            *)
                echo "# dòng '# umode: ramdisk run name=hi' không có '$want'"
                bad=1
                ;;
        esac
    done
    puts="$(printf '%s\n' "$line" | sed -n 's/.* puts=\([0-9][0-9]*\) .*/\1/p')"
    clock1="$(printf '%s\n' "$line" | sed -n 's/.* clock1=\([0-9][0-9]*\) .*/\1/p')"
    clock2="$(printf '%s\n' "$line" | sed -n 's/.* clock2=\([0-9][0-9]*\) .*/\1/p')"
    if [ -z "$puts" ] || [ "$puts" -lt 2 ]; then
        echo "# dòng '# umode: ramdisk run name=hi' có puts='${puts:-none}', cần ≥ 2 (DebugPutStr từ CPL3)"
        bad=1
    fi
    if [ -z "$clock1" ] || [ "$clock1" -eq 0 ]; then
        echo "# dòng '# umode: ramdisk run name=hi' có clock1='${clock1:-none}', cần > 0 (ClockRead)"
        bad=1
    fi
    if [ -z "$clock2" ] || [ -z "$clock1" ] || [ "$clock2" -lt "$clock1" ]; then
        echo "# dòng '# umode: ramdisk run name=hi' có clock2='${clock2:-none}' < clock1='${clock1:-none}' (đồng hồ lùi)"
        bad=1
    fi
    # Dòng tổng của vòng lệnh: **cả hai** chương trình đã chạy + một ca âm có tên + chuỗi trước xanh.
    line="$(grep -E '^# umode: ramdisk summary ' "$log" || true)"
    n="$(grep -cE '^# umode: ramdisk summary ' "$log" || true)"
    if [ "${n:-0}" -ne 1 ]; then
        echo "# dòng '# umode: ramdisk summary …' xuất hiện ${n:-0} lần, cần đúng 1"
        bad=1
    fi
    for want in 'runs=[2-9][0-9]*' 'neg=[1-9][0-9]*' 'table=1' 'chain=1'; do
        printf '%s\n' "$line" | grep -qE " $want( |$)" || {
            echo "# dòng '# umode: ramdisk summary' thiếu '$want'"
            bad=1
        }
    done
    # Nhãn TAP cuối phải **đích danh** (một `ok 45` cùng số nhưng nhãn khác ⇒ ĐỎ).
    n="$(grep -Fxc 'ok 45 - umode: ramdisk run' "$log" || true)"
    if [ "${n:-0}" -ne 1 ]; then
        echo "# dòng 'ok 45 - umode: ramdisk run' xuất hiện ${n:-0} lần, cần đúng 1"
        bad=1
    fi
    return "$bad"
}

# ---------------------------------- kiểm mốc 2b: TCB riêng + shell resume (KT-459, `D2-318`)
# **Bằng chứng kernel-side** (mọi số đọc từ log, không hard-code số đo):
#
#   `# run2b: setup tasks=2 run_tcb=<id> core_tcb=<id> distinct=1 cs_slots=8 … map_calls=0 … ok=1`
#       TCB **riêng** của tác vụ `run` được cấp bằng `Untyped.Retype` + `Tcb.Configure(cspace?)`
#       trên **CSpace riêng** (`cs_slots=8`, `map_calls=0` — không dựng `VSpace` thứ hai) và
#       `distinct=1` ⇔ `run_tcb != core_tcb` (không mượn TCB pha core/probe).
#   `# run2b: neg tcb arena=256 need=512 err=NotEnoughMemory code=9 named=1 panic=0`
#       ca âm **có tên**: Untyped nhỏ hơn TCB ⇒ `NotEnoughMemory` (mã 9) của core, **không** PANIC.
#   `# umode: ramdisk run name=hi … tcb=<id> …` với `tcb` **bằng** `run_tcb` của dòng setup
#       chương trình thật chạy trên TCB riêng — không chỉ "đã cấp một TCB rồi bỏ đó".
#   `# shell: resume after run ok=1 … prompt=1 exit_line=1 state=Inactive enters=1 … pages_reloaded=0 …`
#       shell **CPL3** sống lại sau `Exit` của `run`: kernel đếm byte `DebugPutStr` thấy prompt +
#       dòng exit, **0** trang nạp lại (không gọi `userload`, không cấp frame).
#   `# run2b: done … run_tcb=<id> core_tcb=<id> distinct=1 enters=1 pages_reloaded=0 ok=1`
#       dòng tổng **ổn định** cho runner/checker đọc; `ok=1` đòi **mọi** điều kiện trên.
#   `ok 46 - umode: run2b tcb + shell resume`
#       nhãn TAP **đích danh** (một `ok 46` cùng số nhưng nhãn khác ⇒ ĐỎ).
check_run2b() {
    local log="$1" bad=0 line n run_tcb core_tcb hi_tcb
    n="$(grep -cE '^# run2b: setup ' "$log" || true)"
    if [ "${n:-0}" -ne 1 ]; then
        echo "# dòng '# run2b: setup …' xuất hiện ${n:-0} lần, cần đúng 1 (KT-459)"
        bad=1
    fi
    line="$(grep -E '^# run2b: setup ' "$log" || true)"
    for want in "tasks=2" "cs_slots=8" "distinct=1" "map_calls=0" "ok=1"; do
        case "$line" in
            *"$want"*) ;;
            *)
                echo "# dòng '# run2b: setup' không có '$want'"
                bad=1
                ;;
        esac
    done
    run_tcb="$(printf '%s\n' "$line" | sed -n 's/.* run_tcb=\([0-9][0-9]*\) .*/\1/p')"
    core_tcb="$(printf '%s\n' "$line" | sed -n 's/.* core_tcb=\([0-9][0-9]*\) .*/\1/p')"
    if [ -z "$run_tcb" ] || [ -z "$core_tcb" ] || [ "$run_tcb" = "$core_tcb" ]; then
        echo "# run_tcb='${run_tcb:-none}' phải khác core_tcb='${core_tcb:-none}' (KT-459: không mượn TCB pha core)"
        bad=1
    fi
    # Ca âm **có tên** — `NotEnoughMemory` của core, không PANIC (dòng `PANIC` bị `check_log` chặn).
    n="$(grep -cE '^# run2b: neg tcb arena=256 need=512 err=NotEnoughMemory code=9 named=1 panic=0$' "$log" || true)"
    if [ "${n:-0}" -ne 1 ]; then
        echo "# dòng '# run2b: neg tcb … err=NotEnoughMemory … named=1 panic=0' xuất hiện ${n:-0} lần, cần đúng 1"
        bad=1
    fi
    # Chương trình **thật** của `run <tên>` phải chạy trên **đúng** TCB riêng ấy.
    hi_tcb="$(grep -E '^# umode: ramdisk run name=hi ' "$log" | sed -n 's/.* tcb=\([0-9][0-9]*\) .*/\1/p')"
    if [ -z "$hi_tcb" ] || [ -z "$run_tcb" ] || [ "$hi_tcb" != "$run_tcb" ]; then
        echo "# tcb của 'run hi' ('${hi_tcb:-none}') phải bằng run_tcb='${run_tcb:-none}' (chạy trên TCB riêng)"
        bad=1
    fi
    # Pha **resume** của shell: prompt + dòng exit do kernel đếm, 0 trang nạp lại.
    n="$(grep -cE '^# shell: resume after run ' "$log" || true)"
    if [ "${n:-0}" -ne 1 ]; then
        echo "# dòng '# shell: resume after run …' xuất hiện ${n:-0} lần, cần đúng 1 (KT-459)"
        bad=1
    fi
    line="$(grep -E '^# shell: resume after run ' "$log" || true)"
    for want in "ok=1" "exit=0" "prompt=1" "exit_line=1" "state=Inactive" "enters=1" "pages_reloaded=0"; do
        case "$line" in
            *"$want"*) ;;
            *)
                echo "# dòng '# shell: resume after run' không có '$want'"
                bad=1
                ;;
        esac
    done
    # Dòng tổng **ổn định** — `run_tcb`/`core_tcb`/`pages_reloaded`/`ok` cho runner đọc.
    n="$(grep -cE '^# run2b: done ' "$log" || true)"
    if [ "${n:-0}" -ne 1 ]; then
        echo "# dòng '# run2b: done …' xuất hiện ${n:-0} lần, cần đúng 1 (KT-459)"
        bad=1
    fi
    line="$(grep -E '^# run2b: done ' "$log" || true)"
    for want in "run_tcb=${run_tcb:-<id>}" "core_tcb=${core_tcb:-<id>}" "distinct=1" \
        "enters=1" "pages_reloaded=0" "ok=1"; do
        case "$line" in
            *"$want"*) ;;
            *)
                echo "# dòng '# run2b: done' không có '$want'"
                bad=1
                ;;
        esac
    done
    # Nhãn TAP cuối phải **đích danh**.
    n="$(grep -Fxc 'ok 46 - umode: run2b tcb + shell resume' "$log" || true)"
    if [ "${n:-0}" -ne 1 ]; then
        echo "# dòng 'ok 46 - umode: run2b tcb + shell resume' xuất hiện ${n:-0} lần, cần đúng 1 (KT-459)"
        bad=1
    fi
    return "$bad"
}

# ------------------------------------------- kiểm mốc 2c `umode: ipc2c` (KT-460 / D2-318)
# Hợp đồng TAP 47 — **tất cả** đọc từ dòng kernel in (dữ liệu CPL3 không được tin):
#
# 1. `# ipc2c: prepare proc=a|b` + `# ipc2c: prepare maps` — hai `CR3` khác nhau cho **cùng** VA
#    `0x7010_0000`, `same_va_ok=1`, `cr3_diff=1`, `frames_from_arena=0` (frame **tái dùng** của
#    shell/procsrv đã chết — arena không còn frame: đo được 61/80 sau mốc 2b).
# 2. `# ipc2c: maps … pa_a=<A> pa_b=<B> pa_diff=1 … cross_in_b=0` — **cùng VA, PA khác**, và
#    `0x701F_D000` **chỉ** map ở `VSpace` A (điều kiện của ca âm đọc chéo).
# 3. `# ipc2c: switch i=… cr3=<x> cr3_read=<x> cr3_diff=1 ok=1` — **≥ 3** lần đổi tiến trình, mỗi
#    lần đọc lại `CR3` từ phần cứng **bằng** giá trị vừa ghi (đổi `CR3` thật, không phải kể).
# 4. `# ipc2c: msg dir=call … mr0=42` + `dir=reply … mr0=43` + `cap_xfer=1` — IPC `Call`/`Recv`/
#    `Reply` thật + cap `Endpoint` **thật** truyền qua receive window (ô 4 của CSpace B).
# 5. Ca âm **có tên**: `neg cap … err=InvalidCapability code=1 named=1 panic=0` (ô CSpace rỗng);
#    `neg cross va=0x701fd000 err=0x4 cs=0x23 … fault=1 canary_intact=1` (`#PF` thật rồi resume).
# 6. `# ipc2c: done … frames_before=<x> frames_after=<x> ok=1` — **0** frame arena thêm vào,
#    `exit_a=43`, `exit_b=0`, `switches=3`, `cr3_read_ok=1`, `smep_smap_kept=1`(`CR4` không đổi).
# 7. `ok 47 - umode: ipc2c 2 procs cr3 + call/recv/reply` — nhãn **đích danh**.
check_ipc2c() {
    local log="$1" bad=0 line n i cr3 cr3_read cr3_a cr3_b switches pa_a pa_b cs_slots
    # Số ô CSpace của ảnh — đọc từ dòng `# ipc2c: rig … cs_slots=N`, không hard-code.
    cs_slots="$(grep -E '^# ipc2c: rig ' "$log" | sed -n 's/.* cs_slots=\([0-9][0-9]*\) .*/\1/p' | head -1)"
    [ -n "$cs_slots" ] || cs_slots=0
    for proc in a b; do
        n="$(grep -cE "^# ipc2c: prepare proc=${proc} " "$log" || true)"
        if [ "${n:-0}" -ne 1 ]; then
            echo "# dòng '# ipc2c: prepare proc=${proc} …' xuất hiện ${n:-0} lần, cần đúng 1 (KT-460)"
            bad=1
        fi
    done
    line="$(grep -E '^# ipc2c: prepare maps ' "$log" || true)"
    for want in "same_va=0x70100000" "same_va_ok=1" "cr3_diff=1" "frames_from_arena=0" \
        "frames_ok=1" "ok=1"; do
        case "$line" in
            *"$want"*) ;;
            *)
                echo "# dòng '# ipc2c: prepare maps' không có '$want'"
                bad=1
                ;;
        esac
    done
    # `# ipc2c: maps` (sau khi đặt lá bảng trang) — PA **đo lại** trên hai cây, phải khác nhau.
    line="$(grep -E '^# ipc2c: maps ' "$log" || true)"
    for want in "same_va=0x70100000" "same_va_ok=1" "pa_diff=1" "cr3_diff=1" \
        "cross_va=0x701fd000" "cross_in_b=0" "frame_src=reuse"; do
        case "$line" in
            *"$want"*) ;;
            *)
                echo "# dòng '# ipc2c: maps' không có '$want'"
                bad=1
                ;;
        esac
    done
    pa_a="$(printf '%s\n' "$line" | sed -n 's/.* pa_a=\(0x[0-9a-f]*\) .*/\1/p')"
    pa_b="$(printf '%s\n' "$line" | sed -n 's/.* pa_b=\(0x[0-9a-f]*\) .*/\1/p')"
    if [ -z "$pa_a" ] || [ -z "$pa_b" ] || [ "$pa_a" = "$pa_b" ]; then
        echo "# pa_a='${pa_a:-none}' phải khác pa_b='${pa_b:-none}' (cùng VA 0x7010_0000, khác PA)"
        bad=1
    fi
    # `# ipc2c: switch` — ≥ 3 lần, mỗi lần `cr3_read` **bằng** `cr3` vừa ghi.
    switches="$(grep -cE '^# ipc2c: switch i=' "$log" || true)"
    if [ "${switches:-0}" -lt 3 ]; then
        echo "# chỉ có ${switches:-0} dòng '# ipc2c: switch' (cần ≥ 3 lần đổi CR3 thật)"
        bad=1
    fi
    while IFS= read -r line; do
        [ -n "$line" ] || continue
        cr3="$(printf '%s\n' "$line" | sed -n 's/.* cr3=\(0x[0-9a-f]*\) .*/\1/p')"
        cr3_read="$(printf '%s\n' "$line" | sed -n 's/.* cr3_read=\(0x[0-9a-f]*\) .*/\1/p')"
        # **`KT-678`** — `cr3_diff` phải là **so hai giá trị CR3 thật** đọc từ phần cứng: `cr3_a`
        # (trước `mov cr3`, bảng của tiến trình vừa chạy) và `cr3_b` (sau đó). Đòi `cr3_a !=
        # cr3_b`, `cr3_b == cr3` (khớp gốc định ghi) — thiếu một điều là ĐỎ. Trước KT-678 dòng
        # này in `cr3_diff = root != 0` (luôn 1) và runner chỉ đọc `cr3`/`cr3_read`.
        cr3_a="$(printf '%s\n' "$line" | sed -n 's/.* cr3_a=\(0x[0-9a-f]*\) .*/\1/p')"
        cr3_b="$(printf '%s\n' "$line" | sed -n 's/.* cr3_b=\(0x[0-9a-f]*\) .*/\1/p')"
        case "$line" in
            *"cr3_diff=1"*"ok=1"*) ;;
            *)
                echo "# dòng '# ipc2c: switch' thiếu 'cr3_diff=1 … ok=1': $line"
                bad=1
                ;;
        esac
        if [ -z "$cr3" ] || [ "$cr3" != "$cr3_read" ]; then
            echo "# CR3 ghi '$cr3' nhưng đọc lại '$cr3_read' — không chứng minh đổi CR3 thật"
            bad=1
        fi
        if [ -z "$cr3_a" ] || [ -z "$cr3_b" ] || [ "$cr3_a" = "$cr3_b" ] || [ "$cr3_b" != "$cr3" ]; then
            echo "# KT-678: switch thiếu hai CR3 thực hoặc cr3_a==cr3_b/cr3_b!=cr3 (a='${cr3_a:-none}' b='${cr3_b:-none}' cr3='${cr3:-none}')"
            bad=1
        fi
    done <<EOF
$(grep -E '^# ipc2c: switch i=' "$log" || true)
EOF
    # Hai message + cap truyền qua IPC.
    line="$(grep -E '^# ipc2c: msg dir=call ' "$log" || true)"
    for want in "label=448" "mr0=42" "named=1" "ok=1"; do
        case "$line" in
            *"$want"*) ;;
            *)
                echo "# dòng '# ipc2c: msg dir=call' không có '$want'"
                bad=1
                ;;
        esac
    done
    line="$(grep -E '^# ipc2c: msg dir=reply ' "$log" || true)"
    for want in "label=449" "mr0=43" "resolved=1" "ok=1"; do
        case "$line" in
            *"$want"*) ;;
            *)
                echo "# dòng '# ipc2c: msg dir=reply' không có '$want'"
                bad=1
                ;;
        esac
    done
    # Ca âm (1) **hai** ô CSpace rỗng — lỗi **có tên** của core, không PANIC. **`KT-678`**: ô in
    # ra phải là **ô thật** lấy từ `arg0` của `Call` (hai ô khác nhau 6/7, khớp hằng khai trong
    # `user/programs/ipc2c_client.rs`), không phải hằng của kernel — nếu kernel in `CS_EMPTY` cho
    # cả hai lần thì hai số **trùng** và phép kiểm dưới đây ĐỎ.
    neg_lines="$(grep -E '^# ipc2c: neg cap ' "$log" || true)"
    neg_n="$(grep -c '^# ipc2c: neg cap ' "$log" || true)"
    if [ "${neg_n:-0}" -ne 2 ]; then
        echo "# có ${neg_n:-0} dòng '# ipc2c: neg cap' (cần đúng 2: ô 6 và ô 7 — KT-678)"
        bad=1
    fi
    neg_i=0
    neg_slots=""
    while IFS= read -r line; do
        [ -n "$line" ] || continue
        neg_i=$((neg_i + 1))
        for want in "slot_empty=1" "err=InvalidCapability" "code=1" "named=1" "panic=0" "ok=1"; do
            case "$line" in
                *"$want"*) ;;
                *)
                    echo "# dòng '# ipc2c: neg cap' không có '$want': $line"
                    bad=1
                    ;;
            esac
        done
        slot="$(printf '%s\n' "$line" | sed -n 's/.* slot=\([0-9][0-9]*\) .*/\1/p')"
        if [ -z "$slot" ] || [ "$slot" -ge "$cs_slots" ]; then
            echo "# ô bị từ chối '${slot:-none}' ngoài CSpace [0,$cs_slots) hoặc thiếu (KT-678)"
            bad=1
        fi
        neg_slots="$neg_slots $slot"
    done <<EOF
$neg_lines
EOF
    # Hằng của chương trình: đọc **từ nguồn** (không hard-code 6/7 trong runner).
    CLIENT_SRC="$V2_ROOT/user/programs/ipc2c_client.rs"
    src_slots="$(sed -nE 's/^const SLOT_EMPTY(_B)?: u64 = ([0-9]+);$/\2/p' "$CLIENT_SRC" 2>/dev/null | tr '\n' ' ' | sed 's/ *$//')"
    if [ ! -f "$CLIENT_SRC" ] || [ -z "$src_slots" ]; then
        echo "# không đọc được SLOT_EMPTY/SLOT_EMPTY_B từ '$CLIENT_SRC' (KT-678, fail-closed)"
        bad=1
    else
        want_slots="$(printf '%s ' $src_slots | sed 's/ *$//')"
        got_slots="$(printf '%s' "$neg_slots" | sed 's/^ *//;s/ *$//')"
        if [ "$got_slots" != "$want_slots" ]; then
            echo "# KT-678 neg cap: ô bị từ chối thật [${got_slots:-none}] != hằng chương trình [${want_slots:-none}]"
            bad=1
        fi
    fi
    # Dòng tổng phải khai cùng hai ô ấy.
    line="$(grep -E '^# ipc2c: done ' "$log" || true)"
    neg_done="$(printf '%s\n' "$line" | sed -n 's/.* neg_cap_slots=\([0-9][0-9]*,[0-9][0-9]*\) .*/\1/p')"
    if [ -z "$neg_done" ] || [ "$neg_done" != "$(printf '%s' "$neg_slots" | sed 's/^ *//;s/ /,/g')" ]; then
        echo "# KT-678: 'neg_cap_slots' trong '# ipc2c: done' ('${neg_done:-none}') != hai ô đã từ chối ('$(printf '%s' "$neg_slots" | sed 's/^ *//;s/ /,/g')')"
        bad=1
    fi
    # Ca âm (2) đọc chéo VA **chưa map** — `#PF` thật, đúng CR2/CS, resume sạch, canary nguyên.
    line="$(grep -E '^# ipc2c: neg cross ' "$log" || true)"
    for want in "va=0x701fd000" "err=0x4" "cs=0x23" "fault=1" "canary_intact=1" "ok=1"; do
        case "$line" in
            *"$want"*) ;;
            *)
                echo "# dòng '# ipc2c: neg cross' không có '$want'"
                bad=1
                ;;
        esac
    done
    # Hai tiến trình **đều** Exit đúng mã.
    n="$(grep -cE '^# ipc2c: exit proc=a .* code=43 state=Inactive' "$log" || true)"
    [ "${n:-0}" -eq 1 ] || {
        echo "# dòng '# ipc2c: exit proc=a … code=43 … state=Inactive' xuất hiện ${n:-0} lần"
        bad=1
    }
    n="$(grep -cE '^# ipc2c: exit proc=b .* code=0 state=Inactive' "$log" || true)"
    [ "${n:-0}" -eq 1 ] || {
        echo "# dòng '# ipc2c: exit proc=b … code=0 … state=Inactive' xuất hiện ${n:-0} lần"
        bad=1
    }
    # Dòng tổng: bất biến cuối + **0** frame arena thêm vào.
    line="$(grep -E '^# ipc2c: done ' "$log" || true)"
    for want in "pa_diff=1" "cr3_diff=1" "switches=3" "cr3_read_ok=1" "cap_xfer=1" \
        "ipc_call=1" "ipc_reply=1" "reply_mr0=43" "exit_a=43" "exit_b=0" "neg_cap=1" \
        "neg_cross=1" "smep_smap_kept=1" "ok=1"; do
        case "$line" in
            *"$want"*) ;;
            *)
                echo "# dòng '# ipc2c: done' không có '$want'"
                bad=1
                ;;
        esac
    done
    local frames_before frames_after
    frames_before="$(printf '%s\n' "$line" | sed -n 's/.* frames_before=\([0-9][0-9]*\) .*/\1/p')"
    frames_after="$(printf '%s\n' "$line" | sed -n 's/.* frames_after=\([0-9][0-9]*\) .*/\1/p')"
    if [ -z "$frames_before" ] || [ "$frames_before" != "$frames_after" ]; then
        echo "# mốc 2c thêm frame arena: frames_before='${frames_before:-none}' frames_after='${frames_after:-none}' (phải bằng nhau)"
        bad=1
    fi
    # Nhãn TAP **đích danh**.
    n="$(grep -Fxc 'ok 47 - umode: ipc2c 2 procs cr3 + call/recv/reply' "$log" || true)"
    if [ "${n:-0}" -ne 1 ]; then
        echo "# dòng 'ok 47 - umode: ipc2c 2 procs cr3 + call/recv/reply' xuất hiện ${n:-0} lần, cần đúng 1 (KT-460)"
        bad=1
    fi
    return "$bad"
}

# ------------------------------------------------- kiểm `# syscall:` / `# sched: cpl3` (KT-417c)
# **Trích selector ring 3 mà ảnh CÔNG BỐ** từ `# umode: iretq` (selector mà `iretq` **thật** dùng).
user_cs_from_umode() { # <log> → "0x23" (nguyên token, giữ tiền tố 0x)
    grep -E '^# umode: iretq ' "$1" | tail -1 | tr ' ' '\n' | sed -n 's/^cs=//p'
}

# Dải **mã user** mà ảnh công bố (`code_va=`/`code_bytes=` của `# umode: iretq`) — chuẩn để kiểm
# `rip` của cửa `syscall` nằm **trong mã user** (audit X3: cửa nhanh không có `CS` để đo).
user_code_va_from_umode() {
    grep -E '^# umode: iretq ' "$1" | tail -1 | tr ' ' '\n' | sed -n 's/^code_va=//p'
}
user_code_bytes_from_umode() {
    grep -E '^# umode: iretq ' "$1" | tail -1 | tr ' ' '\n' | sed -n 's/^code_bytes=//p'
}

# `rip` (hex không tiền tố) phải nằm trong `[code_va, code_va + code_bytes)`.
check_rip_in_user_window() { # <rip-hex> <code_va "0x…"> <code_bytes> <nhãn>
    local rip="$1" va="$2" bytes="$3" who="$4"
    if [ -z "$rip" ] || [ -z "$va" ] || [ -z "$bytes" ]; then
        echo "# $who: thiếu rip/code_va/code_bytes để kiểm dải mã user"
        return 1
    fi
    if [ "$((0x$rip))" -lt "$((va))" ] ||
        [ "$((0x$rip))" -ge "$((va + bytes))" ]; then
        echo "# $who: rip=0x$rip NGOÀI dải mã user [$va, $va+0x$bytes) — không chứng minh được đã vào từ CPL3"
        return 1
    fi
    return 0
}

# **Bằng chứng đường `syscall`/`sysret`** (KT-417c + hotfix audit X3) — ba dòng, mỗi dòng đúng
# **một** lần:
#
#   `# umode: int80 nr=12 cs=0x<sel> rip=0x<hex> user=1`
#       `cs` do **CPU đẩy** vào frame `int 0x80` ⇒ phải bằng selector ring 3 của `# umode: iretq`
#       và **pin** `0x23` (GDT `planned` của KT-417c: user data 0x18, user code 0x20). `rip` là
#       lệnh kế tiếp `int 0x80` ⇒ phải nằm trong dải mã user. **Pin giá trị** (test-audit G3):
#       trước đây regex chỉ đòi "hex", nên `STAR`/GDT cùng sai vẫn xanh vì hai hằng so nhau.
#   `# syscall: msr efer=0x… sce=1 nxe=1 star=0x0010000800000000 fmask=0x… ac_mask=1
#      retcs=0x23 retss=0x1b gs_scratch=0x… gsbase=0x0 kstack=0x…`
#       MSR **đọc lại** sau khi ghi: `EFER.SCE = 1` (thiếu ⇒ `#UD`), `NXE = 1` (W^X), `FMASK` có
#       `AC` (SMAP), `STAR` pin `0x0010000800000000` = [63:48] `0x10` (kernel data) + [47:32]
#       `0x08` (kernel code) ⇒ `SYSRET` nạp đúng cặp `0x23`/`0x1b` của GDT `planned`; `gsbase=0x0`
#       là giá trị stub giả định khi `swapgs` (audit X6).
#   `# syscall: ran nr=12 ret=<n> err=0 cs=0x0 rip=0x<hex> ac=0 user=1 gs=0x<gs_scratch>`
#       Cửa nhanh **không có CS** ⇒ `cs=0x0` là sentinel [`SYSCALL_FAST_NO_CS`], **cấm** in selector
#       user tự khai (audit X3). `user` suy từ `rip` (= `RCX` đo được) trong dải mã user; `ac=0`
#       chứng minh `FMASK` xoá `AC`; `gs` = `GS.base` **đo tại cửa vào** (sau `swapgs` của stub) và
#       phải **bằng đúng** `gs_scratch` ở dòng `# syscall: msr` (audit X2 vòng 2 — `ug` cũ chỉ in
#       lại giá trị `enter_user` vừa ghi nên luôn `0x0`, không đo gì).
#
# `int 0x80` **vẫn** phải chạy (kiểm ở `check_umode`) — hai cổng song song, `min_compat = 1`.
check_syscall() {
    local log="$1" bad=0 n cs_ref gs_ref gs_in code_va code_bytes line rip
    cs_ref="$(user_cs_from_umode "$log")"
    # Pin `0x23` **và** kiểm quan hệ với `# umode: iretq`: sau KT-417c GDT xếp user data entry 3
    # (`0x18`) trước user code entry 4 (`0x20`) — `SYSRET` cứng `CS = STAR[63:48]+16`. Đổi GDT lẫn
    # STAR cùng lúc **không** được xanh nữa (audit X3/G3).
    if [ "$cs_ref" != "0x23" ]; then
        echo "# selector ring 3 ở '# umode: iretq' là '${cs_ref:-<trống>}', cần pin 0x23 (KT-417c GDT planned)"
        bad=1
    fi
    code_va="$(user_code_va_from_umode "$log")"
    code_bytes="$(user_code_bytes_from_umode "$log")"
    if [ -z "$code_va" ] || [ -z "$code_bytes" ]; then
        echo "# không đọc được code_va/code_bytes của '# umode: iretq' (không có dải mã user để kiểm rip)"
        bad=1
    fi
    n="$(grep -cE '^# syscall: msr ' "$log" || true)"
    if [ "${n:-0}" -ne 1 ]; then
        echo "# dòng '# syscall: msr …' xuất hiện ${n:-0} lần, cần đúng 1"
        bad=1
    fi
    if ! grep -qE '^# syscall: msr efer=0x[0-9a-f]+ sce=1 nxe=1 star=0x0010000800000000 fmask=0x[0-9a-f]+ ac_mask=1 retcs=0x23 retss=0x1b gs_scratch=0x[0-9a-f]+ gsbase=0x0 kstack=0x[0-9a-f]+$' "$log"; then
        echo "# thiếu/không đúng '# syscall: msr … star=0x0010000800000000 … retcs=0x23 retss=0x1b … gsbase=0x0 …' (pin STAR/SYSRET selector + GS user base — audit X6)"
        bad=1
    fi
    line="$(grep -E '^# syscall: msr ' "$log" | tail -1)"
    if [ -n "$cs_ref" ] && [ -n "$line" ]; then
        case "$line" in
            *"retcs=$cs_ref "*) ;;
            *)
                echo "# retcs của SYSRET không khớp selector ring 3 của '# umode: iretq' (cs=$cs_ref): $line"
                bad=1
                ;;
        esac
    fi
    # `gs_scratch` của hart in ở dòng msr — chuẩn để so `gs=` **đo tại cửa vào** của `syscall`.
    gs_ref="$(printf '%s\n' "$line" | sed -n 's/.* gs_scratch=\(0x[0-9a-f]*\) .*/\1/p')"
    if [ -z "$gs_ref" ]; then
        echo "# không đọc được gs_scratch= của '# syscall: msr' (không có chuẩn để so GS.base cửa vào)"
        bad=1
    fi
    # Cửa `int 0x80`: `cs` **đo từ frame CPU đẩy** — cửa duy nhất có CS thật để đối chiếu.
    n="$(grep -cE '^# umode: int80 nr=' "$log" || true)"
    if [ "${n:-0}" -ne 1 ]; then
        echo "# dòng '# umode: int80 nr=…' xuất hiện ${n:-0} lần, cần đúng 1"
        bad=1
    fi
    if ! grep -qE '^# umode: int80 nr=12 cs=0x23 rip=0x[0-9a-f]+ user=1$' "$log"; then
        echo "# thiếu/không đúng '# umode: int80 nr=12 cs=0x23 rip=0x<hex> user=1' (cs do CPU đẩy, pin 0x23)"
        bad=1
    fi
    line="$(grep -E '^# umode: int80 nr=' "$log" | tail -1)"
    rip="$(printf '%s\n' "$line" | sed -n 's/.* rip=0x\([0-9a-f]*\).*/\1/p')"
    check_rip_in_user_window "$rip" "$code_va" "$code_bytes" "# umode: int80" || bad=1
    # Cửa `syscall`: **không** có CS ⇒ `cs=0x0` sentinel; `user` phải suy từ `rip` trong mã user.
    n="$(grep -cE '^# syscall: ran ' "$log" || true)"
    if [ "${n:-0}" -ne 1 ]; then
        echo "# dòng '# syscall: ran …' xuất hiện ${n:-0} lần, cần đúng 1"
        bad=1
    fi
    if ! grep -qE '^# syscall: ran nr=12 ret=[1-9][0-9]* err=0 cs=0x0 rip=0x[0-9a-f]+ ac=0 user=1 gs=0x[0-9a-f]+$' "$log"; then
        echo "# thiếu/không đúng '# syscall: ran nr=12 ret=<n> err=0 cs=0x0 rip=0x<hex> ac=0 user=1 gs=0x<gs_scratch>' (cửa nhanh: cs sentinel, user đo từ rip, GS.base tại cửa vào = gs_scratch)"
        bad=1
    fi
    line="$(grep -E '^# syscall: ran ' "$log" | tail -1)"
    rip="$(printf '%s\n' "$line" | sed -n 's/.* rip=0x\([0-9a-f]*\).*/\1/p')"
    check_rip_in_user_window "$rip" "$code_va" "$code_bytes" "# syscall: ran" || bad=1
    gs_in="$(printf '%s\n' "$line" | sed -n 's/.* gs=\(0x[0-9a-f]*\)$/\1/p')"
    if [ -n "$gs_ref" ] && [ "$gs_in" != "$gs_ref" ]; then
        echo "# syscall: ran: gs=$gs_in khác gs_scratch=$gs_ref (cửa nhanh: GS.base sau swapgs phải là scratch của hart — audit X2)"
        bad=1
    fi
    return "$bad"
}

# **Phủ preempt CPL3** — nợ `KT-413c` §6.1, cơ chế do `KT-418c` dựng (`trap.rs` `cpl3_*`).
#
# Patch này **không** dựng lại cơ chế: nó chỉ **bắt buộc** bằng chứng phải có mặt trong log của
# `run-x86_64.sh` (trước KT-417c chỉ `hardening-max.sh` — không nằm trong cổng — kiểm).
#
#   `# sched: cpl3 preempted=<n≥1> resumed=1 cs=0x<sel>`
#
# `cs` là giá trị **đo từ frame** của tick PIT cắt ngang ring 3 ⇒ phải bằng selector ring 3 của
# `# umode: iretq`; `resumed=1` nghĩa là `int 0x80` kế tiếp đã vào từ CPL3 sau khi `iretq` về nhãn
# resume. Thiếu dòng / `preempted=0` (PIT chết hoặc IF=0) ⇒ ĐỎ có tên, không treo.
check_cpl3() {
    local log="$1" bad=0 n cs_ref line
    cs_ref="$(user_cs_from_umode "$log")"
    n="$(grep -cE '^# sched: cpl3 ' "$log" || true)"
    if [ "${n:-0}" -ne 1 ]; then
        echo "# dòng '# sched: cpl3 …' xuất hiện ${n:-0} lần, cần đúng 1"
        bad=1
    fi
    if ! grep -qE '^# sched: cpl3 preempted=[1-9][0-9]* resumed=1 cs=0x23$' "$log"; then
        echo "# thiếu/không đúng '# sched: cpl3 preempted=<n> resumed=1 cs=0x23' (pin selector ring 3; chưa chứng minh preempt khi đang ở CPL3)"
        bad=1
    fi
    line="$(grep -E '^# sched: cpl3 ' "$log" | tail -1)"
    if [ -n "$cs_ref" ] && [ -n "$line" ]; then
        case "$line" in
            *"cs=$cs_ref") ;;
            *)
                echo "# cs của tick CPL3 không khớp selector ring 3 (cs=$cs_ref): $line"
                bad=1
                ;;
        esac
    fi
    return "$bad"
}

# **KT-424 #0** — bằng chứng `Switched` **từ cửa `syscall`** (audit `hotfix-review.md` MAJOR-2) và
# syscall **sau** `Exit` (MAJOR-1b). Chương trình ring 3 pha core gọi `Tcb.Suspend(Defer)` bằng
# `syscall` (trước hotfix: `int 0x80`) ⇒ kernel phải in **đúng một** dòng
#   `# umode: switched via=syscall nr=<n> entry=0x<hex> gs=0x<gs_scratch>`
# **sau** dòng `# umode: exit`, `entry` trong dải mã user, `gs` **bằng** `gs_scratch=` của
# `# syscall: msr`. Thiếu dòng / `via=int80` / sai thứ tự / sai `gs` ⇒ ĐỎ có tên (không xanh oan).
check_switched_syscall() {
    local log="$1" bad=0 n line gs_ref gs_in entry code_va code_bytes exit_ln sw_ln
    n="$(grep -cE '^# umode: switched ' "$log" || true)"
    if [ "${n:-0}" -ne 1 ]; then
        echo "# dòng '# umode: switched …' xuất hiện ${n:-0} lần, cần đúng 1 (Switched phải sinh từ syscall pha core — audit MAJOR-2)"
        bad=1
    fi
    if ! grep -qE '^# umode: switched via=syscall nr=[0-9]+ entry=0x[0-9a-f]+ gs=0x[0-9a-f]+$' "$log"; then
        echo "# thiếu/không đúng '# umode: switched via=syscall nr=<n> entry=0x<hex> gs=0x<hex>' (nhánh resume cửa nhanh chưa chạy — audit MAJOR-2)"
        bad=1
    fi
    line="$(grep -E '^# umode: switched ' "$log" | tail -1)"
    gs_ref="$(grep -E '^# syscall: msr ' "$log" | tail -1 | sed -n 's/.* gs_scratch=\(0x[0-9a-f]*\) .*/\1/p')"
    gs_in="$(printf '%s\n' "$line" | sed -n 's/.* gs=\(0x[0-9a-f]*\)$/\1/p')"
    if [ -n "$gs_ref" ] && [ "$gs_in" != "$gs_ref" ]; then
        echo "# switched: gs=$gs_in khác gs_scratch=$gs_ref (syscall SAU Exit: enter_user phải chuẩn hoá GS — audit MAJOR-1b)"
        bad=1
    fi
    entry="$(printf '%s\n' "$line" | sed -n 's/.* entry=0x\([0-9a-f]*\) .*/\1/p')"
    code_va="$(user_code_va_from_umode "$log")"
    code_bytes="$(user_code_bytes_from_umode "$log")"
    check_rip_in_user_window "$entry" "$code_va" "$code_bytes" "# umode: switched" || bad=1
    exit_ln="$(grep -nE '^# umode: exit ' "$log" | head -1 | cut -d: -f1)"
    sw_ln="$(grep -nE '^# umode: switched ' "$log" | head -1 | cut -d: -f1)"
    if [ -z "$exit_ln" ] || [ -z "$sw_ln" ] || [ "$sw_ln" -le "$exit_ln" ]; then
        echo "# '# umode: switched' phải xuất hiện SAU '# umode: exit' (syscall sau Exit — audit MAJOR-1b); exit=${exit_ln:-?} switched=${sw_ln:-?}"
        bad=1
    fi
    return "$bad"
}

# ---------------------------------------------------------------- kiểm `vifast-core` (KT-340c)
# Sáu ca TAP 38..43 có nhãn **nguyên văn** + sáu dòng `# core …` bằng chứng. Mỗi dòng là một lớp
# lỗi **khác nhau**; thiếu một dòng ⇒ ĐỎ dù số `ok` đủ (đúng khuôn `check_umode`).
#
# Vì sao đòi cả **giá trị**, không chỉ sự tồn tại: `r13` (`7C-r13`, D2-242) và `priority_now=9`
# là **kết quả** của syscall từ ring 3 — một ảnh in dòng mà core không đổi gì thì vẫn phải đỏ.
# ---------------------------------------------------------------- dòng `# irq:` (KT-419c)
# **KHÔNG phải TAP** — bằng chứng **phần cứng** của cầu nối IRQ x86_64 (`KT-419c`): vector `0x24`
# (COM1) lập trình **redirection IOAPIC** rồi **đọc lại** (vector + destination + không mask),
# mask/bật lại, pending được `note_claimed` rồi `drain` qua cầu nối (`drains >= 1`), và `GetMsi`
# **fail-closed `18`** trên ảnh **không** có thiết bị MSI (`msi_probe=18`). Số TAP **không đổi**.
check_irq() {
    local log="$1" line
    [ -f "$log" ] || {
        echo "# không có log $log"
        return 1
    }
    line="$(grep -E '^# irq: arch=x86_64 ' "$log" || true)"
    if [ -z "$line" ]; then
        echo "# thiếu dòng '# irq: arch=x86_64 …' (KT-419c: bằng chứng IOAPIC/LAPIC thật)"
        return 1
    fi
    if [ "$(printf '%s\n' "$line" | grep -c '')" -ne 1 ]; then
        echo "# dòng '# irq: arch=x86_64' xuất hiện nhiều lần, cần đúng 1"
        return 1
    fi
    # `ioapic_entries >= 5` (có ít nhất pin 4 = COM1), `vector=0x24`, các cờ đọc lại 1,
    # `drains >= 1`, controller MSI có (1) nhưng `msi_probe=18` (không thiết bị ⇒ fail-closed).
    printf '%s\n' "$line" | grep -qE '^# irq: arch=x86_64 lapic_id=[0-9]+ svr=0x[0-9a-f]{3} ioapic_entries=[1-9][0-9]* vector=0x24 redir_ok=1 line_ok=1 masked=1 unmasked=1 claimed=1 drains=[1-9][0-9]* msi_supported=1 msi_probe=18 ok=1$' || {
        echo "# dòng '# irq: arch=x86_64' không đạt: $line"
        return 1
    }
    local entries
    entries="$(printf '%s\n' "$line" | sed -n 's/.*ioapic_entries=\([0-9]*\) .*/\1/p')"
    if [ "${entries:-0}" -lt 5 ]; then
        echo "# IOAPIC chỉ có ${entries:-0} redirection entry (< 5) ⇒ không có pin COM1"
        return 1
    fi
    return 0
}

check_core() {
    local log="$1" bad=0 n
    # TAP 38..43 — nhãn nguyên văn (đổi nhãn là đổi hợp đồng, không được im lặng).
    for want in \
        "ok 31 - core: Machine linked in image, pin + invariants" \
        "ok 32 - core: Tcb.Configure priority + vspace rollback" \
        "ok 33 - ipc: ring3 send 8 MR -> endpoint recv (MR4..MR7 buffer)" \
        "ok 34 - core: 7c-r13 MessageInfo from r13 (r12 keeps MR3)" \
        "ok 35 - core: Tcb.Suspend(Defer) safe point + Resume entry" \
        "ok 36 - lock: RFLAGS.IF masked in critical section, restored after"; do
        grep -qxF "$want" "$log" || {
            echo "# thiếu dòng TAP core: '$want'"
            bad=1
        }
    done
    # `# core:` — `size_of::<Machine>()` ≤ pin 196.608 **và** static nằm trong ảnh.
    grep -qE '^# core: addr=0x[0-9a-f]+ size=[0-9]+ pin=196608 in_image=1 harts=[1-8] objects=[0-9]+ caps=[0-9]+ healthy=1$' "$log" || {
        echo "# thiếu '# core: addr=… size=… pin=196608 in_image=1 … healthy=1' (Machine trong ảnh)"
        bad=1
    }
    # Layout IPC buffer — đối chiếu `spec/abi.toml` `[ipc_buffer]` (80/560/608).
    grep -qE '^# core buffer: va=0x[0-9a-f]+ mr_offset=80 extra_offset=560 configure_offset=608' "$log" || {
        echo "# thiếu '# core buffer: … mr_offset=80 extra_offset=560 configure_offset=608'"
        bad=1
    }
    # `Tcb.Configure` từ ring 3: đổi ưu tiên 4 → 9 + `vspace?` ⇒ `Busy` 14 (rollback 0).
    grep -qE '^# core configure: priority_old=4 priority_now=9 err_cfg=0 err_vspace=14 err_entry=0 vspace=0 configure=[0-9]+$' "$log" || {
        echo "# thiếu '# core configure: priority_old=4 priority_now=9 … err_vspace=14 …'"
        bad=1
    }
    # IPC 8 MR: MR0..MR3 thanh ghi, MR4..MR7 trong buffer.
    grep -qE '^# core ipc: send_err=0 len=8 mr0=0x340c0000 mr3=0x340c0003 mr4=0x340c0004 mr7=0x340c0007 server=Ready$' "$log" || {
        echo "# thiếu '# core ipc: … len=8 … mr4=0x340c0004 mr7=0x340c0007 server=Ready'"
        bad=1
    }
    # **`7C-r13`** — `MessageInfo` trả về ở `r13` (kernel đọc vùng nhận **và** mã thoát ring 3).
    grep -qE '^# core 7c-r13: recv_err=0 exit=0x4 info_seen_expected=0x80000341 mr3_expected=0x34100003 area_info=0x80000341 area_mr3=0x34100003$' "$log" || {
        echo "# thiếu '# core 7c-r13: … area_info=0x80000341 area_mr3=0x34100003' (7C-r13)"
        bad=1
    }
    # Điểm an toàn `Suspend(Defer)` + `Resume` đúng điểm vào.
    grep -qE '^# core suspend: switched=1 state=Inactive resume_entry=0x[0-9a-f]+ resume_ok=1 exit=0x4 deferred=1 resume_stat=1$' "$log" || {
        echo "# thiếu '# core suspend: switched=1 state=Inactive … resume_ok=1 …'"
        bad=1
    }
    # `RFLAGS.IF`: tắt trong vùng găng, khôi phục sau khi nhả; khoá không chồng lấn.
    grep -qE '^# core lock: irq_before=1 irq_inside=0 irq_after=1 acquired=[1-9][0-9]* overlap=0 in_cs=0 ok=1$' "$log" || {
        echo "# thiếu '# core lock: irq_before=1 irq_inside=0 irq_after=1 … ok=1' (RFLAGS.IF)"
        bad=1
    }
    n="$(grep -c '^# core: ' "$log" || true)"
    [ "${n:-0}" -ge 1 ] || {
        echo "# không có dòng '# core: '"
        bad=1
    }
    return "$bad"
}

# ------------------------------------------------- **KT-413**: SMP của `vifast-core`
# Bốn hart vào `Machine` qua `SmpBridge` + bộ ca **dùng chung** `vifast_ktest::smp_suite`
# (TAP 48/49). Đây là **nguồn sự thật** thay mô hình harness tự viết (`KT-340e`): mọi giá trị
# dưới đây do `Machine` **đo** — `picks`/`first`/`distinct`/`double` là kết quả `dispatch` thật
# trên bốn hart, không phải hằng in ra.
#
# Vì sao đòi **cả** dòng `# core smp:` **và** hai TAP: TAP chỉ nói "điều kiện đúng"; dòng bằng
# chứng nói **số đo** (hart nào chọn tác vụ nào). Một ảnh in TAP xanh mà `picks=[0,0,0,0]` thì
# phép kiểm đã bị vô hiệu — đúng lớp "xanh giả" mà KT-340c đã gặp.
check_core_smp() {
    local log="$1" bad=0 n line
    for want in \
        "ok 41 - core smp 4 hart" \
        "ok 42 - core smp sleep migrate"; do
        grep -qxF "$want" "$log" || {
            echo "# thiếu dòng TAP SMP core: '$want'"
            bad=1
        }
    done
    # Dòng **khởi tạo** model với số hart **đo được** (D2-88(a)): `harts=4`, `healthy=1`.
    grep -qE '^# core smp: init addr=0x[0-9a-f]+ size=[0-9]+ pin=196608 harts=4 untyped=[0-9]+ base=0x[0-9a-f]+ bytes=[0-9]+ healthy=1$' "$log" || {
        echo "# thiếu '# core smp: init … harts=4 … healthy=1' (model dựng lại với 4 hart)"
        bad=1
    }
    # Dòng **đo** của bộ ca chung: bốn hart đều chọn ≥ 1, không double-pick, priority + sleep đúng.
    line="$(grep -E '^# core smp: harts=4 picks=\[[0-9]+, [0-9]+, [0-9]+, [0-9]+\] first=\[[t0-9?]+, [t0-9?]+, [t0-9?]+, [t0-9?]+\] distinct=[0-9]+ double=0 prio_ok=1 sleep_ok=1 migrate=[0-9]+ invariants_ok=1$' "$log" || true)"
    if [ -z "$line" ]; then
        echo "# thiếu '# core smp: harts=4 picks=[…] first=[…] distinct=… double=0 prio_ok=1 sleep_ok=1 … invariants_ok=1'"
        bad=1
    else
        local picks p0 p1 p2 p3
        picks="$(printf '%s\n' "$line" | sed -n 's/.*picks=\[\([0-9]*\), \([0-9]*\), \([0-9]*\), \([0-9]*\)\].*/\1 \2 \3 \4/p')"
        p0="$(printf '%s\n' "$picks" | cut -d' ' -f1)"
        p1="$(printf '%s\n' "$picks" | cut -d' ' -f2)"
        p2="$(printf '%s\n' "$picks" | cut -d' ' -f3)"
        p3="$(printf '%s\n' "$picks" | cut -d' ' -f4)"
        for pair in "0:$p0" "1:$p1" "2:$p2" "3:$p3"; do
            if [ "${pair#*:}" -lt 1 ]; then
                echo "# core smp picks[${pair%%:*}]=${pair#*:} — hart ${pair%%:*} chưa dispatch tác vụ nào"
                bad=1
            fi
        done
    fi
    n="$(grep -c '^# core smp: ' "$log" || true)"
    [ "${n:-0}" -ge 3 ] || {
        echo "# dòng '# core smp: ' xuất hiện ${n:-0} lần, cần ≥ 3 (online + init + đo)"
        bad=1
    }
    return "$bad"
}

# ---------------------------------------------------------------- kiểm log của một lần boot
# `check_log <log> <marker> <tests>`: 0 ⇔ log đạt TAP + marker + `# exc:` + `# umode:` + `# blk:`.
# In lý do đỏ ra stdout.
#
# KT-261 thêm **ba** lớp kiểm mới, mỗi lớp bắt một lớp lỗi khác nhau:
#
#   1. **TAP** — ảnh phải phát `TAP version 13`, plan `1..N`, **đủ** N dòng `ok i - `, **0** dòng
#      `not ok`. Một ca kiểm trong ảnh sai ⇒ runner đỏ, không chỉ log.
#   2. **`# exc:`** — đúng `EXPECT_EXC` dòng, và **từng vector** phải có mặt với mã lỗi đúng:
#      `#BP` 3/err 0, `#UD` 6/err 0, `#PF` 14/err 0 + `cr2` đúng, `#GP` 13/err 0x38 (selector
#      ngoài GDT), `isr_unknown` 255/err 0. Đây là bằng chứng **handler chạy thật** với **đúng**
#      vector — không phải chỉ "ảnh in được một dòng nào đó".
#   3. **`cs=0x8`** — exception đến từ kernel code, không phải từ một selector rác.
check_log() {
    # **`KT-802`** — `n` **phải** khai `local`: bash là phạm vi **động**, nên `n=$(grep -c …)` bên
    # dưới (đếm dòng watchdog) trước đây **đè** `local n` của `selftest_negative` ⇒ mọi dòng TAP ca
    # âm in cùng một số (`ok 1`, `ok 1`, …). Đo được: `bash -c 'f(){ local n=1; g; echo $n; };
    # g(){ n=42; }; f'` ⇒ `42`. Sau khi khai `local` ở đây, số ca âm chạy đúng dãy `9..52`.
    local log="$1" marker="$2" tests="$3" bad=0 mn okn notn i excn bln n

    [ -f "$log" ] || {
        echo "# không có log $log"
        return 1
    }
    # ---- TAP
    grep -qx 'TAP version 13' "$log" || {
        echo "# thiếu dòng 'TAP version 13'"
        bad=1
    }
    grep -qx "1\.\.$tests" "$log" || {
        echo "# thiếu plan '1..$tests'"
        bad=1
    }
    # **KT-420b** — `# build:` của ảnh ktest (nợ `KT-404c` #2): đúng **một** dòng, đúng định dạng
    # **chặt** của `build-rev.sh::vbrev_parse` (`algo=… inputs=<16 hex|unknown> dirty=<0|1>`) —
    # ảnh ktest phải chứng minh được nó build từ đâu, y như ảnh sản phẩm.
    bln="$(grep -cE '^# build: algo=[A-Za-z0-9_.-]+ inputs=([0-9a-f]{16}|unknown) dirty=[01]$' "$log" || true)"
    if [ "${bln:-0}" -ne 1 ]; then
        echo "# dòng '# build: …' xuất hiện ${bln:-0} lần, cần đúng 1 (KT-420b / KT-404c)"
        bad=1
    fi
    okn="$(grep -c '^ok [0-9][0-9]* - ' "$log" || true)"
    notn="$(grep -c '^not ok ' "$log" || true)"
    if [ "${okn:-0}" -ne "$tests" ]; then
        echo "# có $okn dòng 'ok', cần $tests"
        bad=1
    fi
    if [ "${notn:-0}" -ne 0 ]; then
        echo "# có $notn dòng 'not ok'"
        bad=1
    fi
    i=1
    while [ "$i" -le "$tests" ]; do
        grep -q "^ok $i - " "$log" || {
            echo "# thiếu 'ok $i - ...'"
            bad=1
        }
        i=$((i + 1))
    done
    # ---- KT-261: dòng `# exc:` — đúng số lượng + đúng vector/mã lỗi/`cs`
    excn="$(grep -c '^# exc: vec=' "$log" || true)"
    if [ "${excn:-0}" -ne "$EXPECT_EXC" ]; then
        echo "# có $excn dòng '# exc: vec=', cần $EXPECT_EXC"
        bad=1
    fi
    # `#BP` (int3): vector 3, không mã lỗi.
    grep -qE '^# exc: vec=3 err=0x0 rip=0x[0-9a-f]+ cs=0x8 rflags=0x[0-9a-f]+$' "$log" || {
        echo "# thiếu '# exc: vec=3 err=0x0 … cs=0x8' (int3)"
        bad=1
    }
    # `#UD` (ud2): vector 6, không mã lỗi.
    grep -qE '^# exc: vec=6 err=0x0 rip=0x[0-9a-f]+ cs=0x8 rflags=0x[0-9a-f]+$' "$log" || {
        echo "# thiếu '# exc: vec=6 err=0x0 … cs=0x8' (ud2)"
        bad=1
    }
    # `#PF`: vector 14, `P = 0` (err 0x0 khi đọc địa chỉ chưa map), `cr2` đúng địa chỉ đã đọc.
    grep -qE '^# exc: vec=14 err=0x0 rip=0x[0-9a-f]+ cs=0x8 rflags=0x[0-9a-f]+$' "$log" || {
        echo "# thiếu '# exc: vec=14 err=0x0 … cs=0x8' (page fault)"
        bad=1
    }
    grep -qxF "# exc: cr2=$EXPECT_PF_ADDR" "$log" || {
        echo "# thiếu '# exc: cr2=$EXPECT_PF_ADDR' (CR2 của #PF)"
        bad=1
    }
    # `#GP`: vector 13, mã lỗi = selector ngoài GDT (`0x38`).
    grep -qE '^# exc: vec=13 err=0x38 rip=0x[0-9a-f]+ cs=0x8 rflags=0x[0-9a-f]+$' "$log" || {
        echo "# thiếu '# exc: vec=13 err=0x38 … cs=0x8' (gp)"
        bad=1
    }
    # `isr_unknown`: sentinel **254** (KT-266 dời từ 255 vì 255 là vector thật của spurious) —
    # mọi vector không có stub riêng vẫn **thấy được**.
    grep -qE '^# exc: vec=254 err=0x0 rip=0x[0-9a-f]+ cs=0x8 rflags=0x[0-9a-f]+$' "$log" || {
        echo "# thiếu '# exc: vec=254 err=0x0 … cs=0x8' (isr_unknown)"
        bad=1
    }
    # ---- KT-266: APIC + timer — bốn dòng bằng chứng, mỗi dòng một lớp lỗi khác nhau.
    # LAPIC: ID/version đọc từ MMIO + SVR đọc lại (bit 8 = enable, vector spurious 255).
    grep -qE '^# apic: id=[0-9]+ version=0x[0-9a-f]+ svr=0x[0-9a-f]+$' "$log" || {
        echo "# thiếu '# apic: id=… version=0x… svr=0x…' (LAPIC)"
        bad=1
    }
    # IOAPIC: ID/version + số redirection entry (chứng minh có IOAPIC thật).
    grep -qE '^# apic: ioapic id=[0-9]+ ver=0x[0-9a-f]+ entries=[0-9]+$' "$log" || {
        echo "# thiếu '# apic: ioapic id=… ver=0x… entries=…' (IOAPIC)"
        bad=1
    }
    # Timer: `hz` đo được + `ticks` **> 0** (không hardcode số tick chính xác).
    grep -qE '^# timer: hz=[0-9]+ ticks=[0-9]+' "$log" || {
        echo "# thiếu '# timer: hz=… ticks=…' (timer)"
        bad=1
    }
    if grep -qE '^# timer: hz=[0-9]+ ticks=0( |$)' "$log"; then
        echo "# timer ticks=0 (timer không chạy)"
        bad=1
    fi
    # EOI: số EOI phải bằng số tick (handler ghi EOI mỗi tick).
    grep -qE '^# timer: eoi=[0-9]+ ticks=[0-9]+' "$log" || {
        echo "# thiếu '# timer: eoi=… ticks=…' (EOI)"
        bad=1
    }
    # ---- **KT-413** (nợ `N-3`): **watchdog LAPIC** (vector `0x32`) — nguồn đánh thức dự phòng
    # cho `hlt`. Điều kiện: đã **arm** (`armed=1`), đã **phát ngắt thật** (`wakes > 0`), đã
    # **mask lại** sau cửa sổ (`masked_after=1`), bộ đếm PIT còn sống (`pit_dead=0`). Thiếu bất
    # kỳ trường nào ⇒ `hlt` có thể ngủ vô hạn khi mất IRQ0 (đúng nợ `N-3` của `KT-348a`).
    n="$(grep -cE '^# timer: watchdog vector=0x32 armed=1 wakes=[1-9][0-9]* masked_after=1 pit_dead=0 ok=1$' "$log" || true)"
    [ "${n:-0}" -eq 1 ] || {
        echo "# dòng '# timer: watchdog vector=0x32 armed=1 wakes=<n> masked_after=1 pit_dead=0 ok=1' xuất hiện ${n:-0} lần, cần đúng 1 (nợ N-3)"
        bad=1
    }
    # ---- KT-270: dòng `# umode:` — ring 3 thật sự chạy + `int 0x80` được xử lý.
    check_umode "$log" || bad=1
    # ---- **KT-432b** (`D2-296`): ELF probe CPL3 + TAP 44 (mốc 1 parity x86_64).
    check_elfprobe "$log" || bad=1
    # ---- **KT-452** (`D2-314`): ramdisk **hai** chương trình + lệnh `run <tên>` + TAP 45.
    check_ramdisk "$log" || bad=1
    # ---- **KT-459** (`D2-318`): TCB/CSpace riêng cho `run <tên>` + shell CPL3 resume + TAP 46.
    check_run2b "$log" || bad=1
    # **KT-460** (`D2-318`, mốc 2c) — TAP 47: hai tiến trình CPL3 trên hai `CR3`, cùng VA/khác PA,
    # IPC `Call`/`Recv`/`Reply` + cap `Endpoint` thật, ca âm `#PF` đọc chéo fail-closed.
    check_ipc2c "$log" || bad=1
    # ---- **KT-417c**: đường thứ hai `syscall`/`sysret` + phủ preempt khi **đang** ở CPL3.
    check_syscall "$log" || bad=1
    check_cpl3 "$log" || bad=1
    check_switched_syscall "$log" || bad=1
    # ---- **KT-340c**: `vifast-core` trong ảnh + 6 TAP core (38..43) + dòng bằng chứng.
    check_core "$log" || bad=1
    # ---- **KT-419c** (bằng chứng, KHÔNG TAP): GIC/IOAPIC thật + `GetMsi` fail-closed.
    check_irq "$log" || bad=1
    # ---- **KT-413**: bốn hart vào `vifast-core` + bộ ca SMP dùng chung (TAP 48/49).
    check_core_smp "$log" || bad=1
    # ---- KT-276 + **KT-278**: SMP **4 hart** — mỗi dòng một lớp lỗi khác nhau.
    # `hart=N online` cho **cả ba** hart phụ: trampoline real mode chạy thật trên từng hart.
    for h in 1 2 3; do
        grep -qxF "# smp: hart=$h online" "$log" || {
            echo "# thiếu '# smp: hart=$h online' (hart phụ $h chưa vào long mode)"
            bad=1
        }
    done
    # `hart=N alive` cho **cả bốn** hart: LAPIC riêng của từng hart chạy (timer đánh thức `hlt`).
    for h in 0 1 2 3; do
        grep -qxF "# smp: hart=$h alive" "$log" || {
            echo "# thiếu '# smp: hart=$h alive' (hart $h không báo alive)"
            bad=1
        }
    done
    # **KT-278** — TSS **per-hart**: bốn địa chỉ TSS rời nhau (`distinct=Ok(())`), `tr=0x28`,
    # descriptor **busy** (`type=0x8b` — CPU đổi `0x89`→`0x8b` khi `ltr`), `ok=1`.
    grep -qE '^# smp: tss bases=\[0x[0-9a-f]+, 0x[0-9a-f]+, 0x[0-9a-f]+, 0x[0-9a-f]+\] ist1=\[0x[0-9a-f]+, 0x[0-9a-f]+, 0x[0-9a-f]+, 0x[0-9a-f]+\] distinct=Ok\(\(\)\) ist1_distinct=Ok\(\(\)\) tr=0x28 type=0x8b ok=1$' "$log" || {
        echo "# thiếu '# smp: tss bases=[…] … distinct=Ok(()) … tr=0x28 type=0x8b ok=1' (TSS per-hart)"
        bad=1
    }
    # **KT-278** — IPI: hart 1 **nhận** đúng **một** IPI vector `0x30` (đếm trong handler ngắt).
    grep -qxF '# smp: ipi recv=1 intid=0x30' "$log" || {
        echo "# thiếu '# smp: ipi recv=1 intid=0x30' (IPI không tới hart 1)"
        bad=1
    }
    # **KT-278** — bốn hart **cùng** online **và** cùng báo alive trên **cùng** mặt nạ `0xf`.
    grep -qE '^# smp: online mask=0xf alive=0xf expect=0xf harts=4 ' "$log" || {
        echo "# thiếu '# smp: online mask=0xf alive=0xf … harts=4' (bốn hart chưa cùng online+alive)"
        bad=1
    }
    # ---- **KT-413c** (D2-261): "ai chạy tiếp" do `Machine::dispatch(hart)` của `vifast-core`
    # quyết định trên **TCB thật**. Sáu TAP 22..25/29/30 giữ số hiệu; `expected.txt` không đổi.
    # Hai tệp `sched.rs` (2.162 dòng: `TASK_SEQUENCE`, hàng đợi `MH_*`, bốn stack 16 KiB) đã gỡ.
    # Mỗi lượt dispatch một dòng `# sched: tcb=t<ObjId> hart=0 prio=<p> state=Running n=<k>`.
    schedn="$(grep -cE '^# sched: tcb=t[0-9]+ hart=0 prio=[0-9]+ state=Running n=[0-9]+$' "$log" || true)"
    if [ "${schedn:-0}" -ne 8 ]; then
        echo "# dòng '# sched: tcb=t<ObjId> hart=0 prio=<p> state=Running n=<k>' xuất hiện ${schedn:-0} lần, cần đúng 8"
        bad=1
    fi
    # Lượt chọn **đầu** phải là TCB priority 3 (B): priority thật của core, không phải FIFO.
    grep -qE '^# sched: tcb=t[0-9]+ hart=0 prio=3 state=Running n=1$' "$log" || {
        echo "# thiếu '# sched: tcb=… prio=3 … n=1' (dispatch đầu không chọn priority cao nhất)"
        bad=1
    }
    # Sau khi B chặn, TCB priority 2 (C) phải được chọn — chứng minh hàng chờ core thật.
    grep -qE '^# sched: tcb=t[0-9]+ hart=0 prio=2 state=Running n=3$' "$log" || {
        echo "# thiếu '# sched: tcb=… prio=2 … n=3' (C không được chọn sau khi B chặn)"
        bad=1
    }
    # Tổng kết: đúng 8 tick / 4 TCB, có preempt thật, cả 4 TCB thức, 0 vi phạm priority.
    grep -qE '^# sched: ticks=8 tcbs=4 preempts=[1-9][0-9]* wakes=4 viol=0 sleep_viol=0$' "$log" || {
        echo "# thiếu '# sched: ticks=8 tcbs=4 preempts=… wakes=4 viol=0 sleep_viol=0'"
        bad=1
    }
    # Chặn/đánh thức trên **TCB thật** của core: `BlockedOnNotification` quan sát được, rồi `Ready`.
    grep -qE '^# sched: block tcb=t[0-9]+ hart=0 state=BlockedOnNotification$' "$log" || {
        echo "# thiếu '# sched: block … state=BlockedOnNotification' (TCB không chặn thật)"
        bad=1
    }
    grep -qE '^# sched: wake tcb=t[0-9]+ hart=0 state=Ready$' "$log" || {
        echo "# thiếu '# sched: wake … state=Ready' (TCB không thức lại)"
        bad=1
    }
    # Bộ đếm **đơn điệu** + phủ đủ bốn TCB (`delta >= 0`, `distinct = 4`).
    u_prog="$(grep -E '^# sched: progress picks=[0-9]+ distinct=[0-9]+ delta=-?[0-9]+$' "$log" || true)"
    if [ -z "$u_prog" ]; then
        echo "# thiếu '# sched: progress picks=… distinct=… delta=…'"
        bad=1
    else
        u_delta="$(printf '%s\n' "$u_prog" | sed -n 's/.*delta=\(-\{0,1\}[0-9]*\)$/\1/p')"
        if [ "${u_delta:-0}" -lt 0 ]; then
            echo "# sched progress delta=${u_delta:-0} < 0 (bộ đếm giảm)"
            bad=1
        fi
        u_distinct="$(printf '%s\n' "$u_prog" | sed -n 's/.*distinct=\([0-9]*\).*/\1/p')"
        if [ "${u_distinct:-0}" -ne 4 ]; then
            echo "# sched progress distinct=${u_distinct:-0}, cần 4 (không phải cả bốn TCB đã chạy)"
            bad=1
        fi
    fi
    grep -qE '^# sched: hart=0 picked=t[0-9]+ n=[1-9][0-9]*$' "$log" || {
        echo "# thiếu '# sched: hart=0 picked=t<ObjId> n=<k>' (hart 0 không dispatch TCB thật)"
        bad=1
    }
    # ---- Pha **bốn hart**: bằng chứng duy nhất là dòng `# core smp:` của `smp_suite::run_x64`
    # (KT-413b) — D2-261 cấm viết bản thứ hai. Khối `# core smp:` phía trên đã kiểm
    # `harts=4`, `picks` mọi hart ≥ 1, `distinct >= 2`, `double=0`, `invariants_ok=1`.
    grep -qx 'ok 23 - sched: multi-hart' "$log" || {
        echo "# thiếu 'ok 23 - sched: multi-hart' (TAP 28)"
        bad=1
    }
    # ---- **KT-316**: khoá COM1 — đúng **một** dòng `# com: lock ok=1 contended=<n>`.
    # `ok=1` đòi khoá **đã được dùng** (`acquired > 0`) **và** chưa từng có hai người trong vùng
    # găng (`overlap = 0`). Dòng bị **xen ký tự** (không khoá) sẽ không khớp mẫu ⇒ ĐỎ — đây là
    # phép kiểm trực tiếp của "một dòng log nguyên vẹn", không phải "có một dòng nào đó".
    comn="$(grep -cE '^# com: lock ok=1 contended=[0-9]+$' "$log" || true)"
    if [ "${comn:-0}" -ne 1 ]; then
        echo "# dòng '# com: lock ok=1 contended=<n>' xuất hiện ${comn:-0} lần, cần đúng 1"
        bad=1
    fi
    # ---- **KT-336a**: khoá MCS bọc lưu/tắt ngắt — hai phép đo **độc lập**.
    # (a) **Loại trừ hai ngữ cảnh**: BSP giữ khoá, hart phụ 1 thử lấy **trong handler IPI** và bị
    #     từ chối (`denied=1`, `overlap=0`, `in_cs=0`). Không phải "khoá tồn tại" mà là "hai ngữ
    #     cảnh thật không cùng vào vùng găng".
    lockmcsn="$(grep -cE '^# lock: mcs acquired=[1-9][0-9]* contended=[0-9]+ denied=1 overlap=0 in_cs=0 ok=1$' "$log" || true)"
    if [ "${lockmcsn:-0}" -ne 1 ]; then
        echo "# dòng '# lock: mcs acquired=… denied=1 overlap=0 in_cs=0 ok=1' xuất hiện ${lockmcsn:-0} lần, cần đúng 1"
        bad=1
    fi
    # (b) **Ngắt bị hoãn**: trong vùng găng `IF=0` (guard đã `cli`) IPI tự gửi **không** chạy
    #     (`during == before`); sau khi nhả khoá guard khôi phục `IF=1` và IPI **được giao**
    #     (`delivered=1`, `after > before`). Đây là bất biến của CPU, không phải cửa sổ thời gian.
    lockirqn="$(grep -cE '^# lock: irq deferred=1 delivered=1 before=[0-9]+ during=[0-9]+ after=[0-9]+ if_before=1 if_inside=0 ok=1$' "$log" || true)"
    if [ "${lockirqn:-0}" -ne 1 ]; then
        echo "# dòng '# lock: irq deferred=1 delivered=1 … if_inside=0 ok=1' xuất hiện ${lockirqn:-0} lần, cần đúng 1"
        bad=1
    fi
    grep -qE '^ok 27 - lock: mcs irq guard$' "$log" || {
        echo "# thiếu 'ok 27 - lock: mcs irq guard' (TAP 27)"
        bad=1
    }
    # ---- **KT-340a**: W^X kernel (TAP 35/36) — quyền ba đoạn đọc **từ bảng trang** + ghi vào
    # `.text` phải `#PF` (err `0x3` = P|W) và byte không đổi.
    grep -qE '^# wx: cr0_wp=1 text_end=0x[0-9a-f]+ rodata_end=0x[0-9a-f]+ data_end=0x[0-9a-f]+ text=0x[0-9a-f]{16} rodata=0x[0-9a-f]{16} data=0x[0-9a-f]{16} low=0x[0-9a-f]{16} wx_pages=[0-9]+ pt=0x[0-9a-f]+$' "$log" || {
        echo "# thiếu dòng '# wx: cr0_wp=1 … wx_pages=… pt=0x…' (W^X)"
        bad=1
    }
    grep -qE '^# wx: text write addr=0x[0-9a-f]+ err=0x3 cr2=0x[0-9a-f]+ unchanged=1$' "$log" || {
        echo "# thiếu dòng '# wx: text write … err=0x3 … unchanged=1' (ghi .text phải #PF)"
        bad=1
    }
    grep -qx 'ok 28 - wx: kernel sections' "$log" || {
        echo "# thiếu 'ok 28 - wx: kernel sections' (TAP 35)"
        bad=1
    }
    grep -qx 'ok 29 - wx: text write faults' "$log" || {
        echo "# thiếu 'ok 29 - wx: text write faults' (TAP 36)"
        bad=1
    }
    # ---- **KT-340d** — TLB shootdown đa hart + `IpiMailbox` **3/3 port** (TAP 37). Ba dòng bằng
    # chứng, mỗi dòng **đúng một lần**:
    #
    #   1. `# tlb: shootdown …` — hai phép đo trên **cùng** một VA: hart 1 (đang chạy `VSpace` của
    #      BSP) đọc lại VA sau `TlbFlush` phải ra dữ liệu **mới** (`remap_obs=0xb2b2…`, cũ là
    #      `0xa1a1…`); và hart 1 **sửa ô bảng trang** rồi gửi `TlbFlush` cho BSP, BSP phục vụ nó
    #      **trong lúc chờ ACK** (`own_wait=acked`, `chain_read=0xd4d4…`) — đúng lỗi v1 **N5**.
    #      `remap_ok=1 chain_ok=1 restored=1 ok=1` là hợp đồng của TAP 37.
    #   2. `# ipi: mailbox …` — bộ đếm hộp thư **dùng chung** (`posted/sent/drained/acked` > 0,
    #      `invalid=0`, `timeouts=0`, vector `0x30`): "đã gửi" và "đã ACK" là hai số **khác** nhau.
    #   3. `# ipi: pcid …` — lựa chọn **tắt PCID/PGE có kiểm soát** (nhánh đóng N5): `cr4_pcid=0
    #      cr4_pge=0 full_flush=1`, kèm `supported=` **đo** bằng `CPUID` (khác nhau giữa `qemu64`
    #      và `-cpu max`, hành vi phải giống nhau).
    grep -qx 'ok 30 - tlb: shootdown ap->bsp' "$log" || {
        echo "# thiếu 'ok 30 - tlb: shootdown ap->bsp' (TAP 37)"
        bad=1
    }
    n="$(grep -cE '^# tlb: shootdown ' "$log" || true)"
    [ "${n:-0}" -eq 1 ] || {
        echo "# dòng '# tlb: shootdown ' xuất hiện ${n:-0} lần, cần đúng 1"
        bad=1
    }
    line="$(grep -E '^# tlb: shootdown ' "$log" || true)"
    for want in \
        'stale=0xa1a1111122223333 remap_obs=0xb2b2444455556666' \
        'chain_obs=0xd4d4aaaabbbbcccc chain_ack=' \
        'chain_read=0xd4d4aaaabbbbcccc' \
        'peer_wait=acked own_wait=acked' \
        'remap_ok=1 chain_ok=1 restored=1 ok=1'; do
        case "$line" in
            *"$want"*) ;;
            *)
                echo "# dòng '# tlb: shootdown' không có '$want' (shootdown không hiệu lực / TAP 37 giả)"
                bad=1
                ;;
        esac
    done
    n="$(grep -cE '^# ipi: mailbox ' "$log" || true)"
    [ "${n:-0}" -eq 1 ] || {
        echo "# dòng '# ipi: mailbox ' xuất hiện ${n:-0} lần, cần đúng 1"
        bad=1
    }
    line="$(grep -E '^# ipi: mailbox ' "$log" || true)"
    echo "$line" | grep -qE 'posted=[1-9][0-9]* coalesced=[0-9]+ sent=[1-9][0-9]* drained=[1-9][0-9]* empty=[0-9]+ acked=[1-9][0-9]* invalid=0 local=[0-9]+ timeouts=0 busy=[0-9]+ vector=0x30 target=1 online=0x[0-9a-f]+ ok=1$' || {
        echo "# dòng '# ipi: mailbox' không khớp mẫu bộ đếm (sent/acked > 0, invalid=0, timeouts=0, vector=0x30, ok=1)"
        bad=1
    }
    n="$(grep -cE '^# ipi: pcid ' "$log" || true)"
    [ "${n:-0}" -eq 1 ] || {
        echo "# dòng '# ipi: pcid ' xuất hiện ${n:-0} lần, cần đúng 1"
        bad=1
    }
    line="$(grep -E '^# ipi: pcid ' "$log" || true)"
    for want in 'cr4_pcid=0' 'cr4_pge=0' 'full_flush=1' 'reason=no-pcid-per-va-invlpg'; do
        case "$line" in
            *"$want"*) ;;
            *)
                echo "# dòng '# ipi: pcid' không có '$want' (lựa chọn PCID/PGE không như thiết kế)"
                bad=1
                ;;
        esac
    done
    # ---- **KT-413c**: priority **tĩnh** + sleep/wake đo trên TCB thật — hai dòng bằng chứng với
    # giá trị **tuyệt đối** vì kịch bản là **hàm thuần của 8 lượt dispatch** (không timer, không
    # phụ thuộc host deschedule — bài học KT-308/KT-313). Mỗi dòng in **đúng một** lần.
    #
    # `first=t<ObjId>` với `prio=3` là điều kiện **priority**: TCB ưu tiên cao nhất phải thắng.
    # `preempts=3` là số lần `dispatch` **thật sự** thay một `current` (1 lần chọn lại cùng TCB +
    # 2 lần chuyển sang TCB khác) — đo trên model, không phải hằng.
    # `wakes=4` là điều kiện **sleep/wake**: cả bốn TCB đã `BlockedOnNotification` rồi `Ready`.
    prio_n="$(grep -cE '^# sched: prio first=t[0-9]+ viol=0 ticks=8 preempts=3 picks=\[1, 3, 3, 1\]$' "$log" || true)"
    if [ "${prio_n:-0}" -ne 1 ]; then
        echo "# dòng '# sched: prio first=t… viol=0 ticks=8 preempts=3 picks=[1, 3, 3, 1]' xuất hiện ${prio_n:-0} lần, cần đúng 1 (priority tĩnh, TAP 29)"
        bad=1
    fi
    # `first=` phải **đúng** TCB của dòng dispatch đầu (`prio=3`) — priority thật của core,
    # không phải một id bất kỳ được in ra.
    prio_first="$(sed -n 's/^# sched: prio first=t\([0-9]*\) .*/\1/p' "$log" | head -1)"
    disp_first="$(sed -n 's/^# sched: tcb=t\([0-9]*\) hart=0 prio=3 state=Running n=1$/\1/p' "$log" | head -1)"
    if [ -z "$prio_first" ] || [ "$prio_first" != "$disp_first" ]; then
        echo "# sched prio first=t${prio_first:-none} khác TCB prio=3 của lượt dispatch đầu (t${disp_first:-none})"
        bad=1
    fi
    sleep_n="$(grep -cE '^# sched: sleep wakes=4 viol=0 ticks=8$' "$log" || true)"
    if [ "${sleep_n:-0}" -ne 1 ]; then
        echo "# dòng '# sched: sleep wakes=4 viol=0 ticks=8' xuất hiện ${sleep_n:-0} lần, cần đúng 1 (sleep/wake, TAP 30)"
        bad=1
    fi
    # ---- marker + long mode + halt
    # Marker **nguyên văn**, đúng **một** lần (0 lần = ảnh không báo boot; 2 lần = in lặp).
    mn="$(grep -Fxc "$marker" "$log" || true)"
    if [ "${mn:-0}" -ne 1 ]; then
        echo "# marker '$marker' xuất hiện ${mn:-0} lần, cần đúng 1"
        bad=1
    fi
    # Long mode **thật**: `IA32_EFER.LMA` đọc lại sau khi bật (bit 10) — không chỉ tin asm.
    grep -q 'lma=1' "$log" || {
        echo "# thiếu 'lma=1' (long mode chưa bật thật)"
        bad=1
    }
    # Dòng halt in **trước** ACPI shutdown: chứng minh thoát sạch, không triple-fault.
    grep -qxF "$HALT_LINE" "$log" || {
        echo "# thiếu dòng halt '$HALT_LINE'"
        bad=1
    }
    if grep -q '^PANIC' "$log"; then
        echo "# log có dòng PANIC"
        bad=1
    fi
    return "$bad"
}

# ---------------------------------------------------------------- ca âm (bắt buộc)
# Chạy **cùng** `check_log` trên log tốt với kỳ vọng **sai** ⇒ phải ĐỎ. Nếu một ca âm lại XANH thì
# bộ kiểm là "dấu cao su" và runner đang PASS giả.
selftest_negative() {
    local good="$1" start="${2:-1}" fails=0 n="$2" cases=0 pos_cases=0
    local tmp="$LOGDIR/selftest"
    n=$((start - 1))
    mkdir -p "$tmp" 2>/dev/null || true
    # `check_log` giờ cần số ca TAP — ca âm dùng **đúng** kỳ vọng của lượt chạy thật.

    # (0) **ca dương đối chứng** (review hotfix MINOR-7): log tốt **phải XANH** ngay trong bộ ca.
    #     Nếu `check_log` hỏng và trả ĐỎ với mọi log thì ca này bắt được — nếu không, toàn bộ ca âm
    #     vẫn "ok" và bộ kiểm là dấu cao su theo chiều ngược.
    n=$((n + 1))
    cases=$((cases + 1))
    if check_log "$good" "$EXPECT_MARKER" "$EXPECT_TESTS" >"$tmp/pos.log" 2>&1; then
        echo "ok $n - ca dương (0): log tốt XANH (đối chứng cho các ca âm)"
    else
        echo "not ok $n - ca dương (0): log tốt ĐỎ — bộ đọc hỏng ($(head -1 "$tmp/pos.log"))"
        fails=$((fails + 1))
    fi

    # (a) marker sai
    n=$((n + 1))
    cases=$((cases + 1))
    if check_log "$good" "# viFastOs x86_64: boot BAD" "$EXPECT_TESTS" >"$tmp/a.log" 2>&1; then
        echo "not ok $n - ca âm (a): marker sai mà kiểm vẫn XANH"
        fails=$((fails + 1))
    else
        echo "ok $n - ca âm (a): marker sai ⇒ ĐỎ ($(head -1 "$tmp/a.log"))"
    fi

    # (b) ảnh **thật** in marker sai (build `--features wrong-marker`) — log do QEMU sinh, không
    #     phải log bị sửa tay. Đây là ca âm mạnh nhất: nó chứng minh runner đỏ vì **ảnh**, không
    #     phải vì kỳ vọng.
    n=$((n + 1))
    cases=$((cases + 1))
    if [ -f "$LOGDIR/boot-bad.log" ]; then
        if check_log "$LOGDIR/boot-bad.log" "$EXPECT_MARKER" "$EXPECT_TESTS" >"$tmp/b.log" 2>&1; then
            echo "not ok $n - ca âm (b): ảnh marker sai mà kiểm vẫn XANH"
            fails=$((fails + 1))
        else
            echo "ok $n - ca âm (b): ảnh marker sai ⇒ ĐỎ ($(head -1 "$tmp/b.log"))"
        fi
    else
        echo "not ok $n - ca âm (b): không có log ảnh marker sai ($LOGDIR/boot-bad.log)"
        fails=$((fails + 1))
    fi

    # (b2) **KT-340a** — đột biến W^X thật: build `--features ktest,no-wx` (tắt bảo vệ:
    # `CR0.WP=0`, `.text` RWX). Log **phải** ĐỎ, và trong log **phải** thấy `# wx: cr0_wp=0`
    # (chứng minh ảnh đột biến thật sự khác, không phải "build lại ảnh tốt"). Nếu log vẫn XANH
    # thì TAP W^X không có răng.
    n=$((n + 1))
    cases=$((cases + 1))
    WX_MUT_IMAGE="$LOGDIR/image-no-wx"
    WX_MUT_LOG="$LOGDIR/boot-no-wx.log"
    if cargo build --manifest-path "$MANIFEST" -p vifast-kbin-x86_64 --target "$TARGET" --release \
        --features ktest,no-wx --target-dir "$LOGDIR/target-no-wx" >"$LOGDIR/build-no-wx.log" 2>&1 &&
        cp "$LOGDIR/target-no-wx/$TARGET/release/vifast-kbin-x86_64" "$WX_MUT_IMAGE" 2>/dev/null; then
        qg_boot "$WX_MUT_LOG" "$TIMEOUT_DS" "$QEMU" "${QEMU_MACHINE[@]}" \
            -kernel "$WX_MUT_IMAGE" "${QEMU_NET[@]}" || true
        if check_log "$WX_MUT_LOG" "$EXPECT_MARKER" "$EXPECT_TESTS" >"$tmp/b2.log" 2>&1; then
            echo "not ok $n - ca âm (b2): ảnh đột biến no-wx mà kiểm vẫn XANH"
            fails=$((fails + 1))
        elif ! grep -q '^# wx: cr0_wp=0 ' "$WX_MUT_LOG"; then
            echo "not ok $n - ca âm (b2): log đột biến không có '# wx: cr0_wp=0' (đột biến không vào ảnh)"
            fails=$((fails + 1))
        else
            echo "ok $n - ca âm (b2): no-wx ⇒ ĐỎ + '# wx: cr0_wp=0' ($(head -1 "$tmp/b2.log"))"
        fi
    else
        echo "not ok $n - ca âm (b2): build ảnh đột biến no-wx FAIL (xem $LOGDIR/build-no-wx.log)"
        fails=$((fails + 1))
    fi

    # (c) log mất marker (mô phỏng ảnh treo trước khi in)
    n=$((n + 1))
    cases=$((cases + 1))
    grep -vF "$EXPECT_MARKER" "$good" >"$tmp/c.log" 2>/dev/null || true
    if check_log "$tmp/c.log" "$EXPECT_MARKER" "$EXPECT_TESTS" >"$tmp/c.out" 2>&1; then
        echo "not ok $n - ca âm (c): mất marker mà kiểm vẫn XANH"
        fails=$((fails + 1))
    else
        echo "ok $n - ca âm (c): mất marker ⇒ ĐỎ ($(head -1 "$tmp/c.out"))"
    fi

    # (d) log rỗng (ảnh không in gì — triple fault hoặc treo)
    n=$((n + 1))
    cases=$((cases + 1))
    : >"$tmp/d.log"
    if check_log "$tmp/d.log" "$EXPECT_MARKER" "$EXPECT_TESTS" >"$tmp/d.out" 2>&1; then
        echo "not ok $n - ca âm (d): log rỗng mà kiểm vẫn XANH"
        fails=$((fails + 1))
    else
        echo "ok $n - ca âm (d): log rỗng ⇒ ĐỎ ($(head -1 "$tmp/d.out"))"
    fi

    # (e) marker in **hai** lần (ảnh in lặp — runner phải bắt)
    n=$((n + 1))
    cases=$((cases + 1))
    { cat "$good"; printf '%s\n' "$EXPECT_MARKER"; } >"$tmp/e.log" 2>/dev/null || true
    if check_log "$tmp/e.log" "$EXPECT_MARKER" "$EXPECT_TESTS" >"$tmp/e.out" 2>&1; then
        echo "not ok $n - ca âm (e): marker 2 lần mà kiểm vẫn XANH"
        fails=$((fails + 1))
    else
        echo "ok $n - ca âm (e): marker 2 lần ⇒ ĐỎ ($(head -1 "$tmp/e.out"))"
    fi

    # (f) **mất dòng `# exc:`** (KT-261) — ảnh không chạy handler exception (hoặc handler im lặng).
    #     Đây là ca âm trực tiếp của tiêu chí "in `# exc: vec=…`": nếu runner vẫn XANH khi log
    #     không có một dòng `# exc:` nào thì toàn bộ phần KT-261 của bộ kiểm là dấu cao su.
    n=$((n + 1))
    cases=$((cases + 1))
    grep -v '^# exc: ' "$good" >"$tmp/f.log" 2>/dev/null || true
    if check_log "$tmp/f.log" "$EXPECT_MARKER" "$EXPECT_TESTS" >"$tmp/f.out" 2>&1; then
        echo "not ok $n - ca âm (f): mất dòng '# exc:' mà kiểm vẫn XANH"
        fails=$((fails + 1))
    else
        echo "ok $n - ca âm (f): mất dòng '# exc:' ⇒ ĐỎ ($(head -1 "$tmp/f.out"))"
    fi

    # (g) **sai vector** (KT-261) — `#BP` in thành `vec=4`. Bắt lớp lỗi "handler chạy nhưng đọc
    #     sai vector" (ví dụ stub đẩy nhầm số): log vẫn có `# exc:` và TAP vẫn đủ, chỉ vector sai.
    n=$((n + 1))
    cases=$((cases + 1))
    sed 's/^# exc: vec=3 /# exc: vec=4 /' "$good" >"$tmp/g.log" 2>/dev/null || true
    if check_log "$tmp/g.log" "$EXPECT_MARKER" "$EXPECT_TESTS" >"$tmp/g.out" 2>&1; then
        echo "not ok $n - ca âm (g): sai vector mà kiểm vẫn XANH"
        fails=$((fails + 1))
    else
        echo "ok $n - ca âm (g): sai vector ⇒ ĐỎ ($(head -1 "$tmp/g.out"))"
    fi

    # (h) **mất dòng `# timer:`** (KT-266) — timer không chạy hoặc handler không đếm.
    n=$((n + 1))
    cases=$((cases + 1))
    grep -v '^# timer: ' "$good" >"$tmp/h.log" 2>/dev/null || true
    if check_log "$tmp/h.log" "$EXPECT_MARKER" "$EXPECT_TESTS" >"$tmp/h.out" 2>&1; then
        echo "not ok $n - ca âm (h): mất dòng '# timer:' mà kiểm vẫn XANH"
        fails=$((fails + 1))
    else
        echo "ok $n - ca âm (h): mất dòng '# timer:' ⇒ ĐỎ ($(head -1 "$tmp/h.out"))"
    fi

    # (i) **mất dòng `# apic:`** (KT-266) — LAPIC/IOAPIC không được đọc.
    n=$((n + 1))
    cases=$((cases + 1))
    grep -v '^# apic: ' "$good" >"$tmp/i.log" 2>/dev/null || true
    if check_log "$tmp/i.log" "$EXPECT_MARKER" "$EXPECT_TESTS" >"$tmp/i.out" 2>&1; then
        echo "not ok $n - ca âm (i): mất dòng '# apic:' mà kiểm vẫn XANH"
        fails=$((fails + 1))
    else
        echo "ok $n - ca âm (i): mất dòng '# apic:' ⇒ ĐỎ ($(head -1 "$tmp/i.out"))"
    fi

    # (j) **KT-270** — thiếu **cả** dòng `# umode:` (ảnh không `iretq` xuống ring 3 / không xử
    #     lý `int 0x80`). Đây là ca âm trực tiếp của tiêu chí "in `# umode: ring3 ran …`".
    n=$((n + 1))
    cases=$((cases + 1))
    grep -vF '# umode: ' "$good" >"$tmp/j.log" 2>/dev/null || true
    if check_log "$tmp/j.log" "$EXPECT_MARKER" "$EXPECT_TESTS" >"$tmp/j.out" 2>&1; then
        echo "not ok $n - ca âm (j): thiếu dòng '# umode:' mà kiểm vẫn XANH"
        fails=$((fails + 1))
    else
        echo "ok $n - ca âm (j): thiếu dòng '# umode:' ⇒ ĐỎ ($(head -1 "$tmp/j.out"))"
    fi

    # (l) **KT-276** — mất **cả** ba dòng `# smp:` (ảnh không đánh thức được hart phụ / hart phụ
    # không vào long mode). Đây là ca âm trực tiếp của tiêu chí "in `# smp: hart=1 online` …".
    n=$((n + 1))
    cases=$((cases + 1))
    grep -v '^# smp: ' "$good" >"$tmp/l.log" 2>/dev/null || true
    if check_log "$tmp/l.log" "$EXPECT_MARKER" "$EXPECT_TESTS" >"$tmp/l.out" 2>&1; then
        echo "not ok $n - ca âm (l): mất dòng '# smp:' mà kiểm vẫn XANH"
        fails=$((fails + 1))
    else
        echo "ok $n - ca âm (l): mất dòng '# smp:' ⇒ ĐỎ ($(head -1 "$tmp/l.out"))"
    fi

    # (m) **KT-278** — mất dòng `# smp: ipi recv=` (IPI không tới hart đích). Đây là ca âm trực
    #     tiếp của tiêu chí "in `# smp: ipi recv=1 intid=0x30`": nếu runner vẫn XANH khi log không
    #     có dòng ấy thì phần IPI của bộ kiểm là dấu cao su.
    n=$((n + 1))
    cases=$((cases + 1))
    grep -v '^# smp: ipi recv=' "$good" >"$tmp/m.log" 2>/dev/null || true
    if check_log "$tmp/m.log" "$EXPECT_MARKER" "$EXPECT_TESTS" >"$tmp/m.out" 2>&1; then
        echo "not ok $n - ca âm (m): mất dòng '# smp: ipi recv=' mà kiểm vẫn XANH"
        fails=$((fails + 1))
    else
        echo "ok $n - ca âm (m): mất dòng '# smp: ipi recv=' ⇒ ĐỎ ($(head -1 "$tmp/m.out"))"
    fi

    # (n) **KT-286** — mất **cả** ba dòng `# sched:` (timer không chuyển ngữ cảnh / scheduler
    #     không nhường lại `main`). Đây là ca âm trực tiếp của tiêu chí "in `# sched: switch …`".
    n=$((n + 1))
    cases=$((cases + 1))
    grep -v '^# sched: ' "$good" >"$tmp/n.log" 2>/dev/null || true
    if check_log "$tmp/n.log" "$EXPECT_MARKER" "$EXPECT_TESTS" >"$tmp/n.out" 2>&1; then
        echo "not ok $n - ca âm (n): mất dòng '# sched:' mà kiểm vẫn XANH"
        fails=$((fails + 1))
    else
        echo "ok $n - ca âm (n): mất dòng '# sched:' ⇒ ĐỎ ($(head -1 "$tmp/n.out"))"
    fi

    # (p) **KT-304** — tác vụ ring 3 **không chạy lại**: log tốt bị sửa `resumed=0` (bị preempt
    #     nhưng `schedule()` không chọn lại). Đây là ca âm trực tiếp của tiêu chí "nó chạy lại ở
    #     ring 3": nếu runner vẫn XANH khi `resumed=0` thì phép kiểm mới là dấu cao su.
    n=$((n + 1))
    cases=$((cases + 1))
    grep -v '^# sched: wake ' "$good" >"$tmp/p.log" 2>/dev/null || true
    if check_log "$tmp/p.log" "$EXPECT_MARKER" "$EXPECT_TESTS" >"$tmp/p.out" 2>&1; then
        echo "not ok $n - ca âm (p): mất bằng chứng wake (TCB không thức lại) mà kiểm vẫn XANH"
        fails=$((fails + 1))
    else
        echo "ok $n - ca âm (p): mất bằng chứng wake ⇒ ĐỎ ($(head -1 "$tmp/p.out"))"
    fi

    # (q) **KT-413c** — TCB **không thật sự chặn**: log tốt bị sửa `state=BlockedOnNotification`
    #     → `state=Ready` ở dòng `# sched: block`. Nếu runner vẫn XANH thì "chặn trên TCB thật"
    #     chỉ là chữ in, không phải điều kiện được kiểm.
    n=$((n + 1))
    cases=$((cases + 1))
    sed 's/^\(# sched: block .*\)state=BlockedOnNotification$/\1state=Ready/' "$good" >"$tmp/q.log" 2>/dev/null || true
    if check_log "$tmp/q.log" "$EXPECT_MARKER" "$EXPECT_TESTS" >"$tmp/q.out" 2>&1; then
        echo "not ok $n - ca âm (q): TCB chưa chặn (state=Ready) mà kiểm vẫn XANH"
        fails=$((fails + 1))
    else
        echo "ok $n - ca âm (q): TCB chưa chặn (state=Ready) ⇒ ĐỎ ($(head -1 "$tmp/q.out"))"
    fi

    # (r) **KT-413c** — bộ đếm **giảm**: log tốt bị sửa dòng `# sched: progress` thành
    #     `picks=8 distinct=4 delta=-8`. Bộ đếm lượt chọn đơn điệu là bất biến thật; giảm ⇒ ĐỎ.
    n=$((n + 1))
    cases=$((cases + 1))
    sed 's/^# sched: progress .*$/# sched: progress picks=8 distinct=4 delta=-8/' "$good" >"$tmp/r.log" 2>/dev/null || true
    if check_log "$tmp/r.log" "$EXPECT_MARKER" "$EXPECT_TESTS" >"$tmp/r.out" 2>&1; then
        echo "not ok $n - ca âm (r): bộ đếm giảm (last < first) mà kiểm vẫn XANH"
        fails=$((fails + 1))
    else
        echo "ok $n - ca âm (r): bộ đếm giảm (last < first) ⇒ ĐỎ ($(head -1 "$tmp/r.out"))"
    fi

    # (s) **KT-413c** — hart 0 **chưa dispatch** TCB nào (`n=0`): log tốt bị sửa `n=<k>` →
    #     `n=0` ở dòng `# sched: hart=0 picked=…`. `n > 0` là bằng chứng "đã chọn TCB thật";
    #     `n=0` nghĩa là phép đo vô nghĩa ⇒ ĐỎ.
    n=$((n + 1))
    cases=$((cases + 1))
    sed 's/^\(# sched: hart=0 picked=t[0-9]* \)n=[1-9][0-9]*$/\1n=0/' "$good" >"$tmp/s.log" 2>/dev/null || true
    if check_log "$tmp/s.log" "$EXPECT_MARKER" "$EXPECT_TESTS" >"$tmp/s.out" 2>&1; then
        echo "not ok $n - ca âm (s): n=0 (hart chưa dispatch TCB nào) mà kiểm vẫn XANH"
        fails=$((fails + 1))
    else
        echo "ok $n - ca âm (s): n=0 (hart chưa dispatch TCB nào) ⇒ ĐỎ ($(head -1 "$tmp/s.out"))"
    fi

    # (t) **KT-413c** — **chỉ BSP dispatch**: sửa dòng `# core smp:` thành `picks=[1, 0, 0, 0]` —
    #     mọi hart phải chọn ≥ 1. Đây là ca âm trực tiếp của tiêu chí "bốn hart cùng dispatch":
    #     nếu runner vẫn XANH thì "nhiều hart" chỉ là chữ in, không phải phép đo.
    n=$((n + 1))
    cases=$((cases + 1))
    sed 's/^# core smp: harts=4 picks=\[[0-9]*, [0-9]*, [0-9]*, [0-9]*\]/# core smp: harts=4 picks=[1, 0, 0, 0]/' \
        "$good" >"$tmp/t.log" 2>/dev/null || true
    if check_log "$tmp/t.log" "$EXPECT_MARKER" "$EXPECT_TESTS" >"$tmp/t.out" 2>&1; then
        echo "not ok $n - ca âm (t): chỉ BSP dispatch (picks=[1, 0, 0, 0]) mà kiểm vẫn XANH"
        fails=$((fails + 1))
    else
        echo "ok $n - ca âm (t): chỉ BSP dispatch ⇒ ĐỎ ($(head -1 "$tmp/t.out"))"
    fi

    # (u) **KT-413c** — **chỉ 2 hart dispatch**: sửa dòng `# core smp:` thành
    #     `picks=[3, 3, 0, 0]` — đây là ca âm **trực tiếp** của tiêu chí "cả **bốn** hart
    #     vào pha": nếu runner vẫn XANH khi chỉ hai hart chọn thì "bốn hart" chỉ là chữ in.
    n=$((n + 1))
    cases=$((cases + 1))
    sed 's/^# core smp: harts=4 picks=\[[0-9]*, [0-9]*, [0-9]*, [0-9]*\]/# core smp: harts=4 picks=[3, 3, 0, 0]/' \
        "$good" >"$tmp/u.log" 2>/dev/null || true
    if check_log "$tmp/u.log" "$EXPECT_MARKER" "$EXPECT_TESTS" >"$tmp/u.out" 2>&1; then
        echo "not ok $n - ca âm (u): chỉ 2 hart dispatch (picks=[3, 3, 0, 0]) mà kiểm vẫn XANH"
        fails=$((fails + 1))
    else
        echo "ok $n - ca âm (u): chỉ 2 hart dispatch ⇒ ĐỎ ($(head -1 "$tmp/u.out"))"
    fi

    # (v) **KT-413c** — `double=1`: một TCB bị **hai** hart cùng giữ. Bất biến `double=0` của
    #     `smp_suite::run_x64` (KT-413b) là điều kiện sống còn của bốn hart;
    #     nếu runner vẫn XANH thì bản sửa KT-313 đã **bỏ mất** phép kiểm thay vì thay nó.
    n=$((n + 1))
    cases=$((cases + 1))
    sed 's/^\(# core smp: .*\) double=0 /\1 double=1 /' "$good" >"$tmp/v.log" 2>/dev/null || true
    if check_log "$tmp/v.log" "$EXPECT_MARKER" "$EXPECT_TESTS" >"$tmp/v.out" 2>&1; then
        echo "not ok $n - ca âm (v): double-pick (double=1) mà kiểm vẫn XANH"
        fails=$((fails + 1))
    else
        echo "ok $n - ca âm (v): double-pick (double=1) ⇒ ĐỎ ($(head -1 "$tmp/v.out"))"
    fi

    # (w) **KT-316** — **không khoá ⇒ xen ký tự**: log tốt bị ghép dòng `# com: lock …` với
    #     `# sched: ticks=10 tcbs=3` — đúng triệu chứng soak vòng 21. Nếu runner vẫn XANH thì
    #     "một dòng nguyên vẹn" chỉ là lời nói, không phải điều kiện được kiểm.
    n=$((n + 1))
    cases=$((cases + 1))
    sed 's/^\(# com: lock ok=1 contended=[0-9]*\)$/\1# sched: ticks=10 tcbs=3/' \
        "$good" >"$tmp/w.log" 2>/dev/null || true
    if check_log "$tmp/w.log" "$EXPECT_MARKER" "$EXPECT_TESTS" >"$tmp/w.out" 2>&1; then
        echo "not ok $n - ca âm (w): dòng '# com:' bị xen ký tự mà kiểm vẫn XANH"
        fails=$((fails + 1))
    else
        echo "ok $n - ca âm (w): dòng '# com:' bị xen ký tự ⇒ ĐỎ ($(head -1 "$tmp/w.out"))"
    fi

    # (x) **KT-413c** — **priority sai**: `# sched: prio first=t<ObjId>` bị sửa `first=t0` (không
    #     còn khớp TCB `prio=3` của lượt dispatch đầu). Nếu runner vẫn XANH thì "priority tĩnh"
    #     chỉ là bảng in ra, không phải điều kiện được kiểm.
    n=$((n + 1))
    cases=$((cases + 1))
    sed 's/^\(# sched: prio first=\)t[0-9]*/\1t0/' "$good" >"$tmp/x.log" 2>/dev/null || true
    if check_log "$tmp/x.log" "$EXPECT_MARKER" "$EXPECT_TESTS" >"$tmp/x.out" 2>&1; then
        echo "not ok $n - ca âm (x): priority sai (first=t0) mà kiểm vẫn XANH"
        fails=$((fails + 1))
    else
        echo "ok $n - ca âm (x): priority sai (first=t0) ⇒ ĐỎ ($(head -1 "$tmp/x.out"))"
    fi

    # (y) **KT-413c** — **sai số TCB thức**: dòng `# sched: sleep` bị sửa `wakes=4` → `wakes=3`.
    #     Nếu runner vẫn XANH thì "cả bốn TCB thức lại" chỉ là chữ in.
    n=$((n + 1))
    cases=$((cases + 1))
    sed 's/^# sched: sleep .*$/# sched: sleep wakes=3 viol=0 ticks=8/' \
        "$good" >"$tmp/y.log" 2>/dev/null || true
    if check_log "$tmp/y.log" "$EXPECT_MARKER" "$EXPECT_TESTS" >"$tmp/y.out" 2>&1; then
        echo "not ok $n - ca âm (y): sleep(0) không thức (wakes=3) mà kiểm vẫn XANH"
        fails=$((fails + 1))
    else
        echo "ok $n - ca âm (y): sleep(0) không thức (wakes=3) ⇒ ĐỎ ($(head -1 "$tmp/y.out"))"
    fi

    # (z) **KT-413c** — **sai số tick**: dòng `# sched: prio` bị sửa `ticks=8` → `ticks=48`.
    #     Nếu runner vẫn XANH thì kịch bản 8 lượt dispatch không được kiểm đúng số.
    n=$((n + 1))
    cases=$((cases + 1))
    sed 's/^\(# sched: prio .*\)ticks=8 /\1ticks=48 /' "$good" >"$tmp/z.log" 2>/dev/null || true
    if check_log "$tmp/z.log" "$EXPECT_MARKER" "$EXPECT_TESTS" >"$tmp/z.out" 2>&1; then
        echo "not ok $n - ca âm (z): ticks sai (ticks=48) mà kiểm vẫn XANH"
        fails=$((fails + 1))
    else
        echo "ok $n - ca âm (z): ticks sai (ticks=48) ⇒ ĐỎ ($(head -1 "$tmp/z.out"))"
    fi

    # (dd) **KT-336a** — **mất dòng `# lock: irq`**: log tốt bị xoá dòng bằng chứng ngắt bị hoãn.
    #      Theo **luật 2** (`k6-test-invariants.md` §2), ca âm phải **chứng minh đã phá** — mẫu
    #      không khớp ⇒ ca **ĐỎ** ("không đột biến được"), không được im lặng xanh.
    n=$((n + 1))
    cases=$((cases + 1))
    li_before="$(grep -c -F '# lock: irq ' "$good" || true)"
    grep -v -F '# lock: irq ' "$good" >"$tmp/dd.log" 2>/dev/null || true
    li_after="$(grep -c -F '# lock: irq ' "$tmp/dd.log" || true)"
    if [ "${li_before:-0}" -lt 1 ] || [ "${li_after:-0}" -ne 0 ]; then
        echo "not ok $n - ca âm (dd): KHÔNG đột biến được dòng '# lock: irq' (trước=${li_before:-0} sau=${li_after:-0})"
        fails=$((fails + 1))
    elif check_log "$tmp/dd.log" "$EXPECT_MARKER" "$EXPECT_TESTS" >"$tmp/dd.out" 2>&1; then
        echo "not ok $n - ca âm (dd): mất dòng '# lock: irq' mà kiểm vẫn XANH"
        fails=$((fails + 1))
    else
        echo "ok $n - ca âm (dd): mất dòng '# lock: irq' ⇒ ĐỎ ($(head -1 "$tmp/dd.out"))"
    fi

    # (hh) **KT-419c** — mất dòng `# irq: arch=x86_64` (cầu nối IOAPIC không chạy hoặc ảnh
    #      không in bằng chứng): 6 TAP core vẫn `ok` nếu chỉ tin lời U-mode ⇒ phải ĐỎ. Bằng
    #      chứng, **không** TAP; ca âm chứng minh đã phá được dòng (luật 2).
    n=$((n + 1))
    cases=$((cases + 1))
    irq_before="$(grep -c -F '# irq: arch=x86_64 ' "$good" || true)"
    grep -v -F '# irq: arch=x86_64 ' "$good" >"$tmp/hh.log" 2>/dev/null || true
    irq_after="$(grep -c -F '# irq: arch=x86_64 ' "$tmp/hh.log" || true)"
    if [ "${irq_before:-0}" -lt 1 ] || [ "${irq_after:-0}" -ne 0 ]; then
        echo "not ok $n - ca âm (hh): KHÔNG đột biến được dòng '# irq: arch=x86_64' (trước=${irq_before:-0} sau=${irq_after:-0})"
        fails=$((fails + 1))
    elif check_log "$tmp/hh.log" "$EXPECT_MARKER" "$EXPECT_TESTS" >"$tmp/hh.out" 2>&1; then
        echo "not ok $n - ca âm (hh): mất dòng '# irq: arch=x86_64' mà kiểm vẫn XANH"
        fails=$((fails + 1))
    else
        echo "ok $n - ca âm (hh): mất dòng '# irq: arch=x86_64' ⇒ ĐỎ ($(head -1 "$tmp/hh.out"))"
    fi

    # (ee) **KT-336a** — **ngắt không bị hoãn** (`deferred=0`): đúng ca đột biến `mut-no-irq` (bỏ
    #      `cli`). Nếu runner vẫn XANH thì phép đo "ngắt bị hoãn" chỉ là chữ in, không có răng.
    n=$((n + 1))
    cases=$((cases + 1))
    sed 's/^\(# lock: irq \)deferred=1 /\1deferred=0 /' "$good" >"$tmp/ee.log" 2>/dev/null || true
    ee_mut="$(grep -cE '^# lock: irq deferred=0 ' "$tmp/ee.log" || true)"
    if [ "${ee_mut:-0}" -ne 1 ]; then
        echo "not ok $n - ca âm (ee): KHÔNG đột biến được 'deferred=1' → 'deferred=0'"
        fails=$((fails + 1))
    elif check_log "$tmp/ee.log" "$EXPECT_MARKER" "$EXPECT_TESTS" >"$tmp/ee.out" 2>&1; then
        echo "not ok $n - ca âm (ee): deferred=0 (ngắt không bị hoãn) mà kiểm vẫn XANH"
        fails=$((fails + 1))
    else
        echo "ok $n - ca âm (ee): ngắt không bị hoãn (deferred=0) ⇒ ĐỎ ($(head -1 "$tmp/ee.out"))"
    fi

    # (ff) **KT-402b** (D2-260 mục 5) — **không có bảng ACPI** (`-M q35,acpi=off`): `detect` phải
    #      **fail-closed có tên**, và lỗi phải là `missing-table:acpi-tables` — chứng minh nhánh
    #      fallback `fw_cfg` **đã chạy** (bản trước khi vá chết ở `missing-table:rsdp`, tức chưa
    #      từng đọc `etc/acpi/tables`). Không có đường rơi về hằng số QEMU.
    n=$((n + 1))
    cases=$((cases + 1))
    if [ ! -f "$LOGDIR/boot-noacpi.log" ]; then
        echo "not ok $n - ca âm (ff): không có log boot không ACPI ($LOGDIR/boot-noacpi.log)"
        fails=$((fails + 1))
    elif ! grep -qxF '# bootinfo: fail-closed err=missing-table:acpi-tables' "$LOGDIR/boot-noacpi.log"; then
        echo "not ok $n - ca âm (ff): thiếu '# bootinfo: fail-closed err=missing-table:acpi-tables' (nhánh fw_cfg chưa chạy?)"
        fails=$((fails + 1))
    elif grep -q '^ok 1 - ' "$LOGDIR/boot-noacpi.log"; then
        echo "not ok $n - ca âm (ff): không có bảng ACPI mà ảnh vẫn chạy tiếp (có 'ok 1 - ')"
        fails=$((fails + 1))
    else
        echo "ok $n - ca âm (ff): không có bảng ACPI ⇒ '# bootinfo: fail-closed err=missing-table:acpi-tables' + halt"
    fi

    # ---- **KT-417c hotfix X3** — bốn ca âm cho **bằng chứng "đã vào từ CPL3"** của cửa nhanh.
    # Trước hotfix: `cs` là hằng `sysret_cs()` nên log `cs=0x23 user=1` **không thể** đỏ khi
    # `cs`/`rip` giả (audit X3). Mỗi ca dưới đây **tự khẳng định đã phá được** dòng (luật 2): nếu
    # mẫu không khớp thì ca là "không đột biến được" (ĐỎ), không được im lặng xanh.
    #
    # (gg) **cs tự khai**: `cs=0x0` (sentinel) → `cs=0x23` — đúng giá trị bản KT-417c cũ truyền
    #      xuống. Cửa nhanh **không có CS** ⇒ tự khai selector user phải bị từ chối.
    n=$((n + 1))
    cases=$((cases + 1))
    sed 's/^\(# syscall: ran .*\) cs=0x0 /\1 cs=0x23 /' "$good" >"$tmp/gg.log" 2>/dev/null || true
    gg_mut="$(grep -cE '^# syscall: ran .* cs=0x23 ' "$tmp/gg.log" || true)"
    if [ "${gg_mut:-0}" -ne 1 ]; then
        echo "not ok $n - ca âm (gg): KHÔNG đột biến được 'cs=0x0' → 'cs=0x23' (cửa nhanh)"
        fails=$((fails + 1))
    elif check_log "$tmp/gg.log" "$EXPECT_MARKER" "$EXPECT_TESTS" >"$tmp/gg.out" 2>&1; then
        echo "not ok $n - ca âm (gg): cs tự khai (cs=0x23) ở cửa nhanh mà kiểm vẫn XANH"
        fails=$((fails + 1))
    elif ! grep -qF "cs=0x0" "$tmp/gg.out"; then
        echo "not ok $n - ca âm (gg): ĐỎ nhưng KHÔNG phải lý do 'cs=0x0 (sentinel)'"
        fails=$((fails + 1))
    else
        echo "ok $n - ca âm (gg): cs tự khai ở cửa nhanh (cs=0x23) ⇒ ĐỎ ($(head -1 "$tmp/gg.out"))"
    fi

    # (hh) **rip giả**: RIP trả về bị sửa thành `0x8` (địa chỉ kernel, ngoài dải mã user). `user=1`
    #      chỉ được suy từ `rip` trong dải mã user ⇒ phải ĐỎ.
    n=$((n + 1))
    cases=$((cases + 1))
    sed 's/^\(# syscall: ran .*\) rip=0x[0-9a-f]* /\1 rip=0x8 /' "$good" >"$tmp/hh.log" 2>/dev/null || true
    hh_mut="$(grep -cE '^# syscall: ran .* rip=0x8 ' "$tmp/hh.log" || true)"
    if [ "${hh_mut:-0}" -ne 1 ]; then
        echo "not ok $n - ca âm (hh): KHÔNG đột biến được 'rip=<hex>' → 'rip=0x8' (cửa nhanh)"
        fails=$((fails + 1))
    elif check_log "$tmp/hh.log" "$EXPECT_MARKER" "$EXPECT_TESTS" >"$tmp/hh.out" 2>&1; then
        echo "not ok $n - ca âm (hh): rip ngoài dải mã user mà kiểm vẫn XANH"
        fails=$((fails + 1))
    elif ! grep -qF "NGOÀI dải mã user" "$tmp/hh.out"; then
        echo "not ok $n - ca âm (hh): ĐỎ nhưng KHÔNG phải lý do 'NGOÀI dải mã user'"
        fails=$((fails + 1))
    else
        echo "ok $n - ca âm (hh): rip ngoài dải mã user (0x8) ⇒ ĐỎ ($(head -1 "$tmp/hh.out"))"
    fi

    # (ii) **SYSRET selector sai**: `retcs=0x23` → `0x18` (GDT chưa đảo / `STAR` ghi sai). Pin giá
    #      trị (test-audit G3) ⇒ phải ĐỎ.
    n=$((n + 1))
    cases=$((cases + 1))
    sed 's/^\(# syscall: msr .*\) retcs=0x23 /\1 retcs=0x18 /' "$good" >"$tmp/ii.log" 2>/dev/null || true
    ii_mut="$(grep -cE '^# syscall: msr .* retcs=0x18 ' "$tmp/ii.log" || true)"
    if [ "${ii_mut:-0}" -ne 1 ]; then
        echo "not ok $n - ca âm (ii): KHÔNG đột biến được 'retcs=0x23' → '0x18'"
        fails=$((fails + 1))
    elif check_log "$tmp/ii.log" "$EXPECT_MARKER" "$EXPECT_TESTS" >"$tmp/ii.out" 2>&1; then
        echo "not ok $n - ca âm (ii): SYSRET selector sai (retcs=0x18) mà kiểm vẫn XANH"
        fails=$((fails + 1))
    elif ! grep -qF "pin STAR/SYSRET selector" "$tmp/ii.out"; then
        echo "not ok $n - ca âm (ii): ĐỎ nhưng KHÔNG phải lý do 'pin STAR/SYSRET selector'"
        fails=$((fails + 1))
    else
        echo "ok $n - ca âm (ii): SYSRET selector sai (retcs=0x18) ⇒ ĐỎ ($(head -1 "$tmp/ii.out"))"
    fi

    # (jj) **GS.base đo tại cửa vào sai** (audit X2 vòng 2): `gs=<gs_scratch>` (đo **sau** `swapgs`
    #      của stub) → `0xdeadbeef`. Runner so **bằng** `gs_scratch` của dòng msr ⇒ phải ĐỎ; đây
    #      là phép kiểm thay cho `ug` cũ (chỉ in lại giá trị `enter_user` vừa ghi nên luôn 0x0).
    n=$((n + 1))
    cases=$((cases + 1))
    sed 's/^\(# syscall: ran .*\) gs=0x[0-9a-f]*$/\1 gs=0xdeadbeef/' "$good" >"$tmp/jj.log" 2>/dev/null || true
    jj_mut="$(grep -cE '^# syscall: ran .* gs=0xdeadbeef$' "$tmp/jj.log" || true)"
    if [ "${jj_mut:-0}" -ne 1 ]; then
        echo "not ok $n - ca âm (jj): KHÔNG đột biến được 'gs=<hex>' → 'gs=0xdeadbeef' (cửa nhanh)"
        fails=$((fails + 1))
    elif check_log "$tmp/jj.log" "$EXPECT_MARKER" "$EXPECT_TESTS" >"$tmp/jj.out" 2>&1; then
        echo "not ok $n - ca âm (jj): GS.base tại cửa vào lệch gs_scratch mà kiểm vẫn XANH"
        fails=$((fails + 1))
    elif ! grep -qF "khác gs_scratch" "$tmp/jj.out"; then
        echo "not ok $n - ca âm (jj): ĐỎ nhưng KHÔNG phải lý do 'khác gs_scratch'"
        fails=$((fails + 1))
    else
        echo "ok $n - ca âm (jj): GS.base cửa vào lệch gs_scratch (0xdeadbeef) ⇒ ĐỎ ($(head -1 "$tmp/jj.out"))"
    fi

    # (kk) **cs của `int 0x80` sai**: `cs=0x23` → `0x1b` (GDT cũ / chưa đảo) — cửa `int 0x80` có
    #      CS **do CPU đẩy**, nên đây là phép so giá trị đo với selector `# umode: iretq`.
    n=$((n + 1))
    cases=$((cases + 1))
    sed 's/^\(# umode: int80 .*\) cs=0x23 /\1 cs=0x1b /' "$good" >"$tmp/kk.log" 2>/dev/null || true
    kk_mut="$(grep -cE '^# umode: int80 .* cs=0x1b ' "$tmp/kk.log" || true)"
    if [ "${kk_mut:-0}" -ne 1 ]; then
        echo "not ok $n - ca âm (kk): KHÔNG đột biến được 'cs=0x23' → 'cs=0x1b' (int 0x80)"
        fails=$((fails + 1))
    elif check_log "$tmp/kk.log" "$EXPECT_MARKER" "$EXPECT_TESTS" >"$tmp/kk.out" 2>&1; then
        echo "not ok $n - ca âm (kk): cs của int 0x80 sai (0x1b) mà kiểm vẫn XANH"
        fails=$((fails + 1))
    elif ! grep -qF "cs do CPU đẩy" "$tmp/kk.out"; then
        echo "not ok $n - ca âm (kk): ĐỎ nhưng KHÔNG phải lý do 'cs do CPU đẩy'"
        fails=$((fails + 1))
    else
        echo "ok $n - ca âm (kk): cs của int 0x80 sai (0x1b) ⇒ ĐỎ ($(head -1 "$tmp/kk.out"))"
    fi

    # (ll) **rip của `int 0x80` ngoài dải mã user**: `rip` (lệnh kế tiếp `int 0x80`) → `0x8`.
    n=$((n + 1))
    cases=$((cases + 1))
    sed 's/^\(# umode: int80 .*\) rip=0x[0-9a-f]* /\1 rip=0x8 /' "$good" >"$tmp/ll.log" 2>/dev/null || true
    ll_mut="$(grep -cE '^# umode: int80 .* rip=0x8 ' "$tmp/ll.log" || true)"
    if [ "${ll_mut:-0}" -ne 1 ]; then
        echo "not ok $n - ca âm (ll): KHÔNG đột biến được 'rip=<hex>' → 'rip=0x8' (int 0x80)"
        fails=$((fails + 1))
    elif check_log "$tmp/ll.log" "$EXPECT_MARKER" "$EXPECT_TESTS" >"$tmp/ll.out" 2>&1; then
        echo "not ok $n - ca âm (ll): rip của int 0x80 ngoài dải mã user mà kiểm vẫn XANH"
        fails=$((fails + 1))
    elif ! grep -qF "NGOÀI dải mã user" "$tmp/ll.out"; then
        echo "not ok $n - ca âm (ll): ĐỎ nhưng KHÔNG phải lý do 'NGOÀI dải mã user'"
        fails=$((fails + 1))
    else
        echo "ok $n - ca âm (ll): rip của int 0x80 ngoài dải mã user ⇒ ĐỎ ($(head -1 "$tmp/ll.out"))"
    fi

    # (mm) **KT-424 #0** — `Switched` phải đến từ cửa `syscall`. Đổi `via=syscall` → `via=int80`
    #      (bản trước hotfix, pha core chỉ dùng `int 0x80` ⇒ nhánh resume cửa nhanh chưa từng chạy) ⇒ ĐỎ.
    n=$((n + 1))
    cases=$((cases + 1))
    sed 's/^\(# umode: switched \)via=syscall /\1via=int80 /' "$good" >"$tmp/mm.log" 2>/dev/null || true
    mm_mut="$(grep -cE '^# umode: switched via=int80 ' "$tmp/mm.log" || true)"
    if [ "${mm_mut:-0}" -ne 1 ]; then
        echo "not ok $n - ca âm (mm): KHÔNG đột biến được 'via=syscall' → 'via=int80'"
        fails=$((fails + 1))
    elif check_log "$tmp/mm.log" "$EXPECT_MARKER" "$EXPECT_TESTS" >"$tmp/mm.out" 2>&1; then
        echo "not ok $n - ca âm (mm): Switched từ int80 mà kiểm vẫn XANH"
        fails=$((fails + 1))
    elif ! grep -qF "via=syscall" "$tmp/mm.out"; then
        echo "not ok $n - ca âm (mm): ĐỎ nhưng KHÔNG phải lý do 'via=syscall'"
        fails=$((fails + 1))
    else
        echo "ok $n - ca âm (mm): Switched từ int80 ⇒ ĐỎ ($(head -1 "$tmp/mm.out"))"
    fi

    # (nn) **KT-432b** — mất bằng chứng `# umode: exec` (probe CPL3 không chạy xong) ⇒ ĐỎ dù
    #      TAP 44 vẫn là dòng `ok` (bản sao của lỗi "không đo được cửa vào CPL3").
    n=$((n + 1))
    cases=$((cases + 1))
    sed '/^# umode: exec entry=0x70400000 /d' "$good" >"$tmp/nn.log" 2>/dev/null || true
    nn_mut="$(grep -cE '^# umode: exec entry=0x70400000 ' "$tmp/nn.log" || true)"
    if [ "${nn_mut:-0}" -ne 0 ]; then
        echo "not ok $n - ca âm (nn): KHÔNG đột biến được (xoá dòng '# umode: exec')"
        fails=$((fails + 1))
    elif check_log "$tmp/nn.log" "$EXPECT_MARKER" "$EXPECT_TESTS" >"$tmp/nn.out" 2>&1; then
        echo "not ok $n - ca âm (nn): mất bằng chứng '# umode: exec' mà kiểm vẫn XANH"
        fails=$((fails + 1))
    elif ! grep -qF "umode: exec" "$tmp/nn.out"; then
        echo "not ok $n - ca âm (nn): ĐỎ nhưng KHÔNG phải lý do 'umode: exec'"
        fails=$((fails + 1))
    else
        echo "ok $n - ca âm (nn): mất '# umode: exec' ⇒ ĐỎ ($(head -1 "$tmp/nn.out"))"
    fi

    # (oo) **KT-432b** — ca âm ELF (sai `e_machine`) bị **nhận** thay vì từ chối (`neg_machine=20`
    #      → `neg_machine=0`) ⇒ ĐỎ: chứng minh mã `WrongMachine` 20 là **điều kiện đo**, không
    #      phải chuỗi trang trí trong dòng log.
    n=$((n + 1))
    cases=$((cases + 1))
    sed 's/neg_machine=20/neg_machine=0/' "$good" >"$tmp/oo.log" 2>/dev/null || true
    oo_mut="$(grep -c 'neg_machine=0' "$tmp/oo.log" || true)"
    if [ "${oo_mut:-0}" -ne 2 ]; then
        echo "not ok $n - ca âm (oo): KHÔNG đột biến được 'neg_machine=20' → 'neg_machine=0' (mut=$oo_mut)"
        fails=$((fails + 1))
    elif check_log "$tmp/oo.log" "$EXPECT_MARKER" "$EXPECT_TESTS" >"$tmp/oo.out" 2>&1; then
        echo "not ok $n - ca âm (oo): ELF sai e_machine mà kiểm vẫn XANH"
        fails=$((fails + 1))
    elif ! grep -qF "neg_machine=20" "$tmp/oo.out"; then
        echo "not ok $n - ca âm (oo): ĐỎ nhưng KHÔNG phải lý do 'neg_machine=20'"
        fails=$((fails + 1))
    else
        echo "ok $n - ca âm (oo): ELF sai e_machine ⇒ ĐỎ ($(head -1 "$tmp/oo.out"))"
    fi

    # (pp) **KT-452** (`D2-314`, mốc 2a) — xoá dòng ca âm **có tên** của lệnh `run <tên>`:
    # `check_log` vẫn thấy plan `1..45` + đủ 45 dòng `ok` (ảnh tự khai TAP 45), nhưng phép kiểm
    # "tên lạ ⇒ `err=NoSuchProgram`, không PANIC" **không** còn bằng chứng ⇒ phải ĐỎ. Ca này
    # chứng minh `check_ramdisk` không phải "dấu cao su" ở đúng nhóm ca âm của mốc 2a.
    n=$((n + 1))
    cases=$((cases + 1))
    grep -vF '# umode: ramdisk run name=nosuch ok=0 err=NoSuchProgram' "$good" >"$tmp/pp.log" 2>/dev/null || true
    pp_mut="$(grep -cE '^# umode: ramdisk run name=nosuch ' "$tmp/pp.log" || true)"
    if [ "${pp_mut:-0}" -ne 0 ]; then
        echo "not ok $n - ca âm (pp): KHÔNG xoá được dòng '# umode: ramdisk run name=nosuch …'"
        fails=$((fails + 1))
    elif check_log "$tmp/pp.log" "$EXPECT_MARKER" "$EXPECT_TESTS" >"$tmp/pp.out" 2>&1; then
        echo "not ok $n - ca âm (pp): thiếu ca âm có tên của ramdisk mà kiểm vẫn XANH"
        fails=$((fails + 1))
    elif ! grep -qF "NoSuchProgram" "$tmp/pp.out"; then
        echo "not ok $n - ca âm (pp): ĐỎ nhưng KHÔNG phải lý do 'NoSuchProgram'"
        fails=$((fails + 1))
    else
        echo "ok $n - ca âm (pp): thiếu 'err=NoSuchProgram' ⇒ ĐỎ ($(head -1 "$tmp/pp.out"))"
    fi

    # (qq) **KT-452** — nhãn TAP 45 bị đổi (`umode: ramdisk run` → `umode: ramdisk nhan-khac`):
    # số `ok` vẫn đủ 45 và TAP 45 vẫn là dòng `ok`, nhưng **nội dung** ca không còn là hợp đồng
    # ⇒ phải ĐỎ. Chứng minh `grep -Fxc` nhãn TAP cuối là điều kiện đo, không phải dòng trang trí.
    n=$((n + 1))
    cases=$((cases + 1))
    sed 's/^ok 45 - umode: ramdisk run$/ok 45 - umode: ramdisk nhan-khac/' "$good" >"$tmp/qq.log" 2>/dev/null || true
    qq_mut="$(grep -cxF 'ok 45 - umode: ramdisk nhan-khac' "$tmp/qq.log" || true)"
    if [ "${qq_mut:-0}" -ne 1 ]; then
        echo "not ok $n - ca âm (qq): KHÔNG đột biến được nhãn 'ok 45 - umode: ramdisk run' (mut=$qq_mut)"
        fails=$((fails + 1))
    elif check_log "$tmp/qq.log" "$EXPECT_MARKER" "$EXPECT_TESTS" >"$tmp/qq.out" 2>&1; then
        echo "not ok $n - ca âm (qq): TAP 45 sai nhãn mà kiểm vẫn XANH"
        fails=$((fails + 1))
    elif ! grep -qF "ok 45 - umode: ramdisk run" "$tmp/qq.out"; then
        echo "not ok $n - ca âm (qq): ĐỎ nhưng KHÔNG phải lý do 'ok 45 - umode: ramdisk run'"
        fails=$((fails + 1))
    else
        echo "ok $n - ca âm (qq): TAP 45 sai nhãn ⇒ ĐỎ ($(head -1 "$tmp/qq.out"))"
    fi

    # (rr) **KT-452** — mất dòng chạy chương trình **thứ hai** (`ramdisk run name=hi`): TAP 45 vẫn
    # `ok` theo lời ảnh nhưng **không** có bằng chứng kernel-side rằng bảng có hai chương trình
    # chạy được ⇒ phải ĐỎ. Đây là ca đóng đúng giới hạn "một chương trình thì chọn-theo-tên vô
    # nghĩa".
    n=$((n + 1))
    cases=$((cases + 1))
    grep -v -E '^# umode: ramdisk run name=hi ' "$good" >"$tmp/rr.log" 2>/dev/null || true
    rr_mut="$(grep -cE '^# umode: ramdisk run name=hi ' "$tmp/rr.log" || true)"
    if [ "${rr_mut:-0}" -ne 0 ]; then
        echo "not ok $n - ca âm (rr): KHÔNG xoá được dòng '# umode: ramdisk run name=hi …'"
        fails=$((fails + 1))
    elif check_log "$tmp/rr.log" "$EXPECT_MARKER" "$EXPECT_TESTS" >"$tmp/rr.out" 2>&1; then
        echo "not ok $n - ca âm (rr): mất dòng chạy chương trình thứ hai mà kiểm vẫn XANH"
        fails=$((fails + 1))
    elif ! grep -qF "name=hi" "$tmp/rr.out"; then
        echo "not ok $n - ca âm (rr): ĐỎ nhưng KHÔNG phải lý do 'name=hi'"
        fails=$((fails + 1))
    else
        echo "ok $n - ca âm (rr): mất 'ramdisk run name=hi' ⇒ ĐỎ ($(head -1 "$tmp/rr.out"))"
    fi

    # (ss) **`KT-460` + `KT-678`** — **cùng ca**, hai đột biến của nhóm ca âm `ipc2c`:
    #   (i) xoá dòng `# ipc2c: neg cross …` (mất bằng chứng `#PF` cô lập + resume sạch);
    #   (ii) đổi **ô thật** của ca âm cap (`slot=6` → `slot=1`): ô 1 **có** cap `Endpoint` nên
    #        không phải ô rỗng; bộ kiểm đối chiếu ô log với hằng `SLOT_EMPTY` của chương trình
    #        (`user/programs/ipc2c_client.rs`) nên phải ĐỎ — chứng minh `slot` không phải hằng.
    # Vẫn **một** ca đếm để tổng 44/44 không đổi.
    n=$((n + 1))
    cases=$((cases + 1))
    ss_bad=0
    grep -v -E '^# ipc2c: neg cross ' "$good" >"$tmp/ss.log" 2>/dev/null || true
    ss_mut="$(grep -cE '^# ipc2c: neg cross ' "$tmp/ss.log" || true)"
    if [ "${ss_mut:-0}" -ne 0 ]; then
        echo "not ok $n - ca âm (ss): KHÔNG xoá được dòng '# ipc2c: neg cross …'"
        ss_bad=1
    elif check_log "$tmp/ss.log" "$EXPECT_MARKER" "$EXPECT_TESTS" >"$tmp/ss.out" 2>&1; then
        echo "not ok $n - ca âm (ss): mất dòng 'neg cross' mà kiểm vẫn XANH"
        ss_bad=1
    elif ! grep -qF "neg cross" "$tmp/ss.out"; then
        echo "not ok $n - ca âm (ss): ĐỎ nhưng KHÔNG phải lý do 'neg cross'"
        ss_bad=1
    fi
    ss_slot="$(grep -E '^# ipc2c: neg cap ' "$good" | head -1 | sed -n 's/.* slot=\([0-9][0-9]*\) .*/\1/p')"
    if [ "$ss_bad" -eq 0 ]; then
        if [ -z "$ss_slot" ]; then
            echo "not ok $n - ca âm (ss): log tốt thiếu dòng '# ipc2c: neg cap … slot=<ô>'"
            ss_bad=1
        else
            awk -v s="$ss_slot" '/^# ipc2c: neg cap /{sub("slot=" s " ", "slot=1 ")} {print}' \
                "$good" >"$tmp/ss2.log" 2>/dev/null || true
            ss2_mut="$(grep -cE '^# ipc2c: neg cap slot=1 ' "$tmp/ss2.log" || true)"
            if [ "${ss2_mut:-0}" -ne 1 ]; then
                echo "not ok $n - ca âm (ss): KHÔNG đổi được ô ca âm cap ($ss_slot → 1)"
                ss_bad=1
            elif check_log "$tmp/ss2.log" "$EXPECT_MARKER" "$EXPECT_TESTS" >"$tmp/ss2.out" 2>&1; then
                echo "not ok $n - ca âm (ss): ô cap giả (1 thay vì $ss_slot) mà kiểm vẫn XANH"
                ss_bad=1
            elif ! grep -qF "neg cap" "$tmp/ss2.out"; then
                echo "not ok $n - ca âm (ss): ĐỎ nhưng KHÔNG phải lý do 'neg cap'"
                ss_bad=1
            fi
        fi
    fi
    if [ "$ss_bad" -eq 0 ]; then
        echo "ok $n - ca âm (ss): mất 'neg cross' hoặc ô cap giả ⇒ ĐỎ cả hai đột biến"
    else
        fails=$((fails + 1))
    fi

    # (tt) **`KT-460` + `KT-678`** — **cùng ca**, hai đột biến của bằng chứng `CR3`/nhãn TAP 47:
    #   (i) đổi **nhãn** TAP 47 (số vẫn 47) — kiểm phải bám nhãn **đích danh**;
    #   (ii) đổi `cr3_a` của một lần switch **bằng** `cr3_b` (hai giá trị CR3 "thật" trùng nhau):
    #        bộ kiểm đòi `cr3_a != cr3_b` + `cr3_b == cr3` ⇒ phải ĐỎ. Đây là ca âm chứng minh
    #        `cr3_diff=1` được **đo** từ hai lần đọc phần cứng, không phải `root != 0`.
    n=$((n + 1))
    cases=$((cases + 1))
    tt_bad=0
    sed 's/^ok 47 - umode: ipc2c 2 procs cr3 + call\/recv\/reply$/ok 47 - umode: ipc2c 2 procs cr3 + call\/recv\/reply MUTATED/' \
        "$good" >"$tmp/tt.log" 2>/dev/null || true
    tt_mut="$(grep -cF 'reply MUTATED' "$tmp/tt.log" || true)"
    if [ "${tt_mut:-0}" -ne 1 ]; then
        echo "not ok $n - ca âm (tt): KHÔNG sửa được nhãn TAP 47"
        tt_bad=1
    elif check_log "$tmp/tt.log" "$EXPECT_MARKER" "$EXPECT_TESTS" >"$tmp/tt.out" 2>&1; then
        echo "not ok $n - ca âm (tt): TAP 47 sai nhãn mà kiểm vẫn XANH"
        tt_bad=1
    elif ! grep -qF "ok 47 - umode: ipc2c 2 procs cr3 + call/recv/reply" "$tmp/tt.out"; then
        echo "not ok $n - ca âm (tt): ĐỎ nhưng KHÔNG phải lý do nhãn TAP 47"
        tt_bad=1
    fi
    tt_line="$(grep -E '^# ipc2c: switch i=' "$good" | head -1)"
    tt_a="$(printf '%s\n' "$tt_line" | sed -n 's/.* cr3_a=\(0x[0-9a-f]*\) .*/\1/p')"
    tt_b="$(printf '%s\n' "$tt_line" | sed -n 's/.* cr3_b=\(0x[0-9a-f]*\) .*/\1/p')"
    if [ "$tt_bad" -eq 0 ]; then
        if [ -z "$tt_a" ] || [ -z "$tt_b" ]; then
            echo "not ok $n - ca âm (tt): log tốt thiếu 'cr3_a'/'cr3_b' trên dòng switch"
            tt_bad=1
        else
            awk -v a="$tt_a" -v b="$tt_b" '/^# ipc2c: switch /{sub("cr3_a=" a " ", "cr3_a=" b " ")} {print}' \
                "$good" >"$tmp/tt2.log" 2>/dev/null || true
            tt2_mut="$(grep -c " cr3_a=$tt_b .* cr3_b=$tt_b " "$tmp/tt2.log" || true)"
            if [ "${tt2_mut:-0}" -lt 1 ]; then
                echo "not ok $n - ca âm (tt): KHÔNG đổi được cr3_a $tt_a → $tt_b"
                tt_bad=1
            elif check_log "$tmp/tt2.log" "$EXPECT_MARKER" "$EXPECT_TESTS" >"$tmp/tt2.out" 2>&1; then
                echo "not ok $n - ca âm (tt): cr3_a == cr3_b mà kiểm vẫn XANH"
                tt_bad=1
            elif ! grep -qF "cr3_a" "$tmp/tt2.out"; then
                echo "not ok $n - ca âm (tt): ĐỎ nhưng KHÔNG phải lý do 'cr3_a'"
                tt_bad=1
            fi
        fi
    fi
    if [ "$tt_bad" -eq 0 ]; then
        echo "ok $n - ca âm (tt): nhãn TAP 47 sai hoặc cr3_a==cr3_b ⇒ ĐỎ cả hai đột biến"
    else
        fails=$((fails + 1))
    fi

    # **KT-413c** — ca **dương** hồi quy cho schema nhiều hart **mới**: đổi `picks`/`first` trên
    # dòng `# core smp:` (vẫn đúng schema + bất biến: mọi hart ≥ 1, `distinct >= 2`, `double=0`)
    # **phải XANH**. Nếu ĐỎ thì bộ đọc đang bám **giá trị cụ thể** thay vì bất biến — đúng lớp lỗi
    # KT-313 đã sửa (D2-261 mục #8: tái dùng dòng `# core smp:`, không viết bản thứ hai). Đếm
    # riêng (`pos_*`) để không trộn với số ca âm.
    pos_cases=$((pos_cases + 1))
    sed 's/^# core smp: harts=4 picks=\[[0-9]*, [0-9]*, [0-9]*, [0-9]*\] first=\[[t0-9?, ]*\]/# core smp: harts=4 picks=[2, 4, 1, 1] first=[t4, t4, t1, t3]/' \
        "$good" >"$tmp/pos.log" 2>/dev/null || true
    if check_log "$tmp/pos.log" "$EXPECT_MARKER" "$EXPECT_TESTS" >"$tmp/pos.out" 2>&1; then
        echo "ok $((n + 1)) - ca dương (KT-413c): picks=[2, 4, 1, 1] first=[t4, t4, t1, t3] ⇒ XANH"
    else
        echo "not ok $((n + 1)) - ca dương (KT-413c): schema nhiều hart hợp lệ mà kiểm ĐỎ ($(head -1 "$tmp/pos.out"))"
        fails=$((fails + 1))
    fi

    # **`KT-801`** — số dòng TAP đã in (= số ca đã chạy) để **runner tự cộng** vào `total` thay vì
    # hằng `39` viết tay: bản cũ `total += 39` đúng chỉ vì đếm tay khớp; thêm/bớt một ca mà quên
    # sửa hằng ⇒ tổng kết lệch, dòng `# N/N kiểm sạch` mất nghĩa. Biến này là nguồn duy nhất.
    SELFTEST_CASES=$((cases + pos_cases))
    echo "# ca âm: $((cases - fails))/$cases ĐỎ đúng như phải (+ $pos_cases ca dương KT-413c)"
    [ "$fails" -eq 0 ]
}

# ---------------------------------------------------------------- khởi động
command -v cargo >/dev/null 2>&1 || die "không có cargo"
QEMU="$(command -v qemu-system-x86_64 || true)"
[ -n "$QEMU" ] || die "không có qemu-system-x86_64"
OBJDUMP="$(find_objdump)" || die "không có objdump (llvm-objdump/rust-objdump/xcrun/objdump)"

QEMU_VERSION="$("$QEMU" --version 2>/dev/null | sed -n '1s/.*version \([0-9][^ ]*\).*/\1/p')"
[ -n "$QEMU_VERSION" ] || die "không đọc được phiên bản QEMU"
echo "# qemu $QEMU_VERSION  cpu $X64_CPU  objdump $OBJDUMP"
echo "# target $TARGET  image $IMAGE"

# `qemu_guard.sh` (KT-78): process group riêng + timeout kill cả group + trap dọn con.
# **Không** dùng `perl -e 'alarm N; exec @ARGV'`: QEMU bỏ qua SIGALRM (đo 2026-11-21).
. "$HERE/qemu_guard.sh"
qg_init || die "qemu_guard: không khởi tạo được (thiếu perl?)"
QG_LOG="$LOGDIR/qemu-guard.log"
rm -f "$QG_LOG" 2>/dev/null

# **KT-341b / D2-250** — ảnh **sản phẩm tối giản** (KHÔNG `product-shell`): nhãn
# `x86_64-product`, trần **< 65.536 B** — ca kiểm của nhãn CŨ giữ nguyên (D2-243).
echo "# build ảnh SẢN PHẨM TỐI GIẢN x86_64 ($TARGET, release, không feature)"
if ! cargo build --manifest-path "$MANIFEST" -p vifast-kbin-x86_64 --target "$TARGET" --release \
    >"$LOGDIR/build.log" 2>&1; then
    tail -20 "$LOGDIR/build.log" >&2
    die "build ảnh sản phẩm tối giản x86_64 FAIL (xem $LOGDIR/build.log)"
fi
[ -f "$IMAGE" ] || die "không thấy ảnh sản phẩm tối giản $IMAGE"
cp "$IMAGE" "$PRODUCT_IMAGE" || die "không copy được ảnh sản phẩm tối giản"
if ! bash "$HERE/budget-x86_64.sh" "$PRODUCT_IMAGE" "x86_64-product" >"$LOGDIR/budget-product.log" 2>&1; then
    cat "$LOGDIR/budget-product.log"
    die "ngân sách ảnh SẢN PHẨM TỐI GIẢN vượt trần 65.536 B (xem $LOGDIR/budget-product.log)"
fi
echo "# product $(grep -E '^# image=' "$LOGDIR/budget-product.log")"
# Ảnh **`--features product-shell`** (Machine + procsrv + shell): nhãn `x86_64-product-shell`,
# trần **≤ 262.144 B** (D2-250) + **0 harness marker** (D2-08, bộ quét 23 tiền tố trong
# `budget-x86_64.sh`, ca âm ở `--selftest`).
echo "# build ảnh SẢN PHẨM-SHELL x86_64 ($TARGET, release, --features product-shell)"
if ! cargo build --manifest-path "$MANIFEST" -p vifast-kbin-x86_64 --target "$TARGET" --release \
    --features product-shell,script-input >"$LOGDIR/build-product-shell.log" 2>&1; then
    tail -20 "$LOGDIR/build-product-shell.log" >&2
    die "build ảnh product-shell x86_64 FAIL (xem $LOGDIR/build-product-shell.log)"
fi
[ -f "$IMAGE" ] || die "không thấy ảnh product-shell $IMAGE"
cp "$IMAGE" "$PRODUCT_SHELL_IMAGE" || die "không copy được ảnh product-shell"
if ! bash "$HERE/budget-x86_64.sh" "$PRODUCT_SHELL_IMAGE" "x86_64-product-shell" >"$LOGDIR/budget-product-shell.log" 2>&1; then
    cat "$LOGDIR/budget-product-shell.log"
    die "ngân sách/D2-08 ảnh PRODUCT-SHELL vi phạm (xem $LOGDIR/budget-product-shell.log)"
fi
echo "# product-shell $(grep -E '^# image=' "$LOGDIR/budget-product-shell.log")"
echo "# product-shell-marker $(grep -E '^# d2-08:' "$LOGDIR/budget-product-shell.log")"
echo "# build ảnh KTEST x86_64 ($TARGET, release, --features ktest)"
if ! cargo build --manifest-path "$MANIFEST" -p vifast-kbin-x86_64 --target "$TARGET" --release \
    --features ktest >"$LOGDIR/build-ktest.log" 2>&1; then
    tail -20 "$LOGDIR/build-ktest.log" >&2
    die "build ảnh ktest x86_64 FAIL (xem $LOGDIR/build-ktest.log)"
fi
[ -f "$IMAGE" ] || die "không thấy ảnh ktest $IMAGE"
cp "$IMAGE" "$KTEST_IMAGE" || die "không copy được ảnh ktest"
if ! bash "$HERE/budget-x86_64.sh" "$KTEST_IMAGE" "x86_64-ktest" >"$LOGDIR/budget-ktest.log" 2>&1; then
    cat "$LOGDIR/budget-ktest.log"
    die "ngân sách ảnh KTEST vượt trần (xem $LOGDIR/budget-ktest.log)"
fi
echo "# ktest $(grep -E '^# image=' "$LOGDIR/budget-ktest.log")"
# Từ đây mọi phép kiểm TAP dùng **ảnh ktest** (ảnh sản phẩm được kiểm riêng ở mục KT-340a).
IMAGE="$KTEST_IMAGE"

fails=0
total=0

# =============================================================================================
# **KT-340a** (D2-08) — ảnh SẢN PHẨM: 0 harness marker, boot tới marker + halt, neo ảnh D2-80.
# Ba ca: (P1) quét `strings` == 0 **kèm ca âm** (ảnh ktest phải > 0), (P2) boot thật, (P3) log
# sản phẩm **phải bị** bộ kiểm TAP từ chối (nếu không, "bộ kiểm sản phẩm" là dấu cao su).
# =============================================================================================

# `harness_hits <ảnh>`: tổng số chuỗi harness (grep -F) trong ảnh.
harness_hits() {
    local img="$1" pat n total_hits=0
    if command -v strings >/dev/null 2>&1; then
        for pat in "${PRODUCT_HARNESS_MARKERS[@]}"; do
            n="$(strings -a "$img" 2>/dev/null | grep -Fc -- "$pat" || true)"
            total_hits=$((total_hits + ${n:-0}))
        done
    else
        for pat in "${PRODUCT_HARNESS_MARKERS[@]}"; do
            n="$(LC_ALL=C grep -a -o -F -- "$pat" "$img" 2>/dev/null | wc -l | tr -d ' ' || true)"
            total_hits=$((total_hits + ${n:-0}))
        done
    fi
    echo "$total_hits"
}

# `check_product_log <log> <marker>`: log **sản phẩm** — marker đúng 1 lần + halt + `# conf image:`
# + **không** dòng TAP nào. Ảnh ktest (có TAP) **phải** đỏ ở đây — đó là ca âm (P4) bên dưới.
check_product_log() {
    local log="$1" marker="$2" bad=0 n
    [ -f "$log" ] || {
        echo "# không có log $log"
        return 1
    }
    n="$(grep -cxF -- "$marker" "$log" || true)"
    [ "${n:-0}" -eq 1 ] || {
        echo "# marker sản phẩm xuất hiện ${n:-0} lần, cần đúng 1"
        bad=1
    }
    grep -qxF -- "$HALT_LINE" "$log" || {
        echo "# thiếu dòng halt '$HALT_LINE'"
        bad=1
    }
    grep -qE '^# conf image: build=[0-9a-f]{16} text=[0-9]+$' "$log" || {
        echo "# thiếu '# conf image: build=<16 hex> text=<len>' (D2-80)"
        bad=1
    }
    if grep -qE '^(TAP version 13|not ok|ok [0-9]+ - |1\.\.[0-9]+)' "$log"; then
        echo "# log SẢN PHẨM chứa dấu vết harness (TAP)"
        bad=1
    fi
    # **KT-341** — ảnh sản phẩm phải chạy **core** (`Machine` trong `.corespace`, in_image=1) và
    # shell **cùng nguồn** ở CPL3: prompt + một lệnh nội trú + exit sạch. Không TAP (D2-08) —
    # bằng chứng là các dòng `# core:`/`# shell:` do kernel và shell in ra.
    grep -qE '^# core: addr=0x[0-9a-f]+ size=181424 pin=196608 in_image=1 harts=[1-8] objects=[0-9]+ caps=[0-9]+ healthy=1$' "$log" || {
        echo "# thiếu '# core: addr=… size=181424 … in_image=1 … healthy=1' trên ảnh SẢN PHẨM"
        bad=1
    }
    grep -qx 'shell>' "$log" || {
        echo "# thiếu prompt 'shell>' (shell CPL3 trên ảnh sản phẩm)"
        bad=1
    }
    grep -qx '# shell: help cmds=6' "$log" || {
        echo "# thiếu '# shell: help cmds=6' (lệnh nội trú chạy qua core int 0x80)"
        bad=1
    }
    grep -qx '# shell: echo same-source' "$log" || {
        echo "# thiếu '# shell: echo same-source'"
        bad=1
    }
    grep -qx '# shell: exit code=0' "$log" || {
        echo "# thiếu '# shell: exit code=0' (Exit là syscall của core)"
        bad=1
    }
    grep -qE '^# shell: exit code=0 state=0 puts=[1-9][0-9]* bytes=[1-9][0-9]* hash=0x[0-9a-f]{16} prompt=1 help=1 echo=1 exit_line=1 .*user_cs=1 ' "$log" || {
        echo "# thiếu dòng '# shell: exit … prompt=1 help=1 echo=1 exit_line=1 … user_cs=1'"
        bad=1
    }
    # **KT-341b** — `ps`/`wait`/`kill` trên ảnh product-shell (**0 TAP**): bằng chứng là byte
    # kernel/shell/procsrv in ra. `ps` do **kernel** trả lời từ `TcbState` của `Machine`;
    # `wait`/`kill` do **procsrv** U-mode trả lời trên `EP_PROC`; `kill` khiến kernel
    # `Tcb.Suspend(victim)` — dòng `# proc: victim … suspend=1` là của **kernel**, không phải lời
    # khai của U-mode (D2-93/D2-102).
    grep -qx '# shell: ps n=3' "$log" || {
        echo "# thiếu '# shell: ps n=3' (kernel trả lời PS_REQ từ Machine)"
        bad=1
    }
    grep -qE '^  pid=[0-9]+ state=(Ready|Running|Inactive|Blocked[^ ]*|Suspended)$' "$log" || {
        echo "# thiếu dòng bảng 'pid=<n> state=<…>' của ps"
        bad=1
    }
    grep -qE '^# shell: wait pid=[0-9]+ code=65535$' "$log" || {
        echo "# thiếu '# shell: wait pid=<n> code=65535' (procsrv trả lời WAIT_REQ)"
        bad=1
    }
    grep -qE '^# shell: kill pid=[0-9]+ code=0$' "$log" || {
        echo "# thiếu '# shell: kill pid=<n> code=0' (procsrv trả lời KILL_REQ)"
        bad=1
    }
    grep -qE '^# proc: up proto=wait/kill$' "$log" || {
        echo "# thiếu '# proc: up proto=wait/kill' (procsrv U-mode đã chạy)"
        bad=1
    }
    grep -qE '^# proc: victim pid=[0-9]+ suspend=1 ' "$log" || {
        echo "# thiếu '# proc: victim pid=<n> suspend=1' (kernel thi hành Tcb.Suspend sau EV_KILL)"
        bad=1
    }
    grep -qE '^# shell: exit .* ps=1 wait=1 kill=1 .*victim_suspended=1 kill_ok=1 ' "$log" || {
        echo "# thiếu dòng exit có ps=1 wait=1 kill=1 victim_suspended=1 kill_ok=1"
        bad=1
    }
    return $bad
}

# (P1) quét chuỗi harness: **hai** ảnh sản phẩm 0, **ktest > 0** (ca âm — bộ quét có răng).
total=$((total + 1))
PROD_HITS="$(harness_hits "$PRODUCT_IMAGE")"
SHELL_HITS="$(harness_hits "$PRODUCT_SHELL_IMAGE")"
KTEST_HITS="$(harness_hits "$KTEST_IMAGE")"
if [ "${PROD_HITS:-1}" -eq 0 ] && [ "${SHELL_HITS:-1}" -eq 0 ] && [ "${KTEST_HITS:-0}" -gt 0 ]; then
    echo "ok $total - D2-08: 2 ảnh sản phẩm 0 marker (product=0, product-shell=0, ktest=$KTEST_HITS ⇒ bộ quét có răng)"
else
    echo "not ok $total - D2-08: product=$PROD_HITS product-shell=$SHELL_HITS (cần 0/0), ktest=$KTEST_HITS (cần >0)"
    fails=$((fails + 1))
fi

# (P1b) **KT-341b / D2-250** — ảnh **tối giản** phải vẫn là ảnh tối giản: marker 1 lần + halt,
# **không** TAP, **không** `# core:`/`shell>`/procsrv. Đây là bằng chứng "tách nhãn không kéo
# `Machine` vào ảnh < 65.536 B".
total=$((total + 1))
MIN_LOG="$LOGDIR/product-min-boot.log"
if ! qg_boot "$MIN_LOG" "$TIMEOUT_DS" "$QEMU" "${QEMU_MACHINE[@]}" \
    -kernel "$PRODUCT_IMAGE" "${QEMU_NET[@]}"; then
    echo "not ok $total - sản phẩm tối giản: boot quá $((TIMEOUT_DS / 10)) s (pid=$QG_LAST_PID), log $MIN_LOG"
    fails=$((fails + 1))
else
    min_bad=0
    [ "$(grep -cxF -- "$EXPECT_MARKER" "$MIN_LOG" || true)" -eq 1 ] || min_bad=1
    grep -qxF -- "$HALT_LINE" "$MIN_LOG" || min_bad=1
    if grep -qE '^(TAP version 13|ok [0-9]+ - |not ok)' "$MIN_LOG" ||
        grep -q '^# core:' "$MIN_LOG" || grep -qx 'shell>' "$MIN_LOG" ||
        grep -q '^# proc:' "$MIN_LOG"; then
        min_bad=1
    fi
    if [ "$min_bad" -eq 0 ]; then
        echo "ok $total - sản phẩm tối giản: marker+halt, 0 TAP, không core/shell/procsrv (D2-250)"
    else
        echo "not ok $total - sản phẩm tối giản: log có TAP/core/shell/procsrv hoặc thiếu marker/halt (log $MIN_LOG)"
        fails=$((fails + 1))
    fi
fi

# (P2) boot ảnh sản phẩm: marker 1 lần + halt + không TAP + `# conf image` khớp ELF (D2-80).
total=$((total + 1))
PROD_LOG="$LOGDIR/product-boot.log"
if ! qg_boot "$PROD_LOG" "$TIMEOUT_DS" "$QEMU" "${QEMU_MACHINE[@]}" \
    -kernel "$PRODUCT_SHELL_IMAGE" "${QEMU_NET[@]}"; then
    echo "not ok $total - sản phẩm: boot quá $((TIMEOUT_DS / 10)) s (pid=$QG_LAST_PID), log $PROD_LOG"
    fails=$((fails + 1))
else
    PYTHON_DIGEST="$(command -v python3.12 || command -v python3 || true)"
    DIGEST_LINE=""
    if [ -n "$PYTHON_DIGEST" ]; then
        DIGEST_LINE="$("$PYTHON_DIGEST" "$V2_ROOT/test/conformance/image_digest.py" "$PRODUCT_SHELL_IMAGE" 2>/dev/null || true)"
    fi
    # **D2-372** — fail-closed: không có python hoặc không tính được hash ⇒ **không** được coi là
    # đã kiểm D2-80 (trước đây `-n DIGEST_LINE` chỉ bỏ phép kiểm rồi vẫn in "khớp ELF").
    if [ -z "$DIGEST_LINE" ]; then
        echo "# không tính được hash ảnh (thiếu python3/image_digest.py) ⇒ ĐỎ (D2-80)" >&2
        fails=$((fails + 1))
    fi
    WANT_CONF="# conf image: ${DIGEST_LINE}"
    prod_ok=0
    check_product_log "$PROD_LOG" "$EXPECT_MARKER" >"$LOGDIR/product-check.log" 2>&1 || prod_ok=1
    # D2-80: hash kernel **tự in** phải khớp hash ELF của **đúng** ảnh vừa boot.
    if [ -n "$DIGEST_LINE" ] && ! grep -qxF -- "$WANT_CONF" "$PROD_LOG"; then
        echo "# '# conf image:' không khớp ELF (cần '$WANT_CONF')" >>"$LOGDIR/product-check.log"
        prod_ok=1
    fi
    if [ "$prod_ok" -eq 0 ]; then
        echo "ok $total - sản phẩm: mark 1 lần + halt + 0 TAP + '# conf image' khớp ELF (D2-80)"
    else
        echo "not ok $total - sản phẩm: $(head -2 "$LOGDIR/product-check.log" | tr '\n' ' ')"
        fails=$((fails + 1))
    fi
fi

# (P3) ca âm của **bộ kiểm sản phẩm**: đưa log sản phẩm cho `check_log` (TAP) ⇒ **phải ĐỎ**.
total=$((total + 1))
if check_log "$PROD_LOG" "$EXPECT_MARKER" "$EXPECT_TESTS" >"$LOGDIR/product-neg-tap.log" 2>&1; then
    echo "not ok $total - ca âm: log SẢN PHẨM mà bộ kiểm TAP vẫn XANH"
    fails=$((fails + 1))
else
    echo "ok $total - ca âm: log sản phẩm bị bộ kiểm TAP từ chối (không TAP nào)"
fi

# ---------------------------------------------------------------- `# bootinfo:` (KT-402b)
# **KT-402b** (D2-260 mục 5) — boot ktest phải in **đúng một** dòng
# `# bootinfo: v=1 arch=x86_64 source=acpi n_harts=4 boot_hart=0`, tức
# `plat-x86_64::bootinfo::detect` đã đọc **bảng ACPI thật** (RSDP trong RAM do SeaBIOS cài, hoặc
# nhánh fallback `fw_cfg` khi không có RSDP) — không hằng số QEMU. Kèm hai dòng chứng minh các
# trường đến **từ bảng**: bản đồ RAM (E820) và LAPIC/UART/ECAM (`MADT`/`MCFG`).
check_bootinfo_acpi() {
    local log="$1" want n
    [ -f "$log" ] || {
        echo "# không có log $log"
        return 1
    }
    want="# bootinfo: v=1 arch=x86_64 source=acpi n_harts=4 boot_hart=0"
    n="$(grep -cxF -- "$want" "$log" || true)"
    if [ "${n:-0}" -ne 1 ]; then
        echo "# dòng '$want' xuất hiện ${n:-0} lần, cần đúng 1"
        grep -E '^# bootinfo:' "$log" | head -3
        return 1
    fi
    grep -qE '^# bootinfo: ram n=[1-9][0-9]* bytes=0x[0-9a-f]+$' "$log" || {
        echo "# thiếu '# bootinfo: ram n=… bytes=…' (bản đồ RAM từ E820)"
        return 1
    }
    grep -qE '^# bootinfo: plic=none gic=none gic_cpu=none apic=0x[0-9a-f]+ uart=ns16550@0x3f8 ecam=0x[0-9a-f]+$' \
        "$log" || {
        echo "# thiếu dòng LAPIC/UART/ECAM lấy từ MADT/MCFG"
        return 1
    }
    grep -qE '^# bootinfo: acpi=yes pm1a=0x[0-9a-f]+$' "$log" || {
        echo "# thiếu '# bootinfo: acpi=yes pm1a=…' (FADT)"
        return 1
    }
    return 0
}

# ---- kiểm 1: ELF (T-objdump)
total=$((total + 1))
if check_elf "$IMAGE" >"$LOGDIR/elf.log" 2>&1; then
    echo "ok $total - elf: entry=_start, .text tại $EXPECT_TEXT_VMA, multiboot2 + PVH note đúng"
else
    echo "not ok $total - elf: $(head -3 "$LOGDIR/elf.log" | tr '\n' ' ')"
    fails=$((fails + 1))
fi

# ---- kiểm 2..: boot N lần
i=1
while [ "$i" -le "$N_BOOT" ]; do
    total=$((total + 1))
    out="$LOGDIR/boot-$i.log"
    if ! qg_boot "$out" "$TIMEOUT_DS" "$QEMU" "${QEMU_MACHINE[@]}" \
        -kernel "$IMAGE" "${QEMU_NET[@]}"; then
        echo "not ok $total - boot $i: quá $((TIMEOUT_DS / 10)) s (treo, pid=$QG_LAST_PID), log $out"
        fails=$((fails + 1))
        i=$((i + 1))
        continue
    fi
    if check_log "$out" "$EXPECT_MARKER" "$EXPECT_TESTS" >"$LOGDIR/log-$i.log" 2>&1; then
        echo "ok $total - boot $i: TAP $EXPECT_TESTS/$EXPECT_TESTS + $EXPECT_EXC dòng '# exc:' + marker 1 lần + halt sạch"
    else
        echo "not ok $total - boot $i: $(head -3 "$LOGDIR/log-$i.log" | tr '\n' ' '), log $out"
        fails=$((fails + 1))
    fi
    i=$((i + 1))
done

# ---- **KT-402b** (D2-260 mục 5): `# bootinfo:` từ **bảng ACPI thật** (RSDP hoặc fallback fw_cfg).
total=$((total + 1))
if check_bootinfo_acpi "$LOGDIR/boot-1.log" >"$LOGDIR/bootinfo-acpi.log" 2>&1; then
    echo "ok $total - bootinfo: '# bootinfo: v=1 arch=x86_64 source=acpi n_harts=4 boot_hart=0' (MADT/FADT/MCFG thật)"
else
    echo "not ok $total - bootinfo: $(head -3 "$LOGDIR/bootinfo-acpi.log" | tr '\n' ' ')"
    fails=$((fails + 1))
fi

# (P4) ca âm của **bộ kiểm sản phẩm**: log **ktest** (có TAP 34) ⇒ `check_product_log` **phải ĐỎ**.
# Nếu hàm này xanh trên log ktest thì nó chỉ là "grep marker", không phải phép kiểm tách ảnh.
total=$((total + 1))
if check_product_log "$LOGDIR/boot-1.log" "$EXPECT_MARKER" >"$LOGDIR/product-neg-ktest.log" 2>&1; then
    echo "not ok $total - ca âm: log KTEST mà bộ kiểm SẢN PHẨM vẫn XANH"
    fails=$((fails + 1))
else
    echo "ok $total - ca âm: log ktest bị bộ kiểm sản phẩm từ chối (có TAP)"
fi

# ---- ca âm (b): build **ảnh thật** in marker sai rồi boot nó. Target dir riêng để không ghi đè
#      ảnh tốt; `--features wrong-marker` chỉ đổi chuỗi marker, mọi thứ khác giữ nguyên.
BAD_IMAGE="$LOGDIR/image-bad"
echo "# build ảnh marker sai (--features wrong-marker) cho ca âm (b)"
if cargo build --manifest-path "$MANIFEST" -p vifast-kbin-x86_64 --target "$TARGET" --release \
    --features ktest,wrong-marker --target-dir "$LOGDIR/target-bad" >"$LOGDIR/build-bad.log" 2>&1; then
    cp "$LOGDIR/target-bad/$TARGET/release/vifast-kbin-x86_64" "$BAD_IMAGE" 2>/dev/null || true
    if [ -f "$BAD_IMAGE" ]; then
        if ! qg_boot "$LOGDIR/boot-bad.log" "$TIMEOUT_DS" "$QEMU" "${QEMU_MACHINE[@]}" \
            -kernel "$BAD_IMAGE" "${QEMU_NET[@]}"; then
            echo "# cảnh báo: ảnh marker sai không thoát (pid=$QG_LAST_PID) — ca âm (b) vẫn dùng log"
        fi
    fi
else
    echo "# cảnh báo: build ảnh marker sai FAIL (xem $LOGDIR/build-bad.log)"
fi

# ---- ca âm (cc) **KT-402b** (D2-260 mục 5): **không có bảng ACPI** (`-M q35,acpi=off` ⇒ QEMU
#      không dựng `etc/acpi/tables`/`etc/acpi/rsdp`, SeaBIOS không cài RSDP). `detect` phải
#      **fail-closed có tên** — không rơi về hằng số QEMU. Đây cũng là bằng chứng nhánh fallback
#      `fw_cfg` **có chạy**: lỗi phải là `missing-table:acpi-tables` (đã thử fw_cfg rồi mới chết),
#      không phải `missing-table:rsdp` (bản trước khi vá — chưa từng đọc fw_cfg).
#      Ảnh halt bằng `cli; hlt` nên QEMU **không** tự thoát ⇒ ngân sách riêng ngắn.
echo "# boot không bảng ACPI (ca âm cc) — -M q35,acpi=off"
if ! qg_boot "$LOGDIR/boot-noacpi.log" "$NONET_TIMEOUT_DS" "$QEMU" -M q35,acpi=off -cpu "$X64_CPU" \
    -m 128M -nographic -no-reboot -smp 4 -kernel "$IMAGE" -nic none; then
    echo "# cảnh báo: boot không ACPI không tự thoát (pid=$QG_LAST_PID) — ca âm (cc) vẫn dùng log"
fi

# ---- **`KT-420f`** — ca âm "không MCFG" **không** boot được trên x86_64: `bootinfo` của ảnh
#      (KT-402/KT-274) **fail-closed** ngay khi thiếu `MCFG` — đo được `-M pc`:
#      `# bootinfo: fail-closed err=missing-table:mcfg` (không tới `boot_caps`). Vì vậy nhánh
#      `access=legacy ⇒ ô 38 = 0xFFFF` được kiểm bằng **đường mã** (`pci::access_runtime()` trả
#      `Legacy` ⇒ `pci_caps` **không** cấp Frame ECAM) + ca dương q35 ở `check_log`; boot `-M pc`
#      **không** phải ca của runner này (nó là ca âm của `bootinfo`, đã có ở ca (cc) với
#      `acpi=off`). Ghi ở báo cáo `KT-420f`.

# ---- ca âm (bắt buộc, chạy **mặc định**): bộ kiểm phải ĐỎ khi kỳ vọng/ảnh sai
good="$LOGDIR/boot-1.log"
if [ ! -f "$good" ]; then
    echo "not ok $((total + 1)) - ca âm: không có log tốt để chạy (boot 1 không chạy được)"
    fails=$((fails + 1))
    total=$((total + 1))
else
    # Ca âm đánh số **tiếp** dãy của runner để log không trùng số hiệu.
    selftest_negative "$good" "$((total + 1))" || fails=$((fails + 1))
    # **`KT-801`** — `total` cộng theo **số ca đã in** mà `selftest_negative` trả về
    # (`SELFTEST_CASES` = ca âm + ca dương, kể cả ca (0) đối chứng). Bản cũ cộng hằng `39` viết tay
    # (18 → 28 → 31 → 37 → 38 → 39 qua các lần) nên mỗi lần thêm ca phải nhớ sửa hằng; số hiển thị
    # không còn là ngưỡng mà là **đếm thật** (luật "số đo trích nguyên văn" — cùng tinh thần KT-326).
    total=$((total + SELFTEST_CASES))
fi

echo "# $((total - fails))/$total kiểm sạch (boot=$N_BOOT, tests=$EXPECT_TESTS, exc=$EXPECT_EXC)"
echo "# infra: cpu=$X64_CPU guard_log=$QG_LOG qemu_own=$(qg_own)"
[ "$fails" -eq 0 ] || exit 1
exit 0
