#!/usr/bin/env bash
# SPDX-License-Identifier: MIT OR Apache-2.0
# **KT-338c** (D2-08/D2-244) — runner này kiểm **hai ảnh** từ **một** crate:
#   - **sản phẩm** (build **không** feature): `strings` phải **0 harness marker** (danh sách
#     `PRODUCT_HARNESS_MARKERS`), boot tới marker + halt + `# conf image:` khớp ELF, và log sản
#     phẩm **phải bị** bộ kiểm TAP từ chối (nếu không, "bộ kiểm sản phẩm" là dấu cao su);
#   - **ktest** (`--features ktest`): tổng **39 TAP** (`TAP_TESTS` trong `main.rs`, khoá bằng
#     `assert!(TAP_TESTS == 39)` ở `coretest.rs`; `EXPECT_TESTS` mặc định 39 ở dưới). Danh sách
#     đúng 1..39 theo thứ tự phát thật (`ok N - …` của ảnh; đối chiếu fixture `1..39` trong
#     `soak-aarch64.sh --selftest`):
#       1 `pl011: init sequence applied` · 2 `vector: 16 slots, VBAR_EL1 installed` ·
#       3 `brk #0: ec=0x3c, elr matches instruction` · 4 `mmu: SCTLR_EL1.M=1 after ISB` ·
#       5 `mmu: identity marker + non-identity probe VA` (**KT-249**)
#       6 `high: PC at high VA, translate matches PA` · 7 `physmap: read PA via physmap
#       window` (**KT-253**) · 8 `vspace: map Frame 4 KiB + walk + activate + read` ·
#       9 `vspace: read after unmap faults with FaultKind::Vm` (**KT-254**)
#       10 `smp: hart 1 online` · 11 `smp: ipi 0->1` · 12 `smp: all harts report` (**KT-259**)
#       13 `tlbi: hart 1 sees unmap` · 14 `tlbi: ack from all harts` · 15 `smp: 4 harts
#       online` (**KT-262**) · 16 `umode: el0 entered` · 17 `umode: svc handled` ·
#       18 `umode: returned to el0` (**KT-269**)
#       19 `wx: text RX (write faults), data RW` (**KT-277**; mốc xoá ca DMA cũ: **KT-423f**)
#       20 `core: Machine linked in image, pin + invariants` · 21 `core: Tcb.Configure
#       priority from EL0` · 22 `ipc: el0 send 8 MR -> endpoint recv (MR4..MR7 buffer)` ·
#       23 `core: Configure rights=3, vspace=14 rollback (no panic)` ·
#       24 `core: Tcb.Suspend(Defer) safe point + Resume entry` ·
#       25 `lock: DAIF.I masked in critical section, restored after` (**KT-338b**)
#       26 `k5: procsrv serves 2 requests from EL0 (svc #0)` ·
#       27 `k5: shell prompt + help/echo + clean exit from EL0` ·
#       28 `k5: echo EL0 reads/writes IPC buffer (length + content)` (**KT-339**)
#       29 `shell: procsrv serves WAIT from EL0 (product path)` ·
#       30 `shell: product path help/echo/ps/exit over PL011 (0 marker)` (**KT-339a**)
#       31 `smp harts bootinfo` · 32 `smp 4 hart preemptive` · 33 `smp published rule`
#       (**KT-412**, bộ ca SMP dùng chung) · 34 `pan: el1 khong doc trang el0` (**KT-418**)
#       35 `umode: elf exec (DebugPutStr+Clock+Exit)` (**KT-432a**) ·
#       36 `umode: ramdisk run` (**KT-432c**) · 37 `umode: shell resume after run` (**KT-443**) ·
#       38 `umode: ipc two procs` (**KT-453**) · 39 `ns: register lookup cap + ipc` (**KT-458**)
#     Số TAP **chỉ tăng**, không đổi số của TAP cũ (xem khối chú thích `EXPECT_TESTS` ở dưới;
#     các mốc 35..39 ghi ở đó) — **ngoại lệ lịch sử đánh số lại**: `KT-421c`/`KT-423f` xoá các
#     ca virtio cũ trong kernel (kèm ca DMA cũ từng là TAP 23, `wxprobe.rs`), nên các số hiệu cũ
#     như `36..44`/`47..49` không còn áp dụng cho ảnh hiện tại 1..39. **30 ca âm** (đếm bằng số
#     lần `cases` tăng trong `selftest_negative`), gồm ca âm **(y)** hộp thư IPI, **(z)**=KT-338b
#     "thiếu dòng `# core ipc:`" và **(aa)**=KT-339 "thiếu dòng `# k5 echo:`".
# Cộng **hộp thư IPI bitmask dùng chung** (D2-244 tầng 1): dòng `# ipi: mailbox posted=… coalesced=…
# sent=… drained=… empty=0 sgi=0 target=1` là bằng chứng **máy kiểm** rằng SGI của aarch64 đã đi
# qua `vifast_plat_common::ipi::IpiMailbox` (thay vì chỉ đếm IPI).
# KT-250 — runner boot **aarch64** (K4' bước 3, B3.8 phần đầu). Khuôn: `run.sh` (riscv64) +
# `qemu_guard.sh` (KT-78: process group + timeout + dọn con).
#
# Việc runner làm, theo thứ tự:
#   1. **build** ảnh `vifast-kbin-aarch64` cho `aarch64-unknown-none` (release);
#   2. **kiểm ELF** (T-objdump của thiết kế): `.text` nạp đúng `0x4008_0000`; `.text.vectors` là
#      `TEXT` **không** phải `BSS` (bất biến của B3.2); 16 stub `__vec_i` nằm đúng
#      `__vector_base + i*0x80`;
#   3. **boot** QEMU `virt` N lần qua `qemu_guard.sh`, kiểm **TAP** (`TAP version 13`, `1..N`,
#      đúng N dòng `ok`, không `not ok`, không `PANIC`) + marker **đúng một lần**;
#   4. in `ok`/`not ok` cho từng kiểm, exit 0 ⇔ mọi kiểm xanh.
#
# Dùng: bash test/boot/run-aarch64.sh [NBOOT]
#
# **Ca âm chạy MẶC ĐỊNH** (không cần cờ): sau lần boot đầu, runner chạy lại **cùng** bộ kiểm
# `check_log` trên log tốt với 11 kỳ vọng **sai** (marker sai, thiếu một `ok`, có `not ok`, plan
# sai, log rỗng, thiếu dòng hart 1 online, IPI in hai lần, thiếu dòng `# tlbi:`, thiếu ack
# shootdown, **hash ảnh lệch ELF**, **thiếu dòng `# umode:`**) và đòi **cả 11 phải ĐỎ**; cộng
# **ca âm (l) của KT-273** — boot **không có đĩa** phải in `# blk: no device` và TAP phải ĐỎ;
# cộng **ca âm (m) của KT-275** — boot **không có mạng** phải in `# net: no device` và TAP phải
# ĐỎ; cộng **hai ca âm của KT-277** — thiếu dòng `# wx:` (W^X) và thiếu dòng `# dma:` (cache
# maintenance) đều phải ĐỎ; cộng **ca âm (p) của KT-279** — boot **không có GPU** phải in
# `# gpu: no device` và TAP phải ĐỎ; cộng **ca âm (q) của KT-283** — boot **không có bàn phím**
# phải in `# input: no device` và TAP phải ĐỎ; cộng **hai ca âm (r)/(s) của KT-289** — thiếu dòng
# `# net: tcp`/`# net: dns` đều phải ĐỎ; cộng **hai ca âm (t)/(u) của KT-294** — log có
# `# net: no dns` (cả hai lần thử timeout) và log có `attempts=3` (retransmit vô hạn) đều phải ĐỎ;
# cộng **hai ca âm (v)/(w) của KT-302** — log có `buses=16` (quét thiếu bus) và log có
# `ecam_block_ok=0` (ECAM map bằng lá 4 KiB thay block 2 MiB) đều phải ĐỎ; cộng **ca âm (x) của
# KT-305** — log có `blocks_split=0` (unmap block **không** chia nhỏ) phải ĐỎ; cộng **ca âm (dd)
# của KT-432a** — thiếu dòng `# umode: exec entry=` (ELF U-mode không được nạp/chạy ở EL0) phải
# ĐỎ; cộng **hai ca âm (ee)/(ff) của KT-432c** — thiếu dòng `# umode: ramdisk run name=nosuch
# ok=0 err=NoSuchProgram` (ca âm tên lạ **không** còn mã lỗi có tên) và thiếu dòng
# `# umode: ramdisk run name=hi …` (chương trình **thứ hai** không chạy) đều phải ĐỎ
# (mốc **24 ca âm** tại KT-305; tổng hiện tại **30 ca âm** — đếm `cases` trong
# `selftest_negative`). Nhờ vậy
# mỗi lần chạy runner vừa
# chứng minh ảnh boot sạch, vừa chứng minh bộ kiểm **không phải dấu cao su** — không có đường
# "PASS giả".
#
# Biến môi trường (dùng cho ca âm và cho đo lại):
#   EXPECT_MARKER   dòng marker phải xuất hiện đúng 1 lần (mặc định `# viFastOs aarch64: boot ok`)
#   EXPECT_TESTS    số ca TAP (**mặc định 39** — xem danh sách TAP 1..39 ở đầu tệp; các mốc cũ
#                   36/23 ở đây đã lỗi thời và bị thay bằng danh sách đó)
# cộng **hai ca âm của KT-277** — thiếu dòng `# wx:` (W^X) và thiếu dòng `# dma:` (cache
# maintenance) đều phải ĐỎ (14 ca âm). Nhờ vậy mỗi lần chạy runner vừa chứng minh ảnh boot sạch,
# vừa chứng minh bộ kiểm **không phải dấu cao su** — không có đường "PASS giả".
#
# Biến môi trường (dùng cho ca âm và cho đo lại):
#   EXPECT_MARKER   dòng marker phải xuất hiện đúng 1 lần (mặc định `# viFastOs aarch64: boot ok`)
#   EXPECT_TESTS    số ca TAP (**mặc định 39** — một bản sao cũ ghi 23 đã bị xoá; nguồn đúng là
#                   `EXPECT_TESTS="${EXPECT_TESTS:-39}"` ở dưới + danh sách TAP ở đầu tệp)
#   EXPECT_TEXT_VMA VMA của `.text` (mặc định 0x40080000)
#   KT_LOGDIR       thư mục log (mọi runner); KT250_LOGDIR riêng tệp này.
#                   Mặc định: $V2_RUN_TMP (nếu có) hoặc $TMPDIR/k4-aarch64.<pid>
#
# **KT-259**: QEMU chạy **2 hart** (`-smp 2`) và **GICv3** (`-M virt,gic-version=3`) — mặc định
# của QEMU `virt` là GICv2 (`arm,cortex-a15-gic`, đo bằng `-M virt,dumpdtb` + `dtc`), không có
# redistributor/`ICC_*_EL1` nên IPI `SGI 0` không thể chạy. Ngoài TAP, runner còn đòi **đúng một**
# dòng bằng chứng cho mỗi hart (`# smp: hart=1 online`, `# smp: ipi recv=1`, `# smp: hart=0 alive`,
# `# smp: hart=1 alive`) — TAP nói phép đo đúng, các dòng ấy nói **hart nào** đã in.
#
# **KT-262**: `-smp 4` (bốn hart) + **shootdown `TLBI`**. Runner đòi thêm:
#   - `# smp: hart=2 online`, `# smp: hart=3 online`, `# smp: hart=2 alive`, `# smp: hart=3 alive`
#     — đúng **một** lần mỗi dòng (một ảnh chỉ chạy 2 hart vẫn in `ok 12` nhưng **không** có các
#     dòng này ⇒ ĐỎ);
#   - `# tlbi: shootdown … acks=<N-1> expected=<N-1> ok=1` — **bằng chứng ack** của shootdown;
#   - `# tlbi: hart=1 read1=… match=1` — hart 1 **đã nạp** entry vào TLB trước khi `unmap`;
#   - `# tlbi: hart=1 read2 … fault=1` — hart 1 **fault** sau `unmap` ⇒ TLB của nó đã bị xoá.
#
# **Không** tuyên bố K4' đạt: K4' = "như K3" (TAP đầy đủ smp 1|2|4 + soak 1.000) — bước sau.
# Runner này là B3.8 + B3.9 + **B3.6** (bốn hart, một ảnh, TAP 15 ca sau KT-262).
#
# **KT-265**: ảnh in thêm `# conf image: build=<16 hex> text=<len>` (FNV-1a 64 trên `.text` đã
# nạp, D2-80) — runner băm lại **cùng** section từ ELF (`test/conformance/image_digest.py`) và
# đòi log khớp **từng trường**; lệch/thiếu ⇒ boot đó ĐỎ. Đây là bất biến `soak-aarch64.sh` dùng
# chung, nên runner và soak không thể lệch nhau về định nghĩa "ảnh nào".
#
# **KT-273**: QEMU nhận thêm một **đĩa tạm** có nội dung **biết trước**
# (`-drive file=<tmp>,if=none,id=d0,format=raw,snapshot=on -device virtio-blk-pci,drive=d0`;
# 8 sector 512 B, 17 byte đầu `VIFASTOS-KT273-S0`). `snapshot=on` để QEMU **không** giữ khoá ghi
# trên tệp đĩa — soak chạy 3 luồng song song trên **cùng** tệp (nếu thiếu, QEMU báo
# `Failed to get "write" lock`, đo được khi dựng KT-273). và `-nic none` để **topology PCI tất định** (chỉ host bridge +
# virtio-blk). Runner đòi thêm ba dòng bằng chứng:
#   - `# pci: ecam … class=0x060000 … empty=0xffff …` — ECAM map đúng và giải mã thật;
#   - `# pci: virtio-blk found … vendor=0x1af4 … assigned=… readback=…` — BAR gán rồi **đọc lại**
#     đúng;
#   - `# blk: sector0 hex=<32 hex> … magic=1` — hex phải khớp **16 byte đầu của đĩa tạm** (runner
#     băm lại từ tệp bằng `od`), nên "đọc được sector 0" không thể là đọc ra số 0.
#
# **KT-279**: QEMU nhận thêm **card đồ hoạ** (`-device virtio-gpu-pci`) và runner mở **HMP
# monitor** trên unix socket (`-monitor unix:<sock>,server=on,wait=off`) để `screendump` **trong
# lúc khách đang chạy**. Ảnh in `# gpu: console done lines=3` rồi **giữ khung hình 500 ms**
# (`gpu::GPU_HOLD_MS`) — runner chờ **marker của khách** (không `sleep` mù), chụp PPM, rồi chờ
# QEMU tự thoát. `gpu_ppm.py` (dùng **nguyên** bản của riscv64, không sửa) đòi **đúng màu tại
# đúng toạ độ** + **từng ký tự** của ba dòng console so bitmap 8×8 đọc từ
# `lib/vifast-virtio/src/gpu.rs`. Runner đòi thêm các dòng bằng chứng:
#   - `# gpu pci: … vendor=0x1af4 device=0x1050 … assigned=… readback=…` — BAR gán rồi **đọc lại**
#     đúng, ở leaf **riêng** của GPU (`0x1080_0000`, không đụng leaf blk/net);
#   - `# gpu dev: … version1=1 device_status=0x0f num_scanouts=1`;
#   - `# gpu fb: pa=0x42000000 walk=0x42000000 identity=1 bytes=1228800 pages=300` — framebuffer
#     **ngoài ảnh**, map identity (PA **đọc lại từ bảng trang**), nên `.data+.bss` **không** tăng
#     vì framebuffer (trần I7 262.144 B **không** bị nới);
#   - `# gpu scanout: … bogus=InvalidResourceId` — ca âm đối chứng: thiết bị **kiểm**
#     `resource_id`, nên "SET_SCANOUT thành công" không phải lệnh rỗng;
#   - `# gpu console: … chars=29 newlines=3 scrolls=0 dirty=8,8,88,24 flushes=1 commands=2
#     matched=29/29 text=ViFastOs|gpu console|0123456789` — flush **một lô** = đúng **hai** lệnh;
#   - `# gpu stats: … errors=0 timeouts=0 id_mismatch=0 rejects=1 … fb_clean_lines=<n> …` — bộ đếm
#     cache maintenance của framebuffer **đã chạy** (`n > 0`).
#
# **KT-283**: QEMU nhận thêm **bàn phím** (`-device virtio-keyboard-pci`) và runner bơm phím qua
# **HMP monitor** (`sendkey a`) — cùng kỹ thuật `input.sh` riscv64 (KT-255), không `sleep` mù: mốc
# là dòng `# input: ready` của **khách** (ảnh in **sau** khi đã arm 8 đệm; bơm sớm là mất lô).
# Runner đòi thêm các dòng bằng chứng:
#   - `# input pci: … vendor=0x1af4 device=0x1052 … assigned=0x10600000 readback=0x10600000` — BAR
#     gán rồi **đọc lại** đúng, ở leaf **riêng** của input (`0x1060_0000`, không đụng blk/net/gpu);
#   - `# input name: QEMU Virtio Keyboard` — tên **đọc từ** `virtio_input_config`;
#   - `# input dev: … version1=1 rep_feature=0 device_status=0x0f num_queues=2 queue_size=16
#     status_queue_size=16 key_a_bit=1` — feature VERSION_1 hai chiều, **không** `REP`, **hai**
#     queue `event`/`status`, bitmap `EV_BITS` bật `KEY_A`;
#   - `# input dma: … identity=1 armed=8 status_queue_idle=1` — trang DMA map identity (PA **đọc
#     lại từ bảng trang**), 8 đệm arm sẵn, queue `status` bật nhưng **không** arm đệm;
#   - `# input: ready` đúng một lần (bằng chứng runner bơm phím **sau** khi arm);
#   - `# input: key a code=30 ascii=0x61 shift=0` — `sendkey a` ⇒ `EV_KEY KEY_A 1` ⇒ `'a'`;
#   - `# input stats: … errors=0 timeouts=0 id_mismatch=0 clean_lines=<n> inval_lines=<n>` — bộ đếm
#     cache maintenance **đã chạy** (`n > 0`; bỏ `dc` ⇒ 0 ⇒ ĐỎ).
#
# **KT-275**: QEMU nhận thêm **card mạng** slirp
# (`-netdev user,id=n0 -device virtio-net-pci,netdev=n0`; `-nic none` vẫn giữ để **không** có NIC
# mặc định thứ hai — topology PCI tất định: host bridge + virtio-net + virtio-blk). Runner đòi
# thêm bốn dòng bằng chứng:
#   - `# net: device … vendor=0x1af4 … mac=<6 octet> …` — MAC **đọc từ `virtio_net_config`**,
#     BAR gán rồi đọc lại đúng;
#   - `# net: dhcp ip=10.0.2.15 gw=10.0.2.2 mask=255.255.255.0 server=10.0.2.2` — DHCP **thật**
#     của slirp (cùng khuôn `net.sh` riscv64);
#   - `# net: arp gw=<mac>` — ARP reply **thật** của slirp (MAC khác 0/broadcast);
#   - `# net: ping 10.0.2.2 ok n=3 rtt=<ms>` — ICMP echo **thật** qua gateway.
#
# **KT-289**: TCP client + DNS trên aarch64 (khuôn `net.sh` riscv64 KT-268). Runner dựng **server
# TCP thật** bằng `python3` trên `127.0.0.1:45678`; khách nối `10.0.2.2:45678` — slirp ánh xạ
# `10.0.2.2` → loopback host (`sotranslate_out4`). **Không** dùng `hostfwd`: nó là chiều
# host → guest, không dùng được cho chiều guest → host (KT-268 đã đo). Server ghi log
# `listen`/`accept`/`sent`/`recv` để runner có bằng chứng **hai chiều** khách ↔ host. Runner đòi
# thêm ba dòng bằng chứng:
#   - `# net: tcp connect 10.0.2.2:45678 ok rtt=<ms> state=established` — bắt tay ba bước **thật**
#     với server trên host;
#   - `# net: tcp recv=13 first=vifast-tcp-ok` + `# net tcp data: recv=13 sent=15 send=ok close=ok
#     …` — nhận **đúng** chuỗi server gửi, gửi lại payload, đóng bằng FIN;
#   - `# net: dns example.com a=<ip> ttl=<n>` — truy vấn DNS **thật** tới `10.0.2.3:53` của slirp.
# Cộng **hai ca âm** cho hai dòng `# net: tcp`/`# net: dns` (thiếu dòng ⇒ ĐỎ) — **19 ca âm**;
# **KT-294** thêm **hai** ca âm nữa (cả hai lần thử timeout; `attempts=3`) — **21 ca âm**;
# **KT-302** thêm **hai** ca âm nữa (`buses=16`; `ecam_block_ok=0`) — **23 ca âm**;
# **KT-305** thêm **một** ca âm nữa (`blocks_split=0`) — **24 ca âm** (mốc KT-305;
# tổng hiện tại **30 ca âm**).
#
# **KT-302**: ECAM 256 MiB map bằng **block descriptor 2 MiB ở mức 2** (128 block trong **một**
# bảng mức 2 ⇒ 2 frame) thay vì 128 bảng mức 3 (129 frame — vượt arena 44 frame + trần I7).
# Runner đòi thêm hai điều kiện **đo được**:
#   - `# pci: ecam … buses=256` — quét **đủ** 256 bus (trước KT-302 chỉ 16);
#   - `# pci: map … ecam_blocks=128 ecam_block_level=2 ecam_block_ok=1` — `main.rs` walk bảng
#     trang **thật** tại VA đầu cửa sổ ECAM và thấy `Block { pa: ECAM_BASE, level: 2 }`; nếu map
#     bằng lá 4 KiB thì `ecam_block_ok=0` ⇒ ĐỎ.
#
# **KT-305**: `translate`/`unmap` **hiểu** block descriptor (trước KT-305 cả hai trả
# `BlockUnsupported`). Runner đòi thêm dòng **đo được** `# pci: unmap … level=2 translate_ok=1
# split=1 neighbor_ok=1 unmapped_ok=1 remap_ok=1 blocks_split=1` — `ecam.rs` đo trên bảng trang
# thật: translate trả PA + mức 2, unmap **chia nhỏ** block (trang kế cận còn map), map lại được.
# `blocks_split=0` (xoá cả block) ⇒ ĐỎ.
set -u

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# shellcheck source=../../bin/lib/os-root.sh
. "$HERE/../../bin/lib/os-root.sh"
os_root_init "$HERE"
V2_ROOT="$OS_SRC"
# **KT-333d (D2-248 mục 2b)** — LOGDIR (và SOCK ngắn) dùng chung `test/boot/lib/env.sh`
# (KT-333c đã làm logdir theo phiên inline ở 6 runner; nay gom một chỗ, không lặp code).
. "$HERE/lib/env.sh"
# **KT-407** — helper dùng chung: `rc=126` + `log_inventory` + **một** `trap EXIT` (nợ KT-348b).
# shellcheck source=/dev/null
. "$HERE/lib/run-common.sh"
MANIFEST="$V2_ROOT/kernel/Cargo.toml"
TARGET="aarch64-unknown-none"
# **KT-407** — tôn trọng `CARGO_TARGET_DIR` (cùng quy ước cargo): worktree dùng chung target dir
# của slot thì ảnh nằm ở `$CARGO_TARGET_DIR/<target>/release`; không đặt thì như cũ.
IMG_DIR="${CARGO_TARGET_DIR:-$V2_ROOT/kernel/target}/$TARGET/release"
IMAGE="$IMG_DIR/vifast-kbin-aarch64"
# **KT-338c** (D2-08) — **hai** ảnh từ **một** crate, khác feature (cùng khuôn `run-x86_64.sh`
# của KT-340a):
#   - ảnh **sản phẩm** `$PRODUCT_IMAGE`: build **không** feature `ktest` ⇒ 0 harness marker;
#   - ảnh **kiểm** `$KTEST_IMAGE`: build `--features ktest` ⇒ 39 TAP (ca 36 `umode: ramdisk run`
#     do KT-432c thêm; tổng hiện tại vẫn là 39 — `TAP_TESTS`/`EXPECT_TESTS`).
# Runner build **cả hai**, giữ bản sao trong `$LOGDIR` để ảnh kiểm không đè ảnh sản phẩm; mọi
# phép kiểm TAP bên dưới chạy trên ảnh kiểm (đúng nghĩa "ảnh test không nằm trong ảnh sản phẩm").
# Dòng halt của ảnh **sản phẩm** (in sau marker, trước PSCI `SYSTEM_OFF`).
HALT_LINE="# viFastOs aarch64: halt"
# Marker **harness** (do mã kiểm phát ra) — ảnh sản phẩm phải **0**; ảnh ktest phải **> 0**
# (ca âm của chính bộ quét, OD-K6-5 luật 3). Không đưa `# conf image:` vào đây: nó là bằng chứng
# **sản phẩm** (D2-80), không phải harness.
PRODUCT_HARNESS_MARKERS=(
    'TAP version 13' 'not ok' '# TAP ' 'ok 1 - ' '# smp:' '# net:' '# umode:' '# blk:' '# gpu:'
    '# input:' '# pci:' '# tlbi:' '# wx:' '# dma:' '# ipi:' '# vspace:' '# high:' '# mmu:'
    '# brk:' '# trap:' '# vector:' '# fault:' '# physmap:'
)
# KT-265: bản băm `.text` từ tệp ELF — nguồn đối chiếu của dòng `# conf image:` do kernel in.
DIGEST="$V2_ROOT/test/conformance/image_digest.py"
N_BOOT=1
TIMEOUT_DS=200 # 20 s/boot (cùng ngân sách `run.sh` riscv64)
# **KT-333c** (D2-243 mục 3b) — logdir **riêng theo phiên** (`$V2_RUN_TMP` hoặc
# `$TMPDIR/k4-aarch64.<pid>`); ép bằng `KT_LOGDIR`/`KT250_LOGDIR`. Lý do như `run-x86_64.sh`.
LOGDIR="$(v2_env_logdir k4-aarch64 KT250_LOGDIR)"
# **KT-407** — log kết quả helper gửi phím (`i=<i> ok …` / `i=<i> fail reason=…`), một tệp/lần chạy.
KBD_LOG="$LOGDIR/kbd.log"
PRODUCT_IMAGE="$LOGDIR/vifast-kbin-aarch64-product"
# **KT-339a** (D2-250) — artefact thứ ba: ảnh **sản phẩm có shell** (`--features product-shell`),
# trần `.data+.bss` 256 KiB + 0 harness marker. Nhãn chứa `product-shell` để `budget-aarch64.sh`
# chọn đúng nhãn mà **không** đổi ngưỡng của hai nhãn cũ.
PRODUCT_SHELL_IMAGE="$LOGDIR/vifast-kbin-aarch64-product-shell"
KTEST_IMAGE="$LOGDIR/vifast-kbin-ktest-aarch64"
if [ "${1:-}" = "--print-logdir" ]; then
    echo "$LOGDIR"
    exit 0
