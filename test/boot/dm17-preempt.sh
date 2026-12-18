#!/usr/bin/env bash
# SPDX-License-Identifier: MIT OR Apache-2.0
# **`KT-850`** (`DM-17`) — ca QEMU hồi quy cho preemption U-mode: chạy `term-resize.sh` với
# burst resize **không giãn** (`KT841B_ACTION_DELAY_MS=0`, bỏ workaround `D2-381`).
#
# Trên mã trước `KT-850` (base `2689efa8`), burst 24 action dồn vào một lượt U-mode của
# `termsrv` làm timer cắt lượt rồi `switch_to` tác vụ kế ngay trong trap; khi tác vụ kế dừng,
# `run_task` của chủ lượt trả về với stop/frame của tác vụ kia ⇒ `Task.tf` của chủ bị thay bằng
# frame lệch VSpace (`fault Execute scause=0xc sepc=0x400049d4`) hoặc `# term: reply err
# errors=1` rồi treo (log chẩn đoán 2026-12-18: `/tmp/kt850/repro1`, `/tmp/kt850/repro3`).
#
# Không đổi số action/đợt/ngưỡng: vẫn 5 đợt × 24 = 120 resize, cùng cửa sổ rate/lease, cùng
# đòi hỏi heap 0 tăng/0 PANIC; chỉ bỏ `sleep(120)` và nới khoảng nghỉ giữa các đợt lên 12,5 s
# (cửa sổ rate-limit thật của gateway là 120 tick × 10 Hz = 12 s).
#
# Dùng: `bash test/boot/dm17-preempt.sh [tham số của term-resize.sh]`
# Biến: `KT841B_ACTION_DELAY_MS` (mặc định 0 — truyền 120 để chạy lại bản paced),
#        cùng các biến `KT841B_*` của `term-resize.sh`.
set -u

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
export KT841B_ACTION_DELAY_MS="${KT841B_ACTION_DELAY_MS:-0}"
exec bash "$HERE/term-resize.sh" "$@"
