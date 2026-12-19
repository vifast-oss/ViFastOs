#!/usr/bin/env bash
# SPDX-License-Identifier: MIT OR Apache-2.0
# KT-333d (D2-245/D2-248) — **hằng số** của cổng v2: số bước kỳ vọng, danh sách bước chỉ T2,
# thư mục quét luật cấu trúc. Thêm/bớt bước là việc **có chủ ý** ⇒ phải sửa hằng số ở đây.
#
# Tệp này được `source` từ `bin/vifast` (thứ tự: consts → util → lock → lane → steps_* →
# check/gate/nightly → t0). KHÔNG chạy trực tiếp.
# **KT-242 (A0 2026-11-20)** — ba tầng kiểm, tên gọi rõ ràng:
#   T0  trong lúc sửa: agent tự chạy `cargo test -p <crate>` + checker liên quan (không phải lệnh ở đây).
#   T1  `gate --dev`  : fmt/lint + luật + checker + compile-fail + L0 + L1 1.000 + smoke QEMU.
#                       **KHÔNG** phải full gate; không thay tiêu chí nghiệm thu.
#   T2  `gate --fast` : đầy đủ 118 bước (mặc định; `CHECK_STEPS_EXPECTED` + `GATE_FAST_EXTRA_EXPECTED`) — dùng trên ứng viên tích hợp.
# Bước chỉ chạy ở T2: selftest của runner/QEMU/persist/crash/selfbreak/git-guard. Chúng kiểm
# **harness**, không kiểm mã sản phẩm, và chiếm ~350 s trong tổng ~685 s.
V2_TIER="${V2_TIER:-t2}"
V2_T2_ONLY_STEPS="selftest runner ktest (KT-54)|selftest qemu guard (KT-78)|selftest persist đỏ-trước (KT-75)|cắt điện giữa lúc ghi (KT-136)|selfbreak 5 luật K6 (KT-80)|ca âm git-guard (KT-85)|ca âm git-guard song song (R5)|ca âm git-guard b (KT-85b)|kiểm máy --cfg test (KT-256)|QEMU virtio-input (KT-255)|QEMU virtio-gpu (KT-263)|wake dep-info --product-fs (KT-267)|QEMU virtio-gpu x86_64 + ca âm không GPU (KT-337/KT-333c)|QEMU hardening -cpu max (KT-418c/G2)|QEMU product-all riscv64 (KT-408f/G1)|QEMU vishell + u1b-demo (KT-424)|QEMU product-smp (KT-473c)|persist bảy pha (K6R-04, C8)|QEMU product-fault (KT-711/C6)|QEMU C5 double (KT-703)|QEMU RTC + date (KT-723)|QEMU net nc TCP (Q-3b)|QEMU power off/reboot (Q-6b)|UEFI aarch64 firmware (Q-8)|UEFI x86_64 firmware (Q-8)|QEMU spawn(path,argv) (Q-12)|QEMU desktop termsrv (KT-829)|QEMU desktop sync (KT-831)|QEMU audit persist (KT-742)|QEMU desktop mouse (KT-840)|QEMU desktop delete persist (KT-835b)|QEMU shell Ctrl-C (KT-841a)|selftest validator shell-ctrlc (KT-841a)|QEMU editor buffer + clipboard (KT-842)|QEMU files generation watch (KT-843)|QEMU desktop lease timeout (KT-845)|QEMU desktop actor roles (KT-846a)|QEMU net listen (KT-844b)|QEMU guest WS direct (KT-846b)|QEMU term resize (KT-841b)"
# **KT-333a** — chốt **số bước đăng ký** của từng lệnh. Lý do: bỏ một dòng `lane_step` (hoặc gộp
# sai) thì cổng vẫn có thể xanh vì **không ai đếm** — trái AGENTS §6.1 ("không bỏ âm thầm bước
# nào") và D2-235(5) (trùng id `lane_step` ⇒ `lane_done` coi bước sau đã chạy và bỏ qua im lặng).
# Thêm/bớt bước là việc **có chủ ý** ⇒ phải cập nhật đúng hằng số dưới đây; lệch ⇒ cổng ĐỎ ngay
# trước khi chạy bước nào (fail-closed, không tốn thời gian).
CHECK_STEPS_EXPECTED=59        # `check` (57 bước cũ + 109 link tài liệu sống KT-735 + 110 UEFI host tests KT-811); KT-881 gộp cổng kiến trúc đường sản phẩm vào bước 3 (D2-393: không thêm bước/T2 giữ 118)
GATE_FAST_EXTRA_EXPECTED=59    # `gate --fast` thêm 59 bước (KT-841b: +1 term resize id 120; KT-846b: +1 guest WS direct id 119; KT-844b: +1 net listen id 118; KT-846a: +1 actor roles id 117; KT-845: +1 lease timeout id 116; KT-843: +1 files watch id 115; KT-842: +1 editor id 114; KT-835b: +1 delete persist id 111; KT-841a: +2 (QEMU shell Ctrl-C id 112 + selftest id 113); KT-840: +1 desktop mouse id 68; KT-742: +1 audit persist id 65; KT-831: +1 desktop sync id 57; KT-829: +1 desktop id 55; KT-698: +1 persist bảy pha id 100; KT-473c: +1 product-smp id 94; KT-449: +1 product-general id 91; KT-451: +1 iommu-user id 92; KT-423j: +1 validator rng id 89; KT-424: +1 QEMU vishell id 90) — **KT-421c** gỡ 2 làn net (id 55/57) ⇒ 50+31=81 nay 84-2=82 ⇒ 33→31 (id 41..64, 66, 67, 69, 71, 76, 77, 79) ⇒ 50 + 31 = 81 (KT-333e gộp bước wake; KT-407 thêm B3; KT-404 thêm bước 83; KT-409 thêm bước 84; KT-404d thêm bước 85)
T2_ONLY_STEPS_EXPECTED=40      # số bước T1 bỏ (khớp `V2_T2_ONLY_STEPS`) — **KT-841b** +1 term resize, **KT-846b** +1 guest WS direct, **KT-844b** +1 net listen, **KT-846a** +1 actor roles, **KT-845** +1 lease timeout, **KT-843** +1 files watch, **KT-842** +1 editor; **KT-835b** +1 delete persist, **KT-841a** +2 (QEMU Ctrl-C + selftest), **KT-840** +1 desktop mouse; **KT-742** +1 audit persist; **KT-831** +1 desktop sync; **KT-829** +1 desktop; **KT-421c** gỡ 1 bước QEMU virtio-net; **KT-698** +1 persist bảy pha
L0_TESTS_MIN=1097              # **KT-00 (2026-11-27)** — sàn số test L0 đã chạy (đo trên `4f6acb02`:
                               # 110 binary / 1.097 test). Audit test: hiện xoá/bỏ test vẫn xanh vì L0
                               # chỉ in số, không so sánh. Thêm test ⇒ giữ nguyên sàn (ratchet, chỉ tăng).