fi
EXPECT_MARKER="${EXPECT_MARKER:-# viFastOs aarch64: boot ok}"
# **KT-412** (`D2-259` mục 6) — ảnh kiểm thêm **3 TAP SMP dùng chung** (31..33 trên ảnh này: số
# hart từ `BootInfo` qua `Machine::set_harts(n)` + `PerHartState` mỗi hart · 4 hart preemptive
# qua timer, 0 double-pick/0 starvation · luật đọc `published` §4.16 luật 3). Cùng **một** hàm
# `vifast_ktest::smp_suite::run` mà ảnh `riscv64` gọi (chỉ khác số TAP đầu; ở đó bộ ca này nằm
# ở cuối — các số cuối ảnh đó **không** áp dụng cho ảnh aarch64).
# **KT-432a** (`D2-296`, mốc 1) — ảnh kiểm thêm **1 TAP** (35: `umode: elf exec
# (DebugPutStr+Clock+Exit)` — một ELF U-mode nhúng được nạp vào VSpace user, chạy ở EL0, gọi ba
# syscall; `src/elfprobe.rs`) ⇒ 34 → **35 TAP**. Số TAP **chỉ tăng**, không đổi số của TAP cũ.
# **KT-432c** (`D2-309`, mốc 2a) — ảnh kiểm thêm **1 TAP** (36: `umode: ramdisk run` — "ramdisk"
# là bảng tĩnh `{tên, bytes}` **hai** chương trình trong ảnh (`src/ramdisk.rs`), lệnh
# `run <tên>` của pshell chọn chương trình, chạy ở EL0 rồi **quay lại pshell**; kèm ca âm tên lạ
# `err=NoSuchProgram`) ⇒ 35 → **36 TAP**. Số TAP **chỉ tăng**, không đổi số của TAP cũ.
# **KT-443** (`D2-313`, mốc 2b) — ảnh kiểm thêm **1 TAP** (37: `umode: shell resume after run` —
# TCB **riêng** cho tác vụ `run` (`Untyped.Retype` + `Tcb.Configure(cspace?)`, `run_tcb !=
# core_tcb`) + vòng lập lịch tối thiểu đưa shell **U-mode** chạy lại sau `run <tên>`; ca âm
# **có tên**: `Retype` từ Untyped 256 B < TCB 512 B ⇒ `err=NotEnoughMemory`, không PANIC;
# `src/sched2b.rs` + `pshell::resume_after_run`) ⇒ 36 → **37 TAP**. Số TAP **chỉ tăng**.
# **`KT-453`** (`D2-314`, mốc 2c) — ảnh kiểm thêm **1 TAP** (38: `umode: ipc two procs` — **hai
# tiến trình EL0 độc lập** (VSpace + `ASID` + CSpace + TCB **riêng**; chuyển `TTBR0`/`ASID`
# **thật** giữa **hai** bảng trang, cùng VA `0x71A0_0000` nhưng **khác PA**) trao đổi
# `Call`/`Recv`/`Reply` qua `Endpoint` của core; ca âm **có tên**: (a) `Call` trên ô cap rỗng ⇒
# `InvalidCapability` (mã 1), (b) `Call` tới `Endpoint` **chưa bind** ⇒ core **chặn**
# `BlockedOnSend{call=1}`, không PANIC; `src/ipc2c.rs` + `user/programs/ipc_{client,server}.rs`)
# ⇒ 37 → **38 TAP**. Số TAP **chỉ tăng**, không đổi số của TAP cũ.
# **`KT-458`** (`D2-318`/`D2-321`/`D2-323`, mốc 3 parity aarch64): 38 → **39** — TAP cuối là
# `ns: register lookup cap + ipc`: `namesrv` U-mode **thật** (`user/namesrv/lib.rs` +
# `user/programs/namesrv_qemu.rs`, **0 dòng sửa**) chạy EL0 trên aarch64; `ns.register` →
# `ns.lookup` trả cap `Endpoint` thật có `RIGHT_GRANT` → client `Call` tới server thật.
EXPECT_TESTS="${EXPECT_TESTS:-39}"
# **KT-339** — feature của ảnh **kiểm**: mặc định `ktest`; đột biến đặt
# `KTEST_FEATURES="ktest,mut-info-x1"` (hai đột biến bắt buộc của KT-339) để cùng một runner
# chứng minh TAP mới **ĐỎ** — không cần script QEMU thứ hai (một đường boot duy nhất).
KTEST_FEATURES="${KTEST_FEATURES:-ktest}"
EXPECT_TEXT_VMA="${EXPECT_TEXT_VMA:-0x40080000}"
# **KT-262**: số hart QEMU (`-smp`) và số hart phụ phải ack shootdown = `EXPECT_SMP - 1`.
EXPECT_SMP="${EXPECT_SMP:-4}"
EXPECT_ACKS=$((EXPECT_SMP - 1))
# **KT-279**: PPM + monitor. `gpu_ppm.py` là **nguyên** bản của riscv64 (KT-263/KT-271) — cùng
# hình học 640×480, cùng bốn điểm đỏ, cùng 29 ký tự console; không có bản thứ hai cho aarch64.
PPM_CHECK="$HERE/gpu_ppm.py"
# Số bước 0,1 s chờ marker `# gpu: console done lines=3` trước khi coi là ảnh không lên được.
READY_DS=100
# Địa chỉ BAR driver **gán** cho GPU = leaf thứ 5 của cửa sổ PCIe (`PCI_MMIO_WINDOW_BASE` +
# 4 × 2 MiB). Đây là **hằng thiết kế** của driver (không phải số đo), runner đối chiếu để bắt
# "gán nhầm leaf của blk/net".
GPU_BAR_ASSIGNED='0x10800000'
# **KT-283**: địa chỉ BAR driver **gán** cho virtio-input = leaf thứ 4 của cửa sổ PCIe
# (`PCI_MMIO_WINDOW_BASE` + 3 × 2 MiB). Hằng thiết kế của driver (không phải số đo) — runner đối
# chiếu để bắt "gán nhầm leaf của blk/net/gpu".
INPUT_BAR_ASSIGNED='0x10600000'
# Socket monitor — tên ngắn (giới hạn 104 byte của unix socket trên macOS). **KT-283**: cùng
# socket phục vụ `screendump` (GPU) và `sendkey` (bàn phím).
# **KT-333d (D2-248 mục 2b)** — socket monitor đi qua `env.sh`: `$TMPDIR` trên macOS dài hơn
# 104 byte giới hạn `AF_UNIX`; `v2_env_sockdir`/`v2_env_sock` bảo đảm đường dẫn ngắn + fail-closed.
SOCKDIR="$(v2_env_sockdir kt283)" || die "không tạo được thư mục socket ngắn"
# **KT-407** — KHÔNG đặt trap ở đây: `qg_init` (dưới) cài trap của nó **sau** ⇒ trap này bị ghi
# đè và `SOCKDIR` rò rỉ (đúng lớp lỗi KT-348b). Trap duy nhất được cài sau `qg_init`.
SOCK="$(v2_env_sock "$SOCKDIR" mon.sock)" || die "đường dẫn socket quá dài (AF_UNIX < 104 byte)"
if [ "${1:-}" = "--print-sock" ]; then
    echo "$SOCK"
    exit 0
fi
# **KT-289** — TCP: server **thật** trên host. Runner dựng `python3` lắng nghe
# `127.0.0.1:$TCP_PORT`; khách nối `10.0.2.2:$TCP_PORT` (slirp ánh xạ 10.0.2.2 → loopback host —
# xem ghi chú `hostfwd` ở đầu tệp). Server gửi đúng `$TCP_TOKEN` (13 byte) rồi chờ khách gửi
# `$TCP_SEND_LEN` byte + FIN; log server là bằng chứng **hai chiều**.
TCP_PORT=45678
TCP_TOKEN="vifast-tcp-ok"
TCP_TOKEN_LEN=${#TCP_TOKEN}
TCP_SEND_LEN=15 # `vifast-tcp-send`
TCP_CONNECT_LINE="^# net: tcp connect 10\\.0\\.2\\.2:${TCP_PORT} ok rtt=[0-9]+ state=established$"
TCP_RECV_LINE="^# net: tcp recv=${TCP_TOKEN_LEN} first=${TCP_TOKEN}$"
TCP_DATA_LINE="^# net tcp data: recv=${TCP_TOKEN_LEN} sent=${TCP_SEND_LEN} send=ok close=ok state=(fin-wait-2|time-wait|closing|last-ack|closed) retransmits=[0-9]+ elapsed_ms=[0-9]+ const:timeout_ms=3000$"
DNS_LINE='^# net: dns example\.com a=[0-9]+\.[0-9]+\.[0-9]+\.[0-9]+ ttl=[0-9]+$'
# **KT-294** — dòng `# net dns:` (bằng chứng **thử lại** DNS): `attempts=1` (lần đầu được) hoặc
# `attempts=2` (lần đầu timeout, gửi lại **cùng `id`**). `attempts=3` là **retransmit vô hạn** ⇒
# ĐỎ. Ngân sách **mỗi lần thử** vẫn `const:timeout_ms=3000` — không nới ngưỡng.
DNS_REPLY_LINE='^# net dns: name=example\.com id=0x4b55 rcode=0 an=1 reply_len=[0-9]+ rtt_ms=[0-9]+ elapsed_ms=[0-9]+ attempts=(1|2) const:timeout_ms=3000$'

case "${1:-}" in
'' | *[!0-9]*) ;;
*) N_BOOT="$1" ;;
esac

export PATH="$HOME/.cargo/bin:/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin:$PATH"

die() {
    echo "run-aarch64.sh: $*" >&2
    exit 1
}

mkdir -p "$LOGDIR" 2>/dev/null || true

# =============================================================================================
# **KT-414b** — đường boot **thứ ba**: firmware **AAVMF** + boot stub `boot/uefi-aarch64`.
#
# `--firmware uefi` **KHÔNG** đổi đường `-kernel` (mặc định giữ nguyên từng byte): nó chạy bộ ca
# của boot stub UEFI aarch64 (1 ca xanh + 8 ca âm + 3 đỏ-trước) rồi kiểm thêm trên log **thật**
# của QEMU:
#   - `# bootinfo: v=1 arch=aarch64 source=uefi …` — `BootSource::Uefi` của kernel (D2-260), in
#     **nguyên văn** bằng `BootInfo::write_log` (không phải chuỗi chép ở boot stub);
#   - `rsdp_pa`/`dtb_pa` trong bản ghi bàn giao + **bất biến reserved/copy** trang bàn giao;
#   - `# uefi: after-ebs=ok` trên **semihosting** (`qemu.out`): sau `ExitBootServices` ConOut của
#     firmware đã chết, nên bằng chứng "đã thoát thật" đi qua `SYS_WRITE0` của ARM semihosting;
#   - ca âm **bảng nhớ hỏng** (`no-usable`: bảng nhớ hợp lệ theo UEFI nhưng không còn RAM usable)
#     phải fail-closed `missing-memory` và **không** gọi `ExitBootServices`.
# Khối này **độc lập** với phần còn lại của tệp (KT-402b cũng sửa tệp này để thêm `-dtb`).
# =============================================================================================
run_firmware_uefi() {
    local uefi="$V2_ROOT/boot/uefi-aarch64/run.sh"
    local ulog="$V2_ROOT/boot/uefi-aarch64/logs"
    local log="$LOGDIR/uefi-selftest.log" rc=0 bad=0 pos neg
    [ -f "$uefi" ] || die "không thấy boot stub UEFI aarch64: $uefi"
    echo "# firmware=uefi (AAVMF) — boot stub boot/uefi-aarch64; đường -kernel KHÔNG đổi"
    if ! bash "$uefi" --all-cases >"$log" 2>&1; then
        rc=1
    fi
    tail -n 14 "$log"
    if [ "$rc" -ne 0 ]; then
        echo "not ok 1 - firmware uefi aarch64: selftest ĐỎ (xem $log)"
        return 1
    fi
    echo "ok 1 - firmware uefi aarch64: 1 xanh + 8 âm + 3 đỏ-trước (log $log)"
    # Bằng chứng `BootSource::Uefi` (D2-260) trên log **thật** của ca xanh.
    pos="$ulog/positive/serial.log"
    if [ ! -f "$pos" ]; then
        echo "not ok 2 - firmware uefi aarch64: không có log ca xanh ($pos)"
        return 1
    fi
    # Log serial QEMU kết thúc dòng bằng CRLF ⇒ **không** neo `$` (sẽ trượt vì `\r`).
    grep -qE '^# uefi: app=vifast-boot-aarch64 v=1 target=aarch64-unknown-uefi' "$pos" || {
        echo "not ok 2 - firmware uefi aarch64: thiếu banner '# uefi: app=vifast-boot-aarch64 …'"
        bad=1
    }
    grep -qE '^# bootinfo: v=1 arch=aarch64 source=uefi n_harts=1 boot_hart=0' "$pos" || {
        echo "not ok 2 - firmware uefi aarch64: thiếu '# bootinfo: v=1 arch=aarch64 source=uefi …'"
        bad=1
    }
    grep -qE '^# uefi: handoff .* rsdp_pa=0x[0-9a-f]+ dtb_pa=0x[0-9a-f]+ ' "$pos" || {
        echo "not ok 2 - firmware uefi aarch64: thiếu 'rsdp_pa'/'dtb_pa' trong dòng handoff"
        bad=1
    }
    grep -qE '^# uefi: handoff reserved pa=0x[0-9a-f]+ bytes=352 pages=[0-9]+ invariant=kernel-must-reserve-or-copy' "$pos" || {
        echo "not ok 2 - firmware uefi aarch64: thiếu bất biến reserved/copy trang bàn giao"
        bad=1
    }
    # Sau `ExitBootServices` ConOut chết ⇒ bằng chứng nằm ở `qemu.out` (semihosting SYS_WRITE0).
    if ! grep -aqE '^# uefi: after-ebs=ok' "$ulog/positive/qemu.out" 2>/dev/null; then
        echo "not ok 2 - firmware uefi aarch64: thiếu '# uefi: after-ebs=ok' trên semihosting (qemu.out)"
        bad=1
    fi
    # Ca âm **bảng nhớ hỏng** phải fail-closed và **không** gọi `ExitBootServices`.
    neg="$ulog/neg-no-usable/serial.log"
    if [ ! -f "$neg" ]; then
        echo "not ok 2 - firmware uefi aarch64: không có log ca âm no-usable ($neg)"
        bad=1
    else
        grep -qE '^# uefi: fail-closed err=missing-memory ' "$neg" || {
            echo "not ok 2 - firmware uefi aarch64: ca âm no-usable không fail-closed missing-memory"
            bad=1
        }
        if grep -q '# uefi: exitbootservices=attempt' "$neg"; then
            echo "not ok 2 - firmware uefi aarch64: ca âm vẫn gọi ExitBootServices"
            bad=1
        fi
    fi
    [ "$bad" -eq 0 ] || return 1
    echo "ok 2 - firmware uefi aarch64: '# bootinfo: … arch=aarch64 source=uefi' + rsdp_pa/dtb_pa + reserved/copy + after-ebs + ca âm fail-closed"
    # ---------------------------------------------------------------- **Q-9**: boot tới shell
    # Ca thứ ba: UEFI nạp **ảnh sản phẩm** (`product-shell`), `ExitBootServices`, EL1/MMU-tắt rồi
    # `_start` thật → `shell>` và kịch bản `help/echo/ps/exit` của **khách** → halt sạch (rc 0).
    # Đây là mức "sản phẩm", không phải selftest stub: cùng ảnh/đường mà `-kernel` đang chạy.
    local plog="$LOGDIR/uefi-product.log" prc=0
    if ! bash "$uefi" --product >"$plog" 2>&1; then prc=1; fi
    tail -n 3 "$plog"
    if [ "$prc" -ne 0 ]; then
        echo "not ok 3 - firmware uefi aarch64: ca product ĐỎ (xem $plog)"
        return 1
    fi
    local ps="$ulog/product/serial.log" prcfile
    if [ ! -f "$ps" ]; then
        echo "not ok 3 - firmware uefi aarch64: không có log ca product ($ps)"
        return 1
    fi
    bad=0
    prcfile="$(cat "$ulog/product/rc" 2>/dev/null)"
    [ "$prcfile" = 0 ] || {
        echo "not ok 3 - firmware uefi aarch64: rc ca product = ${prcfile:-?} (0 = halt sạch)"
        bad=1
    }
    grep -qE '^# uefi: elf path=\\EFI\\VIFAST\\KERNEL\.ELF machine=aarch64 entry=0x40080000' "$ps" || {
        echo "not ok 3 - firmware uefi aarch64: stub không nạp KERNEL.ELF (aarch64, entry 0x40080000)"
        bad=1
    }
    grep -qE '^# uefi: handoff page pa=0x4007f000 pages=1 type=loader-data fixed=1' "$ps" || {
        echo "not ok 3 - firmware uefi aarch64: thiếu trang bàn giao cố định 0x4007f000"
        bad=1
    }
    grep -qE '^# bootinfo: v=1 arch=aarch64 source=uefi n_harts=1 boot_hart=0' "$ps" || {
        echo "not ok 3 - firmware uefi aarch64: kernel không in '# bootinfo: … source=uefi'"
        bad=1
    }
    grep -qE '^# core: addr=0x[0-9a-f]+ size=[0-9]+ pin=[0-9]+ in_image=1' "$ps" || {
        echo "not ok 3 - firmware uefi aarch64: thiếu '# core:' của đường sản phẩm"
        bad=1
    }
    grep -qE '^# shell: up cmds=' "$ps" || {
        echo "not ok 3 - firmware uefi aarch64: shell không lên ('# shell: up cmds=')"
        bad=1
    }
    grep -qE '^shell>' "$ps" || {
        echo "not ok 3 - firmware uefi aarch64: thiếu prompt 'shell>'"
        bad=1
    }
    grep -qE '^# shell: help cmds=[0-9]+' "$ps" || {
        echo "not ok 3 - firmware uefi aarch64: shell không xử lý 'help'"
        bad=1
    }
    grep -qE '^# shell: echo KT406' "$ps" || {
        echo "not ok 3 - firmware uefi aarch64: shell không xử lý 'echo KT406'"
        bad=1
    }
    grep -qE '^# shell: ps n=[0-9]+' "$ps" || {
        echo "not ok 3 - firmware uefi aarch64: shell không xử lý 'ps'"
        bad=1
    }
    grep -qE '^# shell: exit code=0' "$ps" || {
        echo "not ok 3 - firmware uefi aarch64: shell không thoát sạch ('# shell: exit code=0')"
        bad=1
    }
    if grep -qE '^# shell fail:' "$ps"; then
        echo "not ok 3 - firmware uefi aarch64: log có '# shell fail:' (đường shell hỏng)"
        bad=1
    fi
    [ "$(grep -cE '^# viFastOs aarch64: halt' "$ps")" = 1 ] || {
        echo "not ok 3 - firmware uefi aarch64: thiếu/không đúng một dòng halt"
        bad=1
    }
    [ "$bad" -eq 0 ] || return 1
    echo "ok 3 - firmware uefi aarch64: **boot tới shell** qua AAVMF (ảnh sản phẩm): elf aarch64 → handoff reserved → EBS → EL1/MMU-tắt → _start → '# bootinfo: … source=uefi' → '# shell: up' → help/echo/ps/exit → halt rc 0"
    return 0
}

case "${1:-}" in
--firmware)
    [ "${2:-}" = "uefi" ] || die "--firmware chỉ nhận 'uefi' (nhận '${2:-}')"
    run_firmware_uefi
    exit $?
    ;;
esac

# ---------------------------------------------------------------- đĩa tạm (KT-273)
# Nội dung **biết trước**: 8 sector 512 B, 17 byte đầu là chữ ký `VIFASTOS-KT273-S0` (8 byte đầu
# khớp `virtio_blk::SECTOR0_MAGIC`). Ảnh in hex 16 byte đầu của sector 0; runner băm lại **cùng**
# 16 byte từ tệp ⇒ "đọc được sector 0" không thể là đọc ra số 0 rồi tự khen.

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

# ---------------------------------------------------------------- kiểm ELF (T-objdump)
# `check_elf <image>`: 0 ⇔ mọi kiểm ELF xanh. In lý do đỏ ra stdout (dòng `#`).
check_elf() {
    local img="$1" bad=0
    local hdr text_vma vec_vma vec_type base addr want i

    hdr="$("$OBJDUMP" -h "$img" 2>/dev/null)" || {
        echo "# không đọc được header ELF bằng $OBJDUMP"
        return 1
    }
    text_vma="$(printf '%s\n' "$hdr" | awk '$2==".text"{print $4}')"
    vec_vma="$(printf '%s\n' "$hdr" | awk '$2==".text.vectors"{print $4}')"
    vec_type="$(printf '%s\n' "$hdr" | awk '$2==".text.vectors"{print $5}')"

    if [ -z "$text_vma" ]; then
        echo "# không thấy section .text"
        bad=1
    elif [ "$((0x$text_vma))" != "$((EXPECT_TEXT_VMA))" ]; then
        echo "# .text VMA=$text_vma, cần $EXPECT_TEXT_VMA"
        bad=1
    fi

    # Bất biến B3.2: bảng vector **không** nằm trong `.bss` (`.bss` là NOLOAD ⇒ không có trong ảnh).
    if [ -z "$vec_vma" ]; then
        echo "# không thấy section .text.vectors (bảng vector phải ở section riêng)"
        bad=1
    else
        if [ "$vec_type" != "TEXT" ]; then
            echo "# .text.vectors type=$vec_type, cần TEXT (KHÔNG được BSS)"
            bad=1
        fi
        if [ "$((0x$vec_vma % 0x800))" -ne 0 ]; then
            echo "# .text.vectors VMA=$vec_vma không căn 0x800 (VBAR_EL1 chỉ giữ bit [63:11])"
            bad=1
        fi
    fi

    # 16 stub đúng `base + i*0x80` — kiểm phía **asm**, không chỉ phía Rust.
    local syms
    syms="$("$OBJDUMP" -t "$img" 2>/dev/null)"
    base="$(printf '%s\n' "$syms" | awk '$NF=="__vector_base"{print $1}')"
    if [ -z "$base" ]; then
        echo "# không thấy symbol __vector_base"
        bad=1
    else
        i=0
        while [ "$i" -lt 16 ]; do
            addr="$(printf '%s\n' "$syms" | awk -v s="__vec_$i" '$NF==s{print $1}')"
            want="$(printf '%016x' $((0x$base + i * 0x80)))"
            if [ "$addr" != "$want" ]; then
                echo "# __vec_$i=$addr, cần $want (base=$base)"
                bad=1
            fi
            i=$((i + 1))
        done
    fi
    return "$bad"
}

# ---------------------------------------------------------------- kiểm dòng `# smp:` (KT-259/262)
# Các dòng **bằng chứng hart** phải có **đúng một lần** mỗi dòng. Đây là phần "mỗi hart in hart id
# của mình" của tiêu chí KT-259/262: TAP nói phép đo đúng, các dòng này nói **hart nào** đã in —
# một ảnh chỉ chạy hart 0 mà in `ok 10` vẫn bị bắt ở đây.
#
# So **chuỗi con** (`grep -Fc`, không phải `-Fxc`): dòng IPI của ảnh là
# `# smp: ipi recv=1 intid=0` — mang thêm INTID đọc từ `ICC_IAR1_EL1` sau đúng tiền tố mà KT-259
# yêu cầu. Vẫn đòi **đúng một** dòng khớp, nên in lặp (ca âm g) vẫn đỏ.
#
# **KT-262**: thêm `online`/`alive` cho hart 2 và hart 3 — bốn hart phải cùng in, không chỉ hai.
check_smp() {
    local log="$1" bad=0 line n
    for line in \
        "# smp: hart=1 online" \
        "# smp: hart=2 online" \
        "# smp: hart=3 online" \
        "# smp: ipi recv=1" \
        "# smp: hart=0 alive" \
        "# smp: hart=1 alive" \
        "# smp: hart=2 alive" \
        "# smp: hart=3 alive"; do
        n="$(grep -Fc "$line" "$log" || true)"
        if [ "${n:-0}" -ne 1 ]; then
            echo "# dòng '$line' xuất hiện ${n:-0} lần, cần đúng 1"
            bad=1
        fi
    done
    # **KT-338c** (D2-244 tầng 1) — dòng bằng chứng **hộp thư IPI bitmask dùng chung**:
    #   `# ipi: mailbox posted=<n> coalesced=<n> sent=<n> drained=<n> empty=<n> sgi=0 target=1`
    # Đúng **một** lần, và `drained >= 1`, `empty = 0`: nếu SGI tới mà bitmask rỗng thì wake đã
    # bị mất (đúng bẫy KT-336c) — TAP 11 vẫn có thể `ok` nếu chỉ đếm IPI, nên phép kiểm này mới là
    # thứ **đo** tầng hộp thư IPI.
    n="$(grep -cE '^# ipi: mailbox posted=[0-9]+ coalesced=[0-9]+ sent=[0-9]+ drained=[0-9]+ empty=[0-9]+ sgi=0 target=1$' "$log" || true)"
    if [ "${n:-0}" -ne 1 ]; then
        echo "# dòng '# ipi: mailbox …' xuất hiện ${n:-0} lần, cần đúng 1"
        bad=1
    fi
    line="$(grep -E '^# ipi: mailbox ' "$log" || true)"
    dband="$(printf '%s\n' "$line" | sed -n 's/.* drained=\([0-9][0-9]*\).*/\1/p')"
    dbempty="$(printf '%s\n' "$line" | sed -n 's/.* empty=\([0-9][0-9]*\).*/\1/p')"
    if [ -z "$dband" ] || [ "$dband" -lt 1 ]; then
        echo "# '# ipi: mailbox' có drained=${dband:-none} — hart đích chưa drain bitmask (hộp thư chưa nối)"
        bad=1
    fi
    if [ -z "$dbempty" ] || [ "$dbempty" -ne 0 ]; then
        echo "# '# ipi: mailbox' có empty=${dbempty:-none} — SGI tới mà bitmask rỗng (mất đánh thức)"
        bad=1
    fi
    return "$bad"
}

# ---------------------------------------------------------------- kiểm dòng `# tlbi:` (KT-262)
# Ba dòng **bằng chứng shootdown** — đây là phần "TLB của hart khác đã bị xoá" của B3.6:
#
#   `# tlbi: hart=1 read1=… match=1`   hart 1 **đã nạp** entry vào TLB (nếu không, "fault" sau
#                                      `unmap` không chứng minh được gì);
#   `# tlbi: shootdown … acks=N expected=N ok=1`
#                                      **mọi** hart phụ đã ack (N = `EXPECT_SMP - 1`);
#   `# tlbi: hart=1 read2 … fault=1`   hart 1 **fault** sau `unmap` ⇒ TLB của nó đã sạch.
#
# Đòi **đúng một** dòng mỗi loại: in lặp nghĩa là shootdown chạy hai lần (hoặc log bịa).
check_tlbi() {
    local log="$1" bad=0 n line
    for line in \
        "# tlbi: hart=1 read1=" \
        "# tlbi: shootdown " \
        "# tlbi: hart=1 read2 "; do
        n="$(grep -Fc "$line" "$log" || true)"
        if [ "${n:-0}" -ne 1 ]; then
            echo "# dòng '$line' xuất hiện ${n:-0} lần, cần đúng 1"
            bad=1
        fi
    done
    # Nội dung từng dòng: `match=1` (hart 1 đã nạp TLB), `acks=N expected=N ok=1` (đủ ack),
    # `fault=1` (hart 1 fault sau unmap). So **chuỗi con** nên thêm trường vẫn khớp.
    grep -F "# tlbi: hart=1 read1=" "$log" | grep -Fq "match=1" || {
        echo "# dòng read1 của hart 1 không có 'match=1' (hart 1 chưa nạp TLB)"
        bad=1
    }
    # Ba trường của dòng shootdown kiểm **riêng** (thứ tự in là `expected=` rồi `acks=`, và
    # đổi thứ tự in không được làm bộ kiểm mù).
    local sd
    sd="$(grep -F "# tlbi: shootdown " "$log" || true)"
    case "$sd" in
        *"expected=$EXPECT_ACKS"*) ;;
        *)
            echo "# dòng shootdown không có 'expected=$EXPECT_ACKS'"
            bad=1
            ;;
    esac
    case "$sd" in
        *"acks=$EXPECT_ACKS"*) ;;
        *)
            echo "# dòng shootdown không có 'acks=$EXPECT_ACKS' (thiếu ack)"
            bad=1
            ;;
    esac
    case "$sd" in
        *"ok=1"*) ;;
        *)
            echo "# dòng shootdown không có 'ok=1'"
            bad=1
            ;;
    esac
    grep -F "# tlbi: hart=1 read2 " "$log" | grep -Fq "fault=1" || {
        echo "# dòng read2 của hart 1 không có 'fault=1' (TLB của hart 1 chưa bị xoá)"
        bad=1
    }
    return "$bad"
}

# ---------------------------------------------------------------- kiểm hash ảnh (KT-265 / D2-80)
# `check_digest <log>`: 0 ⇔ log có **đúng một** `# conf image: build=<16 hex> text=<len>` và cả
# hai trường khớp ELF đang chạy (`WANT_BUILD`/`WANT_TEXT` do `image_digest.py` băm từ tệp).
# Đây là bất biến **neo ảnh**: sha256 tệp không chứng minh được đoạn mã **đang chạy** là đoạn mã
# trong tệp; dòng kernel tự in thì chứng minh được.
check_digest() {
    local log="$1" bad=0 n got_build got_text
    n="$(grep -cE '^# conf image: build=[0-9a-f]{16} text=[0-9]+$' "$log" || true)"
    if [ "${n:-0}" -ne 1 ]; then
        echo "# dòng '# conf image:' xuất hiện ${n:-0} lần, cần đúng 1"
        bad=1
    fi
    got_build="$(sed -n 's/^# conf image: build=\([0-9a-f]*\) text=.*/\1/p' "$log" | head -1)"
    got_text="$(sed -n 's/^# conf image: build=.* text=\([0-9]*\)$/\1/p' "$log" | head -1)"
    if [ "$got_build" != "$WANT_BUILD" ]; then
        echo "# image-build=${got_build:-none} lệch ELF ($WANT_BUILD)"
        bad=1
    fi
    if [ "$got_text" != "$WANT_TEXT" ]; then
        echo "# image-text=${got_text:-none} lệch ELF ($WANT_TEXT)"
        bad=1
    fi
    return "$bad"
}

# ---------------------------------------------------------------- kiểm dòng `# umode:` (KT-269)
# **Bằng chứng U-mode**: đúng **một** dòng `# umode: el0 ran svc=<n> ret=<v>` — nó chỉ được in
# khi handler `svc` **thật sự** đọc được số hiệu syscall từ `x8` của EL0 và trả kết quả qua
# `x1` (quy ước `[calling.aarch64]`). Ảnh chỉ chạy EL1 (không `eret` xuống EL0) sẽ **không** có
# dòng này ⇒ ĐỎ, dù TAP 1..15 vẫn xanh.
check_umode() {
    local log="$1" bad=0 n
    n="$(grep -cE '^# umode: el0 ran svc=[0-9]+ ret=[0-9]+$' "$log" || true)"
    if [ "${n:-0}" -ne 1 ]; then
        echo "# dòng '# umode: el0 ran svc=<n> ret=<v>' xuất hiện ${n:-0} lần, cần đúng 1"
        bad=1
    fi
    # `svc #0` ⇒ imm16 = 0; `ret` phải > 0 (DebugPutStr trả độ dài chuỗi đã in).
    grep -Eq '^# umode: el0 ran svc=0 ret=[1-9][0-9]*$' "$log" || {
        echo "# dòng '# umode: el0 ran svc=0 ret=<len>' không đúng (imm16 phải 0, ret > 0)"
        bad=1
    }
    return "$bad"
}

# ------------------------------------------------------- kiểm pha ELF-probe (KT-432a, mốc 1)
# **Bằng chứng kernel-side** của mốc 1 parity aarch64 (`D2-296`) — ba nhóm, **đúng một** dòng mỗi
# nhóm, mọi số đọc từ log (không hard-code số đo):
#
#   `# umode: elf load src=image entry=0x71600000 … segs=… pages=… neg_magic=2 neg_machine=20 neg_empty=1`
#       loader đã nạp ELF **thật** trong ảnh và **cả ba** ca âm bị `vifast-elf` từ chối với mã có
#       tên (2/20/1). Thiếu ⇒ ELF không được nạp/không có ca âm ⇒ ĐỎ.
#   `# umode: exec entry=0x71600000 bytes=… segs=… clock=… ok=1`
#       dòng **đúng khuôn** yêu cầu của `KT-432a`: entry thật của ELF, số byte, số `PT_LOAD`, giá
#       trị `ClockRead` **kernel** giữ, và `ok=1` chỉ khi mọi điều kiện đo được đúng.
#   `# umode: exec probe … puts=… clock1=… clock2=… exit=0 neg_…`
#       `DebugPutStr` ≥ 2 lần (kernel đếm từ kết quả `dispatch`), đồng hồ **đơn điệu** và khác 0,
#       mã thoát 0.
#
# TAP 35 vẫn có thể `ok` nếu ảnh tự khai — ba dòng này (kernel đọc `dispatch`/`Machine`) là thứ
# không được thiếu.
check_elfprobe() {
    local log="$1" bad=0 n line puts clock1 clock2
    n="$(grep -cE '^# umode: elf load src=image entry=0x71600000 bytes=[0-9]+ ' "$log" || true)"
    if [ "${n:-0}" -ne 1 ]; then
        echo "# dòng '# umode: elf load src=image entry=0x71600000 …' xuất hiện ${n:-0} lần, cần đúng 1"
        bad=1
    fi
    line="$(grep -E '^# umode: elf load src=image entry=0x71600000 ' "$log" || true)"
    for want in "neg_magic=2" "neg_machine=20" "neg_empty=1" "ok=1"; do
        case "$line" in
            *"$want"*) ;;
            *)
                echo "# dòng '# umode: elf load' không có '$want' (KT-432a: ca âm ELF phải bị từ chối đúng mã)"
                bad=1
                ;;
        esac
    done
    n="$(grep -cE '^# umode: exec entry=0x71600000 bytes=[1-9][0-9]* segs=[1-9][0-9]* clock=[1-9][0-9]* ok=1$' "$log" || true)"
    if [ "${n:-0}" -ne 1 ]; then
        echo "# dòng '# umode: exec entry=0x71600000 bytes=… segs=… clock=… ok=1' xuất hiện ${n:-0} lần, cần đúng 1"
        bad=1
    fi
    line="$(grep -E '^# umode: exec probe ' "$log" || true)"
    n="$(grep -cE '^# umode: exec probe ' "$log" || true)"
    if [ "${n:-0}" -ne 1 ]; then
        echo "# dòng '# umode: exec probe …' xuất hiện ${n:-0} lần, cần đúng 1"
        bad=1
    fi
    # `puts` (kernel đếm `DebugPutStr` trả `value == len`) phải ≥ 2; đồng hồ phải khác 0 và không lùi.
    puts="$(printf '%s\n' "$line" | sed -n 's/.* puts=\([0-9][0-9]*\) .*/\1/p')"
    clock1="$(printf '%s\n' "$line" | sed -n 's/.* clock1=\([0-9][0-9]*\) .*/\1/p')"
    clock2="$(printf '%s\n' "$line" | sed -n 's/.* clock2=\([0-9][0-9]*\) .*/\1/p')"
    if [ -z "$puts" ] || [ "$puts" -lt 2 ]; then
        echo "# dòng '# umode: exec probe' có puts='${puts:-none}', cần ≥ 2 (DebugPutStr từ EL0)"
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
    for want in "exit=0" "neg_magic=2" "neg_machine=20" "neg_empty=1"; do
        case "$line" in
            *"$want"*) ;;
            *)
                echo "# dòng '# umode: exec probe' không có '$want'"
                bad=1
                ;;
        esac
    done
    # Nhãn TAP cuối phải **đích danh** (một `ok 35` cùng số nhưng nhãn khác ⇒ ĐỎ).
    n="$(grep -Fxc 'ok 35 - umode: elf exec (DebugPutStr+Clock+Exit)' "$log" || true)"
    if [ "${n:-0}" -ne 1 ]; then
        echo "# dòng 'ok 35 - umode: elf exec (DebugPutStr+Clock+Exit)' xuất hiện ${n:-0} lần, cần đúng 1"
        bad=1
    fi
    return "$bad"
}

# ------------------------------------------------------- kiểm pha ramdisk (KT-432c, mốc 2a)
# **Bằng chứng kernel-side** của mốc 2a parity aarch64 (`D2-309`): "ramdisk" = bảng tĩnh
# `{tên, bytes}` với **hai** chương trình trong ảnh (`vifast-kbin-aarch64/src/ramdisk.rs`), và
# pshell (kernel-mode) có lệnh `run <tên>` chọn chương trình. Bằng chứng gồm bốn nhóm, mọi số
# đọc từ log (không hard-code số đo):
#
#   `# umode: ramdisk table entries=2 names=hello,hi hello_bytes=… hi_bytes=… hello_pages=…
#    hi_pages=… frames_used=… frames_total=… frames_left=… ok=1`
#       bảng có **đúng hai** mục và **cả hai** đã được nạp thật (`bytes` > 0, `pages` > 0). Một
#       chương trình thì "chọn theo tên" chỉ là đường duy nhất đổi nhãn — đúng thứ `KT-432c` đóng.
#   `pshell> run hello` / `pshell> run hi`
#       lệnh `run` **đi qua pshell** (echo trước khi thực thi): nếu ảnh tự chạy ELF mà không có
#       vòng lệnh của shell thì hai dòng này không tồn tại.
#   `# umode: ramdisk run name=nosuch ok=0 err=NoSuchProgram`
#       ca âm **có tên**: tên không có trong bảng ⇒ lỗi **có mã**, **không** PANIC (dòng `PANIC`
#       bị `check_log` chặn toàn cục). Đây là khác biệt giữa "từ chối có tên" và "halt".
#   `# umode: ramdisk run name=hi bytes=… pages=… entry=0x… exit=0 puts=… clock1=… clock2=…
#    tcb=Inactive frames_left=… ok=1`
#       chương trình **thứ hai** chạy thật ở EL0: `exit=0`, `puts` ≥ 2 (kernel đếm từ kết quả
#       `dispatch`, không tin lời EL0), `clock1` > 0 và `clock2` ≥ `clock1`, `tcb=Inactive` (kernel
#       đọc `Machine`) — tức đã **quay lại pshell** sau `Exit`.
#
# Ca ramdisk (TAP 36 trong danh sách 1..39) vẫn có thể `ok` nếu ảnh tự khai — bốn nhóm dòng này
# (kernel đọc `dispatch`/`Machine`) là thứ không được thiếu.
check_ramdisk() {
    local log="$1" bad=0 n line puts clock1 clock2
    n="$(grep -cE '^# umode: ramdisk table ' "$log" || true)"
    if [ "${n:-0}" -ne 1 ]; then
        echo "# dòng '# umode: ramdisk table …' xuất hiện ${n:-0} lần, cần đúng 1 (KT-432c)"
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
    # Lệnh `run` phải đi qua pshell: đúng một lần mỗi dòng echo của vòng lệnh.
    for want in 'pshell> run hello' 'pshell> run nosuch' 'pshell> run hi'; do
        n="$(grep -Fxc "$want" "$log" || true)"
        if [ "${n:-0}" -ne 1 ]; then
            echo "# dòng '$want' xuất hiện ${n:-0} lần, cần đúng 1 (lệnh run của pshell)"
            bad=1
        fi
    done
    # Ca âm **có tên** — không PANIC, có mã lỗi.
    n="$(grep -cE '^# umode: ramdisk run name=nosuch ok=0 err=NoSuchProgram$' "$log" || true)"
    if [ "${n:-0}" -ne 1 ]; then
        echo "# dòng '# umode: ramdisk run name=nosuch ok=0 err=NoSuchProgram' xuất hiện ${n:-0} lần, cần đúng 1 (ca âm có tên)"
        bad=1
    fi
    # Chương trình **thứ hai** (`hi`) chạy sạch ở EL0 — số đo kernel-side.
    n="$(grep -cE '^# umode: ramdisk run name=hi bytes=[1-9][0-9]* pages=[1-9][0-9]* ' "$log" || true)"
    if [ "${n:-0}" -ne 1 ]; then
        echo "# dòng '# umode: ramdisk run name=hi bytes=… pages=…' xuất hiện ${n:-0} lần, cần đúng 1"
        bad=1
    fi
    line="$(grep -E '^# umode: ramdisk run name=hi ' "$log" || true)"
    for want in "exit=0" "tcb=Inactive" "ok=1"; do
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
        echo "# dòng '# umode: ramdisk run name=hi' có puts='${puts:-none}', cần ≥ 2 (DebugPutStr từ EL0)"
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
    # Dòng tổng của vòng lệnh phải thấy **cả** một lần chạy thành công **và** một ca âm có tên.
    line="$(grep -E '^# umode: ramdisk summary ' "$log" || true)"
    n="$(grep -cE '^# umode: ramdisk summary ' "$log" || true)"
    if [ "${n:-0}" -ne 1 ]; then
        echo "# dòng '# umode: ramdisk summary …' xuất hiện ${n:-0} lần, cần đúng 1"
        bad=1
    fi
    for want in "neg=[1-9][0-9]*" "table=1" "chain=1"; do
        printf '%s\n' "$line" | grep -qE " $want( |$)" || {
            echo "# dòng '# umode: ramdisk summary' thiếu '$want'"
            bad=1
        }
    done
    # Nhãn TAP cuối phải **đích danh** (một `ok 36` cùng số nhưng nhãn khác ⇒ ĐỎ).
    n="$(grep -Fxc 'ok 36 - umode: ramdisk run' "$log" || true)"
    if [ "${n:-0}" -ne 1 ]; then
        echo "# dòng 'ok 36 - umode: ramdisk run' xuất hiện ${n:-0} lần, cần đúng 1"
        bad=1
    fi
    return "$bad"
}

# ---------------------------------------------------------------- kiểm dòng `# sched:` (KT-443)
#
# Mốc 2b (`D2-313`) không chỉ cần `ok 37`: bốn nhóm **bằng chứng kernel-side** phải có, đúng
# **một** lần mỗi nhóm, và mang **giá trị đo được** (không phải nhãn tự khai):
#
#   `# umode: sched setup tasks=2 run_tcb=<n> core_tcb=<m> distinct=1 … ok=1`
#       TCB của tác vụ `run` **khác** TCB pha core (`run_tcb != core_tcb`) — đúng yêu cầu "TCB
#       riêng", không phải đổi nhãn trên cùng một TCB.
#   `# umode: sched neg tcb arena=256 need=512 err=NotEnoughMemory code=9 named=1 panic=0`
#       ca âm **có tên**: cấp TCB từ Untyped **thiếu byte** ⇒ core trả `NotEnoughMemory` (mã 9),
#       kernel **đi tiếp** (không `PANIC`, không halt) — đúng khuôn "lỗi có tên, không PANIC".
#   `# shell: resume enter … enters=1 ok=1` + `# shell: resume after run ok=1 …`
#       shell U-mode **chạy lại** sau `run <tên>` (pha thứ ba của `shell.elf`): `Exit` sạch
#       (`exit=0`, `state=Inactive`), `enters=1` (đúng **một** lần), `puts` kernel đếm ≥ 4,
#       `echo` ≥ 1 — bằng chứng từ `dispatch` + `Machine`, không tin lời U-mode (D2-102).
#   `ok 37 - umode: shell resume after run`
#       nhãn TAP cuối **đích danh** (một `ok 37` cùng số nhưng nhãn khác ⇒ ĐỎ).
check_sched2b() {
    local log="$1" bad=0 n line run_tcb core_tcb puts echo_n
    n="$(grep -cE '^# umode: sched setup ' "$log" || true)"
    if [ "${n:-0}" -ne 1 ]; then
        echo "# dòng '# umode: sched setup …' xuất hiện ${n:-0} lần, cần đúng 1 (KT-443)"
        bad=1
    fi
    line="$(grep -E '^# umode: sched setup ' "$log" || true)"
    for want in "tasks=2" "distinct=1" "ok=1"; do
        case "$line" in
            *"$want"*) ;;
            *)
                echo "# dòng '# umode: sched setup' không có '$want'"
                bad=1
                ;;
        esac
    done
    run_tcb="$(printf '%s\n' "$line" | sed -n 's/.* run_tcb=\([0-9][0-9]*\) .*/\1/p')"
    core_tcb="$(printf '%s\n' "$line" | sed -n 's/.* core_tcb=\([0-9][0-9]*\) .*/\1/p')"
    if [ -z "$run_tcb" ] || [ -z "$core_tcb" ] || [ "$run_tcb" = "$core_tcb" ]; then
        echo "# '# umode: sched setup' có run_tcb='${run_tcb:-none}' core_tcb='${core_tcb:-none}' — cần hai TCB **khác** nhau"
        bad=1
    fi
    n="$(grep -cE '^# umode: sched neg tcb arena=256 need=512 err=NotEnoughMemory code=9 named=1 panic=0$' "$log" || true)"
    if [ "${n:-0}" -ne 1 ]; then
        echo "# dòng ca âm '# umode: sched neg tcb … err=NotEnoughMemory … panic=0' xuất hiện ${n:-0} lần, cần đúng 1"
        bad=1
    fi
    n="$(grep -cE '^# sched: pick task=run ' "$log" || true)"
    if [ "${n:-0}" -lt 1 ]; then
        echo "# dòng '# sched: pick task=run …' xuất hiện ${n:-0} lần, cần ≥ 1 (vòng lặp chọn tác vụ)"
        bad=1
    fi
    n="$(grep -cE '^# sched: pick task=shell ' "$log" || true)"
    if [ "${n:-0}" -ne 1 ]; then
        echo "# dòng '# sched: pick task=shell …' xuất hiện ${n:-0} lần, cần đúng 1"
        bad=1
    fi
    n="$(grep -cE '^# shell: resume enter .* enters=1 ok=1$' "$log" || true)"
    if [ "${n:-0}" -ne 1 ]; then
        echo "# dòng '# shell: resume enter … enters=1 ok=1' xuất hiện ${n:-0} lần, cần đúng 1"
        bad=1
    fi
    n="$(grep -cE '^# shell: resume after run ' "$log" || true)"
    if [ "${n:-0}" -ne 1 ]; then
        echo "# dòng '# shell: resume after run …' xuất hiện ${n:-0} lần, cần đúng 1"
        bad=1
    fi
    line="$(grep -E '^# shell: resume after run ' "$log" || true)"
    for want in "ok=1" "exit=0" "state=Inactive" "enters=1"; do
        case "$line" in
            *"$want"*) ;;
            *)
                echo "# dòng '# shell: resume after run' không có '$want'"
                bad=1
                ;;
        esac
    done
    puts="$(printf '%s\n' "$line" | sed -n 's/.* puts=\([0-9][0-9]*\) .*/\1/p')"
    echo_n="$(printf '%s\n' "$line" | sed -n 's/.* echo=\([0-9][0-9]*\) .*/\1/p')"
    if [ -z "$puts" ] || [ "$puts" -lt 4 ]; then
        echo "# dòng '# shell: resume after run' có puts='${puts:-none}', cần ≥ 4 (DebugPutStr từ shell)"
        bad=1
    fi
    if [ -z "$echo_n" ] || [ "$echo_n" -lt 1 ]; then
        echo "# dòng '# shell: resume after run' có echo='${echo_n:-none}', cần ≥ 1 (EV_ECHO kernel rút được)"
        bad=1
    fi
    n="$(grep -Fxc 'ok 37 - umode: shell resume after run' "$log" || true)"
    if [ "${n:-0}" -ne 1 ]; then
        echo "# dòng 'ok 37 - umode: shell resume after run' xuất hiện ${n:-0} lần, cần đúng 1"
        bad=1
    fi
    n="$(grep -cE '^# sched: done .* ok=1$' "$log" || true)"
    if [ "${n:-0}" -ne 1 ]; then
        echo "# dòng '# sched: done … ok=1' xuất hiện ${n:-0} lần, cần đúng 1"
        bad=1
    fi
    return "$bad"
}

# ---------------------------------------------------------------- kiểm dòng `# umode: ipc` (KT-453)
#
# Mốc 2c (`D2-314`) không chỉ cần `ok 38`: **bảy** nhóm bằng chứng kernel-side phải có, đúng
# **một** lần mỗi nhóm, mang **giá trị đo được** (không phải nhãn tự khai):
#
#   `# umode: ipc load … same_va=1 pa_a=… pa_b=… pa_diff=1 … ok=1`
#       Hai ELF ở **cùng** VA `0x71A0_0000` nhưng **hai** bảng trang khác nhau ⇒ **hai** PA khác
#       nhau. Nếu chỉ có một bảng trang thì `pa_diff=0` (dán nhãn) ⇒ ĐỎ.
#   `# umode: ipc vs name=a|b asid=… root_low=… ttbr0=… ok=1` + `# umode: ipc vmap vs=b …`
#       `TTBR0_EL1` **đọc từ phần cứng** (hai giá trị khác nhau, hai `ASID` khác nhau) và nửa thấp
#       của bảng B dịch đúng các VA mà kernel chạm trong lúc `TTBR0` = B.
#   `# umode: ipc frames … frames_added=… frames_left=… ok=1` + `# umode: ipc rig …`
#       Chi phí frame **đo được** của bảng thứ hai + hai chương trình; rig (`Endpoint` + `Reply` +
#       hai CSpace + hai TCB) có `caps_ok=1 distinct=1` — cap đọc **từ `Machine`**.
#   `# umode: ipc ranges … released/freed… used=… max=8 ok=1`
#       `MAX_USER_RANGES = 8` **không bị nới**: dải đã chết của pha ramdisk được **giải phóng**
#       (3 ô) rồi ô trống **tái dùng** cho vùng VA chung ⇒ `used=6 max=8`.
#   `# umode: ipc neg call … err=InvalidCapability code=1 named=1 panic=0`
#       Ca âm #1 **có tên**: `Call` trên ô CSpace rỗng, kernel ghi mã lỗi thật, không PANIC.
#   `# umode: ipc call unbound … state=BlockedOnSend call=1 … named=1 panic=0 ok=1`
#       Ca âm #2 **có tên**: `Call` tới `Endpoint` **chưa ai Recv** ⇒ core **chặn** (không panic).
#   `# umode: ipc switch i=… from=… to=… asid=… ttbr0=… diff=1 ok=1` + `# umode: ipc msg …`
#       Từng lần **đổi bảng trang thật** (≥ 3) và hai chiều message `call`/`reply` có nhãn đúng.
#   `# umode: ipc procs=2 … call=ok reply=<n> … ok=1`
#       Dòng chính: `reply == req + 1` **và** `exit_a == reply` (hai nguồn độc lập: vùng nhận của
#       client + `exit_code` của TCB) ⇒ giá trị quay về **đúng**, không phải hằng ghi đè.
#   `ok 38 - umode: ipc two procs`
#       nhãn TAP cuối **đích danh** (một `ok 38` cùng số nhưng nhãn khác ⇒ ĐỎ).
check_ipc2c() {
    local log="$1" bad=0 n line want
    local asid_a asid_b ttbr0_a ttbr0_b switch_n req reply exit_a exit_b used freed puts_a puts_b
    # ---- dòng chính
    n="$(grep -cE '^# umode: ipc procs=2 ' "$log" || true)"
    if [ "${n:-0}" -ne 1 ]; then
        echo "# dòng '# umode: ipc procs=2 …' xuất hiện ${n:-0} lần, cần đúng 1 (KT-453)"
        bad=1
    fi
    line="$(grep -E '^# umode: ipc procs=2 ' "$log" || true)"
    for want in "procs=2" "ttbr0_diff=1" "pa_diff=1" "cs_distinct=1" "call=ok" "same_va=0x71a00000" \
        "ranges_max=8" "ok=1"; do
        case "$line" in
            *"$want"*) ;;
            *)
                echo "# dòng '# umode: ipc procs=2' không có '$want' (hai tiến trình/VSpace thật)"
                bad=1
                ;;
        esac
    done
    asid_a="$(printf '%s \n' "$line" | sed -n 's/.* asid_a=\([0-9][0-9]*\) .*/\1/p')"
    asid_b="$(printf '%s \n' "$line" | sed -n 's/.* asid_b=\([0-9][0-9]*\) .*/\1/p')"
    if [ -z "$asid_a" ] || [ -z "$asid_b" ] || [ "$asid_a" = "$asid_b" ]; then
        echo "# '# umode: ipc procs=2' có asid_a='${asid_a:-none}' asid_b='${asid_b:-none}' — cần **hai ASID khác** nhau"
        bad=1
    fi
    ttbr0_a="$(printf '%s \n' "$line" | sed -n 's/.* ttbr0_a=\(0x[0-9a-f][0-9a-f]*\) .*/\1/p')"
    ttbr0_b="$(printf '%s \n' "$line" | sed -n 's/.* ttbr0_b=\(0x[0-9a-f][0-9a-f]*\) .*/\1/p')"
    if [ -z "$ttbr0_a" ] || [ -z "$ttbr0_b" ] || [ "$ttbr0_a" = "$ttbr0_b" ]; then
        echo "# '# umode: ipc procs=2' có ttbr0_a='${ttbr0_a:-none}' ttbr0_b='${ttbr0_b:-none}' — cần hai **bảng trang** khác nhau"
        bad=1
    fi
    # `TTBR0[63:48]` = **ASID** (16 bit) — phải khớp `asid_a`/`asid_b` (đọc từ phần cứng, không tin nhãn).
    local hw_asid_a hw_asid_b
    # `TTBR0[63:48]` = ASID; `& 0xFFFF` để phép toán bash không bị bit 63 (dấu) làm sai.
    hw_asid_a="$(( (ttbr0_a >> 48) & 0xFFFF ))"
    hw_asid_b="$(( (ttbr0_b >> 48) & 0xFFFF ))"
    if [ -n "$ttbr0_a" ] && [ -n "$asid_a" ] && [ "$hw_asid_a" -ne "$asid_a" ]; then
        echo "# TTBR0 của a có ASID=$hw_asid_a nhưng asid_a=$asid_a (bảng trang chưa thật sự đổi ASID)"
        bad=1
    fi
    if [ -n "$ttbr0_b" ] && [ -n "$asid_b" ] && [ "$hw_asid_b" -ne "$asid_b" ]; then
        echo "# TTBR0 của b có ASID=$hw_asid_b nhưng asid_b=$asid_b (bảng trang chưa thật sự đổi ASID)"
        bad=1
    fi
    switch_n="$(printf '%s \n' "$line" | sed -n 's/.* switch=\([0-9][0-9]*\) .*/\1/p')"
    if [ -z "$switch_n" ] || [ "$switch_n" -lt 3 ]; then
        echo "# '# umode: ipc procs=2' có switch='${switch_n:-none}', cần ≥ 3 (chuyển TTBR0/ASID thật)"
        bad=1
    fi
    req="$(printf '%s \n' "$line" | sed -n 's/.* req=\([0-9][0-9]*\) .*/\1/p')"
    reply="$(printf '%s \n' "$line" | sed -n 's/.* reply=\([0-9][0-9]*\) .*/\1/p')"
    exit_a="$(printf '%s \n' "$line" | sed -n 's/.* exit_a=\([0-9][0-9]*\) .*/\1/p')"
    exit_b="$(printf '%s \n' "$line" | sed -n 's/.* exit_b=\([0-9][0-9]*\) .*/\1/p')"
    if [ -z "$req" ] || [ "$req" -eq 0 ]; then
        echo "# '# umode: ipc procs=2' có req='${req:-none}', cần > 0 (MR0 của Call)"
        bad=1
    fi
    if [ -z "$reply" ] || [ -z "$req" ] || [ "$reply" -ne $((req + 1)) ]; then
        echo "# '# umode: ipc procs=2' có reply='${reply:-none}' — cần = req+1 (server tính, không phải hằng)"
        bad=1
    fi
    if [ -z "$exit_a" ] || { [ -n "$reply" ] && [ "$exit_a" -ne "$reply" ]; }; then
        echo "# '# umode: ipc procs=2' có exit_a='${exit_a:-none}' — cần = reply (mã thoát của client là giá trị nhận được)"
        bad=1
    fi
    if [ -z "$exit_b" ] || [ "$exit_b" -ne 0 ]; then
        echo "# '# umode: ipc procs=2' có exit_b='${exit_b:-none}', cần 0 (server thoát sạch)"
        bad=1
    fi
    used="$(printf '%s \n' "$line" | sed -n 's/.* ranges_used=\([0-9][0-9]*\) .*/\1/p')"
    freed="$(printf '%s \n' "$line" | sed -n 's/.* ranges_freed=\([0-9][0-9]*\) .*/\1/p')"
    if [ -z "$freed" ] || [ "$freed" -lt 3 ]; then
        echo "# '# umode: ipc procs=2' có ranges_freed='${freed:-none}', cần ≥ 3 (giải phóng dải đã chết, KHÔNG nới MAX_USER_RANGES)"
        bad=1
    fi
    if [ -z "$used" ] || [ "$used" -gt 8 ]; then
        echo "# '# umode: ipc procs=2' có ranges_used='${used:-none}', cần ≤ 8 (trần MAX_USER_RANGES)"
        bad=1
    fi
    puts_a="$(printf '%s \n' "$line" | sed -n 's/.* puts_a=\([0-9][0-9]*\) .*/\1/p')"
    puts_b="$(printf '%s \n' "$line" | sed -n 's/.* puts_b=\([0-9][0-9]*\) .*/\1/p')"
    if [ -z "$puts_a" ] || [ "$puts_a" -lt 1 ] || [ -z "$puts_b" ] || [ "$puts_b" -lt 1 ]; then
        echo "# '# umode: ipc procs=2' có puts_a='${puts_a:-none}' puts_b='${puts_b:-none}', cần ≥ 1 mỗi bên (DebugPutStr fail-closed của từng tiến trình)"
        bad=1
    fi
    # ---- hai banner **nội dung**: mỗi tiến trình in từ `.rodata` của **chính** ELF nó (cùng VA,
    #      khác PA ⇒ nội dung phải khác; nếu chỉ một bảng trang thì hai dòng giống nhau).
    for want in '# ipc: client up' '# ipc: server up'; do
        n="$(grep -Fxc "$want" "$log" || true)"
        if [ "${n:-0}" -ne 1 ]; then
            echo "# dòng '$want' xuất hiện ${n:-0} lần, cần đúng 1 (banner của **từng** tiến trình)"
            bad=1
        fi
    done
    # ---- ca âm #1 (có tên) và ca âm #2 (Endpoint chưa bind ⇒ chặn có tên)
    n="$(grep -cE '^# umode: ipc neg call proc=a slot=6 err=InvalidCapability code=1 named=1 panic=0$' "$log" || true)"
    if [ "${n:-0}" -ne 1 ]; then
        echo "# dòng ca âm '# umode: ipc neg call … err=InvalidCapability code=1 … panic=0' xuất hiện ${n:-0} lần, cần đúng 1"
        bad=1
    fi
    n="$(grep -cE '^# umode: ipc call unbound .*state=BlockedOnSend call=1 mr0=[1-9][0-9]* named=1 panic=0 ok=1$' "$log" || true)"
    if [ "${n:-0}" -ne 1 ]; then
        echo "# dòng ca âm '# umode: ipc call unbound … state=BlockedOnSend call=1 … ok=1' xuất hiện ${n:-0} lần, cần đúng 1"
        bad=1
    fi
    # ---- message hai chiều (nhãn đúng) + từng lần chuyển bảng trang
    n="$(grep -cE '^# umode: ipc msg dir=call from=a to=b label=448 len=1 mr0=[1-9][0-9]* label_ok=1 ok=1$' "$log" || true)"
    if [ "${n:-0}" -ne 1 ]; then
        echo "# dòng '# umode: ipc msg dir=call … label_ok=1' xuất hiện ${n:-0} lần, cần đúng 1"
        bad=1
    fi
    n="$(grep -cE '^# umode: ipc msg dir=reply from=b to=a label=449 len=1 mr0=[1-9][0-9]* ok=1$' "$log" || true)"
    if [ "${n:-0}" -ne 1 ]; then
        echo "# dòng '# umode: ipc msg dir=reply … ok=1' xuất hiện ${n:-0} lần, cần đúng 1"
        bad=1
    fi
    n="$(grep -cE '^# umode: ipc switch i=[1-9][0-9]* from=[ab] to=[ab] tcb=[0-9]+ asid=[12] ttbr0=0x[0-9a-f]+ diff=1 ok=1$' "$log" || true)"
    if [ "${n:-0}" -lt 3 ]; then
        echo "# dòng '# umode: ipc switch …' xuất hiện ${n:-0} lần, cần ≥ 3 (mỗi lần đổi TTBR0/ASID thật)"
        bad=1
    fi
    # Hai chiều chuyển phải **đủ** (a→b và b→a) — nếu chỉ một chiều thì "hai tiến trình" là giả.
    n="$(grep -cE '^# umode: ipc switch .* from=a to=b .*ttbr0=0x[0-9a-f]+ diff=1 ok=1$' "$log" || true)"
    if [ "${n:-0}" -lt 1 ]; then
        echo "# không có lần chuyển a→b nào (không đổi sang bảng trang của server)"
        bad=1
    fi
    n="$(grep -cE '^# umode: ipc switch .* from=b to=a .*ttbr0=0x[0-9a-f]+ diff=1 ok=1$' "$log" || true)"
    if [ "${n:-0}" -lt 1 ]; then
        echo "# không có lần chuyển b→a nào (không quay lại bảng trang của client)"
        bad=1
    fi
    # ---- dòng nạp/rig/dải/ánh xạ của VSpace B
    n="$(grep -cE '^# umode: ipc load procs=2 .*same_va=1 .*pa_diff=1 .*' "$log" || true)"
    if [ "${n:-0}" -ne 1 ]; then
        echo "# dòng '# umode: ipc load … same_va=1 … pa_diff=1' xuất hiện ${n:-0} lần, cần đúng 1"
        bad=1
    fi
    for want in a b; do
        n="$(grep -cE "^# umode: ipc vs name=$want asid=[0-9]+ root_low=0x[0-9a-f]+ ttbr0=0x[0-9a-f]+ entry=0x71a00000 .*ok=1\$" "$log" || true)"
        if [ "${n:-0}" -ne 1 ]; then
            echo "# dòng '# umode: ipc vs name=$want … entry=0x71a00000 … ok=1' xuất hiện ${n:-0} lần, cần đúng 1"
            bad=1
        fi
    done
    n="$(grep -cE '^# umode: ipc vmap vs=b va=0x[0-9a-f]+ pa=0x[0-9a-f]+ level=[0-9]+ ok=1$' "$log" || true)"
    if [ "${n:-0}" -lt 5 ]; then
        echo "# dòng '# umode: ipc vmap vs=b …' xuất hiện ${n:-0} lần, cần ≥ 5 (nửa thấp của bảng B dịch đúng)"
        bad=1
    fi
    n="$(grep -cE '^# umode: ipc rig .*caps_ok=1 distinct=1 .*ok=1$' "$log" || true)"
    if [ "${n:-0}" -ne 1 ]; then
        echo "# dòng '# umode: ipc rig … caps_ok=1 distinct=1 … ok=1' xuất hiện ${n:-0} lần, cần đúng 1"
        bad=1
    fi
    n="$(grep -cE '^# umode: ipc ranges .*used=[0-9]+ max=8 ok=1$' "$log" || true)"
    if [ "${n:-0}" -ne 1 ]; then
        echo "# dòng '# umode: ipc ranges … max=8 ok=1' xuất hiện ${n:-0} lần, cần đúng 1 (không nới MAX_USER_RANGES)"
        bad=1
    fi
    n="$(grep -cE '^# umode: ipc frames frames_before=[0-9]+ frames_added=[1-9][0-9]* .* ok=1$' "$log" || true)"
    if [ "${n:-0}" -ne 1 ]; then
        echo "# dòng '# umode: ipc frames … frames_added>0 … ok=1' xuất hiện ${n:-0} lần, cần đúng 1 (chi phí frame đo được)"
        bad=1
    fi
    # ---- nhãn TAP cuối **đích danh**
    n="$(grep -Fxc 'ok 38 - umode: ipc two procs' "$log" || true)"
    if [ "${n:-0}" -ne 1 ]; then
        echo "# dòng 'ok 38 - umode: ipc two procs' xuất hiện ${n:-0} lần, cần đúng 1"
        bad=1
    fi
    return "$bad"
}

# ---------------------------------------------------------------- kiểm dòng `# ns:` (KT-458)
#
# Mốc 3 parity aarch64 (`D2-318`/`D2-321`/`D2-323`) không chỉ cần `ok 39`: bằng chứng
# **kernel-side** phải có (cut-and-paste từ `Machine`, không tin lời U-mode):
#
#   `# ns: load procs=3 … namesrv=0x…+…p server=… client=… ok=1`
#       ba ELF được **nạp thật** bằng loader chung (cùng nguồn `user/namesrv/` +
#       `user/programs/namesrv_qemu.rs` — **0 dòng sửa**).
#   `# ns: rig … caps_ok=1 distinct=1 … ok=1`
#       rig có `NS_EP` + `Endpoint` dịch vụ + hai `Reply` + ba TCB + ba CSpace **riêng**.
#   `# ns: ranges … used=8 max=8 ok=1`
#       `MAX_USER_RANGES` **không bị nới**: dải `ipc2c` đã chết được trả lại, ba dải mới tái dùng.
#   `# ns: register name=srv ep=48 ok=1 cap=ok` + `# ns: lookup name=srv ep=48 ok=1 cap=ok`
#       chính `namesrv_qemu.rs` in ra sau khi dịch vụ giữ cap (`CNode.Move` 13→48) và trả cap.
#   `# ns: umode procs=3 … register=1 lookup=1 cap_ns=1 cap_cli=1 grant_ns=1 grant_cli=1
#      same_obj=1 ipc_call=1 ipc_mr=42 client_exit=43 server_exit=0 … ok=1`
#       dòng chính: cap `cn_ns[48]` và cap trong **window client** cùng `ObjId`, `ty=Endpoint`,
#       `alive`, `rights & RIGHT_GRANT`; `Call` của client trên **chính cap vừa nhận** có
#       `endpoint_last_mr = 42`; client thoát bằng `42+1` **và** server thoát 0 — hai nguồn độc
#       lập cho cùng một vòng `Call`/`Recv`/`Reply`.
#   `ok 39 - ns: register lookup cap + ipc`
#       nhãn TAP cuối **đích danh** (cùng số nhưng nhãn khác ⇒ ĐỎ).
check_ns3() {
    local log="$1" bad=0 n line want
    n="$(grep -cE '^# ns: load procs=3 .*namesrv=0x[0-9a-f]+[+][0-9]+p server=0x[0-9a-f]+[+][0-9]+p client=0x[0-9a-f]+[+][0-9]+p .*ok=1$' "$log" || true)"
    if [ "${n:-0}" -ne 1 ]; then
        echo "# dòng '# ns: load procs=3 … ok=1' xuất hiện ${n:-0} lần, cần đúng 1 (KT-458)"
        bad=1
    fi
    n="$(grep -cE '^# ns: rig procs=3 .*caps_ok=1 distinct=1 .*released=0 neg_leak=1 .*ok=1$' "$log" || true)"
    if [ "${n:-0}" -ne 1 ]; then
        echo "# dòng '# ns: rig procs=3 … caps_ok=1 distinct=1 … released=0 neg_leak=1 … ok=1' xuất hiện ${n:-0} lần, cần đúng 1"
        bad=1
    fi
    # **`KT-678`** — ca âm **rò frame**: đường giải phóng của ba nhánh lỗi phải trả **đủ 2** frame.
    # Đòi đúng một dòng `ok=1`, `released=1`, và `frames_before == frames_after` — hai số **thật**
    # đọc từ bitmap arena, không phải hằng. Lệch ⇒ nhánh lỗi quên trả frame ⇒ ĐỎ.
    n="$(grep -cE '^# ns: neg leak branches=3 frames_before=[0-9]+ frames_after=[0-9]+ frames_total=[0-9]+ released=1 ok=1$' "$log" || true)"
    if [ "${n:-0}" -ne 1 ]; then
        echo "# dòng '# ns: neg leak … released=1 ok=1' xuất hiện ${n:-0} lần, cần đúng 1 (KT-678)"
        bad=1
    fi
    line="$(grep -E '^# ns: neg leak ' "$log" || true)"
    leak_before="$(printf '%s\n' "$line" | sed -n 's/.* frames_before=\([0-9][0-9]*\) .*/\1/p')"
    leak_after="$(printf '%s\n' "$line" | sed -n 's/.* frames_after=\([0-9][0-9]*\) .*/\1/p')"
    if [ -z "$leak_before" ] || [ -z "$leak_after" ] || [ "$leak_before" != "$leak_after" ]; then
        echo "# KT-678: ca âm rò frame có frames_before='${leak_before:-none}' frames_after='${leak_after:-none}' (phải bằng nhau)"
        bad=1
    fi
    n="$(grep -cE '^# ns: ranges .*used=8 max=8 ok=1$' "$log" || true)"
    if [ "${n:-0}" -ne 1 ]; then
        echo "# dòng '# ns: ranges … used=8 max=8 ok=1' xuất hiện ${n:-0} lần, cần đúng 1 (không nới MAX_USER_RANGES)"
        bad=1
    fi
    for want in '# ns: register name=srv ep=48 ok=1 cap=ok' '# ns: lookup name=srv ep=48 ok=1 cap=ok'; do
        n="$(grep -Fxc "$want" "$log" || true)"
        if [ "${n:-0}" -ne 1 ]; then
            echo "# dòng '$want' xuất hiện ${n:-0} lần, cần đúng 1 (dịch vụ giữ/trả cap thật)"
            bad=1
        fi
    done
    n="$(grep -cE '^# ns: umode procs=3 ' "$log" || true)"
    if [ "${n:-0}" -ne 1 ]; then
        echo "# dòng '# ns: umode procs=3 …' xuất hiện ${n:-0} lần, cần đúng 1 (KT-458)"
        bad=1
    fi
    line="$(grep -E '^# ns: umode procs=3 ' "$log" || true)"
    for want in "register=1" "lookup=1" "cap_ns=1" "cap_cli=1" "grant_ns=1" "grant_cli=1" \
        "same_obj=1" "ipc_call=1" "ipc_mr=42" "client_exit=43" "server_exit=0" "neg_leak=1" "ok=1"; do
        case "$line" in
            *"$want"*) ;;
            *)
                echo "# dòng '# ns: umode' không có '$want'"
                bad=1
                ;;
        esac
    done
    n="$(grep -Fxc 'ok 39 - ns: register lookup cap + ipc' "$log" || true)"
    if [ "${n:-0}" -ne 1 ]; then
        echo "# dòng 'ok 39 - ns: register lookup cap + ipc' xuất hiện ${n:-0} lần, cần đúng 1"
        bad=1
    fi
    return "$bad"
}

# ---------------------------------------------------------------- kiểm dòng `# pci:` (KT-273)
# Ba dòng **bằng chứng PCI** — đây là phần "ECAM map đúng + BAR gán rồi đọc lại" của KT-273:
#
#   `# pci: ecam … class=0x060000 … empty=0xffff …`
#       host bridge **phải** là class `0x060000` (PCI class code "bridge/host") và một slot
#       **trống** phải trả `0xffff`. Hai điều kiện ấy **cùng đúng** chỉ khi ECAM trỏ đúng chỗ và
#       giải mã thật — ECAM trỏ sai thì một trong hai sai.
#   `# pci: virtio-blk found … vendor=0x1af4 … assigned=… readback=…`
#       BAR gán xong phải **đọc lại** đúng địa chỉ đã ghi (nếu không, thiết bị không nhận BAR).
#
# Đòi **đúng một** dòng mỗi loại: in lặp nghĩa là scan chạy hai lần (hoặc log bịa).
check_pci() {
    local log="$1" bad=0 n line assigned readback
    n="$(grep -cE '^# pci: ecam ' "$log" || true)"
    if [ "${n:-0}" -ne 1 ]; then
        echo "# dòng '# pci: ecam ' xuất hiện ${n:-0} lần, cần đúng 1"
        bad=1
    fi
    line="$(grep -E '^# pci: ecam ' "$log" || true)"
    case "$line" in
        *"class=0x060000"*) ;;
        *)
            echo "# dòng '# pci: ecam' không có 'class=0x060000' (host bridge class)"
            bad=1
            ;;
    esac
    case "$line" in
        *"empty=0xffff"*) ;;
        *)
            echo "# dòng '# pci: ecam' không có 'empty=0xffff' (slot trống phải trả 0xffff)"
            bad=1
            ;;
    esac
    # **KT-302**: phải quét **đủ 256 bus** (ECAM 256 MiB map bằng block 2 MiB). `buses=16` là
    # đúng hành vi cũ (KT-273) — runner phải ĐỎ, không được coi là "vẫn chạy".
    case "$line" in
        *"buses=256"*) ;;
        *)
            echo "# dòng '# pci: ecam' không có 'buses=256' (KT-302: phải quét đủ 256 bus)"
            bad=1
            ;;
    esac
    # **KT-302**: bằng chứng **đo được** rằng ECAM map bằng **block descriptor 2 MiB ở mức 2**
    # (128 block, một bảng mức 2) — không phải 128 bảng mức 3. Dòng `# pci: map` do `main.rs` in
    # từ kết quả `walk_steps` trên bảng trang thật, không phải lời khai.
    n="$(grep -cE '^# pci: map ' "$log" || true)"
    if [ "${n:-0}" -ne 1 ]; then
        echo "# dòng '# pci: map ' xuất hiện ${n:-0} lần, cần đúng 1"
        bad=1
    fi
    line="$(grep -E '^# pci: map ' "$log" || true)"
    case "$line" in
        *"ecam_blocks=128"*) ;;
        *)
            echo "# dòng '# pci: map' không có 'ecam_blocks=128' (256 MiB / 2 MiB)"
            bad=1
            ;;
    esac
    case "$line" in
        *"ecam_block_level=2"*) ;;
        *)
            echo "# dòng '# pci: map' không có 'ecam_block_level=2' (block 2 MiB ở mức 2)"
            bad=1
            ;;
    esac
    case "$line" in
        *"ecam_block_ok=1"*) ;;
        *)
            echo "# dòng '# pci: map' không có 'ecam_block_ok=1' (walk thấy block đúng PA)"
            bad=1
            ;;
    esac
    # **KT-305**: `translate`/`unmap` phải **hiểu** block descriptor — dòng `# pci: unmap` do
    # `ecam.rs` in từ phép đo trên bảng trang **thật**: `translate` trả PA + `level=2`, `unmap`
    # **chia nhỏ** block (trang kế cận còn map), map lại được. `blocks_split=0` (xoá cả block)
    # ⇒ ĐỎ — đó là đột biến (i) của KT-305.
    n="$(grep -cE '^# pci: unmap ' "$log" || true)"
    if [ "${n:-0}" -ne 1 ]; then
        echo "# dòng '# pci: unmap ' xuất hiện ${n:-0} lần, cần đúng 1"
        bad=1
    fi
    line="$(grep -E '^# pci: unmap ' "$log" || true)"
    for want in "level=2" "translate_ok=1" "split=1" "neighbor_ok=1" "unmapped_ok=1" "remap_ok=1" "blocks_split=1"; do
        case "$line" in
            *"$want"*) ;;
            *)
                echo "# dòng '# pci: unmap' không có '$want' (KT-305)"
                bad=1
                ;;
        esac
    done
    # ---- **`KT-420f`** (`D2-274` §2) — **năm cap hạ tầng PCI** (ô `35..39`) cấp cho cspace
    # U-mode của rig K5: `self_vspace`, `ram_untyped` (arena thật 16 KiB / cửa sổ PA căn 2 MiB),
    # `irq_ctrl`, `pci_ecam` (Frame 2 MiB `0x40_1000_0000`), `pci_mmio` (Untyped Device = cửa sổ
    # MMIO 32-bit `0x1000_0000`). Số `ecam_pa`/`mmio_pa`/`vs_pa` là **đọc lại** từ `Machine`.
    n="$(grep -cE '^# pci: caps ' "$log" || true)"
    if [ "${n:-0}" -ne 1 ]; then
        echo "# dòng '# pci: caps ' xuất hiện ${n:-0} lần, cần đúng 1 (KT-420f)"
        bad=1
    fi
    grep -qE '^# pci: caps self_vspace=35 ram_untyped=36 irq_ctrl=37 ecam=38 mmio=39 vs_pa=0x[0-9a-f]+ ecam_pa=0x4010000000 ecam_bits=21 ram_pa=0xc2000000 ram_bytes=16384 mmio_pa=0x10000000 dev_bytes=4096 caps_ok=5 ok=1$' "$log" || {
        echo "# thiếu/bẩn '# pci: caps … ecam_pa=0x4010000000 ecam_bits=21 … caps_ok=5 ok=1' (KT-420f)"
        bad=1
    }
    # ---- **`KT-420f`** — e2e **MAIR-device**: descriptor lá của cửa sổ ECAM phải dùng `AttrIndx`
    # của `MemAttr::Device` (0), `MAIR_EL1` thật phải có byte `Device-nGnRnE` (0x00) ở slot đó, và
    # **đọc + ghi lại** `Command` của host bridge qua VA đã map phải chạy (`cmd_before=cmd_after`).
    # Đây là bằng chứng MMIO **thật** đi qua `MAIR` — không phải lời khai hằng số.
    n="$(grep -cE '^# pci: mair ' "$log" || true)"
    if [ "${n:-0}" -ne 1 ]; then
        echo "# dòng '# pci: mair ' xuất hiện ${n:-0} lần, cần đúng 1 (KT-420f)"
        bad=1
    fi
    grep -qE '^# pci: mair leaf_attr=0 mair_idx=0 mair_byte=0x00 mair_el1=0x[0-9a-f]+ pa=0x4010000004 vendor=0x[0-9a-f]{4} cmd_before=0x[0-9a-f]{2} cmd_after=0x[0-9a-f]{2} ok=1$' "$log" || {
        echo "# thiếu/bẩn '# pci: mair … leaf_attr=0 mair_byte=0x00 … ok=1' (MAIR-device, KT-420f)"
        bad=1
    }
    return "$bad"
}


# ---------------------------------------------------------------- kiểm dòng `# net:` (KT-275)
# Bốn dòng **bằng chứng mạng** — đây là phần "virtio-net + DHCP + ARP + ICMP thật" của KT-275:
#
#   `# net: device … vendor=0x1af4 … mac=<6 octet> … assigned=… readback=…`
#       MAC **đọc từ `virtio_net_config`** (không hardcode) và BAR gán xong phải **đọc lại**
#       đúng địa chỉ đã ghi.
#   `# net: dhcp ip=10.0.2.15 gw=10.0.2.2 mask=255.255.255.0 server=10.0.2.2`
#       DHCP **thật** của slirp — cùng khuôn `net.sh` riscv64 (KT-246), nên hai arch không lệch
#       nhau về định nghĩa "lấy được địa chỉ".
#   `# net: arp gw=<mac>` — ARP reply **thật**; MAC toàn 0/broadcast là giá trị vô nghĩa.
#   `# net: ping 10.0.2.2 ok n=3 rtt=<ms>` — ICMP echo **thật** qua gateway.
#
# Đòi **đúng một** dòng mỗi loại: in lặp nghĩa là bước mạng chạy hai lần (hoặc log bịa).
check_net() {
    local log="$1" bad=0 n line assigned readback
    n="$(grep -cE '^# net: device ' "$log" || true)"
    if [ "${n:-0}" -ne 1 ]; then
        echo "# dòng '# net: device ' xuất hiện ${n:-0} lần, cần đúng 1"
        bad=1
    fi
    line="$(grep -E '^# net: device ' "$log" || true)"
    case "$line" in
        *"vendor=0x1af4"*) ;;
        *)
            echo "# dòng '# net: device' không có 'vendor=0x1af4' (vendor của virtio)"
            bad=1
            ;;
    esac
    # MAC phải là **6 octet hex** — MAC rỗng/toàn 0 là dấu hiệu đọc sai `virtio_net_config`.
    printf '%s\n' "$line" | grep -Eq 'mac=([0-9a-f]{2}:){5}[0-9a-f]{2}( |$)' || {
        echo "# dòng '# net: device' không có 'mac=<6 octet>'"
        bad=1
    }
    printf '%s\n' "$line" | grep -Eq 'mac=(00:){5}00( |$)' && {
        echo "# MAC toàn 0 — không phải MAC đọc từ thiết bị"
        bad=1
    }
    assigned="$(printf '%s\n' "$line" | sed -n 's/.* assigned=\(0x[0-9a-f]*\).*/\1/p')"
    readback="$(printf '%s\n' "$line" | sed -n 's/.* readback=\(0x[0-9a-f]*\).*/\1/p')"
    if [ -z "$assigned" ] || [ "$assigned" != "$readback" ]; then
        echo "# BAR mạng đọc lại (${readback:-none}) khác địa chỉ đã gán (${assigned:-none})"
        bad=1
    fi
    n="$(grep -cE '^# net: dhcp ip=10\.0\.2\.15 gw=10\.0\.2\.2 mask=255\.255\.255\.0 server=10\.0\.2\.2$' "$log" || true)"
    if [ "${n:-0}" -ne 1 ]; then
        echo "# dòng '# net: dhcp ip=10.0.2.15 gw=10.0.2.2 mask=255.255.255.0 server=10.0.2.2' xuất hiện ${n:-0} lần, cần đúng 1"
        bad=1
    fi
    n="$(grep -cE '^# net: arp gw=[0-9a-f]{2}(:[0-9a-f]{2}){5}$' "$log" || true)"
    if [ "${n:-0}" -ne 1 ]; then
        echo "# dòng '# net: arp gw=<mac>' xuất hiện ${n:-0} lần, cần đúng 1"
        bad=1
    fi
    # MAC toàn 0 / broadcast là giá trị **vô nghĩa** cho một host — driver từ chối, nên log có nó
    # nghĩa là phép kiểm của driver bị bỏ (cùng bất biến `arp_parse_reply`).
    grep -E '^# net: arp gw=' "$log" | grep -Eq 'gw=(00:){5}00$' && {
        echo "# ARP trả MAC toàn 0 — không phải reply hợp lệ"
        bad=1
    }
    grep -E '^# net: arp gw=' "$log" | grep -Eq 'gw=(ff:){5}ff$' && {
        echo "# ARP trả MAC broadcast — không phải reply hợp lệ"
        bad=1
    }
    n="$(grep -cE '^# net: ping 10\.0\.2\.2 ok n=3 rtt=[0-9]+$' "$log" || true)"
    if [ "${n:-0}" -ne 1 ]; then
        echo "# dòng '# net: ping 10.0.2.2 ok n=3 rtt=<ms>' xuất hiện ${n:-0} lần, cần đúng 1"
        bad=1
    fi
    # **KT-289** — TCP client + DNS. Ba dòng bằng chứng, mỗi dòng **đúng một** lần:
    #   `# net: tcp connect 10.0.2.2:45678 ok rtt=<ms> state=established` — bắt tay ba bước thật;
    #   `# net: tcp recv=13 first=vifast-tcp-ok` — nhận **đúng** chuỗi server gửi;
    #   `# net tcp data: recv=13 sent=15 send=ok close=ok …` — gửi lại + đóng FIN;
    #   `# net: dns example.com a=<ip> ttl=<n>` — DNS **thật** của slirp.
    # Dòng `# net: no tcp`/`# net: no dns` là dấu hiệu **thất bại** — có nó là ĐỎ.
    n="$(grep -cE "$TCP_CONNECT_LINE" "$log" || true)"
    if [ "${n:-0}" -ne 1 ]; then
        echo "# dòng '# net: tcp connect 10.0.2.2:$TCP_PORT ok rtt=<ms> state=established' xuất hiện ${n:-0} lần, cần đúng 1"
        bad=1
    fi
    n="$(grep -cE "$TCP_RECV_LINE" "$log" || true)"
    if [ "${n:-0}" -ne 1 ]; then
        echo "# dòng '# net: tcp recv=$TCP_TOKEN_LEN first=$TCP_TOKEN' xuất hiện ${n:-0} lần, cần đúng 1"
        bad=1
    fi
    n="$(grep -cE "$TCP_DATA_LINE" "$log" || true)"
    if [ "${n:-0}" -ne 1 ]; then
        echo "# dòng '# net tcp data:' (recv=$TCP_TOKEN_LEN sent=$TCP_SEND_LEN send=ok close=ok) xuất hiện ${n:-0} lần, cần đúng 1"
        bad=1
    fi
    n="$(grep -cE "$DNS_LINE" "$log" || true)"
    if [ "${n:-0}" -ne 1 ]; then
        echo "# dòng '# net: dns example.com a=<ip> ttl=<n>' xuất hiện ${n:-0} lần, cần đúng 1"
        bad=1
    fi
    # **KT-294** — dòng `# net dns:` phải có `attempts=1|2`: chứng minh ảnh **có** chính sách thử
    # lại và **không** retransmit vô hạn (`attempts=3` ⇒ ĐỎ). `attempts=2` = lần đầu timeout.
    n="$(grep -cE "$DNS_REPLY_LINE" "$log" || true)"
    if [ "${n:-0}" -ne 1 ]; then
        echo "# dòng '# net dns: … attempts=(1|2) const:timeout_ms=3000' xuất hiện ${n:-0} lần, cần đúng 1"
        bad=1
    fi
    for want in '# net: no tcp' '# net: no dns'; do
        n="$(grep -Fc "$want" "$log" || true)"
        if [ "${n:-0}" -ne 0 ]; then
            echo "# log có '$want' (bước TCP/DNS thất bại)"
            bad=1
        fi
    done
    [ "$bad" -eq 0 ]
}


# **KT-407** — `send_keys` cũ đã bỏ: nó chờ `# input: ready` bằng `grep` rồi **mới** khởi động
# `python3` nối monitor ⇒ dưới tải, `connect` rơi vào cửa sổ 5 s của ảnh và hết hạn (KT-348b).
# Nay `boot_full` dùng `run_common_sendkey_start` (`lib/monitor-sendkey.py`): nối HMP **trước**,
# poll log bằng `read(2)`, gửi trên kết nối đã mở sẵn; lỗi ⇒ `rc=126` có tên (T-INFRA).

# ---------------------------------------------------------------- TCP server trên host (KT-289)
# Vì sao `python3` chứ không `socat`/`nc`: hai công cụ đó **có thể không có** trên máy đo; python3
# là thứ runner đã đòi cho monitor/`gpu_ppm.py`. Server ghi log từng mốc
# (`listen`/`accept`/`sent`/`recv`) để runner có bằng chứng **hai chiều** khách ↔ host, không chỉ
# tin log của khách. Cùng khuôn `net.sh` riscv64 (KT-268) — **không** có bản thứ hai lệch hành vi.
TCP_SERVER_PID=""

write_tcp_server() {
    cat >"$LOGDIR/kt289-tcp-server.py" <<'PY'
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
srv.settimeout(60.0)
try:
    conn, addr = srv.accept()
except socket.timeout:
    note("accept_timeout")
    sys.exit(3)
note("accept peer=%s:%d" % addr)
conn.sendall(token)
note("sent=%d" % len(token))
conn.settimeout(5.0)
total = 0
try:
    while True:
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

# `start_tcp_server <log>`: dựng server, chờ dòng `listen` (tối đa 5 s). 0 = sẵn sàng.
start_tcp_server() {
    local srv_log="$1" i
    command -v python3 >/dev/null 2>&1 || {
        echo "run-aarch64.sh: không có python3 để dựng TCP server" >&2
        return 1
    }
    write_tcp_server
    # **D2-248 (chạy đêm 4 slot)** — cổng `45678` là hằng số **cả hai phía** (khách trong kernel
    # gọi `10.0.2.2:45678`, không đổi được từ host) ⇒ **không** đổi số cổng. Thay vào đó: nếu cổng
    # đang bận (agent khác đang chạy runner), **chờ tối đa 180 s** cho tới khi bind được, thay vì
    # đỏ oan. Chỉ chờ **trước khi** boot; không nới bất kỳ ngưỡng bằng chứng nào.
    local waited=0
    while [ "$waited" -lt 1800 ]; do
        if ! python3 - "$TCP_PORT" <<'PROBE' >/dev/null 2>&1
import socket, sys
s = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
s.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
s.bind(("127.0.0.1", int(sys.argv[1])))
s.close()
PROBE
        then
            [ "$waited" -eq 0 ] && echo "# chờ cổng $TCP_PORT trống (agent khác đang chạy runner)…"
            sleep 0.1
            waited=$((waited + 1))
            continue
        fi
        break
    done
    [ "$waited" -ge 1800 ] && {
        echo "run-aarch64.sh: cổng $TCP_PORT vẫn bận sau 180 s — T-INFRA, không phải lỗi kernel" >&2
        return 1
    }
    rm -f "$srv_log"
    python3 "$LOGDIR/kt289-tcp-server.py" "$TCP_PORT" "$TCP_TOKEN" "$srv_log" &
    TCP_SERVER_PID=$!
    for i in $(seq 1 50); do
        if grep -q '^listen ' "$srv_log" 2>/dev/null; then
            return 0
        fi
        if grep -q '^bind_err=' "$srv_log" 2>/dev/null; then
            echo "run-aarch64.sh: TCP server không bind được 127.0.0.1:$TCP_PORT — port đang bận?" >&2
            cat "$srv_log" >&2
            return 1
        fi
        sleep 0.1
    done
    echo "run-aarch64.sh: TCP server không lắng nghe sau 5 s" >&2
    return 1
}

# `wait_tcp_server <log>`: chờ server xong (tối đa 20 s) và đòi đủ ba mốc bằng chứng.
wait_tcp_server() {
    local srv_log="$1" i
    for i in $(seq 1 200); do
        if grep -qE '^(recv=|accept_timeout|bind_err)' "$srv_log" 2>/dev/null; then
            break
        fi
        sleep 0.1
    done
    if [ -n "$TCP_SERVER_PID" ]; then
        if kill -0 "$TCP_SERVER_PID" 2>/dev/null; then
            kill "$TCP_SERVER_PID" 2>/dev/null || true
            echo "run-aarch64.sh: server TCP vẫn chạy sau 20 s — đã kill" >&2
            TCP_SERVER_PID=""
            return 1
        fi
        wait "$TCP_SERVER_PID" 2>/dev/null || true
        TCP_SERVER_PID=""
    fi
    grep -q '^accept ' "$srv_log" || {
        echo "run-aarch64.sh: server TCP không nhận kết nối từ khách" >&2
        return 1
    }
    grep -qx "sent=$TCP_TOKEN_LEN" "$srv_log" || {
        echo "run-aarch64.sh: server TCP không gửi đủ $TCP_TOKEN_LEN byte" >&2
        return 1
    }
    grep -qx "recv=$TCP_SEND_LEN" "$srv_log" || {
        echo "run-aarch64.sh: server TCP không nhận đúng $TCP_SEND_LEN byte từ khách" >&2
        return 1
    }
    return 0
}

stop_tcp_server() {
    if [ -n "$TCP_SERVER_PID" ]; then
        kill "$TCP_SERVER_PID" 2>/dev/null || true
        wait "$TCP_SERVER_PID" 2>/dev/null || true
        TCP_SERVER_PID=""
    fi
}

# `boot_full <log> <ppm>`: khởi động QEMU **có màn hình + bàn phím + monitor**, chờ marker của
# **khách** (`# gpu: console done lines=3`), chụp PPM, chờ `# input: ready` rồi bơm `sendkey a`,
# rồi chờ QEMU tự thoát trong ngân sách.
#
# Vì sao không dùng `qg_boot`: `qg_boot` chờ QEMU thoát **rồi** mới trả về, mà ảnh `halt` ngay sau
# marker ⇒ monitor socket biến mất trước khi runner kịp nối (đo được bên riscv64). Ảnh giữ khung
# hình `gpu::GPU_HOLD_MS` = 500 ms để runner kịp; runner **không** `sleep` mù — mốc là marker của
# khách, không phải đồng hồ của host.
#
# **KT-283**: cùng một phiên monitor phục vụ **hai** việc (screendump của GPU + `sendkey` của bàn
# phím) — không mở socket thứ hai, và **mọi** boot (kể cả boot 2..N) đi qua đây để "ảnh nào" không
# lệch giữa boot 1 và boot N.
#
# Trả 0 = QEMU tự thoát; 124 = quá hạn (đã kill cả group); 125 = không khởi động được;
# 126 = **harness không gửi được phím** (T-INFRA, `RUN_COMMON_KEYS_ERR` có lý do — KT-348b).
boot_full() {
    local out="$1" _ppm="$2" _idx="${3:-1}"
    qg_boot "$out" "$TIMEOUT_DS" "$QEMU" -M virt,gic-version=3 -cpu cortex-a72 -m 128M \
        -nographic -smp "$EXPECT_SMP" -kernel "$IMAGE" -no-reboot -nic none \
        -netdev user,id=n0 -device virtio-net-pci,netdev=n0 \
        -dtb "$DTB"
}



# ---------------------------------------------------------------- kiểm dòng `# wx:` (KT-277)
# `# wx: text=RX data=RW ok=1 text_bytes=… data_bytes=… guard_pages=… guard_bytes=… … fault_ec=0x25
#        fault_access=Write fault_va=… text_unchanged=1 data_rw=1 …`
#
# Đây là phần "**W^X thật**" của KT-277:
#   - `text=RX`/`data=RW`/`ok=1` — quyền **đọc lại từ bảng trang** (không phải hằng viết tay);
#   - `fault_ec=0x25` + `fault_access=Write` — một lần **ghi** vào `.text` từ EL1 đã sinh data
#     abort quyền; ảnh map `.text` RW sẽ **không** fault ⇒ `ok=0` ⇒ ĐỎ;
#   - `text_unchanged=1` — 8 byte của `.text` **không đổi** sau lần ghi bị từ chối;
#   - `data_rw=1` — ghi vào `.data` thì **thành công** (không phải "RX cả ảnh").
#
# **Guard không map** được kiểm bằng **số trang**: `# mmu: map kernel=… pages=N` phải bằng
# `(text_bytes + data_bytes - guard_bytes) / 4096`. Nếu 8 trang guard bị map, `N` lớn hơn đúng 8
# ⇒ ĐỎ. Đây là phép kiểm QEMU-quan-sát-được cho bất biến "guard **không** map".
check_wx() {
    local log="$1" bad=0 n line want text_bytes data_bytes guard_bytes mmu_line mmu_pages want_pages
    n="$(grep -cE '^# wx: ' "$log" || true)"
    if [ "${n:-0}" -ne 1 ]; then
        echo "# dòng '# wx: ' xuất hiện ${n:-0} lần, cần đúng 1"
        bad=1
    fi
    line="$(grep -E '^# wx: ' "$log" || true)"
    for want in "text=RX" "data=RW" "ok=1" "fault_access=Write" "text_unchanged=1" "data_rw=1"; do
        case "$line" in
            *"$want"*) ;;
            *)
                echo "# dòng '# wx:' không có '$want'"
                bad=1
                ;;
        esac
    done
    # Một lần **ghi** vào `.text` phải là data abort **cùng EL** (`EC=0x25`). Nhận `0x21`
    # (instruction abort) làm phương án dự phòng nhưng vẫn đòi **có** fault — không có fault
    # nghĩa là `.text` ghi được.
    case "$line" in
        *"fault_ec=0x25"* | *"fault_ec=0x21"*) ;;
        *)
            echo "# dòng '# wx:' không có 'fault_ec=0x25'/'0x21' (ghi vào .text KHÔNG fault)"
            bad=1
            ;;
    esac
    text_bytes="$(printf '%s\n' "$line" | sed -n 's/.* text_bytes=\([0-9][0-9]*\).*/\1/p')"
    data_bytes="$(printf '%s\n' "$line" | sed -n 's/.* data_bytes=\([0-9][0-9]*\).*/\1/p')"
    guard_bytes="$(printf '%s\n' "$line" | sed -n 's/.* guard_bytes=\([0-9][0-9]*\).*/\1/p')"
    if [ -z "$text_bytes" ] || [ "$text_bytes" -le 0 ]; then
        echo "# dòng '# wx:' thiếu 'text_bytes=' dương (vùng RX rỗng)"
        bad=1
    fi
    if [ -z "$data_bytes" ] || [ "$data_bytes" -le 0 ]; then
        echo "# dòng '# wx:' thiếu 'data_bytes=' dương (vùng RW rỗng)"
        bad=1
    fi
    if [ -z "$guard_bytes" ] || [ "$guard_bytes" -le 0 ]; then
        echo "# dòng '# wx:' thiếu 'guard_bytes=' dương (không có trang guard nào bị loại)"
        bad=1
    fi
    # **Guard không map**: số trang map vùng ảnh phải bằng (text + data - guard) / 4096.
    mmu_line="$(grep -E '^# mmu: map kernel=' "$log" || true)"
    mmu_pages="$(printf '%s\n' "$mmu_line" | sed -n 's/.* pages=\([0-9][0-9]*\).*/\1/p')"
    if [ -n "$text_bytes" ] && [ -n "$data_bytes" ] && [ -n "$guard_bytes" ]; then
        want_pages=$(((text_bytes + data_bytes - guard_bytes) / 4096))
        if [ -z "$mmu_pages" ]; then
            echo "# thiếu dòng '# mmu: map kernel=… pages=…' để đối chiếu số trang"
            bad=1
        elif [ "$mmu_pages" -ne "$want_pages" ]; then
            echo "# số trang map vùng ảnh ($mmu_pages) khác (text+data-guard)/4096 = $want_pages — guard có thể đã bị map"
            bad=1
        fi
    fi
    return "$bad"
}



# ---------------------------------------------------------------- kiểm TAP của một log
# ---------------------------------------------------------------- kiểm dòng `# core:` (KT-338b)
# Bốn nhóm bằng chứng **máy kiểm** của pha core (ngoài 6 TAP 20..25 của KT-338b):
#
#   `# core: addr=0x… size=<n> pin=196608 in_image=1 harts=<1..4> objects=<n> caps=<n> healthy=1`
#       `size` (từ `size_of::<Machine>()`) phải ≤ pin D2-84 **và** `in_image=1` — static trong
#       ảnh, không phải RAM ngoài. `size` đọc từ chính kernel, không phải hằng của runner.
#   `# core configure: priority_old=4 priority_now=9 err0=0 err_ro=3 err_vspace=14 err_entry=0`
#       ca (a): đổi ưu tiên từ 4 → 9; ca (c): quyền trả **3**, `vspace?` trả **14** (`Busy`).
#   `# core ipc: send_err=0 len=8 mr0=0x338b0000 mr3=0x338b0003 mr4=0x338b0004 mr7=0x338b0007
#       server=Ready`
#       ca (b): message 8 MR, MR4..MR7 chỉ có trong **IPC buffer** — mã hoá của chương trình EL0.
#   `# core suspend: switched=1 state=Inactive resume_entry=0x… resume_ok=1 exit=0 deferred=1`
#       ca (d): `Suspend(Defer)` treo ở **điểm an toàn**, `Resume` giao đúng điểm vào, EL0 thoát 0.
#   `# core lock: … irq_before=1 irq_inside=0 irq_after=1 acquired=<n> overlap=0 in_cs=0 ok=1`
#       TAP 25: `DAIF.I` tắt trong vùng găng và **khôi phục** sau khi nhả.
check_core() {
    local log="$1" bad=0 n line size pin
    line="$(grep -E '^# core: addr=0x[0-9a-f]+ size=[0-9]+ pin=[0-9]+ in_image=1 harts=[0-9]+ objects=[0-9]+ caps=[0-9]+ healthy=1$' "$log" || true)"
    if [ -z "$line" ]; then
        echo "# thiếu/bẩn dòng '# core: … healthy=1' (KT-338b)"
        bad=1
    else
        size="$(printf '%s\n' "$line" | sed -n 's/.* size=\([0-9]*\) pin=.*/\1/p')"
        pin="$(printf '%s\n' "$line" | sed -n 's/.* pin=\([0-9]*\) in_image=.*/\1/p')"
        if [ "${size:-0}" -le 0 ] || [ "${size:-0}" -gt "${pin:-0}" ] || [ "${pin:-0}" -ne 196608 ]; then
            echo "# size_of::<Machine>() = ${size:-0} không hợp lệ với pin ${pin:-0} (D2-84)"
            bad=1
        fi
    fi
    n="$(grep -cE '^# core: ' "$log" || true)"
    [ "${n:-0}" -eq 1 ] || {
        echo "# dòng '# core:' xuất hiện ${n:-0} lần, cần đúng 1"
        bad=1
    }
    grep -qE '^# core configure: priority_old=4 priority_now=9 err0=0 err_ro=3 err_vspace=14 err_entry=0 configure=[1-9][0-9]*$' "$log" || {
        echo "# thiếu/bẩn dòng '# core configure:' (ca (a) 4->9 + ca (c) 3/14)"
        bad=1
    }
    grep -qE '^# core ipc: send_err=0 len=8 mr0=0x338b0000 mr3=0x338b0003 mr4=0x338b0004 mr7=0x338b0007 server=Ready$' "$log" || {
        echo "# thiếu/bẩn dòng '# core ipc:' (ca (b): 8 MR, MR4..MR7 từ IPC buffer)"
        bad=1
    }
    grep -qE '^# core suspend: switched=1 state=Inactive resume_entry=0x[0-9a-f]+ resume_ok=1 exit=0 deferred=1 resume_stat=1$' "$log" || {
        echo "# thiếu/bẩn dòng '# core suspend:' (ca (d): Defer + Resume)"
        bad=1
    }
    n="$(grep -cE '^# core switch: nr=0 state=0x0 ' "$log" || true)"
    [ "${n:-0}" -eq 1 ] || {
        echo "# dòng '# core switch:' (điểm an toàn) xuất hiện ${n:-0} lần, cần đúng 1"
        bad=1
    }
    grep -qE '^# core lock: irq_before=1 irq_inside=0 irq_after=1 acquired=[1-9][0-9]* overlap=0 in_cs=0 ok=1$' "$log" || {
        echo "# thiếu/bẩn dòng '# core lock:' (TAP 25: DAIF.I tắt trong vùng găng, khôi phục sau)"
        bad=1
    }
    return "$bad"
}

# ---------------------------------------------------------------- kiểm dòng `# k5` (KT-339)
# Bốn nhóm bằng chứng **máy kiểm** của K3.5 trên aarch64 (ngoài 3 TAP 26..28 của KT-339):
#
#   `# k5 load: procsrv=0x71000000+4p entry=0x… shell=0x71200000+3p … echo=0x71400000+3p …`
#       ba ELF **cùng nguồn** Rust được nạp vào VSpace thật; VA liên kết đúng ba mốc (2 MiB apart).
#   `# k5 proc: up=1 wait_pid=42 wait_code=65535 kill_pid=43 kill_code=0 reply_wait=1 reply_kill=1
#       yields=<n> timeout=0 takeover=1 … state=Inactive`
#       TAP 26: procsrv phục vụ **hai** yêu cầu; mã trả lời `wait` là `0xFFFF` (chưa ai exit) do
#       **kernel** đọc từ message, không phải chuỗi chương trình in.
#   `# k5 shell: exit=0 state=Inactive transcript=0xf puts=<n> events_help=<n> events_echo=<n>`
#       TAP 27: shell in prompt + `help`/`echo` (qua ring KT-69 kernel bơm) rồi `Exit(0)`;
#       `transcript` = bốn mốc `shell>`, `# shell: help cmds=`, `# shell: echo `, `# shell: exit
#       code=` do **kernel** băm từ đúng các lần `DebugPutStr` (không tin lời U-mode).
#   `# k5 echo: exit=0 state=Inactive len=8 reg0=0xe0a0 reg3=0xe0a3 buf0=0x… prefill0=0xe100 …`
#       TAP 28: echo đọc MR4..MR7 từ IPC buffer, ghi lại theo mask, gửi message 8 MR; kernel đọc
#       lại **từ buffer của TCB nhận** + đọc thẳng trang — độ dài + nội dung phải khớp.
check_k5() {
    local log="$1" bad=0
    grep -qE '^# k5 load: procsrv=0x71000000\+[0-9]+p entry=0x[0-9a-f]+ base=0x71000000 segs=[0-9]+ shell=0x71200000\+[0-9]+p entry=0x[0-9a-f]+ segs=[0-9]+ echo=0x71400000\+[0-9]+p entry=0x[0-9a-f]+ segs=[0-9]+ stack=0x[0-9a-f]+\+[0-9]+ ring_pa=0x[0-9a-f]+ ring_va=0x43000000 script=27B$' "$log" || {
        echo "# thiếu/bẩn dòng '# k5 load:' (ba ELF cùng nguồn nạp vào VSpace)"
        bad=1
    }
    grep -qE '^# k5 proc: up=1 wait_pid=66 wait_code=65535 kill_pid=67 kill_code=0 reply_wait=1 reply_kill=1 yields=[1-9][0-9]* timeout=0 takeover=1 root=[0-9]+ state=Inactive$' "$log" || {
        echo "# thiếu/bẩn dòng '# k5 proc:' (TAP 26: 2 yêu cầu, 2 trả lời)"
        bad=1
    }
    grep -qE '^# k5 shell: exit=0 state=Inactive transcript=0xf puts=[1-9][0-9]* events_help=[0-9]+ events_echo=[0-9]+$' "$log" || {
        echo "# thiếu/bẩn dòng '# k5 shell:' (TAP 27: prompt + help/echo + exit 0, transcript=0xf)"
        bad=1
    }
    grep -qE '^# k5 echo: exit=0 state=Inactive len=8 reg0=0xe0a0 reg3=0xe0a3 buf0=0xff0000e1ff buf3=0xff0000e1fc got0=0xff0000e1ff got3=0xff0000e1fc prefill0=0xe100 mask=0xff000000ff$' "$log" || {
        echo "# thiếu/bẩn dòng '# k5 echo:' (TAP 28: IPC buffer 8 MR, độ dài + nội dung)"
        bad=1
    }
    grep -qx '# k5 core: invariants=1' "$log" || {
        echo "# thiếu dòng '# k5 core: invariants=1'"
        bad=1
    }
    return "$bad"
}

# `check_log <log> <marker> <tests>`: 0 ⇔ log đạt TAP + marker + dòng `# smp:` + `# tlbi:` +
# `# umode:` + `# umode: exec` (KT-432a) + `# pci:` + `# blk:` + `# net:` + `# core:` + hash ảnh.
# In lý do đỏ ra stdout.
check_log() {
    local log="$1" marker="$2" tests="$3" bad=0
    local okn notn mn i bln

    [ -f "$log" ] || {
        echo "# không có log $log"
        return 1
    }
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
    # Marker **nguyên văn**, đúng **một** lần (0 lần = ảnh không báo boot; 2 lần = in lặp).
    mn="$(grep -Fxc "$marker" "$log" || true)"
    if [ "${mn:-0}" -ne 1 ]; then
        echo "# marker '$marker' xuất hiện ${mn:-0} lần, cần đúng 1"
        bad=1
    fi
    if grep -q '^PANIC' "$log"; then
        echo "# log có dòng PANIC"
        bad=1
    fi
    check_smp "$log" || bad=1
    check_tlbi "$log" || bad=1
    check_umode "$log" || bad=1
    check_elfprobe "$log" || bad=1
    check_ramdisk "$log" || bad=1
    check_sched2b "$log" || bad=1
    check_ipc2c "$log" || bad=1
    check_ns3 "$log" || bad=1
    check_pci "$log" || bad=1
    check_wx "$log" || bad=1
    check_core "$log" || bad=1
    check_irq "$log" || bad=1
    check_k5 "$log" || bad=1
    check_digest "$log" || bad=1
    return "$bad"
}

# ---------------------------------------------------------------- dòng `# irq:` (KT-419c)
# **KHÔNG phải TAP** — bằng chứng **phần cứng** của cầu nối IRQ aarch64 (`KT-419c`): một SPI
# (INTID của PL011) được bật/mask/bật lại trên **GICD thật** và đọc lại `GICD_ISENABLER`, pending
# được `note_claimed` rồi `drain` qua cầu nối (`drains >= 1`), và `GetMsi` **fail-closed**
# (`msi_supported=0` — GICv3 không ITS). Số TAP **không đổi** (KEEP `TAP_TESTS`/`expected.txt` —
# `KT-419e` sở hữu nhóm tệp kia).
check_irq() {
    local log="$1" line
    [ -f "$log" ] || {
        echo "# không có log $log"
        return 1
    }
    line="$(grep -E '^# irq: arch=aarch64 ' "$log" || true)"
    if [ -z "$line" ]; then
        echo "# thiếu dòng '# irq: arch=aarch64 …' (KT-419c: bằng chứng GIC SPI thật)"
        return 1
    fi
    if [ "$(printf '%s\n' "$line" | grep -c '')" -ne 1 ]; then
        echo "# dòng '# irq: arch=aarch64' xuất hiện nhiều lần, cần đúng 1"
        return 1
    fi
    # `ctlr` phải có ARE_NS (bit 4) + EnableGrp1NS (bit 1); `spi=33`; các cờ 1; `drains>=1`;
    # `msi_supported=0`. Số đọc từ log, không hard-code `GICD_CTLR` đầy đủ.
    printf '%s\n' "$line" | grep -qE '^# irq: arch=aarch64 gicd_ctlr=0x[0-9a-f]+ gicr_waker=0x[0-9a-f]+ spi=33 enabled=1 masked=1 unmasked=1 claimed=1 drains=[1-9][0-9]* msi_supported=0 ok=1$' || {
        echo "# dòng '# irq: arch=aarch64' không đạt: $line"
        return 1
    }
    local ctlr
    ctlr="$(printf '%s\n' "$line" | sed -n 's/.*gicd_ctlr=0x\([0-9a-f]*\) .*/\1/p')"
    # bit 1 (EnableGrp1NS) = 0x2; bit 4 (ARE_NS) = 0x10 ⇒ $((ctlr & 0x12)) == 0x12.
    if [ $((0x${ctlr:-0} & 0x12)) -ne $((0x12)) ]; then
        echo "# GICD_CTLR=0x${ctlr:-0} thiếu ARE_NS|EnableGrp1NS (0x12)"
        return 1
    fi
    return 0
}

# ---------------------------------------------------------------- `# bootinfo:` (KT-402b)
# **KT-402b** (D2-260 mục 5) — boot ktest phải in **đúng một** dòng
# `# bootinfo: v=1 arch=aarch64 source=dtb n_harts=<EXPECT_SMP> boot_hart=0`, tức
# `plat-aarch64::bootinfo::detect` đã parse **DTB thật** runner truyền bằng `-dtb` — không phải
# nhánh `absent src=dtb` của đường ELF trần (QEMU không cài DTB). Kèm hai dòng chứng minh các
# trường đến **từ bảng** chứ không phải hằng số: bản đồ RAM và GIC/UART/ECAM.
check_bootinfo_dtb() {
    local log="$1" want n
    [ -f "$log" ] || {
        echo "# không có log $log"
        return 1
    }
    want="# bootinfo: v=1 arch=aarch64 source=dtb n_harts=$EXPECT_SMP boot_hart=0"
    n="$(grep -cxF -- "$want" "$log" || true)"
    if [ "${n:-0}" -ne 1 ]; then
        echo "# dòng '$want' xuất hiện ${n:-0} lần, cần đúng 1"
        grep -E '^# bootinfo:' "$log" | head -3
        return 1
    fi
    grep -qE '^# bootinfo: ram n=[1-9][0-9]* bytes=0x[0-9a-f]+$' "$log" || {
        echo "# thiếu '# bootinfo: ram n=… bytes=…' (bản đồ RAM từ DTB)"
        return 1
    }
    grep -qE '^# bootinfo: plic=none gic=0x[0-9a-f]+ gic_cpu=0x[0-9a-f]+ apic=none uart=pl011@0x[0-9a-f]+ ecam=0x[0-9a-f]+$' \
        "$log" || {
        echo "# thiếu dòng GIC/UART/ECAM lấy từ DTB"
        return 1
    }
    return 0
}

# ---------------------------------------------------------------- ca âm (bắt buộc)
# Chạy **cùng** `check_log` trên log tốt với kỳ vọng **sai** ⇒ phải ĐỎ. Nếu một ca âm lại XANH thì
# bộ kiểm là "dấu cao su" và runner đang PASS giả.
selftest_negative() {
    local good="$1" start="${2:-1}" fails=0 n="$2" cases=0
    local tmp="$LOGDIR/selftest"
    n=$((start - 1))
    mkdir -p "$tmp" 2>/dev/null || true

    # (a) marker sai
    n=$((n + 1))
    cases=$((cases + 1))
    if check_log "$good" "# viFastOs aarch64: boot BAD" "$EXPECT_TESTS" >"$tmp/a.log" 2>&1; then
        echo "not ok $n - ca âm (a): marker sai mà kiểm vẫn XANH"
        fails=$((fails + 1))
    else
        echo "ok $n - ca âm (a): marker sai ⇒ ĐỎ ($(head -1 "$tmp/a.log"))"
    fi

    # (b) thiếu một dòng `ok` (mô phỏng ảnh in thiếu ca)
    n=$((n + 1))
    cases=$((cases + 1))
    grep -v '^ok 3 - ' "$good" >"$tmp/b.log" 2>/dev/null || true
    if check_log "$tmp/b.log" "$EXPECT_MARKER" "$EXPECT_TESTS" >"$tmp/b.out" 2>&1; then
        echo "not ok $n - ca âm (b): thiếu 'ok 3' mà kiểm vẫn XANH"
        fails=$((fails + 1))
    else
        echo "ok $n - ca âm (b): thiếu 'ok 3' ⇒ ĐỎ ($(head -1 "$tmp/b.out"))"
    fi

    # (c) có `not ok`
    n=$((n + 1))
    cases=$((cases + 1))
    sed 's/^ok 2 - /not ok 2 - /' "$good" >"$tmp/c.log" 2>/dev/null || true
    if check_log "$tmp/c.log" "$EXPECT_MARKER" "$EXPECT_TESTS" >"$tmp/c.out" 2>&1; then
        echo "not ok $n - ca âm (c): có 'not ok' mà kiểm vẫn XANH"
        fails=$((fails + 1))
    else
        echo "ok $n - ca âm (c): có 'not ok' ⇒ ĐỎ ($(head -1 "$tmp/c.out"))"
    fi

    # (d) plan sai (1..N-1 thay vì 1..N) — dùng $EXPECT_TESTS, không hard-code số ca
    n=$((n + 1))
    cases=$((cases + 1))
    sed "s/^1\.\.$EXPECT_TESTS\$/1..$((EXPECT_TESTS - 1))/" "$good" >"$tmp/d.log" 2>/dev/null || true
    if check_log "$tmp/d.log" "$EXPECT_MARKER" "$EXPECT_TESTS" >"$tmp/d.out" 2>&1; then
        echo "not ok $n - ca âm (d): plan sai mà kiểm vẫn XANH"
        fails=$((fails + 1))
    else
        echo "ok $n - ca âm (d): plan sai ⇒ ĐỎ ($(head -1 "$tmp/d.out"))"
    fi

    # (e) log rỗng (ảnh không in gì — treo trước khi in)
    n=$((n + 1))
    cases=$((cases + 1))
    : >"$tmp/e.log"
    if check_log "$tmp/e.log" "$EXPECT_MARKER" "$EXPECT_TESTS" >"$tmp/e.out" 2>&1; then
        echo "not ok $n - ca âm (e): log rỗng mà kiểm vẫn XANH"
        fails=$((fails + 1))
    else
        echo "ok $n - ca âm (e): log rỗng ⇒ ĐỎ ($(head -1 "$tmp/e.out"))"
    fi

    # (f) thiếu dòng bằng chứng hart 1 online — ảnh chỉ chạy hart 0
    n=$((n + 1))
    cases=$((cases + 1))
    grep -vF '# smp: hart=1 online' "$good" >"$tmp/f.log" 2>/dev/null || true
    if check_log "$tmp/f.log" "$EXPECT_MARKER" "$EXPECT_TESTS" >"$tmp/f.out" 2>&1; then
        echo "not ok $n - ca âm (f): thiếu '# smp: hart=1 online' mà kiểm vẫn XANH"
        fails=$((fails + 1))
    else
        echo "ok $n - ca âm (f): thiếu dòng hart 1 online ⇒ ĐỎ ($(head -1 "$tmp/f.out"))"
    fi

    # (g) dòng IPI xuất hiện **hai** lần — hart 1 nhận hai IPI (hoặc in lặp)
    n=$((n + 1))
    cases=$((cases + 1))
    awk '{print} /^# smp: ipi recv=1/{print}' "$good" >"$tmp/g.log" 2>/dev/null || true
    if check_log "$tmp/g.log" "$EXPECT_MARKER" "$EXPECT_TESTS" >"$tmp/g.out" 2>&1; then
        echo "not ok $n - ca âm (g): '# smp: ipi recv=1' hai lần mà kiểm vẫn XANH"
        fails=$((fails + 1))
    else
        echo "ok $n - ca âm (g): IPI in hai lần ⇒ ĐỎ ($(head -1 "$tmp/g.out"))"
    fi

    # (h) **KT-262** — thiếu **cả** dòng `# tlbi:` (shootdown không chạy / không ack)
    n=$((n + 1))
    cases=$((cases + 1))
    grep -vF '# tlbi: ' "$good" >"$tmp/h.log" 2>/dev/null || true
    if check_log "$tmp/h.log" "$EXPECT_MARKER" "$EXPECT_TESTS" >"$tmp/h.out" 2>&1; then
        echo "not ok $n - ca âm (h): thiếu dòng '# tlbi:' mà kiểm vẫn XANH"
        fails=$((fails + 1))
    else
        echo "ok $n - ca âm (h): thiếu dòng '# tlbi:' ⇒ ĐỎ ($(head -1 "$tmp/h.out"))"
    fi

    # (i) **KT-262** — shootdown **thiếu ack** (`acks=N-1` thay vì `acks=N`)
    n=$((n + 1))
    cases=$((cases + 1))
    sed "s/acks=$EXPECT_ACKS /acks=$((EXPECT_ACKS - 1)) /" \
        "$good" >"$tmp/i.log" 2>/dev/null || true
    if check_log "$tmp/i.log" "$EXPECT_MARKER" "$EXPECT_TESTS" >"$tmp/i.out" 2>&1; then
        echo "not ok $n - ca âm (i): thiếu ack shootdown mà kiểm vẫn XANH"
        fails=$((fails + 1))
    else
        echo "ok $n - ca âm (i): thiếu ack shootdown ⇒ ĐỎ ($(head -1 "$tmp/i.out"))"
    fi

    # (j) **KT-265** — hash ảnh trong log **lệch** ELF (ảnh khác/không tự khai đúng)
    n=$((n + 1))
    cases=$((cases + 1))
    sed 's/^# conf image: build=[0-9a-f]*/# conf image: build=ffffffffffffffff/' \
        "$good" >"$tmp/j.log" 2>/dev/null || true
    if check_log "$tmp/j.log" "$EXPECT_MARKER" "$EXPECT_TESTS" >"$tmp/j.out" 2>&1; then
        echo "not ok $n - ca âm (j): hash ảnh lệch ELF mà kiểm vẫn XANH"
        fails=$((fails + 1))
    else
        echo "ok $n - ca âm (j): hash ảnh lệch ELF ⇒ ĐỎ ($(head -1 "$tmp/j.out"))"
    fi

    # (k) **KT-269** — thiếu **cả** dòng `# umode:` (ảnh không `eret` xuống EL0 / không xử lý `svc`)
    n=$((n + 1))
    cases=$((cases + 1))
    grep -vF '# umode: ' "$good" >"$tmp/k.log" 2>/dev/null || true
    if check_log "$tmp/k.log" "$EXPECT_MARKER" "$EXPECT_TESTS" >"$tmp/k.out" 2>&1; then
        echo "not ok $n - ca âm (k): thiếu dòng '# umode:' mà kiểm vẫn XANH"
        fails=$((fails + 1))
    else
        echo "ok $n - ca âm (k): thiếu dòng '# umode:' ⇒ ĐỎ ($(head -1 "$tmp/k.out"))"
    fi

    # (n) **KT-277** — thiếu **cả** dòng `# wx:` (ảnh không tách `.text` RX / `.data` RW, hoặc
    # không thử ghi vào `.text`). TAP 22 vẫn có thể `ok` nếu ảnh tự khai — dòng bằng chứng mới là
    # thứ bộ kiểm đòi, nên thiếu nó phải ĐỎ.
    n=$((n + 1))
    cases=$((cases + 1))
    grep -vF '# wx: ' "$good" >"$tmp/m.log" 2>/dev/null || true
    if check_log "$tmp/m.log" "$EXPECT_MARKER" "$EXPECT_TESTS" >"$tmp/m.out" 2>&1; then
        echo "not ok $n - ca âm (n): thiếu dòng '# wx:' mà kiểm vẫn XANH"
        fails=$((fails + 1))
    else
        echo "ok $n - ca âm (n): thiếu dòng '# wx:' ⇒ ĐỎ ($(head -1 "$tmp/m.out"))"
    fi

    # (v) **KT-302** — quét **thiếu bus** (`buses=16`, hành vi cũ của KT-273): runner phải ĐỎ.
    # Đây là đột biến "map thiếu bus" ở tầng log: nếu `check_pci` không đòi `buses=256`, một ảnh
    # chỉ quét 16 bus vẫn PASS — đúng lỗi KT-302 sinh ra để đóng.
    n=$((n + 1))
    cases=$((cases + 1))
    sed 's/ buses=256$/ buses=16/' "$good" >"$tmp/v.log" 2>/dev/null || true
    if check_log "$tmp/v.log" "$EXPECT_MARKER" "$EXPECT_TESTS" >"$tmp/v.out" 2>&1; then
        echo "not ok $n - ca âm (v): buses=16 (quét thiếu bus) mà kiểm vẫn XANH"
        fails=$((fails + 1))
    else
        echo "ok $n - ca âm (v): buses=16 ⇒ ĐỎ ($(head -1 "$tmp/v.out"))"
    fi

    # (w) **KT-302** — ECAM map bằng **lá 4 KiB** thay block (`ecam_block_ok=0`): runner phải ĐỎ.
    # Nếu không đòi `ecam_block_ok=1`, một ảnh map 256 MiB bằng 128 bảng mức 3 (nếu arena đủ) vẫn
    # PASS — trong khi yêu cầu là **block descriptor**.
    n=$((n + 1))
    cases=$((cases + 1))
    sed 's/ ecam_block_ok=1 / ecam_block_ok=0 /' "$good" >"$tmp/w.log" 2>/dev/null || true
    if check_log "$tmp/w.log" "$EXPECT_MARKER" "$EXPECT_TESTS" >"$tmp/w.out" 2>&1; then
        echo "not ok $n - ca âm (w): ecam_block_ok=0 (map bằng lá 4 KiB) mà kiểm vẫn XANH"
        fails=$((fails + 1))
    else
        echo "ok $n - ca âm (w): ecam_block_ok=0 ⇒ ĐỎ ($(head -1 "$tmp/w.out"))"
    fi

    # (x) **KT-305** — `unmap` block **không chia nhỏ** (`blocks_split=0`, tức xoá cả block):
    # runner phải ĐỎ. Nếu không đòi `blocks_split=1`, một ảnh "unmap block = xoá block" (mất
    # mapping 511 trang kế cận) vẫn PASS — đúng lỗi KT-305 sinh ra để đóng.
    n=$((n + 1))
    cases=$((cases + 1))
    sed 's/ blocks_split=1$/ blocks_split=0/' "$good" >"$tmp/x.log" 2>/dev/null || true
    if check_log "$tmp/x.log" "$EXPECT_MARKER" "$EXPECT_TESTS" >"$tmp/x.out" 2>&1; then
        echo "not ok $n - ca âm (x): blocks_split=0 (không chia nhỏ block) mà kiểm vẫn XANH"
        fails=$((fails + 1))
    else
        echo "ok $n - ca âm (x): blocks_split=0 ⇒ ĐỎ ($(head -1 "$tmp/x.out"))"
    fi

    # (y) **KT-338c** — thiếu **cả** dòng `# ipi: mailbox` (hộp thư IPI bitmask dùng chung không được nối
    # vào SGI, hoặc ảnh không in bằng chứng). TAP 11 vẫn `ok` nếu chỉ đếm IPI ⇒ phải ĐỎ ở đây.
    n=$((n + 1))
    cases=$((cases + 1))
    grep -vF '# ipi: mailbox ' "$good" >"$tmp/y.log" 2>/dev/null || true
    if check_log "$tmp/y.log" "$EXPECT_MARKER" "$EXPECT_TESTS" >"$tmp/y.out" 2>&1; then
        echo "not ok $n - ca âm (y): thiếu dòng '# ipi: mailbox' mà kiểm vẫn XANH"
        fails=$((fails + 1))
    else
        echo "ok $n - ca âm (y): thiếu dòng '# ipi: mailbox' ⇒ ĐỎ ($(head -1 "$tmp/y.out"))"
    fi

    # (z) **KT-338b** — thiếu dòng `# core ipc:` của pha core (IPC từ EL0 không chạy, hoặc ảnh
    # không in bằng chứng): 6 TAP 20..25 có thể vẫn `ok` nếu chỉ tin chương trình EL0 ⇒ phải ĐỎ.
    n=$((n + 1))
    cases=$((cases + 1))
    grep -vF '# core ipc: send_err=' "$good" >"$tmp/z.log" 2>/dev/null || true
    if check_log "$tmp/z.log" "$EXPECT_MARKER" "$EXPECT_TESTS" >"$tmp/z.out" 2>&1; then
        echo "not ok $n - ca âm (z): thiếu dòng '# core ipc:' mà kiểm vẫn XANH"
        fails=$((fails + 1))
    else
        echo "ok $n - ca âm (z): thiếu dòng '# core ipc:' ⇒ ĐỎ ($(head -1 "$tmp/z.out"))"
    fi

    # (aa) **KT-339** — thiếu dòng `# k5 echo:` của pha K3.5: TAP 26..28 vẫn có thể `ok` nếu chỉ
    # tin lời chương trình; bằng chứng IPC buffer của kernel là chỗ **không** được thiếu.
    n=$((n + 1))
    cases=$((cases + 1))
    grep -vF '# k5 echo: ' "$good" >"$tmp/aa.log" 2>/dev/null || true
    if check_log "$tmp/aa.log" "$EXPECT_MARKER" "$EXPECT_TESTS" >"$tmp/aa.out" 2>&1; then
        echo "not ok $n - ca âm (aa): thiếu dòng '# k5 echo:' mà kiểm vẫn XANH"
        fails=$((fails + 1))
    else
        echo "ok $n - ca âm (aa): thiếu dòng '# k5 echo:' ⇒ ĐỎ ($(head -1 "$tmp/aa.out"))"
    fi

    # (ab) **KT-419c** — thiếu dòng `# irq:` (cầu nối GIC SPI không chạy hoặc ảnh không in bằng
    # chứng): TAP 20..25 vẫn `ok` nếu chỉ tin lời EL0 ⇒ phải ĐỎ ở đây. Bằng chứng, **không** TAP.
    n=$((n + 1))
    cases=$((cases + 1))
    grep -vF '# irq: arch=aarch64 ' "$good" >"$tmp/ab.log" 2>/dev/null || true
    if check_log "$tmp/ab.log" "$EXPECT_MARKER" "$EXPECT_TESTS" >"$tmp/ab.out" 2>&1; then
        echo "not ok $n - ca âm (ab): thiếu dòng '# irq: arch=aarch64' mà kiểm vẫn XANH"
        fails=$((fails + 1))
    else
        echo "ok $n - ca âm (ab): thiếu dòng '# irq: arch=aarch64' ⇒ ĐỎ ($(head -1 "$tmp/ab.out"))"
    fi

    # (bb) **KT-402b** (D2-260 mục 5) — **DTB hỏng**: `detect` phải **fail-closed** (halt), không
    # được rơi về hằng số QEMU. Nạp bảng hỏng bằng `-device loader` (chép **thô**, không kiểm):
    # QEMU **từ chối** `-dtb` hỏng (`qemu_fdt_getprop: … FDT_ERR_BADOFFSET`) nên `-dtb` không dùng
    # được cho ca âm — đúng mô hình đe doạ "firmware giao bảng hỏng" mà `detect` phải chịu.
    n=$((n + 1))
    cases=$((cases + 1))
    out="$LOGDIR/boot-baddtb.log"
    if ! qg_boot "$out" "$TIMEOUT_DS" "$QEMU" -M virt,gic-version=3 -cpu cortex-a72 -m 128M \
        -nographic -smp "$EXPECT_SMP" -kernel "$IMAGE" -no-reboot -nic none \
        -device "loader,file=$DTB_BAD,addr=0x40000000"; then
        echo "not ok $n - ca âm (bb): DTB hỏng mà ảnh không halt (treo/timeout)"
        fails=$((fails + 1))
    elif ! grep -qE '^# bootinfo: fail-closed err=[a-z-]+' "$out"; then
        echo "not ok $n - ca âm (bb): DTB hỏng mà không có dòng '# bootinfo: fail-closed err=…'"
        fails=$((fails + 1))
    elif grep -q '^ok 1 - ' "$out"; then
        echo "not ok $n - ca âm (bb): DTB hỏng mà ảnh vẫn chạy tiếp (có 'ok 1 - ')"
        fails=$((fails + 1))
    else
        echo "ok $n - ca âm (bb): DTB hỏng ⇒ '# bootinfo: fail-closed err=…' + halt ($(grep -m1 '^# bootinfo: fail-closed' "$out"))"
    fi

    # (cc) **`KT-420f`** — descriptor lá chọn **sai slot** `MAIR` (`leaf_attr=0` → `1`): bộ kiểm
    # phải ĐỎ. Đây là ca âm chứng minh dòng `# pci: mair` không phải lời khai tự khen — nếu
    # `check_pci` chỉ đòi "có dòng", ca này sẽ XANH (đúng lớp lỗi harness dấu cao su).
    n=$((n + 1))
    cases=$((cases + 1))
    sed 's/^\(# pci: mair \)leaf_attr=0 /\1leaf_attr=1 /' "$good" >"$tmp/cc.log" 2>/dev/null || true
    cc_mut="$(grep -cE '^# pci: mair leaf_attr=1 ' "$tmp/cc.log" || true)"
    if [ "${cc_mut:-0}" -ne 1 ]; then
        echo "not ok $n - ca âm (cc): KHÔNG đột biến được 'leaf_attr=0' → '1' (dòng '# pci: mair')"
        fails=$((fails + 1))
    elif check_log "$tmp/cc.log" "$EXPECT_MARKER" "$EXPECT_TESTS" >"$tmp/cc.out" 2>&1; then
        echo "not ok $n - ca âm (cc): descriptor chọn sai slot MAIR mà kiểm vẫn XANH"
        fails=$((fails + 1))
    elif ! grep -qF "MAIR-device" "$tmp/cc.out"; then
        echo "not ok $n - ca âm (cc): ĐỎ nhưng KHÔNG phải lý do 'MAIR-device' ($(head -1 "$tmp/cc.out"))"
        fails=$((fails + 1))
    else
        echo "ok $n - ca âm (cc): leaf chọn sai slot MAIR ⇒ ĐỎ ($(head -1 "$tmp/cc.out"))"
    fi

    # (dd) **`KT-432a`** (`D2-296`) — thiếu dòng `# umode: exec entry=` của pha ELF-probe: TAP 35
    # vẫn có thể `ok` nếu ảnh tự khai, nhưng **không** có chương trình ELF nào chạy ở EL0 ⇒ phải
    # ĐỎ. Đây là ca âm chứng minh `check_elfprobe` không phải "dấu cao su" (plan + đủ 35 `ok` vẫn
    # nguyên sau khi xoá dòng ⇒ chỉ nhóm kiểm mới bắt được).
    n=$((n + 1))
    cases=$((cases + 1))
    grep -vF '# umode: exec entry=' "$good" >"$tmp/dd.log" 2>/dev/null || true
    dd_mut="$(grep -cE '^# umode: exec entry=' "$tmp/dd.log" || true)"
    if [ "${dd_mut:-0}" -ne 0 ]; then
        echo "not ok $n - ca âm (dd): KHÔNG xoá được dòng '# umode: exec entry='"
        fails=$((fails + 1))
    elif check_log "$tmp/dd.log" "$EXPECT_MARKER" "$EXPECT_TESTS" >"$tmp/dd.out" 2>&1; then
        echo "not ok $n - ca âm (dd): thiếu dòng '# umode: exec entry=' mà kiểm vẫn XANH"
        fails=$((fails + 1))
    elif ! grep -qF "umode: exec" "$tmp/dd.out"; then
        echo "not ok $n - ca âm (dd): ĐỎ nhưng KHÔNG phải lý do '# umode: exec' ($(head -1 "$tmp/dd.out"))"
        fails=$((fails + 1))
    else
        echo "ok $n - ca âm (dd): thiếu dòng '# umode: exec entry=' ⇒ ĐỎ ($(head -1 "$tmp/dd.out"))"
    fi

    # (ee) **`KT-432c`** (`D2-309`, mốc 2a) — xoá dòng ca âm **có tên** của lệnh `run <tên>`:
    # `check_log` vẫn thấy plan `1..39` + đủ 39 dòng `ok` (kể cả ca ramdisk TAP 36 tự khai),
    # nhưng phép kiểm
    # "tên lạ ⇒ `err=NoSuchProgram`, không PANIC" **không** còn bằng chứng ⇒ phải ĐỎ. Ca này
    # chứng minh `check_ramdisk` không phải "dấu cao su" ở đúng nhóm ca âm của mốc 2a.
    n=$((n + 1))
    cases=$((cases + 1))
    grep -vF '# umode: ramdisk run name=nosuch ok=0 err=NoSuchProgram' "$good" >"$tmp/ee.log" 2>/dev/null || true
    ee_mut="$(grep -cE '^# umode: ramdisk run name=nosuch ' "$tmp/ee.log" || true)"
    if [ "${ee_mut:-0}" -ne 0 ]; then
        echo "not ok $n - ca âm (ee): KHÔNG xoá được dòng '# umode: ramdisk run name=nosuch …'"
        fails=$((fails + 1))
    elif check_log "$tmp/ee.log" "$EXPECT_MARKER" "$EXPECT_TESTS" >"$tmp/ee.out" 2>&1; then
        echo "not ok $n - ca âm (ee): thiếu ca âm có tên của ramdisk mà kiểm vẫn XANH"
        fails=$((fails + 1))
    elif ! grep -qF "NoSuchProgram" "$tmp/ee.out"; then
        echo "not ok $n - ca âm (ee): ĐỎ nhưng KHÔNG phải lý do 'NoSuchProgram' ($(head -1 "$tmp/ee.out"))"
        fails=$((fails + 1))
    else
        echo "ok $n - ca âm (ee): thiếu dòng ca âm 'NoSuchProgram' ⇒ ĐỎ ($(head -1 "$tmp/ee.out"))"
    fi

    # (ff) **`KT-432c`** — xoá dòng **kết quả** của chương trình thứ hai (`# umode: ramdisk run
    # name=hi … exit=0 … ok=1`): ca ramdisk (TAP 36) vẫn `ok` theo lời ảnh, nhưng **không** còn
    # bằng chứng
    # kernel-side rằng `hi` đã chạy ở EL0 rồi thoát sạch ⇒ phải ĐỎ. Đây là ca âm đóng đúng lỗ
    # "chương trình thứ hai không chạy mà TAP vẫn xanh".
    n=$((n + 1))
    cases=$((cases + 1))
    grep -vE '^# umode: ramdisk run name=hi ' "$good" >"$tmp/ff.log" 2>/dev/null || true
    ff_mut="$(grep -cE '^# umode: ramdisk run name=hi ' "$tmp/ff.log" || true)"
    if [ "${ff_mut:-0}" -ne 0 ]; then
        echo "not ok $n - ca âm (ff): KHÔNG xoá được dòng '# umode: ramdisk run name=hi …'"
        fails=$((fails + 1))
    elif check_log "$tmp/ff.log" "$EXPECT_MARKER" "$EXPECT_TESTS" >"$tmp/ff.out" 2>&1; then
        echo "not ok $n - ca âm (ff): thiếu bằng chứng chạy chương trình thứ hai mà kiểm vẫn XANH"
        fails=$((fails + 1))
    elif ! grep -qF "ramdisk run name=hi" "$tmp/ff.out"; then
        echo "not ok $n - ca âm (ff): ĐỎ nhưng KHÔNG phải lý do 'ramdisk run name=hi' ($(head -1 "$tmp/ff.out"))"
        fails=$((fails + 1))
    else
        echo "ok $n - ca âm (ff): thiếu dòng chạy 'hi' ⇒ ĐỎ ($(head -1 "$tmp/ff.out"))"
    fi

    # (gg) **`KT-443`** (`D2-313`, mốc 2b) — xoá dòng bằng chứng `# shell: resume after run …`:
    # plan `1..37` + đủ 37 dòng `ok` vẫn còn (ảnh tự khai TAP 37), nhưng **không** còn số đo
    # kernel-side rằng shell U-mode đã chạy lại ⇒ phải ĐỎ. Ca này chứng minh `check_sched2b`
    # không phải "dấu cao su".
    n=$((n + 1))
    cases=$((cases + 1))
    grep -vE '^# shell: resume after run ' "$good" >"$tmp/gg.log" 2>/dev/null || true
    gg_mut="$(grep -cE '^# shell: resume after run ' "$tmp/gg.log" || true)"
    if [ "${gg_mut:-0}" -ne 0 ]; then
        echo "not ok $n - ca âm (gg): KHÔNG xoá được dòng '# shell: resume after run …'"
        fails=$((fails + 1))
    elif check_log "$tmp/gg.log" "$EXPECT_MARKER" "$EXPECT_TESTS" >"$tmp/gg.out" 2>&1; then
        echo "not ok $n - ca âm (gg): thiếu bằng chứng shell resume mà kiểm vẫn XANH"
        fails=$((fails + 1))
    elif ! grep -qF "resume after run" "$tmp/gg.out"; then
        echo "not ok $n - ca âm (gg): ĐỎ nhưng KHÔNG phải lý do 'resume after run' ($(head -1 "$tmp/gg.out"))"
        fails=$((fails + 1))
    else
        echo "ok $n - ca âm (gg): thiếu dòng resume shell ⇒ ĐỎ ($(head -1 "$tmp/gg.out"))"
    fi

    # (hh) **`KT-443`** — xoá dòng ca âm **có tên** của việc cấp TCB (`# umode: sched neg tcb …
    # err=NotEnoughMemory …`): TAP 37 vẫn `ok` theo lời ảnh, nhưng **không** còn bằng chứng rằng
    # đường cấp TCB thất bại **có tên** (không PANIC) ⇒ phải ĐỎ.
    n=$((n + 1))
    cases=$((cases + 1))
    grep -vF '# umode: sched neg tcb ' "$good" >"$tmp/hh.log" 2>/dev/null || true
    hh_mut="$(grep -cF '# umode: sched neg tcb ' "$tmp/hh.log" || true)"
    if [ "${hh_mut:-0}" -ne 0 ]; then
        echo "not ok $n - ca âm (hh): KHÔNG xoá được dòng '# umode: sched neg tcb …'"
        fails=$((fails + 1))
    elif check_log "$tmp/hh.log" "$EXPECT_MARKER" "$EXPECT_TESTS" >"$tmp/hh.out" 2>&1; then
        echo "not ok $n - ca âm (hh): thiếu ca âm cấp TCB có tên mà kiểm vẫn XANH"
        fails=$((fails + 1))
    elif ! grep -qF "sched neg tcb" "$tmp/hh.out"; then
        echo "not ok $n - ca âm (hh): ĐỎ nhưng KHÔNG phải lý do 'sched neg tcb' ($(head -1 "$tmp/hh.out"))"
        fails=$((fails + 1))
    else
        echo "ok $n - ca âm (hh): thiếu dòng ca âm cấp TCB ⇒ ĐỎ ($(head -1 "$tmp/hh.out"))"
    fi

    # (ii) **`KT-453`** — xoá dòng `# umode: ipc call unbound …` (ca âm "Endpoint **chưa bind**"):
    # plan `1..38` + đủ 38 dòng `ok` vẫn còn (ảnh tự khai TAP 38), nhưng **không** còn bằng chứng
    # rằng `Call` tới `Endpoint` chưa ai `Recv` bị core **chặn có tên** (`BlockedOnSend`) thay vì
    # PANIC ⇒ `check_ipc2c` phải ĐỎ. Ca này chứng minh phép kiểm ca âm của mốc 2c **có răng**.
    n=$((n + 1))
    cases=$((cases + 1))
    grep -vE '^# umode: ipc call unbound ' "$good" >"$tmp/ii.log" 2>/dev/null || true
    if check_log "$tmp/ii.log" "$EXPECT_MARKER" "$EXPECT_TESTS" >"$tmp/ii.out" 2>&1; then
        echo "not ok $n - ca âm (ii): thiếu dòng '# umode: ipc call unbound …' mà kiểm vẫn XANH"
        fails=$((fails + 1))
    elif ! grep -qF "ipc call unbound" "$tmp/ii.out"; then
        echo "not ok $n - ca âm (ii): ĐỎ nhưng KHÔNG phải lý do 'ipc call unbound' ($(head -1 "$tmp/ii.out"))"
        fails=$((fails + 1))
    else
        echo "ok $n - ca âm (ii): thiếu bằng chứng 'Endpoint chưa bind ⇒ chặn có tên' ⇒ ĐỎ ($(head -1 "$tmp/ii.out"))"
    fi

    # (jj) **`KT-453`** — đột biến **quan trọng nhất** của mốc 2c: giữ **đủ** 38 TAP và mọi dòng
    # bằng chứng, nhưng đổi `pa_diff=1` thành `pa_diff=0` (hai ELF **cùng** PA — tức chỉ có **một**
    # bảng trang, "hai tiến trình" là dán nhãn). Kernel không thể tự khai điều này ở dòng TAP, nên
    # `check_ipc2c` phải đọc **cùng VA → hai PA** ⇒ ĐỎ.
    n=$((n + 1))
    cases=$((cases + 1))
    sed 's/ pa_diff=1 / pa_diff=0 /' "$good" >"$tmp/jj.log" 2>/dev/null || true
    if ! grep -q ' pa_diff=0 ' "$tmp/jj.log"; then
        echo "not ok $n - ca âm (jj): KHÔNG đột biến được 'pa_diff=1'"
        fails=$((fails + 1))
    elif check_log "$tmp/jj.log" "$EXPECT_MARKER" "$EXPECT_TESTS" >"$tmp/jj.out" 2>&1; then
        echo "not ok $n - ca âm (jj): cùng PA (một bảng trang) mà kiểm vẫn XANH"
        fails=$((fails + 1))
    elif ! grep -qF "pa_diff=1" "$tmp/jj.out"; then
        echo "not ok $n - ca âm (jj): ĐỎ nhưng KHÔNG phải lý do 'pa_diff=1' ($(head -1 "$tmp/jj.out"))"
        fails=$((fails + 1))
    else
        echo "ok $n - ca âm (jj): cùng VA ⇒ cùng PA (một bảng trang) ⇒ ĐỎ ($(head -1 "$tmp/jj.out"))"
    fi

    # (kk) **`KT-458`** — xoá dòng `ok 39 - ns: register lookup cap + ipc`: plan `1..39` +
    # **đủ** 39 dòng `ok` (thay bằng một ca khác) và mọi dòng `# ns:` cũ vẫn còn, nhưng nhãn TAP
    # cuối **đích danh** vắng ⇒ `check_ns3` phải ĐỎ. Ca này chứng minh TAP 39 **có răng**.
    n=$((n + 1))
    cases=$((cases + 1))
    sed 's/^ok 39 - ns: register lookup cap + ipc$/ok 39 - ca 39/' "$good" >"$tmp/kk.log" 2>/dev/null || true
    if ! grep -q '^ok 39 - ca 39$' "$tmp/kk.log"; then
        echo "not ok $n - ca âm (kk): KHÔNG đột biến được nhãn TAP 39"
        fails=$((fails + 1))
    elif check_log "$tmp/kk.log" "$EXPECT_MARKER" "$EXPECT_TESTS" >"$tmp/kk.out" 2>&1; then
        echo "not ok $n - ca âm (kk): nhãn TAP 39 sai mà kiểm vẫn XANH"
        fails=$((fails + 1))
    elif ! grep -qF "ok 39 - ns: register lookup cap + ipc" "$tmp/kk.out"; then
        echo "not ok $n - ca âm (kk): ĐỎ nhưng KHÔNG phải lý do nhãn TAP 39 ($(head -1 "$tmp/kk.out"))"
        fails=$((fails + 1))
    else
        echo "ok $n - ca âm (kk): nhãn TAP 39 sai ⇒ ĐỎ ($(head -1 "$tmp/kk.out"))"
    fi

    # (ll) **`KT-458` + `KT-678`** — **cùng ca**, hai đột biến của nhóm bằng chứng `ns3`:
    #   (i) `grant_cli=1` → `0`: cap client vẫn cùng `ObjId` nhưng **mất `RIGHT_GRANT`**;
    #   (ii) `frames_after` của dòng ca âm rò frame lệch `frames_before` (số frame **thật**):
    #        nhánh lỗi quên trả frame.
    # `check_ns3` phải ĐỎ ở **cả hai** — chứng minh `RIGHT_GRANT` và phép đo rò frame là điều
    # kiện đo, không phải dòng trang trí. Vẫn **một** ca đếm (`cases`) để tổng 40/40 không đổi.
    n=$((n + 1))
    cases=$((cases + 1))
    ll_bad=0
    sed 's/ grant_cli=1 / grant_cli=0 /' "$good" >"$tmp/ll.log" 2>/dev/null || true
    if ! grep -q ' grant_cli=0 ' "$tmp/ll.log"; then
        echo "not ok $n - ca âm (ll): KHÔNG đột biến được 'grant_cli=1'"
        ll_bad=1
    elif check_log "$tmp/ll.log" "$EXPECT_MARKER" "$EXPECT_TESTS" >"$tmp/ll.out" 2>&1; then
        echo "not ok $n - ca âm (ll): mất RIGHT_GRANT mà kiểm vẫn XANH"
        ll_bad=1
    elif ! grep -qF "grant_cli=1" "$tmp/ll.out"; then
        echo "not ok $n - ca âm (ll): ĐỎ nhưng KHÔNG phải lý do 'grant_cli=1' ($(head -1 "$tmp/ll.out"))"
        ll_bad=1
    fi
    ll_before="$(sed -n 's/^# ns: neg leak .* frames_before=\([0-9][0-9]*\) .*/\1/p' "$good" | head -1)"
    ll_after="$(sed -n 's/^# ns: neg leak .* frames_after=\([0-9][0-9]*\) .*/\1/p' "$good" | head -1)"
    if [ "$ll_bad" -eq 0 ]; then
        if [ -z "$ll_before" ] || [ -z "$ll_after" ]; then
            echo "not ok $n - ca âm (ll): log tốt thiếu '# ns: neg leak' có frames_before/frames_after"
            ll_bad=1
        else
            ll_wrong=$((ll_after + 1))
            awk -v a="$ll_after" -v b="$ll_wrong" \
                '/^# ns: neg leak /{gsub("frames_after=" a " ", "frames_after=" b " ")} {print}' \
                "$good" >"$tmp/ll2.log" 2>/dev/null || true
            ll_mut="$(grep -c "frames_after=$ll_wrong " "$tmp/ll2.log" || true)"
            if [ "${ll_mut:-0}" -ne 1 ]; then
                echo "not ok $n - ca âm (ll): KHÔNG đột biến được frames_after=$ll_after → $ll_wrong"
                ll_bad=1
            elif check_log "$tmp/ll2.log" "$EXPECT_MARKER" "$EXPECT_TESTS" >"$tmp/ll2.out" 2>&1; then
                echo "not ok $n - ca âm (ll): frames_after lệch frames_before mà kiểm vẫn XANH"
                ll_bad=1
            elif ! grep -qF "frames_before=" "$tmp/ll2.out"; then
                echo "not ok $n - ca âm (ll): ĐỎ nhưng KHÔNG phải lý do 'frames_before' ($(head -1 "$tmp/ll2.out"))"
                ll_bad=1
            fi
        fi
    fi
    if [ "$ll_bad" -eq 0 ]; then
        echo "ok $n - ca âm (ll): nhóm ns3 (RIGHT_GRANT + rò frame) ⇒ ĐỎ cả hai đột biến"
    else
        fails=$((fails + 1))
    fi

    NEG_CASES=$cases
    echo "# ca âm: $((cases - fails))/$cases ĐỎ đúng như phải"
    [ "$fails" -eq 0 ]
}

# ---------------------------------------------------------------- khởi động
command -v cargo >/dev/null 2>&1 || die "không có cargo"
QEMU="$(command -v qemu-system-aarch64 || true)"
[ -n "$QEMU" ] || die "không có qemu-system-aarch64"
OBJDUMP="$(find_objdump)" || die "không có objdump (llvm-objdump/rust-objdump/xcrun/objdump)"
# **KT-279**: `python3` để gửi `screendump` qua monitor + chạy `gpu_ppm.py` (không cần 3.12).
PYTHON="$(command -v python3 || true)"
[ -n "$PYTHON" ] || die "không có python3 (cần cho monitor screendump + gpu_ppm.py)"

QEMU_VERSION="$("$QEMU" --version 2>/dev/null | sed -n '1s/.*version \([0-9][^ ]*\).*/\1/p')"
[ -n "$QEMU_VERSION" ] || die "không đọc được phiên bản QEMU"
echo "# qemu $QEMU_VERSION  objdump $OBJDUMP"
echo "# target $TARGET  image $IMAGE"

# `qemu_guard.sh` (KT-78): process group riêng + timeout kill cả group + trap dọn con.
# **Không** dùng `perl -e 'alarm N; exec @ARGV'`: QEMU bỏ qua SIGALRM (đo 2026-11-21).
. "$HERE/qemu_guard.sh"
qg_init || die "qemu_guard: không khởi tạo được (thiếu perl?)"
QG_LOG="$LOGDIR/qemu-guard.log"
rm -f "$QG_LOG" 2>/dev/null
# **KT-407** — **một** bộ trap duy nhất: dọn QEMU group + `SOCKDIR` (trước đây trap `SOCKDIR`
# đặt trước `qg_init` nên bị ghi đè ⇒ rò rỉ thư mục socket).
_run_a64_cleanup() {
    qg_cleanup 2>/dev/null || true
    [ -n "${SOCKDIR:-}" ] && rm -rf "$SOCKDIR" 2>/dev/null
}
run_common_trap _run_a64_cleanup

# =============================================================================================
# **KT-402b** (D2-260 mục 5) — DTB **thật** cho `plat-aarch64::bootinfo::detect`.
#
# QEMU `virt` boot ảnh **ELF** (`-kernel`) **không** đặt `x0 = dtb` và **không** cài DTB: khoảng
# trống trước ảnh chỉ 512 KiB (`0x4000_0000..0x4008_0000`) trong khi DTB QEMU dựng ~1 MiB. Vì vậy
# runner **dựng** DTB bằng `-machine dumpdtb=…` rồi truyền lại bằng `-dtb`: QEMU nạp nó ở
# `loader_start` = `0x4000_0000` (base RAM, dưới `__text_start`), `detect` quét thấy magic FDT và
# chạy **thật** `parse_fdt` ⇒ `# bootinfo: v=1 arch=aarch64 source=dtb` (thay `absent src=dtb`).
#
# **Phải cắt `totalsize`**: `dumpdtb` ghi nguyên **1 MiB** đệm (`totalsize` = 1 MiB) ⇒ không vừa
# khoảng trống 512 KiB nên QEMU **bỏ qua** `-dtb` (đo được: `-S` + `pmemsave` 128 MiB RAM **không**
# có magic FDT nào). Cắt về đúng kích thước thật (header + rsvmap + struct + strings) là thao tác
# hợp lệ theo spec FDT (bỏ vùng đệm) và làm DTB vừa khoảng trống.
#
# Ca âm dùng `-device loader` (chép **thô**, không kiểm) vì QEMU **từ chối** `-dtb` hỏng
# (`qemu_fdt_getprop: Couldn't get //#address-cells: FDT_ERR_BADOFFSET`) — đúng mô hình đe doạ
# "firmware giao bảng hỏng".
DTB_DUMP="$LOGDIR/virt.dtb"
DTB="$LOGDIR/virt-trim.dtb"
DTB_BAD="$LOGDIR/virt-bad.dtb"
echo "# dựng DTB thật (-machine dumpdtb) rồi cắt totalsize cho -dtb"
if ! "$QEMU" -M virt,gic-version=3,dumpdtb="$DTB_DUMP" -cpu cortex-a72 -m 128M \
    -smp "$EXPECT_SMP" -display none -serial null -nic none >"$LOGDIR/dtb-dump.log" 2>&1; then
    die "không dựng được DTB ($DTB_DUMP): xem $LOGDIR/dtb-dump.log"
fi
[ -s "$DTB_DUMP" ] || die "dumpdtb không ghi tệp $DTB_DUMP"
if ! python3 - "$DTB_DUMP" "$DTB" "$DTB_BAD" >"$LOGDIR/dtb-trim.log" 2>&1 <<'PY'
import struct
import sys

src, dst, bad = sys.argv[1], sys.argv[2], sys.argv[3]
data = open(src, "rb").read()
if len(data) < 40:
    sys.exit("dtb quá ngắn: %d byte" % len(data))
(magic, total, off_struct, off_strings, off_rsvmap, _ver, _last, _bootcpu,
 size_strings, size_struct) = struct.unpack(">10I", data[:40])
if magic != 0xD00DFEED:
    sys.exit("magic FDT sai: %08x" % magic)
if total > len(data):
    sys.exit("totalsize %d > tệp %d" % (total, len(data)))
# rsvmap: các entry 16 B, kết thúc bằng một entry toàn 0 (entry kết thúc vẫn tính vào kích thước).
pos = off_rsvmap
while True:
    entry = data[pos:pos + 16]
    if len(entry) < 16:
        sys.exit("rsvmap cụt ở %d" % pos)
    pos += 16
    if entry == b"\0" * 16:
        break
real = max(pos, off_struct + size_struct, off_strings + size_strings)
if real > total:
    sys.exit("kích thước thật %d > totalsize %d" % (real, total))
trimmed = bytearray(data[:real])
trimmed[4:8] = struct.pack(">I", real)
open(dst, "wb").write(trimmed)
# Bản hỏng: `size_struct = 0` ⇒ parser chung trả `BadOffset("fdt-block")` (bảng **có** mà hỏng).
broken = bytearray(trimmed)
broken[36:40] = struct.pack(">I", 0)
open(bad, "wb").write(broken)
print("dtb: totalsize %d -> %d (struct=%d strings=%d rsvmap=%d)"
      % (total, real, size_struct, size_strings, pos - off_rsvmap))
PY
then
    cat "$LOGDIR/dtb-trim.log" >&2
    die "không cắt được DTB ($DTB_DUMP)"
fi
echo "# $(cat "$LOGDIR/dtb-trim.log")"

echo "# build ảnh SẢN PHẨM aarch64 ($TARGET, release, KHÔNG feature)"
if ! cargo build --manifest-path "$MANIFEST" -p vifast-kbin-aarch64 --target "$TARGET" --release \
    >"$LOGDIR/build.log" 2>&1; then
    tail -20 "$LOGDIR/build.log" >&2
    die "build ảnh sản phẩm aarch64 FAIL (xem $LOGDIR/build.log)"
fi
[ -f "$IMAGE" ] || die "không thấy ảnh sản phẩm $IMAGE"
cp "$IMAGE" "$PRODUCT_IMAGE" || die "không copy được ảnh sản phẩm"
# Ngân sách `.data+.bss` của **ảnh sản phẩm** (D2-236/D2-244): trần **64 KiB**, không nới.
if ! bash "$HERE/budget-aarch64.sh" "$PRODUCT_IMAGE" "aarch64-product" --product \
    >"$LOGDIR/budget-product.log" 2>&1; then
    cat "$LOGDIR/budget-product.log"
    die "ngân sách ảnh SẢN PHẨM vượt trần 64 KiB (xem $LOGDIR/budget-product.log)"
fi
echo "# product $(grep -E '^# image=' "$LOGDIR/budget-product.log")"

# **KT-339a** — ảnh **SẢN PHẨM CÓ SHELL**: cùng crate, `--features product-shell` (D2-250: trần
# 256 KiB + 0 harness marker; `Machine` trong `.corespace` NOLOAD).
echo "# build ảnh SẢN PHẨM-SHELL aarch64 ($TARGET, release, --features product-shell)"
if ! cargo build --manifest-path "$MANIFEST" -p vifast-kbin-aarch64 --target "$TARGET" --release \
    --features product-shell,script-input >"$LOGDIR/build-product-shell.log" 2>&1; then
    tail -20 "$LOGDIR/build-product-shell.log" >&2
    die "build ảnh sản phẩm-shell aarch64 FAIL (xem $LOGDIR/build-product-shell.log)"
fi
[ -f "$IMAGE" ] || die "không thấy ảnh product-shell $IMAGE"
cp "$IMAGE" "$PRODUCT_SHELL_IMAGE" || die "không copy được ảnh product-shell"

echo "# build ảnh KTEST aarch64 ($TARGET, release, --features $KTEST_FEATURES)"
if ! cargo build --manifest-path "$MANIFEST" -p vifast-kbin-aarch64 --target "$TARGET" --release \
    --features "$KTEST_FEATURES" >"$LOGDIR/build-ktest.log" 2>&1; then
    tail -20 "$LOGDIR/build-ktest.log" >&2
    die "build ảnh ktest aarch64 FAIL (xem $LOGDIR/build-ktest.log)"
fi
[ -f "$IMAGE" ] || die "không thấy ảnh ktest $IMAGE"
cp "$IMAGE" "$KTEST_IMAGE" || die "không copy được ảnh ktest"
if ! bash "$HERE/budget-aarch64.sh" "$KTEST_IMAGE" "aarch64-ktest" \
    >"$LOGDIR/budget-ktest.log" 2>&1; then
    cat "$LOGDIR/budget-ktest.log"
    die "ngân sách ảnh KTEST vượt trần (xem $LOGDIR/budget-ktest.log)"
fi
echo "# ktest $(grep -E '^# image=' "$LOGDIR/budget-ktest.log")"
# Từ đây mọi phép kiểm TAP dùng **ảnh ktest** (ảnh sản phẩm được kiểm riêng ở mục KT-338c).
IMAGE="$KTEST_IMAGE"

# **KT-265 / D2-80** — hash ảnh mà kernel **tự in** phải khớp bản băm lại từ tệp ELF. Băm **cùng**
# section `.text` bằng `image_digest.py` (cùng hằng FNV-1a 64 với `vifast_plat_aarch64::image`).
PY_DIGEST="$(command -v python3.12 || command -v python3.11 || command -v python3 || true)"
[ -n "$PY_DIGEST" ] || die "không có python3 (cần cho image_digest.py)"
[ -f "$DIGEST" ] || die "không thấy $DIGEST"
DIGEST_OUT="$("$PY_DIGEST" "$DIGEST" "$IMAGE" 2>/dev/null)" || die "image_digest.py lỗi trên $IMAGE"
WANT_BUILD="$(printf '%s\n' "$DIGEST_OUT" | sed -n 's/^build=\([0-9a-f]*\).*/\1/p')"
WANT_TEXT="$(printf '%s\n' "$DIGEST_OUT" | sed -n 's/.* text=\([0-9]*\)$/\1/p')"
[ -n "$WANT_BUILD" ] && [ -n "$WANT_TEXT" ] || die "không đọc được BUILD_ID từ $DIGEST_OUT"
echo "# BUILD_ID (D2-80) = build=$WANT_BUILD text=$WANT_TEXT"

fails=0
total=0

# =============================================================================================
# **KT-338c** (D2-08) — ảnh SẢN PHẨM: 0 harness marker, boot tới marker + halt, neo ảnh D2-80.
# Bốn ca: (P1) quét `strings` == 0 **kèm ca âm** (ảnh ktest phải > 0), (P2) boot thật, (P3) log
# sản phẩm **phải bị** bộ kiểm TAP từ chối, (P4) log ktest **phải bị** bộ kiểm sản phẩm từ chối.
# Không có (P4) thì "bộ kiểm sản phẩm" chỉ là `grep marker` — không phải phép kiểm tách ảnh.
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
# + **không** dòng TAP nào. Ảnh ktest (có TAP) **phải** đỏ ở đây — đó là ca âm (P4).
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
    return $bad
}

# (P1) quét chuỗi harness: sản phẩm 0, **ktest > 0** (ca âm — bộ quét có răng).
total=$((total + 1))
PROD_HITS="$(harness_hits "$PRODUCT_IMAGE")"
KTEST_HITS="$(harness_hits "$KTEST_IMAGE")"
if [ "${PROD_HITS:-1}" -eq 0 ] && [ "${KTEST_HITS:-0}" -gt 0 ]; then
    echo "ok $total - D2-08: ảnh sản phẩm 0 harness marker (ktest=$KTEST_HITS ⇒ bộ quét có răng)"
else
    echo "not ok $total - D2-08: sản phẩm=$PROD_HITS (cần 0), ktest=$KTEST_HITS (cần >0)"
    fails=$((fails + 1))
fi

# (P2) boot ảnh sản phẩm: marker 1 lần + halt + không TAP + `# conf image` khớp ELF (D2-80).
total=$((total + 1))
PROD_LOG="$LOGDIR/product-boot.log"
if ! qg_boot "$PROD_LOG" "$TIMEOUT_DS" "$QEMU" -M virt,gic-version=3 -cpu cortex-a72 -m 128M \
    -nographic -smp 1 -net none -kernel "$PRODUCT_IMAGE"; then
    echo "not ok $total - sản phẩm: boot quá $((TIMEOUT_DS / 10)) s (pid=$QG_LAST_PID), log $PROD_LOG"
    fails=$((fails + 1))
else
    # `image_digest.py` in `build=<16 hex> text=<len>` — cùng bộ băm D2-80 với ảnh ktest.
    DIGEST_OUT_PROD="$("$PY_DIGEST" "$DIGEST" "$PRODUCT_IMAGE" 2>/dev/null || true)"
    WANT_PROD_CONF="# conf image: ${DIGEST_OUT_PROD}"
    prod_ok=0
    check_product_log "$PROD_LOG" "$EXPECT_MARKER" >"$LOGDIR/product-check.log" 2>&1 || prod_ok=1
    if [ -n "$WANT_PROD_CONF" ] && ! grep -qxF -- "$WANT_PROD_CONF" "$PROD_LOG"; then
        echo "# '# conf image:' không khớp ELF (cần '$WANT_PROD_CONF')" >>"$LOGDIR/product-check.log"
        prod_ok=1
    fi
    if [ "$prod_ok" -eq 0 ]; then
        echo "ok $total - sản phẩm: marker 1 lần + halt + 0 TAP + '# conf image' khớp ELF (D2-80)"
    else
        echo "not ok $total - sản phẩm: $(head -2 "$LOGDIR/product-check.log" | tr '\n' ' ')"
        fails=$((fails + 1))
    fi
fi

# **KT-339a** — `check_product_shell_log <log> <marker>`: log ảnh **sản phẩm có shell** — marker
# đúng 1 lần + halt + `# conf image` + `# core:` (`in_image=1`) + shell in prompt/help/echo/ps/exit
# qua PL011 + **0** dòng TAP. Thiếu bất kỳ mốc shell nào ⇒ in `khong_co_shell` (ca âm của QUEUE:
# đưa log ảnh tối giản **không** `product-shell` vào đây phải ĐỎ).
check_product_shell_log() {
    local log="$1" marker="$2" bad=0 n
    [ -f "$log" ] || {
        echo "# không có log $log"
        return 1
    }
    n="$(grep -cxF -- "$marker" "$log" || true)"
    [ "${n:-0}" -eq 1 ] || {
        echo "# marker sản phẩm-shell xuất hiện ${n:-0} lần, cần đúng 1"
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
    grep -qE '^# core: addr=0x[0-9a-f]+ size=181424 .*in_image=1 .*healthy=1' "$log" || {
        echo "# thiếu '# core: … size=181424 … in_image=1 … healthy=1' (Machine trong ảnh)"
        bad=1
    }
    if ! grep -qxF -- 'shell>' "$log"; then
        echo "khong_co_shell: thiếu prompt 'shell>' (svc #0 không tới core / shell không chạy)"
        bad=1
    fi
    grep -qF -- '# shell: help cmds=6' "$log" || {
        echo "khong_co_shell: thiếu '# shell: help cmds=6'"
        bad=1
    }
    grep -qF -- '# shell: echo same-source' "$log" || {
        echo "khong_co_shell: thiếu '# shell: echo same-source'"
        bad=1
    }
    grep -qE '^# shell: ps n=[1-9][0-9]*$' "$log" || {
        echo "khong_co_shell: thiếu bảng TCB '# shell: ps n=N' (N>0) do kernel trả"
        bad=1
    }
    grep -qF -- '# shell: exit code=0' "$log" || {
        echo "khong_co_shell: thiếu '# shell: exit code=0'"
        bad=1
    }
    grep -qE '^# shell: invariants=1$' "$log" || {
        echo "khong_co_shell: thiếu '# shell: invariants=1'"
        bad=1
    }
    if grep -qE '^(TAP version 13|not ok|ok [0-9]+ - |1\.\.[0-9]+)' "$log"; then
        echo "# log SẢN PHẨM-SHELL chứa dấu vết harness (D2-08 yêu cầu 0 marker)"
        bad=1
    fi
    return $bad
}

# (Q1) **KT-339a** — ngân sách nhãn **product-shell**: trần 256 KiB + `.corespace` chứa `Machine`
# + 0 harness marker (script tự kiểm cả ba; nhãn suy từ tên tệp).
total=$((total + 1))
if bash "$HERE/budget-aarch64.sh" "$PRODUCT_SHELL_IMAGE" "aarch64-product-shell" \
    >"$LOGDIR/budget-product-shell.log" 2>&1; then
    echo "ok $total - product-shell: $(grep -E '^# image=' "$LOGDIR/budget-product-shell.log")"
else
    echo "not ok $total - product-shell: $(tail -2 "$LOGDIR/budget-product-shell.log" | tr '\n' ' ')"
    fails=$((fails + 1))
fi

# (Q2) **KT-339a** — boot ảnh sản phẩm-shell: shell `help`/`echo`/`ps`/`exit` **qua PL011**,
# `# core: … in_image=1`, marker 1 lần + halt + **0 TAP** (D2-08).
total=$((total + 1))
PS_LOG="$LOGDIR/product-shell-boot.log"
if ! qg_boot "$PS_LOG" "$TIMEOUT_DS" "$QEMU" -M virt,gic-version=3 -cpu cortex-a72 -m 128M \
    -nographic -smp 1 -net none -kernel "$PRODUCT_SHELL_IMAGE"; then
    echo "not ok $total - product-shell: boot quá $((TIMEOUT_DS / 10)) s (pid=$QG_LAST_PID), log $PS_LOG"
    fails=$((fails + 1))
elif check_product_shell_log "$PS_LOG" "$EXPECT_MARKER" >"$LOGDIR/product-shell-check.log" 2>&1; then
    echo "ok $total - product-shell: help/echo/ps/exit qua PL011 + Machine trong ảnh + 0 TAP"
else
    echo "not ok $total - product-shell: $(head -3 "$LOGDIR/product-shell-check.log" | tr '\n' ' ')"
    fails=$((fails + 1))
fi

# (Q3) **KT-339a** — ca âm: log ảnh tối giản **không** `product-shell` phải bị bộ kiểm
# product-shell **từ chối** (`khong_co_shell`), chứng minh phép kiểm tách hai artefact.
total=$((total + 1))
if check_product_shell_log "$PROD_LOG" "$EXPECT_MARKER" >"$LOGDIR/product-shell-neg.log" 2>&1; then
    echo "not ok $total - ca âm: log ảnh TỐI GIẢN mà bộ kiểm product-shell vẫn XANH"
    fails=$((fails + 1))
else
    if grep -q 'khong_co_shell' "$LOGDIR/product-shell-neg.log"; then
        echo "ok $total - ca âm: ảnh tối giản bị từ chối (khong_co_shell)"
    else
        echo "ok $total - ca âm: ảnh tối giản bị từ chối (không marker/halt)"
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

# (P4) ca âm của **bộ kiểm sản phẩm**: log **ktest** (có TAP 35) ⇒ `check_product_log` phải ĐỎ.
# Chạy sau vòng boot đầu; `$LOGDIR/boot-1.log` là log ktest. Nếu hàm này xanh trên log ktest thì
# nó chỉ là "grep marker", không phải phép kiểm tách ảnh.
product_neg_p4() {
    local log="$LOGDIR/boot-1.log"
    [ -f "$log" ] || return 1
    total=$((total + 1))
    if check_product_log "$log" "$EXPECT_MARKER" >"$LOGDIR/product-neg-ktest.log" 2>&1; then
        echo "not ok $total - ca âm: log ktest bị bộ kiểm sản phẩm NHẬN (có TAP)"
        fails=$((fails + 1))
    else
        echo "ok $total - ca âm: log ktest bị bộ kiểm sản phẩm từ chối (có TAP)"
    fi
}

# ---- kiểm 1: ELF (T-objdump)
total=$((total + 1))
if check_elf "$IMAGE" >"$LOGDIR/elf.log" 2>&1; then
    echo "ok $total - elf: .text tại $EXPECT_TEXT_VMA, .text.vectors TEXT (không BSS), 16 stub đúng offset"
else
    echo "not ok $total - elf: $(head -3 "$LOGDIR/elf.log" | tr '\n' ' ')"
    fails=$((fails + 1))
fi

# ---- kiểm 2..: boot N lần
#
# **KT-279 + KT-283**: **mọi** boot đi qua `boot_full` (mở monitor + `-device virtio-gpu-pci` +
# `-device virtio-keyboard-pci`, chờ marker của khách rồi `screendump`, chờ `# input: ready` rồi
# `sendkey a`). Trước KT-283 boot 2..N dùng `qg_boot` (không monitor) — nhưng ảnh giờ **cần** phím
# ở mọi boot, nên một đường duy nhất để "ảnh nào" không lệch giữa boot 1 và boot N.
i=1
while [ "$i" -le "$N_BOOT" ]; do
    total=$((total + 1))
    out="$LOGDIR/boot-$i.log"
    ppm="$LOGDIR/boot-$i.ppm"
    boot_full "$out" "$ppm" "$i"
    rc=$?
    if [ "$rc" -ne 0 ]; then
        case "$rc" in
            124) echo "not ok $total - boot $i: quá $((TIMEOUT_DS / 10)) s (treo, pid=$QG_LAST_PID), log $out" ;;
            125) echo "not ok $total - boot $i: hạ tầng — QEMU không khởi động được: ${QG_START_ERR:-?} (log $out)" ;;
            126) echo "not ok $total - boot $i: harness — không gửi được 'sendkey a': ${RUN_COMMON_KEYS_ERR:-?} (T-INFRA, log $out)" ;;
            *) echo "not ok $total - boot $i: mã trả lạ $rc (log $out)" ;;
        esac
        fails=$((fails + 1))
        i=$((i + 1))
        continue
    fi
    if check_log "$out" "$EXPECT_MARKER" "$EXPECT_TESTS" >"$LOGDIR/tap-$i.log" 2>&1; then
        echo "ok $total - boot $i: TAP $EXPECT_TESTS/$EXPECT_TESTS + marker 1 lần + hash ảnh khớp ELF"
    else
        echo "not ok $total - boot $i: $(head -3 "$LOGDIR/tap-$i.log" | tr '\n' ' '), log $out"
        fails=$((fails + 1))
    fi
    i=$((i + 1))
done

# (P4) — ca âm của bộ kiểm sản phẩm trên log **ktest** (KT-338c).
product_neg_p4

# ---- **KT-402b** (D2-260 mục 5): DTB **thật** ⇒ `detect` chạy `parse_fdt` thật (không `absent`).
total=$((total + 1))
if check_bootinfo_dtb "$LOGDIR/boot-1.log" >"$LOGDIR/bootinfo-dtb.log" 2>&1; then
    echo "ok $total - bootinfo: '# bootinfo: v=1 arch=aarch64 source=dtb n_harts=$EXPECT_SMP boot_hart=0' (DTB thật qua -dtb)"
else
    echo "not ok $total - bootinfo: $(head -3 "$LOGDIR/bootinfo-dtb.log" | tr '\n' ' ')"
    fails=$((fails + 1))
fi

# ---- ca âm (bắt buộc, chạy **mặc định**): bộ kiểm phải ĐỎ khi kỳ vọng sai
good="$LOGDIR/boot-1.log"
if [ ! -f "$good" ]; then
    echo "not ok $((total + 1)) - ca âm: không có log tốt để chạy (boot 1 không chạy được)"
    fails=$((fails + 1))
    total=$((total + 1))
else
    # Ca âm đánh số **tiếp** dãy của runner để log TAP không trùng số hiệu.
    # Số ca đếm **từ chính hàm** (`NEG_CASES`) — trước KT-279 chỗ này cộng cứng 13+14 = 27 trong
    # khi hàm chỉ chạy 15 ca, nên dòng tổng kết phồng lên. Không đổi ca nào, chỉ đếm đúng.
    NEG_CASES=0
    selftest_negative "$good" "$((total + 1))" || fails=$((fails + 1))
    total=$((total + NEG_CASES))
fi

echo "# $((total - fails))/$total kiểm sạch (boot=$N_BOOT, tests=$EXPECT_TESTS)"
echo "# infra: guard_log=$QG_LOG qemu_own=$(qg_own)"
[ "$fails" -eq 0 ] || exit 1
exit 0
